//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Hide, Island, Shape};
use smooth_core::layout::{fit_apps, grow, row, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// How far the glass of a strip reaches past the outermost islands.
const PAD: f32 = 5.0;
/// Below a dock.
const DOCK_GAP: f32 = 6.0;

/// Whether something at that height belongs to the lower edge of the screen.
pub fn low(st: &State, ctx: Ctx, y: f32) -> bool {
    if bar::mac(st) {
        y > ctx.h / 2.0
    } else {
        st.cfg.bar.edge == Edge::Bottom
    }
}
/// Whether the apps are at the lower edge: that is where the bar hides, and how the icons jump.
pub fn apps_low(st: &State) -> bool {
    bar::mac(st) || st.cfg.bar.edge == Edge::Bottom
}
/// What the bar takes of the screen below a dock, where both are at the lower edge.
pub fn under(st: &State) -> f32 {
    if bar::mac(st) && st.cfg.bar.edge == Edge::Bottom {
        bar::TOP_H
    } else {
        0.0
    }
}
/// Whether something at that height belongs to the dock, and not to the bar.
pub fn of_dock(st: &State, ctx: Ctx, y: f32) -> bool {
    bar::mac(st) && y > ctx.h / 2.0 && y < ctx.h - under(st)
}
/// What rests at an edge, the dock or the bar: how far from it, and how high.
fn resting(st: &State, dock: bool) -> (f32, f32) {
    match (bar::mac(st), dock) {
        (true, true) => (under(st) + DOCK_GAP, bar::DOCK_H),
        (true, false) => (0.0, bar::TOP_H),
        _ => (edge(st), bar::PILL_H),
    }
}
/// What a dock takes of the screen.
pub fn dock(st: &State) -> Option<f32> {
    bar::mac(st).then_some(bar::DOCK_H + DOCK_GAP * 2.0)
}

/// The islands lie on one piece of glass.
pub fn joined(st: &State) -> bool {
    st.cfg.bar.shape != Shape::Islands
}
/// Between the islands and the edge of the screen.
fn edge(st: &State) -> f32 {
    if st.cfg.bar.shape == Shape::Full {
        1.0
    } else {
        MARGIN
    }
}
fn gap(st: &State) -> f32 {
    if joined(st) {
        0.0
    } else {
        GAP
    }
}
/// The strip kept free for the bar.
pub fn strip(st: &State) -> f32 {
    match st.cfg.bar.shape {
        Shape::Mac => bar::TOP_H,
        Shape::Full => bar::PILL_H + 2.0,
        _ => bar::PILL_H + MARGIN * 2.0 - 4.0,
    }
}
/// How far from its edge the part that hides reaches.
pub fn depth(st: &State) -> f32 {
    let (margin, h) = resting(st, true);
    margin + h + if bar::mac(st) { 0.0 } else { strip(st) + 4.0 - margin * 2.0 - h }
}
/// The one piece of glass under islands at these places, and its corners.
pub fn slab(st: &State, ctx: Ctx, islands: &[(Island, Rect)]) -> Option<(Rect, f32)> {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let h = bar::PILL_H;
    match st.cfg.bar.shape {
        Shape::Islands => None,
        Shape::Full => Some((rect(0.0, if bottom { ctx.h - strip(st) } else { 0.0 }, ctx.w, strip(st)), 0.0)),
        Shape::Mac => Some((rect(0.0, if bottom { ctx.h - bar::TOP_H } else { 0.0 }, ctx.w, bar::TOP_H), 0.0)),
        Shape::Strip => {
            let left = islands.iter().map(|i| i.1.x).reduce(f32::min)? - PAD;
            let right = islands.iter().map(|i| i.1.right()).reduce(f32::max)? + PAD;
            Some((rect(left, if bottom { ctx.h - MARGIN - h } else { MARGIN }, right - left, h), h / 2.0))
        }
    }
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    if bar::mac(st) {
        return bar_and_dock(st, sh, ctx);
    }
    let order = &st.cfg.bar.order;
    let (gap, margin) = (gap(st), if joined(st) { MARGIN + PAD } else { MARGIN });
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    // The apps take what the others leave.
    let n = st.tasks.len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + gap).sum();
        let (least, room) = (10.0 + bar::slot(st), ctx.w - margin * 2.0 - others);
        ctx.apps = fit_apps(n, bar::slot(st), least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    let mut placed = row(&items, ctx.w, gap);
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, gap, margin);
    }
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - edge(st) - bar::PILL_H / 2.0 } else { edge(st) + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if p.kind == Island::Pill { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::size(st, sh, *ctx, Island::Pill).1,
            _ => bar::H,
        };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// What is before the pill goes to the left, behind the app in front; the rest to the right, with the clock last.
fn bar_and_dock(st: &State, sh: &Shared, ctx: &mut Ctx) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let c = *ctx;
    let sized = |i: Island| (i, bar::size(st, sh, c, i));
    let widgets = |v: &[Island]| v.iter().filter(|i| !i.fixed()).map(|i| sized(*i)).collect::<Vec<_>>();
    let (mut left, mut right) = (widgets(&order[..mid]), widgets(&order[mid..]));
    left.insert(0, sized(Island::Mark));
    right.push(sized(Island::Status));
    let pill = sized(Island::Pill);
    let wide = |v: &[(Island, (f32, f32))]| v.iter().map(|i| i.1 .0).sum::<f32>();
    // Too tight: the widgets furthest from the pill go first.
    while wide(&left) + wide(&right) + pill.1 .0 > ctx.w && left.len() + right.len() > 2 {
        if right.len() == 1 || left.len() > 1 && wide(&left) >= wide(&right) {
            left.remove(1);
        } else {
            right.remove(right.len() - 2);
        }
    }
    let (l, r) = (wide(&left), ctx.w - wide(&right));
    let x = ((ctx.w - pill.1 .0) / 2.0).round().min(r - pill.1 .0).max(l);
    let mut out = vec![];
    for (from, group) in [(0.0, left), (x, vec![pill]), (r, right)] {
        let mut x = from;
        for (i, (w, h)) in group {
            // What is higher than the bar keeps off its edge, on glass of its own.
            let off = if h > bar::TOP_H { 6.0 } else { 0.0 };
            out.push((i, rect(x, if under(st) > 0.0 { ctx.h - off - h } else { off }, w, h)));
            x += w;
        }
    }
    // In the middle of what is free before the pill, for as long as the dock is away. If they do not all
    // find room there, they all go behind it. Only what is too much for either side is on both: it is one
    // island all the same, and the pill lies in its gap.
    ctx.split = (0, 0.0);
    if under(st) > 0.0 && st.cfg.bar.hide != Hide::Never {
        let n = bar::opened(st);
        let end = x + pill.1 .0;
        let (near, far) = (bar::fit_row(x - l - GAP * 2.0), bar::fit_row(r - end - GAP * 2.0));
        let before = if near < n && far >= n { 0 } else { near.min(n) };
        let behind = far.min(n - before);
        let (w, v) = (bar::row(before), bar::row(behind));
        let (a, b) = (((l + x - w) / 2.0).round(), ((end + r - v) / 2.0).round());
        let (from, to) = match (before, behind) {
            (0, _) => (b, b + v),
            (_, 0) => (a, a + w),
            _ => {
                ctx.split = (before, b - a - w + bar::ROW_END * 2.0);
                (a, b + v)
            }
        };
        if before + behind > 0 {
            out.push((Island::Tasks, rect(from, ctx.h - bar::TOP_H, to - from, bar::TOP_H)));
        }
    }
    let slot = bar::slot(st);
    ctx.apps = fit_apps(st.tasks.len(), slot, 10.0 + slot, ctx.w - MARGIN * 2.0);
    let (w, h) = bar::size(st, sh, *ctx, Island::Apps);
    // First, and so the lowest layer: a message in the pill may reach over the dock.
    out.insert(0, (Island::Apps, rect(((ctx.w - w) / 2.0).round(), ctx.h - under(st) - DOCK_GAP - h, w, h)));
    out
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let low = low(st, ctx, from.cy());
    let (margin, h) = resting(st, of_dock(st, ctx, from.cy()));
    let y = if low { from.y.min(ctx.h - margin - h + 3.0) - gap - s.1 } else { from.bottom().max(margin + h - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let low = low(st, ctx, y);
    let zone = dock(st).filter(|_| of_dock(st, ctx, y)).map_or(strip(st), |h| h + under(st));
    if if low { y > ctx.h - zone } else { y < zone } {
        return above(st, ctx, rect(x, if low { ctx.h - zone } else { zone }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

/// What maximised windows keep off: the height of the bar and of the dock. Only what is always there needs its space, and
/// next to a dock the bar is, whatever the dock does.
pub fn reserved(st: &State) -> (Option<f32>, Option<f32>) {
    let (b, stays) = (&st.cfg.bar, st.cfg.bar.hide == Hide::Never);
    let bar = b.reserve_space && (stays || crate::views::bar::mac(st));
    let dock = dock(st).filter(|_| b.reserve_space && stays);
    if under(st) > 0.0 {
        // Two at one edge are one strip to Windows.
        return (bar.then(|| strip(st) + dock.unwrap_or(0.0)), None);
    }
    (bar.then(|| strip(st)), dock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, tongue: Default::default() };
        (Ctx { apps: 0, split: (0, 0.0), monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn windows_keep_off_what_stays() {
        let (_, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.edge = Edge::Top;
        let mut kept = |shape, hide, space| {
            (st.cfg.bar.shape, st.cfg.bar.hide, st.cfg.bar.reserve_space) = (shape, hide, space);
            let (bar, dock) = reserved(&st);
            (bar.is_some(), dock.is_some())
        };
        assert_eq!(kept(Shape::Mac, Hide::Never, true), (true, true));
        // The dock leaves, the bar at the top does not.
        assert_eq!(kept(Shape::Mac, Hide::Covered, true), (true, false));
        assert_eq!(kept(Shape::Mac, Hide::Always, true), (true, false));
        assert_eq!(kept(Shape::Mac, Hide::Covered, false), (false, false));
        assert_eq!(kept(Shape::Islands, Hide::Never, true), (true, false));
        assert_eq!(kept(Shape::Full, Hide::Covered, true), (false, false));
    }
    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.bar.order = Island::ALL.to_vec();
        st.cfg.repair();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn a_strip_holds_all_islands() {
        let sh = shared();
        for (shape, top) in [(Shape::Strip, false), (Shape::Strip, true), (Shape::Full, false), (Shape::Full, true)] {
            for w in [2560.0, 1920.0, 1080.0] {
                let (mut ctx, mut st) = screen(w, 1080.0);
                st.cfg.bar.order = Island::ALL.to_vec();
                st.cfg.repair();
                st.cfg.bar.shape = shape;
                st.cfg.bar.edge = if top { Edge::Top } else { Edge::Bottom };
                let v = islands(&st, &sh, &mut ctx, None);
                let (s, _) = slab(&st, ctx, &v).unwrap();
                assert!(s.x >= 0.0 && s.right() <= w && s.y >= 0.0 && s.bottom() <= ctx.h, "{s:?} on {w}");
                for (i, r) in &v {
                    assert!(r.x >= s.x && r.right() <= s.right() && r.y >= s.y && r.bottom() <= s.bottom(), "{i:?} {r:?} in {s:?}");
                }
                assert!(v.windows(2).all(|p| (p[1].1.x - p[0].1.right()).abs() < 0.01), "nothing between them");
                if shape == Shape::Full {
                    assert_eq!((s.x, s.w, if top { s.y } else { ctx.h - s.bottom() }), (0.0, w, 0.0));
                }
            }
        }
        let (mut ctx, st) = screen(1920.0, 1080.0);
        let v = islands(&st, &sh, &mut ctx, None);
        assert!(slab(&st, ctx, &v).is_none(), "islands have glass of their own");
    }
    #[test]
    fn a_bar_at_the_top_and_a_dock_below() {
        let sh = shared();
        for w in [3440.0, 1920.0, 1366.0, 1080.0, 800.0] {
            let (mut ctx, mut st) = screen(w, 900.0);
            st.cfg.bar.order = Island::ALL.to_vec();
            (st.cfg.bar.shape, st.cfg.bar.edge) = (Shape::Mac, Edge::Top);
            st.cfg.repair();
            let v = islands(&st, &sh, &mut ctx, None);
            let find = |i| v.iter().find(|x| x.0 == i).unwrap().1;
            let (top, dock): (Vec<_>, Vec<&(Island, Rect)>) = v.iter().partition(|i| i.0 != Island::Apps);
            assert!(dock.len() == 1 && find(Island::Apps).y > 800.0 && find(Island::Apps).bottom() <= 900.0);
            assert!(top.iter().all(|i| i.1.bottom() <= bar::TOP_H && i.1.x >= 0.0 && i.1.right() <= w + 0.5), "{top:?} on {w}");
            assert!(top.windows(2).all(|p| p[1].1.x >= p[0].1.right() - 0.5), "{top:?} on {w}");
            assert_eq!((find(Island::Mark).x, find(Island::Status).right().round()), (0.0, w));
            // What opens from above goes down, and the other way round.
            let r = above(&st, ctx, find(Island::Status), (300.0, 200.0), 10.0);
            assert!(r.y >= bar::TOP_H && r.bottom() < 450.0);
            let r = above(&st, ctx, find(Island::Apps), (300.0, 200.0), 10.0);
            assert!(r.bottom() < find(Island::Apps).y && r.y > 450.0);
        }
        // The bar below the dock: neither covers the other, and what opens is above where it came from.
        for w in [3440.0, 1920.0, 1080.0] {
            let (mut ctx, mut st) = screen(w, 900.0);
            (st.cfg.bar.shape, st.cfg.bar.edge) = (Shape::Mac, Edge::Bottom);
            let v = islands(&st, &sh, &mut ctx, None);
            let (glass, _) = slab(&st, ctx, &v).unwrap();
            assert_eq!((glass.y, glass.bottom()), (900.0 - bar::TOP_H, 900.0));
            let dock = v.iter().find(|x| x.0 == Island::Apps).unwrap().1;
            assert!(dock.bottom() < glass.y && of_dock(&st, ctx, dock.cy()));
            for (i, r) in v.iter().filter(|x| x.0 != Island::Apps) {
                assert!(r.y >= glass.y && r.bottom() <= 900.0 && !of_dock(&st, ctx, r.cy()), "{i:?} {r:?}");
            }
            let clock = v.iter().find(|x| x.0 == Island::Status).unwrap().1;
            let r = above(&st, ctx, clock, (300.0, 200.0), 10.0);
            assert!(r.bottom() < glass.y && r.bottom() > dock.y, "next to the bar, not above the dock: {r:?}");
            assert!(above(&st, ctx, dock, (300.0, 200.0), 10.0).bottom() < dock.y);
            assert!(at(&st, ctx, 500.0, 890.0, (200.0, 300.0)).bottom() <= glass.y);
            assert!(depth(&st) >= 900.0 - dock.y);
            st.cfg.bar.hide = Hide::Never;
            assert_eq!(reserved(&st), (Some(strip(&st) + super::dock(&st).unwrap()), None));
            st.cfg.bar.hide = Hide::Covered;
            assert_eq!(reserved(&st), (Some(bar::TOP_H), None));
        }
        // The small apps are between the widgets and the pill, and only where the dock can be away.
        for w in [3440.0, 1920.0, 1080.0] {
            let (mut ctx, mut st) = screen(w, 900.0);
            (st.cfg.bar.shape, st.cfg.bar.edge, st.cfg.bar.hide) = (Shape::Mac, Edge::Bottom, Hide::Covered);
            assert!(islands(&st, &sh, &mut ctx, None).iter().all(|i| i.0 != Island::Tasks), "nothing is open");
            st.tasks = (0..40).map(|n| smooth_core::tasks::Task { id: n.to_string(), windows: vec![n + 1], ..Default::default() }).collect();
            for n in [40, 20, 12, 9, 5] {
                st.tasks.truncate(n);
                // The words in the pill change with the hour, and with them the room there is.
                for hour in 0..24 {
                    st.now = hour * 3600;
                    let v = islands(&st, &sh, &mut ctx, None);
                    let Some(r) = v.iter().find(|i| i.0 == Island::Tasks).map(|i| i.1) else {
                        assert!(w < 1200.0, "no room on {w} at {hour}");
                        continue;
                    };
                    let parts = bar::row_parts(ctx, r);
                    let clear = |r: Rect| v.iter().all(|i| matches!(i.0, Island::Tasks | Island::Apps) || i.1.right() <= r.x || i.1.x >= r.right());
                    assert!(parts.iter().flatten().all(|p| clear(*p)), "{v:?}");
                    let shown: f32 = parts.iter().flatten().map(|p| (p.w - bar::ROW_END * 2.0) / bar::SMALL).sum();
                    if n == 5 && w > 1200.0 {
                        assert_eq!(shown.round(), 5.0, "all of them are to be seen on {w} at {hour}");
                    }
                    let pill = v.iter().find(|i| i.0 == Island::Pill).unwrap().1;
                    assert_eq!(parts[1].is_some(), r.x < pill.x && r.right() > pill.right());
                    // They keep together wherever one side has room for all.
                    let next = v.iter().filter(|i| i.0 != Island::Apps && i.1.x >= pill.right()).map(|i| i.1.x).filter(|x| *x > r.x || r.x < pill.x).fold(w, f32::min);
                    if parts[1].is_some() {
                        assert!(bar::row(n) > next - pill.right() - GAP * 2.0, "{n} are torn apart on {w} at {hour}");
                    }
                }
            }
            st.cfg.bar.hide = Hide::Never;
            assert!(islands(&st, &sh, &mut ctx, None).iter().all(|i| i.0 != Island::Tasks));
        }
        // The mark is no island of the others.
        let (mut ctx, mut st) = screen(1920.0, 900.0);
        st.cfg.bar.order.push(Island::Mark);
        st.cfg.repair();
        assert!(islands(&st, &sh, &mut ctx, None).iter().all(|i| i.0 != Island::Mark));
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}
