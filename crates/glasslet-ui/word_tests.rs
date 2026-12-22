//! The apps' check that every text they show has its Korean; each app takes
//! this file into its own tests.

use std::collections::BTreeSet;
use std::path::Path;

fn sources(dir: &Path, ext: &str, out: &mut String) {
    for path in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        if path.is_dir() {
            sources(&path, ext, out);
        } else if path.extension() == Some(ext.as_ref()) && !path.ends_with("i18n.rs") {
            *out += &std::fs::read_to_string(&path).unwrap();
        }
    }
}

/// The `nth` text of each `call("…", "…")` in `src`, as strings.tsv has it.
fn texts(src: &str, call: &str, nth: usize) -> Vec<String> {
    let src = src.replace("\\\"", "\0");
    let name = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    src.match_indices(call)
        .filter(|(i, _)| !src[..*i].ends_with(name))
        .filter_map(|(i, _)| {
            let mut parts = src[i + call.len()..].split('"');
            let between = (0..nth).all(|_| parts.nth(1) == Some(", "));
            parts.next().filter(|_| between)
        })
        .map(|w| w.replace('\0', "\\\""))
        .map(|w| w.replace("\\u{201c}", "\u{201c}"))
        .map(|w| w.replace("\\u{201d}", "\u{201d}"))
        .collect()
}

/// `shared`: the parts of glasslet-ui in use. `labels`: helpers whose second
/// text is shown. `more`: words from tables.
pub fn check(tsv: &str, shared: &[&str], labels: &[&str], more: &[&str]) {
    let (mut rust, mut slint) = (String::new(), String::new());
    sources(Path::new("src"), "rs", &mut rust);
    sources(Path::new("ui"), "slint", &mut slint);
    for part in shared {
        let file = format!("../glasslet-ui/ui/{part}.slint");
        slint += &std::fs::read_to_string(file).unwrap();
    }
    let mut words = texts(&slint, "@tr(\"", 0);
    words.extend(texts(&rust, "t(\"", 0));
    words.extend(texts(&rust, "tf(\"", 0));
    words.extend(labels.iter().flat_map(|l| texts(&rust, l, 1)));
    words.extend(more.iter().map(ToString::to_string));
    assert!(words.len() > 80, "{}", words.len());
    let have: BTreeSet<&str> = tsv.lines().filter_map(|l| l.split('\t').next()).collect();
    words.retain(|w| !w.is_empty() && !have.contains(w.as_str()));
    assert!(words.is_empty(), "no Korean for: {words:#?}");
}
