//! English is the source language; the key is the English text itself.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tongue {
    #[default]
    En,
    Pl,
    Ru,
}
use Tongue::*;
impl Tongue {
    /// The one for a Windows locale such as `ru-RU`.
    pub fn of(locale: &str) -> Tongue {
        match locale.split('-').next().unwrap_or("").to_lowercase().as_str() {
            "pl" => Pl,
            "ru" => Ru,
            _ => En,
        }
    }
}

static TONGUE: AtomicU8 = AtomicU8::new(0);

pub fn set(t: Tongue) {
    TONGUE.store(t as u8, Ordering::Relaxed);
}
pub fn tongue() -> Tongue {
    match TONGUE.load(Ordering::Relaxed) {
        1 => Pl,
        2 => Ru,
        _ => En,
    }
}
/// Its name for services that answer in several languages.
pub fn code() -> &'static str {
    match tongue() {
        En => "en",
        Pl => "pl",
        Ru => "ru",
    }
}
/// `1.5` the way it is written here.
pub fn decimal(s: String) -> String {
    if tongue() == En {
        s
    } else {
        s.replace('.', ",")
    }
}

type Table = HashMap<&'static str, &'static str>;
fn table(t: Tongue) -> &'static Table {
    static PL: OnceLock<Table> = OnceLock::new();
    static RU: OnceLock<Table> = OnceLock::new();
    let read = |s: &'static str| s.lines().filter_map(|l| l.split_once(" = ")).collect();
    match t {
        Ru => RU.get_or_init(|| read(include_str!("ru.txt"))),
        _ => PL.get_or_init(|| read(include_str!("pl.txt"))),
    }
}

pub fn tr(en: &'static str) -> &'static str {
    match tongue() {
        En => en,
        t => table(t).get(en).copied().unwrap_or(en),
    }
}
/// The short name of a unit: `s`, `m`, `h`, `d` or `min`.
pub fn unit(u: &'static str) -> &'static str {
    match (tongue(), u) {
        (Tongue::Ru, "s") => "с",
        (Tongue::Ru, "m") => "м",
        (Tongue::Ru, "h") => "ч",
        (Tongue::Ru, "d") => "д",
        (Tongue::Ru, "min") => "мин",
        _ => u,
    }
}
pub fn known(en: &str) -> bool {
    table(Pl).contains_key(en) && table(Ru).contains_key(en)
}

/// `n` of something, with Polish plural forms: `plural(5, "app", "apps", ["aplikacja", "aplikacje", "aplikacji"])`.
/// The Russian ones are in the table, as `app/apps = программа/программы/программ`.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    let few = |n: u64| (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100));
    let word = match tongue() {
        En if n == 1 => one,
        En => many,
        Pl if n == 1 => pl[0],
        Pl => pl[if few(n) { 1 } else { 2 }],
        Ru => {
            let i = if n % 10 == 1 && n % 100 != 11 {
                0
            } else if few(n) {
                1
            } else {
                2
            };
            table(Ru).get(format!("{one}/{many}").as_str()).and_then(|f| f.split('/').nth(i)).unwrap_or(many)
        }
    };
    format!("{n} {word}")
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const MONTHS_RU: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const MONTHS_RU_NOM: [&str; 12] = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
const DAYS_RU: [&str; 7] = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
const SHORT_RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

pub fn weekday(w: usize) -> &'static str {
    match tongue() {
        En => DAYS[w % 7],
        Pl => DAYS_PL[w % 7],
        Ru => DAYS_RU[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match tongue() {
        En => &DAYS[w % 7][..3],
        Pl => SHORT_PL[w % 7],
        Ru => SHORT_RU[w % 7],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match tongue() {
        En => MONTHS[i],
        Pl => MONTHS_PL_NOM[i],
        Ru => MONTHS_RU_NOM[i],
    }
}
/// Polish and Russian names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    let day = weekday(d.weekday());
    match tongue() {
        En => format!("{day}, {} {}", MONTHS[i], d.d),
        Pl => format!("{day}, {} {}", d.d, MONTHS_PL[i]),
        Ru => format!("{day}, {} {}", d.d, MONTHS_RU[i]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_tables_say_the_same_things() {
        let own: Vec<_> = table(Pl).keys().filter(|k| !table(Ru).contains_key(*k)).chain(table(Ru).keys().filter(|k| !k.contains('/') && !table(Pl).contains_key(*k))).collect();
        assert!(own.is_empty(), "{own:?}");
        for (k, v) in table(Ru).iter().chain(table(Pl)) {
            assert_eq!(k.matches("{}").count(), v.matches("{}").count(), "{k}");
        }
    }
    #[test]
    fn plurals_and_dates() {
        let p = ["plik", "pliki", "plików"];
        let f = |n| plural(n, "file", "files", p);
        assert_eq!((f(1), f(2)), ("1 file".into(), "2 files".into()));
        set(Pl);
        assert_eq!((0..7).map(|d| capital(weekday(d))).collect::<String>(), "PoniedziałekWtorekŚrodaCzwartekPiątekSobotaNiedziela");
        assert_eq!([f(1), f(3), f(5), f(12), f(22)], ["1 plik", "3 pliki", "5 plików", "12 plików", "22 pliki"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "czwartek, 24 grudnia");
        set(Ru);
        assert_eq!([f(1), f(3), f(5), f(11), f(21), f(112)], ["1 файл", "3 файла", "5 файлов", "11 файлов", "21 файл", "112 файлов"].map(String::from));
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "четверг, 24 декабря");
        set(En);
        assert_eq!(long_date(crate::date::Date::new(2026, 12, 24)), "Thursday, December 24");
    }
}
