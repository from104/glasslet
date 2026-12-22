//! What the last sync left: for each Drive item, its path and the MD5 both
//! sides had then (the "base"). Kept in the state folder, outside the data
//! folder, and saved after every single change a sync makes, so a sync cut
//! short is simply run again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// What an item is on Drive (`appProperties.k`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Memo,
    Board,
    Dir,
}

impl Kind {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::Memo => "memo",
            Kind::Board => "board",
            Kind::Dir => "dir",
        }
    }
    #[must_use]
    pub fn from(s: &str) -> Option<Kind> {
        match s {
            "memo" => Some(Kind::Memo),
            "board" => Some(Kind::Board),
            "dir" => Some(Kind::Dir),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    /// Relative path at the last sync (a board: its board.json path).
    pub path: String,
    /// MD5 of the content both sides had at the last sync.
    pub md5: String,
    /// A board.json's text at the last sync (for the per-card merge).
    pub base: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The data folder these entries belong to (another one: start over).
    pub root: String,
    /// The account they belong to.
    pub account: String,
    /// By Drive file id.
    pub items: BTreeMap<String, Entry>,
    /// Last good sync (ms), last error ("" when fine).
    pub last_ok: i64,
    pub last_error: String,
    /// Tombstone ids this PC already acted on (moved its copy to the trash).
    pub seen_gone: Vec<String>,
}

impl State {
    #[must_use]
    pub fn file(state_memo: &Path) -> PathBuf {
        state_memo.join("sync-google.json")
    }

    pub fn load(state_memo: &Path) -> State {
        let Ok(text) = std::fs::read_to_string(Self::file(state_memo)) else {
            return State::default();
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            return State::default();
        };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let mut st = State {
            root: s("root"),
            account: s("account"),
            last_ok: v.get("lastOk").and_then(Value::as_i64).unwrap_or(0),
            last_error: s("lastError"),
            ..State::default()
        };
        if let Some(Value::Object(items)) = v.get("items") {
            for (id, e) in items {
                let g = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let Some(kind) = Kind::from(&g("k")) else {
                    continue;
                };
                st.items.insert(
                    id.clone(),
                    Entry {
                        kind,
                        path: g("path"),
                        md5: g("md5"),
                        base: g("base"),
                    },
                );
            }
        }
        if let Some(a) = v.get("seenGone").and_then(Value::as_array) {
            st.seen_gone = a
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
        }
        st
    }

    /// Write the sync state under `state_memo`.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created or the file cannot be written.
    pub fn save(&self, state_memo: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(state_memo)?;
        let items: Map<String, Value> = self
            .items
            .iter()
            .map(|(id, e)| {
                let mut o = json!({ "k": e.kind.name(), "path": e.path, "md5": e.md5 });
                if !e.base.is_empty() {
                    o["base"] = json!(e.base);
                }
                (id.clone(), o)
            })
            .collect();
        let v = json!({ "v": 1, "root": self.root, "account": self.account, "lastOk": self.last_ok, "lastError": self.last_error, "items": items, "seenGone": self.seen_gone });
        let f = Self::file(state_memo);
        glasslet_shell::paths::write_atomic(
            &f,
            &(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"),
        )?;
        // Only this user reads it (paths and hashes of their memos).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    /// The entry tracking `path` (and its id).
    #[must_use]
    pub fn by_path(&self, path: &str) -> Option<(&String, &Entry)> {
        self.items.iter().find(|(_, e)| e.path == path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let dir =
            std::env::temp_dir().join(format!("glasslet-memo-sync-state-{}", std::process::id()));
        let mut s = State {
            root: "/r".into(),
            account: "a@b".into(),
            last_ok: 5,
            ..State::default()
        };
        s.items.insert(
            "id1".into(),
            Entry {
                kind: Kind::Memo,
                path: "업무/a.md".into(),
                md5: "x".into(),
                base: String::new(),
            },
        );
        s.items.insert(
            "id2".into(),
            Entry {
                kind: Kind::Board,
                path: ".glasslet/board.json".into(),
                md5: "y".into(),
                base: "{}".into(),
            },
        );
        s.seen_gone.push("g".into());
        s.save(&dir).unwrap();
        assert_eq!(State::load(&dir), s);
        let _ = std::fs::remove_dir_all(dir);
    }
}
