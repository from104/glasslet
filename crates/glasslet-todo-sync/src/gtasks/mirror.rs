//! One mirror run (TODO-SYNC-DESIGN §12.3): after a finished Drive round,
//! under the same sync lock. Network requests never hold Todo's lock; each
//! change on this PC is one ordinary todo-core write (its own short lock).
//!
//! Order: lists, listings (every page), inserts left by a crash adopted,
//! then each pair three-way per field (base = what both sides were last
//! agreed to be), then this PC's new tasks and repeats' occurrences, then
//! Google's new items, then twin lists. A run stops at 200 requests or 60
//! seconds and the next one goes on; a list's `updatedMin` moves only when
//! the run got to the end.
//!
//! Subtasks and order (S11): after the items, each list's places are
//! compared three-way like the fields, as (parent, previous sibling) among
//! mirrored open tasks: Google's moves that this PC did not make are taken
//! here, then Google is made to match this PC with as few `move`s as
//! possible (this PC wins when both moved). Google lists no pair claims are
//! taken as Glasslet lists (S10): one of the same name, else a new one.
//!
//! Glasslet data is never lost: Google deletes go to the trash and only
//! when the task was not changed since; when both sides changed a field,
//! Glasslet's value wins and Google's is kept in `trash/conflicts/`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use glasslet_todo_core::store::{DAY_MS, DEFAULT_LIST, read_purged};
use glasslet_todo_core::tree::parent_in;
use glasslet_todo_core::{
    At, Change, Due, Expect, List, NewTask, Place, Roots, Store, Task, WriteError,
};

use super::api::{Fields, GList, GTask, NOTES_MAX, Origin, Spot, TErr, TITLE_MAX, TasksApi};
use super::gstate::{GState, Pending, Proj, Side};
use super::pairs::{Pair, Pairs, task_of};

pub struct Opts {
    pub now: i64,
    pub lock_wait: Duration,
    /// The user said go on past the mass-delete stop.
    pub allow_deletes: bool,
    pub max_requests: usize,
    pub max_ms: i64,
    pub day_max: u64,
    /// The signed-in Google account ("" = not known: kept as it is).
    pub account: String,
    /// Where the first run backs up the data folder (`None`: no backup).
    pub backup_root: Option<std::path::PathBuf>,
    /// Glasslet lists other accounts mirror: never touched by this run
    /// (GOOGLE-ACCOUNTS-DESIGN §6.1).
    pub others: BTreeSet<String>,
    /// Not the Drive account's run: only its own lists (its pairs), its
    /// Google lists always come in as new lists (no name join, never the
    /// default list), and no Google list is made for another list.
    pub secondary: bool,
}

impl Opts {
    #[must_use]
    pub fn new(now: i64) -> Opts {
        Opts {
            now,
            lock_wait: Duration::from_secs(2),
            allow_deletes: false,
            max_requests: 200,
            max_ms: 60_000,
            day_max: 20_000,
            account: String::new(),
            backup_root: None,
            others: BTreeSet::new(),
            secondary: false,
        }
    }
}

/// The clock and the pause (tests pass fakes, so nothing really waits).
pub struct Env<'a> {
    pub clock: &'a mut dyn FnMut() -> i64,
    pub sleep: &'a mut dyn FnMut(i64),
}

/// How a run ended: whether it stopped early, and how soon the next one
/// goes on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pace {
    /// Not stopped.
    #[default]
    Done,
    /// Stopped at a limit (requests, time, rate, the day's requests): the
    /// next run goes on.
    Later,
    /// Stopped at this run's request or time limit only: go on soon.
    Soon,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// Changes sent to Google (fields patched, items made, deleted, moved).
    pub sent: usize,
    /// Changes made on this PC from Google.
    pub received: usize,
    pub created_there: usize,
    pub created_here: usize,
    pub deleted_there: usize,
    pub to_trash: usize,
    pub aside: usize,
    /// Stopped early or not, and how soon the next run goes on.
    pub pace: Pace,
    /// Stopped by the mass-delete check: Google's deletes were not taken.
    pub blocked: Option<String>,
    /// The mirror turned itself off: why.
    pub off: Option<String>,
    /// The sign-in no longer works.
    pub auth: bool,
    pub errors: Vec<String>,
    /// Things to tell (a Google list went away).
    pub notes: Vec<String>,
    /// This PC's data changed (run the Drive round again).
    pub changed_here: bool,
    pub requests: usize,
    /// Google lists taken as Glasslet lists: (Google title, paired with a list of that name).
    pub lists_taken: Vec<(String, bool)>,
    /// Glasslet lists folded into another, so Google Tasks has one list:
    /// (its name, the name of the list it went into).
    pub lists_joined: Vec<(String, String)>,
    /// Tasks put in another place (`move`) in Google / here.
    pub placed_there: usize,
    pub placed_here: usize,
}

impl Report {
    #[must_use]
    pub fn ok(&self) -> bool {
        self.errors.is_empty() && self.blocked.is_none() && self.off.is_none()
    }
}

/// Why a run stops early.
#[derive(Debug)]
enum Stop {
    /// `true`: the day's requests are used up (else this run's requests or time).
    Budget(bool),
    Limit(String),
    Auth(String),
    Denied(String),
    Net(String),
}

enum CallErr {
    Stop(Stop),
    Item(TErr),
}

struct Net<'a, 'e> {
    api: &'a mut dyn TasksApi,
    env: &'a mut Env<'e>,
    start: i64,
    requests: usize,
    max_requests: usize,
    max_ms: i64,
    day_left: u64,
    slow_ms: i64,
}

impl Net<'_, '_> {
    fn call<T>(
        &mut self,
        write: bool,
        mut f: impl FnMut(&mut dyn TasksApi) -> Result<T, TErr>,
    ) -> Result<T, CallErr> {
        let mut attempt = 0;
        loop {
            if self.day_left == 0 {
                return Err(CallErr::Stop(Stop::Budget(true)));
            }
            if self.requests >= self.max_requests || (self.env.clock)() - self.start >= self.max_ms
            {
                return Err(CallErr::Stop(Stop::Budget(false)));
            }
            if write {
                (self.env.sleep)(self.slow_ms);
            }
            self.requests += 1;
            self.day_left -= 1;
            match f(&mut *self.api) {
                Ok(v) => return Ok(v),
                Err(TErr::Limit(m) | TErr::Server(_, m)) if attempt < 4 => {
                    let _ = m;
                    (self.env.sleep)(1000 << attempt);
                    self.slow_ms = (self.slow_ms * 2).min(8000);
                    attempt += 1;
                }
                Err(TErr::Limit(m)) => return Err(CallErr::Stop(Stop::Limit(m))),
                Err(TErr::Server(s, m)) => {
                    return Err(CallErr::Stop(Stop::Limit(format!("{s}: {m}"))));
                }
                Err(TErr::Auth(m)) => return Err(CallErr::Stop(Stop::Auth(m))),
                Err(TErr::Denied(m)) => return Err(CallErr::Stop(Stop::Denied(m))),
                Err(TErr::Net(m)) => return Err(CallErr::Stop(Stop::Net(m))),
                Err(e) => return Err(CallErr::Item(e)),
            }
        }
    }
}

/// The id a task received from Google gets on every PC (§12.2): 26
/// characters from SHA-256 of the list and item ids.
#[must_use]
pub fn gid(tl: &str, g: &str) -> String {
    gid_of(&format!("gtasks\n{tl}\n{g}"))
}

/// The id a list taken from Google gets on every PC.
#[must_use]
pub fn list_gid(tl: &str) -> String {
    gid_of(&format!("gtasks-list\n{tl}"))
}

fn gid_of(text: &str) -> String {
    const A: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let h = glasslet_google::oauth::sha256(text.as_bytes());
    (0..26)
        .map(|i| {
            let bit = i * 5;
            let two = (u16::from(h[bit / 8]) << 8) | u16::from(h[bit / 8 + 1]);
            A[((two >> (11 - bit % 8)) & 31) as usize] as char
        })
        .collect()
}

/// A list name as the name join reads it (S10): trimmed, any case.
fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn here_of(t: &Task) -> Side {
    Side {
        title: t.title.clone(),
        notes: t.note.clone(),
        due: t.due.map(|d| d.date.to_string()),
        done: t.done,
    }
}

fn there_of(g: &GTask) -> Side {
    // Hidden means "finished and cleared" (§12.1): finished.
    Side {
        title: g.title.clone(),
        notes: g.notes.clone(),
        due: g.due.clone(),
        done: g.completed || g.hidden,
    }
}

/// What Google would hold for this PC's values.
fn sent(h: &Side) -> Side {
    Side {
        title: cut(&h.title, TITLE_MAX),
        notes: cut(&h.notes, NOTES_MAX),
        ..h.clone()
    }
}

fn all_fields(h: &Side) -> Fields {
    let s = sent(h);
    Fields {
        title: Some(s.title),
        notes: Some(s.notes),
        due: Some(s.due),
        completed: Some(s.done),
    }
}

/// The key of a task's pair: its id, or `id@occurrence` for a repeat.
#[must_use]
pub fn key_of(t: &Task) -> String {
    if t.recurring() {
        t.occ_id()
    } else {
        t.id.clone()
    }
}

/// A list's open tasks that `ok` takes, in hand order, as groups: the top
/// level first, then each parent's subtasks. A parent that is not taken,
/// a repeat, or a subtask of a repeat leaves the task at the top level
/// (in Google Tasks a repeating task can neither have nor be a subtask).
fn groups(l: &List, ok: &dyn Fn(&Task) -> bool) -> Vec<(Option<String>, Vec<Task>)> {
    let open: Vec<&Task> = l.items.iter().filter(|t| !t.done && ok(t)).collect();
    let up = |t: &Task| -> Option<String> {
        let p = parent_in(l, t)?;
        let pt = open.iter().find(|x| x.id == p)?;
        (!t.recurring() && !pt.recurring()).then(|| p.to_string())
    };
    let key = |t: &&Task| (t.order.clone(), t.id.clone());
    let mut top: Vec<&Task> = open.iter().copied().filter(|t| up(t).is_none()).collect();
    top.sort_by_key(key);
    let mut out = vec![(None, top.iter().map(|t| (*t).clone()).collect::<Vec<_>>())];
    for p in &top {
        let mut kids: Vec<&Task> = open
            .iter()
            .copied()
            .filter(|t| up(t).as_deref() == Some(p.id.as_str()))
            .collect();
        if !kids.is_empty() {
            kids.sort_by_key(key);
            out.push((Some(p.id.clone()), kids.into_iter().cloned().collect()));
        }
    }
    out
}

/// Indexes of `keys` (in this PC's order) that can stay where they are in
/// Google: a longest run already in Google's order. The others are moved.
fn keep<K: Ord>(keys: &[(usize, K)]) -> BTreeSet<usize> {
    let n = keys.len();
    let mut len = vec![1usize; n];
    let mut back = vec![usize::MAX; n];
    for i in 0..n {
        for j in 0..i {
            if keys[j].1 < keys[i].1 && len[j] + 1 > len[i] {
                len[i] = len[j] + 1;
                back[i] = j;
            }
        }
    }
    let mut out = BTreeSet::new();
    let mut i = (0..n).max_by_key(|&i| (len[i], std::cmp::Reverse(i)));
    while let Some(x) = i {
        out.insert(keys[x].0);
        i = (back[x] != usize::MAX).then_some(back[x]);
    }
    out
}

/// A list's mirrored open tasks with both places: this PC's and Google's,
/// each as (parent, previous sibling) in this PC's ids.
struct Shape {
    /// Local id → pair key and Google item.
    key: BTreeMap<String, String>,
    g: BTreeMap<String, String>,
    /// Google's raw parent item of each.
    gparent: BTreeMap<String, Option<String>>,
    groups: Vec<(Option<String>, Vec<String>)>,
    here: BTreeMap<String, (Option<String>, Option<String>)>,
    /// Google's groups in local ids, parents' group first.
    tgroups: Vec<(Option<String>, Vec<String>)>,
    /// Google's sort key (position, item id) of each.
    gkey: BTreeMap<String, (String, String)>,
}

/// A local id with Google's sort key (position, item id).
type GKeyed = ((String, String), String);

/// (parent, previous) of every id in `groups` that `ok` takes (the others
/// are passed over, so a new item does not move its neighbours).
fn places(
    groups: &[(Option<String>, Vec<String>)],
    ok: &dyn Fn(&str) -> bool,
) -> BTreeMap<String, (Option<String>, Option<String>)> {
    let mut out = BTreeMap::new();
    for (p, kids) in groups {
        let mut prev = None;
        for k in kids.iter().filter(|k| ok(k)) {
            out.insert(k.clone(), (p.clone(), prev.clone()));
            prev = Some(k.clone());
        }
    }
    out
}

/// Mass delete, as the Drive round counts it (engine §7.4).
fn mass(n_trash: usize, n: usize) -> bool {
    (n_trash > 10 && n_trash * 2 >= n) || (n_trash >= 3 && n_trash == n)
}

struct Local {
    /// id → (list id, in the list file, task).
    tasks: BTreeMap<String, (String, bool, Task)>,
    trash: BTreeMap<String, Task>,
    history: BTreeSet<String>,
}

fn local_of(s: &Store) -> Local {
    let mut tasks = BTreeMap::new();
    for (li, at, t) in s.all_tasks() {
        tasks.insert(
            t.id.clone(),
            (
                s.lists[li].list.id.clone(),
                matches!(at, At::Open(_)),
                t.clone(),
            ),
        );
    }
    let trash = s
        .trash
        .iter()
        .map(|t| (t.task.id.clone(), t.task.clone()))
        .collect();
    let history = s
        .lists
        .iter()
        .filter_map(|e| e.done.as_ref())
        .flat_map(|d| d.data.history.iter().map(|h| h.id.clone()))
        .collect();
    Local {
        tasks,
        trash,
        history,
    }
}

struct Run<'r, 'a, 'e> {
    roots: &'r Roots,
    store: Store,
    pairs: &'r mut Pairs,
    st: &'r mut GState,
    save: &'r mut dyn FnMut(&GState, &Pairs),
    net: Net<'a, 'e>,
    o: &'r Opts,
    r: Report,
    /// Mirrored Glasslet lists → Google list.
    mirrored: BTreeMap<String, String>,
    /// Google items seen in this run's listings: id → (list, item).
    seen: BTreeMap<String, (String, GTask)>,
    /// Google lists listed whole (no `updatedMin`).
    full: BTreeSet<String>,
    /// This run is the day's full listing.
    full_day: bool,
    /// Google lists this run moved or inserted into (their positions may be numbered again).
    moved: BTreeSet<String>,
    /// Lists to fold into another that could not be this run: never
    /// mirrored, and their tasks' items left alone, until they are.
    held: BTreeSet<String>,
    /// Lists folded this run: (folded, keeper).
    folded: Vec<(String, String)>,
    /// Twin Google lists still in Google this run (the records stay 30
    /// days whatever: a stale copy's pair to a deleted twin must not come
    /// back, agy fold #2).
    live_twins: BTreeSet<String>,
    /// Google's default list (its first): Google never deletes it.
    g_default: Option<String>,
}

/// What differs between this PC and Google since the last agreement.
struct Diff {
    /// To send to Google.
    f: Fields,
    /// To take from Google.
    take: Change,
    take_done: Option<bool>,
    /// Both sides changed one field: the losing value is kept aside.
    conflict: bool,
}

/// Compares the two sides against the last agreement (`proj`), if any.
fn diff_sides(
    t: &Task,
    here: &Side,
    there: &Side,
    proj: Option<&Proj>,
    remote_listed: bool,
) -> Diff {
    let mut f = Fields::default();
    let mut take = Change::default();
    let mut take_done: Option<bool> = None;
    let mut conflict = false;
    match proj {
        None => {
            // A pair another PC made (§12.2): Glasslet's values go, Google's are kept.
            if sent(here) != *there {
                let s = sent(here);
                if s.title != there.title {
                    f.title = Some(s.title);
                }
                if s.notes != there.notes {
                    f.notes = Some(s.notes);
                }
                if s.due != there.due {
                    f.due = Some(s.due);
                }
                if s.done != there.done {
                    f.completed = Some(s.done);
                }
                conflict = remote_listed;
            }
        }
        Some(p) => {
            let s = sent(here);
            let title_in =
                here.title.chars().count() <= TITLE_MAX && !there.title.trim().is_empty();
            let notes_in = here.notes.chars().count() <= NOTES_MAX;
            let due_in = !t.recurring();
            // title
            match (here.title != p.here.title, there.title != p.there.title) {
                (true, false) => f.title = Some(s.title.clone()),
                (false, true) if title_in => take.title = Some(there.title.trim().to_string()),
                (true, true) if s.title != there.title => {
                    f.title = Some(s.title.clone());
                    conflict = true;
                }
                _ => {}
            }
            match (here.notes != p.here.notes, there.notes != p.there.notes) {
                (true, false) => f.notes = Some(s.notes.clone()),
                (false, true) if notes_in => take.note = Some(there.notes.clone()),
                (true, true) if s.notes != there.notes => {
                    f.notes = Some(s.notes.clone());
                    conflict = true;
                }
                _ => {}
            }
            match (here.due != p.here.due, there.due != p.there.due) {
                (true, false) => f.due = Some(s.due.clone()),
                (false, true) if due_in => {
                    take.due = Some(there.due.as_deref().and_then(Due::parse).map(|d| Due {
                        date: d.date,
                        time: t.due.and_then(|x| x.time),
                    }));
                    if there.due.is_some() && take.due == Some(None) {
                        take.due = None; // a date we cannot read: left alone
                    }
                }
                (true, true) if s.due != there.due => {
                    f.due = Some(s.due.clone());
                    conflict = true;
                }
                _ => {}
            }
            match (here.done != p.here.done, there.done != p.there.done) {
                (true, false) => f.completed = Some(here.done),
                (false, true) => take_done = Some(there.done),
                (true, true) if here.done != there.done => {
                    f.completed = Some(here.done);
                    conflict = true;
                }
                _ => {}
            }
        }
    }
    Diff {
        f,
        take,
        take_done,
        conflict,
    }
}

/// The moves that bring Google's order to this PC's: each task out of
/// place goes right after the one before it, under its parent.
fn plan_moves(sh: &Shape) -> Vec<(String, Spot)> {
    let mut moves: Vec<(String, Spot)> = Vec::new();
    for (parent, kids) in &sh.groups {
        let gparent = parent.as_ref().map(|p| sh.g[p].clone());
        let same: Vec<(usize, (String, String))> = kids
            .iter()
            .enumerate()
            .filter(|(_, k)| sh.gparent[*k] == gparent)
            .map(|(i, k)| (i, sh.gkey[k].clone()))
            .collect();
        let stay = keep(&same);
        let mut prev: Option<String> = None;
        for (i, k) in kids.iter().enumerate() {
            if !stay.contains(&i) {
                moves.push((
                    k.clone(),
                    Spot {
                        parent: gparent.clone(),
                        previous: prev.clone(),
                    },
                ));
            }
            prev = Some(sh.g[k].clone());
        }
    }
    moves
}

/// What a stop says in the report.
fn note_stop(s: Stop, r: &mut Report) {
    match s {
        Stop::Budget(day) => {
            r.pace = if day { Pace::Later } else { Pace::Soon };
            if day {
                r.notes.push(
                    "Google Tasks: today's requests are used up; the mirror goes on tomorrow"
                        .into(),
                );
            }
        }
        Stop::Limit(m) => {
            r.pace = r.pace.max(Pace::Later);
            r.errors
                .push(format!("Google Tasks is busy ({m}); the next sync goes on"));
        }
        Stop::Net(m) => r.errors.push(format!("Google Tasks: network: {m}")),
        Stop::Auth(m) => {
            r.auth = true;
            r.off = Some(format!(
                "Google Tasks no longer accepts this sign-in ({m}); the mirror is off. Sign in again and turn it on."
            ));
        }
        Stop::Denied(m) => {
            r.off = Some(format!(
                "Google Tasks refused ({m}); the mirror is off. Check that the Tasks API is enabled and Tasks access was granted, then turn it on again."
            ));
        }
    }
}

/// One mirror run. `pairs` is the merged `gtasks.json`; `save` keeps it and
/// `st` (called after every change, so a crash loses at most one step).
pub fn mirror(
    roots: &Roots,
    api: &mut dyn TasksApi,
    pairs: &mut Pairs,
    st: &mut GState,
    save: &mut dyn FnMut(&GState, &Pairs),
    o: &Opts,
    env: &mut Env,
) -> Report {
    let today = (o.now / DAY_MS).to_string();
    if st.day != today {
        st.day = today;
        st.day_requests = 0;
    }
    pairs.tidy(o.now);
    let start = (env.clock)();
    let net = Net {
        api,
        env,
        start,
        requests: 0,
        max_requests: o.max_requests,
        max_ms: o.max_ms,
        day_left: o.day_max.saturating_sub(st.day_requests),
        slow_ms: st.slow_ms.max(500),
    };
    let store = Store::load_all(roots.clone()).with_lock_wait(o.lock_wait);
    let full_day = o.now - st.full_at >= DAY_MS;
    let mut run = Run {
        roots,
        store,
        pairs,
        st,
        save,
        net,
        o,
        r: Report::default(),
        mirrored: BTreeMap::new(),
        seen: BTreeMap::new(),
        full: BTreeSet::new(),
        full_day,
        moved: BTreeSet::new(),
        held: BTreeSet::new(),
        folded: Vec::new(),
        live_twins: BTreeSet::new(),
        g_default: None,
    };
    let res = run.go();
    let moved = std::mem::take(&mut run.moved);
    run.st.relist.extend(moved);
    let mut r = std::mem::take(&mut run.r);
    r.requests = run.net.requests;
    run.st.day_requests += run.net.requests as u64;
    let slow = run.net.slow_ms;
    match res {
        Ok(()) => {
            run.st.more = false;
            // A clean run eases the pace back towards two a second.
            run.st.slow_ms = (slow / 2).max(500);
        }
        Err(s) => {
            run.st.slow_ms = slow;
            note_stop(s, &mut r);
            run.st.more = r.pace != Pace::Done;
        }
    }
    if let Some(off) = &r.off {
        run.st.off_note.clone_from(off);
    }
    if r.ok() {
        run.st.last_ok = o.now;
        run.st.last_error.clear();
    } else {
        run.st.last_error = r
            .off
            .clone()
            .or(r.blocked.clone())
            .or(r.errors.first().cloned())
            .unwrap_or_default();
        log::warn!(
            "Google Tasks sync: {} (all: {})",
            run.st.last_error,
            r.errors.join("; ")
        );
    }
    (run.save)(run.st, run.pairs);
    r
}

impl Run<'_, '_, '_> {
    /// A Glasslet list this account's run may touch: not another account's
    /// (§6.1), and for an account that is not the Drive account, one of
    /// its own pairs.
    fn mine(&self, id: &str) -> bool {
        !self.o.others.contains(id) && (!self.o.secondary || self.pairs.lists.contains_key(id))
    }

    fn save(&mut self) {
        (self.save)(self.st, self.pairs);
    }

    /// A call: `Ok(None)` when only this item failed (noted).
    fn call<T>(
        &mut self,
        write: bool,
        what: &str,
        f: impl FnMut(&mut dyn TasksApi) -> Result<T, TErr>,
    ) -> Result<Option<T>, Stop> {
        match self.net.call(write, f) {
            Ok(v) => Ok(Some(v)),
            Err(CallErr::Stop(s)) => Err(s),
            Err(CallErr::Item(e)) => {
                self.r.errors.push(format!("{what}: {e}"));
                Ok(None)
            }
        }
    }

    fn local_err(&mut self, what: &str, e: &WriteError) {
        self.r.errors.push(format!("{what}: {e}"));
    }

    fn go(&mut self) -> Result<(), Stop> {
        self.lists()?;
        self.listings()?;
        self.adopt();
        self.twins();
        self.missing()?;
        let local = local_of(&self.store);
        let deletes = self.count_deletes(&local);
        let n = self
            .pairs
            .tasks
            .values()
            .filter(|p| self.mirrored.values().any(|l| *l == p.l))
            .count();
        let block = !self.o.allow_deletes && mass(deletes, n);
        if block {
            self.r.blocked = Some(format!(
                "Google Tasks deleted {deletes} of {n} mirrored tasks; not moving them to the trash (sync again with --allow-deletes)"
            ));
        }
        // Google's top-level items first: one moved to another list takes
        // its subtasks along, and theirs then follow (agy 2차 #2).
        let mut keys: Vec<String> = self.pairs.tasks.keys().cloned().collect();
        keys.sort_by_cached_key(|k| {
            let g = &self.pairs.tasks[k].g;
            self.seen
                .get(g)
                .map(|(_, x)| x.parent.is_some())
                .or_else(|| self.st.proj.get(k).map(|p| p.gp.is_some()))
                .unwrap_or(false)
        });
        for key in keys {
            self.pair(&key, &local, block)?;
        }
        self.store.reload();
        let local = local_of(&self.store);
        self.locals(&local)?;
        self.refresh()?;
        self.imports();
        self.order()?;
        self.retired()?;
        // Listed whole: positions are fresh (unless this run moved things there).
        let (full, moved) = (&self.full, &self.moved);
        self.st
            .relist
            .retain(|l| !full.contains(l) || moved.contains(l));
        self.st.ordered = true;
        // Got to the end: the next listing starts where this one ended
        // (not when Google's deletes were held back: they must come again).
        if block {
            return Ok(());
        }
        for tl in self.mirrored.values().cloned().collect::<Vec<_>>() {
            if let Some(m) = self
                .seen
                .values()
                .filter(|(l, _)| *l == tl)
                .map(|(_, g)| g.updated.clone())
                .max()
            {
                let e = self.st.cursor.entry(tl).or_default();
                if m > *e {
                    *e = m;
                }
            }
        }
        if self.full_day {
            self.st.full_at = self.o.now;
        }
        Ok(())
    }

    // --------------------------------------------------------------- lists

    fn lists(&mut self) -> Result<(), Stop> {
        let Some(there) = self.call(false, "task lists", |a| a.tasklists())? else {
            return Err(Stop::Net("could not read the task lists".into()));
        };
        let ids: BTreeSet<String> = there.iter().map(|l| l.id.clone()).collect();
        self.g_default = there.first().map(|l| l.id.clone());
        // Never two Glasslet lists in one Google list (agy 2차 #3).
        let before = self.pairs.lists.len();
        self.pairs.one_list_each();
        if self.pairs.lists.len() != before {
            self.save();
        }
        // Same-name lists are one list in Google Tasks (기현님 2026-12-07):
        // folded before the import's name join (which takes the first of
        // two) and again after it (it may make two of one name).
        self.fold(&ids);
        self.claim(&there);
        self.fold(&ids);
        let live: Vec<(String, String)> = self
            .store
            .lists
            .iter()
            .filter(|e| !e.read_only())
            .map(|e| (e.list.id.clone(), e.list.name.clone()))
            .collect();
        for (id, name) in live {
            if !self.mine(&id)
                || self.st.only.as_ref().is_some_and(|o| !o.contains(&id))
                || self.st.lists_off.contains_key(&id)
                || self.held.contains(&id)
            {
                continue;
            }
            match self.pairs.lists.get(&id).cloned() {
                Some(tl) if ids.contains(&tl) => {
                    self.mirrored.insert(id, tl);
                }
                Some(_) => {
                    let note = format!(
                        "the Google Tasks list for \u{201c}{name}\u{201d} was deleted; that list is no longer mirrored"
                    );
                    self.st.lists_off.insert(id, note.clone());
                    self.r.notes.push(note);
                    self.save();
                }
                None => {
                    // Made before a crash cut the answer: that list, not a second one.
                    let pk = format!("list:{id}");
                    let taken: BTreeSet<&String> = self.pairs.lists.values().collect();
                    let made = self
                        .st
                        .pending
                        .get(&pk)
                        .and_then(|p| {
                            there
                                .iter()
                                .find(|l| l.title == p.title && !taken.contains(&l.id))
                        })
                        .map(|l| l.id.clone());
                    let tl = if let Some(tl) = made {
                        tl
                    } else {
                        self.st.pending.insert(
                            pk.clone(),
                            Pending {
                                l: String::new(),
                                title: name.clone(),
                            },
                        );
                        self.save();
                        let Some(l) = self.call(true, "making a Google Tasks list", |a| {
                            a.insert_tasklist(&name)
                        })?
                        else {
                            continue;
                        };
                        self.r.sent += 1;
                        l.id
                    };
                    self.st.pending.remove(&pk);
                    self.pairs.lists.insert(id.clone(), tl.clone());
                    self.mirrored.insert(id, tl);
                    self.save();
                }
            }
        }
        // Twin lists still there are listed too (their items move over).
        self.live_twins = self
            .pairs
            .dropped_lists
            .keys()
            .filter(|tl| ids.contains(*tl))
            .cloned()
            .collect();
        Ok(())
    }

    /// Glasslet lists that are one list in Google Tasks, folded into one
    /// (TODO-SYNC-DESIGN §12.1): lists of the same name (as the import's
    /// name join reads names), and a list made from a Google list that
    /// another list has kept (`list_gid`, agy 2차 #3). The keeper is the
    /// default list, else the smaller id, so every PC folds the same way;
    /// the other's tasks move to the keeper's bottom (one todo-core write:
    /// all or none, backed up first), then it goes to the trash, which
    /// Drive carries. Its Google list goes with the keeper: taken over when
    /// the keeper has none, else a twin whose items move over (`twin_to`).
    /// Only lists this PC mirrors; a group with one that is not is left.
    fn fold(&mut self, ids: &BTreeSet<String>) {
        if self.st.only.is_some() {
            return;
        }
        let rank = |id: &str| (id != DEFAULT_LIST, id.to_string());
        let ok = |e: &glasslet_todo_core::store::ListEntry| {
            !e.read_only()
                && !self.st.lists_off.contains_key(&e.list.id)
                && self
                    .pairs
                    .lists
                    .get(&e.list.id)
                    .is_none_or(|tl| ids.contains(tl))
        };
        let mut groups: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
        // Only this account's lists: two accounts may each have a "Work" (agy design #9).
        for e in self.store.lists.iter().filter(|e| self.mine(&e.list.id)) {
            groups
                .entry(norm(&e.list.name))
                .or_default()
                .push((e.list.id.clone(), ok(e)));
        }
        let mut folds: Vec<(String, String)> = Vec::new();
        for mut g in groups.into_values().filter(|g| g.len() > 1) {
            if g.iter().any(|(_, ok)| !ok) {
                continue;
            }
            g.sort_by_key(|(id, _)| rank(id));
            folds.extend(g[1..].iter().map(|(id, _)| (id.clone(), g[0].0.clone())));
        }
        for (owner, tl) in &self.pairs.lists {
            let made = list_gid(tl);
            if made != *owner && self.store.list(&made).is_some() {
                // The same keeper `Pairs::merge` keeps for one Google list (agy fold #6).
                let (keeper, loser) = if rank(owner) < rank(&made) {
                    (owner.clone(), made)
                } else {
                    (made, owner.clone())
                };
                let fine = |id: &str| {
                    self.store
                        .lists
                        .iter()
                        .find(|e| e.list.id == id)
                        .is_some_and(&ok)
                };
                if fine(&loser)
                    && fine(&keeper)
                    && loser != DEFAULT_LIST
                    && !folds.iter().any(|(l, _)| *l == loser)
                {
                    folds.push((loser, keeper));
                }
            }
        }
        for (loser, keeper) in folds {
            // A keeper folded itself this run: its own keeper.
            let mut keeper = keeper;
            while let Some((_, k)) = self.folded.iter().find(|(l, _)| *l == keeper) {
                keeper = k.clone();
            }
            if loser == keeper
                || self.store.list(&loser).is_none()
                || self.store.list(&keeper).is_none()
            {
                continue;
            }
            if let Err(e) = self.fold_one(&loser, &keeper) {
                self.held.insert(loser.clone());
                self.r
                    .errors
                    .push(format!("joining two lists of one name: {e}"));
            }
        }
    }

    fn fold_one(&mut self, loser: &str, keeper: &str) -> Result<(), String> {
        let (from, to) = (
            self.store
                .list(loser)
                .map(|l| l.name.clone())
                .unwrap_or_default(),
            self.store
                .list(keeper)
                .map(|l| l.name.clone())
                .unwrap_or_default(),
        );
        if let Some(b) = &self.o.backup_root {
            for f in [self.roots.list_file(loser), self.roots.done_file(loser)] {
                match std::fs::read_to_string(&f) {
                    Ok(t) => {
                        crate::backup::keep(b, &self.roots.todo, &f, &t, self.o.now)
                            .map_err(|e| format!("could not back up {}: {e}", f.display()))?;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("could not back up {}: {e}", f.display())),
                }
            }
        }
        self.store
            .list_merge(loser, keeper, self.o.now)
            .map_err(|e| e.to_string())?;
        // The tasks moved: the pairs follow before anything else can fail.
        if let Some(lp) = self.pairs.lists.remove(loser) {
            match self.pairs.lists.get(keeper).cloned() {
                None => {
                    self.pairs.lists.insert(keeper.to_string(), lp);
                }
                Some(kp) if kp != lp => {
                    // Google never deletes its default list: that one stays
                    // and the keeper's other list is the twin (agy fold #5).
                    let (stay, twin) = if self.g_default.as_deref() == Some(lp.as_str()) {
                        (lp, kp)
                    } else {
                        (kp, lp)
                    };
                    self.pairs.lists.insert(keeper.to_string(), stay.clone());
                    self.pairs
                        .dropped_lists
                        .entry(twin.clone())
                        .or_insert(self.o.now);
                    self.pairs.twin_to.insert(twin.clone(), stay);
                    self.live_twins.insert(twin);
                }
                Some(_) => {}
            }
        }
        self.r.changed_here = true;
        self.r.lists_joined.push((from, to));
        self.folded.push((loser.to_string(), keeper.to_string()));
        self.save();
        // Empty now; a failure here is tried again next run (then nothing moves).
        self.store
            .list_remove(loser, self.o.now)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Google lists no pair claims (S10, every list mirrored only): a
    /// Glasslet list of the same name and no pair takes it, else a new
    /// Glasslet list is made for it. Twin lists and lists made here before
    /// a crash cut the answer are not taken.
    fn claim(&mut self, there: &[GList]) {
        if self.st.only.is_some() {
            return;
        }
        for gl in there {
            let claimed = self.pairs.lists.values().any(|x| *x == gl.id)
                || self.pairs.dropped_lists.contains_key(&gl.id);
            let made_here = self
                .st
                .pending
                .iter()
                .any(|(k, p)| k.starts_with("list:") && p.title == gl.title);
            if claimed || made_here {
                continue;
            }
            let free_ok = |e: &glasslet_todo_core::store::ListEntry| {
                !e.read_only()
                    && !self.pairs.lists.contains_key(&e.list.id)
                    && !self.st.lists_off.contains_key(&e.list.id)
                    && !self.held.contains(&e.list.id)
                    && !self.o.others.contains(&e.list.id)
            };
            // Another account's Google list never joins a list by name: one
            // "Work" per account (GOOGLE-ACCOUNTS-DESIGN §6.2).
            let free = if self.o.secondary {
                None
            } else {
                self.store
                    .lists
                    .iter()
                    .filter(|e| free_ok(e))
                    .find(|e| norm(&e.list.name) == norm(&gl.title))
                    .map(|e| e.list.id.clone())
            };
            // The same id on every PC (agy review #5): two PCs taking this
            // list before Drive met make one Glasslet list, not two paired
            // to one Google list. Google's first list is its default list:
            // on a PC that has made none, it becomes the default list (no
            // empty "할일" made and sent to Google).
            let fresh_default = !self.o.secondary
                && there.first().is_some_and(|f| f.id == gl.id)
                && self.store.list(DEFAULT_LIST).is_none()
                && !self.store.trash_lists.iter().any(|t| t.id == DEFAULT_LIST)
                && !self.pairs.lists.contains_key(DEFAULT_LIST);
            let lid = if fresh_default {
                DEFAULT_LIST.to_string()
            } else {
                list_gid(&gl.id)
            };
            let made = self
                .store
                .lists
                .iter()
                .find(|e| e.list.id == lid)
                .filter(|e| free_ok(e))
                .map(|e| e.list.id.clone());
            let by_name = free.is_some();
            let id = if let Some(id) = free.or(made) {
                id
            } else {
                let name = if gl.title.trim().is_empty() {
                    "Google Tasks".to_string()
                } else {
                    gl.title.clone()
                };
                match self.store.list_add_with_id(&lid, &name, self.o.now) {
                    Ok(id) => {
                        self.r.received += 1;
                        self.r.changed_here = true;
                        id
                    }
                    Err(e) => {
                        self.local_err("a list from Google Tasks", &e);
                        continue;
                    }
                }
            };
            self.r.lists_taken.push((gl.title.clone(), by_name));
            self.pairs.lists.insert(id, gl.id.clone());
            self.save();
        }
    }

    fn list_whole_or_since(&mut self, tl: &str, min: Option<&str>) -> Result<Vec<GTask>, Stop> {
        let mut page: Option<String> = None;
        let mut items = Vec::new();
        loop {
            let (t, p) = (tl.to_string(), page.clone());
            let Some(pg) = self.call(false, "listing Google Tasks", |a| {
                a.list(&t, min, p.as_deref())
            })?
            else {
                return Err(Stop::Net("a list could not be read".into()));
            };
            items.extend(pg.items);
            page = pg.next;
            if page.is_none() {
                return Ok(items);
            }
        }
    }

    fn listings(&mut self) -> Result<(), Stop> {
        let full = self.full_day || !self.st.ordered;
        let mut tls: Vec<String> = self.mirrored.values().cloned().collect();
        tls.extend(self.live_twins.iter().cloned());
        let by_g: BTreeMap<String, String> = self
            .pairs
            .tasks
            .iter()
            .map(|(k, p)| (p.g.clone(), k.clone()))
            .collect();
        for tl in tls {
            // A twin list is always read whole: it goes only when seen empty.
            let twin = self.pairs.dropped_lists.contains_key(&tl);
            let mut min = if full || twin || self.st.relist.contains(&tl) {
                None
            } else {
                self.st.cursor.get(&tl).cloned()
            };
            let mut items = self.list_whole_or_since(&tl, min.as_deref())?;
            // A paired item in a new place: its siblings' positions may have
            // changed unseen (moves do not stamp them), so read it whole.
            let moved = |g: &GTask| {
                by_g.get(&g.id)
                    .and_then(|k| self.st.proj.get(k))
                    .is_some_and(|p| p.g == g.id && (p.gp != g.parent || p.pos != g.position))
            };
            // A new item renumbers its siblings unseen too (agy review #4).
            // (Stamped after the cursor: an untitled item, never paired, comes
            // again with the cursor's stamp and must not read whole every run.)
            let new_item = |g: &GTask| {
                !g.deleted
                    && g.origin == Origin::Own
                    && !by_g.contains_key(&g.id)
                    && !self.pairs.dropped.contains_key(&g.id)
                    && min.as_deref().is_some_and(|m| g.updated.as_str() > m)
            };
            // A paired open task here whose item this PC has never placed
            // (a pair from another PC, a twin's other key) and that the
            // listing left out: its place is unknown, so read it whole.
            let lid = self
                .mirrored
                .iter()
                .find(|(_, x)| **x == tl)
                .map(|(k, _)| k.clone());
            let unplaced = |items: &[GTask]| {
                lid.as_ref()
                    .and_then(|l| self.store.list(l))
                    .is_some_and(|l| {
                        l.items.iter().filter(|t| !t.done).any(|t| {
                            let k = key_of(t);
                            self.pairs.tasks.get(&k).is_some_and(|p| {
                                p.l == tl
                                    && !items.iter().any(|g| g.id == p.g)
                                    && self
                                        .st
                                        .proj
                                        .get(&k)
                                        .is_none_or(|x| x.g != p.g || x.pos.is_empty())
                            })
                        })
                    })
            };
            if min.is_some() && (items.iter().any(|g| moved(g) || new_item(g)) || unplaced(&items))
            {
                min = None;
                items = self.list_whole_or_since(&tl, None)?;
            }
            if min.is_none() {
                self.full.insert(tl.clone());
            }
            for g in items {
                let keep = match self.seen.get(&g.id) {
                    Some((_, old)) => old.deleted && !g.deleted,
                    None => true,
                };
                if keep {
                    self.seen.insert(g.id.clone(), (tl.clone(), g));
                }
            }
        }
        Ok(())
    }

    /// Lists this run wrote into are read whole again: an insert or a move
    /// may have numbered their items again without stamping them, and the
    /// imports' and the order pass's places must be Google's real ones.
    fn refresh(&mut self) -> Result<(), Stop> {
        let tls: Vec<String> = std::mem::take(&mut self.moved)
            .into_iter()
            .filter(|tl| self.mirrored.values().any(|x| x == tl))
            .collect();
        for tl in tls {
            for g in self.list_whole_or_since(&tl, None)? {
                self.seen.insert(g.id.clone(), (tl.clone(), g));
            }
            self.full.insert(tl);
        }
        Ok(())
    }

    /// Inserts sent before a crash: the item is there, so pair it.
    fn adopt(&mut self) {
        let paired: BTreeSet<String> = self.pairs.tasks.values().map(|p| p.g.clone()).collect();
        let pending = std::mem::take(&mut self.st.pending);
        for (key, p) in pending {
            if key.starts_with("list:") {
                self.st.pending.insert(key, p);
                continue;
            }
            if self.pairs.tasks.contains_key(&key) {
                continue;
            }
            let found = self
                .seen
                .values()
                .find(|(l, g)| {
                    *l == p.l && !g.deleted && g.title == p.title && !paired.contains(&g.id)
                })
                .map(|(_, g)| g.id.clone());
            if let Some(g) = found {
                self.pairs.tasks.insert(key, Pair { l: p.l, g, m: 0 });
            }
        }
        self.save();
    }

    /// One item under two keys: a repeat re-keyed on one PC keeps its
    /// current key; two tasks keep the smaller key, the other goes to the trash.
    fn twins(&mut self) {
        let mut by_g: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (k, p) in &self.pairs.tasks {
            by_g.entry(p.g.clone()).or_default().push(k.clone());
        }
        for (_, keys) in by_g.into_iter().filter(|(_, k)| k.len() > 1) {
            let ids: BTreeSet<&str> = keys.iter().map(|k| task_of(k)).collect();
            if ids.len() == 1 {
                let id = task_of(&keys[0]).to_string();
                let cur = self.store.get(&id).map(key_of);
                let keep = cur
                    .filter(|c| keys.contains(c))
                    .unwrap_or_else(|| keys.iter().max().cloned().unwrap_or_default());
                for k in keys.iter().filter(|k| **k != keep) {
                    self.pairs.tasks.remove(k);
                    self.forget_proj(k);
                }
            } else {
                let keep = keys.iter().min().cloned().unwrap_or_default();
                for k in keys.iter().filter(|k| **k != keep) {
                    self.pairs.tasks.remove(k);
                    self.forget_proj(k);
                    let id = task_of(k).to_string();
                    if self.store.get(&id).is_some() {
                        // Its subtasks are not twins of it: they go under the
                        // kept task when it is in their list, else to the top
                        // level, never to the trash with it.
                        // (Finished ones too; the kept task must be an open
                        // top-level task of their list. agy fold #1)
                        let kept = task_of(&keep).to_string();
                        let usable = match (self.store.find(&kept), self.store.find(&id)) {
                            (Some((a, At::Open(i))), Some((b, _))) if a == b => {
                                let l = &self.store.lists[a].list;
                                !l.items[i].done && parent_in(l, &l.items[i]).is_none()
                            }
                            _ => false,
                        };
                        let kids: Vec<String> = match self.store.find(&id) {
                            Some((li, At::Open(_))) => {
                                let l = &self.store.lists[li].list;
                                l.items
                                    .iter()
                                    .filter(|t| parent_in(l, t) == Some(id.as_str()))
                                    .map(|t| t.id.clone())
                                    .collect()
                            }
                            _ => Vec::new(),
                        };
                        let mut stuck = false;
                        for kid in kids {
                            let under = if usable {
                                self.store
                                    .set_parent(&kid, Some(&kept), &Place::Bottom, self.o.now)
                            } else {
                                Err(WriteError::Usage(String::new()))
                            };
                            if under.is_err()
                                && let Err(e) =
                                    self.store
                                        .set_parent(&kid, None, &Place::Bottom, self.o.now)
                            {
                                self.local_err("a twin task's subtask", &e);
                                stuck = true;
                            }
                        }
                        if stuck {
                            continue; // kept, not to the trash with a subtask still under it
                        }
                        self.r.changed_here = true;
                        match self.store.delete(&id, self.o.now) {
                            Ok(()) => {
                                self.r.to_trash += 1;
                                self.r.changed_here = true;
                            }
                            Err(e) => self.local_err("a twin task", &e),
                        }
                    }
                }
            }
        }
        self.save();
    }

    /// Paired items a whole listing did not show: asked one by one; only
    /// 404 or `deleted` counts as gone (§12.4), anything else as unknown.
    fn missing(&mut self) -> Result<(), Stop> {
        let ask: Vec<(String, String)> = self
            .pairs
            .tasks
            .values()
            .filter(|p| self.full.contains(&p.l) && !self.seen.contains_key(&p.g))
            .map(|p| (p.l.clone(), p.g.clone()))
            .collect();
        for (l, g) in ask {
            let (tl, id) = (l.clone(), g.clone());
            match self.net.call(false, |a| a.get(&tl, &id)) {
                Ok(t) => {
                    self.seen.insert(g, (l, t));
                }
                Err(CallErr::Item(TErr::NotFound)) => {
                    self.seen.insert(
                        g.clone(),
                        (
                            l,
                            GTask {
                                id: g,
                                deleted: true,
                                ..GTask::default()
                            },
                        ),
                    );
                }
                Err(CallErr::Item(e)) => self.r.errors.push(format!("checking a Google task: {e}")),
                Err(CallErr::Stop(s)) => return Err(s),
            }
        }
        Ok(())
    }

    fn count_deletes(&self, local: &Local) -> usize {
        self.pairs
            .tasks
            .iter()
            .filter(|(k, p)| {
                let Some((_, _, t)) = local.tasks.get(task_of(k)) else {
                    return false;
                };
                let Some(pr) = self.st.proj.get(*k).filter(|pr| pr.g == p.g) else {
                    return false;
                };
                !t.recurring()
                    && self.seen.get(&p.g).is_some_and(|(_, g)| g.deleted)
                    && here_of(t) == pr.here
            })
            .count()
    }

    // ---------------------------------------------------------------- pairs

    fn drop_pair(&mut self, key: &str, g: &str) {
        self.pairs.drop_item(g, self.o.now);
        self.forget_proj(key);
        self.save();
    }

    /// A pair's state goes. When its task leaves the mirror, the task after
    /// it takes its base as its own (agy 2차 #1): the order pass later in
    /// this run (or a later run, if this one stops first) then reads that
    /// task's place against what this task stood after, so a move made on
    /// either side since is still seen as that side's.
    fn forget_proj(&mut self, key: &str) {
        let Some(gone) = self.st.proj.remove(key) else {
            return;
        };
        let id = task_of(key);
        if self.st.proj.keys().any(|k| task_of(k) == id) {
            return; // a repeat's other occurrence: the task stays
        }
        let Some((parent, prev)) = gone.base else {
            return;
        };
        for p in self.st.proj.values_mut() {
            if p.base
                .as_ref()
                .is_some_and(|(bp, bprev)| *bp == parent && bprev.as_deref() == Some(id))
            {
                p.base = Some((parent.clone(), prev.clone()));
            }
        }
    }

    /// Before `id` (deleted in Google, unchanged here) goes to the trash
    /// with its subtasks: those Google deleted too and unchanged here go
    /// with it (returned: key, Google id); any other (changed here, or
    /// never sent) goes to the top level first, so the cascade never
    /// takes an edit (agy review #1). Read from the store as it is now,
    /// not the run's snapshot.
    fn kids_for_delete(&mut self, id: &str) -> Option<Vec<(String, String)>> {
        let Some((li, At::Open(_))) = self.store.find(id) else {
            return Some(Vec::new());
        };
        let l = &self.store.lists[li].list;
        let kids: Vec<Task> = l
            .items
            .iter()
            .filter(|t| parent_in(l, t) == Some(id))
            .cloned()
            .collect();
        let mut with = Vec::new();
        for c in kids {
            let ck = key_of(&c);
            let goes = self
                .pairs
                .tasks
                .get(&ck)
                .filter(|cp| self.seen.get(&cp.g).is_some_and(|(_, g)| g.deleted))
                .filter(|cp| {
                    self.st
                        .proj
                        .get(&ck)
                        .is_some_and(|p| p.g == cp.g && p.here == here_of(&c))
                })
                .map(|cp| cp.g.clone());
            match goes {
                Some(g) => with.push((ck, g)),
                None => match self.store.set_parent(
                    &c.id,
                    None,
                    &Place::After(id.to_string()),
                    self.o.now,
                ) {
                    Ok(()) => self.r.changed_here = true,
                    Err(e) => {
                        self.local_err("keeping a subtask of a task deleted in Google Tasks", &e);
                        return None;
                    }
                },
            }
        }
        Some(with)
    }

    fn delete_there(&mut self, key: &str, tl: &str, g: &str) -> Result<(), Stop> {
        let (l, i) = (tl.to_string(), g.to_string());
        if self
            .call(true, "deleting in Google Tasks", |a| a.delete(&l, &i))?
            .is_some()
        {
            self.r.sent += 1;
            self.r.deleted_there += 1;
            self.drop_pair(key, g);
        }
        Ok(())
    }

    /// Google's values, kept whole as a task in `trash/conflicts/`.
    fn aside(&mut self, task: &Task, there: &Side, gid: &str) {
        let mut json = task.to_json();
        json["title"] = serde_json::json!(there.title);
        json["note"] = serde_json::json!(there.notes);
        json["due"] = serde_json::json!(there.due);
        json["done"] = serde_json::json!(there.done);
        json["from"] = serde_json::json!("google-tasks");
        json["g"] = serde_json::json!(gid);
        let dir = self.roots.trash().join("conflicts");
        let mut attempt = 0;
        let path = loop {
            let candidate = dir.join(format!(
                "gtasks-{}-{}{}.json",
                task.id,
                self.o.now,
                if attempt == 0 {
                    String::new()
                } else {
                    format!("-{attempt}")
                }
            ));
            if !candidate.exists() {
                break candidate;
            }
            attempt += 1;
        };
        match glasslet_shell::paths::write_atomic(
            &path,
            &(serde_json::to_string_pretty(&json).unwrap_or_default() + "\n"),
        ) {
            Ok(()) => self.r.aside += 1,
            Err(e) => self
                .r
                .errors
                .push(format!("keeping Google's values aside: {e}")),
        }
    }

    fn insert_there(&mut self, key: &str, tl: &str, task: &Task, at: &Spot) -> Result<(), Stop> {
        let here = here_of(task);
        self.st.pending.insert(
            key.to_string(),
            Pending {
                l: tl.to_string(),
                title: cut(&here.title, TITLE_MAX),
            },
        );
        self.save();
        let (l, fields) = (tl.to_string(), all_fields(&here));
        let mut made = None;
        if *at != Spot::default() {
            let spot = at.clone();
            match self.net.call(true, |api| api.insert(&l, &fields, &spot)) {
                Ok(g) => made = Some(g),
                Err(CallErr::Stop(s)) => return Err(s),
                // The place was refused: first at the top level; the order pass moves it.
                Err(CallErr::Item(_)) => {}
            }
        }
        let g = if let Some(g) = made {
            g
        } else {
            let top = Spot::default();
            let Some(g) = self.call(true, "adding to Google Tasks", |spot| {
                spot.insert(&l, &fields, &top)
            })?
            else {
                self.st.pending.remove(key);
                return Ok(());
            };
            g
        };
        self.moved.insert(tl.to_string());
        self.r.sent += 1;
        self.r.created_there += 1;
        self.st.pending.remove(key);
        self.pairs.tasks.insert(
            key.to_string(),
            Pair {
                l: tl.to_string(),
                g: g.id.clone(),
                m: 0,
            },
        );
        self.st.proj.insert(
            key.to_string(),
            Proj {
                l: tl.to_string(),
                g: g.id.clone(),
                etag: g.etag.clone(),
                here,
                there: there_of(&g),
                gone: false,
                gp: g.parent.clone(),
                pos: g.position.clone(),
                base: None,
            },
        );
        self.save();
        Ok(())
    }

    /// A pair whose task is gone from the mirror: the pair goes when
    /// Google deleted the item too, else the item is deleted there.
    fn retire_pair(&mut self, key: &str, pair: &Pair, tl_now: &str) -> Result<(), Stop> {
        if self.seen.get(&pair.g).is_some_and(|(_, g)| g.deleted) {
            self.drop_pair(key, &pair.g);
        } else {
            self.delete_there(key, tl_now, &pair.g)?;
        }
        Ok(())
    }

    /// The Google list a pair's item is in now (as last listed).
    fn list_now(&self, pair: &Pair) -> String {
        self.seen
            .get(&pair.g)
            .map_or_else(|| pair.l.clone(), |(l, _)| l.clone())
    }

    /// A pair whose task Google deleted: made again at the next occurrence,
    /// sent to the trash here, or made again there.
    fn pair_deleted_there(
        &mut self,
        key: &str,
        pair: &Pair,
        t: &Task,
        target: &str,
        proj: Option<&Proj>,
        block: bool,
    ) -> Result<(), Stop> {
        let id = task_of(key).to_string();
        let tl_now = self.list_now(pair);
        if t.recurring() {
            // Not "skip this time" from a window that holds less: made again at the next occurrence.
            let mut p = proj.cloned().unwrap_or_else(|| Proj {
                l: tl_now.clone(),
                g: pair.g.clone(),
                here: here_of(t),
                ..Proj::default()
            });
            if !p.gone {
                p.gone = true;
                self.st.proj.insert(key.to_string(), p);
                self.save();
            }
            return Ok(());
        }
        let unchanged = proj.is_some_and(|p| p.here == here_of(t));
        if unchanged {
            if block {
                return Ok(());
            }
            // Deleting here takes the subtasks along: only those Google
            // deleted too and unchanged here; the rest stay, top level.
            let Some(with) = self.kids_for_delete(&id) else {
                return Ok(()); // a subtask could not be kept: the parent stays this time
            };
            match self.store.delete(&id, self.o.now) {
                Ok(()) => {
                    self.r.to_trash += 1;
                    self.r.received += 1;
                    self.r.changed_here = true;
                    self.drop_pair(key, &pair.g);
                    for (ck, cg) in with {
                        self.r.to_trash += 1;
                        self.r.received += 1;
                        self.drop_pair(&ck, &cg);
                    }
                }
                Err(e) => {
                    self.local_err("moving a task deleted in Google Tasks to the trash", &e);
                }
            }
        } else {
            // Changed here since: the edit wins, made again in Google.
            self.drop_pair(key, &pair.g);
            self.insert_there(key, target, t, &Spot::default())?;
        }
        Ok(())
    }

    /// A pair whose task is in no list: in the trash, deleted for good, or
    /// not readable now.
    fn pair_not_listed(
        &mut self,
        key: &str,
        pair: &Pair,
        tl_now: &str,
        local: &Local,
    ) -> Result<(), Stop> {
        let id = task_of(key);
        // Not in any list: in the trash, deleted for good, or not readable now.
        if !self.in_mirror(tl_now) {
            return Ok(());
        }
        let gone_here = local.trash.contains_key(id) || read_purged(self.roots).contains_key(id);
        if gone_here {
            if let (Some(t), Some(p), Some((_, g))) = (
                local.trash.get(id).cloned(),
                self.st.proj.get(key).cloned(),
                self.seen.get(&pair.g).cloned(),
            ) && !g.deleted
                && there_of(&g) != p.there
            {
                self.aside(&t, &there_of(&g), &pair.g);
            }
            self.retire_pair(key, pair, tl_now)?;
        }
        Ok(())
    }

    /// Whether a Google list is one this run mirrors (or a twin of one).
    fn in_mirror(&self, tl: &str) -> bool {
        self.mirrored.values().any(|x| x == tl) || self.live_twins.contains(tl)
    }

    fn pair(&mut self, key: &str, local: &Local, block: bool) -> Result<(), Stop> {
        let Some(pair) = self.pairs.tasks.get(key).cloned() else {
            return Ok(());
        };
        let id = task_of(key).to_string();
        let tl_now = self.list_now(&pair);
        let Some((list, _, t)) = local.tasks.get(&id).cloned() else {
            return self.pair_not_listed(key, &pair, &tl_now, local);
        };
        if t.recurring() && key_of(&t) != key {
            return Ok(()); // a finished or old occurrence: see `locals`
        }
        if self.held.contains(&list) {
            return Ok(()); // to be folded into another list: left as it is
        }
        let target = self.mirrored.get(&list).cloned();
        if target.is_none() {
            // Moved to a list that is not mirrored (or this list is off).
            if self.in_mirror(&tl_now) && self.pairs.lists.get(&list).is_none_or(|tl| *tl != tl_now)
            {
                self.retire_pair(key, &pair, &tl_now)?;
            }
            return Ok(());
        }
        let target = target.unwrap_or_default();
        // What Google holds now (missing ones were asked in `missing`).
        let mut remote = self.seen.get(&pair.g).map(|(_, g)| g.clone());
        // A base for another item (a twin dropped since) is no base.
        let proj = self.st.proj.get(key).cloned().filter(|p| p.g == pair.g);
        if remote.as_ref().is_some_and(|g| g.deleted) {
            return self.pair_deleted_there(key, &pair, &t, &target, proj.as_ref(), block);
        }
        if proj.as_ref().is_some_and(|p| p.gone) {
            return Ok(());
        }
        // Moves between lists.
        let mut tl_now = tl_now;
        let mut t = t;
        if tl_now != target {
            let mut along = None;
            let base = proj
                .as_ref()
                .map_or_else(|| pair.l.clone(), |p| p.l.clone());
            let moved_here = target != base;
            let dest_list = self
                .pairs
                .list_of(&tl_now)
                .map(str::to_string)
                .filter(|l| self.mirrored.contains_key(l));
            if !moved_here && let Some(dest) = dest_list {
                match self.store.move_to(&id, &dest, self.o.now) {
                    Ok(()) => {
                        self.r.received += 1;
                        self.r.changed_here = true;
                    }
                    Err(e) => {
                        self.local_err("moving a task as in Google Tasks", &e);
                        return Ok(());
                    }
                }
                if let Some(x) = self.store.get(&id) {
                    t = x.clone();
                }
            } else {
                let (l, g, d) = (tl_now.clone(), pair.g.clone(), target.clone());
                let Some(moved) =
                    self.call(true, "moving in Google Tasks", |a| a.move_to(&l, &g, &d))?
                else {
                    return Ok(());
                };
                self.r.sent += 1;
                if moved.id != pair.g {
                    self.pairs.drop_item(&pair.g, self.o.now);
                }
                self.moved.insert(target.clone());
                self.seen
                    .insert(moved.id.clone(), (target.clone(), moved.clone()));
                along = Some(tl_now.clone());
                tl_now.clone_from(&target);
                remote = Some(moved);
            }
            let p = self.pairs.tasks.entry(key.to_string()).or_default();
            p.l.clone_from(&tl_now);
            p.g = remote
                .as_ref()
                .map_or_else(|| pair.g.clone(), |g| g.id.clone());
            p.m += 1;
            if let Some(pr) = self.st.proj.get_mut(key) {
                pr.l.clone_from(&tl_now);
                pr.g.clone_from(&p.g);
            }
            self.save();
            // Its own move saved first: a stop while asking keeps it.
            if let Some(from) = along {
                self.kids_moved_along(&from, &pair.g, &target)?;
            }
        } else if pair.l != tl_now {
            // In the right list already (taken along with its parent, say)
            // but paired to the old one: the pair follows (agy 2차 #2).
            self.repair_list(&pair.g, &tl_now);
        }
        let g_id = self
            .pairs
            .tasks
            .get(key)
            .map(|p| p.g.clone())
            .unwrap_or(pair.g);
        self.fields(key, &tl_now, &g_id, &t, remote.as_ref(), proj.as_ref())
    }

    /// Google moves a task's subtasks to another list with it (agy 2차 #2):
    /// each one known under it is asked for in the new list, and where it
    /// is there, this run's listing, its pair and its state follow, so its
    /// own pair neither moves it again (a 404) nor later reads it as gone.
    fn kids_moved_along(&mut self, from: &str, parent: &str, to: &str) -> Result<(), Stop> {
        let mut kids: BTreeSet<String> = self
            .seen
            .values()
            .filter(|(l, x)| l == from && !x.deleted && x.parent.as_deref() == Some(parent))
            .map(|(_, x)| x.id.clone())
            .collect();
        kids.extend(
            self.st
                .proj
                .values()
                .filter(|p| p.l == from && !p.gone && p.gp.as_deref() == Some(parent))
                .map(|p| p.g.clone()),
        );
        for g in kids {
            let (l, id) = (to.to_string(), g.clone());
            match self.net.call(false, |a| a.get(&l, &id)) {
                Ok(x) if !x.deleted => {
                    self.seen.insert(g.clone(), (to.to_string(), x));
                    self.repair_list(&g, to);
                }
                Ok(_) | Err(CallErr::Item(_)) => {} // still where it was: its own pair moves it
                Err(CallErr::Stop(s)) => return Err(s),
            }
        }
        Ok(())
    }

    /// The pairs and state of Google item `g` say it is in list `tl`.
    fn repair_list(&mut self, g: &str, tl: &str) {
        let mut changed = false;
        for p in self
            .pairs
            .tasks
            .values_mut()
            .filter(|p| p.g == g && p.l != tl)
        {
            p.l = tl.to_string();
            p.m += 1;
            changed = true;
        }
        for p in self.st.proj.values_mut().filter(|p| p.g == g && p.l != tl) {
            p.l = tl.to_string();
            changed = true;
        }
        if changed {
            self.save();
        }
    }

    /// Takes Google's changes into this PC's task. `false`: one was
    /// refused, nothing more is done for this task this time.
    fn take_from_google(&mut self, t: &Task, take: &Change, take_done: Option<bool>) -> bool {
        let id = t.id.clone();
        // This PC first (a crash after it reads as "both the same" next time).
        let edits = take.title.is_some() || take.note.is_some() || take.due.is_some();
        if edits {
            match self.store.edit(&id, take, self.o.now) {
                Ok(()) => {
                    self.r.received += 1;
                    self.r.changed_here = true;
                }
                Err(e) => {
                    self.local_err("a change from Google Tasks", &e);
                    return false;
                }
            }
        }
        if let Some(d) = take_done {
            let expect = if t.recurring() {
                Expect::Due(t.due)
            } else {
                Expect::Any
            };
            let res = if d {
                self.store.done(&id, expect, self.o.now)
            } else {
                self.store.undone(&id, expect, self.o.now)
            };
            match res {
                Ok(_) => {
                    self.r.received += 1;
                    self.r.changed_here = true;
                }
                Err(e) => {
                    self.local_err("finishing as in Google Tasks", &e);
                    return false;
                }
            }
        }
        true
    }

    /// Three-way per field (base = `proj`).
    fn fields(
        &mut self,
        key: &str,
        tl: &str,
        gid: &str,
        task: &Task,
        remote: Option<&GTask>,
        proj: Option<&Proj>,
    ) -> Result<(), Stop> {
        let here = here_of(task);
        // Not listed (incremental) or the same etag: Google did not change it.
        let there = match (remote, proj) {
            (Some(r), Some(entry)) if r.etag == entry.etag && !entry.etag.is_empty() => {
                entry.there.clone()
            }
            (Some(r), _) => there_of(r),
            (None, Some(entry)) => entry.there.clone(),
            (None, None) => return Ok(()), // nothing known yet: the next full listing
        };
        let Diff {
            f,
            take,
            take_done,
            conflict,
        } = diff_sides(task, &here, &there, proj, remote.is_some());
        if !self.take_from_google(task, &take, take_done) {
            return Ok(());
        }
        if conflict && remote.is_some() {
            self.aside(task, &there, gid);
        }
        let mut echo = remote.cloned();
        if !f.is_empty() {
            let (list_id, item_id, ff) = (tl.to_string(), gid.to_string(), f.clone());
            match self.call(true, "changing in Google Tasks", |a| {
                a.patch(&list_id, &item_id, &ff)
            })? {
                Some(x) => {
                    self.r.sent += 1;
                    if let Some((_, old)) = self.seen.get_mut(gid) {
                        *old = x.clone();
                    }
                    echo = Some(x);
                }
                None => return Ok(()),
            }
        }
        // Agreed: this PC's values as they are now (a repeat done here moved on:
        // its pair keeps the finished occurrence), Google's as it answered.
        let mut now_here = here.clone();
        if let Some(x) = &take.title {
            now_here.title.clone_from(x);
        }
        if let Some(x) = &take.note {
            now_here.notes.clone_from(x);
        }
        if let Some(x) = &take.due {
            now_here.due = x.map(|d| d.date.to_string());
        }
        if let Some(d) = take_done {
            now_here.done = d;
        }
        let there_now = echo.as_ref().map(there_of).unwrap_or(there);
        let etag = echo
            .as_ref()
            .map(|e| e.etag.clone())
            .or(proj.map(|entry| entry.etag.clone()))
            .unwrap_or_default();
        let (gp, pos) = match &echo {
            Some(e) => (e.parent.clone(), e.position.clone()),
            None => proj
                .map(|entry| (entry.gp.clone(), entry.pos.clone()))
                .unwrap_or_default(),
        };
        let base = proj.and_then(|entry| entry.base.clone());
        let entry = Proj {
            l: tl.to_string(),
            g: gid.to_string(),
            etag,
            here: now_here,
            there: there_now,
            gone: false,
            gp,
            pos,
            base,
        };
        if self.st.proj.get(key) != Some(&entry) {
            self.st.proj.insert(key.to_string(), entry);
            self.save();
        }
        Ok(())
    }

    // ---------------------------------------------------- this PC's tasks

    /// This PC's new tasks, made in Google in their place: open ones in
    /// hand order (parents first, each after its previous sibling), then
    /// the rest (finished ones) at the top.
    fn locals(&mut self, local: &Local) -> Result<(), Stop> {
        let lists: Vec<(String, String)> = self
            .mirrored
            .iter()
            .map(|(l, tl)| (l.clone(), tl.clone()))
            .collect();
        for (list, tl) in lists {
            let mut done_ids = BTreeSet::new();
            let gs = self
                .store
                .list(&list)
                .map(|l| groups(l, &|_| true))
                .unwrap_or_default();
            for (parent, kids) in gs {
                let gparent = parent
                    .as_ref()
                    .and_then(|p| self.store.get(p))
                    .map(key_of)
                    .and_then(|k| self.pairs.tasks.get(&k))
                    .map(|p| p.g.clone());
                let mut prev: Option<String> = None;
                for t in kids {
                    done_ids.insert(t.id.clone());
                    let key = key_of(&t);
                    if t.recurring() {
                        self.occurrences(&key, &t, local)?;
                    }
                    if !self.pairs.tasks.contains_key(&key) {
                        // A parent not in Google yet: at the top level for now.
                        let at = if parent.is_some() && gparent.is_none() {
                            Spot::default()
                        } else {
                            Spot {
                                parent: gparent.clone(),
                                previous: prev.clone(),
                            }
                        };
                        self.insert_there(&key, &tl, &t, &at)?;
                    }
                    if let Some(p) = self.pairs.tasks.get(&key) {
                        prev = Some(p.g.clone());
                    }
                }
            }
            let rest: Vec<Task> = local
                .tasks
                .values()
                .filter(|(l, in_file, t)| *in_file && *l == list && !done_ids.contains(&t.id))
                .map(|(_, _, t)| t.clone())
                .collect();
            for t in rest {
                let key = key_of(&t);
                if t.recurring() {
                    self.occurrences(&key, &t, local)?;
                }
                if !self.pairs.tasks.contains_key(&key) {
                    self.insert_there(&key, &tl, &t, &Spot::default())?;
                }
            }
        }
        Ok(())
    }

    /// A repeat's other pairs (§12.5): finished occurrences stay (made
    /// finished in Google if not yet), an open old one is moved to the
    /// current occurrence instead of making a new item, others go.
    fn occurrences(&mut self, key: &str, task: &Task, local: &Local) -> Result<(), Stop> {
        let mut others: Vec<String> = self
            .pairs
            .keys_of(&task.id)
            .into_iter()
            .filter(|other_key| other_key != key)
            .collect();
        others.sort();
        let mut open = Vec::new();
        for other_key in others {
            let pair = self.pairs.tasks[&other_key].clone();
            let pr = self.st.proj.get(&other_key).cloned();
            if local.history.contains(&other_key) {
                if pr.as_ref().is_some_and(|x| !x.there.done && !x.gone) {
                    let (l, g) = (pair.l.clone(), pair.g.clone());
                    let fields = Fields {
                        completed: Some(true),
                        ..Fields::default()
                    };
                    if let Some(e) = self.call(true, "finishing in Google Tasks", |a| {
                        a.patch(&l, &g, &fields)
                    })? {
                        self.r.sent += 1;
                        if let Some(x) = self.st.proj.get_mut(&other_key) {
                            x.there = there_of(&e);
                            x.etag = e.etag;
                            x.here.done = true;
                        }
                        self.save();
                    }
                }
            } else if pr.as_ref().is_some_and(|x| x.gone) {
                self.pairs.tasks.remove(&other_key);
                self.forget_proj(&other_key);
                self.save();
            } else {
                open.push(other_key);
            }
        }
        if !self.pairs.tasks.contains_key(key)
            && let Some(old) = open.pop()
        {
            // Moved on without finishing: the same item gets the new date.
            let pair = self.pairs.tasks[&old].clone();
            let here = here_of(task);
            let fields = Fields {
                due: Some(here.due.clone()),
                completed: Some(false),
                ..Fields::default()
            };
            let (l, g) = (pair.l.clone(), pair.g.clone());
            if let Some(e) = self.call(true, "moving a repeat's date in Google Tasks", |a| {
                a.patch(&l, &g, &fields)
            })? {
                self.r.sent += 1;
                self.pairs.tasks.remove(&old);
                let mut pr = self.st.proj.remove(&old).unwrap_or_default();
                // Its Google list stays as it is: a move here goes as a move next time.
                self.pairs.tasks.insert(
                    key.to_string(),
                    Pair {
                        l: pair.l.clone(),
                        g: e.id.clone(),
                        m: pair.m,
                    },
                );
                pr.l.clone_from(&pair.l);
                pr.g.clone_from(&e.id);
                pr.etag.clone_from(&e.etag);
                pr.there = there_of(&e);
                pr.here = Side {
                    due: here.due.clone(),
                    done: false,
                    ..pr.here
                };
                if pr.here.title.is_empty() {
                    pr.here = here;
                }
                self.st.proj.insert(key.to_string(), pr);
                self.save();
            } else {
                open.push(old);
            }
        }
        for other_key in open {
            let pair = self.pairs.tasks[&other_key].clone();
            self.delete_there(&other_key, &pair.l, &pair.g)?;
        }
        Ok(())
    }

    // ---------------------------------------------------- Google's new items

    /// Google's place of a paired item: this run's listing, else as last seen.
    fn g_place(&self, key: &str, g: &str) -> Option<(Option<String>, String)> {
        if let Some((_, x)) = self.seen.get(g) {
            return Some((x.parent.clone(), x.position.clone()));
        }
        self.st
            .proj
            .get(key)
            .filter(|p| p.g == g && !p.pos.is_empty())
            .map(|p| (p.gp.clone(), p.pos.clone()))
    }

    /// The local task paired with a Google item.
    fn local_of_g(&self, g: &str) -> Option<String> {
        self.pairs
            .tasks
            .iter()
            .find(|(_, p)| p.g == g)
            .map(|(k, _)| task_of(k).to_string())
    }

    /// Where an item new from Google goes here: under the local twin of its
    /// Google parent (a top-level, open, not repeating task of `list`), right
    /// after the nearest earlier Google sibling that is here.
    fn import_place(&self, list: &str, tl: &str, g: &GTask) -> (Option<String>, Place) {
        let parent = g
            .parent
            .as_ref()
            .and_then(|gp| self.local_of_g(gp))
            .filter(|p| {
                self.store.find(p).is_some_and(|(li, at)| {
                    matches!(at, At::Open(_)) && self.store.lists[li].list.id == list
                }) && self.store.get(p).is_some_and(|t| !t.done && !t.recurring())
                    && self.store.parent_of(p).is_none()
            });
        let mut before: Vec<GKeyed> = Vec::new();
        for (key, pr) in self
            .pairs
            .tasks
            .iter()
            .filter(|(_, pr)| pr.l == tl && pr.g != g.id)
        {
            let Some((gp, pos)) = self.g_place(key, &pr.g) else {
                continue;
            };
            if gp != g.parent || (pos.clone(), pr.g.clone()) >= (g.position.clone(), g.id.clone()) {
                continue;
            }
            let id = task_of(key).to_string();
            if self.store.get(&id).is_some_and(|t| !t.done) && self.store.parent_of(&id) == parent {
                before.push(((pos, pr.g.clone()), id));
            }
        }
        let place = before
            .into_iter()
            .max()
            .map_or(Place::Top, |(_, id)| Place::After(id));
        (parent, place)
    }

    fn imports(&mut self) {
        let paired: BTreeSet<String> = self.pairs.tasks.values().map(|p| p.g.clone()).collect();
        let mut items: Vec<(String, GTask)> = self
            .seen
            .values()
            .filter(|(tl, g)| {
                self.pairs
                    .list_of(tl)
                    .is_some_and(|l| self.mirrored.contains_key(l))
                    && !g.deleted
                    && g.origin == Origin::Own
                    && !paired.contains(&g.id)
                    && !self.pairs.dropped.contains_key(&g.id)
            })
            .cloned()
            .collect();
        // Google's order: parents first, siblings by position.
        items.sort_by(|(la, a), (lb, b)| {
            (la, a.parent.is_some(), &a.position, &a.id).cmp(&(
                lb,
                b.parent.is_some(),
                &b.position,
                &b.id,
            ))
        });
        for (tl, g) in items {
            let list = self.pairs.list_of(&tl).unwrap_or_default().to_string();
            let id = gid(&tl, &g.id);
            let known =
                self.store.get(&id).is_some() || self.store.trash.iter().any(|t| t.task.id == id);
            if !known {
                let title = g.title.trim().to_string();
                if title.is_empty() {
                    continue; // nothing to call it yet (Google keeps it; taken when it has a title)
                }
                let due = g.due.as_deref().and_then(Due::parse);
                let (parent, place) = self.import_place(&list, &tl, &g);
                let new = NewTask {
                    title,
                    note: g.notes.clone(),
                    due,
                    ..NewTask::default()
                };
                if let Err(e) = self.store.create_with_id(Some(&list), &id, new, self.o.now) {
                    self.local_err("a new task from Google Tasks", &e);
                    continue;
                }
                if parent.is_some() || place != Place::Top {
                    let res =
                        match self
                            .store
                            .set_parent(&id, parent.as_deref(), &place, self.o.now)
                        {
                            Err(WriteError::NotFound(_)) => self.store.set_parent(
                                &id,
                                parent.as_deref(),
                                &Place::Top,
                                self.o.now,
                            ),
                            r => r,
                        };
                    if let Err(e) = res {
                        self.local_err("placing a task from Google Tasks", &e);
                    }
                }
                if g.completed || g.hidden {
                    let _ = self.store.done(&id, Expect::Any, self.o.now);
                }
                self.r.created_here += 1;
                self.r.received += 1;
                self.r.changed_here = true;
            }
            self.pairs.tasks.insert(
                id.clone(),
                Pair {
                    l: tl.clone(),
                    g: g.id.clone(),
                    m: 0,
                },
            );
            if !known && let Some(t) = self.store.get(&id) {
                self.st.proj.insert(
                    id.clone(),
                    Proj {
                        l: tl.clone(),
                        g: g.id.clone(),
                        etag: g.etag.clone(),
                        here: here_of(t),
                        there: there_of(&g),
                        gone: false,
                        gp: g.parent.clone(),
                        pos: g.position.clone(),
                        base: None,
                    },
                );
            }
            self.save();
        }
    }

    // ------------------------------------------------- subtasks and order

    /// Both places of `list`'s mirrored open tasks (those whose Google
    /// place is known), or `None` when the list is not here.
    fn shape(&self, list: &str, tl: &str) -> Option<Shape> {
        let l = self.store.list(list)?;
        let mut sh = Shape {
            key: BTreeMap::new(),
            g: BTreeMap::new(),
            gparent: BTreeMap::new(),
            groups: Vec::new(),
            here: BTreeMap::new(),
            tgroups: Vec::new(),
            gkey: BTreeMap::new(),
        };
        let mut known = BTreeMap::new();
        for t in l.items.iter().filter(|t| !t.done) {
            let key = key_of(t);
            let Some(p) = self.pairs.tasks.get(&key).filter(|p| p.l == tl) else {
                continue;
            };
            let Some(place) = self.g_place(&key, &p.g) else {
                continue;
            };
            known.insert(t.id.clone(), (key, p.g.clone(), place, t.recurring()));
        }
        let gs = groups(l, &|t| known.contains_key(&t.id));
        sh.groups = gs
            .into_iter()
            .map(|(p, kids)| (p, kids.into_iter().map(|t| t.id).collect()))
            .collect();
        sh.here = places(&sh.groups, &|_| true);
        let g2l: BTreeMap<&str, &str> = known
            .iter()
            .map(|(id, (_, g, _, _))| (g.as_str(), id.as_str()))
            .collect();
        // Google's groups, in this PC's ids; a parent not mirrored (or a repeat) counts as none.
        let up = |id: &str| -> Option<String> {
            let (_, _, (gp, _), rec) = &known[id];
            let p = g2l.get(gp.as_deref()?)?;
            let (_, _, (pgp, _), prec) = &known[*p];
            (!rec && !prec && pgp.is_none()).then(|| p.to_string())
        };
        let mut by_parent: BTreeMap<Option<String>, Vec<GKeyed>> = BTreeMap::new();
        for (id, (key, g, (gp, pos), _)) in &known {
            sh.key.insert(id.clone(), key.clone());
            sh.g.insert(id.clone(), g.clone());
            sh.gparent.insert(id.clone(), gp.clone());
            sh.gkey.insert(id.clone(), (pos.clone(), g.clone()));
            by_parent
                .entry(up(id))
                .or_default()
                .push(((pos.clone(), g.clone()), id.clone()));
        }
        for v in by_parent.values_mut() {
            v.sort();
        }
        let top: Vec<String> = by_parent
            .remove(&None)
            .unwrap_or_default()
            .into_iter()
            .map(|x| x.1)
            .collect();
        let mut tg = vec![(None, top.clone())];
        for p in &top {
            if let Some(kids) = by_parent.remove(&Some(p.clone())) {
                tg.push((Some(p.clone()), kids.into_iter().map(|x| x.1).collect()));
            }
        }
        sh.tgroups = tg;
        Some(sh)
    }

    /// Google's moves this PC did not make, taken here (in Google's order,
    /// so each previous sibling is in place first).
    fn pull(&mut self, list: &str, tl: &str) {
        let Some(sh) = self.shape(list, tl) else {
            return;
        };
        // Compared among tasks with a base only: new pairs are placed by
        // their insert or import, not read as their neighbours' moves.
        let raw: BTreeMap<String, (Option<String>, Option<String>)> = sh
            .key
            .iter()
            .filter_map(|(id, k)| Some((id.clone(), self.st.proj.get(k)?.base.clone()?)))
            .collect();
        let all_based = places(&sh.groups, &|id| raw.contains_key(id));
        // A previous sibling that has left (finished, deleted, moved away on
        // either side) is no move of the task after it (agy review #2): its
        // base reads through the one that left to that one's own base; when
        // that cannot be read, the same parent counts as unmoved here.
        let bases: BTreeMap<String, (Option<String>, Option<String>)> = raw
            .iter()
            .map(|(id, b)| {
                let mut prev = b.1.clone();
                let mut hops = 0;
                let resolved = loop {
                    match &prev {
                        Some(p) if !raw.contains_key(p) => {
                            let pb = self
                                .st
                                .proj
                                .get(p)
                                .or_else(|| {
                                    self.pairs
                                        .keys_of(p)
                                        .first()
                                        .and_then(|k| self.st.proj.get(k))
                                })
                                .and_then(|x| x.base.clone());
                            match pb {
                                Some(pb) if pb.0 == b.0 && hops < 1000 => prev = pb.1,
                                _ => break false,
                            }
                            hops += 1;
                        }
                        _ => break true,
                    }
                };
                let nb = match (resolved, all_based.get(id)) {
                    (true, _) => (b.0.clone(), prev),
                    (false, Some(here)) if here.0 == b.0 => here.clone(),
                    _ => b.clone(),
                };
                (id.clone(), nb)
            })
            .collect();
        // Tasks this PC moved (or whose move Google refused) are passed over
        // too: their place in Google is about to change, not a move there.
        let ok = |id: &str| bases.get(id).is_some_and(|b| all_based.get(id) == Some(b));
        let (here_b, there_b) = (places(&sh.groups, &ok), places(&sh.tgroups, &ok));
        for id in sh.tgroups.iter().flat_map(|(_, k)| k.iter()) {
            let (Some(base), Some(here), Some(there)) =
                (bases.get(id), here_b.get(id), there_b.get(id))
            else {
                continue;
            };
            if base != here || base == there || here == there {
                continue;
            }
            let place = there.1.clone().map_or(Place::Top, Place::After);
            let res = match self
                .store
                .set_parent(id, there.0.as_deref(), &place, self.o.now)
            {
                Err(WriteError::NotFound(_)) => {
                    self.store
                        .set_parent(id, there.0.as_deref(), &Place::Top, self.o.now)
                }
                r => r,
            };
            match res {
                Ok(()) => {
                    self.r.placed_here += 1;
                    self.r.received += 1;
                    self.r.changed_here = true;
                }
                Err(e) => self.local_err("placing a task as in Google Tasks", &e),
            }
        }
    }

    /// The Google subtasks to lift to the top level before their parent
    /// goes under another task.
    fn evacuations(&self, sh: &Shape, moves: &[(String, Spot)], tl: &str) -> Vec<(String, Spot)> {
        // Google refuses a task with subtasks as a subtask (agy review #3):
        // the Google subtasks of a task about to go under a parent go to
        // the top level, right after it, first (open ones then have their
        // own move below; finished ones stay there).
        let mut evacuate: Vec<(String, Spot)> = Vec::new();
        for (k, at) in moves {
            if at.parent.is_none() {
                continue;
            }
            let gk = sh.g[k].clone();
            // As last read: this run's listing, else the places kept.
            let mut under: BTreeSet<(String, String)> = self
                .seen
                .values()
                .filter(|(l, x)| l == tl && !x.deleted && x.parent.as_deref() == Some(gk.as_str()))
                .map(|(_, x)| (x.position.clone(), x.id.clone()))
                .collect();
            under.extend(
                sh.gparent
                    .iter()
                    .filter(|(id, gp)| {
                        gp.as_deref() == Some(gk.as_str()) && !self.seen.contains_key(&sh.g[*id])
                    })
                    .map(|(id, _)| sh.gkey[id].clone()),
            );
            // Finished ones an incremental listing left out (agy 2차 #4).
            let known: BTreeSet<String> = under.iter().map(|(_, g)| g.clone()).collect();
            under.extend(
                self.st
                    .proj
                    .values()
                    .filter(|p| {
                        p.l == tl
                            && !p.gone
                            && p.gp.as_deref() == Some(gk.as_str())
                            && !self.seen.contains_key(&p.g)
                            && !known.contains(&p.g)
                    })
                    .map(|p| (p.pos.clone(), p.g.clone())),
            );
            for (_, c) in under.into_iter().rev() {
                evacuate.push((
                    c,
                    Spot {
                        parent: None,
                        previous: Some(gk.clone()),
                    },
                ));
            }
        }
        evacuate
    }

    /// Google made to match this PC: per group, the tasks not in a longest
    /// run already in order (or under another parent) are moved, in this
    /// PC's order, each after its previous sibling. Then every task's place
    /// is the new base.
    fn push(&mut self, list: &str, tl: &str) -> Result<(), Stop> {
        let Some(sh) = self.shape(list, tl) else {
            return Ok(());
        };
        let moves = plan_moves(&sh);
        let evacuate = self.evacuations(&sh, &moves, tl);
        if !moves.is_empty() {
            self.st.pushing.insert(tl.to_string());
            self.moved.insert(tl.to_string());
            self.save();
        }
        // A subtask Google would not move (a cleared one, say) keeps its
        // parent where it is: that move would be refused too, so it is not
        // sent and stays this PC's, tried again next time.
        let mut stuck: BTreeSet<String> = BTreeSet::new();
        for (g, at) in evacuate {
            let l = tl.to_string();
            let Some(e) = self.call(true, "ordering in Google Tasks", |a| a.place(&l, &g, &at))?
            else {
                stuck.extend(at.previous.clone());
                continue;
            };
            self.r.sent += 1;
            for p in self.st.proj.values_mut().filter(|p| p.g == g) {
                p.gp.clone_from(&e.parent);
                p.pos.clone_from(&e.position);
            }
            if let Some((_, x)) = self.seen.get_mut(&g) {
                *x = e;
            }
            self.save();
        }
        let mut refused = BTreeSet::new();
        for (id, at) in moves {
            let (l, g) = (tl.to_string(), sh.g[&id].clone());
            if stuck.contains(&g) {
                refused.insert(id);
                continue;
            }
            let Some(e) = self.call(true, "ordering in Google Tasks", |a| a.place(&l, &g, &at))?
            else {
                // Its base stays: next time it is still this PC's move, never pulled back.
                refused.insert(id);
                continue;
            };
            {
                self.r.sent += 1;
                self.r.placed_there += 1;
                if let Some(p) = self.st.proj.get_mut(&sh.key[&id]) {
                    p.gp.clone_from(&e.parent);
                    p.pos.clone_from(&e.position);
                    if p.etag != e.etag && p.there == there_of(&e) {
                        p.etag.clone_from(&e.etag);
                    }
                }
                if let Some((_, x)) = self.seen.get_mut(&g) {
                    *x = e;
                }
                self.save();
            }
        }
        let mut changed = self.st.pushing.remove(tl);
        for (id, here) in sh.here.iter().filter(|(id, _)| !refused.contains(*id)) {
            let fresh = self
                .seen
                .get(&sh.g[id])
                .map(|(_, x)| (x.parent.clone(), x.position.clone()));
            if let Some(p) = self.st.proj.get_mut(&sh.key[id]) {
                if p.base.as_ref() != Some(here) {
                    p.base = Some(here.clone());
                    changed = true;
                }
                // Google's place as last read (moves above already wrote theirs).
                if let Some((gp, pos)) = fresh
                    && (p.gp != gp || p.pos != pos)
                {
                    (p.gp, p.pos) = (gp, pos);
                    changed = true;
                }
            }
        }
        if changed {
            self.save();
        }
        Ok(())
    }

    fn order(&mut self) -> Result<(), Stop> {
        self.store.reload();
        let lists: Vec<(String, String)> = self
            .mirrored
            .iter()
            .map(|(l, tl)| (l.clone(), tl.clone()))
            .collect();
        for (list, tl) in &lists {
            // A run stopped while sending this list's order: this PC's order wins.
            if !self.st.pushing.contains(tl) {
                self.pull(list, tl);
            }
        }
        self.store.reload();
        for (list, tl) in &lists {
            self.push(list, tl)?;
        }
        Ok(())
    }

    /// Twin Google lists (two PCs made one at once): their items move to
    /// the kept list, and the twin goes when it is empty (§12.2).
    fn retired(&mut self) -> Result<(), Stop> {
        // Items dropped as twins (or left behind by a move) still live in Google: deleted.
        let stale: Vec<(String, String)> = self
            .seen
            .values()
            .filter(|(_, g)| !g.deleted && self.pairs.dropped.contains_key(&g.id))
            .map(|(l, g)| (l.clone(), g.id.clone()))
            .collect();
        for (tl, g) in stale {
            let (l, i) = (tl.clone(), g.clone());
            if self
                .call(true, "deleting a twin in Google Tasks", |a| {
                    a.delete(&l, &i)
                })?
                .is_some()
            {
                self.r.sent += 1;
                self.r.deleted_there += 1;
                if let Some((_, x)) = self.seen.get_mut(&g) {
                    x.deleted = true;
                }
            }
        }
        let twins: Vec<String> = self.live_twins.iter().cloned().collect();
        for tl in twins {
            if !self.full.contains(&tl) {
                continue;
            }
            let items: Vec<GTask> = self
                .seen
                .values()
                .filter(|(l, g)| *l == tl && !g.deleted)
                .map(|(_, g)| g.clone())
                .collect();
            if items.is_empty() {
                if self.g_default.as_deref() == Some(tl.as_str()) {
                    continue; // Google keeps its default list (agy fold #5)
                }
                let l = tl.clone();
                if self
                    .call(true, "removing an empty twin list", |a| {
                        a.delete_tasklist(&l)
                    })?
                    .is_some()
                {
                    self.r.sent += 1;
                }
                continue;
            }
            // Not moved by its pair (none, or an old occurrence of a repeat,
            // agy fold #3): to the kept list of the same Glasslet list, if
            // one can be told; an old occurrence's pair follows.
            let driven: BTreeSet<String> = self
                .pairs
                .tasks
                .iter()
                .filter(|(k, _)| {
                    let id = task_of(k);
                    self.store.get(id).is_some_and(|t| key_of(t) == **k)
                        || self.store.trash.iter().any(|t| t.task.id == id)
                })
                .map(|(_, p)| p.g.clone())
                .collect();
            for g in items.into_iter().filter(|g| !driven.contains(&g.id)) {
                let Some(dest) = self.twin_home(&tl) else {
                    break;
                };
                let (l, i, d) = (tl.clone(), g.id.clone(), dest.clone());
                if let Some(moved) =
                    self.call(true, "moving out of a twin list", |a| a.move_to(&l, &i, &d))?
                {
                    self.r.sent += 1;
                    let keys: Vec<String> = self
                        .pairs
                        .tasks
                        .iter()
                        .filter(|(_, p)| p.g == g.id)
                        .map(|(k, _)| k.clone())
                        .collect();
                    if moved.id != g.id && !keys.is_empty() {
                        self.pairs.drop_item(&g.id, self.o.now);
                    }
                    for k in keys {
                        self.pairs.tasks.insert(
                            k.clone(),
                            Pair {
                                l: dest.clone(),
                                g: moved.id.clone(),
                                m: 0,
                            },
                        );
                        if let Some(pr) = self.st.proj.get_mut(&k) {
                            pr.l.clone_from(&dest);
                            pr.g.clone_from(&moved.id);
                        }
                    }
                    self.save();
                }
            }
        }
        Ok(())
    }

    /// The kept list a twin belongs with: where its paired items point.
    fn twin_home(&self, twin: &str) -> Option<String> {
        // Folded twins may chain (G3 → G2 → G1, agy fold #4).
        let mut at = twin.to_string();
        for _ in 0..16 {
            let Some(to) = self.pairs.twin_to.get(&at) else {
                break;
            };
            if self.mirrored.values().any(|m| m == to) {
                return Some(to.clone());
            }
            at = to.clone();
        }
        let ids: Vec<&str> = self
            .seen
            .values()
            .filter(|(l, _)| l == twin)
            .map(|(_, g)| g.id.as_str())
            .collect();
        self.pairs
            .tasks
            .iter()
            .filter(|(_, p)| ids.contains(&p.g.as_str()))
            .find_map(|(k, _)| {
                self.store.get(task_of(k)).and_then(|_| {
                    let (li, _) = self.store.find(task_of(k))?;
                    self.mirrored.get(&self.store.lists[li].list.id).cloned()
                })
            })
    }
}
