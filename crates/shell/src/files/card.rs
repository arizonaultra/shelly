//! What shows beside the pointer when it rests on a file or a folder: how big it is, what is inside, and a few pictures.
use super::view::Ink;
use super::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::Color;
use smooth_platform::bulk;

/// So many names from the inside of a folder.
const NAMES: usize = 8;
const PICS: usize = 4;

pub enum Tip {
    Words(String),
    Card(Box<Peek>),
}

#[derive(Clone, Debug, Default)]
pub struct Peek {
    pub e: Entry,
    /// The first of what is inside: folders, then files.
    first: Vec<Entry>,
    folders: usize,
    files: usize,
    /// Of a folder; `None` while it is being counted.
    pub size: Option<u64>,
    pics: Vec<Entry>,
    film: Film,
    error: Option<String>,
}

fn has_picture(e: &Entry) -> bool {
    !e.folder && (is_film(&e.name) || ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "heic", "psd", "svg", "ai"].contains(&extension(&e.name).as_str()))
}
/// Folders first, and as people count.
fn sorted(mut v: Vec<Entry>, hidden: bool) -> Vec<Entry> {
    v.retain(|e| hidden || !e.hidden);
    v.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| natural(&a.name, &b.name)));
    v
}
/// Slow; runs on a thread of its own.
pub fn peek(path: &str, hidden: bool) -> Peek {
    let root = is_root(path);
    let e = bulk::entry(path).filter(|_| !root).unwrap_or(Entry { name: name_of(path).into(), path: path.into(), folder: root, ..Default::default() });
    let mut p = Peek { e, ..Default::default() };
    // To show a file that is kept elsewhere it would have to be fetched.
    let near = |v: &[Entry]| v.iter().filter(|e| has_picture(e)).take(PICS).filter(|e| !bulk::elsewhere(&e.path)).cloned().collect::<Vec<_>>();
    if !p.e.folder {
        if has_picture(&p.e) || is_media(&p.e.name) {
            p.film = bulk::film(path);
        }
        p.pics = near(std::slice::from_ref(&p.e));
        return p;
    }
    match disk::list(path) {
        Ok(v) => {
            let v = sorted(v, hidden);
            p.folders = v.iter().filter(|e| e.folder).count();
            p.files = v.len() - p.folders;
            p.pics = near(&v);
            if p.pics.is_empty() && !root {
                p.pics = v.iter().filter(|e| e.folder).take(6).map(|d| near(&sorted(disk::list(&d.path).unwrap_or_default(), hidden))).find(|v| !v.is_empty()).unwrap_or_default();
            }
            p.first = v.into_iter().take(NAMES).collect();
        }
        Err(e) => p.error = Some(e),
    }
    p
}

/// `x` and `y` are where the pointer rests.
pub fn paint(i: &mut Ink, c: &Peek, (x, y): (f32, f32), (w, h): (f32, f32), sheet: Color) {
    let m = i.m;
    let pal = m.pal;
    let mut lines: Vec<(&str, String)> = vec![];
    let drive = m.drives.iter().find(|d| d.path == c.e.path);
    if let Some(d) = drive.filter(|d| d.total > 0) {
        lines.push((t("Free", "Свободно"), format!("{} {} {}", size_text(d.free, m.ru), t("of", "из"), size_text(d.total, m.ru))));
    } else if !c.e.folder {
        lines.push((t("Size", "Размер"), size_text(c.e.size, m.ru)));
    } else if c.error.is_none() {
        lines.push((t("Size", "Размер"), c.size.map_or(t("counting…", "считаю…").into(), |s| size_text(s, m.ru))));
    }
    let f = &c.film;
    if f.w > 0 {
        lines.push((t("Frame", "Кадр"), format!("{} × {}", f.w, f.h)));
    }
    if f.ms > 0 {
        lines.push((t("Length", "Длина"), clock(f.ms)));
    }
    if f.fps > 0 {
        lines.push(("FPS", fps_text(f.fps)));
    }
    if c.e.modified > 0 {
        lines.push((t("Changed", "Изменён"), date_text(c.e.modified)));
    }
    if let Some(s) = m.notes.of(&c.e.path) {
        lines.push((t("Note", "Заметка"), s.into()));
    }
    let inside = match &c.error {
        Some(e) => e.clone(),
        None if !c.e.folder => String::new(),
        None if c.folders + c.files == 0 => t("Empty", "Пусто").into(),
        None => [(c.folders, t("Folders", "Папок")), (c.files, t("Files", "Файлов"))].iter().filter(|x| x.0 > 0).map(|x| format!("{}: {}", x.1, x.0)).collect::<Vec<_>>().join(" · "),
    };
    let more = (c.folders + c.files).saturating_sub(c.first.len());
    let name = drive.and_then(|d| m.drive_name(&d.path)).unwrap_or_else(|| c.e.name.clone());

    // As wide as the words need, within reason.
    let label = lines.iter().map(|l| i.p.measure(l.0, 12.0, 400)).fold(0.0, f32::max) + 12.0;
    let mut tw = i.p.measure(&name, 13.0, 600).max(i.p.measure(&inside, 12.0, 400));
    tw = lines.iter().map(|l| label + i.p.measure(&l.1, 12.0, 400)).fold(tw, f32::max);
    tw = c.first.iter().map(|e| 22.0 + i.p.measure(&e.name, 12.0, 400)).fold(tw, f32::max);
    let tw = (tw + 2.0).clamp(130.0, 270.0);
    let nh = i.p.height(&name, 13.0, 600, tw).min(54.0);
    let mut th = nh + 6.0 + lines.len() as f32 * 18.0;
    if !inside.is_empty() {
        th += 26.0;
    }
    th += c.first.len() as f32 * 20.0 + if more > 0 { 18.0 } else { 0.0 };
    // One picture is big, some are a sheet of two by two.
    let one = c.pics.len() == 1;
    let (cw, ch) = if one { (232.0, 132.0) } else { (124.0, 72.0) };
    let (cols, rows) = if one { (1, 1) } else { (c.pics.len().min(2), c.pics.len().div_ceil(2)) };
    let (pw, ph) = if c.pics.is_empty() { (0.0, 0.0) } else { (cols as f32 * (cw + 4.0) - 4.0, rows as f32 * (ch + 4.0) - 4.0) };
    let (bw, bh) = (24.0 + tw + if pw > 0.0 { pw + 14.0 } else { 0.0 }, 20.0 + th.max(ph));
    // Below the pointer, or above it where there is no room.
    let top = if y + 22.0 + bh <= h - 8.0 { y + 22.0 } else { y - 12.0 - bh };
    let r = rect((x + 12.0).min(w - bw - 8.0).max(8.0), top.min(h - bh - 8.0).max(8.0), bw, bh);
    i.p.fill(r, 10.0, sheet);
    i.p.stroke(r.inset(0.5, 0.5), 10.0, 1.0, pal.rim);

    let mut a = r.inset(12.0, 10.0);
    for (k, e) in c.pics.iter().enumerate() {
        let q = rect(a.right() - pw + (k % cols) as f32 * (cw + 4.0), a.y + (k / cols) as f32 * (ch + 4.0), cw, ch);
        i.p.fill(q, 6.0, pal.well);
        match m.picture(format!("t:{}:{}", e.modified, e.path), &e.path) {
            Some(b) => i.p.image_fit(&b, q.inset(2.0, 2.0), 1.0),
            None => i.icon(e, q.center(28.0, 28.0), 0.5),
        }
    }
    a.w = tw;
    let nr = a.cut_top(nh);
    i.p.clip(nr);
    i.p.text(&name, nr, TextStyle { size: 13.0, weight: 600, align: Align::Left, color: pal.text, wrap: true });
    i.p.unclip();
    a.cut_top(6.0);
    for (what, s) in &lines {
        let mut l = a.cut_top(18.0);
        i.small(what, l.cut_left(label), pal.faint, Align::Left);
        i.small(s, l, pal.text, Align::Left);
    }
    if !inside.is_empty() {
        a.cut_top(6.0);
        i.small(&inside, a.cut_top(20.0), if c.error.is_some() { pal.bad } else { pal.faint }, Align::Left);
    }
    for e in &c.first {
        let mut l = a.cut_top(20.0);
        i.icon(e, l.cut_left(16.0).center(15.0, 15.0), 1.0);
        l.cut_left(6.0);
        i.small(&e.name, l, pal.dim, Align::Left);
    }
    if more > 0 {
        i.small(&format!("{} {more}", t("and more:", "и ещё")), a.cut_top(18.0), pal.faint, Align::Left);
    }
}

/// Made up, for pictures.
pub fn sample(m: &Model, path: &str) -> Peek {
    let v: Vec<Entry> = m.dirs.get(path).map(|d| d.items.iter().map(|e| (**e).clone()).collect()).unwrap_or_default();
    let v = sorted(v, false);
    let folders = v.iter().filter(|e| e.folder).count();
    let e = Entry { name: name_of(path).into(), path: path.into(), folder: true, modified: 1_798_000_000, ..Default::default() };
    Peek {
        e,
        folders,
        files: v.len() - folders,
        pics: v.iter().filter(|e| has_picture(e)).take(PICS).cloned().collect(),
        first: v.into_iter().take(NAMES).collect(),
        size: Some(285_212_672),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_folder_tells_what_is_inside() {
        let dir = std::env::temp_dir().join(format!("shelly-peek-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("shots")).unwrap();
        for i in 1..=12 {
            std::fs::write(dir.join(format!("a {i}.txt")), "x").unwrap();
        }
        std::fs::write(dir.join("shots").join("1.png"), "x").unwrap();
        let p = peek(&dir.to_string_lossy(), false);
        let one = peek(&dir.join("a 2.txt").to_string_lossy(), false);
        let none = peek(&dir.join("gone").to_string_lossy(), false);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((p.folders, p.files, p.first.len()), (1, 12, NAMES));
        assert_eq!(p.first[..3].iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["shots", "a 1.txt", "a 2.txt"]);
        // No picture here, so one from the folder within.
        assert_eq!(p.pics.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["1.png"]);
        assert!(!one.e.folder && one.e.size == 1 && one.pics.is_empty());
        assert!(none.first.is_empty() && none.pics.is_empty());
    }
}
