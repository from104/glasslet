//! Todo's settings (`<config>/todo/settings.json`, synced with the user's
//! config) and the per-device window and view state
//! (`<state>/todo/window.json`, `view.json`; CONTRACT §10.1).

use glasslet_num::{to_f32, to_int};
use std::path::Path;

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub lang: String,
    pub motion: bool,
    /// The default list's id ("" = the core's default list).
    pub default_list: String,
    /// New tasks go to the bottom of their list (else the top).
    pub new_bottom: bool,
    /// "완료한 줄 바로 치우기": no 0.8 s linger.
    pub no_linger: bool,
    /// The default reminder for a task with a timed due: "", "0m", "-10m", "-1h".
    pub remind: String,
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
            default_list: String::new(),
            new_bottom: false,
            no_linger: false,
            remind: String::new(),
            show_tips: None,
            extra: serde_json::Map::default(),
        }
    }
}

const KNOWN: [&str; 8] = [
    "showTips",
    "v",
    "lang",
    "motion",
    "default_list",
    "new_bottom",
    "no_linger",
    "remind",
];

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let d = Settings::default();
        let Ok(Value::Object(o)) = serde_json::from_str::<Value>(text) else {
            return d;
        };
        let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let b = |k: &str, def: bool| o.get(k).and_then(Value::as_bool).unwrap_or(def);
        let remind = s("remind");
        Settings {
            lang: s("lang"),
            motion: b("motion", true),
            default_list: s("default_list"),
            new_bottom: b("new_bottom", false),
            no_linger: b("no_linger", false),
            remind: if ["0m", "-10m", "-1h"].contains(&remind.as_str()) {
                remind
            } else {
                String::new()
            },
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
        if let Value::Object(m) = json!({
            "v": 1, "lang": self.lang, "motion": self.motion, "default_list": self.default_list,
            "new_bottom": self.new_bottom, "no_linger": self.no_linger, "remind": self.remind,
        }) {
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

    pub fn save(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        let _ = glasslet_shell::paths::write_atomic(&dir.join("settings.json"), &self.to_text());
    }
}

/// The window on this device: place, size, tint, opacity, always on top.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowState {
    pub size: Option<(u32, u32)>,
    pub pos: Option<(i32, i32)>,
    pub tint: String,
    pub alpha: f32,
    pub on_top: bool,
    /// Closed full screen; `size` and `pos` stay the normal window's.
    pub fullscreen: bool,
    /// Closed maximized (not full screen); the same.
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> WindowState {
        WindowState {
            size: None,
            pos: None,
            tint: "forest".into(),
            alpha: 0.9,
            on_top: false,
            fullscreen: false,
            maximized: false,
        }
    }
}

impl WindowState {
    pub fn parse(text: &str) -> WindowState {
        let d = WindowState::default();
        let Ok(v) = serde_json::from_str::<Value>(text) else {
            return d;
        };
        WindowState {
            size: (|| {
                Some((
                    to_int::<u32>(v.get("w")?.as_u64()?),
                    to_int::<u32>(v.get("h")?.as_u64()?),
                ))
            })(),
            pos: (|| {
                Some((
                    to_int::<i32>(v.get("x")?.as_i64()?),
                    to_int::<i32>(v.get("y")?.as_i64()?),
                ))
            })(),
            tint: v
                .get("tint")
                .and_then(Value::as_str)
                .and_then(glasslet_shell::tint::canonical)
                .unwrap_or("forest")
                .to_string(),
            alpha: v
                .get("alpha")
                .and_then(Value::as_f64)
                .map_or(d.alpha, |a| to_f32(a).clamp(0.5, 1.0)),
            on_top: v.get("onTop").and_then(Value::as_bool).unwrap_or(false),
            fullscreen: v
                .get("fullscreen")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            maximized: v.get("maximized").and_then(Value::as_bool).unwrap_or(false),
        }
    }

    pub fn to_text(&self) -> String {
        let mut v = json!({"v": 1, "tint": self.tint, "alpha": self.alpha, "onTop": self.on_top});
        if let Some((w, h)) = self.size {
            v["w"] = json!(w);
            v["h"] = json!(h);
        }
        if let Some((x, y)) = self.pos {
            v["x"] = json!(x);
            v["y"] = json!(y);
        }
        if self.fullscreen {
            v["fullscreen"] = json!(true);
        } else if self.maximized {
            v["maximized"] = json!(true);
        }
        v.to_string() + "\n"
    }

    pub fn load(state: &Path) -> WindowState {
        std::fs::read_to_string(state.join("window.json"))
            .map(|t| WindowState::parse(&t))
            .unwrap_or_default()
    }

    pub fn save(&self, state: &Path) {
        let _ = std::fs::create_dir_all(state);
        let _ = glasslet_shell::paths::write_atomic(&state.join("window.json"), &self.to_text());
    }
}

/// What the window showed (`view.json`): the view or list, and the lists
/// whose finished group is open, and each list's sort (`Sort::name`; none
/// = my order, Google Tasks' default).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewState {
    pub at: String,
    pub done_open: Vec<String>,
    pub sort: std::collections::BTreeMap<String, String>,
    /// Lists left out of All tasks (Google Tasks' unticked boxes), this
    /// device only.
    pub hidden: Vec<String>,
    /// The filter on the list (`View` word; "" = all), TODO-DESIGN §25.
    pub filter: String,
}

impl ViewState {
    pub fn load(state: &Path) -> ViewState {
        let Ok(t) = std::fs::read_to_string(state.join("view.json")) else {
            return ViewState::default();
        };
        let Ok(v) = serde_json::from_str::<Value>(&t) else {
            return ViewState::default();
        };
        ViewState {
            at: v
                .get("at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            done_open: v
                .get("done_open")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            sort: v
                .get("sort")
                .and_then(Value::as_object)
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
            hidden: v
                .get("hidden")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default(),
            filter: v
                .get("filter")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        }
    }

    pub fn save(&self, state: &Path) {
        let _ = std::fs::create_dir_all(state);
        let v = json!({"v": 1, "at": self.at, "done_open": self.done_open, "sort": self.sort, "hidden": self.hidden, "filter": self.filter});
        let _ =
            glasslet_shell::paths::write_atomic(&state.join("view.json"), &(v.to_string() + "\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let mut s = Settings {
            new_bottom: true,
            remind: "-10m".into(),
            ..Settings::default()
        };
        s.extra.insert("future".into(), json!(1));
        assert_eq!(Settings::parse(&s.to_text()), s);
        assert_eq!(Settings::parse("nope"), Settings::default());
        let w = WindowState {
            size: Some((500, 600)),
            pos: Some((-3, 40)),
            tint: "ocean".into(),
            alpha: 0.7,
            on_top: true,
            fullscreen: true,
            maximized: false,
        };
        assert_eq!(WindowState::parse(&w.to_text()), w);
        assert_eq!(WindowState::parse("{}").tint, "forest");
    }
}
