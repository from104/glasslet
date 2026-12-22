//! Todo's words: English in the code, Korean from `strings.tsv` (one table
//! for Rust and Slint; the build turns it into Slint's .po).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

const STRINGS: &str = include_str!("strings.tsv");
static KO: AtomicBool = AtomicBool::new(false);

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| {
        STRINGS
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with("##"))
            .filter_map(|l| {
                let mut c = l.split('\t');
                Some((c.next()?, c.next().filter(|k| !k.is_empty())?))
            })
            .collect()
    })
}

/// "ko" or "en" ("" = the system's). Returns the language in use.
pub fn set_lang(code: &str) -> &'static str {
    let code = if code.is_empty() {
        glasslet_memo_core::i18n::system_lang()
    } else {
        code
    };
    let ko = code.starts_with("ko");
    KO.store(ko, Ordering::Relaxed);
    glasslet_shell::shown::set_lang(if ko { "ko" } else { "en" });
    if ko { "ko" } else { "en" }
}

pub fn lang() -> &'static str {
    if KO.load(Ordering::Relaxed) {
        "ko"
    } else {
        "en"
    }
}

/// Translate (English in, the current language out).
pub fn t(en: &str) -> &str {
    if KO.load(Ordering::Relaxed) {
        table().get(en).copied().unwrap_or(en)
    } else {
        en
    }
}

/// Translate, then fill each `{}` in order.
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
    /// Every word the app and its window use has its Korean.
    #[test]
    fn every_word_has_korean() {
        let keys = super::STRINGS.lines().filter_map(|l| l.split('\t').next());
        let keys: std::collections::HashSet<&str> = keys.collect();
        for file in [
            "src/main.rs",
            "src/view.rs",
            "src/pages.rs",
            "ui/app.slint",
            "ui/parts.slint",
            "../glasslet-ui/ui/date.slint",
            "../glasslet-ui/ui/time.slint",
            "../glasslet-ui/ui/glass.slint",
        ] {
            let src = std::fs::read_to_string(file).unwrap();
            for call in [" t(\"", "(t(\"", "tf(\"", "@tr(\""] {
                for word in src.split(call).skip(1) {
                    let mut quotes = word.match_indices('"').map(|q| q.0);
                    let end = quotes.find(|&i| !word[..i].ends_with('\\')).unwrap();
                    assert!(keys.contains(&word[..end]), "{file}: {}", &word[..end]);
                }
            }
        }
    }
}
