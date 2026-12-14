//! What differs between the desktop and Android, in one place: the window
//! calls (on a phone, glasslet-mobile-shell answers them for one
//! full-screen window), light or dark, and links. The Android build
//! (mobile/memo) compiles main.rs too (MOBILE-DESIGN §3).

#[cfg(not(target_os = "android"))]
pub use glasslet_shell::{drag, look, native, open_url, window};

#[cfg(target_os = "android")]
pub use glasslet_mobile_shell::desktop::{drag, window};

/// The phone's window calls, plus the maximize state a board keeps on the
/// desktop: a phone's window fills the screen, so there is nothing to track.
#[cfg(target_os = "android")]
pub mod native {
    pub use glasslet_mobile_shell::desktop::native::*;
    pub use glasslet_shell::fullscreen::{Big, Geometry};

    #[derive(Default)]
    pub struct Fullscreen;

    impl Fullscreen {
        pub fn choose(&self, _kind: Big) {}
        pub fn set(&self, _w: &slint::Window, _on: bool) {}
        pub fn normal_geometry(&self, w: &slint::Window) -> Geometry {
            super::window::geometry(w)
        }
        pub fn sync(&self, _w: &slint::Window) -> Option<bool> {
            None
        }
    }
}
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
/// "stored", "forget", "open", "take". None: the call failed or there is no
/// phone.
#[cfg(target_os = "android")]
pub fn bio(cmd: &str, arg: &str) -> Option<String> {
    glasslet_mobile_shell::java::bio(cmd, arg)
}

#[cfg(not(target_os = "android"))]
pub fn bio(_cmd: &str, _arg: &str) -> Option<String> {
    None
}

/// Keep the open keys behind the phone's lock; false: not started.
#[cfg(target_os = "android")]
pub fn bio_save(keys: &[u8], title: &str) -> bool {
    glasslet_mobile_shell::java::bio_save(keys, title)
}

#[cfg(not(target_os = "android"))]
pub fn bio_save(_keys: &[u8], _title: &str) -> bool {
    false
}

/// The keys the phone's lock opened, once.
#[cfg(target_os = "android")]
pub fn bio_keys() -> Option<glasslet_memo_core::lock::Zeroizing<Vec<u8>>> {
    glasslet_mobile_shell::java::bio_keys()
}

#[cfg(not(target_os = "android"))]
pub fn bio_keys() -> Option<glasslet_memo_core::lock::Zeroizing<Vec<u8>>> {
    None
}
