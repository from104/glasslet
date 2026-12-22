//! The stored shapes (TODO-DESIGN §4, §13.1): a list file
//! `lists/<id>.json` (the list, its open tasks and the ones finished in the
//! last 7 days, tombstones) and `lists/<id>.done.json` (older finished
//! tasks and repeat history). Version `v: 1`. Unknown fields at the list,
//! task and history level are kept and written back.

use glasslet_cal_core::Date;
use glasslet_cal_core::rule::Rule;
use serde_json::{Map, Value, json};

use crate::time::{Due, Zone};
use std::fmt::Write as _;

/// The file format version written.
pub const VERSION: u64 = 1;

pub(crate) fn s(o: &Map<String, Value>, k: &str) -> String {
    o.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn opt_s(o: &Map<String, Value>, k: &str) -> Option<String> {
    o.get(k).and_then(Value::as_str).map(str::to_string)
}

/// Removes the known keys; what is left is kept as it is.
pub(crate) fn rest(o: &Map<String, Value>, known: &[&str]) -> Map<String, Value> {
    o.iter()
        .filter(|(k, _)| !known.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// A milliseconds value of an RFC 3339 field (absent or bad: `None`).
pub fn ms_of(s: Option<&str>) -> Option<i64> {
    s.and_then(glasslet_shell::reminders::parse_rfc3339)
}

/// One reminder, relative to the due (CONTRACT §5): `-10m`, `0m`, `-1h`,
/// `-2d`, `-1d@09:00`, `0d@09:00`. The text is kept as written, so a
/// reminder's id stays byte for byte the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remind {
    text: String,
    kind: RemindKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RemindKind {
    /// Minutes after the due (negative = before).
    Offset(i64),
    /// That many days from the due's date, at a wall time.
    DayAt { days: i64, h: u8, m: u8 },
}

fn signed(n: &str) -> Option<i64> {
    let v: i64 = n.strip_prefix('+').unwrap_or(n).parse().ok()?;
    (v.abs() <= 3660).then_some(v)
}

impl Remind {
    #[must_use]
    pub fn parse(s: &str) -> Option<Remind> {
        let t = s.trim();
        let kind = if let Some((d, hm)) = t.split_once("d@") {
            let (h, m) = hm.split_once(':')?;
            let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
            if h > 23 || m > 59 || hm.len() != 5 {
                return None;
            }
            RemindKind::DayAt {
                days: signed(d)?,
                h,
                m,
            }
        } else {
            // ASCII only: a byte split inside a character would panic ("10분").
            if !t.is_ascii() {
                return None;
            }
            let (n, unit) = t.split_at(t.len().checked_sub(1)?);
            let n = signed(n)?;
            match unit {
                "m" => RemindKind::Offset(n),
                "h" => RemindKind::Offset(n * 60),
                "d" => RemindKind::Offset(n * 1440),
                _ => return None,
            }
        };
        Some(Remind {
            text: t.to_string(),
            kind,
        })
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The instant it rings for a due, in the zone of the moment.
    #[must_use]
    pub fn at(&self, due: &Due, z: &Zone) -> i64 {
        match self.kind {
            RemindKind::Offset(min) => due.start_ms(z) + min * 60_000,
            RemindKind::DayAt { days, h, m } => z.wall_ms(due.date.add_days(days), h, m),
        }
    }
}

/// What the next due of a repeat counts from (TODO-DESIGN §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatFrom {
    /// The rule's next occurrence after the finished one (and today).
    Due,
    /// The day it was finished + the interval.
    Done,
}

/// `{"rrule":…, "from":"due"|"done", "start":"YYYY-MM-DD"}`. `start` is the
/// series' first date (the rule's DTSTART: COUNT and every-n-weeks count
/// from it); missing, the current due's date stands in.
#[derive(Clone, Debug, PartialEq)]
pub struct Repeat {
    pub rrule: String,
    pub from: RepeatFrom,
    pub start: Option<Date>,
    pub extra: Map<String, Value>,
}

impl Repeat {
    #[must_use]
    pub fn new(rule: &Rule, from: RepeatFrom, start: Option<Date>) -> Repeat {
        Repeat {
            rrule: rule.to_rrule(),
            from,
            start,
            extra: Map::new(),
        }
    }

    #[must_use]
    pub fn rule(&self) -> Option<Rule> {
        Rule::parse(&self.rrule).ok()
    }

    fn from_json(v: &Value) -> Option<Repeat> {
        let o = v.as_object()?;
        let rrule = o.get("rrule")?.as_str()?.to_string();
        let from = if o.get("from").and_then(Value::as_str) == Some("done") {
            RepeatFrom::Done
        } else {
            RepeatFrom::Due
        };
        let start = o.get("start").and_then(Value::as_str).and_then(Date::parse);
        Some(Repeat {
            rrule,
            from,
            start,
            extra: rest(o, &["rrule", "from", "start"]),
        })
    }

    fn to_json(&self) -> Value {
        let mut o = self.extra.clone();
        o.insert("rrule".into(), json!(self.rrule));
        o.insert(
            "from".into(),
            json!(if self.from == RepeatFrom::Done {
                "done"
            } else {
                "due"
            }),
        );
        if let Some(st) = self.start {
            o.insert("start".into(), json!(st.to_string()));
        }
        Value::Object(o)
    }
}

/// A link object `{"app","id"}` (CONTRACT §2); as text `glasslet:<app>/<id>`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    pub app: String,
    pub id: String,
}

fn pct_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~@:/".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn pct_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

impl Link {
    #[must_use]
    pub fn new(app: &str, id: &str) -> Link {
        Link {
            app: app.into(),
            id: id.into(),
        }
    }

    /// `glasslet:todo/<id>` (the id percent-encoded).
    #[must_use]
    pub fn uri(&self) -> String {
        format!("glasslet:{}/{}", self.app, pct_encode(&self.id))
    }

    /// Reads `glasslet:<app>/<id>`; checked with `reminders::valid_open`.
    #[must_use]
    pub fn from_uri(s: &str) -> Option<Link> {
        let (app, id) = s.trim().strip_prefix("glasslet:")?.split_once('/')?;
        let l = Link {
            app: app.into(),
            id: pct_decode(id)?,
        };
        let o = glasslet_shell::reminders::Open {
            app: l.app.clone(),
            id: l.id.clone(),
        };
        glasslet_shell::reminders::valid_open(&o).then_some(l)
    }

    fn from_json(v: &Value) -> Option<Link> {
        Some(Link {
            app: v.get("app")?.as_str()?.into(),
            id: v.get("id")?.as_str()?.into(),
        })
    }
}

/// A task (TODO-DESIGN §4). Times are RFC 3339 instants as written.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub note: String,
    pub due: Option<Due>,
    pub remind: Option<Remind>,
    pub repeat: Option<Repeat>,
    pub star: bool,
    pub tags: Vec<String>,
    pub order: String,
    /// The task this one is a subtask of (one level, same list, like Google
    /// Tasks). Absent in the file when `None`, so older files stay the same
    /// and an older Glasslet keeps the key in `extra`.
    pub parent: Option<String>,
    pub links: Vec<Link>,
    pub done: bool,
    pub done_at: Option<String>,
    pub undone_at: Option<String>,
    pub created: String,
    pub updated: String,
    /// Unknown fields, and known ones whose value could not be read.
    pub extra: Map<String, Value>,
}

const TASK_KEYS: [&str; 16] = [
    "id",
    "title",
    "note",
    "due",
    "remind",
    "repeat",
    "star",
    "tags",
    "order",
    "parent",
    "links",
    "done",
    "done_at",
    "undone_at",
    "created",
    "updated",
];

impl Task {
    pub fn from_json(v: &Value) -> Option<Task> {
        let o = v.as_object()?;
        let id = o.get("id")?.as_str()?.to_string();
        if id.is_empty() {
            return None;
        }
        let mut keep: Vec<&str> = TASK_KEYS.to_vec();
        // A value that does not read stays in `extra`, so it is written back.
        let due = match o.get("due") {
            None | Some(Value::Null) => None,
            Some(x) => {
                let d = x.as_str().and_then(Due::parse);
                if d.is_none() {
                    keep.retain(|k| *k != "due");
                }
                d
            }
        };
        let remind = match o.get("remind") {
            None | Some(Value::Null) => None,
            Some(x) => {
                let r = x.as_str().and_then(Remind::parse);
                if r.is_none() {
                    keep.retain(|k| *k != "remind");
                }
                r
            }
        };
        let repeat = match o.get("repeat") {
            None | Some(Value::Null) => None,
            Some(x) => {
                let r = Repeat::from_json(x);
                if r.is_none() {
                    keep.retain(|k| *k != "repeat");
                }
                r
            }
        };
        let parent = opt_s(o, "parent").filter(|p| !p.is_empty() && *p != id);
        Some(Task {
            id,
            title: s(o, "title"),
            note: s(o, "note"),
            due,
            remind,
            repeat,
            star: o.get("star").and_then(Value::as_bool).unwrap_or(false),
            tags: o
                .get("tags")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|t| t.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            order: s(o, "order"),
            parent,
            links: o
                .get("links")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Link::from_json).collect())
                .unwrap_or_default(),
            done: o.get("done").and_then(Value::as_bool).unwrap_or(false),
            done_at: opt_s(o, "done_at"),
            undone_at: opt_s(o, "undone_at"),
            created: s(o, "created"),
            updated: s(o, "updated"),
            extra: rest(o, &keep),
        })
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut o = self.extra.clone();
        let mut put = |k: &str, v: Value| {
            o.insert(k.into(), v);
        };
        put("id", json!(self.id));
        put("title", json!(self.title));
        put("note", json!(self.note));
        put("star", json!(self.star));
        put("tags", json!(self.tags));
        put("order", json!(self.order));
        if let Some(p) = &self.parent {
            put("parent", json!(p));
        }
        put(
            "links",
            Value::Array(
                self.links
                    .iter()
                    .map(|l| json!({"app": l.app, "id": l.id}))
                    .collect(),
            ),
        );
        put("done", json!(self.done));
        put("done_at", json!(self.done_at));
        put("undone_at", json!(self.undone_at));
        put("created", json!(self.created));
        put("updated", json!(self.updated));
        let unread = |k: &str| self.extra.contains_key(k);
        if let Some(d) = self.due {
            o.insert("due".into(), json!(d.text()));
        } else if !unread("due") {
            o.insert("due".into(), Value::Null);
        }
        if let Some(r) = &self.remind {
            o.insert("remind".into(), json!(r.text()));
        } else if !unread("remind") {
            o.insert("remind".into(), Value::Null);
        }
        if let Some(r) = &self.repeat {
            o.insert("repeat".into(), r.to_json());
        } else if !unread("repeat") {
            o.insert("repeat".into(), Value::Null);
        }
        Value::Object(o)
    }

    /// A field set by an edit replaces an unreadable kept value.
    pub fn forget_unread(&mut self, key: &str) {
        self.extra.remove(key);
    }

    #[must_use]
    pub fn done_ms(&self) -> Option<i64> {
        ms_of(self.done_at.as_deref())
    }

    #[must_use]
    pub fn undone_ms(&self) -> Option<i64> {
        ms_of(self.undone_at.as_deref())
    }

    #[must_use]
    pub fn updated_ms(&self) -> i64 {
        ms_of(Some(&self.updated)).unwrap_or(0)
    }

    /// A repeat that can move on (it has a due and a readable rule).
    #[must_use]
    pub fn recurring(&self) -> bool {
        self.due.is_some() && self.repeat.as_ref().is_some_and(|r| r.rule().is_some())
    }

    /// `<id>@<due>` (the open occurrence), or the id without a due.
    #[must_use]
    pub fn occ_id(&self) -> String {
        match self.due {
            Some(d) => format!("{}@{}", self.id, d.text()),
            None => self.id.clone(),
        }
    }
}

/// A tombstone (30 days): deleted, or moved to another list (§13.4).
#[derive(Clone, Debug, PartialEq)]
pub struct Gone {
    pub id: String,
    pub at: String,
    /// `deleted` or `moved`.
    pub why: String,
    pub to: Option<String>,
    pub extra: Map<String, Value>,
}

impl Gone {
    pub(crate) fn from_json(v: &Value) -> Option<Gone> {
        let o = v.as_object()?;
        Some(Gone {
            id: o.get("id")?.as_str()?.into(),
            at: s(o, "at"),
            why: s(o, "why"),
            to: opt_s(o, "to"),
            extra: rest(o, &["id", "at", "why", "to"]),
        })
    }

    pub(crate) fn to_json(&self) -> Value {
        let mut o = self.extra.clone();
        o.insert("id".into(), json!(self.id));
        o.insert("at".into(), json!(self.at));
        o.insert("why".into(), json!(self.why));
        if let Some(t) = &self.to {
            o.insert("to".into(), json!(t));
        }
        Value::Object(o)
    }
}

/// A list file.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct List {
    pub v: u64,
    pub id: String,
    pub name: String,
    /// One of the six tints by name (an unknown name is kept as is).
    pub tint: String,
    pub order: String,
    pub updated: String,
    pub items: Vec<Task>,
    pub gone: Vec<Gone>,
    pub extra: Map<String, Value>,
}

impl List {
    /// Reads a list file's text.
    ///
    /// # Errors
    ///
    /// A message when the text is not JSON, not an object, or of a newer format.
    pub fn parse(text: &str) -> Result<List, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let o = v.as_object().ok_or("not an object")?;
        let id = o
            .get("id")
            .and_then(Value::as_str)
            .ok_or("no id")?
            .to_string();
        Ok(List {
            v: o.get("v").and_then(Value::as_u64).unwrap_or(VERSION),
            id,
            name: s(o, "name"),
            tint: s(o, "tint"),
            order: s(o, "order"),
            updated: s(o, "updated"),
            items: o
                .get("items")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Task::from_json).collect())
                .unwrap_or_default(),
            gone: o
                .get("gone")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Gone::from_json).collect())
                .unwrap_or_default(),
            extra: rest(
                o,
                &[
                    "v", "id", "name", "tint", "order", "updated", "items", "gone",
                ],
            ),
        })
    }

    pub fn to_text(&self) -> String {
        let mut o = self.extra.clone();
        o.insert("v".into(), json!(VERSION));
        o.insert("id".into(), json!(self.id));
        o.insert("name".into(), json!(self.name));
        o.insert("tint".into(), json!(self.tint));
        o.insert("order".into(), json!(self.order));
        o.insert("updated".into(), json!(self.updated));
        o.insert(
            "items".into(),
            Value::Array(self.items.iter().map(Task::to_json).collect()),
        );
        o.insert(
            "gone".into(),
            Value::Array(self.gone.iter().map(Gone::to_json).collect()),
        );
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }
}

/// One finished occurrence of a repeat: `id` is `<task id>@<occurrence>`.
#[derive(Clone, Debug, PartialEq)]
pub struct History {
    pub id: String,
    pub title: String,
    pub done_at: String,
    pub extra: Map<String, Value>,
}

impl History {
    /// The task id and the occurrence's due.
    pub fn split(&self) -> (&str, Option<Due>) {
        let (id, occ) = glasslet_shell::id::split(&self.id);
        (id, occ.and_then(Due::parse))
    }

    #[must_use]
    pub fn done_ms(&self) -> Option<i64> {
        ms_of(Some(&self.done_at))
    }

    pub(crate) fn from_json(v: &Value) -> Option<History> {
        let o = v.as_object()?;
        Some(History {
            id: o.get("id")?.as_str()?.into(),
            title: s(o, "title"),
            done_at: s(o, "done_at"),
            extra: rest(o, &["id", "title", "done_at"]),
        })
    }

    pub(crate) fn to_json(&self) -> Value {
        let mut o = self.extra.clone();
        o.insert("id".into(), json!(self.id));
        o.insert("title".into(), json!(self.title));
        o.insert("done_at".into(), json!(self.done_at));
        Value::Object(o)
    }
}

/// A `.done.json` file.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DoneFile {
    pub v: u64,
    pub items: Vec<Task>,
    pub history: Vec<History>,
    pub extra: Map<String, Value>,
}

impl DoneFile {
    /// Reads a done file's text.
    ///
    /// # Errors
    ///
    /// A message when the text is not JSON, not an object, or of a newer format.
    pub fn parse(text: &str) -> Result<DoneFile, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let o = v.as_object().ok_or("not an object")?;
        Ok(DoneFile {
            v: o.get("v").and_then(Value::as_u64).unwrap_or(VERSION),
            items: o
                .get("items")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Task::from_json).collect())
                .unwrap_or_default(),
            history: o
                .get("history")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(History::from_json).collect())
                .unwrap_or_default(),
            extra: rest(o, &["v", "items", "history"]),
        })
    }

    pub fn to_text(&self) -> String {
        let mut o = self.extra.clone();
        o.insert("v".into(), json!(VERSION));
        o.insert(
            "items".into(),
            Value::Array(self.items.iter().map(Task::to_json).collect()),
        );
        o.insert(
            "history".into(),
            Value::Array(self.history.iter().map(History::to_json).collect()),
        );
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    /// Adds what `other` has and this lacks (by id): a conflict copy of a
    /// file that only grows (TODO-DESIGN §13.1). Returns how many came in.
    pub fn union(&mut self, other: &DoneFile) -> usize {
        let mut n = 0;
        for t in &other.items {
            if !self.items.iter().any(|x| x.id == t.id) {
                self.items.push(t.clone());
                n += 1;
            }
        }
        for h in &other.history {
            if !self.history.iter().any(|x| x.id == h.id) {
                self.history.push(h.clone());
                n += 1;
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"{"v":1,"id":"01JFQ2Y8M3T9V6S2N1K7P0ABCD","name":"업무","tint":"forest","order":"b",
 "updated":"2026-12-02T10:00:00+09:00","color_hint":"x",
 "items":[{"id":"01JFQ3K8ZC4T9V6S2N1M7P0XYZ","title":"주간 보고","note":"- [x] 표\n- [ ] 그림",
   "due":"2026-12-24T14:00","remind":"-10m","repeat":{"rrule":"FREQ=WEEKLY;BYDAY=TH","from":"due","custom":1},
   "star":true,"tags":["보고"],"order":"h","links":[{"app":"memo","id":"업무/회의 메모.md"}],
   "done":false,"done_at":null,"undone_at":null,"created":"2026-12-02T10:00:00+09:00","updated":"2026-12-02T10:05:00+09:00",
   "priority_from_elsewhere":3},
  {"id":"B","title":"이상한 마감","due":"next week","remind":"soon","done":false,"created":"","updated":""}],
 "gone":[{"id":"C","at":"2026-12-01T00:00:00Z","why":"moved","to":"L2"}]}"#;

    #[test]
    fn round_trip_keeps_unknown_fields_and_pins_v() {
        let l = List::parse(LIST).unwrap();
        assert_eq!(l.v, 1);
        let t = &l.items[0];
        assert_eq!(t.due.unwrap().text(), "2026-12-24T14:00");
        assert_eq!(t.remind.as_ref().unwrap().text(), "-10m");
        assert_eq!(t.repeat.as_ref().unwrap().from, RepeatFrom::Due);
        assert_eq!(t.links, vec![Link::new("memo", "업무/회의 메모.md")]);
        // Unreadable values stay as written.
        assert_eq!(l.items[1].due, None);
        let back = List::parse(&l.to_text()).unwrap();
        assert_eq!(back, l);
        let v: Value = serde_json::from_str(&l.to_text()).unwrap();
        assert_eq!(v["v"], json!(1));
        assert_eq!(v["color_hint"], json!("x"));
        assert_eq!(v["items"][0]["priority_from_elsewhere"], json!(3));
        assert_eq!(v["items"][0]["repeat"]["custom"], json!(1));
        assert_eq!(v["items"][1]["due"], json!("next week"));
        assert_eq!(v["items"][1]["remind"], json!("soon"));
        assert_eq!(v["gone"][0]["to"], json!("L2"));
        // Written twice: the same text.
        assert_eq!(List::parse(&back.to_text()).unwrap().to_text(), l.to_text());
    }

    #[test]
    fn done_file_union() {
        let mut a = DoneFile::parse(r#"{"v":1,"items":[{"id":"A","done":true}],"history":[{"id":"R@2026-12-01","title":"t","done_at":"x"}],"k":1}"#).unwrap();
        let b = DoneFile::parse(r#"{"v":1,"items":[{"id":"A","done":true},{"id":"B","done":true}],"history":[{"id":"R@2026-12-08","title":"t","done_at":"y"}]}"#).unwrap();
        assert_eq!(a.union(&b), 2);
        assert_eq!(a.items.len(), 2);
        assert_eq!(a.history.len(), 2);
        assert_eq!(a.history[0].split().1, Due::parse("2026-12-01"));
        assert!(a.to_text().contains("\"k\": 1"));
    }

    #[test]
    fn reminders_and_links() {
        let seoul = Zone::named("Asia/Seoul").unwrap();
        let due = Due::at(Date::new(2026, 12, 24).unwrap(), 14, 0);
        let base = due.start_ms(&seoul);
        assert_eq!(
            Remind::parse("-10m").unwrap().at(&due, &seoul),
            base - 600_000
        );
        assert_eq!(Remind::parse("0m").unwrap().at(&due, &seoul), base);
        assert_eq!(
            Remind::parse("-1h").unwrap().at(&due, &seoul),
            base - 3_600_000
        );
        assert_eq!(
            Remind::parse("-1d@09:00").unwrap().at(&due, &seoul),
            seoul.wall_ms(Date::new(2026, 12, 23).unwrap(), 9, 0)
        );
        assert_eq!(Remind::parse("0d@09:00").unwrap().text(), "0d@09:00");
        assert!(Remind::parse("-1d@9:00").is_none());
        assert!(Remind::parse("soon").is_none());
        assert!(Remind::parse("").is_none());
        let l = Link::new("memo", "업무/회의 메모.md");
        assert_eq!(Link::from_uri(&l.uri()), Some(l));
        assert_eq!(
            Link::from_uri("glasslet:day/abc@2026-12-24"),
            Some(Link::new("day", "abc@2026-12-24"))
        );
    }
}
