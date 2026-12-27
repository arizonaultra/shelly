//! The screen held still, to choose a part of it or to measure what is on it.
use crate::canvas::Canvas;
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::util::{self, thread};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const LINE: Color = rgb(0x38bdf8);
/// Only one of them at a time.
static OPEN: AtomicBool = AtomicBool::new(false);

struct Stage {
    ruler: bool,
    x: i32,
    y: i32,
    canvas: Canvas,
    /// The screen as it was, and the same to paint first each time: darker when a part is chosen.
    shot: Vec<u8>,
    ground: Vec<u8>,
    down: Option<(i32, i32)>,
    at: (i32, i32),
    /// The last thing measured stays for a while.
    kept: Option<Rect>,
    scale: f32,
    done: Option<[i32; 4]>,
}
thread_local!(static STAGE: RefCell<Option<Stage>> = const { RefCell::new(None) });

/// Let a part of the screen be chosen: left, top, width and height on the desktop. `None`: rather not.
pub fn choose(then: impl FnOnce(Option<[i32; 4]>) + Send + 'static) {
    open(false, then)
}
pub fn ruler() {
    open(true, |_| ())
}
fn open(ruler: bool, then: impl FnOnce(Option<[i32; 4]>) + Send + 'static) {
    if OPEN.swap(true, SeqCst) {
        return;
    }
    thread("area", move || {
        // Our own panel should not be in the picture.
        std::thread::sleep(std::time::Duration::from_millis(350));
        let r = show(ruler);
        #[cfg(test)]
        println!("area: {r:?}");
        OPEN.store(false, SeqCst);
        then(r.unwrap_or(None));
    });
}

pub fn class(name: PCWSTR, proc: WNDPROC, cursor: PCWSTR) -> Result<HINSTANCE> {
    unsafe {
        let me: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: proc, hInstance: me, hCursor: LoadCursorW(None, cursor)?, lpszClassName: name, ..Default::default() });
        Ok(me)
    }
}
pub fn run_messages() {
    unsafe {
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

fn show(ruler: bool) -> Result<Option<[i32; 4]>> {
    unsafe {
        let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m));
        let mut canvas = Canvas::new(w, h)?;
        let screen = GetDC(None);
        let r = BitBlt(canvas.dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY);
        ReleaseDC(None, screen);
        // On a desktop that is not shown there is nothing to be copied.
        if !cfg!(test) {
            r?;
        }
        let mut shot = canvas.bytes().to_vec();
        shot.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        let ground = if ruler { shot.clone() } else { shot.iter().enumerate().map(|(i, v)| if i % 4 == 3 { 255 } else { (*v as u32 * 115 / 255) as u8 }).collect() };
        let me = class(w!("ShellyArea"), Some(proc), IDC_CROSS)?;
        let (cx, cy) = util::cursor();
        let scale = util::monitors().iter().find(|m| m.id == util::monitor_at(cx, cy)).map_or(1.0, |m| m.scale);
        STAGE.set(Some(Stage { ruler, x, y, canvas, shot, ground, down: None, at: (cx - x, cy - y), kept: None, scale, done: None }));
        let win = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            w!("ShellyArea"),
            &HSTRING::from(if ruler { tr("Ruler") } else { tr("Choose an area") }),
            WS_POPUP,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(me),
            None,
        )?;
        let _ = ShowWindow(win, SW_SHOW);
        smooth_platform::wins::activate(util::id(win));
        let _ = SetFocus(Some(win));
        run_messages();
        Ok(STAGE.take().and_then(|s| s.done))
    }
}

impl Stage {
    fn screen(&self) -> Rect {
        let (x, y) = (self.at.0 + self.x, self.at.1 + self.y);
        let m = util::monitor_at(x, y);
        util::monitors().iter().find(|s| s.id == m).map_or(rect(0.0, 0.0, self.canvas.w as f32, self.canvas.h as f32), |m| rect((m.x - self.x) as f32, (m.y - self.y) as f32, m.w as f32, m.h as f32))
    }
    /// From where the button went down to where the pointer is.
    fn drawn(&self) -> Option<Rect> {
        let (a, b) = (self.down?, self.at);
        let r = rect(a.0.min(b.0) as f32, a.1.min(b.1) as f32, (a.0 - b.0).abs() as f32 + 1.0, (a.1 - b.1).abs() as f32 + 1.0);
        (r.w > 4.0 || r.h > 4.0).then_some(r)
    }
    fn paint(&mut self) -> Result<()> {
        let ground = std::mem::take(&mut self.ground);
        self.canvas.bytes().copy_from_slice(&ground);
        self.ground = ground;
        let (k, all) = (self.scale, self.screen());
        let part = self.drawn();
        if let (Some(r), false) = (part, self.ruler) {
            // Bright where it is chosen.
            let w = self.canvas.w as usize * 4;
            let shot = std::mem::take(&mut self.shot);
            let to = self.canvas.bytes();
            for y in r.y as usize..r.bottom() as usize {
                let (a, b) = (y * w + r.x as usize * 4, (y * w + r.right() as usize * 4).min((y + 1) * w));
                to[a..b].copy_from_slice(&shot[a..b]);
            }
            self.shot = shot;
        }
        let size = 13.0 * k;
        let me = &*self;
        me.canvas.draw(|c| {
            let hint = if me.ruler { tr("Drag to measure · Esc ends") } else { tr("Drag over an area · Enter: whole screen · Esc: cancel") };
            c.label(hint, (all.cx(), all.y + 40.0 * k), size, all)?;
            if let Some(r) = part.or(me.kept.filter(|_| me.ruler)) {
                if me.ruler {
                    c.fill(r, 0.0, LINE.alpha(0.16))?;
                }
                c.stroke(r.inset(0.5, 0.5), 0.0, (1.5 * k).round(), LINE)?;
                let mut t = format!("{} × {}", r.w, r.h);
                if me.ruler && r.w > 1.0 && r.h > 1.0 {
                    t += &format!("  ⟋ {:.0}", r.w.hypot(r.h));
                }
                c.label(&t, (r.cx(), if r.bottom() + 24.0 * k < all.bottom() { r.bottom() + 20.0 * k } else { r.y - 20.0 * k }), size, all)?;
            }
            if me.ruler && part.is_none() {
                let e = reach(&me.shot, me.canvas.w as usize, me.canvas.h as usize, me.at);
                let (x, y) = (me.at.0 as f32, me.at.1 as f32);
                let t = (1.0 * k).round();
                c.fill(rect(e.x, y, e.w, t), 0.0, LINE)?;
                c.fill(rect(x, e.y, t, e.h), 0.0, LINE)?;
                for (a, b) in [(e.x, 0), (e.right() - t, 0)] {
                    c.fill(rect(a, y - 5.0 * k + b as f32, t, 10.0 * k), 0.0, LINE)?;
                }
                for a in [e.y, e.bottom() - t] {
                    c.fill(rect(x - 5.0 * k, a, 10.0 * k, t), 0.0, LINE)?;
                }
                c.label(&format!("{} × {}", e.w, e.h), (x + 70.0 * k, y + 28.0 * k), size, all)?;
            }
            Ok(())
        })
    }
}

/// How far the colour under a point goes in all four directions.
fn reach(px: &[u8], w: usize, h: usize, (x, y): (i32, i32)) -> Rect {
    let (x, y) = ((x.max(0) as usize).min(w - 1), (y.max(0) as usize).min(h - 1));
    let at = |x: usize, y: usize| &px[(y * w + x) * 4..(y * w + x) * 4 + 3];
    let me = at(x, y);
    let same = |x: usize, y: usize| at(x, y).iter().zip(me).all(|(a, b)| a.abs_diff(*b) <= 10);
    let l = (0..x).rev().take_while(|v| same(*v, y)).last().unwrap_or(x);
    let r = (x + 1..w).take_while(|v| same(*v, y)).last().unwrap_or(x);
    let t = (0..y).rev().take_while(|v| same(x, *v)).last().unwrap_or(y);
    let b = (y + 1..h).take_while(|v| same(x, *v)).last().unwrap_or(y);
    rect(l as f32, t as f32, (r - l + 1) as f32, (b - t + 1) as f32)
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let p = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        let with = |f: &mut dyn FnMut(&mut Stage) -> bool| {
            // Whether it is over.
            if STAGE.with_borrow_mut(|s| s.as_mut().is_some_and(f)) {
                let _ = DestroyWindow(h);
            } else {
                let _ = InvalidateRect(Some(h), None, false);
            }
        };
        match m {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                STAGE.with_borrow_mut(|s| {
                    if let Some(s) = s {
                        let _ = s.paint();
                        let _ = BitBlt(dc, 0, 0, s.canvas.w, s.canvas.h, Some(s.canvas.dc), 0, 0, SRCCOPY);
                    }
                });
                let _ = EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_MOUSEMOVE => with(&mut |s| {
                s.at = p;
                false
            }),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                SetCapture(h);
                with(&mut |s| {
                    (s.down, s.at, s.kept) = (Some(p), p, None);
                    false
                })
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                with(&mut |s| {
                    s.at = p;
                    let r = s.drawn();
                    s.down = None;
                    if s.ruler {
                        s.kept = r;
                        return false;
                    }
                    s.done = r.filter(|r| r.w >= 16.0 && r.h >= 16.0).map(|r| [r.x as i32 + s.x, r.y as i32 + s.y, r.w as i32, r.h as i32]);
                    s.done.is_some()
                })
            }
            WM_RBUTTONUP => {
                let _ = DestroyWindow(h);
            }
            WM_KEYDOWN if w.0 as u16 == VK_ESCAPE.0 => {
                let _ = DestroyWindow(h);
            }
            WM_KEYDOWN if w.0 as u16 == VK_RETURN.0 => with(&mut |s| {
                if s.ruler {
                    return false;
                }
                let r = s.screen();
                s.done = Some([r.x as i32 + s.x, r.y as i32 + s.y, r.w as i32, r.h as i32]);
                true
            }),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

/// A red line around what is being recorded, until `over`. It is not in the recording itself.
pub fn frame([x, y, w, h]: [i32; 4], over: Arc<AtomicBool>) {
    unsafe extern "system" fn quiet(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if m == WM_NCHITTEST {
                return LRESULT(HTTRANSPARENT as isize);
            }
            DefWindowProcW(h, m, w, l)
        }
    }
    thread("frame", move || unsafe {
        const T: i32 = 3;
        let Ok(me) = class(w!("ShellyFrame"), Some(quiet), IDC_ARROW) else { return };
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let Ok(win) = CreateWindowExW(ex, w!("ShellyFrame"), w!(""), WS_POPUP, x - T, y - T, w + 2 * T, h + 2 * T, None, None, Some(me), None) else { return };
        let _ = SetWindowDisplayAffinity(win, WDA_EXCLUDEFROMCAPTURE);
        let ring = CreateRectRgn(0, 0, w + 2 * T, h + 2 * T);
        let hole = CreateRectRgn(T, T, w + T, h + T);
        CombineRgn(Some(ring), Some(ring), Some(hole), RGN_DIFF);
        let _ = DeleteObject(hole.into());
        SetWindowRgn(win, Some(ring), false);
        let red = CreateSolidBrush(COLORREF(0x4444ef));
        SetClassLongPtrW(win, GCLP_HBRBACKGROUND, red.0 as isize);
        let _ = SetLayeredWindowAttributes(win, COLORREF(0), 230, LWA_ALPHA);
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(Some(win), None, true);
        while !over.load(SeqCst) {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        let _ = DestroyWindow(win);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_colour_reaches_as_far_as_it_is_the_same() {
        // Ten by six, with a wall at x = 7 and another at y = 1.
        let mut px = vec![200u8; 10 * 6 * 4];
        for y in 0..6 {
            px[(y * 10 + 7) * 4] = 0;
        }
        for x in 0..10 {
            px[(10 + x) * 4 + 1] = 0;
        }
        assert_eq!(reach(&px, 10, 6, (3, 4)), rect(0.0, 2.0, 7.0, 4.0));
        assert_eq!(reach(&px, 10, 6, (99, -5)), rect(8.0, 0.0, 2.0, 1.0));
    }
}
