//! The data folder: boards are folders, memos are `.md` files.
//!
//! Paths are relative to the root with `/` between parts ("업무/회의.md");
//! the root's own board is "". The app never rewrites a memo it did not
//! change: bytes go to disk exactly as they were typed.

use crate::board::{Board, Card};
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
}

impl Memo {
    pub fn board(&self) -> &str {
        parent_of(&self.path)
    }
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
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

pub struct Store {
    pub root: PathBuf,
    pub memos: Vec<Memo>,
    /// Every board (folder), "" first, then by path.
    pub boards: Vec<String>,
    layouts: HashMap<String, Board>,
}

/// "a/b/c.md" → "a/b"; "c.md" → "".
pub fn parent_of(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..i])
}

pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") }
}

fn is_md(name: &str) -> bool {
    name.len() > 3 && name[name.len() - 3..].eq_ignore_ascii_case(".md")
}

fn skip_dir(name: &str) -> bool {
    name.starts_with('.') || name == "node_modules"
}

fn stamp(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
}

impl Store {
    /// Open (and create) the data folder.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(&root)?;
        let mut s = Store { root, memos: Vec::new(), boards: vec![String::new()], layouts: HashMap::new() };
        s.scan();
        Ok(s)
    }

    /// The file system path of a relative one.
    pub fn abs(&self, rel: &str) -> PathBuf {
        let mut p = self.root.clone();
        for part in rel.split('/').filter(|s| !s.is_empty()) {
            p.push(part);
        }
        p
    }

    fn trash_root(&self) -> PathBuf {
        self.root.join(APP_DIR).join("trash")
    }

    pub fn get(&self, path: &str) -> Option<&Memo> {
        self.memos.iter().find(|m| m.path == path)
    }

    fn index(&self, path: &str) -> Option<usize> {
        self.memos.iter().position(|m| m.path == path)
    }

    fn walk(&self, dir: &Path, rel: &str, depth: usize, files: &mut Vec<(String, std::fs::Metadata)>, boards: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(ft) = e.file_type() else { continue };
            let path = join(rel, &name);
            if ft.is_dir() {
                if !skip_dir(&name) && depth < MAX_DEPTH {
                    boards.push(path.clone());
                    self.walk(&e.path(), &path, depth + 1, files, boards);
                }
            } else if ft.is_file()
                && is_md(&name)
                && !name.starts_with('.')
                && let Ok(meta) = e.metadata()
            {
                files.push((path, meta));
            }
        }
    }

    fn read(&self, path: &str, meta: &std::fs::Metadata) -> Option<Memo> {
        let bytes = std::fs::read(self.abs(path)).ok()?;
        let (text, lossy) = match String::from_utf8(bytes) {
            Ok(t) => (t, false),
            Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
        };
        let name = path.rsplit('/').next().unwrap_or(path);
        Some(Memo { path: path.into(), text, modified: stamp(meta), len: meta.len(), conflict: names::is_conflict_copy(name), lossy })
    }

    /// Look at the folder again; only files whose time or size changed are
    /// read. Memos stay newest first.
    pub fn scan(&mut self) -> Vec<Change> {
        let mut files = Vec::new();
        let mut boards = vec![String::new()];
        self.walk(&self.root.clone(), "", 0, &mut files, &mut boards);
        boards[1..].sort();
        self.boards = boards;
        let mut changes = Vec::new();
        let mut next = Vec::with_capacity(files.len());
        for (path, meta) in files {
            match self.index(&path) {
                Some(i) if self.memos[i].modified == stamp(&meta) && self.memos[i].len == meta.len() => {
                    next.push(self.memos[i].clone());
                }
                Some(_) => {
                    if let Some(m) = self.read(&path, &meta) {
                        changes.push(Change::Changed(path));
                        next.push(m);
                    }
                }
                None => {
                    if let Some(m) = self.read(&path, &meta) {
                        changes.push(Change::Added(path));
                        next.push(m);
                    }
                }
            }
        }
        for m in &self.memos {
            if !next.iter().any(|n| n.path == m.path) {
                changes.push(Change::Removed(m.path.clone()));
            }
        }
        next.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
        self.memos = next;
        changes
    }

    fn taken(&self, folder: &str, name: &str) -> bool {
        let lower = name.to_lowercase();
        self.memos.iter().any(|m| m.board() == folder && m.name().to_lowercase() == lower) || self.abs(&join(folder, name)).exists()
    }

    /// A free file name in `folder` for a memo with this text.
    pub fn name_for(&self, folder: &str, text: &str, fallback: &str) -> String {
        let stem = names::stem_from_title(&names::title_of(text), fallback);
        names::unique_name(&stem, ".md", |n| self.taken(folder, n))
    }

    /// Make a memo in `folder`. Its card takes `card` (place, tint).
    pub fn create(&mut self, folder: &str, text: &str, fallback: &str, card: Option<Card>) -> io::Result<String> {
        let name = self.name_for(folder, text, fallback);
        let path = join(folder, &name);
        self.write_file(&path, text)?;
        if let Some(c) = card {
            self.board_mut(folder).cards.insert(name, c);
            self.save_board(folder)?;
        }
        Ok(path)
    }

    fn write_file(&mut self, path: &str, text: &str) -> io::Result<()> {
        let abs = self.abs(path);
        crate::write_atomic(&abs, text.as_bytes())?;
        let meta = std::fs::metadata(&abs)?;
        let name = path.rsplit('/').next().unwrap_or(path);
        let m = Memo { path: path.into(), text: text.into(), modified: stamp(&meta), len: meta.len(), conflict: names::is_conflict_copy(name), lossy: false };
        match self.index(path) {
            Some(i) => self.memos[i] = m,
            None => self.memos.push(m),
        }
        self.memos.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
        Ok(())
    }

    /// The file changed on disk (or went) since the store last read or
    /// wrote it: someone else's change that a save would overwrite.
    pub fn changed_on_disk(&self, path: &str) -> bool {
        let Some(m) = self.get(path) else { return false };
        match std::fs::metadata(self.abs(path)) {
            Ok(meta) => stamp(&meta) != m.modified || meta.len() != m.len,
            Err(_) => true,
        }
    }

    /// Read one memo again from disk (after someone else changed it).
    pub fn reload(&mut self, path: &str) -> Option<&Memo> {
        let meta = std::fs::metadata(self.abs(path)).ok()?;
        let m = self.read(path, &meta)?;
        match self.index(path) {
            Some(i) => self.memos[i] = m,
            None => self.memos.push(m),
        }
        self.get(path)
    }

    /// Save a memo's text. A memo that was not UTF-8 is never written.
    pub fn write(&mut self, path: &str, text: &str) -> io::Result<()> {
        if self.get(path).is_some_and(|m| m.lossy) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not UTF-8"));
        }
        self.write_file(path, text)
    }

    /// Rename a memo after its title, if the title no longer matches the
    /// name (a ` (2)` the app added does not count). Its card follows.
    pub fn rename_for_title(&mut self, path: &str, fallback: &str) -> io::Result<Option<String>> {
        let Some(m) = self.get(path) else { return Ok(None) };
        if m.conflict {
            return Ok(None);
        }
        let folder = m.board().to_string();
        let name = m.name().to_string();
        let stem = &name[..name.len() - 3];
        let want = names::stem_from_title(&m.title(), fallback);
        if names::base_stem(stem) == want {
            return Ok(None);
        }
        let new_name = names::unique_name(&want, ".md", |n| n.to_lowercase() != name.to_lowercase() && self.taken(&folder, n));
        if new_name == name {
            return Ok(None);
        }
        let new_path = join(&folder, &new_name);
        self.move_file(path, &new_path)?;
        Ok(Some(new_path))
    }

    fn move_file(&mut self, from: &str, to: &str) -> io::Result<()> {
        let (a, b) = (self.abs(from), self.abs(to));
        if let Some(d) = b.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::rename(&a, &b)?;
        let (ff, tf) = (parent_of(from).to_string(), parent_of(to).to_string());
        let (fname, tname) = (from.rsplit('/').next().unwrap_or(from).to_string(), to.rsplit('/').next().unwrap_or(to).to_string());
        if let Some(card) = self.board_mut(&ff).cards.remove(&fname) {
            if ff != tf {
                self.save_board(&ff)?;
            }
            self.board_mut(&tf).cards.insert(tname.clone(), card);
            self.save_board(&tf)?;
        }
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
        let stem = &name[..name.len().saturating_sub(3)];
        let new_name = names::unique_name(names::base_stem(stem), ".md", |n| self.taken(folder, n));
        let to = join(folder, &new_name);
        self.move_file(path, &to)?;
        Ok(to)
    }

    /// Make a board: a folder under `parent`.
    pub fn new_board(&mut self, parent: &str, name: &str, fallback: &str) -> io::Result<String> {
        let stem = names::stem_from_title(name, fallback);
        let rel = names::unique_name(&stem, "", |n| self.abs(&join(parent, n)).exists());
        let path = join(parent, &rel);
        std::fs::create_dir_all(self.abs(&path))?;
        self.scan();
        Ok(path)
    }

    /// Move a memo to the trash (`.glasslet/trash/` + its path). No
    /// question asked: the caller offers Undo.
    pub fn trash(&mut self, path: &str) -> io::Result<Trashed> {
        let folder = parent_of(path).to_string();
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        let troot = self.trash_root();
        let tfolder = if folder.is_empty() { troot.clone() } else { troot.join(&folder) };
        std::fs::create_dir_all(&tfolder)?;
        let stem = &name[..name.len().saturating_sub(3)];
        let tname = names::unique_name(stem, ".md", |n| tfolder.join(n).exists());
        std::fs::rename(self.abs(path), tfolder.join(&tname))?;
        let card = self.board_mut(&folder).cards.remove(&name);
        if card.is_some() {
            self.save_board(&folder)?;
        }
        self.memos.retain(|m| m.path != path);
        Ok(Trashed { path: path.into(), trash_path: join(&folder, &tname), card })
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
        let mut files = Vec::new();
        let mut boards = Vec::new();
        let troot = self.trash_root();
        self.walk(&troot, "", 0, &mut files, &mut boards);
        let mut out: Vec<TrashItem> = files
            .into_iter()
            .map(|(p, meta)| {
                let mut abs = troot.clone();
                p.split('/').for_each(|s| abs.push(s));
                let text = std::fs::read(&abs).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                TrashItem { path: p, text, modified: stamp(&meta) }
            })
            .collect();
        out.sort_by_key(|t| std::cmp::Reverse(t.modified));
        out
    }

    /// Take a memo out of the trash, to its old folder.
    pub fn restore(&mut self, trash_path: &str) -> io::Result<String> {
        let mut from = self.trash_root();
        trash_path.split('/').for_each(|s| from.push(s));
        let folder = parent_of(trash_path).to_string();
        let name = trash_path.rsplit('/').next().unwrap_or(trash_path);
        let stem = &name[..name.len().saturating_sub(3)];
        let new_name = names::unique_name(names::base_stem(stem), ".md", |n| self.taken(&folder, n));
        let to = join(&folder, &new_name);
        let abs = self.abs(&to);
        if let Some(d) = abs.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::rename(&from, &abs)?;
        self.scan();
        Ok(to)
    }

    /// Delete a memo in the trash for good.
    pub fn purge(&mut self, trash_path: &str) -> io::Result<()> {
        let mut p = self.trash_root();
        trash_path.split('/').for_each(|s| p.push(s));
        std::fs::remove_file(p)
    }

    /// A board's layout, read on first use and kept in step with its memos
    /// (new files get a free place, gone files lose their card).
    pub fn board_mut(&mut self, folder: &str) -> &mut Board {
        if !self.layouts.contains_key(folder) {
            let file = self.abs(folder).join(APP_DIR).join("board.json");
            let b = std::fs::read_to_string(file).map(|t| Board::parse(&t)).unwrap_or_default();
            self.layouts.insert(folder.to_string(), b);
        }
        self.layouts.get_mut(folder).expect("just inserted")
    }

    /// Give every memo of `folder` a card; save if that changed anything.
    pub fn sync_board(&mut self, folder: &str, tint: &str) -> io::Result<()> {
        let names: Vec<String> = self.memos.iter().filter(|m| m.board() == folder).map(|m| m.name().to_string()).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        if self.board_mut(folder).sync(&refs, tint) {
            self.save_board(folder)?;
        }
        Ok(())
    }

    /// Forget a cached layout so the next use reads the file again.
    pub fn reload_board(&mut self, folder: &str) {
        self.layouts.remove(folder);
    }

    pub fn save_board(&mut self, folder: &str) -> io::Result<()> {
        let text = self.board_mut(folder).to_json();
        crate::write_atomic(&self.abs(folder).join(APP_DIR).join("board.json"), text.as_bytes())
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
        let d = std::env::temp_dir().join(format!("glasslet-memo-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn bytes_are_kept_exactly() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let text = "# 제목\r\n  *굵게 아님*  \n\n- [ ] 할 일\n끝에 공백   ";
        let p = s.create("", text, "Untitled", None).unwrap();
        assert_eq!(p, "제목.md");
        assert_eq!(std::fs::read(d.join("제목.md")).unwrap(), text.as_bytes());
        assert!(s.scan().is_empty(), "our own write is not an outside change");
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
        let p = s.create("", "장보기", "Untitled", Some(Card::new(5.0, 6.0, "ocean"))).unwrap();
        s.write(&p, "# 마트 목록\n우유").unwrap();
        let q = s.rename_for_title(&p, "Untitled").unwrap().unwrap();
        assert_eq!(q, "마트 목록.md");
        assert!(d.join("마트 목록.md").exists() && !d.join("장보기.md").exists());
        assert_eq!(s.card(&q).unwrap().x, 5.0);
        // A second memo with the same title gets " (2)", and keeps it.
        let r = s.create("", "마트 목록", "Untitled", None).unwrap();
        assert_eq!(r, "마트 목록 (2).md");
        assert_eq!(s.rename_for_title(&r, "Untitled").unwrap(), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn trash_and_undo() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let p = s.create("", "버릴 것", "Untitled", Some(Card::new(1.0, 2.0, "azalea"))).unwrap();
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
    fn move_between_boards() {
        let d = temp();
        let mut s = Store::open(&d).unwrap();
        let b = s.new_board("", "업무", "Board").unwrap();
        let p = s.create("", "회의", "Untitled", Some(Card::new(0.0, 0.0, "ocean"))).unwrap();
        let q = s.move_to(&p, &b).unwrap();
        assert_eq!(q, "업무/회의.md");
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
