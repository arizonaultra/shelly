//! What lies over the lists: how far the copies are, two folders compared, one file as big as the window,
//! and the questions that have a face of their own.
use super::view::*;
use super::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::{rgb, Color};
use smooth_platform::bulk::{Answer, Phase, Way};

pub fn label_color(id: u8) -> Color {
    rgb([0x000000, 0x4ade80, 0x60a5fa, 0xfb923c, 0xef4444, 0xfacc15, 0xa855f7, 0xf472b6, 0x22d3ee, 0x9ca3af][id.min(LABELS) as usize])
}
/// For versions of the same thing: hues between those of the labels, and paler.
pub fn series_color(hue: u8) -> Color {
    rgb([0x4fd1b5, 0x7b93ff, 0xf5a55a, 0xf085b0, 0xbfd454, 0xb08cf5, 0x62bff0, 0xe88a70][hue as usize % 8])
}
fn st(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
}
fn sheet(i: &Ink) -> Color {
    let pal = &i.m.pal;
    if pal.dark {
        pal.solid.mix(Color::WHITE, 0.05)
    } else {
        pal.solid
    }
}
/// A word that can be pressed. Returns its width.
fn chip(i: &mut Ink, x: f32, y: f32, h: f32, word: &str, on: bool, hit: Hit) -> f32 {
    let pal = i.m.pal;
    let r = rect(x, y, i.p.measure(word, 12.5, 400) + 22.0, h);
    let lit = i.lit(r, hit);
    i.p.fill(r, 7.0, if on { pal.accent } else { pal.track.mix(pal.raised, lit) });
    i.p.text(word, r, st(12.5, 400, if on { pal.on_accent } else { pal.text }, Align::Center));
    r.w
}
fn sign(i: &mut Ink, r: Rect, glyph: char, hit: Hit) {
    let pal = i.m.pal;
    let lit = i.lit(r, hit);
    i.p.fill(r, 7.0, pal.track.alpha(pal.track.a * lit));
    i.p.icon(glyph, r, 11.0, pal.dim);
}
/// `1:05`, `2:03:00`.
fn left_text(s: f64) -> String {
    let s = s.round().clamp(1.0, 359_999.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

const JOB: f32 = 62.0;
pub fn jobs(i: &mut Ink, w: f32, h: f32) {
    let m = i.m;
    let pal = m.pal;
    let v: Vec<usize> = (0..m.jobs.len()).filter(|k| m.jobs[*k].shown).collect();
    if v.is_empty() {
        return;
    }
    let seen = v.len().min(4);
    let cw = 400.0f32.min(w - 32.0);
    let ch = seen as f32 * JOB + 38.0;
    let mut r = rect(w - cw - 16.0, h - ch - 16.0, cw, ch);
    i.p.fill(r, 14.0, sheet(i));
    i.p.stroke(r.inset(0.5, 0.5), 14.0, 1.0, pal.rim);
    i.spots.push((r, Hit::Sheet));
    r = r.inset(14.0, 6.0);
    for k in v.iter().take(seen) {
        let j = &m.jobs[*k];
        let mut a = r.cut_top(JOB);
        let phase = j.gauge.phase();
        let stopping = j.gauge.cancelled.load(Relaxed);
        let paused = j.gauge.paused.load(Relaxed);
        let mut line = a.cut_top(26.0);
        sign(i, line.cut_right(26.0).center(26.0, 24.0), '\u{E711}', Hit::Job(*k, JobKey::Stop));
        if phase != Phase::Waiting {
            sign(i, line.cut_right(28.0).center(26.0, 24.0), if paused { '\u{E768}' } else { '\u{E769}' }, Hit::Job(*k, JobKey::Pause));
        }
        i.p.text(&j.title, line, st(12.5, 600, pal.text, Align::Left));
        let (now, all) = (j.gauge.now.load(Relaxed), j.gauge.all.load(Relaxed));
        let part = if all > 0 { (now as f32 / all as f32).clamp(0.0, 1.0) } else { 0.0 };
        let bar = rect(a.x, a.y + 3.0, a.w, 5.0);
        i.p.fill(bar, 2.5, pal.track);
        i.p.fill(rect(bar.x, bar.y, bar.w * part, bar.h), 2.5, if paused { pal.faint } else { i.mark() });
        let mut words = vec![];
        if stopping {
            words.push(t("Stopping…", "Останавливаю…").to_string());
        } else {
            match phase {
                Phase::Waiting => words.push(t("In the queue", "В очереди").into()),
                Phase::Checking => words.push(t("Checking", "Сверяю").into()),
                _ => {}
            }
            if paused {
                words.push(t("Paused", "Пауза").into());
            }
            if j.gauge.bytes.load(Relaxed) && all > 0 {
                words.push(format!("{} {} {}", size_text(now, m.ru), t("of", "из"), size_text(all, m.ru)));
                if !paused && j.rate > 1.0 {
                    words.push(format!("{}/{}", size_text(j.rate as u64, m.ru), t("s", "с")));
                    words.push(format!("{} {}", t("left", "осталось"), left_text((all - now.min(all)) as f64 / j.rate)));
                }
            }
        }
        i.small(&words.join(" · "), rect(a.x, a.y + 11.0, a.w, 20.0), pal.dim, Align::Left);
    }
    let foot = r.cut_top(26.0);
    // A tick box: read the copies back and compare them.
    let b = rect(foot.x, foot.y, i.p.measure(t("Check the copies", "Сверять копии"), 12.0, 400) + 26.0, 24.0);
    let over = i.spot(b, Hit::Do(Cmd::Verify));
    let q = rect(b.x, b.y, 16.0, b.h).center(14.0, 14.0);
    if m.saved.verify {
        i.p.fill(q, 4.0, pal.accent);
        i.p.icon('\u{E73E}', q, 9.0, pal.on_accent);
    } else {
        i.p.stroke(q.inset(0.6, 0.6), 4.0, 1.2, if over { pal.text } else { pal.faint });
    }
    i.small(t("Check the copies", "Сверять копии"), rect(b.x + 22.0, b.y, b.w, b.h), if over { pal.text } else { pal.dim }, Align::Left);
    if v.len() > seen {
        i.small(&format!("+ {}", v.len() - seen), foot, pal.faint, Align::Right);
    }
}

/// What two folders do not share, or how much is there twice.
pub fn strip(i: &mut Ink, w: f32, h: f32) {
    let m = i.m;
    let pal = m.pal;
    let mut keys: Vec<(String, Hit)> = vec![];
    let twins = m.tab().found.as_ref().filter(|f| f.kind == Kind::Twins);
    let (words, shut) = if m.comparing.is_some() && m.diff.is_none() {
        (t("Comparing…", "Сравниваю…").to_string(), Hit::Do(Cmd::Compare))
    } else if let Some(d) = &m.diff {
        for (side, to) in [(0, t("Copy to the right", "Докопировать вправо")), (1, t("Copy to the left", "Докопировать влево"))] {
            if !d.only[side].is_empty() {
                keys.push((format!("{to} · {}", size_text(d.bytes[side], m.ru)), Hit::Level(side)));
            }
        }
        if !d.marks.is_empty() {
            keys.push((t("Make alike…", "Синхронизировать…").into(), Hit::Do(Cmd::Sync)));
        }
        let [a, b] = [d.only[0].len(), d.only[1].len()];
        let mut v = vec![];
        if a > 0 {
            v.push(format!("{}: {a}", t("Not on the right", "Нет справа")));
        }
        if b > 0 {
            v.push(format!("{}: {b}", t("Not on the left", "Нет слева")));
        }
        if d.changed > 0 {
            v.push(format!("{}: {}", t("Different", "Различаются"), d.changed));
        }
        (if v.is_empty() { t("Both folders have the same", "В обеих папках одно и то же").into() } else { v.join(" · ") }, Hit::Do(Cmd::Compare))
    } else if let Some(f) = twins {
        let words = if f.running {
            match f.progress {
                (now, all) if all > 0 => format!("{} {} {} {}", t("Reading", "Сверяю"), size_text(now, m.ru), t("of", "из"), size_text(all, m.ru)),
                _ => t("Looking for doubles…", "Ищу одинаковые…").into(),
            }
        } else {
            let mut seen = HashSet::new();
            let extra: u64 = f.items.iter().filter(|e| f.groups.get(&e.path).is_some_and(|g| !seen.insert(*g))).map(|e| e.size).sum();
            if extra > 0 {
                keys.push((t("Select the extra ones", "Выделить лишние").into(), Hit::Extras));
            }
            format!("{}: {} · {} {}", t("Groups", "Групп"), seen.len(), t("too much", "лишнего"), size_text(extra, m.ru))
        };
        (words, Hit::Leave)
    } else {
        return;
    };
    let tw = i.p.measure(&words, 12.5, 400);
    let kw: f32 = keys.iter().map(|k| i.p.measure(&k.0, 12.5, 400) + 30.0).sum();
    let (Some(a), b) = (part_rect(m, Part::Pane(0)), part_rect(m, Part::Pane(1))) else { return };
    let right = b.map_or(a.right(), |b| b.right());
    let bw = (tw + kw + 62.0).min(w - 24.0);
    let x = ((a.x + right) / 2.0 - bw / 2.0).clamp(12.0, (w - bw - 12.0).max(12.0));
    let r = rect(x, h - if m.find.is_empty() { 88.0 } else { 128.0 }, bw, 42.0);
    i.p.fill(r, 13.0, sheet(i));
    i.p.stroke(r.inset(0.5, 0.5), 13.0, 1.0, i.mark().alpha(0.6));
    i.spots.push((r, Hit::Sheet));
    i.p.text(&words, rect(r.x + 16.0, r.y, tw + 4.0, r.h), st(12.5, 400, pal.text, Align::Left));
    let mut x = r.x + 16.0 + tw + 14.0;
    for (s, hit) in keys {
        x += chip(i, x, r.y + 7.0, 28.0, &s, false, hit) + 8.0;
    }
    sign(i, rect(r.right() - 36.0, r.y + 7.0, 28.0, 28.0), '\u{E711}', shut);
}

/// Where the file is, when it is as big as the window.
pub fn look_stage(w: f32, h: f32) -> Rect {
    rect(36.0, 36.0, w - 72.0, (h - 36.0 - 104.0).max(40.0))
}
/// The other screen: nothing but the file and, small, its name.
pub fn far(i: &mut Ink, w: f32, h: f32) {
    let m = i.m;
    let all = rect(0.0, 0.0, w, h);
    i.p.fill(all, 0.0, Color::BLACK);
    let Some(e) = m.shown() else { return };
    if e.folder {
        return i.icon(&e, all.center(160.0, 160.0), 0.8);
    }
    if let Some(text) = m.info.as_ref().filter(|x| x.path == e.path).and_then(|x| x.text.as_ref()) {
        let s = all.center(w.min(1100.0), h - 80.0);
        i.p.fill(s, 12.0, sheet(i));
        i.p.clip(s);
        i.p.text(text, s.inset(28.0, 22.0), TextStyle { size: 16.0, weight: 400, align: Align::Left, color: m.pal.text, wrap: true });
        i.p.unclip();
        return;
    }
    // Under a film only until it runs.
    let sharp = if is_media(&e.name) { None } else { m.picture(format!("b:{}:{}", e.modified, e.path), &e.path) };
    match sharp.or_else(|| m.picture(format!("v:{}:{}", e.modified, e.path), &e.path)) {
        Some(b) if b.w.max(b.h) < 280 => i.p.image_fit(&b, all.center(b.w as f32, b.h as f32), 1.0),
        Some(b) => i.p.image_fit(&b, all, 1.0),
        None => i.icon(&e, all.center(96.0, 96.0), 0.7),
    }
}
pub fn look(i: &mut Ink, w: f32, h: f32) {
    let m = i.m;
    let pal = m.pal;
    i.p.fill(rect(0.0, 0.0, w, h), if m.cover { 0.0 } else { 8.0 }, Color::BLACK.alpha(if m.cover { 1.0 } else { 0.88 }));
    i.spots.push((rect(0.0, 0.0, w, h), Hit::Leave));
    let Some(e) = m.shown() else { return };
    let info = m.info.as_ref().filter(|x| x.path == e.path);
    let media = is_media(&e.name);
    let s = look_stage(w, h);
    let white = |a: f32| Color::WHITE.alpha(a);
    if let Some(text) = info.and_then(|x| x.text.as_ref()) {
        let s = s.center(s.w.min(980.0), s.h);
        i.p.fill(s, 12.0, sheet(i));
        i.p.clip(s);
        i.p.text(text, s.inset(24.0, 18.0), TextStyle { size: 14.0, weight: 400, align: Align::Left, color: pal.text, wrap: true });
        i.p.unclip();
        i.spots.push((s, Hit::Sheet));
    } else if e.folder {
        i.icon(&e, s.center(180.0, 180.0), 1.0);
    } else {
        // The one from the preview is there at once, the sharp one comes a moment later.
        let sharp = if media { None } else { m.picture(format!("b:{}:{}", e.modified, e.path), &e.path) };
        match sharp.or_else(|| m.picture(format!("v:{}:{}", e.modified, e.path), &e.path)) {
            Some(b) if b.w.max(b.h) < 280 => i.p.image_fit(&b, s.center(b.w as f32, b.h as f32), 1.0),
            Some(b) => i.p.image_fit(&b, s, 1.0),
            None => i.icon(&e, s.center(96.0, 96.0), 0.7),
        }
        if media {
            i.spots.push((s, Hit::Play));
            if m.play.is_none_or(|x| !x.2) {
                let c = s.center(72.0, 72.0);
                i.p.fill(c, 36.0, Color::BLACK.alpha(if m.hover == Some(Hit::Play) { 0.75 } else { 0.55 }));
                i.p.icon('\u{E768}', c.offset(2.0, 0.0), 27.0, Color::WHITE);
            }
        }
    }
    let mut foot = rect(36.0, h - 92.0, w - 72.0, 80.0);
    if let Some((at, len, _)) = m.play.filter(|_| media) {
        let mut r = foot.cut_top(24.0);
        let clock = |s: f32| format!("{}:{:02}", s as u32 / 60, s as u32 % 60);
        i.small(&clock(at), r.cut_left(52.0), white(0.7), Align::Left);
        i.small(&clock(len), r.cut_right(52.0), white(0.7), Align::Right);
        let bar = rect(r.x, r.cy() - 2.0, r.w, 4.0);
        i.spots.push((rect(bar.x, r.y, bar.w, r.h), Hit::Seek));
        let k = if len > 0.0 { (at / len).clamp(0.0, 1.0) } else { 0.0 };
        i.p.fill(bar, 2.0, white(0.2));
        i.p.fill(rect(bar.x, bar.y, bar.w * k, 4.0), 2.0, i.mark());
        i.p.circle(bar.x + bar.w * k, bar.cy(), 6.5, i.mark());
    } else {
        foot.cut_top(12.0);
    }
    i.p.text(&e.name, foot.cut_top(26.0), st(15.0, 600, Color::WHITE, Align::Center));
    let mut facts = info.map(|x| x.facts.clone()).unwrap_or_default();
    if !e.folder {
        facts.push(size_text(e.size, m.ru));
    }
    let tab = m.tab();
    if let Some(k) = tab.index(&tab.focus) {
        facts.push(format!("{} {} {}", k + 1, t("of", "из"), tab.rows.len()));
        facts.push(if m.cover { t("F: in the window", "F: в окне") } else { t("F: full screen", "F: на весь экран") }.into());
    }
    i.small(&facts.join(" · "), foot.cut_top(20.0), white(0.6), Align::Center);
    let close = rect(w - 52.0, 8.0, 40.0, 32.0);
    if i.spot(close, Hit::Leave) {
        i.p.fill(rect(close.x, close.y, close.w, close.h), 8.0, white(0.15));
    }
    i.p.icon('\u{E711}', close, 14.0, Color::WHITE);
}

/// So many pairs of files are seen at once.
pub const PAIRS: usize = 4;
const PAIR: f32 = 96.0;
pub fn clash_size(n: usize) -> (f32, f32) {
    (780.0, 164.0 + n.min(PAIRS) as f32 * PAIR)
}
pub fn clash(i: &mut Ink, r: &mut Rect, plan: &smooth_platform::bulk::Plan, answers: &[Answer], first: usize) {
    let m = i.m;
    let pal = m.pal;
    let words = [(Answer::Both, t("Keep both", "Оставить оба")), (Answer::Replace, t("Replace", "Заменить")), (Answer::Skip, t("Skip", "Пропустить"))];
    let mut top = r.cut_top(36.0);
    top.h = 28.0;
    let all = t("For all:", "Для всех:");
    let mut x = top.x + i.p.measure(all, 12.5, 400) + 12.0;
    i.small(all, top, pal.dim, Align::Left);
    for (a, s) in words {
        x += chip(i, x, top.y, top.h, s, answers.iter().all(|b| *b == a), Hit::Answer(None, a)) + 6.0;
    }
    for (k, c) in plan.clashes.iter().enumerate().skip(first).take(PAIRS) {
        let b = r.cut_top(PAIR);
        let mut b = rect(b.x, b.y, b.w, PAIR - 8.0);
        i.p.fill(b, 10.0, pal.well);
        b = b.inset(10.0, 8.0);
        let mut side = b.cut_right(118.0);
        for (a, s) in words {
            let q = side.cut_top(24.0);
            let q = rect(q.x, q.y, q.w, 22.0);
            let on = answers[k] == a;
            let over = i.spot(q, Hit::Answer(Some(k), a));
            i.p.fill(
                q,
                6.0,
                if on {
                    pal.accent
                } else if over {
                    pal.raised
                } else {
                    pal.track
                },
            );
            i.small(s, q, if on { pal.on_accent } else { pal.text }, Align::Center);
        }
        b.cut_right(12.0);
        let halves = b.columns(2, 12.0);
        for (n, (mut h, e, o, s)) in [(halves[0], &c.from, &c.to, t("Coming", "Копируется")), (halves[1], &c.to, &c.from, t("There now", "Уже лежит"))].into_iter().enumerate() {
            // Out loses, in wins: shown without a word.
            let gone = match answers[k] {
                Answer::Replace => n == 1,
                Answer::Skip => n == 0,
                Answer::Both => false,
            };
            let faded = if gone { 0.4 } else { 1.0 };
            let pic = h.cut_left(84.0);
            let shot = (!e.folder).then(|| m.picture(format!("t:{}:{}", e.modified, e.path), &e.path)).flatten();
            match shot {
                Some(b) if b.w.max(b.h) >= 200 => i.p.image_fit(&b, pic, faded),
                Some(b) => i.p.image_fit(&b, pic.center(44.0, 44.0), faded),
                None => i.icon(e, pic.center(40.0, 40.0), faded),
            }
            h.cut_left(10.0);
            let dim = pal.dim.alpha(pal.dim.a * faded);
            i.small(s, h.cut_top(17.0), pal.faint, Align::Left);
            i.text(&e.name, h.cut_top(20.0), pal.text.alpha(faded));
            let mut size = if e.folder { t("Folder", "Папка").to_string() } else { size_text(e.size, m.ru) };
            if e.size > o.size {
                size += t(" · bigger", " · больше");
            }
            let mut date = date_text(e.modified);
            if e.modified > o.modified {
                date += t(" · newer", " · новее");
            }
            i.small(&size, h.cut_top(17.0), dim, Align::Left);
            i.small(&date, h.cut_top(17.0), dim, Align::Left);
        }
    }
    if plan.clashes.len() > PAIRS {
        let s = format!("{}–{} {} {}", first + 1, (first + PAIRS).min(plan.clashes.len()), t("of", "из"), plan.clashes.len());
        i.small(&s, rect(r.x, r.bottom() - 32.0, 200.0, 32.0), pal.faint, Align::Left);
    }
}

/// A line of words to choose from, with what it is about in front. Returns the lines it took.
fn choices(i: &mut Ink, r: &mut Rect, about: &str, v: Vec<(String, bool, Choice)>) {
    let row = r.cut_top(36.0);
    let row = rect(row.x, row.y, row.w, 28.0);
    i.small(about, rect(row.x, row.y, 92.0, row.h), i.m.pal.dim, Align::Left);
    let mut x = row.x + 96.0;
    for (s, on, c) in v {
        x += chip(i, x, row.y, row.h, &s, on, Hit::Set(c)) + 5.0;
    }
}
/// What was kept, each with a way to forget it, and at the end the one that keeps what is there now.
pub fn kept(i: &mut Ink, r: &mut Rect, names: &[String], at: Option<usize>, able: bool) {
    let row = r.cut_top(34.0);
    let row = rect(row.x, row.y, row.w, 26.0);
    let more = t("Keep this one", "Сохранить этот");
    let end = row.right() - if able && at.is_none() { i.p.measure(more, 12.5, 400) + 28.0 } else { 0.0 };
    let mut x = row.x;
    for (k, s) in names.iter().enumerate() {
        let w = (i.p.measure(s, 12.5, 400) + 22.0).min(240.0) + if at == Some(k) { 24.0 } else { 0.0 };
        if x + w > end {
            break;
        }
        let pal = i.m.pal;
        let b = rect(x, row.y, w, row.h);
        let over = i.spot(b, Hit::Set(Choice::Kept(k)));
        let on = at == Some(k);
        i.p.fill(
            b,
            7.0,
            if on {
                pal.accent
            } else if over {
                pal.raised
            } else {
                pal.track
            },
        );
        let c = if on { pal.on_accent } else { pal.text };
        i.small(s, rect(b.x + 11.0, b.y, w - 22.0 - if on { 20.0 } else { 0.0 }, b.h), c, Align::Left);
        if on {
            let q = rect(b.right() - 26.0, b.y, 24.0, b.h);
            i.spot(q, Hit::Set(Choice::Forget(k)));
            i.p.icon('\u{E711}', q, 9.0, c);
        }
        x += w + 5.0;
    }
    if able && at.is_none() {
        chip(i, x, row.y, row.h, more, false, Hit::Set(Choice::Keep));
    }
}
pub fn sync(i: &mut Ink, r: &mut Rect, way: Way, exact: bool) -> bool {
    let m = i.m;
    let pal = m.pal;
    let Some(d) = &m.diff else { return false };
    let s = d.sync(way, exact);
    let v = [(Way::Right, t("To the right", "Вправо")), (Way::Left, t("To the left", "Влево")), (Way::Both, t("Both ways", "В обе стороны"))];
    choices(i, r, t("Which way", "Куда"), v.map(|(w, s)| (s.to_string(), w == way, Choice::Way(w))).into());
    let (a, b) = (name_of(&d.roots[0]), name_of(&d.roots[1]));
    let sign = match way {
        Way::Right => "→",
        Way::Left => "←",
        Way::Both => "↔",
    };
    i.text(&format!("{a}  {sign}  {b}"), r.cut_top(28.0), pal.text);
    let mut b = r.cut_top(118.0);
    i.p.fill(b, 10.0, pal.well);
    b = b.inset(14.0, 9.0);
    let gone = if exact && way != Way::Both { s.gone.len() } else { 0 };
    let bad = if gone > 0 { pal.bad } else { pal.dim };
    for (what, n, c) in [
        (t("New ones to copy", "Скопировать новых"), s.fresh, pal.text),
        (t("Files to replace with the other version", "Заменить другой версией"), s.over, if s.over > 0 { pal.warn } else { pal.dim }),
        (t("Extra ones to the recycle bin", "Лишних убрать в корзину"), gone, bad),
        (t("Left alone: same date, other size", "Не трогать: дата та же, размер другой"), s.left, pal.dim),
    ] {
        let q = b.cut_top(25.0);
        i.small(what, q, c, Align::Left);
        i.small(&n.to_string(), q, c, Align::Right);
    }
    r.cut_top(10.0);
    if way != Way::Both {
        let s = t("Exact copy: also remove what is extra", "Точная копия: убрать и лишнее");
        let q = r.cut_top(26.0);
        let q = rect(q.x, q.y, i.p.measure(s, 12.5, 400) + 28.0, q.h);
        let over = i.spot(q, Hit::Set(Choice::Exact));
        let k = rect(q.x, q.y, 16.0, q.h).center(15.0, 15.0);
        if exact {
            i.p.fill(k, 4.0, pal.accent);
            i.p.icon('\u{E73E}', k, 9.0, pal.on_accent);
        } else {
            i.p.stroke(k.inset(0.6, 0.6), 4.0, 1.2, if over { pal.text } else { pal.faint });
        }
        i.small(s, rect(q.x + 24.0, q.y, q.w, q.h), pal.text, Align::Left);
    } else {
        i.small(t("The newer of two versions stays", "Из двух версий остаётся более новая"), r.cut_top(26.0), pal.dim, Align::Left);
    }
    if s.bytes > 0 {
        i.small(&format!("{}: {}", t("To copy", "Копировать"), size_text(s.bytes, m.ru)), rect(r.x, r.bottom() - 32.0, 240.0, 32.0), pal.dim, Align::Left);
    }
    !s.items.is_empty() || !s.gone.is_empty()
}
pub fn query(i: &mut Ink, r: &mut Rect, q: &Query) -> bool {
    let f = r.cut_top(32.0);
    i.field(f, &Field::Words, &q.words, t("Part of the name, or *.mov", "Часть имени или *.mov"));
    r.cut_top(12.0);
    let kinds = [
        (None, t("Any", "Любой")),
        (Some(Class::Film), t("Video", "Видео")),
        (Some(Class::Sound), t("Sound", "Звук")),
        (Some(Class::Picture), t("Pictures", "Картинки")),
        (Some(Class::Text), t("Documents", "Документы")),
        (Some(Class::Archive), t("Archives", "Архивы")),
        (Some(Class::Folder), t("Folders", "Папки")),
    ];
    choices(i, r, t("Type", "Тип"), kinds.map(|(k, s)| (s.to_string(), k == q.kind, Choice::Class(k))).into());
    let ru = i.m.ru;
    let sizes = [0u64, 10 << 20, 100 << 20, 1 << 30, 10 << 30];
    let word = |n: u64| {
        if n == 0 {
            t("Any", "Любой").to_string()
        } else {
            format!(
                "> {} {}",
                if n >= 1 << 30 { n >> 30 } else { n >> 20 },
                if n >= 1 << 30 {
                    if ru {
                        "ГБ"
                    } else {
                        "GB"
                    }
                } else if ru {
                    "МБ"
                } else {
                    "MB"
                }
            )
        }
    };
    choices(i, r, t("Size", "Размер"), sizes.map(|n| (word(n), q.min == n && q.max == 0, Choice::Least(n))).into());
    let days = [(None, t("Any time", "Любое время")), (Some(1), t("Today", "Сегодня")), (Some(7), t("A week", "Неделя")), (Some(30), t("A month", "Месяц")), (Some(365), t("A year", "Год"))];
    choices(i, r, t("Changed", "Изменён"), days.map(|(d, s)| (s.to_string(), d == q.days, Choice::Days(d))).into());
    r.cut_top(4.0);
    let s = q.text(ru);
    let v = &i.m.saved.searches;
    kept(i, r, v, v.iter().position(|x| *x == s || Query::parse(x) == *q), !q.is_empty());
    let here = i.m.tab().path.clone();
    i.small(&format!("{} {here}", t("In", "Где:")), rect(r.x, r.bottom() - 32.0, r.w - 220.0, 32.0), i.m.pal.faint, Align::Left);
    !q.is_empty() && !here.is_empty()
}
pub fn convert(i: &mut Ink, r: &mut Rect, items: &[String], make: &image::Make) {
    use image::Kind;
    let pal = i.m.pal;
    let kinds = [(Kind::Jpg, "JPG"), (Kind::Png, "PNG"), (Kind::Tiff, "TIFF")];
    choices(i, r, t("Format", "Формат"), kinds.map(|(k, s)| (s.to_string(), k == make.kind, Choice::Kind(k))).into());
    let sizes = [0, 3840, 2560, 1920, 1280].map(|n| (if n == 0 { t("As it is", "Как есть").to_string() } else { n.to_string() }, n == make.max, Choice::Longest(n)));
    choices(i, r, t("Longer side", "Длинная стор."), sizes.into());
    if make.kind == Kind::Jpg {
        choices(i, r, t("Quality", "Качество"), [70, 80, 90, 100].map(|n| (n.to_string(), n == make.quality, Choice::Quality(n))).into());
    } else {
        r.cut_top(36.0);
    }
    let words = t("New files appear beside the old ones, the old ones stay", "Новые файлы появятся рядом, старые останутся");
    i.small(words, r.cut_top(22.0), pal.dim, Align::Left);
    let names: Vec<&str> = items.iter().map(|p| name_of(p)).take(4).collect();
    i.small(&format!("{}{}", names.join(", "), if items.len() > 4 { "…" } else { "" }), r.cut_top(20.0), pal.faint, Align::Left);
}

pub const PLACES: usize = 10;
pub fn jump(i: &mut Ink, r: &mut Rect, found: &[String], at: usize) {
    let pal = i.m.pal;
    let f = r.cut_top(34.0);
    i.field(f, &Field::Jump, "", t("Part of a folder's name", "Часть имени папки"));
    r.cut_top(8.0);
    if found.is_empty() {
        i.small(t("No folder seen lately has this", "Среди недавних папок такой нет"), r.cut_top(30.0), pal.faint, Align::Left);
    }
    let first = (at + 1).saturating_sub(PLACES);
    for (k, p) in found.iter().enumerate().skip(first).take(PLACES) {
        let b = r.cut_top(32.0);
        let over = i.spot(b, Hit::Place(k));
        if k == at || over {
            i.p.fill(b, 7.0, if k == at { pal.accent.alpha(0.26) } else { pal.glow });
        }
        i.folder(rect(b.x + 8.0, b.y, 18.0, b.h).center(18.0, 16.0), 1.0, 1.0);
        let name = name_of(p);
        i.text(name, rect(b.x + 34.0, b.y, b.w - 40.0, b.h), pal.text);
        let x = 34.0 + i.p.measure(name, 13.0, 400) + 14.0;
        i.small(&parent(p), rect(b.x + x, b.y, (b.w - x - 8.0).max(0.0), b.h), pal.faint, Align::Left);
    }
}

pub fn project(i: &mut Ink, r: &mut Rect, pick: usize, bad: bool, name: &str) {
    let m = i.m;
    let pal = m.pal;
    let f = r.cut_top(32.0);
    i.field(f, &Field::Project, name, t("Name of the project", "Имя проекта"));
    if bad {
        i.p.stroke(f.inset(0.6, 0.6), 6.0, 1.2, pal.bad);
    }
    r.cut_top(10.0);
    let row = r.cut_top(28.0);
    let mut x = row.x;
    for (k, one) in m.saved.templates.iter().enumerate() {
        let name = if one.name == "Video" { t("Video", "Видео") } else { &one.name };
        let w = i.p.measure(name, 12.5, 400) + 22.0;
        if x + w > row.right() {
            break;
        }
        x += chip(i, x, row.y, row.h, name, k == pick, Hit::Pick(k)) + 6.0;
    }
    r.cut_top(8.0);
    let mut list = rect(r.x, r.y, r.w, r.h - 64.0);
    i.p.fill(list, 8.0, pal.well);
    list = list.inset(10.0, 6.0);
    let Some(one) = m.saved.templates.get(pick) else { return };
    let fit = (list.h / 24.0) as usize;
    for p in one.folders.iter().take(if one.folders.len() > fit { fit - 1 } else { fit }) {
        let b = list.cut_top(24.0);
        let x = b.x + p.matches('\\').count() as f32 * 18.0;
        i.folder(rect(x, b.y, 18.0, b.h).center(18.0, 16.0), 1.0, 1.0);
        i.text(name_of(p), rect(x + 26.0, b.y, b.right() - x - 26.0, b.h), pal.text);
    }
    if one.folders.len() > fit {
        i.small(&format!("+ {}", one.folders.len() + 1 - fit), list.cut_top(24.0), pal.faint, Align::Left);
    }
    let hint = rect(r.x, r.bottom() - 60.0, r.w, 20.0);
    i.small(t("Right-click any folder to make a template of it", "Свой шаблон: правый клик по любой папке"), hint, pal.faint, Align::Left);
    if m.saved.templates.len() > 1 {
        let s = t("Remove this template", "Убрать этот шаблон");
        chip(i, r.x, r.bottom() - 30.0, 28.0, s, false, Hit::Unpick(pick));
    }
}
/// Each folder has a colour of its own, and what is in it a lighter one.
fn tint(pal: &Palette, k: usize, folder: bool, inner: bool) -> Color {
    let hue = if folder { [205.0, 262.0, 172.0, 28.0, 330.0, 95.0, 232.0, 355.0][k % 8] } else { 225.0 };
    let (s, l) = match (pal.dark, folder) {
        (true, true) => (0.34, 0.27),
        (true, false) => (0.07, 0.24 + (k % 3) as f32 * 0.025),
        (false, true) => (0.45, 0.80),
        (false, false) => (0.14, 0.86 - (k % 3) as f32 * 0.025),
    };
    let c = Color::from_hsl(hue, s, l);
    if inner {
        c.mix(Color::WHITE, if pal.dark { 0.11 } else { 0.35 })
    } else {
        c
    }
}
fn node_name(n: &Node) -> String {
    if n.name.is_empty() {
        format!("{} {}", t("Small ones:", "Мелочи:"), n.more)
    } else {
        n.name.clone()
    }
}
pub fn map(i: &mut Ink, mut r: Rect, path: &str, read: u64, all: Option<&Node>, way: &[usize]) {
    let m = i.m;
    let pal = m.pal;
    let mut top = r.cut_top(32.0);
    sign(i, top.cut_right(30.0).center(30.0, 30.0), '\u{E711}', Hit::Cancel);
    let open = t("Open in the list", "Открыть в списке");
    let w = i.p.measure(open, 12.5, 400) + 22.0;
    chip(i, top.right() - w - 8.0, top.y + 2.0, 28.0, open, false, Hit::Ok);
    top.cut_right(w + 20.0);
    // Where one is; every part leads back there.
    let mut x = top.x;
    let mut at = all;
    let first = if is_root(path) { path.to_string() } else { name_of(path).to_string() };
    let mut names = vec![first];
    for k in way {
        at = at.and_then(|n| n.kids.get(*k));
        names.extend(at.map(|n| n.name.clone()));
    }
    let last = names.len() - 1;
    for (k, s) in names.iter().enumerate() {
        let w = i.p.measure(s, 15.0, 600) + 14.0;
        let b = rect(x, top.y, w.min((top.right() - x).max(0.0)), top.h);
        if k < last {
            let lit = i.lit(b, Hit::Step(k));
            i.p.fill(b.inset(0.0, 3.0), 7.0, pal.track.alpha(pal.track.a * lit));
        }
        i.p.text(s, b.inset(7.0, 0.0), st(15.0, 600, if k < last { pal.dim } else { pal.text }, Align::Left));
        x += w;
        if k < last {
            i.p.icon('\u{E76C}', rect(x, top.y, 14.0, top.h), 9.0, pal.faint);
            x += 16.0;
        }
    }
    let mut foot = r.cut_bottom(28.0);
    r.cut_top(8.0);
    foot.cut_top(6.0);
    let Some(here) = at else {
        let s = format!("{} {}", t("Counting…", "Считаю…"), size_text(read, m.ru));
        i.p.text(&s, r, st(16.0, 400, pal.dim, Align::Center));
        return;
    };
    if here.kids.is_empty() {
        i.p.text(t("There is nothing in here", "Здесь пусто"), r, st(14.0, 400, pal.dim, Align::Center));
    }
    let mut said = None;
    let sizes: Vec<u64> = here.kids.iter().map(|k| k.size).collect();
    for (k, (n, b)) in here.kids.iter().zip(boxes(&sizes, r)).enumerate() {
        let b = b.inset(1.0, 1.0);
        if b.w < 2.0 || b.h < 2.0 {
            continue;
        }
        let hit = Hit::Box(k, None);
        let over = matches!(m.hover, Some(Hit::Box(x, _)) if x == k);
        i.spots.push((b, hit));
        if over {
            said = Some((n, None));
        }
        let col = tint(&pal, k, n.folder, false);
        let round = 6.0f32.min(b.w / 2.0).min(b.h / 2.0);
        i.p.fill(b, round, if over { col.mix(Color::WHITE, 0.07) } else { col });
        let ink = if pal.dark { Color::WHITE.alpha(0.92) } else { Color::BLACK.alpha(0.82) };
        let words = b.w > 54.0 && b.h > 22.0;
        if words {
            let head = rect(b.x + 7.0, b.y + 2.0, b.w - 12.0, 20.0);
            let size = size_text(n.size, m.ru);
            let sw = i.p.measure(&size, 11.5, 400);
            let name = node_name(n);
            let nw = i.p.measure(&name, 12.0, 600);
            if nw + sw + 14.0 < head.w {
                i.p.text(&size, head, st(11.5, 400, ink.alpha(0.7), Align::Right));
            } else if b.h > 40.0 && (n.kids.is_empty() || b.h > 90.0) {
                let low = rect(head.x, head.y + 17.0, head.w, 18.0);
                i.p.text(&size, low, st(11.5, 400, ink.alpha(0.7), Align::Left));
            }
            i.p.text(&name, head, st(12.0, 600, ink, Align::Left));
        }
        // One look into the folder.
        if n.kids.is_empty() || b.w < 70.0 || b.h < 60.0 {
            continue;
        }
        let head = if i.p.measure(&node_name(n), 12.0, 600) + i.p.measure(&size_text(n.size, m.ru), 11.5, 400) + 14.0 < b.w - 12.0 || b.h <= 90.0 { 23.0 } else { 40.0 };
        let inside = rect(b.x + 4.0, b.y + head, b.w - 8.0, b.h - head - 4.0);
        let sizes: Vec<u64> = n.kids.iter().map(|k| k.size).collect();
        for (j, (kid, q)) in n.kids.iter().zip(boxes(&sizes, inside)).enumerate() {
            let q = q.inset(0.75, 0.75);
            if q.w < 3.0 || q.h < 3.0 {
                continue;
            }
            let hit = Hit::Box(k, Some(j));
            let over = m.hover.as_ref() == Some(&hit);
            i.spots.push((q, hit));
            if over {
                said = Some((n, Some(kid)));
            }
            let c = tint(&pal, k, n.folder, true);
            i.p.fill(q, 4.0f32.min(q.w / 2.0).min(q.h / 2.0), if over { c.mix(Color::WHITE, 0.14) } else { c });
            if q.w > 48.0 && q.h > 18.0 {
                i.p.text(&node_name(kid), rect(q.x + 5.0, q.y + (q.h.min(20.0) - 18.0) / 2.0, q.w - 8.0, 18.0), st(11.0, 400, ink.alpha(0.85), Align::Left));
            }
        }
    }
    let line = match said {
        Some((n, kid)) => {
            let k = kid.unwrap_or(n);
            let name = match kid {
                Some(k) => format!("{} › {}", node_name(n), node_name(k)),
                None => node_name(n),
            };
            format!("{name} · {} · {:.0} %", size_text(k.size, m.ru), k.size as f64 * 100.0 / here.size.max(1) as f64)
        }
        None => format!("{}: {}", t("Together", "Всего"), size_text(here.size, m.ru)),
    };
    i.small(&line, foot, pal.dim, Align::Left);
    let how = t("A click goes into a folder, Backspace goes back", "Клик открывает папку, Backspace возвращает назад");
    if i.p.measure(&line, 12.0, 400) + i.p.measure(how, 12.0, 400) + 30.0 < foot.w {
        i.small(how, foot, pal.faint, Align::Right);
    }
}

/// Up to three of the files, one on top of the other like cards in a hand.
pub fn fan(i: &Ink, v: &[Rc<Entry>], r: Rect) {
    let n = v.len().min(3);
    let side = r.w.min(r.h) * 0.64;
    for k in (0..n).rev() {
        let e = &v[k];
        let lean = [0.0, -11.0, 11.0][k];
        let c = r.center(side, side).offset([0.0, -side * 0.16, side * 0.16][k], [0.0, -side * 0.03, -side * 0.03][k]);
        let shot = (!e.folder).then(|| i.m.picture(format!("t:{}:{}", e.modified, e.path), &e.path)).flatten();
        i.p.turned((c.cx(), c.bottom()), lean, |p| {
            let card = c.inset(2.0, 2.0);
            p.fill(card.inset(-1.0, -1.0), 9.0, Color::BLACK.alpha(0.35));
            p.fill(card, 8.0, if i.m.pal.dark { rgb(0x33343a) } else { rgb(0xf4f4f6) });
            match &shot {
                Some(b) if b.w.max(b.h) >= 200 => p.image(b, card.inset(2.0, 2.0), 6.0, 1.0),
                _ => i.icon(e, card.center(side * 0.6, side * 0.6), 1.0),
            }
        });
    }
}
/// How many there are, on the corner of the cards.
pub fn count(i: &Ink, n: usize, x: f32, y: f32) {
    let s = n.to_string();
    let w = (i.p.measure(&s, 12.0, 600) + 12.0).max(22.0);
    let b = rect(x - w / 2.0, y - 11.0, w, 22.0);
    i.p.fill(b, 11.0, i.m.pal.accent);
    i.p.text(&s, b, st(12.0, 600, i.m.pal.on_accent, Align::Center));
}
/// A pocket at the edge for files from many folders.
pub fn shelf(i: &mut Ink, w: f32, h: f32) {
    let m = i.m;
    let pal = m.pal;
    if m.shelf.is_empty() && !m.carrying {
        return;
    }
    let r = rect(w - 122.0, ((h - 136.0) / 2.0).max(TOP + FAVS), 108.0, 136.0);
    let over = m.drop == Some(Hit::Shelf);
    let lit = i.lit(r, Hit::Shelf);
    i.p.fill(r, 16.0, sheet(i).mix(pal.accent.alpha(1.0), if over { 0.22 } else { 0.05 * lit }));
    i.p.stroke(r.inset(0.5, 0.5), 16.0, if over { 1.6 } else { 1.0 }, if over { pal.accent } else { pal.rim });
    if m.shelf.is_empty() {
        i.p.icon('\u{E7B8}', rect(r.x, r.y + 26.0, r.w, 44.0), 32.0, if over { pal.text } else { pal.dim });
        i.small(t("Shelf", "Полка"), rect(r.x, r.y + 76.0, r.w, 20.0), pal.text, Align::Center);
        i.p.text(t("drop files here", "брось файлы сюда"), rect(r.x + 4.0, r.y + 95.0, r.w - 8.0, 18.0), st(10.5, 400, pal.dim, Align::Center));
        return;
    }
    let pics = rect(r.x + 8.0, r.y + 14.0, r.w - 16.0, 88.0);
    fan(i, &m.shelf, pics);
    count(i, m.shelf.len(), pics.right() - 14.0, pics.bottom() - 8.0);
    i.small(t("Shelf", "Полка"), rect(r.x, r.bottom() - 28.0, r.w, 20.0), pal.dim, Align::Center);
    sign(i, rect(r.right() - 26.0, r.y + 4.0, 22.0, 22.0), '\u{E711}', Hit::Unshelve);
}
