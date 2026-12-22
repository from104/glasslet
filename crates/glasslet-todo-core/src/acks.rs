//! Clock's "완료" (CONTRACT §10.3, TODO-DESIGN §9.2).
//!
//! - [`Store::done_from_clock`]: Clock finishes `open.id` (`<id>@<occ>`)
//!   directly and the ack key is recorded in `<state>/todo/acked.json` in
//!   the same write.
//! - [`Store::apply_acks`]: reads only this PC's `acks/<device>.json` (an
//!   older Clock that wrote the ack without calling `done`) and applies the
//!   `done` keys not recorded yet. A key carries its occurrence, so the key
//!   alone says what to finish; a key applied once is never applied again.
//!
//! `acked.json` names the data folder it belongs to; another folder's
//! record is ignored (and replaced at the next record).

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use glasslet_shell::paths::write_atomic;
use glasslet_shell::reminders;
use serde_json::{Value, json};

use crate::ops::Expect;
use crate::store::{Roots, Store, WriteError};

/// Recorded keys are kept this long.
const KEEP_MS: i64 = 60 * 86_400_000;

fn file(roots: &Roots) -> PathBuf {
    roots.state.join("acked.json")
}

/// The recorded keys (empty when the record is of another data folder).
pub fn recorded(roots: &Roots) -> BTreeMap<String, i64> {
    let Some(v) = fs::read_to_string(file(roots))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return BTreeMap::new();
    };
    if v.get("data").and_then(Value::as_str) != Some(roots.todo.to_string_lossy().as_ref()) {
        return BTreeMap::new();
    }
    v.get("keys")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .map(|(k, w)| (k.clone(), w.as_i64().unwrap_or(0)))
                .collect()
        })
        .unwrap_or_default()
}

/// Adds `keys` to the record (inside the lock).
pub(crate) fn record(roots: &Roots, keys: &[String], now: i64) -> io::Result<()> {
    let mut m = recorded(roots);
    for k in keys {
        m.entry(k.clone()).or_insert(now);
    }
    m.retain(|_, w| now - *w < KEEP_MS);
    let text = serde_json::to_string_pretty(
        &json!({"v": 1, "data": roots.todo.to_string_lossy(), "keys": m}),
    )
    .unwrap_or_default()
        + "\n";
    write_atomic(&file(roots), &text)
}

/// This PC's id as Clock keeps it (`<state>/clock/device-id`); never made here.
fn device(roots: &Roots) -> Option<String> {
    let t = fs::read_to_string(roots.state.parent()?.join("clock/device-id")).ok()?;
    let t = t.trim();
    (!t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .then(|| t.to_string())
}

/// `todo:<id>@<occ>#…@<at>` → (id, what to expect).
fn parse_key(key: &str) -> Option<(&str, Expect)> {
    let (source, id, occ, _) = glasslet_shell::id::split_ack_key(key)?;
    if source != "todo" {
        return None;
    }
    Some((id, Expect::of_occ(occ)?))
}

impl Store {
    /// Clock's "완료" on a ringing: finishes `open_id` (`<id>[@<occ>]`) when
    /// that occurrence is still open, and records `ack_key` in the same
    /// write. Returns whether a task was finished.
    ///
    /// # Errors
    ///
    /// `Usage` when `open_id` is not an occurrence of the task; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn done_from_clock(
        &mut self,
        open_id: &str,
        ack_key: Option<&str>,
        now: i64,
    ) -> Result<bool, WriteError> {
        let (id, occ) = glasslet_shell::id::split(open_id);
        let expect = Expect::of_occ(occ)
            .ok_or_else(|| WriteError::Usage(format!("bad occurrence {open_id}")))?;
        let (id, key) = (id.to_string(), ack_key.map(str::to_string));
        self.write(now, &[], |s, tx| {
            let r = match s.done_in(&id, expect, now, tx) {
                Err(WriteError::NotFound(_)) => false,
                r => r?,
            };
            if let Some(k) = key {
                tx.acked.push(k);
            }
            Ok(r)
        })
    }

    /// Applies this PC's `done` acks not recorded yet; returns how many
    /// finished a task. Writes nothing when there is nothing new.
    ///
    /// # Errors
    ///
    /// `WriteError` when an acknowledged change cannot be written (a read-only list or a missing task is skipped).
    pub fn apply_acks(&mut self, now: i64) -> Result<usize, WriteError> {
        let Some(dev) = device(self.roots()) else {
            return Ok(0);
        };
        let done = recorded(self.roots());
        let new: Vec<String> = reminders::load_acks(&self.roots().reminders, &dev)
            .into_iter()
            .filter(|a| {
                a.state == "done" && a.key.starts_with("todo:") && !done.contains_key(&a.key)
            })
            .map(|a| a.key)
            .collect();
        if new.is_empty() {
            return Ok(0);
        }
        self.write(now, &[], |s, tx| {
            // Inside the lock: what another process recorded meanwhile is skipped.
            let done = recorded(s.roots());
            let mut n = 0;
            for k in new.iter().filter(|k| !done.contains_key(*k)) {
                if let Some((id, expect)) = parse_key(k) {
                    match s.done_in(id, expect, now, tx) {
                        Ok(true) => n += 1,
                        Ok(false) | Err(WriteError::NotFound(_)) => {}
                        // A list from a newer Glasslet (or a done file that
                        // could not be read): this key waits, not recorded,
                        // and the others still go (tried again the next day).
                        Err(WriteError::ReadOnly(m)) => {
                            eprintln!("glasslet-todo: ack {k} waits: {m}");
                            continue;
                        }
                        Err(e) => return Err(e),
                    }
                }
                tx.acked.push(k.clone());
            }
            Ok(n)
        })
    }
}
