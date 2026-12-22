//! Memo's words in English and Korean (기현님: ko + en for now).
//!
//! `strings.tsv`: the English text is the key, then Korean (`##` starts a
//! comment line, so a key may begin with one `#`). A missing
//! translation falls back to English. (Calc keeps its own table in
//! glasslet-calc-core; the Suite plan moves both into the shell later.)

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const LANGS: [(&str, &str); 2] = [("ko", "한국어"), ("en", "English")];

const STRINGS: &str = include_str!("strings.tsv");
// Android's own Korean, over STRINGS (a board is "메모 묶음" on the phone).
const ANDROID: &str = include_str!("strings-android.tsv");
static CURRENT: AtomicUsize = AtomicUsize::new(1);

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = parse(STRINGS);
        if cfg!(target_os = "android") {
            t.extend(parse(ANDROID));
        }
        t
    })
}

fn parse(text: &'static str) -> HashMap<&'static str, &'static str> {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with("##"))
        .filter_map(|l| {
            let mut c = l.split('\t');
            Some((c.next()?, c.next().filter(|k| !k.is_empty())?))
        })
        .collect()
}

/// Use this language ("ko", "en"); false if unknown.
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

/// The system's language if Memo has it, else English. Windows sets no
/// `LANG`, so ask it for the user's locale there.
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

#[cfg(windows)]
fn windows_lang() -> Option<&'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    // SAFETY: the buffer holds LOCALE_NAME_MAX_LENGTH (85) wide characters.
    let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), glasslet_num::to_int(buf.len())) };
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

/// Translate (English in, current language out).
pub fn t(en: &str) -> &str {
    if CURRENT.load(Ordering::Relaxed) == 0 {
        table().get(en).copied().unwrap_or(en)
    } else {
        en
    }
}

/// Translate, then fill `{}` in order.
#[must_use]
pub fn tf(en: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut it = args.iter();
    let mut parts = t(en).split("{}");
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for p in parts {
        out.push_str(it.next().copied().unwrap_or(""));
        out.push_str(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_names_no_board() {
        // Every Korean line that says "보드" has its phone line, the phone
        // lines are keys of the table, keep their `{}` and never say "보드".
        for l in ANDROID
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with("##"))
        {
            let cols: Vec<&str> = l.split('\t').collect();
            assert!(cols.len() == 2 && !cols[1].is_empty(), "{l:?}");
        }
        let main = parse(STRINGS);
        let phone = parse(ANDROID);
        for (en, ko) in &main {
            if ko.contains("보드") {
                assert!(phone.contains_key(en), "no Android line for {en:?}");
            }
        }
        for (en, ko) in &phone {
            assert!(main.contains_key(en), "not in strings.tsv: {en:?}");
            assert!(!ko.contains("보드"), "{en:?}");
            assert_eq!(en.matches("{}").count(), ko.matches("{}").count(), "{en:?}");
        }
    }

    #[test]
    fn every_line_has_both() {
        for (n, l) in STRINGS.lines().enumerate() {
            if l.is_empty() || l.starts_with("##") {
                continue;
            }
            let cols: Vec<&str> = l.split('\t').collect();
            assert_eq!(cols.len(), 2, "line {}: {l:?}", n + 1);
            assert_eq!(
                cols[0].matches("{}").count(),
                cols[1].matches("{}").count(),
                "line {}",
                n + 1
            );
        }
    }

    #[test]
    fn korean_and_fallback() {
        set_lang("ko");
        assert_eq!(t("New memo"), "새 메모");
        assert_eq!(t("no such words"), "no such words");
        assert_eq!(tf("{} memos", &["3"]), "메모 3장");
        set_lang("en");
        assert_eq!(t("New memo"), "New memo");
    }
}
