//! Day's words: English in the code, Korean from `strings.tsv` (one table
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

/// The whole table, for the build script and the "every word" test.
#[cfg(test)]
pub fn all() -> &'static str {
    STRINGS
}

#[cfg(test)]
mod tests {
    /// The app's source files, without this one (its patterns are not words).
    fn sources_in(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources_in(&path, out);
            } else if path.extension() == Some("rs".as_ref()) && !path.ends_with("i18n.rs") {
                out.push(path);
            }
        }
    }

    /// Every word the app and its window use has its Korean.
    #[test]
    fn every_word_has_korean() {
        let table: std::collections::HashSet<&str> = super::all()
            .lines()
            .filter(|l| !l.starts_with("##"))
            .filter_map(|l| l.split('\t').next())
            .collect();
        let re_like = |src: &str, open: &str| -> Vec<String> {
            src.match_indices(open)
                .filter_map(|(i, _)| {
                    let rest = &src[i + open.len()..];
                    let mut out = String::new();
                    let mut esc = false;
                    for c in rest.chars() {
                        if esc {
                            out.push('\\');
                            out.push(c);
                            esc = false;
                        } else if c == '\\' {
                            esc = true;
                        } else if c == '"' {
                            return Some(out);
                        } else {
                            out.push(c);
                        }
                    }
                    None
                })
                .collect()
        };
        let mut missing = Vec::new();
        let mut sources = Vec::new();
        sources_in(std::path::Path::new("src"), &mut sources);
        for f in sources {
            let src = std::fs::read_to_string(f).unwrap();
            for k in re_like(&src, " t(\"")
                .into_iter()
                .chain(re_like(&src, "tf(\""))
                .chain(re_like(&src, "(t(\""))
            {
                if !table.contains(k.as_str()) {
                    missing.push(k);
                }
            }
        }
        for f in [
            "ui/app.slint",
            "ui/parts.slint",
            "../glasslet-ui/ui/date.slint",
        ] {
            let src = std::fs::read_to_string(f).unwrap();
            for k in re_like(&src, "@tr(\"") {
                if !table.contains(k.as_str()) {
                    missing.push(k);
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "no Korean for: {missing:?}");
    }
}
