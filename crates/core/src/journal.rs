//! What a day went into: which program was in front from when until when, and on which project.
//! It stays in one file on this computer.
use crate::date::Date;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Span {
    /// Local time in seconds.
    pub from: i64,
    pub to: i64,
    pub app: String,
    /// Empty if the window did not say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Journal(pub Vec<Span>);

/// A glance at another window is not worth a line of its own; there would be thousands of them.
const GLANCE: i64 = 20;
/// A shorter break does not divide the same work.
const JOIN: i64 = 90;
const KEEP: i64 = 60 * 86400;

impl Journal {
    pub fn add(&mut self, s: Span) {
        if s.to <= s.from {
            return;
        }
        // Going back to the same work after a glance goes on with it.
        if self.0.last().is_some_and(|l| l.to - l.from < GLANCE && s.from > l.to - 2 && (l.app != s.app || l.project != s.project)) {
            self.0.pop();
        }
        match self.0.last_mut() {
            Some(l) if l.app == s.app && l.project == s.project && s.from - l.to <= JOIN && s.from >= l.from && s.to.div_euclid(86400) == l.from.div_euclid(86400) => l.to = l.to.max(s.to),
            _ => self.0.push(s),
        }
        let old = self.0.last().map_or(0, |l| l.to - KEEP);
        if self.0.first().is_some_and(|f| f.to < old) {
            self.0.retain(|x| x.to >= old);
        }
    }
    pub fn day(&self, d: Date) -> impl Iterator<Item = &Span> {
        let from = d.days() * 86400;
        self.0.iter().filter(move |s| (from..from + 86400).contains(&s.from))
    }
    /// The projects of a day and the time spent on each, the longest first.
    pub fn projects(&self, d: Date) -> Vec<(&str, i64)> {
        let mut v: Vec<(&str, i64)> = vec![];
        for s in self.day(d).filter(|s| !s.project.is_empty()) {
            match v.iter_mut().find(|x| x.0 == s.project) {
                Some(x) => x.1 += s.to - s.from,
                None => v.push((&s.project, s.to - s.from)),
            }
        }
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v
    }
}

/// Files that are projects by themselves.
const FILES: [&str; 12] = ["prproj", "aep", "aepx", "psd", "psb", "ai", "blend", "drp", "c4d", "veg", "indd", "als"];

/// The project a window is about, from its title or the path it shows: the folder with a code such
/// as `AB-CDE-012-NAME` in its name, or else the file of an editing program.
pub fn project(title: &str) -> Option<String> {
    let parts = || title.split(['\\', '/', '"', '|', '•', '—', '–']).flat_map(|p| p.split(" - ")).map(|p| p.trim().trim_end_matches('*').trim());
    if let Some(c) = parts().flat_map(|p| p.split_whitespace()).find_map(code) {
        return Some(c.into());
    }
    parts().find_map(|p| {
        let (name, ext) = p.rsplit_once('.')?;
        let ext: String = ext.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        (!name.is_empty() && FILES.contains(&ext.to_lowercase().as_str())).then(|| name.to_string())
    })
}
/// Letters, more letters or digits, a number, and maybe more, with hyphens between them.
fn code(word: &str) -> Option<&str> {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric());
    let w = w.rsplit_once('.').filter(|e| e.1.len() <= 7 && !e.1.contains('-')).map_or(w, |e| e.0);
    let v: Vec<_> = w.split(['-', '_']).collect();
    let capitals = |s: &str| (2..=5).contains(&s.len()) && s.chars().all(|c| c.is_ascii_uppercase());
    let number = |s: &str| (2..=4).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit());
    let at = v.iter().position(|s| number(s))?;
    ((at >= 2 || at == 1 && v.len() > 2) && w.contains('-') && v[..at].iter().all(|s| capitals(s))).then_some(w)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_project() {
        let p = |s: &str| project(s);
        assert_eq!(p(r"Adobe Premiere Pro 2026 - D:\JOBS\AB\AB-CDE-012-DEMO\cut_v3.prproj *").as_deref(), Some("AB-CDE-012-DEMO"));
        assert_eq!(p(r"Adobe After Effects - D:\x\Титры.aep *").as_deref(), Some("Титры"));
        assert_eq!(p("poster.psd @ 50% (RGB/8)").as_deref(), Some("poster"));
        assert_eq!(p("AB-CDE-012-DEMO").as_deref(), Some("AB-CDE-012-DEMO"));
        for s in ["Inbox (3) - Mail", "UTF-8 notes.txt", "COVID-19 news", "", "2026-12-24"] {
            assert_eq!(p(s), None, "{s}");
        }
    }
    #[test]
    fn work_that_goes_on_is_one_piece() {
        let s = |from, to, app: &str, project: &str| Span { from, to, app: app.into(), project: project.into() };
        let mut j = Journal::default();
        for x in [s(100, 160, "a", "x"), s(170, 230, "a", "x"), s(230, 290, "b", "x"), s(290, 330, "b", ""), s(900, 960, "b", ""), s(960, 950, "b", "")] {
            j.add(x);
        }
        assert_eq!(j.0.len(), 4);
        assert_eq!((j.0[0].from, j.0[0].to), (100, 230));
        let day = Date::of(0);
        assert_eq!(j.projects(day), [("x", 190)]);
        j.add(s(KEEP + 500, KEEP + 600, "c", ""));
        assert_eq!(j.0[0].from, 900);
        // Looked at something else for a moment.
        let mut j = Journal::default();
        for x in [s(0, 300, "a", "x"), s(300, 306, "b", ""), s(306, 309, "c", ""), s(309, 600, "a", "x")] {
            j.add(x);
        }
        assert_eq!(j.0, [s(0, 600, "a", "x")]);
    }
}
