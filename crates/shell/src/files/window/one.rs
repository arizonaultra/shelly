//! One window for everything: what would open another one is a tab in the one that is there.
use super::*;
use windows::Win32::System::Threading::*;

/// What is handed to the window that is there.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// A folder to open.
    Open = 1,
    /// A tab of a window that closes: not needed if it is here already.
    Join = 2,
    /// Started without a folder.
    Plain = 3,
}
thread_local!(static CAME: RefCell<Vec<(Way, String)>> = const { RefCell::new(vec![]) });

/// Held while a window comes into being.
pub struct Turn(HANDLE);
impl Turn {
    pub fn take() -> Turn {
        // Each data folder has its own.
        let of = util::data_dir().to_string_lossy().to_lowercase().replace(['\\', ':'], "-");
        unsafe {
            let h = CreateMutexW(None, false, &HSTRING::from(format!("Local\\ShellyFiles{of}"))).unwrap_or_default();
            if !h.is_invalid() {
                WaitForSingleObject(h, 6000);
            }
            Turn(h)
        }
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = ReleaseMutex(self.0);
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn all() -> Vec<HWND> {
    let mut v = vec![];
    let mut h = HWND::default();
    while let Ok(n) = unsafe { FindWindowExW(None, Some(h), CLASS, None) } {
        v.push(n);
        h = n;
    }
    // One that only finishes copying is hidden, and about to go.
    v.retain(|h| unsafe { IsWindowVisible(*h) }.as_bool());
    v
}
/// The window that is there, the topmost of several.
pub fn window() -> Option<HWND> {
    all().into_iter().next()
}
fn send(to: HWND, way: Way, path: &str) -> bool {
    let v: Vec<u16> = path.encode_utf16().collect();
    let c = COPYDATASTRUCT { dwData: way as usize, cbData: (v.len() * 2) as u32, lpData: v.as_ptr() as _ };
    let mut got = 0;
    unsafe { SendMessageTimeoutW(to, WM_COPYDATA, WPARAM(0), LPARAM(&c as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut got)) };
    got == 1
}
/// `true` when the window that is there takes it, and no other one is needed.
pub fn hand_over(path: &str) -> bool {
    let Some(to) = window() else { return false };
    let ok = match path {
        "" => send(to, Way::Plain, ""),
        "::" => send(to, Way::Open, ""),
        p => send(to, Way::Open, &tidy(p)),
    };
    if ok && std::env::var_os("SMOOTH_TEST").is_none() {
        smooth_platform::wins::activate(id(to));
    }
    ok
}
pub fn hear(h: HWND, c: &COPYDATASTRUCT) -> bool {
    let way = match c.dwData {
        1 => Way::Open,
        2 => Way::Join,
        3 => Way::Plain,
        _ => return false,
    };
    if c.cbData > 0x1_0000 || (c.lpData.is_null() && c.cbData > 0) || with(|a| a.closing) == Some(true) {
        return false;
    }
    let bytes = if c.cbData == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) } };
    let v: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
    CAME.with_borrow_mut(|q| q.push((way, String::from_utf16_lossy(&v))));
    if with(|_| ()).is_none() {
        // In the middle of something, a menu perhaps.
        unsafe { SetTimer(Some(h), AGAIN, 20, None) };
    }
    true
}
/// Give all tabs to `to` and close.
pub fn join(h: HWND, to: HWND) {
    let tabs = with(|a| a.m.dialog.is_none().then(|| a.m.panes.iter().take(1 + a.m.saved.dual as usize).flat_map(|p| p.tabs.iter().map(|t| t.path.clone())).collect::<Vec<_>>())).flatten();
    // Something is being asked here; that is not thrown away.
    let Some(tabs) = tabs else { return };
    if tabs.iter().all(|p| send(to, Way::Join, p)) {
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

impl App {
    /// Open what other windows and programs have sent, as soon as nothing is being asked here.
    pub(super) fn arrive(&mut self) {
        if CAME.with_borrow(|q| q.is_empty()) {
            return;
        }
        match self.m.dialog {
            None => {}
            Some(Dialog::Map(_) | Dialog::Help) => self.dialog(None),
            _ => return,
        }
        if self.m.big {
            self.look_at(false);
        }
        for (way, p) in CAME.take() {
            let n = self.m.active;
            match way {
                Way::Join if self.m.panes.iter().any(|x| x.tabs.iter().any(|t| t.path.eq_ignore_ascii_case(&p))) => {}
                Way::Join => {
                    let mut tab = Tab::at(&p);
                    tab.wear(self.m.shape_of(&p));
                    let end = self.m.panes[n].tabs.len();
                    self.m.panes[n].insert(end, tab, true);
                }
                Way::Open => self.new_tab(n, &p),
                Way::Plain => {
                    let here = self.m.tab().path.clone();
                    self.new_tab(n, &here);
                }
            }
        }
        self.all();
    }
    /// In a window of its own, or in a tab if there is to be only one.
    pub(super) fn apart(&mut self, p: &str) {
        if !self.m.saved.single {
            return new_window(p);
        }
        if self.m.dialog.is_some() {
            self.dialog(None);
        }
        self.new_tab(self.m.active, p);
    }
    pub(super) fn apart_line(&self) -> &'static str {
        if self.m.saved.single {
            Cmd::OpenTab.name()
        } else {
            t("Open in a new window", "Открыть в новом окне")
        }
    }
    pub(super) fn single(&mut self) {
        self.m.saved.single ^= true;
        self.save();
        if self.m.saved.single {
            for h in all().into_iter().filter(|h| id(*h) != self.win) {
                unsafe {
                    let _ = PostMessageW(Some(h), JOIN, WPARAM(self.win as usize), LPARAM(0));
                }
            }
            self.say(t("New windows open as tabs here", "Новые окна теперь открываются здесь вкладками"));
        } else {
            self.say(t("There can be several windows again", "Снова можно открывать несколько окон"));
        }
    }
}
