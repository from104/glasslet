//! Shared Android plumbing for the Glasslet apps.
//!
//! Call [`init`] first in `android_main`, before Slint starts: it keeps the
//! activity for the Java calls and points the Suite's config folder at the
//! app's private files (`GLASSLET_CONFIG_DIR`, read by glasslet-shell).
pub mod desktop;
pub mod fold;
pub mod hangul_font;
pub mod java;
pub mod look;
pub mod reminders;

// For its `tzdb-concatenated` feature (Cargo.toml).
use jiff as _;
use slint::android::AndroidApp;
use std::sync::RwLock;

// The environment is set once per process (`init`).
static ENV: std::sync::Once = std::sync::Once::new();

// Replaced on every `init`: Back ends the activity but keeps the process,
// and `android_main` runs again with a new activity.
static APP: RwLock<Option<AndroidApp>> = RwLock::new(None);

/// Phone text size against the desktop's.
pub const TEXT_SCALE: f32 = 1.3;

/// The text scale `init` set: `TEXT_SCALE` times the phone's font size.
#[must_use]
pub fn text_scale() -> f32 {
    i_slint_core::window::glasslet_text_scale()
}

/// Text in `family` keeps the desktop's size (Calc's LCD digits, placed by
/// their font metrics).
pub fn keep_font_size(family: &'static str) {
    i_slint_core::window::glasslet_keep_family(family);
}

pub fn init(app: &AndroidApp) {
    *APP.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(app.clone());
    // 기현님 (A35): the desktop sizes read small on a phone; text 1.3×,
    // the layout as it is (vendor/slint-android patch). The phone's own font
    // size multiplies it (read when the app starts; 0.85 to 2.0 on Android 14).
    let fs = java::font_scale()
        .filter(|f| f.is_finite())
        .unwrap_or(1.0)
        .clamp(0.85, 2.0);
    i_slint_core::window::glasslet_set_text_scale(TEXT_SCALE * fs);
    // The environment once per process, on the first run: a later run (Back
    // keeps the process) may have threads of the last one still reading it.
    ENV.call_once(|| {
        // SAFETY: the first android_main, before this app starts any thread.
        // Java's threads do not read these variables.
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
    });
}

/// Call when `android_main` ends: the activity is gone, and Java calls made
/// after that (a late thread) must find none rather than a deleted reference.
pub fn finish() {
    *APP.write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    // A new activity hands its reminders over again (agy Todo #2c).
    reminders::forget();
}

/// `f` runs when the app leaves the screen (Home, another app, the lock):
/// the process may then be killed without warning, so save there.
/// Afterwards the reminders are handed over again on the next look: the
/// user may change the exact-alarm permission while the app is away.
pub fn on_leave(f: impl Fn() + 'static) {
    i_slint_core::window::glasslet_on_deactivated(move || {
        f();
        glasslet_shell::later::flush();
        reminders::forget();
    });
}

pub fn app() -> Option<AndroidApp> {
    APP.read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// The app's language from the system ("ko", "en", …).
#[must_use]
pub fn language() -> Option<String> {
    app()?.config().language()
}

/// The phone is in its dark theme (None before `init`). Asks Java: the
/// native configuration android-activity keeps does not follow a theme
/// change while the app runs.
#[must_use]
pub fn system_dark() -> Option<bool> {
    java::is_night()
}
