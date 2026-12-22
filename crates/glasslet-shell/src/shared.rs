//! Settings every Suite app reads the same way: `<config>/shared.json`
//! (DAY-TODO-CONTRACT §6): the week's first day, 12/24-hour, date style.
//! An app's own settings may hold a language or look; these stay shared so
//! Day, Todo and the date picker agree.

use std::path::Path;

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    /// 0 = Monday … 6 = Sunday (Korean calendars start on Sunday).
    pub week_start: u8,
    pub h24: bool,
    /// "ymd" (2026-12-24), "md" (12/24).
    pub date_style: String,
    /// Every other key, kept.
    pub extra: serde_json::Map<String, Value>,
}

impl Default for Shared {
    fn default() -> Shared {
        Shared {
            week_start: 6,
            h24: true,
            date_style: "md".into(),
            extra: serde_json::Map::default(),
        }
    }
}

impl Shared {
    pub fn parse(text: &str) -> Shared {
        let Ok(Value::Object(o)) = serde_json::from_str::<Value>(text) else {
            return Shared::default();
        };
        let d = Shared::default();
        let week_start = match o.get("week_start").and_then(Value::as_str) {
            Some("mon") => 0,
            Some("sun") => 6,
            _ => d.week_start,
        };
        let known = ["week_start", "h24", "date_style"];
        Shared {
            week_start,
            h24: o.get("h24").and_then(Value::as_bool).unwrap_or(d.h24),
            date_style: o
                .get("date_style")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or(d.date_style),
            extra: o
                .iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        }
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        let mut o = self.extra.clone();
        o.insert(
            "week_start".into(),
            json!(if self.week_start == 0 { "mon" } else { "sun" }),
        );
        o.insert("h24".into(), json!(self.h24));
        o.insert("date_style".into(), json!(self.date_style));
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    #[must_use]
    pub fn load(config_root: &Path) -> Shared {
        std::fs::read_to_string(config_root.join("shared.json"))
            .map(|t| Shared::parse(&t))
            .unwrap_or_default()
    }

    /// Writes `shared.json`.
    ///
    /// # Errors
    ///
    /// When the config folder cannot be created or the file cannot be written.
    pub fn save(&self, config_root: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(config_root)?;
        crate::paths::write_atomic(&config_root.join("shared.json"), &self.to_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_unknown() {
        let s = Shared::parse(r#"{"week_start":"mon","h24":false,"lang":"ko"}"#);
        assert_eq!(s.week_start, 0);
        assert!(!s.h24);
        let back = Shared::parse(&s.to_text());
        assert_eq!(back, s);
        assert!(s.to_text().contains("\"lang\""));
        assert_eq!(Shared::parse("garbage").week_start, 6);
    }
}
