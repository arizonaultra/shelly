//! The file manager: a window of its own, in a process of its own (`shelly --files`), with a tree,
//! favourites, one or two lists with tabs, and a preview. This file is what it knows and does;
//! `view` paints it, `work` waits for slow things, `window` talks to Windows.
mod card;
mod ease;
mod flow;
mod fold;
mod kit;
mod map;
mod panels;
mod second;
mod tabs;
mod tour;
mod view;
mod window;
mod work;

pub use window::{close_all, restyle_all, run, summon};

use smooth_compose::Bitmap;
use smooth_core::color::{Color, Palette};
use smooth_core::edit::{Move, TextBox};
use smooth_core::files::{self, *};
use smooth_core::groups::{self, Group, Head};
use smooth_core::query::{Class, Query};
use smooth_core::treemap::{boxes, Node};
use smooth_core::{rect, Rect};
use smooth_platform::bulk::{Answer, Diff, Gauge, Phase, Plan, Way};
use smooth_platform::disk::{self, Back, Drive, Op};
use smooth_platform::image;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

static RU: AtomicBool = AtomicBool::new(false);
/// The words of this window, in English and in Russian.
pub fn t(en: &'static str, ru: &'static str) -> &'static str {
    if RU.load(Relaxed) {
        ru
    } else {
        en
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cmd {
    Open,
    /// To the folder a found file is in, here or in a new tab.
    Locate,
    LocateTab,
    /// A second one beside it.
    Duplicate,
    /// A new folder around what is chosen.
    Wrap,
    /// The film or sound in the preview.
    Play,
    OpenTab,
    OpenOther,
    NewWindow,
    NewTab,
    CloseTab,
    Reopen,
    NextTab,
    PrevTab,
    Swap,
    Back,
    Forward,
    Up,
    Root,
    Computer,
    Refresh,
    Expand,
    Collapse,
    Rename,
    RenameMany,
    Copy,
    Cut,
    Paste,
    CopyTo,
    MoveTo,
    NewFolder,
    NewFile,
    Delete,
    Erase,
    Undo,
    Redo,
    All,
    Invert,
    Pattern,
    Names,
    Paths,
    Sizes,
    Zip,
    Properties,
    Favourite,
    Details,
    Grid,
    Tree,
    /// Close every branch of the tree.
    Shut,
    Dual,
    View,
    EditPath,
    Filter,
    Hidden,
    Bigger,
    Smaller,
    /// One file, as big as the window.
    Look,
    Second,
    Help,
    Guide,
    Terminal,
    /// The menu with the four below.
    Looks,
    Folders(Folders),
    Contrast,
    /// The menu with what is not needed every day.
    Tools,
    Compare,
    Twins,
    Biggest,
    /// Boxes as big as what is in the folders.
    Map,
    /// The tools for the whole computer: finding a file on any disk, and the others.
    Everywhere,
    Kit,
    /// Which programs have what is chosen open.
    Held,
    /// Put aside what is chosen.
    Shelve,
    Versions,
    Films,
    Verify,
    /// The list of closed folders below the tree.
    Closed,
    /// One window for everything.
    Single,
    Project,
    /// What was changed yesterday and today, on all disks.
    Recent,
    /// A few words to keep with a file.
    Note,
    Jump,
    SaveSet,
    /// Make the two lists alike.
    Sync,
    /// All files below this folder, in one list.
    Flat,
    /// The folder on the right comes along with the one on the left.
    Pair,
    Search,
    Convert,
    Unpack,
    Label(u8),
    /// The menu with all labels.
    Mark,
    /// The menu with the colours and signs of a folder.
    Paint,
    /// Only files with one label.
    Labelled,
    /// The menu with the four ways to put files in groups.
    Grouping,
    Group(Group),
    /// Every folder without a look of its own looks like this one.
    Usual,
    Lock,
}
fn label_name(id: u8) -> &'static str {
    match id {
        1 => t("Done", "Готово"),
        2 => t("In work", "В работе"),
        3 => t("To be changed", "На правки"),
        4 => t("Red", "Красная"),
        5 => t("Yellow", "Жёлтая"),
        6 => t("Violet", "Фиолетовая"),
        7 => t("Pink", "Розовая"),
        8 => t("Turquoise", "Бирюзовая"),
        9 => t("Grey", "Серая"),
        _ => t("No label", "Без метки"),
    }
}

fn sign_name(id: u8) -> &'static str {
    match id {
        1 => t("Star", "Звезда"),
        2 => t("Heart", "Сердце"),
        3 => t("Tick", "Галочка"),
        4 => t("Clock", "Часы"),
        5 => t("Film", "Видео"),
        6 => t("Music", "Музыка"),
        7 => t("Pictures", "Картинки"),
        8 => t("Lock", "Замок"),
        _ => t("No sign", "Без значка"),
    }
}
fn sign(id: u8) -> char {
    ['\u{E735}', '\u{EB52}', '\u{E8FB}', '\u{E823}', '\u{E714}', '\u{E8D6}', '\u{E8B9}', '\u{E72E}'][(id.max(1) as usize - 1) % SIGNS as usize]
}

const C: u8 = 1;
const S: u8 = 2;
const A: u8 = 4;
/// The keys are those of Directory Opus, and where it has none, those of Explorer.
const KEYS: &[(u8, VIRTUAL_KEY, Cmd)] = &[
    (0, VK_RETURN, Cmd::Open),
    (C, VK_RETURN, Cmd::OpenTab),
    (S, VK_RETURN, Cmd::EditPath),
    (A, VK_RETURN, Cmd::Properties),
    (0, VK_BACK, Cmd::Up),
    (C, VK_BACK, Cmd::Root),
    (A, VK_LEFT, Cmd::Back),
    (A, VK_RIGHT, Cmd::Forward),
    (0, VK_BROWSER_BACK, Cmd::Back),
    (0, VK_BROWSER_FORWARD, Cmd::Forward),
    (A, VK_HOME, Cmd::Computer),
    (A, VK_DOWN, Cmd::Expand),
    (A, VK_UP, Cmd::Collapse),
    (0, VK_RIGHT, Cmd::Expand),
    (0, VK_LEFT, Cmd::Collapse),
    (0, VK_TAB, Cmd::Swap),
    (C, VK_TAB, Cmd::NextTab),
    (C | S, VK_TAB, Cmd::PrevTab),
    (C, VK_NEXT, Cmd::NextTab),
    (C, VK_PRIOR, Cmd::PrevTab),
    (C, VK_T, Cmd::NewTab),
    (C, VK_W, Cmd::CloseTab),
    (C | S, VK_T, Cmd::Reopen),
    (C, VK_E, Cmd::NewWindow),
    (0, VK_F2, Cmd::Rename),
    (C, VK_3, Cmd::RenameMany),
    (C, VK_C, Cmd::Copy),
    (C, VK_X, Cmd::Cut),
    (C, VK_V, Cmd::Paste),
    (C, VK_1, Cmd::CopyTo),
    (C, VK_2, Cmd::MoveTo),
    (C, VK_N, Cmd::NewFolder),
    (C, VK_O, Cmd::NewFile),
    (0, VK_DELETE, Cmd::Delete),
    (S, VK_DELETE, Cmd::Erase),
    (C, VK_Z, Cmd::Undo),
    (C, VK_Y, Cmd::Redo),
    (C, VK_A, Cmd::All),
    (C, VK_I, Cmd::Invert),
    (C, VK_S, Cmd::Pattern),
    (C | S, VK_N, Cmd::Names),
    (C | S, VK_C, Cmd::Paths),
    (C, VK_K, Cmd::Sizes),
    (C, VK_4, Cmd::Zip),
    (C, VK_D, Cmd::Favourite),
    (C, VK_F, Cmd::Filter),
    (0, VK_F3, Cmd::Filter),
    (C, VK_L, Cmd::EditPath),
    (A, VK_D, Cmd::EditPath),
    (0, VK_F5, Cmd::Refresh),
    (0, VK_F6, Cmd::Dual),
    (0, VK_F7, Cmd::View),
    (0, VK_F8, Cmd::Tree),
    (C | S, VK_D, Cmd::Details),
    (C | S, VK_M, Cmd::Grid),
    (C, VK_OEM_PLUS, Cmd::Bigger),
    (C, VK_OEM_MINUS, Cmd::Smaller),
    (C, VK_H, Cmd::Hidden),
    (0, VK_SPACE, Cmd::Look),
    (0, VK_F11, Cmd::Second),
    (C, VK_P, Cmd::Jump),
    (C | S, VK_P, Cmd::Project),
    (C, VK_R, Cmd::Recent),
    (C, VK_M, Cmd::Note),
    (C, VK_J, Cmd::Convert),
    (0, VK_F9, Cmd::Compare),
    (S, VK_F9, Cmd::Sync),
    (C, VK_B, Cmd::Flat),
    (C | S, VK_F, Cmd::Search),
    (C | S, VK_E, Cmd::Everywhere),
    (C | S, VK_I, Cmd::Kit),
    (C | S, VK_H, Cmd::Held),
    (C, VK_G, Cmd::Grouping),
    (C | S, VK_1, Cmd::Label(1)),
    (C | S, VK_2, Cmd::Label(2)),
    (C | S, VK_3, Cmd::Label(3)),
    (C | S, VK_4, Cmd::Label(4)),
    (C | S, VK_5, Cmd::Label(5)),
    (C | S, VK_6, Cmd::Label(6)),
    (C | S, VK_7, Cmd::Label(7)),
    (C | S, VK_8, Cmd::Label(8)),
    (C | S, VK_9, Cmd::Label(9)),
    (C | S, VK_0, Cmd::Label(0)),
    (0, VK_F1, Cmd::Help),
];
fn command(mods: u8, vk: u16) -> Option<Cmd> {
    KEYS.iter().find(|k| k.0 == mods && k.1 .0 == vk).map(|k| k.2)
}
impl Cmd {
    fn name(self) -> &'static str {
        match self {
            Cmd::Open => t("Open", "Открыть"),
            Cmd::Locate => t("Open file location", "Открыть расположение файла"),
            Cmd::LocateTab => t("File location in a new tab", "Расположение файла в новой вкладке"),
            Cmd::Duplicate => t("Make a copy beside it", "Сделать копию рядом"),
            Cmd::Wrap => t("Put into a new folder", "Собрать в новую папку"),
            Cmd::Play => t("Play in the preview", "Воспроизвести в просмотре"),
            Cmd::OpenTab => t("Open in a new tab", "Открыть в новой вкладке"),
            Cmd::OpenOther => t("Open in the other list", "Открыть в соседнем списке"),
            Cmd::NewWindow => t("New window", "Новое окно"),
            Cmd::NewTab => t("New tab", "Новая вкладка"),
            Cmd::CloseTab => t("Close the tab", "Закрыть вкладку"),
            Cmd::Reopen => t("Reopen the closed tab", "Вернуть закрытую вкладку"),
            Cmd::NextTab => t("Next tab", "Следующая вкладка"),
            Cmd::PrevTab => t("Previous tab", "Предыдущая вкладка"),
            Cmd::Swap => t("To the other list", "В соседний список"),
            Cmd::Back => t("Back", "Назад"),
            Cmd::Forward => t("Forward", "Вперёд"),
            Cmd::Up => t("Up", "На уровень выше"),
            Cmd::Root => t("To the root", "В корень диска"),
            Cmd::Computer => t("This PC", "Компьютер"),
            Cmd::Refresh => t("Refresh", "Обновить"),
            Cmd::Expand => t("Open the folder in the list", "Раскрыть папку в списке"),
            Cmd::Collapse => t("Close the folder in the list", "Свернуть папку в списке"),
            Cmd::Rename => t("Rename", "Переименовать"),
            Cmd::RenameMany => t("Rename many…", "Переименовать пачкой…"),
            Cmd::Copy => t("Copy", "Копировать"),
            Cmd::Cut => t("Cut", "Вырезать"),
            Cmd::Paste => t("Paste", "Вставить"),
            Cmd::CopyTo => t("Copy to the other list", "Скопировать в соседний список"),
            Cmd::MoveTo => t("Move to the other list", "Перенести в соседний список"),
            Cmd::NewFolder => t("New folder", "Новая папка"),
            Cmd::NewFile => t("New text file", "Новый текстовый файл"),
            Cmd::Delete => t("Delete to the bin", "Удалить в корзину"),
            Cmd::Erase => t("Delete for good", "Удалить навсегда"),
            Cmd::Undo => t("Undo", "Отменить"),
            Cmd::All => t("Select all", "Выделить всё"),
            Cmd::Invert => t("Invert the selection", "Обратить выделение"),
            Cmd::Pattern => t("Select by pattern", "Выделить по шаблону"),
            Cmd::Names => t("Copy the names", "Скопировать имена"),
            Cmd::Paths => t("Copy the paths", "Скопировать пути"),
            Cmd::Sizes => t("Count folder sizes", "Посчитать размеры папок"),
            Cmd::Everywhere => t("Find on all disks", "Найти на всех дисках"),
            Cmd::Kit => t("Tools: cleaning, startup, programs, disks", "Инструменты: уборка, автозагрузка, программы, диски"),
            Cmd::Held => t("Who uses it", "Кто держит файл"),
            Cmd::Zip => t("Pack into a ZIP", "Упаковать в ZIP"),
            Cmd::Properties => t("Properties", "Свойства"),
            Cmd::Favourite => t("Add to favourites", "Добавить в избранное"),
            Cmd::Details => t("As a list", "Списком"),
            Cmd::Grid => t("As pictures", "Эскизами"),
            Cmd::Tree => t("Folder tree", "Дерево папок"),
            Cmd::Shut => t("Close all branches", "Свернуть все ветки"),
            Cmd::Dual => t("Two lists", "Два списка"),
            Cmd::View => t("Preview", "Просмотр"),
            Cmd::EditPath => t("Type a path", "Ввести путь"),
            Cmd::Filter => t("Filter and search", "Фильтр и поиск"),
            Cmd::Hidden => t("Hidden files", "Скрытые файлы"),
            Cmd::Bigger => t("Larger text or pictures", "Текст или эскизы крупнее"),
            Cmd::Smaller => t("Smaller text or pictures", "Текст или эскизы мельче"),
            Cmd::Look => t("Look at it big", "Быстрый просмотр"),
            Cmd::Redo => t("Redo", "Вернуть отменённое"),
            Cmd::Tools => t("More", "Ещё"),
            Cmd::Compare => t("Compare the two lists", "Сравнить два списка"),
            Cmd::Sync => t("Make both folders alike…", "Синхронизировать папки…"),
            Cmd::Flat => t("All files in one list", "Всё одним списком"),
            Cmd::Second => t("Show on the second screen", "Показывать на втором мониторе"),
            Cmd::Pair => t("Open these two together", "Открывать эти две папки вместе"),
            Cmd::Search => t("Search with conditions…", "Поиск с условиями…"),
            Cmd::Convert => t("Convert pictures…", "Конвертировать картинки…"),
            Cmd::Unpack => t("Unpack here", "Распаковать здесь"),
            Cmd::Twins => t("Find double files here", "Найти дубликаты здесь"),
            Cmd::Biggest => t("Biggest files here", "Самые большие файлы здесь"),
            Cmd::Map => t("Map: what takes up the space in this folder", "Карта: что занимает место в этой папке"),
            Cmd::Shelve => t("Put on the shelf", "Положить на полку"),
            Cmd::Versions => t("Colour versions (v1, v2…)", "Подсвечивать версии (v1, v2…)"),
            Cmd::Films => t("Columns for films", "Колонки для видео"),
            Cmd::Closed => t("Recently closed folders", "Недавно закрытые папки"),
            Cmd::Single => t("Everything in one window", "Всё в одном окне"),
            Cmd::Verify => t("Check copies with the original", "Сверять копии с оригиналом"),
            Cmd::Project => t("New project from a template…", "Новый проект по шаблону…"),
            Cmd::Recent => t("Changed lately on all disks", "Недавние файлы на всех дисках"),
            Cmd::Note => t("Note…", "Заметка…"),
            Cmd::Jump => t("Go to a recent folder", "Перейти в недавнюю папку"),
            Cmd::SaveSet => t("Save these tabs as a set…", "Сохранить вкладки как набор…"),
            Cmd::Label(id) => label_name(id),
            Cmd::Mark => t("Label…", "Метка…"),
            Cmd::Paint => t("Colour and sign of the folder…", "Цвет и значок папки…"),
            Cmd::Labelled => t("Only files with a label", "Показать только с меткой"),
            Cmd::Grouping => t("Groups…", "Группировать…"),
            Cmd::Group(Group::None) => t("No groups", "Без групп"),
            Cmd::Group(Group::Date) => t("By date", "По дате"),
            Cmd::Group(Group::Kind) => t("By type", "По типу"),
            Cmd::Group(Group::Label) => t("By label", "По метке"),
            Cmd::Usual => t("Show all folders like this one", "Показывать так все папки"),
            Cmd::Lock => t("Lock the tab", "Замок на вкладку"),
            Cmd::Help => t("Keys", "Горячие клавиши"),
            Cmd::Guide => t("Guide", "Гид"),
            Cmd::Terminal => t("Terminal here", "Терминал здесь"),
            Cmd::Looks => t("Colours", "Цвета"),
            Cmd::Folders(Folders::Usual) => t("Usual folders", "Обычные папки"),
            Cmd::Folders(Folders::Accent) => t("Folders in the colour of SHELLY", "Папки в цвет SHELLY"),
            Cmd::Folders(Folders::Grey) => t("Grey folders", "Серые папки"),
            Cmd::Contrast => t("Contrasting colour", "Контрастный цвет"),
        }
    }
    fn keys(self) -> String {
        let Some((m, k, _)) = KEYS.iter().find(|k| k.2 == self) else { return String::new() };
        let key = match *k {
            VK_RETURN => "Enter".into(),
            VK_BACK => "Backspace".into(),
            VK_LEFT => "←".into(),
            VK_RIGHT => "→".into(),
            VK_UP => "↑".into(),
            VK_DOWN => "↓".into(),
            VK_HOME => "Home".into(),
            VK_TAB => "Tab".into(),
            VK_DELETE => "Delete".into(),
            VK_SPACE => t("Space", "Пробел").into(),
            VK_OEM_PLUS => "+".into(),
            VK_OEM_MINUS => "−".into(),
            VIRTUAL_KEY(f @ 0x70..=0x7b) => format!("F{}", f - 0x6f),
            VIRTUAL_KEY(c) => (c as u8 as char).to_string(),
        };
        format!("{}{}{}{key}", if m & C != 0 { "Ctrl+" } else { "" }, if m & S != 0 { "Shift+" } else { "" }, if m & A != 0 { "Alt+" } else { "" })
    }
    fn line(self) -> String {
        match self.keys() {
            k if k.is_empty() => self.name().into(),
            k => format!("{}\t{k}", self.name()),
        }
    }
}
fn help() -> Vec<(String, &'static str)> {
    let mut seen = HashSet::new();
    KEYS.iter().filter(|k| seen.insert(k.2)).map(|k| (k.2.keys(), k.2.name())).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Path(usize),
    Filter(usize),
    Name(String),
    Fav(usize),
    Rule(usize),
    Pattern,
    /// One of the new folders.
    Folder(usize),
    Jump,
    Project,
    Note,
    SetName,
    Words,
    Kit,
}

/// What the pointer can be over.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Caption,
    Minimize,
    Maximize,
    Close,
    Do(Cmd),
    FavBar,
    Fav(usize),
    MoreFavs(usize),
    TreeBody,
    Tree(usize),
    TreeArrow(usize),
    TreeBar,
    Closed(usize),
    Pane(usize),
    Tab(usize, usize),
    CloseTab(usize, usize),
    Unlock(usize, usize),
    NewTab(usize),
    /// The heading of a group.
    Group(usize, usize),
    /// In the foot: how many files of a type there are.
    Type(usize, String),
    Path(usize),
    Crumb(usize, String),
    /// The arrow behind a part of the path: what else is in that folder.
    Inside(usize, String),
    Text(Field),
    Head(usize, Col),
    Edge(usize, Col),
    Body(usize),
    Row(usize, usize),
    Arrow(usize, usize),
    Bar(usize),
    View,
    Play,
    Seek,
    Loud,
    Film(FilmKey),
    Outside,
    Sheet,
    Case(Case),
    Ok,
    Cancel,
    /// To a page of the guide.
    Tour(u8),
    /// The gaps between the parts, which can be dragged.
    Split(Cmd),
    Job(usize, JobKey),
    /// Which side copies to the other what that one does not have.
    Level(usize),
    Extras,
    /// Out of the big picture, or out of the list of double files.
    Leave,
    Answer(Option<usize>, Answer),
    Place(usize),
    /// A box of the map, a line of its list and the arrow there, a type of files.
    Box(map::Way),
    Leaf(map::Way),
    Twig(map::Way),
    Stuff(String),
    /// Whether the free space has a box.
    Free,
    Rescan,
    Kit(kit::Key),
    /// So many steps down from where the map began.
    Step(usize),
    Shelf,
    Unshelve,
    Pick(usize),
    Unpick(usize),
    Labels(usize),
    Set(Choice),
}
/// The buttons under a film.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilmKey {
    Go,
    Stop,
    /// A frame, or five seconds of a sound.
    Back,
    On,
    Again,
    Mute,
    Pace,
}
/// How fast it can go.
const PACES: [f32; 5] = [0.5, 1.0, 1.25, 1.5, 2.0];
/// Something to press in a dialog.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    Way(Way),
    Exact,
    Kind(image::Kind),
    Longest(u32),
    Quality(u8),
    Class(Option<Class>),
    Least(u64),
    Days(Option<u32>),
    /// Keep what is set for another time, take one that was kept, or forget it.
    Keep,
    Kept(usize),
    Forget(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKey {
    Pause,
    Stop,
}

/// What a piece of work is to the ones before it.
pub enum Again {
    New,
    Redo,
    /// Takes back this one.
    Undo(Option<Box<Op>>),
}
/// A piece of work that waits, goes on, or is being checked.
pub struct Job {
    gauge: Arc<Gauge>,
    again: Again,
    title: String,
    /// When it left the queue, and in which phase it was when somebody looked last.
    began: Option<Instant>,
    phase: Phase,
    last: (Instant, u64),
    /// Bytes in a second.
    rate: f64,
    /// Nobody needs to see what is over in a moment.
    shown: bool,
}
impl Job {
    fn new(op: &Op, again: Again, gauge: Arc<Gauge>) -> Job {
        Job { gauge, again, title: job_title(op), began: None, phase: Phase::Waiting, last: (Instant::now(), 0), rate: 0.0, shown: false }
    }
    /// Says whether there is something to show.
    fn tick(&mut self) -> bool {
        let (phase, now) = (self.gauge.phase(), self.gauge.now.load(Relaxed));
        if phase != self.phase {
            if self.phase == Phase::Waiting {
                self.began = Some(Instant::now());
            }
            (self.phase, self.rate, self.last) = (phase, 0.0, (Instant::now(), now));
        }
        let dt = self.last.0.elapsed().as_secs_f64();
        if self.gauge.paused.load(Relaxed) {
            self.last = (Instant::now(), now);
        } else if dt > 0.4 {
            let r = now.saturating_sub(self.last.1) as f64 / dt;
            self.rate = if self.rate == 0.0 { r } else { self.rate * 0.8 + r * 0.2 };
            self.last = (Instant::now(), now);
        }
        let old = self.shown;
        self.shown |= phase == Phase::Waiting || self.began.is_some_and(|b| b.elapsed().as_millis() > 500);
        self.shown || old
    }
}
fn job_title(op: &Op) -> String {
    let many = |v: &[String]| if let [one] = v { name_of(one).to_string() } else { format!("{} {}", t("items:", "объектов:"), v.len()) };
    let to = |d: &str| if is_root(d) { d.to_string() } else { name_of(d).to_string() };
    let line = |cut: bool, v: &[String], d: &str| format!("{} {} → {}", if cut { t("Moving", "Переношу") } else { t("Copying", "Копирую") }, many(v), to(d));
    match op {
        Op::Copy(v, d) => line(false, v, d),
        Op::Move(v, d) => line(true, v, d),
        Op::Put { cut, items, .. } => {
            let v: Vec<String> = items.iter().map(|i| i.from.clone()).collect();
            line(*cut, &v, items.first().map_or("", |i| &i.dir))
        }
        Op::Delete(v, _) => format!("{} {}", t("Deleting", "Удаляю"), many(v)),
        Op::Zip(v, _) => format!("{} {}", t("Packing", "Упаковываю"), many(v)),
        Op::Unpack(p, _) => format!("{} {}", t("Unpacking", "Распаковываю"), name_of(p)),
        Op::Images(v, _) => format!("{} {}", t("Converting", "Конвертирую"), many(v)),
        Op::Undo(_) => t("Undoing", "Отменяю").into(),
        Op::Rename(_) => t("Renaming", "Переименовываю").into(),
        Op::NewFolder(..) | Op::NewFile(..) | Op::Tree(..) => t("Creating", "Создаю").into(),
    }
}

/// A film is shown in so many pictures while the pointer goes over it.
const FRAMES: usize = 24;
pub struct Scrub {
    path: String,
    k: usize,
    shots: HashMap<usize, Option<Rc<Bitmap>>>,
}
impl Scrub {
    /// The picture for this place, or the nearest one there is.
    fn shot(&self) -> Option<&Rc<Bitmap>> {
        self.shots.iter().filter_map(|(k, b)| b.as_ref().map(|b| (k.abs_diff(self.k), b))).min_by_key(|x| x.0).map(|x| x.1)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Scroll {
    pub at: f32,
    pub to: f32,
}
impl Scroll {
    fn put(&mut self, v: f32) {
        (self.at, self.to) = (v, v);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Search,
    Twins,
    Biggest,
    Flat,
    /// Changed lately, on all disks.
    Recent,
}
pub struct Found {
    token: u64,
    items: Vec<Rc<Entry>>,
    running: bool,
    kind: Kind,
    /// Someone chose an order; until then it is the one they were found in.
    sorted: bool,
    /// Which files are the same.
    groups: HashMap<String, usize>,
    progress: (u64, u64),
    /// What is found while the old list is still shown.
    next: Option<Vec<Rc<Entry>>>,
}
impl Found {
    fn new(token: u64) -> Found {
        Found { token, items: vec![], running: true, kind: Kind::Search, sorted: false, groups: HashMap::new(), progress: (0, 0), next: None }
    }
}
#[derive(Default)]
pub struct Tab {
    path: String,
    back: Vec<String>,
    fwd: Vec<String>,
    /// The deepest folder on this way. What is left of it after a step back stays in the path, faintly.
    trail: String,
    /// How far the folders seen before were scrolled, and what had the focus.
    seen: HashMap<String, (f32, Option<String>)>,
    /// How much of a new tab has yet to grow, from one to nothing.
    fresh: f32,
    sort: Sort,
    open: HashSet<String>,
    sel: HashSet<String>,
    focus: Option<String>,
    anchor: Option<String>,
    scroll: Scroll,
    filter: String,
    /// Only files with this label; nought is all.
    label: u8,
    /// Whether there are films in it, and whether anything that has a length.
    films: (bool, bool),
    grid: bool,
    group: Group,
    heads: Vec<Head>,
    /// Which are versions of the same thing, and the colour they have in common.
    series: HashMap<String, u8>,
    /// How many files there are of each type, the most frequent first.
    types: Vec<(String, usize)>,
    locked: bool,
    found: Option<Found>,
    rows: Vec<Row>,
    /// Another number for every list.
    made: u64,
    /// Paths to select as soon as they are there.
    want: Vec<String>,
}
impl Tab {
    fn at(path: &str) -> Tab {
        Tab { path: path.into(), trail: path.into(), ..Default::default() }
    }
    fn saved(s: &SavedTab) -> Tab {
        Tab { sort: s.sort, grid: s.grid, group: s.group, locked: s.locked, ..Tab::at(&s.path) }
    }
    fn shape(&self) -> Shape {
        Shape { sort: self.sort, grid: self.grid, group: self.group }
    }
    fn wear(&mut self, s: Shape) {
        (self.sort, self.grid, self.group) = (s.sort, s.grid, s.group);
    }
    fn walk(&mut self, to: &str) {
        self.path = to.into();
        if !within(&self.trail, to) && !to.is_empty() {
            self.trail = to.into();
        }
    }
    fn index(&self, path: &Option<String>) -> Option<usize> {
        let p = path.as_ref()?;
        self.rows.iter().position(|r| &r.e.path == p)
    }
}
#[derive(Default)]
pub struct Pane {
    tabs: Vec<Tab>,
    active: usize,
    /// Closed ones that are still shrinking.
    gone: Vec<tabs::Gone>,
}
impl Pane {
    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
}

pub struct TreeRow {
    name: String,
    path: String,
    depth: usize,
    open: bool,
    kids: bool,
    hidden: bool,
}

fn home_name(n: usize) -> &'static str {
    match n {
        0 => t("Desktop", "Рабочий стол"),
        1 => t("Downloads", "Загрузки"),
        2 => t("Documents", "Документы"),
        3 => t("Pictures", "Изображения"),
        4 => t("Videos", "Видео"),
        _ => t("Music", "Музыка"),
    }
}

pub enum Dialog {
    Rename {
        items: Vec<Rc<Entry>>,
        rule: Rule,
        new: Vec<String>,
        bad: Vec<bool>,
    },
    Pattern,
    /// New folders in `dir`, one to a line. The last line is empty, for one more.
    Folders {
        dir: String,
        names: Vec<String>,
        bad: Vec<bool>,
    },
    Help,
    /// What is where, one part of the window at a time.
    Tour(u8),
    /// Names that are taken where files are to go. An answer for each; `first` is the one on top.
    Clash {
        plan: Plan,
        answers: Vec<Answer>,
        first: usize,
    },
    Jump {
        found: Vec<String>,
        at: usize,
    },
    /// A new project in `dir`, from the template `pick`.
    Project {
        dir: String,
        name: String,
        pick: usize,
        bad: bool,
    },
    SetName,
    /// What takes up the space.
    Map(Box<map::Chart>),
    Kit(Box<kit::Kit>),
    /// What to keep with these files.
    Note {
        paths: Vec<String>,
    },
    Sync {
        way: Way,
        exact: bool,
    },
    Search {
        q: Query,
    },
    Convert {
        items: Vec<String>,
        make: image::Make,
    },
}
/// What a rule for names does, in a few signs.
fn rule_name(r: &Rule) -> String {
    let mut v = vec![];
    if !r.find.is_empty() {
        v.push(format!("{} → {}", r.find.replace(' ', "␣"), if r.with.is_empty() { "∅".into() } else { r.with.replace(' ', "␣") }));
    }
    if !r.pattern.is_empty() {
        v.push(r.pattern.clone());
    }
    match r.case {
        Case::Keep => {}
        Case::Lower => v.push("aa".into()),
        Case::Upper => v.push("AA".into()),
    }
    v.join(" · ")
}
/// Pictures that can be made into others.
pub fn is_picture(name: &str) -> bool {
    ["jpg", "jpeg", "png", "bmp", "tif", "tiff", "webp", "heic", "heif", "avif", "gif", "dng", "cr2", "cr3", "nef", "arw", "jxr"].contains(&extension(name).as_str())
}
/// Whether a path leads into an archive, which is only for reading.
fn packed(p: &str) -> bool {
    smooth_platform::zip::inside(p).is_some_and(|x| !x.1.is_empty())
}
fn is_zip(p: &str) -> bool {
    extension(name_of(p)) == "zip"
}

/// Everything that is shown.
pub struct Model {
    saved: Saved,
    ru: bool,
    pal: Palette,
    /// A folder that looks like any other.
    plain: String,
    w: f32,
    h: f32,
    dirs: Dirs,
    drives: Vec<Drive>,
    /// What is being typed to find a file in the list.
    find: String,
    ease: ease::Ease,
    facts: Facts,
    /// Films that were asked about, and those that still have to be.
    asked: RefCell<HashSet<String>>,
    films_wanted: RefCell<Vec<(String, String)>>,
    labels: Labels,
    faces: Faces,
    notes: Notes,
    weighing: HashSet<String>,
    panes: [Pane; 2],
    active: usize,
    /// The desktop, downloads and the like: which one, and where it is.
    homes: Vec<(usize, String)>,
    tree: Vec<TreeRow>,
    tree_open: HashSet<String>,
    tree_scroll: Scroll,
    shut_scroll: Scroll,
    /// Sideways, and how wide what is seen of the tree is.
    tree_aside: Scroll,
    tree_wide: std::cell::Cell<f32>,
    pics: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    wanted: RefCell<Vec<(String, String)>>,
    edit: Option<(Field, TextBox)>,
    blink: bool,
    dialog: Option<Dialog>,
    hover: Option<Hit>,
    /// What is said beside the pointer, and where the pointer rested.
    tip: Option<(card::Tip, f32, f32)>,
    info: Option<work::Info>,
    /// Where the film is, how long it is, and whether it goes.
    play: Option<(f32, f32, bool)>,
    /// How fast it goes.
    pace: f32,
    busy: usize,
    note: Option<String>,
    /// What takes something back, and what it was.
    undo: Vec<(Vec<Back>, Option<Op>)>,
    redo: Vec<Op>,
    jobs: Vec<Job>,
    diff: Option<Diff>,
    comparing: Option<u64>,
    /// One file is shown as big as the window.
    big: bool,
    /// And the window covers the whole screen for it.
    cover: bool,
    scrub: Option<Scrub>,
    drop: Option<Hit>,
    /// Files are being dragged over the window.
    carrying: bool,
    /// What lies on the shelf.
    shelf: Vec<Rc<Entry>>,
    band: Option<(usize, Rect)>,
    sweep: Option<fold::Sweep>,
    /// Of the two lists and of the tree.
    folds: [fold::Folds; 3],
    /// Rows on their way to another place.
    flows: [flow::Flow; 2],
    cut: HashSet<String>,
    focused: bool,
    maximized: bool,
    /// Windows is told not to animate anything.
    still: bool,
}
/// The place of the tree among `Model::folds`.
const TREE: usize = 2;

pub fn is_media(name: &str) -> bool {
    ["mp4", "mov", "mkv", "avi", "webm", "m4v", "wmv", "mpg", "mpeg", "mts", "m2ts", "mxf", "3gp", "mp3", "wav", "aac", "m4a", "flac", "ogg", "opus", "wma", "aif", "aiff"]
        .contains(&extension(name).as_str())
}
/// Has a picture, not only a sound.
pub fn is_film(name: &str) -> bool {
    is_media(name) && !["mp3", "wav", "aac", "m4a", "flac", "ogg", "opus", "wma", "aif", "aiff"].contains(&extension(name).as_str())
}
pub fn is_text(name: &str) -> bool {
    const T: [&str; 44] = [
        "txt", "md", "log", "json", "xml", "csv", "tsv", "ini", "cfg", "conf", "toml", "yaml", "yml", "srt", "vtt", "ass", "html", "htm", "css", "js", "ts", "tsx", "jsx", "jsxbin", "rs", "py", "c",
        "h", "cpp", "hpp", "cs", "java", "go", "sh", "bat", "cmd", "ps1", "sql", "php", "lua", "reg", "edl", "fcpxml", "cube",
    ];
    T.contains(&extension(name).as_str())
}

impl Model {
    fn new(saved: Saved, pal: Palette) -> Model {
        let mut m = Model {
            saved,
            ru: RU.load(Relaxed),
            pal,
            plain: format!(r"{}\System32", std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into())),
            w: 1200.0,
            h: 760.0,
            dirs: Dirs::new(),
            drives: vec![],
            find: String::new(),
            ease: Default::default(),
            facts: Facts::default(),
            asked: Default::default(),
            homes: Default::default(),
            films_wanted: Default::default(),
            labels: Labels::default(),
            faces: Faces::default(),
            notes: Notes::default(),
            weighing: HashSet::new(),
            panes: Default::default(),
            active: 0,
            tree: vec![],
            tree_open: HashSet::from([String::new()]),
            tree_scroll: Scroll::default(),
            shut_scroll: Scroll::default(),
            tree_aside: Scroll::default(),
            tree_wide: Default::default(),
            pics: Default::default(),
            wanted: Default::default(),
            edit: None,
            blink: true,
            dialog: None,
            hover: None,
            tip: None,
            info: None,
            play: None,
            pace: 1.0,
            busy: 0,
            note: None,
            undo: vec![],
            redo: vec![],
            jobs: vec![],
            diff: None,
            comparing: None,
            big: false,
            cover: false,
            scrub: None,
            drop: None,
            carrying: false,
            shelf: vec![],
            band: None,
            sweep: None,
            folds: Default::default(),
            flows: Default::default(),
            cut: HashSet::new(),
            focused: true,
            maximized: false,
            still: false,
        };
        for i in 0..2 {
            m.panes[i].tabs = m.saved.tabs[i].iter().map(Tab::saved).collect();
            if m.panes[i].tabs.is_empty() {
                m.panes[i].tabs.push(Tab::at(""));
            }
            m.panes[i].active = m.saved.active[i].min(m.panes[i].tabs.len() - 1);
        }
        m
    }
    fn favs(&self) -> &[Fav] {
        self.saved.favourites.as_deref().unwrap_or(&[])
    }
    fn tab(&self) -> &Tab {
        self.panes[self.active].tab()
    }
    fn tab_mut(&mut self) -> &mut Tab {
        let p = &mut self.panes[self.active];
        &mut p.tabs[p.active]
    }
    fn title(&self, tab: &Tab) -> String {
        if let Some(f) = &tab.found {
            return match f.kind {
                Kind::Search => format!("{}: {}", t("Search", "Поиск"), tab.filter),
                Kind::Twins => format!("{}: {}", t("Doubles", "Дубликаты"), name_of(&tab.path)),
                Kind::Flat => format!("{}: {}", t("All of", "Всё из"), name_of(&tab.path)),
                Kind::Recent => t("Changed lately", "Недавние").into(),
                Kind::Biggest => format!("{}: {}", t("Biggest", "Большие"), name_of(&tab.path)),
            };
        }
        if tab.path.is_empty() {
            return t("This PC", "Компьютер").into();
        }
        self.drive_name(&tab.path).unwrap_or_else(|| name_of(&tab.path).into())
    }
    fn drive_name(&self, p: &str) -> Option<String> {
        let d = self.drives.iter().find(|d| d.path == p)?;
        Some(if d.label.is_empty() { name_of(p).into() } else { format!("{} ({})", d.label, name_of(p)) })
    }
    /// How this folder was shown the last time.
    fn shape_of(&self, path: &str) -> Shape {
        let p = path.to_lowercase();
        self.saved.shapes.iter().rev().find(|s| s.0 == p).map_or(self.saved.usual, |s| s.1)
    }
    fn keep_shape(&mut self) {
        let tab = self.tab();
        if tab.found.is_some() {
            return;
        }
        let (p, s) = (tab.path.to_lowercase(), tab.shape());
        let v = &mut self.saved.shapes;
        v.retain(|x| x.0 != p);
        if s != self.saved.usual {
            v.push((p, s));
        }
        let extra = v.len().saturating_sub(1000);
        v.drain(..extra);
    }
    /// How long the chosen films and sounds are together, and whether all of them have told.
    fn length(&self, v: &[&Row]) -> Option<(u64, bool)> {
        let films: Vec<_> = v.iter().filter(|r| !r.e.folder && is_media(&r.e.name)).map(|r| self.film(&r.e)).collect();
        (films.len() > 1).then(|| (films.iter().flatten().map(|f| f.ms).sum(), films.iter().all(|f| f.is_some())))
    }
    fn count(&self, tab: &Tab) -> String {
        let size = |r: &Row| if r.e.folder { self.facts.sizes.get(&r.e.path).copied().unwrap_or(0) } else { r.e.size };
        let n = tab.rows.len();
        let sel: Vec<&Row> = tab.rows.iter().filter(|r| tab.sel.contains(&r.e.path)).collect();
        if sel.is_empty() {
            let sum: u64 = tab.rows.iter().filter(|r| r.depth == 0).map(size).sum();
            let s = format!("{}: {n}", t("Items", "Объектов"));
            return if sum > 0 { format!("{s} · {}", size_text(sum, self.ru)) } else { s };
        }
        let sum: u64 = sel.iter().map(|r| size(r)).sum();
        let s = format!("{}: {} {} {n} · {}", t("Selected", "Выбрано"), sel.len(), t("of", "из"), size_text(sum, self.ru));
        match self.length(&sel) {
            Some((ms, all)) if ms > 0 => format!("{s} · {} {}{}", t("length", "хронометраж"), clock(ms), if all { "" } else { "…" }),
            _ => s,
        }
    }
    /// A picture, or `None` while it is being fetched.
    fn picture(&self, key: String, path: &str) -> Option<Rc<Bitmap>> {
        if let Some(p) = self.pics.borrow().get(&key) {
            return p.clone();
        }
        self.pics.borrow_mut().insert(key.clone(), None);
        self.wanted.borrow_mut().push((key, path.into()));
        None
    }
    /// What a film says about itself, or `None` while it is being asked.
    fn film(&self, e: &Entry) -> Option<Film> {
        let key = film_key(e);
        if let Some(f) = self.facts.films.get(&key) {
            return Some(*f);
        }
        if self.asked.borrow_mut().insert(key.clone()) {
            self.films_wanted.borrow_mut().push((key, e.path.clone()));
        }
        None
    }
    /// Whether anything lies over the lists.
    fn over(&self) -> bool {
        let twins = self.tab().found.as_ref().is_some_and(|f| f.kind == Kind::Twins);
        self.dialog.is_some()
            || self.carrying
            || !self.shelf.is_empty()
            || self.tip.is_some()
            || self.big
            || twins
            || self.diff.is_some()
            || self.comparing.is_some()
            || self.jobs.iter().any(|j| j.shown)
    }
    /// Where Ctrl+P may lead.
    fn all_places(&self) -> Vec<String> {
        let mut v = self.saved.recent.clone();
        for f in self.favs().iter().filter(|f| f.set.is_none() && !f.path.is_empty()) {
            if !v.iter().any(|p| p.eq_ignore_ascii_case(&f.path)) {
                v.push(f.path.clone());
            }
        }
        let here = &self.tab().path;
        v.retain(|p| !p.eq_ignore_ascii_case(here));
        v
    }
    /// The file in the preview.
    fn shown(&self) -> Option<Rc<Entry>> {
        let tab = self.tab();
        let i = tab.index(&tab.focus)?;
        let e = &tab.rows[i].e;
        (tab.sel.contains(&e.path) && !is_root(&e.path)).then(|| e.clone())
    }
    fn body(&self, n: usize) -> Option<Rect> {
        let r = view::part_rect(self, view::Part::Pane(n))?;
        Some(view::pane_lay(r.w, r.h, self.panes[n].tab().grid).body.offset(r.x, r.y))
    }
    /// Which rows can be seen.
    fn seen(&self, n: usize, w: f32, h: f32) -> (usize, usize) {
        let tab = self.panes[n].tab();
        view::between(self, tab, w, tab.scroll.at, tab.scroll.at + h)
    }
    fn clamp(&mut self) {
        for n in 0..2 {
            let Some(b) = self.body(n) else { continue };
            let tab = self.panes[n].tab();
            let most = (view::total(self, tab, b.w) - b.h).max(0.0);
            let p = &mut self.panes[n];
            let s = &mut p.tabs[p.active].scroll;
            (s.at, s.to) = (s.at.clamp(0.0, most), s.to.clamp(0.0, most));
        }
        let (list, tree) = (view::list_row(self), view::tree_row(self));
        self.folds.iter_mut().enumerate().for_each(|(n, f)| f.row = Some(if n == TREE { tree } else { list }));
        let (w, h) = view::part_rect(self, view::Part::Tree).map_or((0.0, 0.0), |r| (r.w, r.h - 8.0));
        let most = (self.tree.len() as f32 * tree - h).max(0.0);
        let s = &mut self.tree_scroll;
        (s.at, s.to) = (s.at.clamp(0.0, most), s.to.clamp(0.0, most));
        let high = view::part_rect(self, view::Part::Shut).map_or(0.0, |r| view::shut_body(r.w, r.h).h);
        let most = (self.shut().len() as f32 * tree - high).max(0.0);
        let s = &mut self.shut_scroll;
        (s.at, s.to) = (s.at.clamp(0.0, most), s.to.clamp(0.0, most));
        // Room for the scroll bar at the right.
        let most = (self.tree_wide.get() + 14.0 - w).max(0.0);
        self.tree_aside.to = self.tree_aside.to.clamp(0.0, most);
    }
    /// Folders that were closed and are not open again.
    fn shut(&self) -> Vec<&String> {
        let open = |p: &str| self.panes.iter().take(1 + self.saved.dual as usize).any(|x| x.tabs.iter().any(|t| t.path.eq_ignore_ascii_case(p)));
        self.saved.shut.iter().filter(|p| !open(p)).collect()
    }
    /// A folder was closed.
    fn note_shut(&mut self, p: &str) {
        if !p.is_empty() {
            let v = &mut self.saved.shut;
            v.retain(|x| !x.eq_ignore_ascii_case(p));
            v.insert(0, p.into());
            v.truncate(40);
        }
    }
    /// Bring a row into sight.
    fn reveal(&mut self, i: usize) {
        let n = self.active;
        let Some(b) = self.body(n) else { return };
        let r = view::place(self, self.tab(), i, b.w);
        // The heading comes along with the first one of its group.
        let head = if self.tab().heads.iter().any(|h| h.row == i) { view::GROUP } else { 0.0 };
        let s = &mut self.tab_mut().scroll;
        if r.y - head < s.to {
            s.to = r.y - head;
        } else if r.bottom() + 4.0 > s.to + b.h {
            s.to = r.bottom() + 4.0 - b.h;
        }
        self.clamp();
    }
    fn rebuild(&mut self, n: usize, k: usize) {
        let tab = &self.panes[n].tabs[k];
        let only = |e: &Entry| self.labels.of(&e.path) == tab.label;
        let rows: Vec<Row> = match &tab.found {
            Some(f) => {
                let mut v = f.items.clone();
                v.retain(|e| tab.label == 0 || self.labels.of(&e.path) == tab.label);
                if f.kind == Kind::Flat {
                    let (q, now) = (Query::parse(&tab.filter), smooth_platform::util::local_now());
                    v.retain(|e| q.fits(e, now));
                }
                if matches!(f.kind, Kind::Search | Kind::Flat) || f.sorted {
                    files::order(&mut v, tab.sort, &self.facts);
                } else if f.kind == Kind::Recent {
                    v.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
                }
                v.into_iter().map(|e| Row { e, depth: 0, open: false }).collect()
            }
            None => files::rows(
                &tab.path,
                &Want {
                    dirs: &self.dirs,
                    open: &tab.open,
                    sort: tab.sort,
                    filter: &tab.filter,
                    hidden: self.saved.hidden,
                    facts: &self.facts,
                    only: if tab.label > 0 { Some(&only) } else { None },
                    now: smooth_platform::util::local_now(),
                },
            ),
        };
        let twins = tab.found.as_ref().is_some_and(|f| f.kind == Kind::Twins);
        let (rows, heads) = match tab.group {
            _ if tab.path.is_empty() && tab.found.is_none() || twins => (rows, vec![]),
            Group::None => (rows, vec![]),
            Group::Date => {
                let now = smooth_platform::util::local_now();
                groups::gather(rows, |e| groups::by_date(e.modified, now, self.ru))
            }
            Group::Kind => groups::gather(rows, |e| groups::by_kind(e, self.ru)),
            Group::Label => groups::gather(rows, |e| match self.labels.of(&e.path) {
                0 => (99, label_name(0).into()),
                n => (n as i64, label_name(n).into()),
            }),
        };
        let mut types: HashMap<String, usize> = HashMap::new();
        rows.iter().filter(|r| !r.e.folder).for_each(|r| *types.entry(extension(&r.e.name)).or_default() += 1);
        let mut types: Vec<_> = types.into_iter().filter(|t| !t.0.is_empty()).collect();
        types.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let series = if self.saved.versions && !twins { smooth_core::series::hues(rows.iter().map(|r| &*r.e)) } else { Default::default() };
        let known = self.dirs.contains_key(&tab.path);
        let tab = &mut self.panes[n].tabs[k];
        let was = tab.index(&tab.focus);
        tab.films = (rows.iter().any(|r| is_film(&r.e.name)), rows.iter().any(|r| is_media(&r.e.name)));
        (tab.rows, tab.heads, tab.types, tab.series) = (rows, heads, types, series);
        tab.made += 1;
        let there: HashSet<&str> = tab.rows.iter().map(|r| r.e.path.as_str()).collect();
        let sel: Vec<String> = tab.want.iter().filter_map(|w| tab.rows.iter().find(|r| r.e.path.eq_ignore_ascii_case(w)).map(|r| r.e.path.clone())).collect();
        if known {
            tab.sel.retain(|p| there.contains(p.as_str()));
        }
        drop(there);
        // After a deletion the keys go on from the same place, not from the top.
        if let (true, Some(i), None) = (known && !tab.rows.is_empty(), was, tab.index(&tab.focus)) {
            tab.focus = Some(tab.rows[i.min(tab.rows.len() - 1)].e.path.clone());
            tab.anchor = tab.focus.clone();
        }
        if !sel.is_empty() {
            tab.want.clear();
            tab.focus = sel.first().cloned();
            tab.anchor = tab.focus.clone();
            tab.sel = sel.into_iter().collect();
            if n == self.active && k == self.panes[n].active {
                if let Some(i) = self.tab().index(&self.tab().focus) {
                    self.reveal(i);
                }
            }
        }
        self.clamp();
    }
    fn rebuild_all(&mut self) {
        for n in 0..2 {
            self.rebuild(n, self.panes[n].active);
            self.settle(n);
        }
        self.grow_tree();
    }
    fn grow_tree(&mut self) {
        fn add(m: &Model, e: &Entry, name: String, depth: usize, out: &mut Vec<TreeRow>) {
            let open = m.tree_open.contains(&e.path);
            let kids = m.dirs.get(&e.path).is_none_or(|d| d.items.iter().any(|x| x.folder && (m.saved.hidden || !x.hidden)));
            out.push(TreeRow { name, path: e.path.clone(), depth, open: open && kids, kids, hidden: e.hidden });
            if !open || depth > 40 {
                return;
            }
            let Some(d) = m.dirs.get(&e.path) else { return };
            let mut v: Vec<&Rc<Entry>> = d.items.iter().filter(|x| x.folder && (m.saved.hidden || !x.hidden)).collect();
            if !e.path.is_empty() {
                v.sort_by(|a, b| natural(&a.name, &b.name));
            }
            // A pinned one stands on top already.
            v.retain(|x| !m.pinned(&x.path));
            for x in v {
                add(m, x, x.name.clone(), depth + 1, out);
            }
        }
        let mut out = vec![];
        for p in &self.saved.pins {
            let name = self.home(p).map_or_else(|| name_of(p), |n| home_name(n));
            add(self, &Entry { folder: true, path: p.clone(), ..Default::default() }, name.into(), 0, &mut out);
        }
        add(self, &Entry { folder: true, ..Default::default() }, t("This PC", "Компьютер").into(), 0, &mut out);
        self.tree = out;
        self.settle(TREE);
    }
    fn home(&self, p: &str) -> Option<usize> {
        self.homes.iter().find(|h| h.1.eq_ignore_ascii_case(p)).map(|h| h.0)
    }
    /// Once, the folders everybody has come to stand on top of the tree, before those chosen by hand.
    fn settle_in(saved: &mut Saved, homes: &[(usize, String)]) -> bool {
        if saved.homely || homes.is_empty() {
            return false;
        }
        saved.homely = true;
        let mut v: Vec<String> = homes.iter().map(|h| h.1.clone()).collect();
        v.extend(saved.pins.drain(..).filter(|p| !homes.iter().any(|h| h.1.eq_ignore_ascii_case(p))));
        saved.pins = v;
        true
    }
    fn pinned(&self, p: &str) -> bool {
        self.saved.pins.iter().any(|x| x.eq_ignore_ascii_case(p))
    }
    /// The rows of a list or of the tree, for what moves in them.
    fn lines(&self, place: usize) -> Vec<(&str, usize)> {
        match place {
            TREE => self.tree.iter().map(|r| (r.path.as_str(), r.depth)).collect(),
            n => self.panes[n].tab().rows.iter().map(|r| (r.e.path.as_str(), r.depth)).collect(),
        }
    }
    fn settle(&mut self, place: usize) {
        let mut f = std::mem::take(&mut self.folds[place]);
        f.settle(&self.lines(place), self.h, |p| self.dirs.contains_key(p));
        self.folds[place] = f;
    }
    /// The folders further in that one has just come out of, unless they are gone by now.
    fn ahead(&self, tab: &Tab) -> Vec<(String, String)> {
        let v: Vec<_> = files::crumbs(&tab.trail).into_iter().filter(|c| tab.path.is_empty() || !within(&tab.path, &c.1)).collect();
        let there = |p: &str| self.dirs.get(&tab.path).is_none_or(|d| d.error.is_none() && d.items.iter().any(|e| e.path.eq_ignore_ascii_case(p)));
        if v.first().is_some_and(|c| there(&c.1)) {
            v
        } else {
            vec![]
        }
    }
    /// Whether anything below the computer itself is open in the tree.
    fn branches(&self) -> bool {
        self.tree.iter().any(|r| r.open && !r.path.is_empty())
    }
    /// Leaves only the drives.
    fn shut_tree(&mut self) {
        // Those that are not within another open one.
        let (mut paths, mut at) = (vec![], None);
        for r in &self.tree {
            if r.path.is_empty() {
                at = None;
                continue;
            }
            if at.is_some_and(|d| r.depth > d) {
                continue;
            }
            at = r.open.then_some(r.depth);
            if r.open {
                paths.push(r.path.clone());
            }
        }
        self.fold(TREE, &paths, false, true);
        self.tree_open.retain(|p| p.is_empty());
        self.tree_scroll.to = 0.0;
    }
    /// Which way an arrow points, with those the pointer is just going over.
    fn arrow_open(&self, place: usize, path: &str, open: bool) -> bool {
        let swept = self.sweep.as_ref().is_some_and(|s| s.pane.unwrap_or(TREE) == place && s.paths.contains(path));
        open != swept
    }
    /// Open or close some folders of a list or of the tree. `turn`: their arrows have not turned yet.
    fn fold(&mut self, place: usize, paths: &[String], on: bool, turn: bool) {
        let mut f = std::mem::take(&mut self.folds[place]);
        let rows = self.lines(place);
        for p in paths {
            if turn {
                f.turn(p);
            }
            if on {
                f.open(p);
            } else {
                f.close(p, &rows, self.h);
            }
        }
        if !self.still {
            self.folds[place] = f;
        }
        let set = match place {
            TREE => &mut self.tree_open,
            n => &mut self.tab_of(n).open,
        };
        for p in paths {
            if on {
                set.insert(p.clone());
            } else {
                set.remove(p);
            }
        }
        if place == TREE {
            self.grow_tree();
            self.clamp();
        } else {
            self.rebuild_all();
        }
    }
    fn tab_of(&mut self, n: usize) -> &mut Tab {
        let p = &mut self.panes[n];
        &mut p.tabs[p.active]
    }
    /// The disks as if they were in a folder.
    fn set_drives(&mut self) {
        let items = self.drives.iter().map(|d| Rc::new(Entry { name: self.drive_name(&d.path).unwrap_or_default(), path: d.path.clone(), folder: true, ..Default::default() })).collect();
        self.dirs.insert(String::new(), Dir { items, error: None });
    }
    /// Whether a folder that was read again looks as it did. Some change all the time, and the window
    /// is not painted for that.
    fn nothing_new(&self, path: &str, new: &Dir) -> bool {
        let Some(old) = self.dirs.get(path) else { return false };
        if old.error != new.error || self.panes.iter().any(|p| p.tabs.iter().any(|t| !t.want.is_empty())) {
            return false;
        }
        let listed = |t: &Tab| t.path.eq_ignore_ascii_case(path) || t.rows.iter().any(|r| r.open && r.e.path.eq_ignore_ascii_case(path));
        if self.panes.iter().any(|p| p.tabs.iter().any(listed)) {
            return old.items == new.items;
        }
        // The tree only shows the names of folders.
        fn folders(d: &Dir) -> impl Iterator<Item = (&String, bool)> {
            d.items.iter().filter(|e| e.folder).map(|e| (&e.name, e.hidden))
        }
        folders(old).eq(folders(new))
    }
    /// Folders that are on the screen or lead to one that is.
    fn used(&self) -> Vec<String> {
        let mut v: Vec<String> = vec![];
        let mut put = |p: &String| {
            if !p.is_empty() && !v.contains(p) {
                v.push(p.clone());
            }
        };
        for p in &self.panes[..if self.saved.dual { 2 } else { 1 }] {
            let tab = p.tab();
            put(&tab.path);
            tab.rows.iter().filter(|r| r.open).for_each(|r| put(&r.e.path));
        }
        if self.saved.tree {
            self.tree.iter().filter(|r| r.open).for_each(|r| put(&r.path));
        }
        v
    }
    /// What the commands work on, in the order of the list. Something inside of a chosen folder
    /// goes along with it.
    /// The one disk chosen among the disks.
    fn disk(&self) -> Option<String> {
        let tab = self.tab();
        let mut v = tab.sel.iter().filter(|p| is_root(p));
        v.next().filter(|_| tab.path.is_empty() && v.next().is_none()).cloned()
    }
    fn chosen(&self) -> Vec<Rc<Entry>> {
        let tab = self.tab();
        let v: Vec<Rc<Entry>> = tab.rows.iter().filter(|r| tab.sel.contains(&r.e.path)).map(|r| r.e.clone()).collect();
        let dirs: Vec<&Rc<Entry>> = v.iter().filter(|e| e.folder).collect();
        v.iter().filter(|e| !dirs.iter().any(|d| d.path != e.path && within(&e.path, &d.path))).cloned().collect()
    }
    fn select(&mut self, i: usize, add: bool, range: bool) {
        let tab = self.tab_mut();
        let Some(p) = tab.rows.get(i).map(|r| r.e.path.clone()) else { return };
        if range {
            let a = tab.index(&tab.anchor).unwrap_or(0);
            if !add {
                tab.sel.clear();
            }
            for r in &tab.rows[a.min(i)..=a.max(i)] {
                tab.sel.insert(r.e.path.clone());
            }
        } else {
            if !add {
                tab.sel.clear();
            }
            if !tab.sel.remove(&p) {
                tab.sel.insert(p.clone());
            }
            tab.anchor = Some(p.clone());
        }
        tab.focus = Some(p);
    }
    /// Where something let go at this place ends up.
    fn target(&self, h: &Hit) -> Option<(Hit, String)> {
        let own = |n: usize| {
            let tab = self.panes[n].tab();
            (tab.found.is_none() && !tab.path.is_empty()).then(|| (Hit::Body(n), tab.path.clone()))
        };
        match h {
            Hit::Row(n, i) | Hit::Arrow(n, i) => match self.panes[*n].tab().rows.get(*i) {
                Some(r) if r.e.folder => Some((Hit::Row(*n, *i), r.e.path.clone())),
                Some(r) if r.depth > 0 => Some((Hit::Body(*n), parent(&r.e.path))),
                _ => own(*n),
            },
            Hit::Body(n) | Hit::Pane(n) | Hit::Bar(n) => own(*n),
            Hit::Tree(i) | Hit::TreeArrow(i) => self.tree.get(*i).filter(|r| !r.path.is_empty()).map(|r| (Hit::Tree(*i), r.path.clone())),
            Hit::Closed(i) => self.shut().get(*i).map(|p| (h.clone(), p.to_string())),
            Hit::Fav(i) => self.favs().get(*i).filter(|f| !f.path.is_empty() && f.set.is_none()).map(|f| (h.clone(), f.path.clone())),
            Hit::Crumb(_, p) if !p.is_empty() => Some((h.clone(), p.clone())),
            Hit::Tab(n, k) => self.panes[*n].tabs.get(*k).filter(|t| !t.path.is_empty() && t.found.is_none()).map(|t| (h.clone(), t.path.clone())),
            _ => None,
        }
    }
    fn renamed(&mut self) {
        let Some(Dialog::Rename { items, rule, new, bad }) = &mut self.dialog else { return };
        *new = items.iter().enumerate().map(|(i, e)| rule.apply(&e.name, e.folder, i)).collect();
        let v: Vec<(String, String, String)> = items.iter().zip(new.iter()).map(|(e, n)| (parent(&e.path), e.name.clone(), n.clone())).collect();
        let dirs = &self.dirs;
        *bad = clashes(&v, |d, n| dirs.get(d).is_some_and(|d| d.items.iter().any(|x| x.name.to_lowercase() == n.to_lowercase())));
    }
    /// Line `i` of the new folders now says this.
    fn name_folder(&mut self, i: usize, s: &str) {
        let Some(Dialog::Folders { dir, names, bad }) = &mut self.dialog else { return };
        if i >= names.len() {
            names.resize(i + 1, String::new());
        }
        names[i] = s.into();
        while names.len() > i + 1 && names.len() > 1 && names[names.len() - 2..].iter().all(|n| n.trim().is_empty()) {
            names.pop();
        }
        if names.last().is_some_and(|n| !n.trim().is_empty()) {
            names.push(String::new());
        }
        let key = |n: &String| n.trim().to_lowercase();
        let taken = |k: &str| self.dirs.get(dir).is_some_and(|d| d.items.iter().any(|e| e.name.to_lowercase() == k));
        *bad = names.iter().map(key).map(|k| !k.is_empty() && (!files::good_name(&k) || taken(&k) || names.iter().filter(|n| key(n) == k).count() > 1)).collect();
    }
    /// What is to be made, if every name will do.
    fn new_folders(&self) -> Option<(String, Vec<String>)> {
        let Some(Dialog::Folders { dir, names, bad }) = &self.dialog else { return None };
        let v: Vec<String> = names.iter().map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
        (!v.is_empty() && !bad.contains(&true)).then(|| (dir.clone(), v))
    }
    /// The row that typing goes to: the next one that begins so, or has it anywhere in its name. The same letter
    /// again goes on to the one after; then it counts as typed once. Says what counts as typed.
    fn jump(&self, typed: &str) -> Option<(usize, String)> {
        let tab = self.tab();
        let len = tab.rows.len();
        let from = tab.index(&tab.focus);
        let find = |s: &str, from: usize, begins: bool| (0..len).map(|k| (from + k) % len).find(|i| files::hits(&tab.rows[*i].e.name, s).first().is_some_and(|h| !begins || h.0 == 0));
        let either = |s: &str, from: usize| find(s, from, true).or_else(|| find(s, from, false)).map(|i| (i, s.to_string()));
        let first = typed.chars().next()?;
        if typed.chars().count() > 1 {
            let i = either(typed, from.unwrap_or(0));
            if i.is_some() || typed.chars().any(|c| c != first) {
                return i;
            }
        }
        either(&first.to_string(), from.map_or(0, |i| i + 1))
    }
    /// The rows with what was typed in their names.
    fn fitting(&self) -> Vec<usize> {
        let rows = self.tab().rows.iter().enumerate();
        rows.filter(|(_, r)| !files::hits(&r.e.name, &self.find).is_empty()).map(|r| r.0).collect()
    }
    /// The one of them after the focus or before it, and round again.
    fn fitting_next(&self, back: bool) -> Option<usize> {
        let v = self.fitting();
        let at = self.tab().index(&self.tab().focus);
        match (at, back) {
            (Some(at), true) => v.iter().rev().find(|i| **i < at).or(v.last()),
            (Some(at), false) => v.iter().find(|i| **i > at).or(v.first()),
            (None, _) => v.first(),
        }
        .copied()
    }
    /// The parts of a name in this pane that stand out: what was typed, or what the filter looks for.
    fn hits(&self, n: usize, name: &str) -> Vec<(usize, usize)> {
        if n == self.active && !self.find.is_empty() {
            return files::hits(name, &self.find);
        }
        let f = Query::parse(&self.panes[n].tab().filter).words;
        if f.contains(['*', '?']) {
            return vec![];
        }
        f.split_whitespace().flat_map(|w| files::hits(name, w)).collect()
    }
    /// A file or a folder that has more to tell than its name.
    fn card_for(&self, h: &Hit) -> Option<&str> {
        let p = match h {
            Hit::Row(n, i) => &self.panes[*n].tab().rows.get(*i)?.e.path,
            Hit::Tree(i) => &self.tree.get(*i)?.path,
            _ => return None,
        };
        (!p.is_empty()).then_some(p)
    }
    fn tip_for(&self, h: &Hit) -> Option<String> {
        Some(match h {
            Hit::Do(c) => match c.keys() {
                k if k.is_empty() => c.name().into(),
                k => format!("{} · {k}", c.name()),
            },
            Hit::Fav(i) => match self.favs().get(*i)? {
                Fav { set: Some(s), .. } => s.tabs[..if s.dual { 2 } else { 1 }].iter().flatten().map(|t| name_of(&t.path)).collect::<Vec<_>>().join(" · "),
                f => f.path.clone(),
            },
            Hit::Labels(_) => Cmd::Labelled.name().into(),
            Hit::Kit(kit::Key::Page(p)) if self.w <= 720.0 => kit::page_name(*p).into(),
            Hit::Kit(kit::Key::Again) => t("Look again · F5", "Проверить заново · F5").into(),
            Hit::Rescan => t("Count again · F5", "Посчитать заново · F5").into(),
            Hit::Free => t("Show the free space", "Показать свободное место").into(),
            Hit::Ok if matches!(self.dialog, Some(Dialog::Map(_))) => t("Open in the list", "Открыть в списке").into(),
            Hit::Shelf if !self.shelf.is_empty() => t("Drag it all from here, or click for a list", "Тяни отсюда всё сразу или нажми, чтобы увидеть список").into(),
            Hit::Unshelve => t("Clear the shelf", "Очистить полку").into(),
            Hit::Unlock(..) => t("Locked. A click opens the lock", "Вкладка на замке. Клик снимет замок").into(),
            Hit::Type(..) => t("Select all of this type", "Выделить все этого типа").into(),
            Hit::Film(k) => {
                let film = self.shown().is_some_and(|e| is_film(&e.name));
                match k {
                    FilmKey::Go if self.play.is_some_and(|p| p.2) => t("Pause", "Пауза"),
                    FilmKey::Go => t("Play", "Воспроизвести"),
                    FilmKey::Stop => t("Stop", "Стоп"),
                    FilmKey::Back if film => t("One frame back", "На кадр назад"),
                    FilmKey::Back => t("Five seconds back", "На 5 секунд назад"),
                    FilmKey::On if film => t("One frame on", "На кадр вперёд"),
                    FilmKey::On => t("Five seconds on", "На 5 секунд вперёд"),
                    FilmKey::Again => t("Repeat", "Повтор"),
                    FilmKey::Mute => t("Sound on or off", "Звук вкл/выкл"),
                    FilmKey::Pace => t("Speed", "Скорость"),
                }
                .into()
            }
            Hit::Loud => format!("{}: {:.0} %", t("Volume", "Громкость"), self.saved.loud * 100.0),
            Hit::Job(_, JobKey::Pause) => t("Pause or go on", "Пауза или дальше").into(),
            Hit::Job(_, JobKey::Stop) => t("Stop", "Остановить").into(),
            Hit::Tab(n, i) => self.panes[*n].tabs.get(*i)?.path.clone(),
            Hit::Closed(i) => self.shut().get(*i)?.to_string(),
            Hit::Tree(i) => self.tree.get(*i).filter(|r| r.path.is_empty())?.name.clone(),
            _ => return None,
        })
        .filter(|s| !s.is_empty())
    }
    fn save(&mut self) {
        for n in 0..2 {
            let p = &self.panes[n];
            self.saved.tabs[n] = p.tabs.iter().map(|t| SavedTab { path: t.path.clone(), sort: t.sort, grid: t.grid, group: t.group, locked: t.locked }).collect();
            self.saved.active[n] = p.active;
        }
    }
}

/// The colours of the bar on a darker ground: this window is not glass, and full of small text.
/// At night it has a touch of blue, and only the words are warm.
fn deep(pal: Palette, night: bool) -> Palette {
    if !pal.dark {
        return pal;
    }
    let (h, s, l) = pal.solid.hsl();
    let white = |a: f32| Color::WHITE.alpha(a);
    let solid = if night { smooth_core::color::rgb(0x090d16) } else { Color::from_hsl(h, s, l * 0.5) };
    Palette { solid, dim: white(0.74), faint: white(0.52), raised: white(0.2), line: white(0.11), ..pal }
}

/// A window full of made-up files, for pictures.
pub fn sample(name: &str, pal: Palette, w: f32, h: f32) -> Model {
    let night = name.contains("night");
    let pal = deep(if night { pal.warm() } else { pal }, night);
    let e = |dir: &str, n: &str, size: u64, day: i64| {
        Rc::new(Entry { name: n.into(), path: join(dir, n), folder: size == 0, size, modified: 1_798_000_000 - day * 86_400 - size as i64 % 40_000, hidden: n.starts_with('.') })
    };
    RU.store(name.contains("ru"), Relaxed);
    let work = r"F:\WORK\DEMO";
    let mut s = Saved { dual: name.contains("dual"), ..Default::default() };
    s.tabs = [
        vec![SavedTab { path: work.into(), ..Default::default() }, SavedTab { path: r"F:\WORK".into(), ..Default::default() }],
        vec![SavedTab { path: join(work, "SOURCE"), grid: name.contains("grid"), ..Default::default() }],
    ];
    s.contrast = !name.contains("plain");
    if name.contains("large") {
        (s.list_text, s.tree_text) = (1.5, 1.4);
    }
    s.folders = if name.contains("accent") {
        Folders::Accent
    } else if name.contains("grey") {
        Folders::Grey
    } else {
        Folders::Usual
    };
    s.tabs[0][0].grid = name.contains("grid") && !s.dual;
    s.favourites = Some(["", r"F:\WORK", r"F:\WORK\DEMO", r"D:\ARCHIVE", r"D:\REFERENCES"].map(|p| Fav { name: name_of(p).into(), path: p.into(), set: None }).into());
    let mut m = Model::new(s, pal);
    (m.w, m.h) = (w, h);
    if name.contains("aside") {
        m.tree_aside.put(46.0);
    }
    m.drives = [("C:\\", "", 212u64, 930u64), ("D:\\", "Archive", 310, 7450), ("F:\\", "Work", 1210, 3725)]
        .map(|(p, l, f, t)| Drive { path: p.into(), label: l.into(), free: f << 30, total: t << 30 })
        .into();
    m.set_drives();
    m.dirs.insert("F:\\".into(), Dir { items: vec![e("F:\\", "MUSIC", 0, 3), e("F:\\", "WORK", 0, 0)], error: None });
    m.dirs.insert(r"F:\WORK".into(), Dir { items: ["DEMO", "INTERVIEWS", "TEASERS"].map(|n| e(r"F:\WORK", n, 0, 2)).into(), error: None });
    let src = join(work, "SOURCE");
    m.dirs.insert(
        work.into(),
        Dir {
            items: [
                e(work, "SOURCE", 0, 1),
                e(work, "RENDER", 0, 0),
                e(work, "PROJECT", 0, 0),
                e(work, "script final.md", 18_432, 4),
                e(work, "cover 9.png", 2_411_000, 3),
                e(work, "cover 10.png", 2_608_000, 2),
                e(work, "demo cut v3.mp4", 1_932_735_283, 0),
                e(work, "music.wav", 41_204_000, 6),
            ]
            .into_iter()
            .chain(if name.contains("versions") {
                ["demo cut v1.mp4", "demo cut v2.mp4", "teaser_v1.mov", "teaser_v2.mov", "teaser_v3_FINAL.mov", "poster.psd", "poster_v2.psd"].map(|n| e(work, n, 90_204_000, 2)).to_vec()
            } else {
                vec![]
            })
            .collect(),
            error: None,
        },
    );
    let clips = (1..=14).map(|i| e(&src, &format!("CAM A {i}.MOV"), (i * 733 + 200) << 20, i as i64)).collect();
    m.dirs.insert(src.clone(), Dir { items: clips, error: None });
    m.tree_open.extend(["F:\\", r"F:\WORK", work].map(String::from));
    if !m.saved.dual {
        m.panes[0].tabs[0].open.insert(src);
    }
    m.facts.sizes.insert(join(work, "RENDER"), 9_663_676_416);
    m.rebuild_all();
    m.select(m.tab().rows.iter().position(|r| r.e.name.starts_with("demo cut")).unwrap_or(0), false, false);
    m.info = Some(work::Info { path: join(work, "demo cut v3.mp4"), kind: "MP4".into(), facts: vec!["3840 × 2160".into(), "23.98".into(), "00:12:41".into()], text: None });
    if name.contains("rename") {
        let items = m.dirs[&join(work, "SOURCE")].items.clone();
        m.dialog = Some(Dialog::Rename { items, rule: Rule { find: "CAM A".into(), with: "demo".into(), pattern: "*_###".into(), ..Default::default() }, new: vec![], bad: vec![] });
        m.saved.rules = vec![Rule { find: " ".into(), with: "_".into(), ..Default::default() }, Rule { pattern: "SHOT_###".into(), ..Default::default() }];
        m.renamed();
        m.edit = Some((Field::Rule(2), TextBox::new("*_###")));
    }
    if name.contains("drives") {
        m.tab_mut().path.clear();
        m.rebuild_all();
    }
    if name.contains("group") {
        m.tab_mut().group = if name.contains("type") { Group::Kind } else { Group::Date };
        m.tab_mut().locked = true;
        m.rebuild_all();
    }
    if name.contains("find") {
        m.find = "co".into();
        m.select(m.fitting()[0], false, false);
    }
    if name.contains("filter") {
        m.tab_mut().filter = "CAM 1".into();
        m.rebuild_all();
    }
    if name.contains("newfolder") {
        m.dialog = Some(Dialog::Folders { dir: work.into(), names: vec![], bad: vec![] });
        ["FOOTAGE", "GFX", "render", "SFX"].iter().enumerate().for_each(|(i, s)| m.name_folder(i, s));
        m.edit = Some((Field::Folder(3), TextBox::new("SFX")));
    }
    if name.contains("film") {
        for (i, e) in m.dirs[&join(work, "SOURCE")].items.clone().iter().enumerate() {
            m.facts.films.insert(
                film_key(e),
                Film { ms: 61_000 + i as u64 * 47_310, w: if i % 3 == 0 { 1920 } else { 3840 }, h: if i % 3 == 0 { 1080 } else { 2160 }, fps: if i % 2 == 0 { 23_976 } else { 59_940 } },
            );
            m.labels.set(&e.path, (i % 10) as u8);
        }
        m.saved.view = !m.saved.dual;
        m.rebuild_all();
    }
    if name.contains("paint") {
        for (i, p) in m.dirs.values().flat_map(|d| &d.items).filter(|e| e.folder).map(|e| e.path.clone()).collect::<Vec<_>>().into_iter().enumerate() {
            m.faces.set(&p, Face { colour: (i % 10) as u8, sign: (i % 9) as u8 });
        }
    }
    if name.contains("jobs") {
        for (k, (now, all)) in [(1u64 << 30, 5u64 << 30), (0, 0)].into_iter().enumerate() {
            let g = Arc::new(Gauge::new(true));
            g.now.store(now, Relaxed);
            g.all.store(all, Relaxed);
            g.bytes.store(true, Relaxed);
            if k == 0 {
                g.enter(Phase::Going);
            }
            let from = (1..=12 - k * 11).map(|i| join(work, &format!("CAM A {i}.MOV"))).collect();
            m.jobs.push(Job { shown: true, rate: 240e6, ..Job::new(&Op::Copy(from, r"D:\ARCHIVE".into()), Again::New, g) });
        }
    }
    if name.contains("compare") {
        use smooth_platform::bulk::{Item, Mark};
        let mut d = Diff { roots: [work.into(), join(work, "SOURCE")], bytes: [3 << 30, 0], changed: 1, ..Default::default() };
        for (n, k) in [("cover 9.png", Mark::Only), ("music.wav", Mark::Only), ("cover 10.png", Mark::Differs), ("PROJECT", Mark::Within)] {
            d.marks.insert(join(work, n), k);
            if k == Mark::Only {
                d.only[0].push(Item { from: join(work, n), dir: join(work, "SOURCE"), name: None });
            }
        }
        m.diff = Some(d);
    }
    m.saved.shut = [r"F:\WORK\TEASERS", r"D:\ARCHIVE\2026\RENDER", r"D:\REFERENCES", r"F:\WORK\DEMO\PROJECT", r"D:\MUSIC\2026"].map(String::from).into();
    if name.contains("clash") {
        let at = |dir: &str, n: &str, size: u64, day: i64| Entry { name: n.into(), path: join(dir, n), folder: false, size, modified: 1_798_000_000 - day * 86_400, hidden: false };
        let clashes = [("cover 9.png", 2_411_000, 3, 2_100_000, 9), ("demo cut v3.mp4", 1_932_735_283, 0, 1_732_735_283, 1), ("music.wav", 41_204_000, 6, 41_204_000, 6)]
            .map(|(n, a, b, c, d)| smooth_platform::bulk::Clash { from: at(work, n, a, b), to: at(r"D:\ARCHIVE", n, c, d) });
        m.dialog = Some(Dialog::Clash { plan: Plan::of(clashes.into()), answers: vec![Answer::Both, Answer::Replace, Answer::Skip], first: 0 });
    }
    if name.contains("jump") {
        m.saved.recent = [r"F:\WORK\DEMO\RENDER", r"D:\ARCHIVE\2026\RENDER", r"F:\WORK\TEASERS", r"D:\REFERENCES"].map(String::from).into();
        m.dialog = Some(Dialog::Jump { found: places(&m.all_places(), "re"), at: 0 });
        m.edit = Some((Field::Jump, TextBox::new("re")));
    }
    if name.contains("shelf") {
        m.carrying = true;
        if !name.contains("empty") {
            m.shelf = [("CAM A 1.MOV", 3), ("cover 9.png", 2), ("RENDER", 0), ("music.wav", 1)].map(|(n, s)| e(work, n, s, 1)).into();
        }
    }
    if name.contains("map") {
        let f = |n: &str, gb: u64| Node { name: n.into(), size: gb << 27, files: 1, time: 1_798_000_000, ..Default::default() };
        let source = Node::of("SOURCE".into(), (1..=14).map(|i| f(&format!("CAM A {i}.MOV"), 34 - i * 2)).collect());
        let render = Node::of("RENDER".into(), ["cut v3.mov", "cut v2.mov", "teaser.mp4", "stills.zip"].iter().enumerate().map(|(i, n)| f(n, 40 - i as u64 * 11)).collect());
        let project = Node::of("PROJECT".into(), vec![Node::of("Adobe Premiere Pro Auto-Save".into(), vec![f("a.prproj", 9), f("b.prproj", 8)]), f("demo.aep", 5), f("cache.bin", 21)]);
        let mut kids = vec![source, render, project, f("demo cut v3.mp4", 15), f("music.wav", 3), f("cover 9.png", 1)];
        kids.extend((0..90).map(|i| Node { name: format!("still {i}.png"), size: 9 << 20, files: 1, ..Default::default() }));
        let stuff = |n: &str, gb: u64, files: u64| smooth_core::treemap::Stuff { name: n.into(), size: gb << 27, files };
        let types = vec![stuff("mov", 351, 16), stuff("mp4", 33, 2), stuff("bin", 21, 1), stuff("prproj", 17, 2), stuff("zip", 7, 1), stuff("aep", 5, 1), stuff("wav", 3, 1), stuff("png", 7, 91)];
        let all = (!name.contains("count")).then(|| smooth_core::treemap::Scan { top: Node::of(work.into(), kids), types });
        let mut c = map::Chart { path: work.into(), read: (87 << 30, 48_213), all, ..Default::default() };
        if name.contains("disk") {
            (c.path, c.room, c.free) = (r"F:\".into(), Some((24 << 30, 96 << 30)), true);
        }
        match name.contains("deep") {
            true => c.enter(vec![0]),
            false => c.choose(vec![1, 1]),
        }
        c.lit = name.contains("lit").then(|| "mov".into());
        m.dialog = Some(Dialog::Map(Box::new(c)));
    }
    if let Some((_, page)) = name.split_once("kit-") {
        m.dialog = Some(Dialog::Kit(Box::new(kit::demo(page, work))));
    }
    if name.contains("sync") {
        m.dialog = Some(Dialog::Sync { way: Way::Right, exact: name.contains("exact") });
    }
    if name.contains("query") {
        m.saved.searches = ["тип:видео размер:>1гб", "render дата:неделя"].map(String::from).into();
        m.dialog = Some(Dialog::Search { q: Query::parse("CAM type:video size:>1gb date:week") });
        m.edit = Some((Field::Words, TextBox::new("CAM")));
    }
    if name.contains("convert") {
        let items = ["cover 9.png", "cover 10.png"].map(|n| join(work, n)).into();
        m.dialog = Some(Dialog::Convert { items, make: image::Make { quality: 90, ..Default::default() } });
    }
    if name.contains("pins") {
        m.saved.pins = vec![r"F:\WORK\DEMO".into()];
        m.homes = ["Desktop", "Downloads", "Documents", "Pictures", "Videos", "Music"].into_iter().enumerate().map(|(n, d)| (n, join(r"C:\Users\me", d))).collect();
        Model::settle_in(&mut m.saved, &m.homes);
        m.rebuild_all();
    }
    if name.contains("project") {
        m.dialog = Some(Dialog::Project { dir: work.into(), name: "NEW TEASER".into(), pick: 0, bad: false });
    }
    if name.contains("card") {
        let c = card::sample(&m, &if name.contains("inner") { join(work, "SOURCE") } else { work.into() });
        m.tip = Some((card::Tip::Card(Box::new(c)), 420.0, 190.0));
    }
    if name.contains("note") {
        m.notes.set(&join(work, "demo cut v3.mp4"), "финал, отправлено клиенту");
        m.notes.set(&join(work, "cover 10.png"), "ждёт согласования");
    }
    if name.contains("write") {
        m.dialog = Some(Dialog::Note { paths: vec![join(work, "demo cut v3.mp4")] });
        m.edit = Some((Field::Note, TextBox::new("финал, отправлено клиенту")));
    }
    if name.contains("recent") {
        let mut items = m.dirs[work].items.clone();
        items.extend(m.dirs[&join(work, "SOURCE")].items.clone());
        items.retain(|e| !e.folder);
        let tab = m.tab_mut();
        tab.path.clear();
        (tab.grid, tab.group) = (!name.contains("list"), Group::Date);
        tab.found = Some(Found { kind: Kind::Recent, items, running: false, ..Found::new(1) });
        m.rebuild_all();
    }
    if name.contains("scrub") {
        let shot = Bitmap::new(16, 9, (0..144).flat_map(|k: u32| [90 + (k % 16) as u8 * 8, 60, 120, 255]).collect());
        m.scrub = Some(Scrub { path: join(work, "demo cut v3.mp4"), k: 9, shots: HashMap::from([(9, Some(shot))]) });
    }
    m.big = name.contains("big");
    if let Some(k) = name.find("tour") {
        m.dialog = Some(Dialog::Tour(name.as_bytes()[k + 4] - b'0'));
    }
    if name.contains("help") {
        m.dialog = Some(Dialog::Help);
    }
    m
}
/// The whole window at once.
pub fn paint_all(m: &Model, p: &mut smooth_compose::Painter) {
    p.fill(rect(0.0, 0.0, m.w, m.h), 0.0, m.pal.solid);
    for part in view::PARTS {
        if let Some(r) = view::part_rect(m, part) {
            p.inner(r, |p| {
                view::draw(part, m, p, r);
            });
        }
    }
}

/// Folders seen lately, the last one first. For Start.
pub fn seen(n: usize) -> Vec<String> {
    let v = window::read().map(|s| s.recent).unwrap_or_default();
    // A network share may be asleep.
    v.into_iter().filter(|p| !p.starts_with(r"\\") && !is_root(p) && std::path::Path::new(p).is_dir()).take(n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn model() -> Model {
        sample("files", Palette::new(true, smooth_core::color::rgb(0xc084fc), 0.6), 1400.0, 800.0)
    }
    #[test]
    fn a_label_narrows_the_list() {
        let mut m = model();
        m.labels.set(r"F:\WORK\DEMO\music.wav", 1);
        m.tab_mut().label = 1;
        m.tab_mut().open.clear();
        m.rebuild_all();
        assert_eq!(m.tab().rows.iter().map(|r| r.e.name.as_str()).collect::<Vec<_>>(), ["music.wav"]);
        assert_eq!(m.tab().films, (false, true));
    }
    #[test]
    fn groups_have_room_for_their_headings() {
        let mut m = model();
        m.tab_mut().group = Group::Kind;
        for (grid, text) in [(false, 1.0), (true, 1.0), (false, 0.8), (false, 1.7)] {
            m.saved.list_text = text;
            m.tab_mut().grid = grid;
            m.rebuild_all();
            let tab = m.tab();
            assert!(tab.heads.len() > 3 && tab.heads[0].row == 0);
            let (w, len) = (700.0, tab.rows.len());
            let r = |i| view::place(&m, tab, i, w);
            for h in &tab.heads {
                assert!(h.row == 0 || r(h.row).y >= r(h.row - 1).bottom() + view::GROUP - 1.0, "{grid} {h:?}");
            }
            assert!(view::total(&m, tab, w) >= r(len - 1).bottom());
            assert_eq!(view::between(&m, tab, w, 0.0, 1e5), (0, len));
            for i in 0..len {
                let (a, b) = view::between(&m, tab, w, r(i).y + 1.0, r(i).bottom() - 1.0);
                assert!(a <= i && i < b, "{grid} {i} {a} {b}");
            }
            if !grid {
                assert!((0..len).all(|i| view::row_at(&m, tab, w, r(i).cy()) == i));
            }
        }
        assert_eq!(tab_types(&m), "mov");
    }
    fn tab_types(m: &Model) -> &str {
        &m.tab().types[0].0
    }
    #[test]
    fn a_pinned_folder_stands_on_top_once() {
        let mut m = model();
        m.saved.pins = vec![r"F:\WORK\DEMO".into()];
        m.rebuild_all();
        let v: Vec<_> = m.tree.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(v[0], r"F:\WORK\DEMO");
        let mut seen = HashSet::new();
        assert!(v.iter().all(|p| seen.insert(*p)), "{v:?}");
        assert!(v.contains(&r"F:\WORK\TEASERS") && m.branches());
        m.shut_tree();
        assert!(!m.branches() && m.tree.len() == 5);
    }
    #[test]
    fn personal_folders_come_once() {
        let homes = vec![(0, r"C:\U\Desktop".to_string()), (1, r"D:\Downloads".to_string())];
        let mut s = Saved { pins: vec![r"d:\downloads".into(), r"F:\WORK".into()], ..Default::default() };
        assert!(Model::settle_in(&mut s, &homes));
        assert_eq!(s.pins, [r"C:\U\Desktop", r"D:\Downloads", r"F:\WORK"]);
        s.pins.remove(0);
        assert!(!Model::settle_in(&mut s, &homes) && s.pins.len() == 2);
    }
    #[test]
    fn one_list_can_be_narrowed_down() {
        let mut m = model();
        let items = m.dirs[r"F:\WORK\DEMO\SOURCE"].items.clone();
        m.tab_mut().found = Some(Found { kind: Kind::Flat, items, ..Found::new(1) });
        m.rebuild_all();
        assert_eq!(m.tab().rows.len(), 14);
        m.tab_mut().filter = "type:mov 1".into();
        m.rebuild_all();
        assert_eq!(m.tab().rows.len(), 6);
    }
    #[test]
    fn folders_keep_their_look() {
        let mut m = model();
        let here = m.tab().path.clone();
        m.tab_mut().grid = true;
        m.keep_shape();
        assert!(m.shape_of(&here.to_lowercase()).grid && !m.shape_of("C:\\").grid);
        m.tab_mut().grid = false;
        m.keep_shape();
        assert!(m.saved.shapes.is_empty());
    }
    #[test]
    fn no_key_does_two_things() {
        let mut seen = HashSet::new();
        assert!(KEYS.iter().all(|k| seen.insert((k.0, k.1 .0))));
        assert_eq!(command(C | S, VK_C.0), Some(Cmd::Paths));
    }
    #[test]
    fn choosing() {
        let mut m = model();
        m.select(0, false, false);
        m.select(2, false, true);
        assert_eq!(m.tab().sel.len(), 3);
        m.select(1, true, false);
        assert_eq!(m.tab().sel.len(), 2);
        // What is inside of a chosen folder is not copied twice.
        let i = m.tab().rows.iter().position(|r| r.e.name == "SOURCE").unwrap();
        m.select(i, false, false);
        m.select(i + 1, true, false);
        assert_eq!(m.chosen().len(), 1);
    }
    #[test]
    fn drops_go_into_folders() {
        let m = model();
        let at = |n: &str| m.tab().rows.iter().position(|r| r.e.name == n).unwrap();
        assert_eq!(m.target(&Hit::Row(0, at("RENDER"))).unwrap().1, r"F:\WORK\DEMO\RENDER");
        assert_eq!(m.target(&Hit::Row(0, at("music.wav"))).unwrap().1, r"F:\WORK\DEMO");
        assert_eq!(m.target(&Hit::Row(0, at("CAM A 3.MOV"))).unwrap().1, r"F:\WORK\DEMO\SOURCE");
        assert_eq!(m.target(&Hit::Fav(0)), None);
    }
    #[test]
    fn what_was_made_gets_selected() {
        let mut m = model();
        m.tab_mut().want = vec![r"f:\work\demo\render".into()];
        m.rebuild_all();
        assert_eq!(m.chosen()[0].name, "RENDER");
    }
    #[test]
    fn the_way_back_stays_in_the_path() {
        let mut m = model();
        let names = |m: &Model| m.ahead(m.tab()).into_iter().map(|c| c.0).collect::<Vec<_>>();
        m.tab_mut().walk(r"F:\WORK\DEMO\SOURCE");
        assert!(names(&m).is_empty());
        m.tab_mut().walk(r"f:\work");
        m.dirs.insert(r"f:\work".into(), m.dirs[r"F:\WORK"].clone());
        assert_eq!(names(&m), ["DEMO", "SOURCE"]);
        m.tab_mut().walk("");
        assert_eq!(names(&m).len(), 4);
        // On the same way it stays, elsewhere it starts anew.
        m.tab_mut().walk(r"F:\WORK\DEMO");
        assert_eq!(names(&m), ["SOURCE"]);
        m.dirs.get_mut(r"F:\WORK\DEMO").unwrap().items.retain(|e| e.name != "SOURCE");
        assert!(names(&m).is_empty());
        m.tab_mut().walk(r"F:\MUSIC");
        m.tab_mut().walk("F:\\");
        assert_eq!(names(&m), ["MUSIC"]);
    }
    #[test]
    fn some_new_folders_at_once() {
        let mut m = model();
        m.dialog = Some(Dialog::Folders { dir: r"F:\WORK\DEMO".into(), names: vec![], bad: vec![] });
        m.name_folder(0, "a");
        m.name_folder(1, " b ");
        let v = m.new_folders().unwrap();
        assert_eq!((v.0.as_str(), v.1), (r"F:\WORK\DEMO", vec!["a".to_string(), "b".into()]));
        // Twice the same, one that is there already, and no name at all.
        for s in ["A", "render", "x:y"] {
            m.name_folder(1, s);
            assert_eq!(m.new_folders(), None, "{s}");
        }
        m.name_folder(1, "");
        assert_eq!(m.new_folders().unwrap().1, ["a"]);
        let Some(Dialog::Folders { names, .. }) = &m.dialog else { panic!() };
        assert_eq!(names.len(), 2);
        m.name_folder(0, "");
        assert_eq!(m.new_folders(), None);
    }
    #[test]
    fn the_same_letter_goes_on() {
        let mut m = model();
        let mut go = |s: &str| {
            let i = m.jump(s)?.0;
            m.select(i, false, false);
            Some(m.tab().rows[i].e.name.clone())
        };
        assert_eq!(go("c").as_deref(), Some("CAM A 1.MOV"));
        assert_eq!(go("cc").as_deref(), Some("CAM A 2.MOV"));
        assert_eq!(go("cover 1").as_deref(), Some("cover 10.png"));
        assert_eq!(go("scr").as_deref(), Some("script final.md"));
        assert_eq!(go("p").as_deref(), Some("PROJECT"));
        assert_eq!(go("zz"), None);
        // In the middle of a name only if none begins so.
        assert_eq!(go("cut").as_deref(), Some("demo cut v3.mp4"));
        assert_eq!(m.jump("cc").unwrap().1, "c");
        assert_eq!(m.jump("CUT V").unwrap().1, "CUT V");
    }
    #[test]
    fn the_arrows_go_through_what_fits() {
        let mut m = model();
        m.find = "cover".into();
        let v = m.fitting();
        assert_eq!(v.len(), 2);
        let mut seen = vec![];
        for back in [false, false, false, true] {
            let i = m.fitting_next(back).unwrap();
            m.select(i, false, false);
            seen.push(i);
        }
        assert!(seen[0] != seen[1] && seen[2] == seen[0] && seen[3] == seen[1], "{seen:?}");
        assert_eq!(m.hits(0, "cover 9.png"), [(0, 5)]);
        m.find.clear();
        assert!(m.hits(0, "cover 9.png").is_empty() && m.fitting().is_empty());
        m.tab_mut().filter = "PNG cov".into();
        assert_eq!(m.hits(0, "cover 9.png"), [(8, 11), (0, 3)]);
        m.tab_mut().filter = "*.png".into();
        assert!(m.hits(0, "cover 9.png").is_empty());
    }
    #[test]
    fn the_focus_stays_near_what_was_deleted() {
        let mut m = model();
        let i = m.tab().rows.iter().position(|r| r.e.name == "CAM A 3.MOV").unwrap();
        m.select(i, false, false);
        m.dirs.get_mut(r"F:\WORK\DEMO\SOURCE").unwrap().items.retain(|e| e.name != "CAM A 3.MOV");
        m.rebuild_all();
        assert_eq!(m.tab().index(&m.tab().focus), Some(i));
        assert!(m.tab().sel.is_empty());
    }
    #[test]
    fn only_what_is_seen_is_painted() {
        let m = sample("files", Palette::new(true, smooth_core::color::rgb(0xc084fc), 0.6), 1400.0, 800.0);
        let (shown, aside) = (r"F:\WORK\DEMO", r"F:\WORK");
        let with = |p: &str, name: &str, folder: bool| {
            let mut d = m.dirs[p].clone();
            d.items.push(Rc::new(Entry { name: name.into(), path: join(p, name), folder, ..Default::default() }));
            d
        };
        assert!(m.nothing_new(shown, &m.dirs[shown].clone()) && m.nothing_new(aside, &m.dirs[aside].clone()));
        assert!(!m.nothing_new(shown, &with(shown, "x.txt", false)));
        // There is only the tree for this one.
        assert!(m.panes.iter().all(|p| p.tabs.iter().all(|t| t.path != aside)) == m.nothing_new(aside, &with(aside, "x.txt", false)));
        assert!(!m.nothing_new(aside, &with(aside, "NEW", true)) && !m.nothing_new(r"F:\ELSEWHERE", &Dir::default()));
    }
    #[test]
    fn what_changed_lately_comes_first() {
        let m = sample("files-recent", Palette::new(true, smooth_core::color::rgb(0xc084fc), 0.6), 1400.0, 800.0);
        let v: Vec<i64> = m.tab().rows.iter().map(|r| r.e.modified).collect();
        assert!(v.len() > 10 && v.is_sorted_by(|a, b| a >= b));
        assert!(m.tab().heads.len() > 1, "by days");
    }
    #[test]
    fn all_branches_close() {
        let mut m = model();
        assert!(m.branches() && m.tree.iter().any(|r| r.depth > 1));
        m.shut_tree();
        assert!(!m.branches() && m.tree.len() > 1 && m.tree.iter().all(|r| r.depth <= 1));
    }
    #[test]
    fn closed_folders_wait_below_the_tree() {
        let mut m = model();
        (m.w, m.h) = (1400.0, 900.0);
        m.saved.shut.clear();
        for p in [r"D:\A", r"D:\B", r"d:\a", ""] {
            m.note_shut(p);
        }
        assert_eq!(m.saved.shut, [r"d:\a", r"D:\B"]);
        // What is open again is not among them, but is not forgotten.
        m.panes[0].tabs[0].path = r"D:\b".into();
        assert_eq!(m.shut(), [r"d:\a"]);
        let at = |m: &Model, p| view::part_rect(m, p);
        let (t, s) = (at(&m, view::Part::Tree).unwrap(), at(&m, view::Part::Shut).unwrap());
        assert!(t.bottom() < s.y && (s.h / (t.h + s.h) - 0.25).abs() < 0.02, "{t:?} {s:?}");
        m.saved.shut_on = false;
        assert!(at(&m, view::Part::Shut).is_none() && at(&m, view::Part::Tree).unwrap().h > t.h + s.h);
    }
    #[test]
    fn parts_do_not_overlap() {
        let mut m = model();
        m.saved.dual = true;
        for w in [700.0, 1000.0, 1900.0, 3440.0] {
            m.w = w;
            let v: Vec<Rect> = view::PARTS[..6].iter().filter_map(|p| view::part_rect(&m, *p)).collect();
            for (i, a) in v.iter().enumerate() {
                assert!(a.x >= 0.0 && a.right() <= w + 0.5 && a.w > 0.0, "{w} {a:?}");
                for b in &v[i + 1..] {
                    assert!(a.right() <= b.x + 0.5 || b.right() <= a.x + 0.5 || a.bottom() <= b.y || b.bottom() <= a.y, "{w} {a:?} {b:?}");
                }
            }
        }
    }
}
