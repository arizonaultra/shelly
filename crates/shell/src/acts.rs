//! Doing what was asked for.
use crate::app::{App, Tick};
use crate::jobs;
use crate::overlay::{grows_from, Slot};
use crate::state::*;
use crate::surface::{Poke, STEP};
use crate::ui::g;
use crate::views::topic;
use smooth_core::edit::TextBox;
use smooth_core::i18n::tr;
use smooth_core::removal::Remove;
use smooth_core::stash::StashKind;
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::{quickadd, Rect};
use smooth_platform::{apps, audio, clipboard, knob, media, net, notify, power, taskbar, tray, util, wallpaper, wins};
use std::time::{Duration, Instant};

/// Where an action was started.
#[derive(Clone, Copy)]
pub struct At {
    pub monitor: isize,
    pub slot: Slot,
    pub from: Rect,
    pub x: f32,
    pub y: f32,
}

impl App {
    pub fn act(&mut self, a: Act, at: At) {
        // A menu is gone once something was chosen from it.
        if at.slot == Slot::Menu {
            self.close_menu();
        }
        match a {
            Act::None | Act::Slide(_) => {}
            Act::Open(What::Menu(m)) => {
                // A menu of the bar has nothing to do with the panel that is open next to it.
                if matches!(at.slot, Slot::Bar(i) if self.panel().is_some_and(|p| grows_from(&self.st, p) != Some(i))) {
                    self.close(false);
                }
                self.open_menu(What::Menu(m), at.monitor, at.x, at.y)
            }
            // It must not take the keyboard from whatever the screenshot is for.
            Act::Open(What::Shot) => self.open_soft(What::Shot, at.monitor, at.from),
            Act::Open(w) => {
                let from = matches!(w, What::Windows(_)).then_some(at.from);
                self.open(w, Some(at.monitor), from)
            }
            Act::Toggle(w) => {
                if self.is_open(&w, at.monitor) && !self.soft {
                    self.close(true)
                } else {
                    let from = matches!(w, What::Widget(smooth_core::config::Island::Apps)).then_some(at.from);
                    self.open(w, Some(at.monitor), from)
                }
            }
            Act::Close => self.close(true),

            Act::App(id) => self.app(&id),
            Act::Windows(id) => self.open(What::Windows(id), Some(at.monitor), Some(at.from)),
            Act::Launch(id) => self.launch(id, false),
            Act::Admin(id) => self.launch(id, true),
            Act::NewWindow(id) => self.launch(id, false),
            Act::Pin(id) => {
                let mut v = self.st.pins().to_vec();
                if !v.contains(&id) {
                    v.push(id);
                }
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::Unpin(id) => {
                let mut v = self.st.pins().to_vec();
                v.retain(|p| *p != id);
                self.set(|c| c.bar.pins = Some(v));
            }
            Act::StartPin(id, on) => {
                let mut v = crate::views::start::pinned(&self.st);
                v.retain(|p| *p != id);
                if on {
                    v.push(id);
                }
                self.set(|c| c.bar.start_pins = Some(v));
            }
            Act::StartFile(path, on) => self.set(|c| {
                c.bar.start_files.retain(|p| *p != path);
                if on {
                    c.bar.start_files.push(path);
                }
            }),
            Act::Uninstall(id) => {
                self.expect();
                self.close(false);
                if let Some(a) = self.st.app(&id).cloned() {
                    if matches!(a.remove, Remove::Package(_)) {
                        self.say(&tr("Uninstalling {}").replace("{}", &a.name), "");
                    }
                    jobs::uninstall(&self.link, a);
                }
            }
            Act::HideApp(id) => self.set(|c| c.bar.hidden_apps.push(id)),
            Act::ChooseIcon(id) => {
                self.close(false);
                jobs::choose_icon(&self.link, id);
            }
            Act::ResetIcon(id) => self.set(|c| {
                c.bar.icons.remove(&id);
            }),
            Act::CloseApp(id) => {
                for h in self.windows_of(&id) {
                    wins::close(h);
                }
            }
            Act::EndTask(id) => {
                let mut pids: Vec<u32> = self.st.wins.iter().filter(|w| self.st.owner.get(&w.hwnd) == Some(&id)).map(|w| w.pid).collect();
                pids.sort_unstable();
                pids.dedup();
                let failed = pids.into_iter().filter(|p| !wins::end_task(*p)).count();
                if failed > 0 {
                    self.say(tr("Windows did not allow it"), &self.st.app_name(&id));
                }
            }
            Act::EndProcess(pid) => {
                if !wins::end_task(pid) {
                    self.say(tr("Windows did not allow it"), "");
                }
            }
            Act::Window(h) => {
                let sides = self.sides_of(h);
                self.close(false);
                self.bring(h, sides);
            }
            Act::CloseSwitched(h) => self.close_switched(h),
            Act::CloseWindow(h) => {
                wins::close(h);
                self.after(Tick::Windows, 200);
            }

            Act::Media(c) => {
                if c == media::Cmd::Toggle {
                    // Do not wait for the player to answer.
                    if let Some(t) = &mut self.st.track {
                        (t.position, t.at, t.playing) = (t.now(), Instant::now(), !t.playing);
                        self.dirty |= topic::MEDIA;
                    }
                }
                let _ = self.to.media.send(c);
            }
            Act::Timer(s) => self.timer(s, false),
            Act::Focus => self.timer(self.st.cfg.home.focus_minutes * 60, true),
            Act::TimerPause => {
                if let Some(t) = &mut self.st.timer {
                    match t.paused.take() {
                        Some(left) => t.ends = Instant::now() + left,
                        None => t.paused = Some(t.left()),
                    }
                }
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }
            Act::TimerStop => {
                self.st.timer = None;
                self.cancel(Tick::Second);
                self.dirty |= topic::TIMER;
            }

            Act::Tab(t) => {
                self.set_field(None);
                self.close_note();
                self.st.tab = t;
                self.dirty |= topic::VIEW;
            }
            Act::Paste(id) => self.paste(id),
            Act::StashCopy(id) => self.copy_item(id),
            Act::Sort(s) => self.sort_clips(s),
            Act::Edit(p) => self.draw_on(p),
            Act::StashPin(id) => {
                if let Some(i) = self.st.stash.items.iter_mut().find(|i| i.id == id) {
                    i.pinned ^= true;
                }
                self.forget_pictures(vec![]);
            }
            Act::StashDelete(id) => {
                let gone = self.st.stash.remove(id);
                self.forget_pictures(gone);
            }
            Act::StashClear => {
                let gone = self.st.stash.clear();
                self.forget_pictures(gone);
            }
            Act::TodoDone(i) => {
                if let Some(t) = self.st.todos.get_mut(i) {
                    t.done ^= true;
                }
                self.todos_changed();
            }
            Act::TodoDelete(i) => {
                match self.st.note.as_mut() {
                    Some(n) if n.at == i => {
                        self.st.note = None;
                        self.drop_note_field();
                    }
                    Some(n) if n.at > i => n.at -= 1,
                    _ => {}
                }
                if i < self.st.todos.len() {
                    self.st.todos.remove(i);
                }
                self.todos_changed();
            }
            Act::TodoOpen(i) => {
                let same = self.st.note.is_some_and(|n| n.at == i);
                let gone = self.close_note();
                // An emptied one that was open before this one is no longer in the list.
                let i = if gone.is_some_and(|g| g < i) { i - 1 } else { i };
                if let Some(t) = self.st.todos.get(i).filter(|_| !same) {
                    let mut b = TextBox::new(&t.text);
                    b.place(0, false);
                    self.st.drafts.insert(Field::Note, b);
                    self.st.note = Some(Note { at: i, ..Default::default() });
                }
            }
            Act::TodoClose => {
                self.close_note();
            }
            Act::TodoCopy(i) => {
                if let Some(t) = self.st.todos.get(i).map(|t| t.text.clone()) {
                    self.copy(&t);
                }
            }
            Act::Agent(id) => {
                if self.st.toast.as_ref().is_some_and(|t| t.to == To::Thread(id.clone())) {
                    self.st.toast = None;
                    self.dirty |= topic::NOTES;
                }
                if let Some(link) = smooth_platform::agents::root().and_then(|r| smooth_platform::agents::link(&r, &id)) {
                    self.act(Act::Url(link), at);
                }
            }
            Act::NoteOpen(id) => {
                let note = self.st.notes.iter().find(|n| n.id == id).or(self.st.toast.as_ref().map(|t| &t.note)).cloned();
                if let Some(n) = note.clone().filter(|n| n.reply.is_some()) {
                    return self.answer(n, at);
                }
                self.dismiss(id);
                match note {
                    Some(notify::Note { link: Some(l), .. }) => self.act(Act::Url(l), at),
                    Some(n) if !n.aumid.is_empty() => self.show(&self.st.sender(&n)),
                    _ => {}
                }
            }
            Act::NoteDismiss(id) => self.dismiss(id),
            Act::ReplyThere => self.reply_there(),
            Act::NotesClear => {
                let _ = self.to.notes.send(notify::Cmd::Clear);
                self.st.notes.clear();
                self.st.toast = None;
                self.dirty |= topic::NOTES;
            }
            Act::CopyCode => {
                if let Some(c) = self.st.code.clone() {
                    if self.copy(&c.digits) {
                        self.st.code = Some(Code { copied: true, until: Instant::now() + Duration::from_millis(1800), ..c });
                        self.dirty |= topic::PILL;
                    }
                }
            }

            Act::Day(d) => {
                self.st.day = d;
                self.dirty |= topic::VIEW;
            }
            Act::Month => {
                self.st.month ^= true;
                self.dirty |= topic::VIEW;
            }
            Act::EventDelete(i) => {
                if i < self.st.own.len() {
                    self.st.own.remove(i);
                }
                self.events_changed();
            }
            Act::Field(f) => self.set_field(Some(f)),
            Act::Submit(f) => self.submit(f),
            Act::Result(i) => {
                if let Some(h) = self.st.results.get(i).cloned() {
                    self.act(h.act, at);
                }
            }

            Act::Session(s) => {
                self.close(false);
                self.save();
                match s {
                    Session::Lock => util::session::lock(),
                    Session::Sleep => util::session::sleep(),
                    Session::SignOut => util::session::sign_out(false),
                    Session::Restart => util::session::restart(false),
                    Session::ShutDown => util::session::shut_down(false),
                }
            }

            Act::Wifi(on) => {
                self.st.net.wifi = Some(on);
                let _ = self.to.net.send(net::Cmd::WifiPower(on));
                self.dirty |= topic::NET;
            }
            Act::Bluetooth(on) => {
                self.st.net.bluetooth = Some(on);
                let _ = self.to.net.send(net::Cmd::BluetoothPower(on));
                self.dirty |= topic::NET;
            }
            Act::Connect(ssid, ask) => {
                if ask {
                    self.st.drafts.insert(Field::WifiPassword, TextBox::default());
                    self.st.wifi_ask = Some(ssid);
                    self.set_field(Some(Field::WifiPassword));
                    self.dirty |= topic::VIEW;
                } else {
                    self.st.wifi_ask = None;
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, None));
                }
            }
            Act::Disconnect => {
                let _ = self.to.net.send(net::Cmd::Disconnect);
            }
            Act::Output(id) => {
                self.st.sound.device.clone_from(&id);
                let _ = self.to.audio.send(audio::Cmd::Device(id));
                self.dirty |= topic::SOUND;
            }
            Act::Mute => {
                self.st.sound.muted ^= true;
                let _ = self.to.audio.send(audio::Cmd::ToggleMute);
                self.dirty |= topic::SOUND;
            }
            Act::MutePlayer => {
                if let knob::Knob::At { level, .. } = self.st.knob {
                    let down = level >= 0.001;
                    if down {
                        self.st.knob_was = level;
                    }
                    self.slide_to(&Slide::Player, if down { 0.0 } else { self.st.knob_was.max(0.1) });
                }
            }
            Act::MuteApp(exe, on) => {
                for s in self.st.sound.sessions.iter_mut().filter(|s| s.exe == exe) {
                    s.muted = on;
                }
                let _ = self.to.audio.send(audio::Cmd::SessionMute(exe, on));
                self.dirty |= topic::SOUND;
            }
            Act::Mode(m) => {
                power::set_mode(m);
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }
            Act::Plan(id) => {
                power::set_plan(id);
                self.st.plans = power::plans();
                self.st.mode = power::mode();
                self.dirty |= topic::POWER;
            }

            Act::Tray(i) => {
                let again = self.tray_click.take().is_some_and(|(k, t)| k == i && t.elapsed() < tray::double_click_time());
                if !again {
                    self.tray_click = Some((i, Instant::now()));
                    self.later(Tick::TrayClick, tray::double_click_time().as_millis() as u64);
                }
                self.tray_icon(i, at, if again { tray::Click::Double } else { tray::Click::Left });
            }
            Act::TrayMenu(i) => self.tray_icon(i, at, tray::Click::Right),

            Act::Wallpaper(p) => util::thread("set wallpaper", move || {
                wallpaper::set(&p);
            }),
            Act::ScreenDay(d) => {
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::UsageDay(d) => {
                self.st.usage.week = false;
                self.st.screen_day = d.clamp(-59, 0);
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::Usage(u) => {
                self.st.usage = u;
                self.dirty |= topic::VIEW | topic::SCREEN;
            }
            Act::Url(u) => {
                self.expect();
                self.close(false);
                let shot = u.starts_with("ms-screenclip:");
                util::thread("open", move || {
                    if shot {
                        // Our own panel should not be in the picture.
                        std::thread::sleep(Duration::from_millis(350));
                    }
                    util::open(&u);
                });
            }
            Act::Reveal(p) => {
                self.expect();
                self.close(false);
                util::thread("open", move || util::reveal(&p));
            }
            Act::Copy(t) => {
                if self.copy(&t) {
                    self.close(true);
                    self.say(tr("Copied"), &t);
                }
            }
            Act::Town(t) => {
                self.st.drafts.insert(Field::Town, TextBox::default());
                self.set_field(None);
                self.set(|c| c.weather.town = Some(t));
            }
            Act::Set(f) => self.set(|c| f(c)),
            Act::Autostart(on) => {
                if let Err(e) = crate::install::set_autostart(on) {
                    self.say(tr("That did not work"), &e.message());
                }
                self.st.autostart = crate::install::autostart();
                self.dirty |= topic::VIEW;
            }
            Act::ClaudeSetup => {
                match crate::install::claude_setup() {
                    Ok(()) => self.say("Claude Code", tr("Connected. The limits appear after its next answer.")),
                    Err(e) => self.say(tr("That did not work"), &e),
                }
                self.st.claude_ready = crate::install::claude_ready();
                self.dirty |= topic::VIEW | topic::LIMITS;
            }
            Act::LookForUpdate => self.look_for_update(),
            Act::Update => {
                if let (Some(r), false) = (self.st.update.newer().cloned(), self.st.update.busy()) {
                    self.st.update.stage = Stage::Fetching(0.0);
                    self.st.update.alone = false;
                    self.dirty |= topic::UPDATE;
                    crate::update::fetch(&self.link, r, self.run.trial);
                }
            }
            Act::ColorPicker => {
                self.close(false);
                crate::pick::colour(&self.link);
            }
            Act::SortFolder(kind) => {
                let link = self.link.clone();
                util::thread("folder", move || {
                    if let Some(p) = crate::pick::folder() {
                        link.send(jobs::Msg::SortFolder(kind, p));
                    }
                });
            }
            Act::PutBack => self.put_back(),
            Act::OffStart => self.off_start(),
            Act::OffLater(n) => self.off_later(n),
            Act::OffStep(unit, by) => self.set(|c| c.tools.off.step(unit, by)),
            Act::RenderFolder => {
                let link = self.link.clone();
                util::thread("folder", move || {
                    if let Some(p) = crate::pick::folder() {
                        link.send(jobs::Msg::RenderFolder(p));
                    }
                });
            }
            Act::ReadScreen => self.read_screen(),
            Act::Record(_) if self.st.recording.is_some() => self.act_stop(),
            Act::RecordStop => self.act_stop(),
            Act::Record(gif) => {
                self.close(false);
                let link = self.link.clone();
                crate::area::choose(move |a| {
                    if let Some(a) = a {
                        link.send(jobs::Msg::Area(a, gif));
                    }
                });
            }
            Act::Ruler => {
                self.close(false);
                crate::area::ruler();
            }
            Act::PinShot(p) => {
                self.close(false);
                crate::pinned::pin(p);
            }
            Act::PinLast => {
                let last = self.st.stash.items.iter().filter(|i| i.face().is_some()).max_by_key(|i| i.at).and_then(|i| i.face()).map(String::from);
                match last {
                    Some(p) => {
                        self.close(false);
                        crate::pinned::pin(p);
                    }
                    None => self.say(tr("No picture was copied yet"), tr("Take a screenshot first")),
                }
            }
            Act::Rest => {
                self.close(false);
                crate::rest::start(self.face());
            }
            Act::Dress(d) => self.set(|c| c.put_on(d)),
            Act::Awake => {
                self.st.awake ^= true;
                self.hold();
                self.say(if self.st.awake { tr("Staying awake") } else { tr("May fall asleep again") }, if self.st.awake { tr("The screen stays on too") } else { "" });
                self.dirty |= topic::VIEW | topic::POWER | topic::NET;
            }
            Act::Night => {
                let now = self.st.now;
                self.set(|c| c.look.flip_night(now));
            }
            Act::AddTodo(t) => {
                // What is half typed there stays.
                let was = self.st.drafts.insert(Field::Todo, TextBox::new(&t));
                self.submit(Field::Todo);
                if let Some(w) = was {
                    self.st.drafts.insert(Field::Todo, w);
                }
                self.close(false);
                self.notice(g::CHECK, tr("Written down"), &t);
            }
            Act::Scene(n) => self.bring_scene(n),
            Act::SceneDelete(n) => {
                if n < self.st.scenes.len() {
                    self.st.scenes.remove(n);
                    self.keep_scenes();
                }
            }
            Act::LayoutDelete(n) => {
                self.st.layouts.remove(&n);
                self.keep_layouts();
            }
            Act::Quit => self.quit(),
            Act::RestartExplorer => util::thread("explorer", || {
                let mut pids: Vec<u32> = taskbar::explorer_bars().into_iter().map(wins::pid).collect();
                pids.dedup();
                for p in pids {
                    wins::end(p);
                }
                // Windows usually starts it again by itself.
                std::thread::sleep(Duration::from_secs(3));
                if taskbar::explorer_bars().is_empty() {
                    util::run("explorer.exe", "", false);
                }
            }),
        }
    }

    fn windows_of(&self, id: &str) -> Vec<isize> {
        self.st.tasks.iter().find(|t| t.id == id).map(|t| t.windows.clone()).unwrap_or_default()
    }
    /// A click on an app: start it, bring it forward, put it away, or go to its next window.
    fn app(&mut self, id: &str) {
        let w = self.windows_of(id);
        let front = w.iter().position(|h| *h == self.st.active);
        let away = front.is_some_and(|i| self.st.wins.iter().any(|x| x.hwnd == w[i] && x.minimized));
        let Some(first) = w.first().copied() else {
            return self.launch(id.to_string(), false);
        };
        match front.filter(|_| !away) {
            Some(i) if w.len() == 1 => {
                self.close(false);
                self.poke(id, Poke::Dip);
                wins::minimize(w[i]);
            }
            Some(_) => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                // The one at the very back comes next, so clicking again goes through all of them.
                wins::activate(*w.last().unwrap());
            }
            None => {
                self.close(false);
                self.poke(id, Poke::Hop(STEP));
                wins::activate(first);
            }
        }
    }
    /// A click on something an app said: bring it forward. Unlike a click on its icon, this never puts it away.
    fn show(&mut self, id: &str) {
        let Some(w) = smooth_core::tasks::to_show(&self.windows_of(id), self.st.active) else {
            return self.launch(id.to_string(), false);
        };
        self.close(false);
        self.poke(id, Poke::Hop(STEP));
        wins::activate(w);
    }
    fn launch(&mut self, id: String, admin: bool) {
        self.expect();
        self.close(false);
        self.starts(&id);
        util::thread("launch", move || {
            apps::launch(&id, admin);
        });
    }
    fn timer(&mut self, secs: i64, focus: bool) {
        self.st.timer = Some(Timer { total: secs, ends: Instant::now() + Duration::from_secs(secs.max(1) as u64), paused: None, focus });
        self.cancel(Tick::Second);
        self.dirty |= topic::TIMER;
        if self.panel() == Some(&What::Start) {
            self.close(true);
        }
    }
    /// Show a message with a field to answer it. The notification stays until that is done: without it
    /// the program no longer knows what the answer is to.
    fn answer(&mut self, n: smooth_platform::notify::Note, at: At) {
        if self.st.answer.as_ref().is_none_or(|a| a.note.id != n.id) {
            self.st.drafts.remove(&Field::Reply);
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == n.id) {
            self.st.toast = None;
        }
        self.st.answer = Some(Answer { note: n, stage: Answering::Writing });
        self.open(What::Reply, Some(at.monitor), None);
        self.set_field(Some(Field::Reply));
        self.dirty |= topic::NOTES;
    }
    fn reply(&mut self, text: String) {
        let Some(a) = &mut self.st.answer else { return };
        if text.is_empty() || a.stage == Answering::Sending {
            return;
        }
        let Some(how) = a.note.reply.clone() else { return };
        self.dirty |= topic::NOTES;
        // Read or taken back in the meantime: the program would drop the answer without a word.
        if !self.run.hands_off && !self.st.notes.iter().any(|n| n.id == a.note.id) {
            a.stage = Answering::Failed;
            return;
        }
        a.stage = Answering::Sending;
        let (id, app) = (a.note.id, a.note.aumid.clone());
        let (link, notes, test) = (self.link.clone(), self.to.notes.clone(), self.run.hands_off);
        util::thread("answer", move || {
            let ok = test || smooth_platform::answer::give(&app, &how.send, Some((&how.field, &text))).inspect_err(|e| eprintln!("answer: {e}")).is_ok();
            link.send(crate::jobs::Msg::Answered(id, ok));
            if ok && !test {
                // It works on the answer a little later, and needs its notification for that.
                std::thread::sleep(Duration::from_millis(1500));
                let _ = notes.send(notify::Cmd::Remove(id));
            }
        });
    }
    pub fn answered(&mut self, id: u32, ok: bool) {
        let Some(a) = self.st.answer.as_mut().filter(|a| a.note.id == id) else { return };
        self.dirty |= topic::NOTES;
        if !ok {
            a.stage = Answering::Failed;
            return;
        }
        self.st.answer = None;
        self.st.drafts.remove(&Field::Reply);
        if self.panel() == Some(&What::Reply) {
            self.close(true);
        }
    }
    /// What was written so far goes along.
    fn reply_there(&mut self) {
        let Some(a) = self.st.answer.take() else { return };
        let text = self.st.draft(Field::Reply).trim().to_string();
        let app = self.st.sender(&a.note);
        self.close(false);
        self.st.drafts.remove(&Field::Reply);
        let there = self.st.notes.iter().any(|n| n.id == a.note.id);
        let how = a.note.reply.filter(|r| there && !r.open.is_empty() && !self.run.hands_off);
        let Some(how) = how else { return self.show(&app) };
        util::thread("answer", move || {
            let _ = smooth_platform::answer::give(&a.note.aumid, &how.open, Some((&how.field, &text)));
        });
        self.show(&app);
    }
    fn dismiss(&mut self, id: u32) {
        if id != 0 {
            let _ = self.to.notes.send(notify::Cmd::Remove(id));
            self.st.notes.retain(|n| n.id != id);
        }
        if self.st.toast.as_ref().is_some_and(|t| t.note.id == id) {
            self.st.toast = None;
        }
        self.dirty |= topic::NOTES;
    }
    fn tray_icon(&mut self, i: usize, at: At, c: tray::Click) {
        // Keyboard users can have their pointer on an entirely different monitor.
        if let (Some(t), Some(screen)) = (self.st.tray.get(i).cloned(), self.screen(at.monitor)) {
            let x = screen.m.x + (at.x * screen.scale).round() as i32;
            let y = screen.m.y + (at.y * screen.scale).round() as i32;
            if c == tray::Click::Right && self.panel() == Some(&What::Quick(Quick::Main)) {
                self.begin_tray_menu(screen.input, t.hwnd, tray::owner_pid(&t));
            }
            tray::click(&t, c, x, y);
        }
    }
    pub fn copy(&self, t: &str) -> bool {
        // Automatic checks leave the user's clipboard alone.
        if self.run.hands_off {
            return true;
        }
        clipboard::write(self.link_host(), &clipboard::Clip::Text(t.into()))
    }
    fn drop_note_field(&mut self) {
        if self.st.field == Some(Field::Note) {
            self.set_field(None);
        }
        self.st.drafts.remove(&Field::Note);
        self.dirty |= topic::LISTS | topic::VIEW;
    }
    /// The text beside the list goes away. One that was emptied leaves the list too: which one it was.
    pub fn close_note(&mut self) -> Option<usize> {
        let n = self.st.note.take()?;
        self.drop_note_field();
        let empty = self.st.todos.get(n.at).is_some_and(|t| t.text.trim().is_empty());
        empty.then(|| {
            self.st.todos.remove(n.at);
            self.todos_changed();
            n.at
        })
    }
    /// What was typed in it is kept at once.
    pub fn note_typed(&mut self) {
        let text = self.st.draft(Field::Note).to_string();
        if let Some(t) = self.st.note.and_then(|n| self.st.todos.get_mut(n.at)) {
            t.text = text;
            self.todos_changed();
        }
    }
    fn todos_changed(&mut self) {
        self.unsaved.todos = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::LISTS;
    }
    fn events_changed(&mut self) {
        self.unsaved.own = true;
        self.after(Tick::Save, 500);
        self.dirty |= topic::AGENDA;
    }

    /// Enter in a field, or the button next to it.
    pub fn submit(&mut self, f: Field) {
        let text = self.st.draft(f).trim().to_string();
        let clear = |a: &mut App| {
            a.st.drafts.insert(f, TextBox::default());
            a.dirty |= topic::EDIT;
        };
        match f {
            Field::Search | Field::Filter | Field::Clips | Field::Note => {}
            Field::Reply => self.reply(text),
            Field::Todo | Field::Agenda => {
                let today = self.st.today();
                let Some(e) = quickadd::parse(&text, today) else { return };
                // On another day's page a day has to be named only to mean a different one.
                let day = if f == Field::Agenda && e.day == today { self.st.day } else { e.day };
                match (f, e.minutes) {
                    (Field::Todo, None) => {
                        self.st.todos.push(Todo { text: e.title, done: false, day });
                        self.todos_changed();
                    }
                    (_, m) => {
                        self.st.own.push(OwnEvent { title: e.title, start: day.at(m.unwrap_or(0)) });
                        self.events_changed();
                        if f == Field::Todo {
                            self.st.day = day;
                        }
                    }
                }
                clear(self);
            }
            Field::Scene => {
                if !text.is_empty() {
                    clear(self);
                    self.set_field(None);
                    self.close(false);
                    self.keep_scene(text);
                }
            }
            Field::Timer => {
                if let Some(s) = quickadd::duration(&text) {
                    clear(self);
                    self.set_field(None);
                    self.timer(s, false);
                }
            }
            Field::WifiPassword => {
                if let Some(ssid) = self.st.wifi_ask.take() {
                    let _ = self.to.net.send(net::Cmd::Connect(ssid, Some(self.st.draft(f).to_string())));
                }
                clear(self);
                self.set_field(None);
                self.dirty |= topic::VIEW;
            }
            Field::Town => {
                if let Some(t) = self.st.towns.first().cloned() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| c.weather.town = Some(t));
                }
            }
            Field::Calendar => {
                let url = text.replacen("webcal://", "https://", 1);
                if url.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if url.starts_with("https://") {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.feeds.calendars.contains(&url) {
                            c.feeds.calendars.push(url)
                        }
                    });
                }
            }
            Field::Limits => {
                // Explorer copies paths in quotes.
                let from = text.trim().trim_matches('"').to_string();
                if from.starts_with("http://") {
                    self.say(tr("Only addresses that start with https:// work"), "");
                } else if from.starts_with("https://") || std::path::Path::new(&from).is_file() {
                    clear(self);
                    self.set_field(None);
                    self.set(|c| {
                        if !c.ai.sources.contains(&from) {
                            c.ai.sources.push(from)
                        }
                    });
                } else if !from.is_empty() {
                    self.say(tr("There is no such file"), &from);
                }
            }
            Field::Name | Field::Font | Field::Zones | Field::Sorting | Field::Github => self.set_field(None),
        }
    }
    /// Fields that hold a setting take effect when they are left.
    pub fn commit_field(&mut self) {
        let Some(f) = self.st.field else { return };
        let t = self.st.draft(f).trim().to_string();
        match f {
            Field::Name => self.set(|c| c.general.name = t),
            Field::Font => self.set(|c| c.look.font = t),
            Field::Sorting => {
                let lost = smooth_core::sorting::rules(&t).into_iter().find(|r| !std::path::Path::new(&r.1).is_dir());
                self.set(|c| c.tools.sort_own = t);
                if let Some((_, dir)) = lost {
                    self.say(tr("There is no such folder"), &dir);
                }
            }
            Field::Zones => self.set(|c| c.tools.ways = if t.is_empty() { smooth_core::zones::USUAL.into() } else { t }),
            Field::Github => {
                // A pasted address of the profile is fine too.
                let name = t.trim_end_matches('/').rsplit(['/', '@']).next().unwrap_or("").to_string();
                self.set(|c| c.feeds.github = name)
            }
            _ => {}
        }
    }

    /// The colour under the pointer, and the click that takes it.
    fn act_stop(&mut self) {
        if let Some(r) = &self.st.recording {
            r.stop();
        }
        self.dirty |= topic::PILL;
    }
    pub fn picked(&mut self, p: Option<(smooth_core::color::Color, i32, i32, bool)>) {
        self.shown.picker = None;
        self.dirty |= topic::VIEW;
        let Some((c, x, y, taken)) = p else { return };
        let hex = c.hex();
        if taken {
            self.copy(&hex);
            self.keep(StashKind::Text(hex.clone()));
            self.st.colours.retain(|c| *c != hex);
            self.st.colours.insert(0, hex.clone());
            self.st.colours.truncate(crate::views::quick::COLOURS);
            let _ = smooth_core::store::save(&crate::app::file("colours.json"), &self.st.colours);
            self.say(tr("Copied"), &hex);
        } else {
            self.cursor_tip(hex, x, y);
        }
    }

    /// To-dos ticked off before today have done their duty.
    pub fn tidy(&mut self) {
        let today = self.st.today();
        self.st.todos.retain(|t| !(t.done && t.day < today));
        let old = self.st.now - 90 * 86400;
        self.st.own.retain(|e| e.start > old);
    }
}
