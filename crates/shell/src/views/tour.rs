//! The guide: what is where, shown on the bar itself, one thing at a time.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::rect;

/// What each page points at: a part of the bar and, if it is not all of it, the name of a button there.
/// The last page is about no place in particular.
pub const STOPS: [Option<(Island, &str)>; 6] =
    [Some((Island::Apps, "Start")), Some((Island::Apps, "")), Some((Island::Pill, "")), Some((Island::Status, "Quick settings")), Some((Island::Status, "Home")), None];
pub const LAST: u8 = STOPS.len() as u8 - 1;

const KEYS: [(&str, &str); 9] = [
    ("Win", "Start and search"),
    ("Win + E", "Shelly Files, folders and disks"),
    ("Ctrl + Win", "Home panel"),
    ("Win + A", "Quick settings"),
    ("Win + V", "What you copied"),
    ("Win + `", "Player"),
    ("Win + Shift + S", "Screenshot"),
    ("Win + Ctrl + T", "Window on top of others"),
    ("Alt + Tab", "Switch windows"),
];

/// A title, what there is to say, and the key for it.
fn page(n: u8) -> (&'static str, &'static str, &'static str) {
    match n {
        0 => (tr("Start"), tr("Click it, or press the Windows key, and type: an app, a file, a sum, “100 usd” or “note call mum”. Right-click it to shut down or sleep."), "Win"),
        1 => (tr("Your apps"), tr("A click opens an app or brings it back, a right click shows more, and you can drag them into another order. Point at an open one to see its windows."), "Win + 1…9"),
        2 => (tr("What matters now"), tr("Music, a timer, messages and screenshots show up here. Files dropped on it stay on a shelf until you need them."), ""),
        3 => (tr("Quick settings"), tr("Wi-Fi, sound and brightness, and tiles for more: scenes, text from the screen, recording, night colours."), "Win + A"),
        4 => (tr("Time and home"), tr("A click opens the home panel: player, timer, notes, messages and calendar. The gear there leads to all settings."), "Ctrl + Win"),
        _ => (tr("Keys worth knowing"), tr("The rest is in the settings, under Shortcuts. This guide is there too, under About."), ""),
    }
}

const W: f32 = 380.0;
const PAD: f32 = 24.0;
const ROW: f32 = 32.0;

/// Without the keys that are switched off.
fn keys(st: &State) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    let (files, home) = (st.cfg.general.files_key, st.cfg.general.home_key);
    KEYS.iter().filter(move |k| (files || k.0 != "Win + E") && (home || k.0 != "Ctrl + Win"))
}

pub fn size(st: &State, sh: &Shared, n: u8) -> (f32, f32) {
    let w = if n == LAST { 460.0 } else { W };
    let words = sh.measure(page(n).1, 13.5, 400, Some(w - 2.0 * PAD)).1;
    let keys = if n == LAST { keys(st).count() as f32 * ROW + 12.0 } else { 0.0 };
    (w, (PAD + 34.0 + words + keys + 20.0 + 36.0 + 20.0).ceil())
}

fn key(ui: &Ui, k: &str, right: f32, y: f32) {
    let w = ui.p.shared().measure(k, 12.5, 600, None).0.ceil() + 18.0;
    let r = rect(right - w, y - 12.0, w, 24.0);
    ui.p.fill(r, 8.0, ui.c.track);
    ui.center(k, r, 12.5, 600, ui.c.dim);
}

pub fn draw(ui: &mut Ui, n: u8) {
    let c = ui.c;
    let mut a = ui.p.area().inset(PAD, 0.0);
    a.cut_top(PAD);
    a.cut_bottom(20.0);
    let mut foot = a.cut_bottom(36.0);
    let (title, words, short) = page(n);
    let head = a.cut_top(34.0);
    ui.text(title, rect(head.x, head.y, head.w, 24.0), 18.0, 600, c.text);
    if !short.is_empty() && (n != 4 || ui.st.cfg.general.home_key) {
        key(ui, short, head.right(), head.y + 12.0);
    }
    let h = ui.para(words, a, 13.5, c.dim);
    if n == LAST {
        a.cut_top(h + 12.0);
        for (k, what) in keys(ui.st) {
            let r = a.cut_top(ROW);
            ui.text(tr(what), r, 13.5, 400, c.text);
            key(ui, k, r.right(), r.cy());
        }
    }
    for i in 0..=LAST {
        let on = i == n;
        ui.p.fill(rect(foot.x + i as f32 * 11.0 + if i > n { 11.0 } else { 0.0 }, foot.cy() - 3.0, if on { 17.0 } else { 6.0 }, 6.0), 3.0, if on { c.accent } else { c.track });
    }
    let next = foot.cut_right(110.0);
    if n == LAST {
        ui.button(next, None, tr("Done"), Kind::Primary, Act::Close);
    } else {
        ui.button(next, None, tr("Continue"), Kind::Primary, Act::Open(What::Tour(n + 1)));
    }
    foot.cut_right(6.0);
    if n > 0 {
        ui.button(foot.cut_right(84.0), None, tr("Back"), Kind::Quiet, Act::Open(What::Tour(n - 1)));
    } else {
        ui.button(foot.cut_right(110.0), None, tr("Skip"), Kind::Quiet, Act::Close);
    }
}
