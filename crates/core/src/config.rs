//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// What the bar looks like: separate pieces of glass, one piece under all of them, or one from side to side;
    /// or a thin bar at the top and the apps in a dock at the bottom.
    Shape { Islands, Strip, Full, Mac }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// How the dock takes over from the small apps on the bar: they fly into it one after another, or
    /// they drop away and it comes from below.
    Arrive { Fly, Drop }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(
    /// When the colours are warmer and darker: from the evening until the morning, never, or at all times.
    Night { Evening, Off, Always }
);
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Lang { Auto, En, Pl, Ru });
impl Lang {
    /// The one to speak, where Windows speaks `system`.
    pub fn tongue(self, system: crate::i18n::Tongue) -> crate::i18n::Tongue {
        use crate::i18n::Tongue;
        match self {
            Lang::Auto => system,
            Lang::En => Tongue::En,
            Lang::Pl => Tongue::Pl,
            Lang::Ru => Tongue::Ru,
        }
    }
}
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    /// The mark and the name of the app in front. Only on the bar at the top that goes with a dock.
    Mark,
    /// The open apps, small, on the bar below a dock that is away.
    Tasks,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Mark,
        Island::Tasks,
    ];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status | Island::Mark | Island::Tasks)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub tools: Tools,
}

/// A look as one thing, to be put on with a click.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dress {
    pub theme: Theme,
    pub accent: String,
    pub glass: Glass,
    pub tint: f32,
    pub shape: Shape,
    #[serde(default)]
    pub coat: String,
}
impl Dress {
    /// The ready ones: what they are called and what they are.
    pub fn ready() -> Vec<(&'static str, Dress)> {
        let d = |name, theme, accent: &str, glass, tint, shape| (name, Dress { theme, accent: accent.into(), glass, tint, shape, coat: String::new() });
        vec![
            d("Violet", Theme::Dark, "#a78bfa", Glass::Live, 0.62, Shape::Mac),
            d("Graphite", Theme::Dark, "#ffffff", Glass::Solid, 0.9, Shape::Full),
            d("Ocean", Theme::Dark, "#38bdf8", Glass::Live, 0.5, Shape::Islands),
            d("Ember", Theme::Dark, "#fb923c", Glass::Live, 0.7, Shape::Strip),
            d("Forest", Theme::Dark, "#4ade80", Glass::Wallpaper, 0.7, Shape::Islands),
            d("Rose", Theme::Dark, "#f472b6", Glass::Wallpaper, 0.6, Shape::Mac),
            d("Milk", Theme::Light, "#6366f1", Glass::Live, 0.75, Shape::Mac),
        ]
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tools {
    /// Films of the screen have the sound of the computer.
    pub sound: bool,
    /// Places for a window that is dragged to the top of the screen, see `zones`.
    pub zones: bool,
    pub ways: String,
    /// After how many minutes without anybody the clock covers the screen; 0: never.
    pub rest: u32,
    /// Below the clock then lies a landscape, by the weather and the time of the day, see `vista`.
    pub vista: Vista,
    pub land: bool,
    /// It moves.
    pub alive: bool,
    /// Screens whose pixels wear out: nothing bright stays in one place, neither then nor on the bar.
    pub spare: bool,
    /// New downloads go to their folders, see `sorting`: whether, the folder of each kind, and rules of one's own.
    pub sort: bool,
    pub sorts: Vec<(String, String)>,
    pub sort_own: String,
    /// What a program is for, where the day journal guessed wrong.
    pub kinds: Vec<(String, crate::journal::Kind)>,
    pub off: Off,
}
choice!(
    /// What there is to see below the clock of the rest screen.
    Vista { Forest, City, Mountains, Sea, Village, Any }
);
choice!(
    /// What a timer does with the computer in the end.
    End { Sleep, ShutDown, Restart, Hibernate, SignOut, Lock }
);
/// How the timer that switches the computer off was set last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Off {
    pub end: End,
    /// At a time of the day, not after some time.
    pub at: bool,
    /// Hours, minutes and seconds until then.
    pub span: [u32; 3],
    /// Hours and minutes of the day.
    pub time: [u32; 2],
    /// Programs may keep it from happening, for what was not saved.
    pub gentle: bool,
    /// The computer does not fall asleep before.
    pub hold: bool,
    /// Copies and renders are finished first.
    pub wait: bool,
}
impl Default for Off {
    fn default() -> Self {
        Self { end: End::Sleep, at: false, span: [0, 30, 0], time: [23, 30], gentle: true, hold: true, wait: true }
    }
}
impl Off {
    /// Seconds from now, where `now` is a local time.
    pub fn secs(&self, now: i64) -> i64 {
        match self.at {
            true => (self.time[0] as i64 * 3600 + self.time[1] as i64 * 60 - now.rem_euclid(86400) - 1).rem_euclid(86400) + 1,
            false => self.span[0] as i64 * 3600 + self.span[1] as i64 * 60 + self.span[2] as i64,
        }
    }
    /// One of the numbers goes up or down, and round.
    pub fn step(&mut self, unit: usize, by: i32) {
        let n = if unit == 0 { 24 } else { 60 };
        let v = if self.at { &mut self.time[unit.min(1)] } else { &mut self.span[unit.min(2)] };
        *v = (*v as i32 + by).rem_euclid(n) as u32;
    }
}
#[test]
fn the_time_until_then() {
    let mut o = Off { at: true, time: [23, 30], ..Default::default() };
    let day = 20_000 * 86400;
    assert_eq!((o.secs(day + 23 * 3600), o.secs(day + 23 * 3600 + 1800), o.secs(day + 23 * 3600 + 1801)), (1800, 86400, 86399));
    o.step(1, -31);
    o.step(0, 1);
    assert_eq!(o.time, [0, 59]);
    o.at = false;
    o.step(2, -1);
    assert_eq!((o.span, o.secs(day)), ([0, 30, 59], 1859));
}
impl Default for Tools {
    fn default() -> Self {
        Self {
            sound: true,
            zones: true,
            ways: crate::zones::USUAL.into(),
            rest: 10,
            vista: Vista::Any,
            land: true,
            alive: true,
            spare: true,
            sort: false,
            sorts: vec![],
            sort_own: String::new(),
            kinds: vec![],
            off: Off::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub language: Lang,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    /// Windows that share a screen side by side are one there.
    pub alt_tab_sides: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    /// Win+` opens the small player.
    pub player_key: bool,
    /// Ctrl+Win: the home panel.
    pub home_key: bool,
    /// Win+E and folders that other programs open go to Shelly Files.
    pub files_key: bool,
    /// Win+Ctrl+1…9 keeps where the windows are, Win+Alt+1…9 brings them back.
    pub layout_keys: bool,
    /// Win+Ctrl+T keeps a window on top, with Shift it lets through what is behind.
    pub top_key: bool,
    /// Win+Shift and a letter for what is in Quick settings.
    pub tile_keys: bool,
    /// Holding the Windows key down shows what goes with it.
    pub hint_key: bool,
    /// Ctrl+Alt+Esc ends a program that got stuck, also in a game.
    pub stuck_key: bool,
    pub clock: Clock,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Fetch new versions from GitHub and install them when nobody is busy.
    pub updates: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    /// The colour of the glass, `#rrggbb`; empty takes it from the accent.
    pub coat: String,
    /// How it looked before a ready look was put on.
    pub mine: Option<Dress>,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
    /// Light in the colour of the cover on the bar around the music.
    pub album_glow: bool,
    /// The cover turns like a record while the music plays.
    pub vinyl: bool,
    /// A line in the accent colour around the window in front.
    pub edge: bool,
    pub fx: Effects,
    pub night: Night,
    /// The hour it begins.
    pub night_from: u32,
    /// Somebody has decided otherwise, until then (local seconds).
    pub night_until: i64,
    pub night_flip: bool,
}
/// The small things that are only there because they are nice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Effects {
    /// One panel turns into the next.
    pub flow: bool,
    /// The edge of the glass shines near the pointer.
    pub gleam: bool,
    /// Figures turn over.
    pub roll: bool,
    /// Buttons give way under the finger.
    pub press: bool,
    /// New colours spread from the click.
    pub tide: bool,
    /// The bar puts itself together when it starts.
    pub hello: bool,
    /// Rain and snow fall behind the weather on the bar.
    pub fall: bool,
    /// The glass is a little warmer when the sun is low, and cooler at noon.
    pub sun: bool,
    /// Icons of what is being started hop until it is there.
    pub bounce: bool,
    /// Copies, the timer and a recording draw a line around the pill.
    pub thread: bool,
    /// Windows of the file manager go into their icon.
    pub nest: bool,
}
impl Default for Effects {
    fn default() -> Self {
        Self { flow: true, gleam: true, roll: true, press: true, tide: true, hello: true, fall: true, sun: true, bounce: true, thread: true, nest: true }
    }
}
/// The hour the night ends.
const MORNING: i64 = 7;
impl Look {
    /// Whether the colours are those of the night.
    pub fn warm(&self, now: i64) -> bool {
        let hour = now.rem_euclid(86400) / 3600;
        match self.night {
            _ if now < self.night_until => self.night_flip,
            Night::Off => false,
            Night::Always => true,
            Night::Evening => hour >= self.night_from as i64 || hour < MORNING,
        }
    }
    /// The other way round, until the clock would change it anyway.
    pub fn flip_night(&mut self, now: i64) {
        let on = !self.warm(now);
        let next = |hour: i64| now + (hour * 3600 - now.rem_euclid(86400)).rem_euclid(86400).max(60);
        self.night_flip = on;
        self.night_until = if self.night == Night::Evening { next(MORNING).min(next(self.night_from as i64)) } else { next(MORNING) };
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub shape: Shape,
    pub order: Vec<Island>,
    pub all_screens: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    pub magnify: bool,
    /// Glass under the apps, where they have a piece of their own.
    pub backing: bool,
    pub arrive: Arrive,
    pub labels: bool,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Files and folders next to them.
    pub start_files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Columns of signs beside Start: folders on one side, tools on the other.
    pub sides: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    /// Quiet sounds of our own for screenshots, copied files and timers.
    pub sounds: bool,
    /// After how many minutes at the computer to speak of a break; 0: never.
    pub breaks: u32,
    /// Folders where finished films are looked for, in those called RENDER.
    pub renders: Vec<String>,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    pub codex: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::Auto,
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            alt_tab_sides: true,
            media_keys: true,
            clips_key: true,
            player_key: true,
            home_key: true,
            files_key: true,
            layout_keys: true,
            top_key: true,
            tile_keys: true,
            hint_key: true,
            stuck_key: true,
            clock: Clock::Auto,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            accent: String::new(),
            coat: String::new(),
            mine: None,
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
            album_glow: true,
            vinyl: true,
            edge: true,
            fx: Effects::default(),
            night: Night::Evening,
            night_from: 21,
            night_until: 0,
            night_flip: false,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            shape: Shape::Islands,
            order: vec![Disk, Memory, Cpu, Status, Pill, Apps, Ai],
            all_screens: true,
            hide: Hide::Never,
            reserve_space: true,
            magnify: true,
            backing: true,
            arrive: Arrive::Fly,
            labels: true,
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            start_files: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, recent: true, sides: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, sounds: true, breaks: 60, renders: vec![], muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self { t3: true, codex: true, sources: vec![], number: Number::Fullest, count: Count::Left, detail: Detail::Rings, warn: true, accounts: BTreeMap::new() }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            tools: section(&t, "tools"),
        };
        c.repair();
        c
    }
    /// How it looks now.
    pub fn dress(&self) -> Dress {
        Dress { theme: self.look.theme, accent: self.look.accent.clone(), glass: self.look.glass, tint: self.look.tint, shape: self.bar.shape, coat: self.look.coat.clone() }
    }
    /// Put one on. What it replaces is kept, if it is not one of the ready ones.
    pub fn put_on(&mut self, d: Dress) {
        let was = self.dress();
        if was != d && !Dress::ready().iter().any(|r| r.1 == was) {
            self.look.mine = Some(was);
        }
        (self.look.theme, self.look.accent, self.look.glass, self.look.tint, self.bar.shape, self.look.coat) = (d.theme, d.accent, d.glass, d.tint, d.shape, d.coat);
    }
    pub fn repair(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| !matches!(i, Island::Mark | Island::Tasks) && seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        // Three colours of the glass have become softer since.
        for (old, new) in [("#eab308", "#ebcb8b"), ("#f97316", "#f0a881"), ("#f43f5e", "#f2a0ae")] {
            if self.look.coat == old {
                self.look.coat = new.into();
            }
        }
        for c in [&mut self.look.accent, &mut self.look.coat] {
            if Color::parse(c).is_none() {
                c.clear();
            }
        }
        self.look.night_from = self.look.night_from.clamp(17, 23);
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_night_comes_and_can_be_sent_away() {
        let (day, h) = (20_000 * 86400, 3600);
        let mut l = Look::default();
        assert_eq!([6, 7, 20, 21, 23].map(|x| l.warm(day + x * h)), [true, false, false, true, true]);
        l.flip_night(day + 22 * h);
        assert!(!l.warm(day + 23 * h) && !l.warm(day + 30 * h) && !l.warm(day + 32 * h) && l.warm(day + 45 * h));
        l.flip_night(day + 40 * h);
        assert!(l.warm(day + 41 * h) && l.warm(day + 46 * h) && !l.warm(day + 56 * h));
        l.night = Night::Off;
        assert!(!l.warm(day + 70 * h));
    }
    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn older_settings_keep_the_islands() {
        assert_eq!(Config::parse("[bar]\nedge = \"top\"\n").bar.shape, Shape::Islands);
        assert_eq!(Config::parse("[bar]\nshape = \"full\"\n").bar.shape, Shape::Full);
        assert!(Config::parse("[general]\nwin_key = false\n").general.player_key);
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn ones_own_look_is_not_lost() {
        let mut c = Config::default();
        (c.look.accent, c.look.tint, c.look.coat) = ("#123456".into(), 0.5, "#3b82f6".into());
        let mine = c.dress();
        for (_, d) in Dress::ready() {
            c.put_on(d.clone());
            assert_eq!((c.dress(), c.look.mine.clone()), (d, Some(mine.clone())));
        }
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.put_on(mine.clone());
        assert_eq!(c.dress(), mine);
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
    }
}
