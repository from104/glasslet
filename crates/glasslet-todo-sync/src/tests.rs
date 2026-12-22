//! The engine against a fake Drive, with two or three PCs as temporary
//! folders (TODO-SYNC-DESIGN §15). No network, no Google account.
//! Times are minutes after [`NOW`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use glasslet_drive::fake::Fake;
use glasslet_drive::remote::{RFile, Remote};
use glasslet_google::http::NetError;
use glasslet_shell::paths::DirLock;
use glasslet_todo_core::store::DAY_MS;
use glasslet_todo_core::{Change, Due, Expect, NewTask, Place, Remind, Repeat, RepeatFrom};
use glasslet_todo_core::{Roots, Store, Task, Zone};

use crate::engine::{self, Opts, Report};
use crate::gtasks::fake::FakeTasks;
use crate::state::State;

pub(crate) const NOW: i64 = 1_796_000_000_000;
pub(crate) const DAY: i64 = 24 * 60;
const TASKS: &str = "todo/lists/tasks.json";

pub(crate) fn at(min: i64) -> i64 {
    NOW + min * 60_000
}

/// A temporary folder.
pub(crate) struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Temp {
        let name = format!("glasslet-todo-sync-{}", glasslet_shell::id::new());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A PC, the Drive and the Google Tasks it talks to.
pub(crate) struct Pc {
    pub base: Temp,
    pub roots: Roots,
    pub st: State,
    pub dir: PathBuf,
    pub account: String,
    pub d: Fake,
    pub g: FakeTasks,
}

impl Pc {
    pub fn new() -> Pc {
        let base = Temp::new();
        Pc {
            roots: Roots::under(&base.0),
            st: State::default(),
            dir: base.0.join("state/todo"),
            base,
            account: "me@example.com".into(),
            d: Fake::new(),
            g: FakeTasks::numbered_from(0),
        }
    }
    /// Another PC on the same Drive and Google Tasks.
    pub fn beside(&self) -> Pc {
        Pc {
            d: self.d.clone(),
            g: self.g.clone(),
            ..Pc::new()
        }
    }

    fn opts(&self, min: i64) -> Opts {
        Opts {
            now: at(min),
            account: self.account.clone(),
            allow_deletes: false,
            join_account: false,
            server_now: None,
            lock_wait: Duration::from_millis(500),
            state_dir: self.dir.clone(),
            backup_root: self.base.0.join("backup"),
            crash_after: None,
        }
    }
    fn sync_on(&mut self, r: &mut dyn Remote, o: &Opts) -> Report {
        let dir = self.dir.clone();
        let mut save = |s: &State| s.save(&dir).unwrap();
        engine::sync(&self.roots, &mut self.st, &mut save, r, o)
    }
    fn sync_with(&mut self, min: i64, set: impl FnOnce(&mut Opts)) -> Report {
        let mut o = self.opts(min);
        set(&mut o);
        self.sync_on(&mut self.d.clone(), &o)
    }
    fn sync(&mut self, min: i64) -> Report {
        self.sync_with(min, |_| {})
    }
    /// A Drive round that must end well.
    pub fn drive(&mut self, min: i64) -> Report {
        let r = self.sync(min);
        assert!(r.ok(), "{r:?}");
        r
    }
    /// A sync whose Drive requests fail from the k-th on.
    fn sync_cut(&mut self, k: usize, min: i64) -> Report {
        let from = self.d.0.borrow().calls + k;
        self.d.0.borrow_mut().fail_at = Some(from);
        let r = self.sync(min);
        self.d.0.borrow_mut().fail_at = None;
        r
    }
    /// A sync through a [`Spy`].
    fn spied<'a>(&mut self, min: i64, set: impl FnOnce(&mut Spy<'a>)) -> Report {
        let mut spy = Spy {
            inner: self.d.clone(),
            lock: self.roots.state.clone(),
            ..Spy::default()
        };
        set(&mut spy);
        self.sync_on(&mut spy, &self.opts(min))
    }

    pub fn store(&self) -> Store {
        Store::load_all(self.roots.clone())
    }
    pub fn create(&self, list: Option<&str>, t: NewTask) -> String {
        let list = list.filter(|l| *l != "tasks"); // made with its first task
        self.store().create(list, t, NOW).unwrap()
    }
    pub fn add_to(&self, list: &str, title: &str) -> String {
        let t = NewTask {
            title: title.into(),
            ..NewTask::default()
        };
        self.create(Some(list), t)
    }
    pub fn add(&self, title: &str) -> String {
        self.add_to("tasks", title)
    }
    /// t0, t1, ...
    pub fn add_many(&self, n: usize) -> Vec<String> {
        (0..n).map(|i| self.add(&format!("t{i}"))).collect()
    }
    pub fn add_daily(&self, list: &str, title: &str, due: &str) -> String {
        let rule = glasslet_cal_core::rule::Rule::parse("FREQ=DAILY").unwrap();
        let t = NewTask {
            title: title.into(),
            due: Due::parse(due),
            repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
            ..NewTask::default()
        };
        self.create(Some(list), t)
    }
    pub fn list(&self, name: &str) -> String {
        self.store().list_add(name, None, NOW).unwrap()
    }
    pub fn edit(&self, id: &str, min: i64, set: impl FnOnce(&mut Change)) {
        let mut ch = Change::default();
        set(&mut ch);
        self.store().edit(id, &ch, at(min)).unwrap();
    }
    pub fn rename(&self, id: &str, title: &str, min: i64) {
        self.edit(id, min, |c| c.title = Some(title.into()));
    }
    pub fn annotate(&self, id: &str, note: &str, min: i64) {
        self.edit(id, min, |c| c.note = Some(note.into()));
    }
    pub fn done(&self, id: &str, min: i64) {
        assert!(self.store().done(id, Expect::Any, at(min)).unwrap());
    }
    pub fn place(&self, id: &str, parent: Option<&str>, place: &Place, min: i64) {
        let r = self.store().set_parent(id, parent, place, at(min));
        r.unwrap();
    }

    pub fn task(&self, id: &str) -> Task {
        self.store().get(id).unwrap().clone()
    }
    pub fn has(&self, id: &str) -> bool {
        self.store().get(id).is_some()
    }
    pub fn has_list(&self, list: &str) -> bool {
        self.store().list(list).is_some()
    }
    pub fn list_of(&self, id: &str) -> String {
        let s = self.store();
        s.lists[s.find(id).unwrap().0].list.id.clone()
    }
    /// Live tasks by id, with their lists.
    fn tasks(&self) -> BTreeMap<String, (String, Task)> {
        let s = self.store();
        let row = |li: usize, t: &Task| (s.lists[li].list.id.clone(), t.clone());
        let all = s.all_tasks();
        all.map(|(li, _, t)| (t.id.clone(), row(li, t))).collect()
    }
    fn trash(&self) -> BTreeSet<String> {
        let s = self.store();
        s.trash.iter().map(|t| t.task.id.clone()).collect()
    }
    /// The losers of merges, kept in the trash.
    pub fn conflicts(&self) -> String {
        texts(&self.roots.trash().join("conflicts"))
    }

    /// Names of Todo's documents on Drive.
    fn names(&self) -> BTreeSet<String> {
        let d = self.d.0.borrow();
        let todo = |f: &&RFile| f.props.get("k").is_some_and(|k| k.starts_with("todo-"));
        let all = d.files.values().map(|(f, _)| f).filter(todo);
        all.map(|f| f.name.clone()).collect()
    }
    fn doc(&self, name: &str) -> (RFile, String) {
        let d = self.d.0.borrow();
        let mut all = d.files.values();
        all.find(|(f, _)| f.name == name).unwrap().clone()
    }
    pub fn put_doc(&self, name: &str, kind: &str, text: &str) {
        let props = [("k".to_string(), kind.to_string())].into();
        self.d.clone().create(name, &props, text).unwrap();
    }
    /// Files marked as twins of another.
    fn dups(&self) -> usize {
        let d = self.d.0.borrow();
        let all = d.files.values();
        all.filter(|(f, _)| f.props.contains_key("dup")).count()
    }
}

/// Every text under a folder.
fn texts(dir: &std::path::Path) -> String {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    files
        .map(|e| match e.path() {
            p if p.is_dir() => texts(&p),
            p => std::fs::read_to_string(p).unwrap_or_default(),
        })
        .collect()
}

fn list_doc(list: &str) -> String {
    format!("todo/lists/{list}.json")
}

pub(crate) fn two() -> (Pc, Pc) {
    let a = Pc::new();
    let b = a.beside();
    (a, b)
}

/// Syncs every PC until a round changes nothing: they hold the same.
fn settle<const N: usize>(mut pcs: [&mut Pc; N], min: i64) {
    for _ in 0..4 {
        for p in &mut pcs {
            p.drive(min);
        }
    }
    for p in &pcs {
        assert_eq!(p.tasks(), pcs[0].tasks(), "PCs differ");
        assert_eq!(p.trash(), pcs[0].trash());
    }
}

type Hook<'a> = (&'static str, Box<dyn FnMut() + 'a>);

/// A Drive that runs `hook` once, right before the first `before` request, and checks at every request that Todo's lock is free.
#[derive(Default)]
struct Spy<'a> {
    inner: Fake,
    hook: Option<Hook<'a>>,
    lock: PathBuf,
    /// The uploads' times.
    clock: Option<i64>,
}

impl Spy<'_> {
    fn at(&mut self, what: &str) {
        let lock = DirLock::try_acquire_for(&self.lock, Duration::ZERO);
        assert!(lock.unwrap().is_some(), "{what} with Todo's lock held");
        if let Some((_, mut hook)) = self.hook.take_if(|h| h.0 == what) {
            hook();
        }
    }
    fn stamped(&self, mut f: RFile) -> RFile {
        if let Some(ms) = self.clock {
            f.modified = Zone::utc().rfc3339(ms);
        }
        f
    }
}

impl Remote for Spy<'_> {
    fn list(&mut self) -> Result<Vec<RFile>, NetError> {
        self.at("list");
        self.inner.list()
    }
    fn get(&mut self, id: &str) -> Result<Option<RFile>, NetError> {
        self.at("get");
        self.inner.get(id)
    }
    fn download(&mut self, id: &str) -> Result<String, NetError> {
        self.at("download");
        self.inner.download(id)
    }
    fn create(
        &mut self,
        name: &str,
        props: &BTreeMap<String, String>,
        content: &str,
    ) -> Result<RFile, NetError> {
        self.at("create");
        let f = self.inner.create(name, props, content)?;
        Ok(self.stamped(f))
    }
    fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        props: &BTreeMap<String, Option<String>>,
        content: Option<&str>,
    ) -> Result<RFile, NetError> {
        self.at("update");
        let f = self.inner.update(id, name, props, content)?;
        Ok(self.stamped(f))
    }
    fn delete(&mut self, id: &str) -> Result<(), NetError> {
        self.at("delete");
        self.inner.delete(id)
    }
}

#[test]
fn first_sync_of_two_pcs_with_data_meets_in_one_default_list() {
    let (mut a, mut b) = two();
    let (a1, b1) = (a.add("a1"), b.add("b1"));
    let (w1, w2) = (a.list("업무"), b.list("업무"));
    b.edit(&b1, 0, |c| {
        c.due = Some(Due::parse(&Zone::system().rfc3339(at(DAY))[..16]));
        c.remind = Some(Remind::parse("0m"));
    });
    // Another app's document, and a sync program's files in the lists folder.
    a.put_doc("note.md", "memo", "# memo");
    let memo = a.doc("note.md");
    let copy = "tasks.sync-conflict-20261130-101010-ABCDEFG.json";
    let copy = a.roots.lists().join(copy);
    std::fs::copy(a.roots.list_file("tasks"), &copy).unwrap();
    std::fs::write(a.roots.lists().join(".syncthing.tasks.json.tmp"), "half").unwrap();
    a.drive(2);
    let r = b.drive(3);
    assert!(r.changed && r.same_names == ["업무"], "{r:?}");
    assert!(!texts(&a.roots.reminders).contains("b1"));
    settle([&mut a, &mut b], 4);
    assert!(
        texts(&a.roots.reminders).contains("b1"),
        "it will ring here"
    );
    assert_eq!([a.list_of(&a1), a.list_of(&b1)], ["tasks", "tasks"]);
    assert_eq!(a.store().lists.len(), 3, "two 업무 lists stay two");
    let want = [
        TASKS.into(),
        list_doc(&w1),
        list_doc(&w2),
        "todo/trash.json".into(),
    ];
    assert_eq!(a.names(), want.into(), "no copy or half file uploaded");
    assert!(copy.exists() && a.doc("note.md") == memo);
    // No change: one request (the list).
    let calls = a.d.0.borrow().calls;
    let r = a.drive(5);
    assert_eq!((r.up, r.down, a.d.0.borrow().calls - calls), (0, 0, 1));
}

#[test]
fn changes_on_both_sides_meet_and_losers_are_kept() {
    let (mut a, mut b) = two();
    let [fields, clash, gone, back, moved] = ["x", "y", "gone", "back", "moved"].map(|t| a.add(t));
    let (work, old, both) = (a.list("work"), a.list("old"), a.list("both"));
    let (old_x, _) = (a.add_to(&old, "old x"), a.add_to(&both, "both x"));
    settle([&mut a, &mut b], 1);
    // Different fields: both taken. One field: the later wins. An edit beats a delete.
    a.rename(&fields, "x by a", 2);
    b.annotate(&fields, "note by b", 3);
    a.rename(&clash, "y by a", 2);
    b.rename(&clash, "y by b", 4);
    a.store().delete(&gone, at(2)).unwrap();
    a.store().delete(&back, at(2)).unwrap();
    b.rename(&back, "back edited", 3);
    a.store().move_to(&moved, &work, at(2)).unwrap();
    b.annotate(&moved, "n", 3);
    a.store().list_remove(&old, at(2)).unwrap();
    b.rename(&old_x, "old x edited", 3);
    // Both delete one list: the later time stays (#16).
    a.store().list_remove(&both, at(2)).unwrap();
    b.store().list_remove(&both, at(3)).unwrap();
    a.drive(5);
    let r = b.drive(6);
    assert_eq!(r.restored_lists, std::slice::from_ref(&old));
    assert_eq!(r.aside.len(), 2, "y by a, and back as it was: {r:?}");
    assert!(b.conflicts().contains("y by a"));
    settle([&mut a, &mut b], 7);
    let t = a.task(&fields);
    assert_eq!([t.title, t.note], ["x by a", "note by b"]);
    assert_eq!(a.task(&clash).title, "y by b");
    assert!(!a.has(&gone) && b.trash().contains(&gone));
    assert_eq!(a.task(&back).title, "back edited");
    assert_eq!((a.list_of(&moved), a.task(&moved).note), (work, "n".into()));
    assert!(a.has_list(&old) && a.task(&old_x).title == "old x edited");
    assert!(!a.has_list(&both) && !b.has_list(&both));
    assert_eq!((a.drive(8).up, b.drive(8).up), (0, 0), "nothing more sent");
    // A loser is kept even when this PC changes nothing.
    b.rename(&clash, "older", 9);
    a.rename(&clash, "newer", 10);
    b.drive(11);
    assert_eq!(a.drive(12).aside.len(), 1);
    assert!(a.conflicts().contains("older") && a.task(&clash).title == "newer");
}

#[test]
fn three_pcs_meet_without_losing_or_doubling() {
    let (mut a, mut b) = two();
    let mut c = a.beside();
    let ids = [&a, &b, &c].map(|pc| pc.add_many(2)).concat();
    settle([&mut a, &mut b, &mut c], 1);
    a.rename(&ids[0], "edit a", 2);
    b.rename(&ids[0], "edit b", 3);
    c.store().delete(&ids[1], at(2)).unwrap();
    b.annotate(&ids[1], "b note", 3);
    c.st = State::default(); // lost
    std::fs::remove_dir_all(&c.dir).unwrap();
    settle([&mut a, &mut b, &mut c], 4);
    assert!(ids.iter().all(|id| c.has(id)));
    assert_eq!(c.store().all_tasks().count(), ids.len());
    assert_eq!(c.task(&ids[0]).title, "edit b");
    assert_eq!(c.task(&ids[1]).note, "b note");
}

#[test]
fn repeats_and_their_history_travel_and_an_undone_stays_undone() {
    let (mut a, mut b) = two();
    let r = a.add_daily("tasks", "water", "2026-11-28");
    let first = format!("{r}@2026-11-28");
    settle([&mut a, &mut b], 1);
    a.done(&r, 2);
    settle([&mut a, &mut b], 3);
    let due = |pc: &Pc| pc.task(&r).due.unwrap().text();
    assert_ne!(due(&a), "2026-11-28");
    assert_eq!(due(&b), due(&a));
    let history = |pc: &Pc| std::fs::read_to_string(pc.roots.done_file("tasks")).unwrap();
    assert!(history(&b).contains(&first));
    // b takes it back: the row goes everywhere, the due stays back.
    b.store().undone(&first, Expect::Any, at(4)).unwrap();
    settle([&mut a, &mut b], 5);
    assert_eq!(due(&a), "2026-11-28");
    assert!(!history(&a).contains(&first));
}

#[test]
fn the_trash_travels_purges_travel_and_a_lost_trash_is_not_a_purge() {
    let (mut a, mut b) = two();
    let (purged, kept, z) = (a.add("x"), a.add("y"), a.add("z"));
    let work = a.list("work");
    a.store().delete(&purged, at(0)).unwrap();
    a.store().delete(&kept, at(0)).unwrap();
    settle([&mut a, &mut b], 1);
    assert_eq!(b.trash(), [purged.clone(), kept.clone()].into());
    // b's trash folder vanishes (a restore from an old copy): put back.
    std::fs::remove_dir_all(b.roots.trash()).unwrap();
    settle([&mut a, &mut b], 2);
    assert_eq!(b.trash(), [purged.clone(), kept.clone()].into());
    // a purges x and a live one, b deletes the list work, then a empties the trash.
    a.store().purge(&purged, at(3)).unwrap();
    a.store().purge(&z, at(3)).unwrap();
    settle([&mut a, &mut b], 4);
    assert!(b.trash() == [kept].into() && !b.has(&z));
    b.store().list_remove(&work, at(5)).unwrap();
    settle([&mut a, &mut b], 6);
    assert_eq!(a.store().trash_lists.len(), 1);
    a.store().empty_trash(at(7)).unwrap();
    settle([&mut a, &mut b], 8);
    assert!(b.trash().is_empty() && b.store().trash_lists.is_empty());
    let backups = texts(&b.base.0.join("backup"));
    assert!(backups.contains("\"y\""), "what went is in b's backups");
}

#[test]
fn a_crash_at_any_request_converges_and_loses_nothing() {
    // Cut at the first request, the second, ... until a run went through whole.
    let whole = (1..40).any(|k| {
        let (mut a, mut b) = two();
        let old = a.add("old");
        a.done(&old, -8 * DAY); // the next write moves it to tasks.done.json
        let (edited, moved, work) = (a.add("x"), a.add("y"), a.list("work"));
        assert!(a.roots.done_file("tasks").exists());
        settle([&mut a, &mut b], 1);
        a.rename(&edited, "x by a", 2);
        a.store().move_to(&moved, &work, at(2)).unwrap();
        let n1 = a.add("new on a");
        b.store().delete(&edited, at(3)).unwrap();
        b.store().undone(&old, Expect::Any, at(3)).unwrap();
        let (n2, w) = (b.add_to(&work, "new on b"), work_with_history(&b));
        a.drive(4);
        let whole = b.sync_cut(k, 5).ok();
        // #2: a new list's done file alone on Drive froze it for good.
        let up = a.names();
        let done = up.contains(&list_doc(&format!("{w}.done")));
        assert!(!done || up.contains(&list_doc(&w)), "k={k}: {up:?}");
        a.drive(5);
        // #8: the done file lost the task before the list gained it.
        assert!(a.has(&old), "k={k}");
        settle([&mut a, &mut b], 6);
        assert_eq!(a.task(&edited).title, "x by a", "k={k}");
        assert_eq!(a.list_of(&moved), work);
        assert!(a.has(&n1) && a.has(&n2) && !a.task(&old).done, "k={k}");
        whole
    });
    assert!(whole);
}

#[test]
fn a_crash_while_writing_this_pc_converges() {
    for n in 0..6 {
        let (mut a, mut b) = two();
        let (x, work) = (a.add("x"), a.list("work"));
        let y = a.add_to(&work, "y");
        settle([&mut a, &mut b], 1);
        a.store().move_to(&x, &work, at(2)).unwrap();
        a.store().delete(&y, at(2)).unwrap();
        a.drive(3);
        b.sync_with(4, |o| o.crash_after = Some(n));
        assert!(b.has(&x), "n={n}: never a hole");
        settle([&mut a, &mut b], 5);
        assert_eq!(b.list_of(&x), work);
        assert_eq!(b.trash(), [y].into());
    }
}

/// A list with a finished repeat (a done file).
fn work_with_history(a: &Pc) -> String {
    let w = a.list("work");
    a.done(&a.add_daily(&w, "water", "2026-11-28"), 0);
    assert!(a.roots.done_file(&w).exists());
    w
}

#[test]
fn an_upload_overwritten_right_after_is_noticed_and_the_edit_survives() {
    // With two uploads by a, b's generation is the older one (#1).
    for uploads in 3..5 {
        let (mut a, mut b) = two();
        let (one, other) = (a.add("x"), a.add("y"));
        settle([&mut a, &mut b], 1);
        b.annotate(&other, "y note by b", 2);
        let race = || {
            for min in 3..=uploads {
                a.rename(&one, &format!("x by a {min}"), min);
                a.drive(min);
            }
        };
        assert!(
            b.spied(5, |s| s.hook = Some(("update", Box::new(race))))
                .ok()
        );
        let (f, text) = b.doc(TASKS);
        let raced = !text.contains("x by a") && text.contains("y note by b");
        assert!(raced && f.props["n"] == "2", "no race: {:?}", f.props);
        let r = a.drive(6);
        assert!(r.up > 0, "a uploads its edit again: {r:?}");
        settle([&mut a, &mut b], 6);
        assert_eq!(b.task(&one).title, format!("x by a {uploads}"));
        assert_eq!(b.task(&other).note, "y note by b");
    }
}

#[test]
fn an_app_save_during_a_sync_is_merged_again_not_lost() {
    let (mut a, mut b) = two();
    let x = a.add("x");
    settle([&mut a, &mut b], 1);
    a.rename(&x, "x by a", 2);
    a.drive(3);
    // While b downloads, b's app saves a new task.
    let mut app = Pc::new();
    app.roots = b.roots.clone();
    let mut saved = String::new();
    let save = || saved = app.add("saved meanwhile");
    let r = b.spied(5, |s| s.hook = Some(("download", Box::new(save))));
    assert!(r.ok(), "{r:?}");
    assert_eq!(b.task(&x).title, "x by a");
    assert_eq!(b.task(&saved).title, "saved meanwhile");
    settle([&mut a, &mut b], 6);
    assert!(a.has(&saved));
}

#[test]
fn a_broken_trash_file_stops_a_sync_and_goes_aside_at_the_next_write() {
    let (mut a, mut b) = two();
    let x = a.add("x");
    settle([&mut a, &mut b], 1);
    a.rename(&x, "x by a", 2);
    a.drive(2);
    // Seen on a second read, after an app saved meanwhile (#20).
    let trash = b.roots.trash();
    let spoil = || {
        std::fs::create_dir_all(&trash).unwrap();
        std::fs::write(trash.join("BROKEN.json"), "{half").unwrap();
    };
    let r = b.spied(3, |s| s.hook = Some(("download", Box::new(spoil))));
    let frozen = r.frozen.iter().any(|f| f == "todo/trash.json");
    assert!(!r.ok() && frozen, "{r:?}");
    assert!(!b.sync(4).ok());
    // #18: it stopped every sync, and emptying the trash never took it.
    b.add("y");
    b.drive(5);
    assert!(trash.join("BROKEN.json.bad").exists());
}

#[test]
fn the_clock_guard_stops_and_warns() {
    let mut a = Pc::new();
    a.add("x");
    // #3: Google's clock not known, a year ahead: the first upload's time tells.
    let r = Pc::new().spied(365 * DAY, |s| s.clock = Some(NOW));
    assert!(r.clock.is_some(), "{r:?}");
    let date = crate::service::http_date_ms;
    let ms = glasslet_todo_core::model::ms_of(Some("2026-12-03T10:00:00Z"));
    assert_eq!(
        (date("Thu, 03 Dec 2026 10:00:00 GMT"), date("x")),
        (ms, None)
    );
    for allowed in [false, true] {
        let r = a.sync_with(0, |o| {
            o.server_now = Some(at(-2 * DAY));
            o.allow_deletes = allowed;
        });
        assert!(r.clock.is_some() && !r.ok(), "not waved through either");
        assert!(a.names().is_empty(), "nothing uploaded");
    }
    let r = a.sync_with(0, |o| o.server_now = Some(at(-20)));
    assert!(r.ok() && r.clock_warn.is_some());
    // A probe that tells nothing clears the old measure.
    a.st.skew = Some(2 * DAY_MS);
    assert!(a.drive(1).clock.is_none() && a.st.skew.is_none());
    // A Drive file from more than a day in the future: this PC is behind.
    for (f, _) in a.d.0.borrow_mut().files.values_mut() {
        f.modified = Zone::utc().rfc3339(at(3 * DAY));
    }
    assert!(a.sync(1).clock.is_some());
}

#[test]
fn clocks_a_day_or_a_year_apart_do_not_decide_one_sided_edits() {
    for skew in [DAY, -DAY, 365 * DAY] {
        let (mut a, mut b) = two();
        let (x, y) = (a.add("x"), a.add("y"));
        settle([&mut a, &mut b], 1);
        // b's clock is off (its guard needs Google's clock; none here).
        b.rename(&x, "x by b", skew);
        b.store().delete(&y, at(skew)).unwrap();
        b.drive(skew + 1);
        a.drive(2);
        assert_eq!(a.task(&x).title, "x by b", "skew {skew}");
        assert!(a.trash().contains(&y));
    }
}

#[test]
fn safety_stops_ask_first_and_go_on_when_allowed() {
    // Purging every live task is a mass delete too (#23).
    for purge in [false, true] {
        let (mut a, mut b) = two();
        let ids = a.add_many(4);
        settle([&mut a, &mut b], 1);
        for id in &ids {
            if purge {
                b.store().purge(id, at(2)).unwrap();
            } else {
                b.store().delete(id, at(2)).unwrap();
            }
        }
        b.drive(3);
        let r = a.sync(4);
        assert!(r.blocked.is_some() && r.halt.can_allow, "{r:?}");
        assert_eq!(r.halt.trash_stop, !purge);
        assert_eq!(a.tasks().len(), 4, "nothing changed");
        assert!(a.sync_with(5, |o| o.allow_deletes = true).ok());
        let in_trash = if purge { 0 } else { 4 };
        assert_eq!((a.tasks().len(), a.trash().len()), (0, in_trash));
        // An empty lists/ folder (not mounted): stop.
        std::fs::remove_dir_all(a.roots.lists()).unwrap();
        let r = a.sync(6);
        assert!(r.blocked.is_some() && r.halt.can_allow);
    }
}

#[test]
fn another_account_asks_first_even_after_signing_out() {
    let mut a = Pc::new();
    a.add("x");
    a.drive(0);
    a.account = "other@example.com".into();
    a.d = Fake::new();
    let r = a.sync(1);
    assert!(r.halt.join && !r.halt.can_allow && a.names().is_empty());
    crate::service::clear(&glasslet_drive::Paths {
        config_root: a.base.0.join("cfg"),
        state_root: a.base.0.join("state"),
    });
    a.st = State::load(&a.dir);
    assert!(a.st.docs.is_empty() && a.st.account == "me@example.com");
    assert!(a.sync(1).halt.join && a.names().is_empty());
    assert!(a.sync_with(2, |o| o.join_account = true).ok());
    assert!(!a.names().is_empty());
}

/// The text as a newer Glasslet writes it.
fn newer(text: &str) -> String {
    text.replace("\"v\": 1", "\"v\": 2")
}

#[test]
fn twins_are_merged_and_marked_but_not_one_that_does_not_read() {
    let (mut a, mut b) = two();
    let (mine, theirs) = (a.add("x"), b.add("y"));
    a.drive(1);
    b.drive(1);
    // A twin of tasks.json made by a third PC at the same time.
    let mut l = glasslet_todo_core::List::parse(&b.doc(TASKS).1).unwrap();
    let mut twin = l.items[0].clone();
    twin.id = "ZTWIN".into();
    l.items.push(twin);
    b.put_doc(TASKS, "todo-list", &l.to_text());
    b.drive(2);
    assert_eq!(b.dups(), 1);
    a.st = State::default(); // a tracked another file: starts over, no base
    settle([&mut a, &mut b], 3);
    assert!(a.has(&mine) && a.has(&theirs) && a.has("ZTWIN"));
    assert!(a.store().trash_lists.is_empty());
    // #4
    b.put_doc(TASKS, "todo-list", &newer(&l.to_text()));
    let r = b.sync(4);
    assert!(!r.frozen.is_empty(), "{r:?}");
    assert_eq!(b.dups(), 1);
}

#[test]
fn a_newer_glasslet_s_list_is_left_alone_and_a_task_moved_there_is_not_sent_back() {
    // #11: a newer Glasslet moved x from tasks into its v2 list work.
    let (mut a, mut b) = two();
    let (moved, edited, work, home) = (a.add("x"), a.add("y"), a.list("work"), a.list("home"));
    let h_id = a.add_to(&home, "h");
    settle([&mut a, &mut b], 1);
    a.store().move_to(&moved, &work, at(2)).unwrap();
    a.rename(&h_id, "h2", 2);
    a.drive(2);
    let (f, text) = a.doc(&list_doc(&work));
    assert!(text.contains(&moved));
    let empty = BTreeMap::new();
    let there = newer(&text);
    a.d.update(&f.id, None, &empty, Some(&there)).unwrap();
    let tasks = a.doc(TASKS).1;
    b.rename(&edited, "y2", 3);
    let r = b.sync(4);
    assert!(!r.frozen.is_empty(), "{r:?}");
    assert_eq!(b.task(&h_id).title, "h2", "other lists sync");
    assert!(b.has(&moved), "x stays on b");
    assert_eq!(b.doc(TASKS).1, tasks, "x not sent back into tasks: {r:?}");
    assert_eq!(b.doc(&list_doc(&work)).1, there, "Drive's untouched");
    let own = std::fs::read_to_string(b.roots.list_file(&work)).unwrap();
    assert!(own.contains("\"v\": 1"), "b's own file untouched");
}

#[test]
fn backups_never_overwrite_an_earlier_copy() {
    let root = Temp::new();
    let (data, to) = (root.0.join("data"), root.0.join("b"));
    let f = data.join("lists/tasks.json");
    let keep = |text: &str, min: i64| crate::backup::keep(&to, &data, &f, text, at(min)).unwrap();
    let (a, b, c) = (keep("one", 0), keep("two", 1), keep("one", 2));
    assert!(a != b && a == c, "the same content once");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one");
    assert_eq!(crate::backup::list(&to).len(), 2);
}

#[test]
fn a_pc_that_lost_its_state_or_a_base_brings_nothing_back_and_loses_nothing() {
    let (mut a, mut b) = two();
    let (work, history) = (a.list("work"), work_with_history(&a));
    let (x, w1) = (a.add("x"), a.add_to(&work, "w1"));
    a.store().list_remove(&work, at(1)).unwrap();
    settle([&mut a, &mut b], 2);
    // #17: b restores a list, a edits, b loses its whole state.
    b.store().list_restore(&work, at(3)).unwrap();
    a.rename(&x, "x by a", 3);
    std::fs::remove_dir_all(&b.dir).unwrap();
    b.st = State::default();
    b.drive(4);
    settle([&mut a, &mut b], 5);
    assert!(a.has_list(&work) && a.has(&w1), "restored everywhere");
    assert_eq!(b.task(&x).title, "x by a");
    // #10: the list file's base without its done file's read as "empty".
    let base = b
        .dir
        .join("sync-base")
        .join(list_doc(&format!("{history}.done")));
    std::fs::remove_file(base).unwrap();
    a.store().list_remove(&history, at(6)).unwrap();
    a.drive(7);
    let r = b.sync_with(8, |o| o.allow_deletes = true);
    assert!(r.ok() && r.restored_lists.is_empty(), "{r:?}");
    assert!(!b.has_list(&history));
    // #30: a sync over another folder that never reached Drive keeps the bases.
    b.st.root = "/elsewhere".into();
    assert!(!b.sync_cut(1, 9).ok());
    assert!(b.dir.join("sync-base").exists() && !b.st.docs.is_empty());
    assert_eq!(b.st.root, "/elsewhere");
}

#[test]
fn a_list_emptied_out_of_the_trash_goes_everywhere_whole() {
    // #6: deleted and emptied before a sync: no live list left on Drive.
    let (mut a, mut b) = two();
    let (work, twice) = (a.list("work"), a.list("twice"));
    a.add_to(&work, "w1");
    settle([&mut a, &mut b], 1);
    a.store().list_remove(&work, at(2)).unwrap();
    a.store().empty_trash(at(2)).unwrap();
    a.drive(3);
    let r = b.sync_with(3, |o| o.allow_deletes = true);
    assert!(r.ok(), "{r:?}");
    settle([&mut a, &mut b], 4);
    assert!(!a.has_list(&work) && !b.has_list(&work));
    // #28: two trash folders for one list are purged both.
    a.store().list_remove(&twice, at(5)).unwrap();
    settle([&mut a, &mut b], 6);
    let [dir, copy] = ["", "-1"].map(|n| a.roots.trash().join(format!("list-{twice}{n}")));
    std::fs::create_dir_all(&copy).unwrap();
    for f in std::fs::read_dir(&dir).unwrap().flatten() {
        std::fs::copy(f.path(), copy.join(f.file_name())).unwrap();
    }
    b.store().empty_trash(at(7)).unwrap();
    settle([&mut a, &mut b], 8);
    assert_eq!((dir.exists(), copy.exists()), (false, false));
    assert!(a.store().trash_lists.is_empty() && b.store().trash_lists.is_empty());
    assert_eq!((a.drive(9).up, b.drive(9).up), (0, 0), "no ping-pong");
    // #14: deleted.json has not come yet (Syncthing): not deleted in 1970.
    let late = a.list("late");
    a.store().list_remove(&late, at(10)).unwrap();
    let time = a.roots.trash().join(format!("list-{late}/deleted.json"));
    std::fs::remove_file(time).unwrap();
    a.drive(11);
    let gone: i64 = a.doc(&list_doc(&late)).0.props["gone"].parse().unwrap();
    assert!(gone > at(-365 * DAY), "gone = {gone}");
}
