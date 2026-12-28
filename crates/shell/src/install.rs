//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::icons::FILES;
use crate::win::{call, Call};
use smooth_core::color::Color;
use smooth_core::i18n::tr;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::{apps, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Shelly";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

pub fn autostart() -> bool {
    let off = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP).is_some_and(|b| b.first().is_some_and(|b| b & 1 != 0));
    !off && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some()
}
pub fn set_autostart(on: bool) -> Done {
    util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
    if on {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", exe().display()))
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        Ok(())
    }
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
/// A copy with a data folder of its own is a test: it installs into that folder, and leaves the rest
/// of the computer alone.
fn tried() -> Option<PathBuf> {
    std::env::var_os("SMOOTH_HOME").map(PathBuf::from)
}
fn home() -> PathBuf {
    tried().map_or_else(|| folder("LOCALAPPDATA", r"Programs\Shelly"), |d| d.join("Programs"))
}
fn menu(file: &str) -> PathBuf {
    tried().unwrap_or_else(|| folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs")).join(file)
}
fn shortcut() -> PathBuf {
    menu("Shelly.lnk")
}
/// The version that is installed, if any is.
pub fn installed() -> Option<String> {
    home().join("shelly.exe").exists().then(|| util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").unwrap_or_default())
}

/// The file manager is found on its own.
fn files_shortcut() -> PathBuf {
    menu("Shelly Files.lnk")
}
fn write_files_shortcut(exe: &Path) -> Done {
    // The copy that starts now draws its icon and tells the shortcut.
    old_icons(None);
    apps::write_link(&files_shortcut(), &exe.to_string_lossy(), "--files", "Shelly Files", FILES, None)
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    let pid = call(Call::Quit);
    crate::files::close_all();
    for n in 0..100 {
        // It has kept what it must keep before anything else, and got stuck after that.
        if let Some(p) = pid.filter(|p| n == 60 && !crate::guard::ended(*p, Duration::ZERO)) {
            smooth_platform::wins::end(p);
        }
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Shelly is still running")))
}

/// What the installer asks.
#[derive(Clone, Copy)]
pub struct Wish {
    pub autostart: bool,
    /// The file manager takes the place of Explorer.
    pub files: bool,
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
/// `wish`: what was chosen in the window of the installer.
pub fn install(wish: Option<Wish>) -> Done {
    // Shortcuts are written by a COM object. On a thread that has it already this changes nothing.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let (from, to) = (exe(), home().join("shelly.exe"));
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(home()).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
    }
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"), "", None)?;
    let config = crate::app::file("config.toml");
    let mut c = smooth_core::config::Config::load(&config);
    if let Some(w) = wish.filter(|w| w.files != c.general.files_key) {
        c.general.files_key = w.files;
        std::fs::create_dir_all(util::data_dir()).and_then(|_| c.save(&config)).map_err(wrong)?;
    }
    if c.general.files_key {
        write_files_shortcut(&to)?;
    }
    if tried().is_some() {
        return if from == to { Ok(()) } else { Command::new(&to).arg("--try").spawn().map(drop).map_err(wrong) };
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to {
        // From now on Windows starts the installed copy, not the downloaded one.
        let on = wish.map_or_else(|| util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some(), |w| w.autostart);
        if wish.is_some() {
            set_autostart(false)?;
        }
        if on {
            util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
        }
        Command::new(&to).spawn().map_err(wrong)?;
    }
    Ok(())
}

/// Remove the icons of the file manager in other colours than this one.
fn old_icons(but: Option<&Path>) {
    for f in std::fs::read_dir(util::data_dir()).into_iter().flatten().flatten().map(|f| f.path()) {
        let ours = f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("files-")) && f.extension().is_some_and(|e| e == "ico");
        if ours && Some(f.as_path()) != but {
            let _ = std::fs::remove_file(f);
        }
    }
}
/// Give the shortcut of the file manager an icon in this colour. Each colour has a file of its own,
/// because Windows keeps showing what it once read from a file.
pub fn files_icon(accent: Color) {
    let to = home().join("shelly.exe");
    if exe() != to || !files_shortcut().exists() {
        return;
    }
    let file = util::data_dir().join(format!("files-{}.ico", accent.hex().trim_start_matches('#')));
    if file.exists() {
        return;
    }
    std::thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let v: Vec<_> = [16, 20, 24, 32, 40, 48, 64, 96, 256].into_iter().filter_map(|px| crate::icons::folder(accent, px)).collect();
        if v.is_empty() || write_atomic(&file, &smooth_platform::image::ico(&v)).is_err() {
            return;
        }
        if apps::write_link(&files_shortcut(), &to.to_string_lossy(), "--files", "Shelly Files", FILES, Some(&file)).is_ok() {
            old_icons(Some(&file));
        }
    });
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("shelly.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
}

/// What Windows does with a folder somebody opens, in the part of the registry that is the user's own.
/// Recycle Bin, Control Panel and the like stay with Explorer: they are no folders on a disk.
const OPENS: [&str; 2] = [r"Software\Classes\Directory\shell", r"Software\Classes\Drive\shell"];
/// What was there before us.
const BEFORE: &str = "BeforeShelly";
/// Folders that other programs open go to the file manager, or to Explorer again.
pub fn folders(on: bool) {
    let to = home().join("shelly.exe");
    // Not for a copy that is only being tried.
    if exe() == to && std::env::var_os("SMOOTH_HOME").is_none() {
        opens(&OPENS, &format!("\"{}\" --files \"%1\"", to.display()), on);
        // Left out by the installer and wanted now.
        if on && !files_shortcut().exists() && shortcut().exists() {
            let _ = write_files_shortcut(&to);
        }
    }
}
fn opens(keys: &[&str], line: &str, on: bool) {
    let get = |k: &str, n: &str| util::reg_text(HKEY_CURRENT_USER, k, n);
    for k in keys {
        let command = format!(r"{k}\open\command");
        let ours = get(&command, "").is_some_and(|c| c.contains("shelly.exe"));
        if on {
            // Somebody else's stays as it is.
            if ours && get(&command, "").as_deref() == Some(line) || !ours && get(&command, "").is_some() {
                continue;
            }
            if !ours {
                if let Some(was) = get(k, "") {
                    let _ = util::reg_set_text(HKEY_CURRENT_USER, k, BEFORE, &was);
                }
            }
            if util::reg_set_text(HKEY_CURRENT_USER, &command, "", line).is_ok() {
                let _ = util::reg_set_text(HKEY_CURRENT_USER, k, "", "open");
            }
        } else if ours {
            match get(k, BEFORE) {
                Some(was) => {
                    let _ = util::reg_set_text(HKEY_CURRENT_USER, k, "", &was);
                    util::reg_delete(HKEY_CURRENT_USER, k, BEFORE);
                }
                None => util::reg_delete(HKEY_CURRENT_USER, k, ""),
            }
            util::reg_delete_tree(HKEY_CURRENT_USER, &format!(r"{k}\open"));
        }
    }
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask(tr("Remove Shelly from this computer?"), MB_YESNO | MB_ICONQUESTION) != IDYES {
        return Ok(());
    }
    let to = home().join("shelly.exe");
    call(Call::Quit);
    std::thread::sleep(Duration::from_millis(1500));
    taskbar::restore();
    let _ = claude_undo();
    folders(false);
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    crate::files::close_all();
    let _ = std::fs::remove_file(files_shortcut());
    if exe() == to {
        crate::update::clean();
    }
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let ours = std::env::var_os("SMOOTH_HOME").is_none() && util::data_dir().exists();
    if ours && ask(tr("Delete your settings, notes and lists too?"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES {
        let _ = std::fs::remove_dir_all(util::data_dir());
    }
    ask(tr("Shelly has been removed."), MB_OK | MB_ICONINFORMATION);
    if exe() == to {
        // A running program cannot delete itself, so a command does it a moment later:
        // this one file, and its folder if nothing else is in it.
        let line = format!("/C ping -n 4 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"", to.display(), home().display());
        Command::new("cmd.exe").raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(CREATE_NO_WINDOW.0).spawn().map_err(wrong)?;
    } else {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    Ok(())
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), w!("Shelly"), MB_OK | MB_ICONERROR);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| line_of(&m).is_some_and(|c| c.contains(FLAG)))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = p.with_extension("json.before-smooth");
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
fn claude_undo() -> Result<(), String> {
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => m["statusLine"]["command"] = c.into(),
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    if plan.is_some() {
        let _ = write_atomic(&crate::jobs::claude_file(), json.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let left = if ai.count == smooth_core::config::Count::Left { " left" } else { "" };
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%{left}", if w.length < 86400 { "5h" } else { "7d" }, ai.shown(w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folders_open_here_and_go_back() {
        const K: &str = r"Software\ShellyTest\Directory\shell";
        const LINE: &str = r#""C:\x\shelly.exe" --files "%1""#;
        let get = |k: &str, n: &str| util::reg_text(HKEY_CURRENT_USER, k, n);
        let command = format!(r"{K}\open\command");
        util::reg_delete_tree(HKEY_CURRENT_USER, r"Software\ShellyTest");
        for was in [None, Some("none")] {
            if let Some(w) = was {
                util::reg_set_text(HKEY_CURRENT_USER, K, "", w).unwrap();
            }
            for _ in 0..2 {
                opens(&[K], LINE, true);
                assert_eq!((get(K, "").as_deref(), get(&command, "").as_deref()), (Some("open"), Some(LINE)));
            }
            opens(&[K], LINE, false);
            assert_eq!((get(K, "").as_deref(), get(&command, ""), get(K, BEFORE)), (was, None, None));
        }
        // Another program's way of opening folders is not ours to change.
        util::reg_set_text(HKEY_CURRENT_USER, &command, "", "other.exe").unwrap();
        opens(&[K], LINE, true);
        opens(&[K], LINE, false);
        assert_eq!(get(&command, "").as_deref(), Some("other.exe"));
        util::reg_delete_tree(HKEY_CURRENT_USER, r"Software\ShellyTest");
    }
}
