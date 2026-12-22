//! Copies of this PC's files before a sync changes them (TODO-SYNC-DESIGN
//! §7.3): `<state>/sync/backup/<date>/todo/<time>-<md5 8>-<file>`. A later
//! run the same day never overwrites an earlier copy; the same content is
//! kept once. Everything for 48 hours, then each file's first copy of a
//! day for 30 days.

use std::path::{Path, PathBuf};

use glasslet_google::hash::md5_hex;
use glasslet_todo_core::Zone;

const KEEP_ALL_MS: i64 = 48 * 3_600_000;
const KEEP_DAYS: i64 = 30;

/// The backup folder (`<state root>/sync/backup`).
#[must_use]
pub fn root(state_root: &Path) -> PathBuf {
    state_root.join("sync").join("backup")
}

/// The file's name inside the data folder, flattened (`lists_tasks.json`).
fn flat(data: &Path, file: &Path) -> String {
    file.strip_prefix(data)
        .unwrap_or(file)
        .to_string_lossy()
        .replace(['/', '\\'], "_")
}

/// Keeps `text` (the file's content before a change). An error means the
/// change must not be made.
///
/// # Errors
///
/// The backup file cannot be written.
pub fn keep(
    root: &Path,
    data: &Path,
    file: &Path,
    text: &str,
    now: i64,
) -> std::io::Result<PathBuf> {
    let stamp = Zone::system().rfc3339(now);
    let (day, hms) = (&stamp[..10], stamp[11..19].replace(':', ""));
    let dir = root.join(day).join("todo");
    let name = flat(data, file);
    let md5 = &md5_hex(text.as_bytes())[..8];
    // The same content of the same file today: already kept.
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.ends_with(&format!("-{md5}-{name}")) {
                return Ok(e.path());
            }
        }
    }
    let p = dir.join(format!("{hms}-{md5}-{name}"));
    glasslet_shell::paths::write_atomic(&p, text)?;
    Ok(p)
}

/// Every backup file, newest day first.
#[must_use]
pub fn list(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut days: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    days.sort();
    days.reverse();
    for d in days {
        let mut files: Vec<PathBuf> = std::fs::read_dir(d.join("todo"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        files.sort();
        out.extend(files);
    }
    out
}

/// Drops what is past keeping. Days are folder names (`YYYY-MM-DD`).
pub fn prune(root: &Path, now: i64) {
    let zone = Zone::system();
    let today = zone.rfc3339(now);
    let cut_all = zone.rfc3339(now - KEEP_ALL_MS);
    let cut_day = zone.rfc3339(now - KEEP_DAYS * 86_400_000);
    let Ok(rd) = std::fs::read_dir(root) else {
        return;
    };
    for e in rd.flatten() {
        let day = e.file_name().to_string_lossy().into_owned();
        if day.len() != 10 || day.as_str() > &today[..10] {
            continue;
        }
        let dir = e.path().join("todo");
        if day.as_str() < &cut_day[..10] {
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::remove_dir(e.path());
            continue;
        }
        if day.as_str() >= &cut_all[..10] {
            continue;
        }
        // Older than 48 hours: each file's first copy of the day.
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .collect();
        files.sort();
        let mut seen = std::collections::BTreeSet::new();
        for f in files {
            let orig = f.splitn(3, '-').nth(2).unwrap_or(&f).to_string();
            if !seen.insert(orig) {
                let _ = std::fs::remove_file(dir.join(&f));
            }
        }
    }
}
