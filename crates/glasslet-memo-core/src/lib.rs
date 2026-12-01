//! Glasslet Memo's logic, without any UI.
//!
//! The data folder is just a folder of md files: a folder is a board, an
//! `.md` file is a memo. What only the app needs (card places, tints, the
//! trash) lives in a hidden `.glasslet/` folder next to them, so the files
//! stay clean for VS Code, Obsidian, git or `cat` (MEMO-DESIGN §4).

pub mod board;
pub mod i18n;
pub mod md;
pub mod names;
pub mod prefs;
pub mod search;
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
pub fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    glasslet_shell::paths::write_atomic(path, text)
}
