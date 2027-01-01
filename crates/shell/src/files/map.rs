//! What takes up the space: the folders with their share, the types of files, and everything as boxes.
use super::view::*;
use super::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::{rgb, Color};
use smooth_core::treemap::Scan;
use std::cmp::Ordering;
use std::collections::HashSet;

pub type Way = Vec<usize>;
#[derive(Default)]
pub struct Chart {
    pub token: u64,
    pub path: String,
    /// Bytes and files found so far.
    pub read: (u64, u64),
    pub all: Option<Scan>,
    /// Leads to the folder that is shown.
    pub way: Way,
    /// What is chosen, seen from the top as well.
    pub pick: Option<Way>,
    pub open: HashSet<Way>,
    /// Only files of this type stand out.
    pub lit: Option<String>,
    /// How much of the disk is free, and how big it is. Only for a whole disk.
    pub room: Option<(u64, u64)>,
    /// The free space has a box too.
    pub free: bool,
    pub list: Scroll,
    pub types: Scroll,
    /// Goes up with everything that changes the boxes.
    pub turn: u64,
    /// They are many: painted once, and shown as a picture until something changes.
    pub shot: Option<Shot>,
}
pub struct Shot {
    pub of: (u64, f32, f32, f32),
    pub all: Rc<Bitmap>,
    pub spots: Vec<(Rect, Hit)>,
}
const LINE: f32 = 24.0;
/// The colours of the types that take the most, in this order.
const INKS: [u32; 12] = [0x5b8def, 0xe07a5f, 0x4fae8a, 0xd9a441, 0x9a78d6, 0x4aa3b8, 0xc96a94, 0x8aa84a, 0xb98056, 0x6f7fc7, 0x5fa86a, 0xc25f5f];

/// A place after the thing at `gone` went away: `None` when it was in there.
fn after(w: &[usize], gone: &[usize]) -> Option<Way> {
    let (last, up) = gone.split_last()?;
    let mut w = w.to_vec();
    if w.len() > up.len() && w.starts_with(up) {
        let k = &mut w[up.len()];
        match (*k).cmp(last) {
            Ordering::Equal => return None,
            Ordering::Greater => *k -= 1,
            Ordering::Less => {}
        }
    }
    Some(w)
}
impl Chart {
    pub fn here(&self) -> Option<&Node> {
        self.all.as_ref()?.top.at(&self.way)
    }
    pub fn node(&self, w: &[usize]) -> Option<&Node> {
        self.all.as_ref()?.top.at(w)
    }
    pub fn path_of(&self, w: &[usize]) -> String {
        let (mut p, mut at) = (self.path.clone(), self.all.as_ref().map(|s| &s.top));
        for k in w {
            let Some(n) = at.and_then(|n| n.kids.get(*k)) else { break };
            p = join(&p, &n.name);
            at = Some(n);
        }
        p
    }
    /// The lines of the list on the left.
    pub fn lines(&self) -> Vec<Way> {
        fn grow(c: &Chart, n: &Node, w: &mut Way, out: &mut Vec<Way>) {
            for (k, kid) in n.kids.iter().enumerate() {
                w.push(k);
                out.push(w.clone());
                if c.open.contains(w) {
                    grow(c, kid, w, out);
                }
                w.pop();
            }
        }
        let mut out = vec![];
        if let Some(n) = self.here() {
            grow(self, n, &mut self.way.clone(), &mut out);
        }
        out
    }
    /// Chooses it and opens the folders above it in the list.
    pub fn choose(&mut self, w: Way) {
        for n in self.way.len() + 1..w.len() {
            self.open.insert(w[..n].to_vec());
        }
        self.pick = Some(w);
    }
    pub fn enter(&mut self, w: Way) {
        self.turn += 1;
        self.way = w;
        self.pick = None;
        self.list.put(0.0);
    }
    /// So many lines up or down.
    pub fn walk(&mut self, by: isize) {
        let v = self.lines();
        if v.is_empty() {
            return;
        }
        let at = self.pick.as_ref().and_then(|p| v.iter().position(|w| w == p));
        let to = at.map_or(0, |i| (i as isize + by).clamp(0, v.len() as isize - 1) as usize);
        self.pick = Some(v[to].clone());
    }
    /// It is no longer on the disk.
    pub fn gone(&mut self, path: &str) {
        let Some(all) = &mut self.all else { return };
        let mut w = vec![];
        let (mut p, mut n) = (self.path.clone(), &all.top);
        while !p.eq_ignore_ascii_case(path) {
            let next = n.kids.iter().enumerate().find(|(_, k)| !k.name.is_empty() && within(path, &join(&p, &k.name)));
            let Some((k, kid)) = next else { return };
            p = join(&p, &kid.name);
            w.push(k);
            n = kid;
        }
        if w.is_empty() {
            return;
        }
        all.take(&w);
        self.turn += 1;
        self.open = self.open.iter().filter_map(|o| after(o, &w)).collect();
        self.pick = self.pick.as_ref().and_then(|o| after(o, &w));
        self.way = after(&self.way, &w).unwrap_or_else(|| w[..w.len() - 1].to_vec());
    }
    pub fn clamp(&mut self, r: Rect) {
        let a = areas(r);
        let list = self.lines().len() as f32 * LINE;
        let types = self.all.as_ref().map_or(0, |s| s.types.len()) as f32 * LINE;
        for (s, long, room) in [(&mut self.list, list, a.list.h), (&mut self.types, types, a.types.h)] {
            let most = (long - room).max(0.0);
            (s.at, s.to) = (s.at.clamp(0.0, most), s.to.clamp(0.0, most));
        }
    }
    /// The chosen line is to be seen.
    pub fn follow(&mut self, r: Rect) {
        if let Some(i) = self.pick.as_ref().and_then(|p| self.lines().iter().position(|w| w == p)) {
            let (y, h) = (i as f32 * LINE, areas(r).list.h);
            self.list.to = self.list.to.min(y).max(y + LINE - h);
        }
        self.clamp(r);
    }
}
pub struct Areas {
    pub top: Rect,
    pub foot: Rect,
    pub list: Rect,
    pub types: Rect,
    pub boxes: Rect,
}
/// Where everything lies in the sheet.
pub fn areas(mut r: Rect) -> Areas {
    let top = r.cut_top(32.0);
    let mut foot = r.cut_bottom(28.0);
    foot.cut_top(6.0);
    r.cut_top(8.0);
    // A narrow window has room for the boxes only.
    let side = if r.w < 720.0 { 0.0 } else { (r.w * 0.36).clamp(320.0, 460.0) };
    let mut left = r.cut_left(side);
    if side > 0.0 {
        r.cut_left(12.0);
    }
    let types = left.cut_bottom((left.h * 0.36).round());
    left.cut_bottom(34.0);
    Areas { top, foot, list: left, types, boxes: r }
}
/// The sheet it is painted on, within the window.
pub fn sheet(w: f32, h: f32) -> Rect {
    rect(0.0, 0.0, w, h).center((w - 40.0).max(80.0), (h - 40.0).max(80.0))
}
pub fn inner(w: f32, h: f32) -> Rect {
    sheet(w, h).inset(20.0, 16.0)
}

fn st(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}
fn node_name(n: &Node) -> String {
    if n.name.is_empty() {
        format!("{} {}", t("Small ones:", "Мелочи:"), n.more)
    } else {
        n.name.clone()
    }
}
fn percent(a: u64, b: u64) -> String {
    let p = a as f64 * 100.0 / b.max(1) as f64;
    if p >= 9.95 || p == 0.0 {
        format!("{p:.0} %")
    } else {
        format!("{p:.1} %").replace('.', t(".", ","))
    }
}
fn number(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}
fn type_name(s: &str) -> String {
    if s.is_empty() {
        t("no extension", "без расширения").into()
    } else {
        format!(".{s}")
    }
}
/// The colour of a type; the many small ones share a grey.
fn ink(pal: &Palette, k: Option<usize>) -> Color {
    let ground = if pal.dark { rgb(0x16181d) } else { Color::WHITE };
    match k.and_then(|k| INKS.get(k)) {
        Some(c) => ground.mix(rgb(*c), if pal.dark { 0.62 } else { 0.7 }),
        None => ground.mix(rgb(0x808794), if pal.dark { 0.38 } else { 0.45 }),
    }
}

/// The boxes alone, for a picture of them.
pub fn only_boxes(i: &mut Ink, w: f32, h: f32, c: &Chart) {
    let Some((all, here)) = c.all.as_ref().zip(c.here()) else { return };
    let mut pen = Pen { c, order: all.types.iter().enumerate().map(|(k, x)| (x.name.as_str(), k)).collect(), left: BOXES };
    nest(i, &mut pen, here, &mut c.way.clone(), rect(0.0, 0.0, w, h), 0);
}
struct Pen<'a> {
    c: &'a Chart,
    order: HashMap<&'a str, usize>,
    left: usize,
}
/// So many boxes at most; nobody could tell more of them apart.
const BOXES: usize = 6000;
fn nest(i: &mut Ink, pen: &mut Pen, n: &Node, way: &mut Way, r: Rect, deep: usize) {
    let pal = i.m.pal;
    let spare = pen.c.room.filter(|_| deep == 0 && way.is_empty() && pen.c.free).map(|r| r.0).filter(|f| *f > 0);
    let mut v: Vec<(Option<usize>, u64)> = n.kids.iter().enumerate().map(|(k, x)| (Some(k), x.size)).collect();
    if let Some(f) = spare {
        let at = v.partition_point(|x| x.1 >= f);
        v.insert(at, (None, f));
    }
    let sizes: Vec<u64> = v.iter().map(|x| x.1).collect();
    let words = if pal.dark { Color::WHITE.alpha(0.9) } else { Color::BLACK.alpha(0.82) };
    for ((k, size), b) in v.into_iter().zip(boxes(&sizes, r)) {
        let gap = if b.w.min(b.h) > 24.0 { 1.0 } else { 0.5 };
        let b = b.inset(gap, gap);
        if b.w < 1.5 || b.h < 1.5 || pen.left == 0 {
            continue;
        }
        pen.left -= 1;
        let Some(k) = k else {
            i.p.fill(b, 6.0, pal.track.alpha(pal.track.a * 0.6));
            if b.w > 90.0 && b.h > 40.0 {
                let c = b.center(b.w - 12.0, 40.0);
                i.p.text(t("Free", "Свободно"), rect(c.x, c.y, c.w, 20.0), st(12.5, 600, pal.dim, Align::Center));
                i.p.text(&size_text(size, i.m.ru), rect(c.x, c.y + 19.0, c.w, 20.0), st(11.5, 400, pal.dim, Align::Center));
            }
            continue;
        };
        let kid = &n.kids[k];
        way.push(k);
        let hit = Hit::Box(way.clone());
        i.spots.push((b, hit));
        let round = (b.w.min(b.h) / 5.0).min(6.0);
        if kid.folder && !kid.kids.is_empty() && b.w > 7.0 && b.h > 7.0 {
            let ground = if pal.dark { Color::WHITE.alpha(0.045) } else { Color::BLACK.alpha(0.05) };
            i.p.fill(b, round, ground);
            let mut inside = b.inset(1.0, 1.0);
            if b.w > 58.0 && b.h > 42.0 {
                let head = rect(b.x + 6.0, b.y + 1.0, b.w - 11.0, 17.0);
                let s = size_text(kid.size, i.m.ru);
                let (nw, sw) = (i.p.measure(&kid.name, 11.5, 600), i.p.measure(&s, 11.0, 400));
                let both = nw + sw + 12.0 < head.w;
                if both {
                    i.p.text(&s, head, st(11.0, 400, words.alpha(0.55), Align::Right));
                }
                i.p.text(&kid.name, head, st(11.5, 600, words.alpha(0.85), Align::Left));
                inside = rect(b.x + 2.0, b.y + 19.0, b.w - 4.0, b.h - 21.0);
            }
            nest(i, pen, kid, way, inside, deep + 1);
        } else {
            let kind = extension(&kid.name);
            let mut c = ink(&pal, if kid.folder || kid.name.is_empty() { None } else { pen.order.get(kind.as_str()).copied() });
            if pen.c.lit.as_ref().is_some_and(|l| kid.name.is_empty() || kid.folder || *l != kind) {
                c = c.alpha(0.18);
            }
            i.p.fill(b, round, c);
            if b.w > 50.0 && b.h > 20.0 {
                let line = rect(b.x + 5.0, b.y + 1.0, b.w - 9.0, 18.0);
                i.p.text(&node_name(kid), line, st(11.0, 400, words, Align::Left));
                if b.h > 38.0 {
                    i.p.text(&size_text(kid.size, i.m.ru), line.offset(0.0, 15.0), st(10.5, 400, words.alpha(0.65), Align::Left));
                }
            }
        }
        way.pop();
    }
}
fn button(i: &mut Ink, r: Rect, glyph: char, on: bool, hit: Hit) {
    let pal = i.m.pal;
    let lit = i.lit(r, hit);
    i.p.fill(r, 7.0, pal.track.alpha(pal.track.a * if on { 1.0 } else { lit }));
    i.p.icon(glyph, r, 13.0, if on { pal.text } else { pal.dim });
}
fn bar(i: &mut Ink, r: Rect, s: Scroll, long: f32) {
    if long > r.h + 0.5 {
        let h = (r.h * r.h / long).max(24.0);
        let y = r.y + (r.h - h) * (s.at / (long - r.h)).clamp(0.0, 1.0);
        i.p.fill(rect(r.right() - 3.0, y, 3.0, h), 1.5, i.m.pal.faint.alpha(i.m.pal.faint.a * 0.6));
    }
}
pub fn draw(i: &mut Ink, r: Rect, c: &Chart) {
    let pal = i.m.pal;
    let ru = i.m.ru;
    let a = areas(r);
    let mut top = a.top;
    let spot = |r: Rect| r.center(30.0, 30.0);
    button(i, spot(top.cut_right(30.0)), '\u{E711}', false, Hit::Cancel);
    button(i, spot(top.cut_right(32.0)), '\u{E72C}', false, Hit::Rescan);
    if c.room.is_some() && c.way.is_empty() {
        button(i, spot(top.cut_right(32.0)), '\u{EDA2}', c.free, Hit::Free);
    }
    button(i, spot(top.cut_right(32.0)), '\u{E8DE}', false, Hit::Ok);
    top.cut_right(12.0);
    if !c.way.is_empty() {
        button(i, spot(top.cut_left(30.0)), '\u{E74A}', false, Hit::Step(c.way.len() - 1));
        top.cut_left(4.0);
    }
    // Where one is; every part leads back there. What has no room goes at the front.
    let first = if is_root(&c.path) { c.path.clone() } else { name_of(&c.path).to_string() };
    let mut names = vec![first];
    names.extend((1..=c.way.len()).filter_map(|n| c.node(&c.way[..n])).map(|n| n.name.clone()));
    let last = names.len() - 1;
    let wide: Vec<f32> = names.iter().map(|s| i.p.measure(s, 15.0, 600) + 14.0).collect();
    let mut from = 0;
    while from < last && wide[from..].iter().map(|w| w + 16.0).sum::<f32>() > top.w {
        from += 1;
    }
    let mut x = top.x;
    for k in from..names.len() {
        let b = rect(x, top.y, wide[k].min((top.right() - x).max(0.0)), top.h);
        if k < last {
            let lit = i.lit(b, Hit::Step(k));
            i.p.fill(b.inset(0.0, 3.0), 7.0, pal.track.alpha(pal.track.a * lit));
        }
        i.p.text(&names[k], b.inset(7.0, 0.0), st(15.0, 600, if k < last { pal.dim } else { pal.text }, Align::Left));
        x += wide[k];
        if k < last {
            i.p.icon('\u{E76C}', rect(x, top.y, 14.0, top.h), 9.0, pal.faint);
            x += 16.0;
        }
    }
    let Some((all, here)) = c.all.as_ref().zip(c.here()) else {
        let m = rect(a.top.x, a.boxes.y, a.top.w, a.boxes.h).center(360.0, 70.0);
        i.p.text(&size_text(c.read.0, ru), rect(m.x, m.y, m.w, 34.0), st(24.0, 600, pal.text, Align::Center));
        let s = format!("{} · {} {}", t("Counting…", "Считаю…"), t("files:", "файлов:"), number(c.read.1));
        i.p.text(&s, rect(m.x, m.y + 36.0, m.w, 22.0), st(13.0, 400, pal.dim, Align::Center));
        // How much of what is used on the disk has been seen.
        if let Some((free, total)) = c.room.filter(|r| r.1 > r.0) {
            let part = (c.read.0 as f32 / (total - free) as f32).min(1.0);
            i.p.fill(rect(m.x, m.y + 66.0, m.w, 4.0), 2.0, pal.track);
            i.p.fill(rect(m.x, m.y + 66.0, m.w * part, 4.0), 2.0, pal.accent);
        }
        return;
    };
    let mut pen = Pen { c, order: all.types.iter().enumerate().map(|(k, x)| (x.name.as_str(), k)).collect(), left: BOXES };
    if here.kids.is_empty() {
        i.p.text(t("There is nothing in here", "Здесь пусто"), a.boxes, st(14.0, 400, pal.dim, Align::Center));
    }
    let from = i.spots.len();
    match &c.shot {
        Some(s) if s.of.0 == c.turn && (s.of.1, s.of.2) == (a.boxes.w, a.boxes.h) => {
            i.p.stamp(&s.all, a.boxes);
            i.spots.extend(s.spots.iter().map(|(r, h)| (r.offset(a.boxes.x, a.boxes.y), h.clone())));
        }
        _ => nest(i, &mut pen, here, &mut c.way.clone(), a.boxes, 0),
    }
    let place = |w: &Way| i.spots[from..].iter().find(|s| matches!(&s.1, Hit::Box(x) if x == w)).map(|s| s.0);
    let over = match &i.m.hover {
        Some(Hit::Box(w) | Hit::Leaf(w)) => place(w),
        _ => None,
    };
    if let Some(b) = over {
        i.p.fill(b, (b.w.min(b.h) / 5.0).min(6.0), if pal.dark { Color::WHITE.alpha(0.13) } else { Color::BLACK.alpha(0.1) });
    }
    if let Some(b) = c.pick.as_ref().and_then(place) {
        let round = (b.w.min(b.h) / 5.0).min(6.0);
        i.p.stroke(b, round, 2.0, if pal.dark { Color::WHITE } else { Color::BLACK });
    }
    if a.list.w > 0.0 {
        // The folders and files with their share of the one above.
        i.p.clip(a.list);
        let v = c.lines();
        let from = (c.list.at / LINE) as usize;
        for (k, w) in v.iter().enumerate().skip(from).take((a.list.h / LINE) as usize + 2) {
            let Some((n, up)) = c.node(w).zip(c.node(&w[..w.len() - 1])) else { continue };
            let line = rect(a.list.x, a.list.y + k as f32 * LINE - c.list.at, a.list.w - 6.0, LINE);
            let Some(seen) = cross(line, a.list) else { continue };
            let lit = i.lit(seen, Hit::Leaf(w.clone()));
            let on = c.pick.as_ref() == Some(w);
            i.p.fill(line.inset(0.0, 1.0), 6.0, if on { pal.accent.alpha(0.28) } else { pal.track.alpha(pal.track.a * lit) });
            let x = line.x + 4.0 + (w.len() - c.way.len() - 1) as f32 * 14.0;
            if n.folder && !n.kids.is_empty() {
                let arrow = rect(x, line.y, 18.0, LINE);
                i.p.icon(if c.open.contains(w) { '\u{E70D}' } else { '\u{E76C}' }, arrow, 8.5, pal.dim);
                if let Some(s) = cross(arrow, a.list) {
                    i.spots.push((s, Hit::Twig(w.clone())));
                }
            }
            if n.folder {
                i.p.icon('\u{E8B7}', rect(x + 18.0, line.y, 16.0, LINE), 12.5, pal.dim);
            } else {
                let kind = pen.order.get(extension(&n.name).as_str()).copied().filter(|_| !n.name.is_empty());
                i.p.fill(rect(x + 18.0, line.y, 16.0, LINE).center(10.0, 10.0), 3.0, ink(&pal, kind));
            }
            let size = rect(line.right() - 74.0, line.y, 70.0, LINE);
            let share = rect(size.x - 46.0, line.y, 44.0, LINE);
            let track = rect(share.x - 54.0, line.cy() - 2.0, 50.0, 4.0);
            i.p.fill(track, 2.0, pal.track);
            i.p.fill(rect(track.x, track.y, (track.w * (n.size as f64 / up.size.max(1) as f64) as f32).max(2.0), 4.0), 2.0, pal.accent.alpha(0.85));
            i.p.text(&size_text(n.size, ru), size, st(11.5, 400, pal.text, Align::Right));
            i.p.text(&percent(n.size, up.size), share, st(11.5, 400, pal.dim, Align::Right));
            i.p.text(&node_name(n), rect(x + 38.0, line.y, (track.x - x - 46.0).max(0.0), LINE), st(12.5, 400, pal.text, Align::Left));
        }
        bar(i, a.list, c.list, v.len() as f32 * LINE);
        i.p.unclip();
        // The types.
        let head = rect(a.types.x, a.types.y - 28.0, a.types.w, 24.0);
        i.p.text(t("File types", "Типы файлов"), head.inset(4.0, 0.0), st(12.5, 600, pal.text, Align::Left));
        i.p.clip(a.types);
        let from = (c.types.at / LINE) as usize;
        for (k, x) in all.types.iter().enumerate().skip(from).take((a.types.h / LINE) as usize + 2) {
            let line = rect(a.types.x, a.types.y + k as f32 * LINE - c.types.at, a.types.w - 6.0, LINE);
            let Some(seen) = cross(line, a.types) else { continue };
            let lit = i.lit(seen, Hit::Stuff(x.name.clone()));
            let on = c.lit.as_ref() == Some(&x.name);
            i.p.fill(line.inset(0.0, 1.0), 6.0, if on { pal.accent.alpha(0.28) } else { pal.track.alpha(pal.track.a * lit) });
            i.p.fill(rect(line.x + 4.0, line.y, 16.0, LINE).center(10.0, 10.0), 3.0, ink(&pal, Some(k)));
            let size = rect(line.right() - 74.0, line.y, 70.0, LINE);
            let share = rect(size.x - 46.0, line.y, 44.0, LINE);
            let many = rect(share.x - 74.0, line.y, 70.0, LINE);
            i.p.text(&size_text(x.size, ru), size, st(11.5, 400, pal.text, Align::Right));
            i.p.text(&percent(x.size, all.top.size), share, st(11.5, 400, pal.dim, Align::Right));
            i.p.text(&number(x.files), many, st(11.5, 400, pal.faint, Align::Right));
            i.p.text(&type_name(&x.name), rect(line.x + 26.0, line.y, many.x - line.x - 26.0, LINE), st(12.5, 400, pal.text, Align::Left));
        }
        bar(i, a.types, c.types, all.types.len() as f32 * LINE);
        i.p.unclip();
    }
    // What the pointer is on, or what is chosen, or all of it.
    let said = match &i.m.hover {
        Some(Hit::Box(w) | Hit::Leaf(w) | Hit::Twig(w)) => Some(w),
        _ => c.pick.as_ref(),
    };
    let line = match said.and_then(|w| Some((w, c.node(w)?))) {
        Some((w, n)) => {
            let mut s = if n.name.is_empty() { node_name(n) } else { c.path_of(w) };
            s += &format!(" · {} · {}", size_text(n.size, ru), percent(n.size, here.size));
            if n.folder {
                s += &format!(" · {} {}", t("files:", "файлов:"), number(n.files));
            }
            if n.time > 0 {
                s += &format!(" · {} {}", t("changed", "изменено"), files::date_text(n.time));
            }
            s
        }
        None => {
            let mut s = format!("{}: {} · {} {}", t("Together", "Всего"), size_text(here.size, ru), t("files:", "файлов:"), number(here.files));
            if let Some((free, total)) = c.room.filter(|_| c.way.is_empty()) {
                s += &format!(" · {}: {} {} {}", t("free", "свободно"), size_text(free, ru), t("of", "из"), size_text(total, ru));
                // Windows keeps some folders to itself.
                let unseen = (total - free.min(total)).saturating_sub(here.size);
                if unseen > total / 100 {
                    s += &format!(" · {}: {}", t("not shown to us", "Windows не показывает"), size_text(unseen, ru));
                }
            }
            s
        }
    };
    i.small(&line, a.foot, pal.dim, Align::Left);
    let how = t("Double click goes in, Backspace goes back, right click has more", "Двойной клик открывает, Backspace возвращает, правый клик покажет меню");
    if i.p.measure(&line, 12.0, 400) + i.p.measure(how, 12.0, 400) + 30.0 < a.foot.w {
        i.small(how, a.foot, pal.faint, Align::Right);
    }
}
pub fn cross(a: Rect, b: Rect) -> Option<Rect> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let (w, h) = (a.right().min(b.right()) - x, a.bottom().min(b.bottom()) - y);
    (w > 0.0 && h > 0.0).then(|| rect(x, y, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::treemap::Stuff;
    fn file(name: &str, size: u64) -> Node {
        Node { name: name.into(), size, files: 1, ..Default::default() }
    }
    fn chart() -> Chart {
        let sub = Node::of("sub".into(), vec![file("b.mp4", 50), file("c.txt", 10)]);
        let top = Node::of(r"D:\X".into(), vec![file("a.mp4", 100), sub, file("d.txt", 5)]);
        let types = vec![Stuff { name: "mp4".into(), size: 150, files: 2 }, Stuff { name: "txt".into(), size: 15, files: 2 }];
        Chart { path: r"D:\X".into(), all: Some(Scan { top, types }), ..Default::default() }
    }
    #[test]
    fn a_chosen_box_opens_the_list_down_to_it() {
        let mut c = chart();
        assert_eq!(c.lines(), [vec![0], vec![1], vec![2]]);
        c.choose(vec![1, 0]);
        assert_eq!(c.lines(), [vec![0], vec![1], vec![1, 0], vec![1, 1], vec![2]]);
        assert_eq!(c.path_of(&[1, 0]), r"D:\X\sub\b.mp4");
        c.walk(1);
        assert_eq!(c.pick, Some(vec![1, 1]));
        c.walk(-9);
        assert_eq!(c.pick, Some(vec![0]));
        c.enter(vec![1]);
        assert_eq!(c.lines(), [vec![1, 0], vec![1, 1]]);
    }
    #[test]
    fn what_is_deleted_leaves_the_sums() {
        let mut c = chart();
        c.choose(vec![1, 1]);
        c.gone(r"D:\X\a.mp4");
        assert_eq!((c.here().unwrap().size, c.here().unwrap().files), (65, 3));
        assert_eq!(c.pick, Some(vec![0, 1]));
        assert!(c.open.contains(&vec![0]));
        assert_eq!(c.all.as_ref().unwrap().types[0].size, 50);
        c.enter(vec![0]);
        c.gone(r"D:\X\sub");
        assert_eq!((c.way.len(), c.here().unwrap().size), (0, 5));
        c.gone(r"D:\X\none");
        c.gone(r"D:\X");
        assert_eq!(c.here().unwrap().size, 5);
    }
}
