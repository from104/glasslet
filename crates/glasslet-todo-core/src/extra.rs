//! Small things the app needs from the core: a note's checklist count
//! (TODO-DESIGN §4: the "2/5" on a row) and putting a conflict copy aside
//! when the user closes its notice (§13.3).

use std::fs;
use std::path::Path;

use crate::store::{Store, WriteError, free_name};

/// A note's checklist: (ticked, all) over its `- [ ]` / `- [x]` lines
/// (also `*` and `+` bullets, and indented ones).
#[must_use]
pub fn steps(note: &str) -> (usize, usize) {
    let mut c = (0, 0);
    for l in note.lines() {
        let l = l.trim_start();
        let Some(rest) = l
            .strip_prefix("- ")
            .or_else(|| l.strip_prefix("* "))
            .or_else(|| l.strip_prefix("+ "))
        else {
            continue;
        };
        if rest.starts_with("[ ]") {
            c.1 += 1;
        } else if rest.starts_with("[x]") || rest.starts_with("[X]") {
            c.0 += 1;
            c.1 += 1;
        }
    }
    c
}

impl Store {
    /// Moves a conflict copy to `trash/conflicts/` (never deletes it) and
    /// forgets it; the user closed its notice.
    ///
    /// # Errors
    ///
    /// `NotFound` when `file` is not there, `Busy` when the lock stays busy, `Io` when it cannot be moved.
    pub fn put_aside(&mut self, file: &Path) -> Result<(), WriteError> {
        if !self.conflicts.iter().any(|c| c.file == file) {
            return Err(WriteError::NotFound(file.display().to_string()));
        }
        {
            let _l = self.lock()?;
            let dir = self.roots().trash().join("conflicts");
            fs::create_dir_all(&dir)?;
            if file.exists() {
                fs::rename(file, free_name(&dir, file))?;
            }
        }
        self.reload();
        Ok(())
    }
}

impl Store {
    /// Reads one list's `.done.json` (once): a list's "Finished N" counts
    /// and shows the older finished tasks too, without reading every list's.
    pub fn ensure_done_of(&mut self, list: &str) {
        if let Some(li) = self.list_index(list) {
            self.ensure_done(li);
        }
    }
}
