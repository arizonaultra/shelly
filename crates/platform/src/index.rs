//! The names of everything on the disks of this computer, kept in memory while somebody searches, and in
//! a file for the next time. It is made by walking through all folders, so no special rights are needed.
use crate::util;
use std::collections::BinaryHeap;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use windows::core::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;

const TOP: u32 = u32::MAX >> 1;
const FOLDER: u32 = 1 << 31;
const MAGIC: &[u8; 8] = b"SHIDX001";

/// All names one after the other, each with a line break behind it, which no name can contain.
#[derive(Default)]
pub struct Names {
    text: String,
    /// The same in small letters. A letter whose small form needs other room stays as it is.
    low: String,
    from: Vec<u32>,
    /// The entry of the folder it is in; the highest bit says that it is one itself.
    up: Vec<u32>,
}
fn small(s: &str, out: &mut String) {
    for c in s.chars() {
        let mut l = c.to_lowercase();
        match (l.next(), l.next()) {
            (Some(x), None) if x.len_utf8() == c.len_utf8() => out.push(x),
            _ => out.push(c),
        }
    }
}
impl Names {
    pub fn len(&self) -> usize {
        self.up.len()
    }
    pub fn is_empty(&self) -> bool {
        self.up.is_empty()
    }
    /// `None` when there is no more room.
    fn add(&mut self, name: &str, up: u32, folder: bool) -> Option<u32> {
        if self.text.len() + name.len() + 1 > u32::MAX as usize || self.up.len() as u32 >= TOP - 1 || name.contains('\n') {
            return None;
        }
        self.from.push(self.text.len() as u32);
        self.text.push_str(name);
        self.text.push('\n');
        small(name, &mut self.low);
        self.low.push('\n');
        self.up.push(up | if folder { FOLDER } else { 0 });
        Some(self.up.len() as u32 - 1)
    }
    fn span(&self, i: usize) -> std::ops::Range<usize> {
        self.from[i] as usize..self.from.get(i + 1).map_or(self.text.len(), |n| *n as usize) - 1
    }
    fn folder(&self, i: usize) -> bool {
        self.up[i] & FOLDER != 0
    }
    fn way(&self, i: usize, text: &str) -> String {
        let (mut v, mut i) = (vec![], i);
        loop {
            v.push(&text[self.span(i)]);
            match self.up[i] & !FOLDER {
                TOP => break,
                // Whoever is above was there before.
                u if (u as usize) < i => i = u as usize,
                _ => break,
            }
        }
        v.reverse();
        v.join("\\")
    }
    pub fn path(&self, i: usize) -> String {
        self.way(i, &self.text)
    }
    /// The best `most` entries, and how many there are. Every word has to be in the name, or, if it has a
    /// `\`, in the path. `*.mov` asks for an ending.
    pub fn find(&self, what: &str, most: usize, stop: &(dyn Fn() -> bool + Sync)) -> (Vec<usize>, usize) {
        let mut low = String::new();
        small(what, &mut low);
        let words: Vec<&str> = low.split_whitespace().collect();
        if words.is_empty() || self.is_empty() {
            return (vec![], 0);
        }
        let next = AtomicUsize::new(0);
        const PART: usize = 32_768;
        let work = || {
            let (mut best, mut all) = (BinaryHeap::new(), 0usize);
            loop {
                let a = next.fetch_add(PART, Relaxed);
                if a >= self.len() || stop() {
                    break;
                }
                for i in a..(a + PART).min(self.len()) {
                    let name = &self.low[self.span(i)];
                    let Some(rank) = rank(name, &words, || self.way(i, &self.low)) else { continue };
                    all += 1;
                    // Small is good. What is closer to the top of a disk was mostly found earlier.
                    best.push((rank, !self.folder(i), name.len(), i));
                    if best.len() > most {
                        best.pop();
                    }
                }
            }
            (best.into_vec(), all)
        };
        let n = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
        let parts: Vec<_> = std::thread::scope(|s| {
            let v: Vec<_> = (0..n).map(|_| s.spawn(work)).collect();
            v.into_iter().filter_map(|t| t.join().ok()).collect()
        });
        let all = parts.iter().map(|p| p.1).sum();
        let mut v: Vec<_> = parts.into_iter().flat_map(|p| p.0).collect();
        v.sort_unstable();
        v.truncate(most);
        (v.into_iter().map(|x| x.3).collect(), all)
    }
    fn save(&self, to: &std::path::Path) -> std::io::Result<()> {
        use std::io::Write;
        let part = to.with_extension("part");
        let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&part)?);
        f.write_all(MAGIC)?;
        f.write_all(&(self.up.len() as u64).to_le_bytes())?;
        for u in &self.up {
            f.write_all(&u.to_le_bytes())?;
        }
        f.write_all(self.text.as_bytes())?;
        f.into_inner()?.sync_data()?;
        std::fs::rename(part, to)
    }
    fn load(from: &std::path::Path) -> Option<Names> {
        let b = std::fs::read(from).ok()?;
        let b = b.strip_prefix(MAGIC)?;
        let (n, b) = b.split_at_checked(8)?;
        let n = u64::from_le_bytes(n.try_into().ok()?) as usize;
        let (ups, text) = b.split_at_checked(n.checked_mul(4)?)?;
        let up: Vec<u32> = ups.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        let text = String::from_utf8(text.to_vec()).ok()?;
        let mut from = Vec::with_capacity(n);
        let mut at = 0;
        for (k, _) in text.match_indices('\n') {
            from.push(at);
            at = k as u32 + 1;
        }
        let sound = from.len() == n && at as usize == text.len() && up.iter().enumerate().all(|(i, u)| u & !FOLDER == TOP || ((u & !FOLDER) as usize) < i);
        let mut low = String::with_capacity(text.len());
        small(&text, &mut low);
        sound.then_some(Names { text, low, from, up })
    }
}
/// How well a name fits: the lower, the better.
fn rank(name: &str, words: &[&str], way: impl Fn() -> String) -> Option<u8> {
    let mut worst = 0;
    let mut path = None;
    for w in words {
        let r = if let Some(end) = w.strip_prefix('*') {
            name.ends_with(end).then_some(1)?
        } else if w.contains('\\') {
            path.get_or_insert_with(&way).contains(w).then_some(2)?
        } else {
            let at = name.find(w)?;
            let stem = name.rfind('.').filter(|n| *n > 0).unwrap_or(name.len());
            match at {
                0 if w.len() == name.len() || w.len() == stem => 0,
                0 => 1,
                _ if name[..at].chars().next_back().is_some_and(|c| !c.is_alphanumeric()) => 2,
                _ => 3,
            }
        };
        worst = worst.max(r);
    }
    Some(worst)
}

/// The names as they are known now, and how far a new walk has come.
pub struct Finder {
    pub names: RwLock<Names>,
    /// How many entries the walk that is going on has seen.
    pub seen: AtomicU64,
    /// The list is as it was the last time; a new one is on its way.
    pub old: AtomicBool,
    pub busy: AtomicBool,
    stop: AtomicBool,
}
impl Drop for Quit {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}
/// The walk ends, and the memory is given back, when this goes.
pub struct Quit(pub Arc<Finder>);

/// Disks that are in this computer.
fn disks() -> Vec<String> {
    let mut v = crate::disk::letters();
    // DRIVE_FIXED
    v.retain(|d| unsafe { GetDriveTypeW(&HSTRING::from(d.as_str())) } == 3);
    v
}
/// `tell` is called now and then, and when something was finished.
pub fn start(tell: impl Fn() + Send + Sync + 'static) -> Quit {
    start_with(util::data_dir().join("names.idx"), disks(), tell)
}
fn start_with(file: PathBuf, disks: Vec<String>, tell: impl Fn() + Send + Sync + 'static) -> Quit {
    let f = Arc::new(Finder { names: Default::default(), seen: 0.into(), old: true.into(), busy: true.into(), stop: false.into() });
    let me = f.clone();
    util::thread("names", move || {
        if let Some(n) = Names::load(&file) {
            *me.names.write().unwrap() = n;
            tell();
        }
        // While there are names from before, nobody waits for the new ones.
        let calm = !me.names.read().unwrap().is_empty();
        let fresh = RwLock::new(Names::default());
        // The first time what was found so far can be searched already.
        if walk(&disks, &me, if calm { &fresh } else { &me.names }, calm, &tell) {
            // It is large, and the disks are read anew each time anyway: an older list does for the start.
            if !calm || !young(&file) {
                let _ = if calm { &fresh } else { &me.names }.read().unwrap().save(&file);
            }
            let n = fresh.into_inner().unwrap();
            if calm {
                *me.names.write().unwrap() = n;
            }
            me.old.store(false, Relaxed);
        }
        me.busy.store(false, Relaxed);
        tell();
    });
    Quit(f)
}
/// Written in the last hours.
fn young(file: &Path) -> bool {
    let age = std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    age.is_some_and(|a| a.as_secs() < 12 * 3600)
}
struct Queue {
    left: Vec<(PathBuf, u32)>,
    /// Threads that are reading a folder.
    at_work: usize,
}
/// `false`: it was stopped.
fn walk(disks: &[String], f: &Finder, all: &RwLock<Names>, calm: bool, tell: &(dyn Fn() + Sync)) -> bool {
    let left = {
        let mut all = all.write().unwrap();
        disks.iter().map(|d| (PathBuf::from(d), all.add(d.trim_end_matches('\\'), TOP, true))).filter_map(|(d, n)| Some((d, n?))).rev().collect()
    };
    let queue = (Mutex::new(Queue { left, at_work: 0 }), Condvar::new());
    let told = Mutex::new(std::time::Instant::now());
    let work = || {
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), if calm { THREAD_PRIORITY_LOWEST } else { THREAD_PRIORITY_BELOW_NORMAL });
        }
        loop {
            let (dir, id) = {
                let mut q = queue.0.lock().unwrap();
                loop {
                    if f.stop.load(Relaxed) {
                        queue.1.notify_all();
                        return;
                    }
                    if let Some(x) = q.left.pop() {
                        q.at_work += 1;
                        break x;
                    }
                    if q.at_work == 0 {
                        queue.1.notify_all();
                        return;
                    }
                    q = queue.1.wait(q).unwrap();
                }
            };
            let mut found = vec![];
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let Ok(m) = e.metadata() else { continue };
                let a = m.file_attributes();
                let folder = a & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                let name = e.file_name().to_string_lossy().into_owned();
                if id < disks.len() as u32 && name.eq_ignore_ascii_case("$Recycle.Bin") {
                    continue;
                }
                found.push((name, folder, folder && a & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0));
            }
            let mut below = vec![];
            {
                let mut all = all.write().unwrap();
                for (name, folder, enter) in &found {
                    if let (Some(k), true) = (all.add(name, id, *folder), *enter) {
                        below.push((dir.join(name), k));
                    }
                }
            }
            f.seen.fetch_add(found.len() as u64, Relaxed);
            {
                let mut q = queue.0.lock().unwrap();
                q.left.extend(below);
                q.at_work -= 1;
            }
            queue.1.notify_all();
            let mut t = told.lock().unwrap();
            if t.elapsed().as_millis() > 150 {
                *t = std::time::Instant::now();
                drop(t);
                tell();
            }
        }
    };
    std::thread::scope(|s| {
        for _ in 0..if calm { 3 } else { 6 } {
            s.spawn(work);
        }
    });
    !f.stop.load(Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn some() -> Names {
        let mut n = Names::default();
        let c = n.add("C:", TOP, true).unwrap();
        let work = n.add("Проект", c, true).unwrap();
        for s in ["Cut.mov", "final cut v2.mov", "haircut.png", "İx.txt", "cut"] {
            n.add(s, work, false).unwrap();
        }
        n
    }
    fn found(n: &Names, what: &str) -> Vec<String> {
        n.find(what, 10, &|| false).0.into_iter().map(|i| n.path(i)).collect()
    }
    #[test]
    fn the_closest_name_comes_first() {
        let n = some();
        assert_eq!(found(&n, "CUT"), [r"C:\Проект\cut", r"C:\Проект\Cut.mov", r"C:\Проект\final cut v2.mov", r"C:\Проект\haircut.png"]);
        assert_eq!(found(&n, "cut *.mov").len(), 2);
        assert_eq!(found(&n, r"проект\ png"), [r"C:\Проект\haircut.png"]);
        assert_eq!(n.find("cut", 2, &|| false), (n.find("cut", 10, &|| false).0[..2].to_vec(), 4));
        assert!(found(&n, "  ").is_empty() && found(&n, "nothing").is_empty());
    }
    #[test]
    fn what_was_kept_comes_back_and_what_is_broken_does_not() {
        let f = std::env::temp_dir().join(format!("shelly-idx-{}", std::process::id()));
        let n = some();
        n.save(&f).unwrap();
        let m = Names::load(&f).unwrap();
        assert!(m.text == n.text && m.low == n.low && m.from == n.from && m.up == n.up);
        let mut b = std::fs::read(&f).unwrap();
        b.truncate(b.len() - 3);
        std::fs::write(&f, b).unwrap();
        assert!(Names::load(&f).is_none());
        std::fs::remove_file(f).unwrap();
    }
    #[test]
    fn a_walk_finds_everything_below() {
        let d = std::env::temp_dir().join(format!("shelly-walk-{}", std::process::id()));
        std::fs::create_dir_all(d.join("a/b/c")).unwrap();
        std::fs::write(d.join("a/b/needle.txt"), "x").unwrap();
        let go = || {
            let q = start_with(d.join("idx"), vec![d.to_string_lossy().into_owned()], || {});
            while q.0.busy.load(Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            q
        };
        let q = go();
        let n = q.0.names.read().unwrap();
        assert_eq!(found(&n, "needle"), [d.join(r"a\b\needle.txt").to_string_lossy()]);
        drop(n);
        // What is new is found, and the list is not written for it again.
        let list = std::fs::read(d.join("idx")).unwrap();
        std::fs::write(d.join("a/thread.txt"), "x").unwrap();
        assert_eq!(found(&go().0.names.read().unwrap(), "thread").len(), 1);
        assert!(std::fs::read(d.join("idx")).unwrap() == list);
        std::fs::remove_dir_all(d).unwrap();
    }
}
