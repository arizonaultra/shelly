//! Colours: the accent taken from the wallpaper and the palettes built from it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub const fn rgb(hex: u32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a: 1.0 }
}

impl Color {
    pub const WHITE: Color = rgb(0xffffff);
    pub const BLACK: Color = rgb(0);
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Color { r: m(self.r, o.r), g: m(self.g, o.g), b: m(self.b, o.b), a: m(self.a, o.a) }
    }
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    pub fn hsl(self) -> (f32, f32, f32) {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let (l, d) = ((mx + mn) / 2.0, mx - mn);
        if d < 1e-5 {
            return (0.0, 0.0, l);
        }
        let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        (h * 60.0, s.min(1.0), l)
    }
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Color {
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let hp = h.rem_euclid(360.0) / 60.0;
        let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
        let (r, g, b) = match hp as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = l - c / 2.0;
        Color { r: r + m, g: g + m, b: b + m, a: 1.0 }
    }
    pub fn hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", q(self.r), q(self.g), q(self.b))
    }
    pub fn parse(s: &str) -> Option<Color> {
        let h = s.trim().trim_start_matches('#');
        (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok()).flatten().map(rgb)
    }
}

/// The hue covering the most of an image, weighted towards colours that read as colours.
/// `None` for a grey image.
pub fn accent(rgba: &[u8]) -> Option<Color> {
    let mut w = [0f32; 36];
    let mut sum = [(0f32, 0f32, 0f32); 36];
    let mut n = 0f32;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 128) {
        let c = Color { r: p[0] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[2] as f32 / 255.0, a: 1.0 };
        let (h, s, l) = c.hsl();
        n += 1.0;
        let k = s * (1.0 - (2.0 * l - 1.0).abs()).powf(0.7);
        if k < 0.06 {
            continue;
        }
        let i = (h / 10.0) as usize % 36;
        w[i] += k;
        sum[i].0 += c.r * k;
        sum[i].1 += c.g * k;
        sum[i].2 += c.b * k;
    }
    let smooth = |i: usize| w[i] + 0.6 * (w[(i + 1) % 36] + w[(i + 35) % 36]);
    let i = (0..36).max_by(|&a, &b| smooth(a).total_cmp(&smooth(b)))?;
    if w[i] < n * 0.004 || w[i] == 0.0 {
        return None;
    }
    let c = Color { r: sum[i].0 / w[i], g: sum[i].1 / w[i], b: sum[i].2 / w[i], a: 1.0 };
    Some(vivid(c))
}

/// Same hue, in the range where it works as an accent on dark and light glass.
pub fn vivid(c: Color) -> Color {
    let (h, s, l) = c.hsl();
    let mut out = Color::from_hsl(h, s.clamp(0.55, 0.85), l.clamp(0.58, 0.68));
    // Blues and violets look darker than their lightness says.
    for _ in 0..8 {
        if out.contrast(rgb(0x131318)) >= 5.0 {
            break;
        }
        out = out.mix(Color::WHITE, 0.08);
    }
    out
}

/// The three parts of the mark, clockwise from the top right: the accent, a deeper one, a paler one.
pub fn trio(accent: Color) -> [Color; 3] {
    let (h, s, l) = accent.hsl();
    if l > 0.86 {
        // Nothing is paler than white.
        return [accent.mix(Color::BLACK, 0.18), accent.mix(Color::BLACK, 0.38), accent];
    }
    [accent, Color::from_hsl(h, (s * 1.08).min(1.0), l - 0.11), accent.mix(Color::WHITE, 0.45)]
}
/// The mark of the app is a ring of three arcs: its radius and thickness in parts of its size, and
/// where each arc begins and ends, in turns from twelve o'clock.
pub const RING: (f32, f32) = (0.413, 0.173);
pub fn arcs() -> [(f32, f32); 3] {
    [0.0, 1.0, 2.0].map(|n| ((n + 0.113) / 3.0, (n + 0.887) / 3.0))
}

/// A colour that stands out next to this accent, and never one that could pass for it.
pub fn beside(accent: Color, dark: bool) -> Color {
    let (h, s, _) = accent.hsl();
    let hue = match h {
        _ if s < 0.08 => 205.0,
        h if (70.0..165.0).contains(&h) => 285.0,
        h if (165.0..230.0).contains(&h) => 28.0,
        h if (230.0..330.0).contains(&h) => 172.0,
        _ => 205.0,
    };
    let mut c = Color::from_hsl(hue, 0.72, 0.64);
    while !dark && c.contrast(Color::WHITE) < 4.5 {
        c = c.mix(Color::BLACK, 0.06);
    }
    c
}

/// The accents to choose from, in two rows: first what is quiet, then once around the circle.
pub const ACCENTS: [&str; 17] =
    ["#ffffff", "#b4bac6", "#e8d5b5", "#38bdf8", "#7aa2f7", "#818cf8", "#a78bfa", "#c084fc", "#e879f9", "#f472b6", "#fb7185", "#ff5f57", "#fb923c", "#facc15", "#a3e635", "#4ade80", "#2dd4bf"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub card: Color,
    /// Buttons and the empty part of sliders, rings and switches.
    pub track: Color,
    /// What fields and pickers sit in, and what lies on top there: the chosen item.
    pub well: Color,
    pub raised: Color,
    /// Under the pointer.
    pub glow: Color,
    pub line: Color,
    pub accent: Color,
    pub on_accent: Color,
    /// Glass tint, top and bottom.
    pub tint: (Color, Color),
    /// The opaque fallback when Windows' transparency effects are off.
    pub solid: Color,
    pub rim: Color,
    pub good: Color,
    pub warn: Color,
    pub bad: Color,
}

impl Palette {
    /// White or grey was chosen, so only brightness can tell things apart.
    pub fn colourless(&self) -> bool {
        self.accent.hsl().1 < 0.12
    }
    /// Glass of a colour of its own. Without one it has a touch of the accent.
    pub fn coated(mut self, coat: Option<Color>) -> Self {
        let Some((h, s, _)) = coat.map(|c| c.hsl()) else { return self };
        let hue = |sat: f32, l: f32| Color::from_hsl(h, if s < 0.08 { 0.0 } else { sat }, l);
        // From rose to yellow the dark is soon brown like mud or red like wine. Dusty and a little lighter it is calm.
        let far = (h - 20.0).abs();
        let w = ((1.0 - far.min(360.0 - far) / 65.0) * 1.6).clamp(0.0, 1.0);
        let soft = |s: f32, l: f32| hue(s * (1.0 - 0.55 * w), l + 0.025 * w);
        let [a, b, c] = if self.dark { [soft(0.55, 0.125), soft(0.58, 0.09), soft(0.46, 0.13)] } else { [hue(0.6, 0.94), hue(0.55, 0.885), hue(0.5, 0.94)] };
        self.tint = (a.alpha(self.tint.0.a), b.alpha(self.tint.1.a));
        self.solid = c;
        self
    }
    /// Glass in the light of the hour: towards 1 a little warmer, towards -1 a little cooler.
    pub fn daylight(mut self, k: f32) -> Self {
        let to = match (k > 0.0, self.dark) {
            (true, true) => rgb(0x7a3a14),
            (true, false) => rgb(0xffcf96),
            (false, true) => rgb(0x164a86),
            (false, false) => rgb(0xb8d8ff),
        };
        for c in [&mut self.tint.0, &mut self.tint.1, &mut self.solid] {
            *c = c.mix(to.alpha(c.a), 0.17 * k.abs().min(1.0));
        }
        self
    }
    /// For the evening: less blue, and darker.
    pub fn warm(mut self) -> Self {
        let t = |c: Color, to: Color, k: f32| c.mix(to.alpha(c.a), k);
        self.accent = t(self.accent, rgb(0xff9d4d), 0.28);
        let (ground, ink) = if self.dark { (rgb(0x120a04), rgb(0xffd9ae)) } else { (rgb(0xf3dcbd), rgb(0x2a1a0c)) };
        while !self.dark && self.accent.contrast(Color::WHITE) < 4.5 {
            self.accent = self.accent.mix(Color::BLACK, 0.06);
        }
        self.on_accent = if self.accent.contrast(rgb(0x101014)) >= self.accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
        for c in [&mut self.tint.0, &mut self.tint.1, &mut self.solid] {
            *c = t(*c, ground, 0.55);
        }
        for c in [&mut self.text, &mut self.dim, &mut self.faint] {
            *c = t(*c, ink, 0.6);
            c.a *= if self.dark { 0.92 } else { 1.0 };
        }
        self
    }
    pub fn new(dark: bool, accent: Color, strength: f32) -> Self {
        let (h, s, _) = accent.hsl();
        // White and grey have no hue to give to the glass.
        let hue = |sat: f32, l: f32| Color::from_hsl(h, if s < 0.08 { 0.0 } else { sat }, l);
        let strength = strength.clamp(0.3, 0.95);
        let on_accent = if accent.contrast(rgb(0x101014)) >= accent.contrast(Color::WHITE) { rgb(0x101014) } else { Color::WHITE };
        if dark {
            let base = hue(0.16, 0.075);
            let deep = hue(0.20, 0.055);
            Self {
                dark,
                text: rgb(0xf6f6f8),
                dim: Color::WHITE.alpha(0.66),
                faint: Color::WHITE.alpha(0.42),
                card: Color::WHITE.alpha(0.065),
                track: Color::WHITE.alpha(0.12),
                well: Color::WHITE.alpha(0.065),
                raised: Color::WHITE.alpha(0.17),
                glow: Color::WHITE.alpha(0.065),
                line: Color::WHITE.alpha(0.09),
                accent,
                on_accent,
                tint: (base.alpha(strength), deep.alpha((strength + 0.08).min(0.97))),
                solid: hue(0.10, 0.09),
                rim: Color::WHITE.alpha(0.16),
                good: rgb(0x4ade80),
                warn: rgb(0xfbbf24),
                bad: rgb(0xf87171),
            }
        } else {
            // White glass needs more body than black, or a dark wallpaper makes it look dirty.
            let strength = 1.0 - (1.0 - strength) * 0.62;
            let base = hue(0.30, 0.97);
            let mut accent = accent;
            while accent.contrast(Color::WHITE) < 4.5 {
                accent = accent.mix(Color::BLACK, 0.06);
            }
            Self {
                dark,
                text: rgb(0x16161a),
                dim: Color::BLACK.alpha(0.62),
                faint: Color::BLACK.alpha(0.44),
                card: Color::WHITE.alpha(0.46),
                track: Color::BLACK.alpha(0.08),
                well: Color::BLACK.alpha(0.055),
                raised: Color::WHITE.alpha(0.88),
                glow: Color::BLACK.alpha(0.045),
                line: Color::BLACK.alpha(0.08),
                accent,
                on_accent: Color::WHITE,
                tint: (base.alpha(strength), base.mix(hue(0.35, 0.9), 0.6).alpha((strength + 0.06).min(0.97))),
                solid: hue(0.16, 0.95),
                rim: Color::WHITE.alpha(0.7),
                good: rgb(0x16a34a),
                warn: rgb(0xb45309),
                bad: rgb(0xdc2626),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hsl_round_trip() {
        for c in [0x336699, 0xffcc00, 0x10ff80, 0x7f7f7f, 0xd76689] {
            let (h, s, l) = rgb(c).hsl();
            assert_eq!(Color::from_hsl(h, s, l).hex(), rgb(c).hex());
        }
    }
    #[test]
    fn accent_follows_the_image() {
        let img = |hex: u32, n: usize| [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255].repeat(n);
        let mut px = img(0x808080, 600);
        px.extend(img(0xd05070, 300));
        px.extend(img(0x3060c0, 100));
        let (h, ..) = accent(&px).unwrap().hsl();
        assert!(!(20.0..=330.0).contains(&h), "{h}");
        assert_eq!(accent(&img(0x404040, 100)), None);
        assert_eq!(accent(&[]), None);
    }
    #[test]
    fn text_is_readable_on_every_accent() {
        for h in (0..360).step_by(15) {
            for dark in [true, false] {
                let p = Palette::new(dark, vivid(Color::from_hsl(h as f32, 0.9, 0.4)), 0.7);
                assert!(p.text.contrast(p.solid) > 7.0);
                assert!(p.on_accent.contrast(p.accent) > 3.0, "hue {h} dark {dark}: {}", p.on_accent.contrast(p.accent));
            }
        }
    }
    #[test]
    fn every_offered_accent_works() {
        for hex in ACCENTS {
            for dark in [true, false] {
                let p = Palette::new(dark, Color::parse(hex).unwrap(), 0.7);
                assert!(p.on_accent.contrast(p.accent) > 3.0 && p.accent.contrast(p.solid) > 3.0, "{hex} dark {dark}");
            }
        }
        for (hex, dark) in ACCENTS.iter().flat_map(|h| [(h, true), (h, false)]) {
            let p = Palette::new(dark, Color::parse(hex).unwrap(), 0.7);
            let b = beside(p.accent, dark);
            let far = (b.hsl().0 - p.accent.hsl().0).abs();
            assert!(b.contrast(p.solid) > 3.0, "{hex} dark {dark}");
            assert!(p.accent.hsl().1 < 0.08 || far.min(360.0 - far) > 60.0, "{hex} dark {dark}: {far}");
        }
        // Glass of its own colour has that one, whatever the accent is, and words on it can be read.
        for (dark, hex) in [true, false].into_iter().flat_map(|d| ["#3b82f6", "#ebcb8b", "#f0a881", "#f2a0ae", "#10b981", "#8a8a92"].map(|h| (d, h))) {
            let coat = Color::parse(hex).unwrap();
            let p = Palette::new(dark, Color::parse("#c084fc").unwrap(), 0.7).coated(Some(coat));
            assert!(p.text.contrast(p.solid) > 11.0, "{hex} dark {dark}: {}", p.text.contrast(p.solid));
            let far = (p.solid.hsl().0 - coat.hsl().0).abs();
            assert!(p.solid.hsl().1 < 0.01 || far.min(360.0 - far) < 12.0, "{hex} dark {dark}: {far}");
        }
        // White leaves the glass without a colour.
        let p = Palette::new(true, Color::WHITE, 0.7);
        assert!(p.solid.hsl().1 < 0.01 && p.tint.0.hsl().1 < 0.01 && p.tint.1.hsl().1 < 0.01);
    }
}
