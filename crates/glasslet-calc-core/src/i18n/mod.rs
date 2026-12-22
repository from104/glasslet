//! Ten languages, as `QCalc`: ko en ja zh hi de es fr pt ru.
//!
//! `strings.tsv` holds the interface: the English text is the key, then
//! one column per language. `names.tsv` holds unit, category and currency
//! names from `QCalc`'s `UnitPanel.yml` and `CurrencyPanel.yml`, keyed
//! `cat.<id>`, `unit.<cat>.<id>`, `cur.<id>`. A missing translation falls
//! back to English.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// (code, own name), in `QCalc`'s order.
pub const LANGS: [(&str, &str); 10] = [
    ("ko", "한국어"),
    ("en", "English"),
    ("ja", "日本語"),
    ("zh", "中文"),
    ("hi", "हिन्दी"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("fr", "Français"),
    ("pt", "Português"),
    ("ru", "Русский"),
];

const STRINGS: &str = include_str!("strings.tsv");
const NAMES: &str = include_str!("names.tsv");

static CURRENT: AtomicUsize = AtomicUsize::new(1); // en

type Table = HashMap<&'static str, Vec<&'static str>>;

/// Rows keyed by their first column; the other columns in `LANGS` order.
fn table(src: &'static str, first_is_en: bool) -> Table {
    let mut lines = src.lines();
    let header: Vec<&str> = lines.next().unwrap_or("").split('\t').collect();
    // Column of each language in this file.
    let col: Vec<Option<usize>> = LANGS
        .iter()
        .map(|(c, _)| header.iter().position(|h| h == c))
        .collect();
    lines
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('\t').collect();
            let key = *cells.first()?;
            let row = col
                .iter()
                .enumerate()
                .map(|(i, c)| match c {
                    Some(c) => cells.get(*c).copied().unwrap_or(""),
                    None if first_is_en && LANGS[i].0 == "en" => key,
                    None => "",
                })
                .collect();
            Some((key, row))
        })
        .collect()
}

fn strings() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| table(STRINGS, true))
}

fn names() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| table(NAMES, false))
}

/// Choose the language by code (`ko`, `en`, …). Unknown codes keep it.
pub fn set_lang(code: &str) -> bool {
    match LANGS.iter().position(|(c, _)| *c == code) {
        Some(i) => {
            CURRENT.store(i, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

pub fn lang() -> &'static str {
    LANGS[CURRENT.load(Ordering::Relaxed)].0
}

/// The system language from the environment (`LC_ALL`, `LC_MESSAGES`,
/// `LANG`, `LANGUAGE`; the user locale on Windows), if it is one of the
/// ten; English otherwise.
#[must_use]
pub fn system_lang() -> &'static str {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(v) = std::env::var(var) {
            let code = v
                .split(['_', '.', '-', ':'])
                .next()
                .unwrap_or("")
                .to_lowercase();
            if let Some((c, _)) = LANGS.iter().find(|(c, _)| *c == code) {
                return c;
            }
        }
    }
    windows_lang().unwrap_or("en")
}

/// Windows sets no `LANG`: ask for the user's locale name ("ko-KR").
#[cfg(windows)]
fn windows_lang() -> Option<&'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    // SAFETY: the buffer holds LOCALE_NAME_MAX_LENGTH (85) wide characters.
    let n = unsafe {
        GetUserDefaultLocaleName(buf.as_mut_ptr(), glasslet_num::to_int::<i32>(buf.len()))
    };
    if n <= 1 {
        return None;
    }
    let name = String::from_utf16_lossy(&buf[..glasslet_num::to_index(n) - 1]);
    let code = name.split('-').next().unwrap_or("").to_lowercase();
    LANGS.iter().find(|(c, _)| *c == code).map(|(c, _)| *c)
}

#[cfg(not(windows))]
fn windows_lang() -> Option<&'static str> {
    None
}

/// Translate interface text (English in, current language out).
pub fn t(en: &str) -> &str {
    let i = CURRENT.load(Ordering::Relaxed);
    strings()
        .get(en)
        .and_then(|r| r.get(i))
        .copied()
        .filter(|s| !s.is_empty())
        .unwrap_or(en)
}

/// [`t`] with `{}` filled in order.
#[must_use]
pub fn tf(en: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = t(en);
    for a in args {
        match rest.split_once("{}") {
            Some((head, tail)) => {
                out.push_str(head);
                out.push_str(a);
                rest = tail;
            }
            None => break,
        }
    }
    out.push_str(rest);
    out
}

/// A unit, category or currency name in the current language, if known.
pub fn name(key: &str) -> Option<&'static str> {
    let i = CURRENT.load(Ordering::Relaxed);
    names()
        .get(key)
        .and_then(|r| r.get(i))
        .copied()
        .filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_complete() {
        // Every interface string has Korean (기현님: ko and en first; the
        // other eight fall back to English until translated).
        for (k, row) in strings() {
            assert!(!row[0].is_empty(), "{k:?} lacks ko");
            // Placeholders survive translation.
            let n = k.matches("{}").count();
            for cell in row.iter().filter(|c| !c.is_empty()) {
                assert_eq!(cell.matches("{}").count(), n, "{k:?} → {cell:?}");
            }
        }
        assert!(names().len() > 500);
        assert!(strings().len() > 200);
    }

    #[test]
    fn lookup() {
        set_lang("ko");
        assert_eq!(name("cat.length"), Some("길이"));
        assert_eq!(name("cur.USD"), Some("미국 달러"));
        assert_eq!(t("no such text"), "no such text");
        set_lang("en");
        assert_eq!(name("unit.length.km"), Some("Kilometer"));
        assert!(!set_lang("xx"));
        assert_eq!(lang(), "en");
    }
}
