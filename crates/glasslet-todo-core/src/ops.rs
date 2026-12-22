//! Every change to tasks and lists (TODO-DESIGN §6, CONTRACT §10.3). Each
//! is one [`Store`] write: lock, read again, change, tidy, write, sync.

use glasslet_cal_core::Date;
use serde_json::Value;

use crate::model::{Gone, History, Link, List, Remind, Repeat, Task, VERSION};
use crate::order;
use crate::repeat;
use crate::store::{
    At, DEFAULT_LIST, Key, ListEntry, Seen, Store, TrashList, Tx, WriteError, free_name,
};
use crate::time::Due;

/// A new task (fields left default are empty).
#[derive(Clone, Debug, Default)]
pub struct NewTask {
    pub title: String,
    pub note: String,
    pub due: Option<Due>,
    pub remind: Option<Remind>,
    pub repeat: Option<Repeat>,
    pub star: bool,
    pub tags: Vec<String>,
    pub links: Vec<Link>,
    /// A subtask of this task (id or prefix): made in its list, at the end
    /// of its subtasks. `None`: a top-level task at the top of the list.
    pub parent: Option<String>,
}

/// A change to a task; `None` leaves a field as it is.
#[derive(Clone, Debug, Default)]
pub struct Change {
    pub title: Option<String>,
    pub note: Option<String>,
    pub due: Option<Option<Due>>,
    pub remind: Option<Option<Remind>>,
    pub repeat: Option<Option<Repeat>>,
    pub star: Option<bool>,
    pub tags: Option<Vec<String>>,
    pub links: Option<Vec<Link>>,
}

/// What `done`/`undone` expect the occurrence to be (CONTRACT §10.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// No check (the CLI without `--expect-due`).
    Any,
    /// This due; `None` = a task without a due (a focus timer's link).
    Due(Option<Due>),
}

impl Expect {
    /// From an occurrence id `<id>[@<occ>]` (Clock's `open.id`, a timer's `link.id`).
    #[must_use]
    pub fn of_occ(occ: Option<&str>) -> Option<Expect> {
        match occ {
            None => Some(Expect::Due(None)),
            Some(o) => Due::parse(o).map(|d| Expect::Due(Some(d))),
        }
    }

    fn fits(&self, due: Option<Due>) -> bool {
        match self {
            Expect::Any => true,
            Expect::Due(e) => *e == due,
        }
    }
}

/// Where a task or list goes in hand order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Top,
    Bottom,
    Before(String),
    After(String),
}

fn clean_tags(tags: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        let t = t.trim().trim_start_matches('#').trim();
        if !t.is_empty() && !out.iter().any(|x| x == t) {
            out.push(t.to_string());
        }
    }
    out
}

/// The key for `place` among `keys` (sorted), leaving out `me`.
fn key_for(
    keys: &[(String, String)],
    me: &str,
    place: &Place,
) -> Result<Option<String>, WriteError> {
    let ks: Vec<&(String, String)> = keys.iter().filter(|(id, _)| id != me).collect();
    if ks.iter().any(|(_, k)| !order::valid(k)) {
        return Ok(None);
    }
    let pos = match place {
        Place::Top => 0,
        Place::Bottom => ks.len(),
        Place::Before(o) => ks
            .iter()
            .position(|(id, _)| id == o)
            .ok_or_else(|| WriteError::NotFound(o.clone()))?,
        Place::After(o) => {
            ks.iter()
                .position(|(id, _)| id == o)
                .ok_or_else(|| WriteError::NotFound(o.clone()))?
                + 1
        }
    };
    let lo = pos.checked_sub(1).map(|p| ks[p].1.as_str());
    let hi = ks.get(pos).map(|x| x.1.as_str());
    // The same key twice (two PCs): no key fits between; number again first.
    if let (Some(l), Some(h)) = (lo, hi)
        && l >= h
    {
        return Ok(None);
    }
    Ok(Some(order::between(lo, hi)))
}

/// The list's items sorted by hand order: (id, key).
fn item_keys(l: &List) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = l
        .items
        .iter()
        .map(|t| (t.id.clone(), t.order.clone()))
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    v
}

impl Store {
    /// [`Store::resolve`], reading the `.done.json` files when not found.
    ///
    /// # Errors
    ///
    /// `NotFound` when `q` names no task, `Ambiguous` when it names several, `Io` when the lists cannot be read.
    pub fn resolve_loading(&mut self, q: &str) -> Result<String, WriteError> {
        match self.resolve(q) {
            Err(WriteError::NotFound(_)) => {
                self.load_done();
                self.resolve(q)
            }
            r => r,
        }
    }

    pub(crate) fn stamp(&self, now: i64) -> String {
        self.zone.rfc3339(now)
    }

    fn list_or_default(
        &mut self,
        list: Option<&str>,
        now: i64,
        tx: &mut Tx,
    ) -> Result<usize, WriteError> {
        match list {
            Some(q) => {
                let id = self
                    .find_list(q)
                    .map(|l| l.id.clone())
                    .ok_or_else(|| WriteError::NotFound(q.to_string()))?;
                self.list_index(&id).ok_or(WriteError::NotFound(id))
            }
            None => Ok(self.default_list(now, tx)),
        }
    }

    pub(crate) fn writable(&self, li: usize) -> Result<(), WriteError> {
        if self.lists[li].read_only() {
            return Err(WriteError::ReadOnly(format!(
                "{} is from a newer Glasslet",
                self.lists[li].list.name
            )));
        }
        Ok(())
    }

    /// A key at the top or bottom of a list.
    fn end_key(l: &List, top: bool) -> String {
        let keys = item_keys(l);
        let valid: Vec<&str> = keys
            .iter()
            .map(|k| k.1.as_str())
            .filter(|k| order::valid(k))
            .collect();
        if top {
            order::between(None, valid.first().copied())
        } else {
            order::between(valid.last().copied(), None)
        }
    }

    /// Adds a task (to the top of `list`, or the default list); returns its id.
    ///
    /// # Errors
    ///
    /// `Usage` when the title is empty or a field is invalid, `NotFound` when the list or parent is unknown; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn create(
        &mut self,
        list: Option<&str>,
        new: NewTask,
        now: i64,
    ) -> Result<String, WriteError> {
        self.create_as(list, None, new, now)
    }

    /// [`Store::create`] with a given id (a sync that must make the same id
    /// on every PC, TODO-SYNC-DESIGN §12.2). Fails when the id is taken
    /// anywhere (lists, finished, trash) or cannot be a file name.
    ///
    /// # Errors
    ///
    /// `Usage` when `id` is not a task id, the title is empty or a field is invalid, `NotFound` when the list or parent is unknown; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn create_with_id(
        &mut self,
        list: Option<&str>,
        id: &str,
        new: NewTask,
        now: i64,
    ) -> Result<String, WriteError> {
        if !crate::merge::valid_task_id(id) {
            return Err(WriteError::Usage(format!("not a task id: {id}")));
        }
        self.create_as(list, Some(id.to_string()), new, now)
    }

    fn create_as(
        &mut self,
        list: Option<&str>,
        id: Option<String>,
        new: NewTask,
        now: i64,
    ) -> Result<String, WriteError> {
        let title = new.title.trim().to_string();
        if title.is_empty() {
            return Err(WriteError::Usage("a task needs a title".into()));
        }
        if new.due.is_none() && (new.remind.is_some() || new.repeat.is_some()) {
            return Err(WriteError::Usage(
                "a reminder or a repeat needs a due".into(),
            ));
        }
        let mut list = list.map(str::to_string);
        let parent = match new.parent.as_deref() {
            Some(p) => {
                let p = self.resolve_loading(p)?;
                let Some((pli, At::Open(pi))) = self.find(&p) else {
                    return Err(WriteError::Usage(format!("{p} is not an open task")));
                };
                // Finished but still in the list file (< 7 days): not open (agy review #13).
                if self.lists[pli].list.items[pi].done {
                    return Err(WriteError::Usage(format!("{p} is not an open task")));
                }
                let pl = self.lists[pli].list.id.clone();
                if let Some(q) = &list
                    && self.find_list(q).is_none_or(|l| l.id != pl)
                {
                    return Err(WriteError::Usage(
                        "a subtask goes in its parent's list".into(),
                    ));
                }
                list = Some(pl);
                Some(p)
            }
            None => None,
        };
        self.write(now, &[], move |s, tx| {
            if let Some(id) = &id
                && (s.find(id).is_some() || s.trash.iter().any(|t| t.task.id == *id))
            {
                return Err(WriteError::Usage(format!("task {id} is there already")));
            }
            let li = s.list_or_default(list.as_deref(), now, tx)?;
            s.writable(li)?;
            let stamp = s.stamp(now);
            let mut repeat = new.repeat;
            if let (Some(r), Some(d)) = (repeat.as_mut(), new.due)
                && r.start.is_none()
            {
                r.start = Some(d.date);
            }
            let t = Task {
                id: id.unwrap_or_else(|| glasslet_shell::id::new_at(now)),
                title,
                note: new.note,
                due: new.due,
                remind: new.remind,
                repeat,
                star: new.star,
                tags: clean_tags(&new.tags),
                order: Self::end_key(&s.lists[li].list, true),
                links: new.links,
                parent: None,
                created: stamp.clone(),
                updated: stamp,
                ..Task::default()
            };
            let id = t.id.clone();
            s.lists[li].list.items.push(t);
            if let Some(p) = &parent {
                let l = &mut s.lists[li].list;
                if let Some(pt) = l.items.iter().find(|t| &t.id == p)
                    && crate::tree::parent_in(l, pt).is_some()
                {
                    return Err(WriteError::Usage(
                        "a subtask cannot have subtasks (one level, like Google Tasks)".into(),
                    ));
                }
                let key = crate::tree::place_key(l, Some(p), &id, &Place::Bottom)?;
                if let Some(t) = l.items.iter_mut().find(|t| t.id == id) {
                    t.parent = Some(p.clone());
                    t.order = key;
                }
            }
            tx.touch(Key::List(s.lists[li].list.id.clone()));
            Ok(id)
        })
    }

    /// Changes fields of a task.
    ///
    /// # Errors
    ///
    /// `Usage` when the title would be empty or a field is invalid; `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn edit(&mut self, id: &str, ch: &Change, now: i64) -> Result<(), WriteError> {
        let id = self.resolve_loading(id)?;
        let ch = ch.clone();
        self.write(now, &[&id], |s, tx| {
            let (li, at) = s
                .find(&id)
                .ok_or_else(|| WriteError::NotFound(id.clone()))?;
            s.writable(li)?;
            let stamp = s.stamp(now);
            let key = match at {
                At::Done(_) => Key::Done(s.lists[li].list.id.clone()),
                _ => Key::List(s.lists[li].list.id.clone()),
            };
            let t = s
                .task_mut(li, at)
                .ok_or_else(|| WriteError::NotFound(id.clone()))?;
            if let Some(x) = &ch.title {
                let x = x.trim();
                if x.is_empty() {
                    return Err(WriteError::Usage("a task needs a title".into()));
                }
                t.title = x.to_string();
            }
            if let Some(x) = &ch.note {
                t.note.clone_from(x);
            }
            if let Some(x) = ch.due {
                t.forget_unread("due");
                t.due = x;
                if x.is_none() {
                    t.remind = None;
                    t.repeat = None;
                }
            }
            if let Some(x) = &ch.remind {
                t.forget_unread("remind");
                t.remind.clone_from(x);
            }
            if let Some(x) = &ch.repeat {
                t.forget_unread("repeat");
                t.repeat.clone_from(x);
                if let (Some(r), Some(d)) = (t.repeat.as_mut(), t.due)
                    && r.start.is_none()
                {
                    r.start = Some(d.date);
                }
            }
            if t.due.is_none() && (t.remind.is_some() || t.repeat.is_some()) {
                return Err(WriteError::Usage(
                    "a reminder or a repeat needs a due".into(),
                ));
            }
            if let Some(x) = ch.star {
                t.star = x;
            }
            if let Some(x) = &ch.tags {
                t.tags = clean_tags(x);
            }
            if let Some(x) = &ch.links {
                t.links.clone_from(x);
            }
            t.updated = stamp;
            tx.touch(key);
            Ok(())
        })
    }

    /// Stars or unstars a task.
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn set_star(&mut self, id: &str, star: bool, now: i64) -> Result<(), WriteError> {
        self.edit(
            id,
            &Change {
                star: Some(star),
                ..Change::default()
            },
            now,
        )
    }

    /// Finishes the open occurrence when it is the expected one; a repeat
    /// records history and moves on. Returns false (and writes nothing)
    /// when the occurrence is not the expected one or already finished.
    ///
    /// # Errors
    ///
    /// `Changed` when `expect` no longer holds; `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn done(&mut self, id: &str, expect: Expect, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        self.write(now, &[], |s, tx| s.done_in(&id, expect, now, tx))
    }

    pub(crate) fn done_in(
        &mut self,
        id: &str,
        expect: Expect,
        now: i64,
        tx: &mut Tx,
    ) -> Result<bool, WriteError> {
        // A repeat's .done.json first: reading it can drop a crash duplicate
        // from the list, so the index is taken after (Antigravity review).
        if let Some((li, At::Open(i))) = self.find(id)
            && self.lists[li].list.items[i].recurring()
        {
            self.ensure_done(li);
        }
        let Some((li, at)) = self.find(id) else {
            return Err(WriteError::NotFound(id.into()));
        };
        let At::Open(i) = at else { return Ok(false) };
        self.writable(li)?;
        let t = &self.lists[li].list.items[i];
        if t.done || !expect.fits(t.due) {
            return Ok(false);
        }
        let stamp = self.stamp(now);
        let lid = self.lists[li].list.id.clone();
        let today = self.zone.today(now);
        let next = if t.recurring() {
            let prefix = format!("{id}@");
            let finished = self.lists[li].done.as_ref().map_or(0, |d| {
                d.data
                    .history
                    .iter()
                    .filter(|h| h.id.starts_with(&prefix))
                    .count()
            });
            repeat::next_due(&self.lists[li].list.items[i], today, finished)
        } else {
            None
        };
        let cascade = next.is_none();
        if let Some(nd) = next {
            // A corrupt history file never blocks finishing a repeat.
            self.done_set_aside(li)?;
            let d = self.lists[li].done.as_ref().filter(|d| !d.bad);
            if d.is_none() {
                return Err(WriteError::ReadOnly(format!(
                    "{lid}.done.json could not be read"
                )));
            }
            let t = &mut self.lists[li].list.items[i];
            let h = History {
                id: t.occ_id(),
                title: t.title.clone(),
                done_at: stamp.clone(),
                extra: serde_json::Map::default(),
            };
            t.due = Some(nd);
            t.updated = stamp;
            if let Some(d) = self.lists[li].done.as_mut() {
                d.data.history.retain(|x| x.id != h.id);
                d.data.history.push(h);
            }
            tx.touch(Key::List(lid.clone()));
            tx.touch_before(Key::Done(lid.clone()), &Key::List(lid));
        } else {
            let t = &mut self.lists[li].list.items[i];
            t.done = true;
            t.done_at = Some(stamp.clone());
            t.updated = stamp;
            tx.touch(Key::List(lid));
        }
        // Finishing a task finishes its subtasks (Google Tasks).
        if cascade {
            for c in crate::tree::children(&self.lists[li].list, id) {
                self.done_in(&c, Expect::Any, now, tx)?;
            }
        }
        Ok(true)
    }

    /// Opens again a finished task, or a repeat's finished occurrence (its
    /// history row goes and the open occurrence goes back to it). Returns
    /// false when nothing matches `expect`.
    ///
    /// # Errors
    ///
    /// `Changed` when `expect` no longer holds; `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn undone(&mut self, id: &str, expect: Expect, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        let Some((li, _)) = self.find(&id) else {
            return Err(WriteError::NotFound(id));
        };
        self.ensure_done(li);
        self.write(now, &[], |s, tx| s.undone_in(&id, expect, now, tx))
    }

    fn undone_in(
        &mut self,
        id: &str,
        expect: Expect,
        now: i64,
        tx: &mut Tx,
    ) -> Result<bool, WriteError> {
        let (id, s) = (id.to_string(), self);
        {
            // Moved to another list meanwhile: that list's .done.json too,
            // read before the index is taken (reading can drop a duplicate).
            if let Some((li, _)) = s.find(&id) {
                s.ensure_done(li);
            }
            let Some((li, at)) = s.find(&id) else {
                return Err(WriteError::NotFound(id.clone()));
            };
            s.writable(li)?;
            let lid = s.lists[li].list.id.clone();
            let stamp = s.stamp(now);
            let t = s
                .task(li, at)
                .cloned()
                .ok_or_else(|| WriteError::NotFound(id.clone()))?;
            if t.done && expect.fits(t.due) {
                let t_parent = t.parent.clone();
                let mut t = t;
                t.done = false;
                t.undone_at = Some(stamp.clone());
                t.updated = stamp;
                match at {
                    At::Open(i) => {
                        s.lists[li].list.items[i] = t;
                        tx.touch(Key::List(lid));
                    }
                    At::Done(i) => {
                        // Back to the list file: written first, then the done file.
                        if let Some(d) = s.lists[li].done.as_mut() {
                            d.data.items.remove(i);
                        }
                        s.lists[li].list.items.push(t);
                        tx.no_migrate.insert(lid.clone());
                        tx.touch(Key::List(lid.clone()));
                        tx.touch(Key::Done(lid));
                    }
                    At::History(_) => {}
                }
                // A subtask opened again opens its finished parent too
                // (Glasslet's rule): an open subtask never hangs under a
                // finished task (agy review #13).
                if let Some(p) = t_parent
                    && s.get(&p).is_some_and(|pt| pt.done && pt.parent.is_none())
                {
                    s.undone_in(&p, Expect::Any, now, tx)?;
                }
                return Ok(true);
            }
            // A repeat's finished occurrence (Any: the latest one).
            // A finished repeat (past its end) keeps its last occurrence
            // done: reopening an earlier one would lose that (review #6).
            let At::Open(i) = at else { return Ok(false) };
            if t.done {
                return Ok(false);
            }
            let prefix = format!("{id}@");
            let hist = s.lists[li].done.as_ref().map(|d| &d.data.history);
            let hi = match expect {
                Expect::Due(Some(occ)) => {
                    let hid = format!("{id}@{}", occ.text());
                    hist.and_then(|h| h.iter().position(|x| x.id == hid))
                }
                Expect::Any => hist.and_then(|h| {
                    h.iter()
                        .enumerate()
                        .filter(|(_, x)| x.id.starts_with(&prefix))
                        .max_by_key(|(_, x)| x.done_ms().unwrap_or(0))
                        .map(|(i, _)| i)
                }),
                Expect::Due(None) => None,
            };
            let Some(hi) = hi else { return Ok(false) };
            let Some(occ) = s.lists[li]
                .done
                .as_ref()
                .and_then(|d| d.data.history[hi].split().1)
            else {
                return Ok(false);
            };
            if let Some(d) = s.lists[li].done.as_mut() {
                d.data.history.remove(hi);
            }
            let t = &mut s.lists[li].list.items[i];
            t.due = Some(occ);
            t.undone_at = Some(stamp.clone());
            t.updated = stamp;
            tx.touch(Key::List(lid.clone()));
            tx.touch(Key::Done(lid.clone()));
            tx.no_migrate.insert(lid);
            Ok(true)
        }
    }

    /// A repeat's open occurrence moves to the next without history.
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn skip(&mut self, id: &str, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        self.write(now, &[&id], |s, tx| {
            if let Some((li, _)) = s.find(&id) {
                s.ensure_done(li);
            }
            let Some((li, At::Open(i))) = s.find(&id) else {
                return Ok(false);
            };
            s.writable(li)?;
            if !s.lists[li].list.items[i].recurring() || s.lists[li].list.items[i].done {
                return Ok(false);
            }
            let prefix = format!("{id}@");
            let finished = s.lists[li].done.as_ref().map_or(0, |d| {
                d.data
                    .history
                    .iter()
                    .filter(|h| h.id.starts_with(&prefix))
                    .count()
            });
            // Skipping never moves a due back: on from the later of it and today.
            let today = s.lists[li].list.items[i]
                .due
                .map_or(s.zone.today(now), |d| d.date.max(s.zone.today(now)));
            let stamp = s.stamp(now);
            let Some(nd) = repeat::next_due(&s.lists[li].list.items[i], today, finished) else {
                return Ok(false);
            };
            let t = &mut s.lists[li].list.items[i];
            t.due = Some(nd);
            t.updated = stamp;
            tx.touch(Key::List(s.lists[li].list.id.clone()));
            Ok(true)
        })
    }

    /// Moves a task to another list: written to the new list first, then
    /// removed from the old one with a `moved` tombstone.
    ///
    /// # Errors
    ///
    /// `NotFound` when `list` names no list; `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn move_to(&mut self, id: &str, list: &str, now: i64) -> Result<(), WriteError> {
        let id = self.resolve_loading(id)?;
        let to = self
            .find_list(list)
            .map(|l| l.id.clone())
            .ok_or_else(|| WriteError::NotFound(list.into()))?;
        self.write(now, &[&id], |s, tx| {
            // Its subtasks go along and stay its subtasks; a subtask moved
            // alone is a top-level task there.
            if s.find(&id).is_some_and(|(li, _)| s.lists[li].list.id == to) {
                return Ok(());
            }
            let kids: Vec<String> = match s.find(&id) {
                Some((li, At::Open(_))) => {
                    crate::tree::sibling_keys(&s.lists[li].list, Some(&id), false)
                        .into_iter()
                        .map(|x| x.0)
                        .collect()
                }
                _ => Vec::new(),
            };
            s.move_in(&id, &to, now, tx)?;
            let Some(ti) = s.list_index(&to) else {
                return Ok(());
            };
            if let Some(t) = s.lists[ti].list.items.iter_mut().find(|t| t.id == id) {
                t.parent = None;
            }
            for k in kids {
                s.move_in(&k, &to, now, tx)?;
                let l = &mut s.lists[ti].list;
                let key = crate::tree::place_key(l, Some(&id), &k, &Place::Bottom)?;
                if let Some(t) = l.items.iter_mut().find(|t| t.id == k) {
                    t.parent = Some(id.clone());
                    t.order = key;
                }
            }
            Ok(())
        })
    }

    /// Every task of list `from` to the bottom of list `to`, in one write:
    /// open ones in hand order with their subtasks under them, finished
    /// ones (and a repeat's history) too. Each leaves a `moved` tombstone,
    /// so another PC's copy follows. `from` stays, empty (the caller removes
    /// it). Nothing is written unless every task moves. Returns how many.
    ///
    /// # Errors
    ///
    /// `NotFound` when a list is unknown, `ReadOnly` when either is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn list_merge(&mut self, from: &str, to: &str, now: i64) -> Result<usize, WriteError> {
        let from = self
            .find_list(from)
            .map(|l| l.id.clone())
            .ok_or_else(|| WriteError::NotFound(from.into()))?;
        let to = self
            .find_list(to)
            .map(|l| l.id.clone())
            .ok_or_else(|| WriteError::NotFound(to.into()))?;
        if from == to {
            return Err(WriteError::Usage(
                "a list cannot be merged into itself".into(),
            ));
        }
        self.write(now, &[&from, &to], |s, tx| {
            let li = s
                .list_index(&from)
                .ok_or_else(|| WriteError::NotFound(from.clone()))?;
            s.writable(li)?;
            s.ensure_done(li);
            let ti = s
                .list_index(&to)
                .ok_or_else(|| WriteError::NotFound(to.clone()))?;
            s.writable(ti)?;
            let l = &s.lists[li].list;
            // (id, parent it keeps): tops in order, each followed by its subtasks.
            let mut open: Vec<(String, Option<String>)> = Vec::new();
            for (top, _) in crate::tree::sibling_keys(l, None, false) {
                let kids = crate::tree::sibling_keys(l, Some(&top), false);
                open.push((top.clone(), None));
                open.extend(kids.into_iter().map(|(k, _)| (k, Some(top.clone()))));
            }
            let done: Vec<(String, Option<String>, String)> = s.lists[li]
                .done
                .as_ref()
                .map(|d| {
                    d.data
                        .items
                        .iter()
                        .map(|t| (t.id.clone(), t.parent.clone(), t.order.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let n = open.len() + done.len();
            for (id, parent) in open {
                s.move_in(&id, &to, now, tx)?;
                let ti = s
                    .list_index(&to)
                    .ok_or_else(|| WriteError::NotFound(to.clone()))?;
                let l = &mut s.lists[ti].list;
                let key = crate::tree::place_key(l, parent.as_deref(), &id, &Place::Bottom)?;
                if let Some(t) = l.items.iter_mut().find(|t| t.id == id) {
                    t.parent = parent;
                    t.order = key;
                }
            }
            for (id, parent, order) in done {
                s.move_in(&id, &to, now, tx)?;
                let ti = s
                    .list_index(&to)
                    .ok_or_else(|| WriteError::NotFound(to.clone()))?;
                // (`move_in` puts it in the list file; the tidying sorts it out.)
                let e = &mut s.lists[ti];
                if let Some(t) = e
                    .list
                    .items
                    .iter_mut()
                    .chain(e.done.iter_mut().flat_map(|d| d.data.items.iter_mut()))
                    .find(|t| t.id == id)
                {
                    t.parent = parent;
                    t.order = order;
                }
            }
            if s.list_index(&from).is_some_and(|li| {
                !s.lists[li].list.items.is_empty()
                    || s.lists[li]
                        .done
                        .as_ref()
                        .is_some_and(|d| !d.data.items.is_empty())
            }) {
                return Err(WriteError::Usage(format!(
                    "list {from} could not be emptied"
                )));
            }
            Ok(n)
        })
    }

    fn move_in(&mut self, id: &str, to: &str, now: i64, tx: &mut Tx) -> Result<(), WriteError> {
        let (id, to, store) = (id.to_string(), to.to_string(), self);
        {
            // Both .done.json files first (a repeat's history moves with it);
            // reading them can drop a duplicate, so the indexes come after.
            if let Some((li, _)) = store.find(&id) {
                store.ensure_done(li);
            }
            if let Some(ti) = store.list_index(&to) {
                store.ensure_done(ti);
            }
            let (li, at) = store
                .find(&id)
                .ok_or_else(|| WriteError::NotFound(id.clone()))?;
            let ti = store
                .list_index(&to)
                .ok_or_else(|| WriteError::NotFound(to.clone()))?;
            if li == ti {
                return Ok(());
            }
            store.writable(li)?;
            store.writable(ti)?;
            let stamp = store.stamp(now);
            let from = store.lists[li].list.id.clone();
            let mut t = match at {
                At::Open(i) => store.lists[li].list.items.remove(i),
                At::Done(i) => store.lists[li]
                    .done
                    .as_mut()
                    .map(|d| d.data.items.remove(i))
                    .ok_or_else(|| WriteError::NotFound(id.clone()))?,
                At::History(_) => return Err(WriteError::NotFound(id.clone())),
            };
            let prefix = format!("{id}@");
            let hist: Vec<History> = match store.lists[li].done.as_mut().filter(|d| !d.bad) {
                Some(d) => {
                    let (m, k): (Vec<History>, Vec<History>) = std::mem::take(&mut d.data.history)
                        .into_iter()
                        .partition(|h| h.id.starts_with(&prefix));
                    d.data.history = k;
                    m
                }
                None => Vec::new(),
            };
            if !hist.is_empty() {
                let d = store.lists[ti]
                    .done
                    .as_mut()
                    .filter(|d| !d.bad)
                    .ok_or_else(|| {
                        WriteError::ReadOnly(format!("{to}.done.json could not be read"))
                    })?;
                for h in &hist {
                    if !d.data.history.iter().any(|x| x.id == h.id) {
                        d.data.history.push(h.clone());
                    }
                }
            }
            t.order = Self::end_key(&store.lists[ti].list, true);
            t.updated.clone_from(&stamp);
            store.lists[ti].list.items.push(t);
            store.lists[li].list.gone.retain(|g| g.id != id);
            store.lists[li].list.gone.push(Gone {
                id: id.clone(),
                at: stamp,
                why: "moved".into(),
                to: Some(to.clone()),
                extra: serde_json::Map::default(),
            });
            store.lists[ti].list.gone.retain(|g| g.id != id);
            // The gaining side first, then the losing one.
            tx.touch(Key::List(to.clone()));
            if !hist.is_empty() {
                tx.touch(Key::Done(to.clone()));
            }
            if matches!(at, At::Done(_)) || !hist.is_empty() {
                tx.touch(Key::Done(from.clone()));
            }
            tx.touch(Key::List(from));
            Ok(())
        }
    }

    /// Hand order within its list.
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn reorder(&mut self, id: &str, place: &Place, now: i64) -> Result<(), WriteError> {
        let id = self.resolve_loading(id)?;
        self.write(now, &[&id], |s, tx| {
            let Some((li, At::Open(_))) = s.find(&id) else {
                return Err(WriteError::NotFound(id.clone()));
            };
            s.writable(li)?;
            // Among its siblings only (subtasks: under the same parent).
            let l = &mut s.lists[li].list;
            let parent = l
                .items
                .iter()
                .find(|t| t.id == id)
                .and_then(|t| crate::tree::parent_in(l, t))
                .map(str::to_string);
            let k = crate::tree::place_key(l, parent.as_deref(), &id, place)?;
            let stamp = s.stamp(now);
            let Some(t) = s.lists[li].list.items.iter_mut().find(|t| t.id == id) else {
                return Err(WriteError::NotFound(id.clone()));
            };
            t.order = k;
            t.updated = stamp;
            tx.touch(Key::List(s.lists[li].list.id.clone()));
            Ok(())
        })
    }

    /// To the trash (the trash file first, then the list).
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn delete(&mut self, id: &str, now: i64) -> Result<(), WriteError> {
        let id = self.resolve_loading(id)?;
        self.write(now, &[&id], |s, tx| s.delete_in(&id, now, tx))
    }

    fn delete_in(&mut self, id: &str, now: i64, tx: &mut Tx) -> Result<(), WriteError> {
        // Its subtasks go to the trash with it (Google Tasks).
        if let Some((li, At::Open(_))) = self.find(id) {
            for (c, _) in crate::tree::sibling_keys(&self.lists[li].list, Some(id), false) {
                self.delete_in(&c, now, tx)?;
            }
        }
        let (li, at) = self
            .find(id)
            .ok_or_else(|| WriteError::NotFound(id.into()))?;
        self.writable(li)?;
        let stamp = self.stamp(now);
        let lid = self.lists[li].list.id.clone();
        let t = match at {
            At::Open(i) => {
                tx.touch(Key::List(lid.clone()));
                self.lists[li].list.items.remove(i)
            }
            At::Done(i) => {
                tx.touch(Key::Done(lid.clone()));
                self.lists[li]
                    .done
                    .as_mut()
                    .map(|d| d.data.items.remove(i))
                    .ok_or_else(|| WriteError::NotFound(id.into()))?
            }
            At::History(_) => return Err(WriteError::NotFound(id.into())),
        };
        self.lists[li].list.gone.retain(|g| g.id != id);
        self.lists[li].list.gone.push(Gone {
            id: id.into(),
            at: stamp.clone(),
            why: "deleted".into(),
            to: None,
            extra: serde_json::Map::default(),
        });
        tx.touch(Key::List(lid.clone()));
        tx.trash_put
            .push((self.trash_file(id), Self::trash_text(&t, &lid, &stamp)));
        Ok(())
    }

    /// Back from the trash, to its list (or the default list).
    ///
    /// # Errors
    ///
    /// `NotFound` when `id` is not in the trash, `Usage` when it cannot go back to where it was; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn restore(&mut self, id: &str, now: i64) -> Result<(), WriteError> {
        let ti = self.trash_index(id)?;
        let tid = self.trash[ti].task.id.clone();
        self.write(now, &[], |s, tx| {
            let ti = s.trash_index(&tid)?;
            let it = s.trash[ti].clone();
            if s.find(&it.task.id).is_some() {
                return Err(WriteError::Usage(format!(
                    "{} is not in the trash any more",
                    it.task.id
                )));
            }
            let li = match s.list_index(&it.list) {
                Some(li) => li,
                None => s.default_list(now, tx),
            };
            s.writable(li)?;
            let mut t = it.task.clone();
            t.updated = s.stamp(now);
            let lid = s.lists[li].list.id.clone();
            s.lists[li].list.gone.retain(|g| g.id != t.id);
            s.lists[li].list.items.push(t);
            tx.touch(Key::List(lid));
            tx.remove.push(it.file.clone());
            Ok(())
        })
    }

    fn trash_index(&self, id: &str) -> Result<usize, WriteError> {
        if let Some(i) = self.trash.iter().position(|t| t.task.id == id) {
            return Ok(i);
        }
        let hits: Vec<usize> = (0..self.trash.len())
            .filter(|&i| self.trash[i].task.id.starts_with(id))
            .collect();
        match hits.len() {
            0 => Err(WriteError::NotFound(id.into())),
            1 => Ok(hits[0]),
            _ => Err(WriteError::Ambiguous(
                hits.iter()
                    .map(|&i| self.trash[i].task.id.clone())
                    .collect(),
            )),
        }
    }

    /// Deletes for good (from the trash, or a live task).
    ///
    /// # Errors
    ///
    /// `NotFound` when `id` is not in the trash, `Ambiguous` when it names several; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn purge(&mut self, id: &str, now: i64) -> Result<(), WriteError> {
        self.purge_id(id, now).map(|_| ())
    }

    /// [`Store::purge`] by id or prefix over the trash and live tasks
    /// together (one match, else an error); returns the full id.
    ///
    /// # Errors
    ///
    /// `NotFound` when `id` is not in the trash, `Ambiguous` when it names several; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn purge_id(&mut self, id: &str, now: i64) -> Result<String, WriteError> {
        let (in_trash, full) = self.purge_target(id)?;
        if in_trash {
            let ti = self.trash_index(&full)?;
            let f = self.trash[ti].file.clone();
            self.write(now, &[], |_, tx| {
                tx.remove.push(f);
                tx.purged.push(full.clone());
                Ok(())
            })?;
            return Ok(full);
        }
        let id = full;
        self.write(now, &[&id], |s, tx| {
            // Its subtasks go for good with it, as `delete` takes them to
            // the trash with it (agy review #9): none left in the trash
            // unrecorded in purged.json.
            let kids: Vec<String> = match s.find(&id) {
                Some((li, At::Open(_))) => {
                    crate::tree::sibling_keys(&s.lists[li].list, Some(&id), false)
                        .into_iter()
                        .map(|x| x.0)
                        .collect()
                }
                _ => Vec::new(),
            };
            let start = tx.trash_put.len();
            s.delete_in(&id, now, tx)?;
            tx.trash_put.truncate(start);
            tx.purged.extend(kids);
            tx.purged.push(id.clone());
            Ok(())
        })?;
        Ok(id)
    }

    /// What [`Store::purge_id`] would delete: (in the trash, full id).
    ///
    /// # Errors
    ///
    /// `WriteError` when the trash cannot be read, `NotFound` when `id` names nothing, `Ambiguous` when it names several.
    pub fn purge_target(&mut self, id: &str) -> Result<(bool, String), WriteError> {
        self.load_done();
        let trash = match self.trash_index(id) {
            Ok(ti) => vec![self.trash[ti].task.id.clone()],
            Err(WriteError::NotFound(_)) => Vec::new(),
            Err(WriteError::Ambiguous(v)) => v,
            Err(e) => return Err(e),
        };
        let live = match self.resolve(id) {
            Ok(l) => vec![l],
            Err(WriteError::NotFound(_)) => Vec::new(),
            Err(WriteError::Ambiguous(v)) => v,
            Err(e) => return Err(e),
        };
        // An exact id wins over prefixes elsewhere.
        let exact_trash = trash.iter().any(|t| t == id);
        let exact_live = live.iter().any(|t| t == id);
        let (trash, live) = match (exact_trash, exact_live) {
            (true, false) => (vec![id.to_string()], Vec::new()),
            (false, true) => (Vec::new(), vec![id.to_string()]),
            _ => (trash, live),
        };
        if trash.len() + live.len() > 1 {
            return Err(WriteError::Ambiguous(
                trash.into_iter().chain(live).collect(),
            ));
        }
        if let Some(full) = trash.into_iter().next() {
            return Ok((true, full));
        }
        live.into_iter()
            .next()
            .map(|l| (false, l))
            .ok_or_else(|| WriteError::NotFound(id.into()))
    }

    /// Empties the trash (tasks and lists); returns how many went.
    ///
    /// # Errors
    ///
    /// `ReadOnly` when a list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn empty_trash(&mut self, now: i64) -> Result<usize, WriteError> {
        self.write(now, &[], |s, tx| {
            tx.remove.extend(s.trash.iter().map(|t| t.file.clone()));
            tx.remove_dirs
                .extend(s.trash_lists.iter().map(|t| t.dir.clone()));
            tx.purged.extend(s.trash.iter().map(|t| t.task.id.clone()));
            tx.purged
                .extend(s.trash_lists.iter().map(|t| format!("list:{}", t.id)));
            Ok(s.trash.len() + s.trash_lists.len())
        })
    }

    /// The finished tasks of list index `li` (recent and old), subtasks
    /// before their parents: deleting them in this order never meets a
    /// task the parent's cascade already took (agy 2차 #7). Read the
    /// finished file first ([`Store::load_done`]) for the old ones.
    #[must_use]
    pub fn finished_in(s: &Store, li: usize) -> Vec<String> {
        let mut v: Vec<(bool, String)> = s
            .all_tasks()
            .filter(|(l, _, t)| *l == li && t.done)
            .map(|(_, _, t)| (t.parent.is_none(), t.id.clone()))
            .collect();
        v.sort_by_key(|x| x.0);
        v.into_iter().map(|x| x.1).collect()
    }

    /// Finished tasks of a list (recent and old) to the trash.
    ///
    /// # Errors
    ///
    /// `NotFound` when `list` names no list, `ReadOnly` when it is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn clear_finished(&mut self, list: &str, now: i64) -> Result<usize, WriteError> {
        let lid = self
            .find_list(list)
            .map(|l| l.id.clone())
            .ok_or_else(|| WriteError::NotFound(list.into()))?;
        if let Some(li) = self.list_index(&lid) {
            self.ensure_done(li);
        }
        self.write(now, &[], |s, tx| {
            let li = s
                .list_index(&lid)
                .ok_or_else(|| WriteError::NotFound(lid.clone()))?;
            s.ensure_done(li);
            let ids = Self::finished_in(s, li);
            // An open subtask of a finished parent stays, at the top level:
            // the parent's delete would take it along unasked (agy 2차 #7).
            let stamp = s.stamp(now);
            let top = Self::end_key(&s.lists[li].list, true);
            let l = &mut s.lists[li].list;
            let open_kids: Vec<String> = ids
                .iter()
                .flat_map(|p| crate::tree::children(l, p))
                .collect();
            for t in l.items.iter_mut().filter(|t| open_kids.contains(&t.id)) {
                t.parent = None;
                t.order.clone_from(&top);
                t.updated.clone_from(&stamp);
            }
            if !open_kids.is_empty() {
                tx.touch(Key::List(s.lists[li].list.id.clone()));
            }
            for id in &ids {
                s.delete_in(id, now, tx)?;
            }
            Ok(ids.len())
        })
    }

    // ------------------------------------------------------------ lists

    /// Makes a list (with a tint not used yet when none is given); returns its id.
    ///
    /// # Errors
    ///
    /// `Usage` when the name is empty; `ReadOnly` when the store is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn list_add(
        &mut self,
        name: &str,
        tint: Option<&str>,
        now: i64,
    ) -> Result<String, WriteError> {
        self.list_add_as(None, name, tint, now)
    }

    /// [`Store::list_add`] with a given id (a sync that must make the same
    /// list on every PC). The default list's id makes the default list,
    /// with this name, and no other list. Fails when the id is taken.
    ///
    /// # Errors
    ///
    /// `Usage` when `id` is not a list id, the list exists already, or the name is empty; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn list_add_with_id(
        &mut self,
        id: &str,
        name: &str,
        now: i64,
    ) -> Result<String, WriteError> {
        if !crate::merge::valid_task_id(id) {
            return Err(WriteError::Usage(format!("not a list id: {id}")));
        }
        if self.list_index(id).is_some() || self.trash_lists.iter().any(|t| t.id == id) {
            return Err(WriteError::Usage(format!("list {id} is there already")));
        }
        if id == DEFAULT_LIST {
            let name = name.trim();
            if name.is_empty() {
                return Err(WriteError::Usage("a list needs a name".into()));
            }
            let old = std::mem::replace(&mut self.default_name, name.to_string());
            let r = self.write(now, &[], |s, tx| {
                s.default_list(now, tx);
                Ok(DEFAULT_LIST.to_string())
            });
            self.default_name = old;
            return r;
        }
        self.list_add_as(Some(id.to_string()), name, None, now)
    }

    fn list_add_as(
        &mut self,
        id: Option<String>,
        name: &str,
        tint: Option<&str>,
        now: i64,
    ) -> Result<String, WriteError> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(WriteError::Usage("a list needs a name".into()));
        }
        let tint = match tint {
            Some(t) => Some(
                glasslet_shell::tint::canonical(t)
                    .ok_or_else(|| WriteError::Usage(format!("unknown tint {t}")))?
                    .to_string(),
            ),
            None => None,
        };
        self.write(now, &[], |s, tx| {
            // A list from a sync leaves the default list unmade.
            if id.is_none() {
                s.default_list(now, tx);
            }
            let tint = tint.unwrap_or_else(|| {
                let used: Vec<&str> = s.lists.iter().map(|e| e.list.tint.as_str()).collect();
                glasslet_shell::tint::TINTS
                    .iter()
                    .find(|t| !used.contains(t))
                    .unwrap_or(&"forest")
                    .to_string()
            });
            let prev_order = s
                .lists
                .iter()
                .map(|e| e.list.order.as_str())
                .filter(|k| order::valid(k))
                .max()
                .map(str::to_string);
            let id = id.unwrap_or_else(|| glasslet_shell::id::new_at(now));
            let list = List {
                v: VERSION,
                id: id.clone(),
                name,
                tint,
                order: order::between(prev_order.as_deref(), None),
                updated: s.stamp(now),
                ..List::default()
            };
            s.lists.push(ListEntry {
                list,
                seen: Seen::default(),
                done: None,
                hidden: false,
            });
            tx.touch(Key::List(id.clone()));
            Ok(id)
        })
    }

    fn list_change(
        &mut self,
        list: &str,
        now: i64,
        f: impl FnOnce(&mut List) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let lid = self
            .find_list(list)
            .map(|l| l.id.clone())
            .ok_or_else(|| WriteError::NotFound(list.into()))?;
        self.write(now, &[&lid], |s, tx| {
            let li = s
                .list_index(&lid)
                .ok_or_else(|| WriteError::NotFound(lid.clone()))?;
            s.writable(li)?;
            let stamp = s.stamp(now);
            f(&mut s.lists[li].list)?;
            s.lists[li].list.updated = stamp;
            tx.touch(Key::List(lid.clone()));
            Ok(())
        })
    }

    /// Renames a list.
    ///
    /// # Errors
    ///
    /// `Usage` when the name is empty; `NotFound` when `list` names no list, `ReadOnly` when it is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn list_rename(&mut self, list: &str, name: &str, now: i64) -> Result<(), WriteError> {
        let name = name.trim().to_string();
        if name.is_empty() {
            return Err(WriteError::Usage("a list needs a name".into()));
        }
        self.list_change(list, now, |l| {
            l.name = name;
            Ok(())
        })
    }

    /// Sets a list's tint.
    ///
    /// # Errors
    ///
    /// `Usage` when `tint` is unknown; `NotFound` when `list` names no list, `ReadOnly` when it is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn list_tint(&mut self, list: &str, tint: &str, now: i64) -> Result<(), WriteError> {
        let t = glasslet_shell::tint::canonical(tint)
            .ok_or_else(|| WriteError::Usage(format!("unknown tint {tint}")))?
            .to_string();
        self.list_change(list, now, |l| {
            l.tint = t;
            Ok(())
        })
    }

    /// Moves a list to `place` in hand order.
    ///
    /// # Errors
    ///
    /// `NotFound` when `list` names no list, `ReadOnly` when it is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn list_reorder(&mut self, list: &str, place: &Place, now: i64) -> Result<(), WriteError> {
        let lid = self
            .find_list(list)
            .map(|l| l.id.clone())
            .ok_or_else(|| WriteError::NotFound(list.into()))?;
        self.write(now, &[&lid], |s, tx| {
            let li = s
                .list_index(&lid)
                .ok_or_else(|| WriteError::NotFound(lid.clone()))?;
            s.writable(li)?;
            let mut keys: Vec<(String, String)> = s
                .lists
                .iter()
                .map(|e| (e.list.id.clone(), e.list.order.clone()))
                .collect();
            keys.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            let k = if let Some(k) = key_for(&keys, &lid, place)? {
                k
            } else {
                // Bad or doubled keys: number the lists again first.
                for ((id, _), k) in keys.iter().zip(order::spread(keys.len())) {
                    if let Some(j) = s.list_index(id)
                        && !s.lists[j].read_only()
                        && s.lists[j].list.order != k
                    {
                        s.lists[j].list.order = k;
                        tx.touch(Key::List(id.clone()));
                    }
                }
                let keys: Vec<(String, String)> = keys
                    .iter()
                    .map(|(id, _)| {
                        (
                            id.clone(),
                            s.list(id).map(|l| l.order.clone()).unwrap_or_default(),
                        )
                    })
                    .collect();
                key_for(&keys, &lid, place)?.unwrap_or_default()
            };
            let stamp = s.stamp(now);
            let l = &mut s.lists[li].list;
            l.order = k;
            l.updated = stamp;
            tx.touch(Key::List(lid.clone()));
            Ok(())
        })
    }

    /// A whole list to the trash (not the default list).
    ///
    /// # Errors
    ///
    /// `Usage` when it is the last list; `NotFound` when `list` names no list, `ReadOnly` when it is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn list_remove(&mut self, list: &str, now: i64) -> Result<usize, WriteError> {
        let lid = self
            .find_list(list)
            .map(|l| l.id.clone())
            .ok_or_else(|| WriteError::NotFound(list.into()))?;
        if lid == DEFAULT_LIST {
            return Err(WriteError::Usage(
                "the default list cannot be deleted".into(),
            ));
        }
        self.write(now, &[&lid], |s, tx| {
            let li = s
                .list_index(&lid)
                .ok_or_else(|| WriteError::NotFound(lid.clone()))?;
            s.writable(li)?;
            let n = s.lists[li].list.items.iter().filter(|t| !t.done).count();
            let roots = s.roots().clone();
            let dir = free_name(&roots.trash(), &roots.trash().join(format!("list-{lid}")));
            let stamp = s.stamp(now);
            tx.trash_put.push((
                dir.join("deleted.json"),
                serde_json::to_string_pretty(
                    &serde_json::json!({"v": VERSION, "id": lid, "deleted_at": stamp}),
                )
                .unwrap_or_default()
                    + "\n",
            ));
            if roots.done_file(&lid).exists() {
                tx.renames
                    .push((roots.done_file(&lid), dir.join(format!("{lid}.done.json"))));
            }
            tx.renames
                .push((roots.list_file(&lid), dir.join(format!("{lid}.json"))));
            s.lists.remove(li);
            Ok(n)
        })
    }

    /// A list back from the trash.
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` when `list` names no list in the trash or several, `Usage` when the list is not in the trash or exists again; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn list_restore(&mut self, list: &str, now: i64) -> Result<(), WriteError> {
        let t = self.trash_list(list)?;
        self.write(now, &[], |s, tx| {
            if s.list_index(&t.id).is_some() {
                return Err(WriteError::Usage(format!(
                    "{} is not in the trash any more",
                    t.id
                )));
            }
            let roots = s.roots().clone();
            // `updated` moves: a restore is an edit (a sync without a base
            // tells it from an older copy by this), and the bytes change.
            let lp = t.dir.join(format!("{}.json", t.id));
            if let Ok(mut l) = std::fs::read_to_string(&lp)
                .map_err(|e| e.to_string())
                .and_then(|x| List::parse(&x))
                && l.v <= VERSION
            {
                l.updated = s.stamp(now);
                tx.trash_put.push((lp, l.to_text()));
            }
            let done = t.dir.join(format!("{}.done.json", t.id));
            // The list file last: until it is back, a done file alone is not shown.
            if done.exists() {
                tx.renames.push((done, roots.done_file(&t.id)));
            }
            tx.renames
                .push((t.dir.join(format!("{}.json", t.id)), roots.list_file(&t.id)));
            tx.remove_dirs.push(t.dir.clone());
            Ok(())
        })
    }

    /// A deleted list by id, name or id prefix; two matches are an error.
    /// The same list deleted twice (two folders) is one: the folder that has
    /// its list file, the newest.
    ///
    /// # Errors
    ///
    /// `NotFound` when `q` names no list in the trash, `Ambiguous` when it names several.
    pub fn trash_list(&self, q: &str) -> Result<TrashList, WriteError> {
        let exact: Vec<&TrashList> = self
            .trash_lists
            .iter()
            .filter(|t| t.id == q || t.name == q)
            .collect();
        let hits: Vec<&TrashList> = if exact.is_empty() {
            self.trash_lists
                .iter()
                .filter(|t| t.id.starts_with(q))
                .collect()
        } else {
            exact
        };
        let mut ids: Vec<&str> = hits.iter().map(|t| t.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        match ids.len() {
            0 => Err(WriteError::NotFound(q.into())),
            1 => Ok(hits
                .iter()
                .max_by_key(|t| {
                    (
                        t.dir.join(format!("{}.json", t.id)).exists(),
                        t.deleted_at.clone(),
                    )
                })
                .map_or_else(|| hits[0].clone(), |t| (*t).clone())),
            _ => Err(WriteError::Ambiguous(
                ids.iter().map(std::string::ToString::to_string).collect(),
            )),
        }
    }

    /// The list a task is in.
    #[must_use]
    pub fn list_of(&self, id: &str) -> Option<&List> {
        self.find(id).map(|(li, _)| &self.lists[li].list)
    }

    /// The local date today (in the store's zone).
    #[must_use]
    pub fn today(&self, now: i64) -> Date {
        self.zone.today(now)
    }

    /// A task's stored JSON (for undo and `show`).
    pub fn task_json(&self, id: &str) -> Option<Value> {
        self.get(id).map(Task::to_json)
    }
}
