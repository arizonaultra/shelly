//! What the tools for the whole computer do when they are used.
use super::super::kit::{lay, Deed, Key, Kit, News, Page, Remains};
use super::*;
use smooth_core::removal::Remove;
use smooth_platform::care::{self, Junk};
use smooth_platform::{apps, index, traces};
use std::sync::atomic::AtomicU64;

impl App {
    fn kit(&mut self) -> Option<&mut Kit> {
        match &mut self.m.dialog {
            Some(Dialog::Kit(k)) => Some(k),
            _ => None,
        }
    }
    pub(super) fn open_kit(&mut self, page: Page, held: Vec<String>) {
        let dir = self.m.tab().path.clone();
        let registry = self.m.saved.registry;
        self.dialog(Some(Dialog::Kit(Box::new(Kit { held, registry, ..Kit::new(page, dir) }))));
        self.kit_page(page);
    }
    fn kitted(&mut self) {
        let (w, h) = (self.m.w, self.m.h);
        if let Some(k) = self.kit() {
            k.clamp(w, h);
        }
        self.touch(Part::Over);
    }
    fn kit_page(&mut self, p: Page) {
        self.m.edit = None;
        let works = self.works.kit();
        let Some(k) = self.kit() else { return };
        (k.page, k.pick, k.sure) = (p, None, None);
        k.list.put(0.0);
        match p {
            Page::Find if k.finder.is_none() => k.finder = Some(index::start(works.names())),
            Page::Sweep if k.heaps.iter().all(|h| h.1.is_none()) => works.heaps(k.dir.clone()),
            Page::Start if k.starters.is_none() => works.go(|_| News::Starters(care::starters())),
            Page::Programs if k.programs.is_none() => works.go(|_| News::Programs(apps::programs())),
            Page::Disks if k.disks.is_none() => works.go(|_| News::Disks(care::drives())),
            Page::Held if k.holders.is_none() => {
                let v = k.held.clone();
                works.go(move |stop| News::Held(care::holders(&v, stop)));
            }
            _ => {}
        }
        if let Some(s) = k.field().cloned() {
            self.begin(Field::Kit, &s);
        }
        self.kitted();
    }
    /// Something was typed there.
    pub(super) fn kit_typed(&mut self, s: String) {
        let Some(k) = self.kit() else { return };
        (k.pick, k.sure) = (None, None);
        k.list.put(0.0);
        if k.page == Page::Find {
            k.words = s;
            self.kit_find();
        } else {
            k.name = s;
        }
        self.kitted();
    }
    fn kit_find(&mut self) {
        let works = self.works.kit();
        let Some(k) = self.kit() else { return };
        k.asked = Some(Instant::now());
        if k.words.trim().is_empty() {
            works.no_hits();
            (k.hits, k.all) = (vec![], 0);
        } else if let Some(f) = &k.finder {
            works.find(f.0.clone(), k.words.clone());
        }
    }
    pub(super) fn kit_news(&mut self, n: News) {
        let works = self.works.kit();
        let current = works.current();
        let Some(k) = self.kit() else { return };
        let mut again = false;
        match n {
            News::Names => {
                let busy = k.finder.as_ref().is_some_and(|f| f.0.busy.load(Relaxed));
                // While the disks are read for the first time there is more to be found every second.
                again = !k.words.trim().is_empty() && (!busy || k.asked.is_none_or(|t| t.elapsed().as_millis() > 1200));
                if k.page != Page::Find {
                    return;
                }
            }
            News::Hits(token, v, all) => {
                if token != current {
                    return;
                }
                let picked = k.pick.and_then(|n| k.hits.get(n)).map(|e| e.path.clone());
                k.hits = v.into_iter().map(Rc::new).collect();
                k.pick = picked.and_then(|p| k.hits.iter().position(|e| e.path == p));
                k.all = all;
            }
            News::Heap(j, h) => {
                if let Some(x) = k.heaps.iter_mut().find(|x| x.0 == j) {
                    x.1 = Some(h);
                }
            }
            News::Swept(n) => {
                k.freed += n;
                k.sweeping = false;
                // To the bin with these only now: it may have been emptied just before.
                let old = k.heaps.iter().find(|h| h.0 == Junk::Downloads && h.2).and_then(|h| h.1.clone());
                k.heaps.iter_mut().for_each(|h| h.1 = None);
                works.heaps(k.dir.clone());
                let v: Vec<String> = old.map(|h| h.paths.iter().map(|p| p.to_string_lossy().into_owned()).collect()).unwrap_or_default();
                if !v.is_empty() {
                    self.op(Op::Delete(v, false));
                }
            }
            News::Starters(v) => k.starters = Some(v),
            News::Allowed(s, on, r) => {
                let failed = r.err();
                if let Some(x) = k.starters.iter_mut().flatten().find(|x| x.key == s.key && x.from == s.from) {
                    x.on = if failed.is_some() { !on } else { on };
                }
                if let Some(e) = failed {
                    self.say(if e.is_empty() { t("Windows did not allow it", "Windows не разрешила").to_string() } else { e });
                }
            }
            News::Programs(v) => k.programs = Some(v),
            News::Left(key, v) => {
                if k.going.as_ref() != Some(&key) {
                    return;
                }
                k.going = None;
                let program = k.programs.iter().flatten().find(|p| p.entry.key == key).cloned();
                if let (Some(v), Some(program)) = (v, program) {
                    if k.registry {
                        works.traces(program.clone());
                    }
                    k.remains = Some(Remains { program, busy: k.registry, list: v.into_iter().map(|(p, n)| (p, n, false)).collect(), ..Default::default() });
                    k.page = Page::Programs;
                    k.list.put(0.0);
                    k.pick = None;
                    self.m.edit = None;
                }
                works.go(|_| News::Programs(apps::programs()));
            }
            News::Traces(key, v) => {
                if let Some(r) = k.remains.as_mut().filter(|r| r.program.entry.key == key) {
                    r.busy = false;
                    r.traces = if k.registry { v.into_iter().map(|x| (x, false)).collect() } else { vec![] };
                }
            }
            News::Untraced(x) => {
                let Some(r) = &mut k.remains else { return };
                let asked = r.ticked().len();
                r.busy = false;
                r.traces.retain(|x| x.0.there());
                let left = r.ticked().len();
                r.copy = x.as_ref().ok().filter(|_| left < asked).cloned().or(r.copy.take());
                let s = match x {
                    Err(e) => format!("{} {e}", t("No copy could be made, so nothing was removed.", "Не вышло сделать копию, поэтому ничего не удалено.")),
                    Ok(_) if left > 0 => format!("{} {left}", t("Windows did not let go of:", "Windows не дала удалить записей:")),
                    Ok(_) => String::new(),
                };
                if !s.is_empty() {
                    self.say(s.trim().to_string());
                }
            }
            News::Disks(v) => k.disks = Some(v),
            News::Speed(l, r) => {
                k.testing = None;
                k.speeds.insert(l, r.ok());
            }
            News::Held(v) => k.holders = Some(v),
        }
        if again {
            self.kit_find();
        }
        // Numbers that run are not to be blurred.
        self.hot[6] |= self.kit().is_some_and(|k| k.page == Page::Find);
        self.kitted();
    }
    pub(super) fn kit_hit(&mut self, key: Key, double: bool) {
        let works = self.works.kit();
        let Some(k) = self.kit() else { return };
        let sure = k.sure.take() == Some(key);
        match key {
            Key::Page(p) => return self.kit_page(p),
            Key::Row(n) if double && k.page == Page::Find => {
                k.pick = Some(n);
                return self.kit_enter();
            }
            // In lists with boxes the whole line is the box.
            Key::Row(n) if k.page == Page::Sweep || k.remains.is_some() && k.page == Page::Programs => return self.kit_tick(n),
            Key::Row(n) => k.pick = Some(n),
            Key::Tick(n) => return self.kit_tick(n),
            Key::Back => {
                k.remains = None;
                return self.kit_page(Page::Programs);
            }
            Key::Again => {
                match k.page {
                    Page::Sweep if !k.sweeping => {
                        k.heaps.iter_mut().for_each(|h| h.1 = None);
                        k.freed = 0;
                    }
                    Page::Start => k.starters = None,
                    Page::Programs if k.remains.is_none() && k.going.is_none() => k.programs = None,
                    Page::Disks if k.testing.is_none() => k.disks = None,
                    Page::Held => k.holders = None,
                    _ => {}
                }
                let p = k.page;
                return self.kit_page(p);
            }
            Key::Go if !k.able() => {}
            Key::Go if k.page == Page::Sweep => {
                if !sure {
                    k.sure = Some(key);
                } else {
                    k.sweeping = true;
                    k.freed = 0;
                    works.sweep(k.heaps.iter().filter(|h| h.2).map(|h| h.0).collect(), k.dir.clone());
                }
            }
            Key::Registry => {
                k.registry ^= true;
                let on = k.registry;
                if let Some(r) = &mut k.remains {
                    r.traces.clear();
                    r.busy = on;
                    if on {
                        works.traces(r.program.clone());
                    }
                }
                self.m.saved.registry = on;
                self.save();
            }
            Key::Copy => {
                if let Some(p) = k.remains.as_ref().and_then(|r| r.copy.as_ref()) {
                    util::reveal(&p.to_string_lossy());
                }
            }
            // What leaves the registry does not go to the bin.
            Key::Go if !sure && k.remains.as_ref().is_some_and(|r| r.traces.iter().any(|x| x.1)) => k.sure = Some(key),
            Key::Go => {
                if let Some(r) = k.remains.as_mut().filter(|r| r.traces.iter().any(|x| x.1)) {
                    r.busy = true;
                    let (v, name) = (r.ticked(), r.program.entry.name.clone());
                    works.go(move |_| News::Untraced(traces::remove(&v, &name)));
                }
                let v: Vec<String> = k.remains.iter().flat_map(|r| r.list.iter().filter(|x| x.2).map(|x| x.0.clone())).collect();
                if !v.is_empty() {
                    self.op(Op::Delete(v, false));
                }
            }
            Key::Do(n, d) => return self.kit_do(n, d, sure),
        }
        self.kitted();
    }
    fn kit_tick(&mut self, n: usize) {
        let works = self.works.kit();
        let Some(k) = self.kit() else { return };
        match k.page {
            Page::Sweep => {
                if let Some(h) = k.heaps.get_mut(n) {
                    h.2 ^= true;
                }
            }
            Page::Programs => {
                if let Some(r) = k.remains.as_mut().filter(|r| !r.busy) {
                    let folders = r.list.len();
                    if let Some(x) = r.list.get_mut(n) {
                        x.2 ^= true;
                    } else if let Some(x) = r.traces.get_mut(n - folders) {
                        x.1 ^= true;
                    }
                }
            }
            Page::Start => {
                if let Some(s) = k.starters.as_mut().and_then(|v| v.get_mut(n)) {
                    s.on ^= true;
                    let (s, on) = (s.clone(), s.on);
                    works.go(move |_| {
                        let r = care::allow(&s, on);
                        News::Allowed(s, on, r)
                    });
                }
            }
            _ => {}
        }
        self.kitted();
    }
    fn kit_do(&mut self, n: usize, d: Deed, sure: bool) {
        let works = self.works.kit();
        let Some(k) = self.kit() else { return };
        let key = Key::Do(n, d);
        match d {
            Deed::Show => {
                let p = match &k.remains {
                    Some(r) if k.page == Page::Programs => r.list.get(n).map(|x| x.0.clone()),
                    _ => k.heaps.get(n).and_then(|h| h.1.as_ref()?.paths.first()).map(|p| p.to_string_lossy().into_owned()),
                };
                if let Some(p) = p {
                    // What was found stays where it is, in this window.
                    if self.m.saved.single {
                        self.new_tab(self.m.active, &parent(&p));
                        self.say(t("The folder is open in a new tab", "Папка открыта в новой вкладке"));
                    } else {
                        new_window(&parent(&p));
                    }
                }
            }
            Deed::Remove => {
                let Some(p) = k.fitting().get(n).map(|p| (*p).clone()) else { return };
                if !sure {
                    k.sure = Some(key);
                } else {
                    k.going = Some(p.entry.key.clone());
                    works.remove(p);
                }
            }
            Deed::Speed => {
                let Some(l) = k.disks.as_ref().and_then(|v| v.get(n)?.letters.first().cloned()) else { return };
                k.testing = Some((l.clone(), works.speed(l)));
            }
            Deed::Close | Deed::End => {
                let Some(h) = k.holders.as_ref().and_then(|v| v.get(n).cloned()) else { return };
                if d == Deed::End && !sure {
                    k.sure = Some(key);
                } else {
                    let done = if d == Deed::End { smooth_platform::wins::end_task(h.pid) } else { care::ask_to_close(h.pid) };
                    let v = k.held.clone();
                    works.go(move |stop| {
                        std::thread::sleep(Duration::from_millis(900));
                        News::Held(care::holders(&v, stop))
                    });
                    if !done {
                        self.say(if d == Deed::End {
                            t("Windows did not allow it", "Windows не разрешила")
                        } else {
                            t("It has no window to close. It can only be ended", "У неё нет окна, можно только завершить")
                        });
                    }
                }
            }
        }
        self.kitted();
    }
    /// Enter: the chosen file, or the first one, in its folder.
    pub(super) fn kit_enter(&mut self) {
        let Some(k) = self.kit() else { return };
        if k.page == Page::Find {
            if let Some(p) = k.hits.get(k.pick.unwrap_or(0)).map(|e| e.path.clone()) {
                self.reveal(p);
            }
        }
    }
    /// `true` when the key was for the tools.
    pub(super) fn kit_key(&mut self, key: VIRTUAL_KEY) -> bool {
        let (w, h) = (self.m.w, self.m.h);
        let Some(k) = self.kit() else { return false };
        let (n, tall) = (k.count(), k.tall());
        let l = lay(w, h, k).list;
        let page = (l.h / tall) as isize - 1;
        let by = match key {
            VK_UP => -1,
            VK_DOWN => 1,
            VK_PRIOR => -page,
            VK_NEXT => page,
            VK_F5 => {
                self.kit_hit(Key::Again, false);
                return true;
            }
            VK_SPACE if self.m.edit.is_none() => {
                if let Some(n) = self.kit().and_then(|k| k.pick) {
                    self.kit_tick(n);
                }
                return true;
            }
            _ => return false,
        };
        if n > 0 {
            let at = k.pick.map_or(if by > 0 { 0 } else { n as isize - 1 }, |p| (p as isize + by).clamp(0, n as isize - 1));
            k.pick = Some(at as usize);
            k.sure = None;
            let y = at as f32 * tall;
            k.list.to = k.list.to.min(y).max(y + tall - l.h);
            if !self.moving() {
                self.stepped = Instant::now();
            }
        }
        self.kitted();
        true
    }
    pub(super) fn kit_wheel(&mut self, by: i32) {
        let Some(k) = self.kit() else { return };
        k.list.to -= by as f32 / 120.0 * 92.0;
        if !self.moving() {
            self.stepped = Instant::now();
        }
        self.kitted();
    }
    pub(super) fn kit_menu(&mut self, x: f32, y: f32) {
        let Some(Hit::Kit(Key::Row(n))) = self.hit(x, y) else { return };
        let Some(k) = self.kit().filter(|k| k.page == Page::Find) else { return };
        let Some(e) = k.hits.get(n).cloned() else { return };
        k.pick = Some(n);
        self.kitted();
        let line = |s: &str, a: Act| (Line::new(s), a);
        let p = e.path.clone();
        let mut v = vec![(Line { main: true, ..Line::new(t("Show in its folder", "Показать в папке")) }, Act::Reveal(p.clone()))];
        v.push(if e.folder { line(self.apart_line(), Act::Window(p.clone())) } else { line(t("Open", "Открыть"), Act::Run(p.clone())) });
        v.push(line(t("Copy the path", "Копировать путь"), Act::CopyPath(p.clone())));
        v.push((Line::new(""), Act::None));
        v.push(line(t("Properties", "Свойства"), Act::Properties(p)));
        self.menu(v, About::Nothing);
    }
    /// Files went to the bin while the tools are open.
    pub(super) fn kit_done(&mut self) {
        let works = self.works.kit();
        let Some(k) = self.kit() else { return };
        if let Some(r) = &mut k.remains {
            r.list.retain(|x| std::fs::symlink_metadata(&x.0).is_ok());
        }
        if k.page == Page::Sweep && !k.sweeping {
            works.heaps(k.dir.clone());
        }
        self.kitted();
    }
}

/// The threads behind the tools. All of them end with the sheet.
pub(super) struct Threads {
    link: Link,
    now: Arc<AtomicU64>,
    find: Arc<AtomicU64>,
}
impl Works {
    pub(super) fn kit(&self) -> Threads {
        Threads { link: self.link.clone(), now: self.kit.0.clone(), find: self.kit.1.clone() }
    }
    pub(super) fn stop_kit(&self) {
        self.kit.0.fetch_add(1, Relaxed);
        self.kit.1.fetch_add(1, Relaxed);
    }
}
type Stops = Box<dyn Fn() -> bool + Send + Sync>;
impl Threads {
    fn stop(&self) -> Stops {
        let (now, me) = (self.now.clone(), self.now.load(Relaxed));
        Box::new(move || now.load(Relaxed) != me)
    }
    fn send(&self) -> impl Fn(News) + Send + 'static {
        let (link, stop) = (self.link.clone(), self.stop());
        move |n| {
            if !stop() {
                link.send(Msg::Kit(Box::new(n)));
            }
        }
    }
    fn go(&self, f: impl FnOnce(&(dyn Fn() -> bool + Sync)) -> News + Send + 'static) {
        let (send, stop) = (self.send(), self.stop());
        util::thread("tools", move || send(f(&*stop)));
    }
    fn names(&self) -> impl Fn() + Send + Sync + 'static {
        let (link, stop) = (self.link.clone(), self.stop());
        move || {
            if !stop() {
                link.send(Msg::Kit(Box::new(News::Names)));
            }
        }
    }
    fn current(&self) -> u64 {
        self.find.load(Relaxed)
    }
    fn no_hits(&self) {
        self.find.fetch_add(1, Relaxed);
    }
    fn find(&self, f: Arc<index::Finder>, what: String) {
        let me = self.find.fetch_add(1, Relaxed) + 1;
        let (send, now) = (self.send(), self.find.clone());
        util::thread("find", move || {
            let (v, all) = {
                let names = f.names.read().unwrap();
                let (v, all) = names.find(&what, 300, &|| now.load(Relaxed) != me);
                (v.into_iter().map(|i| names.path(i)).collect::<Vec<_>>(), all)
            };
            // What went away since the disks were read is left out.
            let v = v.into_iter().take_while(|_| now.load(Relaxed) == me).filter_map(|p| disk::entry(&p)).collect();
            if now.load(Relaxed) == me {
                send(News::Hits(me, v, all));
            }
        });
    }
    fn heaps(&self, dir: String) {
        for j in care::JUNK {
            let dir = dir.clone();
            self.go(move |stop| News::Heap(j, care::look(j, &dir, stop)));
        }
    }
    fn sweep(&self, v: Vec<Junk>, dir: String) {
        self.go(move |stop| News::Swept(v.into_iter().map(|j| care::sweep(j, &dir, stop)).sum()));
    }
    fn speed(&self, l: String) -> Arc<AtomicU64> {
        let part = Arc::new(AtomicU64::new(0));
        let (p, tell, done) = (part.clone(), self.names(), Arc::new(AtomicBool::new(false)));
        let d = done.clone();
        util::thread("part", move || {
            while !d.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
                tell();
            }
        });
        self.go(move |stop| {
            let r = care::speed(&l, stop, &p);
            done.store(true, Relaxed);
            News::Speed(l, r)
        });
        part
    }
    fn traces(&self, p: apps::Program) {
        self.go(move |_| {
            let others: Vec<_> = apps::programs().into_iter().filter(|o| o.entry.key != p.entry.key).collect();
            News::Traces(p.entry.key.clone(), traces::find(&p, &others))
        });
    }
    fn remove(&self, p: apps::Program) {
        self.go(move |stop| {
            let e = &p.entry;
            if smooth_platform::util::trial() {
                return News::Left(e.key.clone(), None);
            }
            if !matches!(apps::uninstall(&Remove::Entry(e.clone())), Ok(true)) {
                return News::Left(e.key.clone(), None);
            }
            // It asks its own questions and takes its time.
            for _ in 0..900 {
                if !apps::listed(e) {
                    let others: Vec<_> = apps::programs().into_iter().map(|p| p.entry).collect();
                    // The last files often go a moment later.
                    std::thread::sleep(Duration::from_millis(1500));
                    return News::Left(e.key.clone(), Some(care::leftovers(e, &p.maker, &others, stop)));
                }
                if stop() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(700));
            }
            News::Left(e.key.clone(), None)
        });
    }
}
