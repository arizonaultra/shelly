//! Which program has got stuck, and ending it. It has a thread and a hotkey of its own, not the keyboard hook: that one
//! is gone during a game, which is just when this is needed.
use crate::util::{id, process_path};
use crate::wins::{class, describe, fullscreen, is_shell, shown_by};
use crate::Post;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// How long the second press is waited for.
pub const WAIT: Duration = Duration::from_secs(7);
/// A game without a window holds at least that much; what comes with it, less.
const BIG: usize = 500 << 20;
/// Without these there is no desktop, or no Windows.
const NEVER: [&str; 11] = ["dwm.exe", "csrss.exe", "winlogon.exe", "wininit.exe", "lsass.exe", "services.exe", "svchost.exe", "sihost.exe", "applicationframehost.exe", "logonui.exe", "smss.exe"];

#[derive(Clone, Debug, PartialEq)]
struct Seen {
    pid: u32,
    hung: bool,
    front: bool,
    /// Fills a screen.
    full: bool,
    /// A game that shows nothing.
    blind: bool,
}
/// What the user means: what does not answer, and only then what is in front.
fn choose(all: &[Seen]) -> Option<&Seen> {
    let find = |f: &dyn Fn(&Seen) -> bool| all.iter().find(|s| f(s));
    find(&|s| s.hung && s.front).or_else(|| find(&|s| s.hung)).or_else(|| find(&|s| s.front && s.full)).or_else(|| find(&|s| s.blind)).or_else(|| find(&|s| s.front))
}

/// The program behind the pale copy that Windows puts in the place of a window that hangs.
fn unghost(h: HWND) -> HWND {
    if class(h) != "Ghost" {
        return h;
    }
    type Ask = unsafe extern "system" fn(HWND) -> HWND;
    unsafe {
        let f = GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, s!("HungWindowFromGhostWindow")));
        let Some(f) = f else { return h };
        let real = std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(f)(h);
        if real.is_invalid() {
            h
        } else {
            real
        }
    }
}
fn may(pid: u32, exe: &str) -> bool {
    let exe = exe.to_lowercase();
    pid > 4 && pid != std::process::id() && !is_shell(pid) && !exe.is_empty() && !NEVER.iter().any(|n| exe.ends_with(&format!("\\{n}"))) && !same_as_us(&exe)
}
/// The shell looks after itself with a second process.
fn same_as_us(exe: &str) -> bool {
    std::env::current_exe().is_ok_and(|e| e.to_string_lossy().to_lowercase() == exe)
}

unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
    unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
    true.into()
}
fn look() -> Vec<Seen> {
    let mut all: Vec<HWND> = Vec::with_capacity(256);
    let mut out: Vec<Seen> = vec![];
    let mut visible = vec![];
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        let front = GetForegroundWindow();
        for h in all {
            let real = unghost(h);
            if !IsWindowVisible(h).as_bool() && real == h {
                continue;
            }
            let p = shown_by(real);
            visible.push(p);
            let s = Seen { pid: p, hung: IsHungAppWindow(real).as_bool(), front: h == front || real == front, full: fullscreen(id(real)).is_some(), blind: false };
            match out.iter_mut().find(|o| o.pid == p) {
                Some(o) => (o.hung, o.front, o.full) = (o.hung | s.hung, o.front | s.front, o.full | s.full),
                None => out.push(s),
            }
        }
    }
    out.extend(blind(&visible).into_iter().map(|pid| Seen { pid, hung: false, front: false, full: false, blind: true }));
    out.retain(|s| process_path(s.pid).is_some_and(|e| may(s.pid, &e)));
    out
}
/// Games that run and have no window at all, the largest first.
fn blind(visible: &[u32]) -> Vec<u32> {
    let mut out = vec![];
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return vec![] };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            let p = e.th32ProcessID;
            if !visible.contains(&p) && process_path(p).is_some_and(|x| x.to_lowercase().contains("\\steamapps\\common\\")) {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p) {
                    let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
                    let _ = GetProcessMemoryInfo(h, &mut c as *mut _ as _, size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32);
                    let _ = CloseHandle(h);
                    if c.PrivateUsage >= BIG {
                        out.push((c.PrivateUsage, p));
                    }
                }
            }
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    out.sort_by_key(|x| std::cmp::Reverse(x.0));
    out.into_iter().map(|x| x.1).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Shall it be ended? Its name, and whether it is stuck.
    Ask(String, bool),
    Ended(String),
    /// Windows does not let us.
    Refused(String),
    Nothing,
}

/// A program that was asked about. Held open, so that its number cannot pass to another one meanwhile.
struct Chosen {
    process: HANDLE,
    name: String,
    at: Instant,
}
impl Drop for Chosen {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.process) };
    }
}
/// One press of the keys.
fn press(chosen: &mut Option<Chosen>) -> Event {
    if let Some(c) = chosen.take().filter(|c| c.at.elapsed() < WAIT) {
        unsafe {
            if WaitForSingleObject(c.process, 0) == WAIT_OBJECT_0 {
                return Event::Ended(c.name.clone());
            }
            let ok = TerminateProcess(c.process, 1).is_ok() && WaitForSingleObject(c.process, 3000) == WAIT_OBJECT_0;
            return if ok { Event::Ended(c.name.clone()) } else { Event::Refused(c.name.clone()) };
        }
    }
    let all = look();
    let Some(s) = choose(&all) else { return Event::Nothing };
    let name = process_path(s.pid).map(|e| describe(&e)).unwrap_or_default();
    match unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, s.pid) } {
        Ok(process) => {
            *chosen = Some(Chosen { process, name: name.clone(), at: Instant::now() });
            Event::Ask(name, s.hung || s.blind)
        }
        Err(_) => Event::Refused(name),
    }
}

static THREAD: AtomicU32 = AtomicU32::new(0);
/// Listen for Ctrl+Alt+Esc. `post` is called on the listening thread.
pub fn start(post: Post<Event>) {
    if THREAD.load(Relaxed) != 0 {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("stuck", move || unsafe {
        // Makes the queue, so that `stop` has somewhere to write to.
        let _ = PeekMessageW(&mut MSG::default(), None, 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let ok = RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_ESCAPE.0 as u32).is_ok();
        let _ = tx.send(());
        let mut chosen = None;
        let mut m = MSG::default();
        while ok && GetMessageW(&mut m, None, 0, 0).as_bool() {
            if m.message == WM_HOTKEY {
                post(press(&mut chosen));
            }
        }
        let _ = UnregisterHotKey(None, 1);
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(Duration::from_secs(2));
}
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        let _ = unsafe { PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seen(pid: u32, how: &str) -> Seen {
        Seen { pid, hung: how.contains('h'), front: how.contains('f'), full: how.contains('u'), blind: how.contains('b') }
    }
    #[test]
    fn what_hangs_comes_first() {
        let pick = |v: &[(u32, &str)]| choose(&v.iter().map(|(p, h)| seen(*p, h)).collect::<Vec<_>>()).map(|s| s.pid);
        assert_eq!(pick(&[]), None);
        assert_eq!(pick(&[(1, ""), (2, "")]), None, "nothing in front, nothing stuck");
        assert_eq!(pick(&[(1, "h"), (2, "hf")]), Some(2));
        assert_eq!(pick(&[(1, "f"), (2, "h")]), Some(2));
        assert_eq!(pick(&[(1, "b"), (2, "fu")]), Some(2), "a game that runs is not passed over for another");
        assert_eq!(pick(&[(1, "f"), (2, "b")]), Some(2), "a game without a window");
        assert_eq!(pick(&[(1, ""), (2, "f")]), Some(2));
    }
    #[test]
    fn windows_and_we_are_left_alone() {
        assert!(!may(std::process::id(), r"C:\a.exe"));
        assert!(!may(900, r"C:\Windows\System32\DWM.exe"));
        assert!(!may(900, &std::env::current_exe().unwrap().to_string_lossy()));
        assert!(!may(4, r"C:\a.exe"));
        assert!(may(900, r"C:\a.exe"));
    }
    /// The whole way, with a program of our own: the first press only asks.
    #[test]
    fn the_second_press_ends_it() {
        let mut p = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let open = || unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, p.id()) }.unwrap();
        let mut c = Some(Chosen { process: open(), name: "ping".into(), at: Instant::now() });
        assert_eq!(press(&mut c), Event::Ended("ping".into()));
        assert!(c.is_none() && !p.wait().unwrap().success());
    }
}
