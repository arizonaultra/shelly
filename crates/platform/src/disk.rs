//! What a file manager asks of Windows: lists of folders, changing files through the shell, so that
//! questions, progress and the recycle bin are the ones everybody knows, the clipboard, menus.
use crate::bulk::{self, Bar, Gauge, Item, Phase};
use crate::util::{self, hwnd, take, text};
use smooth_core::files::{is_root, join, name_of, parent, Entry};
use smooth_core::treemap::Node;
use std::cell::RefCell;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn list(dir: &str) -> std::result::Result<Vec<Entry>, String> {
    if let Some((zip, inner)) = crate::zip::inside(dir) {
        return crate::zip::list(&zip, &inner).map_err(|e| e.to_string());
    }
    // Windows hands out the details together with the names; nothing is asked twice.
    let it = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    Ok(it
        .filter_map(|e| {
            let e = e.ok()?;
            let m = e.metadata().ok()?;
            let name = e.file_name().to_string_lossy().into_owned();
            let a = m.file_attributes();
            Some(Entry {
                path: join(dir, &name),
                name,
                folder: a & FILE_ATTRIBUTE_DIRECTORY.0 != 0,
                size: m.file_size(),
                modified: util::to_local(m.last_write_time() as i64 / 10_000_000 - 11_644_473_600),
                hidden: a & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0,
            })
        })
        .collect())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drive {
    pub path: String,
    pub label: String,
    pub free: u64,
    pub total: u64,
}
/// The letters in use. Never waits.
pub fn letters() -> Vec<String> {
    let bits = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| bits >> i & 1 != 0).map(|i| format!("{}:\\", (b'A' + i) as char)).collect()
}
/// May wait long for a disk that is somewhere else.
pub fn drive(path: &str) -> Drive {
    unsafe {
        let p = HSTRING::from(path);
        let mut name = [0u16; 261];
        let _ = GetVolumeInformationW(&p, Some(&mut name), None, None, None, None);
        let (mut free, mut total) = (0, 0);
        let _ = GetDiskFreeSpaceExW(&p, Some(&mut free), Some(&mut total), None);
        Drive { path: path.into(), label: text(&name), free, total }
    }
}

/// How many bytes are in a folder. Links to other folders are not followed.
pub fn weight(dir: &str, stop: &dyn Fn() -> bool) -> Option<u64> {
    let (mut sum, mut left) = (0, vec![dir.to_string()]);
    while let Some(d) = left.pop() {
        if stop() {
            return None;
        }
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && m.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
                continue;
            }
            if m.is_dir() {
                left.push(e.path().to_string_lossy().into_owned());
            } else {
                sum += m.file_size();
            }
        }
    }
    Some(sum)
}

/// Everything below a folder with its size. `tell` hears how much was found so far.
pub fn map(dir: &str, stop: &dyn Fn() -> bool, tell: &mut dyn FnMut(u64)) -> Option<Node> {
    fn grow(dir: &Path, name: String, deep: usize, sum: &mut u64, stop: &dyn Fn() -> bool, tell: &mut dyn FnMut(u64)) -> Option<Node> {
        if stop() {
            return None;
        }
        let mut kids = vec![];
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if !m.is_dir() {
                *sum += m.file_size();
                kids.push(Node { name, size: m.file_size(), ..Default::default() });
            } else if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
                kids.push(if deep < 120 {
                    grow(&e.path(), name, deep + 1, sum, stop, tell)?
                } else {
                    Node { size: weight(&e.path().to_string_lossy(), stop)?, name, folder: true, ..Default::default() }
                });
            }
        }
        tell(*sum);
        Some(Node::of(name, kids))
    }
    grow(Path::new(dir), dir.into(), 0, &mut 0, stop, tell)
}

// ---- Changing things ----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Copy(Vec<String>, String),
    Move(Vec<String>, String),
    /// `true`: past the recycle bin.
    Delete(Vec<String>, bool),
    Rename(Vec<(String, String)>),
    /// Some new folders in this one.
    NewFolder(String, Vec<String>),
    NewFile(String, String),
    /// A copy or a move where some names were taken. `over`: what is there may be replaced.
    /// `swept`: folders that go when they are empty.
    Put {
        cut: bool,
        items: Vec<Item>,
        over: bool,
        swept: Vec<String>,
    },
    /// A new folder of this name with these folders in it.
    Tree(String, String, Vec<String>),
    /// Pack into this archive.
    Zip(Vec<String>, String),
    /// Take everything out of this archive into a new folder.
    Unpack(String, String),
    /// Pictures of another kind or size, each beside the one it is made of.
    Images(Vec<String>, crate::image::Make),
    Undo(Vec<Back>),
}
/// How to undo one step.
#[derive(Clone, Debug, PartialEq)]
pub enum Back {
    /// It was not there before.
    Remove(String),
    /// It is here now, and was there.
    Return(String, String),
    /// The same out of the recycle bin.
    Restore(String, String),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// What is new, for selecting it.
    pub made: Vec<String>,
    pub back: Vec<Back>,
    pub error: Option<String>,
    /// How many copies were read back and are like the original.
    pub checked: usize,
    /// Those that are not.
    pub broken: Option<String>,
}

/// What was there before, what came of it, and which file became which.
type Log = Rc<RefCell<(Vec<String>, Outcome, Vec<(String, String)>)>>;
#[implement(IFileOperationProgressSink)]
struct Sink(Log);
fn path_of(i: Ref<IShellItem>) -> Option<String> {
    path_of_ref(i.as_ref())
}
fn path_of_ref(i: Option<&IShellItem>) -> Option<String> {
    unsafe { i?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take) }
}
impl Sink {
    /// Something of this name was there before, so what comes is not all new.
    fn before(&self, item: Ref<IShellItem>, dir: Ref<IShellItem>, name: &PCWSTR) {
        let Some(dir) = path_of(dir) else { return };
        let name = unsafe { name.to_string() }.ok().filter(|n| !n.is_empty()).or_else(|| path_of(item).map(|p| name_of(&p).to_string()));
        if let Some(p) = name.map(|n| join(&dir, &n)).filter(|p| Path::new(p).exists()) {
            self.0.borrow_mut().0.push(p.to_lowercase());
        }
    }
    fn after(&self, hr: HRESULT, new: Ref<IShellItem>, back: impl FnOnce(&str) -> Option<Back>) {
        let Some(p) = path_of(new).filter(|_| hr.is_ok()) else { return };
        let mut l = self.0.borrow_mut();
        let key = p.to_lowercase();
        // A folder brings its contents; one line for all of it is enough.
        if l.1.made.iter().any(|m| key.starts_with(&(m.to_lowercase() + "\\"))) {
            return;
        }
        if !l.0.contains(&key) {
            l.1.back.extend(back(&p));
        }
        l.1.made.push(p);
    }
}
#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Sink_Impl {
    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, i: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        let was = path_of(i);
        self.after(hr, new, |p| was.map(|w| Back::Return(p.into(), w)));
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, i: Ref<IShellItem>, d: Ref<IShellItem>, n: &PCWSTR) -> Result<()> {
        self.before(i, d, n);
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        let was = path_of(i);
        self.after(hr, new, |p| was.map(|w| Back::Return(p.into(), w)));
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, i: Ref<IShellItem>, d: Ref<IShellItem>, n: &PCWSTR) -> Result<()> {
        self.before(i, d, n);
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, i: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        if let (true, Some(a), Some(b)) = (hr.is_ok(), path_of(i), path_of_ref(new.as_ref())) {
            self.0.borrow_mut().2.push((a, b));
        }
        self.after(hr, new, |p| Some(Back::Remove(p.into())));
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, i: Ref<IShellItem>, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        if let (true, Some(was), Some(bin)) = (hr.is_ok(), path_of(i), path_of(new)) {
            self.0.borrow_mut().1.back.push(Back::Restore(bin, was));
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, hr: HRESULT, new: Ref<IShellItem>) -> Result<()> {
        self.after(hr, new, |p| Some(Back::Remove(p.into())));
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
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
}

fn item(path: &str) -> Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }
}

/// Do it, with the windows of the shell for whatever there is to ask. For a thread of its own,
/// after `OleInitialize`.
pub fn run(op: &Op, owner: isize, g: &Arc<Gauge>) -> Outcome {
    if g.cancelled.load(Relaxed) {
        return Outcome::default();
    }
    g.enter(Phase::Going);
    let out = match op {
        Op::Zip(from, to) => zip(from, to, g),
        Op::Unpack(from, to) => unpack(from, to, owner, g),
        Op::Images(v, m) => images(v, m, g),
        Op::Undo(v) => undo(v, owner, g),
        Op::Rename(v) => rename(v, owner, g),
        Op::Tree(dir, name, v) => tree(dir, name, v),
        Op::Put { items, .. } if items.is_empty() => Outcome::default(),
        _ => shell(op, owner, g),
    };
    if let Op::Put { cut: true, swept, .. } = op {
        // Only what is empty goes; what was skipped is still in the others.
        swept.iter().for_each(|d| {
            let _ = std::fs::remove_dir(d);
        });
    }
    g.enter(Phase::Over);
    out
}
fn unpack(from: &str, to: &str, owner: isize, g: &Arc<Gauge>) -> Outcome {
    let fail = |e: String| Outcome { error: Some(e), ..Default::default() };
    let v = match list(from) {
        Ok(v) => v.into_iter().map(|e| e.path).collect(),
        Err(e) => return fail(e),
    };
    if let Err(e) = std::fs::create_dir(to) {
        return fail(e.to_string());
    }
    let error = shell(&Op::Copy(v, to.into()), owner, g).error;
    Outcome { made: vec![to.into()], back: vec![Back::Remove(to.into())], error, ..Default::default() }
}
fn images(v: &[String], m: &crate::image::Make, g: &Gauge) -> Outcome {
    let (mut out, mut bad) = (Outcome::default(), vec![]);
    g.all.store(v.len() as u64, Relaxed);
    for p in v {
        if !g.go_on() {
            break;
        }
        *g.name.lock().unwrap() = name_of(p).into();
        let dir = parent(p);
        let to = join(&dir, &free_name(&dir, smooth_core::files::split(name_of(p)).0, m.kind.ext()));
        match crate::image::convert(p, &to, m) {
            Ok(()) => {
                out.back.push(Back::Remove(to.clone()));
                out.made.push(to);
            }
            Err(e) => {
                let _ = std::fs::remove_file(&to);
                bad.push(format!("{}: {}", name_of(p), e.message()));
            }
        }
        g.now.fetch_add(1, Relaxed);
    }
    out.error = (!bad.is_empty()).then(|| bad.join("; "));
    out
}
fn tree(dir: &str, name: &str, v: &[String]) -> Outcome {
    let top = join(dir, name);
    if Path::new(&top).exists() {
        return Outcome { error: Some(Error::from(ERROR_ALREADY_EXISTS.to_hresult()).message()), ..Default::default() };
    }
    let all = std::iter::once(top.clone()).chain(v.iter().map(|p| join(&top, p)));
    let error = all.into_iter().find_map(|p| std::fs::create_dir_all(p).err()).map(|e| e.to_string());
    Outcome { made: vec![top.clone()], back: vec![Back::Remove(top)], error, ..Default::default() }
}
fn shell(op: &Op, owner: isize, g: &Arc<Gauge>) -> Outcome {
    let log = Log::default();
    let done = (|| unsafe {
        let f: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        let mut flags = FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR;
        match op {
            // Into the bin without a question; where there is no bin, with one.
            Op::Delete(_, false) => flags |= FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FILEOPERATION_FLAGS(FOFX_RECYCLEONDELETE.0 as _),
            Op::Delete(_, true) => flags = FILEOPERATION_FLAGS(0),
            Op::Copy(v, to) if v.iter().any(|p| parent(p).eq_ignore_ascii_case(to)) => flags |= FOF_RENAMEONCOLLISION,
            Op::NewFolder(..) | Op::NewFile(..) => flags |= FOF_RENAMEONCOLLISION,
            // The questions were asked before.
            Op::Put { over: true, .. } => flags |= FOF_NOCONFIRMATION,
            _ => {}
        }
        f.SetOperationFlags(flags)?;
        if owner != 0 {
            f.SetOwnerWindow(hwnd(owner))?;
        }
        let bar: IOperationsProgressDialog = Bar(g.clone()).into();
        f.SetProgressDialog(&bar)?;
        let sink: IFileOperationProgressSink = Sink(log.clone()).into();
        f.Advise(&sink)?;
        match op {
            Op::Copy(v, to) => {
                let to = item(to)?;
                v.iter().try_for_each(|p| f.CopyItem(&item(p)?, &to, None, None))?;
            }
            Op::Move(v, to) => {
                let to = item(to)?;
                v.iter().try_for_each(|p| f.MoveItem(&item(p)?, &to, None, None))?;
            }
            Op::Put { cut, items, .. } => {
                for i in items {
                    let (from, to) = (item(&i.from)?, item(&i.dir)?);
                    let name = i.name.as_ref().map(HSTRING::from);
                    let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
                    if *cut {
                        f.MoveItem(&from, &to, name, None)?;
                    } else {
                        f.CopyItem(&from, &to, name, None)?;
                    }
                }
            }
            Op::Delete(v, _) => v.iter().try_for_each(|p| f.DeleteItem(&item(p)?, None))?,
            Op::Rename(v) => v.iter().try_for_each(|(p, n)| f.RenameItem(&item(p)?, &HSTRING::from(n), None))?,
            Op::NewFolder(d, v) => {
                let d = item(d)?;
                v.iter().try_for_each(|n| f.NewItem(&d, FILE_ATTRIBUTE_DIRECTORY.0, &HSTRING::from(n), None, None))?;
            }
            Op::NewFile(d, n) => f.NewItem(&item(d)?, FILE_ATTRIBUTE_NORMAL.0, &HSTRING::from(n), None, None)?,
            _ => {}
        }
        f.PerformOperations()
    })();
    let mut out = std::mem::take(&mut log.borrow_mut().1);
    // The shell has already told about its own failures, and a cancelled one is no failure.
    if let Err(e) = done {
        const CANCELLED: [u32; 3] = [0x800704C7, 0x80270000, 0x80004004];
        if !CANCELLED.contains(&(e.code().0 as u32)) {
            out.error = Some(e.message());
        }
    }
    if g.check.load(Relaxed) && !g.cancelled.load(Relaxed) && matches!(op, Op::Copy(..) | Op::Put { cut: false, .. }) {
        let pairs: Vec<_> = std::mem::take(&mut log.borrow_mut().2).into_iter().filter(|p| Path::new(&p.0).is_file()).collect();
        let bad = bulk::check(&pairs, g);
        if !bad.is_empty() {
            let more = if bad.len() > 3 { format!(" +{}", bad.len() - 3) } else { String::new() };
            out.broken = Some(format!("{}{more}", bad[..bad.len().min(3)].join(", ")));
        } else if !g.cancelled.load(Relaxed) {
            out.checked = pairs.len();
        }
    }
    out
}
fn rename(v: &[(String, String)], owner: isize, g: &Arc<Gauge>) -> Outcome {
    let old: std::collections::HashSet<String> = v.iter().map(|x| x.0.to_lowercase()).collect();
    let crossed = v.iter().any(|(p, n)| {
        let to = join(&parent(p), n).to_lowercase();
        to != p.to_lowercase() && old.contains(&to)
    });
    if !crossed {
        return shell(&Op::Rename(v.to_vec()), owner, g);
    }
    // Names that change places go through names nobody has.
    let mark = format!("~{:x}~", std::process::id());
    let first: Vec<_> = v.iter().enumerate().map(|(i, (p, _))| (p.clone(), format!("{mark}{i}"))).collect();
    let a = shell(&Op::Rename(first.clone()), owner, g);
    if a.error.is_some() || a.made.len() != v.len() {
        let u = undo(&a.back, owner, g);
        return Outcome { error: a.error.or(u.error), ..Default::default() };
    }
    let second = first.iter().zip(v).map(|((p, t), (_, n))| (join(&parent(p), t), n.clone())).collect();
    let mut b = shell(&Op::Rename(second), owner, g);
    b.back.extend(a.back);
    b
}
/// The steps are in the order in which they have to be undone when they come from `rename`;
/// the others do not depend on each other.
fn undo(v: &[Back], owner: isize, g: &Arc<Gauge>) -> Outcome {
    let mut out = Outcome::default();
    let mut fail = |e: String| out.error = Some(e);
    let gone: Vec<String> = v.iter().filter_map(|b| if let Back::Remove(p) = b { Some(p.clone()) } else { None }).collect();
    let mut made = vec![];
    for b in v {
        let (from, to) = match b {
            Back::Remove(_) => continue,
            Back::Return(a, b) | Back::Restore(a, b) => (a, b),
        };
        if Path::new(to).exists() && !from.eq_ignore_ascii_case(to) {
            fail(format!("{to}: {}", Error::from(ERROR_ALREADY_EXISTS.to_hresult()).message()));
            continue;
        }
        let r = std::fs::create_dir_all(parent(to)).and_then(|_| match std::fs::rename(from, to) {
            // Another disk: the shell shows how far it is.
            Err(e) if e.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE.0 as i32) => {
                let o = shell(&Op::Move(vec![from.clone()], parent(to)), owner, g);
                let moved = join(&parent(to), name_of(from));
                match o.error {
                    Some(e) => Err(std::io::Error::other(e)),
                    None if !moved.eq_ignore_ascii_case(to) => std::fs::rename(moved, to),
                    None => Ok(()),
                }
            }
            r => r,
        });
        match r {
            Ok(()) => {
                // The bin keeps a note about each file next to it: `$R…` and `$I…`.
                if let (Back::Restore(..), Some(rest)) = (b, name_of(from).strip_prefix("$R")) {
                    let _ = std::fs::remove_file(join(&parent(from), &format!("$I{rest}")));
                }
                made.push(to.clone());
            }
            Err(e) => fail(e.to_string()),
        }
    }
    if !gone.is_empty() {
        let o = shell(&Op::Delete(gone, false), owner, g);
        out.error = out.error.or(o.error);
    }
    out.made = made;
    out
}
/// Windows has a program for archives.
fn zip(from: &[String], to: &str, g: &Gauge) -> Outcome {
    use std::io::{Read, Write};
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    let fail = |e: String| Outcome { error: Some(e), ..Default::default() };
    if Path::new(to).exists() {
        return fail(ERROR_FILE_EXISTS.to_hresult().message());
    }
    // The tar of Windows falls over names in other letters than those of the system's language.
    let shell = Path::new(&std::env::var("SystemRoot").unwrap_or_default()).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut c = std::process::Command::new(shell);
    let line = "& ([scriptblock]::Create($env:SHELLY_ZIP))";
    c.args(["-NoProfile", "-NonInteractive", "-Command", line]).env("SHELLY_ZIP", include_str!("zip.ps1"));
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
    let mut p = match c.spawn() {
        Ok(p) => p,
        Err(e) => return fail(e.to_string()),
    };
    let names = [to].into_iter().chain(from.iter().map(String::as_str)).collect::<Vec<_>>().join("\0");
    // Closing it is the sign that there is no more.
    let told = p.stdin.take().map(|mut i| i.write_all(names.as_bytes()));
    let ok = loop {
        match p.try_wait() {
            Ok(Some(s)) => break s.success() && matches!(told, Some(Ok(()))),
            Ok(None) if g.go_on() => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = p.kill();
                let _ = p.wait();
                let _ = std::fs::remove_file(to);
                return Outcome::default();
            }
        }
    };
    if !ok {
        let mut b = vec![];
        let _ = p.stdout.take().map(|mut o| o.read_to_end(&mut b));
        let _ = std::fs::remove_file(to);
        let e = String::from_utf8_lossy(&b).trim().to_string();
        return fail(if e.is_empty() { E_FAIL.message() } else { e });
    }
    Outcome { made: vec![to.into()], back: vec![Back::Remove(to.into())], ..Default::default() }
}
/// A name nobody has in this folder yet: `Archive (2).zip`.
pub fn free_name(dir: &str, stem: &str, ext: &str) -> String {
    (1..).map(|i| if i == 1 { format!("{stem}{ext}") } else { format!("{stem} ({i}){ext}") }).find(|n| !Path::new(&join(dir, n)).exists()).unwrap()
}

// ---- Clipboard and dragging ---------------------------------------------------------------------

/// The same object Explorer would hand out.
pub fn data(paths: &[String]) -> Result<IDataObject> {
    unsafe { items(paths)?.BindToHandler(None, &BHID_DataObject) }
}
/// What is seen under the pointer while this is dragged: premultiplied pixels, and where the pointer holds them.
pub fn dress(d: &IDataObject, (w, h): (i32, i32), bgra: &[u8], grip: (i32, i32)) -> Result<()> {
    if bgra.len() != (w * h * 4) as usize {
        return Err(E_INVALIDARG.into());
    }
    unsafe {
        let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(None, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
        let helper: Result<IDragSourceHelper> = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER);
        let image = SHDRAGIMAGE { sizeDragImage: SIZE { cx: w, cy: h }, ptOffset: POINT { x: grip.0, y: grip.1 }, hbmpDragImage: bmp, crColorKey: COLORREF(u32::MAX) };
        // When it is taken, the picture belongs to the helper.
        let r = helper.and_then(|x| x.InitializeFromBitmap(&image, d));
        if r.is_err() {
            let _ = DeleteObject(bmp.into());
        }
        r
    }
}
fn items(paths: &[String]) -> Result<IShellItemArray> {
    unsafe {
        let ids: Vec<_> = paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p)) as *const Common::ITEMIDLIST).filter(|p| !p.is_null()).collect();
        if ids.is_empty() {
            return Err(E_FAIL.into());
        }
        let all = SHCreateShellItemArrayFromIDLists(&ids);
        ids.iter().for_each(|p| ILFree(Some(*p)));
        all
    }
}
fn effect_format() -> u16 {
    unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) as u16 }
}
fn format(cf: u16) -> FORMATETC {
    FORMATETC { cfFormat: cf, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}
pub fn copy(paths: &[String], cut: bool) -> Result<()> {
    unsafe {
        let d = data(paths)?;
        let g = GlobalAlloc(GMEM_MOVEABLE, 4)?;
        let p = GlobalLock(g) as *mut u32;
        if p.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        *p = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
        let _ = GlobalUnlock(g);
        d.SetData(&format(effect_format()), &STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, ..Default::default() }, true)?;
        OleSetClipboard(&d)?;
        // What was copied outlives this program.
        if !cut {
            let _ = OleFlushClipboard();
        }
        Ok(())
    }
}
/// The files in a data object, and whether they were cut.
pub fn files(d: &IDataObject) -> (Vec<String>, bool) {
    unsafe {
        let mut v = vec![];
        if let Ok(mut m) = d.GetData(&format(CF_HDROP.0)) {
            if m.tymed == TYMED_HGLOBAL.0 as u32 {
                let h = HDROP(m.u.hGlobal.0);
                for i in 0..DragQueryFileW(h, u32::MAX, None) {
                    let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                    DragQueryFileW(h, i, Some(&mut b));
                    v.push(text(&b));
                }
            }
            ReleaseStgMedium(&mut m);
        }
        let mut cut = false;
        if let Ok(mut m) = d.GetData(&format(effect_format())) {
            if m.tymed == TYMED_HGLOBAL.0 as u32 {
                let p = GlobalLock(m.u.hGlobal) as *const u32;
                cut = !p.is_null() && GlobalSize(m.u.hGlobal) >= 4 && *p & DROPEFFECT_MOVE.0 != 0 && *p & DROPEFFECT_COPY.0 == 0;
                let _ = GlobalUnlock(m.u.hGlobal);
            }
            ReleaseStgMedium(&mut m);
        }
        (v, cut)
    }
}
pub fn has_files(d: &IDataObject) -> bool {
    unsafe { d.QueryGetData(&format(CF_HDROP.0)).is_ok() }
}
pub fn pasted() -> (Vec<String>, bool) {
    unsafe { OleGetClipboard() }.map(|d| files(&d)).unwrap_or_default()
}
/// After a cut was pasted there is nothing left to paste.
pub fn forget() {
    unsafe {
        let _ = OleSetClipboard(None);
    }
}

// ---- Menus and windows of the shell -------------------------------------------------------------

/// Menus as dark as the rest. Windows has the switch, but tells nobody.
pub fn dark_menus(dark: bool) {
    use windows::Win32::System::LibraryLoader::*;
    unsafe {
        let Ok(m) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let Some(f) = GetProcAddress(m, PCSTR(135 as *const u8)) {
            let set: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(if dark { 2 } else { 3 });
        }
        if let Some(f) = GetProcAddress(m, PCSTR(136 as *const u8)) {
            let flush: extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}

thread_local! {
    static OPEN: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}
/// For the window procedure: parts of the shell's menu are made only when they open.
pub fn menu_message(m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let c = OPEN.with_borrow(|o| o.clone())?;
    unsafe {
        if let Ok(c) = c.cast::<IContextMenu3>() {
            let mut r = LRESULT(0);
            c.HandleMenuMsg2(m, w, l, Some(&mut r)).ok()?;
            return Some(r);
        }
        c.cast::<IContextMenu2>().ok()?.HandleMenuMsg(m, w, l).ok()?;
        Some(LRESULT(0))
    }
}

/// One line of a menu; an empty name is a line between two groups.
pub struct Line {
    pub name: String,
    pub on: bool,
    pub grey: bool,
    /// A dot in this colour, `0xrrggbb`.
    pub dot: Option<u32>,
}
impl Line {
    pub fn new(name: impl Into<String>) -> Line {
        Line { name: name.into(), on: false, grey: false, dot: None }
    }
}
#[derive(Debug, PartialEq)]
pub enum Picked {
    Nothing,
    /// One of the lines we put there.
    Ours(usize),
    /// The shell's own, by its name in every language.
    Verb(String),
    /// The shell has done it.
    Done,
}
/// Tell the taskbar how far a window is with its work, 0..=1; `None` when it is done.
pub fn progress(win: isize, v: Option<f32>) {
    thread_local!(static BAR: Option<ITaskbarList3> = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_ALL).ok() });
    BAR.with(|b| unsafe {
        let _ = match (b, v) {
            (Some(b), Some(v)) => b.SetProgressValue(hwnd(win), (v.clamp(0.0, 1.0) * 1000.0) as u64, 1000),
            (Some(b), None) => b.SetProgressState(hwnd(win), TBPF_NOPROGRESS),
            _ => Ok(()),
        };
    });
}
/// A round dot for a line of a menu, `size` pixels wide and high.
fn dot(rgb: u32, size: i32) -> Option<HBITMAP> {
    unsafe {
        let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let b = CreateDIBSection(None, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        let (mid, r) = ((size - 1) as f32 / 2.0, size as f32 * 0.39);
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = ((i as i32 % size) as f32 - mid, (i as i32 / size) as f32 - mid);
            let a = (r - x.hypot(y) + 0.5).clamp(0.0, 1.0);
            let c = |s: u32| ((rgb >> s & 255) as f32 * a) as u32;
            *p = ((a * 255.0) as u32) << 24 | c(16) << 16 | c(8) << 8 | c(0);
        }
        Some(b)
    }
}
/// Our lines, and below them those of the shell for these files.
pub fn menu(owner: isize, at: (i32, i32), lines: &[Line], paths: &[String]) -> Picked {
    const SHELL: u32 = 1000;
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return Picked::Nothing };
        let mut dots = vec![];
        for (i, l) in lines.iter().enumerate() {
            let mut f = if l.name.is_empty() { MF_SEPARATOR } else { MF_STRING };
            if l.on {
                f |= MF_CHECKED;
            }
            if l.grey {
                f |= MF_GRAYED;
            }
            let _ = AppendMenuW(m, f, i + 1, &HSTRING::from(&l.name));
            if let Some(b) = l.dot.and_then(|c| dot(c, GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(hwnd(owner)).max(96)))) {
                let _ = SetMenuItemInfoW(m, i as u32, true, &MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_BITMAP, hbmpItem: b, ..Default::default() });
                dots.push(b);
            }
        }
        let shell: Option<IContextMenu> = if paths.is_empty() { None } else { items(paths).and_then(|a| a.BindToHandler(None, &BHID_SFUIObject)).ok() };
        if let Some(c) = &shell {
            let _ = c.QueryContextMenu(m, lines.len() as u32, SHELL, 0x7fff, CMF_NORMAL | CMF_CANRENAME | CMF_EXPLORE);
        }
        OPEN.set(shell.clone());
        let _ = SetForegroundWindow(hwnd(owner));
        let id = TrackPopupMenuEx(m, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.0, at.1, hwnd(owner), None).0 as u32;
        OPEN.set(None);
        let out = match (id, &shell) {
            (0, _) => Picked::Nothing,
            (i, _) if i < SHELL => Picked::Ours(i as usize - 1),
            (i, Some(c)) => {
                let n = (i - SHELL) as usize;
                let mut b = [0u16; 128];
                let _ = c.GetCommandString(n, GCS_VERBW, None, PSTR(b.as_mut_ptr() as _), b.len() as u32);
                let verb = text(&b).to_lowercase();
                if ["rename", "delete", "cut", "copy", "paste", "open"].contains(&verb.as_str()) {
                    Picked::Verb(verb)
                } else {
                    let dir = HSTRING::from(parent(&paths[0]));
                    let narrow: Vec<u8> = parent(&paths[0]).bytes().chain([0]).collect();
                    let call = CMINVOKECOMMANDINFOEX {
                        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                        fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
                        hwnd: hwnd(owner),
                        lpVerb: PCSTR(n as *const u8),
                        lpVerbW: PCWSTR(n as *const u16),
                        lpDirectory: PCSTR(narrow.as_ptr()),
                        lpDirectoryW: PCWSTR(dir.as_ptr()),
                        nShow: SW_SHOWNORMAL.0,
                        ptInvoke: POINT { x: at.0, y: at.1 },
                        ..Default::default()
                    };
                    let _ = c.InvokeCommand(&call as *const _ as *const CMINVOKECOMMANDINFO);
                    Picked::Done
                }
            }
            _ => Picked::Nothing,
        };
        let _ = DestroyMenu(m);
        for b in dots {
            let _ = DeleteObject(b.into());
        }
        out
    }
}
/// The window with everything Windows knows about these files.
pub fn properties(owner: isize, paths: &[String]) {
    unsafe {
        if let [one] = paths {
            let _ = SHObjectProperties(Some(hwnd(owner)), SHOP_FILEPATH, &HSTRING::from(one), None);
        } else if let Ok(d) = data(paths) {
            let _ = SHMultiFileProperties(&d, 0);
        }
    }
}
/// Open with the program made for it, in the folder it is in.
pub fn open(owner: isize, path: &str) -> std::result::Result<(), String> {
    unsafe {
        let (p, d) = (HSTRING::from(path), HSTRING::from(parent(path)));
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            hwnd: hwnd(owner),
            lpFile: PCWSTR(p.as_ptr()),
            lpDirectory: PCWSTR(d.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // Without a program for it Windows asks for one by itself.
        match ShellExecuteExW(&mut i) {
            Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(e.message()),
            _ => Ok(()),
        }
    }
}

/// What a file says about itself: the size of a picture, how long a video is.
pub fn details(path: &str) -> Vec<(PROPERTYKEY, String)> {
    use windows::Win32::Storage::EnhancedStorage::*;
    unsafe {
        let Ok(i) = item(path).and_then(|i| i.cast::<IShellItem2>()) else { return vec![] };
        let Ok(s) = i.GetPropertyStore::<IPropertyStore>(GPS_DEFAULT) else { return vec![] };
        [
            PKEY_ItemTypeText,
            PKEY_Image_Dimensions,
            PKEY_Video_FrameWidth,
            PKEY_Video_FrameHeight,
            PKEY_Video_FrameRate,
            PKEY_Media_Duration,
            PKEY_Video_TotalBitrate,
            PKEY_Audio_SampleRate,
            PKEY_Audio_ChannelCount,
            PKEY_Document_PageCount,
        ]
        .into_iter()
        .filter_map(|k| {
            let v = s.GetValue(&k).ok()?;
            let t = take(PSFormatForDisplayAlloc(&k, &v, PDFF_DEFAULT).ok()?);
            // Marks for the direction of writing are of no use here.
            let t: String = t.chars().filter(|c| !('\u{200e}'..='\u{200f}').contains(c) && !('\u{202a}'..='\u{202e}').contains(c)).collect();
            (!t.trim().is_empty()).then_some((k, t))
        })
        .collect()
    }
}
/// The beginning of a file that holds text.
pub fn beginning(path: &str, max: usize) -> Option<String> {
    use std::io::Read;
    let mut b = vec![];
    std::fs::File::open(path).ok()?.take(max as u64).read_to_end(&mut b).ok()?;
    if let Some(u) = b.strip_prefix(&[0xff, 0xfe]) {
        return Some(String::from_utf16_lossy(&u.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()));
    }
    if b.contains(&0) {
        return None;
    }
    let b = b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&b);
    match std::str::from_utf8(b) {
        Ok(s) => Some(s.into()),
        // Cut in the middle of a letter.
        Err(e) if e.valid_up_to() + 4 > b.len() => Some(String::from_utf8_lossy(&b[..e.valid_up_to()]).into()),
        Err(_) => unsafe {
            use windows::Win32::Globalization::*;
            let mut w = vec![0u16; b.len()];
            let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w));
            Some(String::from_utf16_lossy(&w[..n.max(0) as usize]))
        },
    }
}

// ---- Hearing about changes ----------------------------------------------------------------------

/// Tells when something changes in one of a few folders.
pub struct Watch {
    want: std::sync::Arc<std::sync::Mutex<(Vec<String>, bool)>>,
    event: isize,
    idle: isize,
}
impl Watch {
    pub fn new(post: impl Fn(String) + Send + 'static) -> Result<Watch> {
        unsafe {
            let w = Watch { want: Default::default(), event: CreateEventA_()?, idle: CreateEventA_()? };
            let (want, event, idle) = (w.want.clone(), w.event, w.idle);
            util::thread("watch", move || {
                let mut on: Vec<(HANDLE, String)> = vec![];
                loop {
                    let all: Vec<HANDLE> = [HANDLE(event as _)].into_iter().chain(on.iter().map(|x| x.0)).collect();
                    let r = windows::Win32::System::Threading::WaitForMultipleObjects(&all, false, u32::MAX).0 as usize;
                    if r == 0 {
                        let (list, hold) = want.lock().unwrap().clone();
                        let list = if hold { vec![] } else { list };
                        on.retain(|(h, p)| {
                            let keep = list.contains(p);
                            if !keep {
                                let _ = FindCloseChangeNotification(*h);
                            }
                            keep
                        });
                        for p in list {
                            if on.len() < 60 && !on.iter().any(|x| x.1 == p) {
                                let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
                                if let Ok(h) = FindFirstChangeNotificationW(&HSTRING::from(&p), false, what) {
                                    on.push((h, p));
                                }
                            }
                        }
                        if hold {
                            let _ = windows::Win32::System::Threading::SetEvent(HANDLE(idle as _));
                        }
                    } else if r <= on.len() {
                        post(on[r - 1].1.clone());
                        // A file that is being written would otherwise keep everybody busy.
                        std::thread::sleep(std::time::Duration::from_millis(150));
                        if FindNextChangeNotification(on[r - 1].0).is_err() {
                            let _ = FindCloseChangeNotification(on.remove(r - 1).0);
                        }
                    } else {
                        // One of the handles went bad; begin again with those that are wanted.
                        on.drain(..).for_each(|(h, _)| {
                            let _ = FindCloseChangeNotification(h);
                        });
                        std::thread::sleep(std::time::Duration::from_secs(1));
                        let _ = windows::Win32::System::Threading::SetEvent(HANDLE(event as _));
                    }
                }
            });
            Ok(w)
        }
    }
    fn ring(&self) {
        unsafe {
            let _ = windows::Win32::System::Threading::SetEvent(HANDLE(self.event as _));
        }
    }
    /// Disks are not watched as a whole when they are only shown.
    pub fn set(&self, dirs: Vec<String>) {
        self.want.lock().unwrap().0 = dirs;
        self.ring();
    }
    /// Let go of every folder: Windows does not rename one that has a watched folder inside.
    pub fn hold(&self, on: bool) {
        self.want.lock().unwrap().1 = on;
        self.ring();
        if on {
            unsafe {
                windows::Win32::System::Threading::WaitForSingleObject(HANDLE(self.idle as _), 700);
            }
        }
    }
}
#[allow(non_snake_case)]
unsafe fn CreateEventA_() -> Result<isize> {
    unsafe { windows::Win32::System::Threading::CreateEventW(None, false, false, None).map(|h| h.0 as isize) }
}

/// Whether a drop from here to there is by habit a move: on the same disk.
pub fn same_disk(a: &str, b: &str) -> bool {
    let root = |p: &str| {
        let mut p = p.to_string();
        while !p.is_empty() && !is_root(&p) {
            p = parent(&p);
        }
        p.to_lowercase()
    };
    root(a) == root(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn place(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("shelly-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().into_owned()
    }
    fn names(d: &str) -> Vec<String> {
        let mut v: Vec<_> = list(d).unwrap().into_iter().map(|e| e.name).collect();
        v.sort();
        v
    }
    fn ole() {
        unsafe { OleInitialize(None).unwrap() };
    }
    #[test]
    fn copy_move_and_undo() {
        ole();
        let d = place("copy");
        let (a, b) = (join(&d, "a"), join(&d, "b"));
        std::fs::create_dir_all(join(&a, "in")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(join(&a, "in\\x.txt"), "x").unwrap();
        std::fs::write(join(&a, "y.txt"), "y").unwrap();
        let from = vec![join(&a, "in"), join(&a, "y.txt")];
        let o = run(&Op::Copy(from.clone(), b.clone()), 0, &Default::default());
        assert_eq!((o.error.clone(), names(&b)), (None, vec!["in".to_string(), "y.txt".into()]));
        assert_eq!(o.back.len(), 2, "{o:?}");
        assert_eq!(run(&Op::Undo(o.back), 0, &Default::default()).error, None);
        assert_eq!(names(&b), Vec::<String>::new());
        let o = run(&Op::Move(from, b.clone()), 0, &Default::default());
        assert_eq!((names(&a), names(&b)), (vec![], vec!["in".to_string(), "y.txt".into()]));
        assert_eq!(run(&Op::Undo(o.back), 0, &Default::default()).error, None);
        assert_eq!((names(&a), names(&b)), (vec!["in".to_string(), "y.txt".into()], vec![]));
        assert_eq!(std::fs::read_to_string(join(&a, "in\\x.txt")).unwrap(), "x");
        // Into its own folder: a second one with another name.
        let o = run(&Op::Copy(vec![join(&a, "y.txt")], a.clone()), 0, &Default::default());
        assert_eq!((o.made.len(), names(&a).len()), (1, 3));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn names_change_places() {
        ole();
        let d = place("names");
        for n in ["1.txt", "2.txt"] {
            std::fs::write(join(&d, n), n).unwrap();
        }
        let o = run(&Op::Rename(vec![(join(&d, "1.txt"), "2.txt".into()), (join(&d, "2.txt"), "1.txt".into())]), 0, &Default::default());
        assert_eq!((o.error.clone(), names(&d)), (None, vec!["1.txt".to_string(), "2.txt".into()]));
        assert_eq!(std::fs::read_to_string(join(&d, "1.txt")).unwrap(), "2.txt");
        assert_eq!(run(&Op::Undo(o.back), 0, &Default::default()).error, None);
        assert_eq!(std::fs::read_to_string(join(&d, "1.txt")).unwrap(), "1.txt");
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn new_deleted_and_back_again() {
        ole();
        let d = place("bin");
        let o = run(&Op::NewFolder(d.clone(), vec!["n".into(), "второй".into()]), 0, &Default::default());
        assert_eq!(o.made, [join(&d, "n"), join(&d, "второй")]);
        assert_eq!(run(&Op::Undo(o.back), 0, &Default::default()).error, None);
        assert!(names(&d).is_empty());
        run(&Op::NewFolder(d.clone(), vec!["n".into()]), 0, &Default::default());
        std::fs::write(join(&d, "n\\k.txt"), "k").unwrap();
        let o = run(&Op::Delete(vec![join(&d, "n")], false), 0, &Default::default());
        assert_eq!((o.error.clone(), names(&d)), (None, vec![]));
        assert_eq!(o.back.len(), 1, "{o:?}");
        assert_eq!(run(&Op::Undo(o.back), 0, &Default::default()).error, None);
        assert_eq!(std::fs::read_to_string(join(&d, "n\\k.txt")).unwrap(), "k");
        let o = run(&Op::Zip(vec![join(&d, "n")], join(&d, "n.zip")), 0, &Default::default());
        assert_eq!((o.error, names(&d)), (None, vec!["n".to_string(), "n.zip".into()]));
        assert_eq!(free_name(&d, "n", ".zip"), "n (2).zip");
        assert_eq!(weight(&d, &|| false).map(|w| w > 1), Some(true));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
