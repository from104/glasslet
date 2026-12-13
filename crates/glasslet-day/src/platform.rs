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

/// The phone's layout now (DayWindow `mobile`): an Android window narrower
/// than 600 dp. A tablet, an open foldable or a wide split window shows the
/// desktop's layout, still touch first (MOBILE is true there too). It
/// follows the window as it folds, turns or splits; never on a desktop.
#[cfg(target_os = "android")]
static PHONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn phone() -> bool {
    #[cfg(target_os = "android")]
    return PHONE.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(target_os = "android"))]
    false
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn set_phone(on: bool) {
    #[cfg(target_os = "android")]
    PHONE.store(on, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(target_os = "android"))]
    let _ = on;
}

#[cfg(target_os = "android")]
pub fn open_url(url: &str) {
    glasslet_mobile_shell::java::open_url(url);
}

/// The phone's window calls, plus the full-screen state Day keeps on the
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

/// The phone's reminders (MOBILE-DESIGN §4.2, §6.2): Day posts its own
/// notifications there, as Clock rings them on a desktop.
///
/// The reminders after `after`, soonest first, at most `max`: Clock's items
/// (`uid[@rid]#offset`, `open` names the occurrence), but with the next few
/// occurrences of a repeating event, as the phone rings them while Day is
/// closed (`glasslet_day_core::reminders::upcoming`).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn next_reminders(
    store: &glasslet_day_core::store::Store,
    after: i64,
    max: usize,
) -> Vec<glasslet_shell::reminders::Item> {
    glasslet_day_core::reminders::upcoming(store, after, 8, max)
}

/// The last hand-over of reminders: (file time, when, next due).
type Seen = (Option<std::time::SystemTime>, i64, Option<i64>);

/// Whether the phone's list must be built again: never built, a forced
/// look (a write, a time-zone change, the app leaving), Day's reminders file
/// changed, the soonest reminder handed over is due (the next occurrence
/// must follow it), or an hour passed.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn reminders_stale(
    seen: Option<Seen>,
    stamp: Option<std::time::SystemTime>,
    now: i64,
    force: bool,
) -> bool {
    let Some((s, at, due)) = seen else {
        return true;
    };
    force || s != stamp || now - at >= 3_600_000 || due.is_some_and(|d| now >= d)
}

/// Hands the reminders to the phone's alarm layer
/// (`glasslet_mobile_shell::reminders`, group "day") when [`reminders_stale`]
/// says so. Call it after the store was reloaded. A desktop does nothing
/// here: Clock reads `reminders/day.json` itself.
#[cfg_attr(not(target_os = "android"), allow(unused_variables))]
pub fn reminders_beat(store: &glasslet_day_core::store::Store, now: i64, force: bool) {
    #[cfg(target_os = "android")]
    {
        use glasslet_mobile_shell::reminders::{GRACE_MS, MAX, Reminder, schedule};
        use std::sync::Mutex;
        // Per process; a new activity (re-entry) hands them over again, which is harmless.
        static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
        let file = glasslet_shell::reminders::file(&store.roots().reminders, "day");
        let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if !reminders_stale(*seen, stamp, now, force) {
            return;
        }
        // Just-due ones stay a while, so a late alarm still finds its text.
        let list: Vec<Reminder> = next_reminders(store, now - GRACE_MS, MAX)
            .into_iter()
            .filter_map(|it| {
                let at_ms = it.at_ms()?;
                let payload = it.open.as_ref().map(|o| o.id.clone()).unwrap_or_default();
                Some(Reminder {
                    id: it.id,
                    at_ms,
                    title: it.title,
                    body: it.note,
                    payload,
                })
            })
            .collect();
        let due = list.iter().map(|r| r.at_ms).filter(|at| *at > now).min();
        // Not handed over: the next beat tries again.
        if schedule("day", crate::i18n::t("Event reminders"), &list, None) {
            *seen = Some((stamp, now, due));
        }
    }
}

/// Taps on Day's reminders since the last look: the occurrence ids to open.
pub fn reminder_taps() -> Vec<String> {
    #[cfg(target_os = "android")]
    {
        glasslet_mobile_shell::reminders::take_events("day")
            .into_iter()
            .filter(|e| e.kind == "open" && !e.payload.is_empty())
            .map(|e| e.payload)
            .collect()
    }
    #[cfg(not(target_os = "android"))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::reminders_stale;

    #[test]
    fn the_phone_list_is_built_again_when_its_soonest_is_due() {
        let t = std::time::SystemTime::UNIX_EPOCH;
        assert!(reminders_stale(None, None, 0, false), "never built");
        let seen = Some((Some(t), 1_000, Some(5_000)));
        assert!(!reminders_stale(seen, Some(t), 4_999, false));
        assert!(
            reminders_stale(seen, Some(t), 5_000, false),
            "the soonest is due"
        );
        assert!(
            reminders_stale(seen, None, 2_000, false),
            "the file changed"
        );
        assert!(reminders_stale(seen, Some(t), 2_000, true), "forced");
        assert!(
            reminders_stale(
                Some((Some(t), 1_000, None)),
                Some(t),
                1_000 + 3_600_000,
                false
            ),
            "an hour"
        );
    }
}
