//! Work with many files at once: how far a copy is, what is in its way, whether it arrived whole,
//! what two folders do not share, what is there twice, what is biggest, and what films say about themselves.
use crate::disk::{list, weight, Op};
use crate::image::{self, Pixels};
use crate::util::take;
use smooth_core::files::{join, name_of, parent, split, Entry, Film};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;

// ---- How far it is ------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Waiting,
    Going,
    /// Reading everything once more.
    Checking,
    Over,
}
/// One piece of work, seen from outside: how far it is, and the switches to hold or stop it.
pub struct Gauge {
    phase: AtomicU8,
    /// Bytes, or whatever Windows counts when there are none.
    pub now: AtomicU64,
    pub all: AtomicU64,
    pub paused: AtomicBool,
    pub cancelled: AtomicBool,
    /// The file that is being worked on.
    pub name: Mutex<String>,
    /// Read the copies back when they are done.
    pub check: AtomicBool,
    /// Whether `now` and `all` are bytes.
    pub bytes: AtomicBool,
}
impl Default for Gauge {
    fn default() -> Self {
        Gauge::new(false)
    }
}
impl Gauge {
    pub fn new(check: bool) -> Gauge {
        Gauge { phase: AtomicU8::new(0), now: 0.into(), all: 0.into(), paused: false.into(), cancelled: false.into(), name: Default::default(), check: check.into(), bytes: false.into() }
    }
    pub fn phase(&self) -> Phase {
        [Phase::Waiting, Phase::Going, Phase::Checking, Phase::Over][self.phase.load(Relaxed) as usize]
    }
    pub fn enter(&self, p: Phase) {
        self.phase.store(p as u8, Relaxed);
    }
    /// Waits as long as it is held. `false`: stop.
    pub fn go_on(&self) -> bool {
        while self.paused.load(Relaxed) && !self.cancelled.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(40));
        }
        !self.cancelled.load(Relaxed)
    }
}

/// Stands in for the window with the green bar.
#[implement(IOperationsProgressDialog)]
pub struct Bar(pub Arc<Gauge>);
#[allow(non_snake_case)]
impl IOperationsProgressDialog_Impl for Bar_Impl {
    fn StartProgressDialog(&self, _: HWND, _: u32) -> Result<()> {
        Ok(())
    }
    fn StopProgressDialog(&self) -> Result<()> {
        Ok(())
    }
    fn SetOperation(&self, _: SPACTION) -> Result<()> {
        Ok(())
    }
    fn SetMode(&self, _: u32) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, points: u64, points_all: u64, size: u64, size_all: u64, _: u64, _: u64) -> Result<()> {
        let (now, all) = if size_all > 0 { (size, size_all) } else { (points, points_all) };
        self.0.bytes.store(size_all > 0, Relaxed);
        self.0.now.store(now, Relaxed);
        self.0.all.store(all, Relaxed);
        // Windows waits for the answer, so not answering is a pause.
        self.0.go_on();
        Ok(())
    }
    fn UpdateLocations(&self, _: Ref<IShellItem>, _: Ref<IShellItem>, i: Ref<IShellItem>) -> Result<()> {
        if let Some(n) = i.as_ref().and_then(|i| unsafe { i.GetDisplayName(SIGDN_NORMALDISPLAY) }.ok()) {
            *self.0.name.lock().unwrap() = take(n);
        }
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
    fn GetMilliseconds(&self, a: *mut u64, b: *mut u64) -> Result<()> {
        unsafe {
            for p in [a, b] {
                if !p.is_null() {
                    *p = 0;
                }
            }
        }
        Ok(())
    }
    fn GetOperationStatus(&self) -> Result<PDOPSTATUS> {
        Ok(if self.0.go_on() { PDOPS_RUNNING } else { PDOPS_CANCELLED })
    }
}

// ---- What is in the way -------------------------------------------------------------------------

/// One thing to copy: from where, into which folder, and under which name if not its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub from: String,
    pub dir: String,
    pub name: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Clash {
    pub from: Entry,
    pub to: Entry,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Answer {
    Replace,
    Skip,
    Both,
}
/// A copy or a move before it begins.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub cut: bool,
    items: Vec<Item>,
    pub clashes: Vec<Clash>,
    /// Folders that are only mixed into others, the deepest first. After a move they are empty.
    swept: Vec<String>,
}
pub fn entry(path: &str) -> Option<Entry> {
    Some(told(path, &std::fs::metadata(path).ok()?))
}
fn told(path: &str, m: &std::fs::Metadata) -> Entry {
    Entry {
        name: name_of(path).into(),
        path: path.into(),
        folder: m.is_dir(),
        size: m.file_size(),
        modified: crate::util::to_local(m.last_write_time() as i64 / 10_000_000 - 11_644_473_600),
        hidden: false,
    }
}
/// Looks for names that are taken where these files go. Folders of the same name are mixed.
pub fn plan(from: &[String], dir: &str, cut: bool) -> Plan {
    let mut p = Plan { cut, ..Default::default() };
    let mut all = vec![];
    for f in from {
        match entry(f) {
            Some(e) => all.push(e),
            // Windows says best what is wrong with it.
            None => p.items.push(Item { from: f.clone(), dir: dir.into(), name: None }),
        }
    }
    look(&mut p, all, dir);
    p
}
fn look(p: &mut Plan, from: Vec<Entry>, dir: &str) {
    for f in from {
        let own = parent(&f.path).eq_ignore_ascii_case(dir);
        if own && p.cut {
            continue;
        }
        let to = entry(&join(dir, &f.name));
        match to {
            None => p.items.push(Item { from: f.path, dir: dir.into(), name: None }),
            // A second one next to the first.
            Some(_) if own => {
                let name = free(p, dir, &f.name);
                p.items.push(Item { from: f.path, dir: dir.into(), name: Some(name) });
            }
            Some(t) if f.folder && t.folder => {
                // One that cannot be read is not simply left out.
                let Ok(v) = list(&f.path) else {
                    p.items.push(Item { from: f.path, dir: dir.into(), name: None });
                    continue;
                };
                look(p, v, &t.path);
                p.swept.push(f.path);
            }
            Some(t) => p.clashes.push(Clash { from: f, to: t }),
        }
    }
}
/// A name that is free now, and that nothing else in the plan is about to take.
fn free(p: &Plan, dir: &str, name: &str) -> String {
    let (stem, ext) = split(name);
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    (2..)
        .map(|i| format!("{stem} ({i}){ext}"))
        .find(|n| {
            !Path::new(&join(dir, n)).exists()
                && !p.items.iter().any(|i| same(&i.dir, dir) && same(i.name.as_deref().unwrap_or(name_of(&i.from)), n))
                && !p.clashes.iter().any(|c| same(&c.to.path, &join(dir, n)))
        })
        .unwrap()
}
impl Plan {
    /// Only the questions, for a picture of them.
    pub fn of(clashes: Vec<Clash>) -> Plan {
        Plan { clashes, ..Default::default() }
    }
    /// What is left to do once every question has its answer.
    pub fn settle(mut self, answers: &[Answer]) -> Op {
        let mut over = false;
        for (c, a) in self.clashes.clone().into_iter().zip(answers) {
            let dir = parent(&c.to.path);
            let name = match a {
                Answer::Skip => continue,
                // A file never takes the place of a folder, nor the other way round.
                Answer::Replace if c.from.folder == c.to.folder => {
                    over = true;
                    None
                }
                _ => Some(free(&self, &dir, &c.from.name)),
            };
            self.items.push(Item { from: c.from.path, dir, name });
        }
        Op::Put { cut: self.cut, items: self.items, over, swept: self.swept }
    }
}

// ---- Whether it arrived whole -------------------------------------------------------------------

/// Memory at an address the disk likes.
struct Block(Vec<u8>, usize);
const BLOCK: usize = 4 << 20;
impl Block {
    fn new() -> Block {
        let v = vec![0u8; BLOCK + 4096];
        let at = v.as_ptr().align_offset(4096);
        Block(v, at)
    }
    fn all(&mut self) -> &mut [u8] {
        &mut self.0[self.1..self.1 + BLOCK]
    }
}
/// `true`: past the memory of Windows, from the disk itself.
fn open(path: &str, direct: bool) -> std::io::Result<File> {
    let o = |f: FILE_FLAGS_AND_ATTRIBUTES| File::options().read(true).custom_flags(f.0).open(path);
    if direct {
        o(FILE_FLAG_NO_BUFFERING | FILE_FLAG_SEQUENTIAL_SCAN).or_else(|_| o(FILE_FLAG_SEQUENTIAL_SCAN))
    } else {
        o(FILE_FLAG_SEQUENTIAL_SCAN)
    }
}
/// As much as fits, unless the file ends before.
fn fill(f: &mut File, b: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < b.len() {
        match f.read(&mut b[n..])? {
            // Past the end nothing may be read from a disk directly.
            k if k % 4096 != 0 => return Ok(n + k),
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}
/// Byte by byte. `None`: it was stopped.
pub fn same(a: &str, b: &str, direct: bool, step: &mut dyn FnMut(u64) -> bool) -> std::io::Result<Option<bool>> {
    let (mut f, mut g) = (open(a, direct)?, open(b, direct)?);
    if f.metadata()?.len() != g.metadata()?.len() {
        return Ok(Some(false));
    }
    let (mut x, mut y) = (Block::new(), Block::new());
    loop {
        let (n, m) = (fill(&mut f, x.all())?, fill(&mut g, y.all())?);
        if n != m || x.all()[..n] != y.all()[..n] {
            return Ok(Some(false));
        }
        if !step(n as u64) {
            return Ok(None);
        }
        if n < BLOCK {
            return Ok(Some(true));
        }
    }
}
/// Reads the copies back from the disk. Returns the names of those that are not like the original.
pub fn check(pairs: &[(String, String)], g: &Gauge) -> Vec<String> {
    let size = |p: &str| std::fs::metadata(p).map_or(0, |m| m.len());
    g.enter(Phase::Checking);
    g.bytes.store(true, Relaxed);
    g.now.store(0, Relaxed);
    g.all.store(pairs.iter().map(|p| size(&p.0)).sum(), Relaxed);
    let mut bad = vec![];
    for (a, b) in pairs {
        *g.name.lock().unwrap() = name_of(b).into();
        let r = same(a, b, true, &mut |n| {
            g.now.fetch_add(n, Relaxed);
            g.go_on()
        });
        match r {
            Ok(Some(true)) => {}
            Ok(None) => break,
            _ => bad.push(name_of(b).to_string()),
        }
    }
    bad
}

// ---- Two folders --------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The other side does not have it.
    Only,
    /// The other side has it with another size or date.
    Differs,
    /// A folder that both have, with something inside that is not the same.
    Within,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    pub roots: [String; 2],
    /// By path, on both sides.
    pub marks: HashMap<String, Mark>,
    /// What would have to be copied from each side, and into which folder.
    pub only: [Vec<Item>; 2],
    pub bytes: [u64; 2],
    pub changed: usize,
    /// Files that are not the same: on the left, on the right.
    pub pairs: Vec<(Entry, Entry)>,
}
/// Which way two folders are made alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Right,
    Left,
    Both,
}
/// What there is to do for that.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sync {
    pub fresh: usize,
    /// Files in the place of others.
    pub over: usize,
    pub bytes: u64,
    pub items: Vec<Item>,
    /// What the other side does not have, for an exact copy.
    pub gone: Vec<String>,
    /// Differ, but nobody can say which one is right.
    pub left: usize,
}
impl Diff {
    /// The newer file wins. `exact`: the side it goes to becomes the same as the other one, whatever it takes.
    pub fn sync(&self, way: Way, exact: bool) -> Sync {
        let exact = exact && way != Way::Both;
        let sides: &[usize] = match way {
            Way::Right => &[0],
            Way::Left => &[1],
            Way::Both => &[0, 1],
        };
        let mut s = Sync::default();
        for n in sides {
            s.items.extend(self.only[*n].iter().cloned());
            s.bytes += self.bytes[*n];
        }
        s.fresh = s.items.len();
        for (a, b) in &self.pairs {
            // Some disks keep only every second second.
            let newer = match a.modified - b.modified {
                d if d > 2 => Some(0),
                d if d < -2 => Some(1),
                _ => None,
            };
            let from = match newer {
                _ if exact => Some(sides[0]),
                Some(n) if sides.contains(&n) => Some(n),
                _ => None,
            };
            match from.map(|n| if n == 0 { (a, b) } else { (b, a) }) {
                Some((x, y)) => {
                    s.items.push(Item { from: x.path.clone(), dir: parent(&y.path), name: None });
                    s.bytes += x.size;
                    s.over += 1;
                }
                None => s.left += 1,
            }
        }
        if exact {
            s.gone = self.only[1 - sides[0]].iter().map(|i| i.from.clone()).collect();
        }
        s
    }
}
/// What Windows keeps for itself in every folder.
fn chaff(n: &str) -> bool {
    ["desktop.ini", "thumbs.db", "$recycle.bin", "system volume information"].contains(&n.to_lowercase().as_str())
}
pub fn compare(a: &str, b: &str, hidden: bool, stop: &dyn Fn() -> bool) -> std::result::Result<Diff, String> {
    let mut d = Diff { roots: [a.into(), b.into()], ..Default::default() };
    pair(a, b, hidden, stop, &mut d)?;
    Ok(d)
}
/// Whether the two are the same all the way down.
fn pair(a: &str, b: &str, hidden: bool, stop: &dyn Fn() -> bool, d: &mut Diff) -> std::result::Result<bool, String> {
    if stop() {
        return Err(String::new());
    }
    // A folder that cannot be read must not look like an empty one.
    let read = |p: &str| -> std::result::Result<Vec<Entry>, String> {
        let v = list(p).map_err(|e| format!("{p}: {e}"))?;
        Ok(v.into_iter().filter(|e| (hidden || !e.hidden) && !chaff(&e.name)).collect())
    };
    let sides = [read(a)?, read(b)?];
    let mut equal = true;
    for (n, dir) in [(0, b), (1, a)] {
        let there: HashMap<String, &Entry> = sides[1 - n].iter().map(|e| (e.name.to_lowercase(), e)).collect();
        for e in &sides[n] {
            let mark = match there.get(&e.name.to_lowercase()) {
                Some(o) if o.folder != e.folder => Some(Mark::Differs),
                Some(_) if n == 1 => continue,
                Some(o) if e.folder => (!pair(&e.path, &o.path, hidden, stop, d)?).then_some(Mark::Within),
                // Some disks keep only every second second.
                Some(o) => (o.size != e.size || (o.modified - e.modified).abs() > 2).then_some(Mark::Differs),
                None => {
                    d.bytes[n] += if e.folder { weight(&e.path, stop).unwrap_or(0) } else { e.size };
                    d.only[n].push(Item { from: e.path.clone(), dir: dir.into(), name: None });
                    Some(Mark::Only)
                }
            };
            let Some(mark) = mark else { continue };
            equal = false;
            if mark == Mark::Differs && n == 0 {
                d.changed += 1;
                if let Some(o) = there.get(&e.name.to_lowercase()).filter(|o| !o.folder && !e.folder) {
                    d.pairs.push((e.clone(), (*o).clone()));
                }
            }
            d.marks.insert(e.path.clone(), mark);
            if let Some(o) = there.get(&e.name.to_lowercase()) {
                d.marks.insert(o.path.clone(), mark);
            }
        }
    }
    Ok(equal)
}

// ---- What takes the room ------------------------------------------------------------------------

/// Not on this disk: reading it would fetch it from somewhere.
pub fn elsewhere(path: &str) -> bool {
    const AWAY: u32 = FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & AWAY != 0)
}
/// Every file below a folder. Links to other folders are not followed.
fn files(root: &str, stop: &dyn Fn() -> bool, f: &mut dyn FnMut(Entry)) -> bool {
    let mut left = vec![root.to_string()];
    while let Some(d) = left.pop() {
        if stop() {
            return false;
        }
        for e in list(&d).unwrap_or_default() {
            if !e.folder {
                f(e);
            } else if !chaff(&e.name) && std::fs::symlink_metadata(&e.path).is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0) {
                left.push(e.path);
            }
        }
    }
    true
}
/// The `n` biggest files, the biggest first.
pub fn biggest(root: &str, n: usize, stop: &dyn Fn() -> bool) -> Option<Vec<Entry>> {
    let mut v: Vec<Entry> = vec![];
    let cut = |v: &mut Vec<Entry>| {
        v.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
        v.truncate(n);
    };
    let whole = files(root, stop, &mut |e| {
        v.push(e);
        if v.len() > n * 20 + 1000 {
            cut(&mut v);
        }
    });
    cut(&mut v);
    whole.then_some(v)
}
/// Files changed since then (local seconds), as they are found. What Windows and programs keep for themselves is left out.
pub fn recent(root: &str, since: i64, stop: &dyn Fn() -> bool, f: &mut dyn FnMut(Entry)) {
    const THEIRS: [&str; 7] = ["windows", "program files", "program files (x86)", "programdata", "perflogs", "recovery", "node_modules"];
    const NOT: u32 = FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0 | FILE_ATTRIBUTE_REPARSE_POINT.0;
    /// So many of one folder: frames of a film or somebody's cache, not work done by hand.
    const EACH: usize = 60;
    // A little early: the clock may have been changed for the winter since. Those found are looked at again.
    let early = (since - (crate::util::local_now() - crate::util::now()) - 7200 + 11_644_473_600).max(0) as u64 * 10_000_000;
    let mut left = vec![std::path::PathBuf::from(root)];
    while let Some(d) = left.pop() {
        if stop() {
            return;
        }
        let Ok(v) = std::fs::read_dir(&d) else { continue };
        let (mut dirs, mut files) = (vec![], vec![]);
        // All of this comes with the list; no file is opened for it.
        for e in v.flatten() {
            let Ok(m) = e.metadata() else { continue };
            let name = e.file_name();
            let name = name.to_string_lossy();
            if m.file_attributes() & NOT != 0 || name.starts_with(['.', '$']) {
                continue;
            }
            if m.is_dir() {
                if !THEIRS.iter().any(|t| name.eq_ignore_ascii_case(t)) {
                    dirs.push(e.path());
                }
            } else if name == "CACHEDIR.TAG" {
                // How folders say that all in them can be made again.
                (dirs, files) = (vec![], vec![]);
                break;
            } else if m.last_write_time() >= early {
                files.push((m.last_write_time(), e.path(), m));
            }
        }
        left.extend(dirs);
        files.sort_unstable_by_key(|x| std::cmp::Reverse(x.0));
        files.truncate(EACH);
        files.iter().map(|(_, p, m)| told(&p.to_string_lossy(), m)).filter(|e| e.modified >= since).for_each(&mut *f);
    }
}
/// Whether it is a disk in this computer, and not one of the network.
pub fn fixed(root: &str) -> bool {
    unsafe { GetDriveTypeW(&HSTRING::from(root)) == 3 }
}
/// The beginning, the middle and the end: enough to tell most files apart.
fn taste(e: &Entry) -> Option<u64> {
    use std::hash::Hasher;
    let mut f = File::open(&e.path).ok()?;
    let mut h = std::hash::DefaultHasher::new();
    let mut b = vec![0u8; 64 << 10];
    let len = b.len() as u64;
    for at in [0, e.size.saturating_sub(len) / 2, e.size.saturating_sub(len)] {
        f.seek(SeekFrom::Start(at)).ok()?;
        let mut got = 0;
        while got < b.len() {
            match f.read(&mut b[got..]).ok()? {
                0 => break,
                k => got += k,
            }
        }
        h.write(&b[..got]);
        if e.size <= len {
            break;
        }
    }
    Some(h.finish())
}
/// Files that are there more than once, those first that waste most. In each group the oldest comes first.
pub fn twins(root: &str, stop: &dyn Fn() -> bool, tell: &mut dyn FnMut(u64, u64)) -> Option<Vec<Vec<Entry>>> {
    let mut sizes: HashMap<u64, Vec<Entry>> = HashMap::new();
    if !files(root, stop, &mut |e| {
        if e.size > 0 && !elsewhere(&e.path) {
            sizes.entry(e.size).or_default().push(e);
        }
    }) {
        return None;
    }
    let mut maybe = vec![];
    for (_, v) in sizes.into_iter().filter(|x| x.1.len() > 1) {
        let mut like: HashMap<u64, Vec<Entry>> = HashMap::new();
        for e in v {
            if stop() {
                return None;
            }
            if let Some(t) = taste(&e) {
                like.entry(t).or_default().push(e);
            }
        }
        maybe.extend(like.into_values().filter(|v| v.len() > 1));
    }
    let all: u64 = maybe.iter().map(|v| v[0].size * (v.len() as u64 - 1)).sum();
    let (mut done, mut told, mut out) = (0, Instant::now(), vec![]);
    for v in maybe {
        // Only what is the same to the last byte may be called a copy.
        let mut sure: Vec<Vec<Entry>> = vec![];
        for e in v {
            let mut home = None;
            for (k, g) in sure.iter().enumerate() {
                let r = same(&g[0].path, &e.path, false, &mut |n| {
                    done += n;
                    if told.elapsed() > Duration::from_millis(200) {
                        told = Instant::now();
                        tell(done, all);
                    }
                    !stop()
                });
                match r {
                    Ok(None) => return None,
                    Ok(Some(true)) => {
                        home = Some(k);
                        break;
                    }
                    _ => {}
                }
            }
            match home {
                Some(k) => sure[k].push(e),
                None => sure.push(vec![e]),
            }
        }
        out.extend(sure.into_iter().filter(|g| g.len() > 1));
    }
    for g in &mut out {
        g.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.path.cmp(&b.path)));
    }
    out.sort_by_key(|g| std::cmp::Reverse(g[0].size * (g.len() as u64 - 1)));
    Some(out)
}

// ---- Films --------------------------------------------------------------------------------------

/// How long a film is, how big its picture, how many frames in a second.
pub fn film(path: &str) -> Film {
    use windows::Win32::Storage::EnhancedStorage::*;
    if elsewhere(path) {
        return Film::default();
    }
    unsafe {
        let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(path), None) else { return Film::default() };
        let n = |k| i.GetUInt32(&k).unwrap_or(0);
        let (mut w, mut h) = (n(PKEY_Video_FrameWidth), n(PKEY_Video_FrameHeight));
        if w == 0 {
            (w, h) = (n(PKEY_Image_HorizontalSize), n(PKEY_Image_VerticalSize));
        }
        Film { ms: i.GetUInt64(&PKEY_Media_Duration).unwrap_or(0) / 10_000, w, h, fps: n(PKEY_Video_FrameRate) }
    }
}
/// A film that is kept open to take pictures out of it.
pub struct Reel {
    pub path: String,
    film: windows::Media::Editing::MediaComposition,
    len: i64,
}
impl Reel {
    pub fn open(path: &str) -> Result<Reel> {
        use windows::Media::Editing::*;
        let f = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
        let c = MediaComposition::new()?;
        c.Clips()?.Append(&MediaClip::CreateFromFileAsync(&f)?.join()?)?;
        let len = c.Duration()?.Duration;
        Ok(Reel { path: path.into(), film: c, len })
    }
    /// The picture at this part of the film, from nothing to one.
    pub fn at(&self, part: f32, height: i32) -> Result<Pixels> {
        use windows::Media::Editing::VideoFramePrecision;
        use windows::Storage::Streams::*;
        let t = windows::Foundation::TimeSpan { Duration: (self.len as f64 * part.clamp(0.0, 0.995) as f64) as i64 };
        // In a long film whole pictures are close enough to each other, and they come at once. A short one may have only one.
        let exact = if self.len > 240 * 10_000_000 { VideoFramePrecision::NearestKeyFrame } else { VideoFramePrecision::NearestFrame };
        let s = self.film.GetThumbnailAsync(t, 0, height, exact)?.join()?;
        let n = s.Size()? as u32;
        let r = DataReader::CreateDataReader(&s.GetInputStreamAt(0)?)?;
        r.LoadAsync(n)?.join()?;
        let mut b = vec![0u8; n as usize];
        r.ReadBytes(&mut b)?;
        image::decode(&b, 0)
    }
}

/// A folder with others inside it, as they are described by a template.
pub fn tree(dir: &str, max: usize) -> Vec<String> {
    let mut out = vec![];
    let mut left: Vec<String> = vec![String::new()];
    while let Some(at) = left.pop() {
        let mut v: Vec<_> = list(&if at.is_empty() { dir.to_string() } else { join(dir, &at) }).unwrap_or_default().into_iter().filter(|e| e.folder && !e.hidden).collect();
        v.sort_by(|a, b| smooth_core::files::natural(&b.name, &a.name));
        for e in v {
            let p = if at.is_empty() { e.name } else { format!("{at}\\{}", e.name) };
            left.push(p);
        }
        if !at.is_empty() {
            out.push(at);
        }
        if out.len() >= max {
            break;
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_changed_lately_is_found() {
        let dir = std::env::temp_dir().join(format!("shelly-recent-{}", std::process::id()));
        for d in ["a/b", "made", ".git", "Node_Modules"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["a/b/new.txt", "a/old.txt", "made/CACHEDIR.TAG", "made/x.o", ".git/x", "Node_Modules/x.js"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let old = std::time::SystemTime::now() - Duration::from_secs(3 * 86_400);
        File::options().write(true).open(dir.join("a/old.txt")).unwrap().set_modified(old).unwrap();
        let mut v = vec![];
        recent(&dir.to_string_lossy(), crate::util::local_now() - 86_400, &|| false, &mut |e| v.push(e.name));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(v, ["new.txt"]);
    }
    use crate::disk::run;
    use windows::Win32::System::Ole::OleInitialize;
    fn place(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("shelly-bulk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().into_owned()
    }
    fn put(d: &str, v: &[(&str, &str)]) {
        for (n, s) in v {
            let p = join(d, n);
            std::fs::create_dir_all(parent(&p)).unwrap();
            std::fs::write(p, s).unwrap();
        }
    }
    fn say(d: &str, n: &str) -> String {
        std::fs::read_to_string(join(d, n)).unwrap_or("-".into())
    }
    #[test]
    fn every_answer_does_what_it_says() {
        unsafe { OleInitialize(None).unwrap() };
        for cut in [false, true] {
            let d = place(if cut { "answers-cut" } else { "answers" });
            let (a, b) = (join(&d, "a"), join(&d, "b"));
            put(&a, &[("one.txt", "new1"), ("in\\two.txt", "new2"), ("in\\three.txt", "new3"), ("in\\four.txt", "new4"), ("in\\deep\\x.txt", "x"), ("in\\three (2).txt", "other")]);
            put(&b, &[("one.txt", "old1"), ("in\\two.txt", "old2"), ("in\\three.txt", "old3")]);
            let p = plan(&[join(&a, "one.txt"), join(&a, "in")], &b, cut);
            let mut names: Vec<_> = p.clashes.iter().map(|c| c.from.name.clone()).collect();
            names.sort();
            assert_eq!(names, ["one.txt", "three.txt", "two.txt"]);
            let answers: Vec<_> = p
                .clashes
                .iter()
                .map(|c| match c.from.name.as_str() {
                    "one.txt" => Answer::Replace,
                    "two.txt" => Answer::Skip,
                    _ => Answer::Both,
                })
                .collect();
            let o = run(&p.settle(&answers), 0, &Default::default());
            assert_eq!(o.error, None);
            assert_eq!([say(&b, "one.txt"), say(&b, "in\\two.txt"), say(&b, "in\\three.txt")], ["new1", "old2", "old3"]);
            // The name after `(2)`: that one comes along from the same folder.
            assert_eq!([say(&b, "in\\three (2).txt"), say(&b, "in\\three (3).txt"), say(&b, "in\\deep\\x.txt")], ["other", "new3", "x"]);
            assert_eq!(say(&a, "in\\two.txt"), "new2");
            assert_eq!([say(&a, "one.txt"), say(&a, "in\\four.txt")], if cut { ["-", "-"] } else { ["new1", "new4"] });
            // What was replaced cannot come back, the rest can.
            assert_eq!(run(&Op::Undo(o.back), 0, &Default::default()).error, None);
            assert_eq!([say(&b, "in\\three (3).txt"), say(&b, "in\\four.txt"), say(&b, "in\\two.txt")], ["-", "-", "old2"]);
            assert_eq!([say(&a, "in\\three.txt"), say(&a, "in\\deep\\x.txt")], ["new3", "x"]);
            std::fs::remove_dir_all(&d).unwrap();
        }
    }
    #[test]
    fn a_copy_can_be_watched_held_and_stopped() {
        unsafe { OleInitialize(None).unwrap() };
        let d = place("gauge");
        let to = join(&d, "to");
        std::fs::create_dir_all(&to).unwrap();
        // Enough of it to be caught in the middle.
        let from: Vec<String> = (0..12).map(|i| join(&d, &format!("{i}.bin"))).collect();
        from.iter().for_each(|p| std::fs::write(p, vec![7u8; 40 << 20]).unwrap());
        let g = Arc::new(Gauge::new(true));
        g.paused.store(true, Relaxed);
        let h = g.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            let was = (h.now.load(Relaxed), h.all.load(Relaxed));
            std::thread::sleep(Duration::from_millis(500));
            let held = h.now.load(Relaxed) == was.0;
            h.paused.store(false, Relaxed);
            let mut most = 0;
            while h.phase() != Phase::Checking {
                most = most.max(h.all.load(Relaxed));
                std::thread::sleep(Duration::from_millis(1));
            }
            (held, most)
        });
        let o = run(&Op::Copy(from.clone(), to.clone()), 0, &g);
        assert_eq!((o.error, o.made.len()), (None, 12));
        assert_eq!(t.join().unwrap(), (true, 12 * (40 << 20)));
        assert_eq!((g.now.load(Relaxed), g.phase()), (12 * (40 << 20), Phase::Over));
        let g = Arc::new(Gauge::new(false));
        g.cancelled.store(true, Relaxed);
        let to = join(&d, "none");
        std::fs::create_dir_all(&to).unwrap();
        let o = run(&Op::Copy(from, to.clone()), 0, &g);
        assert!(o.error.is_none() && list(&to).unwrap().len() < 12, "{:?} {}", o.error, list(&to).unwrap().len());
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_broken_copy_is_found() {
        let d = place("check");
        let mut v = vec![3u8; (4 << 20) + 5000];
        let (a, b, c) = (join(&d, "a"), join(&d, "b"), join(&d, "c"));
        std::fs::write(&a, &v).unwrap();
        std::fs::write(&b, &v).unwrap();
        v[(4 << 20) + 4100] = 4;
        std::fs::write(&c, &v).unwrap();
        let g = Gauge::new(true);
        assert_eq!(check(&[(a.clone(), b), (a.clone(), c), (a, join(&d, "gone"))], &g), ["c", "gone"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn two_folders_side_by_side() {
        let d = place("sides");
        let (a, b) = (join(&d, "a"), join(&d, "b"));
        put(&a, &[("same.txt", "1"), ("size.txt", "12"), ("new\\k.txt", "123"), ("in\\left.txt", "1234"), ("both\\z.txt", "z")]);
        put(&b, &[("SAME.txt", "1"), ("size.txt", "1"), ("in\\right.txt", "12345"), ("both\\z.txt", "z")]);
        let x = compare(&a, &b, false, &|| false).unwrap();
        let of = |d: &str, n: &str| x.marks.get(&join(d, n)).copied();
        assert_eq!([of(&a, "same.txt"), of(&a, "both"), of(&b, "both")], [None; 3]);
        assert_eq!([of(&a, "size.txt"), of(&b, "size.txt")], [Some(Mark::Differs); 2]);
        assert_eq!([of(&a, "in"), of(&b, "in")], [Some(Mark::Within); 2]);
        assert_eq!([of(&a, "new"), of(&a, "in\\left.txt"), of(&b, "in\\right.txt")], [Some(Mark::Only); 3]);
        assert_eq!((x.only[0].len(), x.only[1].len(), x.changed, x.bytes), (2, 1, 1, [7, 5]));
        assert!(x.only[0].contains(&Item { from: join(&a, "in\\left.txt"), dir: join(&b, "in"), name: None }));
        assert!(compare(&a, &join(&d, "nowhere"), false, &|| false).is_err());
        // The same moment, another size: only an exact copy may decide.
        let s = x.sync(Way::Both, false);
        assert_eq!((s.fresh, s.over, s.left, s.bytes, s.gone.len()), (3, 0, 1, 12, 0));
        let mut y = x.clone();
        y.pairs[0].1.modified += 60;
        assert_eq!((y.sync(Way::Right, false).over, y.sync(Way::Left, false).over, y.sync(Way::Both, false).over), (0, 1, 1));
        let s = x.sync(Way::Right, true);
        assert_eq!((s.items.len(), s.over, s.left, s.gone.clone()), (3, 1, 0, vec![join(&b, "in\\right.txt")]));
        unsafe { OleInitialize(None).unwrap() };
        let g = std::sync::Arc::new(Gauge::default());
        assert_eq!(run(&Op::Put { cut: false, items: s.items, over: true, swept: vec![] }, 0, &g).error, None);
        assert_eq!(run(&Op::Delete(s.gone, false), 0, &g).error, None);
        assert_eq!(compare(&a, &b, false, &|| false).unwrap().marks.len(), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn twins_and_giants() {
        let d = place("twins");
        put(&d, &[("a.txt", "hello"), ("in\\b.txt", "hello"), ("c.txt", "world"), ("d.txt", "a longer one"), ("empty1", ""), ("empty2", "")]);
        let v = twins(&d, &|| false, &mut |_, _| {}).unwrap();
        assert_eq!((v.len(), v[0].len()), (1, 2));
        let v = biggest(&d, 2, &|| false).unwrap();
        assert_eq!((v.len(), v[0].name.as_str()), (2, "d.txt"));
        assert!(biggest(&d, 2, &|| true).is_none());
        assert_eq!(tree(&d, 50), ["in"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
