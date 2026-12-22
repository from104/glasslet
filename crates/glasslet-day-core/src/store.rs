//! The data folder: calendars as folders, one .ics per event (vdir),
//! the trash, conflict copies, and every write (DAY-DESIGN §14).
//!
//! Rules (DAY-TODO-CONTRACT §1, §10.1):
//! - Reading never writes.
//! - A write takes the lock `<state>/day/.lock` (outside the synced folder),
//!   reads the file again, and writes only when it is still what was read
//!   (mtime, size, hash); otherwise [`WriteError::Changed`].
//! - Every write ends with [`crate::reminders::sync`] inside the same lock.

use glasslet_num::to_int;
use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use glasslet_cal_core::Date;
use glasslet_cal_core::rule::{LunarRule, Rule};
use glasslet_shell::paths::{DirLock, write_atomic};
use serde_json::{Value, json};

use crate::event::{Event, Moment, Override, Remind, read, write};
use crate::expand::{self, Occurrence};
use crate::time::{Wall, Zone, from_ms, ics_wall};

/// Where Day's files live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    /// The data folder (calendars).
    pub day: PathBuf,
    /// This PC only: the lock, the inbox, window state (`<state>/day`).
    pub state: PathBuf,
    /// The Suite's reminders folder (`<data>/reminders`).
    pub reminders: PathBuf,
}

impl Roots {
    /// The folders for this run (DAY-DESIGN §2): `GLASSLET_DAY_DIR`, else
    /// `<data_dir>/day` (CLI `--data-dir`), else the `data_dir` setting, else
    /// `<data>/glasslet/day`. A scratch `GLASSLET_CONFIG_DIR` moves the
    /// reminders and state folders too, so a test never rings the real Clock.
    #[must_use]
    pub fn resolve(data_dir: Option<&Path>) -> Option<Roots> {
        Roots::resolve_with(None, data_dir)
    }

    /// [`Roots::resolve`] with the CLI's `--config-dir` (its `data/` and
    /// `state/` then hold the data and the lock, as for Clock).
    #[must_use]
    pub fn resolve_with(config_dir: Option<&Path>, data_dir: Option<&Path>) -> Option<Roots> {
        let config = glasslet_shell::paths::config_root_or(config_dir)?;
        let data = match data_dir {
            Some(d) => d.to_path_buf(),
            None if config_dir.is_some() => config.join("data"),
            None => glasslet_shell::paths::data_root()?,
        };
        let state = if config_dir.is_some() && std::env::var_os("GLASSLET_STATE_DIR").is_none() {
            config.join("state")
        } else {
            glasslet_shell::paths::state_root()?
        };
        let day = if let Some(d) = std::env::var_os("GLASSLET_DAY_DIR") {
            PathBuf::from(d)
        } else if data_dir.is_some() || config_dir.is_some() {
            data.join("day")
        } else if let Some(d) = setting_data_dir(&config) {
            d
        } else {
            data.join("day")
        };
        Some(Roots {
            day,
            state: state.join("day"),
            reminders: glasslet_shell::reminders::dir(&data),
        })
    }

    /// Everything under one folder (tests and scratch runs).
    #[must_use]
    pub fn under(base: &Path) -> Roots {
        Roots {
            day: base.join("day"),
            state: base.join("state/day"),
            reminders: base.join("reminders"),
        }
    }
}

/// The `data_dir` from `<config>/day/settings.json`.
fn setting_data_dir(config: &Path) -> Option<PathBuf> {
    let f = config.join("day/settings.json");
    let v: Value = serde_json::from_str(&fs::read_to_string(f).ok()?).ok()?;
    v.get("data_dir")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// A calendar: a folder whose name never changes, shown with a name and a tint.
#[derive(Clone, Debug, PartialEq)]
pub struct Calendar {
    pub id: String,
    pub name: String,
    pub tint: String,
    pub order: i64,
    pub dir: PathBuf,
}

/// What a file looked like when read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Seen {
    pub mtime: Option<SystemTime>,
    pub size: u64,
    pub hash: u64,
}

impl Seen {
    fn of(text: &str, path: &Path) -> Seen {
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        Seen {
            mtime: glasslet_shell::paths::mtime(path),
            size: text.len() as u64,
            hash: h.finish(),
        }
    }
}

/// An event with its calendar and file.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub event: Event,
    pub cal: String,
    pub file: PathBuf,
    pub seen: Seen,
    /// The file holds other series too (an exported calendar): read-only
    /// here, so a write never drops its neighbours.
    pub shared_file: bool,
}

/// A conflict copy made by a sync program, or a second file with the same
/// UID (DAY-DESIGN §14.6). Never ignored silently.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    /// The calendar both files are in.
    pub cal: String,
    pub uid: String,
    /// The file shown (newer).
    pub shown: PathBuf,
    /// The other file(s).
    pub others: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WriteError {
    /// The lock stayed busy.
    Busy,
    /// The file changed since it was read (by another program or PC).
    Changed(String),
    NotFound(String),
    /// More than one id starts with what was given.
    Ambiguous(Vec<String>),
    /// The series has rule parts this core cannot rewrite.
    ReadOnly,
    /// Not possible as asked (bad input, a later stage).
    Usage(String),
    Io(String),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::Busy => write!(f, "another program is writing; try again"),
            WriteError::Changed(id) => write!(f, "{id} changed outside since it was read"),
            WriteError::NotFound(id) => write!(f, "no event {id}"),
            WriteError::Ambiguous(ids) => write!(f, "several events match: {}", ids.join(", ")),
            WriteError::ReadOnly => write!(
                f,
                "this repeat has rule parts Glasslet cannot change; edit one occurrence instead"
            ),
            WriteError::Usage(m) => write!(f, "{m}"),
            WriteError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for WriteError {
    fn from(e: io::Error) -> Self {
        WriteError::Io(e.to_string())
    }
}

/// Which occurrences a change touches (DAY-DESIGN §16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    This,
    All,
    Following,
}

impl Scope {
    #[must_use]
    pub fn parse(s: &str) -> Option<Scope> {
        match s {
            "this" => Some(Scope::This),
            "all" => Some(Scope::All),
            "following" => Some(Scope::Following),
            _ => None,
        }
    }
}

/// A change to an event; `None` leaves a field as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub title: Option<String>,
    pub start: Option<Moment>,
    /// Exclusive.
    pub end: Option<Moment>,
    pub zone: Option<Zone>,
    pub location: Option<String>,
    pub note: Option<String>,
    pub rule: Option<Option<Rule>>,
    pub lunar: Option<Option<LunarRule>>,
    pub reminders: Option<Vec<Remind>>,
    pub tags: Option<Vec<String>>,
    pub links: Option<Vec<String>>,
}

impl Change {
    /// Only fields one occurrence can have of its own.
    fn occurrence_only(&self) -> bool {
        self.zone.is_none()
            && self.rule.is_none()
            && self.lunar.is_none()
            && self.reminders.is_none()
            && self.tags.is_none()
            && self.links.is_none()
    }
}

/// The trash keeps a deleted event this long.
pub const TRASH_DAYS: i64 = 30;
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// The nearest of the six tints to a `#rrggbb` colour (khal `color`).
#[must_use]
pub fn tint_of_color(hex: &str) -> &'static str {
    let digits = hex.trim().trim_start_matches('#');
    let channel = |i: usize| {
        f32::from(u8::from_str_radix(digits.get(i..i + 2).unwrap_or("80"), 16).unwrap_or(128))
            / 255.0
    };
    let (r, g, b) = (channel(0), channel(2), channel(4));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    if max - min < 0.12 {
        return "grey";
    }
    let spread = max - min;
    let hue = if r >= g && r >= b {
        60.0 * (((g - b) / spread).rem_euclid(6.0))
    } else if g >= b {
        60.0 * ((b - r) / spread + 2.0)
    } else {
        60.0 * ((r - g) / spread + 4.0)
    };
    // autumn 30, forest 140, ocean 210, amethyst 275, azalea 330.
    let centres = [
        (30.0, "autumn"),
        (140.0, "forest"),
        (210.0, "ocean"),
        (275.0, "amethyst"),
        (330.0, "azalea"),
    ];
    centres
        .iter()
        .min_by(|a, b| {
            let da = (hue - a.0).abs().min(360.0 - (hue - a.0).abs());
            let db = (hue - b.0).abs().min(360.0 - (hue - b.0).abs());
            da.total_cmp(&db)
        })
        .map_or("grey", |c| c.1)
}

/// The colour written to a khal `color` file for a tint.
#[must_use]
pub fn color_of_tint(t: &str) -> &'static str {
    match t {
        "autumn" => "#e08a3c",
        "forest" => "#3fa66b",
        "ocean" => "#3c8ce0",
        "amethyst" => "#9a6be0",
        "azalea" => "#e05c9a",
        _ => "#8a8f98",
    }
}

fn is_conflict_name(name: &str) -> bool {
    let l = name.to_lowercase();
    l.contains(".sync-conflict-")
        || l.contains("conflicted copy")
        || l.contains("(conflict")
        || l.contains("-conflict-")
}

fn safe_file_name(uid: &str) -> String {
    let s: String = uid
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    if s.is_empty() { "event".into() } else { s }
}

/// An event key naming its calendar: `<cal>/<uid>[@rid]`. An event is
/// one UID in one calendar; the same UID may be in several calendars (an
/// invited event in each calendar it is in). A bare `uid` still works where
/// it is in one calendar only. A calendar id is a folder name, so it never
/// holds `/`; the split is at the first one ([`Store::split_key`]).
#[must_use]
pub fn key(cal: &str, id: &str) -> String {
    format!("{cal}/{id}")
}

/// All of Day's data, read once (and again when files change).
#[derive(Debug, Default)]
pub struct Store {
    pub roots: Option<Roots>,
    pub cals: Vec<Calendar>,
    pub items: Vec<Item>,
    pub trash: Vec<Item>,
    pub conflicts: Vec<Conflict>,
    /// Files that could not be read (kept as they are).
    pub problems: Vec<(PathBuf, String)>,
    /// The default calendar id (`.glasslet/day.json`).
    pub default_cal: Option<String>,
    /// Folder mtimes at the last read (for [`Store::changed_outside`]).
    stamps: Vec<(PathBuf, Option<SystemTime>)>,
    /// A write found its file changed outside since the last read. An
    /// outside write within the file system's time tick keeps the mtime, so
    /// [`Store::changed_outside`] cannot rely on mtimes alone.
    refused: std::cell::Cell<bool>,
    /// Counts this store's own writes (the app syncs a few seconds after one).
    pub writes: u64,
}

fn read_cal(dir: &Path) -> Calendar {
    let id = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let meta: Value = fs::read_to_string(dir.join(".glasslet/calendar.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let name = meta
        .get("name")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            fs::read_to_string(dir.join("displayname"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| id.clone());
    let tint = meta
        .get("tint")
        .and_then(Value::as_str)
        .and_then(glasslet_shell::tint::canonical)
        .map(str::to_string)
        .or_else(|| {
            fs::read_to_string(dir.join("color"))
                .ok()
                .map(|c| tint_of_color(&c).to_string())
        })
        .unwrap_or_else(|| "azalea".into());
    let order = meta.get("order").and_then(Value::as_i64).unwrap_or(0);
    Calendar {
        id,
        name,
        tint,
        order,
        dir: dir.to_path_buf(),
    }
}

fn ics_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ics")) && p.is_file()
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

impl Store {
    /// Reads everything under `roots` (never writes).
    #[must_use]
    pub fn load(roots: Roots) -> Store {
        let mut s = Store {
            roots: Some(roots),
            ..Store::default()
        };
        s.read_all();
        s
    }

    /// The roots the store was opened with.
    ///
    /// # Panics
    ///
    /// When the store was opened without roots.
    pub fn roots(&self) -> &Roots {
        self.roots.as_ref().expect("store without roots")
    }

    fn read_all(&mut self) {
        self.refused.set(false);
        let roots = self.roots().clone();
        self.cals.clear();
        self.items.clear();
        self.trash.clear();
        self.conflicts.clear();
        self.problems.clear();
        self.stamps.clear();
        self.default_cal = fs::read_to_string(roots.day.join(".glasslet/day.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.get("default").and_then(Value::as_str).map(str::to_string));
        self.stamps
            .push((roots.day.clone(), glasslet_shell::paths::mtime(&roots.day)));
        let mut dirs: Vec<PathBuf> = fs::read_dir(&roots.day)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_dir()
                            && !p
                                .file_name()
                                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                    })
                    .collect()
            })
            .unwrap_or_default();
        dirs.sort();
        for dir in dirs {
            let cal = read_cal(&dir);
            self.stamps
                .push((dir.clone(), glasslet_shell::paths::mtime(&dir)));
            for f in ics_files(&dir) {
                self.read_file(&f, &cal.id, false);
            }
            self.cals.push(cal);
        }
        self.cals
            .sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name.cmp(&b.name)));
        // Trash: .glasslet/trash/<cal>/*.ics
        let tdir = roots.day.join(".glasslet/trash");
        if let Ok(rd) = fs::read_dir(&tdir) {
            for e in rd.flatten() {
                let cal = e.file_name().to_string_lossy().into_owned();
                for f in ics_files(&e.path()) {
                    self.read_file(&f, &cal, true);
                }
            }
        }
        self.find_conflicts();
    }

    fn read_file(&mut self, f: &Path, cal: &str, trash: bool) {
        let text = match fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => {
                self.problems.push((f.to_path_buf(), e.to_string()));
                return;
            }
        };
        match read(&text) {
            Ok(evs) if !evs.is_empty() => {
                let seen = Seen::of(&text, f);
                // A file holding several series is shown but never written.
                let shared_file = evs.len() > 1;
                for ev in evs {
                    let it = Item {
                        event: ev,
                        cal: cal.to_string(),
                        file: f.to_path_buf(),
                        seen,
                        shared_file,
                    };
                    if trash {
                        self.trash.push(it);
                    } else {
                        self.items.push(it);
                    }
                }
            }
            Ok(_) => self.problems.push((f.to_path_buf(), "no events".into())),
            Err(e) => self.problems.push((f.to_path_buf(), e)),
        }
    }

    /// Conflict copies and duplicate UIDs: keep the newer shown, list the rest.
    fn find_conflicts(&mut self) {
        // The same UID in two calendars is two events (Google gives an
        // invited event one iCalUID in every calendar it is in); only two
        // files in one calendar are a conflict.
        let mut by_uid: std::collections::BTreeMap<(String, String), Vec<usize>> =
            std::collections::BTreeMap::new();
        for (i, it) in self.items.iter().enumerate() {
            by_uid
                .entry((it.cal.clone(), it.event.uid.clone()))
                .or_default()
                .push(i);
        }
        let mut drop = Vec::new();
        for ((cal, uid), idx) in by_uid {
            let files: Vec<&Item> = idx.iter().map(|&i| &self.items[i]).collect();
            let distinct: std::collections::BTreeSet<&PathBuf> =
                files.iter().map(|i| &i.file).collect();
            if distinct.len() < 2 {
                continue;
            }
            // Newest: not a conflict-named file first, then SEQUENCE, then LAST-MODIFIED, then mtime.
            let best = *idx
                .iter()
                .max_by(|&&a, &&b| {
                    let (x, y) = (&self.items[a], &self.items[b]);
                    let plain = |i: &Item| {
                        !is_conflict_name(
                            &i.file
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default(),
                        )
                    };
                    (plain(x), x.event.seq, &x.event.modified, x.seen.mtime).cmp(&(
                        plain(y),
                        y.event.seq,
                        &y.event.modified,
                        y.seen.mtime,
                    ))
                })
                .unwrap_or(&idx[0]);
            let shown = self.items[best].file.clone();
            let others: Vec<PathBuf> = idx
                .iter()
                .filter(|&&i| i != best)
                .map(|&i| self.items[i].file.clone())
                .collect();
            drop.extend(idx.iter().filter(|&&i| i != best).copied());
            self.conflicts.push(Conflict {
                cal,
                uid,
                shown,
                others,
            });
        }
        // A conflict-named file with a UID of its own is still a conflict to look at.
        for it in &self.items {
            let name = it
                .file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if is_conflict_name(&name) && !self.is_conflict(&it.cal, &it.event.uid) {
                self.conflicts.push(Conflict {
                    cal: it.cal.clone(),
                    uid: it.event.uid.clone(),
                    shown: it.file.clone(),
                    others: vec![],
                });
            }
        }
        drop.sort_unstable();
        for i in drop.into_iter().rev() {
            self.items.remove(i);
        }
    }

    /// True when a calendar folder changed since the last read (1 s poll).
    pub fn changed_outside(&self) -> bool {
        let roots = self.roots();
        let mut now: Vec<(PathBuf, Option<SystemTime>)> =
            vec![(roots.day.clone(), glasslet_shell::paths::mtime(&roots.day))];
        now.extend(
            self.cals
                .iter()
                .map(|c| (c.dir.clone(), glasslet_shell::paths::mtime(&c.dir))),
        );
        self.refused.get()
            || now != self.stamps
            || self
                .items
                .iter()
                .any(|it| glasslet_shell::paths::mtime(&it.file) != it.seen.mtime)
    }

    /// Reads everything again.
    pub fn reload(&mut self) {
        self.read_all();
    }

    pub fn cal(&self, id: &str) -> Option<&Calendar> {
        self.cals.iter().find(|c| c.id == id)
    }

    /// A calendar by id, name, or the start of either (also 초성).
    pub fn find_cal(&self, q: &str) -> Option<&Calendar> {
        let ql = q.to_lowercase();
        self.cals
            .iter()
            .find(|c| c.id == q || c.name.to_lowercase() == ql)
            .or_else(|| {
                self.cals
                    .iter()
                    .find(|c| c.name.to_lowercase().starts_with(&ql) || c.id.starts_with(q))
            })
            .or_else(|| {
                self.cals
                    .iter()
                    .find(|c| glasslet_memo_core::search::find(&c.name, q).is_some())
            })
    }

    /// The calendar new events go to.
    pub fn default_cal(&self) -> Option<&Calendar> {
        self.default_cal
            .as_deref()
            .and_then(|d| self.cal(d))
            .or_else(|| self.cals.first())
    }

    /// Splits an event key (see [`key`]) into its calendar, when it names
    /// one, and the rest (`uid[@rid]`).
    pub fn split_key<'a>(&self, k: &'a str) -> (Option<&'a str>, &'a str) {
        match k.split_once('/') {
            Some((c, rest))
                if !rest.is_empty()
                    && (self.cal(c).is_some() || self.trash.iter().any(|t| t.cal == c)) =>
            {
                (Some(c), rest)
            }
            _ => (None, k),
        }
    }

    /// The key to show for `id` (`uid[@rid]`) of an event in `cal`: the
    /// bare id, or `<cal>/<id>` when the UID is in more than one calendar.
    pub fn key_for(&self, cal: &str, id: &str) -> String {
        let (uid, _) = glasslet_shell::id::split(id);
        if self
            .items
            .iter()
            .chain(self.trash.iter())
            .any(|i| i.event.uid == uid && i.cal != cal)
        {
            key(cal, id)
        } else {
            id.to_string()
        }
    }

    /// The key `k` (`[<cal>/]uid[@rid]`) for its event in `cal` (after a
    /// move): `<cal>/uid[@rid]`.
    pub fn in_cal(&self, k: &str, cal: &str) -> String {
        key(cal, self.split_key(k).1)
    }

    /// True when `uid` in `cal` has a conflict to look at.
    pub fn is_conflict(&self, cal: &str, uid: &str) -> bool {
        self.conflicts.iter().any(|c| c.cal == cal && c.uid == uid)
    }

    /// The items with exactly this UID (in `cal` when given), the default
    /// calendar's first, then in calendar order.
    fn exact(&self, cal: Option<&str>, uid: &str) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.items.len())
            .filter(|&i| {
                self.items[i].event.uid == uid && cal.is_none_or(|c| self.items[i].cal == c)
            })
            .collect();
        let rank = |c: &str| {
            (
                self.default_cal.as_deref() != Some(c),
                self.cals
                    .iter()
                    .position(|x| x.id == c)
                    .unwrap_or(usize::MAX),
            )
        };
        v.sort_by_key(|&i| rank(&self.items[i].cal));
        v
    }

    /// The event for a key (`[<cal>/]uid`). A UID in several calendars
    /// without a calendar gives one copy (the default calendar's first): they
    /// are the same event, for reading.
    pub fn item(&self, k: &str) -> Option<&Item> {
        let (cal, uid) = self.split_key(k);
        self.exact(cal, uid).first().map(|&i| &self.items[i])
    }

    /// The event for a key or the start of one (`[<cal>/]uid[@rid]`), for
    /// reading: like [`Store::item`], one copy of a UID in several calendars.
    ///
    /// # Errors
    ///
    /// `NotFound` for an unknown id, `Ambiguous` when several ids start with it.
    pub fn resolve(&self, id: &str) -> Result<(&Item, Option<String>), WriteError> {
        self.resolve_in(id, false)
    }

    /// [`Store::resolve`] for a change: a UID in several calendars needs its
    /// calendar (`<cal>/uid`), so a change never lands on the wrong copy.
    ///
    /// # Errors
    ///
    /// As `resolve`, and `Usage` when the id names a whole series without an occurrence.
    pub fn resolve_one(&self, id: &str) -> Result<(&Item, Option<String>), WriteError> {
        self.resolve_in(id, true)
    }

    fn resolve_in(&self, id: &str, strict: bool) -> Result<(&Item, Option<String>), WriteError> {
        let (cal, rest) = self.split_key(id);
        let (uid, rid) = glasslet_shell::id::split(rest);
        let rid = rid.map(str::to_string);
        let ex = self.exact(cal, uid);
        match ex.len() {
            0 => {}
            1 => return Ok((&self.items[ex[0]], rid)),
            _ if !strict => return Ok((&self.items[ex[0]], rid)),
            _ => {
                return Err(WriteError::Ambiguous(
                    ex.iter()
                        .map(|&i| key(&self.items[i].cal, &self.items[i].event.uid))
                        .collect(),
                ));
            }
        }
        let hits: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| cal.is_none_or(|c| i.cal == c))
            .filter(|i| i.event.uid.starts_with(uid) || i.event.orig_uid.as_deref() == Some(uid))
            .collect();
        match hits.len() {
            0 => Err(WriteError::NotFound(id.to_string())),
            1 => Ok((hits[0], rid)),
            _ => Err(WriteError::Ambiguous(
                hits.iter()
                    .map(|i| self.key_for(&i.cal, &i.event.uid))
                    .collect(),
            )),
        }
    }

    /// Occurrences overlapping `[from_ms, to_ms)`, sorted, with their calendar
    /// id; `hidden` calendars are left out.
    pub fn occurrences(
        &self,
        from_ms: i64,
        to_ms: i64,
        hidden: &[String],
    ) -> Vec<(Occurrence, String)> {
        let mut out: Vec<(Occurrence, String)> = self
            .items
            .iter()
            .filter(|it| !hidden.contains(&it.cal))
            .flat_map(|it| {
                expand::occurrences(&it.event, from_ms, to_ms)
                    .into_iter()
                    .map(move |o| (o, it.cal.clone()))
            })
            .collect();
        // By first day; within a day all-day first, then by time.
        out.sort_by(|a, b| {
            a.0.days()
                .0
                .cmp(&b.0.days().0)
                .then(b.0.all_day().cmp(&a.0.all_day()))
                .then(a.0.start_ms.cmp(&b.0.start_ms))
                .then_with(|| a.0.title.cmp(&b.0.title))
        });
        out
    }

    /// Items that link to `app/id` (CONTRACT §2: the other side's view).
    pub fn links_to(&self, app: &str, id: &str) -> Vec<String> {
        let want = format!("glasslet:{app}/{id}");
        let mut v: Vec<String> = self
            .items
            .iter()
            .filter(|it| {
                it.event
                    .links
                    .iter()
                    .any(|l| l == &want || l.starts_with(&format!("{want}@")))
            })
            .map(|it| it.event.uid.clone())
            .collect();
        // One event in two calendars links once.
        v.sort();
        v.dedup();
        v
    }

    // ------------------------------------------------------------ writes

    fn lock(&self) -> Result<DirLock, WriteError> {
        DirLock::try_acquire_for(&self.roots().state, LOCK_WAIT)?.ok_or(WriteError::Busy)
    }

    /// Writes `ev` to `file`, checking the file is still what was `seen`.
    fn put(
        &self,
        file: &Path,
        ev: &Event,
        seen: Option<Seen>,
        now: i64,
    ) -> Result<Seen, WriteError> {
        if let Some(seen) = seen {
            let cur = fs::read_to_string(file).map(|t| Seen::of(&t, file)).ok();
            if cur != Some(seen) {
                return Err(self.changed(ev.uid.clone()));
            }
        } else if file.exists() {
            return Err(self.changed(ev.uid.clone()));
        }
        if let Some(p) = file.parent() {
            fs::create_dir_all(p)?;
        }
        let text = write(ev, now);
        write_atomic(file, &text)?;
        Ok(Seen::of(&text, file))
    }

    /// After any write (inside the lock): empty old trash, then the reminders.
    fn after_write(&mut self, now: i64) {
        self.writes += 1;
        let cutoff = now - TRASH_DAYS * 86_400_000;
        let old: Vec<PathBuf> = self
            .trash
            .iter()
            .filter(|t| {
                t.event
                    .deleted
                    .as_deref()
                    .and_then(crate::time::parse_ics_wall)
                    .is_some_and(|(w, _)| crate::time::to_ms(w, &Zone::Utc) < cutoff)
            })
            .map(|t| t.file.clone())
            .collect();
        for f in &old {
            let _ = fs::remove_file(f);
        }
        self.trash.retain(|t| !old.contains(&t.file));
        // Calendars in the trash for 30 days go for good.
        if let Ok(rd) = fs::read_dir(self.roots().day.join(".glasslet/trash-cals")) {
            for e in rd.flatten() {
                let deleted = fs::read_to_string(e.path().join(".glasslet/calendar.json"))
                    .ok()
                    .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                    .and_then(|v| v.get("deleted").and_then(Value::as_i64));
                if deleted.is_some_and(|d| d < cutoff) {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
        }
        let _ = crate::reminders::sync_locked(self, now);
        self.refresh_stamps();
    }

    fn refresh_stamps(&mut self) {
        let roots = self.roots().clone();
        self.stamps = vec![(roots.day.clone(), glasslet_shell::paths::mtime(&roots.day))];
        self.stamps.extend(
            self.cals
                .iter()
                .map(|c| (c.dir.clone(), glasslet_shell::paths::mtime(&c.dir))),
        );
    }

    fn write_day_json(&self) -> io::Result<()> {
        let root = &self.roots().day;
        fs::create_dir_all(root.join(".glasslet"))?;
        let f = root.join(".glasslet/day.json");
        let mut o = fs::read_to_string(&f)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        o.insert("v".into(), json!(1));
        o.insert("default".into(), json!(self.default_cal));
        write_atomic(
            &f,
            &(serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"),
        )
    }

    /// Writes a calendar's name/tint (re-read inside the lock, unknown keys
    /// kept). khal's `color` is written only when the tint is set (§6).
    fn write_cal_meta(c: &Calendar, color: bool) -> io::Result<()> {
        fs::create_dir_all(c.dir.join(".glasslet"))?;
        let f = c.dir.join(".glasslet/calendar.json");
        let mut o = fs::read_to_string(&f)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        o.insert("v".into(), json!(1));
        o.insert("name".into(), json!(c.name));
        o.insert("tint".into(), json!(c.tint));
        o.insert("order".into(), json!(c.order));
        write_atomic(
            &f,
            &(serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"),
        )?;
        write_atomic(&c.dir.join("displayname"), &format!("{}\n", c.name))?;
        if color {
            write_atomic(
                &c.dir.join("color"),
                &format!("{}\n", color_of_tint(&c.tint)),
            )?;
        }
        Ok(())
    }

    /// Makes a calendar; returns its id (`cal-` + 8 id characters).
    ///
    /// # Errors
    ///
    /// `Busy` when the lock stays busy, `Io` when the calendar folder or its files cannot be written.
    pub fn cal_add(&mut self, name: &str, tint: &str) -> Result<String, WriteError> {
        let _l = self.lock()?;
        let tint = glasslet_shell::tint::canonical(tint)
            .unwrap_or("azalea")
            .to_string();
        // The id's tail is its random part (the head is the time).
        let mut id;
        loop {
            id = format!("cal-{}", glasslet_shell::id::new()[18..].to_lowercase());
            if !self.roots().day.join(&id).exists() && self.cal(&id).is_none() {
                break;
            }
        }
        let order = self.cals.iter().map(|c| c.order).max().map_or(0, |o| o + 1);
        let c = Calendar {
            id: id.clone(),
            name: name.trim().to_string(),
            tint,
            order,
            dir: self.roots().day.join(&id),
        };
        Self::write_cal_meta(&c, true)?;
        self.cals.push(c);
        if self.default_cal.is_none() {
            self.default_cal = Some(id.clone());
            self.write_day_json()?;
        }
        self.refresh_stamps();
        Ok(id)
    }

    /// First run: one calendar when there is none (DAY-DESIGN §3.7).
    ///
    /// # Errors
    ///
    /// `Busy` or `Io` when a calendar has to be created and cannot be.
    pub fn ensure_calendar(&mut self, name: &str) -> Result<String, WriteError> {
        if let Some(c) = self.default_cal() {
            return Ok(c.id.clone());
        }
        self.cal_add(name, "azalea")
    }

    /// Renames a calendar.
    ///
    /// # Errors
    ///
    /// `Busy` when the lock stays busy, `NotFound` for an unknown calendar, `Io` when its file cannot be written.
    pub fn cal_rename(&mut self, id: &str, name: &str) -> Result<(), WriteError> {
        let _l = self.lock()?;
        let c = self
            .cals
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| WriteError::NotFound(id.into()))?;
        c.name = name.trim().to_string();
        Self::write_cal_meta(c, false)?;
        self.refresh_stamps();
        Ok(())
    }

    /// Sets the tint of a calendar.
    ///
    /// # Errors
    ///
    /// `Usage` for an unknown tint, `NotFound` for an unknown calendar, `Busy` or `Io` as the write goes.
    pub fn cal_tint(&mut self, id: &str, tint: &str) -> Result<(), WriteError> {
        let _l = self.lock()?;
        let t = glasslet_shell::tint::canonical(tint)
            .ok_or_else(|| WriteError::Usage(format!("unknown tint {tint}")))?;
        let c = self
            .cals
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or_else(|| WriteError::NotFound(id.into()))?;
        c.tint = t.to_string();
        Self::write_cal_meta(c, true)?;
        self.refresh_stamps();
        Ok(())
    }

    /// Makes a calendar the default one.
    ///
    /// # Errors
    ///
    /// `NotFound` for an unknown calendar, `Busy` or `Io` as the write goes.
    pub fn set_default(&mut self, id: &str) -> Result<(), WriteError> {
        let _l = self.lock()?;
        if self.cal(id).is_none() {
            return Err(WriteError::NotFound(id.into()));
        }
        self.default_cal = Some(id.to_string());
        self.write_day_json()?;
        Ok(())
    }

    /// Moves a whole calendar folder to the trash.
    ///
    /// # Errors
    ///
    /// `NotFound` for an unknown calendar, `Busy` when the lock stays busy, `Io` when the folder cannot be moved to the trash.
    pub fn cal_remove(&mut self, id: &str, now: i64) -> Result<usize, WriteError> {
        let _l = self.lock()?;
        let c = self
            .cal(id)
            .cloned()
            .ok_or_else(|| WriteError::NotFound(id.into()))?;
        let n = self.items.iter().filter(|i| i.cal == id).count();
        let dest = self.roots().day.join(".glasslet/trash-cals").join(format!(
            "{}-{}",
            c.id,
            ics_wall(from_ms(now, &Zone::Utc), true)
        ));
        fs::create_dir_all(dest.parent().unwrap_or(&dest))?;
        fs::rename(&c.dir, &dest)?;
        // The time it went, so the trash empties it after 30 days.
        let f = dest.join(".glasslet/calendar.json");
        if let Some(mut o) = fs::read_to_string(&f)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| v.as_object().cloned())
        {
            o.insert("deleted".into(), json!(now));
            let _ = write_atomic(
                &f,
                &(serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"),
            );
        }
        self.cals.retain(|x| x.id != id);
        self.items.retain(|i| i.cal != id);
        if self.default_cal.as_deref() == Some(id) {
            self.default_cal = self.cals.first().map(|c| c.id.clone());
            self.write_day_json()?;
        }
        self.after_write(now);
        Ok(n)
    }

    /// Adds a new event to `cal`; returns its uid.
    ///
    /// # Errors
    ///
    /// `NotFound` for an unknown calendar, `Busy` when the lock stays busy, `Io` when the file cannot be written.
    pub fn create(&mut self, cal: &str, mut ev: Event, now: i64) -> Result<String, WriteError> {
        let _l = self.lock()?;
        let c = self
            .cal(cal)
            .cloned()
            .ok_or_else(|| WriteError::NotFound(cal.into()))?;
        if ev.uid.is_empty() {
            ev.uid = glasslet_shell::id::new_at(now);
        }
        ev.modified = ics_wall(from_ms(now, &Zone::Utc), true);
        let mut file = c.dir.join(format!("{}.ics", safe_file_name(&ev.uid)));
        let mut n = 1;
        while file.exists() {
            file = c.dir.join(format!("{}-{n}.ics", safe_file_name(&ev.uid)));
            n += 1;
        }
        let seen = self.put(&file, &ev, None, now)?;
        let uid = ev.uid.clone();
        self.items.push(Item {
            event: ev,
            cal: c.id,
            file,
            seen,
            shared_file: false,
        });
        self.after_write(now);
        Ok(uid)
    }

    /// The item a key names, for a change: exactly one copy.
    fn index(&self, k: &str) -> Result<usize, WriteError> {
        let (cal, uid) = self.split_key(k);
        let ex = self.exact(cal, uid);
        let i = match ex.as_slice() {
            [] => return Err(WriteError::NotFound(k.into())),
            [i] => *i,
            _ => {
                return Err(WriteError::Ambiguous(
                    ex.iter().map(|&i| key(&self.items[i].cal, uid)).collect(),
                ));
            }
        };
        if self.items[i].shared_file {
            return Err(WriteError::Usage("this event is in a file with other events (an exported calendar); import it to change it".into()));
        }
        Ok(i)
    }

    /// The trashed event a key names (`[<cal>/]uid` or its start).
    fn trash_index(&self, k: &str) -> Result<usize, WriteError> {
        let (cal, uid) = self.split_key(k);
        let here = |i: &usize| cal.is_none_or(|c| self.trash[*i].cal == c);
        let mut hits: Vec<usize> = (0..self.trash.len())
            .filter(|i| here(i) && self.trash[*i].event.uid == uid)
            .collect();
        // Copies in one calendar's trash (deleted twice): the first, as before.
        if hits.iter().all(|&i| {
            hits.first()
                .is_some_and(|&f| self.trash[f].cal == self.trash[i].cal)
        }) {
            hits.truncate(1);
        }
        if hits.is_empty() {
            hits = (0..self.trash.len())
                .filter(|i| here(i) && self.trash[*i].event.uid.starts_with(uid))
                .collect();
        }
        match hits.as_slice() {
            [] => Err(WriteError::NotFound(k.into())),
            [i] => Ok(*i),
            _ => Err(WriteError::Ambiguous(
                hits.iter()
                    .map(|&i| key(&self.trash[i].cal, &self.trash[i].event.uid))
                    .collect(),
            )),
        }
    }

    /// The error for a file changed outside since it was read; remembers it
    /// for [`Store::changed_outside`].
    fn changed(&self, uid: impl Into<String>) -> WriteError {
        self.refused.set(true);
        WriteError::Changed(uid.into())
    }

    /// What the store last read or wrote of an event's file (callers keep it
    /// to notice a change made outside after a reload, §10.1).
    pub fn seen_of(&self, uid: &str) -> Option<Seen> {
        self.item(uid).map(|i| i.seen)
    }

    /// The caller's view still matches by content (size and hash; a file
    /// written again with the same text, as undo does, is the same).
    fn check_expect(&self, uid: &str, expect: Option<Seen>) -> Result<(), WriteError> {
        match (expect, self.seen_of(uid)) {
            (Some(e), Some(cur)) if (e.size, e.hash) != (cur.size, cur.hash) => {
                Err(WriteError::Changed(self.split_key(uid).1.into()))
            }
            _ => Ok(()),
        }
    }

    /// Changes the whole series with `f` (SEQUENCE and LAST-MODIFIED go up).
    ///
    /// # Errors
    ///
    /// As `modify_expect` without a check of the file's state.
    pub fn modify(
        &mut self,
        uid: &str,
        now: i64,
        f: impl FnOnce(&mut Event),
    ) -> Result<(), WriteError> {
        self.modify_expect(uid, None, now, f)
    }

    /// [`Store::modify`] that also refuses when the file is no longer what
    /// the caller saw (`expect`), even after a reload.
    ///
    /// # Errors
    ///
    /// `Busy` when the lock stays busy, `Changed` when the file changed since it was read, `NotFound` for an unknown uid, `Io` on write errors.
    pub fn modify_expect(
        &mut self,
        uid: &str,
        expect: Option<Seen>,
        now: i64,
        f: impl FnOnce(&mut Event),
    ) -> Result<(), WriteError> {
        let _l = self.lock()?;
        self.check_expect(uid, expect)?;
        let i = self.index(uid)?;
        let mut ev = self.items[i].event.clone();
        f(&mut ev);
        ev.touch(now);
        let seen = self.put(
            &self.items[i].file.clone(),
            &ev,
            Some(self.items[i].seen),
            now,
        )?;
        self.items[i].event = ev;
        self.items[i].seen = seen;
        self.after_write(now);
        Ok(())
    }

    /// Applies `ch` to the event or occurrence `id` (`uid[@rid]`) with
    /// `scope`. Returns the id to show afterwards.
    ///
    /// # Errors
    ///
    /// As `edit_expect` without a check of the file's state.
    pub fn edit(
        &mut self,
        id: &str,
        scope: Scope,
        ch: &Change,
        now: i64,
    ) -> Result<String, WriteError> {
        self.edit_expect(id, scope, ch, None, now)
    }

    /// [`Store::edit`] refusing when the event changed since `expect`.
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` for the id, `ReadOnly` when the series has rule parts this core cannot rewrite, `Usage` for a change that does not fit the scope, plus the errors of `modify_expect`.
    pub fn edit_expect(
        &mut self,
        id: &str,
        scope: Scope,
        ch: &Change,
        expect: Option<Seen>,
        now: i64,
    ) -> Result<String, WriteError> {
        let (it, rid) = self.resolve_one(id)?;
        let uid = it.event.uid.clone();
        let k = key(&it.cal, &uid);
        let ev = it.event.clone();
        // The id to show keeps the calendar when the caller gave one.
        let qualified = self.split_key(id).0.is_some();
        let shown = |s: String| if qualified { key(&it.cal, &s) } else { s };
        // "All" from an opened occurrence: its move applies to the series'
        // start as the same shift (§16), not as the series' new first date.
        let mut ch = ch.clone();
        if let (Some(r), Scope::All, Some(ns)) = (&rid, scope, ch.start)
            && let Some(o) = expand::find(&ev, r)
        {
            ch.start = Some(shift_like(ev.start, o.start, ns));
            ch.end = ch.end.map(|ne| shift_like(ev.end, o.end, ne));
        }
        let ch = &ch;
        match (rid, scope) {
            (Some(rid), Scope::This) if ev.recurring() => {
                if !ch.occurrence_only() {
                    return Err(WriteError::Usage("repeat, reminders, tags and links belong to the whole series (--scope all)".into()));
                }
                let occ =
                    expand::find(&ev, &rid).ok_or_else(|| WriteError::NotFound(id.to_string()))?;
                let rid_m =
                    Moment::parse_rid(&rid).ok_or_else(|| WriteError::NotFound(id.into()))?;
                let shown = shown(format!("{uid}@{rid}"));
                self.modify_expect(&k, expect, now, |e| {
                    let pos = e.overrides.iter().position(|o| o.rid == rid_m);
                    let mut o = pos.map(|p| e.overrides[p].clone()).unwrap_or(Override {
                        rid: rid_m,
                        start: occ.start,
                        end: occ.end,
                        title: occ.title.clone(),
                        location: occ.location.clone(),
                        note: e.note.clone(),
                        cancelled: false,
                        extra: Vec::new(),
                    });
                    apply_occ(&mut o, ch);
                    match pos {
                        Some(p) => e.overrides[p] = o,
                        None => e.overrides.push(o),
                    }
                })?;
                Ok(shown)
            }
            (_, Scope::Following) => Err(WriteError::Usage(
                "\"this and following\" comes in a later version (1.5)".into(),
            )),
            _ => {
                if ev.read_only() && (ch.start.is_some() || ch.end.is_some() || ch.rule.is_some()) {
                    return Err(WriteError::ReadOnly);
                }
                let shown = shown(uid);
                self.modify_expect(&k, expect, now, |e| apply_all(e, ch))?;
                Ok(shown)
            }
        }
    }

    /// Removes an occurrence (EXDATE) or the whole event (to the trash).
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` for the id, `Usage` for a scope that does not fit, `ReadOnly` for a series this core cannot rewrite, plus the errors of the write.
    pub fn remove(&mut self, id: &str, scope: Scope, now: i64) -> Result<(), WriteError> {
        let (it, rid) = self.resolve_one(id)?;
        let k = key(&it.cal, &it.event.uid);
        let recurring = it.event.recurring();
        match (rid, scope) {
            (Some(rid), Scope::This) if recurring => {
                let m = Moment::parse_rid(&rid).ok_or_else(|| WriteError::NotFound(id.into()))?;
                self.modify(&k, now, |e| {
                    e.overrides.retain(|o| o.rid != m);
                    if !e.exdates.contains(&m) {
                        e.exdates.push(m);
                    }
                })
            }
            (_, Scope::Following) => Err(WriteError::Usage(
                "\"this and following\" comes in a later version (1.5)".into(),
            )),
            _ => self.trash_event(&k, now),
        }
    }

    fn trash_event(&mut self, uid: &str, now: i64) -> Result<(), WriteError> {
        let _l = self.lock()?;
        let i = self.index(uid)?;
        let it = self.items[i].clone();
        let cur = fs::read_to_string(&it.file)
            .map(|t| Seen::of(&t, &it.file))
            .ok();
        if cur != Some(it.seen) {
            return Err(self.changed(uid));
        }
        let mut ev = it.event.clone();
        ev.deleted = Some(ics_wall(from_ms(now, &Zone::Utc), true));
        let dest = free_name(
            &self.roots().day.join(".glasslet/trash").join(&it.cal),
            &it.file,
        );
        let seen = self.put(&dest, &ev, None, now)?;
        fs::remove_file(&it.file)?;
        self.items.remove(i);
        self.trash.push(Item {
            event: ev,
            cal: it.cal,
            file: dest,
            seen,
            shared_file: false,
        });
        self.after_write(now);
        Ok(())
    }

    /// Brings an event back from the trash.
    ///
    /// # Errors
    ///
    /// `NotFound` when the item or its calendar is gone, `Changed` when the trash file changed, `Usage` when the event cannot be put back, `Busy` or `Io` as the write goes.
    pub fn restore(&mut self, k: &str, now: i64) -> Result<(), WriteError> {
        let _l = self.lock()?;
        let i = self.trash_index(k)?;
        let it = self.trash[i].clone();
        if fs::read_to_string(&it.file)
            .map(|t| Seen::of(&t, &it.file))
            .ok()
            != Some(it.seen)
        {
            return Err(self.changed(it.event.uid.clone()));
        }
        let cal_dir = self
            .cal(&it.cal)
            .map(|c| c.dir.clone())
            .or_else(|| self.default_cal().map(|c| c.dir.clone()))
            .ok_or_else(|| WriteError::NotFound(it.cal.clone()))?;
        let cal_id = cal_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if self
            .items
            .iter()
            .any(|x| x.cal == cal_id && x.event.uid == it.event.uid)
        {
            return Err(WriteError::Usage(
                "this event is already in that calendar".into(),
            ));
        }
        let mut ev = it.event.clone();
        ev.deleted = None;
        let dest = free_name(&cal_dir, &it.file);
        let seen = self.put(&dest, &ev, None, now)?;
        let _ = fs::remove_file(&it.file);
        self.trash.remove(i);
        self.items.push(Item {
            event: ev,
            cal: cal_id,
            file: dest,
            seen,
            shared_file: false,
        });
        self.after_write(now);
        Ok(())
    }

    /// Deletes for good (from the items or the trash).
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` for the id, `Changed` when the file changed since it was read, `Busy` or `Io` as the delete goes.
    pub fn purge(&mut self, k: &str, now: i64) -> Result<(), WriteError> {
        let _l = self.lock()?;
        // The trash first (an id or its start), then the events.
        let (list_trash, i) = match self.trash_index(k) {
            Ok(i) => (true, i),
            Err(WriteError::NotFound(_)) => {
                let (it, _) = self.resolve_one(k)?;
                (false, self.index(&key(&it.cal, &it.event.uid))?)
            }
            Err(e) => return Err(e),
        };
        let it = if list_trash {
            &self.trash[i]
        } else {
            &self.items[i]
        };
        if fs::read_to_string(&it.file)
            .map(|t| Seen::of(&t, &it.file))
            .ok()
            != Some(it.seen)
        {
            return Err(self.changed(k));
        }
        fs::remove_file(&it.file)?;
        if list_trash {
            self.trash.remove(i);
        } else {
            self.items.remove(i);
        }
        self.after_write(now);
        Ok(())
    }

    /// Moves an event to another calendar: its file moves, the text as it is,
    /// so a sync sees a move and not a change.
    ///
    /// # Errors
    ///
    /// `NotFound` for an unknown event or calendar, `Usage` when it cannot move, `Changed` when the file changed, `Busy` or `Io` as the write goes.
    pub fn move_to_cal(&mut self, uid: &str, cal: &str, now: i64) -> Result<(), WriteError> {
        let _l = self.lock()?;
        let i = self.index(uid)?;
        let dir = self
            .cal(cal)
            .map(|c| c.dir.clone())
            .ok_or_else(|| WriteError::NotFound(cal.into()))?;
        let it = self.items[i].clone();
        if it.cal == cal {
            return Ok(());
        }
        if self
            .items
            .iter()
            .any(|x| x.cal == cal && x.event.uid == it.event.uid)
        {
            return Err(WriteError::Usage(
                "this event is already in that calendar".into(),
            ));
        }
        let Some(text) = fs::read_to_string(&it.file)
            .ok()
            .filter(|t| Seen::of(t, &it.file) == it.seen)
        else {
            return Err(self.changed(uid));
        };
        fs::create_dir_all(&dir)?;
        let dest = free_name(&dir, &it.file);
        write_atomic(&dest, &text)?;
        let seen = Seen::of(&text, &dest);
        fs::remove_file(&it.file)?;
        self.items[i] = Item {
            event: it.event,
            cal: cal.to_string(),
            file: dest,
            seen,
            shared_file: false,
        };
        self.after_write(now);
        Ok(())
    }

    /// Keeps one file of a conflict; the others go to the trash (marked with
    /// their deletion time, so they are emptied after 30 days like any other).
    /// A lone conflict-named file is renamed to a normal name.
    ///
    /// # Errors
    ///
    /// `NotFound` for an unknown conflict, `Io` when a file cannot be read, moved or written, `Busy` when the lock stays busy.
    pub fn keep_conflict(&mut self, keep: &Path, now: i64) -> Result<(), WriteError> {
        let _l = self.lock()?;
        let c = self
            .conflicts
            .iter()
            .find(|c| c.shown == keep || c.others.iter().any(|o| o == keep))
            .cloned()
            .ok_or_else(|| WriteError::NotFound(keep.display().to_string()))?;
        let all: Vec<PathBuf> = std::iter::once(c.shown.clone())
            .chain(c.others.clone())
            .collect();
        let stamp = ics_wall(from_ms(now, &Zone::Utc), true);
        for f in all.iter().filter(|f| *f != keep) {
            let cal = f
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = fs::read_to_string(f)?;
            let evs = read(&text).map_err(WriteError::Io)?;
            if evs.len() == 1 {
                let mut ev = evs.into_iter().next().unwrap_or_else(|| {
                    Event::new(
                        "",
                        "",
                        Moment::Day(Date {
                            y: 1970,
                            m: 1,
                            d: 1,
                        }),
                        Moment::Day(Date {
                            y: 1970,
                            m: 1,
                            d: 2,
                        }),
                        Zone::Floating,
                    )
                });
                ev.deleted = Some(stamp.clone());
                let dest = free_name(&self.roots().day.join(".glasslet/trash").join(&cal), f);
                if let Some(p) = dest.parent() {
                    fs::create_dir_all(p)?;
                }
                write_atomic(&dest, &write(&ev, now))?;
            } else {
                // Not one series: kept as it is, out of the way.
                let dir = self.roots().day.join(".glasslet/conflicts-kept");
                fs::create_dir_all(&dir)?;
                fs::rename(f, free_name(&dir, f))?;
                continue;
            }
            fs::remove_file(f)?;
        }
        // A lone conflict-named file becomes the event's normal file.
        let name = keep
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_conflict_name(&name)
            && let Some(dir) = keep.parent()
        {
            let dest = free_name(dir, &dir.join(format!("{}.ics", safe_file_name(&c.uid))));
            fs::rename(keep, dest)?;
        }
        self.read_all();
        self.after_write(now);
        Ok(())
    }

    /// Writes an event's iCalendar text exactly as given (a synced server's
    /// copy: lines Day does not know stay as they are). Replaces the event
    /// with that UID in `cal`, or adds it there (the same UID in another
    /// calendar is another event and stays as it is). Returns the UID.
    ///
    /// # Errors
    ///
    /// `Usage` unless the text holds exactly one event, `NotFound` for an unknown calendar, `Changed` when the file changed, `Busy` or `Io` as the write goes.
    pub fn write_raw(&mut self, cal: &str, text: &str, now: i64) -> Result<String, WriteError> {
        let evs = read(text).map_err(WriteError::Usage)?;
        let uid = match evs.as_slice() {
            [e] => e.uid.clone(),
            [] => return Err(WriteError::Usage("no event in the text".into())),
            _ => return Err(WriteError::Usage("more than one event in the text".into())),
        };
        let ev = evs.into_iter().next().unwrap_or_else(|| {
            Event::new(
                "",
                "",
                Moment::Day(Date {
                    y: 1970,
                    m: 1,
                    d: 1,
                }),
                Moment::Day(Date {
                    y: 1970,
                    m: 1,
                    d: 2,
                }),
                Zone::Floating,
            )
        });
        let _l = self.lock()?;
        let dir = self
            .cal(cal)
            .map(|c| c.dir.clone())
            .ok_or_else(|| WriteError::NotFound(cal.into()))?;
        if let Some(i) = self
            .items
            .iter()
            .position(|i| i.event.uid == uid && i.cal == cal)
        {
            let it = self.items[i].clone();
            if it.shared_file {
                return Err(WriteError::Usage(
                    "this event is in a file with other events".into(),
                ));
            }
            if fs::read_to_string(&it.file)
                .map(|t| Seen::of(&t, &it.file))
                .ok()
                != Some(it.seen)
            {
                return Err(self.changed(uid));
            }
            write_atomic(&it.file, text)?;
            self.items[i].event = ev;
            self.items[i].seen = Seen::of(text, &it.file);
        } else {
            fs::create_dir_all(&dir)?;
            let file = free_name(&dir, &dir.join(format!("{}.ics", safe_file_name(&uid))));
            write_atomic(&file, text)?;
            let seen = Seen::of(text, &file);
            self.items.push(Item {
                event: ev,
                cal: cal.to_string(),
                file,
                seen,
                shared_file: false,
            });
        }
        self.after_write(now);
        Ok(uid)
    }

    /// Sync, both sides changed: keeps `local` (the text the caller read) as
    /// a conflict copy beside the event and puts the server's `text` in its
    /// place, in one locked step. `Changed` when the file is no longer `local`
    /// (an edit here meanwhile is never overwritten).
    ///
    /// # Errors
    ///
    /// `Usage` unless the text holds exactly one event, `NotFound` for an unknown uid, `Changed` when the file changed, `Busy` or `Io` as the write goes.
    pub fn replace_keeping(
        &mut self,
        cal: &str,
        text: &str,
        local: &str,
        now: i64,
    ) -> Result<String, WriteError> {
        let evs = read(text).map_err(WriteError::Usage)?;
        let uid = match evs.as_slice() {
            [e] => e.uid.clone(),
            _ => return Err(WriteError::Usage("not one event in the text".into())),
        };
        {
            let _l = self.lock()?;
            let it = self
                .items
                .iter()
                .find(|i| i.event.uid == uid && i.cal == cal)
                .cloned()
                .ok_or_else(|| WriteError::NotFound(uid.clone()))?;
            if it.shared_file {
                return Err(WriteError::Usage(
                    "this event is in a file with other events".into(),
                ));
            }
            if fs::read_to_string(&it.file).ok().as_deref() != Some(local) {
                return Err(self.changed(uid));
            }
            let dir = it.file.parent().map(Path::to_path_buf).unwrap_or_default();
            let stamp = ics_wall(from_ms(now, &Zone::Utc), true);
            let copy = free_name(
                &dir,
                &dir.join(format!(
                    "{}.sync-conflict-{stamp}.ics",
                    safe_file_name(&uid)
                )),
            );
            write_atomic(&copy, local)?;
            write_atomic(&it.file, text)?;
        }
        self.read_all();
        self.after_write(now);
        Ok(uid)
    }

    /// Keeps a text beside its event as a conflict copy (sync: both sides
    /// changed; §14.6 shows it and "keep this one" chooses).
    ///
    /// # Errors
    ///
    /// `NotFound` for an unknown event, `Busy` when the lock stays busy, `Io` when the copy cannot be written.
    pub fn write_conflict_copy(&mut self, k: &str, text: &str, now: i64) -> Result<(), WriteError> {
        let lock = self.lock()?;
        let it = self.items[self.index(k)?].clone();
        let uid = it.event.uid.as_str();
        let dir = it.file.parent().map(Path::to_path_buf).unwrap_or_default();
        let stamp = ics_wall(from_ms(now, &Zone::Utc), true);
        let f = free_name(
            &dir,
            &dir.join(format!("{}.sync-conflict-{stamp}.ics", safe_file_name(uid))),
        );
        write_atomic(&f, text)?;
        drop(lock);
        self.read_all();
        Ok(())
    }

    /// The file's text (for undo).
    pub fn text_of(&self, uid: &str) -> Option<String> {
        self.item(uid)
            .and_then(|i| fs::read_to_string(&i.file).ok())
    }

    /// Puts back an earlier text of an event's file (undo), only when the
    /// file is still what this store last wrote.
    ///
    /// # Errors
    ///
    /// `Changed` when the file changed since it was read, `NotFound` for an unknown uid, `Io` when the text is not one event or cannot be written, `Busy` when the lock stays busy.
    pub fn put_back(
        &mut self,
        uid: &str,
        text: &str,
        expect: Option<Seen>,
        now: i64,
    ) -> Result<(), WriteError> {
        let _l = self.lock()?;
        self.check_expect(uid, expect)?;
        let i = self.index(uid)?;
        let it = self.items[i].clone();
        let cur = fs::read_to_string(&it.file)
            .map(|t| Seen::of(&t, &it.file))
            .ok();
        if cur != Some(it.seen) {
            return Err(self.changed(uid));
        }
        let ev = read(text)
            .map_err(WriteError::Io)?
            .into_iter()
            .next()
            .ok_or_else(|| WriteError::Io("empty".into()))?;
        write_atomic(&it.file, text)?;
        self.items[i].event = ev;
        self.items[i].seen = Seen::of(text, &it.file);
        self.after_write(now);
        Ok(())
    }
}

/// The whole series takes the change (DAY-DESIGN §16 "모든 회차").
fn apply_all(e: &mut Event, ch: &Change) {
    // Changed occurrences follow a field they did not change on their own.
    for o in &mut e.overrides {
        if let Some(t) = &ch.title
            && o.title == e.title
        {
            o.title.clone_from(t);
        }
        if let Some(x) = &ch.location
            && o.location == e.location
        {
            o.location.clone_from(x);
        }
        if let Some(x) = &ch.note
            && o.note == e.note
        {
            o.note.clone_from(x);
        }
    }
    if let Some(t) = &ch.title {
        e.title.clone_from(t);
    }
    if let Some(z) = &ch.zone {
        e.zone = z.clone();
    }
    let old_start = e.start;
    if let Some(s) = ch.start {
        let len = e.length_secs();
        e.start = s;
        e.end = ch.end.unwrap_or(match s {
            Moment::Day(d) => Moment::Day(d.add_days((len / 86_400).max(1))),
            Moment::At(w) => Moment::At(w.add_secs(len.max(0))),
        });
        shift_series(e, old_start, s);
    } else if let Some(en) = ch.end {
        e.end = en;
    }
    if let Some(r) = &ch.rule {
        e.rule.clone_from(r);
        e.rule_raw = None;
    }
    if let Some(l) = &ch.lunar {
        e.lunar.clone_from(l);
        if e.lunar.is_some() {
            e.rule = None;
            e.rdates.clear();
        }
    }
    if let Some(x) = &ch.location {
        e.location.clone_from(x);
    }
    if let Some(x) = &ch.note {
        e.note.clone_from(x);
    }
    if let Some(x) = &ch.reminders {
        e.reminders.clone_from(x);
    }
    if let Some(x) = &ch.tags {
        e.tags.clone_from(x);
    }
    if let Some(x) = &ch.links {
        e.links.clone_from(x);
    }
    // An end not after the start: keep a sane length.
    match (e.start, e.end) {
        (Moment::Day(a), Moment::Day(b)) if b <= a => e.end = Moment::Day(a.add_days(1)),
        (Moment::At(a), Moment::At(b)) if b < a => e.end = Moment::At(a.add_secs(3600)),
        (Moment::Day(a), Moment::At(_)) => e.end = Moment::Day(a.add_days(1)),
        (Moment::At(a), Moment::Day(_)) => e.end = Moment::At(a.add_secs(3600)),
        _ => {}
    }
}

/// When a series' start moves, its exceptions and weekday rule move with it
/// (DAY-DESIGN §16).
fn shift_series(e: &mut Event, old: Moment, new: Moment) {
    let days = new.date().days() - old.date().days();
    let mv = |m: Moment| -> Moment {
        match (m, new) {
            (Moment::Day(d), Moment::Day(_)) => Moment::Day(d.add_days(days)),
            (Moment::At(w), Moment::At(n)) => Moment::At(Wall {
                date: w.date.add_days(days),
                h: n.h,
                m: n.m,
                s: n.s,
            }),
            (Moment::Day(d), Moment::At(n)) => Moment::At(Wall {
                date: d.add_days(days),
                ..n
            }),
            (Moment::At(w), Moment::Day(_)) => Moment::Day(w.date.add_days(days)),
        }
    };
    e.exdates = e.exdates.iter().map(|m| mv(*m)).collect();
    for o in &mut e.overrides {
        o.rid = mv(o.rid);
    }
    e.rdates = e.rdates.iter().map(|m| mv(*m)).collect();
    if days != 0
        && let Some(r) = &mut e.rule
    {
        let k = to_int::<u8>(days.rem_euclid(7));
        if !r.by_day.is_empty() && r.by_day.iter().all(|(n, _)| *n == 0) {
            r.by_day = r.by_day.iter().map(|(n, wd)| (*n, (wd + k) % 7)).collect();
            r.by_day.sort_by_key(|x| x.1);
        }
        // A single day of the month (or of the year) follows the start.
        if r.by_month_day.len() == 1 && r.by_month_day[0] == to_int::<i8>(old.date().d) {
            r.by_month_day = vec![to_int::<i8>(new.date().d)];
        }
        if r.freq == glasslet_cal_core::rule::Freq::Yearly
            && r.by_month.len() == 1
            && r.by_month[0] == old.date().m
        {
            r.by_month = vec![new.date().m];
        }
    }
}

fn apply_occ(o: &mut Override, ch: &Change) {
    if let Some(t) = &ch.title {
        o.title.clone_from(t);
    }
    if let Some(s) = ch.start {
        let len = match (o.start, o.end) {
            (Moment::At(a), Moment::At(b)) => b.secs() - a.secs(),
            (Moment::Day(a), Moment::Day(b)) => (b.days() - a.days()) * 86_400,
            _ => 3600,
        };
        o.start = s;
        o.end = ch.end.unwrap_or(match s {
            Moment::Day(d) => Moment::Day(d.add_days((len / 86_400).max(1))),
            Moment::At(w) => Moment::At(w.add_secs(len.max(0))),
        });
    } else if let Some(en) = ch.end {
        o.end = en;
    }
    if let Some(x) = &ch.location {
        o.location.clone_from(x);
    }
    if let Some(x) = &ch.note {
        o.note.clone_from(x);
    }
}

/// The series' `base` moved by what `occ_old` → `occ_new` moved (wall time;
/// a change between all-day and timed takes the new form on the base date).
fn shift_like(base: Moment, occ_old: Moment, occ_new: Moment) -> Moment {
    match (base, occ_old, occ_new) {
        (Moment::At(b), Moment::At(o), Moment::At(n)) => {
            Moment::At(b.add_secs(n.secs() - o.secs()))
        }
        (Moment::Day(b), Moment::Day(o), Moment::Day(n)) => {
            Moment::Day(b.add_days(n.days() - o.days()))
        }
        (b, o, Moment::At(n)) => Moment::At(Wall {
            date: b.date().add_days(n.date.days() - o.date().days()),
            ..n
        }),
        (b, o, Moment::Day(n)) => Moment::Day(b.date().add_days(n.days() - o.date().days())),
    }
}

/// `dir/<name of file>`, or with `-1`, `-2` … when that name is taken.
fn free_name(dir: &Path, file: &Path) -> PathBuf {
    let stem = file
        .file_stem()
        .map_or_else(|| "event".into(), |s| s.to_string_lossy().into_owned());
    let mut p = dir.join(format!("{stem}.ics"));
    let mut n = 1;
    while p.exists() {
        p = dir.join(format!("{stem}-{n}.ics"));
        n += 1;
    }
    p
}

/// A day's end for inclusive human input → exclusive storage (CONTRACT §10.4).
#[must_use]
pub fn end_from_inclusive(last_day: Date) -> Moment {
    Moment::Day(last_day.add_days(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::to_ms;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    fn tmp() -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("glasslet-day-test-{}", glasslet_shell::id::new()));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn seoul() -> Zone {
        Zone::Named("Asia/Seoul".into())
    }

    fn timed(title: &str, day: &str, h: u8) -> Event {
        Event::new(
            "",
            title,
            Moment::At(Wall::new(d(day), h, 0)),
            Moment::At(Wall::new(d(day), h + 1, 0)),
            seoul(),
        )
    }

    const NOW: i64 = 1_796_000_000_000; // 2026-11-30

    /// One UID in two calendars is two events (Google's invitations); two
    /// files with one UID in one calendar are still a conflict.
    #[test]
    fn same_uid_in_two_calendars() {
        let base = tmp();
        let mut s = Store::load(Roots::under(&base));
        let a = s.cal_add("A", "azalea").unwrap();
        let b = s.cal_add("B", "ocean").unwrap();
        let mut ev = timed("파티", "2026-12-03", 15);
        ev.uid = "x@google.com".into();
        s.create(&a, ev.clone(), NOW).unwrap();
        s.create(&b, ev.clone(), NOW).unwrap();
        let mut s = Store::load(Roots::under(&base));
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.conflicts.len(), 0);
        assert_eq!(s.occurrences(NOW, NOW + 30 * 86_400_000, &[]).len(), 2);
        assert_eq!(s.key_for(&a, "x@google.com"), key(&a, "x@google.com"));
        // A change needs the calendar; reading takes either copy.
        let ch = Change {
            title: Some("B만".into()),
            ..Change::default()
        };
        assert!(matches!(
            s.edit("x@google.com", Scope::All, &ch, NOW),
            Err(WriteError::Ambiguous(_))
        ));
        assert!(s.item("x@google.com").is_some());
        let kb = key(&b, "x@google.com");
        assert_eq!(s.edit(&kb, Scope::All, &ch, NOW).unwrap(), kb);
        assert_eq!(
            s.item(&key(&a, "x@google.com")).unwrap().event.title,
            "파티"
        );
        assert_eq!(s.item(&kb).unwrap().event.title, "B만");
        // Into a calendar that holds the UID: refused.
        assert!(matches!(
            s.move_to_cal(&kb, &a, NOW),
            Err(WriteError::Usage(_))
        ));
        // To the trash and back, one copy only.
        s.remove(&kb, Scope::All, NOW).unwrap();
        assert!(s.item(&key(&a, "x@google.com")).is_some());
        assert!(s.item(&kb).is_none());
        s.restore(&kb, NOW).unwrap();
        assert_eq!(s.item(&kb).unwrap().event.title, "B만");
        // A second file with the UID in A is a conflict in A only.
        fs::write(
            s.cal(&a).unwrap().dir.join("copy.ics"),
            fs::read_to_string(&s.item(&key(&a, "x@google.com")).unwrap().file).unwrap(),
        )
        .unwrap();
        let s = Store::load(Roots::under(&base));
        assert_eq!(s.conflicts.len(), 1);
        assert!(s.is_conflict(&a, "x@google.com") && !s.is_conflict(&b, "x@google.com"));
        assert_eq!(s.items.len(), 2);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn create_read_edit_trash_restore() {
        let base = tmp();
        let mut s = Store::load(Roots::under(&base));
        assert_eq!(s.cals.len(), 0);
        let cal = s.ensure_calendar("내 일정").unwrap();
        let uid = s
            .create(&cal, timed("회의", "2026-12-03", 15), NOW)
            .unwrap();
        // Another store sees it.
        let s2 = Store::load(Roots::under(&base));
        assert_eq!(s2.items.len(), 1);
        assert_eq!(s2.cals[0].name, "내 일정");
        assert_eq!(s2.cals[0].tint, "azalea");
        s.edit(
            &uid,
            Scope::All,
            &Change {
                title: Some("팀 회의".into()),
                ..Change::default()
            },
            NOW + 1,
        )
        .unwrap();
        assert_eq!(s.item(&uid).unwrap().event.seq, 1);
        s.remove(&uid, Scope::All, NOW + 2).unwrap();
        assert_eq!(s.items.len(), 0);
        assert_eq!(s.trash.len(), 1);
        let s3 = Store::load(Roots::under(&base));
        assert_eq!(s3.trash.len(), 1);
        assert!(s3.trash[0].event.deleted.is_some());
        s.restore(&uid, NOW + 3).unwrap();
        assert_eq!(s.items.len(), 1);
        assert_eq!(s.trash.len(), 0);
        assert_eq!(Store::load(Roots::under(&base)).trash.len(), 0);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_change_outside_is_not_overwritten() {
        let base = tmp();
        let mut s = Store::load(Roots::under(&base));
        let cal = s.ensure_calendar("c").unwrap();
        let uid = s.create(&cal, timed("A", "2026-12-03", 9), NOW).unwrap();
        // Another program (the CLI) changes the file.
        let mut other = Store::load(Roots::under(&base));
        other
            .edit(
                &uid,
                Scope::All,
                &Change {
                    title: Some("B".into()),
                    ..Change::default()
                },
                NOW + 1,
            )
            .unwrap();
        // This store still holds the old read: its write is refused.
        let r = s.edit(
            &uid,
            Scope::All,
            &Change {
                title: Some("C".into()),
                ..Change::default()
            },
            NOW + 2,
        );
        assert_eq!(r, Err(WriteError::Changed(uid.clone())));
        assert!(s.changed_outside());
        s.reload();
        assert_eq!(s.item(&uid).unwrap().event.title, "B");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn this_and_all_scopes() {
        let base = tmp();
        let mut s = Store::load(Roots::under(&base));
        let cal = s.ensure_calendar("c").unwrap();
        let mut ev = timed("주간", "2026-12-01", 10); // a Tuesday
        ev.rule = Some(Rule::weekly(&[1, 3])); // Tue, Thu
        let uid = s.create(&cal, ev, NOW).unwrap();
        // This one only: move the 12-03 one to 14:00.
        let id = s
            .edit(
                &format!("{uid}@2026-12-03T10:00"),
                Scope::This,
                &Change {
                    start: Some(Moment::At(Wall::new(d("2026-12-03"), 14, 0))),
                    ..Change::default()
                },
                NOW + 1,
            )
            .unwrap();
        assert_eq!(id, format!("{uid}@2026-12-03T10:00"));
        s.remove(&format!("{uid}@2026-12-08T10:00"), Scope::This, NOW + 2)
            .unwrap();
        // All: the series moves a day later; Tue/Thu become Wed/Fri and the
        // exceptions move with it.
        s.edit(
            &uid,
            Scope::All,
            &Change {
                start: Some(Moment::At(Wall::new(d("2026-12-02"), 10, 0))),
                ..Change::default()
            },
            NOW + 3,
        )
        .unwrap();
        let e = &s.item(&uid).unwrap().event;
        assert_eq!(e.rule.as_ref().unwrap().by_day, vec![(0, 2), (0, 4)]);
        assert_eq!(
            e.overrides[0].rid,
            Moment::At(Wall::new(d("2026-12-04"), 10, 0))
        );
        assert_eq!(
            e.exdates,
            vec![Moment::At(Wall::new(d("2026-12-09"), 10, 0))]
        );
        let z = seoul();
        let occ = s.occurrences(
            to_ms(Wall::new(d("2026-12-01"), 0, 0), &z),
            to_ms(Wall::new(d("2026-12-12"), 0, 0), &z),
            &[],
        );
        let days: Vec<String> = occ.iter().map(|(o, _)| o.start.rid()).collect();
        assert_eq!(
            days,
            vec!["2026-12-02T10:00", "2026-12-03T14:00", "2026-12-11T10:00"]
        );
        // A scope-this change of the series' rule is refused.
        assert!(matches!(
            s.edit(
                &format!("{uid}@2026-12-11T10:00"),
                Scope::This,
                &Change {
                    rule: Some(None),
                    ..Change::default()
                },
                NOW
            ),
            Err(WriteError::Usage(_))
        ));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn conflict_copies_are_found() {
        let base = tmp();
        let mut s = Store::load(Roots::under(&base));
        let cal = s.ensure_calendar("c").unwrap();
        let uid = s.create(&cal, timed("A", "2026-12-03", 9), NOW).unwrap();
        let f = s.item(&uid).unwrap().file.clone();
        let copy = f.with_file_name(format!("{uid}.sync-conflict-20261203-111111-ABC.ics"));
        fs::copy(&f, &copy).unwrap();
        let s2 = Store::load(Roots::under(&base));
        assert_eq!(s2.items.len(), 1);
        assert_eq!(s2.conflicts.len(), 1);
        assert_eq!(s2.conflicts[0].others.len(), 1);
        let mut s2 = s2;
        s2.keep_conflict(&f, NOW).unwrap();
        assert_eq!(s2.conflicts.len(), 0);
        assert!(!copy.exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn unknown_lines_survive_an_edit() {
        let base = tmp();
        let roots = Roots::under(&base);
        let dir = roots.day.join("work");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("color"), "#3c8ce0\n").unwrap();
        fs::write(
            dir.join("x.ics"),
            "BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:x@google.com\nSUMMARY:Old\nDTSTART:20261203T010000Z\nDTEND:20261203T020000Z\nATTENDEE;CN=Kim:mailto:k@x\nX-ODD:1\nEND:VEVENT\nEND:VCALENDAR\n",
        )
        .unwrap();
        let mut s = Store::load(roots);
        assert_eq!(s.cals[0].tint, "ocean");
        assert_eq!(s.cals[0].name, "work");
        s.edit(
            "x@google.com",
            Scope::All,
            &Change {
                title: Some("New".into()),
                ..Change::default()
            },
            NOW,
        )
        .unwrap();
        let t = fs::read_to_string(dir.join("x.ics")).unwrap();
        assert!(t.contains("ATTENDEE;CN=Kim:mailto:k@x\r\n"));
        assert!(t.contains("X-ODD:1\r\n"));
        assert!(t.contains("SUMMARY:New"));
        assert!(t.contains("SEQUENCE:1"));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn two_processes_do_not_lose_writes() {
        let base = tmp();
        let mut s = Store::load(Roots::under(&base));
        let cal = s.ensure_calendar("c").unwrap();
        let roots = Roots::under(&base);
        let handles: Vec<_> = (0..4)
            .map(|t| {
                let roots = roots.clone();
                let cal = cal.clone();
                std::thread::spawn(move || {
                    // Busy (the lock held past LOCK_WAIT, seen on a slow
                    // Windows VM) loses nothing: the writer tries again.
                    for i in 0..5 {
                        let start = std::time::Instant::now();
                        loop {
                            assert!(start.elapsed().as_secs() < 10, "the lock stayed busy");
                            let mut st = Store::load(roots.clone());
                            let ev = timed(&format!("t{t}-{i}"), "2026-12-03", 9);
                            match st.create(&cal, ev, NOW) {
                                Err(WriteError::Busy) => {}
                                r => {
                                    r.unwrap();
                                    break;
                                }
                            }
                        }
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(Store::load(roots).items.len(), 20);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_file_with_two_series_is_never_written() {
        let base = tmp();
        let roots = Roots::under(&base);
        let mut s = Store::load(roots.clone());
        let cal = s.ensure_calendar("c").unwrap();
        // A file with two series is shown but never written or deleted.
        let dir = s.cal(&cal).unwrap().dir.clone();
        fs::write(dir.join("two.ics"), "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nSUMMARY:A\nDTSTART;VALUE=DATE:20261203\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nSUMMARY:B\nDTSTART;VALUE=DATE:20261204\nEND:VEVENT\nEND:VCALENDAR\n").unwrap();
        s.reload();
        assert_eq!(s.items.len(), 2);
        assert!(matches!(
            s.remove("a", Scope::All, NOW),
            Err(WriteError::Usage(_))
        ));
        assert!(matches!(
            s.edit(
                "b",
                Scope::All,
                &Change {
                    title: Some("x".into()),
                    ..Change::default()
                },
                NOW
            ),
            Err(WriteError::Usage(_))
        ));
        assert!(dir.join("two.ics").exists());
        fs::remove_file(dir.join("two.ics")).unwrap();
        s.reload();
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn agy_review_cases() {
        let base = tmp();
        let roots = Roots::under(&base);
        let mut s = Store::load(roots.clone());
        let cal = s.ensure_calendar("c").unwrap();
        // Moving one occurrence with "all" shifts the series, keeping its first date.
        let mut ev = timed("w", "2026-12-03", 15);
        ev.rule = Some(Rule::weekly(&[3]));
        let uid = s.create(&cal, ev, NOW).unwrap();
        s.edit(
            &format!("{uid}@2026-12-17T15:00"),
            Scope::All,
            &Change {
                start: Some(Moment::At(Wall::new(d("2026-12-17"), 16, 0))),
                ..Change::default()
            },
            NOW,
        )
        .unwrap();
        assert_eq!(
            s.item(&uid).unwrap().event.start,
            Moment::At(Wall::new(d("2026-12-03"), 16, 0))
        );
        // A change outside that a reload picked up is still a conflict for
        // someone holding the old state.
        let held = s.seen_of(&uid);
        Store::load(roots.clone())
            .edit(
                &uid,
                Scope::All,
                &Change {
                    title: Some("outside".into()),
                    ..Change::default()
                },
                NOW,
            )
            .unwrap();
        s.reload();
        assert_eq!(
            s.edit_expect(
                &uid,
                Scope::All,
                &Change {
                    title: Some("mine".into()),
                    ..Change::default()
                },
                held,
                NOW
            ),
            Err(WriteError::Changed(uid.clone()))
        );
        // Two undos in a row on one event (each put_back rewrites the file).
        let t0 = s.text_of(&uid).unwrap();
        s.edit(
            &uid,
            Scope::All,
            &Change {
                title: Some("a".into()),
                ..Change::default()
            },
            NOW + 5,
        )
        .unwrap();
        let (t1, a1) = (s.text_of(&uid).unwrap(), s.seen_of(&uid));
        s.edit(
            &uid,
            Scope::All,
            &Change {
                title: Some("b".into()),
                ..Change::default()
            },
            NOW + 6,
        )
        .unwrap();
        let a2 = s.seen_of(&uid);
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.put_back(&uid, &t1, a2, NOW + 7).unwrap();
        s.put_back(&uid, &t0, a1, NOW + 8).unwrap();
        assert_eq!(s.item(&uid).unwrap().event.title, "outside");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn two_trashed_events_with_one_file_name_both_stay() {
        let base = tmp();
        let roots = Roots::under(&base);
        let mut s = Store::load(roots.clone());
        let cal = s.ensure_calendar("c").unwrap();
        // Two trashed events with the same file name both stay in the trash.
        let u1 = s.create(&cal, timed("t1", "2026-12-05", 9), NOW).unwrap();
        s.remove(&u1, Scope::All, NOW).unwrap();
        let f1 = s.trash[0].file.clone();
        let mut e2 = timed("t2", "2026-12-06", 9);
        e2.uid = u1.clone() + "x";
        let u2 = s.create(&cal, e2, NOW).unwrap();
        // Same file name as the first one had.
        let f = s.item(&u2).unwrap().file.clone();
        fs::rename(&f, f.with_file_name(f1.file_name().unwrap())).unwrap();
        s.reload();
        s.remove(&u2, Scope::All, NOW).unwrap();
        assert_eq!(Store::load(roots).trash.len(), 2);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn tints_from_colors() {
        assert_eq!(tint_of_color("#3c8ce0"), "ocean");
        assert_eq!(tint_of_color("#e05c9a"), "azalea");
        assert_eq!(tint_of_color("#3fa66b"), "forest");
        assert_eq!(tint_of_color("#888888"), "grey");
        assert_eq!(tint_of_color("#e08a3c"), "autumn");
    }
}
