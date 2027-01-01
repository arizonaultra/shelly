//! How an app is taken off the computer. Windows keeps a list of uninstallers and a list of apps, and
//! nothing that ties them together. A wrong guess removes the wrong program, so in doubt there is none.
use crate::search::fold;
use std::path::{Path, PathBuf};

/// One line of the list behind "Installed apps".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// Its place in the registry, to see later whether it is still there.
    pub key: String,
    pub name: String,
    /// The folder it was installed to, if it says so.
    pub place: String,
    pub icon: String,
    pub command: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Remove {
    /// A part of Windows, or not a program at all.
    #[default]
    No,
    /// The full name of a package.
    Package(String),
    /// The number Steam knows a game by.
    Steam(String),
    /// Its own uninstaller.
    Entry(Entry),
    /// It has none that is known for sure. The list of Windows has to do.
    List,
}

fn path(s: &str) -> String {
    s.trim().trim_matches('"').replace('/', "\\").trim_end_matches('\\').to_lowercase()
}
/// `C:\Apps\Mail\mail.exe,0` → the path without the number of the icon.
fn icon(s: &str) -> String {
    match s.rsplit_once(',') {
        Some((p, n)) if n.trim().parse::<i32>().is_ok() => path(p),
        _ => path(s),
    }
}
fn inside(file: &str, folder: &str) -> bool {
    file.strip_prefix(folder).is_some_and(|r| r.starts_with('\\'))
}
/// A folder many programs share says nothing about one of them.
fn shared(folder: &str) -> bool {
    let all = ["program files", "program files (x86)", "programs", "programdata", "common files", "windows", "users", "appdata", "local", "roaming", "games", "package cache"];
    let v: Vec<&str> = folder.split('\\').collect();
    v.len() < 2 || v.len() == 3 && v[1] == "users" || all.contains(v.last().unwrap()) || v[1] == "windows"
}
/// The name without what changes from version to version: `7-Zip 24.08 (x64)` → `7-zip`.
fn plain(name: &str) -> String {
    let (mut s, mut depth) = (String::new(), 0);
    for c in name.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            c if depth == 0 => s.extend(fold(c).to_lowercase()),
            _ => {}
        }
    }
    let extra = |w: &&str| {
        let v = w.trim_start_matches('v');
        let number = v.contains('.') && v.chars().all(|c| c.is_ascii_digit() || c == '.');
        !number && !["x64", "x86", "64-bit", "32-bit", "version", "wersja", "-"].contains(w)
    };
    let s = s.split_whitespace().filter(extra).collect::<Vec<_>>().join(" ");
    s.strip_prefix("microsoft ").map(String::from).unwrap_or(s)
}

/// All entries, prepared for being asked about many apps.
pub struct Entries(Vec<Known>);
struct Known {
    entry: Entry,
    name: String,
    place: String,
    icon: String,
    /// The folder of the uninstaller.
    home: String,
    /// Other programs live in its folder too, or everybody does.
    vague: bool,
}
impl Entries {
    pub fn new(list: Vec<Entry>) -> Entries {
        let known = |entry: Entry| {
            let tool = path(&split(&entry.command, |_| true).0);
            let home = tool.rsplit_once('\\').map_or("", |t| t.0).to_string();
            Known { name: plain(&entry.name), place: path(&entry.place), icon: icon(&entry.icon), home, vague: false, entry }
        };
        let mut v: Vec<Known> = list.into_iter().map(known).collect();
        for i in 0..v.len() {
            v[i].vague = shared(&v[i].place) || v.iter().any(|o| inside(&o.place, &v[i].place));
        }
        Entries(v)
    }
    /// The entry that belongs to an app. `file` is its program, or nothing if it only borrows somebody else's.
    pub fn find(&self, name: &str, file: &str) -> Option<&Entry> {
        let (file, name) = (path(file), plain(name));
        let score = |k: &Known| {
            let mut s = (!name.is_empty() && k.name == name) as usize * 1000;
            if file.is_empty() {
                return s;
            }
            if k.icon == file {
                s += 500;
            }
            // The deepest folder is the closest one.
            if !k.place.is_empty() {
                if !k.vague && inside(&file, &k.place) {
                    s += 200 + k.place.len().min(250);
                }
            } else if inside(&file, &k.home) && !shared(&k.home) {
                s += 200;
            }
            s
        };
        let mut best: Vec<(usize, &Entry)> = self.0.iter().map(|k| (score(k), &k.entry)).filter(|e| e.0 > 0).collect();
        best.sort_by_key(|e| std::cmp::Reverse(e.0));
        match best[..] {
            [] => None,
            [a, b, ..] if a.0 == b.0 && a.1.command != b.1.command => None,
            [a, ..] => Some(a.1),
        }
    }
}
/// What to ask about: the app, or what goes with it if that is known by another name.
pub fn title(app: &str, e: &Entry) -> String {
    if plain(app) == plain(&e.name) { app } else { e.name.trim() }.to_string()
}

/// What may have been left behind by a program that is gone: things right below `roots` that have its name,
/// also within the folder of its maker, and the folder it was in. `list` tells what is in a folder.
/// Whatever could belong to one of the `others` is left out.
pub fn left(e: &Entry, maker: &str, others: &[Entry], roots: &[PathBuf], list: &dyn Fn(&Path) -> Vec<PathBuf>) -> Vec<PathBuf> {
    // Names that say nothing about whose folder it is.
    let nobody = ["microsoft", "windows", "google", "adobe", "nvidia", "intel", "amd", "apple", "temp", "packages", "update", "setup", "data", "cache", "common", "start menu"];
    let vague = |s: &str| s.chars().count() < 3 || nobody.contains(&s) || shared(&format!("c:\\x\\{s}"));
    let called = |p: &Path| {
        let s = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        plain(s.strip_suffix(".lnk").unwrap_or(&s))
    };
    let place = path(&e.place);
    let mut names = vec![plain(&e.name)];
    if !shared(&place) {
        names.extend(place.rsplit('\\').next().map(plain));
    }
    names.retain(|n| !vague(n));
    let theirs: Vec<(String, String)> = others.iter().filter(|o| o.key != e.key).map(|o| (plain(&o.name), path(&o.place))).collect();
    let taken = |p: &Path| {
        let (s, n) = (path(&p.to_string_lossy()), called(p));
        theirs.iter().any(|(name, at)| *name == n || !at.is_empty() && (*at == s || inside(at, &s) || inside(&s, at) && !shared(at)))
    };
    let mut out: Vec<PathBuf> = vec![];
    if let Some(up) = Path::new(&place).parent().filter(|_| !shared(&place)) {
        out.extend(list(up).into_iter().filter(|p| path(&p.to_string_lossy()) == place));
    }
    let maker = plain(maker);
    for r in roots {
        for p in list(r) {
            let n = called(&p);
            if names.contains(&n) {
                out.push(p);
            } else if !maker.is_empty() && n == maker {
                out.extend(list(&p).into_iter().filter(|p| names.contains(&called(p))));
            }
        }
    }
    out.retain(|p| !taken(p));
    out.sort();
    out.dedup_by(|a, b| path(&a.to_string_lossy()) == path(&b.to_string_lossy()));
    let all: Vec<String> = out.iter().map(|p| path(&p.to_string_lossy())).collect();
    out.retain(|p| !all.iter().any(|a| inside(&path(&p.to_string_lossy()), a)));
    out
}

// ---- In the registry -----------------------------------------------------------------------------
// All paths are below `SOFTWARE`.
pub const APP_PATHS: &str = r"Microsoft\Windows\CurrentVersion\App Paths";
pub const RUNS: [&str; 2] = [r"Microsoft\Windows\CurrentVersion\Run", r"Microsoft\Windows\CurrentVersion\RunOnce"];
const LIST: &str = r"Microsoft\Windows\CurrentVersion\Uninstall";
/// What a right click offers.
pub const SHELLS: [&str; 6] =
    [r"Classes\*\shell", r"Classes\AllFilesystemObjects\shell", r"Classes\Directory\shell", r"Classes\Directory\Background\shell", r"Classes\Folder\shell", r"Classes\Drive\shell"];

/// Whether a key, or a value in it, may be taken out at all. Asked once more right before it is done.
pub fn may_go(at: &str, value: bool) -> bool {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if value {
        return RUNS.iter().any(|r| same(r, at));
    }
    let v: Vec<&str> = at.split('\\').collect();
    if v.iter().any(|s| s.trim().is_empty()) {
        return false;
    }
    let windows = ["microsoft", "classes", "clients", "policies", "registeredapplications", "wow6432node", "odbc", "windows"];
    if !windows.contains(&v[0].to_lowercase().as_str()) {
        return v.len() <= 2;
    }
    let up = at.rsplit_once('\\').map_or("", |x| x.0);
    same(up, APP_PATHS) || same(up, LIST) || SHELLS.iter().any(|s| same(s, up))
}
/// `Acme, Inc.` → `acme`.
fn house(maker: &str) -> String {
    let s = plain(maker).replace([',', '.'], " ");
    let mut v: Vec<&str> = s.split_whitespace().collect();
    while v.len() > 1 && ["inc", "ltd", "llc", "gmbh", "corp", "corporation", "co", "limited", "ag", "sa", "bv", "ab", "srl", "oy", "software"].contains(v.last().unwrap()) {
        v.pop();
    }
    v.join(" ")
}
/// Keys that carry the name of a program that is gone, or have it within the key of its maker. `list` tells
/// what is in a key. `others` are still there, with their makers; a key that may hold something of theirs stays.
pub fn keys_left(e: &Entry, maker: &str, others: &[(Entry, String)], list: &dyn Fn(&str) -> Vec<String>) -> Vec<String> {
    let bare = |p: &Path| p.to_string_lossy().strip_prefix("R").map(|s| s.trim_start_matches('\\').to_string());
    // A slash is a part of a name here, and not of a path.
    let within = |p: &Path| bare(p).map(|s| list(&s)).unwrap_or_default().into_iter().filter(|n| !n.contains('/')).map(|n| p.join(n)).collect::<Vec<_>>();
    // Only its name counts: the folder it was in may be called anything.
    let me = Entry { place: String::new(), ..e.clone() };
    let them: Vec<Entry> = others.iter().map(|o| Entry { place: String::new(), ..o.0.clone() }).collect();
    let mut v: Vec<String> = [plain(maker), house(maker)].iter().flat_map(|m| left(&me, m, &them, &[PathBuf::from("R")], &within)).filter_map(|p| bare(&p)).collect();
    v.sort();
    v.dedup();
    let theirs: Vec<String> = others.iter().filter(|o| o.0.key != e.key).flat_map(|o| [plain(&o.0.name), plain(&o.1), house(&o.1)]).filter(|s| !s.is_empty()).collect();
    v.retain(|p| {
        let name = plain(p.rsplit('\\').next().unwrap_or_default());
        may_go(p, false) && !theirs.contains(&name) && !list(p).iter().any(|k| theirs.contains(&plain(k)))
    });
    v
}
/// The program a command starts, if it lived where the removed one did and nobody else does.
pub fn home_of(command: &str, e: &Entry, others: &[(Entry, String)]) -> Option<String> {
    let tool = |e: &Entry| path(&split(&e.command, |_| false).0).rsplit_once('\\').map_or(String::new(), |t| t.0.into());
    let home = [path(&e.place), tool(e)].into_iter().find(|h| !h.is_empty() && !shared(h))?;
    let near = |o: &String| !o.is_empty() && (*o == home || inside(o, &home));
    if others.iter().any(|o| o.0.key != e.key && (near(&path(&o.0.place)) || near(&tool(&o.0)))) {
        return None;
    }
    let file = split(command, |_| false).0;
    inside(&path(&file), &home).then_some(file)
}

/// A command line as a program and the rest. `exists` settles where an unquoted path with spaces ends.
pub fn split(line: &str, exists: impl Fn(&str) -> bool) -> (String, String) {
    let line = line.trim();
    let cut = |at: usize, skip: usize| (line[..at].trim_matches('"').to_string(), line[at + skip..].trim().to_string());
    if let Some(end) = line.strip_prefix('"').and_then(|r| r.find('"')) {
        return cut(end + 1, 1);
    }
    let ends = |p: &str| [".exe", ".cmd", ".bat", ".com"].iter().any(|x| p.to_lowercase().ends_with(x));
    let stops = || line.char_indices().filter(|c| c.1 == ' ').map(|c| c.0).chain([line.len()]);
    // Only what is a program by its name: `C:\Program` must never be tried.
    let whole = stops().find(|i| ends(&line[..*i]) && exists(&line[..*i])).or_else(|| stops().find(|i| ends(&line[..*i])));
    cut(whole.or(stops().next()).unwrap_or(0), 0)
}
/// Windows Installer writes down how to change a program. This is how to remove it.
pub fn msi(line: &str) -> String {
    let low = line.to_lowercase();
    match low.find("msiexec").and(low.find("/i{")) {
        Some(i) => format!("{}/X{}", &line[..i], &line[i + 2..]),
        None => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(name: &str, place: &str, icon: &str, command: &str) -> Entry {
        Entry { key: format!("{name}|{command}"), name: name.into(), place: place.into(), icon: icon.into(), command: command.into() }
    }
    fn found(l: &[Entry], name: &str, file: &str) -> Option<&'static str> {
        Entries::new(l.to_vec()).find(name, file).map(|e| &*e.name.clone().leak())
    }
    #[test]
    fn what_is_left_is_only_its_own() {
        let all = [
            r"C:\PF\Dock",
            r"C:\PF\Dock Pro",
            r"C:\PF\Common Files",
            r"C:\AD\Acme",
            r"C:\AD\Acme\Dock",
            r"C:\AD\Acme\Mail",
            r"C:\AD\dock",
            r"C:\SM\Dock.lnk",
            r"C:\SM\Mail.lnk",
            r"D:\Apps\Docker Tool",
        ];
        let list = |d: &Path| all.iter().map(PathBuf::from).filter(|p| p.parent().is_some_and(|q| path(&q.to_string_lossy()) == path(&d.to_string_lossy()))).collect::<Vec<_>>();
        let roots = [r"C:\PF", r"C:\AD", r"C:\SM"].map(PathBuf::from);
        let ask = |e: &Entry, o: &[Entry]| left(e, "Acme", o, &roots, &list).into_iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let dock = e("Dock 3.1", r"D:\Apps\Docker Tool\", "", "x");
        assert_eq!(ask(&dock, &[]), [r"C:\AD\Acme\Dock", r"C:\AD\dock", r"C:\PF\Dock", r"C:\SM\Dock.lnk", r"D:\Apps\Docker Tool"]);
        // Somebody else lives in one of them, or has the same name.
        assert_eq!(ask(&dock, &[e("Other", r"C:\PF\Dock\sub", "", "y")]).len(), 4);
        assert!(ask(&dock, &[e("Dock (beta)", "", "", "y")]).iter().all(|p| p.starts_with("D:")));
        assert_eq!(ask(&e("Microsoft", r"C:\PF\", "", "x"), &[]), Vec::<String>::new());
    }
    #[test]
    fn keys_of_others_and_of_windows_stay() {
        let all = [r"Acme", r"Acme\Dock", r"Acme\Mail", r"Dock", r"Dock\Mail", r"Microsoft", r"Microsoft\Dock", r"Classes", r"a/Dock"];
        let list = |d: &str| {
            let up = |p: &str| p.rsplit_once('\\').map_or(String::new(), |x| x.0.to_string());
            all.iter().filter(|p| up(p) == d).map(|p| p.rsplit('\\').next().unwrap().to_string()).collect::<Vec<_>>()
        };
        let ask = |name: &str, maker: &str, o: &[(Entry, String)]| keys_left(&e(name, r"D:\Dock", "", "x"), maker, o, &list);
        assert_eq!(ask("Dock 3.1", "Acme, Inc.", &[]), [r"Acme\Dock", "Dock"]);
        // Somebody else has something in one of them.
        assert_eq!(ask("Dock 3.1", "Acme, Inc.", &[(e("Mail", "", "", "y"), "Acme".into())]), [r"Acme\Dock"]);
        // The key of a maker whose other programs are still there.
        assert_eq!(ask("Acme", "Acme", &[(e("Mail", "", "", "y"), "Acme Ltd".into())]), Vec::<String>::new());
        assert!(ask("Microsoft", "Microsoft Corporation", &[]).is_empty() && ask("Classes", "", &[]).is_empty() && ask("Dock 3", "", &[(e("Dock 4.0", "", "", "y"), String::new())]).is_empty());
        for p in ["", "Microsoft", "Classes", r"Microsoft\Windows", r"Acme\Dock\deep", APP_PATHS, SHELLS[0], r"Acme\", r"Classes\.txt"] {
            assert!(!may_go(p, false), "{p}");
        }
        assert!(may_go(RUNS[0], true) && !may_go(RUNS[0], false) && !may_go("Acme", true) && may_go(&format!(r"{APP_PATHS}\dock.exe"), false));
    }
    #[test]
    fn a_command_belongs_to_where_it_was() {
        let dock = e("Dock", r"D:\Apps\Dock", "", r"D:\Apps\Dock\un.exe");
        let run = r#""D:\Apps\Dock\dock.exe" "%1""#;
        assert_eq!(home_of(run, &dock, &[]).as_deref(), Some(r"D:\Apps\Dock\dock.exe"));
        assert_eq!(home_of(r"D:\Apps\Docker\dock.exe", &dock, &[]), None);
        assert_eq!(home_of(run, &dock, &[(e("Mail", r"D:\Apps\Dock\mail", "", "y"), String::new())]), None);
        // Nothing is known of where it was, or only what many share.
        assert_eq!(home_of(r"C:\Windows\System32\msiexec.exe", &e("A", "", "", r"C:\Windows\System32\msiexec.exe /x"), &[]), None);
        assert_eq!(home_of(r"C:\Program Files\x.exe", &e("A", r"C:\Program Files\", "", ""), &[]), None);
    }
    #[test]
    fn by_name_icon_and_place() {
        let l = [
            e("7-Zip 24.08 (x64)", "", r"C:\Program Files\7-Zip\7zFM.exe", r#""C:\Program Files\7-Zip\Uninstall.exe""#),
            e("Microsoft Visual Studio Code (User)", r"C:\Users\a\AppData\Local\Programs\Microsoft VS Code\", "", r#""C:\Users\a\AppData\Local\Programs\Microsoft VS Code\unins000.exe""#),
            e("Dock version 3.1", "", "", r"D:\Dock App\uninst.exe"),
            e("Mail", r"C:\Program Files\", "", r"C:\Program Files\Mail\un.exe"),
        ];
        assert_eq!(found(&l, "7-Zip File Manager", r"C:\Program Files\7-Zip\7zFM.exe"), Some("7-Zip 24.08 (x64)"));
        assert_eq!(found(&l, "7-Zip Help", r"C:\Program Files\7-Zip\7-zip.chm"), Some("7-Zip 24.08 (x64)"));
        assert_eq!(found(&l, "Visual Studio Code", r"c:\users\a\appdata\local\programs\microsoft vs code\Code.exe"), Some("Microsoft Visual Studio Code (User)"));
        assert_eq!(found(&l, "Dock", r"E:\elsewhere\dock.exe"), Some("Dock version 3.1"));
        assert_eq!(found(&l, "Dock Tool", r"D:\Dock App\tool.exe"), Some("Dock version 3.1"));
        assert_eq!(found(&[e("Microsoft Drive", "", "", r"C:\x\1.2\setup.exe /u")], "Drive", r"C:\x\drive.exe"), Some("Microsoft Drive"));
        // The folder of all programs says nothing about any of them.
        assert_eq!(found(&l, "Paint", r"C:\Program Files\Paint\paint.exe"), None);
        assert_eq!(found(&l, "Paint", ""), None);
    }
    #[test]
    fn the_neighbour_is_left_alone() {
        let l = [
            e("Loop Hero", r"C:\Program Files (x86)\Steam\steamapps\common\Loop Hero", "", r#""C:\Program Files (x86)\Steam\steam.exe" steam://uninstall/1282730"#),
            e("Portal", r"C:\Program Files (x86)\Steam\steamapps\common\Portal", "", r#""C:\Program Files (x86)\Steam\steam.exe" steam://uninstall/400"#),
            // Says it lives where all the others do.
            e("Launcher", r"D:\Stuff", "", r"D:\Stuff\Launcher\un.exe"),
            e("Editor", r"D:\Stuff\Editor", "", r"D:\Stuff\Editor\un.exe"),
            e("Twin A", "", "", r"D:\Twins\un.exe /a"),
            e("Twin B", "", "", r"D:\Twins\un.exe /b"),
        ];
        assert_eq!(found(&l, "Steam", r"C:\Program Files (x86)\Steam\steam.exe"), None);
        assert_eq!(found(&l, "Portable", r"D:\Stuff\Portable\p.exe"), None);
        assert_eq!(found(&l, "Editor", r"D:\Stuff\Editor\e.exe"), Some("Editor"));
        assert_eq!(found(&l, "Twin", r"D:\Twins\twin.exe"), None);
        assert_eq!(found(&l, "Twin B", r"D:\Twins\b.exe"), Some("Twin B"));
        // A part of a name is not the name, and a longer folder is another one.
        assert_eq!(found(&l, "Edit", r"D:\Stuff\Editor2\e.exe"), None);
    }
    #[test]
    fn a_web_app_is_not_its_browser() {
        let l = [
            e("Browser", r"C:\Program Files\B\Application", r"C:\Program Files\B\Application\b.exe,0", r#""C:\Program Files\B\Application\1.2\setup.exe" --uninstall"#),
            e("Notes", r"C:\Users\a\AppData\Local\B\Web", "", r#""C:\Program Files\B\Application\b.exe" --uninstall-app-id=x"#),
        ];
        // Borrowed programs come without a path.
        assert_eq!(found(&l, "Notes", ""), Some("Notes"));
        assert_eq!(found(&l, "Other notes", ""), None);
        assert_eq!(found(&l, "Browser", r"C:\Program Files\B\Application\b.exe"), Some("Browser"));
    }
    #[test]
    fn command_lines() {
        let real = |p: &str| p == r"C:\Program Files\My App\uninst.exe" || p == r"C:\Program";
        let s = |l: &str| split(l, real);
        let t = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(s(r#""C:\A b\u.exe"  /uninstall "x y""#), t(r"C:\A b\u.exe", r#"/uninstall "x y""#));
        assert_eq!(s(r"C:\Program Files\My App\uninst.exe -fC:\x.isu"), t(r"C:\Program Files\My App\uninst.exe", r"-fC:\x.isu"));
        assert_eq!(s(r"C:\Gone app\u.exe /S"), t(r"C:\Gone app\u.exe", "/S"));
        assert_eq!(s("MsiExec.exe /X{1}"), t("MsiExec.exe", "/X{1}"));
        assert_eq!(s("winget uninstall x"), t("winget", "uninstall x"));
        assert_eq!(s(""), t("", ""));
        assert_eq!(s("\""), t("", ""));
        assert_eq!(s("\"ż"), t("ż", ""));
        assert_eq!(msi("MsiExec.exe /I{AB}"), "MsiExec.exe /X{AB}");
        assert_eq!(msi("MsiExec.exe /X{AB}"), "MsiExec.exe /X{AB}");
        assert_eq!(msi(r"C:\a.exe /i{AB}"), r"C:\a.exe /i{AB}");
    }
    #[test]
    fn the_question_names_what_goes() {
        assert_eq!(title("Dock", &e("Dock version 3.1", "", "", "")), "Dock");
        assert_eq!(title("7-Zip Help", &e("7-Zip 24.08", "", "", "")), "7-Zip 24.08");
    }
}
