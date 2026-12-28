//! A thin line in one colour around the window in front. Windows draws it itself, so it stays with the
//! window wherever it goes and costs nothing.
use crate::util::{hwnd, thread};
use std::sync::mpsc::{channel, Sender};
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Graphics::Dwm::*;

/// The colour of Windows.
const NONE: u32 = 0xffff_ffff;
const STEPS: u32 = 12;

/// A window and a colour.
type Worn = (isize, [u8; 3]);
static TO: Mutex<Option<Sender<Worn>>> = Mutex::new(None);
/// The window that wears it now. Held while its line is drawn, so that nothing comes after the end.
static ON: Mutex<Worn> = Mutex::new((0, [0; 3]));

fn draw(h: isize, c: u32) {
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_BORDER_COLOR, &c as *const _ as _, 4);
    }
}
/// From a quiet grey to the colour, as Windows wants it.
fn mix(c: [u8; 3], step: u32) -> u32 {
    let one = |v: u8| 0x46 + (v as i32 - 0x46) * step as i32 / STEPS as i32;
    (one(c[0]) | one(c[1]) << 8 | one(c[2]) << 16) as u32
}
/// This window is in front now. The line lights up around it, and the one before loses its own.
pub fn front(h: isize, colour: [u8; 3]) {
    let mut to = TO.lock().unwrap();
    let to = to.get_or_insert_with(|| {
        let (tx, rx) = channel::<Worn>();
        thread("edge", move || {
            let mut next = rx.recv().ok();
            while let Some((h, c)) = next.take() {
                {
                    let mut on = ON.lock().unwrap();
                    if *on == (h, c) {
                        // Whoever ends the line must not have to wait until the next window comes.
                        drop(on);
                        next = rx.recv().ok();
                        continue;
                    }
                    if on.0 != 0 && on.0 != h {
                        draw(on.0, NONE);
                    }
                    *on = (h, c);
                }
                for k in 1..=STEPS {
                    // Somebody else came to the front meanwhile, or it was switched off.
                    let on = ON.lock().unwrap();
                    if *on != (h, c) {
                        break;
                    }
                    draw(h, mix(c, k));
                    drop(on);
                    if let Ok(n) = rx.recv_timeout(Duration::from_millis(16)) {
                        next = Some(n);
                        break;
                    }
                }
                if next.is_none() {
                    next = rx.recv().ok();
                }
            }
        });
        tx
    });
    let _ = to.send((h, colour));
}
/// No line around anything.
pub fn off() {
    let mut on = ON.lock().unwrap();
    if on.0 != 0 {
        draw(on.0, NONE);
        *on = (0, [0; 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_can_be_ended_while_nothing_happens() {
        // There is no such window; that does not matter here.
        for _ in 0..3 {
            front(0x7fff_fff0, [1, 2, 3]);
        }
        std::thread::sleep(Duration::from_millis(400));
        let (tx, rx) = channel();
        thread("end", move || {
            off();
            let _ = tx.send(());
        });
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok(), "stuck");
    }
    #[test]
    fn the_line_ends_in_its_colour() {
        assert_eq!(mix([0xc0, 0x84, 0xfc], STEPS), 0x00fc_84c0);
        assert_eq!(mix([0, 0, 0], 0), 0x0046_4646);
    }
}
