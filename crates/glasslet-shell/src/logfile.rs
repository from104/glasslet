//! The error log every app keeps on this PC (docs/ERROR-LOGS-DESIGN.md).
//!
//! `init("day")` at start: the `log` macros of every crate then go to
//! `<state>/logs/day.log` (`~/.local/state/glasslet/logs`,
//! `%LOCALAPPDATA%\glasslet\logs`, `~/Library/Logs/glasslet`), one line an
//! event. Past 512 KB the file becomes `day.log.1` and a new one starts, so
//! an app keeps at most 1 MB. A panic is written (with its place) before the
//! process ends. Tokens, codes, URL queries and e-mail addresses are masked
//! here, whatever the caller passed. Nothing is ever sent anywhere.
//!
//! `GLASSLET_LOG=debug` (or `trace`) keeps debug lines too; else from info up.
//! Debug builds of the apps also print to stderr (not the CLI: its stderr is
//! its answer, e.g. `--json` errors).

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

/// One file's size before it is turned over.
pub const CAP: u64 = 512 * 1024;
/// The target a panic is written with; [`crashed_last_time`] looks for it.
const PANIC: &str = "panic";
const START: &str = "start";

/// The Suite's log folder: `logs` in the state root, except `~/Library/Logs/glasslet`
/// on macOS (where Console.app shows it) unless a scratch run moved the folders.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") && !crate::paths::is_scratch() {
        return std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Logs/glasslet"));
    }
    crate::paths::state_root().map(|d| d.join("logs"))
}

/// An app's current log file.
#[must_use]
pub fn path(app: &str) -> Option<PathBuf> {
    dir().map(|d| d.join(format!("{app}.log")))
}

struct Sink {
    path: PathBuf,
    file: Mutex<Option<(File, u64)>>,
    level: log::LevelFilter,
    stderr: bool,
    forward: Option<Box<dyn log::Log>>,
}

impl Sink {
    fn open(&self) -> Option<(File, u64)> {
        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .ok()?;
        let len = f.metadata().map_or(0, |m| m.len());
        Some((f, len))
    }

    fn write(&self, line: &str, sync: bool) {
        let mut g = self
            .file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if g.as_ref()
            .is_some_and(|(_, len)| *len > 0 && len + line.len() as u64 > CAP)
        {
            // Closed first: Windows renames no open file.
            *g = None;
            let _ = std::fs::rename(&self.path, self.path.with_extension("log.1"));
        }
        if g.is_none() {
            *g = self.open();
        }
        if let Some((f, len)) = g.as_mut()
            && f.write_all(line.as_bytes()).is_ok()
        {
            *len += line.len() as u64;
            if sync {
                let _ = f.sync_all();
            }
        }
    }
}

impl log::Log for Sink {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= self.level
    }

    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let msg = mask(&r.args().to_string());
        let line = format!(
            "{} {:<5} {}: {}\n",
            stamp(),
            r.level(),
            r.target(),
            msg.replace('\n', "\n    ")
        );
        if self.stderr {
            eprint!("{line}");
        }
        self.write(&line, r.target() == PANIC);
        if let Some(f) = &self.forward {
            f.log(r);
        }
    }

    fn flush(&self) {
        if let Some((f, _)) = self
            .file
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            let _ = f.flush();
        }
    }
}

static CRASHED: OnceLock<bool> = OnceLock::new();

/// Starts the log for `app` (`calc`, `memo`, `day`, `todo`, `clock`, `cli`).
/// False when another logger is already set or there is no folder.
#[must_use]
pub fn init(app: &str) -> bool {
    init_with(app, None)
}

/// [`init`], also handing every line to `forward` (Android's logcat).
pub fn init_with(app: &str, forward: Option<Box<dyn log::Log>>) -> bool {
    let Some(path) = path(app) else { return false };
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = CRASHED.set(ended_in_panic(&path));
    let level = match std::env::var("GLASSLET_LOG").unwrap_or_default() {
        v if v.split(',').any(|p| p == "trace") => log::LevelFilter::Trace,
        v if v.split(',').any(|p| p == "debug") => log::LevelFilter::Debug,
        _ => log::LevelFilter::Info,
    };
    let sink = Sink {
        path,
        file: Mutex::new(None),
        level,
        stderr: cfg!(debug_assertions) && app != "cli",
        forward,
    };
    if log::set_boxed_logger(Box::new(sink)).is_err() {
        return false;
    }
    log::set_max_level(level);
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        log::error!(target: PANIC, "thread {thread}: {info}");
        prev(info);
    }));
    log::info!(target: START, "glasslet {} {app} {} {}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    true
}

/// Whether this app's last run ended in a panic (read before this run's start line).
pub fn crashed_last_time() -> bool {
    CRASHED.get().copied().unwrap_or(false)
}

/// The last `n` error lines of `app`'s log (both files), oldest first.
#[must_use]
pub fn recent_errors(app: &str, n: usize) -> Vec<String> {
    let Some(p) = path(app) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for f in [p.with_extension("log.1"), p] {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let mut cur: Option<String> = None;
        for l in text.lines() {
            if let Some(rest) = l.strip_prefix("    ") {
                if let Some(c) = cur.as_mut() {
                    c.push('\n');
                    c.push_str(rest);
                }
                continue;
            }
            out.extend(cur.take());
            if l.split_whitespace().nth(2) == Some("ERROR") {
                cur = Some(l.to_string());
            }
        }
        out.extend(cur);
    }
    let skip = out.len().saturating_sub(n);
    out.split_off(skip)
}

/// Whether the file's last start line is followed by a panic line.
fn ended_in_panic(path: &std::path::Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let len = f.metadata().map_or(0, |m| m.len());
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)));
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&buf);
    let target = |l: &str| {
        l.split_whitespace()
            .nth(3)
            .map(|t| t.trim_end_matches(':').to_string())
    };
    let mut panicked = false;
    for l in text.lines() {
        match target(l).as_deref() {
            Some(START) => panicked = false,
            Some(PANIC) => panicked = true,
            _ => {}
        }
    }
    panicked
}

/// `2026-12-08 21:05:03.120+09:00`
fn stamp() -> String {
    let ms = crate::time::now_ms();
    let off = crate::time::local_offset_secs(ms.div_euclid(1000));
    let sign = if off < 0 { '-' } else { '+' };
    format!(
        "{}{sign}{:02}:{:02}",
        crate::time::datetime(ms),
        off.abs() / 3600,
        off.abs() / 60 % 60
    )
}

/// Keys whose values never reach the file.
const SECRET_KEYS: [&str; 8] = [
    "code",
    "refresh_token",
    "access_token",
    "id_token",
    "client_secret",
    "code_verifier",
    "token",
    "password",
];

/// Masks what must not be written: URL queries, bearer tokens, Google token
/// shapes (`ya29.`, `1//`), secret `key=value` / `"key": "value"` pairs and
/// e-mail addresses.
#[must_use]
pub fn mask(s: &str) -> String {
    // Pairs first, over the whole text: `"key": "value"` may hold a space.
    let s = mask_values(s);
    let mut out = String::with_capacity(s.len());
    let words = s.split_inclusive(|c: char| c.is_whitespace());
    let mut bearer = false;
    for w in words {
        let (body, ws) = w.split_at(w.trim_end().len());
        if bearer && !body.is_empty() {
            out.push('…');
            out.push_str(ws);
            bearer = false;
            continue;
        }
        bearer = body.eq_ignore_ascii_case("bearer");
        out.push_str(&mask_word(body));
        out.push_str(ws);
    }
    out
}

fn is_token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~' | '+' | '/' | '=' | '%')
}

fn mask_word(w: &str) -> String {
    // A URL keeps its path; the query goes.
    let w = match (w.find("://"), w.find('?')) {
        (Some(s), Some(q)) if q > s => {
            let end = w[q..]
                .find(['"', '\'', ')', '>', ','])
                .map_or(w.len(), |e| q + e);
            format!("{}?…{}", &w[..q], &w[end..])
        }
        _ => w.to_string(),
    };
    let mut w = w;
    for prefix in ["ya29.", "1//"] {
        while let Some(i) = w
            .find(prefix)
            .filter(|&i| w[i + prefix.len()..].starts_with(|c: char| is_token_char(c) && c != '…'))
        {
            let start = i + prefix.len();
            let end = w[start..]
                .find(|c: char| !is_token_char(c))
                .map_or(w.len(), |e| start + e);
            w.replace_range(start..end, "…");
        }
    }
    // name@host.tld → …@…
    if let Some(at) = w.find('@') {
        let is_mail = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+');
        let start = w[..at].rfind(|c: char| !is_mail(c)).map_or(0, |i| i + 1);
        let end = w[at + 1..]
            .find(|c: char| !is_mail(c))
            .map_or(w.len(), |e| at + 1 + e);
        if start < at && w[at + 1..end].contains('.') {
            w.replace_range(start..end, "…@…");
        }
    }
    w
}

/// `code=abc&x` → `code=…&x`; `"refresh_token":"abc"` → `"refresh_token":"…"`.
fn mask_values(w: &str) -> String {
    let mut out = w.to_string();
    for key in SECRET_KEYS {
        let mut from = 0;
        while let Some(rel) = out[from..].find(key) {
            let k = from + rel;
            let after = k + key.len();
            from = after;
            // The whole name: not the tail of another word ("passcode").
            if out[..k].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            let rest = &out[after..];
            let sep = rest.trim_start_matches('"').trim_start();
            let Some(v) = sep.strip_prefix([':', '=']) else {
                continue;
            };
            let v = v.trim_start().trim_start_matches('"');
            let start = out.len() - v.len();
            let end = v
                .find(['"', '&', ',', '}', ' ', '\''])
                .map_or(out.len(), |e| start + e);
            if end > start && &out[start..end] != "…" {
                out.replace_range(start..end, "…");
                from = start + "…".len();
            } else {
                from = end;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_secrets() {
        let cases = [
            (
                "GET https://oauth2.googleapis.com/token?code=4/0Ab&state=x failed",
                "GET https://oauth2.googleapis.com/token?… failed",
            ),
            (
                "Authorization: Bearer ya29.a0AfB_byC",
                "Authorization: Bearer …",
            ),
            (
                r#"{"access_token":"ya29.xyz","refresh_token": "1//0gAbc-_","expires_in":3599}"#,
                r#"{"access_token":"…","refresh_token": "…","expires_in":3599}"#,
            ),
            ("token 1//0e9Xq-long_value here", "token 1//… here"),
            (
                "grant_type=authorization_code&code=4/abc&code_verifier=xyz",
                "grant_type=authorization_code&code=…&code_verifier=…",
            ),
            (
                "signed in as kim.lee+x@gmail.com (acct 2)",
                "signed in as …@… (acct 2)",
            ),
            ("passcode=1234 stays a word", "passcode=1234 stays a word"),
            (
                "network: native-tls: unable to find any user-specified roots in the final cert chain",
                "network: native-tls: unable to find any user-specified roots in the final cert chain",
            ),
            (
                "C:\\Users\\x\\AppData\\Local\\glasslet\\logs",
                "C:\\Users\\x\\AppData\\Local\\glasslet\\logs",
            ),
        ];
        for (i, o) in cases {
            assert_eq!(mask(i), o, "{i}");
        }
    }

    #[test]
    fn turns_over_reads_errors_and_sees_a_panic() {
        let d = std::env::temp_dir().join(format!("glasslet-logfile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("t.log");
        let sink = Sink {
            path: p.clone(),
            file: Mutex::new(None),
            level: log::LevelFilter::Info,
            stderr: false,
            forward: None,
        };
        let line = format!(
            "2026-12-08 10:00:00.000+09:00 INFO  x: {}\n",
            "a".repeat(1000)
        );
        for _ in 0..600 {
            sink.write(&line, false);
        }
        assert!(std::fs::metadata(&p).unwrap().len() <= CAP);
        assert!(std::fs::metadata(p.with_extension("log.1")).unwrap().len() <= CAP);
        sink.write(
            "2026-12-08 10:00:01.000+09:00 INFO  start: glasslet\n",
            false,
        );
        sink.write("2026-12-08 10:00:02.000+09:00 ERROR glasslet_google: sign-in failed\n    second line\n", false);
        assert!(!ended_in_panic(&p));
        sink.write(
            "2026-12-08 10:00:03.000+09:00 ERROR panic: thread main: boom\n",
            true,
        );
        assert!(ended_in_panic(&p));
        sink.write(
            "2026-12-08 10:00:04.000+09:00 INFO  start: glasslet\n",
            false,
        );
        assert!(!ended_in_panic(&p));
        drop(sink);
        // recent_errors reads through path(); read the file the same way here.
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("sign-in failed\n    second line"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
