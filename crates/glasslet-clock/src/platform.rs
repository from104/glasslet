//! What differs between the desktop and Android, in one place: the window
//! calls and desktop notifications (on a phone, glasslet-mobile-shell
//! answers them for one full-screen window), light or dark, and links. The
//! Android build (mobile/clock) compiles main.rs too (docs/MOBILE-BUILD.md).

#[cfg(not(target_os = "android"))]
pub use glasslet_shell::{desktop, drag, look, native, open_url, window};

#[cfg(target_os = "android")]
pub use glasslet_mobile_shell::desktop::{notices as desktop, drag, native, window};
#[cfg(target_os = "android")]
pub use glasslet_mobile_shell::look;

/// A phone build: one screen, no tray, no installer.
pub const MOBILE: bool = cfg!(target_os = "android");

#[cfg(target_os = "android")]
pub fn open_url(url: &str) {
    glasslet_mobile_shell::java::open_url(url);
}
