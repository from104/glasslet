//! An in-memory Google Tasks server for tests: pages, a new etag and
//! `updated` on every write, failures at the k-th request, and the user in
//! Google's app at no request. Cloning shares the server (two PCs).
//!
//! Subtasks and order follow the reference: one level, no `previous` means
//! first, a task with subtasks cannot become one. Every insert or move
//! numbers the new siblings again *without* stamping them (the worst case:
//! a listing with `updatedMin` does not show their new positions).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use glasslet_shell::paths::DirLock;
use glasslet_todo_core::{Zone, model::ms_of};

use super::api::{Fields, GList, GTask, NOTES_MAX, Page, Spot, TErr, TITLE_MAX, TasksApi};

/// How the k-th request fails.
#[derive(Clone, Debug)]
pub enum Fail {
    /// Answers this error without doing anything.
    Before(TErr),
    /// Does the request, then the answer is lost (a crash or a cut line).
    After,
}

#[derive(Default)]
pub struct Server {
    pub lists: Vec<GList>,
    /// Every task ever made, by id, with its list (deleted ones stay, `deleted: true`).
    pub tasks: BTreeMap<String, (String, GTask)>,
    /// Server clock, ms; every write moves it on by one second.
    clock: i64,
    next: u64,
    /// Requests made, counted from 1.
    pub requests: usize,
    pub writes: usize,
    pub log: Vec<String>,
    pub fail: BTreeMap<usize, Fail>,
    /// Fails every request from this one on (a revoked token, a day of 503s).
    pub fail_from: Option<(usize, TErr)>,
    /// Page size `tasks.list` uses (Google's own is up to 100).
    pub page_size: usize,
    /// Todo's state folder: its lock must be free at every request.
    pub lock: Option<std::path::PathBuf>,
    /// Called inside every request.
    pub probe: Option<Box<dyn FnMut()>>,
    /// Items whose moves are refused (400), as Google refuses some.
    pub refuse_place: BTreeSet<String>,
}

fn bad(m: &str) -> TErr {
    TErr::Bad(400, m.into())
}

fn apply(t: &mut GTask, f: &Fields) {
    if let Some(x) = &f.title {
        t.title = x.chars().take(TITLE_MAX).collect();
    }
    if let Some(x) = &f.notes {
        t.notes = x.chars().take(NOTES_MAX).collect();
    }
    if let Some(d) = &f.due {
        t.due.clone_from(d);
    }
    if let Some(c) = f.completed {
        t.completed = c;
        t.hidden &= c;
    }
}

impl Server {
    fn id(&mut self, prefix: &str) -> String {
        self.next += 1;
        format!("{prefix}{:06}", self.next)
    }

    fn known(&self, list: &str) -> Result<(), TErr> {
        let found = self.lists.iter().any(|l| l.id == list);
        found.then_some(()).ok_or(TErr::NotFound)
    }

    fn find(&self, list: &str, id: &str) -> Result<GTask, TErr> {
        match self.tasks.get(id) {
            Some((l, t)) if l == list => Ok(t.clone()),
            _ => Err(TErr::NotFound),
        }
    }

    pub fn live(&self, list: &str) -> Vec<GTask> {
        let all = self.tasks.values();
        let live = all.filter(|(l, t)| l == list && !t.deleted);
        live.map(|(_, t)| t.clone()).collect()
    }

    /// Changes a task: a new etag and `updated`.
    pub fn edit(&mut self, id: &str, f: impl FnOnce(&mut GTask)) -> GTask {
        self.clock += 1000;
        self.next += 1;
        let t = &mut self.tasks.get_mut(id).unwrap().1;
        f(t);
        t.etag = format!("\"e{}\"", self.next);
        let now = Zone::utc().rfc3339(self.clock);
        t.updated = now.replace("+00:00", "Z");
        t.clone()
    }

    /// Puts a task at `at` in its list and numbers its new siblings again.
    fn put(&mut self, id: &str, at: &Spot) -> Result<(), TErr> {
        let mut live = self.live(&self.tasks[id].0);
        if let Some(p) = &at.parent {
            let parent = live.iter().find(|t| t.id == *p);
            let parent = parent.ok_or_else(|| bad("parent not found"))?;
            let has_kids = live.iter().any(|t| t.parent.as_deref() == Some(id));
            let taken = parent.parent.is_some() || (parent.completed && parent.hidden);
            if has_kids || taken || p == id {
                return Err(bad("one level of subtasks only"));
            }
        }
        live.retain(|t| t.id != id && t.parent == at.parent);
        live.sort_by(|a, b| (&a.position, &a.id).cmp(&(&b.position, &b.id)));
        let mut order: Vec<String> = live.into_iter().map(|t| t.id).collect();
        let after = |p: &String| order.iter().position(|x| x == p).map(|i| i + 1);
        let i = at.previous.as_ref().map_or(Some(0), after);
        order.insert(i.ok_or_else(|| bad("previous not found"))?, id.into());
        for (n, x) in order.iter().enumerate() {
            self.tasks.get_mut(x).unwrap().1.position = format!("{n:020}");
        }
        let t = &mut self.tasks.get_mut(id).unwrap().1;
        t.parent.clone_from(&at.parent);
        Ok(())
    }

    fn add(&mut self, list: &str, at: &Spot, f: impl FnOnce(&mut GTask)) -> Result<GTask, TErr> {
        let id = self.id("g");
        let t = GTask {
            id: id.clone(),
            ..GTask::default()
        };
        self.tasks.insert(id.clone(), (list.into(), t));
        self.edit(&id, f);
        if let Err(e) = self.put(&id, at) {
            self.tasks.remove(&id);
            return Err(e);
        }
        self.find(list, &id)
    }

    pub fn add_list(&mut self, title: &str) -> GList {
        let l = GList {
            id: self.id("L"),
            title: title.into(),
        };
        self.lists.push(l.clone());
        l
    }

    pub fn drop_list(&mut self, list: &str) {
        self.lists.retain(|l| l.id != list);
        self.tasks.retain(|_, (l, _)| l != list);
    }

    fn kids(&self, id: &str) -> Vec<String> {
        let all = self.tasks.values().map(|(_, t)| t);
        all.filter(|t| t.parent.as_deref() == Some(id) && !t.deleted)
            .map(|t| t.id.clone())
            .collect()
    }

    /// Deletes a task and its subtasks (as Google does).
    pub fn delete(&mut self, id: &str) {
        for k in self.kids(id).iter().map(String::as_str).chain([id]) {
            self.edit(k, |t| t.deleted = true);
        }
    }

    /// Moves a task to the top of another list; its subtasks go along.
    pub fn move_to(&mut self, id: &str, dest: &str) -> Result<GTask, TErr> {
        self.edit(id, |_| {});
        for k in self.kids(id).iter().map(String::as_str).chain([id]) {
            self.tasks.get_mut(k).unwrap().0 = dest.into();
        }
        self.put(id, &Spot::default())?;
        self.find(dest, id)
    }

    /// The user in Google's app adds a task at the top.
    pub fn user_add(&mut self, list: &str, title: &str) -> String {
        let made = self.add(list, &Spot::default(), |t| t.title = title.into());
        made.unwrap().id
    }

    /// The user drags a task under `parent`, after `previous` (`None`: first).
    pub fn user_place(&mut self, id: &str, parent: Option<&str>, previous: Option<&str>) {
        let (parent, previous) = (parent.map(String::from), previous.map(String::from));
        self.edit(id, |_| {});
        self.put(id, &Spot { parent, previous }).unwrap();
    }

    /// Titles of a list's live items, sorted (a twin shows twice).
    pub fn titles(&self, list: &str) -> Vec<String> {
        let mut v: Vec<String> = self.live(list).into_iter().map(|t| t.title).collect();
        v.sort();
        v
    }

    /// Live open tasks of a list in Google's order: titles, subtasks as `"  title"`.
    pub fn outline(&self, list: &str) -> Vec<String> {
        let mut live = self.live(list);
        live.retain(|t| !t.completed);
        live.sort_by(|a, b| (&a.position, &a.id).cmp(&(&b.position, &b.id)));
        let mut out = Vec::new();
        for p in live.iter().filter(|t| t.parent.is_none()) {
            out.push(p.title.clone());
            let kids = live.iter().filter(|t| t.parent.as_ref() == Some(&p.id));
            out.extend(kids.map(|t| format!("  {}", t.title)));
        }
        out
    }

    /// Ids of the lists with this name (any case, spaces around left out).
    pub fn lists_named(&self, title: &str) -> Vec<String> {
        let same = |l: &&GList| l.title.trim().eq_ignore_ascii_case(title);
        let found = self.lists.iter().filter(same);
        found.map(|l| l.id.clone()).collect()
    }

    /// Every request fails with `e`, from the n-th next one on.
    pub fn fail_after(&mut self, n: usize, e: TErr) {
        self.fail_from = Some((self.requests + n, e));
    }
}

#[derive(Clone)]
pub struct FakeTasks(pub Rc<RefCell<Server>>);

impl FakeTasks {
    /// An account's server; its ids start at `n` (Google's ids are unique).
    pub fn numbered_from(n: u64) -> FakeTasks {
        FakeTasks(Rc::new(RefCell::new(Server {
            clock: 1_796_000_000_000,
            page_size: 100,
            next: n,
            ..Server::default()
        })))
    }

    /// One request: counts it, applies the failure plan, does `act`.
    fn call<T>(
        &self,
        what: String,
        write: bool,
        act: impl FnOnce(&mut Server) -> Result<T, TErr>,
    ) -> Result<T, TErr> {
        let mut probe = self.0.borrow_mut().probe.take();
        if let Some(p) = probe.as_mut() {
            p();
        }
        let mut s = self.0.borrow_mut();
        s.probe = probe;
        if let Some(dir) = &s.lock {
            let lock = DirLock::try_acquire_for(dir, Duration::ZERO);
            assert!(matches!(lock, Ok(Some(_))), "Todo's lock held: {what}");
        }
        s.requests += 1;
        s.writes += usize::from(write);
        s.log.push(what);
        let n = s.requests;
        if let Some((from, e)) = &s.fail_from
            && n >= *from
        {
            return Err(e.clone());
        }
        match s.fail.remove(&n) {
            Some(Fail::Before(e)) => Err(e),
            Some(Fail::After) => {
                act(&mut s)?;
                Err(TErr::Net("lost".into()))
            }
            None => act(&mut s),
        }
    }
}

impl TasksApi for FakeTasks {
    fn tasklists(&mut self) -> Result<Vec<GList>, TErr> {
        self.call("tasklists".into(), false, |s| Ok(s.lists.clone()))
    }

    fn insert_tasklist(&mut self, title: &str) -> Result<GList, TErr> {
        self.call(format!("insert_tasklist {title}"), true, |s| {
            Ok(s.add_list(title))
        })
    }

    fn delete_tasklist(&mut self, list: &str) -> Result<(), TErr> {
        self.call(format!("delete_tasklist {list}"), true, |s| {
            s.known(list)?;
            s.drop_list(list);
            Ok(())
        })
    }

    fn list(&mut self, list: &str, min: Option<&str>, page: Option<&str>) -> Result<Page, TErr> {
        self.call(format!("list {list} {}", min.unwrap_or("-")), false, |s| {
            s.known(list)?;
            let min = ms_of(min);
            // The mirror always asks with showCompleted, showHidden and showDeleted.
            let all = s.tasks.values().filter(|(l, _)| l == list).map(|(_, t)| t);
            let fresh = |t: &&GTask| min.is_none() || ms_of(Some(&t.updated)) >= min;
            let start = page.map_or(0, |p| p.parse().unwrap());
            let rest = all.filter(fresh).skip(start).cloned();
            let mut items: Vec<GTask> = rest.take(s.page_size + 1).collect();
            let next = (items.len() > s.page_size).then(|| (start + s.page_size).to_string());
            items.truncate(s.page_size);
            Ok(Page { items, next })
        })
    }

    fn get(&mut self, list: &str, id: &str) -> Result<GTask, TErr> {
        self.call(format!("get {id}"), false, |s| s.find(list, id))
    }

    fn insert(&mut self, list: &str, f: &Fields, at: &Spot) -> Result<GTask, TErr> {
        let what = format!("insert {}", f.title.as_deref().unwrap_or(""));
        self.call(what, true, |s| {
            s.known(list)?;
            s.add(list, at, |t| apply(t, f))
        })
    }

    fn patch(&mut self, list: &str, id: &str, f: &Fields) -> Result<GTask, TErr> {
        self.call(format!("patch {id} {f:?}"), true, |s| {
            s.find(list, id)?;
            Ok(s.edit(id, |t| apply(t, f)))
        })
    }

    fn delete(&mut self, list: &str, id: &str) -> Result<(), TErr> {
        self.call(format!("delete {id}"), true, |s| {
            if s.find(list, id).is_ok() {
                s.delete(id);
            }
            Ok(())
        })
    }

    fn move_to(&mut self, list: &str, id: &str, dest: &str) -> Result<GTask, TErr> {
        self.call(format!("move {id} {dest}"), true, |s| {
            s.known(dest)?;
            s.find(list, id)?;
            s.move_to(id, dest)
        })
    }

    fn place(&mut self, list: &str, id: &str, at: &Spot) -> Result<GTask, TErr> {
        let what = format!("place {id} {:?} {:?}", at.parent, at.previous);
        self.call(what, true, |s| {
            if s.find(list, id)?.deleted {
                return Err(TErr::NotFound);
            }
            if s.refuse_place.contains(id) {
                return Err(bad("refused"));
            }
            s.put(id, at)?;
            Ok(s.edit(id, |_| {}))
        })
    }
}
