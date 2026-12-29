//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_motion::Animated;
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// Fading away, and when they are gone.
    leaving: Vec<(Pic, Instant)>,
    /// The point of the glass they lie on, where it will come to rest.
    base: (f32, f32),
}

struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    k: f32,
    id: isize,
    /// Only with rounded corners.
    base: (f32, f32),
    page: Option<IDCompositionVisual2>,
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], leaving: vec![], base: (0.0, 0.0) }
    }
    fn tree(&mut self) -> Option<&Tree> {
        if self.tree.is_none() {
            self.tree = unsafe {
                (|| -> Result<Tree> {
                    let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                    let _target = dev.CreateTargetForHwnd(self.win, true)?;
                    let host = dev.CreateVisual()?;
                    _target.SetRoot(&host)?;
                    Ok(Tree { dev, host, _target })
                })()
                .ok()
            };
        }
        self.tree.as_ref()
    }
    /// Move along with a piece of glass, whose point goes this way; `None` for what does not move.
    pub fn ride(&mut self, on: Option<[Animated; 2]>) {
        let now = Instant::now();
        let to = on.map_or((0.0, 0.0), |a| (a[0].target(), a[1].target()));
        if on.is_none() && to != self.base {
            self.sweep(None);
        }
        self.base = to;
        let Some(t) = self.tree() else { return };
        unsafe {
            let _ = (|| -> Result<()> {
                match on {
                    Some([x, y]) => {
                        match way(t, &x, now)? {
                            Some(a) => t.host.SetOffsetX(&a)?,
                            None => t.host.SetOffsetX2(to.0)?,
                        }
                        match way(t, &y, now)? {
                            Some(a) => t.host.SetOffsetY(&a)?,
                            None => t.host.SetOffsetY2(to.1)?,
                        }
                    }
                    None => {
                        t.host.SetOffsetX2(0.0)?;
                        t.host.SetOffsetY2(0.0)?;
                    }
                }
                Ok(())
            })();
        }
        // Those that stay have to be told where they are on it, all at once.
        if self.shown.iter().all(|p| p.base == self.base) {
            self.commit();
        }
    }
    pub fn empty(&self) -> bool {
        self.shown.is_empty()
    }
    /// Remove what has faded away. Says when there is more to do.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        self.sweep(Some(now));
        self.leaving.iter().map(|l| l.1).min()
    }
    fn sweep(&mut self, now: Option<Instant>) {
        let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.leaving).into_iter().partition(|l| now.is_none_or(|n| n >= l.1));
        self.leaving = stay;
        if !gone.is_empty() {
            gone.into_iter().for_each(|p| self.drop_pic(p.0));
            self.commit();
        }
    }
    fn commit(&self) {
        if let Some(t) = &self.tree {
            unsafe {
                let _ = t.dev.Commit();
            }
        }
    }
    fn leave(&mut self, p: Pic, time: Duration) {
        if let (Some(page), Some(t)) = (p.page.as_ref().filter(|_| !time.is_zero()), &self.tree) {
            if fade(t, page, 1.0, 0.0, time).is_ok() {
                return self.leaving.push((p, Instant::now() + time));
            }
        }
        self.drop_pic(p);
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    /// New ones appear and others go in this `time`.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32, time: Duration) {
        if self.shown.len() == list.len() && self.shown.iter().all(|p| p.base == self.base) && self.shown.iter().zip(list).all(|(a, b)| a.source == b.0 && a.at == b.1) {
            return;
        }
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at, self.base)),
                None => self.add(*source, *at, radius, time),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.leave(p, time);
        }
        self.commit();
    }
    pub fn clear(&mut self, time: Duration) {
        if self.shown.is_empty() {
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.leave(p, time);
        }
        self.commit();
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(v), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, time: Duration) -> Option<Pic> {
        let (win, base) = (self.win, self.base);
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let (w, h) = (size.cx as f32, size.cy as f32);
            let k = (at.w / w).min(at.h / h).min(1.0);
            let q = at.center((w * k).round(), (h * k).round());
            let q = rect(q.x.round(), q.y.round(), q.w, q.h);
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if let (Some(f), Some(t)) = (shared(), self.tree()) {
                const ENABLE_3D: u32 = 0x400_0000;
                let p = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                    rcDestination: whole,
                    rcSource: whole,
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                    let v = IUnknown::from_raw(v);
                    if let Ok(page) = place(t, &v, q.offset(-base.0, -base.1), k, (w, h), radius) {
                        let _ = DwmUnregisterThumbnail(plain);
                        if !time.is_zero() {
                            let _ = fade(t, &page, 0.0, 1.0, time);
                        }
                        return Some(Pic { source: src, at, fills: q, k, id, base, page: Some(page) });
                    }
                    let _ = DwmUnregisterThumbnail(id);
                }
            }
            let p = Pic { source: src, at, fills: q, k, id: plain, base, page: None };
            p.put();
            Some(p)
        }
    }
}

impl Pic {
    fn moved(mut self, at: Rect, base: (f32, f32)) -> Pic {
        self.base = base;
        self.fills = self.fills.offset(at.x - self.at.x, at.y - self.at.y);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some(v) => v.SetTransform2(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: q.x - self.base.0, M32: q.y - self.base.1 }),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

/// The window shrinks into this point of the screen. It is hidden (cloaked) afterwards.
pub fn fly(win: isize, to: (i32, i32), time: Duration) -> Result<()> {
    unsafe {
        let source = HWND(win as _);
        let mut r = RECT::default();
        DwmGetWindowAttribute(source, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32)?;
        // Just as big as it has to be: something that covers the screen counts as a game.
        let (x, y) = (r.left.min(to.0 - 40), r.top.min(to.1 - 40));
        let (w, h) = (r.right.max(to.0 + 40) - x, r.bottom.max(to.1 + 40) - y);
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let ghost = Ghost(CreateWindowExW(ex, w!("Static"), w!(""), WS_POPUP, x, y, w, h, None, None, None, None)?);
        let mut t = Thumbs::new(ghost.0 .0 as isize);
        let at = rect((r.left - x) as f32, (r.top - y) as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let pic = t.add(win, at, 8.0, Duration::ZERO).ok_or_else(|| Error::from(E_FAIL))?;
        let (Some(page), Some(tree)) = (&pic.page, &t.tree) else {
            t.drop_pic(pic);
            return Err(E_FAIL.into());
        };
        let e = tree.dev.CreateEffectGroup()?;
        e.SetOpacity2(1.0)?;
        page.SetEffect(&e)?;
        t.commit();
        let _ = ShowWindow(ghost.0, SW_SHOWNOACTIVATE);
        // Its picture is there before it goes itself.
        let _ = DwmFlush();
        let _ = DwmFlush();
        let on: BOOL = true.into();
        DwmSetWindowAttribute(source, DWMWA_CLOAK, &on as *const _ as _, 4)?;
        let (q, k) = (pic.fills, pic.k);
        let end = ((to.0 - x) as f32, (to.1 - y) as f32);
        let born = Instant::now();
        loop {
            let p = (born.elapsed().as_secs_f32() / time.as_secs_f32()).min(1.0);
            // It gets smaller first and then falls.
            let small = 1.0 - (1.0 - p).powf(2.2);
            let far = p * p * (3.0 - 2.0 * p);
            let s = 1.0 + (44.0 / q.w.max(q.h) - 1.0) * small;
            let (cx, cy) = (q.cx() + (end.0 - q.cx()) * far, q.cy() + (end.1 - q.cy()) * far.powf(1.25));
            page.SetTransform2(&Matrix3x2 { M11: k * s, M12: 0.0, M21: 0.0, M22: k * s, M31: cx - q.w * s / 2.0, M32: cy - q.h * s / 2.0 })?;
            e.SetOpacity2(1.0 - ((p - 0.55) / 0.45).clamp(0.0, 1.0).powi(2))?;
            t.commit();
            if p >= 1.0 {
                break;
            }
            let _ = DwmFlush();
        }
        t.drop_pic(pic);
        Ok(())
    }
}
struct Ghost(HWND);
impl Drop for Ghost {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

/// The same way for the compositor, or nothing if it has already arrived.
fn way(t: &Tree, a: &Animated, now: Instant) -> Result<Option<IDCompositionAnimation>> {
    let (v, end) = a.pieces(now);
    if v.is_empty() {
        return Ok(None);
    }
    unsafe {
        let n = t.dev.CreateAnimation()?;
        for (at, [c0, c1, c2, c3]) in v {
            n.AddCubic(at as f64, c0, c1, c2, c3)?;
        }
        n.End(end as f64, a.target())?;
        Ok(Some(n))
    }
}
fn fade(t: &Tree, v: &IDCompositionVisual2, from: f32, to: f32, time: Duration) -> Result<()> {
    unsafe {
        let s = time.as_secs_f32();
        let n = t.dev.CreateAnimation()?;
        n.AddCubic(0.0, from, (to - from) / s, 0.0, 0.0)?;
        n.End(s as f64, to)?;
        let e = t.dev.CreateEffectGroup()?;
        e.SetOpacity(&n)?;
        v.SetEffect(&e)
    }
}
fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, size: (f32, f32), radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(size.0)?;
        clip.SetBottom2(size.1)?;
        let q = radius / k;
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(q)?;
        clip.SetBottomLeftRadiusY2(q)?;
        clip.SetBottomRightRadiusX2(q)?;
        clip.SetBottomRightRadiusY2(q)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x, M32: at.y })?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok(page)
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear(Duration::ZERO);
        self.sweep(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_motion::Spring;
    use windows::Win32::Graphics::Gdi::*;

    fn window(ex: WINDOW_EX_STYLE, x: i32, y: i32, w: i32, h: i32) -> HWND {
        unsafe { CreateWindowExW(ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Static"), w!("smooth-thumbs"), WS_POPUP | WS_VISIBLE, x, y, w, h, None, None, None, None).unwrap() }
    }
    /// The colours of one row at the top of the screen.
    fn row(w: i32, y: i32) -> Vec<[u8; 3]> {
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let b = CreateCompatibleBitmap(screen, w, 1);
            let old = SelectObject(dc, b.into());
            let _ = BitBlt(dc, 0, 0, w, 1, Some(screen), 0, y, SRCCOPY);
            let v = (0..w).map(|x| GetPixel(dc, x, 0).0).map(|c| [c as u8, (c >> 8) as u8, (c >> 16) as u8]).collect();
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            v
        }
    }
    fn paint(h: HWND, c: u32) {
        unsafe {
            let dc = GetDC(Some(h));
            let b = CreateSolidBrush(COLORREF(c));
            FillRect(dc, &RECT { left: 0, top: 0, right: 800, bottom: 120 }, b);
            let _ = DeleteObject(b.into());
            ReleaseDC(Some(h), dc);
        }
    }
    fn wait(ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut m = MSG::default();
        while Instant::now() < end {
            unsafe {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    #[ignore = "needs a desktop to draw on"]
    fn pictures_ride_on_the_glass() {
        let (red, green) = (window(WINDOW_EX_STYLE(0), 0, 200, 200, 100), window(WINDOW_EX_STYLE(0), 200, 200, 200, 100));
        // Below everything: off the screen nothing could be painted on them.
        for h in [red, green] {
            let _ = unsafe { SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        }
        let back = window(WS_EX_TOPMOST, 0, 0, 800, 120);
        let host = window(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST, 0, 0, 800, 120);
        wait(100);
        paint(back, 0);
        paint(red, 0x0000ff);
        paint(green, 0x00ff00);
        let mut t = Thumbs::new(host.0 as isize);
        let (mut x, y) = (Animated::new(110.0), Animated::new(110.0));
        t.ride(Some([x, y]));
        t.show(&[(red.0 as isize, rect(10.0, 10.0, 200.0, 100.0))], 0.0, Duration::ZERO);
        wait(200);
        let sum = |n: usize| {
            let v = row(800, 60);
            // Whatever else is on the screen is hardly as colourful.
            let on: Vec<usize> = (0..800).filter(|x| v[*x][n] as i32 - v[*x][1 - n].max(v[*x][2]) as i32 > 50).collect();
            (on.first().copied(), on.last().copied(), on.get(on.len() / 2).map_or(0, |x| v[*x][n]))
        };
        println!("at rest: red {:?} green {:?}", sum(0), sum(1));
        // To the next app, whose picture is somewhere else.
        let now = Instant::now();
        x.go(now, 510.0, Some(Spring::new(15.0, 0.78)));
        t.ride(Some([x, y]));
        t.show(&[(green.0 as isize, rect(410.0, 10.0, 200.0, 100.0))], 0.0, Duration::from_millis(150));
        for _ in 0..14 {
            wait(12);
            let (a, r, g, b) = (x.value(Instant::now()), sum(0), sum(1), x.value(Instant::now()));
            println!("{:4} ms: glass {:.0}-{:.0}, red {r:?}, green {g:?}", now.elapsed().as_millis(), a - 100.0, b - 100.0);
            // It is where the glass is, or was a frame or two ago, or it cannot be seen yet.
            let was = x.value(Instant::now() - Duration::from_millis(60));
            assert!(g.1.is_none_or(|g| (was.min(a) - 104.0..=b.max(a) - 97.0).contains(&(g as f32 - 199.0))), "{g:?}");
            t.tick(Instant::now());
        }
        wait(500);
        t.tick(Instant::now());
        let (r, g) = (sum(0), sum(1));
        println!("in the end: red {r:?} green {g:?}");
        assert_eq!(r.0, None);
        assert_eq!((g.0, g.1), (Some(410), Some(609)));
        assert!(t.leaving.is_empty());
        for h in [red, green, back, host] {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}
