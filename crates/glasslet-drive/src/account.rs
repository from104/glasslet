//! The one Google sign-in of the Suite and what syncs (`<config>/sync.json`).

use std::path::PathBuf;

use glasslet_google::drive::{Drive, SCOPE_APPDATA};
use glasslet_google::http::{NetError, Transport, Ureq};
use glasslet_google::oauth::{self, RefreshToken, Tokens};
use serde_json::{Map, Value, json};

/// The OS keychain entry of the refresh token.
pub const SECRET_SERVICE: &str = "glasslet";
pub const SECRET_KEY: &str = "google-drive";

/// Google Tasks (Todo's mirror). Every Suite sign-in asks for it, so one
/// consent (from Todo, Memo, Settings or the CLI) covers the whole Suite;
/// a person who unticks it just keeps the mirror off.
pub const SCOPE_TASKS: &str = "https://www.googleapis.com/auth/tasks";

/// The scopes a sign-in asks for: Drive's app folder and Tasks, the ones
/// granted before, and what the app adds (each once).
pub fn wanted_scopes(saved: &[String], extra: &[&str]) -> Vec<String> {
    let mut scopes: Vec<String> = vec![SCOPE_APPDATA.to_string(), SCOPE_TASKS.to_string()];
    for s in saved.iter().map(String::as_str).chain(extra.iter().copied()) {
        if !scopes.iter().any(|x| x == s) {
            scopes.push(s.to_string());
        }
    }
    scopes
}
/// Where Memo kept it before the Suite had one sign-in (moved once).
const OLD_SERVICE: &str = "glasslet-memo";
const OLD_KEY: &str = "google";

/// Where the sync files live.
#[derive(Clone, Debug)]
pub struct Paths {
    /// `~/.config/glasslet`: sync.json, the OAuth client file, app folders.
    pub config_root: PathBuf,
    /// `~/.local/state/glasslet`: the sync lock and each part's state.
    pub state_root: PathBuf,
}

impl Paths {
    pub fn default_places() -> Option<Paths> {
        Some(Paths { config_root: glasslet_shell::paths::config_root()?, state_root: glasslet_shell::paths::state_root()? })
    }
    /// With `--config-dir`: everything under it.
    pub fn under(config_root: PathBuf) -> Paths {
        Paths { state_root: config_root.join("state"), config_root }
    }
    /// One app's sync state folder (`<state>/<app>`).
    pub fn state(&self, app: &str) -> PathBuf {
        self.state_root.join(app)
    }
}

/// `sync.json`: on or off, for whom, which parts, which scopes were granted.
/// No secrets. Unknown keys are kept (a newer app's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    pub google: bool,
    pub email: String,
    /// Memo's memos (MEMO-SYNC-DESIGN).
    pub memos: bool,
    /// Every app's settings and histories (SUITE-SYNC-DESIGN).
    pub settings: bool,
    /// Todo's tasks through Drive (TODO-SYNC-DESIGN).
    pub todo: bool,
    /// Todo with Google Tasks (needs the tasks scope).
    pub gtasks: bool,
    /// Scopes the sign-in was granted.
    pub scopes: Vec<String>,
    pub extra: Map<String, Value>,
}

impl Config {
    fn file(p: &Paths) -> PathBuf {
        p.config_root.join("sync.json")
    }

    pub fn load(p: &Paths) -> Config {
        let text = match std::fs::read_to_string(Self::file(p)) {
            Ok(t) => t,
            // Only a missing sync.json takes Memo's older one; a broken one is off.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::migrated(p),
            Err(_) => return Config::default(),
        };
        let Some(Value::Object(mut o)) = serde_json::from_str(&text).ok() else { return Config::default() };
        let b = |o: &mut Map<String, Value>, k: &str, d: bool| o.remove(k).and_then(|v| v.as_bool()).unwrap_or(d);
        let google = b(&mut o, "google", false);
        let memos = b(&mut o, "memos", true);
        let settings = b(&mut o, "settings", true);
        let todo = b(&mut o, "todo", false);
        let gtasks = b(&mut o, "gtasks", false);
        let email = o.remove("email").and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
        let scopes = o.remove("scopes").and_then(|v| v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())).unwrap_or_default();
        o.remove("v");
        Config { google, email, memos, settings, todo, gtasks, scopes, extra: o }
    }

    /// Before sync.json: Memo's own `memo/sync.json` (moved once).
    fn migrated(p: &Paths) -> Config {
        let old = p.config_root.join("memo").join("sync.json");
        let v: Value = std::fs::read_to_string(old).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let google = v.get("google").and_then(Value::as_bool).unwrap_or(false);
        Config {
            google,
            email: v.get("email").and_then(Value::as_str).unwrap_or("").into(),
            memos: true,
            settings: true,
            scopes: if google { vec![SCOPE_APPDATA.into()] } else { vec![] },
            ..Config::default()
        }
    }

    pub fn save(&self, p: &Paths) -> Result<(), String> {
        let mut o = self.extra.clone();
        for (k, v) in [
            ("v", json!(1)),
            ("google", json!(self.google)),
            ("email", json!(self.email)),
            ("memos", json!(self.memos)),
            ("settings", json!(self.settings)),
            ("todo", json!(self.todo)),
            ("gtasks", json!(self.gtasks)),
            ("scopes", json!(self.scopes)),
        ] {
            o.insert(k.into(), v);
        }
        std::fs::create_dir_all(&p.config_root).map_err(|e| e.to_string())?;
        glasslet_shell::paths::write_atomic(&Self::file(p), &(serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n")).map_err(|e| e.to_string())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub config: Config,
    /// A refresh token is in the keychain (reads the keychain: not on a UI thread).
    pub signed_in: bool,
    pub has_client: bool,
}

/// Reads only (never moves Memo's older keychain entry).
pub fn status(p: &Paths) -> Status {
    let has = |s, k| glasslet_shell::secrets::get(s, k).ok().flatten().is_some();
    Status { config: Config::load(p), signed_in: has(SECRET_SERVICE, SECRET_KEY) || has(OLD_SERVICE, OLD_KEY), has_client: oauth::has_client(&p.config_root) }
}

/// The refresh token (moves Memo's older entry once).
pub fn refresh_token() -> Result<Option<String>, String> {
    if let Some(t) = glasslet_shell::secrets::get(SECRET_SERVICE, SECRET_KEY).map_err(|e| format!("keychain: {e}"))? {
        return Ok(Some(t));
    }
    let old = glasslet_shell::secrets::get(OLD_SERVICE, OLD_KEY).map_err(|e| format!("keychain: {e}"))?;
    if let Some(t) = &old {
        glasslet_shell::secrets::set(SECRET_SERVICE, SECRET_KEY, t).map_err(|e| format!("keychain: {e}"))?;
        let _ = glasslet_shell::secrets::delete(OLD_SERVICE, OLD_KEY);
    }
    Ok(old)
}

/// Signs in in the browser for Drive's app data folder plus `extra`
/// scopes (and every scope granted before, so one app's sign-in never
/// takes another's away). Keeps the refresh token in the keychain and
/// turns sync on. Returns the account's email.
pub fn sign_in(p: &Paths, client_text: Option<&str>, extra: &[&str], open: &dyn Fn(&str)) -> Result<String, String> {
    sign_in_until(p, client_text, extra, open, &std::sync::atomic::AtomicBool::new(false))
}

/// [`sign_in`] that ends as soon as `cancel` is set (nothing saved).
pub fn sign_in_until(p: &Paths, client_text: Option<&str>, extra: &[&str], open: &dyn Fn(&str), cancel: &std::sync::atomic::AtomicBool) -> Result<String, String> {
    let client = match client_text {
        Some(t) => oauth::save_client(&p.config_root, t)?,
        None => oauth::load_client(&p.config_root)?,
    };
    let c = Config::load(p);
    let scopes = wanted_scopes(&c.scopes, extra);
    let t = Ureq::default();
    let now = glasslet_shell::time::now_ms;
    let tokens = oauth::sign_in_until(&t, &client, &scopes.join(" "), "Glasslet", open, now, cancel).map_err(|e| e.to_string())?;
    if tokens.refresh.is_empty() {
        return Err("Google gave no refresh token; remove Glasslet from your Google account's third-party access and try again".into());
    }
    // Google's consent screen lets a person untick a scope: record what it
    // granted, not what was asked (unknown: what was asked, as before).
    // Google's own answer first; token info only when it said nothing.
    let granted = if tokens.scope.is_empty() { granted_scopes(&t, &tokens.access) } else { Some(tokens.scope.clone()) };
    let scopes = match granted {
        // (Drive's own scope is checked by the Drive call below.)
        Some(g) => scopes.into_iter().filter(|s| s == SCOPE_APPDATA || g.contains(s)).collect(),
        None => scopes,
    };
    let refresh = tokens.refresh.clone();
    let mut d = Drive::with_tokens(&t, client, tokens, now());
    let email = d.email().map_err(|e| format!("Drive: {e} (is the Google Drive API on in your Cloud project?)"))?;
    glasslet_shell::secrets::set(SECRET_SERVICE, SECRET_KEY, &refresh).map_err(|e| format!("keychain: {e}"))?;
    // Read again: the browser took minutes, another app may have saved.
    let mut c = Config::load(p);
    c.google = true;
    c.email = email.clone();
    c.scopes = scopes;
    c.save(p)?;
    Ok(email)
}

/// The scopes an access token carries (Google's token info), `None` when
/// that cannot be asked. The token goes in the body, never the address.
pub fn granted_scopes(t: &dyn Transport, access: &str) -> Option<Vec<String>> {
    let headers = [("Content-Type".to_string(), "application/x-www-form-urlencoded".to_string())];
    let r = t.send("POST", TOKEN_INFO, &headers, Some(&glasslet_google::http::form(&[("access_token", access)]))).ok()?;
    if !r.ok() {
        return None;
    }
    let v: Value = serde_json::from_str(&r.body).ok()?;
    Some(v.get("scope")?.as_str()?.split_whitespace().map(str::to_string).collect())
}

const TOKEN_INFO: &str = "https://oauth2.googleapis.com/tokeninfo";

/// Turns Drive sync off and forgets the sign-in on this PC (nothing on
/// Drive or on this PC is deleted). Each part's state is the part's to
/// clear (a later sign-in starts it over as a first sync, a union).
pub fn sign_out(p: &Paths) -> Result<(), String> {
    let _lock = lock(p)?;
    glasslet_shell::secrets::delete(SECRET_SERVICE, SECRET_KEY).map_err(|e| format!("keychain: {e}"))?;
    let _ = glasslet_shell::secrets::delete(OLD_SERVICE, OLD_KEY);
    let mut c = Config::load(p);
    c.google = false;
    // The mirror is the sign-in's: it never outlives it (agy 2차 #5a).
    c.gtasks = false;
    // The next sign-in may be another account: ask only for what is needed then.
    c.email.clear();
    c.scopes.clear();
    c.save(p)
}

/// The Suite's sync lock: one sync run at a time on this PC (every part,
/// the app and the CLI). Kept fresh while held. Never taken by a save.
pub fn lock(p: &Paths) -> Result<glasslet_shell::paths::DirLock, String> {
    glasslet_shell::paths::DirLock::try_acquire_for(&p.state_root.join("sync"), std::time::Duration::from_secs(10))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "another sync is running; trying again soon".to_string())
        .map(glasslet_shell::paths::DirLock::keep_fresh)
}

/// Why a signed-in client could not be made.
#[derive(Clone, Debug, PartialEq)]
pub enum Need {
    /// Sync is off in sync.json.
    Off,
    /// No refresh token here: sign in again.
    SignIn,
    /// Something else (no client file, the keychain): the message.
    Error(String),
}

impl std::fmt::Display for Need {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Need::Off => write!(f, "Google sync is off (glasslet-cli sync google)"),
            Need::SignIn => write!(f, "no saved Google sign-in on this PC; sign in again"),
            Need::Error(e) => write!(f, "{e}"),
        }
    }
}

/// The refresh token and client, for any Google API the sign-in has a
/// scope for (Drive, Tasks…): `bearer()` gives a header value.
pub fn token_source(p: &Paths) -> Result<RefreshToken, Need> {
    if !Config::load(p).google {
        return Err(Need::Off);
    }
    let refresh = refresh_token().map_err(Need::Error)?.ok_or(Need::SignIn)?;
    let client = oauth::load_client(&p.config_root).map_err(Need::Error)?;
    Ok(RefreshToken { client, tokens: Tokens { refresh, ..Tokens::default() } })
}

/// A signed-in Drive client on `t`.
pub fn drive<'t>(p: &Paths, t: &'t Ureq, now: i64) -> Result<Drive<'t>, Need> {
    Ok(Drive::with_source(t, Box::new(token_source(p)?), now))
}

/// True when the error means "sign in again" (pause, do not retry).
pub fn is_auth(e: &NetError) -> bool {
    matches!(e, NetError::Auth(_))
}

/// True when the network could not be reached (wait quietly, try again).
pub fn is_offline(e: &NetError) -> bool {
    e.is_offline()
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn every_sign_in_asks_for_drive_and_tasks_once() {
        assert_eq!(wanted_scopes(&[], &[]), [SCOPE_APPDATA, SCOPE_TASKS]);
        assert_eq!(wanted_scopes(&[SCOPE_TASKS.into(), "x".into()], &[SCOPE_TASKS, "y"]), [SCOPE_APPDATA, SCOPE_TASKS, "x", "y"]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_keeps_unknown_keys_and_migrates_memo() {
        let base = std::env::temp_dir().join(format!("glasslet-drive-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let p = Paths::under(base.clone());
        std::fs::create_dir_all(base.join("memo")).unwrap();
        std::fs::write(base.join("memo/sync.json"), r#"{"google":true,"email":"a@b"}"#).unwrap();
        let c = Config::load(&p);
        assert!(c.google && c.memos && c.settings && !c.todo);
        assert_eq!(c.email, "a@b");
        let mut c = c;
        c.extra.insert("future".into(), json!(3));
        c.todo = true;
        c.save(&p).unwrap();
        let d = Config::load(&p);
        assert_eq!(d, c);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn offline_is_only_an_unreachable_network() {
        assert!(is_offline(&NetError::Net("dns error: failed to lookup".into())));
        assert!(is_offline(&NetError::Net("timed out".into())));
        for e in [NetError::Auth("401".into()), NetError::Status(500, "x".into()), NetError::Parse("x".into()), NetError::Insecure] {
            assert!(!is_offline(&e), "{e}");
        }
        assert!(!is_auth(&NetError::Net("x".into())));
    }

    struct Answer(u16, &'static str, std::cell::RefCell<Vec<(String, String, String)>>);

    impl Transport for Answer {
        fn send(&self, method: &str, url: &str, _h: &[(String, String)], body: Option<&str>) -> Result<glasslet_google::http::Resp, NetError> {
            self.2.borrow_mut().push((method.into(), url.into(), body.unwrap_or_default().into()));
            Ok(glasslet_google::http::Resp { status: self.0, body: self.1.into(), ..Default::default() })
        }
    }

    #[test]
    fn granted_scopes_are_what_google_says() {
        let t = Answer(200, r#"{"scope": "https://www.googleapis.com/auth/drive.appdata openid", "expires_in": 3000}"#, Default::default());
        assert_eq!(granted_scopes(&t, "TOKEN"), Some(vec![SCOPE_APPDATA.to_string(), "openid".to_string()]));
        let (m, url, body) = t.2.borrow()[0].clone();
        assert!(m == "POST" && !url.contains("TOKEN") && body.contains("TOKEN"), "the token is never in the address");
        assert_eq!(granted_scopes(&Answer(400, "{}", Default::default()), "T"), None);
    }
}
