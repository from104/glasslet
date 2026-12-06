//! What differs between the desktop and Android, in one place: the window
//! calls (on a phone, glasslet-mobile-shell answers them for one
//! full-screen window), light or dark, links, and the reminders the phone
//! posts itself. The Android build (mobile/day) compiles main.rs too
//! (docs/MOBILE-BUILD.md, docs/MOBILE-DAY.md).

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

/// The phone's window calls, plus the full-screen state Day keeps on the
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

/// The phone's reminders (MOBILE-DESIGN §4.2, §6.2): Day posts its own
/// notifications there, as Clock rings them on a desktop.
///
/// HOOK: the next reminders Day wants on the phone, soonest first, at most
/// `max`: the same items the desktop hands to Clock in `reminders/day.json`
/// (`glasslet_day_core::reminders::items`; `at` is RFC 3339, `id` is
/// `uid[@rid]#offset`, `open` names the event). The shared Android reminder
/// layer (mobile/shared, being built for Todo) is not in yet: [`schedule`]
/// does nothing with them until it is. It is called where the reminders can
/// change: at the start, after Day writes, and on the beat when the store
/// changed outside.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn next_reminders(store: &glasslet_day_core::store::Store, now: i64, max: usize) -> Vec<glasslet_shell::reminders::Item> {
    let mut v: Vec<glasslet_shell::reminders::Item> = glasslet_day_core::reminders::items(store, now, &[]).into_iter().filter(|i| i.at_ms().is_some_and(|at| at > now)).collect();
    v.truncate(max);
    v
}

/// Hands the next reminders to the phone (see [`next_reminders`]) when
/// Day's reminders file changed since the last look: every write updates it
/// (`glasslet_day_core::reminders::sync_locked`), so the beat finds out
/// cheaply. A desktop does nothing here: Clock reads that file itself.
#[cfg_attr(not(target_os = "android"), allow(unused_variables))]
pub fn reminders_beat(store: &glasslet_day_core::store::Store, now: i64) {
    #[cfg(target_os = "android")]
    {
        use std::sync::Mutex;
        // Per process; a new activity (re-entry) posts them again, which is harmless.
        static SEEN: Mutex<Option<(Option<std::time::SystemTime>, i64)>> = Mutex::new(None);
        let file = glasslet_shell::reminders::file(&store.roots().reminders, "day");
        let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        // Also once an hour: a reminder that passed makes room for the next one.
        if let Some((s, at)) = *seen
            && s == stamp
            && now - at < 3_600_000
        {
            return;
        }
        *seen = Some((stamp, now));
        let next = next_reminders(store, now, 20);
        // TODO(reminders): hand `next` to the shared layer once mobile/shared has it.
        log::info!("day: {} reminders to post (not connected yet)", next.len());
    }
}
