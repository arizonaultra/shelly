//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, net_glyph, percent, volume_glyph};
use crate::state::*;
use crate::ui::*;
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::power::Mode;
use std::rc::Rc;

const W: f32 = 384.0;
const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;

fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| !i.hidden && !i.of_windows() && i.image.is_some()).map(|(i, _)| i).collect()
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, tongue: Default::default() };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, split: (0, 0.0), monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => {
            let sliders = 1.0 + brightness(st, ctx).is_some() as u8 as f32;
            let n = tray(st).len().div_ceil(TRAY_COLS) as f32;
            PAD * 2.0 + 2.0 * 62.0 + 8.0 + 12.0 + sliders * 48.0 + 3.0 * 66.0 + 2.0 * 8.0 + 12.0 + if n > 0.0 { 30.0 + n * 42.0 + 6.0 + 12.0 } else { 0.0 } + 36.0
        }
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Sleep if st.sleep_at.is_some() => PAD * 2.0 + 48.0 + 150.0 + 36.0,
        Quick::Sleep => PAD * 2.0 + 48.0 + 2.0 * 74.0 + 4.0 + 46.0 + 112.0 + 3.0 * 40.0 + 12.0 + 40.0,
        Quick::Scenes => (PAD * 2.0 + 48.0 + 46.0 + if st.scenes.is_empty() { 130.0 } else { st.scenes.len() as f32 * 56.0 }).min(560.0),
        Quick::Tools => PAD * 2.0 + 48.0 + 2.0 * 74.0 + 4.0 + 58.0 + 30.0 + if st.colours.is_empty() { 34.0 } else { st.colours.len().div_ceil(8) as f32 * 44.0 },
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + st.sound.sessions.len().max(1) as f32 * 56.0).min(620.0),
        Quick::Power => PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Scenes => scenes(ui, a),
        Quick::Tools => tools(ui, a),
        Quick::Sleep => sleep(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + st.sound.sessions.len().max(1) as f32 * 56.0));
        }
        Quick::Power => power(ui, a),
    }
}

fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

/// The ground of a tile that is off. Beside white it is dark, so that on and off differ in tone.
fn tile(ui: &mut Ui, r: Rect, round: f32) {
    let c = ui.c;
    ui.p.fill(
        r,
        round,
        if !c.dark {
            c.card
        } else if c.colourless() {
            Color::BLACK.alpha(0.42)
        } else {
            c.text.alpha(0.115)
        },
    );
}
/// Small writing on a tile, clearer than the dim one elsewhere.
fn soft(ui: &Ui) -> Color {
    ui.c.text.alpha(if ui.c.dark { 0.84 } else { 0.78 })
}

/// A wide tile: the left part switches, the arrow leads further.
#[allow(clippy::too_many_arguments)]
fn wide(ui: &mut Ui, r: Rect, glyph: char, title: &str, sub: &str, on: bool, act: Act, more: Option<Act>) {
    let c = ui.c;
    if on {
        ui.p.fill(r, 17.0, c.accent.alpha(0.3));
    } else {
        tile(ui, r, 17.0);
    }
    let s = ui.spot(r, &format!("{title}: {sub}"), 17.0, act);
    s.role = Role::Toggle(on);
    let mut a = r.inset(11.0, 0.0);
    let i = a.cut_left(36.0).center(36.0, 36.0);
    ui.p.circle(i.cx(), i.cy(), 18.0, if on { c.accent } else { c.track });
    ui.p.icon(glyph, i, 16.0, if on { c.on_accent } else { c.text });
    a.cut_left(10.0);
    if let Some(m) = more {
        let b = a.cut_right(22.0);
        ui.p.icon(g::RIGHT, b, 11.0, c.dim);
        ui.spot(rect(b.x - 6.0, r.y, r.right() - b.x + 6.0, r.h), &format!("{title}: {}", tr("more")), 17.0, m);
    }
    ui.text(title, rect(a.x, a.cy() - 18.0, a.w, 18.0), 13.0, 600, c.text);
    ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, soft(ui));
}

fn small(ui: &mut Ui, r: Rect, glyph: char, label: &str, on: Option<bool>, act: Act) {
    let c = ui.c;
    let lit = on == Some(true);
    if lit {
        ui.p.fill(r, 15.0, c.accent);
    } else {
        tile(ui, r, 15.0);
    }
    ui.p.icon(glyph, rect(r.x, r.y + 9.0, r.w, 24.0), 17.0, if lit { c.on_accent } else { c.text });
    ui.center(label, rect(r.x + 3.0, r.bottom() - 25.0, r.w - 6.0, 16.0), 11.0, 500, if lit { c.on_accent } else { soft(ui) });
    let s = ui.spot(r, label, 15.0, act);
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

struct Tile {
    glyph: char,
    name: &'static str,
    on: Option<bool>,
    act: Act,
    /// The letter that goes with Win+Shift, or keys of Windows, written out.
    keys: &'static str,
}
fn tiles(st: &State, dark: bool) -> [Tile; 12] {
    let focus = st.timer.as_ref().is_some_and(|t| t.focus);
    let theme = Act::Set(Rc::new(move |c| c.look.theme = if dark { smooth_core::config::Theme::Light } else { smooth_core::config::Theme::Dark }));
    [
        (g::EYE, tr("Stay awake"), Some(st.awake), Act::Awake, "A"),
        (g::MOON, tr("Auto-off"), Some(st.sleep_at.is_some()), Act::Open(What::Quick(Quick::Sleep)), ""),
        (g::SCREEN, tr("Scenes"), None, Act::Open(What::Quick(Quick::Scenes)), "W"),
        (g::TEXT, tr("Screen text"), None, Act::ReadScreen, "T"),
        (g::NIGHT, tr("Night colours"), Some(st.cfg.look.warm(st.now)), Act::Night, "N"),
        (g::BELL, tr("Quiet"), Some(st.cfg.alerts.do_not_disturb), Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true)), "Z"),
        (g::FOCUS, tr("Focus"), Some(focus), if focus { Act::TimerStop } else { Act::Focus }, "F"),
        (g::BRUSH, if dark { tr("Dark") } else { tr("Light") }, Some(dark), theme, "D"),
        (g::PICTURE, tr("Screenshot"), None, Act::Url("ms-screenclip:".into()), "Win+Shift+S"),
        (g::PICKER, tr("Colour picker"), None, Act::ColorPicker, "C"),
        (g::TOOLS, tr("Tools"), None, Act::Open(What::Quick(Quick::Tools)), "X"),
        (g::CAST, tr("Cast"), None, Act::Url("ms-settings-connectabledevices:devicediscovery".into()), "Win+K"),
    ]
    .map(|(glyph, name, on, act, keys)| Tile { glyph, name, on, act, keys })
}
/// What the tile with this letter does, its sign and name, and whether it is on.
pub fn by_letter(st: &State, dark: bool, letter: char) -> Option<(Act, char, &'static str, Option<bool>)> {
    tiles(st, dark).into_iter().find(|t| t.keys.len() == 1 && t.keys.starts_with(letter)).map(|t| (t.act, t.glyph, t.name, t.on))
}
/// The letters of all tiles, and what they are called.
pub fn letters(st: &State) -> Vec<(&'static str, &'static str)> {
    tiles(st, st.pal.dark).iter().filter(|t| t.keys.len() == 1).map(|t| (t.keys, t.name)).collect()
}
/// The keys of the tile with this name, if there is one and it has any.
pub fn keys_of(st: &State, name: &str) -> &'static str {
    tiles(st, st.pal.dark).iter().find(|t| t.name == name).map_or("", |t| t.keys)
}
/// Keys for what was drawn last, when the pointer rests on it.
pub fn hint(ui: &mut Ui, name: &str, keys: &str) {
    let ours = keys.len() == 1;
    let g = &ui.st.cfg.general;
    let keys = match keys {
        "" => return,
        _ if ours && !g.tile_keys => return,
        k if ours => format!("Win+Shift+{k}"),
        k => k.into(),
    };
    if let Some(s) = ui.out.spots.last_mut() {
        s.tip = Some(format!("{name} · {keys}"));
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let n = &st.net;
    let row = a.cut_top(62.0).columns(2, 8.0);
    let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
    match n.wifi {
        Some(on) if n.wireless || n.name.is_empty() => {
            wide(ui, row[0], if on { net_glyph(st) } else { g::WIFI[0] }, "Wi-Fi", if on { name } else { tr("Off") }, on, Act::Wifi(!on), Some(Act::Open(What::Quick(Quick::Wifi))))
        }
        w => wide(
            ui,
            row[0],
            net_glyph(st),
            tr("Network"),
            name,
            n.online,
            if w.is_some() { Act::Open(What::Quick(Quick::Wifi)) } else { Act::Url("ms-settings:network".into()) },
            w.map(|_| Act::Open(What::Quick(Quick::Wifi))),
        ),
    }
    let bt = n.bluetooth.unwrap_or(false);
    let sub = match n.devices.iter().find(|d| d.connected) {
        _ if n.bluetooth.is_none() => tr("Not available"),
        _ if !bt => tr("Off"),
        Some(d) => &d.name,
        None => tr("On"),
    };
    wide(ui, row[1], g::BLUETOOTH, "Bluetooth", sub, bt, Act::Bluetooth(!bt), n.bluetooth.map(|_| Act::Open(What::Quick(Quick::Bluetooth))));
    a.cut_top(8.0);
    let row = a.cut_top(62.0).columns(2, 8.0);
    let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
    wide(
        ui,
        row[0],
        if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER },
        tr("Sound"),
        out.map_or(tr("No output"), |d| &d.name),
        !st.sound.muted && out.is_some(),
        Act::Mute,
        Some(Act::Open(What::Quick(Quick::Sound))),
    );
    let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
    let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
    wide(ui, row[1], if saver { g::LEAF } else { g::SPEED }, tr("Power"), plan, saver, Act::Open(What::Quick(Quick::Power)), Some(Act::Open(What::Quick(Quick::Power))));
    a.cut_top(12.0);
    // What comes late, such as the brightness of the screen, unfolds between these.
    ui.out.cuts.push(a.y);
    if let Some(s) = brightness(st, ui.ctx) {
        ui.slider(a.cut_top(38.0), s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        a.cut_top(10.0);
    }
    ui.out.cuts.push(a.y);
    ui.slider(a.cut_top(38.0), if st.sound.muted { 0.0 } else { st.sound.volume }, Some(volume_glyph(st)), tr("Volume"), Slide::Volume);
    a.cut_top(10.0);

    let mut it = tiles(st, c.dark).into_iter();
    for _ in 0..3 {
        for r in a.cut_top(66.0).columns(4, 8.0) {
            if let Some(Tile { glyph, name, on, act, keys }) = it.next() {
                small(ui, r, glyph, name, on, act);
                hint(ui, name, keys);
            }
        }
        a.cut_top(8.0);
    }
    a.cut_top(4.0);
    ui.out.cuts.push(a.y);
    let icons = tray(st);
    if !icons.is_empty() {
        // On a plate of their own: these are not switches.
        let plate = rect(a.x, a.y, a.w, 30.0 + icons.len().div_ceil(TRAY_COLS) as f32 * 42.0 + 6.0);
        ui.p.fill(plate, 17.0, if c.dark { c.text.alpha(0.13) } else { Color::BLACK.alpha(0.05) });
        ui.text(tr("In the background"), a.cut_top(30.0).inset(14.0, 0.0), 12.0, 600, soft(ui));
        for row in icons.chunks(TRAY_COLS) {
            for (i, r) in row.iter().zip(a.cut_top(42.0).inset(6.0, 0.0).columns(TRAY_COLS, 0.0)) {
                let t = &st.tray[*i];
                let q = r.center(38.0, 38.0);
                let tip = if t.tip.is_empty() { tr("App in the background").to_string() } else { t.tip.replace(['\r', '\n'], " ") };
                let s = ui.spot(q, &tip, 11.0, Act::Tray(*i));
                s.alt = Act::TrayMenu(*i);
                s.tip = Some(tip);
                ui.picture(&IconRef::File(format!("tray:{i}")), q.center(18.0, 18.0));
            }
        }
        a.cut_top(18.0);
    }
    ui.out.cuts.push(a.y);
    let mut foot = a.cut_top(36.0);
    ui.icon_button(foot.cut_right(36.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))).tip = Some(tr("Power").into());
    ui.icon_button(foot.cut_right(36.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))).tip = Some(tr("Settings").into());
    ui.icon_button(foot.cut_right(36.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    hint(ui, tr("Lock"), "Win+L");
    ui.icon_button(foot.cut_right(36.0), g::ACCESS, tr("Accessibility"), Act::Url("ms-settings:easeofaccess".into()));
    hint(ui, tr("Accessibility"), "Win+U");
    let tip = Some(tr("A clock on the dark screen; any key ends it").into());
    // The battery needs the room for the words.
    if st.battery.is_some() {
        ui.icon_button(foot.cut_right(36.0), g::CLOCK, tr("Rest screen"), Act::Rest).tip = tip;
    } else {
        let w = (ui.p.measure(tr("Rest screen"), 13.0, 600) + 58.0).min(foot.w - 8.0);
        ui.button(foot.cut_left(w), Some(g::CLOCK), tr("Rest screen"), Kind::Normal, Act::Rest).tip = tip;
    }
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(24.0), 18.0, c.text);
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::date::span(m as i64 * 60))).unwrap_or_default();
        ui.text(&format!("{}%{left}", b.percent), foot, 12.5, 400, c.dim);
    } else if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        ui.text(&format!("{} {}", st.app_name(m), tr("is listening")), foot, 12.5, 400, c.dim);
    }
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
    }
}

/// The sign and the name of what the timer does.
pub fn ending(e: smooth_core::config::End) -> (char, &'static str) {
    use smooth_core::config::End::*;
    match e {
        Sleep => (g::MOON, tr("Sleep")),
        ShutDown => (g::POWER, tr("Shut down")),
        Restart => (g::RESTART, tr("Restart")),
        Hibernate => (g::DEEP, tr("Hibernate")),
        SignOut => (g::SIGN_OUT, tr("Sign out")),
        Lock => (g::LOCK, tr("Lock")),
    }
}
fn sleep(ui: &mut Ui, mut a: Rect) {
    use smooth_core::config::{Config, End};
    let (st, c) = (ui.st, ui.c);
    let off = &st.cfg.tools.off;
    head(ui, &mut a, tr("Auto-off"), None);
    if let Some(at) = st.sleep_at {
        let foot = a.cut_bottom(36.0).columns(2, 8.0);
        let (glyph, name) = ending(off.end);
        let left = (at - smooth_platform::util::now()).max(0);
        ui.p.icon(glyph, rect(a.x, a.y, a.w, 26.0), 20.0, c.accent);
        ui.center(name, rect(a.x, a.y + 28.0, a.w, 20.0), 13.5, 600, c.text);
        let sub = if st.sleep_waits {
            tr("First what is being copied or rendered is finished").to_string()
        } else {
            tr("at {}").replace("{}", &st.clock(smooth_core::date::minutes(smooth_platform::util::to_local(at))))
        };
        let big = if st.sleep_waits { "…".into() } else { format!("{}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60) };
        ui.center(&big, rect(a.x, a.y + 50.0, a.w, 54.0), 42.0, 600, c.text);
        ui.center(&sub, rect(a.x, a.y + 108.0, a.w, 18.0), 12.5, 400, soft(ui));
        ui.button(foot[0], None, tr("15 minutes more"), Kind::Normal, Act::OffLater(15));
        ui.button(foot[1], None, tr("Cancel"), Kind::Normal, Act::OffLater(0));
        return;
    }
    let deep = smooth_platform::util::session::can_hibernate();
    let all: Vec<End> = End::ALL.iter().copied().filter(|e| deep || *e != End::Hibernate).collect();
    for row in all.chunks(3) {
        for (e, r) in row.iter().copied().zip(a.cut_top(66.0).columns(row.len(), 8.0)) {
            let (glyph, name) = ending(e);
            small(ui, r, glyph, name, Some(off.end == e), Act::Set(Rc::new(move |c| c.tools.off.end = e)));
        }
        a.cut_top(8.0);
    }
    a.cut_top(4.0);
    let when = |at: bool| Act::Set(Rc::new(move |c: &mut Config| c.tools.off.at = at));
    ui.segments(a.cut_top(36.0), &[(tr("After some time").into(), !off.at, when(false)), (tr("At a time of day").into(), off.at, when(true))]);
    a.cut_top(10.0);
    let time = a.cut_top(100.0);
    a.cut_top(12.0);
    let units: &[(u32, &str, i32)] =
        if off.at { &[(off.time[0], tr("Hours"), 1), (off.time[1], tr("Minutes"), 5)] } else { &[(off.span[0], tr("Hours"), 1), (off.span[1], tr("Minutes"), 5), (off.span[2], tr("Seconds"), 10)] };
    for (n, ((v, name, step), r)) in units.iter().zip(time.columns(units.len(), 8.0)).enumerate() {
        tile(ui, r, 15.0);
        // The wheel turns it one by one, anywhere on it.
        let s = ui.spot(r, &format!("{name}: {v}"), 15.0, Act::OffStep(n, 1));
        (s.glow, s.alt) = (None, Act::OffStep(n, -1));
        for (up, y) in [(true, r.y + 3.0), (false, r.bottom() - 27.0)] {
            let b = rect(r.cx() - 26.0, y, 52.0, 24.0);
            let l = format!("{name}: {}{step}", if up { "+" } else { "−" });
            ui.p.icon(if up { g::UP } else { g::DOWN }, b, 11.0, soft(ui));
            ui.spot(b, &l, 9.0, Act::OffStep(n, if up { *step } else { -step }));
        }
        ui.center(&format!("{v:02}"), rect(r.x, r.y + 25.0, r.w, 34.0), 28.0, 600, c.text);
        ui.center(name, rect(r.x, r.y + 58.0, r.w, 15.0), 11.0, 400, soft(ui));
    }
    type Row = (&'static str, bool, fn(&mut Config));
    let rows: [Row; 3] = [
        (tr("Let programs ask to save"), off.gentle, |c| c.tools.off.gentle ^= true),
        (tr("Do not fall asleep before"), off.hold, |c| c.tools.off.hold ^= true),
        (tr("Wait for copies and renders"), off.wait, |c| c.tools.off.wait ^= true),
    ];
    for (name, on, f) in rows {
        let r = a.cut_top(40.0);
        ui.text(name, rect(r.x + 6.0, r.y, r.w - 60.0, r.h), 13.0, 400, c.text);
        ui.toggle(r, 4.0, 12.0, on, name, Act::Set(Rc::new(f)));
    }
    a.cut_top(12.0);
    ui.button(a.cut_top(40.0), None, tr("Start the timer"), Kind::Primary, Act::OffStart);
}

fn scenes(ui: &mut Ui, mut a: Rect) {
    head(ui, &mut a, tr("Scenes"), None);
    let mut foot = a.cut_bottom(36.0);
    ui.button(foot.cut_right(90.0), None, tr("Save"), Kind::Primary, Act::Submit(Field::Scene));
    foot.cut_right(8.0);
    ui.field(foot, Field::Scene, tr("Name for what is open now"), Some(g::SCREEN), 13.0);
    a.cut_bottom(10.0);
    if ui.st.scenes.is_empty() {
        ui.empty(a, g::SCREEN, tr("No scenes yet"), tr("Arrange your windows and save them here"));
    } else {
        ui.out.body = Some((a, ui.st.scenes.len() as f32 * 56.0));
    }
}

/// How many colours are remembered.
pub const COLOURS: usize = 16;
fn tools(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Screen tools"), None);
    let busy = st.recording.is_some();
    let tiles = [
        (g::VIDEO, tr("Video"), Some(busy), Act::Record(false)),
        (g::GIF, "GIF", None, Act::Record(true)),
        (g::RULER, tr("Ruler"), None, Act::Ruler),
        (g::PICKER, tr("Colour picker"), None, Act::ColorPicker),
        (g::ABOVE, tr("On top"), None, Act::PinLast),
        (g::TEXT, tr("Screen text"), None, Act::ReadScreen),
        (g::JOURNAL, tr("Day journal"), None, Act::Open(What::Widget(smooth_core::config::Island::ScreenTime))),
        (g::CLOCK, tr("Rest screen"), None, Act::Rest),
    ];
    for row in tiles.chunks(4) {
        for ((gl, l, on, act), r) in row.iter().zip(a.cut_top(66.0).columns(4, 8.0)) {
            small(ui, r, *gl, l, *on, act.clone());
            hint(
                ui,
                l,
                match act {
                    Act::ColorPicker => "C",
                    Act::ReadScreen => "T",
                    _ => "",
                },
            );
        }
        a.cut_top(8.0);
    }
    a.cut_top(4.0);
    let r = a.cut_top(48.0);
    ui.card(r);
    ui.text(tr("Sound in recordings"), r.inset(16.0, 0.0), 13.0, 400, c.text);
    ui.toggle(r, 16.0, 14.0, st.cfg.tools.sound, tr("Sound in recordings"), Act::Set(Rc::new(|c| c.tools.sound ^= true)));
    a.cut_top(10.0);
    ui.text(tr("Last colours"), a.cut_top(30.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    if st.colours.is_empty() {
        ui.text(tr("What the picker takes stays here"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 400, c.faint);
    }
    for row in st.colours.chunks(8) {
        for (hex, r) in row.iter().zip(a.cut_top(44.0).columns(8, 8.0)) {
            let r = r.center(34.0, 34.0);
            ui.p.fill(r, 10.0, smooth_core::color::Color::parse(hex).unwrap_or(c.track));
            ui.p.stroke(r, 10.0, 1.0, c.line);
            ui.spot(r, hex, 10.0, Act::Copy(hex.clone())).tip = Some(hex.clone());
        }
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&format!("{}%", b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| format!("{} {}", smooth_core::date::span(m as i64 * 60), tr("left")))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let ask = w.secure && !w.known;
                ui.spot(r, &w.ssid, 12.0, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(98.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Scenes => {
            for (i, s) in st.scenes.iter().enumerate() {
                let r = a.cut_top(56.0).inset(0.0, 3.0);
                ui.p.fill(r, 14.0, c.card);
                ui.spot(r, &s.name, 14.0, Act::Scene(i));
                let mut r = r.inset(14.0, 0.0);
                ui.icon_button(r.cut_right(30.0).center(30.0, 30.0), g::DELETE, tr("Remove"), Act::SceneDelete(i));
                r.cut_right(6.0);
                ui.p.icon(g::PLAY, r.cut_left(18.0), 13.0, c.accent);
                r.cut_left(10.0);
                ui.text(&s.name, rect(r.x, r.y + 7.0, r.w, 20.0), 13.5, 600, c.text);
                ui.text(&crate::search::scene_apps(st, s), rect(r.x, r.y + 26.0, r.w, 16.0), 11.5, 400, c.dim);
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let mut r = a.cut_top(48.0).inset(12.0, 2.0);
                ui.p.icon(g::BLUETOOTH, r.cut_left(20.0), 15.0, if d.connected { c.accent } else { c.dim });
                r.cut_left(12.0);
                if let Some(b) = d.battery {
                    ui.right(&format!("{b}%"), r.cut_right(44.0), 12.5, 600, c.dim);
                }
                ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                ui.text(if d.connected { tr("Connected") } else { tr("Paired") }, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
            }
        }
        Quick::Sound => {
            ui.text(tr("Play through"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(12.0);
            ui.text(tr("Apps"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            a.cut_top(4.0);
            if st.sound.sessions.is_empty() {
                ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
            }
            for s in &st.sound.sessions {
                let mut r = a.cut_top(56.0).inset(4.0, 2.0);
                let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
                let i = r.cut_left(32.0).center(30.0, 30.0);
                if s.exe.is_empty() {
                    ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
                } else {
                    ui.picture(&IconRef::App(s.exe.clone()), i);
                }
                ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
                r.cut_left(12.0);
                let mut top = r.cut_top(24.0);
                ui.right(&if s.muted { tr("Muted").to_string() } else { percent(s.volume) }, top.cut_right(64.0), 11.5, 400, c.dim);
                ui.text(&name, top, 12.5, 600, c.text);
                let line = r.cut_top(18.0);
                let v = if s.muted { 0.0 } else { s.volume };
                let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
                ui.p.fill(b, 3.0, c.track);
                ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
                ui.p.circle(b.x + 6.0 + (b.w - 12.0) * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
                let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
                s.role = Role::Slider;
                s.glow = None;
                s.value = v;
            }
        }
        _ => {}
    }
}
