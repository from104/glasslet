//! Clock's settings (CLOCK-DESIGN §3.7), this PC only.

use glasslet_num::{to_f32, to_int};
use serde_json::{Map, Value, json};

/// The clock faces, in the order the menu offers them.
pub const FACES: [&str; 3] = ["analog", "digital", "flip"];

/// What the faces show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialFlags {
    /// Seconds hand sweeps (true) or ticks.
    pub sweep: bool,
    pub digital: bool,
    pub show_date: bool,
}

/// How the app starts and behaves as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppFlags {
    pub autostart: bool,
    /// Look for a new Glasslet release once a day (`glasslet-shell::update`).
    pub update_check: bool,
    /// The one-time "no tray here" note was shown.
    pub no_tray_told: bool,
}

/// What belongs to this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PcFlags {
    /// This PC rings alarms (off on a second PC that shares the folder).
    pub ring_here: bool,
    pub on_top: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// "" = the system's.
    pub lang: String,
    pub h24: bool,
    /// Numbers on the dial: 0 none, 1 = 12·3·6·9, 2 = all twelve.
    pub numbers: u8,
    pub dial: DialFlags,
    /// The face: "analog", "digital" (segment digits) or "flip" (cards).
    pub face: String,
    pub show_lunar: bool,
    pub sound: String,
    /// 0..=100.
    pub volume: u8,
    /// Snooze minutes.
    pub snooze: u32,
    /// Ring a late alarm up to this many minutes late; later is "missed".
    pub late_min: u32,
    pub app: AppFlags,
    pub pc: PcFlags,
    pub tint: String,
    pub alpha: f32,
    pub motion: bool,
    /// Alarm list order: "next" or "time".
    pub sort: String,
    pub size: Option<(u32, u32)>,
    pub pos: Option<(i32, i32)>,
    /// The tab open last (0 clock … 3 stopwatch).
    pub tab: u8,
    /// The short tips at start (Calc's `showTips`): None before the first
    /// run, when they open once.
    pub show_tips: Option<bool>,
    pub extra: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            lang: String::new(),
            h24: true,
            numbers: 1,
            dial: DialFlags {
                sweep: true,
                digital: true,
                show_date: true,
            },
            face: "analog".into(),
            show_lunar: true,
            sound: "glass".into(),
            volume: 80,
            snooze: 5,
            late_min: 10,
            app: AppFlags {
                autostart: true,
                update_check: true,
                no_tray_told: false,
            },
            pc: PcFlags {
                ring_here: true,
                on_top: false,
            },
            tint: "ocean".into(),
            alpha: 0.9,
            motion: true,
            sort: "next".into(),
            size: None,
            pos: None,
            tab: 0,
            show_tips: None,
            extra: Map::new(),
        }
    }
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let def = Settings::default();
        let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(text) else {
            return def;
        };
        let flag = |k: &str, v: bool| obj.get(k).and_then(Value::as_bool).unwrap_or(v);
        let num = |k: &str, v: u64| obj.get(k).and_then(Value::as_u64).unwrap_or(v);
        let text_of =
            |k: &str, v: &str| obj.get(k).and_then(Value::as_str).unwrap_or(v).to_string();
        let pair = |k: &str| {
            let a = obj.get(k)?.as_array()?;
            Some((a.first()?.as_i64()?, a.get(1)?.as_i64()?))
        };
        let tint = text_of("tint", &def.tint);
        let known = [
            "showTips",
            "lang",
            "h24",
            "numbers",
            "sweep",
            "face",
            "digital",
            "date",
            "lunar",
            "sound",
            "volume",
            "snooze",
            "late",
            "autostart",
            "updateCheck",
            "ringHere",
            "tint",
            "alpha",
            "motion",
            "sort",
            "size",
            "pos",
            "onTop",
            "tab",
            "noTrayTold",
        ];
        Settings {
            lang: text_of("lang", ""),
            h24: flag("h24", def.h24),
            numbers: num("numbers", 1).min(2) as u8,
            dial: DialFlags {
                sweep: flag("sweep", def.dial.sweep),
                digital: flag("digital", def.dial.digital),
                show_date: flag("date", def.dial.show_date),
            },
            face: Some(text_of("face", &def.face))
                .filter(|f| FACES.contains(&f.as_str()))
                .unwrap_or(def.face),
            show_lunar: flag("lunar", def.show_lunar),
            sound: text_of("sound", &def.sound),
            volume: num("volume", 80).min(100) as u8,
            snooze: num("snooze", 5).clamp(1, 120) as u32,
            late_min: num("late", 10).min(24 * 60) as u32,
            app: AppFlags {
                autostart: flag("autostart", def.app.autostart),
                update_check: flag("updateCheck", def.app.update_check),
                no_tray_told: flag("noTrayTold", false),
            },
            pc: PcFlags {
                ring_here: flag("ringHere", def.pc.ring_here),
                on_top: flag("onTop", false),
            },
            // A tint from an older list moves to its place among the six.
            tint: glasslet_shell::tint::canonical(&tint).map_or(tint, str::to_string),
            alpha: obj
                .get("alpha")
                .and_then(Value::as_f64)
                .map_or(def.alpha, |a| to_f32(a).clamp(0.5, 1.0)),
            motion: flag("motion", def.motion),
            sort: text_of("sort", "next"),
            size: pair("size").map(|(w, h)| (to_int::<u32>(w.max(1)), to_int::<u32>(h.max(1)))),
            pos: pair("pos").map(|(x, y)| (to_int::<i32>(x), to_int::<i32>(y))),
            tab: num("tab", 0).min(3) as u8,
            show_tips: obj.get("showTips").and_then(Value::as_bool),
            extra: obj
                .iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        let mut o = self.extra.clone();
        let v = json!({
            "lang": self.lang, "h24": self.h24, "numbers": self.numbers, "sweep": self.dial.sweep, "face": self.face, "digital": self.dial.digital,
            "date": self.dial.show_date, "lunar": self.show_lunar, "sound": self.sound, "volume": self.volume, "snooze": self.snooze,
            "late": self.late_min, "autostart": self.app.autostart, "updateCheck": self.app.update_check, "ringHere": self.pc.ring_here, "tint": self.tint, "alpha": self.alpha,
            "motion": self.motion, "sort": self.sort, "onTop": self.pc.on_top, "tab": self.tab, "noTrayTold": self.app.no_tray_told,
        });
        if let Value::Object(m) = v {
            o.extend(m);
        }
        if let Some((w, h)) = self.size {
            o.insert("size".into(), json!([w, h]));
        }
        if let Some((x, y)) = self.pos {
            o.insert("pos".into(), json!([x, y]));
        }
        if let Some(b) = self.show_tips {
            o.insert("showTips".into(), Value::Bool(b));
        }
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    #[must_use]
    pub fn load(p: &crate::store::Paths) -> Settings {
        std::fs::read_to_string(p.settings())
            .map(|t| Settings::parse(&t))
            .unwrap_or_default()
    }

    /// Writes the settings file.
    ///
    /// # Errors
    ///
    /// When the settings file cannot be written.
    pub fn save(&self, p: &crate::store::Paths) -> std::io::Result<()> {
        glasslet_shell::paths::write_atomic(&p.settings(), &self.to_text())
    }

    /// The language in use: the setting, else the system's (ko or en).
    #[must_use]
    pub fn language(&self) -> &'static str {
        let code = if self.lang.is_empty() {
            system_lang()
        } else {
            self.lang.clone()
        };
        if code.starts_with("ko") { "ko" } else { "en" }
    }
}

/// The system language code (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`).
#[must_use]
pub fn system_lang() -> String {
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_unknown_and_moves_old_tints() {
        let mut s = Settings::parse(r#"{"tint":"dusk","future":3,"size":[400,500]}"#);
        assert_eq!(s.tint, "ocean");
        assert_eq!(s.size, Some((400, 500)));
        s.h24 = false;
        let back = Settings::parse(&s.to_text());
        assert_eq!(back, s);
        assert!(s.to_text().contains("future"));
    }

    #[test]
    fn face_is_one_of_three() {
        assert_eq!(Settings::parse("{}").face, "analog");
        assert_eq!(Settings::parse(r#"{"face":"flip"}"#).face, "flip");
        assert_eq!(Settings::parse(r#"{"face":"cuckoo"}"#).face, "analog");
        let s = Settings {
            face: "digital".into(),
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&s.to_text()).face, "digital");
    }
}
