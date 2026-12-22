//! The engine against a fake Drive, with two or three PCs as temporary
//! folders (TODO-SYNC-DESIGN §15). No network, no Google account.

use glasslet_num::to_int;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use glasslet_drive::fake::Fake;
use glasslet_drive::remote::{RFile, Remote};
use glasslet_google::http::NetError;
use glasslet_todo_core::store::DAY_MS;
use glasslet_todo_core::{Change, Due, Expect, NewTask, Remind, Roots, Store};

use crate::engine::{self, Opts, Report};
use crate::state::{Agreed, State};

const NOW: i64 = 1_796_000_000_000;
const MIN: i64 = 60_000;

struct Pc {
    base: PathBuf,
    roots: Roots,
    st: State,
    dir: PathBuf,
    account: String,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Pc {
    fn new() -> Pc {
        let base =
            std::env::temp_dir().join(format!("glasslet-todo-sync-{}", glasslet_shell::id::new()));
        std::fs::create_dir_all(&base).unwrap();
        let roots = Roots::under(&base);
        let dir = base.join("state/todo");
        Pc {
            base,
            roots,
            st: State::default(),
            dir,
            account: "me@example.com".into(),
        }
    }
    fn opts(&self, now: i64) -> Opts {
        Opts {
            now,
            account: self.account.clone(),
            allow_deletes: false,
            join_account: false,
            server_now: None,
            lock_wait: Duration::from_millis(500),
            state_dir: self.dir.clone(),
            backup_root: self.base.join("backup"),
            crash_after: None,
        }
    }
    fn sync_with(&mut self, r: &mut dyn Remote, o: &Opts) -> Report {
        let dir = self.dir.clone();
        let mut save = |s: &State| s.save(&dir).unwrap();
        let mut st = std::mem::take(&mut self.st);
        let rep = engine::sync(&self.roots, &mut st, &mut save, r, o);
        self.st = st;
        rep
    }
    fn sync(&mut self, d: &Fake, now: i64) -> Report {
        let o = self.opts(now);
        self.sync_with(&mut d.clone(), &o)
    }
    fn ok(&mut self, d: &Fake, now: i64) -> Report {
        let r = self.sync(d, now);
        assert!(r.ok(), "{r:?}");
        r
    }
    fn store(&self) -> Store {
        Store::load_all(self.roots.clone())
    }
    fn add(&self, list: Option<&str>, title: &str, now: i64) -> String {
        self.store()
            .create(
                list,
                NewTask {
                    title: title.into(),
                    ..NewTask::default()
                },
                now,
            )
            .unwrap()
    }
    /// Live tasks: id → (list, title, note).
    fn tasks(&self) -> BTreeMap<String, (String, String, String)> {
        let s = self.store();
        s.all_tasks()
            .map(|(li, _, t)| {
                (
                    t.id.clone(),
                    (s.lists[li].list.id.clone(), t.title.clone(), t.note.clone()),
                )
            })
            .collect()
    }
    fn trash(&self) -> BTreeSet<String> {
        self.store()
            .trash
            .iter()
            .map(|t| t.task.id.clone())
            .collect()
    }
    /// Every text this PC keeps: data, trash, conflicts, backups.
    fn everything(&self) -> String {
        let mut out = String::new();
        for p in walk(&self.base) {
            if p.starts_with(self.base.join("state")) {
                continue;
            }
            out += &std::fs::read_to_string(&p).unwrap_or_default();
        }
        out
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

/// Syncs every PC until a round changes nothing.
fn settle(pcs: &mut [&mut Pc], d: &Fake, now: i64) {
    for _ in 0..4 {
        for p in pcs.iter_mut() {
            p.ok(d, now);
        }
    }
    let first = pcs[0].tasks();
    for p in pcs.iter() {
        assert_eq!(p.tasks(), first, "PCs differ");
        assert_eq!(p.trash(), pcs[0].trash());
    }
}

fn edit(pc: &Pc, id: &str, ch: &Change, now: i64) {
    pc.store().edit(id, ch, now).unwrap();
}

fn names(d: &Fake) -> BTreeSet<String> {
    d.0.borrow()
        .files
        .values()
        .filter(|(f, _)| f.props.get("k").is_some_and(|k| k.starts_with("todo-")))
        .map(|(f, _)| f.name.clone())
        .collect()
}

#[test]
fn first_sync_of_two_pcs_with_data_meets_in_one_default_list() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let a1 = a.add(None, "a1", NOW);
    let work = a.store().list_add("업무", None, NOW).unwrap();
    a.add(Some(&work), "a2", NOW);
    let b1 = b.add(None, "b1", NOW + MIN);
    let w2 = b.store().list_add("업무", None, NOW).unwrap();
    a.ok(&drive, NOW + 2 * MIN);
    let report = b.ok(&drive, NOW + 3 * MIN);
    assert!(
        report.changed && report.same_names == ["업무"],
        "{report:?}"
    );
    settle(&mut [&mut a, &mut b], &drive, NOW + 4 * MIN);
    let tasks = a.tasks();
    assert_eq!(tasks[&a1].0, "tasks");
    assert_eq!(tasks[&b1].0, "tasks");
    assert_eq!(a.store().lists.len(), 3, "two 업무 lists stay two");
    assert!(
        names(&drive).contains(&format!("todo/lists/{work}.json"))
            && names(&drive).contains(&format!("todo/lists/{w2}.json"))
    );
    // No change: one request (the list).
    let calls = drive.0.borrow().calls;
    let report = a.ok(&drive, NOW + 5 * MIN);
    assert_eq!(
        (report.up, report.down, drive.0.borrow().calls - calls),
        (0, 0, 1)
    );
}

#[test]
fn edits_on_both_sides_merge_by_field_and_losers_are_kept() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    let task_y = a.add(None, "y", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    edit(
        &a,
        &task_x,
        &Change {
            title: Some("x by a".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    edit(
        &b,
        &task_x,
        &Change {
            note: Some("note by b".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    edit(
        &a,
        &task_y,
        &Change {
            title: Some("y by a".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    edit(
        &b,
        &task_y,
        &Change {
            title: Some("y by b".into()),
            ..Change::default()
        },
        NOW + 4 * MIN,
    );
    a.ok(&drive, NOW + 5 * MIN);
    let report = b.ok(&drive, NOW + 6 * MIN);
    assert_eq!(report.aside.len(), 1, "{report:?}");
    settle(&mut [&mut a, &mut b], &drive, NOW + 7 * MIN);
    let tasks = a.tasks();
    assert_eq!(
        (tasks[&task_x].1.as_str(), tasks[&task_x].2.as_str()),
        ("x by a", "note by b")
    );
    assert_eq!(tasks[&task_y].1, "y by b");
    // The losing title is kept on the PC that merged it.
    let kept = std::fs::read_dir(b.roots.trash().join("conflicts"))
        .unwrap()
        .flatten()
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect::<String>();
    assert!(kept.contains("y by a"));
}

#[test]
fn delete_against_edit_keeps_the_task_and_a_plain_delete_travels() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    let task_y = a.add(None, "y", NOW);
    let task_z = a.add(None, "z", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    a.store().delete(&task_x, NOW + 2 * MIN).unwrap();
    a.store().delete(&task_y, NOW + 2 * MIN).unwrap();
    edit(
        &b,
        &task_x,
        &Change {
            title: Some("x edited".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    a.ok(&drive, NOW + 4 * MIN);
    b.ok(&drive, NOW + 5 * MIN);
    settle(&mut [&mut a, &mut b], &drive, NOW + 6 * MIN);
    let tasks = a.tasks();
    assert_eq!(tasks[&task_x].1, "x edited");
    assert!(!tasks.contains_key(&task_y) && tasks.contains_key(&task_z));
    assert_eq!(b.trash(), [task_y].into());
}

#[test]
fn a_move_between_lists_travels_with_an_edit() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    let work = a.store().list_add("work", None, NOW).unwrap();
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    a.store().move_to(&task_x, &work, NOW + 2 * MIN).unwrap();
    edit(
        &b,
        &task_x,
        &Change {
            note: Some("n".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    settle(&mut [&mut a, &mut b], &drive, NOW + 4 * MIN);
    let tasks = b.tasks();
    assert_eq!(
        (tasks[&task_x].0.as_str(), tasks[&task_x].2.as_str()),
        (work.as_str(), "n")
    );
    assert_eq!(tasks.len(), 1);
}

fn daily(pc: &Pc, title: &str, due: &str, now: i64) -> String {
    let rule = glasslet_cal_core::rule::Rule::parse("FREQ=DAILY").unwrap();
    let rep = glasslet_todo_core::Repeat::new(&rule, glasslet_todo_core::RepeatFrom::Due, None);
    pc.store()
        .create(
            None,
            NewTask {
                title: title.into(),
                due: Due::parse(due),
                repeat: Some(rep),
                ..NewTask::default()
            },
            now,
        )
        .unwrap()
}

#[test]
fn repeats_and_their_history_travel_and_an_undone_stays_undone() {
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let r = daily(&a, "water", "2026-11-28", NOW);
    settle(&mut [&mut a, &mut b], &d, NOW + MIN);
    assert!(a.store().done(&r, Expect::Any, NOW + 2 * MIN).unwrap());
    settle(&mut [&mut a, &mut b], &d, NOW + 3 * MIN);
    let due = |pc: &Pc| pc.store().get(&r).unwrap().due.unwrap().text();
    assert_ne!(due(&a), "2026-11-28");
    assert_eq!(due(&b), due(&a));
    let hist = |pc: &Pc| {
        pc.store()
            .lists
            .iter()
            .flat_map(|e| {
                e.done
                    .iter()
                    .flat_map(|d| d.data.history.iter().map(|h| h.id.clone()))
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(hist(&b), [format!("{r}@2026-11-28")]);
    // b takes it back: the row goes everywhere, the due stays back.
    assert!(
        b.store()
            .undone(&format!("{r}@2026-11-28"), Expect::Any, NOW + 4 * MIN)
            .unwrap()
    );
    settle(&mut [&mut a, &mut b], &d, NOW + 5 * MIN);
    assert_eq!(due(&a), "2026-11-28");
    assert_eq!(hist(&a).len(), 0);
}

#[test]
fn the_trash_travels_purges_travel_and_a_lost_trash_is_not_a_purge() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    let task_y = a.add(None, "y", NOW);
    let task_z = a.add(None, "z", NOW);
    let work = a.store().list_add("work", None, NOW).unwrap();
    a.store().delete(&task_x, NOW).unwrap();
    a.store().delete(&task_y, NOW).unwrap();
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    assert_eq!(b.trash(), [task_x.clone(), task_y.clone()].into());
    // b's trash folder vanishes (a restore from an old copy): put back.
    std::fs::remove_dir_all(b.roots.trash()).unwrap();
    settle(&mut [&mut a, &mut b], &drive, NOW + 2 * MIN);
    assert_eq!(b.trash(), [task_x.clone(), task_y.clone()].into());
    // a purges x, b deletes the list work, then a empties the trash.
    a.store().purge(&task_x, NOW + 3 * MIN).unwrap();
    a.store().purge(&task_z, NOW + 3 * MIN).unwrap(); // a live one, for good
    settle(&mut [&mut a, &mut b], &drive, NOW + 4 * MIN);
    assert_eq!(b.trash(), [task_y.clone()].into());
    assert!(!b.tasks().contains_key(&task_z));
    b.store().list_remove(&work, NOW + 5 * MIN).unwrap();
    settle(&mut [&mut a, &mut b], &drive, NOW + 6 * MIN);
    assert_eq!(a.store().trash_lists.len(), 1);
    a.store().empty_trash(NOW + 7 * MIN).unwrap();
    settle(&mut [&mut a, &mut b], &drive, NOW + 8 * MIN);
    let store = b.store();
    assert!(
        store.trash.is_empty() && store.trash_lists.is_empty(),
        "{:?}",
        store.trash_lists
    );
    // What went is in b's backups.
    assert!(b.everything().contains("\"y\""));
}

#[test]
fn a_deleted_list_comes_back_when_another_pc_edited_it() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let work = a.store().list_add("work", None, NOW).unwrap();
    let task_x = a.add(Some(&work), "x", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    a.store().list_remove(&work, NOW + 2 * MIN).unwrap();
    edit(
        &b,
        &task_x,
        &Change {
            title: Some("x edited".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    a.ok(&drive, NOW + 4 * MIN);
    let report = b.ok(&drive, NOW + 5 * MIN);
    assert_eq!(report.restored_lists, std::slice::from_ref(&work));
    settle(&mut [&mut a, &mut b], &drive, NOW + 6 * MIN);
    assert!(a.store().list(&work).is_some() && a.store().trash_lists.is_empty());
    assert_eq!(a.tasks()[&task_x].1, "x edited");
}

#[test]
fn a_crash_at_any_request_converges_and_loses_nothing() {
    for k in 1..40 {
        let drive = Fake::new();
        let (mut a, mut b) = (Pc::new(), Pc::new());
        let task_x = a.add(None, "x", NOW);
        let task_y = a.add(None, "y", NOW);
        let work = a.store().list_add("work", None, NOW).unwrap();
        settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
        edit(
            &a,
            &task_x,
            &Change {
                title: Some("x by a".into()),
                ..Change::default()
            },
            NOW + 2 * MIN,
        );
        a.store().move_to(&task_y, &work, NOW + 2 * MIN).unwrap();
        let n1 = a.add(None, "new on a", NOW + 2 * MIN);
        b.store().delete(&task_x, NOW + 3 * MIN).unwrap();
        let n2 = b.add(Some(&work), "new on b", NOW + 3 * MIN);
        a.ok(&drive, NOW + 4 * MIN);
        let start = drive.0.borrow().calls;
        drive.0.borrow_mut().fail_at = Some(start + k);
        let report = b.sync(&drive, NOW + 5 * MIN);
        drive.0.borrow_mut().fail_at = None;
        let cut = !report.ok();
        settle(&mut [&mut a, &mut b], &drive, NOW + 6 * MIN);
        let tasks = a.tasks();
        assert_eq!(tasks[&task_x].1, "x by a", "k={k}");
        assert_eq!(tasks[&task_y].0, work);
        assert!(tasks.contains_key(&n1) && tasks.contains_key(&n2), "k={k}");
        if !cut {
            break;
        }
    }
}

#[test]
fn a_crash_while_writing_this_pc_converges() {
    for n in 0..6 {
        let drive = Fake::new();
        let (mut a, mut b) = (Pc::new(), Pc::new());
        let task_x = a.add(None, "x", NOW);
        let work = a.store().list_add("work", None, NOW).unwrap();
        let task_y = a.add(Some(&work), "y", NOW);
        settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
        a.store().move_to(&task_x, &work, NOW + 2 * MIN).unwrap();
        a.store().delete(&task_y, NOW + 2 * MIN).unwrap();
        a.ok(&drive, NOW + 3 * MIN);
        let mut opts = b.opts(NOW + 4 * MIN);
        opts.crash_after = Some(n);
        b.sync_with(&mut drive.clone(), &opts);
        // Never a hole: x is somewhere on b.
        assert!(b.tasks().contains_key(&task_x), "n={n}");
        settle(&mut [&mut a, &mut b], &drive, NOW + 5 * MIN);
        assert_eq!(b.tasks()[&task_x].0, work);
        assert_eq!(b.trash(), [task_y].into());
    }
}

/// A Drive that runs `hook` once, right after the first `get` (between a
/// sync's last check and its upload), and checks Todo's lock is free on
/// every request.
struct Spy<'a> {
    inner: Fake,
    hook: Option<Box<dyn FnMut() + 'a>>,
    /// Run the hook after the first download instead.
    on_download: bool,
    lock: Option<PathBuf>,
    held: Rc<Cell<usize>>,
}

impl Spy<'_> {
    fn check(&self) {
        if let Some(dir) = &self.lock {
            match glasslet_shell::paths::DirLock::try_acquire_for(dir, Duration::from_millis(0)) {
                Ok(Some(_)) => {}
                _ => self.held.set(self.held.get() + 1),
            }
        }
    }
}

impl Remote for Spy<'_> {
    fn list(&mut self) -> Result<Vec<RFile>, NetError> {
        self.check();
        self.inner.list()
    }
    fn get(&mut self, id: &str) -> Result<Option<RFile>, NetError> {
        self.check();
        let r = self.inner.get(id);
        if !self.on_download
            && let Some(mut h) = self.hook.take()
        {
            h();
        }
        r
    }
    fn download(&mut self, id: &str) -> Result<String, NetError> {
        self.check();
        let r = self.inner.download(id);
        if self.on_download
            && let Some(mut h) = self.hook.take()
        {
            h();
        }
        r
    }
    fn create(
        &mut self,
        name: &str,
        props: &BTreeMap<String, String>,
        content: &str,
    ) -> Result<RFile, NetError> {
        self.check();
        self.inner.create(name, props, content)
    }
    fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        props: &BTreeMap<String, Option<String>>,
        content: Option<&str>,
    ) -> Result<RFile, NetError> {
        self.check();
        self.inner.update(id, name, props, content)
    }
    fn delete(&mut self, id: &str) -> Result<(), NetError> {
        self.check();
        self.inner.delete(id)
    }
}

#[test]
fn an_upload_overwritten_right_after_is_noticed_and_the_edit_survives() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    let task_y = a.add(None, "y", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    edit(
        &a,
        &task_x,
        &Change {
            title: Some("x by a".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    edit(
        &b,
        &task_y,
        &Change {
            note: Some("y note by b".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    {
        let d2 = drive.clone();
        let a_ref = &mut a;
        // b checks tasks.json, then a uploads its edit, then b overwrites it.
        let mut spy = Spy {
            inner: drive.clone(),
            hook: Some(Box::new(move || {
                assert!(a_ref.sync(&d2, NOW + 4 * MIN).ok());
            })),
            on_download: false,
            lock: None,
            held: Rc::default(),
        };
        let opts = b.opts(NOW + 5 * MIN);
        let report = b.sync_with(&mut spy, &opts);
        assert!(report.ok(), "{report:?}");
    }
    // Drive now has b's text without a's edit; a notices by the generations.
    let on_drive = drive
        .0
        .borrow()
        .files
        .values()
        .find(|(f, _)| f.name == "todo/lists/tasks.json")
        .unwrap()
        .1
        .clone();
    assert!(
        !on_drive.contains("x by a") && on_drive.contains("y note by b"),
        "the race did not happen"
    );
    assert_eq!(a.tasks()[&task_x].1, "x by a");
    let report = a.ok(&drive, NOW + 6 * MIN);
    assert!(report.up > 0, "a uploads its edit again: {report:?}");
    settle(&mut [&mut a, &mut b], &drive, NOW + 6 * MIN);
    let tasks = b.tasks();
    assert_eq!(tasks[&task_x].1, "x by a");
    assert_eq!(tasks[&task_y].2, "y note by b");
}

#[test]
fn todo_s_lock_is_never_held_during_a_request() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    a.add(None, "x", NOW);
    b.add(None, "y", NOW);
    a.ok(&drive, NOW + MIN);
    let held = Rc::new(Cell::new(0));
    let mut spy = Spy {
        inner: drive.clone(),
        hook: None,
        on_download: false,
        lock: Some(b.roots.state.clone()),
        held: held.clone(),
    };
    let opts = b.opts(NOW + 2 * MIN);
    assert!(b.sync_with(&mut spy, &opts).ok());
    assert_eq!(held.get(), 0);
    // And a Clock "done" during a sync is not kept waiting (0.4 s).
    let id = b.tasks().keys().next().unwrap().clone();
    let mut s = Store::load_all(b.roots.clone()).with_lock_wait(Duration::from_millis(400));
    assert!(s.done(&id, Expect::Any, NOW + 3 * MIN).is_ok());
}

#[test]
fn the_clock_guard_stops_and_warns() {
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    let mut o = a.opts(NOW);
    o.server_now = Some(NOW - 2 * DAY_MS);
    let r = a.sync_with(&mut d.clone(), &o);
    assert!(r.clock.is_some() && !r.ok());
    assert!(names(&d).is_empty(), "nothing uploaded");
    o.allow_deletes = true; // not waved through
    assert!(a.sync_with(&mut d.clone(), &o).clock.is_some());
    o.server_now = Some(NOW - 20 * MIN);
    let r = a.sync_with(&mut d.clone(), &o);
    assert!(r.ok() && r.clock_warn.is_some());
    // A Drive file from more than a day in the future: this PC is behind.
    d.0.borrow_mut()
        .files
        .values_mut()
        .for_each(|(f, _)| f.modified = glasslet_todo_core::Zone::utc().rfc3339(NOW + 3 * DAY_MS));
    assert!(a.sync(&d, NOW + MIN).clock.is_some());
}

#[test]
fn clocks_a_day_or_a_year_apart_do_not_decide_one_sided_edits() {
    for skew in [DAY_MS, -DAY_MS, 365 * DAY_MS] {
        let drive = Fake::new();
        let (mut a, mut b) = (Pc::new(), Pc::new());
        let task_x = a.add(None, "x", NOW);
        let task_y = a.add(None, "y", NOW);
        settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
        // b's clock is off (its guard needs Google's clock; none here).
        edit(
            &b,
            &task_x,
            &Change {
                title: Some("x by b".into()),
                ..Change::default()
            },
            NOW + skew,
        );
        b.store().delete(&task_y, NOW + skew).unwrap();
        b.ok(&drive, NOW + skew + MIN);
        a.ok(&drive, NOW + 2 * MIN);
        assert_eq!(a.tasks()[&task_x].1, "x by b", "skew {skew}");
        assert!(a.trash().contains(&task_y));
    }
}

#[test]
fn safety_stops_ask_first_and_go_on_when_allowed() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let ids: Vec<String> = (0..4).map(|i| a.add(None, &format!("t{i}"), NOW)).collect();
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    for id in &ids {
        b.store().delete(id, NOW + 2 * MIN).unwrap();
    }
    b.ok(&drive, NOW + 3 * MIN);
    let report = a.sync(&drive, NOW + 4 * MIN);
    assert!(
        report.blocked.is_some() && report.halt.can_allow && report.to_trash == 4,
        "{report:?}"
    );
    assert_eq!(a.tasks().len(), 4, "nothing changed");
    let mut opts = a.opts(NOW + 5 * MIN);
    opts.allow_deletes = true;
    assert!(a.sync_with(&mut drive.clone(), &opts).ok());
    assert_eq!(a.trash().len(), 4);
    // An empty lists/ folder (not mounted): stop.
    std::fs::remove_dir_all(a.roots.lists()).unwrap();
    let report = a.sync(&drive, NOW + 6 * MIN);
    assert!(report.blocked.is_some() && report.halt.can_allow);
}

#[test]
fn another_account_asks_first() {
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    a.ok(&d, NOW);
    a.account = "other@example.com".into();
    let d2 = Fake::new();
    let r = a.sync(&d2, NOW + MIN);
    assert!(r.halt.join && !r.halt.can_allow && names(&d2).is_empty());
    let mut o = a.opts(NOW + 2 * MIN);
    o.join_account = true;
    assert!(a.sync_with(&mut d2.clone(), &o).ok());
    assert!(!names(&d2).is_empty());
}

#[test]
fn twins_from_two_first_uploads_are_merged_and_marked() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    let task_y = b.add(None, "y", NOW);
    // Both upload first at the same time: two tasks.json on Drive.
    let mut d1 = Fake::new();
    a.sync_with(&mut d1, &a.opts(NOW + MIN));
    for (f, tasks) in d1.0.borrow().files.values() {
        let props = f.props.clone();
        drive.clone().create(&f.name, &props, tasks).unwrap();
    }
    b.ok(&drive, NOW + MIN); // b sees a's docs as live ones: merges
    // Now plant a twin of tasks.json made by a third PC.
    let twin_text = drive
        .0
        .borrow()
        .files
        .values()
        .find(|(f, _)| f.name == "todo/lists/tasks.json")
        .unwrap()
        .1
        .clone();
    let mut l = glasslet_todo_core::List::parse(&twin_text).unwrap();
    let mut z = l.items[0].clone();
    z.id = "ZTWIN".into();
    z.title = "z".into();
    l.items.push(z);
    let props: BTreeMap<String, String> = [("k".to_string(), "todo-list".to_string())].into();
    drive
        .clone()
        .create("todo/lists/tasks.json", &props, &l.to_text())
        .unwrap();
    let report = b.ok(&drive, NOW + 2 * MIN);
    assert!(report.ok());
    let dups = drive
        .0
        .borrow()
        .files
        .values()
        .filter(|(f, _)| f.props.contains_key("dup"))
        .count();
    assert_eq!(dups, 1);
    a.st = State::default(); // a tracked another file: starts over, no base
    settle(&mut [&mut a, &mut b], &drive, NOW + 3 * MIN);
    let tasks = a.tasks();
    assert!(
        tasks.contains_key(&task_x) && tasks.contains_key(&task_y) && tasks.contains_key("ZTWIN")
    );
    assert!(a.store().trash_lists.is_empty());
}

#[test]
fn a_frozen_list_is_left_alone_and_others_sync() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let work = a.store().list_add("work", None, NOW).unwrap();
    a.add(Some(&work), "w1", NOW);
    let task_x = a.add(None, "x", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    // A newer Glasslet writes work as v2 on Drive.
    let name = format!("todo/lists/{work}.json");
    let (id, text) = drive
        .0
        .borrow()
        .files
        .values()
        .find(|(f, _)| f.name == name)
        .map(|(f, t)| (f.id.clone(), t.clone()))
        .unwrap();
    let newer = text.replace("\"v\": 1", "\"v\": 2");
    drive
        .clone()
        .update(&id, None, &BTreeMap::new(), Some(&newer))
        .unwrap();
    edit(
        &a,
        &task_x,
        &Change {
            title: Some("x2".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    a.ok(&drive, NOW + 3 * MIN);
    let report = b.ok(&drive, NOW + 4 * MIN);
    assert_eq!(report.frozen.len(), 1);
    assert_eq!(b.tasks()[&task_x].1, "x2");
    assert!(
        std::fs::read_to_string(b.roots.list_file(&work))
            .unwrap()
            .contains("\"v\": 1"),
        "b's own file untouched"
    );
    assert_eq!(drive.0.borrow().files[&id].1, newer, "Drive's untouched");
}

#[test]
fn conflict_copies_of_a_sync_program_stay_and_are_not_uploaded() {
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    let copy = a
        .roots
        .lists()
        .join("tasks.sync-conflict-20261130-101010-ABCDEFG.json");
    std::fs::write(
        &copy,
        std::fs::read_to_string(a.roots.list_file("tasks")).unwrap(),
    )
    .unwrap();
    std::fs::write(a.roots.lists().join(".syncthing.tasks.json.tmp"), "half").unwrap();
    a.ok(&d, NOW + MIN);
    assert!(copy.exists());
    assert_eq!(
        names(&d),
        [
            "todo/lists/tasks.json".to_string(),
            "todo/trash.json".to_string()
        ]
        .into()
    );
}

#[test]
fn reminders_are_written_after_a_pull() {
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    a.ok(&d, NOW);
    let due = Due::parse(&glasslet_todo_core::Zone::system().rfc3339(NOW + DAY_MS)[..16]);
    b.store()
        .create(
            None,
            NewTask {
                title: "call".into(),
                due,
                remind: Remind::parse("0m"),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap();
    b.ok(&d, NOW + MIN);
    let file = a.roots.reminders.join("todo.json");
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap_or_default()
            .contains("call")
    );
    a.ok(&d, NOW + 2 * MIN);
    assert!(std::fs::read_to_string(&file).unwrap().contains("call"));
}

#[test]
fn three_pcs_and_a_lost_state_meet_without_losing_anything() {
    let drive = Fake::new();
    let (mut a, mut b, mut c) = (Pc::new(), Pc::new(), Pc::new());
    let mut titles = Vec::new();
    for (i, pc) in [&a, &b, &c].iter().enumerate() {
        for j in 0..3 {
            let t = format!("pc{i} task{j}");
            pc.add(None, &t, NOW + to_int::<i64>(i));
            titles.push(t);
        }
    }
    settle(&mut [&mut a, &mut b, &mut c], &drive, NOW + MIN);
    let ids: Vec<String> = a.tasks().keys().cloned().collect();
    edit(
        &a,
        &ids[0],
        &Change {
            title: Some("edit a".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    edit(
        &b,
        &ids[0],
        &Change {
            title: Some("edit b".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    c.store().delete(&ids[1], NOW + 2 * MIN).unwrap();
    edit(
        &b,
        &ids[1],
        &Change {
            note: Some("b note".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    // c loses its sync state (a new PC from a backup).
    let _ = std::fs::remove_dir_all(&c.dir);
    c.st = State::default();
    settle(&mut [&mut a, &mut b, &mut c], &drive, NOW + 4 * MIN);
    assert_eq!(a.tasks().len(), 9);
    assert_eq!(a.tasks()[&ids[0]].1, "edit b");
    assert_eq!(a.tasks()[&ids[1]].2, "b note");
    let all = format!("{}{}{}", a.everything(), b.everything(), c.everything());
    for t in titles.iter().chain(["edit a".to_string()].iter()) {
        assert!(all.contains(t.as_str()), "{t} lost");
    }
}

#[test]
fn memo_and_todo_share_drive_without_touching_each_other() {
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    // A memo document already there.
    let props: BTreeMap<String, String> = [("k".to_string(), "memo".to_string())].into();
    d.clone().create("note.md", &props, "# memo").unwrap();
    a.ok(&d, NOW);
    let before: BTreeMap<String, String> =
        d.0.borrow()
            .files
            .values()
            .map(|(f, t)| (f.name.clone(), t.clone()))
            .collect();
    assert_eq!(before["note.md"], "# memo");
    // Memo's engine over the same Drive with an empty folder: Todo's stay.
    let memo = a.base.join("memo");
    std::fs::create_dir_all(&memo).unwrap();
    let mut st = glasslet_memo_sync::State::default();
    let mut save = |_: &glasslet_memo_sync::State| {};
    let r = glasslet_memo_sync::engine::sync(
        &memo,
        &mut st,
        &mut save,
        &mut d.clone(),
        &glasslet_memo_sync::Opts {
            allow_deletes: false,
            now: NOW,
            account: "me@example.com".into(),
        },
    );
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    for (f, t) in
        d.0.borrow()
            .files
            .values()
            .filter(|(f, _)| f.name.starts_with("todo/"))
    {
        assert_eq!(&before[&f.name], t);
        assert!(!f.props.contains_key("gone"));
    }
    // And Todo's sync again changes nothing of Memo's.
    a.add(None, "y", NOW + MIN);
    a.ok(&d, NOW + MIN);
    assert!(
        d.0.borrow()
            .files
            .values()
            .any(|(f, t)| f.name == "note.md" && t == "# memo" && !f.props.contains_key("gone"))
    );
}

#[test]
fn backups_never_overwrite_an_earlier_copy() {
    let root = std::env::temp_dir().join(format!(
        "glasslet-todo-backup-{}",
        glasslet_shell::id::new()
    ));
    let data = root.join("data");
    let f = data.join("lists/tasks.json");
    let a = crate::backup::keep(&root.join("b"), &data, &f, "one", NOW).unwrap();
    let b = crate::backup::keep(&root.join("b"), &data, &f, "two", NOW + 1000).unwrap();
    let c = crate::backup::keep(&root.join("b"), &data, &f, "one", NOW + 2000).unwrap();
    assert_ne!(a, b);
    assert_eq!(a, c, "the same content once");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "one");
    assert_eq!(crate::backup::list(&root.join("b")).len(), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_loser_is_kept_even_when_this_pc_changes_nothing() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_y = a.add(None, "y", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    edit(
        &b,
        &task_y,
        &Change {
            title: Some("y by b (older)".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    edit(
        &a,
        &task_y,
        &Change {
            title: Some("y by a (newer)".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    b.ok(&drive, NOW + 4 * MIN);
    let report = a.ok(&drive, NOW + 5 * MIN);
    assert_eq!(report.aside.len(), 1, "{report:?}");
    let kept: String = std::fs::read_dir(a.roots.trash().join("conflicts"))
        .unwrap()
        .flatten()
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect();
    assert!(kept.contains("y by b (older)"));
    settle(&mut [&mut a, &mut b], &drive, NOW + 6 * MIN);
    assert_eq!(b.tasks()[&task_y].1, "y by a (newer)");
}

#[test]
fn signing_out_keeps_the_account_so_another_one_still_asks() {
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    a.ok(&d, NOW);
    let p = glasslet_drive::Paths {
        config_root: a.base.join("cfg"),
        state_root: a.base.join("state"),
    };
    crate::service::clear(&p);
    a.st = State::load(&a.dir);
    assert!(a.st.docs.is_empty() && a.st.account == "me@example.com");
    a.account = "other@example.com".into();
    let r = a.sync(&Fake::new(), NOW + MIN);
    assert!(r.halt.join);
}

#[test]
fn an_app_save_during_a_sync_is_merged_again_not_lost() {
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    edit(
        &a,
        &task_x,
        &Change {
            title: Some("x by a".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    a.ok(&drive, NOW + 3 * MIN);
    let roots = b.roots.clone();
    let saved = Rc::new(Cell::new(false));
    let s2 = saved.clone();
    // While b downloads, b's app saves a new task.
    let mut spy = Spy {
        inner: drive.clone(),
        hook: Some(Box::new(move || {
            Store::load_all(roots.clone())
                .create(
                    None,
                    NewTask {
                        title: "saved meanwhile".into(),
                        ..NewTask::default()
                    },
                    NOW + 4 * MIN,
                )
                .unwrap();
            s2.set(true);
        })),
        on_download: true,
        lock: None,
        held: Rc::default(),
    };
    let opts = b.opts(NOW + 5 * MIN);
    let report = b.sync_with(&mut spy, &opts);
    assert!(saved.get() && report.ok(), "{report:?}");
    let tasks = b.tasks();
    assert_eq!(tasks[&task_x].1, "x by a");
    assert!(tasks.values().any(|v| v.1 == "saved meanwhile"));
    settle(&mut [&mut a, &mut b], &drive, NOW + 6 * MIN);
    assert!(a.tasks().values().any(|v| v.1 == "saved meanwhile"));
}

#[test]
fn a_clock_probe_that_tells_nothing_clears_the_old_measure() {
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    a.ok(&d, NOW);
    // The last upload measured two days off; Drive's times do not move.
    a.st.skew = Some(2 * DAY_MS);
    let r = a.sync(&d, NOW + MIN);
    assert!(r.clock.is_none() && r.ok(), "{r:?}");
    assert!(a.st.skew.is_none());
}

// ------------------------------------------------ Antigravity review (2026-12)

fn drive_doc(d: &Fake, name: &str) -> Option<(RFile, String)> {
    d.0.borrow()
        .files
        .values()
        .find(|(f, _)| f.name == name)
        .cloned()
}

#[test]
fn one_list_deleted_on_two_pcs_settles_on_one_time() {
    // #16: both delete work offline; the later time wins and stays.
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let w = a.store().list_add("work", None, NOW).unwrap();
    a.add(Some(&w), "w1", NOW);
    settle(&mut [&mut a, &mut b], &d, NOW + MIN);
    a.store().list_remove(&w, NOW + 2 * MIN).unwrap();
    b.store().list_remove(&w, NOW + 3 * MIN).unwrap();
    settle(&mut [&mut a, &mut b], &d, NOW + 4 * MIN);
    assert_eq!(a.ok(&d, NOW + 5 * MIN).up, 0, "a sends nothing more");
    assert_eq!(b.ok(&d, NOW + 5 * MIN).up, 0, "b sends nothing more");
}

#[test]
fn a_deleted_list_without_its_time_is_not_from_1970() {
    // #14: deleted.json has not come yet (Syncthing).
    let d = Fake::new();
    let mut a = Pc::new();
    let w = a.store().list_add("work", None, NOW).unwrap();
    a.store().list_remove(&w, NOW).unwrap();
    for e in std::fs::read_dir(a.roots.trash()).unwrap().flatten() {
        if e.path().is_dir() {
            std::fs::remove_file(e.path().join("deleted.json")).unwrap();
            // The list file keeps its last edit's time (a rename): long ago.
            let old = std::time::UNIX_EPOCH + Duration::from_millis((NOW - 200 * DAY_MS) as u64);
            std::fs::File::options()
                .write(true)
                .open(e.path().join(format!("{w}.json")))
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
    }
    a.ok(&d, NOW + MIN);
    let (f, _) = drive_doc(&d, &format!("todo/lists/{w}.json")).unwrap();
    let gone: i64 = f.props["gone"].parse().unwrap();
    assert!(gone > NOW - DAY_MS * 365, "gone = {gone}");
}

#[test]
fn a_restored_list_stays_when_the_pc_lost_its_base() {
    // #17
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let w = a.store().list_add("work", None, NOW).unwrap();
    a.add(Some(&w), "w1", NOW);
    a.store().list_remove(&w, NOW + MIN).unwrap();
    settle(&mut [&mut a, &mut b], &d, NOW + 2 * MIN);
    b.store().list_restore(&w, NOW + 3 * MIN).unwrap();
    b.st = State::default();
    b.ok(&d, NOW + 4 * MIN);
    settle(&mut [&mut a, &mut b], &d, NOW + 5 * MIN);
    assert!(a.store().list(&w).is_some(), "restored everywhere");
}

#[test]
fn a_broken_trash_file_goes_aside_at_the_next_write() {
    // #18: it stopped every sync, and emptying the trash never took it.
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    std::fs::create_dir_all(a.roots.trash()).unwrap();
    std::fs::write(a.roots.trash().join("BROKEN.json"), "{half").unwrap();
    assert!(!a.sync(&d, NOW + MIN).ok());
    a.add(None, "y", NOW + 2 * MIN);
    a.ok(&d, NOW + 3 * MIN);
    assert!(a.roots.trash().join("BROKEN.json.bad").exists());
}

#[test]
fn a_list_deleted_twice_on_one_pc_is_purged_whole() {
    // #28: two folders for one list.
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let w = a.store().list_add("work", None, NOW).unwrap();
    a.add(Some(&w), "w1", NOW);
    a.store().list_remove(&w, NOW + MIN).unwrap();
    settle(&mut [&mut a, &mut b], &d, NOW + 2 * MIN);
    let dir = a.roots.trash().join(format!("list-{w}"));
    let copy = a.roots.trash().join(format!("list-{w}-1"));
    std::fs::create_dir_all(&copy).unwrap();
    for f in std::fs::read_dir(&dir).unwrap().flatten() {
        std::fs::copy(f.path(), copy.join(f.file_name())).unwrap();
    }
    b.store().empty_trash(NOW + 3 * MIN).unwrap();
    settle(&mut [&mut a, &mut b], &d, NOW + 4 * MIN);
    assert!(
        a.store().trash_lists.is_empty() && !dir.exists() && !copy.exists(),
        "{:?} {} {}",
        a.store().trash_lists,
        dir.exists(),
        copy.exists()
    );
}

#[test]
fn an_undo_out_of_a_done_file_survives_a_crash_at_any_request() {
    // #8: the done file loses the task before the list gains it.
    for k in 1..30 {
        let drive = Fake::new();
        let (mut a, mut b) = (Pc::new(), Pc::new());
        let task_x = a.add(None, "x", NOW - 9 * DAY_MS);
        a.store()
            .done(&task_x, Expect::Any, NOW - 8 * DAY_MS)
            .unwrap();
        a.add(None, "y", NOW); // a write: x moves to tasks.done.json
        assert!(
            std::fs::read_to_string(a.roots.done_file("tasks"))
                .unwrap()
                .contains(&task_x)
        );
        settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
        assert!(
            b.store()
                .undone(&task_x, Expect::Any, NOW + 2 * MIN)
                .unwrap()
        );
        let start = drive.0.borrow().calls;
        drive.0.borrow_mut().fail_at = Some(start + k);
        let report = b.sync(&drive, NOW + 3 * MIN);
        drive.0.borrow_mut().fail_at = None;
        a.ok(&drive, NOW + 4 * MIN);
        assert!(
            a.tasks().contains_key(&task_x) || a.store().get(&task_x).is_some(),
            "k={k}"
        );
        settle(&mut [&mut a, &mut b], &drive, NOW + 5 * MIN);
        assert!(!a.store().get(&task_x).unwrap().done, "k={k}");
        if report.ok() {
            break;
        }
    }
}

/// A Drive with Google's clock: `server_now`, and created or updated files
/// stamped with it.
struct Clocked {
    inner: Fake,
    now: i64,
    tell: bool,
}

impl Remote for Clocked {
    fn list(&mut self) -> Result<Vec<RFile>, NetError> {
        self.inner.list()
    }
    fn get(&mut self, id: &str) -> Result<Option<RFile>, NetError> {
        self.inner.get(id)
    }
    fn download(&mut self, id: &str) -> Result<String, NetError> {
        self.inner.download(id)
    }
    fn create(
        &mut self,
        name: &str,
        props: &BTreeMap<String, String>,
        content: &str,
    ) -> Result<RFile, NetError> {
        let mut f = self.inner.create(name, props, content)?;
        f.modified = glasslet_todo_core::Zone::utc().rfc3339(self.now);
        Ok(f)
    }
    fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        props: &BTreeMap<String, Option<String>>,
        content: Option<&str>,
    ) -> Result<RFile, NetError> {
        let mut f = self.inner.update(id, name, props, content)?;
        f.modified = glasslet_todo_core::Zone::utc().rfc3339(self.now);
        Ok(f)
    }
    fn delete(&mut self, id: &str) -> Result<(), NetError> {
        self.inner.delete(id)
    }
    fn server_now(&self) -> Option<i64> {
        self.tell.then_some(self.now)
    }
}

#[test]
fn an_upload_overwritten_by_an_older_generation_is_noticed() {
    // #1: a uploads twice (gen 2, 3) while b's gen 2 is on its way.
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    let task_y = a.add(None, "y", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    edit(
        &b,
        &task_y,
        &Change {
            note: Some("y note by b".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    {
        let d2 = drive.clone();
        let x2 = task_x.clone();
        let a_ref = &mut a;
        let hook = move || {
            edit(
                a_ref,
                &x2,
                &Change {
                    title: Some("x by a".into()),
                    ..Change::default()
                },
                NOW + 3 * MIN,
            );
            assert!(a_ref.sync(&d2, NOW + 3 * MIN).ok());
            edit(
                a_ref,
                &x2,
                &Change {
                    note: Some("x note by a".into()),
                    ..Change::default()
                },
                NOW + 4 * MIN,
            );
            assert!(a_ref.sync(&d2, NOW + 4 * MIN).ok());
        };
        let mut spy = Spy {
            inner: drive.clone(),
            hook: Some(Box::new(hook)),
            on_download: false,
            lock: None,
            held: Rc::default(),
        };
        let opts = b.opts(NOW + 5 * MIN);
        assert!(b.sync_with(&mut spy, &opts).ok());
    }
    let (f, on_drive) = drive_doc(&drive, "todo/lists/tasks.json").unwrap();
    assert!(
        !on_drive.contains("x by a") && f.props["n"] == "2",
        "the race did not happen: {:?}",
        f.props
    );
    a.ok(&drive, NOW + 6 * MIN);
    settle(&mut [&mut a, &mut b], &drive, NOW + 6 * MIN);
    let tasks = b.tasks();
    assert_eq!(
        (tasks[&task_x].1.as_str(), tasks[&task_x].2.as_str()),
        ("x by a", "x note by a")
    );
    assert_eq!(tasks[&task_y].2, "y note by b");
}

/// A deleted list's first sync with a finished repeat (a done file).
fn work_with_history(a: &Pc) -> String {
    let w = a.store().list_add("work", None, NOW).unwrap();
    let rule = glasslet_cal_core::rule::Rule::parse("FREQ=DAILY").unwrap();
    let rep = glasslet_todo_core::Repeat::new(&rule, glasslet_todo_core::RepeatFrom::Due, None);
    let r = a
        .store()
        .create(
            Some(&w),
            NewTask {
                title: "water".into(),
                due: Due::parse("2026-11-28"),
                repeat: Some(rep),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap();
    assert!(a.store().done(&r, Expect::Any, NOW).unwrap());
    assert!(a.roots.done_file(&w).exists());
    w
}

#[test]
fn a_new_list_never_leaves_its_done_file_alone_on_drive() {
    // #2: the done file went up first, the list did not: frozen for good.
    for k in 1..12 {
        let drive = Fake::new();
        let a = Pc::new();
        let w = work_with_history(&a);
        let mut a = a;
        let start = drive.0.borrow().calls;
        drive.0.borrow_mut().fail_at = Some(start + k);
        let report = a.sync(&drive, NOW + MIN);
        drive.0.borrow_mut().fail_at = None;
        let n = names(&drive);
        assert!(
            !n.contains(&format!("todo/lists/{w}.done.json"))
                || n.contains(&format!("todo/lists/{w}.json")),
            "k={k}: {n:?}"
        );
        if report.ok() {
            break;
        }
    }
    // One left alone from before: this PC's list goes up, nothing frozen.
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let w = work_with_history(&a);
    a.ok(&drive, NOW + MIN);
    drive
        .0
        .borrow_mut()
        .files
        .retain(|_, (f, _)| f.name != format!("todo/lists/{w}.json"));
    a.st = State::default();
    let report = a.ok(&drive, NOW + 2 * MIN);
    assert!(report.frozen.is_empty(), "{report:?}");
    b.ok(&drive, NOW + 3 * MIN);
    assert!(b.store().list(&w).is_some());
}

#[test]
fn a_clock_a_year_ahead_stops_by_google_s_clock_and_mid_upload() {
    // #3: Drive's times are all in this PC's past: only Google's clock tells.
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    let year = 365 * DAY_MS;
    let mut c = Clocked {
        inner: d.clone(),
        now: NOW,
        tell: true,
    };
    let r = a.sync_with(&mut c, &a.opts(NOW + year));
    assert!(r.clock.is_some() && names(&d).is_empty(), "{r:?}");
    // Without Google's clock, the first upload's time tells: it stops there.
    let mut c = Clocked {
        inner: d.clone(),
        now: NOW,
        tell: false,
    };
    let r = a.sync_with(&mut c, &a.opts(NOW + year));
    assert!(r.clock.is_some() && r.up == 1, "{r:?}");
}

#[test]
fn a_twin_that_does_not_read_is_not_merged_away() {
    // #4
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    a.add(None, "x", NOW);
    settle(&mut [&mut a, &mut b], &d, NOW + MIN);
    let (_, text) = drive_doc(&d, "todo/lists/tasks.json").unwrap();
    let props: BTreeMap<String, String> = [("k".to_string(), "todo-list".to_string())].into();
    d.clone()
        .create(
            "todo/lists/tasks.json",
            &props,
            &text.replace("\"v\": 1", "\"v\": 2"),
        )
        .unwrap();
    let r = b.sync(&d, NOW + 2 * MIN);
    assert!(!r.frozen.is_empty(), "{r:?}");
    assert_eq!(
        d.0.borrow()
            .files
            .values()
            .filter(|(f, _)| f.props.contains_key("dup"))
            .count(),
        0
    );
}

#[test]
fn a_lost_done_file_base_does_not_bring_a_deleted_list_back() {
    // #10: the list file's base without its done file's read as "empty".
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let w = work_with_history(&a);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    std::fs::remove_file(
        b.dir
            .join("sync-base")
            .join(format!("todo/lists/{w}.done.json")),
    )
    .unwrap();
    a.store().list_remove(&w, NOW + 2 * MIN).unwrap();
    a.ok(&drive, NOW + 3 * MIN);
    let mut opts = b.opts(NOW + 4 * MIN);
    opts.allow_deletes = true; // its open repeat goes to the trash with it
    let report = b.sync_with(&mut drive.clone(), &opts);
    assert!(
        report.ok() && report.restored_lists.is_empty() && b.store().list(&w).is_none(),
        "{report:?}"
    );
}

#[test]
fn a_task_moved_into_a_list_this_pc_cannot_read_is_not_sent_back() {
    // #11: a newer Glasslet moved x from tasks into its v2 list work.
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let work = a.store().list_add("work", None, NOW).unwrap();
    let task_x = a.add(None, "x", NOW);
    let task_y = a.add(None, "y", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    let doc = |n: &str| drive_doc(&drive, n).unwrap();
    let (tf, tt) = doc("todo/lists/tasks.json");
    let (wf, wt) = doc(&format!("todo/lists/{work}.json"));
    let mut tv: serde_json::Value = serde_json::from_str(&tt).unwrap();
    let mut wv: serde_json::Value = serde_json::from_str(&wt).unwrap();
    let items = tv["items"].as_array_mut().unwrap();
    let p = items
        .iter()
        .position(|t| t["id"] == task_x.as_str())
        .unwrap();
    let item = items.remove(p);
    tv["gone"] = serde_json::json!([{"id": task_x, "at": glasslet_todo_core::Zone::utc().rfc3339(NOW + 2 * MIN), "why": "moved", "to": work}]);
    wv["v"] = serde_json::json!(2);
    wv["items"].as_array_mut().unwrap().push(item);
    let (tt2, wt2) = (
        serde_json::to_string_pretty(&tv).unwrap() + "\n",
        serde_json::to_string_pretty(&wv).unwrap() + "\n",
    );
    drive
        .clone()
        .update(&tf.id, None, &BTreeMap::new(), Some(&tt2))
        .unwrap();
    drive
        .clone()
        .update(&wf.id, None, &BTreeMap::new(), Some(&wt2))
        .unwrap();
    edit(
        &b,
        &task_y,
        &Change {
            title: Some("y2".into()),
            ..Change::default()
        },
        NOW + 3 * MIN,
    );
    let report = b.sync(&drive, NOW + 4 * MIN);
    assert!(b.tasks().contains_key(&task_x), "x stays on b");
    assert_eq!(
        doc("todo/lists/tasks.json").1,
        tt2,
        "x not sent back into tasks: {report:?}"
    );
}

#[test]
fn a_new_tombstone_alone_makes_a_new_base() {
    // #15: a restore changes only the tombstone; the base before it is kept.
    let dir = std::env::temp_dir().join(format!(
        "glasslet-todo-sync-st-{}",
        glasslet_shell::id::new()
    ));
    let mut st = State::default();
    st.agree(
        &dir,
        "todo/lists/w.json",
        "F",
        1,
        "m",
        &Agreed {
            text: "text",
            deleted: Some(5),
        },
    )
    .unwrap();
    st.agree(
        &dir,
        "todo/lists/w.json",
        "F",
        2,
        "m",
        &Agreed {
            text: "text",
            deleted: None,
        },
    )
    .unwrap();
    let ds = &st.docs["todo/lists/w.json"];
    assert_eq!((ds.prev_n, ds.prev_deleted, ds.deleted), (1, Some(5), None));
    assert!(st.prev_base(&dir, "todo/lists/w.json").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bad_trash_file_seen_on_a_second_read_still_stops() {
    // #20: the guards run again after an app saved meanwhile.
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    edit(
        &a,
        &task_x,
        &Change {
            title: Some("x by a".into()),
            ..Change::default()
        },
        NOW + 2 * MIN,
    );
    a.ok(&drive, NOW + 2 * MIN);
    let trash = b.roots.trash();
    let mut spy = Spy {
        inner: drive.clone(),
        hook: Some(Box::new(move || {
            std::fs::create_dir_all(&trash).unwrap();
            std::fs::write(trash.join("BROKEN.json"), "{half").unwrap();
        })),
        on_download: true,
        lock: None,
        held: Rc::default(),
    };
    let opts = b.opts(NOW + 3 * MIN);
    let report = b.sync_with(&mut spy, &opts);
    assert!(
        !report.ok() && report.frozen.iter().any(|f| f == "todo/trash.json"),
        "{report:?}"
    );
}

#[test]
fn live_tasks_deleted_for_good_elsewhere_ask_first() {
    // #23 (a): purging every live task is a mass delete too.
    let d = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let ids: Vec<String> = (0..4).map(|i| a.add(None, &format!("t{i}"), NOW)).collect();
    settle(&mut [&mut a, &mut b], &d, NOW + MIN);
    for id in &ids {
        b.store().purge(id, NOW + 2 * MIN).unwrap();
    }
    b.ok(&d, NOW + 3 * MIN);
    let r = a.sync(&d, NOW + 4 * MIN);
    assert!(
        r.blocked.is_some() && r.halt.can_allow && !r.halt.trash_stop,
        "{r:?}"
    );
    assert_eq!(a.tasks().len(), 4);
}

#[test]
fn a_sync_that_never_reached_drive_keeps_the_bases() {
    // #30
    let d = Fake::new();
    let mut a = Pc::new();
    a.add(None, "x", NOW);
    a.ok(&d, NOW);
    a.st.root = "/elsewhere".into();
    let start = d.0.borrow().calls;
    d.0.borrow_mut().fail_at = Some(start + 1);
    assert!(!a.sync(&d, NOW + MIN).ok());
    assert!(a.dir.join("sync-base").exists() && !a.st.docs.is_empty() && a.st.root == "/elsewhere");
}

#[test]
fn http_dates_read() {
    assert_eq!(
        crate::service::http_date_ms("Thu, 03 Dec 2026 10:00:00 GMT"),
        glasslet_todo_core::model::ms_of(Some("2026-12-03T10:00:00Z"))
    );
    assert_eq!(crate::service::http_date_ms("nonsense"), None);
}

#[test]
fn a_list_deleted_and_emptied_before_a_sync_goes_everywhere() {
    // #6 end to end: no live list left on Drive, no ping-pong.
    let drive = Fake::new();
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let work = a.store().list_add("work", None, NOW).unwrap();
    a.add(Some(&work), "w1", NOW);
    settle(&mut [&mut a, &mut b], &drive, NOW + MIN);
    a.store().list_remove(&work, NOW + 2 * MIN).unwrap();
    a.store().empty_trash(NOW + 2 * MIN).unwrap();
    let mut opts = b.opts(NOW + 3 * MIN);
    a.ok(&drive, NOW + 3 * MIN);
    opts.allow_deletes = true; // an open task goes for good
    let report = b.sync_with(&mut drive.clone(), &opts);
    assert!(report.ok(), "{report:?}");
    settle(&mut [&mut a, &mut b], &drive, NOW + 4 * MIN);
    assert!(a.store().list(&work).is_none() && b.store().list(&work).is_none());
    assert!(b.store().trash_lists.is_empty());
    assert_eq!(
        a.ok(&drive, NOW + 5 * MIN).up + b.ok(&drive, NOW + 5 * MIN).up,
        0
    );
}
