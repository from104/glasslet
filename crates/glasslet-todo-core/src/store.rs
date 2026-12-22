//! The data folder and every write (TODO-DESIGN §13, CONTRACT §10.1).
//!
//! ```text
//! <todo>/lists/<id>.json         a list, its open tasks, the ones finished in 7 days
//! <todo>/lists/<id>.done.json    older finished tasks and repeat history
//! <todo>/trash/<task id>.json    one deleted task {item, list, deleted_at}
//! <todo>/trash/list-<id>/        a deleted list (its two files + deleted.json)
//! <todo>/trash/conflicts/        conflict copies put aside
//! <state>/todo/.lock, acked.json this PC only
//! ```
//!
//! Rules:
//! - Reading never writes. What a read finds to tidy (a task in two files
//!   after a crash, a `.bad` file, old trash) is done at the next write.
//! - A write takes the lock `<state>/todo/.lock`, reads again the files that
//!   changed since they were read, refuses when the task it changes is not
//!   what the caller saw ([`WriteError::Changed`]), checks each file it
//!   rewrites is still what was read (mtime, size, hash), writes the gaining
//!   side first, and ends with [`crate::reminders`] sync in the same lock.
//! - `.done.json` files are read on demand ([`Store::load_done`]).

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use glasslet_shell::paths::{DirLock, write_atomic};
use serde_json::{Value, json};

use crate::model::{DoneFile, List, Task, VERSION, ms_of};
use crate::order;
use crate::time::Zone;

pub const DAY_MS: i64 = 86_400_000;
/// The trash and tombstones keep things this long.
pub const TRASH_DAYS: i64 = 30;
/// Finished tasks stay in the list file this long, then go to `.done.json`.
pub const RECENT_DAYS: i64 = 7;
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// The default list's id: the same on every PC, so two PCs that start
/// offline do not make two "할일" lists.
pub const DEFAULT_LIST: &str = "tasks";

/// Where Todo's files live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roots {
    /// The data folder (`<data>/glasslet/todo`).
    pub todo: PathBuf,
    /// This PC only: the lock, the ack record (`<state>/todo`).
    pub state: PathBuf,
    /// The Suite's reminders folder (`<data>/reminders`).
    pub reminders: PathBuf,
}

impl Roots {
    /// `GLASSLET_TODO_DIR`, else `<data_dir>/todo` (CLI `--data-dir`), else
    /// the `data_dir` setting, else `<data>/glasslet/todo`. A scratch
    /// `GLASSLET_CONFIG_DIR` moves the reminders and state folders too, so a
    /// test never rings the real Clock.
    #[must_use]
    pub fn resolve(data_dir: Option<&Path>) -> Option<Roots> {
        Roots::resolve_with(None, data_dir)
    }

    /// [`Roots::resolve`] with the CLI's `--config-dir`.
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
        let todo = if let Some(d) = std::env::var_os("GLASSLET_TODO_DIR") {
            PathBuf::from(d)
        } else if data_dir.is_some() || config_dir.is_some() {
            data.join("todo")
        } else if let Some(d) = setting_data_dir(&config) {
            d
        } else {
            data.join("todo")
        };
        Some(Roots {
            todo,
            state: state.join("todo"),
            reminders: glasslet_shell::reminders::dir(&data),
        })
    }

    /// Everything under one folder (tests and scratch runs).
    #[must_use]
    pub fn under(base: &Path) -> Roots {
        Roots {
            todo: base.join("todo"),
            state: base.join("state/todo"),
            reminders: base.join("reminders"),
        }
    }

    #[must_use]
    pub fn lists(&self) -> PathBuf {
        self.todo.join("lists")
    }

    #[must_use]
    pub fn trash(&self) -> PathBuf {
        self.todo.join("trash")
    }

    #[must_use]
    pub fn list_file(&self, id: &str) -> PathBuf {
        self.lists().join(format!("{id}.json"))
    }

    #[must_use]
    pub fn done_file(&self, id: &str) -> PathBuf {
        self.lists().join(format!("{id}.done.json"))
    }
}

fn setting_data_dir(config: &Path) -> Option<PathBuf> {
    let v: Value =
        serde_json::from_str(&fs::read_to_string(config.join("todo/settings.json")).ok()?).ok()?;
    v.get("data_dir")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

/// What a file looked like when read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Seen {
    pub mtime: Option<SystemTime>,
    pub size: u64,
    pub hash: u64,
}

impl Seen {
    pub(crate) fn of(text: &str, path: &Path) -> Seen {
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        Seen {
            mtime: glasslet_shell::paths::mtime(path),
            size: text.len() as u64,
            hash: h.finish(),
        }
    }

    /// The file now (`None` when it is gone).
    fn now(path: &Path) -> Option<Seen> {
        fs::read_to_string(path).ok().map(|t| Seen::of(&t, path))
    }

    /// Same text (read again: inside the lock a change within one mtime
    /// tick of the same size is not missed). Returns the file now.
    fn same_text(&self, path: &Path) -> Option<Seen> {
        Seen::now(path).filter(|s| (s.size, s.hash) == (self.size, self.hash))
    }

    /// Same mtime and size (the cheap check before reading again).
    fn same_stat(&self, path: &Path) -> bool {
        fs::metadata(path).is_ok_and(|m| m.modified().ok() == self.mtime && m.len() == self.size)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum WriteError {
    /// The lock stayed busy.
    Busy,
    /// The task or list changed outside since it was read.
    Changed(String),
    NotFound(String),
    /// More than one id starts with what was given.
    Ambiguous(Vec<String>),
    /// A file of a newer version (or one that could not be read).
    ReadOnly(String),
    /// Not possible as asked.
    Usage(String),
    Io(String),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteError::Busy => write!(f, "another program is writing; try again"),
            WriteError::Changed(id) => write!(f, "{id} changed outside since it was read"),
            WriteError::NotFound(id) => write!(f, "no task or list {id}"),
            WriteError::Ambiguous(ids) => write!(f, "several match: {}", ids.join(", ")),
            WriteError::ReadOnly(m) => write!(f, "read-only: {m}"),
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

/// A `.done.json` as read.
#[derive(Clone, Debug)]
pub struct DoneEntry {
    pub data: DoneFile,
    /// `None`: there is no file yet.
    pub seen: Option<Seen>,
    /// Could not be read: never written (left for the user).
    pub bad: bool,
    /// Memory differs from the file (a duplicate hidden on read).
    pub(crate) hidden: bool,
    /// Why it could not be read (corrupt or unreadable; not a newer version).
    pub(crate) error: Option<String>,
}

/// A list file as read.
#[derive(Clone, Debug)]
pub struct ListEntry {
    pub list: List,
    pub seen: Seen,
    /// Loaded by [`Store::load_done`].
    pub done: Option<DoneEntry>,
    pub(crate) hidden: bool,
}

impl ListEntry {
    /// A newer format: shown, never written.
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.list.v > VERSION
    }
}

/// A deleted task.
#[derive(Clone, Debug)]
pub struct TrashItem {
    pub task: Task,
    /// The list it was in.
    pub list: String,
    pub deleted_at: String,
    pub file: PathBuf,
}

/// A deleted list.
#[derive(Clone, Debug)]
pub struct TrashList {
    pub id: String,
    pub name: String,
    pub deleted_at: String,
    pub dir: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    List,
    Done,
    Trash,
}

/// A conflict copy made by a sync program (TODO-DESIGN §13.3): reported,
/// never resolved silently; `.done.json` copies are merged at the next write.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub kind: ConflictKind,
    /// The list it belongs to, when known.
    pub list: Option<String>,
    pub file: PathBuf,
}

/// Where a task is in the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// `lists[l].list.items[i]`.
    Open(usize),
    /// `lists[l].done.data.items[i]`.
    Done(usize),
    /// `lists[l].done.data.history[i]`.
    History(usize),
}

/// A file a write touches, in the order written.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    List(String),
    Done(String),
}

/// What one write changes.
#[derive(Default)]
pub(crate) struct Tx {
    pub dirty: Vec<Key>,
    /// Trash files to write first.
    pub trash_put: Vec<(PathBuf, String)>,
    /// Files to remove after the data files are written.
    pub remove: Vec<PathBuf>,
    /// Renames after the data files are written (from, to).
    pub renames: Vec<(PathBuf, PathBuf)>,
    /// Tidying renames (`.bad`, conflict copies aside): best effort.
    pub soft_renames: Vec<(PathBuf, PathBuf)>,
    pub remove_dirs: Vec<PathBuf>,
    /// Lists whose old finished tasks wait (their files go the other way this time).
    pub no_migrate: HashSet<String>,
    /// Ack keys to record in `acked.json`.
    pub acked: Vec<String>,
    /// Ids deleted for good by the user (`list:<id>` for a list), recorded
    /// in `trash/purged.json` last, so other PCs learn of it (TODO-SYNC §5).
    pub purged: Vec<String>,
}

impl Tx {
    pub fn touch(&mut self, k: Key) {
        if !self.dirty.contains(&k) {
            self.dirty.push(k);
        }
    }

    /// `k` is written before `before` (the gaining side first).
    pub fn touch_before(&mut self, k: Key, before: &Key) {
        self.dirty.retain(|x| x != &k);
        match self.dirty.iter().position(|x| x == before) {
            Some(p) => self.dirty.insert(p, k),
            None => self.dirty.push(k),
        }
    }

    fn data_changed(&self) -> bool {
        !(self.dirty.is_empty()
            && self.trash_put.is_empty()
            && self.remove.is_empty()
            && self.renames.is_empty()
            && self.remove_dirs.is_empty()
            && self.purged.is_empty())
    }

    fn is_empty(&self) -> bool {
        !self.data_changed() && self.acked.is_empty()
    }
}

/// All of Todo's data, read once (and again when files change).
#[derive(Debug)]
pub struct Store {
    roots: Roots,
    /// The zone dues are evaluated in (system; tests set another).
    pub zone: Zone,
    /// The default list's name when it is made ("할일" / "Tasks").
    pub default_name: String,
    /// Sorted by the lists' order.
    pub lists: Vec<ListEntry>,
    pub trash: Vec<TrashItem>,
    pub trash_lists: Vec<TrashList>,
    pub conflicts: Vec<Conflict>,
    /// Files that could not be read; renamed to `.bad` at the next write.
    pub problems: Vec<(PathBuf, String)>,
    stamps: Vec<(PathBuf, Option<SystemTime>)>,
    lock_wait: Duration,
}

/// Whether the name ends in `.ext` exactly (case matters).
pub(crate) fn has_ext(name: &str, ext: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e == ext)
}

pub(crate) fn is_conflict_name(name: &str) -> bool {
    let l = name.to_lowercase();
    l.contains(".sync-conflict-")
        || l.contains("conflicted copy")
        || l.contains("(conflict")
        || l.contains("-conflict-")
}

fn read_text(p: &Path) -> io::Result<String> {
    fs::read_to_string(p)
}

fn read_done(path: &Path) -> DoneEntry {
    match read_text(path) {
        Ok(t) => match DoneFile::parse(&t) {
            Ok(d) => {
                let bad = d.v > VERSION;
                DoneEntry {
                    data: d,
                    seen: Some(Seen::of(&t, path)),
                    bad,
                    hidden: false,
                    error: None,
                }
            }
            Err(e) => DoneEntry {
                data: DoneFile::default(),
                seen: Some(Seen::of(&t, path)),
                bad: true,
                hidden: false,
                error: Some(e),
            },
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => DoneEntry {
            data: DoneFile {
                v: VERSION,
                ..DoneFile::default()
            },
            seen: None,
            bad: false,
            hidden: false,
            error: None,
        },
        Err(e) => DoneEntry {
            data: DoneFile::default(),
            seen: None,
            bad: true,
            hidden: false,
            error: Some(e.to_string()),
        },
    }
}

impl Store {
    /// Reads every list (never writes; `.done.json` waits for [`Store::load_done`]).
    #[must_use]
    pub fn load(roots: Roots) -> Store {
        let mut s = Store {
            roots,
            zone: Zone::system(),
            default_name: "할일".into(),
            lists: Vec::new(),
            trash: Vec::new(),
            trash_lists: Vec::new(),
            conflicts: Vec::new(),
            problems: Vec::new(),
            stamps: Vec::new(),
            lock_wait: LOCK_WAIT,
        };
        s.scan(false);
        s
    }

    /// [`Store::load`] with every `.done.json` too.
    #[must_use]
    pub fn load_all(roots: Roots) -> Store {
        let mut s = Store::load(roots);
        s.load_done();
        s
    }

    #[must_use]
    pub fn roots(&self) -> &Roots {
        &self.roots
    }

    /// How long a write waits for the lock (2 s; Clock's UI thread waits
    /// about 0.4 s and tries again on its next beat, CONTRACT §10.2).
    #[must_use]
    pub fn with_lock_wait(mut self, wait: Duration) -> Store {
        self.lock_wait = wait;
        self
    }

    /// Reads everything again (keeping `.done.json` files loaded if they were).
    pub fn reload(&mut self) {
        let had_done = self.lists.iter().any(|e| e.done.is_some());
        self.scan(false);
        if had_done {
            self.load_done();
        }
    }

    /// Reads every list's `.done.json` (the done view, search, links).
    pub fn load_done(&mut self) {
        for i in 0..self.lists.len() {
            self.ensure_done(i);
        }
    }

    /// Reads one list's `.done.json` once; a task in both files shows once.
    pub(crate) fn ensure_done(&mut self, li: usize) {
        if self.lists[li].done.is_some() {
            return;
        }
        let path = self.roots.done_file(&self.lists[li].list.id);
        let mut d = read_done(&path);
        if let Some(err) = &d.error
            && !self.problems.iter().any(|p| p.0 == path)
        {
            self.problems.push((path.clone(), err.clone()));
        }
        // A finished task moved to another list, cut short before this file
        // was written: the copy in the other list (newer) shows.
        let elsewhere: HashMap<&str, i64> = self
            .lists
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != li)
            .flat_map(|(_, e)| e.list.items.iter().map(|t| (t.id.as_str(), t.updated_ms())))
            .collect();
        let before = d.data.items.len();
        if !d.bad {
            d.data.items.retain(|t| {
                elsewhere
                    .get(t.id.as_str())
                    .is_none_or(|&u| u < t.updated_ms())
            });
        }
        if d.data.items.len() != before {
            d.hidden = true;
        }
        // After a crash a task can be in both files: the finished copy shows,
        // unless the list copy was brought back later (undone after done).
        let e = &mut self.lists[li];
        let ids: HashMap<String, usize> = d
            .data
            .items
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id.clone(), i))
            .collect();
        let mut drop_done = Vec::new();
        let before = e.list.items.len();
        e.list.items.retain(|t| match ids.get(&t.id) {
            Some(&di) => {
                let undone_later = !t.done
                    && t.undone_ms().unwrap_or(i64::MIN)
                        > d.data.items[di].done_ms().unwrap_or(i64::MIN);
                if undone_later {
                    drop_done.push(di);
                }
                undone_later
            }
            None => true,
        });
        if e.list.items.len() != before {
            e.hidden = true;
        }
        if !drop_done.is_empty() {
            drop_done.sort_unstable();
            for di in drop_done.into_iter().rev() {
                d.data.items.remove(di);
            }
            d.hidden = true;
        }
        e.done = Some(d);
    }

    /// Inside a write: a `.done.json` that could not be read (corrupt, not
    /// a newer version) is set aside as `.bad` now and an empty one starts,
    /// so a repeat can still be finished (TODO-DESIGN §13).
    pub(crate) fn done_set_aside(&mut self, li: usize) -> Result<(), WriteError> {
        self.ensure_done(li);
        let path = self.roots.done_file(&self.lists[li].list.id);
        if self.lists[li]
            .done
            .as_ref()
            .is_some_and(|d| d.error.is_some())
            && path.exists()
        {
            let bad = PathBuf::from({
                let mut b = path.as_os_str().to_owned();
                b.push(".bad");
                b
            });
            fs::rename(&path, free_name(&self.roots.lists(), &bad))?;
            self.problems.retain(|p| p.0 != path);
            self.lists[li].done = Some(DoneEntry {
                data: DoneFile {
                    v: VERSION,
                    ..DoneFile::default()
                },
                seen: None,
                bad: false,
                hidden: false,
                error: None,
            });
        }
        Ok(())
    }

    /// Reads one list file of the folder: reused when unchanged, else parsed.
    fn scan_list(&mut self, roots: &Roots, stem: &str, old: &mut HashMap<String, ListEntry>) {
        let name = format!("{stem}.json");
        let path = roots.lists().join(&name);
        if let Some(mut e) = old.remove(stem)
            && let Some(now) = e.seen.same_text(&path)
        {
            e.seen = now;
            // Its .done.json is checked the same way.
            let dpath = roots.done_file(stem);
            if let Some(d) = &mut e.done {
                let same = match d.seen {
                    Some(s) => s.same_text(&dpath).map(|n| d.seen = Some(n)).is_some(),
                    None => !dpath.exists(),
                };
                if !same {
                    e.done = None;
                } else if let Some(err) = &d.error {
                    self.problems.push((dpath, err.clone()));
                }
            }
            self.lists.push(e);
            return;
        }
        match read_text(&path) {
            Ok(t) => match List::parse(&t) {
                Ok(list) if list.id == stem => {
                    let seen = Seen::of(&t, &path);
                    self.lists.push(ListEntry {
                        list,
                        seen,
                        done: None,
                        hidden: false,
                    });
                }
                // Another list's id: a copy made by a sync program (OneDrive `-<PC>`).
                Ok(list) => self.conflicts.push(Conflict {
                    kind: ConflictKind::List,
                    list: Some(list.id),
                    file: path,
                }),
                Err(e) => self.problems.push((path, e)),
            },
            Err(e) => self.problems.push((path, e.to_string())),
        }
    }

    /// Conflict copies of lists and done files, each tied to its list.
    fn scan_copies(&mut self, roots: &Roots, others: Vec<String>) {
        for name in others {
            let stem = &name[..name.len() - 5];
            if let Some(base) = stem.strip_suffix(".done")
                && self.lists.iter().any(|e| e.list.id == base)
                && !is_conflict_name(&name)
            {
                continue;
            }
            let kind = if stem.contains(".done") {
                ConflictKind::Done
            } else {
                ConflictKind::List
            };
            // Its list: the id, then `.done` (a done copy) or a delimiter;
            // `tasks2.done.json` is not a copy of `tasks`.
            let owns = |id: &str| match stem.strip_prefix(id) {
                Some(rest) if kind == ConflictKind::Done => rest.starts_with(".done"),
                Some(rest) => rest.starts_with(['.', '-', ' ', '(', '_']),
                None => false,
            };
            let known = self
                .lists
                .iter()
                .map(|e| e.list.id.as_str())
                .filter(|id| owns(id))
                .max_by_key(|id| id.len())
                .map(str::to_string);
            self.conflicts.push(Conflict {
                kind,
                list: known,
                file: roots.lists().join(&name),
            });
        }
    }

    /// Reads the folder. `reuse`: keep files whose mtime and size did not
    /// change (a write re-reading inside the lock).
    fn scan(&mut self, reuse: bool) {
        let roots = self.roots.clone();
        let old: Vec<ListEntry> = if reuse {
            std::mem::take(&mut self.lists)
        } else {
            Vec::new()
        };
        let mut old: HashMap<String, ListEntry> =
            old.into_iter().map(|e| (e.list.id.clone(), e)).collect();
        let old_trash = self.stamps.get(1).and_then(|s| s.1);
        let old_trash = if self.stamps.len() > 1 {
            old_trash
        } else {
            Some(SystemTime::UNIX_EPOCH)
        };
        let trash_dir = roots.trash();
        let keep_c: Vec<Conflict> = self
            .conflicts
            .iter()
            .filter(|c| c.kind == ConflictKind::Trash)
            .cloned()
            .collect();
        let keep_p: Vec<(PathBuf, String)> = self
            .problems
            .iter()
            .filter(|p| p.0.starts_with(&trash_dir))
            .cloned()
            .collect();
        self.lists.clear();
        self.problems.clear();
        self.conflicts.clear();
        self.stamps = vec![
            (roots.lists(), glasslet_shell::paths::mtime(&roots.lists())),
            (roots.trash(), glasslet_shell::paths::mtime(&roots.trash())),
        ];
        let mut names: Vec<String> = fs::read_dir(roots.lists())
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        let mut others = Vec::new();
        for name in &names {
            let Some(stem) = name.strip_suffix(".json") else {
                continue;
            };
            if stem.contains(".done") || is_conflict_name(name) {
                others.push(name.clone());
                continue;
            }
            self.scan_list(&roots, stem, &mut old);
        }
        self.scan_copies(&roots, others);
        self.lists.sort_by(|a, b| {
            a.list
                .order
                .cmp(&b.list.order)
                .then_with(|| a.list.id.cmp(&b.list.id))
        });
        self.dedupe_lists();
        // The trash is read again only when its folder changed.
        if reuse && old_trash == self.stamps[1].1 {
            self.conflicts.extend(keep_c);
            self.problems.extend(keep_p);
        } else {
            self.read_trash();
        }
    }

    /// A task in two list files (a move cut short): the newer `updated` shows.
    fn dedupe_lists(&mut self) {
        let mut best: HashMap<String, (usize, i64)> = HashMap::new();
        let mut drop: Vec<(usize, String)> = Vec::new();
        for (li, e) in self.lists.iter().enumerate() {
            for t in &e.list.items {
                let u = t.updated_ms();
                match best.get(&t.id) {
                    Some(&(_, bu)) if bu >= u => drop.push((li, t.id.clone())),
                    Some(&(bl, _)) => {
                        drop.push((bl, t.id.clone()));
                        best.insert(t.id.clone(), (li, u));
                    }
                    None => {
                        best.insert(t.id.clone(), (li, u));
                    }
                }
            }
        }
        for (li, id) in drop {
            let e = &mut self.lists[li];
            if let Some(p) = e.list.items.iter().position(|t| t.id == id) {
                e.list.items.remove(p);
                e.hidden = true;
            }
        }
    }

    /// A deleted list's folder in the trash: its id and name.
    fn read_trash_list(&mut self, path: PathBuf, dir_id: &str) {
        let meta: Value = read_text(&path.join("deleted.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        // The id as written (the folder can be `list-<id>-1`);
        // older folders: the one list file in it.
        let id = meta
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|id| path.join(format!("{id}.json")).exists())
            .or_else(|| {
                let files: Vec<String> = fs::read_dir(&path)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter_map(|f| {
                        f.file_name()
                            .to_str()?
                            .strip_suffix(".json")
                            .map(str::to_string)
                    })
                    .filter(|n| n != "deleted" && !has_ext(n, "done"))
                    .collect();
                if files.iter().any(|f| f == dir_id) || files.len() != 1 {
                    None
                } else {
                    files.into_iter().next()
                }
            });
        let id = id.unwrap_or_else(|| dir_id.to_string());
        let list = read_text(&path.join(format!("{id}.json")))
            .ok()
            .and_then(|t| List::parse(&t).ok());
        self.trash_lists.push(TrashList {
            id: id.clone(),
            name: list.map(|l| l.name).unwrap_or_default(),
            deleted_at: meta
                .get("deleted_at")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            dir: path,
        });
    }

    fn read_trash(&mut self) {
        self.trash.clear();
        self.trash_lists.clear();
        let dir = self.roots.trash();
        // Its own reports go first (read again, not added twice).
        self.conflicts.retain(|c| c.kind != ConflictKind::Trash);
        self.problems.retain(|p| !p.0.starts_with(&dir));
        let Ok(rd) = fs::read_dir(&dir) else { return };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            if path.is_dir() {
                if let Some(dir_id) = name.strip_prefix("list-") {
                    self.read_trash_list(path, dir_id);
                }
                continue;
            }
            if !has_ext(&name, "json") || name == PURGED_FILE {
                continue;
            }
            if is_conflict_name(&name) {
                self.conflicts.push(Conflict {
                    kind: ConflictKind::Trash,
                    list: None,
                    file: path,
                });
                continue;
            }
            let v: Option<Value> = read_text(&path)
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok());
            match v
                .as_ref()
                .and_then(|v| Some((Task::from_json(v.get("item")?)?, v)))
            {
                // Not its own name: a sync program's copy (OneDrive `<id>-<PC>.json`).
                Some((task, _))
                    if name.strip_suffix(".json") != Some(safe_name(&task.id).as_str()) =>
                {
                    self.conflicts.push(Conflict {
                        kind: ConflictKind::Trash,
                        list: None,
                        file: path,
                    });
                }
                Some((task, v)) => self.trash.push(TrashItem {
                    task,
                    list: v
                        .get("list")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    deleted_at: v
                        .get("deleted_at")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    file: path,
                }),
                None => self.problems.push((path, "not a trash item".into())),
            }
        }
    }

    /// True when the data folder changed since the last read (1 s poll).
    #[must_use]
    pub fn changed_outside(&self) -> bool {
        let r = &self.roots;
        let now = vec![
            (r.lists(), glasslet_shell::paths::mtime(&r.lists())),
            (r.trash(), glasslet_shell::paths::mtime(&r.trash())),
        ];
        now != self.stamps
            || self.lists.iter().any(|e| {
                !e.seen.same_stat(&r.list_file(&e.list.id))
                    || e.done.as_ref().is_some_and(|d| match d.seen {
                        Some(s) => !s.same_stat(&r.done_file(&e.list.id)),
                        None => r.done_file(&e.list.id).exists(),
                    })
            })
    }

    // ------------------------------------------------------------ lookups

    #[must_use]
    pub fn list_index(&self, id: &str) -> Option<usize> {
        self.lists.iter().position(|e| e.list.id == id)
    }

    #[must_use]
    pub fn list(&self, id: &str) -> Option<&List> {
        self.lists.iter().find(|e| e.list.id == id).map(|e| &e.list)
    }

    /// A list by id, name, or the start of either, else by 초성.
    #[must_use]
    pub fn find_list(&self, q: &str) -> Option<&List> {
        let names: Vec<(String, String)> = self
            .lists
            .iter()
            .map(|e| (e.list.id.clone(), e.list.name.clone()))
            .collect();
        let id = crate::quick::match_list(q, &names)?;
        self.list(&id)
    }

    /// The task with this id (not history rows).
    #[must_use]
    pub fn find(&self, id: &str) -> Option<(usize, At)> {
        for (li, e) in self.lists.iter().enumerate() {
            if let Some(i) = e.list.items.iter().position(|t| t.id == id) {
                return Some((li, At::Open(i)));
            }
            if let Some(d) = &e.done
                && let Some(i) = d.data.items.iter().position(|t| t.id == id)
            {
                return Some((li, At::Done(i)));
            }
        }
        None
    }

    #[must_use]
    pub fn task(&self, li: usize, at: At) -> Option<&Task> {
        let e = self.lists.get(li)?;
        match at {
            At::Open(i) => e.list.items.get(i),
            At::Done(i) => e.done.as_ref()?.data.items.get(i),
            At::History(_) => None,
        }
    }

    pub(crate) fn task_mut(&mut self, li: usize, at: At) -> Option<&mut Task> {
        let e = self.lists.get_mut(li)?;
        match at {
            At::Open(i) => e.list.items.get_mut(i),
            At::Done(i) => e.done.as_mut()?.data.items.get_mut(i),
            At::History(_) => None,
        }
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Task> {
        self.find(id).and_then(|(li, at)| self.task(li, at))
    }

    /// The full id for an id or its start (`id[@occurrence]` allowed).
    ///
    /// # Errors
    ///
    /// `NotFound` when `q` names no task, `Ambiguous` when it names several.
    pub fn resolve(&self, q: &str) -> Result<String, WriteError> {
        let (id, _) = glasslet_shell::id::split(q);
        if self.find(id).is_some() {
            return Ok(id.to_string());
        }
        let mut hits: Vec<String> = Vec::new();
        for e in &self.lists {
            let done = e.done.iter().flat_map(|d| d.data.items.iter());
            for t in e.list.items.iter().chain(done) {
                if t.id.starts_with(id) && !hits.contains(&t.id) {
                    hits.push(t.id.clone());
                }
            }
        }
        match hits.len() {
            0 => Err(WriteError::NotFound(q.into())),
            1 => Ok(hits.remove(0)),
            _ => Err(WriteError::Ambiguous(hits)),
        }
    }

    /// Every task loaded, with where it is (open ones, then finished).
    pub fn all_tasks(&self) -> impl Iterator<Item = (usize, At, &Task)> {
        self.lists.iter().enumerate().flat_map(|(li, e)| {
            let open = e
                .list
                .items
                .iter()
                .enumerate()
                .map(move |(i, t)| (li, At::Open(i), t));
            let done = e.done.iter().flat_map(move |d| {
                d.data
                    .items
                    .iter()
                    .enumerate()
                    .map(move |(i, t)| (li, At::Done(i), t))
            });
            open.chain(done)
        })
    }

    // ------------------------------------------------------------ writes

    pub(crate) fn lock(&self) -> Result<DirLock, WriteError> {
        DirLock::try_acquire_for(&self.roots.state, self.lock_wait)?.ok_or(WriteError::Busy)
    }

    /// What a guard compares: the task's or list's stored form.
    fn fingerprint(&self, id: &str) -> Option<String> {
        if let Some(t) = self.get(id) {
            return Some(t.to_json().to_string());
        }
        self.list(id)
            .map(|l| format!("{}|{}|{}|{}", l.name, l.tint, l.order, l.updated))
    }

    /// One write: lock, read again what changed, refuse when a `guard`
    /// (task or list id) is not what the caller saw, run `op` on the fresh
    /// data, tidy, write, sync the reminders.
    pub(crate) fn write<R>(
        &mut self,
        now: i64,
        guard: &[&str],
        op: impl FnOnce(&mut Store, &mut Tx) -> Result<R, WriteError>,
    ) -> Result<R, WriteError> {
        let _l = self.lock()?;
        self.write_locked(now, guard, op)
    }

    pub(crate) fn write_locked<R>(
        &mut self,
        now: i64,
        guard: &[&str],
        op: impl FnOnce(&mut Store, &mut Tx) -> Result<R, WriteError>,
    ) -> Result<R, WriteError> {
        let before: Vec<Option<String>> = guard.iter().map(|g| self.fingerprint(g)).collect();
        let had_done: HashSet<String> = self
            .lists
            .iter()
            .filter(|e| e.done.is_some())
            .map(|e| e.list.id.clone())
            .collect();
        self.scan(true);
        for li in 0..self.lists.len() {
            if had_done.contains(&self.lists[li].list.id) && self.lists[li].done.is_none() {
                self.ensure_done(li);
            }
        }
        for (g, b) in guard.iter().zip(before) {
            if b.is_some() && self.fingerprint(g) != b {
                return Err(WriteError::Changed((*g).to_string()));
            }
        }
        let mut tx = Tx::default();
        let r = match op(self, &mut tx) {
            Ok(r) => r,
            Err(e) => {
                self.reload();
                return Err(e);
            }
        };
        // A write that changed nothing writes nothing (not even the tidying).
        let user_change = tx.data_changed();
        if tx.is_empty() {
            return Ok(r);
        }
        if user_change {
            // What a read hid (a task in two files) is tidied now.
            for e in &self.lists {
                if e.hidden {
                    tx.touch(Key::List(e.list.id.clone()));
                }
                if e.done.as_ref().is_some_and(|d| d.hidden) {
                    tx.touch(Key::Done(e.list.id.clone()));
                }
            }
            self.tidy(now, &mut tx);
        }
        if let Err(e) = self.flush(now, &tx) {
            self.reload();
            return Err(e);
        }
        if !tx.renames.is_empty() || !tx.soft_renames.is_empty() || !tx.remove_dirs.is_empty() {
            self.scan(true);
        } else {
            let r = &self.roots;
            self.stamps = vec![
                (r.lists(), glasslet_shell::paths::mtime(&r.lists())),
                (r.trash(), glasslet_shell::paths::mtime(&r.trash())),
            ];
        }
        // The trash this write changed is read again even when its folder's
        // mtime did not move (one coarse tick).
        if !tx.trash_put.is_empty()
            || !tx.remove.is_empty()
            || !tx.remove_dirs.is_empty()
            || !tx.renames.is_empty()
            || !tx.soft_renames.is_empty()
        {
            self.read_trash();
        }
        self.lists.sort_by(|a, b| {
            a.list
                .order
                .cmp(&b.list.order)
                .then_with(|| a.list.id.cmp(&b.list.id))
        });
        if user_change {
            let _ = crate::reminders::sync_locked(self, now);
        }
        Ok(r)
    }

    /// Finished more than 7 days ago → .done.json, written first.
    fn move_old_done(&mut self, now: i64, tx: &mut Tx) {
        for li in 0..self.lists.len() {
            let id = self.lists[li].list.id.clone();
            if self.lists[li].read_only() || tx.no_migrate.contains(&id) {
                continue;
            }
            let cutoff = now - RECENT_DAYS * DAY_MS;
            if !self.lists[li]
                .list
                .items
                .iter()
                .any(|t| t.done && t.done_ms().is_some_and(|d| d < cutoff))
            {
                continue;
            }
            self.ensure_done(li);
            let e = &mut self.lists[li];
            let Some(d) = e.done.as_mut().filter(|d| !d.bad) else {
                continue;
            };
            let (old, keep): (Vec<Task>, Vec<Task>) = std::mem::take(&mut e.list.items)
                .into_iter()
                .partition(|t| t.done && t.done_ms().is_some_and(|x| x < cutoff));
            e.list.items = keep;
            for t in old {
                if !d.data.items.iter().any(|x| x.id == t.id) {
                    d.data.items.push(t);
                }
            }
            tx.touch(Key::List(id.clone()));
            tx.touch_before(Key::Done(id.clone()), &Key::List(id));
        }
    }

    /// .done.json conflict copies: the union, the copies put aside.
    fn merge_done_copies(&mut self, tx: &mut Tx, roots: &Roots) {
        let copies: Vec<Conflict> = self
            .conflicts
            .iter()
            .filter(|c| c.kind == ConflictKind::Done && c.list.is_some())
            .cloned()
            .collect();
        for c in copies {
            let Some(li) = c.list.as_deref().and_then(|id| self.list_index(id)) else {
                continue;
            };
            let Ok(mut other) = read_text(&c.file)
                .map_err(|e| e.to_string())
                .and_then(|t| DoneFile::parse(&t))
            else {
                continue;
            };
            // Not into a newer format, and not while this write brings a
            // finished task back (`undone`): the next write merges it.
            let id = self.lists[li].list.id.clone();
            if other.v > VERSION || self.lists[li].read_only() || tx.no_migrate.contains(&id) {
                continue;
            }
            self.ensure_done(li);
            let Some(li) = self.list_index(&id) else {
                continue;
            };
            // What is open in the list, or gone from it (deleted, moved), is
            // not brought back by an old copy.
            let e = &self.lists[li];
            let live: HashSet<&str> = e
                .list
                .items
                .iter()
                .map(|t| t.id.as_str())
                .chain(e.list.gone.iter().map(|g| g.id.as_str()))
                .collect();
            other.items.retain(|t| !live.contains(t.id.as_str()));
            // Nor the history row of an occurrence that is open again.
            let open: HashSet<String> = e
                .list
                .items
                .iter()
                .map(super::model::Task::occ_id)
                .collect();
            other.history.retain(|h| !open.contains(&h.id));
            other.history.retain(|h| {
                !e.list
                    .gone
                    .iter()
                    .any(|g| g.id == glasslet_shell::id::split(&h.id).0)
            });
            let Some(d) = self.lists[li].done.as_mut().filter(|d| !d.bad) else {
                continue;
            };
            d.data.union(&other);
            // Where the op put it, when it did: never ahead of its list.
            tx.touch(Key::Done(id));
            tx.soft_renames.push((
                c.file.clone(),
                free_name(&roots.trash().join("conflicts"), &c.file),
            ));
            self.conflicts.retain(|x| x.file != c.file);
        }
    }

    /// The tidying every user write does (TODO-DESIGN §13).
    fn tidy(&mut self, now: i64, tx: &mut Tx) {
        let roots = self.roots.clone();
        self.move_old_done(now, tx);
        // Keys too long, bad or the same twice: number the list again.
        for e in &mut self.lists {
            if e.read_only() {
                continue;
            }
            // Keys are compared among siblings only (a first subtask's key
            // equals its parent's often): each sibling group alone, so a
            // new subtask never numbers the whole list again (agy review #10).
            let mut groups: std::collections::BTreeMap<Option<String>, Vec<usize>> =
                std::collections::BTreeMap::new();
            for (i, t) in e.list.items.iter().enumerate() {
                groups
                    .entry(crate::tree::parent_in(&e.list, t).map(str::to_string))
                    .or_default()
                    .push(i);
            }
            let mut touched = false;
            for mut idx in groups.into_values() {
                if !order::needs_renumber(idx.iter().map(|&i| e.list.items[i].order.as_str())) {
                    continue;
                }
                idx.sort_by(|&a, &b| {
                    e.list.items[a]
                        .order
                        .cmp(&e.list.items[b].order)
                        .then_with(|| e.list.items[a].id.cmp(&e.list.items[b].id))
                });
                for (k, i) in order::spread(idx.len()).into_iter().zip(idx) {
                    e.list.items[i].order = k;
                }
                touched = true;
            }
            if touched {
                tx.touch(Key::List(e.list.id.clone()));
            }
        }
        let lists_need = order::needs_renumber(self.lists.iter().map(|e| e.list.order.as_str()));
        if lists_need {
            for (k, e) in order::spread(self.lists.len())
                .into_iter()
                .zip(self.lists.iter_mut())
            {
                if !e.read_only() && e.list.order != k {
                    e.list.order = k;
                    tx.touch(Key::List(e.list.id.clone()));
                }
            }
        }
        // Tombstones older than 30 days go with the next write of their list.
        let gone_cut = now - TRASH_DAYS * DAY_MS;
        for e in &mut self.lists {
            if tx.dirty.contains(&Key::List(e.list.id.clone())) {
                e.list
                    .gone
                    .retain(|g| ms_of(Some(&g.at)).is_none_or(|a| a >= gone_cut));
            }
        }
        self.merge_done_copies(tx, &roots);
        // Unreadable files: kept beside as `.bad`.
        // A trash file that does not read too (else it stops every Drive
        // sync, and emptying the trash never takes it).
        for (p, _) in &self.problems {
            let dir = if p.starts_with(roots.lists()) {
                roots.lists()
            } else if p.parent() == Some(roots.trash().as_path()) && p.is_file() {
                roots.trash()
            } else {
                continue;
            };
            if p.exists() {
                let mut bad = p.as_os_str().to_owned();
                bad.push(".bad");
                // A `.bad` from before is kept: the next free name.
                tx.soft_renames
                    .push((p.clone(), free_name(&dir, Path::new(&bad))));
            }
        }
        // The trash empties after 30 days.
        for t in &self.trash {
            if ms_of(Some(&t.deleted_at)).is_some_and(|d| d < gone_cut) {
                tx.remove.push(t.file.clone());
            }
        }
        for t in &self.trash_lists {
            if ms_of(Some(&t.deleted_at)).is_some_and(|d| d < gone_cut) {
                tx.remove_dirs.push(t.dir.clone());
            }
        }
    }

    /// Writes what `tx` changed: trash first, then the data files in order
    /// (each checked to be what was read), then removals and renames.
    fn flush(&mut self, now: i64, tx: &Tx) -> Result<(), WriteError> {
        let roots = self.roots.clone();
        let mut texts: Vec<(Key, PathBuf, String)> = Vec::new();
        for k in &tx.dirty {
            match k {
                Key::List(id) => {
                    let Some(e) = self.lists.iter().find(|e| &e.list.id == id) else {
                        continue;
                    };
                    if e.read_only() {
                        return Err(WriteError::ReadOnly(format!(
                            "{} is from a newer Glasslet",
                            e.list.name
                        )));
                    }
                    let path = roots.list_file(id);
                    if Seen::now(&path)
                        .is_some_and(|s| (s.size, s.hash) != (e.seen.size, e.seen.hash))
                        || (e.seen.size > 0 && !path.exists())
                    {
                        return Err(WriteError::Changed(id.clone()));
                    }
                    texts.push((k.clone(), path, e.list.to_text()));
                }
                Key::Done(id) => {
                    let Some(d) = self
                        .lists
                        .iter()
                        .find(|e| &e.list.id == id)
                        .and_then(|e| e.done.as_ref())
                    else {
                        continue;
                    };
                    if d.bad {
                        return Err(WriteError::ReadOnly(format!(
                            "{id}.done.json could not be read"
                        )));
                    }
                    let path = roots.done_file(id);
                    let cur = Seen::now(&path);
                    if cur.map(|s| (s.size, s.hash)) != d.seen.map(|s| (s.size, s.hash)) {
                        return Err(WriteError::Changed(id.clone()));
                    }
                    texts.push((k.clone(), path, d.data.to_text()));
                }
            }
        }
        for (p, t) in &tx.trash_put {
            write_atomic(p, t)?;
        }
        for (k, path, text) in texts {
            write_atomic(&path, &text)?;
            let seen = Seen::of(&text, &path);
            match k {
                Key::List(id) => {
                    if let Some(e) = self.lists.iter_mut().find(|e| e.list.id == id) {
                        e.seen = seen;
                        e.hidden = false;
                    }
                }
                Key::Done(id) => {
                    if let Some(d) = self
                        .lists
                        .iter_mut()
                        .find(|e| e.list.id == id)
                        .and_then(|e| e.done.as_mut())
                    {
                        d.seen = Some(seen);
                        d.hidden = false;
                    }
                }
            }
        }
        for p in &tx.remove {
            let _ = fs::remove_file(p);
        }
        for (a, b) in &tx.renames {
            if let Some(dir) = b.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::rename(a, b)?;
        }
        for (a, b) in &tx.soft_renames {
            if let Some(dir) = b.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::rename(a, b);
        }
        for d in &tx.remove_dirs {
            let _ = fs::remove_dir_all(d);
        }
        if !tx.purged.is_empty() {
            record_purged(&roots, &tx.purged, &self.zone.rfc3339(now), now)?;
        }
        if !tx.acked.is_empty() {
            crate::acks::record(&roots, &tx.acked, now)?;
        }
        Ok(())
    }

    /// The default list's index, made when there is none (first write).
    pub(crate) fn default_list(&mut self, now: i64, tx: &mut Tx) -> usize {
        if let Some(i) = self.list_index(DEFAULT_LIST) {
            return i;
        }
        let first = self.lists.first().map(|e| e.list.order.clone());
        let list = List {
            v: VERSION,
            id: DEFAULT_LIST.into(),
            name: self.default_name.clone(),
            tint: "forest".into(),
            order: order::between(None, first.as_deref().filter(|k| order::valid(k))),
            updated: self.zone.rfc3339(now),
            ..List::default()
        };
        self.lists.insert(
            0,
            ListEntry {
                list,
                seen: Seen::default(),
                done: None,
                hidden: false,
            },
        );
        tx.touch(Key::List(DEFAULT_LIST.into()));
        0
    }

    /// The trash item file for a task.
    pub(crate) fn trash_file(&self, id: &str) -> PathBuf {
        self.roots.trash().join(format!("{}.json", safe_name(id)))
    }

    pub(crate) fn trash_text(t: &Task, list: &str, deleted_at: &str) -> String {
        serde_json::to_string_pretty(
            &json!({"v": VERSION, "item": t.to_json(), "list": list, "deleted_at": deleted_at}),
        )
        .unwrap_or_default()
            + "\n"
    }
}

/// `trash/purged.json`: what the user deleted for good, `{"v":1,"ids":{"<id>":"<at>"}}`.
pub const PURGED_FILE: &str = "purged.json";

/// The purge records (empty when there is no file or it does not read).
pub fn read_purged(roots: &Roots) -> std::collections::BTreeMap<String, String> {
    let v: Value = read_text(&roots.trash().join(PURGED_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    v.get("ids")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

#[must_use]
pub fn purged_text(ids: &std::collections::BTreeMap<String, String>) -> String {
    serde_json::to_string_pretty(&json!({"v": VERSION, "ids": ids})).unwrap_or_default() + "\n"
}

/// Adds records (30 days; older ones go at this write).
fn record_purged(roots: &Roots, ids: &[String], stamp: &str, now: i64) -> io::Result<()> {
    let mut all = read_purged(roots);
    all.retain(|_, at| ms_of(Some(at)).is_none_or(|a| a >= now - TRASH_DAYS * DAY_MS));
    for id in ids {
        all.insert(id.clone(), stamp.to_string());
    }
    write_atomic(&roots.trash().join(PURGED_FILE), &purged_text(&all))
}

pub(crate) fn safe_name(id: &str) -> String {
    let s: String = id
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
    if s.is_empty() { "item".into() } else { s }
}

/// `dir/<name>`, or with `-1`, `-2` … when that name is taken.
pub(crate) fn free_name(dir: &Path, file: &Path) -> PathBuf {
    let name = file
        .file_name()
        .map_or_else(|| "file".into(), |s| s.to_string_lossy().into_owned());
    let mut p = dir.join(&name);
    let mut n = 1;
    while p.exists() {
        p = dir.join(format!("{name}-{n}"));
        n += 1;
    }
    p
}
