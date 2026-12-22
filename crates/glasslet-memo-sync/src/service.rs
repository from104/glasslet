//! What the app and `glasslet-cli memo sync` call: sign in and out, sync
//! now, status, and moving the data folder (MEMO-SYNC-DESIGN §3, §8, §9).

use std::path::{Path, PathBuf};

use glasslet_drive::account::{self, Need};
use glasslet_google::http::Ureq;

use crate::engine::{self, Opts, Report};
use crate::state::State;

pub use glasslet_drive::Config;

/// Where Memo's sync files live.
#[derive(Clone, Debug)]
pub struct Paths {
    /// The Suite's config root (`~/.config/glasslet`): sync.json, the OAuth client file.
    pub config_root: PathBuf,
    /// `~/.config/glasslet/memo`: settings.json.
    pub config: PathBuf,
    /// `~/.local/state/glasslet/memo`: the sync state.
    pub state: PathBuf,
}

impl Paths {
    #[must_use]
    pub fn default_places() -> Option<Paths> {
        let config_root = glasslet_shell::paths::config_root()?;
        let state = glasslet_shell::paths::state_root()?.join("memo");
        Some(Paths {
            config: config_root.join("memo"),
            config_root,
            state,
        })
    }
    /// The Suite's sync places (sign-in, lock).
    #[must_use]
    pub fn suite(&self) -> glasslet_drive::Paths {
        glasslet_drive::Paths {
            config_root: self.config_root.clone(),
            state_root: self.state.parent().unwrap_or(&self.state).to_path_buf(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Drive sync on and memos part of it.
    pub google: bool,
    pub email: String,
    pub signed_in: bool,
    pub last_ok: i64,
    pub last_error: String,
    pub tracked: usize,
    pub has_client: bool,
}

/// Reads the keychain: not on a UI thread.
#[must_use]
pub fn status(p: &Paths) -> Status {
    let s = account::status(&p.suite());
    let st = State::load(&p.state);
    Status {
        google: s.config.google && s.config.memos,
        email: s.config.email,
        signed_in: s.signed_in,
        last_ok: st.last_ok,
        last_error: st.last_error,
        tracked: st
            .items
            .values()
            .filter(|e| e.kind == crate::state::Kind::Memo)
            .count(),
        has_client: s.has_client,
    }
}

/// Signs in to Google (the Suite's one sign-in) and turns memo sync on.
///
/// # Errors
///
/// A message when the sign-in fails or the config cannot be saved.
pub fn sign_in(
    p: &Paths,
    client_text: Option<&str>,
    open: &dyn Fn(&str),
) -> Result<String, String> {
    sign_in_until(
        p,
        client_text,
        open,
        &std::sync::atomic::AtomicBool::new(false),
    )
}

/// [`sign_in`] that ends as soon as `cancel` is set.
///
/// # Errors
///
/// A message when the sign-in fails, is cancelled, or the config cannot be saved.
pub fn sign_in_until(
    p: &Paths,
    client_text: Option<&str>,
    open: &dyn Fn(&str),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    let sp = p.suite();
    let email = account::sign_in_until(&sp, client_text, &[], open, cancel)?;
    let mut c = Config::load(&sp);
    c.memos = true;
    c.save(&sp)?;
    Ok(email)
}

/// Turns Drive sync off and forgets the sign-in on this PC (for every
/// app: it is one sign-in). Nothing on Drive or in the data folder changes.
///
/// # Errors
///
/// A message when the sign-in cannot be forgotten.
pub fn sign_out(p: &Paths) -> Result<(), String> {
    let state = State::file(&p.state);
    account::sign_out(&p.suite(), &|_| {
        let _ = std::fs::remove_file(&state);
    })
}

/// Sync the data folder `root` with Drive now.
///
/// # Errors
///
/// A message when sync is off, no one is signed in, the lock is held, or the sync fails.
pub fn sync_now(p: &Paths, root: &Path, allow_deletes: bool) -> Result<Report, String> {
    let sp = p.suite();
    let c = Config::load(&sp);
    if !c.google || !c.memos {
        return Err("Google Drive sync of memos is off (glasslet-cli memo sync google)".into());
    }
    let _lock = account::lock(&sp)?;
    let t = Ureq::default();
    let now = glasslet_shell::time::now_ms();
    let mut d = match account::drive(&sp, &t, now) {
        Ok(d) => d,
        // Signed out on this PC: a paused sync that asks to sign in again.
        Err(Need::SignIn) => {
            return Ok(Report {
                auth: true,
                errors: vec![Need::SignIn.to_string()],
                ..Report::default()
            });
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut st = State::load(&p.state);
    let state_dir = p.state.clone();
    let mut save_err = None;
    let mut save = |s: &State| {
        if let Err(e) = s.save(&state_dir) {
            save_err = Some(e.to_string());
        }
    };
    let opts = Opts {
        allow_deletes,
        now,
        account: c.email,
    };
    let mut rep = engine::sync(root, &mut st, &mut save, &mut d, &opts);
    if let Some(e) = save_err {
        // The next run would not know what this one did: say so (it settles
        // safely, by content, but may make conflict copies).
        rep.errors
            .push(format!("could not save the sync state: {e}"));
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
///
/// # Errors
///
/// A message when `to` is inside `from`, or a file cannot be copied or read back, or the setting cannot be saved.
pub fn move_folder(p: &Paths, from: &Path, to: &Path) -> Result<Moved, String> {
    let canon = |x: &Path| std::fs::canonicalize(x).unwrap_or_else(|_| x.to_path_buf());
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    // Canonical forms only compare: saved, they would be `\\?\C:\…` on
    // Windows and `/private/var/…` on macOS, not the folder the person picked.
    let (cf, ct) = (canon(from), canon(to));
    if ct.starts_with(&cf) && ct != cf {
        return Err("the new folder cannot be inside the old one".into());
    }
    let mut m = Moved::default();
    if from.is_dir() && cf != ct {
        copy_tree(from, to, Path::new(""), &mut m)?;
    }
    set_data_dir(p, to)?;
    Ok(m)
}

fn copy_tree(from: &Path, to: &Path, rel: &Path, m: &mut Moved) -> Result<(), String> {
    let rd = std::fs::read_dir(from.join(rel))
        .map_err(|e| format!("{}: {e}", from.join(rel).display()))?;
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
                    dest = dir.join(glasslet_memo_core::names::unique_name(stem, ".md", |x| {
                        dir.join(x).exists()
                    }));
                    m.renamed.push(
                        dest.strip_prefix(to)
                            .unwrap_or(&dest)
                            .to_string_lossy()
                            .into_owned(),
                    );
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
                        return Err(format!(
                            "{}: the copy reads back different; nothing switched",
                            dest.display()
                        ));
                    }
                    m.copied += 1;
                }
            }
        }
    }
    Ok(())
}

/// Point Memo's settings.json at `dir` (other settings kept).
/// Before moving memos back into `dir` (the default folder after another
/// one was in use): what is still there from before goes aside, renamed to
/// `<name>.old-<time>` next to it, so memos deleted or changed since do not
/// come back or double. Returns where it went; `None` when `dir` held
/// nothing. Refused when `dir` and `keep` (the folder in use) are the same
/// folder or one holds the other, by any path to it.
///
/// # Errors
///
/// A message when `dir` and `keep` are the same folder or one holds the other, or `dir` cannot be moved.
pub fn set_aside(dir: &Path, keep: &Path) -> Result<Option<std::path::PathBuf>, String> {
    let busy = match std::fs::read_dir(dir) {
        Ok(mut r) => r.next().is_some(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    if !busy {
        return Ok(None);
    }
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (d, k) = (real(dir), real(keep));
    if d.starts_with(&k) || k.starts_with(&d) {
        return Err(format!(
            "{} is the folder in use, or holds it or is inside it",
            dir.display()
        ));
    }
    let stamp: String = glasslet_shell::time::datetime(glasslet_shell::time::now_ms())
        .chars()
        .filter(char::is_ascii_digit)
        .take(14)
        .collect();
    let name = dir
        .file_name()
        .map_or_else(|| "memo".into(), |n| n.to_string_lossy().into_owned());
    let mut to = dir.with_file_name(format!("{name}.old-{stamp}"));
    let mut n = 2;
    while to.exists() {
        to = dir.with_file_name(format!("{name}.old-{stamp}-{n}"));
        n += 1;
    }
    std::fs::rename(dir, &to).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(Some(to))
}

/// Point Memo's settings at the data folder `dir`.
///
/// # Errors
///
/// A message when the settings file cannot be written.
pub fn set_data_dir(p: &Paths, dir: &Path) -> Result<(), String> {
    let file = p.config.join("settings.json");
    let mut prefs = std::fs::read_to_string(&file)
        .map(|t| glasslet_memo_core::Prefs::parse(&t))
        .unwrap_or_default();
    // The default folder is no choice: none is kept, so Memo follows the
    // system's folder as before.
    prefs.data_dir = if dir == glasslet_memo_core::default_root() {
        String::new()
    } else {
        dir.to_string_lossy().into_owned()
    };
    glasslet_shell::paths::write_atomic(&file, &prefs.to_json()).map_err(|e| e.to_string())
}

/// Memo's part of `glasslet-cli sync` (SUITE-SYNC-DESIGN §7).
pub struct MemoPart;

impl glasslet_drive::Part for MemoPart {
    fn name(&self) -> &'static str {
        "memos"
    }
    fn on(&self, c: &Config) -> bool {
        c.memos
    }
    fn clear(&self, p: &glasslet_drive::Paths) {
        let _ = std::fs::remove_file(State::file(&p.state("memo")));
    }
    fn status(&self, p: &glasslet_drive::Paths) -> serde_json::Value {
        let st = State::load(&p.state("memo"));
        serde_json::json!({"last_ok": st.last_ok, "last_error": st.last_error, "tracked": st.items.values().filter(|e| e.kind == crate::state::Kind::Memo).count()})
    }
    fn run(&self, p: &glasslet_drive::Paths, allow_deletes: bool) -> glasslet_drive::PartReport {
        let mp = Paths {
            config_root: p.config_root.clone(),
            config: p.config_root.join("memo"),
            state: p.state("memo"),
        };
        let prefs = std::fs::read_to_string(mp.config.join("settings.json"))
            .map(|t| glasslet_memo_core::Prefs::parse(&t))
            .unwrap_or_default();
        let root = glasslet_memo_core::data_root(&prefs);
        match sync_now(&mp, &root, allow_deletes) {
            Ok(r) => glasslet_drive::PartReport {
                line: format!(
                    "↑{} ↓{} moved {} · to trash {} · deleted on Drive {} · conflict copies {}{}",
                    r.up,
                    r.down,
                    r.moved,
                    r.trashed,
                    r.tombstoned,
                    r.conflicts.len(),
                    r.blocked
                        .as_ref()
                        .map(|b| format!(" · stopped: {b}"))
                        .unwrap_or_default()
                ),
                json: serde_json::json!({"up": r.up, "down": r.down, "moved": r.moved, "conflicts": r.conflicts, "trashed": r.trashed, "deleted_on_drive": r.tombstoned, "frozen": r.frozen, "blocked": r.blocked, "errors": r.errors}),
                ok: r.ok(),
                blocked: r.blocked.is_some() && r.can_allow,
                auth: r.auth,
            },
            Err(e) => glasslet_drive::PartReport {
                line: e.clone(),
                json: serde_json::json!({"error": e}),
                ok: false,
                ..Default::default()
            },
        }
    }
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
        let p = Paths {
            config_root: base.join("cfg"),
            config: base.join("cfg/memo"),
            state: base.join("state"),
        };
        let m = move_folder(&p, &from, &to).unwrap();
        assert_eq!(m.copied, 3);
        assert_eq!(m.renamed, vec!["a (2).md".to_string()]);
        assert_eq!(std::fs::read_to_string(to.join("a.md")).unwrap(), "other a");
        assert_eq!(std::fs::read_to_string(to.join("a (2).md")).unwrap(), "a");
        assert_eq!(std::fs::read_to_string(from.join("a.md")).unwrap(), "a");
        let prefs = glasslet_memo_core::Prefs::parse(
            &std::fs::read_to_string(p.config.join("settings.json")).unwrap(),
        );
        assert_eq!(prefs.data_dir, to.to_string_lossy());
        let _ = std::fs::remove_dir_all(base);
    }
}
