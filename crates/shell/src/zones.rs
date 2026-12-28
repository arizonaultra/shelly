//! While a window is dragged by its title, the ways to divide the screen come down from the top.
//! Dropped on one of the parts, the window takes that place. Everything happens on one thread.
use crate::area::{class, run_messages};
use crate::canvas::Canvas;
use smooth_core::color::{rgb, Color};
use smooth_core::{rect, Rect};
use smooth_platform::{util, wins};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_LBUTTON;
use windows::Win32::UI::WindowsAndMessaging::*;

static ON: AtomicBool = AtomicBool::new(false);
static WAYS: Mutex<Vec<Vec<Rect>>> = Mutex::new(vec![]);

/// Offer these, or nothing.
pub fn set(on: bool, ways: &str) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    *WAYS.lock().unwrap() = smooth_core::zones::list(ways);
    ON.store(on, Relaxed);
    if on && !STARTED.swap(true, Relaxed) {
        util::thread("zones", || {
            let _ = watch();
        });
    }
}

const ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
/// Windows has a bar of its own there. Two of them would be in each other's way, so its is switched
/// off, and on again if it was on before.
pub fn windows_bar(ours: bool) {
    let mark = util::data_dir().join("snapbar.off");
    if ours {
        if util::reg_u32(HKEY_CURRENT_USER, ADVANCED, "EnableSnapBar") != Some(0) && std::fs::write(&mark, "").is_ok() {
            let _ = util::reg_set_u32(HKEY_CURRENT_USER, ADVANCED, "EnableSnapBar", 0);
            changed();
        }
    } else if mark.exists() && util::reg_set_u32(HKEY_CURRENT_USER, ADVANCED, "EnableSnapBar", 1).is_ok() {
        let _ = std::fs::remove_file(mark);
        changed();
    }
}
/// Explorer has read its settings long ago; ask it to do so again.
fn changed() {
    let about = w!("TraySettings");
    unsafe {
        SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(about.as_ptr() as isize)).ok();
    }
}
/// It may still bring its own bar until the next start of Windows. That one is put away as soon as it comes.
fn put_away() {
    let mut last = None;
    while let Ok(h) = unsafe { FindWindowExW(None, last, w!("XamlExplorerHostIslandWindow"), None) } {
        last = Some(h);
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}

const PAD: f32 = 12.0;
const CARD: (f32, f32) = (108.0, 62.0);
const GAP: f32 = 10.0;

struct Drag {
    win: isize,
    /// The screen with the choice on it, how it came, and what is pointed at.
    open: Option<Open>,
}
struct Open {
    monitor: isize,
    work: Rect,
    k: f32,
    place: Rect,
    ways: Vec<Vec<Rect>>,
    since: Instant,
    at: Option<(usize, usize)>,
    painted: Option<(u8, Option<(usize, usize)>)>,
    /// When another place was chosen.
    chosen: Instant,
    still: bool,
    /// How bright the shade is.
    shone: u8,
}
struct Tools {
    drag: Option<Drag>,
    /// The choice, and the shade over the place that is chosen.
    windows: [HWND; 2],
    /// Since when both go out, and how bright they were.
    going: Option<(Instant, u8)>,
}
thread_local!(static ME: RefCell<Option<Tools>> = const { RefCell::new(None) });

fn watch() -> Result<()> {
    unsafe {
        let me = class(w!("ShellyZones"), Some(proc), IDC_ARROW)?;
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
        let new = || CreateWindowExW(ex, w!("ShellyZones"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(me), None);
        ME.set(Some(Tools { drag: None, windows: [new()?, new()?], going: None }));
        SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND, None, Some(moved), 0, 0, WINEVENT_OUTOFCONTEXT);
        run_messages();
        Ok(())
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_TIMER {
        ME.with_borrow_mut(|t| {
            if let Some(t) = t {
                let _ = t.step();
            }
        });
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}
unsafe extern "system" fn moved(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj != OBJID_WINDOW.0 || h.is_invalid() {
        return;
    }
    let drop = ME.with_borrow_mut(|t| {
        let t = t.as_mut()?;
        if ev == EVENT_SYSTEM_MOVESIZESTART {
            if ON.load(Relaxed) && by_the_title(h) {
                t.drag = Some(Drag { win: util::id(h), open: None });
                unsafe { SetTimer(Some(t.windows[0]), 1, 15, None) };
            }
            return None;
        }
        t.end()
    });
    if let Some((win, to)) = drop {
        // Windows finishes its own part of the move first.
        std::thread::sleep(std::time::Duration::from_millis(40));
        wins::fit(win, to);
    }
}
/// Whether it is being moved, and not made larger by an edge.
fn by_the_title(h: HWND) -> bool {
    let (x, y) = util::cursor();
    let at = LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as i32 as isize);
    let mut r = 0usize;
    unsafe {
        SendMessageTimeoutW(h, WM_NCHITTEST, WPARAM(0), at, SMTO_ABORTIFHUNG, 80, Some(&mut r));
        // What cannot change its size does not fit anywhere.
        !(HTLEFT..=HTBOTTOMRIGHT).contains(&(r as u32)) && GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0
    }
}

impl Tools {
    fn end(&mut self) -> Option<(isize, Rect)> {
        unsafe {
            let _ = ShowWindow(self.windows[1], SW_HIDE);
        }
        let d = self.drag.take()?;
        self.out(d.open.as_ref());
        // Still held down: it was Esc, and the window goes back.
        if util::pressed(VK_LBUTTON) {
            return None;
        }
        let o = d.open?;
        let (i, j) = o.at?;
        Some((d.win, o.target(i, j)))
    }
    /// The choice goes out where it is.
    fn out(&mut self, o: Option<&Open>) {
        let was = o.filter(|o| !o.still).and_then(|o| o.painted).map_or(0, |p| p.0);
        self.going = Some((Instant::now(), was));
    }
    fn fade(&mut self) {
        let Some((since, was)) = self.going else { return };
        let t = since.elapsed().as_secs_f32() / 0.1;
        unsafe {
            if t < 1.0 && was > 0 {
                return dim(self.windows[0], (was as f32 * (1.0 - t)) as u8);
            }
            self.going = None;
            for w in self.windows {
                let _ = ShowWindow(w, SW_HIDE);
            }
            if self.drag.is_none() {
                let _ = KillTimer(Some(self.windows[0]), 1);
            }
        }
    }
    fn step(&mut self) -> Result<()> {
        self.fade();
        let Some(d) = &mut self.drag else { return Ok(()) };
        if !util::pressed(VK_LBUTTON) && !util::pressed(windows::Win32::UI::Input::KeyboardAndMouse::VK_RBUTTON) {
            // Its end has not been heard of yet, or never will be.
            return Ok(());
        }
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        let (x, y) = (x as f32, y as f32);
        if d.open.as_ref().is_some_and(|o| o.monitor != m || !o.place.inset(-90.0 * o.k, -90.0 * o.k).contains(x, y) && y > o.work.y + 60.0 * o.k) {
            let was = d.open.take();
            let _ = unsafe { ShowWindow(self.windows[1], SW_HIDE) };
            self.out(was.as_ref());
            return Ok(());
        }
        if d.open.is_none() {
            d.open = Open::new(m, y);
            if d.open.is_some() {
                self.going = None;
            }
        }
        let Some(o) = &mut d.open else { return Ok(()) };
        put_away();
        o.at = o.cells().into_iter().find(|(_, r)| r.contains(x, y)).map(|(n, _)| n);
        o.paint(self.windows)
    }
}
impl Open {
    fn new(monitor: isize, y: f32) -> Option<Open> {
        let k = util::monitors().iter().find(|m| m.id == monitor)?.scale;
        Open::new_on(monitor, wins::work_area(monitor)?, k, y)
    }
    fn new_on(monitor: isize, work: Rect, k: f32, y: f32) -> Option<Open> {
        if y > work.y + 70.0 * k {
            return None;
        }
        let ways = WAYS.lock().unwrap().clone();
        if ways.is_empty() {
            return None;
        }
        let n = ways.len() as f32;
        let (w, h) = ((2.0 * PAD + n * CARD.0 + (n - 1.0) * GAP) * k, (2.0 * PAD + CARD.1) * k);
        Some(Open {
            monitor,
            work,
            k,
            place: rect((work.cx() - w / 2.0).round(), (work.y + 16.0 * k).round(), w.round(), h.round()),
            ways,
            since: Instant::now(),
            at: None,
            painted: None,
            chosen: Instant::now(),
            still: !util::system_look().animations,
            shone: 0,
        })
    }
    /// The parts on the desktop, by way and number.
    fn cells(&self) -> Vec<((usize, usize), Rect)> {
        let (k, p) = (self.k, self.place);
        let mut v = vec![];
        for (i, way) in self.ways.iter().enumerate() {
            let card = rect(p.x + (PAD + i as f32 * (CARD.0 + GAP)) * k, p.y + PAD * k, CARD.0 * k, CARD.1 * k);
            v.extend(way.iter().enumerate().map(|(j, r)| ((i, j), rect(card.x + r.x * card.w, card.y + r.y * card.h, r.w * card.w, r.h * card.h))));
        }
        v
    }
    fn target(&self, i: usize, j: usize) -> Rect {
        let (r, a) = (self.ways[i][j], self.work);
        let (x, y) = ((a.x + r.x * a.w).round(), (a.y + r.y * a.h).round());
        rect(x, y, (a.x + r.right() * a.w).round() - x, (a.y + r.bottom() * a.h).round() - y)
    }
    fn shade(&self, c: &Canvas, r: Rect, accent: Color) -> Result<()> {
        let (k, q) = (self.k, r.inset(6.0 * self.k, 6.0 * self.k));
        c.fill(q, 12.0 * k, accent.alpha(0.2))?;
        c.stroke(q, 12.0 * k, 2.0 * k, accent.alpha(0.9))
    }
    fn choice(&self, c: &Canvas, all: Rect, accent: Color) -> Result<()> {
        let (k, p) = (self.k, self.place);
        c.fill(all, 20.0 * k, rgb(0x1b1b20).alpha(0.96))?;
        c.stroke(all.inset(0.5, 0.5), 20.0 * k, 1.0, Color::WHITE.alpha(0.14))?;
        for (n, r) in self.cells() {
            let r = r.offset(all.x - p.x, all.y - p.y).inset(1.5 * k, 1.5 * k);
            c.fill(r, 6.0 * k, if self.at == Some(n) { accent } else { Color::WHITE.alpha(0.16) })?;
        }
        Ok(())
    }
    fn paint(&mut self, [choice, shade]: [HWND; 2]) -> Result<()> {
        let part = |since: Instant| if self.still { 1.0 } else { (since.elapsed().as_secs_f32() / 0.14).min(1.0) };
        let (t, lit) = (part(self.since), part(self.chosen));
        let see = ((1.0 - (1.0 - t).powi(3)) * 255.0) as u8;
        if self.painted == Some((see, self.at)) {
            if self.at.is_some() && self.shone < 255 {
                self.shone = (lit * 255.0) as u8;
                dim(shade, self.shone);
            }
            return Ok(());
        }
        let was = self.painted.replace((see, self.at));
        let (k, p) = (self.k, self.place);
        let accent = rgb(crate::icons::ACCENT.load(Relaxed));
        let c = Canvas::new(p.w as i32, p.h as i32)?;
        c.draw(|c| {
            unsafe { c.on.Clear(None) };
            self.choice(c, rect(0.0, 0.0, p.w, p.h), accent)
        })?;
        show(choice, &c, (p.x, p.y - (1.0 - t) * 18.0 * k), see)?;
        if was.map(|w| w.1) != Some(self.at) {
            match self.at {
                Some((i, j)) => {
                    let r = self.target(i, j);
                    let c = Canvas::new(r.w as i32, r.h as i32)?;
                    c.draw(|c| {
                        unsafe { c.on.Clear(None) };
                        self.shade(c, rect(0.0, 0.0, r.w, r.h), accent)
                    })?;
                    self.chosen = Instant::now();
                    self.shone = if self.still { 255 } else { 0 };
                    show(shade, &c, (r.x, r.y), self.shone)?;
                    // The choice stays above it.
                    unsafe { SetWindowPos(choice, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)? };
                }
                None => unsafe {
                    let _ = ShowWindow(shade, SW_HIDE);
                },
            }
        }
        Ok(())
    }
}
/// Only how bright it is changes.
fn dim(win: HWND, see: u8) {
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: see, AlphaFormat: AC_SRC_ALPHA as u8 };
    let _ = unsafe { UpdateLayeredWindow(win, None, None, None, None, None, COLORREF(0), Some(&blend), ULW_ALPHA) };
}
/// Put a picture into a layered window, and the window on the desktop.
pub fn show(win: HWND, c: &Canvas, at: (f32, f32), see: u8) -> Result<()> {
    unsafe {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: see, AlphaFormat: AC_SRC_ALPHA as u8 };
        UpdateLayeredWindow(win, None, Some(&POINT { x: at.0 as i32, y: at.1 as i32 }), Some(&SIZE { cx: c.w, cy: c.h }), Some(c.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)?;
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        Ok(())
    }
}

/// For looking at it without a window to be dragged.
pub fn sample(c: &Canvas, on: Rect) -> Result<()> {
    *WAYS.lock().unwrap() = smooth_core::zones::list(smooth_core::zones::USUAL);
    let Some(mut o) = Open::new_on(0, on, 1.0, 0.0) else { return Ok(()) };
    o.at = Some((1, 0));
    c.draw(|c| {
        unsafe { c.on.Clear(Some(&windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: 0.2, g: 0.25, b: 0.35, a: 1.0 })) };
        o.shade(c, o.target(1, 0), rgb(0xa78bfa))?;
        o.choice(c, o.place, rgb(0xa78bfa))
    })
}

/// Both windows shown for a moment, for a test.
#[cfg(test)]
pub fn tried() {
    unsafe {
        let me = class(w!("ShellyZones"), Some(proc), IDC_ARROW).unwrap();
        let new = || CreateWindowExW(WS_EX_LAYERED, w!("ShellyZones"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(me), None).unwrap();
        let both = [new(), new()];
        *WAYS.lock().unwrap() = smooth_core::zones::list(smooth_core::zones::USUAL);
        let mut o = Open::new_on(0, rect(0.0, 0.0, 1200.0, 700.0), 1.0, 0.0).unwrap();
        o.at = Some((2, 1));
        o.paint(both).unwrap();
        assert!(both.iter().all(|w| IsWindowVisible(*w).as_bool()));
        o.at = None;
        o.paint(both).unwrap();
        assert!(!IsWindowVisible(both[1]).as_bool());
        both.iter().for_each(|w| DestroyWindow(*w).unwrap());
    }
}
