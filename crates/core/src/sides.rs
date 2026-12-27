//! Windows that share a screen side by side belong together.
use crate::{rect, Rect};
use serde::{Deserialize, Serialize};

/// So much of the screen they have to fill between them.
const FULL: f32 = 0.94;
/// More than this many side by side are a coincidence.
const MOST: usize = 4;

/// Where a window is on its screen, from 0 to 1.
pub fn part(r: Rect, all: Rect) -> Rect {
    let (l, t) = (((r.x - all.x) / all.w).clamp(0.0, 1.0), ((r.y - all.y) / all.h).clamp(0.0, 1.0));
    let (right, b) = (((r.right() - all.x) / all.w).clamp(0.0, 1.0), ((r.bottom() - all.y) / all.h).clamp(0.0, 1.0));
    rect(l, t, right - l, b - t)
}

/// Which windows fill a screen between them without covering each other. `places` go from front to back: what is seen
/// of each window and the usable part of its screen. The ones in front choose first, and as few as possible share.
pub fn groups(places: &[Option<(Rect, Rect)>]) -> Vec<Vec<usize>> {
    let parts: Vec<_> = places.iter().map(|p| p.map(|(r, all)| part(r, all))).collect();
    let mut free: Vec<bool> = parts.iter().map(|p| p.is_some_and(|p| p.w > 0.08 && p.h > 0.08 && p.w * p.h < FULL)).collect();
    let mut out = vec![];
    for i in 0..places.len() {
        for n in 2..=MOST {
            let mut v = vec![i];
            if free[i] && fill(places, &parts, &free, &mut v, n) {
                v.iter().for_each(|i| free[*i] = false);
                out.push(v);
            }
        }
    }
    out
}
/// What there is to switch between, out of `n` windows from front to back. The one in use comes first and then those
/// next to it, one by one. Seen from anywhere else, windows side by side are one entry, where the first of them is.
pub fn entries(n: usize, groups: &[Vec<usize>], active: Option<usize>) -> Vec<Vec<usize>> {
    let of = |i: usize| groups.iter().find(|g| g.contains(&i));
    let mut first: Vec<usize> = active.into_iter().collect();
    if let Some(g) = active.and_then(of) {
        first.extend(g.iter().filter(|i| Some(**i) != active));
    }
    let mut out: Vec<Vec<usize>> = first.iter().map(|i| vec![*i]).collect();
    for i in (0..n).filter(|i| !first.contains(i)) {
        match of(i) {
            Some(g) if g[0] == i => out.push(g.clone()),
            Some(_) => {}
            None => out.push(vec![i]),
        }
    }
    // With nothing else open they are what there is to switch between.
    if out.len() == 1 {
        out = out.concat().into_iter().map(|i| vec![i]).collect();
    }
    out
}
fn fill(places: &[Option<(Rect, Rect)>], parts: &[Option<Rect>], free: &[bool], v: &mut Vec<usize>, n: usize) -> bool {
    let area = |i: &usize| parts[*i].map_or(0.0, |p| p.w * p.h);
    if v.len() == n {
        return v.iter().map(area).sum::<f32>() >= FULL;
    }
    // Frames and shadows may touch.
    let clear = |a: Rect, b: Rect| a.right().min(b.right()) - a.x.max(b.x) < 0.015 || a.bottom().min(b.bottom()) - a.y.max(b.y) < 0.015;
    for i in v[v.len() - 1] + 1..places.len() {
        let same = |j: &usize| places[i].zip(places[*j]).is_some_and(|(a, b)| a.1 == b.1);
        if free[i] && same(&v[0]) && v.iter().all(|j| parts[i].zip(parts[*j]).is_some_and(|(a, b)| clear(a, b))) {
            v.push(i);
            if fill(places, parts, free, v, n) {
                return true;
            }
            v.pop();
        }
    }
    false
}

/// A window as it was when the places of all were kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// The app's own id, or its program.
    pub app: String,
    pub name: String,
    pub title: String,
    /// Left, top, width, height on the desktop.
    pub place: [i32; 4],
    pub maximized: bool,
}
/// Which windows, from front to back, somebody can see: those that are not mostly behind others.
pub fn seen(v: &[Rect]) -> Vec<bool> {
    const N: usize = 16;
    let mut front: Vec<Rect> = vec![];
    v.iter()
        .map(|r| {
            let free = (0..N * N).filter(|i| {
                let (x, y) = (r.x + r.w * ((i % N) as f32 + 0.5) / N as f32, r.y + r.h * ((i / N) as f32 + 0.5) / N as f32);
                !front.iter().any(|f| x >= f.x && x < f.right() && y >= f.y && y < f.bottom())
            });
            let yes = free.count() * 4 > N * N;
            if yes {
                front.push(*r);
            }
            yes
        })
        .collect()
}
/// Which of the open windows (app, title) takes which place. The same title wins; otherwise any of the same app.
pub fn find(kept: &[Kept], open: &[(String, String)]) -> Vec<Option<usize>> {
    let mut out = vec![None; kept.len()];
    for exact in [true, false] {
        for (k, w) in kept.iter().enumerate() {
            if out[k].is_none() {
                out[k] = (0..open.len()).find(|i| !out.contains(&Some(*i)) && open[*i].0.eq_ignore_ascii_case(&w.app) && (!exact || open[*i].1 == w.title));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: Rect = rect(0.0, 0.0, 3440.0, 1400.0);
    fn on(x: f32, y: f32, w: f32, h: f32) -> Option<(Rect, Rect)> {
        Some((rect(x, y, w, h), ALL))
    }
    #[test]
    fn windows_find_their_places() {
        let k = |app: &str, title: &str| Kept { app: app.into(), title: title.into(), ..Default::default() };
        let o = |v: &[(&str, &str)]| v.iter().map(|x| (x.0.to_string(), x.1.to_string())).collect::<Vec<_>>();
        let open = o(&[("chrome", "b"), ("PR", "Project 2"), ("chrome", "a")]);
        assert_eq!(find(&[k("pr", "Project 1"), k("chrome", "a"), k("chrome", "gone"), k("shade", "")], &open), [Some(1), Some(2), Some(0), None]);
        // The second window of an app that has only one now stays away.
        assert_eq!(find(&[k("chrome", "x"), k("chrome", "a")], &o(&[("chrome", "a")])), [None, Some(0)]);
    }
    #[test]
    fn only_what_is_seen() {
        let (left, right, chat) = (rect(0.0, 0.0, 1113.0, 1400.0), rect(1113.0, 0.0, 2327.0, 1400.0), rect(900.0, 200.0, 800.0, 900.0));
        assert_eq!(seen(&[chat, left, right, rect(0.0, 0.0, 3440.0, 1400.0), rect(3440.0, 0.0, 1920.0, 1080.0)]), [true, true, true, false, true]);
    }
    #[test]
    fn two_that_share_the_screen_belong_together() {
        let (left, right) = (on(0.0, 0.0, 1113.0, 1400.0), on(1113.0, 0.0, 2327.0, 1400.0));
        assert_eq!(groups(&[left, right]), [[0, 1]]);
        // Whatever lies on top of them or between them does not matter.
        let chat = on(900.0, 200.0, 800.0, 900.0);
        assert_eq!(groups(&[chat, right, None, left]), [[1, 3]]);
        // Borders that overlap a little or leave a gap.
        assert_eq!(groups(&[on(0.0, 0.0, 1120.0, 1400.0), on(1108.0, 0.0, 2332.0, 1400.0)]).len(), 1);
        assert_eq!(groups(&[on(8.0, 8.0, 1100.0, 1384.0), on(1116.0, 8.0, 2316.0, 1384.0)]).len(), 1);
    }
    #[test]
    fn others_stay_alone() {
        let left = on(0.0, 0.0, 1113.0, 1400.0);
        assert!(groups(&[]).is_empty());
        assert!(groups(&[left, on(1400.0, 200.0, 900.0, 700.0)]).is_empty(), "too much is left free");
        assert!(groups(&[left, on(0.0, 0.0, 3440.0, 1400.0)]).is_empty(), "one fills the screen alone");
        assert!(groups(&[left, on(600.0, 0.0, 2840.0, 1400.0)]).is_empty(), "one covers the other");
        let other = rect(3440.0, 0.0, 1920.0, 1040.0);
        assert!(groups(&[left, Some((rect(4000.0, 0.0, 1360.0, 1040.0), other))]).is_empty(), "on two screens");
    }
    #[test]
    fn the_one_in_front_chooses_the_nearest() {
        let (left, right) = (on(0.0, 0.0, 1720.0, 1400.0), on(1720.0, 0.0, 1720.0, 1400.0));
        assert_eq!(groups(&[left, right, right]), [[0, 1]]);
        assert_eq!(groups(&[left, right, right, left]), [[0, 1], [2, 3]]);
    }
    #[test]
    fn inside_one_by_one_and_from_outside_as_one() {
        let pair = [vec![1, 3]];
        // From another window the next entry is the pair.
        assert_eq!(entries(4, &pair, Some(0)), [vec![0], vec![1, 3], vec![2]]);
        // From one half the next is the other half, then the rest.
        assert_eq!(entries(4, &pair, Some(1)), [[1], [3], [0], [2]]);
        assert_eq!(entries(4, &pair, Some(3)), [[3], [1], [0], [2]]);
        // Another pair stays one.
        assert_eq!(entries(4, &[vec![0, 1], vec![2, 3]], Some(0)), [vec![0], vec![1], vec![2, 3]]);
        // Nothing in use, nothing else open, nothing at all.
        assert_eq!(entries(3, &[vec![0, 1]], None), [vec![0, 1], vec![2]]);
        assert_eq!(entries(2, &[vec![0, 1]], None), [[0], [1]]);
        assert!(entries(0, &[], None).is_empty());
    }
    #[test]
    fn three_and_four() {
        let (l, m, r) = (on(0.0, 0.0, 1000.0, 1400.0), on(1000.0, 0.0, 1440.0, 1400.0), on(2440.0, 0.0, 1000.0, 1400.0));
        assert_eq!(groups(&[m, l, r]), [[0, 1, 2]]);
        let q = |x: f32, y: f32| on(x * 1720.0, y * 700.0, 1720.0, 700.0);
        assert_eq!(groups(&[q(0.0, 0.0), q(1.0, 1.0), q(1.0, 0.0), q(0.0, 1.0)]), [[0, 1, 2, 3]]);
    }
    #[test]
    fn a_part_of_the_screen() {
        assert_eq!(part(rect(10.0, 0.0, 20.0, 60.0), rect(10.0, 10.0, 40.0, 50.0)), rect(0.0, 0.0, 0.5, 1.0));
    }
}
