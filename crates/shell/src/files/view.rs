//! How the file manager looks. Painting also notes what is where, for the pointer.
use super::*;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_core::color::{beside, rgb, Color};
use smooth_core::files::{crumbs, date_text, extension, size_text, Folders};
use smooth_platform::bulk::Mark;

pub const TOP: f32 = 48.0;
pub const FAVS: f32 = 34.0;
pub const GAP: f32 = 8.0;
/// How strong the colour of a label is on its line.
const LABEL: f32 = 0.28;
const SERIES: f32 = 0.17;
pub const ROW: f32 = 28.0;
/// The heading of a group.
pub const GROUP: f32 = 32.0;
pub const TABS: f32 = 36.0;
pub const PATH: f32 = 34.0;
/// So many new folders are seen at once.
const LINES: usize = 10;
const HEAD: f32 = 26.0;
const FOOT: f32 = 26.0;
const FONT: f32 = 13.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Top,
    Tree,
    Pane(usize),
    View,
    /// Closed folders, below the tree.
    Shut,
    Over,
}
pub const PARTS: [Part; 7] = [Part::Top, Part::Tree, Part::Pane(0), Part::Pane(1), Part::View, Part::Shut, Part::Over];

fn tree_width(m: &Model) -> f32 {
    m.saved.tree_width.clamp(140.0, m.w * 0.4)
}
fn view_width(m: &Model) -> f32 {
    m.saved.view_width.clamp(200.0, m.w * 0.5)
}
/// What is drawn of a part that is still sliding: all of it, of which only a piece is seen.
pub fn whole(m: &Model, part: Part, r: Rect) -> Rect {
    let least = match part {
        _ if !m.ease.sliding() => 0.0,
        Part::Tree | Part::Shut => tree_width(m),
        Part::View => view_width(m),
        Part::Pane(_) => 240.0,
        _ => 0.0,
    };
    rect(r.x, r.y, r.w.max(least), r.h)
}
pub fn part_rect(m: &Model, part: Part) -> Option<Rect> {
    let all = rect(0.0, 0.0, m.w, m.h);
    let mut r = all;
    let top = r.cut_top(TOP + FAVS);
    r = rect(r.x + GAP, r.y, (r.w - 2.0 * GAP).max(0.0), (r.h - GAP).max(0.0));
    // On a narrow window the lists come first.
    let s = &m.saved;
    let there = |n, on| m.ease.share(n, on);
    let share = there(0, s.tree);
    let tree = (share > 0.0 && m.w > 620.0).then(|| {
        let t = r.cut_left(tree_width(m) * share);
        r.cut_left(GAP * share);
        t
    });
    // Closed folders have the lower end of it.
    let (tree, shut) = match tree {
        Some(mut t) if s.shut_on && t.h > 300.0 => {
            let low = t.cut_bottom((t.h * s.shut_share).clamp(ROW * 3.0, t.h * 0.7).round());
            t.cut_bottom(GAP);
            (Some(t), Some(low))
        }
        t => (t, None),
    };
    let share = there(2, s.view);
    let view = (share > 0.0 && m.w > 900.0).then(|| {
        let t = r.cut_right(view_width(m) * share);
        r.cut_right(GAP * share);
        t
    });
    let share = there(1, s.dual);
    let two = (share > 0.0).then(|| {
        let half = (r.w - GAP) * s.split.clamp(0.15, 0.85);
        let a = r.cut_left((r.w + (half - r.w) * share).round());
        r.cut_left(GAP * share);
        (a, r)
    });
    match part {
        Part::Top => Some(top),
        Part::Tree => tree,
        Part::Shut => shut,
        Part::View => view,
        Part::Over => Some(all),
        Part::Pane(0) => Some(two.map_or(r, |t| t.0)),
        Part::Pane(_) => two.map(|t| t.1),
    }
}

pub struct PaneLay {
    pub tabs: Rect,
    pub path: Rect,
    pub head: Rect,
    pub body: Rect,
    pub foot: Rect,
}
/// Inside of a list, from its own corner.
pub fn pane_lay(w: f32, h: f32, grid: bool) -> PaneLay {
    let mut r = rect(0.0, 0.0, w, h);
    let tabs = r.cut_top(TABS);
    let path = r.cut_top(PATH);
    let head = r.cut_top(if grid { 4.0 } else { HEAD });
    let foot = r.cut_bottom(FOOT);
    PaneLay { tabs, path, head, body: r, foot }
}
/// Cells of the picture view: how many in a row, and the size of one.
pub fn cells(m: &Model, w: f32) -> (usize, f32, f32) {
    let c = m.saved.cell;
    let n = ((w - 16.0) / (c + 8.0)).floor().max(1.0);
    ((n as usize), (w - 16.0) / n, c * 0.72 + 34.0)
}
/// The part of `r` below `y`.
fn below(r: Rect, y: f32) -> Rect {
    let top = r.y.max(y);
    rect(r.x, top, r.w, (r.bottom() - top).max(0.0))
}
/// How high the rows of a list are, and those of the tree.
pub fn list_row(m: &Model) -> f32 {
    (ROW * m.saved.list_text).round()
}
pub fn tree_row(m: &Model) -> f32 {
    (ROW * m.saved.tree_text).round()
}
/// How many are in one line of a list, and how high that is.
fn lines(m: &Model, tab: &Tab, w: f32) -> (usize, f32) {
    if tab.grid {
        let (n, _, ch) = cells(m, w);
        (n, ch)
    } else {
        (1, list_row(m))
    }
}
/// The runs of rows without a heading between them: from, to, and where the first one of them is.
fn runs(m: &Model, tab: &Tab, w: f32) -> Vec<(usize, usize, f32)> {
    let (per, high) = lines(m, tab, w);
    if tab.heads.is_empty() {
        return vec![(0, tab.rows.len(), 0.0)];
    }
    let mut y = 0.0;
    let ends = tab.heads.iter().skip(1).map(|h| h.row).chain([tab.rows.len()]);
    tab.heads
        .iter()
        .zip(ends)
        .map(|(h, end)| {
            let at = y + GROUP;
            y = at + (end - h.row).div_ceil(per) as f32 * high;
            (h.row, end, at)
        })
        .collect()
}
/// Where a row is, from the top of the list.
pub fn place(m: &Model, tab: &Tab, i: usize, w: f32) -> Rect {
    let (per, high) = lines(m, tab, w);
    let (mut from, mut y) = (0, 0.0);
    for h in tab.heads.iter().take_while(|h| h.row <= i) {
        y += (h.row - from).div_ceil(per) as f32 * high + GROUP;
        from = h.row;
    }
    let i = i - from;
    if !tab.grid {
        return rect(6.0, y + i as f32 * high, w - 12.0, high);
    }
    let cw = cells(m, w).1;
    rect(8.0 + (i % per) as f32 * cw, y + (i / per) as f32 * high, cw, high).inset(3.0, 3.0)
}
pub fn total(m: &Model, tab: &Tab, w: f32) -> f32 {
    let (per, high) = lines(m, tab, w);
    runs(m, tab, w).last().map_or(0.0, |r| r.2 + (r.1 - r.0).div_ceil(per) as f32 * high) + 6.0
}
/// The rows that touch what lies between two heights.
pub fn between(m: &Model, tab: &Tab, w: f32, top: f32, end: f32) -> (usize, usize) {
    let (per, high) = lines(m, tab, w);
    let mut out: Option<(usize, usize)> = None;
    for (from, to, y) in runs(m, tab, w) {
        let a = from + ((top - y) / high).floor().max(0.0) as usize * per;
        let b = (from + ((end - y) / high).ceil().max(0.0) as usize * per).min(to);
        if a < b {
            out = Some((out.map_or(a, |o| o.0), b));
        }
    }
    out.unwrap_or((0, 0))
}
/// The row at this height, or the nearest one.
pub fn row_at(m: &Model, tab: &Tab, w: f32, y: f32) -> usize {
    let (per, high) = lines(m, tab, w);
    let v = runs(m, tab, w);
    let Some(r) = v.iter().rev().find(|r| y >= r.2 - GROUP).or(v.first()) else { return 0 };
    (r.0 + ((y - r.2) / high).max(0.0) as usize * per).min(r.1.saturating_sub(1))
}
/// Size, kind and date, from the right; the narrower the list, the fewer of them.
pub fn columns(m: &Model, tab: &Tab, w: f32) -> Vec<(Col, f32)> {
    let z = m.saved.list_text;
    let c = m.saved.columns.map(|c| c * z);
    // What films say about themselves only where there are some.
    let (film, sound) = if m.saved.films { tab.films } else { (false, false) };
    let all = [(Col::Size, c[0], true), (Col::Length, 72.0 * z, sound), (Col::Frame, 98.0 * z, film), (Col::Fps, 58.0 * z, film), (Col::Kind, c[1], true), (Col::Date, c[2], true)];
    let mut left = w - 190.0 * z;
    let mut out = vec![];
    for k in [Col::Size, Col::Date, Col::Length, Col::Frame, Col::Fps, Col::Kind] {
        let Some(x) = all.iter().find(|x| x.0 == k && x.2) else { continue };
        if left < x.1 {
            break;
        }
        left -= x.1;
        out.push(k);
    }
    all.iter().filter(|x| out.contains(&x.0)).map(|x| (x.0, x.1)).collect()
}

/// The name Windows has for This PC.
const COMPUTER: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";

pub struct Ink<'a, 'b> {
    pub p: &'a mut Painter<'b>,
    pub m: &'a Model,
    pub spots: Vec<(Rect, Hit)>,
    /// How large the words are.
    pub z: f32,
}

fn st(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}

impl Ink<'_, '_> {
    pub fn text(&self, s: &str, r: Rect, col: Color) {
        self.p.text(s, r, st(FONT * self.z, 400, col, Align::Left));
    }
    /// Mark parts of a name before it is written.
    fn hits(&self, s: &str, r: Rect, size: f32, v: &[(usize, usize)], centred: bool) {
        if v.is_empty() {
            return;
        }
        let left = if centred { ((r.w - self.p.measure(s, size, 400)) / 2.0).max(0.0) } else { 0.0 };
        for m in v.iter().flat_map(|h| self.p.shared().marks(s, size, 400, 1e5, *h)) {
            let x = r.x + left + m.x - 1.0;
            let w = (m.w + 2.0).min(r.right() - x);
            if w > 0.0 {
                let a = rect(x, r.cy() - m.h / 2.0, w, m.h);
                self.p.fill(a, 3.5, self.mark().alpha(0.38));
                self.p.stroke(a.inset(0.5, 0.5), 3.5, 1.0, self.mark().alpha(0.75));
            }
        }
    }
    pub fn small(&self, s: &str, r: Rect, col: Color, align: Align) {
        self.p.text(s, r, st(12.0 * self.z, 400, col, align));
    }
    pub fn spot(&mut self, r: Rect, h: Hit) -> bool {
        let over = self.m.hover.as_ref() == Some(&h);
        self.spots.push((r, h));
        over
    }
    /// The same, for what lights up softly: how bright it is.
    pub fn lit(&mut self, r: Rect, h: Hit) -> f32 {
        let over = self.m.hover.as_ref() == Some(&h);
        let k = self.m.ease.glow(&h, over);
        self.spots.push((r, h));
        k
    }
    fn ground(&self) -> Color {
        let pal = &self.m.pal;
        pal.card.alpha(pal.card.a * if pal.dark { 0.5 } else { 0.75 })
    }
    fn card(&self, w: f32, h: f32) {
        self.p.fill(rect(0.0, 0.0, w, h), 10.0, self.ground());
    }
    /// A round-cornered button with a sign and maybe a word. Returns its width.
    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, x: f32, y: f32, h: f32, glyph: char, word: &str, cmd: Cmd, able: bool) -> f32 {
        let pal = self.m.pal;
        let tw = if word.is_empty() { 0.0 } else { self.p.measure(word, 12.5, 400) + 6.0 };
        let r = rect(x, y, 32.0 + tw + if tw > 0.0 { 6.0 } else { 0.0 }, h);
        let lit = self.lit(r, Hit::Do(cmd));
        if able {
            self.p.fill(r, 7.0, pal.track.alpha(pal.track.a * lit));
        }
        let col = if able { pal.text } else { pal.faint.alpha(pal.faint.a * 0.6) };
        self.p.icon(glyph, rect(r.x, r.y, 32.0, h), 15.0, col);
        self.p.text(word, rect(r.x + 31.0, r.y, tw + 4.0, h), st(12.5, 400, col, Align::Left));
        r.w
    }
    /// A switch for a part of the window: a tiny picture of the window with that part filled.
    fn pane_switch(&mut self, x: f32, y: f32, h: f32, cmd: Cmd, on: bool) {
        let pal = self.m.pal;
        let r = rect(x, y, 32.0, h);
        let lit = self.lit(r, Hit::Do(cmd));
        self.p.fill(r, 7.0, pal.track.alpha(pal.track.a * lit));
        let col = if on { pal.text } else { pal.faint };
        let f = r.center(17.0, 13.0);
        self.p.stroke(f, 3.0, 1.2, col);
        let part = match cmd {
            Cmd::Tree => rect(f.x, f.y, 6.0, f.h),
            Cmd::View => rect(f.right() - 6.0, f.y, 6.0, f.h),
            _ => rect(f.cx() - 0.6, f.y, 1.2, f.h),
        };
        self.p.fill(part, if cmd == Cmd::Dual { 0.0 } else { 3.0 }, col);
    }
    /// What takes up the space here: a tiny picture of the map.
    fn map_switch(&mut self, x: f32, y: f32, h: f32, able: bool) {
        let pal = self.m.pal;
        let r = rect(x, y, 32.0, h);
        if able {
            let lit = self.lit(r, Hit::Do(Cmd::Map));
            self.p.fill(r, 7.0, pal.track.alpha(pal.track.a * lit));
        }
        let col = if able { pal.text } else { pal.faint.alpha(pal.faint.a * 0.6) };
        let f = r.center(17.0, 13.0);
        for b in [rect(f.x, f.y, 9.0, f.h), rect(f.x + 10.5, f.y, 6.5, 7.0), rect(f.x + 10.5, f.y + 8.5, 6.5, 4.5)] {
            self.p.stroke(b, 2.0, 1.2, col);
        }
    }
    /// What marks and measures: arrows, bars, edges.
    pub fn mark(&self) -> Color {
        if self.m.saved.contrast {
            beside(self.m.pal.accent, self.m.pal.dark)
        } else {
            self.m.pal.accent
        }
    }
    /// The little arrows: quiet, unless a second colour is wanted.
    fn turning(&self, place: usize, path: &str, open: bool, r: Rect, over: bool) {
        let to = self.m.folds[place].angle(path, self.m.arrow_open(place, path, open));
        self.p.icon_turned('\u{E76C}', r, 9.0, self.arrow(over), to);
    }
    /// Rows that come out of a folder are not seen above its end. `now` is the folder whose rows are
    /// being drawn, `to` that of the next row. Returns where the row may begin.
    fn come_out(&mut self, now: &mut Option<usize>, to: Option<usize>, end: impl Fn(usize) -> f32, all: Rect) -> f32 {
        let top = to.map_or(all.y, |k| end(k).max(all.y));
        if *now != to {
            if now.is_some() {
                self.p.unclip();
            }
            if to.is_some() {
                self.p.clip(rect(all.x, top, all.w, (all.bottom() - top).max(0.0)));
            }
            *now = to;
        }
        top
    }
    fn arrow(&self, over: bool) -> Color {
        let pal = &self.m.pal;
        match (over, self.m.saved.contrast) {
            (true, _) => pal.text,
            (_, true) => self.mark(),
            _ => pal.faint,
        }
    }
    /// The colour of folders and drives that are drawn here.
    fn paper(&self) -> Color {
        let pal = &self.m.pal;
        match self.m.saved.folders {
            Folders::Usual => rgb(0xffcf48),
            Folders::Accent => pal.accent,
            Folders::Grey => rgb(if pal.dark { 0xa3a8b4 } else { 0x7b818e }),
        }
    }
    /// The picture Windows has for a kind of place, if that is what is wanted.
    fn usual(&self, path: &str, r: Rect, faded: f32) -> bool {
        if self.m.saved.folders != Folders::Usual {
            return false;
        }
        let size = if r.h > 30.0 { "big:" } else { "" };
        let shot = self.m.picture(format!("i:{size}{path}"), path);
        if let Some(b) = &shot {
            self.p.image_fit(b, r, faded);
        }
        shot.is_some()
    }
    pub fn folder(&self, r: Rect, k: f32, faded: f32) {
        // One for all of them: folders with a sign of their own would each have to be asked.
        if self.usual(&self.m.plain, r.center(17.0 * k, 17.0 * k), faded) {
            return;
        }
        self.sheet(self.paper(), r, k, faded);
    }
    fn sheet(&self, c: Color, r: Rect, k: f32, faded: f32) {
        let c = c.alpha(faded);
        let f = r.center(16.0 * k, 13.0 * k);
        self.p.fill(rect(f.x, f.y, f.w * 0.46, f.h * 0.5), 2.0 * k, c.alpha(0.55 * faded));
        self.p.fill(rect(f.x, f.y + f.h * 0.18, f.w, f.h * 0.82), 2.2 * k, c.alpha(0.55 * faded));
        self.p.fill(rect(f.x, f.y + f.h * 0.34, f.w, f.h * 0.66), 2.2 * k, c);
    }
    /// A folder in its own colour and with its own sign, if somebody gave it any.
    fn dressed(&self, path: &str, r: Rect, k: f32, faded: f32) {
        let face = self.m.faces.of(path);
        if face.colour > 0 {
            self.sheet(panels::label_color(face.colour), r, k, faded);
        } else {
            self.folder(r, k, faded);
        }
        if face.sign > 0 {
            let f = r.center(16.0 * k, 13.0 * k);
            let front = rect(f.x, f.y + f.h * 0.34, f.w, f.h * 0.66);
            // Dark on light paper, so that it can be read on every colour.
            let on = if face.colour > 0 { panels::label_color(face.colour) } else { self.paper() };
            let ink = if on.contrast(Color::BLACK) > 6.0 { Color::BLACK.alpha(0.72) } else { Color::WHITE };
            self.p.icon(sign(face.sign), front, 7.6 * k, ink.alpha(ink.a * faded));
        }
    }
    fn drive(&self, path: &str, r: Rect, k: f32) {
        if self.usual(path, r.center(17.0 * k, 17.0 * k), 1.0) {
            return;
        }
        let c = if self.m.saved.folders == Folders::Usual { rgb(0xa3a8b4) } else { self.paper() };
        let f = r.center(16.0 * k, 9.0 * k);
        self.p.fill(f, 2.5 * k, c.alpha(0.55));
        self.p.fill(rect(f.right() - 4.6 * k, f.cy() - 1.0 * k, 2.4 * k, 2.0 * k), 1.0 * k, self.m.pal.text);
    }
    /// The desktop, downloads and the like, each with a sign of its own.
    fn home(&self, n: usize, path: &str, r: Rect) {
        if !self.usual(path, r.center(17.0, 17.0), 1.0) {
            let sign = ['\u{E7F4}', '\u{E896}', '\u{E8A5}', '\u{E8B9}', '\u{E714}', '\u{E8D6}'][n.min(5)];
            self.p.icon(sign, r, 15.0, self.paper());
        }
    }
    fn computer(&self, r: Rect, k: f32) {
        if !self.usual(COMPUTER, r.center(17.0 * k, 17.0 * k), 1.0) {
            let c = if self.m.saved.folders == Folders::Usual { rgb(0x4aa8ff) } else { self.paper() };
            self.p.icon('\u{E7F4}', r, 16.0 * k, c);
        }
    }
    pub fn icon(&self, e: &Entry, r: Rect, faded: f32) {
        if smooth_core::files::is_root(&e.path) {
            return self.drive(&e.path, r, r.h / 18.0);
        }
        if e.folder {
            return self.dressed(&e.path, r, r.h / 18.0, faded);
        }
        let ext = extension(&e.name);
        // These have a face of their own; the rest look like their kind.
        let own = ["exe", "lnk", "ico", "url", "scr", "msi", "cur"].contains(&ext.as_str());
        let key = if own { format!("i:{}", e.path) } else { format!("i:.{ext}") };
        match self.m.picture(key, &e.path) {
            Some(b) => self.p.image_fit(&b, r, faded),
            None => self.p.icon('\u{E8A5}', r, r.h * 0.8, self.m.pal.faint),
        }
    }
    /// A field with a caret; `hint` when it is empty and nobody types.
    pub fn field(&mut self, r: Rect, f: &Field, shown: &str, hint: &str) {
        let pal = self.m.pal;
        let typed = self.m.edit.as_ref().filter(|e| &e.0 == f).map(|e| e.1.clone());
        self.p.fill(r, 6.0, if typed.is_some() { pal.track } else { pal.well });
        self.spot(r, Hit::Text(f.clone()));
        let inner = r.inset(8.0, 0.0);
        let Some(t) = typed else {
            let (s, c) = if shown.is_empty() { (hint, pal.faint) } else { (shown, pal.text) };
            return self.text(s, inner, c);
        };
        self.p.stroke(r.inset(0.6, 0.6), 6.0, 1.2, pal.accent);
        if t.is_empty() {
            self.text(hint, inner, pal.faint);
        }
        let at = |s: &Ink, n: usize| s.p.measure(&t.before(n), FONT, 400);
        let slide = text_slide(self.p.shared(), &t, inner.w);
        let (a, b) = t.selection();
        self.p.clip(inner.inset(-1.0, 0.0));
        let (xa, xb, xc) = (at(self, a), at(self, b), at(self, t.caret));
        if a != b {
            self.p.fill(rect(inner.x + xa - slide, r.cy() - 9.0, xb - xa, 18.0), 3.0, pal.accent.alpha(0.42));
        }
        self.text(&t.text, rect(inner.x - slide, r.y, 1e4, r.h), pal.text);
        if self.m.blink {
            self.p.fill(rect(inner.x + xc - slide - 0.5, r.cy() - 8.5, 1.5, 17.0), 0.0, pal.accent);
        }
        self.p.unclip();
    }
    fn scrollbar(&mut self, body: Rect, total: f32, at: f32, h: Hit) {
        if total <= body.h {
            return;
        }
        let r = thumb(body, total, at);
        let over = self.spot(rect(body.right() - 12.0, body.y, 12.0, body.h), h);
        let pal = self.m.pal;
        self.p.fill(if over { rect(r.x - 2.0, r.y, r.w + 2.0, r.h) } else { r }, 3.0, if over { pal.dim } else { pal.faint.alpha(pal.faint.a * 0.7) });
    }
}
/// How far a long text is pushed to the left, so that the caret stays in sight.
pub fn text_slide(sh: &smooth_compose::painter::Shared, t: &TextBox, w: f32) -> f32 {
    (sh.measure(&t.before(t.caret), FONT, 400, None).0 - w + 2.0).max(0.0)
}
pub fn text_at(sh: &smooth_compose::painter::Shared, t: &TextBox, x: f32) -> usize {
    sh.char_at(&t.text, FONT, 400, x)
}
/// Where in the whole list the files are that have what is being typed.
fn ticks(i: &Ink, b: Rect, tab: &Tab, w: f32) {
    let all = total(i.m, tab, w).max(b.h);
    let mut last = -9.0;
    for k in i.m.fitting() {
        let y = b.y + place(i.m, tab, k, w).cy() / all * b.h;
        // Hundreds of them in one place are one.
        if y - last >= 1.5 {
            i.p.fill(rect(b.right() - 9.0, y - 1.0, 8.0, 2.0), 1.0, i.mark());
            last = y;
        }
    }
}
/// What is being typed to find a file, and how many have it.
fn finder(i: &Ink, b: Rect) {
    let (m, pal) = (i.m, &i.m.pal);
    let v = m.fitting();
    let at = m.tab().index(&m.tab().focus).and_then(|f| v.iter().position(|x| *x == f));
    let count = match (v.len(), at) {
        (0, _) => t("no such file", "нет такого").to_string(),
        (n, Some(k)) => format!("{} {} {n}", k + 1, t("of", "из")),
        (n, None) => n.to_string(),
    };
    // A space at the end shows, too.
    let typed = m.find.replace(' ', "\u{a0}");
    let (tw, cw) = (i.p.measure(&typed, FONT, 600), i.p.measure(&count, 12.0, 400));
    let hint = if v.len() > 1 { "↑ ↓" } else { "" };
    let hw = if hint.is_empty() { 0.0 } else { i.p.measure(hint, 12.0, 400) + 12.0 };
    let w = (34.0 + tw + 14.0 + cw + hw + 14.0).min(b.w - 24.0);
    let mut r = rect(b.cx() - w / 2.0, b.bottom() - 44.0, w, 34.0);
    let sheet = if pal.dark { pal.solid.mix(Color::WHITE, 0.05) } else { pal.solid };
    i.p.fill(r, 17.0, sheet);
    i.p.stroke(r.inset(0.5, 0.5), 17.0, 1.0, if v.is_empty() { pal.bad } else { i.mark() });
    i.p.icon('\u{E721}', r.cut_left(34.0), 13.0, pal.dim);
    r.cut_right(14.0);
    i.small(hint, r.cut_right(hw), pal.faint, Align::Right);
    i.small(&count, r.cut_right(cw + 2.0), if v.is_empty() { pal.bad } else { pal.dim }, Align::Right);
    r.cut_right(8.0);
    i.p.text(&typed, r, st(FONT, 600, pal.text, Align::Left));
}
pub fn thumb(body: Rect, total: f32, at: f32) -> Rect {
    let h = (body.h * body.h / total).max(30.0);
    let y = body.y + (body.h - h) * (at / (total - body.h).max(1.0)).clamp(0.0, 1.0);
    rect(body.right() - 7.0, y, 4.0, h)
}

pub fn draw(part: Part, m: &Model, p: &mut Painter, r: Rect) -> Vec<(Rect, Hit)> {
    let mut i = Ink { p, m, spots: vec![], z: 1.0 };
    match part {
        Part::Top => top(&mut i, r.w),
        Part::Tree => tree(&mut i, r.w, r.h),
        Part::Shut => shut(&mut i, r.w, r.h),
        Part::Pane(n) => pane(&mut i, n, r.w, r.h),
        Part::View => preview(&mut i, r.w, r.h),
        Part::Over => over(&mut i, r.w, r.h),
    }
    i.spots.into_iter().map(|(s, h)| (s.offset(r.x, r.y), h)).collect()
}

pub fn far(m: &Model, p: &mut Painter, w: f32, h: f32) {
    panels::far(&mut Ink { p, m, spots: vec![], z: 1.0 }, w, h);
}

fn top(i: &mut Ink, w: f32) {
    let m = i.m;
    let pal = m.pal;
    i.spots.push((rect(0.0, 0.0, w, TOP), Hit::Caption));
    let tab = m.tab();
    let (y, h) = (9.0, 32.0);
    let mut x = GAP;
    x += i.button(x, y, h, '\u{E72B}', "", Cmd::Back, !tab.back.is_empty());
    x += i.button(x, y, h, '\u{E72A}', "", Cmd::Forward, !tab.fwd.is_empty());
    x += i.button(x, y, h, '\u{E74A}', "", Cmd::Up, !tab.path.is_empty());
    x += i.button(x, y, h, '\u{E72C}', "", Cmd::Refresh, true) + 7.0;
    let any = !tab.sel.is_empty();
    let real = !tab.path.is_empty() || tab.found.is_some();
    let right = w - 3.0 * 46.0 - 8.0 * 32.0 - 24.0;
    let buttons = [
        ('\u{E8F4}', t("New folder", "Новая папка"), Cmd::NewFolder, !tab.path.is_empty()),
        ('\u{E8C8}', t("Copy", "Копировать"), Cmd::Copy, any && real),
        ('\u{E8C6}', t("Cut", "Вырезать"), Cmd::Cut, any && real),
        ('\u{E77F}', t("Paste", "Вставить"), Cmd::Paste, !tab.path.is_empty()),
        ('\u{E8AC}', t("Rename", "Переименовать"), Cmd::RenameMany, any && real),
        ('\u{E74D}', t("Delete", "Удалить"), Cmd::Delete, any && real),
        ('\u{E7A7}', t("Undo", "Отменить"), Cmd::Undo, !m.undo.is_empty()),
    ];
    let words: f32 = buttons.iter().map(|b| 44.0 + i.p.measure(b.1, 12.5, 400)).sum();
    // Words when there is room, otherwise the signs alone.
    let wide = x + words + 20.0 < right;
    for (g, word, c, able) in buttons {
        if x + 32.0 < right {
            x += i.button(x, y, h, g, if wide { word } else { "" }, c, able);
        }
    }
    for (g, c, able) in [('\u{E821}', Cmd::Project, !tab.path.is_empty() && tab.found.is_none()), ('\u{E823}', Cmd::Recent, true)] {
        if x + 32.0 < right {
            x += i.button(x, y, h, g, "", c, able);
        }
    }
    if m.saved.dual && x + 74.0 < right {
        x += 7.0;
        x += i.button(x, y, h, '\u{F413}', "", Cmd::CopyTo, any && real);
        i.button(x, y, h, '\u{E8DE}', "", Cmd::MoveTo, any && real);
    }
    let mut x = right + 8.0;
    i.map_switch(x, y, h, !tab.path.is_empty() || m.disk().is_some());
    x += 32.0;
    let grid = tab.grid;
    x += i.button(x, y, h, if grid { '\u{E8FD}' } else { '\u{F0E2}' }, "", if grid { Cmd::Details } else { Cmd::Grid }, true);
    for (c, on) in [(Cmd::Tree, m.saved.tree), (Cmd::Dual, m.saved.dual), (Cmd::View, m.saved.view)] {
        i.pane_switch(x, y, h, c, on);
        x += 32.0;
    }
    x += i.button(x, y, h, '\u{E790}', "", Cmd::Looks, true);
    x += i.button(x, y, h, '\u{E712}', "", Cmd::Tools, true);
    i.button(x, y, h, '\u{E897}', "", Cmd::Help, true);
    for (n, (g, c)) in [('\u{E921}', Hit::Minimize), (if m.maximized { '\u{E923}' } else { '\u{E922}' }, Hit::Maximize), ('\u{E8BB}', Hit::Close)].into_iter().enumerate() {
        let r = rect(w - 46.0 * (3 - n) as f32, 0.0, 46.0, 32.0);
        let close = c == Hit::Close;
        let over = m.hover.as_ref() == Some(&c);
        let lit = i.lit(r, c);
        let col = if close { rgb(0xc42b1c) } else { pal.track };
        i.p.fill(r, 0.0, col.alpha(col.a * lit));
        i.p.icon(
            g,
            r,
            10.0,
            if over && close {
                Color::WHITE
            } else if m.focused {
                pal.text
            } else {
                pal.faint
            },
        );
    }
    // Favourites.
    let row = rect(GAP, TOP - 1.0, w - 2.0 * GAP, FAVS - 6.0);
    i.spots.push((rect(0.0, TOP, w, FAVS), Hit::FavBar));
    let mut x = row.x;
    for (n, f) in m.favs().iter().enumerate() {
        let name = if f.path.is_empty() && f.set.is_none() { t("This PC", "Компьютер") } else { &f.name };
        let fw = (i.p.measure(name, 12.5, 400) + 34.0).min(220.0);
        if x + fw > row.right() - 36.0 {
            let r = rect(row.right() - 32.0, row.y, 32.0, row.h);
            let lit = i.lit(r, Hit::MoreFavs(n));
            i.p.fill(r, 7.0, pal.track.alpha(pal.track.a * lit));
            i.p.icon('\u{E712}', r, 13.0, pal.dim);
            break;
        }
        let r = rect(x, row.y, fw, row.h);
        let editing = Field::Fav(n);
        if m.edit.as_ref().is_some_and(|e| e.0 == editing) {
            i.field(rect(x, row.y, fw.max(140.0), row.h), &editing, "", "");
            x += fw.max(140.0) + 4.0;
            continue;
        }
        let here = f.set.is_none() && f.path.eq_ignore_ascii_case(&tab.path);
        let lit = i.lit(r, Hit::Fav(n));
        i.p.fill(r, 7.0, if m.drop == Some(Hit::Fav(n)) { pal.accent.alpha(0.4) } else { pal.card.mix(pal.track, if here { 1.0 } else { lit }) });
        let ic = rect(r.x + 7.0, r.y, 16.0, r.h).center(16.0, 15.0);
        if f.path.is_empty() {
            i.computer(ic, 0.9);
        } else if smooth_core::files::is_root(&f.path) {
            i.drive(&f.path, ic, 0.9);
        } else {
            i.dressed(&f.path, ic, 0.9, 1.0);
        }
        i.p.text(name, rect(r.x + 27.0, r.y, r.w - 31.0, r.h), st(12.5, 400, pal.text, Align::Left));
        x += fw + 4.0;
    }
    if m.favs().is_empty() {
        i.small(t("Drop folders here to keep them at hand", "Перетащи сюда папки, чтобы были под рукой"), row, pal.faint, Align::Left);
    }
}

fn tree(i: &mut Ink, w: f32, h: f32) {
    let m = i.m;
    let pal = m.pal;
    let (row, z) = (tree_row(m), m.saved.tree_text);
    let aside = m.tree_aside.at;
    let mut wide = 0.0f32;
    i.card(w, h);
    i.z = z;
    let body = rect(0.0, 4.0, w, h - 8.0);
    i.spots.push((rect(0.0, 0.0, w, h), Hit::TreeBody));
    let here = &m.tab().path;
    i.p.clip(body);
    let rows = m.lines(TREE);
    let shifts = m.folds[TREE].shifts(&rows);
    let top = (m.tree_scroll.at / row).floor().max(0.0) as usize;
    let (from, to) = shifts.seen(top, top + (body.h / row) as usize + 2, rows.len());
    let mut under = None;
    // Far inside, the steps get smaller, so that there is room for the names.
    let deep = m.tree.iter().skip(top).take((body.h / row) as usize + 2).map(|r| r.depth).max().unwrap_or(0);
    let step = ((w * 0.4) / deep.max(1) as f32).clamp(4.0, 14.0) * z;
    let place = |n: usize| body.y + n as f32 * row - m.tree_scroll.at + shifts.of(n);
    for (n, r) in m.tree.iter().enumerate().take(to).skip(from) {
        let y = place(n);
        let hide = i.come_out(&mut under, shifts.under(n), |k| place(k) + row, body);
        if y + row <= hide || y >= body.bottom() {
            continue;
        }
        let a = rect(4.0, y, w - 8.0, row);
        let lit = i.lit(below(a, hide), Hit::Tree(n));
        let on = r.path.eq_ignore_ascii_case(here);
        let to = m.drop == Some(Hit::Tree(n));
        if on || lit > 0.0 || to {
            i.p.fill(
                a.inset(0.0, 1.0),
                6.0,
                if to {
                    pal.accent.alpha(0.4)
                } else if on {
                    pal.accent.alpha(0.24)
                } else {
                    pal.glow.alpha(pal.glow.a * lit)
                },
            );
        }
        let x = a.x + 4.0 + r.depth as f32 * step - aside;
        if r.kids {
            let c = rect(x, y, 18.0 * z, row);
            let over = i.spot(below(c, hide), Hit::TreeArrow(n));
            i.turning(TREE, &r.path, r.open, c, over);
        }
        let ic = rect(x + 20.0 * z, y, 18.0 * z, row).center(18.0 * z, 16.0 * z);
        if smooth_core::files::is_root(&r.path) {
            i.drive(&r.path, ic, z);
        } else if r.path.is_empty() {
            i.computer(ic, z);
            // What is pinned stands apart from the computer.
            if n > 0 {
                i.p.fill(rect(a.x + 6.0, y - 0.5, a.w - 12.0, 1.0), 0.0, pal.line);
            }
        } else if let Some(home) = m.home(&r.path) {
            i.home(home, &r.path, ic);
        } else {
            i.dressed(&r.path, ic, z, if r.hidden { 0.5 } else { 1.0 });
        }
        let pin = r.depth == 0 && !r.path.is_empty() && m.home(&r.path).is_none();
        // Moved aside, a name is written out; otherwise it ends where the tree does.
        let left = x + 43.0 * z;
        let full = i.p.measure(&r.name, FONT * z, 400) + 6.0;
        wide = wide.max(left + aside + full);
        let room = if aside > 0.5 { full } else { a.right() - left - if pin { 58.0 } else { 4.0 } };
        i.text(&r.name, rect(left, y, room, row), if r.hidden { pal.faint } else { pal.text });
        if pin && aside <= 0.5 {
            i.p.icon('\u{E718}', rect(a.right() - 58.0, y, 18.0, row), 10.0, pal.faint);
        }
    }
    if under.is_some() {
        i.p.unclip();
    }
    i.p.unclip();
    i.scrollbar(body, m.tree.len() as f32 * row, m.tree_scroll.at, Hit::TreeBar);
    m.tree_wide.set(wide);
    i.z = 1.0;
    // Stays in its corner while the tree scrolls below it.
    if m.branches() {
        let r = rect(w - 42.0, body.y + 2.0, 28.0, ROW - 4.0);
        let over = i.spot(r, Hit::Do(Cmd::Shut));
        i.p.fill(r, 6.0, pal.solid);
        i.p.fill(r, 6.0, if over { pal.track } else { pal.well });
        for dy in [-3.0, 3.0] {
            i.p.icon('\u{E70E}', rect(r.x, r.y + dy, r.w, r.h), 9.0, if over { pal.text } else { pal.dim });
        }
    }
}

/// Where the closed folders are listed, below their heading.
pub fn shut_body(w: f32, h: f32) -> Rect {
    rect(0.0, 30.0, w, (h - 34.0).max(0.0))
}
fn shut(i: &mut Ink, w: f32, h: f32) {
    let m = i.m;
    let pal = m.pal;
    i.card(w, h);
    let close = rect(w - 30.0, 3.0, 24.0, 24.0);
    i.small(t("Recently closed", "Недавно закрытые"), rect(12.0, 0.0, close.x - 16.0, 30.0), pal.dim, Align::Left);
    let over = i.spot(close, Hit::Do(Cmd::Closed));
    if over {
        i.p.fill(close, 6.0, pal.track);
    }
    i.p.icon('\u{E711}', close, 9.0, if over { pal.text } else { pal.faint });
    let (b, row, z) = (shut_body(w, h), tree_row(m), m.saved.tree_text);
    let list = m.shut();
    if list.is_empty() {
        return i.p.text(
            t("Folders whose tabs you close wait here", "Здесь появятся папки, вкладки которых ты закроешь"),
            rect(12.0, b.y + 2.0, w - 24.0, b.h),
            TextStyle { size: 12.0, weight: 400, align: Align::Left, color: pal.faint, wrap: true },
        );
    }
    i.z = z;
    i.p.clip(b);
    let at = m.shut_scroll.at;
    for (n, p) in list.iter().enumerate().skip((at / row) as usize).take((b.h / row) as usize + 2) {
        let a = rect(4.0, b.y + n as f32 * row - at, w - 8.0, row);
        // Only what is seen can be pressed.
        let seen = rect(a.x, a.y.max(b.y), a.w, a.bottom().min(b.bottom()) - a.y.max(b.y));
        let lit = i.lit(seen, Hit::Closed(n));
        if m.drop == Some(Hit::Closed(n)) {
            i.p.fill(a.inset(0.0, 1.0), 6.0, pal.accent.alpha(0.4));
        } else if lit > 0.0 {
            i.p.fill(a.inset(0.0, 1.0), 6.0, pal.glow.alpha(pal.glow.a * lit));
        }
        let ic = rect(a.x + 8.0, a.y, 18.0 * z, row).center(18.0 * z, 16.0 * z);
        if smooth_core::files::is_root(p) {
            i.drive(p, ic, z);
        } else if let Some(home) = m.home(p) {
            i.home(home, p, ic);
        } else {
            i.dressed(p, ic, z, 1.0);
        }
        let mut r = rect(ic.right() + 7.0, a.y, a.right() - ic.right() - 19.0, row);
        // Many of them have the same name; what they are in tells them apart.
        let (name, up) = (name_of(p), parent(p));
        let up = if name_of(&up).is_empty() { up.as_str() } else { name_of(&up) };
        let full = i.p.measure(name, FONT * z, 400) + 4.0;
        let more = r.w - full - 10.0;
        if more > 36.0 {
            let u = r.cut_right(more.min(i.p.measure(up, 12.0 * z, 400) + 2.0));
            i.small(up, u, pal.faint, Align::Right);
        }
        i.text(name, r, pal.text);
    }
    i.p.unclip();
    i.z = 1.0;
    if list.len() as f32 * row > b.h {
        i.p.fill(thumb(b, list.len() as f32 * row, at), 3.0, pal.faint.alpha(pal.faint.a * 0.7));
    }
}

fn pane(i: &mut Ink, n: usize, w: f32, h: f32) {
    let m = i.m;
    let pal = m.pal;
    let active = m.active == n;
    let pane = &m.panes[n];
    let tab = pane.tab();
    i.card(w, h);
    if active && m.saved.dual {
        i.p.stroke(rect(0.0, 0.0, w, h).inset(0.6, 0.6), 10.0, 1.2, i.mark().alpha(0.6));
    }
    let l = pane_lay(w, h, tab.grid);
    i.spots.push((rect(0.0, 0.0, w, h), Hit::Pane(n)));
    // Tabs share the room there is.
    let room = l.tabs.w - 12.0 - 32.0;
    let (places, end) = pane.places(room);
    let faded = |c: Color, part: f32| c.alpha(c.a * part);
    for q in places {
        let r = rect(6.0 + q.x, 5.0, q.w - 3.0, TABS - 9.0);
        if r.right() > w - 6.0 {
            break;
        }
        // Too narrow yet to be seen.
        if r.w < 4.0 {
            continue;
        }
        let label = |i: &mut Ink, s: &str, on: bool, room: f32| {
            let col = if on { pal.text } else { pal.dim };
            i.p.text(s, rect(r.x + 10.0, r.y, r.w - room, r.h), st(12.5, if on { 600 } else { 400 }, faded(col, q.part), Align::Left));
        };
        let k = match q.slot {
            super::tabs::Slot::Tab(k) => k,
            super::tabs::Slot::Gone(g) => {
                let g = &pane.gone[g];
                if g.on {
                    i.p.fill(r, 7.0, faded(pal.raised, q.part));
                }
                label(i, &g.name, g.on, 14.0);
                continue;
            }
        };
        let on = k == pane.active;
        let over = m.hover == Some(Hit::Tab(n, k));
        let lit = i.lit(r, Hit::Tab(n, k));
        // Those behind have an edge of their own, so that each one can be told from the next.
        i.p.fill(r, 7.0, faded(if on { pal.raised } else { pal.well }, q.part));
        if !on {
            i.p.fill(r, 7.0, faded(pal.glow, q.part * lit));
            i.p.stroke(r.inset(0.5, 0.5), 7.0, 1.0, faded(pal.line, q.part));
        }
        let cross = rect(r.right() - 23.0, r.y, 21.0, r.h);
        let over_x = m.hover == Some(Hit::CloseTab(n, k));
        let shut = r.w > 67.0 && (on || over || over_x) && pane.tabs.len() > 1 && !pane.tabs[k].locked;
        let locked = r.w > 50.0 && pane.tabs[k].locked;
        label(i, &m.title(&pane.tabs[k]), on, if shut || locked { 34.0 } else { 14.0 });
        if locked {
            let over = i.spot(cross, Hit::Unlock(n, k));
            i.p.icon('\u{E72E}', cross, 10.0, faded(if over { pal.text } else { pal.dim }, q.part));
        }
        if shut {
            i.spots.push((cross, Hit::CloseTab(n, k)));
            if over_x {
                i.p.fill(cross.center(18.0, 18.0), 5.0, pal.track);
            }
            i.p.icon('\u{E711}', cross, 9.0, pal.dim);
        }
    }
    let plus = rect((6.0 + end).min(w - 34.0), 5.0, 28.0, TABS - 9.0);
    let lit = i.lit(plus, Hit::NewTab(n));
    i.p.fill(plus, 7.0, pal.glow.alpha(pal.glow.a * lit));
    i.p.icon('\u{E710}', plus, 11.0, pal.dim);

    // The path, and the field that narrows the list down.
    let find = rect(w - 6.0 - (w * 0.3).clamp(90.0, 210.0), l.path.y + 2.0, (w * 0.3).clamp(90.0, 210.0), PATH - 6.0);
    let hint = if w > 520.0 { t("Filter · Enter: in subfolders", "Фильтр · Enter: в подпапках") } else { t("Filter", "Фильтр") };
    i.field(find, &Field::Filter(n), &tab.filter, hint);
    // The dots of the labels: the first three, or the one that is chosen.
    let dots = rect(find.x - 34.0, find.y, 28.0, find.h);
    if i.spot(dots, Hit::Labels(n)) || tab.label > 0 {
        i.p.fill(dots, 6.0, pal.track);
    }
    if tab.label > 0 {
        i.p.circle(dots.cx(), dots.cy(), 5.0, panels::label_color(tab.label));
    } else {
        for id in 1..=3 {
            i.p.circle(dots.cx() + (id as f32 - 2.0) * 7.0, dots.cy(), 2.5, panels::label_color(id));
        }
    }
    let bar = rect(6.0, l.path.y + 2.0, dots.x - 10.0, PATH - 6.0);
    if m.edit.as_ref().is_some_and(|e| e.0 == Field::Path(n)) {
        i.field(bar, &Field::Path(n), "", "");
    } else {
        i.p.fill(bar, 6.0, pal.well);
        i.spots.push((bar, Hit::Path(n)));
        let mut all = vec![(t("This PC", "Компьютер").to_string(), String::new())];
        all.extend(crumbs(&tab.path));
        let here = all.len() - 1;
        all.extend(m.ahead(tab));
        let widths: Vec<f32> = all.iter().enumerate().map(|(k, c)| i.p.measure(&c.0, 12.5, if k == here { 600 } else { 400 }).min(220.0) + 14.0).collect();
        // Where we are matters most, then the next step further in, then the way here.
        let room = bar.w - 26.0;
        let (mut from, mut end, mut sum) = (here, here + 1, widths[here] + 12.0);
        if end < all.len() && sum + widths[end] + 12.0 <= room {
            sum += widths[end] + 12.0;
            end += 1;
        }
        while from > 0 && sum + widths[from - 1] + 12.0 <= room {
            from -= 1;
            sum += widths[from] + 12.0;
        }
        while from == 0 && end < all.len() && sum + widths[end] + 12.0 <= room {
            sum += widths[end] + 12.0;
            end += 1;
        }
        let mut x = bar.x + 3.0;
        for (k, (name, path)) in all.iter().enumerate().take(end).skip(from) {
            let cw = widths[k].min(bar.right() - x - 4.0);
            let r = rect(x, bar.y + 3.0, cw, bar.h - 6.0);
            let hit = Hit::Crumb(n, path.clone());
            let to = m.drop.as_ref() == Some(&hit);
            let over = m.hover.as_ref() == Some(&hit);
            let lit = i.lit(r, hit);
            i.p.fill(r, 5.0, if to { pal.accent.alpha(0.4) } else { pal.track.alpha(pal.track.a * lit) });
            let col = match k {
                _ if k == here => pal.text,
                _ if k > here && !over => pal.dim.alpha(pal.dim.a * 0.5),
                _ => pal.dim,
            };
            i.p.text(name, r.inset(6.0, 0.0), st(12.5, if k == here { 600 } else { 400 }, col, Align::Left));
            x += cw;
            let more = |p: &str| m.dirs.get(p).is_some_and(|d| d.items.iter().any(|e| e.folder));
            if k + 1 < end || (k == here && more(path)) {
                let c = i.arrow(false);
                let a = rect(x, bar.y + 3.0, 12.0, bar.h - 6.0);
                let lit = i.lit(a, Hit::Inside(n, path.clone()));
                i.p.fill(a, 4.0, pal.track.alpha(pal.track.a * lit));
                i.p.icon('\u{E76C}', rect(x, bar.y, 12.0, bar.h), 7.0, if k < here { c } else { c.alpha(c.a * 0.5) });
                x += 12.0;
            }
        }
    }

    let cols = columns(m, tab, w);
    let name_right = w - 12.0 - cols.iter().map(|c| c.1).sum::<f32>();
    if !tab.grid {
        let mut heads = vec![(Col::Name, t("Name", "Имя"), 14.0, name_right)];
        let mut x = name_right;
        for (c, cw) in &cols {
            let s = match c {
                Col::Size => t("Size", "Размер"),
                Col::Kind => t("Type", "Тип"),
                Col::Length => t("Length", "Длина"),
                Col::Frame => t("Frame", "Кадр"),
                Col::Fps => "FPS",
                _ => t("Modified", "Изменён"),
            };
            heads.push((*c, s, x, x + cw));
            x += cw;
        }
        for (k, (c, s, a, b)) in heads.into_iter().enumerate() {
            let r = rect(a, l.head.y, b - a, HEAD);
            let over = i.spot(r, Hit::Head(n, c));
            let col = if over || tab.sort.col == c { pal.text } else { pal.faint };
            let tw = i.p.measure(s, 12.0, 400);
            i.small(s, rect(r.x + 8.0, r.y, r.w - 10.0, r.h), col, Align::Left);
            if tab.sort.col == c && r.w > tw + 26.0 {
                i.p.icon(if tab.sort.down { '\u{E70D}' } else { '\u{E70E}' }, rect(r.x + 10.0 + tw, r.y, 14.0, r.h), 8.0, i.mark());
            }
            if k > 0 {
                let e = rect(r.x - 4.0, r.y, 8.0, r.h);
                let over = matches!(c, Col::Size | Col::Kind | Col::Date) && i.spot(e, Hit::Edge(n, c));
                i.p.fill(rect(r.x, r.y + 7.0, 1.0, r.h - 14.0), 0.0, if over { pal.accent } else { pal.line });
            }
        }
        i.p.fill(rect(8.0, l.head.bottom() - 1.0, w - 16.0, 1.0), 0.0, pal.line);
    }

    // The list itself: only what can be seen.
    let b = l.body;
    i.p.clip(b);
    i.spots.push((b, Hit::Body(n)));
    // What a folder holds comes up when it was just opened. The ground stays as it is.
    let fresh = m.ease.fresh(n);
    if fresh > 0.0 {
        i.p.veil(b, 1.0 - 0.7 * fresh);
    }
    let dir = m.dirs.get(&tab.path);
    if m.drop == Some(Hit::Body(n)) {
        i.p.stroke(b.inset(4.0, 1.0), 8.0, 1.5, pal.accent);
    }
    if tab.rows.is_empty() {
        let s = match (&tab.found, dir) {
            (Some(f), _) if f.running && f.kind != Kind::Twins => t("Searching…", "Ищу…").to_string(),
            (Some(_), _) => t("Nothing found", "Ничего не нашлось").to_string(),
            (_, None) => t("Opening…", "Открываю…").to_string(),
            (_, Some(d)) => match &d.error {
                Some(e) => e.clone(),
                None if !tab.filter.is_empty() || tab.label > 0 => t("Nothing fits the filter", "Под фильтр ничего не подходит").into(),
                None => t("Empty", "Пусто").into(),
            },
        };
        i.p.text(&s, rect(b.x + 16.0, b.y + 12.0, b.w - 32.0, 60.0), TextStyle { size: FONT, weight: 400, align: Align::Center, color: pal.faint, wrap: true });
    }
    let (from, to) = m.seen(n, b.w, b.h);
    let shifts = if tab.grid || tab.found.is_some() { Default::default() } else { m.folds[n].shifts(&m.lines(n)) };
    let (from, to) = shifts.seen(from, to, tab.rows.len());
    let mut under = None;
    let flow = &m.flows[n];
    let spot = |k: usize| {
        let (dx, dy) = if flow.moving() { tab.rows.get(k).map_or((0.0, 0.0), |r| flow.offset(&r.e.path)) } else { (0.0, 0.0) };
        place(m, tab, k, w).offset(dx, dy + b.y - tab.scroll.at + shifts.of(k) + 9.0 * m.ease.fresh(n))
    };
    for (g, h) in tab.heads.iter().enumerate() {
        let r = spot(h.row);
        let r = rect(6.0, r.y - GROUP - if tab.grid { 3.0 } else { 0.0 }, w - 12.0, GROUP);
        if r.bottom() <= b.y || r.y >= b.bottom() {
            continue;
        }
        let over = i.spot(below(r, b.y), Hit::Group(n, g));
        let tw = i.p.measure(&h.name, 12.5, 600);
        i.p.text(&h.name, rect(r.x + 8.0, r.y + 3.0, tw + 4.0, r.h - 3.0), st(12.5, 600, if over { pal.text } else { i.mark() }, Align::Left));
        let count = h.count.to_string();
        let cw = i.p.measure(&count, 12.0, 400);
        i.small(&count, rect(r.x + tw + 16.0, r.y + 3.0, cw + 4.0, r.h - 3.0), pal.faint, Align::Left);
        let x = r.x + tw + cw + 28.0;
        i.p.fill(rect(x, r.cy() + 1.5, (r.right() - 8.0 - x).max(0.0), 1.0), 0.0, pal.line);
    }
    let z = if tab.grid { 1.0 } else { m.saved.list_text };
    let high = list_row(m);
    i.z = z;
    for k in from..to {
        let row = &tab.rows[k];
        let a = spot(k);
        let hide = i.come_out(&mut under, shifts.under(k), |k| spot(k).bottom(), b);
        if a.bottom() <= hide || a.y >= b.bottom() {
            continue;
        }
        let on = tab.sel.contains(&row.e.path);
        let lit = i.lit(below(a, hide), Hit::Row(n, k));
        let into = m.drop == Some(Hit::Row(n, k));
        let bg = a.inset(0.0, if tab.grid { 0.0 } else { 1.0 });
        let label = m.labels.of(&row.e.path);
        let differs = m.diff.as_ref().and_then(|d| d.marks.get(&row.e.path)).copied();
        // Every second group of the same files on a ground of its own.
        if tab.found.as_ref().and_then(|f| f.groups.get(&row.e.path)).is_some_and(|g| g % 2 == 1) {
            i.p.fill(a, 0.0, pal.track.alpha(pal.track.a * 0.6));
        }
        if differs == Some(Mark::Only) {
            i.p.fill(bg, 6.0, pal.good.alpha(0.13));
        }
        // The whole line wears the colour of its label, and what is chosen shines over it.
        if label > 0 {
            i.p.fill(bg, 6.0, panels::label_color(label).alpha(LABEL));
        } else if let Some(hue) = tab.series.get(&row.e.path).filter(|_| differs.is_none()) {
            i.p.fill(bg, 6.0, panels::series_color(*hue).alpha(if pal.dark { SERIES } else { SERIES * 1.6 }));
        }
        if into {
            i.p.fill(bg, 6.0, pal.accent.alpha(0.42));
        } else if on {
            i.p.fill(bg, 6.0, if active && m.focused { pal.accent.alpha(0.26) } else { pal.raised });
        } else {
            i.p.fill(bg, 6.0, pal.glow.alpha(pal.glow.a * lit));
        }
        if on && label > 0 {
            i.p.stroke(bg.inset(0.5, 0.5), 6.0, 1.0, pal.accent.alpha(0.9));
        }
        if active && m.focused && tab.focus.as_ref() == Some(&row.e.path) && !on {
            i.p.stroke(bg.inset(0.5, 0.5), 6.0, 1.0, pal.line);
        }
        let faded = if m.cut.contains(&row.e.path) || row.e.hidden { 0.45 } else { 1.0 } * flow.part(&row.e.path);
        let col = pal.text.alpha(faded);
        let field = Field::Name(row.e.path.clone());
        let editing = active && m.edit.as_ref().is_some_and(|e| e.0 == field);
        if tab.grid {
            let mut pic = rect(a.x + 6.0, a.y + 6.0, a.w - 12.0, a.h - 34.0);
            let mut name = rect(a.x + 4.0, a.bottom() - 27.0, a.w - 8.0, 24.0);
            // How full a drive is, below its name.
            if let Some(d) = m.drives.iter().find(|d| d.path == row.e.path && d.total > 0) {
                let foot = pic.cut_bottom(24.0);
                name = rect(name.x, foot.y, name.w, 20.0);
                let bar = rect(a.x + 14.0, foot.y + 23.0, a.w - 28.0, 5.0);
                full(i, d, bar);
                let s = format!("{} {}", size_text(d.free, m.ru), t("free", "свободно"));
                i.p.text(&s, rect(a.x + 2.0, bar.bottom() + 2.0, a.w - 4.0, 18.0), st(11.0, 400, pal.dim, Align::Center));
            }
            let shot = (!row.e.folder).then(|| m.picture(format!("t:{}:{}", row.e.modified, row.e.path), &row.e.path)).flatten();
            let scrub = m.scrub.as_ref().filter(|s| s.path == row.e.path);
            let there = if scrub.is_some() { faded } else { faded * m.ease.seen(&format!("t:{}:{}", row.e.modified, row.e.path)) };
            match scrub.and_then(|s| s.shot().cloned()).or(shot) {
                // Small ones are signs, not pictures; they are not blown up.
                Some(s) => i.p.image_fit(&s, if s.w.max(s.h) < 200 { pic.center(48.0, 48.0) } else { pic }, there),
                None if row.e.folder => i.icon(&row.e, pic.center(62.0, 62.0), faded),
                None => i.icon(&row.e, pic.center(40.0, 40.0), faded * 0.6),
            }
            if let Some(s) = scrub.filter(|s| s.shots.values().any(|b| b.is_some())) {
                let bar = rect(pic.x, pic.bottom() - 3.0, pic.w, 3.0);
                i.p.fill(bar, 1.5, Color::BLACK.alpha(0.5));
                i.p.fill(rect(bar.x, bar.y, bar.w * (s.k + 1) as f32 / FRAMES as f32, bar.h), 1.5, i.mark());
            }
            if m.notes.of(&row.e.path).is_some() {
                let c = rect(a.right() - 26.0, a.y + 6.0, 20.0, 20.0);
                i.p.fill(c, 10.0, i.mark());
                i.p.icon(NOTE, c, 10.0, pal.on_accent);
            }
            if let Some(d) = differs {
                differ(i, rect(a.x + 4.0, a.y + 4.0, 16.0, 16.0), d);
            }
            let nr = name;
            if editing {
                i.field(nr, &field, "", "");
            } else {
                i.hits(&row.e.name, nr, 12.0, &m.hits(n, &row.e.name), true);
                i.small(&row.e.name, nr, col, Align::Center);
            }
            continue;
        }
        let x = a.x + 4.0 + row.depth as f32 * 18.0 * z;
        if row.e.folder && tab.found.is_none() {
            let c = rect(x, a.y, 18.0 * z, high);
            let over = i.spot(below(c, hide), Hit::Arrow(n, k));
            i.turning(n, &row.e.path, row.open, c, over);
        }
        i.icon(&row.e, rect(x + 20.0 * z, a.y, 18.0 * z, high).center(18.0 * z, 18.0 * z), faded);
        let mut nr = rect(x + 45.0 * z, a.y, name_right - x - 45.0 * z - 6.0, high);
        if let Some(d) = differs {
            differ(i, nr.cut_right(20.0), d);
        }
        if editing {
            i.field(rect(nr.x - 8.0, nr.y + 2.0, nr.w + 10.0, high - 4.0), &field, "", "");
        } else {
            i.hits(&row.e.name, nr, FONT * z, &m.hits(n, &row.e.name), false);
            i.text(&row.e.name, nr, col);
            let note = m.notes.of(&row.e.path);
            let mut used = if tab.found.is_some() || note.is_some() { i.p.measure(&row.e.name, FONT * z, 400) + 14.0 } else { 0.0 };
            if let Some(s) = note.filter(|_| used + 30.0 < nr.w) {
                i.p.icon(NOTE, rect(nr.x + used, nr.y, 14.0, nr.h), 11.0, i.mark());
                used += 19.0;
                i.small(s, rect(nr.x + used, nr.y, nr.w - used, nr.h), pal.dim, Align::Left);
                used += i.p.measure(s, 12.0, 400) + 14.0;
            }
            if tab.found.is_some() && used < nr.w {
                // Where it is, from the folder that was searched.
                let dir = smooth_core::files::parent(&row.e.path);
                let dir = dir.get(tab.path.len()..).unwrap_or("").trim_start_matches('\\');
                i.small(dir, rect(nr.x + used, nr.y, nr.w - used, nr.h), pal.faint, Align::Left);
            }
        }
        if let Some(d) = m.drives.iter().find(|d| d.path == row.e.path && d.total > 0) {
            let first = cols.first().map_or(0.0, |c| c.1);
            let rest: f32 = cols.iter().skip(1).map(|c| c.1).sum();
            let bar = rect(name_right + 8.0, a.cy() - 3.0, (first - 14.0).max(0.0), 6.0);
            full(i, d, bar);
            let s = format!("{} {} {}", size_text(d.free, m.ru), t("free of", "свободно из"), size_text(d.total, m.ru));
            i.small(&s, rect(name_right + first + 8.0, a.y, (rest - 10.0).max(0.0), high), pal.dim, Align::Left);
            continue;
        }
        let mut cx = name_right;
        let film = cols.iter().any(|c| matches!(c.0, Col::Length | Col::Frame | Col::Fps)) && is_media(&row.e.name) && !row.e.folder;
        let film = if film { m.film(&row.e) } else { None };
        for (c, cw) in cols.iter().copied() {
            let r = rect(cx + 8.0, a.y, cw - 14.0, high);
            cx += cw;
            match c {
                Col::Size if row.e.folder => match m.facts.sizes.get(&row.e.path) {
                    Some(s) => i.small(&size_text(*s, m.ru), r, pal.dim, Align::Right),
                    None if m.weighing.contains(&row.e.path) => i.small("…", r, pal.faint, Align::Right),
                    None => {}
                },
                Col::Size => i.small(&size_text(row.e.size, m.ru), r, pal.dim, Align::Right),
                Col::Length | Col::Frame | Col::Fps => {
                    let Some(f) = film else { continue };
                    let s = match c {
                        Col::Length if f.ms > 0 => clock(f.ms),
                        Col::Frame if f.w > 0 => format!("{}×{}", f.w, f.h),
                        Col::Fps if f.fps > 0 => fps_text(f.fps),
                        _ => continue,
                    };
                    i.small(&s, r, pal.dim, Align::Right);
                }
                Col::Kind if !row.e.folder => i.small(&extension(&row.e.name).to_uppercase(), r, pal.faint, Align::Left),
                Col::Kind => i.small(t("Folder", "Папка"), r, pal.faint, Align::Left),
                _ => i.small(&date_text(row.e.modified), r, pal.dim, Align::Left),
            }
        }
    }
    i.z = 1.0;
    if under.is_some() {
        i.p.unclip();
    }
    if let Some((bn, r)) = &m.band {
        if *bn == n {
            let r = r.offset(0.0, b.y - tab.scroll.at);
            i.p.fill(r, 4.0, pal.accent.alpha(0.14));
            i.p.stroke(r, 4.0, 1.0, pal.accent.alpha(0.7));
        }
    }
    if fresh > 0.0 {
        i.p.unveil();
    }
    i.p.unclip();
    if active && !m.find.is_empty() {
        finder(i, b);
    }
    i.scrollbar(b, total(m, tab, w), tab.scroll.at, Hit::Bar(n));
    if active && !m.find.is_empty() {
        ticks(i, b, tab, w);
    }

    let f = rect(l.foot.x + 14.0, l.foot.y, l.foot.w - 28.0, l.foot.h);
    let mut s = m.count(tab);
    if active {
        if let Some(note) = &m.note {
            s = note.clone();
        } else if m.busy > 0 {
            s = format!("{} · {s}", t("Working…", "Выполняю…"));
        }
    }
    let free = m.drives.iter().find(|d| !tab.path.is_empty() && smooth_core::files::within(&tab.path, &d.path) && d.total > 0);
    let free = free.map(|d| format!("{} {}", size_text(d.free, m.ru), t("free", "свободно"))).unwrap_or_default();
    let fw = i.p.measure(&free, 12.0, 400);
    i.small(&s, rect(f.x, f.y, f.w - fw - 12.0, f.h), if active && m.note.is_some() { pal.warn } else { pal.dim }, Align::Left);
    if w > 360.0 {
        i.small(&free, f, pal.faint, Align::Right);
    }
    // What kinds of files there are, as far as there is room for them.
    if tab.types.len() > 1 && !(active && m.note.is_some()) {
        let end = f.right() - if w > 360.0 { fw + 14.0 } else { 0.0 };
        let mut x = f.x + i.p.measure(&s, 12.0, 400) + 16.0;
        for (ext, count) in &tab.types {
            let word = format!("{count} {}", ext.to_uppercase());
            let r = rect(x, f.y + 3.0, i.p.measure(&word, 11.5, 400) + 14.0, f.h - 6.0);
            if r.right() > end {
                break;
            }
            let lit = i.lit(r, Hit::Type(n, ext.clone()));
            i.p.fill(r, 6.0, pal.well.mix(pal.raised, lit));
            i.p.text(&word, r, st(11.5, 400, pal.dim.mix(pal.text, lit), Align::Center));
            x = r.right() + 4.0;
        }
    }
}

/// Where the picture of the preview is, from the corner of that part.
pub fn stage(w: f32, h: f32) -> Rect {
    rect(10.0, 10.0, w - 20.0, (h * 0.55).min(w * 1.2).max(80.0))
}
fn preview(i: &mut Ink, w: f32, h: f32) {
    let m = i.m;
    let pal = m.pal;
    i.card(w, h);
    i.spots.push((rect(0.0, 0.0, w, h), Hit::View));
    let Some(e) = m.shown() else {
        i.small(t("Choose a file to see it here", "Выбери файл, и он появится здесь"), rect(12.0, 0.0, w - 24.0, h), pal.faint, Align::Center);
        return;
    };
    let info = m.info.as_ref().filter(|x| x.path == e.path);
    let media = is_media(&e.name);
    let mut s = stage(w, h);
    let words = info.and_then(|x| x.text.as_ref());
    if let Some(text) = words {
        s.h = h - 130.0;
        i.p.fill(s, 8.0, pal.well);
        i.p.clip(s);
        i.p.text(text, s.inset(10.0, 8.0), TextStyle { size: 12.0, weight: 400, align: Align::Left, color: pal.text, wrap: true });
        i.p.unclip();
    } else if e.folder {
        i.icon(&e, s.center(110.0, 110.0), 1.0);
    } else {
        i.p.fill(s, 8.0, pal.well);
        let still = m.picture(format!("v:{}:{}", e.modified, e.path), &e.path);
        let scrub = m.scrub.as_ref().filter(|x| x.path == e.path && m.play.is_none());
        let there = if scrub.is_some() { 1.0 } else { m.ease.seen(&format!("v:{}:{}", e.modified, e.path)) };
        match scrub.and_then(|x| x.shot().cloned()).or(still) {
            Some(b) if scrub.is_none() && b.w.max(b.h) < 280 => i.p.image_fit(&b, s.center(b.w.min(128) as f32, b.h.min(128) as f32), there),
            Some(b) => i.p.image_fit(&b, s.inset(4.0, 4.0), there),
            None => i.icon(&e, s.center(64.0, 64.0), 0.7),
        }
        if media {
            i.spots.push((s, Hit::Play));
            if let Some(x) = scrub.filter(|x| x.shots.values().any(|b| b.is_some())) {
                let bar = rect(s.x + 8.0, s.bottom() - 9.0, s.w - 16.0, 3.0);
                i.p.fill(bar, 1.5, Color::BLACK.alpha(0.5));
                i.p.fill(rect(bar.x, bar.y, bar.w * (x.k + 1) as f32 / FRAMES as f32, bar.h), 1.5, i.mark());
            } else if m.play.is_none_or(|x| !x.2) {
                let c = s.center(54.0, 54.0);
                i.p.fill(c, 27.0, Color::BLACK.alpha(if m.hover == Some(Hit::Play) { 0.72 } else { 0.5 }));
                i.p.icon('\u{E768}', c.offset(1.5, 0.0), 20.0, Color::WHITE);
            }
        }
    }
    let mut y = s.bottom() + 8.0;
    if media && words.is_none() {
        y += film_bar(i, &e, rect(14.0, y, w - 28.0, 0.0), pal.text, pal.dim, pal.track);
    }
    let nh = i.p.height(&e.name, 14.0, 600, w - 28.0).min(58.0);
    let nr = rect(14.0, y, w - 28.0, nh);
    i.p.clip(nr);
    i.p.text(&e.name, nr, TextStyle { size: 14.0, weight: 600, align: Align::Left, color: pal.text, wrap: true });
    i.p.unclip();
    y += nh + 4.0;
    if let Some(s) = m.notes.of(&e.path) {
        let lh = i.p.height(s, 12.5, 400, w - 66.0).min(68.0);
        let c = rect(14.0, y + 2.0, w - 28.0, lh + 14.0);
        i.p.fill(c, 8.0, i.mark().alpha(0.16));
        i.p.icon(NOTE, rect(c.x + 8.0, c.y + 7.0, 14.0, 16.0), 11.0, i.mark());
        let r = rect(c.x + 28.0, c.y + 7.0, c.w - 38.0, lh);
        i.p.clip(r);
        i.p.text(s, r, TextStyle { size: 12.5, weight: 400, align: Align::Left, color: pal.text, wrap: true });
        i.p.unclip();
        y = c.bottom() + 8.0;
    }
    let mut lines = vec![];
    if let Some(x) = info {
        if !x.kind.is_empty() {
            lines.push(x.kind.clone());
        }
        if !x.facts.is_empty() {
            lines.push(x.facts.join(" · "));
        }
    }
    if !e.folder {
        lines.push(size_text(e.size, m.ru));
    } else if let Some(s) = m.facts.sizes.get(&e.path) {
        lines.push(size_text(*s, m.ru));
    }
    lines.push(date_text(e.modified));
    for s in lines.iter().filter(|s| !s.is_empty()) {
        let lh = i.p.height(s, 12.0, 400, w - 28.0);
        if y + lh > h - 6.0 {
            break;
        }
        i.p.text(s, rect(14.0, y, w - 28.0, lh), TextStyle { size: 12.0, weight: 400, align: Align::Left, color: pal.dim, wrap: true });
        y += lh + 3.0;
    }
}

/// The way through a film, and below it what can be done with it. Returns how high that is.
pub fn film_bar(i: &mut Ink, e: &Entry, r: Rect, text: Color, dim: Color, track: Color) -> f32 {
    let m = i.m;
    // Before it runs its length is known from the list.
    let (at, len, goes) = m.play.unwrap_or((0.0, m.film(e).map_or(0.0, |f| f.ms as f32 / 1000.0), false));
    let clock = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
    let mut line = rect(r.x, r.y, r.w, 22.0);
    let cw = i.p.measure(&clock(len.max(at)), 12.0, 400).max(28.0) + 6.0;
    i.small(&clock(at), line.cut_left(cw), dim, Align::Left);
    i.small(&clock(len), line.cut_right(cw), dim, Align::Right);
    i.spots.push((line, Hit::Seek));
    slide(i, line.inset(6.0, 0.0), if len > 0.0 { at / len } else { 0.0 }, track, m.hover == Some(Hit::Seek));
    let mut keys = rect(r.x, r.y + 26.0, r.w, 32.0);
    let key = |i: &mut Ink, r: Rect, k: FilmKey, glyph: char, size: f32, on: bool| {
        let lit = i.lit(r, Hit::Film(k));
        i.p.fill(r, 8.0, text.alpha(0.12 * lit));
        i.p.icon(glyph, r, size, if on { i.mark() } else { dim.mix(text, lit) });
    };
    // Where there is little room the volume gets a line of its own.
    let two = r.w < 330.0;
    key(i, keys.cut_left(34.0), FilmKey::Go, if goes { '\u{E769}' } else { '\u{E768}' }, 16.0, true);
    for (k, glyph) in [(FilmKey::Stop, '\u{E71A}'), (FilmKey::Back, '\u{E892}'), (FilmKey::On, '\u{E893}')] {
        key(i, keys.cut_left(32.0), k, glyph, 13.0, false);
    }
    key(i, keys.cut_left(32.0), FilmKey::Again, '\u{E8EE}', 13.0, m.saved.again);
    let pace = keys.cut_left(46.0);
    let lit = i.lit(pace, Hit::Film(FilmKey::Pace));
    i.p.fill(pace, 8.0, text.alpha(0.12 * lit));
    let word = format!("{}×", m.pace).replace('.', if m.ru { "," } else { "." });
    i.p.text(&word, pace, st(12.5, 600, if m.pace != 1.0 { i.mark() } else { dim.mix(text, lit) }, Align::Center));
    let mut loud = if two { rect(r.x, r.y + 58.0, r.w, 30.0) } else { keys.cut_right(150.0_f32.min(keys.w - 8.0)) };
    let silent = m.saved.mute || m.saved.loud <= 0.0;
    key(i, loud.cut_left(32.0), FilmKey::Mute, if silent { '\u{E74F}' } else { '\u{E767}' }, 14.0, false);
    i.spots.push((loud, Hit::Loud));
    slide(i, loud.inset(8.0, 0.0), if silent { 0.0 } else { m.saved.loud }, track, m.hover == Some(Hit::Loud));
    if two {
        96.0
    } else {
        66.0
    }
}
fn slide(i: &Ink, r: Rect, k: f32, track: Color, over: bool) {
    let (bar, k) = (rect(r.x, r.cy() - 2.0, r.w, 4.0), k.clamp(0.0, 1.0));
    i.p.fill(bar, 2.0, track);
    i.p.fill(rect(bar.x, bar.y, bar.w * k, 4.0), 2.0, i.mark());
    i.p.circle(bar.x + bar.w * k, bar.cy(), if over { 7.0 } else { 5.5 }, i.mark());
}

const NOTE: char = '\u{E70B}';
/// How much of a drive is taken.
fn full(i: &Ink, d: &Drive, bar: Rect) {
    let part = (1.0 - d.free as f32 / d.total as f32).clamp(0.0, 1.0);
    let round = bar.h / 2.0;
    i.p.fill(bar, round, i.m.pal.track);
    i.p.fill(rect(bar.x, bar.y, (bar.w * part).max(bar.h), bar.h), round, if part > 0.92 { i.m.pal.bad } else { i.mark() });
}
/// What the other side says about a file.
fn differ(i: &Ink, r: Rect, d: Mark) {
    let pal = &i.m.pal;
    match d {
        Mark::Only => i.p.icon('\u{E710}', r, 10.0, pal.good),
        Mark::Differs => i.p.text("≠", r, st(14.0, 600, pal.warn, Align::Center)),
        Mark::Within => i.p.circle(r.cx(), r.cy(), 3.0, pal.warn.alpha(0.7)),
    }
}
fn over(i: &mut Ink, w: f32, h: f32) {
    if i.m.big && i.m.dialog.is_none() {
        return panels::look(i, w, h);
    }
    if i.m.dialog.is_none() {
        panels::strip(i, w, h);
        panels::jobs(i, w, h);
        panels::shelf(i, w, h);
    }
    let m = i.m;
    let pal = m.pal;
    let sheet = if pal.dark { pal.solid.mix(Color::WHITE, 0.05) } else { pal.solid };
    if let Some((card::Tip::Card(c), x, y)) = &m.tip {
        card::paint(i, c, (*x, *y), (w, h), sheet);
    }
    if let Some((card::Tip::Words(s), x, y)) = &m.tip {
        let tw = (i.p.measure(s, 12.0, 400) + 20.0).min(w - 16.0);
        let r = rect(x.min(w - tw - 8.0).max(8.0), if y + 50.0 > h { y - 32.0 } else { y + 20.0 }, tw, 26.0);
        i.p.fill(r, 7.0, sheet);
        i.p.stroke(r.inset(0.5, 0.5), 7.0, 1.0, pal.rim);
        i.small(s, r.inset(10.0, 0.0), pal.text, Align::Left);
    }
    let Some(d) = &m.dialog else { return };
    if let Dialog::Tour(n) = d {
        return tour::draw(i, *n, w, h, sheet);
    }
    i.p.fill(rect(0.0, 0.0, w, h), 8.0, Color::BLACK.alpha(0.45));
    i.spots.push((rect(0.0, 0.0, w, h), Hit::Outside));
    let size: (f32, f32) = match d {
        Dialog::Rename { .. } => (720.0, 574.0),
        Dialog::Sync { .. } => (540.0, 344.0),
        Dialog::Search { .. } => (640.0, 310.0),
        Dialog::Convert { .. } => (520.0, 270.0),
        Dialog::Pattern | Dialog::SetName => (420.0, 150.0),
        Dialog::Note { .. } => (520.0, 176.0),
        Dialog::Clash { plan, .. } => panels::clash_size(plan.clashes.len()),
        Dialog::Jump { found, .. } => (620.0, 116.0 + found.len().clamp(1, panels::PLACES) as f32 * 32.0),
        Dialog::Project { .. } => (520.0, 420.0),
        Dialog::Folders { names, .. } => (460.0, 144.0 + names.len().min(LINES) as f32 * 36.0),
        Dialog::Tour(_) => return,
        Dialog::Map(_) | Dialog::Kit(_) => (w - 40.0, h - 40.0),
        Dialog::Help => (860.0, 72.0 + help().len().div_ceil(2) as f32 * 22.0),
    };
    let mut r = rect(0.0, 0.0, w, h).center(size.0.min(w - 24.0), size.1.min(h - 24.0));
    i.p.fill(r, 14.0, sheet);
    i.p.stroke(r.inset(0.5, 0.5), 14.0, 1.0, pal.rim);
    i.spots.push((r, Hit::Sheet));
    r = r.inset(20.0, 16.0);
    let head = match d {
        Dialog::Rename { items, .. } => format!("{}: {}", t("Rename", "Переименовать"), items.len()),
        Dialog::Pattern => t("Select by pattern", "Выделить по шаблону").into(),
        Dialog::Sync { .. } => t("Make both folders alike", "Синхронизация папок").into(),
        Dialog::Search { .. } => t("Search in this folder and below", "Поиск в этой папке и глубже").into(),
        Dialog::Convert { items, .. } => format!("{}: {}", t("Convert pictures", "Конвертировать картинки"), items.len()),
        Dialog::Folders { .. } => t("New folders", "Новые папки").into(),
        Dialog::Help => t("Keys", "Горячие клавиши").into(),
        Dialog::Tour(_) | Dialog::Map(_) | Dialog::Kit(_) => String::new(),
        Dialog::SetName => t("Save the tabs as a set", "Сохранить вкладки как набор").into(),
        Dialog::Clash { plan, .. } => format!("{}: {}", t("Such names are there already", "Такие имена там уже есть"), plan.clashes.len()),
        Dialog::Jump { .. } => Cmd::Jump.name().into(),
        Dialog::Note { paths } => match paths.as_slice() {
            [one] => format!("{}: {}", t("Note", "Заметка"), smooth_core::files::name_of(one)),
            v => format!("{}: {}", t("Note for files", "Заметка к файлам"), v.len()),
        },
        Dialog::Project { .. } => t("New project", "Новый проект").into(),
    };
    if let Dialog::Map(c) = d {
        return map::draw(i, r, c);
    }
    if let Dialog::Kit(k) = d {
        return kit::draw(i, k);
    }
    i.p.text(&head, r.cut_top(28.0), st(17.0, 600, pal.text, Align::Left));
    r.cut_top(8.0);
    let mut able = true;
    match d {
        Dialog::Help => {
            let lines = help();
            let n = lines.len().div_ceil(2);
            for (k, (keys, what)) in lines.iter().enumerate() {
                let c = rect(r.x + (k / n) as f32 * (r.w / 2.0 + 8.0), r.y + (k % n) as f32 * 22.0, r.w / 2.0 - 8.0, 22.0);
                i.small(keys, rect(c.x, c.y, 130.0, 22.0), pal.accent, Align::Left);
                i.small(what, rect(c.x + 134.0, c.y, c.w - 134.0, 22.0), pal.text, Align::Left);
            }
            return;
        }
        Dialog::Tour(_) | Dialog::Map(_) | Dialog::Kit(_) => return,
        Dialog::Sync { way, exact } => able = panels::sync(i, &mut r, *way, *exact),
        Dialog::Search { q } => able = panels::query(i, &mut r, q),
        Dialog::Convert { items, make } => panels::convert(i, &mut r, items, make),
        Dialog::SetName => {
            let f = r.cut_top(32.0);
            i.field(f, &Field::SetName, "", t("Name", "Имя"));
        }
        Dialog::Note { .. } => {
            let f = r.cut_top(32.0);
            i.field(f, &Field::Note, "", t("final, sent to the client", "финал, отправлено клиенту"));
            r.cut_top(4.0);
            i.small(t("Seen in the list and under the pointer. Empty takes it away", "Видна в списке и при наведении. Пустая убирает заметку"), r.cut_top(20.0), pal.dim, Align::Left);
        }
        Dialog::Clash { plan, answers, first } => panels::clash(i, &mut r, plan, answers, *first),
        Dialog::Jump { found, at } => return panels::jump(i, &mut r, found, *at),
        Dialog::Project { pick, bad, name, .. } => {
            panels::project(i, &mut r, *pick, *bad, name);
            able = !*bad;
        }
        Dialog::Pattern => {
            let f = r.cut_top(32.0);
            i.field(f, &Field::Pattern, "", "*.mp4;*.mov");
        }
        Dialog::Folders { names, bad, .. } => {
            let at = if let Some((Field::Folder(k), _)) = &m.edit { *k } else { 0 };
            let first = (at + 2).min(names.len()).saturating_sub(LINES);
            for (k, s) in names.iter().enumerate().skip(first).take(LINES) {
                let f = r.cut_top(36.0);
                let f = rect(f.x, f.y, f.w, 30.0);
                i.field(f, &Field::Folder(k), s, if k == 0 { t("Name", "Имя") } else { t("One more", "Ещё одна") });
                if bad.get(k) == Some(&true) {
                    i.p.stroke(f.inset(0.6, 0.6), 6.0, 1.2, pal.bad);
                }
            }
            let (s, c) = if bad.contains(&true) {
                (t("This name is taken or cannot be given", "Такое имя уже есть или не подходит"), pal.bad)
            } else {
                (t("One folder to a line. Enter makes them all", "По одной папке на строку. Enter создаёт все"), pal.dim)
            };
            i.small(s, r.cut_top(20.0), c, Align::Left);
            able = m.new_folders().is_some();
        }
        Dialog::Rename { items, rule, new, bad } => {
            let names: Vec<String> = m.saved.rules.iter().map(rule_name).collect();
            panels::kept(i, &mut r, &names, m.saved.rules.iter().position(|x| x == rule), *rule != Rule::default());
            let row = r.cut_top(52.0).columns(2, 12.0);
            let next = r.cut_top(52.0).columns(2, 12.0);
            let boxes = [
                (row[0], 0, t("Find", "Найти"), &rule.find, ""),
                (row[1], 1, t("Replace with", "Заменить на"), &rule.with, ""),
                (next[0], 2, t("New name: * is the old one, ### a number", "Новое имя: * старое имя, ### номер"), &rule.pattern, "*_###"),
                (next[1], 3, t("Numbers begin with", "Нумерация с"), &rule.first, "1"),
            ];
            for (c, n, label, value, hint) in boxes {
                i.small(label, rect(c.x, c.y, c.w, 18.0), pal.dim, Align::Left);
                i.field(rect(c.x, c.y + 19.0, c.w, 28.0), &Field::Rule(n), value, hint);
            }
            let mut c = r.cut_top(34.0);
            for (k, s) in [(Case::Keep, t("As it is", "Как есть")), (Case::Lower, t("lower case", "строчные")), (Case::Upper, t("UPPER CASE", "ЗАГЛАВНЫЕ"))] {
                let b = c.cut_left(i.p.measure(s, 12.5, 400) + 22.0);
                c.cut_left(4.0);
                let b = b.center(b.w, 26.0);
                let lit = i.lit(b, Hit::Case(k));
                let on = rule.case == k;
                i.p.fill(b, 6.0, if on { pal.accent } else { pal.well.mix(pal.track, lit) });
                i.p.text(s, b, st(12.5, 400, if on { pal.on_accent } else { pal.text }, Align::Center));
            }
            let mut list = rect(r.x, r.y + 4.0, r.w, r.h - 50.0);
            i.p.fill(list, 8.0, pal.well);
            list = list.inset(10.0, 6.0);
            let fit = (list.h / 22.0) as usize;
            for (k, e) in items.iter().enumerate().take(if items.len() > fit { fit - 1 } else { fit }) {
                let c = list.cut_top(22.0);
                let half = c.w / 2.0 - 12.0;
                i.small(&e.name, rect(c.x, c.y, half, 22.0), pal.dim, Align::Left);
                i.p.icon('\u{E72A}', rect(c.x + half, c.y, 24.0, 22.0), 9.0, pal.faint);
                let col = if bad[k] {
                    pal.bad
                } else if new[k] == e.name {
                    pal.dim
                } else {
                    pal.text
                };
                i.small(&new[k], rect(c.x + half + 24.0, c.y, half, 22.0), col, Align::Left);
            }
            if items.len() > fit {
                i.small(&format!("+ {}", items.len() + 1 - fit), list.cut_top(22.0), pal.faint, Align::Left);
            }
            able = !bad.contains(&true) && items.iter().zip(new).any(|(a, b)| a.name != *b);
        }
    }
    let mut foot = r.cut_bottom(32.0);
    for (s, h, main) in [(t("OK", "Готово"), Hit::Ok, true), (t("Cancel", "Отмена"), Hit::Cancel, false)] {
        let b = foot.cut_right(100.0);
        foot.cut_right(8.0);
        let lit = i.lit(b, h);
        let bg = if main { pal.accent.alpha(if able { 1.0 - 0.15 * lit } else { 0.3 }) } else { pal.track.mix(pal.raised, lit) };
        i.p.fill(b, 8.0, bg);
        i.p.text(s, b, st(13.0, 600, if main { pal.on_accent } else { pal.text }, Align::Center));
    }
}
