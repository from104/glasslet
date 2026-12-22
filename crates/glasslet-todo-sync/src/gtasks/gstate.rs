//! What this PC remembers of the mirror (`<state>/todo/sync-gtasks.json`,
//! TODO-SYNC-DESIGN §12.2): per pair the last agreed values on each side
//! (the base of the three-way compare; the Google side as Google echoed
//! it, so its own tidying of a value never looks like an edit), each
//! list's `updatedMin`, inserts on the way, pace and counts.

use glasslet_num::to_int;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const FILE: &str = "sync-gtasks.json";

/// The mirrored fields of one side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Side {
    pub title: String,
    pub notes: String,
    pub due: Option<String>,
    pub done: bool,
}

/// The last agreed state of a pair.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Proj {
    pub l: String,
    pub g: String,
    pub etag: String,
    /// This PC's values then.
    pub here: Side,
    /// Google's values then (as Google gave them back).
    pub there: Side,
    /// Deleted in Google (a repeat's occurrence: made again at the next one).
    pub gone: bool,
    /// Google's parent item and position, as last seen.
    pub gp: Option<String>,
    pub pos: String,
    /// The last agreed place as this PC's (parent, previous sibling) ids
    /// among mirrored open tasks. `None`: not known (an older state file
    /// or a new pair): neither side counts as moved.
    pub base: Option<(Option<String>, Option<String>)>,
}

/// An insert sent but not yet answered (a crash in between): adopted by title.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pending {
    pub l: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GState {
    pub proj: BTreeMap<String, Proj>,
    /// Google list id → `updatedMin` for the next listing (server time).
    pub cursor: BTreeMap<String, String>,
    pub pending: BTreeMap<String, Pending>,
    /// Last listing without `updatedMin` (ms).
    pub full_at: i64,
    /// Gap between writes (ms): starts at 500 (two a second), doubles on a rate limit.
    pub slow_ms: i64,
    /// Requests today (`day` is the local date) — stops at 20,000.
    pub day: String,
    pub day_requests: u64,
    /// Glasslet lists to mirror (`None`: all).
    pub only: Option<BTreeSet<String>>,
    /// Glasslet lists whose Google list went away: not mirrored, and why.
    pub lists_off: BTreeMap<String, String>,
    pub last_ok: i64,
    pub last_error: String,
    /// Why the mirror turned itself off (sign-in, scope).
    pub off_note: String,
    /// The last run stopped at its limit: the next one goes on.
    pub more: bool,
    /// Every pair's Google place is known (a full listing since subtasks came).
    pub ordered: bool,
    /// Google lists to list whole next time (their positions may have been numbered again).
    pub relist: BTreeSet<String>,
    /// Google lists whose order was being sent when a run stopped: this PC's order wins there.
    pub pushing: BTreeSet<String>,
    /// The Google account these ids belong to ("" before it was kept): another
    /// account's ids mean nothing there, so the mirror starts over.
    pub account: String,
    /// The first run's backup of the data folder was made.
    pub backed_up: bool,
}

#[must_use]
pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

fn side_json(s: &Side) -> Value {
    json!({"t": s.title, "n": s.notes, "d": s.due, "c": s.done})
}

fn side_of(v: &Value) -> Side {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    Side {
        title: s("t"),
        notes: s("n"),
        due: v.get("d").and_then(Value::as_str).map(str::to_string),
        done: v.get("c").and_then(Value::as_bool).unwrap_or(false),
    }
}

/// The mirror's record of each task, as saved.
fn read_proj(v: &Value, st: &mut GState) {
    for (k, p) in v
        .get("proj")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let s = |n: &str| p.get(n).and_then(Value::as_str).unwrap_or("").to_string();
        let opt = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
        let base = p
            .get("b")
            .and_then(Value::as_array)
            .map(|b| (opt(b.first()), opt(b.get(1))));
        st.proj.insert(
            k.clone(),
            Proj {
                l: s("l"),
                g: s("g"),
                etag: s("e"),
                here: side_of(&p["here"]),
                there: side_of(&p["there"]),
                gone: p.get("x").and_then(Value::as_bool).unwrap_or(false),
                gp: opt(p.get("gp")),
                pos: s("ps"),
                base,
            },
        );
    }
}

impl GState {
    pub fn load(dir: &Path) -> GState {
        let Ok(text) = std::fs::read_to_string(path(dir)) else {
            return GState {
                slow_ms: 500,
                ..GState::default()
            };
        };
        let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let i = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        let mut st = GState {
            full_at: i("full_at"),
            slow_ms: i("slow_ms").max(500),
            day: s("day"),
            day_requests: to_int::<u64>(i("day_requests").max(0)),
            last_ok: i("last_ok"),
            last_error: s("last_error"),
            off_note: s("off_note"),
            more: v.get("more").and_then(Value::as_bool).unwrap_or(false),
            account: s("account"),
            backed_up: v.get("backed_up").and_then(Value::as_bool).unwrap_or(false),
            ..GState::default()
        };
        read_proj(&v, &mut st);
        for (k, c) in v
            .get("cursor")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            if let Some(c) = c.as_str() {
                st.cursor.insert(k.clone(), c.into());
            }
        }
        for (k, p) in v
            .get("pending")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            st.pending.insert(
                k.clone(),
                Pending {
                    l: p["l"].as_str().unwrap_or("").into(),
                    title: p["t"].as_str().unwrap_or("").into(),
                },
            );
        }
        st.ordered = v.get("ordered").and_then(Value::as_bool).unwrap_or(false);
        let set = |k: &str| -> BTreeSet<String> {
            v.get(k)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        st.relist = set("relist");
        st.pushing = set("pushing");
        st.only = v.get("only").and_then(Value::as_array).map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        });
        for (k, n) in v
            .get("lists_off")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            st.lists_off
                .insert(k.clone(), n.as_str().unwrap_or("").into());
        }
        st
    }

    /// Writes the mirror state.
    ///
    /// # Errors
    ///
    /// The state file cannot be written.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let proj: serde_json::Map<String, Value> = self
            .proj
            .iter()
            .map(|(k, p)| {
                let mut v = json!({"l": p.l, "g": p.g, "e": p.etag, "here": side_json(&p.here), "there": side_json(&p.there), "x": p.gone, "gp": p.gp, "ps": p.pos});
                if let Some((up, pv)) = &p.base {
                    v["b"] = json!([up, pv]);
                }
                (k.clone(), v)
            })
            .collect();
        let pending: serde_json::Map<String, Value> = self
            .pending
            .iter()
            .map(|(k, p)| (k.clone(), json!({"l": p.l, "t": p.title})))
            .collect();
        let v = json!({
            "v": 1, "proj": proj, "cursor": self.cursor, "pending": pending, "full_at": self.full_at, "slow_ms": self.slow_ms,
            "day": self.day, "day_requests": self.day_requests, "only": self.only, "lists_off": self.lists_off,
            "last_ok": self.last_ok, "last_error": self.last_error, "off_note": self.off_note, "more": self.more,
            "ordered": self.ordered, "relist": self.relist, "pushing": self.pushing,
            "account": self.account, "backed_up": self.backed_up,
        });
        glasslet_shell::paths::write_atomic(
            &path(dir),
            &(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_loads_the_same() {
        let dir =
            std::env::temp_dir().join(format!("glasslet-gstate-{}", glasslet_shell::id::new()));
        let mut st = GState::load(&dir);
        assert_eq!(st.slow_ms, 500);
        st.proj.insert(
            "a@2026-12-03".into(),
            Proj {
                l: "T".into(),
                g: "g".into(),
                etag: "e".into(),
                here: Side {
                    title: "x".into(),
                    due: Some("2026-12-03".into()),
                    ..Side::default()
                },
                there: Side {
                    done: true,
                    ..Side::default()
                },
                gone: true,
                gp: Some("p".into()),
                pos: "001".into(),
                base: Some((None, Some("x".into()))),
            },
        );
        st.proj.insert(
            "c".into(),
            Proj {
                base: Some((Some("p".into()), None)),
                ..Proj::default()
            },
        );
        st.ordered = true;
        st.relist.insert("T".into());
        st.pushing.insert("U".into());
        st.cursor
            .insert("T".into(), "2026-12-03T00:00:00.000Z".into());
        st.pending.insert(
            "b".into(),
            Pending {
                l: "T".into(),
                title: "y".into(),
            },
        );
        st.only = Some(["L1".to_string()].into());
        st.lists_off.insert("L2".into(), "gone".into());
        st.more = true;
        st.save(&dir).unwrap();
        assert_eq!(GState::load(&dir), st);
        let _ = std::fs::remove_dir_all(dir);
    }
}
