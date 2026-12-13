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
    pub use glasslet_shell::fullscreen::{Big, Geometry, on_off};

    #[derive(Default)]
    pub struct Fullscreen;

    impl Fullscreen {
        pub fn seed(&self, _g: Geometry) {}
        pub fn kind(&self) -> Big {
            Big::Full
        }
        pub fn choose(&self, _kind: Big) {}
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

/// Phone: the next reminders go to Android, which posts them while the app
/// is closed (MOBILE-DESIGN §4.2; on a desktop Clock rings them from
/// `reminders/todo.json`). Cheap to call often: an unchanged list is not
/// sent again.
#[cfg_attr(not(target_os = "android"), allow(unused_variables))]
pub fn post_reminders(store: &glasslet_todo_core::Store, now: i64) {
    #[cfg(target_os = "android")]
    {
        use glasslet_mobile_shell::reminders::{Action, GRACE_MS, MAX, Reminder, schedule};
        // Just-due ones stay a while: an alarm Android delays must still
        // find its text, and is not taken back (agy Todo #1).
        let after = now - GRACE_MS;
        let list: Vec<Reminder> = glasslet_todo_core::reminders::items(store, after, &[])
            .into_iter()
            .filter_map(|it| {
                let at = it.at_ms().filter(|at| *at > after)?;
                Some(Reminder {
                    id: it.id,
                    at_ms: at,
                    title: it.title,
                    body: it.note,
                    payload: it.open.map(|o| o.id).unwrap_or_default(),
                })
            })
            .take(MAX)
            .collect();
        let done = Action {
            id: "done".into(),
            label: crate::i18n::t("Done").into(),
        };
        schedule("todo", crate::i18n::t("Task reminders"), &list, Some(&done));
    }
}

/// Phone: taps ("open") and Done presses ("done") on reminder notices since
/// the last call, with the task occurrence (`<id>@<due>`). None on a desktop.
pub fn reminder_events() -> Vec<(String, String)> {
    #[cfg(target_os = "android")]
    {
        glasslet_mobile_shell::reminders::take_events("todo")
            .into_iter()
            .map(|e| (e.kind, e.payload))
            .collect()
    }
    #[cfg(not(target_os = "android"))]
    {
        Vec::new()
    }
}
