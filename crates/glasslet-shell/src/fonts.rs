//! Symbol fallback fonts for the desktop apps (docs/FONT-FALLBACK.md).
//!
//! Slint lays out text with parley, which picks a fallback font per script
//! from fontique. On Windows fontique asks DirectWrite for ONE family per
//! script, from a sample of that script (Latin: "abcdefg" → Segoe UI). A
//! sign such as ☐ ✓ ★ takes the script of the words around it, so it is
//! looked up in Segoe UI only and comes out as a box. Here we give those
//! scripts a longer list: the system's own pick first, then the system
//! fonts that carry the signs. Fonts are found by name; none are bundled.
//!
//! `GLASSLET_FONT_FALLBACK="Family A,Family B"` replaces the list (any OS;
//! also how the mechanism is tested on Linux). `GLASSLET_DEBUG_FONTS=1`
//! prints each script's final list.
use fontique::{FallbackKey, FamilyId, Script};
use slint::fontique_012::fontique;

/// Windows 10 and 11 ship all of these but Arial Unicode MS (Office).
#[cfg(windows)]
const FONTS: &[&str] = &[
    "Segoe UI Symbol",     // ☐ ☑ ✓ ★ ♥ ⚠ arrows, dingbats, misc. symbols
    "Segoe UI Emoji",      // text-style emoji the symbol font lacks
    "Cambria Math",        // ∑ ∫ ≤ and math letters
    "Malgun Gothic",       // ① ※ ㉠ and Korean signs, box drawing
    "Lucida Sans Unicode", // older signs and blocks
    "Arial Unicode MS",
    "MS Gothic",
];
/// macOS: the same shape of problem with CoreText; not checked on a Mac.
#[cfg(target_os = "macos")]
const FONTS: &[&str] = &[
    "Apple Symbols",
    "Apple Color Emoji",
    "STIX Two Math",
    "Apple SD Gothic Neo",
];
/// Linux: fontconfig already gives working fallbacks; leave them alone.
#[cfg(not(any(windows, target_os = "macos")))]
const FONTS: &[&str] = &[];

/// Latin and Hangul (the user's text), Han, and Common/Symbols for a run
/// of signs alone. Kept short: each script costs one system lookup.
const SCRIPTS: [[u8; 4]; 5] = [*b"Latn", *b"Hang", *b"Hani", *b"Zyyy", *b"Zsym"];

/// Once per process, after the backend is chosen (the collection belongs
/// to Slint's context).
pub fn add_symbol_fallbacks() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(add);
}

fn add() {
    let names: Vec<String> = match std::env::var("GLASSLET_FONT_FALLBACK") {
        Ok(v) => v
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        Err(_) => FONTS.iter().map(std::string::ToString::to_string).collect(),
    };
    if names.is_empty() {
        return;
    }
    let debug = std::env::var_os("GLASSLET_DEBUG_FONTS").is_some();
    let mut c = slint::fontique_012::shared_collection();
    let extra: Vec<FamilyId> = names
        .iter()
        .filter_map(|n| {
            let id = c.family_id(n);
            if debug && id.is_none() {
                eprintln!("fonts: no system family \"{n}\"");
            }
            id
        })
        .collect();
    if extra.is_empty() {
        return;
    }
    for script in SCRIPTS {
        let key = FallbackKey::new(Script::from_bytes(script), None);
        // The system's pick first. A key with a set list never asks the
        // system again, and the system's answer is not shared between
        // collection clones, so it has to be part of the list we set.
        let mut list: Vec<FamilyId> = c.fallback_families(key).collect();
        for id in &extra {
            if !list.contains(id) {
                list.push(*id);
            }
        }
        if debug {
            let shown: Vec<String> = list
                .iter()
                .map(|id| c.family_name(*id).unwrap_or("?").to_string())
                .collect();
            eprintln!(
                "fonts: {} → {}",
                String::from_utf8_lossy(&script),
                shown.join(", ")
            );
        }
        c.set_fallbacks(key, list.into_iter());
    }
}
