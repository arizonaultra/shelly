//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::Post;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key on its own.
    Win,
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    Quick,
    Tray,
    Search,
    /// Win+V: what was copied.
    Clips,
    /// Win and the key below Esc (VK_OEM_3, ` or Ё): the small player. Windows leaves it free.
    Player,
    /// Ctrl and Win together, and nothing else.
    Home,
    /// Win+E: the file manager.
    Files,
    /// Keep the window in front on top, or no longer.
    Above,
    /// Let more through the window in front.
    Thinner,
    /// Win+Shift and a letter: one of the tiles in Quick settings.
    Tile(char),
    /// Win+Alt+1…9, counted from 0: windows go where they were; with Ctrl instead of Alt that is written down.
    Layout(usize, bool),
    /// Alt+Tab pressed; true goes backwards.
    Switch(bool),
    /// Alt released: go to the chosen window.
    SwitchDone,
    /// A key pressed while the switcher is open.
    SwitchKey(u16),
    /// The Windows key has been held down for a while and nothing else; `false`: that is over.
    Hint(bool),
    VolumeUp,
    VolumeDown,
    Mute,
}

pub static WIN: AtomicBool = AtomicBool::new(false);
pub static ALT_TAB: AtomicBool = AtomicBool::new(false);
pub static VOLUME: AtomicBool = AtomicBool::new(false);
pub static CLIPS: AtomicBool = AtomicBool::new(false);
pub static PLAYER: AtomicBool = AtomicBool::new(false);
pub static FILES: AtomicBool = AtomicBool::new(false);
pub static HOME: AtomicBool = AtomicBool::new(false);
pub static LAYOUTS: AtomicBool = AtomicBool::new(false);
/// Letters that Windows and its own tools leave free together with Win+Shift.
pub const TILE_KEYS: &str = "ACDFNTWXZ";
pub static TILES: AtomicBool = AtomicBool::new(false);
pub static ABOVE: AtomicBool = AtomicBool::new(false);
pub static HINTS: AtomicBool = AtomicBool::new(false);
/// Held so long, in milliseconds, the Windows key asks what goes with it.
const HOLD: u64 = 1200;
/// Set by the shell while the window switcher is open.
pub static SWITCHING: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIP: AtomicU64 = AtomicU64::new(0);

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIP.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// Ctrl was down at some time while Win was.
    both: bool,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    alt: bool,
    shift: bool,
    alt_kept: bool,
    /// The time now and when Win went down, in milliseconds, and whether its keys are being shown.
    now: u64,
    since: u64,
    hint: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
}
impl Default for Machine {
    fn default() -> Self {
        Self { win: false, both: false, used: false, kept: false, alt: false, shift: false, alt_kept: false, now: 0, since: 0, hint: false, down: [false; 256], eaten: [false; 256] }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    key: Option<Key>,
}
struct On {
    win: bool,
    alt_tab: bool,
    volume: bool,
    clips: bool,
    player: bool,
    files: bool,
    home: bool,
    layouts: bool,
    above: bool,
    tiles: bool,
    hints: bool,
    switching: bool,
}

/// The modifiers as Windows sees them.
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

impl Machine {
    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held) {
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN | VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL) {
            // These change with this very event.
            return;
        }
        self.win &= h.win;
        self.alt &= h.alt;
        self.shift &= h.shift;
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
        }
        if !h.win {
            self.down[VK_LWIN.0 as usize] = false;
            self.down[VK_RWIN.0 as usize] = false;
        }
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On) -> Verdict {
        let i = vk as usize & 255;
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on);
        if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn ctrl(&self) -> bool {
        self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize]
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was {
                        (self.win, self.used, self.kept) = (true, false, false);
                        self.both = on.home && self.ctrl();
                        (self.since, self.hint) = (self.now, false);
                    } else if on.hints && !self.hint && !self.used && !self.kept && !self.both && !self.shift && !self.alt && self.now.saturating_sub(self.since) >= HOLD {
                        // It repeats while it is held; that is the clock here.
                        self.hint = true;
                        return Verdict { swallow: false, mask: false, key: Some(Key::Hint(true)) };
                    }
                } else {
                    self.win = false;
                    if std::mem::take(&mut self.hint) {
                        // Whoever only looked does not want Start.
                        self.both = false;
                        return Verdict { swallow: false, mask: !self.used, key: Some(Key::Hint(false)) };
                    }
                    if std::mem::take(&mut self.both) && !self.used && !self.kept && !self.shift && !self.alt {
                        return Verdict { swallow: false, mask: true, key: Some(Key::Home) };
                    }
                    if !self.used && (on.win || self.kept) {
                        out.mask = true;
                        if !self.kept {
                            out.key = Some(Key::Win);
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                if !down {
                    if on.switching {
                        out.key = Some(Key::SwitchDone);
                    }
                    out.mask = std::mem::take(&mut self.alt_kept);
                }
                self.alt = down;
                if self.win {
                    self.used = true;
                }
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                self.shift = down;
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                if on.home {
                    self.both |= self.win && down;
                } else {
                    self.used |= self.win && down;
                }
                return out;
            }
            _ => {}
        }
        if on.volume && !self.win {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        if v == VK_TAB && self.alt && !self.win && on.alt_tab {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::Switch(self.shift)) };
        }
        if on.switching && self.alt {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, key: down.then_some(Key::SwitchKey(vk)) };
        }
        if self.win {
            let ctrl = self.ctrl();
            if on.layouts && !self.shift && self.alt != ctrl && (0x31..=0x39).contains(&vk) {
                self.kept = true;
                self.alt_kept |= self.alt;
                return Verdict { swallow: true, mask: false, key: (down && !was).then_some(Key::Layout(vk as usize - 0x31, ctrl)) };
            }
            if on.above && ctrl && !self.alt && vk == 0x54 {
                self.kept = true;
                return Verdict { swallow: true, mask: false, key: (down && !was).then_some(if self.shift { Key::Thinner } else { Key::Above }) };
            }
            if !self.alt && !self.down[VK_LCONTROL.0 as usize] && !self.down[VK_RCONTROL.0 as usize] {
                let k = match vk {
                    0x56 if on.clips && !self.shift => Some(Key::Clips),
                    0xC0 if on.player && !self.shift => Some(Key::Player),
                    0x45 if on.files && !self.shift => Some(Key::Files),
                    0x41..=0x5A if on.tiles && self.shift && TILE_KEYS.contains(vk as u8 as char) => Some(Key::Tile(vk as u8 as char)),
                    _ if !on.win => None,
                    0x31..=0x39 => Some(Key::App(vk as usize - 0x31, self.shift)),
                    0x41 if !self.shift => Some(Key::Quick),
                    0x42 if !self.shift => Some(Key::Tray),
                    // Win+Shift+S is a screenshot and stays with Windows.
                    0x53 | 0x51 if !self.shift => Some(Key::Search),
                    _ => None,
                };
                if let Some(k) = k {
                    self.kept = true;
                    return Verdict { swallow: true, mask: false, key: (down && !was).then_some(k) };
                }
            }
            if down {
                self.used = true;
                // Not on a screenshot, and not over what Windows does now.
                if std::mem::take(&mut self.hint) {
                    out.key = Some(Key::Hint(false));
                }
            }
        }
        out
    }
}

thread_local! {
    static STATE: RefCell<(Machine, Option<Post<Key>>)> = RefCell::new((Machine::default(), None));
}

const OURS: usize = 0x534d_4f4f;

fn mask_key() {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe {
        SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32);
    }
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } } }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    [VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let on = On {
                    win: WIN.load(Relaxed),
                    alt_tab: ALT_TAB.load(Relaxed),
                    volume: VOLUME.load(Relaxed),
                    clips: CLIPS.load(Relaxed),
                    player: PLAYER.load(Relaxed),
                    files: FILES.load(Relaxed),
                    home: HOME.load(Relaxed),
                    layouts: LAYOUTS.load(Relaxed),
                    above: ABOVE.load(Relaxed),
                    tiles: TILES.load(Relaxed),
                    hints: HINTS.load(Relaxed),
                    switching: SWITCHING.load(Relaxed),
                };
                let v = STATE.with_borrow_mut(|(m, post)| {
                    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    if v == VK_SNAPSHOT || down && v == VK_S && held(VK_SHIFT) && (held(VK_LWIN) || held(VK_RWIN)) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    m.agree(k.vkCode as u16, Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) });
                    m.now = GetTickCount64();
                    if !m.win && std::mem::take(&mut m.hint) {
                        // Win was released where we could not see it.
                        if let Some(p) = post.as_ref() {
                            p(Key::Hint(false));
                        }
                    }
                    if on.switching && !m.alt && !held(VK_MENU) {
                        // Alt was released where we could not see it.
                        SWITCHING.store(false, Relaxed);
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    let v = m.step(k.vkCode as u16, down, &on);
                    if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                        // Before the shell gets to it, so the next key already goes to the switcher.
                        if matches!(key, Key::Switch(_)) {
                            SWITCHING.store(true, Relaxed);
                        }
                        p(key);
                    }
                    v
                });
                if v.mask {
                    mask_key();
                }
                if v.swallow {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// Install the hook. Does nothing if it is already there.
pub fn start(post: Post<Key>) {
    if THREAD.load(Relaxed) != 0 {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("keys", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post)));
        let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        if let Ok(h) = h {
            let _ = UnhookWindowsHookEx(h);
        }
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}
/// Remove the hook entirely, for example while a game runs.
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        SWITCHING.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: On = On { win: true, alt_tab: true, volume: true, clips: true, player: true, files: false, home: true, layouts: true, above: true, tiles: true, hints: true, switching: false };
    fn run(m: &mut Machine, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
        keys.iter().map(|k| m.step(k.0, k.1, on)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::Win) });
        assert!(v.iter().all(|v| !v.swallow));
    }
    #[test]
    fn holding_win_shows_what_goes_with_it() {
        let held = |on: &On| {
            let mut m = Machine::default();
            let mut v = vec![];
            for t in [1000, 1500, 2100, 2300, 2400] {
                m.now = t;
                v.push(m.step(LWIN, true, on).key);
            }
            (m, v)
        };
        let (mut m, v) = held(&ALL);
        assert_eq!(v, [None, None, None, Some(Key::Hint(true)), None]);
        // Let go: they go, and Start does not open, neither ours nor that of Windows.
        assert_eq!(m.step(LWIN, false, &ALL), Verdict { swallow: false, mask: true, key: Some(Key::Hint(false)) });
        assert_eq!(run(&mut m, &ALL, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
        // A shortcut of ours works from there, one of Windows makes room for itself.
        let mut m = held(&ALL).0;
        assert_eq!(m.step(0x33, true, &ALL).key, Some(Key::App(2, false)));
        assert_eq!(m.step(LWIN, false, &ALL).key, Some(Key::Hint(false)));
        let mut m = held(&ALL).0;
        assert_eq!(run(&mut m, &ALL, &[(0x27, true), (LWIN, false)]).iter().map(|v| (v.swallow, v.mask, v.key)).collect::<Vec<_>>(), [(false, false, Some(Key::Hint(false))), (false, false, None)]);
        // Switched off, a long press is a press.
        let (mut m, v) = held(&On { hints: false, ..ALL });
        assert!(v.iter().all(|k| k.is_none()));
        assert_eq!(m.step(LWIN, false, &On { hints: false, ..ALL }).key, Some(Key::Win));
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            assert!(run(&mut Machine::default(), &ALL, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn ctrl_and_win_open_the_home_panel() {
        const CTRL: u16 = VK_LCONTROL.0;
        let home = Verdict { swallow: false, mask: true, key: Some(Key::Home) };
        // In either order, whichever is let go first.
        for keys in [[(CTRL, true), (LWIN, true), (LWIN, false), (CTRL, false)], [(CTRL, true), (LWIN, true), (CTRL, false), (LWIN, false)], [(LWIN, true), (CTRL, true), (CTRL, false), (LWIN, false)]]
        {
            let v = run(&mut Machine::default(), &ALL, &keys);
            assert_eq!(v.iter().filter(|v| **v == home).count(), 1);
            assert_eq!(v.iter().filter(|v| v.key.is_some()).count(), 1);
        }
        // Another desktop, a window on top, and somebody who does not want it.
        for (on, k) in [(ALL, 0x27), (ALL, 0x54), (On { home: false, ..ALL }, 0x27)] {
            let v = run(&mut Machine::default(), &on, &[(CTRL, true), (LWIN, true), (k, true), (k, false), (LWIN, false), (CTRL, false)]);
            assert!(v.iter().all(|v| v.key != Some(Key::Home) && v.key != Some(Key::Win)));
        }
        // The next press of Win alone is Start again.
        let mut m = Machine::default();
        run(&mut m, &ALL, &[(CTRL, true), (LWIN, true), (LWIN, false), (CTRL, false)]);
        assert_eq!(run(&mut m, &ALL, &[(LWIN, true), (LWIN, false)])[1].key, Some(Key::Win));
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Clips) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(On { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
        // Nothing else is touched when only this is on.
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn layouts() {
        for (with, save) in [(ALT, false), (VK_LCONTROL.0, true)] {
            let keys = [(LWIN, true), (with, true), (0x32, true), (0x32, true), (0x32, false), (with, false), (LWIN, false)];
            let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &keys);
            assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::Layout(1, save)) });
            assert_eq!((v[3].key, v[3].swallow, v[4].swallow), (None, true, true));
            assert_eq!(v[5].mask, !save, "Alt alone would open a menu");
            assert!(v[6].key.is_none());
            assert!(run(&mut Machine::default(), &On { win: false, layouts: false, ..ALL }, &keys).iter().all(|v| *v == Verdict::default()));
        }
        // Alt Gr is both, and stays what it is.
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (VK_LCONTROL.0, true), (ALT, true), (0x32, true)]);
        assert_eq!(v[3], Verdict::default());
    }
    #[test]
    fn tiles_have_letters() {
        let shift = VK_LSHIFT.0;
        let keys = |k: u16| [(LWIN, true), (shift, true), (k, true), (k, true), (k, false), (shift, false), (LWIN, false)];
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &keys(0x43));
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::Tile('C')) });
        assert_eq!((v[3].key, v[3].swallow, v[4].swallow), (None, true, true));
        // Letting go of Win does not open Start.
        assert_eq!((v[6].key, v[6].mask), (None, true));
        // Win+Shift+S is a screenshot; and without Shift, or switched off, Windows has them all.
        for (on, keys) in [(ALL, &keys(0x53)[..]), (ALL, &[(LWIN, true), (0x43, true)][..]), (On { tiles: false, ..ALL }, &keys(0x43)[..])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn a_window_on_top() {
        const T: u16 = 0x54;
        let (ctrl, shift) = (VK_LCONTROL.0, VK_LSHIFT.0);
        let one = [(LWIN, true), (ctrl, true), (T, true), (T, true), (T, false), (ctrl, false), (LWIN, false)];
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &one);
        assert_eq!(v[2], Verdict { swallow: true, mask: false, key: Some(Key::Above) });
        assert_eq!((v[3].key, v[3].swallow, v[4].swallow), (None, true, true));
        assert!(v[5].key.is_none() && v[6].key.is_none());
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (ctrl, true), (shift, true), (T, true)]);
        assert_eq!(v[3].key, Some(Key::Thinner));
        // Win+T alone, or all of it switched off, stays with Windows.
        for (on, keys) in [(ALL, &[(LWIN, true), (T, true), (T, false)][..]), (On { above: false, ..ALL }, &one[..5])] {
            assert!(run(&mut Machine::default(), &on, keys).iter().all(|v| *v == Verdict::default()));
        }
    }
    #[test]
    fn the_file_manager() {
        let press = [(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)];
        for on in [On { files: true, ..ALL }, On { files: true, win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Files) });
            assert_eq!((v[2].swallow, v[3].key), (true, None));
        }
        assert!(run(&mut Machine::default(), &On { files: true, ..ALL }, &press[1..3]).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn the_small_player() {
        const TICK: u16 = 0xC0;
        let press = [(LWIN, true), (TICK, true), (TICK, true), (TICK, false), (LWIN, false)];
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::Player) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: false, mask: true, key: None }, "start must not open afterwards");
        }
        // Switched off, or without the Windows key, it is typed. Win+Z stays with Windows.
        assert!(run(&mut Machine::default(), &On { player: false, ..ALL }, &press).iter().all(|v| *v == Verdict::default()));
        assert!(run(&mut Machine::default(), &ALL, &[(TICK, true), (TICK, false), (LWIN, true), (0x5A, true), (0x5A, false)]).iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn alt_tab() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1].key, Some(Key::Switch(false)));
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (0x31, true), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, key: Some(Key::SwitchKey(0x31)) });
        assert_eq!(v[2], Verdict { swallow: false, mask: true, key: Some(Key::SwitchDone) });
    }
    #[test]
    fn releases_follow_their_presses() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = 0x57;
        let mut m = Machine::default();
        // AltGr is Ctrl and Alt together; W was held before.
        run(&mut m, &ALL, &[(W, true), (CTRL, true), (VK_RMENU.0, true), (TAB, true)]);
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, false), (TAB, false), (0x31, true), (VK_RMENU.0, false)]);
        assert!(v[0].swallow, "repeats belong to the switcher");
        assert!(!v[1].swallow && !v[2].swallow, "Windows saw these go down");
        assert!(v[3].swallow, "and this one it did not");
        assert!(run(&mut m, &ALL, &[(0x31, false)])[0].swallow, "even when the switcher is gone");
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false });
        assert_eq!(m.step(0x41, true, &ALL), Verdict::default(), "just the letter a");
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = On { win: false, alt_tab: false, volume: false, clips: false, player: false, files: false, home: false, layouts: false, above: false, tiles: false, hints: false, switching: false };
        let v = run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
}
