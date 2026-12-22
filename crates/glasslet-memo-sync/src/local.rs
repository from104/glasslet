//! This PC's side of a sync: the data folder as the engine sees it, and the
//! few careful ways the engine changes it. Every change checks the file is
//! still what the engine last read (the window may have saved meanwhile);
//! nothing is ever deleted, only moved to the trash.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use glasslet_google::hash::md5_hex;
use glasslet_memo_core::names;
use glasslet_memo_core::store::{APP_DIR, is_safe, join, parent_of};

/// Memos bigger than this stay on this PC (Drive's simple upload limit).
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LFile {
    pub md5: String,
    pub text: String,
}

/// The data folder now.
#[derive(Clone, Debug, Default)]
pub struct Local {
    /// Memo files by relative path.
    pub memos: BTreeMap<String, LFile>,
    /// Each folder's `.glasslet/board.json` ("" = the root's).
    pub boards: BTreeMap<String, LFile>,
    /// Every board folder (not the root).
    pub dirs: BTreeSet<String>,
    /// Files left out: not UTF-8, too big, unsafe name.
    pub skipped: Vec<String>,
}

/// The relative path of a folder's board.json.
#[must_use]
pub fn board_path(folder: &str) -> String {
    join(folder, &format!("{APP_DIR}/board.json"))
}

/// The folder a board.json path belongs to (`None` if it is not one).
#[must_use]
pub fn board_folder(path: &str) -> Option<&str> {
    let rest = path.strip_suffix("board.json")?;
    let rest = rest.strip_suffix(&format!("{APP_DIR}/"))?;
    Some(rest.strip_suffix('/').unwrap_or(rest))
}

#[must_use]
pub fn abs(root: &Path, rel: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    rel.split('/')
        .filter(|s| !s.is_empty())
        .for_each(|s| p.push(s));
    p
}

/// A file's MD5 now: `None` when it is not there.
///
/// # Errors
///
/// When the file exists but cannot be read.
pub fn md5_of(root: &Path, rel: &str) -> io::Result<Option<String>> {
    match std::fs::read(abs(root, rel)) {
        Ok(b) => Ok(Some(md5_hex(&b))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// How deep boards nest (the app's own limit): deeper files are frozen.
const MAX_DEPTH: usize = 8;

/// Read the data folder. Any folder or file that cannot be read fails the
/// whole scan: a sync must never take an unreadable file for a deleted one
/// (MEMO-SYNC-DESIGN §13).
///
/// # Errors
///
/// When the folder is missing or a folder or file in it cannot be read.
pub fn scan(root: &Path) -> io::Result<Local> {
    if !root.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("data folder not found: {}", root.display()),
        ));
    }
    let mut l = Local::default();
    let mut folders = vec![String::new()];
    walk(root, "", 0, &mut l, &mut folders)?;
    for b in folders {
        let p = abs(root, &board_path(&b));
        match std::fs::read(&p) {
            Ok(bytes) => {
                if let Ok(text) = String::from_utf8(bytes) {
                    l.boards.insert(
                        b.clone(),
                        LFile {
                            md5: md5_hex(text.as_bytes()),
                            text,
                        },
                    );
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        if !b.is_empty() {
            l.dirs.insert(b);
        }
    }
    Ok(l)
}

fn is_md(name: &str) -> bool {
    name.len() > 3 && name.as_bytes()[name.len() - 3..].eq_ignore_ascii_case(b".md")
}

fn walk(
    dir: &Path,
    rel: &str,
    depth: usize,
    l: &mut Local,
    folders: &mut Vec<String>,
) -> io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let ft = e.file_type()?;
        let path = join(rel, &name);
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        if ft.is_dir() {
            if !is_safe(&path) {
                l.skipped.push(path);
            } else if depth < MAX_DEPTH {
                folders.push(path.clone());
                walk(&e.path(), &path, depth + 1, l, folders)?;
            } else {
                l.skipped.push(path);
            }
        } else if ft.is_file() && is_md(&name) {
            if !is_safe(&path) || e.metadata()?.len() > MAX_BYTES {
                l.skipped.push(path);
                continue;
            }
            let bytes = std::fs::read(e.path())?;
            let md5 = md5_hex(&bytes);
            match String::from_utf8(bytes) {
                Ok(text) => {
                    l.memos.insert(path, LFile { md5, text });
                }
                Err(_) => l.skipped.push(path),
            }
        }
    }
    Ok(())
}

/// Is `rel` (a memo path) inside something [`scan`] skipped (frozen)?
#[must_use]
pub fn frozen(l: &Local, rel: &str) -> bool {
    l.skipped
        .iter()
        .any(|s| rel == s || rel.starts_with(&format!("{s}/")))
}

/// The sync's own folder in the data folder (hidden from memos and boards).
#[must_use]
pub fn sync_dir(root: &Path) -> PathBuf {
    root.join(APP_DIR).join("sync")
}

/// Clear what a cut-short sync may have left in its temporary folder.
pub fn clean_tmp(root: &Path) {
    let _ = std::fs::remove_dir_all(sync_dir(root).join("tmp"));
}

fn lock(root: &Path) -> io::Result<glasslet_shell::paths::DirLock> {
    glasslet_memo_core::write_lock(root)
}

/// Keep a copy of what the sync replaces: `.glasslet/sync/backup/<date>/<path>`.
fn backup_file(root: &Path, rel: &str) -> io::Result<()> {
    let date = glasslet_shell::time::datetime(glasslet_shell::time::now_ms())
        .chars()
        .take(10)
        .collect::<String>();
    let b = sync_dir(root).join("backup").join(&date);
    let mut to = abs(&b, rel);
    if to.exists() {
        to = to.with_extension(format!("{}.md", glasslet_shell::time::now_ms()));
    }
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::copy(abs(root, rel), &to).map(|_| ())
}

/// Remove backups older than `days`.
pub fn prune_backups(root: &Path, days: i64) {
    let today = glasslet_shell::time::datetime(glasslet_shell::time::now_ms())
        .chars()
        .take(10)
        .collect::<String>();
    let broot = sync_dir(root).join("backup");
    let Ok(rd) = std::fs::read_dir(&broot) else {
        return;
    };
    let cut = day_number(&today) - days;
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let d = day_number(&n);
        if n.len() == 10 && d > 0 && d < cut {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Write `text` at `rel` only if the file is still `expect` (`None`: not
/// there). False when it changed meanwhile (nothing written).
///
/// # Errors
///
/// When the path is unsafe, or the file cannot be read or written.
pub fn write_if(root: &Path, rel: &str, expect: Option<&str>, text: &str) -> io::Result<bool> {
    if !is_safe(rel) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsafe path {rel}"),
        ));
    }
    let _lock = lock(root)?;
    if md5_of(root, rel)?.as_deref() != expect {
        return Ok(false);
    }
    if expect.is_some() {
        backup_file(root, rel)?;
    }
    let p = abs(root, rel);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    glasslet_shell::paths::write_atomic(&p, text)?;
    Ok(true)
}

/// A free name for a memo in `folder`, starting from `name`.
#[must_use]
pub fn free_path(root: &Path, folder: &str, name: &str) -> String {
    let stem = name.strip_suffix(".md").unwrap_or(name);
    let file = names::unique_name(names::base_stem(stem), ".md", |n| {
        abs(root, &join(folder, n)).exists()
    });
    join(folder, &file)
}

/// Move a memo (still `expect`) to `to` (or a free name next to it).
/// Returns where it went; `None` when it changed meanwhile.
///
/// # Errors
///
/// When a path is unsafe, or a file cannot be read or moved.
pub fn move_if(root: &Path, from: &str, to: &str, expect: &str) -> io::Result<Option<String>> {
    if !is_safe(from) || !is_safe(to) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "unsafe path"));
    }
    let _lock = lock(root)?;
    if md5_of(root, from)?.as_deref() != Some(expect) {
        return Ok(None);
    }
    let name = to.rsplit('/').next().unwrap_or(to);
    let dest = if abs(root, to).exists() {
        free_path(root, parent_of(to), name)
    } else {
        to.to_string()
    };
    let p = abs(root, &dest);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::rename(abs(root, from), &p)?;
    Ok(Some(dest))
}

/// Move a memo (still `expect`) to the trash, as the app does:
/// `.glasslet/trash/<its path>` under a free name. Returns the trash path.
///
/// # Errors
///
/// When the path is unsafe, or the file cannot be read or moved.
pub fn trash_if(root: &Path, rel: &str, expect: &str) -> io::Result<Option<String>> {
    if !is_safe(rel) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "unsafe path"));
    }
    let _lock = lock(root)?;
    if md5_of(root, rel)?.as_deref() != Some(expect) {
        return Ok(None);
    }
    let folder = parent_of(rel);
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let troot = root.join(APP_DIR).join("trash");
    let tdir = abs(&troot, folder);
    std::fs::create_dir_all(&tdir)?;
    let stem = name.strip_suffix(".md").unwrap_or(name);
    let tname = names::unique_name(stem, ".md", |n| tdir.join(n).exists());
    std::fs::rename(abs(root, rel), tdir.join(&tname))?;
    Ok(Some(join(folder, &tname)))
}

/// A conflict copy's path for `path` holding content `md5`: named from
/// the content, so two PCs that settle the same conflict make one copy.
#[must_use]
pub fn conflict_path(path: &str, md5: &str) -> String {
    let folder = parent_of(path);
    let name = path.rsplit('/').next().unwrap_or(path);
    let stem = name.strip_suffix(".md").unwrap_or(name);
    join(
        folder,
        &format!("{stem} (conflict {}).md", &md5[..6.min(md5.len())]),
    )
}

/// Days since 1970 of "YYYY-MM-DD" (0 when it is not one).
fn day_number(d: &str) -> i64 {
    let p: Vec<i64> = d.split('-').filter_map(|x| x.parse().ok()).collect();
    if p.len() != 3 {
        return 0;
    }
    let (y, m, dd) = (p[0] - i64::from(p[1] <= 2), p[1], p[2]);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Remove an empty board folder (only empty; never what is inside).
#[must_use]
pub fn remove_empty_dir(root: &Path, rel: &str) -> bool {
    if !is_safe(rel) || rel.is_empty() {
        return false;
    }
    let Ok(_lock) = lock(root) else { return false };
    let p = abs(root, rel);
    // Its own app folder may hold only a board.json and an empty trash.
    let only_app =
        std::fs::read_dir(&p).is_ok_and(|rd| rd.flatten().all(|e| e.file_name() == APP_DIR));
    if !only_app {
        return false;
    }
    let app = p.join(APP_DIR);
    if app.exists() {
        let empty_trash =
            std::fs::read_dir(app.join("trash")).map_or(true, |mut rd| rd.next().is_none());
        if !empty_trash {
            return false;
        }
        let _ = std::fs::remove_dir(app.join("trash"));
        let _ = std::fs::remove_file(app.join("board.json"));
        if std::fs::remove_dir(&app).is_err() {
            return false;
        }
    }
    std::fs::remove_dir(&p).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_days() {
        assert_eq!(board_path(""), ".glasslet/board.json");
        assert_eq!(board_path("업무"), "업무/.glasslet/board.json");
        assert_eq!(board_folder("업무/.glasslet/board.json"), Some("업무"));
        assert_eq!(board_folder(".glasslet/board.json"), Some(""));
        assert_eq!(board_folder("a.md"), None);
        let c = conflict_path("업무/x.md", "a1b2c3d4");
        assert_eq!(c, "업무/x (conflict a1b2c3).md");
        assert!(names::is_conflict_copy(c.rsplit('/').next().unwrap()));
        assert_eq!(day_number("1970-01-01"), 0);
        assert_eq!(day_number("2026-12-03") - day_number("2026-11-03"), 30);
    }
}
