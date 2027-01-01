//! The guide of the file manager: one part of the window at a time stays bright, with a few words beside it.
use super::view::*;
use super::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::Color;

pub const LAST: u8 = 6;
const W: f32 = 372.0;
const PAD: f32 = 20.0;

/// The part a page is about, if the window has it now.
fn place(m: &Model, n: u8) -> Option<Rect> {
    let pane = || part_rect(m, Part::Pane(m.active));
    // Where the buttons at the right end of the bar are.
    let right = m.w - 3.0 * 46.0 - 8.0 * 32.0 - 16.0;
    match n {
        0 => part_rect(m, Part::Tree),
        1 => Some(rect(GAP, TOP, m.w - 2.0 * GAP, FAVS - 4.0)),
        2 => pane().map(|r| rect(r.x, r.y, r.w, TABS + PATH)),
        3 => pane().map(|r| rect(r.x, r.y + TABS + PATH, r.w, r.h - TABS - PATH)),
        4 => part_rect(m, Part::View),
        5 => Some(rect(right, 9.0, 5.0 * 32.0, 32.0)),
        LAST => Some(rect(right + 7.0 * 32.0, 9.0, 32.0, 32.0)),
        _ => None,
    }
    .filter(|r| r.w > 20.0 && r.h > 20.0 && r.x >= 0.0)
}
pub fn next(m: &Model, n: u8, back: bool) -> u8 {
    let mut way: Vec<u8> = if back { (0..=n).rev().collect() } else { (n..=LAST).collect() };
    way.extend(0..=LAST);
    way.into_iter().find(|n| place(m, *n).is_some()).unwrap_or(LAST)
}

fn words(n: u8) -> (&'static str, &'static str) {
    match n {
        0 => (
            t("Folders", "Папки"),
            t(
                "Your places, drives and all folders. Hold the button on an arrow and move down: everything on the way opens. Shift and the wheel move it sideways.",
                "Личные папки, диски и всё дерево. Зажми стрелочку и веди вниз, и откроются все ветки по пути. Shift + колёсико двигает дерево вбок.",
            ),
        ),
        1 => (t("Favourites", "Избранное"), t("Drag folders and files here to have them at hand in every window.", "Перетащи сюда папки и файлы, которые нужны под рукой.")),
        2 => (
            t("Tabs and path", "Вкладки и путь"),
            t(
                "Ctrl+T opens a tab. Click any part of the path to go there; the arrow behind it shows what else is inside. Alt+D lets you type a path.",
                "Ctrl+T открывает вкладку. Нажми на любую часть пути, чтобы перейти туда, а стрелка рядом покажет соседние папки. Alt+D — ввести путь руками.",
            ),
        ),
        3 => (
            t("Files", "Файлы"),
            t(
                "Just type, and names that fit are marked. Space shows a file large, F2 renames, also many at once. Ctrl+Shift+1…9 gives a colour label, 0 takes it away.",
                "Просто начни печатать, и подходящие имена подсветятся. Пробел показывает файл крупно, F2 переименовывает, в том числе много сразу. Ctrl+Shift+1…9 ставит цветную метку, 0 убирает.",
            ),
        ),
        4 => (t("Preview", "Просмотр"), t("Films, sounds and pictures play here, with their size and length.", "Здесь видно выбранный файл: видео, звук или картинку, его размер и длительность.")),
        5 => (
            t("How it looks", "Вид окна"),
            t(
                "A map of what takes up the space, list or pictures, the tree, a second list beside the first, and the preview. With two lists Tab goes to the other one.",
                "Карта занятого места, список или эскизы, дерево, второй список рядом и просмотр. Когда списков два, между ними переключает Tab.",
            ),
        ),
        _ => (
            t("All keys", "Все клавиши"),
            t(
                "They are here, or under F1. Next to it, “…” has search on all disks, sync of folders, double files, and the tools: cleaning, startup, programs and disks.",
                "Они здесь или по F1. Рядом под «…» есть поиск по всем дискам, синхронизация папок, поиск дублей и инструменты: уборка, автозагрузка, программы и диски.",
            ),
        ),
    }
}

/// Beside what is shown, where there is room, and otherwise on it.
fn beside(a: Rect, (w, h): (f32, f32), (ww, wh): (f32, f32)) -> Rect {
    const D: f32 = 14.0;
    let (x, y) = ((a.cx() - w / 2.0).clamp(D, (ww - w - D).max(D)), (a.y + 40.0).clamp(D, (wh - h - D).max(D)));
    if a.w > w + 2.0 * D && a.h > h + 2.0 * D && a.w > ww * 0.35 {
        return rect(a.cx() - w / 2.0, a.cy() - h / 2.0, w, h);
    }
    if a.h < wh * 0.4 {
        return rect(x, if a.bottom() + D + h < wh { a.bottom() + D } else { (a.y - D - h).max(D) }, w, h);
    }
    rect(if a.right() + D + w < ww { a.right() + D } else { (a.x - D - w).max(D) }, y, w, h)
}

pub fn draw(i: &mut Ink, n: u8, w: f32, h: f32, sheet: Color) {
    let m = i.m;
    let pal = m.pal;
    let a = place(m, n).unwrap_or(rect(w / 2.0, h / 2.0, 0.0, 0.0));
    let dark = Color::BLACK.alpha(0.55);
    for r in [rect(0.0, 0.0, w, a.y), rect(0.0, a.bottom(), w, h - a.bottom()), rect(0.0, a.y, a.x, a.h), rect(a.right(), a.y, w - a.right(), a.h)] {
        i.p.fill(r, 0.0, dark);
    }
    i.p.stroke(a, 10.0, 2.0, i.mark());
    // Nothing behind it can be pressed meanwhile.
    i.spots.push((rect(0.0, 0.0, w, h), Hit::Sheet));
    let (title, text) = words(n);
    let style = TextStyle { size: 13.0, weight: 400, align: Align::Left, color: pal.dim, wrap: true };
    let wide = W.min(w - 28.0);
    let th = i.p.shared().measure(text, 13.0, 400, Some(wide - 2.0 * PAD)).1.ceil();
    let r = beside(a, (wide, PAD + 30.0 + th + 18.0 + 32.0 + 16.0), (w, h));
    i.p.fill(r, 14.0, sheet);
    i.p.stroke(r.inset(0.5, 0.5), 14.0, 1.0, pal.rim);
    let line = |weight, size, color| TextStyle { size, weight, align: Align::Left, color, wrap: false };
    i.p.text(title, rect(r.x + PAD, r.y + PAD - 4.0, r.w - 2.0 * PAD, 24.0), line(600, 16.0, pal.text));
    i.p.text(text, rect(r.x + PAD, r.y + PAD + 28.0, r.w - 2.0 * PAD, th + 2.0), style);
    let y = r.bottom() - 16.0 - 32.0;
    for k in 0..=LAST {
        let x = r.x + PAD + k as f32 * 11.0 + if k > n { 11.0 } else { 0.0 };
        i.p.fill(rect(x, y + 13.0, if k == n { 17.0 } else { 6.0 }, 6.0), 3.0, if k == n { pal.accent } else { pal.track });
    }
    let mut x = r.right() - PAD;
    let mut button = |i: &mut Ink, word: &str, hit: Hit, main: bool| {
        let bw = i.p.measure(word, 13.0, 600) + 34.0;
        x -= bw;
        let b = rect(x, y, bw, 32.0);
        let lit = i.lit(b, hit);
        i.p.fill(b, 10.0, if main { pal.accent.mix(pal.text, 0.12 * lit) } else { pal.track.alpha(pal.track.a * lit) });
        i.p.text(word, b, TextStyle { align: Align::Center, ..line(600, 13.0, if main { pal.on_accent } else { pal.dim }) });
        x -= 4.0;
    };
    if n == LAST {
        button(i, t("Done", "Готово"), Hit::Cancel, true);
    } else {
        button(i, t("Continue", "Далее"), Hit::Tour(n + 1), true);
    }
    if n == 0 {
        button(i, t("Skip", "Пропустить"), Hit::Cancel, false);
    } else {
        button(i, t("Back", "Назад"), Hit::Tour(n - 1), false);
    }
}
