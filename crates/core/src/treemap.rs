//! What takes up the space in a folder, as boxes as big as what is in them.
use crate::files::extension;
use crate::{rect, Rect};

/// A folder or a file with everything below it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    /// Empty: many small things together, see `more`.
    pub name: String,
    pub size: u64,
    pub folder: bool,
    /// How many files, and the last change among them.
    pub files: u64,
    pub time: i64,
    pub more: usize,
    /// The biggest first.
    pub kids: Vec<Node>,
}
/// So many of one folder are kept; what is left is one box.
const MOST: usize = 250;
impl Node {
    pub fn of(name: String, mut kids: Vec<Node>) -> Node {
        let size = kids.iter().map(|k| k.size).sum();
        let (files, time) = kids.iter().fold((0, 0), |a, k| (a.0 + k.files, a.1.max(k.time)));
        kids.retain(|k| k.size > 0);
        kids.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        // Too small to be seen next to the others.
        let n = kids.iter().take(MOST).take_while(|k| k.size as f64 >= size as f64 * 0.0003).count();
        if n + 1 < kids.len() {
            let rest = kids.split_off(n);
            kids.push(Node { size: rest.iter().map(|k| k.size).sum(), files: rest.iter().map(|k| k.files).sum(), more: rest.len(), ..Default::default() });
        }
        kids.shrink_to_fit();
        Node { name, size, folder: true, files, time, more: 0, kids }
    }
    pub fn at(&self, way: &[usize]) -> Option<&Node> {
        way.iter().try_fold(self, |n, i| n.kids.get(*i))
    }
}

/// How much files of one type take.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stuff {
    /// The extension without its dot, in small letters.
    pub name: String,
    pub size: u64,
    pub files: u64,
}
/// A folder that was looked through.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    pub top: Node,
    /// The biggest first.
    pub types: Vec<Stuff>,
}
impl Scan {
    /// Something was deleted: it goes out of all sums above it.
    pub fn take(&mut self, way: &[usize]) {
        fn files(n: &Node, out: &mut Vec<(String, u64)>) {
            if n.folder {
                n.kids.iter().for_each(|k| files(k, out));
            } else if !n.name.is_empty() {
                out.push((extension(&n.name), n.size));
            }
        }
        let Some(n) = self.top.at(way).filter(|_| !way.is_empty()) else { return };
        let (size, count) = (n.size, n.files);
        let mut v = vec![];
        files(n, &mut v);
        let mut at = &mut self.top;
        for (i, k) in way.iter().enumerate() {
            at.size -= size;
            at.files -= count;
            if i + 1 == way.len() {
                at.kids.remove(*k);
                break;
            }
            at = &mut at.kids[*k];
        }
        for (name, size) in v {
            if let Some(t) = self.types.iter_mut().find(|t| t.name == name) {
                (t.size, t.files) = (t.size.saturating_sub(size), t.files.saturating_sub(1));
            }
        }
        self.types.retain(|t| t.files > 0);
    }
}

/// A box for each size, in their order, that fill `r` together and are as square as can be.
/// The sizes come sorted, the biggest first.
pub fn boxes(sizes: &[u64], mut r: Rect) -> Vec<Rect> {
    let mut out = Vec::with_capacity(sizes.len());
    let mut left: f64 = sizes.iter().map(|s| *s as f64).sum();
    let mut i = 0;
    while i < sizes.len() && left > 0.0 {
        let k = r.w as f64 * r.h as f64 / left;
        let side = r.w.min(r.h).max(0.01) as f64;
        // A row along the shorter side grows for as long as its boxes get squarer.
        let worst = |sum: f64, big: f64, small: f64| (side * side * big / (sum * sum)).max(sum * sum / (side * side * small.max(1e-9)));
        let big = sizes[i] as f64 * k;
        let (mut sum, mut n, mut was) = (big, 1, worst(big, big, big));
        while i + n < sizes.len() {
            let s = sizes[i + n] as f64 * k;
            let now = worst(sum + s, big, s);
            if now > was {
                break;
            }
            (sum, was, n) = (sum + s, now, n + 1);
        }
        let deep = (sum / side) as f32;
        let mut at = 0.0;
        for s in &sizes[i..i + n] {
            let long = (*s as f64 * k / sum.max(1e-9) * side) as f32;
            out.push(if r.w >= r.h { rect(r.x, r.y + at, deep, long) } else { rect(r.x + at, r.y, long, deep) });
            at += long;
        }
        if r.w >= r.h {
            r = rect(r.x + deep, r.y, (r.w - deep).max(0.0), r.h);
        } else {
            r = rect(r.x, r.y + deep, r.w, (r.h - deep).max(0.0));
        }
        left -= sizes[i..i + n].iter().map(|s| *s as f64).sum::<f64>();
        i += n;
    }
    out.resize(sizes.len(), rect(r.x, r.y, 0.0, 0.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str, size: u64) -> Node {
        Node { name: name.into(), size, ..Default::default() }
    }
    #[test]
    fn boxes_are_as_big_as_what_is_in_them() {
        let sizes = [600u64, 600, 400, 300, 200, 200, 100];
        let all = rect(10.0, 20.0, 600.0, 400.0);
        let v = boxes(&sizes, all);
        for (s, b) in sizes.iter().zip(&v) {
            assert!((b.w * b.h - *s as f32 * 100.0).abs() < 60.0, "{s}: {b:?}");
            assert!(b.x >= 9.99 && b.y >= 19.99 && b.right() <= 610.01 && b.bottom() <= 420.01);
            assert!(b.w / b.h < 4.0 && b.h / b.w < 4.0, "{b:?}");
        }
        for (i, a) in v.iter().enumerate() {
            for b in &v[i + 1..] {
                let w = a.right().min(b.right()) - a.x.max(b.x);
                let h = a.bottom().min(b.bottom()) - a.y.max(b.y);
                assert!(w < 0.01 || h < 0.01, "{a:?} {b:?}");
            }
        }
    }
    #[test]
    fn nothing_to_show_is_no_trouble() {
        assert!(boxes(&[], rect(0.0, 0.0, 10.0, 10.0)).is_empty());
        assert_eq!(boxes(&[0, 0], rect(0.0, 0.0, 10.0, 10.0)).len(), 2);
        assert_eq!(boxes(&[5, 3], rect(0.0, 0.0, 0.0, 0.0)).len(), 2);
        assert_eq!(Node::of("a".into(), vec![file("x", 0)]).kids.len(), 0);
    }
    #[test]
    fn small_ones_are_put_together() {
        let mut v: Vec<Node> = (0..300).map(|i| file(&format!("f{i}"), 10)).collect();
        v.push(file("big", 7000));
        let n = Node::of("a".into(), v);
        assert_eq!((n.size, n.kids[0].name.as_str(), n.kids.len()), (10000, "big", MOST + 1));
        let rest = n.kids.last().unwrap();
        assert_eq!((rest.name.as_str(), rest.more, rest.size), ("", 51, 510));
        assert_eq!(n.kids.iter().map(|k| k.size).sum::<u64>(), n.size);
        assert_eq!(n.at(&[0]).unwrap().name, "big");
        assert!(n.at(&[0, 3]).is_none());
    }
}
