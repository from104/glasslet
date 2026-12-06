//! What differs between the desktop and Android, in one place: the window
//! calls (on a phone, glasslet-mobile-shell answers them for one
//! full-screen window), light or dark, links, and the reminders the phone
//! posts itself. The Android build (mobile/todo) compiles main.rs too
//! (docs/MOBILE-BUILD.md, docs/MOBILE-TODO.md).

#[cfg(not(target_os = "android"))]
pub use glasslet_shell::{drag, look, native, open_url, window};

#[cfg(target_os = "android")]
pub use glasslet_mobile_shell::desktop::{drag, window};
#[cfg(target_os = "android")]
pub use glasslet_mobile_shell::look;

/// A phone build: one full screen, touch first, no tray or window places.
pub const MOBILE: bool = cfg!(target_os = "android");

#[cfg(target_os = "android")]
pub fn open_url(url: &str) {
    glasslet_mobile_shell::java::open_url(url);
}

/// The phone's window calls, plus the full-screen state Todo keeps on the
/// desktop: a phone app is always full screen, so there is nothing to track.
#[cfg(target_os = "android")]
pub mod native {
    pub use glasslet_mobile_shell::desktop::native::*;
    pub use glasslet_shell::fullscreen::{Geometry, on_off};

    #[derive(Default)]
    pub struct Fullscreen;

    impl Fullscreen {
        pub fn seed(&self, _g: Geometry) {}
        pub fn set(&self, _w: &slint::Window, _on: bool) {}
        pub fn normal_geometry(&self, w: &slint::Window) -> Geometry {
            let s = w.size().to_logical(w.scale_factor());
            ((s.width as u32, s.height as u32), None)
        }
        pub fn sync(&self, _w: &slint::Window) -> Option<bool> {
            None
        }
    }
}
