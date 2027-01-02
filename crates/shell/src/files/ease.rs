//! Small movements of the window: what the pointer is on lights up and goes out again, a folder that
//! was just opened settles into its place, and the parts of the window slide in and out.
use super::Hit;

/// Seconds.
const GLOW: f32 = 0.11;
const SETTLE: f32 = 0.14;
const SLIDE: f32 = 0.16;
const LIGHT: f32 = 0.18;

fn out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[derive(Default)]
pub struct Ease {
    /// How bright things are that are on their way up or down.
    glows: Vec<(Hit, f32)>,
    /// How far the lists still are from their place, from 1 to 0.
    fresh: [f32; 2],
    /// How far a part of the window has come: the tree, the second list, the preview.
    slides: [Option<f32>; 3],
    /// Pictures that have just come, and how much of them is there.
    born: Vec<(String, f32)>,
}

impl Ease {
    pub fn hover(&mut self, old: Option<&Hit>, new: Option<&Hit>) {
        for (h, from) in [(old, 1.0), (new, 0.0)] {
            if let Some(h) = h.filter(|h| !self.glows.iter().any(|g| &g.0 == *h)) {
                self.glows.push((h.clone(), from));
            }
        }
    }
    /// How bright something is, from 0 to 1.
    pub fn glow(&self, h: &Hit, over: bool) -> f32 {
        self.glows.iter().find(|g| &g.0 == h).map_or(if over { 1.0 } else { 0.0 }, |g| g.1)
    }
    pub fn has(&self, h: &Hit) -> bool {
        self.glows.iter().any(|g| &g.0 == h)
    }
    pub fn settle(&mut self, n: usize) {
        self.fresh[n] = 1.0;
        // The lines are other ones now.
        self.glows.retain(|g| !matches!(g.0, Hit::Row(..) | Hit::Arrow(..) | Hit::Group(..)));
    }
    pub fn fresh(&self, n: usize) -> f32 {
        self.fresh[n].powi(3)
    }
    pub fn slide(&mut self, part: usize) {
        // Turned back half way, it goes on from there.
        self.slides[part] = Some(self.slides[part].map_or(0.0, |t| 1.0 - t));
    }
    /// How much of a part is there. It stays in the window until it is gone.
    pub fn share(&self, part: usize, on: bool) -> f32 {
        let t = self.slides[part].unwrap_or(1.0);
        if on {
            out(t)
        } else {
            1.0 - out(t)
        }
    }
    pub fn sliding(&self) -> bool {
        self.slides.iter().any(|s| s.is_some())
    }
    pub fn born(&mut self, picture: &str) {
        self.born.push((picture.into(), 0.0));
    }
    pub fn seen(&self, picture: &str) -> f32 {
        self.born.iter().find(|b| b.0 == picture).map_or(1.0, |b| out(b.1))
    }
    /// Whether one of them is in the preview.
    pub fn lights(&self) -> bool {
        self.born.iter().any(|b| b.0.starts_with("v:"))
    }
    pub fn glowing(&self) -> bool {
        !self.glows.is_empty()
    }
    /// The lists take their places, or pictures come up in them.
    pub fn settling(&self) -> bool {
        !self.born.is_empty() || self.fresh.iter().any(|f| *f > 0.0)
    }
    pub fn moving(&self) -> bool {
        self.glowing() || self.sliding() || !self.born.is_empty() || self.fresh.iter().any(|f| *f > 0.0)
    }
    pub fn step(&mut self, dt: f32, hover: Option<&Hit>) {
        self.glows.retain_mut(|g| {
            let up = Some(&g.0) == hover;
            g.1 += if up { dt } else { -dt } / GLOW;
            if up {
                g.1 < 1.0
            } else {
                g.1 > 0.0
            }
        });
        self.fresh.iter_mut().for_each(|f| *f = (*f - dt / SETTLE).max(0.0));
        self.born.retain_mut(|b| {
            b.1 += dt / LIGHT;
            b.1 < 1.0
        });
        for s in &mut self.slides {
            *s = s.map(|t| t + dt / SLIDE).filter(|t| *t < 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn everything_comes_to_rest() {
        let mut e = Ease::default();
        let (a, b) = (Hit::Row(0, 1), Hit::Row(0, 2));
        assert!(!e.moving() && e.glow(&a, true) == 1.0 && e.share(0, false) == 0.0);
        e.hover(Some(&a), Some(&b));
        e.slide(0);
        e.settle(1);
        e.born("v:1");
        assert!(e.lights() && e.seen("v:1") == 0.0 && e.seen("v:2") == 1.0);
        e.hover(Some(&a), Some(&b));
        e.step(0.05, Some(&b));
        assert!(e.glow(&b, true) < 1.0 && e.glow(&a, false) > 0.0);
        assert!(e.share(0, true) > 0.0 && e.share(0, true) < 1.0 && e.fresh(1) > 0.0);
        for _ in 0..20 {
            e.step(0.05, Some(&b));
        }
        assert!(!e.moving() && e.glow(&b, true) == 1.0 && e.glow(&a, false) == 0.0 && e.share(0, true) == 1.0);
    }
    #[test]
    fn a_part_turns_back_where_it_is() {
        let mut e = Ease::default();
        e.slide(2);
        e.step(0.04, None);
        e.slide(2);
        assert!(e.sliding() && e.share(2, false) < 1.0);
    }
}
