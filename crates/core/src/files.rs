//! The file manager without Windows: paths, order, the rows of a list, names given to many files
//! at once, and what is kept between two starts.
use crate::groups::Group;
use crate::query::Query;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A file or a folder. The path of the whole computer is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub folder: bool,
    pub size: u64,
    /// Seconds since 1970, local time.
    pub modified: i64,
    pub hidden: bool,
}

/// What a film or a picture says about itself. Nothing where it does not say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Film {
    pub ms: u64,
    pub w: u32,
    pub h: u32,
    /// Frames in a thousand seconds.
    pub fps: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Col {
    #[default]
    Name,
    Size,
    Kind,
    Date,
    /// Of films and sounds: how long, how big the picture, how many frames in a second.
    Length,
    Frame,
    Fps,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sort {
    pub col: Col,
    pub down: bool,
}

/// Letters without their case, and numbers by their value: `shot 9` comes before `shot 10`.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    let number = |i: &mut std::iter::Peekable<std::str::Chars>| {
        let mut s = String::new();
        while let Some(c) = i.next_if(char::is_ascii_digit) {
            if c != '0' || !s.is_empty() {
                s.push(c);
            }
        }
        s
    };
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let (m, n) = (number(&mut x), number(&mut y));
                match m.len().cmp(&n.len()).then_with(|| m.cmp(&n)) {
                    Ordering::Equal => {}
                    o => return o,
                }
            }
            (Some(p), Some(q)) => {
                if p != q {
                    match p.to_lowercase().cmp(q.to_lowercase()) {
                        Ordering::Equal => {}
                        o => return o,
                    }
                }
                x.next();
                y.next();
            }
        }
    }
}

pub fn extension(name: &str) -> String {
    split(name).1.trim_start_matches('.').to_lowercase()
}
/// The name and the extension with its dot. A name that begins with a dot has none.
pub fn split(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

/// How the part of a path that has nothing above it is written: `C:\` or `\\server\share`.
fn root_len(p: &str) -> usize {
    if let Some(rest) = p.strip_prefix(r"\\") {
        let mut cuts = rest.match_indices('\\').map(|(i, _)| i + 2);
        cuts.next();
        return cuts.next().unwrap_or(p.len());
    }
    if p.as_bytes().get(1) == Some(&b':') {
        3.min(p.len())
    } else {
        0
    }
}
pub fn is_root(p: &str) -> bool {
    !p.is_empty() && p.len() <= root_len(p)
}
/// What the user typed or another program gave, the way it is kept here.
pub fn tidy(p: &str) -> String {
    let p = p.trim().trim_matches('"').replace('/', "\\");
    let p = if p.len() == 2 && p.ends_with(':') { p + "\\" } else { p };
    let n = root_len(&p);
    if p.len() > n {
        p.trim_end_matches('\\').to_string()
    } else {
        p
    }
}
pub fn parent(p: &str) -> String {
    let n = root_len(p);
    if p.len() <= n {
        return String::new();
    }
    match p.rfind('\\') {
        Some(i) if i >= n => p[..i].to_string(),
        _ => p[..n].to_string(),
    }
}
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        return name.into();
    }
    if dir.ends_with('\\') {
        format!("{dir}{name}")
    } else {
        format!("{dir}\\{name}")
    }
}
pub fn name_of(p: &str) -> &str {
    if is_root(p) {
        return p.trim_end_matches('\\');
    }
    p.rsplit('\\').next().unwrap_or(p)
}
/// From the disk down to the folder itself.
pub fn crumbs(p: &str) -> Vec<(String, String)> {
    let mut v = vec![];
    let mut at = p.to_string();
    while !at.is_empty() {
        v.push((name_of(&at).to_string(), at.clone()));
        at = parent(&at);
    }
    v.reverse();
    v
}
/// `p` is `dir` or something in it. Windows does not care about the case.
pub fn within(p: &str, dir: &str) -> bool {
    let (p, d) = (p.to_lowercase(), dir.trim_end_matches('\\').to_lowercase());
    p == d || p.trim_end_matches('\\') == d || p.strip_prefix(&d).is_some_and(|r| r.starts_with('\\'))
}

/// With `*` or `?` the whole name must fit; otherwise every word must be somewhere in it.
pub fn matches(name: &str, what: &str) -> bool {
    let (n, w) = (name.to_lowercase(), what.trim().to_lowercase());
    if w.contains(['*', '?']) {
        return w.split(';').any(|w| glob(&n.chars().collect::<Vec<_>>(), &w.trim().chars().collect::<Vec<_>>()));
    }
    w.split_whitespace().all(|x| n.contains(x))
}
/// Where exactly this text is in a name, whatever the size of the letters: from which character to which.
pub fn hits(name: &str, what: &str) -> Vec<(usize, usize)> {
    let low = |s: &str| s.chars().map(|c| c.to_lowercase().next().unwrap_or(c)).collect::<Vec<char>>();
    let (n, w) = (low(name), low(what));
    let (mut i, mut v) = (0, vec![]);
    while !w.is_empty() && i + w.len() <= n.len() {
        if n[i..i + w.len()] == w[..] {
            v.push((i, i + w.len()));
            i += w.len();
        } else {
            i += 1;
        }
    }
    v
}
fn glob(n: &[char], w: &[char]) -> bool {
    let (mut i, mut j, mut star) = (0, 0, None);
    while i < n.len() {
        if j < w.len() && w[j] == '*' {
            star = Some((i, j));
            j += 1;
        } else if j < w.len() && (w[j] == '?' || w[j] == n[i]) {
            i += 1;
            j += 1;
        } else if let Some((a, b)) = star {
            star = Some((a + 1, b));
            (i, j) = (a + 1, b + 1);
        } else {
            return false;
        }
    }
    w[j..].iter().all(|c| *c == '*')
}

/// What is in the folders that were looked at.
pub type Dirs = HashMap<String, Dir>;
#[derive(Clone, Debug, Default)]
pub struct Dir {
    pub items: Vec<Rc<Entry>>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub e: Rc<Entry>,
    pub depth: usize,
    pub open: bool,
}

pub struct Want<'a> {
    pub dirs: &'a Dirs,
    pub open: &'a HashSet<String>,
    pub sort: Sort,
    pub filter: &'a str,
    pub hidden: bool,
    pub facts: &'a Facts,
    /// What else a file has to be to stay in the list.
    pub only: Option<&'a dyn Fn(&Entry) -> bool>,
    /// Local seconds since 1970, for conditions about dates.
    pub now: i64,
}
/// What was found out about files beyond what their folder says.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// Sizes of folders that were counted.
    pub sizes: HashMap<String, u64>,
    /// By `film_key`.
    pub films: HashMap<String, Film>,
}
/// Another key as soon as the file is another one.
pub fn film_key(e: &Entry) -> String {
    format!("{}:{}", e.modified, e.path)
}
/// `1:05`, `2:03:00`.
pub fn clock(ms: u64) -> String {
    let s = (ms + 500) / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
/// `23.98`, `25`.
pub fn fps_text(fps: u32) -> String {
    let s = format!("{:.2}", fps as f64 / 1000.0);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// How many labels there are. Nought is none.
pub const LABELS: u8 = 9;
/// Labels people give to files, by their paths.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Labels(std::collections::BTreeMap<String, u8>);
impl Labels {
    pub fn of(&self, p: &str) -> u8 {
        if self.0.is_empty() {
            return 0;
        }
        self.0.get(&p.to_lowercase()).copied().filter(|n| *n <= LABELS).unwrap_or(0)
    }
    pub fn set(&mut self, p: &str, id: u8) {
        if id == 0 {
            self.0.remove(&p.to_lowercase());
        } else {
            self.0.insert(p.to_lowercase(), id);
        }
    }
    /// Files have other paths now: from, to. What is in a folder goes along. Says whether that changed anything.
    pub fn moved(&mut self, v: &[(String, String)]) -> bool {
        follow(&mut self.0, v)
    }
}
fn follow<T: Clone>(map: &mut std::collections::BTreeMap<String, T>, v: &[(String, String)]) -> bool {
    let mut new = vec![];
    map.retain(|p, x| {
        let Some((from, to)) = v.iter().find(|x| within(p, &x.0)) else { return true };
        let rest = p.get(from.to_lowercase().len()..).unwrap_or("");
        new.push((format!("{}{rest}", to.to_lowercase()), x.clone()));
        false
    });
    let any = !new.is_empty();
    map.extend(new);
    any
}
/// How somebody dressed a folder: nought is as all others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Face {
    /// The numbers are those of the labels.
    pub colour: u8,
    pub sign: u8,
}
/// The signs a folder can wear.
pub const SIGNS: u8 = 8;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Faces(std::collections::BTreeMap<String, Face>);
impl Faces {
    pub fn of(&self, p: &str) -> Face {
        if self.0.is_empty() {
            return Face::default();
        }
        let f = self.0.get(&p.to_lowercase()).copied().unwrap_or_default();
        Face { colour: if f.colour > LABELS { 0 } else { f.colour }, sign: if f.sign > SIGNS { 0 } else { f.sign } }
    }
    pub fn set(&mut self, p: &str, f: Face) {
        if f == Face::default() {
            self.0.remove(&p.to_lowercase());
        } else {
            self.0.insert(p.to_lowercase(), f);
        }
    }
    pub fn moved(&mut self, v: &[(String, String)]) -> bool {
        follow(&mut self.0, v)
    }
}
/// A few words people keep with files, by their paths.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Notes(std::collections::BTreeMap<String, String>);
impl Notes {
    pub fn of(&self, p: &str) -> Option<&str> {
        if self.0.is_empty() {
            return None;
        }
        self.0.get(&p.to_lowercase()).map(|s| s.as_str())
    }
    /// Nothing but spaces takes the note away.
    pub fn set(&mut self, p: &str, s: &str) {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        if s.is_empty() {
            self.0.remove(&p.to_lowercase());
        } else {
            self.0.insert(p.to_lowercase(), s);
        }
    }
    pub fn moved(&mut self, v: &[(String, String)]) -> bool {
        follow(&mut self.0, v)
    }
}

/// How the name of the next project begins, where at least two are numbered already: after `AB-011-ONE`
/// and `AB-012-TWO` comes `AB-013-`. Where there are several such rows, the longest counts.
pub fn next_number<'a>(names: impl Iterator<Item = &'a str>) -> Option<String> {
    // By what stands before the number: how many there are, the highest, how it is written, what follows.
    let mut rows: std::collections::BTreeMap<String, (usize, u64, usize, &str, &str)> = Default::default();
    for n in names {
        let Some(at) = n.find(|c: char| c.is_ascii_digit()) else { continue };
        let len = n[at..].bytes().take_while(|b| b.is_ascii_digit()).count();
        if at == 0 || !(2..=5).contains(&len) {
            continue;
        }
        let Ok(k) = n[at..at + len].parse() else { continue };
        let rest = &n[at + len..];
        let after = if rest.starts_with(['-', '_', ' ']) { &rest[..1] } else { "" };
        let r = rows.entry(n[..at].to_lowercase()).or_insert((0, 0, len, &n[..at], after));
        r.0 += 1;
        if k >= r.1 {
            (r.1, r.2, r.3, r.4) = (k, len, &n[..at], after);
        }
    }
    let (_, k, len, before, after) = rows.into_values().filter(|r| r.0 > 1).max_by_key(|r| r.0)?;
    Some(format!("{before}{:0len$}{after}", k + 1))
}

/// Folders for a few typed letters. Those whose own name begins so come first, then those that have
/// it in their name, then those that have it further up. In each group the order stays.
pub fn places(all: &[String], typed: &str) -> Vec<String> {
    let words: Vec<String> = typed.to_lowercase().split_whitespace().map(String::from).collect();
    let mut v: Vec<(usize, &String)> = all
        .iter()
        .filter_map(|p| {
            let (path, name) = (p.to_lowercase(), name_of(p).to_lowercase());
            let good = words.iter().all(|w| path.contains(w));
            let rank = match words.first() {
                Some(w) if name.starts_with(w) => 0,
                Some(_) if words.iter().any(|w| name.contains(w)) => 1,
                Some(_) => 2,
                None => 0,
            };
            good.then_some((rank, p))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1.clone()).collect()
}

pub fn order(v: &mut [Rc<Entry>], sort: Sort, facts: &Facts) {
    let film = |e: &Entry| facts.films.get(&film_key(e)).copied().unwrap_or_default();
    let size = |e: &Entry| if e.folder { facts.sizes.get(&e.path).copied().unwrap_or(0) } else { e.size };
    v.sort_by(|a, b| {
        // Folders stay on top whichever way the rest is turned.
        b.folder.cmp(&a.folder).then_with(|| {
            let o = match sort.col {
                Col::Name => Ordering::Equal,
                Col::Size => size(a).cmp(&size(b)),
                Col::Kind => extension(&a.name).cmp(&extension(&b.name)),
                Col::Date => a.modified.cmp(&b.modified),
                Col::Length => film(a).ms.cmp(&film(b).ms),
                Col::Frame => (film(a).w as u64 * film(a).h as u64).cmp(&(film(b).w as u64 * film(b).h as u64)),
                Col::Fps => film(a).fps.cmp(&film(b).fps),
            }
            .then_with(|| natural(&a.name, &b.name));
            if sort.down {
                o.reverse()
            } else {
                o
            }
        })
    });
}

/// The list of a folder, with the folders that were opened inside it.
pub fn rows(root: &str, w: &Want) -> Vec<Row> {
    let mut out = vec![];
    add(root, 0, w, &Query::parse(w.filter), &mut out);
    out
}
fn add(dir: &str, depth: usize, w: &Want, q: &Query, out: &mut Vec<Row>) {
    let Some(d) = w.dirs.get(dir) else { return };
    let mut v: Vec<_> = d.items.iter().filter(|e| w.hidden || !e.hidden).cloned().collect();
    if !dir.is_empty() {
        order(&mut v, w.sort, w.facts);
    }
    for e in v {
        let open = e.folder && w.open.contains(&e.path);
        let at = out.len();
        let fits = q.fits(&e, w.now) && w.only.is_none_or(|f| f(&e));
        let path = e.path.clone();
        out.push(Row { e, depth, open });
        if open && depth < 40 {
            add(&path, depth + 1, w, q, out);
        }
        // A folder that does not fit stays for the sake of what is in it.
        if !fits && out.len() == at + 1 {
            out.pop();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Case {
    #[default]
    Keep,
    Lower,
    Upper,
}
/// New names for many files.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub find: String,
    pub with: String,
    /// `*` is the old name, `###` a number with that many digits.
    pub pattern: String,
    pub first: String,
    pub case: Case,
}
impl Rule {
    pub fn apply(&self, name: &str, folder: bool, nth: usize) -> String {
        let (stem, ext) = if folder { (name, "") } else { split(name) };
        let mut s = if self.find.is_empty() { stem.to_string() } else { swap(stem, &self.find, &self.with) };
        if !self.pattern.is_empty() {
            let n = self.first.trim().parse::<usize>().unwrap_or(1) + nth;
            let (mut out, mut it) = (String::new(), self.pattern.chars().peekable());
            while let Some(c) = it.next() {
                match c {
                    '*' => out.push_str(&s),
                    '#' => {
                        let mut width = 1;
                        while it.next_if_eq(&'#').is_some() {
                            width += 1;
                        }
                        out.push_str(&format!("{n:0width$}"));
                    }
                    c => out.push(c),
                }
            }
            s = out;
        }
        match self.case {
            Case::Keep => {}
            Case::Lower => s = s.to_lowercase(),
            Case::Upper => s = s.to_uppercase(),
        }
        s + ext
    }
}
/// Replace without looking at the case.
fn swap(s: &str, find: &str, with: &str) -> String {
    let (c, f): (Vec<char>, Vec<char>) = (s.chars().collect(), find.chars().collect());
    let same = |a: char, b: char| a == b || a.to_lowercase().eq(b.to_lowercase());
    let (mut out, mut i) = (String::new(), 0);
    while i < c.len() {
        if i + f.len() <= c.len() && f.iter().zip(&c[i..]).all(|(a, b)| same(*a, *b)) {
            out.push_str(with);
            i += f.len();
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}
/// Whether Windows takes this as a name.
pub fn good_name(n: &str) -> bool {
    !n.trim().is_empty() && n != "." && n != ".." && !n.ends_with([' ', '.']) && !n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) && !n.chars().any(char::is_control)
}
/// Which of the new names cannot be given: not a name, twice the same, or taken by somebody else.
/// Each item is the folder, the old name and the new one.
pub fn clashes(v: &[(String, String, String)], taken: impl Fn(&str, &str) -> bool) -> Vec<bool> {
    let key = |d: &str, n: &str| join(d, n).to_lowercase();
    let old: HashSet<String> = v.iter().map(|x| key(&x.0, &x.1)).collect();
    let mut n: HashMap<String, usize> = HashMap::new();
    v.iter().for_each(|x| *n.entry(key(&x.0, &x.2)).or_default() += 1);
    v.iter().map(|x| !good_name(&x.2) || n[&key(&x.0, &x.2)] > 1 || (!old.contains(&key(&x.0, &x.2)) && taken(&x.0, &x.2))).collect()
}

pub fn size_text(n: u64, ru: bool) -> String {
    const EN: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    const RU: [&str; 5] = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
    let (mut v, mut i) = (n as f64, 0);
    while v >= 999.5 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    let s = if i == 0 || v >= 99.95 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {}", if ru { s.replace('.', ",") } else { s }, if ru { RU[i] } else { EN[i] })
}
/// Days since 1970 to year, month and day, after Howard Hinnant.
pub fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}
/// `26.12.2026 14:05`.
pub fn date_text(secs: i64) -> String {
    if secs <= 0 {
        return String::new();
    }
    let (days, rest) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let (y, m, d) = civil(days);
    format!("{d:02}.{m:02}.{y} {:02}:{:02}", rest / 3600, rest / 60 % 60)
}

/// Folders on the favourites bar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fav {
    pub name: String,
    pub path: String,
    /// Not a folder but a set of tabs that open together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<Box<TabSet>>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabSet {
    pub dual: bool,
    pub tabs: [Vec<SavedTab>; 2],
    pub active: [usize; 2],
}
/// Folders that a new project begins with. Those further in are written with their way: `A\\B`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub name: String,
    pub folders: Vec<String>,
}
/// Favourites kept by Directory Opus, so that nobody has to collect them again.
pub fn opus(xml: &str) -> Vec<Fav> {
    let plain = |s: &str| s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    let mut v: Vec<Fav> = vec![];
    for part in xml.split("<path label=\"").skip(1) {
        let Some((name, rest)) = part.split_once('"') else { continue };
        let rest = rest.split("</path>").next().unwrap_or("");
        let path = rest.split_once("<pathstring>").and_then(|(_, r)| r.split_once("</pathstring>")).map(|(p, _)| tidy(&plain(p)));
        // Anything else is a place of the shell's; the only common one is the computer itself.
        let Some(path) = path.or_else(|| (name == "This PC").then(String::new)) else { continue };
        if !v.iter().any(|f| f.path.eq_ignore_ascii_case(&path)) {
            v.push(Fav { name: plain(name), path, set: None });
        }
    }
    v
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTab {
    pub path: String,
    pub sort: Sort,
    pub grid: bool,
    #[serde(skip_serializing_if = "is_none")]
    pub group: Group,
    /// Cannot be closed by accident.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}
fn is_none(g: &Group) -> bool {
    *g == Group::None
}
/// How a list is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shape {
    pub sort: Sort,
    pub grid: bool,
    pub group: Group,
}
/// Two folders that open side by side. With a slash in them they are these two; otherwise any two
/// of these names in the same folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pair(pub String, pub String);
impl Pair {
    pub fn of(a: &str, b: &str) -> Pair {
        if parent(a).eq_ignore_ascii_case(&parent(b)) && !parent(a).is_empty() {
            Pair(name_of(a).into(), name_of(b).into())
        } else {
            Pair(a.into(), b.into())
        }
    }
    /// What belongs beside this folder.
    pub fn beside(&self, p: &str) -> Option<String> {
        if self.0.contains('\\') {
            return self.0.eq_ignore_ascii_case(p).then(|| self.1.clone());
        }
        (!parent(p).is_empty() && name_of(p).to_lowercase() == self.0.to_lowercase()).then(|| join(&parent(p), &self.1))
    }
}
/// What folders and drives look like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Folders {
    /// As Windows has them.
    #[default]
    Usual,
    /// In the accent of the shell.
    Accent,
    Grey,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// `None` until the first start.
    pub favourites: Option<Vec<Fav>>,
    pub tree: bool,
    pub view: bool,
    pub dual: bool,
    pub tree_width: f32,
    pub view_width: f32,
    /// The share of the first list.
    pub split: f32,
    /// Size, kind, date.
    pub columns: [f32; 3],
    pub cell: f32,
    /// How large the words are in the lists, and in the tree; 1 is usual.
    pub list_text: f32,
    pub tree_text: f32,
    pub hidden: bool,
    pub folders: Folders,
    /// A second colour for arrows, bars and edges.
    pub contrast: bool,
    /// Columns for films, in folders that have some.
    pub films: bool,
    /// Files that are versions of each other in a pale colour of their own.
    pub versions: bool,
    /// Compare every copy with its original.
    pub verify: bool,
    /// How loud films and sounds are in the preview, 0 to 1, whether they are silent, and whether they begin anew.
    pub loud: f32,
    pub mute: bool,
    pub again: bool,
    pub templates: Vec<Template>,
    /// What is looked at fills the screen.
    pub look_full: bool,
    /// How folders are shown, by their paths in small letters, the last changed one at the end.
    pub shapes: Vec<(String, Shape)>,
    /// How all the others are.
    pub usual: Shape,
    pub pairs: Vec<Pair>,
    /// Searches with their conditions, as they are typed.
    pub searches: Vec<String>,
    /// Rules for renaming that were kept.
    pub rules: Vec<Rule>,
    /// Folders that stand on top of the tree.
    pub pins: Vec<String>,
    /// Files put aside to be taken somewhere together.
    pub shelf: Vec<String>,
    /// After a program was removed, its traces in the registry are looked for, too.
    pub registry: bool,
    /// There is one window, and all that would open another one opens a tab in it.
    pub single: bool,
    /// The desktop, downloads and the like were put among them. Taken out again, they stay out.
    pub homely: bool,
    /// Folders seen lately, the last one first.
    pub recent: Vec<String>,
    /// Folders whose tabs were closed, the last one first; whether they are listed below the tree, and how high.
    pub shut: Vec<String>,
    pub shut_on: bool,
    pub shut_share: f32,
    pub tabs: [Vec<SavedTab>; 2],
    pub active: [usize; 2],
    /// Left, top, width, height in pixels.
    pub place: Option<[i32; 4]>,
    pub maximized: bool,
    /// The guide was seen, or there was no need for it: whoever has used this before knows their way.
    #[serde(default = "yes")]
    pub guided: bool,
}
fn yes() -> bool {
    true
}
impl Default for Saved {
    fn default() -> Self {
        Saved {
            favourites: None,
            tree: true,
            view: true,
            dual: false,
            tree_width: 230.0,
            view_width: 340.0,
            split: 0.5,
            columns: [84.0, 96.0, 128.0],
            cell: 140.0,
            list_text: 1.0,
            tree_text: 1.0,
            hidden: false,
            folders: Folders::Usual,
            contrast: true,
            films: true,
            versions: true,
            verify: false,
            loud: 1.0,
            mute: false,
            again: false,
            look_full: true,
            templates: vec![Template { name: "Video".into(), folders: ["SOURCE", "RENDER", "PROJECT"].map(String::from).into() }],
            shapes: vec![],
            usual: Shape::default(),
            pairs: vec![],
            searches: vec![],
            rules: vec![],
            pins: vec![],
            shelf: vec![],
            registry: false,
            single: false,
            homely: false,
            recent: vec![],
            shut: vec![],
            shut_on: true,
            shut_share: 0.25,
            tabs: Default::default(),
            active: [0; 2],
            place: None,
            maximized: false,
            guided: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_next_project_has_the_next_number() {
        let n = |v: &[&str]| next_number(v.iter().copied());
        assert_eq!(n(&["AB-011-ONE", "AB-012-TWO", "AB-009-OLD", "notes"]).as_deref(), Some("AB-013-"));
        assert_eq!(n(&["Clip 98", "clip 99"]).as_deref(), Some("clip 100"));
        assert_eq!(n(&["A_01_x", "B-1", "B-2", "2026-01", "Фильм_07", "фильм_08_б"]).as_deref(), Some("фильм_09_"));
        assert_eq!(n(&["A-01"]), None);
        assert_eq!(n(&[]), None);
    }
    #[test]
    fn notes_go_with_their_files() {
        let mut n = Notes::default();
        n.set(r"C:\A\film.mov", "  sent to\n the client ");
        assert_eq!(n.of(r"c:\a\FILM.mov"), Some("sent to the client"));
        assert!(n.moved(&[(r"C:\A".into(), r"D:\B".into())]));
        assert_eq!((n.of(r"C:\A\film.mov"), n.of(r"D:\B\film.mov")), (None, Some("sent to the client")));
        n.set(r"D:\B\film.mov", " ");
        assert_eq!(n, Notes::default());
    }
    fn e(path: &str, folder: bool, size: u64) -> Rc<Entry> {
        Rc::new(Entry { name: name_of(path).into(), path: path.into(), folder, size, ..Default::default() })
    }
    #[test]
    fn numbers_are_numbers() {
        let mut v = vec!["shot 10", "Shot 9", "shot 009b", "a", "Б", "а"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["a", "Shot 9", "shot 009b", "shot 10", "а", "Б"]);
    }
    #[test]
    fn paths() {
        assert_eq!(parent(r"C:\a\b"), r"C:\a");
        assert_eq!(parent(r"C:\a"), r"C:\");
        assert_eq!(parent(r"C:\"), "");
        assert_eq!(parent(r"\\nas\work\x"), r"\\nas\work");
        assert_eq!(parent(r"\\nas\work"), "");
        assert_eq!(tidy("\"D:/x/\" "), r"D:\x");
        assert_eq!(tidy("d:"), r"d:\");
        assert_eq!(tidy(r"C:\"), r"C:\");
        assert_eq!(join(r"C:\", "a"), r"C:\a");
        assert_eq!(crumbs(r"C:\a\b").iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["C:", "a", "b"]);
        assert!(within(r"C:\A\b", r"c:\a") && within(r"C:\a", r"C:\") && !within(r"C:\ab", r"C:\a"));
    }
    #[test]
    fn patterns() {
        assert_eq!(hits("Cut CUT_cu.mov", "cut"), [(0, 3), (4, 7)]);
        assert_eq!(hits("Ёлка и ёлка", "ёлка"), [(0, 4), (7, 11)]);
        assert_eq!(hits("aaa", "aa"), [(0, 2)]);
        assert!(hits("abc", "").is_empty() && hits("a", "ab").is_empty() && hits("a b", "ab").is_empty());
        assert!(matches("CLIP_001.MP4", "*.mp4") && matches("a.mov", "*.mp4;*.mov") && !matches("a.mp4x", "*.mp4"));
        assert!(matches("Pale Vox final", "vox pale") && matches("abc", "a?c") && !matches("abc", "b?"));
    }
    #[test]
    fn folders_open_inside_the_list() {
        let mut d = Dirs::new();
        d.insert("C:\\".into(), Dir { items: vec![e(r"C:\z.txt", false, 5), e(r"C:\b", true, 0), e(r"C:\a.txt", false, 9)], error: None });
        d.insert(r"C:\b".into(), Dir { items: vec![e(r"C:\b\in.txt", false, 1)], error: None });
        let (mut open, facts) = (HashSet::new(), Facts::default());
        let names = |open: &HashSet<String>, filter: &str, sort| {
            rows("C:\\", &Want { dirs: &d, open, sort, filter, hidden: false, facts: &facts, only: None, now: 0 }).iter().map(|r| format!("{}{}", "-".repeat(r.depth), r.e.name)).collect::<Vec<_>>()
        };
        assert_eq!(names(&open, "", Sort::default()), ["b", "a.txt", "z.txt"]);
        assert_eq!(names(&open, "", Sort { col: Col::Size, down: true }), ["b", "a.txt", "z.txt"]);
        open.insert(r"C:\b".into());
        assert_eq!(names(&open, "", Sort { col: Col::Name, down: true }), ["b", "-in.txt", "z.txt", "a.txt"]);
        assert_eq!(names(&open, "in", Sort::default()), ["b", "-in.txt"]);
    }
    #[test]
    fn pairs() {
        let p = Pair::of(r"F:\W\A\SOURCE", r"F:\W\A\RENDER");
        assert_eq!(p.beside(r"D:\B\source").as_deref(), Some(r"D:\B\RENDER"));
        assert_eq!(p.beside(r"D:\B\RENDER"), None);
        let p = Pair::of(r"F:\W", r"D:\Backup\W");
        assert_eq!((p.beside(r"f:\w").as_deref(), p.beside(r"C:\W")), (Some(r"D:\Backup\W"), None));
    }
    #[test]
    fn many_names() {
        let r = Rule { find: "img".into(), with: "shot".into(), pattern: "*_###".into(), first: "7".into(), ..Default::default() };
        assert_eq!(r.apply("IMG a.JPG", false, 1), "shot a_008.JPG");
        assert_eq!(Rule { case: Case::Lower, ..Default::default() }.apply("ФАЙЛ.TXT", false, 0), "файл.TXT");
        assert_eq!(Rule::default().apply("v1.2 folder", true, 0), "v1.2 folder");
        let v = |a: &str, b: &str| ("C:\\".to_string(), a.to_string(), b.to_string());
        // Two that change places are fine; a stranger's name is not.
        assert_eq!(clashes(&[v("a", "b"), v("b", "a"), v("c", "d"), v("e", "f:"), v("g", "h"), v("i", "H")], |_, n| n == "d" || n == "b"), [false, false, true, true, true, true]);
    }
    #[test]
    fn labels_go_along() {
        let mut l = Labels::default();
        l.set(r"C:\A\in\x.mp4", 2);
        l.set(r"C:\AB", 1);
        assert!(!l.moved(&[(r"C:\Z".into(), r"C:\Y".into())]));
        assert!(l.moved(&[(r"C:\a".into(), r"D:\Проект".into())]));
        assert_eq!((l.of(r"d:\проект\IN\x.mp4"), l.of(r"C:\A\in\x.mp4"), l.of(r"C:\ab")), (2, 0, 1));
        let s = serde_json::to_string(&l).unwrap();
        assert_eq!(serde_json::from_str::<Labels>(&s).unwrap(), l);
        l.set(r"C:\AB", 0);
        assert_eq!(l.of(r"C:\AB"), 0);
    }
    #[test]
    fn places_by_name() {
        let v = [r"F:\WORK\OLD RENDER", r"F:\RENDER\DEMO", r"F:\WORK\TOM\RENDER", r"F:\WORK\TOM"].map(String::from);
        assert_eq!(places(&v, "ren"), [v[2].clone(), v[0].clone(), v[1].clone()]);
        assert_eq!(places(&v, "tom ren"), [v[2].clone()]);
        assert_eq!(places(&v, ""), v);
    }
    #[test]
    fn films_in_order() {
        let mut v = vec![e(r"C:\a.mp4", false, 1), e(r"C:\b.mp4", false, 1), e(r"C:\c.txt", false, 1)];
        let mut f = Facts::default();
        f.films.insert(film_key(&v[0]), Film { ms: 65_000, w: 1920, h: 1080, fps: 25_000 });
        f.films.insert(film_key(&v[1]), Film { ms: 9_000, w: 3840, h: 2160, fps: 23_976 });
        let names = |v: &[Rc<Entry>]| v.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        order(&mut v, Sort { col: Col::Length, down: true }, &f);
        assert_eq!(names(&v), ["a.mp4", "b.mp4", "c.txt"]);
        order(&mut v, Sort { col: Col::Frame, down: true }, &f);
        assert_eq!(names(&v), ["b.mp4", "a.mp4", "c.txt"]);
        assert_eq!((clock(65_000), clock(7_384_000), fps_text(23_976), fps_text(25_000)), ("1:05".into(), "2:03:04".into(), "23.98".into(), "25".into()));
    }
    #[test]
    fn texts() {
        assert_eq!((size_text(0, false), size_text(1536, true), size_text(1023, false), size_text(5 << 30, false)), ("0 B".into(), "1,5 КБ".into(), "1.0 KB".into(), "5.0 GB".into()));
        assert_eq!(date_text(951_782_400 + 3661), "29.02.2000 01:01");
    }
    #[test]
    fn favourites_of_opus() {
        let x = r#"<folder label="F"><path label="This PC"><dir><pidl>?A</pidl></dir></path><path label="A &amp; B"><dir><pathstring>F:\A &amp; B</pathstring></dir></path><path label="again"><dir><pathstring>f:\a &amp; b\</pathstring></dir></path></folder>"#;
        assert_eq!(opus(x), [Fav { name: "This PC".into(), ..Default::default() }, Fav { name: "A & B".into(), path: r"F:\A & B".into(), set: None }]);
    }
}
