//! Shared Android plumbing for the Glasslet apps.
//!
//! Call [`init`] first in `android_main`, before Slint starts: it keeps the
//! activity for the Java calls and points the Suite's config folder at the
//! app's private files (`GLASSLET_CONFIG_DIR`, read by glasslet-shell).
pub mod hangul_font;
pub mod desktop;
pub mod java;
pub mod look;

use slint::android::AndroidApp;
use std::sync::RwLock;

// Replaced on every `init`: Back ends the activity but keeps the process,
// and `android_main` runs again with a new activity.
static APP: RwLock<Option<AndroidApp>> = RwLock::new(None);

pub fn init(app: &AndroidApp) {
    *APP.write().unwrap_or_else(|e| e.into_inner()) = Some(app.clone());
    // Before any thread starts, so setting the variables is sound.
    if let Some(dir) = app.internal_data_path() {
        unsafe {
            std::env::set_var("GLASSLET_CONFIG_DIR", &dir);
            // Data and state (Memo's notes, locks) in the same private folder.
            std::env::set_var("HOME", &dir);
            std::env::set_var("XDG_DATA_HOME", &dir);
            std::env::set_var("XDG_STATE_HOME", &dir);
        }
    }
    // The phone's language where the apps look for it on Linux ("system").
    if let Some(lang) = app.config().language() {
        let country = app.config().country().unwrap_or_default();
        unsafe { std::env::set_var("LANG", format!("{lang}_{country}.UTF-8")) };
    }
}

pub fn app() -> Option<AndroidApp> {
    APP.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The app's language from the system ("ko", "en", …).
pub fn language() -> Option<String> {
    app()?.config().language()
}

/// The phone is in its dark theme (None before `init`). Asks Java: the
/// native configuration android-activity keeps does not follow a theme
/// change while the app runs.
pub fn system_dark() -> Option<bool> {
    java::is_night()
}
