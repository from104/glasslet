//! What the app and the CLI call for the Google Tasks mirror: on, off,
//! status, and one run inside Todo's sync (after the Drive round, under
//! the Suite's sync lock). `gtasks.json` goes to Drive as its own
//! document, carried here (Todo's and Memo's engines never read it).

use glasslet_num::to_int;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use glasslet_drive::account;
use glasslet_drive::{Config, Paths, RFile, Remote};
use glasslet_google::http::{NetError, Transport};
use glasslet_todo_core::Roots;

use super::api::{Google, SCOPE, TasksApi};
use super::gstate::GState;
use super::mirror::{self, Env, Opts, Pace, Report};
use super::pairs::{self, Pairs};

#[must_use]
pub fn file(roots: &Roots) -> PathBuf {
    file_for(roots, None)
}

/// The pairs file of the Drive account (`None`: `gtasks.json`, the one
/// older PCs know) or of another account (`gtasks@<id>.json`,
/// GOOGLE-ACCOUNTS-DESIGN §6.1).
#[must_use]
pub fn file_for(roots: &Roots, acct: Option<&str>) -> PathBuf {
    match acct {
        None => roots.todo.join(pairs::FILE),
        Some(id) => roots.todo.join(format!("gtasks@{id}.json")),
    }
}

/// The pairs' Drive document of that account.
#[must_use]
pub fn doc_for(acct: Option<&str>) -> String {
    match acct {
        None => pairs::DOC.to_string(),
        Some(id) => format!("todo/gtasks@{id}.json"),
    }
}

fn state_dir(p: &Paths) -> PathBuf {
    crate::service::state_dir(p)
}

/// The mirror's state folder of an account that is not the Drive account.
fn state_dir_for(p: &Paths, acct: Option<&str>) -> PathBuf {
    match acct {
        None => state_dir(p),
        Some(id) => state_dir(p).join("gtasks").join(id),
    }
}

/// A sync program's copy of `stem.json` (`stem.sync-conflict-….json`,
/// `stem (conflicted copy).json`): the stem, then not a letter, digit or
/// `@` (so `gtasks@….json` is never a copy of `gtasks.json`, agy design #6).
fn is_copy_of(name: &str, stem: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .is_some_and(|e| e == "json")
        && name != format!("{stem}.json")
        && name.to_lowercase().contains("conflict")
        && name.strip_prefix(stem).is_some_and(|rest| {
            rest.chars()
                .next()
                .is_some_and(|c| !c.is_ascii_alphanumeric() && c != '@')
        })
}

/// `gtasks.json` with any sync program's copies of it merged in (the
/// copies go to `trash/conflicts/`). An unreadable file stops the mirror.
///
/// # Errors
///
/// The pairs file cannot be read.
pub fn load(roots: &Roots, now: i64) -> Result<Pairs, String> {
    load_for(roots, None, now)
}

/// [`load`] of one account's pairs file.
///
/// # Errors
///
/// The pairs file cannot be read or written back.
pub fn load_for(roots: &Roots, acct: Option<&str>, now: i64) -> Result<Pairs, String> {
    let main = file_for(roots, acct);
    let mut p = match std::fs::read_to_string(&main) {
        Ok(t) => Pairs::parse(&t).map_err(|e| format!("{}: {e}", main.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Pairs::default(),
        Err(e) => return Err(format!("{}: {e}", main.display())),
    };
    let stem = main
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut copies = Vec::new();
    for e in std::fs::read_dir(&roots.todo)
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = e.file_name().to_string_lossy().into_owned();
        if is_copy_of(&name, &stem)
            && let Ok(c) = std::fs::read_to_string(e.path())
                .map_err(|e| e.to_string())
                .and_then(|t| Pairs::parse(&t))
        {
            p = p.merge(&c, now);
            copies.push(e.path());
        }
    }
    if !copies.is_empty() {
        write_for(roots, acct, &p).map_err(|e| e.to_string())?;
        let dir = roots.trash().join("conflicts");
        for c in copies {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::rename(&c, dir.join(c.file_name().unwrap_or_default()));
        }
    }
    Ok(p)
}

/// Writes the main pairs file.
///
/// # Errors
///
/// The pairs file cannot be written.
pub fn write(roots: &Roots, p: &Pairs) -> std::io::Result<()> {
    write_for(roots, None, p)
}

/// Writes the pairs file of an account.
///
/// # Errors
///
/// The pairs file cannot be written.
pub fn write_for(roots: &Roots, acct: Option<&str>, p: &Pairs) -> std::io::Result<()> {
    glasslet_shell::paths::write_atomic(&file_for(roots, acct), &p.to_text())
}

fn props() -> BTreeMap<String, String> {
    BTreeMap::from([("k".to_string(), pairs::KIND.to_string())])
}

/// Drive's copy (twins merged): the file to update and its text.
///
/// # Errors
///
/// Drive cannot be read, or its pairs document does not parse.
pub fn pull(
    remote: &mut dyn Remote,
    now: i64,
) -> Result<(Option<RFile>, Vec<RFile>, Pairs, String), NetError> {
    pull_for(remote, None, now)
}

/// Reads the pairs document of an account from Drive.
///
/// # Errors
///
/// Drive cannot be read, or its pairs document does not parse.
pub fn pull_for(
    remote: &mut dyn Remote,
    acct: Option<&str>,
    now: i64,
) -> Result<(Option<RFile>, Vec<RFile>, Pairs, String), NetError> {
    let doc = doc_for(acct);
    let mut docs: Vec<RFile> = remote
        .list()?
        .into_iter()
        .filter(|f| f.name == doc && f.props.get("k").map(String::as_str) == Some(pairs::KIND))
        .collect();
    docs.sort_by(|a, b| a.id.cmp(&b.id));
    let mut p = Pairs::default();
    let mut first_text = String::new();
    for (i, f) in docs.iter().enumerate() {
        let t = remote.download(&f.id)?;
        let d = Pairs::parse(&t).map_err(|e| NetError::Parse(format!("{doc}: {e}")))?;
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
///
/// # Errors
///
/// Drive refuses the update, create or delete.
pub fn push(
    remote: &mut dyn Remote,
    doc: Option<&RFile>,
    twins: &[RFile],
    p: &Pairs,
    before: &str,
) -> Result<(), NetError> {
    push_for(remote, None, doc, twins, p, before)
}

/// Writes the pairs document of an account to Drive.
///
/// # Errors
///
/// Drive refuses the update, create or delete.
pub fn push_for(
    remote: &mut dyn Remote,
    acct: Option<&str>,
    doc: Option<&RFile>,
    twins: &[RFile],
    p: &Pairs,
    before: &str,
) -> Result<(), NetError> {
    let text = p.to_text();
    match doc {
        Some(f) if text != before => {
            remote.update(&f.id, None, &BTreeMap::new(), Some(&text))?;
        }
        Some(_) => {}
        None => {
            remote.create(&doc_for(acct), &props(), &text)?;
        }
    }
    for t in twins {
        remote.delete(&t.id)?;
    }
    Ok(())
}

/// Every other account's pairs (on this PC's files) carried to and from
/// Drive, signed in here or not (agy design #5): a PC without that
/// account still knows its lists are not the Drive account's to mirror.
/// The Drive account's own older `gtasks@<id>` copy (from before it was the
/// Drive account) is left where it is: its pairs are `gtasks.json` now.
///
/// # Errors
///
/// The pairs cannot be read, merged with Drive's copy or written.
pub fn carry(
    roots: &Roots,
    remote: &mut (dyn Remote + '_),
    drive: &str,
    now: i64,
) -> Result<(), String> {
    let mut ids: BTreeSet<String> = remote
        .list()
        .map_err(|e| format!("Drive (Google Tasks pairs): {e}"))?
        .into_iter()
        .filter(|f| f.props.get("k").map(String::as_str) == Some(pairs::KIND))
        .filter_map(|f| {
            f.name
                .strip_prefix("todo/gtasks@")
                .and_then(|r| r.strip_suffix(".json"))
                .map(str::to_string)
        })
        .collect();
    ids.extend(local_accounts(roots));
    for id in ids.iter().filter(|id| *id != drive) {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let local = load_for(roots, Some(id), now)?;
        let (doc, twins, there, before) = pull_for(remote, Some(id), now)
            .map_err(|e| format!("Drive (Google Tasks pairs): {e}"))?;
        let merged = local.merge(&there, now);
        write_for(roots, Some(id), &merged).map_err(|e| e.to_string())?;
        push_for(remote, Some(id), doc.as_ref(), &twins, &merged, &before)
            .map_err(|e| format!("Drive (Google Tasks pairs): {e}"))?;
    }
    Ok(())
}

/// The accounts with a pairs file here (`gtasks@<id>.json`).
fn local_accounts(roots: &Roots) -> BTreeSet<String> {
    std::fs::read_dir(&roots.todo)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_string_lossy()
                .strip_prefix("gtasks@")
                .and_then(|r| r.strip_suffix(".json"))
                .map(str::to_string)
        })
        .filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric()))
        .collect()
}

/// The Glasslet lists other accounts mirror (their pairs files): the run
/// for `acct` leaves them alone (GOOGLE-ACCOUNTS-DESIGN §6.1).
/// `drive`: the Drive account's id (a stale `gtasks@<it>.json` is its own).
/// An unreadable pairs file stops the run: its lists would look free and
/// be taken (agy implementation audit #4).
///
/// # Errors
///
/// A pairs file that does not read stops the run.
pub fn owned_elsewhere(
    roots: &Roots,
    acct: Option<&str>,
    drive: &str,
    now: i64,
) -> Result<BTreeSet<String>, String> {
    let mut all: Vec<Option<String>> = local_accounts(roots)
        .into_iter()
        .filter(|a| a != drive)
        .map(Some)
        .collect();
    all.push(None);
    let mut out = BTreeSet::new();
    for a in all.into_iter().filter(|a| a.as_deref() != acct) {
        out.extend(load_for(roots, a.as_deref(), now)?.lists.into_keys());
    }
    Ok(out)
}

/// One mirror run with pairs carried through Drive (`remote`), or kept on
/// this PC only (`None`: the Drive sync of tasks is off, so another PC's
/// pairs name tasks this PC does not have). The caller holds the sync lock
/// and has just finished a clean Drive round, when there is one.
pub fn run_with(
    roots: &Roots,
    dir: &Path,
    api: &mut dyn TasksApi,
    remote: Option<&mut (dyn Remote + '_)>,
    o: &Opts,
    env: &mut Env,
) -> Report {
    run_with_for(roots, dir, None, api, remote, o, env)
}

/// [`run_with`] for one account (`None`: the Drive account): its own pairs
/// file, Drive document and state folder `dir`.
pub fn run_with_for(
    roots: &Roots,
    dir: &Path,
    acct: Option<&str>,
    api: &mut dyn TasksApi,
    mut remote: Option<&mut (dyn Remote + '_)>,
    o: &Opts,
    env: &mut Env,
) -> Report {
    let mut st = GState::load(dir);
    // The first run backs up the data folder before it changes anything
    // (TODO-SYNC-DESIGN §7.3); no backup, no run.
    if !st.backed_up
        && let Some(b) = &o.backup_root
    {
        if let Err(e) = back_up_all(b, &roots.todo, o.now) {
            return Report {
                errors: vec![format!(
                    "could not back up the tasks before the first Google Tasks sync: {e}"
                )],
                ..Report::default()
            };
        }
        st.backed_up = true;
    }
    let mut local = match load_for(roots, acct, o.now) {
        Ok(p) => p,
        Err(e) => {
            return Report {
                errors: vec![format!("could not read the Google Tasks pairs: {e}")],
                ..Report::default()
            };
        }
    };
    let mut notes = Vec::new();
    // Another Google account: the old account's ids name nothing there, so
    // the pairs and state start over (a first import; the old pairs are in
    // the backup). Local tasks are not touched.
    if !o.account.is_empty() && st.account != o.account {
        if !st.account.is_empty() {
            if let Some(b) = &o.backup_root
                && let Ok(t) = std::fs::read_to_string(file_for(roots, acct))
                && let Err(e) =
                    crate::backup::keep(b, &roots.todo, &file_for(roots, acct), &t, o.now)
            {
                return Report {
                    errors: vec![format!("could not back up the Google Tasks pairs: {e}")],
                    ..Report::default()
                };
            }
            notes.push(format!(
                "signed in as {}: Google Tasks starts over for this account",
                o.account
            ));
            local = Pairs::default();
            st = GState {
                slow_ms: st.slow_ms,
                only: st.only.clone(),
                backed_up: st.backed_up,
                day: st.day.clone(),
                day_requests: st.day_requests,
                ..GState::default()
            };
        }
        st.account.clone_from(&o.account);
    }
    let mut shared = None;
    if let Some(remote) = remote.as_deref_mut() {
        let (doc, twins, there, before) = match pull_for(remote, acct, o.now) {
            Ok(x) => x,
            Err(e) => {
                return Report {
                    auth: account::is_auth(&e),
                    errors: vec![format!("Drive (Google Tasks pairs): {e}")],
                    ..Report::default()
                };
            }
        };
        local = local.merge(&there, o.now);
        shared = Some((doc, twins, before));
    }
    let mut save_err = None;
    let mut save = |s: &GState, p: &Pairs| {
        if let Err(e) = write_for(roots, acct, p).and_then(|()| s.save(dir)) {
            save_err = Some(e.to_string());
        }
    };
    save(&st, &local);
    let mut r = mirror::mirror(roots, api, &mut local, &mut st, &mut save, o, env);
    r.notes.splice(0..0, notes);
    if let Some(e) = save_err {
        r.errors
            .push(format!("could not save the Google Tasks state: {e}"));
    }
    if let (Some(remote), Some((doc, twins, before))) = (remote, shared)
        && let Err(e) = push_for(remote, acct, doc.as_ref(), &twins, &local, &before)
    {
        r.errors.push(format!("Drive (Google Tasks pairs): {e}"));
    }
    r
}

/// The real run: Google Tasks over `t`, the Drive account's mirror first,
/// then each other account's with its mirror on (GOOGLE-ACCOUNTS-DESIGN
/// §6.2). Turns a mirror off (with a note) when Google no longer takes
/// its sign-in. `remote` carries the pairs (`None` when the Drive sync of
/// tasks is off).
pub fn run(
    p: &Paths,
    roots: &Roots,
    mut remote: Option<&mut (dyn Remote + '_)>,
    t: &dyn Transport,
    now: i64,
    allow_deletes: bool,
) -> Report {
    let c = Config::load(p);
    if let Err(e) = follow_drive(p, &c.drive) {
        return Report {
            errors: vec![e],
            ..Report::default()
        };
    }
    let others: Vec<(String, String)> = c
        .tasks_accounts()
        .into_iter()
        .filter(|a| a.id != c.drive)
        .map(|a| (a.id.clone(), a.email.clone()))
        .collect();
    let mut r = Report::default();
    // Every account's pairs first, those of the accounts about to run too:
    // the Drive account's run must see another PC's newest pairs of theirs
    // (agy implementation audit #4).
    if let Some(remote) = remote.as_deref_mut()
        && let Err(e) = carry(roots, remote, &c.drive, now)
    {
        r.errors.push(e);
        return r;
    }
    if c.todo_sync.gtasks {
        r = run_one(p, roots, None, remote.as_deref_mut(), t, now, allow_deletes);
    }
    for (id, email) in others {
        let one = run_one(
            p,
            roots,
            Some((&id, &email)),
            remote.as_deref_mut(),
            t,
            now,
            allow_deletes,
        );
        absorb(&mut r, one, &email);
    }
    r
}

/// Which account `gtasks.json` and the main mirror state belong to.
fn owner_file(p: &Paths) -> PathBuf {
    state_dir(p).join("gtasks").join("drive-owner")
}

/// Follows a Drive account switch made anywhere (Settings, the CLI, another
/// app): the pairs move to their accounts before anything runs (agy design
/// #4). Run inside the sync lock. An error when a move could not finish:
/// the run must stop, or the new account would mirror against the old
/// one's pairs; the next run finishes the move (agy implementation audit #3).
///
/// # Errors
///
/// A step of the move fails; the journal keeps where it stopped.
pub fn follow_drive(p: &Paths, drive: &str) -> Result<(), String> {
    if crate::service::roots(p).is_none() {
        return Ok(());
    }
    // A move a stop or an error left half done goes on first.
    if let Some((old, new, done)) = Journal::read(p) {
        move_drive(p, &old, &new, done)?;
        set_owner(p, &new)?;
        Journal::clear(p)?;
    }
    if drive.is_empty() {
        return Ok(());
    }
    let f = owner_file(p);
    let mut was = std::fs::read_to_string(&f)
        .unwrap_or_default()
        .trim()
        .to_string();
    // Before this file existed (an older version): the main mirror's own
    // record of its account says whose it is (agy implementation audit #3).
    if was.is_empty() {
        let email = super::gstate::GState::load(&state_dir(p)).account;
        if !email.is_empty() {
            was = account::id_of(&email);
        }
    }
    if was == drive {
        return if f.exists() {
            Ok(())
        } else {
            set_owner(p, drive)
        };
    }
    // Only to an account that still mirrors its lists: the pairs of one
    // signed out, or with its mirror off, would hide those lists from the
    // new Drive account for good; left in place, the new account's first
    // run starts over as before.
    if !was.is_empty() && Config::load(p).account(&was).is_some_and(|a| a.tasks) {
        Journal::write(p, &was, drive, 0)?;
        move_drive(p, &was, drive, 0)?;
    }
    set_owner(p, drive)?;
    Journal::clear(p)
}

fn set_owner(p: &Paths, drive: &str) -> Result<(), String> {
    let f = owner_file(p);
    std::fs::create_dir_all(f.parent().unwrap_or(&f)).map_err(|e| format!("Google Tasks: {e}"))?;
    glasslet_shell::paths::write_atomic(&f, drive).map_err(|e| format!("Google Tasks: {e}"))
}

/// A Drive move in progress: its accounts and the steps done
/// (`<state>/todo/gtasks/drive-moving`).
struct Journal;

impl Journal {
    fn file(p: &Paths) -> PathBuf {
        state_dir(p).join("gtasks").join("drive-moving")
    }

    fn read(p: &Paths) -> Option<(String, String, usize)> {
        let t = std::fs::read_to_string(Self::file(p)).ok()?;
        let mut l = t.lines();
        let (old, new, done) = (
            l.next()?.to_string(),
            l.next()?.to_string(),
            l.next()?.parse().ok()?,
        );
        Some((old, new, done))
    }

    fn write(p: &Paths, old: &str, new: &str, done: usize) -> Result<(), String> {
        let f = Self::file(p);
        std::fs::create_dir_all(f.parent().unwrap_or(&f))
            .map_err(|e| format!("Google Tasks: {e}"))?;
        glasslet_shell::paths::write_atomic(&f, &format!("{old}\n{new}\n{done}\n"))
            .map_err(|e| format!("Google Tasks: {e}"))
    }

    fn clear(p: &Paths) -> Result<(), String> {
        match std::fs::remove_file(Self::file(p)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Google Tasks: {e}")),
            _ => Ok(()),
        }
    }
}

/// One account's run (`None`: the Drive account's).
fn run_one(
    paths: &Paths,
    roots: &Roots,
    acct: Option<(&str, &str)>,
    remote: Option<&mut (dyn Remote + '_)>,
    transport: &dyn Transport,
    now: i64,
    allow_deletes: bool,
) -> Report {
    let config = Config::load(paths);
    let id = acct.map(|a| a.0);
    let has = match id {
        None => config.drive_account().is_some_and(|a| a.has(SCOPE)),
        Some(id) => config.account(id).is_some_and(|a| a.has(SCOPE)),
    };
    if !has {
        let note = "Google Tasks access was not granted; sign in again from the mirror's setting"
            .to_string();
        let _ = set_off_for(paths, id, &note);
        return Report {
            off: Some(note),
            ..Report::default()
        };
    }
    let source = match id {
        // The Drive account's key that has Tasks (not always its Drive key:
        // agy implementation audit #6).
        None if !config.google => Err(account::Need::Off),
        None => account::token_for(paths, &config.drive, SCOPE),
        Some(id) => account::token_for(paths, id, SCOPE),
    };
    let source = match source {
        Ok(s) => s,
        Err(e) => {
            return Report {
                auth: true,
                errors: vec![e.to_string()],
                ..Report::default()
            };
        }
    };
    let mut api = Google::new(transport, Box::new(source));
    let mut clock = glasslet_shell::time::now_ms;
    let mut sleep =
        |ms: i64| std::thread::sleep(std::time::Duration::from_millis(to_int::<u64>(ms.max(0))));
    let mut env = Env {
        clock: &mut clock,
        sleep: &mut sleep,
    };
    let email = match acct {
        Some((_, e)) => e.to_string(),
        None => config.email.clone(),
    };
    let others = match owned_elsewhere(roots, id, &config.drive, now) {
        Ok(opts) => opts,
        Err(e) => {
            return Report {
                errors: vec![e],
                ..Report::default()
            };
        }
    };
    let opts = Opts {
        allow_deletes,
        account: email,
        backup_root: Some(crate::backup::root(&paths.state_root)),
        others,
        secondary: id.is_some(),
        ..Opts::new(now)
    };
    let report = run_with_for(
        roots,
        &state_dir_for(paths, id),
        id,
        &mut api,
        remote,
        &opts,
        &mut env,
    );
    if let Some(note) = &report.off {
        let _ = set_off_for(paths, id, note);
    }
    report
}

/// Another account's report into the whole run's (its words named).
fn absorb(r: &mut Report, o: Report, who: &str) {
    r.sent += o.sent;
    r.received += o.received;
    r.created_there += o.created_there;
    r.created_here += o.created_here;
    r.deleted_there += o.deleted_there;
    r.to_trash += o.to_trash;
    r.aside += o.aside;
    r.pace = r.pace.max(o.pace);
    r.changed_here |= o.changed_here;
    r.requests += o.requests;
    r.placed_there += o.placed_there;
    r.placed_here += o.placed_here;
    r.lists_taken.extend(o.lists_taken);
    r.lists_joined.extend(o.lists_joined);
    r.errors
        .extend(o.errors.into_iter().map(|e| format!("{who}: {e}")));
    r.notes
        .extend(o.notes.into_iter().map(|e| format!("{who}: {e}")));
    // Its mirror's own stop (it turned itself off): told, not the Drive account's.
    if let Some(off) = o.off {
        r.notes.push(format!("{who}: {off}"));
    }
    if let Some(b) = o.blocked {
        r.blocked.get_or_insert(format!("{who}: {b}"));
    }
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

/// Turns one account's mirror off with a note (`None`: the Drive account's).
pub(super) fn set_off_for(p: &Paths, acct: Option<&str>, note: &str) -> Result<(), String> {
    Config::update(p, |c| {
        let id = acct.map_or_else(|| c.drive.clone(), str::to_string);
        match acct {
            None => c.todo_sync.gtasks = false,
            Some(_) => {
                if let Some(a) = c.accounts.iter_mut().find(|a| a.id == id) {
                    a.tasks = false;
                }
            }
        }
        // Google refused this sign-in for Tasks: what this PC knows of the
        // scope is wrong, so turning it on again asks Google (agy 2차 #6a).
        if let Some(a) = c.accounts.iter_mut().find(|a| a.id == id) {
            for k in &mut a.keys {
                k.scopes.retain(|s| s != SCOPE);
            }
        }
    })?;
    let dir = state_dir_for(p, acct);
    let mut st = GState::load(&dir);
    st.off_note = note.to_string();
    st.save(&dir).map_err(|e| e.to_string())
}

/// One step of a Drive move.
enum Step {
    Dir(PathBuf),
    /// A rename; a source not there is a step done before (or nothing to move).
    Mv(PathBuf, PathBuf),
    /// Removes a folder and what is in it (gone already is fine).
    Clear(PathBuf),
    /// Removes an empty folder; a folder still in use stays.
    Tidy(PathBuf),
}

/// The Drive account moved from `old` to `new` ("" none): each account's
/// pairs file and mirror state follow it (`gtasks.json` is always the
/// Drive account's), so neither starts over (agy design #4). The caller
/// holds the sync lock; `follow_drive` calls it. Steps from `from` on run,
/// each recorded in the journal when done, so one that fails (a rename
/// refused) stops the move and the next run goes on from there.
fn move_drive(p: &Paths, old: &str, new: &str, from: usize) -> Result<(), String> {
    let Some(roots) = crate::service::roots(p) else {
        return Ok(());
    };
    for (i, step) in drive_steps(p, &roots, old, new)
        .into_iter()
        .enumerate()
        .skip(from)
    {
        let r = match &step {
            Step::Dir(d) => std::fs::create_dir_all(d),
            Step::Mv(a, b) => match std::fs::rename(a, b) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound && !a.exists() => Ok(()),
                r => r,
            },
            Step::Clear(d) => match std::fs::remove_dir_all(d) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            },
            Step::Tidy(d) => {
                let _ = std::fs::remove_dir(d);
                Ok(())
            }
        };
        r.map_err(|e| format!("Google Tasks: could not move the pairs to the new Drive account ({e}); trying again at the next sync"))?;
        Journal::write(p, old, new, i + 1)?;
    }
    Ok(())
}

/// The steps of a Drive move, always the same for the same accounts (the
/// journal counts them).
fn drive_steps(p: &Paths, roots: &Roots, old: &str, new: &str) -> Vec<Step> {
    let mut v = Vec::new();
    let tmp_dir = state_dir(p).join("gtasks").join(".moving");
    let file = state_dir(p).join(super::gstate::FILE);
    if !old.is_empty() {
        // The old Drive account's state: to its own place.
        v.push(Step::Dir(tmp_dir.clone()));
        v.push(Step::Mv(file.clone(), tmp_dir.join(super::gstate::FILE)));
    }
    if !new.is_empty() {
        v.push(Step::Mv(
            state_dir_for(p, Some(new)).join(super::gstate::FILE),
            file.clone(),
        ));
        v.push(Step::Tidy(state_dir_for(p, Some(new))));
    }
    if !old.is_empty() {
        let to = state_dir_for(p, Some(old));
        v.push(Step::Clear(to.clone()));
        v.push(Step::Mv(tmp_dir, to));
    }
    let main = file_for(roots, None);
    let moving = main.with_extension("moving");
    match (old.is_empty(), new.is_empty()) {
        (false, false) => {
            // Swap: the new account's pairs become the main file, the old
            // main file the old account's.
            let n = file_for(roots, Some(new));
            v.push(Step::Mv(main.clone(), moving.clone()));
            v.push(Step::Mv(n, main));
            v.push(Step::Mv(moving, file_for(roots, Some(old))));
        }
        (false, true) => v.push(Step::Mv(main, file_for(roots, Some(old)))),
        (true, false) => v.push(Step::Mv(file_for(roots, Some(new)), main)),
        (true, true) => {}
    }
    v
}

/// Signs in again with Google Tasks access added (opens the browser).
///
/// # Errors
///
/// The sign-in fails, is refused or is cancelled.
pub fn sign_in(p: &Paths, open: &dyn Fn(&str)) -> Result<String, String> {
    account::sign_in(p, None, &[SCOPE], open)
}

/// [`sign_in`] that ends as soon as `cancel` is set.
///
/// # Errors
///
/// The sign-in fails, is refused or is cancelled.
pub fn sign_in_until(
    p: &Paths,
    open: &dyn Fn(&str),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    account::sign_in_until(p, None, &[SCOPE], open, cancel)
}

/// Has the sign-in Tasks access (as far as this PC knows).
/// Signs account `id` in for Tasks (the browser); an error when another
/// account came back.
///
/// # Errors
///
/// The sign-in fails, is refused or is cancelled, or is a different account.
pub fn sign_in_account(
    p: &Paths,
    id: &str,
    open: &dyn Fn(&str),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    let s = account::sign_in_for(
        p,
        None,
        &account::For::Account(id.to_string()),
        &[SCOPE],
        open,
        cancel,
    )?;
    if s.other {
        return Err(format!("{} signed in, not the account asked for", s.email));
    }
    Ok(())
}

#[must_use]
pub fn has_scope(p: &Paths) -> bool {
    Config::load(p)
        .drive_account()
        .is_some_and(|a| a.has(SCOPE))
}

/// Turns the mirror on (`only`: these Glasslet lists; empty = all) or off.
/// Off leaves Google Tasks and `gtasks.json` as they are, so turning it
/// on again never makes items twice. The Drive sync of tasks is left as it
/// is: the mirror also runs without it (S9). Takes the sync lock, so a run
/// never saves its state over this (agy implementation audit #10): it may
/// wait, so not on a UI thread.
///
/// # Errors
///
/// The lock is held, Google sync is off, the sign-in has no Google Tasks access, or the state cannot be saved.
pub fn set_on(p: &Paths, on: bool, only: &[String]) -> Result<(), String> {
    let _lock = account::lock_for_change(p)?;
    Config::update(p, |c| {
        if on {
            if !c.google {
                return Err("Google sync is off on this PC (glasslet-cli sync google)".to_string());
            }
            if !c.drive_account().is_some_and(|a| a.has(SCOPE)) {
                return Err("the sign-in has no Google Tasks access yet".into());
            }
        }
        c.todo_sync.gtasks = on;
        Ok(())
    })??;
    let dir = state_dir(p);
    let mut st = GState::load(&dir);
    if on {
        st.off_note.clear();
        st.lists_off.clear();
        st.only = if only.is_empty() {
            None
        } else {
            Some(only.iter().cloned().collect::<BTreeSet<_>>())
        };
    }
    st.save(&dir).map_err(|e| e.to_string())
}

/// Turns the mirror of an account that is not the Drive account on or off
/// (GOOGLE-ACCOUNTS-DESIGN §6). Its lists are its own Google lists; off
/// leaves Google Tasks and its pairs as they are. Takes the sync lock, as
/// [`set_on`] does.
///
/// # Errors
///
/// The lock is held, the account is the Drive account or unknown, the sign-in has no Google Tasks access, or the state cannot be saved.
pub fn set_on_for(p: &Paths, id: &str, on: bool) -> Result<(), String> {
    let _lock = account::lock_for_change(p)?;
    Config::update(p, |c| {
        if c.drive == id {
            return Err("that is the Drive account (its mirror is the main one)".to_string());
        }
        let Some(a) = c.accounts.iter_mut().find(|a| a.id == id) else {
            return Err(format!("no Google account {id} on this PC"));
        };
        if on && !a.has(SCOPE) {
            return Err("the sign-in has no Google Tasks access yet".into());
        }
        a.tasks = on;
        Ok(())
    })??;
    if on {
        let dir = state_dir_for(p, Some(id));
        let mut st = GState::load(&dir);
        st.off_note.clear();
        st.lists_off.clear();
        st.save(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// One other account's mirror, as its settings row shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountStatus {
    pub id: String,
    pub email: String,
    pub on: bool,
    pub scope: bool,
    pub last_ok: i64,
    pub last_error: String,
    pub off_note: String,
}

/// Every account but the Drive account, with its mirror's state (files only).
#[must_use]
pub fn others_status(p: &Paths) -> Vec<AccountStatus> {
    let c = Config::load(p);
    c.accounts
        .iter()
        .filter(|a| a.id != c.drive)
        .map(|a| {
            let st = GState::load(&state_dir_for(p, Some(&a.id)));
            AccountStatus {
                id: a.id.clone(),
                email: a.email.clone(),
                on: a.tasks,
                scope: a.has(SCOPE),
                last_ok: st.last_ok,
                last_error: st.last_error,
                off_note: st.off_note,
            }
        })
        .collect()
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

#[must_use]
pub fn status(p: &Paths) -> Status {
    let c = Config::load(p);
    let st = GState::load(&state_dir(p));
    let pr = crate::service::roots(p)
        .and_then(|r| load_quiet(&r))
        .unwrap_or_default();
    Status {
        on: c.google && c.todo_sync.gtasks,
        scope: c.drive_account().is_some_and(|a| a.has(SCOPE)),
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
#[must_use]
pub fn joined_names(j: &[(String, String)]) -> String {
    j.iter()
        .map(|(from, to)| {
            if from.trim().to_lowercase() == to.trim().to_lowercase() {
                to.clone()
            } else {
                format!("{from} → {to}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[must_use]
pub fn line(r: &Report) -> String {
    let mut s = format!("Google Tasks ↑{} ↓{}", r.sent, r.received);
    if r.to_trash > 0 {
        let _ = write!(s, " · to trash {}", r.to_trash);
    }
    if r.aside > 0 {
        let _ = write!(s, " · kept aside {}", r.aside);
    }
    if !r.lists_taken.is_empty() {
        let _ = write!(s, " · lists from Google {}", r.lists_taken.len());
        let joined: Vec<&str> = r
            .lists_taken
            .iter()
            .filter(|(_, j)| *j)
            .map(|(t, _)| t.as_str())
            .collect();
        if !joined.is_empty() {
            let _ = write!(s, " (joined by name: {})", joined.join(", "));
        }
    }
    if !r.lists_joined.is_empty() {
        let _ = write!(s, " · lists joined: {}", joined_names(&r.lists_joined));
    }
    if r.pace != Pace::Done {
        s += " · more next sync";
    }
    if let Some(b) = &r.blocked {
        let _ = write!(s, " · stopped: {b}");
    }
    if let Some(o) = &r.off {
        let _ = write!(s, " · {o}");
    }
    for n in &r.notes {
        let _ = write!(s, " · {n}");
    }
    for e in &r.errors {
        let _ = write!(s, " · {e}");
    }
    s
}

#[must_use]
pub fn json(r: &Report) -> serde_json::Value {
    serde_json::json!({
        "sent": r.sent, "received": r.received, "created_there": r.created_there, "created_here": r.created_here,
        "deleted_there": r.deleted_there, "to_trash": r.to_trash, "aside": r.aside, "more": r.pace != Pace::Done, "blocked": r.blocked,
        "off": r.off, "auth": r.auth, "notes": r.notes, "errors": r.errors, "requests": r.requests,
        "lists_joined": r.lists_joined.iter().map(|(from, to)| serde_json::json!({"list": from, "into": to})).collect::<Vec<_>>(),
        "lists_taken": r.lists_taken.iter().map(|(t, joined)| serde_json::json!({"title": t, "joined": joined})).collect::<Vec<_>>(),
        "placed_there": r.placed_there, "placed_here": r.placed_here,
    })
}
