//! Everything the file manager waits for happens on other threads and comes back as a message.
use smooth_core::files::{is_root, join, name_of, Entry, Film};
use smooth_core::query::Query;
use smooth_core::treemap::Scan;
use smooth_platform::bulk::{self, Diff, Gauge, Plan, Reel};
use smooth_platform::disk::{self, Drive, Op, Outcome, Watch};
use smooth_platform::image::Pixels;
use smooth_platform::util::{hwnd, thread};
use smooth_platform::{apps, image};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::*;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::UI::Composition::*;

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub path: String,
    pub kind: String,
    /// Width×height, frames per second, how long, and so on.
    pub facts: Vec<String>,
    pub text: Option<String>,
}

pub enum Msg {
    Listed(String, std::result::Result<Vec<Entry>, String>),
    Letters(Vec<String>),
    Drive(Drive),
    Picture(String, Option<Pixels>),
    Info(Info),
    Weight(String, Option<u64>),
    /// What the pointer rests on. Of a folder the size comes later.
    Peek(u64, Box<super::card::Peek>),
    Peeked(u64, u64),
    Found(u64, Vec<Entry>, bool),
    Done(Op, Outcome),
    Changed(String),
    /// A typed path: the list it is for, and whether it is a folder. `None`: there is no such thing.
    Resolved(usize, String, Option<bool>),
    /// Films that were asked about, by their keys.
    Films(Vec<(String, Film)>),
    Frame(String, usize, Option<Pixels>),
    Planned(Plan),
    Compared(u64, std::result::Result<Diff, String>),
    /// Files that are the same, group by group.
    Twins(u64, Vec<Vec<Entry>>),
    /// How much was read, and how much there is to read.
    Progress(u64, u64, u64),
    Template(String, Vec<String>),
    /// How much was found so far, and then all of it.
    Counted(u64, (u64, u64)),
    Mapped(u64, Scan),
    Kit(Box<super::kit::News>),
    Media(String, std::result::Result<MediaSource, String>),
    /// The folder on the left, and the one that belongs beside it.
    Paired(String, String),
    /// Files taken out of an archive, and whether they are to be opened.
    Taken(std::result::Result<Vec<String>, String>, bool),
}
/// More files than this are not shown in one list.
pub const MOST: usize = 50_000;
/// So many files changed lately are enough.
const RECENT: usize = 500;

#[derive(Clone)]
pub struct Link {
    pub tx: Sender<Msg>,
    pub win: isize,
}
impl Link {
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        unsafe {
            let _ = PostMessageW(Some(hwnd(self.win)), crate::win::WAKE, WPARAM(0), LPARAM(0));
        }
    }
}

/// The film and the place in it that the pointer is over now.
type Frames = Arc<(Mutex<Option<(String, usize)>>, Condvar)>;
type Queue = Arc<(Mutex<Vec<(String, String)>>, Condvar)>;
pub struct Works {
    pub link: Link,
    pictures: Queue,
    ops: Sender<(Op, Arc<Gauge>)>,
    films: Sender<(String, String)>,
    frames: Frames,
    compare: Arc<AtomicU64>,
    pub watch: Arc<Watch>,
    search: Arc<AtomicU64>,
    weigh: Arc<AtomicU64>,
    peek: Arc<AtomicU64>,
    map: Arc<AtomicU64>,
    /// The tools: whether they are open, and what is looked for.
    pub kit: (Arc<AtomicU64>, Arc<AtomicU64>),
}

/// Longer side of a small picture and of the one in the preview, in pixels.
const SMALL: i32 = 320;
const LARGE: i32 = 1200;

fn picture(key: &str, path: &str) -> Option<Pixels> {
    match key.split_once(':')?.0 {
        "t" => apps::preview(path, SMALL),
        // As sharp as the screen, only for pictures.
        "b" => image::load(path, 2600).ok(),
        "v" => apps::preview(path, LARGE).or_else(|| image::load(path, LARGE as u32).ok()),
        _ if key.starts_with("i:big:") => apps::icon(path, 256),
        _ => apps::icon(path, 48),
    }
}

impl Works {
    pub fn new(link: Link) -> Result<Works> {
        let pictures: Queue = Default::default();
        for _ in 0..4 {
            let (q, link) = (pictures.clone(), link.clone());
            thread("pictures", move || loop {
                let (key, path) = {
                    let mut v = q.0.lock().unwrap();
                    loop {
                        // The last one asked for is the one being looked at.
                        match v.pop() {
                            Some(x) => break x,
                            None => v = q.1.wait(v).unwrap(),
                        }
                    }
                };
                let p = picture(&key, &path);
                link.send(Msg::Picture(key, p));
            });
        }
        let l = link.clone();
        let watch = Arc::new(Watch::new(move |p| l.send(Msg::Changed(p)))?);
        let (ops, rx) = std::sync::mpsc::channel::<(Op, Arc<Gauge>)>();
        let (l, w) = (link.clone(), watch.clone());
        // One after the other: two copies at once only slow each other down.
        let work = move || {
            let _ = unsafe { OleInitialize(None) };
            for (op, g) in rx {
                let alone = !matches!(op, Op::Copy(..) | Op::Put { cut: false, over: false, .. } | Op::Zip(..) | Op::Unpack(..) | Op::Images(..) | Op::NewFile(..) | Op::NewFolder(..) | Op::Tree(..));
                if alone {
                    w.hold(true);
                }
                // The computer must not fall asleep over it.
                let began = Instant::now();
                smooth_platform::power::stay_awake(true, false);
                let out = disk::run(&op, l.win, &g);
                smooth_platform::power::stay_awake(false, false);
                let what = match &op {
                    Op::Copy(..) | Op::Put { cut: false, .. } => Some(crate::win::Filed::Copied),
                    Op::Move(..) | Op::Put { cut: true, .. } => Some(crate::win::Filed::Moved),
                    Op::Zip(..) => Some(crate::win::Filed::Packed),
                    Op::Unpack(..) => Some(crate::win::Filed::Unpacked),
                    _ => None,
                };
                // Whoever has waited that long may be looking at something else by now.
                if let (Some(what), Some(one)) = (what.filter(|_| out.error.is_none() && !g.cancelled.load(Relaxed) && began.elapsed().as_secs() >= 4), out.made.first()) {
                    crate::win::filed(what, out.made.len(), one);
                }
                if alone {
                    w.hold(false);
                }
                l.send(Msg::Done(op, out));
            }
        };
        std::thread::Builder::new().name("operations".into()).spawn(work).map_err(|e| Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))?;
        let (films, rx) = std::sync::mpsc::channel::<(String, String)>();
        let l = link.clone();
        thread("films", move || {
            while let Ok(first) = rx.recv() {
                let (mut v, began, mut next) = (vec![], Instant::now(), Some(first));
                while let Some((key, path)) = next {
                    v.push((key, bulk::film(&path)));
                    next = if began.elapsed() < Duration::from_millis(200) { rx.try_recv().ok() } else { None };
                }
                l.send(Msg::Films(v));
            }
        });
        let frames = Frames::default();
        let (q, l) = (frames.clone(), link.clone());
        thread("frames", move || {
            let mut reel: Option<Reel> = None;
            let mut bad = String::new();
            loop {
                let (path, k) = {
                    let mut v = q.0.lock().unwrap();
                    loop {
                        if let Some(x) = v.take() {
                            break x;
                        }
                        if reel.is_some() {
                            // Lets go of the file, so that it can be renamed or deleted.
                            let (w, late) = q.1.wait_timeout(v, Duration::from_millis(500)).unwrap();
                            v = w;
                            if late.timed_out() && v.is_none() {
                                reel = None;
                            }
                        } else {
                            v = q.1.wait(v).unwrap();
                        }
                    }
                };
                if path == bad {
                    continue;
                }
                if reel.as_ref().is_none_or(|r| r.path != path) {
                    reel = if bulk::elsewhere(&path) { None } else { Reel::open(&path).ok() };
                }
                let p = reel.as_ref().and_then(|r| r.at((k as f32 + 0.5) / super::FRAMES as f32, 270).ok());
                if p.is_none() {
                    bad = path.clone();
                }
                l.send(Msg::Frame(path, k, p));
            }
        });
        Ok(Works {
            link,
            pictures,
            films,
            frames,
            compare: Default::default(),
            ops,
            watch,
            search: Default::default(),
            weigh: Default::default(),
            peek: Default::default(),
            map: Default::default(),
            kit: Default::default(),
        })
    }
    pub fn list(&self, dir: String) {
        let link = self.link.clone();
        thread("list", move || {
            let r = disk::list(&dir);
            link.send(Msg::Listed(dir, r));
        });
    }
    pub fn drives(&self) {
        let link = self.link.clone();
        thread("drives", move || {
            let all = disk::letters();
            link.send(Msg::Letters(all.clone()));
            // One that does not answer must not keep the others waiting.
            for d in all {
                let link = link.clone();
                thread("drive", move || link.send(Msg::Drive(disk::drive(&d))));
            }
        });
    }
    pub fn pictures(&self, all: Vec<(String, String)>) -> Vec<String> {
        let mut v = self.pictures.0.lock().unwrap();
        v.extend(all.into_iter().rev());
        // What was scrolled past long ago is not worth the wait. It is asked for again when it is seen.
        let extra = v.len().saturating_sub(300);
        let dropped = v.drain(..extra).map(|x| x.0).collect();
        self.pictures.1.notify_all();
        dropped
    }
    pub fn info(&self, e: &Entry) {
        let (link, e) = (self.link.clone(), e.clone());
        thread("info", move || {
            let mut i = Info { path: e.path.clone(), ..Default::default() };
            if !e.folder {
                for (n, (_, t)) in disk::details(&e.path).into_iter().enumerate() {
                    if n == 0 {
                        i.kind = t;
                    } else {
                        i.facts.push(t);
                    }
                }
                if super::is_text(&e.name) {
                    i.text = disk::beginning(&e.path, 64 << 10);
                }
            }
            link.send(Msg::Info(i));
        });
    }
    pub fn op(&self, op: Op, g: Arc<Gauge>) {
        let _ = self.ops.send((op, g));
    }
    pub fn films(&self, v: Vec<(String, String)>) {
        v.into_iter().for_each(|x| {
            let _ = self.films.send(x);
        });
    }
    pub fn frame(&self, path: String, k: usize) {
        *self.frames.0.lock().unwrap() = Some((path, k));
        self.frames.1.notify_one();
    }
    /// Looks for names that are taken before anything is copied.
    pub fn plan(&self, from: Vec<String>, dir: String, cut: bool) {
        let link = self.link.clone();
        thread("plan", move || link.send(Msg::Planned(bulk::plan(&from, &dir, cut))));
    }
    pub fn compare(&self, a: String, b: String) -> u64 {
        let me = self.compare.fetch_add(1, Relaxed) + 1;
        let (link, now) = (self.link.clone(), self.compare.clone());
        thread("compare", move || {
            // Hidden files count, too: one of these may be a backup.
            let r = bulk::compare(&a, &b, true, &|| now.load(Relaxed) != me);
            link.send(Msg::Compared(me, r));
        });
        me
    }
    pub fn stop_compare(&self) {
        self.compare.fetch_add(1, Relaxed);
    }
    pub fn twins(&self, root: String) -> u64 {
        let me = self.search.fetch_add(1, Relaxed) + 1;
        let (link, now) = (self.link.clone(), self.search.clone());
        thread("twins", move || {
            if let Some(v) = bulk::twins(&root, &|| now.load(Relaxed) != me, &mut |a, b| link.send(Msg::Progress(me, a, b))) {
                link.send(Msg::Twins(me, v));
            }
        });
        me
    }
    pub fn biggest(&self, root: String) -> u64 {
        let me = self.search.fetch_add(1, Relaxed) + 1;
        let (link, now) = (self.link.clone(), self.search.clone());
        thread("biggest", move || {
            if let Some(v) = bulk::biggest(&root, 200, &|| now.load(Relaxed) != me) {
                link.send(Msg::Found(me, v, true));
            }
        });
        me
    }
    /// What was changed on these disks since then, each disk on a thread of its own.
    pub fn recent(&self, roots: Vec<String>, since: i64) -> u64 {
        let me = self.search.fetch_add(1, Relaxed) + 1;
        let left = Arc::new(AtomicU64::new(roots.len() as u64));
        if roots.is_empty() {
            self.link.send(Msg::Found(me, vec![], true));
        }
        for root in roots {
            let (link, now, left) = (self.link.clone(), self.search.clone(), left.clone());
            thread("recent", move || {
                let mut found = vec![];
                // A disk full of what programs write does not push out what is on the others.
                let newest = |v: &mut Vec<Entry>| {
                    v.sort_by_key(|e| std::cmp::Reverse(e.modified));
                    v.truncate(RECENT);
                };
                bulk::recent(&root, since, &|| now.load(Relaxed) != me, &mut |e| {
                    found.push(e);
                    if found.len() > RECENT * 8 {
                        newest(&mut found);
                    }
                });
                newest(&mut found);
                let last = left.fetch_sub(1, Relaxed) == 1;
                if now.load(Relaxed) == me {
                    link.send(Msg::Found(me, found, last));
                }
            });
        }
        me
    }
    /// What takes up the space in a folder.
    pub fn map(&self, dir: String) -> u64 {
        let me = self.map.fetch_add(1, Relaxed) + 1;
        let (link, now) = (self.link.clone(), self.map.clone());
        let run = move || {
            let start = Instant::now();
            let (told, sum, files) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
            let tell = || {
                let (now, was) = (start.elapsed().as_millis() as u64, told.load(Relaxed));
                if now > was + 120 && told.compare_exchange(was, now, Relaxed, Relaxed).is_ok() {
                    link.send(Msg::Counted(me, (sum.load(Relaxed), files.load(Relaxed))));
                }
            };
            let all = disk::map(&dir, &|| now.load(Relaxed) != me, &sum, &files, &tell);
            if let Some(n) = all {
                link.send(Msg::Mapped(me, n));
            }
        };
        // Folders in folders in folders need room.
        let _ = std::thread::Builder::new().name("map".into()).stack_size(8 << 20).spawn(run);
        me
    }
    pub fn stop_map(&self) {
        self.map.fetch_add(1, Relaxed);
    }
    pub fn template(&self, dir: String) {
        let link = self.link.clone();
        thread("template", move || {
            let v = bulk::tree(&dir, 200);
            link.send(Msg::Template(smooth_core::files::name_of(&dir).into(), v));
        });
    }
    /// What to tell about a file or a folder. Only the last one asked for is told about.
    pub fn peek(&self, path: String, hidden: bool) {
        let me = self.peek.fetch_add(1, Relaxed) + 1;
        let (link, now) = (self.link.clone(), self.peek.clone());
        thread("peek", move || {
            let p = super::card::peek(&path, hidden);
            let folder = p.e.folder && !is_root(&path);
            if now.load(Relaxed) != me {
                return;
            }
            link.send(Msg::Peek(me, Box::new(p)));
            if let Some(w) = folder.then(|| disk::weight(&path, &|| now.load(Relaxed) != me)).flatten() {
                link.send(Msg::Peeked(me, w));
            }
        });
    }
    pub fn stop_peek(&self) {
        self.peek.fetch_add(1, Relaxed);
    }
    pub fn peeking(&self, token: u64) -> bool {
        self.peek.load(Relaxed) == token
    }
    pub fn weigh(&self, dirs: Vec<String>) {
        let (link, now) = (self.link.clone(), self.weigh.clone());
        let me = now.load(Relaxed);
        thread("weigh", move || {
            for d in dirs {
                let w = disk::weight(&d, &|| now.load(Relaxed) != me);
                link.send(Msg::Weight(d, w));
            }
        });
    }
    pub fn stop_weighing(&self) {
        self.weigh.fetch_add(1, Relaxed);
    }
    pub fn pair(&self, here: String, there: String) {
        let link = self.link.clone();
        thread("pair", move || {
            if std::path::Path::new(&there).is_dir() {
                link.send(Msg::Paired(here, there));
            }
        });
    }
    /// Files in an archive have to come out of it before a program can have them.
    pub fn take(&self, from: Vec<String>, open: bool) {
        let link = self.link.clone();
        thread("take", move || {
            let _ = unsafe { OleInitialize(None) };
            static N: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join("Shelly Files").join(format!("{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
            let r = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| {
                let dir = dir.to_string_lossy().into_owned();
                let to = from.iter().map(|p| join(&dir, name_of(p))).collect();
                match disk::run(&Op::Copy(from, dir), link.win, &Default::default()).error {
                    None => Ok(to),
                    Some(e) => Err(e),
                }
            });
            link.send(Msg::Taken(r, open));
        });
    }
    /// Everything below a folder that fits; with nothing to look for all files, but no folders.
    /// The number says which answers belong to it.
    pub fn search(&self, root: String, what: String, hidden: bool) -> u64 {
        let me = self.search.fetch_add(1, Relaxed) + 1;
        let (link, now) = (self.link.clone(), self.search.clone());
        thread("search", move || {
            let (q, day) = (Query::parse(&what), smooth_platform::util::local_now());
            let (mut left, mut found, mut told, mut n) = (vec![root], vec![], Instant::now(), 0);
            // Depth first keeps the list of what is left short.
            while let Some(d) = left.pop() {
                for e in disk::list(&d).unwrap_or_default() {
                    if e.hidden && !hidden {
                        continue;
                    }
                    if e.folder {
                        left.push(e.path.clone());
                    }
                    if if q.is_empty() { !e.folder } else { q.fits(&e, day) } {
                        found.push(e);
                        n += 1;
                    }
                }
                if now.load(Relaxed) != me {
                    return;
                }
                if n >= MOST {
                    break;
                }
                if !found.is_empty() && told.elapsed() > Duration::from_millis(150) {
                    link.send(Msg::Found(me, std::mem::take(&mut found), false));
                    told = Instant::now();
                }
            }
            link.send(Msg::Found(me, found, true));
        });
        me
    }
    pub fn stop_search(&self) {
        self.search.fetch_add(1, Relaxed);
    }
    pub fn resolve(&self, pane: usize, path: String) {
        let link = self.link.clone();
        thread("resolve", move || {
            let m = std::fs::metadata(&path).ok().map(|m| m.is_dir()).or_else(|| super::packed(&path).then(|| disk::list(&path).is_ok()).filter(|x| *x));
            let m = if path.is_empty() || is_root(&path) { Some(m.unwrap_or(path.is_empty())).filter(|x| *x) } else { m };
            link.send(Msg::Resolved(pane, path, m));
        });
    }
    pub fn media(&self, path: String) {
        let link = self.link.clone();
        thread("media", move || {
            let open = || {
                let f = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(&path))?.join()?;
                MediaSource::CreateFromStorageFile(&f)
            };
            let r = open().map_err(|e| e.message());
            link.send(Msg::Media(path, r));
        });
    }
}

/// A film or a sound in the preview.
pub struct Player {
    pub path: String,
    mp: MediaPlayer,
    pub visual: SpriteVisual,
    _surface: MediaPlayerSurface,
}
impl Player {
    pub fn new(c: &Compositor, path: &str, src: &MediaSource) -> Result<Player> {
        let mp = MediaPlayer::new()?;
        // The keys of the keyboard belong to the music, not to a file that is looked at.
        mp.CommandManager()?.SetIsEnabled(false)?;
        mp.SetSource(src)?;
        let surface = mp.GetSurface(c)?;
        let brush = c.CreateSurfaceBrush()?;
        brush.SetSurface(&surface.CompositionSurface()?)?;
        brush.SetStretch(CompositionStretch::Uniform)?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        mp.Play()?;
        Ok(Player { path: path.into(), mp, visual, _surface: surface })
    }
    pub fn size(&self, w: f32, h: f32, far: Option<(f32, f32)>) {
        let (mut sw, mut sh) = far.unwrap_or((w, h));
        if let Ok(p) = self.mp.PlaybackSession() {
            let (vw, vh) = (p.NaturalVideoWidth().unwrap_or(0) as f32, p.NaturalVideoHeight().unwrap_or(0) as f32);
            if vw > 0.0 && vh > 0.0 {
                let k = (sw / vw).min(sh / vh);
                (sw, sh) = ((vw * k).round(), (vh * k).round());
            }
        }
        let _ = self.mp.SetSurfaceSize(windows::Foundation::Size { Width: sw.max(2.0), Height: sh.max(2.0) });
        let _ = self.visual.SetSize(windows_numerics::Vector2 { X: w, Y: h });
    }
    pub fn playing(&self) -> bool {
        self.mp.PlaybackSession().and_then(|s| s.PlaybackState()).is_ok_and(|s| s == MediaPlaybackState::Playing || s == MediaPlaybackState::Opening || s == MediaPlaybackState::Buffering)
    }
    /// How loud, how fast, and whether it begins anew at the end.
    pub fn set(&self, loud: f32, mute: bool, again: bool, pace: f32) {
        // The ear hears steps, not sums.
        let _ = self.mp.SetVolume((loud * loud) as f64);
        let _ = self.mp.SetIsMuted(mute);
        let _ = self.mp.SetIsLoopingEnabled(again);
        if let Ok(s) = self.mp.PlaybackSession() {
            if s.PlaybackRate().is_ok_and(|r| (r - pace as f64).abs() > 0.01) {
                let _ = s.SetPlaybackRate(pace as f64);
            }
        }
    }
    /// One frame further or back; it stands still then.
    pub fn frame(&self, on: bool) {
        let _ = self.mp.Pause();
        let _ = if on { self.mp.StepForwardOneFrame() } else { self.mp.StepBackwardOneFrame() };
    }
    pub fn skip(&self, by: f32) {
        let (at, len) = self.time();
        if len > 0.0 {
            self.seek((at + by) / len);
        }
    }
    pub fn toggle(&self) {
        let _ = if self.playing() { self.mp.Pause() } else { self.mp.Play() };
    }
    /// Where it is and how long it is, in seconds.
    pub fn time(&self) -> (f32, f32) {
        let s = |t: Result<windows::Foundation::TimeSpan>| t.map_or(0.0, |t| t.Duration as f32 / 1e7);
        self.mp.PlaybackSession().map_or((0.0, 0.0), |p| (s(p.Position()), s(p.NaturalDuration())))
    }
    pub fn seek(&self, part: f32) {
        let to = (self.time().1 * part.clamp(0.0, 1.0)) as f64 * 1e7;
        if let Ok(s) = self.mp.PlaybackSession() {
            let _ = s.SetPosition(windows::Foundation::TimeSpan { Duration: to as i64 });
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        // Lets go of the file, so that it can be renamed or deleted.
        let _ = self.mp.Close();
    }
}
