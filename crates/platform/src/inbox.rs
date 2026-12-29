//! What arrives in Downloads goes to the folder where it belongs. What was there before stays.
use crate::disk;
use crate::util;
use smooth_core::files::{join, name_of, parent};
use smooth_core::sorting;
use std::collections::{HashMap, HashSet};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Threading::*;

const EVERY: Duration = Duration::from_millis(1500);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub dir: String,
    pub own: Vec<(Vec<String>, String)>,
    pub kinds: Vec<(String, String)>,
}
/// From where, to where.
pub type Moved = (String, String);

#[derive(Default)]
struct Want {
    plan: Option<Plan>,
    /// Names that stay where they are.
    known: HashSet<String>,
}
pub struct Inbox {
    want: Arc<Mutex<Want>>,
    wake: isize,
}
impl Inbox {
    pub fn new(post: crate::Post<Moved>) -> Inbox {
        let wake = unsafe { CreateEventW(None, false, false, None) }.map_or(0, |h| h.0 as isize);
        let s = Inbox { want: Default::default(), wake };
        let want = s.want.clone();
        if wake != 0 {
            util::thread("inbox", move || watch(&want, wake, &post));
        }
        s
    }
    pub fn set(&self, plan: Option<Plan>) {
        let mut w = self.want.lock().unwrap();
        if w.plan == plan {
            return;
        }
        // Whatever is there now has been there before the rule.
        w.known = plan.as_ref().map_or_else(HashSet::new, |p| names(&p.dir).into_iter().collect());
        w.plan = plan;
        drop(w);
        unsafe {
            let _ = SetEvent(HANDLE(self.wake as _));
        }
    }
    /// Put it back, and leave it there. Says where it is then.
    pub fn back(&self, m: &Moved) -> Option<String> {
        let dir = parent(&m.0);
        let mut w = self.want.lock().unwrap();
        let name = free(&dir, name_of(&m.0));
        w.known.insert(name.clone());
        put(&m.1, &join(&dir, &name)).then(|| join(&dir, &name))
    }
}

fn names(dir: &str) -> Vec<String> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
}
fn free(dir: &str, name: &str) -> String {
    let (stem, ext) = name.rfind('.').filter(|i| *i > 0).map_or((name, ""), |i| name.split_at(i));
    disk::free_name(dir, stem, ext)
}
/// Never over something else.
fn put(from: &str, to: &str) -> bool {
    unsafe { MoveFileExW(&HSTRING::from(from), &HSTRING::from(to), MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH) }.is_ok()
}

/// How big it was, and since when it is.
type Waiting = HashMap<String, (u64, Instant)>;

/// Look at the folder once.
fn look(want: &Mutex<Want>, waiting: &mut Waiting, post: &crate::Post<Moved>) {
    let (plan, known) = {
        let w = want.lock().unwrap();
        let Some(p) = w.plan.clone() else { return waiting.clear() };
        (p, w.known.clone())
    };
    let all = names(&plan.dir);
    waiting.retain(|n, _| all.contains(n));
    for n in &all {
        // Firefox keeps an empty file with the name until the other one is ready.
        if known.contains(n) || sorting::unfinished(n) || all.contains(&format!("{n}.part")) {
            continue;
        }
        let path = join(&plan.dir, n);
        let Ok(m) = std::fs::metadata(&path) else { continue };
        let hidden = m.file_attributes() & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0;
        let to = sorting::place(n, &plan.own, &plan.kinds).filter(|_| m.is_file() && !hidden);
        let Some(to) = to.filter(|t| !t.eq_ignore_ascii_case(&plan.dir)) else {
            want.lock().unwrap().known.insert(n.clone());
            waiting.remove(n);
            continue;
        };
        let was = waiting.entry(n.clone()).or_insert((m.len(), Instant::now()));
        if was.0 != m.len() {
            *was = (m.len(), Instant::now());
        }
        if m.len() == 0 || was.1.elapsed() < EVERY || !Path::new(to).is_dir() {
            continue;
        }
        // Whoever still writes it does not let us read it alone.
        if std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0).open(&path).is_err() {
            continue;
        }
        let w = want.lock().unwrap();
        if w.plan.as_ref() != Some(&plan) {
            return;
        }
        drop(w);
        let at = join(to, &free(to, n));
        if put(&path, &at) {
            waiting.remove(n);
            post((path, at));
        }
    }
}
fn watch(want: &Mutex<Want>, wake: isize, post: &crate::Post<Moved>) {
    let mut waiting = Waiting::new();
    let mut on: Option<(String, HANDLE)> = None;
    loop {
        let dir = want.lock().unwrap().plan.as_ref().map(|p| p.dir.clone());
        if on.as_ref().map(|o| &o.0) != dir.as_ref() {
            if let Some((_, h)) = on.take() {
                let _ = unsafe { FindCloseChangeNotification(h) };
            }
            on = dir.clone().and_then(|d| {
                let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE;
                let h = unsafe { FindFirstChangeNotificationW(&HSTRING::from(&d), false, what) }.ok()?;
                Some((d, h))
            });
        }
        look(want, &mut waiting, post);
        let all: Vec<HANDLE> = [HANDLE(wake as _)].into_iter().chain(on.as_ref().map(|o| o.1)).collect();
        let time = match () {
            _ if !waiting.is_empty() => EVERY.as_millis() as u32,
            // The disk may come back.
            _ if dir.is_some() && on.is_none() => 60_000,
            _ => INFINITE,
        };
        let r = unsafe { WaitForMultipleObjects(&all, false, time) };
        if r.0 == 1 {
            // A download says so many times a second.
            std::thread::sleep(Duration::from_millis(400));
            if on.as_ref().is_some_and(|o| unsafe { FindNextChangeNotification(o.1) }.is_err()) {
                on = None;
            }
        } else if r == WAIT_FAILED {
            std::thread::sleep(EVERY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_files_go_and_come_back() {
        let root = std::env::temp_dir().join(format!("shelly-inbox-{}", std::process::id()));
        let at = |s: &str| root.join(s).to_string_lossy().into_owned();
        for d in ["in", "music"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let write = |p: &str, s: &str| std::fs::write(root.join(p), s).unwrap();
        write(r"in\old.mp3", "old");
        write(r"music\new.mp3", "taken");
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let b = Inbox::new(Arc::new(move |m: Moved| drop(tx.lock().unwrap().send(m))));
        let plan = Plan { dir: at("in"), own: vec![], kinds: vec![("audio".into(), at("music"))] };
        b.set(Some(plan));
        std::thread::sleep(Duration::from_millis(300));
        write(r"in\new.mp3.crdownload", "half");
        write(r"in\note.txt", "stays");
        // Somebody is still writing this one.
        let held = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(7).open(root.join(r"in\slow.mp3")).unwrap();
        std::io::Write::write_all(&mut &held, b"slow").unwrap();
        std::fs::rename(root.join(r"in\new.mp3.crdownload"), root.join(r"in\new.mp3")).unwrap();
        let m = rx.recv_timeout(Duration::from_secs(8)).unwrap();
        // Nothing is written over.
        assert_eq!(m, (at(r"in\new.mp3"), at(r"music\new (2).mp3")));
        assert_eq!(std::fs::read_to_string(root.join(r"music\new.mp3")).unwrap(), "taken");
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_err());
        assert_eq!(b.back(&m), Some(at(r"in\new.mp3")));
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_err(), "it stays when it was put back");
        drop(held);
        assert_eq!(rx.recv_timeout(Duration::from_secs(8)).unwrap().1, at(r"music\slow.mp3"));
        assert!(root.join(r"in\old.mp3").exists() && root.join(r"in\note.txt").exists());
        b.set(None);
        std::thread::sleep(Duration::from_millis(600));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
