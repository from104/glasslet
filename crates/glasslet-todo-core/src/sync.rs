//! This PC's side of a sync (TODO-SYNC-DESIGN §6, §7): the data folder as
//! documents, read under Todo's lock exactly as the files are, and the
//! merged result written back ([`Store::apply_sync`]) without the tidying
//! a user write does, in the order that never leaves a hole.
//!
//! The lock is held only while files are read or written, never while the
//! caller talks to the network.

use glasslet_num::to_int;
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use glasslet_shell::paths::{DirLock, write_atomic};
use serde_json::{Value, json};

use crate::merge::{
    Doc, DocName, TRASH_DOC, TrashEntry, canon, done_doc, list_doc, parse_name, parse_trash,
    trash_text,
};
use crate::model::{VERSION, ms_of};
use crate::store::{
    PURGED_FILE, Roots, Store, WriteError, free_name, has_ext, is_conflict_name, purged_text,
    read_purged, safe_name,
};
use crate::time::Zone;

/// The data folder as documents (what Drive holds), as read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocalDocs {
    pub docs: BTreeMap<String, Doc>,
    /// Every file read and a hash of its text: the same again before writing.
    pub files: BTreeMap<PathBuf, u64>,
    /// A deleted list's folder in the trash, by list id.
    pub list_dirs: BTreeMap<String, PathBuf>,
    /// Older folders of the same deleted list (deleted twice, a sync
    /// program's copy): they go with it when it is restored or purged.
    pub old_list_dirs: BTreeMap<String, Vec<PathBuf>>,
    /// What could not be read (files left alone).
    pub problems: Vec<String>,
    /// A trash file did not read: the trash document is frozen this time.
    pub trash_unreadable: bool,
}

impl LocalDocs {
    /// Lists in `lists/` (live ones).
    #[must_use]
    pub fn live_lists(&self) -> usize {
        self.docs
            .iter()
            .filter(|(n, d)| matches!(parse_name(n), Some(DocName::List(_))) && d.deleted.is_none())
            .count()
    }
}

fn hash(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    text.hash(&mut h);
    h.finish()
}

/// Names a reader skips: sync programs' copies and temporary files, our
/// own `.bad` files and hidden files (§8).
fn skipped(name: &str) -> bool {
    name.starts_with('.')
        || name.ends_with('~')
        || has_ext(name, "tmp")
        || has_ext(name, "bad")
        || is_conflict_name(name)
        || !has_ext(name, "json")
}

fn file_ms(path: &Path) -> Option<i64> {
    let t = fs::metadata(path).and_then(|m| m.modified()).ok()?;
    Some(to_int::<i64>(
        t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis(),
    ))
}

fn read(path: &Path, files: &mut BTreeMap<PathBuf, u64>) -> io::Result<String> {
    let t = fs::read_to_string(path)?;
    files.insert(path.to_path_buf(), hash(&t));
    Ok(t)
}

fn names(dir: &Path) -> io::Result<Vec<(String, bool)>> {
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for e in rd {
        let e = e?;
        out.push((
            e.file_name().to_string_lossy().into_owned(),
            e.file_type()?.is_dir(),
        ));
    }
    out.sort();
    Ok(out)
}

/// Task items by id, and deleted lists' folders by id with their time.
type TrashFiles = (
    BTreeMap<String, TrashEntry>,
    BTreeMap<String, (i64, PathBuf)>,
);

/// The trash's files: task items by id, and deleted lists' folders with
/// their time. What does not read goes to `l.problems`.
fn read_trash_files(roots: &Roots, l: &mut LocalDocs) -> io::Result<TrashFiles> {
    let mut items: BTreeMap<String, TrashEntry> = BTreeMap::new();
    let mut dead: BTreeMap<String, (i64, PathBuf)> = BTreeMap::new();
    for (name, is_dir) in names(&roots.trash())? {
        let path = roots.trash().join(&name);
        if is_dir {
            if !name.starts_with("list-") || is_conflict_name(&name) {
                continue;
            }
            let meta: Value = read(&path.join("deleted.json"), &mut l.files)
                .ok()
                .and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or(Value::Null);
            let id = meta
                .get("id")
                .and_then(Value::as_str)
                .map_or_else(|| name["list-".len()..].to_string(), str::to_string);
            if parse_name(&list_doc(&id)).is_none() || !path.join(format!("{id}.json")).exists() {
                l.problems
                    .push(format!("{}: not a deleted list", path.display()));
                continue;
            }
            // No readable `deleted_at` (a sync program has not brought
            // `deleted.json` yet, or it broke): the folder's time (made at
            // the delete; a renamed list file keeps its old time), never a
            // made-up 1970 one (old enough for every PC to drop it).
            let at = meta
                .get("deleted_at")
                .and_then(Value::as_str)
                .and_then(|s| ms_of(Some(s)))
                .or_else(|| file_ms(&path).max(file_ms(&path.join(format!("{id}.json")))));
            let Some(at) = at else {
                l.problems
                    .push(format!("{}: no time of deletion", path.display()));
                continue;
            };
            // The same list deleted twice: the newest.
            match dead.get(&id) {
                Some((a, _)) if at <= *a => l.old_list_dirs.entry(id).or_default().push(path),
                _ => {
                    if let Some((_, old)) = dead.insert(id.clone(), (at, path)) {
                        l.old_list_dirs.entry(id).or_default().push(old);
                    }
                }
            }
            continue;
        }
        if name == PURGED_FILE {
            let _ = read(&path, &mut l.files);
            continue;
        }
        if skipped(&name) {
            continue;
        }
        let text = match read(&path, &mut l.files) {
            Ok(t) => t,
            Err(e) => {
                l.problems.push(format!("{}: {e}", path.display()));
                l.trash_unreadable = true;
                continue;
            }
        };
        match serde_json::from_str::<Value>(&text)
            .ok()
            .as_ref()
            .and_then(TrashEntry::from_json)
        {
            // Another name: a sync program's copy, not ours.
            Some(e) if name.strip_suffix(".json") != Some(safe_name(&e.task.id).as_str()) => {}
            Some(e) if !crate::merge::valid_task_id(&e.task.id) => {}
            Some(e) => {
                items.insert(e.task.id.clone(), e);
            }
            None => {
                l.problems
                    .push(format!("{}: not a trash item", path.display()));
                l.trash_unreadable = true;
            }
        }
    }
    Ok((items, dead))
}

/// Reads the data folder as documents. The caller holds Todo's lock. A
/// folder that cannot be listed is an error (a sync stops: §7.2 step 3).
///
/// # Errors
///
/// When a file of the data folder cannot be read (named in the message).
pub fn read_local(roots: &Roots) -> io::Result<LocalDocs> {
    let mut l = LocalDocs::default();
    for (name, dir) in names(&roots.lists())? {
        if dir || skipped(&name) {
            continue;
        }
        let doc = format!("todo/lists/{name}");
        if parse_name(&doc).is_none() {
            continue;
        }
        let path = roots.lists().join(&name);
        match read(&path, &mut l.files) {
            Ok(text) => {
                l.docs.insert(
                    doc,
                    Doc {
                        text,
                        deleted: None,
                    },
                );
            }
            Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", path.display()))),
        }
    }
    // The trash: task files, deleted lists, purge records.
    let (items, dead) = read_trash_files(roots, &mut l)?;
    for (id, (at, dir)) in dead {
        if l.docs.contains_key(&list_doc(&id)) {
            continue; // live again: the folder is an old copy
        }
        let lp = dir.join(format!("{id}.json"));
        match read(&lp, &mut l.files) {
            Ok(text) => {
                l.docs.insert(
                    list_doc(&id),
                    Doc {
                        text,
                        deleted: Some(at),
                    },
                );
            }
            Err(e) => {
                l.problems.push(format!("{}: {e}", lp.display()));
                continue;
            }
        }
        let dp = dir.join(format!("{id}.done.json"));
        if dp.exists()
            && let Ok(text) = read(&dp, &mut l.files)
        {
            l.docs.insert(
                done_doc(&id),
                Doc {
                    text,
                    deleted: Some(at),
                },
            );
        }
        l.list_dirs.insert(id, dir);
    }
    let purged = read_purged(roots);
    l.docs.insert(
        TRASH_DOC.into(),
        Doc {
            text: trash_text(&items, &purged),
            deleted: None,
        },
    );
    Ok(l)
}

/// What one sync writes on this PC.
pub struct Apply<'a> {
    /// What the sync read (the files must still be that).
    pub before: &'a LocalDocs,
    /// The merged documents (frozen lists left out).
    pub after: &'a BTreeMap<String, Doc>,
    /// Lists not to touch.
    pub frozen: &'a BTreeSet<String>,
    /// Losing values to keep: file name in `trash/conflicts/`, text.
    pub aside: &'a [(String, String)],
    pub now: i64,
}

enum Op {
    Write(PathBuf, String),
    Remove(PathBuf),
    RemoveDir(PathBuf),
}

impl Store {
    /// Reads the data folder as documents under Todo's lock (§7.2 step 3).
    ///
    /// # Errors
    ///
    /// `Busy` when the lock stays busy for `wait`, `Io` when the files cannot be read.
    pub fn read_sync(roots: &Roots, wait: Duration) -> Result<LocalDocs, WriteError> {
        let _l = DirLock::try_acquire_for(&roots.state, wait)?.ok_or(WriteError::Busy)?;
        Ok(read_local(roots)?)
    }

    /// Writes a sync's merged result as it is (§7.2 step 7): no tidying,
    /// each changed file backed up first by `backup` (a failed backup stops
    /// before that file), what appears before what goes, then the reminders
    /// in the same lock. Returns the folder as read again in that lock (what
    /// to upload). `WriteError::Changed` when the files are not what
    /// [`Apply::before`] read (an app saved meanwhile: merge again).
    ///
    /// # Errors
    ///
    /// `Busy` when the lock stays busy for `wait`, `Changed` when the folder changed since `read_sync`, `Io` when a file or its backup cannot be written.
    pub fn apply_sync(
        roots: &Roots,
        wait: Duration,
        a: &Apply,
        backup: &mut dyn FnMut(&Path, &str) -> io::Result<()>,
    ) -> Result<LocalDocs, WriteError> {
        let _l = DirLock::try_acquire_for(&roots.state, wait)?.ok_or(WriteError::Busy)?;
        let now_docs = read_local(roots)?;
        if now_docs.files != a.before.files {
            return Err(WriteError::Changed("the data folder".into()));
        }
        let ops = plan(roots, a)?;
        for (name, text) in a.aside {
            let p = roots.trash().join("conflicts").join(name);
            if !p.exists() {
                write_atomic(&p, text)?;
            }
        }
        for op in &ops {
            match op {
                Op::Write(p, text) => {
                    if let Ok(old) = fs::read_to_string(p) {
                        if old == *text {
                            continue;
                        }
                        backup(p, &old).map_err(|e| {
                            WriteError::Io(format!("backup of {}: {e}", p.display()))
                        })?;
                    }
                    write_atomic(p, text)?;
                }
                Op::Remove(p) => {
                    if let Ok(old) = fs::read_to_string(p) {
                        backup(p, &old).map_err(|e| {
                            WriteError::Io(format!("backup of {}: {e}", p.display()))
                        })?;
                    }
                    match fs::remove_file(p) {
                        Ok(()) => {}
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                }
                Op::RemoveDir(d) => {
                    for (name, _) in names(d)? {
                        let p = d.join(name);
                        if let Ok(old) = fs::read_to_string(&p) {
                            backup(&p, &old).map_err(|e| {
                                WriteError::Io(format!("backup of {}: {e}", p.display()))
                            })?;
                        }
                    }
                    fs::remove_dir_all(d)?;
                }
            }
        }
        let store = Store::load(roots.clone());
        let _ = crate::reminders::sync_locked(&store, a.now);
        Ok(read_local(roots)?)
    }
}

fn same(name: &str, a: &str, b: &str) -> bool {
    a == b || (canon(name, a).is_some() && canon(name, a) == canon(name, b))
}

fn ids_of(name: &str, text: &str) -> BTreeSet<String> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let _ = name;
    v.get("items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|t| t.get("id")?.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// What the folder needs for one list and its done file.
#[derive(Default)]
struct Puts {
    trash_put: Vec<Op>,
    dirs_put: Vec<Op>,
    done_put: Vec<Op>,
    gain_put: Vec<Op>,
    list_put: Vec<Op>,
    removes: Vec<Op>,
    remove_dirs: Vec<PathBuf>,
}

/// One list (and its done file): written, or moved into the trash, or
/// removed for good.
fn plan_list(
    roots: &Roots,
    a: &Apply,
    lid: &str,
    purged_lists: &BTreeSet<String>,
    zone: &Zone,
    puts: &mut Puts,
) -> Result<(), WriteError> {
    let before = &a.before.docs;
    let after = a.after;
    let (ln, dn) = (list_doc(lid), done_doc(lid));
    let (bl, bd) = (before.get(&ln), before.get(&dn));
    let (al, ad) = (after.get(&ln), after.get(&dn));
    let was_live = bl.is_some_and(|d| d.deleted.is_none());
    let old_dir = a.before.list_dirs.get(lid);
    let older = a
        .before
        .old_list_dirs
        .get(lid)
        .into_iter()
        .flatten()
        .cloned();
    match al {
        None => {
            if was_live {
                if !purged_lists.contains(lid) {
                    return Err(WriteError::Usage(format!(
                        "the merge dropped the live list {lid}"
                    )));
                }
                puts.removes.push(Op::Remove(roots.list_file(lid)));
                if roots.done_file(lid).exists() {
                    puts.removes.push(Op::Remove(roots.done_file(lid)));
                }
            }
            if let Some(d) = old_dir {
                puts.remove_dirs.push(d.clone());
            }
            puts.remove_dirs.extend(older);
        }
        Some(al) if al.deleted.is_none() => {
            let same_list = was_live && bl.is_some_and(|b| same(&ln, &b.text, &al.text));
            if !same_list {
                let gains = !ids_of(&ln, &al.text)
                    .is_subset(&bl.map(|b| ids_of(&ln, &b.text)).unwrap_or_default());
                let op = Op::Write(roots.list_file(lid), al.text.clone());
                if gains {
                    puts.gain_put.push(op);
                } else {
                    puts.list_put.push(op);
                }
            }
            if let Some(ad) = ad {
                let same_done = was_live && bd.is_some_and(|b| same(&dn, &b.text, &ad.text));
                if !same_done {
                    puts.done_put
                        .push(Op::Write(roots.done_file(lid), ad.text.clone()));
                }
            }
            if let Some(d) = old_dir {
                puts.remove_dirs.push(d.clone());
            }
            puts.remove_dirs.extend(older);
        }
        Some(al) => {
            let at = al.deleted.unwrap_or(a.now);
            let dir = match old_dir {
                Some(d) => d.clone(),
                None => free_name(&roots.trash(), &roots.trash().join(format!("list-{lid}"))),
            };
            let meta = serde_json::to_string_pretty(
                &json!({"v": VERSION, "id": lid, "deleted_at": zone.rfc3339(at)}),
            )
            .unwrap_or_default()
                + "\n";
            // A later deletion elsewhere moves the time (else this PC
            // sends its older time back up, and again).
            if old_dir.is_none() || bl.and_then(|b| b.deleted) != Some(at) {
                puts.dirs_put
                    .push(Op::Write(dir.join("deleted.json"), meta));
            }
            if !(old_dir.is_some() && bl.is_some_and(|b| same(&ln, &b.text, &al.text))) {
                puts.dirs_put
                    .push(Op::Write(dir.join(format!("{lid}.json")), al.text.clone()));
            }
            if let Some(ad) = ad
                && !(old_dir.is_some() && bd.is_some_and(|b| same(&dn, &b.text, &ad.text)))
            {
                puts.dirs_put.push(Op::Write(
                    dir.join(format!("{lid}.done.json")),
                    ad.text.clone(),
                ));
            }
            if was_live {
                puts.removes.push(Op::Remove(roots.list_file(lid)));
                if roots.done_file(lid).exists() {
                    puts.removes.push(Op::Remove(roots.done_file(lid)));
                }
            }
        }
    }
    Ok(())
}

/// The file changes, in order: new trash files, deleted lists' folders,
/// done files, lists that gain, other lists; then what goes (lists now in
/// the trash, trash files, folders), the purge records last.
fn plan(roots: &Roots, a: &Apply) -> Result<Vec<Op>, WriteError> {
    let zone = Zone::system();
    let before = &a.before.docs;
    let after = a.after;
    let mut puts = Puts::default();
    let mut lids: BTreeSet<String> = BTreeSet::new();
    for n in before.keys().chain(after.keys()) {
        if let Some(DocName::List(id) | DocName::Done(id)) = parse_name(n) {
            lids.insert(id);
        }
    }
    // Lists deleted for good (a purge record): a live one may go too.
    let purged_lists: BTreeSet<String> = after
        .get(TRASH_DOC)
        .and_then(|d| parse_trash(&d.text).ok())
        .map(|(_, p)| {
            p.into_keys()
                .filter_map(|k| k.strip_prefix("list:").map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    for lid in lids.difference(a.frozen) {
        plan_list(roots, a, lid, &purged_lists, &zone, &mut puts)?;
    }
    // Trash items and purge records.
    let parse = |d: Option<&Doc>| {
        d.and_then(|d| parse_trash(&d.text).ok())
            .unwrap_or_default()
    };
    let (bi, bp) = parse(before.get(TRASH_DOC));
    let (ai, ap) = match after.get(TRASH_DOC) {
        Some(d) => parse_trash(&d.text).map_err(WriteError::Usage)?,
        None => (bi.clone(), bp.clone()),
    };
    for (id, e) in &ai {
        if bi.get(id) != Some(e) {
            puts.trash_put.push(Op::Write(
                roots.trash().join(format!("{}.json", safe_name(id))),
                e.file_text(),
            ));
        }
    }
    let mut trash_rm = Vec::new();
    for id in bi.keys() {
        if !ai.contains_key(id) {
            trash_rm.push(Op::Remove(
                roots.trash().join(format!("{}.json", safe_name(id))),
            ));
        }
    }
    let mut ops = puts.trash_put;
    ops.extend(puts.dirs_put);
    ops.extend(puts.done_put);
    ops.extend(puts.gain_put);
    ops.extend(puts.list_put);
    ops.extend(puts.removes);
    ops.extend(trash_rm);
    ops.extend(puts.remove_dirs.into_iter().map(Op::RemoveDir));
    if ap != bp {
        let cur = read_purged(roots);
        if cur != ap {
            ops.push(Op::Write(roots.trash().join(PURGED_FILE), purged_text(&ap)));
        }
    }
    Ok(ops)
}
