//! The list of a folder in groups: by day, by kind of file, by label.
use crate::files::{civil, extension, Entry, Row};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    #[default]
    None,
    Date,
    Kind,
    Label,
}
/// Where a group begins, and how many there are in it, not counting what is inside of opened folders.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub row: usize,
    pub name: String,
    pub count: usize,
}
/// Groups come in the order of their keys.
pub type Key = (i64, String);

/// Within a group the order stays, and what is inside of an opened folder stays with it.
pub fn gather(rows: Vec<Row>, key: impl Fn(&Entry) -> Key) -> (Vec<Row>, Vec<Head>) {
    let mut blocks: Vec<(Key, Vec<Row>)> = vec![];
    for r in rows {
        match blocks.last_mut() {
            Some(b) if r.depth > 0 => b.1.push(r),
            _ => blocks.push((key(&r.e), vec![r])),
        }
    }
    blocks.sort_by(|a, b| a.0.cmp(&b.0));
    let (mut out, mut heads): (Vec<Row>, Vec<Head>) = (vec![], vec![]);
    let mut last: Option<Key> = None;
    for (k, v) in blocks {
        match heads.last_mut() {
            Some(h) if last.as_ref() == Some(&k) => h.count += 1,
            _ => heads.push(Head { row: out.len(), name: k.1.clone(), count: 1 }),
        }
        out.extend(v);
        last = Some(k);
    }
    (out, heads)
}

const EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const RU: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
/// The newest first. Both times are local seconds since 1970.
pub fn by_date(modified: i64, now: i64, ru: bool) -> Key {
    let t = |en: &str, r: &str| if ru { r.to_string() } else { en.to_string() };
    if modified <= 0 {
        return (i64::MAX, t("No date", "Без даты"));
    }
    let (day, today) = (modified.div_euclid(86400), now.div_euclid(86400));
    // The first of January 1970 was a Thursday.
    let monday = today - (today + 3).rem_euclid(7);
    if day >= today {
        (0, t("Today", "Сегодня"))
    } else if day == today - 1 {
        (1, t("Yesterday", "Вчера"))
    } else if day >= monday {
        (2, t("This week", "На этой неделе"))
    } else if day >= monday - 7 {
        (3, t("Last week", "На прошлой неделе"))
    } else {
        let (y, m, _) = civil(day);
        (1_000_000 - (y * 12 + m), format!("{} {y}", if ru { RU } else { EN }[m as usize - 1]))
    }
}
pub fn by_kind(e: &Entry, ru: bool) -> Key {
    match extension(&e.name) {
        _ if e.folder => (0, if ru { "Папки" } else { "Folders" }.into()),
        x if x.is_empty() => (2, if ru { "Без типа" } else { "No type" }.into()),
        x => (1, x.to_uppercase()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    const DAY: i64 = 86400;
    #[test]
    fn days() {
        // Sunday, the 27th of December 2026, at noon.
        let now = 1_798_372_800;
        let name = |d: i64| by_date(now - d * DAY, now, false).1;
        assert_eq!(
            [name(-3), name(0), name(1), name(2), name(6), name(7), name(13), name(14), name(40)],
            ["Today", "Today", "Yesterday", "This week", "This week", "Last week", "Last week", "December 2026", "November 2026"]
        );
        assert_eq!(by_date(now - 400 * DAY, now, true).1, "Ноябрь 2025");
        let k: Vec<i64> = [0, 1, 2, 7, 14, 40, 400, 9000].map(|d| by_date(now - d * DAY, now, true).0).into();
        assert!(k.is_sorted() && by_date(0, now, true).0 > k[7]);
    }
    #[test]
    fn groups_keep_folders_together() {
        let r = |n: &str, folder, depth| Row { e: Rc::new(Entry { name: n.into(), folder, ..Default::default() }), depth, open: false };
        let v = vec![r("A", true, 0), r("in.zip", false, 1), r("b.mov", false, 0), r("c.jpg", false, 0), r("d.mov", false, 0), r("e", false, 0)];
        let (v, h) = gather(v, |e| by_kind(e, false));
        assert_eq!(v.iter().map(|r| r.e.name.as_str()).collect::<Vec<_>>(), ["A", "in.zip", "c.jpg", "b.mov", "d.mov", "e"]);
        assert_eq!(h.iter().map(|h| (h.row, h.name.as_str(), h.count)).collect::<Vec<_>>(), [(0, "Folders", 1), (2, "JPG", 1), (3, "MOV", 2), (5, "No type", 1)]);
        assert_eq!(gather(vec![], |e| by_kind(e, false)).1, []);
    }
}
