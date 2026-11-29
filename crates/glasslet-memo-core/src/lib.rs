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
pub use prefs::{MemoPrefs, Prefs, WinState};
pub use store::{Memo, Store};

/// The seven tints a memo can take (Sticky Notes has seven colours, one of
/// them dark): names from Glasslet's glass tints (`Tints` in glasslet-ui).
pub const TINTS: [&str; 7] = ["autumn", "forest", "azalea", "amethyst", "ocean", "slate", "grey"];

/// The tint of a new memo with no other to follow.
pub const DEFAULT_TINT: &str = "autumn";

/// Write via a temporary file in the same folder and rename it into place,
/// so a crash never leaves half a file. Windows may refuse the rename for a
/// moment while another program (a sync client, an indexer) holds the
/// file: try again a few times.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(std::path::Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.glasslet-tmp"));
    std::fs::write(&tmp, bytes)?;
    let mut tries = 0;
    loop {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if cfg!(windows) && tries < 5 => {
                tries += 1;
                let _ = e;
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
}
