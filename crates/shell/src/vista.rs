//! Landscapes for the rest screen: three tones hardly brighter than black, by the weather and the time
//! of the day. All of it moves slowly, which is pleasant to look at and spares the screen as well.
use smooth_core::color::{rgb, Color};
use smooth_core::config::Vista;
use smooth_core::feeds::Sky;
use smooth_core::{rect, Rect};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Morning,
    Day,
    Evening,
    Night,
}
/// What to paint. `red` spares the eyes at night.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub vista: Vista,
    pub part: Part,
    pub sky: Sky,
    pub red: bool,
    pub moves: bool,
}
/// How much of the screen below the clock is for it.
pub const TOP: f32 = 0.62;

/// The part of the day, from where the sun is and how high it gets today, both in degrees.
pub fn part((now, noon): (f64, f64), hour: i64) -> Part {
    let high = (noon * 0.55).clamp(2.0, 9.0);
    match now {
        a if a < -7.0 => Part::Night,
        a if a >= high => Part::Day,
        _ if hour < 12 => Part::Morning,
        _ => Part::Evening,
    }
}
const ALL: [Vista; 5] = [Vista::Forest, Vista::City, Vista::Mountains, Vista::Sea, Vista::Village];
/// Which of them it is this time, if any will do; one more than its number, and 0 as long as nobody asked.
static PICK: AtomicUsize = AtomicUsize::new(0);
/// Something nobody can foresee.
pub fn chance() -> u32 {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (Dice::new(t.subsec_nanos() ^ t.as_secs() as u32).next() * (1 << 24) as f32) as u32
}
/// Another one than the one before.
fn next(last: usize, chance: u32) -> usize {
    (last + 1 + chance as usize % (ALL.len() - 1)) % ALL.len()
}
/// The next time it is to be another one.
pub fn shuffle() {
    let last = PICK.load(Relaxed);
    if last > 0 {
        PICK.store(next(last - 1, chance()) + 1, Relaxed);
    }
}
/// The one to paint: it stays the same until `shuffle`.
pub fn chosen(v: Vista) -> Vista {
    if v != Vista::Any {
        return v;
    }
    let _ = PICK.compare_exchange(0, chance() as usize % ALL.len() + 1, Relaxed, Relaxed);
    ALL[PICK.load(Relaxed) - 1]
}
/// Far, middle, near, and what shines.
fn tones(v: &View) -> [Color; 4] {
    if v.red {
        return [0x220b09, 0x190807, 0x100504, 0x3d130e].map(rgb);
    }
    match v.part {
        Part::Morning => [0x1f1620, 0x18111a, 0x100b12, 0x332124],
        Part::Day => [0x14202a, 0x0f1920, 0x0a1116, 0x222e36],
        Part::Evening => [0x271713, 0x1c100f, 0x120a0a, 0x3c2215],
        Part::Night => [0x10162a, 0x0b1020, 0x070a15, 0x222a44],
    }
    .map(rgb)
}

/// Always the same numbers for the same seed.
struct Dice(u32);
impl Dice {
    fn new(seed: u32) -> Dice {
        let mut d = Dice(seed.wrapping_mul(0x9e37_79b9) | 1);
        for _ in 0..4 {
            d.next();
        }
        d
    }
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    fn of(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}
fn at(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

struct Pen {
    on: ID2D1RenderTarget,
    make: ID2D1Factory,
}
impl Pen {
    fn of(on: ID2D1RenderTarget) -> Result<Pen> {
        let make = unsafe { on.GetFactory()? };
        Ok(Pen { on, make })
    }
    fn brush(&self, c: Color) -> Result<ID2D1SolidColorBrush> {
        unsafe { self.on.CreateSolidColorBrush(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }, None) }
    }
    fn poly(&self, p: &[Vector2], c: Color) -> Result<()> {
        unsafe {
            let g = self.make.CreatePathGeometry()?;
            let s = g.Open()?;
            s.BeginFigure(p[0], D2D1_FIGURE_BEGIN_FILLED);
            s.AddLines(&p[1..]);
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            s.Close()?;
            self.on.FillGeometry(&g, &self.brush(c)?, None);
        }
        Ok(())
    }
    fn disc(&self, x: f32, y: f32, r: f32, c: Color) -> Result<()> {
        unsafe { self.on.FillEllipse(&D2D1_ELLIPSE { point: at(x, y), radiusX: r, radiusY: r }, &self.brush(c)?) };
        Ok(())
    }
    fn bar(&self, r: Rect, c: Color) -> Result<()> {
        unsafe { self.on.FillRectangle(&crate::canvas::edges(r), &self.brush(c)?) };
        Ok(())
    }
    fn line(&self, a: Vector2, b: Vector2, w: f32, c: Color) -> Result<()> {
        unsafe { self.on.DrawLine(a, b, &self.brush(c)?, w, None) };
        Ok(())
    }
    /// Soft light around a point, wider than high or the other way round.
    fn haze(&self, x: f32, y: f32, rx: f32, ry: f32, c: Color) -> Result<()> {
        unsafe {
            let stop = |at: f32, a: f32| D2D1_GRADIENT_STOP { position: at, color: D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a * a } };
            let stops = self.on.CreateGradientStopCollection(&[stop(0.0, 1.0), stop(0.35, 0.72), stop(0.7, 0.2), stop(1.0, 0.0)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let shape = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: at(x, y), gradientOriginOffset: at(0.0, 0.0), radiusX: rx, radiusY: ry };
            let b = self.on.CreateRadialGradientBrush(&shape, None, &stops)?;
            self.on.FillEllipse(&D2D1_ELLIPSE { point: at(x, y), radiusX: rx, radiusY: ry }, &b);
        }
        Ok(())
    }
    /// `z`: how high it is; `y` is its lower edge.
    fn cloud(&self, x: f32, y: f32, z: f32, c: Color) -> Result<()> {
        for (dx, dy, r) in [(-1.25, -0.28, 0.28), (-0.7, -0.48, 0.48), (0.0, -0.62, 0.62), (0.72, -0.42, 0.42), (1.25, -0.24, 0.24)] {
            self.disc(x + dx * z, y + dy * z, r * z, c)?;
        }
        self.bar(rect(x - 1.25 * z, y - 0.4 * z, 2.5 * z, 0.4 * z), c)
    }
}

/// A light that goes on and off by itself, or stays: its place on the layer, and which one it is.
struct Lamp {
    r: Rect,
    seed: f32,
    steady: bool,
}
/// One row of the land. It is as wide as a round of it and goes on from its beginning.
struct Layer {
    bmp: ID2D1Bitmap,
    wide: f32,
    /// Points of a 1080 line screen per second.
    speed: f32,
    lamps: Vec<Lamp>,
    /// Chimneys and a lighthouse.
    smoke: Vec<Vector2>,
    beam: Option<Vector2>,
}
/// The land while it is being painted.
struct Land {
    pen: Pen,
    w: f32,
    h: f32,
    /// A thousandth of the height of the screen.
    u: f32,
}
impl Land {
    /// A line of hills that ends where it begins.
    fn hills(&self, seed: u32, base: f32, high: f32, first: u32, rough: f32) -> Vec<f32> {
        let mut d = Dice::new(seed);
        let waves: Vec<_> = (0..6).map(|i| (first * [1, 2, 3, 5, 9, 16][i], rough.powi(i as i32), d.of(0.0, TAU))).collect();
        let all: f32 = waves.iter().map(|w| w.1).sum();
        let n = (self.w / 3.0) as usize;
        (0..=n)
            .map(|i| {
                let x = i as f32 / n as f32;
                (base + high * waves.iter().map(|(f, a, p)| (x * *f as f32 * TAU + p).sin() * a).sum::<f32>() / all) * self.h
            })
            .collect()
    }
    /// Peaks: straight slopes with smaller ones on them.
    fn peaks(&self, seed: u32, base: f32, high: f32, first: usize) -> Vec<f32> {
        let mut d = Dice::new(seed);
        let n = (self.w / 3.0) as usize;
        let mut y = vec![0.0f32; n + 1];
        let mut a = 1.0;
        for i in 0..5 {
            let m = first << i;
            // Up and down in turns, so that they are peaks and no steps.
            let v: Vec<f32> = (0..m)
                .map(|k| {
                    if i == 0 {
                        if k % 2 == 0 {
                            d.of(0.55, 1.0)
                        } else {
                            d.of(-1.0, -0.3)
                        }
                    } else {
                        d.of(-1.0, 1.0)
                    }
                })
                .collect();
            for (j, y) in y.iter_mut().enumerate() {
                let x = j as f32 / n as f32 * m as f32;
                let k = x as usize;
                *y += a * (v[k % m] + (v[(k + 1) % m] - v[k % m]) * x.fract());
            }
            a *= 0.36;
        }
        y.iter().map(|v| (base - high * v) * self.h).collect()
    }
    fn height(&self, line: &[f32], x: f32) -> f32 {
        let i = x.rem_euclid(self.w) / self.w * (line.len() - 1) as f32;
        line[i as usize]
    }
    fn under(&self, line: &[f32], c: Color) -> Result<()> {
        let step = self.w / (line.len() - 1) as f32;
        let mut p: Vec<_> = line.iter().enumerate().map(|(i, y)| at(i as f32 * step, *y)).collect();
        p.extend([at(self.w, self.h + 2.0), at(0.0, self.h + 2.0)]);
        self.pen.poly(&p, c)
    }
    /// What reaches over one end is there at the other end, too.
    fn poly(&self, p: &[Vector2], c: Color) -> Result<()> {
        let (a, b) = p.iter().fold((f32::MAX, f32::MIN), |m, q| (m.0.min(q.X), m.1.max(q.X)));
        for by in [0.0, self.w, -self.w] {
            if a + by < self.w && b + by > 0.0 {
                self.pen.poly(&p.iter().map(|q| at(q.X + by, q.Y)).collect::<Vec<_>>(), c)?;
            }
        }
        Ok(())
    }
    fn pine(&self, x: f32, foot: f32, tall: f32, c: Color) -> Result<()> {
        const N: i32 = 6;
        let g = tall * 0.2;
        let (mut right, mut left) = (vec![at(x, foot - tall)], vec![]);
        for k in 1..=N {
            let (f, y) = (k as f32 / N as f32, foot - tall + tall * k as f32 / N as f32);
            right.extend([at(x + g * f, y), at(x + g * f * 0.5, y - tall * 0.02)]);
            left.extend([at(x - g * f, y), at(x - g * f * 0.5, y - tall * 0.02)]);
        }
        right.push(at(x, foot));
        right.extend(left.into_iter().rev());
        self.poly(&right, c)
    }
    /// Groups of trees: where from and to, as parts of the width, how many, and how high.
    fn wood(&self, line: &[f32], seed: u32, groups: &[(f32, f32, u32)], tall: (f32, f32), c: Color) -> Result<()> {
        let mut d = Dice::new(seed);
        for (a, b, n) in groups {
            for _ in 0..*n {
                let (x, t) = (d.of(*a, *b) * self.w, d.of(tall.0, tall.1) * self.u);
                self.pine(x, self.height(line, x) + 6.0 * self.u, t, c)?;
            }
        }
        Ok(())
    }
}

/// Stars above the landscape, behind the clock: one has to look for them. `tall` is the height of the screen.
pub fn stars(on: &ID2D1RenderTarget, v: &View, r: Rect, tall: f32, minute: i64, strong: f32) -> Result<()> {
    let k = match v.part {
        Part::Night => 1.0,
        Part::Day => return Ok(()),
        _ => 0.65,
    };
    // Behind clouds there are fewer of them.
    let n = if matches!(v.sky, Sky::Clear | Sky::Partly) { 85.0 } else { 40.0 };
    let (p, u, c) = (Pen::of(on.clone())?, tall / 1000.0, tones(v)[3]);
    let mut d = Dice::new(21);
    for _ in 0..(n * r.w / tall) as u32 {
        let (x, y, size, shine) = (d.next(), d.next(), d.of(0.6, 1.25), d.of(0.3, 0.85));
        // The sky turns, a pixel or so every minute.
        let x = (x * r.w - (minute % 100_000) as f32 * 0.9 * u).rem_euclid(r.w);
        p.disc(r.x + x, r.y + y * r.h, size * u, c.alpha(shine * k * strong))?;
    }
    Ok(())
}

pub struct Scene {
    view: View,
    pen: Pen,
    w: f32,
    h: f32,
    u: f32,
    layers: Vec<Layer>,
}

impl Scene {
    /// `on`: what is painted on later, `w` by `h`; `tall` is the height of the screen.
    pub fn new(on: &ID2D1RenderTarget, view: View, w: f32, h: f32, tall: f32) -> Result<Scene> {
        let mut s = Scene { view, pen: Pen::of(on.clone())?, w, h, u: tall / 1000.0, layers: vec![] };
        // Wider than the screen, so that nothing is seen twice.
        let wide = (w * 1.35).min(12000.0).round();
        let c = tones(&view);
        let snow = view.sky == Sky::Snow;
        let far = if snow { c[0].mix(c[3], 0.45) } else { c[0] };
        let dark = !matches!(view.part, Part::Day | Part::Morning);
        match view.vista {
            Vista::City => {
                for (i, (seed, low, high, a, b, speed)) in [(2, 118.0, 235.0, 24.0, 60.0, 1.2), (5, 72.0, 160.0, 32.0, 78.0, 2.2), (9, 26.0, 82.0, 46.0, 120.0, 3.6)].into_iter().enumerate() {
                    s.layer(wide, speed, |l, lamps, _, _| {
                        let (mut d, mut x) = (Dice::new(seed), 0.0);
                        while x < l.w {
                            let q = d.of(a, b) * l.u;
                            // The last house ends where the first one begins.
                            let q = if l.w - x - q < a * l.u { l.w - x } else { q };
                            let t = d.of(low, high) * l.u;
                            l.pen.bar(rect(x, l.h - t, q + 0.5, t + 2.0), c[i])?;
                            if d.next() < 0.2 {
                                let m = d.of(14.0, 38.0) * l.u;
                                l.pen.bar(rect(x + q / 2.0 - l.u, l.h - t - m, 2.0 * l.u, m + 2.0), c[i])?;
                            }
                            let mut y = l.h - t + 13.0 * l.u;
                            while y < l.h - 10.0 * l.u {
                                let mut px = x + 7.0 * l.u;
                                while px < x + q - 9.0 * l.u {
                                    if d.next() < if dark { 0.10 } else { 0.02 } {
                                        lamps.push(Lamp { r: rect(px, y, 4.6 * l.u, 6.4 * l.u), seed: d.next(), steady: false });
                                    }
                                    px += 12.0 * l.u;
                                }
                                y += 15.0 * l.u;
                            }
                            x += q;
                        }
                        Ok(())
                    })?;
                }
            }
            Vista::Mountains => {
                s.layer(wide, 0.8, |l, _, _, _| {
                    let line = l.peaks(7, 0.44, 0.24, 8);
                    l.under(&line, far)?;
                    // Snow lies above a ragged line.
                    let cap = c[0].mix(c[3], if snow { 0.95 } else { 0.55 });
                    let edge = l.peaks(19, 0.385, 0.035, 40);
                    let step = l.w / (line.len() - 1) as f32;
                    let mut i = 0;
                    while i < line.len() {
                        let from = i;
                        while i < line.len() && line[i] < edge[i] {
                            i += 1;
                        }
                        if i > from + 2 {
                            let mut p: Vec<_> = (from..i).map(|k| at(k as f32 * step, line[k])).collect();
                            p.extend((from..i).rev().map(|k| at(k as f32 * step, edge[k])));
                            l.pen.poly(&p, cap)?;
                        }
                        i += 1;
                    }
                    Ok(())
                })?;
                s.layer(wide, 1.8, |l, _, _, _| l.under(&l.peaks(31, 0.72, 0.13, 12), c[1]))?;
                s.layer(wide, 3.4, |l, _, _, _| {
                    let line = l.hills(12, 0.93, 0.07, 2, 0.5);
                    l.under(&line, c[2])?;
                    l.wood(&line, 6, &[(0.02, 0.22, 26), (0.34, 0.40, 5), (0.55, 0.80, 30), (0.91, 0.94, 3)], (45.0, 110.0), c[2])
                })?;
            }
            Vista::Sea => {
                s.layer(wide, 0.9, |l, lamps, _, beam| {
                    // Land in the distance, and a cape with a lighthouse.
                    let mut line = l.hills(23, 0.60, 0.05, 1, 0.5);
                    let n = line.len();
                    for (i, y) in line.iter_mut().enumerate() {
                        let x = i as f32 / n as f32;
                        let cape = (1.0 - ((x - 0.16) / 0.13).abs()).max(0.0);
                        *y += 0.16 * l.h * (1.0 - (cape * 2.2).min(1.0));
                        *y -= 0.13 * l.h * (cape * PI / 2.0).sin().powi(2);
                    }
                    l.under(&line, far)?;
                    let x = 0.16 * l.w;
                    let (y, u) = (l.height(&line, x) + 3.0 * l.u, l.u);
                    let tone = c[0].mix(c[3], 0.6);
                    l.poly(&[at(x - 8.0 * u, y), at(x - 5.0 * u, y - 74.0 * u), at(x + 5.0 * u, y - 74.0 * u), at(x + 8.0 * u, y)], tone)?;
                    l.poly(&[at(x - 7.0 * u, y - 74.0 * u), at(x - 7.0 * u, y - 77.0 * u), at(x + 7.0 * u, y - 77.0 * u), at(x + 7.0 * u, y - 74.0 * u)], tone)?;
                    l.poly(&[at(x - 5.0 * u, y - 88.0 * u), at(x, y - 96.0 * u), at(x + 5.0 * u, y - 88.0 * u)], tone)?;
                    lamps.push(Lamp { r: rect(x - 3.4 * u, y - 87.0 * u, 6.8 * u, 9.0 * u), seed: 0.4, steady: true });
                    *beam = Some(at(x, y - 82.5 * u));
                    Ok(())
                })?;
                for (i, (seed, base, high, speed)) in [(3, 0.68, 0.014, 5.0), (8, 0.79, 0.026, -7.0), (15, 0.91, 0.04, 10.0)].into_iter().enumerate() {
                    let tone = [c[1].mix(c[0], 0.35), c[1], c[2]][i];
                    s.layer(wide, speed, |l, _, _, _| l.under(&l.hills(seed, base, high, 7 - i as u32, 0.62), tone))?;
                }
            }
            Vista::Village => {
                s.layer(wide, 1.0, |l, _, _, _| {
                    let line = l.hills(41, 0.50, 0.13, 2, 0.4);
                    l.under(&line, far)?;
                    l.wood(&line, 3, &[(0.10, 0.24, 16), (0.52, 0.60, 8), (0.78, 0.9, 12)], (22.0, 46.0), far)
                })?;
                s.layer(wide, 2.0, |l, lamps, smoke, _| {
                    let line = l.hills(17, 0.72, 0.05, 1, 0.4);
                    let mut d = Dice::new(12);
                    for (a, b, n) in [(0.05, 0.30, 5), (0.44, 0.56, 3), (0.68, 0.92, 5)] {
                        for k in 0..n {
                            let x = (a + (b - a) * (k as f32 + d.of(0.2, 0.8)) / n as f32) * l.w;
                            let (q, t, u) = (d.of(26.0, 44.0) * l.u, d.of(20.0, 30.0) * l.u, l.u);
                            let y = l.height(&line, x).max(l.height(&line, x - q)).max(l.height(&line, x + q)) + 4.0 * u;
                            let top = y - t;
                            l.poly(&[at(x - q, y), at(x - q, top), at(x + q, top), at(x + q, y)], c[1])?;
                            l.poly(
                                &[at(x - q - 6.0 * u, top), at(x - q * 0.62, top - t * 0.95), at(x + q * 0.62, top - t * 0.95), at(x + q + 6.0 * u, top)],
                                if snow { far.mix(c[3], 0.6) } else { c[1].mix(c[2], 0.4) },
                            )?;
                            let v = x + q * 0.4;
                            l.poly(&[at(v - 4.0 * u, top), at(v - 4.0 * u, top - t * 1.4), at(v + 4.0 * u, top - t * 1.4), at(v + 4.0 * u, top)], c[1])?;
                            if d.next() < 0.7 {
                                smoke.push(at(v, top - t * 1.45));
                            }
                            for w in [-0.62, -0.12, 0.38] {
                                if d.next() < if dark { 0.75 } else { 0.15 } {
                                    lamps.push(Lamp { r: rect(x + q * w, top + t * 0.32, 7.0 * u, 8.5 * u), seed: d.next(), steady: false });
                                }
                            }
                        }
                    }
                    l.under(&line, c[1])?;
                    l.wood(&line, 9, &[(0.31, 0.42, 12), (0.58, 0.66, 9), (0.94, 1.02, 7)], (34.0, 74.0), c[1])
                })?;
                s.layer(wide, 3.6, |l, _, _, _| {
                    let line = l.hills(29, 0.94, 0.045, 1, 0.4);
                    l.under(&line, c[2])?;
                    let (u, step) = (l.u, l.w / (l.w / (34.0 * l.u)).round());
                    let mut x = 0.0;
                    while x < l.w - 1.0 {
                        let (y, z) = (l.height(&line, x), l.height(&line, x + step));
                        l.poly(&[at(x - 2.0 * u, y + 4.0 * u), at(x - 2.0 * u, y - 25.0 * u), at(x + 2.0 * u, y - 25.0 * u), at(x + 2.0 * u, y + 4.0 * u)], c[2])?;
                        for up in [10.0, 19.0] {
                            l.poly(&[at(x, y - up * u), at(x + step, z - up * u), at(x + step, z - (up - 2.6) * u), at(x, y - (up - 2.6) * u)], c[2])?;
                        }
                        x += step;
                    }
                    l.wood(&line, 21, &[(0.06, 0.12, 4), (0.62, 0.70, 5)], (80.0, 140.0), c[2])
                })?;
            }
            _ => {
                s.layer(wide, 1.0, |l, _, _, _| l.under(&l.hills(4, 0.46, 0.13, 1, 0.48), far))?;
                s.layer(wide, 2.0, |l, _, _, _| {
                    let line = l.hills(32, 0.70, 0.07, 2, 0.4);
                    l.under(&line, c[1])?;
                    l.wood(&line, 4, &[(0.0, 1.0, 58)], (26.0, 60.0), c[1])
                })?;
                s.layer(wide, 3.6, |l, _, _, _| {
                    let line = l.hills(47, 0.92, 0.05, 1, 0.4);
                    l.under(&line, c[2])?;
                    l.wood(&line, 5, &[(0.01, 0.13, 10), (0.27, 0.32, 4), (0.44, 0.60, 12), (0.76, 0.80, 3), (0.88, 0.97, 8)], (85.0, 180.0), c[2])
                })?;
            }
        }
        Ok(s)
    }
    fn layer(&mut self, wide: f32, speed: f32, f: impl FnOnce(&Land, &mut Vec<Lamp>, &mut Vec<Vector2>, &mut Option<Vector2>) -> Result<()>) -> Result<()> {
        unsafe {
            let size = D2D_SIZE_F { width: wide, height: self.h };
            let t = self.pen.on.CreateCompatibleRenderTarget(Some(&size), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)?;
            let l = Land { pen: Pen::of(t.cast()?)?, w: wide, h: self.h, u: self.u };
            let (mut lamps, mut smoke, mut beam) = (vec![], vec![], None);
            t.BeginDraw();
            t.Clear(None);
            let r = f(&l, &mut lamps, &mut smoke, &mut beam);
            t.EndDraw(None, None)?;
            r?;
            self.layers.push(Layer { bmp: t.GetBitmap()?, wide, speed, lamps, smoke, beam });
        }
        Ok(())
    }
    /// How many pictures a second it takes: more while something falls.
    pub fn pace(&self) -> u64 {
        match self.view.sky {
            _ if !self.view.moves => 0,
            Sky::Rain | Sky::Storm | Sky::Snow => 24,
            _ => 12,
        }
    }
    /// The picture after `t` seconds; `strong` below 1 is even darker. Between `BeginDraw` and `EndDraw`.
    pub fn paint(&self, t: f32, strong: f32) -> Result<()> {
        let (p, v, u) = (&self.pen, &self.view, self.u);
        // Without motion it still goes on a little with every picture.
        unsafe { p.on.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 })) };
        self.air(t)?;
        let c = tones(v);
        for (i, l) in self.layers.iter().enumerate() {
            let off = -(t * l.speed * u).rem_euclid(l.wide);
            for x in [off, off + l.wide] {
                if x >= self.w || x + l.wide <= 0.0 {
                    continue;
                }
                unsafe { p.on.DrawBitmap(&l.bmp, Some(&crate::canvas::edges(rect(x, 0.0, l.wide, self.h))), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
                self.life(l, x, t, c[i.min(2)])?;
            }
            if v.vista == Vista::Sea {
                match i {
                    1 => self.boat(t, c)?,
                    3 => self.glints(t, c)?,
                    _ => {}
                }
            }
        }
        self.falls(t, c)?;
        if strong < 1.0 {
            p.bar(rect(0.0, 0.0, self.w, self.h), Color::BLACK.alpha(1.0 - strong))?;
        }
        Ok(())
    }
    /// Where the sun or the moon is, from left to right and from top to bottom.
    fn star(&self) -> (f32, f32, f32) {
        let low = if self.view.vista == Vista::Mountains { 0.23 } else { 0.28 };
        match self.view.part {
            Part::Morning => (0.20, low, 74.0),
            Part::Day => (0.76, 0.24, 74.0),
            Part::Evening => (0.80, low, 74.0),
            Part::Night => (0.77, 0.14, 52.0),
        }
    }
    /// The sky behind the land.
    fn air(&self, t: f32) -> Result<()> {
        let (p, v, u, c) = (&self.pen, &self.view, self.u, tones(&self.view));
        let night = v.part == Part::Night;
        let open = matches!(v.sky, Sky::Clear | Sky::Partly);
        // It wanders a little, for the sake of the screen.
        let (sx, sy, r) = self.star();
        let (x, y, r) = (sx * self.w + (t / 190.0).sin() * 34.0 * u, sy * self.h + (t / 260.0).cos() * 9.0 * u, r * u);
        if open && night {
            let mut d = Dice::new(5);
            for _ in 0..90 {
                let (x, y, size, seed) = (d.next() * self.w, d.next() * 0.5 * self.h, d.of(0.8, 1.7), d.next());
                let shine = 0.55 + 0.45 * (t * (0.5 + seed) + seed * 60.0).sin();
                p.disc((x - t * 0.5 * u).rem_euclid(self.w), y, size * u, c[3].mix(Color::WHITE, 0.12).alpha(0.25 + 0.75 * shine))?;
            }
            // A star falls now and then.
            let (n, now) = ((t / 41.0).floor(), t % 41.0);
            if v.moves && (30.0..31.1).contains(&now) {
                let mut d = Dice::new(n as u32 + 77);
                let (k, x, y) = ((now - 30.0) / 1.1, d.of(0.15, 0.7) * self.w, d.of(0.02, 0.12) * self.h);
                let (hx, hy) = (x + k * 260.0 * u, y + k * 70.0 * u);
                for i in 0..6 {
                    let (a, b) = (i as f32 * 14.0 * u, (i + 1) as f32 * 14.0 * u);
                    p.line(at(hx - a, hy - a * 0.27), at(hx - b, hy - b * 0.27), 1.8 * u, c[3].mix(Color::WHITE, 0.2).alpha((k * PI).sin() * (1.0 - i as f32 / 6.0)))?;
                }
            }
        }
        if open {
            p.disc(x, y, r, c[3])?;
            if night {
                p.disc(x + r * 0.55, y - r * 0.2, r, Color::BLACK)?;
            }
        }
        let row: &[(f32, f32, f32, f32)] = match v.sky {
            Sky::Partly => &[(0.17, 0.30, 50.0, 0.0), (sx + 0.035, sy + 0.17, 66.0, 0.35), (0.48, 0.17, 34.0, 0.0)],
            Sky::Cloudy | Sky::Rain | Sky::Snow | Sky::Storm => &[(0.07, 0.33, 84.0, 0.28), (0.25, 0.22, 52.0, 0.12), (0.46, 0.27, 60.0, 0.12), (0.68, 0.31, 70.0, 0.28), (0.89, 0.36, 92.0, 0.28)],
            _ => &[],
        };
        let round = self.w * 1.16;
        for (i, (x, y, z, k)) in row.iter().enumerate() {
            let z = z * u;
            let x = (x * self.w + t * (3.0 + i as f32 * 0.7) * u + 1.6 * z).rem_euclid(round) - 1.6 * z;
            p.cloud(x, y * self.h, z, c[0].mix(c[3], *k))?;
        }
        Ok(())
    }
    /// Windows, smoke and the light of the lighthouse on a layer that begins at `x`.
    fn life(&self, l: &Layer, x: f32, t: f32, tone: Color) -> Result<()> {
        let (p, v, u) = (&self.pen, &self.view, self.u);
        let glow = if v.red { rgb(0xff4020) } else { rgb(0xffb060) };
        for w in &l.lamps {
            let r = w.r.offset(x, 0.0);
            if r.right() < 0.0 || r.x > self.w {
                continue;
            }
            // Each one is on for some minutes and then off for some.
            let on = if w.steady || !v.moves { 1.0 } else { (((t / (90.0 + 160.0 * w.seed) + w.seed * 7.0) * TAU).sin() * 14.0 + 6.0).clamp(0.0, 1.0) };
            if on > 0.0 {
                p.bar(r, tone.mix(glow, if w.steady { 0.45 } else { 0.27 }).alpha(on))?;
            }
        }
        for (n, s) in l.smoke.iter().enumerate() {
            if s.X + x < -200.0 * u || s.X + x > self.w + 60.0 * u {
                continue;
            }
            for k in 0..7 {
                let a = (t / 9.0 + k as f32 / 7.0 + n as f32 * 0.37).fract();
                let (sx, sy) = (s.X + x + (a * 34.0 + (a * 5.0 + n as f32).sin() * 7.0 * a) * u, s.Y - a * 82.0 * u);
                p.disc(sx, sy, (4.0 + 11.0 * a) * u, tones(v)[0].mix(tones(v)[3], 0.5).alpha(0.5 * (1.0 - a) * (a * 8.0).min(1.0)))?;
            }
        }
        if let Some(b) = l.beam.filter(|_| v.part != Part::Day) {
            // Seen from the side: it gets longer and shorter as it turns.
            let turn = (t / 9.0 * TAU).cos();
            let (bx, long) = (b.X + x, turn * 430.0 * u);
            let c = tones(v)[3];
            for (k, a) in [(1.0, 0.16), (0.72, 0.2), (0.45, 0.26)] {
                p.poly(&[at(bx, b.Y - 2.0 * u), at(bx + long * k, b.Y - 20.0 * u * k), at(bx + long * k, b.Y + 22.0 * u * k), at(bx, b.Y + 2.0 * u)], c.alpha(a))?;
            }
            p.haze(bx, b.Y, 46.0 * u, 46.0 * u, glow.alpha(0.05 + 0.10 * (1.0 - turn.abs())))?;
        }
        Ok(())
    }
    /// The way of light on the sea.
    fn glints(&self, t: f32, c: [Color; 4]) -> Result<()> {
        let (p, v, u) = (&self.pen, &self.view, self.u);
        if matches!(v.sky, Sky::Clear | Sky::Partly) {
            let x = self.star().0 * self.w + (t / 190.0).sin() * 34.0 * u;
            let mut d = Dice::new(9);
            for k in 0..34 {
                let f = k as f32 / 34.0;
                let (y, side, long, seed) = ((0.70 + 0.29 * f) * self.h, d.of(-1.0, 1.0), d.of(14.0, 52.0) * (1.0 + 1.2 * f) * u, d.next());
                let shine = (0.5 + 0.5 * (t * (0.7 + seed) + seed * 40.0).sin()).powi(2);
                let q = (1.6 + 2.0 * f) * u;
                let cx = x + side * (16.0 + 70.0 * f) * u + (t * 0.6 + seed * 9.0).sin() * 5.0 * u;
                unsafe {
                    let b = p.brush(c[3].alpha(0.75 * shine * (1.0 - 0.4 * f)))?;
                    p.on.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: crate::canvas::edges(rect(cx - long / 2.0, y, long, q)), radiusX: q / 2.0, radiusY: q / 2.0 }, &b);
                }
            }
        }
        Ok(())
    }
    fn boat(&self, t: f32, c: [Color; 4]) -> Result<()> {
        let (p, u) = (&self.pen, self.u);
        let x = (0.42 * self.w + t * 2.4 * u).rem_euclid(self.w * 1.15) - 60.0 * u;
        let y = 0.715 * self.h + (t * 0.5).sin() * 2.0 * u;
        let hull = c[2];
        p.poly(&[at(x - 26.0 * u, y), at(x + 28.0 * u, y), at(x + 19.0 * u, y + 9.0 * u), at(x - 20.0 * u, y + 9.0 * u)], hull)?;
        p.poly(&[at(x + 1.0 * u, y - 3.0 * u), at(x + 1.0 * u, y - 60.0 * u), at(x + 25.0 * u, y - 3.0 * u)], c[0].mix(c[3], 0.75))?;
        p.poly(&[at(x - 2.0 * u, y - 3.0 * u), at(x - 2.0 * u, y - 52.0 * u), at(x - 20.0 * u, y - 3.0 * u)], c[0].mix(c[3], 0.4))
    }
    /// Rain, snow, lightning and fog before the land.
    fn falls(&self, t: f32, c: [Color; 4]) -> Result<()> {
        let (p, v, u) = (&self.pen, &self.view, self.u);
        let (top, high) = (0.26 * self.h, 0.76 * self.h);
        let mut d = Dice::new(11);
        let n = (230.0 * self.w / self.h / 6.3) as u32;
        match v.sky {
            Sky::Rain | Sky::Storm => {
                for _ in 0..n {
                    let (x, y, q, s) = (d.next(), d.next(), d.of(9.0, 20.0) * u, d.of(0.35, 0.95));
                    let y = (y * high + t * (330.0 + 170.0 * s) * u).rem_euclid(high);
                    let x = (x * self.w - y * 0.28).rem_euclid(self.w);
                    // They come out of the clouds one by one.
                    let k = (y / (0.12 * high)).min(1.0);
                    p.line(at(x, top + y), at(x - q * 0.28, top + y + q), 1.2 * u, c[1].mix(c[3], s).alpha(k))?;
                }
            }
            Sky::Snow => {
                for _ in 0..n {
                    let (x, y, q, s) = (d.next(), d.next(), d.of(1.1, 2.7) * u, d.next());
                    let y = (y * high + t * (24.0 + 26.0 * s) * u).rem_euclid(high);
                    let x = (x * self.w + (t * (0.4 + 0.5 * s) + s * 50.0).sin() * 14.0 * u - t * 6.0 * u).rem_euclid(self.w);
                    p.disc(x, top + y, q, c[0].mix(c[3], 0.7 + 0.3 * s).mix(Color::WHITE, 0.05 * s).alpha((y / (0.12 * high)).min(1.0)))?;
                }
            }
            Sky::Fog => {
                for i in 0..7 {
                    let (x, y, rx) = (d.next(), 0.30 + 0.105 * i as f32, d.of(0.32, 0.5) * self.w);
                    let x = (x * self.w + t * (4.0 + i as f32) * u * if i % 2 == 0 { 1.0 } else { -1.0 } + rx).rem_euclid(self.w + 2.0 * rx) - rx;
                    p.haze(x, y * self.h, rx, 0.13 * self.h, c[0].mix(c[3], 0.6).alpha(0.62))?;
                }
            }
            _ => {}
        }
        if v.sky == Sky::Storm {
            // Two short flashes, somewhere else every time.
            let (n, now) = ((t / 11.0).floor(), t % 11.0);
            let k = if !v.moves { 0.7 } else { [(4.0, 0.16), (4.24, 0.4)].iter().map(|(a, l)| if now >= *a && now < a + l { 1.0 - (now - a) / l } else { 0.0 }).fold(0.0, f32::max) };
            if k > 0.0 {
                let mut d = Dice::new(n as u32 + 31);
                let x = d.of(0.12, 0.88) * self.w;
                let tone = c[3].mix(if v.red { rgb(0xff5030) } else { rgb(0xa8b4e0) }, 0.42);
                p.haze(x, top, 330.0 * u, 95.0 * u, tone.alpha(0.42 * k))?;
                let (mut a, mut y) = (x, top - 4.0 * u);
                while y < 0.62 * self.h {
                    let (b, z) = (a + d.of(-20.0, 18.0) * u, y + d.of(16.0, 30.0) * u);
                    p.line(at(a, y), at(b, z), 2.6 * u, tone.alpha(k))?;
                    (a, y) = (b, z);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_hour_has_its_part() {
        assert_eq!(part((-20.0, 14.0), 2), Part::Night);
        assert_eq!(part((3.0, 14.0), 8), Part::Morning);
        assert_eq!(part((13.0, 14.0), 12), Part::Day);
        assert_eq!(part((3.0, 14.0), 15), Part::Evening);
        assert_eq!(part((-3.0, 60.0), 22), Part::Evening);
        // Where the sun hardly rises there is a day all the same.
        assert_eq!(part((3.0, 4.0), 12), Part::Day);
    }
    #[test]
    fn another_one_every_time() {
        for last in 0..ALL.len() {
            let v: std::collections::HashSet<_> = (0..40).map(|c| next(last, c)).collect();
            assert!(v.len() == ALL.len() - 1 && !v.contains(&last));
        }
        for _ in 0..30 {
            let one = chosen(Vista::Any);
            assert!(one != Vista::Any && chosen(Vista::Any) == one);
            shuffle();
            assert_ne!(chosen(Vista::Any), one);
        }
        assert_eq!(chosen(Vista::City), Vista::City);
    }
}
