//! What a day went into: which program was in front from when until when, and on which project.
//! It stays in one file on this computer.
use crate::date::Date;
use crate::store::ScreenTime;
use serde::{Deserialize, Serialize};

/// What time can be spent on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Work,
    Chats,
    Leisure,
    Web,
    Other,
}
impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Work, Kind::Chats, Kind::Leisure, Kind::Web, Kind::Other];
    /// The next one to choose for a program. Only a browser can be just a browser.
    pub fn next(self, app: &str) -> Kind {
        let k = Self::ALL[(self as usize + 1) % Self::ALL.len()];
        if k == Kind::Web && !browser(app) {
            Kind::Other
        } else {
            k
        }
    }
}
/// What somebody said about a program goes before every guess.
pub type Said = [(String, Kind)];

const BROWSERS: [&str; 10] = ["opera", "chrome", "firefox", "msedge", "microsoftedge", "brave", "vivaldi", "yandexbrowser", "browser", "librewolf"];
/// Parts of the names of programs, and whole words of them.
const WORK: [&str; 30] = [
    "adobe",
    "premiere",
    "afterfx",
    "photoshop",
    "illustrator",
    "indesign",
    "audition",
    "resolve",
    "blender",
    "cinema 4d",
    "figma",
    "notion",
    "obsidian",
    "shelly.files",
    "powerpnt",
    "devenv",
    "terminal",
    "powershell",
    "claude",
    "chatgpt",
    "codex",
    "reaper",
    "ableton",
    "dopus",
    "windirstat",
    "notepad",
    "unity",
    "unreal",
    "handbrake",
    "obs64",
];
const WORK_WORDS: [&str; 7] = ["code", "excel", "word", "winword", "cursor", "capcut", "shade"];
const CHATS: [&str; 13] = ["telegram", "slack", "discord", "whatsapp", "viber", "skype", "teams", "zoom", "outlook", "thunderbird", "signal", "messenger", "windowscommunicationsapps"];
const LEISURE: [&str; 17] = [
    r"steamapps\common",
    r"\steam.exe",
    "epicgames",
    "epic games",
    "battle.net",
    "riot games",
    "gog galaxy",
    "spotify",
    "vlc",
    "mpc-hc",
    "potplayer",
    "mpv.exe",
    "netflix",
    "itunes",
    "twitch",
    "zunevideo",
    "zunemusic",
];
fn browser(app: &str) -> bool {
    let app = app.to_lowercase();
    let name = app.rsplit(['\\', '/']).next().unwrap_or(&app);
    BROWSERS.iter().any(|b| name.contains(b))
}
/// Whether saying something else about the program would move this part of its time.
pub fn movable(app: &str, kind: Kind, said: &Said) -> bool {
    !browser(app) || Span::plain(app).kind(said) == kind
}
/// By the name of the program alone.
fn guess(app: &str) -> Kind {
    let app = app.to_lowercase();
    let name = app.rsplit(['\\', '/']).next().unwrap_or(&app);
    let words = || name.split(|c: char| !c.is_alphanumeric());
    // The folder tells more than the name for some, but it says nothing about what is in the folder of a browser.
    if browser(&app) {
        Kind::Web
    } else if CHATS.iter().any(|x| name.contains(x)) {
        Kind::Chats
    } else if WORK.iter().any(|x| name.contains(x)) || words().any(|w| WORK_WORDS.contains(&w)) {
        Kind::Work
    } else if LEISURE.iter().any(|x| app.contains(x)) {
        Kind::Leisure
    } else {
        Kind::Other
    }
}
/// What a page in a browser is for, by the name of the site at the end of its title.
pub fn site(app: &str, title: &str) -> Option<Kind> {
    const SITES: [(Kind, &[&str]); 3] = [
        (
            Kind::Work,
            &[
                "google docs",
                "google sheets",
                "google slides",
                "google drive",
                "google документы",
                "google таблицы",
                "google презентации",
                "google диск",
                "youtube studio",
                "figma",
                "notion",
                "clickup",
                "trello",
                "jira",
                "asana",
                "github",
                "gitlab",
                "frame.io",
                "artlist",
                "envato",
                "epidemic sound",
                "canva",
                "miro",
                "dropbox",
                "chatgpt",
                "claude",
                "gemini",
                "stack overflow",
            ],
        ),
        (Kind::Chats, &["telegram", "whatsapp", "discord", "slack", "gmail", "messenger", "google meet", "outlook", "proton mail", "яндекс почта"]),
        (
            Kind::Leisure,
            &[
                "youtube",
                "twitch",
                "netflix",
                "кинопоиск",
                "tiktok",
                "instagram",
                "reddit",
                "facebook",
                "vk",
                "вконтакте",
                "vk видео",
                "rutube",
                "spotify",
                "soundcloud",
                "disney+",
                "hbo max",
                "prime video",
                "pinterest",
                "x",
                "steam",
            ],
        ),
    ];
    if !browser(app) {
        return None;
    }
    let title = title.to_lowercase();
    const BETWEEN: [&str; 7] = [" - ", " — ", " – ", " | ", " • ", " · ", " / "];
    let parts = BETWEEN.iter().fold(vec![title.as_str()], |v, s| v.into_iter().flat_map(|p| p.split(s)).collect());
    parts.iter().rev().find_map(|p| SITES.iter().find(|s| s.1.contains(&p.trim())).map(|s| s.0))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Span {
    /// Local time in seconds.
    pub from: i64,
    pub to: i64,
    pub app: String,
    /// Empty if the window did not say.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project: String,
    /// What the window itself was for, when that was known: a site, a game.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
}
impl Span {
    pub fn kind(&self, said: &Said) -> Kind {
        let own = said.iter().find(|s| s.0 == self.app).map(|s| s.1);
        let seen = (!self.project.is_empty()).then_some(Kind::Work).or(self.kind);
        // A browser is for everything, so what is in it counts for more than what was said about it.
        let first = if browser(&self.app) { seen.or(own) } else { own.or(seen) };
        first.unwrap_or_else(|| guess(&self.app))
    }
    /// Of a program about which nothing else is known.
    fn plain(app: &str) -> Span {
        Span { from: 0, to: 0, app: app.into(), project: String::new(), kind: None }
    }
    fn same(&self, o: &Span) -> bool {
        self.app == o.app && self.project == o.project && self.kind == o.kind
    }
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
        if self.0.last().is_some_and(|l| l.to - l.from < GLANCE && s.from > l.to - 2 && !l.same(&s)) {
            self.0.pop();
        }
        match self.0.last_mut() {
            Some(l) if l.same(&s) && s.from - l.to <= JOIN && s.from >= l.from && s.to.div_euclid(86400) == l.from.div_euclid(86400) => l.to = l.to.max(s.to),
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
    /// The projects of some days and the time spent on each, the longest first.
    pub fn projects(&self, days: &[Date]) -> Vec<(&str, i64)> {
        let mut v: Vec<(&str, i64)> = vec![];
        for s in days.iter().flat_map(|d| self.day(*d)).filter(|s| !s.project.is_empty()) {
            match v.iter_mut().find(|x| x.0 == s.project) {
                Some(x) => x.1 += s.to - s.from,
                None => v.push((&s.project, s.to - s.from)),
            }
        }
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v
    }
    /// The time of a day by program and by what it was for. The times are those of `screen`, which
    /// counts every glance; the journal says how they divide.
    pub fn uses(&self, screen: &ScreenTime, d: Date, said: &Said) -> Vec<(String, Kind, i64)> {
        let mut out = vec![];
        for (app, secs) in screen.top(d, usize::MAX) {
            let mut by = [0i64; 5];
            self.day(d).filter(|s| s.app == app).for_each(|s| by[s.kind(said) as usize] += s.to - s.from);
            let all: i64 = by.iter().sum();
            if all == 0 {
                by[Span::plain(&app).kind(said) as usize] = 1;
            }
            let (all, mut left) = (all.max(1), secs);
            let last = by.iter().rposition(|n| *n > 0).unwrap_or(0);
            for k in Kind::ALL.into_iter().filter(|k| by[*k as usize] > 0) {
                let n = if k as usize == last { left } else { secs * by[k as usize] / all };
                left -= n;
                out.push((app.clone(), k, n));
            }
        }
        out
    }
    /// What was done one after the other, the latest first. Moments are left out.
    pub fn feed(&self, d: Date, said: &Said) -> Vec<(Span, Kind)> {
        let mut v: Vec<(Span, Kind)> = vec![];
        for s in self.day(d).filter(|s| s.to - s.from >= 60) {
            let k = s.kind(said);
            match v.last_mut() {
                Some((l, was)) if *was == k && l.app == s.app && l.project == s.project && s.from - l.to < 300 => l.to = s.to,
                _ => v.push((s.clone(), k)),
            }
        }
        v.reverse();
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
    fn work_and_leisure_are_told_apart() {
        let games = r"X:\SteamLibrary\steamapps\common\Some Game\game.exe";
        let opera = "OperaSoftware.OperaGXWebBrowser.1";
        for (app, k) in [
            (r"{6D80}\Adobe\Adobe Premiere Pro 2026\Adobe Premiere Pro.exe", Kind::Work),
            (games, Kind::Leisure),
            (r"X:\SteamLibrary\steamapps\common\Blender\blender.exe", Kind::Work),
            ("Telegram.TelegramDesktop", Kind::Chats),
            (r"{7C5A}\Steam\Steam.exe", Kind::Leisure),
            ("SpotifyAB.SpotifyMusic_z!Spotify", Kind::Leisure),
            (opera, Kind::Web),
            (r"C:\x\password.exe", Kind::Other),
        ] {
            assert_eq!(guess(app), k, "{app}");
        }
        assert_eq!(site(opera, "(2) A film - YouTube - Opera"), Some(Kind::Leisure));
        assert_eq!(site(opera, "Script - Google Docs"), Some(Kind::Work));
        assert_eq!(site(opera, "How YouTube works - Encyclopedia"), None);
        assert_eq!(site(games, "YouTube"), None);
        assert_eq!((Kind::Leisure.next(opera), Kind::Leisure.next(games), Kind::Other.next(games)), (Kind::Web, Kind::Other, Kind::Work));
        let s = |app: &str, project: &str, kind| Span { from: 0, to: 9, app: app.into(), project: project.into(), kind };
        let said = [(opera.to_string(), Kind::Work), (games.to_string(), Kind::Other)];
        assert_eq!(s(opera, "", Some(Kind::Leisure)).kind(&said), Kind::Leisure);
        assert_eq!(s(opera, "", None).kind(&said), Kind::Work);
        assert_eq!(s(games, "", Some(Kind::Leisure)).kind(&said), Kind::Other);
    }
    #[test]
    fn no_second_is_lost_when_time_is_divided() {
        let day = Date::of(0);
        let (mut screen, mut j) = (ScreenTime::default(), Journal::default());
        screen.add(day, "opera", 1000);
        screen.add(day, "telegram", 50);
        for (from, to, kind) in [(0, 100, Some(Kind::Leisure)), (100, 300, Some(Kind::Work)), (300, 399, None)] {
            j.add(Span { from, to, app: "opera".into(), project: String::new(), kind });
        }
        let u = j.uses(&screen, day, &[]);
        assert_eq!(u.iter().map(|x| x.2).sum::<i64>(), 1050);
        assert!(u.contains(&("opera".into(), Kind::Work, 501)) && u.contains(&("telegram".into(), Kind::Chats, 50)), "{u:?}");
        assert_eq!(j.feed(day, &[]).len(), 3);
    }
    #[test]
    fn work_that_goes_on_is_one_piece() {
        let s = |from, to, app: &str, project: &str| Span { from, to, app: app.into(), project: project.into(), kind: None };
        let mut j = Journal::default();
        for x in [s(100, 160, "a", "x"), s(170, 230, "a", "x"), s(230, 290, "b", "x"), s(290, 330, "b", ""), s(900, 960, "b", ""), s(960, 950, "b", "")] {
            j.add(x);
        }
        assert_eq!(j.0.len(), 4);
        assert_eq!((j.0[0].from, j.0[0].to), (100, 230));
        let day = Date::of(0);
        assert_eq!(j.projects(&[day]), [("x", 190)]);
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
