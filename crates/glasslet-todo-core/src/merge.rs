//! Merging two copies of Todo's data (TODO-SYNC-DESIGN §5): this PC and
//! Google Drive, or a file and a sync program's conflict copy. Pure: no
//! files, no network, no clock but the `now` it is given.
//!
//! The unit is the whole data, keyed by task id: a task moves between a
//! list file, its `.done.json`, another list and the trash, so files are
//! never merged one by one. The base (what both sides last agreed on) comes
//! first; clocks decide only when both sides changed the same field.
//! The same inputs give the same bytes on every PC, in either order.
//!
//! Nothing is lost: a value that loses is put aside ([`Merged::aside`]),
//! absence is never a delete (only `gone` tombstones and `purged` records
//! are), and [`merge`] refuses a result that misses a task it was given.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::model::{DoneFile, Gone, History, List, Task, VERSION, ms_of, rest, s};
use crate::order;
use crate::store::{DAY_MS, DEFAULT_LIST, TRASH_DAYS};

/// The trash bundle's document name (Drive; this PC builds the same text).
pub const TRASH_DOC: &str = "todo/trash.json";
/// A trash item missing on one side is not put back once it is this old
/// (it expires on some PC a few days later anyway, §5).
pub const READD_DAYS: i64 = 23;

/// One task in the trash (`trash/<id>.json`, or one row of the bundle).
#[derive(Clone, Debug, PartialEq)]
pub struct TrashEntry {
    pub task: Task,
    /// The list it was in.
    pub list: String,
    pub deleted_at: String,
    pub extra: Map<String, Value>,
}

impl TrashEntry {
    #[must_use]
    pub fn from_json(v: &Value) -> Option<TrashEntry> {
        let o = v.as_object()?;
        let task = Task::from_json(o.get("item")?)?;
        Some(TrashEntry {
            task,
            list: s(o, "list"),
            deleted_at: s(o, "deleted_at"),
            extra: rest(o, &["v", "item", "list", "deleted_at"]),
        })
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut o = self.extra.clone();
        o.insert("item".into(), self.task.to_json());
        o.insert("list".into(), json!(self.list));
        o.insert("deleted_at".into(), json!(self.deleted_at));
        Value::Object(o)
    }

    /// The text of its own trash file (the same form as a delete writes).
    #[must_use]
    pub fn file_text(&self) -> String {
        let mut v = self.to_json();
        if let Some(o) = v.as_object_mut() {
            o.insert("v".into(), json!(VERSION));
        }
        serde_json::to_string_pretty(&v).unwrap_or_default() + "\n"
    }

    #[must_use]
    pub fn deleted_ms(&self) -> i64 {
        ms_of(Some(&self.deleted_at)).unwrap_or(0)
    }
}

/// One list: its file, its `.done.json`, and whether it is in the trash.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ListSet {
    pub list: List,
    pub done: Option<DoneFile>,
    /// In the trash since (ms).
    pub deleted: Option<i64>,
}

impl ListSet {
    /// Items, tombstones and history in a fixed order (what files hold).
    pub fn sort(&mut self) {
        self.list
            .items
            .sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        self.list
            .gone
            .sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.at.cmp(&b.at)));
        if let Some(d) = &mut self.done {
            d.items.sort_by(|a, b| a.id.cmp(&b.id));
            d.history.sort_by(|a, b| a.id.cmp(&b.id));
        }
    }
}

/// All of Todo's data that syncs, as read from one side.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Snapshot {
    pub lists: BTreeMap<String, ListSet>,
    /// By task id.
    pub trash: BTreeMap<String, TrashEntry>,
    /// Deleted for good: task id or `list:<id>` → when (RFC 3339).
    pub purged: BTreeMap<String, String>,
}

// ------------------------------------------------------------ documents

/// One synced document: a list file, a `.done.json`, or the trash bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Doc {
    pub text: String,
    /// A deleted list's documents carry when it was deleted (ms).
    pub deleted: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocName {
    List(String),
    Done(String),
    Trash,
}

#[must_use]
pub fn list_doc(id: &str) -> String {
    format!("todo/lists/{id}.json")
}

#[must_use]
pub fn done_doc(id: &str) -> String {
    format!("todo/lists/{id}.done.json")
}

/// What a document name is; `None` for anything else (ignored, §4).
#[must_use]
pub fn parse_name(name: &str) -> Option<DocName> {
    if name == TRASH_DOC {
        return Some(DocName::Trash);
    }
    let rest = name.strip_prefix("todo/lists/")?;
    let ok = |id: &str| {
        !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
    };
    if let Some(id) = rest.strip_suffix(".done.json") {
        return ok(id).then(|| DocName::Done(id.to_string()));
    }
    let id = rest.strip_suffix(".json")?;
    ok(id).then(|| DocName::List(id.to_string()))
}

/// A task id that can be a file name (§4).
#[must_use]
pub fn valid_task_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 120
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Documents read into a [`Snapshot`]; what could not be read is frozen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decoded {
    pub snap: Snapshot,
    /// Lists whose documents are left alone this time (both sides).
    pub frozen: BTreeSet<String>,
    /// The trash bundle could not be read.
    pub trash_frozen: bool,
    pub problems: Vec<String>,
}

fn list_ok(l: &List) -> Result<(), String> {
    if l.v > VERSION {
        return Err(format!("a newer Glasslet's format (v{})", l.v));
    }
    if let Some(t) = l.items.iter().find(|t| !valid_task_id(&t.id)) {
        return Err(format!("a task id that cannot be a file name: {:?}", t.id));
    }
    Ok(())
}

fn done_ok(d: &DoneFile) -> Result<(), String> {
    if d.v > VERSION {
        return Err(format!("a newer Glasslet's format (v{})", d.v));
    }
    if let Some(t) = d.items.iter().find(|t| !valid_task_id(&t.id)) {
        return Err(format!("a task id that cannot be a file name: {:?}", t.id));
    }
    Ok(())
}

/// The trash bundle `{"v":1,"items":[…],"purged":[{id,at}…]}`.
/// The trash rows by id and the purge records.
pub type TrashParts = (BTreeMap<String, TrashEntry>, BTreeMap<String, String>);

/// Reads a trash file's text.
///
/// # Errors
///
/// A message when the text is not JSON, not an object, of a newer format, or has a trash row that does not read.
pub fn parse_trash(text: &str) -> Result<TrashParts, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let o = v.as_object().ok_or("not an object")?;
    if o.get("v").and_then(Value::as_u64).unwrap_or(VERSION) > VERSION {
        return Err("a newer Glasslet's format".into());
    }
    let mut items = BTreeMap::new();
    for it in o
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let e = TrashEntry::from_json(it).ok_or("a trash row that does not read")?;
        if !valid_task_id(&e.task.id) {
            return Err(format!(
                "a task id that cannot be a file name: {:?}",
                e.task.id
            ));
        }
        items.insert(e.task.id.clone(), e);
    }
    let mut purged = BTreeMap::new();
    for p in o
        .get("purged")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let (Some(id), Some(at)) = (
            p.get("id").and_then(Value::as_str),
            p.get("at").and_then(Value::as_str),
        ) {
            purged.insert(id.to_string(), at.to_string());
        }
    }
    Ok((items, purged))
}

pub fn trash_text(
    items: &BTreeMap<String, TrashEntry>,
    purged: &BTreeMap<String, String>,
) -> String {
    let items: Vec<Value> = items.values().map(TrashEntry::to_json).collect();
    let purged: Vec<Value> = purged
        .iter()
        .map(|(id, at)| json!({"id": id, "at": at}))
        .collect();
    serde_json::to_string(&json!({"v": VERSION, "items": items, "purged": purged}))
        .unwrap_or_default()
        + "\n"
}

/// Reads documents (by name) into a snapshot. A document that does not
/// read (broken JSON, a newer `v`, empty, an id that does not fit) freezes
/// its list; the trash bundle freezes alone.
#[must_use]
pub fn decode(docs: &BTreeMap<String, Doc>) -> Decoded {
    let mut d = Decoded::default();
    let mut dones: BTreeMap<String, DoneFile> = BTreeMap::new();
    for (name, doc) in docs {
        match parse_name(name) {
            Some(DocName::Trash) => match parse_trash(&doc.text) {
                Ok((items, purged)) => {
                    d.snap.trash = items;
                    d.snap.purged = purged;
                }
                Err(e) => {
                    d.trash_frozen = true;
                    d.problems.push(format!("{name}: {e}"));
                }
            },
            Some(DocName::List(id)) => match List::parse(&doc.text).and_then(|l| {
                if l.id == id {
                    list_ok(&l).map(|()| l)
                } else {
                    Err(format!("its list id is {:?}", l.id))
                }
            }) {
                Ok(list) => {
                    d.snap.lists.insert(
                        id,
                        ListSet {
                            list,
                            done: None,
                            deleted: doc.deleted,
                        },
                    );
                }
                Err(e) => {
                    d.problems.push(format!("{name}: {e}"));
                    d.frozen.insert(id);
                }
            },
            Some(DocName::Done(id)) => {
                match DoneFile::parse(&doc.text).and_then(|x| done_ok(&x).map(|()| x)) {
                    Ok(x) => {
                        dones.insert(id, x);
                    }
                    Err(e) => {
                        d.problems.push(format!("{name}: {e}"));
                        d.frozen.insert(id);
                    }
                }
            }
            None => {}
        }
    }
    for (id, x) in dones {
        if let Some(ls) = d.snap.lists.get_mut(&id) {
            ls.done = Some(x);
        } else {
            d.problems
                .push(format!("{}: a done file without its list", done_doc(&id)));
            d.frozen.insert(id);
        }
    }
    for id in &d.frozen {
        d.snap.lists.remove(id);
    }
    d
}

/// The documents of a snapshot (lists sorted as [`ListSet::sort`]).
#[must_use]
pub fn encode(s: &Snapshot) -> BTreeMap<String, Doc> {
    let mut out = BTreeMap::new();
    for (id, ls) in &s.lists {
        let mut ls = ls.clone();
        ls.sort();
        out.insert(
            list_doc(id),
            Doc {
                text: ls.list.to_text(),
                deleted: ls.deleted,
            },
        );
        if let Some(d) = &ls.done {
            out.insert(
                done_doc(id),
                Doc {
                    text: d.to_text(),
                    deleted: ls.deleted,
                },
            );
        }
    }
    out.insert(
        TRASH_DOC.into(),
        Doc {
            text: trash_text(&s.trash, &s.purged),
            deleted: None,
        },
    );
    out
}

/// The text a document stands for, in a fixed order: two texts with the
/// same canonical form hold the same data. `None` when it does not read.
#[must_use]
pub fn canon(name: &str, text: &str) -> Option<String> {
    match parse_name(name)? {
        DocName::Trash => parse_trash(text).ok().map(|(i, p)| trash_text(&i, &p)),
        DocName::List(_) => List::parse(text).ok().map(|l| {
            let mut ls = ListSet {
                list: l,
                ..ListSet::default()
            };
            ls.sort();
            ls.list.to_text()
        }),
        DocName::Done(_) => DoneFile::parse(text).ok().map(|d| {
            let mut ls = ListSet {
                done: Some(d),
                ..ListSet::default()
            };
            ls.sort();
            ls.done.map(|d| d.to_text()).unwrap_or_default()
        }),
    }
}

// ------------------------------------------------------------ merge

/// A value that lost, kept whole (written to `trash/conflicts/`).
#[derive(Clone, Debug, PartialEq)]
pub struct Aside {
    pub id: String,
    /// The list (or trash row's list) the copy was in.
    pub list: String,
    /// The losing copy, as stored.
    pub task: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merged {
    pub result: Snapshot,
    pub aside: Vec<Aside>,
    /// Lists one side deleted that come back (edited on the other side).
    pub restored_lists: Vec<String>,
}

/// What [`merge`] needs besides the data.
#[derive(Clone, Debug, Default)]
pub struct Opts {
    pub now: i64,
    /// Frozen lists (left out of every snapshot): a task that moved to one
    /// is not taken away from where it was.
    pub frozen: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Live {
        list: String,
        in_done: bool,
        task: Task,
    },
    Trash(TrashEntry),
}

impl State {
    fn task(&self) -> &Task {
        match self {
            State::Live { task, .. } => task,
            State::Trash(e) => &e.task,
        }
    }
}

#[derive(Default)]
struct Side {
    tasks: BTreeMap<String, State>,
    gone: BTreeMap<(String, String), Gone>,
    rows: BTreeMap<String, (String, History)>,
}

fn ms(s: &str) -> i64 {
    ms_of(Some(s)).unwrap_or(0)
}

fn json_text(v: &Value) -> String {
    v.to_string()
}

/// A task's stored form without `updated` (a restore only bumps it).
fn same_but_updated(a: &Task, b: &Task) -> bool {
    let mut x = a.clone();
    x.updated.clone_from(&b.updated);
    x == *b
}

/// `t` was edited since `base`: an order key alone is not an edit
/// (`Store::tidy` numbers a list again without bumping `updated`).
fn edited_since(base: &Task, t: &Task) -> bool {
    let mut x = t.clone();
    x.order.clone_from(&base.order);
    x != *base
}

/// Unknown keys of two copies by key: one side changed → that side, both →
/// the larger JSON (the same on every PC).
fn merge_map(
    base: Option<&Map<String, Value>>,
    a: &Map<String, Value>,
    b: &Map<String, Value>,
) -> Map<String, Value> {
    let mut out = Map::new();
    for k in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        let (va, vb) = (a.get(k), b.get(k));
        let vbase = base.map(|m| m.get(k));
        let pick = if va == vb {
            va
        } else if vbase == Some(va) {
            vb
        } else if vbase == Some(vb) || va.map(json_text) >= vb.map(json_text) {
            va
        } else {
            vb
        };
        if let Some(v) = pick {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

fn push_aside(out: &mut Vec<Aside>, list: &str, t: &Task) {
    out.push(Aside {
        id: t.id.clone(),
        list: list.to_string(),
        task: t.to_json(),
    });
}

/// One side's tasks by id. A task in two places (a crash, a half upload)
/// counts once by todo-core's reading rule; the other copy, if different,
/// is put aside.
fn index(s: &Snapshot, aside: &mut Vec<Aside>) -> Side {
    let mut side = Side::default();
    let put = |side: &mut Side, st: State, aside: &mut Vec<Aside>| {
        let id = st.task().id.clone();
        let Some(old) = side.tasks.get(&id) else {
            side.tasks.insert(id, st);
            return;
        };
        let (
            State::Live {
                list: la,
                in_done: da,
                task: ta,
            },
            State::Live {
                list: lb,
                in_done: db,
                task: tb,
            },
        ) = (old, &st)
        else {
            return;
        };
        // As todo-core reads it (`Store::ensure_done`): the done file wins,
        // unless the list copy was undone after (same list) or is not older
        // (another list: moved after); then the newer, then the smaller list id.
        let new_wins = if da != db {
            let (lt, dt) = if *db { (ta, tb) } else { (tb, ta) };
            let list_wins = if la == lb {
                !lt.done && lt.undone_ms().unwrap_or(i64::MIN) > dt.done_ms().unwrap_or(i64::MIN)
            } else {
                lt.updated_ms() >= dt.updated_ms()
            };
            if *db { !list_wins } else { list_wins }
        } else if ta.updated_ms() != tb.updated_ms() {
            tb.updated_ms() > ta.updated_ms()
        } else {
            lb < la
        };
        let (keep, lose) = if new_wins {
            (st.clone(), old.clone())
        } else {
            (old.clone(), st.clone())
        };
        if let State::Live { list, task, .. } = &lose
            && task != keep.task()
        {
            push_aside(aside, list, task);
        }
        side.tasks.insert(id, keep);
    };
    for (lid, ls) in &s.lists {
        for t in &ls.list.items {
            put(
                &mut side,
                State::Live {
                    list: lid.clone(),
                    in_done: false,
                    task: t.clone(),
                },
                aside,
            );
        }
        if let Some(d) = &ls.done {
            for t in &d.items {
                put(
                    &mut side,
                    State::Live {
                        list: lid.clone(),
                        in_done: true,
                        task: t.clone(),
                    },
                    aside,
                );
            }
            for h in &d.history {
                match side.rows.get(&h.id) {
                    Some((_, o)) if ms(&o.done_at) <= ms(&h.done_at) => {}
                    _ => {
                        side.rows.insert(h.id.clone(), (lid.clone(), h.clone()));
                    }
                }
            }
        }
        for g in &ls.list.gone {
            side.gone.insert((lid.clone(), g.id.clone()), g.clone());
        }
    }
    for (id, e) in &s.trash {
        match side.tasks.get(id) {
            // Back in a list on this side: the trash copy goes (kept aside if it differs).
            Some(st) => {
                if !same_but_updated(&e.task, st.task()) {
                    push_aside(aside, &e.list, &e.task);
                }
            }
            None => {
                side.tasks.insert(id.clone(), State::Trash(e.clone()));
            }
        }
    }
    side
}

/// 3-way membership: with a base, dropped when either side dropped it;
/// without, the union.
fn keep3(in_a: bool, in_b: bool, in_base: Option<bool>) -> bool {
    match in_base {
        Some(b) => (in_a && in_b) || (!b && (in_a || in_b)),
        None => in_a || in_b,
    }
}

/// The latest tombstone for `id` on a side: (its list, it).
fn gone_of<'a>(side: &'a Side, id: &str) -> Option<(&'a str, &'a Gone)> {
    side.gone
        .iter()
        .filter(|((_, gid), _)| gid == id)
        .map(|((l, _), g)| (l.as_str(), g))
        .max_by(|a, b| ms(&a.1.at).cmp(&ms(&b.1.at)).then_with(|| b.0.cmp(a.0)))
}

/// When this side moved `id` away from `from` (a `gone{moved}` there).
fn moved_from(side: &Side, from: &str, id: &str) -> Option<i64> {
    side.gone
        .get(&(from.to_string(), id.to_string()))
        .filter(|g| g.why == "moved")
        .map(|g| ms(&g.at))
}

fn moved_at(side: &Side, id: &str) -> Option<i64> {
    side.gone
        .iter()
        .filter(|((_, gid), g)| gid == id && g.why == "moved")
        .map(|(_, g)| ms(&g.at))
        .max()
}

/// What is known of a repeating task's occurrences: the last finished one,
/// and the one a side reopened.
struct OccHint<'a> {
    last: Option<&'a str>,
    reopened: Option<&'a str>,
}

struct Fields {
    task: Task,
    lost_a: bool,
    lost_b: bool,
}

/// Field by field (§5): one side changed → that side; both changed → the
/// newer task's value (equal `updated`: the larger JSON); `done` by the
/// latest instant; a repeat's `due` by its history first.
fn fields(base: Option<&Task>, a: &Task, b: &Task, hint: &OccHint) -> Fields {
    const SKIP: [&str; 5] = ["id", "updated", "done", "done_at", "undone_at"];
    if a == b {
        return Fields {
            task: a.clone(),
            lost_a: false,
            lost_b: false,
        };
    }
    let obj = |t: &Task| match t.to_json() {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    let (aj, bj) = (obj(a), obj(b));
    let basej = base.map(obj);
    let (au, bu) = (a.updated_ms(), b.updated_ms());
    let a_newer = |va: Option<&Value>, vb: Option<&Value>| {
        if au == bu {
            va.map(json_text).unwrap_or_default() >= vb.map(json_text).unwrap_or_default()
        } else {
            au > bu
        }
    };
    let recurring = a.recurring() || b.recurring();
    let mut out = Map::new();
    let (mut lost_a, mut lost_b) = (false, false);
    let keys: BTreeSet<&String> = aj
        .keys()
        .chain(bj.keys())
        .filter(|k| !SKIP.contains(&k.as_str()))
        .collect();
    for k in keys {
        let (va, vb) = (aj.get(k), bj.get(k));
        let vbase = basej.as_ref().map(|m| m.get(k));
        let pick = if va == vb {
            va
        } else if vbase == Some(va) {
            vb
        } else if vbase == Some(vb) {
            va
        } else {
            // An occurrence undone after it was finished: its due wins.
            let undone = |v: Option<&Value>| {
                hint.reopened.is_some() && v.and_then(Value::as_str) == hint.reopened
            };
            let rule = if k == "due" && recurring && undone(va) != undone(vb) {
                Some(undone(va))
            } else if k == "due" && recurring {
                due_rule(va, vb, hint.last)
            } else {
                None
            };
            if rule.unwrap_or_else(|| a_newer(va, vb)) {
                lost_b = true;
                va
            } else {
                lost_a = true;
                vb
            }
        };
        if let Some(v) = pick {
            out.insert(k.clone(), v.clone());
        }
    }
    let (pick, done_winner) = pick_done(a, b, &aj, &bj, basej.as_ref());
    match done_winner {
        Some(true) => lost_b = true,
        Some(false) => lost_a = true,
        None => {}
    }
    for (k, v) in ["done", "done_at", "undone_at"].iter().zip(pick) {
        if let Some(v) = v {
            out.insert((*k).into(), v);
        }
    }
    // A reminder or a repeat needs a due (`Store::edit` refuses one without):
    // one side cleared the due while the other set a reminder or a repeat →
    // the due stays, the clearing side's copy is kept aside.
    let (cleared_a, cleared_b) = keep_due(&mut out, &aj, &bj, &a_newer);
    lost_a |= cleared_a;
    lost_b |= cleared_b;
    out.insert("id".into(), json!(a.id));
    let updated = if au != bu {
        if au > bu { &a.updated } else { &b.updated }
    } else if a.updated >= b.updated {
        &a.updated
    } else {
        &b.updated
    };
    out.insert("updated".into(), json!(updated));
    let task = Task::from_json(&Value::Object(out)).unwrap_or_else(|| a.clone());
    Fields {
        task,
        lost_a,
        lost_b,
    }
}

/// `done`, `done_at` and `undone_at` as one unit: the side that changed
/// them, else the latest instant. `Some(true)` when `a` won a real conflict.
fn pick_done(
    a: &Task,
    b: &Task,
    aj: &Map<String, Value>,
    bj: &Map<String, Value>,
    basej: Option<&Map<String, Value>>,
) -> ([Option<Value>; 3], Option<bool>) {
    let tri = |m: &Map<String, Value>| {
        [
            m.get("done").cloned(),
            m.get("done_at").cloned(),
            m.get("undone_at").cloned(),
        ]
    };
    let (ta, tb) = (tri(aj), tri(bj));
    let tbase = basej.map(tri);
    if ta == tb {
        return (ta, None);
    }
    if tbase.as_ref() == Some(&ta) {
        return (tb, None);
    }
    if tbase.as_ref() == Some(&tb) {
        return (ta, None);
    }
    let inst = |t: &Task| {
        t.done_ms()
            .unwrap_or(i64::MIN)
            .max(t.undone_ms().unwrap_or(i64::MIN))
    };
    let (ja, jb) = (json!(ta).to_string(), json!(tb).to_string());
    // Done and undone in the same second (1 s stamps): the undo is later.
    let undone_last = |t: &Task| !t.done && t.undone_ms().is_some_and(|u| u == inst(t));
    let a_wins = if inst(a) != inst(b) {
        inst(a) > inst(b)
    } else if undone_last(a) != undone_last(b) {
        undone_last(a)
    } else {
        ja >= jb
    };
    if a_wins {
        (ta, Some(true))
    } else {
        (tb, Some(false))
    }
}

/// A reminder or a repeat needs a due (`Store::edit` refuses one without):
/// one side cleared the due while the other set a reminder or a repeat →
/// the due stays, the clearing side's copy is kept aside. Returns which
/// sides lost something.
fn keep_due(
    out: &mut Map<String, Value>,
    aj: &Map<String, Value>,
    bj: &Map<String, Value>,
    a_newer: &dyn Fn(Option<&Value>, Option<&Value>) -> bool,
) -> (bool, bool) {
    let (mut lost_a, mut lost_b) = (false, false);
    let set = |m: &Map<String, Value>, k: &str| m.get(k).is_some_and(|v| !v.is_null());
    if !set(out, "due") && (set(out, "remind") || set(out, "repeat")) {
        let from_a = match (set(aj, "due"), set(bj, "due")) {
            (true, true) => Some(a_newer(aj.get("due"), bj.get("due"))),
            (true, false) => Some(true),
            (false, true) => Some(false),
            (false, false) => None,
        };
        match from_a {
            Some(true) => {
                out.insert("due".into(), aj["due"].clone());
                lost_b = true;
            }
            Some(false) => {
                out.insert("due".into(), bj["due"].clone());
                lost_a = true;
            }
            None => {
                for k in ["remind", "repeat"] {
                    if set(out, k) {
                        out.remove(k);
                        lost_a = true;
                        lost_b = true;
                    }
                }
            }
        }
    }
    (lost_a, lost_b)
}

/// A repeat's `due` when both changed it: the one later than every
/// finished occurrence wins; both later → the later one. `Some(true)`: a.
fn due_rule<'v>(
    va: Option<&'v Value>,
    vb: Option<&'v Value>,
    last_occ: Option<&str>,
) -> Option<bool> {
    let later = |v: Option<&'v Value>| {
        v.and_then(Value::as_str)
            .filter(|d| last_occ.is_none_or(|o| *d > o))
    };
    match (later(va), later(vb)) {
        (Some(_), None) => Some(true),
        (None, Some(_)) => Some(false),
        (Some(x), Some(y)) => Some(x >= y),
        (None, None) => None,
    }
}

/// Both sides' list meta (name, tint, order, unknown keys) by key.
fn list_meta(base: Option<&List>, a: &List, b: &List) -> List {
    let meta = |l: &List| {
        let mut m = l.extra.clone();
        m.insert("name".into(), json!(l.name));
        m.insert("tint".into(), json!(l.tint));
        m.insert("order".into(), json!(l.order));
        m
    };
    let (am, bm) = (meta(a), meta(b));
    let basem = base.map(meta);
    let (au, bu) = (ms(&a.updated), ms(&b.updated));
    let mut out = Map::new();
    let keys: BTreeSet<&String> = am.keys().chain(bm.keys()).collect();
    for k in keys {
        let (va, vb) = (am.get(k), bm.get(k));
        let vbase = basem.as_ref().map(|m| m.get(k));
        let pick = if va == vb {
            va
        } else if vbase == Some(va) {
            vb
        } else if vbase == Some(vb) {
            va
        } else if au != bu {
            if au > bu { va } else { vb }
        } else if va.map(json_text) >= vb.map(json_text) {
            va
        } else {
            vb
        };
        if let Some(v) = pick {
            out.insert(k.clone(), v.clone());
        }
    }
    let mut take = |k: &str| {
        out.remove(k)
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    };
    let (name, tint, order) = (take("name"), take("tint"), take("order"));
    let updated = match au.cmp(&bu) {
        std::cmp::Ordering::Equal => a.updated.clone().max(b.updated.clone()),
        std::cmp::Ordering::Greater => a.updated.clone(),
        std::cmp::Ordering::Less => b.updated.clone(),
    };
    List {
        v: VERSION,
        id: a.id.clone(),
        name,
        tint,
        order,
        updated,
        items: Vec::new(),
        gone: Vec::new(),
        extra: out,
    }
}

/// A list's data without its tasks' places elsewhere: what "changed since
/// the base" compares.
fn list_changed(x: &ListSet, base: &ListSet) -> bool {
    // Order keys are not edits (`Store::tidy` numbers again without `updated`).
    let norm = |l: &ListSet| {
        let mut l = l.clone();
        l.deleted = None;
        l.list.order.clear();
        l.list.items.iter_mut().for_each(|t| t.order.clear());
        l.sort();
        if l.done
            .as_ref()
            .is_some_and(|d| d.items.is_empty() && d.history.is_empty() && d.extra.is_empty())
        {
            l.done = None;
        }
        l
    };
    norm(x) != norm(base)
}

/// The state of one merge, filled by its phases in order.
struct Merging<'a> {
    base: Option<&'a Snapshot>,
    here: &'a Snapshot,
    there: &'a Snapshot,
    o: &'a Opts,
    now: i64,
    mine: Side,
    theirs: Side,
    base_side: Option<Side>,
    aside: Vec<Aside>,
    purged: BTreeMap<String, String>,
    drop_purge: BTreeSet<String>,
    purged_away: BTreeSet<String>,
    rows: BTreeMap<String, (String, History)>,
    row_new: BTreeSet<String>,
    reopened: BTreeMap<String, String>,
    ids: BTreeSet<String>,
    out: BTreeMap<String, State>,
    gone_lost: BTreeSet<String>,
    gones: BTreeMap<(String, String), Gone>,
    result: Snapshot,
    restored: Vec<String>,
    expired: BTreeSet<String>,
}

/// Edited after `d` on the live side: the list stays.
fn edited_after(live: &ListSet, d: i64) -> bool {
    let late = |u: &str| ms(u) > d;
    late(&live.list.updated)
        || live.list.items.iter().any(|t| late(&t.updated))
        || live
            .done
            .iter()
            .flat_map(|x| x.items.iter())
            .any(|t| late(&t.updated))
}

/// A list's done file: only what it carries besides items and history
/// (merged), the rows and items come from elsewhere.
fn merged_done(
    la: Option<&ListSet>,
    lb: Option<&ListSet>,
    lbase: Option<&ListSet>,
) -> Option<DoneFile> {
    let done_extra = |x: Option<&ListSet>| x.and_then(|x| x.done.as_ref()).map(|d| d.extra.clone());
    match (done_extra(la), done_extra(lb)) {
        (None, None) => None,
        (Some(x), Some(y)) => {
            let bx = lbase.and_then(|b| b.done.as_ref()).map(|d| &d.extra);
            Some(DoneFile {
                v: VERSION,
                items: Vec::new(),
                history: Vec::new(),
                extra: merge_map(bx, &x, &y),
            })
        }
        (x, y) => Some(DoneFile {
            v: VERSION,
            items: Vec::new(),
            history: Vec::new(),
            extra: x.or(y).unwrap_or_default(),
        }),
    }
}

impl Merging<'_> {
    /// Purge records: the union, the later time, 30 days.
    fn purge_records(&mut self) {
        let now = self.now;
        let here = self.here;
        let there = self.there;
        for (id, at) in here.purged.iter().chain(there.purged.iter()) {
            if ms(at) < now - TRASH_DAYS * DAY_MS {
                continue;
            }
            match self.purged.get(id) {
                Some(old) if ms(old) >= ms(at) && (ms(old) != ms(at) || old >= at) => {}
                _ => {
                    self.purged.insert(id.clone(), at.clone());
                }
            }
        }
    }

    /// History rows: a 3-way set (a reopened occurrence stays reopened).
    fn history_rows(&mut self) {
        let mine = &self.mine;
        let theirs = &self.theirs;
        let base_side = &self.base_side;
        for rid in mine
            .rows
            .keys()
            .chain(theirs.rows.keys())
            .collect::<BTreeSet<_>>()
        {
            let (ra, rb) = (mine.rows.get(rid), theirs.rows.get(rid));
            let in_base = base_side
                .as_ref()
                .map(|base_side| base_side.rows.contains_key(rid));
            if !keep3(ra.is_some(), rb.is_some(), in_base) {
                continue;
            }
            let pick = match (ra, rb) {
                (Some(x), Some(y)) => {
                    let (dx, dy) = (ms(&x.1.done_at), ms(&y.1.done_at));
                    if dx != dy {
                        if dx < dy { x } else { y }
                    } else if json_text(&x.1.to_json()) >= json_text(&y.1.to_json()) {
                        x
                    } else {
                        y
                    }
                }
                (Some(x), None) | (None, Some(x)) => {
                    if in_base != Some(true) {
                        self.row_new.insert(rid.clone());
                    }
                    x
                }
                (None, None) => continue,
            };
            // Both sides have it in different lists: the smaller list id.
            let list = match (ra, rb) {
                (Some(x), Some(y)) => x.0.clone().min(y.0.clone()),
                _ => pick.0.clone(),
            };
            self.rows.insert(rid.clone(), (list, pick.1.clone()));
        }
        // A row only one side has (no base for it) whose occurrence the other
        // side undid after it was finished: the undo is later, the row goes and
        // that side's due wins.
        for rid in self.row_new.clone() {
            let Some((_, r)) = self.rows.get(&rid) else {
                continue;
            };
            let (tid, occ) = glasslet_shell::id::split(&r.id);
            let Some(occ) = occ else { continue };
            let other = if mine.rows.contains_key(&rid) {
                &theirs
            } else {
                &mine
            };
            if let Some(State::Live { task, .. }) = other.tasks.get(tid)
                && !task.done
                && task.due.map(|d| d.text()).as_deref() == Some(occ)
                && task.undone_ms().is_some_and(|u| u > ms(&r.done_at))
            {
                self.reopened.insert(tid.to_string(), occ.to_string());
                self.rows.remove(&rid);
                self.row_new.remove(&rid);
            }
        }
    }

    /// Tasks: one state each, from both sides and the base.
    fn tasks(&mut self) {
        let mine = &self.mine;
        let theirs = &self.theirs;
        let base_side = &self.base_side;
        let now = self.now;
        let o = self.o;
        // Tasks.
        self.ids = mine
            .tasks
            .keys()
            .chain(theirs.tasks.keys())
            .cloned()
            .collect();
        for id in &self.ids {
            let mut sh = mine.tasks.get(id);
            let mut st = theirs.tasks.get(id);
            let sb = base_side
                .as_ref()
                .and_then(|base_side| base_side.tasks.get(id));
            if let Some(at) = self.purged.get(id) {
                let at = ms(at);
                let survives = |s: Option<&State>| match s {
                    Some(State::Live { task, .. }) => {
                        sb.is_some_and(|base_side| edited_since(base_side.task(), task))
                            || task.updated_ms() > at
                    }
                    Some(State::Trash(e)) => e.deleted_ms() > at,
                    None => false,
                };
                let (kh, kt) = (survives(sh), survives(st));
                if !kh && !kt {
                    self.purged_away.insert(id.clone());
                    continue;
                }
                self.drop_purge.insert(id.clone());
                if !kh {
                    sh = None;
                }
                if !kt {
                    st = None;
                }
            }
            let last = self.last_occ(id);
            let hint = OccHint {
                last: last.as_deref(),
                reopened: self.reopened.get(id).map(String::as_str),
            };
            let decided = match (sh, st) {
                (None, None) => continue,
                (Some(first @ State::Live { .. }), Some(second @ State::Live { .. })) => {
                    live_live(first, second, sb, mine, theirs, &hint, &mut self.aside)
                }
                (Some(State::Trash(first)), Some(State::Trash(second))) => {
                    if first == second {
                        State::Trash(first.clone())
                    } else {
                        let x_wins = if first.deleted_ms() == second.deleted_ms() {
                            json_text(&first.to_json()) >= json_text(&second.to_json())
                        } else {
                            first.deleted_ms() > second.deleted_ms()
                        };
                        let (winner, loser) = if x_wins {
                            (first, second)
                        } else {
                            (second, first)
                        };
                        if winner.task != loser.task {
                            push_aside(&mut self.aside, &loser.list, &loser.task);
                        }
                        State::Trash(winner.clone())
                    }
                }
                (Some(loser @ State::Live { .. }), Some(State::Trash(first)))
                | (Some(State::Trash(first)), Some(loser @ State::Live { .. })) => {
                    live_trash(loser, first, sb, &mut self.aside)
                }
                (Some(loser @ State::Live { .. }), None) => live_none(loser, theirs, sb, &o.frozen),
                (None, Some(loser @ State::Live { .. })) => live_none(loser, mine, sb, &o.frozen),
                (Some(State::Trash(first)), None) | (None, Some(State::Trash(first))) => {
                    if sb.is_some() && first.deleted_ms() < now - READD_DAYS * DAY_MS {
                        self.gone_lost.insert(id.clone());
                        continue;
                    }
                    State::Trash(first.clone())
                }
            };
            self.out.insert(id.clone(), decided);
        }
    }

    /// Tombstones: a 3-way set per (list, task).
    fn tombstones(&mut self) {
        let mine = &self.mine;
        let theirs = &self.theirs;
        let base_side = &self.base_side;
        for key in mine
            .gone
            .keys()
            .chain(theirs.gone.keys())
            .collect::<BTreeSet<_>>()
        {
            let (ga, gb) = (mine.gone.get(key), theirs.gone.get(key));
            let in_base = base_side
                .as_ref()
                .map(|base_side| base_side.gone.contains_key(key));
            if !keep3(ga.is_some(), gb.is_some(), in_base) {
                continue;
            }
            let g = match (ga, gb) {
                (Some(x), Some(y)) => {
                    if ms(&x.at) != ms(&y.at) {
                        if ms(&x.at) > ms(&y.at) { x } else { y }
                    } else if json_text(&x.to_json()) >= json_text(&y.to_json()) {
                        x
                    } else {
                        y
                    }
                }
                (Some(x), None) | (None, Some(x)) => x,
                (None, None) => continue,
            };
            // A live task keeps no tombstone in its own list, nor a "deleted" one.
            if let Some(State::Live { list, .. }) = self.out.get(&key.1)
                && (list == &key.0 || g.why == "deleted")
            {
                continue;
            }
            self.gones.insert(key.clone(), g.clone());
        }
    }

    /// Drops the rows of occurrences open again.
    fn reopened_rows(&mut self) {
        self.rows.retain(|rid, (_, r)| {
            if !self.row_new.contains(rid) {
                return true;
            }
            let (tid, occ) = glasslet_shell::id::split(&r.id);
            match self.out.get(tid) {
                Some(State::Live { task, .. }) if !task.done => {
                    !(occ.is_some()
                        && task.due.map(|d| d.text()).as_deref() == occ
                        && task.undone_ms().is_some_and(|u| u > ms(&r.done_at)))
                }
                _ => true,
            }
        });
    }

    /// Lists: their own records and files.
    fn lists(&mut self) {
        let base = self.base;
        let h = &self.mine;
        let t = &self.theirs;
        let now = self.now;
        let here = self.here;
        let there = self.there;
        let list_ids: BTreeSet<String> = here
            .lists
            .keys()
            .chain(there.lists.keys())
            .cloned()
            .collect();
        for lid in &list_ids {
            let (la, lb) = (here.lists.get(lid), there.lists.get(lid));
            let lbase = base.and_then(|b| b.lists.get(lid));
            let meta = match (la, lb) {
                (Some(x), Some(y)) => list_meta(lbase.map(|b| &b.list), &x.list, &y.list),
                (Some(x), None) | (None, Some(x)) => {
                    let mut l = x.list.clone();
                    l.items.clear();
                    l.gone.clear();
                    l.v = VERSION;
                    l
                }
                (None, None) => continue,
            };
            let purged_at = self.purged.get(&format!("list:{lid}")).map(|at| ms(at));
            let deleted = if lid == DEFAULT_LIST {
                None
            } else {
                match (la.map(|x| x.deleted), lb.map(|x| x.deleted)) {
                    (Some(Some(x)), Some(Some(y))) => Some(x.max(y)),
                    (Some(Some(x)), None) | (None, Some(Some(x))) => {
                        // A deleted list one side no longer has, long in the trash:
                        // expired there (`tidy`), not put back (as trash items, §5).
                        // (Not when the side without it has one of its tasks live.)
                        let lacking = if la.is_none() { &h } else { &t };
                        let side_had = self.out.iter().any(|(id, s)| {
                            matches!(s, State::Live { list, .. } if list == lid)
                                && matches!(lacking.tasks.get(id), Some(State::Live { .. }))
                        });
                        if !side_had
                            && ((lbase.is_some() && x < now - READD_DAYS * DAY_MS)
                                || x < now - TRASH_DAYS * DAY_MS)
                        {
                            self.expired.insert(lid.clone());
                            continue;
                        }
                        Some(x)
                    }
                    (Some(None), None) | (None, Some(None)) => {
                        // Deleted and emptied out of the trash on the other side
                        // (a purge record): gone, unless edited since.
                        let live = la.or(lb).unwrap_or_else(|| unreachable!());
                        match purged_at {
                            Some(at) => {
                                let edited = match lbase {
                                    Some(bs) => bs.deleted.is_some() || list_changed(live, bs),
                                    None => edited_after(live, at),
                                };
                                if edited { None } else { Some(at) }
                            }
                            None => None,
                        }
                    }
                    (Some(None), Some(None)) | (None, None) => None,
                    (Some(Some(d)), Some(None)) | (Some(None), Some(Some(d))) => {
                        let live = if la.is_some_and(|x| x.deleted.is_none()) {
                            la
                        } else {
                            lb
                        };
                        let live = live.unwrap_or_else(|| unreachable!());
                        let edited = match lbase {
                            Some(bs) if bs.deleted.is_some() => true,
                            Some(bs) => list_changed(live, bs),
                            None => edited_after(live, d),
                        };
                        if edited {
                            self.restored.push(lid.clone());
                            None
                        } else {
                            Some(d)
                        }
                    }
                }
            };
            let done = merged_done(la, lb, lbase);
            self.result.lists.insert(
                lid.clone(),
                ListSet {
                    list: meta,
                    done,
                    deleted,
                },
            );
        }
    }

    /// An expired list goes with its tasks.
    fn expired_lists(&mut self) {
        for lid in &self.expired {
            for (id, st) in &self.out {
                if matches!(st, State::Live { list, .. } if list == lid) {
                    self.gone_lost.insert(id.clone());
                }
            }
            self.out
                .retain(|_, st| !matches!(st, State::Live { list, .. } if list == lid));
            self.rows
                .retain(|_, (l, r)| l != lid || self.out.contains_key(r.split().0));
        }
    }

    /// A purged list goes with its tasks.
    fn purged_lists(&mut self) {
        let h = &self.mine;
        let t = &self.theirs;
        let b = &self.base_side;
        let here = self.here;
        let there = self.there;
        // the purging side has live in another list goes there; one changed on
        // the live side since the purging side's copy is kept aside, never
        // dropped silently.
        for (key, at) in &self.purged {
            let Some(lid) = key.strip_prefix("list:") else {
                continue;
            };
            match self.result.lists.get(lid) {
                Some(ls) if ls.deleted.is_some_and(|d| d <= ms(at)) => {
                    let live_h = here.lists.get(lid).is_some_and(|l| l.deleted.is_none());
                    let live_t = there.lists.get(lid).is_some_and(|l| l.deleted.is_none());
                    let purging = match (live_h, live_t) {
                        (true, false) => Some(&t),
                        (false, true) => Some(&h),
                        _ => None,
                    };
                    self.result.lists.remove(lid);
                    let mut moved_back = Vec::new();
                    for (id, st) in &self.out {
                        let State::Live { list, task, .. } = st else {
                            continue;
                        };
                        if list != lid {
                            continue;
                        }
                        if let Some(p) = purging {
                            match p.tasks.get(id) {
                                Some(
                                    o @ State::Live {
                                        list: ol, task: ot, ..
                                    },
                                ) if ol != lid
                                    && self
                                        .result
                                        .lists
                                        .get(ol)
                                        .is_some_and(|l| l.deleted.is_none())
                                    && !self.purged.contains_key(&format!("list:{ol}")) =>
                                {
                                    if edited_since(ot, task) {
                                        push_aside(&mut self.aside, lid, task);
                                    }
                                    moved_back.push((id.clone(), o.clone()));
                                    continue;
                                }
                                other => {
                                    let same = other.is_some_and(|o| !edited_since(o.task(), task))
                                        || b.as_ref()
                                            .and_then(|b| b.tasks.get(id))
                                            .is_some_and(|o| !edited_since(o.task(), task));
                                    if !same {
                                        push_aside(&mut self.aside, lid, task);
                                    }
                                }
                            }
                        }
                        self.purged_away.insert(id.clone());
                    }
                    self.out
                        .retain(|_, st| !matches!(st, State::Live { list, .. } if list == lid));
                    self.out.extend(moved_back);
                }
                Some(ls) if ls.deleted.is_none() => {
                    self.drop_purge.insert(key.clone());
                }
                _ => {}
            }
        }
    }

    /// Puts tasks, tombstones and rows in their lists.
    fn place_tasks(&mut self) -> Result<(), String> {
        for (id, st) in &self.out {
            match st {
                State::Live {
                    list,
                    in_done,
                    task,
                } => {
                    let Some(ls) = self.result.lists.get_mut(list) else {
                        return Err(format!("{id}: its list {list} is missing"));
                    };
                    if *in_done && task.done {
                        ls.done
                            .get_or_insert_with(|| DoneFile {
                                v: VERSION,
                                ..DoneFile::default()
                            })
                            .items
                            .push(task.clone());
                    } else {
                        ls.list.items.push(task.clone());
                    }
                }
                State::Trash(e) => {
                    self.result.trash.insert(id.clone(), e.clone());
                }
            }
        }
        for ((lid, tid), g) in std::mem::take(&mut self.gones) {
            // (Checked again: a purged list may have sent a task back.)
            if let Some(State::Live { list, .. }) = self.out.get(&tid)
                && (list == &lid || g.why == "deleted")
            {
                continue;
            }
            if let Some(ls) = self.result.lists.get_mut(&lid) {
                ls.list.gone.push(g);
            }
        }
        for (_, (list, r)) in std::mem::take(&mut self.rows) {
            let tid = r.split().0.to_string();
            let lid = match self.out.get(&tid) {
                Some(State::Live { list, .. }) => list.clone(),
                _ => list,
            };
            let lid = if self.result.lists.contains_key(&lid) {
                lid
            } else {
                list_fallback(&self.result, &lid)
            };
            if let Some(ls) = self.result.lists.get_mut(&lid) {
                ls.done
                    .get_or_insert_with(|| DoneFile {
                        v: VERSION,
                        ..DoneFile::default()
                    })
                    .history
                    .push(r);
            }
        }
        for (id, at) in std::mem::take(&mut self.purged) {
            if !self.drop_purge.contains(&id) {
                self.result.purged.insert(id, at);
            }
        }
        for ls in self.result.lists.values_mut() {
            ls.sort();
            renumber(&mut ls.list);
        }
        Ok(())
    }

    /// Checks (a bug guard): every task given is somewhere.
    fn check(&mut self) -> Result<(), String> {
        let mut aside_ids: BTreeSet<&str> = BTreeSet::new();
        for a in &self.aside {
            aside_ids.insert(&a.id);
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for ls in self.result.lists.values() {
            for t in ls
                .list
                .items
                .iter()
                .chain(ls.done.iter().flat_map(|d| d.items.iter()))
            {
                if !seen.insert(&t.id) {
                    return Err(format!("{} is in two places", t.id));
                }
                if !t.done
                    && ls
                        .done
                        .as_ref()
                        .is_some_and(|d| d.items.iter().any(|x| x.id == t.id))
                {
                    return Err(format!("{} is open in a done file", t.id));
                }
            }
        }
        for id in self.result.trash.keys() {
            if !seen.insert(id) {
                return Err(format!("{id} is in a list and in the trash"));
            }
        }
        for id in &self.ids {
            if !seen.contains(id.as_str())
                && !self.purged_away.contains(id)
                && !self.gone_lost.contains(id)
                && !aside_ids.contains(id.as_str())
            {
                return Err(format!("{id} would be lost"));
            }
        }
        Ok(())
    }

    /// The last occurrence of task `id` with a history row.
    fn last_occ(&self, id: &str) -> Option<String> {
        self.rows
            .values()
            .filter_map(|(_, r)| {
                r.split()
                    .0
                    .eq(id)
                    .then(|| glasslet_shell::id::split(&r.id).1.map(str::to_string))
                    .flatten()
            })
            .max()
    }
}

/// Merges `here` and `there` (§5). `base`: what both sides last agreed on
/// (`None`: a first sync, or a conflict copy). Fails (and nothing should be
/// written) when the result would miss a task one side had.
///
/// # Errors
///
/// A message when the merge would lose a task, put one in two places, or open one in a done file, or a list is missing.
pub fn merge(
    base: Option<&Snapshot>,
    here: &Snapshot,
    there: &Snapshot,
    o: &Opts,
) -> Result<Merged, String> {
    let mut aside = Vec::new();
    let mine = index(here, &mut aside);
    let theirs = index(there, &mut aside);
    let mut scratch = Vec::new();
    let base_side = base.map(|base_side| index(base_side, &mut scratch));
    let mut merging = Merging {
        base,
        here,
        there,
        o,
        now: o.now,
        mine,
        theirs,
        base_side,
        aside,
        purged: BTreeMap::new(),
        drop_purge: BTreeSet::new(),
        purged_away: BTreeSet::new(),
        rows: BTreeMap::new(),
        row_new: BTreeSet::new(),
        reopened: BTreeMap::new(),
        ids: BTreeSet::new(),
        out: BTreeMap::new(),
        gone_lost: BTreeSet::new(),
        gones: BTreeMap::new(),
        result: Snapshot::default(),
        restored: Vec::new(),
        expired: BTreeSet::new(),
    };
    merging.purge_records();
    merging.history_rows();
    merging.tasks();
    merging.tombstones();
    merging.reopened_rows();
    merging.lists();
    merging.expired_lists();
    merging.purged_lists();
    merging.place_tasks()?;
    merging.check()?;
    merging.aside.sort_by(|a, base_side| {
        a.id.cmp(&base_side.id)
            .then_with(|| json_text(&a.task).cmp(&json_text(&base_side.task)))
    });
    merging.aside.dedup();
    merging.restored.sort();
    Ok(Merged {
        result: merging.result,
        aside: merging.aside,
        restored_lists: merging.restored,
    })
}

fn list_fallback(result: &Snapshot, _want: &str) -> String {
    if result.lists.contains_key(DEFAULT_LIST) {
        DEFAULT_LIST.to_string()
    } else {
        result.lists.keys().next().cloned().unwrap_or_default()
    }
}

/// Two tasks with the same order key: the later ones (by id) get keys
/// between it and the next key, the rest stays.
fn renumber(l: &mut List) {
    let n = l.items.len();
    let mut i = 0;
    while i < n {
        let mut j = i + 1;
        while j < n && l.items[j].order == l.items[i].order {
            j += 1;
        }
        if j > i + 1 && order::valid(&l.items[i].order) {
            let hi = l
                .items
                .get(j)
                .map(|t| t.order.clone())
                .filter(|k| order::valid(k));
            let mut lo = l.items[i].order.clone();
            for t in &mut l.items[i + 1..j] {
                let key = order::between(Some(&lo), hi.as_deref());
                t.order.clone_from(&key);
                lo = key;
            }
        }
        i = j;
    }
}

fn live_parts(s: &State) -> (&str, bool, &Task) {
    match s {
        State::Live {
            list,
            in_done,
            task,
        } => (list, *in_done, task),
        State::Trash(e) => (&e.list, false, &e.task),
    }
}

fn base_list(sb: Option<&State>) -> Option<&str> {
    match sb {
        Some(State::Live { list, .. }) => Some(list),
        _ => None,
    }
}

fn live_live(
    first: &State,
    second: &State,
    sb: Option<&State>,
    mine: &Side,
    theirs: &Side,
    hint: &OccHint,
    aside: &mut Vec<Aside>,
) -> State {
    let ((la, da, ta), (lb, db, tb)) = (live_parts(first), live_parts(second));
    let merged = fields(sb.map(State::task), ta, tb, hint);
    if merged.lost_a {
        push_aside(aside, la, ta);
    }
    if merged.lost_b {
        push_aside(aside, lb, tb);
    }
    let id = &ta.id;
    let list = if la == lb {
        la.to_string()
    } else {
        match base_list(sb) {
            Some(bl) if bl == la => lb.to_string(),
            Some(bl) if bl == lb => la.to_string(),
            Some(_) => match (moved_at(mine, id), moved_at(theirs, id)) {
                (Some(first), Some(second)) if first != second => {
                    (if first > second { la } else { lb }).to_string()
                }
                (Some(_), None) => la.to_string(),
                (None, Some(_)) => lb.to_string(),
                _ => la.min(lb).to_string(),
            },
            None => match (moved_from(mine, lb, id), moved_from(theirs, la, id)) {
                (Some(first), Some(second)) if first != second => {
                    (if first > second { la } else { lb }).to_string()
                }
                (Some(_), None) => la.to_string(),
                (None, Some(_)) => lb.to_string(),
                _ => {
                    if ta.updated_ms() == tb.updated_ms() {
                        la.min(lb).to_string()
                    } else {
                        (if ta.updated_ms() > tb.updated_ms() {
                            la
                        } else {
                            lb
                        })
                        .to_string()
                    }
                }
            },
        }
    };
    State::Live {
        list,
        in_done: da || db,
        task: merged.task,
    }
}

fn live_trash(l: &State, x: &TrashEntry, sb: Option<&State>, aside: &mut Vec<Aside>) -> State {
    let (list, in_done, task) = live_parts(l);
    let live_wins = match sb {
        Some(State::Live {
            list: bl, task: bt, ..
        }) => edited_since(bt, task) || bl != list,
        Some(State::Trash(_)) => true,
        None => task.updated_ms() >= x.deleted_ms(),
    };
    if live_wins {
        if !same_but_updated(&x.task, task) {
            push_aside(aside, &x.list, &x.task);
        }
        l.clone()
    } else {
        if !same_but_updated(task, &x.task) && sb.is_none_or(|b| edited_since(b.task(), task)) {
            push_aside(aside, list, task);
        }
        let _ = in_done;
        State::Trash(x.clone())
    }
}

fn live_none(l: &State, other: &Side, sb: Option<&State>, frozen: &BTreeSet<String>) -> State {
    let (list, _, task) = live_parts(l);
    match gone_of(other, &task.id) {
        Some((_, g)) if g.why == "moved" && g.to.as_ref().is_some_and(|x| frozen.contains(x)) => {
            l.clone()
        }
        Some((glist, g)) if g.why == "deleted" => {
            let edited = match sb {
                Some(State::Live {
                    list: bl, task: bt, ..
                }) => edited_since(bt, task) || bl != list,
                Some(State::Trash(_)) => true,
                None => task.updated_ms() > ms(&g.at),
            };
            if edited {
                l.clone()
            } else {
                State::Trash(TrashEntry {
                    task: task.clone(),
                    list: glist.to_string(),
                    deleted_at: g.at.clone(),
                    extra: Map::new(),
                })
            }
        }
        _ => l.clone(),
    }
}
