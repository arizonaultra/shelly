//! Tabs that come and go: a new one grows out of its place and a closed one shrinks away, while the
//! others make room. Only the drawing knows of this; the tabs themselves are there or gone at once.
use super::{Pane, Tab};

/// Seconds.
const TIME: f32 = 0.18;

/// A closed tab that is still shrinking.
pub struct Gone {
    /// The tab it stands before.
    at: usize,
    pub name: String,
    pub on: bool,
    left: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slot {
    Tab(usize),
    Gone(usize),
}
/// A place in the row: what is there, from where, how wide, and how much of it is there.
pub struct Place {
    pub slot: Slot,
    pub x: f32,
    pub w: f32,
    pub part: f32,
}

impl Pane {
    pub fn insert(&mut self, at: usize, tab: Tab, still: bool) {
        self.gone.iter_mut().filter(|g| g.at >= at).for_each(|g| g.at += 1);
        self.tabs.insert(at, Tab { fresh: if still { 0.0 } else { 1.0 }, ..tab });
    }
    /// The name is what the shrinking tab still says; none when nothing is to move.
    pub fn remove(&mut self, at: usize, name: Option<String>) -> Tab {
        let tab = self.tabs.remove(at);
        self.gone.iter_mut().filter(|g| g.at > at).for_each(|g| g.at -= 1);
        if let Some(name) = name {
            // One that had not grown yet shrinks from where it was.
            let left = (1.0 - tab.fresh.powi(3)).cbrt();
            self.gone.push(Gone { at, name, on: at == self.active, left });
        }
        tab
    }
    pub fn moving(&self) -> bool {
        !self.gone.is_empty() || self.tabs.iter().any(|t| t.fresh > 0.0)
    }
    pub fn step(&mut self, dt: f32) {
        self.tabs.iter_mut().for_each(|t| t.fresh = (t.fresh - dt / TIME).max(0.0));
        self.gone.iter_mut().for_each(|g| g.left -= dt / TIME);
        self.gone.retain(|g| g.left > 0.0);
    }
    /// The tabs share the room there is. Also where the row ends.
    pub fn places(&self, room: f32) -> (Vec<Place>, f32) {
        let mut v: Vec<(Slot, f32)> = vec![];
        for k in 0..=self.tabs.len() {
            v.extend(self.gone.iter().enumerate().filter(|g| g.1.at == k).map(|(i, g)| (Slot::Gone(i), g.left.powi(3))));
            if let Some(t) = self.tabs.get(k) {
                v.push((Slot::Tab(k), 1.0 - t.fresh.powi(3)));
            }
        }
        let all: f32 = v.iter().map(|p| p.1).sum();
        let full = (room / all.max(1.0)).clamp(28.0, 190.0);
        let mut x = 0.0;
        let places = v
            .into_iter()
            .map(|(slot, part)| {
                let p = Place { slot, x, w: full * part, part };
                x += p.w;
                p
            })
            .collect();
        (places, x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pane(n: usize) -> Pane {
        Pane { tabs: (0..n).map(|_| Tab::at("C:\\")).collect(), ..Default::default() }
    }
    #[test]
    fn a_new_tab_grows_and_pushes_the_rest() {
        let mut p = pane(2);
        p.insert(1, Tab::at("D:\\"), false);
        let (v, end) = p.places(1000.0);
        assert_eq!((v[1].w, v[2].x, end), (0.0, 190.0, 380.0));
        p.step(TIME / 2.0);
        let (v, end) = p.places(1000.0);
        assert!(v[1].w > 95.0 && v[1].w < 190.0 && v[2].x == 190.0 + v[1].w && end < 570.0);
        p.step(TIME);
        assert!(!p.moving());
        assert_eq!(p.places(1000.0).1, 570.0);
    }
    #[test]
    fn a_closed_tab_shrinks_where_it_was() {
        let mut p = pane(3);
        p.remove(1, Some("x".into()));
        let (v, end) = p.places(1000.0);
        assert_eq!(v.iter().map(|p| p.slot).collect::<Vec<_>>(), [Slot::Tab(0), Slot::Gone(0), Slot::Tab(1)]);
        assert_eq!(end, 570.0);
        // Another one is opened before it and closed again meanwhile.
        p.insert(0, Tab::at("D:\\"), false);
        assert_eq!(p.places(1000.0).0[2].slot, Slot::Gone(0));
        p.remove(0, Some("y".into()));
        p.step(TIME * 1.1);
        assert!(!p.moving());
        assert_eq!(p.places(1000.0).1, 380.0);
    }
    #[test]
    fn many_tabs_never_leave_their_room() {
        let mut p = pane(8);
        p.insert(8, Tab::at("D:\\"), false);
        for _ in 0..20 {
            assert!(p.places(800.0).1 <= 800.1);
            p.step(0.01);
        }
        // Without animations everything is there at once.
        let mut p = pane(1);
        p.insert(1, Tab::at("D:\\"), true);
        p.remove(0, None);
        assert!(!p.moving());
    }
}
