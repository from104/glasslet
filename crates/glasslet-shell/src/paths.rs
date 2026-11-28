//! Config folders and saving.

use std::path::{Path, PathBuf};

/// The Suite's config root: `$GLASSLET_CONFIG_DIR`, else the platform
/// config folder + `glasslet`. Each app keeps its files in a folder of its
/// own under it (`calc/`, `memo/`, …); see [`app_config_dir`].
pub fn config_root() -> Option<PathBuf> {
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

/// Exports go to Downloads when it exists, else home.
pub fn export_dir() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| ".".into());
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

/// Write via a temporary file and rename, so a crash never leaves half a file.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// One app's config folder under the root, e.g. `~/.config/glasslet/calc`.
/// Glasslet 0.2 kept the calculator's files in the root itself: name them
/// in `legacy`, and the first time the app's folder is missing they are
/// copied into it (see [`copy_legacy`]).
pub fn app_config_dir(app: &str, legacy: &[&str]) -> Option<PathBuf> {
    let root = config_root()?;
    let _ = copy_legacy(&root, app, legacy);
    Some(root.join(app))
}

/// Copy (never move) the `legacy` files found in `root` into `root/app`,
/// unless that folder already exists. The originals stay, so an older
/// Glasslet still finds them. The copy is made in a side folder and renamed
/// into place, so an interrupted copy is redone next time instead of
/// leaving half the files. Returns how many files were copied.
pub fn copy_legacy(root: &Path, app: &str, legacy: &[&str]) -> std::io::Result<usize> {
    let dir = root.join(app);
    if dir.exists() {
        return Ok(0);
    }
    let found: Vec<&str> = legacy.iter().copied().filter(|f| root.join(f).is_file()).collect();
    if found.is_empty() {
        return Ok(0);
    }
    let side = root.join(format!(".{app}.copying"));
    if side.exists() {
        std::fs::remove_dir_all(&side)?;
    }
    std::fs::create_dir_all(&side)?;
    for f in &found {
        std::fs::copy(root.join(f), side.join(f))?;
    }
    std::fs::rename(&side, &dir)?;
    Ok(found.len())
}

#[cfg(test)]
mod tests {
    use super::copy_legacy;

    fn scratch(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("glasslet-shell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn legacy_files_are_copied_once_and_kept() {
        let root = scratch("copy");
        std::fs::write(root.join("settings.json"), "{\"a\":1}").unwrap();
        std::fs::write(root.join("history.csv"), "h").unwrap();
        std::fs::write(root.join("other.txt"), "x").unwrap();
        let files = ["settings.json", "history.csv", "rates.json"];
        assert_eq!(copy_legacy(&root, "calc", &files).unwrap(), 2);
        let calc = root.join("calc");
        assert_eq!(std::fs::read_to_string(calc.join("settings.json")).unwrap(), "{\"a\":1}");
        assert_eq!(std::fs::read_to_string(calc.join("history.csv")).unwrap(), "h");
        assert!(!calc.join("rates.json").exists() && !calc.join("other.txt").exists());
        // The originals stay where they were.
        assert!(root.join("settings.json").is_file() && root.join("history.csv").is_file());
        assert!(!root.join(".calc.copying").exists());
        // Once the folder exists, nothing is copied again (newer files win).
        std::fs::write(calc.join("settings.json"), "new").unwrap();
        assert_eq!(copy_legacy(&root, "calc", &files).unwrap(), 0);
        assert_eq!(std::fs::read_to_string(calc.join("settings.json")).unwrap(), "new");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn nothing_to_copy_makes_no_folder() {
        let root = scratch("empty");
        assert_eq!(copy_legacy(&root, "calc", &["settings.json"]).unwrap(), 0);
        assert!(!root.join("calc").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_interrupted_copy_is_redone() {
        let root = scratch("redo");
        std::fs::write(root.join("settings.json"), "s").unwrap();
        std::fs::create_dir_all(root.join(".calc.copying")).unwrap();
        std::fs::write(root.join(".calc.copying/stale"), "?").unwrap();
        assert_eq!(copy_legacy(&root, "calc", &["settings.json"]).unwrap(), 1);
        assert!(!root.join("calc/stale").exists());
        let _ = std::fs::remove_dir_all(root);
    }
}
