//! The program: one thread that waits, hears what happened, changes the state and repaints
//! what the change touched. Between events it sleeps.
use crate::icons::FACE;
use crate::jobs::{self, Link, Loader, Msg};
use crate::overlay::{in_the_middle, Overlay, Panel, Scene, Shown, Side, Slot};
use crate::state::*;
use crate::surface::{Place, Poke, LEAP};
use crate::ui::g;
use crate::update::Answer;
use crate::views::topic;
use crate::win::{self, Call, Ev};
use smooth_compose::{Bitmap, Gfx};
use smooth_core::agents::{Agent, Phase};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, Config, Glass, Hide, Island, MotionSpeed, MotionStyle, Seat, Theme};
use smooth_core::edit::TextBox;
use smooth_core::i18n::plural;
use smooth_core::i18n::tr;
use smooth_core::release::{Memory, News, Version};
use smooth_core::stash::StashKind;
use smooth_core::store::{self, KeptTimer};
use smooth_core::tray_menu::{self, Foreground, MenuFocus};
use smooth_core::usage::{self, Turn};
use smooth_core::{rect, Rect};
use smooth_motion::{Motion, Speed, Style};
use smooth_platform as os;
use smooth_platform::chime::Chime;
use smooth_platform::{audio, keys, knob, media, net, notify, power, taskbar, tray, util, wins};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Things that happen at a time.
/// So many times an icon hops at most.
const HOPS: u32 = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    Minute,
    /// How long is it until the computer goes to sleep?
    Sleep,
    /// Has a ring been full for a while?
    Full,
    Second,
    Stats,
    /// Something the pill shows has run out.
    Pill,
    Windows,
    /// Is anything covering a screen?
    Look,
    Cover,
    Tip,
    /// The pointer left a preview.
    Unhover,
    /// Nothing has come of what was started.
    Passing,
    /// Put what was chosen where the user was writing.
    Paste,
    /// The picture of a screenshot reaches the pill.
    Land,
    /// What is being dragged hangs straight again.
    Level,
    Reveal,
    /// Is the window on the pointer still wanted there?
    Haul,
    /// Icons of what is being started hop again.
    Hop,
    Switcher,
    /// Have more windows of a scene come?
    Scene,
    /// Windows side by side come up together.
    Sides,
    Apps,
    Files,
    Towns,
    Rescan,
    Weather,
    Calendars,
    Github,
    Limits,
    Agents,
    /// Is there a new version?
    Update,
    /// Put a new version in place, once nobody is busy here.
    Renew,
    /// What an update has left behind can go.
    Clean,
    Save,
    /// The bar puts itself together.
    Hello,
    Restyle,
    Display,
    Trim,
    /// The second click of a double click on a tray icon did not come.
    TrayClick,
    /// Give a tray app time to take focus or finish exiting.
    TrayMenu,
}

struct TrayMenu {
    window: isize,
    pid: u32,
    input: isize,
    focus: MenuFocus,
}

/// After this many failures the taskbar comes back while we keep trying.
const GIVE_BACK: u32 = 3;
/// How long a login code is offered.
const CODE: Duration = Duration::from_secs(45);
/// How often to look for a new version, in milliseconds.
const LOOK: u64 = 60 * 60_000;
/// Seconds without a key or the mouse after which a new version may take over.
const IDLE: u32 = 60;

/// What must be written to disk.
#[derive(Default)]
pub struct Unsaved {
    pub config: bool,
    pub todos: bool,
    pub own: bool,
    pub stash: bool,
    pub screen: bool,
}

/// Something is being started. Until its window comes, the keyboard stays where it was, and that may be
/// with us. Windows lets the new window have it only sometimes: not after the next key, and that is
/// already the release of Enter; and not if a program hands the work to a copy that is running, as browsers do.
struct Passing {
    /// Who had the keyboard at the start, and who gets it back if nothing comes.
    holder: isize,
    before: isize,
    /// The windows that were open then.
    known: Vec<isize>,
}

pub struct Services {
    pub audio: Sender<audio::Cmd>,
    pub knob: Sender<knob::Cmd>,
    pub media: Sender<media::Cmd>,
    pub net: Sender<net::Cmd>,
    pub notes: Sender<notify::Cmd>,
    pub light: Sender<power::Cmd>,
    pub stats: Sender<Option<bool>>,
    pub clips: Sender<()>,
    pub renders: smooth_platform::renders::Watch,
    pub inbox: smooth_platform::inbox::Inbox,
    pub loader: Loader,
}

/// How it was started.
#[derive(Clone, Copy, Default)]
pub struct Run {
    /// Beside the Windows taskbar: no keys taken, nothing hidden.
    pub trial: bool,
    /// Never take the keyboard; for automatic checks.
    pub hands_off: bool,
    /// Only on these screens: the first is bit 0. None of them means whatever the settings say.
    pub screens: u32,
}

pub struct App {
    pub gfx: Rc<Gfx>,
    pub st: State,
    pub motion: Motion,
    pub run: Run,
    pub link: Link,
    rx: Receiver<Msg>,
    host: isize,
    pub to: Services,
    pub screens: Vec<Overlay>,
    pub shown: Shown,
    pub dirty: u32,
    timers: Vec<(Tick, Instant)>,
    pub unsaved: Unsaved,
    lister: wins::Lister,
    walls: HashMap<isize, Rc<Bitmap>>,
    /// How full each limit was at the last look: account, limit, length.
    used_up: HashMap<(String, String, i64), f32>,
    /// When T3 Code last wrote something.
    agents_at: Option<(u64, std::time::SystemTime)>,
    // The pointer and the keyboard.
    pub hover: Option<(isize, Slot, Option<Place>)>,
    /// Where it is, on which input window.
    pub pointer: Option<(isize, f32, f32)>,
    /// Where the last event had it, on the desktop.
    pub last: (i32, i32),
    /// Cursor position when the switcher opened; hover selection waits until it moves.
    pub switch_cursor: Option<(i32, i32)>,
    pub scene: Option<crate::input::Coming>,
    /// Since when a part of the screen is being chosen to read it.
    pub reading: Option<Instant>,
    /// Minutes at the computer without a break, and what the processor did meanwhile.
    sat: u32,
    /// The colours are those of the night.
    warm: bool,
    /// The light of the day in tenths, see `daylight`.
    sun: i32,
    load: smooth_platform::stats::Load,
    /// The rates of money are on their way.
    pub asking: bool,
    /// Parts of a wheel step not used yet.
    pub turned: i32,
    pub fine: win::Fine,
    /// The same for the slider of the player.
    pub nudge: i32,
    /// When it was last asked who uses the network.
    asked: Option<Instant>,
    /// Steps of brightness that wait for the screen to say how bright it is.
    pub dim: i32,
    pub grab: crate::input::Grab,
    pub focus_tray: bool,
    pub focus: Option<(isize, Slot, Place)>,
    /// What the place with the focus is called.
    pub focus_name: String,
    /// The panel was opened by pointing, so it leaves with the pointer and never takes the keyboard.
    pub soft: bool,
    /// Whose keyboard it was before a panel took it.
    before: isize,
    active: bool,
    tray_menu: Option<TrayMenu>,
    passing: Option<Passing>,
    // The world outside.
    /// Screens covered by something that is full screen, and those where a window reaches the bar.
    pub covered: Vec<isize>,
    /// Windows whose work is at its end.
    ends: smooth_core::ring::Ends,
    reached: Vec<isize>,
    /// The screen where the pointer called the bar back.
    pub revealed: Option<isize>,
    pub game: bool,
    visible: bool,
    listening: bool,
    used: (String, i64),
    /// The project of the window in front.
    about: String,
    /// The last notification shown, and when.
    said: (String, Instant),
    /// How many times in a row the screens could not be set up.
    failed: u32,
    pub tray_click: Option<(usize, Instant)>,
    /// Apps being started, how many windows each had before, and how many hops are left.
    starting: Vec<(String, usize, u32)>,
    pub switch_all: Vec<isize>,
    /// A window that was just switched to, and those next to it.
    pub beside: Option<(isize, Vec<isize>)>,
    // What was copied; see `clips`.
    pub pasting: Option<crate::clips::Pasting>,
    pub flight: Option<crate::clips::Flight>,
    pub shots: smooth_core::stash::ShotOffers,
    /// The last version of a screenshot that is being drawn on.
    pub sketch: Option<u64>,
    /// What is being dragged into another program.
    pub taking: Option<crate::clips::Taking>,
    /// Bring what is selected into view after the next painting.
    pub reveal: bool,
    apps_at: Option<Instant>,
    /// How long to wait before each further look at them, the next one last.
    apps_again: Vec<u64>,
    /// About updates, from one run to the next.
    memory: Memory,
    /// The pins the order of the apps was made for.
    pins_were: Vec<String>,
    quit: bool,
}

pub fn file(name: &str) -> PathBuf {
    util::data_dir().join(name)
}

impl App {
    pub fn new(run: Run) -> Result<App> {
        let _ = std::fs::create_dir_all(util::data_dir());
        let cfg = Config::load(&file("config.toml"));
        let look = util::system_look();
        win::register()?;
        let host = win::host()?;
        let (link, rx) = Link::new(host);
        let gfx = Gfx::new(false)?;
        gfx.shared.set_family(&cfg.look.font);
        let mut st = State::new(cfg, look);
        st.user = util::user_name();
        st.todos = store::load(&file("todos.json"));
        st.layouts = store::load(&file("layouts.json"));
        st.scenes = store::load(&file("scenes.json"));
        st.own = store::load(&file("events.json"));
        st.stash = store::load(&file("stash.json"));
        st.screen = store::load(&file("screen.json"));
        st.journal = store::load(&file("journal.json"));
        st.colours = store::load(&file("colours.json"));
        st.battery = power::battery();
        st.claude_ready = crate::install::claude_ready();
        st.autostart = crate::install::autostart();
        let to = Services {
            audio: audio::start(link.post(Msg::Sound)),
            knob: knob::start(link.post(Msg::Knob)),
            media: media::start(link.post(Msg::Track)),
            net: net::start(link.post(Msg::Net)),
            notes: notify::start(link.post(Msg::Notes)),
            light: {
                // Asked now, so that the slider is there when it is first looked at.
                let to = power::brightness(link.post(Msg::Screens));
                let _ = to.send(power::Cmd::Refresh);
                to
            },
            stats: jobs::stats(&link),
            clips: jobs::clips(&link),
            renders: smooth_platform::renders::Watch::new(link.post(Msg::Rendered)),
            inbox: smooth_platform::inbox::Inbox::new(link.post(Msg::Sorted)),
            loader: Loader::new(&link),
        };
        let mut a = App {
            gfx,
            st,
            motion: Motion::default(),
            run,
            link,
            rx,
            host,
            to,
            screens: vec![],
            shown: Shown::default(),
            dirty: topic::ALL,
            timers: vec![],
            unsaved: Unsaved::default(),
            lister: wins::Lister::default(),
            walls: HashMap::new(),
            used_up: HashMap::new(),
            agents_at: None,
            hover: None,
            pointer: None,
            last: (0, 0),
            switch_cursor: None,
            scene: None,
            reading: None,
            sat: 0,
            warm: false,
            sun: 0,
            load: Default::default(),
            asking: false,
            turned: 0,
            fine: Default::default(),
            nudge: 0,
            asked: None,
            dim: 0,
            grab: crate::input::Grab::None,
            focus_tray: false,
            focus: None,
            focus_name: String::new(),
            soft: false,
            before: 0,
            passing: None,
            active: false,
            tray_menu: None,
            covered: vec![],
            ends: Default::default(),
            reached: vec![],
            revealed: None,
            game: false,
            visible: true,
            listening: false,
            used: (String::new(), util::now()),
            about: String::new(),
            said: (String::new(), Instant::now()),
            failed: 0,
            tray_click: None,
            starting: vec![],
            switch_all: vec![],
            beside: None,
            pasting: None,
            flight: None,
            shots: Default::default(),
            sketch: None,
            taking: None,
            reveal: false,
            apps_at: None,
            apps_again: vec![],
            memory: store::load(&crate::update::memory_file()),
            pins_were: vec![],
            quit: false,
        };
        a.tidy();
        a.look();
        a.windows();
        a.build()?;
        for s in &mut a.screens {
            s.hello = a.st.cfg.look.fx.hello && !a.motion.reduced;
        }
        a.after(Tick::Hello, 420);
        a.take_over();
        // Everything else arrives while the bar is already there.
        wins::watch(a.link.post(Msg::Windows));
        os::privacy::watch(a.link.post(Msg::InUse));
        os::apps::watch(a.link.post(|()| Msg::AppsChanged));
        a.refresh_apps();
        a.wallpaper();
        a.power();
        let now = Instant::now();
        for t in [Tick::Minute, Tick::Weather, Tick::Calendars, Tick::Github, Tick::Limits, Tick::Agents, Tick::Look] {
            a.at(t, now);
        }
        a.arrived();
        if !a.st.cfg.general.welcomed && !run.hands_off {
            a.open(What::Welcome(0), None, None);
        }
        Ok(a)
    }

    // Time.

    /// Do this at `when`; an earlier appointment is kept.
    pub fn at(&mut self, t: Tick, when: Instant) {
        match self.timers.iter_mut().find(|x| x.0 == t) {
            Some(x) => x.1 = x.1.min(when),
            None => self.timers.push((t, when)),
        }
    }
    pub fn after(&mut self, t: Tick, ms: u64) {
        self.at(t, Instant::now() + Duration::from_millis(ms));
    }
    /// Do this `ms` from now, however often it was asked for before.
    pub fn later(&mut self, t: Tick, ms: u64) {
        self.cancel(t);
        self.after(t, ms);
    }
    pub fn cancel(&mut self, t: Tick) {
        self.timers.retain(|x| x.0 != t);
    }
    pub fn waiting(&self, t: Tick) -> bool {
        self.timers.iter().any(|x| x.0 == t)
    }

    pub fn main_loop(&mut self) {
        if !self.run.trial {
            crate::pulse::start(self.host);
        }
        while !self.quit {
            let next = self.settle();
            // The compositor sends what was changed from inside `GetMessageW`. Waiting in any
            // other way, however similar, leaves its changes lying around until something else happens.
            unsafe {
                let mut m = MSG::default();
                let due = next.is_some_and(|t| t <= Instant::now());
                if !due {
                    let ms = next.map_or(60_000, |t| t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as u32 + 1);
                    SetTimer(Some(util::hwnd(self.host)), 1, ms, None);
                    if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                        self.quit = true;
                    }
                    // Without this the key that wakes us up types nothing.
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    if m.message == WM_QUIT {
                        self.quit = true;
                    }
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            while let Some(e) = win::next() {
                self.event(e);
            }
            self.link.awake();
            while let Ok(m) = self.rx.try_recv() {
                self.message(m);
            }
            let now = Instant::now();
            let due: Vec<Tick> = self.timers.iter().filter(|t| t.1 <= now).map(|t| t.0).collect();
            for t in due {
                self.cancel(t);
                self.tick(t);
            }
        }
        self.leave();
    }

    /// Repaint what changed and find out when something happens next.
    fn settle(&mut self) -> Option<Instant> {
        if self.dirty != 0 {
            self.aside();
            let dirty = std::mem::take(&mut self.dirty);
            self.refresh(dirty);
        }
        self.nests();
        let now = Instant::now();
        let mut next = None::<Instant>;
        for s in &mut self.screens {
            if let Some(t) = s.tick(now) {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        }
        self.timers.iter().map(|t| t.1).chain(next).min()
    }

    fn refresh(&mut self, dirty: u32) {
        let mut failed = false;
        self.motion.held = matches!(self.grab, crate::input::Grab::Slide(..) | crate::input::Grab::App(..) | crate::input::Grab::Text(..));
        for s in &mut self.screens {
            failed |= s.refresh(&self.st, self.motion, &self.shown, dirty).is_err();
        }
        // The graphics device can be taken away at any time: a driver update, a crash, sleep.
        if failed && self.gfx.recover() {
            self.restyle();
            for s in &mut self.screens {
                let _ = s.refresh(&self.st, self.motion, &self.shown, topic::ALL);
            }
        }
        if crate::rest::open() {
            crate::rest::tell(self.face());
        }
        let wanted: Vec<String> = self.st.wanted.borrow_mut().drain().collect();
        self.take_off();
        if std::mem::take(&mut self.reveal) {
            if let Some((n, slot)) = self.front() {
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| {
                    let what = s.what.clone();
                    s.page.reveal(cx, &what)
                });
            }
        }
        if !wanted.is_empty() {
            self.thin_out();
        }
        for k in wanted {
            // Remember that it is on its way, or it would be asked for with every repaint.
            if self.st.icons.borrow_mut().insert(k.clone(), None).is_none() {
                self.to.loader.load(k);
            }
        }
        self.check_focus();
        self.demand();
        crate::uia::publish(self);
    }

    /// Start and stop whatever costs something, depending on what is on show.
    fn demand(&mut self) {
        let bar = self.visible && !self.game && self.screens.iter().any(|s| s.side == Side::Here);
        let widget = match self.shown.panel.as_ref().map(|p| &p.what) {
            Some(What::Widget(i)) => Some(*i),
            _ => None,
        };
        let measured = |i: &Island| matches!(i, Island::Memory | Island::Cpu | Island::Disk | Island::Network);
        let stats = widget.is_some_and(|i| measured(&i)) || bar && self.st.cfg.bar.order.iter().any(measured);
        if stats && !self.waiting(Tick::Stats) {
            // Real numbers as soon as possible: the processor's load needs two looks.
            self.after(
                Tick::Stats,
                if self.st.cpu.len() < 2 {
                    250
                } else if widget.is_some() {
                    1000
                } else {
                    2000
                },
            );
        } else if !stats {
            self.cancel(Tick::Stats);
        }
        // The second hand: a running timer, or a song that is being looked at.
        let home = self.shown.panel.as_ref().is_some_and(|p| matches!(p.what, What::Home | What::Player));
        let playing = self.st.track.as_ref().is_some_and(|t| t.playing);
        let running = self.st.timer.as_ref().filter(|t| t.paused.is_none()).map(|t| t.left());
        if let Some(left) = running {
            let ms = left.subsec_millis() as u64 + 2;
            self.after(Tick::Second, if ms > 990 || left.is_zero() { 1 } else { ms });
        } else if home && playing || self.st.recording.is_some() {
            self.after(Tick::Second, 1000);
        }
        // When does what the pill shows run out?
        let now = Instant::now();
        let ends = [self.st.volume_until, self.st.toast.as_ref().map(|t| t.until), self.st.code.as_ref().map(|c| c.until), self.st.shot.map(|s| s.until)];
        if let Some(t) = ends.into_iter().flatten().filter(|t| *t > now).min() {
            self.cancel(Tick::Pill);
            self.at(Tick::Pill, t);
        }
        let dance = self.visible && !self.game && playing && !self.motion.reduced && self.screens.iter().any(|s| s.has_wave());
        if dance != self.listening {
            self.listening = dance;
            if dance {
                audio::listen(self.link.post(Msg::Levels));
            } else {
                audio::stop_listening();
                for s in &self.screens {
                    s.levels(&[0.0; audio::BANDS], Duration::from_millis(250));
                }
            }
        }
    }

    fn tick(&mut self, t: Tick) {
        match t {
            Tick::Minute => {
                self.st.now = util::local_now();
                self.dirty |= topic::CLOCK | topic::AGENDA;
                self.power();
                self.screen_time();
                self.rest();
                self.nobody();
                self.night();
                self.after(Tick::Minute, (60 - self.st.now.rem_euclid(60)) as u64 * 1000 + 20);
            }
            Tick::Second => {
                if self.st.timer.as_ref().is_some_and(|t| t.paused.is_none() && t.left().is_zero()) {
                    self.timer_done();
                }
                self.dirty |= topic::TIMER | if self.shown.panel.as_ref().is_some_and(|p| matches!(p.what, What::Home | What::Player)) { topic::MEDIA } else { 0 };
            }
            Tick::Stats => {
                let top = match self.shown.panel.as_ref().map(|p| &p.what) {
                    Some(What::Widget(Island::Memory)) => Some(true),
                    Some(What::Widget(Island::Cpu)) => Some(false),
                    _ => None,
                };
                let _ = self.to.stats.send(top);
                if self.panel() == Some(&What::Widget(Island::Network)) && self.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
                    self.asked = Some(Instant::now());
                    jobs::eaters(&self.link);
                }
            }
            Tick::Pill => {
                let now = Instant::now();
                if self.st.toast.as_ref().is_some_and(|t| t.until <= now) {
                    self.st.toast = None;
                }
                if self.st.code.as_ref().is_some_and(|c| c.until <= now) {
                    self.st.code = None;
                    if self.soft && self.panel() == Some(&What::Code) {
                        self.close(false);
                    }
                }
                self.shot_expires();
                self.dirty |= topic::PILL | topic::NOTES;
            }
            Tick::Paste => self.go_on_pasting(),
            Tick::Land => self.land(),
            Tick::Level => self.level(),
            Tick::Windows => {
                self.windows();
                self.look_around();
            }
            Tick::Passing => {
                if let Some(p) = self.passing.take() {
                    let ours = self.screens.iter().any(|s| s.input == p.holder);
                    if ours && wins::foreground() == p.holder && self.shown.panel.is_none() && wins::exists(p.before) {
                        wins::activate(p.before);
                    }
                }
            }
            Tick::Haul => self.haul(),
            Tick::Look => {
                self.look_around();
                self.after(Tick::Look, 2000);
            }
            Tick::Cover => taskbar::cover(),
            Tick::Tip => self.show_tip(),
            Tick::Unhover => {
                if self.soft {
                    self.close(false);
                }
            }
            Tick::Reveal => {
                if let Some(s) = self.screens.iter().find(|s| s.hides() && !self.covered.contains(&s.m.id) && (self.at_edge(s) || self.on_tasks(s))) {
                    self.revealed = Some(s.m.id);
                    self.look_around();
                }
            }
            Tick::Hop => self.hop(),
            Tick::Switcher => self.open_switcher(),
            Tick::Scene => self.set_scene(),
            Tick::Sides => {
                // The one in front may have come only after the others were told where to go.
                if let Some((h, others)) = self.beside.take() {
                    if wins::root_owner(wins::foreground()) == wins::root_owner(h) {
                        wins::behind(h, &others);
                    }
                }
            }
            Tick::Apps => {
                self.apps_at = None;
                self.refresh_apps();
                if let Some(ms) = self.apps_again.pop() {
                    self.after(Tick::Apps, ms);
                }
            }
            Tick::Files => {
                let q = self.st.draft(Field::Search).trim().to_string();
                if self.st.cfg.search.files && q.chars().count() >= 2 {
                    jobs::files(&self.link, q);
                }
            }
            Tick::Towns => {
                let q = self.st.draft(Field::Town).trim().to_string();
                if q.chars().count() >= 2 {
                    jobs::towns(&self.link, &q);
                }
            }
            Tick::Rescan => {
                if matches!(self.panel(), Some(What::Quick(Quick::Wifi | Quick::Bluetooth))) {
                    let _ = self.to.net.send(net::Cmd::Scan);
                    self.after(Tick::Rescan, 10_000);
                }
            }
            Tick::Weather => {
                if let Some(t) = &self.st.cfg.weather.town {
                    jobs::weather(&self.link, t);
                    self.after(Tick::Weather, 30 * 60_000);
                }
            }
            Tick::Calendars => {
                let urls = self.st.cfg.feeds.calendars.clone();
                if !urls.is_empty() {
                    jobs::calendars(&self.link, urls);
                    self.after(Tick::Calendars, 30 * 60_000);
                }
            }
            Tick::Github => {
                if !self.st.cfg.feeds.github.is_empty() {
                    jobs::github(&self.link, &self.st.cfg.feeds.github);
                    self.after(Tick::Github, 60 * 60_000);
                }
            }
            Tick::Limits => {
                jobs::limits(&self.link, &self.st.cfg.ai);
                self.after(Tick::Limits, if self.st.cfg.bar.order.contains(&Island::Ai) { 60_000 } else { 600_000 });
            }
            Tick::Agents if self.st.cfg.alerts.agents != Agents::Off => {
                let now = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::stamp(&r));
                if now != self.agents_at {
                    self.agents_at = now;
                    jobs::agents(&self.link);
                }
                self.after(Tick::Agents, 2000);
            }
            Tick::Agents => {
                (self.agents_at, self.st.agents) = (None, None);
                self.dirty |= topic::APPS | topic::PILL;
            }
            Tick::Update => {
                // It keeps coming, so that the switch in the settings works at once in both directions.
                self.later(Tick::Update, LOOK);
                if self.st.cfg.general.updates && !self.st.update.busy() {
                    crate::update::look(&self.link);
                }
            }
            Tick::Renew => self.renew(),
            Tick::Clean if self.st.update.busy() => {}
            Tick::Clean => crate::update::clean(),
            Tick::Save => self.save(),
            Tick::Sleep => self.sleepy(),
            Tick::Full => self.full_rings(),
            Tick::Hello => {
                for s in &mut self.screens {
                    s.greet(&self.st, self.motion);
                }
            }
            Tick::Restyle => self.restyle(),
            Tick::Display => self.rebuild(),
            Tick::Trim => {
                if self.shown.panel.is_none() {
                    self.thin_out();
                    self.gfx.trim();
                    util::give_back();
                }
            }
            Tick::TrayClick => self.tray_click = None,
            Tick::TrayMenu => self.tray_foreground(true),
        }
    }

    // What the system says.

    fn event(&mut self, e: Ev) {
        match e {
            Ev::Active(h, on) => {
                if !self.screens.iter().any(|s| s.input == h) {
                    return;
                }
                self.active = on;
                if self.tray_menu.is_some() {
                    self.tray_foreground(false);
                    return;
                }
                // Clicking anywhere else closes what is open.
                if !on && !self.soft && self.shown.panel.is_some() && !matches!(self.panel(), Some(What::Switcher | What::Welcome(_) | What::Tour(_))) {
                    self.close(false);
                } else if !on {
                    self.close_menu();
                }
            }
            Ev::Shell(code, h) => self.shell(code, h),
            Ev::Clipboard => {
                if self.st.cfg.feeds.clipboard {
                    let _ = self.to.clips.send(());
                }
            }
            Ev::Settings(what) => {
                // SPI_SETDESKWALLPAPER
                if what == 0x14 {
                    self.wallpaper();
                }
                let look = util::system_look();
                if look != self.st.look {
                    self.st.look = look;
                    self.look();
                    self.restyle();
                    self.wallpaper();
                }
                self.after(Tick::Display, 400);
            }
            Ev::Display => self.after(Tick::Display, 400),
            Ev::Resumed => {
                // Its time has gone by while it slept.
                self.st.sleep_at = self.st.sleep_at.filter(|t| *t > util::now());
                self.after(Tick::Sleep, 0);
                self.hold();
                self.after(Tick::Display, 800);
                self.after(Tick::Minute, 0);
                for t in [Tick::Weather, Tick::Calendars, Tick::Github] {
                    self.later(t, 8000);
                }
                let _ = self.to.net.send(net::Cmd::Refresh);
            }
            Ev::Visible(on) => {
                self.screen_time();
                self.visible = on;
                self.dirty |= topic::CLOCK;
            }
            Ev::Power => self.power(),
            Ev::Explorer => {
                // A new taskbar knows nothing about the old one, nor about our strips.
                if !self.run.trial {
                    taskbar::cover_again();
                }
                for s in &mut self.screens {
                    s.forget_strip();
                }
                self.reserve();
                self.after(Tick::Cover, 1500);
            }
            Ev::Ending => {
                self.screen_time();
                self.save();
            }
            Ev::Filed(what, n, path) => self.filed(what, n, path),
            Ev::Call(Call::Quit) => self.quit(),
            Ev::Call(Call::Show) => self.open(What::Settings(Page::General), None, None),
            Ev::Drop(h, files, text) => self.dropped(h, files, text),
            Ev::Drag(h, at) => self.dragged(h, at),
            Ev::Ask(h, n, a) => self.asked(h, n, a),
            e => self.input(e),
        }
    }

    fn shell(&mut self, code: u32, h: isize) {
        const ACTIVATED: [u32; 2] = [4, 0x8004];
        const FLASH: u32 = 0x8006;
        if code == FLASH && self.pass_to(h) {
            return;
        }
        if code == FLASH {
            if h != self.st.active && self.st.attention.insert(h) {
                self.dirty |= topic::APPS;
                if let Some(id) = self.st.owner.get(&h).cloned() {
                    self.poke(&id, Poke::Hop(LEAP));
                }
            }
            return;
        }
        if ACTIVATED.contains(&code) {
            self.activated();
            for s in &self.screens {
                // A tray app's own popup must be free to appear over Quick settings.
                if !self.tray_menu.as_ref().is_some_and(|menu| menu.input == s.input) {
                    s.raise();
                }
            }
        }
        self.after(Tick::Windows, 40);
    }
    /// Something is about to be started: its window is to have the keyboard.
    pub fn expect(&mut self) {
        let known = self.st.wins.iter().filter(|w| !w.minimized).map(|w| w.hwnd).collect();
        let holder = wins::foreground();
        self.passing = Some(Passing { holder, before: self.before, known });
        // Started from the bar, the keyboard is with another program, where somebody may go on typing.
        let ours = self.screens.iter().any(|s| s.input == holder);
        self.later(Tick::Passing, if ours { 15_000 } else { 5000 });
        wins::let_forward();
    }
    /// This is the window that was started, or one that wants to come forward and may not.
    fn pass_to(&mut self, h: isize) -> bool {
        let Some(p) = self.passing.take() else { return false };
        self.cancel(Tick::Passing);
        // Somebody else has the keyboard by now, most likely the right one.
        let still = wins::foreground() == p.holder && h != p.holder;
        if still {
            wins::activate(h);
        }
        still
    }
    /// Let the icon of an app feel something, wherever it can be seen.
    pub fn poke(&mut self, id: &str, p: Poke) {
        for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
            let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Apps), |cx, s| s.page.poke(cx, id, p));
        }
    }
    /// The icon hops until the app has a new window, or it takes too long.
    pub fn starts(&mut self, id: &str) {
        let had = self.open_windows(id);
        self.starting.retain(|s| s.0 != id);
        // An app that is open already may only come to the front.
        self.starting.push((id.into(), had, if had > 0 { 2 } else { HOPS }));
        self.later(Tick::Hop, 0);
    }
    fn open_windows(&self, id: &str) -> usize {
        self.st.tasks.iter().find(|t| t.id == id).map_or(0, |t| t.windows.len())
    }
    fn hop(&mut self) {
        let mut list = std::mem::take(&mut self.starting);
        list.retain_mut(|(id, had, left)| {
            let on = *left > 0 && self.open_windows(id) <= *had;
            if on {
                *left -= 1;
                if self.st.cfg.look.fx.bounce {
                    let high = if self.motion.style == Style::Calm { 0.7 } else { 1.0 };
                    self.poke(id, Poke::Launch(LEAP * high));
                    // The small ones have less room.
                    for s in self.screens.iter_mut().filter(|s| s.side == Side::Here) {
                        let _ = s.with(&self.st, self.motion, Slot::Bar(Island::Tasks), |cx, s| s.page.poke(cx, id, Poke::Launch(5.0 * high)));
                    }
                }
            }
            on
        });
        self.starting = list;
        let time = self.motion.launch();
        // The dock waits for the first of them.
        self.aside();
        if !self.starting.is_empty() && !time.is_zero() {
            self.after(Tick::Hop, time.as_millis() as u64 + 40);
        }
    }
    /// Another window came to the front.
    fn activated(&mut self) {
        self.edge();
        let h = wins::root_owner(wins::foreground());
        if self.screens.iter().any(|s| s.input == h) || h == 0 {
            return;
        }
        if self.st.active != h {
            self.screen_time();
            self.st.active = h;
            self.st.attention.remove(&h);
            self.dirty |= topic::APPS;
        }
        self.used.0 = self.st.owner.get(&h).cloned().unwrap_or_default();
        if self.st.calling.remove(&self.used.0) {
            self.dirty |= topic::APPS;
        }
    }

    pub fn message(&mut self, m: Msg) {
        let st = &mut self.st;
        match m {
            Msg::Key(k) => self.key(k),
            Msg::Track(t) => {
                let new = t.as_ref().and_then(|t| t.cover.clone());
                match new {
                    Some(p) => {
                        if !st.cover.as_ref().is_some_and(|c| std::sync::Arc::ptr_eq(&c.0, &p)) {
                            let tint = smooth_core::color::accent(&p.rgba());
                            st.cover = Some((p.clone(), Bitmap::new(p.w, p.h, p.bgra.clone()), tint));
                        }
                    }
                    None => st.cover = None,
                }
                let other = st.track.as_ref().map(|t| &t.app) != t.as_ref().map(|t| &t.app);
                st.track = t;
                self.dirty |= topic::MEDIA;
                if other {
                    self.watch_knob(matches!(self.panel(), Some(What::Player | What::Home)));
                }
            }
            Msg::Levels(v) => {
                st.levels = v;
                for s in self.screens.iter().filter(|s| s.has_wave()) {
                    s.levels(&v, Duration::from_millis(60));
                }
            }
            Msg::Sound(s) => {
                // While a slider is being dragged it knows better.
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Volume | Slide::App(_), ..));
                if !mine && st.sound != s {
                    let was = std::mem::replace(&mut st.sound, s);
                    self.dirty |= topic::SOUND;
                    let phones = |s: &smooth_platform::audio::Sound, id: &str| s.devices.iter().find(|d| d.id == id && d.headphones).map(|d| d.name.clone());
                    if was.device != self.st.sound.device && !was.device.is_empty() && !self.quiet() {
                        if let Some(n) = phones(&self.st.sound, &self.st.sound.device) {
                            self.notice(g::HEADPHONES, tr("Headphones connected"), &n);
                        } else if let Some(n) = phones(&was, &was.device).filter(|_| !self.st.sound.devices.iter().any(|d| d.id == was.device)) {
                            self.notice(g::HEADPHONES, tr("Headphones disconnected"), &n);
                        }
                    }
                }
            }
            Msg::Knob(k) => {
                let mine = matches!(&self.grab, crate::input::Grab::Slide(Slide::Player, ..));
                if !mine && st.knob != k {
                    st.knob = k;
                    self.dirty |= topic::SOUND;
                }
            }
            Msg::Net(n) => {
                if st.net != n {
                    st.net = n;
                    self.dirty |= topic::NET;
                }
            }
            Msg::Screens(v) => {
                if !matches!(&self.grab, crate::input::Grab::Slide(Slide::Brightness(_), ..)) {
                    st.screens = v;
                    self.dirty |= topic::SOUND;
                    if self.dim != 0 {
                        if self.st.screens.iter().any(|s| s.monitor == self.here()) {
                            self.brighter(0);
                        } else {
                            // This one cannot be asked.
                            self.dim = 0;
                        }
                    }
                }
            }
            Msg::InUse(v) => {
                st.in_use = v;
                self.dirty |= topic::PRIVACY;
            }
            Msg::Notes(e) => self.notes(e),
            Msg::Answered(id, ok) => self.answered(id, ok),
            Msg::Tray(e) => self.tray(e),
            Msg::Windows(wins::Change::List) => self.after(Tick::Windows, 40),
            Msg::Windows(wins::Change::Foreground) => self.tray_foreground(false),
            Msg::Windows(wins::Change::Moved) => self.after(Tick::Look, 60),
            Msg::Windows(wins::Change::Taskbar) => {
                if !self.run.trial {
                    taskbar::cover();
                    self.after(Tick::Cover, 300);
                }
            }
            Msg::Stats(s, top) => {
                st.cpu.push_back(s.cpu);
                st.traffic.push_back((s.down as f32, s.up as f32));
                while st.cpu.len() > 60 {
                    st.cpu.pop_front();
                }
                while st.traffic.len() > 60 {
                    st.traffic.pop_front();
                }
                st.stats = s;
                if let Some(t) = top {
                    st.top = t;
                }
                self.dirty |= topic::STATS;
            }
            Msg::Eaters(v) => {
                if v.is_empty() {
                    // Windows has nothing to say now and then, for a few seconds: ask again soon.
                    self.asked = Instant::now().checked_sub(Duration::from_secs(17));
                } else if v != st.eaters {
                    st.eaters = v;
                    self.dirty |= topic::STATS;
                }
            }
            Msg::Copied(c) => self.copied(c),
            Msg::Read(t) => self.read(t),
            Msg::Rates(r) => {
                self.asking = false;
                if let Some(r) = r {
                    self.st.rates = Some((Instant::now(), r));
                    let q = self.st.draft(Field::Search).to_string();
                    self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Dragged => self.drag_on(),
            Msg::Taken(yes) => self.taken(yes),
            Msg::Icon(k, p) => {
                // Whatever is still in use will be asked for again.
                if st.icons.borrow().len() > 500 {
                    st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
                }
                st.icons.borrow_mut().insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                self.dirty |= topic::ICONS;
            }
            Msg::Apps(v) => {
                if st.apps == v {
                    return;
                }
                let gone: Vec<String> = st.apps.iter().map(|a| a.id.clone()).filter(|id| !v.iter().any(|a| a.id == *id)).collect();
                if !gone.is_empty() {
                    let mut icons = st.icons.borrow_mut();
                    for id in &gone {
                        icons.remove(id);
                    }
                    self.dirty |= topic::ICONS;
                }
                st.apps = v;
                self.mend_pins();
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH;
            }
            Msg::AppsChanged => {
                self.apps_changed(1200);
            }
            Msg::Uninstalled(_, name, Err(e)) => self.say(&format!("{}: {name}", tr("That did not work")), &e),
            Msg::Uninstalled(id, name, Ok(())) => {
                st.apps.retain(|a| a.id != id);
                st.icons.borrow_mut().remove(&id);
                let start = st.cfg.bar.start_pins.clone().filter(|v| v.contains(&id));
                let bar = Some(st.pins().to_vec()).filter(|v| v.contains(&id));
                if start.is_some() || bar.is_some() {
                    let without = |v: Vec<String>| v.into_iter().filter(|p| *p != id).collect::<Vec<_>>();
                    let (start, bar) = (start.map(without), bar.map(without));
                    self.set(|c| {
                        c.bar.start_pins = start.or(c.bar.start_pins.take());
                        c.bar.pins = bar.or(c.bar.pins.take());
                    });
                }
                self.windows();
                self.refresh_search();
                self.dirty |= topic::APPS | topic::SEARCH | topic::ICONS;
                // Its shortcut may go a moment later, so rescan once it has settled.
                self.apps_changed(2000);
                self.say(&tr("{} is uninstalled").replace("{}", &name), "");
            }
            Msg::Pins(v) => {
                st.taskbar_pins = v.iter().map(|p| p.id.clone()).collect();
                st.shortcuts = v;
                self.mend_pins();
                self.windows();
            }
            Msg::Name(exe, name) => {
                st.names.insert(exe, name);
                self.dirty |= topic::APPS | topic::STATS;
            }
            Msg::Recent(files, folders, homes) => {
                (st.recent, st.folders, st.homes) = (files, folders, homes);
                self.dirty |= topic::SEARCH;
            }
            Msg::Files(q, v) => {
                if st.draft(Field::Search).trim() == q {
                    st.results.retain(|h| !matches!(h.icon, IconRef::File(_)));
                    st.results.extend(v.iter().map(crate::search::file_hit));
                    crate::search::sort(&mut st.results);
                    self.dirty |= topic::SEARCH;
                }
            }
            Msg::Weather(w) => match w {
                Some(w) => {
                    st.weather = Some(w);
                    self.dirty |= topic::WEATHER;
                }
                // Perhaps there is no network yet.
                None => self.later(Tick::Weather, 60_000),
            },
            Msg::Towns(v) => {
                st.towns = v;
                self.dirty |= topic::VIEW;
            }
            Msg::Events(v) => {
                st.events = v;
                self.dirty |= topic::AGENDA;
            }
            Msg::Github(v) => {
                st.github = v;
                self.dirty |= topic::GITHUB;
            }
            Msg::Limits(accounts, found) => {
                if st.accounts != accounts || st.found != found {
                    (st.accounts, st.found) = (accounts, found);
                    self.dirty |= topic::LIMITS;
                }
                self.limits();
            }
            Msg::Release(a) => self.newest(a),
            Msg::Fetched(v) => {
                if st.update.busy() {
                    st.update.stage = Stage::Fetching(v);
                    self.dirty |= topic::UPDATE;
                }
            }
            Msg::Updated(Ok(())) => {
                st.update.stage = Stage::Ready;
                self.dirty |= topic::UPDATE;
                self.keep_timer();
                self.quit();
            }
            Msg::Updated(Err(e)) => {
                if self.panel() != Some(&What::Update) && !self.st.update.alone {
                    self.say(tr("That did not work"), &e);
                }
                self.st.update.stage = Stage::Failed(e);
                self.dirty |= topic::UPDATE;
            }
            Msg::Agents(now) => {
                if now != st.agents {
                    self.agents(now);
                }
            }
            Msg::Wallpaper(small, accent, blurred) => {
                st.wallpaper = Some(Bitmap::new(small.w, small.h, small.bgra));
                self.walls = blurred.into_iter().map(|(id, p)| (id, Bitmap::new(p.w, p.h, p.bgra))).collect();
                let accent = accent.unwrap_or(smooth_core::color::rgb(0x7aa2f7));
                let glass = !self.walls.is_empty();
                if accent != st.accent || glass {
                    st.accent = accent;
                    self.look();
                    self.restyle();
                }
                self.dirty |= topic::WALL;
            }
            Msg::Wallpapers(v) => {
                st.wallpapers = v;
                self.dirty |= topic::WALL;
            }
            Msg::ChosenIcon(id, path) => self.set(move |c| {
                c.bar.icons.insert(id.clone(), path.clone());
            }),
            Msg::RenderFolder(p) => self.set(move |c| {
                if !c.alerts.renders.contains(&p) {
                    c.alerts.renders.push(p.clone());
                }
            }),
            Msg::SortFolder(kind, p) => self.set(move |c| {
                c.tools.sorts.retain(|s| s.0 != kind);
                c.tools.sorts.push((kind.into(), p.clone()));
            }),
            Msg::Sorted(m) => self.sorted(m),
            Msg::Rendered(r) if !self.quiet() => {
                let long = r.took >= 60;
                let time = if long { format!(" · {}", smooth_core::files::clock(r.took * 1000)) } else { String::new() };
                self.say(tr("Render is ready"), &format!("{} · {}{time}", smooth_core::files::name_of(&r.path), crate::ui::bytes(r.size)));
                if let Some(t) = &mut self.st.toast {
                    // It comes when somebody is busy with something else.
                    t.until = t.until.max(Instant::now() + Duration::from_secs(20));
                    t.to = To::File(r.path);
                }
            }
            Msg::Rendered(_) => {}
            Msg::Area(a, gif) => self.record(a, gif),
            Msg::Recorded(r) => {
                self.st.recording = None;
                self.dirty |= topic::PILL | topic::VIEW;
                match r {
                    Ok(p) => {
                        self.keep(StashKind::Files(vec![p.clone()]));
                        self.notice(g::VIDEO, tr("The recording is ready"), smooth_core::files::name_of(&p));
                        if let Some(t) = &mut self.st.toast {
                            t.to = To::File(p);
                        }
                    }
                    Err(e) => self.say(tr("That did not work"), &e),
                }
            }
            Msg::Picked(p) => self.picked(p),
        }
    }

    // The desktop around.

    /// Everything about how it looks: language, colours, motion.
    pub fn look(&mut self) {
        let (cfg, sys) = (&self.st.cfg, self.st.look);
        smooth_core::i18n::set(cfg.general.language.tongue(sys.tongue));
        let dark = match cfg.look.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::Auto => sys.dark,
        };
        let accent = Color::parse(&cfg.look.accent).unwrap_or(self.st.accent);
        self.motion = Motion {
            style: if cfg.look.style == MotionStyle::Calm { Style::Calm } else { Style::Springy },
            speed: match cfg.look.speed {
                MotionSpeed::Relaxed => Speed::Relaxed,
                MotionSpeed::Normal => Speed::Normal,
                MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !sys.animations,
            held: false,
        };
        self.warm = cfg.look.warm(util::local_now());
        smooth_compose::play::LINEAR.store(power::linear_light(), Relaxed);
        let p = Palette::new(dark, accent, cfg.look.tint);
        self.sun = self.daylight();
        // A colour that was chosen for the glass stays that colour at any hour.
        let coat = Color::parse(&self.st.cfg.look.coat);
        self.st.pal = if self.warm { p.warm() } else { p.daylight(self.sun as f32 / 10.0) }.coated(coat);
        let c = self.st.pal.accent;
        let hex = u32::from_str_radix(c.hex().trim_start_matches('#'), 16).unwrap_or(0);
        if crate::icons::ACCENT.swap(hex, Relaxed) != hex {
            self.st.icons.borrow_mut().remove(crate::icons::FILES);
        }
        if !self.run.hands_off {
            crate::install::files_icon(c);
        }
    }
    /// Where the sun stands over the town of the weather, or else about where the clock says.
    fn daylight(&self) -> i32 {
        let cfg = &self.st.cfg;
        if !cfg.look.fx.sun || cfg.look.warm(util::local_now()) {
            return 0;
        }
        let utc = util::now();
        let (lat, lon) = cfg.weather.town.as_ref().map_or((50.0, (util::local_now() - utc) as f64 / 240.0), |t| (t.lat, t.lon));
        (smooth_core::date::daylight(smooth_core::date::sun(utc, lat, lon)) * 10.0).round() as i32
    }
    /// Without transparency in Windows there is nothing to blur.
    fn solid(&self) -> bool {
        !self.st.look.transparency || self.st.cfg.look.glass == Glass::Solid
    }
    fn wallpaper_glass(&self) -> bool {
        self.st.cfg.look.glass == Glass::Wallpaper || (self.st.cfg.look.glass == Glass::Live && !util::win11())
    }
    pub fn restyle(&mut self) {
        self.recolour(None);
    }
    /// The new colours spread from a point of the desktop, or are there at once.
    fn recolour(&mut self, from: Option<(i32, i32)>) {
        let solid = self.solid();
        let use_wall = self.wallpaper_glass();
        for s in &mut self.screens {
            let wall = self.walls.get(&s.m.id).filter(|_| use_wall);
            let from = from.map(|(x, y)| ((x - s.m.x) as f32, (y - s.m.y) as f32));
            let _ = s.restyle(&self.st, self.motion, solid, wall, from);
        }
        self.dirty = topic::ALL;
        self.edge();
    }
    pub fn wallpaper(&self) {
        let v = if self.wallpaper_glass() { self.screens.iter().map(|s| (s.m.id, s.m.x, s.m.y, s.m.w, s.m.h)).collect() } else { vec![] };
        let main = self.screens.first().map_or((0, 0), |s| (s.m.x + s.m.w / 2, s.m.y + s.m.h / 2));
        jobs::wallpaper(&self.link, main, v);
    }

    fn monitors(&self) -> Vec<util::Monitor> {
        let all = util::monitors();
        match self.run.screens {
            0 if self.st.cfg.bar.all_screens => all,
            0 => all.into_iter().take(1).collect(),
            bits => all.into_iter().enumerate().filter(|(n, _)| bits >> n & 1 == 1).map(|m| m.1).collect(),
        }
    }
    fn build(&mut self) -> Result<()> {
        self.screens.clear();
        for m in self.monitors() {
            self.screens.push(Overlay::new(&self.gfx, &self.st, &m)?);
        }
        for s in &self.screens {
            crate::drop::accept(s.input);
        }
        self.st.monitor = self.screens.first().map_or(0, |s| s.m.id);
        let px = if self.screens.iter().any(|s| s.scale > 1.55) { 96 } else { 64 };
        if crate::icons::SIZE.swap(px, Relaxed) != px {
            self.st.icons.borrow_mut().retain(|k, _| k.starts_with("tray:"));
        }
        self.restyle();
        self.reserve();
        Ok(())
    }
    /// Screens came, went or changed size.
    fn rebuild(&mut self) {
        smooth_compose::play::LINEAR.store(power::linear_light(), Relaxed);
        self.dirty |= topic::PILL;
        let same = {
            let now = self.monitors();
            now.len() == self.screens.len() && now.iter().zip(&self.screens).all(|(a, b)| *a == b.m)
        };
        if same {
            if self.gfx.recover() {
                self.restyle();
            }
            return;
        }
        self.start_over();
        let _ = self.to.light.send(power::Cmd::Refresh);
    }
    pub fn start_over(&mut self) {
        (self.shown, self.hover, self.pointer, self.focus, self.switch_cursor) = (Shown::default(), None, None, None, None);
        self.grab = crate::input::Grab::None;
        self.gfx.recover();
        if self.build().is_ok() {
            if self.failed >= GIVE_BACK {
                self.take_over();
            }
            self.failed = 0;
        } else {
            self.after(Tick::Display, 2000);
            self.failed += 1;
            if self.failed == GIVE_BACK && !self.run.trial {
                // Nothing to show, so nobody should have to do without the real one.
                keys::stop();
                tray::stop();
                taskbar::give_back(Duration::ZERO);
            }
        }
        self.wallpaper();
        self.look_around();
    }

    /// Hide the taskbar, take the keys: whatever the settings say.
    pub fn take_over(&mut self) {
        let g = &self.st.cfg.general;
        let on = !self.run.trial;
        keys::WIN.store(on && g.win_key, Relaxed);
        keys::ALT_TAB.store(on && g.alt_tab, Relaxed);
        keys::VOLUME.store(on && g.media_keys, Relaxed);
        // The list of Windows does the job when ours has nothing to show.
        let clips = g.clips_key && self.st.cfg.feeds.clipboard;
        keys::CLIPS.store(on && clips, Relaxed);
        keys::PLAYER.store(on && g.player_key, Relaxed);
        keys::HOME.store(on && g.home_key, Relaxed);
        keys::FILES.store(on && g.files_key, Relaxed);
        if on {
            crate::install::folders(g.files_key);
        }
        keys::LAYOUTS.store(on && g.layout_keys, Relaxed);
        keys::ABOVE.store(on && g.top_key, Relaxed);
        keys::TILES.store(on && g.tile_keys, Relaxed);
        keys::HINTS.store(on && g.hint_key, Relaxed);
        // Not with the hook: this one stays during games.
        if on && g.stuck_key {
            smooth_platform::stuck::start(std::sync::Arc::new(crate::stuck::say));
        } else {
            smooth_platform::stuck::stop();
        }
        self.to.renders.set(&self.st.cfg.alerts.renders);
        self.sort_downloads();
        let t = &self.st.cfg.tools;
        crate::zones::set(on && t.zones && !self.game, &t.ways);
        if on {
            crate::zones::windows_bar(t.zones);
        }
        if on && !self.game && (g.win_key || g.alt_tab || g.media_keys || g.player_key || g.home_key || g.files_key || g.layout_keys || g.top_key || g.tile_keys || g.hint_key || clips) {
            keys::start(self.link.post(Msg::Key));
        } else {
            keys::stop();
        }
        if on && g.replace_taskbar {
            taskbar::hide();
            self.after(Tick::Cover, 500);
            // Better before there is a tray host of ours in between, but not at any price.
            taskbar::finish(Duration::from_millis(300));
            tray::start(self.link.post(Msg::Tray));
        } else if on {
            tray::stop();
            taskbar::give_back(Duration::ZERO);
            self.st.tray.clear();
        }
        self.reserve();
    }
    /// Keep maximised windows off the bar, or keep an eye on whether they reach it.
    fn reserve(&mut self) {
        let c = &self.st.cfg;
        wins::FOLLOW.store(c.bar.hide == Hide::Covered, Relaxed);
        let on = c.general.replace_taskbar && !self.run.trial;
        for s in &mut self.screens {
            s.reserve(&self.st, on);
        }
    }

    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_none_or(|t| t.elapsed().as_secs() > 600) {
            self.apps_at = Some(Instant::now());
            jobs::apps(&self.link);
        }
    }
    /// Look at the apps again in `ms`, and twice more: Windows takes some seconds to put a new shortcut into its own
    /// list, or to drop one, and does not say when it has.
    fn apps_changed(&mut self, ms: u64) {
        self.apps_at = None;
        self.apps_again = vec![10_000, 4000];
        self.later(Tick::Apps, ms);
    }
    fn refresh_search(&mut self) {
        if self.panel() != Some(&What::Start) {
            return;
        }
        let q = self.st.draft(Field::Search).to_string();
        if q.trim().is_empty() {
            return;
        }
        self.st.results = crate::search::refresh(&self.st, &q, &self.st.results);
        self.st.selected = self.st.selected.min(self.st.results.len().saturating_sub(1));
    }

    /// Exchange pins that cannot be started for the apps they stand for.
    fn mend_pins(&mut self) {
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mend = |v: &[String]| smooth_core::tasks::mend(v, &st.shortcuts, &apps);
        let (bar, start) = (st.cfg.bar.pins.as_deref().map(mend), st.cfg.bar.start_pins.as_deref().map(mend));
        st.taskbar_pins = mend(&st.taskbar_pins);
        self.set(|c| (c.bar.pins, c.bar.start_pins) = (bar, start));
    }

    /// Read the list of windows and match them with apps.
    pub fn windows(&mut self) {
        let list = self.lister.list();
        let st = &mut self.st;
        let apps: Vec<(&str, &str)> = st.apps.iter().map(|a| (a.id.as_str(), a.target.as_str())).collect();
        let mut owner = HashMap::new();
        for w in &list {
            let own = smooth_core::tasks::own_shortcut(&w.aumid, &st.shortcuts, &apps).map(str::to_string);
            let app = || smooth_core::tasks::match_app(&w.aumid, &w.exe, &apps).map(|i| st.apps[i].id.clone());
            let id = own.or_else(app).unwrap_or_else(|| {
                // A pinned program that is not in the app list goes by its path.
                if !w.exe.is_empty() {
                    w.exe.clone()
                } else {
                    w.aumid.clone()
                }
            });
            owner.insert(w.hwnd, id);
        }
        let pairs: Vec<(isize, String)> = list.iter().map(|w| (w.hwnd, owner[&w.hwnd].clone())).collect();
        let pins = st.pins().to_vec();
        if st.cfg.bar.pins.is_none() && self.pins_were != pins {
            // The taskbar's pins arrive after the first look at the windows, and again with better ids. An arrangement
            // of one's own is in the settings.
            smooth_core::tasks::pins_first(&mut st.order, &pins);
            self.pins_were.clone_from(&pins);
        }
        let tasks = smooth_core::tasks::arrange(&mut st.order, &pins, &pairs, &st.cfg.bar.hidden_apps);
        for id in owner.values() {
            if id.contains(":\\") && !st.apps.iter().any(|a| a.id == *id) && !st.names.contains_key(id) {
                st.names.insert(id.clone(), util::file_stem(id));
                jobs::describe(&self.link, id.clone());
            }
        }
        if tasks != st.tasks || list != st.wins {
            self.dirty |= topic::APPS;
        }
        st.attention.retain(|h| owner.contains_key(h));
        (st.wins, st.owner, st.tasks) = (list, owner, tasks);
        self.activated();
        if let Some(p) = &self.passing {
            if let Some(h) = self.st.wins.iter().find(|w| !w.minimized && !p.known.contains(&w.hwnd)).map(|w| w.hwnd) {
                self.pass_to(h);
            }
        }
    }

    /// Step aside on screens where something covers everything; let go of the keys during games.
    pub fn look_around(&mut self) {
        let front = wins::foreground();
        let mut covered: Vec<isize> = vec![];
        self.reached.clear();
        for s in &self.screens {
            let reaches = |w: &wins::Win| !w.minimized && wins::reaches(w.hwnd, s.m.id, s.area(&self.st));
            if self.st.cfg.bar.hide == Hide::Covered && self.st.wins.iter().any(reaches) {
                self.reached.push(s.m.id);
            }
            // What is in front on that screen decides, not only what has the keyboard.
            let top = self.st.wins.iter().find(|w| w.monitor == s.m.id && !w.minimized).map(|w| w.hwnd);
            if [Some(front), top].into_iter().flatten().any(|h| wins::fullscreen(h) == Some(s.m.id)) {
                covered.push(s.m.id);
            }
        }
        let game = self.st.cfg.games.step_aside && !covered.is_empty() && {
            let exe = self.st.wins.iter().find(|w| w.hwnd == front).map(|w| w.exe.to_lowercase()).unwrap_or_default();
            let known = exe.contains("\\steamapps\\common\\") || self.st.cfg.games.exes.iter().any(|e| exe.ends_with(&e.to_lowercase())) || wins::listed_game(&exe);
            wins::fullscreen(front).is_some() && known || wins::game_running()
        };
        if game != self.game {
            self.game = game;
            if game {
                self.close(false);
                keys::stop();
            } else {
                self.take_over();
            }
            for s in &self.screens {
                s.vanish(game);
            }
            self.dirty |= topic::CLOCK;
        }
        if let Some(m) = self.revealed {
            // Shown by the pointer at the edge; hidden again once the pointer is elsewhere.
            let near = !covered.contains(&m) && self.screens.iter().any(|s| s.m.id == m && self.near(s));
            let busy = self.shown.panel.is_some() || self.shown.menu.is_some() || !matches!(self.grab, crate::input::Grab::None);
            if !near && !busy {
                self.revealed = None;
            } else {
                self.after(Tick::Look, 400);
            }
        }
        self.covered = covered;
        self.aside();
    }
    /// Show as much of the bar on each screen as is wanted there.
    pub fn aside(&mut self) {
        for n in 0..self.screens.len() {
            let id = self.screens[n].m.id;
            let full = self.covered.contains(&id);
            self.screens[n].keep_off(&self.st, full);
            let s = &self.screens[n];
            let wanted = self.st.cfg.bar.hide != Hide::Always && !self.reached.contains(&id);
            // Next to a dock the bar stays, except below something that is full screen.
            let dock = crate::views::bar::mac(&self.st);
            let away = full || !wanted && !dock;
            // It does not leave from under the pointer, except for something that is full screen.
            if !wanted && !full && !s.hides() && self.revealed.is_none() && self.near(s) {
                self.revealed = Some(id);
                self.after(Tick::Look, 400);
            }
            let s = &self.screens[n];
            let panel = self.shown.panel.as_ref().filter(|p| p.monitor == id).map(|p| in_the_middle(&p.what));
            let cargo = self.shown.cargo.as_ref().is_some_and(|c| s.concerns(c)) || self.taking.as_ref().is_some_and(|t| s.touches(t.size, t.at));
            let menu = self.shown.menu.as_ref().is_some_and(|p| p.monitor == id);
            // The card of a screenshot is the pill still, and the rest of the bar stays away.
            let shot = panel.is_some() && self.panel() == Some(&What::Shot);
            // Nor does the pill, while it is pointed at.
            let pointed = s.side == Side::Pill && matches!(self.hover, Some((w, Slot::Bar(Island::Pill), _)) if w == s.input);
            let side = Side::of(Scene {
                away,
                revealed: self.revealed == Some(id),
                used: panel == Some(false) && !shot || panel.is_none() && menu,
                middle: panel == Some(true) || cargo || self.shown.picker.as_ref().is_some_and(|p| p.monitor == id),
                news: pointed || shot || self.news(full),
            });
            // What came out of the dock keeps it there.
            let below = |p: &Option<Panel>| p.as_ref().is_some_and(|p| p.monitor == id && crate::layout::of_dock(&self.st, s.ctx, p.from.cy()) && !in_the_middle(&p.what));
            let waits = !s.docked && s.side == Side::Here && self.st.cfg.look.fx.bounce && self.starting.iter().any(|x| x.2 > HOPS / 2);
            let docked = dock && !waits && !wanted && self.revealed != Some(id) && !below(&self.shown.panel) && !below(&self.shown.menu);
            if (s.side, s.docked) != (side, docked) {
                let from = self.along(&self.screens[n]);
                self.screens[n].step_aside(&self.st, self.motion, side, docked, from);
                self.dirty |= topic::CLOCK;
            }
            if pointed {
                self.after(Tick::Look, 400);
            }
        }
    }
    /// Has the pill something to say that is worth coming out for? Over a video only the volume is.
    fn news(&self, full: bool) -> bool {
        let (st, now) = (&self.st, Instant::now());
        let secs = Duration::from_secs(st.cfg.alerts.seconds as u64);
        // A code is offered for longer than anyone wants the pill in the way.
        let code = st.code.as_ref().is_some_and(|c| c.until > now && (c.copied || c.until - now + secs > CODE));
        let shot = st.shot.is_some_and(|s| s.until > now);
        st.volume_until.is_some_and(|t| t > now) || !full && (shot || st.toast.as_ref().is_some_and(|t| t.until > now) || code)
    }
    /// Where the pointer is on the desktop. Automatic checks only pretend to have one.
    pub fn pointer(&self) -> (i32, i32) {
        if self.run.hands_off {
            self.last
        } else {
            util::cursor()
        }
    }
    /// How far the pointer is from the edge the bar is at, if it is on that screen.
    pub fn depth(&self, s: &Overlay) -> Option<i32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then_some(if crate::layout::apps_low(&self.st) { s.m.y + s.m.h - y } else { y - s.m.y })
    }
    /// Where along the bar the pointer is, if it is on that screen.
    fn along(&self, s: &Overlay) -> Option<f32> {
        let (x, y) = self.pointer();
        (util::monitor_at(x, y) == s.m.id).then(|| s.point(x - s.m.x, 0).0)
    }
    pub fn at_edge(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) <= (6.0 * s.scale).max(4.0))
    }
    /// The pointer is on the small apps, and that calls the large ones.
    pub fn on_tasks(&self, s: &Overlay) -> bool {
        let (x, y) = self.pointer();
        let (a, b) = s.point(x - s.m.x, y - s.m.y);
        util::monitor_at(x, y) == s.m.id && s.on_tasks(a, b)
    }
    fn near(&self, s: &Overlay) -> bool {
        self.depth(s).is_some_and(|d| (d as f32) < (crate::layout::depth(&self.st) + 24.0) * s.scale)
    }

    fn power(&mut self) {
        let b = power::battery();
        if b != self.st.battery {
            self.st.battery = b;
            self.dirty |= topic::POWER;
        }
    }
    /// Speak of a break after a long time, but not into a film, a game or a render.
    fn rest(&mut self) {
        let load = self.load.since();
        if !self.visible || util::idle_seconds() >= 180 {
            self.sat = 0;
            return;
        }
        self.sat += 1;
        // Whoever ends in the middle of its work does not say so.
        self.st.progress.retain(|h, _| wins::exists(*h));
        self.ends.keep(wins::exists);
        let n = self.st.cfg.alerts.breaks;
        if n > 0 && self.sat >= n && !self.quiet() && !self.game && self.covered.is_empty() && load < 0.7 && !self.working(true) {
            let long = smooth_core::date::span(self.sat as i64 * 60);
            self.sat = 0;
            self.notice(g::MOON, tr("Time for a break"), &format!("{} {long}", tr("At the computer for")));
        }
    }
    /// The clock covers the screen when nobody has been there for a while and nothing is being watched.
    fn nobody(&mut self) {
        let n = self.st.cfg.tools.rest;
        // Staying awake keeps the screen on by itself; that is no film.
        let film = crate::rest::watched(power::screen_wanted(), self.st.awake);
        if n > 0 && self.visible && !self.game && !film && self.covered.is_empty() && self.st.recording.is_none() && !self.run.trial && util::idle_seconds() >= n * 60 {
            crate::rest::start(self.face());
        }
    }
    pub fn face(&self) -> crate::rest::Face {
        crate::rest::face(&self.st, self.warm)
    }
    /// A film of that part of the screen, until somebody ends it.
    fn record(&mut self, area: [i32; 4], gif: bool) {
        let videos = smooth_platform::apps::personal_dirs().into_iter().find(|d| d.0 == 4).map(|d| d.1);
        let Some(dir) = videos.map(|v| std::path::Path::new(&v).join(smooth_core::APP)).filter(|d| std::fs::create_dir_all(d).is_ok()) else {
            return self.say(tr("That did not work"), tr("Videos"));
        };
        let name = format!("{} {}.{}", tr("Screen recording"), smooth_core::date::stamp(util::local_now()), if gif { "gif" } else { "mp4" });
        let want = smooth_platform::record::Want { area, gif, sound: self.st.cfg.tools.sound, path: dir.join(name).to_string_lossy().into() };
        let r = smooth_platform::record::start(want, self.link.post(Msg::Recorded));
        crate::area::frame(area, r.flag());
        self.st.recording = Some(r);
        self.dirty |= topic::PILL | topic::VIEW;
    }
    /// The colours follow the clock.
    fn night(&mut self) {
        if self.st.cfg.look.warm(self.st.now) != self.warm {
            self.look();
            self.restyle();
            self.dirty = topic::ALL;
            crate::files::restyle_all();
        } else if self.shown.panel.is_none() && self.daylight() != self.sun {
            self.look();
            self.restyle();
            self.dirty = topic::ALL;
        }
    }
    /// Nothing falls asleep by itself while it was told not to.
    pub fn hold(&self) {
        let timer = self.st.sleep_at.is_some() && self.st.cfg.tools.off.hold;
        power::stay_awake(self.st.awake || timer, self.st.awake);
    }
    pub fn off_start(&mut self) {
        let secs = self.st.cfg.tools.off.secs(util::local_now());
        if secs == 0 {
            return self.say(tr("Choose a time first"), "");
        }
        (self.st.sleep_at, self.st.sleep_waits) = (Some(util::now() + secs), false);
        self.after(Tick::Sleep, 100);
        self.hold();
        self.dirty |= topic::ALL;
    }
    pub fn off_later(&mut self, minutes: u32) {
        self.st.sleep_waits = false;
        self.st.sleep_at = self.st.sleep_at.filter(|_| minutes > 0).map(|t| t + minutes as i64 * 60);
        self.st.toast.take_if(|t| t.to == To::StayUp);
        if self.st.sleep_at.is_none() {
            self.cancel(Tick::Sleep);
            self.notice(g::MOON, tr("The timer is off"), tr("The computer stays on"));
        }
        self.hold();
        self.dirty |= topic::ALL;
    }
    /// The last minute is announced. Work that is not finished comes first.
    fn sleepy(&mut self) {
        let Some(at) = self.st.sleep_at else { return };
        let left = at - util::now();
        let off = self.st.cfg.tools.off.clone();
        let busy = off.wait && (self.st.recording.is_some() || self.working(false));
        // Somebody may be watching the seconds.
        let seen = matches!(self.panel(), Some(What::Quick(Quick::Sleep)));
        if seen {
            self.dirty |= topic::VIEW;
        }
        if left > 60 {
            return self.after(Tick::Sleep, if seen { 1000 } else { (left - 60).min(20) as u64 * 1000 });
        }
        if busy {
            if !std::mem::replace(&mut self.st.sleep_waits, true) {
                self.notice(g::MOON, tr("The timer waits"), tr("First what is being copied or rendered is finished"));
                self.dirty |= topic::ALL;
            }
            self.st.sleep_at = Some(util::now() + 61);
            return self.after(Tick::Sleep, 5000);
        }
        self.st.sleep_waits = false;
        let (glyph, name) = crate::views::quick::ending(off.end);
        if left > 0 {
            if self.st.toast.as_ref().is_none_or(|t| t.to != To::StayUp) {
                self.chime(Chime::Done);
                self.notice(glyph, &format!("{}: {}", tr("In a moment"), name.to_lowercase()), tr("Click here to stop it"));
                if let Some(t) = &mut self.st.toast {
                    (t.to, t.until) = (To::StayUp, Instant::now() + Duration::from_secs(left as u64));
                }
            }
            return self.after(Tick::Sleep, 1000);
        }
        (self.st.sleep_at, self.st.toast) = (None, None);
        self.hold();
        self.close(false);
        self.save();
        self.dirty |= topic::ALL;
        // A test only says so.
        if self.run.trial {
            return self.say("zzz", name);
        }
        use smooth_core::config::End;
        let force = !off.gentle;
        match off.end {
            End::Sleep => util::session::sleep(),
            End::Hibernate => util::session::hibernate(),
            End::Lock => util::session::lock(),
            End::SignOut => util::session::sign_out(force),
            End::Restart => util::session::restart(force),
            End::ShutDown => util::session::shut_down(force),
        }
    }
    /// Tell who sorts the downloads what the settings say.
    fn sort_downloads(&self) {
        let t = &self.st.cfg.tools;
        let own = smooth_core::sorting::rules(&t.sort_own);
        let dir = || match self.run.trial {
            // A test does not touch the real ones.
            true => Some(util::data_dir().join("Downloads").to_string_lossy().into_owned()),
            false => smooth_platform::apps::personal_dirs().into_iter().find(|d| d.0 == 1).map(|d| d.1),
        };
        let on = t.sort && (!own.is_empty() || !t.sorts.is_empty());
        let plan = on.then(dir).flatten().map(|dir| smooth_platform::inbox::Plan { dir, own, kinds: t.sorts.clone() });
        self.to.inbox.set(plan);
    }
    /// A download went to its folder.
    fn sorted(&mut self, m: smooth_platform::inbox::Moved) {
        use smooth_core::files::{name_of, parent};
        if self.quiet() {
            return;
        }
        // Those that come together are one message.
        let mut all = self.st.toast.as_mut().map_or(vec![], |t| std::mem::take(&mut t.back));
        all.push(m);
        let (_, to) = &all[all.len() - 1];
        let same = all.iter().all(|a| parent(&a.1) == parent(to));
        let title = if all.len() > 1 { plural(all.len() as u64, "file", "files", ["plik", "pliki", "plików"]) } else { name_of(to).to_string() };
        let (to, body) = (to.clone(), if same { format!("→ {}", name_of(&parent(to))) } else { tr("Each in its folder").to_string() });
        self.notice(g::DOWNLOAD, &title, &body);
        if let Some(t) = &mut self.st.toast {
            t.until = t.until.max(Instant::now() + Duration::from_secs(10));
            (t.to, t.back) = (To::File(to), all);
        }
    }
    pub fn put_back(&mut self) {
        let Some(t) = self.st.toast.take() else { return };
        let bad = t.back.iter().filter(|m| self.to.inbox.back(m).is_none()).count();
        match bad {
            0 => self.notice(g::CHECK, tr("Back in Downloads"), ""),
            _ => self.say(tr("That did not work"), tr("The file is in use or is no longer there")),
        }
        self.dirty |= topic::NOTES;
    }
    /// Windows of the file manager ask where their icon is, and get the answer from here.
    fn nests(&self) {
        let mut v = vec![];
        if self.st.cfg.look.fx.nest && self.st.look.animations {
            for t in self.st.tasks.iter().filter(|t| t.windows.iter().any(|h| wins::ours(*h))) {
                let Some(s) = t.windows.first().and_then(|h| self.screens.iter().find(|s| s.m.id == util::monitor_of(*h))).or(self.screens.first()) else { continue };
                if let Some(at) = s.icon_at(&t.id) {
                    v.extend(t.windows.iter().map(|h| (*h, at)));
                }
            }
        }
        win::NESTS.set(v);
    }
    /// The file manager is done.
    fn filed(&mut self, what: win::Filed, n: usize, path: String) {
        use win::Filed::*;
        let title = match what {
            Copied => tr("Copied"),
            Moved => tr("Moved"),
            Packed => tr("Packed"),
            Unpacked => tr("Unpacked"),
        };
        let one = smooth_core::files::name_of(&path).to_string();
        let body = if n > 1 { plural(n as u64, "file", "files", ["plik", "pliki", "plików"]) } else { one };
        if self.quiet() {
            return;
        }
        self.chime(Chime::Done);
        self.notice(g::CHECK, title, &format!("{body} → {}", smooth_core::files::name_of(&smooth_core::files::parent(&path))));
        if let Some(t) = &mut self.st.toast {
            t.to = To::File(path);
        }
    }
    pub fn chime(&self, c: Chime) {
        if self.st.cfg.alerts.sounds && !self.run.trial && !self.game {
            smooth_platform::chime::play(c);
        }
    }
    /// The window in front wears the accent colour.
    fn edge(&self) {
        use smooth_platform::edge;
        if self.run.trial {
            return;
        }
        if !self.st.cfg.look.edge || self.game {
            return edge::off();
        }
        let h = wins::foreground();
        if h != 0 && !self.screens.iter().any(|s| s.input == h) {
            let c = self.st.pal.accent;
            edge::front(h, [c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    /// The window that a key is about; not one of ours without a title.
    fn meant(&self) -> Option<isize> {
        wins::in_front().filter(|h| !self.screens.iter().any(|s| s.input == *h))
    }
    pub fn above(&mut self) {
        let Some(h) = self.meant() else { return };
        let title = wins::title(h);
        match util::briefly(move || wins::above(h)) {
            Some(true) => self.notice(g::PIN, tr("On top of other windows"), &title),
            Some(false) => self.notice(g::UNPIN, tr("No longer on top"), &title),
            None => self.notice(g::PIN, tr("Windows does not allow it for this window"), &title),
        }
    }
    pub fn thinner(&mut self) {
        let Some(h) = self.meant() else { return };
        let title = wins::title(h);
        match util::briefly(move || wins::thinner(h)) {
            Some(n) => self.notice(g::EYE, &tr("Window: {} % solid").replace("{}", &n.to_string()), &title),
            None => self.notice(g::EYE, tr("Windows does not allow it for this window"), &title),
        }
    }
    /// Something of our own with a sign that says what it is about.
    pub fn notice(&mut self, sign: char, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.sign = Some(sign);
        }
    }
    /// Give the time since the last look to the app that was in front, unless nobody was there.
    fn screen_time(&mut self) {
        let now = util::now();
        let secs = now - self.used.1;
        self.used.1 = now;
        // Another project may have been opened in the same window since.
        if self.st.active != 0 && wins::exists(self.st.active) {
            let h = self.st.active;
            self.about = wins::folder_of(h).and_then(|f| smooth_core::journal::project(&f)).or_else(|| smooth_core::journal::project(&wins::title(h))).unwrap_or_default();
        } else {
            self.about.clear();
        }
        // Who plays with a controller or watches a film touches neither the keys nor the mouse.
        let watching = self.st.track.as_ref().is_some_and(|t| t.playing && t.app == self.used.0);
        let patience = if self.game {
            15 * 60
        } else if watching {
            3 * 3600
        } else {
            180
        };
        if self.visible && (1..=300).contains(&secs) && util::idle_seconds() < patience && !self.used.0.is_empty() {
            let id = self.used.0.clone();
            // Only what it is for is kept of a page, never its title.
            let kind = smooth_core::journal::site(&id, &if self.st.active != 0 { wins::title(self.st.active) } else { String::new() });
            let kind = kind.or(self.game.then_some(smooth_core::journal::Kind::Leisure));
            self.st.screen.add(self.st.today(), &id, secs);
            let to = util::to_local(now);
            self.st.journal.add(smooth_core::journal::Span { from: to - secs, to, app: id, project: self.about.clone(), kind });
            self.unsaved.screen = true;
            self.after(Tick::Save, 60_000);
            self.dirty |= topic::SCREEN;
        }
    }

    // Panels.

    pub fn panel(&self) -> Option<&What> {
        self.shown.panel.as_ref().map(|p| &p.what)
    }
    /// The screen to open something on when nobody said which.
    pub fn here(&self) -> isize {
        let (x, y) = util::cursor();
        let m = util::monitor_at(x, y);
        if self.screens.iter().any(|s| s.m.id == m) {
            m
        } else {
            self.st.monitor
        }
    }
    pub fn screen(&self, id: isize) -> Option<&Overlay> {
        self.screens.iter().find(|s| s.m.id == id)
    }

    /// Open a panel. `from`: what it belongs to; found out when not given.
    pub fn open(&mut self, what: What, monitor: Option<isize>, from: Option<Rect>) {
        self.clear_tray_menu();
        self.close_menu();
        self.cancel(Tick::Unhover);
        // A screen that has just lost its bar cannot show anything.
        let monitor = monitor.filter(|m| self.screen(*m).is_some()).unwrap_or_else(|| match &self.shown.panel {
            Some(p) => p.monitor,
            None => self.here(),
        });
        let (what, from) = match what {
            What::Tour(n) => {
                if !self.st.cfg.general.welcomed {
                    self.set(|c| c.general.welcomed = true);
                }
                // What is not on this bar is passed over, in the direction one is going.
                let back = matches!(self.panel(), Some(What::Tour(m)) if n < *m);
                let there = |n: u8| crate::views::tour::STOPS[n as usize].is_none() || self.screen(monitor).is_some_and(|s| s.stop(n).is_some());
                let mut way: Vec<u8> = if back { (0..=n).rev().collect() } else { (n..=crate::views::tour::LAST).collect() };
                way.push(crate::views::tour::LAST);
                let n = way.into_iter().find(|n| there(*n)).unwrap_or(crate::views::tour::LAST);
                (What::Tour(n), self.screen(monitor).and_then(|s| s.stop(n)))
            }
            w => (w, from),
        };
        let island = match &what {
            What::Widget(i) => *i,
            What::Weather | What::Quick(_) => Island::Status,
            What::Windows(_) => Island::Apps,
            What::Start if crate::views::bar::mac(&self.st) => Island::Apps,
            _ => Island::Pill,
        };
        let from = from.or_else(|| {
            let s = self.screen(monitor)?;
            s.island(island).or_else(|| s.island(Island::Pill))
        });
        let fresh = self.panel() != Some(&what);
        let was = std::mem::take(&mut self.soft);
        self.shown.panel = Some(Panel { what: what.clone(), monitor, from: from.unwrap_or(rect(0.0, 0.0, 0.0, 0.0)) });
        self.passing = None;
        self.shown.tip = None;
        self.st.monitor = monitor;
        self.focus = None;
        self.set_field(None);
        if fresh {
            self.switch_cursor = matches!(what, What::Switcher).then(|| self.pointer());
        }
        if fresh || was {
            self.prepare(&what);
        }
        self.dirty |= topic::VIEW;
        if what != What::Switcher && !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                let front = wins::foreground();
                if front != h {
                    if !self.screens.iter().any(|s| s.input == front) {
                        self.before = front;
                    }
                    win::focus(h);
                }
            }
        }
    }
    /// Open by pointing: no keyboard, and it leaves with the pointer.
    pub fn open_soft(&mut self, what: What, monitor: isize, from: Rect) {
        self.hear(&what);
        self.shown.panel = Some(Panel { what, monitor, from });
        self.shown.tip = None;
        self.soft = true;
        self.dirty |= topic::VIEW;
    }
    fn watch_knob(&self, seen: bool) {
        let its = self.st.track.as_ref().is_some_and(|t| knob::known(&t.app));
        let _ = self.to.knob.send(knob::Cmd::Watch(seen && its));
    }
    /// How loud each program is matters only to who shows it.
    fn hear(&self, w: &What) {
        let _ = self.to.audio.send(audio::Cmd::Watch(matches!(w, What::Quick(Quick::Sound) | What::Player | What::Home)));
        self.watch_knob(matches!(w, What::Player | What::Home));
    }
    /// Have ready what a panel is going to show.
    fn prepare(&mut self, w: &What) {
        self.hear(w);
        match w {
            What::Start => {
                self.st.drafts.insert(Field::Search, TextBox::default());
                (self.st.results, self.st.selected) = (vec![], 0);
                self.set_field(Some(Field::Search));
                self.refresh_apps();
                jobs::recent(&self.link, self.st.cfg.search.recent);
            }
            What::Clips => self.open_clips(),
            What::Reply => self.set_field(Some(Field::Reply)),
            What::Home => {
                self.st.day = self.st.today();
                self.st.now = util::local_now();
            }
            What::Quick(q) => {
                self.st.mode = power::mode();
                self.st.plans = power::plans();
                let _ = self.to.light.send(power::Cmd::Refresh);
                match q {
                    Quick::Wifi | Quick::Bluetooth => {
                        self.forget_password();
                        self.after(Tick::Rescan, 0);
                    }
                    Quick::Main => {
                        let _ = self.to.net.send(net::Cmd::Refresh);
                    }
                    _ => {}
                }
            }
            What::Update if self.st.update.release.is_none() => self.look_for_update(),
            What::Widget(Island::Wallpaper) => jobs::wallpapers(&self.link),
            What::Widget(Island::Ai) => self.after(Tick::Limits, 0),
            What::Widget(Island::ScreenTime) => {
                self.st.screen_day = 0;
                self.st.usage = Default::default();
                self.screen_time();
            }
            What::Widget(Island::Memory | Island::Cpu | Island::Disk | Island::Network) => {
                self.st.top.clear();
                self.later(Tick::Stats, 0);
            }
            What::Settings(_) => {
                let c = &self.st.cfg;
                for (f, t) in [(Field::Name, &c.general.name), (Field::Font, &c.look.font), (Field::Zones, &c.tools.ways), (Field::Sorting, &c.tools.sort_own), (Field::Github, &c.feeds.github)] {
                    self.st.drafts.insert(f, TextBox::new(t));
                }
                self.st.autostart = crate::install::autostart();
                self.st.claude_ready = crate::install::claude_ready();
            }
            _ => {}
        }
    }
    /// Close what is open. `back`: return the keyboard to whoever had it.
    pub fn close(&mut self, back: bool) {
        self.clear_tray_menu();
        self.close_menu();
        self.shown.tip = None;
        let Some(p) = self.shown.panel.take() else { return };
        self.commit_field();
        self.set_field(None);
        self.close_note();
        self.forget_password();
        if matches!(p.what, What::Welcome(_)) && !self.st.cfg.general.welcomed {
            self.set(|c| c.general.welcomed = true);
        }
        let _ = self.to.audio.send(audio::Cmd::Watch(false));
        self.watch_knob(false);
        self.focus = None;
        self.soft = false;
        self.switch_cursor = None;
        self.dirty |= topic::VIEW;
        self.later(Tick::Trim, 5000);
        let mine = wins::foreground();
        if back && self.before != 0 && self.screens.iter().any(|s| s.input == mine) && wins::exists(self.before) {
            wins::activate(self.before);
        }
        self.before = 0;
    }
    pub fn forget_password(&mut self) {
        self.st.wifi_ask = None;
        self.st.drafts.remove(&Field::WifiPassword);
    }
    pub fn close_menu(&mut self) {
        if self.shown.menu.take().is_some() {
            self.focus = None;
            self.dirty |= topic::VIEW;
        }
    }
    pub fn open_menu(&mut self, what: What, monitor: isize, x: f32, y: f32) {
        self.shown.tip = None;
        self.cancel(Tick::Tip);
        self.focus = None;
        self.shown.menu = Some(Panel { what, monitor, from: rect(x, y, 0.0, 0.0) });
        self.dirty |= topic::VIEW;
        if !self.run.hands_off {
            if let Some(h) = self.screen(monitor).map(|s| s.input) {
                if wins::foreground() != h {
                    self.before = wins::foreground();
                    win::focus(h);
                }
            }
        }
    }
    /// Whether this is already open, in any of its variants.
    pub fn is_open(&self, w: &What, monitor: isize) -> bool {
        self.shown.panel.as_ref().is_some_and(|p| p.monitor == monitor && (p.what == *w || matches!((&p.what, w), (What::Quick(_), What::Quick(_)))))
    }

    // Things that happen to the user.

    fn notes(&mut self, e: notify::Event) {
        match e {
            notify::Event::Denied => self.st.notes_denied = true,
            notify::Event::All(v, new) => {
                self.st.notes_denied = false;
                self.st.notes = v;
                // Pictures of people go when their messages do.
                let notes = &self.st.notes;
                self.st.icons.borrow_mut().retain(|k, _| k.strip_prefix(FACE).is_none_or(|p| notes.iter().any(|n| n.face.as_ref().is_some_and(|f| f.path == p))));
                let fresh: Vec<_> = self.st.notes.iter().filter(|n| new.contains(&n.id) && !self.st.cfg.alerts.muted.contains(&n.aumid)).cloned().collect();
                // An app calls until it is in front, or until nothing is left of what it said.
                let front = self.st.owner.get(&self.st.active).cloned().unwrap_or_default();
                let of: HashSet<String> = self.st.notes.iter().map(|n| self.st.sender(n)).collect();
                let new: Vec<String> = fresh.iter().map(|n| self.st.sender(n)).filter(|id| *id != front).collect();
                let calling: HashSet<String> = self.st.calling.drain().filter(|id| of.contains(id)).chain(new).collect();
                self.st.calling = calling;
                self.dirty |= topic::APPS;
                for n in fresh.into_iter().rev() {
                    self.toast(n);
                }
            }
        }
        self.dirty |= topic::NOTES;
    }
    pub fn quiet(&self) -> bool {
        self.st.cfg.alerts.do_not_disturb || self.st.timer.as_ref().is_some_and(|t| t.focus && t.paused.is_none())
    }
    /// Let the pill say something.
    pub fn toast(&mut self, n: notify::Note) {
        // The same thing said twice: by a program and by the phone, or as a balloon that Windows
        // turns into a notification.
        let text = format!("{}\n{}", n.title, n.body);
        let again = self.said.0 == text && self.said.1.elapsed() < Duration::from_secs(4);
        self.said = (text, Instant::now());
        if again || self.told_by_shot(&n.aumid) {
            return;
        }
        // The agents of T3 Code are told about by `agents`, which knows the thread.
        if self.st.cfg.alerts.agents != Agents::Off && self.st.t3().is_some_and(|a| a.id == self.st.sender(&n)) {
            return;
        }
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        if self.st.cfg.alerts.codes {
            if let Some(d) = smooth_core::codes::find(&format!("{}\n{}", n.title, n.body)) {
                let from = if n.title.is_empty() { n.app.clone() } else { n.title.clone() };
                self.keep(StashKind::Code { code: d.clone(), from: from.clone() });
                self.st.code = Some(Code { digits: d, from, copied: false, until: Instant::now() + CODE });
                self.dirty |= topic::PILL;
                return;
            }
        }
        if self.st.cfg.alerts.in_pill && !self.quiet() {
            self.st.toast = Some(Toast { note: n, until: Instant::now() + secs, to: To::Sender, sign: None, back: vec![] });
            self.dirty |= topic::NOTES;
        }
    }
    /// A message of our own.
    pub fn say(&mut self, title: &str, body: &str) {
        let n = notify::Note { id: 0, app: smooth_core::APP.into(), aumid: String::new(), title: title.into(), body: body.into(), at: util::now(), face: None, link: None, reply: None };
        self.st.toast = Some(Toast { note: n, until: Instant::now() + Duration::from_secs(self.st.cfg.alerts.seconds as u64), to: To::Sender, sign: None, back: vec![] });
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// A tray app can only take focus for its menu if the foreground app grants it.
    pub fn begin_tray_menu(&mut self, input: isize, window: isize, pid: u32) {
        if pid == 0 || self.run.hands_off {
            return;
        }
        if wins::foreground() != input {
            win::focus(input);
        }
        self.tray_menu = Some(TrayMenu { window, pid, input, focus: MenuFocus::Waiting });
        self.after(Tick::TrayMenu, 500);
    }

    pub fn resume_tray_input(&mut self, input: isize) {
        if !self.run.hands_off && self.tray_menu.as_ref().is_some_and(|menu| menu.input == input) && wins::foreground() != input {
            win::focus(input);
        }
    }

    fn clear_tray_menu(&mut self) {
        self.tray_menu = None;
        self.cancel(Tick::TrayMenu);
    }

    fn tray_foreground(&mut self, settled: bool) {
        let Some(menu) = &mut self.tray_menu else { return };
        let front = wins::foreground();
        let foreground = if front == menu.input {
            Foreground::Panel
        } else if wins::pid(util::hwnd(front)) == menu.pid {
            Foreground::Owner
        } else {
            Foreground::Elsewhere
        };
        match menu.focus.change(foreground, settled, wins::exists(menu.window)) {
            tray_menu::Action::KeepWaiting => {}
            tray_menu::Action::TrackOwner => {
                menu.focus = MenuFocus::App;
                self.cancel(Tick::TrayMenu);
            }
            tray_menu::Action::WaitForExit => self.later(Tick::TrayMenu, 120),
            tray_menu::Action::Clear => self.clear_tray_menu(),
            tray_menu::Action::Close => self.close(false),
            tray_menu::Action::Restore => {
                let input = menu.input;
                self.clear_tray_menu();
                win::focus(input);
            }
        }
    }

    fn tray(&mut self, e: tray::Event) {
        match e {
            tray::Event::Icons(v) => {
                let mut icons = self.st.icons.borrow_mut();
                icons.retain(|k, _| !k.starts_with("tray:"));
                for (i, t) in v.iter().enumerate() {
                    let b = t.image.as_ref().map(|p| Bitmap::new(p.w, p.h, p.bgra.clone()));
                    icons.insert(format!("tray:{i}"), b);
                }
                drop(icons);
                self.st.tray = v;
                self.dirty |= topic::TRAY;
            }
            tray::Event::Progress(h, v, stopped) => {
                let was = self.st.progress.get(&h).copied();
                let now = match v {
                    // It says only that it has stopped, and stays where it is.
                    Some(v) if v < 0.0 => was.map(|w| (w.0, stopped)),
                    // By hundredths: nobody sees more.
                    Some(v) => Some(((v * 100.0).round() / 100.0, false)),
                    None => None,
                };
                // At the end is done, though some never take their ring away.
                let seen = self.ends.say(h, now.filter(|n| !n.1).map(|n| n.0), was.is_some(), Instant::now());
                if was != now && seen {
                    match now {
                        Some(n) => self.st.progress.insert(h, n),
                        None => self.st.progress.remove(&h),
                    };
                    self.dirty |= topic::APPS | topic::PILL;
                }
                self.full_rings();
            }
            tray::Event::Balloon { hwnd, title, body } => {
                let exe = self.st.tray.iter().find(|i| i.hwnd == hwnd).and_then(|i| util::process_path(tray::owner_pid(i))).unwrap_or_default();
                let id = self.st.apps.iter().find(|a| a.target.eq_ignore_ascii_case(&exe)).map_or(exe, |a| a.id.clone());
                if !self.st.cfg.alerts.muted.contains(&id) {
                    let app = self.st.app_name(&id);
                    self.toast(notify::Note { id: 0, app, aumid: id, title, body, at: util::now(), face: None, link: None, reply: None });
                }
            }
        }
    }
    fn full_rings(&mut self) {
        let now = Instant::now();
        for h in self.ends.over_by(now) {
            if self.st.progress.remove(&h).is_some() {
                self.dirty |= topic::APPS | topic::PILL;
            }
        }
        if let Some(t) = self.ends.next(now) {
            self.at(Tick::Full, t + Duration::from_millis(20));
        }
    }
    /// Whether some program is at work. One whose ring has just been full may still be writing its file.
    fn working(&self, stopped: bool) -> bool {
        self.st.progress.values().any(|p| stopped || !p.1) || self.ends.writing(Instant::now())
    }
    /// Say when a limit is nearly used up, and when it is back.
    fn limits(&mut self) {
        let now = util::now();
        let seats = usage::seats(&self.st.cfg.ai, &self.st.accounts);
        let mut news = vec![];
        for (p, seat) in self.st.accounts.iter().zip(seats) {
            for w in &p.windows {
                let is = w.current(now);
                let was = self.used_up.insert((p.id.clone(), w.label.clone(), w.length), is.used);
                if let Some(t) = was.and_then(|was| usage::turn(was, is.used)).filter(|_| seat != Seat::Hidden) {
                    news.push((p.name.clone(), t, is));
                }
            }
        }
        if self.st.cfg.ai.warn && !self.quiet() {
            for (name, t, w) in news {
                let what = crate::views::widgets::window_name(&w);
                let limit = |used| crate::views::bar::limit(&self.st.cfg.ai, used);
                match t {
                    Turn::NearlyOut if w.resets_at > now => {
                        self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}, {} {}", limit(w.used), tr("resets in"), smooth_core::date::span(w.resets_at - now)))
                    }
                    Turn::NearlyOut => self.say(&format!("{name}: {}", tr("limit nearly used up")), &format!("{what}: {}", limit(w.used))),
                    Turn::Fresh => self.say(&format!("{name}: {}", tr("limit is back")), &what),
                }
            }
        }
    }
    /// Agents have moved on. What matters most is told, unless the user is looking at T3 Code anyway.
    fn agents(&mut self, now: Option<Vec<Agent>>) {
        let was = std::mem::replace(&mut self.st.agents, now);
        self.dirty |= topic::APPS | topic::PILL;
        let (Some(was), Some(now)) = (was, &self.st.agents) else { return };
        let mut news = smooth_core::agents::news(&was, now);
        news.retain(|a| a.phase.wanted(self.st.cfg.alerts.agents));
        let Some(a) = news.into_iter().max_by_key(|a| (a.phase.waits(), a.phase == Phase::Failed)).cloned() else { return };
        let app = self.st.t3().map_or(String::new(), |a| a.id.clone());
        let looking = !app.is_empty() && self.st.owner.get(&self.st.active) == Some(&app);
        if looking || self.quiet() {
            return;
        }
        let body = [crate::views::bar::doing(a.phase), a.project.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
        self.say(&a.title, &body);
        if let Some(t) = &mut self.st.toast {
            (t.note.app, t.note.aumid, t.to) = ("T3 Code".into(), app, To::Thread(a.id));
        }
    }
    // New versions.

    /// The first moments of this copy. If it is an update, or one that had to be taken back, that is worth a word.
    fn arrived(&mut self) {
        let kept = file("timer.json");
        if kept.exists() {
            let t: KeptTimer = store::load(&kept);
            let _ = std::fs::remove_file(kept);
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms as u64);
                self.st.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            }
        }
        let was = self.memory.clone();
        let own = Version::own();
        let news = self.memory.begin(own);
        if self.memory != was {
            crate::install::refresh();
            let _ = store::save(&crate::update::memory_file(), &self.memory);
        }
        // Whoever has just updated may ask at once what is new. Otherwise there is no hurry, and maybe no network yet.
        self.after(Tick::Update, if news == Some(News::Updated) { 1000 } else { 40_000 });
        // By then the old copy has seen that this one is well.
        self.after(Tick::Clean, 40_000);
        let own = own.to_string();
        match news {
            Some(News::Updated) => self.say_update(&tr("Shelly is now {}").replace("{}", &own), tr("Click to see what is new")),
            Some(News::Failed(v)) => self.say_update(&tr("Shelly {} did not start").replace("{}", &v), &tr("So this is {} again").replace("{}", &own)),
            None => {}
        }
    }
    /// A word about a version; a click on it shows more.
    fn say_update(&mut self, title: &str, body: &str) {
        self.say(title, body);
        if let Some(t) = &mut self.st.toast {
            t.to = To::Update;
            t.until += Duration::from_secs(6);
        }
    }
    /// Install what was found, when nobody would notice: it takes a second or two.
    fn renew(&mut self) {
        let Some(r) = self.st.update.newer().cloned() else { return };
        if self.st.update.busy() || !self.st.cfg.general.updates || r.version.to_string() == self.memory.bad {
            return;
        }
        if self.game || self.shown.panel.is_some() || util::idle_seconds() < IDLE {
            return self.later(Tick::Renew, 20_000);
        }
        (self.st.update.stage, self.st.update.alone) = (Stage::Fetching(0.0), true);
        self.dirty |= topic::UPDATE;
        crate::update::fetch(&self.link, r, self.run.trial);
    }
    pub fn look_for_update(&mut self) {
        if !self.st.update.busy() {
            self.st.update.stage = Stage::Looking;
            self.dirty |= topic::UPDATE;
            crate::update::look(&self.link);
            self.later(Tick::Update, LOOK);
        }
    }
    fn newest(&mut self, a: Answer) {
        let u = &mut self.st.update;
        if u.busy() {
            return;
        }
        let asked = u.stage == Stage::Looking;
        u.stage = Stage::Rest;
        match a {
            Answer::Newest(r) => (u.release, u.looked) = (Some(r), Some(util::local_now())),
            Answer::Nothing => u.looked = Some(util::local_now()),
            Answer::Silence => {
                if asked {
                    u.stage = Stage::Failed(tr("GitHub does not answer").into());
                }
                self.later(Tick::Update, 30 * 60_000);
            }
        }
        self.dirty |= topic::UPDATE;
        if self.st.cfg.general.updates {
            // Said when it has happened.
            return self.renew();
        }
        // Told once for each version, and not while somebody wants quiet. A later look tells it then.
        let Some(v) = self.st.update.newer().map(|r| r.version) else { return };
        let looking = asked || matches!(self.panel(), Some(What::Update));
        if (looking || !self.quiet() && !self.game) && self.memory.tell(v) {
            let _ = store::save(&crate::update::memory_file(), &self.memory);
            if looking {
                return;
            }
            self.say_update(&tr("Shelly {} is here").replace("{}", &v.to_string()), tr("Click to see what is new"));
        }
    }
    /// A timer goes on in the next copy.
    fn keep_timer(&self) {
        if let Some(t) = &self.st.timer {
            let t = KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus };
            let _ = store::save(&file("timer.json"), &t);
        }
    }

    fn timer_done(&mut self) {
        let Some(t) = self.st.timer.take() else { return };
        if self.st.cfg.alerts.sounds {
            self.chime(Chime::Timer);
        } else {
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK);
            }
        }
        let len = smooth_core::date::exact(t.total);
        self.notice(g::TIMER, if t.focus { tr("Focus is over") } else { tr("Time is up") }, &len);
        self.dirty |= topic::TIMER;
    }

    // Settings and files.

    /// Change the settings and do whatever follows from the change.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) {
        let was = self.st.cfg.clone();
        f(&mut self.st.cfg);
        self.st.cfg.repair();
        let now = self.st.cfg.clone();
        if was == now {
            return;
        }
        self.unsaved.config = true;
        self.after(Tick::Save, 400);
        if was.look != now.look || was.general.language != now.general.language {
            if was.look.font != now.look.font {
                self.gfx.shared.set_family(&now.look.font);
            }
            let pal = self.st.pal;
            self.look();
            // Not while a slider is pulled: every step would be a wave of its own.
            let calm = self.motion.reduced || !now.look.fx.tide || matches!(self.grab, crate::input::Grab::Slide(..));
            if was.look.glass != now.look.glass {
                self.wallpaper();
            }
            if self.st.pal != pal && !calm {
                // At once, before anything is painted in the new colours.
                self.recolour(Some(self.pointer()));
            } else {
                self.after(Tick::Restyle, 25);
            }
        }
        if was.general.size != now.general.size || was.bar.edge != now.bar.edge || was.bar.shape != now.bar.shape || was.bar.all_screens != now.bar.all_screens {
            let open = self.shown.panel.clone();
            let at = open.as_ref().and_then(|p| Some(self.screen(p.monitor)?.scrolled(&p.what)));
            self.start_over();
            // Stay in the settings while trying things out.
            if let Some(p) = open {
                if let Some(s) = self.screens.iter_mut().find(|s| s.m.id == p.monitor) {
                    s.resume = at.map(|y| (p.what.clone(), y));
                }
                self.open(p.what, Some(p.monitor), None);
            }
        }
        let g = |c: &Config| {
            let g = &c.general;
            (
                g.replace_taskbar,
                g.win_key,
                g.alt_tab,
                g.media_keys,
                g.clips_key && c.feeds.clipboard,
                (g.player_key, g.home_key),
                (g.layout_keys, g.top_key, g.tile_keys, g.hint_key, g.stuck_key),
                c.bar.reserve_space,
                c.bar.hide,
            )
        };
        if g(&was) != g(&now) {
            self.take_over();
            self.look_around();
        }
        if !now.alerts.shots || !now.feeds.clipboard {
            self.drop_shot();
        }
        if was.look.edge != now.look.edge {
            self.edge();
        }
        if was.alerts.renders != now.alerts.renders {
            self.to.renders.set(&now.alerts.renders);
        }
        if was.tools != now.tools {
            self.sort_downloads();
        }
        if was.weather.town != now.weather.town {
            self.st.weather = None;
            self.st.towns.clear();
            self.later(Tick::Weather, 0);
        }
        if was.feeds.calendars != now.feeds.calendars {
            self.st.events.clear();
            self.later(Tick::Calendars, 0);
        }
        if was.alerts.agents != now.alerts.agents {
            self.after(Tick::Agents, 0);
        }
        if was.ai != now.ai {
            self.after(Tick::Limits, 0);
        }
        if now.general.updates && !was.general.updates {
            self.look_for_update();
        }
        if was.feeds.github != now.feeds.github {
            self.st.github.clear();
            self.later(Tick::Github, 0);
        }
        if was.bar.pins != now.bar.pins || was.bar.hidden_apps != now.bar.hidden_apps {
            self.windows();
        }
        if was.bar.pins != now.bar.pins || was.bar.start_pins != now.bar.start_pins {
            crate::search::pins_changed(&mut self.st);
        }
        if was.bar.icons != now.bar.icons || was.bar.magnify != now.bar.magnify {
            self.after(Tick::Restyle, 0);
        }
        self.dirty = topic::ALL;
    }

    pub fn save(&mut self) {
        let u = std::mem::take(&mut self.unsaved);
        let st = &self.st;
        let mut ok = true;
        if u.config {
            ok &= st.cfg.save(&file("config.toml")).is_ok();
            crate::files::restyle_all();
        }
        if u.todos {
            ok &= store::save(&file("todos.json"), &st.todos).is_ok();
        }
        if u.own {
            ok &= store::save(&file("events.json"), &st.own).is_ok();
        }
        if u.stash {
            ok &= store::save(&file("stash.json"), &st.stash).is_ok();
        }
        if u.screen {
            ok &= store::save(&file("screen.json"), &st.screen).is_ok();
            ok &= store::save(&file("journal.json"), &st.journal).is_ok();
        }
        if !ok {
            // The disk may be full or busy; what is not written yet is not forgotten.
            self.unsaved = u;
            self.later(Tick::Save, 30_000);
        }
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
    fn leave(&mut self) {
        self.screen_time();
        self.save();
        audio::stop_listening();
        crate::rest::close();
        if !self.run.trial {
            smooth_platform::edge::off();
            util::briefly(|| {
                wins::all_solid();
                Some(())
            });
            crate::zones::windows_bar(false);
        }
        if let Some(r) = self.st.recording.take() {
            r.finish(Duration::from_secs(6));
        }
        keys::stop();
        tray::stop();
        self.screens.clear();
        if !self.run.trial {
            taskbar::give_back(Duration::from_secs(2));
        }
    }

    // For the parts of the program that live in other files.

    pub fn link_host(&self) -> isize {
        self.host
    }
    /// Whose keyboard it was before a panel took it, or 0.
    pub fn before(&self) -> isize {
        self.before
    }
}

/// Start the interface and stay in it until the end.
pub fn start(run: Run) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
    // Animations need it for as long as the thread runs.
    let _queue =
        unsafe { CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })? };
    // For dragging things onto the bar.
    unsafe { windows::Win32::System::Ole::OleInitialize(None)? };
    App::new(run)?.main_loop();
    Ok(())
}
