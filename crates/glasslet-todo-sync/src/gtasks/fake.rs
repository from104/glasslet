//! An in-memory Google Tasks server for tests: pages, the `show*` rules,
//! a new etag on every write, server `updated` stamps, failures at the
//! k-th request, and "the user in Google's app" helpers that cost no
//! request. Cloning shares the server (two PCs, one account).
//!
//! Subtasks and order follow the reference: one level, `previous` left out
//! means first, a task with subtasks cannot become one. Every insert or
//! move numbers the new siblings again *without* stamping them (the worst
//! case: a listing with `updatedMin` does not show their new positions).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use super::api::{Fields, GList, GTask, Origin, Page, Spot, TErr, TasksApi};

/// How the k-th request fails.
#[derive(Clone, Debug, PartialEq)]
pub enum Fail {
    /// Answers this error without doing anything.
    Before(TErr),
    /// Does the request, then the answer is lost (a crash or a cut line).
    After,
}

#[derive(Clone, Debug, Default)]
pub struct FTask {
    pub t: GTask,
    pub list: String,
}

#[derive(Default)]
pub struct Server {
    pub lists: Vec<GList>,
    /// Every task ever made, by id (deleted ones stay, `deleted: true`).
    pub tasks: BTreeMap<String, FTask>,
    /// Server clock, ms; every write moves it on by one second.
    pub clock: i64,
    next: u64,
    /// Requests made, counted from 1.
    pub requests: usize,
    /// Write requests (insert, patch, delete, move, `insert_tasklist`, `delete_tasklist`).
    pub writes: usize,
    pub log: Vec<String>,
    pub fail: BTreeMap<usize, Fail>,
    /// Fails every request from this one on (a revoked token, a day of 503s).
    pub fail_from: Option<(usize, TErr)>,
    /// Page size `tasks.list` uses (Google's own is up to 100).
    pub page_size: usize,
    /// `tasks.get` of a deleted task answers 404 instead of `deleted: true`.
    pub get_deleted_404: bool,
    /// Called inside every request (a test takes Todo's lock here).
    pub probe: Option<Box<dyn FnMut()>>,
    /// Items whose moves are refused (400), as Google refuses some.
    pub refuse_place: std::collections::BTreeSet<String>,
}

#[derive(Clone)]
pub struct FakeTasks(pub Rc<RefCell<Server>>);

impl Default for FakeTasks {
    fn default() -> Self {
        Self::new()
    }
}

fn rfc(ms: i64) -> String {
    glasslet_todo_core::time::Zone::utc()
        .rfc3339(ms)
        .replace("+00:00", "Z")
}

impl FakeTasks {
    #[must_use]
    pub fn new() -> FakeTasks {
        FakeTasks(Rc::new(RefCell::new(Server {
            clock: 1_796_000_000_000,
            page_size: 100,
            ..Server::default()
        })))
    }

    /// Another account's server: its ids start at `n`, so two fakes never
    /// share one (Google's ids are unique).
    #[must_use]
    pub fn numbered_from(self, n: u64) -> FakeTasks {
        self.0.borrow_mut().next = n;
        self
    }

    fn id(s: &mut Server, p: &str) -> String {
        s.next += 1;
        format!("{p}{:06}", s.next)
    }

    fn stamp(s: &mut Server, t: &mut GTask) {
        s.clock += 1000;
        s.next += 1;
        t.etag = format!("\"e{}\"", s.next);
        t.updated = rfc(s.clock);
    }

    /// Counts a request and applies the failure plan. `Ok(true)`: answer lost after doing it.
    fn begin(&self, what: String, write: bool) -> Result<bool, TErr> {
        let mut probe = self.0.borrow_mut().probe.take();
        if let Some(p) = probe.as_mut() {
            p();
        }
        let mut s = self.0.borrow_mut();
        s.probe = probe;
        s.requests += 1;
        if write {
            s.writes += 1;
        }
        let n = s.requests;
        s.log.push(what);
        if let Some((from, e)) = &s.fail_from
            && n >= *from
        {
            return Err(e.clone());
        }
        match s.fail.remove(&n) {
            Some(Fail::Before(e)) => Err(e),
            Some(Fail::After) => Ok(true),
            None => Ok(false),
        }
    }

    fn end<T>(dropped: bool, v: T) -> Result<T, TErr> {
        if dropped {
            Err(TErr::Net("connection lost".into()))
        } else {
            Ok(v)
        }
    }

    fn bad(m: &str) -> TErr {
        TErr::Bad(400, m.into())
    }

    /// Puts `id` (already in `list`) at `at` and numbers its new siblings again.
    fn put(s: &mut Server, list: &str, id: &str, at: &Spot) -> Result<(), TErr> {
        let live = |s: &Server, x: &str| {
            s.tasks
                .get(x)
                .filter(|f| f.list == list && !f.t.deleted)
                .map(|f| f.t.clone())
        };
        if let Some(p) = &at.parent {
            let Some(pt) = live(s, p) else {
                return Err(Self::bad("parent not found"));
            };
            if pt.parent.is_some() || p == id || (pt.completed && pt.hidden) {
                return Err(Self::bad("that task cannot be a parent"));
            }
            if s.tasks
                .values()
                .any(|f| f.list == list && !f.t.deleted && f.t.parent.as_deref() == Some(id))
            {
                return Err(Self::bad("a task with subtasks cannot become a subtask"));
            }
        }
        let mut sib: Vec<(String, String)> = s
            .tasks
            .values()
            .filter(|f| f.list == list && !f.t.deleted && f.t.id != id && f.t.parent == at.parent)
            .map(|f| (f.t.position.clone(), f.t.id.clone()))
            .collect();
        sib.sort();
        let i = match &at.previous {
            Some(p) => {
                sib.iter()
                    .position(|x| x.1 == *p)
                    .ok_or_else(|| Self::bad("previous not found"))?
                    + 1
            }
            None => 0,
        };
        sib.insert(i, (String::new(), id.to_string()));
        for (n, (_, x)) in sib.iter().enumerate() {
            if let Some(f) = s.tasks.get_mut(x) {
                f.t.position = format!("{n:020}");
            }
        }
        if let Some(f) = s.tasks.get_mut(id) {
            f.t.parent.clone_from(&at.parent);
        }
        Ok(())
    }

    /// Deletes a task and its subtasks (as Google does).
    fn delete_with_kids(s: &mut Server, id: &str) {
        let kids: Vec<String> = s
            .tasks
            .values()
            .filter(|f| f.t.parent.as_deref() == Some(id) && !f.t.deleted)
            .map(|f| f.t.id.clone())
            .collect();
        for k in kids.iter().map(String::as_str).chain([id]) {
            let mut t = s.tasks[k].t.clone();
            t.deleted = true;
            Self::stamp(s, &mut t);
            s.tasks.get_mut(k).unwrap().t = t;
        }
    }

    fn apply(t: &mut GTask, f: &Fields) {
        if let Some(x) = &f.title {
            t.title = x.chars().take(super::api::TITLE_MAX).collect();
        }
        if let Some(x) = &f.notes {
            t.notes = x.chars().take(super::api::NOTES_MAX).collect();
        }
        if let Some(d) = &f.due {
            t.due.clone_from(d);
        }
        if let Some(c) = f.completed {
            t.completed = c;
            if !c {
                t.hidden = false;
            }
        }
    }

    // ---------------------------------------------- the user in Google's app

    #[must_use]
    pub fn user_list(&self, title: &str) -> String {
        let mut s = self.0.borrow_mut();
        let id = Self::id(&mut s, "L");
        s.lists.push(GList {
            id: id.clone(),
            title: title.into(),
        });
        id
    }

    /// Adds a task, as the user would.
    ///
    /// # Panics
    ///
    /// Panics when the fake server refuses the placement (a test setup error).
    pub fn user_add(&self, list: &str, title: &str, due: Option<&str>) -> String {
        let mut s = self.0.borrow_mut();
        let id = Self::id(&mut s, "g");
        let mut t = GTask {
            id: id.clone(),
            title: title.into(),
            due: due.map(str::to_string),
            ..GTask::default()
        };
        Self::stamp(&mut s, &mut t);
        s.tasks.insert(
            id.clone(),
            FTask {
                t,
                list: list.into(),
            },
        );
        Self::put(&mut s, list, &id, &Spot::default()).unwrap();
        id
    }

    /// Adds a subtask at the end of `parent`'s subtasks.
    #[must_use]
    pub fn user_add_under(&self, list: &str, parent: &str, title: &str) -> String {
        let prev = self
            .live(list)
            .into_iter()
            .filter(|t| t.parent.as_deref() == Some(parent))
            .max_by(|a, b| a.position.cmp(&b.position))
            .map(|t| t.id);
        let id = self.user_add(list, title, None);
        self.user_place(&id, Some(parent), prev.as_deref());
        id
    }

    /// Drags a task under `parent` (`None`: top level), after `previous` (`None`: first).
    ///
    /// # Panics
    ///
    /// Panics when the place is refused (a test setup error).
    pub fn user_place(&self, id: &str, parent: Option<&str>, previous: Option<&str>) {
        self.user_edit(id, |_| {});
        let mut s = self.0.borrow_mut();
        let list = s.tasks[id].list.clone();
        Self::put(
            &mut s,
            &list,
            id,
            &Spot {
                parent: parent.map(str::to_string),
                previous: previous.map(str::to_string),
            },
        )
        .unwrap();
    }

    /// Edits a task, as the user would.
    ///
    /// # Panics
    ///
    /// Panics when the task does not exist.
    pub fn user_edit(&self, id: &str, f: impl FnOnce(&mut GTask)) {
        let mut s = self.0.borrow_mut();
        let mut t = s.tasks[id].t.clone();
        f(&mut t);
        Self::stamp(&mut s, &mut t);
        s.tasks.get_mut(id).unwrap().t = t;
    }

    pub fn user_delete(&self, id: &str) {
        Self::delete_with_kids(&mut self.0.borrow_mut(), id);
    }

    /// Moves a task to another list, as the user would.
    ///
    /// # Panics
    ///
    /// Panics when the task does not exist or the place is refused.
    pub fn user_move(&self, id: &str, dest: &str) {
        self.user_edit(id, |_| {});
        let mut s = self.0.borrow_mut();
        s.tasks.get_mut(id).unwrap().list = dest.into();
        Self::put(&mut s, dest, id, &Spot::default()).unwrap();
    }

    /// "Clear completed": finished tasks become hidden.
    pub fn user_clear_completed(&self, list: &str) {
        let ids: Vec<String> = self
            .0
            .borrow()
            .tasks
            .values()
            .filter(|f| f.list == list && f.t.completed && !f.t.deleted)
            .map(|f| f.t.id.clone())
            .collect();
        for id in ids {
            self.user_edit(&id, |t| t.hidden = true);
        }
    }

    pub fn user_delete_list(&self, list: &str) {
        let mut s = self.0.borrow_mut();
        s.lists.retain(|l| l.id != list);
        s.tasks.retain(|_, f| f.list != list);
    }

    /// Forgets a deleted task (Google no longer shows it at all).
    pub fn forget(&self, id: &str) {
        self.0.borrow_mut().tasks.remove(id);
    }

    // ---------------------------------------------------------- looking

    /// Live (not deleted) tasks of a list: (id, title).
    #[must_use]
    pub fn live(&self, list: &str) -> Vec<GTask> {
        self.0
            .borrow()
            .tasks
            .values()
            .filter(|f| f.list == list && !f.t.deleted)
            .map(|f| f.t.clone())
            .collect()
    }

    /// Live open tasks of a list in Google's order: titles, subtasks as `"  title"`.
    #[must_use]
    pub fn outline(&self, list: &str) -> Vec<String> {
        let mut live: Vec<GTask> = self
            .live(list)
            .into_iter()
            .filter(|t| !t.completed)
            .collect();
        live.sort_by(|a, b| a.position.cmp(&b.position).then(a.id.cmp(&b.id)));
        let mut out = Vec::new();
        for p in live.iter().filter(|t| t.parent.is_none()) {
            out.push(p.title.clone());
            out.extend(
                live.iter()
                    .filter(|t| t.parent.as_deref() == Some(&p.id))
                    .map(|t| format!("  {}", t.title)),
            );
        }
        out
    }

    #[must_use]
    pub fn task(&self, id: &str) -> GTask {
        self.0.borrow().tasks[id].t.clone()
    }

    #[must_use]
    pub fn list_of(&self, id: &str) -> String {
        self.0.borrow().tasks[id].list.clone()
    }

    #[must_use]
    pub fn list_named(&self, title: &str) -> Option<String> {
        self.0
            .borrow()
            .lists
            .iter()
            .find(|l| l.title == title)
            .map(|l| l.id.clone())
    }

    #[must_use]
    pub fn writes(&self) -> usize {
        self.0.borrow().writes
    }

    #[must_use]
    pub fn requests(&self) -> usize {
        self.0.borrow().requests
    }

    pub fn fail_at(&self, n: usize, f: Fail) {
        self.0.borrow_mut().fail.insert(n, f);
    }
}

impl TasksApi for FakeTasks {
    fn tasklists(&mut self) -> Result<Vec<GList>, TErr> {
        let dropped = self.begin("tasklists".into(), false)?;
        let v = self.0.borrow().lists.clone();
        Self::end(dropped, v)
    }

    fn insert_tasklist(&mut self, title: &str) -> Result<GList, TErr> {
        let dropped = self.begin(format!("insert_tasklist {title}"), true)?;
        let mut s = self.0.borrow_mut();
        let id = Self::id(&mut s, "L");
        let l = GList {
            id,
            title: title.into(),
        };
        s.lists.push(l.clone());
        Self::end(dropped, l)
    }

    fn delete_tasklist(&mut self, list: &str) -> Result<(), TErr> {
        let dropped = self.begin(format!("delete_tasklist {list}"), true)?;
        let mut s = self.0.borrow_mut();
        if !s.lists.iter().any(|l| l.id == list) {
            return Err(TErr::NotFound);
        }
        s.lists.retain(|l| l.id != list);
        s.tasks.retain(|_, f| f.list != list);
        Self::end(dropped, ())
    }

    fn list(
        &mut self,
        list: &str,
        updated_min: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, TErr> {
        let dropped = self.begin(format!("list {list} {}", updated_min.unwrap_or("-")), false)?;
        let s = self.0.borrow();
        if !s.lists.iter().any(|l| l.id == list) {
            return Err(TErr::NotFound);
        }
        let min = updated_min.and_then(|m| glasslet_todo_core::model::ms_of(Some(m)));
        // The mirror always asks with showCompleted, showHidden and showDeleted.
        let all: Vec<GTask> = s
            .tasks
            .values()
            .filter(|f| f.list == list && f.t.origin == Origin::Own)
            .filter(|f| {
                min.is_none_or(|m| {
                    glasslet_todo_core::model::ms_of(Some(&f.t.updated)).unwrap_or(0) >= m
                })
            })
            .map(|f| f.t.clone())
            .collect();
        let start: usize = page.and_then(|p| p.parse().ok()).unwrap_or(0);
        let end = (start + s.page_size).min(all.len());
        let next = (end < all.len()).then(|| end.to_string());
        Self::end(
            dropped,
            Page {
                items: all[start.min(all.len())..end].to_vec(),
                next,
            },
        )
    }

    fn get(&mut self, list: &str, id: &str) -> Result<GTask, TErr> {
        let dropped = self.begin(format!("get {id}"), false)?;
        let s = self.0.borrow();
        match s.tasks.get(id) {
            Some(f) if f.list == list && !(f.t.deleted && s.get_deleted_404) => {
                Self::end(dropped, f.t.clone())
            }
            _ => Err(TErr::NotFound),
        }
    }

    fn insert(&mut self, list: &str, f: &Fields, at: &Spot) -> Result<GTask, TErr> {
        let dropped = self.begin(format!("insert {}", f.title.as_deref().unwrap_or("")), true)?;
        let mut s = self.0.borrow_mut();
        if !s.lists.iter().any(|l| l.id == list) {
            return Err(TErr::NotFound);
        }
        let id = Self::id(&mut s, "g");
        let mut t = GTask {
            id: id.clone(),
            ..GTask::default()
        };
        Self::apply(&mut t, f);
        Self::stamp(&mut s, &mut t);
        s.tasks.insert(
            id.clone(),
            FTask {
                t,
                list: list.into(),
            },
        );
        if let Err(e) = Self::put(&mut s, list, &id, at) {
            s.tasks.remove(&id);
            return Err(e);
        }
        let t = s.tasks[&id].t.clone();
        Self::end(dropped, t)
    }

    fn patch(&mut self, list: &str, id: &str, f: &Fields) -> Result<GTask, TErr> {
        let dropped = self.begin(format!("patch {id} {f:?}"), true)?;
        let mut s = self.0.borrow_mut();
        let Some(mut t) = s
            .tasks
            .get(id)
            .filter(|x| x.list == list)
            .map(|x| x.t.clone())
        else {
            return Err(TErr::NotFound);
        };
        Self::apply(&mut t, f);
        Self::stamp(&mut s, &mut t);
        s.tasks.get_mut(id).unwrap().t = t.clone();
        Self::end(dropped, t)
    }

    fn delete(&mut self, list: &str, id: &str) -> Result<(), TErr> {
        let dropped = self.begin(format!("delete {id}"), true)?;
        let mut s = self.0.borrow_mut();
        if s.tasks.get(id).is_none_or(|x| x.list != list) {
            return Self::end(dropped, ());
        }
        Self::delete_with_kids(&mut s, id);
        Self::end(dropped, ())
    }

    fn move_to(&mut self, list: &str, id: &str, dest: &str) -> Result<GTask, TErr> {
        let dropped = self.begin(format!("move {id} {dest}"), true)?;
        let mut s = self.0.borrow_mut();
        if !s.lists.iter().any(|l| l.id == dest) {
            return Err(TErr::NotFound);
        }
        let Some(mut t) = s
            .tasks
            .get(id)
            .filter(|x| x.list == list)
            .map(|x| x.t.clone())
        else {
            return Err(TErr::NotFound);
        };
        Self::stamp(&mut s, &mut t);
        let f = s.tasks.get_mut(id).unwrap();
        f.t = t;
        f.list = dest.into();
        // Its subtasks go along.
        let kids: Vec<String> = s
            .tasks
            .values()
            .filter(|f| f.t.parent.as_deref() == Some(id))
            .map(|f| f.t.id.clone())
            .collect();
        for k in kids {
            s.tasks.get_mut(&k).unwrap().list = dest.into();
        }
        let top = Spot::default();
        Self::put(&mut s, dest, id, &top)?;
        let t = s.tasks[id].t.clone();
        Self::end(dropped, t)
    }

    fn place(&mut self, list: &str, id: &str, at: &Spot) -> Result<GTask, TErr> {
        let dropped = self.begin(
            format!("place {id} {:?} {:?}", at.parent, at.previous),
            true,
        )?;
        let mut s = self.0.borrow_mut();
        let Some(mut t) = s
            .tasks
            .get(id)
            .filter(|x| x.list == list && !x.t.deleted)
            .map(|x| x.t.clone())
        else {
            return Err(TErr::NotFound);
        };
        if s.refuse_place.contains(id) {
            return Err(Self::bad("refused"));
        }
        Self::put(&mut s, list, id, at)?;
        t.parent.clone_from(&s.tasks[id].t.parent);
        t.position.clone_from(&s.tasks[id].t.position);
        Self::stamp(&mut s, &mut t);
        s.tasks.get_mut(id).unwrap().t = t.clone();
        Self::end(dropped, t)
    }
}
