//! What the app and the CLI call for the Google Tasks mirror: on, off,
//! status, and one run inside Todo's sync (after the Drive round, under
//! the Suite's sync lock). `gtasks.json` goes to Drive as its own
//! document, carried here (Todo's and Memo's engines never read it).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use glasslet_drive::account;
use glasslet_drive::{Config, Paths, RFile, Remote};
use glasslet_google::http::{NetError, Transport};
use glasslet_todo_core::Roots;

use super::api::{Google, SCOPE, TasksApi};
use super::gstate::GState;
use super::mirror::{self, Env, Opts, Report};
use super::pairs::{self, Pairs};

pub fn file(roots: &Roots) -> PathBuf {
    roots.todo.join(pairs::FILE)
}

fn state_dir(p: &Paths) -> PathBuf {
    crate::service::state_dir(p)
}

/// `gtasks.json` with any sync program's copies of it merged in (the
/// copies go to `trash/conflicts/`). An unreadable file stops the mirror.
pub fn load(roots: &Roots, now: i64) -> Result<Pairs, String> {
    let main = file(roots);
    let mut p = match std::fs::read_to_string(&main) {
        Ok(t) => Pairs::parse(&t).map_err(|e| format!("{}: {e}", main.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Pairs::default(),
        Err(e) => return Err(format!("{}: {e}", main.display())),
    };
    let mut copies = Vec::new();
    for e in std::fs::read_dir(&roots.todo).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("gtasks")
            && name != pairs::FILE
            && name.ends_with(".json")
            && name.to_lowercase().contains("conflict")
            && let Ok(c) = std::fs::read_to_string(e.path()).map_err(|e| e.to_string()).and_then(|t| Pairs::parse(&t))
        {
            p = p.merge(&c, now);
            copies.push(e.path());
        }
    }
    if !copies.is_empty() {
        write(roots, &p).map_err(|e| e.to_string())?;
        let dir = roots.trash().join("conflicts");
        for c in copies {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::rename(&c, dir.join(c.file_name().unwrap_or_default()));
        }
    }
    Ok(p)
}

pub fn write(roots: &Roots, p: &Pairs) -> std::io::Result<()> {
    glasslet_shell::paths::write_atomic(&file(roots), &p.to_text())
}

fn props() -> BTreeMap<String, String> {
    BTreeMap::from([("k".to_string(), pairs::KIND.to_string())])
}

/// Drive's copy (twins merged): the file to update and its text.
pub fn pull(remote: &mut dyn Remote, now: i64) -> Result<(Option<RFile>, Vec<RFile>, Pairs, String), NetError> {
    let mut docs: Vec<RFile> = remote.list()?.into_iter().filter(|f| f.name == pairs::DOC && f.props.get("k").map(String::as_str) == Some(pairs::KIND)).collect();
    docs.sort_by(|a, b| a.id.cmp(&b.id));
    let mut p = Pairs::default();
    let mut first_text = String::new();
    for (i, f) in docs.iter().enumerate() {
        let t = remote.download(&f.id)?;
        let d = Pairs::parse(&t).map_err(|e| NetError::Parse(format!("{}: {e}", pairs::DOC)))?;
        if i == 0 {
            first_text = t;
        }
        p = p.merge(&d, now);
    }
    let mut it = docs.into_iter();
    let first = it.next();
    Ok((first, it.collect(), p, first_text))
}

/// Puts the merged pairs on Drive when they differ; twins go after.
pub fn push(remote: &mut dyn Remote, doc: Option<&RFile>, twins: &[RFile], p: &Pairs, before: &str) -> Result<(), NetError> {
    let text = p.to_text();
    match doc {
        Some(f) if text != before => {
            remote.update(&f.id, None, &BTreeMap::new(), Some(&text))?;
        }
        Some(_) => {}
        None => {
            remote.create(pairs::DOC, &props(), &text)?;
        }
    }
    for t in twins {
        remote.delete(&t.id)?;
    }
    Ok(())
}

/// One mirror run with pairs carried through Drive (`remote`), or kept on
/// this PC only (`None`: the Drive sync of tasks is off, so another PC's
/// pairs name tasks this PC does not have). The caller holds the sync lock
/// and has just finished a clean Drive round, when there is one.
pub fn run_with(roots: &Roots, dir: &Path, api: &mut dyn TasksApi, mut remote: Option<&mut dyn Remote>, o: &Opts, env: &mut Env) -> Report {
    let mut st = GState::load(dir);
    // The first run backs up the data folder before it changes anything
    // (TODO-SYNC-DESIGN §7.3); no backup, no run.
    if !st.backed_up
        && let Some(b) = &o.backup_root
    {
        if let Err(e) = back_up_all(b, &roots.todo, o.now) {
            return Report { errors: vec![format!("could not back up the tasks before the first Google Tasks sync: {e}")], ..Report::default() };
        }
        st.backed_up = true;
    }
    let mut local = match load(roots, o.now) {
        Ok(p) => p,
        Err(e) => return Report { errors: vec![format!("could not read the Google Tasks pairs: {e}")], ..Report::default() },
    };
    let mut notes = Vec::new();
    // Another Google account: the old account's ids name nothing there, so
    // the pairs and state start over (a first import; the old pairs are in
    // the backup). Local tasks are not touched.
    if !o.account.is_empty() && st.account != o.account {
        if !st.account.is_empty() {
            if let Some(b) = &o.backup_root
                && let Ok(t) = std::fs::read_to_string(file(roots))
                && let Err(e) = crate::backup::keep(b, &roots.todo, &file(roots), &t, o.now)
            {
                return Report { errors: vec![format!("could not back up the Google Tasks pairs: {e}")], ..Report::default() };
            }
            notes.push(format!("signed in as {}: Google Tasks starts over for this account", o.account));
            local = Pairs::default();
            st = GState { slow_ms: st.slow_ms, only: st.only.clone(), backed_up: st.backed_up, day: st.day.clone(), day_requests: st.day_requests, ..GState::default() };
        }
        st.account = o.account.clone();
    }
    let mut shared = None;
    if let Some(remote) = remote.as_deref_mut() {
        let (doc, twins, there, before) = match pull(remote, o.now) {
            Ok(x) => x,
            Err(e) => return Report { auth: account::is_auth(&e), errors: vec![format!("Drive (Google Tasks pairs): {e}")], ..Report::default() },
        };
        local = local.merge(&there, o.now);
        shared = Some((doc, twins, before));
    }
    let mut save_err = None;
    let mut save = |s: &GState, p: &Pairs| {
        if let Err(e) = write(roots, p).and_then(|_| s.save(dir)) {
            save_err = Some(e.to_string());
        }
    };
    save(&st, &local);
    let mut r = mirror::mirror(roots, api, &mut local, &mut st, &mut save, o, env);
    r.notes.splice(0..0, notes);
    if let Some(e) = save_err {
        r.errors.push(format!("could not save the Google Tasks state: {e}"));
    }
    if let (Some(remote), Some((doc, twins, before))) = (remote, shared)
        && let Err(e) = push(remote, doc.as_ref(), &twins, &local, &before)
    {
        r.errors.push(format!("Drive (Google Tasks pairs): {e}"));
    }
    r
}

/// The real run: Google Tasks over `t` with the Suite's sign-in. Turns the
/// mirror off (with a note) when Google no longer takes the sign-in.
/// `remote` carries the pairs (`None` when the Drive sync of tasks is off).
pub fn run(p: &Paths, roots: &Roots, remote: Option<&mut dyn Remote>, t: &dyn Transport, now: i64, allow_deletes: bool) -> Report {
    let c = Config::load(p);
    if !c.scopes.iter().any(|s| s == SCOPE) {
        let note = "Google Tasks access was not granted; sign in again from the mirror's setting".to_string();
        let _ = set_off(p, &note);
        return Report { off: Some(note), ..Report::default() };
    }
    let source = match account::token_source(p) {
        Ok(s) => s,
        Err(e) => return Report { auth: true, errors: vec![e.to_string()], ..Report::default() },
    };
    let mut api = Google::new(t, Box::new(source));
    let mut clock = glasslet_shell::time::now_ms;
    let mut sleep = |ms: i64| std::thread::sleep(std::time::Duration::from_millis(ms.max(0) as u64));
    let mut env = Env { clock: &mut clock, sleep: &mut sleep };
    let o = Opts { allow_deletes, account: c.email.clone(), backup_root: Some(crate::backup::root(&p.state_root)), ..Opts::new(now) };
    let r = run_with(roots, &state_dir(p), &mut api, remote, &o, &mut env);
    if let Some(note) = &r.off {
        let _ = set_off(p, note);
    }
    r
}

/// Every `.json` file of the data folder into the backup (§7.3).
fn back_up_all(root: &Path, data: &Path, now: i64) -> std::io::Result<()> {
    fn walk(root: &Path, data: &Path, dir: &Path, now: i64) -> std::io::Result<()> {
        let rd = match std::fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        for e in rd {
            let path = e?.path();
            if path.is_dir() {
                walk(root, data, &path, now)?;
            } else if path.extension().is_some_and(|x| x == "json") {
                let t = std::fs::read_to_string(&path)?;
                crate::backup::keep(root, data, &path, &t, now)?;
            }
        }
        Ok(())
    }
    walk(root, data, data, now)
}

pub(super) fn set_off(p: &Paths, note: &str) -> Result<(), String> {
    let mut c = Config::load(p);
    c.gtasks = false;
    // Google refused this sign-in for Tasks: what this PC knows of the
    // scope is wrong, so turning it on again asks Google (agy 2차 #6a).
    c.scopes.retain(|s| s != SCOPE);
    c.save(p)?;
    let dir = state_dir(p);
    let mut st = GState::load(&dir);
    st.off_note = note.to_string();
    st.save(&dir).map_err(|e| e.to_string())
}

/// Signs in again with Google Tasks access added (opens the browser).
pub fn sign_in(p: &Paths, open: &dyn Fn(&str)) -> Result<String, String> {
    account::sign_in(p, None, &[SCOPE], open)
}

/// [`sign_in`] that ends as soon as `cancel` is set.
pub fn sign_in_until(p: &Paths, open: &dyn Fn(&str), cancel: &std::sync::atomic::AtomicBool) -> Result<String, String> {
    account::sign_in_until(p, None, &[SCOPE], open, cancel)
}

/// Has the sign-in Tasks access (as far as this PC knows).
pub fn has_scope(p: &Paths) -> bool {
    Config::load(p).scopes.iter().any(|s| s == SCOPE)
}

/// Turns the mirror on (`only`: these Glasslet lists; empty = all) or off.
/// Off leaves Google Tasks and `gtasks.json` as they are, so turning it
/// on again never makes items twice. The Drive sync of tasks is left as it
/// is: the mirror also runs without it (S9).
pub fn set_on(p: &Paths, on: bool, only: &[String]) -> Result<(), String> {
    let mut c = Config::load(p);
    if on {
        if !c.google {
            return Err("Google sync is off on this PC (glasslet-cli sync google)".into());
        }
        if !c.scopes.iter().any(|s| s == SCOPE) {
            return Err("the sign-in has no Google Tasks access yet".into());
        }
    }
    c.gtasks = on;
    c.save(p)?;
    let dir = state_dir(p);
    let mut st = GState::load(&dir);
    if on {
        st.off_note.clear();
        st.lists_off.clear();
        st.only = if only.is_empty() { None } else { Some(only.iter().cloned().collect::<BTreeSet<_>>()) };
    }
    st.save(&dir).map_err(|e| e.to_string())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub on: bool,
    pub scope: bool,
    pub last_ok: i64,
    pub last_error: String,
    pub off_note: String,
    pub pairs: usize,
    pub lists: usize,
    pub only: Option<Vec<String>>,
    pub lists_off: Vec<String>,
    pub more: bool,
}

pub fn status(p: &Paths) -> Status {
    let c = Config::load(p);
    let st = GState::load(&state_dir(p));
    let pr = crate::service::roots(p).and_then(|r| load_quiet(&r)).unwrap_or_default();
    Status {
        on: c.google && c.gtasks,
        scope: c.scopes.iter().any(|s| s == SCOPE),
        last_ok: st.last_ok,
        last_error: st.last_error,
        off_note: st.off_note,
        pairs: pr.tasks.len(),
        lists: pr.lists.len(),
        only: st.only.map(|o| o.into_iter().collect()),
        lists_off: st.lists_off.into_values().collect(),
        more: st.more,
    }
}

fn load_quiet(r: &Roots) -> Option<Pairs> {
    Pairs::parse(&std::fs::read_to_string(file(r)).ok()?).ok()
}

/// Folded lists for a line: "Work", or "My Tasks → 할일" when the names differ.
pub fn joined_names(j: &[(String, String)]) -> String {
    j.iter().map(|(from, to)| if from.trim().to_lowercase() == to.trim().to_lowercase() { to.clone() } else { format!("{from} → {to}") }).collect::<Vec<_>>().join(", ")
}

pub fn line(r: &Report) -> String {
    let mut s = format!("Google Tasks ↑{} ↓{}", r.sent, r.received);
    if r.to_trash > 0 {
        s += &format!(" · to trash {}", r.to_trash);
    }
    if r.aside > 0 {
        s += &format!(" · kept aside {}", r.aside);
    }
    if !r.lists_taken.is_empty() {
        s += &format!(" · lists from Google {}", r.lists_taken.len());
        let joined: Vec<&str> = r.lists_taken.iter().filter(|(_, j)| *j).map(|(t, _)| t.as_str()).collect();
        if !joined.is_empty() {
            s += &format!(" (joined by name: {})", joined.join(", "));
        }
    }
    if !r.lists_joined.is_empty() {
        s += &format!(" · lists joined: {}", joined_names(&r.lists_joined));
    }
    if r.more {
        s += " · more next sync";
    }
    if let Some(b) = &r.blocked {
        s += &format!(" · stopped: {b}");
    }
    if let Some(o) = &r.off {
        s += &format!(" · {o}");
    }
    for n in &r.notes {
        s += &format!(" · {n}");
    }
    for e in &r.errors {
        s += &format!(" · {e}");
    }
    s
}

pub fn json(r: &Report) -> serde_json::Value {
    serde_json::json!({
        "sent": r.sent, "received": r.received, "created_there": r.created_there, "created_here": r.created_here,
        "deleted_there": r.deleted_there, "to_trash": r.to_trash, "aside": r.aside, "more": r.more, "blocked": r.blocked,
        "off": r.off, "auth": r.auth, "notes": r.notes, "errors": r.errors, "requests": r.requests,
        "lists_joined": r.lists_joined.iter().map(|(from, to)| serde_json::json!({"list": from, "into": to})).collect::<Vec<_>>(),
        "lists_taken": r.lists_taken.iter().map(|(t, joined)| serde_json::json!({"title": t, "joined": joined})).collect::<Vec<_>>(),
        "placed_there": r.placed_there, "placed_here": r.placed_here,
    })
}
