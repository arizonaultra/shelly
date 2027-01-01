//! Folders that open and close within a list: what was inside slides out from under them, and their
//! arrows turn. Only the drawing knows of this; the rows are where they belong from the start.
use super::view::ROW;
use std::collections::{HashMap, HashSet};

/// Seconds.
const SLIDE: f32 = 0.17;
const TURN: f32 = 0.12;

struct Fold {
    open: bool,
    /// How far things move, as soon as that is known: a folder may have to be read first.
    by: Option<f32>,
    left: f32,
}
/// The ones of one list.
#[derive(Default)]
pub struct Folds {
    /// How high a row is, if not as usual.
    pub row: Option<f32>,
    slides: HashMap<String, Fold>,
    turns: HashMap<String, f32>,
}
/// What moves in a list: the row of the folder, the last one in it, and how far below its place things are.
#[derive(Default)]
pub struct Shifts(Vec<(usize, usize, f32)>, f32);

fn ease(left: f32) -> f32 {
    left.clamp(0.0, 1.0).powi(3)
}
/// How many rows are inside of row `i`.
fn within(depths: &[usize], i: usize) -> usize {
    depths[i + 1..].iter().take_while(|d| **d > depths[i]).count()
}

impl Folds {
    fn row(&self) -> f32 {
        self.row.unwrap_or(ROW)
    }
    pub fn turn(&mut self, path: &str) {
        // Turned back half way, it goes on from there.
        let left = self.turns.get(path).map_or(1.0, |l| 1.0 - l);
        self.turns.insert(path.into(), left);
    }
    pub fn open(&mut self, path: &str) {
        self.slides.insert(path.into(), Fold { open: true, by: None, left: 1.0 });
    }
    /// Before the rows go away. `rows` are the paths and depths as they still are.
    pub fn close(&mut self, path: &str, rows: &[(&str, usize)], most: f32) {
        let Some(i) = rows.iter().position(|r| r.0 == path) else { return };
        let depths: Vec<_> = rows.iter().map(|r| r.1).collect();
        let by = (within(&depths, i) as f32 * self.row()).min(most);
        self.slides.insert(path.into(), Fold { open: false, by: Some(by), left: 1.0 });
    }
    /// There are new rows. `known`: has the folder been read?
    pub fn settle(&mut self, rows: &[(&str, usize)], most: f32, known: impl Fn(&str) -> bool) {
        if self.slides.is_empty() {
            return;
        }
        let row = self.row();
        let at: HashMap<&str, usize> = rows.iter().enumerate().map(|(i, r)| (r.0, i)).collect();
        let depths: Vec<_> = rows.iter().map(|r| r.1).collect();
        self.slides.retain(|p, f| {
            let Some(&i) = at.get(p.as_str()) else { return false };
            if f.by.is_none() {
                let n = within(&depths, i);
                if n > 0 || known(p) {
                    f.by = Some((n as f32 * row).min(most));
                }
            }
            true
        });
    }
    pub fn moving(&self) -> bool {
        !self.turns.is_empty() || self.slides.values().any(|f| f.by.is_some())
    }
    /// Something was opened or closed, though its folder may not have been read yet.
    pub fn busy(&self) -> bool {
        !self.slides.is_empty()
    }
    pub fn step(&mut self, dt: f32) {
        self.turns.retain(|_, l| {
            *l -= dt / TURN;
            *l > 0.0
        });
        self.slides.retain(|_, f| {
            if f.by.is_some() {
                f.left -= dt / SLIDE;
            }
            f.left > 0.0
        });
    }
    /// The angle of an arrow, from 0 (closed) to 90 degrees.
    pub fn angle(&self, path: &str, open: bool) -> f32 {
        let left = self.turns.get(path).map_or(0.0, |l| ease(*l));
        90.0 * if open { 1.0 - left } else { left }
    }
    pub fn shifts(&self, rows: &[(&str, usize)]) -> Shifts {
        if !self.slides.values().any(|f| f.by.is_some()) {
            return Shifts::default();
        }
        let depths: Vec<_> = rows.iter().map(|r| r.1).collect();
        let one = |(i, r): (usize, &(&str, usize))| {
            let f = self.slides.get(r.0)?;
            let by = f.by? * ease(f.left);
            Some(if f.open { (i, i + within(&depths, i), -by) } else { (i, i, by) })
        };
        Shifts(rows.iter().enumerate().filter_map(one).collect(), self.row())
    }
}
impl Shifts {
    /// How far below its place a row is.
    pub fn of(&self, i: usize) -> f32 {
        self.0.iter().take_while(|s| s.0 < i).map(|s| s.2).sum()
    }
    /// The folder a row is just coming out of: nothing of it is seen above the end of that one.
    pub fn under(&self, i: usize) -> Option<usize> {
        self.0.iter().filter(|s| s.0 < i && i <= s.1).map(|s| s.0).max()
    }
    /// The rows that may be seen, given those that would be if nothing moved.
    pub fn seen(&self, from: usize, to: usize, count: usize) -> (usize, usize) {
        let rows = |up: bool| (self.0.iter().map(|s| if up { -s.2 } else { s.2 }).filter(|s| *s > 0.0).sum::<f32>() / self.1.max(1.0)).ceil() as usize;
        (from.saturating_sub(rows(false)), (to + rows(true)).min(count))
    }
}

/// Arrows the pointer goes over with the button down. All of them do what the first one does, but
/// only in the end: if the rows moved at once, they would run away from the pointer.
pub struct Sweep {
    /// One of the lists, or the tree.
    pub pane: Option<usize>,
    pub from: String,
    pub open: bool,
    pub paths: HashSet<String>,
}
impl Sweep {
    /// The pointer is at row `to` now. `rows`: paths, and whether they are open, if they can be. Returns
    /// the ones that are different from before.
    pub fn reach(&mut self, to: usize, rows: &[(&str, Option<bool>)]) -> Vec<String> {
        let Some(from) = rows.iter().position(|r| r.0 == self.from) else { return vec![] };
        let to = to.min(rows.len() - 1);
        let new: HashSet<String> = rows[from.min(to)..=from.max(to)].iter().filter(|r| r.1 == Some(!self.open)).map(|r| r.0.to_string()).collect();
        let changed = new.symmetric_difference(&self.paths).cloned().collect();
        self.paths = new;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROWS: [(&str, usize); 6] = [("a", 0), ("a1", 1), ("a2", 1), ("b", 0), ("b1", 1), ("c", 0)];

    #[test]
    fn what_opens_slides_out() {
        let mut f = Folds::default();
        f.open("a");
        // Nothing moves until the folder is read.
        f.settle(&[("a", 0), ("b", 0)], 1000.0, |_| false);
        assert!(!f.moving() && f.shifts(&ROWS).0.is_empty());
        f.settle(&ROWS, 1000.0, |_| true);
        let s = f.shifts(&ROWS);
        assert_eq!((s.of(0), s.of(1), s.of(5)), (0.0, -2.0 * ROW, -2.0 * ROW));
        assert_eq!((s.under(0), s.under(2), s.under(3)), (None, Some(0), None));
        assert_eq!(s.seen(1, 3, 6), (1, 5));
        for _ in 0..30 {
            f.step(0.016);
        }
        assert!(!f.moving());
        assert_eq!(f.shifts(&ROWS).of(5), 0.0);
    }
    #[test]
    fn what_closes_pulls_the_rest_up() {
        let mut f = Folds::default();
        f.close("a", &ROWS, 1000.0);
        let after = [("a", 0), ("b", 0), ("b1", 1), ("c", 0)];
        f.settle(&after, 1000.0, |_| true);
        let s = f.shifts(&after);
        assert_eq!((s.of(0), s.of(1), s.under(1)), (0.0, 2.0 * ROW, None));
        assert_eq!(s.seen(3, 4, 4), (1, 4));
    }
    #[test]
    fn an_empty_or_vanished_folder_ends() {
        let mut f = Folds::default();
        f.open("c");
        f.open("gone");
        f.settle(&ROWS, 1000.0, |_| true);
        assert_eq!(f.slides.len(), 1);
        (0..30).for_each(|_| f.step(0.016));
        assert!(f.slides.is_empty());
    }
    #[test]
    fn sweeping_goes_there_and_back() {
        let rows = [("a", Some(false)), ("b", Some(true)), ("f.txt", None), ("c", Some(false)), ("d", Some(false))];
        let mut s = Sweep { pane: Some(0), from: "a".into(), open: true, paths: HashSet::new() };
        assert_eq!(s.reach(0, &rows), ["a"]);
        // However fast it went, none is left out; an open one and a file stay as they are.
        assert_eq!(s.reach(99, &rows).len(), 2);
        assert_eq!(s.paths.len(), 3);
        assert_eq!(s.reach(3, &rows), ["d"]);
        assert_eq!(s.paths.len(), 2);
    }
}
