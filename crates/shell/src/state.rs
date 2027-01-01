//! Everything the interface can show, and everything it can ask for.
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, Config, Island};
use smooth_core::date::Date;
use smooth_core::edit::TextBox;
use smooth_core::feeds::{Town, Weather};
use smooth_core::ics::Event;
use smooth_core::release::{Release, Version};
use smooth_core::sides::{Kept, Scene};
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_core::usage::Plan;
use smooth_platform as os;
use smooth_platform::image::Pixels;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Only the music, small, called by a key.
    Player,
    /// A message, and a field to answer it.
    Reply,
    Island(Island),
    Home,
    Start,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// A new version, and what is new in it.
    Update,
    Switcher,
    /// The keys that go with the Windows key, while it is held.
    Keys,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
    /// What is where, one thing at a time.
    Tour(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Wifi,
    Bluetooth,
    Sound,
    Power,
    Scenes,
    /// What can be done with the screen.
    Tools,
    Sleep,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    File(String),
    Bar,
    Power,
    Stash(u64),
    /// A program that may have nothing but its icon in the notification area.
    Tray(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    Home,
    Search,
    Alerts,
    Keys,
    Ai,
    Feeds,
    Privacy,
    About,
}
impl Page {
    pub const ALL: [Page; 11] = [Page::General, Page::Look, Page::Bar, Page::Home, Page::Search, Page::Alerts, Page::Keys, Page::Ai, Page::Feeds, Page::Privacy, Page::About];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    Timer,
    WifiPassword,
    Town,
    Github,
    Calendar,
    /// A file or address with limits.
    Limits,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
    /// An answer to a message.
    Reply,
    /// A to-do, with all of its text and as many lines as it needs.
    Note,
    /// The name of a new scene.
    Scene,
    /// Ways to divide the screen.
    Zones,
    /// Rules for downloads.
    Sorting,
}

/// The to-do whose whole text is shown beside the list.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Note {
    pub at: usize,
    pub scroll: f32,
    /// The wheel was turned, so the view does not follow the caret.
    pub free: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    /// The slider inside the player itself.
    Player,
    Seek,
    Tint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// What the day journal shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub week: bool,
    pub list: Uses,
    pub only: Option<smooth_core::journal::Kind>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Uses {
    #[default]
    Feed,
    Apps,
    Projects,
}

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    /// A file or a folder.
    StartFile(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    CloseWindow(isize),
    /// The same from the switcher, which stays.
    CloseSwitched(isize),
    Media(os::media::Cmd),
    Timer(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    StashClear,
    Sort(Sort),
    /// Draw on a picture.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    /// Show all of it, or no longer.
    TodoOpen(usize),
    TodoClose,
    TodoCopy(usize),
    NoteOpen(u32),
    /// Go on with the answer in the program itself.
    ReplyThere,
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    Submit(Field),
    Slide(Slide),
    Result(usize),
    Session(Session),
    Wifi(bool),
    Bluetooth(bool),
    Connect(String, bool),
    Disconnect,
    Output(String),
    Mute,
    MuteApp(String, bool),
    /// The slider inside the player itself, down to nothing and back.
    MutePlayer,
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    Usage(Usage),
    /// One day out of a week, so many days from today.
    UsageDay(i64),
    Url(String),
    Reveal(String),
    Copy(String),
    Town(Town),
    Set(Change),
    Autostart(bool),
    ClaudeSetup,
    /// Ask for a new version now.
    LookForUpdate,
    Update,
    ColorPicker,
    /// Choose a part of the screen and copy the text in it.
    ReadScreen,
    /// Film a part of the screen; `true`: as a GIF. Or end that.
    Record(bool),
    RecordStop,
    Ruler,
    /// Keep a picture above all windows, or the last one that was copied.
    PinShot(String),
    PinLast,
    /// The clock over the whole screen, now.
    Rest,
    Dress(smooth_core::config::Dress),
    /// Neither the computer nor the screen goes to sleep, or they may again.
    Awake,
    /// Warmer colours, or not any more.
    Night,
    AddTodo(String),
    Scene(usize),
    SceneDelete(usize),
    /// Choose a folder where films are rendered.
    RenderFolder,
    /// The computer is switched off, or whatever was chosen, as the settings say.
    OffStart,
    /// So many minutes later; 0: not at all.
    OffLater(u32),
    /// The hours, minutes or seconds of that.
    OffStep(usize, i32),
    /// Choose where this kind of download goes.
    SortFolder(&'static str),
    /// The files of the message on the pill go back where they were.
    PutBack,
    /// Forget where windows were.
    LayoutDelete(usize),
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
}

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// A message that is being answered.
#[derive(Clone, Debug)]
pub struct Answer {
    pub note: os::notify::Note,
    pub stage: Answering,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answering {
    Writing,
    Sending,
    Failed,
}

/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
    /// What it is about, for news of our own.
    pub sign: Option<char>,
    /// Files that were moved, from where and to where, and can go back.
    pub back: Vec<(String, String)>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    /// Shows this file in its folder.
    File(String),
    Update,
    /// Do not go to sleep after all.
    StayUp,
}

/// What is known about new versions.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// The newest one, which may be the one that is running.
    pub release: Option<Release>,
    pub stage: Stage,
    /// When GitHub answered last, in local time.
    pub looked: Option<i64>,
    /// It installs what it finds by itself, and keeps quiet about what goes wrong.
    pub alone: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Rest,
    Looking,
    Fetching(f32),
    /// In place; this copy is about to end.
    Ready,
    Failed(String),
}
impl Update {
    /// A version newer than this one.
    pub fn newer(&self) -> Option<&Release> {
        self.release.as_ref().filter(|r| r.version > Version::own())
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Fetching(_) | Stage::Ready)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// A screenshot the pill has on offer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Toast,
    Shot,
    Code,
    Recording,
    Timer,
    Media,
    Next(usize),
    Idle,
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    /// Apps that have sent a notification since they were last in front.
    pub calling: HashSet<String>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    pub track: Option<os::media::Track>,
    pub cover: Option<(Arc<Pixels>, Rc<Bitmap>, Option<Color>)>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    /// Where the volume slider of Spotify stands, and where it stood before it was muted.
    pub knob: os::knob::Knob,
    pub knob_was: f32,
    pub net: os::net::Net,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,
    /// Who used the network lately.
    pub eaters: Vec<os::net::Use>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    pub answer: Option<Answer>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub volume_until: Option<Instant>,
    /// It is the brightness of this screen that is shown there.
    pub light: Option<isize>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    /// Where windows were, by the number of the key, counted from 0.
    pub layouts: BTreeMap<usize, Vec<Kept>>,
    pub scenes: Vec<Scene>,
    /// Until somebody says otherwise, or the shell ends.
    pub awake: bool,
    /// When the computer goes to sleep or off, in seconds, and whether that waits for some work.
    pub sleep_at: Option<i64>,
    pub sleep_waits: bool,
    /// How far windows are with their work, and whether it has stopped.
    pub progress: HashMap<isize, (f32, bool)>,
    pub rates: Option<(Instant, smooth_core::convert::Rates)>,
    pub note: Option<Note>,
    pub stash: Stash,
    pub screen: ScreenTime,
    pub journal: smooth_core::journal::Journal,
    /// Colours taken from the screen, the last one first.
    pub colours: Vec<String>,
    pub recording: Option<os::record::Recording>,
    pub accounts: Vec<Plan>,
    pub found: crate::jobs::Found,
    pub github: Vec<(Date, u8, u32)>,
    pub update: Update,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    /// Folders seen lately in Shelly Files.
    pub folders: Vec<(String, String)>,
    /// The desktop, downloads and the like: which one, and where it is.
    pub homes: Vec<(usize, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub usage: Usage,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    /// Those of them that stand for several windows side by side: which, and where on the screen, from 0 to 1.
    pub sides: HashMap<isize, Vec<(isize, smooth_core::Rect)>>,
    pub monitor: isize,
    pub claude_ready: bool,
    pub autostart: bool,
}

impl State {
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            calling: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            knob: Default::default(),
            knob_was: 0.0,
            net: Default::default(),
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            eaters: vec![],
            notes: vec![],
            notes_denied: false,
            toast: None,
            answer: None,
            code: None,
            shot: None,
            volume_until: None,
            light: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            layouts: BTreeMap::new(),
            scenes: vec![],
            awake: false,
            sleep_at: None,
            sleep_waits: false,
            progress: HashMap::new(),
            rates: None,
            note: None,
            stash: Default::default(),
            screen: Default::default(),
            journal: Default::default(),
            colours: vec![],
            recording: None,
            accounts: vec![],
            found: Default::default(),
            github: vec![],
            update: Update::default(),
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            folders: vec![],
            homes: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            usage: Usage::default(),
            wifi_ask: None,
            switch: vec![],
            sides: HashMap::new(),
            monitor: 0,
            claude_ready: false,
            autostart: false,
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        let known = || self.apps.iter().find(|a| id.contains(':') && a.target.eq_ignore_ascii_case(id)).map(|a| a.name.clone());
        self.names.get(id).cloned().or_else(known).unwrap_or_else(|| os::util::file_stem(id))
    }
    /// How loud the music is, whether it is muted, and what changes the two. A player that has a slider
    /// of its own is asked for that one, so that both always say the same.
    pub fn loud(&self) -> Option<(f32, bool, Slide, Act)> {
        if self.track.as_ref().is_some_and(|t| os::knob::known(&t.app)) {
            match self.knob {
                os::knob::Knob::At { level, .. } => return Some((level, level < 0.001, Slide::Player, Act::MutePlayer)),
                os::knob::Knob::Unknown => return None,
                os::knob::Knob::Missing => {}
            }
        }
        self.player().map(|s| (s.volume, s.muted, Slide::App(s.exe.clone()), Act::MuteApp(s.exe.clone(), !s.muted)))
    }
    /// How loud the program is whose music is shown, once it has made a sound.
    pub fn player(&self) -> Option<&os::audio::Session> {
        let id = &self.track.as_ref()?.app;
        let target = self.app(id).map_or("", |a| a.target.as_str());
        self.sound.sessions.iter().filter(|s| s.is(id, target)).max_by_key(|s| (s.app == *id, s.playing))
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        let toast = self.toast.as_ref().map(|t| t.until).filter(|t| *t > now);
        let shot = self.shot.map(|s| s.until).filter(|t| *t > now);
        if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if shot.is_some() && shot > toast {
            // Of these two whichever came last.
            Pill::Shot
        } else if toast.is_some() {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.recording.is_some() {
            Pill::Recording
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.track.as_ref().is_some_and(|t| t.playing) {
            Pill::Media
        } else if let Some(i) = self.next_event() {
            Pill::Next(i)
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if self.track.is_some() {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// The line around the pill, and its colour: half there, so that it does not draw the eye.
    pub fn thread(&self) -> Option<(smooth_compose::glass::Thread, smooth_core::color::Color)> {
        use smooth_compose::glass::Thread;
        if !self.cfg.look.fx.thread {
            return None;
        }
        let copies = |h: &isize| self.wins.iter().find(|w| w.hwnd == *h).is_some_and(|w| w.aumid == crate::icons::FILES || w.exe.to_lowercase().ends_with("\\explorer.exe"));
        if self.recording.is_some() {
            return Some((Thread::Runs, self.pal.bad.alpha(0.5)));
        }
        if let Some((v, stopped)) = self.progress.iter().filter(|p| copies(p.0)).map(|p| *p.1).min_by(|a, b| a.0.total_cmp(&b.0)) {
            return Some((Thread::Far(v), if stopped { self.pal.bad } else { self.pal.accent }.alpha(0.42)));
        }
        let t = self.timer.as_ref()?;
        Some((Thread::Far((t.left().as_secs_f32() / t.total.max(1) as f32).clamp(0.0, 1.0)), self.pal.accent.alpha(0.42)))
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        self.calling.contains(&t.id)
            || t.windows.iter().any(|w| self.attention.contains(w))
            || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// An event starting within the hour.
    fn next_event(&self) -> Option<usize> {
        self.events.iter().position(|e| !e.all_day && e.start >= self.now - 300 && e.start <= self.now + 3600)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, tongue: Default::default() });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
}
