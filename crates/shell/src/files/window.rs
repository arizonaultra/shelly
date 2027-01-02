//! The window of the file manager. Everything is handled inside the window procedure, because
//! Windows runs loops of its own while a menu is open, a border is pulled or files are dragged.
mod kit;
mod more;
mod one;

use super::fold::Sweep;
use super::view::{self, Part, PARTS};
use super::work::{Link, Msg, Player, Works};
use super::*;
use smooth_compose::glass::{fade, ui_color};
use smooth_compose::{Gfx, Layer};
use smooth_core::config::{Config, MotionSpeed, Theme};
use smooth_platform::disk::{About, Line, Picked};
use smooth_platform::util::{self, hwnd, id};
use std::sync::mpsc::Receiver;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

const CLASS: PCWSTR = w!("ShellyFiles");
/// Timers.
const BLINK: usize = 1;
const TIP: usize = 2;
const FILM: usize = 3;
const LOOK: usize = 4;
const AGAIN: usize = 5;
const JOBS: usize = 6;
const LATE: usize = 7;
/// Milliseconds a list keeps showing the last folder while the next one is being read.
const PATIENCE: u32 = 150;

/// Things that make Windows run a loop of its own, so they wait until the window's data is free.
enum Later {
    Menu {
        at: (i32, i32),
        lines: Vec<(Line, Act)>,
        about: About,
    },
    /// Files, and whether they come from the shelf.
    Drag(Vec<String>, bool),
    Open(String),
    Properties(Vec<String>),
    /// Ask for a folder, and put these there.
    Send {
        from: Vec<String>,
        cut: bool,
        near: String,
    },
    Close,
    Show(SHOW_WINDOW_CMD),
    /// Over the whole screen, or back to its place.
    Cover(bool),
}
#[derive(Clone)]
enum Act {
    None,
    Do(Cmd),
    Go(String),
    Tab(String),
    FavName(usize),
    FavMove(usize, isize),
    FavRemove(usize),
    /// The set takes the tabs that are open now.
    FavTabs(usize),
    CloseOthers(usize, usize),
    /// Off the list of closed folders, this one or all.
    Forget(Option<String>),
    Labelled(u8),
    /// The colour and the sign of the chosen folders.
    Paint(Option<u8>, Option<u8>),
    Template(String),
    OpenFav(usize),
    Expand(String),
    /// Back or forward by so many steps.
    Steps(Cmd, usize),
    /// What lies on the shelf goes into the open folder; `true` moves it.
    Unshelve(bool),
    /// One file leaves the shelf.
    PutBack(String),
    CopyPath(String),
    Favour(String),
    Properties(String),
    /// What is chosen goes into this folder, or into one that is asked for; `true` moves it.
    Send(Option<String>, bool),
    /// What is in the clipboard goes there.
    PasteTo(String),
    Sort(Col),
    /// The other way round.
    Turn,
    /// Choose all that are like the chosen ones.
    Alike(Alike),
    Words(Words),
    Terminal(String),
    Beside(String),
    Window(String),
    Pin(String),
    /// Into a folder of the map.
    Enter(map::Way),
    /// Shown in its folder.
    Reveal(String),
    Run(String),
    /// Away with it; `true` for good.
    Bin(String, bool),
}
/// In what files are alike.
#[derive(Clone, Copy)]
enum Alike {
    Type,
    Label,
    Day,
}
/// How the chosen files are written down.
#[derive(Clone, Copy)]
enum Words {
    Quoted,
    Stems,
    Folder,
    Link,
    /// Name, size, date and place, ready for a table.
    Table,
}
enum Grab {
    /// The button went down on a row; nothing has moved yet.
    Row {
        pane: usize,
        row: usize,
        x: f32,
        y: f32,
        keep: bool,
    },
    Band {
        pane: usize,
        x: f32,
        y: f32,
        base: HashSet<String>,
    },
    Bar(usize, f32),
    TreeBar(f32),
    Split(Cmd),
    Edge(Col, f32, f32),
    Text(Field),
    Seek,
    Loud,
    Tab(usize, usize, f32),
    Shelf(f32, f32),
    /// Over the arrows of folders, see `Model::sweep`.
    Arrows,
}

struct App {
    m: Model,
    win: isize,
    scale: f32,
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    back: SpriteVisual,
    layers: [Layer; 7],
    dirty: [bool; 7],
    spots: [Vec<(Rect, Hit)>; 7],
    rx: Receiver<Msg>,
    works: Works,
    listing: HashSet<String>,
    again: HashSet<String>,
    watched: Vec<String>,
    later: Vec<Later>,
    /// The key 0 has been seen going down.
    nought: bool,
    grab: Option<Grab>,
    mouse: (f32, f32),
    /// What was on the shelf was dropped in this window.
    unshelved: bool,
    player: Option<Player>,
    film: Option<String>,
    looked: Option<String>,
    /// The file that gets a field for its name as soon as it is in the list.
    name_next: bool,
    tree_to: Option<String>,
    /// When something was typed last to find a file.
    typed: Instant,
    stepped: Instant,
    /// Fingers on a touchpad move the lists.
    fine: crate::win::Fine,
    touched: bool,
    rolling: bool,
    high: u16,
    closing: bool,
    look: String,
    icons: [Option<HICON>; 2],
    /// Icons in earlier colours. The window may show one until its message has come.
    worn: Vec<HICON>,
    /// Tabs that were closed, the last one at the end.
    closed: Vec<(usize, Tab)>,
    /// When a word was selected by a double click; one more click takes all.
    twice: Option<Instant>,
    /// Over what files are being held, and since when.
    held: Option<(Hit, Instant)>,
    /// What was typed before Tab began to complete the path, how far it got, and what that gave.
    tabbed: Option<(String, usize, String)>,
    /// Copies that wait for an answer.
    plans: Vec<smooth_platform::bulk::Plan>,
    /// The settings as they are in the file, as far as this window knows.
    known: Saved,
    /// The comparison is only made to make the folders alike.
    sync_next: bool,
    /// Whether the tree, the second list and the preview were there the last time.
    parts: [bool; 3],
    /// How fast everything moves.
    pace: f32,
    /// What each of the lists showed: the tab, its folder, and whether that is a search.
    lay: [(usize, String, bool); 2],
    /// Since when a list waits for the folder it went to.
    waits: [Option<Instant>; 2],
    /// Something lies over the window.
    above: bool,
    /// Parts that are only painted for the light under the pointer.
    hot: [bool; 7],
    /// The field that was being typed in, and the size, when it was painted last.
    field: Option<Field>,
    sized: (f32, f32),
    second: Option<super::second::Second>,
}
thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Do something with the window's data, then what had to wait. `None` when somebody has it already.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    let (r, later) = APP.with(|a| {
        let mut a = a.try_borrow_mut().ok()?;
        let a = a.as_mut()?;
        let r = f(a);
        a.after();
        Some((r, std::mem::take(&mut a.later)))
    })?;
    later.into_iter().for_each(run_later);
    Some(r)
}
fn run_later(l: Later) {
    let Some(win) = APP.with(|a| a.try_borrow().ok().and_then(|a| a.as_ref().map(|a| a.win))) else { return };
    match l {
        Later::Menu { at, lines, about } => {
            let (l, acts): (Vec<Line>, Vec<Act>) = lines.into_iter().unzip();
            let p = disk::menu(win, at, &l, &about);
            with(|a| match p {
                Picked::Ours(i) => a.act(acts[i].clone()),
                Picked::Verb(v) => match v.as_str() {
                    "rename" => a.run(Cmd::Rename),
                    "delete" => a.run(Cmd::Delete),
                    "cut" => a.run(Cmd::Cut),
                    "copy" => a.run(Cmd::Copy),
                    "paste" => a.run(Cmd::Paste),
                    _ => a.run(Cmd::Open),
                },
                _ => {}
            });
        }
        Later::Drag(paths, shelf) => {
            let mut to = DROPEFFECT_NONE;
            if let Ok(d) = disk::data(&paths) {
                if let Some((size, px, grip)) = with(|a| a.hand(&paths)).flatten() {
                    let _ = disk::dress(&d, size, &px, grip);
                }
                // Who takes them also moves them; nothing is deleted here.
                to = unsafe { SHDoDragDrop(Some(hwnd(win)), &d, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK) }.unwrap_or(DROPEFFECT_NONE);
            }
            with(|a| {
                a.m.drop = None;
                a.m.carrying = false;
                if shelf {
                    // Taken: it is empty again. Whoever moved them does not say so.
                    let gone = to != DROPEFFECT_NONE || std::mem::take(&mut a.unshelved);
                    a.put_by(|v| v.retain(|p| !gone && std::path::Path::new(p).exists()));
                }
                a.all();
            });
        }
        Later::Open(p) => {
            if let Err(e) = disk::open(win, &p) {
                with(|a| a.say(e));
            }
        }
        Later::Send { from, cut, near } => {
            let title = if cut { t("Move to a folder", "Переместить в папку") } else { t("Copy to a folder", "Скопировать в папку") };
            if let Some(to) = disk::ask_folder(win, title, &near) {
                with(|a| a.put(from, &to, cut));
            }
        }
        Later::Properties(p) => disk::properties(win, &p),
        Later::Close => unsafe {
            let _ = PostMessageW(Some(hwnd(win)), WM_CLOSE, WPARAM(0), LPARAM(0));
        },
        Later::Cover(on) => cover(hwnd(win), on),
        Later::Show(SW_MINIMIZE) => minimize(hwnd(win)),
        Later::Show(c) => unsafe {
            let _ = ShowWindow(hwnd(win), c);
        },
    }
}

thread_local!(static PLACE: std::cell::Cell<Option<WINDOWPLACEMENT>> = const { std::cell::Cell::new(None) });
fn covers() -> bool {
    PLACE.get().is_some()
}
/// The window flies into its icon and cannot be seen any more, if the shell says where that is.
fn nestle(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || !util::system_look().animations {
            return false;
        }
        let Some(to) = crate::win::nest(id(h)) else { return false };
        let on: BOOL = true.into();
        let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, &on as *const _ as _, 4);
        smooth_compose::thumbs::fly(h.0 as isize, to, Duration::from_millis(260)).is_ok()
    }
}
fn minimize(h: HWND) {
    unsafe {
        nestle(h);
        let _ = ShowWindow(h, SW_MINIMIZE);
        let off: BOOL = false.into();
        for a in [DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED] {
            let _ = DwmSetWindowAttribute(h, a, &off as *const _ as _, 4);
        }
    }
}
/// Without a frame, on top of everything, and as big as the screen; and all of that taken back.
fn cover(h: HWND, on: bool) {
    // A window for tests does not come between anybody and the screen.
    if on == covers() || on && std::env::var("SMOOTH_TEST").is_ok_and(|v| v != "cover") {
        return;
    }
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        let frame = WS_OVERLAPPEDWINDOW.0 as isize;
        if on {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let at = util::monitor_of(id(h));
            let Some(m) = util::monitors().into_iter().find(|m| m.id == at) else { return };
            if GetWindowPlacement(h, &mut p).is_err() {
                return;
            }
            PLACE.set(Some(p));
            SetWindowLongPtrW(h, GWL_STYLE, style & !frame);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), m.x, m.y, m.w, m.h, SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
        } else if let Some(p) = PLACE.take() {
            SetWindowLongPtrW(h, GWL_STYLE, style | frame);
            let _ = SetWindowPlacement(h, &p);
            let _ = SetWindowPos(h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
        }
    }
}

fn store() -> std::path::PathBuf {
    util::data_dir().join("files.json")
}
pub(super) fn read() -> Option<Saved> {
    serde_json::from_str(&smooth_core::store::read(&store())?).ok()
}
fn write(saved: &Saved) {
    if let Ok(s) = serde_json::to_string_pretty(saved) {
        let _ = std::fs::create_dir_all(util::data_dir());
        let _ = smooth_core::store::write_atomic(&store(), s.as_bytes());
    }
}
/// As fast as the bar moves.
fn pace() -> f32 {
    match Config::load(&util::data_dir().join("config.toml")).look.speed {
        MotionSpeed::Relaxed => 0.72,
        MotionSpeed::Normal => 1.0,
        MotionSpeed::Snappy => 1.4,
    }
}
/// The language chosen in the settings of the shell.
fn speak() {
    let cfg = Config::load(&util::data_dir().join("config.toml"));
    let to = cfg.general.language.tongue(util::system_look().tongue);
    smooth_core::i18n::set(to);
    RU.store(to == smooth_core::i18n::Tongue::Ru, Relaxed);
}
/// The same colours as the bar.
fn look() -> Palette {
    let cfg = Config::load(&util::data_dir().join("config.toml"));
    let sys = util::system_look();
    let dark = match cfg.look.theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::Auto => sys.dark,
    };
    let accent = Color::parse(&cfg.look.accent).unwrap_or(smooth_core::color::rgb(0xa78bfa));
    let p = Palette::new(dark, accent, cfg.look.tint);
    let coat = Color::parse(&cfg.look.coat);
    let night = cfg.look.warm(util::local_now());
    deep(if night { p.warm() } else { p }.coated(coat), night && coat.is_none())
}

impl App {
    fn all(&mut self) {
        self.dirty = [true; 7];
    }
    fn touch(&mut self, p: Part) {
        self.dirty[PARTS.iter().position(|x| *x == p).unwrap()] = true;
    }
    fn lists(&mut self) {
        [Part::Top, Part::Pane(0), Part::Pane(1), Part::View].into_iter().for_each(|p| self.touch(p));
    }
    fn say(&mut self, s: impl Into<String>) {
        self.m.note = Some(s.into());
        self.lists();
    }
    fn timer(&self, id: usize, ms: Option<u32>) {
        unsafe {
            match ms {
                Some(ms) => {
                    SetTimer(Some(hwnd(self.win)), id, ms, None);
                }
                None => {
                    let _ = KillTimer(Some(hwnd(self.win)), id);
                }
            }
        }
    }
    /// After every message: look up what is needed, and have the window painted.
    fn after(&mut self) {
        self.arrive();
        self.ask();
        let used = self.m.used();
        for d in &used {
            if !self.m.dirs.contains_key(d) {
                self.list(d);
            }
        }
        if used != self.watched {
            self.works.watch.set(used.clone());
            self.watched = used;
        }
        let shown = self.m.shown();
        let key = shown.as_ref().map(|e| format!("{}:{}", e.modified, e.path));
        if key != self.looked {
            self.looked = key;
            self.stop_film();
            self.touch(Part::View);
            // Not for every file that is passed with the arrow keys.
            self.timer(LOOK, Some(90));
        }
        self.stir();
        if self.dirty.contains(&true) || self.moving() {
            unsafe {
                let _ = InvalidateRect(Some(hwnd(self.win)), None, false);
            }
        }
    }
    /// Set in motion what is not where it was.
    fn stir(&mut self) {
        let s = &self.m.saved;
        let parts = [s.tree, s.dual, s.view];
        for (n, on) in parts.into_iter().enumerate() {
            if on != std::mem::replace(&mut self.parts[n], on) && !self.m.still {
                self.m.ease.slide(n);
            }
        }
        for n in 0..2 {
            let (at, tab) = (self.m.panes[n].active, self.m.panes[n].tab());
            if tab.found.is_none() && !self.m.dirs.contains_key(&tab.path) {
                continue;
            }
            let now = (at, tab.path.clone(), tab.found.is_some());
            if now != self.lay[n] {
                self.lay[n] = now;
                // What was said was about something else.
                self.hush();
                self.m.flows[n] = Default::default();
                if !self.m.still {
                    self.m.ease.settle(n);
                }
            }
            if self.dirty[2 + n] {
                self.flow(n);
            }
        }
    }
    /// Rows that have another place now set out for it.
    fn flow(&mut self, n: usize) {
        let Some(b) = self.m.body(n) else { return };
        let tab = self.m.panes[n].tab();
        let (from, to) = self.m.seen(n, b.w, b.h);
        // Folders that open have a movement of their own.
        let glide = !self.m.still && !self.m.folds[n].busy() && self.m.ease.fresh(n) == 0.0 && !self.m.ease.sliding();
        let wide = if tab.grid { -b.w } else { b.w };
        let rows: Vec<_> = (from..to).map(|k| (tab.rows[k].e.path.clone(), view::place(&self.m, tab, k, b.w))).collect();
        let made = tab.made;
        self.m.flows[n].see((made, wide), rows.into_iter(), glide);
    }
    fn moving(&self) -> bool {
        self.m.ease.moving() || self.scrolling()
    }
    /// Something moves within the lists.
    fn scrolling(&self) -> bool {
        self.m.ease.moving() || self.rolls()
    }
    /// Their lines are on the move.
    fn rolls(&self) -> bool {
        let far = |s: &Scroll| (s.at - s.to).abs() > 0.4;
        self.m.folds.iter().any(|f| f.moving())
            || self.m.flows.iter().any(|f| f.moving())
            || self.m.panes.iter().any(|p| p.moving())
            || matches!(&self.m.dialog, Some(Dialog::Map(c)) if far(&c.list) || far(&c.types))
            || matches!(&self.m.dialog, Some(Dialog::Kit(k)) if far(&k.list))
            || far(&self.m.tree_scroll)
            || far(&self.m.shut_scroll)
            || far(&self.m.tree_aside)
            || far(&self.m.panes[0].tab().scroll)
            || (self.m.saved.dual && far(&self.m.panes[1].tab().scroll))
    }
    fn list(&mut self, dir: &str) {
        if dir.is_empty() {
            return self.works.drives();
        }
        if self.listing.insert(dir.into()) {
            self.works.list(dir.into());
        } else {
            // It changed while it was being read.
            self.again.insert(dir.into());
        }
    }
    /// The folder a list went to has not been read yet. An empty list in between would only flicker.
    fn waiting(&self, n: usize) -> bool {
        let tab = self.m.panes[n].tab();
        self.waits[n].is_some_and(|t| t.elapsed().as_millis() < PATIENCE as u128) && tab.found.is_none() && !self.m.dirs.contains_key(&tab.path)
    }
    /// Which parts may turn into their new look: those that something happened to, not those that move by
    /// themselves or follow the hand.
    fn turning(&mut self) -> [bool; 7] {
        let field = self.m.edit.as_ref().map(|e| e.0.clone());
        let typing = std::mem::replace(&mut self.field, field.clone()) == field && field.is_some();
        let hot = std::mem::take(&mut self.hot);
        let sized = std::mem::replace(&mut self.sized, (self.m.w, self.m.h)) != (self.m.w, self.m.h);
        if self.m.still || typing || sized || self.grab.as_ref().is_some_and(|g| !matches!(g, Grab::Text(_) | Grab::Row { .. })) || self.m.ease.sliding() {
            return [false; 7];
        }
        let lists = self.rolls() || self.m.folds.iter().any(|f| f.busy()) || self.m.ease.fresh(0) + self.m.ease.fresh(1) > 0.0;
        std::array::from_fn(|i| {
            let part = PARTS[i];
            let stirs = match part {
                Part::Tree | Part::Pane(_) | Part::Shut => lists,
                Part::Over => {
                    matches!(&self.m.dialog, Some(Dialog::Map(c)) if c.list.at != c.list.to || c.types.at != c.types.to) || matches!(&self.m.dialog, Some(Dialog::Kit(k)) if k.list.at != k.list.to)
                }
                Part::View => self.m.ease.lights() || self.player.is_some(),
                _ => false,
            };
            self.dirty[i] && !hot[i] && !stirs
        })
    }
    /// The lists, and whether something in them is on the move. The others need no painting.
    fn stirring(&self) -> [(Part, bool); 4] {
        let m = &self.m;
        let far = |s: &Scroll| s.at != s.to;
        let fold = |n: usize| m.folds[n].moving() || m.folds[n].busy();
        let pane = |n: usize| far(&m.panes[n].tab().scroll) || m.panes[n].moving() || m.flows[n].moving() || fold(n);
        [(Part::Tree, far(&m.tree_scroll) || far(&m.tree_aside) || fold(TREE)), (Part::Pane(0), pane(0)), (Part::Pane(1), pane(1)), (Part::Shut, far(&m.shut_scroll))]
    }
    fn paint(&mut self) {
        let soft = self.turning();
        let busy = self.moving();
        if busy {
            // The first frame after a rest is not late, however long ago the last one was.
            let dt = if self.rolling { self.stepped.elapsed().as_secs_f32().min(0.05) } else { 1.0 / 60.0 };
            let dt = dt * self.pace;
            let stirs = self.stirring();
            self.m.folds.iter_mut().for_each(|f| f.step(dt));
            self.m.flows.iter_mut().for_each(|f| f.step(dt));
            // A notch is a jump to be smoothed; fingers are smooth already, and want it right under them.
            let k = 1.0 - (-dt * if self.touched { 60.0 } else { 20.0 }).exp();
            let step = |s: &mut Scroll| {
                s.at += (s.to - s.at) * k;
                if (s.at - s.to).abs() <= 0.4 {
                    s.at = s.to;
                }
            };
            if let Some(Dialog::Map(c)) = &mut self.m.dialog {
                if [&c.list, &c.types].iter().any(|s| s.at != s.to) {
                    self.dirty[6] = true;
                }
                step(&mut c.list);
                step(&mut c.types);
            }
            if let Some(Dialog::Kit(k)) = &mut self.m.dialog {
                self.dirty[6] |= k.list.at != k.list.to;
                step(&mut k.list);
            }
            step(&mut self.m.tree_scroll);
            step(&mut self.m.shut_scroll);
            step(&mut self.m.tree_aside);
            for p in &mut self.m.panes {
                step(&mut p.tabs[p.active].scroll);
                p.step(dt);
            }
            if self.m.ease.sliding() {
                self.all();
            } else {
                let all = self.m.ease.settling();
                stirs.into_iter().filter(|s| s.1 || all).for_each(|s| self.touch(s.0));
            }
            if self.m.ease.lights() {
                self.touch(Part::View);
            }
            for (i, v) in self.spots.iter().enumerate() {
                self.dirty[i] |= v.iter().any(|s| self.m.ease.has(&s.1));
            }
            self.m.ease.step(dt, self.m.hover.as_ref());
        }
        self.stepped = Instant::now();
        self.rolling = busy;
        let far = self.dirty[4];
        for i in 0..PARTS.len() {
            if matches!(PARTS[i], Part::Pane(n) if self.waiting(n)) {
                // Its lines are no longer there to be clicked.
                self.spots[i].clear();
                continue;
            }
            if std::mem::take(&mut self.dirty[i]) {
                if let Err(e) = self.paint_part(i, soft[i]) {
                    // The graphics card went away; everything is painted once more on the next one.
                    if self.gfx.recover() {
                        self.all();
                        break;
                    }
                    eprintln!("{e}");
                }
            }
        }
        if let Some(Err(e)) = self.second.as_ref().filter(|_| far).map(|s| s.paint(&self.m, self.player.as_ref())) {
            eprintln!("{e}");
        }
        let films = self.m.films_wanted.take();
        if !films.is_empty() {
            self.works.films(films);
        }
        let wanted = self.m.wanted.take();
        if !wanted.is_empty() {
            for k in self.works.pictures(wanted) {
                self.m.pics.borrow_mut().remove(&k);
            }
        }
        if busy {
            let _ = unsafe { DwmFlush() };
        }
    }
    fn paint_part(&mut self, i: usize, soft: bool) -> Result<()> {
        let part = PARTS[i];
        let l = &self.layers[i];
        let shown = part != Part::Over || self.m.over();
        let Some(r) = view::part_rect(&self.m, part).filter(|r| shown && r.w >= 1.0 && r.h >= 1.0) else {
            self.spots[i].clear();
            if part == Part::Over && std::mem::take(&mut self.above) && !self.m.still {
                return smooth_compose::glass::fade(&l.visual, None, 0.0, Duration::from_millis(90), Duration::ZERO);
            }
            // Of what is going out, the end is still to be seen.
            return if part == Part::Over { Ok(()) } else { l.visual.SetIsVisible(false) };
        };
        let k = self.scale;
        if part == Part::Over {
            self.shoot_map();
        }
        let l = &self.layers[i];
        let mut spots = vec![];
        let all = view::whole(&self.m, part, r);
        let time = if soft && (part != Part::Over || self.above) { Duration::from_secs_f32(0.12 / self.pace) } else { Duration::ZERO };
        l.repaint(r.w, r.h, k, time, |p| spots = view::draw(part, &self.m, p, all))?;
        l.visual.SetOffset(Vector3 { X: (r.x * k).round(), Y: (r.y * k).round(), Z: 0.0 })?;
        l.visual.SetIsVisible(true)?;
        if part == Part::Over && !std::mem::replace(&mut self.above, true) {
            let time = if self.m.still { Duration::ZERO } else { Duration::from_millis(110) };
            smooth_compose::glass::fade(&l.visual, Some(0.0), 1.0, time, Duration::ZERO)?;
        }
        self.spots[i] = spots;
        if part == Part::View || (part == Part::Over && self.m.big) {
            self.place_film(all)?;
        }
        Ok(())
    }
    fn place_film(&self, r: Rect) -> Result<()> {
        let Some(p) = &self.player else { return Ok(()) };
        let k = self.scale;
        // In the preview, or over everything.
        let home = &self.layers[if self.m.big { 5 } else { 4 }].visual;
        let at = p.visual.Parent();
        if at.as_ref().ok() != Some(&home.cast()?) {
            if let Ok(at) = at {
                at.Children()?.Remove(&p.visual)?;
            }
            home.Children()?.InsertAtTop(&p.visual)?;
        }
        let s = if self.m.big { super::panels::look_stage(self.m.w, self.m.h, true) } else { view::stage(r.w, r.h).inset(4.0, 4.0) };
        p.visual.SetOffset(Vector3 { X: s.x * k, Y: s.y * k, Z: 0.0 })?;
        // As sharp as the larger of the two screens needs it.
        p.size(s.w * k, s.h * k, self.second.as_ref().map(|s| s.size()));
        // Where a sound has no picture, its icon stays in sight.
        let sound = self.m.shown().is_some_and(|e| !is_film(&e.name));
        p.visual.SetIsVisible(!sound)
    }
    fn resized(&mut self, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        (self.m.w, self.m.h) = (w as f32 / self.scale, h as f32 / self.scale);
        let _ = self.back.SetSize(Vector2 { X: w as f32, Y: h as f32 });
        self.m.maximized = unsafe { IsZoomed(hwnd(self.win)) }.as_bool();
        self.m.clamp();
        self.all();
        self.paint();
    }
    /// The window's icon in the colour of the interface.
    fn dress(&mut self) {
        let dpi = unsafe { GetDpiForWindow(hwnd(self.win)) };
        for (n, (which, size)) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)].into_iter().enumerate() {
            let px = unsafe { windows::Win32::UI::HiDpi::GetSystemMetricsForDpi(size, dpi) }.max(16) as u32;
            let Some(i) = crate::icons::folder(self.m.pal.accent, px).and_then(|p| p.hicon()) else { continue };
            unsafe {
                // Posted: this window cannot be asked while it is at work.
                let _ = PostMessageW(Some(hwnd(self.win)), WM_SETICON, WPARAM(which as usize), LPARAM(i.0 as isize));
                if let Some(old) = self.icons[n].replace(i) {
                    self.worn.push(old);
                }
            }
        }
    }
    fn restyle(&mut self) {
        self.m.still = !util::system_look().animations;
        self.pace = pace();
        speak();
        if self.m.ru != RU.load(Relaxed) {
            self.m.ru ^= true;
            self.m.rebuild_all();
            self.m.grow_tree();
            self.retitle();
            self.all();
        }
        let pal = look();
        let key = format!("{pal:?}");
        if key == self.look {
            return;
        }
        self.look = key;
        self.m.pal = pal;
        if let Some(Dialog::Map(c)) = &mut self.m.dialog {
            c.turn += 1;
        }
        self.dress();
        disk::dark_menus(pal.dark);
        unsafe {
            let dark = BOOL::from(pal.dark);
            let _ = DwmSetWindowAttribute(hwnd(self.win), DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        }
        // Not see-through: Windows leaves traces of earlier frames behind a window whose title is
        // painted over, and paints the strip of the title in a colour of its own.
        if let Ok(b) = self.gfx.compositor.CreateColorBrushWithColor(ui_color(pal.solid)) {
            let _ = self.back.SetBrush(&b);
        }
        self.all();
    }

    // ---- Going places ----

    fn go(&mut self, n: usize, path: &str, note: bool) {
        let was = self.m.panes[n].tab().path.clone();
        let shape = self.m.shape_of(path);
        let p = &mut self.m.panes[n];
        let tab = &mut p.tabs[p.active];
        if was != path {
            tab.wear(shape);
        }
        if tab.found.take().is_some() {
            self.works.stop_search();
        }
        let same = was == path;
        if !same {
            tab.seen.insert(was.clone(), (tab.scroll.to, tab.focus.clone()));
        }
        // Back in a folder, everything is where it was left.
        let (mut left, mut on) = (None, None);
        if !same && (!note || within(&was, path)) {
            if let Some((y, f)) = tab.seen.get(path) {
                (left, on) = (Some(*y), f.clone());
            }
        }
        // Leaving the filter or a search keeps what was selected.
        let kept: Vec<String> = if same { tab.sel.iter().cloned().collect() } else { on.into_iter().collect() };
        if was != path && note {
            tab.back.push(was.clone());
            tab.fwd.clear();
        }
        tab.walk(path);
        tab.filter.clear();
        tab.label = 0;
        tab.sel.clear();
        (tab.focus, tab.anchor) = (None, None);
        tab.scroll.put(0.0);
        // Coming out of a folder, it is the one that is selected.
        tab.want = if within(&was, path) && was != path {
            let mut at = was;
            while !parent(&at).eq_ignore_ascii_case(path) && !at.is_empty() {
                at = parent(&at);
            }
            vec![at]
        } else {
            kept
        };
        self.m.find.clear();
        self.m.edit = None;
        self.m.note = None;
        self.visit(path);
        if self.m.diff.as_ref().is_some_and(|d| !within(path, &d.roots[n])) {
            self.uncompare();
        }
        self.list(path);
        // The tree opens on the way there.
        let mut at = if self.m.pinned(path) { String::new() } else { parent(path) };
        while !at.is_empty() {
            self.m.tree_open.insert(at.clone());
            at = if self.m.pinned(&at) { String::new() } else { parent(&at) };
        }
        if n == 0 && !same && self.m.saved.dual {
            if let Some(p) = self.m.saved.pairs.iter().find_map(|x| x.beside(path)) {
                self.works.pair(path.into(), p);
            }
        }
        self.m.rebuild_all();
        if let Some(y) = left {
            let p = &mut self.m.panes[n];
            p.tabs[p.active].scroll.put(y);
            self.m.clamp();
            if let Some(i) = self.m.panes[n].tab().index(&self.m.panes[n].tab().focus).filter(|_| n == self.m.active) {
                self.m.reveal(i);
            }
        }
        if !same && !self.m.dirs.contains_key(path) {
            self.waits[n] = Some(Instant::now());
            self.timer(LATE, Some(PATIENCE + 10));
        }
        self.tree_to = Some(path.into());
        self.tree_there();
        self.all();
        self.retitle();
    }
    /// Scroll the tree to where we are, once the branches on the way have been read.
    fn tree_there(&mut self) {
        let Some(path) = &self.tree_to else { return };
        if let Some(i) = self.m.tree.iter().position(|r| r.path.eq_ignore_ascii_case(path)) {
            self.tree_to = None;
            let h = view::part_rect(&self.m, Part::Tree).map_or(0.0, |r| r.h);
            let row = view::tree_row(&self.m);
            let y = i as f32 * row;
            let s = &mut self.m.tree_scroll;
            if y < s.to || y + row * 2.0 > s.to + h {
                s.to = y - h * 0.4;
            }
            self.m.clamp();
        }
    }
    fn retitle(&self) {
        let s = self.m.title(self.m.tab());
        unsafe {
            let _ = SetWindowTextW(hwnd(self.win), &HSTRING::from(s));
        }
        smooth_platform::wins::tell_folder(self.win, &self.m.tab().path);
    }
    fn new_tab(&mut self, n: usize, path: &str) {
        let old = self.m.panes[n].tab();
        let shape = if old.path == path { old.shape() } else { self.m.shape_of(path) };
        let mut tab = Tab::at(path);
        tab.wear(shape);
        let p = &mut self.m.panes[n];
        p.insert(p.active + 1, tab, !util::system_look().animations);
        p.active += 1;
        self.m.active = n;
        self.go(n, path, false);
    }
    /// A closed folder, in a tab again.
    fn bring_back(&mut self, i: usize, here: bool) {
        let Some(p) = self.m.shut().get(i).map(|p| p.to_string()) else { return };
        if here {
            self.go(self.m.active, &p, true);
        } else {
            self.new_tab(self.m.active, &p);
        }
        self.m.clamp();
        self.touch(Part::Shut);
    }
    fn show_tab(&mut self, n: usize, k: usize) {
        self.m.edit = None;
        self.m.active = n;
        self.m.panes[n].active = k;
        let p = self.m.tab().path.clone();
        self.list(&p);
        self.m.rebuild_all();
        self.all();
        self.retitle();
    }
    fn close_tab(&mut self, n: usize, k: usize) {
        if self.m.panes[n].tabs[k].locked {
            return self.say(t("This tab is locked", "Эта вкладка на замке"));
        }
        if self.m.panes[n].tabs.len() < 2 {
            // The last one of the window closes the window.
            if n == 0 && !self.m.saved.dual {
                self.later.push(Later::Close);
            }
            return;
        }
        let name = util::system_look().animations.then(|| self.m.title(&self.m.panes[n].tabs[k]));
        let tab = self.m.panes[n].remove(k, name);
        self.m.note_shut(&tab.path);
        self.touch(Part::Shut);
        self.closed.push((n, tab));
        if self.closed.len() > 20 {
            self.closed.remove(0);
        }
        let p = &mut self.m.panes[n];
        if p.active > k || p.active == p.tabs.len() {
            p.active -= 1;
        }
        let k = p.active;
        self.show_tab(n, k);
    }
    fn open(&mut self, i: usize) {
        let Some(e) = self.m.tab().rows.get(i).map(|r| r.e.clone()) else { return };
        if e.folder || is_zip(&e.path) && !packed(&e.path) {
            self.go(self.m.active, &e.path, true);
        } else if packed(&e.path) {
            self.works.take(vec![e.path.clone()], true);
        } else {
            self.later.push(Later::Open(e.path.clone()));
        }
    }
    fn expand(&mut self, n: usize, i: usize, on: Option<bool>) {
        let tab = self.m.panes[n].tab();
        let Some(r) = tab.rows.get(i).filter(|r| r.e.folder && tab.found.is_none()) else { return };
        let (path, on) = (r.e.path.clone(), on.unwrap_or(!r.open));
        self.fold(n, vec![path], on, true);
    }
    /// Open or close folders in a list or in the tree.
    fn fold(&mut self, place: usize, paths: Vec<String>, on: bool, turn: bool) {
        self.m.still = !util::system_look().animations;
        self.m.fold(place, &paths, on, turn);
        if on {
            paths.iter().for_each(|p| self.list(p));
        }
        self.all();
    }
    /// The button went down on an arrow, and may go over others from here.
    fn sweep(&mut self, pane: Option<usize>, i: usize) {
        let from = match pane {
            Some(n) => self.m.panes[n].tab().rows.get(i).map(|r| (r.e.path.clone(), !r.open)),
            None => self.m.tree.get(i).map(|r| (r.path.clone(), !r.open)),
        };
        let Some((from, open)) = from else { return };
        self.m.sweep = Some(Sweep { pane, from, open, paths: HashSet::new() });
        self.grab = Some(Grab::Arrows);
        self.swept(self.mouse.1);
    }
    fn swept(&mut self, y: f32) {
        let Some(mut s) = self.m.sweep.take() else { return };
        let body = match s.pane {
            Some(n) => self.m.body(n),
            None => view::part_rect(&self.m, Part::Tree).map(|r| rect(r.x, r.y + 4.0, r.w, r.h - 8.0)),
        };
        if let Some(r) = body {
            let past = if y < r.y { y - r.y } else { (y - r.bottom()).max(0.0) };
            let scroll = match s.pane {
                Some(n) => &mut self.m.tab_of(n).scroll,
                None => &mut self.m.tree_scroll,
            };
            scroll.put(scroll.at + past * 0.5);
            self.m.clamp();
            let at = s.pane.map_or(self.m.tree_scroll.at, |n| self.m.panes[n].tab().scroll.at);
            let y = y.clamp(r.y, r.bottom() - 1.0) - r.y + at;
            let to = match s.pane {
                Some(n) => view::row_at(&self.m, self.m.panes[n].tab(), r.w, y),
                None => (y / view::tree_row(&self.m)).max(0.0) as usize,
            };
            let rows: Vec<(&str, Option<bool>)> = match s.pane {
                Some(n) => self.m.panes[n].tab().rows.iter().map(|r| (r.e.path.as_str(), r.e.folder.then_some(r.open))).collect(),
                // Everything is in the first one; it only closes when it is meant.
                None => self.m.tree.iter().map(|r| (r.path.as_str(), (r.kids && (!r.path.is_empty() || s.from.is_empty())).then_some(r.open))).collect(),
            };
            let changed = s.reach(to, &rows);
            changed.iter().for_each(|p| self.m.folds[s.pane.unwrap_or(TREE)].turn(p));
        }
        self.touch(s.pane.map_or(Part::Tree, Part::Pane));
        self.m.sweep = Some(s);
    }

    // ---- Doing things ----

    fn paths(&self) -> Vec<String> {
        self.m.chosen().iter().map(|e| e.path.clone()).filter(|p| !is_root(p)).collect()
    }
    fn save(&mut self) {
        // The favourites may have been changed in another window.
        self.m.save();
        if let Some(s) = read() {
            for p in s.recent {
                if !self.m.saved.recent.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                    self.m.saved.recent.push(p);
                }
            }
            self.m.saved.recent.truncate(150);
            // What was added and taken out here since the last time, done to what all have.
            let (old, now) = (&self.known.shut, &mut self.m.saved.shut);
            let mut all: Vec<String> = now.iter().take_while(|p| old.first() != Some(p)).cloned().collect();
            let gone: Vec<&String> = old.iter().filter(|p| !now.contains(p)).collect();
            let more: Vec<String> = s.shut.into_iter().filter(|p| !all.contains(p) && !gone.contains(&p)).collect();
            all.extend(more);
            all.truncate(40);
            *now = all;
            let base = &self.known;
            let mine = &mut self.m.saved;
            macro_rules! theirs {
                ($($f:ident)*) => { $(if mine.$f == base.$f { mine.$f = s.$f; })* };
            }
            // Each folder on its own.
            let mut v = s.shapes;
            let of = |v: &[(String, Shape)], p: &str| v.iter().find(|x| x.0 == p).map(|x| x.1);
            for p in mine.shapes.iter().chain(&base.shapes).map(|x| &x.0) {
                let now = of(&mine.shapes, p);
                if now != of(&base.shapes, p) {
                    v.retain(|x| x.0 != *p);
                    v.extend(now.map(|x| (p.clone(), x)));
                }
            }
            mine.shapes = v;
            theirs!(favourites usual pairs searches rules pins homely templates shelf registry single shut_on shut_share);
            self.shelved();
        }
        self.known = self.m.saved.clone();
        write(&self.m.saved);
    }
    fn save_favs(&mut self, f: impl FnOnce(&mut Vec<Fav>)) {
        let mut v = self.m.saved.favourites.take().unwrap_or_default();
        f(&mut v);
        self.m.saved.favourites = Some(v);
        self.save();
        self.touch(Part::Top);
    }
    fn begin(&mut self, f: Field, text: &str) {
        let mut b = TextBox::new(text);
        b.select_all();
        if let Field::Name(p) = &f {
            // The extension stays unless it is meant.
            if self.m.tab().rows.iter().any(|r| &r.e.path == p && !r.e.folder) {
                b.place(files::split(text).0.chars().count(), true);
            }
        }
        self.m.edit = Some((f, b));
        self.m.blink = true;
        self.timer(BLINK, Some(unsafe { GetCaretBlinkTime() }.clamp(200, 2000)));
        self.all();
    }
    fn rename(&mut self, p: &str) {
        if let Some(i) = self.m.tab().rows.iter().position(|r| r.e.path == p) {
            if self.m.panes[self.m.active].tab().rows[i].e.path.len() > 3 {
                self.m.reveal(i);
                self.begin(Field::Name(p.into()), name_of(p));
            }
        }
    }
    /// The field is left: what was typed counts, or not.
    fn end(&mut self, good: bool) {
        let Some((f, b)) = self.m.edit.take() else { return };
        self.timer(BLINK, None);
        self.all();
        let s = b.text.trim().to_string();
        if !good {
            return;
        }
        match f {
            Field::Name(p) if s != name_of(&p) => {
                if good_name(&s) {
                    self.op(Op::Rename(vec![(p, s)]));
                } else {
                    self.say(t("Windows does not allow such a name", "Windows не разрешает такое имя"));
                }
            }
            Field::Path(n) if !s.is_empty() => self.works.resolve(n, tidy(&expand(&s))),
            Field::Fav(i) if !s.is_empty() => self.save_favs(|v| {
                if let Some(f) = v.get_mut(i) {
                    f.name = s;
                }
            }),
            _ => {}
        }
    }
    /// Something in the field has changed.
    fn edited(&mut self) {
        self.m.blink = true;
        let Some((f, b)) = &self.m.edit else { return };
        let s = b.text.clone();
        match f.clone() {
            Field::Filter(n) => {
                let p = &mut self.m.panes[n];
                let k = p.active;
                let tab = &mut p.tabs[k];
                // All files in one list are narrowed down where they are.
                if tab.found.as_ref().is_some_and(|f| f.kind != Kind::Flat) {
                    tab.found = None;
                    self.works.stop_search();
                }
                tab.filter = s;
                tab.scroll.put(0.0);
                self.m.rebuild(n, k);
            }
            Field::Words => {
                if let Some(Dialog::Search { q }) = &mut self.m.dialog {
                    q.words = s.trim().into();
                }
            }
            Field::Rule(i) => {
                if let Some(Dialog::Rename { rule, .. }) = &mut self.m.dialog {
                    *[&mut rule.find, &mut rule.with, &mut rule.pattern, &mut rule.first][i] = s;
                }
                self.m.renamed();
            }
            Field::Folder(i) => self.m.name_folder(i, &s),
            Field::Kit => return self.kit_typed(s),
            Field::Jump => {
                let v = files::places(&self.m.all_places(), &s);
                if let Some(Dialog::Jump { found, at }) = &mut self.m.dialog {
                    (*found, *at) = (v, 0);
                }
            }
            Field::Project => {
                if let Some(Dialog::Project { dir, name, bad, .. }) = &mut self.m.dialog {
                    *name = s.trim().into();
                    *bad = !good_name(name) || std::path::Path::new(&join(dir, name)).exists();
                }
            }
            _ => {}
        }
        self.all();
    }
    fn search(&mut self, n: usize) {
        let (path, what) = {
            let tab = self.m.panes[n].tab();
            (tab.path.clone(), tab.filter.trim().to_string())
        };
        if what.is_empty() || self.m.panes[n].tab().found.as_ref().is_some_and(|f| f.kind == Kind::Flat) {
            return;
        }
        if path.is_empty() {
            return self.say(t("Open a disk or a folder to search in it", "Открой диск или папку, чтобы искать внутри"));
        }
        let token = self.works.search(path, what, self.m.saved.hidden);
        let p = &mut self.m.panes[n];
        let k = p.active;
        p.tabs[k].found = Some(Found::new(token));
        p.tabs[k].scroll.put(0.0);
        self.m.rebuild(n, k);
        self.all();
    }
    /// What lies on the shelf, as it is now on the disk.
    fn shelved(&mut self) {
        self.m.shelf = self.m.saved.shelf.iter().filter_map(|p| smooth_platform::bulk::entry(p)).map(Rc::new).collect();
        self.touch(Part::Over);
    }
    fn put_by(&mut self, f: impl FnOnce(&mut Vec<String>)) {
        f(&mut self.m.saved.shelf);
        self.save();
    }
    fn shelve(&mut self, paths: Vec<String>) {
        self.put_by(|v| {
            for p in paths {
                if !packed(&p) && !v.contains(&p) {
                    v.push(p);
                }
            }
        });
    }
    /// What the pointer carries when it is more than one file: their pictures like cards in a hand.
    fn hand(&self, paths: &[String]) -> Option<Hand> {
        if paths.len() < 2 {
            return None;
        }
        let rows = self.m.panes.iter().flat_map(|p| &p.tab().rows).map(|r| &r.e).chain(&self.m.shelf);
        let known: Vec<Rc<Entry>> = rows.filter(|e| paths.contains(&e.path)).cloned().collect();
        let mut v: Vec<Rc<Entry>> = vec![];
        for p in paths {
            v.extend(known.iter().find(|e| &e.path == p).cloned());
            if v.len() == 3 {
                break;
            }
        }
        let (w, h) = (132.0, 118.0);
        let size = ((w * self.scale) as u32, (h * self.scale) as u32);
        let draw = |p: &mut smooth_compose::Painter| {
            let i = view::Ink { p, m: &self.m, spots: vec![], z: 1.0 };
            super::panels::fan(&i, &v, rect(0.0, 0.0, w, h));
            super::panels::count(&i, paths.len(), w - 26.0, h - 18.0);
        };
        let px = self.gfx.offscreen(size.0, size.1, self.scale, draw).ok()?;
        Some(((size.0 as i32, size.1 as i32), px, ((w * 0.5 * self.scale) as i32, (h * 0.62 * self.scale) as i32)))
    }
    fn dialog(&mut self, d: Option<Dialog>) {
        if !matches!(d, Some(Dialog::Map(_))) {
            self.works.stop_map();
        }
        self.works.stop_kit();
        self.m.edit = None;
        self.m.tip = None;
        self.m.dialog = d;
        let over = &self.layers[6].visual;
        let _ = fade(over, Some(0.0), 1.0, Duration::from_millis(140), Duration::ZERO);
        match &self.m.dialog {
            Some(Dialog::Rename { .. }) => {
                self.m.renamed();
                self.begin(Field::Rule(0), "");
            }
            Some(Dialog::Pattern) => self.begin(Field::Pattern, ""),
            Some(Dialog::Search { q }) => {
                let s = q.words.clone();
                self.begin(Field::Words, &s);
            }
            Some(Dialog::SetName) => {
                let s = self.m.title(self.m.tab());
                self.begin(Field::SetName, &s);
            }
            Some(Dialog::Note { paths }) => {
                let s = paths.iter().find_map(|p| self.m.notes.of(p)).unwrap_or_default().to_string();
                self.begin(Field::Note, &s);
            }
            Some(Dialog::Jump { .. }) => {
                self.begin(Field::Jump, "");
                self.edited();
            }
            Some(Dialog::Project { name, .. }) => {
                let s = name.clone();
                self.begin(Field::Project, &s);
                // After a number the rest is typed, instead of everything.
                if let Some((_, b)) = self.m.edit.as_mut().filter(|_| !s.starts_with(t("New project", "Новый проект"))) {
                    b.place(s.chars().count(), false);
                }
                self.edited();
            }
            Some(Dialog::Folders { dir, .. }) => {
                let s = disk::free_name(dir, t("New folder", "Новая папка"), "");
                self.m.name_folder(0, &s);
                self.folder_line(0);
            }
            _ => {}
        }
        self.all();
    }
    /// The caret goes to this line of the new folders.
    fn folder_line(&mut self, i: usize) {
        let Some(Dialog::Folders { names, .. }) = &self.m.dialog else { return };
        let Some(s) = names.get(i).cloned() else { return };
        self.begin(Field::Folder(i), &s);
        if let Some((_, b)) = &mut self.m.edit {
            b.select_all();
        }
        self.all();
    }
    /// A page of the guide. What is not in this window is passed over, in the direction one is going.
    fn guide(&mut self, n: u8, back: bool) {
        let n = tour::next(&self.m, n, back);
        if matches!(self.m.dialog, Some(Dialog::Tour(_))) {
            // The window stays dark in between.
            self.m.dialog = Some(Dialog::Tour(n));
            self.all();
        } else {
            self.dialog(Some(Dialog::Tour(n)));
        }
        if !self.m.saved.guided {
            self.m.saved.guided = true;
            self.save();
        }
    }
    fn accept(&mut self) {
        match &self.m.dialog {
            Some(Dialog::Tour(n)) => match *n {
                tour::LAST => self.dialog(None),
                n => self.guide(n + 1, false),
            },
            Some(Dialog::Folders { .. }) => {
                if let Some((dir, v)) = self.m.new_folders() {
                    self.dialog(None);
                    self.op(Op::NewFolder(dir, v));
                }
            }
            Some(Dialog::Rename { items, new, bad, .. }) => {
                let v: Vec<_> = items.iter().zip(new).filter(|(e, n)| e.name != **n).map(|(e, n)| (e.path.clone(), n.clone())).collect();
                if bad.contains(&true) || v.is_empty() {
                    return;
                }
                self.dialog(None);
                self.op(Op::Rename(v));
            }
            Some(Dialog::Pattern) => {
                let s = self.m.edit.as_ref().map(|e| e.1.text.clone()).unwrap_or_default();
                self.dialog(None);
                let tab = self.m.tab_mut();
                tab.sel = tab.rows.iter().filter(|r| !s.trim().is_empty() && matches(&r.e.name, &s)).map(|r| r.e.path.clone()).collect();
                tab.focus = tab.rows.iter().find(|r| tab.sel.contains(&r.e.path)).map(|r| r.e.path.clone());
            }
            Some(Dialog::Sync { way, exact }) => {
                let Some(s) = self.m.diff.as_ref().map(|d| d.sync(*way, *exact)) else { return self.dialog(None) };
                if s.items.is_empty() && s.gone.is_empty() {
                    return;
                }
                self.dialog(None);
                if !s.gone.is_empty() {
                    self.op(Op::Delete(s.gone, false));
                }
                if !s.items.is_empty() {
                    self.op(Op::Put { cut: false, items: s.items, over: true, swept: vec![] });
                }
            }
            Some(Dialog::Search { q }) => {
                // A name typed as a condition counts as one.
                let s = Query::parse(&q.text(self.m.ru)).text(self.m.ru);
                if s.is_empty() {
                    return;
                }
                let n = self.m.active;
                self.dialog(None);
                self.m.tab_mut().found = None;
                self.m.tab_mut().filter = s;
                self.search(n);
            }
            Some(Dialog::Convert { items, make }) => {
                let op = Op::Images(items.clone(), *make);
                self.dialog(None);
                self.op(op);
            }
            Some(Dialog::Clash { plan, answers, .. }) => {
                let op = plan.clone().settle(answers);
                self.dialog(None);
                self.op(op);
            }
            Some(Dialog::Map(c)) => {
                let p = c.path_of(&c.way);
                self.dialog(None);
                self.go(self.m.active, &p, true);
            }
            Some(Dialog::Kit(_)) => self.kit_enter(),
            Some(Dialog::Jump { at, .. }) => self.jump_to(*at),
            Some(Dialog::Project { dir, name, pick, bad }) => {
                let folders = self.m.saved.templates.get(*pick).map(|x| x.folders.clone()).unwrap_or_default();
                let op = Op::Tree(dir.clone(), name.clone(), folders);
                if !bad {
                    self.dialog(None);
                    self.op(op);
                }
            }
            Some(Dialog::Note { paths }) => {
                let v = paths.clone();
                let s = self.m.edit.as_ref().map(|e| e.1.text.clone()).unwrap_or_default();
                self.dialog(None);
                self.note(&v, &s);
            }
            Some(Dialog::SetName) => {
                let name = self.m.edit.as_ref().map(|e| e.1.text.trim().to_string()).unwrap_or_default();
                if !name.is_empty() {
                    self.dialog(None);
                    let set = Some(Box::new(self.tab_set()));
                    self.save_favs(|v| v.push(Fav { name, path: String::new(), set }));
                }
            }
            _ => self.dialog(None),
        }
    }
    fn act(&mut self, a: Act) {
        match a {
            Act::None => {}
            Act::Do(c) => self.run(c),
            Act::Go(p) => self.go(self.m.active, &p, true),
            Act::Tab(p) => self.new_tab(self.m.active, &p),
            Act::FavName(i) => {
                let s = self.m.favs()[i].name.clone();
                self.begin(Field::Fav(i), &s);
            }
            Act::FavMove(i, by) => self.save_favs(|v| {
                let to = i as isize + by;
                if to >= 0 && (to as usize) < v.len() {
                    v.swap(i, to as usize);
                }
            }),
            Act::FavRemove(i) => self.save_favs(|v| {
                v.remove(i);
            }),
            Act::Forget(p) => {
                self.m.saved.shut.retain(|x| p.as_ref().is_some_and(|p| p != x));
                self.m.clamp();
                self.save();
                self.touch(Part::Shut);
            }
            Act::CloseOthers(n, k) => {
                let moves = util::system_look().animations;
                let stays = self.m.panes[n].tabs[k].path.clone();
                for j in (0..self.m.panes[n].tabs.len()).rev().filter(|j| *j != k && !self.m.panes[n].tabs[*j].locked).collect::<Vec<_>>() {
                    let name = moves.then(|| self.m.title(&self.m.panes[n].tabs[j]));
                    let p = self.m.panes[n].remove(j, name).path;
                    self.m.note_shut(&p);
                }
                let left = self.m.panes[n].tabs.iter().position(|t| t.path == stays).unwrap_or(0);
                self.show_tab(n, left);
            }
            Act::FavTabs(i) => {
                let set = Some(Box::new(self.tab_set()));
                self.save_favs(|v| v[i].set = set);
            }
            Act::OpenFav(i) => self.open_fav(i, false),
            Act::Paint(c, s) => self.give_face(c, s),
            Act::Labelled(id) => {
                let tab = self.m.tab_mut();
                tab.label = id;
                tab.scroll.put(0.0);
                self.m.rebuild_all();
                self.lists();
            }
            Act::Template(p) => self.works.template(p),
            Act::Steps(c, n) => (0..n).for_each(|_| self.run(c)),
            Act::Unshelve(cut) => {
                let (v, dir) = (self.m.shelf.iter().map(|e| e.path.clone()).collect(), self.m.tab().path.clone());
                self.put(v, &dir, cut);
                self.put_by(|v| v.clear());
            }
            Act::PutBack(p) => self.put_by(|v| v.retain(|x| *x != p)),
            Act::CopyPath(p) => {
                if smooth_platform::clipboard::write(self.win, &smooth_platform::clipboard::Clip::Text(p)) {
                    self.say(t("The path is copied", "Путь скопирован"));
                }
            }
            Act::Favour(p) => self.favour(vec![p]),
            Act::Pin(p) => {
                let v = &mut self.m.saved.pins;
                let n = v.len();
                v.retain(|x| !x.eq_ignore_ascii_case(&p));
                if v.len() == n {
                    v.push(p);
                }
                self.save();
                self.m.rebuild_all();
                self.all();
            }
            Act::Properties(p) => self.later.push(Later::Properties(vec![p])),
            Act::Send(to, cut) => {
                let from = self.paths();
                match to {
                    _ if from.is_empty() => {}
                    Some(to) => self.put(from, &to, cut),
                    None => {
                        let near = parent(&from[0]);
                        self.later.push(Later::Send { from, cut, near });
                    }
                }
            }
            Act::PasteTo(p) => self.paste(&p),
            Act::Sort(c) => {
                if self.m.tab().sort.col != c {
                    self.sort_by(c);
                }
            }
            Act::Turn => self.sort_by(self.m.tab().sort.col),
            Act::Alike(a) => self.alike(a),
            Act::Words(w) => self.write_down(w),
            Act::Terminal(p) => self.terminal(&p),
            Act::Beside(p) => {
                self.m.saved.dual = true;
                self.go(1 - self.m.active, &p, true);
                self.m.clamp();
                self.all();
            }
            Act::Window(p) => self.apart(&p),
            Act::Enter(w) => self.map_enter(w),
            Act::Reveal(p) => self.reveal(p),
            Act::Run(p) => self.later.push(Later::Open(p)),
            Act::Bin(p, all) => self.op(Op::Delete(vec![p], all)),
            Act::Expand(p) => {
                if let Some(i) = self.m.tree.iter().position(|r| r.path == p) {
                    {
                        let r = &self.m.tree[i];
                        let (p, on) = (r.path.clone(), !r.open);
                        self.fold(TREE, vec![p], on, true);
                    }
                }
            }
        }
    }
    fn run(&mut self, c: Cmd) {
        let n = self.m.active;
        // What was typed may be what is meant.
        let fits: Vec<String> = if c == Cmd::Pattern { self.m.fitting().into_iter().map(|i| self.m.tab().rows[i].e.path.clone()).collect() } else { vec![] };
        self.m.find.clear();
        self.m.note = None;
        self.all();
        let dir = self.m.tab().path.clone();
        let here = !dir.is_empty() && self.m.tab().found.is_none();
        match c {
            Cmd::Open => {
                let v = self.m.chosen();
                match v.as_slice() {
                    [one] if one.folder || is_zip(&one.path) && !packed(&one.path) => self.go(n, &one.path.clone(), true),
                    v if v.len() <= 20 && v.iter().any(|e| packed(&e.path)) => self.works.take(v.iter().filter(|e| !e.folder).map(|e| e.path.clone()).collect(), true),
                    // Opening a hundred files at once is surely a slip.
                    v if v.len() <= 20 => {
                        let v: Vec<_> = v.iter().filter(|e| !e.folder).map(|e| Later::Open(e.path.clone())).collect();
                        self.later.extend(v);
                    }
                    _ => self.say(t("Too many files to open at once", "Слишком много файлов, чтобы открыть сразу")),
                }
            }
            Cmd::OpenTab => {
                for e in self.m.chosen().iter().filter(|e| e.folder).take(12) {
                    self.new_tab(n, &e.path);
                }
            }
            Cmd::OpenOther => {
                if let Some(e) = self.m.chosen().iter().find(|e| e.folder) {
                    self.m.saved.dual = true;
                    self.go(1 - n, &e.path, true);
                }
            }
            Cmd::NewWindow => self.apart(&dir),
            Cmd::NewTab => self.new_tab(n, &dir),
            Cmd::CloseTab => self.close_tab(n, self.m.panes[n].active),
            Cmd::Reopen => {
                if let Some((k, mut tab)) = self.closed.pop() {
                    let k = if self.m.saved.dual { k } else { 0 };
                    tab.found = None;
                    let p = &mut self.m.panes[k];
                    p.insert(p.active + 1, tab, !util::system_look().animations);
                    let at = p.active + 1;
                    self.show_tab(k, at);
                }
            }
            Cmd::NextTab | Cmd::PrevTab => {
                let p = &self.m.panes[n];
                let len = p.tabs.len();
                let k = (p.active + if c == Cmd::NextTab { 1 } else { len - 1 }) % len;
                self.show_tab(n, k);
            }
            Cmd::Swap => {
                if self.m.saved.dual {
                    self.m.active = 1 - n;
                    let tab = self.m.tab_mut();
                    if tab.focus.is_none() {
                        tab.focus = tab.rows.first().map(|r| r.e.path.clone());
                    }
                    self.retitle();
                }
            }
            Cmd::Back | Cmd::Forward => {
                if self.m.tab().found.is_some() {
                    return self.go(n, &dir, false);
                }
                let tab = self.m.tab_mut();
                let (from, to) = if c == Cmd::Back { (&mut tab.back, &mut tab.fwd) } else { (&mut tab.fwd, &mut tab.back) };
                if let Some(p) = from.pop() {
                    to.push(dir);
                    self.go(n, &p, false);
                }
            }
            Cmd::Up => {
                if self.m.tab().found.is_some() {
                    self.go(n, &dir, false);
                } else if !dir.is_empty() {
                    self.go(n, &parent(&dir), true);
                }
            }
            Cmd::Root => {
                let mut p = dir;
                while !p.is_empty() && !is_root(&p) {
                    p = parent(&p);
                }
                self.go(n, &p, true);
            }
            Cmd::Computer => self.go(n, "", true),
            Cmd::Refresh if self.m.tab().found.as_ref().is_some_and(|f| f.kind == Kind::Recent) => self.recent(),
            Cmd::Refresh => {
                self.works.drives();
                for d in self.m.used() {
                    self.list(&d);
                }
                self.m.pics.borrow_mut().retain(|k, v| v.is_some() && !k.starts_with("i:"));
            }
            Cmd::Expand | Cmd::Collapse => {
                let tab = self.m.tab();
                let Some(i) = tab.index(&tab.focus) else { return };
                if tab.grid {
                    return self.step(if c == Cmd::Expand { 1 } else { -1 }, false, false);
                }
                let r = &tab.rows[i];
                if c == Cmd::Expand {
                    if r.e.folder && !r.open {
                        self.expand(n, i, Some(true));
                    }
                } else if r.open {
                    self.expand(n, i, Some(false));
                } else if r.depth > 0 {
                    // To the folder it is in.
                    let d = r.depth;
                    if let Some(j) = (0..i).rev().find(|j| tab.rows[*j].depth < d) {
                        self.m.select(j, false, false);
                        self.m.reveal(j);
                    }
                }
            }
            Cmd::Rename => {
                if let [one] = self.paths().as_slice() {
                    self.rename(&one.clone());
                } else {
                    self.run(Cmd::RenameMany);
                }
            }
            Cmd::RenameMany => {
                let items: Vec<_> = self.m.chosen().into_iter().filter(|e| !is_root(&e.path)).collect();
                if !items.is_empty() {
                    self.dialog(Some(Dialog::Rename { items, rule: Rule::default(), new: vec![], bad: vec![] }));
                }
            }
            Cmd::Copy | Cmd::Cut => {
                let v = self.paths();
                if v.is_empty() {
                    return;
                }
                if v.iter().any(|p| packed(p)) {
                    if c == Cmd::Cut {
                        return self.only_reading();
                    }
                    return self.works.take(v, false);
                }
                match disk::copy(&v, c == Cmd::Cut) {
                    Ok(()) => {
                        let s = if c == Cmd::Cut { t("Cut", "Вырезано") } else { t("Copied", "Скопировано") };
                        self.m.cut = if c == Cmd::Cut { v.iter().cloned().collect() } else { HashSet::new() };
                        self.say(format!("{s}: {}", v.len()));
                    }
                    Err(e) => self.say(e.message()),
                }
            }
            Cmd::Paste if here => self.paste(&dir),
            Cmd::Locate | Cmd::LocateTab => self.locate(c == Cmd::LocateTab),
            Cmd::Duplicate => {
                let v = self.paths();
                let Some(d) = v.first().map(|p| parent(p)) else { return };
                self.put(v.into_iter().filter(|p| parent(p) == d).collect(), &d, false);
            }
            Cmd::Wrap => self.wrap(),
            Cmd::Play => {
                self.m.saved.view = true;
                self.film();
            }
            Cmd::CopyTo | Cmd::MoveTo => {
                let other = self.m.panes[1 - n].tab();
                let (v, to) = (self.paths(), other.path.clone());
                if !self.m.saved.dual || other.found.is_some() || to.is_empty() {
                    return self.say(t("Open a folder in the second list first (F6)", "Сначала открой папку во втором списке (F6)"));
                }
                if !v.is_empty() {
                    self.put(v, &to, c == Cmd::MoveTo);
                }
            }
            Cmd::NewFolder if here => self.dialog(Some(Dialog::Folders { dir, names: vec![], bad: vec![] })),
            Cmd::NewFile if here => {
                self.name_next = true;
                self.op(Op::NewFile(dir, format!("{}.txt", t("New text", "Новый текст"))));
            }
            Cmd::Delete | Cmd::Erase => {
                let v = self.paths();
                if !v.is_empty() {
                    self.op(Op::Delete(v, c == Cmd::Erase));
                }
            }
            Cmd::Undo => {
                self.undo();
            }
            Cmd::Redo => self.redo(),
            Cmd::Compare => self.compare(),
            Cmd::Sync => self.sync(),
            Cmd::Flat => self.flat(),
            Cmd::Pair => self.pair(),
            Cmd::Search => {
                let q = Query::parse(&self.m.tab().filter);
                self.dialog(Some(Dialog::Search { q }));
            }
            Cmd::Convert => {
                let items: Vec<String> = self.m.chosen().iter().filter(|e| !e.folder && is_picture(&e.name) && !packed(&e.path)).map(|e| e.path.clone()).collect();
                if items.is_empty() {
                    return self.say(t("Choose some pictures first", "Сначала выбери картинки"));
                }
                self.dialog(Some(Dialog::Convert { items, make: image::Make { quality: 90, ..Default::default() } }));
            }
            Cmd::Unpack => {
                for p in self.paths().into_iter().filter(|p| is_zip(p) && !packed(p)) {
                    let d = parent(&p);
                    let to = join(&d, &disk::free_name(&d, files::split(name_of(&p)).0, ""));
                    self.op(Op::Unpack(p, to));
                }
            }
            Cmd::Twins => self.gather(Kind::Twins),
            Cmd::Everywhere => self.open_kit(super::kit::Page::Find, vec![]),
            Cmd::Kit => self.open_kit(super::kit::Page::Sweep, vec![]),
            Cmd::Held => {
                let v = self.paths();
                if !v.is_empty() {
                    self.open_kit(super::kit::Page::Held, v);
                }
            }
            Cmd::Biggest => self.gather(Kind::Biggest),
            Cmd::Map => {
                // Among the disks it is the chosen one.
                let Some(dir) = Some(dir).filter(|d| !d.is_empty()).or_else(|| self.m.disk()) else {
                    return self.say(t("Choose a disk or open a folder first", "Сначала выбери диск или открой папку"));
                };
                self.chart(dir);
            }
            Cmd::Shelve => {
                let v = self.paths();
                self.shelve(v);
            }
            Cmd::Verify => self.verify(),
            Cmd::Single => self.single(),
            Cmd::Label(id) => self.label(id),
            Cmd::Mark => self.mark_menu(),
            Cmd::Paint => self.paint_menu(),
            Cmd::Labelled => self.label_menu(),
            Cmd::Jump => self.dialog(Some(Dialog::Jump { found: vec![], at: 0 })),
            Cmd::Recent => self.recent(),
            Cmd::Note => {
                let paths = self.paths();
                if paths.is_empty() {
                    return self.say(t("Choose a file first", "Сначала выбери файл"));
                }
                self.dialog(Some(Dialog::Note { paths }));
            }
            Cmd::SaveSet => self.dialog(Some(Dialog::SetName)),
            Cmd::Project if here => {
                let next = self.m.dirs.get(&dir).and_then(|d| files::next_number(d.items.iter().filter(|e| e.folder).map(|e| e.name.as_str())));
                let name = next.unwrap_or_else(|| disk::free_name(&dir, t("New project", "Новый проект"), ""));
                self.dialog(Some(Dialog::Project { dir, name, pick: 0, bad: false }));
            }
            Cmd::Project => self.say(t("Open the folder where the project should be", "Открой папку, в которой создать проект")),
            Cmd::Versions => {
                self.m.saved.versions ^= true;
                self.m.rebuild_all();
                self.save();
            }
            Cmd::Films => {
                self.m.saved.films ^= true;
                self.save();
            }
            Cmd::Tools => {
                let line = |c: Cmd| (Line::new(c.line()), Act::Do(c));
                let tick = |c: Cmd, on: bool| (Line { on, ..Line::new(c.line()) }, Act::Do(c));
                let gap = || (Line::new(""), Act::None);
                let flat = self.m.tab().found.as_ref().is_some_and(|f| f.kind == Kind::Flat);
                let mut v = vec![
                    line(Cmd::Project),
                    line(Cmd::Recent),
                    line(Cmd::Jump),
                    line(Cmd::SaveSet),
                    gap(),
                    line(Cmd::Search),
                    line(Cmd::Everywhere),
                    tick(Cmd::Flat, flat),
                    gap(),
                    tick(Cmd::Compare, self.m.diff.is_some()),
                    line(Cmd::Sync),
                    tick(Cmd::Pair, self.paired().is_some()),
                    gap(),
                    line(Cmd::Twins),
                    line(Cmd::Biggest),
                    line(Cmd::Map),
                    line(Cmd::Sizes),
                    line(Cmd::Kit),
                    gap(),
                    tick(Cmd::Versions, self.m.saved.versions),
                    tick(Cmd::Films, self.m.saved.films),
                    tick(Cmd::Verify, self.m.saved.verify),
                    gap(),
                    tick(Cmd::Single, self.m.saved.single),
                    tick(Cmd::Closed, self.m.saved.shut_on && self.m.saved.tree),
                    tick(Cmd::Second, self.second.is_some()),
                    line(Cmd::Redo),
                    line(Cmd::Guide),
                ];
                v[0].0.grey = !here;
                for (l, a) in &mut v {
                    let Act::Do(c) = a else { continue };
                    l.grey |= match c {
                        Cmd::Compare | Cmd::Sync | Cmd::Pair => !self.m.saved.dual,
                        Cmd::Map => dir.is_empty() && self.m.disk().is_none(),
                        Cmd::Twins | Cmd::Biggest | Cmd::Search | Cmd::Flat => dir.is_empty(),
                        Cmd::Redo => self.m.redo.is_empty(),
                        _ => false,
                    };
                }
                self.menu(v, About::Nothing);
            }
            Cmd::All => {
                let tab = self.m.tab_mut();
                tab.sel = tab.rows.iter().map(|r| r.e.path.clone()).collect();
            }
            Cmd::Invert => {
                let tab = self.m.tab_mut();
                tab.sel = tab.rows.iter().map(|r| r.e.path.clone()).filter(|p| !tab.sel.contains(p)).collect();
            }
            Cmd::Pattern if !fits.is_empty() => {
                self.say(format!("{}: {}", t("Selected", "Выделено"), fits.len()));
                self.choose(fits, false);
            }
            Cmd::Pattern => self.dialog(Some(Dialog::Pattern)),
            Cmd::Names | Cmd::Paths => {
                let v: Vec<String> = self.m.chosen().iter().map(|e| if c == Cmd::Names { e.name.clone() } else { e.path.clone() }).collect();
                if !v.is_empty() && smooth_platform::clipboard::write(self.win, &smooth_platform::clipboard::Clip::Text(v.join("\r\n"))) {
                    self.say(format!("{}: {}", t("Copied as text", "Скопировано текстом"), v.len()));
                }
            }
            Cmd::Sizes => {
                if !self.m.weighing.is_empty() {
                    self.works.stop_weighing();
                    self.m.weighing.clear();
                    return;
                }
                let mut v: Vec<String> = self.m.chosen().iter().filter(|e| e.folder).map(|e| e.path.clone()).collect();
                if v.is_empty() && here {
                    v = self.m.tab().rows.iter().filter(|r| r.e.folder && r.depth == 0).map(|r| r.e.path.clone()).collect();
                }
                self.m.weighing.extend(v.iter().cloned());
                self.works.weigh(v);
            }
            Cmd::Zip => {
                let v = self.paths();
                let Some(first) = v.first() else { return };
                let d = parent(first);
                if v.iter().any(|p| parent(p) != d) {
                    return self.say(t("Choose files from one folder", "Выбери файлы из одной папки"));
                }
                let stem = if v.len() == 1 { files::split(name_of(first)).0.to_string() } else { name_of(&d).trim_end_matches(':').to_string() };
                let to = join(&d, &disk::free_name(&d, &stem, ".zip"));
                self.op(Op::Zip(v, to));
            }
            Cmd::Properties => {
                let mut v: Vec<String> = self.m.chosen().iter().map(|e| e.path.clone()).collect();
                if v.is_empty() && !dir.is_empty() {
                    v.push(dir);
                }
                if !v.is_empty() {
                    self.later.push(Later::Properties(v));
                }
            }
            Cmd::Favourite => {
                let mut v: Vec<String> = self.m.chosen().iter().filter(|e| e.folder).map(|e| e.path.clone()).collect();
                if v.is_empty() {
                    v.push(dir);
                }
                self.favour(v);
            }
            Cmd::Details | Cmd::Grid => {
                self.m.tab_mut().grid = c == Cmd::Grid;
                self.reshaped();
            }
            Cmd::Grouping => self.group_menu(),
            Cmd::Group(g) => {
                self.m.tab_mut().group = g;
                self.reshaped();
            }
            Cmd::Usual => {
                self.m.saved.usual = self.m.tab().shape();
                self.m.saved.shapes.clear();
                self.save();
                self.say(t("All folders look like this now", "Теперь все папки показываются так"));
            }
            Cmd::Lock => {
                self.m.tab_mut().locked ^= true;
                self.save();
            }
            Cmd::Shut => {
                self.tree_to = None;
                self.m.still = !util::system_look().animations;
                self.m.shut_tree();
            }
            Cmd::Tree => self.m.saved.tree ^= true,
            Cmd::Closed => {
                let s = &mut self.m.saved;
                // It is below the tree, so that has to be there.
                s.shut_on = !(s.shut_on && s.tree);
                s.tree |= s.shut_on;
                self.save();
            }
            Cmd::View => {
                self.m.saved.view ^= true;
                self.stop_film();
            }
            Cmd::Dual => {
                self.m.saved.dual ^= true;
                self.m.active = 0;
                let p = self.m.panes[1].tab().path.clone();
                if self.m.saved.dual {
                    // The second list begins where the first one is.
                    if p.is_empty() && self.m.panes[1].tabs.len() == 1 {
                        self.go(1, &dir, false);
                    } else {
                        self.list(&p);
                    }
                }
                self.m.clamp();
            }
            Cmd::EditPath => self.begin(Field::Path(n), &dir),
            Cmd::Filter => {
                let s = self.m.tab().filter.clone();
                self.begin(Field::Filter(n), &s);
            }
            Cmd::Hidden => {
                self.m.saved.hidden ^= true;
                self.m.rebuild_all();
            }
            Cmd::Bigger | Cmd::Smaller => self.larger(Part::Pane(self.m.active), c == Cmd::Bigger),
            Cmd::Look => self.look_at(true),
            Cmd::Second => self.show_far(self.second.is_none()),
            Cmd::Help => self.dialog(Some(Dialog::Help)),
            Cmd::Guide => self.guide(0, false),
            Cmd::Looks => {
                let saved = &self.m.saved;
                let kinds = [Folders::Usual, Folders::Accent, Folders::Grey].map(|f| (Cmd::Folders(f), saved.folders == f));
                let line = |(c, on): (Cmd, bool)| (Line { on, ..Line::new(c.name()) }, Act::Do(c));
                let mut v: Vec<_> = kinds.into_iter().map(line).collect();
                v.push((Line::new(""), Act::None));
                v.push(line((Cmd::Contrast, saved.contrast)));
                self.menu(v, About::Nothing);
            }
            Cmd::Folders(f) => {
                self.m.saved.folders = f;
                self.save();
            }
            Cmd::Contrast => {
                self.m.saved.contrast ^= true;
                self.save();
            }
            Cmd::Terminal => self.terminal(&dir),
            _ => {}
        }
    }
    fn favour(&mut self, v: Vec<String>) {
        self.save_favs(|f| {
            for p in v {
                if !f.iter().any(|x| x.set.is_none() && x.path.eq_ignore_ascii_case(&p)) {
                    f.push(Fav { name: name_of(&p).into(), path: p, set: None });
                }
            }
        });
    }
    fn sort_by(&mut self, c: Col) {
        let tab = self.m.tab_mut();
        // Size and date are asked for the biggest and the newest.
        tab.sort = if tab.sort.col == c { Sort { col: c, down: !tab.sort.down } } else { Sort { col: c, down: !matches!(c, Col::Name | Col::Kind) } };
        if let Some(f) = &mut tab.found {
            f.sorted = true;
        }
        if matches!(c, Col::Length | Col::Frame | Col::Fps) {
            // All of them have to be known, not only those in sight.
            self.m.tab().rows.iter().filter(|r| is_media(&r.e.name)).for_each(|r| {
                self.m.film(&r.e);
            });
        }
        self.reshaped();
    }
    fn paste(&mut self, dir: &str) {
        let (v, cut) = disk::pasted();
        if v.is_empty() {
            return self.paste_picture(dir);
        }
        if cut {
            disk::forget();
            self.m.cut.clear();
        }
        self.put(v, dir, cut);
    }
    /// A picture out of the clipboard becomes a file.
    fn paste_picture(&mut self, dir: &str) {
        use smooth_platform::clipboard::{read, Clip};
        let clip = read(self.win);
        let to = join(dir, &disk::free_name(dir, t("Picture", "Картинка"), ".png"));
        let done = match &clip {
            Some(Clip::Png(b)) => std::fs::write(&to, b).map_err(|e| e.to_string()),
            Some(Clip::Image(p)) => smooth_platform::image::save_png(std::path::Path::new(&to), p).map_err(|e| e.message()),
            _ => return self.say(t("There are no files in the clipboard", "В буфере нет файлов")),
        };
        if let Err(e) = done {
            return self.say(e);
        }
        self.m.undo.push((vec![Back::Remove(to.clone())], None));
        self.m.redo.clear();
        self.m.tab_mut().want = vec![to];
        self.name_next = true;
        self.list(dir);
    }
    /// The next folder that begins as the path that is being typed.
    fn complete(&mut self, back: bool) {
        let Some((_, b)) = &self.m.edit else { return };
        let now = b.text.clone();
        let (typed, step) = match self.tabbed.take() {
            Some((s, k, given)) if given == now => (s, Some(k)),
            _ => (now, None),
        };
        let s = expand(&typed).replace('/', "\\");
        let Some(cut) = s.rfind('\\') else { return };
        let (dir, name) = (&s[..=cut], s[cut + 1..].to_lowercase());
        let Ok(all) = disk::list(&tidy(dir)) else { return };
        let mut v: Vec<Rc<Entry>> = all.into_iter().filter(|e| e.folder && (self.m.saved.hidden || !e.hidden) && e.name.to_lowercase().starts_with(&name)).map(Rc::new).collect();
        if v.is_empty() {
            return;
        }
        files::order(&mut v, Sort::default(), &self.m.facts);
        let k = match step {
            Some(k) if back => (k + v.len() - 1) % v.len(),
            Some(k) => (k + 1) % v.len(),
            None => 0,
        };
        let given = format!("{dir}{}", v[k.min(v.len() - 1)].name);
        if let Some((_, b)) = &mut self.m.edit {
            b.set(&given);
        }
        self.tabbed = Some((typed, k, given));
        self.edited();
    }
    /// Copy or move files into a folder.
    fn put(&mut self, v: Vec<String>, to: &str, cut: bool) {
        if let Some(p) = v.iter().find(|p| within(to, p)) {
            if std::path::Path::new(p).is_dir() {
                return self.say(t("A folder cannot go into itself", "Папку нельзя положить в саму себя"));
            }
        }
        if cut && v.iter().all(|p| parent(p).eq_ignore_ascii_case(to)) {
            return;
        }
        let out = v.iter().any(|p| packed(p));
        if smooth_platform::zip::inside(to).is_some() || out && cut {
            return self.only_reading();
        }
        if out {
            return self.op(Op::Copy(v, to.into()));
        }
        self.m.busy += 1;
        self.works.plan(v, to.into(), cut);
        self.lists();
    }
    /// Move the focus by so many rows.
    fn step(&mut self, by: isize, add: bool, only: bool) {
        let tab = self.m.tab();
        let len = tab.rows.len();
        if len == 0 {
            return;
        }
        let i = match tab.index(&tab.focus) {
            Some(i) => (i as isize).saturating_add(by).clamp(0, len as isize - 1) as usize,
            None if by == isize::MAX => len - 1,
            None => 0,
        };
        if only {
            // The focus walks alone, to be selected with the space bar.
            self.m.tab_mut().focus = Some(self.m.tab().rows[i].e.path.clone());
        } else {
            self.m.select(i, false, add);
            if !add {
                self.m.tab_mut().anchor = self.m.tab().focus.clone();
            }
        }
        self.m.reveal(i);
        self.lists();
    }

    // ---- The film in the preview ----

    fn stop_film(&mut self) {
        if let Some(p) = self.player.take() {
            let _ = p.visual.Parent().and_then(|v| v.Children()).and_then(|c| c.Remove(&p.visual));
            self.timer(FILM, None);
        }
        self.film = None;
        self.m.play = None;
        self.touch(Part::View);
    }
    /// What is chosen on another screen, or no longer.
    fn show_far(&mut self, on: bool) {
        self.second = None;
        if on {
            match super::second::Second::open(&self.gfx, hwnd(self.win)) {
                Ok(Some(s)) => self.second = Some(s),
                Ok(None) => self.say(t("There is only one screen", "Второго монитора нет")),
                Err(e) => self.say(e.message()),
            }
            self.timer(LOOK, Some(90));
        } else if !self.m.big {
            self.stop_film();
        }
        self.touch(Part::View);
        self.touch(Part::Over);
    }
    /// The screens changed, or the window went to another one.
    fn far_again(&mut self) {
        if self.second.as_ref().is_some_and(|s| !s.fits(hwnd(self.win))) {
            self.show_far(true);
        }
    }
    fn film(&mut self) {
        let Some(e) = self.m.shown() else { return };
        match &self.player {
            Some(p) if p.path == e.path => {
                let (at, len) = p.time();
                if len > 0.0 && at >= len - 0.1 {
                    p.seek(0.0);
                }
                p.toggle();
            }
            _ if self.film.as_ref() == Some(&e.path) => {}
            _ => {
                self.film = Some(e.path.clone());
                self.works.media(e.path.clone());
            }
        }
        self.touch(Part::View);
    }

    // ---- Answers from the workers ----

    fn hear(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Listed(p, r) => {
                    self.listing.remove(&p);
                    if self.again.remove(&p) {
                        self.list(&p);
                    }
                    let d = match r {
                        Ok(v) => Dir { items: v.into_iter().map(Rc::new).collect(), error: None },
                        Err(e) => Dir { items: vec![], error: Some(e) },
                    };
                    let plain = self.m.nothing_new(&p, &d);
                    self.m.dirs.insert(p, d);
                    if plain && !self.name_next && self.tree_to.is_none() {
                        continue;
                    }
                    self.m.rebuild_all();
                    self.tree_there();
                    self.all();
                    self.name_new();
                }
                Msg::Letters(v) => {
                    self.m.drives = v.into_iter().map(|p| self.m.drives.iter().find(|d| d.path == p).cloned().unwrap_or(Drive { path: p, ..Default::default() })).collect();
                    self.m.set_drives();
                    self.m.rebuild_all();
                    self.all();
                }
                Msg::Drive(d) => {
                    if let Some(x) = self.m.drives.iter_mut().find(|x| x.path == d.path) {
                        *x = d;
                    }
                    self.m.set_drives();
                    self.m.rebuild_all();
                    self.all();
                }
                Msg::Picture(k, p) => {
                    let mut v = self.m.pics.borrow_mut();
                    if v.len() > 900 {
                        // Icons stay; pictures come back when they are looked at.
                        v.retain(|k, _| k.starts_with("i:"));
                    }
                    let part = if k.starts_with("v:") { Part::View } else { Part::Over };
                    let over = self.m.big || self.m.dialog.is_some() || self.m.tip.is_some();
                    if k.starts_with("b:") {
                        // Big ones are heavy; the one that is looked at is enough.
                        v.retain(|k, _| !k.starts_with("b:"));
                    }
                    // Folders and drives are all over the window.
                    let everywhere = k.starts_with("i:") && !k.starts_with("i:.");
                    if p.is_some() && !self.m.still && (k.starts_with("t:") || k.starts_with("v:")) {
                        self.m.ease.born(&k);
                    }
                    v.insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                    drop(v);
                    if over {
                        self.touch(Part::Over);
                    }
                    if everywhere {
                        self.all();
                    } else if part == Part::View {
                        self.touch(part);
                    } else {
                        self.lists();
                    }
                }
                Msg::Info(i) => {
                    self.m.info = Some(i);
                    self.touch(Part::View);
                    self.touch(Part::Over);
                }
                Msg::Weight(p, w) => {
                    self.m.weighing.remove(&p);
                    if let Some(w) = w {
                        self.m.facts.sizes.insert(p, w);
                        if self.m.panes.iter().any(|p| p.tab().sort.col == Col::Size) {
                            self.m.rebuild_all();
                        }
                    }
                    self.lists();
                }
                Msg::Peek(token, mut p) => {
                    if self.works.peeking(token) && self.m.dialog.is_none() && !self.m.big {
                        p.size = self.m.facts.sizes.get(&p.e.path).copied();
                        self.m.tip = Some((card::Tip::Card(p), self.mouse.0, self.mouse.1));
                        self.touch(Part::Over);
                    }
                }
                Msg::Peeked(token, w) => {
                    if let Some((card::Tip::Card(p), ..)) = self.m.tip.as_mut().filter(|_| self.works.peeking(token)) {
                        p.size = Some(w);
                        self.touch(Part::Over);
                    }
                }
                Msg::Found(token, v, done) => {
                    for n in 0..2 {
                        for k in 0..self.m.panes[n].tabs.len() {
                            if let Some(f) = self.m.panes[n].tabs[k].found.as_mut().filter(|f| f.token == token) {
                                f.running = !done;
                                let new = v.iter().cloned().map(Rc::new);
                                match &mut f.next {
                                    Some(x) => {
                                        x.extend(new);
                                        if done {
                                            f.items = f.next.take().unwrap_or_default();
                                        }
                                    }
                                    None => f.items.extend(new),
                                }
                                if done && f.items.len() >= work::MOST {
                                    self.m.note = Some(format!("{} {}", t("Only the first", "Показаны только первые"), f.items.len()));
                                }
                                self.m.rebuild(n, k);
                            }
                        }
                    }
                    self.lists();
                }
                Msg::Done(op, out) => self.done(op, out),
                Msg::Films(v) => {
                    self.m.facts.films.extend(v);
                    if self.m.panes.iter().any(|p| matches!(p.tab().sort.col, Col::Length | Col::Frame | Col::Fps)) {
                        self.m.rebuild_all();
                    }
                    self.lists();
                }
                Msg::Frame(path, k, p) => {
                    if let Some(s) = self.m.scrub.as_mut().filter(|s| s.path == path) {
                        s.shots.insert(k, p.map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                        self.lists();
                    }
                }
                Msg::Planned(p) => self.planned(p),
                Msg::Compared(token, r) => self.compared(token, r),
                Msg::Twins(token, v) => {
                    for n in 0..2 {
                        for k in 0..self.m.panes[n].tabs.len() {
                            if let Some(f) = self.m.panes[n].tabs[k].found.as_mut().filter(|f| f.token == token) {
                                f.running = false;
                                f.groups = v.iter().enumerate().flat_map(|(g, x)| x.iter().map(move |e| (e.path.clone(), g))).collect();
                                f.items = v.iter().flatten().cloned().map(Rc::new).collect();
                                self.m.rebuild(n, k);
                            }
                        }
                    }
                    self.all();
                }
                Msg::Progress(token, now, all) => {
                    let mut tabs = self.m.panes.iter_mut().flat_map(|p| &mut p.tabs);
                    if let Some(f) = tabs.find_map(|t| t.found.as_mut().filter(|f| f.token == token)) {
                        f.progress = (now, all);
                    }
                    self.touch(Part::Over);
                }
                Msg::Paired(here, there) => {
                    if self.m.saved.dual && self.m.panes[0].tab().path == here && !self.m.panes[1].tab().path.eq_ignore_ascii_case(&there) {
                        self.go(1, &there, true);
                    }
                }
                Msg::Taken(Err(e), _) => self.say(e),
                Msg::Taken(Ok(v), true) => self.later.extend(v.into_iter().map(Later::Open)),
                Msg::Taken(Ok(v), false) => match disk::copy(&v, false) {
                    Ok(()) => self.say(format!("{}: {}", t("Copied", "Скопировано"), v.len())),
                    Err(e) => self.say(e.message()),
                },
                Msg::Counted(n, sum) => {
                    if let Some(Dialog::Map(c)) = &mut self.m.dialog {
                        if c.token == n {
                            c.read = sum;
                            // A number that runs is not to be blurred.
                            self.hot[6] = true;
                            self.touch(Part::Over);
                        }
                    }
                }
                Msg::Kit(n) => self.kit_news(*n),
                Msg::Mapped(n, node) => {
                    self.mapped(n, node);
                }
                Msg::Template(name, v) => self.keep_template(name, v),
                Msg::Changed(p) => self.list(&p),
                Msg::Resolved(n, p, Some(true)) => self.go(n, &p, true),
                Msg::Resolved(n, p, Some(false)) => {
                    self.go(n, &parent(&p), true);
                    let q = &mut self.m.panes[n];
                    q.tabs[q.active].want = vec![p];
                    self.m.rebuild_all();
                }
                Msg::Resolved(_, p, None) => self.say(format!("{}: {p}", t("There is no such place", "Нет такого места"))),
                Msg::Media(p, r) => {
                    if self.film.as_ref() != Some(&p) {
                        continue;
                    }
                    match r.and_then(|s| Player::new(&self.gfx.compositor, &p, &s).map_err(|e| e.message())) {
                        Ok(x) => {
                            self.player = Some(x);
                            self.tune();
                            if self.m.big {
                                self.touch(Part::Over);
                            }
                            self.m.play = Some((0.0, 0.0, true));
                            self.timer(FILM, Some(120));
                            self.touch(Part::View);
                        }
                        Err(e) => {
                            self.film = None;
                            self.say(e);
                        }
                    }
                }
            }
        }
    }
    fn done(&mut self, op: Op, out: disk::Outcome) {
        self.m.busy = self.m.busy.saturating_sub(1);
        self.note_done(&op, &out);
        self.map_done(&op);
        self.kit_done();
        if let Some(e) = out.error {
            self.say(e);
        }
        if !matches!(op, Op::NewFolder(..) | Op::NewFile(..)) {
            self.name_next = false;
        }
        // With Tab the next name is being typed already; what comes back must not take the focus from it.
        let naming = matches!(self.m.edit, Some((Field::Name(_), _)));
        for p in &mut self.m.panes {
            let k = p.active;
            let tab = &mut p.tabs[k];
            if !naming && out.made.iter().any(|m| tab.found.is_some() || parent(m).eq_ignore_ascii_case(&tab.path) || tab.open.contains(&parent(m))) {
                tab.want = out.made.clone();
            }
            // What was found is no folder that could be read again.
            if let Some(f) = &mut tab.found {
                f.items.retain(|e| std::path::Path::new(&e.path).exists());
                if f.kind == Kind::Twins {
                    // One that is left alone has no double.
                    let mut n: HashMap<usize, usize> = HashMap::new();
                    f.items.iter().filter_map(|e| f.groups.get(&e.path)).for_each(|g| *n.entry(*g).or_default() += 1);
                    f.items.retain(|e| f.groups.get(&e.path).is_some_and(|g| n[g] > 1));
                }
            }
        }
        for d in self.m.used() {
            self.list(&d);
        }
        self.flat_again();
        self.works.drives();
        self.lists();
        if self.closing && self.m.busy == 0 && self.plans.is_empty() {
            self.later.push(Later::Close);
        }
    }
    /// A new folder or file asks for its name.
    fn name_new(&mut self) {
        if self.name_next && self.m.busy == 0 {
            if let [one] = self.paths().as_slice() {
                if self.m.tab().want.is_empty() {
                    self.name_next = false;
                    self.rename(&one.clone());
                }
            }
        }
    }

    // ---- The mouse ----

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        let modal = self.m.dialog.is_some() || self.m.big;
        for i in (0..PARTS.len()).rev() {
            if modal && PARTS[i] != Part::Over {
                break;
            }
            // The last row of a list is only seen as far as the list goes.
            if PARTS[i] != Part::Over && !view::part_rect(&self.m, PARTS[i]).is_some_and(|r| r.contains(x, y)) {
                continue;
            }
            if let Some(h) = self.spots[i].iter().rev().find(|s| s.0.contains(x, y)) {
                return Some(h.1.clone());
            }
        }
        if modal {
            return None;
        }
        let r = |p| view::part_rect(&self.m, p);
        let edge = |a: f32, c: Cmd| (x >= a - view::GAP && x <= a && y > view::TOP + view::FAVS).then_some(Hit::Split(c));
        if r(Part::Tree).zip(r(Part::Shut)).filter(|(a, b)| a.x <= x && x < a.right() && a.bottom() <= y && y < b.y).is_some() {
            return Some(Hit::Split(Cmd::Closed));
        }
        r(Part::Tree).and_then(|_| edge(r(Part::Pane(0))?.x, Cmd::Tree)).or_else(|| edge(r(Part::Pane(1))?.x, Cmd::Dual)).or_else(|| edge(r(Part::View)?.x, Cmd::View))
    }
    fn part_of(&self, x: f32, y: f32) -> Option<Part> {
        PARTS[..6].iter().copied().find(|p| view::part_rect(&self.m, *p).is_some_and(|r| r.contains(x, y)))
    }
    /// Nothing is said beside the pointer any more.
    fn hush(&mut self) {
        self.works.stop_peek();
        if self.m.tip.take().is_some() {
            self.touch(Part::Over);
        }
    }
    fn hover(&mut self, h: Option<Hit>) {
        if h == self.m.hover {
            return;
        }
        let (x, y) = self.mouse;
        let was = self.dirty;
        // Only the parts where something changes its look.
        let old = self.spots.iter().position(|v| v.iter().any(|s| Some(&s.1) == self.m.hover.as_ref()));
        if let Some(i) = old {
            self.dirty[i] = true;
        }
        match self.part_of(x, y).filter(|_| self.m.dialog.is_none()) {
            Some(p) => self.touch(p),
            None => self.touch(Part::Over),
        }
        if h.as_ref().is_some_and(|h| self.spots[6].iter().any(|s| &s.1 == h)) {
            self.touch(Part::Over);
        }
        // The light on it moves by itself.
        (0..was.len()).for_each(|i| self.hot[i] |= self.dirty[i] && !was[i]);
        if !self.m.still {
            let glows = |h: &&Hit| !matches!(h, Hit::Box(_));
            self.m.ease.hover(self.m.hover.as_ref().filter(glows), h.as_ref().filter(glows));
        }
        self.m.hover = h;
        self.hush();
        self.timer(TIP, self.m.hover.as_ref().filter(|h| self.m.card_for(h).is_some() || self.m.tip_for(h).is_some()).map(|_| 600));
    }
    fn moved(&mut self, x: f32, y: f32) {
        self.mouse = (x, y);
        let Some(g) = self.grab.take() else {
            let h = self.hit(x, y);
            self.scrub(h.as_ref(), x);
            return self.hover(h);
        };
        let keep = match &g {
            Grab::Row { pane, row, x: a, y: b, .. } => {
                if (x - a).abs() + (y - b).abs() < 7.0 {
                    true
                } else {
                    let tab = self.m.panes[*pane].tab();
                    let on = tab.rows.get(*row).is_some_and(|r| tab.sel.contains(&r.e.path));
                    let v = self.paths();
                    if on && !v.is_empty() {
                        unsafe {
                            let _ = ReleaseCapture();
                        }
                        self.later.push(Later::Drag(v, false));
                    }
                    false
                }
            }
            Grab::Shelf(a, b) => {
                let near = (x - a).abs() + (y - b).abs() < 7.0;
                if !near {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.unshelved = false;
                    let v = self.m.shelf.iter().map(|e| e.path.clone()).collect();
                    self.later.push(Later::Drag(v, true));
                }
                near
            }
            Grab::Band { pane, x: a, y: b, base } => {
                let n = *pane;
                if let Some(r) = self.m.body(n) {
                    let past = if y < r.y { y - r.y } else { (y - r.bottom()).max(0.0) };
                    if past != 0.0 {
                        let p = &mut self.m.panes[n];
                        let s = &mut p.tabs[p.active].scroll;
                        s.put(s.at + past * 0.5);
                        self.m.clamp();
                    }
                    let tab = self.m.panes[n].tab();
                    let (cx, cy) = ((x - r.x).clamp(0.0, r.w), y.clamp(r.y, r.bottom()) - r.y + tab.scroll.at);
                    let band = rect(a.min(cx), b.min(cy), (a - cx).abs(), (b - cy).abs());
                    let mut sel = base.clone();
                    for (i, row) in tab.rows.iter().enumerate() {
                        let q = view::place(&self.m, tab, i, r.w);
                        if q.x < band.right() && q.right() > band.x && q.y < band.bottom() && q.bottom() > band.y {
                            sel.insert(row.e.path.clone());
                        }
                    }
                    self.m.band = Some((n, band));
                    self.m.tab_mut().sel = sel;
                }
                self.lists();
                true
            }
            Grab::Arrows => {
                self.swept(y);
                true
            }
            Grab::Bar(n, off) => {
                if let Some(b) = self.m.body(*n) {
                    let tab = self.m.panes[*n].tab();
                    let total = view::total(&self.m, tab, b.w);
                    let h = view::thumb(b, total, 0.0).h;
                    let to = (y - off - b.y) / (b.h - h).max(1.0) * (total - b.h);
                    let p = &mut self.m.panes[*n];
                    p.tabs[p.active].scroll.put(to);
                    self.m.clamp();
                    self.touch(Part::Pane(*n));
                }
                true
            }
            Grab::TreeBar(off) => {
                if let Some(r) = view::part_rect(&self.m, Part::Tree) {
                    let b = rect(r.x, r.y + 4.0, r.w, r.h - 8.0);
                    let total = self.m.tree.len() as f32 * view::tree_row(&self.m);
                    let h = view::thumb(b, total, 0.0).h;
                    self.m.tree_scroll.put((y - off - b.y) / (b.h - h).max(1.0) * (total - b.h));
                    self.m.clamp();
                    self.touch(Part::Tree);
                }
                true
            }
            Grab::Split(Cmd::Closed) => {
                if let Some((a, b)) = view::part_rect(&self.m, Part::Tree).zip(view::part_rect(&self.m, Part::Shut)) {
                    self.m.saved.shut_share = ((b.bottom() - y - view::GAP / 2.0) / (b.bottom() - a.y)).clamp(0.08, 0.7);
                    self.m.clamp();
                    self.all();
                }
                true
            }
            Grab::Split(c) => {
                let s = &mut self.m.saved;
                match c {
                    Cmd::Tree => s.tree_width = (x - view::GAP * 1.5).clamp(140.0, self.m.w * 0.4),
                    Cmd::View => s.view_width = (self.m.w - x - view::GAP * 1.5).clamp(200.0, self.m.w * 0.5),
                    _ => {
                        let (a, b) = (view::part_rect(&self.m, Part::Pane(0)), view::part_rect(&self.m, Part::Pane(1)));
                        if let Some((a, b)) = a.zip(b) {
                            self.m.saved.split = ((x - a.x - view::GAP / 2.0) / (b.right() - a.x - view::GAP)).clamp(0.15, 0.85);
                        }
                    }
                }
                self.m.clamp();
                self.all();
                true
            }
            Grab::Edge(c, from, was) => {
                let i = if *c == Col::Size {
                    0
                } else if *c == Col::Kind {
                    1
                } else {
                    2
                };
                self.m.saved.columns[i] = (was + (from - x) / self.m.saved.list_text).clamp(50.0, 320.0);
                self.lists();
                true
            }
            Grab::Text(f) => {
                self.caret_at(&f.clone(), x, true);
                true
            }
            Grab::Seek => {
                self.seek(x);
                true
            }
            Grab::Loud => {
                self.loud_at(x);
                true
            }
            Grab::Tab(n, k, from) => {
                // Past the middle of the next one they change places.
                let over = self.spots.iter().flatten().rev().find_map(|s| match s.1 {
                    Hit::Tab(m, j) if m == *n && s.0.contains(x, y) => Some(j),
                    _ => None,
                });
                match over {
                    Some(j) if j != *k && (x - from).abs() > 12.0 => {
                        let p = &mut self.m.panes[*n];
                        p.tabs.swap(*k, j);
                        p.active = j;
                        self.touch(Part::Pane(*n));
                        self.grab = Some(Grab::Tab(*n, j, x));
                        return;
                    }
                    _ => true,
                }
            }
        };
        if keep {
            self.grab = Some(g);
        }
    }
    fn seek(&mut self, x: f32) {
        let bar = self.spots.iter().rev().flatten().find(|s| s.1 == Hit::Seek).map(|s| s.0);
        if let (Some(b), Some(p)) = (bar, &self.player) {
            p.seek((x - b.x) / b.w);
        } else if bar.is_some() {
            // Nothing is open yet: a press on the way begins it.
            self.film();
        }
    }
    fn loud_at(&mut self, x: f32) {
        if let Some(b) = self.spots.iter().rev().flatten().find(|s| s.1 == Hit::Loud).map(|s| s.0.inset(8.0, 0.0)) {
            self.loud((x - b.x) / b.w);
        }
    }
    fn loud(&mut self, v: f32) {
        self.m.saved.loud = v.clamp(0.0, 1.0);
        self.m.saved.mute = false;
        self.tune();
    }
    /// The player does as the buttons say.
    fn tune(&mut self) {
        let s = &self.m.saved;
        if let Some(p) = &self.player {
            p.set(s.loud, s.mute, s.again, self.m.pace);
        }
        self.touch(Part::View);
        if self.m.big {
            self.touch(Part::Over);
        }
    }
    fn film_key(&mut self, k: FilmKey) {
        let film = self.m.shown().is_some_and(|e| is_film(&e.name));
        match (k, &self.player) {
            (FilmKey::Go, _) => self.film(),
            (FilmKey::Stop, _) => self.stop_film(),
            // It stands at its beginning; the first step only opens it.
            (FilmKey::Back | FilmKey::On, None) => self.film(),
            (FilmKey::Back | FilmKey::On, Some(p)) if film => p.frame(k == FilmKey::On),
            (FilmKey::Back | FilmKey::On, Some(p)) => p.skip(if k == FilmKey::On { 5.0 } else { -5.0 }),
            (FilmKey::Again, _) => self.m.saved.again ^= true,
            (FilmKey::Mute, _) => self.m.saved.mute ^= true,
            (FilmKey::Pace, _) => {
                let i = PACES.iter().position(|p| *p == self.m.pace).unwrap_or(0);
                self.m.pace = PACES[(i + 1) % PACES.len()];
            }
        }
        if matches!(k, FilmKey::Again | FilmKey::Mute) {
            self.save();
        }
        self.tune();
    }
    fn caret_at(&mut self, f: &Field, x: f32, drag: bool) {
        let Some(r) = self.spots.iter().flatten().find(|s| matches!(&s.1, Hit::Text(g) if g == f)).map(|s| s.0) else { return };
        let Some((g, b)) = &mut self.m.edit else { return };
        if g == f {
            let slide = view::text_slide(&self.gfx.shared, b, r.w - 16.0);
            let i = view::text_at(&self.gfx.shared, b, x - r.x - 8.0 + slide);
            b.place(i, drag);
            self.m.blink = true;
            self.all();
        }
    }
    fn mods(&self) -> u8 {
        let on = |k: VIRTUAL_KEY, b: u8| if unsafe { GetKeyState(k.0 as i32) } < 0 { b } else { 0 };
        on(VK_CONTROL, C) | on(VK_SHIFT, S) | on(VK_MENU, A)
    }
    fn pressed(&mut self, x: f32, y: f32, double: bool) {
        self.mouse = (x, y);
        let h = self.hit(x, y);
        self.hush();
        self.timer(TIP, None);
        // The scroll bar only moves what was found.
        if !self.m.find.is_empty() && !matches!(h, Some(Hit::Bar(_))) {
            self.m.find.clear();
            self.lists();
        }
        // A click elsewhere keeps the new name, as in Explorer.
        let same = matches!((&h, &self.m.edit), (Some(Hit::Text(f)), Some(e)) if *f == e.0);
        if !same && self.m.dialog.is_none() {
            let good = matches!(self.m.edit, Some((Field::Name(_) | Field::Fav(_), _)));
            self.end(good);
        }
        let Some(h) = h else { return };
        if let Some(n) = match &h {
            Hit::Pane(n)
            | Hit::Tab(n, _)
            | Hit::NewTab(n)
            | Hit::Path(n)
            | Hit::Crumb(n, _)
            | Hit::Head(n, _)
            | Hit::Group(n, _)
            | Hit::Type(n, _)
            | Hit::Body(n)
            | Hit::Row(n, _)
            | Hit::Arrow(n, _) => Some(*n),
            Hit::Text(Field::Filter(n)) => Some(*n),
            _ => None,
        } {
            if self.m.active != n {
                self.m.active = n;
                self.all();
                self.retitle();
            }
        }
        let mods = self.mods();
        match h {
            Hit::Do(c) => self.run(c),
            Hit::Close => self.later.push(Later::Close),
            Hit::Minimize => self.later.push(Later::Show(SW_MINIMIZE)),
            Hit::Fav(i) => {
                self.open_fav(i, mods & C != 0);
            }
            Hit::MoreFavs(from) => {
                let lines = self.m.favs()[from..].iter().enumerate().map(|(k, f)| (Line::new(f.name.replace('&', "&&")), Act::OpenFav(from + k))).collect();
                self.menu(lines, About::Nothing);
            }
            Hit::Tree(i) => {
                let p = self.m.tree[i].path.clone();
                if double {
                    {
                        let r = &self.m.tree[i];
                        let (p, on) = (r.path.clone(), !r.open);
                        self.fold(TREE, vec![p], on, true);
                    }
                } else if mods & C != 0 {
                    self.new_tab(self.m.active, &p);
                } else {
                    self.go(self.m.active, &p, true);
                }
            }
            Hit::Closed(i) => self.bring_back(i, mods & C != 0),
            Hit::TreeArrow(i) => self.sweep(None, i),
            Hit::Kit(k) => self.kit_hit(k, double),
            Hit::Shelf if !self.m.shelf.is_empty() => self.grab = Some(Grab::Shelf(x, y)),
            Hit::Unshelve => self.put_by(|v| v.clear()),
            Hit::Step(_) | Hit::Box(_) | Hit::Leaf(_) | Hit::Twig(_) | Hit::Stuff(_) | Hit::Free | Hit::Rescan => self.map_hit(h, double),
            Hit::Tab(n, k) => {
                self.show_tab(n, k);
                self.grab = Some(Grab::Tab(n, k, x));
            }
            Hit::CloseTab(n, k) => self.close_tab(n, k),
            Hit::NewTab(n) => {
                let p = self.m.panes[n].tab().path.clone();
                self.new_tab(n, &p);
            }
            Hit::Path(n) => {
                let p = self.m.panes[n].tab().path.clone();
                self.begin(Field::Path(n), &p);
            }
            Hit::Crumb(n, p) if mods & C != 0 => self.new_tab(n, &p),
            Hit::Crumb(n, p) => self.go(n, &p, true),
            Hit::Inside(n, p) => {
                self.m.active = n;
                if !self.m.dirs.contains_key(&p) {
                    if let Ok(v) = disk::list(&p) {
                        self.m.dirs.insert(p.clone(), Dir { items: v.into_iter().map(Rc::new).collect(), error: None });
                    }
                }
                let here = self.m.tab().path.clone();
                let mut v: Vec<Rc<Entry>> = self.m.dirs.get(&p).map(|d| d.items.iter().filter(|e| e.folder && (self.m.saved.hidden || !e.hidden)).cloned().collect()).unwrap_or_default();
                if !p.is_empty() {
                    files::order(&mut v, Sort::default(), &self.m.facts);
                }
                let lines = v.iter().map(|e| (Line { on: within(&here, &e.path), ..Line::new(e.name.replace('&', "&&")) }, Act::Go(e.path.clone()))).collect();
                self.menu(lines, About::Nothing);
            }
            Hit::Text(f) => {
                if self.m.edit.as_ref().is_none_or(|e| e.0 != f) {
                    let s = match (&f, &self.m.dialog) {
                        (Field::Filter(n), _) => self.m.panes[*n].tab().filter.clone(),
                        (Field::Rule(i), Some(Dialog::Rename { rule, .. })) => [&rule.find, &rule.with, &rule.pattern, &rule.first][*i].clone(),
                        (Field::Folder(i), Some(Dialog::Folders { names, .. })) => names.get(*i).cloned().unwrap_or_default(),
                        _ => String::new(),
                    };
                    self.begin(f.clone(), &s);
                }
                let third = self.twice.take().is_some_and(|t| t.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128);
                if double {
                    self.caret_at(&f, x, false);
                    self.twice = Some(Instant::now());
                }
                if double || third {
                    if let Some(e) = &mut self.m.edit {
                        if double {
                            e.1.pick();
                        } else {
                            e.1.select_all();
                        }
                    }
                } else {
                    self.caret_at(&f, x, mods & S != 0);
                    self.grab = Some(Grab::Text(f));
                }
                self.all();
            }
            Hit::Head(_, c) => self.sort_by(c),
            Hit::Group(n, g) => {
                let tab = self.m.panes[n].tab();
                let Some(h) = tab.heads.get(g) else { return };
                let end = tab.heads.get(g + 1).map_or(tab.rows.len(), |h| h.row);
                let v = tab.rows[h.row..end].iter().filter(|r| r.depth == 0).map(|r| r.e.path.clone()).collect();
                self.choose(v, mods & C != 0);
            }
            Hit::Type(n, ext) => {
                let v = self.m.panes[n].tab().rows.iter().filter(|r| !r.e.folder && extension(&r.e.name) == ext).map(|r| r.e.path.clone()).collect();
                self.choose(v, mods & C != 0);
            }
            Hit::Unlock(n, k) => {
                self.m.panes[n].tabs[k].locked = false;
                self.save();
                self.all();
            }
            Hit::Edge(_, c) => {
                let i = if c == Col::Size {
                    0
                } else if c == Col::Kind {
                    1
                } else {
                    2
                };
                if double {
                    self.m.saved.columns[i] = Saved::default().columns[i];
                    return self.lists();
                }
                self.grab = Some(Grab::Edge(c, x, self.m.saved.columns[i]));
            }
            Hit::Arrow(n, i) => self.sweep(Some(n), i),
            Hit::Row(n, i) => {
                if double && mods == 0 {
                    return self.open(i);
                }
                let tab = self.m.tab();
                let on = tab.sel.contains(&tab.rows[i].e.path);
                // A press on something selected may be the beginning of a drag of all of it.
                let keep = on && mods & (C | S) == 0;
                if !keep {
                    self.m.select(i, mods & C != 0, mods & S != 0);
                }
                self.m.note = None;
                self.grab = Some(Grab::Row { pane: n, row: i, x, y, keep });
                self.lists();
            }
            // Out of the folder, as in Opus.
            Hit::Body(_) if double && mods == 0 => self.run(Cmd::Up),
            Hit::Body(n) => {
                let base = if mods & C != 0 { self.m.tab().sel.clone() } else { HashSet::new() };
                self.m.tab_mut().sel = base.clone();
                self.m.note = None;
                if let Some(b) = self.m.body(n) {
                    self.grab = Some(Grab::Band { pane: n, x: x - b.x, y: y - b.y + self.m.tab().scroll.at, base });
                }
                self.lists();
            }
            Hit::Bar(n) => {
                if let Some(b) = self.m.body(n) {
                    let tab = self.m.panes[n].tab();
                    let r = view::thumb(b, view::total(&self.m, tab, b.w), tab.scroll.at);
                    let off = if y >= r.y && y < r.bottom() { y - r.y } else { r.h / 2.0 };
                    self.grab = Some(Grab::Bar(n, off));
                    self.moved(x, y);
                }
            }
            Hit::TreeBar => {
                if let Some(r) = view::part_rect(&self.m, Part::Tree) {
                    let r = view::thumb(rect(r.x, r.y + 4.0, r.w, r.h - 8.0), self.m.tree.len() as f32 * view::tree_row(&self.m), self.m.tree_scroll.at);
                    let off = if y >= r.y && y < r.bottom() { y - r.y } else { r.h / 2.0 };
                    self.grab = Some(Grab::TreeBar(off));
                    self.moved(x, y);
                }
            }
            Hit::Play => self.film(),
            Hit::Seek => {
                self.seek(x);
                self.grab = Some(Grab::Seek);
            }
            Hit::Loud => {
                self.loud_at(x);
                self.grab = Some(Grab::Loud);
            }
            Hit::Film(k) => self.film_key(k),
            Hit::Split(c) if double => {
                let (s, d) = (&mut self.m.saved, Saved::default());
                match c {
                    Cmd::Closed => s.shut_share = d.shut_share,
                    Cmd::Tree => s.tree_width = d.tree_width,
                    Cmd::View => s.view_width = d.view_width,
                    _ => s.split = d.split,
                }
                self.m.clamp();
                self.all();
            }
            Hit::Split(c) => self.grab = Some(Grab::Split(c)),
            Hit::Outside | Hit::Cancel => self.dialog(None),
            Hit::Job(i, k) => self.job(i, k),
            Hit::Level(side) => self.level(side),
            Hit::Extras => self.extras(),
            Hit::Leave if self.m.big => self.look_at(false),
            Hit::Leave => {
                let p = self.m.tab().path.clone();
                self.go(self.m.active, &p, false);
            }
            Hit::Answer(i, a) => self.answer(i, a),
            Hit::Place(i) => self.jump_to(i),
            Hit::Labels(n) => {
                self.m.active = n;
                self.label_menu();
            }
            Hit::Pick(k) => {
                if let Some(Dialog::Project { pick, .. }) = &mut self.m.dialog {
                    *pick = k;
                }
                self.all();
            }
            Hit::Unpick(k) => self.drop_template(k),
            Hit::Ok => self.accept(),
            Hit::Tour(n) => {
                let back = matches!(self.m.dialog, Some(Dialog::Tour(was)) if n < was);
                self.guide(n, back);
            }
            Hit::Set(c) => self.set(c),
            Hit::Case(c) => {
                if let Some(Dialog::Rename { rule, .. }) = &mut self.m.dialog {
                    rule.case = c;
                }
                self.m.renamed();
                self.all();
            }
            _ => {}
        }
        if self.grab.is_some() {
            unsafe {
                SetCapture(hwnd(self.win));
            }
        }
    }
    fn released(&mut self, x: f32, y: f32) {
        match self.grab.take() {
            Some(Grab::Row { row, keep: true, .. }) => {
                self.m.select(row, false, false);
                self.m.tab_mut().anchor = self.m.tab().focus.clone();
                self.lists();
            }
            Some(Grab::Band { .. }) => {
                let tab = self.m.tab_mut();
                tab.focus = tab.rows.iter().find(|r| tab.sel.contains(&r.e.path)).map(|r| r.e.path.clone());
                tab.anchor = tab.focus.clone();
                self.m.band = None;
                self.lists();
            }
            Some(Grab::Shelf(..)) => self.shelf_menu(),
            Some(Grab::Loud) => self.save(),
            Some(Grab::Arrows) => {
                if let Some(s) = self.m.sweep.take() {
                    let paths = s.paths.into_iter().collect();
                    self.fold(s.pane.unwrap_or(TREE), paths, s.open, false);
                }
            }
            _ => {}
        }
        unsafe {
            let _ = ReleaseCapture();
        }
        self.moved(x, y);
    }
    fn middle(&mut self, x: f32, y: f32) {
        match self.hit(x, y) {
            Some(Hit::Tab(n, k)) => self.close_tab(n, k),
            Some(Hit::Crumb(n, p)) => self.new_tab(n, &p),
            Some(Hit::Fav(i)) => self.open_fav(i, true),
            Some(Hit::Tree(i)) => {
                let p = self.m.tree[i].path.clone();
                self.new_tab(self.m.active, &p);
            }
            Some(Hit::Closed(i)) => self.bring_back(i, false),
            Some(Hit::Row(n, i)) => {
                let e = self.m.panes[n].tab().rows[i].e.clone();
                if e.folder {
                    self.new_tab(n, &e.path);
                }
            }
            _ => {}
        }
    }
    fn menu(&mut self, lines: Vec<(Line, Act)>, about: About) {
        self.later.push(Later::Menu { at: util::cursor(), lines, about });
    }
    fn context(&mut self, x: f32, y: f32) {
        self.end(false);
        if matches!(self.m.dialog, Some(Dialog::Map(_))) {
            return self.map_menu(x, y);
        }
        if matches!(self.m.dialog, Some(Dialog::Kit(_))) {
            return self.kit_menu(x, y);
        }
        let line = |c: Cmd| (Line::new(c.line()), Act::Do(c));
        let gap = || (Line::new(""), Act::None);
        let text = |s: &'static str, a: Act| (Line::new(s), a);
        match self.hit(x, y) {
            Some(Hit::Row(n, i)) => {
                self.m.active = n;
                let tab = self.m.tab();
                if !tab.sel.contains(&tab.rows[i].e.path) {
                    self.m.select(i, false, false);
                }
                self.lists();
                self.row_menu();
            }
            Some(Hit::Body(n) | Hit::Pane(n)) => {
                self.m.active = n;
                self.m.tab_mut().sel.clear();
                self.lists();
                self.ground_menu();
            }
            Some(Hit::Fav(i)) => {
                let f = &self.m.favs()[i];
                let p = f.path.clone();
                let second = if f.set.is_some() {
                    text(t("Put the open tabs into it", "Записать в набор открытые вкладки"), Act::FavTabs(i))
                } else {
                    text(t("Open in a new tab", "Открыть в новой вкладке"), Act::Tab(p))
                };
                self.menu(
                    vec![
                        text(t("Open", "Открыть"), Act::OpenFav(i)),
                        second,
                        gap(),
                        text(t("Rename here", "Переименовать здесь"), Act::FavName(i)),
                        text(t("Move left", "Сдвинуть влево"), Act::FavMove(i, -1)),
                        text(t("Move right", "Сдвинуть вправо"), Act::FavMove(i, 1)),
                        gap(),
                        text(t("Remove from favourites", "Убрать из избранного"), Act::FavRemove(i)),
                    ],
                    About::Nothing,
                );
            }
            Some(Hit::Tree(i)) => {
                let r = &self.m.tree[i];
                let v = vec![text(if r.open { t("Close the branch", "Свернуть ветку") } else { t("Open the branch", "Раскрыть ветку") }, Act::Expand(r.path.clone())), line(Cmd::Shut)];
                self.place_menu(r.path.clone(), v);
            }
            Some(Hit::Crumb(_, p)) => self.place_menu(p, vec![]),
            Some(Hit::Closed(i)) => {
                let Some(p) = self.m.shut().get(i).map(|p| p.to_string()) else { return };
                let v = vec![text(t("Take it off this list", "Убрать из этого списка"), Act::Forget(Some(p.clone()))), text(t("Clear this list", "Очистить этот список"), Act::Forget(None))];
                self.place_menu(p, v);
            }
            // Where these would lead, the nearest first.
            Some(Hit::Do(c @ (Cmd::Back | Cmd::Forward))) => {
                let tab = self.m.tab();
                let way = if c == Cmd::Back { &tab.back } else { &tab.fwd };
                let name = |p: &String| if p.is_empty() { t("This PC", "Компьютер").to_string() } else { p.replace('&', "&&") };
                let v: Vec<_> = way.iter().rev().take(20).enumerate().map(|(i, p)| (Line::new(name(p)), Act::Steps(c, i + 1))).collect();
                if !v.is_empty() {
                    self.menu(v, About::Nothing);
                }
            }
            Some(Hit::Head(n, _) | Hit::Group(n, _)) => {
                self.m.active = n;
                self.group_menu();
            }
            Some(Hit::Tab(n, k) | Hit::Unlock(n, k)) => {
                self.show_tab(n, k);
                let mut lock = line(Cmd::Lock);
                lock.0.on = self.m.tab().locked;
                self.menu(
                    vec![
                        line(Cmd::NewTab),
                        line(Cmd::Reopen),
                        lock,
                        line(Cmd::CloseTab),
                        text(t("Close the other tabs", "Закрыть остальные вкладки"), Act::CloseOthers(n, k)),
                        gap(),
                        line(Cmd::Favourite),
                    ],
                    About::Nothing,
                );
            }
            Some(Hit::FavBar | Hit::Caption) => {
                let new = if self.m.saved.single { Cmd::NewTab } else { Cmd::NewWindow };
                self.menu(vec![line(Cmd::Favourite), line(new), line(Cmd::Help)], About::Nothing)
            }
            _ => {}
        }
    }
    fn shelf_menu(&mut self) {
        let here = !self.m.tab().path.is_empty() && self.m.tab().found.is_none();
        let to = |s: &'static str, cut: bool| (Line { grey: !here, ..Line::new(s) }, Act::Unshelve(cut));
        let mut v = vec![to(t("Copy all here", "Скопировать всё сюда"), false), to(t("Move all here", "Переместить всё сюда"), true), (Line::new(""), Act::None)];
        for e in self.m.shelf.iter().take(20) {
            v.push((Line::new(format!("{}: {}", t("Take off", "Убрать"), e.name.replace('&', "&&"))), Act::PutBack(e.path.clone())));
        }
        self.menu(v, About::Nothing);
    }
    fn clash_wheel(&mut self, up: bool) {
        if let Some(Dialog::Clash { plan, first, .. }) = &mut self.m.dialog {
            let most = plan.clashes.len().saturating_sub(super::panels::PAIRS);
            *first = if up { first.saturating_sub(1) } else { (*first + 1).min(most) };
            self.touch(Part::Over);
        }
    }
    fn wheel(&mut self, x: f32, y: f32, by: i32) {
        self.touched = self.fine.note(by);
        // What goes step by step takes whole notches, however small the parts they come in.
        let step = |a: &mut Self| match a.fine.notches(by) {
            0 => None,
            n => Some(n > 0),
        };
        if matches!(self.m.dialog, Some(Dialog::Clash { .. })) {
            let Some(up) = step(self) else { return };
            self.clash_wheel(up);
            return;
        }
        let media = self.m.shown().is_some_and(|e| is_media(&e.name));
        let louder = self.m.saved.loud + by as f32 / 120.0 * 0.05;
        if self.m.big {
            // Over the volume it is the volume.
            if matches!(self.hit(x, y), Some(Hit::Loud | Hit::Film(FilmKey::Mute))) {
                return self.loud(louder);
            }
            if let Some(up) = step(self) {
                self.look_key(if up { VK_LEFT } else { VK_RIGHT });
            }
            return;
        }
        if matches!(self.m.dialog, Some(Dialog::Map(_))) {
            return self.map_wheel(x, y, by);
        }
        if matches!(self.m.dialog, Some(Dialog::Kit(_))) {
            return self.kit_wheel(by);
        }
        if self.m.dialog.is_some() {
            return;
        }
        if self.mods() & C != 0 {
            if let Some(p @ (Part::Tree | Part::Pane(_))) = self.part_of(x, y) {
                if let Some(up) = step(self) {
                    self.larger(p, up);
                }
            }
            return;
        }
        let d = -by as f32 / 120.0 * view::ROW * 3.0;
        match self.part_of(x, y) {
            Some(Part::View) if media => return self.loud(louder),
            Some(Part::Tree) if self.mods() & S != 0 => self.m.tree_aside.to += d,
            Some(Part::Tree) => self.m.tree_scroll.to += d,
            Some(Part::Shut) => self.m.shut_scroll.to += d,
            Some(Part::Pane(n)) => {
                let p = &mut self.m.panes[n];
                p.tabs[p.active].scroll.to += d;
            }
            _ => return,
        }
        self.hush();
        if !self.moving() {
            self.stepped = Instant::now();
        }
        self.m.clamp();
    }

    /// Larger words, or pictures where there are some. The row at the top stays there.
    fn larger(&mut self, p: Part, up: bool) {
        let text = |v: f32| ((v * 10.0).round() + if up { 1.0 } else { -1.0 }).clamp(8.0, 20.0) / 10.0;
        match p {
            Part::Tree => {
                let was = view::tree_row(&self.m);
                self.m.saved.tree_text = text(self.m.saved.tree_text);
                let at = self.m.tree_scroll.at * view::tree_row(&self.m) / was;
                self.m.tree_scroll.put(at);
                self.touch(Part::Tree);
            }
            Part::Pane(n) if self.m.panes[n].tab().grid => {
                self.m.saved.cell = (self.m.saved.cell + if up { 28.0 } else { -28.0 }).clamp(84.0, 336.0);
            }
            _ => {
                let was = view::list_row(&self.m);
                self.m.saved.list_text = text(self.m.saved.list_text);
                let k = view::list_row(&self.m) / was;
                for p in &mut self.m.panes {
                    let t = &mut p.tabs[p.active];
                    if !t.grid {
                        t.scroll.put(t.scroll.at * k);
                    }
                }
            }
        }
        self.hush();
        self.m.clamp();
        self.lists();
    }

    // ---- The keyboard ----

    /// `true` when the key was for us.
    fn key(&mut self, vk: u16) -> bool {
        let mods = self.mods();
        self.nought |= vk == VK_0.0;
        let k = VIRTUAL_KEY(vk);
        if self.m.edit.is_some() {
            return self.edit_key(k, mods);
        }
        if self.m.dialog.is_some() {
            if self.map_key(k, mods) || self.kit_key(k) {
                return true;
            }
            match k {
                VK_ESCAPE | VK_F1 => self.dialog(None),
                VK_RETURN => self.accept(),
                VK_RIGHT => {
                    if let Some(Dialog::Tour(n)) = self.m.dialog {
                        self.guide((n + 1).min(tour::LAST), false);
                    }
                }
                VK_LEFT => {
                    if let Some(Dialog::Tour(n)) = self.m.dialog {
                        self.guide(n.saturating_sub(1), true);
                    }
                }
                _ => {}
            }
            return true;
        }
        if self.m.big {
            if mods & (C | A) == 0 {
                self.look_key(k);
            }
            return mods & A == 0;
        }
        // Alt+F4 and the menu of the window are Windows' own.
        if mods & A != 0 && command(mods, vk).is_none() {
            return false;
        }
        let add = mods & S != 0;
        let only = mods & C != 0;
        let (per, page) = self.m.body(self.m.active).map_or((1, 10), |b| {
            if self.m.tab().grid {
                let (n, _, ch) = view::cells(&self.m, b.w);
                (n as isize, ((b.h / ch) as isize).max(1) * n as isize)
            } else {
                (1, (b.h / view::list_row(&self.m)) as isize - 1)
            }
        });
        if mods & A == 0 {
            let by = match k {
                VK_UP => Some(-per),
                VK_DOWN => Some(per),
                VK_PRIOR if !only => Some(-page),
                VK_NEXT if !only => Some(page),
                VK_HOME => Some(isize::MIN / 2),
                VK_END => Some(isize::MAX),
                _ => None,
            };
            if matches!(k, VK_UP | VK_DOWN) && mods == 0 && !self.m.find.is_empty() {
                if let Some(i) = self.m.fitting_next(k == VK_UP) {
                    self.found(i);
                }
                return true;
            }
            // Under a heading the lines begin anew.
            if matches!(k, VK_UP | VK_DOWN) && per > 1 && !self.m.tab().heads.is_empty() && self.m.tab().focus.is_some() {
                let i = self.m.tab().index(&self.m.tab().focus).unwrap_or(0);
                let by = self.beside(k == VK_DOWN).map_or(0, |j| j as isize - i as isize);
                self.step(by, add, only);
                return true;
            }
            if let Some(by) = by {
                self.step(by, add, only);
                return true;
            }
        }
        if !self.m.find.is_empty() && mods & (C | A) == 0 {
            match k {
                VK_ESCAPE => self.m.find.clear(),
                VK_BACK => {
                    self.m.find.pop();
                    self.typed = Instant::now();
                }
                // It is part of the name.
                VK_SPACE => return false,
                _ => {}
            }
            if matches!(k, VK_ESCAPE | VK_BACK) {
                self.lists();
                return true;
            }
        }
        match k {
            VK_ESCAPE => {
                let n = self.m.active;
                self.m.note = None;
                if self.m.tab().found.is_some() || !self.m.tab().filter.is_empty() || self.m.tab().label > 0 {
                    let p = self.m.tab().path.clone();
                    self.go(n, &p, false);
                } else {
                    self.m.tab_mut().sel.clear();
                }
                self.lists();
                return true;
            }
            VK_APPS => {
                if !self.m.chosen().is_empty() {
                    self.row_menu();
                }
                return true;
            }
            _ => {}
        }
        match command(mods, vk) {
            Some(c) => {
                self.run(c);
                true
            }
            None => false,
        }
    }
    fn edit_key(&mut self, k: VIRTUAL_KEY, mods: u8) -> bool {
        let (word, sel) = (mods & C != 0, mods & S != 0);
        let field = self.m.edit.as_ref().map(|e| e.0.clone()).unwrap();
        let modal = self.m.dialog.is_some();
        if field == Field::Kit && k != VK_SPACE && self.kit_key(k) {
            return true;
        }
        match k {
            VK_ESCAPE if modal => {
                self.dialog(None);
                return true;
            }
            VK_ESCAPE => {
                if let Field::Filter(n) = field {
                    let p = self.m.panes[n].tab().path.clone();
                    self.go(n, &p, false);
                }
                self.end(false);
                return true;
            }
            VK_RETURN if modal => {
                self.accept();
                return true;
            }
            VK_RETURN => {
                if let Field::Filter(n) = field {
                    self.end(false);
                    self.search(n);
                } else {
                    self.end(true);
                }
                return true;
            }
            VK_TAB | VK_DOWN | VK_UP if matches!(field, Field::Folder(_)) => {
                let Field::Folder(i) = field else { return true };
                let back = k == VK_UP || (k == VK_TAB && sel);
                self.folder_line(if back { i.saturating_sub(1) } else { i + 1 });
                return true;
            }
            VK_DOWN | VK_UP | VK_TAB if field == Field::Jump => {
                if let Some(Dialog::Jump { found, at }) = &mut self.m.dialog {
                    let n = found.len().max(1);
                    *at = if k == VK_UP || (k == VK_TAB && sel) { (*at + n - 1) % n } else { (*at + 1) % n };
                }
                self.touch(Part::Over);
                return true;
            }
            VK_TAB if matches!(field, Field::Path(_)) => {
                self.complete(sel);
                return true;
            }
            VK_TAB => {
                match field {
                    Field::Rule(i) => {
                        let i = if sel { (i + 3) % 4 } else { (i + 1) % 4 };
                        let s = match &self.m.dialog {
                            Some(Dialog::Rename { rule, .. }) => [&rule.find, &rule.with, &rule.pattern, &rule.first][i].clone(),
                            _ => String::new(),
                        };
                        self.begin(Field::Rule(i), &s);
                    }
                    // On to the name of the next file.
                    Field::Name(p) => {
                        let rows = &self.m.tab().rows;
                        let next = rows.iter().position(|r| r.e.path == p).and_then(|i| if sel { i.checked_sub(1) } else { Some(i + 1) }).and_then(|i| rows.get(i)).map(|r| r.e.path.clone());
                        self.end(true);
                        if let Some(q) = next {
                            if let Some(i) = self.m.tab().rows.iter().position(|r| r.e.path == q) {
                                self.m.select(i, false, false);
                            }
                            self.rename(&q);
                        }
                    }
                    _ => {}
                }
                return true;
            }
            // From the filter down into the list.
            VK_DOWN | VK_UP if matches!(field, Field::Filter(_)) => {
                self.end(false);
                self.step(0, false, false);
                return true;
            }
            _ => {}
        }
        let win = self.win;
        let Some((_, b)) = &mut self.m.edit else { return false };
        match k {
            VK_LEFT => b.go(if word { Move::WordLeft } else { Move::Left }, sel),
            VK_RIGHT => b.go(if word { Move::WordRight } else { Move::Right }, sel),
            VK_HOME => b.go(Move::Start, sel),
            VK_END => b.go(Move::End, sel),
            VK_BACK => b.delete(if word { Move::WordLeft } else { Move::Left }),
            VK_DELETE => b.delete(if word { Move::WordRight } else { Move::Right }),
            VK_A if word => b.select_all(),
            VK_C | VK_X if word => {
                if !b.selected().is_empty() {
                    smooth_platform::clipboard::write(win, &smooth_platform::clipboard::Clip::Text(b.selected()));
                    if k == VK_X {
                        b.delete(Move::Left);
                    }
                }
            }
            VK_V if word => {
                if let Some(smooth_platform::clipboard::Clip::Text(s)) = smooth_platform::clipboard::read(win) {
                    // A list of names fills as many lines.
                    let v: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).take(200).collect();
                    if let (Field::Folder(i), [first, rest @ ..]) = (&field, &v[..]) {
                        if !rest.is_empty() {
                            b.insert(first);
                            let first = b.text.clone();
                            self.m.name_folder(*i, &first);
                            for (k, l) in rest.iter().enumerate() {
                                let mut one = TextBox::default();
                                one.insert(l.trim());
                                self.m.name_folder(i + 1 + k, &one.text);
                            }
                            self.folder_line(i + rest.len());
                            return true;
                        }
                    }
                    b.insert(&s);
                }
            }
            _ => return mods & A == 0,
        }
        self.edited();
        true
    }
    fn char(&mut self, u: u16) {
        if (0xD800..0xDC00).contains(&u) {
            self.high = u;
            return;
        }
        let pair = [std::mem::take(&mut self.high), u];
        let s = if (0xDC00..0xE000).contains(&u) { &pair[..] } else { &pair[1..] };
        let Some(Ok(c)) = char::decode_utf16(s.iter().copied()).next() else { return };
        if c.is_control() || (self.mods() & C != 0 && self.mods() & A == 0) {
            return;
        }
        if let Some((_, b)) = &mut self.m.edit {
            b.insert(&c.to_string());
            return self.edited();
        }
        if self.m.dialog.is_some() || self.m.big {
            return;
        }
        // Typing goes to the first file that has it, and marks it in all names.
        if c == ' ' && self.m.find.is_empty() {
            return;
        }
        let paused = self.typed.elapsed() > Duration::from_millis(1500);
        self.typed = Instant::now();
        let mut s = format!("{}{c}", self.m.find);
        // After a while something that fits nowhere begins a new word.
        if paused && c != ' ' && self.m.jump(&s).is_none() {
            s = c.to_string();
        }
        match self.m.jump(&s) {
            Some((i, s)) => {
                self.m.find = s;
                self.found(i);
            }
            None => {
                self.m.find = s;
                self.lists();
            }
        }
    }
    fn found(&mut self, i: usize) {
        self.m.select(i, false, false);
        self.m.tab_mut().anchor = self.m.tab().focus.clone();
        self.m.reveal(i);
        self.lists();
    }
    fn tick(&mut self, id: usize) {
        match id {
            BLINK => {
                self.m.blink ^= true;
                if self.m.dialog.is_some() {
                    self.touch(Part::Over);
                } else {
                    [Part::Top, Part::Pane(0), Part::Pane(1)].into_iter().for_each(|p| self.touch(p));
                }
            }
            LATE => {
                self.timer(LATE, None);
                self.waits = [None; 2];
                [Part::Pane(0), Part::Pane(1)].into_iter().for_each(|p| self.touch(p));
            }
            TIP => {
                self.timer(TIP, None);
                if self.grab.is_none() && self.m.edit.is_none() {
                    if let Some(p) = self.m.hover.as_ref().and_then(|h| self.m.card_for(h)) {
                        // Shows as soon as there is something to tell.
                        self.works.peek(p.into(), self.m.saved.hidden);
                        return;
                    }
                    self.m.tip = self.m.hover.as_ref().and_then(|h| self.m.tip_for(h)).map(|s| (card::Tip::Words(s), self.mouse.0, self.mouse.1));
                    self.touch(Part::Over);
                }
            }
            FILM => {
                if let Some(p) = &self.player {
                    let (at, len) = p.time();
                    let now = Some((at, len, p.playing()));
                    if now != self.m.play {
                        // The speed holds only for what is open already.
                        if self.m.play.is_some_and(|p| p.1 == 0.0) {
                            p.set(self.m.saved.loud, self.m.saved.mute, self.m.saved.again, self.m.pace);
                        }
                        self.m.play = now;
                        self.touch(Part::View);
                        if self.m.big {
                            self.touch(Part::Over);
                        }
                    }
                }
            }
            JOBS => self.jobs_tick(),
            LOOK => {
                self.timer(LOOK, None);
                if let Some(e) = self.m.shown().filter(|_| self.m.saved.view || self.m.big || self.second.is_some()) {
                    self.works.info(&e);
                    if (self.m.big || self.second.is_some()) && is_media(&e.name) && self.player.is_none() {
                        self.film();
                    }
                }
            }
            AGAIN => {
                self.timer(AGAIN, None);
                self.hear();
            }
            _ => {}
        }
    }

    // ---- Files dropped on the window ----

    /// Files are held over something: a tab comes to the front, a branch opens, and near an edge it scrolls.
    fn hold(&mut self, h: Option<Hit>, x: f32, y: f32) {
        let part = self.part_of(x, y);
        let area = match part {
            Some(Part::Pane(n)) => self.m.body(n),
            Some(Part::Tree) => view::part_rect(&self.m, Part::Tree),
            _ => None,
        };
        if let Some(r) = area.filter(|r| y >= r.y && y < r.bottom()) {
            let by = if y < r.y + 24.0 {
                -view::ROW
            } else if y > r.bottom() - 24.0 {
                view::ROW
            } else {
                0.0
            };
            if by != 0.0 {
                if !self.moving() {
                    self.stepped = Instant::now();
                }
                match part {
                    Some(Part::Pane(n)) => {
                        let p = &mut self.m.panes[n];
                        p.tabs[p.active].scroll.to += by;
                    }
                    _ => self.m.tree_scroll.to += by,
                }
                self.m.clamp();
            }
        }
        let h = h.filter(|h| matches!(h, Hit::Tab(..) | Hit::Tree(_) | Hit::TreeArrow(_)));
        let since = match (&self.held, &h) {
            (Some((a, t)), Some(b)) if a == b => *t,
            _ => {
                self.held = h.map(|h| (h, Instant::now()));
                return;
            }
        };
        if since.elapsed() < Duration::from_millis(700) {
            return;
        }
        match h {
            Some(Hit::Tab(n, k)) if self.m.panes[n].active != k => self.show_tab(n, k),
            Some(Hit::Tree(i) | Hit::TreeArrow(i)) => {
                if let Some(p) = self.m.tree.get(i).filter(|r| r.kids && !r.open).map(|r| r.path.clone()) {
                    self.fold(TREE, vec![p], true, true);
                }
            }
            _ => return,
        }
        self.held = None;
    }
    fn drag(&mut self, x: f32, y: f32, paths: &[String], keys: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
        if !std::mem::replace(&mut self.m.carrying, true) {
            self.touch(Part::Over);
        }
        let h = self.hit(x, y);
        self.hold(h.clone(), x, y);
        let h = self.hit(x, y);
        // The empty end of the favourites takes folders.
        let to = match &h {
            Some(Hit::Shelf | Hit::Unshelve) => {
                let new = paths.iter().any(|p| !self.m.saved.shelf.contains(p));
                let mark = new.then_some(Hit::Shelf);
                if self.m.drop != mark {
                    self.m.drop = mark;
                    self.all();
                }
                return if new { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
            Some(Hit::FavBar) => {
                self.m.drop = None;
                return if paths.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_LINK };
            }
            Some(h) => self.m.target(h),
            None => None,
        };
        let mark = to.as_ref().map(|t| t.0.clone());
        if mark != self.m.drop {
            self.m.drop = mark;
            self.all();
        }
        let Some((_, dir)) = to else { return DROPEFFECT_NONE };
        let cut = moves(paths, &dir, keys);
        // Onto itself, or to where it is already.
        if paths.iter().any(|p| p.eq_ignore_ascii_case(&dir)) || (cut && paths.iter().all(|p| parent(p).eq_ignore_ascii_case(&dir))) {
            self.m.drop = None;
            return DROPEFFECT_NONE;
        }
        if cut {
            DROPEFFECT_MOVE
        } else {
            DROPEFFECT_COPY
        }
    }
    fn dropped(&mut self, x: f32, y: f32, paths: Vec<String>, keys: MODIFIERKEYS_FLAGS) {
        self.m.drop = None;
        self.m.carrying = false;
        self.all();
        let h = self.hit(x, y);
        if matches!(h, Some(Hit::Shelf | Hit::Unshelve)) {
            return self.shelve(paths);
        }
        self.unshelved = true;
        if h == Some(Hit::FavBar) {
            return self.favour(paths.into_iter().filter(|p| std::path::Path::new(p).is_dir()).collect());
        }
        if let Some((_, dir)) = h.and_then(|h| self.m.target(&h)) {
            let cut = moves(&paths, &dir, keys);
            self.put(paths, &dir, cut);
        }
    }
}
/// How big a picture is, its pixels, and where the pointer holds it.
type Hand = ((i32, i32), Vec<u8>, (i32, i32));
/// Another window of ours, in this folder.
fn new_window(dir: &str) {
    let _ = std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("--files").arg(if dir.is_empty() { "::" } else { dir }).spawn());
}
/// `%APPDATA%` and the like in a typed path. What is not known stays as it is.
fn expand(s: &str) -> String {
    let v: Vec<&str> = s.split('%').collect();
    let mut out = v[0].to_string();
    let mut k = 1;
    while k < v.len() {
        match std::env::var(v[k]) {
            Ok(x) if k + 1 < v.len() && !v[k].is_empty() => {
                out += &x;
                out += v[k + 1];
                k += 2;
            }
            _ => {
                out.push('%');
                out += v[k];
                k += 1;
            }
        }
    }
    out
}
/// Ctrl copies, Shift moves; otherwise files move on their own disk and are copied to another.
fn moves(paths: &[String], dir: &str, keys: MODIFIERKEYS_FLAGS) -> bool {
    if keys.contains(MK_CONTROL) {
        return false;
    }
    keys.contains(MK_SHIFT) || paths.iter().all(|p| disk::same_disk(p, dir))
}

#[implement(IDropTarget)]
struct Target {
    win: isize,
    files: RefCell<Vec<String>>,
    /// The button that carries them; it is up by the time of the drop.
    helper: Option<IDropTargetHelper>,
}
impl Target {
    fn at(&self, p: &POINTL) -> (f32, f32) {
        let mut q = POINT { x: p.x, y: p.y };
        unsafe {
            let _ = ScreenToClient(hwnd(self.win), &mut q);
            let k = GetDpiForWindow(hwnd(self.win)) as f32 / 96.0;
            (q.x as f32 / k, q.y as f32 / k)
        }
    }
    fn effect(&self, p: &POINTL, keys: MODIFIERKEYS_FLAGS, allowed: DROPEFFECT) -> DROPEFFECT {
        let f = self.files.borrow();
        if f.is_empty() {
            return DROPEFFECT_NONE;
        }
        let (x, y) = self.at(p);
        let e = with(|a| a.drag(x, y, &f, keys)).unwrap_or(DROPEFFECT_NONE);
        if allowed.0 & e.0 == 0 && e != DROPEFFECT_LINK {
            return DROPEFFECT(allowed.0 & DROPEFFECT_COPY.0);
        }
        e
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        *self.files.borrow_mut() = d.as_ref().filter(|d| disk::has_files(d)).map(|d| disk::files(d).0).unwrap_or_default();
        unsafe {
            let e = self.effect(pt, keys, *out);
            *out = e;
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, e);
            }
        }
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let e = self.effect(pt, keys, *out);
            *out = e;
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, e);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.files.borrow_mut().clear();
        if let Some(h) = &self.helper {
            let _ = unsafe { h.DragLeave() };
        }
        with(|a| {
            a.m.drop = None;
            a.m.carrying = false;
            a.all();
        });
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let e = self.effect(pt, keys, *out);
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, e);
            }
            // "Moved" would tell the other program to delete its files, but they are moved from here.
            *out = if e == DROPEFFECT_MOVE { DROPEFFECT_NONE } else { e };
            let v = std::mem::take(&mut *self.files.borrow_mut());
            let (x, y) = self.at(pt);
            if e != DROPEFFECT_NONE {
                // Where only copying is allowed, it is a copy.
                let keys = if e == DROPEFFECT_COPY { keys | MK_CONTROL } else { keys };
                with(|a| a.dropped(x, y, v, keys));
            } else {
                with(|a| {
                    a.m.drop = None;
                    a.m.carrying = false;
                    a.all();
                });
            }
        }
        Ok(())
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let point = |a: &App| ((l.0 & 0xffff) as i16 as f32 / a.scale, (l.0 >> 16 & 0xffff) as i16 as f32 / a.scale);
        let screen = |a: &App| {
            let mut p = POINT { x: (l.0 & 0xffff) as i16 as i32, y: (l.0 >> 16 & 0xffff) as i16 as i32 };
            let _ = ScreenToClient(h, &mut p);
            (p.x as f32 / a.scale, p.y as f32 / a.scale)
        };
        match m {
            WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR => {
                if let Some(r) = disk::menu_message(m, w, l) {
                    return if m == WM_MENUCHAR { r } else { LRESULT((m != WM_INITMENUPOPUP) as isize) };
                }
            }
            crate::win::WAKE => {
                if with(|a| a.hear()).is_none() {
                    // Somebody is in the middle of something; a moment later it is over.
                    SetTimer(Some(h), AGAIN, 20, None);
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                with(|a| a.tick(w.0));
                return LRESULT(0);
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(h), None);
                with(|a| a.paint());
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            // All of it is ours then.
            WM_NCCALCSIZE if covers() => return LRESULT(0),
            WM_NCHITTEST if covers() => return LRESULT(HTCLIENT as isize),
            WM_NCCALCSIZE if w.0 != 0 => {
                // The sides stay those of Windows, for pulling; the title is ours.
                let p = &mut *(l.0 as *mut NCCALCSIZE_PARAMS);
                let top = p.rgrc[0].top;
                DefWindowProcW(h, m, w, l);
                p.rgrc[0].top = top;
                if IsZoomed(h).as_bool() {
                    let d = GetDpiForWindow(h);
                    use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
                    p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, d) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, d);
                }
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let r = DefWindowProcW(h, m, w, l);
                if r.0 != HTCLIENT as isize {
                    return r;
                }
                let at = with(|a| {
                    let (x, y) = screen(a);
                    if y < 5.0 && !a.m.maximized {
                        return HTTOP;
                    }
                    match a.hit(x, y) {
                        Some(Hit::Caption) => HTCAPTION,
                        // Windows offers its layouts over this one.
                        Some(Hit::Maximize) => HTMAXBUTTON,
                        _ => HTCLIENT,
                    }
                });
                return LRESULT(at.unwrap_or(HTCLIENT) as isize);
            }
            WM_NCMOUSEMOVE => {
                with(|a| a.hover((w.0 == HTMAXBUTTON as usize).then_some(Hit::Maximize)));
            }
            WM_NCMOUSELEAVE => {
                with(|a| {
                    if a.m.hover == Some(Hit::Maximize) {
                        a.hover(None);
                    }
                });
            }
            WM_NCLBUTTONDOWN if w.0 == HTMAXBUTTON as usize => return LRESULT(0),
            WM_NCLBUTTONUP if w.0 == HTMAXBUTTON as usize => {
                let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                return LRESULT(0);
            }
            WM_NCLBUTTONDOWN => {
                with(|a| a.end(false));
            }
            WM_NCRBUTTONUP if w.0 == HTCAPTION as usize => {
                with(|a| {
                    let (x, y) = screen(a);
                    a.context(x, y);
                });
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                with(|a| {
                    let (x, y) = point(a);
                    a.moved(x, y);
                });
                return LRESULT(0);
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                with(|a| {
                    a.scrub(None, 0.0);
                    a.hover(None);
                });
                return LRESULT(0);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                with(|a| {
                    let (x, y) = point(a);
                    a.pressed(x, y, m == WM_LBUTTONDBLCLK);
                });
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                with(|a| {
                    let (x, y) = point(a);
                    a.released(x, y);
                });
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                with(|a| {
                    a.grab = None;
                    if a.m.band.take().is_some() | a.m.sweep.take().is_some() {
                        a.all();
                    }
                });
            }
            WM_MBUTTONDOWN => {
                with(|a| {
                    let (x, y) = point(a);
                    a.middle(x, y);
                });
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                with(|a| {
                    let (x, y) = point(a);
                    a.context(x, y);
                });
                return LRESULT(0);
            }
            WM_XBUTTONUP => {
                with(|a| {
                    let (x, y) = point(a);
                    if let Some(Part::Pane(n)) = a.part_of(x, y) {
                        a.m.active = n;
                    }
                    a.run(if w.0 >> 16 & 1 != 0 { Cmd::Back } else { Cmd::Forward });
                });
                return LRESULT(1);
            }
            // A wheel that tips, or two fingers.
            WM_MOUSEHWHEEL => {
                with(|a| {
                    let (x, y) = screen(a);
                    if a.m.dialog.is_none() && !a.m.big && a.part_of(x, y) == Some(Part::Tree) {
                        let by = (w.0 >> 16) as i16 as i32;
                        a.touched = a.fine.note(by);
                        a.m.tree_aside.to += by as f32 / 120.0 * view::ROW * 3.0;
                        if !a.moving() {
                            a.stepped = Instant::now();
                        }
                        a.m.clamp();
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                with(|a| {
                    let (x, y) = screen(a);
                    a.wheel(x, y, (w.0 >> 16) as i16 as i32);
                });
                return LRESULT(0);
            }
            WM_SETCURSOR if l.0 as u32 & 0xffff == HTCLIENT => {
                let c = with(|a| match (&a.grab, &a.m.hover) {
                    (Some(Grab::Split(Cmd::Closed)), _) | (None, Some(Hit::Split(Cmd::Closed))) => IDC_SIZENS,
                    (Some(Grab::Split(_) | Grab::Edge(..)), _) | (None, Some(Hit::Split(_) | Hit::Edge(..))) => IDC_SIZEWE,
                    (Some(Grab::Text(_)), _) | (None, Some(Hit::Text(_))) => IDC_IBEAM,
                    _ => IDC_ARROW,
                });
                if let Ok(c) = LoadCursorW(None, c.unwrap_or(IDC_ARROW)) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if with(|a| a.key(w.0 as u16)).unwrap_or(true) {
                    return LRESULT(0);
                }
            }
            // Windows may take Ctrl+Shift+0 for changing the language, and lets only its end through.
            WM_KEYUP if w.0 == VK_0.0 as usize => {
                with(|a| {
                    if !std::mem::take(&mut a.nought) && a.mods() == C | S && a.m.edit.is_none() && a.m.dialog.is_none() {
                        a.run(Cmd::Label(0));
                    }
                });
                return LRESULT(0);
            }
            WM_CHAR => {
                with(|a| a.char(w.0 as u16));
                return LRESULT(0);
            }
            // Alt with a key of ours would beep.
            WM_SYSCHAR if w.0 != ' ' as usize => return LRESULT(0),
            WM_ACTIVATE => {
                with(|a| {
                    a.m.focused = w.0 & 0xffff != WA_INACTIVE as usize;
                    // Nobody wants it over the program they have gone to.
                    if !a.m.focused && a.m.cover {
                        a.look_at(false);
                    }
                    if a.m.focused {
                        a.restyle();
                        a.m.notes = more::read_notes();
                        a.m.faces = more::read_faces();
                        let l = more::read_labels();
                        if l != a.m.labels {
                            a.m.labels = l;
                            a.m.rebuild_all();
                        }
                        if let Some(s) = read() {
                            a.m.saved.favourites = s.favourites;
                            // Chosen in another window.
                            if (s.folders, s.contrast) != (a.m.saved.folders, a.m.saved.contrast) {
                                (a.m.saved.folders, a.m.saved.contrast) = (s.folders, s.contrast);
                                a.all();
                            }
                        }
                    } else {
                        a.hush();
                    }
                    a.lists();
                });
            }
            WM_SETTINGCHANGE | RESTYLE => {
                with(|a| a.restyle());
            }
            WM_EXITSIZEMOVE => {
                with(|a| a.far_again());
            }
            WM_COPYDATA => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                return LRESULT(one::hear(h, c) as isize);
            }
            JOIN => {
                one::join(h, HWND(w.0 as _));
                return LRESULT(0);
            }
            ALONE => {
                with(|a| a.show_far(false));
                return LRESULT(0);
            }
            WM_DISPLAYCHANGE => {
                with(|a| {
                    a.far_again();
                    a.gfx.recover();
                    a.all();
                });
            }
            WM_DEVICECHANGE => {
                with(|a| a.works.drives());
            }
            WM_SIZE => {
                if w.0 as u32 != SIZE_MINIMIZED {
                    with(|a| a.resized((l.0 & 0xffff) as i32, (l.0 >> 16 & 0xffff) as i32));
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                with(|a| a.scale = (w.0 & 0xffff) as f32 / 96.0);
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let i = &mut *(l.0 as *mut MINMAXINFO);
                let k = GetDpiForWindow(h) as f32 / 96.0;
                i.ptMinTrackSize = POINT { x: (560.0 * k) as i32, y: (380.0 * k) as i32 };
                return LRESULT(0);
            }
            WM_SYSCOMMAND if w.0 & 0xfff0 == SC_MINIMIZE as usize => {
                minimize(h);
                return LRESULT(0);
            }
            WM_CLOSE => {
                // It is kept where it was before.
                cover(h, false);
                let busy = with(|a| {
                    a.keep_place();
                    let open: Vec<String> = a.m.panes.iter().take(1 + a.m.saved.dual as usize).flat_map(|p| p.tabs.iter().map(|t| t.path.clone())).collect();
                    open.iter().rev().for_each(|p| a.m.note_shut(p));
                    a.save();
                    a.second = None;
                    a.stop_film();
                    // Files on their way arrive first.
                    a.closing = a.m.busy > 0;
                    a.resume_all();
                    a.closing
                });
                if busy == Some(true) {
                    let _ = ShowWindow(h, SW_HIDE);
                    return LRESULT(0);
                }
                let _ = RevokeDragDrop(h);
                nestle(h);
                let _ = DestroyWindow(h);
                return LRESULT(0);
            }
            WM_ENDSESSION if w.0 != 0 => {
                with(|a| {
                    a.keep_place();
                    a.save();
                });
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w, l)
    }
}
impl App {
    fn keep_place(&mut self) {
        unsafe {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(hwnd(self.win), &mut p).is_ok() {
                let r = p.rcNormalPosition;
                self.m.saved.place = Some([r.left, r.top, r.right - r.left, r.bottom - r.top]);
                self.m.saved.maximized = IsZoomed(hwnd(self.win)).as_bool();
            }
        }
    }
}

/// Open the window, at this folder or where it was the last time. Returns when it is closed.
pub fn run(path: &str) -> Result<()> {
    unsafe {
        OleInitialize(None)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        // Its own button on the taskbar, apart from the shell.
        let _ = SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(crate::icons::FILES));
        speak();
        let mut saved = read().unwrap_or_default();
        // One after another: several that start at once would not see each other.
        let turn = one::Turn::take();
        if saved.single && one::hand_over(path) {
            return Ok(());
        }
        if saved.favourites.is_none() {
            let base = std::env::var("APPDATA").unwrap_or_default();
            let xml = std::fs::read_to_string(std::path::Path::new(&base).join(r"GPSoftware\Directory Opus\ConfigFiles\favorites.ofv"));
            saved.favourites = Some(xml.map(|x| files::opus(&x)).unwrap_or_default());
        }
        let homes = smooth_platform::apps::personal_dirs();
        if Model::settle_in(&mut saved, &homes) {
            write(&saved);
        }
        if !path.is_empty() {
            // `::` is the computer itself.
            let p = if path == "::" { String::new() } else { tidy(path) };
            saved.tabs[0] = vec![SavedTab { path: p, ..Default::default() }];
            saved.active[0] = 0;
            // Beside the window that is open, not on top of it.
            if let Some(p) = &mut saved.place {
                (p[0], p[1]) = (p[0] + 32, p[1] + 32);
            }
            saved.maximized = false;
        }
        let hi = GetModuleHandleW(None)?;
        let icon = LoadIconW(Some(hi.into()), PCWSTR(1 as _)).unwrap_or_default();
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, hIcon: icon, ..Default::default() };
        if RegisterClassW(&wc) == 0 {
            return Err(Error::from_thread());
        }
        // A place on a screen that is gone is no place.
        let place = saved.place.filter(|p| util::monitors().iter().any(|m| p[0] + p[2] > m.x + 80 && p[0] < m.x + m.w - 80 && p[1] >= m.y - 10 && p[1] < m.y + m.h - 80));
        let [x, y, w, h] = place.unwrap_or_else(|| {
            let m = util::monitors().into_iter().find(|m| m.primary);
            let (mx, my, mw, mh, k) = m.map_or((0, 0, 1600, 900, 1.0), |m| (m.x, m.y, m.w, m.h, m.scale));
            let (w, h) = (((1500.0 * k) as i32).min(mw * 9 / 10), ((880.0 * k) as i32).min(mh * 8 / 10));
            [mx + (mw - w) / 2, my + (mh - h) / 2, w, h]
        });
        let win = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, CLASS, w!("Shelly Files"), WS_OVERLAPPEDWINDOW, x, y, w, h, None, None, Some(hi.into()), None)?;
        // For the dock, which would take it for the shell: the program is the same.
        let _ = smooth_platform::wins::sign(id(win), crate::icons::FILES);
        let scale = GetDpiForWindow(win) as f32 / 96.0;

        let gfx = Gfx::new(true)?;
        let c = &gfx.compositor;
        let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(win, false)?;
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let back = c.CreateSpriteVisual()?;
        root.Children()?.InsertAtTop(&back)?;
        let mut layers = vec![];
        for _ in PARTS {
            let l = gfx.layer()?;
            root.Children()?.InsertAtTop(&l.visual)?;
            layers.push(l);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let works = Works::new(Link { tx, win: id(win) })?;
        let maximized = saved.maximized;
        let known = saved.clone();
        let parts = [saved.tree, saved.dual, saved.view];
        let mut app = App {
            m: Model::new(saved, look()),
            win: id(win),
            scale,
            gfx: gfx.clone(),
            _target: target,
            back,
            layers: layers.try_into().map_err(|_| Error::empty())?,
            dirty: [true; 7],
            spots: Default::default(),
            rx,
            works,
            listing: HashSet::new(),
            again: HashSet::new(),
            watched: vec![],
            later: vec![],
            nought: false,
            grab: None,
            mouse: (0.0, 0.0),
            unshelved: false,
            player: None,
            film: None,
            looked: None,
            name_next: false,
            tree_to: None,
            typed: Instant::now(),
            stepped: Instant::now(),
            fine: Default::default(),
            touched: false,
            rolling: false,
            high: 0,
            closing: false,
            look: String::new(),
            icons: [None; 2],
            worn: vec![],
            closed: vec![],
            twice: None,
            held: None,
            tabbed: None,
            plans: vec![],
            known,
            sync_next: false,
            parts,
            pace: pace(),
            lay: Default::default(),
            waits: [None; 2],
            above: false,
            hot: [false; 7],
            field: None,
            sized: (0.0, 0.0),
            second: None,
        };
        app.m.labels = more::read_labels();
        app.m.notes = more::read_notes();
        app.m.faces = more::read_faces();
        app.m.homes = homes;
        app.restyle();
        app.shelved();
        app.works.drives();
        for n in 0..if app.m.saved.dual { 2 } else { 1 } {
            let p = app.m.panes[n].tab().path.clone();
            app.go(n, &p, false);
        }
        if !app.m.saved.guided {
            app.guide(0, false);
        }
        APP.set(Some(app));
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win: id(win), files: Default::default(), helper }.into();
        let _ = RegisterDragDrop(win, &t);
        let _ = SetWindowPos(win, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        // `SMOOTH_TEST`: seen, but without taking the keyboard from whoever is typing.
        let quiet = std::env::var_os("SMOOTH_TEST").is_some();
        let _ = ShowWindow(
            win,
            if quiet {
                SW_SHOWNOACTIVATE
            } else if maximized {
                SW_SHOWMAXIMIZED
            } else {
                SW_SHOW
            },
        );
        // Only now others can find it.
        drop(turn);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        // Before the compositor and the clipboard go away.
        APP.set(None);
        OleUninitialize();
        Ok(())
    }
}

/// The settings were saved: the look may be another one now.
const RESTYLE: u32 = WM_APP + 40;
/// The other screen was clicked.
pub const ALONE: u32 = WM_APP + 41;
/// From now on there is one window, `w`. The others give it their tabs and close.
const JOIN: u32 = WM_APP + 42;

fn tell_all(m: u32) {
    unsafe {
        let mut h = HWND::default();
        while let Ok(n) = FindWindowExW(None, Some(h), CLASS, None) {
            let _ = PostMessageW(Some(n), m, WPARAM(0), LPARAM(0));
            h = n;
        }
    }
}
/// Have every window of the file manager take the colours from the settings again.
pub fn restyle_all() {
    tell_all(RESTYLE);
}
/// Win+E: the window that is open comes to the front; if it is there already, one more opens.
pub fn summon() {
    let h = one::window().unwrap_or_default();
    if h.is_invalid() || smooth_platform::wins::foreground() == id(h) {
        let _ = std::env::current_exe().and_then(|e| std::process::Command::new(e).arg("--files").spawn());
    } else {
        smooth_platform::wins::activate(id(h));
    }
}
/// Ask every window of the file manager to close, for a new version of this program.
pub fn close_all() {
    tell_all(WM_CLOSE);
}
