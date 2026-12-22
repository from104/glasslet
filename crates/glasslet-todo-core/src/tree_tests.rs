//! Subtasks, sort orders and the starred view (tree.rs).

use std::fs;
use std::path::PathBuf;

use serde_json::json;

use crate::model::Task;
use crate::ops::{Expect, NewTask, Place};
use crate::store::{At, Roots, Store};
use crate::tree::Sort;
use crate::views::View;

struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn tmp() -> (Tmp, Store) {
    let p = std::env::temp_dir().join(format!("glasslet-todo-tree-{}", glasslet_shell::id::new()));
    fs::create_dir_all(&p).unwrap();
    let mut s = Store::load(Roots::under(&p));
    s.zone = crate::time::Zone::named("Asia/Seoul").unwrap();
    (Tmp(p), s)
}
fn reload(t: &Tmp) -> Store {
    let mut s = Store::load(Roots::under(&t.0));
    s.zone = crate::time::Zone::named("Asia/Seoul").unwrap();
    s
}
const NOW: i64 = 1_780_000_000_000;
fn add(s: &mut Store, title: &str, parent: Option<&str>) -> String {
    s.create(
        None,
        NewTask {
            title: title.into(),
            parent: parent.map(str::to_string),
            ..NewTask::default()
        },
        NOW,
    )
    .unwrap()
}
/// The default list as shown: (title, is subtask).
fn shown(s: &Store) -> Vec<(String, bool)> {
    let (open, _) = s.list_rows(crate::store::DEFAULT_LIST);
    s.tree(&open, Sort::Mine)
        .into_iter()
        .map(|r| (s.task_of(r.row).unwrap().title.clone(), r.sub))
        .collect()
}
fn names(v: &[(&str, bool)]) -> Vec<(String, bool)> {
    v.iter().map(|(t, b)| (t.to_string(), *b)).collect()
}

#[test]
fn parent_reads_writes_and_stays_out_when_none() {
    let t = Task::from_json(&json!({"id": "a", "title": "x", "parent": "p"})).unwrap();
    assert_eq!(t.parent.as_deref(), Some("p"));
    assert_eq!(t.to_json()["parent"], json!("p"));
    let t = Task::from_json(&json!({"id": "a", "title": "x"})).unwrap();
    assert!(t.parent.is_none());
    assert!(
        t.to_json().get("parent").is_none(),
        "no key when top level: older files stay byte-equal"
    );
    // Its own id or empty: none.
    assert!(
        Task::from_json(&json!({"id": "a", "title": "x", "parent": "a"}))
            .unwrap()
            .parent
            .is_none()
    );
    assert!(
        Task::from_json(&json!({"id": "a", "title": "x", "parent": ""}))
            .unwrap()
            .parent
            .is_none()
    );
}

#[test]
fn subtasks_show_under_their_parent_in_hand_order() {
    let (tp, mut s) = tmp();
    let b = add(&mut s, "B", None);
    let a = add(&mut s, "A", None); // new tasks go to the top
    add(&mut s, "a1", Some(&a));
    add(&mut s, "a2", Some(&a));
    add(&mut s, "b1", Some(&b));
    assert_eq!(
        shown(&s),
        names(&[
            ("A", false),
            ("a1", true),
            ("a2", true),
            ("B", false),
            ("b1", true)
        ])
    );
    // Read back from disk the same.
    let s2 = reload(&tp);
    assert_eq!(shown(&s2), shown(&s));
    // One level only.
    let a1 = s.children_of(&a)[0].clone();
    assert!(
        s.create(
            None,
            NewTask {
                title: "deep".into(),
                parent: Some(a1.clone()),
                ..NewTask::default()
            },
            NOW
        )
        .is_err()
    );
    assert!(s.set_parent(&b, Some(&a1), &Place::Bottom, NOW).is_err());
}

#[test]
fn indent_outdent_and_steps() {
    let (_t, mut s) = tmp();
    let third = add(&mut s, "C", None);
    let second = add(&mut s, "B", None);
    let first = add(&mut s, "A", None);
    assert!(!s.indent(&first, NOW).unwrap(), "first: nothing above");
    assert!(s.indent(&second, NOW).unwrap());
    assert!(s.indent(&third, NOW).unwrap());
    assert_eq!(shown(&s), names(&[("A", false), ("B", true), ("C", true)]));
    assert!(!s.indent(&third, NOW).unwrap(), "a subtask stays one level");
    assert!(s.move_step(&third, true, NOW).unwrap());
    assert_eq!(shown(&s), names(&[("A", false), ("C", true), ("B", true)]));
    assert!(
        !s.move_step(&third, true, NOW).unwrap(),
        "first of its siblings"
    );
    assert!(s.outdent(&third, NOW).unwrap());
    assert_eq!(shown(&s), names(&[("A", false), ("B", true), ("C", false)]));
    assert!(!s.outdent(&third, NOW).unwrap());
    // Indenting a parent brings its subtasks along, one level.
    let d = add(&mut s, "D", None);
    assert!(s.move_step(&d, false, NOW).unwrap());
    assert_eq!(
        shown(&s),
        names(&[("A", false), ("B", true), ("D", false), ("C", false)])
    );
    assert!(s.indent(&third, NOW).unwrap());
    s.set_parent(&first, Some(&d), &Place::Top, NOW).unwrap();
    assert_eq!(
        shown(&s),
        names(&[("D", false), ("A", true), ("B", true), ("C", true)])
    );
}

#[test]
fn finishing_deleting_moving_a_parent_takes_its_subtasks() {
    let (_t, mut s) = tmp();
    let a = add(&mut s, "A", None);
    let a1 = add(&mut s, "a1", Some(&a));
    let a2 = add(&mut s, "a2", Some(&a));
    // Finish: subtasks finish too.
    assert!(s.done(&a, Expect::Any, NOW).unwrap());
    for id in [&a1, &a2] {
        let (li, at) = s.find(id).unwrap();
        assert!(s.task(li, at).unwrap().done);
    }
    s.undone(&a, Expect::Any, NOW).unwrap();
    s.undone(&a1, Expect::Any, NOW).unwrap();
    // Move to another list: they go along and stay subtasks.
    let other = s.list_add("Other", None, NOW).unwrap();
    s.move_to(&a, &other, NOW).unwrap();
    assert_eq!(s.list_of(&a1).unwrap().id, other);
    assert_eq!(s.parent_of(&a1).as_deref(), Some(a.as_str()));
    // A subtask moved alone is top level there.
    s.move_to(&a1, crate::store::DEFAULT_LIST, NOW).unwrap();
    assert!(s.parent_of(&a1).is_none());
    // Delete: subtasks to the trash with it.
    s.delete(&a, NOW).unwrap();
    assert!(s.find(&a2).is_none());
    assert!(s.trash.iter().any(|t| t.task.id == a2));
}

#[test]
fn a_parent_that_is_not_there_reads_as_top_level() {
    let (_t, mut s) = tmp();
    let a = add(&mut s, "A", None);
    let li = s.list_index(crate::store::DEFAULT_LIST).unwrap();
    s.lists[li]
        .list
        .items
        .iter_mut()
        .find(|t| t.id == a)
        .unwrap()
        .parent = Some("gone".into());
    assert_eq!(shown(&s), names(&[("A", false)]));
    assert!(s.parent_of(&a).is_none());
}

#[test]
fn sorts_and_starred_view() {
    let (_t, mut s) = tmp();
    let task_x = add(&mut s, "x", None);
    let y = add(&mut s, "y", None);
    let z = add(&mut s, "z", None);
    s.set_star(&task_x, true, NOW).unwrap();
    s.edit(
        &z,
        &crate::ops::Change {
            due: Some(crate::time::Due::parse("2026-01-02")),
            ..Default::default()
        },
        NOW,
    )
    .unwrap();
    s.edit(
        &y,
        &crate::ops::Change {
            due: Some(crate::time::Due::parse("2026-01-01")),
            ..Default::default()
        },
        NOW,
    )
    .unwrap();
    let (open, _) = s.list_rows(crate::store::DEFAULT_LIST);
    let order = |sort: Sort| -> Vec<String> {
        s.tree(&open, sort)
            .into_iter()
            .map(|roots| s.task_of(roots.row).unwrap().title.clone())
            .collect()
    };
    assert_eq!(order(Sort::Mine), ["z", "y", "x"]);
    assert_eq!(order(Sort::Date), ["y", "z", "x"]);
    assert_eq!(order(Sort::Starred), ["x", "z", "y"]);
    for v in Sort::ALL {
        assert_eq!(Sort::parse(v.name()), Some(v));
    }
    let g = s.view(View::Starred, NOW, 0);
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].rows.len(), 1);
    assert_eq!(s.task_of(g[0].rows[0]).unwrap().id, task_x);
    assert_eq!(View::parse("starred"), Some(View::Starred));
    let _ = At::Open(0);
}

#[test]
fn drop_maths() {
    use crate::tree::{Shown, drop_target};
    let r = |id: &str, p: Option<&str>| Shown {
        id: id.into(),
        parent: p.map(str::to_string),
    };
    // A, a1, a2, B, C
    let rows = vec![
        r("A", None),
        r("a1", Some("A")),
        r("a2", Some("A")),
        r("B", None),
        r("C", None),
    ];
    // C up between A's subtasks: a subtask of A before a2.
    assert_eq!(
        drop_target(&rows, "C", 2, 0.0),
        Some((Some("A".into()), Place::Before("a2".into())))
    );
    // Same gap dragged left: top level after A.
    assert_eq!(
        drop_target(&rows, "C", 2, -30.0),
        Some((None, Place::After("A".into())))
    );
    // Right of B (C stays put but goes under B).
    assert_eq!(
        drop_target(&rows, "C", 4, 30.0),
        Some((Some("B".into()), Place::Top))
    );
    // Where it is: nothing.
    assert_eq!(drop_target(&rows, "C", 4, 0.0), None);
    // To the very top.
    assert_eq!(drop_target(&rows, "B", 0, 0.0), Some((None, Place::Top)));
    // a2 dragged left in place: out to the top level after A.
    assert_eq!(
        drop_target(&rows, "a2", 2, -30.0),
        Some((None, Place::After("A".into())))
    );
    // A parent never becomes a subtask (one level).
    assert_eq!(
        drop_target(&rows, "A", 3, 30.0),
        Some((None, Place::After("C".into())))
    );
    // After the last subtask, no sideways move: stays in A.
    assert_eq!(
        drop_target(&rows, "B", 3, 0.0),
        Some((Some("A".into()), Place::After("a2".into())))
    );
}

// ------------------------------------------------- agy review (2026-12-06)

#[test]
fn a_first_subtask_never_numbers_the_whole_list_again() {
    // #10: keys are compared among siblings; a first subtask's key may equal a top-level key.
    let (_t, mut s) = tmp();
    let a = add(&mut s, "a", None);
    let b = add(&mut s, "b", None);
    let before: Vec<String> = [&a, &b]
        .iter()
        .map(|i| s.get(i).unwrap().order.clone())
        .collect();
    add(&mut s, "a1", Some(&a));
    add(&mut s, "b1", Some(&b));
    let s = s;
    let after: Vec<String> = [&a, &b]
        .iter()
        .map(|i| s.get(i).unwrap().order.clone())
        .collect();
    assert_eq!(before, after, "top-level keys untouched");
    assert_eq!(
        shown(&s),
        names(&[("b", false), ("b1", true), ("a", false), ("a1", true)])
    );
}

#[test]
fn purging_a_live_parent_purges_its_subtasks_and_records_them() {
    // #9: none left in the trash unrecorded.
    let (t, mut s) = tmp();
    let p = add(&mut s, "p", None);
    let c1 = add(&mut s, "c1", Some(&p));
    let c2 = add(&mut s, "c2", Some(&p));
    s.purge(&p, NOW).unwrap();
    let s = reload(&t);
    assert!(
        s.trash.is_empty(),
        "{:?}",
        s.trash.iter().map(|x| &x.task.title).collect::<Vec<_>>()
    );
    let purged = crate::store::read_purged(&Roots::under(&t.0));
    for id in [&p, &c1, &c2] {
        assert!(purged.contains_key(id.as_str()), "{id} recorded");
    }
}

#[test]
fn a_finished_task_takes_no_subtasks_and_a_reopened_subtask_reopens_its_parent() {
    // #13
    let (_t, mut s) = tmp();
    let p = add(&mut s, "p", None);
    let c = add(&mut s, "c", Some(&p));
    let q = add(&mut s, "q", None);
    s.done(&p, Expect::Any, NOW).unwrap();
    assert!(s.get(&c).unwrap().done, "cascade");
    assert!(
        s.create(
            None,
            NewTask {
                title: "x".into(),
                parent: Some(p.clone()),
                ..NewTask::default()
            },
            NOW
        )
        .is_err()
    );
    assert!(s.set_parent(&q, Some(&p), &Place::Bottom, NOW).is_err());
    assert!(s.undone(&c, Expect::Any, NOW).unwrap());
    assert!(!s.get(&p).unwrap().done, "the parent opens too");
    assert_eq!(s.parent_of(&c).as_deref(), Some(p.as_str()));
    assert_eq!(shown(&s), names(&[("q", false), ("p", false), ("c", true)]));
}

#[test]
fn recent_sorts_by_instant_not_by_text() {
    // #18: 09:00-05:00 is 14:00 UTC, newer than 12:00+00:00.
    let mk = |id: &str, created: &str| Task {
        id: id.into(),
        created: created.into(),
        ..Task::default()
    };
    let newer = mk("A", "2026-12-06T09:00:00-05:00");
    let older = mk("B", "2026-12-06T12:00:00+00:00");
    assert_eq!(
        Sort::Recent.cmp(&newer, &older),
        std::cmp::Ordering::Less,
        "newest first"
    );
}

#[test]
fn title_sort_ignores_case_then_keeps_hand_order() {
    let mk = |id: &str, title: &str, order: &str| Task {
        id: id.into(),
        title: title.into(),
        order: order.into(),
        ..Task::default()
    };
    let (a, b, b2) = (
        mk("1", "apple", "c"),
        mk("2", "Banana", "a"),
        mk("3", "banana", "b"),
    );
    assert_eq!(Sort::Title.cmp(&a, &b), std::cmp::Ordering::Less);
    assert_eq!(
        Sort::Title.cmp(&b, &b2),
        std::cmp::Ordering::Less,
        "same title: hand order"
    );
    assert_eq!(Sort::parse("title"), Some(Sort::Title));
}

#[test]
fn a_list_with_a_given_id_and_the_default_list_with_a_name() {
    let (_t, mut s) = tmp();
    assert_eq!(s.list_add_with_id("GL1", "Work", NOW).unwrap(), "GL1");
    assert!(
        s.list(crate::store::DEFAULT_LIST).is_none(),
        "the default list stays unmade"
    );
    assert!(s.list_add_with_id("GL1", "Again", NOW).is_err());
    s.list_add_with_id(crate::store::DEFAULT_LIST, "My Tasks", NOW)
        .unwrap();
    assert_eq!(s.list(crate::store::DEFAULT_LIST).unwrap().name, "My Tasks");
    assert_ne!(
        s.default_name, "My Tasks",
        "the name for later is not changed"
    );
}

#[test]
fn clear_finished_takes_finished_subtasks_once_and_leaves_open_ones() {
    // agy 2차 #7: a finished parent listed before its finished subtask made
    // the subtask's delete fail (the parent took it); an open subtask of a
    // finished parent went to the trash unasked.
    let (t, mut store) = tmp();
    let parent = add(&mut store, "P", None);
    let c = add(&mut store, "C", Some(&parent));
    let other_parent = add(&mut store, "Q", None);
    let done = add(&mut store, "D", Some(&other_parent));
    store.done(&parent, Expect::Any, NOW).unwrap();
    store.done(&other_parent, Expect::Any, NOW).unwrap();
    assert!(store.get(&c).unwrap().done);
    // D open again under its finished parent (as a sync can leave it).
    for e in &mut store.lists {
        if let Some(hit) = e.list.items.iter_mut().find(|hit| hit.id == done) {
            hit.done = false;
        }
    }
    let li = store.list_index(crate::store::DEFAULT_LIST).unwrap();
    let ids = Store::finished_in(&store, li);
    assert!(
        ids.iter().position(|i| *i == c) < ids.iter().position(|i| *i == parent),
        "subtasks first: {ids:?}"
    );
    assert_eq!(
        store
            .clear_finished(crate::store::DEFAULT_LIST, NOW)
            .unwrap(),
        3
    );
    let store = reload(&t);
    assert!(
        store.get(&parent).is_none()
            && store.get(&c).is_none()
            && store.get(&other_parent).is_none()
    );
    let dt = store.get(&done).unwrap();
    assert!(!dt.done && dt.parent.is_none());
    assert_eq!(store.trash.len(), 3);
}

#[test]
fn a_list_merged_into_another_keeps_order_subtasks_and_finished_ones() {
    let (tp, mut store) = tmp();
    add(&mut store, "K", None);
    let w = store.list_add("Work", None, NOW).unwrap();
    let mk = |store: &mut Store, t: &str, p: Option<&str>| {
        store
            .create(
                Some(&w),
                NewTask {
                    title: t.into(),
                    parent: p.map(str::to_string),
                    ..NewTask::default()
                },
                NOW,
            )
            .unwrap()
    };
    let second = mk(&mut store, "B", None);
    let first = mk(&mut store, "A", None);
    mk(&mut store, "a1", Some(&first));
    let a2 = mk(&mut store, "a2", Some(&first));
    let d = mk(&mut store, "D", None);
    store.done(&a2, Expect::Any, NOW).unwrap();
    store.done(&d, Expect::Any, NOW).unwrap();
    let _ = second;
    assert_eq!(
        store.parent_of(&a2).as_deref(),
        Some(first.as_str()),
        "before"
    );
    // Long finished: in the .done.json.
    let n = store
        .list_merge(&w, crate::store::DEFAULT_LIST, NOW + 30 * 86_400_000)
        .unwrap();
    assert_eq!(n, 5);
    let mut s2 = reload(&tp);
    let li = s2.list_index(crate::store::DEFAULT_LIST).unwrap();
    s2.ensure_done(li);
    let (open, _) = s2.list_rows(crate::store::DEFAULT_LIST);
    let shown: Vec<(String, bool)> = s2
        .tree(&open, Sort::Mine)
        .into_iter()
        .map(|roots| (s2.task_of(roots.row).unwrap().title.clone(), roots.sub))
        .collect();
    assert_eq!(
        shown,
        names(&[("K", false), ("A", false), ("a1", true), ("B", false)])
    );
    assert_eq!(
        s2.parent_of(&a2).as_deref(),
        Some(first.as_str()),
        "a finished subtask stays under its parent"
    );
    assert_eq!(s2.list_of(&d).unwrap().id, crate::store::DEFAULT_LIST);
    assert_eq!(s2.list(&w).unwrap().items.len(), 0);
    assert!(matches!(s2.find(&d), Some((_, At::Open(_) | At::Done(_)))));
    assert!(store.list_merge(&w, &w, NOW).is_err());
}

#[test]
fn board_column_under_a_drag() {
    use crate::tree::column_at;
    // Three columns of 310: a short move stays, half a column goes over.
    assert_eq!(column_at(1, 0.0, 310.0, 3), 1);
    assert_eq!(column_at(1, 150.0, 310.0, 3), 1);
    assert_eq!(column_at(1, 160.0, 310.0, 3), 2);
    assert_eq!(column_at(1, -160.0, 310.0, 3), 0);
    // Past the ends: the first or last column.
    assert_eq!(column_at(0, -900.0, 310.0, 3), 0);
    assert_eq!(column_at(2, 900.0, 310.0, 3), 2);
    assert_eq!(column_at(0, 5.0, 310.0, 0), 0);
}

#[test]
fn cross_list_drop_lands_among_the_top_level() {
    use crate::tree::{Shown, cross_drop};
    let s = |id: &str, p: Option<&str>| Shown {
        id: id.into(),
        parent: p.map(Into::into),
    };
    // A (with subtasks a1 a2), then B; rows 46 high from y 4.
    let rows = vec![
        (s("A", None), 4.0, 46.0),
        (s("a1", Some("A")), 50.0, 46.0),
        (s("a2", Some("A")), 96.0, 46.0),
        (s("B", None), 142.0, 46.0),
    ];
    // Above A's middle: the top.
    assert_eq!(cross_drop(&rows, 10.0), (Place::Top, 4.0));
    // Over A's subtasks: after A, the line under its subtasks.
    assert_eq!(cross_drop(&rows, 100.0), (Place::After("A".into()), 142.0));
    // Below B: after B.
    assert_eq!(cross_drop(&rows, 400.0), (Place::After("B".into()), 188.0));
    // An empty list: the top.
    assert_eq!(cross_drop(&[], 300.0), (Place::Top, 4.0));
}
