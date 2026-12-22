//! This PC's sync state (`<state>/todo/sync-drive.json`) and the bases
//! (`sync-base/`, one previous in `sync-base-prev/`): never synced.

use glasslet_num::to_int;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use glasslet_google::hash::md5_hex;
use glasslet_shell::paths::write_atomic;
use serde_json::{Map, Value, json};

/// One document as last agreed with Drive.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DocState {
    /// Drive's file id.
    pub id: String,
    /// The generation written (`appProperties.n`).
    pub n: u64,
    /// md5 of this PC's text then.
    pub local_md5: String,
    /// md5 of Drive's text then (= the base's text).
    pub drive_md5: String,
    pub deleted: Option<i64>,
    /// The base before this one: its generation and Drive md5.
    pub prev_n: u64,
    pub prev_md5: String,
    /// The previous base's tombstone.
    pub prev_deleted: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The data folder the state belongs to.
    pub root: String,
    pub account: String,
    pub docs: BTreeMap<String, DocState>,
    pub last_ok: i64,
    pub last_error: String,
    /// The last measured gap between this PC's clock and Google's (ms,
    /// positive: this PC is ahead).
    pub skew: Option<i64>,
    /// Losing values put aside so far (`trash/conflicts/`).
    pub aside: usize,
    /// Documents frozen at the last run.
    pub frozen: Vec<String>,
}

pub const FILE: &str = "sync-drive.json";

fn base_path(dir: &Path, prev: bool, name: &str) -> PathBuf {
    dir.join(if prev { "sync-base-prev" } else { "sync-base" })
        .join(name)
}

/// A Drive document as agreed: its text and tombstone.
pub struct Agreed<'a> {
    pub text: &'a str,
    pub deleted: Option<i64>,
}

impl State {
    #[must_use]
    pub fn file(dir: &Path) -> PathBuf {
        dir.join(FILE)
    }

    pub fn load(dir: &Path) -> State {
        let v: Value = std::fs::read_to_string(State::file(dir))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let s = |o: &Value, k: &str| {
            o.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let i = |o: &Value, k: &str| o.get(k).and_then(Value::as_i64);
        let docs = v
            .get("docs")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(k, d)| {
                        (
                            k.clone(),
                            DocState {
                                id: s(d, "id"),
                                n: d.get("n").and_then(Value::as_u64).unwrap_or(0),
                                local_md5: s(d, "local_md5"),
                                drive_md5: s(d, "drive_md5"),
                                deleted: i(d, "deleted"),
                                prev_n: d.get("prev_n").and_then(Value::as_u64).unwrap_or(0),
                                prev_md5: s(d, "prev_md5"),
                                prev_deleted: i(d, "prev_deleted"),
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        State {
            root: s(&v, "root"),
            account: s(&v, "account"),
            docs,
            last_ok: i(&v, "last_ok").unwrap_or(0),
            last_error: s(&v, "last_error"),
            skew: i(&v, "skew"),
            aside: to_int::<usize>(v.get("aside").and_then(Value::as_u64).unwrap_or(0)),
            frozen: v
                .get("frozen")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// Writes the sync state.
    ///
    /// # Errors
    ///
    /// The state file cannot be written.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let mut docs = Map::new();
        for (k, d) in &self.docs {
            docs.insert(k.clone(), json!({"id": d.id, "n": d.n, "local_md5": d.local_md5, "drive_md5": d.drive_md5, "deleted": d.deleted, "prev_n": d.prev_n, "prev_md5": d.prev_md5, "prev_deleted": d.prev_deleted}));
        }
        let v = json!({"v": 1, "root": self.root, "account": self.account, "docs": docs, "last_ok": self.last_ok, "last_error": self.last_error, "skew": self.skew, "aside": self.aside, "frozen": self.frozen});
        write_atomic(
            &State::file(dir),
            &(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"),
        )
    }

    /// The base text of a document when it is what the state says.
    #[must_use]
    pub fn base(&self, dir: &Path, name: &str) -> Option<String> {
        let d = self.docs.get(name)?;
        let t = std::fs::read_to_string(base_path(dir, false, name)).ok()?;
        (md5_hex(t.as_bytes()) == d.drive_md5).then_some(t)
    }

    /// The previous base (after an upload of ours was overwritten).
    #[must_use]
    pub fn prev_base(&self, dir: &Path, name: &str) -> Option<String> {
        let d = self.docs.get(name)?;
        let t = std::fs::read_to_string(base_path(dir, true, name)).ok()?;
        (!d.prev_md5.is_empty() && md5_hex(t.as_bytes()) == d.prev_md5).then_some(t)
    }

    /// Records a document agreed on both sides: `text` is the new base, the
    /// old one becomes the previous base.
    ///
    /// # Errors
    ///
    /// A base file cannot be written.
    pub fn agree(
        &mut self,
        dir: &Path,
        name: &str,
        id: &str,
        n: u64,
        local_md5: &str,
        drive: &Agreed,
    ) -> std::io::Result<()> {
        let (text, deleted) = (drive.text, drive.deleted);
        let md5 = md5_hex(text.as_bytes());
        let old = self.docs.get(name).cloned().unwrap_or_default();
        // A new base when the text or the tombstone changed (a restore).
        let moved = old.drive_md5 != md5 || old.deleted != deleted;
        if moved {
            if let Some(t) = self.base(dir, name) {
                write_atomic(&base_path(dir, true, name), &t)?;
            }
            write_atomic(&base_path(dir, false, name), text)?;
        } else if self.base(dir, name).is_none() {
            write_atomic(&base_path(dir, false, name), text)?;
        }
        let (prev_n, prev_md5, prev_deleted) = if moved && !old.drive_md5.is_empty() {
            (old.n, old.drive_md5.clone(), old.deleted)
        } else {
            (old.prev_n, old.prev_md5.clone(), old.prev_deleted)
        };
        self.docs.insert(
            name.to_string(),
            DocState {
                id: id.to_string(),
                n,
                local_md5: local_md5.to_string(),
                drive_md5: md5,
                deleted,
                prev_n,
                prev_md5,
                prev_deleted,
            },
        );
        Ok(())
    }

    /// Forgets every document (another data folder or account: the next
    /// sync is a first one, a union).
    pub fn forget_docs(&mut self, dir: &Path) {
        self.docs.clear();
        let _ = std::fs::remove_dir_all(dir.join("sync-base"));
        let _ = std::fs::remove_dir_all(dir.join("sync-base-prev"));
    }
}
