//! What is in a ZIP file, as if it were a folder. Only the list at its end is read; taking things out
//! is left to Windows, which knows such paths too.
use smooth_core::files::{join, Entry};
use std::collections::HashSet;
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use std::path::Path;
use windows::Win32::Globalization::*;

/// The archive a path leads into, and the way inside it: `C:\a.zip\b\c` is `C:\a.zip` and `b\c`.
pub fn inside(p: &str) -> Option<(String, String)> {
    let low = p.to_ascii_lowercase();
    low.match_indices(".zip")
        .map(|(i, _)| i + 4)
        .filter(|i| matches!(low.as_bytes().get(*i), None | Some(b'\\')))
        .find(|i| Path::new(&p[..*i]).is_file())
        .map(|i| (p[..i].into(), p[i..].trim_start_matches('\\').into()))
}

struct Item {
    /// With backslashes, and without one at the end.
    name: String,
    folder: bool,
    size: u64,
    modified: i64,
}
fn bad() -> Error {
    Error::new(ErrorKind::InvalidData, "not a ZIP")
}
fn num(b: &[u8], at: usize, n: usize) -> Result<u64> {
    let v = at.checked_add(n).and_then(|end| b.get(at..end)).ok_or_else(bad)?;
    Ok(v.iter().rev().fold(0, |a, x| a << 8 | *x as u64))
}
/// Names from before Unicode are in the letters of old DOS.
fn name(b: &[u8], utf8: bool) -> String {
    if utf8 || b.is_ascii() {
        return String::from_utf8_lossy(b).into_owned();
    }
    let mut out = vec![0u16; b.len() * 2];
    let n = unsafe { MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut out)) };
    String::from_utf16_lossy(&out[..n.max(0) as usize])
}
fn moment(date: u64, time: u64) -> i64 {
    let (y, m, d) = (1980 + (date >> 9) as i64, (date >> 5 & 15) as i64, (date & 31) as i64);
    if !(1..=12).contains(&m) || d == 0 {
        return 0;
    }
    // A date to days, after Howard Hinnant.
    let y = y - (m <= 2) as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let (era, yoe) = (y / 400, y % 400);
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    days * 86400 + (time >> 11) as i64 * 3600 + (time >> 5 & 63) as i64 * 60 + (time & 31) as i64 * 2
}
fn read(path: &str) -> Result<Vec<Item>> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    let part = |f: &mut File, at: u64, n: u64| -> Result<Vec<u8>> {
        // No list is that long; what says so is broken.
        if at.checked_add(n).is_none_or(|e| e > len) || n > 256 << 20 {
            return Err(bad());
        }
        f.seek(SeekFrom::Start(at))?;
        let mut b = vec![0; n as usize];
        f.read_exact(&mut b)?;
        Ok(b)
    };
    // The end of it, before a remark of any length.
    let n = len.min(65_557);
    let tail = part(&mut f, len - n, n)?;
    let e = (0..tail.len().saturating_sub(21)).rev().find(|i| tail[*i..].starts_with(b"PK\x05\x06")).ok_or_else(bad)?;
    let (mut size, mut at) = (num(&tail, e + 12, 4)?, num(&tail, e + 16, 4)?);
    if (size == 0xffff_ffff || at == 0xffff_ffff || num(&tail, e + 10, 2)? == 0xffff) && e >= 20 && tail[e - 20..].starts_with(b"PK\x06\x07") {
        let big = part(&mut f, num(&tail, e - 12, 8)?, 56)?;
        (size, at) = (num(&big, 40, 8)?, num(&big, 48, 8)?);
    }
    let b = part(&mut f, at, size)?;
    let (mut v, mut i) = (vec![], 0);
    while b.get(i..).is_some_and(|b| b.starts_with(b"PK\x01\x02")) {
        let (nl, xl, cl) = (num(&b, i + 28, 2)? as usize, num(&b, i + 30, 2)? as usize, num(&b, i + 32, 2)? as usize);
        let raw = b.get(i + 46..i + 46 + nl).ok_or_else(bad)?;
        let mut size = num(&b, i + 24, 4)?;
        let mut n = name(raw, num(&b, i + 8, 2)? & 0x800 != 0);
        let mut x = i + 46 + nl;
        while x + 4 <= i + 46 + nl + xl {
            let (id, l) = (num(&b, x, 2)?, num(&b, x + 2, 2)? as usize);
            match id {
                1 if size == 0xffff_ffff => size = num(&b, x + 4, 8)?,
                0x7075 if l > 5 => n = String::from_utf8_lossy(b.get(x + 9..x + 4 + l).ok_or_else(bad)?).into_owned(),
                _ => {}
            }
            x += 4 + l;
        }
        let n = n.replace('/', "\\");
        let folder = n.ends_with('\\');
        let modified = moment(num(&b, i + 14, 2)?, num(&b, i + 12, 2)?);
        v.push(Item { name: n.trim_matches('\\').into(), folder, size, modified });
        i += 46 + nl + xl + cl;
    }
    Ok(v)
}
/// What is in this folder of the archive.
pub fn list(zip: &str, dir: &str) -> Result<Vec<Entry>> {
    let at = join(zip, dir);
    let at = at.trim_end_matches('\\');
    let (mut seen, mut out) = (HashSet::new(), vec![]);
    let mut there = dir.is_empty();
    for i in read(zip)? {
        let rest = if dir.is_empty() {
            i.name.as_str()
        } else {
            match i.name.get(..dir.len()).filter(|d| d.to_lowercase() == dir.to_lowercase()).map(|_| &i.name[dir.len()..]) {
                Some(r) if r.is_empty() || r.starts_with('\\') => {
                    there = true;
                    r.trim_start_matches('\\')
                }
                _ => continue,
            }
        };
        // Folders are often only there because something is in them.
        let (name, deeper) = rest.split_once('\\').map_or((rest, false), |x| (x.0, true));
        if name.is_empty() || !seen.insert(name.to_lowercase()) {
            continue;
        }
        let folder = i.folder || deeper;
        out.push(Entry { name: name.into(), path: join(at, name), folder, size: if folder { 0 } else { i.size }, modified: if deeper { 0 } else { i.modified }, hidden: false });
    }
    if there {
        Ok(out)
    } else {
        Err(ErrorKind::NotFound.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bulk::Gauge;
    use crate::disk::{self, Op};
    use std::sync::Arc;
    #[test]
    fn a_folder_that_is_a_file() {
        unsafe { windows::Win32::System::Ole::OleInitialize(None).unwrap() };
        let d = std::env::temp_dir().join(format!("shelly-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(r"Проект\in\deep")).unwrap();
        std::fs::write(d.join(r"Проект\файл.txt"), "привет").unwrap();
        std::fs::write(d.join(r"Проект\in\deep\x.txt"), "x").unwrap();
        let d = d.to_string_lossy().into_owned();
        let g = Arc::new(Gauge::default());
        let zip = join(&d, "a.zip");
        let o = disk::run(&Op::Zip(vec![join(&d, "Проект")], zip.clone()), 0, &g);
        assert_eq!(o.error, None);
        let names = |p: &str| {
            let mut v: Vec<_> = disk::list(p).unwrap().into_iter().map(|e| (e.name, e.folder, e.size)).collect();
            v.sort();
            v
        };
        assert_eq!(names(&zip), [("Проект".to_string(), true, 0)]);
        let inner = join(&zip, "Проект");
        assert_eq!(names(&inner), [("in".to_string(), true, 0), ("файл.txt".into(), false, 12)]);
        assert_eq!(names(&join(&inner, r"in\deep")), [("x.txt".to_string(), false, 1)]);
        assert!(disk::list(&join(&inner, "nowhere")).is_err());
        assert_eq!(inside(&inner), Some((zip.clone(), "Проект".into())));
        assert_eq!(inside(&join(&d, "b.zip\\x")), None);
        // One file out of it, then all of it.
        std::fs::create_dir(join(&d, "one")).unwrap();
        let o = disk::run(&Op::Copy(vec![join(&inner, "файл.txt")], join(&d, "one")), 0, &g);
        assert_eq!(o.error, None);
        assert_eq!(std::fs::read_to_string(join(&d, r"one\файл.txt")).unwrap(), "привет");
        let o = disk::run(&Op::Unpack(zip.clone(), join(&d, "all")), 0, &g);
        assert_eq!((o.error, std::fs::read_to_string(join(&d, r"all\Проект\in\deep\x.txt")).unwrap()), (None, "x".into()));
        // Broken ones say so.
        let b = std::fs::read(&zip).unwrap();
        for cut in [0, 10, b.len() / 2, b.len() - 3] {
            std::fs::write(join(&d, "bad.zip"), &b[..cut]).unwrap();
            assert!(disk::list(&join(&d, "bad.zip")).is_err(), "{cut}");
        }
        for k in 0..b.len() {
            let mut c = b.clone();
            c[k] ^= 0xff;
            std::fs::write(join(&d, "odd.zip"), &c).unwrap();
            let _ = disk::list(&join(&d, "odd.zip"));
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn old_dates() {
        assert_eq!(smooth_core::files::date_text(moment((2026 - 1980) << 9 | 12 << 5 | 27, 13 << 11 | 5 << 5)), "27.12.2026 13:05");
        assert_eq!(moment(0, 0), 0);
    }
}
