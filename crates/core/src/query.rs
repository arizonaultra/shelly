//! What is typed to narrow a list down or to search: words, and conditions such as
//! `type:video size:>100mb date:week`, in English or in Russian.
use crate::files::{extension, matches, Entry};

#[derive(Clone, Debug, PartialEq)]
pub enum Class {
    Folder,
    Film,
    Sound,
    Picture,
    Text,
    Archive,
    /// Files with this extension.
    Ext(String),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub words: String,
    pub kind: Option<Class>,
    /// Bytes; nought is no limit.
    pub min: u64,
    pub max: u64,
    /// Changed within so many days, today being the first one.
    pub days: Option<u32>,
}

const NAMES: [(Class, &str, &str); 6] = [
    (Class::Folder, "folder", "папка"),
    (Class::Film, "video", "видео"),
    (Class::Sound, "audio", "звук"),
    (Class::Picture, "image", "картинка"),
    (Class::Text, "document", "документ"),
    (Class::Archive, "archive", "архив"),
];
const DAYS: [(u32, &str, &str); 4] = [(1, "today", "сегодня"), (7, "week", "неделя"), (30, "month", "месяц"), (365, "year", "год")];
const UNITS: [(&str, &str); 4] = [("kb", "кб"), ("mb", "мб"), ("gb", "гб"), ("tb", "тб")];

impl Class {
    pub fn has(&self, ext: &str) -> bool {
        let one = |v: &[&str]| v.contains(&ext);
        match self {
            Class::Folder => false,
            Class::Film => one(&["mp4", "mov", "mkv", "avi", "webm", "m4v", "wmv", "mpg", "mpeg", "mts", "m2ts", "mxf", "3gp", "braw", "r3d", "ts"]),
            Class::Sound => one(&["mp3", "wav", "aac", "m4a", "flac", "ogg", "opus", "wma", "aif", "aiff"]),
            Class::Picture => one(&["jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "heic", "avif", "svg", "psd", "ai", "exr", "tga", "dng", "cr2", "cr3", "nef", "arw", "ico"]),
            Class::Text => one(&["txt", "md", "pdf", "doc", "docx", "rtf", "odt", "xls", "xlsx", "csv", "ppt", "pptx", "srt", "vtt"]),
            Class::Archive => one(&["zip", "rar", "7z", "tar", "gz", "xz", "bz2", "iso"]),
            Class::Ext(x) => x == ext,
        }
    }
}
fn bytes(s: &str) -> Option<u64> {
    let at = s.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(s.len());
    let n: f64 = s[..at].replace(',', ".").parse().ok()?;
    let k = match &s[at..] {
        "" => 0,
        "b" | "б" => 0,
        u => UNITS.iter().position(|x| u == x.0 || u == x.1 || u.chars().eq(x.0.chars().take(1)) || u.chars().eq(x.1.chars().take(1)))? + 1,
    };
    Some((n * 1024f64.powi(k as i32)) as u64)
}
fn size_word(n: u64, ru: bool) -> String {
    let mut k = 0;
    let mut v = n;
    while k < 4 && v >= 1024 && v % 1024 == 0 {
        v /= 1024;
        k += 1;
    }
    match k {
        0 => v.to_string(),
        k => format!("{v}{}", if ru { UNITS[k - 1].1 } else { UNITS[k - 1].0 }),
    }
}

impl Query {
    pub fn parse(s: &str) -> Query {
        let mut q = Query::default();
        let mut words = vec![];
        let mut any = false;
        for w in s.split_whitespace() {
            let low = w.to_lowercase();
            let Some((what, rest)) = low.split_once(':') else {
                words.push(w);
                continue;
            };
            match what {
                "type" | "тип" => {
                    let known = NAMES.iter().find(|n| rest == n.1 || rest == n.2).map(|n| n.0.clone());
                    q.kind = known.or_else(|| (!rest.is_empty()).then(|| Class::Ext(rest.trim_start_matches('.').into())));
                }
                "size" | "размер" => {
                    if let Some(n) = rest.strip_prefix('<').and_then(bytes) {
                        q.max = n;
                    } else if let Some((a, b)) = rest.split_once('-') {
                        (q.min, q.max) = (bytes(a).unwrap_or(0), bytes(b).unwrap_or(0));
                    } else if let Some(n) = bytes(rest.trim_start_matches('>')) {
                        q.min = n;
                    }
                }
                "date" | "дата" => q.days = DAYS.iter().find(|d| rest == d.1 || rest == d.2).map(|d| d.0).or_else(|| rest.parse().ok()),
                _ => {
                    words.push(w);
                    continue;
                }
            }
            any = true;
        }
        // A pattern may have spaces of its own.
        q.words = if any { words.join(" ") } else { s.trim().into() };
        q
    }
    /// The way it would be typed.
    pub fn text(&self, ru: bool) -> String {
        let t = |en: &str, r: &str| if ru { r.to_string() } else { en.to_string() };
        let mut v = vec![];
        if !self.words.is_empty() {
            v.push(self.words.clone());
        }
        if let Some(k) = &self.kind {
            let name = match k {
                Class::Ext(x) => x.clone(),
                k => NAMES.iter().find(|n| n.0 == *k).map(|n| t(n.1, n.2)).unwrap_or_default(),
            };
            v.push(format!("{}:{name}", t("type", "тип")));
        }
        let size = t("size", "размер");
        match (self.min, self.max) {
            (0, 0) => {}
            (a, 0) => v.push(format!("{size}:>{}", size_word(a, ru))),
            (0, b) => v.push(format!("{size}:<{}", size_word(b, ru))),
            (a, b) => v.push(format!("{size}:{}-{}", size_word(a, ru), size_word(b, ru))),
        }
        if let Some(d) = self.days {
            let name = DAYS.iter().find(|x| x.0 == d).map_or(d.to_string(), |x| t(x.1, x.2));
            v.push(format!("{}:{name}", t("date", "дата")));
        }
        v.join(" ")
    }
    pub fn is_empty(&self) -> bool {
        *self == Query::default()
    }
    /// `now`: local seconds since 1970.
    pub fn fits(&self, e: &Entry, now: i64) -> bool {
        let kind = match &self.kind {
            None => true,
            Some(Class::Folder) => e.folder,
            Some(k) => !e.folder && k.has(&extension(&e.name)),
        };
        // The size of a folder is not known here.
        let size = (self.min == 0 && self.max == 0) || (!e.folder && e.size >= self.min && (self.max == 0 || e.size <= self.max));
        let date = self.days.is_none_or(|d| now.div_euclid(86400) - e.modified.div_euclid(86400) < d as i64);
        kind && size && date && (self.words.is_empty() || matches(&e.name, &self.words))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_798_372_800;
    fn e(name: &str, size: u64, days: i64) -> Entry {
        Entry { name: name.into(), size, modified: NOW - days * 86400, folder: size == 0, ..Default::default() }
    }
    #[test]
    fn words_alone_are_as_before() {
        let q = Query::parse(" *.mp4; a b.mov ");
        assert_eq!(q.words, "*.mp4; a b.mov");
        assert!(q.fits(&e("x.mp4", 1, 0), NOW) && !q.fits(&e("x.mkv", 1, 0), NOW));
        assert!(Query::parse("").is_empty() && Query::parse("").fits(&e("x", 0, 900), NOW));
        // Not a condition of ours.
        assert_eq!(Query::parse("a:b").words, "a:b");
    }
    #[test]
    fn conditions() {
        let q = Query::parse("Final type:video size:>1,5gb date:week");
        assert_eq!((q.words.as_str(), &q.kind, q.min, q.days), ("Final", &Some(Class::Film), 3 << 29, Some(7)));
        assert!(q.fits(&e("final cut.MOV", 2 << 30, 6), NOW));
        assert!(!q.fits(&e("final cut.MOV", 2 << 30, 7), NOW) && !q.fits(&e("final cut.MOV", 1 << 30, 0), NOW) && !q.fits(&e("final.png", 2 << 30, 0), NOW));
        assert_eq!(Query::parse("тип:видео размер:<100м дата:сегодня"), Query { kind: Some(Class::Film), max: 100 << 20, days: Some(1), ..Default::default() });
        assert!(Query::parse("type:.mov").fits(&e("a.MOV", 1, 0), NOW) && Query::parse("type:folder").fits(&e("a", 0, 0), NOW));
        // Half typed.
        assert!(Query::parse("size:").fits(&e("a", 0, 0), NOW) && Query::parse("type: date:").is_empty());
    }
    #[test]
    fn there_and_back() {
        for q in [
            Query { words: "a b".into(), kind: Some(Class::Sound), min: 10 << 20, max: 1 << 30, days: Some(30) },
            Query { kind: Some(Class::Ext("mxf".into())), max: 500, days: Some(12), ..Default::default() },
        ] {
            assert_eq!(Query::parse(&q.text(true)), q);
            assert_eq!(Query::parse(&q.text(false)), q);
        }
    }
}
