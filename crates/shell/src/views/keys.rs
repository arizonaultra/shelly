//! What goes with the Windows key: seen for as long as it is held down.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::rect;

const PAD: f32 = 24.0;
const HEAD: f32 = 34.0;
const ROW: f32 = 31.0;
/// How wide the keys and the words beside them are, column by column.
const WIDE: [(f32, f32); 3] = [(116.0, 176.0), (176.0, 192.0), (142.0, 156.0)];
const GAP: f32 = 30.0;

type Line = (String, &'static str);
/// Only what is switched on: the rest does something else, or nothing.
pub fn columns(st: &State) -> [(&'static str, Vec<Line>); 3] {
    let g = &st.cfg.general;
    let some = |v: &[(bool, &str, &'static str)]| v.iter().filter(|l| l.0).map(|l| (l.1.to_string(), l.2)).collect::<Vec<_>>();
    let open = some(&[
        (g.win_key, "Win", tr("Start")),
        (g.win_key, "Win+S", tr("Search")),
        (g.home_key, "Ctrl+Win", tr("Home")),
        (g.files_key, "Win+E", "Shelly Files"),
        (g.clips_key && st.cfg.feeds.clipboard, "Win+V", tr("Clipboard")),
        (g.player_key, "Win+`", tr("Player")),
        (g.win_key, "Win+A", tr("Quick settings")),
        (g.win_key, "Win+B", tr("Background apps")),
        (g.win_key, "Win+1–9", tr("Apps in the dock")),
    ]);
    let windows = some(&[
        (true, "Alt+Tab", tr("Switch windows")),
        (true, "Win+← →", tr("Half of the screen")),
        (true, "Win+Shift+← →", tr("To the other screen")),
        (true, "Win+D", tr("Show the desktop")),
        (g.top_key, "Win+Ctrl+T", tr("Keep on top")),
        (g.top_key, "Win+Ctrl+Shift+T", tr("See-through")),
        (g.layout_keys, "Win+Ctrl+1–9", tr("Remember the layout")),
        (g.layout_keys, "Win+Alt+1–9", tr("Bring the layout back")),
        (true, "Win+L", tr("Lock")),
    ]);
    let mut tiles: Vec<Line> = vec![("Win+Shift+S".into(), tr("Screenshot"))];
    if g.tile_keys {
        tiles.extend(super::quick::letters(st).into_iter().map(|(k, name)| (format!("Win+Shift+{k}"), name)));
    }
    [(tr("Open"), open), (tr("Windows on the screen"), windows), (tr("Tiles"), tiles)]
}
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let rows = columns(st).iter().map(|c| c.1.len()).max().unwrap_or(0);
    let w: f32 = WIDE.iter().map(|w| w.0 + w.1).sum::<f32>() + 2.0 * (GAP + PAD);
    (w.min(ctx.w - 24.0), 2.0 * PAD + HEAD + rows as f32 * ROW)
}
pub fn draw(ui: &mut Ui) {
    let c = ui.c;
    let a = ui.p.area();
    let a = a.inset(PAD, PAD);
    // On a small screen all of it gets narrower together.
    let k = (a.w / (WIDE.iter().map(|w| w.0 + w.1).sum::<f32>() + 2.0 * GAP)).min(1.0);
    let mut x = a.x;
    for ((title, lines), (wk, ww)) in columns(ui.st).into_iter().zip(WIDE) {
        ui.text(title, rect(x, a.y, (wk + ww) * k, 22.0), 13.0, 600, c.dim);
        for (n, (keys, name)) in lines.iter().enumerate() {
            let r = rect(x, a.y + HEAD + n as f32 * ROW, wk * k, ROW);
            let mut at = r.x;
            for key in keys.split('+') {
                let w = (ui.p.measure(key, 11.5, 600) + 13.0).max(24.0);
                let cap = rect(at, r.cy() - 11.0, w, 22.0);
                ui.p.fill(cap, 6.0, c.track);
                ui.center(key, cap, 11.5, 600, c.text);
                at += w + 4.0;
            }
            ui.text(name, rect(r.right() + 6.0, r.y, ww * k - 6.0, r.h), 13.0, 400, c.text);
        }
        x += (wk + ww) * k + GAP;
    }
}
