//! Store-level tests (TODO-DESIGN §18). Every test works in its own
//! scratch folder; nothing touches the real data, state or reminders.

use std::collections::BTreeSet;
use std::fs;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use glasslet_cal_core::Date;
use glasslet_cal_core::rule::Rule;
use glasslet_shell::reminders::{self as rem, Ack, Item};

use crate::model::{DoneFile, Link, List, Remind, Repeat, RepeatFrom};
use crate::ops::{Change, Expect, NewTask, Place};
use crate::store::{
    At, Conflict, ConflictKind, DAY_MS, DEFAULT_LIST, Roots, Store, WriteError, read_purged,
};
use crate::sync::{Apply, LocalDocs};
use crate::time::{Due, Zone};
use crate::views::{Group, Row, View};

const T0: &str = "2026-12-03";
/// Long enough before T0 for a finished task to move to `.done.json`.
const OLD: &str = "2026-11-01";

pub struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A store (Seoul time) on a scratch folder that goes with the last one.
pub struct Bed {
    store: Store,
    dir: Arc<Tmp>,
}
impl Deref for Bed {
    type Target = Store;
    fn deref(&self) -> &Store {
        &self.store
    }
}
impl DerefMut for Bed {
    fn deref_mut(&mut self) -> &mut Store {
        &mut self.store
    }
}
impl Bed {
    pub fn new() -> Bed {
        let name = format!("glasslet-todo-test-{}", glasslet_shell::id::new());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Bed::on(Arc::new(Tmp(dir)))
    }
    fn on(dir: Arc<Tmp>) -> Bed {
        let mut store = Store::load(Roots::under(&dir.0));
        store.zone = seoul();
        Bed { store, dir }
    }
    /// The same folder opened by another process.
    pub fn again(&self) -> Bed {
        Bed::on(self.dir.clone())
    }
    /// The same, with the `.done.json` files read too.
    pub fn again_all(&self) -> Bed {
        let mut b = self.again();
        b.load_done();
        b
    }
    pub fn add(&mut self, new: NewTask) -> String {
        self.create(None, new, t(9)).unwrap()
    }
    /// A task finished on `OLD`; the next write moves it to `.done.json`.
    fn add_old(&mut self, title: &str) -> String {
        let id = self.create(None, task(title), at(OLD, 9, 0)).unwrap();
        self.finish(&id, at(OLD, 10, 0));
        id
    }
    pub fn new_list(&mut self, name: &str) -> String {
        self.list_add(name, None, t(9)).unwrap()
    }
    /// Finishes a task that is there and open.
    pub fn finish(&mut self, id: &str, now: i64) {
        assert!(self.done(id, Expect::Any, now).unwrap());
    }
    pub fn titles(&self, rows: &[Row]) -> String {
        let title = |r: &Row| self.task_of(*r).unwrap().title.clone();
        rows.iter().map(title).collect::<Vec<_>>().join(" ")
    }
    fn title(&self, id: &str) -> &str {
        &self.get(id).unwrap().title
    }
    fn due_of(&self, id: &str) -> String {
        self.get(id).unwrap().due.unwrap().text()
    }
    /// The history rows of a list whose `.done.json` is read.
    fn history(&self, list: &str) -> usize {
        let done = self.lists[self.list_index(list).unwrap()].done.as_ref();
        done.unwrap().data.history.len()
    }
    fn count(&self, id: &str) -> usize {
        self.all_tasks().filter(|(_, _, t)| t.id == id).count()
    }
    fn list_text(&self, list: &str) -> String {
        fs::read_to_string(self.roots().list_file(list)).unwrap()
    }
    /// Changes a list file by hand, as a crash or another program leaves it.
    pub fn change_file(&self, list: &str, f: impl FnOnce(&mut List)) {
        let mut l = List::parse(&self.list_text(list)).unwrap();
        f(&mut l);
        fs::write(self.roots().list_file(list), l.to_text()).unwrap();
    }
    /// The list file as a newer Glasslet writes it.
    fn make_newer(&self, list: &str) -> String {
        let text = self.list_text(list).replacen("\"v\": 1", "\"v\": 2", 1);
        fs::write(self.roots().list_file(list), &text).unwrap();
        text
    }
    fn done_file(&self) -> DoneFile {
        let text = fs::read_to_string(self.roots().done_file(DEFAULT_LIST)).unwrap();
        DoneFile::parse(&text).unwrap()
    }
    fn put(&self, name: &str, text: &str) -> PathBuf {
        let file = self.roots().lists().join(name);
        fs::write(&file, text).unwrap();
        file
    }
    fn reminders(&self) -> Vec<Item> {
        rem::read(&self.roots().reminders, "todo").unwrap_or_default()
    }
    /// Clock runs on this PC as "pc1".
    fn install_clock(&self) {
        let clock = self.roots().state.parent().unwrap().join("clock");
        fs::create_dir_all(&clock).unwrap();
        fs::write(clock.join("device-id"), "pc1").unwrap();
    }
    fn save_acks(&self, pc: &str, keys: &[&str]) {
        let done = |key: &&str| Ack {
            key: key.to_string(),
            state: "done".into(),
            when: 1,
            until: None,
        };
        let acks: Vec<Ack> = keys.iter().map(done).collect();
        rem::save_acks(&self.roots().reminders, pc, &acks).unwrap();
    }
}

fn d(s: &str) -> Date {
    Date::parse(s).unwrap()
}
fn due(s: &str) -> Due {
    Due::parse(s).unwrap()
}
fn seoul() -> Zone {
    Zone::named("Asia/Seoul").unwrap()
}
/// Local Seoul time in ms.
fn at(day: &str, h: u8, m: u8) -> i64 {
    seoul().wall_ms(d(day), h, m)
}
/// That hour of T0.
pub fn t(h: u8) -> i64 {
    at(T0, h, 0)
}
pub fn task(title: &str) -> NewTask {
    NewTask {
        title: title.into(),
        ..NewTask::default()
    }
}
pub fn dued(title: &str, when: &str) -> NewTask {
    NewTask {
        due: Some(due(when)),
        ..task(title)
    }
}
fn reminded(title: &str, when: &str, remind: &str) -> NewTask {
    NewTask {
        remind: Remind::parse(remind),
        ..dued(title, when)
    }
}
fn repeated(new: NewTask, rule: &str, from: RepeatFrom) -> NewTask {
    NewTask {
        repeat: Some(Repeat::new(&Rule::parse(rule).unwrap(), from, None)),
        ..new
    }
}
fn daily(title: &str) -> NewTask {
    repeated(dued(title, T0), "FREQ=DAILY", RepeatFrom::Due)
}
fn linked(title: &str, app: &str, id: &str) -> NewTask {
    NewTask {
        links: vec![Link::new(app, id)],
        ..task(title)
    }
}
fn retitled(title: &str) -> Change {
    Change {
        title: Some(title.into()),
        ..Change::default()
    }
}
fn ack_key(item: &Item) -> String {
    rem::ack_key("todo", &item.id, &item.at)
}
/// Every file under `dir` and when it was written.
fn mtimes(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(mtimes(&p));
        } else {
            out.push((p.clone(), glasslet_shell::paths::mtime(&p)));
        }
    }
    out.sort();
    out
}

#[test]
fn first_write_makes_the_default_list_and_reads_never_write() {
    let mut b = Bed::new();
    assert!(b.lists.is_empty());
    assert!(!b.roots().todo.exists(), "a read made the data folder");
    let id = b.add(task("우유"));
    assert_eq!(b.lists[0].list.id, DEFAULT_LIST);
    assert_eq!(b.lists[0].list.name, "할일");
    // Reading again changes no file; nor does an op that changes nothing.
    let before = mtimes(&b.dir.0);
    let mut b = b.again_all();
    let _ = b.view(View::All, t(9), 0);
    let _ = b.search("우", t(9));
    let _ = b.due_between(d(T0), d(T0));
    assert!(!b.done(&id, Expect::Due(Some(due(T0))), t(10)).unwrap());
    assert_eq!(mtimes(&b.dir.0), before);
    assert_eq!(b.title(&id), "우유");
    let e = b.list_remove(DEFAULT_LIST, t(9));
    assert!(matches!(e, Err(WriteError::Usage(_))));
}

#[test]
fn done_and_undone_check_the_expected_due() {
    let mut s = Bed::new();
    let when = "2026-12-03T14:00";
    let a = s.add(dued("보고", when));
    let b = s.add(task("집중"));
    let expect = |x: Option<&str>| Expect::Due(x.map(due));
    for (id, want, goes) in [
        (&a, Some("2026-12-03T15:00"), false), // another occurrence
        (&a, None, false),
        (&a, Some(when), true),
        (&a, Some(when), false), // twice
        (&b, Some(when), false),
        (&b, None, true),
    ] {
        assert_eq!(s.done(id, expect(want), t(10)).unwrap(), goes, "{want:?}");
    }
    assert!(!s.undone(&a, expect(Some(T0)), t(11)).unwrap());
    assert!(s.undone(&a, expect(Some(when)), t(11)).unwrap());
    let a = s.again().get(&a).cloned().unwrap();
    assert!(!a.done && a.undone_ms().unwrap() > a.done_ms().unwrap());
}

#[test]
fn repeat_records_history_and_undone_of_a_history_row_goes_back() {
    let mut b = Bed::new();
    let (first, next) = (T0, "2026-12-04");
    let id = b.add(daily("보고"));
    let occurrence = Expect::Due(Some(due(first)));
    assert!(b.done(&id, occurrence, t(15)).unwrap());
    let mut b = b.again();
    assert_eq!(b.due_of(&id), next);
    assert!(!b.get(&id).unwrap().done);
    assert_eq!(b.done_file().history[0].id, format!("{id}@{first}"));
    // Clock's "done" for the old occurrence again: nothing.
    assert!(!b.done(&id, occurrence, t(16)).unwrap());
    b.load_done();
    let g = b.view(View::Done, t(16), 0);
    assert!(matches!(g[0].rows[0].at, At::History(_)));
    // Undone without an expectation: the latest occurrence opens again.
    assert!(b.undone(&id, Expect::Any, t(16)).unwrap());
    let b = b.again();
    assert_eq!(b.due_of(&id), first);
    assert_eq!(b.done_file().history.len(), 0);
}

#[test]
fn views_at_their_edges() {
    let mut b = Bed::new();
    for (title, when) in [
        ("아침", "2026-12-03T09:00"),
        ("저녁", "2026-12-03T18:00"),
        ("오늘", T0),
        ("어제", "2026-12-02"),
        ("내일", "2026-12-04"),
        ("자정", "2026-12-04T00:00"),
        ("일요일", "2026-12-06"),
        ("내년", "2027-01-15"),
    ] {
        b.add(dued(title, when));
    }
    let star = b.add(dued("별", T0));
    b.set_star(&star, true, t(9)).unwrap();
    b.add(task("마감 없음"));
    // Each group: its head and its titles.
    let shown = |view, now, week| {
        let of = |g: &Group| format!("{:?}: {}", g.head, b.titles(&g.rows));
        let groups = b.view(view, now, week);
        groups.iter().map(of).collect::<Vec<_>>()
    };
    let now = t(13);
    // Star first, timed by time, then hand order.
    let want = ["Overdue: 아침 어제", "Today: 별 저녁 오늘"];
    assert_eq!(shown(View::Today, now, 0), want);
    assert_eq!(shown(View::Overdue, now, 0), ["Overdue: 어제 아침"]);
    assert_eq!(b.counts(now), (5, 2));
    // 12/3 is a Thursday; for a week from Sunday its Sunday is the next week.
    for (week, sunday) in [(0, "ThisWeek"), (6, "NextWeek")] {
        let g = shown(View::Upcoming, now, week);
        assert_eq!(g[0], "Tomorrow: 자정 내일");
        assert_eq!(g[1], format!("{sunday}: 일요일"));
        assert_eq!(g[2], "Month(2027, 1): 내년");
    }
    // 00:00 is due right then, and late a minute after.
    for (minute, group) in [(0, 1), (1, 0)] {
        let g = shown(View::Today, at("2026-12-04", 0, minute), 0);
        assert!(g[group].contains("자정"), "{g:?}");
    }
}

#[test]
fn a_move_cut_short_shows_one_and_is_tidied() {
    let mut b = Bed::new();
    let old = b.add_old("끝남");
    let id = b.add(task("옮길 것"));
    let w = b.new_list("업무");
    // The receiver was written, the sender not (crash between): an open task,
    // and a finished one from .done.json (agy review).
    let mut moved = [b.get(&id).unwrap().clone(), b.done_file().items.remove(0)];
    for t in &mut moved {
        t.updated = "2026-12-03T09:05:00+09:00".into();
        t.title = "옮긴 것".into();
    }
    b.change_file(&w, |l| l.items.extend(moved));
    let before = mtimes(&b.roots().todo);
    let mut b = b.again_all();
    for id in [&id, &old] {
        assert_eq!(b.count(id), 1);
        assert_eq!(b.title(id), "옮긴 것");
        assert_eq!(b.list_of(id).unwrap().id, w);
    }
    assert_eq!(mtimes(&b.roots().todo), before, "the read tidied");
    // The next write tidies the old copy away.
    b.add(task("x"));
    assert!(!b.list_text(DEFAULT_LIST).contains(&id));
}

#[test]
fn old_finished_tasks_go_to_done_json_first() {
    let mut b = Bed::new();
    let id = b.add_old("끝난 일");
    assert!(!b.roots().done_file(DEFAULT_LIST).exists());
    // More than a week later, the next write moves it.
    b.add(task("새 일"));
    assert!(!b.list_text(DEFAULT_LIST).contains(&id));
    let copy = b.done_file().items[0].clone();
    assert_eq!(copy.id, id);
    // A crash after the done file and before the list file: one visible, the finished one.
    b.change_file(DEFAULT_LIST, |l| l.items.push(copy));
    let s = b.again_all();
    assert_eq!(s.count(&id), 1);
    assert!(matches!(s.find(&id), Some((_, At::Done(_)))));
    // A list copy brought back later than it was finished wins (undone cut short).
    b.change_file(DEFAULT_LIST, |l| {
        let c = l.items.iter_mut().find(|t| t.id == id).unwrap();
        c.done = false;
        c.undone_at = Some("2026-11-20T10:00:00+09:00".into());
    });
    let s = b.again_all();
    assert!(matches!(s.find(&id), Some((_, At::Open(_)))));
    assert!(!s.get(&id).unwrap().done);
}

#[test]
fn conflict_copies_are_reported_and_done_copies_merged() {
    let mut b = Bed::new();
    let id = b.add_old("a");
    b.add(task("b"));
    let text = b.list_text(DEFAULT_LIST);
    let extra = r#"{"v":1,"items":[{"id":"OTHER","title":"다른 PC에서 끝냄","done":true,"done_at":"2026-11-02T09:00:00+09:00"}],"history":[{"id":"R@2026-11-02","title":"t","done_at":"x"}]}"#;
    b.put("tasks.sync-conflict-20261203-101010-ABCDEFG.json", &text);
    b.put("tasks-OFFICE-PC.json", &text);
    b.put("tasks (conflict 2026-12-03).json", &text);
    let done = "tasks.done.sync-conflict-20261203-101010-ABCDEFG.json";
    b.put(done, extra);
    b.put("broken.json", "{not json");
    // Another list's done file is no copy of one whose id starts the same.
    let orphan = b.put("tasks2.done.json", extra);
    let mut b = b.again();
    let of = |kind| b.conflicts.iter().filter(|c| c.kind == kind).count();
    assert_eq!((of(ConflictKind::List), of(ConflictKind::Done)), (3, 2));
    let own = |c: &Conflict| (c.list.as_deref() == Some(DEFAULT_LIST)) == (c.file != orphan);
    assert!(b.conflicts.iter().all(own), "{:?}", b.conflicts);
    assert_eq!(b.problems.len(), 1);
    fs::remove_file(orphan).unwrap();
    // The next write: the done copy is merged (the copy kept aside), the
    // broken file becomes .bad, list copies stay until the user chooses.
    b.add(task("c"));
    let merged = b.done_file();
    assert_eq!(merged.history.len(), 1);
    assert!(
        merged
            .items
            .iter()
            .map(|t| t.id.as_str())
            .eq([&id, "OTHER"])
    );
    assert!(b.roots().trash().join("conflicts").join(done).exists());
    assert!(b.roots().lists().join("broken.json.bad").exists());
    let b = b.again();
    assert_eq!((b.conflicts.len(), b.problems.len()), (3, 0));
}

#[test]
fn trash_keeps_30_days() {
    let mut s = Bed::new();
    let a = s.add(task("지울 것"));
    let b = s.add(task("또"));
    s.delete(&a, t(10)).unwrap();
    assert!(s.get(&a).is_none());
    s.restore(&a[..10], t(11)).unwrap();
    assert!(s.get(&a).is_some() && s.trash.is_empty());
    s.delete(&a, t(12)).unwrap();
    // Purge by what both ids start with, one live: ambiguous (agy review).
    let same = a.chars().zip(b.chars()).take_while(|(x, y)| x == y);
    let e = s.purge_id(&a[..same.count()], t(12));
    assert!(matches!(e, Err(WriteError::Ambiguous(_))));
    s.delete(&b, at("2026-12-20", 9, 0)).unwrap();
    // 31 days later: the first goes, the second stays.
    let later = at("2027-01-03", 13, 0);
    s.create(None, task("x"), later).unwrap();
    let ids: Vec<String> = s.again().trash.iter().map(|t| t.task.id.clone()).collect();
    assert_eq!(ids, [b]);
}

#[test]
fn a_change_outside_in_the_lock() {
    let mut first = Bed::new();
    let x = first.add(task("x"));
    let y = first.add(task("y"));
    let mut second = first.again();
    assert!(!first.changed_outside());
    second.edit(&x, &retitled("x2"), t(10)).unwrap();
    assert!(first.changed_outside());
    // The first store still has the old x: its edit of x is refused…
    let e = first.edit(&x, &retitled("x3"), t(11));
    assert_eq!(e, Err(WriteError::Changed(x.clone())));
    // …and after another change of x, its edit of y keeps that change.
    second.set_star(&x, true, t(12)).unwrap();
    first.edit(&y, &retitled("y2"), t(13)).unwrap();
    let b = first.again();
    assert_eq!((b.title(&x), b.title(&y)), ("x2", "y2"));
    assert!(b.get(&x).unwrap().star);
    // Also a change of the same length with the old mtime put back (agy review).
    let path = first.roots().list_file(DEFAULT_LIST);
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let text = first.list_text(DEFAULT_LIST).replace("\"x2\"", "\"x9\"");
    fs::write(&path, text).unwrap();
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(mtime).unwrap();
    first.edit(&y, &retitled("y3"), t(14)).unwrap();
    let b = first.again();
    assert_eq!((b.title(&x), b.title(&y)), ("x9", "y3"));
}

#[test]
fn processes_adding_to_one_list_at_once_lose_nothing() {
    let mut b = Bed::new();
    b.add(task("first"));
    std::thread::scope(|scope| {
        for n in 0..4 {
            // Each store goes stale: every write reads again in the lock.
            let mut other = b.again();
            scope.spawn(move || {
                for i in 0..6 {
                    other.add(task(&format!("t{n}-{i}")));
                }
            });
        }
    });
    assert_eq!(b.again().lists[0].list.items.len(), 25);
}

#[test]
fn reminders_follow_the_contract() {
    let mut b = Bed::new();
    let id = b.add(reminded("회의 준비", "2026-12-03T15:00", "-10m"));
    let f = b.reminders().remove(0);
    assert_eq!(f.id, format!("{id}@2026-12-03T15:00#-10m"));
    assert_eq!(f.at, "2026-12-03T14:50:00+09:00");
    let open = f.open.as_ref().unwrap();
    assert_eq!(open.id, format!("{id}@2026-12-03T15:00"));
    assert_eq!((open.app.as_str(), &f.rrule), ("todo", &None));
    assert_eq!(f.actions, ["done", "open"]);
    // Unchanged: not written.
    assert!(!crate::reminders::sync_in(b.roots(), t(10), seoul()).unwrap());
    // It rang: the past item stays after other writes, with the same key.
    b.create(None, task("다른 일"), at(T0, 14, 55)).unwrap();
    let past = b.reminders();
    assert_eq!((past.len(), ack_key(&past[0])), (1, ack_key(&f)));
    // 24 hours later it goes.
    crate::reminders::sync_in(b.roots(), at("2026-12-04", 14, 51), seoul()).unwrap();
    assert_eq!(b.reminders().len(), 0);
}

#[test]
fn a_past_reminder_goes_when_any_condition_breaks() {
    let mut s = Bed::new();
    let rang = at(T0, 14, 55);
    let new = |title: &str| reminded(title, "2026-12-03T15:00", "-10m");
    let [a, b, c] = ["a", "b", "c"].map(|title| s.add(new(title)));
    assert_eq!(s.reminders().len(), 3);
    s.finish(&a, rang);
    s.delete(&b, rang).unwrap();
    let mut later = retitled("c");
    later.due = Some(Some(due("2026-12-03T16:00")));
    s.edit(&c, &later, rang).unwrap();
    // A reminder made after its time is never written.
    s.create(None, new("late"), rang).unwrap();
    let left = s.reminders();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, format!("{c}@2026-12-03T16:00#-10m"));
}

#[test]
fn acks_apply_once() {
    let mut b = Bed::new();
    let new = reminded("약", "2026-12-03T15:00", "-10m");
    let id = b.add(repeated(new, "FREQ=DAILY", RepeatFrom::Due));
    let key = ack_key(&b.reminders()[0]);
    // No Clock on this PC yet, then only another PC's ack: nothing.
    b.save_acks("pc2", &[&key]);
    assert_eq!(b.apply_acks(t(15)).unwrap(), 0);
    b.install_clock();
    assert_eq!(b.apply_acks(t(15)).unwrap(), 0);
    // This PC's: applied once (the repeat moves one step), then never again.
    b.save_acks("pc1", &[&key]);
    assert_eq!(b.apply_acks(t(15)).unwrap(), 1);
    assert_eq!(b.due_of(&id), "2026-12-04T15:00");
    let before = mtimes(&b.roots().todo);
    assert_eq!(b.apply_acks(t(16)).unwrap(), 0);
    assert_eq!(mtimes(&b.roots().todo), before);
    // Clock's direct done, then the same ack: once.
    let items = b.reminders();
    let next = items.iter().find(|i| i.id.contains("2026-12-04")).unwrap();
    let key2 = ack_key(next);
    let open = &next.open.as_ref().unwrap().id;
    let then = at("2026-12-04", 15, 0);
    assert!(b.done_from_clock(open, Some(&key2), then).unwrap());
    b.save_acks("pc1", &[&key, &key2]);
    assert_eq!(b.apply_acks(then).unwrap(), 0);
    assert_eq!(b.again().due_of(&id), "2026-12-05T15:00");
}

#[test]
fn due_between_and_links() {
    let mut s = Bed::new();
    let a = s.add(NewTask {
        due: Some(due("2026-12-03T10:00")),
        ..linked("a", "day", "ev1@2026-12-03T10:00")
    });
    let b = s.add(daily("b"));
    s.finish(&a, t(9));
    // a (finished) and b's open occurrence only.
    let items = s.due_between(d(T0), d("2026-12-31"));
    let of = |id: &str| items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(items.len(), 2);
    assert!(of(&a).done && of(&a).time == Some((10, 0)));
    assert!(of(&b).recurring && !of(&b).done);
    // Only a date after "@" is an occurrence (agy review).
    let g = s.add(linked("g", "day", "ev1@google.com"));
    assert_eq!(s.links_to("day", "ev1"), [a]);
    assert_eq!(s.links_to("day", "ev1@google.com"), [g]);
    // A memo folder renamed: links follow, in .done.json too.
    let old = linked("old", "memo", "업무/회의.md");
    let old = s.create(None, old, at(OLD, 9, 0)).unwrap();
    s.finish(&old, at(OLD, 10, 0));
    s.add(task("x"));
    assert_eq!(s.relink("업무", "회사", t(10)).unwrap(), 1);
    assert_eq!(s.again_all().links_to("memo", "회사/회의.md"), [old]);
}

/// An undone task stays open: the ack that finished it is recorded.
#[test]
fn an_old_ack_does_not_finish_a_reopened_task_again() {
    let mut b = Bed::new();
    b.install_clock();
    let new = |title: &str| reminded(title, "2026-12-03T15:00", "-10m");
    let [acked, direct] = ["a", "b"].map(|title| b.add(new(title)));
    let items = b.reminders();
    let item = |id: &str| items.iter().find(|i| i.id.starts_with(id)).unwrap();
    let keys = [ack_key(item(&acked)), ack_key(item(&direct))];
    // One finished by its ack, one by Clock's direct call.
    b.save_acks("pc1", &[&keys[0]]);
    assert_eq!(b.apply_acks(t(15)).unwrap(), 1);
    let open = &item(&direct).open.as_ref().unwrap().id;
    assert!(b.done_from_clock(open, Some(&keys[1]), t(15)).unwrap());
    b.save_acks("pc1", &[&keys[0], &keys[1]]);
    for id in [&acked, &direct] {
        assert!(b.undone(id, Expect::Any, t(16)).unwrap());
    }
    let mut b = b.again();
    assert_eq!(b.apply_acks(t(17)).unwrap(), 0);
    assert!(!b.get(&acked).unwrap().done && !b.get(&direct).unwrap().done);
}

#[test]
fn search_finds_titles_tags_notes_and_filters() {
    let mut b = Bed::new();
    let w = b.new_list("업무");
    let mut new = dued("주간보고", "2026-12-01");
    new.tags = vec!["급함".into()];
    new.note = "그림 넣기".into();
    b.create(Some(&w), new, t(9)).unwrap();
    let c = b.add(task("보고끝"));
    b.finish(&c, t(9));
    // An index kept by the app finds the same.
    let mut index = crate::search::Index::default();
    for (q, want) in [
        ("보고", "주간보고 보고끝"),
        ("ㅈㄱ", "주간보고"),
        ("그림", "주간보고"),
        ("#급함", "주간보고"),
        ("@ㅇㅁ", "주간보고"),
        ("@없는목록", ""),
        ("지남", "주간보고"),
        ("완료", "보고끝"),
    ] {
        let hits = b.search(q, t(9));
        assert_eq!(b.search_in(q, t(9), &mut index), hits, "{q}");
        let rows: Vec<Row> = hits.iter().map(|h| h.row).collect();
        assert_eq!(b.titles(&rows), want, "{q}");
    }
    // The kept index follows an edit.
    b.edit(&c, &retitled("회의록"), t(10)).unwrap();
    assert_eq!(b.search_in("보고", t(10), &mut index).len(), 1);
    assert_eq!(b.search_in("회의", t(10), &mut index).len(), 1);
}

#[test]
fn list_rename_tint_and_order() {
    let mut s = Bed::new();
    s.add(task("x"));
    let b = s.new_list("B");
    let c = s.new_list("C");
    s.list_reorder(&c, &Place::Top, t(9)).unwrap();
    s.list_reorder(&b, &Place::Top, t(9)).unwrap();
    s.list_rename(&b, "업무", t(9)).unwrap();
    s.list_tint("업무", "ocean", t(9)).unwrap();
    let e = s.list_tint("업무", "neon", t(9));
    assert!(matches!(e, Err(WriteError::Usage(_))));
    let s = s.again();
    let names = s.lists.iter().map(|e| e.list.name.as_str());
    assert!(names.eq(["업무", "C", "할일"]));
    assert_eq!(s.list(&b).unwrap().tint, "ocean");
}

#[test]
fn a_conflict_copy_put_aside_keeps_its_text() {
    let mut b = Bed::new();
    b.add(task("a"));
    let text = b.list_text(DEFAULT_LIST).replace("\"a\"", "\"다른 PC\"");
    let copy = b.put("tasks-OFFICE-PC.json", &text);
    let mut b = b.again();
    b.put_aside(&copy).unwrap();
    assert!(b.conflicts.is_empty() && !copy.exists());
    let aside = b.roots().trash().join("conflicts/tasks-OFFICE-PC.json");
    assert_eq!(fs::read_to_string(aside).unwrap(), text);
    let e = b.put_aside(&copy);
    assert!(matches!(e, Err(WriteError::NotFound(_))));
}

// ------------------------------------------------ Antigravity review (2026-12-03)

/// A crash left an earlier task in both the list and `.done.json`: reading
/// the done file drops it from the list, so done/skip of a later repeat must
/// not use the index taken before (panic or the wrong task).
#[test]
fn review_done_and_skip_after_a_crash_duplicate_take_the_right_task() {
    let mut b = Bed::new();
    let a = b.add(task("끝난 일"));
    let rep = b.add(daily("매일"));
    let other = b.add(task("다른 일"));
    let mut fin = b.get(&a).unwrap().clone();
    fin.done = true;
    fin.done_at = Some("2026-11-01T09:00:00+09:00".into());
    let mut df = DoneFile::parse("{\"v\":1}").unwrap();
    df.items.push(fin.clone());
    b.put("tasks.done.json", &df.to_text());
    let mut b = b.again();
    b.finish(&rep, t(10));
    let b = b.again();
    assert_eq!(b.due_of(&rep), "2026-12-04");
    assert!(!b.get(&other).unwrap().done);
    // The same for skip (a fresh store, the duplicate again).
    b.change_file(DEFAULT_LIST, |l| l.items.insert(0, fin));
    let mut b = b.again();
    assert!(b.skip(&rep, t(11)).unwrap());
    let b = b.again();
    assert_eq!(b.due_of(&rep), "2026-12-05");
    assert_eq!(b.get(&other).unwrap().due, None);
}

#[test]
fn review_a_newer_list_is_never_written() {
    let mut bed = Bed::new();
    let w = bed.new_list("업무");
    let new = || NewTask {
        links: vec![Link::new("memo", "a.md")],
        ..reminded("일", "2026-12-03T15:00", "-10m")
    };
    let a = bed.add(new());
    let b = bed.create(Some(&w), new(), t(9)).unwrap();
    let text = bed.make_newer(&w);
    let mut bed = bed.again();
    let e = bed.create(Some(&w), task("no"), t(9));
    assert!(matches!(e, Err(WriteError::ReadOnly(_))));
    let e = bed.list_remove(&w, t(9));
    assert!(matches!(e, Err(WriteError::ReadOnly(_))));
    // relink and acks: the v1 list follows; the v2 one waits, its ack too.
    assert_eq!(bed.relink("a.md", "b.md", t(9)).unwrap(), 1);
    assert_eq!(bed.again().get(&a).unwrap().links[0].id, "b.md");
    let items = bed.reminders();
    let key = |id: &str| ack_key(items.iter().find(|i| i.id.starts_with(id)).unwrap());
    let (ka, kb) = (key(&a), key(&b));
    bed.install_clock();
    bed.save_acks("pc1", &[&kb, &ka]);
    assert_eq!(bed.apply_acks(t(15)).unwrap(), 1);
    assert!(bed.again().get(&a).unwrap().done);
    let rec = crate::acks::recorded(bed.roots());
    assert!(rec.contains_key(&ka) && !rec.contains_key(&kb));
    assert_eq!(bed.list_text(&w), text);
}

#[test]
fn review_a_list_deleted_twice_comes_back() {
    let mut b = Bed::new();
    let w = b.new_list("업무");
    let c = b.create(Some(&w), task("업무 일"), t(9)).unwrap();
    // An older trash folder of the same list (another PC deleted it too).
    let trash = b.roots().trash();
    fs::create_dir_all(trash.join(format!("list-{w}"))).unwrap();
    assert_eq!(b.list_remove("업무", t(10)).unwrap(), 1);
    assert!(b.get(&c).is_none());
    assert!(trash.join(format!("list-{w}-1/{w}.json")).exists());
    // By id too (the CLI resolves the name to the id first): one list, not two.
    b.list_restore(&w, t(11)).unwrap();
    assert!(b.again().get(&c).is_some());
    assert!(!trash.join(format!("list-{w}-1")).exists());
}

#[test]
fn review_a_done_copy_does_not_bring_back_what_was_deleted_or_undone() {
    let mut b = Bed::new();
    let x = b.add_old("x");
    let y = b.add_old("y");
    b.add(task("z"));
    // Both finished ones are in .done.json now; a sync copy of it too.
    let text = fs::read_to_string(b.roots().done_file(DEFAULT_LIST)).unwrap();
    b.put("tasks.done-OFFICE-PC.json", &text);
    let mut b = b.again_all();
    b.delete(&x, t(9)).unwrap();
    assert!(b.again_all().get(&x).is_none(), "deleted, not merged back");
    // undone: the copy waits (no_migrate), the task stays open.
    b.put("tasks.done-HOME-PC.json", &text);
    let mut b = b.again();
    assert!(b.undone(&y, Expect::Any, t(10)).unwrap());
    let mut b = b.again_all();
    assert!(matches!(b.find(&y), Some((_, At::Open(_)))));
    assert!(!b.get(&y).unwrap().done);
    // The next write merges it, and y stays open (it is in the list).
    b.add(task("w"));
    let b = b.again_all();
    assert!(matches!(b.find(&y), Some((_, At::Open(_)))));
    assert!(b.get(&x).is_none());
}

#[test]
fn review_trash_copies_and_reports_are_not_doubled() {
    let mut s = Bed::new();
    let a = s.add(task("a"));
    let b = s.add(task("b"));
    s.delete(&a, t(9)).unwrap();
    let f = s.trash[0].file.clone();
    let stem = f.file_stem().unwrap().to_string_lossy();
    fs::copy(&f, f.with_file_name(format!("{stem}-OFFICE-PC.json"))).unwrap();
    let copies = |s: &Bed| {
        let kinds = s.conflicts.iter().map(|c| c.kind);
        kinds.filter(|k| *k == ConflictKind::Trash).count()
    };
    let mut s = s.again();
    assert_eq!((s.trash.len(), copies(&s)), (1, 1));
    s.delete(&b, t(9)).unwrap();
    s.add(task("c"));
    assert_eq!((s.trash.len(), copies(&s)), (2, 1));
}

#[test]
fn review_a_repeat_moves_with_its_history() {
    let mut b = Bed::new();
    let w = b.new_list("업무");
    let new = dued("약", T0);
    let id = b.add(repeated(new, "FREQ=DAILY;COUNT=3", RepeatFrom::Done));
    b.finish(&id, t(9));
    b.move_to(&id, &w, t(10)).unwrap();
    let mut b = b.again_all();
    let gone = &b.list(DEFAULT_LIST).unwrap().gone[0];
    assert_eq!((gone.why.as_str(), gone.to.as_ref()), ("moved", Some(&w)));
    assert_eq!((b.history(&w), b.history(DEFAULT_LIST)), (1, 0));
    // COUNT goes on in the new list: the next done but one is the last.
    b.finish(&id, at("2026-12-04", 9, 0));
    b.finish(&id, at("2026-12-05", 9, 0));
    // Undone of its history on the finished repeat keeps its end.
    let first = Expect::Due(Some(due(T0)));
    assert!(!b.undone(&id, first, at("2026-12-05", 10, 0)).unwrap());
    let b = b.again_all();
    assert!(b.get(&id).unwrap().done);
    assert_eq!((b.due_of(&id).as_str(), b.history(&w)), ("2026-12-05", 2));
}

#[test]
fn review_skip_never_moves_a_due_back_and_a_huge_interval_ends() {
    let mut b = Bed::new();
    let new = dued("물", "2026-12-10");
    let id = b.add(repeated(new, "FREQ=DAILY;INTERVAL=3", RepeatFrom::Done));
    assert!(b.skip(&id, t(10)).unwrap());
    assert_eq!(b.due_of(&id), "2026-12-13");
    assert!(!b.roots().done_file(DEFAULT_LIST).exists(), "no history");
    let huge = "FREQ=YEARLY;INTERVAL=4294967295";
    let id = b.add(repeated(daily("x"), huge, RepeatFrom::Done));
    b.finish(&id, t(10));
    assert!(b.get(&id).unwrap().done);
}

#[test]
fn review_doubled_order_keys_still_place_between() {
    let mut s = Bed::new();
    let [a, _, c] = ["a", "b", "c"].map(|title| s.add(task(title)));
    s.change_file(DEFAULT_LIST, |l| {
        for t in l.items.iter_mut().filter(|t| t.id != c) {
            t.order = "h".into();
        }
    });
    let mut s = s.again();
    s.reorder(&c, &Place::After(a.clone()), t(9)).unwrap();
    let mut items = s.again().lists[0].list.items.clone();
    items.sort_by_key(|t| (t.order.clone(), t.id.clone()));
    let place = |id: &str| items.iter().position(|t| t.id == id).unwrap();
    assert_eq!(place(&c), place(&a) + 1);
}

#[test]
fn review_a_corrupt_done_file_is_reported_and_set_aside() {
    let mut b = Bed::new();
    let rep = b.add(daily("매일"));
    let done = b.put("tasks.done.json", "{oops");
    let older = b.put("tasks.done.json.bad", "older");
    assert!(b.again_all().problems.iter().any(|p| p.0 == done));
    // A fresh process finishing a repeat over it: it is set aside in that
    // write and the repeat moves on.
    let mut b = b.again();
    b.finish(&rep, t(9));
    assert_eq!(b.again().due_of(&rep), "2026-12-04");
    // The older .bad is kept; this one takes the next free name.
    assert_eq!(fs::read_to_string(older).unwrap(), "older");
    let bad = b.roots().lists().join("tasks.done.json.bad-1");
    assert_eq!(fs::read_to_string(&bad).unwrap(), "{oops");
    // The same when the write only adds a task.
    b.put("tasks.done.json", "{again");
    b.again_all().add(task("b"));
    assert!(!done.exists());
    let bad = b.roots().lists().join("tasks.done.json.bad-2");
    assert_eq!(fs::read_to_string(bad).unwrap(), "{again");
}

#[test]
fn review_undone_finds_history_moved_by_another_process() {
    let mut a = Bed::new();
    let w = a.new_list("업무");
    let id = a.add(daily("매일"));
    a.finish(&id, t(9));
    let mut a = a.again();
    a.again().move_to(&id, &w, t(10)).unwrap();
    let first = Expect::Due(Some(due(T0)));
    assert!(a.undone(&id, first, t(11)).unwrap());
    assert_eq!(a.again().due_of(&id), T0);
}

// ------------------------------------------------------------ sync (TODO-SYNC-DESIGN §5, §7)

#[test]
fn purge_and_empty_trash_leave_records_and_expiry_does_not() {
    let mut bed = Bed::new();
    let [a, b, c] = ["a", "b", "c"].map(|title| bed.add(task(title)));
    let w = bed.new_list("work");
    bed.delete(&a, t(9)).unwrap();
    bed.purge(&a, t(9)).unwrap(); // from the trash
    // Live, for good, with its subtask (agy review #9).
    let mut new = task("b1");
    new.parent = Some(b.clone());
    let b1 = bed.add(new);
    bed.purge(&b, t(9)).unwrap();
    assert!(bed.again().trash.is_empty());
    bed.delete(&c, t(9)).unwrap();
    bed.list_remove(&w, t(9)).unwrap();
    bed.empty_trash(t(9)).unwrap();
    let recorded: BTreeSet<String> = read_purged(bed.roots()).into_keys().collect();
    assert_eq!(recorded, [a, b, b1, c, format!("list:{w}")].into());
    // Not a trash item, not a problem.
    let mut bed = bed.again();
    assert!(bed.problems.is_empty() && bed.trash.is_empty());
    // Records older than 30 days go at the next record.
    let later = t(9) + 31 * DAY_MS;
    let id = bed.create(None, task("d"), later).unwrap();
    bed.purge(&id, later).unwrap();
    assert_eq!(read_purged(bed.roots()).len(), 1);
    // The 30-day expiry of the trash records nothing.
    let expired = bed.create(None, task("e"), later).unwrap();
    bed.delete(&expired, later).unwrap();
    bed.create(None, task("f"), later + 31 * DAY_MS).unwrap();
    assert!(bed.trash.is_empty());
    assert!(!read_purged(bed.roots()).contains_key(&expired));
}

/// `apply_sync` of `snap`: the folder after it and the files backed up.
fn apply(
    b: &Bed,
    before: &LocalDocs,
    snap: &crate::merge::Snapshot,
    aside: &[(String, String)],
) -> Result<(LocalDocs, Vec<PathBuf>), WriteError> {
    let a = Apply {
        before,
        after: &crate::merge::encode(snap),
        frozen: &BTreeSet::new(),
        aside,
        now: t(9),
    };
    let mut backups = Vec::new();
    let mut backup = |p: &Path, _: &str| {
        backups.push(p.to_path_buf());
        Ok(())
    };
    let docs = Store::apply_sync(b.roots(), Duration::from_secs(1), &a, &mut backup)?;
    Ok((docs, backups))
}

#[test]
fn local_documents_round_trip_and_apply_writes_only_changes() {
    let mut bed = Bed::new();
    let a = bed.add(task("a"));
    let b = bed.add(task("b"));
    let w = bed.new_list("work");
    bed.delete(&b, t(9)).unwrap();
    bed.list_remove(&w, t(9)).unwrap();
    let docs = Store::read_sync(bed.roots(), Duration::from_secs(1)).unwrap();
    let read = crate::merge::decode(&docs.docs);
    assert!(read.frozen.is_empty() && !read.trash_frozen);
    let mut snap = read.snap;
    assert_eq!(snap.lists.len(), 2);
    assert!(snap.lists[&w].deleted.is_some() && snap.trash.contains_key(&b));
    // The same data back: nothing written.
    let before = mtimes(&bed.roots().todo);
    let (again, backups) = apply(&bed, &docs, &snap, &[]).unwrap();
    assert_eq!(mtimes(&bed.roots().todo), before);
    assert_eq!(backups.len(), 0);
    assert_eq!(again.files, docs.files);
    // Restore the list, retitle a, empty the trash: backed up, then written.
    snap.lists.get_mut(&w).unwrap().deleted = None;
    snap.lists.get_mut(DEFAULT_LIST).unwrap().list.items[0].title = "a2".into();
    snap.trash.clear();
    let aside = [("x.json".into(), "{}".into())];
    let (written, backups) = apply(&bed, &again, &snap, &aside).unwrap();
    // tasks.json, b's trash file, the list folder's two files.
    assert_eq!(backups.len(), 4, "{backups:?}");
    let mut bed = bed.again();
    assert!(bed.list(&w).is_some() && bed.trash_lists.is_empty() && bed.trash.is_empty());
    assert_eq!(bed.title(&a), "a2");
    assert!(bed.roots().trash().join("conflicts/x.json").exists());
    // An app saved meanwhile: refused.
    bed.add(task("c"));
    let e = apply(&bed, &written, &snap, &[]);
    assert!(matches!(e, Err(WriteError::Changed(_))));
}

#[test]
fn create_with_id_uses_the_id_once() {
    let mut b = Bed::new();
    let id = "GT0123456789ABCDEFGHJKMNPQ";
    let mut make = |id| b.create_with_id(None, id, task("x"), t(9));
    assert_eq!(make(id).unwrap(), id);
    assert!(matches!(make(id), Err(WriteError::Usage(_))));
    assert!(matches!(make("../x"), Err(WriteError::Usage(_))));
    // Also while it is in the trash.
    b.delete(id, t(9)).unwrap();
    let e = b.create_with_id(None, id, task("x"), t(9));
    assert!(matches!(e, Err(WriteError::Usage(_))));
}
