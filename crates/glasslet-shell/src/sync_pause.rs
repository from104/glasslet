//! A pause of every app's automatic sync on this PC (`glasslet-cli sync
//! pause`): Memo, Todo, Day and the settings sync wait until it ends. A
//! sync asked for by hand still runs. The pause always ends by itself, so
//! a script that dies cannot leave the sync off.

use std::io;
use std::path::{Path, PathBuf};

/// The longest pause: one day.
pub const MAX_MS: i64 = 24 * 3_600_000;

fn file(state_root: &Path) -> PathBuf {
    state_root.join("sync-paused")
}

/// When the pause ends (Unix ms), while one holds at `now`.
#[must_use]
pub fn until(state_root: &Path, now: i64) -> Option<i64> {
    let t = std::fs::read_to_string(file(state_root)).ok()?;
    let end: i64 = t.trim().parse().ok()?;
    // A pause past the longest (a clock set back) ends now.
    (end > now && end - now <= MAX_MS).then_some(end)
}

/// Automatic sync paused now, in the Suite's state folder.
#[must_use]
pub fn paused_now() -> bool {
    crate::paths::state_root().is_some_and(|r| until(&r, crate::time::now_ms()).is_some())
}

/// Pause until `end` (Unix ms; at most [`MAX_MS`] from now).
///
/// # Errors
///
/// When the state folder cannot be created or the file cannot be written.
pub fn set(state_root: &Path, end: i64) -> io::Result<()> {
    std::fs::create_dir_all(state_root)?;
    crate::paths::write_atomic(&file(state_root), &end.to_string())
}

/// End the pause. False: there was none.
///
/// # Errors
///
/// When the file exists and cannot be removed.
pub fn clear(state_root: &Path) -> io::Result<bool> {
    match std::fs::remove_file(file(state_root)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_ends_by_itself() {
        let d = std::env::temp_dir().join(format!("glasslet-pause-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(until(&d, 1_000), None);
        set(&d, 61_000).unwrap();
        assert_eq!(until(&d, 1_000), Some(61_000));
        assert_eq!(until(&d, 61_000), None);
        // Longer than a day from now: not taken.
        set(&d, 1_000 + MAX_MS + 1).unwrap();
        assert_eq!(until(&d, 1_000), None);
        assert!(clear(&d).unwrap());
        assert!(!clear(&d).unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }
}
