//! Glasslet Clock's core: alarms and when they ring, timers, stopwatches,
//! saved formats, input parsing. No UI; the app and `glasslet-cli clock`
//! share it (CLOCK-DESIGN §11). The current time is always passed in, so
//! every rule is testable.

pub mod alarm;
pub mod cities;
pub mod fmt;
pub mod i18n;
pub mod parse;
pub mod schedule;
pub mod settings;
pub mod store;
pub mod timers;
pub mod zone;

pub use glasslet_cal_core as cal;

/// Commands for a running Clock, left in its inbox (CLOCK-DESIGN §2):
/// one JSON object per file, `{"v":1,"cmd":…}`.
pub mod cmd {
    use serde_json::{Value, json};

    #[must_use]
    pub fn show(tab: &str) -> String {
        json!({"v": 1, "cmd": "show", "tab": tab}).to_string()
    }
    /// The alarms file changed outside (the CLI): read it again.
    #[must_use]
    pub fn reload() -> String {
        json!({"v": 1, "cmd": "reload"}).to_string()
    }
    #[must_use]
    pub fn timer_start(
        dur_ms: i64,
        label: &str,
        repeat: bool,
        link: Option<(&str, &str)>,
    ) -> String {
        let mut v = json!({"v": 1, "cmd": "timer.start", "dur_ms": dur_ms, "label": label, "repeat": repeat});
        if let Some((app, id)) = link {
            v["link"] = json!({"app": app, "id": id});
        }
        v.to_string()
    }
    /// `timer.pause|resume|stop|reset|rm`, `sw.lap|stop|resume|reset|rm`: one
    /// action on one id. A stopped timer stays, at its full length.
    #[must_use]
    pub fn on(cmd: &str, id: &str) -> String {
        json!({"v": 1, "cmd": cmd, "id": id}).to_string()
    }
    #[must_use]
    pub fn timer_add(id: &str, ms: i64) -> String {
        json!({"v": 1, "cmd": "timer.add", "id": id, "ms": ms}).to_string()
    }
    #[must_use]
    pub fn sw_start(label: &str) -> String {
        json!({"v": 1, "cmd": "sw.start", "label": label}).to_string()
    }
    #[must_use]
    pub fn quiet(until: Option<i64>) -> String {
        json!({"v": 1, "cmd": "quiet", "until": until}).to_string()
    }

    /// A command read back: its name and the whole object.
    #[must_use]
    pub fn parse(text: &str) -> Option<(String, Value)> {
        let v: Value = serde_json::from_str(text).ok()?;
        let c = v.get("cmd")?.as_str()?.to_string();
        Some((c, v))
    }
}
