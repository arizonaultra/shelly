//! Reading the text in a picture, with what Windows has for it. It knows one language at a time, so every
//! one that is installed has a go, and the most sensible answer wins.
use crate::image::Pixels;
use windows::core::*;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Security::Cryptography::CryptographicBuffer;

/// Letters are easier to tell apart when they are not tiny.
const TALL: u32 = 1400;

/// The text, line by line; `None` when there is none.
pub fn read(p: &Pixels) -> Option<String> {
    let k = if p.w.max(p.h) * 2 <= TALL {
        3
    } else if p.w.max(p.h) <= TALL {
        2
    } else {
        1
    };
    let big = larger(p, k);
    let b = bitmap(&big).ok()?;
    let langs = OcrEngine::AvailableRecognizerLanguages().ok()?;
    let all = langs.into_iter().filter_map(|l| {
        let cyrillic = l.LanguageTag().is_ok_and(|t| ["ru", "uk", "be", "bg", "sr", "mk"].iter().any(|c| t.to_string().starts_with(c)));
        let e = OcrEngine::TryCreateFromLanguage(&l).ok()?;
        let r = e.RecognizeAsync(&b).ok()?.join().ok()?;
        let lines: Vec<String> = r.Lines().ok()?.into_iter().filter_map(|l| l.Text().ok()).map(|t| t.to_string()).collect();
        Some((lines.join("\n"), cyrillic))
    });
    let all: Vec<_> = all.collect();
    best(all)
}
/// An engine for Cyrillic takes Latin letters for its own when there are only those, and the others know no
/// Cyrillic at all. So its answer counts only when it is mostly Cyrillic, and then before all others.
fn best(all: Vec<(String, bool)>) -> Option<String> {
    let letters = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).count();
    let real = |s: &str| {
        // Letters that look the same in both prove nothing.
        const ONLY: &str = "бгджзийлптуфцчшщъыьэюяґєії";
        let words: Vec<_> = s.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).collect();
        // Digits and Latin letters in the middle of such a word are what it could not make sense of.
        let own = words.iter().filter(|w| w.to_lowercase().chars().any(|c| ONLY.contains(c)) && !w.chars().any(|c| c.is_ascii_alphanumeric())).count();
        own * 5 >= words.len().max(1) * 2
    };
    let known = all.iter().filter(|a| a.1 && real(&a.0)).max_by_key(|a| letters(&a.0));
    let other = all.iter().filter(|a| !a.1).max_by_key(|a| letters(&a.0));
    known.or(other).or(all.first()).map(|a| a.0.trim().to_string()).filter(|t| !t.is_empty())
}
fn larger(p: &Pixels, k: u32) -> Pixels {
    if k < 2 {
        return Pixels { w: p.w, h: p.h, bgra: p.bgra.clone() };
    }
    // Smoothly: steps would look like parts of letters.
    let (w, h) = (p.w * k, p.h * k);
    let mut out = vec![255u8; (w * h * 4) as usize];
    let at = |x: u32, y: u32, c: usize| p.bgra[((y.min(p.h - 1) * p.w + x.min(p.w - 1)) * 4) as usize + c] as f32;
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (((x as f32 + 0.5) / k as f32 - 0.5).max(0.0), ((y as f32 + 0.5) / k as f32 - 0.5).max(0.0));
            let (ix, iy) = (fx as u32, fy as u32);
            let (dx, dy) = (fx - ix as f32, fy - iy as f32);
            for c in 0..3 {
                let top = at(ix, iy, c) * (1.0 - dx) + at(ix + 1, iy, c) * dx;
                let low = at(ix, iy + 1, c) * (1.0 - dx) + at(ix + 1, iy + 1, c) * dx;
                out[((y * w + x) * 4) as usize + c] = (top * (1.0 - dy) + low * dy).round() as u8;
            }
        }
    }
    Pixels { w, h, bgra: out }
}
fn bitmap(p: &Pixels) -> Result<SoftwareBitmap> {
    let data = CryptographicBuffer::CreateFromByteArray(&p.bgra)?;
    SoftwareBitmap::CreateCopyFromBuffer(&data, BitmapPixelFormat::Bgra8, p.w as i32, p.h as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_right_language_wins() {
        let v = |ru: &str, en: &str| best(vec![(en.into(), false), (ru.into(), true)]).unwrap();
        assert_eq!(v("Привет, как дела", "npv1BeT, KaK pena"), "Привет, как дела");
        assert_eq!(v("Не11о wог1d", "Hello world"), "Hello world");
        assert_eq!(v("Экспорт в Premiere Pro завершён", "3Kcnopr B Premiere Pro 3aBepweH"), "Экспорт в Premiere Pro завершён");
        assert_eq!(best(vec![("  ".into(), false)]), None);
    }
    /// Reads the picture in `PICTURE`.
    #[test]
    #[ignore]
    fn a_real_picture() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        println!("READ {:?}", read(&crate::image::load(&std::env::var("PICTURE").unwrap(), 8000).unwrap()));
    }
}
