//! One running copy of an app per folder, and a way to send it commands.
//!
//! - **Lock:** an OS lock on `<dir>/instance.lock` (Linux `flock`, Windows
//!   no-share open), held while the app runs. The system lets go of it when
//!   the app ends, also by a crash, so a new start is never blocked by a
//!   stale file and no process id has to be guessed.
//! - **Inbox:** `<dir>/inbox/`, one small JSON file per command
//!   (`{"v":1,"cmd":"show"}`), written atomically. The running app reads and
//!   deletes them in name order (time first), so a second start, the CLI or
//!   another Suite app can reach it without sockets or new dependencies.
//!   (CLOCK-DESIGN §2; Memo's `raise` file, generalised.)

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Another copy of the app holds the lock.
#[derive(Debug, PartialEq, Eq)]
pub struct Busy;

/// Take the lock in `dir`: `Ok(Some(file))` to keep while the app runs,
/// `Ok(None)` when the file cannot be made (run without one), `Err(Busy)`
/// when another copy holds it.
///
/// # Errors
///
/// `Busy` when another copy holds the lock.
pub fn acquire(dir: &Path) -> Result<Option<File>, Busy> {
    let _ = std::fs::create_dir_all(dir);
    let mut opts = OpenOptions::new();
    opts.create(true).truncate(false).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // No sharing: a second open fails while this one is held.
        opts.share_mode(0);
    }
    let file = match opts.open(dir.join("instance.lock")) {
        Ok(f) => f,
        // Windows: held by the running copy. Elsewhere: cannot tell, run.
        Err(_) if cfg!(windows) => return Err(Busy),
        Err(_) => return Ok(None),
    };
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: flock on a descriptor this File owns.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            return Err(Busy);
        }
    }
    Ok(Some(file))
}

/// Whether some copy holds the lock in `dir` (the CLI's "is Clock running?").
/// Takes and drops the lock when free, so it never blocks the app.
#[must_use]
pub fn running(dir: &Path) -> bool {
    if !dir.join("instance.lock").exists() {
        return false;
    }
    matches!(acquire(dir), Err(Busy))
}

/// The inbox folder in `dir`.
#[must_use]
pub fn inbox(dir: &Path) -> PathBuf {
    dir.join("inbox")
}

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Leave one command (a JSON object as text) in the inbox of `dir`.
///
/// # Errors
///
/// When the inbox folder or the command file cannot be written.
pub fn send(dir: &Path, json: &str) -> std::io::Result<()> {
    let ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    // Zero-padded so names sort by time.
    let name = format!("{ns:020}-{}-{seq}.json", std::process::id());
    crate::paths::write_atomic(&inbox(dir).join(name), json)
}

/// Take every waiting command, oldest first; each file is deleted as read.
/// Half-written temporaries (`*.tmp`) are left for their writer.
#[must_use]
pub fn take(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(inbox(dir)) else {
        return Vec::new();
    };
    let mut names: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|p| {
            let text = std::fs::read_to_string(&p).ok();
            let _ = std::fs::remove_file(&p);
            text
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("glasslet-instance-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn second_lock_is_busy_and_freed_on_drop() {
        let d = scratch("lock");
        assert!(!running(&d));
        let held = acquire(&d).expect("free").expect("file");
        // flock is per open file description: a second open in the same
        // process is refused too, as from another process.
        assert_eq!(acquire(&d).err(), Some(Busy));
        assert!(running(&d));
        drop(held);
        assert!(!running(&d));
        assert!(acquire(&d).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn inbox_keeps_order_and_empties() {
        let d = scratch("inbox");
        for i in 0..5 {
            send(&d, &format!("{{\"cmd\":\"n{i}\"}}")).unwrap();
        }
        let got = take(&d);
        assert_eq!(got.len(), 5);
        assert!(got[0].contains("n0") && got[4].contains("n4"));
        assert_eq!(take(&d), [] as [std::string::String; 0]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
