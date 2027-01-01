//! What a removed program left in the registry. Only keys of its own and lines that lead to a program that
//! is gone are found, and nothing is taken out before all of it was written down in a file that brings it back.
use crate::apps::{self, Program};
use crate::util::{self, reg_bytes, reg_keys, reg_text};
use smooth_core::removal::{self, Entry, APP_PATHS, RUNS, SHELLS};
use std::fmt::Write as _;
use std::io::Write as _;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    /// For everybody, which takes an administrator to change.
    pub all: bool,
    /// `SOFTWARE`, or what stands for it.
    base: String,
    /// Below it.
    pub path: String,
    /// One value of the key, and not the key.
    pub value: Option<String>,
}
impl Trace {
    fn root(&self) -> HKEY {
        if self.all {
            HKEY_LOCAL_MACHINE
        } else {
            HKEY_CURRENT_USER
        }
    }
    fn key(&self) -> String {
        format!("{}\\{}", self.base, self.path)
    }
    pub fn full(&self) -> String {
        format!("{}\\{}", if self.all { "HKEY_LOCAL_MACHINE" } else { "HKEY_CURRENT_USER" }, self.key())
    }
    pub fn name(&self) -> &str {
        self.value.as_deref().unwrap_or_else(|| self.path.rsplit('\\').next().unwrap_or_default())
    }
    pub fn there(&self) -> bool {
        match &self.value {
            Some(v) => reg_bytes(self.root(), &self.key(), v).is_some(),
            None => Key::open(self.root(), &self.key()).is_some(),
        }
    }
}

const BASES: [(bool, &str); 3] = [(false, "SOFTWARE"), (true, "SOFTWARE"), (true, r"SOFTWARE\WOW6432Node")];

/// `others` are still installed: what could be theirs is not listed.
pub fn find(p: &Program, others: &[Program]) -> Vec<Trace> {
    let mut v = find_in(&BASES, &p.entry, &p.maker, others);
    // Its line in the list of programs, emptied but not taken out.
    if let Some((all, path)) = apps::place_of(&p.entry).filter(|_| !apps::listed(&p.entry)) {
        let (base, path) = path.split_at(path.find(r"\Microsoft\").unwrap_or(0));
        let t = Trace { all, base: base.into(), path: path.trim_start_matches('\\').into(), value: None };
        if t.there() {
            v.push(t);
        }
    }
    v
}
fn find_in(bases: &[(bool, &str)], e: &Entry, maker: &str, others: &[Program]) -> Vec<Trace> {
    let theirs: Vec<(Entry, String)> = others.iter().map(|p| (p.entry.clone(), p.maker.clone())).collect();
    let mut out = vec![];
    for (all, base) in bases {
        let root = if *all { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
        let at = |p: &str| if p.is_empty() { base.to_string() } else { format!("{base}\\{p}") };
        let trace = |path: String, value: Option<String>| Trace { all: *all, base: base.to_string(), path, value };
        let gone = |command: Option<String>| command.and_then(|c| removal::home_of(&c, e, &theirs)).is_some_and(|f| lost(&f));
        for p in removal::keys_left(e, maker, &theirs, &|p| reg_keys(root, &at(p))) {
            out.push(trace(p, None));
        }
        for k in reg_keys(root, &at(APP_PATHS)) {
            let p = format!("{APP_PATHS}\\{k}");
            if gone(reg_text(root, &at(&p), "")) {
                out.push(trace(p, None));
            }
        }
        for list in RUNS {
            for v in Key::open(root, &at(list)).and_then(|k| k.values()).into_iter().flatten() {
                if gone(reg_text(root, &at(list), &v.0)) {
                    out.push(trace(list.into(), Some(v.0)));
                }
            }
        }
        // The two halves of Windows share these.
        if base.ends_with("WOW6432Node") {
            continue;
        }
        for list in SHELLS {
            for k in reg_keys(root, &at(list)) {
                let p = format!("{list}\\{k}");
                if gone(reg_text(root, &at(&format!("{p}\\command")), "")) {
                    out.push(trace(p, None));
                }
            }
        }
    }
    out.retain(|t| removal::may_go(&t.path, t.value.is_some()));
    out
}
/// It is not there although its disk is.
fn lost(file: &str) -> bool {
    let p = Path::new(file);
    p.is_absolute() && p.ancestors().last().is_some_and(|d| d.exists()) && p.try_exists().is_ok_and(|x| !x)
}

/// Made up, for pictures.
pub fn sample() -> Vec<Trace> {
    let t = |all, path: &str, value: Option<&str>| Trace { all, base: "SOFTWARE".into(), path: path.into(), value: value.map(String::from) };
    vec![t(false, r"Acme\Dock", None), t(true, r"Acme\Dock", None), t(false, RUNS[0], Some("Dock")), t(true, r"Classes\Directory\shell\OpenDock", None)]
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}
impl Key {
    fn open(root: HKEY, path: &str) -> Option<Key> {
        let mut k = HKEY::default();
        unsafe { RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ, &mut k) }.is_ok().then_some(Key(k))
    }
    /// Names, kinds and bytes as they are. Nothing if one of them cannot be read.
    fn values(&self) -> Option<Vec<(String, u32, Vec<u8>)>> {
        let (mut most, mut out) = (0u32, vec![]);
        unsafe { RegQueryInfoKeyW(self.0, None, None, None, None, None, None, None, None, Some(&mut most), None, None) }.ok().ok()?;
        loop {
            let (mut b, mut n) = (vec![0u16; 16384], 16384u32);
            let (mut d, mut long, mut kind) = (vec![0u8; most as usize + 2], most + 2, 0u32);
            match unsafe { RegEnumValueW(self.0, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, Some(&mut kind), Some(d.as_mut_ptr()), Some(&mut long)) } {
                ERROR_NO_MORE_ITEMS => return Some(out),
                ERROR_SUCCESS => {
                    d.truncate(long as usize);
                    out.push((String::from_utf16(&b[..n as usize]).ok()?, kind, d));
                }
                _ => return None,
            }
        }
    }
    fn keys(&self) -> Option<Vec<String>> {
        let mut out = vec![];
        loop {
            let (mut b, mut n) = ([0u16; 256], 256);
            match unsafe { RegEnumKeyExW(self.0, out.len() as u32, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None) } {
                ERROR_NO_MORE_ITEMS => return Some(out),
                ERROR_SUCCESS => out.push(String::from_utf16(&b[..n as usize]).ok()?),
                _ => return None,
            }
        }
    }
}

const HEAD: &str = "Windows Registry Editor Version 5.00\r\n";
/// A name that would end its line early cannot be written down.
fn fair(s: &str) -> Option<&str> {
    (!s.contains(['\r', '\n', '\0'])).then_some(s)
}
fn label(v: &str) -> Option<String> {
    Some(if v.is_empty() { "@".into() } else { format!("\"{}\"", fair(v)?.replace('\\', "\\\\").replace('"', "\\\"")) })
}
fn write_value(out: &mut String, (name, kind, data): &(String, u32, Vec<u8>)) -> Option<()> {
    let _ = write!(out, "{}=hex({kind:x}):", label(name)?);
    for (n, b) in data.iter().enumerate() {
        let _ = write!(
            out,
            "{}{b:02x}",
            if n == 0 {
                ""
            } else if n % 24 == 0 {
                ",\\\r\n  "
            } else {
                ","
            }
        );
    }
    out.push_str("\r\n");
    Some(())
}
fn write_key(out: &mut String, root: HKEY, full: &str, path: &str) -> Option<()> {
    let k = Key::open(root, path)?;
    let _ = write!(out, "\r\n[{}]\r\n", fair(full)?);
    k.values()?.iter().try_for_each(|v| write_value(out, v))?;
    k.keys()?.iter().try_for_each(|s| write_key(out, root, &format!("{full}\\{s}"), &format!("{path}\\{s}")))
}
/// The text of a file that puts it all back. Nothing if a part of it cannot be read.
fn copy_of(v: &[Trace]) -> Option<String> {
    let mut out = HEAD.to_string();
    for t in v {
        match &t.value {
            None => write_key(&mut out, t.root(), &t.full(), &t.key())?,
            Some(name) => {
                let all = Key::open(t.root(), &t.key())?.values()?;
                let _ = write!(out, "\r\n[{}]\r\n", fair(&t.full())?);
                write_value(&mut out, all.iter().find(|x| x.0 == *name)?)?;
            }
        }
    }
    Some(out)
}
/// The text of a file that takes it all out.
fn end_of(v: &[Trace]) -> Option<String> {
    let mut out = HEAD.to_string();
    for t in v {
        let full = t.full();
        let _ = match &t.value {
            None => write!(out, "\r\n[-{}]\r\n", fair(&full)?),
            Some(name) => write!(out, "\r\n[{}]\r\n{}=-\r\n", fair(&full)?, label(name)?),
        };
    }
    Some(out)
}
fn bytes(s: &str) -> Vec<u8> {
    [0xfeff].into_iter().chain(s.encode_utf16()).flat_map(u16::to_le_bytes).collect()
}
/// In a new file, that is certainly on the disk.
fn keep(dir: &Path, name: &str, s: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let (b, mut n) = (bytes(s), 1);
    loop {
        let p = dir.join(if n == 1 { format!("{name}.reg") } else { format!("{name} ({n}).reg") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut f) => {
                f.write_all(&b)?;
                f.sync_all()?;
                drop(f);
                return if std::fs::read(&p)? == b { Ok(p) } else { Err(std::io::ErrorKind::InvalidData.into()) };
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Take them out. What comes back is the file that undoes it; whether all are gone is to be looked at.
/// Nothing was touched when there is no such file.
pub fn remove(v: &[Trace], program: &str) -> std::result::Result<PathBuf, String> {
    let dir = util::data_dir().join("registry");
    let v: Vec<Trace> = v.iter().filter(|t| removal::may_go(&t.path, t.value.is_some()) && t.there()).cloned().collect();
    let text = copy_of(&v).ok_or_else(String::new)?;
    let name: String = program.chars().filter(|c| !r#"<>:"/\|?*"#.contains(*c) && !c.is_control()).take(60).collect();
    let when = smooth_core::date::stamp(util::local_now()).replace(':', "-");
    let copy = keep(&dir, format!("{} {when}", name.trim()).trim(), &text).map_err(|e| e.to_string())?;
    if util::trial() {
        return Ok(copy);
    }
    let (theirs, mine): (Vec<Trace>, Vec<Trace>) = v.into_iter().partition(|t| t.all);
    mine.iter().for_each(take_out);
    if !theirs.is_empty() {
        for_all(&dir, &theirs).map_err(|e| e.to_string())?;
    }
    Ok(copy)
}
fn take_out(t: &Trace) {
    match &t.value {
        Some(v) => util::reg_delete(t.root(), &t.key(), v),
        None => util::reg_delete_tree(t.root(), &t.key()),
    }
}
/// Windows asks once, for all of them.
fn for_all(dir: &Path, v: &[Trace]) -> std::io::Result<()> {
    let s = end_of(v).ok_or(std::io::ErrorKind::InvalidData)?;
    let p = keep(dir, &format!("remove-{}", std::process::id()), &s)?;
    // Nobody may put anything else in there while it is being used with more rights.
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&p)?;
    if std::fs::read(&p)? == bytes(&s) {
        let reg = std::env::var("SystemRoot").unwrap_or_default() + r"\System32\reg.exe";
        if util::run(&reg, &format!("import \"{}\"", p.display()), true) {
            for _ in 0..60 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if !v.iter().any(Trace::there) {
                    break;
                }
            }
        }
    }
    drop(held);
    std::fs::remove_file(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    /// A place of my own in the registry, which goes with the test.
    struct Mine(String);
    impl Drop for Mine {
        fn drop(&mut self) {
            util::reg_delete_tree(HKEY_CURRENT_USER, &self.0);
        }
    }
    fn import(p: &Path) {
        assert!(Command::new("reg.exe").arg("import").arg(p).output().unwrap().status.success());
    }
    #[test]
    fn only_its_own_is_found_and_all_of_it_comes_back() {
        let id = std::process::id();
        let m = Mine(format!("Software\\Shelly-test-{id}"));
        let set = |p: &str, n: &str, v: &str| util::reg_set_text(HKEY_CURRENT_USER, &format!("{}\\{p}", m.0), n, v).unwrap();
        let temp = std::env::temp_dir().join(format!("shelly-traces-{id}"));
        let home = temp.join("My Dock");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("here.exe"), "x").unwrap();
        let exe = |n: &str| format!("\"{}\" \"%1\"", home.join(n).display());
        set(r"Acme\Dock", "odd \"na\\me\"", "ż\r\nsecond");
        set(r"Acme\Dock\deep [x]", "", "standard");
        util::reg_set_u32(HKEY_CURRENT_USER, &format!(r"{}\Acme\Dock", m.0), "n", 7).unwrap();
        set(r"Acme\Mail", "a", "b");
        set(r"Microsoft\Dock", "a", "b");
        set(&format!(r"{APP_PATHS}\dock.exe"), "", &exe("dock.exe"));
        set(&format!(r"{APP_PATHS}\here.exe"), "", &exe("here.exe"));
        set(RUNS[0], "Dock", &exe("dock.exe"));
        set(RUNS[0], "Other", "C:\\Windows\\notepad.exe");
        set(&format!(r"{}\OpenDock\command", SHELLS[0]), "", &exe("dock.exe"));
        set(&format!(r"{}\Else\command", SHELLS[0]), "", r#""C:\none\x.exe""#);
        let e = Entry { key: "x".into(), name: "Dock 3.1".into(), place: home.to_string_lossy().into(), ..Default::default() };
        let v = find_in(&[(false, &m.0)], &e, "Acme, Inc.", &[]);
        let names: Vec<&str> = v.iter().map(|t| t.name()).collect();
        assert_eq!(names, ["Dock", "dock.exe", "Dock", "OpenDock"], "{v:?}");
        assert_eq!(v[2].value.as_deref(), Some("Dock"));
        // Written down, taken out, and put back: it is what it was.
        let before = copy_of(&v).unwrap();
        let copy = keep(&temp, "copy", &before).unwrap();
        v.iter().for_each(take_out);
        assert!(!v.iter().any(Trace::there) && copy_of(&v).is_none());
        import(&copy);
        assert_eq!(copy_of(&v).as_ref(), Some(&before));
        // The same by way of a file, as it is done for everybody.
        import(&keep(&temp, "copy", &end_of(&v).unwrap()).unwrap());
        assert!(!v.iter().any(Trace::there));
        assert!(reg_text(HKEY_CURRENT_USER, &format!(r"{}\{}", m.0, RUNS[0]), "Other").is_some());
        assert!(reg_text(HKEY_CURRENT_USER, &format!(r"{}\Acme\Mail", m.0), "a").is_some());
        std::fs::remove_dir_all(temp).unwrap();
    }
}
