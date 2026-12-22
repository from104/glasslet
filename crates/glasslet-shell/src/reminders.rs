//! The reminders folder every Suite app shares (CLOCK-DESIGN §6.1).
//!
//! ```text
//! <data>/reminders/
//!   memo.json  day.json  todo.json   each written only by its own app
//!   clock.json                       Clock's alarms (same items + rule fields)
//!   acks/<device>.json               written only by that PC's Clock
//!   .trash/
//! ```
//!
//! A file is `{"v":1,"items":[…]}`; an item is
//! `{"id","at","title","note","open":{"app","id"},"actions":[…],"rrule"}`
//! with `at` in RFC 3339 with its offset. Fields this version does not know
//! are kept as they are (`Item::extra`), so an older app never drops what a
//! newer one wrote. Clock rings them; the owning app opens them.

use glasslet_num::to_int;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// The format version written in every file. Tests pin it.
pub const VERSION: u64 = 1;
/// The apps that may own reminders and be opened from one.
pub const SOURCES: [&str; 4] = ["memo", "day", "todo", "clock"];
/// Acks older than this are cleaned.
pub const ACK_KEEP_MS: i64 = 30 * 86_400_000;

/// `<data>/reminders`.
#[must_use]
pub fn dir(data_root: &Path) -> PathBuf {
    data_root.join("reminders")
}

/// What to open when the user presses Open: an app from [`SOURCES`] and an
/// id inside it (Memo: the memo's path relative to its data folder).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub app: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Item {
    pub id: String,
    /// RFC 3339 with offset, e.g. `2026-12-01T13:50:00+09:00`.
    pub at: String,
    pub title: String,
    pub note: String,
    pub open: Option<Open>,
    pub actions: Vec<String>,
    /// An RRULE (Clock computes the next time when the owner is not running).
    pub rrule: Option<String>,
    /// Every other field, kept untouched.
    pub extra: Map<String, Value>,
}

impl Item {
    /// The moment, in milliseconds since the epoch.
    #[must_use]
    pub fn at_ms(&self) -> Option<i64> {
        parse_rfc3339(&self.at)
    }

    pub fn from_json(v: &Value) -> Option<Item> {
        let o = v.as_object()?;
        let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let id = s("id");
        if id.is_empty() {
            return None;
        }
        let open = o.get("open").and_then(Value::as_object).and_then(|m| {
            let app = m.get("app")?.as_str()?.to_string();
            let id = m.get("id")?.as_str()?.to_string();
            Some(Open { app, id })
        });
        let actions = o
            .get("actions")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let known = ["v", "id", "at", "title", "note", "open", "actions", "rrule"];
        let extra = o
            .iter()
            .filter(|(k, _)| !known.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Some(Item {
            id,
            at: s("at"),
            title: s("title"),
            note: s("note"),
            open,
            actions,
            rrule: o
                .get("rrule")
                .and_then(Value::as_str)
                .filter(|r| !r.is_empty())
                .map(str::to_string),
            extra,
        })
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("at".into(), json!(self.at));
        o.insert("title".into(), json!(self.title));
        if !self.note.is_empty() {
            o.insert("note".into(), json!(self.note));
        }
        if let Some(op) = &self.open {
            o.insert("open".into(), json!({"app": op.app, "id": op.id}));
        }
        if !self.actions.is_empty() {
            o.insert("actions".into(), json!(self.actions));
        }
        if let Some(r) = &self.rrule {
            o.insert("rrule".into(), json!(r));
        }
        for (k, v) in &self.extra {
            o.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Value::Object(o)
    }
}

/// Read a reminders file's text. Items without an id are skipped.
///
/// # Errors
///
/// When the text is not JSON.
pub fn parse(text: &str) -> Result<Vec<Item>, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let items = match &v {
        Value::Object(o) => o
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        Value::Array(a) => a.clone(),
        _ => return Err("not a reminders file".into()),
    };
    Ok(items.iter().filter_map(Item::from_json).collect())
}

/// A reminders file's text.
pub fn to_text(items: &[Item]) -> String {
    let v = json!({"v": VERSION, "items": items.iter().map(Item::to_json).collect::<Vec<_>>()});
    serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"
}

/// The file of one source.
#[must_use]
pub fn file(dir: &Path, source: &str) -> PathBuf {
    dir.join(format!("{source}.json"))
}

/// Why a file could not be read.
#[derive(Debug, PartialEq)]
pub enum LoadError {
    /// Bad JSON, kept aside under this name; the caller shows a toast.
    Bad(PathBuf),
    Io(String),
}

/// Load one source's items: none when the file is missing. A file that is
/// not valid JSON is never overwritten: it is renamed to
/// `<name>.bad-<ms>` and reported.
///
/// # Errors
///
/// `Bad` when the file is not JSON (it is set aside), `Io` when it cannot be read.
pub fn load(dir: &Path, source: &str) -> Result<Vec<Item>, LoadError> {
    let f = file(dir, source);
    let text = match std::fs::read_to_string(&f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(LoadError::Io(e.to_string())),
    };
    parse(&text).map_err(|_| keep_bad(&f))
}

/// Rename a bad file out of the way (never lose what the user had).
#[must_use]
pub fn keep_bad(f: &Path) -> LoadError {
    let mut name = f.as_os_str().to_owned();
    name.push(format!(".bad-{}", crate::time::now_ms()));
    let to = PathBuf::from(name);
    match std::fs::rename(f, &to) {
        Ok(()) => LoadError::Bad(to),
        Err(e) => LoadError::Io(e.to_string()),
    }
}

/// Read another app's file: like [`load`], but a bad file is left where it
/// is (only its owner sets it aside) and reported as `Bad(its path)`.
///
/// # Errors
///
/// `Bad` when the file is not JSON (it is left in place), `Io` when it cannot be read.
pub fn read(dir: &Path, source: &str) -> Result<Vec<Item>, LoadError> {
    let f = file(dir, source);
    let text = match std::fs::read_to_string(&f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(LoadError::Io(e.to_string())),
    };
    parse(&text).map_err(|_| LoadError::Bad(f))
}

/// Save one source's items under the folder lock, atomically.
///
/// # Errors
///
/// When the folder cannot be created or locked, or the file cannot be written.
pub fn save(dir: &Path, source: &str, items: &[Item]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let _lock = crate::paths::DirLock::acquire(dir)?;
    crate::paths::write_atomic(&file(dir, source), &to_text(items))
}

/// Whether an open target is safe to hand to an app: a known app, and an id
/// that is a short relative name (no control characters, no absolute path,
/// no `..`).
pub fn valid_open(o: &Open) -> bool {
    SOURCES.contains(&o.app.as_str())
        && !o.id.is_empty()
        && o.id.len() <= 512
        && !o.id.chars().any(char::is_control)
        && !o.id.starts_with('/')
        && !o.id.starts_with('\\')
        && !(o.id.len() > 1 && o.id.as_bytes()[1] == b':')
        && !o.id.split(['/', '\\']).any(|c| c == "..")
}

/// The program of a Suite app: next to this one first, else on the PATH.
#[must_use]
pub fn app_exe(app: &str) -> PathBuf {
    let name = if cfg!(windows) {
        format!("glasslet-{app}.exe")
    } else {
        format!("glasslet-{app}")
    };
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(&name)))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// A Suite app to start from another program, detached from the caller's
/// stdin, stdout and stderr. An app that inherits them keeps the caller's
/// pipe open for as long as it runs, so `glasslet-cli day ui w | jq` (or an
/// agent reading the CLI's output) would wait until the app is closed.
#[must_use]
pub fn app_command(app: &str) -> std::process::Command {
    use std::process::Stdio;
    let mut cmd = std::process::Command::new(app_exe(app));
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

/// Open a reminder's target in its app: `glasslet-<app> --open -- <id>`. A
/// running app is reached through its own second-start path (its lock is
/// held, so the new start leaves the command in its inbox and ends).
#[must_use]
pub fn open(o: &Open) -> bool {
    if !valid_open(o) {
        return false;
    }
    app_command(&o.app)
        .args(["--open", "--", &o.id])
        .spawn()
        .is_ok()
}

// ---------------------------------------------------------------- acks

/// What happened to one ringing of a reminder on one PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ack {
    /// `source:id@at` ([`ack_key`]).
    pub key: String,
    /// `done`, `dismissed`, `snoozed`, `missed`.
    pub state: String,
    /// When it was written.
    pub when: i64,
    /// Snoozed: rings again at this time.
    pub until: Option<i64>,
}

/// The ack key of one ringing: the source, the item id and its original time.
#[must_use]
pub fn ack_key(source: &str, id: &str, at: &str) -> String {
    format!("{source}:{id}@{at}")
}

/// `acks/<device>.json`.
#[must_use]
pub fn acks_file(dir: &Path, device: &str) -> PathBuf {
    dir.join("acks").join(format!("{device}.json"))
}

pub fn parse_acks(text: &str) -> Vec<Ack> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(o) = v.get("acks").and_then(Value::as_object) else {
        return Vec::new();
    };
    o.iter()
        .filter_map(|(k, a)| {
            Some(Ack {
                key: k.clone(),
                state: a.get("state")?.as_str()?.to_string(),
                when: a.get("when").and_then(Value::as_i64).unwrap_or(0),
                until: a.get("until").and_then(Value::as_i64),
            })
        })
        .collect()
}

#[must_use]
pub fn acks_text(acks: &[Ack]) -> String {
    let mut o = Map::new();
    for a in acks {
        let mut e = json!({"state": a.state, "when": a.when});
        if let Some(u) = a.until {
            e["until"] = json!(u);
        }
        o.insert(a.key.clone(), e);
    }
    serde_json::to_string_pretty(&json!({"v": VERSION, "acks": o})).unwrap_or_default() + "\n"
}

#[must_use]
pub fn load_acks(dir: &Path, device: &str) -> Vec<Ack> {
    std::fs::read_to_string(acks_file(dir, device))
        .map(|t| parse_acks(&t))
        .unwrap_or_default()
}

/// Writes the acknowledgements of `device`.
///
/// # Errors
///
/// When the file cannot be written.
pub fn save_acks(dir: &Path, device: &str, acks: &[Ack]) -> std::io::Result<()> {
    crate::paths::write_atomic(&acks_file(dir, device), &acks_text(acks))
}

/// Drop acks whose reminder is gone or moved (`live` holds the keys that
/// still exist) and acks older than 30 days. Snoozes of a gone reminder go
/// too, so a cancelled reminder never rings again.
pub fn clean_acks<S: std::hash::BuildHasher>(
    acks: &mut Vec<Ack>,
    live: &std::collections::HashSet<String, S>,
    now: i64,
) {
    acks.retain(|a| live.contains(&a.key) && now - a.when < ACK_KEEP_MS);
}

/// This PC's id for its acks file: made once and kept in the state root.
#[must_use]
pub fn device_id(state_root: &Path) -> String {
    let f = state_root.join("device-id");
    if let Ok(t) = std::fs::read_to_string(&f) {
        let t = t.trim();
        if !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return t.to_string();
        }
    }
    // Unique enough for one person's PCs: time, process and a stack address.
    let seed = to_int::<u64>(crate::time::now_ms())
        ^ (u64::from(std::process::id()) << 32)
        ^ (&raw const f as u64);
    let mut x = seed | 1;
    let mut id = String::new();
    for _ in 0..12 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        id.push(char::from(
            b"0123456789abcdefghijklmnopqrstuvwxyz"[(x % 36) as usize],
        ));
    }
    let _ = crate::paths::write_atomic(&f, &id);
    id
}

// ---------------------------------------------------------------- RFC 3339

/// Milliseconds since the epoch of `2026-12-01T13:50:00+09:00` (also `Z`,
/// fractional seconds, and a space for `T`).
#[must_use]
pub fn parse_rfc3339(text: &str) -> Option<i64> {
    let text = text.trim();
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let num = |r: std::ops::Range<usize>| text.get(r)?.parse::<i64>().ok();
    let (year, mo, day, hour, mi, se) = (
        num(0..4)?,
        num(5..7)?,
        num(8..10)?,
        num(11..13)?,
        num(14..16)?,
        num(17..19)?,
    );
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || !(bytes[10] == b'T' || bytes[10] == b't' || bytes[10] == b' ')
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return None;
    }
    if !(1..=12).contains(&mo) || !(1..=31).contains(&day) || hour > 23 || mi > 59 || se > 60 {
        return None;
    }
    let mut pos = 19;
    let mut ms = 0i64;
    if bytes.get(pos) == Some(&b'.') {
        pos += 1;
        let start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        let frac = &text[start..pos];
        let digits: String = frac.chars().chain("000".chars()).take(3).collect();
        ms = digits.parse().ok()?;
    }
    let off = match text.get(pos..)? {
        "Z" | "z" => 0,
        t if t.len() == 6 && (t.starts_with('+') || t.starts_with('-')) && &t[3..4] == ":" => {
            let sign = if t.starts_with('-') { -1 } else { 1 };
            sign * (t[1..3].parse::<i64>().ok()? * 3600 + t[4..6].parse::<i64>().ok()? * 60)
        }
        _ => return None,
    };
    let days = days_from_civil(year, mo, day);
    Some(((days * 86_400 + hour * 3600 + mi * 60 + se - off) * 1000) + ms)
}

/// RFC 3339 of `ms` with the given offset (seconds east of UTC), to the second.
#[must_use]
pub fn rfc3339(ms: i64, offset_secs: i64) -> String {
    let local = ms.div_euclid(1000) + offset_secs;
    let days = local.div_euclid(86_400);
    let secs = local.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let sign = if offset_secs < 0 { '-' } else { '+' };
    let offset_abs = offset_secs.abs();
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60,
        offset_abs / 3600,
        offset_abs % 3600 / 60
    )
}

/// RFC 3339 of `ms` in the system time zone.
#[must_use]
pub fn rfc3339_local(ms: i64) -> String {
    rfc3339(ms, crate::time::local_offset_secs(ms.div_euclid(1000)))
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    /// A started app gets none of the caller's stdio, so a pipe on the
    /// caller closes when the caller ends (the CLI's `day ui`, `fullscreen`).
    /// Linux only: the probe reads `/proc`, which macOS does not have.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_started_app_does_not_hold_the_callers_pipes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let name = format!("stdio-probe-{}", std::process::id());
        let exe = dir.join(format!("glasslet-{name}"));
        let out = dir.join(format!("glasslet-{name}.out"));
        std::fs::write(&exe, format!("#!/bin/sh\ns=$(readlink /proc/$$/fd/0 /proc/$$/fd/1 /proc/$$/fd/2)\necho \"$s\" > '{}'\n", out.display())).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Another test thread's fork can still hold the new file open for
        // writing a moment (ETXTBSY); try again then.
        let mut st = app_command(&name).status();
        for _ in 0..50 {
            match &st {
                Err(e) if e.raw_os_error() == Some(26) => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    st = app_command(&name).status();
                }
                _ => break,
            }
        }
        let st = st.unwrap();
        let seen = std::fs::read_to_string(&out).unwrap_or_default();
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::remove_file(&out);
        assert!(st.success());
        assert_eq!(seen.lines().collect::<Vec<_>>(), ["/dev/null"; 3]);
    }

    use super::*;

    #[test]
    fn version_and_round_trip_keep_unknown_fields() {
        let text = r#"{"v":1,"items":[{"id":"a","at":"2026-12-01T13:50:00+09:00","title":"회의","open":{"app":"memo","id":"업무/회의.md"},"actions":["done"],"future":{"x":1}}]}"#;
        let items = parse(text).unwrap();
        assert_eq!(items[0].open.as_ref().unwrap().id, "업무/회의.md");
        let again = parse(&to_text(&items)).unwrap();
        assert_eq!(again, items);
        assert!(to_text(&items).contains("\"future\""));
        assert!(to_text(&[]).contains("\"v\": 1"), "the version is pinned");
    }

    #[test]
    fn times() {
        assert_eq!(parse_rfc3339("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_rfc3339("1970-01-01T09:00:00+09:00"), Some(0));
        assert_eq!(
            parse_rfc3339("2026-12-01T13:50:00.5+09:00"),
            Some(1_796_100_600_500)
        );
        assert_eq!(
            rfc3339(1_796_100_600_000, 9 * 3600),
            "2026-12-01T13:50:00+09:00"
        );
        assert_eq!(rfc3339(0, -5 * 3600 - 1800), "1969-12-31T18:30:00-05:30");
        assert_eq!(parse_rfc3339("2026-13-01T00:00:00Z"), None);
        assert_eq!(parse_rfc3339("nonsense"), None);
    }

    #[test]
    fn open_targets_are_checked() {
        let ok = |app: &str, id: &str| {
            valid_open(&Open {
                app: app.into(),
                id: id.into(),
            })
        };
        assert!(ok("memo", "업무/회의 메모.md"));
        assert!(!ok("bash", "x"));
        assert!(!ok("memo", "../etc/passwd"));
        assert!(!ok("memo", "/etc/passwd"));
        assert!(!ok("memo", "C:\\x"));
        assert!(!ok("memo", "a\nb"));
        assert!(!ok("memo", ""));
    }

    #[test]
    fn acks_round_trip_and_clean() {
        let now = 100 * 86_400_000;
        let mut acks = vec![
            Ack {
                key: ack_key("memo", "a", "t1"),
                state: "done".into(),
                when: now,
                until: None,
            },
            Ack {
                key: ack_key("memo", "b", "t1"),
                state: "snoozed".into(),
                when: now,
                until: Some(now + 5),
            },
            Ack {
                key: ack_key("memo", "c", "t1"),
                state: "done".into(),
                when: now - ACK_KEEP_MS - 1,
                until: None,
            },
        ];
        assert_eq!(parse_acks(&acks_text(&acks)).len(), 3);
        let live: std::collections::HashSet<String> = ["memo:a@t1", "memo:c@t1"]
            .iter()
            .map(std::string::ToString::to_string)
            .collect();
        clean_acks(&mut acks, &live, now);
        assert_eq!(acks.len(), 1, "b is gone (cancelled snooze), c is old");
        assert_eq!(acks[0].key, "memo:a@t1");
    }

    #[test]
    fn bad_file_is_kept_aside() {
        let d = std::env::temp_dir().join(format!("glasslet-rem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(file(&d, "memo"), "{oops").unwrap();
        assert!(matches!(read(&d, "memo"), Err(LoadError::Bad(_))));
        assert!(
            file(&d, "memo").exists(),
            "a reader leaves another app's file alone"
        );
        assert!(matches!(load(&d, "memo"), Err(LoadError::Bad(_))));
        assert!(!file(&d, "memo").exists());
        assert_eq!(load(&d, "memo"), Ok(Vec::new()));
        save(
            &d,
            "memo",
            &[Item {
                id: "x".into(),
                at: "2026-01-01T00:00:00Z".into(),
                ..Default::default()
            }],
        )
        .unwrap();
        assert_eq!(load(&d, "memo").unwrap().len(), 1);
        let id = device_id(&d);
        assert_eq!(id, device_id(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}
