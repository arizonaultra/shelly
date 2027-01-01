//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
/// The column of signs at each side, and the gap next to it.
const SIDE: f32 = 48.0;
const GAP: f32 = 16.0;
const LAST: f32 = 44.0;
const COLS: usize = 6;
const TILE: f32 = 92.0;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
/// The apps listed below the pins.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let pins = tiles(st).clamp(1, 3) as f32;
    let recent = recent(st) as f32;
    // Pins, recent files and the beginning of all apps, so that it is clear there is more below.
    let apps = if listed(st).is_empty() { 0.0 } else { 34.0 + 2.4 * TILE };
    let list = 30.0 + pins * TILE + if recent > 0.0 { 34.0 + recent * LAST } else { 0.0 } + apps;
    let sides = if with_sides(st, ctx) { 2.0 * (SIDE + GAP) } else { 0.0 };
    (640.0 + sides, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    if with_sides(st, ui.ctx) {
        sides(ui, &mut a);
    }
    let list = 30.0
        + tiles(st).max(1) as f32 * TILE
        + if recent(st) > 0 { 34.0 + recent(st) as f32 * LAST } else { 0.0 }
        + if listed(st).is_empty() { 0.0 } else { 34.0 + listed(st).len().div_ceil(COLS) as f32 * TILE };
    ui.out.body = Some((a, list));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
/// How many lines the recent files and folders take.
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().max(st.folders.len()).min(crate::jobs::RECENT)
    } else {
        0
    }
}
/// How many rows of tiles are pinned.
fn tiles(st: &State) -> usize {
    (pinned(st).len() + st.cfg.bar.start_files.len()).div_ceil(COLS)
}
fn with_sides(st: &State, ctx: Ctx) -> bool {
    st.cfg.search.sides && ctx.w > 640.0 + 2.0 * (SIDE + GAP) + 24.0
}
/// Where the name of a sign in the side columns goes, if `from` is one: next to it, clear of the panel at `r`.
pub fn outside(st: &State, ctx: Ctx, r: Rect, from: Rect, s: (f32, f32)) -> Option<Rect> {
    let y = (r.y + PAD + 60.0, r.bottom() - PAD - 50.0);
    if !with_sides(st, ctx) || searching(st) || from.cy() < y.0 || from.cy() > y.1 {
        return None;
    }
    let x = if from.cx() < r.x + PAD + SIDE {
        r.x - 9.0 - s.0
    } else if from.cx() > r.right() - PAD - SIDE {
        r.right() + 9.0
    } else {
        return None;
    };
    (x >= 4.0 && x + s.0 <= ctx.w - 4.0).then(|| rect(x, (from.cy() - s.1 / 2.0).round(), s.0, s.1))
}
/// Folders on the left, tools on the right.
fn sides(ui: &mut Ui, a: &mut Rect) {
    const HOMES: [(char, &str); 6] = [(g::SCREEN, "Desktop"), (g::DOWNLOAD, "Downloads"), (g::FILE, "Documents"), (g::PICTURE, "Pictures"), (g::VIDEO, "Videos"), ('\u{EC4F}', "Music")];
    let left: Vec<_> = ui.st.homes.iter().filter_map(|(n, p)| HOMES.get(*n).map(|h| (h.0, tr(h.1), Act::Url(p.clone())))).collect();
    let right = vec![
        (g::CAMERA, tr("Screenshot"), Act::Url("ms-screenclip:".into())),
        (g::TEXT, tr("Screen text"), Act::ReadScreen),
        (g::PICKER, tr("Colour picker"), Act::ColorPicker),
        (g::VIDEO, tr("Video"), Act::Record(false)),
        (g::RULER, tr("Ruler"), Act::Ruler),
        (g::STASH, tr("Clipboard"), Act::Open(What::Clips)),
        (g::JOURNAL, tr("Day journal"), Act::Open(What::Widget(smooth_core::config::Island::ScreenTime))),
    ];
    let columns = [a.cut_left(SIDE), a.cut_right(SIDE)];
    a.cut_left(GAP);
    a.cut_right(GAP);
    for (col, v) in columns.into_iter().zip([left, right]) {
        ui.p.fill(col, 16.0, ui.c.well);
        let step = ((col.h - 8.0) / v.len().max(1) as f32).min(46.0);
        for (n, (sign, name, act)) in v.into_iter().enumerate() {
            let b = rect(col.x, col.y + 4.0 + n as f32 * step, col.w, step).center(40.0, step.min(40.0));
            ui.icon_button(b, sign, name, act).tip = Some(name.into());
            let g = &ui.st.cfg.general;
            let keys = if sign != g::STASH {
                super::quick::keys_of(ui.st, name)
            } else if g.clips_key && ui.st.cfg.feeds.clipboard {
                "Win+V"
            } else {
                ""
            };
            super::quick::hint(ui, name, keys);
        }
    }
}

/// The whole text for pointing at it, where it does not fit in `w`.
fn whole(ui: &Ui, text: &str, size: f32, weight: u16, w: f32) -> Option<String> {
    (ui.p.measure(text, size, weight) > w).then(|| text.to_string())
}
/// A picture with its name below, on two lines if it needs them: versions of a program differ at the end.
fn named(ui: &mut Ui, q: Rect, icon: &IconRef, name: &str) {
    let w = q.w - 8.0;
    let lines = split(name, |s| ui.p.measure(s, 11.5, 400) <= w);
    let up = if lines.1.is_empty() { 12.0 } else { 6.0 };
    ui.picture(icon, rect(q.cx() - 20.0, q.y + up, 40.0, 40.0));
    if lines.1.is_empty() {
        return ui.center(name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
    }
    for (s, y) in [(lines.0, 35.0), (lines.1, 20.0)] {
        ui.center(s, rect(q.x + 4.0, q.bottom() - y, w, 15.0), 11.5, 400, ui.c.text);
    }
}
/// A name that does not fit, after the last word that does.
fn split(name: &str, fits: impl Fn(&str) -> bool) -> (&str, &str) {
    if fits(name) {
        return (name, "");
    }
    name.match_indices(' ').map(|(i, _)| (&name[..i], name[i..].trim_start())).take_while(|(a, _)| fits(a)).last().unwrap_or((name, ""))
}
#[test]
fn long_names_take_two_lines() {
    let fits = |s: &str| s.chars().count() <= 12;
    assert_eq!(split("Steam", fits), ("Steam", ""));
    assert_eq!(split("Adobe After Effects 2026", fits), ("Adobe After", "Effects 2026"));
    assert_eq!(split("4KVideoDownloaderPlus", fits), ("4KVideoDownloaderPlus", ""));
}
/// A file or a folder among the apps.
fn file_tile(ui: &mut Ui, r: Rect, path: &str) {
    let name = smooth_core::files::name_of(path);
    let q = r.inset(4.0, 3.0);
    let s = ui.spot(q, name, 16.0, Act::Url(path.into()));
    s.alt = Act::Open(What::Menu(Menu::File(path.into())));
    s.tip = Some(path.into());
    named(ui, q, &IconRef::File(path.into()), name);
}
fn last(ui: &mut Ui, mut a: Rect, title: &str, v: &[(String, String)]) {
    let c = ui.c;
    ui.text(title, a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    for (name, path) in v.iter().take(crate::jobs::RECENT) {
        let mut r = a.cut_top(LAST).inset(2.0, 1.0);
        let s = ui.spot(r, name, 12.0, Act::Url(path.clone()));
        s.alt = Act::Open(What::Menu(Menu::File(path.clone())));
        s.tip = Some(path.clone());
        r.cut_left(8.0);
        ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
        r.cut_left(10.0);
        r.cut_right(6.0);
        ui.text(name, rect(r.x, r.cy() - 17.0, r.w, 18.0), 12.5, 400, c.text);
        // Which of several with the same name.
        let up = smooth_core::files::parent(path);
        let up = if smooth_core::files::is_root(&up) { up.as_str() } else { smooth_core::files::name_of(&up) };
        ui.text(up, rect(r.x, r.cy() + 1.0, r.w, 15.0), 11.0, 400, c.faint);
    }
}
fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    let tip = whole(ui, &name, 12.0, 400, q.w - 10.0);
    let s = ui.spot(q, &name, 16.0, Act::Launch(id.into()));
    s.alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    s.tip = tip;
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    let key = IconRef::App(key.into());
    named(ui, q, &key, &name);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    ui.text(tr("Pinned"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    let pins = pinned(st);
    let files = &st.cfg.bar.start_files;
    if pins.is_empty() && files.is_empty() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
    }
    let all: Vec<(bool, &String)> = pins.iter().map(|p| (false, p)).chain(files.iter().map(|p| (true, p))).collect();
    for row in all.chunks(COLS) {
        for ((file, id), r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            if *file {
                file_tile(ui, r, id);
            } else {
                tile(ui, r, id);
            }
        }
    }
    let n = recent(st);
    if n > 0 {
        let v = a.cut_top(34.0 + n as f32 * LAST).columns(2, 8.0);
        last(ui, v[0], tr("Recent files"), &st.recent);
        last(ui, v[1], tr("Recent folders"), &st.folders);
    }
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        ui.text(tr("All apps"), a.cut_top(34.0).inset(6.0, 0.0), 13.0, 600, c.dim);
    }
    for row in listed(st).chunks(COLS) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
            tile(ui, r, &app.id);
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        // Beside the picture and the kind.
        let room = q.w - 20.0 - 42.0 - 12.0 - ui.p.measure(h.kind, 11.5, 400);
        let tip = whole(ui, &h.title, 13.5, 600, room).or_else(|| whole(ui, &h.sub, 11.5, 400, room));
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.tip = tip;
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
