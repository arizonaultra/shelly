//! Windows and their messages. A window procedure only writes down what happened; the program
//! reads it later, so nothing is ever called back in the middle of something else.
use smooth_platform::util::{hwnd, id};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// What happened, in the order it happened. The first number is the window, points are its pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Ev {
    Move(isize, i32, i32),
    Leave(isize),
    Press(isize, Button, i32, i32),
    Release(isize, Button, i32, i32),
    /// The mouse was taken away in the middle of a drag.
    Lost,
    Wheel(isize, i32, i32, i32),
    Key(u16),
    Char(char),
    Active(isize, bool),
    /// The shell hook: code and window.
    Shell(u32, isize),
    Clipboard,
    Settings(u32),
    Display,
    /// Woke up from sleep.
    Resumed,
    /// The screen went on or off, or the session was locked or unlocked.
    Visible(bool),
    Power,
    Explorer,
    /// The session ends; keep what must be kept.
    Ending,
    /// Another instance was started with this request.
    Call(Call),
    /// The file manager has finished something: what, how many, one of them.
    Filed(Filed, usize, String),
    /// Files or text dragged over a window; `None` when it leaves.
    Drag(isize, Option<(i32, i32)>),
    Drop(isize, Vec<String>, Option<String>),
    /// A screen reader or another tool wants something from the place with this number.
    Ask(isize, usize, crate::uia::Ask),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Show = 1,
    Quit = 2,
}
/// What the file manager is done with. The numbers go on after those of `Call`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Filed {
    Copied = 3,
    Moved = 4,
    Packed = 5,
    Unpacked = 6,
}
/// Tell the shell: how many, and one of them.
pub fn filed(what: Filed, n: usize, path: &str) {
    let s = format!("{n}|{path}");
    if s.encode_utf16().count() > 250 {
        return;
    }
    unsafe {
        let Ok(h) = FindWindowW(HOST, &home()) else { return };
        let a = smooth_platform::util::atom(&s);
        if a != 0 && PostMessageW(Some(h), call_message(), WPARAM(what as usize), LPARAM(a as isize)).is_err() {
            smooth_platform::util::take_atom(a);
        }
    }
}

thread_local! {
    static QUEUE: RefCell<VecDeque<Ev>> = const { RefCell::new(VecDeque::new()) };
    static TEXT_CURSOR: Cell<bool> = const { Cell::new(false) };
    static HIGH: Cell<u16> = const { Cell::new(0) };
    static CALLED: Cell<bool> = const { Cell::new(false) };
    /// Where the icons of the windows of the file manager are.
    pub static NESTS: Cell<Vec<(isize, (i32, i32))>> = const { Cell::new(vec![]) };
    static WATCHED: Cell<isize> = const { Cell::new(0) };
    static IDS: Cell<[u32; 3]> = const { Cell::new([0; 3]) };
}

pub const WAKE: u32 = WM_APP + 1;
/// Callback of the reserved strips.
pub const STRIP: u32 = WM_APP + 2;

pub fn push(e: Ev) {
    QUEUE.with_borrow_mut(|q| {
        if let (Ev::Move(a, ..), Some(Ev::Move(b, ..))) = (&e, q.back()) {
            if a == b {
                q.pop_back();
            }
        }
        // Two fingers send many small steps, perhaps more than can be shown.
        if let (Ev::Wheel(a, by, x, y), Some(Ev::Wheel(b, d, at, to))) = (&e, q.back_mut()) {
            if a == b && by.signum() == d.signum() {
                (*d, *at, *to) = (*d + by, *x, *y);
                return;
            }
        }
        q.push_back(e);
    });
    // Many messages are sent, not posted, and `GetMessageW` handles those without returning. A
    // posted one makes it return, so that the event is not left until something else happens.
    if !CALLED.replace(true) {
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn next() -> Option<Ev> {
    let e = QUEUE.with_borrow_mut(|q| q.pop_front());
    if e.is_none() {
        CALLED.set(false);
    }
    e
}
/// The pointer over text: a text cursor.
pub fn text_cursor(on: bool) {
    if TEXT_CURSOR.replace(on) != on {
        unsafe {
            if let Ok(c) = LoadCursorW(None, if on { IDC_IBEAM } else { IDC_ARROW }) {
                SetCursor(Some(c));
            }
        }
    }
}

/// A window of the file manager asks where its icon is.
const NEST: usize = 7;
pub fn nest(h: isize) -> Option<(i32, i32)> {
    unsafe {
        let host = FindWindowW(HOST, &home()).ok()?;
        let mut r = 0usize;
        SendMessageTimeoutW(host, call_message(), WPARAM(NEST), LPARAM(h), SMTO_ABORTIFHUNG, 150, Some(&mut r));
        (r != 0).then_some((r as u32 as i32, (r >> 32) as u32 as i32))
    }
}

fn call_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("ShellyShellCall")) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let (x, y) = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        let [shell, explorer, call] = IDS.get();
        match m {
            WM_MOUSEMOVE => {
                if WATCHED.replace(me) != me {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                push(Ev::Move(me, x, y));
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                WATCHED.set(0);
                push(Ev::Leave(me));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => push(Ev::Press(me, Button::Left, x, y)),
            WM_RBUTTONDOWN => push(Ev::Press(me, Button::Right, x, y)),
            WM_MBUTTONDOWN => push(Ev::Press(me, Button::Middle, x, y)),
            WM_LBUTTONUP => push(Ev::Release(me, Button::Left, x, y)),
            WM_RBUTTONUP => push(Ev::Release(me, Button::Right, x, y)),
            WM_MBUTTONUP => push(Ev::Release(me, Button::Middle, x, y)),
            WM_CAPTURECHANGED => push(Ev::Lost),
            WM_MOUSEWHEEL => {
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                push(Ev::Wheel(me, (w.0 >> 16) as i16 as i32, p.x, p.y));
            }
            WM_SETCURSOR => {
                if let Ok(c) = LoadCursorW(None, if TEXT_CURSOR.get() { IDC_IBEAM } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                push(Ev::Key(w.0 as u16));
                // Alt+F4 must reach nobody, F10 must not open a menu.
                if m == WM_KEYDOWN {
                    return LRESULT(0);
                }
            }
            WM_SYSCOMMAND | WM_CLOSE => return LRESULT(0),
            WM_CHAR => {
                let u = w.0 as u16;
                if (0xD800..0xDC00).contains(&u) {
                    HIGH.set(u);
                } else {
                    let pair = [HIGH.take(), u];
                    let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
                    if let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() {
                        push(Ev::Char(c));
                    }
                }
            }
            WM_ACTIVATE => {
                push(Ev::Active(me, w.0 & 0xffff != WA_INACTIVE as usize));
                // This is what gives the window the keyboard.
                return DefWindowProcW(h, m, w, l);
            }
            WM_CLIPBOARDUPDATE => push(Ev::Clipboard),
            WM_SETTINGCHANGE => push(Ev::Settings(w.0 as u32)),
            WM_DISPLAYCHANGE | WM_DPICHANGED => push(Ev::Display),
            WM_POWERBROADCAST => match w.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => push(Ev::Resumed),
                PBT_POWERSETTINGCHANGE => {
                    let s = &*(l.0 as *const POWERBROADCAST_SETTING);
                    if s.PowerSetting == windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE {
                        push(Ev::Visible(s.Data[0] != 0));
                    }
                }
                _ => push(Ev::Power),
            },
            WM_WTSSESSION_CHANGE => match w.0 as u32 {
                WTS_SESSION_LOCK => push(Ev::Visible(false)),
                WTS_SESSION_UNLOCK => push(Ev::Visible(true)),
                _ => {}
            },
            WM_QUERYENDSESSION => {
                push(Ev::Ending);
                return LRESULT(1);
            }
            WM_ENDSESSION if w.0 != 0 => smooth_platform::taskbar::give_back(std::time::Duration::from_secs(2)),
            WM_GETOBJECT => {
                if let Some(r) = crate::uia::answer(h, w, l) {
                    return r;
                }
                return DefWindowProcW(h, m, w, l);
            }
            // ABN_FULLSCREENAPP and friends: look at the windows again.
            STRIP => push(Ev::Shell(4, 0)),
            _ if m == shell && shell != 0 => push(Ev::Shell(w.0 as u32, l.0)),
            _ if m == explorer && explorer != 0 && w.0 != smooth_platform::tray::OURS => push(Ev::Explorer),
            _ if m == call && call != 0 && (3..=6).contains(&w.0) => {
                let what = [Filed::Copied, Filed::Moved, Filed::Packed, Filed::Unpacked][w.0 - 3];
                if let Some((n, path)) = smooth_platform::util::take_atom(l.0 as u16).as_deref().and_then(|s| s.split_once('|')) {
                    push(Ev::Filed(what, n.parse().unwrap_or(1), path.into()));
                }
            }
            _ if m == call && call != 0 && w.0 == NEST => {
                let v = NESTS.take();
                let at = v.iter().find(|n| n.0 == l.0).map(|n| n.1);
                NESTS.set(v);
                return LRESULT(at.map_or(0, |(x, y)| x as u32 as isize | (y as isize) << 32));
            }
            _ if m == call && call != 0 => push(Ev::Call(if w.0 == Call::Quit as usize { Call::Quit } else { Call::Show })),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

pub const CLASS: PCWSTR = w!("ShellyShell");
const HOST: PCWSTR = w!("ShellyShellHost");

pub fn register() -> Result<()> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        IDS.set([RegisterWindowMessageW(w!("SHELLHOOK")), RegisterWindowMessageW(w!("TaskbarCreated")), call_message()]);
        for name in [CLASS, HOST] {
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            if RegisterClassW(&wc) == 0 {
                return Err(Error::from_thread());
            }
        }
        Ok(())
    }
}

/// Instances with different data are different programs.
fn home() -> HSTRING {
    smooth_platform::util::data_dir().as_os_str().into()
}
/// The window that hears about the system. Never shown.
pub fn host() -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, HOST, &home(), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi.into()), None)?;
        let _ = RegisterShellHookWindow(h);
        let _ = RegisterPowerSettingNotification(h.into(), &windows::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
        // Another instance may run without our rights, or with more.
        let _ = ChangeWindowMessageFilterEx(h, call_message(), MSGFLT_ALLOW, None);
        smooth_platform::clipboard::watch(id(h));
        Ok(id(h))
    }
}

/// A pair of windows covering one screen: one that shows things and lets every click through,
/// and one that is invisible and takes the clicks, but only where something is shown.
pub fn pair(x: i32, y: i32, w: i32, h: i32) -> Result<(isize, isize)> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let common = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let show = CreateWindowExW(common | WS_EX_TRANSPARENT | WS_EX_LAYERED, CLASS, w!(""), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None)?;
        let _ = SetLayeredWindowAttributes(show, COLORREF(0), 255, LWA_ALPHA);
        let input = CreateWindowExW(common, CLASS, &HSTRING::from(smooth_core::APP), WS_POPUP, x, y, w, h, None, None, Some(hi.into()), None).inspect_err(|_| destroy(id(show)))?;
        SetWindowRgn(input, Some(CreateRectRgn(0, 0, 0, 0)), false);
        for h in [show, input] {
            let on = BOOL(1);
            use windows::Win32::Graphics::Dwm::*;
            let _ = DwmSetWindowAttribute(h, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            // Neither shows up in Win+Tab, and "show desktop" leaves them alone.
            let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as _, 4);
        }
        Ok((id(show), id(input)))
    }
}
/// Let the window take clicks in these rounded boxes (`left, top, right, bottom, radius`) only.
pub fn region(input: isize, boxes: &[(i32, i32, i32, i32, i32)]) {
    unsafe {
        let all = CreateRectRgn(0, 0, 0, 0);
        for (l, t, r, b, q) in boxes {
            let one = CreateRoundRectRgn(*l, *t, *r + 1, *b + 1, *q * 2, *q * 2);
            CombineRgn(Some(all), Some(all), Some(one), RGN_OR);
            let _ = DeleteObject(one.into());
        }
        SetWindowRgn(hwnd(input), Some(all), false);
    }
}
pub fn visible(h: isize, on: bool) {
    unsafe {
        let _ = ShowWindow(hwnd(h), if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
    }
}
pub fn raise(h: isize) {
    // Nothing but the clock is to be seen then.
    if crate::rest::open() {
        return;
    }
    unsafe {
        let _ = SetWindowPos(hwnd(h), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}
pub fn destroy(h: isize) {
    unsafe {
        let _ = DestroyWindow(hwnd(h));
    }
}
/// Make the thread that owns a window look at the list of events.
pub fn nudge(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_NULL, WPARAM(0), LPARAM(0));
    }
}
/// Does one of our windows hold the mouse?
pub fn captured() -> bool {
    unsafe { !GetCapture().is_invalid() }
}
pub fn capture(h: Option<isize>) {
    unsafe {
        match h {
            Some(h) => {
                SetCapture(hwnd(h));
            }
            None => {
                let _ = ReleaseCapture();
            }
        }
    }
}
/// Take the keyboard.
pub fn focus(h: isize) {
    unsafe {
        smooth_platform::util::earn_foreground();
        let _ = SetForegroundWindow(hwnd(h));
        let _ = SetFocus(Some(hwnd(h)));
    }
}
pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}
/// Tell the input method where the caret is, so its window opens next to it.
pub fn caret(h: isize, x: i32, y: i32, height: i32) {
    use windows::Win32::UI::Input::Ime::*;
    unsafe {
        let c = ImmGetContext(hwnd(h));
        if !c.is_invalid() {
            let p = POINT { x, y };
            let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: p, rcArea: Default::default() });
            let _ = ImmSetCandidateWindow(c, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: p, rcArea: RECT { left: x, top: y, right: x + 1, bottom: y + height } });
            let _ = ImmReleaseContext(hwnd(h), c);
        }
    }
}

/// Whether an instance is running and has come far enough to be spoken to.
pub fn there() -> bool {
    unsafe { FindWindowW(HOST, &home()).is_ok() }
}
/// Send a request to the instance that is already running.
pub fn call(c: Call) -> Option<u32> {
    unsafe {
        let h = FindWindowW(HOST, &home()).ok()?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        PostMessageW(Some(h), call_message(), WPARAM(c as usize), LPARAM(0)).ok().map(|_| pid)
    }
}
/// Tells the fingers on a touchpad from a wheel with notches: they send parts of a notch.
#[derive(Default)]
pub struct Fine {
    last: Option<std::time::Instant>,
    /// What is left over of the last whole notch.
    rest: i32,
}
impl Fine {
    pub fn note(&mut self, delta: i32) -> bool {
        let now = std::time::Instant::now();
        // Some of their steps are whole notches by chance.
        let fine = delta % 120 != 0 || self.last.is_some_and(|t| now - t < std::time::Duration::from_millis(250));
        self.last = fine.then_some(now);
        fine
    }
    /// Whole notches only, for what goes step by step.
    pub fn notches(&mut self, delta: i32) -> i32 {
        if self.rest.signum() != delta.signum() {
            self.rest = 0;
        }
        self.rest += delta;
        let n = self.rest / 120;
        self.rest -= n * 120;
        n
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fingers_and_notches() {
        let mut f = Fine::default();
        assert!(!f.note(120) && !f.note(-240));
        assert!(f.note(7) && f.note(120));
        let mut f = Fine::default();
        assert_eq!((f.notches(120), f.notches(-240)), (1, -2));
        assert_eq!((0..24).map(|_| f.notches(10)).sum::<i32>(), 2);
        assert_eq!((f.notches(100), f.notches(-30), f.notches(-90)), (0, 0, -1));
    }
}
