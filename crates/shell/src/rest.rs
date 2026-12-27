//! What the screen shows while nobody is at the computer: the time, the music, the weather and how far
//! the work is. Any key or movement ends it.
use crate::area::class;
use crate::canvas::{edges, Canvas, Ink};
use smooth_core::color::Color;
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
    /// How far something is that takes long, from 0 to 1, and what it is.
    pub progress: Option<(f32, String)>,
}
/// What there is to show at the moment.
pub fn face(st: &crate::state::State) -> Face {
    let t = st.track.as_ref().filter(|t| t.playing);
    let far = st.progress.iter().filter(|p| !p.1 .1).max_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
    Face {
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
                seen = if to > seen { (seen + 0.03).min(1.0) } else { (seen - 0.14).max(0.0) };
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

/// Darkness with a little light from below, in the colour of the music. So dark a slope shows its steps
/// unless some noise breaks them up.
fn light(c: &mut Canvas, tint: Color, on: Rect, aside: f32) {
    let w = c.w as usize;
    let dark = [6.9f32, 5.1, 5.1];
    let lit = [tint.b, tint.g, tint.r].map(|v| v * 255.0);
    let mut seed = 0x9e37_79b9u32;
    for (n, p) in c.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((n % w) as f32, (n / w) as f32);
        let mut a = 0.0;
        if on.contains(x, y) {
            let (dx, dy) = ((x - on.cx()) / (on.w * 0.66) - aside, (y - on.bottom()) / (on.h * 0.8));
            let far = (dx * dx + dy * dy).sqrt().min(1.0);
            a = (0.5 + 0.5 * (far * std::f32::consts::PI).cos()).powf(1.35) * 0.27;
        }
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = ((seed & 0xffff) as f32 - (seed >> 16) as f32) / 65536.0;
        for i in 0..3 {
            p[i] = (dark[i] + (lit[i] - dark[i]) * a + noise + 0.5).clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
}

/// `minute` moves everything a little, so that nothing burns in.
pub fn paint(c: &mut Canvas, f: &Face, on: Rect, minute: i64) -> Result<()> {
    light(c, f.tint, on, (minute % 7 - 3) as f32 * 0.02);
    c.draw(|c| unsafe {
        let k = on.h / 1080.0;
        let (dx, dy) = ((minute % 7 - 3) as f32 * 9.0 * k, (minute % 5 - 2) as f32 * 9.0 * k);
        let a = on.offset(dx, dy);
        let ink = |size: f32, weight: u16, alpha: f32| Ink { size: size * k, weight, color: Color::WHITE.alpha(alpha), center: true };
        let mid = a.y + a.h * 0.36;
        c.words(&f.time, rect(a.x, mid - 160.0 * k, a.w, 260.0 * k), ink(200.0, 300, 0.95))?;
        c.words(&f.date, rect(a.x, mid + 96.0 * k, a.w, 44.0 * k), ink(29.0, 400, 0.72))?;
        c.words(&f.weather, rect(a.x, mid + 142.0 * k, a.w, 36.0 * k), ink(21.0, 400, 0.5))?;
        let mut low = a.y + a.h * 0.78;
        if let Some((v, what)) = &f.progress {
            let r = rect(a.cx() - 230.0 * k, low - 84.0 * k, 460.0 * k, 6.0 * k);
            c.fill(r, 3.0 * k, Color::WHITE.alpha(0.13))?;
            c.fill(rect(r.x, r.y, (r.w * v.clamp(0.0, 1.0)).max(r.h), r.h), 3.0 * k, f.tint)?;
            c.words(&if what.is_empty() { format!("{:.0} %", v * 100.0) } else { format!("{what} · {:.0} %", v * 100.0) }, rect(a.x, r.y - 38.0 * k, a.w, 30.0 * k), ink(18.0, 400, 0.6))?;
            low += 20.0 * k;
        }
        if !f.title.is_empty() {
            let size = 92.0 * k;
            let left = Ink { center: false, ..ink(24.0, 600, 0.94) };
            let less = Ink { center: false, ..ink(18.0, 400, 0.58) };
            let w = c.width(&f.title, left)?.max(c.width(&f.artist, less)?).min(620.0 * k);
            let mut x = a.cx() - (w + size + 24.0 * k) / 2.0;
            if let Some(p) = &f.cover {
                let b = c.bitmap(p)?;
                let r = rect(x, low, size, size);
                let brush = c.on.CreateBitmapBrush(&b, None, None)?;
                brush.SetTransform(&windows_numerics::Matrix3x2 { M11: r.w / p.w as f32, M12: 0.0, M21: 0.0, M22: r.h / p.h as f32, M31: r.x, M32: r.y });
                c.on.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: edges(r), radiusX: 16.0 * k, radiusY: 16.0 * k }, &brush);
                x += size + 24.0 * k;
            }
            c.words(&f.title, rect(x, low + 14.0 * k, w + 4.0, 34.0 * k), left)?;
            c.words(&f.artist, rect(x, low + 50.0 * k, w + 4.0, 28.0 * k), less)?;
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
