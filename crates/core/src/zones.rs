//! Ways to divide a screen among windows, written as `70/30`: columns from the left, each with the
//! rows in it in brackets, such as `60/40(50+50)`.
use crate::{rect, Rect};

pub const USUAL: &str = "50/50, 70/30, 30/70, 33/34/33, 25/50/25, 60/40(50+50), 50(50+50)/50(50+50)";
/// More would not fit beside each other.
const MOST: usize = 8;

/// The parts of the screen, from 0 to 1. `None` for what makes no sense.
pub fn divide(s: &str) -> Option<Vec<Rect>> {
    let shares = |v: Vec<f32>| {
        let all: f32 = v.iter().sum();
        (!v.is_empty() && v.len() <= 6 && v.iter().all(|x| *x > 0.0)).then(|| v.iter().map(|x| x / all).collect::<Vec<_>>())
    };
    let number = |s: &str| s.trim().trim_end_matches('%').parse::<f32>().ok().filter(|n| n.is_finite());
    let mut columns = vec![];
    for c in s.split('/') {
        let (w, rows) = match c.trim().split_once('(') {
            Some((w, r)) => (w, shares(r.strip_suffix(')')?.split('+').map(number).collect::<Option<_>>()?)?),
            None => (c, vec![1.0]),
        };
        columns.push((number(w)?, rows));
    }
    let widths = shares(columns.iter().map(|c| c.0).collect())?;
    let (mut x, mut out) = (0.0, vec![]);
    for (w, (_, rows)) in widths.into_iter().zip(columns) {
        let mut y = 0.0;
        for h in rows {
            out.push(rect(x, y, w, h));
            y += h;
        }
        x += w;
    }
    Some(out)
}
/// Several of them with commas between; those that cannot be read are left out.
pub fn list(s: &str) -> Vec<Vec<Rect>> {
    s.split([',', ';']).filter_map(divide).take(MOST).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn divides() {
        let near = |a: Rect, b: Rect| [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|d| d.abs() < 0.001);
        let v = divide("60/40(50+50)").unwrap();
        assert!(v.len() == 3 && near(v[0], rect(0.0, 0.0, 0.6, 1.0)) && near(v[2], rect(0.6, 0.5, 0.4, 0.5)), "{v:?}");
        // The numbers are shares, whatever they add up to.
        assert!(near(divide("2/1").unwrap()[1], rect(2.0 / 3.0, 0.0, 1.0 / 3.0, 1.0)));
        for s in ["", "a/b", "50/", "50(20+", "0/100", "50/-50", "NaN/1", "1/1/1/1/1/1/1"] {
            assert!(divide(s).is_none(), "{s}");
        }
        assert_eq!(list(USUAL).len(), 7);
        assert_eq!(list("70/30, nonsense; 1/1").len(), 2);
    }
}
