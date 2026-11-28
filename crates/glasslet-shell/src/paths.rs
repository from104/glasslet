//! Config folders and saving.

use std::path::{Path, PathBuf};

/// `$GLASSLET_CONFIG_DIR`, else the platform config folder + `glasslet`.
pub fn config_dir() -> Option<PathBuf> {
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
