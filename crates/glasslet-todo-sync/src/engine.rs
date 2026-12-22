//! One Drive sync of Todo's data (TODO-SYNC-DESIGN §6, §7).
//!
//! 1. List Drive to the end (any error: stop).
//! 2. Read this PC's files under Todo's lock, then let it go.
//! 3. Nothing changed on either side: done (one request).
//! 4. Download what changed on Drive (any failure, a wrong md5: stop).
//! 5. Choose each document's base: the last agreed text, the one before
//!    it when Drive's generations show our upload was overwritten, or none.
//! 6. Merge in memory, check the safety stops.
//! 7. Write this PC under the lock (backups first; an app saved meanwhile:
//!    read and merge again), read the files back in that lock.
//! 8. Upload those very bytes, each document checked unchanged on Drive
//!    just before; what appears before what goes.
//! 9. Record a document's base only when both sides have it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use glasslet_drive::remote::{RFile, Remote};
use glasslet_google::hash::md5_hex;
use glasslet_google::http::NetError;
use glasslet_todo_core::merge::{self, Doc, DocName, Snapshot, TRASH_DOC};
use glasslet_todo_core::model::ms_of;
use glasslet_todo_core::store::DAY_MS;
use glasslet_todo_core::sync::{Apply, LocalDocs};
use glasslet_todo_core::{Roots, Store, WriteError, Zone};

use crate::backup;
use crate::state::{Agreed, State};

/// `appProperties.k` of Todo's documents (Memo has `memo|board|dir`,
/// settings `cfg`: never touched here).
pub const K_LIST: &str = "todo-list";
pub const K_DONE: &str = "todo-done";
pub const K_TRASH: &str = "todo-trash";
/// Generations kept in `appProperties.h`.
const GENERATIONS: usize = 8;
const CLOCK_STOP_MS: i64 = 24 * 3_600_000;
const CLOCK_WARN_MS: i64 = 10 * 60_000;
/// Tombstoned lists and twin documents on Drive are removed after this.
const DRIVE_TOMB_DAYS: i64 = 30;

#[derive(Clone, Debug)]
pub struct Opts {
    pub now: i64,
    /// The signed-in account (a change asks first).
    pub account: String,
    /// The user said go on past a safety stop.
    pub allow_deletes: bool,
    /// The user said join this PC's tasks with another account's.
    pub join_account: bool,
    /// Google's clock, when known (else Drive's modified times are used).
    pub server_now: Option<i64>,
    /// How long to wait for Todo's lock (short: the app may be saving).
    pub lock_wait: Duration,
    /// `<state>/todo`: the state file and the bases.
    pub state_dir: PathBuf,
    /// `<state>/sync/backup`.
    pub backup_root: PathBuf,
    /// Tests: a crash while this PC's files are written (after this many
    /// backed-up changes).
    pub crash_after: Option<usize>,
}

/// What one sync did.
/// The kind of a stop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Halt {
    /// `allow_deletes` would go on.
    pub can_allow: bool,
    /// The stop is the many tasks to the trash (`to_trash` says how many).
    pub trash_stop: bool,
    /// Stopped: another account's data (`join_account` goes on).
    pub join: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Documents uploaded.
    pub up: usize,
    /// Documents of this PC rewritten.
    pub down: usize,
    /// Tasks this sync sends to this PC's trash.
    pub to_trash: usize,
    /// Tasks deleted for good on this PC (another PC's purge).
    pub purged: usize,
    /// Losing values kept (`trash/conflicts/<file>`).
    pub aside: Vec<String>,
    pub restored_lists: Vec<String>,
    /// Live lists with the same name but different ids.
    pub same_names: Vec<String>,
    pub frozen: Vec<String>,
    /// Stopped before changing anything: why.
    pub blocked: Option<String>,
    /// What the stop is, when there is one.
    pub halt: Halt,
    /// Stopped: this PC's clock is more than a day off Google's.
    pub clock: Option<String>,
    /// More than ten minutes off.
    pub clock_warn: Option<String>,
    /// Sign in again.
    pub auth: bool,
    pub errors: Vec<String>,
    /// This PC's data changed (reload).
    pub changed: bool,
}

impl Report {
    #[must_use]
    pub fn ok(&self) -> bool {
        self.errors.is_empty() && self.blocked.is_none() && !self.auth && self.clock.is_none()
    }
}

/// Syncs `roots` with Drive. `save` is called whenever the state changed.
pub fn sync(
    roots: &Roots,
    st: &mut State,
    save: &mut dyn FnMut(&State),
    remote: &mut dyn Remote,
    o: &Opts,
) -> Report {
    let mut r = Report::default();
    if let Err(e) = run(roots, st, save, remote, o, &mut r) {
        r.errors.push(e);
    }
    if r.ok() {
        st.last_ok = o.now;
        st.last_error.clear();
    } else {
        st.last_error = r
            .clock
            .clone()
            .or(r.blocked.clone())
            .or(r.errors.first().cloned())
            .unwrap_or_else(|| "sign in again".into());
        log::warn!(
            "tasks Drive sync: {} (all: {})",
            st.last_error,
            r.errors.join("; ")
        );
    }
    st.frozen = r.frozen.clone();
    save(st);
    r
}

fn net(e: &NetError, r: &mut Report) -> String {
    if glasslet_drive::account::is_auth(e) {
        r.auth = true;
    }
    e.to_string()
}

fn kind_of(name: &str) -> &'static str {
    match merge::parse_name(name) {
        Some(DocName::Done(_)) => K_DONE,
        Some(DocName::Trash) => K_TRASH,
        _ => K_LIST,
    }
}

fn gone_prop(f: &RFile) -> Option<i64> {
    f.props.get("gone").and_then(|g| g.parse().ok())
}

fn generations(f: &RFile) -> Vec<(u64, String)> {
    f.props
        .get("h")
        .map(|h| {
            h.split(',')
                .filter_map(|x| x.split_once(':'))
                .filter_map(|(n, m)| Some((n.parse().ok()?, m.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn gen_of(f: &RFile) -> u64 {
    f.props.get("n").and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// Two texts of a document hold the same data.
fn same(name: &str, a: &str, b: &str) -> bool {
    a == b || merge::canon(name, a).is_some_and(|x| Some(x) == merge::canon(name, b))
}

fn read_local(roots: &Roots, o: &Opts) -> Result<LocalDocs, String> {
    Store::read_sync(roots, o.lock_wait).map_err(|e| format!("reading the data folder: {e}"))
}

/// Each name's live Drive files (smallest id first), and twins marked `dup`.
type Listed = (BTreeMap<String, Vec<RFile>>, Vec<RFile>);

fn listed(files: Vec<RFile>) -> Listed {
    let mut live: BTreeMap<String, Vec<RFile>> = BTreeMap::new();
    let mut dups = Vec::new();
    for f in files {
        if !f.props.get("k").is_some_and(|k| k.starts_with("todo-"))
            || merge::parse_name(&f.name).is_none()
        {
            continue;
        }
        if f.props.contains_key("dup") {
            dups.push(f);
        } else {
            live.entry(f.name.clone()).or_default().push(f);
        }
    }
    for v in live.values_mut() {
        v.sort_by(|a, b| a.id.cmp(&b.id));
    }
    (live, dups)
}

/// Nothing changed on either side since the last agreement.
fn unchanged(st: &State, local: &LocalDocs, live: &BTreeMap<String, Vec<RFile>>) -> bool {
    let names: BTreeSet<&String> = local
        .docs
        .keys()
        .chain(live.keys())
        .chain(st.docs.keys())
        .collect();
    names.into_iter().all(|n| {
        // A deleted list's document no one here knows: nothing to do.
        let Some(ds) = st.docs.get(n) else {
            return !local.docs.contains_key(n)
                && live
                    .get(n)
                    .is_some_and(|v| v.iter().all(|f| gone_prop(f).is_some()));
        };
        let here = local
            .docs
            .get(n)
            .is_some_and(|d| md5_hex(d.text.as_bytes()) == ds.local_md5 && d.deleted == ds.deleted);
        let there = live.get(n).is_some_and(|v| {
            v.len() == 1
                && v[0].id == ds.id
                && v[0].md5 == ds.drive_md5
                && gone_prop(&v[0]) == ds.deleted
        });
        here && there
    })
}

fn modified_ms(f: &RFile) -> Option<i64> {
    f.modified.as_str().pipe_ms()
}

trait PipeMs {
    fn pipe_ms(&self) -> Option<i64>;
}

impl PipeMs for str {
    fn pipe_ms(&self) -> Option<i64> {
        if self.is_empty() {
            None
        } else {
            ms_of(Some(self))
        }
    }
}

/// Tasks live in a list, by id.
fn live_ids(s: &Snapshot) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in s.lists.values().filter(|l| l.deleted.is_none()) {
        out.extend(
            l.list
                .items
                .iter()
                .chain(l.done.iter().flat_map(|d| d.items.iter()))
                .map(|t| t.id.clone()),
        );
    }
    out
}

fn all_ids(s: &Snapshot) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = s.trash.keys().cloned().collect();
    for l in s.lists.values() {
        out.extend(
            l.list
                .items
                .iter()
                .chain(l.done.iter().flat_map(|d| d.items.iter()))
                .map(|t| t.id.clone()),
        );
    }
    out
}

fn strip(d: &mut merge::Decoded, frozen: &BTreeSet<String>) {
    for id in frozen {
        d.snap.lists.remove(id);
    }
}

fn frozen_doc(name: &str, frozen: &BTreeSet<String>) -> bool {
    matches!(merge::parse_name(name), Some(DocName::List(id) | DocName::Done(id)) if frozen.contains(&id))
}

/// An aside's file: `<date>-<id>-<md5 6>.json`, named by its content.
fn aside_file(a: &merge::Aside, now: i64) -> (String, String) {
    let text =
        serde_json::to_string_pretty(&serde_json::json!({"v": 1, "list": a.list, "item": a.task}))
            .unwrap_or_default()
            + "\n";
    let date = Zone::system().rfc3339(now)[..10].to_string();
    let id: String =
        a.id.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .take(60)
            .collect();
    (
        format!("{date}-{id}-{}.json", &md5_hex(text.as_bytes())[..6]),
        text,
    )
}

/// Each name's first live Drive file with its text.
type DriveDocs = BTreeMap<String, (RFile, String)>;

/// A twin: another live file of a name, with its text.
type Twin = (String, RFile, String);

/// The clock (§7.4): Google's, else no Drive file is from the future.
/// `true`: it is off by more than a day, the report says so, stop.
fn check_clock(
    st: &mut State,
    remote: &mut dyn Remote,
    o: &Opts,
    r: &mut Report,
    live: &BTreeMap<String, Vec<RFile>>,
    server_now: Option<i64>,
) -> Result<bool, String> {
    let latest = live.values().flatten().filter_map(modified_ms).max();
    let mut skew = match server_now {
        Some(s) => Some(o.now - s),
        None => match latest {
            Some(m) if m > o.now + CLOCK_STOP_MS => Some(o.now - m),
            _ => st.skew,
        },
    };
    // Off by a day at the last upload: measure again (the clock may be set
    // now) by touching one document's metadata.
    if server_now.is_none() && skew == st.skew && skew.is_some_and(|s| s.abs() > CLOCK_STOP_MS) {
        let probe = live.values().flatten().next().cloned();
        skew = match probe {
            Some(f) => {
                let after = remote
                    .update(&f.id, None, &BTreeMap::new(), None)
                    .map_err(|e| net(&e, r))?;
                // Not moved: Drive did not stamp it now, so it tells nothing
                // (Drive's answers carry Google's clock, `server_now`, so
                // this probe is only for a remote without one).
                if after.modified == f.modified {
                    None
                } else {
                    after.modified.as_str().pipe_ms().map(|m| o.now - m)
                }
            }
            None => None,
        };
        st.skew = skew;
    }
    if let Some(s) = skew {
        if s.abs() > CLOCK_STOP_MS {
            r.clock = Some(format!(
                "this PC's clock is {} hours off Google's; set the clock",
                s.abs() / 3_600_000
            ));
            return Ok(true);
        }
        if s.abs() > CLOCK_WARN_MS {
            r.clock_warn = Some(format!(
                "this PC's clock is {} minutes off",
                s.abs() / 60_000
            ));
        }
    }
    if server_now.is_some() {
        st.skew = skew;
    }
    Ok(false)
}

/// What changed on Drive, downloaded (the base is Drive's text when it did
/// not): each name's first file, and the twins after it.
fn download_live(
    st: &State,
    remote: &mut dyn Remote,
    o: &Opts,
    r: &mut Report,
    live: &BTreeMap<String, Vec<RFile>>,
) -> Result<(DriveDocs, Vec<Twin>), String> {
    let mut drive: BTreeMap<String, (RFile, String)> = BTreeMap::new();
    let mut twins: Vec<(String, RFile, String)> = Vec::new();
    for (name, fs) in live {
        for (i, f) in fs.iter().enumerate() {
            let known = st
                .docs
                .get(name)
                .filter(|d| d.id == f.id && d.drive_md5 == f.md5)
                .and_then(|_| st.base(&o.state_dir, name));
            let text = if let Some(t) = known {
                t
            } else {
                let t = remote.download(&f.id).map_err(|e| net(&e, r))?;
                if md5_hex(t.as_bytes()) != f.md5 {
                    return Err(format!(
                        "{name}: the download does not match Drive's checksum; trying again later"
                    ));
                }
                t
            };
            if i == 0 {
                drive.insert(name.clone(), (f.clone(), text));
            } else {
                twins.push((name.clone(), f.clone(), text));
            }
        }
    }
    Ok((drive, twins))
}

/// The last agreed text of each Drive document, where it can be told (a
/// lost or overwritten base is none).
fn read_bases(st: &State, o: &Opts, drive: &DriveDocs) -> BTreeMap<String, Doc> {
    let mut base_docs: BTreeMap<String, Doc> = BTreeMap::new();
    // Lists with a document this PC agreed on whose base is lost: no base
    // for the whole list (a list file without its done file's base would
    // read as "the done file was empty").
    let mut no_base: BTreeSet<String> = BTreeSet::new();
    for (name, (f, _)) in drive {
        let Some(ds) = st.docs.get(name) else {
            continue;
        };
        let doc = if ds.id != f.id {
            None
        } else if f.md5 == ds.drive_md5 {
            st.base(&o.state_dir, name).map(|text| Doc {
                text,
                deleted: ds.deleted,
            })
        } else {
            let h = generations(f);
            let ours = h.iter().find(|(n, _)| *n == ds.n);
            // Only generations after ours, and all eight: ours aged out.
            let aged_out = h.len() >= GENERATIONS && h.iter().all(|(n, _)| *n > ds.n);
            let prev = || {
                let prev_fits = h.iter().any(|(n, m)| {
                    *n == ds.prev_n && !m.is_empty() && ds.prev_md5.starts_with(m.as_str())
                });
                if prev_fits {
                    st.prev_base(&o.state_dir, name).map(|text| Doc {
                        text,
                        deleted: ds.prev_deleted,
                    })
                } else {
                    None
                }
            };
            match ours {
                // Our upload was overwritten: the base before it, if it fits.
                Some((_, m)) if !ds.drive_md5.starts_with(m.as_str()) => prev(),
                Some(_) => st.base(&o.state_dir, name).map(|text| Doc {
                    text,
                    deleted: ds.deleted,
                }),
                None if aged_out => st.base(&o.state_dir, name).map(|text| Doc {
                    text,
                    deleted: ds.deleted,
                }),
                // Ours is not there but older ones are: an upload that saw an
                // older generation overwrote ours.
                None => prev(),
            }
        };
        match doc {
            Some(d) => {
                base_docs.insert(name.clone(), d);
            }
            None => {
                if let Some(DocName::List(id) | DocName::Done(id)) = merge::parse_name(name) {
                    no_base.insert(id);
                }
            }
        }
    }
    base_docs.retain(|n, _| !matches!(merge::parse_name(n), Some(DocName::List(id) | DocName::Done(id)) if no_base.contains(&id)));
    base_docs
}

/// Drive's documents as read; a done file without its list gets this PC's
/// list.
fn drive_docs_of(drive: &DriveDocs, local: &LocalDocs) -> BTreeMap<String, Doc> {
    let mut drive_docs: BTreeMap<String, Doc> = drive
        .iter()
        .map(|(n, (f, t))| {
            (
                n.clone(),
                Doc {
                    text: t.clone(),
                    deleted: gone_prop(f),
                },
            )
        })
        .collect();
    // A done file on Drive without its list (an upload cut short): this
    // PC's list stands for it, so the list goes up instead of freezing.
    let orphans: Vec<String> = drive_docs
        .keys()
        .filter_map(|n| match merge::parse_name(n) {
            Some(DocName::Done(id)) if !drive_docs.contains_key(&merge::list_doc(&id)) => Some(id),
            _ => None,
        })
        .collect();
    for id in orphans {
        if let Some(l) = local.docs.get(&merge::list_doc(&id)) {
            drive_docs.insert(merge::list_doc(&id), l.clone());
        }
    }
    drive_docs
}

/// The lists left alone this run (they do not read, or a task moved into
/// one that does not), with why in `r.frozen`. A trash that does not read
/// stops the sync.
fn freeze_set(
    r: &mut Report,
    here: &merge::Decoded,
    there: &merge::Decoded,
    t2s: &[merge::Decoded],
) -> Result<BTreeSet<String>, String> {
    if here.trash_frozen || there.trash_frozen || t2s.iter().any(|t| t.trash_frozen) {
        r.frozen.push(TRASH_DOC.into());
        return Err(format!(
            "the trash does not read; nothing synced ({})",
            here.problems
                .iter()
                .chain(there.problems.iter())
                .chain(t2s.iter().flat_map(|t| t.problems.iter()))
                .cloned()
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    let mut frozen: BTreeSet<String> = here.frozen.union(&there.frozen).cloned().collect();
    r.frozen = here
        .problems
        .iter()
        .chain(there.problems.iter())
        .cloned()
        .collect();
    for t2 in t2s {
        frozen.extend(t2.frozen.iter().cloned());
        r.frozen
            .extend(t2.problems.iter().map(|p| format!("{p} (a twin)")));
    }
    // A task moved into a frozen list: the list it left is left alone
    // too (else this PC sends it back there and drops the move, §7.2 5).
    // (Only while the other side still has that task in it.)
    loop {
        let mut more: Vec<(String, String)> = Vec::new();
        for (x, y) in [(&here, &there), (&there, &here)] {
            for (lid, ls) in x
                .snap
                .lists
                .iter()
                .filter(|(lid, _)| !frozen.contains(*lid))
            {
                let still = |id: &str| {
                    y.snap
                        .lists
                        .get(lid)
                        .is_some_and(|l| l.list.items.iter().any(|t| t.id == id))
                };
                if let Some(to) = ls.list.gone.iter().find_map(|g| {
                    g.to.as_ref()
                        .filter(|to| g.why == "moved" && frozen.contains(*to) && still(&g.id))
                }) {
                    more.push((lid.clone(), to.clone()));
                }
            }
        }
        if more.is_empty() {
            break;
        }
        for (lid, to) in more {
            if frozen.insert(lid.clone()) {
                r.frozen.push(format!(
                    "{}: a task moved to {to}, which is left alone",
                    merge::list_doc(&lid)
                ));
            }
        }
    }
    Ok(frozen)
}

/// The safety stops (§7.4): a merge that would take many tasks away, or a
/// list with open tasks, is not applied. `true`: stopped, `r.blocked` says
/// why. Counts what goes in `r`.
fn safety_stop(
    report: &mut Report,
    opts: &Opts,
    here: &merge::Decoded,
    merged: &merge::Merged,
) -> bool {
    let (lh, lr) = (live_ids(&here.snap), live_ids(&merged.result));
    let in_trash: BTreeSet<String> = all_ids(&merged.result).difference(&lr).cloned().collect();
    let to_trash = lh.iter().filter(|id| in_trash.contains(*id)).count();
    let aside: BTreeSet<&str> = merged.aside.iter().map(|a| a.id.as_str()).collect();
    let result_all = all_ids(&merged.result);
    let purged = all_ids(&here.snap)
        .iter()
        .filter(|id| !result_all.contains(*id) && !aside.contains(id.as_str()))
        .count();
    // Live tasks deleted for good count as going too (kept aside or not).
    let purged_live = lh.iter().filter(|id| !result_all.contains(*id)).count();
    report.to_trash = to_trash;
    report.purged = purged;
    if !opts.allow_deletes {
        let count = lh.len();
        let going = to_trash + purged_live;
        let mass = (going > 10 && going * 2 >= count) || (going >= 3 && going == count);
        report.halt.trash_stop = mass && purged_live == 0;
        // Open tasks that go with the list: still in it (deleted), or
        // nowhere live when it is gone. (Not those moved to another list
        // first: a list folded into another, TODO-SYNC-DESIGN §12.1.)
        let goes_with = |id: &String, l: &merge::ListSet| match merged.result.lists.get(id) {
            Some(x) => x.deleted.is_some() && x.list.items.iter().any(|t| !t.done),
            None => l.list.items.iter().any(|t| !t.done && !lr.contains(&t.id)),
        };
        let open_list = here
            .snap
            .lists
            .iter()
            .filter(|(id, l)| l.deleted.is_none() && goes_with(id, l))
            .map(|(_, l)| l.list.name.clone())
            .next();
        let stop = if mass && purged_live > 0 {
            Some(format!(
                "this sync would take {going} of {count} tasks away ({purged_live} for good, emptied on another PC)"
            ))
        } else if mass {
            Some(format!(
                "this sync would move {to_trash} of {count} tasks to the trash"
            ))
        } else if let Some(name) = open_list {
            Some(format!(
                "this sync would move the list {name} with open tasks to the trash"
            ))
        } else if purged > 10 {
            Some(format!(
                "this sync would delete {purged} tasks for good (emptied on another PC)"
            ))
        } else {
            None
        };
        if let Some(s) = stop {
            report.blocked = Some(s);
            report.halt.can_allow = true;
            return true;
        }
    }
    false
}

/// Names shared by more than one live list.
fn same_names(s: &Snapshot) -> Vec<String> {
    let mut names: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (id, l) in s.lists.iter().filter(|(_, l)| l.deleted.is_none()) {
        names.entry(l.list.name.clone()).or_default().push(id);
    }
    names
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(n, _)| n)
        .collect()
}

/// Whether this PC's copy of a document differs from `d`.
fn differs(local: &LocalDocs, n: &str, d: &Doc) -> bool {
    local
        .docs
        .get(n)
        .is_none_or(|l| l.deleted != d.deleted || !same(n, &l.text, &d.text))
}

/// Each twin read as Drive's documents with its own file in place of the
/// first one of its name.
fn decode_twins(drive_docs: &BTreeMap<String, Doc>, twins: &[Twin]) -> Vec<merge::Decoded> {
    let mut t2s = Vec::new();
    for (name, f, text) in twins {
        let mut docs = drive_docs.clone();
        if let Some(d) = docs.get_mut(name) {
            d.text.clone_from(text);
            d.deleted = gone_prop(f);
        }
        t2s.push(merge::decode(&docs));
    }
    t2s
}

/// What Drive holds, for a merge.
struct DriveView<'a> {
    /// Each document as on Drive.
    docs: &'a BTreeMap<String, Doc>,
    /// The last agreed text of each.
    bases: &'a BTreeMap<String, Doc>,
    /// Other live files of the same names.
    twins: &'a [Twin],
}

/// Merges, checks and writes this PC (again when an app saved meanwhile).
/// The documents as on disk after it, and the frozen lists; `None`: the
/// sync stopped, `r` says why.
fn merge_and_write(
    roots: &Roots,
    st: &mut State,
    o: &Opts,
    r: &mut Report,
    mut local: LocalDocs,
    view: &DriveView,
) -> Result<Option<(LocalDocs, BTreeSet<String>)>, String> {
    let (drive_docs, base_docs, twins) = (view.docs, view.bases, view.twins);
    let mut tries = 0;
    loop {
        let mut here = merge::decode(&local.docs);
        let mut there = merge::decode(drive_docs);
        let mut base = merge::decode(base_docs);
        // Twins read first: one that does not read freezes its list too
        // (never merged away and marked).
        let t2s = decode_twins(drive_docs, twins);
        let frozen = freeze_set(r, &here, &there, &t2s)?;
        strip(&mut here, &frozen);
        strip(&mut there, &frozen);
        strip(&mut base, &frozen);
        let mo = merge::Opts {
            now: o.now,
            frozen: frozen.clone(),
        };
        let mut twin_aside = Vec::new();
        for mut t2 in t2s.clone() {
            strip(&mut t2, &frozen);
            let tm = merge::merge(None, &there.snap, &t2.snap, &mo)?;
            twin_aside.extend(tm.aside);
            there.snap = tm.result;
        }
        let base = (!base_docs.is_empty()).then_some(&base.snap);
        let m = merge::merge(base, &here.snap, &there.snap, &mo)?;

        // Safety stops (§7.4).
        if safety_stop(r, o, &here, &m) {
            return Ok(None);
        }
        r.same_names = same_names(&m.result);
        r.restored_lists.clone_from(&m.restored_lists);

        let after: BTreeMap<String, Doc> = merge::encode(&m.result)
            .into_iter()
            .filter(|(n, _)| !frozen_doc(n, &frozen))
            .collect();
        // Values that lost are kept even when nothing else changes here.
        let all_aside: Vec<&merge::Aside> = m.aside.iter().chain(twin_aside.iter()).collect();
        let needs = !all_aside.is_empty()
            || after.iter().any(|(n, d)| differs(&local, n, d))
            || local.docs.keys().any(|n| {
                !frozen_doc(n, &frozen)
                    && !after.contains_key(n)
                    && merge::parse_name(n) != Some(DocName::Trash)
            });
        if !needs {
            return Ok(Some((local, frozen)));
        }
        let aside: Vec<(String, String)> = all_aside.iter().map(|a| aside_file(a, o.now)).collect();
        let apply = Apply {
            before: &local,
            after: &after,
            frozen: &frozen,
            aside: &aside,
            now: o.now,
        };
        let mut kept = 0;
        let mut keep = |p: &std::path::Path, t: &str| {
            if o.crash_after.is_some_and(|n| kept >= n) {
                return Err(std::io::Error::other("crash (test)"));
            }
            kept += 1;
            backup::keep(&o.backup_root, &roots.todo, p, t, o.now).map(|_| ())
        };
        match Store::apply_sync(roots, o.lock_wait, &apply, &mut keep) {
            Ok(d) => {
                r.down = after.iter().filter(|(n, a)| differs(&local, n, a)).count();
                r.changed = true;
                r.aside = aside.into_iter().map(|(n, _)| n).collect();
                st.aside += r.aside.len();
                return Ok(Some((d, frozen)));
            }
            Err(WriteError::Changed(_) | WriteError::Busy) if tries < 2 => {
                tries += 1;
                local = read_local(roots, o)?;
                if local_stop(st, &local, o, r)? {
                    return Ok(None);
                }
            }
            Err(e) => return Err(format!("writing this PC's tasks: {e}")),
        }
    }
}

/// Whether a document's text on disk is not what Drive holds.
fn up_needed(n: &str, d: &Doc, drive: &DriveDocs) -> bool {
    match drive.get(n) {
        Some((f, t)) => gone_prop(f) != d.deleted || !same(n, t, &d.text),
        None => true,
    }
}

/// The order of uploads, each with its own text (`None`: the one on disk):
/// what appears before what goes.
fn upload_order(want: &BTreeMap<String, Doc>, drive: &DriveDocs) -> Vec<(String, Option<String>)> {
    let list_ids = |t: &str| -> BTreeSet<String> {
        glasslet_todo_core::List::parse(t)
            .map(|l| l.items.into_iter().map(|t| t.id).collect())
            .unwrap_or_default()
    };
    // The order: what appears before what goes.
    let mut order: Vec<(String, Option<String>)> = Vec::new();
    let mut trash_last = None;
    if let Some(d) = want
        .get(TRASH_DOC)
        .filter(|d| up_needed(TRASH_DOC, d, drive))
    {
        let had = drive
            .get(TRASH_DOC)
            .map(|(_, t)| merge::parse_trash(t).unwrap_or_default())
            .unwrap_or_default();
        let (now_items, now_purged) = merge::parse_trash(&d.text).unwrap_or_default();
        let gains = now_items.keys().any(|k| !had.0.contains_key(k));
        let loses = had.0.keys().any(|k| !now_items.contains_key(k));
        if gains && loses {
            // First the union, the final text last.
            let mut u = had.0.clone();
            u.extend(now_items.clone());
            let mut p = had.1.clone();
            p.extend(now_purged.clone());
            order.push((TRASH_DOC.into(), Some(merge::trash_text(&u, &p))));
            trash_last = Some(TRASH_DOC.to_string());
        } else if gains {
            order.push((TRASH_DOC.into(), None));
        } else {
            trash_last = Some(TRASH_DOC.to_string());
        }
    }
    let (mut gain, mut other, mut late_done) = (Vec::new(), Vec::new(), Vec::new());
    for (n, d) in want {
        match merge::parse_name(n) {
            // A done file goes before its list (what a list loses is there
            // first), but never ahead of a list Drive does not have yet: a
            // done file alone is left alone everywhere.
            Some(DocName::Done(id)) if up_needed(n, d, drive) => {
                if drive.contains_key(&merge::list_doc(&id)) {
                    order.push((n.clone(), None));
                } else {
                    late_done.push((n.clone(), None));
                }
            }
            Some(DocName::List(_)) if up_needed(n, d, drive) => {
                let had = drive.get(n).map(|(_, t)| list_ids(t)).unwrap_or_default();
                if list_ids(&d.text).is_subset(&had) {
                    other.push((n.clone(), None));
                } else {
                    gain.push((n.clone(), None));
                }
            }
            _ => {}
        }
    }
    order.extend(gain);
    order.extend(other);
    order.extend(late_done);
    if let Some(t) = trash_last {
        order.push((t, None));
    }
    order
}

/// Lists the merge purged (deleted and emptied out of a trash): Drive's
/// documents get their tombstone, else other PCs read them as live.
fn tombstone_purged(
    remote: &mut dyn Remote,
    r: &mut Report,
    drive: &DriveDocs,
    want: &BTreeMap<String, Doc>,
    frozen: &BTreeSet<String>,
) -> Result<(), String> {
    let purge_at = want
        .get(TRASH_DOC)
        .and_then(|d| merge::parse_trash(&d.text).ok())
        .map(|(_, p)| p)
        .unwrap_or_default();
    for (name, (f, _)) in drive {
        if want.contains_key(name) || frozen_doc(name, frozen) || gone_prop(f).is_some() {
            continue;
        }
        let Some(DocName::List(id) | DocName::Done(id)) = merge::parse_name(name) else {
            continue;
        };
        let Some(at) = purge_at
            .get(&format!("list:{id}"))
            .and_then(|a| ms_of(Some(a)))
        else {
            continue;
        };
        if !remote
            .get(&f.id)
            .map_err(|e| net(&e, r))?
            .is_some_and(|n| n.md5 == f.md5 && n.props == f.props)
        {
            continue;
        }
        let mut props = BTreeMap::new();
        props.insert("gone".to_string(), Some(at.to_string()));
        remote
            .update(&f.id, None, &props, None)
            .map_err(|e| net(&e, r))?;
    }
    Ok(())
}

/// Twins: marked, never deleted at once (another PC may still track one).
fn mark_twins(
    remote: &mut dyn Remote,
    o: &Opts,
    r: &mut Report,
    twins: &[Twin],
    want: &BTreeMap<String, Doc>,
    frozen: &BTreeSet<String>,
    skipped: &BTreeSet<String>,
) -> Result<(), String> {
    for (name, f, _) in twins {
        if want.contains_key(name) && !frozen_doc(name, frozen) && !skipped.contains(name) {
            // Changed meanwhile (another PC still writes it): next time.
            if !remote
                .get(&f.id)
                .map_err(|e| net(&e, r))?
                .is_some_and(|n| n.md5 == f.md5 && n.props == f.props)
            {
                continue;
            }
            let mut props = BTreeMap::new();
            props.insert("dup".to_string(), Some(o.now.to_string()));
            remote
                .update(&f.id, None, &props, None)
                .map_err(|e| net(&e, r))?;
        }
    }
    Ok(())
}

/// Uploads the bytes on disk in order, then records what Drive agreed to.
/// The names Drive changed meanwhile (left for next time); `None`: this
/// PC's clock is off, nothing more is done.
fn upload_all(
    remote: &mut dyn Remote,
    st: &mut State,
    save: &mut dyn FnMut(&State),
    o: &Opts,
    r: &mut Report,
    want: &BTreeMap<String, Doc>,
    drive: &mut DriveDocs,
) -> Result<Option<BTreeSet<String>>, String> {
    let order = upload_order(want, drive);
    let mut skipped: BTreeSet<String> = BTreeSet::new();
    for (name, text) in order {
        let Some(d) = want.get(&name) else { continue };
        let text = text.unwrap_or_else(|| d.text.clone());
        let put = Put {
            name: &name,
            text: &text,
            deleted: d.deleted,
        };
        match upload(remote, &put, drive.get(&name).map(|(f, _)| f), st, o, r)? {
            Some(f) => {
                drive.insert(name.clone(), (f, text));
            }
            None => {
                skipped.insert(name);
            }
        }
        if r.clock.is_some() {
            // This PC's clock is off: nothing more, no cleanup by its clock.
            return Ok(None);
        }
    }
    for (name, d) in want {
        if skipped.contains(name) {
            continue;
        }
        let Some((f, t)) = drive.get(name) else {
            continue;
        };
        if up_needed(name, d, drive) {
            continue; // not on Drive yet (an intermediate trash text)
        }
        st.agree(
            &o.state_dir,
            name,
            &f.id,
            gen_of(f),
            &md5_hex(d.text.as_bytes()),
            &Agreed {
                text: t,
                deleted: d.deleted,
            },
        )
        .map_err(|e| format!("saving the sync state: {e}"))?;
        save(st);
    }
    Ok(Some(skipped))
}

fn run(
    roots: &Roots,
    st: &mut State,
    save: &mut dyn FnMut(&State),
    remote: &mut dyn Remote,
    o: &Opts,
    r: &mut Report,
) -> Result<(), String> {
    let root = roots.todo.to_string_lossy().into_owned();
    let other_account = !st.account.is_empty() && st.account != o.account;
    if other_account && !o.join_account {
        r.halt.join = true;
        r.blocked = Some(format!(
            "this PC's tasks were synced with {}; join them with {}?",
            st.account, o.account
        ));
        return Ok(());
    }

    // 1. Drive, to the end.
    let files = remote.list().map_err(|e| net(&e, r))?;
    let (live, dups) = listed(files);
    let server_now = o.server_now.or_else(|| remote.server_now());

    // The clock (§7.4): Google's, else no Drive file is from the future.
    if check_clock(st, remote, o, r, &live, server_now)? {
        return Ok(());
    }

    // Another data folder or a joined account: a first sync (a union), never
    // a mass delete. Forgotten only now that Drive answered and the clock is right.
    if st.root != root || other_account {
        st.forget_docs(&o.state_dir);
    }
    st.root = root;
    st.account.clone_from(&o.account);

    // 2. This PC.
    let local = read_local(roots, o)?;
    if local_stop(st, &local, o, r)? {
        return Ok(());
    }

    // 3. Nothing changed.
    if unchanged(st, &local, &live) {
        cleanup(remote, &live, &dups, &local, o);
        return Ok(());
    }

    // 4. Download what changed (the base is Drive's text when it did not).
    let (mut drive, twins) = download_live(st, remote, o, r, &live)?;

    // 5. Bases.
    let base_docs = read_bases(st, o, &drive);
    let drive_docs = drive_docs_of(&drive, &local);

    // 6–7. Merge, check, write this PC (again when an app saved meanwhile).
    let view = DriveView {
        docs: &drive_docs,
        bases: &base_docs,
        twins: &twins,
    };
    let Some((disk, frozen)) = merge_and_write(roots, st, o, r, local, &view)? else {
        return Ok(());
    };

    // 8. Upload the bytes on disk; 9. agree.
    let want: BTreeMap<String, Doc> = disk
        .docs
        .iter()
        .filter(|(n, _)| !frozen_doc(n, &frozen))
        .map(|(n, d)| (n.clone(), d.clone()))
        .collect();
    let Some(skipped) = upload_all(remote, st, save, o, r, &want, &mut drive)? else {
        return Ok(());
    };
    st.docs
        .retain(|n, _| want.contains_key(n) || frozen_doc(n, &frozen));
    save(st);
    tombstone_purged(remote, r, &drive, &want, &frozen)?;
    mark_twins(remote, o, r, &twins, &want, &frozen, &skipped)?;
    if !skipped.is_empty() {
        r.errors.push(format!(
            "changed on Drive meanwhile, next time: {}",
            skipped.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    cleanup(remote, &live, &dups, &disk, o);
    Ok(())
}

/// This PC's folder as read stops the sync: a trash file that does not
/// read, or no lists at all where lists were synced (a folder not there?).
fn local_stop(st: &State, local: &LocalDocs, o: &Opts, r: &mut Report) -> Result<bool, String> {
    if local.trash_unreadable {
        r.frozen.push(TRASH_DOC.into());
        return Err(format!(
            "a trash file does not read; nothing synced ({})",
            local.problems.join("; ")
        ));
    }
    let tracked_lists = st.docs.iter().any(|(n, d)| {
        matches!(merge::parse_name(n), Some(DocName::List(_))) && d.deleted.is_none()
    });
    if tracked_lists && local.live_lists() == 0 && !o.allow_deletes {
        r.blocked = Some("the data folder has no lists (a folder not there?)".into());
        r.halt.can_allow = true;
        return Ok(true);
    }
    Ok(false)
}

/// A document to upload: its name, the text to send and its tombstone.
#[derive(Clone, Copy)]
struct Put<'a> {
    name: &'a str,
    text: &'a str,
    deleted: Option<i64>,
}

/// One document up: checked unchanged since the list, then written with
/// its next generation in the same request. `None`: Drive changed meanwhile.
fn upload(
    remote: &mut dyn Remote,
    put: &Put,
    cur: Option<&RFile>,
    st: &mut State,
    o: &Opts,
    r: &mut Report,
) -> Result<Option<RFile>, String> {
    let Put {
        name,
        text,
        deleted,
    } = *put;
    let md5 = md5_hex(text.as_bytes());
    let mut props: BTreeMap<String, Option<String>> = BTreeMap::new();
    props.insert("k".into(), Some(kind_of(name).into()));
    props.insert("gone".into(), deleted.map(|d| d.to_string()));
    let f = if let Some(f) = cur {
        let now = remote.get(&f.id).map_err(|e| net(&e, r))?;
        match now {
            Some(n) if n.md5 == f.md5 && n.props == f.props => {}
            Some(_) => return Ok(None),
            // Gone meanwhile: made again below.
            None => return upload(remote, put, None, st, o, r),
        }
        let tracked = st
            .docs
            .get(name)
            .filter(|d| d.id == f.id)
            .map_or(0, |d| d.n);
        let n = tracked.max(gen_of(f)) + 1;
        let mut h = vec![format!("{n}:{}", &md5[..6])];
        h.extend(
            generations(f)
                .into_iter()
                .filter(|(g, _)| *g != n)
                .map(|(g, m)| format!("{g}:{m}")),
        );
        h.truncate(GENERATIONS);
        props.insert("n".into(), Some(n.to_string()));
        props.insert("h".into(), Some(h.join(",")));
        remote
            .update(&f.id, None, &props, Some(text))
            .map_err(|e| net(&e, r))?
    } else {
        let mut p: BTreeMap<String, String> = props
            .into_iter()
            .filter_map(|(k, v)| Some((k, v?)))
            .collect();
        p.insert("n".into(), "1".into());
        p.insert("h".into(), format!("1:{}", &md5[..6]));
        remote.create(name, &p, text).map_err(|e| net(&e, r))?
    };
    r.up += 1;
    if let Some(m) = modified_ms(&f) {
        let skew = o.now - m;
        st.skew = Some(skew);
        if skew.abs() > CLOCK_STOP_MS {
            r.clock = Some(format!(
                "this PC's clock is {} hours off Google's; set the clock",
                skew.abs() / 3_600_000
            ));
        }
    }
    Ok(Some(f))
}

/// Tombstoned lists and twins older than 30 days go from Drive (not a
/// list this PC still has).
fn cleanup(
    remote: &mut dyn Remote,
    live: &BTreeMap<String, Vec<RFile>>,
    dups: &[RFile],
    disk: &LocalDocs,
    o: &Opts,
) {
    let cut = o.now - DRIVE_TOMB_DAYS * DAY_MS;
    for f in dups {
        if f.props
            .get("dup")
            .and_then(|d| d.parse::<i64>().ok())
            .is_some_and(|d| d < cut)
        {
            let _ = remote.delete(&f.id);
        }
    }
    for (name, fs) in live {
        for f in fs {
            if gone_prop(f).is_some_and(|g| g < cut) && !disk.docs.contains_key(name) {
                let _ = remote.delete(&f.id);
            }
        }
    }
    backup::prune(&o.backup_root, o.now);
}
