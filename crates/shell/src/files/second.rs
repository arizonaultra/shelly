//! What is chosen, as big as another screen. It follows the window and never takes the keyboard.
use super::*;
use smooth_compose::{Gfx, Layer};
use smooth_platform::util::{self, Monitor};
use std::rc::Rc;
use windows::core::{w, Interface, Result};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::{Desktop::DesktopWindowTarget, SpriteVisual};
use windows_numerics::{Vector2, Vector3};

pub struct Second {
    win: HWND,
    _target: DesktopWindowTarget,
    layer: Layer,
    film: SpriteVisual,
    at: Monitor,
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // A click on it ends it; the window it belongs to does that.
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if let Ok(owner) = GetWindow(h, GW_OWNER) {
                    let _ = PostMessageW(Some(owner), super::window::ALONE, WPARAM(0), LPARAM(0));
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

impl Second {
    /// On the first screen the window is not on. None: there is only one.
    pub fn open(gfx: &Rc<Gfx>, owner: HWND) -> Result<Option<Second>> {
        let here = util::monitor_of(owner.0 as isize);
        // `SMOOTH_TEST`: on the same screen, behind everything.
        let quiet = std::env::var_os("SMOOTH_TEST").is_some();
        let Some(at) = util::monitors().into_iter().find(|m| quiet || m.id != here) else { return Ok(None) };
        unsafe {
            let hi = GetModuleHandleW(None)?;
            let class = w!("ShellyFilesSecond");
            // Known already from the second time on.
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() });
            let style = WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | if quiet { Default::default() } else { WS_EX_TOPMOST };
            let win = CreateWindowExW(style, class, w!("Shelly Files"), WS_POPUP, at.x, at.y, at.w, at.h, Some(owner), None, Some(hi.into()), None)?;
            let made = (|| {
                let c = &gfx.compositor;
                let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(win, false)?;
                let layer = gfx.layer()?;
                target.SetRoot(&layer.visual)?;
                let film = c.CreateSpriteVisual()?;
                layer.visual.Children()?.InsertAtTop(&film)?;
                Ok(Second { win, _target: target, layer, film, at: at.clone() })
            })();
            match made {
                Ok(s) => {
                    if quiet {
                        let _ = SetWindowPos(win, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
                    } else {
                        let _ = ShowWindow(win, SW_SHOWNOACTIVATE);
                    }
                    Ok(Some(s))
                }
                Err(e) => {
                    let _ = DestroyWindow(win);
                    Err(e)
                }
            }
        }
    }
    pub fn paint(&self, m: &Model, player: Option<&work::Player>) -> Result<()> {
        let k = self.at.scale;
        let (w, h) = (self.at.w as f32 / k, self.at.h as f32 / k);
        self.layer.paint(w, h, k, |p| {
            view::far(m, p, w, h);
        })?;
        match player.filter(|_| m.shown().is_some_and(|e| is_film(&e.name))) {
            Some(p) => {
                self.film.SetBrush(&p.visual.Brush()?)?;
                self.film.SetOffset(Vector3::default())?;
                self.film.SetSize(Vector2 { X: self.at.w as f32, Y: self.at.h as f32 })?;
                self.film.SetIsVisible(true)
            }
            None => self.film.SetIsVisible(false),
        }
    }
    /// In pixels.
    pub fn size(&self) -> (f32, f32) {
        (self.at.w as f32, self.at.h as f32)
    }
    /// Is the screen still there, and the window not on it?
    pub fn fits(&self, owner: HWND) -> bool {
        util::monitor_of(owner.0 as isize) != self.at.id && util::monitors().iter().any(|m| m.id == self.at.id && (m.x, m.y, m.w, m.h) == (self.at.x, self.at.y, self.at.w, self.at.h))
    }
}
impl Drop for Second {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.win) };
    }
}
