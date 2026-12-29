//! What the screen shows while nobody is at the computer: the time, the music, the weather and how far
//! the work is. Any key or movement ends it.
use crate::area::class;
use crate::canvas::{edges, Canvas, Ink};
use smooth_core::color::{rgb, Color};
use smooth_core::{rect, Rect};
use smooth_platform::image::Pixels;
use smooth_platform::util;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, PartialEq)]
pub struct Face {
    pub time: String,
    pub date: String,
    pub weather: String,
    pub cover: Option<Arc<Pixels>>,
    pub title: String,
    pub artist: String,
    pub tint: Color,
    /// Everything is red then.
    pub night: bool,
    /// How far something is that takes long, from 0 to 1, and what it is.
    pub progress: Option<(f32, String)>,
}
/// What there is to show at the moment.
pub fn face(st: &crate::state::State, night: bool) -> Face {
    let t = st.track.as_ref().filter(|t| t.playing);
    let far = st.progress.iter().filter(|p| !p.1 .1).max_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
    Face {
        night,
        time: st.clock(smooth_core::date::minutes(st.now)),
        date: smooth_core::i18n::capital(&smooth_core::i18n::long_date(st.today())),
        weather: st.weather.as_ref().map_or(String::new(), |w| crate::views::widgets::outside(st, w)),
        cover: st.cover.as_ref().filter(|_| t.is_some()).map(|c| c.0.clone()),
        title: t.map_or(String::new(), |t| t.title.clone()),
        artist: t.map_or(String::new(), |t| t.artist.clone()),
        tint: if t.is_some() { crate::views::bar::music_color(st) } else { st.pal.accent },
        progress: far.map(|(h, p)| (p.0, st.owner.get(h).map_or(String::new(), |a| st.app_name(a)))),
    }
}
static OPEN: AtomicBool = AtomicBool::new(false);
static FACE: Mutex<Option<Face>> = Mutex::new(None);

/// Whether somebody is watching something without touching the computer. Our own wish to stay awake asks
/// for the screen as well and says nothing about that.
pub fn watched(wanted: bool, awake: bool) -> bool {
    wanted && !awake
}
pub fn open() -> bool {
    OPEN.load(SeqCst)
}
pub fn close() {
    OPEN.store(false, SeqCst);
}
/// Something on it has changed.
pub fn tell(f: Face) {
    *FACE.lock().unwrap() = Some(f);
}
pub fn start(f: Face) {
    tell(f);
    if !OPEN.swap(true, SeqCst) {
        util::thread("rest", || {
            let _ = show();
            close();
        });
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_SETCURSOR => {
                SetCursor(None);
                LRESULT(1)
            }
            // What wakes the screen does nothing else.
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                close();
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

fn show() -> Result<()> {
    unsafe {
        let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m));
        let (cx, cy) = util::cursor();
        let m = util::monitor_at(cx, cy);
        let Some(m) = util::monitors().into_iter().find(|s| s.id == m) else { return Ok(()) };
        let on = rect((m.x - x) as f32, (m.y - y) as f32, m.w as f32, m.h as f32);
        let mut canvas = Canvas::new(w, h)?;
        let me = class(w!("ShellyRest"), Some(proc), IDC_ARROW)?;
        let before = smooth_platform::wins::foreground();
        let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED, w!("ShellyRest"), w!(""), WS_POPUP, x, y, w, h, None, None, Some(me), None)?;
        SetLayeredWindowAttributes(win, COLORREF(0), 0, LWA_ALPHA)?;
        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
        smooth_platform::wins::activate(util::id(win));
        let born = Instant::now();
        let mut seen = 0.0f32;
        let still = !util::system_look().animations;
        let mut face: Option<Face> = None;
        let mut touched = None;
        loop {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            // The click that opened it may still be on its way.
            if born.elapsed() > Duration::from_millis(900) {
                let last = util::last_input();
                if touched.is_some_and(|t| t != last) {
                    close();
                }
                touched = Some(last);
            }
            let new = FACE.lock().unwrap().clone();
            if new != face {
                face = new;
                if let Some(f) = &face {
                    paint(&mut canvas, f, on, util::local_now() / 60)?;
                    let dc = GetDC(Some(win));
                    let _ = BitBlt(dc, 0, 0, w, h, Some(canvas.dc), 0, 0, SRCCOPY);
                    ReleaseDC(Some(win), dc);
                }
            }
            let to = if open() { 1.0 } else { 0.0 };
            if seen != to {
                // It comes slowly and goes at once.
                seen = if still {
                    to
                } else if to > seen {
                    (seen + 0.03).min(1.0)
                } else {
                    (seen - 0.14).max(0.0)
                };
                SetLayeredWindowAttributes(win, COLORREF(0), (seen * 255.0) as u8, LWA_ALPHA)?;
            }
            if !open() && seen == 0.0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(if seen == to { 90 } else { 15 }));
        }
        let ours = smooth_platform::wins::foreground() == util::id(win);
        let _ = DestroyWindow(win);
        if ours && smooth_platform::wins::exists(before) {
            smooth_platform::wins::activate(before);
        }
        Ok(())
    }
}

/// Light in the corners: where from and how far it goes, as parts of the screen, its colour and strength.
type Glow = ([f32; 4], u32, f32);
const DAY: &[Glow] = &[([0.1, 1.05, 0.62, 1.05], 0x3b2a8c, 0.42), ([0.9, -0.05, 0.6, 1.0], 0x0f4a78, 0.42), ([0.6, 1.2, 0.5, 0.7], 0x6a1f6e, 0.3)];
const NIGHT: &[Glow] = &[([0.12, 1.05, 0.6, 1.0], 0x5a1410, 0.42), ([0.85, -0.05, 0.6, 0.9], 0x3a0a14, 0.45)];

/// Black, with a little light from the corners. So dark a slope shows its steps unless some noise
/// breaks them up.
fn light(c: &mut Canvas, glows: &[Glow], on: Rect, aside: f32) {
    let w = c.w as usize;
    let glows: Vec<_> = glows.iter().map(|g| (g.0, [0, 8, 16].map(|s| (g.1 >> s & 0xff) as f32 * g.2))).collect();
    let mut seed = 0x9e37_79b9u32;
    for (n, p) in c.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((n % w) as f32, (n / w) as f32);
        let mut v = [0.0f32; 3];
        if on.contains(x, y) {
            let (x, y) = ((x - on.x) / on.w + aside, (y - on.y) / on.h);
            for ([gx, gy, rx, ry], col) in &glows {
                let far = ((x - gx) / rx).powi(2) + ((y - gy) / ry).powi(2);
                if far < 1.0 {
                    let a = (0.5 + 0.5 * (far.sqrt() * std::f32::consts::PI).cos()).powf(1.5);
                    (0..3).for_each(|i| v[i] += col[i] * a);
                }
            }
        }
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = ((seed & 0xffff) as f32 - (seed >> 16) as f32) / 65536.0;
        for i in 0..3 {
            // Where no light falls the screen stays off.
            p[i] = if v[i] > 0.0 { (v[i] + noise + 0.5).clamp(0.0, 255.0) as u8 } else { 0 };
        }
        p[3] = 255;
    }
}

/// `minute` moves everything a little, so that nothing burns in.
pub fn paint(c: &mut Canvas, f: &Face, on: Rect, minute: i64) -> Result<()> {
    light(c, if f.night { NIGHT } else { DAY }, on, (minute % 7 - 3) as f32 * 0.01);
    c.draw(|c| unsafe {
        let k = on.h.min(on.w * 0.75) / 1080.0;
        let (dx, dy) = ((minute % 7 - 3) as f32 * 9.0 * k, (minute % 5 - 2) as f32 * 9.0 * k);
        let a = on.offset(dx, dy);
        // Red does not wake the eyes in the dark.
        let main = rgb(if f.night { 0xd8402c } else { 0xf4f4f8 });
        let ink = |size: f32, weight: u16, alpha: f32| Ink { size: size * k, weight, color: main.alpha(alpha), center: true };
        let main_line = |c: &Canvas, size: f32| c.width(&f.time, ink(size, 600, 1.0));
        let under = [&f.date, &f.weather].into_iter().filter(|s| !s.is_empty()).map(|s| s.as_str()).collect::<Vec<_>>().join("  ·  ");
        if f.title.is_empty() {
            // With something below it the clock makes room.
            let (size, mid, line) = if f.progress.is_some() { (500.0, 0.36, 0.655) } else { (620.0, 0.46, 0.88) };
            let mut big = ink(size, 600, 1.0);
            big.size *= (on.w * 0.84 / main_line(c, size)?.max(1.0)).min(1.0);
            // Digits sit a little below the middle of their line.
            let (cy, high) = (a.y + a.h * mid - big.size * 0.064, big.size * 1.4);
            c.words(&f.time, rect(a.x, cy - high / 2.0, a.w, high), big)?;
            c.words(&under, rect(a.x, a.y + a.h * line - 24.0 * k, a.w, 48.0 * k), ink(32.0, 400, 0.62))?;
        } else {
            // The cover stands beside the clock, and what is playing below the date.
            let left = |size: f32, weight: u16, alpha: f32| Ink { center: false, ..ink(size, weight, alpha) };
            let (side, gap) = (if f.cover.is_some() { 254.0 } else { 0.0 }, if f.cover.is_some() { 62.0 } else { 0.0 });
            let clock = main_line(c, 360.0)? / k;
            // All of it gets smaller where it would not fit.
            let j = k * (on.w * 0.86 / ((side + gap + clock) * k)).min(1.0);
            let ink = |size: f32, weight: u16, alpha: f32| Ink { size: size * j, ..left(size, weight, alpha) };
            let x = a.cx() - (side + gap + clock) * j / 2.0;
            let cy = a.y + a.h * if f.progress.is_some() { 0.43 } else { 0.48 };
            let top = cy - 200.0 * j;
            if let Some(p) = &f.cover {
                let b = c.bitmap(p)?;
                let r = rect(x, top, side * j, side * j);
                let brush = c.on.CreateBitmapBrush(&b, None, None)?;
                brush.SetOpacity(if f.night { 0.4 } else { 0.92 });
                brush.SetTransform(&windows_numerics::Matrix3x2 { M11: r.w / p.w as f32, M12: 0.0, M21: 0.0, M22: r.h / p.h as f32, M31: r.x, M32: r.y });
                c.on.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: edges(r), radiusX: 26.0 * j, radiusY: 26.0 * j }, &brush);
            }
            let x = x + (side + gap) * j;
            let w = clock * j;
            // The digits are as high as the cover.
            c.words(&f.time, rect(x - 14.0 * j, top - 173.0 * j, w + 60.0 * j, 560.0 * j), ink(360.0, 600, 1.0))?;
            c.words(&under, rect(x, top + 281.0 * j, w, 40.0 * j), ink(26.0, 400, 0.55))?;
            c.words(&f.title, rect(x, top + 322.0 * j, w, 46.0 * j), ink(32.0, 600, 0.94))?;
            c.words(&f.artist, rect(x, top + 362.0 * j, w, 36.0 * j), ink(24.0, 400, 0.58))?;
        }
        if let Some((v, what)) = &f.progress {
            let r = rect(a.cx() - 230.0 * k, a.y + a.h * 0.82, 460.0 * k, 6.0 * k);
            c.fill(r, 3.0 * k, main.alpha(0.16))?;
            c.fill(rect(r.x, r.y, (r.w * v.clamp(0.0, 1.0)).max(r.h), r.h), 3.0 * k, if f.night { main } else { f.tint })?;
            c.words(&if what.is_empty() { format!("{:.0} %", v * 100.0) } else { format!("{what} · {:.0} %", v * 100.0) }, rect(a.x, r.y - 40.0 * k, a.w, 30.0 * k), ink(20.0, 400, 0.6))?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn staying_awake_does_not_keep_the_clock_away() {
        use super::watched;
        assert!(!watched(true, true) && !watched(false, true) && !watched(false, false) && watched(true, false));
    }
}
