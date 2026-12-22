//! Accounts (`<config>/day/accounts.json`) and their per-PC sync state
//! (`<state>/day/sync/<account>.json`). Secrets are in the OS keychain only
//! (glasslet-shell `secrets`), never in these files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const SECRET_SERVICE: &str = "glasslet-day";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Google,
    CalDav,
}

impl Kind {
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Google => "google",
            Kind::CalDav => "caldav",
        }
    }
}

/// A remote calendar kept in a local calendar folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub remote: String,
    pub local: String,
    pub name: String,
    pub read_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub url: String,
    pub user: String,
    pub calendars: Vec<Link>,
    /// Sync this account (off: kept, not synced).
    pub on: bool,
    /// Remote calendars whose local calendar was removed here: not linked again.
    pub ignored: Vec<String>,
    /// Google: the account's address (lower case), once known.
    pub email: String,
    /// Google: the Suite account (`sync.json`) whose key signs in; empty
    /// for an older account still on its own Day token.
    pub suite: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accounts {
    pub list: Vec<Account>,
}

impl Accounts {
    #[must_use]
    pub fn file(config_day: &Path) -> PathBuf {
        config_day.join("accounts.json")
    }

    pub fn load(config_day: &Path) -> Accounts {
        let Ok(t) = std::fs::read_to_string(Self::file(config_day)) else {
            return Accounts::default();
        };
        let Ok(v) = serde_json::from_str::<Value>(&t) else {
            return Accounts::default();
        };
        let list = v
            .get("accounts")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| {
                        let s =
                            |k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                        let kind = match s("kind").as_str() {
                            "google" => Kind::Google,
                            "caldav" => Kind::CalDav,
                            _ => return None,
                        };
                        let calendars = x
                            .get("calendars")
                            .and_then(Value::as_array)
                            .map(|c| {
                                c.iter()
                                    .map(|l| {
                                        let g = |k: &str| {
                                            l.get(k)
                                                .and_then(Value::as_str)
                                                .unwrap_or("")
                                                .to_string()
                                        };
                                        Link {
                                            remote: g("remote"),
                                            local: g("local"),
                                            name: g("name"),
                                            read_only: l
                                                .get("read_only")
                                                .and_then(Value::as_bool)
                                                .unwrap_or(false),
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        Some(Account {
                            id: s("id"),
                            kind,
                            name: s("name"),
                            url: s("url"),
                            user: s("user"),
                            calendars,
                            on: x.get("on").and_then(Value::as_bool).unwrap_or(true),
                            ignored: x
                                .get("ignored")
                                .and_then(Value::as_array)
                                .map(|a| {
                                    a.iter()
                                        .filter_map(Value::as_str)
                                        .map(str::to_string)
                                        .collect()
                                })
                                .unwrap_or_default(),
                            email: s("email"),
                            suite: s("suite"),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Accounts { list }
    }

    /// Write the accounts to `config_day`.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created or the file cannot be written.
    pub fn save(&self, config_day: &Path) -> std::io::Result<()> {
        let v = json!({
            "v": 1,
            "accounts": self.list.iter().map(|a| json!({
                "id": a.id, "kind": a.kind.name(), "name": a.name, "url": a.url, "user": a.user, "on": a.on, "ignored": a.ignored, "email": a.email, "suite": a.suite,
                "calendars": a.calendars.iter().map(|l| json!({"remote": l.remote, "local": l.local, "name": l.name, "read_only": l.read_only})).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        });
        std::fs::create_dir_all(config_day)?;
        glasslet_shell::paths::write_atomic(
            &Self::file(config_day),
            &(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"),
        )
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Account> {
        self.list
            .iter()
            .find(|a| a.id == id || a.id.starts_with(id))
    }
}

/// What was last agreed with the server for one event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemState {
    pub href: String,
    pub etag: String,
    /// Hash of the local file's text when it last matched the server.
    pub hash: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalState {
    pub token: Option<String>,
    /// By UID.
    pub items: BTreeMap<String, ItemState>,
}

/// One account's state on this PC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// By remote calendar id.
    pub cals: BTreeMap<String, CalState>,
    pub last_ok: i64,
    pub last_error: String,
    /// What kind `last_error` is (shown short and translated).
    pub last_error_kind: crate::engine::ErrorKind,
}

impl State {
    #[must_use]
    pub fn file(state_day: &Path, account: &str) -> PathBuf {
        state_day.join("sync").join(format!("{account}.json"))
    }

    pub fn load(state_day: &Path, account: &str) -> State {
        let Ok(t) = std::fs::read_to_string(Self::file(state_day, account)) else {
            return State::default();
        };
        let Ok(v) = serde_json::from_str::<Value>(&t) else {
            return State::default();
        };
        // Before v2 an event whose UID was already in another calendar here
        // was skipped while the change token moved on, so an incremental
        // listing would never bring it again: list everything once.
        let relist = v.get("v").and_then(Value::as_i64).unwrap_or(0) < 2;
        let cals = v
            .get("cals")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .map(|(k, c)| {
                        let items = c
                            .get("items")
                            .and_then(Value::as_object)
                            .map(|it| {
                                it.iter()
                                    .map(|(uid, i)| {
                                        let s = |k: &str| {
                                            i.get(k)
                                                .and_then(Value::as_str)
                                                .unwrap_or("")
                                                .to_string()
                                        };
                                        (
                                            uid.clone(),
                                            ItemState {
                                                href: s("href"),
                                                etag: s("etag"),
                                                hash: i
                                                    .get("hash")
                                                    .and_then(Value::as_str)
                                                    .and_then(|h| u64::from_str_radix(h, 16).ok())
                                                    .unwrap_or(0),
                                            },
                                        )
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        (
                            k.clone(),
                            CalState {
                                token: c
                                    .get("token")
                                    .and_then(Value::as_str)
                                    .filter(|_| !relist)
                                    .map(str::to_string),
                                items,
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        State {
            cals,
            last_ok: v.get("last_ok").and_then(Value::as_i64).unwrap_or(0),
            last_error: v
                .get("last_error")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            last_error_kind: crate::engine::ErrorKind::parse(
                v.get("last_error_kind")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            ),
        }
    }

    /// Write one account's sync state under `state_day`.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created or the file cannot be written.
    pub fn save(&self, state_day: &Path, account: &str) -> std::io::Result<()> {
        let cals: serde_json::Map<String, Value> = self
            .cals
            .iter()
            .map(|(k, c)| {
                let items: serde_json::Map<String, Value> = c.items.iter().map(|(u, i)| (u.clone(), json!({"href": i.href, "etag": i.etag, "hash": format!("{:016x}", i.hash)}))).collect();
                (k.clone(), json!({"token": c.token, "items": items}))
            })
            .collect();
        let v = json!({"v": 2, "cals": cals, "last_ok": self.last_ok, "last_error": self.last_error, "last_error_kind": self.last_error_kind.code()});
        let f = Self::file(state_day, account);
        if let Some(p) = f.parent() {
            std::fs::create_dir_all(p)?;
        }
        glasslet_shell::paths::write_atomic(
            &f,
            &(serde_json::to_string(&v).unwrap_or_default() + "\n"),
        )
    }
}

/// A stable hash of a text (FNV-1a 64; the same on every run and PC).
#[must_use]
pub fn hash(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    // Line ends do not count (XML answers turn CRLF into LF).
    for b in text.bytes().filter(|b| *b != b'\r') {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let d = std::env::temp_dir().join(format!("glasslet-acc-{}", glasslet_shell::id::new()));
        let mut a = Accounts::default();
        a.list.push(Account {
            id: "a1".into(),
            kind: Kind::CalDav,
            name: "iCloud".into(),
            url: "https://caldav.icloud.com".into(),
            user: "me".into(),
            calendars: vec![Link {
                remote: "r".into(),
                local: "l".into(),
                name: "n".into(),
                read_only: false,
            }],
            on: true,
            ignored: vec!["gone".into()],
            email: "a@b.c".into(),
            suite: "g1".into(),
        });
        a.save(&d).unwrap();
        assert_eq!(Accounts::load(&d), a);
        let mut s = State::default();
        s.cals.entry("r".into()).or_default().items.insert(
            "u".into(),
            ItemState {
                href: "h".into(),
                etag: "\"e\"".into(),
                hash: hash("x"),
            },
        );
        s.save(&d, "a1").unwrap();
        assert_eq!(State::load(&d, "a1"), s);
        assert!(
            !std::fs::read_to_string(Accounts::file(&d))
                .unwrap()
                .contains("password")
        );
        let _ = std::fs::remove_dir_all(d);
    }
}
