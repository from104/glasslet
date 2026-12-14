//! The data folder: boards are folders, memos are `.md` files.
//!
//! Paths are relative to the root with `/` between parts ("업무/회의.md");
//! the root's own board is "". The app never rewrites a memo it did not
//! change: bytes go to disk exactly as they were typed.

use crate::board::{Board, Card};
use crate::lock;
use crate::names;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// The app's own folder in each board (hidden from boards and memos).
pub const APP_DIR: &str = ".glasslet";
/// How deep boards nest before the scan stops looking.
const MAX_DEPTH: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Memo {
    pub path: String,
    pub text: String,
    /// Last change on disk, ms since 1970.
    pub modified: u64,
    pub len: u64,
    /// A sync client's conflict copy (shown apart; merging is the user's).
    pub conflict: bool,
    /// Not valid UTF-8: shown, never written back.
    pub lossy: bool,
    /// Locked ([`crate::lock`]): `text` is the locked file's text.
    pub locked: bool,
}

impl Memo {
    pub fn board(&self) -> &str {
        parent_of(&self.path)
    }
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
    /// A locked memo's title is the line it shows (its text is sealed).
    pub fn title(&self) -> String {
        names::title_of(&self.text)
    }
}

/// What a scan found changed on disk since the last one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Added(String),
    Removed(String),
    Changed(String),
    /// Renamed or moved outside (same text, another path): from, to.
    Renamed(String, String),
}

/// A memo in the trash: where it is now and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct TrashItem {
    /// Relative to the trash folder; also its original path.
    pub path: String,
    pub text: String,
    pub modified: u64,
}

/// What [`Store::trash`] hands back, for undo.
#[derive(Clone, Debug)]
pub struct Trashed {
    pub path: String,
    pub trash_path: String,
    pub card: Option<Card>,
}

/// What [`Store::trash_board`] hands back, for undo.
#[derive(Clone, Debug)]
pub struct TrashedBoard {
    pub folder: String,
    /// The board and its sub-boards, deepest first.
    pub boards: Vec<String>,
    /// Each board's board.json text as it was.
    pub layouts: Vec<(String, String)>,
    pub memos: Vec<Trashed>,
    /// A folder stayed: it held files that are not memos.
    pub kept: bool,
}

pub struct Store {
    pub root: PathBuf,
    pub memos: Vec<Memo>,
    /// Every board (folder), "" first, then by path.
    pub boards: Vec<String>,
    layouts: HashMap<String, Board>,
    /// Each loaded board.json's (time, size) when read or written, to see
    /// another program's change.
    layout_stamps: HashMap<String, (u64, u64)>,
    /// The lock keys open in this app (memory only).
    pub vault: lock::Vault,
    /// When the store last changed files itself: a listing begun before
    /// that is out of date (it could see our own rename as someone else's).
    touched: std::time::Instant,
}

/// "a/b/c.md" → "a/b"; "c.md" → "".
pub fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

fn is_md(name: &str) -> bool {
    // Bytes, not a str slice: "a가" must not cut a letter in two.
    name.len() > 3 && name.as_bytes()[name.len() - 3..].eq_ignore_ascii_case(b".md")
}

/// A file name without its `.md` (any case); the name itself otherwise.
fn stem_of(name: &str) -> &str {
    if is_md(name) {
        &name[..name.len() - 3]
    } else {
        name
    }
}

/// Rename, trying again for a moment on Windows, where a sync client or
/// an indexer may hold the file.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match std::fs::rename(from, to) {
            Err(_) if cfg!(windows) && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            r => return r,
        }
    }
}

/// A relative path the store may touch: no `..`, no root or drive, no
/// backslash (Windows would take it as a separator).
pub fn is_safe(rel: &str) -> bool {
    !rel.contains('\\')
        && !rel.contains(':')
        && !rel.starts_with('/')
        && rel.split('/').all(|p| p != ".." && p != ".")
}

fn unsafe_path(rel: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("path outside the data folder: {rel}"),
    )
}

fn skip_dir(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

/// (time, size) of a file, (0, 0) when it is not there.
fn file_stamp(p: &Path) -> (u64, u64) {
    std::fs::metadata(p).map_or((0, 0), |m| (stamp(&m), m.len()))
}

fn stamp(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

/// What a scan sees: every memo file (path, time, size) and every board.
/// Made without the store, so a thread can make it.
pub struct Listing {
    pub files: Vec<(String, u64, u64)>,
    pub boards: Vec<String>,
}

/// Walk the data folder (hidden folders, `node_modules` and anything past
/// eight levels left out).
pub fn list(root: &Path) -> Listing {
    let mut files = Vec::new();
    let mut boards = vec![String::new()];
    walk(root, "", 0, &mut files, &mut boards);
    boards[1..].sort();
    Listing { files, boards }
}

fn walk(
    dir: &Path,
    rel: &str,
    depth: usize,
    files: &mut Vec<(String, u64, u64)>,
    boards: &mut Vec<String>,
) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(ft) = e.file_type() else { continue };
        let path = join(rel, &name);
        if ft.is_dir() {
            if !skip_dir(&name) && depth < MAX_DEPTH {
                boards.push(path.clone());
                walk(&e.path(), &path, depth + 1, files, boards);
            }
        } else if ft.is_file()
            && is_md(&name)
            && !name.starts_with('.')
            && let Ok(meta) = e.metadata()
        {
            files.push((path, stamp(&meta), meta.len()));
        }
    }
}

impl Store {
    /// Open (and create) the data folder.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        let mut s = Store {
            root,
            memos: Vec::new(),
            boards: vec![String::new()],
            layouts: HashMap::new(),
            layout_stamps: HashMap::new(),
            vault: lock::Vault::default(),
            touched: std::time::Instant::now(),
        };
        s.scan();
        Ok(s)
    }

    /// The file system path of a relative one. A path that would leave the
    /// data folder (see [`is_safe`]) gives the root's own hidden app folder
    /// path joined with nothing usable: callers check [`is_safe`] first.
    pub fn abs(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        if !is_safe(rel) {
            // Never outside the root, whatever the caller does with it.
            p.push(APP_DIR);
            p.push("refused");
            return p;
        }
        for part in rel.split('/').filter(|s| !s.is_empty()) {
            p.push(part);
        }
        p
    }

    fn trash_root(&self) -> PathBuf {
        self.root.join(APP_DIR).join("trash")
    }

    /// A rename under the data folder's write lock (a sync never moves or
    /// writes the same file at that moment).
    fn locked_rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let _lock = crate::write_lock(&self.root)?;
        rename(from, to)
    }

    /// When the store last changed a file itself (a save, a move, the
    /// trash): the app's sync starts a little after it.
    pub fn touched(&self) -> std::time::Instant {
        self.touched
    }

    pub fn get(&self, path: &str) -> Option<&Memo> {
        self.memos.iter().find(|m| m.path == path)
    }

    fn index(&self, path: &str) -> Option<usize> {
        self.memos.iter().position(|m| m.path == path)
    }

    fn read(&self, path: &str) -> Option<Memo> {
        let abs = self.abs(path);
        let meta = std::fs::metadata(&abs).ok()?;
        let bytes = std::fs::read(&abs).ok()?;
        let (text, lossy) = match String::from_utf8(bytes) {
            Ok(t) => (t, false),
            Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
        };
        let name = path.rsplit('/').next().unwrap_or(path);
        Some(Memo {
            path: path.into(),
            modified: stamp(&meta),
            len: meta.len(),
            conflict: names::is_conflict_copy(name),
            lossy,
            locked: !lossy && lock::is_locked(&text),
            text,
        })
    }

    /// Look at the folder again; only files whose time or size changed are
    /// read. A memo gone from one name and new at another with the same
    /// text was renamed or moved outside: its card follows it. Memos stay
    /// newest first.
    pub fn scan(&mut self) -> Vec<Change> {
        let listing = list(&self.root);
        self.apply(listing)
    }

    /// A [`list`] begun at `started` on another thread: dropped when the
    /// store changed files since (the next one sees them), else applied.
    pub fn apply_if_fresh(&mut self, started: std::time::Instant, listing: Listing) -> Vec<Change> {
        if started <= self.touched {
            return Vec::new();
        }
        self.apply(listing)
    }

    /// [`Store::scan`] with a [`list`] made elsewhere: only the files whose
    /// time or size changed are read here.
    pub fn apply(&mut self, listing: Listing) -> Vec<Change> {
        let Listing { files, boards } = listing;
        self.boards = boards;
        let known: HashMap<String, usize> = self
            .memos
            .iter()
            .enumerate()
            .map(|(i, m)| (m.path.clone(), i))
            .collect();
        let mut seen = vec![false; self.memos.len()];
        let mut changes = Vec::new();
        let mut added = Vec::new();
        let mut next = Vec::with_capacity(files.len());
        for (path, modified, len) in files {
            match known.get(&path).copied() {
                Some(i) if self.memos[i].modified == modified && self.memos[i].len == len => {
                    seen[i] = true;
                    next.push(self.memos[i].clone());
                }
                Some(i) => {
                    seen[i] = true;
                    if let Some(m) = self.read(&path) {
                        changes.push(Change::Changed(path));
                        next.push(m);
                    }
                }
                None => {
                    if let Some(m) = self.read(&path) {
                        added.push(next.len());
                        next.push(m);
                    }
                }
            }
        }
        let gone: Vec<Memo> = self
            .memos
            .iter()
            .zip(&seen)
            .filter(|(_, s)| !**s)
            .map(|(m, _)| m.clone())
            .collect();
        let mut moved = Vec::new();
        for old in gone {
            let twin = added
                .iter()
                .position(|&k| next[k].len == old.len && next[k].text == old.text);
            match twin {
                Some(t) => {
                    let k = added.remove(t);
                    moved.push((old.path.clone(), next[k].path.clone()));
                    changes.push(Change::Renamed(old.path, next[k].path.clone()));
                }
                None => changes.push(Change::Removed(old.path)),
            }
        }
        for k in added {
            changes.push(Change::Added(next[k].path.clone()));
        }
        next.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| a.path.cmp(&b.path))
        });
        self.memos = next;
        for (from, to) in moved {
            let _ = self.move_card(&from, &to);
        }
        changes
    }

    /// A card follows its memo from one path to another.
    fn move_card(&mut self, from: &str, to: &str) -> io::Result<()> {
        let (ff, tf) = (parent_of(from).to_string(), parent_of(to).to_string());
        let (fname, tname) = (
            from.rsplit('/').next().unwrap_or(from).to_string(),
            to.rsplit('/').next().unwrap_or(to).to_string(),
        );
        if let Some(card) = self.board_mut(&ff).cards.remove(&fname) {
            if ff != tf {
                self.save_board(&ff)?;
            }
            self.board_mut(&tf).cards.insert(tname, card);
            self.save_board(&tf)?;
        }
        Ok(())
    }

    fn taken(&self, folder: &str, name: &str) -> bool {
        let lower = name.to_lowercase();
        self.memos
            .iter()
            .any(|m| m.board() == folder && m.name().to_lowercase() == lower)
            || self.abs(&join(folder, name)).exists()
    }

    /// A free file name in `folder` for a memo with this text.
    pub fn name_for(&self, folder: &str, text: &str, fallback: &str) -> String {
        let stem = names::stem_from_title(&names::title_of(text), fallback);
        names::unique_name(&stem, ".md", |n| self.taken(folder, n))
    }

    /// Make a memo in `folder`, its file named by a new id (memos have no
    /// names; see [`Store::save_as`]). Its card takes `card` (place, tint).
    pub fn create(
        &mut self,
        folder: &str,
        text: &str,
        _fallback: &str,
        card: Option<Card>,
    ) -> io::Result<String> {
        self.create_at(folder, text, card, None)
    }

    /// [`Store::create`] made at `at_ms` (an import keeps a note's own
    /// date): the id and the file's time say it. None: now.
    pub fn create_at(
        &mut self,
        folder: &str,
        text: &str,
        card: Option<Card>,
        at_ms: Option<i64>,
    ) -> io::Result<String> {
        let when = at_ms.unwrap_or_else(glasslet_shell::time::now_ms);
        let mut salt = self.memos.len() as u64;
        let name = loop {
            let n = format!("{}.md", names::new_id(when, salt));
            if !self.taken(folder, &n) {
                break n;
            }
            salt += 1;
        };
        let path = join(folder, &name);
        // A locked board's memos are locked from the first write.
        let sealed;
        let text = if self.board_mut(folder).locked {
            sealed = self
                .vault
                .encrypt(text, None)
                .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
            sealed.as_str()
        } else {
            text
        };
        self.write_file(&path, text)?;
        // The id carries the date already; a file system that refuses the
        // time keeps the memo with today's.
        if let Some(ms) = at_ms {
            let _ = self.set_file_time(&path, ms);
        }
        if let Some(c) = card {
            self.board_mut(folder).cards.insert(name, c);
            self.save_board(folder)?;
        }
        Ok(path)
    }

    /// The file's modified time set to `ms` (and the list's order with it).
    fn set_file_time(&mut self, path: &str, ms: i64) -> io::Result<()> {
        let abs = self.abs(path);
        let t = UNIX_EPOCH + std::time::Duration::from_millis(ms.max(0) as u64);
        std::fs::File::options()
            .write(true)
            .open(&abs)?
            .set_modified(t)?;
        let meta = std::fs::metadata(&abs)?;
        if let Some(i) = self.index(path) {
            self.memos[i].modified = stamp(&meta);
        }
        self.memos.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| a.path.cmp(&b.path))
        });
        Ok(())
    }

    fn write_file(&mut self, path: &str, text: &str) -> io::Result<()> {
        let _lock = crate::write_lock(&self.root)?;
        self.write_file_locked(path, text)
    }

    fn write_file_locked(&mut self, path: &str, text: &str) -> io::Result<()> {
        self.touched = std::time::Instant::now();
        let abs = self.abs(path);
        crate::write_atomic(&abs, text)?;
        let meta = std::fs::metadata(&abs)?;
        let name = path.rsplit('/').next().unwrap_or(path);
        let m = Memo {
            path: path.into(),
            text: text.into(),
            modified: stamp(&meta),
            len: meta.len(),
            conflict: names::is_conflict_copy(name),
            lossy: false,
            locked: lock::is_locked(text),
        };
        match self.index(path) {
            Some(i) => self.memos[i] = m,
            None => self.memos.push(m),
        }
        self.memos.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| a.path.cmp(&b.path))
        });
        Ok(())
    }

    /// The file changed on disk (or went) since the store last read or
    /// wrote it: someone else's change that a save would overwrite.
    pub fn changed_on_disk(&self, path: &str) -> bool {
        let Some(m) = self.get(path) else {
            return false;
        };
        match std::fs::metadata(self.abs(path)) {
            Ok(meta) => stamp(&meta) != m.modified || meta.len() != m.len,
            Err(_) => true,
        }
    }

    /// Read one memo again from disk (after someone else changed it).
    pub fn reload(&mut self, path: &str) -> Option<&Memo> {
        let m = self.read(path)?;
        match self.index(path) {
            Some(i) => self.memos[i] = m,
            None => self.memos.push(m),
        }
        self.get(path)
    }

    /// Save a memo's text. A memo that was not UTF-8 is never written. A
    /// locked memo's text (plain, from its window) is locked again with its
    /// key; without an open key nothing is written.
    pub fn write(&mut self, path: &str, text: &str) -> io::Result<()> {
        let text = self.sealed(path, text)?;
        self.write_file(path, &text)
    }

    /// What goes on disk for this text: as it is, or locked again when the
    /// memo is locked.
    fn sealed(&mut self, path: &str, text: &str) -> io::Result<String> {
        let Some(m) = self.get(path) else {
            return Ok(text.into());
        };
        if m.lossy {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not UTF-8"));
        }
        if !m.locked {
            return Ok(text.into());
        }
        let old = m.text.clone();
        self.vault
            .encrypt(text, Some(&old))
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))
    }

    /// Write `text` locked with the open key, whatever is on disk: a locked
    /// memo's window kept after its file went ("Keep mine").
    pub fn write_sealed(&mut self, path: &str, text: &str) -> io::Result<()> {
        let sealed = self
            .vault
            .encrypt(text, None)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
        self.write_file(path, &sealed)
    }

    /// A memo's text to read: a locked memo's opened with the keys open
    /// here.
    pub fn plain(&mut self, path: &str) -> Result<String, lock::LockError> {
        let Some(m) = self.get(path) else {
            return Err(lock::LockError::Damaged);
        };
        if !m.locked {
            return Ok(m.text.clone());
        }
        let t = m.text.clone();
        if !self.vault.is_open() {
            return Err(lock::LockError::Closed);
        }
        self.vault.decrypt(&t)
    }

    /// A locked memo's text, to open the vault against (the password is
    /// checked on it). `None` when no memo here is locked.
    pub fn a_locked_text(&self) -> Option<&str> {
        self.memos
            .iter()
            .find(|m| m.locked)
            .map(|m| m.text.as_str())
    }

    /// Lock a memo: its text sealed with the open key, written, read back
    /// and opened again before it counts. On any doubt the plain file goes
    /// back as it was.
    pub fn lock(&mut self, path: &str) -> io::Result<()> {
        let refuse = |e: lock::LockError| io::Error::new(io::ErrorKind::PermissionDenied, e);
        let Some(m) = self.get(path) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such memo"));
        };
        if m.locked {
            return Ok(());
        }
        if m.lossy {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not UTF-8"));
        }
        let plain = m.text.clone();
        let sealed = self.vault.encrypt(&plain, None).map_err(refuse)?;
        if self.vault.decrypt(&sealed).map_err(refuse)? != plain {
            return Err(refuse(lock::LockError::Damaged));
        }
        let _lock = crate::write_lock(&self.root)?;
        if self.changed_on_disk(path) {
            return Err(io::Error::other("changed on disk; try again"));
        }
        self.write_file_locked(path, &sealed)?;
        let back = std::fs::read_to_string(self.abs(path)).unwrap_or_default();
        if back != sealed || self.vault.decrypt(&back).ok().as_deref() != Some(plain.as_str()) {
            self.write_file_locked(path, &plain)?;
            return Err(refuse(lock::LockError::Damaged));
        }
        Ok(())
    }

    /// Unlock a memo for good: its plain text written back.
    pub fn unlock(&mut self, path: &str) -> io::Result<()> {
        if !self.get(path).is_some_and(|m| m.locked) {
            return Ok(());
        }
        let plain = self
            .plain(path)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
        let _lock = crate::write_lock(&self.root)?;
        if self.changed_on_disk(path) {
            return Err(io::Error::other("changed on disk; try again"));
        }
        self.write_file_locked(path, &plain)
    }

    /// Save a memo's text unless the file changed on disk since the store
    /// last read or wrote it: the check and the write happen under the
    /// data folder's write lock, so a sync cannot slip in between.
    /// `Ok(false)` = changed outside, nothing written.
    pub fn write_checked(&mut self, path: &str, text: &str) -> io::Result<bool> {
        let text = &self.sealed(path, text)?;
        let _lock = crate::write_lock(&self.root)?;
        // Time and size, then the bytes themselves (a change within one
        // clock tick and of the same length is still a change).
        if self.changed_on_disk(path) {
            return Ok(false);
        }
        if let Some(m) = self.get(path) {
            match std::fs::read(self.abs(path)) {
                Ok(b) if b == m.text.as_bytes() => {}
                _ => return Ok(false),
            }
        }
        self.write_file_locked(path, text)?;
        Ok(true)
    }

    /// "Save as": a copy of the memo as `<name>.md` in `dir` (a free name
    /// there; Windows-safe). The memo itself keeps its id file.
    /// A locked memo is saved as its plain text only with its lock open
    /// (a copy asked for by name, as a share).
    pub fn save_as(
        &mut self,
        path: &str,
        dir: &Path,
        name: &str,
        fallback: &str,
    ) -> io::Result<PathBuf> {
        if self.get(path).is_none() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such memo"));
        }
        let text = self
            .plain(path)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
        let stem = names::stem_from_title(name, fallback);
        let file = names::unique_name(&stem, ".md", |n| dir.join(n).exists());
        let to = dir.join(file);
        crate::write_atomic(&to, &text)?;
        Ok(to)
    }

    /// Rename a memo after its title, if the title no longer matches the
    /// name (a ` (2)` the app added does not count). Its card follows.
    pub fn rename_for_title(&mut self, path: &str, fallback: &str) -> io::Result<Option<String>> {
        let Some(m) = self.get(path) else {
            return Ok(None);
        };
        // A locked memo keeps its name: a new title would show outside.
        if m.conflict || m.locked {
            return Ok(None);
        }
        let folder = m.board().to_string();
        let name = m.name().to_string();
        let stem = stem_of(&name);
        let want = names::stem_from_title(&m.title(), fallback);
        if names::base_stem(stem) == want {
            return Ok(None);
        }
        let new_name = names::unique_name(&want, ".md", |n| {
            n.to_lowercase() != name.to_lowercase() && self.taken(&folder, n)
        });
        if new_name == name {
            return Ok(None);
        }
        let new_path = join(&folder, &new_name);
        self.move_file(path, &new_path)?;
        Ok(Some(new_path))
    }

    fn move_file(&mut self, from: &str, to: &str) -> io::Result<()> {
        self.touched = std::time::Instant::now();
        if !is_safe(from) || !is_safe(to) {
            return Err(unsafe_path(to));
        }
        let (a, b) = (self.abs(from), self.abs(to));
        if let Some(d) = b.parent() {
            std::fs::create_dir_all(d)?;
        }
        self.locked_rename(&a, &b)?;
        self.move_card(from, to)?;
        let tname = to.rsplit('/').next().unwrap_or(to).to_string();
        if let Some(i) = self.index(from) {
            self.memos[i].path = to.into();
            self.memos[i].conflict = names::is_conflict_copy(&tname);
        }
        Ok(())
    }

    /// Move a memo to another board (folder), under a free name there.
    pub fn move_to(&mut self, path: &str, folder: &str) -> io::Result<String> {
        if parent_of(path) == folder {
            return Ok(path.into());
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        let stem = stem_of(name);
        let new_name = names::unique_name(names::base_stem(stem), ".md", |n| self.taken(folder, n));
        let to = join(folder, &new_name);
        // Into a locked board: locked there (refused while the lock is shut).
        let lock_there =
            self.board_mut(folder).locked && self.get(path).is_some_and(|m| !m.locked && !m.lossy);
        if lock_there && !self.vault.is_open() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                lock::LockError::Closed,
            ));
        }
        // Locked where it is, then moved: the board never holds its text
        // in the clear, and a failed move leaves it locked, not plain.
        if lock_there {
            self.lock(path)?;
        }
        self.move_file(path, &to)?;
        Ok(to)
    }

    /// Whether a board is locked (its memos and new ones locked).
    pub fn board_locked(&mut self, folder: &str) -> bool {
        self.board_mut(folder).locked
    }

    /// Lock or unlock a board: each memo of it (not of its sub-boards) and
    /// the flag. Locking writes the flag first (new memos lock from then
    /// on); unlocking writes it last, once every memo is plain, so a failure
    /// leaves the board locked (its plain memos lock again later).
    pub fn lock_board(&mut self, folder: &str, on: bool) -> io::Result<usize> {
        if on && !self.vault.is_open() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                lock::LockError::Closed,
            ));
        }
        if on {
            self.board_mut(folder).locked = true;
            self.save_board(folder)?;
        }
        let paths: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.board() == folder && m.locked != on && !m.lossy)
            .map(|m| m.path.clone())
            .collect();
        for p in &paths {
            if on {
                self.lock(p)?;
            } else {
                self.unlock(p)?;
            }
        }
        if !on {
            self.board_mut(folder).locked = false;
            self.save_board(folder)?;
        }
        Ok(paths.len())
    }

    /// Plain memos in locked boards (put there by a sync or an older app),
    /// locked now when the lock is open. The paths locked.
    pub fn lock_strays(&mut self) -> Vec<String> {
        if !self.vault.is_open() {
            return Vec::new();
        }
        let boards: Vec<String> = self.boards.clone();
        let mut done = Vec::new();
        for b in boards {
            if !self.board_mut(&b).locked {
                continue;
            }
            let plain: Vec<String> = self
                .memos
                .iter()
                .filter(|m| m.board() == b && !m.locked && !m.lossy && !m.conflict)
                .map(|m| m.path.clone())
                .collect();
            for p in plain {
                if self.lock(&p).is_ok() {
                    done.push(p);
                }
            }
        }
        done
    }

    /// Write again every locked memo (and locked memo in the trash) whose
    /// key is open and whose file is not as a write now would make it: after
    /// a password change or the title setting. (rewritten, failed).
    /// Locked memos whose key is not open yet (another device made it with
    /// the same password): opened with `password` where it fits. How many
    /// keys opened.
    pub fn open_rest(&mut self, password: &str) -> usize {
        let mut texts: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.locked && !self.vault.opens(&m.text))
            .map(|m| m.text.clone())
            .collect();
        texts.extend(
            self.trash_list()
                .into_iter()
                .filter(|it| lock::is_locked(&it.text) && !self.vault.opens(&it.text))
                .map(|it| it.text),
        );
        let mut n = 0;
        for t in texts {
            // One try per key: a text of a key opened just now is skipped.
            if self.vault.opens(&t) {
                continue;
            }
            if let Ok(v) = lock::Vault::with_password(password, &t) {
                self.vault.absorb(v);
                n += 1;
            }
        }
        n
    }

    pub fn reseal_all(&mut self) -> (usize, usize) {
        let (mut done, mut failed) = (0, 0);
        // A locked memo whose key is not open is not written: a failure.
        failed += self
            .memos
            .iter()
            .filter(|m| m.locked && !m.lossy && !self.vault.opens(&m.text))
            .count();
        let stale: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.locked && self.vault.opens(&m.text) && !self.vault.is_current(&m.text))
            .map(|m| m.path.clone())
            .collect();
        for p in stale {
            let r = self
                .plain(&p)
                .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e));
            match r.and_then(|plain| {
                let _lock = crate::write_lock(&self.root)?;
                let old = self.get(&p).map(|m| m.text.clone()).unwrap_or_default();
                // Written by someone else meanwhile (same size, same tick
                // too): left alone.
                if self.changed_on_disk(&p) || std::fs::read(self.abs(&p))? != old.as_bytes() {
                    return Err(io::Error::other("changed on disk"));
                }
                let sealed = self
                    .vault
                    .encrypt(&plain, Some(&old))
                    .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
                if self.vault.decrypt(&sealed).ok().as_deref() != Some(plain.as_str()) {
                    return Err(io::Error::other("does not open"));
                }
                self.write_file_locked(&p, &sealed)
            }) {
                Ok(()) => done += 1,
                Err(_) => failed += 1,
            }
        }
        let root = self.trash_root();
        for it in self.trash_list() {
            if !lock::is_locked(&it.text)
                || !self.vault.opens(&it.text)
                || self.vault.is_current(&it.text)
            {
                continue;
            }
            let r = self
                .vault
                .decrypt(&it.text)
                .and_then(|plain| {
                    let s = self.vault.encrypt(&plain, Some(&it.text))?;
                    (self.vault.decrypt(&s).ok().as_deref() == Some(plain.as_str()))
                        .then_some(s)
                        .ok_or(lock::LockError::Damaged)
                })
                .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))
                .and_then(|s| {
                    let _lock = crate::write_lock(&self.root)?;
                    // Purged, restored or changed meanwhile: left alone.
                    let f = root.join(&it.path);
                    if std::fs::read(&f)? != it.text.as_bytes() {
                        return Err(io::Error::other("changed on disk"));
                    }
                    crate::write_atomic(&f, &s)
                });
            match r {
                Ok(()) => done += 1,
                Err(_) => failed += 1,
            }
        }
        (done, failed)
    }

    /// Make a board: a folder under `parent`.
    pub fn new_board(&mut self, parent: &str, name: &str, fallback: &str) -> io::Result<String> {
        self.touched = std::time::Instant::now();
        let stem = names::stem_from_title(name, fallback);
        let rel = names::unique_name(&stem, "", |n| self.abs(&join(parent, n)).exists());
        let path = join(parent, &rel);
        std::fs::create_dir_all(self.abs(&path))?;
        self.scan();
        Ok(path)
    }

    /// Rename a board (its folder) to `name` (made safe and free), keeping
    /// its memos, sub-boards and layout. Returns the new folder path; the
    /// caller moves what it keys by path (settings, open windows).
    pub fn rename_board(&mut self, folder: &str, name: &str) -> io::Result<String> {
        if folder.is_empty() || !is_safe(folder) {
            return Err(unsafe_path(folder));
        }
        let parent = parent_of(folder).to_string();
        let stem = names::stem_from_title(name, "Board");
        let old_name = folder.rsplit('/').next().unwrap_or(folder);
        if stem == old_name {
            return Ok(folder.into());
        }
        let free = names::unique_name(&stem, "", |n| self.abs(&join(&parent, n)).exists());
        let to = join(&parent, &free);
        self.touched = std::time::Instant::now();
        self.locked_rename(&self.abs(folder), &self.abs(&to))?;
        let moved = |p: &str| -> Option<String> {
            if p == folder {
                Some(to.clone())
            } else {
                p.strip_prefix(folder)
                    .filter(|r| r.starts_with('/'))
                    .map(|r| format!("{to}{r}"))
            }
        };
        for m in &mut self.memos {
            if let Some(n) = moved(&m.path) {
                m.path = n;
            }
        }
        for b in &mut self.boards {
            if let Some(n) = moved(b) {
                *b = n;
            }
        }
        // Layouts follow without a read (the files moved with the folder).
        let keys: Vec<String> = self
            .layouts
            .keys()
            .filter(|k| moved(k).is_some())
            .cloned()
            .collect();
        for k in keys {
            let n = moved(&k).unwrap_or_default();
            if let Some(l) = self.layouts.remove(&k) {
                self.layouts.insert(n.clone(), l);
            }
            if let Some(st) = self.layout_stamps.remove(&k) {
                self.layout_stamps.insert(n, st);
            }
        }
        self.boards.sort();
        Ok(to)
    }

    /// Move a memo to the trash (`.glasslet/trash/` + its path). No
    /// question asked: the caller offers Undo.
    pub fn trash(&mut self, path: &str) -> io::Result<Trashed> {
        self.touched = std::time::Instant::now();
        let folder = parent_of(path).to_string();
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let troot = self.trash_root();
        let tfolder = if folder.is_empty() {
            troot.clone()
        } else {
            troot.join(&folder)
        };
        std::fs::create_dir_all(&tfolder)?;
        let stem = stem_of(&name);
        let tname = names::unique_name(stem, ".md", |n| tfolder.join(n).exists());
        if !is_safe(path) {
            return Err(unsafe_path(path));
        }
        self.locked_rename(&self.abs(path), &tfolder.join(&tname))?;
        let card = self.board_mut(&folder).cards.remove(&name);
        if card.is_some() {
            self.save_board(&folder)?;
        }
        self.memos.retain(|m| m.path != path);
        Ok(Trashed {
            path: path.into(),
            trash_path: join(&folder, &tname),
            card,
        })
    }

    /// How many memos a board holds, its sub-boards' included, and how many
    /// sub-boards it has.
    pub fn board_size(&self, folder: &str) -> (usize, usize) {
        let inside = |p: &str| p.strip_prefix(folder).is_some_and(|r| r.starts_with('/'));
        (
            self.memos.iter().filter(|m| inside(&m.path)).count(),
            self.boards.iter().filter(|b| inside(b)).count(),
        )
    }

    /// Delete a board: every memo in it (sub-boards too) goes to the trash,
    /// as [`Store::trash`] does, then its folders go. A folder holding
    /// other files (not memos) stays, with only those (`kept`). Never the
    /// data folder itself (""). The caller offers Undo
    /// ([`Store::untrash_board`]).
    pub fn trash_board(&mut self, folder: &str) -> io::Result<TrashedBoard> {
        if folder.is_empty() || !is_safe(folder) || !self.boards.iter().any(|b| b == folder) {
            return Err(unsafe_path(folder));
        }
        let inside =
            |p: &str| p == folder || p.strip_prefix(folder).is_some_and(|r| r.starts_with('/'));
        // Deepest first, so a folder is empty before its parent goes.
        let mut boards: Vec<String> = self.boards.iter().filter(|b| inside(b)).cloned().collect();
        boards.sort_by_key(|b| std::cmp::Reverse(b.matches('/').count()));
        // Each board's layout as it is now (colour, places), for Undo.
        let mut layouts = Vec::new();
        for b in &boards {
            if let Ok(t) = std::fs::read_to_string(self.board_file(b)) {
                layouts.push((b.clone(), t));
            }
        }
        let paths: Vec<String> = self
            .memos
            .iter()
            .filter(|m| inside(m.board()))
            .map(|m| m.path.clone())
            .collect();
        let mut memos = Vec::new();
        for p in &paths {
            match self.trash(p) {
                Ok(t) => memos.push(t),
                Err(e) => {
                    // All or nothing: what went already comes back.
                    for m in memos.iter().rev() {
                        let _ = self.untrash(m);
                    }
                    self.scan();
                    return Err(e);
                }
            }
        }
        let mut kept = false;
        for b in &boards {
            let dir = self.abs(b);
            let app = dir.join(APP_DIR);
            let _ = std::fs::remove_file(app.join("board.json"));
            let _ = std::fs::remove_dir(&app);
            // Only an empty folder goes: what the app does not list stays.
            if std::fs::remove_dir(&dir).is_err() && dir.exists() {
                kept = true;
            }
            self.layouts.remove(b);
            self.layout_stamps.remove(b);
        }
        self.touched = std::time::Instant::now();
        self.scan();
        Ok(TrashedBoard {
            folder: folder.into(),
            boards,
            layouts,
            memos,
            kept,
        })
    }

    /// Undo a [`Store::trash_board`]: its folders, layouts and memos back.
    /// Returns each memo that came back: (its old path, its path now).
    pub fn untrash_board(&mut self, t: &TrashedBoard) -> io::Result<Vec<(String, String)>> {
        for b in t.boards.iter().rev() {
            if !is_safe(b) {
                return Err(unsafe_path(b));
            }
            std::fs::create_dir_all(self.abs(b))?;
        }
        for (b, text) in &t.layouts {
            if !self.board_file(b).exists() {
                crate::write_atomic(&self.board_file(b), text)?;
            }
            self.layouts.remove(b);
            self.layout_stamps.remove(b);
        }
        let mut back = Vec::new();
        for m in &t.memos {
            if let Ok(p) = self.untrash(m) {
                back.push((m.path.clone(), p));
            }
        }
        self.touched = std::time::Instant::now();
        self.scan();
        Ok(back)
    }

    /// Undo a [`Store::trash`]: back to its place (or a free name there).
    pub fn untrash(&mut self, t: &Trashed) -> io::Result<String> {
        let path = self.restore(&t.trash_path)?;
        if let Some(c) = &t.card {
            let folder = parent_of(&path).to_string();
            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
            self.board_mut(&folder).cards.insert(name, c.clone());
            self.save_board(&folder)?;
        }
        Ok(path)
    }

    /// Everything in the trash, newest first.
    pub fn trash_list(&self) -> Vec<TrashItem> {
        let troot = self.trash_root();
        let mut files = Vec::new();
        let mut boards = Vec::new();
        walk(&troot, "", 0, &mut files, &mut boards);
        let mut out: Vec<TrashItem> = files
            .into_iter()
            .map(|(p, modified, _)| {
                let mut abs = troot.clone();
                p.split('/').for_each(|s| abs.push(s));
                let text = std::fs::read(&abs)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                TrashItem {
                    path: p,
                    text,
                    modified,
                }
            })
            .collect();
        out.sort_by_key(|t| std::cmp::Reverse(t.modified));
        out
    }

    /// Take a memo out of the trash, to its old folder.
    pub fn restore(&mut self, trash_path: &str) -> io::Result<String> {
        self.touched = std::time::Instant::now();
        if !is_safe(trash_path) {
            return Err(unsafe_path(trash_path));
        }
        let mut from = self.trash_root();
        trash_path.split('/').for_each(|s| from.push(s));
        let folder = parent_of(trash_path).to_string();
        let name = trash_path.rsplit('/').next().unwrap_or(trash_path);
        let stem = stem_of(name);
        let new_name =
            names::unique_name(names::base_stem(stem), ".md", |n| self.taken(&folder, n));
        let to = join(&folder, &new_name);
        let abs = self.abs(&to);
        if let Some(d) = abs.parent() {
            std::fs::create_dir_all(d)?;
        }
        self.locked_rename(&from, &abs)?;
        self.scan();
        Ok(to)
    }

    /// Delete a memo in the trash for good.
    pub fn purge(&mut self, trash_path: &str) -> io::Result<()> {
        self.touched = std::time::Instant::now();
        if !is_safe(trash_path) {
            return Err(unsafe_path(trash_path));
        }
        let mut p = self.trash_root();
        trash_path.split('/').for_each(|s| p.push(s));
        std::fs::remove_file(p)
    }

    /// A board's layout, read on first use and kept in step with its memos
    /// (new files get a free place, gone files lose their card).
    pub fn board_mut(&mut self, folder: &str) -> &mut Board {
        // Changed on disk since (a sync, the CLI): read it again first, so
        // a change here lands on top of theirs instead of undoing it.
        if self
            .layout_stamps
            .get(folder)
            .is_some_and(|st| *st != file_stamp(&self.board_file(folder)))
        {
            self.layouts.remove(folder);
        }
        if !self.layouts.contains_key(folder) {
            let file = self.board_file(folder);
            let b = std::fs::read_to_string(&file)
                .map(|t| Board::parse(&t))
                .unwrap_or_default();
            self.layouts.insert(folder.to_string(), b);
            self.layout_stamps
                .insert(folder.to_string(), file_stamp(&file));
        }
        self.layouts.get_mut(folder).expect("just inserted")
    }

    /// Give every memo of `folder` a card; save if that changed anything.
    pub fn sync_board(&mut self, folder: &str, tint: &str) -> io::Result<()> {
        let names: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.board() == folder)
            .map(|m| m.name().to_string())
            .collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if self.board_mut(folder).sync(&refs, tint) {
            self.save_board(folder)?;
        }
        Ok(())
    }

    fn board_file(&self, folder: &str) -> PathBuf {
        self.abs(folder).join(APP_DIR).join("board.json")
    }

    /// Read again every loaded board.json another program changed (a sync
    /// from another PC, the CLI); true when one was.
    pub fn reload_changed_boards(&mut self) -> bool {
        let stale: Vec<String> = self
            .layout_stamps
            .iter()
            .filter(|(f, st)| file_stamp(&self.board_file(f)) != **st)
            .map(|(f, _)| f.clone())
            .collect();
        for f in &stale {
            self.layouts.remove(f);
            self.layout_stamps.remove(f);
        }
        !stale.is_empty()
    }

    pub fn save_board(&mut self, folder: &str) -> io::Result<()> {
        let _lock = crate::write_lock(&self.root)?;
        self.touched = std::time::Instant::now();
        // What is in memory now (board_mut would read the disk again and
        // drop the change just made).
        let text = match self.layouts.get(folder) {
            Some(b) => b.to_json(),
            None => self.board_mut(folder).to_json(),
        };
        let file = self.board_file(folder);
        crate::write_atomic(&file, &text)?;
        self.layout_stamps
            .insert(folder.to_string(), file_stamp(&file));
        Ok(())
    }

    /// A memo's card, if its board has one.
    pub fn card(&mut self, path: &str) -> Option<Card> {
        let folder = parent_of(path).to_string();
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        self.board_mut(&folder).cards.get(&name).cloned()
    }

    /// Change a memo's card (made at a free place when missing) and save.
    pub fn update_card(&mut self, path: &str, f: impl FnOnce(&mut Card)) -> io::Result<()> {
        let folder = parent_of(path).to_string();
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let b = self.board_mut(&folder);
        if !b.cards.contains_key(&name) {
            let (x, y) = b.free_spot(4);
            let z = b.top_z() + 1;
            let mut c = Card::new(x, y, crate::DEFAULT_TINT);
            c.z = z;
            b.cards.insert(name.clone(), c);
        }
        f(b.cards.get_mut(&name).expect("just made"));
        self.save_board(&folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            // SAFETY: set once before any test takes a write lock; the locks
            // stay out of the real state folder.
            unsafe {
                std::env::set_var(
                    "GLASSLET_STATE_DIR",
                    std::env::temp_dir()
                        .join(format!("glasslet-memo-test-state-{}", std::process::id())),
                )
            };
        });
        let d = std::env::temp_dir().join(format!(
            "glasslet-memo-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn second_key_opens_and_counts() {
        // Two devices set up the lock apart with the same password.
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let a = s.create("", "# 하나\n", "", None).unwrap();
        let b = s.create("", "# 둘\n", "", None).unwrap();
        s.vault = lock::Vault::create_with("pw", (64, 1, 1)).unwrap().vault;
        s.lock(&a).unwrap();
        s.vault = lock::Vault::create_with("pw", (64, 1, 1)).unwrap().vault;
        s.lock(&b).unwrap();
        // Only b's key open: a change would leave a behind, and says so.
        s.vault.change_password_with("new", (64, 1, 1)).unwrap();
        assert_eq!(s.reseal_all(), (1, 1));
        assert_eq!(s.open_rest("pw"), 1);
        s.vault.change_password_with("new", (64, 1, 1)).unwrap();
        assert_eq!(s.reseal_all(), (2, 0));
        for p in [&a, &b] {
            let disk = std::fs::read_to_string(s.abs(p)).unwrap();
            assert!(lock::Vault::with_password("new", &disk).is_ok());
        }
    }

    #[test]
    fn password_change_titles_and_board_lock() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let a = s.create("", "# 통장\n번호 1\n", "", None).unwrap();
        s.vault = lock::Vault::create_with("old", (64, 1, 1)).unwrap().vault;
        s.lock(&a).unwrap();
        s.trash(&a).unwrap();
        let b = s.create("", "# 카드\n번호 2\n", "", None).unwrap();
        s.lock(&b).unwrap();
        // A new password: every locked file (the trash too) opens by it only.
        assert!(s.vault.password_opens("old") && !s.vault.password_opens("new"));
        s.vault.change_password_with("new", (64, 1, 1)).unwrap();
        assert_eq!(s.reseal_all(), (2, 0));
        assert_eq!(s.reseal_all(), (0, 0));
        let disk = std::fs::read_to_string(s.abs(&b)).unwrap();
        assert!(lock::Vault::with_password("old", &disk).is_err());
        assert!(lock::Vault::with_password("new", &disk).is_ok());
        let t = &s.trash_list()[0].text;
        assert!(lock::Vault::with_password("new", t).is_ok());
        // Hidden titles: the title line goes; the text stays.
        s.vault.hide_titles = true;
        assert_eq!(s.reseal_all(), (2, 0));
        assert_eq!(
            lock::title(&std::fs::read_to_string(s.abs(&b)).unwrap()),
            ""
        );
        assert_eq!(s.plain(&b).unwrap(), "# 카드\n번호 2\n");
        // Shown again: the title line comes back.
        s.vault.hide_titles = false;
        assert_eq!(s.reseal_all(), (2, 0));
        assert_eq!(
            lock::title(&std::fs::read_to_string(s.abs(&b)).unwrap()),
            "카드"
        );
        // A locked board: its memos lock, new and moved ones too.
        s.new_board("", "금고", "").unwrap();
        let plain = s.create("", "plain", "", None).unwrap();
        let inside = s.create("금고", "inside", "", None).unwrap();
        assert_eq!(s.lock_board("금고", true).unwrap(), 1);
        assert!(s.get(&inside).unwrap().locked);
        let new = s.create("금고", "new one", "", None).unwrap();
        assert!(lock::is_locked(
            &std::fs::read_to_string(s.abs(&new)).unwrap()
        ));
        let moved = s.move_to(&plain, "금고").unwrap();
        assert!(s.get(&moved).unwrap().locked);
        // The flag is in board.json; a shut lock refuses new memos there.
        let mut other = Store::open(&d).unwrap();
        assert!(other.board_locked("금고"));
        assert!(other.create("금고", "x", "", None).is_err());
        // A plain memo put there from outside is locked when open.
        std::fs::write(d.join("금고/stray.md"), "stray").unwrap();
        s.scan();
        assert_eq!(s.lock_strays(), vec!["금고/stray.md".to_string()]);
        assert_eq!(s.lock_board("금고", false).unwrap(), 4);
        assert!(!s.board_locked("금고"));
    }

    #[test]
    fn locked_memos_seal_on_every_write() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let p = s.create("", "# 통장\n번호 1234\n", "", None).unwrap();
        // Nothing open: no lock.
        assert!(s.lock(&p).is_err());
        s.vault = lock::Vault::create_with("pw", (64, 1, 1)).unwrap().vault;
        s.lock(&p).unwrap();
        let disk = std::fs::read_to_string(s.abs(&p)).unwrap();
        assert!(lock::is_locked(&disk) && !disk.contains("번호"));
        assert!(s.get(&p).unwrap().locked);
        assert_eq!(s.get(&p).unwrap().title(), "통장");
        assert_eq!(s.plain(&p).unwrap(), "# 통장\n번호 1234\n");
        // A save from the window is sealed again; the name stays.
        assert!(s.write_checked(&p, "# 통장\n번호 5678\n").unwrap());
        let disk = std::fs::read_to_string(s.abs(&p)).unwrap();
        assert!(lock::is_locked(&disk) && !disk.contains("번호"));
        assert_eq!(s.rename_for_title(&p, "x").unwrap(), None);
        // Another store (another start) reads it locked and cannot write it.
        let mut other = Store::open(&d).unwrap();
        assert!(other.get(&p).unwrap().locked);
        assert_eq!(other.plain(&p).err(), Some(lock::LockError::Closed));
        assert!(other.write(&p, "plain").is_err());
        assert!(lock::is_locked(
            &std::fs::read_to_string(other.abs(&p)).unwrap()
        ));
        other.vault = lock::Vault::with_password("pw", other.a_locked_text().unwrap()).unwrap();
        assert_eq!(other.plain(&p).unwrap(), "# 통장\n번호 5678\n");
        other.unlock(&p).unwrap();
        assert_eq!(
            std::fs::read_to_string(other.abs(&p)).unwrap(),
            "# 통장\n번호 5678\n"
        );
        assert!(!other.get(&p).unwrap().locked);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bytes_are_kept_exactly() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let text = "# 제목\r\n  *굵게 아님*  \n\n- [ ] 할 일\n끝에 공백   ";
        let p = s.create("", text, "Untitled", None).unwrap();
        // Named by an id, not by its title.
        assert!(p.ends_with(".md") && !p.contains("제목"));
        assert_eq!(std::fs::read(d.join(&p)).unwrap(), text.as_bytes());
        assert!(
            s.scan().is_empty(),
            "our own write is not an outside change"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rename_board_keeps_memos_and_layout() {
        let d = temp();
        std::fs::create_dir_all(d.join("업무/견적")).unwrap();
        std::fs::write(d.join("업무/회의.md"), "회의").unwrap();
        std::fs::write(d.join("업무/견적/a.md"), "a").unwrap();
        std::fs::write(d.join("개인.md"), "x").unwrap();
        let mut s = Store::open(&d).unwrap();
        s.board_mut("업무").bg = "ocean".into();
        let _ = s.update_card("업무/회의.md", |c| c.x = 77.0);
        let to = s.rename_board("업무", "회사 일").unwrap();
        assert_eq!(to, "회사 일");
        assert!(d.join("회사 일/회의.md").exists() && !d.join("업무").exists());
        assert!(s.get("회사 일/회의.md").is_some() && s.get("회사 일/견적/a.md").is_some());
        assert!(
            s.boards.contains(&"회사 일/견적".to_string())
                && !s.boards.contains(&"업무".to_string())
        );
        assert_eq!(s.board_mut("회사 일").bg, "ocean");
        assert_eq!(s.card("회사 일/회의.md").map(|c| c.x), Some(77.0));
        assert!(s.scan().is_empty(), "nothing looks changed outside");
        // A taken name gets a free one; the same name is a no-op.
        std::fs::create_dir_all(d.join("집")).unwrap();
        s.scan();
        let again = s.rename_board("회사 일", "집").unwrap();
        assert_ne!(again, "집");
        assert_eq!(s.rename_board(&again, &again).unwrap(), again);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn folders_are_boards_and_hidden_ones_are_skipped() {
        let d = temp();
        std::fs::create_dir_all(d.join("업무/견적")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::create_dir_all(d.join("node_modules")).unwrap();
        std::fs::write(d.join("업무/회의.md"), "회의").unwrap();
        std::fs::write(d.join(".git/x.md"), "x").unwrap();
        std::fs::write(d.join("node_modules/y.md"), "y").unwrap();
        std::fs::write(d.join("그림.png"), "png").unwrap();
        let s = Store::open(&d).unwrap();
        assert_eq!(s.boards, vec!["", "업무", "업무/견적"]);
        assert_eq!(s.memos.len(), 1);
        assert_eq!(s.memos[0].path, "업무/회의.md");
        assert_eq!(s.memos[0].board(), "업무");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn outside_changes_are_seen() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        std::fs::write(d.join("a.md"), "a").unwrap();
        assert_eq!(s.scan(), vec![Change::Added("a.md".into())]);
        std::fs::write(d.join("a.md"), "aa").unwrap();
        assert_eq!(s.scan(), vec![Change::Changed("a.md".into())]);
        assert_eq!(s.get("a.md").unwrap().text, "aa");
        std::fs::remove_file(d.join("a.md")).unwrap();
        assert_eq!(s.scan(), vec![Change::Removed("a.md".into())]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn outside_rename_moves_the_card() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let p = s
            .create(
                "",
                "장보기 목록",
                "Untitled",
                Some(Card::new(7.0, 8.0, "azalea")),
            )
            .unwrap();
        std::fs::create_dir_all(d.join("집")).unwrap();
        std::fs::rename(d.join(&p), d.join("집/살 것.md")).unwrap();
        assert_eq!(
            s.scan(),
            vec![Change::Renamed(p.clone(), "집/살 것.md".into())]
        );
        let c = s.card("집/살 것.md").unwrap();
        assert_eq!((c.x, c.tint.as_str()), (7.0, "azalea"));
        assert!(s.card(&p).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn board_json_changed_outside_is_read_again() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let p = s
            .create("", "a", "Untitled", Some(Card::new(1.0, 1.0, "ocean")))
            .unwrap();
        assert!(!s.reload_changed_boards());
        let text = std::fs::read_to_string(d.join(".glasslet/board.json"))
            .unwrap()
            .replace("ocean", "forest")
            + " ";
        std::fs::write(d.join(".glasslet/board.json"), text).unwrap();
        assert!(s.reload_changed_boards());
        assert_eq!(s.card(&p).unwrap().tint, "forest");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn paths_stay_inside_and_odd_names_do_not_panic() {
        assert!(
            is_safe("업무/회의.md")
                && !is_safe("../x.md")
                && !is_safe("a/../../x")
                && !is_safe("/etc/x")
                && !is_safe("C:x")
                && !is_safe("a\\b")
        );
        let d = temp();
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a가"), "x").unwrap();
        std::fs::write(d.join("노트.MD"), "y").unwrap();
        let mut s = Store::open(&d).unwrap();
        assert_eq!(s.memos.len(), 1);
        assert!(s.purge("../../etc/passwd").is_err());
        assert!(s.restore("../x.md").is_err());
        assert!(s.abs("../x").starts_with(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn outside_change_is_noticed_before_a_save() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let p = s.create("", "mine", "Untitled", None).unwrap();
        assert!(!s.changed_on_disk(&p));
        // A sync writes between two scans (different size, so no clock games).
        std::fs::write(d.join(&p), "theirs, longer").unwrap();
        assert!(s.changed_on_disk(&p));
        assert_eq!(s.reload(&p).unwrap().text, "theirs, longer");
        assert!(!s.changed_on_disk(&p));
        s.write(&p, "mine again").unwrap();
        assert!(!s.changed_on_disk(&p));
        std::fs::remove_file(d.join(&p)).unwrap();
        assert!(s.changed_on_disk(&p));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rename_follows_title_and_card() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let p = s
            .create("", "장보기", "Untitled", Some(Card::new(5.0, 6.0, "ocean")))
            .unwrap();
        s.write(&p, "# 마트 목록\n우유").unwrap();
        let q = s.rename_for_title(&p, "Untitled").unwrap().unwrap();
        assert_eq!(q, "마트 목록.md");
        assert!(d.join("마트 목록.md").exists() && !d.join("장보기.md").exists());
        assert_eq!(s.card(&q).unwrap().x, 5.0);
        // Save as: a named copy elsewhere, the memo keeps its own file.
        let out = d.join("out");
        let copy = s.save_as(&q, &out, "마트: 목록", "memo").unwrap();
        assert_eq!(copy, out.join("마트 목록.md"));
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "# 마트 목록\n우유");
        assert_eq!(
            s.save_as(&q, &out, "마트: 목록", "memo").unwrap(),
            out.join("마트 목록 (2).md")
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trash_and_undo() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let p = s
            .create(
                "",
                "버릴 것",
                "Untitled",
                Some(Card::new(1.0, 2.0, "azalea")),
            )
            .unwrap();
        let t = s.trash(&p).unwrap();
        assert!(s.get(&p).is_none() && !d.join(&p).exists());
        assert_eq!(s.trash_list().len(), 1);
        let back = s.untrash(&t).unwrap();
        assert_eq!(back, p);
        assert_eq!(s.card(&p).unwrap().tint, "azalea");
        assert!(s.trash_list().is_empty());
        let t = s.trash(&p).unwrap();
        s.purge(&t.trash_path).unwrap();
        assert!(s.trash_list().is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trash_board_and_undo() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let b = s.new_board("", "업무", "Board").unwrap();
        let sub = s.new_board(&b, "회의", "Board").unwrap();
        let empty = s.new_board(&b, "빈 판", "Board").unwrap();
        let p = s
            .create(&b, "할 일", "Untitled", Some(Card::new(3.0, 4.0, "azalea")))
            .unwrap();
        let q = s.create(&sub, "안건", "Untitled", None).unwrap();
        let outside = s.create("", "밖", "Untitled", None).unwrap();
        s.board_mut(&b).bg = "ocean".into();
        s.save_board(&b).unwrap();
        assert_eq!(s.board_size(&b), (2, 2));
        assert!(s.trash_board("").is_err(), "the data folder itself");
        let t = s.trash_board(&b).unwrap();
        assert!(!t.kept);
        assert!(!d.join(&b).exists(), "folder left");
        assert!(s.boards == vec![String::new()]);
        assert_eq!(s.memos.len(), 1);
        assert!(s.get(&outside).is_some());
        assert_eq!(s.trash_list().len(), 2);
        // Undo: folders (the empty one too), colour, places and memos.
        assert_eq!(s.untrash_board(&t).unwrap().len(), 2);
        assert!(s.get(&p).is_some() && s.get(&q).is_some());
        assert!(s.boards.contains(&empty));
        assert_eq!(s.board_mut(&b).bg, "ocean");
        assert_eq!(s.card(&p).unwrap().tint, "azalea");
        assert!(s.trash_list().is_empty());
        // A file the app does not list keeps its folder.
        std::fs::write(d.join(&sub).join("사진.png"), b"png").unwrap();
        let t = s.trash_board(&b).unwrap();
        assert!(t.kept);
        assert!(d.join(&sub).join("사진.png").exists());
        assert!(!d.join(&p).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn move_between_boards() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let b = s.new_board("", "업무", "Board").unwrap();
        let p = s
            .create("", "회의", "Untitled", Some(Card::new(0.0, 0.0, "ocean")))
            .unwrap();
        let q = s.move_to(&p, &b).unwrap();
        assert_eq!(q, format!("업무/{p}"));
        assert!(s.card(&q).is_some() && s.card(&p).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn lossy_files_are_never_written() {
        let d = temp();
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("bin.md"), [0xff, 0xfe, b'a']).unwrap();
        let mut s = Store::open(&d).unwrap();
        assert!(s.get("bin.md").unwrap().lossy);
        assert!(s.write("bin.md", "x").is_err());
        assert_eq!(std::fs::read(d.join("bin.md")).unwrap(), [0xff, 0xfe, b'a']);
        let _ = std::fs::remove_dir_all(&d);
    }
}
