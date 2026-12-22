//! Store-level tests (TODO-DESIGN §18). Every test works in its own
//! scratch folder; nothing touches the real data, state or reminders.

use glasslet_num::to_int;
use std::fs;
use std::path::{Path, PathBuf};

use glasslet_cal_core::Date;
use glasslet_cal_core::rule::Rule;
use glasslet_shell::reminders::{self as rem, Ack, Item};

use crate::model::{DoneFile, List, Remind, Repeat, RepeatFrom};
use crate::ops::{Change, Expect, NewTask, Place};
use crate::store::{At, ConflictKind, DEFAULT_LIST, Roots, Store, WriteError};
use crate::time::{Due, Zone};
use crate::views::{Head, View};

fn d(s: &str) -> Date {
    Date::parse(s).unwrap()
}
fn seoul() -> Zone {
    Zone::named("Asia/Seoul").unwrap()
}
/// Local Seoul time in ms.
fn at(day: &str, h: u8, m: u8) -> i64 {
    seoul().wall_ms(d(day), h, m)
}
struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn tmp() -> (Tmp, Roots) {
    let p = std::env::temp_dir().join(format!("glasslet-todo-test-{}", glasslet_shell::id::new()));
    fs::create_dir_all(&p).unwrap();
    let r = Roots::under(&p);
    (Tmp(p), r)
}
fn open(r: &Roots) -> Store {
    let mut s = Store::load(r.clone());
    s.zone = seoul();
    s
}
fn task(title: &str, due: Option<Due>) -> NewTask {
    NewTask {
        title: title.into(),
        due,
        ..NewTask::default()
    }
}
fn reminded(title: &str, due: Due, r: &str) -> NewTask {
    NewTask {
        title: title.into(),
        due: Some(due),
        remind: Remind::parse(r),
        ..NewTask::default()
    }
}
fn file_items(r: &Roots) -> Vec<Item> {
    rem::read(&r.reminders, "todo").unwrap_or_default()
}
fn mtimes(dir: &Path) -> Vec<(PathBuf, Option<std::time::SystemTime>)> {
    let mut v: Vec<_> = walk(dir)
        .into_iter()
        .map(|p| (p.clone(), glasslet_shell::paths::mtime(&p)))
        .collect();
    v.sort();
    v
}
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
    }
    out
}

const T0: &str = "2026-12-03";

#[test]
fn first_write_makes_the_default_list_and_reads_never_write() {
    let (t, r) = tmp();
    let s = open(&r);
    assert!(s.lists.is_empty());
    assert!(!r.todo.exists(), "a read made the data folder");
    let mut s = s;
    let id = s.create(None, task("우유", None), at(T0, 9, 0)).unwrap();
    assert_eq!(s.lists[0].list.id, DEFAULT_LIST);
    assert_eq!(s.lists[0].list.name, "할일");
    assert!(r.list_file(DEFAULT_LIST).exists());
    // Reading again changes no file.
    let before = mtimes(&t.0);
    let mut s2 = open(&r);
    s2.load_done();
    let _ = s2.view(View::All, at(T0, 9, 0), 0);
    let _ = s2.search("우", at(T0, 9, 0));
    let _ = s2.due_between(d(T0), d(T0));
    assert_eq!(mtimes(&t.0), before);
    assert_eq!(s2.get(&id).unwrap().title, "우유");
    // A no-op writes nothing either.
    assert!(
        !s2.done(&id, Expect::Due(Some(Due::day(d(T0)))), at(T0, 9, 1))
            .unwrap()
    );
    assert_eq!(mtimes(&t.0), before);
    // The default list cannot go.
    assert!(matches!(
        s2.list_remove(DEFAULT_LIST, at(T0, 9, 2)),
        Err(WriteError::Usage(_))
    ));
}

#[test]
fn done_and_undone_check_the_expected_due() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let due = Due::at(d(T0), 14, 0);
    let a = s
        .create(None, task("보고", Some(due)), at(T0, 9, 0))
        .unwrap();
    let b = s.create(None, task("집중", None), at(T0, 9, 0)).unwrap();
    // Another occurrence: nothing happens.
    assert!(
        !s.done(&a, Expect::Due(Some(Due::at(d(T0), 15, 0))), at(T0, 10, 0))
            .unwrap()
    );
    assert!(!s.done(&a, Expect::Due(None), at(T0, 10, 0)).unwrap());
    assert!(s.done(&a, Expect::Due(Some(due)), at(T0, 10, 0)).unwrap());
    // Twice: nothing more.
    assert!(!s.done(&a, Expect::Due(Some(due)), at(T0, 10, 1)).unwrap());
    // Without a due: only "no due" fits.
    assert!(!s.done(&b, Expect::Due(Some(due)), at(T0, 10, 0)).unwrap());
    assert!(s.done(&b, Expect::Due(None), at(T0, 10, 0)).unwrap());
    // undone checks the same way, and sets undone_at after done_at.
    assert!(
        !s.undone(&a, Expect::Due(Some(Due::day(d(T0)))), at(T0, 11, 0))
            .unwrap()
    );
    assert!(s.undone(&a, Expect::Due(Some(due)), at(T0, 11, 0)).unwrap());
    let t = open(&r).get(&a).cloned().unwrap();
    assert!(!t.done);
    assert!(t.undone_ms().unwrap() > t.done_ms().unwrap());
    // Any: the CLI without --expect-due.
    assert!(s.done(&a, Expect::Any, at(T0, 12, 0)).unwrap());
}

#[test]
fn repeat_records_history_and_undone_of_a_history_row_goes_back() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let due = Due::at(d(T0), 14, 0);
    let rep = Repeat::new(&Rule::weekly(&[3]), RepeatFrom::Due, None);
    let id = s
        .create(
            None,
            NewTask {
                title: "주간 보고".into(),
                due: Some(due),
                repeat: Some(rep),
                remind: Remind::parse("-10m"),
                ..NewTask::default()
            },
            at(T0, 9, 0),
        )
        .unwrap();
    assert!(s.done(&id, Expect::Due(Some(due)), at(T0, 15, 0)).unwrap());
    let next = Due::at(d("2026-12-10"), 14, 0);
    let mut s2 = open(&r);
    assert_eq!(s2.get(&id).unwrap().due, Some(next));
    assert!(!s2.get(&id).unwrap().done);
    // History is in .done.json, written there.
    let df = DoneFile::parse(&fs::read_to_string(r.done_file(DEFAULT_LIST)).unwrap()).unwrap();
    assert_eq!(df.history[0].id, format!("{id}@2026-12-03T14:00"));
    // Clock's "완료" for the old occurrence again: nothing.
    assert!(!s2.done(&id, Expect::Due(Some(due)), at(T0, 15, 5)).unwrap());
    // The done view shows the history row.
    s2.load_done();
    let g = s2.view(View::Done, at(T0, 16, 0), 0);
    assert!(matches!(g[0].rows[0].at, At::History(_)));
    // Bringing the history row back reopens that occurrence.
    assert!(
        s2.undone(&id, Expect::Due(Some(due)), at(T0, 16, 0))
            .unwrap()
    );
    let s3 = Store::load_all(r.clone());
    assert_eq!(s3.get(&id).unwrap().due, Some(due));
    assert_eq!(s3.lists[0].done.as_ref().unwrap().data.history.len(), 0);
    // Skip: on to the next without history.
    let mut s3 = s3;
    s3.zone = seoul();
    assert!(s3.skip(&id, at(T0, 16, 1)).unwrap());
    assert_eq!(open(&r).get(&id).unwrap().due, Some(next));
}

#[test]
fn a_repeat_past_its_end_finishes() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let rule = Rule::parse("FREQ=DAILY;COUNT=2").unwrap();
    let id = s
        .create(
            None,
            NewTask {
                title: "약".into(),
                due: Some(Due::day(d(T0))),
                repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
                ..NewTask::default()
            },
            at(T0, 9, 0),
        )
        .unwrap();
    assert!(s.done(&id, Expect::Any, at(T0, 9, 0)).unwrap());
    assert_eq!(s.get(&id).unwrap().due, Some(Due::day(d("2026-12-04"))));
    assert!(s.done(&id, Expect::Any, at("2026-12-04", 9, 0)).unwrap());
    assert!(s.get(&id).unwrap().done);
}

#[test]
fn views_at_their_edges() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 13, 0);
    let past_time = s
        .create(None, task("아침", Some(Due::at(d(T0), 9, 0))), now)
        .unwrap();
    let later = s
        .create(None, task("저녁", Some(Due::at(d(T0), 18, 0))), now)
        .unwrap();
    let today_untimed = s
        .create(None, task("오늘", Some(Due::day(d(T0)))), now)
        .unwrap();
    let starred = s
        .create(
            None,
            NewTask {
                star: true,
                ..task("별", Some(Due::day(d(T0))))
            },
            now,
        )
        .unwrap();
    let yesterday = s
        .create(None, task("어제", Some(Due::day(d("2026-12-02")))), now)
        .unwrap();
    let tomorrow = s
        .create(None, task("내일", Some(Due::day(d("2026-12-04")))), now)
        .unwrap();
    let midnight = s
        .create(
            None,
            task("자정", Some(Due::at(d("2026-12-04"), 0, 0))),
            now,
        )
        .unwrap();
    s.create(None, task("다음주", Some(Due::day(d("2026-12-08")))), now)
        .unwrap();
    s.create(None, task("내년", Some(Due::day(d("2027-01-15")))), now)
        .unwrap();
    s.create(None, task("마감 없음", None), now).unwrap();
    let ids = |s: &Store, g: &crate::views::Group| {
        g.rows
            .iter()
            .map(|r| s.task_of(*r).unwrap().id.clone())
            .collect::<Vec<_>>()
    };
    let g = s.view(View::Today, now, 0);
    assert_eq!(g[0].head, Head::Overdue);
    assert_eq!(ids(&s, &g[0]), vec![past_time.clone(), yesterday.clone()]);
    assert_eq!(g[1].head, Head::Today);
    // Star first, timed by time, then hand order (newest on top).
    assert_eq!(ids(&s, &g[1]), vec![starred, later, today_untimed]);
    // Overdue: oldest first.
    assert_eq!(
        ids(&s, &s.view(View::Overdue, now, 0)[0]),
        vec![yesterday.clone(), past_time]
    );
    // Upcoming (Thursday 12/3, weeks from Monday): tomorrow, this week, next week, months.
    let g = s.view(View::Upcoming, now, 0);
    let heads: Vec<Head> = g.iter().map(|x| x.head.clone()).collect();
    assert_eq!(
        heads,
        vec![Head::Tomorrow, Head::NextWeek, Head::Month(2027, 1)]
    );
    assert_eq!(ids(&s, &g[0]), vec![midnight.clone(), tomorrow.clone()]);
    // At midnight "tomorrow" becomes today; 00:00 is due right then.
    let g = s.view(View::Today, at("2026-12-04", 0, 0), 0);
    assert!(ids(&s, g.iter().find(|x| x.head == Head::Today).unwrap()).contains(&midnight));
    let g = s.view(View::Today, at("2026-12-04", 0, 1), 0);
    assert!(ids(&s, g.iter().find(|x| x.head == Head::Overdue).unwrap()).contains(&midnight));
    // The same floating dues in New York, at the same instant (12/2 23:00 there).
    s.zone = Zone::named("America/New_York").unwrap();
    let g = s.view(View::Today, now, 0);
    let all: Vec<String> = g.iter().flat_map(|x| ids(&s, x)).collect();
    assert_eq!(all, vec![yesterday]);
    // A week starting on Sunday moves 12/8 (Tue) into next week either way; 12/6 (Sun) differs.
    s.zone = seoul();
    let sun = s
        .create(None, task("일요일", Some(Due::day(d("2026-12-06")))), now)
        .unwrap();
    let g = s.view(View::Upcoming, now, 0);
    assert!(ids(&s, g.iter().find(|x| x.head == Head::ThisWeek).unwrap()).contains(&sun));
    let g = s.view(View::Upcoming, now, 6);
    assert!(ids(&s, g.iter().find(|x| x.head == Head::NextWeek).unwrap()).contains(&sun));
    assert_eq!(s.counts(now), (5, 2));
}

#[test]
fn hand_order_and_moves() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let a = s.create(None, task("a", None), now).unwrap();
    let b = s.create(None, task("b", None), now).unwrap();
    let c = s.create(None, task("c", None), now).unwrap();
    let order = |s: &Store| {
        let g = s.view(View::All, now, 0);
        g[0].rows
            .iter()
            .map(|r| s.task_of(*r).unwrap().title.clone())
            .collect::<String>()
    };
    assert_eq!(order(&s), "cba");
    s.reorder(&c, &Place::Bottom, now).unwrap();
    assert_eq!(order(&s), "bac");
    s.reorder(&c, &Place::Before(a.clone()), now).unwrap();
    assert_eq!(order(&s), "bca");
    s.reorder(&b, &Place::After(a.clone()), now).unwrap();
    assert_eq!(order(&s), "cab");
    // Many moves into one gap: keys grow, the next write numbers again.
    for _ in 0..30 {
        s.reorder(&b, &Place::Before(a.clone()), now).unwrap();
        s.reorder(&a, &Place::Before(b.clone()), now).unwrap();
    }
    assert!(
        open(&r).lists[0]
            .list
            .items
            .iter()
            .all(|t| t.order.len() <= crate::order::MAX_LEN)
    );
    // To another list: a tombstone stays behind.
    let w = s.list_add("업무", None, now).unwrap();
    s.move_to(&a, "ㅇㅁ", now).unwrap();
    let s2 = open(&r);
    assert_eq!(s2.list_of(&a).unwrap().id, w);
    let src = s2.list(DEFAULT_LIST).unwrap();
    assert!(
        src.gone
            .iter()
            .any(|g| g.id == a && g.why == "moved" && g.to.as_deref() == Some(w.as_str()))
    );
    assert_ne!(s2.list(&w).unwrap().tint, src.tint);
}

#[test]
fn a_move_cut_short_shows_one_and_is_tidied() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let id = s.create(None, task("옮길 것", None), now).unwrap();
    let w = s.list_add("업무", None, now).unwrap();
    // The receiver was written, the sender not (crash between): hand-made.
    let mut src = List::parse(&fs::read_to_string(r.list_file(DEFAULT_LIST)).unwrap()).unwrap();
    let mut dst = List::parse(&fs::read_to_string(r.list_file(&w)).unwrap()).unwrap();
    let mut t = src.items[0].clone();
    t.updated = "2026-12-03T09:05:00+09:00".into();
    t.title = "옮긴 것".into();
    dst.items.push(t);
    src.items[0].updated = "2026-12-03T09:00:00+09:00".into();
    fs::write(r.list_file(&w), dst.to_text()).unwrap();
    fs::write(r.list_file(DEFAULT_LIST), src.to_text()).unwrap();
    let before = mtimes(&r.todo);
    let mut s = open(&r);
    let hits: Vec<_> = s.all_tasks().filter(|(_, _, t)| t.id == id).collect();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].2.title, "옮긴 것");
    assert_eq!(mtimes(&r.todo), before, "the read tidied");
    // The next write tidies the old copy away.
    s.create(None, task("x", None), now).unwrap();
    assert!(
        !fs::read_to_string(r.list_file(DEFAULT_LIST))
            .unwrap()
            .contains(&id)
    );
}

#[test]
fn old_finished_tasks_go_to_done_json_first() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let id = s
        .create(None, task("끝난 일", None), at("2026-11-01", 9, 0))
        .unwrap();
    s.done(&id, Expect::Any, at("2026-11-01", 10, 0)).unwrap();
    assert!(!r.done_file(DEFAULT_LIST).exists());
    // Eight days later, the next write moves it.
    s.create(None, task("새 일", None), at("2026-11-09", 10, 0))
        .unwrap();
    assert!(
        !fs::read_to_string(r.list_file(DEFAULT_LIST))
            .unwrap()
            .contains(&id)
    );
    let df = DoneFile::parse(&fs::read_to_string(r.done_file(DEFAULT_LIST)).unwrap()).unwrap();
    assert_eq!(df.items[0].id, id);
    // A crash after the done file and before the list file: one visible, the finished one.
    let mut l = List::parse(&fs::read_to_string(r.list_file(DEFAULT_LIST)).unwrap()).unwrap();
    let mut copy = df.items[0].clone();
    copy.done = true;
    l.items.push(copy);
    fs::write(r.list_file(DEFAULT_LIST), l.to_text()).unwrap();
    let s = Store::load_all(r.clone());
    assert_eq!(s.all_tasks().filter(|(_, _, t)| t.id == id).count(), 1);
    assert!(matches!(s.find(&id), Some((_, At::Done(_)))));
    // A list copy brought back later than it was finished wins (undone cut short).
    let mut l = List::parse(&fs::read_to_string(r.list_file(DEFAULT_LIST)).unwrap()).unwrap();
    let c = l.items.iter_mut().find(|t| t.id == id).unwrap();
    c.done = false;
    c.undone_at = Some("2026-11-20T10:00:00+09:00".into());
    fs::write(r.list_file(DEFAULT_LIST), l.to_text()).unwrap();
    let s = Store::load_all(r.clone());
    assert!(matches!(s.find(&id), Some((_, At::Open(_)))));
    assert!(!s.get(&id).unwrap().done);
}

#[test]
fn undone_of_an_old_finished_task_comes_back_to_the_list() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let id = s
        .create(None, task("오래된 일", None), at("2026-11-01", 9, 0))
        .unwrap();
    s.done(&id, Expect::Any, at("2026-11-01", 10, 0)).unwrap();
    s.create(None, task("x", None), at("2026-11-20", 10, 0))
        .unwrap();
    let mut s = open(&r);
    assert!(s.undone(&id, Expect::Any, at("2026-11-20", 11, 0)).unwrap());
    let s = Store::load_all(r.clone());
    assert!(matches!(s.find(&id), Some((_, At::Open(_)))));
    assert_eq!(s.lists[0].done.as_ref().unwrap().data.items.len(), 0);
}

#[test]
fn conflict_copies_are_reported_and_done_copies_merged() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let id = s.create(None, task("a", None), now).unwrap();
    s.done(&id, Expect::Any, at("2026-11-01", 9, 0)).unwrap();
    s.create(None, task("b", None), now).unwrap();
    let lists = r.lists();
    let text = fs::read_to_string(r.list_file(DEFAULT_LIST)).unwrap();
    fs::write(
        lists.join("tasks.sync-conflict-20261203-101010-ABCDEFG.json"),
        &text,
    )
    .unwrap();
    fs::write(lists.join("tasks-OFFICE-PC.json"), &text).unwrap();
    fs::write(lists.join("tasks (conflict 2026-12-03).json"), &text).unwrap();
    let extra = r#"{"v":1,"items":[{"id":"OTHER","title":"다른 PC에서 끝냄","done":true,"done_at":"2026-11-02T09:00:00+09:00"}],"history":[]}"#;
    fs::write(
        lists.join("tasks.done.sync-conflict-20261203-101010-ABCDEFG.json"),
        extra,
    )
    .unwrap();
    fs::write(lists.join("broken.json"), "{not json").unwrap();
    let mut s = open(&r);
    let kinds: Vec<ConflictKind> = s.conflicts.iter().map(|c| c.kind).collect();
    assert_eq!(
        kinds.iter().filter(|k| **k == ConflictKind::List).count(),
        3
    );
    assert_eq!(
        kinds.iter().filter(|k| **k == ConflictKind::Done).count(),
        1
    );
    assert!(
        s.conflicts
            .iter()
            .all(|c| c.list.as_deref() == Some(DEFAULT_LIST))
    );
    assert_eq!(s.problems.len(), 1);
    // The next write: the done copy is merged (the copy kept aside), the
    // broken file becomes .bad, list copies stay until the user chooses.
    s.create(None, task("c", None), now).unwrap();
    let df = DoneFile::parse(&fs::read_to_string(r.done_file(DEFAULT_LIST)).unwrap()).unwrap();
    assert!(df.items.iter().any(|t| t.id == "OTHER") && df.items.iter().any(|t| t.id == id));
    assert_eq!(walk(&r.trash().join("conflicts")).len(), 1);
    assert!(lists.join("broken.json.bad").exists());
    let s = open(&r);
    assert_eq!(s.conflicts.len(), 3);
    assert_eq!(s.problems.len(), 0);
}

#[test]
fn trash_keeps_30_days() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let a = s.create(None, task("지울 것", None), at(T0, 9, 0)).unwrap();
    let b = s.create(None, task("또", None), at(T0, 9, 0)).unwrap();
    s.delete(&a, at(T0, 9, 1)).unwrap();
    assert!(s.get(&a).is_none());
    assert_eq!(s.trash.len(), 1);
    s.restore(&a[..10], at(T0, 9, 2)).unwrap();
    assert!(s.get(&a).is_some());
    assert!(s.trash.is_empty());
    s.delete(&a, at(T0, 9, 3)).unwrap();
    s.delete(&b, at("2026-12-20", 9, 0)).unwrap();
    // 31 days later: the first goes, the second stays.
    s.create(None, task("x", None), at("2027-01-03", 9, 0))
        .unwrap();
    let ids: Vec<String> = open(&r).trash.iter().map(|t| t.task.id.clone()).collect();
    assert_eq!(ids, vec![b.clone()]);
    // A deleted list comes back with its tasks.
    let w = s.list_add("업무", None, at("2027-01-03", 9, 0)).unwrap();
    let c = s
        .create(Some(&w), task("업무 일", None), at("2027-01-03", 9, 0))
        .unwrap();
    assert_eq!(s.list_remove("업무", at("2027-01-03", 9, 1)).unwrap(), 1);
    assert!(s.get(&c).is_none());
    assert_eq!(s.trash_lists.len(), 1);
    s.list_restore("업무", at("2027-01-03", 9, 2)).unwrap();
    assert!(s.get(&c).is_some());
    assert!(s.trash_lists.is_empty());
}

#[test]
fn a_change_outside_in_the_lock() {
    let (_t, r) = tmp();
    let mut a = open(&r);
    let now = at(T0, 9, 0);
    let x = a.create(None, task("x", None), now).unwrap();
    let y = a.create(None, task("y", None), now).unwrap();
    // Another process changes x.
    let mut b = open(&r);
    b.edit(
        &x,
        &Change {
            title: Some("x2".into()),
            ..Change::default()
        },
        at(T0, 9, 1),
    )
    .unwrap();
    // This store still had the old x: its edit of x is refused…
    let e = a.edit(
        &x,
        &Change {
            title: Some("x3".into()),
            ..Change::default()
        },
        at(T0, 9, 2),
    );
    assert_eq!(e, Err(WriteError::Changed(x.clone())));
    // …and after b changes x again, an edit of y keeps b's change.
    b.edit(
        &x,
        &Change {
            star: Some(true),
            ..Change::default()
        },
        at(T0, 9, 3),
    )
    .unwrap();
    a.edit(
        &y,
        &Change {
            title: Some("y2".into()),
            ..Change::default()
        },
        at(T0, 9, 4),
    )
    .unwrap();
    let s = open(&r);
    assert_eq!(s.get(&x).unwrap().title, "x2");
    assert!(s.get(&x).unwrap().star);
    assert_eq!(s.get(&y).unwrap().title, "y2");
}

#[test]
fn two_processes_adding_to_one_list_lose_nothing() {
    let (_t, r) = tmp();
    open(&r)
        .create(None, task("first", None), at(T0, 9, 0))
        .unwrap();
    let handles: Vec<_> = (0..4)
        .map(|n| {
            let r = r.clone();
            std::thread::spawn(move || {
                let mut s = open(&r);
                for i in 0..6 {
                    // A stale store each time: the write reads again in the lock.
                    s.create(None, task(&format!("t{n}-{i}"), None), at(T0, 9, 1))
                        .unwrap();
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(open(&r).lists[0].list.items.len(), 25);
}

#[test]
fn reminders_follow_the_contract() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let due = Due::at(d(T0), 15, 0);
    let id = s
        .create(None, reminded("회의 준비", due, "-10m"), at(T0, 9, 0))
        .unwrap();
    let f = file_items(&r);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].id, format!("{id}@2026-12-03T15:00#-10m"));
    assert_eq!(f[0].at, "2026-12-03T14:50:00+09:00");
    let o = f[0].open.as_ref().unwrap();
    assert_eq!(
        (o.app.as_str(), o.id.clone()),
        ("todo", format!("{id}@2026-12-03T15:00"))
    );
    assert_eq!(f[0].actions, vec!["done", "open"]);
    assert!(f[0].rrule.is_none());
    let text = fs::read_to_string(rem::file(&r.reminders, "todo")).unwrap();
    assert!(!text.contains("rrule"));
    // Unchanged → not written.
    assert!(!crate::reminders::sync_in(&r, at(T0, 9, 5), seoul()).unwrap());
    // It rang and was dismissed (an ack exists; sync does not read it): the
    // past item stays after other writes, with the same key.
    let key = rem::ack_key("todo", &f[0].id, &f[0].at);
    fs::create_dir_all(r.reminders.join("acks")).unwrap();
    rem::save_acks(
        &r.reminders,
        "pc1",
        &[Ack {
            key: key.clone(),
            state: "dismissed".into(),
            when: at(T0, 14, 51),
            until: None,
        }],
    )
    .unwrap();
    s.create(None, task("다른 일", None), at(T0, 14, 55))
        .unwrap();
    let g = file_items(&r);
    assert_eq!(g.len(), 1);
    assert_eq!(rem::ack_key("todo", &g[0].id, &g[0].at), key);
    // 24 hours later it goes.
    crate::reminders::sync_in(&r, at("2026-12-04", 14, 51), seoul()).unwrap();
    assert_eq!(file_items(&r).len(), 0);
}

#[test]
fn a_past_reminder_goes_when_any_condition_breaks() {
    let (_t, r) = tmp();
    let now = at(T0, 9, 0);
    let rang = at(T0, 14, 55);
    let mut s = open(&r);
    let due = Due::at(d(T0), 15, 0);
    let a = s.create(None, reminded("a", due, "-10m"), now).unwrap();
    let b = s.create(None, reminded("b", due, "-10m"), now).unwrap();
    let c = s.create(None, reminded("c", due, "-10m"), now).unwrap();
    let e = s.create(None, reminded("e", due, "-10m"), now).unwrap();
    assert_eq!(file_items(&r).len(), 4);
    s.done(&a, Expect::Due(Some(due)), rang).unwrap();
    s.edit(
        &b,
        &Change {
            remind: Some(Remind::parse("-5m")),
            ..Change::default()
        },
        rang,
    )
    .unwrap();
    s.delete(&c, rang).unwrap();
    s.edit(
        &e,
        &Change {
            due: Some(Some(Due::at(d(T0), 16, 0))),
            ..Change::default()
        },
        rang,
    )
    .unwrap();
    let ids: Vec<String> = file_items(&r).iter().map(|i| i.id.clone()).collect();
    // b's -5m (14:55) is now; it was never written before its time: not written.
    assert_eq!(ids, vec![format!("{e}@2026-12-03T16:00#-10m")]);
    // A reminder made after its time is never written.
    let (_t2, r2) = tmp();
    let mut s2 = open(&r2);
    s2.create(None, reminded("late", due, "-10m"), rang)
        .unwrap();
    assert_eq!(file_items(&r2).len(), 0);
}

#[test]
fn reminders_in_dst_and_day_reminders() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    s.zone = Zone::named("America/New_York").unwrap();
    let now = s.zone.wall_ms(d("2026-03-07"), 9, 0);
    s.create(
        None,
        reminded("gap", Due::at(d("2026-03-08"), 2, 30), "0m"),
        now,
    )
    .unwrap();
    s.create(
        None,
        reminded("day", Due::day(d("2026-03-09")), "-1d@09:00"),
        now,
    )
    .unwrap();
    let f = file_items(&r);
    assert_eq!(f[0].at, "2026-03-08T03:30:00-04:00");
    assert_eq!(f[1].at, "2026-03-08T09:00:00-04:00");
    assert!(f[1].id.ends_with("@2026-03-09#-1d@09:00"));
}

#[test]
fn acks_apply_once() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let due = Due::at(d(T0), 15, 0);
    let rule = Rule::daily();
    let id = s
        .create(
            None,
            NewTask {
                repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
                ..reminded("약", due, "-10m")
            },
            at(T0, 9, 0),
        )
        .unwrap();
    let item = file_items(&r)[0].clone();
    let key = rem::ack_key("todo", &item.id, &item.at);
    // No Clock on this PC yet: nothing read, nothing written.
    assert_eq!(s.apply_acks(at(T0, 15, 0)).unwrap(), 0);
    assert!(!r.state.join("acked.json").exists());
    fs::create_dir_all(r.state.parent().unwrap().join("clock")).unwrap();
    fs::write(r.state.parent().unwrap().join("clock/device-id"), "pc1").unwrap();
    // Another PC's acks are not read.
    rem::save_acks(
        &r.reminders,
        "pc2",
        &[Ack {
            key: key.clone(),
            state: "done".into(),
            when: 1,
            until: None,
        }],
    )
    .unwrap();
    assert_eq!(s.apply_acks(at(T0, 15, 0)).unwrap(), 0);
    // This PC's: applied once (the repeat moves one step), then never again.
    rem::save_acks(
        &r.reminders,
        "pc1",
        &[Ack {
            key: key.clone(),
            state: "done".into(),
            when: 1,
            until: None,
        }],
    )
    .unwrap();
    assert_eq!(s.apply_acks(at(T0, 15, 0)).unwrap(), 1);
    assert_eq!(
        s.get(&id).unwrap().due,
        Some(Due::at(d("2026-12-04"), 15, 0))
    );
    let before = mtimes(&r.todo);
    assert_eq!(s.apply_acks(at(T0, 15, 1)).unwrap(), 0);
    assert_eq!(
        s.get(&id).unwrap().due,
        Some(Due::at(d("2026-12-04"), 15, 0))
    );
    assert_eq!(mtimes(&r.todo), before);
    // Clock's direct done, then the same ack: once.
    let item = file_items(&r)
        .into_iter()
        .find(|i| i.id.contains("2026-12-04"))
        .unwrap();
    let key2 = rem::ack_key("todo", &item.id, &item.at);
    assert!(
        s.done_from_clock(
            &item.open.as_ref().unwrap().id,
            Some(&key2),
            at("2026-12-04", 15, 0)
        )
        .unwrap()
    );
    rem::save_acks(
        &r.reminders,
        "pc1",
        &[
            Ack {
                key: key.clone(),
                state: "done".into(),
                when: 1,
                until: None,
            },
            Ack {
                key: key2,
                state: "done".into(),
                when: 2,
                until: None,
            },
        ],
    )
    .unwrap();
    assert_eq!(s.apply_acks(at("2026-12-04", 15, 1)).unwrap(), 0);
    assert_eq!(
        open(&r).get(&id).unwrap().due,
        Some(Due::at(d("2026-12-05"), 15, 0))
    );
}

#[test]
fn due_between_and_links() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let rule = Rule::daily();
    let a = s
        .create(
            None,
            NewTask {
                links: vec![crate::Link::new("day", "ev1@2026-12-03T10:00")],
                ..task("a", Some(Due::at(d(T0), 10, 0)))
            },
            now,
        )
        .unwrap();
    let b = s
        .create(
            None,
            NewTask {
                repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
                ..task("b", Some(Due::day(d(T0))))
            },
            now,
        )
        .unwrap();
    let old = s
        .create(
            None,
            NewTask {
                links: vec![crate::Link::new("memo", "업무/회의.md")],
                ..task("old", Some(Due::day(d("2026-11-01"))))
            },
            at("2026-11-01", 9, 0),
        )
        .unwrap();
    s.done(&old, Expect::Any, at("2026-11-01", 10, 0)).unwrap();
    s.done(&a, Expect::Any, now).unwrap();
    let items = s.due_between(d(T0), d("2026-12-31"));
    // a (finished, with its done value) and b's open occurrence only.
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .any(|i| i.id == a && i.done && i.time == Some((10, 0)))
    );
    assert!(items.iter().any(|i| i.id == b
        && i.recurring
        && !i.done
        && i.list.1 == "할일"
        && i.tint == "forest"));
    assert_eq!(s.links_to("day", "ev1"), vec![a.clone()]);
    // An old finished one (moved to .done.json by the writes above) needs the done files.
    let mut s2 = open(&r);
    assert_eq!(s2.links_to("memo", "업무/회의.md").len(), 0);
    s2.load_done();
    assert_eq!(s2.links_to("memo", "업무/회의.md"), vec![old.clone()]);
    assert_eq!(s2.due_between(d("2026-11-01"), d("2026-11-01")).len(), 1);
    // A memo folder renamed: links follow.
    assert_eq!(s2.relink("업무", "회사", at(T0, 10, 0)).unwrap(), 1);
    assert_eq!(
        Store::load_all(r.clone()).links_to("memo", "회사/회의.md"),
        vec![old]
    );
}

#[test]
fn search_finds_titles_tags_notes_and_filters() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let w = s.list_add("업무", None, now).unwrap();
    let a = s
        .create(
            Some(&w),
            NewTask {
                tags: vec!["보고".into()],
                star: true,
                ..task("주간 보고서", Some(Due::day(d("2026-12-01"))))
            },
            now,
        )
        .unwrap();
    let b = s
        .create(
            None,
            NewTask {
                note: "보고서 그림 넣기".into(),
                ..task("그림", None)
            },
            now,
        )
        .unwrap();
    let c = s.create(None, task("보고 끝", None), now).unwrap();
    s.done(&c, Expect::Any, now).unwrap();
    let ids = |q: &str| {
        s.search(q, now)
            .iter()
            .map(|h| s.task_of(h.row).unwrap().id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("보고"), vec![a.clone(), b.clone(), c.clone()]);
    assert_eq!(ids("ㅈㄱ"), vec![a.clone()]);
    assert_eq!(ids("@ㅇㅁ"), vec![a.clone()]);
    assert_eq!(ids("#보고 !"), vec![a.clone()]);
    assert_eq!(ids("지남"), vec![a]);
    assert_eq!(ids("완료"), vec![c]);
    assert_eq!(ids("@없는목록").len(), 0);
}

#[test]
fn quick_add_with_a_new_list() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 10, 0);
    let names: Vec<(String, String)> = Vec::new();
    let q = crate::quick::parse(
        "보고서 내일 3시 @업무 #보고",
        s.zone.civil(now),
        &names,
        None,
        &[],
    );
    let list = match q.list.unwrap() {
        crate::quick::ListPick::New(n) => s.list_add(&n, None, now).unwrap(),
        crate::quick::ListPick::Existing(id) => id,
    };
    let id = s
        .create(
            Some(&list),
            NewTask {
                title: q.title,
                due: q.due,
                tags: q.tags,
                star: q.star,
                ..NewTask::default()
            },
            now,
        )
        .unwrap();
    let t = open(&r).get(&id).cloned().unwrap();
    assert_eq!(t.title, "보고서");
    assert_eq!(t.due, Some(Due::at(d("2026-12-04"), 15, 0)));
    assert_eq!(open(&r).list_of(&id).unwrap().name, "업무");
}

#[test]
fn list_operations_and_the_rest() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    s.create(None, task("x", None), now).unwrap();
    let b = s.list_add("B", None, now).unwrap();
    let c = s.list_add("C", None, now).unwrap();
    let names = |s: &Store| {
        s.lists
            .iter()
            .map(|e| e.list.name.clone())
            .collect::<Vec<_>>()
            .join(",")
    };
    assert_eq!(names(&s), "할일,B,C");
    s.list_reorder(&c, &Place::Top, now).unwrap();
    assert_eq!(names(&s), "C,할일,B");
    s.list_reorder(&b, &Place::Top, now).unwrap();
    assert_eq!(names(&s), "B,C,할일");
    assert_eq!(names(&open(&r)), "B,C,할일");
    s.list_rename(&b, "업무", now).unwrap();
    s.list_tint("업무", "ocean", now).unwrap();
    assert!(matches!(
        s.list_tint("업무", "neon", now),
        Err(WriteError::Usage(_))
    ));
    let l = open(&r).list(&b).cloned().unwrap();
    assert_eq!((l.name.as_str(), l.tint.as_str()), ("업무", "ocean"));
    // Finished ones to the trash; purge and empty.
    let x1 = s.create(Some(&b), task("끝1", None), now).unwrap();
    let x2 = s.create(Some(&b), task("끝2", None), now).unwrap();
    let keep = s.create(Some(&b), task("남음", None), now).unwrap();
    s.done(&x1, Expect::Any, now).unwrap();
    s.done(&x2, Expect::Any, now).unwrap();
    assert_eq!(s.clear_finished("업무", now).unwrap(), 2);
    assert_eq!(s.trash.len(), 2);
    s.purge(&x1, now).unwrap();
    assert_eq!(s.trash.len(), 1);
    s.purge(&keep, now).unwrap();
    assert!(s.get(&keep).is_none());
    assert_eq!(s.empty_trash(now).unwrap(), 1);
    assert!(open(&r).trash.is_empty());
    // A change made elsewhere is noticed.
    let mut other = open(&r);
    assert!(!s.changed_outside());
    other.create(None, task("밖", None), at(T0, 9, 5)).unwrap();
    assert!(s.changed_outside());
    // A newer format is shown but never written.
    let mut l = List::parse(&fs::read_to_string(r.list_file(&c)).unwrap()).unwrap();
    l.v = 2;
    let text = l.to_text().replace("\"v\": 1", "\"v\": 2");
    fs::write(r.list_file(&c), &text).unwrap();
    let mut s = open(&r);
    assert!(s.lists.iter().any(|e| e.list.id == c && e.read_only()));
    assert!(matches!(
        s.create(Some(&c), task("no", None), now),
        Err(WriteError::ReadOnly(_))
    ));
    assert_eq!(fs::read_to_string(r.list_file(&c)).unwrap(), text);
}

#[test]
fn undone_without_an_expectation_reverts_the_latest_repeat() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let rep = Repeat::new(&Rule::daily(), RepeatFrom::Due, None);
    let id = s
        .create(
            None,
            NewTask {
                repeat: Some(rep),
                ..task("물", Some(Due::day(d(T0))))
            },
            at(T0, 9, 0),
        )
        .unwrap();
    s.done(&id, Expect::Any, at(T0, 9, 0)).unwrap();
    s.done(&id, Expect::Any, at("2026-12-04", 9, 0)).unwrap();
    assert_eq!(s.get(&id).unwrap().due, Some(Due::day(d("2026-12-05"))));
    assert!(s.undone(&id, Expect::Any, at("2026-12-04", 9, 1)).unwrap());
    assert_eq!(
        open(&r).get(&id).unwrap().due,
        Some(Due::day(d("2026-12-04")))
    );
}

/// 5,000 tasks over 50 lists: load < 30 ms, one write < 10 ms (release).
/// `cargo test -p glasslet-todo-core --release -- --ignored --nocapture perf`
#[test]
#[ignore = "a timing run: see the command above"]
fn perf() {
    let (_t, r) = tmp();
    fs::create_dir_all(r.lists()).unwrap();
    for l in 0..50 {
        let id = format!("L{l:02}");
        let mut list = List {
            v: 1,
            id: id.clone(),
            name: format!("목록 {l}"),
            tint: "forest".into(),
            order: crate::order::spread(50)[l].clone(),
            updated: "2026-12-01T09:00:00+09:00".into(),
            ..List::default()
        };
        let keys = crate::order::spread(100);
        for (i, key) in keys.iter().enumerate() {
            list.items.push(crate::Task {
                id: glasslet_shell::id::new_at(1_700_000_000_000 + to_int::<i64>(l * 100 + i)),
                title: format!("할일 {l}-{i} 보고서 정리"),
                note: "- [ ] 하나\n- [ ] 둘".into(),
                due: Some(Due::at(d(T0).add_days(to_int::<i64>(i % 40) - 10), 14, 0)),
                remind: if i % 5 == 0 {
                    Remind::parse("-10m")
                } else {
                    None
                },
                tags: vec!["업무".into()],
                order: key.clone(),
                created: "2026-12-01T09:00:00+09:00".into(),
                updated: "2026-12-01T09:00:00+09:00".into(),
                ..crate::Task::default()
            });
        }
        fs::write(r.list_file(&id), list.to_text()).unwrap();
    }
    let t = std::time::Instant::now();
    let mut s = open(&r);
    let load = t.elapsed();
    assert_eq!(s.all_tasks().count(), 5000);
    let now = at(T0, 9, 0);
    let t = std::time::Instant::now();
    let _ = s.view(View::Today, now, 0);
    let view = t.elapsed();
    let t = std::time::Instant::now();
    let _ = s.search("ㅂㄱㅅ", now);
    let search = t.elapsed();
    s.create(Some("L00"), task("warm", None), now).unwrap();
    // A trash of 300 deleted tasks.
    for l in 2..5 {
        let ids: Vec<String> = s.lists[l]
            .list
            .items
            .iter()
            .take(100)
            .map(|t| t.id.clone())
            .collect();
        for id in ids {
            s.delete(&id, now).unwrap();
        }
    }
    let t = std::time::Instant::now();
    s.create(Some("L01"), task("새 일", None), now).unwrap();
    let write = t.elapsed();
    let t = std::time::Instant::now();
    let _ = s.due_between(d(T0), d("2026-12-31"));
    let due = t.elapsed();
    let t = std::time::Instant::now();
    let _ = s.links_to("memo", "x");
    let links = t.elapsed();
    let t = std::time::Instant::now();
    let _ = crate::reminders::items(&s, now, &[]);
    let rem_items = t.elapsed();
    let t = std::time::Instant::now();
    let _ = crate::reminders::sync_in(&r, now, seoul());
    let sync = t.elapsed();
    eprintln!("reminder items {rem_items:?} · sync (load + compare) {sync:?}");
    eprintln!(
        "load {load:?} · today view {view:?} · search {search:?} · write {write:?} · due_between {due:?} · links_to {links:?}"
    );
}

// ------------------------------------------------ Antigravity review (2026-12-03)

#[test]
fn review_a_non_ascii_reminder_is_refused_not_a_panic() {
    assert!(Remind::parse("10분").is_none());
    assert!(Remind::parse("-1일").is_none());
}

/// A crash left an earlier task in both the list and `.done.json`: reading
/// the done file drops it from the list, so done/skip of a later repeat must
/// not use the index taken before (panic or the wrong task).
#[test]
fn review_done_and_skip_after_a_crash_duplicate_take_the_right_task() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let a = s.create(None, task("끝난 일", None), now).unwrap();
    let rule = Rule::daily();
    let due = Due::day(d(T0));
    let rep = s
        .create(
            None,
            NewTask {
                title: "매일".into(),
                due: Some(due),
                repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
                ..NewTask::default()
            },
            now,
        )
        .unwrap();
    let other = s.create(None, task("다른 일", None), now).unwrap();
    // The done file has `a` finished (as after a crash mid-migration).
    let l = List::parse(&fs::read_to_string(r.list_file(DEFAULT_LIST)).unwrap()).unwrap();
    let mut fin = l.items.iter().find(|t| t.id == a).unwrap().clone();
    fin.done = true;
    fin.done_at = Some("2026-11-01T09:00:00+09:00".into());
    let df = DoneFile {
        v: 1,
        items: vec![fin],
        ..DoneFile::default()
    };
    fs::write(r.done_file(DEFAULT_LIST), df.to_text()).unwrap();
    let mut s = open(&r);
    assert!(s.done(&rep, Expect::Any, at(T0, 10, 0)).unwrap());
    let s2 = open(&r);
    assert_eq!(s2.get(&rep).unwrap().due, Some(Due::day(d("2026-12-04"))));
    assert!(!s2.get(&other).unwrap().done);
    // The same for skip (a fresh store, the duplicate again).
    let mut l = List::parse(&fs::read_to_string(r.list_file(DEFAULT_LIST)).unwrap()).unwrap();
    let mut dup = df.items[0].clone();
    dup.done = true;
    l.items.insert(0, dup);
    fs::write(r.list_file(DEFAULT_LIST), l.to_text()).unwrap();
    let mut s = open(&r);
    assert!(s.skip(&rep, at(T0, 11, 0)).unwrap());
    let s3 = open(&r);
    assert_eq!(s3.get(&rep).unwrap().due, Some(Due::day(d("2026-12-05"))));
    assert_eq!(s3.get(&other).unwrap().due, None);
}

#[test]
fn review_undone_of_history_on_a_finished_repeat_keeps_its_end() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let rule = Rule::parse("FREQ=DAILY;COUNT=2").unwrap();
    let id = s
        .create(
            None,
            NewTask {
                title: "약".into(),
                due: Some(Due::day(d(T0))),
                repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
                ..NewTask::default()
            },
            at(T0, 9, 0),
        )
        .unwrap();
    assert!(s.done(&id, Expect::Any, at(T0, 9, 0)).unwrap());
    assert!(s.done(&id, Expect::Any, at("2026-12-04", 9, 0)).unwrap());
    assert!(
        !s.undone(
            &id,
            Expect::Due(Some(Due::day(d(T0)))),
            at("2026-12-04", 10, 0)
        )
        .unwrap()
    );
    let s = Store::load_all(r.clone());
    let t = s.get(&id).unwrap();
    assert!(t.done);
    assert_eq!(t.due, Some(Due::day(d("2026-12-04"))));
    assert_eq!(s.lists[0].done.as_ref().unwrap().data.history.len(), 1);
}

#[test]
fn review_a_newer_list_is_not_removed_and_relink_skips_it() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let w = s.list_add("업무", None, now).unwrap();
    let link = crate::model::Link::new("memo", "a.md");
    let a = s
        .create(
            None,
            NewTask {
                links: vec![link.clone()],
                ..task("기본", None)
            },
            now,
        )
        .unwrap();
    s.create(
        Some(&w),
        NewTask {
            links: vec![link],
            ..task("새 형식", None)
        },
        now,
    )
    .unwrap();
    let text = fs::read_to_string(r.list_file(&w))
        .unwrap()
        .replacen("\"v\": 1", "\"v\": 2", 1);
    fs::write(r.list_file(&w), text).unwrap();
    let mut s = open(&r);
    assert!(s.lists.iter().any(crate::store::ListEntry::read_only));
    assert!(matches!(
        s.list_remove(&w, now),
        Err(WriteError::ReadOnly(_))
    ));
    assert!(r.list_file(&w).exists());
    // relink: the v1 list follows, the v2 one is left as it is.
    assert_eq!(s.relink("a.md", "b.md", now).unwrap(), 1);
    assert_eq!(open(&r).get(&a).unwrap().links[0].id, "b.md");
}

#[test]
fn review_an_orphan_done_file_is_not_a_copy_of_a_prefix_list() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    s.create(None, task("a", None), now).unwrap();
    let extra = r#"{"v":1,"items":[{"id":"X2","title":"남의 것","done":true,"done_at":"2026-11-02T09:00:00+09:00"}],"history":[]}"#;
    fs::write(r.lists().join("tasks2.done.json"), extra).unwrap();
    fs::write(r.lists().join("tasks.done-OFFICE-PC.json"), extra).unwrap();
    let s = open(&r);
    let orphan = s
        .conflicts
        .iter()
        .find(|c| c.file.ends_with("tasks2.done.json"))
        .unwrap();
    assert_eq!(orphan.list, None);
    let copy = s
        .conflicts
        .iter()
        .find(|c| c.file.ends_with("tasks.done-OFFICE-PC.json"))
        .unwrap();
    assert_eq!(copy.list.as_deref(), Some(DEFAULT_LIST));
}

#[test]
fn review_a_list_deleted_twice_comes_back() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let w = s.list_add("업무", None, now).unwrap();
    let c = s.create(Some(&w), task("업무 일", None), now).unwrap();
    // An older trash folder of the same list (another PC deleted it too).
    fs::create_dir_all(r.trash().join(format!("list-{w}"))).unwrap();
    s.list_remove(&w, at(T0, 9, 1)).unwrap();
    assert!(
        r.trash()
            .join(format!("list-{w}-1"))
            .join(format!("{w}.json"))
            .exists()
    );
    let t = s.trash_lists.iter().find(|t| t.name == "업무").unwrap();
    assert_eq!(t.id, w);
    // By id too (the CLI resolves the name to the id first): one list, not two.
    s.list_restore(&w, at(T0, 9, 2)).unwrap();
    assert!(open(&r).get(&c).is_some());
    // Two different lists of one name in the trash: ambiguous.
    let x = s.list_add("같은 이름", None, now).unwrap();
    let y = s.list_add("같은 이름", None, now).unwrap();
    s.list_remove(&x, now).unwrap();
    s.list_remove(&y, now).unwrap();
    assert!(matches!(
        s.list_restore("같은 이름", now),
        Err(WriteError::Ambiguous(_))
    ));
}

#[test]
fn review_a_done_copy_does_not_bring_back_what_was_deleted_or_undone() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let x = s
        .create(None, task("x", None), at("2026-11-01", 9, 0))
        .unwrap();
    let y = s
        .create(None, task("y", None), at("2026-11-01", 9, 0))
        .unwrap();
    s.done(&x, Expect::Any, at("2026-11-01", 10, 0)).unwrap();
    s.done(&y, Expect::Any, at("2026-11-01", 10, 0)).unwrap();
    s.create(None, task("z", None), now).unwrap();
    // Both finished ones are in .done.json now; a sync copy of it too.
    let text = fs::read_to_string(r.done_file(DEFAULT_LIST)).unwrap();
    fs::write(
        r.lists()
            .join("tasks.done.sync-conflict-20261203-101010-ABCDEFG.json"),
        &text,
    )
    .unwrap();
    let mut s = open(&r);
    s.load_done();
    s.delete(&x, now).unwrap();
    let s2 = Store::load_all(r.clone());
    assert!(s2.get(&x).is_none(), "deleted, not merged back");
    // undone: the copy waits (no_migrate), the task stays open.
    let mut s = open(&r);
    fs::write(
        r.lists()
            .join("tasks.done.sync-conflict-20261203-101011-ABCDEFG.json"),
        &text,
    )
    .unwrap();
    let mut s = {
        s.reload();
        s
    };
    assert!(s.undone(&y, Expect::Any, at(T0, 10, 0)).unwrap());
    let s3 = Store::load_all(r.clone());
    assert!(matches!(s3.find(&y), Some((_, At::Open(_)))));
    assert!(!s3.get(&y).unwrap().done);
    // The next write merges it, and y stays open (it is in the list).
    let mut s3 = s3;
    s3.zone = seoul();
    s3.create(None, task("w", None), at(T0, 11, 0)).unwrap();
    let s4 = Store::load_all(r.clone());
    assert!(matches!(s4.find(&y), Some((_, At::Open(_)))));
    assert!(s4.get(&x).is_none());
}

#[test]
fn review_trash_copies_and_reports_are_not_doubled() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let a = s.create(None, task("a", None), now).unwrap();
    let b = s.create(None, task("b", None), now).unwrap();
    s.delete(&a, now).unwrap();
    let f = s.trash[0].file.clone();
    let copy = f.with_file_name(format!(
        "{}-OFFICE-PC.json",
        f.file_stem().unwrap().to_string_lossy()
    ));
    fs::copy(&f, &copy).unwrap();
    let mut s = open(&r);
    assert_eq!(s.trash.len(), 1);
    assert_eq!(
        s.conflicts
            .iter()
            .filter(|c| c.kind == ConflictKind::Trash)
            .count(),
        1
    );
    s.delete(&b, now).unwrap();
    s.create(None, task("c", None), now).unwrap();
    assert_eq!(s.trash.len(), 2);
    assert_eq!(
        s.conflicts
            .iter()
            .filter(|c| c.kind == ConflictKind::Trash)
            .count(),
        1
    );
}

#[test]
fn review_a_repeat_moves_with_its_history() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let w = s.list_add("업무", None, now).unwrap();
    let rule = Rule::parse("FREQ=DAILY;COUNT=3").unwrap();
    let id = s
        .create(
            None,
            NewTask {
                title: "약".into(),
                due: Some(Due::day(d(T0))),
                repeat: Some(Repeat::new(&rule, RepeatFrom::Done, None)),
                ..NewTask::default()
            },
            now,
        )
        .unwrap();
    assert!(s.done(&id, Expect::Any, now).unwrap());
    s.move_to(&id, &w, at(T0, 10, 0)).unwrap();
    let s2 = Store::load_all(r.clone());
    let wi = s2.list_index(&w).unwrap();
    let hist = |li: usize| {
        s2.lists[li]
            .done
            .as_ref()
            .unwrap()
            .data
            .history
            .iter()
            .filter(|h| h.id.starts_with(&id))
            .count()
    };
    assert_eq!(hist(wi), 1);
    assert_eq!(hist(s2.list_index(DEFAULT_LIST).unwrap()), 0);
    // COUNT goes on in the new list: the next done is the last.
    let mut s2 = s2;
    s2.zone = seoul();
    assert!(s2.done(&id, Expect::Any, at("2026-12-04", 9, 0)).unwrap());
    assert!(s2.done(&id, Expect::Any, at("2026-12-05", 9, 0)).unwrap());
    assert!(s2.get(&id).unwrap().done);
}

#[test]
fn review_purge_by_a_prefix_in_trash_and_list_is_ambiguous() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let a = s.create(None, task("a", None), now).unwrap();
    let b = s.create(None, task("b", None), now).unwrap();
    s.delete(&a, now).unwrap();
    let common: String = a
        .chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x)
        .collect();
    assert!(matches!(
        s.purge_id(&common, now),
        Err(WriteError::Ambiguous(_))
    ));
    assert!(s.get(&b).is_some());
    // The full id of the trashed one: purged, and the full id comes back.
    assert_eq!(s.purge_id(&a, now).unwrap(), a);
    assert!(s.trash.is_empty());
    assert!(s.get(&b).is_some());
}

#[test]
fn review_skip_never_moves_a_due_back_and_a_huge_interval_ends() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let rule = Rule::parse("FREQ=DAILY;INTERVAL=3").unwrap();
    let id = s
        .create(
            None,
            NewTask {
                title: "물".into(),
                due: Some(Due::day(d("2026-12-10"))),
                repeat: Some(Repeat::new(&rule, RepeatFrom::Done, None)),
                ..NewTask::default()
            },
            at(T0, 9, 0),
        )
        .unwrap();
    assert!(s.skip(&id, at(T0, 10, 0)).unwrap());
    assert_eq!(s.get(&id).unwrap().due, Some(Due::day(d("2026-12-13"))));
    let huge = Rule::parse("FREQ=YEARLY;INTERVAL=4294967295").unwrap();
    let t = crate::model::Task {
        due: Some(Due::day(d(T0))),
        repeat: Some(Repeat::new(&huge, RepeatFrom::Done, None)),
        ..crate::model::Task::default()
    };
    assert_eq!(crate::repeat::next_due(&t, d(T0), 0), None);
    // From the due: no panic either (cal-core's dates).
    let t = crate::model::Task {
        repeat: Some(Repeat::new(&huge, RepeatFrom::Due, None)),
        ..t
    };
    let _ = crate::repeat::next_due(&t, d(T0), 0);
}

#[test]
fn review_doubled_order_keys_still_place_between() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let a = s.create(None, task("a", None), now).unwrap();
    let b = s.create(None, task("b", None), now).unwrap();
    let c = s.create(None, task("c", None), now).unwrap();
    let mut l = List::parse(&fs::read_to_string(r.list_file(DEFAULT_LIST)).unwrap()).unwrap();
    for t in &mut l.items {
        if t.id != c {
            t.order = "h".into();
        }
    }
    fs::write(r.list_file(DEFAULT_LIST), l.to_text()).unwrap();
    let mut s = open(&r);
    s.reorder(&c, &Place::After(a.clone()), now).unwrap();
    let s = open(&r);
    let mut v: Vec<(String, String)> = s.lists[0]
        .list
        .items
        .iter()
        .map(|t| (t.order.clone(), t.id.clone()))
        .collect();
    v.sort();
    let ids: Vec<String> = v.into_iter().map(|x| x.1).collect();
    let (pa, pc) = (
        ids.iter().position(|x| *x == a).unwrap(),
        ids.iter().position(|x| *x == c).unwrap(),
    );
    assert_eq!(pc, pa + 1);
    let _ = b;
    // Lists: a bad key does not block a list move.
    let mut s = open(&r);
    let w = s.list_add("업무", None, now).unwrap();
    let mut wl = List::parse(&fs::read_to_string(r.list_file(&w)).unwrap()).unwrap();
    wl.order = String::new();
    fs::write(r.list_file(&w), wl.to_text()).unwrap();
    let mut s = open(&r);
    s.list_reorder(&w, &Place::Top, now).unwrap();
    assert_eq!(open(&r).lists[0].list.id, w);
}

#[test]
fn review_links_to_splits_only_a_dated_occurrence() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let g = s
        .create(
            None,
            NewTask {
                links: vec![crate::model::Link::new("day", "ev1@google.com")],
                ..task("g", None)
            },
            now,
        )
        .unwrap();
    let o = s
        .create(
            None,
            NewTask {
                links: vec![crate::model::Link::new("day", "ev1@2026-12-03")],
                ..task("o", None)
            },
            now,
        )
        .unwrap();
    assert_eq!(s.links_to("day", "ev1"), vec![o.clone()]);
    assert_eq!(s.links_to("day", "ev1@google.com"), vec![g]);
}

#[test]
fn review_a_corrupt_done_file_is_reported_and_set_aside() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    s.create(None, task("a", None), now).unwrap();
    fs::write(r.done_file(DEFAULT_LIST), "{oops").unwrap();
    fs::write(r.lists().join("tasks.done.json.bad"), "older").unwrap();
    let mut s = open(&r);
    s.load_done();
    assert!(s.problems.iter().any(|p| p.0 == r.done_file(DEFAULT_LIST)));
    s.create(None, task("b", None), now).unwrap();
    assert!(!r.done_file(DEFAULT_LIST).exists());
    // A fresh process finishing a repeat over a corrupt done file: it is set
    // aside in that write and the repeat moves on.
    let rule = Rule::daily();
    let rep = s
        .create(
            None,
            NewTask {
                title: "매일".into(),
                due: Some(Due::day(d(T0))),
                repeat: Some(Repeat::new(&rule, RepeatFrom::Due, None)),
                ..NewTask::default()
            },
            now,
        )
        .unwrap();
    fs::remove_file(r.lists().join("tasks.done.json.bad-1")).unwrap();
    fs::write(r.done_file(DEFAULT_LIST), "{oops").unwrap();
    let mut s = open(&r);
    assert!(s.done(&rep, Expect::Any, now).unwrap());
    assert_eq!(
        open(&r).get(&rep).unwrap().due,
        Some(Due::day(d("2026-12-04")))
    );
    assert_eq!(
        fs::read_to_string(r.lists().join("tasks.done.json.bad-1")).unwrap(),
        "{oops"
    );
    // The older .bad is kept; this one takes the next free name.
    assert_eq!(
        fs::read_to_string(r.lists().join("tasks.done.json.bad")).unwrap(),
        "older"
    );
    assert_eq!(
        fs::read_to_string(r.lists().join("tasks.done.json.bad-1")).unwrap(),
        "{oops"
    );
}

#[test]
fn review_a_read_only_ack_waits_and_the_others_go() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let w = s.list_add("업무", None, now).unwrap();
    let due = Due::at(d(T0), 15, 0);
    let a = s.create(None, reminded("기본", due, "-10m"), now).unwrap();
    let b = s
        .create(Some(&w), reminded("새 형식", due, "-10m"), now)
        .unwrap();
    let items = file_items(&r);
    let key = |id: &str| {
        let i = items.iter().find(|i| i.id.starts_with(id)).unwrap();
        rem::ack_key("todo", &i.id, &i.at)
    };
    let (ka, kb) = (key(&a), key(&b));
    let text = fs::read_to_string(r.list_file(&w))
        .unwrap()
        .replacen("\"v\": 1", "\"v\": 2", 1);
    fs::write(r.list_file(&w), text).unwrap();
    fs::create_dir_all(r.state.parent().unwrap().join("clock")).unwrap();
    fs::write(r.state.parent().unwrap().join("clock/device-id"), "pc1").unwrap();
    rem::save_acks(
        &r.reminders,
        "pc1",
        &[
            Ack {
                key: kb.clone(),
                state: "done".into(),
                when: 1,
                until: None,
            },
            Ack {
                key: ka.clone(),
                state: "done".into(),
                when: 2,
                until: None,
            },
        ],
    )
    .unwrap();
    let mut s = open(&r);
    assert_eq!(s.apply_acks(at(T0, 15, 0)).unwrap(), 1);
    assert!(open(&r).get(&a).unwrap().done);
    let rec = crate::acks::recorded(&r);
    assert!(rec.contains_key(&ka) && !rec.contains_key(&kb));
}

#[test]
fn review_a_same_size_change_in_one_mtime_tick_is_read_in_the_lock() {
    let (_t, r) = tmp();
    let mut a = open(&r);
    let now = at(T0, 9, 0);
    let x = a.create(None, task("xxxx", None), now).unwrap();
    let y = a.create(None, task("y", None), now).unwrap();
    // Another process: the same length, and the old mtime put back.
    let path = r.list_file(DEFAULT_LIST);
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let text = fs::read_to_string(&path)
        .unwrap()
        .replace("\"xxxx\"", "\"zzzz\"");
    fs::write(&path, &text).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    a.edit(
        &y,
        &Change {
            title: Some("y2".into()),
            ..Change::default()
        },
        now,
    )
    .unwrap();
    let s = open(&r);
    assert_eq!(s.get(&x).unwrap().title, "zzzz");
    assert_eq!(s.get(&y).unwrap().title, "y2");
}

#[test]
fn review_a_finished_task_moved_and_cut_short_shows_once() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let w = s.list_add("업무", None, now).unwrap();
    let id = s
        .create(None, task("끝남", None), at("2026-11-01", 9, 0))
        .unwrap();
    s.done(&id, Expect::Any, at("2026-11-01", 10, 0)).unwrap();
    s.create(None, task("x", None), now).unwrap();
    // It is in tasks.done.json; a move to 업무 wrote the new list, then stopped.
    let df = DoneFile::parse(&fs::read_to_string(r.done_file(DEFAULT_LIST)).unwrap()).unwrap();
    let mut t = df.items.iter().find(|t| t.id == id).unwrap().clone();
    t.updated = "2026-12-03T09:30:00+09:00".into();
    let mut wl = List::parse(&fs::read_to_string(r.list_file(&w)).unwrap()).unwrap();
    wl.items.push(t);
    fs::write(r.list_file(&w), wl.to_text()).unwrap();
    let s = Store::load_all(r.clone());
    assert_eq!(s.all_tasks().filter(|(_, _, t)| t.id == id).count(), 1);
    assert_eq!(
        s.find(&id).map(|(li, _)| s.lists[li].list.id.clone()),
        Some(w)
    );
}

#[test]
fn review_undone_finds_history_moved_by_another_process() {
    let (_t, r) = tmp();
    let mut a = open(&r);
    let now = at(T0, 9, 0);
    let w = a.list_add("업무", None, now).unwrap();
    let due = Due::day(d(T0));
    let id = a
        .create(
            None,
            NewTask {
                title: "매일".into(),
                due: Some(due),
                repeat: Some(Repeat::new(&Rule::daily(), RepeatFrom::Due, None)),
                ..NewTask::default()
            },
            now,
        )
        .unwrap();
    assert!(a.done(&id, Expect::Any, now).unwrap());
    let mut a = open(&r);
    let mut b = open(&r);
    b.move_to(&id, &w, at(T0, 10, 0)).unwrap();
    assert!(
        a.undone(&id, Expect::Due(Some(due)), at(T0, 11, 0))
            .unwrap()
    );
    assert_eq!(open(&r).get(&id).unwrap().due, Some(due));
}

// ------------------------------------------------------------ sync (TODO-SYNC-DESIGN §5, §7)

#[test]
fn purge_and_empty_trash_leave_records_and_expiry_does_not() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let a = s.create(None, task("a", None), now).unwrap();
    let b = s.create(None, task("b", None), now).unwrap();
    let c = s.create(None, task("c", None), now).unwrap();
    let w = s.list_add("work", None, now).unwrap();
    s.delete(&a, now).unwrap();
    s.purge(&a, now).unwrap(); // from the trash
    s.purge(&b, now).unwrap(); // live, for good
    s.delete(&c, now).unwrap();
    s.list_remove(&w, now).unwrap();
    s.empty_trash(now).unwrap();
    let p = crate::store::read_purged(&r);
    let keys: Vec<&str> = p.keys().map(String::as_str).collect();
    let mut want = vec![a.as_str(), b.as_str(), c.as_str()];
    let lw = format!("list:{w}");
    want.push(&lw);
    want.sort_unstable();
    assert_eq!(keys, want);
    // Not a trash item, not a problem.
    let s = open(&r);
    assert!(s.problems.is_empty() && s.trash.is_empty());
    // Records older than 30 days go at the next record.
    let mut s = open(&r);
    let later = now + 31 * crate::store::DAY_MS;
    let d = s.create(None, task("d", None), later).unwrap();
    s.purge(&d, later).unwrap();
    assert_eq!(crate::store::read_purged(&r).len(), 1);
    // The 30-day expiry of the trash records nothing.
    let e = s.create(None, task("e", None), later).unwrap();
    s.delete(&e, later).unwrap();
    s.create(None, task("f", None), later + 31 * crate::store::DAY_MS)
        .unwrap();
    assert!(!crate::store::read_purged(&r).contains_key(&e));
}

#[test]
fn local_documents_round_trip_and_apply_writes_only_changes() {
    use crate::merge::{decode, encode};
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at(T0, 9, 0);
    let a = s.create(None, task("a", None), now).unwrap();
    let b = s.create(None, task("b", None), now).unwrap();
    let w = s.list_add("work", None, now).unwrap();
    s.delete(&b, now).unwrap();
    s.list_remove(&w, now).unwrap();
    let docs = Store::read_sync(&r, std::time::Duration::from_secs(1)).unwrap();
    let d = decode(&docs.docs);
    assert!(d.frozen.is_empty() && !d.trash_frozen);
    assert_eq!(d.snap.lists.len(), 2);
    assert!(d.snap.lists[&w].deleted.is_some());
    assert!(d.snap.trash.contains_key(&b));
    // The same data back: nothing written.
    let before = mtimes(&r.todo);
    let after = encode(&d.snap);
    let frozen = std::collections::BTreeSet::default();
    let mut backups = Vec::new();
    let again = Store::apply_sync(
        &r,
        std::time::Duration::from_secs(1),
        &crate::sync::Apply {
            before: &docs,
            after: &after,
            frozen: &frozen,
            aside: &[],
            now,
        },
        &mut |p, _| {
            backups.push(p.to_path_buf());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(mtimes(&r.todo), before);
    assert_eq!(backups.len(), 0);
    assert_eq!(again.files, docs.files);
    // Restore the list, retitle a, empty the trash: backed up, then written.
    let mut snap = d.snap.clone();
    snap.lists.get_mut(&w).unwrap().deleted = None;
    snap.lists.get_mut("tasks").unwrap().list.items[0].title = "a2".into();
    snap.trash.clear();
    let after = encode(&snap);
    Store::apply_sync(
        &r,
        std::time::Duration::from_secs(1),
        &crate::sync::Apply {
            before: &again,
            after: &after,
            frozen: &frozen,
            aside: &[("x.json".into(), "{}".into())],
            now,
        },
        &mut |p, _| {
            backups.push(p.to_path_buf());
            Ok(())
        },
    )
    .unwrap();
    let s = open(&r);
    assert!(s.list(&w).is_some() && s.trash_lists.is_empty() && s.trash.is_empty());
    assert_eq!(s.get(&a).unwrap().title, "a2");
    assert!(r.trash().join("conflicts/x.json").exists());
    assert_eq!(backups.len(), 4, "{backups:?}"); // tasks.json, b's trash file, the list folder's two files
    // An app saved meanwhile: refused.
    let stale = again;
    let mut s = open(&r);
    s.create(None, task("c", None), now).unwrap();
    let e = Store::apply_sync(
        &r,
        std::time::Duration::from_secs(1),
        &crate::sync::Apply {
            before: &stale,
            after: &after,
            frozen: &frozen,
            aside: &[],
            now,
        },
        &mut |_, _| Ok(()),
    );
    assert!(matches!(e, Err(WriteError::Changed(_))));
}

#[test]
fn create_with_id_uses_the_id_once() {
    let (_t, r) = tmp();
    let mut s = open(&r);
    let now = at("2026-12-03", 9, 0);
    let id = s
        .create_with_id(
            None,
            "GT0123456789ABCDEFGHJKMNPQ",
            task("from Tasks", None),
            now,
        )
        .unwrap();
    assert_eq!(id, "GT0123456789ABCDEFGHJKMNPQ");
    assert_eq!(s.get(&id).unwrap().title, "from Tasks");
    // Taken (open, then in the trash), or not a file name: refused.
    assert!(matches!(
        s.create_with_id(None, &id, task("again", None), now),
        Err(WriteError::Usage(_))
    ));
    s.delete(&id, now).unwrap();
    assert!(matches!(
        s.create_with_id(None, &id, task("again", None), now),
        Err(WriteError::Usage(_))
    ));
    assert!(matches!(
        s.create_with_id(None, "../x", task("bad", None), now),
        Err(WriteError::Usage(_))
    ));
    let mut s2 = open(&r);
    assert!(s2.get(&id).is_none() && s2.trash.iter().any(|t| t.task.id == id));
    assert!(s2.create(None, task("plain", None), now).is_ok());
}
