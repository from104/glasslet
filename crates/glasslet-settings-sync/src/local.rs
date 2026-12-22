//! An app's own settings file as the running app sees it
//! (SUITE-SYNC-DESIGN §6): changes another program made (the sync, the CLI)
//! are noticed, and a save never undoes them: when the file changed since
//! the app last read or wrote it, the app's changes go on top (three ways,
//! key by key). Saves take the app's short write lock, as the sync does
//! while it writes the file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use glasslet_shell::{later, paths};
use serde_json::Value;

/// One app's `settings.json` in its config folder.
#[derive(Debug, Default)]
pub struct SettingsFile {
    path: PathBuf,
    disk: Arc<Mutex<Disk>>,
}

/// The file as last read or written here.
#[derive(Debug, Default)]
struct Disk {
    seen: Option<SystemTime>,
    /// What the app's settings were then (the base of a save's merge).
    base: String,
    /// A save took outside changes in: [`SettingsFile::changed`] says so.
    pending: bool,
}

fn lock(disk: &Mutex<Disk>) -> MutexGuard<'_, Disk> {
    disk.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SettingsFile {
    /// `dir`: the app's config folder (`<config>/day`); the file is as it is now.
    #[must_use]
    pub fn new(dir: &Path) -> SettingsFile {
        let path = dir.join("settings.json");
        let disk = Disk {
            seen: paths::mtime(&path),
            base: std::fs::read_to_string(&path).unwrap_or_default(),
            pending: false,
        };
        SettingsFile {
            path,
            disk: Arc::new(Mutex::new(disk)),
        }
    }

    /// The file's text when another program changed it since (or a save
    /// took changes in): the app reads its settings from it again. Not while
    /// a save of the app's own is on its way.
    pub fn changed(&mut self) -> Option<String> {
        if later::busy(&self.path) {
            return None;
        }
        let mut d = lock(&self.disk);
        let m = paths::mtime(&self.path);
        if m == d.seen && !std::mem::take(&mut d.pending) {
            return None;
        }
        d.seen = m;
        let text = std::fs::read_to_string(&self.path).ok()?;
        d.base.clone_from(&text);
        Some(text)
    }

    /// Saves `mine` (the app's whole settings as text) on the writing thread
    /// ([`later`]), with outside changes kept when there were any.
    pub fn save(&mut self, mine: String) {
        let (path, disk) = (self.path.clone(), Arc::clone(&self.disk));
        later::run(&self.path, move || {
            if let Err(e) = write(&path, &disk, &mine) {
                log::error!("cannot save settings: {e}");
            }
        });
    }
}

fn write(path: &Path, disk: &Mutex<Disk>, mine: &str) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(path);
    std::fs::create_dir_all(dir)?;
    let _lock = paths::DirLock::try_acquire_for(dir, Duration::from_secs(1))
        .ok()
        .flatten();
    let mut d = lock(disk);
    let text = if (d.pending || paths::mtime(path) != d.seen)
        && let Ok(there) = std::fs::read_to_string(path)
        && there != d.base
    {
        merge_text(&d.base, mine, &there)
    } else {
        mine.to_string()
    };
    paths::write_atomic(path, &text)?;
    d.seen = paths::mtime(path);
    // The app has not read the outside changes yet: its next save is still
    // made from `mine`, so that stays the base until `changed` tells it.
    d.pending = text != mine;
    d.base = mine.to_string();
    Ok(())
}

/// `here` (this app's settings) over `there` (the file another program
/// wrote), key by key against `base` (the file this app last saw). Text
/// that is not a JSON object: `here`.
#[must_use]
pub fn merge_text(base: &str, here: &str, there: &str) -> String {
    let parse = |t: &str| {
        serde_json::from_str::<Value>(t)
            .ok()
            .filter(Value::is_object)
    };
    let (Some(h), Some(t)) = (parse(here), parse(there)) else {
        return here.to_string();
    };
    let b = parse(base);
    let m = crate::merge::merge(b.as_ref(), &h, &t);
    serde_json::to_string_pretty(&m).unwrap_or_else(|_| here.to_string()) + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_save_keeps_what_another_program_changed() {
        let base = json!({"lang": "ko", "tint": "forest", "alpha": 0.9}).to_string();
        let here = json!({"lang": "ko", "tint": "azalea", "alpha": 0.9}).to_string();
        let there = json!({"lang": "en", "tint": "forest", "alpha": 0.9}).to_string();
        let m: Value = serde_json::from_str(&merge_text(&base, &here, &there)).unwrap();
        assert_eq!(m, json!({"lang": "en", "tint": "azalea", "alpha": 0.9}));
    }

    #[test]
    fn the_file_round_trips_outside_changes() {
        let dir = std::env::temp_dir().join(format!("glasslet-local-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("settings.json"),
            r#"{"lang":"ko","tint":"forest"}"#,
        )
        .unwrap();
        let mut f = SettingsFile::new(&dir);
        assert_eq!(f.changed(), None);
        // The sync writes the language (a later time on the file).
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(
            dir.join("settings.json"),
            r#"{"lang":"en","tint":"forest"}"#,
        )
        .unwrap();
        let _ = filetime_bump(&dir.join("settings.json"));
        // The app saves its tint before it noticed.
        f.save(r#"{"lang":"ko","tint":"ocean"}"#.into());
        later::flush();
        // And once more, still before.
        f.save(r#"{"lang":"ko","tint":"azalea"}"#.into());
        later::flush();
        let out = std::fs::read_to_string(dir.join("settings.json")).unwrap();
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v, json!({"lang": "en", "tint": "azalea"}));
        assert_eq!(
            f.changed().as_deref(),
            Some(out.as_str()),
            "the app reads it again"
        );
        assert_eq!(f.changed(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Some file systems keep whole seconds: move the time on for sure.
    fn filetime_bump(p: &Path) -> std::io::Result<()> {
        let f = std::fs::File::options().write(true).open(p)?;
        f.set_modified(SystemTime::now() + Duration::from_secs(2))
    }
}
