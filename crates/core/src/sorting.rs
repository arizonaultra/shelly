//! Where what arrives in Downloads belongs.
use crate::query::Class;

/// The kinds that can have a folder, as they are written in the settings.
pub const KINDS: [(&str, Class); 5] = [("audio", Class::Sound), ("video", Class::Film), ("image", Class::Picture), ("document", Class::Text), ("archive", Class::Archive)];

/// Rules somebody wrote: `.aep .prproj = D:\Projects; invoice = D:\Docs`. A word with a dot in front is the
/// end of the name, any other may be anywhere in it.
pub fn rules(s: &str) -> Vec<(Vec<String>, String)> {
    let one = |r: &str| {
        let (what, to) = r.split_once('=')?;
        let words: Vec<String> = what.split([' ', ',']).map(|w| w.trim().trim_start_matches('*').to_lowercase()).filter(|w| !w.is_empty() && w != ".").collect();
        let to = to.trim().trim_matches('"').trim_end_matches('\\');
        (!words.is_empty() && !to.is_empty()).then(|| (words, to.to_string()))
    };
    s.split(';').filter_map(one).collect()
}
/// The folder for a file of this name. Rules of one's own come before the kinds.
pub fn place<'a>(name: &str, own: &'a [(Vec<String>, String)], kinds: &'a [(String, String)]) -> Option<&'a str> {
    let n = name.to_lowercase();
    let fits = |w: &String| if w.starts_with('.') { n.ends_with(w.as_str()) } else { n.contains(w.as_str()) };
    if let Some(r) = own.iter().find(|r| r.0.iter().any(fits)) {
        return Some(&r.1);
    }
    let ext = n.rsplit_once('.')?.1;
    let kind = KINDS.iter().find(|k| k.1.has(ext))?.0;
    kinds.iter().find(|k| k.0 == kind).map(|k| k.1.as_str())
}
/// Names of files that are still on their way.
pub fn unfinished(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with("~$") || n.rsplit_once('.').is_some_and(|(_, e)| ["crdownload", "part", "partial", "tmp", "temp", "opdownload", "download", "!ut", "!qb", "aria2", "ytdl"].contains(&e))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn everything_finds_its_folder() {
        let own = rules(r#".aep *.prproj = D:\Projects\; договор, invoice="D:\Docs" ; = X:\ ; .mp3 ="#);
        assert_eq!(own.len(), 2);
        let kinds = vec![("audio".to_string(), r"X:\MUSIC".to_string()), ("image".into(), r"X:\PICS".into())];
        let at = |n| place(n, &own, &kinds);
        assert_eq!((at("Track.MP3"), at("a.b.wav"), at("cut v2.PRPROJ")), (Some(r"X:\MUSIC"), Some(r"X:\MUSIC"), Some(r"D:\Projects")));
        // One's own come first, and what has no folder stays.
        assert_eq!((at("Договор 12.png"), at("cat.png"), at("film.mp4"), at("mp3"), at("setup.exe")), (Some(r"D:\Docs"), Some(r"X:\PICS"), None, None, None));
    }
    #[test]
    fn half_a_file_is_left_alone() {
        assert!(unfinished("a.mp3.crdownload") && unfinished("x.PART") && unfinished("~$report.docx"));
        assert!(!unfinished("part.mp3") && !unfinished("download"));
    }
}
