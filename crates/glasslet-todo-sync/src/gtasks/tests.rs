//! The mirror against a fake Google Tasks server and a fake Drive, PCs as
//! temporary folders (TODO-SYNC-DESIGN §15 "Tasks 거울"). No network, no
//! Google account.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use glasslet_drive::fake::Fake;
use glasslet_drive::remote::Remote;
use glasslet_todo_core::store::DAY_MS;
use glasslet_todo_core::{Change, Due, Expect, NewTask, Repeat, RepeatFrom, Roots, Store};

use super::api::{GTask, Origin, TErr};
use super::fake::{Fail, FakeTasks};
use super::gstate::GState;
use super::mirror::{Env, Opts, Pace, Report, gid};
use super::pairs::{self, Pairs};
use super::service;
use crate::engine;

const NOW: i64 = 1_796_000_000_000;
const MIN: i64 = 60_000;

struct Pc {
    base: PathBuf,
    roots: Roots,
    dir: PathBuf,
    st: crate::State,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

impl Pc {
    fn new() -> Pc {
        let base =
            std::env::temp_dir().join(format!("glasslet-gtasks-{}", glasslet_shell::id::new()));
        std::fs::create_dir_all(&base).unwrap();
        let roots = Roots::under(&base);
        let dir = base.join("state/todo");
        Pc {
            base,
            roots,
            dir,
            st: crate::State::default(),
        }
    }
    fn store(&self) -> Store {
        Store::load_all(self.roots.clone())
    }
    fn add(&self, list: Option<&str>, title: &str, due: Option<&str>) -> String {
        self.store()
            .create(
                list,
                NewTask {
                    title: title.into(),
                    due: due.and_then(Due::parse),
                    ..NewTask::default()
                },
                NOW,
            )
            .unwrap()
    }
    fn add_repeat(&self, title: &str, due: &str) -> String {
        let rule = glasslet_cal_core::rule::Rule::parse("FREQ=DAILY").unwrap();
        let due = Due::parse(due).unwrap();
        self.store()
            .create(
                None,
                NewTask {
                    title: title.into(),
                    due: Some(due),
                    repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
                    ..NewTask::default()
                },
                NOW,
            )
            .unwrap()
    }
    fn opts(now: i64) -> Opts {
        Opts {
            lock_wait: std::time::Duration::from_millis(300),
            ..Opts::new(now)
        }
    }
    fn mirror_o(&self, d: &Fake, g: &FakeTasks, o: &Opts) -> Report {
        let t = Cell::new(0i64);
        let mut clock = || t.get();
        let mut sleep = |ms: i64| t.set(t.get() + ms);
        let mut env = Env {
            clock: &mut clock,
            sleep: &mut sleep,
        };
        service::run_with(
            &self.roots,
            &self.dir,
            &mut g.clone(),
            Some(&mut d.clone()),
            o,
            &mut env,
        )
    }
    fn mirror(&self, d: &Fake, g: &FakeTasks, now: i64) -> Report {
        self.mirror_o(d, g, &Self::opts(now))
    }
    fn ok(&self, d: &Fake, g: &FakeTasks, now: i64) -> Report {
        let r = self.mirror(d, g, now);
        assert!(r.ok(), "{r:?}");
        r
    }
    /// The Drive round, the mirror, and the Drive round again when the mirror changed this PC.
    fn sync(&mut self, d: &Fake, g: &FakeTasks, now: i64) -> Report {
        self.drive(d, now);
        let r = self.ok(d, g, now);
        if r.changed_here {
            self.drive(d, now);
        }
        r
    }
    fn drive(&mut self, d: &Fake, now: i64) {
        let o = engine::Opts {
            now,
            account: "me@example.com".into(),
            allow_deletes: false,
            join_account: false,
            server_now: None,
            lock_wait: std::time::Duration::from_millis(500),
            state_dir: self.dir.clone(),
            backup_root: self.base.join("backup"),
            crash_after: None,
        };
        let dir = self.dir.clone();
        let mut save = |s: &crate::State| s.save(&dir).unwrap();
        let mut st = std::mem::take(&mut self.st);
        let r = engine::sync(&self.roots, &mut st, &mut save, &mut d.clone(), &o);
        self.st = st;
        assert!(r.ok(), "{r:?}");
    }
    fn pairs(&self) -> Pairs {
        service::load(&self.roots, NOW).unwrap()
    }
    fn gs(&self) -> GState {
        GState::load(&self.dir)
    }
    fn tl(&self) -> String {
        self.pairs().lists["tasks"].clone()
    }
    fn g(&self, key: &str) -> String {
        self.pairs().tasks[key].g.clone()
    }
    fn title(&self, id: &str) -> Option<String> {
        self.store().get(id).map(|t| t.title.clone())
    }
    fn conflicts(&self) -> Vec<String> {
        std::fs::read_dir(self.roots.trash().join("conflicts"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| std::fs::read_to_string(e.path()).unwrap())
            .collect()
    }
    fn open_titles(&self) -> BTreeSet<String> {
        self.store()
            .all_tasks()
            .filter(|(_, _, t)| !t.done)
            .map(|(_, _, t)| t.title.clone())
            .collect()
    }
}

/// Live item titles in a Google list (each once: a twin shows twice).
fn live_titles(g: &FakeTasks, tl: &str) -> Vec<String> {
    let mut v: Vec<String> = g.live(tl).into_iter().map(|t| t.title).collect();
    v.sort();
    v
}

fn no_twins(g: &FakeTasks, tl: &str) {
    let v = live_titles(g, tl);
    let set: BTreeSet<&String> = v.iter().collect();
    assert_eq!(set.len(), v.len(), "twins in Google: {v:?}");
}

/// A second run sends nothing (no echo loop).
fn quiet(pc: &Pc, d: &Fake, g: &FakeTasks, now: i64) {
    let w = g.writes();
    let r = pc.ok(d, g, now);
    assert_eq!(
        g.writes(),
        w,
        "a quiet run wrote: {r:?} {:?}",
        g.0.borrow().log.iter().rev().take(5).collect::<Vec<_>>()
    );
    assert!(!r.changed_here, "{r:?}");
}

#[test]
fn first_mirror_makes_the_list_and_every_task_then_nothing() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_a = pc.add(None, "buy milk", Some("2026-12-24T09:30"));
    let task_b = pc.add(None, "call mom", None);
    pc.store()
        .edit(
            &task_b,
            &Change {
                note: Some("about Sunday".into()),
                ..Change::default()
            },
            NOW,
        )
        .unwrap();
    let task_c = pc.add(None, "finished", None);
    pc.store().done(&task_c, Expect::Any, NOW).unwrap();
    let report = pc.ok(&d, &g, NOW);
    assert_eq!(
        (report.created_there, report.created_here, report.received),
        (3, 0, 0),
        "{report:?}"
    );
    let tl = pc.tl();
    assert_eq!(g.0.borrow().lists.len(), 1);
    let ga = g.task(&pc.g(&task_a));
    assert_eq!(
        (ga.title.as_str(), ga.due.as_deref(), ga.completed),
        ("buy milk", Some("2026-12-24"), false)
    );
    assert_eq!(g.task(&pc.g(&task_b)).notes, "about Sunday");
    assert!(g.task(&pc.g(&task_c)).completed);
    assert_eq!(live_titles(&g, &tl).len(), 3);
    // gtasks.json is in the data folder and on Drive as its own document.
    assert!(service::file(&pc.roots).exists());
    assert!(
        d.0.borrow()
            .files
            .values()
            .any(|(f, _)| f.name == pairs::DOC)
    );
    quiet(&pc, &d, &g, NOW + MIN);
    quiet(&pc, &d, &g, NOW + DAY_MS + MIN); // a full listing too
}

#[test]
fn an_edit_here_sends_only_that_field() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let a = pc.add(None, "a", Some("2026-12-24"));
    pc.ok(&d, &g, NOW);
    pc.store()
        .edit(
            &a,
            &Change {
                title: Some("a2".into()),
                ..Change::default()
            },
            NOW + MIN,
        )
        .unwrap();
    let r = pc.ok(&d, &g, NOW + MIN);
    assert_eq!(r.sent, 1);
    let last =
        g.0.borrow()
            .log
            .iter()
            .rev()
            .find(|l| l.starts_with("patch"))
            .cloned()
            .unwrap();
    assert!(
        last.contains("title: Some(\"a2\")")
            && last.contains("notes: None")
            && last.contains("due: None")
            && last.contains("completed: None"),
        "{last}"
    );
    assert_eq!(g.task(&pc.g(&a)).title, "a2");
    pc.store()
        .edit(
            &a,
            &Change {
                due: Some(Due::parse("2026-12-31")),
                ..Change::default()
            },
            NOW + 2 * MIN,
        )
        .unwrap();
    pc.ok(&d, &g, NOW + 2 * MIN);
    assert_eq!(g.task(&pc.g(&a)).due.as_deref(), Some("2026-12-31"));
    quiet(&pc, &d, &g, NOW + 3 * MIN);
}

#[test]
fn google_edits_come_here_the_date_only_and_the_time_stays() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_a = pc.add(None, "a", Some("2026-12-24T09:30"));
    pc.ok(&d, &g, NOW);
    let ga = pc.g(&task_a);
    g.user_edit(&ga, |t| {
        t.title = "from phone".into();
        t.notes = "n".into();
        t.due = Some("2026-12-26".into());
    });
    let report = pc.ok(&d, &g, NOW + MIN);
    assert!(report.changed_here && report.received >= 1, "{report:?}");
    let t = pc.store().get(&task_a).cloned().unwrap();
    assert_eq!((t.title.as_str(), t.note.as_str()), ("from phone", "n"));
    assert_eq!(
        t.due,
        Due::parse("2026-12-26T09:30"),
        "the date moves, the time stays"
    );
    // The same date again: nothing.
    g.user_edit(&ga, |t| t.due = Some("2026-12-26".into()));
    pc.ok(&d, &g, NOW + 2 * MIN);
    assert_eq!(
        pc.store().get(&task_a).unwrap().due,
        Due::parse("2026-12-26T09:30")
    );
    // Due removed in Google: removed here.
    g.user_edit(&ga, |t| t.due = None);
    pc.ok(&d, &g, NOW + 3 * MIN);
    assert_eq!(pc.store().get(&task_a).unwrap().due, None);
    quiet(&pc, &d, &g, NOW + 4 * MIN);
}

#[test]
fn both_sides_glasslet_wins_and_google_is_kept_aside() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_a = pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    let ga = pc.g(&task_a);
    g.user_edit(&ga, |t| {
        t.title = "google".into();
        t.notes = "only google".into();
    });
    pc.store()
        .edit(
            &task_a,
            &Change {
                title: Some("glasslet".into()),
                ..Change::default()
            },
            NOW + MIN,
        )
        .unwrap();
    let report = pc.ok(&d, &g, NOW + MIN);
    assert_eq!(report.aside, 1, "{report:?}");
    let t = pc.store().get(&task_a).cloned().unwrap();
    assert_eq!(
        (t.title.as_str(), t.note.as_str()),
        ("glasslet", "only google"),
        "different fields both taken"
    );
    assert_eq!(g.task(&ga).title, "glasslet");
    let kept = pc.conflicts();
    assert!(
        kept.iter()
            .any(|c| c.contains("\"google\"") && c.contains("google-tasks")),
        "{kept:?}"
    );
    quiet(&pc, &d, &g, NOW + 2 * MIN);
}

#[test]
fn complete_and_uncomplete_each_side_and_cleared_reads_as_done() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_a = pc.add(None, "a", None);
    let task_b = pc.add(None, "b", None);
    pc.ok(&d, &g, NOW);
    let (ga, gb) = (pc.g(&task_a), pc.g(&task_b));
    pc.store().done(&task_a, Expect::Any, NOW + MIN).unwrap();
    g.user_edit(&gb, |t| t.completed = true);
    pc.ok(&d, &g, NOW + MIN);
    assert!(g.task(&ga).completed && pc.store().get(&task_b).unwrap().done);
    quiet(&pc, &d, &g, NOW + 2 * MIN);
    // Back again, each side.
    pc.store()
        .undone(&task_a, Expect::Any, NOW + 3 * MIN)
        .unwrap();
    g.user_edit(&gb, |t| t.completed = false);
    pc.ok(&d, &g, NOW + 3 * MIN);
    assert!(!g.task(&ga).completed && !pc.store().get(&task_b).unwrap().done);
    let last =
        g.0.borrow()
            .log
            .iter()
            .rev()
            .find(|l| l.starts_with("patch"))
            .cloned()
            .unwrap();
    assert!(last.contains("completed: Some(false)"), "{last}");
    quiet(&pc, &d, &g, NOW + 4 * MIN);
    // Finished and cleared in Google ("hidden"): still finished here, not deleted.
    g.user_edit(&ga, |t| t.completed = true);
    g.user_clear_completed(&pc.tl());
    pc.ok(&d, &g, NOW + 5 * MIN);
    let t = pc.store().get(&task_a).cloned().unwrap();
    assert!(t.done, "{t:?}");
    quiet(&pc, &d, &g, NOW + 6 * MIN);
}

#[test]
fn deletes_each_side_and_an_edit_beats_a_google_delete() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_a = pc.add(None, "a", None);
    let task_b = pc.add(None, "b", None);
    let task_c = pc.add(None, "c", None);
    let task_e = pc.add(None, "e", None);
    pc.ok(&d, &g, NOW);
    let (ga, gb, gc) = (pc.g(&task_a), pc.g(&task_b), pc.g(&task_c));
    // Google deletes a: to this PC's trash (not for good).
    g.user_delete(&ga);
    // This PC deletes b: deleted in Google.
    pc.store().delete(&task_b, NOW + MIN).unwrap();
    // Google deletes c, but this PC edited c since: the edit wins.
    g.user_delete(&gc);
    pc.store()
        .edit(
            &task_c,
            &Change {
                title: Some("c2".into()),
                ..Change::default()
            },
            NOW + MIN,
        )
        .unwrap();
    let report = pc.ok(&d, &g, NOW + MIN);
    assert_eq!(report.to_trash, 1, "{report:?}");
    let store = pc.store();
    assert!(store.get(&task_a).is_none() && store.trash.iter().any(|t| t.task.id == task_a));
    assert!(g.task(&gb).deleted);
    assert_eq!(store.get(&task_c).unwrap().title, "c2");
    let gc2 = pc.g(&task_c);
    assert_ne!(gc2, gc);
    assert_eq!(g.task(&gc2).title, "c2");
    assert!(pc.pairs().dropped.contains_key(&ga) && pc.pairs().dropped.contains_key(&gc));
    assert!(store.get(&task_e).is_some());
    quiet(&pc, &d, &g, NOW + 2 * MIN);
    // Restored from the trash: made again in Google.
    pc.store().restore(&task_a, NOW + 3 * MIN).unwrap();
    pc.ok(&d, &g, NOW + 3 * MIN);
    assert!(!g.task(&pc.g(&task_a)).deleted && pc.g(&task_a) != ga);
    no_twins(&g, &pc.tl());
}

#[test]
fn only_deleted_or_404_count_as_deleted_on_a_full_listing() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_a = pc.add(None, "a", None);
    let task_b = pc.add(None, "b", None);
    pc.ok(&d, &g, NOW);
    let (ga, gb) = (pc.g(&task_a), pc.g(&task_b));
    // a vanishes from listings entirely (Google forgot it): a get says 404.
    g.forget(&ga);
    // b fails its listing check transiently? It is listed, so nothing.
    let report = pc.ok(&d, &g, NOW + DAY_MS + MIN);
    assert_eq!(report.to_trash, 1);
    assert!(pc.store().get(&task_b).is_some() && !g.task(&gb).deleted);
    // An incremental listing never reads "not listed" as deleted.
    let task_c = pc.add(None, "c", None);
    pc.ok(&d, &g, NOW + DAY_MS + 2 * MIN);
    // (the insert may have numbered the list again: the next run reads it whole)
    pc.ok(&d, &g, NOW + DAY_MS + 2 * MIN + 1);
    let gc = pc.g(&task_c);
    g.forget(&gc);
    pc.ok(&d, &g, NOW + DAY_MS + 3 * MIN);
    assert!(pc.store().get(&task_c).is_some());
}

#[test]
fn moves_between_lists_each_side() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_a = pc.add(None, "a", None);
    let task_b = pc.add(None, "b", None);
    let w = pc.store().list_add("work", None, NOW).unwrap();
    pc.ok(&d, &g, NOW);
    let (tl, tw) = (pc.tl(), pc.pairs().lists[&w].clone());
    let (ga, gb) = (pc.g(&task_a), pc.g(&task_b));
    pc.store().move_to(&task_a, &w, NOW + MIN).unwrap();
    g.user_move(&gb, &tw);
    let report = pc.ok(&d, &g, NOW + MIN);
    assert!(report.changed_here, "{report:?}");
    assert_eq!(g.list_of(&ga), tw);
    let store = pc.store();
    let (li, _) = store.find(&task_b).unwrap();
    assert_eq!(store.lists[li].list.id, w);
    assert_eq!(pc.pairs().tasks[&task_a].l, tw);
    assert_eq!(pc.pairs().tasks[&task_b].l, tw);
    assert_eq!(g.live(&tl).len(), 0);
    quiet(&pc, &d, &g, NOW + 2 * MIN);
}

#[test]
fn repeats_mirror_only_the_open_occurrence() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let r1 = pc.add_repeat("water plants", "2026-12-03");
    pc.ok(&d, &g, NOW);
    let k1 = format!("{r1}@2026-12-03");
    let g1 = pc.g(&k1);
    // Done here: the old item finished in Google, a new one for the next occurrence.
    pc.store()
        .done(&r1, Expect::Due(Due::parse("2026-12-03")), NOW + MIN)
        .unwrap();
    pc.ok(&d, &g, NOW + MIN);
    let k2 = format!("{r1}@2026-12-04");
    let g2 = pc.g(&k2);
    assert!(g.task(&g1).completed && g1 != g2);
    assert_eq!(g.task(&g2).due.as_deref(), Some("2026-12-04"));
    quiet(&pc, &d, &g, NOW + 2 * MIN);
    // Done in Google: done here (that occurrence), then a new item.
    g.user_edit(&g2, |t| t.completed = true);
    pc.ok(&d, &g, NOW + 3 * MIN);
    assert_eq!(pc.store().get(&r1).unwrap().due, Due::parse("2026-12-05"));
    pc.ok(&d, &g, NOW + 4 * MIN);
    let k3 = format!("{r1}@2026-12-05");
    let g3 = pc.g(&k3);
    assert!(!g.task(&g3).completed);
    // Moved on without finishing (skip): the same item gets the new date.
    pc.store().skip(&r1, NOW + 5 * MIN).unwrap();
    let r = pc.ok(&d, &g, NOW + 5 * MIN);
    let k4 = format!("{r1}@2026-12-06");
    assert_eq!(pc.g(&k4), g3, "{r:?}");
    assert_eq!(g.task(&g3).due.as_deref(), Some("2026-12-06"));
    assert!(!pc.pairs().tasks.contains_key(&k3));
    // A date changed in Google is not taken for a repeat.
    g.user_edit(&g3, |t| t.due = Some("2026-12-20".into()));
    pc.ok(&d, &g, NOW + 6 * MIN);
    assert_eq!(pc.store().get(&r1).unwrap().due, Due::parse("2026-12-06"));
    // Deleted in Google: nothing here; made again at the next occurrence.
    g.user_delete(&g3);
    pc.ok(&d, &g, NOW + 7 * MIN);
    assert!(pc.store().get(&r1).is_some());
    assert_eq!(g.live(&pc.tl()).iter().filter(|t| !t.completed).count(), 0);
    pc.store()
        .done(&r1, Expect::Due(Due::parse("2026-12-06")), NOW + 8 * MIN)
        .unwrap();
    pc.ok(&d, &g, NOW + 8 * MIN);
    let open: Vec<GTask> = g
        .live(&pc.tl())
        .into_iter()
        .filter(|t| !t.completed)
        .collect();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].due.as_deref(), Some("2026-12-07"));
    quiet(&pc, &d, &g, NOW + 9 * MIN);
}

#[test]
fn long_title_and_notes_go_cut_and_never_come_back() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let long_t = "가".repeat(1100);
    let long_n = "n".repeat(9000);
    let a = pc.add(None, &long_t, None);
    pc.store()
        .edit(
            &a,
            &Change {
                note: Some(long_n.clone()),
                ..Change::default()
            },
            NOW,
        )
        .unwrap();
    pc.ok(&d, &g, NOW);
    let ga = pc.g(&a);
    assert_eq!(g.task(&ga).title.chars().count(), 1024);
    assert_eq!(g.task(&ga).notes.len(), 8192);
    // Edited in Google: not taken (the cut text never covers the whole).
    g.user_edit(&ga, |t| {
        t.title = "short".into();
        t.notes = "short".into();
    });
    pc.ok(&d, &g, NOW + MIN);
    let t = pc.store().get(&a).cloned().unwrap();
    assert_eq!((t.title, t.note), (long_t, long_n));
    quiet(&pc, &d, &g, NOW + 2 * MIN);
}

#[test]
fn google_new_items_come_with_an_id_made_from_google_ids_and_pages_are_read_to_the_end() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.add(None, "mine", None);
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    g.0.borrow_mut().page_size = 3;
    let mut ids = Vec::new();
    for i in 0..10 {
        ids.push(g.user_add(&tl, &format!("phone {i}"), (i == 0).then_some("2026-12-24")));
    }
    let done = g.user_add(&tl, "phone done", None);
    g.user_edit(&done, |t| t.completed = true);
    g.user_add(&tl, "   ", None); // no title yet: left for later
    let r = pc.ok(&d, &g, NOW + MIN);
    assert_eq!(r.created_here, 11, "{r:?}");
    for (i, gi) in ids.iter().enumerate() {
        assert_eq!(
            pc.title(&gid(&tl, gi)).as_deref(),
            Some(format!("phone {i}").as_str())
        );
    }
    assert_eq!(
        pc.store().get(&gid(&tl, &ids[0])).unwrap().due,
        Due::parse("2026-12-24")
    );
    assert!(pc.store().get(&gid(&tl, &done)).unwrap().done);
    let lists =
        g.0.borrow()
            .log
            .iter()
            .filter(|l| l.starts_with("list "))
            .count();
    assert!(lists >= 5, "13 items, 3 a page");
    quiet(&pc, &d, &g, NOW + 2 * MIN);
}

#[test]
fn assigned_items_are_never_taken() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.add(None, "mine", None);
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    let x = g.user_add(&tl, "from Docs", None);
    g.user_edit(&x, |t| t.origin = Origin::Assigned);
    let r = pc.ok(&d, &g, NOW + MIN);
    assert_eq!(r.created_here, 0);
}

#[test]
fn a_crash_at_any_request_loses_nothing_and_makes_no_twins() {
    // Count the requests of a busy run first.
    fn setup() -> (Fake, FakeTasks, Pc, BTreeSet<String>) {
        let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
        let a = pc.add(None, "a", None);
        let b = pc.add(None, "b", None);
        pc.add(None, "c", None);
        pc.ok(&d, &g, NOW);
        let tl = pc.tl();
        pc.add(None, "new here", None);
        pc.store()
            .edit(
                &a,
                &Change {
                    title: Some("a2".into()),
                    ..Change::default()
                },
                NOW + MIN,
            )
            .unwrap();
        g.user_edit(&pc.g(&b), |t| t.notes = "from phone".into());
        g.user_add(&tl, "new there", None);
        pc.store().list_add("work", None, NOW + MIN).unwrap();
        let titles = pc.open_titles();
        (d, g, pc, titles)
    }
    let (d0, g0, pc0, _) = setup();
    let w0 = g0.requests();
    pc0.ok(&d0, &g0, NOW + MIN);
    let n = g0.requests() - w0;
    assert!(n >= 6, "{n}");
    for k in 1..=n {
        for fail in [Fail::After, Fail::Before(TErr::Net("cut".into()))] {
            let (d, g, pc, titles) = setup();
            let at = g.requests() + k;
            // A crash: what was saved before request k is all that is left.
            let snap: std::rc::Rc<std::cell::RefCell<Option<Snap>>> = std::rc::Rc::default();
            {
                let (s, g2, dir, pf, dd) = (
                    snap.clone(),
                    g.clone(),
                    pc.dir.clone(),
                    service::file(&pc.roots),
                    d.clone(),
                );
                g.0.borrow_mut().probe = Some(Box::new(move || {
                    if g2.0.try_borrow().is_ok_and(|x| x.requests + 1 == at) {
                        let st = std::fs::read(super::gstate::path(&dir)).unwrap_or_default();
                        let pr = std::fs::read(&pf).unwrap_or_default();
                        *s.borrow_mut() = Some((st, pr, dd.0.borrow().files.clone()));
                    }
                }));
            }
            g.fail_at(at, fail.clone());
            let _ = pc.mirror(&d, &g, NOW + MIN);
            g.0.borrow_mut().probe = None;
            if let Some((st, pr, files)) = snap.borrow_mut().take() {
                std::fs::write(super::gstate::path(&pc.dir), st).unwrap();
                if pr.is_empty() {
                    let _ = std::fs::remove_file(service::file(&pc.roots));
                } else {
                    std::fs::write(service::file(&pc.roots), pr).unwrap();
                }
                d.0.borrow_mut().files = files;
            }
            pc.ok(&d, &g, NOW + 2 * MIN);
            pc.ok(&d, &g, NOW + 3 * MIN);
            quiet(&pc, &d, &g, NOW + 4 * MIN);
            for t in &titles {
                let t = if t == "a" { "a2" } else { t.as_str() };
                assert!(pc.open_titles().contains(t), "k={k} {fail:?}: lost {t}");
            }
            assert!(pc.open_titles().contains("new there"), "k={k}");
            for l in g.0.borrow().lists.clone() {
                no_twins(&g, &l.id);
            }
            assert_eq!(g.0.borrow().lists.len(), 2, "k={k} {fail:?}: a twin list");
            assert_eq!(
                pc.store()
                    .get(
                        &pc.pairs()
                            .tasks
                            .keys()
                            .find(|k| pc.title(task_of_key(k)).as_deref() == Some("b"))
                            .map(|k| task_of_key(k).to_string())
                            .unwrap()
                    )
                    .unwrap()
                    .note,
                "from phone"
            );
        }
    }
}

/// State file, pairs file and Drive as they were when a crash came.
type Snap = (
    Vec<u8>,
    Vec<u8>,
    BTreeMap<String, (glasslet_drive::RFile, String)>,
);

fn task_of_key(k: &str) -> &str {
    super::pairs::task_of(k)
}

#[test]
fn rate_limits_and_server_errors_back_off_and_go_on() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    for i in 0..5 {
        pc.add(None, &format!("t{i}"), None);
    }
    // A 429 and a 503 once each: waited for, the run finishes.
    let base = g.requests();
    g.fail_at(base + 3, Fail::Before(TErr::Limit("slow down".into())));
    g.fail_at(base + 5, Fail::Before(TErr::Server(503, "busy".into())));
    let r = pc.ok(&d, &g, NOW);
    assert_eq!(r.created_there, 5);
    assert!(pc.gs().slow_ms >= 500);
    // Limits every time from here: the run stops, says it goes on, keeps its place.
    let tl = pc.tl();
    let cursor = pc.gs().cursor.get(&tl).cloned();
    pc.add(None, "later", None);
    g.0.borrow_mut().fail_from = Some((g.requests() + 2, TErr::Limit("quota".into())));
    let r = pc.mirror(&d, &g, NOW + MIN);
    assert!(
        r.pace != Pace::Done && !r.errors.is_empty() && r.off.is_none(),
        "{r:?}"
    );
    assert!(pc.gs().more && pc.gs().slow_ms > 500);
    assert_eq!(
        pc.gs().cursor.get(&tl).cloned(),
        cursor,
        "the listing place did not move"
    );
    g.0.borrow_mut().fail_from = None;
    pc.ok(&d, &g, NOW + 2 * MIN);
    assert!(live_titles(&g, &tl).contains(&"later".to_string()));
    quiet(&pc, &d, &g, NOW + 3 * MIN);
}

#[test]
fn a_run_stops_at_its_request_limit_and_the_next_goes_on() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    for i in 0..25 {
        pc.add(None, &format!("t{i}"), None);
    }
    let mut runs = 0;
    loop {
        runs += 1;
        let r = pc.mirror_o(
            &d,
            &g,
            &Opts {
                max_requests: 8,
                ..Pc::opts(NOW + runs * MIN)
            },
        );
        assert!(r.errors.is_empty() && r.requests <= 8, "{r:?}");
        if r.pace == Pace::Done {
            break;
        }
        assert!(runs < 20);
    }
    assert!(runs >= 4);
    assert_eq!(live_titles(&g, &pc.tl()).len(), 25);
    no_twins(&g, &pc.tl());
    quiet(&pc, &d, &g, NOW + 30 * MIN);
}

#[test]
fn the_time_limit_counts_the_pace_between_writes() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    for i in 0..10 {
        pc.add(None, &format!("t{i}"), None);
    }
    // Two writes a second, 3 seconds: a few writes, then "more".
    let r = pc.mirror_o(
        &d,
        &g,
        &Opts {
            max_ms: 3000,
            ..Pc::opts(NOW)
        },
    );
    assert!(r.pace != Pace::Done && r.created_there < 10, "{r:?}");
}

#[test]
fn a_revoked_sign_in_turns_the_mirror_off_with_a_note() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    g.0.borrow_mut().fail_from = Some((g.requests() + 1, TErr::Auth("invalid_grant".into())));
    let r = pc.mirror(&d, &g, NOW + MIN);
    assert!(
        r.auth
            && r.off
                .as_deref()
                .is_some_and(|o| o.contains("Sign in again")),
        "{r:?}"
    );
    assert_ne!(pc.gs().off_note.len(), 0);
    assert!(
        pc.store()
            .get(&pc.pairs().tasks.keys().next().unwrap().clone())
            .is_some(),
        "nothing here changed"
    );
    // A refused scope (403 that is not a rate limit) too.
    g.0.borrow_mut().fail_from = Some((
        g.requests() + 1,
        TErr::Denied("insufficientPermissions".into()),
    ));
    let r = pc.mirror(&d, &g, NOW + 2 * MIN);
    assert!(!r.auth && r.off.is_some());
}

#[test]
fn many_google_deletes_stop_until_allowed() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let ids: Vec<String> = (0..4)
        .map(|i| pc.add(None, &format!("t{i}"), None))
        .collect();
    pc.ok(&d, &g, NOW);
    for id in ids.iter().rev() {
        g.user_delete(&pc.g(id));
    }
    let r = pc.mirror(&d, &g, NOW + MIN);
    assert!(r.blocked.is_some() && r.to_trash == 0, "{r:?}");
    assert_eq!(pc.store().all_tasks().count(), 4);
    let r = pc.mirror_o(
        &d,
        &g,
        &Opts {
            allow_deletes: true,
            ..Pc::opts(NOW + 2 * MIN)
        },
    );
    assert_eq!(r.to_trash, 4, "{r:?}");
    assert_eq!(pc.store().trash.len(), 4);
}

#[test]
fn a_google_list_deleted_turns_that_list_off_and_keeps_the_tasks() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let a = pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    g.user_delete_list(&pc.tl());
    let r = pc.ok(&d, &g, NOW + MIN);
    assert!(!r.notes.is_empty(), "{r:?}");
    assert!(pc.store().get(&a).is_some());
    assert!(pc.gs().lists_off.contains_key("tasks"));
    assert!(g.0.borrow().lists.is_empty(), "not made again");
}

#[test]
fn a_deleted_glasslet_list_leaves_google_alone() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let w = pc.store().list_add("work", None, NOW).unwrap();
    pc.add(Some(&w), "w1", None);
    pc.ok(&d, &g, NOW);
    let tw = pc.pairs().lists[&w].clone();
    pc.store().list_remove(&w, NOW + MIN).unwrap();
    pc.ok(&d, &g, NOW + MIN);
    assert_eq!(live_titles(&g, &tw), ["w1"]);
}

#[test]
fn network_requests_never_hold_todos_lock() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.add(None, "a", None);
    let tl_dummy = g.user_list("other");
    let _ = tl_dummy;
    let state = pc.roots.state.clone();
    let busy = std::rc::Rc::new(Cell::new(0));
    let b = busy.clone();
    g.0.borrow_mut().probe = Some(Box::new(move || {
        std::fs::create_dir_all(&state).unwrap();
        match glasslet_shell::paths::DirLock::try_acquire_for(
            &state,
            std::time::Duration::from_millis(0),
        ) {
            Ok(Some(_)) => {}
            _ => b.set(b.get() + 1),
        }
    }));
    pc.ok(&d, &g, NOW);
    let x = g.user_add(&pc.tl(), "phone", None);
    let _ = x;
    pc.ok(&d, &g, NOW + MIN);
    assert_eq!(busy.get(), 0);
}

#[test]
fn two_pcs_meet_one_item_each_and_twins_are_tidied() {
    let (d, g) = (Fake::new(), FakeTasks::new());
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "shared", None);
    a.drive(&d, NOW);
    b.drive(&d, NOW);
    assert!(b.store().get(&task_x).is_some());
    // Both mirror before either's pairs reached the other: two Google lists, two items.
    a.ok(&d, &g, NOW + MIN);
    // b reads Drive's pairs first, so to make twins b's run starts from an empty copy.
    let before = d.0.borrow().files.clone();
    d.0.borrow_mut()
        .files
        .retain(|_, (f, _)| f.name != pairs::DOC);
    // (and a's list does not show yet, else b takes it by its name)
    let title = std::mem::take(&mut g.0.borrow_mut().lists[0].title);
    b.ok(&d, &g, NOW + MIN);
    g.0.borrow_mut().lists[0].title = title;
    // Bring a's pairs back (as if both had uploaded).
    for (k, (mut f, t)) in before
        .into_iter()
        .filter(|(_, (f, _))| f.name == pairs::DOC)
    {
        f.id = format!("{k}-a");
        d.0.borrow_mut().files.insert(f.id.clone(), (f, t));
    }
    assert_eq!(g.0.borrow().lists.len(), 2);
    for _ in 0..3 {
        a.sync(&d, &g, NOW + 2 * MIN);
        b.sync(&d, &g, NOW + 2 * MIN);
    }
    let pa = a.pairs();
    assert_eq!(pa, b.pairs());
    let tl = pa.lists["tasks"].clone();
    assert_eq!(live_titles(&g, &tl), ["shared"]);
    // The empty twin list went. (b also took a's untitled list for a new
    // Glasslet list: that one now has a Google list of its own, agy 2차 #3.)
    let there: BTreeSet<String> = g.0.borrow().lists.iter().map(|l| l.id.clone()).collect();
    assert_eq!(
        there,
        pa.lists.values().cloned().collect(),
        "the empty twin list went"
    );
    assert_eq!(there.len(), pa.lists.len());
    // The dropped twin's deletion was not read as "the user deleted it".
    assert!(a.store().get(&task_x).is_some() && b.store().get(&task_x).is_some());
    // Both get the same new Google item: one task.
    let task_y = g.user_add(&tl, "from phone", None);
    a.ok(&d, &g, NOW + 3 * MIN);
    b.ok(&d, &g, NOW + 3 * MIN);
    a.drive(&d, NOW + 4 * MIN);
    b.drive(&d, NOW + 4 * MIN);
    a.drive(&d, NOW + 4 * MIN);
    let id = gid(&tl, &task_y);
    let count = |pc: &Pc| {
        pc.store()
            .all_tasks()
            .filter(|(_, _, t)| t.title == "from phone")
            .count()
    };
    assert_eq!((count(&a), count(&b)), (1, 1));
    assert!(a.store().get(&id).is_some());
    for _ in 0..2 {
        a.sync(&d, &g, NOW + 5 * MIN);
        b.sync(&d, &g, NOW + 5 * MIN);
    }
    assert_eq!(live_titles(&g, &tl), ["from phone", "shared"]);
}

#[test]
fn a_pair_from_another_pc_without_a_base_sends_glasslets_values() {
    let (d, g) = (Fake::new(), FakeTasks::new());
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_x = a.add(None, "x", None);
    a.drive(&d, NOW);
    a.ok(&d, &g, NOW);
    b.drive(&d, NOW + MIN);
    // Google changed it, and b has no base: Glasslet's value goes, Google's is kept aside.
    let gx = a.g(&task_x);
    g.user_edit(&gx, |t| t.title = "google".into());
    let report = b.ok(&d, &g, NOW + MIN);
    assert_eq!(g.task(&gx).title, "x");
    assert_eq!(b.store().get(&task_x).unwrap().title, "x");
    assert_eq!(report.aside, 1, "{report:?}");
    quiet(&b, &d, &g, NOW + 2 * MIN);
}

#[test]
fn todos_and_memos_engines_leave_the_pairs_document_alone() {
    let (d, g, mut pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.add(None, "a", None);
    pc.drive(&d, NOW);
    pc.ok(&d, &g, NOW);
    let doc = |d: &Fake| {
        d.0.borrow()
            .files
            .values()
            .find(|(f, _)| f.name == pairs::DOC)
            .cloned()
    };
    let before = doc(&d).unwrap();
    pc.drive(&d, NOW + MIN);
    let memo = pc.base.join("memo");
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
    assert_eq!(r.errors.len(), 0);
    let after = doc(&d).unwrap();
    assert_eq!(before.1, after.1);
    assert!(!after.0.props.contains_key("gone"));
    let _ = d.clone().list().unwrap();
}

#[test]
fn turning_on_needs_the_scope_and_off_keeps_the_pairs() {
    let base =
        std::env::temp_dir().join(format!("glasslet-gtasks-cfg-{}", glasslet_shell::id::new()));
    let p = glasslet_drive::Paths::under(base.clone());
    let c = glasslet_drive::Config::load(&p)
        .with_drive("a@b", &["https://www.googleapis.com/auth/drive.appdata"]);
    c.save(&p).unwrap();
    assert!(service::set_on(&p, true, &[]).is_err());
    let c = c.with_drive(
        "a@b",
        &[
            "https://www.googleapis.com/auth/drive.appdata",
            super::SCOPE,
        ],
    );
    c.save(&p).unwrap();
    service::set_on(&p, true, &["L1".to_string()]).unwrap();
    let s = service::status(&p);
    assert!(s.on && s.scope && s.only == Some(vec!["L1".to_string()]));
    assert!(
        !glasslet_drive::Config::load(&p).todo_sync.todo,
        "the mirror runs without Todo's Drive sync (S9)"
    );
    service::set_on(&p, false, &[]).unwrap();
    assert!(!service::status(&p).on);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn switching_the_mirror_waits_for_a_running_sync() {
    // A run holds the sync lock; the switch waits for it, so the run never
    // saves its state over the switch (agy implementation audit #10).
    let base = std::env::temp_dir().join(format!(
        "glasslet-gtasks-lock-{}",
        glasslet_shell::id::new()
    ));
    let p = glasslet_drive::Paths::under(base.clone());
    let c = glasslet_drive::Config::load(&p).with_drive(
        "a@b",
        &[
            "https://www.googleapis.com/auth/drive.appdata",
            super::SCOPE,
        ],
    );
    c.save(&p).unwrap();
    let lock = glasslet_drive::account::lock(&p).unwrap();
    let held = std::time::Instant::now();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(lock);
    });
    service::set_on(&p, true, &[]).unwrap();
    assert!(
        held.elapsed() >= std::time::Duration::from_millis(300),
        "the switch did not wait for the lock"
    );
    t.join().unwrap();
    assert!(service::status(&p).on);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn many_items_gone_from_a_full_listing_stop_too() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let ids: Vec<String> = (0..4)
        .map(|i| pc.add(None, &format!("t{i}"), None))
        .collect();
    pc.ok(&d, &g, NOW);
    for id in ids.iter().rev() {
        g.forget(&pc.g(id));
    }
    let r = pc.mirror(&d, &g, NOW + DAY_MS + MIN);
    assert!(r.blocked.is_some() && r.to_trash == 0, "{r:?}");
    let r = pc.mirror_o(
        &d,
        &g,
        &Opts {
            allow_deletes: true,
            ..Pc::opts(NOW + DAY_MS + 2 * MIN)
        },
    );
    assert_eq!(r.to_trash, 4, "{r:?}");
}

#[test]
fn an_empty_list_does_not_put_off_the_days_full_listing() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.store().list_add("empty", None, NOW).unwrap();
    let task_a = pc.add(None, "a", None);
    let task_b = pc.add(None, "b", None);
    pc.ok(&d, &g, NOW);
    pc.ok(&d, &g, NOW + DAY_MS / 2);
    assert_eq!(pc.gs().full_at, NOW);
    g.forget(&pc.g(&task_a));
    let report = pc.ok(&d, &g, NOW + DAY_MS + MIN);
    assert_eq!(
        report.to_trash, 1,
        "the day's full listing saw it gone: {report:?}"
    );
    assert!(pc.store().get(&task_b).is_some());
}

#[test]
fn a_repeat_moved_here_and_moved_on_is_moved_in_google_not_back_here() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let r1 = pc.add_repeat("stretch", "2026-12-03");
    let w = pc.store().list_add("work", None, NOW).unwrap();
    pc.ok(&d, &g, NOW);
    let g1 = pc.g(&format!("{r1}@2026-12-03"));
    pc.store().move_to(&r1, &w, NOW + MIN).unwrap();
    pc.store().skip(&r1, NOW + MIN).unwrap();
    pc.ok(&d, &g, NOW + MIN);
    pc.ok(&d, &g, NOW + 2 * MIN);
    let store = pc.store();
    let (li, _) = store.find(&r1).unwrap();
    assert_eq!(store.lists[li].list.id, w, "still in work here");
    let tw = pc.pairs().lists[&w].clone();
    let k = format!("{r1}@2026-12-04");
    assert_eq!(pc.g(&k), g1);
    assert_eq!(g.list_of(&g1), tw);
    assert_eq!(g.task(&g1).due.as_deref(), Some("2026-12-04"));
    quiet(&pc, &d, &g, NOW + 3 * MIN);
}

#[test]
fn the_days_request_cap_waits_for_tomorrow() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    for i in 0..5 {
        pc.add(None, &format!("t{i}"), None);
    }
    let r = pc.mirror_o(
        &d,
        &g,
        &Opts {
            day_max: 3,
            ..Pc::opts(NOW)
        },
    );
    assert!(r.pace == Pace::Later && !r.notes.is_empty(), "{r:?}");
    let r = pc.mirror_o(
        &d,
        &g,
        &Opts {
            day_max: 3,
            ..Pc::opts(NOW + MIN)
        },
    );
    assert_eq!(r.requests, 0, "{r:?}");
    // The next day counts from zero.
    let r = pc.mirror_o(
        &d,
        &g,
        &Opts {
            day_max: 300,
            ..Pc::opts(NOW + DAY_MS)
        },
    );
    assert!(r.pace == Pace::Done, "{r:?}");
    assert_eq!(live_titles(&g, &pc.tl()).len(), 5);
}

#[test]
fn the_mirror_runs_only_after_a_clean_drive_round() {
    use crate::engine::Report as R;
    let c = glasslet_drive::Config {
        google: true,
        todo_sync: glasslet_drive::TodoSync {
            todo: true,
            gtasks: true,
        },
        ..glasslet_drive::Config::default()
    };
    assert!(crate::service::mirror_may_run(&c, &R::default()));
    assert!(!crate::service::mirror_may_run(
        &glasslet_drive::Config {
            todo_sync: glasslet_drive::TodoSync {
                gtasks: false,
                ..c.todo_sync
            },
            ..c.clone()
        },
        &R::default()
    ));
    assert!(!crate::service::mirror_may_run(
        &c,
        &R {
            frozen: vec!["x".into()],
            ..R::default()
        }
    ));
    assert!(!crate::service::mirror_may_run(
        &c,
        &R {
            blocked: Some("b".into()),
            ..R::default()
        }
    ));
    assert!(!crate::service::mirror_may_run(
        &c,
        &R {
            halt: crate::engine::Halt {
                join: true,
                ..Default::default()
            },
            ..R::default()
        }
    ));
    assert!(!crate::service::mirror_may_run(
        &c,
        &R {
            auth: true,
            ..R::default()
        }
    ));
    assert!(!crate::service::mirror_may_run(
        &c,
        &R {
            clock: Some("c".into()),
            ..R::default()
        }
    ));
    assert!(!crate::service::mirror_may_run(
        &c,
        &R {
            errors: vec!["e".into()],
            ..R::default()
        }
    ));
}

// ------------------------------------------------ subtasks, order, import

/// A Glasslet list's open tasks in hand order, subtasks as `"  title"`.
fn here_outline(pc: &Pc, list: &str) -> Vec<String> {
    let s = pc.store();
    let l = s.list(list).unwrap();
    let mut top: Vec<&glasslet_todo_core::Task> = l
        .items
        .iter()
        .filter(|t| !t.done && glasslet_todo_core::tree::parent_in(l, t).is_none())
        .collect();
    top.sort_by(|a, b| (&a.order, &a.id).cmp(&(&b.order, &b.id)));
    let mut out = Vec::new();
    for t in top {
        out.push(t.title.clone());
        for k in glasslet_todo_core::tree::children(l, &t.id) {
            out.push(format!("  {}", s.get(&k).unwrap().title));
        }
    }
    out
}

fn list_named(pc: &Pc, name: &str) -> String {
    pc.store()
        .lists
        .iter()
        .find(|e| e.list.name == name)
        .map(|e| e.list.id.clone())
        .unwrap()
}

/// A quiet run that also writes nothing here.
fn still(pc: &Pc, d: &Fake, g: &FakeTasks, now: i64) {
    quiet(pc, d, g, now);
    let r = pc.ok(d, g, now + 1);
    assert_eq!(
        (r.sent, r.received, r.placed_here, r.placed_there),
        (0, 0, 0, 0),
        "{r:?}"
    );
}

#[test]
fn subtasks_and_order_go_to_google_in_place_then_nothing() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_c = pc.add(None, "c", None);
    let task_b = pc.add(None, "b", None);
    let task_a = pc.add(None, "a", None);
    pc.store()
        .set_parent(
            &task_c,
            Some(&task_a),
            &glasslet_todo_core::Place::Bottom,
            NOW,
        )
        .unwrap();
    let a2 = pc
        .store()
        .create(
            None,
            NewTask {
                title: "a2".into(),
                parent: Some(task_a.clone()),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap();
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    assert_eq!(here_outline(&pc, "tasks"), ["a", "  c", "  a2", "b"]);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    still(&pc, &d, &g, NOW + MIN);
    // Moves here: b first, c out to the top level after b, a2 under b.
    let store = &mut pc.store();
    store
        .set_parent(
            &task_b,
            None,
            &glasslet_todo_core::Place::Top,
            NOW + 2 * MIN,
        )
        .unwrap();
    store
        .set_parent(
            &task_c,
            None,
            &glasslet_todo_core::Place::After(task_b.clone()),
            NOW + 2 * MIN,
        )
        .unwrap();
    store
        .set_parent(
            &a2,
            Some(&task_b),
            &glasslet_todo_core::Place::Top,
            NOW + 2 * MIN,
        )
        .unwrap();
    let writes = g.writes();
    let report = pc.ok(&d, &g, NOW + 2 * MIN);
    assert!(
        report.placed_there >= 1 && report.placed_here == 0,
        "{report:?}"
    );
    assert!(
        g.writes() - writes <= 3,
        "few moves: {:?}",
        g.0.borrow().log.iter().rev().take(6).collect::<Vec<_>>()
    );
    assert_eq!(here_outline(&pc, "tasks"), ["b", "  a2", "c", "a"]);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    still(&pc, &d, &g, NOW + 3 * MIN);
}

#[test]
fn google_s_moves_and_subtasks_come_here_without_writing_back() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_c = pc.add(None, "c", None);
    let task_b = pc.add(None, "b", None);
    let task_a = pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    let (ga, gb, gc) = (pc.g(&task_a), pc.g(&task_b), pc.g(&task_c));
    // In Google's app: c first, b under a, a new subtask under c.
    g.user_place(&gc, None, None);
    g.user_place(&gb, Some(&ga), None);
    let _ = g.user_add_under(&tl, &gc, "c1");
    let writes = g.writes();
    let report = pc.ok(&d, &g, NOW + MIN);
    assert_eq!(g.writes(), writes, "nothing sent back: {report:?}");
    assert!(report.placed_here >= 2, "{report:?}");
    assert_eq!(here_outline(&pc, "tasks"), ["c", "  c1", "a", "  b"]);
    assert_eq!(
        pc.store().parent_of(&task_b).as_deref(),
        Some(task_a.as_str())
    );
    still(&pc, &d, &g, NOW + 2 * MIN);
    // Both move: this PC's order wins.
    g.user_place(&ga, None, None);
    pc.store().move_step(&task_c, false, NOW + 3 * MIN).unwrap();
    pc.ok(&d, &g, NOW + 3 * MIN);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    assert_eq!(here_outline(&pc, "tasks"), ["a", "  b", "c", "  c1"]);
    still(&pc, &d, &g, NOW + 4 * MIN);
}

#[test]
fn first_mirror_takes_google_s_lists_tasks_subtasks_and_order() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    // Google already has two lists; this PC has a list of the same name as one.
    let mine = g.user_list("My Tasks");
    let groc = g.user_list("Groceries");
    let task_x = g.user_add(&mine, "x", None);
    let task_y = g.user_add(&mine, "y", Some("2026-12-24"));
    g.user_place(&task_x, None, Some(&task_y));
    let _ = g.user_add_under(&mine, &task_y, "y1");
    let _ = g.user_add_under(&mine, &task_y, "y2");
    g.user_add(&groc, "milk", None);
    let gl = pc.store().list_add("groceries", None, NOW).unwrap();
    pc.add(Some(&gl), "eggs", None);
    let report = pc.ok(&d, &g, NOW);
    assert!(
        report.lists_taken.contains(&("My Tasks".into(), false))
            && report.lists_taken.contains(&("Groceries".into(), true)),
        "{report:?}"
    );
    let ml = list_named(&pc, "My Tasks");
    assert_eq!(here_outline(&pc, &ml), ["y", "  y1", "  y2", "x"]);
    assert_eq!(
        pc.pairs().lists[&gl],
        groc,
        "paired by name, no second list"
    );
    assert_eq!(
        g.0.borrow()
            .lists
            .iter()
            .filter(|l| l.title.eq_ignore_ascii_case("groceries"))
            .count(),
        1
    );
    assert_eq!(live_titles(&g, &groc), ["eggs", "milk"]);
    let mut here = here_outline(&pc, &gl);
    here.sort();
    assert_eq!(here, ["eggs", "milk"]);
    assert_eq!(g.outline(&groc), here_outline(&pc, &gl));
    // This PC's default list went to Google as its own list.
    assert!(pc.pairs().lists.contains_key("tasks"));
    still(&pc, &d, &g, NOW + MIN);
    // A list made in Google later comes too; with `only` set it does not.
    let later = g.user_list("Later");
    g.user_add(&later, "z", None);
    pc.ok(&d, &g, NOW + 2 * MIN);
    assert_eq!(here_outline(&pc, &list_named(&pc, "Later")), ["z"]);
    let mut st = pc.gs();
    st.only = Some(["tasks".to_string()].into());
    st.save(&pc.dir).unwrap();
    let _ = g.user_list("Not taken");
    pc.ok(&d, &g, NOW + 3 * MIN);
    assert!(pc.store().lists.iter().all(|e| e.list.name != "Not taken"));
}

#[test]
fn an_older_state_without_places_upgrades_without_moving_anything() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_b = pc.add(None, "b", None);
    let task_a = pc.add(None, "a", None);
    pc.store()
        .set_parent(
            &task_b,
            Some(&task_a),
            &glasslet_todo_core::Place::Bottom,
            NOW,
        )
        .unwrap();
    pc.ok(&d, &g, NOW);
    pc.ok(&d, &g, NOW + 1);
    // As an older version left it: no places, no bases, not ordered.
    let path = super::gstate::path(&pc.dir);
    let mut v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("ordered");
    for p in v["proj"].as_object_mut().unwrap().values_mut() {
        for k in ["b", "gp", "ps"] {
            p.as_object_mut().unwrap().remove(k);
        }
    }
    std::fs::write(&path, v.to_string()).unwrap();
    let writes = g.writes();
    let report = pc.ok(&d, &g, NOW + MIN);
    assert_eq!((g.writes(), report.placed_here), (writes, 0), "{report:?}");
    assert!(
        pc.gs().ordered
            && pc
                .gs()
                .proj
                .values()
                .all(|p| p.base.is_some() && !p.pos.is_empty())
    );
    still(&pc, &d, &g, NOW + 2 * MIN);
}

#[test]
fn a_run_cut_while_ordering_goes_on_and_this_pc_s_order_wins() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let ids: Vec<String> = (0..8)
        .map(|i| pc.add(None, &format!("t{i}"), None))
        .collect();
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    // Reverse the order here.
    for id in ids.iter().rev() {
        pc.store()
            .set_parent(id, None, &glasslet_todo_core::Place::Top, NOW + MIN)
            .unwrap();
    }
    let o = Opts {
        max_requests: 5,
        ..Pc::opts(NOW + MIN)
    };
    let r = pc.mirror_o(&d, &g, &o);
    assert!(r.pace == Pace::Soon && r.placed_there > 0, "{r:?}");
    assert!(pc.gs().pushing.contains(&tl));
    for i in 0..10 {
        let r = pc.mirror(&d, &g, NOW + 2 * MIN + i);
        if r.pace == Pace::Done {
            break;
        }
    }
    assert!(pc.gs().pushing.is_empty());
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    assert_eq!(here_outline(&pc, "tasks")[0], "t0");
    still(&pc, &d, &g, NOW + 3 * MIN);
}

#[test]
fn two_pcs_agree_on_subtasks_and_order() {
    let (d, g) = (Fake::new(), FakeTasks::new());
    let (mut a, mut b) = (Pc::new(), Pc::new());
    let task_y = a.add(None, "y", None);
    let task_x = a.add(None, "x", None);
    a.sync(&d, &g, NOW);
    b.drive(&d, NOW);
    b.sync(&d, &g, NOW);
    let tl = a.tl();
    // a indents y under x; Google's app moves a new task first.
    a.store()
        .set_parent(
            &task_y,
            Some(&task_x),
            &glasslet_todo_core::Place::Bottom,
            NOW + MIN,
        )
        .unwrap();
    let task_z = g.user_add(&tl, "z", None);
    let _ = task_z;
    for _ in 0..3 {
        a.sync(&d, &g, NOW + 2 * MIN);
        b.sync(&d, &g, NOW + 2 * MIN);
    }
    assert_eq!(here_outline(&a, "tasks"), ["z", "x", "  y"]);
    assert_eq!(here_outline(&b, "tasks"), here_outline(&a, "tasks"));
    assert_eq!(g.outline(&tl), here_outline(&a, "tasks"));
    let writes = g.writes();
    a.sync(&d, &g, NOW + 3 * MIN);
    b.sync(&d, &g, NOW + 3 * MIN);
    assert_eq!(g.writes(), writes);
}

#[test]
fn mirror_only_keeps_the_pairs_on_this_pc_and_still_takes_google_s_lists() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_a = pc.add(None, "a", None);
    let mine = g.user_list("My Tasks");
    g.user_add(&mine, "from phone", None);
    let run = |now: i64| {
        let t = Cell::new(0i64);
        let mut clock = || t.get();
        let mut sleep = |ms: i64| t.set(t.get() + ms);
        let mut env = Env {
            clock: &mut clock,
            sleep: &mut sleep,
        };
        service::run_with(
            &pc.roots,
            &pc.dir,
            &mut g.clone(),
            None,
            &Pc::opts(now),
            &mut env,
        )
    };
    let report = run(NOW);
    assert!(report.ok(), "{report:?}");
    assert!(d.0.borrow().files.is_empty(), "nothing on Drive");
    assert!(pc.pairs().tasks.contains_key(&task_a));
    assert_eq!(
        here_outline(&pc, &list_named(&pc, "My Tasks")),
        ["from phone"]
    );
    let writes = g.writes();
    let report = run(NOW + MIN);
    assert!(
        report.ok() && !report.changed_here && g.writes() == writes,
        "{report:?}"
    );
}

#[test]
fn a_move_google_refuses_stays_this_pc_s_and_is_tried_again() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_p = pc.add(None, "p", None);
    let task_x = pc.add(None, "x", None);
    let k = pc
        .store()
        .create(
            None,
            NewTask {
                title: "k".into(),
                parent: Some(task_x.clone()),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap();
    pc.ok(&d, &g, NOW);
    // k is finished: in Google it stays x's (finished) subtask; it goes to
    // the top level first, so x can become one (agy review #3).
    pc.store().done(&k, Expect::Any, NOW + MIN).unwrap();
    pc.ok(&d, &g, NOW + MIN);
    pc.store()
        .set_parent(
            &task_x,
            Some(&task_p),
            &glasslet_todo_core::Place::Bottom,
            NOW + 2 * MIN,
        )
        .unwrap();
    let report = pc.ok(&d, &g, NOW + 2 * MIN);
    assert!(report.placed_here == 0, "{report:?}");
    assert_eq!(g.task(&pc.g(&task_x)).parent, Some(pc.g(&task_p)));
    assert_eq!(g.task(&pc.g(&k)).parent, None);
    still(&pc, &d, &g, NOW + 3 * MIN);
    // A move Google refuses: kept this PC's, never pulled back, tried again.
    let task_q = pc.add(None, "q", None);
    pc.ok(&d, &g, NOW + 4 * MIN);
    g.0.borrow_mut().refuse_place.insert(pc.g(&task_q));
    pc.store()
        .set_parent(
            &task_q,
            Some(&task_p),
            &glasslet_todo_core::Place::Bottom,
            NOW + 5 * MIN,
        )
        .unwrap();
    for i in 0..2 {
        let report = pc.mirror(&d, &g, NOW + 5 * MIN + i);
        assert!(
            !report.errors.is_empty() && report.placed_here == 0,
            "{report:?}"
        );
        assert_eq!(
            pc.store().parent_of(&task_q).as_deref(),
            Some(task_p.as_str()),
            "not pulled back"
        );
    }
    let _ = (task_x, k);
}

// ------------------------------------------------- agy review (2026-12-06)

#[test]
fn a_parent_deleted_in_google_keeps_a_subtask_edited_here_in_either_key_order() {
    // #1: the local cascade must not take an edit, nor fail on a subtask it took.
    for child_first in [false, true] {
        let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
        let (task_p, task_c, task_k) = if child_first {
            let task_c = pc.add(None, "c", None);
            let task_k = pc.add(None, "k", None);
            (pc.add(None, "p", None), task_c, task_k)
        } else {
            let task_p = pc.add(None, "p", None);
            let task_c = pc.add(None, "c", None);
            (task_p, task_c, pc.add(None, "k", None))
        };
        pc.store()
            .set_parent(
                &task_c,
                Some(&task_p),
                &glasslet_todo_core::Place::Bottom,
                NOW,
            )
            .unwrap();
        pc.store()
            .set_parent(
                &task_k,
                Some(&task_p),
                &glasslet_todo_core::Place::Bottom,
                NOW,
            )
            .unwrap();
        pc.ok(&d, &g, NOW);
        let tl = pc.tl();
        g.user_delete(&pc.g(&task_p));
        pc.store()
            .edit(
                &task_c,
                &Change {
                    title: Some("c edited".into()),
                    ..Change::default()
                },
                NOW + MIN,
            )
            .unwrap();
        let report = pc.ok(&d, &g, NOW + MIN);
        assert!(report.errors.is_empty(), "{child_first}: {report:?}");
        let store = pc.store();
        assert!(
            store.get(&task_p).is_none() && store.get(&task_k).is_none(),
            "{child_first}: the parent and the unchanged subtask go"
        );
        assert_eq!(
            store.get(&task_c).map(|t| t.title.clone()).as_deref(),
            Some("c edited"),
            "{child_first}: the edit stays"
        );
        assert_eq!(store.parent_of(&task_c), None);
        assert_eq!(live_titles(&g, &tl), ["c edited"], "{child_first}");
        pc.ok(&d, &g, NOW + 2 * MIN);
        assert_eq!(
            live_titles(&g, &tl),
            ["c edited"],
            "{child_first}: not deleted on the next run"
        );
        assert!(pc.store().get(&task_c).is_some());
    }
}

#[test]
fn a_sibling_finished_in_google_does_not_hide_google_s_move_of_the_next() {
    // #2: [a, b, c]; in Google b is checked off and c goes under a.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_c = pc.add(None, "c", None);
    let task_b = pc.add(None, "b", None);
    let task_a = pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    g.user_edit(&pc.g(&task_b), |t| t.completed = true);
    g.user_place(&pc.g(&task_c), Some(&pc.g(&task_a)), None);
    pc.ok(&d, &g, NOW + MIN);
    assert!(pc.store().get(&task_b).unwrap().done);
    assert_eq!(here_outline(&pc, "tasks"), ["a", "  c"]);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    still(&pc, &d, &g, NOW + 2 * MIN);
}

#[test]
fn a_task_with_subtasks_indented_here_goes_under_in_google_too() {
    // #3: Google refuses a task with subtasks as a subtask; its subtasks go first.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_b = pc.add(None, "b", None);
    let task_a = pc.add(None, "a", None);
    let b1 = pc
        .store()
        .create(
            None,
            NewTask {
                title: "b1".into(),
                parent: Some(task_b.clone()),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap();
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    assert_eq!(g.outline(&tl), ["a", "b", "  b1"]);
    assert!(pc.store().indent(&task_b, NOW + MIN).unwrap());
    assert_eq!(pc.store().parent_of(&b1).as_deref(), Some(task_a.as_str()));
    let report = pc.ok(&d, &g, NOW + MIN);
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(here_outline(&pc, "tasks"), ["a", "  b", "  b1"]);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    still(&pc, &d, &g, NOW + 2 * MIN);
}

#[test]
fn a_new_google_task_at_the_top_comes_at_the_top_on_an_incremental_run() {
    // #4: Google renumbers the siblings of a new item without stamping them.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.add(None, "b", None);
    let a = pc.add(None, "a", None);
    let a1 = pc
        .store()
        .create(
            None,
            NewTask {
                title: "a1".into(),
                parent: Some(a.clone()),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap();
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    // The newest stamp is a subtask's (the listing's cursor), not renumbered below.
    g.user_edit(&pc.g(&a1), |t| t.notes = "n".into());
    pc.ok(&d, &g, NOW + MIN);
    still(&pc, &d, &g, NOW + 2 * MIN);
    g.user_add(&tl, "z", None);
    let w = g.writes();
    pc.ok(&d, &g, NOW + 3 * MIN);
    assert_eq!(
        g.writes(),
        w,
        "Google's order is right: nothing sent {:?}",
        g.0.borrow().log.iter().rev().take(4).collect::<Vec<_>>()
    );
    assert_eq!(here_outline(&pc, "tasks"), ["z", "a", "  a1", "b"]);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    still(&pc, &d, &g, NOW + 4 * MIN);
}

#[test]
fn a_fresh_pc_takes_google_s_default_list_as_its_own_and_two_pcs_make_one_list() {
    // #5: no empty "할일" made and sent; the same Glasslet list on both PCs.
    let (d, g) = (Fake::new(), FakeTasks::new());
    let mine = g.user_list("My Tasks");
    let groc = g.user_list("Groceries");
    g.user_add(&mine, "x", None);
    g.user_add(&groc, "milk", None);
    let (mut pc1, mut pc2) = (Pc::new(), Pc::new());
    // At once: neither has seen the other's pairs yet (pc2 on its own Drive).
    pc1.ok(&d, &g, NOW);
    pc2.ok(&Fake::new(), &g, NOW);
    for pc in [&pc1, &pc2] {
        let s = pc.store();
        let mut names: Vec<(String, String)> = s
            .lists
            .iter()
            .map(|e| (e.list.id.clone(), e.list.name.clone()))
            .collect();
        names.sort();
        assert_eq!(names.len(), 2, "{names:?}");
        assert_eq!(s.list("tasks").unwrap().name, "My Tasks");
        assert_eq!(pc.pairs().lists["tasks"], mine);
    }
    assert_eq!(g.0.borrow().lists.len(), 2, "no list sent to Google");
    pc1.drive(&d, NOW + MIN);
    pc2.drive(&d, NOW + MIN);
    pc1.drive(&d, NOW + MIN);
    for pc in [&pc1, &pc2] {
        assert_eq!(pc.store().lists.len(), 2);
        let p = pc.pairs();
        let tls: BTreeSet<&String> = p.lists.values().collect();
        assert_eq!(
            tls.len(),
            p.lists.len(),
            "one Glasslet list per Google list: {:?}",
            p.lists
        );
        assert_eq!(
            pc.open_titles(),
            ["milk".to_string(), "x".to_string()].into()
        );
    }
    pc2.ok(&d, &g, NOW + 2 * MIN);
    pc1.ok(&d, &g, NOW + 2 * MIN);
    for pc in [&pc1, &pc2] {
        let p = pc.pairs();
        assert_eq!(p.lists.len(), 2, "{:?}", p.lists);
        assert!(p.dropped_lists.is_empty(), "{:?}", p.dropped_lists);
    }
    no_twins(&g, &mine);
    no_twins(&g, &groc);
    assert_eq!(g.0.borrow().lists.len(), 2);
}

#[test]
fn an_untitled_google_item_does_not_make_every_run_read_the_list_whole() {
    // #4 follow-up: the new-item test counts only items stamped after the cursor.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    still(&pc, &d, &g, NOW + MIN);
    let tl = pc.tl();
    g.user_add(&tl, "", None);
    pc.ok(&d, &g, NOW + 2 * MIN);
    let r0 = g.requests();
    pc.ok(&d, &g, NOW + 3 * MIN);
    let r1 = g.requests();
    pc.ok(&d, &g, NOW + 4 * MIN);
    assert_eq!(g.requests() - r1, r1 - r0, "same requests each quiet run");
    assert!(
        g.requests() - r1 <= 2,
        "tasklists and one incremental listing: {:?}",
        g.0.borrow().log.iter().rev().take(4).collect::<Vec<_>>()
    );
}

#[test]
fn a_subtask_reopened_in_google_under_a_finished_parent_reopens_it_on_both_sides() {
    // #13 through the mirror.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_p = pc.add(None, "p", None);
    let c = pc
        .store()
        .create(
            None,
            NewTask {
                title: "c".into(),
                parent: Some(task_p.clone()),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap();
    pc.ok(&d, &g, NOW);
    pc.store().done(&task_p, Expect::Any, NOW + MIN).unwrap();
    pc.ok(&d, &g, NOW + MIN);
    assert!(g.task(&pc.g(&c)).completed);
    g.user_edit(&pc.g(&c), |t| t.completed = false);
    let report = pc.ok(&d, &g, NOW + 2 * MIN);
    assert!(report.errors.is_empty(), "{report:?}");
    let store = pc.store();
    assert!(!store.get(&c).unwrap().done && !store.get(&task_p).unwrap().done);
    assert_eq!(store.parent_of(&c).as_deref(), Some(task_p.as_str()));
    // The parent opened here after its own pair ran: Google hears it on the next run.
    pc.ok(&d, &g, NOW + 3 * MIN);
    assert!(
        !g.task(&pc.g(&task_p)).completed,
        "the parent opened in Google too"
    );
    still(&pc, &d, &g, NOW + 4 * MIN);
}

#[test]
fn a_task_moved_here_after_a_deleted_sibling_is_not_pulled_back() {
    // agy 2차 #1: [x, y, a, b, c]; here b is deleted and c goes after x.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_c = pc.add(None, "c", None);
    let task_b = pc.add(None, "b", None);
    pc.add(None, "a", None);
    pc.add(None, "y", None);
    let task_x = pc.add(None, "x", None);
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    still(&pc, &d, &g, NOW + MIN);
    pc.store().delete(&task_b, NOW + 2 * MIN).unwrap();
    pc.store()
        .set_parent(
            &task_c,
            None,
            &glasslet_todo_core::Place::After(task_x.clone()),
            NOW + 2 * MIN,
        )
        .unwrap();
    let report = pc.ok(&d, &g, NOW + 2 * MIN);
    assert_eq!(report.placed_here, 0, "{report:?}");
    assert_eq!(here_outline(&pc, "tasks"), ["x", "c", "y", "a"]);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    still(&pc, &d, &g, NOW + 3 * MIN);
}

#[test]
fn a_task_moved_in_google_after_a_sibling_deleted_there_comes_here() {
    // agy 2차 #1, the other side: in Google b is deleted and c goes after x.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_c = pc.add(None, "c", None);
    let task_b = pc.add(None, "b", None);
    pc.add(None, "a", None);
    pc.add(None, "y", None);
    let task_x = pc.add(None, "x", None);
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    still(&pc, &d, &g, NOW + MIN);
    g.user_delete(&pc.g(&task_b));
    g.user_place(&pc.g(&task_c), None, Some(&pc.g(&task_x)));
    pc.ok(&d, &g, NOW + 2 * MIN);
    assert!(pc.store().get(&task_b).is_none());
    assert_eq!(here_outline(&pc, "tasks"), ["x", "c", "y", "a"]);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    still(&pc, &d, &g, NOW + 3 * MIN);
}

#[test]
fn a_parent_moved_to_another_list_here_takes_its_subtasks_in_either_key_order() {
    // agy 2차 #2: Google moves the subtasks along with the parent.
    for child_first in [false, true] {
        let (drive, gtasks, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
        let (task_x, task_y) = (pc.add(None, "x", None), pc.add(None, "y", None));
        let (lo, hi) = if task_x < task_y {
            (task_x, task_y)
        } else {
            (task_y, task_x)
        };
        let (parent, child) = if child_first { (hi, lo) } else { (lo, hi) };
        for (id, title) in [(&parent, "p"), (&child, "c")] {
            pc.store()
                .edit(
                    id,
                    &Change {
                        title: Some(title.into()),
                        ..Change::default()
                    },
                    NOW,
                )
                .unwrap();
        }
        pc.store()
            .set_parent(
                &child,
                Some(&parent),
                &glasslet_todo_core::Place::Bottom,
                NOW,
            )
            .unwrap();
        pc.add(None, "k", None);
        let work = pc.store().list_add("work", None, NOW).unwrap();
        pc.ok(&drive, &gtasks, NOW);
        let tw = pc.pairs().lists[&work].clone();
        still(&pc, &drive, &gtasks, NOW + MIN);
        pc.store().move_to(&parent, &work, NOW + 2 * MIN).unwrap();
        let report = pc.ok(&drive, &gtasks, NOW + 2 * MIN);
        assert!(report.errors.is_empty(), "{child_first}: {report:?}");
        assert_eq!(pc.pairs().tasks[&child].l, tw, "{child_first}");
        assert_eq!(here_outline(&pc, &work), ["p", "  c"], "{child_first}");
        assert_eq!(
            gtasks.outline(&tw),
            here_outline(&pc, &work),
            "{child_first}"
        );
        // A day on (a whole listing): the subtask is still there on both sides.
        pc.ok(&drive, &gtasks, NOW + DAY_MS + 3 * MIN);
        assert_eq!(here_outline(&pc, &work), ["p", "  c"], "{child_first}");
        assert_eq!(
            gtasks.outline(&tw),
            here_outline(&pc, &work),
            "{child_first}"
        );
        still(&pc, &drive, &gtasks, NOW + DAY_MS + 4 * MIN);
    }
}

#[test]
fn a_finished_subtask_left_out_of_an_incremental_listing_still_goes_first() {
    // agy 2차 #4: b's finished subtask is not in this run's listing.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_b = pc.add(None, "b", None);
    let task_a = pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    // A finished subtask (made in Google: a task finished here is sent at the top level).
    let gb1 = g.user_add_under(&tl, &pc.g(&task_b), "b1");
    g.user_edit(&gb1, |t| t.completed = true);
    pc.ok(&d, &g, NOW + MIN / 2);
    // A later edit moves the listing's cursor past the subtask.
    g.user_edit(&pc.g(&task_a), |t| t.notes = "later".into());
    pc.ok(&d, &g, NOW + MIN * 3 / 4);
    still(&pc, &d, &g, NOW + MIN);
    assert!(
        pc.store()
            .set_parent(
                &task_b,
                Some(&task_a),
                &glasslet_todo_core::Place::Bottom,
                NOW + 2 * MIN
            )
            .is_ok()
    );
    let report = pc.ok(&d, &g, NOW + 2 * MIN);
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(here_outline(&pc, "tasks"), ["a", "  b"]);
    assert_eq!(g.outline(&tl), here_outline(&pc, "tasks"));
    assert_eq!(
        g.task(&pc.g(&task_b)).parent.as_deref(),
        Some(pc.g(&task_a).as_str())
    );
    still(&pc, &d, &g, NOW + 3 * MIN);
}

#[test]
fn a_subtask_google_will_not_move_keeps_its_parent_s_move_for_later() {
    // agy 2차 #4: a subtask Google refuses to move (a cleared one, say).
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_b = pc.add(None, "b", None);
    let task_a = pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    let tl = pc.tl();
    // A finished subtask (made in Google: a task finished here is sent at the top level).
    let gb1 = g.user_add_under(&tl, &pc.g(&task_b), "b1");
    g.user_edit(&gb1, |t| t.completed = true);
    pc.ok(&d, &g, NOW + MIN / 2);
    // A later edit moves the listing's cursor past the subtask.
    g.user_edit(&pc.g(&task_a), |t| t.notes = "later".into());
    pc.ok(&d, &g, NOW + MIN * 3 / 4);
    g.user_clear_completed(&tl);
    g.0.borrow_mut().refuse_place.insert(gb1);
    pc.ok(&d, &g, NOW + MIN);
    still(&pc, &d, &g, NOW + 2 * MIN);
    pc.store()
        .set_parent(
            &task_b,
            Some(&task_a),
            &glasslet_todo_core::Place::Bottom,
            NOW + 3 * MIN,
        )
        .unwrap();
    let writes = g.writes();
    let report = pc.mirror(&d, &g, NOW + 3 * MIN);
    assert_eq!(
        g.writes() - writes,
        1,
        "only the subtask's move is tried: {report:?}"
    );
    assert_ne!(report.errors.len(), 0);
    assert_eq!(
        here_outline(&pc, "tasks"),
        ["a", "  b"],
        "this PC's move stays"
    );
    // Google takes it later: the parent's move is sent then.
    g.0.borrow_mut().refuse_place.clear();
    let report = pc.ok(&d, &g, NOW + 4 * MIN);
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(
        g.task(&pc.g(&task_b)).parent.as_deref(),
        Some(pc.g(&task_a).as_str())
    );
    assert_eq!(here_outline(&pc, "tasks"), ["a", "  b"]);
}

/// Google lists named `title` (live ones).
fn google_lists_named(g: &FakeTasks, title: &str) -> Vec<String> {
    g.0.borrow()
        .lists
        .iter()
        .filter(|l| l.title.trim().eq_ignore_ascii_case(title))
        .map(|l| l.id.clone())
        .collect()
}

/// After the PCs met: one Glasslet list "Work" on each, one Google list
/// "Work" holding `want` once each (subtasks under their parent), the
/// folded list in the trash (restorable), and nothing more to do.
fn one_work_list(pcs: [&Pc; 2], drive: &Fake, gtasks: &FakeTasks, want: &[&str], now: i64) {
    let gw = google_lists_named(gtasks, "Work");
    assert_eq!(
        gw.len(),
        1,
        "one Google list: {:?}",
        gtasks
            .0
            .borrow()
            .lists
            .iter()
            .map(|list_entry| (&list_entry.id, &list_entry.title))
            .collect::<Vec<_>>()
    );
    let mut live = gtasks.outline(&gw[0]);
    live.sort();
    let mut work: Vec<String> = want.iter().map(ToString::to_string).collect();
    work.sort();
    assert_eq!(live, work, "each task once in Google");
    for pc in pcs {
        let store = pc.store();
        let work: Vec<&glasslet_todo_core::store::ListEntry> = store
            .lists
            .iter()
            .filter(|e| e.list.name.eq_ignore_ascii_case("work"))
            .collect();
        assert_eq!(work.len(), 1, "one Glasslet list");
        let id = work[0].list.id.clone();
        let p = pc.pairs();
        assert_eq!(p.lists[&id], gw[0]);
        let tls: BTreeSet<&String> = p.lists.values().collect();
        assert_eq!(
            tls.len(),
            p.lists.len(),
            "one Glasslet list per Google list: {:?}",
            p.lists
        );
        assert_eq!(here_outline(pc, &id), gtasks.outline(&gw[0]));
    }
    let (a, b) = (pcs[0].store(), pcs[1].store());
    let ids = |store: &Store| {
        store
            .all_tasks()
            .map(|(_, _, t)| t.id.clone())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(ids(&a), ids(&b));
    still(pcs[0], drive, gtasks, now);
    still(pcs[1], drive, gtasks, now + 2);
}

#[test]
fn two_pcs_with_a_list_of_one_name_end_with_one_google_list() {
    // 기현님 2026-12-07: each PC had its own "Work" (two ids). Google Tasks
    // ends with one "Work"; the Glasslet lists fold into one (the smaller
    // id keeps), tasks moved, never lost. Every order and shape:
    // `drive_first`: the second PC got the first one's list and pairs
    // before its mirror ran; else both mirrored before Drive met (the
    // second took Google's "Work" by name: agy 2차 #3's case).
    for drive_first in [false, true] {
        for second_first in [false, true] {
            for empty in [None, Some(0), Some(1)] {
                let tag = format!(
                    "drive_first {drive_first} second_first {second_first} empty {empty:?}"
                );
                let (d, g) = (Fake::new(), FakeTasks::new());
                let _ = g.user_list("My Tasks");
                let (mut pc1, mut pc2) = (Pc::new(), Pc::new());
                let w1 = pc1.store().list_add("Work", None, NOW).unwrap();
                let w2 = pc2.store().list_add(" work ", None, NOW).unwrap();
                let mut want: Vec<&str> = Vec::new();
                if empty != Some(0) {
                    let one = pc1.add(Some(&w1), "one", None);
                    pc1.store()
                        .create(
                            Some(&w1),
                            NewTask {
                                title: "one-a".into(),
                                parent: Some(one),
                                ..NewTask::default()
                            },
                            NOW,
                        )
                        .unwrap();
                    want.extend(["one", "  one-a"]);
                }
                if empty != Some(1) {
                    pc2.add(Some(&w2), "two", None);
                    want.push("two");
                }
                let (first, second) = if second_first {
                    (&mut pc2, &mut pc1)
                } else {
                    (&mut pc1, &mut pc2)
                };
                if drive_first {
                    first.sync(&d, &g, NOW);
                    second.sync(&d, &g, NOW);
                } else {
                    first.ok(&d, &g, NOW);
                    second.ok(&Fake::new(), &g, NOW);
                }
                let mut joined = Vec::new();
                for i in 1..5 {
                    for pc in [&mut pc1, &mut pc2] {
                        joined.extend(pc.sync(&d, &g, NOW + i * MIN).lists_joined);
                    }
                }
                pc1.drive(&d, NOW + 6 * MIN);
                assert!(
                    !joined.is_empty() || drive_first,
                    "{tag}: the join was told"
                );
                one_work_list([&pc1, &pc2], &d, &g, &want, NOW + 10 * MIN);
                // The folded list is in the trash (restorable), its tasks are not.
                let loser = if w1 < w2 { &w2 } else { &w1 };
                let (s, s2) = (pc1.store(), pc2.store());
                assert!(s.list(loser).is_none() && s2.list(loser).is_none(), "{tag}");
                assert!(
                    [&s, &s2]
                        .iter()
                        .any(|s| s.trash_lists.iter().any(|t| t.id == *loser)),
                    "{tag}: restorable"
                );
                // Only a twin (the same Google item taken on both PCs) goes to the trash.
                let live: BTreeSet<String> =
                    s.all_tasks().map(|(_, _, t)| t.title.clone()).collect();
                assert!(
                    s.trash.iter().all(|t| live.contains(&t.task.title)),
                    "{tag}: a task went to the trash"
                );
            }
        }
    }
}

#[test]
fn a_task_added_offline_to_the_folded_list_joins_the_kept_one() {
    // PC2 adds to its own "Work" while PC1 folds it away: Drive brings the
    // list back (an edit beats a delete); it is folded again, once.
    let (d, g) = (Fake::new(), FakeTasks::new());
    let (mut pc1, mut pc2) = (Pc::new(), Pc::new());
    let w1 = pc1.store().list_add("Work", None, NOW).unwrap();
    pc1.add(Some(&w1), "one", None);
    let w2 = pc2.store().list_add("Work", None, NOW).unwrap();
    pc2.add(Some(&w2), "two", None);
    // Drive met before either mirrored: both PCs hold both lists.
    pc1.drive(&d, NOW);
    pc2.drive(&d, NOW);
    pc1.drive(&d, NOW);
    let loser = if w1 < w2 { w2.clone() } else { w1.clone() };
    // PC1 folds; PC2, offline, adds to the list being folded.
    let r = pc1.sync(&d, &g, NOW + MIN);
    assert_eq!(r.lists_joined.len(), 1, "{r:?}");
    pc2.add(Some(&loser), "offline", None);
    for i in 3..8 {
        pc2.sync(&d, &g, NOW + i * MIN);
        pc1.sync(&d, &g, NOW + i * MIN);
    }
    one_work_list(
        [&pc1, &pc2],
        &d,
        &g,
        &["offline", "one", "two"],
        NOW + 10 * MIN,
    );
}

#[test]
fn an_empty_folded_list_brings_a_phone_item_of_its_google_list_along() {
    // Both PCs made a Google "Work" before either saw the other's (two Google
    // lists). PC2's list is empty here, but its Google list got an item
    // from the phone: it moves to the kept Google list, then the twin goes.
    let (d, g) = (Fake::new(), FakeTasks::new());
    let (mut pc1, mut pc2) = (Pc::new(), Pc::new());
    let w1 = pc1.store().list_add("Work", None, NOW).unwrap();
    pc1.add(Some(&w1), "one", None);
    let w2 = pc2.store().list_add("Work", None, NOW).unwrap();
    pc1.ok(&d, &g, NOW);
    // (PC1's list does not show yet, else PC2 takes it by its name)
    let i =
        g.0.borrow()
            .lists
            .iter()
            .position(|l| l.title == "Work")
            .unwrap();
    let title = std::mem::take(&mut g.0.borrow_mut().lists[i].title);
    pc2.ok(&Fake::new(), &g, NOW);
    g.0.borrow_mut().lists[i].title = title;
    assert_eq!(google_lists_named(&g, "Work").len(), 2);
    let t2 = pc2.pairs().lists[&w2].clone();
    g.user_add(&t2, "phone", None);
    for i in 1..6 {
        pc1.sync(&d, &g, NOW + i * MIN);
        pc2.sync(&d, &g, NOW + i * MIN);
    }
    pc1.drive(&d, NOW + 6 * MIN);
    one_work_list([&pc1, &pc2], &d, &g, &["one", "phone"], NOW + 10 * MIN);
}

/// Both PCs made a Google "Work" before either saw the other's: two
/// Google lists, PC1's `w1` and PC2's `w2` (tasks "one", "two").
fn two_google_works() -> (Fake, FakeTasks, Pc, Pc, String, String) {
    let (d, g) = (Fake::new(), FakeTasks::new());
    let (pc1, pc2) = (Pc::new(), Pc::new());
    let w1 = pc1.store().list_add("Work", None, NOW).unwrap();
    pc1.add(Some(&w1), "one", None);
    let w2 = pc2.store().list_add("Work", None, NOW).unwrap();
    pc2.add(Some(&w2), "two", None);
    pc1.ok(&d, &g, NOW);
    let i =
        g.0.borrow()
            .lists
            .iter()
            .position(|l| l.title == "Work")
            .unwrap();
    let title = std::mem::take(&mut g.0.borrow_mut().lists[i].title);
    pc2.ok(&Fake::new(), &g, NOW);
    g.0.borrow_mut().lists[i].title = title;
    assert_eq!(google_lists_named(&g, "Work").len(), 2);
    (d, g, pc1, pc2, w1, w2)
}

#[test]
fn a_pc_offline_while_the_twin_list_went_does_not_bring_its_pair_back() {
    // agy fold #2: PC1 folds and deletes the twin Google list, then runs
    // again; PC2, offline, added to the folded list. The twin's record
    // stays, so PC2's old pair does not come back and turn the list off.
    let (d, g, mut pc1, mut pc2, w1, w2) = two_google_works();
    let loser = if w1 < w2 { w2.clone() } else { w1.clone() };
    pc2.drive(&d, NOW + MIN);
    for i in 1..4 {
        pc1.sync(&d, &g, NOW + i * MIN);
    }
    assert_eq!(google_lists_named(&g, "Work").len(), 1);
    let pc2_had = pc2.store().list(&loser).is_some();
    if pc2_had {
        pc2.add(Some(&loser), "offline", None);
    }
    for i in 4..9 {
        pc2.sync(&d, &g, NOW + i * MIN);
        pc1.sync(&d, &g, NOW + i * MIN);
    }
    pc1.drive(&d, NOW + 9 * MIN);
    assert!(
        pc1.gs().lists_off.is_empty() && pc2.gs().lists_off.is_empty(),
        "{:?} {:?}",
        pc1.gs().lists_off,
        pc2.gs().lists_off
    );
    let want: Vec<&str> = if pc2_had {
        vec!["offline", "one", "two"]
    } else {
        vec!["one", "two"]
    };
    one_work_list([&pc1, &pc2], &d, &g, &want, NOW + 10 * MIN);
}

#[test]
fn a_task_deleted_in_the_folded_list_leaves_the_twin_list_too() {
    // agy fold #3: PC2 deletes "two" before the lists meet; its item goes
    // from the twin Google list, which then goes.
    let (d, g, mut pc1, mut pc2, _w1, _w2) = two_google_works();
    let two = pc2
        .store()
        .all_tasks()
        .find(|(_, _, t)| t.title == "two")
        .map(|(_, _, t)| t.id.clone())
        .unwrap();
    pc2.store().delete(&two, NOW).unwrap();
    for i in 1..6 {
        pc1.sync(&d, &g, NOW + i * MIN);
        pc2.sync(&d, &g, NOW + i * MIN);
    }
    pc1.drive(&d, NOW + 6 * MIN);
    one_work_list([&pc1, &pc2], &d, &g, &["one"], NOW + 10 * MIN);
}

#[test]
fn google_s_default_list_stays_when_it_is_the_folded_list_s() {
    // agy fold #5: Google never deletes its default list, so a fold keeps
    // it and the keeper's other Google list is the twin.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let mine = g.user_list("My Tasks");
    g.user_add(&mine, "x", None);
    pc.add(None, "a", None);
    pc.ok(&d, &g, NOW);
    let s = pc.store();
    let made = s
        .lists
        .iter()
        .find(|e| e.list.name == "My Tasks")
        .map(|e| e.list.id.clone())
        .unwrap();
    let halil = pc.tl();
    assert_ne!(halil, mine);
    let name = s.list("tasks").unwrap().name.clone();
    pc.store().list_rename(&made, &name, NOW + MIN).unwrap();
    let r = pc.ok(&d, &g, NOW + MIN);
    assert_eq!(r.lists_joined.len(), 1, "{r:?}");
    for i in 2..5 {
        pc.ok(&d, &g, NOW + i * MIN);
    }
    assert_eq!(pc.tl(), mine, "the default list stays");
    assert!(
        g.0.borrow().lists.iter().all(|l| l.id != halil),
        "the other went"
    );
    assert_eq!(live_titles(&g, &mine), ["a", "x"]);
    assert_eq!(pc.open_titles(), ["a".to_string(), "x".to_string()].into());
    still(&pc, &d, &g, NOW + 10 * MIN);
}

#[test]
fn a_run_cut_after_a_parent_s_move_to_another_list_keeps_it() {
    // agy 2차 #2: the parent's move is saved before its subtasks are asked for.
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    let task_p = pc.add(None, "p", None);
    let c = pc
        .store()
        .create(
            None,
            NewTask {
                title: "c".into(),
                parent: Some(task_p.clone()),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap();
    let w = pc.store().list_add("work", None, NOW).unwrap();
    pc.ok(&d, &g, NOW);
    let (tl, tw) = (pc.tl(), pc.pairs().lists[&w].clone());
    still(&pc, &d, &g, NOW + MIN);
    pc.store().move_to(&task_p, &w, NOW + 2 * MIN).unwrap();
    // tasklists, two listings, the move: the stop comes at the subtask's check.
    let report = pc.mirror_o(
        &d,
        &g,
        &Opts {
            max_requests: 4,
            ..Pc::opts(NOW + 2 * MIN)
        },
    );
    assert!(report.pace != Pace::Done, "{report:?}");
    assert_eq!(g.list_of(&pc.g(&task_p)), tw);
    assert_eq!(pc.pairs().tasks[&task_p].l, tw, "the move is kept");
    let report = pc.ok(&d, &g, NOW + 3 * MIN);
    assert!(report.errors.is_empty(), "{report:?}");
    assert_eq!(pc.pairs().tasks[&c].l, tw);
    assert_eq!(g.live(&tl).len(), 0);
    no_twins(&g, &tw);
    assert_eq!(here_outline(&pc, &w), ["p", "  c"]);
    assert_eq!(g.outline(&tw), here_outline(&pc, &w));
    pc.ok(&d, &g, NOW + DAY_MS + 4 * MIN);
    assert_eq!(here_outline(&pc, &w), ["p", "  c"]);
    still(&pc, &d, &g, NOW + DAY_MS + 5 * MIN);
}

/// Task B (first contact): the first run backs up the data folder before it
/// writes anything; a sign-in as another account starts the mirror over
/// instead of using the old account's ids (agy 2차 #5b).
#[test]
fn first_run_backs_up_and_another_account_starts_over() {
    let (d, g, pc) = (Fake::new(), FakeTasks::new(), Pc::new());
    pc.add(None, "Buy milk", None);
    let bk = pc.base.join("backup");
    let o = |acct: &str, now: i64| Opts {
        account: acct.into(),
        backup_root: Some(bk.clone()),
        ..Pc::opts(now)
    };
    let r = pc.mirror_o(&d, &g, &o("a@example.com", NOW));
    assert!(r.ok(), "{r:?}");
    let first = crate::backup::list(&bk);
    assert!(
        first.iter().any(|f| f.to_string_lossy().contains("lists")),
        "the lists were backed up: {first:?}"
    );
    let gs = pc.gs();
    assert!(gs.backed_up && gs.account == "a@example.com");
    // Same account again: no new backup, no note.
    let r = pc.mirror_o(&d, &g, &o("a@example.com", NOW + MIN));
    assert!(r.ok() && r.notes.is_empty(), "{r:?}");
    // Another account: its own Google Tasks; the old ids are not used there.
    let (d2, g2) = (Fake::new(), FakeTasks::new());
    let r = pc.mirror_o(&d2, &g2, &o("b@example.com", NOW + 2 * MIN));
    assert!(r.ok(), "{r:?}");
    assert!(r.notes.iter().any(|n| n.contains("b@example.com")), "{r:?}");
    let tl2 = pc.tl();
    assert_eq!(live_titles(&g2, &tl2), vec!["Buy milk".to_string()]);
    assert!(pc.gs().lists_off.is_empty(), "{:?}", pc.gs().lists_off);
    assert_eq!(pc.gs().account, "b@example.com");
    assert!(
        crate::backup::list(&bk)
            .iter()
            .any(|f| f.to_string_lossy().contains(super::pairs::FILE)),
        "the old pairs were kept"
    );
}

/// Google refused Tasks: the mirror is off and the scope is forgotten, so
/// turning it on again asks Google (agy 2차 #6a), not a loop of refusals.
#[test]
fn refused_scope_is_forgotten_when_the_mirror_turns_off() {
    let base =
        std::env::temp_dir().join(format!("glasslet-gtasks-off-{}", glasslet_shell::id::new()));
    let p = glasslet_drive::Paths::under(base.clone());
    let mut c = glasslet_drive::Config::load(&p).with_drive(
        "a@b",
        &[
            "https://www.googleapis.com/auth/drive.appdata",
            super::SCOPE,
        ],
    );
    c.todo_sync.gtasks = true;
    c.save(&p).unwrap();
    service::set_off_for(&p, None, "refused").unwrap();
    let s = service::status(&p);
    assert!(!s.on && !s.scope && s.off_note == "refused", "{s:?}");
    assert!(!service::has_scope(&p));
    let _ = std::fs::remove_dir_all(base);
}

/// One account's run on `pc` (`None`: the Drive account's), as the real
/// run does it: the others' lists known from their pairs files.
fn run_as(pc: &Pc, drive: &Fake, gtasks: &FakeTasks, acct: Option<&str>, now: i64) -> Report {
    let tick = Cell::new(0i64);
    let mut clock = || tick.get();
    let mut sleep = |ms: i64| tick.set(tick.get() + ms);
    let mut env = Env {
        clock: &mut clock,
        sleep: &mut sleep,
    };
    let dir = match acct {
        None => pc.dir.clone(),
        Some(id) => pc.dir.join("gtasks").join(id),
    };
    let o = Opts {
        account: acct.map_or("a@example.com".to_string(), |id| {
            format!("{id}@example.com")
        }),
        secondary: acct.is_some(),
        others: service::owned_elsewhere(&pc.roots, acct, "", now).unwrap(),
        ..Pc::opts(now)
    };
    let r = service::run_with_for(
        &pc.roots,
        &dir,
        acct,
        &mut gtasks.clone(),
        Some(&mut drive.clone()),
        &o,
        &mut env,
    );
    assert!(r.ok(), "{acct:?}: {r:?}");
    r
}

fn lists_named(pc: &Pc, name: &str) -> Vec<String> {
    pc.store()
        .lists
        .iter()
        .filter(|e| e.list.name == name)
        .map(|e| e.list.id.clone())
        .collect()
}

/// Two Google accounts (GOOGLE-ACCOUNTS-DESIGN §6): each Glasslet list is
/// one account's; a "Work" in each stays two lists; the Drive account
/// never makes a Google list for the other's; a task added here goes to
/// its list's account; a PC without the other account signed in carries
/// its pairs and leaves its lists alone.
#[test]
fn a_second_account_keeps_its_own_lists() {
    let d = Fake::new();
    let a = FakeTasks::new();
    let b = FakeTasks::new().numbered_from(500_000);
    let mut pc = Pc::new();
    let a_def = a.user_list("My Tasks");
    let a_work = a.user_list("Work");
    a.user_add(&a_work, "a-task", None);
    let b_work = b.user_list("Work");
    b.user_add(&b_work, "b-task", None);
    let b_home = b.user_list("Home");
    run_as(&pc, &d, &a, None, NOW);
    run_as(&pc, &d, &b, Some("gb"), NOW);
    assert_eq!(lists_named(&pc, "Work").len(), 2, "one Work per account");
    assert_eq!(lists_named(&pc, "Home").len(), 1);
    let pb = service::load_for(&pc.roots, Some("gb"), NOW).unwrap();
    let pa = pc.pairs();
    assert_eq!(
        pb.lists.values().cloned().collect::<BTreeSet<_>>(),
        BTreeSet::from([b_work.clone(), b_home.clone()])
    );
    assert!(
        pa.lists.values().all(|tl| *tl == a_def || *tl == a_work),
        "{pa:?}"
    );
    assert!(
        !pb.lists.contains_key("tasks"),
        "the other account's first list is not the default list"
    );
    // Both again: nothing more, and A got no "Home".
    run_as(&pc, &d, &a, None, NOW + MIN);
    run_as(&pc, &d, &b, Some("gb"), NOW + MIN);
    assert!(
        a.list_named("Home").is_none(),
        "the Drive account never mirrors the other's list"
    );
    assert_eq!(
        lists_named(&pc, "Work").len(),
        2,
        "never folded across accounts"
    );
    // A task added here in B's "Home" goes to B only.
    let home = lists_named(&pc, "Home")[0].clone();
    pc.add(Some(&home), "home-task", None);
    run_as(&pc, &d, &a, None, NOW + 2 * MIN);
    run_as(&pc, &d, &b, Some("gb"), NOW + 2 * MIN);
    assert_eq!(live_titles(&b, &b_home), vec!["home-task".to_string()]);
    assert!(
        live_titles(&a, &a_work).iter().all(|t| t != "home-task")
            && live_titles(&a, &a_def).iter().all(|t| t != "home-task")
    );
    // Another PC with only the Drive account: Drive brings the lists and
    // B's pairs; its run leaves them alone.
    pc.drive(&d, NOW + 3 * MIN);
    let mut pc2 = Pc::new();
    pc2.drive(&d, NOW + 3 * MIN);
    service::carry(&pc2.roots, &mut d.clone(), "", NOW + 3 * MIN).unwrap();
    assert_eq!(
        service::load_for(&pc2.roots, Some("gb"), NOW)
            .unwrap()
            .lists,
        pb.lists,
        "B's pairs came along"
    );
    let w = a.writes();
    run_as(&pc2, &d, &a, None, NOW + 4 * MIN);
    assert_eq!(
        a.writes(),
        w,
        "the Drive account's run on the second PC sent nothing for B's lists"
    );
    assert!(a.list_named("Home").is_none());
}

/// The Drive account moves: the pairs files and mirror state follow
/// their accounts, so neither account starts over (agy design #4).
#[test]
fn moving_the_drive_account_moves_the_pairs() {
    let base = std::env::temp_dir().join(format!(
        "glasslet-gtasks-move-{}",
        glasslet_shell::id::new()
    ));
    let p = glasslet_drive::Paths::under(base.clone());
    let roots = crate::service::roots(&p).unwrap();
    std::fs::create_dir_all(&roots.todo).unwrap();
    let mut pa = Pairs::default();
    pa.lists.insert("la".into(), "GA".into());
    let mut pb = Pairs::default();
    pb.lists.insert("lb".into(), "GB".into());
    service::write_for(&roots, None, &pa).unwrap();
    service::write_for(&roots, Some("gb"), &pb).unwrap();
    let st = crate::service::state_dir(&p);
    std::fs::create_dir_all(st.join("gtasks/gb")).unwrap();
    GState {
        account: "a@x".into(),
        ..GState::default()
    }
    .save(&st)
    .unwrap();
    GState {
        account: "b@y".into(),
        ..GState::default()
    }
    .save(&st.join("gtasks/gb"))
    .unwrap();
    // No owner file yet (an older version): the main mirror's account says.
    let ga = glasslet_drive::account::id_of("a@x");
    // A signed out, then B signed in: A's pairs are not moved (they would hide
    // A's lists from B for good).
    std::fs::create_dir_all(&p.config_root).unwrap();
    service::follow_drive(&p, "gz").unwrap();
    assert!(!service::file_for(&roots, Some(ga.as_str())).exists());
    std::fs::remove_file(p.state_root.join("todo/gtasks/drive-owner")).unwrap();
    // A still here with its mirror on: its pairs follow it.
    glasslet_drive::Config::update(&p, |c| {
        c.accounts.push(glasslet_drive::account::Account {
            id: ga.clone(),
            email: "a@x".into(),
            keys: vec![],
            tasks: true,
        });
    })
    .unwrap();
    service::follow_drive(&p, "gb").unwrap();
    assert_eq!(
        service::load_for(&roots, None, NOW).unwrap().lists["lb"],
        "GB"
    );
    assert_eq!(
        service::load_for(&roots, Some(ga.as_str()), NOW)
            .unwrap()
            .lists["la"],
        "GA"
    );
    assert!(!service::file_for(&roots, Some("gb")).exists());
    assert_eq!(GState::load(&st).account, "b@y");
    assert_eq!(GState::load(&st.join("gtasks").join(&ga)).account, "a@x");
    // A sync program's copy of another account's file is not the Drive account's.
    std::fs::write(
        roots.todo.join(format!("gtasks@{ga}.sync-conflict-1.json")),
        pb.to_text(),
    )
    .unwrap();
    assert!(
        !service::load_for(&roots, None, NOW)
            .unwrap()
            .lists
            .contains_key("la")
    );
    assert!(
        service::load_for(&roots, Some(ga.as_str()), NOW)
            .unwrap()
            .lists
            .contains_key("lb"),
        "merged into its own file"
    );
    let _ = std::fs::remove_dir_all(base);
}

/// A rename refused halfway: the run stops, the owner stays the old
/// account, and the next run finishes the move (agy implementation audit #3).
#[test]
fn a_drive_move_that_fails_stops_and_finishes_later() {
    let base = std::env::temp_dir().join(format!(
        "glasslet-gtasks-move-fail-{}",
        glasslet_shell::id::new()
    ));
    let p = glasslet_drive::Paths::under(base.clone());
    let roots = crate::service::roots(&p).unwrap();
    std::fs::create_dir_all(&roots.todo).unwrap();
    let mut pa = Pairs::default();
    pa.lists.insert("la".into(), "GA".into());
    let mut pb = Pairs::default();
    pb.lists.insert("lb".into(), "GB".into());
    service::write_for(&roots, None, &pa).unwrap();
    service::write_for(&roots, Some("gb"), &pb).unwrap();
    let ga = glasslet_drive::account::id_of("a@x");
    let st = crate::service::state_dir(&p);
    GState {
        account: "a@x".into(),
        ..GState::default()
    }
    .save(&st)
    .unwrap();
    std::fs::create_dir_all(&p.config_root).unwrap();
    glasslet_drive::Config::update(&p, |c| {
        c.accounts.push(glasslet_drive::account::Account {
            id: ga.clone(),
            email: "a@x".into(),
            keys: vec![],
            tasks: true,
        });
    })
    .unwrap();
    // A folder where A's pairs file must go: the last rename is refused.
    let blocker = service::file_for(&roots, Some(ga.as_str()));
    std::fs::create_dir_all(blocker.join("x")).unwrap();
    assert!(service::follow_drive(&p, "gb").is_err());
    let owner = p.state_root.join("todo/gtasks/drive-owner");
    assert!(
        !owner.exists(),
        "the owner is not B while the move is half done"
    );
    assert!(
        !service::file_for(&roots, Some("gb")).exists(),
        "B's pairs are already the main file"
    );
    // The next run (the folder gone) finishes it.
    std::fs::remove_dir_all(&blocker).unwrap();
    service::follow_drive(&p, "gb").unwrap();
    assert_eq!(std::fs::read_to_string(&owner).unwrap().trim(), "gb");
    assert_eq!(
        service::load_for(&roots, None, NOW).unwrap().lists["lb"],
        "GB"
    );
    assert_eq!(
        service::load_for(&roots, Some(ga.as_str()), NOW)
            .unwrap()
            .lists["la"],
        "GA"
    );
    assert_eq!(GState::load(&st.join("gtasks").join(&ga)).account, "a@x");
    assert!(!p.state_root.join("todo/gtasks/drive-moving").exists());
    // Once more: nothing moves back.
    service::follow_drive(&p, "gb").unwrap();
    assert_eq!(
        service::load_for(&roots, None, NOW).unwrap().lists["lb"],
        "GB"
    );
    let _ = std::fs::remove_dir_all(base);
}
