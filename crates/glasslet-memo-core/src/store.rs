//! The data folder: boards are folders, memos are `.md` files.
//!
//! Paths are relative to the root with `/` between parts ("업무/회의.md");
//! the root's own board is "". The app never rewrites a memo it did not
//! change: bytes go to disk exactly as they were typed.

use crate::board::{Board, Card};
use crate::lock;
use crate::names;
use glasslet_num::to_int;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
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
    #[must_use]
    pub fn board(&self) -> &str {
        parent_of(&self.path)
    }
    #[must_use]
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
    /// A locked memo's title is the line it shows (its text is sealed).
    #[must_use]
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

/// A key and what uses it ([`Store::key_uses`]).
#[derive(Clone, Debug)]
pub struct KeyUse {
    pub info: lock::KeyInfo,
    /// Locked memos (not in the trash) of this key.
    pub memos: usize,
    /// Password boards of this key.
    pub boards: Vec<String>,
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
    /// A write on the writing thread, and what came of the last one.
    saving: Option<Saving>,
    placing: Option<Placing>,
    /// `placed` found a board changed by someone else.
    relaid: bool,
    saved: Option<(String, io::Result<bool>)>,
}

/// "a/b/c.md" → "a/b"; "c.md" → "".
#[must_use]
pub fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

#[must_use]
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
#[must_use]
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
        .map_or(0, |d| to_int::<u64>(d.as_millis()))
}

/// What a scan sees: every memo file (path, time, size) and every board.
/// Made without the store, so a thread can make it.
pub struct Listing {
    pub files: Vec<(String, u64, u64)>,
    pub boards: Vec<String>,
}

/// Walk the data folder (hidden folders, `node_modules` and anything past
/// eight levels left out).
#[must_use]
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

/// A write on its way: the memo as it was, and the file's new time and size
/// (`None`: someone else changed it, nothing written).
#[derive(Debug)]
struct Saving {
    old: Memo,
    done: Receiver<io::Result<Option<(u64, u64)>>>,
}

/// A new memo's card on its way into its board's file: that file's stamp
/// before and after.
#[derive(Debug)]
struct Placing {
    folder: String,
    done: Receiver<io::Result<Placed>>,
}

type Placed = ((u64, u64), (u64, u64));

/// Puts a card in the board file as it is on the disk now, so whatever
/// someone else wrote there stays.
fn place(root: &Path, file: &Path, name: String, card: Card) -> io::Result<Placed> {
    let _lock = crate::write_lock(root)?;
    let before = file_stamp(file);
    let mut board = std::fs::read_to_string(file)
        .map(|t| Board::parse(&t))
        .unwrap_or_default();
    board.cards.insert(name, card);
    crate::write_atomic(file, &board.to_json())?;
    Ok((before, file_stamp(file)))
}

/// Writes `text` over the memo `was`, unless the file is another one by now:
/// its time and size, then its bytes.
fn write_over(root: &Path, abs: &Path, was: &Memo, text: &str) -> io::Result<Option<(u64, u64)>> {
    let _lock = crate::write_lock(root)?;
    let same = file_stamp(abs) == (was.modified, was.len)
        && std::fs::read(abs).is_ok_and(|b| b == was.text.as_bytes());
    if !same {
        return Ok(None);
    }
    crate::write_atomic(abs, text)?;
    Ok(Some(file_stamp(abs)))
}

impl Store {
    /// Open (and create) the data folder.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created.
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
            saving: None,
            placing: None,
            relaid: false,
            saved: None,
        };
        s.scan();
        Ok(s)
    }

    /// Keep the recovery public key on this device: `<state_memo>/
    /// recovery-pin` (Memo's state folder, never synced), so a synced header
    /// cannot swap it ([`lock::Vault::pin_to`]). One for the device, whatever
    /// the data folder is called or wherever it moves. The apps and the CLI
    /// call it; tests do not.
    pub fn pin_recovery(&mut self, state_memo: &Path) {
        self.vault.pin_to(state_memo.join("recovery-pin"));
    }

    /// The file system path of a relative one. A path that would leave the
    /// data folder (see [`is_safe`]) gives the root's own hidden app folder
    /// path joined with nothing usable: callers check [`is_safe`] first.
    #[must_use]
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
    fn locked_rename(&mut self, from: &Path, to: &Path) -> io::Result<()> {
        let _lock = self.write_lock()?;
        rename(from, to)
    }

    /// The data folder's write lock; a [`Store::write_later`] still running
    /// is taken in first.
    fn write_lock(&mut self) -> io::Result<glasslet_shell::paths::DirLock> {
        self.settle();
        self.placed(true);
        crate::write_lock(&self.root)
    }

    /// When the store last changed a file itself (a save, a move, the
    /// trash): the app's sync starts a little after it.
    #[must_use]
    pub fn touched(&self) -> std::time::Instant {
        self.touched
    }

    #[must_use]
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
        if started <= self.touched || self.saving() {
            return Vec::new();
        }
        self.apply(listing)
    }

    /// [`Store::scan`] with a [`list`] made elsewhere: only the files whose
    /// time or size changed are read here.
    pub fn apply(&mut self, listing: Listing) -> Vec<Change> {
        self.settle();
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
    #[must_use]
    pub fn name_for(&self, folder: &str, text: &str, fallback: &str) -> String {
        let stem = names::stem_from_title(&names::title_of(text), fallback);
        names::unique_name(&stem, ".md", |n| self.taken(folder, n))
    }

    /// Make a memo in `folder`, its file named by a new id (memos have no
    /// names; see [`Store::save_as`]). Its card takes `card` (place, tint),
    /// written on the writing thread: the new window does not wait for it,
    /// and `glasslet_shell::later::flush` does before the app ends.
    ///
    /// # Errors
    ///
    /// When the memo file cannot be written.
    pub fn create(
        &mut self,
        folder: &str,
        text: &str,
        _fallback: &str,
        card: Option<Card>,
    ) -> io::Result<String> {
        let path = self.create_at(folder, text, None, None)?;
        if let Some(c) = card {
            self.place_later(&path, c);
        }
        Ok(path)
    }

    /// Puts a new memo's card in its board, the file written later.
    fn place_later(&mut self, path: &str, card: Card) {
        let folder = parent_of(path).to_string();
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let board = self.board_mut(&folder);
        board.cards.insert(name.clone(), card.clone());
        let (root, file) = (self.root.clone(), self.board_file(&folder));
        let (tell, done) = channel();
        self.placing = Some(Placing { folder, done });
        self.touched = std::time::Instant::now();
        glasslet_shell::later::run(&file.clone(), move || {
            let _ = tell.send(place(&root, &file, name, card));
        });
    }

    /// Takes in a [`Store::place_later`] that ended (`wait`: until it does).
    fn placed(&mut self, wait: bool) {
        let Some(p) = self.placing.take() else { return };
        let r = if wait {
            p.done.recv().map_err(io::Error::other)
        } else {
            match p.done.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.placing = Some(p);
                    return;
                }
                r => r.map_err(io::Error::other),
            }
        };
        self.touched = std::time::Instant::now();
        // Not written: the card stays in memory, for the board's next save.
        let Ok(Ok((before, after))) = r else { return };
        if self.layout_stamps.get(&p.folder) == Some(&before) {
            self.layout_stamps.insert(p.folder, after);
        } else {
            // Someone else had changed the file: read again.
            self.layouts.remove(&p.folder);
            self.layout_stamps.remove(&p.folder);
            self.relaid = true;
        }
    }

    /// [`Store::create`] made at `at_ms` (an import keeps a note's own
    /// date): the id and the file's time say it. None: now.
    ///
    /// # Errors
    ///
    /// When the memo file or its board layout cannot be written, or a locked board refuses the text.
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
        let text = if self.board_locked(folder) {
            let key = self.key_at(&path);
            let show = self.show_title(&path);
            sealed = self
                .vault
                .encrypt_as(text, None, key.as_ref(), show)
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
        let t = UNIX_EPOCH + std::time::Duration::from_millis(to_int::<u64>(ms.max(0)));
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
        let _lock = self.write_lock()?;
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
    #[must_use]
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
        self.settle();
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
    ///
    /// # Errors
    ///
    /// When the file cannot be written, or the memo is locked and its key is not open.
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
        let show = self.show_title(path);
        self.vault
            .encrypt_as(text, Some(&old), None, show)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))
    }

    /// Whether a locked memo at `path` writes its `# title` line: not with
    /// `hideLockedTitles`, never in a password board.
    pub fn show_title(&mut self, path: &str) -> bool {
        !self.vault.hide_titles && self.board_key(parent_of(path)).is_none()
    }

    /// The key a new lock at `path` takes: its password board's, else the
    /// current one.
    fn key_at(&mut self, path: &str) -> Option<[u8; 16]> {
        self.board_key(parent_of(path))
            .or_else(|| self.vault.current())
    }

    /// Write `text` locked with the open key, whatever is on disk: a locked
    /// memo's window kept after its file went ("Keep mine").
    ///
    /// # Errors
    ///
    /// When the file cannot be written, or the key is not open.
    pub fn write_sealed(&mut self, path: &str, text: &str) -> io::Result<()> {
        let key = self.key_at(path);
        let show = self.show_title(path);
        let sealed = self
            .vault
            .encrypt_as(text, None, key.as_ref(), show)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
        self.write_file(path, &sealed)
    }

    /// A memo's text to read: a locked memo's opened with the keys open
    /// here.
    ///
    /// # Errors
    ///
    /// When the memo is not locked by a key that is open, or its text is damaged.
    pub fn plain(&mut self, path: &str) -> Result<String, lock::LockError> {
        let Some(m) = self.get(path) else {
            return Err(lock::LockError::Damaged);
        };
        if !m.locked {
            return Ok(m.text.clone());
        }
        let t = m.text.clone();
        self.vault.decrypt(&t)
    }

    /// A locked memo's text, to open the vault against (the password is
    /// checked on it). `None` when no memo here is locked.
    #[must_use]
    pub fn a_locked_text(&self) -> Option<&str> {
        self.memos
            .iter()
            .find(|m| m.locked)
            .map(|m| m.text.as_str())
    }

    /// Lock a memo: its text sealed with the open key, written, read back
    /// and opened again before it counts. On any doubt the plain file goes
    /// back as it was.
    ///
    /// # Errors
    ///
    /// When no key is open, the memo changed on disk, or the file cannot be written.
    pub fn lock(&mut self, path: &str) -> io::Result<()> {
        self.lock_with(path, None)
    }

    /// [`Store::lock`] with the key `key` (`None`: the board's or the
    /// current one).
    ///
    /// # Errors
    ///
    /// When the key is not open, the memo changed on disk, or the file cannot be written.
    pub fn lock_with(&mut self, path: &str, key: Option<[u8; 16]>) -> io::Result<()> {
        let key = key.or_else(|| self.key_at(path));
        let show = self.show_title(path);
        self.lock_as(path, key, show)
    }

    /// Unlock a memo for good: its plain text written back.
    ///
    /// # Errors
    ///
    /// When the key is not open, the memo changed on disk meanwhile, or the file cannot be written.
    pub fn unlock(&mut self, path: &str) -> io::Result<()> {
        if !self.get(path).is_some_and(|m| m.locked) {
            return Ok(());
        }
        let plain = self
            .plain(path)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
        let _lock = self.write_lock()?;
        if self.changed_on_disk(path) {
            return Err(io::Error::other("changed on disk; try again"));
        }
        self.write_file_locked(path, &plain)
    }

    /// Save a memo's text unless the file changed on disk since the store
    /// last read or wrote it: the check and the write happen under the
    /// data folder's write lock, so a sync cannot slip in between.
    /// `Ok(false)` = changed outside, nothing written.
    ///
    /// # Errors
    ///
    /// When the memo is locked and its key is not open, or the file cannot be written.
    pub fn write_checked(&mut self, path: &str, text: &str) -> io::Result<bool> {
        let text = &self.sealed(path, text)?;
        let _lock = self.write_lock()?;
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

    /// [`Store::write_checked`] on the writing thread. The store has the new
    /// text at once, and the old one again if it could not be written;
    /// [`Store::saved`] tells. One at a time: another waits for it.
    ///
    /// # Errors
    ///
    /// When the memo is locked and its key is not open, or was not UTF-8.
    pub fn write_later(&mut self, path: &str, text: &str) -> io::Result<()> {
        self.settle();
        let text = self.sealed(path, text)?;
        let Some(i) = self.index(path) else {
            return Err(io::ErrorKind::NotFound.into());
        };
        let m = &mut self.memos[i];
        let old = m.clone();
        m.locked = lock::is_locked(&text);
        m.text.clone_from(&text);
        self.touched = std::time::Instant::now();
        let (root, abs, was) = (self.root.clone(), self.abs(path), old.clone());
        let (tell, done) = channel();
        self.saving = Some(Saving { old, done });
        glasslet_shell::later::run(&abs.clone(), move || {
            let _ = tell.send(write_over(&root, &abs, &was, &text));
        });
        Ok(())
    }

    /// A [`Store::write_later`] is on its way to the disk.
    #[must_use]
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    /// Wait for the [`Store::write_later`] still running.
    pub fn settle(&mut self) {
        if let Some(s) = self.saving.take() {
            let r = s.done.recv();
            self.wrote(s.old, r.unwrap_or_else(|e| Err(io::Error::other(e))));
        }
    }

    /// The memo a [`Store::write_later`] wrote, once it ended, and what
    /// [`Store::write_checked`] would have said.
    pub fn saved(&mut self) -> Option<(String, io::Result<bool>)> {
        if let Some(s) = self.saving.take() {
            match s.done.try_recv() {
                Err(TryRecvError::Empty) => self.saving = Some(s),
                r => self.wrote(s.old, r.unwrap_or_else(|e| Err(io::Error::other(e)))),
            }
        }
        self.saved.take()
    }

    fn wrote(&mut self, old: Memo, r: io::Result<Option<(u64, u64)>>) {
        self.touched = std::time::Instant::now();
        let path = old.path.clone();
        if let Some(i) = self.index(&path) {
            match r {
                Ok(Some((modified, len))) => {
                    self.memos[i].modified = modified;
                    self.memos[i].len = len;
                }
                _ => self.memos[i] = old,
            }
        }
        self.memos.sort_by(|a, b| {
            b.modified
                .cmp(&a.modified)
                .then_with(|| a.path.cmp(&b.path))
        });
        self.saved = Some((path, r.map(|w| w.is_some())));
    }

    /// "Save as": a copy of the memo as `<name>.md` in `dir` (a free name
    /// there; Windows-safe). The memo itself keeps its id file.
    /// A locked memo is saved as its plain text only with its lock open
    /// (a copy asked for by name, as a share).
    ///
    /// # Errors
    ///
    /// When there is no such memo, it cannot be opened, or the target file cannot be written.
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
    ///
    /// # Errors
    ///
    /// When the file cannot be moved.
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
    ///
    /// # Errors
    ///
    /// When the memo cannot be moved into the folder.
    pub fn move_to(&mut self, path: &str, folder: &str) -> io::Result<String> {
        self.move_to_as(path, folder, false)
    }

    /// [`Store::move_to`]; `reseal`: a memo locked with another key goes
    /// into a password board sealed with the board's key (else refused).
    ///
    /// # Errors
    ///
    /// When the memo cannot be moved into the folder, or cannot be sealed for the target board.
    pub fn move_to_as(&mut self, path: &str, folder: &str, reseal: bool) -> io::Result<String> {
        if parent_of(path) == folder {
            return Ok(path.into());
        }
        let name = path.rsplit('/').next().unwrap_or(path);
        let stem = stem_of(name);
        let new_name = names::unique_name(names::base_stem(stem), ".md", |n| self.taken(folder, n));
        let to = join(folder, &new_name);
        let board_key = self.board_key(folder);
        let show = !self.vault.hide_titles && board_key.is_none();
        let (locked, lossy, text) = match self.get(path) {
            Some(m) => (m.locked, m.lossy, m.text.clone()),
            None => return Err(io::Error::new(io::ErrorKind::NotFound, "no such memo")),
        };
        let denied = |e: lock::LockError| io::Error::new(io::ErrorKind::PermissionDenied, e);
        // Into a locked board: locked there (refused while its key is shut).
        let lock_there =
            (self.board_mut(folder).locked || board_key.is_some()) && !locked && !lossy;
        let other_key = locked
            && board_key.is_some_and(|k| {
                lock::key_id(&text) != Some(k) || !self.vault.is_current_as(&text, false)
            });
        if other_key && !reseal && board_key.is_some_and(|k| lock::key_id(&text) != Some(k)) {
            return Err(denied(lock::LockError::NoKey));
        }
        if (lock_there || other_key) && board_key.is_some_and(|k| !self.vault.is_key_open(&k)) {
            return Err(denied(lock::LockError::Closed));
        }
        if lock_there && !self.vault.is_open() {
            return Err(denied(lock::LockError::Closed));
        }
        // Locked where it is, then moved: the board never holds its text
        // in the clear (nor its title), and a failed move leaves it locked.
        if lock_there {
            self.lock_as(path, board_key.or_else(|| self.vault.current()), show)?;
        } else if other_key && let Some(k) = board_key {
            self.reseal_as(path, k, false)?;
        }
        self.move_file(path, &to)?;
        Ok(to)
    }

    /// Whether a board is locked (its memos and new ones locked).
    pub fn board_locked(&mut self, folder: &str) -> bool {
        let b = self.board_mut(folder);
        b.locked || b.lock_key.is_some()
    }

    /// A password board's check text (a locked empty memo of its key).
    pub fn board_check(&mut self, folder: &str) -> Option<String> {
        self.board_mut(folder)
            .lock_key
            .clone()
            .and_then(|b| lock::check_from_b64(&b))
    }

    /// A password board's key id (MEMO-LOCK-KEYS §3).
    pub fn board_key(&mut self, folder: &str) -> Option<[u8; 16]> {
        self.board_check(folder).and_then(|t| lock::key_id(&t))
    }

    /// A password board whose key is shut: its window is covered.
    pub fn board_shut(&mut self, folder: &str) -> bool {
        self.board_key(folder)
            .is_some_and(|k| !self.vault.is_key_open(&k))
    }

    /// Open a password board's key with its password.
    ///
    /// # Errors
    ///
    /// When the board is not locked or the password is wrong.
    pub fn open_board(
        &mut self,
        folder: &str,
        password: &str,
    ) -> Result<lock::KeyInfo, lock::LockError> {
        let t = self.board_check(folder).ok_or(lock::LockError::Damaged)?;
        self.vault.open_with_password(password, &t)
    }

    /// Open a password board's key with the recovery key.
    ///
    /// # Errors
    ///
    /// When the board is not locked or the recovery key is wrong.
    pub fn open_board_by_recovery(
        &mut self,
        folder: &str,
        recovery: &str,
    ) -> Result<lock::KeyInfo, lock::LockError> {
        let t = self.board_check(folder).ok_or(lock::LockError::Damaged)?;
        self.vault.open_with_recovery(recovery, &t)
    }

    /// Lock or unlock a board: each memo of it (not of its sub-boards) and
    /// the flag. Locking writes the flag first (new memos lock from then
    /// on); unlocking writes it last, once every memo is plain, so a failure
    /// leaves the board locked (its plain memos lock again later).
    /// Unlocking a password board makes plain its key's memos only (and
    /// needs that key open); memos of other keys stay locked.
    ///
    /// # Errors
    ///
    /// When the key is not open, a file cannot be sealed, or a file cannot be written.
    pub fn lock_board(&mut self, folder: &str, on: bool) -> io::Result<usize> {
        let denied = |e| io::Error::new(io::ErrorKind::PermissionDenied, e);
        if on && !self.vault.is_open() {
            return Err(denied(lock::LockError::Closed));
        }
        let key = self.board_key(folder);
        if !on && key.is_some_and(|k| !self.vault.is_key_open(&k)) {
            return Err(denied(lock::LockError::Closed));
        }
        if on {
            self.board_mut(folder).locked = true;
            self.save_board(folder)?;
        }
        let paths: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.board() == folder && m.locked != on && !m.lossy)
            .filter(|m| on || key.is_none() || lock::key_id(&m.text) == key)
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
            let b = self.board_mut(folder);
            b.locked = false;
            b.lock_key = None;
            self.save_board(folder)?;
        }
        Ok(paths.len())
    }

    /// Make `folder` a password board of the open key `key`: its check in
    /// `board.json` first, then its plain memos locked and its memos of
    /// other open keys (or with a title line) sealed again with `key`.
    /// (done, left): left = memos of keys not open here, or failed.
    ///
    /// # Errors
    ///
    /// When the key is not open, the board check cannot be written, or a file cannot be written.
    pub fn lock_board_with(&mut self, folder: &str, key: [u8; 16]) -> io::Result<(usize, usize)> {
        let check = self
            .vault
            .key_check(&key)
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
        let b64 = lock::check_to_b64(&check).ok_or_else(|| io::Error::other("check"))?;
        {
            let b = self.board_mut(folder);
            b.locked = true;
            b.lock_key = Some(b64);
        }
        self.save_board(folder)?;
        let paths: Vec<(String, bool)> = self
            .memos
            .iter()
            .filter(|m| m.board() == folder && !m.lossy)
            .filter(|m| {
                !m.locked
                    || lock::key_id(&m.text) != Some(key)
                    || !self.vault.is_current_as(&m.text, false)
            })
            .map(|m| (m.path.clone(), m.locked))
            .collect();
        let (mut done, mut left) = (0, 0);
        for (p, locked) in paths {
            let r = if locked {
                self.reseal_as(&p, key, false)
            } else {
                self.lock_as(&p, Some(key), false)
            };
            match r {
                Ok(()) => done += 1,
                Err(_) => left += 1,
            }
        }
        Ok((done, left))
    }

    /// Plain memos in locked boards (put there by a sync or an older app),
    /// locked now when the board's key is open. The paths locked.
    pub fn lock_strays(&mut self) -> Vec<String> {
        if !self.vault.is_open() {
            return Vec::new();
        }
        let boards: Vec<String> = self.boards.clone();
        let mut done = Vec::new();
        for b in boards {
            if !self.board_locked(&b) {
                continue;
            }
            let key = self.board_key(&b);
            if key.is_some_and(|k| !self.vault.is_key_open(&k)) {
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

    /// Memos of a password board locked with another key (a sync, an older
    /// app, a conflict copy): shown as "other key", sealed again only when
    /// a person says so.
    pub fn other_key_memos(&mut self, folder: &str) -> Vec<String> {
        let Some(key) = self.board_key(folder) else {
            return Vec::new();
        };
        self.memos
            .iter()
            .filter(|m| m.board() == folder && m.locked && lock::key_id(&m.text) != Some(key))
            .map(|m| m.path.clone())
            .collect()
    }

    /// Locked v1 memos whose key is not open yet (another device made it
    /// with the same app password): opened with `password` where it fits,
    /// one try per key id. How many keys opened. v2 keys never open by
    /// another key's password.
    pub fn open_rest(&mut self, password: &str) -> usize {
        let mut texts: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.locked)
            .map(|m| m.text.clone())
            .collect();
        texts.extend(
            self.trash_list()
                .into_iter()
                .filter(|it| lock::is_locked(&it.text))
                .map(|it| it.text),
        );
        let mut tried: Vec<[u8; 16]> = Vec::new();
        let mut n = 0;
        for t in texts {
            let Some(info) = lock::key_info(&t) else {
                continue;
            };
            if info.v2 || tried.contains(&info.id) || self.vault.is_key_open(&info.id) {
                continue;
            }
            tried.push(info.id);
            if self.vault.open_with_password(password, &t).is_ok() {
                n += 1;
            }
        }
        n
    }

    /// One locked text of each key the folder uses (memos, the trash,
    /// password boards' checks), first seen first.
    fn key_texts(&mut self) -> Vec<(lock::KeyInfo, String)> {
        let mut texts: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.locked)
            .map(|m| m.text.clone())
            .collect();
        texts.extend(
            self.trash_list()
                .into_iter()
                .filter(|it| lock::is_locked(&it.text))
                .map(|it| it.text),
        );
        let boards: Vec<String> = self.boards.clone();
        texts.extend(boards.iter().filter_map(|b| self.board_check(b)));
        let mut out: Vec<(lock::KeyInfo, String)> = Vec::new();
        for t in texts {
            if let Some(info) = lock::key_info(&t)
                && !out.iter().any(|(i, _)| i.id == info.id)
            {
                out.push((info, t));
            }
        }
        out
    }

    /// Open, with `password`, the first key of the folder not open yet that
    /// it opens (one Argon2 run per key tried); a key open already that it
    /// opens is returned without a run. [`lock::LockError::Wrong`] when none.
    ///
    /// # Errors
    ///
    /// `LockError::NoKey` when no key is known here, `LockError::Wrong` when the password opens none.
    pub fn open_by_password(&mut self, password: &str) -> Result<lock::KeyInfo, lock::LockError> {
        let keys = self.key_texts();
        if keys.is_empty() {
            return Err(lock::LockError::NoKey);
        }
        for (info, _) in keys.iter().filter(|(i, _)| self.vault.is_key_open(&i.id)) {
            if self.vault.password_opens(&info.id, password) {
                return Ok(info.clone());
            }
        }
        for (info, t) in &keys {
            if !self.vault.is_key_open(&info.id)
                && self.vault.open_with_password(password, t).is_ok()
            {
                return Ok(info.clone());
            }
        }
        Err(lock::LockError::Wrong)
    }

    /// Open every key of the folder that the recovery key opens (one
    /// recovery key opens every v2 key; a v1 key has its own). How many
    /// opened; [`lock::LockError::Wrong`] when none.
    ///
    /// # Errors
    ///
    /// `LockError::NoKey` when no key is known here, `LockError::Wrong` when the recovery key opens none.
    pub fn open_by_recovery(&mut self, recovery: &str) -> Result<usize, lock::LockError> {
        let keys = self.key_texts();
        if keys.is_empty() {
            return Err(lock::LockError::NoKey);
        }
        let mut n = 0;
        for (info, t) in &keys {
            if !self.vault.is_key_open(&info.id)
                && self.vault.open_with_recovery(recovery, t).is_ok()
            {
                n += 1;
            }
        }
        if n == 0 {
            return Err(lock::LockError::Wrong);
        }
        Ok(n)
    }

    /// The folder has a v2 key: a new password joins its recovery key.
    pub fn has_v2_key(&mut self) -> bool {
        self.key_texts().iter().any(|(i, _)| i.v2)
    }

    /// Lock `path` (plain) with `key`, the title line shown or not.
    fn lock_as(&mut self, path: &str, key: Option<[u8; 16]>, show: bool) -> io::Result<()> {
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
        let sealed = self
            .vault
            .encrypt_as(&plain, None, key.as_ref(), show)
            .map_err(refuse)?;
        if self.vault.decrypt(&sealed).map_err(refuse)? != plain {
            return Err(refuse(lock::LockError::Damaged));
        }
        let _lock = self.write_lock()?;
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

    /// Seal a locked memo again with the open key `key` (split, merge,
    /// password change, moves into a password board). Its old key must be
    /// open; the file must not have changed outside meanwhile.
    ///
    /// # Errors
    ///
    /// When there is no such memo, the old key is not open, the file changed on disk, or it cannot be written.
    pub fn reseal_as(&mut self, path: &str, key: [u8; 16], show: bool) -> io::Result<()> {
        let denied = |e| io::Error::new(io::ErrorKind::PermissionDenied, e);
        let Some(m) = self.get(path) else {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such memo"));
        };
        if !m.locked {
            return self.lock_as(path, Some(key), show);
        }
        let old = m.text.clone();
        let plain = self.vault.decrypt(&old).map_err(denied)?;
        let sealed = self
            .vault
            .encrypt_as(&plain, None, Some(&key), show)
            .map_err(denied)?;
        if self.vault.decrypt(&sealed).ok().as_deref() != Some(plain.as_str()) {
            return Err(denied(lock::LockError::Damaged));
        }
        let _lock = self.write_lock()?;
        if self.changed_on_disk(path) || std::fs::read(self.abs(path))? != old.as_bytes() {
            return Err(io::Error::other("changed on disk"));
        }
        self.write_file_locked(path, &sealed)
    }

    /// Seal memos again with the open key `to` (split, merge). (done,
    /// failed).
    pub fn reseal_to(&mut self, paths: &[String], to: [u8; 16]) -> (usize, usize) {
        let (mut done, mut failed) = (0, 0);
        for p in paths {
            let show = self.show_title(p);
            match self.reseal_as(p, to, show) {
                Ok(()) => done += 1,
                Err(_) => failed += 1,
            }
        }
        (done, failed)
    }

    /// A new password for the open key `id` (MEMO-LOCK-KEYS §6): a new key
    /// with the same name, and every memo, memo in the trash and password
    /// board of the old key moved to it. (the new key, done, failed).
    /// Failed files still open by the old password.
    ///
    /// # Errors
    ///
    /// When the key `id` is not open or the password cannot derive a key.
    pub fn change_password(
        &mut self,
        id: &[u8; 16],
        password: &str,
        new_recovery: bool,
    ) -> Result<(lock::NewKey, usize, usize), lock::LockError> {
        self.change_password_with(id, password, new_recovery, lock::PASSWORD_COST)
    }

    pub(crate) fn change_password_with(
        &mut self,
        id: &[u8; 16],
        password: &str,
        new_recovery: bool,
        cost: (u32, u32, u32),
    ) -> Result<(lock::NewKey, usize, usize), lock::LockError> {
        let k = self
            .vault
            .change_password_with(id, password, new_recovery, cost)?;
        let to = k.id;
        let paths: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.locked && lock::key_id(&m.text) == Some(*id))
            .map(|m| m.path.clone())
            .collect();
        let (mut done, mut failed) = self.reseal_to(&paths, to);
        let boards: Vec<String> = self.boards.clone();
        for b in boards {
            if self.board_key(&b) == Some(*id) {
                match self.lock_board_with(&b, to) {
                    Ok((d, _)) => done += d,
                    Err(_) => failed += 1,
                }
            }
        }
        let root = self.trash_root();
        for it in self.trash_list() {
            if lock::key_id(&it.text) != Some(*id) {
                continue;
            }
            let show = !self.vault.hide_titles && !lock::title(&it.text).is_empty();
            match self.reseal_trash(&root, &it, Some(to), show) {
                Ok(()) => done += 1,
                Err(_) => failed += 1,
            }
        }
        Ok((k, done, failed))
    }

    fn reseal_trash(
        &mut self,
        root: &Path,
        it: &TrashItem,
        key: Option<[u8; 16]>,
        show: bool,
    ) -> io::Result<()> {
        self.vault
            .decrypt(&it.text)
            .and_then(|plain| {
                let s = match key {
                    Some(k) => self.vault.encrypt_as(&plain, None, Some(&k), show)?,
                    None => self.vault.encrypt_as(&plain, Some(&it.text), None, show)?,
                };
                (self.vault.decrypt(&s).ok().as_deref() == Some(plain.as_str()))
                    .then_some(s)
                    .ok_or(lock::LockError::Damaged)
            })
            .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))
            .and_then(|s| {
                let _lock = self.write_lock()?;
                // Purged, restored or changed meanwhile: left alone.
                let f = root.join(&it.path);
                if std::fs::read(&f)? != it.text.as_bytes() {
                    return Err(io::Error::other("changed on disk"));
                }
                crate::write_atomic(&f, &s)
            })
    }

    /// Every key the folder uses (memos, the trash, password boards): its
    /// info, how many memos, and the boards it guards. No secret.
    pub fn key_uses(&mut self) -> Vec<KeyUse> {
        let mut out: Vec<KeyUse> = Vec::new();
        let mut add = |info: lock::KeyInfo, memo: bool, board: Option<String>| {
            let i = if let Some(i) = out.iter().position(|u| u.info.id == info.id) {
                i
            } else {
                out.push(KeyUse {
                    info,
                    memos: 0,
                    boards: Vec::new(),
                });
                out.len() - 1
            };
            out[i].memos += usize::from(memo);
            if let Some(b) = board {
                out[i].boards.push(b);
            }
        };
        for m in self.memos.iter().filter(|m| m.locked) {
            if let Some(i) = lock::key_info(&m.text) {
                add(i, true, None);
            }
        }
        for it in self.trash_list() {
            if let Some(i) = lock::key_info(&it.text) {
                add(i, false, None);
            }
        }
        let boards: Vec<String> = self.boards.clone();
        let checks: Vec<(String, String)> = boards
            .into_iter()
            .filter_map(|b| self.board_check(&b).map(|t| (b, t)))
            .collect();
        for (b, t) in checks {
            if let Some(i) = lock::key_info(&t) {
                add(i, false, Some(b));
            }
        }
        out
    }

    /// Write again every locked memo (and locked memo in the trash) whose
    /// key is open and whose file is not as a write now would make it: after
    /// a key rename or the title setting. (rewritten, failed).
    pub fn reseal_all(&mut self) -> (usize, usize) {
        let (mut done, mut failed) = (0, 0);
        // A locked memo whose key is not open is not written: a failure.
        failed += self
            .memos
            .iter()
            .filter(|m| m.locked && !m.lossy && !self.vault.opens(&m.text))
            .count();
        let open: Vec<(String, String)> = self
            .memos
            .iter()
            .filter(|m| m.locked && self.vault.opens(&m.text))
            .map(|m| (m.path.clone(), m.text.clone()))
            .collect();
        for (p, text) in open {
            let show = self.show_title(&p);
            if self.vault.is_current_as(&text, show) {
                continue;
            }
            let Some(key) = lock::key_id(&text) else {
                failed += 1;
                continue;
            };
            match self.reseal_as(&p, key, show) {
                Ok(()) => done += 1,
                Err(_) => failed += 1,
            }
        }
        let root = self.trash_root();
        for it in self.trash_list() {
            if !lock::is_locked(&it.text) || !self.vault.opens(&it.text) {
                continue;
            }
            let show = !self.vault.hide_titles && !lock::title(&it.text).is_empty();
            if self.vault.is_current_as(&it.text, show) {
                continue;
            }
            match self.reseal_trash(&root, &it, None, show) {
                Ok(()) => done += 1,
                Err(_) => failed += 1,
            }
        }
        (done, failed)
    }

    /// Make a board: a folder under `parent`.
    ///
    /// # Errors
    ///
    /// When the folder cannot be created.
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
    ///
    /// # Errors
    ///
    /// When the board path is unsafe, or the folder cannot be renamed.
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
    ///
    /// # Errors
    ///
    /// When the path is unsafe, the trash cannot be created, or the file cannot be moved.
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
    #[must_use]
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
    ///
    /// # Errors
    ///
    /// When the folder is not a known board, or a file in it cannot be moved to the trash.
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
    ///
    /// # Errors
    ///
    /// When a path is unsafe, or a folder or layout cannot be written back.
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
    ///
    /// # Errors
    ///
    /// When the memo cannot be restored or its card cannot be saved.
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
    #[must_use]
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
    ///
    /// # Errors
    ///
    /// When the path is unsafe or the file cannot be moved back.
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
    ///
    /// # Errors
    ///
    /// When the path is unsafe or the file cannot be removed.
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
    ///
    /// # Panics
    ///
    /// Never in practice: the layout is inserted just before it is read back.
    pub fn board_mut(&mut self, folder: &str) -> &mut Board {
        self.placed(true);
        self.layout(folder)
    }

    /// A board's layout, to look at only: a new card still being written is
    /// not waited for.
    pub fn board(&mut self, folder: &str) -> &Board {
        self.layout(folder)
    }

    fn layout(&mut self, folder: &str) -> &mut Board {
        self.placed(false);
        // Changed on disk since (a sync, the CLI): read it again first, so
        // a change here lands on top of theirs instead of undoing it. While
        // a new card is written, what is in memory is the newest.
        if self.placing.as_ref().is_none_or(|p| p.folder != folder)
            && self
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
    ///
    /// # Errors
    ///
    /// When the layout cannot be written.
    pub fn sync_board(&mut self, folder: &str, tint: &str) -> io::Result<()> {
        let names: Vec<String> = self
            .memos
            .iter()
            .filter(|m| m.board() == folder)
            .map(|m| m.name().to_string())
            .collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if self.layout(folder).sync(&refs, tint) {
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
        self.placed(false);
        let writing = self.placing.as_ref().map(|p| p.folder.as_str());
        let stale: Vec<String> = self
            .layout_stamps
            .iter()
            .filter(|(f, _)| writing != Some(f.as_str()))
            .filter(|(f, st)| file_stamp(&self.board_file(f)) != **st)
            .map(|(f, _)| f.clone())
            .collect();
        for f in &stale {
            self.layouts.remove(f);
            self.layout_stamps.remove(f);
        }
        std::mem::take(&mut self.relaid) || !stale.is_empty()
    }

    /// Write a board's layout file from the layout in memory.
    ///
    /// # Errors
    ///
    /// When the write lock cannot be taken or the layout cannot be written.
    pub fn save_board(&mut self, folder: &str) -> io::Result<()> {
        let _lock = self.write_lock()?;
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
        self.layout(&folder).cards.get(&name).cloned()
    }

    /// Change a memo's card (made at a free place when missing) and save.
    ///
    /// # Errors
    ///
    /// When the layout cannot be written.
    ///
    /// # Panics
    ///
    /// Never in practice: the card is inserted just before it is read back.
    pub fn update_card(&mut self, path: &str, edit: impl FnOnce(&mut Card)) -> io::Result<()> {
        let folder = parent_of(path).to_string();
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let board = self.board_mut(&folder);
        if !board.cards.contains_key(&name) {
            let (x, y) = board.free_spot(4);
            let top = board.top_z() + 1;
            let mut card = Card::new(x, y, crate::DEFAULT_TINT);
            card.z = top;
            board.cards.insert(name.clone(), card);
        }
        edit(board.cards.get_mut(&name).expect("just made"));
        self.save_board(&folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const FAST: (u32, u32, u32) = (64, 1, 1);

    /// This test's data folder, gone at its end.
    struct Tmp(PathBuf);

    impl Tmp {
        fn new() -> Tmp {
            static ONCE: std::sync::Once = std::sync::Once::new();
            let base = std::env::temp_dir().join(format!("glasslet-memo-{}", std::process::id()));
            ONCE.call_once(|| {
                // SAFETY: set once before any test takes a write lock; the
                // locks stay out of the real state folder.
                unsafe { std::env::set_var("GLASSLET_STATE_DIR", base.join("state")) };
            });
            let dir = base.join(format!("{:?}", std::thread::current().id()));
            fs::create_dir_all(&dir).unwrap();
            Tmp(dir)
        }
        fn open(&self) -> Store {
            Store::open(&self.0).unwrap()
        }
        fn put(&self, rel: &str, bytes: impl AsRef<[u8]>) {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, bytes).unwrap();
        }
        fn read(&self, rel: &str) -> String {
            fs::read_to_string(self.0.join(rel)).unwrap()
        }
        fn has(&self, rel: &str) -> bool {
            self.0.join(rel).exists()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn memo(s: &mut Store, board: &str, text: &str) -> String {
        s.create(board, text, "Untitled", None).unwrap()
    }

    fn opens(password: &str, text: &str) -> bool {
        lock::Vault::with_password(password, text).is_ok()
    }

    #[test]
    fn a_new_memos_card_lands_on_an_outside_board_change() {
        let t = Tmp::new();
        let (mut s, mut cli) = (t.open(), t.open());
        let card = |x| Some(Card::new(x, 0.0, "azalea"));
        let mine = s.create("", "", "", card(10.0)).unwrap();
        glasslet_shell::later::flush();
        // The app has not looked at that write yet when the CLI adds one.
        let theirs = cli.create_at("", "cli", card(20.0), None).unwrap();
        let last = s.create("", "", "", card(30.0)).unwrap();
        glasslet_shell::later::flush();
        s.placed(true);
        let mut again = t.open();
        for (p, x) in [(mine, 10.0), (theirs, 20.0), (last, 30.0)] {
            assert_eq!(again.card(&p).map(|c| c.x), Some(x), "{p}");
        }
    }

    #[test]
    fn a_later_write_never_covers_an_outside_change_and_is_waited_for() {
        let t = Tmp::new();
        let mut s = t.open();
        let p = memo(&mut s, "", "one");
        s.write_later(&p, "two").unwrap();
        // The store shows it at once; what touches the files waits for it.
        assert_eq!(s.get(&p).unwrap().text, "two");
        s.write(&p, "three").unwrap();
        assert!(!s.saving() && matches!(s.saved(), Some((_, Ok(true)))));
        assert_eq!(fs::read_to_string(s.abs(&p)).unwrap(), "three");
        assert!(s.scan().is_empty(), "no change from outside");
        fs::write(s.abs(&p), "from the CLI").unwrap();
        s.write_later(&p, "four").unwrap();
        s.settle();
        assert!(matches!(s.saved(), Some((_, Ok(false)))));
        assert_eq!(s.get(&p).unwrap().text, "three");
        assert_eq!(s.scan(), vec![Change::Changed(p.clone())]);
        assert_eq!(s.get(&p).unwrap().text, "from the CLI");
    }

    #[test]
    fn keys_split_merge_and_change() {
        let d = Tmp::new();
        let mut s = d.open();
        let first = memo(&mut s, "", "# 하나\n");
        let second = memo(&mut s, "", "# 둘\n");
        let made = lock::Vault::create_with("one", FAST).unwrap();
        let rec = made.recovery;
        s.vault = made.vault;
        let one = s.vault.current().unwrap();
        s.lock(&first).unwrap();
        s.lock(&second).unwrap();
        // Split: a password of its own; one recovery key for both.
        let two = s.vault.new_key_with("two", "카드", false, FAST).unwrap().id;
        assert_eq!(s.reseal_to(std::slice::from_ref(&second), two), (1, 0));
        let text = d.read(&second);
        assert!(!opens("one", &text) && opens("two", &text));
        assert!(lock::Vault::with_recovery(&rec, &text).is_ok());
        assert_eq!(s.key_uses().len(), 2);
        // A new password is a new key id; a memo in the trash moves to it too.
        s.trash(&first).unwrap();
        let (new, done, failed) = s.change_password_with(&one, "uno", false, FAST).unwrap();
        assert_eq!((done, failed), (1, 0));
        assert_ne!(new.id, one);
        let text = &s.trash_list()[0].text;
        assert!(opens("uno", text) && !opens("one", text));
        // Merge: back under the new key.
        assert_eq!(s.reseal_to(std::slice::from_ref(&second), new.id), (1, 0));
        assert!(opens("uno", &d.read(&second)));
        // Hidden, its memos are shut; its password or the recovery key opens it.
        s.vault.forget(&new.id);
        assert!(s.plain(&second).is_err());
        assert_eq!(s.open_by_password("x").err(), Some(lock::LockError::Wrong));
        assert_eq!(s.open_by_password("uno").unwrap().id, new.id);
        assert!(s.plain(&second).is_ok());
        s.vault = lock::Vault::default();
        assert_eq!(s.open_by_recovery(&rec).unwrap(), 1);
        assert!(s.vault.is_key_open(&new.id));
    }

    #[test]
    fn password_board() {
        let d = Tmp::new();
        let mut s = d.open();
        s.vault = lock::Vault::create_with("app", FAST).unwrap().vault;
        let app = s.vault.current().unwrap();
        s.new_board("", "금고", "").unwrap();
        let plain = memo(&mut s, "금고", "# 은행\n1234");
        let other = memo(&mut s, "", "# 다른\nx");
        s.lock(&other).unwrap();
        let key = s.vault.new_key_with("b", "금고", false, FAST).unwrap().id;
        assert_eq!(s.lock_board_with("금고", key).unwrap(), (1, 0));
        s.vault.set_current(&app);
        let new = memo(&mut s, "금고", "# 새\n5");
        // A memo of another key moves in only when resealed.
        assert!(s.move_to(&other, "금고").is_err());
        let moved = s.move_to_as(&other, "금고", true).unwrap();
        // All of them: the board key, no title line.
        for p in [&plain, &new, &moved] {
            let text = d.read(p);
            assert_eq!(lock::key_id(&text), Some(key), "{p}");
            assert_eq!(lock::title(&text), "", "{p}");
        }
        // Another start: shut until its password; another open key does not
        // let a memo in.
        let app_memo = memo(&mut s, "", "# 앱\ny");
        s.lock_with(&app_memo, Some(app)).unwrap();
        let mut o = d.open();
        assert!(o.board_shut("금고"));
        o.vault = lock::Vault::with_password("app", &d.read(&app_memo)).unwrap();
        assert!(o.create("금고", "x", "", None).is_err());
        assert!(o.move_to(&app_memo, "금고").is_err());
        assert!(o.open_board("금고", "app").is_err());
        o.open_board("금고", "b").unwrap();
        assert_eq!(o.plain(&plain).unwrap(), "# 은행\n1234");
        // A memo of another key put there from outside stays locked when the
        // board is unlocked.
        let mut apart = lock::Vault::create_with("x", FAST).unwrap().vault;
        d.put("금고/stray.md", apart.encrypt("s", None).unwrap());
        o.scan();
        assert_eq!(o.other_key_memos("금고"), ["금고/stray.md"]);
        assert!(o.lock_board("금고", false).is_ok());
        assert!(!o.board_locked("금고"));
        assert!(o.get("금고/stray.md").unwrap().locked);
    }

    #[test]
    fn titles_and_legacy_board_lock() {
        let d = Tmp::new();
        let mut s = d.open();
        s.vault = lock::Vault::create_with("old", FAST).unwrap().vault;
        let a = memo(&mut s, "", "# 통장\n번호 1\n");
        let b = memo(&mut s, "", "# 카드\n번호 2\n");
        s.lock(&a).unwrap();
        s.lock(&b).unwrap();
        s.trash(&a).unwrap();
        // Hidden titles: the title line goes, in the trash too; the text stays.
        s.vault.hide_titles = true;
        assert_eq!(s.reseal_all(), (2, 0));
        assert_eq!(lock::title(&d.read(&b)), "");
        assert_eq!(s.plain(&b).unwrap(), "# 카드\n번호 2\n");
        // Shown again: it comes back (the trash's stays hidden).
        s.vault.hide_titles = false;
        assert_eq!(s.reseal_all(), (1, 0));
        assert_eq!(lock::title(&d.read(&b)), "카드");
        // A locked board without a password of its own: its memos lock, new
        // and moved ones too.
        s.new_board("", "금고", "").unwrap();
        let plain = memo(&mut s, "", "plain");
        let inside = memo(&mut s, "금고", "inside");
        assert_eq!(s.lock_board("금고", true).unwrap(), 1);
        let new = memo(&mut s, "금고", "new one");
        let moved = s.move_to(&plain, "금고").unwrap();
        for p in [&inside, &new, &moved] {
            assert!(lock::is_locked(&d.read(p)), "{p}");
        }
        // A shut lock refuses new memos there.
        assert!(d.open().create("금고", "x", "", None).is_err());
        // A plain memo put there from outside is locked when open.
        d.put("금고/stray.md", "stray");
        s.scan();
        assert_eq!(s.lock_strays(), ["금고/stray.md"]);
        assert_eq!(s.lock_board("금고", false).unwrap(), 4);
    }

    #[test]
    fn locked_memos_seal_on_every_write() {
        let d = Tmp::new();
        let mut s = d.open();
        let p = memo(&mut s, "", "# 통장\n번호 1234\n");
        assert!(s.lock(&p).is_err(), "nothing open: no lock");
        s.vault = lock::Vault::create_with("pw", FAST).unwrap().vault;
        s.lock(&p).unwrap();
        let sealed = |text: &str| lock::is_locked(text) && !text.contains("번호");
        assert!(sealed(&d.read(&p)));
        // A save from the window is sealed again; the name stays.
        assert!(s.write_checked(&p, "# 통장\n번호 5678\n").unwrap());
        assert!(sealed(&d.read(&p)));
        assert_eq!(s.rename_for_title(&p, "x").unwrap(), None);
        // Another start reads it locked and cannot write it.
        let mut other = d.open();
        assert!(other.get(&p).unwrap().locked);
        assert_eq!(other.plain(&p).err(), Some(lock::LockError::Closed));
        assert!(other.write(&p, "plain").is_err());
        assert!(sealed(&d.read(&p)));
        other.vault = lock::Vault::with_password("pw", other.a_locked_text().unwrap()).unwrap();
        other.unlock(&p).unwrap();
        assert_eq!(d.read(&p), "# 통장\n번호 5678\n");
    }

    #[test]
    fn bytes_are_kept_exactly_and_paths_stay_inside() {
        let d = Tmp::new();
        d.put("bin.md", [0xff, 0xfe, b'a']);
        d.put("a가", "x"); // An odd name must not panic.
        for other in [".git/x.md", "node_modules/x.md", "x.txt"] {
            d.put(other, "no memo");
        }
        d.put("노트.MD", "x");
        let mut s = d.open();
        assert!(s.get("노트.MD").is_some());
        assert_eq!(s.memos.len(), 2);
        // Not UTF-8: shown, never written.
        assert!(s.get("bin.md").unwrap().lossy);
        assert!(s.write("bin.md", "x").is_err());
        assert_eq!(fs::read(d.0.join("bin.md")).unwrap(), [0xff, 0xfe, b'a']);
        let text = "# 제목\r\n  *굵게 아님*  \n\n- [ ] 할 일\n끝에 공백   ";
        let p = memo(&mut s, "", text);
        assert!(!p.contains("제목"), "named by an id");
        assert_eq!(d.read(&p), text);
        assert!(s.scan().is_empty(), "our own write is no outside change");
        assert!(is_safe("업무/회의.md"));
        for bad in ["../x.md", "a/../../x", "/etc/x", "C:x", "a\\b"] {
            assert!(!is_safe(bad), "{bad}");
        }
        assert!(s.purge("../../etc/passwd").is_err());
        assert!(s.restore("../x.md").is_err());
        assert!(s.abs("../x").starts_with(&d.0));
    }

    #[test]
    fn outside_changes_are_seen_and_noticed_before_a_save() {
        let d = Tmp::new();
        let mut s = d.open();
        d.put("a.md", "a");
        assert_eq!(s.scan(), [Change::Added("a.md".into())]);
        // A sync writes between two scans (different size, so no clock games).
        d.put("a.md", "theirs, longer");
        assert!(s.changed_on_disk("a.md"));
        assert_eq!(s.scan(), [Change::Changed("a.md".into())]);
        assert_eq!(s.get("a.md").unwrap().text, "theirs, longer");
        s.write("a.md", "mine again").unwrap();
        assert!(!s.changed_on_disk("a.md"));
        fs::remove_file(d.0.join("a.md")).unwrap();
        assert_eq!(s.scan(), [Change::Removed("a.md".into())]);
        // A rename outside takes the card along.
        let card = Card::new(7.0, 8.0, "azalea");
        let p = s.create("", "장보기 목록", "", Some(card)).unwrap();
        fs::create_dir_all(d.0.join("집")).unwrap();
        fs::rename(d.0.join(&p), d.0.join("집/살 것.md")).unwrap();
        assert_eq!(s.scan(), [Change::Renamed(p.clone(), "집/살 것.md".into())]);
        assert_eq!(s.card("집/살 것.md").unwrap().x, 7.0);
        assert!(s.card(&p).is_none());
        // A layout changed outside is read again.
        assert!(!s.reload_changed_boards());
        let file = "집/.glasslet/board.json";
        d.put(file, d.read(file).replace("azalea", "sea"));
        assert!(s.reload_changed_boards());
        assert_eq!(s.card("집/살 것.md").unwrap().tint, "sea");
    }

    #[test]
    fn renames_keep_memos_and_layout() {
        let d = Tmp::new();
        d.put("업무/회의.md", "회의");
        d.put("업무/견적/a.md", "a");
        d.put("집/x.md", "x");
        let mut s = d.open();
        s.board_mut("업무").bg = "ocean".into();
        let _ = s.update_card("업무/회의.md", |c| c.x = 77.0);
        assert_eq!(s.rename_board("업무", "회사 일").unwrap(), "회사 일");
        assert!(d.has("회사 일/회의.md") && !d.has("업무"));
        assert!(s.get("회사 일/견적/a.md").is_some());
        assert_eq!(s.board_mut("회사 일").bg, "ocean");
        assert_eq!(s.card("회사 일/회의.md").unwrap().x, 77.0);
        assert!(s.scan().is_empty(), "nothing looks changed outside");
        assert_ne!(s.rename_board("회사 일", "집").unwrap(), "집", "taken");
        // A memo's file follows its title.
        let card = Card::new(5.0, 6.0, "ocean");
        let p = s.create("", "장보기", "", Some(card)).unwrap();
        s.write(&p, "# 마트 목록\n우유").unwrap();
        let q = s.rename_for_title(&p, "").unwrap().unwrap();
        assert_eq!(q, "마트 목록.md");
        assert_eq!(s.card(&q).unwrap().x, 5.0);
    }

    #[test]
    fn trash_and_undo() {
        let dir = Tmp::new();
        let mut s = dir.open();
        let board = s.new_board("", "업무", "").unwrap();
        let sub = s.new_board(&board, "회의", "").unwrap();
        let empty = s.new_board(&board, "빈 판", "").unwrap();
        let card = Card::new(3.0, 4.0, "azalea");
        let made = s.create("", "할 일", "", Some(card)).unwrap();
        let p = s.move_to(&made, &board).unwrap();
        // One memo: gone, back in its place, then purged for good.
        let t = s.trash(&p).unwrap();
        assert!(s.get(&p).is_none() && !dir.has(&p));
        assert_eq!(s.untrash(&t).unwrap(), p);
        assert_eq!(s.card(&p).unwrap().tint, "azalea");
        // A board with everything in it.
        let q = memo(&mut s, &sub, "안건");
        let outside = memo(&mut s, "", "밖");
        s.board_mut(&board).bg = "ocean".into();
        s.save_board(&board).unwrap();
        assert!(s.trash_board("").is_err(), "the data folder itself");
        let t = s.trash_board(&board).unwrap();
        assert!(!t.kept && !dir.has(&board));
        assert!(s.memos.len() == 1 && s.get(&outside).is_some());
        assert_eq!(s.trash_list().len(), 2);
        // Undo: folders (the empty one too), colour, places and memos.
        assert_eq!(s.untrash_board(&t).unwrap().len(), 2);
        assert!(s.get(&p).is_some() && s.get(&q).is_some());
        assert!(s.boards.contains(&empty));
        assert_eq!(s.board_mut(&board).bg, "ocean");
        assert_eq!(s.card(&p).unwrap().tint, "azalea");
        assert_eq!(s.trash_list().len(), 0);
        // A file the app does not list keeps its folder.
        let photo = format!("{sub}/사진.png");
        dir.put(&photo, "png");
        assert!(s.trash_board(&board).unwrap().kept);
        assert!(dir.has(&photo) && !dir.has(&p));
    }
}
