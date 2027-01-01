//! What the screen shows while nobody is at the computer: the time, the music, the weather and how far
//! the work is. Any key or movement ends it.
use crate::area::class;
use crate::canvas::{edges, Canvas, Ink};
use crate::vista::{self, Scene, View};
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
    pub view: Option<View>,
    /// Nothing bright may stay where it is for long.
    pub spare: bool,
}
/// What there is to show at the moment.
pub fn face(st: &crate::state::State, night: bool) -> Face {
    let tools = &st.cfg.tools;
    let view = tools.land.then(|| {
        let utc = util::now();
        let (lat, lon) = st.cfg.weather.town.as_ref().map_or((50.0, (st.now - utc) as f64 / 240.0), |t| (t.lat, t.lon));
        View {
            vista: vista::chosen(tools.vista),
            part: vista::part(smooth_core::date::sun(utc, lat, lon), st.now.rem_euclid(smooth_core::date::DAY) / 3600),
            sky: st.weather.as_ref().map_or(smooth_core::feeds::Sky::Clear, |w| w.sky),
            red: night,
            moves: tools.alive && st.look.animations,
        }
    });
    let t = st.track.as_ref().filter(|t| t.playing);
    let far = st.progress.iter().filter(|p| !p.1 .1).max_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
    Face {
        view,
        spare: tools.spare,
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
            vista::shuffle();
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
        let mut above = born;
        let first = (vista::chance() % 20_000) as f32;
        let mut land: Option<(View, Canvas, Scene)> = None;
        let mut worn = Wear::after(0, false);
        let mut drawn: Option<Instant> = None;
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
            // Whatever else wants to be on top comes and goes; the clock stays above it.
            if open() && above.elapsed() > Duration::from_millis(400) {
                above = Instant::now();
                let _ = SetWindowPos(win, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            let new = FACE.lock().unwrap().clone();
            let wear = Wear::after(born.elapsed().as_secs() / 60, new.as_ref().is_some_and(|f| f.spare));
            let strip = strip(on);
            if new != face || wear != worn {
                (face, worn) = (new, wear);
                if let Some(f) = &face {
                    let view = f.view.filter(|_| wear.land > 0.0);
                    if land.as_ref().map(|l| l.0) != view {
                        // Whatever it was painted on goes with it.
                        land = None;
                        if let Some(v) = view {
                            let c = Canvas::new(strip.w as i32, strip.h as i32)?;
                            let s = Scene::new(&c.on, v, strip.w, strip.h, on.h)?;
                            land = Some((v, c, s));
                        }
                    }
                    paint(&mut canvas, f, on, util::local_now() / 60, wear)?;
                    if let Some((_, c, s)) = &land {
                        c.draw(|_| s.paint(first + born.elapsed().as_secs_f32(), wear.land))?;
                        let _ = BitBlt(canvas.dc, strip.x as i32, strip.y as i32, c.w, c.h, Some(c.dc), 0, 0, SRCCOPY);
                    }
                    drawn = Some(Instant::now());
                    let dc = GetDC(Some(win));
                    let _ = BitBlt(dc, 0, 0, w, h, Some(canvas.dc), 0, 0, SRCCOPY);
                    ReleaseDC(Some(win), dc);
                }
            }
            // Whoever has switched off animations in Windows gets a picture that stands still.
            let pace = land.as_ref().map_or(0, |l| if still { 0 } else { l.2.pace() });
            let step = Duration::from_millis(1000 / pace.max(1));
            if let Some((_, c, s)) = land.as_ref().filter(|_| pace > 0 && drawn.is_none_or(|d| d.elapsed() >= step)) {
                drawn = Some(Instant::now());
                c.draw(|_| s.paint(first + born.elapsed().as_secs_f32(), worn.land))?;
                let dc = GetDC(Some(win));
                let _ = BitBlt(dc, strip.x as i32, strip.y as i32, c.w, c.h, Some(c.dc), 0, 0, SRCCOPY);
                ReleaseDC(Some(win), dc);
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
            let wait = Duration::from_millis(if seen == to { 90 } else { 15 });
            let next = drawn.filter(|_| pace > 0).map_or(wait, |d| step.saturating_sub(d.elapsed()));
            std::thread::sleep(wait.min(next).max(Duration::from_millis(1)));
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

/// The longer nobody is there, the less light there is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wear {
    pub words: f32,
    pub land: f32,
    /// Only a small clock is left, which gets around on the whole screen.
    pub alone: bool,
}
impl Wear {
    pub fn after(minutes: u64, spare: bool) -> Wear {
        let (words, land, alone) = match minutes {
            _ if !spare => (1.0, 1.0, false),
            0..5 => (1.0, 1.0, false),
            5..20 => (0.72, 1.0, false),
            20..60 => (0.5, 0.8, false),
            _ => (0.32, 0.0, true),
        };
        Wear { words, land, alone }
    }
}
/// Where the landscape is.
pub fn strip(on: Rect) -> Rect {
    let y = (on.h * vista::TOP).round();
    rect(on.x, on.y + y, on.w, on.h - y)
}
/// How far everything is from its place in this minute, as parts of what it may move by.
fn wander(minute: i64) -> (f32, f32) {
    let t = minute.rem_euclid(100_000) as f32;
    ((t * 0.11).sin(), (t * 0.071 + 1.0).sin())
}

/// `minute` moves everything a little, so that nothing burns in.
pub fn paint(c: &mut Canvas, f: &Face, on: Rect, minute: i64, wear: Wear) -> Result<()> {
    if f.view.is_some() || wear.alone {
        c.bytes().as_chunks_mut::<4>().0.iter_mut().for_each(|p| *p = [0, 0, 0, 255]);
    } else {
        light(c, if f.night { NIGHT } else { DAY }, on, (minute % 7 - 3) as f32 * 0.01);
    }
    let whole = on;
    let on = if f.view.is_some() && !wear.alone { rect(on.x, on.y, on.w, strip(on).y - on.y) } else { on };
    c.draw(|c| unsafe {
        let k = on.h.min(on.w * 0.75) / 1080.0;
        // Red does not wake the eyes in the dark.
        let main = rgb(if f.night { 0xd8402c } else { 0xf4f4f8 });
        let main = main.alpha(wear.words);
        let (sx, sy) = wander(minute);
        if wear.alone {
            let i = Ink { size: 150.0 * k, weight: 600, color: main, center: true };
            let w = c.width(&f.time, i)? + 20.0 * k;
            let (cx, cy) = (whole.cx() + sx * (whole.w * 0.46 - w / 2.0), whole.cy() + sy * (whole.h * 0.45 - 100.0 * k));
            return c.words(&f.time, rect(cx - w / 2.0, cy - 110.0 * k, w, 220.0 * k), i);
        }
        if let Some(v) = &f.view {
            vista::stars(&c.on.cast()?, v, on, whole.h, minute, wear.land)?;
        }
        let (dx, dy) = if f.spare { (sx * on.w * 0.045, sy * on.h * 0.04) } else { ((minute % 7 - 3) as f32 * 9.0 * k, (minute % 5 - 2) as f32 * 9.0 * k) };
        let a = on.offset(dx, dy);
        // The words stay readable where the clock has less room.
        let more = if f.view.is_some() { 1.3 } else { 1.0 };
        let ink = |size: f32, weight: u16, alpha: f32| Ink { size: size * k, weight, color: main.alpha(alpha * wear.words), center: true };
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
            c.words(&under, rect(a.x, a.y + a.h * line - 30.0 * k, a.w, 60.0 * k), ink(32.0 * more, 400, 0.62))?;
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
                brush.SetOpacity(if f.night { 0.4 } else { 0.92 } * wear.words);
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
            c.fill(r, 3.0 * k, main.alpha(0.16 * wear.words))?;
            c.fill(rect(r.x, r.y, (r.w * v.clamp(0.0, 1.0)).max(r.h), r.h), 3.0 * k, if f.night { main } else { f.tint.alpha(wear.words) })?;
            c.words(&if what.is_empty() { format!("{:.0} %", v * 100.0) } else { format!("{what} · {:.0} %", v * 100.0) }, rect(a.x, r.y - 44.0 * k, a.w, 36.0 * k), ink(20.0 * more, 400, 0.6))?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_clock_gets_darker_and_stays_on_the_screen() {
        use super::*;
        let v: Vec<_> = [0, 5, 20, 60, 600].map(|m| Wear::after(m, true)).into();
        assert!(v.windows(2).all(|w| w[1].words <= w[0].words && w[1].land <= w[0].land) && v[4].alone);
        assert_eq!(Wear::after(600, false), Wear::after(0, true));
        let all: Vec<_> = (0..500).map(wander).collect();
        assert!(all.iter().all(|p| p.0.abs() <= 1.0 && p.1.abs() <= 1.0));
        // It gets everywhere, a little every minute.
        assert!(all.iter().any(|p| p.0 > 0.95) && all.iter().any(|p| p.0 < -0.95) && all.windows(2).all(|p| (p[0].0 - p[1].0).abs() < 0.12 && p[0] != p[1]));
    }
    #[test]
    fn staying_awake_does_not_keep_the_clock_away() {
        use super::watched;
        assert!(!watched(true, true) && !watched(false, true) && !watched(false, false) && watched(true, false));
    }
}
