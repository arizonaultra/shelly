//! Notices when the shell itself has stopped answering, and writes down where it was. Without that a
//! hang leaves nothing behind that would tell what to mend.
use smooth_platform::util;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Windows gives up on a program after five seconds.
const PATIENCE: u32 = 3000;
const WORDS: usize = 2048;

#[repr(C, align(16))]
struct Place(CONTEXT);

/// Look after the thread that calls this and the window `host` that belongs to it.
pub fn start(host: isize) {
    let main = unsafe { GetCurrentThreadId() };
    util::thread("pulse", move || {
        let told = AtomicBool::new(false);
        loop {
            std::thread::sleep(Duration::from_secs(4));
            let h = util::hwnd(host);
            let ok = unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_NORMAL, PATIENCE, None).0 != 0 };
            if ok {
                told.store(false, Relaxed);
            } else if !unsafe { IsWindow(Some(h)).as_bool() } {
                return;
            } else if !told.swap(true, Relaxed) {
                let _ = std::fs::write(util::data_dir().join("hang.txt"), format!("{} {}\n{}", smooth_core::APP, env!("CARGO_PKG_VERSION"), trace(main)));
            }
        }
    });
}

/// Every place in a program that lies on the stack of a thread, the latest first. Some are left from
/// earlier calls; together they still show the way.
fn trace(id: u32) -> String {
    let (mut place, mut words, mut got) = (Box::new(Place(CONTEXT { ContextFlags: CONTEXT_FULL_AMD64, ..Default::default() })), vec![0u64; WORDS], 0usize);
    unsafe {
        let Ok(t) = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT, false, id) else { return String::new() };
        // Nothing may ask for memory while it stands still: it may be holding the lock for that.
        if SuspendThread(t) != u32::MAX {
            if GetThreadContext(t, &mut place.0).is_ok() {
                let _ = ReadProcessMemory(GetCurrentProcess(), place.0.Rsp as *const _, words.as_mut_ptr() as _, WORDS * 8, Some(&mut got));
                if got == 0 {
                    // Less is left of the stack than that.
                    let _ = ReadProcessMemory(GetCurrentProcess(), place.0.Rsp as *const _, words.as_mut_ptr() as _, 4096 - (place.0.Rsp as usize & 4095), Some(&mut got));
                }
            }
            ResumeThread(t);
        }
        let _ = CloseHandle(t);
    }
    words.truncate(got / 8);
    std::iter::once(place.0.Rip).chain(words).filter_map(whose).collect::<Vec<_>>().join("\n")
}
/// `module+offset` of an address, if there is a program at it.
fn whose(at: u64) -> Option<String> {
    if at < 0x10000 {
        return None;
    }
    unsafe {
        let mut m = HMODULE::default();
        GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, PCWSTR(at as _), &mut m).ok()?;
        let mut b = [0u16; 260];
        let n = GetModuleFileNameW(Some(m), &mut b) as usize;
        let name = String::from_utf16_lossy(&b[..n]);
        Some(format!("{}+{:x}", name.rsplit('\\').next()?, at - m.0 as u64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_thread_that_waits_is_found() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            tx.send(unsafe { GetCurrentThreadId() }).unwrap();
            std::thread::sleep(Duration::from_secs(3));
        });
        let id = rx.recv().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let s = trace(id);
        assert!(s.starts_with("ntdll.dll+") && s.lines().any(|l| l.starts_with("shelly")), "{s}");
    }
}
