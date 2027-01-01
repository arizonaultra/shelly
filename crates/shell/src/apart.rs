//! The plain windows, tried for real. Run on a desktop of its own, where nobody sees them:
//! `shelly-tests --ignored apart`.
use crate::{area, pinned, rest, zones};
use smooth_core::rect;
use smooth_platform::{util, wins};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn wait(name: PCWSTR, there: bool) -> Option<HWND> {
    let t = Instant::now();
    while t.elapsed().as_secs() < 6 {
        let w = unsafe { FindWindowW(name, None) }.ok().filter(|w| unsafe { IsWindowVisible(*w) }.as_bool());
        if w.is_some() == there {
            return w;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!("{} {there}", unsafe { name.display() });
}
fn send(h: HWND, m: u32, w: usize, (x, y): (i32, i32)) {
    unsafe { SendMessageW(h, m, Some(WPARAM(w)), Some(LPARAM((y << 16 | x & 0xffff) as isize))) };
}
fn size(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r).unwrap() };
    (r.right - r.left, r.bottom - r.top)
}

#[test]
#[ignore = "opens windows"]
fn apart() {
    let (tx, rx) = channel();
    area::choose(move |a| tx.send(a).unwrap());
    let w = wait(w!("ShellyArea"), true).unwrap();
    send(w, WM_LBUTTONDOWN, 1, (100, 120));
    send(w, WM_MOUSEMOVE, 1, (400, 300));
    unsafe { windows::Win32::Graphics::Gdi::UpdateWindow(w).unwrap() };
    send(w, WM_LBUTTONUP, 0, (499, 319));
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), Some([100, 120, 400, 200]));
    wait(w!("ShellyArea"), false);

    area::ruler();
    let w = wait(w!("ShellyArea"), true).unwrap();
    send(w, WM_LBUTTONDOWN, 1, (10, 10));
    send(w, WM_LBUTTONUP, 0, (200, 90));
    send(w, WM_KEYDOWN, VK_ESCAPE.0 as usize, (0, 0));
    wait(w!("ShellyArea"), false);

    let file = std::env::temp_dir().join("shelly-pin-test.png");
    let p = smooth_platform::image::Pixels { w: 400, h: 200, bgra: [40u8, 90, 200, 255].repeat(80_000) };
    smooth_platform::image::save_png(&file, &p).unwrap();
    pinned::pin(file.to_string_lossy().into());
    let w = wait(w!("ShellyPinned"), true).unwrap();
    let before = size(w);
    assert_eq!(before, (400, 200));
    send(w, WM_MOUSEWHEEL, 120 << 16, (500, 500));
    assert_eq!(size(w), (440, 220));
    send(w, WM_MOUSEWHEEL, 120 << 16 | 8, (500, 500));
    send(w, WM_KEYDOWN, VK_ESCAPE.0 as usize, (0, 0));
    wait(w!("ShellyPinned"), false);
    let _ = std::fs::remove_file(file);

    let face = rest::Face {
        view: None,
        spare: true,
        night: false,
        time: "12:34".into(),
        date: "d".into(),
        weather: String::new(),
        cover: None,
        title: "t".into(),
        artist: "a".into(),
        tint: smooth_core::color::rgb(0xa78bfa),
        progress: Some((0.4, "x".into())),
    };
    rest::start(face);
    let w = wait(w!("ShellyRest"), true).unwrap();
    std::thread::sleep(Duration::from_millis(700));
    assert!(rest::open());
    send(w, WM_KEYDOWN, VK_SPACE.0 as usize, (0, 0));
    wait(w!("ShellyRest"), false);

    zones::tried();
    unsafe {
        let me = area::class(w!("ShellyPlain"), Some(plain), IDC_ARROW).unwrap();
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("ShellyPlain"), w!("x"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 50, 50, 500, 400, None, None, Some(me), None).unwrap();
        let to = rect(300.0, 100.0, 700.0, 500.0);
        assert!(wins::fit(util::id(h), to));
        let f = wins::frame(util::id(h)).unwrap();
        println!("{f:?}");
        assert!([f.x - to.x, f.y - to.y, f.w - to.w, f.h - to.h].iter().all(|d| d.abs() < 1.5), "{f:?}");
        DestroyWindow(h).unwrap();
    }
}
unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}
