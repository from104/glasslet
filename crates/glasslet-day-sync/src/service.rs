//! Adding, removing and syncing accounts: what the app and the CLI call.

use std::path::Path;

use glasslet_day_core::store::Store;

use crate::account::{Account, Accounts, Kind, SECRET_SERVICE, State};
use crate::caldav::CalDav;
use crate::engine::{Report, sync_account};
use crate::google::{self, Client, Google, Tokens};
use crate::http::{Transport, Ureq, allowed};
use crate::remote::Remote;

/// Where the Google OAuth client file is kept (not a secret by Google's
/// rules for installed apps, but not shared either): the Suite's place
/// next to Day's config folder, shared with Memo; Day's older place still
/// reads (`glasslet_google::oauth::client_file`).
pub fn google_client_file(config_day: &Path) -> std::path::PathBuf {
    glasslet_google::oauth::client_file(config_day.parent().unwrap_or(config_day))
}

/// One sync at a time on this PC (the window and the CLI), and no account
/// list written while one runs.
fn sync_lock(state_day: &Path) -> Result<glasslet_shell::paths::DirLock, String> {
    glasslet_shell::paths::DirLock::try_acquire_for(&state_day.join("sync"), std::time::Duration::from_secs(10))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "another sync is running; trying again soon".to_string())
        // Held over the network: kept fresh so it never looks stale.
        .map(glasslet_shell::paths::DirLock::keep_fresh)
}

fn secret(acc: &Account) -> Result<String, String> {
    glasslet_shell::secrets::get(SECRET_SERVICE, &acc.id).map_err(|e| e.to_string())?.ok_or_else(|| format!("{}: no saved sign-in; add the account again", acc.name))
}

/// Runs `f` with the account's service.
fn with_remote<R>(t: &dyn Transport, acc: &Account, config_day: &Path, now: i64, f: impl FnOnce(&mut dyn Remote) -> R) -> Result<R, String> {
    match acc.kind {
        Kind::CalDav => {
            let mut r = CalDav { t, url: acc.url.clone(), user: acc.user.clone(), password: secret(acc)? };
            Ok(f(&mut r))
        }
        Kind::Google => {
            let client = Client::parse(&std::fs::read_to_string(google_client_file(config_day)).map_err(|e| format!("Google client file: {e}"))?)?;
            let tokens = Tokens { refresh: secret(acc)?, ..Tokens::default() };
            let mut r = Google { t, client, tokens, now };
            Ok(f(&mut r))
        }
    }
}

/// Syncs every account that is on (or only `only`). Returns each result.
pub fn sync_all(store: &mut Store, config_day: &Path, state_day: &Path, only: Option<&str>, now: i64) -> Vec<(String, Report)> {
    let t = Ureq::default();
    sync_with(&t, store, config_day, state_day, only, now)
}

pub fn sync_with(t: &dyn Transport, store: &mut Store, config_day: &Path, state_day: &Path, only: Option<&str>, now: i64) -> Vec<(String, Report)> {
    let _lock = match sync_lock(state_day) {
        Ok(l) => l,
        Err(e) => return vec![(String::new(), Report { errors: vec![e], ..Report::default() })],
    };
    let mut accounts = Accounts::load(config_day);
    let mut out = Vec::new();
    for acc in accounts.list.iter_mut() {
        if !acc.on || only.is_some_and(|o| !acc.id.starts_with(o)) {
            continue;
        }
        let mut state = State::load(state_day, &acc.id);
        let snapshot = acc.clone();
        let r = with_remote(t, &snapshot, config_day, now, |remote| sync_account(store, acc, remote, &mut state, now));
        let rep = r.unwrap_or_else(|e| {
            state.last_error = e.clone();
            Report { errors: vec![e], ..Report::default() }
        });
        let _ = state.save(state_day, &acc.id);
        out.push((acc.name.clone(), rep));
    }
    // Only the calendars of the accounts synced change; the list is read
    // again so nothing added or removed meanwhile is undone.
    let mut now_list = Accounts::load(config_day);
    for a in now_list.list.iter_mut() {
        if let Some(done) = accounts.list.iter().find(|x| x.id == a.id) {
            a.calendars = done.calendars.clone();
            a.ignored = done.ignored.clone();
        }
    }
    let _ = now_list.save(config_day);
    out
}

fn push_account(config_day: &Path, state_day: &Path, acc: Account) -> Result<(), String> {
    let _lock = sync_lock(state_day)?;
    let mut accounts = Accounts::load(config_day);
    accounts.list.push(acc);
    accounts.save(config_day).map_err(|e| e.to_string())
}

/// Adds a CalDAV account after checking it signs in and lists calendars.
pub fn add_caldav(store: &mut Store, config_day: &Path, state_day: &Path, url: &str, user: &str, password: &str, now: i64) -> Result<(Account, Report), String> {
    let url = if url.contains("://") { url.to_string() } else { format!("https://{url}") };
    if !allowed(&url) {
        return Err("only https:// addresses (or this computer)".into());
    }
    if Accounts::load(config_day).list.iter().any(|a| a.kind == Kind::CalDav && a.url.trim_end_matches('/') == url.trim_end_matches('/') && a.user == user) {
        return Err(format!("{user} @ {url} is already added"));
    }
    let t = Ureq::default();
    let mut probe = CalDav { t: &t, url: url.clone(), user: user.into(), password: password.into() };
    let cals = probe.calendars().map_err(|e| e.to_string())?;
    if cals.is_empty() {
        return Err("signed in, but found no calendars with events".into());
    }
    let host = url.split("://").nth(1).unwrap_or(&url).split('/').next().unwrap_or("CalDAV").to_string();
    let id = format!("caldav-{}", &glasslet_shell::id::new()[18..].to_lowercase());
    glasslet_shell::secrets::set(SECRET_SERVICE, &id, password).map_err(|e| format!("keychain: {e}"))?;
    let acc = Account { id: id.clone(), kind: Kind::CalDav, name: format!("{user} @ {host}"), url, user: user.into(), calendars: vec![], on: true, ignored: vec![] };
    push_account(config_day, state_day, acc)?;
    let rep = sync_with(&t, store, config_day, state_day, Some(&id), now).into_iter().next().map(|x| x.1).unwrap_or_default();
    let acc = Accounts::load(config_day).get(&id).cloned().ok_or("account not saved")?;
    Ok((acc, rep))
}

/// Adds a Google account: keeps the client file, signs in in the browser.
pub fn add_google(store: &mut Store, config_day: &Path, state_day: &Path, client_text: Option<&str>, open: &dyn Fn(&str), now: impl Fn() -> i64) -> Result<(Account, Report), String> {
    let suite = config_day.parent().unwrap_or(config_day);
    let text = match client_text {
        Some(t) => {
            glasslet_google::oauth::save_client(suite, t)?;
            t.to_string()
        }
        None => std::fs::read_to_string(google_client_file(config_day)).map_err(|_| "first give the Google OAuth client file (DAY-DESIGN §31.6)".to_string())?,
    };
    let client = Client::parse(&text)?;
    let t = Ureq::default();
    let tokens = google::sign_in(&t, &client, open, &now).map_err(|e| e.to_string())?;
    if tokens.refresh.is_empty() {
        return Err("Google gave no refresh token; remove Glasslet from your Google account's third-party access and try again".into());
    }
    let id = format!("google-{}", &glasslet_shell::id::new()[18..].to_lowercase());
    glasslet_shell::secrets::set(SECRET_SERVICE, &id, &tokens.refresh).map_err(|e| format!("keychain: {e}"))?;
    let acc = Account { id: id.clone(), kind: Kind::Google, name: "Google".into(), url: "https://www.googleapis.com/calendar/v3".into(), user: String::new(), calendars: vec![], on: true, ignored: vec![] };
    push_account(config_day, state_day, acc)?;
    let rep = sync_with(&t, store, config_day, state_day, Some(&id), now()).into_iter().next().map(|x| x.1).unwrap_or_default();
    let acc = Accounts::load(config_day).get(&id).cloned().ok_or("account not saved")?;
    Ok((acc, rep))
}

/// Removes an account: its secret and sync state. Its local calendars stay
/// (no longer synced); nothing on the server changes.
pub fn remove(config_day: &Path, state_day: &Path, id: &str) -> Result<Account, String> {
    let _lock = sync_lock(state_day)?;
    let mut accounts = Accounts::load(config_day);
    let acc = accounts.get(id).cloned().ok_or_else(|| format!("no account {id}"))?;
    let _ = glasslet_shell::secrets::delete(SECRET_SERVICE, &acc.id);
    let _ = std::fs::remove_file(State::file(state_day, &acc.id));
    accounts.list.retain(|a| a.id != acc.id);
    accounts.save(config_day).map_err(|e| e.to_string())?;
    Ok(acc)
}
