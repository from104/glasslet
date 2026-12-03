//! What the app, `glasslet-cli todo sync` and `glasslet-cli sync` call:
//! sync now, status, on and off (TODO-SYNC-DESIGN §11, §14). Signing in
//! is the Suite's (`glasslet_drive::account`): one sign-in for every app.

use std::path::PathBuf;
use std::time::Duration;

use glasslet_drive::account::{self, Need};
use glasslet_drive::{Config, Paths};
use glasslet_google::http::Ureq;
use glasslet_todo_core::Roots;

use crate::engine::{self, Opts, Report};
use crate::state::State;

/// Todo's lock is waited for this long (the app may be saving).
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// Where Todo's sync state lives (`<state>/todo`).
pub fn state_dir(p: &Paths) -> PathBuf {
    p.state("todo")
}

/// Todo's data folder for these sync places (a scratch `--config-dir`
/// moves it under that folder, like every other Todo command).
pub fn roots(p: &Paths) -> Option<Roots> {
    let default = Paths::default_places().is_some_and(|d| d.config_root == p.config_root);
    if default { Roots::resolve(None) } else { Roots::resolve_with(Some(&p.config_root), None) }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Google sync on and Todo part of it.
    pub on: bool,
    pub email: String,
    pub signed_in: bool,
    pub has_client: bool,
    pub last_ok: i64,
    pub last_error: String,
    /// Documents tracked on Drive.
    pub docs: usize,
    pub frozen: Vec<String>,
    /// Losing values kept so far.
    pub aside: usize,
}

/// Reads the keychain: not on a UI thread.
pub fn status(p: &Paths) -> Status {
    let s = account::status(p);
    let st = State::load(&state_dir(p));
    Status { on: s.config.google && s.config.todo, email: s.config.email, signed_in: s.signed_in, has_client: s.has_client, last_ok: st.last_ok, last_error: st.last_error, docs: st.docs.len(), frozen: st.frozen, aside: st.aside }
}

/// Turns Todo's part of Drive sync on or off (the sign-in stays).
pub fn set_on(p: &Paths, on: bool) -> Result<(), String> {
    let mut c = Config::load(p);
    c.todo = on;
    c.save(p)
}

/// Forgets the last-sync state (signing out): the next sync is a first
/// one, a union. The account is kept, so signing in as someone else still
/// asks first. Nothing in the data folder or on Drive changes.
pub fn clear(p: &Paths) {
    let d = state_dir(p);
    let mut st = State::load(&d);
    st.forget_docs(&d);
    let keep = State { account: st.account, root: st.root, ..State::default() };
    let _ = keep.save(&d);
}

/// Sync now (the Suite's sync lock held for the whole run), the Google
/// Tasks mirror included when it is on.
pub fn sync_now(p: &Paths, allow_deletes: bool, join_account: bool) -> Result<Report, String> {
    sync_all(p, allow_deletes, join_account).map(|(r, _)| r)
}

/// [`sync_now`] with the mirror's report (`None`: the mirror did not run).
/// The mirror runs only after a Drive round that got to the end with
/// nothing frozen or stopped (TODO-SYNC-DESIGN §12.3 step 0), and the
/// Drive round runs once more when the mirror changed this PC.
pub fn sync_all(p: &Paths, allow_deletes: bool, join_account: bool) -> Result<(Report, Option<crate::gtasks::Report>), String> {
    let c = Config::load(p);
    if !c.google {
        return Err("Google sync is off on this PC (glasslet-cli sync google)".into());
    }
    if !c.todo {
        return Err("Google Drive sync of tasks is off (glasslet-cli todo sync on)".into());
    }
    let roots = roots(p).ok_or("no data folder")?;
    let _lock = account::lock(p)?;
    let t = Ureq::default();
    let now = glasslet_shell::time::now_ms();
    let mut d = match account::drive(p, &t, now) {
        Ok(d) => d,
        Err(Need::SignIn) => return Ok((Report { auth: true, errors: vec![Need::SignIn.to_string()], ..Report::default() }, None)),
        Err(e) => return Err(e.to_string()),
    };
    let mut r = drive_round(p, &roots, &mut d, &c, now, allow_deletes, join_account);
    let mut m = None;
    if mirror_may_run(&c, &r) {
        let mr = crate::gtasks::service::run(p, &roots, &mut d, &t, glasslet_shell::time::now_ms(), allow_deletes);
        if mr.changed_here {
            let r2 = drive_round(p, &roots, &mut d, &c, glasslet_shell::time::now_ms(), allow_deletes, join_account);
            r.up += r2.up;
            r.down += r2.down;
            r.to_trash += r2.to_trash;
            r.purged += r2.purged;
            r.changed = true;
            r.aside.extend(r2.aside);
            r.frozen.extend(r2.frozen);
            r.blocked = r.blocked.or(r2.blocked);
            r.can_allow |= r2.can_allow;
            r.auth |= r2.auth;
            r.clock = r.clock.or(r2.clock);
            r.errors.extend(r2.errors);
        }
        m = Some(mr);
    }
    Ok((r, m))
}

/// The mirror runs only after a Drive round that got to the end: nothing
/// stopped, frozen or failed (§12.3 step 0), so it never writes Google
/// from stale pairs or tasks.
pub fn mirror_may_run(c: &Config, r: &Report) -> bool {
    c.gtasks && r.ok() && r.frozen.is_empty() && !r.join && r.blocked.is_none()
}

fn drive_round(p: &Paths, roots: &Roots, d: &mut dyn glasslet_drive::Remote, c: &Config, now: i64, allow_deletes: bool, join_account: bool) -> Report {
    let dir = state_dir(p);
    let mut st = State::load(&dir);
    let mut save_err = None;
    let mut save = |s: &State| {
        if let Err(e) = s.save(&dir) {
            save_err = Some(e.to_string());
        }
    };
    let o = Opts { now, account: c.email.clone(), allow_deletes, join_account, server_now: None, lock_wait: LOCK_WAIT, state_dir: state_dir(p), backup_root: crate::backup::root(&p.state_root), crash_after: None };
    let mut r = engine::sync(roots, &mut st, &mut save, d, &o);
    if let Some(e) = save_err {
        r.errors.push(format!("could not save the sync state: {e}"));
    }
    r
}

/// One line for people.
pub fn line(r: &Report) -> String {
    let mut s = format!("↑{} ↓{}", r.up, r.down);
    if r.to_trash > 0 {
        s += &format!(" · to trash {}", r.to_trash);
    }
    if !r.aside.is_empty() {
        s += &format!(" · kept aside {}", r.aside.len());
    }
    if !r.restored_lists.is_empty() {
        s += &format!(" · lists back {}", r.restored_lists.len());
    }
    if !r.frozen.is_empty() {
        s += &format!(" · frozen {}", r.frozen.len());
    }
    if let Some(c) = &r.clock {
        s += &format!(" · stopped: {c}");
    } else if let Some(b) = &r.blocked {
        s += &format!(" · stopped: {b}");
    }
    if let Some(w) = &r.clock_warn {
        s += &format!(" · {w}");
    }
    for e in &r.errors {
        s += &format!(" · {e}");
    }
    s
}

pub fn json(r: &Report) -> serde_json::Value {
    serde_json::json!({
        "up": r.up, "down": r.down, "to_trash": r.to_trash, "purged": r.purged, "aside": r.aside,
        "restored_lists": r.restored_lists, "same_names": r.same_names, "frozen": r.frozen,
        "blocked": r.clock.clone().or(r.blocked.clone()), "join_account": r.join, "clock_warn": r.clock_warn,
        "auth": r.auth, "errors": r.errors, "changed": r.changed,
    })
}

/// Todo's part of `glasslet-cli sync` (SUITE-SYNC-DESIGN §7).
pub struct TodoPart;

impl glasslet_drive::Part for TodoPart {
    fn name(&self) -> &'static str {
        "todo"
    }
    fn on(&self, c: &Config) -> bool {
        c.todo
    }
    fn clear(&self, p: &Paths) {
        clear(p);
    }
    fn status(&self, p: &Paths) -> serde_json::Value {
        let st = State::load(&state_dir(p));
        let g = crate::gtasks::service::status(p);
        serde_json::json!({"last_ok": st.last_ok, "last_error": st.last_error, "docs": st.docs.len(), "frozen": st.frozen, "aside": st.aside,
            "gtasks": {"on": g.on, "last_ok": g.last_ok, "last_error": g.last_error, "off_note": g.off_note, "pairs": g.pairs, "more": g.more}})
    }
    fn run(&self, p: &Paths, allow_deletes: bool) -> glasslet_drive::PartReport {
        match sync_all(p, allow_deletes, false) {
            Ok((r, m)) => {
                let mut line = line(&r);
                let mut js = json(&r);
                let (mut ok, mut blocked, mut auth) = (r.ok(), r.blocked.is_some() && r.can_allow, r.auth);
                if let Some(m) = &m {
                    line += &format!(" · {}", crate::gtasks::service::line(m));
                    js["gtasks"] = crate::gtasks::service::json(m);
                    ok &= m.ok();
                    blocked |= m.blocked.is_some();
                    auth |= m.auth;
                }
                glasslet_drive::PartReport { line, json: js, ok, blocked, auth }
            }
            Err(e) => glasslet_drive::PartReport { line: e.clone(), json: serde_json::json!({"error": e}), ok: false, ..Default::default() },
        }
    }
}
