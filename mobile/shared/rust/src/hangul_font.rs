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
    for script in [*b"Hang", *b"Kore"] {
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
