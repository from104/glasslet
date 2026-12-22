//! Glasslet Memo's logic, without any UI.
//!
//! The data folder is just a folder of md files: a folder is a board, an
//! `.md` file is a memo. What only the app needs (card places, tints, the
//! trash) lives in a hidden `.glasslet/` folder next to them, so the files
//! stay clean for VS Code, Obsidian, git or `cat` (MEMO-DESIGN §4).

pub mod board;
pub mod i18n;
pub mod lock;
pub mod md;
pub mod names;
pub mod prefs;
pub mod search;
pub mod share;
pub mod store;

pub use board::{Board, Card};
pub use prefs::{BoardPrefs, MemoPrefs, Prefs, WinState};
pub use store::{Memo, Store};

/// The six tints a memo can take: the Suite's, shared with Calc
/// (`Tints` in glasslet-ui). An old "slate" reads as grey.
pub use glasslet_shell::tint::TINTS;

/// The tint of a new memo with no other to follow.
pub const DEFAULT_TINT: &str = "autumn";

/// Write via a unique temporary file and rename (glasslet-shell's, shared
/// with the CLI and every app: two writers never share a temporary file;
/// Windows retries a held file).
///
/// # Errors
///
/// When the temporary file cannot be written or moved over `path`.
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    glasslet_shell::paths::write_atomic(path, text)
}

/// Memo's data folder: `$GLASSLET_MEMO_DIR`, else the folder chosen in
/// Memo's settings, else `~/.local/share/glasslet/memo` (`%APPDATA%` on
/// Windows). Clock uses it too (attach a memo, send laps to a new memo).
#[must_use]
pub fn data_root(prefs: &Prefs) -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("GLASSLET_MEMO_DIR") {
        return d.into();
    }
    if !prefs.data_dir.is_empty() {
        return prefs.data_dir.clone().into();
    }
    default_root()
}

/// Where memos live when no folder is chosen: `~/.local/share/glasslet/memo`
/// (`%APPDATA%` on Windows).
pub fn default_root() -> std::path::PathBuf {
    use std::path::PathBuf;
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.unwrap_or_else(|| ".".into())
        .join("glasslet")
        .join("memo")
}

/// [`data_root`] from Memo's saved settings (for other Suite apps).
#[must_use]
pub fn data_root_saved() -> std::path::PathBuf {
    let prefs = glasslet_shell::paths::config_root()
        .and_then(|r| std::fs::read_to_string(r.join("memo").join("settings.json")).ok())
        .map(|t| Prefs::parse(&t))
        .unwrap_or_default();
    data_root(&prefs)
}

/// The lock every writer of a data folder takes for the moment it writes
/// one file: the app's saves and the sync (MEMO-SYNC-DESIGN §13), so a
/// sync never replaces a memo between the app's check and its write. Kept
/// in the state folder, not the data folder (a folder sync must not copy
/// it to another PC).
#[must_use]
pub fn write_lock_dir(root: &std::path::Path) -> std::path::PathBuf {
    // FNV-1a of the folder's path: one lock per data folder.
    // The same folder however it is written (a trailing /, a symlink).
    let root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in root.to_string_lossy().as_bytes() {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    let name = format!("write-{h:016x}");
    match glasslet_shell::paths::state_root() {
        Some(s) => s.join("memo").join(name),
        None => root.join(store::APP_DIR).join(name),
    }
}

/// Take [`write_lock_dir`] (waits up to two seconds).
///
/// # Errors
///
/// When the lock is not free within the timeout, or the lock file cannot be made.
pub fn write_lock(root: &std::path::Path) -> std::io::Result<glasslet_shell::paths::DirLock> {
    glasslet_shell::paths::DirLock::acquire_with_timeout(
        &write_lock_dir(root),
        std::time::Duration::from_secs(2),
    )
}
