//! What is said about ending a program that got stuck. A plain window on a thread of its own: it has to come even if a
//! game has the screen and the rest of the shell has stepped aside.
use crate::area::{class, run_messages};
use crate::canvas::{Canvas, Ink};
use crate::zones::show;
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_platform::stuck::{Event, WAIT};
use smooth_platform::util;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The one that is open.
static OPEN: AtomicIsize = AtomicIsize::new(0);

/// What it says: two lines, and whether it is a warning.
pub fn words(e: &Event) -> (String, String, bool) {
    let named = |s: &str, name: &str| s.replace("{}", name);
    match e {
        Event::Ask(n, true) => (named(tr("End {}?"), n), tr("It does not answer. Press Ctrl+Alt+Esc again to end it; what is not saved is lost").into(), true),
        Event::Ask(n, false) => (named(tr("End {}?"), n), tr("It still answers. Press Ctrl+Alt+Esc again to end it; what is not saved is lost").into(), true),
        Event::Ended(n) => (named(tr("{} has been ended"), n), String::new(), false),
        Event::Refused(n) => (named(tr("Windows does not let {} be ended"), n), tr("It may be running as administrator").into(), false),
        Event::Nothing => (tr("Nothing is stuck").into(), String::new(), false),
    }
}

pub fn say(e: Event) {
    util::thread("stuck-say", move || {
        let _ = open(&e);
    });
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_TIMER | WM_CLOSE => {
                let _ = DestroyWindow(h);
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = OPEN.compare_exchange(util::id(h), 0, Relaxed, Relaxed);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

/// The picture of it, `k` times as large as at 100 %.
pub fn paint(e: &Event, k: f32, most: f32) -> Result<Canvas> {
    let (title, body, warn) = words(e);
    let ink = |size: f32, weight, color| Ink { size: size * k, weight, color, center: false };
    let (big, small) = (ink(17.0, 600, Color::WHITE), ink(13.0, 400, Color::WHITE.alpha(0.72)));
    let one = Canvas::new(1, 1)?;
    let left = if warn { 58.0 } else { 24.0 } * k;
    let w = (one.width(&title, big)?.max(if body.is_empty() { 0.0 } else { one.width(&body, small)? }) + left + 26.0 * k).min(most);
    let h = if body.is_empty() { 56.0 } else { 78.0 } * k;
    let c = Canvas::new(w.ceil() as i32, h.ceil() as i32)?;
    c.draw(|c| {
        let all = rect(0.0, 0.0, w, h);
        c.fill(all, 20.0 * k, rgb(0x16161a).alpha(0.97))?;
        if warn {
            let dot = rect(22.0 * k, h / 2.0 - 11.0 * k, 22.0 * k, 22.0 * k);
            c.fill(dot, 11.0 * k, rgb(0xff5a4f))?;
            c.words("!", dot, Ink { center: true, ..ink(14.0, 700, Color::WHITE) })?;
        }
        let room = w - left - 20.0 * k;
        if body.is_empty() {
            return c.words(&title, rect(left, 0.0, room, h), big);
        }
        c.words(&title, rect(left, 14.0 * k, room, 26.0 * k), big)?;
        c.words(&body, rect(left, 41.0 * k, room, 22.0 * k), small)
    })?;
    Ok(c)
}

fn open(e: &Event) -> Result<()> {
    unsafe {
        let (cx, cy) = util::cursor();
        let at = util::monitor_at(cx, cy);
        let Some(m) = util::monitors().into_iter().find(|x| x.id == at) else { return Ok(()) };
        let c = paint(e, m.scale, m.w as f32 * 0.9)?;
        let me = class(w!("ShellyStuck"), Some(proc), IDC_ARROW)?;
        let win = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            w!("ShellyStuck"),
            &HSTRING::from(words(e).0),
            WS_POPUP,
            m.x,
            m.y,
            c.w,
            c.h,
            None,
            None,
            Some(me),
            None,
        )?;
        let old = OPEN.swap(util::id(win), Relaxed);
        if old != 0 {
            let _ = PostMessageW(Some(util::hwnd(old)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        show(win, &c, (m.x as f32 + (m.w - c.w) as f32 / 2.0, m.y as f32 + m.h as f32 * 0.16), 255)?;
        let long = if matches!(e, Event::Ask(..)) { WAIT.as_millis() as u32 } else { 2500 };
        SetTimer(Some(win), 1, long, None);
        run_messages();
        Ok(())
    }
}
