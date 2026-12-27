//! The volume slider inside Spotify. The program keeps it to itself: Windows' mixer turns the same
//! sound down a second time and moves nothing in there. What it does show is the slider that screen
//! readers use, and that one works from outside, also while its window is minimized.
use crate::util::{file_stem, id, process_path};
use crate::Post;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Knob {
    /// Not looked for yet.
    #[default]
    Unknown,
    /// Looked for, and not there.
    Missing,
    At {
        level: f32,
        step: f32,
    },
}
impl Knob {
    /// The nearest place it can stand at.
    pub fn snap(self, v: f32) -> f32 {
        match self {
            Knob::At { step, .. } if step > 0.0 => ((v / step).round() * step).clamp(0.0, 1.0),
            _ => v.clamp(0.0, 1.0),
        }
    }
}
/// Whether a player has a slider of its own that is known here.
pub fn known(app: &str) -> bool {
    app.to_lowercase().contains("spotify")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Somebody sees it. Only then it is looked at.
    Watch(bool),
    Set(f32),
}

fn windows_of(stem: &str) -> Vec<isize> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let mut class = [0u16; 32];
        let n = GetClassNameW(h, &mut class) as usize;
        if String::from_utf16_lossy(&class[..n]).starts_with("Chrome_WidgetWin") {
            (*(l.0 as *mut Vec<isize>)).push(id(h));
        }
        true.into()
    }
    let mut v: Vec<isize> = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut v as isize)) };
    v.retain(|h| process_path(crate::wins::pid(crate::util::hwnd(*h))).is_some_and(|p| file_stem(&p).eq_ignore_ascii_case(stem)));
    v
}
/// The one slider that goes from nought to one; the others count seconds and widths.
fn find(a: &IUIAutomation) -> Option<IUIAutomationRangeValuePattern> {
    unsafe {
        let sliders = a.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_SliderControlTypeId.0)).ok()?;
        for h in windows_of("Spotify") {
            let Ok(all) = a.ElementFromHandle(crate::util::hwnd(h)).and_then(|w| w.FindAll(TreeScope_Descendants, &sliders)) else { continue };
            for i in 0..all.Length().unwrap_or(0) {
                let Ok(p) = all.GetElement(i).and_then(|e| e.GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)) else { continue };
                let whole = p.CurrentMinimum().is_ok_and(|v| v == 0.0) && p.CurrentMaximum().is_ok_and(|v| v == 1.0);
                if whole && p.CurrentIsReadOnly().is_ok_and(|r| !r.as_bool()) {
                    return Some(p);
                }
            }
        }
        None
    }
}
fn read(p: &IUIAutomationRangeValuePattern) -> Option<Knob> {
    unsafe { Some(Knob::At { level: (p.CurrentValue().ok()? as f32).clamp(0.0, 1.0), step: p.CurrentSmallChange().unwrap_or(0.0) as f32 }) }
}

/// Runs until the sender is dropped.
pub fn start(post: Post<Knob>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("knob", move || unsafe {
        let Ok(a) = CoCreateInstance::<_, IUIAutomation2>(&CUIAutomation8, None, CLSCTX_ALL) else { return };
        // Otherwise every change takes the focus for a moment, and the panel with the slider closes.
        if a.SetAutoSetFocus(false).is_err() {
            return;
        }
        let (mut at, mut watch, mut last, mut misses) = (None, false, Knob::Unknown, 0);
        loop {
            let mut next = match if watch { rx.recv_timeout(Duration::from_millis(300)) } else { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => break,
            };
            let mut set = None;
            while let Some(c) = next {
                match c {
                    // A dragged slider sends many values; only the latest matters.
                    Cmd::Set(v) => set = Some(v),
                    Cmd::Watch(w) => (watch, misses) = (w, 0),
                }
                next = rx.try_recv().ok();
            }
            if !watch && set.is_none() {
                // Spotify works for whoever holds on to its slider.
                at = None;
                continue;
            }
            let known = at.as_ref().and_then(read);
            if known.is_none() {
                at = find(&a);
            }
            if let (Some(p), Some(v)) = (&at, set) {
                // It does as told at once, but often tells what it was before until it is told again.
                for _ in 0..5 {
                    let _ = p.SetValue(v as f64);
                    let _ = read(p);
                    std::thread::sleep(Duration::from_millis(50));
                    if matches!(read(p), Some(Knob::At { level, .. }) if (level - v).abs() < 0.02) {
                        break;
                    }
                }
            }
            let now = match at.as_ref().and_then(read) {
                Some(k) => {
                    misses = 0;
                    k
                }
                // The first question wakes that part of Spotify up, which takes a moment.
                None => {
                    at = None;
                    misses += 1;
                    if misses > 5 {
                        Knob::Missing
                    } else {
                        last
                    }
                }
            };
            if now != last {
                last = now;
                post(now);
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_knob_with_steps() {
        let k = Knob::At { level: 0.6, step: 0.1 };
        assert!((k.snap(0.57) - 0.6).abs() < 1e-6 && (k.snap(0.04)).abs() < 1e-6 && k.snap(1.4) == 1.0);
        assert_eq!(Knob::Missing.snap(0.57), 0.57);
        assert!(known("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify") && known("Spotify.exe") && !known("MSEdge"));
    }
}
