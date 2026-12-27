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
/// The order to switch between `n` windows, which come from front to back. The one in use is first. Those that share
/// a screen follow each other, where the first of them is.
pub fn order(n: usize, groups: &[Vec<usize>], active: Option<usize>) -> Vec<usize> {
    let mut out: Vec<usize> = active.into_iter().collect();
    for i in active.into_iter().chain(0..n) {
        match groups.iter().find(|g| g.contains(&i)) {
            Some(g) => g.iter().for_each(|x| {
                if !out.contains(x) {
                    out.push(*x)
                }
            }),
            None if !out.contains(&i) => out.push(i),
            None => {}
        }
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
    /// What starts it again.
    pub start: String,
    /// The folder it shows, in our own file manager.
    pub folder: String,
}
/// Windows that belong together, under a name. What is not open is started when they are called.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub name: String,
    pub windows: Vec<Kept>,
}
impl Scene {
    /// The windows open now for those of the scene, and what has to be started: each program once, each
    /// folder by itself. `open`: id, title and folder of each.
    pub fn cast(&self, open: &[(String, String, String)]) -> (Vec<Option<usize>>, Vec<&Kept>) {
        // A folder is known by its path and nothing else; the others by what they are called.
        let mut found: Vec<Option<usize>> = vec![None; self.windows.len()];
        for (n, k) in self.windows.iter().enumerate().filter(|k| !k.1.folder.is_empty()) {
            found[n] = (0..open.len()).find(|i| open[*i].2.eq_ignore_ascii_case(&k.folder) && !found.contains(&Some(*i)));
        }
        let rest: Vec<usize> = (0..self.windows.len()).filter(|n| self.windows[*n].folder.is_empty()).collect();
        let free: Vec<usize> = (0..open.len()).filter(|i| !found.contains(&Some(*i))).collect();
        let kept: Vec<Kept> = rest.iter().map(|n| self.windows[*n].clone()).collect();
        let list: Vec<_> = free.iter().map(|i| (open[*i].0.clone(), open[*i].1.clone())).collect();
        for (n, f) in rest.iter().zip(find(&kept, &list)) {
            found[*n] = f.map(|i| free[i]);
        }
        let mut start: Vec<&Kept> = vec![];
        for (k, f) in self.windows.iter().zip(&found) {
            let runs = k.folder.is_empty() && open.iter().any(|o| o.0.eq_ignore_ascii_case(&k.app));
            let known = start.iter().any(|s| s.app == k.app && s.folder == k.folder);
            if f.is_none() && !runs && !known {
                start.push(k);
            }
        }
        (found, start)
    }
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
        assert_eq!(order(4, &pair, Some(0)), [0, 1, 3, 2]);
        assert_eq!(order(4, &pair, Some(1)), [1, 3, 0, 2]);
        assert_eq!(order(4, &pair, Some(3)), [3, 1, 0, 2]);
        assert_eq!(order(4, &[vec![0, 2], vec![1, 3]], Some(0)), [0, 2, 1, 3]);
        assert_eq!(order(3, &[vec![0, 1]], None), [0, 1, 2]);
        assert!(order(0, &[], None).is_empty());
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
    #[test]
    fn a_scene_starts_what_is_missing() {
        let kept = |app: &str, title: &str, folder: &str| Kept { app: app.into(), title: title.into(), folder: folder.into(), start: app.into(), ..Default::default() };
        let s = Scene {
            name: "Cut".into(),
            windows: vec![kept("pr", "One", ""), kept("files", "RENDER", "F:\\A\\RENDER"), kept("files", "RENDER", "F:\\B\\RENDER"), kept("music", "Song", ""), kept("music", "List", "")],
        };
        let open = |v: &[(&str, &str, &str)]| v.iter().map(|x| (x.0.to_string(), x.1.to_string(), x.2.to_string())).collect::<Vec<_>>();
        let (found, start) = s.cast(&open(&[("files", "RENDER", "f:\\b\\render"), ("pr", "Another", "")]));
        assert_eq!(found, [Some(1), None, Some(0), None, None]);
        // The folder that is not there, and a program with two windows only once.
        assert_eq!(start.iter().map(|k| (k.app.as_str(), k.folder.as_str())).collect::<Vec<_>>(), [("files", "F:\\A\\RENDER"), ("music", "")]);
        assert!(s.cast(&open(&[("files", "", "F:\\A\\RENDER"), ("files", "", "F:\\B\\RENDER"), ("pr", "", ""), ("music", "x", "")])).1.is_empty());
    }
}
