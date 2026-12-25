//! Day's settings on this PC: `<config>/day/settings.json` (DAY-DESIGN §3.6,
//! §14.2). The week's first day, 12/24-hour and the date style are the
//! Suite's shared settings (`shared.json`), not here. Window state is in
//! `<state>/day/window.json`.

use glasslet_num::{to_f32, to_int};
use std::path::Path;

use glasslet_shell::fullscreen::Big;
use serde_json::{Value, json};

/// The grid's hour height range (`-` `=` step 8 px).
pub const HOUR_MIN: i64 = 32;
pub const HOUR_MAX: i64 = 120;

/// What is drawn beside the events ("holidays" and "todos" in the file).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Show {
    pub holidays: bool,
    pub todos: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub lang: String,
    pub motion: bool,
    pub tint: String,
    pub alpha: f32,
    pub on_top: bool,
    /// "month" or "list".
    pub view: String,
    /// The user picked the view. Until then an Android window shows its
    /// layout's own first view (`window::layout_sync`).
    pub view_picked: bool,
    /// Calendar ids not shown.
    pub hidden: Vec<String>,
    /// 0 off, 1 the 1st and 15th, 2 every day.
    pub lunar: i32,
    pub show: Show,
    /// Length of a new timed event, minutes.
    pub minutes: i64,
    /// The time grid's hour height, px (`-` `=`, GCAL-PARITY C.1).
    pub hour_h: i64,
    /// Reminder of a new event ("" none, "-10m"…).
    pub remind: String,
    pub data_dir: String,
    /// The short tips at start (Calc's `showTips`): None before the first
    /// run, when they open once.
    pub show_tips: Option<bool>,
    pub extra: serde_json::Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            lang: String::new(),
            motion: true,
            tint: "azalea".into(),
            alpha: 0.9,
            on_top: false,
            // Phone: Schedule first, like Google Calendar.
            view: if crate::platform::MOBILE {
                "list"
            } else {
                "month"
            }
            .into(),
            view_picked: false,
            hidden: Vec::new(),
            lunar: 1,
            show: Show {
                holidays: true,
                todos: true,
            },
            minutes: 60,
            hour_h: 48,
            remind: String::new(),
            data_dir: String::new(),
            show_tips: None,
            extra: serde_json::Map::default(),
        }
    }
}

const KNOWN: [&str; 17] = [
    "lang",
    "motion",
    "tint",
    "alpha",
    "onTop",
    "view",
    "hidden",
    "lunar",
    "holidays",
    "todos",
    "minutes",
    "hourH",
    "remind",
    "data_dir",
    "showTips",
    "viewPicked",
    "v",
];

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let d = Settings::default();
        let Ok(Value::Object(o)) = serde_json::from_str::<Value>(text) else {
            return d;
        };
        let s = |k: &str, def: &str| o.get(k).and_then(Value::as_str).unwrap_or(def).to_string();
        let b = |k: &str, def: bool| o.get(k).and_then(Value::as_bool).unwrap_or(def);
        Settings {
            lang: s("lang", ""),
            motion: b("motion", d.motion),
            tint: glasslet_shell::tint::canonical(&s("tint", &d.tint))
                .unwrap_or("azalea")
                .to_string(),
            alpha: o
                .get("alpha")
                .and_then(Value::as_f64)
                .map_or(d.alpha, |a| to_f32(a).clamp(0.5, 1.0)),
            on_top: b("onTop", false),
            view: match s("view", &d.view) {
                view if view == "list" || crate::view::is_grid(&view) => view,
                _ => "month".into(),
            },
            // Files from before the key: another view than the first was picked.
            view_picked: b("viewPicked", s("view", &d.view) != d.view),
            hidden: o
                .get("hidden")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            lunar: o
                .get("lunar")
                .and_then(Value::as_i64)
                .map_or(d.lunar, |v| v.clamp(0, 2) as i32),
            show: Show {
                holidays: b("holidays", true),
                todos: b("todos", true),
            },
            minutes: o
                .get("minutes")
                .and_then(Value::as_i64)
                .filter(|m| *m > 0)
                .unwrap_or(60),
            hour_h: o
                .get("hourH")
                .and_then(Value::as_i64)
                .map_or(48, |h| h.clamp(HOUR_MIN, HOUR_MAX)),
            remind: s("remind", ""),
            data_dir: s("data_dir", ""),
            show_tips: o.get("showTips").and_then(Value::as_bool),
            extra: o
                .iter()
                .filter(|(k, _)| !KNOWN.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    pub fn to_text(&self) -> String {
        let mut o = self.extra.clone();
        let v = json!({
            "v": 1, "lang": self.lang, "motion": self.motion, "tint": self.tint, "alpha": self.alpha, "onTop": self.on_top,
            "view": self.view, "viewPicked": self.view_picked, "hidden": self.hidden, "lunar": self.lunar, "holidays": self.show.holidays, "todos": self.show.todos,
            "minutes": self.minutes, "hourH": self.hour_h, "remind": self.remind, "data_dir": self.data_dir,
        });
        if let Value::Object(m) = v {
            o.extend(m);
        }
        if let Some(b) = self.show_tips {
            o.insert("showTips".into(), Value::Bool(b));
        }
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    pub fn load(dir: &Path) -> Settings {
        std::fs::read_to_string(dir.join("settings.json"))
            .map(|t| Settings::parse(&t))
            .unwrap_or_default()
    }
}

/// A window's size and place (this PC only).
pub type Place = (Option<(u32, u32)>, Option<(i32, i32)>);

pub fn load_window(state: &Path) -> Place {
    let Ok(t) = std::fs::read_to_string(state.join("window.json")) else {
        return (None, None);
    };
    let Ok(v) = serde_json::from_str::<Value>(&t) else {
        return (None, None);
    };
    let size = (|| {
        Some((
            to_int::<u32>(v.get("w")?.as_u64()?),
            to_int::<u32>(v.get("h")?.as_u64()?),
        ))
    })();
    let pos = (|| {
        Some((
            to_int::<i32>(v.get("x")?.as_i64()?),
            to_int::<i32>(v.get("y")?.as_i64()?),
        ))
    })();
    (size, pos)
}

/// How the window was closed when maximized or full screen (GCAL-PARITY
/// §E.3).
pub fn load_big(state: &Path) -> Option<Big> {
    let v = std::fs::read_to_string(state.join("window.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())?;
    let on = |k: &str| v.get(k).and_then(Value::as_bool) == Some(true);
    if on("fullscreen") {
        Some(Big::Full)
    } else if on("maximized") {
        Some(Big::Max)
    } else {
        None
    }
}

/// `size` and `pos` are the normal window's, also while maximized or full
/// screen (`big`).
pub fn save_window(state: &Path, size: (u32, u32), pos: Option<(i32, i32)>, big: Option<Big>) {
    let mut v = json!({"v": 1, "w": size.0, "h": size.1});
    match big {
        Some(Big::Full) => v["fullscreen"] = json!(true),
        Some(Big::Max) => v["maximized"] = json!(true),
        None => {}
    }
    if let Some((x, y)) = pos {
        v["x"] = json!(x);
        v["y"] = json!(y);
    }
    glasslet_shell::later::write(state.join("window.json"), v.to_string() + "\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_other_than_the_first_was_picked() {
        let picked = |t: &str| Settings::parse(t).view_picked;
        assert!(!picked("{}") && !picked(r#"{"view":"month"}"#));
        assert!(picked(r#"{"view":"week"}"#));
        assert!(picked(r#"{"view":"month","viewPicked":true}"#));
    }

    #[test]
    fn round_trip_keeps_unknown_fields() {
        let s = Settings::parse(r#"{"view":"4day","hidden":["x"],"future":1}"#);
        assert_eq!((s.view.as_str(), s.hidden.len()), ("4day", 1));
        assert_eq!(s.extra["future"], 1);
        assert_eq!(Settings::parse(&s.to_text()), s);
        assert_eq!(Settings::parse("nope"), Settings::default());
    }
}
