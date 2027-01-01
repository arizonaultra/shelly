//! Rows that find a new place because the list was sorted, narrowed down, or has more or less in it:
//! they glide there, and what was not in sight before comes up. Only the drawing knows of this.
use smooth_core::Rect;
use std::collections::HashMap;

/// Seconds.
const TIME: f32 = 0.16;
/// Nothing comes from further away than this, however long the list is.
const FAR: f32 = 130.0;

#[derive(Default)]
pub struct Flow {
    /// What was in sight the last time, and where in the list.
    was: HashMap<String, (f32, f32)>,
    /// The number of the list that was, and how wide it was.
    of: (u64, f32),
    /// How far things have yet to go; nothing for what has just come.
    from: HashMap<String, Option<(f32, f32)>>,
    left: f32,
}
impl Flow {
    pub fn moving(&self) -> bool {
        self.left > 0.0
    }
    pub fn step(&mut self, dt: f32) {
        self.left = (self.left - dt / TIME).max(0.0);
        if self.left == 0.0 {
            self.from.clear();
        }
    }
    fn rest(&self) -> f32 {
        self.left.powi(3)
    }
    /// Remember what is in sight. Returns whether it is another list than the one before.
    pub fn see(&mut self, of: (u64, f32), rows: impl Iterator<Item = (String, Rect)>, glide: bool) {
        let now: HashMap<String, (f32, f32)> = rows.map(|(p, r)| (p, (r.x, r.y))).collect();
        if glide && self.of.0 != of.0 && self.of.1 == of.1 && !self.was.is_empty() {
            let mut from = HashMap::new();
            for (p, (x, y)) in &now {
                match self.was.get(p) {
                    Some((a, b)) => {
                        // Whatever is still on its way goes on from where it is.
                        let o = self.offset(p);
                        let d = ((a + o.0 - x).clamp(-FAR, FAR), (b + o.1 - y).clamp(-FAR, FAR));
                        if d.0.abs() + d.1.abs() > 0.5 {
                            from.insert(p.clone(), Some(d));
                        }
                    }
                    None => {
                        from.insert(p.clone(), None);
                    }
                }
            }
            if !from.is_empty() {
                (self.from, self.left) = (from, 1.0);
            }
        } else if self.of.0 != of.0 || self.of.1 != of.1 {
            self.from.clear();
            self.left = 0.0;
        }
        (self.was, self.of) = (now, of);
    }
    /// How far a row is from its place.
    pub fn offset(&self, path: &str) -> (f32, f32) {
        let k = self.rest();
        self.from.get(path).copied().flatten().map_or((0.0, 0.0), |d| (d.0 * k, d.1 * k))
    }
    /// How much of a row is there.
    pub fn part(&self, path: &str) -> f32 {
        match self.from.get(path) {
            Some(None) => 1.0 - self.rest(),
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::rect;
    fn list(v: &[(&str, f32)]) -> Vec<(String, Rect)> {
        v.iter().map(|(p, y)| (p.to_string(), rect(6.0, *y, 100.0, 28.0))).collect()
    }
    #[test]
    fn what_was_there_glides_and_what_is_new_comes_up() {
        let mut f = Flow::default();
        f.see((1, 300.0), list(&[("a", 0.0), ("b", 28.0)]).into_iter(), true);
        assert!(!f.moving());
        f.see((2, 300.0), list(&[("b", 0.0), ("c", 28.0), ("a", 5000.0)]).into_iter(), true);
        assert!(f.moving() && f.offset("b") == (0.0, 28.0) && f.offset("a").1 == -FAR);
        assert!(f.part("b") == 1.0 && f.part("c") == 0.0);
        f.step(TIME / 2.0);
        // Turned back on the way, it goes on from there.
        let on = f.offset("b").1;
        f.see((3, 300.0), list(&[("a", 0.0), ("b", 28.0)]).into_iter(), true);
        assert!((f.offset("b").1 - (on - 28.0)).abs() < 0.01);
        (0..20).for_each(|_| f.step(0.016));
        assert!(!f.moving() && f.offset("b") == (0.0, 0.0) && f.part("c") == 1.0);
    }
    #[test]
    fn scrolling_and_another_width_move_nothing() {
        let mut f = Flow::default();
        f.see((1, 300.0), list(&[("a", 0.0)]).into_iter(), true);
        f.see((1, 300.0), list(&[("b", 28.0)]).into_iter(), true);
        assert!(!f.moving());
        f.see((2, 500.0), list(&[("a", 0.0)]).into_iter(), true);
        assert!(!f.moving());
    }
}
