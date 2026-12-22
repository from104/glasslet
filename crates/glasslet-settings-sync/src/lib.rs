//! Every app's settings and histories over Google Drive
//! (docs/SUITE-SYNC-DESIGN.md). Each document is merged three ways
//! against the last sync (settings key by key, histories entry by entry);
//! this PC's window places and the like never leave it.

use glasslet_num::to_int;
pub mod auto;
pub mod history;
pub mod local;
pub mod merge;
pub mod panel;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use glasslet_drive::{Config, PartReport, Paths, RFile, Remote};
use glasslet_google::hash::md5_hex;
use glasslet_google::http::NetError;
use serde_json::{Map, Value, json};

/// How a document merges.
#[derive(Clone, Copy, Debug)]
pub enum Form {
    /// JSON settings, key by key; `device` (JSON pointers) stay on this PC.
    Prefs { device: &'static [&'static str] },
    /// JSON settings where only `only` (JSON pointers) sync; the rest of
    /// the file is this PC's (Memo: window places of every memo).
    Keys { only: &'static [&'static str] },
    /// Calc's history CSV, entry by entry.
    CalcHistory,
}

#[derive(Clone, Copy, Debug)]
pub struct Doc {
    /// Relative to the config root; on Drive `cfg/<file>`.
    pub file: &'static str,
    pub form: Form,
    /// The app's write lock folder (relative to the config root), held
    /// while this PC's file is written: the app saves under it too.
    pub lock: Option<&'static str>,
}

/// Every document that syncs. An app is listed only once it reads its
/// file again when another program changes it (SUITE-SYNC-DESIGN §6).
pub const DOCS: &[Doc] = &[
    // Week start, 24-hour clock, date style: the Suite's own.
    Doc {
        file: "shared.json",
        form: Form::Prefs { device: &[] },
        lock: None,
    },
    Doc {
        file: "calc/settings.json",
        form: Form::Prefs {
            device: &[
                "/glasslet/x",
                "/glasslet/y",
                "/glasslet/width",
                "/glasslet/height",
                "/glasslet/historyOpen",
                "/glasslet/formulaDraft",
                "/glasslet/glassOpacity",
                "/settings/alwaysOnTop",
                "/calc/isShiftLocked",
                "/calc/currentNumber",
                "/calc/records",
                "/ui/currentTab",
            ],
        },
        lock: Some("calc"),
    },
    Doc {
        file: "calc/history.csv",
        form: Form::CalcHistory,
        lock: Some("calc"),
    },
    // Clock reads its settings again when changed (absorb_settings) and
    // saves under the clock/ lock. Alarms (reminders/clock.json, a file
    // the Suite shares) come later.
    Doc {
        file: "clock/settings.json",
        form: Form::Prefs {
            device: &[
                "/size",
                "/pos",
                "/onTop",
                "/tab",
                "/alpha",
                "/autostart",
                "/updateCheck",
                "/ringHere",
                "/noTrayTold",
            ],
        },
        lock: Some("clock"),
    },
    // Memo reads these again when changed (absorb_prefs) and saves under
    // the memo/ lock.
    Doc {
        file: "memo/settings.json",
        form: Form::Keys {
            only: &[
                "/lang",
                "/view",
                "/motion",
                "/renameWithTitle",
                "/list/tint",
            ],
        },
        lock: Some("memo"),
    },
    // Day and Todo read these again when changed and save under their
    // config folder's lock (local::SettingsFile). Window glass, on-top, the
    // data folder, the view shown and the calendars hidden are this PC's
    // (calendars differ by PC); accounts and tokens are never in the file.
    Doc {
        file: "day/settings.json",
        form: Form::Prefs {
            device: &["/alpha", "/onTop", "/data_dir", "/view", "/hidden"],
        },
        lock: Some("day"),
    },
    Doc {
        file: "todo/settings.json",
        form: Form::Prefs {
            device: &["/data_dir"],
        },
        lock: Some("todo"),
    },
];

/// Days a replaced file is kept in the backup folder.
const BACKUP_DAYS: i64 = 30;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub up: Vec<String>,
    pub down: Vec<String>,
    /// Not readable here (left alone).
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
    pub auth: bool,
    /// Stopped because the network could not be reached.
    pub offline: bool,
}

impl Report {
    #[must_use]
    pub fn ok(&self) -> bool {
        self.errors.is_empty() && !self.auth
    }
}

/// The last sync's text of every document (`<state>/settings/state.json`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub account: String,
    pub base: BTreeMap<String, String>,
    /// The base before this PC's last upload of each document: the right
    /// base when another PC's upload raced ours (see `lost`).
    pub prev: BTreeMap<String, String>,
    pub last_ok: i64,
    pub last_error: String,
}

impl State {
    fn file(dir: &Path) -> PathBuf {
        dir.join("state.json")
    }
    pub fn load(dir: &Path) -> State {
        let v: Value = std::fs::read_to_string(Self::file(dir))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let map = |k: &str| -> BTreeMap<String, String> {
            v.get(k)
                .and_then(Value::as_object)
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                        .collect()
                })
                .unwrap_or_default()
        };
        State {
            account: v
                .get("account")
                .and_then(Value::as_str)
                .unwrap_or("")
                .into(),
            base: map("base"),
            prev: map("prev"),
            last_ok: v.get("lastOk").and_then(Value::as_i64).unwrap_or(0),
            last_error: v
                .get("lastError")
                .and_then(Value::as_str)
                .unwrap_or("")
                .into(),
        }
    }
    /// Write the sync settings to `dir`.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created or the file cannot be written.
    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let base: Map<String, Value> = self
            .base
            .iter()
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect();
        let prev: Map<String, Value> = self
            .prev
            .iter()
            .map(|(k, v)| (k.clone(), json!(v)))
            .collect();
        let v = json!({"v": 1, "account": self.account, "base": base, "prev": prev, "lastOk": self.last_ok, "lastError": self.last_error});
        let f = Self::file(dir);
        glasslet_shell::paths::write_atomic(
            &f,
            &(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"),
        )?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

/// The `h` property for writing over `it`: its MD5 (8 digits) first, then
/// its own history, ten at most.
fn history_after(it: &RFile) -> BTreeMap<String, Option<String>> {
    let mut v: Vec<String> = vec![it.md5.chars().take(8).collect()];
    for x in it
        .props
        .get("h")
        .map_or("", String::as_str)
        .split(',')
        .filter(|x| x.len() == 8)
    {
        if !v.iter().any(|y| y == x) {
            v.push(x.to_string());
        }
    }
    v.truncate(10);
    BTreeMap::from([("h".to_string(), Some(v.join(",")))])
}

fn in_history(it: &RFile, text: &str) -> bool {
    let m = md5_hex(text.as_bytes());
    it.md5 == m
        || it
            .props
            .get("h")
            .is_some_and(|h| h.split(',').any(|x| x.len() == 8 && m.starts_with(x)))
}

/// Drive's version was written by a PC that never saw `base` (this PC's
/// last synced text).
fn lost(it: &RFile, base: &str) -> bool {
    it.props.contains_key("h") && !in_history(it, base)
}

fn props() -> BTreeMap<String, String> {
    BTreeMap::from([("k".to_string(), "cfg".to_string())])
}

/// What a document's synced part is now, as text (the form on Drive).
fn project(doc: &Doc, text: &str) -> Option<String> {
    match doc.form {
        Form::Prefs { device } => {
            let v: Value = serde_json::from_str(text).ok()?;
            if !v.is_object() {
                return None;
            }
            let mut p = merge::strip(&v, device);
            // Calc writes the system language as `locale` while it follows
            // the system: that is this PC's, not a choice.
            if doc.file == "calc/settings.json"
                && v.pointer("/settings/useSystemLocale")
                    .and_then(Value::as_bool)
                    == Some(true)
            {
                p = merge::strip(&p, &["/settings/locale"]);
            }
            Some(merge::canon(&p))
        }
        Form::Keys { only } => {
            let v: Value = serde_json::from_str(text).ok()?;
            Some(merge::canon(&merge::pick(&v, only)))
        }
        Form::CalcHistory => Some(history::to_doc(&history::from_doc(text)?)),
    }
}

/// Merge three projections; returns the merged projection.
fn merge_doc(doc: &Doc, base: Option<&str>, here: &str, there: &str) -> Option<String> {
    match doc.form {
        Form::Prefs { .. } | Form::Keys { .. } => {
            let b = base.and_then(|b| serde_json::from_str::<Value>(b).ok());
            let (h, t): (Value, Value) = (
                serde_json::from_str(here).ok()?,
                serde_json::from_str(there).ok()?,
            );
            Some(merge::canon(&merge::merge(b.as_ref(), &h, &t)))
        }
        Form::CalcHistory => {
            let b = base.and_then(history::from_doc);
            Some(history::to_doc(&history::merge(
                b.as_deref(),
                &history::from_doc(here)?,
                &history::from_doc(there)?,
            )))
        }
    }
}

/// This PC's file with the merged projection in it.
fn apply(doc: &Doc, local: Option<&str>, merged: &str) -> Option<String> {
    match doc.form {
        Form::Prefs { .. } | Form::Keys { .. } => {
            let m: Value = serde_json::from_str(merged).ok()?;
            let full = match local {
                Some(l) => merge::overlay(&serde_json::from_str(l).ok()?, &m),
                None => m,
            };
            Some(serde_json::to_string_pretty(&full).ok()? + "\n")
        }
        Form::CalcHistory => {
            let here = local.and_then(history::from_doc).unwrap_or_default();
            Some(history::to_csv_ids(&history::renumber(
                &here,
                history::from_doc(merged)?,
            )))
        }
    }
}

/// Write this PC's file if it is still `was` (under the app's lock),
/// keeping the old one in the backup folder. False: changed meanwhile.
fn write_local(
    config_root: &Path,
    backup: &Path,
    doc: &Doc,
    was: Option<&str>,
    text: &str,
) -> std::io::Result<bool> {
    let _lock = match doc.lock {
        Some(d) => match glasslet_shell::paths::DirLock::try_acquire_for(
            &config_root.join(d),
            Duration::from_secs(2),
        )? {
            Some(l) => Some(l),
            None => return Ok(false), // the app is saving: next time
        },
        None => None,
    };
    let f = config_root.join(doc.file);
    let now = std::fs::read_to_string(&f).ok();
    if now.as_deref() != was {
        return Ok(false);
    }
    if let Some(old) = &now {
        let date: String = glasslet_shell::time::datetime(glasslet_shell::time::now_ms())
            .chars()
            .take(10)
            .collect();
        let b = backup.join(&date).join(doc.file);
        if let Some(d) = b.parent() {
            std::fs::create_dir_all(d)?;
        }
        glasslet_shell::paths::write_atomic(&b, old)?;
    }
    glasslet_shell::paths::write_atomic(&f, text)?;
    Ok(true)
}

fn prune_backups(backup: &Path) {
    let Ok(rd) = std::fs::read_dir(backup) else {
        return;
    };
    let cut = glasslet_shell::time::now_ms() - BACKUP_DAYS * 86_400_000;
    for e in rd.flatten() {
        if e.metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .is_some_and(|d| to_int::<i64>(d.as_millis()) < cut)
        {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// One sync of every document in `docs`. `state_dir` holds the state and
/// the backups. Network errors stop the run (what is done is kept).
pub fn sync(
    config_root: &Path,
    state_dir: &Path,
    docs: &[Doc],
    r: &mut dyn Remote,
    account: &str,
    now: i64,
) -> Report {
    let mut st = State::load(state_dir);
    if st.account != account {
        // Another account: a first sync (Drive's values win, nothing lost).
        st = State {
            account: account.into(),
            ..State::default()
        };
    }
    let mut rep = Report::default();
    let backup = state_dir.join("backup");
    let out = run(config_root, &backup, docs, r, &mut st, state_dir, &mut rep);
    if let Err(e) = out {
        if matches!(e, NetError::Auth(_)) {
            rep.auth = true;
        }
        rep.offline = e.is_offline();
        rep.errors.push(e.to_string());
    }
    if rep.ok() {
        st.last_ok = now;
        st.last_error.clear();
    } else {
        st.last_error = rep.errors.first().cloned().unwrap_or_default();
        log::warn!("settings sync: {}", rep.errors.join("; "));
    }
    if let Err(e) = st.save(state_dir) {
        rep.errors
            .push(format!("could not save the sync state: {e}"));
    }
    prune_backups(&backup);
    rep
}

/// Our items on Drive, one per name (the smallest id when two PCs made one
/// at once).
fn our_items(r: &mut dyn Remote) -> Result<BTreeMap<String, RFile>, NetError> {
    let mut items: BTreeMap<String, RFile> = BTreeMap::new();
    for f in r.list()? {
        if f.props.get("k").map(String::as_str) != Some("cfg") || f.props.contains_key("gone") {
            continue;
        }
        let keep = items.get(&f.name).is_none_or(|old| f.id < old.id);
        if keep {
            items.insert(f.name.clone(), f);
        }
    }
    Ok(items)
}

/// A document's file here.
enum LocalFile {
    Missing,
    Text(String),
    /// To be left alone (noted in the report).
    Skip,
}

/// Reads a document's file, noting what is skipped in `rep`.
fn read_local(path: &Path, doc: &Doc, rep: &mut Report) -> LocalFile {
    match std::fs::read(path) {
        Ok(b) => {
            if let Ok(t) = String::from_utf8(b) {
                LocalFile::Text(t)
            } else {
                rep.skipped.push(doc.file.into());
                LocalFile::Skip
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => LocalFile::Missing,
        Err(e) => {
            rep.errors.push(format!("{}: {e}", doc.file));
            LocalFile::Skip
        }
    }
}

fn run(
    config_root: &Path,
    backup: &Path,
    docs: &[Doc],
    r: &mut dyn Remote,
    st: &mut State,
    state_dir: &Path,
    rep: &mut Report,
) -> Result<(), NetError> {
    let mut items = our_items(r)?;
    for doc in docs {
        let name = format!("cfg/{}", doc.file);
        let f = config_root.join(doc.file);
        let local = match read_local(&f, doc, rep) {
            LocalFile::Skip => continue,
            LocalFile::Missing => None,
            LocalFile::Text(t) => Some(t),
        };
        let here = match &local {
            Some(t) => {
                if let Some(p) = project(doc, t) {
                    Some(p)
                } else {
                    rep.skipped.push(doc.file.into());
                    continue;
                }
            }
            None => None,
        };
        let remote = items.get(&name).cloned();
        let there = match &remote {
            Some(it) => {
                let t = r.download(&it.id)?;
                if !it.md5.is_empty() && md5_hex(t.as_bytes()) != it.md5 {
                    rep.errors.push(format!(
                        "{}: download did not match Drive's checksum",
                        doc.file
                    ));
                    continue;
                }
                // Drive's text through the same lens (a newer app's device
                // keys or an older form never reach this PC's file).
                if let Some(p) = project(doc, &t) {
                    Some(p)
                } else {
                    rep.skipped.push(doc.file.into());
                    continue;
                }
            }
            None => None,
        };
        let mut base = st.base.get(doc.file).cloned();
        // Two uploads at once: Drive's writer never saw this PC's last
        // upload. Merge against the version both built on (or as a first
        // sync when that is unknown), never "only Drive changed".
        if let (Some(it), Some(b)) = (&remote, &base)
            && lost(it, b)
        {
            base = st.prev.get(doc.file).filter(|p| in_history(it, p)).cloned();
        }
        let merged = match (&here, &there) {
            (None, None) => continue,
            (Some(h), None) => h.clone(),
            (None, Some(t)) => t.clone(),
            (Some(h), Some(t)) => {
                if let Some(m) = merge_doc(doc, base.as_deref(), h, t) {
                    m
                } else {
                    rep.skipped.push(doc.file.into());
                    continue;
                }
            }
        };
        // The merge through the lens again (a key the merge kept that the
        // lens drops, such as Calc's system locale).
        let Some(merged) = project(doc, &merged) else {
            rep.skipped.push(doc.file.into());
            continue;
        };
        // Drive first: if it changed meanwhile nothing is written anywhere
        // and the next run merges again (a local write with an old base
        // could later undo another PC's change).
        if there.as_deref() != Some(merged.as_str()) {
            if let Some(it) = &remote {
                // No If-Match on Drive: look again just before.
                let now = r.get(&it.id)?;
                if now.as_ref().map(|x| x.md5.as_str()) != Some(it.md5.as_str()) {
                    continue;
                }
                r.update(&it.id, None, &history_after(it), Some(&merged))?;
            } else {
                let made = r.create(&name, &props(), &merged)?;
                items.insert(name.clone(), made);
            }
            rep.up.push(doc.file.into());
            if let Some(b) = &base {
                st.prev.insert(doc.file.into(), b.clone());
            }
        }
        // This PC. If the app wrote meanwhile, its file wins here and goes
        // up next run against this base (the app merges on save).
        if here.as_deref() != Some(merged.as_str()) {
            let Some(text) = apply(doc, local.as_deref(), &merged) else {
                rep.skipped.push(doc.file.into());
                continue;
            };
            match write_local(config_root, backup, doc, local.as_deref(), &text) {
                Ok(true) => rep.down.push(doc.file.into()),
                Ok(false) => {}
                Err(e) => rep.errors.push(format!("{}: {e}", doc.file)),
            }
        }
        st.base.insert(doc.file.into(), merged);
        let _ = st.save(state_dir);
    }
    Ok(())
}

/// The settings part of `glasslet-cli sync` and the apps' sync loops.
pub struct SettingsPart;

impl glasslet_drive::Part for SettingsPart {
    fn name(&self) -> &'static str {
        "settings"
    }
    fn on(&self, c: &Config) -> bool {
        c.settings
    }
    fn clear(&self, p: &Paths) {
        clear_state(p);
    }
    fn status(&self, p: &Paths) -> Value {
        let st = State::load(&p.state("settings"));
        json!({"last_ok": st.last_ok, "last_error": st.last_error, "docs": st.base.keys().collect::<Vec<_>>()})
    }
    fn run(&self, p: &Paths, _allow_deletes: bool) -> PartReport {
        let r = sync_now(p);
        let line = match &r {
            Ok(r) if r.ok() => format!(
                "↑{} ↓{}{}",
                r.up.len(),
                r.down.len(),
                if r.skipped.is_empty() {
                    String::new()
                } else {
                    format!(" · left alone: {}", r.skipped.join(", "))
                }
            ),
            Ok(r) => r.errors.join("; "),
            Err(e) => e.clone(),
        };
        match r {
            Ok(r) => PartReport {
                line,
                json: json!({"up": r.up, "down": r.down, "skipped": r.skipped, "errors": r.errors}),
                ok: r.ok(),
                blocked: false,
                auth: r.auth,
            },
            Err(e) => PartReport {
                line,
                json: json!({"error": e}),
                ok: false,
                ..PartReport::default()
            },
        }
    }
}

/// Forget the last sync (after signing out: the next sign-in is a first
/// sync, Drive's values first).
pub fn clear_state(p: &Paths) {
    let _ = std::fs::remove_file(State::file(&p.state("settings")));
}

/// Sync every document now with the signed-in account.
///
/// # Errors
///
/// A message when sync is off, no one is signed in, or a part's sync fails.
pub fn sync_now(p: &Paths) -> Result<Report, String> {
    let c = Config::load(p);
    if !c.google || !c.settings {
        return Err("settings sync is off (glasslet-cli sync settings on)".into());
    }
    let _lock = glasslet_drive::account::lock(p)?;
    let t = glasslet_google::http::Ureq::default();
    let now = glasslet_shell::time::now_ms();
    let mut d = match glasslet_drive::account::drive(p, &t, now) {
        Ok(d) => d,
        Err(glasslet_drive::account::Need::SignIn) => {
            return Ok(Report {
                auth: true,
                errors: vec!["no saved Google sign-in on this PC".into()],
                ..Report::default()
            });
        }
        Err(e) => return Err(e.to_string()),
    };
    Ok(sync(
        &p.config_root,
        &p.state("settings"),
        DOCS,
        &mut d,
        &c.email,
        now,
    ))
}

#[cfg(test)]
mod tests;
