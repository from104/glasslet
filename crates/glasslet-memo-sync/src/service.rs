//! What the app and `glasslet-cli memo sync` call: sign in and out, sync
//! now, status, and moving the data folder (MEMO-SYNC-DESIGN §3, §8, §9).

use std::path::{Path, PathBuf};

use glasslet_google::drive::{Drive, SCOPE_APPDATA};
use glasslet_google::http::Ureq;
use glasslet_google::oauth;
use serde_json::{Value, json};

use crate::engine::{self, Opts, Report};
use crate::state::State;

/// The OS keychain entry of the Drive refresh token.
pub const SECRET_SERVICE: &str = "glasslet-memo";
pub const SECRET_KEY: &str = "google";

/// Where Memo's sync files live.
#[derive(Clone, Debug)]
pub struct Paths {
    /// The Suite's config root (`~/.config/glasslet`): the OAuth client file.
    pub config_root: PathBuf,
    /// `~/.config/glasslet/memo`: sync.json, settings.json.
    pub config: PathBuf,
    /// `~/.local/state/glasslet/memo`: the sync state and its lock.
    pub state: PathBuf,
}

impl Paths {
    pub fn default_places() -> Option<Paths> {
        let config_root = glasslet_shell::paths::config_root()?;
        let state = glasslet_shell::paths::state_root()?.join("memo");
        Some(Paths { config: config_root.join("memo"), config_root, state })
    }
}

/// `sync.json`: whether Drive sync is on, and for whom (no secrets).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub google: bool,
    pub email: String,
}

impl Config {
    fn file(p: &Paths) -> PathBuf {
        p.config.join("sync.json")
    }
    pub fn load(p: &Paths) -> Config {
        let v: Value = std::fs::read_to_string(Self::file(p)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        Config { google: v.get("google").and_then(Value::as_bool).unwrap_or(false), email: v.get("email").and_then(Value::as_str).unwrap_or("").into() }
    }
    pub fn save(&self, p: &Paths) -> Result<(), String> {
        let v = json!({ "v": 1, "google": self.google, "email": self.email });
        glasslet_shell::paths::write_atomic(&Self::file(p), &(serde_json::to_string_pretty(&v).unwrap_or_default() + "\n")).map_err(|e| e.to_string())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub google: bool,
    pub email: String,
    pub signed_in: bool,
    pub last_ok: i64,
    pub last_error: String,
    pub tracked: usize,
    pub has_client: bool,
}

pub fn status(p: &Paths) -> Status {
    let c = Config::load(p);
    let st = State::load(&p.state);
    Status {
        google: c.google,
        email: c.email,
        signed_in: glasslet_shell::secrets::get(SECRET_SERVICE, SECRET_KEY).ok().flatten().is_some(),
        last_ok: st.last_ok,
        last_error: st.last_error,
        tracked: st.items.values().filter(|e| e.kind == crate::state::Kind::Memo).count(),
        has_client: oauth::client_file(&p.config_root).exists(),
    }
}

/// Signs in to Google in the browser for Drive's app data folder, keeps
/// the refresh token in the keychain and turns Drive sync on. Returns the
/// account's email. `client_text` is the OAuth client file's text, given
/// once for the whole Suite.
pub fn sign_in(p: &Paths, client_text: Option<&str>, open: &dyn Fn(&str)) -> Result<String, String> {
    let client = match client_text {
        Some(t) => oauth::save_client(&p.config_root, t)?,
        None => oauth::load_client(&p.config_root)?,
    };
    let t = Ureq::default();
    let now = glasslet_shell::time::now_ms;
    let tokens = oauth::sign_in(&t, &client, SCOPE_APPDATA, "Glasslet Memo", open, now).map_err(|e| e.to_string())?;
    if tokens.refresh.is_empty() {
        return Err("Google gave no refresh token; remove Glasslet from your Google account's third-party access and try again".into());
    }
    let refresh = tokens.refresh.clone();
    let mut d = Drive::with_tokens(&t, client, tokens, now());
    let email = d.email().map_err(|e| format!("Drive: {e} (is the Google Drive API on in your Cloud project?)"))?;
    glasslet_shell::secrets::set(SECRET_SERVICE, SECRET_KEY, &refresh).map_err(|e| format!("keychain: {e}"))?;
    Config { google: true, email: email.clone() }.save(p)?;
    Ok(email)
}

/// Turns Drive sync off and forgets the sign-in on this PC. Nothing on
/// Drive or in the data folder changes.
pub fn sign_out(p: &Paths) -> Result<(), String> {
    let _lock = lock(p)?;
    glasslet_shell::secrets::delete(SECRET_SERVICE, SECRET_KEY).map_err(|e| format!("keychain: {e}"))?;
    let _ = std::fs::remove_file(State::file(&p.state));
    Config::default().save(p)
}

fn lock(p: &Paths) -> Result<glasslet_shell::paths::DirLock, String> {
    glasslet_shell::paths::DirLock::try_acquire_for(&p.state.join("sync"), std::time::Duration::from_secs(10))
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "another sync is running; trying again soon".to_string())
        // Held over the network: kept fresh so it never looks stale.
        .map(glasslet_shell::paths::DirLock::keep_fresh)
}

/// Sync the data folder `root` with Drive now.
pub fn sync_now(p: &Paths, root: &Path, allow_deletes: bool) -> Result<Report, String> {
    let c = Config::load(p);
    if !c.google {
        return Err("Google Drive sync is off (glasslet-cli memo sync google)".into());
    }
    let _lock = lock(p)?;
    let refresh = match glasslet_shell::secrets::get(SECRET_SERVICE, SECRET_KEY).map_err(|e| format!("keychain: {e}"))? {
        Some(r) => r,
        // Signed out on this PC: a paused sync that asks to sign in again.
        None => return Ok(Report { auth: true, errors: vec!["no saved Google sign-in on this PC".into()], ..Report::default() }),
    };
    let client = oauth::load_client(&p.config_root)?;
    let t = Ureq::default();
    let now = glasslet_shell::time::now_ms();
    let mut d = Drive::new(&t, client, &refresh, now);
    let mut st = State::load(&p.state);
    let state_dir = p.state.clone();
    let mut save_err = None;
    let mut save = |s: &State| {
        if let Err(e) = s.save(&state_dir) {
            save_err = Some(e.to_string());
        }
    };
    let opts = Opts { allow_deletes, now, account: c.email };
    let mut rep = engine::sync(root, &mut st, &mut save, &mut d, &opts);
    if let Some(e) = save_err {
        // The next run would not know what this one did: say so (it settles
        // safely, by content, but may make conflict copies).
        rep.errors.push(format!("could not save the sync state: {e}"));
    }
    Ok(rep)
}

// ---------------------------------------------------------------- folder

/// What moving the data folder did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    pub copied: usize,
    /// Already there with the same text.
    pub same: usize,
    /// A memo there had the name: this one was copied under a free name.
    pub renamed: Vec<String>,
    /// Not a memo and there with other content (a board layout): theirs kept.
    pub skipped: Vec<String>,
}

/// Copy the data folder `from` into `to` (any folder another program
/// syncs), check every copy by reading it back, and only then point Memo's
/// settings at `to` (MEMO-SYNC-DESIGN §8). `from` is never changed.
pub fn move_folder(p: &Paths, from: &Path, to: &Path) -> Result<Moved, String> {
    let canon = |x: &Path| std::fs::canonicalize(x).unwrap_or_else(|_| x.to_path_buf());
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let (from, to) = (&canon(from), &canon(to));
    if to.starts_with(from) && to != from {
        return Err("the new folder cannot be inside the old one".into());
    }
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    let mut m = Moved::default();
    if from.is_dir() && from != to {
        copy_tree(from, to, Path::new(""), &mut m)?;
    }
    set_data_dir(p, to)?;
    Ok(m)
}

fn copy_tree(from: &Path, to: &Path, rel: &Path, m: &mut Moved) -> Result<(), String> {
    let rd = std::fs::read_dir(from.join(rel)).map_err(|e| format!("{}: {e}", from.join(rel).display()))?;
    for e in rd {
        let e = e.map_err(|e| e.to_string())?;
        let name = e.file_name();
        let r = rel.join(&name);
        // The sync's own backups and temporary files stay behind.
        if r == Path::new(".glasslet").join("sync") {
            continue;
        }
        let ft = e.file_type().map_err(|e| e.to_string())?;
        if ft.is_dir() {
            std::fs::create_dir_all(to.join(&r)).map_err(|e| e.to_string())?;
            copy_tree(from, to, &r, m)?;
        } else if ft.is_file() {
            let src = std::fs::read(e.path()).map_err(|e| e.to_string())?;
            let mut dest = to.join(&r);
            let have = std::fs::read(&dest).ok();
            if have.as_ref().is_some_and(|h| *h != src) {
                // Another memo by that name there: this one comes in next to it.
                let n = name.to_string_lossy();
                let is_md = n.len() > 3 && n.as_bytes()[n.len() - 3..].eq_ignore_ascii_case(b".md");
                if let Some(stem) = is_md.then(|| &n[..n.len() - 3]) {
                    let dir = dest.parent().unwrap_or(to).to_path_buf();
                    dest = dir.join(glasslet_memo_core::names::unique_name(stem, ".md", |x| dir.join(x).exists()));
                    m.renamed.push(dest.strip_prefix(to).unwrap_or(&dest).to_string_lossy().into_owned());
                } else {
                    m.skipped.push(r.to_string_lossy().into_owned());
                    continue;
                }
            }
            match have {
                Some(h) if h == src => m.same += 1,
                _ => {
                    std::fs::write(&dest, &src).map_err(|e| format!("{}: {e}", dest.display()))?;
                    if std::fs::read(&dest).map_err(|e| e.to_string())? != src {
                        return Err(format!("{}: the copy reads back different; nothing switched", dest.display()));
                    }
                    m.copied += 1;
                }
            }
        }
    }
    Ok(())
}

/// Point Memo's settings.json at `dir` (other settings kept).
pub fn set_data_dir(p: &Paths, dir: &Path) -> Result<(), String> {
    let file = p.config.join("settings.json");
    let mut prefs = std::fs::read_to_string(&file).map(|t| glasslet_memo_core::Prefs::parse(&t)).unwrap_or_default();
    prefs.data_dir = dir.to_string_lossy().into_owned();
    glasslet_shell::paths::write_atomic(&file, &prefs.to_json()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_the_folder_copies_and_never_overwrites() {
        let base = std::env::temp_dir().join(format!("glasslet-memo-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (from, to) = (base.join("old"), base.join("new"));
        std::fs::create_dir_all(from.join("업무/.glasslet")).unwrap();
        std::fs::write(from.join("a.md"), "a").unwrap();
        std::fs::write(from.join("업무/b.md"), "b").unwrap();
        std::fs::write(from.join("업무/.glasslet/board.json"), "{}").unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(to.join("a.md"), "other a").unwrap();
        let p = Paths { config_root: base.join("cfg"), config: base.join("cfg/memo"), state: base.join("state") };
        let m = move_folder(&p, &from, &to).unwrap();
        assert_eq!(m.copied, 3);
        assert_eq!(m.renamed, vec!["a (2).md".to_string()]);
        assert_eq!(std::fs::read_to_string(to.join("a.md")).unwrap(), "other a");
        assert_eq!(std::fs::read_to_string(to.join("a (2).md")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(from.join("a.md")).unwrap(), "a");
        let prefs = glasslet_memo_core::Prefs::parse(&std::fs::read_to_string(p.config.join("settings.json")).unwrap());
        assert_eq!(prefs.data_dir, to.to_string_lossy());
        let _ = std::fs::remove_dir_all(base);
    }
}
