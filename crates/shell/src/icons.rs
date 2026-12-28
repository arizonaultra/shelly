//! Where pictures come from. A key is an app id, a path, or one of these prefixes.
use smooth_core::color::{rgb, Color};
use smooth_platform::image::Pixels;
use smooth_platform::{apps, image};
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};

/// Pixels of an app icon; depends on how fine the screens are.
pub static SIZE: AtomicI32 = AtomicI32::new(64);

/// Pictures that came with notifications.
pub const FACE: &str = "face:";

/// Pictures to look at closely: only a few of them are kept.
pub const BIG: &str = "big:";

/// The file manager, as its windows and its shortcut call it.
pub const FILES: &str = "Shelly.Files";

/// The colour its folder has now, as `0xrrggbb`.
pub static ACCENT: AtomicU32 = AtomicU32::new(0xa78bfa);

/// The folder of the file manager in the colour of the interface.
pub fn folder(accent: Color, px: u32) -> Option<Pixels> {
    let mut p = image::decode(include_bytes!("../res/files.png"), px).ok()?;
    let (hue, much, _) = accent.hsl();
    for q in p.bgra.as_chunks_mut::<4>().0 {
        let a = q[3] as f32;
        if a == 0.0 {
            continue;
        }
        let c = Color { r: q[2] as f32 / a, g: q[1] as f32 / a, b: q[0] as f32 / a, a: 1.0 };
        let (_, s, l) = c.hsl();
        // How light everything is stays; the picture itself is about as strong as a colour gets.
        let was = c.luminance();
        let c = Color::from_hsl(hue, s * (much / 0.85).min(1.0), l);
        // Green and yellow look lighter than violet does: the folder stays about as dark as it was.
        let dark = ((0.6 - l) / 0.2).clamp(0.0, 1.0);
        let k = 1.0 + ((was / c.luminance().max(1e-4)).powf(1.0 / 2.2).min(1.0) - 1.0) * dark;
        let c = Color { r: c.r * k, g: c.g * k, b: c.b * k, a: 1.0 };
        for (to, v) in q.iter_mut().zip([c.b, c.g, c.r]) {
            *to = (v * a).round().clamp(0.0, a) as u8;
        }
    }
    Some(p)
}
/// Slow; runs on a worker thread.
pub fn load(key: &str) -> Option<Pixels> {
    if key == FILES {
        return folder(rgb(ACCENT.load(Relaxed)), SIZE.load(Relaxed) as u32);
    }
    if let Some(p) = key.strip_prefix("preview:") {
        return apps::preview(p, 256);
    }
    if let Some(p) = key.strip_prefix(BIG) {
        return image::load(p, crate::jobs::BIG).ok().or_else(|| apps::preview(p, 256));
    }
    if let Some(p) = key.strip_prefix("wall:") {
        return image::load(p, 280).ok();
    }
    if let Some(p) = key.strip_prefix(FACE) {
        return image::load(p, 128).ok();
    }
    if key.starts_with("tray:") || key.is_empty() {
        return None;
    }
    let ext = std::path::Path::new(key).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // An icon chosen by the user.
    if key.contains(":\\") && ["png", "jpg", "jpeg", "ico", "webp", "bmp"].contains(&ext.as_str()) {
        return image::load(key, 96).ok();
    }
    apps::icon(key, SIZE.load(Relaxed)).or_else(|| apps::sender_icon(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_folder_takes_the_colour() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        for hex in [0xc084fc, 0x3b82f6, 0x22c55e, 0xeab308, 0xef4444, 0xffffff] {
            let p = folder(rgb(hex), 128).unwrap();
            assert_eq!((p.w, p.h), (128, 128));
            let at = |x: usize, y: usize| <[u8; 4]>::try_from(&p.bgra[(y * 128 + x) * 4..][..4]).unwrap();
            let col = |q: [u8; 4]| Color { r: q[2] as f32 / 255.0, g: q[1] as f32 / 255.0, b: q[0] as f32 / 255.0, a: 1.0 };
            assert_eq!(at(2, 2)[3], 0);
            let (front, shell) = (at(20, 80), at(67, 67));
            assert_eq!((front[3], shell[3]), (255, 255));
            // The ring stands out from the folder in every colour.
            assert!(col(front).contrast(col(shell)) > 2.5, "{hex:x}");
            let (h, s, _) = col(front).hsl();
            let want = rgb(hex).hsl();
            let off = (h - want.0).abs();
            assert!(if want.1 < 0.01 { s < 0.03 } else { off.min(360.0 - off) < 5.0 }, "{hex:x} {h} {want:?}");
            assert!(p.hicon().is_some());
            if let Ok(dir) = std::env::var("SHELLY_SHOTS") {
                for px in [16, 32, 256] {
                    image::save_png(&std::path::Path::new(&dir).join(format!("fi-{hex:06x}-{px}.png")), &folder(rgb(hex), px).unwrap()).unwrap();
                }
                std::fs::write(std::path::Path::new(&dir).join("fi.ico"), image::ico(&[16, 32, 48, 256].map(|px| folder(rgb(hex), px).unwrap()))).unwrap();
            }
        }
    }
}
