//! Looking after the computer: who keeps a file busy, what may be swept away, what starts together with
//! Windows, what a removed program left behind, and how the disks are.
use crate::util::{self, reg_bytes, reg_keys, reg_text, reg_u32, trial};
use smooth_core::removal::{self, Entry};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::RestartManager::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHQueryRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHQUERYRBINFO};

type Stop<'a> = &'a (dyn Fn() -> bool + Sync);

// ---- Who keeps it busy ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub pid: u32,
    pub name: String,
    pub exe: String,
    /// The desktop or a service: nothing to be ended from here.
    pub system: bool,
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationFile(file: HANDLE, status: *mut [usize; 2], out: *mut core::ffi::c_void, size: u32, class: i32) -> i32;
}
/// Everybody who has this very file or folder open.
fn users_of(p: &Path) -> Vec<u32> {
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let Ok(h) = CreateFileW(&HSTRING::from(p), FILE_READ_ATTRIBUTES.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) else { return vec![] };
        // FileProcessIdsUsingFileInformation: a count, and as many numbers.
        let (mut b, mut st) = (vec![0usize; 1024], [0; 2]);
        let r = NtQueryInformationFile(h, &mut st, b.as_mut_ptr() as _, (b.len() * 8) as u32, 47);
        let _ = CloseHandle(h);
        if r < 0 {
            return vec![];
        }
        let n = (b[0] as u32 as usize).min(b.len() - 1);
        b[1..=n].iter().map(|p| *p as u32).collect()
    }
}
/// The programs that use one of these files, or something in these folders.
pub fn holders(paths: &[String], stop: Stop) -> Vec<Holder> {
    let (mut files, mut dirs, mut left) = (vec![], vec![], paths.iter().map(PathBuf::from).collect::<Vec<_>>());
    while let Some(p) = left.pop() {
        // In a huge folder the first thousands have to do.
        if stop() || files.len() + dirs.len() >= 6000 {
            break;
        }
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
                left.extend(std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| e.path()));
            }
            dirs.push(p);
        } else {
            files.push(p);
        }
    }
    let mut pids: Vec<u32> = dirs.iter().chain(&files).take_while(|_| !stop()).flat_map(|d| users_of(d)).collect();
    pids.extend(manager(&files));
    pids.sort_unstable();
    pids.dedup();
    let me = std::process::id();
    pids.retain(|p| *p > 4 && *p != me);
    let one = |pid| {
        let exe = util::process_path(pid).unwrap_or_default();
        let name = if exe.is_empty() { format!("PID {pid}") } else { crate::wins::describe(&exe) };
        let windows = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
        let system = exe.is_empty() || crate::wins::is_shell(pid) || exe.to_lowercase().starts_with(&windows) && exe.to_lowercase().ends_with(r"\svchost.exe");
        Holder { pid, name, exe, system }
    };
    pids.into_iter().map(one).collect()
}
/// What the Restart Manager of Windows knows. It also sees programs that run from a file.
fn manager(files: &[PathBuf]) -> Vec<u32> {
    if files.is_empty() {
        return vec![];
    }
    let names: Vec<HSTRING> = files.iter().map(|f| HSTRING::from(f.as_path())).collect();
    let names: Vec<PCWSTR> = names.iter().map(|n| PCWSTR(n.as_ptr())).collect();
    unsafe {
        let (mut s, mut key) = (0u32, [0u16; 64]);
        if RmStartSession(&mut s, None, PWSTR(key.as_mut_ptr())).is_err() {
            return vec![];
        }
        let mut out = vec![];
        if RmRegisterResources(s, Some(&names), None, None).is_ok() {
            let (mut need, mut why) = (0u32, 0u32);
            let mut v = vec![RM_PROCESS_INFO::default(); 64];
            for _ in 0..4 {
                let mut n = v.len() as u32;
                let r = RmGetList(s, &mut need, &mut n, Some(v.as_mut_ptr()), &mut why);
                if r == ERROR_MORE_DATA {
                    v.resize(need as usize + 16, Default::default());
                    continue;
                }
                if r.is_ok() {
                    out = v[..n as usize].iter().map(|p| p.Process.dwProcessId).collect();
                }
                break;
            }
        }
        let _ = RmEndSession(s);
        out
    }
}
/// Asks a program to close its windows. `false`: it has none.
pub fn ask_to_close(pid: u32) -> bool {
    let v: Vec<_> = crate::wins::Lister::default().list().into_iter().filter(|w| w.pid == pid).collect();
    v.iter().for_each(|w| crate::wins::close(w.hwnd));
    !v.is_empty()
}

// ---- What may go ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Junk {
    Temp,
    WindowsTemp,
    Reports,
    Shaders,
    Adobe,
    Downloads,
    Empty,
    Bin,
}
pub const JUNK: [Junk; 8] = [Junk::Temp, Junk::WindowsTemp, Junk::Reports, Junk::Shaders, Junk::Bin, Junk::Adobe, Junk::Downloads, Junk::Empty];
#[derive(Clone, Debug, Default)]
pub struct Heap {
    pub files: u64,
    pub size: u64,
    pub paths: Vec<PathBuf>,
}
const DAY: u64 = 86_400;
fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute() && p.components().count() > 1)
}
/// Size, number of files and the seconds since anything in there changed.
fn measure(p: &Path, stop: Stop) -> Option<(u64, u64, u64)> {
    let age = |m: &std::fs::Metadata| {
        let newest = m.last_write_time().max(m.creation_time());
        (util::now() as u64).saturating_sub((newest / 10_000_000).saturating_sub(11_644_473_600))
    };
    let (mut size, mut files, mut young) = (0, 0, u64::MAX);
    let mut left = vec![p.to_path_buf()];
    while let Some(p) = left.pop() {
        if stop() {
            return None;
        }
        let m = std::fs::symlink_metadata(&p).ok()?;
        young = young.min(age(&m));
        if !m.is_dir() {
            size += m.len();
            files += 1;
        } else if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
            // What cannot be looked into is not judged.
            left.extend(std::fs::read_dir(&p).ok()?.flatten().map(|e| e.path()));
        }
    }
    Some((size, files, young))
}
/// What lies directly in `dir` and was not touched for so long, as a whole.
fn resting(dir: &Path, age: u64, stop: Stop) -> Heap {
    let mut h = Heap::default();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if stop() {
            break;
        }
        if e.file_name().eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        if let Some((size, files, _)) = measure(&e.path(), stop).filter(|m| m.2 >= age) {
            h.size += size;
            h.files += files;
            h.paths.push(e.path());
        }
    }
    h
}
/// Folders with nothing in them but such folders. Only the topmost ones.
fn hollow(dir: &Path, stop: Stop) -> Vec<PathBuf> {
    fn look(p: &Path, out: &mut Vec<PathBuf>, stop: Stop, deep: usize) -> bool {
        let (mut empty, from) = (true, out.len());
        let Ok(d) = std::fs::read_dir(p) else { return false };
        for e in d {
            let Some((e, m)) = e.ok().and_then(|e| Some((e.metadata().ok()?, e))).map(|(m, e)| (e, m)) else {
                empty = false;
                continue;
            };
            // Hidden folders, links and parts of the system are somebody's.
            let odd = FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0;
            let below = m.is_dir() && m.file_attributes() & odd == 0 && deep < 100 && !stop();
            empty &= below && look(&e.path(), out, stop, deep + 1);
        }
        if empty && deep > 0 {
            out.truncate(from);
            out.push(p.into());
        }
        empty
    }
    let mut out = vec![];
    look(dir, &mut out, stop, 0);
    out
}
/// No program looks after its empty folders there, or it misses them.
pub fn may_look_for_empty(dir: &str) -> bool {
    let d = dir.trim_end_matches('\\').to_lowercase();
    let sys = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "APPDATA", "LOCALAPPDATA"];
    let own = |v: &str| std::env::var(v).is_ok_and(|v| format!("{d}\\").starts_with(&format!("{}\\", v.to_lowercase())));
    let above = |v: &str| std::env::var(v).is_ok_and(|v| v.to_lowercase().starts_with(&format!("{d}\\")));
    !d.is_empty() && !sys.iter().any(|v| own(v) || above(v))
}
/// Programs of Adobe that use the cache.
pub fn adobe_runs() -> bool {
    let v = crate::wins::Lister::default().list();
    v.iter().filter_map(|w| util::process_path(w.pid)).any(|p| {
        let p = p.to_lowercase();
        ["adobe premiere", "afterfx", "adobe media encoder", "adobe audition"].iter().any(|n| p.contains(n))
    })
}
fn places(j: Junk) -> Vec<PathBuf> {
    let at = |v: &str, more: &[&str]| more.iter().filter_map(|m| Some(var(v)?.join(m))).collect::<Vec<_>>();
    match j {
        Junk::Temp => at("LOCALAPPDATA", &["Temp"]),
        Junk::WindowsTemp => at("SystemRoot", &["Temp"]),
        Junk::Reports => at("LOCALAPPDATA", &["CrashDumps", r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"]),
        Junk::Shaders => at("LOCALAPPDATA", &["D3DSCache", r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"AMD\DxCache"]),
        Junk::Adobe => at("APPDATA", &[r"Adobe\Common\Media Cache Files", r"Adobe\Common\Media Cache", r"Adobe\Common\Peak Files"]),
        Junk::Downloads => crate::apps::personal_dirs().into_iter().filter(|d| d.0 == crate::apps::DOWNLOADS).map(|d| d.1.into()).collect(),
        Junk::Empty | Junk::Bin => vec![],
    }
}
fn patience(j: Junk) -> u64 {
    match j {
        Junk::Temp | Junk::WindowsTemp => 2 * DAY,
        Junk::Shaders => 7 * DAY,
        Junk::Downloads => 90 * DAY,
        _ => 0,
    }
}
/// `dir` is where empty folders are looked for.
pub fn look(j: Junk, dir: &str, stop: Stop) -> Heap {
    match j {
        Junk::Bin => unsafe {
            let mut i = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
            let _ = SHQueryRecycleBinW(None, &mut i);
            Heap { files: i.i64NumItems as u64, size: i.i64Size as u64, paths: vec![] }
        },
        Junk::Empty if !may_look_for_empty(dir) => Heap::default(),
        Junk::Empty => {
            let paths = hollow(Path::new(dir), stop);
            Heap { files: paths.len() as u64, size: 0, paths }
        }
        _ => places(j).iter().fold(Heap::default(), |mut h, p| {
            let x = resting(p, patience(j), stop);
            h.paths.extend(x.paths);
            Heap { files: h.files + x.files, size: h.size + x.size, paths: h.paths }
        }),
    }
}
/// Away with it, for good. Looks again first, because meanwhile somebody may need it. Returns what is
/// gone. Old downloads are not for this: they go to the bin like any other file.
pub fn sweep(j: Junk, dir: &str, stop: Stop) -> u64 {
    if trial() && std::env::var_os("SHELLY_SWEEP").is_none() {
        return 0;
    }
    match j {
        Junk::Downloads => 0,
        Junk::Bin => {
            let size = look(j, dir, stop).size;
            let r = unsafe { SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) };
            if r.is_ok() {
                size
            } else {
                0
            }
        }
        Junk::Empty => {
            for p in look(j, dir, stop).paths {
                drop_empty(&p);
            }
            0
        }
        Junk::Adobe if adobe_runs() => 0,
        _ => places(j).iter().map(|p| sweep_in(p, patience(j), stop)).sum(),
    }
}
/// Takes away folders that are still empty, and nothing else.
fn drop_empty(p: &Path) {
    for e in std::fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
        drop_empty(&e.path());
    }
    let _ = std::fs::remove_dir(p);
}
fn sweep_in(dir: &Path, age: u64, stop: Stop) -> u64 {
    let mut gone = 0;
    for (n, p) in resting(dir, age, stop).paths.into_iter().enumerate() {
        if stop() {
            break;
        }
        let Some((size, ..)) = measure(&p, stop) else { continue };
        // Whatever is in use cannot be renamed. Without this, half of a folder could go.
        let away = dir.join(format!("~shelly-{}-{n}", std::process::id()));
        if std::fs::rename(&p, &away).is_err() {
            continue;
        }
        let done = if away.is_dir() { std::fs::remove_dir_all(&away) } else { std::fs::remove_file(&away) };
        if done.is_ok() {
            gone += size;
        } else {
            gone += size - measure(&away, stop).map_or(0, |m| m.0.min(size));
            let _ = std::fs::rename(&away, &p);
        }
    }
    gone
}

// ---- What starts with Windows --------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// In the registry: for this user, for everybody, for everybody in the 32-bit part.
    Run(u8),
    /// In the Startup folder of this user or of everybody.
    Folder(bool),
    /// A program from the Store, with its own switch.
    Store,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Starter {
    pub from: From,
    /// Its name in the list, or the key of a Store program.
    pub key: String,
    pub name: String,
    pub exe: String,
    pub command: String,
    pub on: bool,
    /// The program is no longer there.
    pub lost: bool,
}
impl Starter {
    /// Changing it needs the consent of an administrator.
    pub fn guarded(&self) -> bool {
        matches!(self.from, From::Run(1 | 2) | From::Folder(true))
    }
}
const RUN: [(HKEY, &str, &str); 3] = [
    (HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", "Run"),
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run", "Run"),
    (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run", "Run32"),
];
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

fn values(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k).is_ok() {
            let mut b = vec![0u16; 16_384];
            loop {
                let mut n = b.len() as u32;
                if RegEnumValueW(k, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                    break;
                }
                out.push(String::from_utf16_lossy(&b[..n as usize]));
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}
fn expand(s: &str) -> String {
    unsafe {
        let s = HSTRING::from(s);
        let mut b = vec![0u16; 4096];
        let n = windows::Win32::System::Environment::ExpandEnvironmentStringsW(&s, Some(&mut b)) as usize;
        if n == 0 || n > b.len() {
            s.to_string_lossy()
        } else {
            util::text(&b)
        }
    }
}
/// The first byte is even while it may start. Nothing written down means yes.
fn approved(root: HKEY, list: &str, name: &str) -> bool {
    reg_bytes(root, &format!("{APPROVED}\\{list}"), name).and_then(|b| b.first().copied()).is_none_or(|b| b & 1 == 0)
}
fn startup_dir(all: bool) -> Option<PathBuf> {
    Some(var(if all { "ProgramData" } else { "APPDATA" })?.join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
}
fn place_of(from: From) -> (HKEY, &'static str) {
    match from {
        From::Run(n) => (RUN[n as usize].0, RUN[n as usize].2),
        From::Folder(all) => (if all { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER }, "StartupFolder"),
        From::Store => (HKEY_CURRENT_USER, ""),
    }
}
pub fn starters() -> Vec<Starter> {
    let mut out = vec![];
    let title = |exe: &str, or: &str| if Path::new(exe).is_file() { crate::wins::describe(exe) } else { or.to_string() };
    for (n, (root, path, list)) in RUN.into_iter().enumerate() {
        for key in values(root, path) {
            let command = expand(&reg_text(root, path, &key).unwrap_or_default());
            if key.is_empty() || command.trim().is_empty() {
                continue;
            }
            let exe = removal::split(&command, |p| Path::new(p).is_file()).0;
            // `rundll32 something` is found by Windows itself.
            let lost = Path::new(&exe).is_absolute() && !Path::new(&exe).is_file();
            out.push(Starter { from: From::Run(n as u8), name: title(&exe, &key), on: approved(root, list, &key), exe, command, lost, key });
        }
    }
    for all in [false, true] {
        for e in startup_dir(all).and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            let key = e.file_name().to_string_lossy().into_owned();
            if key.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }
            let from = From::Folder(all);
            let (root, list) = place_of(from);
            let p = e.path().to_string_lossy().into_owned();
            out.push(Starter { from, name: util::file_stem(&p), on: approved(root, list, &key), exe: p.clone(), command: p, lost: false, key });
        }
    }
    for package in reg_keys(HKEY_CURRENT_USER, STORE) {
        for task in reg_keys(HKEY_CURRENT_USER, &format!("{STORE}\\{package}")) {
            let key = format!("{package}\\{task}");
            // 0 off, 1 off by the user, 2 on, 3 and 4 by the rules of a company.
            let Some(state @ 0..=2) = reg_u32(HKEY_CURRENT_USER, &format!("{STORE}\\{key}"), "State") else { continue };
            let name = package.split('_').next().unwrap_or(&package).rsplit('.').next().unwrap_or(&package).to_string();
            out.push(Starter { from: From::Store, name, on: state == 2, exe: String::new(), command: package.clone(), lost: false, key });
        }
    }
    out.sort_by_key(|s| (!s.on, s.name.to_lowercase()));
    out
}
/// Whether it may start from now on. Nothing is deleted: the Task Manager writes the same.
pub fn allow(s: &Starter, on: bool) -> std::result::Result<(), String> {
    if trial() {
        return Ok(());
    }
    if s.from == From::Store {
        return util::reg_set_u32(HKEY_CURRENT_USER, &format!("{STORE}\\{}", s.key), "State", if on { 2 } else { 1 }).map_err(|e| e.message());
    }
    let (root, list) = place_of(s.from);
    let path = format!("{APPROVED}\\{list}");
    let mut b = [0u8; 12];
    b[0] = if on { 2 } else { 3 };
    if !on {
        b[4..].copy_from_slice(&((util::now() as u64 + 11_644_473_600) * 10_000_000).to_le_bytes());
    }
    if !s.guarded() {
        return unsafe { RegSetKeyValueW(root, &HSTRING::from(path), &HSTRING::from(&s.key), REG_BINARY.0, Some(b.as_ptr() as _), 12) }.ok().map_err(|e| e.message());
    }
    // A name that could end the command early is not handed over.
    if s.key.contains(['"', '\\', '%', '\n', '\r']) {
        return Err(s.key.clone());
    }
    let hex: String = b.iter().map(|b| format!("{b:02x}")).collect();
    let reg = var("SystemRoot").unwrap_or_default().join(r"System32\reg.exe");
    if !util::run(&reg.to_string_lossy(), &format!(r#"add "HKLM\{path}" /v "{}" /t REG_BINARY /d {hex} /f"#, s.key), true) {
        return Err(Error::from_thread().message());
    }
    // It works by itself; what counts is what is written in the end.
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if approved(root, list, &s.key) == on {
            return Ok(());
        }
    }
    Err(String::new())
}

// ---- What a program left behind ------------------------------------------------------------------

/// Folders and shortcuts that carry the name of a program that is no longer there. `others` are still
/// installed: what could be theirs is not listed.
pub fn leftovers(e: &Entry, maker: &str, others: &[Entry], stop: Stop) -> Vec<(String, u64)> {
    let roots = |v: &str, more: &[&str]| more.iter().filter_map(|m| Some(var(v)?.join(m))).collect::<Vec<_>>();
    let mut at = vec![];
    at.extend(roots("ProgramFiles", &[""]));
    at.extend(roots("ProgramFiles(x86)", &[""]));
    at.extend(roots("ProgramData", &["", r"Microsoft\Windows\Start Menu\Programs"]));
    at.extend(roots("LOCALAPPDATA", &["", "Programs"]));
    at.extend(roots("APPDATA", &["", r"Microsoft\Windows\Start Menu\Programs"]));
    at.extend(roots("USERPROFILE", &[r"AppData\LocalLow"]));
    let found = removal::left(e, maker, others, &at, &|p| {
        let v = std::fs::read_dir(p).into_iter().flatten().flatten();
        v.filter(|e| e.metadata().is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)).map(|e| e.path()).collect()
    });
    found.into_iter().filter_map(|p| Some((p.to_string_lossy().into_owned(), measure(&p, stop)?.0))).collect()
}
// ---- The disks -----------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disk {
    pub number: u32,
    pub model: String,
    pub size: u64,
    /// `NVMe`, `SATA`, `USB`.
    pub bus: String,
    pub spins: Option<bool>,
    pub letters: Vec<String>,
    pub celsius: Option<i32>,
    /// Its own forecast: it is going to fail.
    pub failing: Option<bool>,
    pub health: Option<Health>,
}
/// What an NVMe disk writes down about itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Health {
    pub warning: u8,
    pub celsius: i32,
    /// Of what it was made to endure, in per cent. May be more than 100.
    pub worn: u8,
    pub spare: u8,
    pub spare_least: u8,
    pub read: u64,
    pub written: u64,
    pub starts: u64,
    pub hours: u64,
    pub cuts: u64,
    pub errors: u64,
}
impl Health {
    fn of(b: &[u8]) -> Option<Health> {
        let long = |at: usize| Some(u128::from_le_bytes(b.get(at..at + 16)?.try_into().ok()?).min(u64::MAX as u128) as u64);
        let units = |at| Some(long(at)?.saturating_mul(512_000));
        let kelvin = u16::from_le_bytes([*b.get(1)?, *b.get(2)?]) as i32;
        let h = Health {
            warning: b[0],
            celsius: kelvin - 273,
            spare: *b.get(3)?,
            spare_least: *b.get(4)?,
            worn: *b.get(5)?,
            read: units(32)?,
            written: units(48)?,
            starts: long(112)?,
            hours: long(128)?,
            cuts: long(144)?,
            errors: long(160)?,
        };
        // Nothing but zeros comes from boxes that do not hand the question on.
        (kelvin != 0).then_some(h)
    }
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
/// Without any rights on what is stored there: enough to ask the disk about itself.
fn device(name: &str) -> Option<Handle> {
    unsafe { CreateFileW(&HSTRING::from(name), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) }.ok().map(Handle)
}
fn ask(h: &Handle, code: u32, q: &[u8], room: usize) -> Option<Vec<u8>> {
    let (mut b, mut n) = (vec![0u8; room], 0u32);
    unsafe { DeviceIoControl(h.0, code, (!q.is_empty()).then_some(q.as_ptr() as _), q.len() as u32, Some(b.as_mut_ptr() as _), room as u32, Some(&mut n), None) }.ok()?;
    b.truncate(n as usize);
    Some(b)
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn property(h: &Handle, id: i32, more: &[u8], room: usize) -> Option<Vec<u8>> {
    let mut q = id.to_le_bytes().to_vec();
    q.extend(0u32.to_le_bytes());
    q.extend(more);
    q.resize(q.len().max(12), 0);
    ask(h, IOCTL_STORAGE_QUERY_PROPERTY, &q, room)
}
fn nvme(h: &Handle) -> Option<Health> {
    // Protocol NVMe, a log page, number 2, for the whole disk, and 512 bytes behind these ten numbers.
    let mut q = vec![];
    [3u32, 2, 2, 0, 40, 512, 0, 0, 0, 0].iter().for_each(|n| q.extend(n.to_le_bytes()));
    q.resize(40 + 512, 0);
    let b = property(h, 50, &q, 8 + 40 + 512)?;
    let at = 8 + u32_at(&b, 8 + 16)? as usize;
    Health::of(b.get(at..at + 512)?)
}
pub fn drives() -> Vec<Disk> {
    let mut whose: Vec<(u32, String)> = vec![];
    for l in crate::disk::letters() {
        let l = l.trim_end_matches('\\');
        if unsafe { GetDriveTypeW(&HSTRING::from(format!("{l}\\"))) } == 4 {
            continue;
        }
        let n = device(&format!(r"\\.\{l}")).and_then(|h| ask(&h, IOCTL_STORAGE_GET_DEVICE_NUMBER, &[], 12));
        // 7 is a disk.
        if let Some(b) = n.filter(|b| u32_at(b, 0) == Some(7)) {
            whose.extend(u32_at(&b, 4).map(|n| (n, l.to_string())));
        }
    }
    let one = |number: u32| {
        let h = device(&format!(r"\\.\PhysicalDrive{number}"))?;
        let b = property(&h, 0, &[], 1024)?;
        let text = |at: usize| {
            let from = u32_at(&b, at).filter(|n| *n > 0)? as usize;
            let s = b.get(from..)?;
            Some(String::from_utf8_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]).trim().to_string())
        };
        let model = [text(12), text(16)].into_iter().flatten().filter(|s| !s.is_empty() && s != "NVMe").collect::<Vec<_>>().join(" ");
        let bus = match u32_at(&b, 28)? {
            7 => "USB",
            8 => "RAID",
            10 => "SAS",
            3 | 11 => "SATA",
            12 | 13 => "SD",
            17 => "NVMe",
            _ => "",
        };
        let size = ask(&h, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], 256).and_then(|b| Some(u64::from_le_bytes(b.get(24..32)?.try_into().ok()?))).unwrap_or(0);
        let spins = property(&h, 7, &[], 12).and_then(|b| Some(*b.get(8)? != 0));
        let health = nvme(&h);
        // Of the sensors the first one counts.
        let warm = property(&h, 52, &[], 512).filter(|b| b.get(12).is_some_and(|n| *n > 0)).and_then(|b| Some(i16::from_le_bytes([*b.get(26)?, *b.get(27)?]) as i32)).filter(|c| (1..120).contains(c));
        let failing = ask(&h, IOCTL_STORAGE_PREDICT_FAILURE, &[], 516).and_then(|b| u32_at(&b, 0)).map(|n| n != 0);
        let letters = whose.iter().filter(|w| w.0 == number).map(|w| w.1.clone()).collect();
        Some(Disk { number, model, size, bus: bus.into(), spins, letters, celsius: health.map(|h| h.celsius).or(warm), failing, health })
    };
    (0..32).filter_map(one).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Speed {
    /// Bytes in a second, one after the other.
    pub read: f64,
    pub write: f64,
    /// Small pieces from all over, in a second.
    pub hops: f64,
}
const TEST: u64 = 1 << 30;
const BLOCK: usize = 1 << 20;
/// Memory that begins where the disk wants it to.
#[repr(C, align(4096))]
struct Page([u8; 4096]);
fn noise(n: usize) -> Vec<Page> {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    (0..n / 4096).map(|_| Page(std::array::from_fn(|_| next() as u8))).collect()
}
fn bytes(v: &mut [Page]) -> &mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, v.len() * 4096) }
}
/// How fast a disk is, with a file of its own that is gone afterwards. `part` goes from 0 to 100.
pub fn speed(letter: &str, stop: Stop, part: &AtomicU64) -> std::result::Result<Speed, String> {
    let root = format!("{letter}\\");
    if crate::disk::drive(&root).free < 3 * TEST {
        return Err(String::new());
    }
    let temp = std::env::temp_dir();
    let dir = if temp.to_string_lossy().to_lowercase().starts_with(&letter.to_lowercase()) { temp } else { PathBuf::from(&root) };
    let name = HSTRING::from(dir.join(format!("shelly-speed-{}.tmp", std::process::id())).as_path());
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let open = |how: FILE_CREATION_DISPOSITION| unsafe {
        let raw = FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH | FILE_ATTRIBUTE_TEMPORARY;
        CreateFileW(&name, GENERIC_READ.0 | GENERIC_WRITE.0, share, None, how, raw, None).map(Handle)
    };
    // It goes with this handle, whatever happens.
    let keep = unsafe { CreateFileW(&name, GENERIC_READ.0 | GENERIC_WRITE.0 | DELETE.0, share, None, CREATE_NEW, FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_NO_BUFFERING, None) }
        .map(Handle)
        .map_err(|e| e.message())?;
    let at = |n: u64| {
        let mut o = windows::Win32::System::IO::OVERLAPPED::default();
        o.Anonymous.Anonymous = windows::Win32::System::IO::OVERLAPPED_0_0 { Offset: n as u32, OffsetHigh: (n >> 32) as u32 };
        o
    };
    // The first time over a new file Windows fills the gaps; that must not count.
    let mut b = noise(4 * BLOCK);
    for k in 0..TEST / (4 * BLOCK as u64) {
        if stop() {
            return Err(String::new());
        }
        unsafe { WriteFile(keep.0, Some(bytes(&mut b)), None, Some(&mut at(k * 4 * BLOCK as u64))) }.map_err(|e| e.message())?;
        part.store(k * 40 * 4 * BLOCK as u64 / TEST, Relaxed);
    }
    let bad = AtomicBool::new(false);
    // Four at a time, as programs that copy do it.
    let run = |write: bool, from: u64| {
        let next = AtomicU64::new(0);
        let start = std::time::Instant::now();
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    let Ok(h) = open(OPEN_EXISTING) else { return bad.store(true, Relaxed) };
                    let mut b = noise(BLOCK);
                    loop {
                        let k = next.fetch_add(1, Relaxed);
                        if k >= TEST / BLOCK as u64 || stop() {
                            break;
                        }
                        let mut o = at(k * BLOCK as u64);
                        let r = unsafe {
                            if write {
                                WriteFile(h.0, Some(bytes(&mut b)), None, Some(&mut o))
                            } else {
                                ReadFile(h.0, Some(bytes(&mut b)), None, Some(&mut o))
                            }
                        };
                        if r.is_err() {
                            return bad.store(true, Relaxed);
                        }
                        part.store(from + k * 25 * BLOCK as u64 / TEST, Relaxed);
                    }
                });
            }
        });
        TEST as f64 / start.elapsed().as_secs_f64()
    };
    let write = run(true, 40);
    let read = run(false, 65);
    let hops = AtomicU64::new(0);
    let start = std::time::Instant::now();
    std::thread::scope(|s| {
        for n in 0..8u64 {
            let (hops, open, at, bad) = (&hops, &open, &at, &bad);
            s.spawn(move || {
                let Ok(h) = open(OPEN_EXISTING) else { return bad.store(true, Relaxed) };
                let (mut b, mut x) = (noise(4096), 0x2545_F491_4F6C_DD1Du64.wrapping_mul(n + 1));
                while start.elapsed().as_millis() < 1500 && !stop() {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    if unsafe { ReadFile(h.0, Some(bytes(&mut b)), None, Some(&mut at(x % (TEST / 4096) * 4096))) }.is_err() {
                        return bad.store(true, Relaxed);
                    }
                    hops.fetch_add(1, Relaxed);
                }
            });
        }
    });
    let hops = hops.load(Relaxed) as f64 / start.elapsed().as_secs_f64();
    if stop() || bad.load(Relaxed) {
        return Err(String::new());
    }
    Ok(Speed { read, write, hops })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn place(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("shelly-care-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn only_what_rests_and_is_free_is_swept() {
        let d = place("sweep");
        std::fs::create_dir_all(d.join("old/in")).unwrap();
        std::fs::create_dir_all(d.join("used")).unwrap();
        std::fs::write(d.join("old/in/a"), [1; 500]).unwrap();
        std::fs::write(d.join("used/a"), [1; 70]).unwrap();
        std::fs::write(d.join("used/b"), [1; 70]).unwrap();
        // Everything here is young.
        assert_eq!(resting(&d, DAY, &|| false).paths.len(), 0);
        assert_eq!(resting(&d, 0, &|| false).size, 640);
        let busy = std::fs::File::open(d.join("used/a")).unwrap();
        assert_eq!(sweep_in(&d, 0, &|| false), 500);
        assert!(!d.join("old").exists() && d.join("used/b").exists());
        drop(busy);
        assert_eq!(sweep_in(&d, 0, &|| false), 140);
        std::fs::remove_dir(d).unwrap();
    }
    #[test]
    fn hollow_folders_are_found_at_the_top_and_nothing_else_goes() {
        let d = place("hollow");
        std::fs::create_dir_all(d.join("a/b/c")).unwrap();
        std::fs::create_dir_all(d.join("full/empty")).unwrap();
        std::fs::write(d.join("full/x"), "x").unwrap();
        let mut v = hollow(&d, &|| false);
        v.sort();
        assert_eq!(v, [d.join("a"), d.join("full").join("empty")]);
        // Something came in between.
        std::fs::write(d.join("a/b/new"), "x").unwrap();
        v.iter().for_each(|p| drop_empty(p));
        assert!(d.join("a/b/new").exists() && !d.join("a/b/c").exists() && !d.join("full/empty").exists());
        assert!(!may_look_for_empty(r"C:\") && !may_look_for_empty("") && !may_look_for_empty(&std::env::var("APPDATA").unwrap()));
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn whoever_holds_a_file_or_a_folder_is_found() {
        let d = place("held");
        std::fs::write(d.join("a.txt"), "x").unwrap();
        assert_eq!(holders(&[d.to_string_lossy().into()], &|| false), []);
        let mut c = std::process::Command::new("cmd.exe").args(["/c", "pause"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).current_dir(&d).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let v = holders(&[d.to_string_lossy().into()], &|| false);
        let _ = c.kill();
        let _ = c.wait();
        assert!(v.iter().any(|h| h.pid == c.id() && !h.system), "{v:?}");
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn health_is_read_from_the_right_places() {
        let mut b = [0u8; 512];
        assert_eq!(Health::of(&b), None);
        (b[1], b[2], b[3], b[4], b[5]) = (0x3a, 0x01, 100, 10, 7);
        b[48] = 2;
        b[128..130].copy_from_slice(&1000u16.to_le_bytes());
        let h = Health::of(&b).unwrap();
        assert_eq!((h.celsius, h.worn, h.written, h.hours, h.spare), (41, 7, 1_024_000, 1000, 100));
    }
}
