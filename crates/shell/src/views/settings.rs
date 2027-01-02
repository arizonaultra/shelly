//! Settings. Each page is a list of rows; every change applies at once.
use super::bar::{limit, utc};
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::*;
use smooth_core::i18n::{plural, tr};
use smooth_core::release::Version;
use smooth_core::usage::seats;
use smooth_core::{rect, Rect};
use std::rc::Rc;

pub const W: f32 = 880.0;
pub const H: f32 = 620.0;
const NAV: f32 = 216.0;
const ROW_PAD: f32 = 16.0;
const ROW_RADIUS: f32 = 14.0;

fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Bar => (g::APPS, tr("Bar")),
        Page::Home => (g::HOME, tr("Home panel")),
        Page::Search => (g::SEARCH, tr("Start and search")),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Ai => (g::BOLT, tr("AI limits")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::About => (g::INFO, tr("About")),
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut top = nav.cut_top(46.0);
    top.cut_left(8.0);
    mark(ui, top.cut_left(22.0).center(20.0, 20.0));
    top.cut_left(10.0);
    ui.text(smooth_core::APP, top, 15.0, 600, c.text);
    nav.cut_top(6.0);
    for x in Page::ALL {
        let r = nav.cut_top(40.0).inset(0.0, 1.5);
        let on = x == p;
        let (gl, name) = page(x);
        if on {
            ui.out.ring = Some((r, 12.0));
        }
        ui.spot(r, name, 12.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
        let mut q = r.inset(11.0, 0.0);
        ui.p.icon(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
        q.cut_left(11.0);
        ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
        if x == Page::About && ui.st.update.newer().is_some() {
            ui.p.circle(r.right() - 14.0, r.cy(), 3.5, c.accent);
        }
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut a = a.inset(26.0, 16.0);
    let mut head = a.cut_top(42.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.text(page(p).1, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    // Measure the page by laying it out without painting.
    let h = {
        let mut l = List { ui, a: rect(0.0, 0.0, a.w, 1e5), dry: true };
        rows(&mut l, p);
        1e5 - l.a.h
    };
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    rows(&mut List { ui, a, dry: false }, p);
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    fn section(&mut self, s: &str) {
        self.a.cut_top(8.0);
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// Inline controls use the padded content area. A switch uses the entire card.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.card(title, sub, ctl).map(|r| r.inset(ROW_PAD, 0.0))
    }
    fn card(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.tall(title, sub, ctl, if sub.is_empty() { 50.0 } else { 62.0 })
    }
    fn tall(&mut self, title: &str, sub: &str, ctl: f32, h: f32) -> Option<Rect> {
        let r = self.a.cut_top(h).inset(0.0, 3.0);
        if self.dry {
            return None;
        }
        let c = self.ui.c;
        self.ui.p.fill(r, ROW_RADIUS, c.card);
        let q = r.inset(ROW_PAD, 0.0);
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 9.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 29.0, w, 18.0), 12.0, 400, c.faint);
        }
        Some(r)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(r) = self.card(title, sub, 44.0) {
            self.ui.toggle(r, ROW_PAD, ROW_RADIUS, on, title, act);
        }
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        let w = items.iter().map(|i| self.ui.p.measure(i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * if sub.is_empty() { 0.82 } else { 0.62 });
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let v: Vec<_> = items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect();
        let from = self.ui.out.spots.len();
        self.ui.segments(r, &v);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Ai => tr("AI limits"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
        Island::Mark => tr("App in front"),
        Island::Tasks => tr("Open apps"),
    }
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.section(tr("Basics"));
            l.pick(tr("Language"), "", picks!(cfg.general.language, general.language; tr("Automatic") => Lang::Auto, "English" => Lang::En, "Polski" => Lang::Pl, "Русский" => Lang::Ru));
            l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            l.pick(tr("Size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, "24 h" => Clock::H24, "12 h" => Clock::H12));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Step aside for games"), tr("Hides everything and lets go of the keyboard while a game is full screen"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
            l.section(tr("Windows and screen"));
            l.toggle(tr("Places for windows"), tr("Drag a window to the top of the screen and drop it on one of them"), cfg.tools.zones, |c| c.tools.zones ^= true);
            if cfg.tools.zones {
                l.field(tr("Ways to divide the screen"), tr("Columns: 70/30; with rows: 60/40(50+50)"), Field::Zones, smooth_core::zones::USUAL);
            }
            l.pick(tr("Rest screen"), tr("Clock, music and weather when nobody is there; not during films"), picks!(cfg.tools.rest, tools.rest; tr("Off") => 0, "5" => 5, "10" => 10, "20" => 20));
            if cfg.tools.rest > 0 {
                l.toggle(tr("Landscape below the clock"), tr("Hardly brighter than black, by the weather and the time of day"), cfg.tools.land, |c| c.tools.land ^= true);
                if cfg.tools.land {
                    use smooth_core::config::Vista;
                    let v = picks!(cfg.tools.vista, tools.vista; tr("Forest") => Vista::Forest, tr("City") => Vista::City, tr("Mountains") => Vista::Mountains, tr("Sea") => Vista::Sea, tr("Village") => Vista::Village, tr("Random") => Vista::Any);
                    l.pick(tr("Landscape"), "", v);
                    l.toggle(tr("It moves"), "", cfg.tools.alive, |c| c.tools.alive ^= true);
                }
            }
            l.toggle(tr("Spare an OLED screen"), tr("The clock wanders and gets darker, and the bar moves by a pixel or two now and then"), cfg.tools.spare, |c| c.tools.spare ^= true);
            l.toggle(tr("Sound in recordings"), "", cfg.tools.sound, |c| c.tools.sound ^= true);
            l.section(tr("Downloads"));
            l.toggle(tr("Sort new downloads"), tr("Each goes to its folder by itself; what is there already stays"), cfg.tools.sort, |c| c.tools.sort ^= true);
            if cfg.tools.sort {
                for (kind, name) in [("audio", tr("Music and sound")), ("video", tr("Films")), ("image", tr("Pictures")), ("document", tr("Documents")), ("archive", tr("Archives"))] {
                    match cfg.tools.sorts.iter().find(|s| s.0 == kind) {
                        Some((_, to)) => l.button(name, to, tr("Remove"), Act::Set(Rc::new(move |c| c.tools.sorts.retain(|s| s.0 != kind)))),
                        None => l.button(name, tr("Stays in Downloads"), tr("Choose a folder"), Act::SortFolder(kind)),
                    }
                }
                l.field(tr("Rules of your own"), tr("By the end of the name or a word in it; they come first"), Field::Sorting, r".aep .prproj = D:\Projects");
            }
        }
        Page::Look => {
            dresses(l);
            l.section(tr("Glass"));
            l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            l.pick(
                tr("Background"),
                tr("Live blurs what is behind; wallpaper costs less"),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            if let Some(q) = l.row(tr("Density"), tr("From clear to nearly solid"), 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, None, tr("Density"), Slide::Tint);
            }
            coat(l);
            accent(l);
            l.pick(
                tr("Night colours"),
                tr("Warmer and darker until 7:00"),
                picks!(cfg.look.night, look.night; tr("In the evening") => Night::Evening, tr("Off") => Night::Off, tr("Always") => Night::Always),
            );
            if cfg.look.night == Night::Evening {
                l.pick(tr("The evening begins at"), "", picks!(cfg.look.night_from, look.night_from; "19" => 19, "20" => 20, "21" => 21, "22" => 22, "23" => 23));
            }
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            l.section(tr("Motion"));
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            l.toggle(tr("Light from the music"), tr("A soft glow around it on the bar, in the colour of the cover"), cfg.look.album_glow, |c| c.look.album_glow ^= true);
            l.toggle(tr("Cover as a record"), tr("It turns while the music plays"), cfg.look.vinyl, |c| c.look.vinyl ^= true);
            l.toggle(tr("Line around the window in front"), tr("Thin, in the accent colour"), cfg.look.edge, |c| c.look.edge ^= true);
            l.section(tr("Little effects"));
            l.toggle(tr("Panels flow into each other"), tr("One turns into the next instead of closing"), cfg.look.fx.flow, |c| c.look.fx.flow ^= true);
            l.toggle(tr("Glass shines at the pointer"), "", cfg.look.fx.gleam, |c| c.look.fx.gleam ^= true);
            l.toggle(tr("Figures turn over"), tr("In the clock, the timer and the volume"), cfg.look.fx.roll, |c| c.look.fx.roll ^= true);
            l.toggle(tr("Buttons give way"), "", cfg.look.fx.press, |c| c.look.fx.press ^= true);
            l.toggle(tr("New colours spread from the click"), "", cfg.look.fx.tide, |c| c.look.fx.tide ^= true);
            l.toggle(tr("Greeting at the start"), tr("The bar puts itself together"), cfg.look.fx.hello, |c| c.look.fx.hello ^= true);
            l.toggle(tr("The weather on the bar"), tr("Rain, snow or clouds behind the degrees, as it is outside"), cfg.look.fx.fall, |c| c.look.fx.fall ^= true);
            l.toggle(tr("Progress around the pill"), tr("A faint line for copies, the timer and screen recording"), cfg.look.fx.thread, |c| c.look.fx.thread ^= true);
            l.toggle(tr("Icons hop while a program starts"), "", cfg.look.fx.bounce, |c| c.look.fx.bounce ^= true);
            l.toggle(tr("Shelly Files goes into its icon"), tr("When a window closes or gets out of the way"), cfg.look.fx.nest, |c| c.look.fx.nest ^= true);
            l.toggle(tr("Glass in the light of the day"), tr("A little warmer at sunset, a little cooler at noon"), cfg.look.fx.sun, |c| c.look.fx.sun ^= true);
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar => {
            l.section(tr("Position"));
            let mac = cfg.bar.shape == Shape::Mac;
            let mut shapes = picks!(cfg.bar.shape, bar.shape; tr("Islands") => Shape::Islands, tr("Strip") => Shape::Strip, tr("Full width") => Shape::Full).to_vec();
            // Like there, the bar starts at the top.
            let like: Change = Rc::new(|c: &mut Config| {
                if c.bar.shape != Shape::Mac {
                    (c.bar.shape, c.bar.edge) = (Shape::Mac, Edge::Top);
                }
            });
            shapes.push((tr("Like macOS"), mac, like));
            l.pick(tr("Shape"), tr("Pieces, one strip, or a bar and a dock"), &shapes);
            let sub = if mac { tr("Of the bar; the dock is always at the bottom") } else { "" };
            l.pick(tr("Place on the screen"), sub, picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
            l.toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
            l.pick(
                if cfg.bar.shape == Shape::Mac { tr("Hide the dock") } else { tr("Hide by itself") },
                tr("Touch the edge to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            if cfg.bar.shape == Shape::Mac && cfg.bar.edge == Edge::Bottom && cfg.bar.hide != Hide::Never {
                l.pick(
                    tr("How the dock comes"),
                    tr("What the small icons on the bar do"),
                    picks!(cfg.bar.arrive, bar.arrive; tr("Icons fly one by one") => Arrive::Fly, tr("From below") => Arrive::Drop),
                );
            }
            if cfg.bar.hide == Hide::Never || cfg.bar.shape == Shape::Mac {
                l.toggle(tr("Keep space for the bar"), tr("Maximised windows do not go under it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true);
            }
            match cfg.bar.hide {
                Hide::Never => {}
                Hide::Covered => l.note(tr("The bar leaves while a window reaches it. The pill still comes out for notifications, codes and the volume.")),
                Hide::Always => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section(tr("Islands"));
            l.note(tr("Drag islands along the bar to arrange them."));
            for i in Island::ALL.iter().copied().filter(|i| !i.fixed()) {
                let on = cfg.bar.order.contains(&i);
                l.switch(island_name(i), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != i) } else { c.bar.order.push(i) })));
            }
            l.section(tr("Apps"));
            if cfg.bar.shape == Shape::Mac || cfg.bar.shape == Shape::Islands {
                l.toggle(tr("Backing under the apps"), tr("Without it only the icons are left"), cfg.bar.backing, |c| c.bar.backing ^= true);
            }
            l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Home => {
            l.section(tr("What the pill opens"));
            l.toggle(tr("Music"), "", cfg.home.media, |c| c.home.media ^= true);
            l.toggle(tr("Timer and focus"), "", cfg.home.timer, |c| c.home.timer ^= true);
            l.toggle(tr("Stash"), tr("Remembers what you copied"), cfg.home.stash, |c| c.home.stash ^= true);
            l.toggle(tr("To do"), "", cfg.home.todo, |c| c.home.todo ^= true);
            l.toggle(tr("Notifications"), "", cfg.home.notifications, |c| c.home.notifications ^= true);
            l.toggle(tr("Calendar"), "", cfg.home.calendar, |c| c.home.calendar ^= true);
            l.section(tr("Focus"));
            l.pick(tr("Length"), "", picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Search => {
            l.section(tr("Search"));
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.section(tr("Start"));
            l.toggle(tr("Recent files and folders"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Columns at the sides"), tr("Your folders on the left, tools on the right"), cfg.search.sides, |c| c.search.sides ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Good to know"));
            l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
        }
        Page::Alerts => {
            l.section(tr("Notifications"));
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            l.toggle(tr("Show in the pill"), "", cfg.alerts.in_pill, |c| c.alerts.in_pill ^= true);
            l.pick(tr("For how long"), "", picks!(cfg.alerts.seconds, alerts.seconds; &format!("4 {}", smooth_core::i18n::unit("s")) => 4, &format!("6 {}", smooth_core::i18n::unit("s")) => 6, &format!("10 {}", smooth_core::i18n::unit("s")) => 10, &format!("20 {}", smooth_core::i18n::unit("s")) => 20));
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            l.toggle(tr("Screenshots"), tr("They wait in the pill for a moment: click to draw on them, or drag them where you need them"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
            l.toggle(tr("Sounds"), tr("Quiet ones for screenshots, long copies and timers"), cfg.alerts.sounds, |c| c.alerts.sounds ^= true);
            l.pick(tr("Remind me of breaks"), tr("Not during films, games and renders"), picks!(cfg.alerts.breaks, alerts.breaks; tr("Off") => 0, &format!("45 {}", smooth_core::i18n::unit("min")) => 45, &format!("60 {}", smooth_core::i18n::unit("min")) => 60, &format!("90 {}", smooth_core::i18n::unit("min")) => 90));
            l.section(tr("Finished renders"));
            for p in &cfg.alerts.renders {
                let k = p.clone();
                l.button(p, tr("Films in the RENDER folders in there"), tr("Remove"), Act::Set(Rc::new(move |c| c.alerts.renders.retain(|x| *x != k))));
            }
            l.button(tr("Tell when a render is ready"), tr("Choose a folder with your projects"), tr("Add a folder"), Act::RenderFolder);
            l.section("T3 Code");
            l.pick(
                tr("Agents"),
                if st.found.t3.is_some() { tr("The pill tells, a click opens the thread") } else { tr("T3 Code is not on this computer") },
                picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
            );
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Keys => {
            l.section(tr("Taken over from Windows"));
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+B, Win+S"), cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle("Alt+Tab", tr("Live window switcher; type to filter, Del closes"), cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            if cfg.general.alt_tab {
                l.toggle(tr("Keep windows side by side together"), tr("Alt+Tab brings back all that share the screen"), cfg.general.alt_tab_sides, |c| c.general.alt_tab_sides ^= true);
            }
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(
                "Win+V",
                if cfg.feeds.clipboard { tr("What you copied, with pictures and a search") } else { tr("Needs “Remember what I copy”, under Privacy") },
                cfg.general.clips_key,
                |c| c.general.clips_key ^= true,
            );
            l.toggle("Win+`", tr("A small player; ` is the key below Esc"), cfg.general.player_key, |c| c.general.player_key ^= true);
            l.toggle("Ctrl+Win", tr("The home panel: press both and let go"), cfg.general.home_key, |c| c.general.home_key ^= true);
            l.toggle("Win+E", tr("Shelly Files, also for folders that other programs open"), cfg.general.files_key, |c| c.general.files_key ^= true);
            l.toggle("Win+Ctrl+T", tr("Keeps a window on top; with Shift it becomes see-through"), cfg.general.top_key, |c| c.general.top_key ^= true);
            l.toggle(tr("Win+Shift+letter"), tr("The tiles of Quick settings; point at one to see its letter"), cfg.general.tile_keys, |c| c.general.tile_keys ^= true);
            l.toggle(tr("Hold Win for a list of keys"), tr("It stays for as long as the key is held"), cfg.general.hint_key, |c| c.general.hint_key ^= true);
            l.toggle("Ctrl+Alt+Esc", tr("Ends a program that got stuck, also in a game; it asks first"), cfg.general.stuck_key, |c| c.general.stuck_key ^= true);
            l.toggle(tr("Window layouts"), tr("Win+Ctrl+1–9 remembers where windows are, Win+Alt+1–9 brings them back"), cfg.general.layout_keys, |c| c.general.layout_keys ^= true);
            for (n, v) in &st.layouts {
                let mut names: Vec<&str> = v.iter().map(|k| k.name.as_str()).collect();
                names.dedup();
                l.button(&format!("{} {}", tr("Layout"), n + 1), &names.join(", "), tr("Remove"), Act::LayoutDelete(*n));
            }
            l.section(tr("All shortcuts"));
            for (k, t) in [
                ("Win", tr("Start and search")),
                ("Win + 1…9", tr("Open or switch to an app on the bar")),
                ("Win + Shift + 1…9", tr("New window of that app")),
                ("Win + A", tr("Quick settings")),
                ("Win + B", tr("Apps in the background")),
                ("Win + V", tr("What you copied")),
                ("Win + `", tr("Player")),
                ("Ctrl + Win", tr("Home panel")),
                ("Win + E", "Shelly Files"),
                ("Win + Ctrl + T", tr("Window on top of others")),
                ("Win + Ctrl + Shift + T", tr("See-through window")),
                ("Win + Ctrl + 1…9", tr("Remember where windows are")),
                ("Win + Alt + 1…9", tr("Bring windows back")),
                ("Alt + Tab", tr("Switch windows")),
                ("Ctrl + ↵", tr("Open a result as administrator")),
                ("Esc", tr("Close")),
            ] {
                if let Some(q) = l.row(t, "", 190.0) {
                    let w = l.ui.p.measure(k, 12.5, 600) + 20.0;
                    let r = rect(q.right() - w, q.cy() - 13.0, w, 26.0);
                    l.ui.p.fill(r, 8.0, l.ui.c.track);
                    l.ui.center(k, r, 12.5, 600, l.ui.c.dim);
                }
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Ai => {
            l.section(tr("Where the numbers come from"));
            match st.found.t3 {
                Some(n) => {
                    let sub = format!("{} {}", tr("Found:"), plural(n as u64, "account with limits", "accounts with limits", ["konto z limitami", "konta z limitami", "kont z limitami"]));
                    l.toggle("T3 Code", &sub, cfg.ai.t3, |c| c.ai.t3 ^= true)
                }
                None => {
                    l.row("T3 Code", tr("Not on this PC. It knows the limits of all accounts you use in it"), 0.0);
                }
            }
            if st.claude_ready {
                l.row("Claude Code", tr("Connected: limits update while you use it"), 0.0);
            } else {
                l.button("Claude Code", tr("Reads your limits from its status line, never your account"), tr("Connect"), Act::ClaudeSetup);
            }
            l.toggle("Codex", tr("Reads what it writes down on this PC"), cfg.ai.codex, |c| c.ai.codex ^= true);
            for (i, s) in cfg.ai.sources.iter().enumerate() {
                let name = if s.starts_with("https://") { short_url(s) } else { smooth_platform::util::file_stem(s) };
                let sub = match st.found.own.get(i) {
                    Some(0) => tr("No limits in there").to_string(),
                    Some(n) => plural(*n as u64, "account with limits", "accounts with limits", ["konto z limitami", "konta z limitami", "kont z limitami"]),
                    None => String::new(),
                };
                let gone = s.clone();
                l.button(&name, &sub, tr("Remove"), Act::Set(Rc::new(move |c| c.ai.sources.retain(|x| *x != gone))));
            }
            l.field(tr("Something else"), tr("A JSON file or an https:// address"), Field::Limits, "C:\\…\\limits.json");
            l.button(tr("Example of such a file"), tr("Any program or script can write one"), tr("Copy"), Act::Copy(EXAMPLE.into()));
            if !st.accounts.is_empty() {
                l.section(tr("Accounts"));
                for (p, seat) in st.accounts.iter().zip(seats(&cfg.ai, &st.accounts)) {
                    let used = p.main(cfg.ai.number, utc(st)).map_or(String::new(), |w| limit(&cfg.ai, w.used));
                    let sub = if p.maker == p.name { used } else { format!("{}, {used}", p.maker) };
                    let to = |s: Seat| -> Change {
                        let id = p.id.clone();
                        Rc::new(move |c: &mut Config| {
                            c.ai.accounts.insert(id.clone(), s);
                        })
                    };
                    l.pick(&p.name, &sub, &[(tr("On the bar"), Seat::Bar), (tr("In the panel"), Seat::Panel), (tr("Hidden"), Seat::Hidden)].map(|(n, s)| (n, seat == s, to(s))));
                }
            }
            l.section(tr("On the bar"));
            l.pick(
                tr("How much to show"),
                tr("A click always shows everything"),
                picks!(cfg.ai.detail, ai.detail; tr("Only rings") => Detail::Rings, tr("Numbers") => Detail::Numbers, tr("Names too") => Detail::Names),
            );
            l.pick(tr("Numbers and rings show"), "", picks!(cfg.ai.count, ai.count; tr("What is left") => Count::Left, tr("What is used") => Count::Used));
            l.pick(tr("Which limit"), "", picks!(cfg.ai.number, ai.number; tr("The most used") => Number::Fullest, tr("Session") => Number::Session, tr("Week") => Number::Week));
            let on = cfg.bar.order.contains(&Island::Ai);
            l.switch(tr("Show this island"), "", on, Act::Set(Rc::new(move |c| if on { c.bar.order.retain(|x| *x != Island::Ai) } else { c.bar.order.push(Island::Ai) })));
            l.section(tr("Notifications"));
            l.toggle(tr("Tell me about my limits"), tr("When one is nearly used up, and when it is back"), cfg.ai.warn, |c| c.ai.warn ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None))),
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                l.button(
                    &short_url(u),
                    tr("Refreshes every half hour"),
                    tr("Remove"),
                    Act::Set(Rc::new(move |c| {
                        if i < c.feeds.calendars.len() {
                            c.feeds.calendars.remove(i);
                        }
                    })),
                );
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("There is no account and no tracking. Notes, codes, clipboard and screen time live in one folder on this PC and are never sent anywhere."));
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            l.section(tr("What goes online"));
            l.note(tr("GitHub is asked for new versions, unless you switch that off. The rest only if you switch it on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser."));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
        }
        Page::About => {
            l.section(smooth_core::APP);
            l.button(tr("Guide"), tr("Shows what is where"), tr("Show"), Act::Open(What::Tour(0)));
            l.row(&format!("{} {}", tr("Version"), Version::own()), tr("Made from Smooth by fursonek"), 0.0);
            l.toggle(tr("Update by itself"), tr("New versions come from GitHub and are installed once you take a break"), cfg.general.updates, |c| c.general.updates ^= true);
            let u = &st.update;
            let sub = match (&u.stage, u.newer()) {
                (Stage::Looking, _) => tr("Looking for a new version…").to_string(),
                (Stage::Failed(e), _) => e.clone(),
                (_, Some(r)) => format!("{} {}", smooth_core::APP, r.version),
                (_, None) if u.looked.is_some() => tr("This is the newest version").into(),
                _ => String::new(),
            };
            match u.newer() {
                Some(_) => l.button(tr("Updates"), &sub, tr("Update now"), Act::Update),
                None => l.button(tr("Updates"), &sub, tr("Look now"), Act::LookForUpdate),
            }
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
        }
    }
}

/// Limits from anywhere, in the format of `usage::own`.
const EXAMPLE: &str = r#"{"name": "Budget", "windows": [{"label": "Tokens", "used": 40, "of": 200, "resets_at": "2027-02-01", "minutes": 43200}]}"#;

/// Ready looks, and the one from before.
fn dresses(l: &mut List) {
    let st = l.ui.st;
    let mut all = Dress::ready().into_iter().map(|(n, d)| (l_name(n), d)).collect::<Vec<_>>();
    all.extend(st.cfg.look.mine.clone().map(|d| (tr("Mine"), d)));
    l.section(tr("Ready looks"));
    let now = st.cfg.dress();
    for row in all.chunks(4) {
        let r = l.a.cut_top(104.0);
        if l.dry {
            continue;
        }
        let c = l.ui.c;
        let ui = &mut *l.ui;
        for ((name, d), r) in row.iter().zip(rect(r.x, r.y + 3.0, r.w, r.h - 6.0).columns(4, 10.0)) {
            let on = *d == now;
            ui.p.fill(r, ROW_RADIUS, c.card);
            let mut q = r.inset(8.0, 8.0);
            let foot = q.cut_bottom(22.0);
            let accent = smooth_core::color::Color::parse(&d.accent).unwrap_or(st.accent);
            let dark = d.theme == Theme::Dark || d.theme == Theme::Auto && c.dark;
            use smooth_core::color::{rgb, Color};
            // A small screen with a bar like that.
            ui.p.fill_gradient(q, 9.0, &[(0.0, accent.mix(rgb(0x101018), 0.55)), (1.0, accent.mix(rgb(0x101018), 0.85))], false);
            let base = match (Color::parse(&d.coat).map(|c| c.hsl()), dark) {
                (Some((h, s, _)), _) => Color::from_hsl(h, if s < 0.08 { 0.0 } else { 0.5 }, if dark { 0.13 } else { 0.9 }),
                (None, true) => rgb(0x17171c),
                (None, false) => Color::WHITE,
            };
            let glass = base.alpha(if d.glass == Glass::Solid { 1.0 } else { d.tint });
            let ink = if dark { Color::WHITE } else { rgb(0x17171c) };
            let y = q.bottom() - 15.0;
            let part = |x: f32, w: f32, y: f32, h: f32| rect(q.x + x * q.w, y, w * q.w, h);
            match d.shape {
                Shape::Islands => [(0.05, 0.2), (0.31, 0.38), (0.75, 0.2)].iter().for_each(|(x, w)| ui.p.fill(part(*x, *w, y, 10.0), 5.0, glass)),
                Shape::Strip => ui.p.fill(part(0.08, 0.84, y, 10.0), 5.0, glass),
                Shape::Full => ui.p.fill(part(0.0, 1.0, q.bottom() - 11.0, 11.0), 4.0, glass),
                Shape::Mac => {
                    ui.p.fill(part(0.0, 1.0, q.y, 7.0), 3.0, glass);
                    ui.p.fill(part(0.25, 0.5, y - 1.0, 12.0), 5.0, glass)
                }
            }
            let dy = if d.shape == Shape::Full { 1.5 } else { 0.0 };
            for n in 0..4 {
                ui.p.circle(q.cx() + (n as f32 - 1.5) * 9.0, y + 5.0 + dy, 2.4, if n == 0 { accent } else { ink.alpha(0.55) });
            }
            ui.center(name, rect(foot.x, foot.y + 4.0, foot.w, 18.0), 12.0, if on { 600 } else { 400 }, c.text);
            if on {
                ui.p.stroke(r.inset(1.0, 1.0), ROW_RADIUS, 2.0, c.accent);
            }
            ui.spot(r, name, ROW_RADIUS, Act::Dress(d.clone())).role = Role::Radio(on);
        }
    }
}
fn l_name(s: &str) -> &'static str {
    match s {
        "Violet" => tr("Violet"),
        "Graphite" => tr("Graphite"),
        "Ocean" => tr("Ocean"),
        "Ember" => tr("Ember"),
        "Forest" => tr("Forest"),
        "Rose" => tr("Rose"),
        _ => tr("Milk"),
    }
}

/// What the glass may be made of: grey, and once around the circle.
const COATS: [&str; 8] = ["#8a8a92", "#3b82f6", "#06b6d4", "#10b981", "#ebcb8b", "#f0a881", "#f2a0ae", "#a855f7"];
fn coat(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.coat.clone();
    let Some(q) = l.row(tr("Colour of the glass"), tr("Automatic takes it from the accent"), 290.0) else { return };
    let own = smooth_core::color::Color::parse(&st.cfg.look.accent).unwrap_or(st.accent);
    for (n, hex) in std::iter::once("").chain(COATS).enumerate() {
        let r = rect(q.right() + 3.0 - 31.0 * (9 - n) as f32, q.cy() - 13.0, 26.0, 26.0);
        swatch(l, r, hex, own, hex == cur, |c, v| c.look.coat = v);
    }
}
fn swatch(l: &mut List, r: Rect, hex: &'static str, auto: smooth_core::color::Color, on: bool, set: fn(&mut Config, String)) {
    let c = l.ui.c;
    l.ui.p.circle(r.cx(), r.cy(), 10.0, smooth_core::color::Color::parse(hex).unwrap_or(auto));
    if hex.is_empty() {
        l.ui.center("A", r, 11.0, 600, smooth_core::color::rgb(0x101014));
    }
    if on {
        l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
    }
    let name = if hex.is_empty() { tr("Automatic") } else { hex };
    l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| set(c, hex.into())))).role = Role::Radio(on);
}

fn accent(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.accent.clone();
    const STEP: f32 = 31.0;
    const COLUMNS: usize = 9;
    let Some(q) = l.tall(tr("Accent"), tr("Automatic follows the wallpaper"), 290.0, 84.0) else { return };
    let q = q.inset(ROW_PAD, 0.0);
    for (n, hex) in std::iter::once("").chain(smooth_core::color::ACCENTS).enumerate() {
        let (column, line) = ((n % COLUMNS) as f32, (n / COLUMNS) as f32);
        let r = rect(q.right() + 3.0 - STEP * (COLUMNS as f32 - column), q.cy() - STEP + 2.5 + STEP * line, 26.0, 26.0);
        swatch(l, r, hex, st.accent, hex == cur, |c, v| c.look.accent = v);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}
