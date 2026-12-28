//! Pictures that stay above all windows to be looked at while working. Each is a window on its own thread.
use crate::area::{class, run_messages};
use crate::canvas::{edges, Canvas};
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_platform::image::{load, Pixels};
use smooth_platform::util;
use std::cell::RefCell;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Pinned {
    /// The picture, and halves of halves of it for smaller sizes.
    all: Vec<Pixels>,
    k: f32,
    see: u8,
    round: f32,
    /// How much of it is there, and where that goes.
    there: f32,
    to: f32,
}
thread_local!(static ME: RefCell<Option<Pinned>> = const { RefCell::new(None) });

pub fn pin(path: String) {
    util::thread("pinned", move || {
        let _ = show(&path);
    });
}

fn show(path: &str) -> Result<()> {
    unsafe {
        let p = load(path, 6000)?;
        let (cx, cy) = util::cursor();
        let m = util::monitor_at(cx, cy);
        let Some(m) = util::monitors().into_iter().find(|x| x.id == m) else { return Ok(()) };
        // As it is, unless that would hide everything.
        let k = (m.w as f32 * 0.45 / p.w as f32).min(m.h as f32 * 0.6 / p.h as f32).min(1.0);
        let mut all = vec![p];
        while all.last().is_some_and(|p| p.w.min(p.h) > 128) {
            let l = &all[all.len() - 1];
            all.push(l.shrink(l.w / 2, l.h / 2));
        }
        let (w, h) = (all[0].w as f32 * k, all[0].h as f32 * k);
        ME.set(Some(Pinned { all, k, see: 255, round: 10.0 * m.scale, there: if util::system_look().animations { 0.0 } else { 1.0 }, to: 1.0 }));
        let me = class(w!("ShellyPinned"), Some(proc), IDC_SIZEALL)?;
        let x = m.x + m.w - w as i32 - (32.0 * m.scale) as i32;
        let y = m.y + ((m.h as f32 - h) / 2.0) as i32;
        let win = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            w!("ShellyPinned"),
            &HSTRING::from(tr("Pinned picture")),
            WS_POPUP,
            x,
            y,
            w as i32,
            h as i32,
            None,
            None,
            Some(me),
            None,
        )?;
        ME.with_borrow(|p| p.as_ref().map_or(Ok(()), |p| p.paint(win, None)))?;
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        SetTimer(Some(win), 1, 15, None);
        run_messages();
        Ok(())
    }
}

/// It goes out before it closes.
fn leave(h: HWND) {
    ME.with_borrow_mut(|p| p.as_mut().map(|p| p.to = 0.0));
    unsafe { SetTimer(Some(h), 1, if util::system_look().animations { 15 } else { 1 }, None) };
}
/// One step of coming or going.
fn step(h: HWND) {
    let gone = ME.with_borrow_mut(|p| {
        let p = p.as_mut()?;
        p.there = if p.to > p.there { (p.there + 0.11).min(1.0) } else { (p.there - 0.16).max(0.0) };
        unsafe {
            let _ = UpdateLayeredWindow(h, None, None, None, None, None, COLORREF(0), Some(&p.blend()), ULW_ALPHA);
            if p.there == p.to {
                let _ = KillTimer(Some(h), 1);
            }
        }
        Some(p.to == 0.0 && p.there == 0.0)
    });
    if gone == Some(true) {
        let _ = unsafe { DestroyWindow(h) };
    }
}

impl Pinned {
    fn blend(&self) -> BLENDFUNCTION {
        BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (self.see as f32 * self.there) as u8, AlphaFormat: AC_SRC_ALPHA as u8 }
    }
    fn size(&self, k: f32) -> (i32, i32) {
        ((self.all[0].w as f32 * k).round().max(1.0) as i32, (self.all[0].h as f32 * k).round().max(1.0) as i32)
    }
    fn paint(&self, win: HWND, at: Option<(i32, i32)>) -> Result<()> {
        unsafe {
            let (w, h) = self.size(self.k);
            let c = Canvas::new(w, h)?;
            let p = self.all.iter().rev().find(|p| p.w as i32 >= w).unwrap_or(&self.all[0]);
            c.draw(|c| {
                c.on.Clear(None);
                let b = c.bitmap(p)?;
                let r = rect(0.0, 0.0, w as f32, h as f32);
                let brush = c.on.CreateBitmapBrush(&b, None, None)?;
                brush.SetTransform(&windows_numerics::Matrix3x2 { M11: r.w / p.w as f32, M12: 0.0, M21: 0.0, M22: r.h / p.h as f32, M31: 0.0, M32: 0.0 });
                let q = self.round.min(r.w.min(r.h) / 4.0);
                c.on.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: edges(r), radiusX: q, radiusY: q }, &brush);
                c.stroke(r.inset(0.5, 0.5), q, 1.0, Color::WHITE.alpha(0.28))
            })?;
            let blend = self.blend();
            let at = at.map(|(x, y)| POINT { x, y });
            UpdateLayeredWindow(win, None, at.as_ref().map(|p| p as *const _), Some(&SIZE { cx: w, cy: h }), Some(c.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)
        }
    }
}
fn change(h: HWND, f: impl FnOnce(&mut Pinned) -> Option<(i32, i32)>) {
    ME.with_borrow_mut(|p| {
        if let Some(p) = p {
            let at = f(p);
            let _ = p.paint(h, at);
        }
    });
}
/// Another size, while the point under the pointer stays where it is.
fn resize(h: HWND, to: impl Fn(f32) -> f32, (x, y): (i32, i32)) {
    change(h, |p| {
        let mut r = RECT::default();
        unsafe { GetWindowRect(h, &mut r).ok()? };
        let most = (6000.0 / p.all[0].w.max(p.all[0].h) as f32).max(1.0);
        let k = to(p.k).clamp(48.0 / p.all[0].w.max(p.all[0].h) as f32, most);
        let by = k / p.k;
        p.k = k;
        Some((x - ((x - r.left) as f32 * by) as i32, y - ((y - r.top) as f32 * by) as i32))
    })
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let p = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        match m {
            // Taken anywhere, it moves.
            WM_NCHITTEST => return LRESULT(HTCAPTION as isize),
            WM_TIMER => step(h),
            WM_NCLBUTTONDBLCLK => leave(h),
            WM_MOUSEWHEEL => {
                let steps = (w.0 >> 16 & 0xffff) as i16 as f32 / 120.0;
                if w.0 & 0x8 != 0 {
                    change(h, |p| {
                        p.see = (p.see as f32 + steps * 20.0).clamp(40.0, 255.0) as u8;
                        None
                    });
                } else {
                    resize(h, |k| k * 1.1f32.powf(steps), p);
                }
            }
            WM_KEYDOWN if w.0 as u16 == VK_ESCAPE.0 => leave(h),
            WM_NCRBUTTONUP => {
                let Ok(menu) = CreatePopupMenu() else { return LRESULT(0) };
                for (n, t) in [(1, "100 %".to_string()), (2, "75 %".into()), (3, "50 %".into()), (4, "25 %".into()), (0, String::new()), (5, tr("Original size").into()), (6, tr("Close").into())] {
                    let _ = AppendMenuW(menu, if n == 0 { MF_SEPARATOR } else { MF_STRING }, n, &HSTRING::from(if n > 0 && n < 5 { format!("{} {t}", tr("Opacity")) } else { t }));
                }
                let _ = SetForegroundWindow(h);
                let n = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, p.0, p.1, None, h, None).0;
                let _ = DestroyMenu(menu);
                match n {
                    1..=4 => change(h, |p| {
                        p.see = [255, 191, 128, 64][n as usize - 1];
                        None
                    }),
                    5 => resize(h, |_| 1.0, p),
                    6 => leave(h),
                    _ => {}
                }
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}
