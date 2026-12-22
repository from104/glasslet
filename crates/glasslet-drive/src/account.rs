//! The Suite's Google accounts and what syncs (`<config>/sync.json`,
//! GOOGLE-ACCOUNTS-DESIGN): a list of accounts, each with its refresh
//! tokens in the OS keychain, and one of them the Drive account that
//! Memo, Todo and the settings sync through.

use std::path::PathBuf;

use glasslet_google::drive::Drive;
pub use glasslet_google::drive::SCOPE_APPDATA;
use glasslet_google::http::{NetError, Transport, Ureq};
use glasslet_google::oauth::{self, Ask, RefreshToken, Tokens};
use serde_json::{Map, Value, json};

/// The OS keychain service of every account's refresh tokens.
pub const SECRET_SERVICE: &str = "glasslet";
/// The key of the one sign-in before there were several (the Drive
/// account's first key after the move, GOOGLE-ACCOUNTS-DESIGN §4.2).
pub const SECRET_KEY: &str = "google-drive";

/// Google Tasks (Todo's mirror). Only Todo asks for it (its Drive sign-in
/// and its Google Tasks switch): it is a sensitive scope, so a sign-in from
/// another app that asked for it showed Google's "unverified app" page. An
/// account that granted it once keeps it (its saved scopes are asked again).
pub const SCOPE_TASKS: &str = "https://www.googleapis.com/auth/tasks";
/// Google Calendar's scopes start so (Day's own are narrower ones).
pub const SCOPE_CALENDAR: &str = "https://www.googleapis.com/auth/calendar";
/// Who signed in (GOOGLE-ACCOUNTS-DESIGN §3.1): asked with every sign-in.
pub const SCOPES_WHO: [&str; 2] = ["openid", "email"];

/// The scopes a Drive sign-in asks for: Drive's app folder, the ones
/// granted before, and what the app adds (each once).
pub fn wanted_scopes(saved: &[String], extra: &[&str]) -> Vec<String> {
    let mut scopes: Vec<String> = vec![SCOPE_APPDATA.to_string()];
    add_scopes(
        &mut scopes,
        saved
            .iter()
            .map(String::as_str)
            .chain(extra.iter().copied()),
    );
    scopes
}

fn add_scopes<'a>(to: &mut Vec<String>, more: impl Iterator<Item = &'a str>) {
    for s in more {
        if !to.iter().any(|x| x == s) {
            to.push(s.to_string());
        }
    }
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
    #[must_use]
    pub fn default_places() -> Option<Paths> {
        Some(Paths {
            config_root: glasslet_shell::paths::config_root()?,
            state_root: glasslet_shell::paths::state_root()?,
        })
    }
    /// With `--config-dir`: everything under it.
    #[must_use]
    pub fn under(config_root: PathBuf) -> Paths {
        Paths {
            state_root: config_root.join("state"),
            config_root,
        }
    }
    /// One app's sync state folder (`<state>/<app>`).
    #[must_use]
    pub fn state(&self, app: &str) -> PathBuf {
        self.state_root.join(app)
    }
}

/// One refresh token of an account: its keychain key and what Google
/// granted it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Key {
    pub k: String,
    pub scopes: Vec<String>,
}

/// A Google account signed in on this PC. No secrets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Account {
    /// [`id_of`] its email: the same on every PC.
    pub id: String,
    pub email: String,
    /// Its refresh tokens (usually one; two after Day's older sign-in was
    /// moved over, until the next sign-in of this account joins them).
    pub keys: Vec<Key>,
    /// Its Google Tasks mirror is on (not the Drive account's: that one is
    /// [`Config::gtasks`]).
    pub tasks: bool,
}

impl Account {
    /// Every scope its tokens were granted.
    pub fn scopes(&self) -> Vec<String> {
        let mut s = Vec::new();
        for k in &self.keys {
            add_scopes(&mut s, k.scopes.iter().map(String::as_str));
        }
        s
    }

    #[must_use]
    pub fn has(&self, scope: &str) -> bool {
        self.keys
            .iter()
            .any(|k| k.scopes.iter().any(|s| s == scope))
    }

    /// The token to use for `scope` (the first that has it).
    #[must_use]
    pub fn key_for(&self, scope: &str) -> Option<&Key> {
        self.key_for_all(&[scope])
    }

    /// The token that has every one of `scopes` (one call may need two).
    #[must_use]
    pub fn key_for_all(&self, scopes: &[&str]) -> Option<&Key> {
        self.keys
            .iter()
            .find(|k| scopes.iter().all(|w| k.scopes.iter().any(|s| s == w)))
    }
}

/// An account's id: `g` and the first 12 hex digits of the SHA-256 of its
/// lower-case email. Names files, never the email (§2).
#[must_use]
pub fn id_of(email: &str) -> String {
    let h = glasslet_google::hash::hex(&oauth::sha256(email.trim().to_lowercase().as_bytes()));
    format!("g{}", &h[..12])
}

/// Which of Todo's syncs are on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TodoSync {
    /// Todo's tasks through Drive (TODO-SYNC-DESIGN).
    pub todo: bool,
    /// Todo with Google Tasks through the Drive account.
    pub gtasks: bool,
}

/// `sync.json`: the accounts, which one Drive syncs through, which parts
/// sync. No secrets. Unknown keys are kept (a newer app's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Config {
    /// The Drive account is set (Drive sync on). Written for older apps.
    pub google: bool,
    /// The Drive account's email (written for older apps).
    pub email: String,
    /// Memo's memos (MEMO-SYNC-DESIGN).
    pub memos: bool,
    /// Every app's settings and histories (SUITE-SYNC-DESIGN).
    pub settings: bool,
    pub todo_sync: TodoSync,
    /// The Drive account's scopes (written for older apps).
    pub scopes: Vec<String>,
    /// Every account on this PC, in the order added.
    pub accounts: Vec<Account>,
    /// The Drive account's id ("" none).
    pub drive: String,
    pub extra: Map<String, Value>,
}

impl Config {
    fn file(p: &Paths) -> PathBuf {
        p.config_root.join("sync.json")
    }

    #[must_use]
    pub fn load(p: &Paths) -> Config {
        let text = match std::fs::read_to_string(Self::file(p)) {
            Ok(t) => t,
            // Only a missing sync.json takes Memo's older one; a broken one is off.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::migrated(p),
            Err(_) => return Config::default(),
        };
        Self::parse(&text)
    }

    /// The account list only when sync.json was read and understood: None
    /// for a missing, unreadable or broken file. For deciding an account
    /// is gone (Day forgets a link only on a sure answer).
    #[must_use]
    pub fn load_sure(p: &Paths) -> Option<Config> {
        let text = std::fs::read_to_string(Self::file(p)).ok()?;
        // Written by this version: an `accounts` list of rows with addresses.
        // An older Glasslet's sync.json has none, which says nothing about
        // what was removed (agy implementation audit #5).
        let v: Value = serde_json::from_str(&text).ok()?;
        let rows = v.get("accounts")?.as_array()?;
        if !rows.iter().all(|r| {
            r.get("email")
                .and_then(Value::as_str)
                .is_some_and(|e| !e.is_empty())
        }) {
            return None;
        }
        Some(Self::parse(&text))
    }

    fn parse(text: &str) -> Config {
        let Some(Value::Object(mut o)) = serde_json::from_str(text).ok() else {
            return Config::default();
        };
        let b = |o: &mut Map<String, Value>, k: &str, d: bool| {
            o.remove(k).and_then(|v| v.as_bool()).unwrap_or(d)
        };
        let strs = |v: Option<&Value>| -> Vec<String> {
            v.and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let google = b(&mut o, "google", false);
        let memos = b(&mut o, "memos", true);
        let settings = b(&mut o, "settings", true);
        let todo = b(&mut o, "todo", false);
        let gtasks = b(&mut o, "gtasks", false);
        let email = o
            .remove("email")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        let scopes = strs(o.remove("scopes").as_ref());
        let listed = o.remove("accounts");
        let drive = o
            .remove("drive")
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        o.remove("v");
        let accounts: Vec<Account> = match &listed {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|x| {
                    let email = x.get("email")?.as_str()?.to_string();
                    let keys = x
                        .get("keys")
                        .and_then(Value::as_array)
                        .map(|ks| {
                            ks.iter()
                                .filter_map(|k| {
                                    Some(Key {
                                        k: k.get("k")?.as_str()?.to_string(),
                                        scopes: strs(k.get("scopes")),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let id = x
                        .get("id")
                        .and_then(Value::as_str)
                        .map_or_else(|| id_of(&email), str::to_string);
                    Some(Account {
                        id,
                        email,
                        keys,
                        tasks: x.get("tasks").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect(),
            // Before the list (one sign-in): that sign-in is the Drive account.
            _ if google => vec![Account {
                id: id_of(&email),
                email: email.clone(),
                keys: vec![Key {
                    k: SECRET_KEY.into(),
                    scopes: scopes.clone(),
                }],
                tasks: false,
            }],
            _ => Vec::new(),
        };
        let mut c = Config {
            google,
            email,
            memos,
            settings,
            todo_sync: TodoSync { todo, gtasks },
            scopes,
            accounts,
            drive,
            extra: o,
        };
        if listed.is_none() && google {
            c.drive = c.accounts[0].id.clone();
        }
        // An older app signed out (google false): no Drive account.
        if !c.google || c.account(&c.drive).is_none() {
            c.drive.clear();
            c.google = false;
        }
        c
    }

    /// Before sync.json: Memo's own `memo/sync.json` (moved once).
    fn migrated(p: &Paths) -> Config {
        let old = p.config_root.join("memo").join("sync.json");
        let v: Value = std::fs::read_to_string(old)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let google = v.get("google").and_then(Value::as_bool).unwrap_or(false);
        let email = v
            .get("email")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let scopes: Vec<String> = if google {
            vec![SCOPE_APPDATA.into()]
        } else {
            vec![]
        };
        let accounts = if google {
            vec![Account {
                id: id_of(&email),
                email: email.clone(),
                keys: vec![Key {
                    k: SECRET_KEY.into(),
                    scopes: scopes.clone(),
                }],
                tasks: false,
            }]
        } else {
            vec![]
        };
        let drive = accounts.first().map(|a| a.id.clone()).unwrap_or_default();
        Config {
            google,
            email,
            memos: true,
            settings: true,
            scopes,
            accounts,
            drive,
            ..Config::default()
        }
    }

    /// Writes sync.json.
    ///
    /// # Errors
    ///
    /// When the config folder cannot be created or the file cannot be written.
    pub fn save(&self, p: &Paths) -> Result<(), String> {
        std::fs::create_dir_all(&p.config_root).map_err(|e| e.to_string())?;
        glasslet_shell::paths::write_atomic(&Self::file(p), &self.to_text())
            .map_err(|e| e.to_string())
    }

    fn to_text(&self) -> String {
        let mut o = self.extra.clone();
        // The older keys say what the Drive account is (older apps read them).
        let d = self.drive_account();
        let accounts: Vec<Value> = self.accounts.iter().map(|a| json!({"id": a.id, "email": a.email, "tasks": a.tasks, "keys": a.keys.iter().map(|k| json!({"k": k.k, "scopes": k.scopes})).collect::<Vec<_>>()})).collect();
        for (k, v) in [
            ("v", json!(1)),
            ("google", json!(d.is_some())),
            ("email", json!(d.map_or("", |a| a.email.as_str()))),
            ("memos", json!(self.memos)),
            ("settings", json!(self.settings)),
            ("todo", json!(self.todo_sync.todo)),
            ("gtasks", json!(self.todo_sync.gtasks && d.is_some())),
            ("scopes", json!(d.map(Account::scopes).unwrap_or_default())),
            ("accounts", Value::Array(accounts)),
            ("drive", json!(self.drive)),
        ] {
            o.insert(k.into(), v);
        }
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    /// Reads sync.json again, changes it and saves it, under a short lock
    /// of its own (five apps and the CLI write it; never the long sync lock).
    ///
    /// # Errors
    ///
    /// When the config lock stays busy for 10 s, or `sync.json` cannot be written.
    pub fn update<R>(p: &Paths, f: impl FnOnce(&mut Config) -> R) -> Result<R, String> {
        let _l = glasslet_shell::paths::DirLock::try_acquire_for(
            &p.state_root.join("sync-config"),
            std::time::Duration::from_secs(10),
        )
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "sync.json is busy; try again".to_string())?;
        let mut c = Config::load(p);
        let r = f(&mut c);
        c.sync_old_keys();
        c.save(p)?;
        Ok(r)
    }

    /// The older keys follow the Drive account (as saved).
    fn sync_old_keys(&mut self) {
        let d = self.drive_account().cloned();
        self.google = d.is_some();
        self.email = d.as_ref().map(|a| a.email.clone()).unwrap_or_default();
        self.scopes = d.as_ref().map(Account::scopes).unwrap_or_default();
        if d.is_none() {
            self.drive.clear();
            self.todo_sync.gtasks = false;
        }
    }

    /// With `email` signed in as the Drive account, granted `scopes` (its
    /// token's key named as a sign-in names it). For tests and tools.
    #[must_use]
    pub fn with_drive(mut self, email: &str, scopes: &[&str]) -> Config {
        let id = id_of(email);
        self.accounts.retain(|a| a.id != id);
        self.accounts.push(Account {
            id: id.clone(),
            email: email.to_lowercase(),
            keys: vec![Key {
                k: format!("google-{id}"),
                scopes: scopes
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect(),
            }],
            tasks: false,
        });
        self.drive = id;
        self.sync_old_keys();
        self
    }

    #[must_use]
    pub fn account(&self, id: &str) -> Option<&Account> {
        if id.is_empty() {
            return None;
        }
        self.accounts.iter().find(|a| a.id == id)
    }

    fn account_mut(&mut self, id: &str) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|a| a.id == id)
    }

    /// By id or email (the CLI's argument).
    #[must_use]
    pub fn find(&self, who: &str) -> Option<&Account> {
        let w = who.trim().to_lowercase();
        self.accounts
            .iter()
            .find(|a| a.id == w || a.email.to_lowercase() == w)
    }

    #[must_use]
    pub fn drive_account(&self) -> Option<&Account> {
        self.account(&self.drive)
    }

    /// The accounts whose Google Tasks mirror runs: the Drive account
    /// first (when its mirror is on), then the others with theirs on.
    #[must_use]
    pub fn tasks_accounts(&self) -> Vec<&Account> {
        let mut v: Vec<&Account> = self
            .drive_account()
            .filter(|_| self.todo_sync.gtasks)
            .into_iter()
            .collect();
        v.extend(
            self.accounts
                .iter()
                .filter(|a| a.id != self.drive && a.tasks),
        );
        v
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub config: Config,
    /// The Drive account's refresh token is in the keychain (reads the
    /// keychain: not on a UI thread).
    pub signed_in: bool,
    pub has_client: bool,
}

/// Reads only (moves nothing).
#[must_use]
pub fn status(p: &Paths) -> Status {
    let c = Config::load(p);
    let has = |s, k| glasslet_shell::secrets::get(s, k).ok().flatten().is_some();
    let signed_in = c.drive_account().is_some_and(|a| {
        a.keys
            .iter()
            .any(|k| has(SECRET_SERVICE, &k.k) || (k.k == SECRET_KEY && has(OLD_SERVICE, OLD_KEY)))
    });
    Status {
        signed_in,
        has_client: oauth::has_client(&p.config_root),
        config: c,
    }
}

/// Where refresh tokens are kept: the OS keychain, or a map in tests.
pub trait Vault {
    /// Reads the secret stored under `key`; none when there is none.
    ///
    /// # Errors
    ///
    /// When the keychain cannot be read.
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    /// Stores `secret` under `key`.
    ///
    /// # Errors
    ///
    /// When the keychain cannot be written.
    fn set(&self, key: &str, secret: &str) -> Result<(), String>;
    /// Gone already is no failure.
    ///
    /// # Errors
    ///
    /// When the keychain cannot be written.
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// The keychain (`glasslet` service; Memo's older entry read once).
pub struct Keychain;

impl Vault for Keychain {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        if let Some(t) = glasslet_shell::secrets::get(SECRET_SERVICE, key)
            .map_err(|e| format!("keychain: {e}"))?
        {
            return Ok(Some(t));
        }
        if key != SECRET_KEY {
            return Ok(None);
        }
        let old = glasslet_shell::secrets::get(OLD_SERVICE, OLD_KEY)
            .map_err(|e| format!("keychain: {e}"))?;
        if let Some(t) = &old {
            glasslet_shell::secrets::set(SECRET_SERVICE, SECRET_KEY, t)
                .map_err(|e| format!("keychain: {e}"))?;
            let _ = glasslet_shell::secrets::delete(OLD_SERVICE, OLD_KEY);
        }
        Ok(old)
    }
    fn set(&self, key: &str, secret: &str) -> Result<(), String> {
        glasslet_shell::secrets::set(SECRET_SERVICE, key, secret)
            .map_err(|e| format!("keychain: {e}"))
    }
    fn delete(&self, key: &str) -> Result<(), String> {
        glasslet_shell::secrets::delete(SECRET_SERVICE, key)
            .map_err(|e| format!("keychain: {e}"))?;
        if key == SECRET_KEY {
            glasslet_shell::secrets::delete(OLD_SERVICE, OLD_KEY)
                .map_err(|e| format!("keychain: {e}"))?;
        }
        Ok(())
    }
}

/// The Drive account's refresh token (moves Memo's older entry once).
///
/// # Errors
///
/// When the keychain cannot be read or the older entry cannot be moved.
pub fn refresh_token(p: &Paths) -> Result<Option<String>, String> {
    let c = Config::load(p);
    match c
        .drive_account()
        .and_then(|a| a.key_for(SCOPE_APPDATA).or(a.keys.first()))
    {
        Some(k) => Keychain.get(&k.k),
        None => Ok(None),
    }
}

/// Which account a sign-in is for (GOOGLE-ACCOUNTS-DESIGN §3.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum For {
    /// The Drive account (signs it in again; with none, the account that
    /// comes back becomes it).
    Drive,
    /// This account, again or with more scopes (`login_hint`).
    Account(String),
    /// Another account (Google's account chooser).
    New,
}

/// What a sign-in did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signed {
    pub id: String,
    pub email: String,
    /// Not on this PC before.
    pub added: bool,
    /// It is the Drive account now.
    pub drive: bool,
    /// Someone else came back than the account asked for (that account is
    /// untouched; this one was added or signed in again).
    pub other: bool,
}

/// What a finished browser sign-in gave, before it is recorded.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Came {
    pub email: String,
    pub refresh: String,
    pub scopes: Vec<String>,
}

/// Never shows the token (as `Tokens` does).
impl std::fmt::Debug for Came {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Came")
            .field("email", &self.email)
            .field("refresh", &if self.refresh.is_empty() { "" } else { "…" })
            .field("scopes", &self.scopes)
            .finish()
    }
}

/// A keychain key for a new token of account `id` that no saved key has:
/// `google-<id>` for the first, a fresh name after it. Never overwriting a
/// live key means a narrower consent cannot replace a token before sync.json
/// says so, and a removal running at the same time deletes only the keys it
/// read (agy implementation audit #1, #2).
fn new_key(c: &Config, id: &str) -> String {
    let first = format!("google-{id}");
    let used = |k: &str| c.accounts.iter().any(|a| a.keys.iter().any(|x| x.k == k));
    if !used(&first) {
        return first;
    }
    loop {
        let k = format!(
            "google-{id}-{}",
            glasslet_shell::id::new()[18..].to_lowercase()
        );
        if !used(&k) {
            return k;
        }
    }
}

/// The scopes to ask for `who` with `extra` added.
pub fn scopes_for(c: &Config, who: &For, extra: &[&str]) -> Vec<String> {
    let target = match who {
        For::Drive => c.drive_account(),
        For::Account(id) => c.account(id),
        For::New => None,
    };
    let is_drive = matches!(who, For::Drive) || target.is_some_and(|a| a.id == c.drive);
    let mut s = if is_drive {
        wanted_scopes(&[], &[])
    } else {
        Vec::new()
    };
    let saved = target.map(Account::scopes).unwrap_or_default();
    add_scopes(
        &mut s,
        saved
            .iter()
            .map(String::as_str)
            .chain(extra.iter().copied())
            .chain(SCOPES_WHO),
    );
    s
}

/// Records a finished sign-in (the keychain first, then sync.json; GOOGLE-
/// ACCOUNTS-DESIGN §3.2): the same account keeps one row and gets the new
/// token; an account other than the one asked for never replaces it.
///
/// # Errors
///
/// When the keychain or `sync.json` cannot be written, or the account that came back is not the one asked for.
pub fn record(p: &Paths, v: &dyn Vault, who: &For, came: &Came) -> Result<Signed, String> {
    let email = came.email.trim().to_lowercase();
    if email.is_empty() {
        return Err("could not tell which Google account signed in".into());
    }
    if came.refresh.is_empty() {
        return Err("Google gave no refresh token; remove Glasslet from your Google account's third-party access and try again".into());
    }
    let id = id_of(&email);
    let key = new_key(&Config::load(p), &id);
    v.set(&key, &came.refresh)?;
    let (signed, old) = Config::update(p, |c| {
        // A very old sync.json kept no address: its Drive account is this one.
        if *who == For::Drive
            && let Some(d) = c
                .drive_account()
                .filter(|d| d.email.is_empty())
                .map(|d| d.id.clone())
            && c.account(&id).is_none()
            && let Some(a) = c.account_mut(&d)
        {
            a.id.clone_from(&id);
            a.email.clone_from(&email);
            c.drive.clone_from(&id);
        }
        let asked = match who {
            For::Drive => c.drive.clone(),
            For::Account(a) => a.clone(),
            For::New => String::new(),
        };
        let added = c.account(&id).is_none();
        // An older key whose scopes the new token has is joined into it
        // (`include_granted_scopes`); one with a scope it lacks stays (agy
        // design #1: never lose a scope to a narrower consent).
        let covered = |k: &Key| k.scopes.iter().all(|s| came.scopes.contains(s));
        let (old, kept): (Vec<Key>, Vec<Key>) = c
            .account(&id)
            .map(|a| {
                a.keys
                    .iter()
                    .filter(|k| k.k != key)
                    .cloned()
                    .partition(covered)
            })
            .unwrap_or_default();
        let mut keys = vec![Key {
            k: key.clone(),
            scopes: came.scopes.clone(),
        }];
        keys.extend(kept);
        match c.account_mut(&id) {
            Some(a) => {
                a.email.clone_from(&email);
                a.keys = keys;
            }
            None => c.accounts.push(Account {
                id: id.clone(),
                email: email.clone(),
                keys,
                tasks: false,
            }),
        }
        if *who == For::Drive && c.drive.is_empty() {
            c.drive.clone_from(&id);
        }
        let other = !asked.is_empty() && asked != id;
        (
            Signed {
                drive: c.drive == id,
                id: id.clone(),
                email: email.clone(),
                added,
                other,
            },
            old,
        )
    })?;
    // The account's older tokens are in the new one (`include_granted_scopes`).
    // One the keychain keeps goes back in the row (after the new key), so
    // removing the account deletes it later; never a token no row knows of
    // (agy implementation audit #8).
    let stuck: Vec<Key> = old
        .into_iter()
        .filter(|k| v.delete(&k.k).is_err())
        .collect();
    if !stuck.is_empty() {
        Config::update(p, |c| {
            if let Some(a) = c.account_mut(&signed.id) {
                a.keys.extend(stuck);
            }
        })?;
    }
    Ok(signed)
}

/// Signs `who` in in the browser for its scopes and `extra`, keeps the
/// refresh token in the keychain and records the account.
///
/// # Errors
///
/// When the browser sign-in fails or is cancelled, or the token or the account record cannot be stored.
pub fn sign_in_for(
    p: &Paths,
    client_text: Option<&str>,
    who: &For,
    extra: &[&str],
    open: &dyn Fn(&str),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Signed, String> {
    let client = match client_text {
        Some(t) => oauth::save_client(&p.config_root, t)?,
        None => oauth::load_client(&p.config_root)?,
    };
    let c = Config::load(p);
    let scopes = scopes_for(&c, who, extra);
    let hint = match who {
        For::Drive => c.drive_account().map(|a| a.email.clone()),
        For::Account(id) => c.account(id).map(|a| a.email.clone()),
        For::New => None,
    };
    let ask = Ask {
        app: "Glasslet".into(),
        hint,
        choose: *who == For::New,
    };
    let t = Ureq::default();
    let now = glasslet_shell::time::now_ms;
    let tokens = oauth::sign_in_asking(&t, &client, &scopes.join(" "), &ask, open, now, cancel)
        .map_err(|e| e.to_string())?;
    // Google's consent screen lets a person untick a scope: record what it
    // granted (Google's answer, else token info), else what was asked.
    let granted = if tokens.scope.is_empty() {
        granted_scopes(&t, &tokens.access)
    } else {
        Some(tokens.scope.clone())
    };
    let scopes = granted.unwrap_or(scopes);
    let email = if tokens.email.is_empty() {
        who_is(&t, &client, &tokens, &scopes)?
    } else {
        tokens.email.clone()
    };
    record(
        p,
        &Keychain,
        who,
        &Came {
            email,
            refresh: tokens.refresh.clone(),
            scopes,
        },
    )
}

/// Who signed in when the token answer had no ID token: `OpenID`'s user
/// info, else Drive's `about` (that also checks Drive's API is on).
fn who_is(
    t: &Ureq,
    client: &oauth::Client,
    tokens: &Tokens,
    scopes: &[String],
) -> Result<String, String> {
    let headers = [(
        "Authorization".to_string(),
        format!("Bearer {}", tokens.access),
    )];
    if let Ok(r) = t.send("GET", USER_INFO, &headers, None)
        && r.ok()
        && let Some(e) = serde_json::from_str::<Value>(&r.body)
            .ok()
            .filter(|v| v.get("email_verified").and_then(Value::as_bool) != Some(false))
            .and_then(|v| {
                v.get("email")
                    .and_then(Value::as_str)
                    .map(str::to_lowercase)
            })
    {
        return Ok(e);
    }
    if scopes.iter().any(|s| s == SCOPE_APPDATA) {
        let mut d = Drive::with_tokens(
            t,
            client.clone(),
            tokens.clone(),
            glasslet_shell::time::now_ms(),
        );
        return d.email().map(|e| e.to_lowercase()).map_err(|e| {
            format!("Drive: {e} (is the Google Drive API on in your Cloud project?)")
        });
    }
    Err("could not tell which Google account signed in".into())
}

const USER_INFO: &str = "https://openidconnect.googleapis.com/v1/userinfo";

/// Signs the Drive account in for Drive's app data folder plus `extra`
/// (and every scope granted before). With no Drive account, the account
/// that signs in becomes it. Returns its email; an error when another
/// account came back (it is added, the Drive account stays).
///
/// # Errors
///
/// When the sign-in fails, or another account came back than the Drive account (it is added, the Drive account stays).
pub fn sign_in(
    p: &Paths,
    client_text: Option<&str>,
    extra: &[&str],
    open: &dyn Fn(&str),
) -> Result<String, String> {
    sign_in_until(
        p,
        client_text,
        extra,
        open,
        &std::sync::atomic::AtomicBool::new(false),
    )
}

/// [`sign_in`] that ends as soon as `cancel` is set (nothing saved).
///
/// # Errors
///
/// As `sign_in`, and when `cancel` is set.
pub fn sign_in_until(
    p: &Paths,
    client_text: Option<&str>,
    extra: &[&str],
    open: &dyn Fn(&str),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    let s = sign_in_for(p, client_text, &For::Drive, extra, open, cancel)?;
    let c = Config::load(p);
    if s.other {
        let d = c.drive_account().map_or("", |a| a.email.as_str());
        return Err(format!(
            "signed in as {}, not {d}: added it as another account; Drive sync stays with {d}",
            s.email
        ));
    }
    Ok(s.email)
}

/// The scopes an access token carries (Google's token info), `None` when
/// that cannot be asked. The token goes in the body, never the address.
pub fn granted_scopes(t: &dyn Transport, access: &str) -> Option<Vec<String>> {
    let headers = [(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    let r = t
        .send(
            "POST",
            TOKEN_INFO,
            &headers,
            Some(&glasslet_google::http::form(&[("access_token", access)])),
        )
        .ok()?;
    if !r.ok() {
        return None;
    }
    let v: Value = serde_json::from_str(&r.body).ok()?;
    Some(
        v.get("scope")?
            .as_str()?
            .split_whitespace()
            .map(str::to_string)
            .collect(),
    )
}

const TOKEN_INFO: &str = "https://oauth2.googleapis.com/tokeninfo";

/// What removing an account did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Removed {
    pub email: String,
    /// It was the Drive account: Drive sync is off now and each part's
    /// state is the caller's to forget.
    pub was_drive: bool,
    /// Keychain entries that could not be deleted after the row went
    /// (their errors; normally none).
    pub kept: Vec<String>,
}

/// Removes an account from this PC: its keychain entries and its row
/// (nothing on Google or in the data folders is deleted). Under the sync
/// lock, so no sync runs with it half gone; `then` runs inside it when it
/// was the Drive account (forgetting each part's state, agy design #3).
///
/// # Errors
///
/// When the sync lock stays busy, or the keychain or `sync.json` cannot be written.
pub fn remove(p: &Paths, id: &str, then: &dyn Fn(&Paths)) -> Result<Removed, String> {
    let _lock = lock(p)?;
    remove_locked(p, id, then)
}

fn remove_locked(p: &Paths, id: &str, then: &dyn Fn(&Paths)) -> Result<Removed, String> {
    let r = remove_with(p, &Keychain, id)?;
    if r.was_drive {
        then(p);
    }
    Ok(r)
}

/// Removes the account `id`: its tokens and its row, without the sync lock.
///
/// # Errors
///
/// When the keychain or `sync.json` cannot be written.
pub fn remove_with(p: &Paths, vault: &dyn Vault, id: &str) -> Result<Removed, String> {
    // The tokens go first: a stop halfway leaves a row that asks to sign in
    // again, never a token no row knows of (agy implementation audit #8).
    let current = Config::load(p);
    let account = current
        .account(id)
        .ok_or_else(|| format!("no Google account {id} on this PC"))?;
    // One the keychain keeps stops it here, the row still there to try
    // again (agy implementation audit #8).
    for key in &account.keys {
        vault.delete(&key.k)?;
    }
    let (mut removed, keys) = Config::update(p, |cfg| {
        let Some(gone) = cfg.account(id).cloned() else {
            return Err(format!("no Google account {id} on this PC"));
        };
        let was_drive = cfg.drive == gone.id;
        cfg.accounts.retain(|row| row.id != gone.id);
        if was_drive {
            cfg.drive.clear();
            // The mirror is the sign-in's: it never outlives it (agy 2차 #5a).
            cfg.todo_sync.gtasks = false;
        }
        Ok((
            Removed {
                email: gone.email.clone(),
                was_drive,
                kept: Vec::new(),
            },
            gone.keys,
        ))
    })??;
    // A key a sign-in added meanwhile: the row is gone, so one the
    // keychain keeps is told (Removed::kept).
    for key in keys.iter().filter(|key| !account.keys.contains(key)) {
        if let Err(e) = vault.delete(&key.k) {
            removed.kept.push(e);
        }
    }
    Ok(removed)
}

/// Makes `id` the Drive account (GOOGLE-ACCOUNTS-DESIGN §4.1). It needs
/// Drive's scope (sign it in for it first). The old Drive account's Tasks
/// mirror goes on as one of the others (its pairs move with it, which
/// `then` does with each part's state, inside the sync lock).
///
/// # Errors
///
/// When the sync lock stays busy, the account is unknown, or `sync.json` cannot be written.
pub fn set_drive(p: &Paths, id: &str, then: &dyn Fn(&Paths, &str, &str)) -> Result<(), String> {
    let _lock = lock(p)?;
    let old = Config::update(p, |c| {
        let Some(a) = c.account(id) else {
            return Err(format!("no Google account {id} on this PC"));
        };
        if !a.has(SCOPE_APPDATA) {
            return Err(format!(
                "{} has no Google Drive access yet; sign it in again",
                a.email
            ));
        }
        let old = c.drive.clone();
        if old == id {
            return Ok(old);
        }
        let was_on = c.todo_sync.gtasks;
        let new_on = c.account(id).is_some_and(|a| a.tasks);
        if let Some(o) = c.account_mut(&old) {
            o.tasks = was_on;
        }
        if let Some(n) = c.account_mut(id) {
            n.tasks = false;
        }
        c.todo_sync.gtasks = new_on;
        c.drive = id.to_string();
        Ok(old)
    })??;
    if old != id {
        then(p, &old, id);
    }
    Ok(())
}

/// Turns Drive sync off and forgets the Drive account on this PC (nothing
/// on Drive or on this PC is deleted). `then` clears each part's state
/// inside the sync lock (a later sign-in starts it over as a first sync).
///
/// # Errors
///
/// When the sync lock stays busy, or the keychain or `sync.json` cannot be written.
pub fn sign_out(p: &Paths, then: &dyn Fn(&Paths)) -> Result<(), String> {
    // Which account is the Drive account is read inside the lock, so a
    // switch running meanwhile cannot make this remove the wrong one.
    let _lock = lock(p)?;
    let c = Config::load(p);
    match c.drive_account() {
        // Used for more than Drive (Day's calendars, its own Tasks): only
        // Drive sync stops; the account and its keys stay for those.
        Some(a) if a.scopes().iter().any(|s| s.starts_with(SCOPE_CALENDAR)) => {
            Config::update(p, |c| {
                c.drive.clear();
                c.google = false;
                c.todo_sync.gtasks = false;
            })?;
            then(p);
            Ok(())
        }
        Some(a) => remove_locked(p, &a.id, then).map(|_| ()),
        None => {
            Config::update(p, |c| c.todo_sync.gtasks = false)?;
            then(p);
            Ok(())
        }
    }
}

/// The Suite's sync lock: one sync run at a time on this PC (every part,
/// the app and the CLI). Kept fresh while held. Never taken by a save.
///
/// # Errors
///
/// When another sync holds the lock for 10 s.
pub fn lock(p: &Paths) -> Result<glasslet_shell::paths::DirLock, String> {
    lock_or(p, "another sync is running; trying again soon")
}

/// [`lock`] for a change a person asked for, which is not tried again.
///
/// # Errors
///
/// When a sync holds the lock for 10 s.
pub fn lock_for_change(p: &Paths) -> Result<glasslet_shell::paths::DirLock, String> {
    lock_or(p, "a sync is running; try again when it ends")
}

fn lock_or(p: &Paths, busy: &str) -> Result<glasslet_shell::paths::DirLock, String> {
    glasslet_shell::paths::DirLock::try_acquire_for(
        &p.state_root.join("sync"),
        std::time::Duration::from_secs(10),
    )
    .map_err(|e| e.to_string())?
    .ok_or_else(|| busy.to_string())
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
///
/// # Errors
///
/// `Need::Off` when sync is off, `SignIn` without a refresh token, `Error` for a missing client file or a keychain failure.
pub fn token_source(p: &Paths) -> Result<RefreshToken, Need> {
    if !Config::load(p).google {
        return Err(Need::Off);
    }
    let refresh = refresh_token(p).map_err(Need::Error)?.ok_or(Need::SignIn)?;
    let client = oauth::load_client(&p.config_root).map_err(Need::Error)?;
    Ok(RefreshToken {
        client,
        tokens: Tokens {
            refresh,
            ..Tokens::default()
        },
    })
}

/// Account `id`'s token for `scope` (Day's calendars, Todo's Tasks of an
/// account that is not the Drive account).
///
/// # Errors
///
/// As `token_source`, and `SignIn` when the account has no token for `scope`.
pub fn token_for(p: &Paths, id: &str, scope: &str) -> Result<RefreshToken, Need> {
    token_for_all(p, id, &[scope])
}

/// Account `id`'s token that has every one of `scopes`.
///
/// # Errors
///
/// As `token_source`, and `SignIn` when the account lacks one of `scopes`.
pub fn token_for_all(p: &Paths, id: &str, scopes: &[&str]) -> Result<RefreshToken, Need> {
    let c = Config::load(p);
    let a = c.account(id).ok_or(Need::SignIn)?;
    let k = a.key_for_all(scopes).ok_or(Need::SignIn)?;
    let refresh = Keychain
        .get(&k.k)
        .map_err(Need::Error)?
        .ok_or(Need::SignIn)?;
    let client = oauth::load_client(&p.config_root).map_err(Need::Error)?;
    Ok(RefreshToken {
        client,
        tokens: Tokens {
            refresh,
            ..Tokens::default()
        },
    })
}

/// Adds an older token kept elsewhere (Day's own Google sign-in) to the
/// account of `email` as one more key (§4.2): a new account when none has
/// that email. The caller deletes the older entry after this returns.
///
/// # Errors
///
/// When `email` or `refresh` is empty, or the keychain or `sync.json` cannot be written.
pub fn adopt(
    p: &Paths,
    v: &dyn Vault,
    email: &str,
    refresh: &str,
    scopes: &[String],
    tag: &str,
) -> Result<String, String> {
    let email = email.trim().to_lowercase();
    if email.is_empty() || refresh.is_empty() {
        return Err("nothing to move".into());
    }
    let id = id_of(&email);
    let key = format!("google-{id}-{tag}");
    v.set(&key, refresh)?;
    Config::update(p, |c| {
        let k = Key {
            k: key.clone(),
            scopes: scopes.to_vec(),
        };
        match c.account_mut(&id) {
            Some(a) => {
                a.keys.retain(|x| x.k != key);
                a.keys.push(k);
            }
            None => c.accounts.push(Account {
                id: id.clone(),
                email: email.clone(),
                keys: vec![k],
                tasks: false,
            }),
        }
    })?;
    Ok(id)
}

/// A signed-in Drive client on `t`.
///
/// # Errors
///
/// As `token_source`.
pub fn drive<'t>(p: &Paths, t: &'t Ureq, now: i64) -> Result<Drive<'t>, Need> {
    Ok(Drive::with_source(t, Box::new(token_source(p)?), now))
}

/// True when the error means "sign in again" (pause, do not retry).
#[must_use]
pub fn is_auth(e: &NetError) -> bool {
    matches!(e, NetError::Auth(_))
}

/// True when the network could not be reached (wait quietly, try again).
#[must_use]
pub fn is_offline(e: &NetError) -> bool {
    e.is_offline()
}

#[cfg(test)]
mod scope_tests {
    use super::*;

    #[test]
    fn every_sign_in_asks_for_drive_and_tasks_once() {
        assert_eq!(
            wanted_scopes(&[], &[]),
            [SCOPE_APPDATA],
            "no sensitive scope unless an app adds it"
        );
        assert_eq!(
            wanted_scopes(&[SCOPE_TASKS.into(), "x".into()], &[SCOPE_TASKS, "y"]),
            [SCOPE_APPDATA, SCOPE_TASKS, "x", "y"]
        );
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
        std::fs::write(
            base.join("memo/sync.json"),
            r#"{"google":true,"email":"a@b"}"#,
        )
        .unwrap();
        let c = Config::load(&p);
        assert!(c.google && c.memos && c.settings && !c.todo_sync.todo);
        assert_eq!(c.email, "a@b");
        let mut c = c;
        c.extra.insert("future".into(), json!(3));
        c.todo_sync.todo = true;
        c.save(&p).unwrap();
        let d = Config::load(&p);
        assert_eq!(d, c);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn offline_is_only_an_unreachable_network() {
        assert!(is_offline(&NetError::Net(
            "dns error: failed to lookup".into()
        )));
        assert!(is_offline(&NetError::Net("timed out".into())));
        for e in [
            NetError::Auth("401".into()),
            NetError::Status(500, "x".into()),
            NetError::Parse("x".into()),
            NetError::Insecure,
        ] {
            assert!(!is_offline(&e), "{e}");
        }
        assert!(!is_auth(&NetError::Net("x".into())));
    }

    struct Answer(
        u16,
        &'static str,
        std::cell::RefCell<Vec<(String, String, String)>>,
    );

    impl Transport for Answer {
        fn send(
            &self,
            method: &str,
            url: &str,
            _h: &[(String, String)],
            body: Option<&str>,
        ) -> Result<glasslet_google::http::Resp, NetError> {
            self.2
                .borrow_mut()
                .push((method.into(), url.into(), body.unwrap_or_default().into()));
            Ok(glasslet_google::http::Resp {
                status: self.0,
                body: self.1.into(),
                ..Default::default()
            })
        }
    }

    #[test]
    fn granted_scopes_are_what_google_says() {
        let t = Answer(
            200,
            r#"{"scope": "https://www.googleapis.com/auth/drive.appdata openid", "expires_in": 3000}"#,
            std::cell::RefCell::default(),
        );
        assert_eq!(
            granted_scopes(&t, "TOKEN"),
            Some(vec![SCOPE_APPDATA.to_string(), "openid".to_string()])
        );
        let (m, url, body) = t.2.borrow()[0].clone();
        assert!(
            m == "POST" && !url.contains("TOKEN") && body.contains("TOKEN"),
            "the token is never in the address"
        );
        assert_eq!(
            granted_scopes(&Answer(400, "{}", std::cell::RefCell::default()), "T"),
            None
        );
    }

    /// Tokens in memory (tests never touch the keychain).
    #[derive(Default)]
    pub(crate) struct Mem(pub std::cell::RefCell<std::collections::BTreeMap<String, String>>);

    impl Vault for Mem {
        fn get(&self, key: &str) -> Result<Option<String>, String> {
            Ok(self.0.borrow().get(key).cloned())
        }
        fn set(&self, key: &str, secret: &str) -> Result<(), String> {
            self.0.borrow_mut().insert(key.into(), secret.into());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), String> {
            if key.ends_with("-stuck") {
                return Err("keychain: locked".into());
            }
            self.0.borrow_mut().remove(key);
            Ok(())
        }
    }

    fn scratch(name: &str) -> Paths {
        let base = std::env::temp_dir().join(format!(
            "glasslet-drive-{name}-{}",
            glasslet_shell::id::new()
        ));
        Paths::under(base)
    }

    fn came(email: &str, refresh: &str, scopes: &[&str]) -> Came {
        Came {
            email: email.into(),
            refresh: refresh.into(),
            scopes: scopes
                .iter()
                .map(std::string::ToString::to_string)
                .collect(),
        }
    }

    #[test]
    fn the_one_sign_in_before_becomes_the_drive_account() {
        let p = scratch("old");
        std::fs::create_dir_all(&p.config_root).unwrap();
        std::fs::write(p.config_root.join("sync.json"), format!(r#"{{"google":true,"email":"A@x.com","scopes":["{SCOPE_APPDATA}"],"gtasks":true,"memos":false}}"#)).unwrap();
        let c = Config::load(&p);
        let a = c.drive_account().expect("drive account");
        assert_eq!(
            (a.email.as_str(), a.keys[0].k.as_str()),
            ("A@x.com", SECRET_KEY),
            "the token stays where it is: nothing to move"
        );
        assert!(c.todo_sync.gtasks && !c.memos);
        // Saving writes the list; reading it gives the same.
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p), c);
        // An older app signing out (google false, the list kept) leaves no Drive account.
        let mut t: Value = serde_json::from_str(
            &std::fs::read_to_string(p.config_root.join("sync.json")).unwrap(),
        )
        .unwrap();
        t["google"] = json!(false);
        std::fs::write(p.config_root.join("sync.json"), t.to_string()).unwrap();
        let c = Config::load(&p);
        assert!(c.drive_account().is_none() && !c.google && c.accounts.len() == 1);
        let _ = std::fs::remove_dir_all(&p.config_root);
    }

    #[test]
    fn a_sign_in_names_an_old_drive_account_without_an_address() {
        let p = scratch("noaddr");
        std::fs::create_dir_all(&p.config_root).unwrap();
        std::fs::write(
            p.config_root.join("sync.json"),
            r#"{"google":true,"email":""}"#,
        )
        .unwrap();
        let v = Mem::default();
        let s = record(
            &p,
            &v,
            &For::Drive,
            &came("a@x.com", "ra", &[SCOPE_APPDATA]),
        )
        .unwrap();
        assert!(!s.other && s.drive);
        let c = Config::load(&p);
        assert_eq!(c.accounts.len(), 1);
        assert_eq!(
            (c.drive.as_str(), c.accounts[0].email.as_str()),
            (s.id.as_str(), "a@x.com")
        );
    }

    #[test]
    fn a_narrower_consent_keeps_the_older_token() {
        let p = scratch("narrow");
        let v = Mem::default();
        let a = record(
            &p,
            &v,
            &For::Drive,
            &came("a@x.com", "ra", &[SCOPE_APPDATA, SCOPE_TASKS]),
        )
        .unwrap();
        record(
            &p,
            &v,
            &For::Account(a.id.clone()),
            &came("a@x.com", "ra2", &["cal"]),
        )
        .unwrap();
        let c = Config::load(&p);
        let acc = c.account(&a.id).unwrap();
        assert_eq!(acc.keys.len(), 2);
        assert_eq!(
            v.get(&acc.key_for(SCOPE_APPDATA).unwrap().k)
                .unwrap()
                .as_deref(),
            Some("ra")
        );
        assert_eq!(
            v.get(&acc.key_for("cal").unwrap().k).unwrap().as_deref(),
            Some("ra2")
        );
    }

    #[test]
    fn signing_in_adds_once_and_never_replaces_another_account() {
        let p = scratch("add");
        let v = Mem::default();
        let first = record(
            &p,
            &v,
            &For::Drive,
            &came("a@x.com", "ra", &[SCOPE_APPDATA, SCOPE_TASKS]),
        )
        .unwrap();
        assert!(first.added && first.drive && !first.other);
        let second = record(&p, &v, &For::New, &came("B@y.org", "rb", &["cal"])).unwrap();
        assert!(second.added && !second.drive && second.email == "b@y.org");
        // The same account again: one row, the new token, the old key gone.
        let b2 = record(&p, &v, &For::New, &came("b@y.org", "rb2", &["cal", "t"])).unwrap();
        assert!(!b2.added && b2.id == second.id);
        let c = Config::load(&p);
        assert_eq!(c.accounts.len(), 2);
        // Under first new key (first live key is never overwritten); the old one is gone.
        let keys = &c.account(&second.id).unwrap().keys;
        assert_eq!(keys.len(), 1);
        assert_eq!(v.get(&keys[0].k).unwrap().as_deref(), Some("rb2"));
        assert_eq!(v.get(&format!("google-{}", second.id)).unwrap(), None);
        // "Sign A in again" that comes back as B: A untouched.
        let wrong = record(
            &p,
            &v,
            &For::Account(first.id.clone()),
            &came("b@y.org", "rb3", &["cal"]),
        )
        .unwrap();
        assert!(wrong.other && wrong.id == second.id);
        assert_eq!(
            v.get(&format!("google-{}", first.id)).unwrap().as_deref(),
            Some("ra")
        );
        let c = Config::load(&p);
        assert_eq!(c.drive, first.id, "the Drive account stays");
        assert_eq!(
            (c.email.as_str(), c.google),
            ("a@x.com", true),
            "older keys follow the Drive account"
        );
        // "Sign the Drive account in again" as B: Drive stays A.
        assert!(
            record(&p, &v, &For::Drive, &came("b@y.org", "rb4", &["cal"]))
                .unwrap()
                .other
        );
        assert_eq!(Config::load(&p).drive, first.id);
        // No email, no token: nothing recorded.
        assert!(record(&p, &v, &For::New, &came("", "r", &[])).is_err());
        assert!(record(&p, &v, &For::New, &came("c@z", "", &[])).is_err());
        assert_eq!(Config::load(&p).accounts.len(), 2);
        let _ = std::fs::remove_dir_all(&p.config_root);
    }

    #[test]
    fn keys_by_scope_and_a_sign_in_joins_them() {
        let p = scratch("keys");
        let v = Mem::default();
        let first = record(
            &p,
            &v,
            &For::Drive,
            &came("a@x.com", "ra", &[SCOPE_APPDATA]),
        )
        .unwrap();
        // Day's older calendar sign-in of the same account: first second key.
        assert_eq!(
            adopt(&p, &v, "A@x.com", "rday", &["cal".into()], "day").unwrap(),
            first.id
        );
        // Of an account not here: first new account.
        let added = adopt(&p, &v, "n@w.net", "rn", &["cal".into()], "day").unwrap();
        let c = Config::load(&p);
        let acc = c.account(&first.id).unwrap();
        assert_eq!(
            acc.key_for("cal").unwrap().k,
            format!("google-{}-day", first.id)
        );
        assert_eq!(
            acc.key_for(SCOPE_APPDATA).unwrap().k,
            format!("google-{}", first.id)
        );
        assert!(acc.has("cal") && c.account(&added).is_some_and(|x| x.has("cal")));
        // Scopes asked for A: Drive's, A's (calendar included), who.
        let s = scopes_for(&c, &For::Account(first.id.clone()), &[]);
        for x in [SCOPE_APPDATA, "cal", "openid", "email"] {
            assert!(s.iter().any(|y| y == x), "{x} in {s:?}");
        }
        assert!(
            !s.iter().any(|y| y == SCOPE_TASKS),
            "Tasks only when Todo asks or A granted it: {s:?}"
        );
        assert!(
            !scopes_for(&c, &For::New, &["cal"])
                .iter()
                .any(|y| y == SCOPE_APPDATA),
            "a new account asks only for its use"
        );
        // Signing A in again: one key with everything, the Day key gone.
        record(
            &p,
            &v,
            &For::Account(first.id.clone()),
            &came("a@x.com", "ra2", &[SCOPE_APPDATA, "cal"]),
        )
        .unwrap();
        let c = Config::load(&p);
        assert_eq!(c.account(&first.id).unwrap().keys.len(), 1);
        assert_eq!(v.get(&format!("google-{}-day", first.id)).unwrap(), None);
        let _ = std::fs::remove_dir_all(&p.config_root);
    }

    #[test]
    fn an_older_token_the_keychain_keeps_stays_in_its_row() {
        let p = scratch("stuck");
        let v = Mem::default();
        let a = record(
            &p,
            &v,
            &For::Drive,
            &came("a@x.com", "ra", &[SCOPE_APPDATA]),
        )
        .unwrap();
        Config::update(&p, |c| {
            c.account_mut(&a.id).unwrap().keys.push(Key {
                k: "google-a-stuck".into(),
                scopes: vec![SCOPE_APPDATA.into()],
            });
        })
        .unwrap();
        record(
            &p,
            &v,
            &For::Account(a.id.clone()),
            &came("a@x.com", "ra2", &[SCOPE_APPDATA, SCOPE_TASKS]),
        )
        .unwrap();
        let keys: Vec<String> = Config::load(&p)
            .account(&a.id)
            .unwrap()
            .keys
            .iter()
            .map(|k| k.k.clone())
            .collect();
        assert_eq!(
            keys.len(),
            2,
            "the new key and the one not deleted: {keys:?}"
        );
        assert_eq!(keys[1], "google-a-stuck");
        let _ = std::fs::remove_dir_all(&p.config_root);
    }

    #[test]
    fn removing_and_switching_the_drive_account() {
        let p = scratch("rm");
        let v = Mem::default();
        let first = record(
            &p,
            &v,
            &For::Drive,
            &came("a@x.com", "ra", &[SCOPE_APPDATA, SCOPE_TASKS]),
        )
        .unwrap();
        let second = record(
            &p,
            &v,
            &For::New,
            &came("b@y.org", "rb", &[SCOPE_APPDATA, SCOPE_TASKS]),
        )
        .unwrap();
        Config::update(&p, |c| {
            c.todo_sync.gtasks = true;
            c.account_mut(&second.id).unwrap().tasks = true;
        })
        .unwrap();
        assert_eq!(
            Config::load(&p)
                .tasks_accounts()
                .iter()
                .map(|x| x.id.clone())
                .collect::<Vec<_>>(),
            [first.id.clone(), second.id.clone()]
        );
        // Switching: both mirrors off.
        Config::update(&p, |c| {
            c.todo_sync.gtasks = false;
            c.account_mut(&second.id).unwrap().tasks = false;
            c.drive = second.id.clone();
        })
        .unwrap();
        let c = Config::load(&p);
        assert_eq!((c.email.as_str(), c.tasks_accounts().len()), ("b@y.org", 0));
        // Removing the Drive account: Drive sync off, its token gone, A stays.
        let r = remove_with(&p, &v, &second.id).unwrap();
        assert!(r.was_drive);
        let c = Config::load(&p);
        assert!(!c.google && c.drive.is_empty() && c.accounts.len() == 1);
        assert_eq!(v.get(&format!("google-{}", second.id)).unwrap(), None);
        assert!(remove_with(&p, &v, "nobody").is_err());
        // A token the keychain will not delete: the row stays to try again.
        Config::update(&p, |c| {
            c.account_mut(&first.id).unwrap().keys.push(Key {
                k: "google-first-stuck".into(),
                scopes: vec![],
            });
        })
        .unwrap();
        assert!(
            remove_with(&p, &v, &first.id)
                .unwrap_err()
                .contains("locked")
        );
        assert!(Config::load(&p).account(&first.id).is_some());
        let _ = std::fs::remove_dir_all(&p.config_root);
    }

    #[test]
    fn ids_follow_the_email_not_its_case() {
        assert_eq!(id_of("A@X.com"), id_of(" a@x.com"));
        assert_ne!(id_of("a@x.com"), id_of("b@x.com"));
        assert_eq!(id_of("a@x.com").len(), 13);
    }
}
