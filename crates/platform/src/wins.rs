//! Open windows: which there are, whose they are, and what can be done with them.
use crate::util::{file_stem, hwnd, id, process_path, reg_keys, reg_text, text};
use crate::Post;
use smooth_core::layout::land;
use smooth_core::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::DataExchange::{GlobalAddAtomW, GlobalDeleteAtom, GlobalGetAtomNameW};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    /// The app's own id if it has one.
    pub aumid: String,
    pub exe: String,
    pub pid: u32,
    pub minimized: bool,
    pub monitor: isize,
}

#[derive(Clone)]
struct Owner {
    aumid: String,
    exe: String,
    pid: u32,
}

/// Remembers who owns which window, so listing them is cheap.
#[derive(Default)]
pub struct Lister {
    owners: RefCell<HashMap<isize, Owner>>,
}

pub(crate) fn class(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
fn cloaked(h: HWND) -> bool {
    let mut v = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut v as *mut _ as _, 4);
    }
    v != 0
}
pub fn title(h: isize) -> String {
    let mut b = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd(h), &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// A transparent window that lets clicks through.
fn click_through(ex: WINDOW_EX_STYLE) -> bool {
    ex.contains(WS_EX_TRANSPARENT | WS_EX_LAYERED)
}
/// Overlays that never take focus or clicks do not count as full-screen apps.
fn overlay_style(ex: WINDOW_EX_STYLE) -> bool {
    click_through(ex) || ex.contains(WS_EX_NOACTIVATE)
}

/// Would the taskbar show it?
fn on_taskbar(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(h, GWL_EXSTYLE) as u32);
        if click_through(ex) {
            return false;
        }
        let forced = ex.contains(WS_EX_APPWINDOW);
        if !forced && (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE) || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid())) {
            return false;
        }
        // Apps may ask the taskbar to leave a window out.
        if !GetPropW(h, w!("ITaskList_Deleted")).is_invalid() || cloaked(h) {
            return false;
        }
        !matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        let v = s.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let t = v.to_string();
        (!t.is_empty()).then_some(t)
    }
}
/// Write on a window whose it is. What a process says of itself is for Windows only: others cannot read it. To be done
/// before the window shows.
pub fn sign(h: isize, app: &str) -> Result<()> {
    unsafe {
        let s: IPropertyStore = SHGetPropertyStoreForWindow(hwnd(h))?;
        s.SetValue(&PKEY_AppUserModel_ID, &windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(app))?;
        s.Commit()
    }
}
pub fn process_aumid(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut b, mut n) = ([0u16; 256], 256u32);
        let r = GetApplicationUserModelId(p, &mut n, Some(PWSTR(b.as_mut_ptr())));
        let _ = CloseHandle(p);
        r.is_ok().then(|| text(&b))
    }
}
fn owner_of(h: HWND) -> Owner {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // Store apps live inside a frame that belongs to someone else.
        if class(h) == "ApplicationFrameWindow" {
            if let Ok(c) = FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) {
                GetWindowThreadProcessId(c, Some(&mut pid));
            }
        }
        Owner { aumid: window_aumid(h).or_else(|| process_aumid(pid)).unwrap_or_default(), exe: process_path(pid).unwrap_or_default(), pid }
    }
}

/// Whose window it is; for a store app not the frame around it.
pub fn shown_by(h: HWND) -> u32 {
    let mut p = pid(h);
    if class(h) == "ApplicationFrameWindow" {
        if let Ok(c) = unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) } {
            p = pid(c);
        }
    }
    p
}

impl Lister {
    /// Front to back.
    pub fn list(&self) -> Vec<Win> {
        unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
            unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
            true.into()
        }
        let mut all: Vec<HWND> = Vec::with_capacity(256);
        unsafe {
            let _ = EnumWindows(Some(add), LPARAM(&mut all as *mut _ as isize));
        }
        let mut owners = self.owners.borrow_mut();
        let out: Vec<Win> = all
            .into_iter()
            .filter(|h| on_taskbar(*h))
            .filter_map(|h| {
                let t = title(id(h));
                if t.is_empty() {
                    return None;
                }
                let o = owners.entry(id(h)).or_insert_with(|| owner_of(h)).clone();
                let monitor = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize };
                Some(Win { hwnd: id(h), title: t, aumid: o.aumid, exe: o.exe, pid: o.pid, minimized: unsafe { IsIconic(h).as_bool() }, monitor })
            })
            .collect();
        let live: std::collections::HashSet<isize> = out.iter().map(|w| w.hwnd).collect();
        owners.retain(|h, _| live.contains(h));
        out
    }
}

pub fn foreground() -> isize {
    unsafe { id(GetForegroundWindow()) }
}
/// The window itself, or the main one if it is a dialog of it.
pub fn root_owner(h: isize) -> isize {
    unsafe { id(GetAncestor(hwnd(h), GA_ROOTOWNER)) }
}
pub fn pid(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}
pub fn exists(h: isize) -> bool {
    unsafe { IsWindow(Some(hwnd(h))).as_bool() }
}
pub fn activate(h: isize) {
    unsafe {
        let w = hwnd(h);
        // Windows refuses this for programs that run as administrator, but lets us switch to them,
        // which brings them back as well.
        if IsIconic(w).as_bool() && !ShowWindowAsync(w, SW_RESTORE).as_bool() {
            crate::util::earn_foreground();
            SwitchToThisWindow(w, true);
        }
    }
    front(h);
}
/// Give it the keyboard, whatever state it is in.
pub fn front(h: isize) {
    crate::util::earn_foreground();
    unsafe {
        // Bring its open dialog, if there is one.
        let _ = SetForegroundWindow(GetLastActivePopup(hwnd(h)));
    }
}

/// What is seen of a window that shares a screen with others, and the part of that screen windows may use.
/// Nothing for one that is hidden, maximised or always on top.
pub fn placed(h: isize) -> Option<(Rect, Rect)> {
    unsafe {
        let w = hwnd(h);
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() || WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32).contains(WS_EX_TOPMOST) {
            return None;
        }
        let mut q = RECT::default();
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            GetWindowRect(w, &mut q).ok()?;
        }
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut i).as_bool().then(|| (from(q), from(i.rcWork)))
    }
}
/// Put windows right behind another one, without giving them the keyboard.
pub fn behind(h: isize, others: &[isize]) {
    let mut above = h;
    for o in others.iter().filter(|o| exists(**o)) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        if unsafe { SetWindowPos(hwnd(*o), Some(hwnd(above)), 0, 0, 0, 0, flags) }.is_ok() {
            above = *o;
        }
    }
}

/// Let whoever wants to come to the front, as far as this is ours to give.
pub fn let_forward() {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// Where a window ends up when it is dropped somewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landing {
    pub monitor: isize,
    /// What will be seen of it, on the desktop.
    pub seen: Rect,
    /// Its real place, which includes the invisible edges that are there to be grabbed.
    place: Rect,
    maximized: bool,
}
fn from(r: RECT) -> Rect {
    rect(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}
/// Where window `h` goes when it is dropped at that point of the desktop. A maximised one stays
/// maximised and a full-screen one full-screen, so on the screen they are on they go nowhere.
/// Others keep their size.
pub fn landing(h: isize, x: i32, y: i32) -> Option<Landing> {
    unsafe {
        let w = hwnd(h);
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(w, &mut p).ok()?;
        let info = |m: HMONITOR| {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            GetMonitorInfoW(m, &mut i).as_bool().then_some(i)
        };
        let dpi = |m: HMONITOR| {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            x as f32
        };
        let (was, to) = (MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST));
        let (old, new) = (info(was)?, info(to)?);
        let hidden = IsIconic(w).as_bool();
        let maximized = IsZoomed(w).as_bool() || hidden && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        if maximized && !hidden && was == to {
            return None;
        }
        let mut place = from(p.rcNormalPosition);
        let mut edges = [0.0; 4];
        if !hidden && !maximized {
            let mut r = RECT::default();
            GetWindowRect(w, &mut r).ok()?;
            place = from(r);
            if r == old.rcMonitor {
                let all = from(new.rcMonitor);
                return (was != to).then_some(Landing { monitor: id_of(to), seen: all, place: all, maximized });
            }
            let mut q = RECT::default();
            if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
                edges = [q.left - r.left, q.top - r.top, r.right - q.right, r.bottom - q.bottom].map(|e| e.max(0) as f32);
            }
        }
        let k = dpi(to) / dpi(was);
        let [l, t, r, b] = edges;
        let seen = land(((place.w - l - r) * k, (place.h - t - b) * k), (x as f32, y as f32), from(new.rcWork));
        let place = rect(seen.x - l * k, seen.y - t * k, seen.w + (l + r) * k, seen.h + (t + b) * k);
        Some(Landing { monitor: id_of(to), seen: if maximized { from(new.rcWork) } else { seen }, place, maximized })
    }
}
/// Move it there. `false` when Windows does not allow it, because the program
/// runs as administrator. A program that hangs moves when it is back.
pub fn move_to(h: isize, l: &Landing) -> bool {
    unsafe {
        let (w, r) = (hwnd(h), l.place);
        if IsIconic(w).as_bool() || IsZoomed(w).as_bool() {
            let p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                flags: WPF_ASYNCWINDOWPLACEMENT,
                showCmd: SW_SHOWNOACTIVATE.0 as u32,
                rcNormalPosition: RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 },
                ..Default::default()
            };
            if SetWindowPlacement(w, &p).is_err() {
                return false;
            }
        }
        // On a screen with another scale it changes its size by itself, so it is told twice.
        for _ in 0..2 {
            if SetWindowPos(w, None, r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS).is_err() {
                return false;
            }
        }
        if l.maximized {
            let _ = ShowWindowAsync(w, SW_MAXIMIZE);
        }
        true
    }
}
/// What is seen of a window.
pub fn frame(h: isize) -> Option<Rect> {
    let mut q = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(hwnd(h), DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            GetWindowRect(hwnd(h), &mut q).ok()?;
        }
    }
    Some(from(q))
}
/// Where a window is, to put it there again: left, top, width, height, and whether it is maximised.
pub fn whereabouts(h: isize) -> Option<([i32; 4], bool)> {
    let four = |r: RECT| [r.left, r.top, r.right - r.left, r.bottom - r.top];
    unsafe {
        let w = hwnd(h);
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        if !IsZoomed(w).as_bool() {
            return Some((four(r), false));
        }
        // Only the screen matters; made smaller, it leaves some room around.
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut i).ok().ok()?;
        let [x, y, w, h] = four(i.rcWork);
        Some(([x + w / 10, y + h / 10, w * 8 / 10, h * 8 / 10], true))
    }
}
/// The part of a screen that windows may have.
pub fn work_area(monitor: isize) -> Option<Rect> {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { GetMonitorInfoW(HMONITOR(monitor as _), &mut i) }.as_bool().then(|| from(i.rcWork))
}
/// Let what is seen of a window fill that place exactly. Waits a moment, so not for the interface's thread.
pub fn fit(h: isize, seen: Rect) -> bool {
    let four = |r: Rect| [r.x as i32, r.y as i32, r.w as i32, r.h as i32];
    if !put(h, four(seen), false) {
        return false;
    }
    std::thread::sleep(std::time::Duration::from_millis(60));
    // Around it are edges to be grabbed that nobody sees.
    let mut r = RECT::default();
    let (Ok(()), Some(f)) = (unsafe { GetWindowRect(hwnd(h), &mut r) }, frame(h)) else { return true };
    let w = from(r);
    let [l, t, e, b] = [f.x - w.x, f.y - w.y, w.right() - f.right(), w.bottom() - f.bottom()].map(|v| v.clamp(0.0, 40.0));
    put(h, four(rect(seen.x - l, seen.y - t, seen.w + l + e, seen.h + t + b)), false)
}
/// Written on a window of the file manager, for the shell: which folder it shows.
const FOLDER: PCWSTR = w!("Shelly.Folder");
pub fn tell_folder(h: isize, path: &str) {
    unsafe {
        forget_folder(h);
        // Longer names do not fit into an atom.
        let atom = if path.is_empty() || path.encode_utf16().count() > 250 { 0 } else { GlobalAddAtomW(&HSTRING::from(path)) };
        if atom != 0 {
            let _ = SetPropW(hwnd(h), FOLDER, Some(HANDLE(atom as usize as _)));
        }
    }
}
/// Before the window goes: the name would stay behind in Windows.
pub fn forget_folder(h: isize) {
    unsafe {
        if let Ok(old) = RemovePropW(hwnd(h), FOLDER) {
            GlobalDeleteAtom(old.0 as usize as u16);
        }
    }
}
pub fn folder_of(h: isize) -> Option<String> {
    unsafe {
        let atom = GetPropW(hwnd(h), FOLDER).0 as usize as u16;
        let mut b = [0u16; 256];
        let n = if atom == 0 { 0 } else { GlobalGetAtomNameW(atom, &mut b) };
        (n > 0).then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
}
/// Put it there, whatever state it is in. `false` when Windows does not allow it.
pub fn put(h: isize, place: [i32; 4], maximized: bool) -> bool {
    unsafe {
        let w = hwnd(h);
        let [mut x, mut y, cx, cy] = place;
        let r = RECT { left: x, top: y, right: x + cx, bottom: y + cy };
        let m = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        if MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid() {
            // That screen is not there now.
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(m, &mut i).as_bool() {
                (x, y) = (i.rcWork.left, i.rcWork.top);
            }
        }
        let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let hidden = IsIconic(w).as_bool();
        let was = IsZoomed(w).as_bool() || hidden && GetWindowPlacement(w, &mut p).is_ok() && p.flags.contains(WPF_RESTORETOMAXIMIZED);
        if maximized && was && MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) == m {
            return !hidden || ShowWindowAsync(w, SW_RESTORE).as_bool();
        }
        let place = rect(x as f32, y as f32, cx as f32, cy as f32);
        move_to(h, &Landing { monitor: id_of(m), seen: place, place, maximized })
    }
}
fn id_of(m: HMONITOR) -> isize {
    m.0 as isize
}
/// A window of our file manager.
pub fn ours(h: isize) -> bool {
    class(hwnd(h)) == "ShellyFiles"
}
pub fn minimize(h: isize) {
    unsafe {
        // Those have their own way to go.
        if ours(h) {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
            return;
        }
        // A program that runs as administrator does not take this from us, but it does take the command of its own menu.
        if !ShowWindowAsync(hwnd(h), SW_MINIMIZE).as_bool() {
            let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
        }
    }
}
pub fn close(h: isize) {
    unsafe {
        let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
    }
}
pub fn hung(h: isize) -> bool {
    unsafe { IsHungAppWindow(hwnd(h)).as_bool() }
}
/// The process that draws the desktop.
pub fn is_shell(pid: u32) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(GetShellWindow(), Some(&mut p)) };
    pid == 0 || pid == p
}
/// End a program, but never the desktop.
pub fn end_task(pid: u32) -> bool {
    !is_shell(pid) && end(pid)
}
pub fn end(pid: u32) -> bool {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let r = TerminateProcess(p, 1).is_ok();
        let _ = CloseHandle(p);
        r
    }
}
pub fn elevated(pid: u32) -> bool {
    use windows::Win32::Security::*;
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true };
        let mut t = HANDLE::default();
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut t).is_ok() && GetTokenInformation(t, TokenElevation, Some(&mut e as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(t);
        let _ = CloseHandle(p);
        !ok || e.TokenIsElevated != 0
    }
}

fn is_fullscreen_window(class: &str, style: WINDOW_STYLE, zoomed: bool, r: RECT, q: RECT, work: RECT) -> bool {
    if matches!(class, "Progman" | "WorkerW" | "Shell_TrayWnd" | "XamlExplorerHostIslandWindow" | "IslandWindow" | "Windows.UI.Core.CoreWindow" | "ForegroundStaging" | "MultitaskingViewFrame") {
        return false;
    }
    // Programs that draw their own title bar clear `WS_CAPTION`, or resize to `rcWork` without
    // `WS_MAXIMIZE`, and while the taskbar is hidden `rcWork` is the whole screen.
    // Being maximised alone says nothing: a browser that was maximised still is while it plays a video in full
    // screen, but it has taken its frame off.
    let covers = r.left <= q.left && r.top <= q.top && r.right >= q.right && r.bottom >= q.bottom;
    let resizable = style.contains(WS_THICKFRAME);
    let maximised = zoomed || style.contains(WS_MAXIMIZE);
    // Without a title and over the room that is kept for the bar: nobody gets there by being maximised the usual way.
    if zoomed && !style.contains(WS_CAPTION) && covers && (work.bottom - work.top < q.bottom - q.top || work.right - work.left < q.right - q.left) {
        return true;
    }
    if maximised && (resizable || style.contains(WS_CAPTION)) || resizable && !style.contains(WS_POPUP) {
        return false;
    }
    covers
}

/// The monitor a window covers completely, taskbar area included.
pub fn fullscreen(h: isize) -> Option<isize> {
    unsafe {
        let w = hwnd(h);
        if h == 0 || !IsWindowVisible(w).as_bool() || cloaked(w) {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongW(w, GWL_EXSTYLE) as u32);
        if overlay_style(ex) {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONULL);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut i).as_bool() {
            return None;
        }
        let style = WINDOW_STYLE(GetWindowLongW(w, GWL_STYLE) as u32);
        is_fullscreen_window(&class(w), style, IsZoomed(w).as_bool(), r, i.rcMonitor, i.rcWork).then_some(m.0 as isize)
    }
}
/// Does what is visible of a window reach into this part of a monitor (`left, top, right, bottom`)?
pub fn reaches(h: isize, monitor: isize, (l, t, r, b): (i32, i32, i32, i32)) -> bool {
    unsafe {
        let w = hwnd(h);
        // A maximised window hangs a little over the edges, into the next monitor.
        if IsZoomed(w).as_bool() && MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST).0 as isize != monitor {
            return false;
        }
        let mut q = RECT::default();
        // Without the invisible edges that are there to be grabbed.
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut q as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(w, &mut q).is_err() {
            return false;
        }
        q.left < r && q.right > l && q.top < b && q.bottom > t
    }
}
/// Windows itself says a full-screen game is running.
pub fn game_running() -> bool {
    unsafe { SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) }
}
/// Windows keeps a list of the games it has seen, for its Game Bar and Game Mode. It knows those that come from no shop
/// and those that fill the screen with an ordinary window. `exe` is a full path in small letters.
pub fn listed_game(exe: &str) -> bool {
    const LIST: &str = r"System\GameConfigStore\Children";
    /// A game started for the first time may join the list a moment later, so a no is asked about again.
    const AGAIN: Duration = Duration::from_secs(5);
    thread_local!(static LAST: RefCell<(String, bool, Option<Instant>)> = const { RefCell::new((String::new(), false, None)) });
    if exe.is_empty() {
        return false;
    }
    LAST.with_borrow_mut(|last| {
        if last.0 != exe || !last.1 && last.2.is_none_or(|t| t.elapsed() > AGAIN) {
            let yes = reg_keys(HKEY_CURRENT_USER, LIST).iter().any(|k| reg_text(HKEY_CURRENT_USER, &format!("{LIST}\\{k}"), "MatchedExeFullPath").is_some_and(|p| p.to_lowercase() == exe));
            *last = (exe.into(), yes, Some(Instant::now()));
        }
        last.1
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// Something appeared, disappeared, moved between desktops or was minimised.
    List,
    /// Another process took the foreground.
    Foreground,
    /// The window in front moved or changed size; only with `FOLLOW`.
    Moved,
    /// A taskbar window of Explorer was shown.
    Taskbar,
}

/// Report `Change::Moved` as well.
pub static FOLLOW: AtomicBool = AtomicBool::new(false);
/// While a window is dragged it moves with every step of the mouse; this often is enough.
const MOVES: Duration = Duration::from_millis(50);

thread_local! {
    static POST: RefCell<Option<Post<Change>>> = const { RefCell::new(None) };
    static FOLLOWED: Cell<Option<HWINEVENTHOOK>> = const { Cell::new(None) };
    static MOVED: Cell<Option<Instant>> = const { Cell::new(None) };
    static SHOWN: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Watch for what the shell hook does not report. Runs on its own thread; costs nothing while nothing happens.
pub fn watch(post: Post<Change>) {
    unsafe extern "system" fn hook(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
        if obj != OBJID_WINDOW.0 || child != 0 || h.is_invalid() {
            return;
        }
        let what = match ev {
            EVENT_SYSTEM_FOREGROUND => {
                follow(h);
                Change::Foreground
            }
            EVENT_SYSTEM_MOVESIZEEND if !FOLLOW.load(Relaxed) => return,
            EVENT_SYSTEM_MOVESIZEEND => Change::Moved,
            EVENT_OBJECT_LOCATIONCHANGE => {
                let now = Instant::now();
                if unsafe { GetAncestor(h, GA_ROOT) } != h || MOVED.get().is_some_and(|t| now - t < MOVES) {
                    return;
                }
                MOVED.set(Some(now));
                Change::Moved
            }
            EVENT_OBJECT_SHOW => {
                if !matches!(class(h).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                    return;
                }
                // Explorer may show it as often as we hide it. Whoever hears of it looks again a little later.
                let now = Instant::now();
                if SHOWN.get().is_some_and(|t| now - t < MOVES) {
                    return;
                }
                SHOWN.set(Some(now));
                Change::Taskbar
            }
            _ => Change::List,
        };
        POST.with_borrow(|p| {
            if let Some(p) = p {
                p(what)
            }
        });
    }
    /// Places are reported for everything that moves, the pointer included, so listen to one thread only.
    fn follow(h: HWND) {
        unsafe {
            if let Some(old) = FOLLOWED.take() {
                let _ = UnhookWinEvent(old);
            }
            if FOLLOW.load(Relaxed) {
                let thread = GetWindowThreadProcessId(h, None);
                if thread != 0 {
                    let e = EVENT_OBJECT_LOCATIONCHANGE;
                    FOLLOWED.set(Some(SetWinEventHook(e, e, None, Some(hook), 0, thread, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)));
                }
            }
        }
    }
    crate::util::thread("windows", move || unsafe {
        POST.set(Some(post));
        for (a, b) in [
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW),
        ] {
            SetWinEventHook(a, b, None, Some(hook), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
        follow(GetForegroundWindow());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            DispatchMessageW(&m);
        }
    });
}

/// Windows that let through what is behind them, and whether they could before.
static THIN: std::sync::Mutex<Vec<(isize, bool)>> = std::sync::Mutex::new(vec![]);

/// The window in front, unless that is the desktop or a bar.
pub fn in_front() -> Option<isize> {
    let h = root_owner(foreground());
    (h != 0 && !matches!(class(hwnd(h)).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")).then_some(h)
}
/// Keep a window on top of the others, or no longer. Says how it is now; nothing if Windows does not allow it.
pub fn above(h: isize) -> Option<bool> {
    unsafe {
        let on = GetWindowLongW(hwnd(h), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0;
        let place = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        if IsHungAppWindow(hwnd(h)).as_bool() {
            return None;
        }
        // While another program is in front Windows says yes to this and does nothing, unless we share
        // its input for that moment.
        let me = GetCurrentThreadId();
        for _ in 0..15 {
            let front = GetWindowThreadProcessId(GetForegroundWindow(), None);
            let joined = front != me && AttachThreadInput(me, front, true).as_bool();
            let r = SetWindowPos(hwnd(h), Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if joined {
                let _ = AttachThreadInput(me, front, false);
            }
            r.ok()?;
            if (GetWindowLongW(hwnd(h), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0) == on {
                return Some(on);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }
}
/// One step thinner; after the last one it is solid again. Says how solid it is now, in per cent.
pub fn thinner(h: isize) -> Option<u32> {
    unsafe {
        let w = hwnd(h);
        let ex = GetWindowLongW(w, GWL_EXSTYLE);
        let layered = ex as u32 & WS_EX_LAYERED.0 != 0;
        let mut a = 255u8;
        let mut how = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        let mut key = COLORREF(0);
        if layered && (GetLayeredWindowAttributes(w, Some(&mut key), Some(&mut a), Some(&mut how)).is_err() || how.0 & LWA_COLORKEY.0 != 0) {
            // It draws its own edges that way.
            return None;
        }
        let now = if how.0 & LWA_ALPHA.0 != 0 { (a as u32 * 100 + 127) / 255 } else { 100 };
        let next = [85, 70, 50].into_iter().find(|n| *n < now).unwrap_or(100);
        let mut thin = THIN.lock().unwrap();
        if next == 100 {
            solid(h, thin.iter().position(|t| t.0 == h).is_some_and(|i| thin.remove(i).1));
            return Some(100);
        }
        if !layered && SetWindowLongW(w, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as i32) == 0 && ex != 0 {
            return None;
        }
        SetLayeredWindowAttributes(w, COLORREF(0), (next * 255 / 100) as u8, LWA_ALPHA).ok()?;
        if !thin.iter().any(|t| t.0 == h) {
            thin.push((h, layered));
        }
        Some(next)
    }
}
fn solid(h: isize, stays: bool) {
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd(h), COLORREF(0), 255, LWA_ALPHA);
        if !stays {
            SetWindowLongW(hwnd(h), GWL_EXSTYLE, GetWindowLongW(hwnd(h), GWL_EXSTYLE) & !(WS_EX_LAYERED.0 as i32));
        }
    }
}
/// Nobody would be there to make them solid again.
pub fn all_solid() {
    for (h, stays) in std::mem::take(&mut *THIN.lock().unwrap()) {
        solid(h, stays);
    }
}

/// A readable name for a program without one: its file description, else the file name.
pub fn describe(exe: &str) -> String {
    use windows::Win32::Storage::FileSystem::*;
    let read = || unsafe {
        let p = HSTRING::from(exe);
        let n = GetFileVersionInfoSizeW(&p, None);
        if n == 0 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(&p, None, n, b.as_mut_ptr() as _).ok()?;
        let (mut q, mut len) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(b.as_ptr() as _, w!(r"\VarFileInfo\Translation"), &mut q, &mut len).as_bool() || len < 4 {
            return None;
        }
        let t = std::slice::from_raw_parts(q as *const u16, 2);
        let key = HSTRING::from(format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", t[0], t[1]));
        if !VerQueryValueW(b.as_ptr() as _, &key, &mut q, &mut len).as_bool() || len < 2 {
            return None;
        }
        let s = text(std::slice::from_raw_parts(q as *const u16, len as usize));
        (!s.trim().is_empty()).then(|| s.trim().to_string())
    };
    read().unwrap_or_else(|| file_stem(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_gets_thinner_and_solid_again() {
        unsafe {
            let h = CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), w!("thin"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            let flags = || GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let was = flags();
            assert_eq!([0; 4].map(|_| thinner(id(h)).unwrap()), [85, 70, 50, 100]);
            assert_eq!(flags(), was);
            assert_eq!(thinner(id(h)), Some(85));
            solid(id(h), false);
            assert_eq!(flags(), was);
            assert_eq!(above(id(h)), Some(true));
            assert!(flags() & WS_EX_TOPMOST.0 != 0);
            assert_eq!(above(id(h)), Some(false));
            assert_eq!(flags(), was);
            let _ = DestroyWindow(h);
        }
    }
    #[test]
    fn a_signed_window_says_whose_it_is() {
        unsafe {
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("signed"), WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            assert_eq!(owner_of(h).aumid, "");
            sign(id(h), "Shelly.Files").unwrap();
            assert_eq!(owner_of(h).aumid, "Shelly.Files");
            let _ = DestroyWindow(h);
        }
    }
    #[test]
    fn a_program_windows_never_saw_as_a_game_is_not_listed() {
        assert!(!listed_game(""));
        assert!(!listed_game(r"c:\windows\explorer.exe"));
    }
    #[test]
    #[ignore = "needs a computer that has played something"]
    fn games_windows_has_seen_are_listed() {
        let list = r"System\GameConfigStore\Children";
        let all: Vec<_> = reg_keys(HKEY_CURRENT_USER, list).iter().filter_map(|k| reg_text(HKEY_CURRENT_USER, &format!("{list}\\{k}"), "MatchedExeFullPath")).collect();
        assert!(!all.is_empty());
        for p in all {
            assert!(listed_game(&p.to_lowercase()), "{p}");
        }
    }
    #[test]
    fn borderless_maximised_windows_are_not_full_screen() {
        let screen = RECT { left: 0, top: 0, right: 2560, bottom: 1600 };
        let over = RECT { left: -7, top: -7, right: 2567, bottom: 1607 };
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP, false, screen, screen, screen));
        assert!(is_fullscreen_window("UnityWndClass", WINDOW_STYLE(0), false, screen, screen, screen));
        assert!(is_fullscreen_window("Chrome_WidgetWin_1", WS_MAXIMIZE | WS_SYSMENU, true, screen, screen, screen), "a video in a browser that was maximised");
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE, true, over, screen, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_POPUP | WS_THICKFRAME | WS_MAXIMIZE, true, screen, screen, screen));
        assert!(!is_fullscreen_window("Chrome_WidgetWin_1", WS_THICKFRAME, false, screen, screen, screen));
        // Its title was taken off while it was maximised, and there is a bar below.
        let work = RECT { bottom: 1566, ..screen };
        let usual = RECT { bottom: 1574, ..over };
        let bare = WS_THICKFRAME | WS_MAXIMIZE | WS_SYSMENU | WS_MAXIMIZEBOX;
        assert!(is_fullscreen_window("Premiere Pro", bare, true, over, screen, work));
        assert!(!is_fullscreen_window("Premiere Pro", bare, true, usual, screen, work));
        assert!(!is_fullscreen_window("Premiere Pro", bare | WS_CAPTION, true, over, screen, work));
        assert!(!is_fullscreen_window("Premiere Pro", bare, true, over, screen, screen));
        assert!(!is_fullscreen_window("IslandWindow", WS_POPUP, false, screen, screen, screen));
        assert!(!is_fullscreen_window("Windows.UI.Core.CoreWindow", WS_POPUP, false, screen, screen, screen));
    }
    #[test]
    fn click_through_and_overlay_styles() {
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(click_through(WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST));
        assert!(!click_through(WS_EX_TRANSPARENT));
        assert!(!click_through(WS_EX_LAYERED));
        assert!(!click_through(WINDOW_EX_STYLE(0)));
        assert!(overlay_style(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(overlay_style(WS_EX_NOACTIVATE));
        assert!(!overlay_style(WS_EX_TOOLWINDOW));
        assert!(!overlay_style(WS_EX_TOPMOST));
    }
    /// Shows a window for a moment.
    #[test]
    #[ignore]
    fn a_window_goes_back_to_its_place() {
        unsafe {
            let w = CreateWindowExW(WS_EX_NOACTIVATE, w!("STATIC"), w!("place"), WS_OVERLAPPEDWINDOW, 120, 130, 500, 400, None, None, None, None).unwrap();
            let h = id(w);
            let settle = || {
                for _ in 0..40 {
                    let mut m = MSG::default();
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&m);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            };
            let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
            settle();
            let (place, big) = whereabouts(h).unwrap();
            assert!(!big && frame(h).is_some());
            for from in [SW_SHOWMINNOACTIVE, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE] {
                let _ = SetWindowPos(w, None, 300, 300, 640, 480, SWP_NOACTIVATE | SWP_NOZORDER);
                let _ = ShowWindow(w, from);
                settle();
                assert!(put(h, place, false));
                settle();
                assert_eq!((whereabouts(h), IsIconic(w).as_bool()), (Some((place, false)), false), "{from:?}");
            }
            let _ = ShowWindow(w, SW_SHOWMAXIMIZED);
            settle();
            let full = whereabouts(h).unwrap();
            assert!(full.1);
            for from in [SW_SHOWNOACTIVATE, SW_SHOWMINNOACTIVE] {
                let _ = ShowWindow(w, SW_RESTORE);
                let _ = ShowWindow(w, from);
                settle();
                assert!(put(h, full.0, true));
                settle();
                assert_eq!(whereabouts(h), Some(full), "{from:?}");
            }
            // On a screen that is gone.
            assert!(put(h, [90_000, 90_000, 500, 400], false));
            settle();
            assert!(!MonitorFromWindow(w, MONITOR_DEFAULTTONULL).is_invalid());
            let _ = DestroyWindow(w);
        }
    }
}
