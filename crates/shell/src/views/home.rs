//! The pill's main panel: music, timer, things kept, the day.
use super::bar::{greeting, music_color};
use crate::state::*;
use crate::ui::*;
use smooth_compose::{painter::Shared, Align};
use smooth_core::date::{clock, countdown, minutes};
use smooth_core::i18n::{capital, long_date, month, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};

pub const W: f32 = 456.0;
/// How much wider it is with a to-do beside the list.
const SIDE: f32 = 372.0;
pub const NOTE_TEXT: f32 = 14.0;
const NOTE_HEAD: f32 = 48.0;
const PAD: f32 = 18.0;
const LIST: f32 = 186.0;
/// What is playing, with the volume below it.
const MUSIC: f32 = 116.0 + 30.0;
/// The size of the small player.
pub const PLAYER: (f32, f32) = (408.0, 170.0);

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    [(h.stash, Tab::Stash), (h.todo, Tab::Todo), (h.notifications, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    let first = smooth_core::date::Date::new(st.day.y, st.day.m, 1);
    let start = first.week_start(st.cfg.general.week_starts_monday);
    ((first.days() - start.days()) as usize + first.month_len() as usize).div_ceil(7)
}
fn agenda_height(st: &State) -> f32 {
    let n = st.agenda(st.day).len();
    if n == 0 {
        40.0
    } else {
        n.min(4) as f32 * 40.0
    }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let h = &st.cfg.home;
    let mut y = PAD + 50.0 + 12.0;
    if h.media && st.track.is_some() {
        y += MUSIC + 10.0;
    }
    if h.timer {
        y += 52.0 + 10.0;
    }
    if tab(st).is_some() {
        y += 36.0 + 10.0 + LIST + 10.0;
    }
    if h.calendar {
        y += 34.0 + 22.0 + weeks(st) as f32 * 40.0 + 8.0 + agenda_height(st) + 8.0 + 40.0 + PAD - 4.0;
    }
    (if note(st).is_some() { W + SIDE } else { W }, y.min(ctx.h - 24.0))
}
/// The to-do that is shown in full.
fn note(st: &State) -> Option<(Note, &smooth_core::store::Todo)> {
    let n = st.note.filter(|_| tab(st) == Some(Tab::Todo))?;
    Some((n, st.todos.get(n.at)?))
}
/// Where its text is on a panel of this height.
pub fn note_area(h: f32) -> Rect {
    rect(W + 16.0, PAD + NOTE_HEAD, SIDE - PAD - 32.0, h - 2.0 * PAD - NOTE_HEAD - 14.0)
}
/// How far that text is moved up: to where it was left, plus `by`, but not away from the caret.
pub fn note_shift(st: &State, sh: &Shared, a: Rect, by: f32) -> f32 {
    let Some(n) = st.note else { return 0.0 };
    let empty = Default::default();
    let t = st.drafts.get(&Field::Note).unwrap_or(&empty);
    let caret = sh.caret_at(&t.text, NOTE_TEXT, 400, a.w, t.caret);
    let all = sh.measure(&t.text, NOTE_TEXT, 400, Some(a.w)).1.max(caret.bottom());
    let mut s = n.scroll + by;
    if st.field == Some(Field::Note) && !n.free {
        s = s.max(caret.bottom() - a.h).min(caret.y);
    }
    s.clamp(0.0, (all - a.h).max(0.0))
}
fn beside(ui: &mut Ui, h: f32) {
    let (st, c) = (ui.st, ui.c);
    let Some((n, t)) = note(st) else { return };
    let card = rect(W, PAD, SIDE - PAD, h - 2.0 * PAD);
    ui.p.fill(card, 16.0, c.well);
    let mut head = rect(card.x + 12.0, card.y, card.w - 20.0, NOTE_HEAD);
    let b = head.cut_left(28.0).center(20.0, 20.0);
    check(ui, b, t.done);
    ui.spot(b.inset(-4.0, -4.0), tr("Done"), 9.0, Act::TodoDone(n.at)).role = Role::Toggle(t.done);
    head.cut_left(6.0);
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), g::CLOSE, tr("Close"), Act::TodoClose);
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), g::COPY, tr("Copy"), Act::TodoCopy(n.at));
    ui.text(tr("Note"), head, 14.0, 600, c.text);
    let a = note_area(h);
    let sh = ui.p.shared();
    let shift = note_shift(st, sh, a, 0.0);
    let all = sh.measure(st.draft(Field::Note), NOTE_TEXT, 400, Some(a.w)).1;
    ui.paper(a, Field::Note, tr("Write here"), NOTE_TEXT, shift);
    if all > a.h + 1.0 {
        let bar = (a.h * a.h / all).max(24.0);
        ui.p.fill(rect(card.right() - 8.0, a.y + (a.h - bar) * shift / (all - a.h), 3.0, bar), 1.5, c.faint);
    }
}
fn check(ui: &Ui, b: Rect, done: bool) {
    let c = ui.c;
    if done {
        ui.p.fill(b, 6.0, c.accent);
        ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
    } else {
        ui.p.stroke(b, 6.0, 1.6, c.faint);
    }
}
const TODO: f32 = 13.0;
/// A to-do in the list has two lines at most.
fn todo_height(ui: &Ui, text: &str, w: f32) -> f32 {
    36.0 + if ui.p.height(text, TODO, 400, w - 72.0) > TODO * 2.0 { 17.0 } else { 0.0 }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let h = &st.cfg.home;
    let whole = ui.p.area();
    beside(ui, whole.h);
    let mut a = rect(whole.x, whole.y, W.min(whole.w), whole.h).inset(PAD, PAD);
    let mut head = a.cut_top(50.0);
    a.cut_top(12.0);
    let set = head.cut_right(36.0);
    ui.icon_button(set.center(34.0, 34.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    if let Some(r) = st.update.newer() {
        let b = head.cut_right(36.0).center(30.0, 30.0);
        ui.p.fill(b, 15.0, c.accent.alpha(0.18));
        ui.p.icon(g::DOWNLOAD, b, 14.0, c.accent);
        ui.spot(b, &tr("Update to {}").replace("{}", &r.version.to_string()), 15.0, Act::Open(What::Update));
        head.cut_right(8.0);
    }
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, 30.0, 600) + 6.0;
    ui.digits("clock", &time, head.cut_right(w), Ui::style(30.0, 600, c.text, Align::Right));
    head.cut_right(10.0);
    ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
    ui.text(&capital(&long_date(st.today())), rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);

    ui.out.cuts.push(a.y);
    if h.media && st.track.is_some() {
        let card = a.cut_top(MUSIC);
        media(ui, card, rect(card.x, card.y, card.w, 116.0));
        volume(ui, rect(card.x + 12.0, card.y + 110.0, card.w - 26.0, 28.0));
        a.cut_top(10.0);
    }
    ui.out.cuts.push(a.y);
    if h.timer {
        timer(ui, a.cut_top(52.0));
        a.cut_top(10.0);
    }
    ui.out.cuts.push(a.y);
    if let Some(on) = tab(st) {
        let items: Vec<_> = tabs(st)
            .into_iter()
            .map(|t| {
                let (name, n) = match t {
                    Tab::Stash => (tr("Stash"), 0),
                    Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                    Tab::Notes => (tr("Notifications"), st.unread()),
                };
                (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
            })
            .collect();
        ui.segments(a.cut_top(36.0), &items);
        a.cut_top(10.0);
        let mut list = a.cut_top(LIST);
        a.cut_top(10.0);
        if on == Tab::Todo {
            ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
            list.cut_bottom(6.0);
        }
        let rows = rows(st, on);
        if rows == 0 {
            match on {
                Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
                Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
                Tab::Notes if st.notes_denied => {
                    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
                }
                Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
            }
        } else {
            let extra = if on == Tab::Todo { 0.0 } else { 34.0 };
            let all = if on == Tab::Todo { st.todos.iter().map(|t| todo_height(ui, &flat(&t.text), list.w)).sum() } else { rows as f32 * row_height(on) };
            ui.out.body = Some((list, all + extra));
        }
    }
    ui.out.cuts.push(a.y);
    if h.calendar {
        calendar(ui, a);
    }
}

/// Whether a point of the panel is on the music.
pub fn on_music(st: &State, x: f32, y: f32) -> bool {
    st.cfg.home.media && st.track.is_some() && rect(PAD, PAD + 62.0, W - 2.0 * PAD, MUSIC).contains(x, y)
}

/// The music and nothing else.
pub fn player(ui: &mut Ui) {
    let mut a = ui.p.area().inset(10.0, 10.0);
    if ui.st.track.is_some() {
        let card = a.cut_top(116.0);
        media(ui, card, card);
        a.cut_top(4.0);
        volume(ui, a.inset(6.0, 0.0));
    } else {
        ui.empty(a, g::PLAY, tr("Nothing is playing"), tr("Start some music, and it shows up here"));
    }
}

/// How loud the program is that plays, on a thin line like that of the track.
fn volume(ui: &mut Ui, mut r: Rect) {
    let c = ui.c;
    let Some((level, muted, slide, mute)) = ui.st.loud() else {
        // Nothing to turn yet: it has made no sound yet, or plays on some other device.
        ui.p.icon(g::VOLUME[0], r.cut_left(28.0).center(28.0, 28.0), 14.0, c.faint);
        r.cut_right(44.0);
        r.cut_left(8.0);
        ui.p.fill(rect(r.x, r.cy() - 2.0, r.w, 4.0), 2.0, c.track);
        return;
    };
    let name = format!("{}: {}", tr("Volume"), ui.st.app_name(&ui.st.track.as_ref().map_or(String::new(), |t| t.app.clone())));
    let v = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
    ui.icon_button(r.cut_left(28.0).center(28.0, 28.0), super::bar::loudness(level, muted), if muted { tr("Unmute") } else { tr("Mute") }, mute);
    ui.digits("volume", &format!("{:.0} %", v * 100.0), r.cut_right(44.0), Ui::style(11.5, 400, c.dim, Align::Right));
    r.cut_left(8.0);
    let line = r.center(r.w, 14.0);
    let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
    let tint = music_color(ui.st);
    ui.p.fill(bar, 2.0, c.track);
    ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint);
    ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, tint.mix(c.text, 0.3));
    let s = ui.spot(line, &name, 0.0, Act::Slide(slide));
    s.role = Role::Slider;
    s.glow = None;
    s.value = v;
}

const MESSAGE: f32 = 13.5;
fn message(st: &State) -> (String, f32) {
    let text = st.answer.as_ref().map_or(String::new(), |a| a.note.body.trim().to_string());
    (text, PLAYER.0 - 2.0 * 22.0)
}
pub fn reply_size(st: &State, sh: &Shared) -> (f32, f32) {
    let (text, w) = message(st);
    // Six lines at most; the rest is for the program itself.
    let h = if text.is_empty() { 0.0 } else { sh.measure(&text, MESSAGE, 400, Some(w)).1.min(112.0).ceil() + 12.0 };
    (PLAYER.0, 22.0 + 40.0 + 12.0 + h + 42.0 + 20.0)
}
/// A message, and a field to answer it.
pub fn reply(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(a) = &st.answer else { return };
    let mut r = ui.p.area().inset(22.0, 0.0);
    r.cut_top(22.0);
    r.cut_bottom(20.0);
    let mut head = r.cut_top(40.0);
    ui.sender(&a.note, head.cut_left(40.0));
    head.cut_left(12.0);
    ui.icon_button(head.cut_right(28.0).center(28.0, 28.0), g::CLOSE, tr("Close"), Act::Close);
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), g::WINDOW, tr("Open the chat"), Act::ReplyThere);
    let app = if a.note.title.is_empty() { "" } else { &a.note.app };
    let (sub, col) = match a.stage {
        Answering::Writing => (app, c.dim),
        Answering::Sending => (tr("Sending…"), c.dim),
        Answering::Failed => (tr("Not sent. Open the chat to answer"), c.bad),
    };
    ui.text(if a.note.title.is_empty() { &a.note.app } else { &a.note.title }, rect(head.x, head.y, head.w - 6.0, 21.0), 14.5, 600, c.text);
    ui.text(sub, rect(head.x, head.y + 20.0, head.w - 6.0, 18.0), 12.5, 400, col);
    let mut low = r.cut_bottom(42.0);
    r.cut_top(12.0);
    r.cut_bottom(12.0);
    ui.p.clip(r);
    ui.p.text(&message(st).0, r, smooth_compose::TextStyle { size: MESSAGE, weight: 400, align: Align::Left, color: c.text, wrap: true });
    ui.p.unclip();
    let send = low.cut_right(42.0);
    low.cut_right(8.0);
    ui.field(low, Field::Reply, tr("Write an answer…"), None, 13.5);
    let ready = a.stage != Answering::Sending && !st.draft(Field::Reply).trim().is_empty();
    ui.p.fill(send, 14.0, if ready { c.accent } else { c.track });
    ui.p.icon(g::SEND, send, 15.0, if ready { c.on_accent } else { c.faint });
    ui.spot(send, tr("Send"), 14.0, Act::Submit(Field::Reply));
}

fn media(ui: &mut Ui, card: Rect, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let tint = music_color(st);
    ui.p.fill_gradient(card, 18.0, &[(0.0, tint.alpha(0.26)), (1.0, tint.alpha(0.07))], true);
    let mut a = r.inset(12.0, 12.0);
    let cover = a.cut_left(92.0);
    if t.playing {
        // It moves behind the words.
        ui.out.wave = Some((rect(a.x + 14.0, r.y + 8.0, a.w - 14.0, r.h - 16.0), tint.alpha(0.17)));
    }
    match &st.cover {
        Some(k) if st.cfg.look.vinyl && st.look.animations => ui.out.record = Some((cover, k.1.clone(), t.playing)),
        Some(k) => ui.p.image(&k.1, cover, 13.0, 1.0),
        None => {
            ui.p.fill(cover, 13.0, c.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(44.0, 44.0));
        }
    }
    a.cut_left(14.0);
    let mut top = a.cut_top(40.0);
    if t.sources > 1 {
        let b = top.cut_right(30.0);
        ui.icon_button(rect(b.x, b.y, 28.0, 28.0), g::CAST, tr("Another player"), Act::Media(smooth_platform::media::Cmd::Other));
    }
    ui.text(&t.title, rect(top.x, top.y, top.w, 21.0), 14.5, 600, c.text);
    ui.text(if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist }, rect(top.x, top.y + 20.0, top.w, 18.0), 12.5, 400, c.dim);
    let mut keys = a.cut_bottom(32.0);
    let now = t.now();
    if t.duration > 0.0 {
        let line = rect(a.x, a.y + 3.0, a.w, 14.0);
        let bar = rect(line.x, line.cy() - 2.0, line.w, 4.0);
        let v = (now / t.duration) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, tint);
        if t.can_seek {
            ui.p.circle(bar.x + bar.w * v, bar.cy(), 5.0, tint.mix(c.text, 0.3));
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let w = 56.0;
        ui.text(&countdown(now as i64), keys.cut_left(w), 11.5, 400, c.dim);
        ui.right(&countdown(t.duration as i64), keys.cut_right(w), 11.5, 400, c.dim);
    }
    let m = keys.center(128.0, 32.0);
    use smooth_platform::media::Cmd;
    let [p, k, n] = [0.0, 48.0, 96.0].map(|x| rect(m.x + x, m.y, 32.0, 32.0));
    if t.can_prev {
        ui.icon_button(p, g::PREV, tr("Previous"), Act::Media(Cmd::Prev));
    }
    ui.p.circle(k.cx(), k.cy(), 16.0, c.text);
    let ink = if c.dark { smooth_core::color::rgb(0x111114) } else { smooth_core::color::Color::WHITE };
    ui.p.icon(if t.playing { g::PAUSE } else { g::PLAY }, k, 14.0, ink);
    ui.spot(k, if t.playing { tr("Pause") } else { tr("Play") }, 16.0, Act::Media(Cmd::Toggle));
    if t.can_next {
        ui.icon_button(n, g::NEXT, tr("Next"), Act::Media(Cmd::Next));
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(10.0, 9.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, c.accent, c.track);
        a.cut_left(10.0);
        ui.digits("timer", &countdown(left.ceil() as i64), a.cut_left(86.0), Ui::style(20.0, 600, c.text, Align::Left));
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, a, 12.5, 400, c.dim);
        return;
    }
    let focus = a.cut_right(118.0);
    let m = st.cfg.home.focus_minutes;
    ui.button(focus, Some(g::FOCUS), &format!("{} {m}", tr("Focus")), Kind::Primary, Act::Focus);
    a.cut_right(8.0);
    for n in [15, 5] {
        ui.button(a.cut_right(if n > 9 { 62.0 } else { 55.0 }), None, &format!("{n} {}", smooth_core::i18n::unit("min")), Kind::Normal, Act::Timer(n * 60)).label = format!("{} {n} min", tr("Timer"));
        a.cut_right(6.0);
    }
    ui.spot(a, tr("Set a timer"), 10.0, Act::Field(Field::Timer)).role = Role::Field;
    ui.p.icon(g::TIMER, a.cut_left(20.0), 15.0, c.dim);
    a.cut_left(6.0);
    ui.edit(a, Field::Timer, tr("Timer: 1h 30…"), 13.0);
}

/// On one line, as the list shows it.
fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Notes => st.notes.len(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} {}", s / 60, smooth_core::i18n::unit("min")),
        3600..=86399 => format!("{} {}", s / 3600, smooth_core::i18n::unit("h")),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days", ["dzień", "dni", "dni"]),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), 12.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 9.0);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Delete"), Act::StashDelete(i.id));
                if i.pinned {
                    ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.accent);
                }
                ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.text(&title, r, 13.0, 400, c.text);
                } else {
                    ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text);
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
            let [more, clear] = a.center(a.w.min(340.0), 28.0).columns(2, 8.0)[..] else { return };
            ui.button(more, None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
            ui.button(clear, None, tr("Clear everything"), Kind::Quiet, Act::StashClear);
        }
        Tab::Todo => {
            for (i, t) in st.todos.iter().enumerate() {
                let text = flat(&t.text);
                let h = todo_height(ui, &text, a.w);
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                if st.note.is_some_and(|n| n.at == i) {
                    ui.p.fill(hit, 10.0, c.raised);
                }
                ui.spot(hit, &format!("{}: {text}", tr("Show all of it")), 10.0, Act::TodoOpen(i));
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                check(ui, b, t.done);
                ui.spot(b.inset(-6.0, -6.0), &text, 9.0, Act::TodoDone(i)).role = Role::Toggle(t.done);
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::TodoDelete(i));
                let color = if t.done { c.faint } else { c.text };
                if h > 36.0 {
                    ui.p.text(&text, rect(r.x, r.y + 8.0, r.w, h - 16.0), smooth_compose::TextStyle { size: TODO, weight: 400, align: Align::Left, color, wrap: true });
                } else {
                    ui.text(&text, r, TODO, 400, color);
                }
            }
        }
        Tab::Notes => {
            for n in &st.notes {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 1.0, r.w, h - 2.0);
                ui.spot(hit, &format!("{}: {}. {}", n.app, n.title, n.body), 12.0, Act::NoteOpen(n.id));
                r.cut_left(8.0);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                ui.right(&ago(st, n.at), rect(r.right() - 60.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
                ui.text(&n.title, rect(r.x, r.y + 6.0, r.w - 64.0, 20.0), 13.0, 600, c.text);
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                ui.p.text(&body, rect(r.x, r.y + 25.0, r.w, 32.0), smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            }
            ui.button(a.center(170.0, 28.0), None, tr("Clear everything"), Kind::Quiet, Act::NotesClear);
        }
    }
}

fn calendar(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.cfg.general.week_starts_monday;
    let today = st.today();
    let mut head = a.cut_top(34.0);
    let step = |n: i64| Act::Day(if st.month { st.day.add_months(n as i32) } else { st.day.add(n * 7) });
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(30.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = format!("{} {}", month(st.day.m), st.day.y);
    let w = ui.p.measure(&title, 14.0, 600) + 34.0;
    let mut t = head.cut_left(w);
    ui.spot(t.inset(-4.0, 3.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
    ui.p.icon(if st.month { g::UP } else { g::DOWN }, t.cut_right(20.0), 10.0, c.dim);
    ui.text(&title, t, 14.0, 600, c.text);

    let first = if st.month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    ui.out.cuts.push(a.y);
    if st.month {
        ui.out.open = Some((st.day.week_start(monday).days() - first.days()) as f32 / 7.0 * 40.0);
    }
    for week in 0..weeks(st) {
        for (i, r) in a.cut_top(40.0).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(36.0, 36.0);
            if on {
                ui.p.fill(q, 12.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 12.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if st.month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            ui.center(&d.d.to_string(), rect(q.x, q.y - 1.0, q.w, q.h - 4.0), 13.5, 600, col);
            for k in 0..st.agenda(d).len().min(3) {
                let n = st.agenda(d).len().min(3) as f32;
                ui.p.circle(q.cx() + (k as f32 - (n - 1.0) / 2.0) * 5.0, q.bottom() - 6.5, 1.7, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 12.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
    ui.out.cuts.push(a.y);
    a.cut_top(8.0);
    let list = st.agenda(st.day);
    if list.is_empty() {
        ui.text(tr("Nothing planned"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.dim);
    }
    for (i, (start, end, title, place, own)) in list.iter().take(4).enumerate() {
        let mut r = a.cut_top(40.0).inset(0.0, 2.0);
        ui.p.fill(r, 11.0, c.card);
        let all_day = end - start >= 86400 || minutes(*start) == 0 && (own.is_some() || end > start && minutes(*end) == 0);
        let past = if all_day { st.day < today } else { *end.max(start) < st.now };
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        let when = if all_day { tr("All day").to_string() } else { clock(minutes(*start), st.h24()) };
        ui.text(&when, r.cut_left(62.0), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        if i == 3 && list.len() > 4 {
            ui.right(&format!("+{}", list.len() - 4), r.cut_right(34.0).inset(6.0, 0.0), 12.0, 600, c.dim);
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
}
