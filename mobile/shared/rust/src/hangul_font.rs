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
    // Once per UI thread. Slint keeps its font collection in the thread's
    // global context, and Back ends the activity but keeps the process: the
    // next `android_main` runs on a new thread with a new collection. A
    // process-wide `Once` left that one without our fallbacks, so signs (▾ ☐)
    // and, on Samsung, Hangul turned into boxes after leaving and coming back.
    // The same thread twice would add the fonts again, so it is skipped.
    static DONE_ON: std::sync::Mutex<Option<std::thread::ThreadId>> = std::sync::Mutex::new(None);
    let me = std::thread::current().id();
    let mut done_on = DONE_ON
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if *done_on != Some(me) {
        add();
        *done_on = Some(me);
    }
}

/// The font files, read once per process and shared by every thread's
/// collection (a `Blob` is an `Arc`): reading the 32 MB CJK file again on each
/// reopen kept every copy alive.
struct Files {
    symbols: Vec<(PathBuf, fontique::Blob<u8>)>,
    hangul: Option<(PathBuf, fontique::Blob<u8>)>,
}

fn files() -> &'static Files {
    static FILES: std::sync::OnceLock<Files> = std::sync::OnceLock::new();
    FILES.get_or_init(|| Files {
        symbols: symbol_files(),
        hangul: hangul_file(),
    })
}

fn read(path: &Path) -> Option<fontique::Blob<u8>> {
    match std::fs::read(path) {
        Ok(d) => Some(fontique::Blob::new(std::sync::Arc::new(d))),
        Err(e) => {
            log::warn!("font: cannot read {}: {e}", path.display());
            None
        }
    }
}

fn hangul_file() -> Option<(PathBuf, fontique::Blob<u8>)> {
    let Some(path) = find() else {
        log::warn!("hangul font: no Korean system font found");
        return None;
    };
    let blob = read(&path)?;
    Some((path, blob))
}

/// Adds `ids` after what the collection already falls back to for `script`.
/// fontique asks the system (fonts.xml) for a script's fallbacks only while
/// the key is unset, so appending to an unset key would hide the system's
/// list (with no Korean font found, Hangul itself would turn to boxes): read
/// it first, then set the whole list.
fn add_fallbacks(
    collection: &mut fontique::Collection,
    script: [u8; 4],
    ids: &[fontique::FamilyId],
) {
    let key = fontique::FallbackKey::new(fontique::Script::from_bytes(script), None);
    let mut list: Vec<_> = collection.fallback_families(key).collect();
    for id in ids {
        if !list.contains(id) {
            list.push(*id);
        }
    }
    collection.set_fallbacks(key, list.into_iter());
}

fn add() {
    let files = files();
    let mut collection = slint::fontique_013::shared_collection();
    // Symbols (☐ ☑ ✓ → …): fontique finds no fallback for the Common script
    // on Android, so Memo's checkboxes came out as boxes. Every system font
    // named for symbols backs Zyyy, Zsym and Latn, and, after the Korean
    // font, Hang and Kore (a sign takes the script of the words around it:
    // Memo's list preview "…요. ☐ 위의…" is Hangul, and the emulator's CJK
    // font has no ☐).
    let mut symbols = Vec::new();
    for (path, blob) in &files.symbols {
        symbols.extend(
            collection
                .register_fonts(blob.clone(), None)
                .iter()
                .map(|f| f.0),
        );
        log::info!("symbols font: {} added", path.display());
    }
    for script in [*b"Zyyy", *b"Zsym", *b"Latn"] {
        add_fallbacks(&mut collection, script, &symbols);
    }
    if let Some((path, blob)) = &files.hangul {
        let ids: Vec<_> = collection
            .register_fonts(blob.clone(), None)
            .iter()
            .map(|f| f.0)
            .collect();
        // Last for the Common script too, and for Latin (fontique gives a
        // sign the script of the words around it): CJK fonts carry ☐ ☑ and
        // other signs that Android's subsetted symbol fonts lack.
        for script in [*b"Hang", *b"Kore", *b"Zyyy", *b"Latn"] {
            add_fallbacks(&mut collection, script, &ids);
        }
        log::info!(
            "hangul font: {} ({} families) added as Hangul fallback",
            path.display(),
            ids.len()
        );
    }
    for script in [*b"Hang", *b"Kore"] {
        add_fallbacks(&mut collection, script, &symbols);
    }
}

/// The first font file a `lang="ko…"` family names in the system font
/// configuration, else a file in /system/fonts whose name says Korean/CJK.
fn find() -> Option<PathBuf> {
    let root = std::env::var("ANDROID_ROOT").unwrap_or_else(|_| "/system".into());
    let fonts = Path::new(&root).join("fonts");
    for xml in ["etc/font_fallback.xml", "etc/fonts.xml"] {
        let Ok(text) = std::fs::read_to_string(Path::new(&root).join(xml)) else {
            continue;
        };
        if let Some(file) = korean_file_in(&text) {
            let p = fonts.join(file.trim());
            log::info!("hangul font: {xml} names {}", p.display());
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let mut names: Vec<String> = std::fs::read_dir(&fonts)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    names.sort();
    let pick = |pat: &str| {
        names
            .iter()
            .find(|n| n.to_ascii_lowercase().contains(pat))
            .cloned()
    };
    let name = pick("korean")
        .or_else(|| pick("kr-"))
        .or_else(|| pick("cjk"))?;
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
        let is_ko = head
            .split("lang=\"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .is_some_and(|langs| {
                langs
                    .split([',', ' '])
                    .any(|l| l == "ko" || l.starts_with("ko-"))
            });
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

/// Every system font file named for symbols, in name order.
fn symbol_files() -> Vec<(PathBuf, fontique::Blob<u8>)> {
    let root = std::env::var("ANDROID_ROOT").unwrap_or_else(|_| "/system".into());
    let fonts = Path::new(&root).join("fonts");
    let Ok(dir) = std::fs::read_dir(&fonts) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = dir
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains("symbol"))
        })
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|p| read(&p).map(|b| (p, b)))
        .collect()
}
