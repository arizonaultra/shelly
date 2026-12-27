//! Tells when a film is ready: a file in a folder for renders grew, and whoever wrote it let go of it.
use crate::util::{self, text};
use std::collections::HashMap;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Render {
    pub path: String,
    pub size: u64,
    /// Seconds since the file appeared.
    pub took: u64,
}

const EVERY: Duration = Duration::from_secs(2);

/// Is this a film in a folder for renders?
fn wanted(path: &str) -> bool {
    let p = path.to_lowercase();
    let mut parts = p.rsplit('\\');
    let film = parts.next().is_some_and(|n| n.rsplit_once('.').is_some_and(|(_, e)| ["mp4", "mov", "mxf", "avi", "mkv", "webm"].contains(&e)));
    film && parts.any(|d| d.contains("render"))
}

struct Pending {
    began: Instant,
    since: SystemTime,
    size: u64,
    calm: u8,
}
#[derive(Default)]
struct Wait {
    files: HashMap<String, Pending>,
    told: HashMap<String, Instant>,
}
impl Wait {
    fn changed(&mut self, path: String) {
        // Some programs write a few words into the finished file.
        self.told.retain(|_, t| t.elapsed() < Duration::from_secs(60));
        if wanted(&path) && !self.told.contains_key(&path) {
            self.files.entry(path).or_insert_with(|| Pending { began: Instant::now(), since: SystemTime::now(), size: 0, calm: 0 });
        }
    }
    fn look(&mut self) -> Vec<Render> {
        let mut out = vec![];
        let told = &mut self.told;
        self.files.retain(|path, p| {
            let Ok(m) = std::fs::metadata(path) else { return false };
            let same = m.len() > 0 && m.len() == p.size;
            p.size = m.len();
            // Nobody else may be writing. Asked only when it seems so, because asking keeps others out for a moment.
            let free = same && std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(path).is_ok();
            p.calm = if free { p.calm + 1 } else { 0 };
            if p.calm < 2 {
                return true;
            }
            told.insert(path.clone(), Instant::now());
            // What was only copied here keeps its old date.
            if m.modified().is_ok_and(|t| t + Duration::from_secs(5) >= p.since) {
                out.push(Render { path: path.clone(), size: p.size, took: p.began.elapsed().as_secs() });
            }
            false
        });
        out
    }
}

struct Root {
    path: String,
    dir: HANDLE,
    event: HANDLE,
    state: Box<OVERLAPPED>,
    buffer: Box<[u32; 8192]>,
}
impl Root {
    fn open(path: &str) -> Result<Root> {
        unsafe {
            let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
            let dir = CreateFileW(&HSTRING::from(path), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None)?;
            let event = match CreateEventW(None, true, false, None) {
                Ok(e) => e,
                Err(e) => {
                    let _ = CloseHandle(dir);
                    return Err(e);
                }
            };
            let mut r = Root { path: path.trim_end_matches('\\').into(), dir, event, state: Default::default(), buffer: Box::new([0; 8192]) };
            r.listen()?;
            Ok(r)
        }
    }
    fn listen(&mut self) -> Result<()> {
        unsafe {
            ResetEvent(self.event)?;
            *self.state = OVERLAPPED { hEvent: self.event, ..Default::default() };
            let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE;
            ReadDirectoryChangesW(self.dir, self.buffer.as_mut_ptr() as _, size_of::<[u32; 8192]>() as u32, true, what, None, Some(&mut *self.state), None)
        }
    }
    /// Files that changed, by their full paths.
    fn read(&mut self) -> Result<Vec<String>> {
        let mut n = 0;
        unsafe { GetOverlappedResult(self.dir, &*self.state, &mut n, false)? };
        let mut out = vec![];
        let all = self.buffer.as_ptr() as *const u8;
        let mut at = 0;
        while at + 12 < n as usize {
            unsafe {
                let i = &*(all.add(at) as *const FILE_NOTIFY_INFORMATION);
                let name = std::slice::from_raw_parts(i.FileName.as_ptr(), i.FileNameLength as usize / 2);
                if i.Action != FILE_ACTION_REMOVED && i.Action != FILE_ACTION_RENAMED_OLD_NAME {
                    out.push(format!("{}\\{}", self.path, text(name)));
                }
                if i.NextEntryOffset == 0 {
                    break;
                }
                at += i.NextEntryOffset as usize;
            }
        }
        self.listen()?;
        Ok(out)
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        unsafe {
            // Windows writes into the buffer until it says that it stopped.
            if CancelIoEx(self.dir, Some(&*self.state)).is_ok() {
                let _ = GetOverlappedResult(self.dir, &*self.state, &mut 0, true);
            }
            let _ = CloseHandle(self.dir);
            let _ = CloseHandle(self.event);
        }
    }
}

/// Watches folders, with everything in them.
pub struct Watch {
    want: Arc<Mutex<Vec<String>>>,
    wake: isize,
}
impl Watch {
    pub fn new(post: crate::Post<Render>) -> Watch {
        let wake = unsafe { CreateEventW(None, false, false, None) }.map_or(0, |h| h.0 as isize);
        let w = Watch { want: Default::default(), wake };
        let want = w.want.clone();
        if wake != 0 {
            util::thread("renders", move || watch(&want, wake, &post));
        }
        w
    }
    pub fn set(&self, v: &[String]) {
        *self.want.lock().unwrap() = v.to_vec();
        unsafe {
            let _ = SetEvent(HANDLE(self.wake as _));
        }
    }
}
fn watch(want: &Mutex<Vec<String>>, wake: isize, post: &crate::Post<Render>) {
    let mut roots: Vec<Root> = vec![];
    let mut wait = Wait::default();
    let mut looked = Instant::now();
    let mut list: Vec<String> = vec![];
    loop {
        let all: Vec<HANDLE> = [HANDLE(wake as _)].into_iter().chain(roots.iter().map(|r| r.event)).collect();
        let time = if !wait.files.is_empty() {
            EVERY.saturating_sub(looked.elapsed()).as_millis() as u32
        } else if roots.len() < list.len() {
            // A disk that is not here now may come.
            60_000
        } else {
            INFINITE
        };
        let r = unsafe { WaitForMultipleObjects(&all, false, time) };
        let k = r.0 as usize;
        if k > 0 && k <= roots.len() {
            match roots[k - 1].read() {
                Ok(v) => {
                    if wait.files.is_empty() {
                        looked = Instant::now();
                    }
                    v.into_iter().for_each(|p| wait.changed(p));
                }
                Err(_) => drop(roots.remove(k - 1)),
            }
        } else if k == 0 || r == WAIT_TIMEOUT {
            list = want.lock().unwrap().clone();
            // Windows can wait for no more than 64 things at once.
            list.truncate(60);
            roots.retain(|r| list.iter().any(|p| p.trim_end_matches('\\') == r.path));
            for p in &list {
                if !roots.iter().any(|r| r.path == p.trim_end_matches('\\')) {
                    roots.extend(Root::open(p).ok());
                }
            }
        } else {
            std::thread::sleep(EVERY);
        }
        if !wait.files.is_empty() && looked.elapsed() >= EVERY {
            looked = Instant::now();
            wait.look().into_iter().for_each(|r| post(r));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn only_films_in_folders_for_renders() {
        assert!(wanted(r"F:\WORK\A\RENDER\cut v2.MP4") && wanted(r"F:\a\Renders\x\y.mov"));
        assert!(!wanted(r"F:\WORK\A\SOURCE\cut.mp4") && !wanted(r"F:\RENDER\cut.m4v") && !wanted(r"F:\a\render.mp4"));
    }
    #[test]
    fn told_when_the_writer_lets_go() {
        let dir = std::env::temp_dir().join(format!("shelly-renders-{}", std::process::id()));
        let out = dir.join("RENDER");
        std::fs::create_dir_all(&out).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let w = Watch::new(Arc::new(move |r: Render| drop(tx.lock().unwrap().send(r))));
        w.set(&[dir.to_string_lossy().into_owned()]);
        std::thread::sleep(Duration::from_millis(300));
        let film = out.join("cut.mp4");
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(FILE_SHARE_READ.0).open(&film).unwrap();
        f.write_all(&[7; 5000]).unwrap();
        f.flush().unwrap();
        // One that comes from elsewhere with its old date.
        let old = std::fs::File::create(out.join("old.mp4")).unwrap();
        (&old).write_all(b"old").unwrap();
        old.set_modified(SystemTime::now() - Duration::from_secs(9000)).unwrap();
        drop(old);
        assert!(rx.recv_timeout(Duration::from_secs(7)).is_err(), "it is still being written");
        drop(f);
        let r = rx.recv_timeout(Duration::from_secs(9)).unwrap();
        assert_eq!((r.path, r.size), (film.to_string_lossy().into_owned(), 5000));
        w.set(&[]);
        std::thread::sleep(Duration::from_millis(300));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
