//! Alt+Tab: live pictures of every window, numbered, filtered by typing.
use crate::state::*;
use crate::ui::*;
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::tr;
use smooth_core::rect;

const PAD: f32 = 16.0;
const HEAD: f32 = 32.0;

/// Columns and tile size for `n` windows on this screen.
fn grid(n: usize, ctx: Ctx) -> (usize, f32, f32) {
    let n = n.max(1);
    let room = (ctx.w * 0.86 - 2.0 * PAD, ctx.h * 0.74 - 2.0 * PAD);
    let tile = |cols: usize| (room.0 / cols as f32).min(330.0).min((room.1 / n.div_ceil(cols) as f32 - HEAD) * 1.6);
    // As big as possible while everything fits. Several ways to do that: rather wide than tall, and full rows.
    let most = (1..=n.min(9)).map(tile).fold(0.0, f32::max);
    let shape = |cols: usize| {
        let rows = n.div_ceil(cols);
        let wide = cols as f32 * most / (rows as f32 * (most / 1.6 + HEAD));
        (wide / 2.2).ln().abs() + 0.3 * (cols * rows - n) as f32
    };
    let cols = (1..=n.min(9)).filter(|c| tile(*c) > most - 0.5).min_by(|a, b| shape(*a).total_cmp(&shape(*b))).unwrap_or(1);
    (cols, most, most / 1.6 + HEAD)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.switch.len();
    let filter = if st.draft(Field::Filter).is_empty() { 0.0 } else { 40.0 };
    if n == 0 {
        return (380.0, 130.0 + filter);
    }
    let (cols, w, h) = grid(n, ctx);
    ((cols as f32 * w + 2.0 * PAD).max(260.0), n.div_ceil(cols) as f32 * h + 2.0 * PAD + filter)
}

/// What an entry is called: its title, and who comes with it.
pub fn name(st: &State, h: isize) -> String {
    let title = st.wins.iter().find(|w| w.hwnd == h).map(|w| w.title.clone()).unwrap_or_default();
    let with: Vec<_> = st.sides.get(&h).into_iter().flatten().filter(|s| s.0 != h).filter_map(|s| st.owner.get(&s.0)).map(|id| st.app_name(id)).collect();
    if with.is_empty() {
        title
    } else {
        format!("{title}, {} {}", tr("together with"), with.join(", "))
    }
}
/// One colour for all that belong together, and another for the next ones.
const TOGETHER: [Color; 5] = [rgb(0x38bdf8), rgb(0xfb923c), rgb(0x4ade80), rgb(0xf472b6), rgb(0xfacc15)];

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    if !st.draft(Field::Filter).is_empty() {
        let mut f = a.cut_top(34.0);
        a.cut_top(6.0);
        ui.p.icon(g::SEARCH, f.cut_left(28.0), 14.0, c.dim);
        ui.edit(f, Field::Filter, "", 14.0);
    }
    if st.switch.is_empty() {
        return ui.empty(a, g::WINDOW, tr("No windows"), if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    }
    let (cols, w, h) = grid(st.switch.len(), ui.ctx);
    let left = a.cx() - cols as f32 * w / 2.0;
    let place = |i: usize| rect(left + (i % cols) as f32 * w, a.y + (i / cols) as f32 * h, w, h);
    // Groups by the first window of theirs that is here.
    let mut groups: Vec<isize> = vec![];
    let group: Vec<Option<usize>> = st
        .switch
        .iter()
        .map(|x| {
            let key = st.sides.get(x)?.iter().map(|s| s.0).min()?;
            Some(groups.iter().position(|k| *k == key).unwrap_or_else(|| {
                groups.push(key);
                groups.len() - 1
            }))
        })
        .collect();
    // They lie on one piece, which goes on in the next row if it has to.
    let mut i = 0;
    while i < group.len() {
        let mut n = 1;
        if let Some(k) = group[i] {
            while i + n < group.len() && group[i + n] == group[i] && (i + n) % cols != 0 {
                n += 1;
            }
            let col = TOGETHER[k % TOGETHER.len()];
            let col = if st.pal.dark { col } else { col.mix(Color::BLACK, 0.25) };
            let (a, z) = (place(i), place(i + n - 1));
            let r = rect(a.x, a.y, z.right() - a.x, a.h).inset(2.0, 2.0);
            let used = group.get(st.selected) == Some(&Some(k));
            ui.p.fill(r, 18.0, col.alpha(if used { 0.2 } else { 0.11 }));
            ui.p.stroke(r, 18.0, 1.5, col.alpha(if used { 0.95 } else { 0.6 }));
        }
        i += n;
    }
    let mut close = None;
    for (i, hwnd) in st.switch.iter().enumerate() {
        let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
        let id = st.owner.get(hwnd).cloned().unwrap_or_default();
        let r = place(i).inset(5.0, 5.0);
        let on = i == st.selected;
        if on {
            ui.out.ring = Some((r, 15.0));
        }
        let s = ui.spot(r, &name(st, *hwnd), 15.0, Act::Window(*hwnd));
        s.role = Role::Radio(on);
        s.glow = None;
        let mut t = rect(r.x + 9.0, r.y + 4.0, r.w - 13.0, 22.0);
        ui.picture(&IconRef::App(id.clone()), t.cut_left(18.0).center(17.0, 17.0));
        t.cut_left(7.0);
        if on {
            close = Some((t.cut_right(24.0).center(24.0, 24.0), *hwnd));
        } else if i < 9 {
            ui.center(&(i + 1).to_string(), t.cut_right(18.0), 11.0, 600, c.faint);
        }
        // A small plan of the screen: where in it this one is.
        if let (Some(v), Some(k)) = (st.sides.get(hwnd), group[i]) {
            t.cut_right(3.0);
            let plan = t.cut_right(24.0).center(24.0, 14.0);
            let col = TOGETHER[k % TOGETHER.len()];
            for (h, p) in v {
                let part = rect(plan.x + p.x * plan.w, plan.y + p.y * plan.h, p.w * plan.w, p.h * plan.h).inset(0.75, 0.75);
                ui.p.fill(part, 2.5, if h == hwnd { col } else { col.alpha(0.28) });
            }
            t.cut_right(5.0);
        }
        ui.text(&win.title, t, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        let shot = rect(r.x + 6.0, r.y + 29.0, r.w - 12.0, r.h - 35.0);
        ui.p.fill(shot, 10.0, c.card);
        if win.minimized {
            ui.picture(&IconRef::App(id), shot.center(48.0, 48.0));
        } else {
            ui.out.thumbs.push((*hwnd, shot));
        }
    }
    // Last, so that it lies above, and the windows keep their numbers among the places.
    if let Some((r, h)) = close {
        ui.p.fill(r, 12.0, c.track);
        ui.p.icon(g::CLOSE, r, 11.0, c.text);
        ui.spot(r, tr("Close"), 12.0, Act::CloseSwitched(h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn any_number_of_windows_fits_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0)] {
            let ctx = Ctx { apps: 0, split: (0, 0.0), monitor: 0, w, h };
            for n in 1..60 {
                let (cols, tw, th) = grid(n, ctx);
                assert!(cols as f32 * tw + 2.0 * PAD <= w && n.div_ceil(cols) as f32 * th + 2.0 * PAD <= h * 0.8, "{n} on {w}x{h}");
                assert!(tw > 40.0, "{n} on {w}x{h}: {tw}");
            }
        }
    }

    #[test]
    fn wide_rather_than_tall() {
        let ctx = Ctx { apps: 10, split: (0, 0.0), monitor: 1, w: 1920.0, h: 1080.0 };
        let cols = |n| grid(n, ctx).0;
        assert_eq!((cols(1), cols(2), cols(3), cols(4)), (1, 2, 3, 2));
        assert_eq!((cols(5), cols(6), cols(7), cols(8), cols(9)), (3, 3, 4, 4, 3));
    }
}
