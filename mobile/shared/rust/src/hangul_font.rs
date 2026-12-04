//! Hangul fallback on phones whose fonts.xml fontique cannot use.
//!
//! fontique 0.13 builds Android script fallbacks only from `<font>`
//! entries that carry `postScriptName`. AOSP's fonts.xml has them, so the
//! emulator shows Hangul; Samsung's (Galaxy A35) does not, so Hangul came
//! out as boxes. Here we find a Korean system font ourselves and add it as
//! the fallback for the Hangul script. Shared by every Glasslet Android app.
use slint::fontique_013::fontique;
use std::path::{Path, PathBuf};

pub fn ensure() {
    // Once per process: Back ends the activity but keeps the process, and the
    // collection is shared, so a second run would add the fonts again.
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(add);
}

fn add() {
    symbols();
    let Some(path) = find() else {
        log::warn!("hangul font: no Korean system font found");
        return;
    };
    let data = match std::fs::read(&path) {
        Ok(d) => d,
        Err(e) => {
            log::warn!("hangul font: cannot read {}: {e}", path.display());
            return;
        }
    };
    let mut collection = slint::fontique_013::shared_collection();
    let fonts = collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(data)), None);
    let ids: Vec<_> = fonts.iter().map(|f| f.0).collect();
    // Last for the Common script too, and for Latin (fontique gives a sign
    // the script of the words around it): CJK fonts carry ☐ ☑ and other
    // signs that Android's subsetted symbol fonts lack.
    for script in [*b"Hang", *b"Kore", *b"Zyyy", *b"Latn"] {
        collection.append_fallbacks(fontique::FallbackKey::new(fontique::Script::from_bytes(script), None), ids.iter().copied());
    }
    log::info!("hangul font: {} ({} families) added as Hangul fallback", path.display(), ids.len());
}

/// The first font file a `lang="ko…"` family names in the system font
/// configuration, else a file in /system/fonts whose name says Korean/CJK.
fn find() -> Option<PathBuf> {
    let root = std::env::var("ANDROID_ROOT").unwrap_or_else(|_| "/system".into());
    let fonts = Path::new(&root).join("fonts");
    for xml in ["etc/font_fallback.xml", "etc/fonts.xml"] {
        let Ok(text) = std::fs::read_to_string(Path::new(&root).join(xml)) else { continue };
        if let Some(file) = korean_file_in(&text) {
            let p = fonts.join(file.trim());
            log::info!("hangul font: {xml} names {}", p.display());
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let mut names: Vec<String> = std::fs::read_dir(&fonts).ok()?.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
    names.sort();
    let pick = |pat: &str| names.iter().find(|n| n.to_ascii_lowercase().contains(pat)).cloned();
    let name = pick("korean").or_else(|| pick("kr-")).or_else(|| pick("cjk"))?;
    log::info!("hangul font: picked {name} from {}", fonts.display());
    Some(fonts.join(name))
}

/// Tiny scan, no XML crate: `<family lang="ko…">` … `<font …>FILE</font>`.
fn korean_file_in(xml: &str) -> Option<&str> {
    let mut rest = xml;
    while let Some(i) = rest.find("<family") {
        rest = &rest[i..];
        let end = rest.find("</family>").unwrap_or(rest.len());
        let family = &rest[..end];
        let head = &family[..family.find('>').unwrap_or(0)];
        let is_ko = head.split("lang=\"").nth(1).and_then(|s| s.split('"').next()).is_some_and(|langs| langs.split([',', ' ']).any(|l| l == "ko" || l.starts_with("ko-")));
        if is_ko && let Some(f) = family.find("<font") {
            let font = &family[f..];
            let open = font.find('>')? + 1;
            let close = font[open..].find('<')? + open;
            return Some(&font[open..close]);
        }
        rest = &rest[end.min(rest.len())..];
        if rest.len() < 8 {
            break;
        }
        rest = &rest[1..];
    }
    None
}

/// Symbols (☐ ☑ ✓ → …) the same way: fontique finds no fallback for the
/// Common script on Android, so Memo's checkboxes came out as boxes. Every
/// system font named for symbols is added for Zyyy, Zsym and Latn (a sign
/// takes the script of the words around it).
fn symbols() {
    let root = std::env::var("ANDROID_ROOT").unwrap_or_else(|_| "/system".into());
    let fonts = Path::new(&root).join("fonts");
    let Ok(dir) = std::fs::read_dir(&fonts) else { return };
    let mut files: Vec<PathBuf> = dir.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().contains("symbol"))).collect();
    files.sort();
    let mut collection = slint::fontique_013::shared_collection();
    for path in files {
        let Ok(data) = std::fs::read(&path) else { continue };
        let ids: Vec<_> = collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(data)), None).iter().map(|f| f.0).collect();
        for script in [*b"Zyyy", *b"Zsym", *b"Latn"] {
            collection.append_fallbacks(fontique::FallbackKey::new(fontique::Script::from_bytes(script), None), ids.iter().copied());
        }
        log::info!("symbols font: {} added", path.display());
    }
}
