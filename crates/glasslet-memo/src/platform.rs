//! What differs between the desktop and Android, in one place: the window
//! calls (on a phone, glasslet-mobile-shell answers them for one
//! full-screen window), light or dark, and links. The Android build
//! (mobile/memo) compiles main.rs too (MOBILE-DESIGN §3).

#[cfg(not(target_os = "android"))]
pub use glasslet_shell::{drag, look, native, open_url, window};

#[cfg(target_os = "android")]
pub use glasslet_mobile_shell::desktop::{drag, native, window};
#[cfg(target_os = "android")]
pub use glasslet_mobile_shell::look;

/// A phone build: windows take turns on one screen.
pub const MOBILE: bool = cfg!(target_os = "android");

#[cfg(target_os = "android")]
pub fn open_url(url: &str) {
    glasslet_mobile_shell::java::open_url(url);
}

/// The system share sheet with a memo (title, md text); false when it could
/// not be offered. Phones only: a desktop has no share sheet.
#[cfg(target_os = "android")]
pub fn share(name: &str, text: &str) -> bool {
    glasslet_mobile_shell::java::share_text(name, text)
}

#[cfg(not(target_os = "android"))]
pub fn share(_name: &str, _text: &str) -> bool {
    false
}

/// The system share sheet with a memo as a .md file (`file`); phones only.
#[cfg(target_os = "android")]
pub fn share_file(name: &str, file: &str, text: &str) -> bool {
    glasslet_mobile_shell::java::share_file(name, file, text)
}

#[cfg(not(target_os = "android"))]
pub fn share_file(_name: &str, _file: &str, _text: &str) -> bool {
    false
}

/// Screen locks (a phone: screen-offs) since the watch began
/// (MEMO-LOCK-DESIGN §9.4).
#[cfg(target_os = "android")]
pub fn screen_locks() -> u32 {
    glasslet_mobile_shell::java::screen_offs().map_or(0, |n| n.max(0) as u32)
}

#[cfg(not(target_os = "android"))]
pub fn screen_locks() -> u32 {
    glasslet_shell::screen_lock::start();
    glasslet_shell::screen_lock::count()
}

/// The lock opened by the phone's own lock (LockBio.java, §9.5): "available",
/// "stored", "forget", "save", "open", "take". Nothing off a phone.
#[cfg(target_os = "android")]
pub fn bio(cmd: &str, arg: &str) -> String {
    glasslet_mobile_shell::java::bio(cmd, arg)
}

#[cfg(not(target_os = "android"))]
pub fn bio(_cmd: &str, _arg: &str) -> String {
    String::new()
}
