//! One two-way sync between the data folder and Drive (MEMO-SYNC-DESIGN
//! §6 and §13). Decisions come from content hashes against the last sync's
//! base, never from clocks. Nothing a side had is lost: a change on both
//! sides makes a conflict copy, a delete is a tombstone on Drive and the
//! trash here, and every change on this PC checks the file first.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use glasslet_google::hash::md5_hex;
use glasslet_google::http::NetError;
use glasslet_memo_core::names;
use glasslet_memo_core::store::{is_safe, parent_of};
use serde_json::{Map, Value};

use crate::local::{self, LFile, Local};
use crate::remote::{RFile, Remote};
use crate::state::{Entry, Kind, State};

/// Tombstones are deleted for good after this long.
pub const TOMBSTONE_MS: i64 = 30 * 24 * 3600 * 1000;
const EMPTY_MD5: &str = "d41d8cd98f00b204e9800998ecf8427e";

#[derive(Clone, Debug, Default)]
pub struct Opts {
    /// Go on even when the sync would delete many memos (the user said so).
    pub allow_deletes: bool,
    pub now: i64,
    /// The signed-in account (another one than the state's: start over).
    pub account: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub up: usize,
    pub down: usize,
    pub moved: usize,
    /// Conflict copies made (their paths).
    pub conflicts: Vec<String>,
    /// Memos moved to this PC's trash (deleted on another PC).
    pub trashed: usize,
    /// Memos marked deleted on Drive (deleted here).
    pub tombstoned: usize,
    /// Memos left alone (not UTF-8, too big, emptied by accident…).
    pub frozen: Vec<String>,
    /// Stopped before changing anything, and why (a safety stop).
    pub blocked: Option<String>,
    /// The stop was about many deletes: the user may say go on
    /// (`allow_deletes`). Other stops (an empty or unreadable folder) not.
    pub can_allow: bool,
    /// The sign-in no longer works: sync is paused until signing in again.
    pub auth: bool,
    pub errors: Vec<String>,
}

impl Report {
    #[must_use]
    pub fn changed(&self) -> bool {
        self.up + self.down + self.moved + self.trashed + self.tombstoned > 0
            || !self.conflicts.is_empty()
    }
    #[must_use]
    pub fn ok(&self) -> bool {
        self.blocked.is_none() && !self.auth && self.errors.is_empty()
    }
}

/// A Drive item the engine understands.
#[derive(Clone, Debug)]
struct Item {
    f: RFile,
    kind: Kind,
    gone: Option<i64>,
}

impl Item {
    fn md5(&self) -> &str {
        if self.f.md5.is_empty() {
            EMPTY_MD5
        } else {
            &self.f.md5
        }
    }
    fn live(&self) -> bool {
        self.gone.is_none()
    }
}

fn item(f: RFile) -> Option<Item> {
    let kind = Kind::from(f.props.get("k").map_or("", String::as_str))?;
    // Only names this PC may write to (C3): safe, and of their kind.
    let ok = is_safe(&f.name)
        && match kind {
            Kind::Memo => {
                f.name.to_ascii_lowercase().ends_with(".md")
                    && !f.name.split('/').any(|p| p.starts_with('.'))
            }
            Kind::Board => local::board_folder(&f.name)
                .is_some_and(|b| !b.split('/').any(|p| p.starts_with('.'))),
            Kind::Dir => !f.name.is_empty() && !f.name.split('/').any(|p| p.starts_with('.')),
        };
    if !ok {
        return None;
    }
    let gone = f.props.get("gone").and_then(|g| g.parse().ok());
    Some(Item { f, kind, gone })
}

/// How many earlier versions an item remembers (`appProperties.h`, eight
/// hex digits each: within Drive's 124 bytes).
const HISTORY: usize = 10;

/// The `h` property for writing over `it`: its MD5 first, then its own
/// history. A PC whose last known version is in there built on it.
fn history_after(it: &Item) -> BTreeMap<String, Option<String>> {
    let mut v: Vec<String> = vec![it.md5()[..8].to_string()];
    for x in
        it.f.props
            .get("h")
            .map_or("", String::as_str)
            .split(',')
            .filter(|x| x.len() == 8)
    {
        if !v.iter().any(|y| y == x) {
            v.push(x.to_string());
        }
    }
    v.truncate(HISTORY);
    BTreeMap::from([("h".to_string(), Some(v.join(",")))])
}

/// Drive's version was written over one this PC never knew while this PC
/// thought its own upload was the latest: `base` (this PC's last synced
/// MD5) is not among the versions the writer built on.
fn lost_update(it: &Item, base: &str) -> bool {
    match it.f.props.get("h") {
        Some(h) => it.md5() != base && !h.split(',').any(|x| x.len() == 8 && base.starts_with(x)),
        None => false,
    }
}

fn props(kind: Kind) -> BTreeMap<String, String> {
    BTreeMap::from([("k".to_string(), kind.name().to_string())])
}

fn ungone() -> BTreeMap<String, Option<String>> {
    BTreeMap::from([("gone".to_string(), None)])
}

fn gone_now(now: i64) -> BTreeMap<String, Option<String>> {
    BTreeMap::from([("gone".to_string(), Some(now.to_string()))])
}

/// What one tracked memo needs (planned before anything is done, so the
/// safety stops can count deletes first).
#[derive(Clone, Debug)]
enum Act {
    /// Nothing about the content; maybe a path change.
    Keep {
        lpath: String,
    },
    Upload {
        lpath: String,
    },
    Download {
        lpath: String,
    },
    Conflict {
        lpath: String,
    },
    /// Both sides have the same new content.
    Settle {
        lpath: String,
    },
    /// Tombstone on Drive, unchanged here: to the trash.
    Trash {
        lpath: String,
    },
    /// Tombstone on Drive, changed here: take the tombstone off with this content.
    Revive {
        lpath: String,
    },
    /// Gone from Drive entirely: upload again as new.
    Recreate {
        lpath: String,
    },
    /// Deleted here, unchanged on Drive: tombstone.
    Tombstone,
    /// Deleted here, changed on Drive: download again.
    Restore,
    /// Gone on both sides: forget.
    Forget,
    /// Leave both sides alone.
    Freeze(String),
}

struct Run<'a> {
    root: &'a Path,
    st: &'a mut State,
    save: &'a mut dyn FnMut(&State),
    r: &'a mut dyn Remote,
    rep: Report,
    now: i64,
}

/// Why a run stopped early.
enum Stop {
    Net(NetError),
}

impl From<NetError> for Stop {
    fn from(e: NetError) -> Self {
        Stop::Net(e)
    }
}

impl Run<'_> {
    fn save(&mut self) {
        (self.save)(self.st);
    }

    fn track(&mut self, id: &str, kind: Kind, path: &str, md5: &str, base: &str) {
        self.st.items.insert(
            id.to_string(),
            Entry {
                kind,
                path: path.to_string(),
                md5: md5.to_string(),
                base: base.to_string(),
            },
        );
        self.save();
    }

    fn untrack(&mut self, id: &str) {
        self.st.items.remove(id);
        self.save();
    }

    fn io(&mut self, what: &str, e: &std::io::Error) {
        self.rep.errors.push(format!("{what}: {e}"));
    }

    /// Change an item on Drive and keep the run's picture of Drive in step
    /// (a later step of the same run must see the tombstone or new name).
    fn upd(
        &mut self,
        remote: &mut BTreeMap<String, Item>,
        id: &str,
        name: Option<&str>,
        props: &BTreeMap<String, Option<String>>,
        content: Option<&str>,
    ) -> Result<RFile, Stop> {
        let f = self.r.update(id, name, props, content)?;
        match item(f.clone()) {
            Some(it) => {
                remote.insert(id.to_string(), it);
            }
            None => {
                remote.remove(id);
            }
        }
        Ok(f)
    }

    /// Drive's item is still what the run listed (content and live/gone):
    /// Drive has no If-Match, so look again just before writing over it.
    fn fresh(&mut self, remote: &BTreeMap<String, Item>, id: &str) -> Result<bool, Stop> {
        let Some(was) = remote.get(id) else {
            return Ok(self.r.get(id)?.is_none());
        };
        Ok(match self.r.get(id)?.and_then(item) {
            Some(now) => {
                now.md5() == was.md5() && now.live() == was.live() && now.f.name == was.f.name
            }
            None => false,
        })
    }

    /// Create on Drive, unless a live item already holds the same name and
    /// content.
    fn create(
        &mut self,
        remote: &mut BTreeMap<String, Item>,
        kind: Kind,
        name: &str,
        text: &str,
    ) -> Result<RFile, Stop> {
        let md5 = md5_hex(text.as_bytes());
        // Tracked or not: the same name and text is the same item (a run
        // cut short after making it, or a second try of one conflict).
        if let Some(it) = remote
            .values()
            .find(|i| i.kind == kind && i.live() && i.f.name == name && i.md5() == md5)
        {
            return Ok(it.f.clone());
        }
        let f = self.r.create(name, &props(kind), text)?;
        if let Some(it) = item(f.clone()) {
            remote.insert(f.id.clone(), it);
        }
        Ok(f)
    }
}

/// Sync once. `save` is called with the state after every change (write
/// it to disk there). Network errors stop the run (what is done is kept);
/// this PC's file errors are reported per item.
pub fn sync(
    root: &Path,
    st: &mut State,
    save: &mut dyn FnMut(&State),
    r: &mut dyn Remote,
    opts: &Opts,
) -> Report {
    let root_key = root.to_string_lossy().to_string();
    if st.root != root_key || st.account != opts.account {
        // Another data folder or account: a first sync (a union; nothing deleted).
        *st = State {
            root: root_key,
            account: opts.account.clone(),
            ..State::default()
        };
    }
    local::clean_tmp(root);
    let mut run = Run {
        root,
        st,
        save,
        r,
        rep: Report::default(),
        now: opts.now,
    };
    match go(&mut run, opts) {
        Ok(()) => {}
        Err(Stop::Net(NetError::Auth(e))) => {
            run.rep.auth = true;
            run.rep.errors.push(format!("Google sign-in: {e}"));
        }
        Err(Stop::Net(e)) => run.rep.errors.push(e.to_string()),
    }
    if run.rep.ok() {
        run.st.last_ok = opts.now;
        run.st.last_error.clear();
    } else {
        run.st.last_error = run
            .rep
            .blocked
            .clone()
            .or_else(|| run.rep.errors.first().cloned())
            .unwrap_or_default();
        log::warn!(
            "memo sync: {} (all: {})",
            run.st.last_error,
            run.rep.errors.join("; ")
        );
    }
    run.save();
    local::prune_backups(root, 30);
    run.rep
}

fn go(run: &mut Run, opts: &Opts) -> Result<(), Stop> {
    let loc = match local::scan(run.root) {
        Ok(l) => l,
        Err(e) => {
            run.rep.blocked = Some(format!(
                "could not read the data folder ({e}); nothing synced"
            ));
            return Ok(());
        }
    };
    let mut remote: BTreeMap<String, Item> = run
        .r
        .list()?
        .into_iter()
        .filter_map(item)
        .map(|i| (i.f.id.clone(), i))
        .collect();
    let first = run.st.items.is_empty();

    // Safety: memos tracked but the folder is empty (an unplugged drive).
    let tracked_memos = run
        .st
        .items
        .values()
        .filter(|e| e.kind == Kind::Memo)
        .count();
    if tracked_memos > 0 && loc.memos.is_empty() && loc.skipped.is_empty() {
        run.rep.blocked = Some(format!(
            "the data folder has no memos but {tracked_memos} were synced; is it the right folder?"
        ));
        return Ok(());
    }

    dedupe(run, &mut remote)?;
    dirs_create(run, &loc, &mut remote)?;
    memos(run, &loc, &mut remote, opts, first)?;
    if run.rep.blocked.is_some() {
        return Ok(());
    }
    boards(run, &mut remote)?;
    dirs_remove(run, &mut remote)?;
    purge(run, &remote)?;
    Ok(())
}

/// Same name, same content, both live: keep the smallest id (C1).
fn dedupe(run: &mut Run, remote: &mut BTreeMap<String, Item>) -> Result<(), Stop> {
    let mut groups: BTreeMap<(String, String, &'static str), Vec<String>> = BTreeMap::new();
    for it in remote.values().filter(|i| i.live()) {
        groups
            .entry((it.f.name.clone(), it.md5().to_string(), it.kind.name()))
            .or_default()
            .push(it.f.id.clone());
    }
    for ids in groups.into_values().filter(|v| v.len() > 1) {
        let keep = ids.iter().min().cloned().expect("two or more");
        for id in ids.into_iter().filter(|i| *i != keep) {
            // Another PC may have edited this twin meanwhile: then it is no twin.
            if !run.fresh(remote, &id)? {
                continue;
            }
            run.upd(remote, &id, None, &gone_now(run.now), None)?;
            if let Some(e) = run.st.items.remove(&id) {
                if !run.st.items.contains_key(&keep) {
                    run.st.items.insert(keep.clone(), e);
                }
                run.save();
            }
        }
    }
    Ok(())
}

/// Board folders: new ones here go up, new ones on Drive are made here.
fn dirs_create(
    run: &mut Run,
    loc: &Local,
    remote: &mut BTreeMap<String, Item>,
) -> Result<(), Stop> {
    let tracked: BTreeSet<String> = run
        .st
        .items
        .values()
        .filter(|e| e.kind == Kind::Dir)
        .map(|e| e.path.clone())
        .collect();
    for d in &loc.dirs {
        if tracked.contains(d) || local::frozen(loc, d) {
            continue;
        }
        let f = run.create(remote, Kind::Dir, d, "")?;
        if remote.get(&f.id).is_some_and(|i| !i.live()) {
            run.upd(remote, &f.id, None, &ungone(), None)?;
        }
        run.track(&f.id, Kind::Dir, d, EMPTY_MD5, "");
    }
    let tracked_ids: BTreeSet<String> = run.st.items.keys().cloned().collect();
    let new: Vec<Item> = remote
        .values()
        .filter(|i| i.kind == Kind::Dir && i.live() && !tracked_ids.contains(&i.f.id))
        .cloned()
        .collect();
    for it in new {
        if let Err(e) = std::fs::create_dir_all(local::abs(run.root, &it.f.name)) {
            run.io(&it.f.name, &e);
            continue;
        }
        run.track(&it.f.id, Kind::Dir, &it.f.name, EMPTY_MD5, "");
    }
    Ok(())
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    names::base_stem(name.strip_suffix(".md").unwrap_or(name))
}

/// The file a tracked memo is at now: its path, or where it was moved to
/// (one candidate only, I2). `Err` = cannot tell (frozen).
fn find_local(
    run: &Run,
    loc: &Local,
    e: &Entry,
    untracked: &BTreeSet<String>,
    used: &BTreeSet<String>,
) -> Result<Option<String>, String> {
    if loc.memos.contains_key(&e.path) {
        return Ok(Some(e.path.clone()));
    }
    if local::frozen(loc, &e.path) {
        return Err(format!("{}: left alone (not readable as a memo)", e.path));
    }
    // Gone only when the file system says so.
    match std::fs::metadata(local::abs(run.root, &e.path)) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(format!("{}: {err}", e.path)),
        Ok(_) => return Err(format!("{}: there but not read", e.path)),
    }
    let free = |p: &&String| !used.contains(*p);
    let by_name: Vec<&String> = untracked
        .iter()
        .filter(free)
        .filter(|p| stem(p) == stem(&e.path))
        .collect();
    if by_name.len() == 1 {
        return Ok(Some(by_name[0].clone()));
    }
    if e.md5 != EMPTY_MD5 {
        let by_md5: Vec<&String> = untracked
            .iter()
            .filter(free)
            .filter(|p| loc.memos[*p].md5 == e.md5)
            .collect();
        if by_md5.len() == 1 {
            return Ok(Some(by_md5[0].clone()));
        }
    }
    Ok(None)
}

fn memos(
    run: &mut Run,
    loc: &Local,
    remote: &mut BTreeMap<String, Item>,
    opts: &Opts,
    first: bool,
) -> Result<(), Stop> {
    let tracked_paths: BTreeSet<String> = run
        .st
        .items
        .values()
        .filter(|e| e.kind == Kind::Memo)
        .map(|e| e.path.clone())
        .collect();
    let untracked: BTreeSet<String> = loc
        .memos
        .keys()
        .filter(|p| !tracked_paths.contains(*p))
        .cloned()
        .collect();
    let mut used: BTreeSet<String> = BTreeSet::new();

    // Plan every tracked memo.
    let entries: Vec<(String, Entry)> = run
        .st
        .items
        .iter()
        .filter(|(_, e)| e.kind == Kind::Memo)
        .map(|(i, e)| (i.clone(), e.clone()))
        .collect();
    let mut plan: Vec<(String, Entry, Act)> = Vec::new();
    for (id, e) in entries {
        // Missing from the list: make sure before calling it gone (I8).
        if !remote.contains_key(&id)
            && let Some(f) = run.r.get(&id)?
            && let Some(it) = item(f)
        {
            remote.insert(id.clone(), it);
        }
        let r = remote.get(&id).cloned();
        let lpath = match find_local(run, loc, &e, &untracked, &used) {
            Ok(p) => p,
            Err(why) => {
                plan.push((id, e, Act::Freeze(why)));
                continue;
            }
        };
        if let Some(p) = &lpath {
            used.insert(p.clone());
        }
        let act = plan_act(loc, &e, lpath.as_ref(), r.as_ref());
        // An emptied memo is not an edit to send everywhere (I10).
        let act = match act {
            Act::Upload { lpath } | Act::Conflict { lpath }
                if loc.memos[&lpath].text.is_empty() && e.md5 != EMPTY_MD5 =>
            {
                Act::Freeze(format!("{lpath}: empty now; not sent (edit it to send)"))
            }
            a => a,
        };
        plan.push((id, e, act));
    }

    // Safety stop: many deletes, or all of them.
    let deletes = plan
        .iter()
        .filter(|(_, _, a)| matches!(a, Act::Trash { .. } | Act::Tombstone))
        .count();
    if !opts.allow_deletes
        && deletes > 0
        && ((deletes > 10 && deletes * 2 >= tracked_paths.len())
            || (tracked_paths.len() >= 3 && deletes == tracked_paths.len()))
    {
        run.rep.blocked = Some(format!(
            "this sync would delete {deletes} of {} memos; confirm to go on",
            tracked_paths.len()
        ));
        run.rep.can_allow = true;
        return Ok(());
    }

    for (id, e, act) in plan {
        apply(run, remote, &id, &e, act)?;
    }

    // Memos new on this PC.
    let left: Vec<String> = untracked
        .iter()
        .filter(|p| !used.contains(*p))
        .cloned()
        .collect();
    for p in left {
        new_local(run, loc, remote, &p, first)?;
    }

    memos_new_on_drive(run, loc, remote)
}

/// What to do with a tracked memo, from its local file and its Drive item.
fn plan_act(loc: &Local, e: &Entry, lpath: Option<&String>, r: Option<&Item>) -> Act {
    match (lpath, r) {
        (Some(lp), Some(it)) => {
            let lm = &loc.memos[lp].md5;
            let lc = *lm != e.md5;
            if it.live() {
                let rc = it.md5() != e.md5;
                match (lc, rc) {
                    (false, false) => Act::Keep { lpath: lp.clone() },
                    (true, false) => Act::Upload { lpath: lp.clone() },
                    // Drive's text was written by a PC that never saw this
                    // PC's last upload (two uploads at once): keep both.
                    (false, true) if lost_update(it, &e.md5) => Act::Conflict { lpath: lp.clone() },
                    (false, true) => Act::Download { lpath: lp.clone() },
                    (true, true) if lm == it.md5() => Act::Settle { lpath: lp.clone() },
                    (true, true) => Act::Conflict { lpath: lp.clone() },
                }
            } else if lc {
                Act::Revive { lpath: lp.clone() }
            } else {
                Act::Trash { lpath: lp.clone() }
            }
        }
        (Some(lp), None) => Act::Recreate { lpath: lp.clone() },
        (None, Some(it)) if it.live() => {
            if it.md5() == e.md5 {
                Act::Tombstone
            } else {
                Act::Restore
            }
        }
        (None, _) => Act::Forget,
    }
}

/// Memos new on Drive: written here unless a file of that name is in the way.
fn memos_new_on_drive(
    run: &mut Run,
    loc: &Local,
    remote: &mut BTreeMap<String, Item>,
) -> Result<(), Stop> {
    let tracked_ids: BTreeSet<String> = run.st.items.keys().cloned().collect();
    let new: Vec<Item> = remote
        .values()
        .filter(|i| i.kind == Kind::Memo && i.live() && !tracked_ids.contains(&i.f.id))
        .cloned()
        .collect();
    for it in new {
        if local::frozen(loc, &it.f.name) {
            continue;
        }
        let text = run.r.download(&it.f.id)?;
        if md5_hex(text.as_bytes()) != it.md5() {
            run.rep.errors.push(format!(
                "{}: download did not match Drive's checksum",
                it.f.name
            ));
            continue;
        }
        let mut path = it.f.name.clone();
        let wrote = match local::write_if(run.root, &path, None, &text) {
            Ok(true) => true,
            Ok(false) => {
                if local::md5_of(run.root, &path).ok().flatten().as_deref() == Some(it.md5()) {
                    true
                } else {
                    path = local::free_path(
                        run.root,
                        parent_of(&it.f.name),
                        it.f.name.rsplit('/').next().unwrap_or(""),
                    );
                    match local::write_if(run.root, &path, None, &text) {
                        Ok(w) => {
                            if w {
                                run.upd(remote, &it.f.id, Some(&path), &BTreeMap::new(), None)?;
                            }
                            w
                        }
                        Err(e) => {
                            run.io(&path, &e);
                            false
                        }
                    }
                }
            }
            Err(e) => {
                run.io(&path, &e);
                false
            }
        };
        if wrote {
            run.rep.down += 1;
            run.track(&it.f.id, Kind::Memo, &path, it.md5(), "");
        }
    }
    Ok(())
}

/// A memo on this PC with no Drive item yet.
fn new_local(
    run: &mut Run,
    loc: &Local,
    remote: &mut BTreeMap<String, Item>,
    p: &str,
    first: bool,
) -> Result<(), Stop> {
    let lf: &LFile = &loc.memos[p];
    let tracked: BTreeSet<String> = run.st.items.keys().cloned().collect();
    let same_path: Vec<Item> = remote
        .values()
        .filter(|i| i.kind == Kind::Memo && i.f.name == p && !tracked.contains(&i.f.id))
        .cloned()
        .collect();
    // A live item at the same path.
    if let Some(it) = same_path.iter().find(|i| i.live()) {
        if it.md5() == lf.md5 {
            run.track(&it.f.id, Kind::Memo, p, &lf.md5, "");
            return Ok(());
        }
        // Two different memos with one name: this one moves aside.
        let to = local::free_path(run.root, parent_of(p), p.rsplit('/').next().unwrap_or(p));
        match local::move_if(run.root, p, &to, &lf.md5) {
            Ok(Some(dest)) => {
                let f = run.create(remote, Kind::Memo, &dest, &lf.text)?;
                run.rep.up += 1;
                run.track(&f.id, Kind::Memo, &dest, &lf.md5, "");
            }
            Ok(None) => {}
            Err(e) => run.io(p, &e),
        }
        return Ok(());
    }
    // A tombstone at the same path (I3, I4).
    if let Some(it) = same_path.iter().find(|i| !i.live()) {
        let restored = run.st.seen_gone.contains(&it.f.id);
        if !restored && first && it.md5() == lf.md5 {
            // Deleted on another PC while this PC knew nothing: to the trash.
            match local::trash_if(run.root, p, &lf.md5) {
                Ok(Some(_)) => {
                    run.rep.trashed += 1;
                    // Restored from the trash later: that is the user's wish.
                    run.st.seen_gone.push(it.f.id.clone());
                    run.save();
                }
                Ok(None) => {}
                Err(e) => run.io(p, &e),
            }
            return Ok(());
        }
        if !run.fresh(remote, &it.f.id)? {
            return Ok(());
        }
        let f = run.upd(remote, &it.f.id, Some(p), &ungone(), Some(&lf.text))?;
        run.st.seen_gone.retain(|g| *g != it.f.id);
        run.rep.up += 1;
        let md5 = if f.md5.is_empty() {
            lf.md5.clone()
        } else {
            f.md5.clone()
        };
        run.track(&f.id, Kind::Memo, p, &md5, "");
        return Ok(());
    }
    let f = run.create(remote, Kind::Memo, p, &lf.text)?;
    run.rep.up += 1;
    run.track(&f.id, Kind::Memo, p, &lf.md5, "");
    Ok(())
}

fn apply(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    e: &Entry,
    act: Act,
) -> Result<(), Stop> {
    match act {
        Act::Freeze(why) => run.rep.frozen.push(why),
        Act::Forget => run.untrack(id),
        Act::Keep { lpath } | Act::Settle { lpath } => apply_keep(run, remote, id, e, &lpath)?,
        Act::Upload { lpath } => apply_upload(run, remote, id, e, &lpath)?,
        Act::Download { lpath } => apply_download(run, remote, id, e, &lpath)?,
        Act::Conflict { lpath } => apply_conflict(run, remote, id, e, &lpath)?,
        Act::Trash { lpath } => apply_trash(run, remote, id, e, &lpath),
        Act::Revive { lpath } => apply_revive(run, remote, id, e, &lpath)?,
        Act::Recreate { lpath } => apply_recreate(run, remote, id, &lpath)?,
        Act::Tombstone => apply_tombstone(run, remote, id)?,
        Act::Restore => apply_restore(run, remote, id)?,
    }
    Ok(())
}

/// A file's text and its MD5; `None` when it cannot be read or is not UTF-8.
fn local_file(run: &Run, p: &str) -> Option<(String, String)> {
    let bytes = std::fs::read(local::abs(run.root, p)).ok()?;
    let md5 = md5_hex(&bytes);
    String::from_utf8(bytes).ok().map(|t| (t, md5))
}

/// What `Act::Keep` does.
fn apply_keep(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    e: &Entry,
    lpath: &str,
) -> Result<(), Stop> {
    let it = remote[id].clone();
    let md5 = it.md5().to_string();
    let final_path = paths(run, remote, id, e, lpath, &it, &md5)?;
    run.track(id, Kind::Memo, &final_path, &md5, "");
    Ok(())
}

/// What `Act::Upload` does.
fn apply_upload(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    e: &Entry,
    lpath: &str,
) -> Result<(), Stop> {
    let Some((text, md5)) = local_file(run, lpath) else {
        return Ok(());
    };
    if text.is_empty() && e.md5 != EMPTY_MD5 {
        run.rep
            .frozen
            .push(format!("{lpath}: empty now; not sent (edit it to send)"));
        return Ok(());
    }
    // Drive has no If-Match: look again just before (§4).
    if !run.fresh(remote, id)? {
        return Ok(()); // changed meanwhile: the next run sorts it out
    }
    let it = remote[id].clone();
    let name = path_choice(e, lpath, &it);
    let f = run.upd(
        remote,
        id,
        (name != it.f.name).then_some(name.as_str()),
        &history_after(&it),
        Some(&text),
    )?;
    run.rep.up += 1;
    let rmd5 = if f.md5.is_empty() {
        md5.clone()
    } else {
        f.md5.clone()
    };
    let final_path = local_path_follow(run, lpath, &name, &rmd5);
    run.track(id, Kind::Memo, &final_path, &rmd5, "");
    Ok(())
}

/// What `Act::Download` does.
fn apply_download(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    e: &Entry,
    lpath: &str,
) -> Result<(), Stop> {
    let it = remote[id].clone();
    let text = run.r.download(id)?;
    if md5_hex(text.as_bytes()) != it.md5() {
        run.rep
            .errors
            .push(format!("{lpath}: download did not match Drive's checksum"));
        return Ok(());
    }
    match local::write_if(run.root, lpath, Some(&e.md5), &text) {
        Ok(true) => {
            run.rep.down += 1;
            let md5 = it.md5().to_string();
            let final_path = paths(run, remote, id, e, lpath, &it, &md5)?;
            run.track(id, Kind::Memo, &final_path, &md5, "");
        }
        Ok(false) => {} // the window saved meanwhile: a conflict next run
        Err(err) => run.io(lpath, &err),
    }
    Ok(())
}

/// What `Act::Conflict` does.
fn apply_conflict(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    e: &Entry,
    lpath: &str,
) -> Result<(), Stop> {
    let it = remote[id].clone();
    let rtext = run.r.download(id)?;
    let rmd5 = md5_hex(rtext.as_bytes());
    if rmd5 != it.md5() {
        run.rep
            .errors
            .push(format!("{lpath}: download did not match Drive's checksum"));
        return Ok(());
    }
    let Some((ltext, lmd5)) = local_file(run, lpath) else {
        return Ok(());
    };
    // Drive's text becomes a conflict copy: on Drive first, then here.
    let mut cpath = local::conflict_path(lpath, &rmd5);
    let have = local::md5_of(run.root, &cpath).ok().flatten();
    if have.as_deref().is_some_and(|m| m != rmd5) {
        cpath = local::free_path(
            run.root,
            parent_of(&cpath),
            cpath.rsplit('/').next().unwrap_or(""),
        );
    }
    let cf = run.create(remote, Kind::Memo, &cpath, &rtext)?;
    if have.as_deref() != Some(rmd5.as_str()) {
        match local::write_if(run.root, &cpath, None, &rtext) {
            Ok(true) => {}
            Ok(false) => {
                run.rep
                    .errors
                    .push(format!("{cpath}: could not write the conflict copy"));
                return Ok(());
            }
            Err(err) => {
                run.io(&cpath, &err);
                return Ok(());
            }
        }
    }
    run.track(&cf.id, Kind::Memo, &cpath, &rmd5, "");
    run.rep.conflicts.push(cpath);
    // Only now this PC's text goes over Drive's (unless a third PC
    // changed it meanwhile: then the next run makes another copy).
    if !run.fresh(remote, id)? {
        return Ok(());
    }
    let name = path_choice(e, lpath, &it);
    let f = run.upd(
        remote,
        id,
        (name != it.f.name).then_some(name.as_str()),
        &history_after(&it),
        Some(&ltext),
    )?;
    run.rep.up += 1;
    let md5 = if f.md5.is_empty() {
        lmd5
    } else {
        f.md5.clone()
    };
    let final_path = local_path_follow(run, lpath, &name, &md5);
    run.track(id, Kind::Memo, &final_path, &md5, "");
    Ok(())
}

/// What `Act::Trash` does.
fn apply_trash(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    e: &Entry,
    lpath: &str,
) {
    let it = remote[id].clone();
    match local::trash_if(run.root, lpath, &e.md5) {
        Ok(Some(_)) => {
            run.rep.trashed += 1;
            run.st.seen_gone.push(it.f.id.clone());
            run.untrack(id);
        }
        Ok(None) => {} // edited meanwhile: revived next run
        Err(err) => run.io(lpath, &err),
    }
}

/// What `Act::Revive` does.
fn apply_revive(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    e: &Entry,
    lpath: &str,
) -> Result<(), Stop> {
    let Some((text, md5)) = local_file(run, lpath) else {
        return Ok(());
    };
    if text.is_empty() && e.md5 != EMPTY_MD5 {
        run.rep
            .frozen
            .push(format!("{lpath}: empty now; not sent (edit it to send)"));
        return Ok(());
    }
    if !run.fresh(remote, id)? {
        return Ok(());
    }
    let mut props = history_after(&remote[id]);
    props.insert("gone".into(), None);
    let f = run.upd(remote, id, Some(lpath), &props, Some(&text))?;
    run.rep.up += 1;
    let md5 = if f.md5.is_empty() { md5 } else { f.md5.clone() };
    run.track(id, Kind::Memo, lpath, &md5, "");
    Ok(())
}

/// What `Act::Recreate` does.
fn apply_recreate(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    lpath: &str,
) -> Result<(), Stop> {
    let Some((text, md5)) = local_file(run, lpath) else {
        return Ok(());
    };
    let f = run.create(remote, Kind::Memo, lpath, &text)?;
    run.rep.up += 1;
    run.st.items.remove(id);
    run.track(&f.id, Kind::Memo, lpath, &md5, "");
    Ok(())
}

/// What `Act::Tombstone` does.
fn apply_tombstone(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
) -> Result<(), Stop> {
    if !run.fresh(remote, id)? {
        return Ok(()); // edited elsewhere meanwhile: restored next run
    }
    run.upd(remote, id, None, &gone_now(run.now), None)?;
    run.rep.tombstoned += 1;
    run.untrack(id);
    Ok(())
}

/// What `Act::Restore` does.
fn apply_restore(run: &mut Run, remote: &mut BTreeMap<String, Item>, id: &str) -> Result<(), Stop> {
    let it = remote[id].clone();
    let text = run.r.download(id)?;
    if md5_hex(text.as_bytes()) != it.md5() {
        run.rep.errors.push(format!(
            "{}: download did not match Drive's checksum",
            it.f.name
        ));
        return Ok(());
    }
    let mut path = it.f.name.clone();
    if local::abs(run.root, &path).exists() {
        path = local::free_path(
            run.root,
            parent_of(&path),
            path.rsplit('/').next().unwrap_or(""),
        );
    }
    match local::write_if(run.root, &path, None, &text) {
        Ok(true) => {
            if path != it.f.name {
                run.upd(remote, id, Some(&path), &BTreeMap::new(), None)?;
            }
            run.rep.down += 1;
            run.track(id, Kind::Memo, &path, it.md5(), "");
        }
        Ok(false) => {}
        Err(err) => run.io(&path, &err),
    }
    Ok(())
}

/// The path both sides should have (I1): one side moved, that one; both
/// moved, this PC's.
fn path_choice(e: &Entry, lpath: &str, it: &Item) -> String {
    if lpath == e.path {
        it.f.name.clone()
    } else {
        lpath.to_string()
    }
}

/// After an upload that may have taken Drive's path: move the file here
/// if Drive's path won. Returns where the file is.
fn local_path_follow(run: &mut Run, lpath: &str, want: &str, md5: &str) -> String {
    if lpath == want {
        return lpath.to_string();
    }
    match local::move_if(run.root, lpath, want, md5) {
        Ok(Some(dest)) => {
            run.rep.moved += 1;
            dest
        }
        _ => lpath.to_string(),
    }
}

/// Settle the path of an item whose content is the same on both sides.
fn paths(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    id: &str,
    e: &Entry,
    lpath: &str,
    it: &Item,
    md5: &str,
) -> Result<String, Stop> {
    let want = path_choice(e, lpath, it);
    let mut have = lpath.to_string();
    if have != want {
        have = local_path_follow(run, lpath, &want, md5);
    }
    if have != it.f.name {
        run.upd(remote, id, Some(&have), &BTreeMap::new(), None)?;
        run.rep.moved += 1;
    }
    Ok(have)
}

// ---------------------------------------------------------------- boards

/// Three-way merge of two board.json texts (I6): top-level keys and each
/// card on its own; a side that changed a key wins over one that did not;
/// both changed: this PC's. A card deleted on one side and changed on the
/// other stays.
#[must_use]
pub fn merge_board(base: &str, here: &str, there: &str) -> Option<String> {
    let obj = |t: &str| {
        serde_json::from_str::<Value>(t)
            .ok()
            .and_then(|v| v.as_object().cloned())
    };
    let b = obj(base).unwrap_or_default();
    let (h, t) = (obj(here)?, obj(there)?);
    let mut out = merge_maps(&b, &h, &t, true);
    // Cards: per card.
    let cards = |m: &Map<String, Value>| {
        m.get("cards")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    };
    let merged_cards = merge_maps(&cards(&b), &cards(&h), &cards(&t), false);
    out.insert("cards".into(), Value::Object(merged_cards));
    Some(serde_json::to_string_pretty(&Value::Object(out)).unwrap_or_default() + "\n")
}

fn merge_maps(
    b: &Map<String, Value>,
    h: &Map<String, Value>,
    t: &Map<String, Value>,
    skip_cards: bool,
) -> Map<String, Value> {
    let keys: BTreeSet<&String> = b.keys().chain(h.keys()).chain(t.keys()).collect();
    let mut out = Map::new();
    for k in keys {
        if skip_cards && k == "cards" {
            continue;
        }
        let (bv, hv, tv) = (b.get(k), h.get(k), t.get(k));
        let pick = if hv != bv {
            // Changed here (or deleted here): unless deleted here while changed there.
            if hv.is_none() && tv != bv { tv } else { hv }
        } else if tv != bv {
            if tv.is_none() && hv != bv { hv } else { tv }
        } else {
            hv
        };
        if let Some(v) = pick {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

fn boards(run: &mut Run, remote: &mut BTreeMap<String, Item>) -> Result<(), Stop> {
    // Read again: the memos' moves may have changed board.json files.
    let loc = match local::scan(run.root) {
        Ok(l) => l,
        Err(e) => {
            run.io("boards", &e);
            return Ok(());
        }
    };
    let done = board_tracked(run, remote, &loc)?;
    board_new_local(run, remote, &loc, &done)?;
    board_new_remote(run, remote, &loc)
}

/// Boards the state knows: both sides compared, merged or carried over.
/// Returns the folders handled.
fn board_tracked(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    loc: &local::Local,
) -> Result<BTreeSet<String>, Stop> {
    let entries: Vec<(String, Entry)> = run
        .st
        .items
        .iter()
        .filter(|(_, e)| e.kind == Kind::Board)
        .map(|(i, e)| (i.clone(), e.clone()))
        .collect();
    let mut done: BTreeSet<String> = BTreeSet::new();
    for (id, e) in entries {
        let folder = local::board_folder(&e.path).unwrap_or("").to_string();
        done.insert(folder.clone());
        let l = loc.boards.get(&folder).cloned();
        let folder_here = folder.is_empty() || loc.dirs.contains(&folder);
        if !remote.contains_key(&id)
            && let Some(f) = run.r.get(&id)?
            && let Some(it) = item(f)
        {
            remote.insert(id.clone(), it);
        }
        let r = remote.get(&id).cloned();
        match (l, r) {
            (Some(l), Some(it)) if it.live() => {
                let (lc, rc) = (l.md5 != e.md5, it.md5() != e.md5);
                if lc && rc && l.md5 != it.md5() {
                    let there = run.r.download(&id)?;
                    let Some(merged) = merge_board(&e.base, &l.text, &there) else {
                        run.rep
                            .frozen
                            .push(format!("{}: unreadable layout left alone", e.path));
                        continue;
                    };
                    if !local::write_if(run.root, &e.path, Some(&l.md5), &merged).unwrap_or(false) {
                        continue;
                    }
                    let f = run.upd(remote, &id, None, &BTreeMap::new(), Some(&merged))?;
                    let md5 = md5_hex(merged.as_bytes());
                    let _ = f;
                    run.track(&id, Kind::Board, &e.path, &md5, &merged);
                } else if lc && rc {
                    run.track(&id, Kind::Board, &e.path, &l.md5, &l.text);
                } else if lc {
                    run.upd(remote, &id, None, &BTreeMap::new(), Some(&l.text))?;
                    run.track(&id, Kind::Board, &e.path, &l.md5, &l.text);
                } else if rc {
                    let there = run.r.download(&id)?;
                    if local::write_if(run.root, &e.path, Some(&l.md5), &there).unwrap_or(false) {
                        run.track(&id, Kind::Board, &e.path, it.md5(), &there);
                    }
                }
            }
            (Some(l), Some(_)) => {
                // Tombstoned elsewhere but the board is here: take it back.
                run.upd(remote, &id, None, &ungone(), Some(&l.text))?;
                run.track(&id, Kind::Board, &e.path, &l.md5, &l.text);
            }
            (Some(l), None) => {
                let f = run.create(remote, Kind::Board, &e.path, &l.text)?;
                run.st.items.remove(&id);
                run.track(&f.id, Kind::Board, &e.path, &l.md5, &l.text);
            }
            (None, Some(it)) if it.live() => {
                if folder_here {
                    let there = run.r.download(&id)?;
                    if local::write_if(run.root, &e.path, None, &there).unwrap_or(false) {
                        run.track(&id, Kind::Board, &e.path, it.md5(), &there);
                    }
                } else {
                    run.upd(remote, &id, None, &gone_now(run.now), None)?;
                    run.untrack(&id);
                }
            }
            (None, _) => run.untrack(&id),
        }
    }
    Ok(done)
}

/// Local boards the state does not know yet: joined to a twin on Drive or
/// uploaded.
fn board_new_local(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    loc: &local::Local,
    done: &BTreeSet<String>,
) -> Result<(), Stop> {
    let tracked: BTreeSet<String> = run.st.items.keys().cloned().collect();
    for (folder, l) in &loc.boards {
        if done.contains(folder) {
            continue;
        }
        let bp = local::board_path(folder);
        let twin = remote
            .values()
            .find(|i| {
                i.kind == Kind::Board && i.live() && i.f.name == bp && !tracked.contains(&i.f.id)
            })
            .cloned();
        if let Some(it) = twin {
            let there = run.r.download(&it.f.id)?;
            let merged = merge_board("", &l.text, &there).unwrap_or_else(|| l.text.clone());
            if merged != l.text
                && !local::write_if(run.root, &bp, Some(&l.md5), &merged).unwrap_or(false)
            {
                continue;
            }
            if md5_hex(merged.as_bytes()) != it.md5() {
                run.upd(remote, &it.f.id, None, &BTreeMap::new(), Some(&merged))?;
            }
            run.track(
                &it.f.id,
                Kind::Board,
                &bp,
                &md5_hex(merged.as_bytes()),
                &merged,
            );
        } else {
            let f = run.create(remote, Kind::Board, &bp, &l.text)?;
            run.track(&f.id, Kind::Board, &bp, &l.md5, &l.text);
        }
    }
    Ok(())
}

/// Boards on Drive that are not here yet.
fn board_new_remote(
    run: &mut Run,
    remote: &mut BTreeMap<String, Item>,
    loc: &local::Local,
) -> Result<(), Stop> {
    let tracked: BTreeSet<String> = run.st.items.keys().cloned().collect();
    let new: Vec<Item> = remote
        .values()
        .filter(|i| i.kind == Kind::Board && i.live() && !tracked.contains(&i.f.id))
        .cloned()
        .collect();
    for it in new {
        let folder = local::board_folder(&it.f.name).unwrap_or("").to_string();
        if !(folder.is_empty() || local::abs(run.root, &folder).is_dir())
            || loc.boards.contains_key(&folder)
        {
            continue;
        }
        let there = run.r.download(&it.f.id)?;
        if local::write_if(run.root, &it.f.name, None, &there).unwrap_or(false) {
            run.track(&it.f.id, Kind::Board, &it.f.name, it.md5(), &there);
        }
    }
    Ok(())
}

/// Board folders gone here get a tombstone; tombstoned ones go here only
/// when empty (I5); else the tombstone comes off.
fn dirs_remove(run: &mut Run, remote: &mut BTreeMap<String, Item>) -> Result<(), Stop> {
    let mut entries: Vec<(String, Entry)> = run
        .st
        .items
        .iter()
        .filter(|(_, e)| e.kind == Kind::Dir)
        .map(|(i, e)| (i.clone(), e.clone()))
        .collect();
    // Deepest first: a board's sub-boards go before it can be empty.
    entries.sort_by_key(|(_, e)| std::cmp::Reverse(e.path.matches('/').count()));
    for (id, e) in entries {
        let here = local::abs(run.root, &e.path);
        let r = match remote.get(&id) {
            Some(i) => Some(i.clone()),
            None => run.r.get(&id)?.and_then(item),
        };
        match (here.is_dir(), r) {
            (true, Some(it)) if !it.live() => {
                if local::remove_empty_dir(run.root, &e.path) {
                    run.untrack(&id);
                } else {
                    run.upd(remote, &id, None, &ungone(), None)?;
                }
            }
            (true, None) => {
                let f = run.create(remote, Kind::Dir, &e.path, "")?;
                run.st.items.remove(&id);
                run.track(&f.id, Kind::Dir, &e.path, EMPTY_MD5, "");
            }
            (true, Some(_)) => {}
            (false, Some(it)) if it.live() => {
                // Gone here: only when the file system says so.
                if matches!(std::fs::metadata(&here), Err(err) if err.kind() == std::io::ErrorKind::NotFound)
                {
                    run.upd(remote, &id, None, &gone_now(run.now), None)?;
                    run.untrack(&id);
                }
            }
            (false, _) => run.untrack(&id),
        }
    }
    Ok(())
}

/// Tombstones past their time go for good (only ones this PC does not track).
fn purge(run: &mut Run, remote: &BTreeMap<String, Item>) -> Result<(), Stop> {
    for it in remote.values() {
        if let Some(g) = it.gone
            && run.now - g > TOMBSTONE_MS
            && !run.st.items.contains_key(&it.f.id)
        {
            run.r.delete(&it.f.id)?;
            run.st.seen_gone.retain(|s| *s != it.f.id);
        }
    }
    Ok(())
}
