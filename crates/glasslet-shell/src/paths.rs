//! Config folders, atomic saving, and lock files.

use glasslet_num::to_int;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// The Suite's config root: `override_dir` if given, else `$GLASSLET_CONFIG_DIR`,
/// else the platform config folder + `glasslet`. Each app keeps its files in a
/// folder of its own under it (`calc/`, `memo/`, …); see [`app_config_dir`].
pub fn config_root_or(override_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(d) = override_dir {
        return Some(d.to_path_buf());
    }
    if let Some(d) = std::env::var_os("GLASSLET_CONFIG_DIR") {
        return Some(d.into());
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("glasslet"))
}

/// The Suite's config root using environment and platform defaults.
#[must_use]
pub fn config_root() -> Option<PathBuf> {
    config_root_or(None)
}

/// The Suite's data root (files worth syncing: reminders, presets):
/// `$GLASSLET_DATA_DIR`, else `<$GLASSLET_CONFIG_DIR>/data` when only the
/// config root is overridden (a scratch run never touches the real data),
/// else `~/.local/share/glasslet` (`%APPDATA%\glasslet` on Windows).
pub fn data_root() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("GLASSLET_DATA_DIR") {
        return Some(d.into());
    }
    if let Some(d) = std::env::var_os("GLASSLET_CONFIG_DIR") {
        return Some(PathBuf::from(d).join("data"));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    base.map(|b| b.join("glasslet"))
}

/// The Suite's runtime root (this PC only: locks, inboxes, running timers):
/// `$GLASSLET_STATE_DIR`, else `<$GLASSLET_CONFIG_DIR>/state` when only the
/// config root is overridden, else `~/.local/state/glasslet`
/// (`%LOCALAPPDATA%\glasslet` on Windows).
pub fn state_root() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("GLASSLET_STATE_DIR") {
        return Some(d.into());
    }
    if let Some(d) = std::env::var_os("GLASSLET_CONFIG_DIR") {
        return Some(PathBuf::from(d).join("state"));
    }
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
    };
    base.map(|b| b.join("glasslet"))
}

/// A run with any Suite folder overridden (tests, headless checks): it must
/// not ring aloud, notify the desktop or register itself to start at login.
#[must_use]
pub fn is_scratch() -> bool {
    [
        "GLASSLET_CONFIG_DIR",
        "GLASSLET_DATA_DIR",
        "GLASSLET_STATE_DIR",
    ]
    .iter()
    .any(|v| std::env::var_os(v).is_some())
}

/// Exports go to Downloads when it exists, else home.
pub fn export_dir() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map_or_else(|| ".".into(), PathBuf::from);
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_path_for(path: &Path) -> PathBuf {
    // The pid alone repeats (each Flatpak sandbox runs as pid 2), so a
    // per-process token from the clock at first use joins it.
    static TOKEN: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let token = *TOKEN.get_or_init(|| {
        let n = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        to_int::<u32>(n & 0xffff_ffff)
            ^ to_int::<u32>((n >> 32) & 0xffff_ffff)
            ^ std::process::id().rotate_left(16)
    });
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut name = OsString::from(path.as_os_str());
    name.push(format!(".{}.{token:08x}.{seq}.tmp", std::process::id()));
    PathBuf::from(name)
}

/// Write via a unique temporary file and rename, so a crash never leaves half
/// a file. Retries briefly if another process momentarily holds the target open
/// (common on Windows with sync folders or antivirus).
///
/// # Errors
///
/// When the folder cannot be created or the file cannot be written after the retries.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // A new file only its owner reads (memos, sync state, settings); a file
    // written again keeps the mode it had. Never readable by others between
    // the write and a caller's chmod.
    let open = |tmp: &Path| {
        let mut o = OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        o.open(tmp)
    };
    // A name taken (another writer's, or one a stopped writer left) is
    // never removed or followed: the next name is tried.
    let mut tmp = temp_path_for(path);
    let mut tries = 0;
    let mut f = loop {
        match open(&tmp) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && tries < 16 => {
                tries += 1;
                tmp = temp_path_for(path);
            }
            r => break r?,
        }
    };
    // A folder that takes no chmod (some FUSE, SMB, NTFS mounts) keeps
    // the private mode: never a failed save for it.
    #[cfg(unix)]
    if let Ok(m) = fs::metadata(path) {
        let _ = f.set_permissions(m.permissions());
    }
    // On disk before the rename: a power cut must not leave an empty file.
    // An empty text has nothing to lose, and a busy disk takes seconds.
    let written = if text.is_empty() {
        Ok(())
    } else {
        f.write_all(text.as_bytes()).and_then(|()| f.sync_all())
    };
    drop(f);
    if let Err(e) = written {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    let delays = [10u64, 25, 50, 100];
    let mut last_err = None;
    for (i, &ms) in delays.iter().enumerate() {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if cfg!(windows) && i + 1 < delays.len() => {
                last_err = Some(e);
                std::thread::sleep(Duration::from_millis(ms));
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last_err.unwrap_or_else(|| io::Error::other("atomic rename failed")))
}

/// Last modification time of `path`, used by GUIs to notice external CLI edits.
#[must_use]
pub fn mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

/// Exclusive advisory lock file `<dir>/.lock` for coordinating concurrent writes
/// between GUI apps and `glasslet-cli`.
#[derive(Debug)]
pub struct DirLock {
    path: PathBuf,
    /// Set by [`DirLock::keep_fresh`]: tells its heartbeat thread to stop.
    beat: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

const LOCK_TIMEOUT: Duration = Duration::from_secs(3);
const LOCK_STALE_AFTER: Duration = Duration::from_secs(30);

impl DirLock {
    /// Acquire `<dir>/.lock`, waiting up to 3 seconds if another process holds
    /// it and recovering stale locks left behind by crashed processes.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created, or the lock stays held beyond 3 seconds.
    pub fn acquire(dir: &Path) -> io::Result<Self> {
        Self::acquire_with_timeout(dir, LOCK_TIMEOUT)
    }

    /// Acquire `<dir>/.lock`, waiting at most `timeout`. Returns `Ok(None)` if
    /// the lock stays held by a live process beyond `timeout`, so a GUI thread
    /// never blocks for long and never writes without holding the lock.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created or the lock cannot be taken, other than by timeout.
    pub fn try_acquire_for(dir: &Path, timeout: Duration) -> io::Result<Option<Self>> {
        match Self::acquire_with_timeout(dir, timeout) {
            Ok(lock) => Ok(Some(lock)),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Acquire `<dir>/.lock` with a caller-chosen timeout.
    ///
    /// # Errors
    ///
    /// `TimedOut` when the lock stays held beyond `timeout`, or when the folder or lock file cannot be made.
    pub fn acquire_with_timeout(dir: &Path, timeout: Duration) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(".lock");
        let start = Instant::now();
        let mut backoff = 10u64;
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut f) => {
                    let _ = writeln!(f, "{}\n{}", std::process::id(), crate::time::now_ms());
                    return Ok(Self { path, beat: None });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    if is_stale_lock(&path) {
                        let _ = fs::remove_file(&path);
                        continue;
                    }
                    if start.elapsed() >= timeout {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            format!("timed out waiting for lock {}", path.display()),
                        ));
                    }
                    let remaining = timeout.saturating_sub(start.elapsed());
                    std::thread::sleep(Duration::from_millis(backoff).min(remaining));
                    backoff = (backoff * 2).min(100);
                }
                // Windows: a lock file another holder just removed stays
                // "delete pending" while any handle is open (a stale check
                // reading it), and creating it then is "access denied".
                // Wait for it like a held lock; a real denial still ends.
                Err(e)
                    if cfg!(windows)
                        && e.kind() == io::ErrorKind::PermissionDenied
                        && start.elapsed() < timeout =>
                {
                    let remaining = timeout.saturating_sub(start.elapsed());
                    std::thread::sleep(Duration::from_millis(backoff).min(remaining));
                    backoff = (backoff * 2).min(100);
                }
                Err(e) => return Err(e),
            }
        }
    }
}

impl DirLock {
    /// For a lock held longer than [`LOCK_STALE_AFTER`] (a sync over the
    /// network): touches the lock file every few seconds while held, so
    /// another process never takes a live holder's lock for a stale one.
    #[must_use]
    pub fn keep_fresh(mut self) -> Self {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (flag, path) = (stop.clone(), self.path.clone());
        std::thread::spawn(move || {
            let mut slept = Duration::ZERO;
            while !flag.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(250));
                slept += Duration::from_millis(250);
                if slept >= LOCK_STALE_AFTER / 4 {
                    slept = Duration::ZERO;
                    if let Ok(f) = OpenOptions::new().write(true).open(&path) {
                        let _ = f.set_modified(SystemTime::now());
                    }
                }
            }
        });
        self.beat = Some(stop);
        self
    }
}

impl Drop for DirLock {
    fn drop(&mut self) {
        if let Some(b) = &self.beat {
            b.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let _ = fs::remove_file(&self.path);
    }
}

fn is_stale_lock(path: &Path) -> bool {
    if let Ok(text) = fs::read_to_string(path)
        && let Some(pid_line) = text.lines().next()
        && let Ok(pid) = pid_line.trim().parse::<u32>()
        && !process_alive(pid)
    {
        return true;
    }
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age >= LOCK_STALE_AFTER)
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    // SAFETY: kill with signal 0 only checks whether the process exists.
    let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
    if rc == 0 {
        return true;
    }
    io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

#[cfg(not(unix))]
fn process_alive(_pid: u32) -> bool {
    true
}

/// One app's config folder under an explicit `root`, copying `legacy` files once
/// if `root/app` does not exist yet.
#[must_use]
pub fn app_config_dir_in(root: &Path, app: &str, legacy: &[&str]) -> PathBuf {
    let _ = copy_legacy(root, app, legacy);
    root.join(app)
}

/// One app's config folder under the root, e.g. `~/.config/glasslet/calc`.
/// Glasslet 0.2 kept the calculator's files in the root itself: name them
/// in `legacy`, and the first time the app's folder is missing they are
/// copied into it (see [`copy_legacy`]).
#[must_use]
pub fn app_config_dir(app: &str, legacy: &[&str]) -> Option<PathBuf> {
    let root = config_root()?;
    Some(app_config_dir_in(&root, app, legacy))
}

/// Copy (never move) the `legacy` files found in `root` into `root/app`,
/// unless that folder already exists. The originals stay, so an older
/// Glasslet still finds them. The copy is made in a side folder and renamed
/// into place, so an interrupted copy is redone next time instead of
/// leaving half the files. Returns how many files were copied.
///
/// # Errors
///
/// When a folder cannot be created or a file cannot be copied.
pub fn copy_legacy(root: &Path, app: &str, legacy: &[&str]) -> io::Result<usize> {
    let dir = root.join(app);
    if dir.exists() {
        return Ok(0);
    }
    let found: Vec<&str> = legacy
        .iter()
        .copied()
        .filter(|f| root.join(f).is_file())
        .collect();
    if found.is_empty() {
        return Ok(0);
    }
    let side = root.join(format!(".{app}.copying"));
    if side.exists() {
        fs::remove_dir_all(&side)?;
    }
    fs::create_dir_all(&side)?;
    for f in &found {
        fs::copy(root.join(f), side.join(f))?;
    }
    fs::rename(&side, &dir)?;
    Ok(found.len())
}

#[cfg(test)]
mod tests {
    use super::{DirLock, copy_legacy, write_atomic};
    use crate::scratch::Scratch;
    use std::fs::{create_dir_all, read_dir, read_to_string, write};

    #[test]
    fn legacy_files_are_copied_once_and_kept() {
        let root = Scratch::new("copy");
        let files = ["settings.json", "rates.json"];
        assert_eq!(copy_legacy(&root, "calc", &files).unwrap(), 0);
        assert!(!root.join("calc").exists(), "nothing to copy");
        write(root.join("settings.json"), "old").unwrap();
        write(root.join("other.txt"), "x").unwrap();
        // What an interrupted copy left is not taken.
        create_dir_all(root.join(".calc.copying")).unwrap();
        write(root.join(".calc.copying/stale"), "?").unwrap();
        assert_eq!(copy_legacy(&root, "calc", &files).unwrap(), 1);
        let new = root.join("calc/settings.json");
        assert_eq!(read_to_string(&new).unwrap(), "old");
        assert_eq!(read_dir(root.join("calc")).unwrap().count(), 1);
        assert!(root.join("settings.json").is_file(), "the original stays");
        assert!(!root.join(".calc.copying").exists());
        // Once the folder exists, nothing is copied again (newer files win).
        write(&new, "new").unwrap();
        assert_eq!(copy_legacy(&root, "calc", &files).unwrap(), 0);
        assert_eq!(read_to_string(&new).unwrap(), "new");
    }

    #[test]
    fn dir_lock_is_freed_and_taken_from_a_dead_process() {
        let root = Scratch::new("lock");
        let lock = root.join(".lock");
        let held = DirLock::acquire(&root).unwrap();
        assert!(lock.is_file());
        drop(held);
        assert!(!lock.exists());
        if cfg!(unix) {
            write(&lock, "99999999\n0\n").unwrap();
            assert!(DirLock::acquire(&root).is_ok());
        }
    }

    #[test]
    fn write_atomic_writers_at_once_leave_one_whole_file() {
        let root = Scratch::new("atomic");
        let p = root.join("sub/data.json");
        write_atomic(&p, "old").unwrap();
        let texts: Vec<String> = (0..8).map(|i| format!("{i}").repeat(4096)).collect();
        std::thread::scope(|sc| {
            for t in &texts {
                let p = &p;
                sc.spawn(move || write_atomic(p, t).unwrap());
            }
        });
        assert!(texts.contains(&read_to_string(&p).unwrap()));
        assert_eq!(read_dir(root.join("sub")).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn write_atomic_new_files_are_private_and_modes_stay() {
        use std::os::unix::fs::PermissionsExt;
        let root = Scratch::new("atomic-mode");
        let p = root.join("memo.md");
        let mode = || p.metadata().unwrap().permissions().mode() & 0o777;
        write_atomic(&p, "a").unwrap();
        assert_eq!(mode(), 0o600);
        // A mode the user set stays when the file is written again.
        std::fs::set_permissions(&p, PermissionsExt::from_mode(0o640)).unwrap();
        write_atomic(&p, "b").unwrap();
        assert_eq!(mode(), 0o640);
        assert_eq!(read_to_string(&p).unwrap(), "b");
    }
}
