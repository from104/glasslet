//! Where Clock keeps things (CLOCK-DESIGN §7), shared by the app and the CLI.
//!
//! ```text
//! config  <config>/clock/settings.json            this PC
//! data    <data>/reminders/clock.json             alarms (with the other apps' files)
//!         <data>/reminders/.trash/clock.json      deleted alarms, 30 days
//!         <data>/clock/presets.json               timer presets
//! state   <state>/clock/state.json                timers, stopwatches, snoozes (Clock only)
//!         <state>/clock/history.jsonl             rang, missed, dismissed …
//!         <state>/clock/instance.lock, inbox/
//! ```

use crate::alarm::Alarm;
use glasslet_cal_core::holidays::Holidays;
use glasslet_shell::reminders::{self, Item, LoadError, Open};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub const TRASH_KEEP_MS: i64 = 30 * 86_400_000;

#[derive(Clone, Debug)]
pub struct Paths {
    /// `<config>/clock`.
    pub config: PathBuf,
    /// `<data>/reminders`.
    pub reminders: PathBuf,
    /// `<data>/clock`.
    pub data: PathBuf,
    /// `<state>/clock`.
    pub state: PathBuf,
}

impl Paths {
    /// From the environment, with optional overrides of the config and data
    /// roots (the CLI's `--config-dir`, `--data-dir`).
    #[must_use]
    pub fn new(config_root: Option<&Path>, data_root: Option<&Path>) -> Option<Paths> {
        let config = glasslet_shell::paths::config_root_or(config_root)?;
        let data = match data_root {
            Some(d) => d.to_path_buf(),
            None if config_root.is_some() => config.join("data"),
            None => glasslet_shell::paths::data_root()?,
        };
        let state = if config_root.is_some() && std::env::var_os("GLASSLET_STATE_DIR").is_none() {
            config.join("state")
        } else {
            glasslet_shell::paths::state_root()?
        };
        Some(Paths {
            config: config.join("clock"),
            reminders: reminders::dir(&data),
            data: data.join("clock"),
            state: state.join("clock"),
        })
    }

    #[must_use]
    pub fn settings(&self) -> PathBuf {
        self.config.join("settings.json")
    }
    #[must_use]
    pub fn state_file(&self) -> PathBuf {
        self.state.join("state.json")
    }
    #[must_use]
    pub fn history(&self) -> PathBuf {
        self.state.join("history.jsonl")
    }
    #[must_use]
    pub fn trash(&self) -> PathBuf {
        self.reminders.join(".trash").join("clock.json")
    }
    #[must_use]
    pub fn presets(&self) -> PathBuf {
        self.data.join("presets.json")
    }
    #[must_use]
    pub fn holidays(&self) -> PathBuf {
        self.data.join("holidays.json")
    }
    #[must_use]
    pub fn cities(&self) -> PathBuf {
        self.data.join("cities.json")
    }
}

// ---------------------------------------------------------------- alarms

/// The alarms file: alarms, and items this version could not read (kept).
#[derive(Default, Clone)]
pub struct Alarms {
    pub list: Vec<Alarm>,
    pub unread: Vec<Item>,
}

impl Alarms {
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Alarm> {
        self.list.iter().find(|a| a.id == id)
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Alarm> {
        self.list.iter_mut().find(|a| a.id == id)
    }
    /// Ids starting with `prefix` (the CLI lets you type the start of one).
    #[must_use]
    pub fn matching(&self, prefix: &str) -> Vec<&Alarm> {
        if let Some(a) = self.get(prefix) {
            return vec![a];
        }
        self.list
            .iter()
            .filter(|a| a.id.starts_with(prefix))
            .collect()
    }
}

/// Loads the alarms; none when the file is missing.
///
/// # Errors
///
/// When the file cannot be read, or is not JSON (it is set aside, see `reminders::LoadError`).
pub fn load_alarms(p: &Paths) -> Result<Alarms, LoadError> {
    let items = reminders::load(&p.reminders, "clock")?;
    let mut out = Alarms::default();
    for it in items {
        match Alarm::from_item(&it) {
            Some(a) => out.list.push(a),
            None => out.unread.push(it),
        }
    }
    Ok(out)
}

/// Save the alarms with each one's coming ringing in `at`.
///
/// # Errors
///
/// When the reminders file cannot be written.
pub fn save_alarms(
    p: &Paths,
    alarms: &Alarms,
    holidays: &Holidays,
    now: i64,
) -> std::io::Result<()> {
    let mut items: Vec<Item> = alarms
        .list
        .iter()
        .map(|a| {
            a.to_item(if a.on {
                a.next_after(now, holidays).map(|x| x.0)
            } else {
                None
            })
        })
        .collect();
    items.extend(alarms.unread.iter().cloned());
    reminders::save(&p.reminders, "clock", &items)
}

// ---------------------------------------------------------------- trash

/// Deleted alarms with the time they went.
pub fn load_trash(p: &Paths) -> Vec<(Alarm, i64)> {
    let Ok(text) = std::fs::read_to_string(p.trash()) else {
        return Vec::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    v.get("items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|e| {
                    let when = e.get("deleted").and_then(Value::as_i64).unwrap_or(0);
                    let mut it = Item::from_json(e)?;
                    it.extra.remove("deleted");
                    Some((Alarm::from_item(&it)?, when))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save_trash(p: &Paths, t: &[(Alarm, i64)], now: i64) -> std::io::Result<()> {
    let items: Vec<Value> = t
        .iter()
        .filter(|(_, when)| now - when < TRASH_KEEP_MS)
        .map(|(a, when)| {
            let mut v = a.to_item(None).to_json();
            v["deleted"] = json!(when);
            v
        })
        .collect();
    glasslet_shell::paths::write_atomic(
        &p.trash(),
        &(serde_json::to_string_pretty(&json!({"v": 1, "items": items})).unwrap_or_default()
            + "\n"),
    )
}

/// Put alarms in the trash (30 days).
///
/// # Errors
///
/// When the trash file cannot be written.
pub fn trash(p: &Paths, gone: &[Alarm], now: i64) -> std::io::Result<()> {
    let mut t = load_trash(p);
    t.extend(gone.iter().map(|a| (a.clone(), now)));
    save_trash(p, &t, now)
}

/// Take alarms back out of the trash by id (or its start).
///
/// # Errors
///
/// When the trash file cannot be written.
pub fn untrash(p: &Paths, ids: &[String], now: i64) -> std::io::Result<Vec<Alarm>> {
    let t = load_trash(p);
    let (back, keep): (Vec<_>, Vec<_>) = t
        .into_iter()
        .partition(|(a, _)| ids.iter().any(|id| a.id.starts_with(id.as_str())));
    save_trash(p, &keep, now)?;
    Ok(back.into_iter().map(|(a, _)| a).collect())
}

// ---------------------------------------------------------------- others' reminders

/// A reminder another app owns (read only here).
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub source: String,
    pub item: Item,
    pub at: i64,
}

/// Memo's, Day's and Todo's reminders, soonest first. Bad files are
/// reported in the second list (and left for their owner).
#[must_use]
pub fn others(p: &Paths) -> (Vec<Other>, Vec<String>) {
    let mut out = Vec::new();
    let mut bad = Vec::new();
    for src in ["memo", "day", "todo"] {
        // Read only: a bad file is its owner's to set aside.
        match reminders::read(&p.reminders, src) {
            Ok(items) => out.extend(items.into_iter().filter_map(|item| {
                Some(Other {
                    source: src.into(),
                    at: item.at_ms()?,
                    item,
                })
            })),
            Err(LoadError::Bad(f)) => bad.push(f.display().to_string()),
            Err(LoadError::Io(_)) => {}
        }
    }
    out.sort_by_key(|o| o.at);
    (out, bad)
}

/// The next time of another app's reminder after `after`: its `at`, or by
/// its rrule when it has one and `at` has passed (the owner is not running).
#[must_use]
pub fn other_next(o: &Other, after: i64) -> Option<i64> {
    if o.at > after {
        return Some(o.at);
    }
    let rule = glasslet_cal_core::rule::Rule::parse(o.item.rrule.as_deref()?).ok()?;
    let tz = crate::zone::zone("");
    let first = crate::zone::parts(o.at, &tz);
    let from = crate::zone::parts(after, &tz).date.add_days(-1);
    rule.dates(first.date, from)
        .take(1000)
        .filter_map(|d| crate::zone::instant(d, first.h, first.m, &tz))
        .find(|t| *t > after)
}

// ---------------------------------------------------------------- state

/// A ringing put off for a while.
#[derive(Clone, Debug, PartialEq)]
pub struct Snooze {
    /// The ack key (`source:id@at`).
    pub key: String,
    pub source: String,
    pub id: String,
    pub title: String,
    pub note: String,
    pub open: Option<Open>,
    pub until: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub timers: Vec<crate::timers::Timer>,
    pub stopwatches: Vec<crate::timers::Stopwatch>,
    pub snoozes: Vec<Snooze>,
    /// The last time the alarms were checked (to find missed ones).
    pub last_check: i64,
    /// All alarms quiet until then (`snooze-all`).
    pub quiet_until: Option<i64>,
    pub extra: Map<String, Value>,
}

impl State {
    pub fn parse(text: &str) -> State {
        let Ok(Value::Object(o)) = serde_json::from_str::<Value>(text) else {
            return State::default();
        };
        let arr = |k: &str| {
            o.get(k)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let snoozes = arr("snoozes")
            .iter()
            .filter_map(|v| {
                let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let open = v.get("open").and_then(Value::as_object).and_then(|m| {
                    Some(Open {
                        app: m.get("app")?.as_str()?.into(),
                        id: m.get("id")?.as_str()?.into(),
                    })
                });
                Some(Snooze {
                    key: s("key"),
                    source: s("source"),
                    id: s("id"),
                    title: s("title"),
                    note: s("note"),
                    open,
                    until: v.get("until")?.as_i64()?,
                })
            })
            .collect();
        let known = [
            "v",
            "timers",
            "stopwatches",
            "snoozes",
            "last_check",
            "quiet_until",
        ];
        State {
            timers: arr("timers")
                .iter()
                .filter_map(crate::timers::Timer::from_json)
                .collect(),
            stopwatches: arr("stopwatches")
                .iter()
                .filter_map(crate::timers::Stopwatch::from_json)
                .collect(),
            snoozes,
            last_check: o.get("last_check").and_then(Value::as_i64).unwrap_or(0),
            quiet_until: o.get("quiet_until").and_then(Value::as_i64),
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
        o.insert("v".into(), json!(1));
        o.insert(
            "timers".into(),
            Value::Array(
                self.timers
                    .iter()
                    .map(super::timers::Timer::to_json)
                    .collect(),
            ),
        );
        o.insert(
            "stopwatches".into(),
            Value::Array(
                self.stopwatches
                    .iter()
                    .map(super::timers::Stopwatch::to_json)
                    .collect(),
            ),
        );
        o.insert(
            "snoozes".into(),
            Value::Array(
                self.snoozes
                    .iter()
                    .map(|s| {
                        json!({"key": s.key, "source": s.source, "id": s.id, "title": s.title, "note": s.note, "until": s.until,
                               "open": s.open.as_ref().map(|o| json!({"app": o.app, "id": o.id}))})
                    })
                    .collect(),
            ),
        );
        o.insert("last_check".into(), json!(self.last_check));
        o.insert("quiet_until".into(), json!(self.quiet_until));
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    #[must_use]
    pub fn load(p: &Paths) -> State {
        std::fs::read_to_string(p.state_file())
            .map(|t| State::parse(&t))
            .unwrap_or_default()
    }

    /// Writes the state file.
    ///
    /// # Errors
    ///
    /// When the state file cannot be written.
    pub fn save(&self, p: &Paths) -> std::io::Result<()> {
        glasslet_shell::paths::write_atomic(&p.state_file(), &self.to_text())
    }
}

// ---------------------------------------------------------------- history

/// One line of the history: `rang`, `missed`, `dismissed`, `snoozed`,
/// `timer`, `auto-stopped`.
pub fn log(p: &Paths, event: &str, key: &str, title: &str, now: i64) {
    use std::io::Write;
    let line = json!({"t": now, "ev": event, "key": key, "title": title}).to_string();
    let _ = std::fs::create_dir_all(&p.state);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p.history())
    {
        let _ = writeln!(f, "{line}");
    }
}

/// History lines since `since` (ms), oldest first.
#[must_use]
pub fn history(p: &Paths, since: i64) -> Vec<Value> {
    std::fs::read_to_string(p.history())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v.get("t").and_then(Value::as_i64).unwrap_or(0) >= since)
        .collect()
}

// ---------------------------------------------------------------- presets

pub const DEFAULT_PRESETS: [i64; 5] = [60_000, 180_000, 300_000, 600_000, 1_500_000];

/// Timer presets (ms), the defaults when there is no file.
#[must_use]
pub fn load_presets(p: &Paths) -> Vec<i64> {
    std::fs::read_to_string(p.presets())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| {
            v.get("presets").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_i64)
                    .filter(|m| *m > 0)
                    .collect()
            })
        })
        .unwrap_or_else(|| DEFAULT_PRESETS.to_vec())
}

/// Writes the timer presets.
///
/// # Errors
///
/// When the presets file cannot be written.
pub fn save_presets(p: &Paths, presets: &[i64]) -> std::io::Result<()> {
    glasslet_shell::paths::write_atomic(
        &p.presets(),
        &(json!({"v": 1, "presets": presets}).to_string() + "\n"),
    )
}

/// The holidays: built in, with the user's `holidays.json` on top. A bad
/// file is ignored (the built-in set is used) and reported.
#[must_use]
pub fn load_holidays(p: &Paths) -> (Holidays, Option<String>) {
    match std::fs::read_to_string(p.holidays()) {
        Ok(t) => match Holidays::with_overrides(&t) {
            Ok(h) => (h, None),
            Err(e) => (Holidays::builtin(), Some(e)),
        },
        Err(_) => (Holidays::builtin(), None),
    }
}

/// World clock zones (IANA ids), in order.
#[must_use]
pub fn load_cities(p: &Paths) -> Vec<String> {
    std::fs::read_to_string(p.cities())
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| {
            v.get("zones").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Writes the world clock cities.
///
/// # Errors
///
/// When the cities file cannot be written.
pub fn save_cities(p: &Paths, zones: &[String]) -> std::io::Result<()> {
    glasslet_shell::paths::write_atomic(
        &p.cities(),
        &(json!({"v": 1, "zones": zones}).to_string() + "\n"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use glasslet_cal_core::Date;

    fn scratch(name: &str) -> Paths {
        let d = std::env::temp_dir().join(format!(
            "glasslet-clock-store-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        Paths {
            config: d.join("c"),
            reminders: d.join("r"),
            data: d.join("d"),
            state: d.join("s"),
        }
    }

    #[test]
    fn alarms_and_trash_round_trip() {
        let p = scratch("alarms");
        let h = Holidays::builtin();
        let mut a = Alarms::default();
        a.list.push(Alarm::new(
            "abc".into(),
            7,
            30,
            Date::new(2026, 12, 1).unwrap(),
        ));
        a.list.push(Alarm::new(
            "abd".into(),
            8,
            0,
            Date::new(2026, 12, 1).unwrap(),
        ));
        save_alarms(&p, &a, &h, 0).unwrap();
        let back = load_alarms(&p).unwrap();
        assert_eq!(back.list.len(), 2);
        assert_eq!(back.matching("ab").len(), 2);
        assert_eq!(back.matching("abc").len(), 1);
        trash(&p, &back.list[..1], 1000).unwrap();
        assert_eq!(load_trash(&p).len(), 1);
        let restored = untrash(&p, &["abc".into()], 2000).unwrap();
        assert_eq!(restored[0].id, "abc");
        assert_eq!(load_trash(&p).len(), 0);
    }

    #[test]
    fn state_round_trip() {
        let p = scratch("state");
        let mut s = State::default();
        s.timers
            .push(crate::timers::Timer::new("t".into(), 60_000, "tea".into()));
        s.stopwatches
            .push(crate::timers::Stopwatch::new("w".into(), String::new()));
        s.snoozes.push(Snooze {
            key: "clock:a@x".into(),
            source: "clock".into(),
            id: "a".into(),
            title: "x".into(),
            note: String::new(),
            open: None,
            until: 5,
        });
        s.last_check = 42;
        s.save(&p).unwrap();
        assert_eq!(State::load(&p), s);
        log(&p, "rang", "clock:a@x", "x", 10);
        assert_eq!(history(&p, 0).len(), 1);
        assert_eq!(load_presets(&p), DEFAULT_PRESETS.to_vec());
    }
}
