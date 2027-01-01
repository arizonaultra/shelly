//! The tools for the whole computer in one sheet: finding a file on any disk, sweeping, what starts with
//! Windows, removing programs, the health of the disks, and who keeps a file busy.
use super::map::cross;
use super::view::*;
use super::*;
use smooth_compose::{Align, TextStyle};
use smooth_core::color::Color;
use smooth_platform::apps::Program;
use smooth_platform::care::{self, Disk, Heap, Holder, Junk, Speed, Starter};
use smooth_platform::index::Quit;
use smooth_platform::traces::Trace;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Find,
    Sweep,
    Start,
    Programs,
    Disks,
    Held,
}
/// What can be pressed there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Page(Page),
    Row(usize),
    /// The box or the switch of a line.
    Tick(usize),
    Do(usize, Deed),
    /// The big button at the foot.
    Go,
    Again,
    /// From what was left behind to the list of programs.
    Back,
    /// Whether the registry is looked through.
    Registry,
    /// The file that brings back what was taken out of it.
    Copy,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Show,
    Remove,
    Speed,
    Close,
    End,
}
/// What comes back from the other threads.
pub enum News {
    Names,
    Hits(u64, Vec<Entry>, usize),
    Heap(Junk, Heap),
    /// All ticked ones were swept: so much is gone.
    Swept(u64),
    Starters(Vec<Starter>),
    Allowed(Starter, bool, std::result::Result<(), String>),
    Programs(Vec<Program>),
    /// `None`: it was not removed after all.
    Left(String, Option<Vec<(String, u64)>>),
    Traces(String, Vec<Trace>),
    /// They were taken out, and this file brings them back.
    Untraced(std::result::Result<PathBuf, String>),
    Disks(Vec<Disk>),
    Speed(String, std::result::Result<Speed, String>),
    Held(Vec<Holder>),
}
#[derive(Default)]
pub struct Remains {
    pub program: Program,
    pub list: Vec<(String, u64, bool)>,
    /// In the registry, below the folders.
    pub traces: Vec<(Trace, bool)>,
    /// It is being looked through, or changed.
    pub busy: bool,
    pub copy: Option<PathBuf>,
}
impl Remains {
    fn len(&self) -> usize {
        self.list.len() + self.traces.len()
    }
    pub fn ticked(&self) -> Vec<Trace> {
        self.traces.iter().filter(|x| x.1).map(|x| x.0.clone()).collect()
    }
}
#[derive(Default)]
pub struct Kit {
    pub page: Page,
    pub list: Scroll,
    pub pick: Option<usize>,
    /// Pressed once. The second time it is done.
    pub sure: Option<Key>,
    pub dir: String,
    pub finder: Option<Quit>,
    pub words: String,
    pub hits: Vec<Rc<Entry>>,
    pub all: usize,
    /// So that a list of old names is asked again when the new ones are there.
    pub asked: Option<Instant>,
    pub heaps: Vec<(Junk, Option<Heap>, bool)>,
    pub sweeping: bool,
    pub freed: u64,
    pub starters: Option<Vec<Starter>>,
    pub programs: Option<Vec<Program>>,
    pub name: String,
    /// It is being removed.
    pub going: Option<String>,
    pub remains: Option<Remains>,
    /// The registry is looked through as well.
    pub registry: bool,
    pub disks: Option<Vec<Disk>>,
    /// By letter.
    pub speeds: HashMap<String, Option<Speed>>,
    pub testing: Option<(String, Arc<AtomicU64>)>,
    pub held: Vec<String>,
    pub holders: Option<Vec<Holder>>,
}

/// One line, whatever it is about.
#[derive(Default)]
pub struct Line {
    pub glyph: char,
    /// Whose icon it has, if any.
    pub file: String,
    pub entry: Option<Rc<Entry>>,
    pub title: String,
    pub note: String,
    pub more: String,
    pub right: String,
    pub tick: Option<bool>,
    pub switch: Option<bool>,
    pub keys: Vec<(&'static str, Deed)>,
    pub faint: bool,
    /// 1: watch it, 2: bad.
    pub alarm: u8,
    pub well: bool,
}
pub fn page_name(p: Page) -> &'static str {
    match p {
        Page::Find => t("Find anywhere", "Найти везде"),
        Page::Sweep => t("Clean up", "Уборка"),
        Page::Start => t("Startup", "Автозагрузка"),
        Page::Programs => t("Programs", "Программы"),
        Page::Disks => t("Disks", "Диски"),
        Page::Held => t("Who uses it", "Кто держит файл"),
    }
}
fn page_sign(p: Page) -> char {
    match p {
        Page::Find => '\u{E721}',
        Page::Sweep => '\u{EA99}',
        Page::Start => '\u{E7E8}',
        Page::Programs => '\u{E71D}',
        Page::Disks => '\u{EDA2}',
        Page::Held => '\u{E72E}',
    }
}
fn junk_name(j: Junk) -> (char, &'static str, &'static str) {
    match j {
        Junk::Temp => ('\u{E823}', t("Temporary files", "Временные файлы"), t("Not touched for two days; what is in use stays", "Не менялись два дня; занятое не трогаю")),
        Junk::WindowsTemp => {
            ('\u{E823}', t("Temporary files of Windows", "Временные файлы Windows"), t("Only what may be deleted without an administrator", "Только то, что можно удалить без прав администратора"))
        }
        Junk::Reports => ('\u{E9F9}', t("Crash reports", "Отчёты о сбоях"), t("Written by programs that crashed", "Остались от программ, которые падали")),
        Junk::Shaders => ('\u{E7FC}', t("Shader cache", "Кэш шейдеров"), t("Not used for a week; games make it anew", "Не нужен уже неделю; игры соберут его заново")),
        Junk::Adobe => ('\u{E714}', t("Adobe media cache", "Медиакэш Adobe"), t("Premiere makes it anew when a project is opened", "Premiere соберёт его заново, когда откроешь проект")),
        Junk::Downloads => ('\u{E896}', t("Old downloads", "Старые загрузки"), t("Older than 90 days. They go to the bin", "Старше 90 дней. Уйдут в корзину")),
        Junk::Empty => ('\u{E8B7}', t("Empty folders", "Пустые папки"), t("In the folder that is open", "В открытой папке")),
        Junk::Bin => ('\u{E74D}', t("Recycle bin", "Корзина"), t("Cannot be brought back afterwards", "Вернуть потом не получится")),
    }
}
impl Kit {
    pub fn new(page: Page, dir: String) -> Kit {
        let heaps = care::JUNK.into_iter().map(|j| (j, None, matches!(j, Junk::Temp | Junk::Reports | Junk::Shaders))).collect();
        Kit { page, dir, heaps, ..Default::default() }
    }
    pub fn field(&self) -> Option<&String> {
        match self.page {
            Page::Find => Some(&self.words),
            Page::Programs if self.remains.is_none() => Some(&self.name),
            _ => None,
        }
    }
    /// The programs that fit what was typed.
    pub fn fitting(&self) -> Vec<&Program> {
        let s = self.name.trim().to_lowercase();
        self.programs.iter().flatten().filter(|p| s.is_empty() || p.entry.name.to_lowercase().contains(&s) || p.maker.to_lowercase().contains(&s)).collect()
    }
    pub fn count(&self) -> usize {
        match self.page {
            Page::Find => self.hits.len(),
            Page::Sweep => self.heaps.len(),
            Page::Start => self.starters.as_ref().map_or(0, |v| v.len()),
            Page::Programs => self.remains.as_ref().map_or_else(|| self.fitting().len(), |r| r.len()),
            Page::Disks => self.disks.as_ref().map_or(0, |v| v.len()),
            Page::Held => self.holders.as_ref().map_or(0, |v| v.len()),
        }
    }
    pub fn tall(&self) -> f32 {
        if self.page == Page::Disks {
            78.0
        } else {
            46.0
        }
    }
    pub fn clamp(&mut self, w: f32, h: f32) {
        let most = (self.count() as f32 * self.tall() - lay(w, h, self).list.h).max(0.0);
        self.list.to = self.list.to.clamp(0.0, most);
        self.list.at = self.list.at.clamp(0.0, most);
    }
    /// How much the ticked ones take.
    fn chosen(&self) -> u64 {
        match &self.remains {
            Some(r) if self.page == Page::Programs => r.list.iter().filter(|x| x.2).map(|x| x.1).sum(),
            _ => self.heaps.iter().filter(|h| h.2).filter_map(|h| h.1.as_ref()).map(|h| h.size).sum(),
        }
    }
    pub fn able(&self) -> bool {
        match self.page {
            // What is not counted yet cannot be agreed to.
            Page::Sweep => !self.sweeping && !self.heaps.iter().any(|h| h.2 && h.1.is_none()) && self.heaps.iter().any(|h| h.2 && h.1.as_ref().is_some_and(|h| h.files > 0 || !h.paths.is_empty())),
            Page::Programs => self.remains.as_ref().is_some_and(|r| !r.busy && (r.list.iter().any(|x| x.2) || r.traces.iter().any(|x| x.1))),
            _ => false,
        }
    }
    fn line(&self, k: usize, ru: bool) -> Option<Line> {
        Some(match self.page {
            Page::Find => {
                let e = self.hits.get(k)?;
                let right = if e.folder { String::new() } else { size_text(e.size, ru) };
                Line { title: e.name.clone(), note: parent(&e.path), right, entry: Some(e.clone()), ..Default::default() }
            }
            Page::Sweep => {
                let (j, h, on) = self.heaps.get(k)?;
                let (glyph, name, note) = junk_name(*j);
                let mut l = Line { glyph, title: name.into(), note: note.into(), tick: Some(*on), ..Default::default() };
                match h {
                    None => l.right = "…".into(),
                    Some(h) if h.files == 0 && h.paths.is_empty() => (l.right, l.faint) = (t("nothing", "пусто").into(), true),
                    Some(h) if *j == Junk::Empty => {
                        l.right = h.files.to_string();
                        l.note = h.paths.iter().take(3).map(|p| p.to_string_lossy()).collect::<Vec<_>>().join(" · ");
                    }
                    Some(h) => l.right = size_text(h.size, ru),
                }
                if *j == Junk::Empty && !care::may_look_for_empty(&self.dir) {
                    l.note = t("Open a folder of your own first: not here, programs need them", "Сначала открой свою папку: в системных пустые папки нужны программам").into();
                } else if *j == Junk::Downloads && h.as_ref().is_some_and(|h| !h.paths.is_empty()) {
                    l.keys.push((t("Show", "Показать"), Deed::Show));
                }
                l
            }
            Page::Start => {
                let s = self.starters.as_ref()?.get(k)?;
                let note = match s.from {
                    _ if s.lost => format!("{} · {}", t("The program is gone", "Программы уже нет"), s.exe),
                    care::From::Store => t("From the Store", "Из магазина Windows").into(),
                    _ => s.command.clone(),
                };
                let right = if s.guarded() { t("for all users", "для всех").into() } else { String::new() };
                Line { glyph: '\u{ECAA}', file: s.exe.clone(), title: s.name.clone(), note, right, switch: Some(s.on), faint: !s.on, alarm: s.lost as u8, ..Default::default() }
            }
            Page::Programs => match &self.remains {
                Some(r) if k >= r.list.len() => {
                    let (x, on) = r.traces.get(k - r.list.len())?;
                    Line {
                        glyph: '\u{EA86}',
                        title: x.name().into(),
                        note: x.full(),
                        right: if x.all { t("registry, for all users", "реестр, для всех") } else { t("registry", "реестр") }.into(),
                        tick: Some(*on),
                        ..Default::default()
                    }
                }
                Some(r) => {
                    let (p, size, on) = r.list.get(k)?;
                    Line {
                        glyph: '\u{E8B7}',
                        title: name_of(p).into(),
                        note: p.clone(),
                        right: size_text(*size, ru),
                        tick: Some(*on),
                        keys: vec![(t("Show", "Показать"), Deed::Show)],
                        ..Default::default()
                    }
                }
                None => {
                    let v = self.fitting();
                    let p = v.get(k)?;
                    let day = |d: &str| (d.len() == 8 && d.is_ascii()).then(|| format!("{}.{}.{}", &d[6..], &d[4..6], &d[..4]));
                    let note = [Some(p.maker.clone()), Some(p.version.clone()), day(&p.date)].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    let going = self.going.as_ref() == Some(&p.entry.key);
                    let file = p.entry.icon.trim_matches('"').rsplit_once(',').map_or(p.entry.icon.trim_matches('"'), |x| x.0.trim_matches('"')).to_string();
                    let right = if going {
                        t("being removed…", "удаляется…").into()
                    } else if p.size > 0 {
                        size_text(p.size, ru)
                    } else {
                        String::new()
                    };
                    let keys = if self.going.is_none() { vec![(t("Remove", "Удалить"), Deed::Remove)] } else { vec![] };
                    Line { glyph: '\u{ECAA}', file, title: p.entry.name.clone(), note, right, keys, ..Default::default() }
                }
            },
            Page::Disks => {
                let d = self.disks.as_ref()?.get(k)?;
                let mut l = Line { glyph: '\u{EDA2}', title: [d.letters.join(" "), d.model.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "), ..Default::default() };
                let kind = match d.spins {
                    Some(true) => t("hard disk", "жёсткий диск"),
                    Some(false) => "SSD",
                    None => "",
                };
                let mut v = vec![size_text(d.size, ru), d.bus.clone(), kind.into()];
                v.extend(d.celsius.map(|c| format!("{c}°")));
                if let Some(h) = &d.health {
                    v.push(format!("{} {} %", t("worn", "износ"), h.worn));
                    v.push(format!("{} {}", number(h.hours), t("hours", "ч работы")));
                    v.push(format!("{} {}", t("written", "записано"), size_text(h.written, ru)));
                    if h.errors > 0 {
                        v.push(format!("{}: {}", t("errors", "ошибок"), number(h.errors)));
                    }
                }
                l.note = v.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                l.alarm = alarm(d);
                l.well = d.health.is_some() || d.failing.is_some();
                l.right = match (l.alarm, l.well) {
                    (2, _) => t("Copy your files off it", "Пора спасать файлы").into(),
                    (1, _) => t("Keep an eye on it", "Стоит присмотреться").into(),
                    (_, true) => t("Healthy", "В порядке").into(),
                    _ => t("Says nothing about itself", "О себе не сообщает").into(),
                };
                let first = d.letters.first();
                let testing = self.testing.as_ref().filter(|x| Some(&x.0) == first);
                l.more = match (testing, first.and_then(|l| self.speeds.get(l))) {
                    (Some(x), _) => format!("{} {} %", t("Measuring…", "Измеряю…"), x.1.load(Relaxed).min(100)),
                    (_, Some(Some(s))) => {
                        let mb = |v: f64| number((v / 1e6).round() as u64);
                        format!(
                            "{} {} · {} {} {} · {} {}",
                            t("Reads", "Чтение"),
                            mb(s.read),
                            t("writes", "запись"),
                            mb(s.write),
                            t("MB/s", "МБ/с"),
                            t("small reads a second:", "мелких чтений в секунду:"),
                            number(s.hops as u64)
                        )
                    }
                    (_, Some(None)) => t("Could not be measured: it needs 3 GB of free space", "Измерить не вышло: нужно 3 ГБ свободного места").into(),
                    _ if first.is_none() => t("Has no letter", "Без буквы").into(),
                    _ => String::new(),
                };
                if first.is_some() && self.testing.is_none() {
                    l.keys.push((t("Measure the speed", "Измерить скорость"), Deed::Speed));
                }
                l
            }
            Page::Held => {
                let h = self.holders.as_ref()?.get(k)?;
                let keys = if h.system { vec![] } else { vec![(t("End", "Завершить"), Deed::End), (t("Close", "Закрыть"), Deed::Close)] };
                let right = if h.system { t("part of Windows", "часть Windows").into() } else { String::new() };
                Line {
                    glyph: '\u{ECAA}',
                    file: h.exe.clone(),
                    title: h.name.clone(),
                    note: if h.exe.is_empty() { t("Needs an administrator to be seen", "Видна только администратору").into() } else { h.exe.clone() },
                    right,
                    keys,
                    ..Default::default()
                }
            }
        })
    }
    /// What is said under the name of the page.
    fn about(&self, ru: bool) -> String {
        match self.page {
            Page::Find => {
                let Some(f) = &self.finder else { return String::new() };
                let f = &f.0;
                let known = f.names.try_read().map_or(0, |n| n.len() as u64);
                let going = f.busy.load(Relaxed);
                let seen = number(f.seen.load(Relaxed));
                match (self.words.trim().is_empty(), going) {
                    (false, _) => format!(
                        "{}: {}{}",
                        t("Found", "Найдено"),
                        number(self.all as u64),
                        if going { format!(" · {} {seen}", t("still reading the disks:", "ещё читаю диски:")) } else { String::new() }
                    ),
                    (_, true) if known > 0 && f.seen.load(Relaxed) < known => format!("{} · {} {seen}", t("Ready", "Можно искать"), t("refreshing the list:", "обновляю список:")),
                    (_, true) => format!("{} {seen}", t("Reading the disks:", "Читаю диски:")),
                    _ => format!("{} {}", number(known), t("files and folders on all disks", "файлов и папок на всех дисках")),
                }
            }
            Page::Sweep if self.sweeping => t("Cleaning…", "Убираю…").into(),
            Page::Sweep if self.freed > 0 => format!("{} {}", t("Freed:", "Освобождено:"), size_text(self.freed, ru)),
            Page::Sweep => t("Nothing goes before the button is pressed", "Пока не нажмёшь кнопку, ничего не удаляется").into(),
            Page::Start => t("The switch only stops it from starting. The program stays", "Переключатель только отменяет запуск. Сама программа остаётся").into(),
            Page::Programs => match &self.remains {
                Some(r) if r.busy => format!("{}: {}", r.program.entry.name, t("one moment, the registry…", "секунду, реестр…")),
                Some(Remains { copy: Some(_), .. }) => t("Taken out of the registry. A double click on the copy brings it back", "Убрано из реестра. Двойной клик по копии вернёт всё назад").into(),
                Some(r) if r.len() == 0 => format!("{}: {}", r.program.entry.name, t("nothing was left behind", "ничего не осталось")),
                Some(r) => format!("{}: {}", r.program.entry.name, t("this seems to be left. Tick what may go", "похоже, осталось это. Отметь, что убрать")),
                None => t("After the uninstaller I look for what it left behind", "После удаления поищу, что осталось").into(),
            },
            Page::Disks => t("Measuring writes a file of 1 GB and deletes it", "Для замера запишу файл на 1 ГБ и сразу удалю").into(),
            Page::Held => match self.held.as_slice() {
                [one] => one.clone(),
                v => format!("{} {}", t("Chosen:", "Выбрано:"), v.len()),
            },
        }
    }
    fn nothing(&self) -> &'static str {
        match self.page {
            Page::Find if self.words.trim().is_empty() => {
                t("Type a part of a name. *.mov finds an ending, work\\ looks at folders, too", "Введи часть имени. *.mov ищет по окончанию, work\\ смотрит и на папки")
            }
            Page::Find if self.finder.as_ref().is_some_and(|f| f.0.old.load(Relaxed)) => t("Nothing yet. I am still reading the disks", "Пока ничего. Я ещё читаю диски"),
            Page::Find => t("Nothing found", "Ничего не нашлось"),
            Page::Start if self.starters.is_some() => t("Nothing starts with Windows", "Вместе с Windows ничего не запускается"),
            Page::Programs if self.remains.is_some() => t("Clean", "Чисто"),
            Page::Programs if self.programs.is_some() => t("Nothing found", "Ничего не нашлось"),
            Page::Held if self.holders.is_some() => t(
                "Nobody uses it. If it still cannot be deleted, a program with administrator rights may have it",
                "Никто не держит. Если файл всё равно не удаляется, его может держать программа с правами администратора",
            ),
            _ => t("One moment…", "Секунду…"),
        }
    }
}
/// How worried one should be about a disk.
fn alarm(d: &Disk) -> u8 {
    let h = d.health.unwrap_or_default();
    // Too hot (bit 1) passes; the others do not.
    if d.failing == Some(true) || h.warning & !2 != 0 || h.spare < h.spare_least {
        2
    } else if h.errors > 0 || h.worn >= 90 || d.celsius.is_some_and(|c| c >= 70) {
        1
    } else {
        0
    }
}

pub struct Lay {
    pub side: Rect,
    pub head: Rect,
    pub field: Rect,
    pub list: Rect,
    pub foot: Rect,
}
pub fn lay(w: f32, h: f32, k: &Kit) -> Lay {
    let mut r = map::inner(w, h);
    let mut side = r.cut_left(if r.w > 640.0 { 176.0 } else { 40.0 });
    side.y += 2.0;
    r.cut_left(16.0);
    let head = r.cut_top(48.0);
    let field = if k.field().is_some() {
        let f = r.cut_top(32.0);
        r.cut_top(10.0);
        f
    } else {
        rect(r.x, r.y, r.w, 0.0)
    };
    let foot = if matches!(k.page, Page::Sweep | Page::Programs) { r.cut_bottom(44.0) } else { rect(r.x, r.bottom(), r.w, 0.0) };
    Lay { side, head, field, list: r, foot }
}
fn st(size: f32, weight: u16, color: Color, align: Align) -> TextStyle {
    TextStyle { size, weight, align, color, wrap: false }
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
/// A button as wide as its words, at the right end of `r`.
fn button(i: &mut Ink, r: &mut Rect, s: &str, main: bool, able: bool, key: Key) {
    let pal = i.m.pal;
    let b = r.cut_right(i.p.measure(s, 12.5, 500) + 24.0);
    r.cut_right(6.0);
    let b = b.center(b.w, 28.0);
    let lit = if able { i.lit(b, Hit::Kit(key)) } else { 0.0 };
    let ground = if main && able { pal.accent.mix(pal.text, lit * 0.12) } else { pal.well.mix(pal.track, lit) };
    i.p.fill(b, 7.0, ground);
    let col = if !able {
        pal.faint
    } else if main {
        pal.on_accent
    } else {
        pal.text
    };
    i.p.text(s, b, st(12.5, 500, col, Align::Center));
}
pub fn draw(i: &mut Ink, k: &Kit) {
    let pal = i.m.pal;
    let ru = i.m.ru;
    let l = lay(i.m.w, i.m.h, k);
    let mut side = l.side;
    for p in [Page::Find, Page::Sweep, Page::Start, Page::Programs, Page::Disks, Page::Held] {
        if p == Page::Held && k.held.is_empty() {
            continue;
        }
        let b = side.cut_top(36.0).inset(0.0, 1.0);
        let lit = i.lit(b, Hit::Kit(Key::Page(p)));
        let on = p == k.page;
        i.p.fill(b, 8.0, if on { pal.accent.alpha(0.24) } else { pal.track.alpha(pal.track.a * lit) });
        i.p.icon(page_sign(p), rect(b.x + 6.0, b.y, 28.0, b.h), 14.0, if on { pal.text } else { pal.dim });
        if b.w > 80.0 {
            i.p.text(page_name(p), rect(b.x + 40.0, b.y, b.w - 44.0, b.h), st(13.0, if on { 600 } else { 400 }, if on { pal.text } else { pal.dim }, Align::Left));
        }
    }
    let mut head = l.head;
    for (glyph, h, seen) in [('\u{E711}', Hit::Cancel, true), ('\u{E72C}', Hit::Kit(Key::Again), k.page != Page::Find)] {
        if seen {
            let b = head.cut_right(30.0);
            let b = rect(b.x, b.y, 30.0, 30.0);
            let lit = i.lit(b, h);
            i.p.fill(b, 7.0, pal.track.alpha(pal.track.a * lit));
            i.p.icon(glyph, b, 13.0, pal.dim);
        }
    }
    if k.page == Page::Programs && k.remains.is_some() {
        let b = head.cut_left(34.0);
        let b = rect(b.x, b.y - 2.0, 28.0, 28.0);
        let lit = i.lit(b, Hit::Kit(Key::Back));
        i.p.fill(b, 7.0, pal.track.alpha(pal.track.a * lit));
        i.p.icon('\u{E72B}', b, 12.0, pal.text);
    }
    i.p.text(page_name(k.page), rect(head.x, head.y, head.w, 24.0), st(17.0, 600, pal.text, Align::Left));
    i.p.text(&k.about(ru), rect(head.x, head.y + 23.0, head.w, 18.0), st(12.0, 400, if k.freed > 0 && k.page == Page::Sweep { pal.good } else { pal.dim }, Align::Left));
    if let Some(s) = k.field() {
        i.field(l.field, &Field::Kit, s, if k.page == Page::Find { t("Part of a name", "Часть имени") } else { t("Name of a program", "Название программы") });
    }
    let n = k.count();
    if n == 0 {
        let s = k.nothing();
        let c = TextStyle { wrap: true, ..st(13.5, 400, pal.dim, Align::Center) };
        i.p.text(s, l.list.center((l.list.w - 40.0).min(460.0), 60.0), c);
    }
    i.p.clip(l.list);
    let tall = k.tall();
    let from = (k.list.at / tall) as usize;
    for n in from..n.min(from + (l.list.h / tall) as usize + 2) {
        let r = rect(l.list.x, l.list.y + n as f32 * tall - k.list.at, l.list.w - 8.0, tall);
        let Some(x) = k.line(n, ru) else { continue };
        row(i, k, n, x, r, l.list);
    }
    i.p.unclip();
    let long = n as f32 * tall;
    if long > l.list.h + 0.5 {
        let h = (l.list.h * l.list.h / long).max(24.0);
        let y = l.list.y + (l.list.h - h) * (k.list.at / (long - l.list.h)).clamp(0.0, 1.0);
        i.p.fill(rect(l.list.right() - 3.0, y, 3.0, h), 1.5, pal.faint.alpha(pal.faint.a * 0.6));
    }
    if l.foot.h > 0.0 {
        let mut f = l.foot;
        f.cut_top(12.0);
        if k.page == Page::Programs {
            registry(i, k, &mut f);
        }
        let sure = k.sure == Some(Key::Go);
        let sum = size_text(k.chosen(), ru);
        let s = match (sure, k.page) {
            (true, _) => t("Really? Press once more", "Точно? Нажми ещё раз").to_string(),
            (_, Page::Sweep) => format!("{} · {sum}", t("Clean up what is ticked", "Убрать отмеченное")),
            _ => match k.remains.as_ref().map_or(0, |r| r.ticked().len()) {
                0 => format!("{} · {sum}", t("To the bin", "В корзину")),
                n if k.chosen() == 0 => format!("{} · {}: {n}", t("Remove", "Убрать"), t("in the registry", "в реестре")),
                n => format!("{} · {sum} · {}: {n}", t("Remove", "Убрать"), t("in the registry", "в реестре")),
            },
        };
        if k.page == Page::Sweep || k.remains.is_some() {
            button(i, &mut f, &s, true, k.able(), Key::Go);
        }
        if k.page == Page::Programs && k.remains.as_ref().is_some_and(|r| r.copy.is_some()) {
            button(i, &mut f, t("Show the copy", "Показать копию"), false, true, Key::Copy);
        }
        let blocked = k.page == Page::Sweep && k.heaps.iter().any(|h| h.0 == Junk::Adobe && h.2);
        if blocked {
            i.small(t("The Adobe cache only goes while Premiere and After Effects are closed", "Кэш Adobe уберётся, только если Premiere и After Effects закрыты"), f, pal.dim, Align::Left);
        }
    }
}
/// The switch at the left end of the foot.
fn registry(i: &mut Ink, k: &Kit, f: &mut Rect) {
    let pal = i.m.pal;
    let s = t("Look in the registry, too", "Искать и в реестре");
    let b = f.cut_left(54.0 + i.p.measure(s, 12.5, 500));
    let b = b.center(b.w, 28.0);
    let lit = i.lit(b, Hit::Kit(Key::Registry));
    toggle(i, rect(b.x, b.y, 34.0, b.h).center(34.0, 18.0), k.registry);
    i.p.text(s, rect(b.x + 44.0, b.y, b.w - 44.0, b.h), st(12.5, 500, pal.dim.mix(pal.text, lit), Align::Left));
}
fn toggle(i: &mut Ink, c: Rect, on: bool) {
    let pal = i.m.pal;
    i.p.fill(c, 9.0, if on { pal.accent } else { pal.track });
    i.p.fill(rect(if on { c.right() - 16.0 } else { c.x + 2.0 }, c.y + 2.0, 14.0, 14.0), 7.0, if on { pal.on_accent } else { pal.dim });
}
fn row(i: &mut Ink, k: &Kit, n: usize, x: Line, r: Rect, all: Rect) {
    let pal = i.m.pal;
    let Some(seen) = cross(r, all) else { return };
    let lit = i.lit(seen, Hit::Kit(Key::Row(n)));
    i.p.fill(r.inset(0.0, 1.0), 8.0, if k.pick == Some(n) { pal.accent.alpha(0.24) } else { pal.track.alpha(pal.track.a * 0.7 * lit) });
    let mut b = r.inset(10.0, 0.0);
    // Nothing outside the list can be pressed.
    let whole = |c: Rect| cross(c, all).is_some_and(|s| s.h > c.h - 1.0);
    if let Some(on) = x.tick {
        let c = b.cut_left(26.0);
        let c = rect(c.x, c.y, 18.0, c.h).center(16.0, 16.0);
        if on {
            i.p.fill(c, 4.0, pal.accent);
            i.p.icon('\u{E73E}', c, 9.5, pal.on_accent);
        } else {
            i.p.stroke(c.inset(0.6, 0.6), 4.0, 1.2, pal.faint);
        }
    }
    let pic = b.cut_left(34.0);
    let pic = rect(pic.x, pic.y, 24.0, pic.h).center(22.0, 22.0);
    let faded = if x.faint { 0.5 } else { 1.0 };
    let shot = if x.file.is_empty() { None } else { i.m.picture(format!("i:{}", x.file), &x.file) };
    match (&x.entry, shot) {
        (Some(e), _) => i.icon(e, pic, 1.0),
        (_, Some(p)) => i.p.image_fit(&p, pic, faded),
        _ => i.p.icon(x.glyph, pic, 17.0, pal.dim.alpha(pal.dim.a * faded)),
    }
    if let Some(on) = x.switch {
        let c = b.cut_right(42.0).center(34.0, 18.0);
        if whole(c) {
            i.spots.push((c.inset(-6.0, -8.0), Hit::Kit(Key::Tick(n))));
        }
        toggle(i, c, on);
        b.cut_right(8.0);
    }
    let mut c = b;
    for (s, d) in &x.keys {
        let key = Key::Do(n, *d);
        let sure = k.sure == Some(key);
        let from = c.right();
        let words = if sure { t("Really?", "Точно?") } else { s };
        let wide = i.p.measure(words, 12.5, 500) + 24.0;
        if whole(rect(from - wide, r.cy() - 14.0, wide, 28.0)) {
            button(i, &mut c, words, sure, true, key);
        } else {
            c.cut_right(wide + 6.0);
        }
    }
    b = c;
    if !x.right.is_empty() {
        let w = i.p.measure(&x.right, 12.5, 500) + 14.0;
        let q = b.cut_right(w.min(b.w * 0.5));
        let col = [if k.page == Page::Disks && x.well { pal.good } else { pal.dim }, pal.warn, pal.bad][x.alarm.min(2) as usize];
        i.p.text(&x.right, q, st(12.5, 500, if x.faint { pal.faint } else { col }, Align::Right));
        b.cut_right(10.0);
    }
    let high = if x.more.is_empty() { 36.0 } else { 54.0 };
    let b = b.center(b.w, high);
    let main = if x.faint { pal.dim } else { pal.text };
    i.p.text(&x.title, rect(b.x, b.y, b.w, 19.0), st(13.5, 500, main, Align::Left));
    i.p.text(&x.note, rect(b.x, b.y + 18.0, b.w, 17.0), st(11.5, 400, if x.alarm > 0 && k.page == Page::Start { pal.warn } else { pal.dim }, Align::Left));
    if !x.more.is_empty() {
        i.p.text(&x.more, rect(b.x, b.y + 36.0, b.w, 17.0), st(12.0, 500, pal.text, Align::Left));
    }
}

/// For pictures of it.
pub fn demo(page: &str, work: &str) -> Kit {
    let gb = |n: f32| (n * (1u64 << 30) as f32) as u64;
    let e = |n: &str, folder: bool, size: u64| Rc::new(Entry { name: n.into(), path: join(&join(work, "SOURCE"), n), folder, size, ..Default::default() });
    let mut k = Kit::new(Page::Find, work.into());
    if page.starts_with("sweep") {
        k.page = Page::Sweep;
        for (h, (n, s)) in k.heaps.iter_mut().zip([(3120, 12.4), (0, 0.0), (12, 0.06), (230, 0.4), (85, 8.7), (3144, 10.3), (212, 25.4), (3, 0.0)]) {
            h.1 = Some(Heap { files: n, size: gb(s), paths: if n == 0 { vec![] } else { vec![join(work, "OLD").into(), join(work, "EXPORT").into()] } });
        }
    } else if page.starts_with("start") {
        k.page = Page::Start;
        let s = |name: &str, exe: &str, on, lost, from| Starter { from, key: name.into(), name: name.into(), exe: String::new(), command: exe.into(), on, lost };
        k.starters = Some(vec![
            s("Shelly", r"C:\Apps\Shelly\shelly.exe", true, false, care::From::Run(0)),
            s("Audio Console", r"C:\Apps\Audio\console.exe -tray", true, false, care::From::Run(1)),
            s("Old Updater", r"C:\Apps\Old\update.exe", true, true, care::From::Run(0)),
            s("Notes", "", false, false, care::From::Store),
        ]);
    } else if page.starts_with("programs") {
        k.page = Page::Programs;
        let p = |name: &str, maker: &str, size: f32, date: &str| Program {
            entry: smooth_core::removal::Entry { key: name.into(), name: name.into(), ..Default::default() },
            maker: maker.into(),
            version: "3.1".into(),
            size: gb(size),
            date: date.into(),
        };
        k.programs = Some(vec![p("Dock", "Acme", 0.2, "20260312"), p("Mail", "Acme", 0.6, ""), p("Paint Studio", "Brush Ltd", 4.2, "20251101")]);
        k.sure = Some(Key::Do(1, Deed::Remove));
        if page.contains("left") {
            k.registry = true;
            let p = k.programs.as_ref().unwrap()[0].clone();
            let traces = smooth_platform::traces::sample().into_iter().enumerate().map(|(n, x)| (x, n == 0)).collect();
            k.remains = Some(Remains {
                program: p,
                traces,
                copy: page.contains("copy").then(PathBuf::new),
                busy: false,
                list: vec![(r"C:\ProgramData\Dock".into(), gb(0.3), true), (r"C:\Users\demo\AppData\Roaming\Dock".into(), gb(0.01), false)],
            });
        }
    } else if page.starts_with("disks") {
        k.page = Page::Disks;
        let h = care::Health { celsius: 48, worn: 9, spare: 100, spare_least: 10, written: 144 << 40, hours: 27_409, ..Default::default() };
        let d = |model: &str, size: f32, bus: &str, spins, letter: &str, c, health| Disk {
            model: model.into(),
            size: gb(size),
            bus: bus.into(),
            spins: Some(spins),
            letters: vec![letter.into()],
            celsius: Some(c),
            failing: Some(false),
            health,
            ..Default::default()
        };
        k.disks = Some(vec![
            d("Fast 980", 931.0, "NVMe", false, "C:", 48, Some(h)),
            d("Work 990", 1863.0, "NVMe", false, "F:", 72, Some(care::Health { errors: 3, ..h })),
            d("Archive", 3726.0, "SATA", true, "D:", 31, None),
        ]);
        k.speeds.insert("C:".into(), Some(Speed { read: 3.4e9, write: 2.9e9, hops: 212_000.0 }));
        k.testing = Some(("F:".into(), Arc::new(AtomicU64::new(42))));
    } else if page.starts_with("held") {
        k.page = Page::Held;
        let h = |pid, name: &str, exe: &str, system| Holder { pid, name: name.into(), exe: exe.into(), system };
        k.holders = Some(vec![h(1, "Adobe Premiere Pro", r"C:\Apps\Premiere\premiere.exe", false), h(2, "Windows Explorer", r"C:\Windows\explorer.exe", true)]);
    } else if !page.starts_with("find-empty") {
        k.words = "cut".into();
        k.hits = vec![e("cut v3.mov", false, gb(4.1)), e("CUTS", true, 0), e("final cut.mp4", false, gb(1.2)), e("haircut.png", false, 2 << 20)];
        (k.all, k.pick) = (1204, Some(0));
    }
    k.held = if page.starts_with("held") { vec![join(work, "cut v3.mov")] } else { vec![] };
    k
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_disk_is_judged_by_what_it_says() {
        let d = |h: care::Health| Disk { health: Some(h), ..Default::default() };
        let fine = care::Health { spare: 100, spare_least: 10, worn: 9, ..Default::default() };
        assert_eq!(alarm(&d(fine)), 0);
        assert_eq!(alarm(&d(care::Health { worn: 95, ..fine })), 1);
        assert_eq!(alarm(&d(care::Health { warning: 2, ..fine })), 0);
        assert_eq!(alarm(&d(care::Health { spare: 5, ..fine })), 2);
        assert_eq!(alarm(&Disk { failing: Some(true), ..Default::default() }), 2);
        assert_eq!(alarm(&Disk::default()), 0);
    }
    #[test]
    fn nothing_can_be_swept_before_it_was_seen() {
        let mut k = Kit::new(Page::Sweep, String::new());
        assert!(!k.able());
        k.heaps[0].1 = Some(Heap { files: 3, size: 9, paths: vec![] });
        // Two more are ticked and not counted.
        assert!(!k.able());
        k.heaps.iter_mut().skip(1).for_each(|h| h.2 = false);
        assert!(k.able() && k.chosen() == 9);
        k.heaps[0].2 = false;
        assert!(!k.able() && k.chosen() == 0);
    }
}
