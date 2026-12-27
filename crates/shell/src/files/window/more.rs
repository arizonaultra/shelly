//! What the window does beyond walking through folders: copies on their way and what is in theirs, going
//! back and forth in what was done, labels, comparisons, big and double files, sets of tabs, templates.
use super::*;
use smooth_platform::bulk::{Answer, Plan};

fn labels() -> std::path::PathBuf {
    util::data_dir().join("labels.json")
}
pub fn read_labels() -> Labels {
    smooth_core::store::load(&labels())
}

impl App {
    pub(super) fn op(&mut self, op: Op) {
        self.m.redo.clear();
        self.start(op, Again::New);
    }
    pub(super) fn start(&mut self, op: Op, again: Again) {
        self.m.busy += 1;
        self.m.note = None;
        // A file that plays cannot be moved.
        if !matches!(op, Op::Copy(..) | Op::Zip(..) | Op::Put { cut: false, .. } | Op::Tree(..)) {
            self.stop_film();
        }
        let gauge = Arc::new(Gauge::new(self.m.saved.verify));
        self.m.jobs.push(Job::new(&op, again, gauge.clone()));
        self.works.op(op, gauge);
        self.timer(JOBS, Some(120));
        self.lists();
    }
    pub(super) fn undo(&mut self) {
        if let Some((back, op)) = self.m.undo.pop() {
            self.start(Op::Undo(back), Again::Undo(op.map(Box::new)));
        }
    }
    pub(super) fn redo(&mut self) {
        let Some(mut op) = self.m.redo.pop() else { return };
        // What is there now may be something else than it was then.
        if let Op::Put { over, .. } = &mut op {
            *over = false;
        }
        self.start(op, Again::Redo);
    }
    /// What became of a piece of work, for undoing it, for doing it again, and for the labels.
    pub(super) fn note_done(&mut self, op: &Op, out: &disk::Outcome) {
        let again = if self.m.jobs.is_empty() { Again::New } else { self.m.jobs.remove(0).again };
        if self.m.jobs.is_empty() {
            self.timer(JOBS, None);
        }
        self.touch(Part::Over);
        let mut moved: Vec<(String, String)> = out.back.iter().filter_map(|b| if let Back::Return(now, was) = b { Some((was.clone(), now.clone())) } else { None }).collect();
        match again {
            Again::Undo(op) => {
                if let (None, Some(op)) = (&out.error, op) {
                    self.m.redo.push(*op);
                }
            }
            Again::New | Again::Redo if !out.back.is_empty() => {
                self.m.undo.push((out.back.clone(), Some(op.clone())));
                if self.m.undo.len() > 50 {
                    self.m.undo.remove(0);
                }
            }
            _ => {}
        }
        if let (Op::Undo(v), None) = (op, &out.error) {
            moved.extend(v.iter().filter_map(|b| if let Back::Return(now, was) = b { Some((now.clone(), was.clone())) } else { None }));
        }
        if !moved.is_empty() {
            let mut l = read_labels();
            if l.moved(&moved) {
                self.keep_labels(l);
            }
        }
        if let Some(s) = &out.broken {
            self.say(format!("{}: {s}", t("Not like the original", "Копия не совпала с оригиналом")));
        } else if out.checked > 0 {
            self.say(format!("{}: {}", t("Copies checked, all are like the original", "Копии сверены, всё совпало"), out.checked));
        }
        // Side by side again, with what has changed.
        if let Some(d) = &self.m.diff {
            let [a, b] = d.roots.clone();
            if self.m.jobs.is_empty() {
                self.m.comparing = Some(self.works.compare(a, b));
            }
        }
    }
    pub(super) fn jobs_tick(&mut self) {
        let mut any = false;
        for j in &mut self.m.jobs {
            any |= j.tick();
        }
        if any {
            self.touch(Part::Over);
        }
    }
    pub(super) fn job(&mut self, i: usize, what: JobKey) {
        let Some(g) = self.m.jobs.get(i).map(|j| j.gauge.clone()) else { return };
        match what {
            JobKey::Pause => {
                g.paused.fetch_xor(true, Relaxed);
            }
            JobKey::Stop => g.cancelled.store(true, Relaxed),
        }
        self.touch(Part::Over);
    }
    pub(super) fn verify(&mut self) {
        self.m.saved.verify ^= true;
        let on = self.m.saved.verify;
        // Also for what is still on its way.
        self.m.jobs.iter().for_each(|j| j.gauge.check.store(on, Relaxed));
        self.save();
        self.touch(Part::Over);
    }
    pub(super) fn resume_all(&self) {
        self.m.jobs.iter().for_each(|j| j.gauge.paused.store(false, Relaxed));
    }

    // ---- Names that are taken ----

    pub(super) fn planned(&mut self, p: Plan) {
        self.m.busy = self.m.busy.saturating_sub(1);
        if p.clashes.is_empty() {
            self.op(p.settle(&[]));
        } else {
            self.plans.push(p);
        }
    }
    /// The question waits until nobody is in the middle of another one.
    pub(super) fn ask(&mut self) {
        if self.plans.is_empty() || self.m.dialog.is_some() || self.m.edit.is_some() {
            return;
        }
        let plan = self.plans.remove(0);
        if std::mem::take(&mut self.closing) {
            self.later.push(Later::Show(SW_SHOW));
        }
        self.m.big = false;
        let answers = vec![Answer::Both; plan.clashes.len()];
        self.dialog(Some(Dialog::Clash { plan, answers, first: 0 }));
    }
    pub(super) fn answer(&mut self, at: Option<usize>, a: Answer) {
        if let Some(Dialog::Clash { answers, .. }) = &mut self.m.dialog {
            match at {
                Some(i) => answers[i] = a,
                None => answers.fill(a),
            }
        }
        self.touch(Part::Over);
    }

    // ---- Labels ----

    fn keep_labels(&mut self, l: Labels) {
        if let Ok(s) = serde_json::to_string(&l) {
            let _ = std::fs::create_dir_all(util::data_dir());
            if smooth_core::store::write_atomic(&labels(), s.as_bytes()).is_err() {
                self.say(t("The labels could not be saved", "Не получилось сохранить метки"));
            }
        }
        self.m.labels = l;
        self.m.rebuild_all();
        self.lists();
    }
    pub(super) fn label(&mut self, id: u8) {
        let v = self.paths();
        if v.is_empty() {
            return;
        }
        // Another window may have given some meanwhile.
        let mut l = read_labels();
        let id = if v.iter().all(|p| l.of(p) == id) { 0 } else { id };
        v.iter().for_each(|p| l.set(p, id));
        self.keep_labels(l);
    }
    /// All labels, for what is chosen.
    pub(super) fn mark_menu(&mut self) {
        let v = self.paths();
        let lines = (1..=LABELS).chain([0]).map(|id| {
            let c = Cmd::Label(id);
            (Line { on: v.iter().all(|p| self.m.labels.of(p) == id), ..Line::new(c.line()) }, Act::Do(c))
        });
        let lines = lines.collect();
        self.menu(lines, vec![]);
    }
    pub(super) fn label_menu(&mut self) {
        let now = self.m.tab().label;
        let mut v = vec![(Line { on: now == 0, ..Line::new(t("All files", "Все файлы")) }, Act::Labelled(0))];
        for id in 1..=LABELS {
            v.push((Line { on: now == id, ..Line::new(format!("{}: {}", t("Only", "Только"), label_name(id))) }, Act::Labelled(id)));
        }
        self.menu(v, vec![]);
    }

    // ---- Two folders, big files, double files ----

    pub(super) fn compare(&mut self) {
        if self.m.comparing.is_some() || self.m.diff.is_some() {
            return self.uncompare();
        }
        let v: Vec<String> = self.m.panes.iter().map(|p| p.tab()).filter(|t| t.found.is_none()).map(|t| t.path.clone()).collect();
        match v.as_slice() {
            [a, b] if self.m.saved.dual && !a.is_empty() && !b.is_empty() => {
                if within(a, b) || within(b, a) {
                    return self.say(t("One of these folders is inside the other", "Одна из этих папок лежит внутри другой"));
                }
                self.m.comparing = Some(self.works.compare(a.clone(), b.clone()));
            }
            _ => self.say(t("Open two folders side by side first (F6)", "Сначала открой две папки рядом (F6)")),
        }
    }
    pub(super) fn uncompare(&mut self) {
        self.works.stop_compare();
        (self.m.comparing, self.m.diff) = (None, None);
        self.all();
    }
    pub(super) fn compared(&mut self, token: u64, r: std::result::Result<smooth_platform::bulk::Diff, String>) {
        if self.m.comparing != Some(token) {
            return;
        }
        self.m.comparing = None;
        match r {
            Ok(d) => self.m.diff = Some(d),
            Err(e) => {
                self.m.diff = None;
                self.say(e);
            }
        }
        self.all();
    }
    /// Copy what the other side does not have.
    pub(super) fn level(&mut self, side: usize) {
        let Some(d) = &self.m.diff else { return };
        let items = d.only[side].clone();
        if !items.is_empty() {
            self.op(Op::Put { cut: false, items, over: false, swept: vec![] });
        }
    }
    pub(super) fn gather(&mut self, kind: Kind) {
        let n = self.m.active;
        let path = self.m.tab().path.clone();
        if path.is_empty() {
            return self.say(t("Open a disk or a folder to search in it", "Открой диск или папку, чтобы искать внутри"));
        }
        self.go(n, &path, false);
        let token = if kind == Kind::Twins { self.works.twins(path) } else { self.works.biggest(path) };
        let p = &mut self.m.panes[n];
        let k = p.active;
        p.tabs[k].found = Some(Found { kind, ..Found::new(token) });
        self.m.rebuild(n, k);
        self.all();
    }
    /// All copies but the oldest of each.
    pub(super) fn extras(&mut self) {
        let tab = self.m.tab_mut();
        let Some(f) = &tab.found else { return };
        let mut seen = HashSet::new();
        tab.sel = f.items.iter().filter(|e| f.groups.get(&e.path).is_some_and(|g| !seen.insert(*g))).map(|e| e.path.clone()).collect();
        tab.focus = tab.rows.iter().find(|r| tab.sel.contains(&r.e.path)).map(|r| r.e.path.clone());
        tab.anchor = tab.focus.clone();
        self.lists();
    }

    // ---- Sets of tabs, templates, folders seen lately ----

    pub(super) fn tab_set(&mut self) -> TabSet {
        self.m.save();
        let s = &self.m.saved;
        TabSet { dual: s.dual, tabs: s.tabs.clone(), active: s.active }
    }
    pub(super) fn open_fav(&mut self, i: usize, tab: bool) {
        let Some(f) = self.m.favs().get(i).cloned() else { return };
        let n = self.m.active;
        match f.set {
            Some(s) => self.open_set(&s),
            None if tab => self.new_tab(n, &f.path),
            None => self.go(n, &f.path, true),
        }
    }
    fn open_set(&mut self, s: &TabSet) {
        self.uncompare();
        self.works.stop_search();
        for n in 0..2 {
            let old = std::mem::take(&mut self.m.panes[n]).tabs;
            if n == 0 || self.m.saved.dual {
                self.closed.extend(old.into_iter().map(|t| (n, t)));
            }
            let mut tabs: Vec<Tab> = s.tabs[n].iter().map(Tab::saved).collect();
            if tabs.is_empty() {
                tabs.push(Tab::at(""));
            }
            self.m.panes[n].active = s.active[n].min(tabs.len() - 1);
            self.m.panes[n].tabs = tabs;
        }
        let extra = self.closed.len().saturating_sub(20);
        self.closed.drain(..extra);
        self.m.saved.dual = s.dual;
        self.m.active = 0;
        for n in 0..if s.dual { 2 } else { 1 } {
            let p = self.m.panes[n].tab().path.clone();
            self.go(n, &p, false);
        }
        self.retitle();
    }
    pub(super) fn visit(&mut self, p: &str) {
        if !p.is_empty() {
            let v = &mut self.m.saved.recent;
            v.retain(|x| !x.eq_ignore_ascii_case(p));
            v.insert(0, p.into());
            v.truncate(150);
        }
    }
    pub(super) fn jump_to(&mut self, i: usize) {
        let Some(Dialog::Jump { found, .. }) = &self.m.dialog else { return };
        if let Some(p) = found.get(i).cloned() {
            self.dialog(None);
            self.works.resolve(self.m.active, p);
        }
    }
    pub(super) fn keep_template(&mut self, name: String, folders: Vec<String>) {
        if folders.is_empty() {
            return self.say(t("There are no folders in it", "В ней нет папок"));
        }
        let v = &mut self.m.saved.templates;
        v.retain(|x| x.name != name);
        self.m.note = Some(format!("{}: {name}", t("New template", "Новый шаблон")));
        v.push(Template { name, folders });
        self.save();
        self.lists();
    }
    pub(super) fn drop_template(&mut self, i: usize) {
        let v = &mut self.m.saved.templates;
        if v.len() > 1 && i < v.len() {
            v.remove(i);
            if let Some(Dialog::Project { pick, .. }) = &mut self.m.dialog {
                *pick = (*pick).min(v.len() - 1);
            }
            self.save();
        }
        self.touch(Part::Over);
    }

    // ---- One file, as big as the window ----

    pub(super) fn look_at(&mut self, on: bool) {
        if on && self.m.shown().is_none() {
            // The focus went for a walk without the selection.
            let tab = self.m.tab();
            let Some(i) = tab.index(&tab.focus).filter(|i| !is_root(&tab.rows[*i].e.path)) else { return };
            self.m.select(i, tab.sel.len() > 1, false);
            return self.lists();
        }
        self.m.big = on;
        self.m.tip = None;
        let _ = fade(&self.layers[5].visual, Some(0.0), 1.0, Duration::from_millis(120), Duration::ZERO);
        self.all();
        if on {
            self.timer(LOOK, Some(30));
        } else if !self.m.saved.view {
            self.stop_film();
        }
        if let Some(r) = view::part_rect(&self.m, Part::View) {
            let _ = self.place_film(r);
        }
    }
    /// Keys while a file is looked at.
    pub(super) fn look_key(&mut self, k: VIRTUAL_KEY) {
        let film = self.m.shown().is_some_and(|e| is_media(&e.name));
        match k {
            VK_SPACE if film => self.film(),
            VK_SPACE | VK_ESCAPE => self.look_at(false),
            VK_RETURN => {
                self.look_at(false);
                self.run(Cmd::Open);
            }
            VK_LEFT | VK_UP | VK_PRIOR => self.step(-1, false, false),
            VK_RIGHT | VK_DOWN | VK_NEXT => self.step(1, false, false),
            VK_HOME => self.step(isize::MIN / 2, false, false),
            VK_END => self.step(isize::MAX, false, false),
            _ => {}
        }
        self.touch(Part::Over);
    }

    // ---- Frames of a film under the pointer ----

    pub(super) fn scrub(&mut self, h: Option<&Hit>, x: f32) {
        let over = h.and_then(|h| {
            let Hit::Row(n, i) = h else { return None };
            let tab = self.m.panes[*n].tab();
            let e = &tab.rows.get(*i).filter(|r| tab.grid && is_film(&r.e.name))?.e;
            let b = self.m.body(*n)?;
            let r = view::place(&self.m, true, *i, b.w).offset(b.x, 0.0).inset(6.0, 0.0);
            Some((*n, e.path.clone(), (((x - r.x) / r.w).clamp(0.0, 0.999) * FRAMES as f32) as usize))
        });
        let Some((n, path, k)) = over else {
            if self.m.scrub.take().is_some() {
                self.lists();
            }
            return;
        };
        let same = self.m.scrub.as_ref().is_some_and(|s| s.path == path);
        if same && self.m.scrub.as_ref().is_some_and(|s| s.k == k) {
            return;
        }
        let s = match self.m.scrub.take() {
            Some(s) if same => Scrub { k, ..s },
            _ => Scrub { path: path.clone(), k, shots: HashMap::new() },
        };
        if !s.shots.contains_key(&k) {
            self.works.frame(path, k);
        }
        self.m.scrub = Some(s);
        self.touch(Part::Pane(n));
    }
}
