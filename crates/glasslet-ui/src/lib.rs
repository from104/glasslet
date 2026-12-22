//! The glass UI every Glasslet Suite app shares, as Slint files in `ui/`.
//!
//! An app lists this crate under `[build-dependencies]` and, in its build
//! script, maps the library name `glasslet-ui` to [`ui_dir`]:
//!
//! ```ignore
//! let config = slint_build::CompilerConfiguration::new()
//!     .with_library_paths([("glasslet-ui".to_string(), glasslet_ui::ui_dir())].into());
//! ```
//!
//! Then `import { TitleBar } from "@glasslet-ui/shell.slint";`.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The folder of the shared `.slint` files, for a build script's library path.
/// (A build-dependency the build script calls, not a `links` variable: Cargo
/// cannot see a `DEP_*` read, so it reported the dependency as unused.)
#[must_use]
pub fn ui_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("ui")
}

/// The Slint side's Korean, made from an app's strings.tsv (one table for Rust
/// and Slint): `<out>/lang/ko/LC_MESSAGES/<package>.po`. Returns `<out>/lang`
/// for `with_bundled_translations`. For build scripts only.
///
/// slint-build tells Cargo to watch that folder. Files written while the
/// build script runs are newer than its start, so Cargo would run it again and
/// recompile the app on every build; the output gets the table's own time.
///
/// # Panics
/// When the table cannot be read or the folder cannot be written.
#[must_use]
pub fn translations(tsv: &Path) -> PathBuf {
    println!("cargo::rerun-if-changed={}", tsv.display());
    let env = |name| std::env::var(name).expect("set by Cargo");
    let text = std::fs::read_to_string(tsv).expect("strings.tsv");
    let root = PathBuf::from(env("OUT_DIR")).join("lang");
    let ko = root.join("ko");
    let dir = ko.join("LC_MESSAGES");
    let file = dir.join(format!("{}.po", env("CARGO_PKG_NAME")));
    std::fs::create_dir_all(&dir).expect("lang dir");
    std::fs::write(&file, po(&text)).expect("po");
    let time = std::fs::metadata(tsv)
        .and_then(|m| m.modified())
        .expect("strings.tsv time");
    for path in [&file, &dir, &ko, &root] {
        set_time(path, time).expect("lang time");
    }
    root
}

/// The gettext table of a strings.tsv: `English<tab>Korean` lines, `##` comments.
fn po(tsv: &str) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let mut po =
        String::from("msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\n");
    for line in tsv
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("##"))
    {
        let mut c = line.split('\t');
        if let (Some(en), Some(ko)) = (c.next(), c.next())
            && !ko.is_empty()
        {
            for part in ["msgid \"", &esc(en), "\"\nmsgstr \"", &esc(ko), "\"\n\n"] {
                po.push_str(part);
            }
        }
    }
    po
}

/// Sets the modification time of a file or a folder.
fn set_time(path: &Path, time: SystemTime) -> std::io::Result<()> {
    let mut open = OpenOptions::new();
    if path.is_dir() {
        open.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_WRITE_ATTRIBUTES, and FILE_FLAG_BACKUP_SEMANTICS: without
            // it Windows does not open a folder.
            open.access_mode(0x0100).custom_flags(0x0200_0000);
        }
    } else {
        open.write(true);
    }
    open.open(path)?.set_modified(time)
}
