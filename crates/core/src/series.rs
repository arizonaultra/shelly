//! Versions of the same thing: "cut_v1", "cut_v2 final" and the "cut" they came from.
use crate::files::{parent, split, Entry};
use std::collections::{HashMap, HashSet};

/// How many colours there are for them.
pub const HUES: u8 = 8;

/// What a name is without its version and all that follows, in small letters, and the version.
pub fn version(name: &str) -> Option<(String, String)> {
    let c: Vec<char> = name.to_lowercase().chars().collect();
    // The last one counts: "v2_cut_v3" is the third version of "v2_cut".
    for at in (0..c.len()).rev() {
        if c[at] != 'v' || at > 0 && c[at - 1].is_alphabetic() {
            continue;
        }
        let from = if c[at..].starts_with(&['v', 'e', 'r']) { at + 3 } else { at + 1 };
        let from = from + c[from..].iter().take_while(|x| matches!(x, '.' | '_' | ' ')).count().min(1);
        let len = c[from..].iter().take_while(|x| x.is_ascii_digit()).count();
        if !(1..=4).contains(&len) {
            continue;
        }
        let mut end = from + len;
        // A letter may follow, as in "v2b".
        if c.get(end).is_some_and(|x| x.is_alphabetic()) {
            end += 1;
        }
        if c.get(end).is_some_and(|x| x.is_alphanumeric()) {
            continue;
        }
        let stem: String = c[..at].iter().collect();
        let number: String = c[from..end].iter().collect();
        return Some((bare(&stem), number.trim_start_matches('0').into()));
    }
    None
}
fn bare(s: &str) -> String {
    s.trim_end_matches(|x: char| " _-.([".contains(x)).to_string()
}

/// A colour for everything there are several versions of, by path. Whatever stands in the same
/// folder and has the same name up to its version belongs together.
pub fn hues<'a>(items: impl Iterator<Item = &'a Entry>) -> HashMap<String, u8> {
    type Kin<'a> = (Vec<&'a str>, HashSet<String>);
    let mut kin: HashMap<(String, String), Kin> = HashMap::new();
    let mut plain = vec![];
    for e in items {
        let name = if e.folder { e.name.as_str() } else { split(&e.name).0 };
        match version(name) {
            Some((stem, v)) => {
                let k = kin.entry((parent(&e.path), stem)).or_default();
                k.0.push(&e.path);
                k.1.insert(v);
            }
            None => plain.push((e, bare(&name.to_lowercase()))),
        }
    }
    // The one without a number is where they began.
    for (e, stem) in plain {
        if let Some(k) = kin.get_mut(&(parent(&e.path), stem)) {
            k.0.push(&e.path);
            k.1.insert(String::new());
        }
    }
    let mut kin: Vec<_> = kin.into_iter().filter(|k| k.1 .1.len() > 1).collect();
    kin.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = HashMap::new();
    let mut taken = HashSet::new();
    for ((_, stem), (paths, _)) in kin {
        // The name decides, so that a colour stays when others come and go; two only share one
        // when there are more of them than colours.
        let first = (stem.bytes().fold(2_166_136_261u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619)) >> 8) % HUES as u32;
        if taken.len() == HUES as usize {
            taken.clear();
        }
        let hue = (0..HUES).map(|k| (first as u8 + k) % HUES).find(|h| !taken.contains(h)).unwrap_or(0);
        taken.insert(hue);
        out.extend(paths.into_iter().map(|p| (p.to_string(), hue)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(s: &str) -> Option<(String, String)> {
        version(s)
    }
    #[test]
    fn versions_in_names() {
        let is = |s: &str, a: &str, b: &str| assert_eq!(v(s), Some((a.into(), b.into())), "{s}");
        is("Teaser_v1", "teaser", "1");
        is("Teaser_V02_FINAL", "teaser", "2");
        is("demo cut v3", "demo cut", "3");
        is("ролик (v12)", "ролик", "12");
        is("clip-ver.2", "clip", "2");
        is("a_v2b", "a", "2b");
        is("v2_cut_v3", "v2_cut", "3");
        is("v4", "", "4");
        for s in ["movie", "DV10", "review 2", "v", "clip_v", "tv5", "x_v12345", "video1", "very 2"] {
            assert_eq!(v(s), None, "{s}");
        }
    }
    #[test]
    fn only_what_has_several_versions_is_coloured() {
        let e = |p: &str, folder| Entry { name: p.rsplit('\\').next().unwrap().into(), path: p.into(), folder, ..Default::default() };
        let all = [
            e(r"D:\a\cut_v1.mov", false),
            e(r"D:\a\CUT_v2.mp4", false),
            e(r"D:\a\cut.prproj", false),
            e(r"D:\a\promo v1.mov", false),
            e(r"D:\a\promo v2 16x9.mov", false),
            e(r"D:\a\one_v1.mov", false),
            e(r"D:\a\one_v1.mp4", false),
            e(r"D:\b\cut_v3.mov", false),
            e(r"D:\a\R v1", true),
            e(r"D:\a\R v2", true),
        ];
        let h = hues(all.iter());
        let of = |i: usize| h.get(&all[i].path).copied();
        assert!(of(0).is_some() && of(0) == of(1) && of(0) == of(2));
        assert!(of(3).is_some() && of(3) == of(4) && of(3) != of(0));
        assert!([5, 6, 7].iter().all(|i| of(*i).is_none()));
        assert!(of(8).is_some() && of(8) == of(9) && h.len() == 7);
    }
}
