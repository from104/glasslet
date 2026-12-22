//! Subtasks, sort orders and the starred view (tree.rs).

use crate::model::Task;
use crate::ops::{Expect, NewTask, Place};
use crate::store::{DAY_MS, DEFAULT_LIST};
use crate::tests::{Bed, dued, t, task};
use crate::tree::{Shown, Sort, cross_drop, drop_target};
use crate::views::View;

fn sub(title: &str, parent: &str) -> NewTask {
    NewTask {
        parent: Some(parent.into()),
        ..task(title)
    }
}
/// The default list as shown, a subtask with a "-".
fn shown(s: &Bed) -> String {
    sorted(s, Sort::Mine)
}
fn sorted(s: &Bed, sort: Sort) -> String {
    let (open, _) = s.list_rows(DEFAULT_LIST);
    let rows = s.tree(&open, sort).into_iter().map(|r| {
        let title = &s.task_of(r.row).unwrap().title;
        format!("{}{title}", if r.sub { "-" } else { "" })
    });
    rows.collect::<Vec<_>>().join(" ")
}

#[test]
fn subtasks_indent_outdent_and_steps() {
    let mut bed = Bed::new();
    let c = bed.add(task("C"));
    let b = bed.add(task("B"));
    let a = bed.add(task("A")); // new tasks go to the top
    assert!(!bed.indent(&a, t(9)).unwrap(), "first: nothing above");
    assert!(bed.indent(&b, t(9)).unwrap());
    assert!(bed.indent(&c, t(9)).unwrap());
    assert_eq!(shown(&bed), "A -B -C");
    assert!(!bed.indent(&c, t(9)).unwrap(), "a subtask stays one level");
    assert!(bed.create(None, sub("deep", &c), t(9)).is_err());
    assert!(bed.move_step(&c, true, t(9)).unwrap());
    assert_eq!(shown(&bed.again()), "A -C -B");
    assert!(!bed.move_step(&c, true, t(9)).unwrap(), "first of its own");
    assert!(bed.outdent(&c, t(9)).unwrap());
    assert!(!bed.outdent(&c, t(9)).unwrap());
    assert_eq!(shown(&bed), "A -B C");
    // Indenting a parent brings its subtasks along, one level.
    let d = bed.add(task("D"));
    bed.set_parent(&a, Some(&d), &Place::Top, t(9)).unwrap();
    assert_eq!(shown(&bed), "D -A -B C");
    // A parent that is not there (a sync, a hand edit) reads as top level.
    bed.change_file(DEFAULT_LIST, |l| l.items.retain(|t| t.id != d));
    assert_eq!(shown(&bed.again()), "A C B");
}

#[test]
fn deleting_moving_a_parent_takes_its_subtasks() {
    let mut s = Bed::new();
    let a = s.add(task("A"));
    let a1 = s.add(sub("a1", &a));
    let a2 = s.add(sub("a2", &a));
    // Move to another list: they go along and stay subtasks.
    let other = s.new_list("Other");
    s.move_to(&a, &other, t(9)).unwrap();
    assert_eq!(s.list_of(&a1).unwrap().id, other);
    assert_eq!(s.parent_of(&a1), Some(a.clone()));
    // A subtask moved alone is top level there.
    s.move_to(&a1, DEFAULT_LIST, t(9)).unwrap();
    assert_eq!(s.parent_of(&a1), None);
    s.delete(&a, t(9)).unwrap();
    assert!(s.trash.iter().any(|t| t.task.id == a2));
    assert!(s.find(&a2).is_none() && s.find(&a1).is_some());
}

#[test]
fn sorts_and_starred_view() {
    let mut s = Bed::new();
    let x = s.add(task("x"));
    s.add(dued("Y", "2026-01-01"));
    s.add(dued("z", "2026-01-02"));
    s.set_star(&x, true, t(9)).unwrap();
    for (sort, want) in [
        (Sort::Mine, "z Y x"),
        (Sort::Date, "Y z x"),
        (Sort::Starred, "x z Y"),
        (Sort::Title, "x Y z"),
    ] {
        assert_eq!(sorted(&s, sort), want);
    }
    let g = s.view(View::Starred, t(9), 0);
    assert_eq!(s.titles(&g[0].rows), "x");
    // #18: by instant, not by text: 09:00-05:00 is 14:00 UTC, newer than 12:00+00:00.
    let made = |created: &str| Task {
        created: created.into(),
        ..Task::default()
    };
    let newer = made("2026-12-06T09:00:00-05:00");
    let older = made("2026-12-06T12:00:00+00:00");
    assert!(Sort::Recent.cmp(&newer, &older).is_lt(), "newest first");
}

/// Rows as shown: (id, parent or "").
fn rows<const N: usize>(rows: [(&str, &str); N]) -> [Shown; N] {
    rows.map(|(id, parent)| Shown {
        id: id.into(),
        parent: (!parent.is_empty()).then(|| parent.into()),
    })
}

#[test]
fn drop_in_its_own_list() {
    let rows = rows([("A", ""), ("a1", "A"), ("a2", "A"), ("B", ""), ("C", "")]);
    let after = |id: &str| Place::After(id.into());
    for (id, gap, dx, want) in [
        // C up between A's subtasks; the same gap dragged left: top level after A.
        ("C", 2, 0.0, Some(("A", Place::Before("a2".into())))),
        ("C", 2, -30.0, Some(("", after("A")))),
        // C stays put but goes under B; not moved at all: nothing.
        ("C", 4, 30.0, Some(("B", Place::Top))),
        ("C", 4, 0.0, None),
        ("B", 0, 0.0, Some(("", Place::Top))),
        // a2 dragged left in place: out to the top level.
        ("a2", 2, -30.0, Some(("", after("A")))),
        // A parent never becomes a subtask (one level).
        ("A", 3, 30.0, Some(("", after("C")))),
        // After the last subtask, no sideways move: stays in A.
        ("B", 3, 0.0, Some(("A", after("a2")))),
    ] {
        let want = want.map(|(p, place)| ((!p.is_empty()).then(|| p.to_string()), place));
        assert_eq!(drop_target(&rows, id, gap, dx), want, "{id} {gap} {dx}");
    }
}

#[test]
fn drop_in_another_list_lands_among_the_top_level() {
    // Rows 46 high from y 4.
    let mut top = 4.0 - 46.0;
    let rows = rows([("A", ""), ("a1", "A"), ("a2", "A"), ("B", "")]).map(|row| {
        top += 46.0;
        (row, top, 46.0)
    });
    // Above A's middle; over its subtasks (the line goes under them); below B.
    for (y, place, line) in [
        (10.0, Place::Top, 4.0),
        (100.0, Place::After("A".into()), 142.0),
        (400.0, Place::After("B".into()), 188.0),
    ] {
        assert_eq!(cross_drop(&rows, y), (place, line));
    }
    assert_eq!(cross_drop(&[], 300.0), (Place::Top, 4.0));
}

// ------------------------------------------------- agy review (2026-12-06)

#[test]
fn a_first_subtask_never_numbers_the_whole_list_again() {
    // #10: keys are compared among siblings; a first subtask's key may equal a top-level key.
    let mut s = Bed::new();
    let a = s.add(task("a"));
    let b = s.add(task("b"));
    let order = |s: &Bed| [&a, &b].map(|id| s.get(id).unwrap().order.clone());
    let before = order(&s);
    s.add(sub("a1", &a));
    s.add(sub("b1", &b));
    assert_eq!(order(&s), before, "top-level keys untouched");
    assert_eq!(shown(&s), "b -b1 a -a1");
}

#[test]
fn a_finished_task_takes_no_subtasks_and_a_reopened_subtask_reopens_its_parent() {
    // #13
    let mut bed = Bed::new();
    let p = bed.add(task("p"));
    let c = bed.add(sub("c", &p));
    let q = bed.add(task("q"));
    bed.finish(&p, t(9));
    assert!(bed.get(&c).unwrap().done, "cascade");
    assert!(bed.create(None, sub("x", &p), t(9)).is_err());
    let e = bed.set_parent(&q, Some(&p), &Place::Bottom, t(9));
    assert!(e.is_err());
    assert!(bed.undone(&c, Expect::Any, t(9)).unwrap());
    assert_eq!(shown(&bed), "q p -c", "the parent opens too");
}

#[test]
fn clear_finished_takes_finished_subtasks_once_and_leaves_open_ones() {
    // agy 2차 #7: a finished parent listed before its finished subtask made
    // the subtask's delete fail (the parent took it); an open subtask of a
    // finished parent went to the trash unasked.
    let mut s = Bed::new();
    let p = s.add(task("P"));
    s.add(sub("C", &p));
    let q = s.add(task("Q"));
    let d = s.add(sub("D", &q));
    s.finish(&p, t(9));
    s.finish(&q, t(9));
    // D open again under its finished parent (as a sync can leave it).
    s.change_file(DEFAULT_LIST, |l| {
        l.items.iter_mut().find(|t| t.id == d).unwrap().done = false;
    });
    let mut s = s.again();
    assert_eq!(s.clear_finished(DEFAULT_LIST, t(9)).unwrap(), 3);
    let s = s.again();
    let left: Vec<&Task> = s.all_tasks().map(|(_, _, t)| t).collect();
    assert_eq!((left.len(), &left[0].id), (1, &d));
    assert!(!left[0].done && left[0].parent.is_none());
    assert_eq!(s.trash.len(), 3);
}

#[test]
fn a_list_merged_into_another_keeps_order_subtasks_and_finished_ones() {
    let mut s = Bed::new();
    s.add(task("K"));
    let w = s.new_list("Work");
    let mut add = |new| s.create(Some(&w), new, t(9)).unwrap();
    add(task("B"));
    let a = add(task("A"));
    add(sub("a1", &a));
    let a2 = add(sub("a2", &a));
    let d = add(task("D"));
    s.finish(&a2, t(9));
    s.finish(&d, t(9));
    // Long finished: in the .done.json.
    let later = t(9) + 30 * DAY_MS;
    assert_eq!(s.list_merge(&w, DEFAULT_LIST, later).unwrap(), 5);
    assert!(s.list_merge(&w, &w, later).is_err());
    let s = s.again_all();
    assert_eq!(shown(&s), "K A -a1 B");
    assert_eq!(
        s.parent_of(&a2),
        Some(a),
        "a finished subtask stays under it"
    );
    assert_eq!(s.list_of(&d).unwrap().id, DEFAULT_LIST);
    assert_eq!(s.list(&w).unwrap().items.len(), 0);
}
