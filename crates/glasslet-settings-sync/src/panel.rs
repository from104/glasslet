//! The "Google Drive sync" block of every app's settings page
//! (SUITE-SYNC-DESIGN §8): the same rows, words and order in Calc, Clock,
//! Day, Memo and Todo. UI-free: each app maps [`Row`] to its own row type
//! and sends the pressed id back to [`Panel::press`].
//!
//! The rule:
//! - `sync-account` "Google account": the email, or "Sign in". Pressing it
//!   signs in (the browser), cancels a sign-in in progress, or, when signed
//!   in, asks "Press again to sign out" and signs out on a second press
//!   within 5 s (the Suite's one sign-in: every app is signed out).
//! - `sync-settings` "Sync settings and history": the Suite-wide `settings`
//!   flag of `<config>/sync.json`. Turning it on signs in first when needed;
//!   turning it off turns only that part off.
//! - `sync-status` "Last sync": the settings sync's state.
//! - the app's own part rows (Memo: memos; Todo: tasks, Google Tasks).
//! - `sync-now` "Sync now" while signed in.
//!
//! A sign-in from an app turns that app's own part on (its `after` hook);
//! the other flags keep their saved values (a missing key: memos and
//! settings on, tasks off). Without an OAuth client (none built in, none
//! given) the block is one line, "Google sign-in is not available in this
//! build".
//!
//! The UI thread only reads files (`sync.json`, the client file); the
//! keychain is touched by the sign-in and sign-out thread only (§11).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::SystemTime;

use glasslet_drive::account;
use glasslet_drive::{Config, Paths};

use crate::auto::Shown;

/// How long "Press again to sign out" waits for the second press.
pub const ARM_MS: i64 = 5_000;

/// The sign-in itself (a fake in tests): paths, client text, extra scopes,
/// open the browser, cancel.
pub type SignIn = fn(&Paths, Option<&str>, &[&str], &dyn Fn(&str), &AtomicBool) -> Result<String, String>;
/// The sign-out itself (a fake in tests).
pub type SignOut = fn(&Paths) -> Result<(), String>;

/// What a press needs from the app.
#[derive(Clone, Copy)]
pub struct Ctx {
    /// Opens the browser (the app's `platform::open_url`).
    pub open: fn(&str),
    /// Runs on the sign-in thread after a sign-in: turns the app's own part
    /// on ([`settings_on`] for Calc, Clock and Day).
    pub after: fn(&Paths),
    /// The app's own sync lost the sign-in (Memo's, Todo's): the account
    /// row offers signing in again.
    pub auth_lost: bool,
}

/// Turns the settings part on (Calc's, Clock's and Day's `after`).
pub fn settings_on(p: &Paths) {
    let _ = set_flag(p, |c| c.settings = true);
}

/// Changes sync.json (read again first: another app may have saved).
pub fn set_flag(p: &Paths, f: impl FnOnce(&mut Config)) -> Result<(), String> {
    let mut c = Config::load(p);
    f(&mut c);
    c.save(p)
}

/// The kinds every app's settings page draws (glasslet-ui `SettingsPage`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Gap = 0,
    Toggle = 1,
    /// A label and a value; a press acts.
    Choice = 2,
    Info = 5,
    Button = 6,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: &'static str,
    pub label: String,
    pub kind: Kind,
    pub on: bool,
    pub value: String,
}

impl Row {
    pub fn kind_code(&self) -> i32 {
        self.kind as i32
    }
}

enum Done {
    SignedIn(Result<String, String>),
    SignedOut(Result<(), String>),
}

struct Job {
    rx: Receiver<Done>,
    cancel: Option<Arc<AtomicBool>>,
}

/// What a press did (for an app that wants a toast).
#[derive(Clone, Debug, PartialEq)]
pub enum Pressed {
    /// Not one of the shared ids.
    No,
    /// The browser opened (or a sign-out started).
    Started,
    Cancelled,
    /// Asks for a second press to sign out.
    Armed,
    /// A flag changed.
    Changed,
    /// A sign-in or sign-out is already running.
    Busy,
    /// No OAuth client: nothing can start.
    NotAvailable,
    Failed(String),
}

/// The shared Google block's state: sync.json as last read, a sign-in or
/// sign-out in flight, and its last word.
pub struct Panel {
    paths: Option<Paths>,
    stamp: Option<Option<SystemTime>>,
    pub config: Config,
    client: bool,
    job: Option<Job>,
    armed_until: i64,
    /// The last sign-in or sign-out problem ("" none), shown in the status row.
    pub problem: String,
    /// Sign-ins that went well so far: an app's own sync that lost the
    /// sign-in starts again when this moves.
    pub sign_ins: u32,
    /// What the last sign-in or sign-out did, for one toast ([`Panel::take_news`]).
    news: Option<Done>,
    sign_in: SignIn,
    sign_out: SignOut,
}

impl Panel {
    pub fn new(paths: Option<Paths>) -> Panel {
        let mut p = Panel { paths, stamp: None, config: Config::default(), client: false, job: None, armed_until: 0, problem: String::new(), sign_ins: 0, news: None, sign_in: account::sign_in_until, sign_out: sign_out_all };
        p.look();
        p
    }

    /// With fakes for the sign-in and sign-out (tests).
    pub fn with_fakes(paths: Option<Paths>, sign_in: SignIn, sign_out: SignOut) -> Panel {
        Panel { sign_in, sign_out, ..Panel::new(paths) }
    }

    pub fn paths(&self) -> Option<&Paths> {
        self.paths.as_ref()
    }

    /// Reads sync.json again when its time changed. True when it did.
    fn look(&mut self) -> bool {
        let Some(p) = &self.paths else { return false };
        let stamp = glasslet_shell::paths::mtime(&p.config_root.join("sync.json"));
        if self.stamp == Some(stamp) {
            return false;
        }
        self.stamp = Some(stamp);
        let c = Config::load(p);
        self.client = client_text(p).is_some();
        let changed = c != self.config;
        self.config = c;
        changed
    }

    /// Signed in (sync.json; the keychain is the sync thread's to check).
    pub fn signed_in(&self) -> bool {
        self.config.google
    }

    /// Settings and histories sync (signed in and the flag on).
    pub fn settings(&self) -> bool {
        self.config.google && self.config.settings
    }

    pub fn signing_in(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.cancel.is_some())
    }

    /// A sign-in or sign-out runs.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// The sign-in stopped working: the account row signs in again.
    /// `auth_lost`: the app's own sync says so; `shown`: the settings sync.
    pub fn needs_sign_in(&self, shown: &Shown, auth_lost: bool) -> bool {
        self.config.google && (auth_lost || (self.settings() && *shown == Shown::SignIn))
    }

    /// Sign-in can start: an OAuth client built in or given.
    pub fn available(&self) -> bool {
        self.client
    }

    /// Once a second: a finished sign-in or sign-out, sync.json changed
    /// elsewhere, the sign-out question timing out. True when the rows change.
    pub fn poll(&mut self, now: i64) -> bool {
        let mut changed = false;
        let done = match self.job.as_ref().map(|j| j.rx.try_recv()) {
            Some(Ok(d)) => Some(d),
            Some(Err(TryRecvError::Disconnected)) => Some(Done::SignedIn(Err("the sign-in stopped".into()))),
            _ => None,
        };
        if let Some(d) = done {
            self.job = None;
            changed = true;
            if matches!(d, Done::SignedIn(Ok(_))) {
                self.sign_ins += 1;
            }
            self.problem = match &d {
                Done::SignedIn(Err(e)) if e.contains("cancelled") => String::new(),
                Done::SignedIn(Err(e)) => format!("in:{e}"),
                Done::SignedOut(Err(e)) => format!("out:{e}"),
                _ => String::new(),
            };
            let cancelled = matches!(&d, Done::SignedIn(Err(e)) if e.contains("cancelled"));
            self.news = (!cancelled).then_some(d);
            // Force a read: the thread wrote sync.json.
            self.stamp = None;
        }
        if self.armed_until != 0 && now >= self.armed_until {
            self.armed_until = 0;
            changed = true;
        }
        self.look() || changed
    }

    /// sync.json's time as last read: it moves when anyone signs in again
    /// (an app's own sync paused for a stopped sign-in tries again then).
    pub fn config_time(&self) -> Option<SystemTime> {
        self.stamp.flatten()
    }

    /// The last sign-in's or sign-out's words for a toast, once:
    /// `(a problem, words)`. None for a cancel.
    pub fn take_news(&mut self, lang: &str) -> Option<(bool, String)> {
        Some(match self.news.take()? {
            Done::SignedIn(Ok(email)) => (false, wf(lang, "Google Drive sync is on ({})", &email)),
            Done::SignedIn(Err(e)) => (true, wf(lang, "Google sign-in failed: {}", &e)),
            Done::SignedOut(Ok(())) => (false, word(lang, "Signed out of Google on this PC. Nothing was deleted.")),
            Done::SignedOut(Err(e)) => (true, wf(lang, "Could not sign out: {}", &e)),
        })
    }

    /// Stops a sign-in waiting for the browser (Esc, quitting). False when none waits.
    pub fn cancel(&mut self) -> bool {
        match self.job.as_mut().and_then(|j| j.cancel.take()) {
            Some(c) => {
                c.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Signs in on a thread; `after` runs there once signed in.
    pub fn start_sign_in(&mut self, cx: &Ctx, after: fn(&Paths)) -> Pressed {
        let Some(p) = self.paths.clone() else { return Pressed::No };
        if self.busy() {
            return Pressed::Busy;
        }
        let Some(client) = client_text(&p) else { return Pressed::NotAvailable };
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let (open, sign_in) = (cx.open, self.sign_in);
        std::thread::spawn(move || {
            let r = sign_in(&p, client.as_deref(), &[], &|u: &str| open(u), &stop);
            if r.is_ok() {
                after(&p);
            }
            let _ = tx.send(Done::SignedIn(r));
        });
        self.job = Some(Job { rx, cancel: Some(cancel) });
        self.problem.clear();
        self.armed_until = 0;
        Pressed::Started
    }

    fn start_sign_out(&mut self) -> Pressed {
        let Some(p) = self.paths.clone() else { return Pressed::No };
        if self.busy() {
            return Pressed::Busy;
        }
        let (tx, rx) = channel();
        let sign_out = self.sign_out;
        // The keychain and the sync lock may wait: not on this thread.
        std::thread::spawn(move || {
            let _ = tx.send(Done::SignedOut(sign_out(&p)));
        });
        self.job = Some(Job { rx, cancel: None });
        self.problem.clear();
        self.armed_until = 0;
        Pressed::Started
    }

    /// Changes a flag of sync.json now (a small file write) and shows it.
    pub fn set(&mut self, f: impl FnOnce(&mut Config)) -> Pressed {
        let Some(p) = self.paths.clone() else { return Pressed::No };
        match set_flag(&p, f) {
            Ok(()) => {
                self.stamp = None;
                self.look();
                Pressed::Changed
            }
            Err(e) => Pressed::Failed(e),
        }
    }

    /// A shared row pressed (`sync-account`, `sync-settings`; `sync-now` is
    /// the app's, since what it runs differs). `Pressed::No` for other ids.
    /// `cx.auth_lost` must be [`Panel::needs_sign_in`] (as the rows show it;
    /// [`crate::auto::Auto::press`] does that).
    pub fn press(&mut self, id: &str, now: i64, cx: &Ctx) -> Pressed {
        match id {
            "sync-account" => {
                if self.cancel() {
                    return Pressed::Cancelled;
                }
                if self.busy() {
                    return Pressed::Busy;
                }
                if !self.config.google || cx.auth_lost {
                    // Signing in again keeps every choice as it was.
                    let after = if self.config.google { keep as fn(&Paths) } else { cx.after };
                    return self.start_sign_in(cx, after);
                }
                if now < self.armed_until {
                    return self.start_sign_out();
                }
                self.armed_until = now + ARM_MS;
                Pressed::Armed
            }
            "sync-settings" => {
                if self.signing_in() {
                    self.cancel();
                    return Pressed::Cancelled;
                }
                if !self.config.google {
                    return self.start_sign_in(cx, settings_on);
                }
                let on = !self.config.settings;
                self.set(|c| c.settings = on)
            }
            _ => Pressed::No,
        }
    }

    /// The shared rows before the app's own: a gap, the account, the
    /// settings switch and its last sync. `lang`: the app's language code;
    /// `shown`/`running`: the settings sync ([`crate::auto::Auto`]).
    pub fn head(&self, lang: &str, now: i64, shown: &Shown, running: bool, auth_lost: bool) -> Vec<Row> {
        let w = |en: &'static str| word(lang, en);
        let gap = Row { id: "", label: String::new(), kind: Kind::Gap, on: false, value: String::new() };
        if !self.client && !self.config.google {
            return vec![gap, Row { id: "sync-account", label: w("Google Drive sync"), kind: Kind::Info, on: false, value: w("Google sign-in is not available in this build") }];
        }
        let account = if self.signing_in() {
            w("Waiting for the browser (press to cancel)")
        } else if self.busy() {
            w("Signing out…")
        } else if !self.config.google {
            w("Sign in")
        } else if self.needs_sign_in(shown, auth_lost) {
            w("Sign in again")
        } else if now < self.armed_until {
            w("Press again to sign out")
        } else if self.config.email.is_empty() {
            w("Signed in")
        } else {
            self.config.email.clone()
        };
        let status = if let Some(e) = self.problem.strip_prefix("in:") {
            wf(lang, "Google sign-in failed: {}", e)
        } else if let Some(e) = self.problem.strip_prefix("out:") {
            wf(lang, "Could not sign out: {}", e)
        } else if self.signing_in() {
            w("Signing in to Google…")
        } else if !self.config.google {
            w("Not signed in")
        } else if !self.config.settings {
            w("Off")
        } else if running {
            w("Syncing…")
        } else {
            match shown {
                Shown::SignIn => w("Sign in to Google again"),
                Shown::Failed(e) => wf(lang, "Sync failed: {}", e),
                Shown::Synced(at) => wf(lang, "Synced {}", &ago(lang, now - at)),
                Shown::Hidden => w("Not synced yet"),
            }
        };
        vec![
            gap,
            Row { id: "sync-account", label: w("Google account"), kind: Kind::Choice, on: false, value: account },
            Row { id: "sync-settings", label: w("Sync settings and history"), kind: Kind::Toggle, on: self.settings() || self.signing_in(), value: String::new() },
            Row { id: "sync-status", label: w("Last sync"), kind: Kind::Info, on: false, value: status },
        ]
    }

    /// The shared row after the app's own: "Sync now" while signed in.
    pub fn tail(&self, lang: &str) -> Vec<Row> {
        if self.config.google && !self.busy() {
            vec![Row { id: "sync-now", label: word(lang, "Sync now"), kind: Kind::Button, on: false, value: String::new() }]
        } else {
            Vec::new()
        }
    }
}

/// A sign-in again: nothing more to turn on.
fn keep(_: &Paths) {}

/// Signs out of the Suite and forgets every part's sync state here, so the
/// next sign-in starts each part over as a first sync (a union). Nothing on
/// Drive or in the data folders is deleted.
pub fn sign_out_all(p: &Paths) -> Result<(), String> {
    account::sign_out(p)?;
    forget_parts(p);
    Ok(())
}

/// Each part's sync state, as `glasslet-cli sync off` clears it: the
/// settings' base, Memo's state file, and Todo's documents as
/// `glasslet_todo_sync::service::clear` does (its account and folder are
/// kept: a sign-in as someone else is still asked about). Done by file here
/// so Calc and Clock need not carry the Todo sync engine; the test checks it
/// against Todo's own `State`.
pub fn forget_parts(p: &Paths) {
    crate::clear_state(p);
    let _ = std::fs::remove_file(p.state("memo").join("sync-google.json"));
    let todo = p.state("todo");
    let _ = std::fs::remove_dir_all(todo.join("sync-base"));
    let _ = std::fs::remove_dir_all(todo.join("sync-base-prev"));
    let file = todo.join(TODO_STATE);
    if let Some(serde_json::Value::Object(o)) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok()) {
        let mut keep = serde_json::Map::new();
        keep.insert("v".into(), 1.into());
        for k in ["root", "account"] {
            if let Some(v) = o.get(k) {
                keep.insert(k.into(), v.clone());
            }
        }
        let _ = glasslet_shell::paths::write_atomic(&file, &(serde_json::Value::Object(keep).to_string() + "\n"));
    }
}

/// Todo's sync state file (`glasslet_todo_sync::state::FILE`).
const TODO_STATE: &str = "sync-drive.json";

/// A Google OAuth client: the Suite's file or the built-in one (`Some(None)`),
/// else the newest `client_secret_*.json` in Downloads (a desktop's first
/// sign-in, MEMO-SYNC-DESIGN §3). Files only.
pub fn client_text(p: &Paths) -> Option<Option<String>> {
    if glasslet_google::oauth::has_client(&p.config_root) {
        return Some(None);
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let dl = PathBuf::from(home).join("Downloads");
    let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(dl)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("client_secret") && n.ends_with(".json")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    let (_, f) = found.pop()?;
    std::fs::read_to_string(f).ok().map(Some)
}

/// "n min ago" in the block's words.
pub fn ago(lang: &str, ms: i64) -> String {
    let m = ms / 60_000;
    if m < 1 {
        word(lang, "just now")
    } else if m < 60 {
        wf(lang, "{} min ago", &m.to_string())
    } else {
        wf(lang, "{} h ago", &(m / 60).to_string())
    }
}

/// The block's words, the same in every app: English, or Korean when `lang`
/// is Korean (the apps' other languages fall back to English).
const WORDS: &[(&str, &str)] = &[
    ("Google Drive sync", "구글 드라이브 동기화"),
    ("Google sign-in is not available in this build", "이 빌드에서는 구글 로그인을 쓸 수 없어요"),
    ("Google account", "구글 계정"),
    ("Sign in", "로그인"),
    ("Sign in again", "다시 로그인"),
    ("Signed in", "로그인함"),
    ("Signing out…", "로그아웃하는 중…"),
    ("Press again to sign out", "한 번 더 누르면 로그아웃"),
    ("Waiting for the browser (press to cancel)", "브라우저를 기다리는 중 (누르면 취소)"),
    ("Sync settings and history", "설정과 기록 동기화"),
    ("Last sync", "마지막 동기화"),
    ("Sync now", "지금 동기화"),
    ("Not signed in", "로그인 안 함"),
    ("Off", "꺼짐"),
    ("Syncing…", "동기화하는 중…"),
    ("Signing in to Google…", "구글 로그인 중…"),
    ("Sign in to Google again", "구글에 다시 로그인해 주세요"),
    ("Not synced yet", "아직 동기화 안 함"),
    ("Sync failed: {}", "동기화 실패: {}"),
    ("Synced {}", "{} 동기화함"),
    ("Google sign-in failed: {}", "구글 로그인 실패: {}"),
    ("Could not sign out: {}", "로그아웃하지 못했어요: {}"),
    ("Google Drive sync is on ({})", "구글 드라이브 동기화를 켰어요 ({})"),
    ("Signed out of Google on this PC. Nothing was deleted.", "이 PC에서 구글 로그아웃했어요. 지운 것은 없어요."),
    ("just now", "방금"),
    ("{} min ago", "{}분 전"),
    ("{} h ago", "{}시간 전"),
    // The apps' own part rows (same words where they share a meaning).
    ("Sync memos", "메모 동기화"),
    ("Sync tasks", "할 일 동기화"),
    ("Memos", "메모"),
    ("Tasks", "할 일"),
];

/// One of the block's words in `lang`.
pub fn word(lang: &str, en: &'static str) -> String {
    if lang.starts_with("ko")
        && let Some((_, ko)) = WORDS.iter().find(|(e, _)| *e == en)
    {
        return (*ko).to_string();
    }
    en.to_string()
}

/// [`word`] with its `{}` filled.
pub fn wf(lang: &str, en: &'static str, arg: &str) -> String {
    word(lang, en).replacen("{}", arg, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> Paths {
        let d = std::env::temp_dir().join(format!("glasslet-panel-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // A client file, so sign-in is available without a built-in one.
        std::fs::write(d.join("google-client.json"), "{}").unwrap();
        Paths::under(d)
    }

    fn fake_in(p: &Paths, _c: Option<&str>, _x: &[&str], _o: &dyn Fn(&str), _s: &AtomicBool) -> Result<String, String> {
        set_flag(p, |c| {
            c.google = true;
            c.email = "a@b".into();
        })?;
        Ok("a@b".into())
    }

    fn fake_wait(_p: &Paths, _c: Option<&str>, _x: &[&str], _o: &dyn Fn(&str), s: &AtomicBool) -> Result<String, String> {
        while !s.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Err("sign-in cancelled".into())
    }

    fn fake_out(p: &Paths) -> Result<(), String> {
        set_flag(p, |c| {
            c.google = false;
            c.email.clear();
        })
    }

    fn cx() -> Ctx {
        Ctx { open: |_| {}, after: settings_on, auth_lost: false }
    }

    fn settle(p: &mut Panel) {
        for _ in 0..400 {
            p.poll(0);
            if !p.busy() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the job never ended");
    }

    fn has_client(p: &Paths) -> bool {
        glasslet_google::oauth::has_client(&p.config_root)
    }

    #[test]
    fn the_settings_switch_signs_in_then_turns_on_and_off_alone() {
        let p = scratch("switch");
        if !has_client(&p) {
            return; // the client file name differs: nothing to start
        }
        set_flag(&p, |c| c.settings = false).unwrap();
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_out);
        assert_eq!(a.press("sync-settings", 0, &cx()), Pressed::Started);
        settle(&mut a);
        assert!(a.signed_in() && a.settings());
        set_flag(&p, |c| c.memos = true).unwrap();
        assert_eq!(a.press("sync-settings", 0, &cx()), Pressed::Changed);
        let c = Config::load(&p);
        assert!(c.google && !c.settings && c.memos, "off turns only the settings part off");
    }

    #[test]
    fn signing_out_asks_for_a_second_press() {
        let p = scratch("out");
        set_flag(&p, |c| {
            c.google = true;
            c.email = "a@b".into();
        })
        .unwrap();
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_out);
        assert_eq!(a.press("sync-account", 1_000, &cx()), Pressed::Armed);
        let rows = a.head("en", 1_000, &Shown::Hidden, false, false);
        assert_eq!(rows[1].value, "Press again to sign out");
        // Too late: asks again.
        assert_eq!(a.press("sync-account", 1_000 + ARM_MS, &cx()), Pressed::Armed);
        assert_eq!(a.press("sync-account", 2_000 + ARM_MS, &cx()), Pressed::Started);
        settle(&mut a);
        assert!(!a.signed_in());
        assert_eq!(a.take_news("en"), Some((false, "Signed out of Google on this PC. Nothing was deleted.".into())));
        assert_eq!(a.take_news("en"), None, "told once");
    }

    #[test]
    fn a_waiting_sign_in_is_cancelled_by_the_same_row() {
        let p = scratch("cancel");
        if !has_client(&p) {
            return;
        }
        let mut a = Panel::with_fakes(Some(p.clone()), fake_wait, fake_out);
        assert_eq!(a.press("sync-account", 0, &cx()), Pressed::Started);
        assert!(a.signing_in());
        assert_eq!(a.press("sync-account", 0, &cx()), Pressed::Cancelled);
        settle(&mut a);
        assert!(a.problem.is_empty(), "a cancel is no error");
        assert_eq!(a.take_news("en"), None, "nor a toast");
        assert!(!a.signed_in());
    }

    #[test]
    fn another_apps_change_shows_at_the_next_poll() {
        let p = scratch("other");
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_out);
        let mut b = Panel::with_fakes(Some(p.clone()), fake_in, fake_out);
        set_flag(&p, |c| c.google = true).unwrap();
        a.poll(0);
        b.poll(0);
        let on = !b.settings();
        assert_eq!(a.press("sync-settings", 0, &cx()), Pressed::Changed);
        // Times can be equal within a coarse clock: force the read like a later tick would.
        b.stamp = None;
        assert!(b.poll(0));
        assert_eq!(b.settings(), on);
    }

    #[test]
    fn no_client_is_one_line() {
        let d = std::env::temp_dir().join(format!("glasslet-panel-none-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let p = Paths::under(d);
        let mut a = Panel::with_fakes(Some(p.clone()), fake_in, fake_out);
        // Without any client (built-in or given), and no Downloads file.
        a.client = false;
        let rows = a.head("ko", 0, &Shown::Hidden, false, false);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].value, "이 빌드에서는 구글 로그인을 쓸 수 없어요");
        assert!(a.tail("ko").is_empty());
    }

    #[test]
    fn rows_are_in_one_order_with_one_wording() {
        let p = scratch("rows");
        set_flag(&p, |c| {
            c.google = true;
            c.email = "a@b".into();
        })
        .unwrap();
        let a = Panel::with_fakes(Some(p), fake_in, fake_out);
        let ids: Vec<_> = a.head("ko", 0, &Shown::Synced(0), false, false).iter().map(|r| r.id).collect();
        assert_eq!(ids, ["", "sync-account", "sync-settings", "sync-status"]);
        let r = a.head("ko", 120_000, &Shown::Synced(0), false, false);
        assert_eq!(r[1].value, "a@b");
        assert_eq!(r[3].value, "2분 전 동기화함");
        assert_eq!(a.tail("en")[0].label, "Sync now");
        // A stopped sign-in shows while the settings part is on, not after it is off.
        assert_eq!(a.head("en", 0, &Shown::SignIn, false, false)[1].value, "Sign in again");
        let mut a = a;
        a.config.settings = false;
        assert_eq!(a.head("en", 0, &Shown::SignIn, false, false)[1].value, "a@b");
    }

    #[test]
    fn sign_in_again_is_what_the_press_does() {
        let p = scratch("again");
        set_flag(&p, |c| {
            c.google = true;
            c.settings = true;
            c.email = "a@b".into();
        })
        .unwrap();
        let mut a = Panel::with_fakes(Some(p), fake_in, fake_out);
        let shown = Shown::SignIn;
        assert_eq!(a.head("en", 0, &shown, false, false)[1].value, "Sign in again");
        let cx = Ctx { auth_lost: a.needs_sign_in(&shown, false), ..cx() };
        assert_eq!(a.press("sync-account", 0, &cx), Pressed::Started, "never arms a sign-out");
        settle(&mut a);
        assert_eq!(a.sign_ins, 1, "a sign-in that went well is counted");
    }

    #[test]
    fn forgetting_parts_clears_todo_like_its_own_clear() {
        use glasslet_todo_sync::state::{DocState, FILE};
        assert_eq!(FILE, TODO_STATE);
        let p = scratch("forget");
        let todo = p.state("todo");
        std::fs::create_dir_all(todo.join("sync-base")).unwrap();
        let mut st = glasslet_todo_sync::State { root: "/r".into(), account: "a@b".into(), last_ok: 5, aside: 3, frozen: vec!["x".into()], ..Default::default() };
        st.docs.insert("x".into(), DocState { id: "1".into(), ..Default::default() });
        st.save(&todo).unwrap();
        std::fs::create_dir_all(p.state("memo")).unwrap();
        std::fs::write(p.state("memo").join("sync-google.json"), "{}").unwrap();
        forget_parts(&p);
        let st = glasslet_todo_sync::State::load(&todo);
        assert_eq!((st.root.as_str(), st.account.as_str()), ("/r", "a@b"));
        assert!(st.docs.is_empty() && st.last_ok == 0 && st.aside == 0 && st.frozen.is_empty());
        assert!(!todo.join("sync-base").exists());
        assert!(!p.state("memo").join("sync-google.json").exists());
    }

    #[test]
    fn a_later_sign_in_keeps_the_scopes_granted_before() {
        let saved = vec![account::SCOPE_TASKS.to_string(), "https://example/extra".to_string()];
        let s = account::wanted_scopes(&saved, &[]);
        assert!(s.iter().any(|x| x == "https://example/extra") && s.iter().any(|x| x == account::SCOPE_TASKS));
    }
}
