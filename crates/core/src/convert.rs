//! What else can be reckoned while typing: money, timecodes, and things to write down.
use std::collections::BTreeMap;

/// How much of a currency is one US dollar.
pub type Rates = BTreeMap<String, f64>;

const MONEY: &[(&str, &[&str])] = &[
    ("USD", &["$", "usd", "dollar", "dollars", "доллар", "доллара", "долларов", "бакс", "бакса", "баксов", "dolar", "dolary"]),
    ("EUR", &["€", "eur", "euro", "евро"]),
    ("RUB", &["₽", "rub", "руб", "рубль", "рубля", "рублей", "р", "rubli"]),
    ("GBP", &["£", "gbp", "фунт", "фунта", "фунтов"]),
    ("PLN", &["zł", "pln", "злотый", "злотых", "zloty", "złotych"]),
    ("UAH", &["₴", "uah", "грн", "гривен"]),
    ("KZT", &["₸", "kzt", "тенге"]),
    ("BYN", &["byn"]),
    ("GEL", &["₾", "gel", "лари"]),
    ("AMD", &["֏", "amd", "драм", "драмов"]),
    ("TRY", &["₺", "try", "лир", "лиры"]),
    ("AED", &["aed", "дирхам", "дирхамов"]),
    ("CNY", &["cny", "юань", "юаня", "юаней"]),
    ("JPY", &["¥", "jpy", "иен", "йен"]),
    ("CHF", &["chf"]),
    ("CZK", &["czk"]),
    ("RSD", &["rsd"]),
    ("THB", &["thb", "бат", "батов"]),
    ("CAD", &["cad"]),
    ("AUD", &["aud"]),
];
fn currency(w: &str) -> Option<&'static str> {
    let w = w.to_lowercase();
    MONEY.iter().find(|m| m.1.contains(&w.trim_end_matches('.'))).map(|m| m.0)
}
/// `100 usd`, `$100 в рублях`, `20 eur to pln`: how much, of what, and into what if that was said.
pub fn money(q: &str) -> Option<(f64, &'static str, Option<&'static str>)> {
    // Digits and letters may stick together.
    let mut s = String::new();
    let mut last = ' ';
    for c in q.trim().chars() {
        let num = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
        if num(c) != num(last) && c != ' ' && last != ' ' {
            s.push(' ');
        }
        s.push(c);
        last = c;
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    let is_num = |w: &str| w.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') && w.chars().any(|c| c.is_ascii_digit());
    // `1 500` is one number, `1 usd 5` is none.
    let first = words.iter().position(|w| is_num(w))?;
    let digits = words[first..].iter().take_while(|w| is_num(w)).count();
    if words[first + digits..].iter().any(|w| is_num(w)) {
        return None;
    }
    let n: String = words[first..first + digits].iter().map(|w| w.replace(',', ".")).collect();
    let n: f64 = n.parse().ok()?;
    let mut found = vec![];
    for w in &words {
        if is_num(w) || ["to", "in", "в", "на", "=", "do", "w"].contains(&w.to_lowercase().as_str()) {
            continue;
        }
        // `в рублях`, `в долларах`.
        let k = currency(w).or_else(|| [("рубл", "RUB"), ("доллар", "USD"), ("злот", "PLN"), ("фунт", "GBP"), ("грив", "UAH")].iter().find(|x| w.to_lowercase().starts_with(x.0)).map(|x| x.1))?;
        found.push(k);
    }
    match found[..] {
        [a] => Some((n, a, None)),
        [a, b] if a != b => Some((n, a, Some(b))),
        _ => None,
    }
}
pub fn change(n: f64, from: &str, to: &str, r: &Rates) -> Option<f64> {
    let (a, b) = (r.get(from)?, r.get(to)?);
    (*a > 0.0).then(|| n / a * b)
}
/// `7912.345` → `7 912.35`.
pub fn sum(v: f64) -> String {
    let s = if v.abs() < 1.0 { format!("{v:.4}") } else { format!("{v:.2}") };
    let (whole, part) = s.split_once('.').unwrap_or((&s, ""));
    let n = whole.trim_start_matches('-').len();
    let mut out = String::new();
    for (i, c) in whole.trim_start_matches('-').chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    format!("{}{out}.{part}", if v < 0.0 { "-" } else { "" })
}
/// The answer of open.er-api.com.
pub fn rates(json: &str) -> Option<Rates> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let r: Rates = v.get("rates")?.as_object()?.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect();
    r.contains_key("USD").then_some(r)
}

/// A timecode, what it is in frames, and how many frames a second has.
#[derive(Debug, PartialEq)]
pub struct Code {
    pub code: String,
    pub frames: i64,
    pub fps: i64,
}
/// `01:00:10:00 - 00:00:02:12`, `1500 frames`, `00:01:00:00 @30`. Without a rate there are 25 frames.
pub fn timecode(q: &str) -> Option<Code> {
    let (q, fps) = match q.split_once('@') {
        Some((q, f)) => (q, f.trim().trim_end_matches("fps").trim().replace(',', ".").parse::<f64>().ok()?),
        None => (q, 25.0),
    };
    // 23.976 is counted like 24.
    let fps = fps.round() as i64;
    if !(1..=240).contains(&fps) {
        return None;
    }
    let one = |s: &str| -> Option<i64> {
        let s = s.trim();
        let p: Vec<&str> = s.split([':', ';']).collect();
        if let [h, m, s, f] = p[..] {
            let n = |x: &str| (!x.is_empty() && x.len() <= 3).then(|| x.parse::<i64>().ok()).flatten().filter(|n| *n >= 0);
            let (h, m, s, f) = (n(h)?, n(m)?, n(s)?, n(f)?);
            return (m < 60 && s < 60 && f < fps).then_some(((h * 60 + m) * 60 + s) * fps + f);
        }
        let (n, unit) = s.split_once(' ')?;
        ["f", "fr", "frame", "frames", "кадр", "кадра", "кадров", "klatek"]
            .contains(&unit.trim().to_lowercase().as_str())
            .then(|| n.parse::<i64>().ok())
            .flatten()
            .filter(|n| (0..100_000_000).contains(n))
    };
    let (mut total, mut sign, mut from) = (0, 1, 0);
    for (i, c) in q.char_indices().chain([(q.len(), '+')]) {
        if c == '+' || c == '-' || c == '−' {
            total += sign * one(&q[from..i])?;
            sign = if c == '+' { 1 } else { -1 };
            from = i + c.len_utf8();
        }
    }
    let t = total.abs();
    let code = format!("{}{:02}:{:02}:{:02}:{:02}", if total < 0 { "-" } else { "" }, t / fps / 3600, t / fps / 60 % 60, t / fps % 60, t % fps);
    Some(Code { code, frames: total, fps })
}

/// `note call the studio` → `call the studio`.
pub fn note(q: &str) -> Option<&str> {
    let (w, rest) = q.trim().split_once(' ')?;
    let known = ["note", "todo", "to-do", "заметка", "задача", "дело", "записать", "напомни", "notatka", "zadanie"];
    (known.contains(&w.to_lowercase().trim_end_matches(':')) && !rest.trim().is_empty()).then(|| rest.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn money_is_understood() {
        assert_eq!(money("100 usd"), Some((100.0, "USD", None)));
        assert_eq!(money("$100 в рублях"), Some((100.0, "USD", Some("RUB"))));
        assert_eq!(money("1 500,50 eur to pln"), Some((1500.5, "EUR", Some("PLN"))));
        assert_eq!(money("20€"), Some((20.0, "EUR", None)));
        assert_eq!(money("300 руб в $"), Some((300.0, "RUB", Some("USD"))));
        for no in ["usd", "100", "100 apples", "photoshop 2026", "100 usd eur rub", "7 zip"] {
            assert_eq!(money(no), None, "{no}");
        }
        let r = rates(r#"{"result":"success","rates":{"USD":1,"RUB":80.0,"EUR":0.8}}"#).unwrap();
        assert_eq!(change(100.0, "EUR", "RUB", &r), Some(10000.0));
        assert_eq!((sum(10000.0).as_str(), sum(0.0125).as_str(), sum(-1234567.891).as_str()), ("10 000.00", "0.0125", "-1 234 567.89"));
    }
    #[test]
    fn timecodes_are_reckoned() {
        let code = |q: &str| timecode(q).map(|c| (c.code, c.frames));
        assert_eq!(code("01:00:10:00 - 00:00:02:12"), Some(("01:00:07:13".into(), 90188)));
        assert_eq!(code("1500 frames"), Some(("00:01:00:00".into(), 1500)));
        assert_eq!(code("100 кадров @23.976"), Some(("00:00:04:04".into(), 100)));
        assert_eq!(code("00:00:59:29 + 00:00:00:01 @30"), Some(("00:01:00:00".into(), 1800)));
        assert_eq!(code("00:00:01:00 - 00:00:02:00"), Some(("-00:00:01:00".into(), -25)));
        for no in ["12:30", "00:00:00:25", "2+2", "note", "10:20:30", "frames"] {
            assert_eq!(code(no), None, "{no}");
        }
    }
    #[test]
    fn notes_begin_with_a_word_for_it() {
        assert_eq!(note("заметка позвонить завтра"), Some("позвонить завтра"));
        assert_eq!(note("notepad"), None);
        assert_eq!(note("note "), None);
    }
}
