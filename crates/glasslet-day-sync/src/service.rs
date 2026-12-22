//! Adding, removing and syncing accounts: what the app and the CLI call.

use std::path::Path;

use glasslet_day_core::store::Store;

use crate::account::{Account, Accounts, Kind, SECRET_SERVICE, State};
use crate::caldav::CalDav;
use crate::engine::{ErrorKind, Report, sync_account};
use glasslet_drive::account::{self as suite_account, Config, For, Need, Paths};

use crate::google::{self, Google, Tokens};
use crate::http::{Transport, Ureq, allowed};
use crate::remote::Remote;

/// Where the Google OAuth client file is kept (not a secret by Google's
/// rules for installed apps, but not shared either): the Suite's place
/// next to Day's config folder, shared with Memo; Day's older place still
/// reads (`glasslet_google::oauth::client_file`).
#[must_use]
pub fn google_client_file(config_day: &Path) -> std::path::PathBuf {
    glasslet_google::oauth::client_file(config_day.parent().unwrap_or(config_day))
}

/// One sync at a time on this PC (the window and the CLI), and no account
/// list written while one runs.
fn sync_lock(state_day: &Path) -> Result<glasslet_shell::paths::DirLock, String> {
    glasslet_shell::paths::DirLock::try_acquire_for(
        &state_day.join("sync"),
        std::time::Duration::from_secs(10),
    )
    .map_err(|e| e.to_string())?
    .ok_or_else(|| "another sync is running; trying again soon".to_string())
    // Held over the network: kept fresh so it never looks stale.
    .map(glasslet_shell::paths::DirLock::keep_fresh)
}

fn secret(acc: &Account) -> Result<String, String> {
    glasslet_shell::secrets::get(SECRET_SERVICE, &acc.id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("{}: no saved sign-in; add the account again", acc.name))
}

/// The Suite's places around Day's folders: both sit right under them.
#[must_use]
pub fn suite_paths(config_day: &Path, state_day: &Path) -> Paths {
    Paths {
        config_root: config_day.parent().unwrap_or(config_day).to_path_buf(),
        state_root: state_day.parent().unwrap_or(state_day).to_path_buf(),
    }
}

fn day_scopes() -> Vec<&'static str> {
    google::SCOPES.split(' ').collect()
}

/// Runs `f` with the account's service. A Google account linked to a Suite
/// account signs in with that account's key for Day's scopes.
fn with_remote<R>(
    t: &dyn Transport,
    acc: &Account,
    suite: &Paths,
    now: i64,
    f: impl FnOnce(&mut dyn Remote) -> R,
) -> Result<R, (ErrorKind, String)> {
    // No password or token kept here: sign in again. Anything else (no
    // OAuth client, a keychain error) is not fixed by signing in.
    let need = |e: String| (ErrorKind::SignIn, e);
    let other = |e: String| (ErrorKind::Other, e);
    match acc.kind {
        Kind::CalDav => {
            let mut r = CalDav {
                t,
                url: acc.url.clone(),
                user: acc.user.clone(),
                password: secret(acc).map_err(need)?,
            };
            Ok(f(&mut r))
        }
        Kind::Google if !acc.suite.is_empty() => {
            let rt = suite_account::token_for_all(suite, &acc.suite, &day_scopes()).map_err(
                |e| match e {
                    Need::SignIn => need(format!(
                        "{}: sign in again (Settings, Google accounts)",
                        acc.name
                    )),
                    e => other(e.to_string()),
                },
            )?;
            let mut r = Google {
                t,
                client: rt.client,
                tokens: rt.tokens,
                now,
            };
            Ok(f(&mut r))
        }
        Kind::Google => {
            let client = glasslet_google::oauth::load_client(&suite.config_root).map_err(other)?;
            let tokens = Tokens {
                refresh: secret(acc).map_err(need)?,
                ..Tokens::default()
            };
            let mut r = Google {
                t,
                client,
                tokens,
                now,
            };
            Ok(f(&mut r))
        }
    }
}

/// Moves an older Day sign-in (its own keychain entry) to the Suite account
/// of the same address, as one more key of that account (§4.2): learns the
/// address from the primary calendar. The older entry is deleted by the
/// caller only after accounts.json keeps the link.
fn link_older(t: &dyn Transport, acc: &mut Account, suite: &Paths, now: i64) -> Result<(), String> {
    let refresh = secret(acc)?;
    let client = glasslet_google::oauth::load_client(&suite.config_root)?;
    let mut g = Google {
        t,
        client,
        tokens: Tokens {
            refresh: refresh.clone(),
            ..Tokens::default()
        },
        now,
    };
    let email = g.primary_email().map_err(|e| e.to_string())?;
    let scopes: Vec<String> = day_scopes().into_iter().map(str::to_string).collect();
    let id = suite_account::adopt(
        suite,
        &suite_account::Keychain,
        &email,
        &refresh,
        &scopes,
        "day",
    )?;
    if acc.name == "Google" || acc.name.is_empty() {
        acc.name.clone_from(&email);
    }
    acc.email = email;
    acc.suite = id;
    Ok(())
}

/// Syncs every account that is on (or only `only`). Returns each result.
pub fn sync_all(
    store: &mut Store,
    config_day: &Path,
    state_day: &Path,
    only: Option<&str>,
    now: i64,
) -> Vec<(String, Report)> {
    let t = Ureq::default();
    sync_with(&t, store, config_day, state_day, only, now)
}

pub fn sync_with(
    t: &dyn Transport,
    store: &mut Store,
    config_day: &Path,
    state_day: &Path,
    only: Option<&str>,
    now: i64,
) -> Vec<(String, Report)> {
    let _lock = match sync_lock(state_day) {
        Ok(l) => l,
        Err(e) => {
            return vec![(
                String::new(),
                Report {
                    errors: vec![e],
                    ..Report::default()
                },
            )];
        }
    };
    let suite = suite_paths(config_day, state_day);
    let mut accounts = Accounts::load(config_day);
    // A Google account whose Suite account was removed (Settings) goes too:
    // its calendars stay here, no longer synced. Only on a sure answer.
    let gone: Vec<String> = match Config::load_sure(&suite) {
        Some(c) => accounts
            .list
            .iter()
            .filter(|a| {
                a.kind == Kind::Google && !a.suite.is_empty() && c.account(&a.suite).is_none()
            })
            .map(|a| a.id.clone())
            .collect(),
        None => Vec::new(),
    };
    let mut out = Vec::new();
    let mut moved = Vec::new();
    for acc in &mut accounts.list {
        if !acc.on || gone.contains(&acc.id) || only.is_some_and(|o| !acc.id.starts_with(o)) {
            continue;
        }
        if acc.kind == Kind::Google
            && acc.suite.is_empty()
            && link_older(t, acc, &suite, now).is_ok()
        {
            moved.push(acc.id.clone());
        }
        let mut state = State::load(state_day, &acc.id);
        let snapshot = acc.clone();
        let r = with_remote(t, &snapshot, &suite, now, |remote| {
            sync_account(store, acc, remote, &mut state, now)
        });
        let rep = r.unwrap_or_else(|(kind, e)| {
            state.last_error.clone_from(&e);
            state.last_error_kind = kind;
            log::warn!("calendar sync: {e}");
            Report {
                errors: vec![e],
                kind: Some(kind),
                ..Report::default()
            }
        });
        let _ = state.save(state_day, &acc.id);
        out.push((acc.name.clone(), rep));
    }
    // Only what syncing changes is copied back (calendars, and a link made
    // above); the list is read again so nothing added or removed meanwhile
    // is undone.
    let mut now_list = Accounts::load(config_day);
    for a in &mut now_list.list {
        if let Some(done) = accounts.list.iter().find(|x| x.id == a.id) {
            a.calendars = done.calendars.clone();
            a.ignored = done.ignored.clone();
            if a.suite.is_empty() && !done.suite.is_empty() {
                a.suite = done.suite.clone();
                a.email = done.email.clone();
                a.name = done.name.clone();
            }
        }
    }
    for id in &gone {
        let _ = std::fs::remove_file(State::file(state_day, id));
    }
    now_list.list.retain(|a| !gone.contains(&a.id));
    if now_list.save(config_day).is_ok() {
        // The link is kept: the older Day entry is not needed any more.
        for id in moved.iter().filter(|id| {
            now_list
                .list
                .iter()
                .any(|a| &a.id == *id && !a.suite.is_empty())
        }) {
            let _ = glasslet_shell::secrets::delete(SECRET_SERVICE, id);
        }
    }
    out
}

fn push_account(config_day: &Path, state_day: &Path, acc: Account) -> Result<(), String> {
    let _lock = sync_lock(state_day)?;
    let mut accounts = Accounts::load(config_day);
    accounts.list.push(acc);
    accounts.save(config_day).map_err(|e| e.to_string())
}

/// Adds a CalDAV account after checking it signs in and lists calendars.
///
/// # Errors
///
/// A message when the account does not sign in, lists no calendars, or cannot be saved.
pub fn add_caldav(
    store: &mut Store,
    config_day: &Path,
    state_day: &Path,
    url: &str,
    user: &str,
    password: &str,
    now: i64,
) -> Result<(Account, Report), String> {
    let url = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    if !allowed(&url) {
        return Err("only https:// addresses (or this computer)".into());
    }
    if Accounts::load(config_day).list.iter().any(|a| {
        a.kind == Kind::CalDav
            && a.url.trim_end_matches('/') == url.trim_end_matches('/')
            && a.user == user
    }) {
        return Err(format!("{user} @ {url} is already added"));
    }
    let t = Ureq::default();
    let mut probe = CalDav {
        t: &t,
        url: url.clone(),
        user: user.into(),
        password: password.into(),
    };
    let cals = probe.calendars().map_err(|e| e.to_string())?;
    if cals.is_empty() {
        return Err("signed in, but found no calendars with events".into());
    }
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or(&url)
        .split('/')
        .next()
        .unwrap_or("CalDAV")
        .to_string();
    let id = format!("caldav-{}", glasslet_shell::id::new()[18..].to_lowercase());
    glasslet_shell::secrets::set(SECRET_SERVICE, &id, password)
        .map_err(|e| format!("keychain: {e}"))?;
    let acc = Account {
        id: id.clone(),
        kind: Kind::CalDav,
        name: format!("{user} @ {host}"),
        url,
        user: user.into(),
        calendars: vec![],
        on: true,
        ignored: vec![],
        email: String::new(),
        suite: String::new(),
    };
    push_account(config_day, state_day, acc)?;
    let rep = sync_with(&t, store, config_day, state_day, Some(&id), now)
        .into_iter()
        .next()
        .map(|x| x.1)
        .unwrap_or_default();
    let acc = Accounts::load(config_day)
        .get(&id)
        .cloned()
        .ok_or("account not saved")?;
    Ok((acc, rep))
}

/// Adds a Google account's calendars: signs a Suite account in (a new one,
/// or one already in Settings) for Day's scopes in the browser.
///
/// # Errors
///
/// A message when the browser sign-in fails or the account cannot be saved.
pub fn add_google(
    store: &mut Store,
    config_day: &Path,
    state_day: &Path,
    client_text: Option<&str>,
    open: &dyn Fn(&str),
    now: impl Fn() -> i64,
) -> Result<(Account, Report), String> {
    let suite = suite_paths(config_day, state_day);
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let signed =
        suite_account::sign_in_for(&suite, client_text, &For::New, &day_scopes(), open, &cancel)?;
    let t = Ureq::default();
    // An older account not linked yet may be this one: a sync links it
    // first, so the same calendars are never added twice (agy implementation
    // audit #12).
    let older: Vec<String> = Accounts::load(config_day)
        .list
        .iter()
        .filter(|a| a.kind == Kind::Google && a.suite.is_empty())
        .map(|a| a.id.clone())
        .collect();
    for id in older {
        let _ = sync_with(&t, store, config_day, state_day, Some(&id), now());
    }
    if Accounts::load(config_day)
        .list
        .iter()
        .any(|a| a.kind == Kind::Google && a.suite == signed.id)
    {
        return Err(format!("{} is already added", signed.email));
    }
    let id = format!("google-{}", glasslet_shell::id::new()[18..].to_lowercase());
    let acc = Account {
        id: id.clone(),
        kind: Kind::Google,
        name: signed.email.clone(),
        url: "https://www.googleapis.com/calendar/v3".into(),
        user: String::new(),
        calendars: vec![],
        on: true,
        ignored: vec![],
        email: signed.email,
        suite: signed.id,
    };
    push_account(config_day, state_day, acc)?;
    let rep = sync_with(&t, store, config_day, state_day, Some(&id), now())
        .into_iter()
        .next()
        .map(|x| x.1)
        .unwrap_or_default();
    let acc = Accounts::load(config_day)
        .get(&id)
        .cloned()
        .ok_or("account not saved")?;
    Ok((acc, rep))
}

/// Removes an account: its secret and sync state. Its local calendars stay
/// (no longer synced); nothing on the server changes.
///
/// # Errors
///
/// A message when the account is unknown or the accounts cannot be saved.
pub fn remove(config_day: &Path, state_day: &Path, id: &str) -> Result<Account, String> {
    let _lock = sync_lock(state_day)?;
    let mut accounts = Accounts::load(config_day);
    let acc = accounts
        .get(id)
        .cloned()
        .ok_or_else(|| format!("no account {id}"))?;
    let _ = glasslet_shell::secrets::delete(SECRET_SERVICE, &acc.id);
    let _ = std::fs::remove_file(State::file(state_day, &acc.id));
    accounts.list.retain(|a| a.id != acc.id);
    accounts.save(config_day).map_err(|e| e.to_string())?;
    Ok(acc)
}
