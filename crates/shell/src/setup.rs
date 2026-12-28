//! The window of the installer. The installer is this very program under a name with "setup" in it: there
//! is one file to download, and it copies itself to its place.
use crate::area::{class, run_messages};
use crate::canvas::{Canvas, Ink};
use crate::install::{self, Wish};
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect, APP};
use smooth_platform::util;
use std::cell::RefCell;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 500.0;
const H: f32 = 424.0;
const PAD: f32 = 36.0;
const ACCENT: Color = rgb(0x818cf8);
const TEXT: Color = rgb(0xf4f4f5);
/// The first Windows 11.
const OLDEST: u32 = 22000;
const ENDED: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    Close,
    Files,
    Autostart,
    Go,
}
struct Setup {
    k: f32,
    wish: Wish,
    /// The version that is there already.
    was: Option<String>,
    old_windows: bool,
    busy: bool,
    failed: Option<String>,
    over: Option<On>,
    /// Chosen with the keyboard.
    focus: Option<On>,
}
thread_local!(static ME: RefCell<Option<Setup>> = const { RefCell::new(None) });

/// Browsers add a number to the name of a file that is there twice.
pub fn named() -> bool {
    std::env::current_exe().ok().and_then(|p| Some(p.file_stem()?.to_string_lossy().to_lowercase())).is_some_and(|n| n.contains("setup"))
}
fn windows_build() -> u32 {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    util::reg_text(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, key, "CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(OLDEST)
}

pub fn run() {
    if let Err(e) = show() {
        install::failed(&e);
    }
}

fn show() -> Result<()> {
    unsafe {
        let (x, y) = util::cursor();
        let id = util::monitor_at(x, y);
        let all = util::monitors();
        let Some(m) = all.iter().find(|m| m.id == id).or(all.first()) else { return Ok(()) };
        let was = install::installed();
        let files = smooth_core::config::Config::load(&crate::app::file("config.toml")).general.files_key;
        let wish = Wish { autostart: was.is_none() || install::autostart(), files };
        ME.set(Some(Setup { k: m.scale, wish, was, old_windows: windows_build() < OLDEST, busy: false, failed: None, over: None, focus: None }));
        let me = class(w!("ShellySetup"), Some(proc), IDC_ARROW)?;
        let (w, h) = ((W * m.scale) as i32, (H * m.scale) as i32);
        let win = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_APPWINDOW,
            w!("ShellySetup"),
            &HSTRING::from(format!("{} {APP}", tr("Install"))),
            WS_POPUP | WS_SYSMENU | WS_MINIMIZEBOX,
            m.x + (m.w - w) / 2,
            m.y + (m.h - h) / 2,
            w,
            h,
            None,
            None,
            Some(me),
            None,
        )?;
        if let Ok(icon) = LoadIconW(Some(me), PCWSTR(1 as _)) {
            SendMessageW(win, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(icon.0 as isize)));
        }
        paint(win);
        let _ = ShowWindow(win, SW_SHOW);
        let _ = SetForegroundWindow(win);
        run_messages();
        Ok(())
    }
}

fn paint(h: HWND) {
    ME.with_borrow(|s| {
        let _ = s.as_ref().map(|s| s.paint(h));
    });
}

impl Setup {
    fn can_go(&self) -> bool {
        !self.busy && !self.old_windows
    }
    /// What can be pressed, and where.
    fn places(&self) -> [(On, Rect); 4] {
        let w = W - 2.0 * PAD;
        [(On::Close, rect(W - 50.0, 16.0, 34.0, 34.0)), (On::Files, rect(PAD, 192.0, w, 62.0)), (On::Autostart, rect(PAD, 262.0, w, 62.0)), (On::Go, rect(PAD, H - 36.0 - 46.0, w, 46.0))]
    }
    fn at(&self, x: f32, y: f32) -> Option<On> {
        let on = self.places().into_iter().find(|p| p.1.contains(x / self.k, y / self.k))?.0;
        (on == On::Close && !self.busy || self.can_go()).then_some(on)
    }
    fn paint(&self, h: HWND) -> Result<()> {
        unsafe {
            let k = self.k;
            let c = Canvas::new((W * k) as i32, (H * k) as i32)?;
            let up = |r: Rect| rect(r.x * k, r.y * k, r.w * k, r.h * k);
            let ink = |size: f32, weight: u16, color: Color| Ink { size: size * k, weight, color, center: false };
            c.draw(|c| {
                c.on.Clear(None);
                let all = up(rect(0.5, 0.5, W - 1.0, H - 1.0));
                c.fill(all, 22.0 * k, rgb(0x141418))?;
                c.stroke(all, 22.0 * k, k, Color::WHITE.alpha(0.13))?;
                // The mark: four drops around a point.
                for (i, col) in [ACCENT, ACCENT.mix(TEXT, 0.55), ACCENT.mix(TEXT, 0.55), ACCENT].into_iter().enumerate() {
                    c.fill(up(rect(PAD + (i % 2) as f32 * 22.0, 34.0 + (i / 2) as f32 * 22.0, 18.5, 18.5)), 7.0 * k, col)?;
                }
                c.words(&format!("{APP} {}", env!("CARGO_PKG_VERSION")), up(rect(PAD + 60.0, 32.0, 320.0, 26.0)), ink(22.0, 600, TEXT))?;
                let dim = TEXT.alpha(0.62);
                c.words(tr("A bar, search and file manager for Windows 11"), up(rect(PAD + 60.0, 58.0, W - 2.0 * PAD - 60.0, 20.0)), ink(13.0, 400, dim))?;
                let (a, b) = match (&self.failed, self.old_windows) {
                    (_, true) => (tr("This computer has an older Windows."), tr("Shelly needs Windows 11.")),
                    (Some(e), _) => (tr("That did not work:"), e.as_str()),
                    (None, _) if self.was.is_some() => (tr("Shelly is here already and will be updated."), tr("Your settings, notes and lists stay as they are.")),
                    _ => (tr("It takes the place of the taskbar; quit it and the taskbar comes back."), tr("Only for you, without administrator rights. Remove it like any app.")),
                };
                let first = if self.failed.is_some() || self.old_windows { rgb(0xfb7185) } else { TEXT };
                c.words(a, up(rect(PAD, 108.0, W - 2.0 * PAD, 20.0)), ink(13.0, 400, first))?;
                c.words(b, up(rect(PAD, 130.0, W - 2.0 * PAD, 20.0)), ink(13.0, 400, dim))?;
                c.words(tr("Options"), up(rect(PAD, 162.0, 200.0, 20.0)), ink(12.0, 600, dim))?;
                for (on, r) in self.places() {
                    let hot = self.over == Some(on) || self.focus == Some(on);
                    match on {
                        On::Close => {
                            if hot {
                                c.fill(up(r), 17.0 * k, Color::WHITE.alpha(0.1))?;
                            }
                            c.words("✕", up(r), Ink { center: true, ..ink(14.0, 400, dim) })?;
                        }
                        On::Go => {
                            let col = if self.can_go() { ACCENT.mix(Color::WHITE, if hot { 0.14 } else { 0.0 }) } else { Color::WHITE.alpha(0.1) };
                            c.fill(up(r), r.h / 2.0 * k, col)?;
                            let t = match (self.busy, &self.was) {
                                (true, _) => tr("Installing…"),
                                (_, Some(_)) => tr("Update"),
                                _ => tr("Install"),
                            };
                            c.words(t, up(r), Ink { center: true, ..ink(14.5, 600, if self.can_go() { rgb(0x101014) } else { dim }) })?;
                        }
                        On::Files | On::Autostart => {
                            let (yes, name, sub) = if on == On::Files {
                                (self.wish.files, tr("Shelly Files instead of Explorer (recommended)"), tr("Win+E and folders open in it; can be changed later"))
                            } else {
                                (self.wish.autostart, tr("Start with Windows"), tr("Be there right after signing in"))
                            };
                            c.fill(up(r), 14.0 * k, Color::WHITE.alpha(if hot { 0.09 } else { 0.05 }))?;
                            let b = rect(r.x + 16.0, r.cy() - 10.0, 20.0, 20.0);
                            if yes {
                                c.fill(up(b), 6.0 * k, ACCENT)?;
                                c.words("✓", up(b), Ink { center: true, ..ink(13.0, 700, rgb(0x101014)) })?;
                            } else {
                                c.stroke(up(b.inset(0.75, 0.75)), 5.5 * k, 1.5 * k, TEXT.alpha(0.4))?;
                            }
                            let x = b.right() + 14.0;
                            c.words(name, up(rect(x, r.y + 11.0, r.right() - x - 12.0, 20.0)), ink(13.5, 600, TEXT))?;
                            c.words(sub, up(rect(x, r.y + 31.0, r.right() - x - 12.0, 18.0)), ink(12.0, 400, dim))?;
                        }
                    }
                    if self.focus == Some(on) {
                        c.stroke(up(r.inset(-3.0, -3.0)), (if matches!(on, On::Files | On::Autostart) { 17.0 } else { r.h / 2.0 + 3.0 }) * k, 1.5 * k, ACCENT)?;
                    }
                }
                Ok(())
            })?;
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(h, None, None, Some(&SIZE { cx: c.w, cy: c.h }), Some(c.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)
        }
    }
}

fn press(h: HWND, on: On) {
    let go = ME.with_borrow_mut(|s| {
        let s = s.as_mut()?;
        match on {
            On::Files => s.wish.files ^= true,
            On::Autostart => s.wish.autostart ^= true,
            On::Go if s.can_go() => {
                s.busy = true;
                s.failed = None;
                return Some(s.wish);
            }
            _ => {}
        }
        None
    });
    if on == On::Close {
        let _ = unsafe { DestroyWindow(h) };
        return;
    }
    paint(h);
    if let Some(w) = go {
        let to = util::id(h);
        util::thread("setup", move || {
            let e = install::install(Some(w)).err().map(|e| Box::into_raw(Box::new(e.message())) as isize);
            let _ = unsafe { PostMessageW(Some(util::hwnd(to)), ENDED, WPARAM(0), LPARAM(e.unwrap_or(0))) };
        });
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let at = |l: LPARAM| ME.with_borrow(|s| s.as_ref().and_then(|s| s.at((l.0 & 0xffff) as i16 as f32, (l.0 >> 16 & 0xffff) as i16 as f32)));
        let busy = || ME.with_borrow(|s| s.as_ref().is_some_and(|s| s.busy));
        let hover = |on: Option<On>| {
            if ME.with_borrow_mut(|s| s.as_mut().is_some_and(|s| std::mem::replace(&mut s.over, on) != on)) {
                paint(h);
            }
        };
        match m {
            WM_MOUSEMOVE => {
                hover(at(l));
                let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 });
            }
            WM_MOUSELEAVE => hover(None),
            // The window is moved by any place where nothing can be pressed.
            WM_LBUTTONDOWN if at(l).is_none() => {
                let _ = ReleaseCapture();
                SendMessageW(h, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), None);
            }
            WM_LBUTTONUP => {
                if let Some(on) = at(l) {
                    press(h, on);
                }
            }
            WM_KEYDOWN if !busy() => match VIRTUAL_KEY(w.0 as u16) {
                VK_ESCAPE => press(h, On::Close),
                VK_TAB => {
                    let back = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    ME.with_borrow_mut(|s| {
                        if let Some(s) = s {
                            let all = [On::Files, On::Autostart, On::Go, On::Close];
                            let n = s.focus.and_then(|f| all.iter().position(|a| *a == f));
                            s.focus = Some(all[n.map_or(if back { 3 } else { 0 }, |n| (n + if back { 3 } else { 1 }) % 4)]);
                        }
                    });
                    paint(h);
                }
                VK_SPACE | VK_RETURN => {
                    let on = ME.with_borrow(|s| s.as_ref().and_then(|s| s.focus));
                    press(h, on.unwrap_or(On::Go));
                }
                _ => {}
            },
            // It is in the middle of copying.
            WM_CLOSE if busy() => {}
            ENDED if l.0 == 0 => {
                let _ = DestroyWindow(h);
            }
            ENDED => {
                let e = *Box::from_raw(l.0 as *mut String);
                ME.with_borrow_mut(|s| {
                    if let Some(s) = s {
                        (s.busy, s.failed) = (false, Some(e));
                    }
                });
                paint(h);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}
