//! An app's own settings file as the running app sees it
//! (SUITE-SYNC-DESIGN §6): changes another program made (the sync, the CLI)
//! are noticed, and a save never undoes them: when the file changed since
//! the app last read or wrote it, the app's changes go on top (three ways,
//! key by key). Saves take the app's short write lock, as the sync does
//! while it writes the file.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;

/// One app's `settings.json` in its config folder.
#[derive(Debug, Default)]
pub struct SettingsFile {
    dir: PathBuf,
    /// Its time when last read or written here.
    seen: Option<SystemTime>,
    /// Its text then (the base of a save's merge).
    base: String,
    /// A save took outside changes in: [`SettingsFile::changed`] says so.
    pending: bool,
}

impl SettingsFile {
    /// `dir`: the app's config folder (`<config>/day`); the file is as it is now.
    #[must_use]
    pub fn new(dir: &Path) -> SettingsFile {
        let mut f = SettingsFile {
            dir: dir.to_path_buf(),
            ..SettingsFile::default()
        };
        f.seen = glasslet_shell::paths::mtime(&f.path());
        f.base = std::fs::read_to_string(f.path()).unwrap_or_default();
        f
    }

    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }

    /// The file's text when another program changed it since (or a save
    /// took changes in): the app reads its settings from it again.
    pub fn changed(&mut self) -> Option<String> {
        let m = glasslet_shell::paths::mtime(&self.path());
        if m == self.seen && !std::mem::take(&mut self.pending) {
            return None;
        }
        self.seen = m;
        let text = std::fs::read_to_string(self.path()).ok()?;
        self.base.clone_from(&text);
        Some(text)
    }

    /// Saves `mine` (the app's whole settings as text). Returns what was
    /// written: `mine` with outside changes kept when there were any.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created or a file cannot be read or written.
    pub fn save(&mut self, mine: &str) -> std::io::Result<String> {
        std::fs::create_dir_all(&self.dir)?;
        let _lock =
            glasslet_shell::paths::DirLock::try_acquire_for(&self.dir, Duration::from_secs(1))
                .ok()
                .flatten();
        let now = glasslet_shell::paths::mtime(&self.path());
        let text = if now != self.seen
            && let Ok(disk) = std::fs::read_to_string(self.path())
            && disk != self.base
        {
            merge_text(&self.base, mine, &disk)
        } else {
            mine.to_string()
        };
        glasslet_shell::paths::write_atomic(&self.path(), &text)?;
        self.seen = glasslet_shell::paths::mtime(&self.path());
        self.base.clone_from(&text);
        if text != mine {
            self.pending = true;
        }
        Ok(text)
    }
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
        let out = f.save(r#"{"lang":"ko","tint":"azalea"}"#).unwrap();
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
