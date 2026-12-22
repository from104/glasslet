//! The mirror against a fake Google Tasks server and a fake Drive, PCs as
//! temporary folders (TODO-SYNC-DESIGN §15 "Tasks 거울"). No network, no
//! Google account. Times are minutes after `NOW`.

use std::cell::{Cell, RefCell, RefMut};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use glasslet_drive::fake::Fake;
use glasslet_drive::remote::Remote;
use glasslet_drive::{Config, Paths, account};
use glasslet_memo_sync as memo;
use glasslet_todo_core::{Due, Expect, NewTask, Place, Store, tree};

use super::api::{GTask, Origin, TErr};
use super::fake::{Fail, FakeTasks, Server};
use super::gstate::{self, GState};
use super::mirror::{Env, Opts, Pace, Report, gid};
use super::pairs::{self, Pairs};
use super::service;
use crate::tests::{DAY, NOW, Pc, Temp, at, two};

/// One mirror run for `acct`, on a clock that only its own waits move.
fn run(pc: &Pc, d: Option<&Fake>, acct: Option<&str>, o: &Opts) -> Report {
    let t = Cell::new(0i64);
    let mut env = Env {
        clock: &mut || t.get(),
        sleep: &mut |ms| t.set(t.get() + ms),
    };
    let dir = acct.map_or(pc.dir.clone(), |id| pc.dir.join("gtasks").join(id));
    let (mut g, mut d) = (pc.g.clone(), d.cloned());
    pc.google().lock = pc.roots.state.exists().then(|| pc.roots.state.clone());
    let remote = d.as_mut().map(|d| d as &mut dyn Remote);
    service::run_with_for(&pc.roots, &dir, acct, &mut g, remote, o, &mut env)
}

impl Pc {
    fn mirror_with(&self, min: i64, set: impl FnOnce(&mut Opts)) -> Report {
        let mut o = Opts::new(at(min));
        set(&mut o);
        run(self, Some(&self.d), None, &o)
    }
    /// A mirror run that must end well.
    fn mirror(&self, min: i64) -> Report {
        let r = self.mirror_with(min, |_| {});
        assert!(r.ok() && r.errors.is_empty(), "{r:?}");
        r
    }
    /// A mirror run without Drive: the pairs stay on this PC.
    fn mirror_apart(&self) {
        assert!(run(self, None, None, &Opts::new(NOW)).ok());
        let writes = self.google().writes;
        let r = run(self, None, None, &Opts::new(NOW));
        assert!(r.ok() && !r.changed_here, "{r:?}");
        assert_eq!(self.google().writes, writes, "the second run sends nothing");
    }
    /// Drive, the mirror, and Drive again when the mirror changed this PC.
    fn round(&mut self, min: i64) -> Report {
        self.drive(min);
        let r = self.mirror(min);
        if r.changed_here {
            self.drive(min);
        }
        r
    }
    /// A run sends nothing (no echo loop) and changes nothing here.
    #[track_caller]
    fn quiet(&self, min: i64) {
        let from = self.google().log.len();
        let r = self.mirror(min);
        let moved = (r.sent, r.received, r.placed_here, r.placed_there);
        assert!(!r.changed_here && moved == (0, 0, 0, 0), "{r:?}");
        let log = self.google().log.split_off(from);
        let read = |l: &String| l.starts_with("list ") || l.starts_with("get ") || l == "tasklists";
        assert!(log.iter().all(read), "a quiet run wrote: {log:?}");
    }
    fn google(&self) -> RefMut<'_, Server> {
        self.g.0.borrow_mut()
    }
    fn pairs(&self) -> Pairs {
        service::load_for(&self.roots, None, NOW).unwrap()
    }
    fn gs(&self) -> GState {
        GState::load(&self.dir)
    }
    /// The Google list of a Glasslet list.
    fn glist(&self, list: &str) -> String {
        self.pairs().lists[list].clone()
    }
    /// The Google id of a task (or of a repeat's occurrence).
    fn gid(&self, key: &str) -> String {
        self.pairs().tasks[key].g.clone()
    }
    fn there(&self, key: &str) -> GTask {
        let g = self.gid(key);
        self.google().tasks[&g].1.clone()
    }
    /// The user edits a task in Google's app.
    fn edit_there(&self, key: &str, f: impl FnOnce(&mut GTask)) {
        self.google().edit(&self.gid(key), f);
    }
    /// The id of the task with this title.
    fn id(&self, title: &str) -> String {
        let s = self.store();
        let mut all = s.all_tasks();
        all.find(|(_, _, t)| t.title == title).unwrap().2.id.clone()
    }
    fn under(&self, id: &str, parent: &str, min: i64) {
        self.place(id, Some(parent), &Place::Bottom, min);
    }
    fn set_due(&self, id: &str, due: &str, min: i64) {
        self.edit(id, min, |c| c.due = Some(Due::parse(due)));
    }
    fn open_titles(&self) -> Vec<String> {
        let s = self.store();
        let open = s.all_tasks().filter(|(_, _, t)| !t.done);
        let mut v: Vec<String> = open.map(|(_, _, t)| t.title.clone()).collect();
        v.sort();
        v
    }
    fn lists_named(&self, name: &str) -> Vec<String> {
        let all = self.store().lists.into_iter().map(|e| e.list);
        all.filter(|l| l.name.trim().eq_ignore_ascii_case(name))
            .map(|l| l.id)
            .collect()
    }
    /// A Glasslet list's open tasks in hand order, subtasks as `"  title"`.
    fn outline(&self, list: &str) -> Vec<String> {
        let s = self.store();
        let l = s.list(list).unwrap();
        let mut top = l.items.clone();
        top.retain(|t| !t.done && tree::parent_in(l, t).is_none());
        top.sort_by(|a, b| (&a.order, &a.id).cmp(&(&b.order, &b.id)));
        let mut out = Vec::new();
        for t in top {
            let kids = tree::children(l, &t.id);
            out.push(t.title);
            let rows = kids.iter().map(|k| s.get(k).unwrap());
            out.extend(rows.map(|t| format!("  {}", t.title)));
        }
        out
    }
    /// The list reads `want` here and in Google, in this order.
    #[track_caller]
    fn both<S: AsRef<str>>(&self, list: &str, want: &[S]) {
        let want: Vec<&str> = want.iter().map(AsRef::as_ref).collect();
        assert_eq!(self.outline(list), want, "here");
        assert_eq!(self.google().outline(&self.glist(list)), want, "in Google");
    }
}

/// Rounds of `a` and `b` in turn; how often lists were joined.
fn meet(a: &mut Pc, b: &mut Pc, minutes: std::ops::Range<i64>) -> usize {
    let mut joined = 0;
    for min in minutes {
        joined += a.round(min).lists_joined.len() + b.round(min).lists_joined.len();
    }
    a.drive(20);
    joined
}

/// Both mirror before Drive met, and b does not see a's Google list: two
/// Google lists.
fn mirror_at_once(a: &Pc, b: &Pc) {
    a.mirror(0);
    let of_a = std::mem::take(&mut a.google().lists);
    b.mirror_apart();
    a.google().lists.splice(0..0, of_a);
}

#[test]
fn first_mirror_makes_the_list_and_every_task_and_done_goes_both_ways() {
    let pc = Pc::new();
    let (a, b, c) = (pc.add("buy milk"), pc.add("call mom"), pc.add("finished"));
    pc.set_due(&a, "2026-12-24T09:30", 0);
    pc.annotate(&b, "about Sunday", 0);
    pc.done(&c, 0);
    let r = pc.mirror(0);
    let counts = (r.created_there, r.created_here, r.received);
    assert_eq!(counts, (3, 0, 0), "{r:?}");
    let ga = pc.there(&a);
    assert_eq!(ga.due.as_deref(), Some("2026-12-24"));
    assert!(ga.title == "buy milk" && !ga.completed);
    assert_eq!(pc.there(&b).notes, "about Sunday");
    assert!(pc.there(&c).completed);
    assert_eq!(pc.google().lists.len(), 1);
    assert_eq!(pc.google().tasks.len(), 3);
    // gtasks.json is in the data folder and on Drive as its own document.
    assert!(service::file_for(&pc.roots, None).exists());
    let docs = pc.d.0.borrow().files.clone();
    assert!(docs.values().any(|(f, _)| f.name == pairs::DOC));
    // Memo's engine over the same Drive leaves Todo's documents alone.
    let folder = pc.base.0.join("memo");
    std::fs::create_dir_all(&folder).unwrap();
    let opts = memo::Opts {
        allow_deletes: false,
        now: NOW,
        account: "me@example.com".into(),
    };
    let (mut st, mut drive) = (memo::State::default(), pc.d.clone());
    let r = memo::engine::sync(&folder, &mut st, &mut |_| {}, &mut drive, &opts);
    assert!(
        r.errors.is_empty() && pc.d.0.borrow().files == docs,
        "{r:?}"
    );
    pc.quiet(1);
    pc.quiet(DAY + 1); // a full listing too
    // Finished, and back again, each side.
    for (min, done) in [(DAY + 2, true), (DAY + 4, false)] {
        if done {
            pc.done(&a, min);
        } else {
            pc.store().undone(&a, Expect::Any, at(min)).unwrap();
        }
        pc.edit_there(&b, |t| t.completed = done);
        pc.mirror(min);
        assert_eq!((pc.there(&a).completed, pc.task(&b).done), (done, done));
        pc.quiet(min + 1);
    }
    // Finished and cleared in Google ("hidden"): finished here, not deleted.
    pc.edit_there(&a, |t| (t.completed, t.hidden) = (true, true));
    pc.mirror(DAY + 6);
    assert!(pc.task(&a).done);
    pc.quiet(DAY + 7);
}

#[test]
fn edits_go_and_come_by_field_and_glasslet_wins_a_clash() {
    let pc = Pc::new();
    let (long_t, long_n) = ("가".repeat(1100), "n".repeat(9000));
    let [a, b, clash, long] = ["a", "b", "c", &long_t].map(|t| pc.add(t));
    pc.set_due(&a, "2026-12-24", 0);
    pc.set_due(&b, "2026-12-24T09:30", 0);
    pc.annotate(&long, &long_n, 0);
    pc.mirror(0);
    let cut = pc.there(&long);
    assert_eq!((cut.title.chars().count(), cut.notes.len()), (1024, 8192));
    // Edited here: only that field goes.
    pc.rename(&a, "a2", 1);
    assert_eq!(pc.mirror(1).sent, 1);
    assert_eq!(pc.there(&a).title, "a2");
    let sent = pc.google().log.pop().unwrap();
    let only = "notes: None, due: None, completed: None";
    assert!(sent.starts_with("patch") && sent.contains(only), "{sent}");
    // Edited in Google; c's title here too.
    for id in [&b, &clash, &long] {
        pc.edit_there(id, |t| {
            t.title = "google".into();
            t.notes = "note".into();
            t.due = Some("2026-12-26".into());
        });
    }
    pc.rename(&clash, "glasslet", 2);
    let r = pc.mirror(2);
    assert_eq!(r.aside, 1, "{r:?}");
    let t = pc.task(&b);
    assert_eq!([t.title, t.note], ["google", "note"]);
    assert_eq!(t.due, Due::parse("2026-12-26T09:30"), "the time stays");
    let t = pc.task(&clash);
    assert_eq!([t.title, t.note], ["glasslet", "note"], "both taken");
    assert_eq!(pc.there(&clash).title, "glasslet");
    let kept = pc.conflicts();
    assert!(kept.contains("\"google\"") && kept.contains("google-tasks"));
    let t = pc.task(&long);
    assert!(
        t.title == long_t && t.note == long_n,
        "no cut text comes back"
    );
    pc.quiet(3);
    pc.edit_there(&b, |t| t.due = None);
    pc.set_due(&a, "2026-12-31", 4);
    pc.mirror(4);
    assert_eq!(pc.task(&b).due, None);
    assert_eq!(pc.there(&a).due.as_deref(), Some("2026-12-31"));
    // A pair without a base (another PC's, or a lost state): Glasslet's
    // values go, Google's are kept aside.
    std::fs::remove_file(gstate::path(&pc.dir)).unwrap();
    pc.edit_there(&a, |t| t.title = "google".into());
    let r = pc.mirror(5);
    assert_eq!(
        (r.aside, pc.there(&a).title),
        (2, "a2".into()),
        "a, long: {r:?}"
    );
    assert_eq!(pc.task(&a).title, "a2");
}

#[test]
fn deletes_and_moves_each_side_and_an_edit_beats_a_google_delete() {
    let pc = Pc::new();
    let [gone, deleted, edited, stays, m, n] = ["a", "b", "c", "e", "m", "n"].map(|t| pc.add(t));
    let w = pc.list("work");
    pc.mirror(0);
    let gw = pc.glist(&w);
    let [ga, gb, gc, gm, gn] = [&gone, &deleted, &edited, &m, &n].map(|id| pc.gid(id));
    // Google deletes a and c, but this PC edited c since: the edit wins.
    pc.google().delete(&ga);
    pc.store().delete(&deleted, at(1)).unwrap();
    pc.google().delete(&gc);
    pc.rename(&edited, "c2", 1);
    pc.store().move_to(&m, &w, at(1)).unwrap();
    pc.google().move_to(&gn, &gw).unwrap();
    let r = pc.mirror(1);
    assert_eq!(r.to_trash, 1, "{r:?}");
    assert!(!pc.has(&gone) && pc.store().trash.iter().any(|t| t.task.id == gone));
    assert!(pc.google().tasks[&gb].1.deleted);
    assert!(pc.task(&edited).title == "c2" && pc.gid(&edited) != gc);
    let dropped = pc.pairs().dropped;
    assert!(dropped.contains_key(&ga) && dropped.contains_key(&gc));
    assert_eq!((pc.gid(&m), pc.gid(&n)), (gm, gn));
    assert_eq!([pc.list_of(&m), pc.list_of(&n)], [w.clone(), w]);
    assert_eq!(pc.google().titles(&gw), ["m", "n"]);
    pc.quiet(2);
    // Restored from the trash: made again in Google.
    pc.store().restore(&gone, at(3)).unwrap();
    pc.mirror(3);
    assert!(pc.gid(&gone) != ga && pc.has(&stays));
    assert_eq!(pc.google().titles(&pc.glist("tasks")), ["a", "c2", "e"]);
}

#[test]
fn only_deleted_or_404_count_as_deleted_and_a_deleted_list_deletes_no_task() {
    let pc = Pc::new();
    let work = pc.list("work"); // empty: it does not put off the day's full listing
    let (a, b) = (pc.add("a"), pc.add("b"));
    pc.mirror(0);
    pc.mirror(DAY / 2);
    assert_eq!(pc.gs().full_at, NOW);
    // a vanishes from listings entirely (Google forgot it): a get says 404.
    let forget = |id: &str| pc.google().tasks.remove(&pc.gid(id));
    forget(&a);
    assert_eq!(pc.mirror(DAY + 1).to_trash, 1);
    assert!(pc.has(&b) && !pc.there(&b).deleted);
    // An incremental listing never reads "not listed" as deleted.
    let c = pc.add("c");
    pc.add_to(&work, "w1");
    pc.mirror(DAY + 2);
    pc.mirror(DAY + 3); // reads the list whole: the insert numbered it again
    forget(&c);
    pc.mirror(DAY + 4);
    assert!(pc.has(&c));
    // Google's list deleted: that list is off, the tasks stay, not made again.
    let gw = pc.glist(&work);
    pc.google().drop_list(&pc.glist("tasks"));
    let r = pc.mirror(DAY + 5);
    assert!(!r.notes.is_empty() && pc.has(&b) && pc.has(&c), "{r:?}");
    assert!(pc.gs().lists_off.contains_key("tasks"));
    assert_eq!(pc.google().lists.len(), 1);
    // Glasslet's list deleted: Google's stays.
    pc.store().list_remove(&work, at(DAY + 6)).unwrap();
    pc.mirror(DAY + 6);
    assert_eq!(pc.google().titles(&gw), ["w1"]);
}

#[test]
fn many_google_deletes_stop_until_allowed() {
    let pc = Pc::new();
    let ids = pc.add_many(4);
    pc.mirror(0);
    for (i, id) in ids.iter().enumerate() {
        let g = pc.gid(id);
        pc.google().delete(&g);
        if i % 2 == 0 {
            pc.google().tasks.remove(&g); // gone from a full listing
        }
    }
    let r = pc.mirror_with(DAY + 1, |_| {});
    assert!(r.blocked.is_some() && r.to_trash == 0, "{r:?}");
    assert_eq!(pc.open_titles().len(), 4);
    let r = pc.mirror_with(DAY + 2, |o| o.allow_deletes = true);
    assert_eq!((r.to_trash, pc.store().trash.len()), (4, 4), "{r:?}");
}

#[test]
fn repeats_mirror_only_the_open_occurrence() {
    let pc = Pc::new();
    let r = pc.add_daily("tasks", "water plants", "2026-12-03");
    let w = pc.list("work");
    let key = |day: u32| format!("{r}@2026-12-{day:02}");
    let due = |day: u32| Due::parse(&format!("2026-12-{day:02}"));
    pc.mirror(0);
    let k1 = pc.gid(&key(3));
    // Done here: the old item finished in Google, a new one for the next occurrence.
    pc.done(&r, 1);
    pc.mirror(1);
    assert!(pc.google().tasks[&k1].1.completed && pc.gid(&key(4)) != k1);
    assert_eq!(pc.there(&key(4)).due.as_deref(), Some("2026-12-04"));
    // Done in Google: done here (that occurrence), then a new item.
    pc.edit_there(&key(4), |t| t.completed = true);
    pc.mirror(3);
    assert_eq!(pc.task(&r).due, due(5));
    pc.mirror(4);
    let k3 = pc.gid(&key(5));
    // Moved to a list and on without finishing (skip): the same item gets
    // both, and the task is not moved back here.
    pc.store().move_to(&r, &w, at(5)).unwrap();
    pc.store().skip(&r, at(5)).unwrap();
    pc.mirror(5);
    pc.mirror(6);
    assert_eq!((pc.gid(&key(6)), pc.list_of(&r)), (k3, w.clone()));
    assert_eq!(pc.google().titles(&pc.glist(&w)), ["water plants"]);
    assert_eq!(pc.there(&key(6)).due.as_deref(), Some("2026-12-06"));
    assert!(!pc.pairs().tasks.contains_key(&key(5)));
    // A date changed in Google is not taken for a repeat.
    pc.edit_there(&key(6), |t| t.due = Some("2026-12-20".into()));
    pc.mirror(7);
    assert_eq!(pc.task(&r).due, due(6));
    // Deleted in Google: nothing here; made again at the next occurrence.
    pc.google().delete(&pc.gid(&key(6)));
    pc.mirror(8);
    assert!(pc.has(&r) && pc.google().outline(&pc.glist(&w)).is_empty());
    pc.done(&r, 9);
    pc.mirror(9);
    assert_eq!(pc.google().outline(&pc.glist(&w)), ["water plants"]);
    assert_eq!(pc.there(&key(7)).due.as_deref(), Some("2026-12-07"));
    pc.quiet(10);
}

#[test]
fn google_new_items_come_with_an_id_made_from_google_ids_and_pages_are_read_to_the_end() {
    let pc = Pc::new();
    pc.add("mine");
    pc.mirror(0);
    let tl = pc.glist("tasks");
    pc.google().page_size = 3;
    let add = |i: usize| pc.google().user_add(&tl, &format!("phone {i}"));
    let ids: Vec<String> = (0..11).map(add).collect();
    pc.google().edit(&ids[10], |t| t.completed = true);
    pc.google().user_add(&tl, "   "); // no title yet: left for later
    let docs = pc.google().user_add(&tl, "from Docs"); // assigned: never taken
    pc.google().edit(&docs, |t| t.origin = Origin::Assigned);
    let r = pc.mirror(1);
    assert_eq!(r.created_here, 11, "{r:?}");
    for (i, g) in ids.iter().enumerate() {
        assert_eq!(pc.task(&gid(&tl, g)).title, format!("phone {i}"));
    }
    assert!(pc.task(&gid(&tl, &ids[10])).done);
    // The untitled item does not make every run read the list whole.
    pc.google().page_size = 100;
    pc.quiet(2);
    let before = pc.google().requests;
    pc.quiet(3);
    let n = pc.google().requests - before;
    assert!(n <= 2, "tasklists and one incremental listing: {n}");
}

#[test]
fn a_crash_at_any_request_loses_nothing_and_makes_no_twins() {
    for case in 2.. {
        let (k, answered) = (case / 2, case % 2 == 0);
        let pc = Pc::new();
        let (edited, noted) = (pc.add("a"), pc.add("b"));
        pc.add("c");
        pc.mirror(0);
        pc.add("new here");
        pc.rename(&edited, "a2", 1);
        pc.edit_there(&noted, |t| t.notes = "from phone".into());
        pc.google().user_add(&pc.glist("tasks"), "new there");
        pc.list("work");
        // A crash: only what was saved before request k is left.
        let cut = pc.google().requests + k;
        let files = [gstate::path(&pc.dir), service::file_for(&pc.roots, None)];
        let snap = Rc::new(RefCell::new(None));
        let (s, g, d, fs) = (snap.clone(), pc.g.clone(), pc.d.clone(), files.clone());
        pc.google().probe = Some(Box::new(move || {
            if g.0.borrow().requests + 1 == cut {
                let saved = fs.clone().map(|p| std::fs::read(p).unwrap());
                *s.borrow_mut() = Some((saved, d.0.borrow().files.clone()));
            }
        }));
        let before = Fail::Before(TErr::Net("cut".into()));
        let fail = if answered { before } else { Fail::After };
        pc.google().fail.insert(cut, fail);
        pc.mirror_with(1, |_| {});
        pc.google().probe = None;
        let Some((saved, drive)) = snap.take() else {
            assert!(k > 6, "{k}");
            return; // the run has fewer requests
        };
        for (path, bytes) in files.iter().zip(saved) {
            std::fs::write(path, bytes).unwrap();
        }
        pc.d.0.borrow_mut().files = drive;
        pc.mirror(2);
        pc.mirror(3);
        pc.quiet(4);
        let want = ["a2", "b", "c", "new here", "new there"];
        assert_eq!(pc.open_titles(), want, "{k} {answered}");
        let there = pc.google().titles(&pc.glist("tasks"));
        assert_eq!(there, want, "{k} {answered}");
        assert_eq!(pc.google().lists.len(), 2, "{k} {answered}: a twin list");
        assert_eq!(pc.task(&noted).note, "from phone");
    }
}

#[test]
fn rate_limits_and_server_errors_back_off_and_go_on() {
    let pc = Pc::new();
    pc.add_many(5);
    // A 429 and a 503 once each: waited for, the run finishes.
    let fail = |n: usize, e: TErr| pc.google().fail.insert(n, Fail::Before(e));
    fail(3, TErr::Limit("slow down".into()));
    fail(5, TErr::Server(503, "busy".into()));
    assert_eq!(pc.mirror(0).created_there, 5);
    let was = pc.gs();
    assert!(was.slow_ms >= 500);
    // Limits every time from here: the run stops, says it goes on, keeps its place.
    pc.add("later");
    pc.google().fail_after(2, TErr::Limit("quota".into()));
    let r = pc.mirror_with(1, |_| {});
    assert!(r.pace != Pace::Done && !r.errors.is_empty(), "{r:?}");
    let gs = pc.gs();
    assert!(r.off.is_none() && gs.more && gs.slow_ms > 500);
    assert_eq!(gs.cursor, was.cursor, "the listing place did not move");
    pc.google().fail_from = None;
    pc.mirror(2);
    let want = ["later", "t0", "t1", "t2", "t3", "t4"];
    assert_eq!(pc.google().titles(&pc.glist("tasks")), want);
    // A revoked sign-in or a refused scope: off, nothing here changed.
    pc.google().fail_after(1, TErr::Auth("revoked".into()));
    let r = pc.mirror_with(3, |_| {});
    assert!(r.auth && r.off.unwrap().contains("Sign in again"));
    assert_ne!(pc.gs().off_note, "");
    pc.google().fail_after(1, TErr::Denied("scope".into()));
    let r = pc.mirror_with(4, |_| {});
    assert!(!r.auth && r.off.is_some());
    assert_eq!(pc.open_titles(), want);
}

#[test]
fn a_run_stops_at_its_limits_and_the_next_goes_on() {
    let pc = Pc::new();
    pc.add_many(25);
    // The day's cap: nothing more until tomorrow.
    let r = pc.mirror_with(-DAY, |o| o.day_max = 3);
    assert!(r.pace == Pace::Later && !r.notes.is_empty(), "{r:?}");
    assert_eq!(pc.mirror_with(1 - DAY, |o| o.day_max = 3).requests, 0);
    // Two writes a second, 3 seconds: a few writes, then "more".
    let r = pc.mirror_with(0, |o| o.max_ms = 3000);
    assert!(r.pace != Pace::Done && r.created_there < 10, "{r:?}");
    let mut done = (1..20).map(|min| {
        let r = pc.mirror_with(min, |o| o.max_requests = 8);
        assert!(r.errors.is_empty() && r.requests <= 8, "{r:?}");
        r.pace == Pace::Done
    });
    assert!(done.position(|d| d).unwrap() >= 2);
    assert_eq!(pc.google().titles(&pc.glist("tasks")), pc.open_titles());
    pc.quiet(30);
}

#[test]
fn first_run_backs_up_and_another_account_starts_over() {
    // Another account does not use the old one's ids (agy 2차 #5b).
    let mut pc = Pc::new();
    pc.add("Buy milk");
    let bk = pc.base.0.join("backup");
    let run = |pc: &Pc, account: &str, min: i64| {
        let r = pc.mirror_with(min, |o| {
            o.account = account.into();
            o.backup_root = Some(bk.clone());
        });
        assert!(r.ok() && pc.gs().account == account, "{r:?}");
        r.notes.concat()
    };
    let backed_up = |part: &str| {
        let all = crate::backup::list(&bk);
        all.iter().any(|f| f.to_string_lossy().contains(part))
    };
    run(&pc, "a@example.com", 0);
    assert!(backed_up("lists") && pc.gs().backed_up);
    assert_eq!(run(&pc, "a@example.com", 1), "");
    // Another account: its own Google Tasks.
    (pc.d, pc.g) = (Fake::new(), FakeTasks::numbered_from(0));
    assert!(run(&pc, "b@example.com", 2).contains("b@example.com"));
    assert_eq!(pc.google().titles(&pc.glist("tasks")), ["Buy milk"]);
    assert!(pc.gs().lists_off.is_empty());
    assert!(backed_up(pairs::FILE), "the old pairs were kept");
}

#[test]
fn turning_on_needs_the_scope_waits_for_a_run_and_a_refusal_forgets_it() {
    let base = Temp::new();
    let p = Paths::under(base.0.clone());
    let drive = "https://www.googleapis.com/auth/drive.appdata";
    let sign_in = |scopes: &[&str]| {
        let c = Config::load(&p).with_drive("a@b", scopes);
        c.save(&p).unwrap();
    };
    sign_in(&[drive]);
    assert!(service::set_on(&p, true, &[]).is_err());
    sign_in(&[drive, super::SCOPE]);
    // The switch waits for a run, which would save its state over it
    // (agy implementation audit #10).
    let lock = account::lock(&p).unwrap();
    let (held, wait) = (std::time::Instant::now(), Duration::from_millis(300));
    let t = std::thread::spawn(move || {
        std::thread::sleep(wait);
        drop(lock);
    });
    service::set_on(&p, true, &["L1".to_string()]).unwrap();
    assert!(held.elapsed() >= wait, "the switch did not wait");
    t.join().unwrap();
    let s = service::status(&p);
    assert!(s.on && s.scope && s.only == Some(vec!["L1".to_string()]));
    let todo = Config::load(&p).todo_sync.todo;
    assert!(!todo, "the mirror runs without Todo's Drive sync (S9)");
    // Off by hand: the tasks and the pairs stay.
    let roots = crate::service::roots(&p).unwrap();
    let mut new = NewTask::default();
    new.title.push_str("stays");
    let id = Store::load_all(roots.clone())
        .create(None, new, NOW)
        .unwrap();
    let mut pairs = Pairs::default();
    pairs.lists.insert("tasks".into(), "L1".into());
    service::write_for(&roots, None, &pairs).unwrap();
    service::set_on(&p, false, &[]).unwrap();
    assert!(!service::status(&p).on);
    assert!(Store::load_all(roots.clone()).get(&id).is_some());
    let kept = service::load_for(&roots, None, NOW).unwrap();
    assert_eq!(kept.lists, pairs.lists);
    service::set_on(&p, true, &[]).unwrap();
    // Google refused Tasks: turning it on again asks Google (agy 2차 #6a).
    service::set_off_for(&p, None, "refused").unwrap();
    let s = service::status(&p);
    assert!(!s.on && !s.scope && s.off_note == "refused", "{s:?}");
    assert!(!service::has_scope(&p));
}

#[test]
fn the_mirror_runs_only_after_a_clean_drive_round() {
    use crate::engine::Report as R;
    let mut c = Config::default();
    (c.google, c.todo_sync.todo) = (true, true);
    let may = |c: &Config, spoil: fn(&mut R)| {
        let mut r = R::default();
        spoil(&mut r);
        crate::service::mirror_may_run(c, &r)
    };
    assert!(!may(&c, |_| {}), "the mirror is off");
    c.todo_sync.gtasks = true;
    assert!(may(&c, |_| {}));
    assert!(!may(&c, |r| r.frozen = vec!["x".into()]));
    assert!(!may(&c, |r| r.blocked = Some("b".into())));
    assert!(!may(&c, |r| r.halt.join = true));
    assert!(!may(&c, |r| r.auth = true));
    assert!(!may(&c, |r| r.clock = Some("c".into())));
    assert!(!may(&c, |r| r.errors = vec!["e".into()]));
}

/// The default list reads `before` on both sides, `act` changes it, one run
/// (at minute 5) makes both read `after`; that run's report and writes.
#[track_caller]
fn changed(before: &str, after: &str, act: impl FnOnce(&Pc)) -> (Report, usize) {
    let pc = Pc::new();
    let rows = |s: &str| -> Vec<String> { s.split(',').map(|r| r.replace('>', "  ")).collect() };
    let mut parent = String::new();
    for row in rows(before) {
        let id = pc.add(row.trim());
        if row.starts_with(' ') {
            pc.under(&id, &parent, 0);
        } else {
            pc.place(&id, None, &Place::Bottom, 0);
            parent.clone_from(&id);
        }
    }
    pc.mirror(0);
    pc.both("tasks", &rows(before));
    pc.quiet(1);
    act(&pc);
    let writes = pc.google().writes;
    let r = pc.mirror(5);
    let writes = pc.google().writes - writes;
    pc.both("tasks", &rows(after));
    pc.quiet(6);
    (r, writes)
}

#[test]
fn subtasks_and_order_changed_here_go_to_google() {
    let (r, writes) = changed("a,>c,>a2,b", "b,>a2,c,a", |pc| {
        pc.place(&pc.id("b"), None, &Place::Top, 2);
        pc.place(&pc.id("c"), None, &Place::After(pc.id("b")), 2);
        pc.place(&pc.id("a2"), Some(&pc.id("b")), &Place::Top, 2);
    });
    assert!(r.placed_there >= 1 && r.placed_here == 0, "{r:?}");
    assert!(writes <= 3, "few moves: {writes}");
    // #3: Google refuses a task with subtasks as a subtask; its subtasks go first.
    changed("a,b,>b1", "a,>b,>b1", |pc| {
        assert!(pc.store().indent(&pc.id("b"), at(2)).unwrap());
    });
    // agy 2차 #1: a task moved after a deleted sibling is not pulled back.
    let (r, _) = changed("x,y,a,b,c", "x,c,y,a", |pc| {
        pc.store().delete(&pc.id("b"), at(2)).unwrap();
        pc.place(&pc.id("c"), None, &Place::After(pc.id("x")), 2);
    });
    assert_eq!(r.placed_here, 0, "{r:?}");
    // Both sides moved: this PC's order wins.
    changed("a,b,c", "b,a,c", |pc| {
        pc.google().user_place(&pc.gid(&pc.id("c")), None, None);
        pc.store().move_step(&pc.id("a"), false, at(2)).unwrap();
    });
    // A run cut while ordering: the next goes on.
    changed("a,b,c,d,e,f", "f,e,d,c,b,a", |pc| {
        for title in ["b", "c", "d", "e", "f"] {
            pc.place(&pc.id(title), None, &Place::Top, 2);
        }
        let r = pc.mirror_with(2, |o| o.max_requests = 4);
        assert!(r.pace == Pace::Soon && r.placed_there > 0, "{r:?}");
        assert!(pc.gs().pushing.contains(&pc.glist("tasks")));
    });
    // agy 2차 #4: b's finished subtask goes first, though this run's
    // listing, past it by a later edit, does not show it.
    changed("a,b", "a,>b", |pc| {
        let (a, b) = (pc.id("a"), pc.id("b"));
        let b1 = pc.google().user_add(&pc.glist("tasks"), "b1");
        pc.google().user_place(&b1, Some(&pc.gid(&b)), None);
        pc.google().edit(&b1, |t| t.completed = true);
        pc.mirror(1);
        pc.edit_there(&a, |t| t.notes = "later".into());
        pc.mirror(2);
        pc.quiet(3);
        pc.under(&b, &a, 4);
    });
    // A move Google refuses: kept this PC's, never pulled back, tried again.
    changed("p,q", "p,>q", |pc| {
        pc.google().refuse_place.insert(pc.gid(&pc.id("q")));
        pc.under(&pc.id("q"), &pc.id("p"), 2);
        for min in [2, 3] {
            let r = pc.mirror_with(min, |_| {});
            assert!(!r.errors.is_empty() && r.placed_here == 0, "{r:?}");
            assert_eq!(pc.outline("tasks"), ["p", "  q"]);
        }
        pc.google().refuse_place.clear();
    });
}

#[test]
fn subtasks_and_order_changed_in_google_come_here_without_writing_back() {
    // c first, b under a, a new subtask under c.
    let (r, writes) = changed("a,b,c", "c,>c1,a,>b", |pc| {
        let [a, b, c] = ["a", "b", "c"].map(|x| pc.gid(&pc.id(x)));
        pc.google().user_place(&c, None, None);
        pc.google().user_place(&b, Some(&a), None);
        let c1 = pc.google().user_add(&pc.glist("tasks"), "c1");
        pc.google().user_place(&c1, Some(&c), None);
    });
    assert!(r.placed_here >= 2 && writes == 0, "{r:?}");
    // #2: a sibling checked off there does not hide the move of the next.
    changed("a,b,c", "a,>c", |pc| {
        pc.edit_there(&pc.id("b"), |t| t.completed = true);
        let (a, c) = (pc.gid(&pc.id("a")), pc.gid(&pc.id("c")));
        pc.google().user_place(&c, Some(&a), None);
    });
    // agy 2차 #1: nor does one deleted there.
    changed("x,y,a,b,c", "x,c,y,a", |pc| {
        let [x, b, c] = ["x", "b", "c"].map(|x| pc.gid(&pc.id(x)));
        pc.google().delete(&b);
        pc.google().user_place(&c, None, Some(&x));
    });
    // #4: Google renumbers the siblings of a new item without stamping them;
    // the listing's cursor is a subtask's stamp, not renumbered.
    let (_, writes) = changed("a,>a1,b", "z,a,>a1,b", |pc| {
        pc.edit_there(&pc.id("a1"), |t| t.notes = "n".into());
        pc.mirror(2);
        pc.quiet(3);
        pc.google().user_add(&pc.glist("tasks"), "z");
    });
    assert_eq!(writes, 0, "Google's order is right");
    // #13: a subtask reopened there under a finished parent reopens both
    // (the parent opens here after its own pair ran: Google hears it next).
    changed("p,>c", "p,>c", |pc| {
        pc.done(&pc.id("p"), 2);
        pc.mirror(2);
        assert!(pc.there(&pc.id("c")).completed);
        pc.edit_there(&pc.id("c"), |t| t.completed = false);
        pc.mirror(3);
    });
}

#[test]
fn first_mirror_takes_google_s_lists_tasks_subtasks_and_order() {
    let pc = Pc::new();
    // Google already has two lists; this PC has a list of the same name as one.
    let list = |name: &str| pc.google().add_list(name).id;
    let (mine, groc) = (list("My Tasks"), list("Groceries"));
    let [x, y1, y] = ["x", "y1", "y"].map(|t| pc.google().user_add(&mine, t));
    pc.google().user_place(&y1, Some(&y), None);
    pc.google().user_place(&x, None, Some(&y));
    pc.google().user_add(&groc, "milk");
    let gl = pc.list("groceries");
    pc.add_to(&gl, "eggs");
    let r = pc.mirror(0);
    for taken in [("My Tasks".to_string(), false), ("Groceries".into(), true)] {
        assert!(r.lists_taken.contains(&taken), "{r:?}");
    }
    pc.both(&pc.lists_named("My Tasks")[0], &["y", "  y1", "x"]);
    assert_eq!(pc.glist(&gl), groc, "paired by name, no second list");
    assert_eq!(pc.google().lists_named("groceries").len(), 1);
    assert_eq!(pc.google().titles(&groc), ["eggs", "milk"]);
    assert_eq!(pc.google().outline(&groc), pc.outline(&gl));
    // This PC's default list went to Google as its own list.
    assert!(pc.pairs().lists.contains_key("tasks"));
    pc.quiet(1);
    // agy fold #5: a fold keeps Google's default list: it is never deleted.
    let name = pc.store().list("tasks").unwrap().name.clone();
    let made = &pc.lists_named("My Tasks")[0];
    pc.store().list_rename(made, &name, at(2)).unwrap();
    assert_eq!(pc.mirror(2).lists_joined.len(), 1);
    pc.mirror(3);
    pc.mirror(4);
    assert_eq!((pc.glist("tasks"), pc.google().lists.len()), (mine, 2));
    pc.both("tasks", &["y", "  y1", "x"]);
    pc.quiet(5);
    // A list made in Google later comes too; with `only` set it does not.
    let later = list("Later");
    pc.google().user_add(&later, "z");
    pc.mirror(6);
    pc.both(&pc.lists_named("Later")[0], &["z"]);
    let mut st = pc.gs();
    st.only = Some(["tasks".to_string()].into());
    st.save(&pc.dir).unwrap();
    list("Not taken");
    pc.mirror(7);
    assert_eq!(pc.lists_named("Not taken"), [""; 0]);
}

/// Two or three tasks named by `names`, their ids in this order or the reverse.
fn in_key_order<const N: usize>(pc: &Pc, names: [&str; N], reverse: bool) -> [String; N] {
    let mut ids = names.map(|t| pc.add(t));
    ids.sort();
    if reverse {
        ids.reverse();
    }
    for (id, name) in ids.iter().zip(names) {
        pc.rename(id, name, 0);
    }
    ids
}

#[test]
fn a_parent_deleted_in_google_keeps_a_subtask_edited_here_in_either_key_order() {
    // #1: the local cascade must not take an edit, nor fail on a subtask it took.
    for child_first in [false, true] {
        let pc = Pc::new();
        let [p, c, k] = in_key_order(&pc, ["p", "c", "k"], child_first);
        pc.under(&c, &p, 0);
        pc.under(&k, &p, 0);
        pc.mirror(0);
        pc.google().delete(&pc.gid(&p));
        pc.rename(&c, "c edited", 1);
        for min in [1, 2] {
            pc.mirror(min);
            assert!(!pc.has(&p) && !pc.has(&k), "{child_first}: both go");
            pc.both("tasks", &["c edited"]);
            assert_eq!(pc.google().titles(&pc.glist("tasks")), ["c edited"]);
        }
    }
}

#[test]
fn a_parent_moved_to_another_list_here_takes_its_subtasks() {
    // agy 2차 #2: Google moves the subtasks along with the parent. The move
    // is saved before the subtasks are asked for.
    for (child_first, cut) in [(false, false), (true, false), (false, true)] {
        let pc = Pc::new();
        let [p, c] = in_key_order(&pc, ["p", "c"], child_first);
        pc.under(&c, &p, 0);
        let work = pc.list("work");
        pc.mirror(0);
        let gw = pc.glist(&work);
        pc.quiet(1);
        pc.store().move_to(&p, &work, at(2)).unwrap();
        if cut {
            // tasklists, two listings, the move; not the subtask's check.
            let r = pc.mirror_with(2, |o| o.max_requests = 4);
            assert!(r.pace != Pace::Done, "{r:?}");
            assert_eq!(pc.google().tasks[&pc.gid(&p)].0, gw);
            assert_eq!(pc.pairs().tasks[&p].l, gw, "the move is kept");
        }
        pc.mirror(3);
        assert_eq!(pc.pairs().tasks[&c].l, gw, "{child_first}");
        pc.both(&work, &["p", "  c"]);
        assert_eq!(pc.google().live(&pc.glist("tasks")).len(), 0);
        pc.mirror(DAY + 4); // a whole listing
        pc.both(&work, &["p", "  c"]);
        pc.quiet(DAY + 5);
    }
}

#[test]
fn two_pcs_meet_one_item_each_and_twins_are_tidied() {
    let (mut a, mut b) = two();
    let x = a.add("shared");
    a.drive(0);
    b.drive(0);
    mirror_at_once(&a, &b);
    assert_eq!(a.google().lists.len(), 2);
    meet(&mut a, &mut b, 2..5);
    assert_eq!(a.pairs(), b.pairs());
    let tl = a.glist("tasks");
    assert_eq!(a.google().titles(&tl), ["shared"]);
    assert_eq!(a.google().lists.len(), 1, "the empty twin list went");
    // The dropped twin's deletion was not read as "the user deleted it".
    assert!(a.has(&x) && b.has(&x));
    // Both get the same new Google item, one task; a puts x under it.
    let phone = a.google().user_add(&tl, "from phone");
    a.mirror(5);
    b.mirror(5);
    a.under(&x, &gid(&tl, &phone), 6);
    meet(&mut a, &mut b, 7..10);
    a.both("tasks", &["from phone", "  shared"]);
    b.both("tasks", &["from phone", "  shared"]);
    assert_eq!(b.open_titles(), ["from phone", "shared"]);
}

#[test]
fn a_fresh_pc_takes_google_s_default_list_as_its_own_and_two_pcs_make_one_list() {
    // #5: no empty "할일" made and sent; the same Glasslet list on both PCs.
    let (mut a, mut b) = two();
    let [mine, groc] = ["My Tasks", "Groceries"].map(|l| a.google().add_list(l).id);
    a.google().user_add(&mine, "x");
    a.google().user_add(&groc, "milk");
    // At once: neither has seen the other's pairs yet.
    a.mirror(0);
    b.mirror_apart();
    meet(&mut a, &mut b, 1..3);
    for pc in [&a, &b] {
        assert_eq!(pc.store().list("tasks").unwrap().name, "My Tasks");
        assert_eq!(pc.glist("tasks"), mine);
        assert_eq!(pc.store().lists.len(), 2);
        assert_eq!(pc.open_titles(), ["milk", "x"]);
        let p = pc.pairs();
        assert!(p.lists.len() == 2 && p.dropped_lists.is_empty(), "{p:?}");
    }
    assert_eq!(a.google().titles(&mine), ["x"]);
    assert_eq!(a.google().titles(&groc), ["milk"]);
    assert_eq!(a.google().lists.len(), 2, "no list sent to Google");
}

/// After the PCs met: one list "Work" on each and in Google, holding `want`
/// once each, and nothing more to do.
#[track_caller]
fn one_work_list(pcs: [&Pc; 2], want: &[&str]) {
    let gw = pcs[0].google().lists_named("Work");
    assert_eq!(gw.len(), 1, "one Google list");
    let ids = |pc: &Pc| -> BTreeSet<String> {
        let s = pc.store();
        s.all_tasks().map(|(_, _, t)| t.id.clone()).collect()
    };
    assert_eq!(ids(pcs[0]), ids(pcs[1]));
    for pc in pcs {
        let work = pc.lists_named("Work");
        assert_eq!(work.len(), 1, "one Glasslet list");
        assert_eq!(pc.glist(&work[0]), gw[0]);
        let p = pc.pairs();
        let there: BTreeSet<&String> = p.lists.values().collect();
        assert_eq!(there.len(), p.lists.len(), "one each: {:?}", p.lists);
        let mut rows = pc.google().outline(&gw[0]);
        assert_eq!(pc.outline(&work[0]), rows);
        rows.sort();
        assert_eq!(rows, want, "each task once in Google");
        pc.quiet(30);
    }
}

#[test]
fn two_pcs_with_a_list_of_one_name_end_with_one_google_list() {
    // 기현님 2026-12-07: each PC had its own "Work" (two ids). They fold into
    // one (the smaller id keeps), tasks moved, never lost. Without
    // `drive_first` both mirrored before Drive met (agy 2차 #3's case).
    for case in 0..12 {
        let (drive_first, second_first, empty) = (case % 2 == 0, case % 4 < 2, case / 4);
        let tag = format!("{drive_first} {second_first} empty {empty}");
        let (mut a, mut b) = two();
        a.google().add_list("My Tasks");
        let (w1, w2) = (a.list("Work"), b.list(" work "));
        let mut want = Vec::new();
        if empty != 1 {
            let (one, kid) = (a.add_to(&w1, "one"), a.add_to(&w1, "one-a"));
            a.under(&kid, &one, 0);
            want.extend(["  one-a", "one"]);
        }
        if empty != 2 {
            b.add_to(&w2, "two");
            want.push("two");
        }
        if second_first {
            std::mem::swap(&mut a, &mut b);
        }
        if drive_first {
            a.round(0);
            b.round(0);
        } else {
            a.mirror(0);
            b.mirror_apart();
        }
        let joined = meet(&mut a, &mut b, 1..5);
        assert!(joined > 0 || drive_first, "{tag}: the join was told");
        one_work_list([&a, &b], &want);
        // The folded list is in the trash; of its tasks only twins are.
        let loser = w1.max(w2);
        assert!(!a.has_list(&loser) && !b.has_list(&loser), "{tag}");
        let (sa, sb) = (a.store(), b.store());
        let mut lists = sa.trash_lists.iter().chain(&sb.trash_lists);
        assert!(lists.any(|t| t.id == loser), "{tag}: restorable");
        let live = a.open_titles();
        let twins = sa.trash.iter().all(|t| live.contains(&t.task.title));
        assert!(twins, "{tag}: a task went to the trash");
    }
}

/// Two Google lists "Work": "one" in a's, "two" in b's. The Glasslet lists' ids.
fn two_google_works() -> (Pc, Pc, String, String) {
    let (a, b) = two();
    let (w1, w2) = (a.list("Work"), b.list("Work"));
    a.add_to(&w1, "one");
    b.add_to(&w2, "two");
    mirror_at_once(&a, &b);
    assert_eq!(a.google().lists_named("Work").len(), 2);
    (a, b, w1, w2)
}

#[test]
fn a_task_added_offline_to_the_folded_list_joins_the_kept_one() {
    // agy fold #2: Drive brings the folded list back (an edit beats a
    // delete); it is folded again, and b's old pair does not turn it off.
    let (mut a, mut b, w1, w2) = two_google_works();
    let loser = w1.max(w2);
    a.drive(1);
    b.drive(1);
    for min in 1..4 {
        a.round(min);
    }
    assert_eq!(a.google().lists_named("Work").len(), 1);
    b.add_to(&loser, "offline");
    meet(&mut b, &mut a, 4..9);
    assert_eq!([a.gs().lists_off.len(), b.gs().lists_off.len()], [0, 0]);
    one_work_list([&a, &b], &["offline", "one", "two"]);
}

#[test]
fn an_empty_folded_list_leaves_no_deleted_task_and_brings_a_phone_item_along() {
    // agy fold #3: b deletes "two" before the lists meet; the phone's item
    // in the twin Google list moves to the kept one.
    let (mut a, mut b, _, w2) = two_google_works();
    let two = b.store().list(&w2).unwrap().items[0].id.clone();
    b.store().delete(&two, at(0)).unwrap();
    b.google().user_add(&b.glist(&w2), "phone");
    meet(&mut a, &mut b, 1..6);
    one_work_list([&a, &b], &["one", "phone"]);
}

/// Two Google accounts (GOOGLE-ACCOUNTS-DESIGN §6): each Glasslet list is
/// one account's, never made in the other's Google Tasks.
#[test]
fn a_second_account_keeps_its_own_lists() {
    let mut a = Pc::new();
    let mut b = Pc::new();
    b.g = FakeTasks::numbered_from(500_000);
    b.roots = a.roots.clone(); // one PC, the account "gb"
    let list = |pc: &Pc, name: &str| pc.google().add_list(name).id;
    let (a_def, a_work) = (list(&a, "My Tasks"), list(&a, "Work"));
    let (b_work, b_home) = (list(&b, "Work"), list(&b, "Home"));
    a.google().user_add(&a_work, "a-task");
    b.google().user_add(&b_work, "b-task");
    let run_as = |pc: &Pc, acct: Option<&str>, min: i64| {
        let mut o = Opts::new(at(min));
        o.account = format!("{}@example.com", acct.unwrap_or("a"));
        o.secondary = acct.is_some();
        o.others = service::owned_elsewhere(&pc.roots, acct, "", at(min)).unwrap();
        let r = run(pc, Some(&a.d), acct, &o);
        assert!(r.ok(), "{acct:?}: {r:?}");
    };
    // Twice: the second time nothing more, and A got no "Home".
    for min in [0, 1] {
        run_as(&a, None, min);
        run_as(&b, Some("gb"), min);
        assert_eq!(a.lists_named("Work").len(), 2, "one Work per account");
        assert_eq!(a.google().lists.len(), 2, "never the other's list");
    }
    let of_b = |pc: &Pc| service::load_for(&pc.roots, Some("gb"), NOW).unwrap().lists;
    let pb = of_b(&a);
    let there: BTreeSet<&String> = pb.values().collect();
    assert_eq!(there, [&b_work, &b_home].into());
    assert!(!pb.contains_key("tasks"), "not B's default");
    // A task added here in B's "Home" goes to B only.
    a.add_to(&a.lists_named("Home")[0], "home-task");
    run_as(&a, None, 2);
    run_as(&b, Some("gb"), 2);
    assert_eq!(b.google().titles(&b_home), ["home-task"]);
    assert_eq!(a.google().titles(&a_work), ["a-task"]);
    assert_eq!(a.google().titles(&a_def), [""; 0]);
    // Another PC with only the Drive account: Drive brings the lists and B's pairs.
    let mut pc2 = a.beside();
    let writes = a.google().writes;
    a.drive(3);
    pc2.drive(3);
    service::carry(&pc2.roots, &mut pc2.d.clone(), "", at(3)).unwrap();
    assert_eq!(of_b(&pc2), pb, "B's pairs came along");
    let others = service::owned_elsewhere(&pc2.roots, None, "", at(4)).unwrap();
    pc2.mirror_with(4, |o| o.others = others);
    assert_eq!(pc2.google().writes, writes, "nothing sent for B's lists");
}

/// The Drive account moves from a@x to b@y ("gb"), from before the owner
/// file: the pairs files and mirror state follow their accounts, so neither
/// account starts over (agy design #4).
#[test]
fn moving_the_drive_account_moves_the_pairs_even_after_a_failed_move() {
    let base = Temp::new();
    let p = Paths::under(base.0.clone());
    let roots = crate::service::roots(&p).unwrap();
    let st = crate::service::state_dir(&p);
    let (gb, ga) = (st.join("gtasks/gb"), &account::id_of("a@x"));
    for dir in [&roots.todo, &p.config_root, &gb] {
        std::fs::create_dir_all(dir).unwrap();
    }
    for (acct, list, email, dir) in [(None, "la", "a@x", &st), (Some("gb"), "lb", "b@y", &gb)] {
        let mut pairs = Pairs::default();
        pairs.lists.insert(list.into(), format!("G-{list}"));
        service::write_for(&roots, acct, &pairs).unwrap();
        let mut state = GState::load(dir);
        state.account = email.into();
        state.save(dir).unwrap();
    }
    let owner = p.state_root.join("todo/gtasks/drive-owner");
    let file = |acct: &str| service::file_for(&roots, Some(acct));
    let lists = |acct: Option<&str>| -> Vec<String> {
        let p = service::load_for(&roots, acct, NOW).unwrap();
        p.lists.into_keys().collect()
    };
    // A signed out: its pairs are not moved (they would hide its lists).
    service::follow_drive(&p, "gz").unwrap();
    assert!(!file(ga).exists());
    std::fs::remove_file(&owner).unwrap();
    // A signed in with its mirror on, and a folder where its file must go:
    // the last rename is refused (agy implementation audit #3).
    let a = account::Account {
        id: ga.clone(),
        email: "a@x".into(),
        keys: vec![],
        tasks: true,
    };
    Config::update(&p, |c| c.accounts.push(a)).unwrap();
    std::fs::create_dir_all(file(ga).join("x")).unwrap();
    assert!(service::follow_drive(&p, "gb").is_err());
    assert!(!owner.exists(), "not B's while the move is half done");
    assert!(!file("gb").exists(), "B's pairs are already the main file");
    // The next run (the folder gone) finishes it; once more moves nothing back.
    std::fs::remove_dir_all(file(ga)).unwrap();
    for _ in 0..2 {
        service::follow_drive(&p, "gb").unwrap();
        assert_eq!(std::fs::read_to_string(&owner).unwrap().trim(), "gb");
        assert_eq!([lists(None), lists(Some(ga))], [["lb"], ["la"]]);
        assert!(!file("gb").exists());
        assert_eq!(GState::load(&st).account, "b@y");
        assert_eq!(GState::load(&st.join("gtasks").join(ga)).account, "a@x");
        assert!(!p.state_root.join("todo/gtasks/drive-moving").exists());
    }
    // A sync program's copy of A's file is merged into A's.
    let copy = roots.todo.join(format!("gtasks@{ga}.sync-conflict-1.json"));
    std::fs::write(copy, r#"{"v":1,"lists":{"lc":"G-lc"}}"#).unwrap();
    assert_eq!(lists(None), ["lb"]);
    assert_eq!(lists(Some(ga)), ["la", "lc"]);
}
