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
    s.create(None, NewTask { title: title.into(), parent: parent.map(str::to_string), ..NewTask::default() }, NOW).unwrap()
}
/// The default list as shown: (title, is subtask).
fn shown(s: &Store) -> Vec<(String, bool)> {
    let (open, _) = s.list_rows(crate::store::DEFAULT_LIST);
    s.tree(&open, Sort::Mine).into_iter().map(|r| (s.task_of(r.row).unwrap().title.clone(), r.sub)).collect()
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
    assert!(t.to_json().get("parent").is_none(), "no key when top level: older files stay byte-equal");
    // Its own id or empty: none.
    assert!(Task::from_json(&json!({"id": "a", "title": "x", "parent": "a"})).unwrap().parent.is_none());
    assert!(Task::from_json(&json!({"id": "a", "title": "x", "parent": ""})).unwrap().parent.is_none());
}

#[test]
fn subtasks_show_under_their_parent_in_hand_order() {
    let (tp, mut s) = tmp();
    let b = add(&mut s, "B", None);
    let a = add(&mut s, "A", None); // new tasks go to the top
    add(&mut s, "a1", Some(&a));
    add(&mut s, "a2", Some(&a));
    add(&mut s, "b1", Some(&b));
    assert_eq!(shown(&s), names(&[("A", false), ("a1", true), ("a2", true), ("B", false), ("b1", true)]));
    // Read back from disk the same.
    let s2 = reload(&tp);
    assert_eq!(shown(&s2), shown(&s));
    // One level only.
    let a1 = s.children_of(&a)[0].clone();
    assert!(s.create(None, NewTask { title: "deep".into(), parent: Some(a1.clone()), ..NewTask::default() }, NOW).is_err());
    assert!(s.set_parent(&b, Some(&a1), Place::Bottom, NOW).is_err());
}

#[test]
fn indent_outdent_and_steps() {
    let (_t, mut s) = tmp();
    let c = add(&mut s, "C", None);
    let b = add(&mut s, "B", None);
    let a = add(&mut s, "A", None);
    assert!(!s.indent(&a, NOW).unwrap(), "first: nothing above");
    assert!(s.indent(&b, NOW).unwrap());
    assert!(s.indent(&c, NOW).unwrap());
    assert_eq!(shown(&s), names(&[("A", false), ("B", true), ("C", true)]));
    assert!(!s.indent(&c, NOW).unwrap(), "a subtask stays one level");
    assert!(s.move_step(&c, true, NOW).unwrap());
    assert_eq!(shown(&s), names(&[("A", false), ("C", true), ("B", true)]));
    assert!(!s.move_step(&c, true, NOW).unwrap(), "first of its siblings");
    assert!(s.outdent(&c, NOW).unwrap());
    assert_eq!(shown(&s), names(&[("A", false), ("B", true), ("C", false)]));
    assert!(!s.outdent(&c, NOW).unwrap());
    // Indenting a parent brings its subtasks along, one level.
    let d = add(&mut s, "D", None);
    assert!(s.move_step(&d, false, NOW).unwrap());
    assert_eq!(shown(&s), names(&[("A", false), ("B", true), ("D", false), ("C", false)]));
    assert!(s.indent(&c, NOW).unwrap());
    s.set_parent(&a, Some(&d), Place::Top, NOW).unwrap();
    assert_eq!(shown(&s), names(&[("D", false), ("A", true), ("B", true), ("C", true)]));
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
    s.lists[li].list.items.iter_mut().find(|t| t.id == a).unwrap().parent = Some("gone".into());
    assert_eq!(shown(&s), names(&[("A", false)]));
    assert!(s.parent_of(&a).is_none());
}

#[test]
fn sorts_and_starred_view() {
    let (_t, mut s) = tmp();
    let x = add(&mut s, "x", None);
    let y = add(&mut s, "y", None);
    let z = add(&mut s, "z", None);
    s.set_star(&x, true, NOW).unwrap();
    s.edit(&z, &crate::ops::Change { due: Some(crate::time::Due::parse("2026-01-02")), ..Default::default() }, NOW).unwrap();
    s.edit(&y, &crate::ops::Change { due: Some(crate::time::Due::parse("2026-01-01")), ..Default::default() }, NOW).unwrap();
    let (open, _) = s.list_rows(crate::store::DEFAULT_LIST);
    let order = |sort: Sort| -> Vec<String> { s.tree(&open, sort).into_iter().map(|r| s.task_of(r.row).unwrap().title.clone()).collect() };
    assert_eq!(order(Sort::Mine), ["z", "y", "x"]);
    assert_eq!(order(Sort::Date), ["y", "z", "x"]);
    assert_eq!(order(Sort::Starred), ["x", "z", "y"]);
    for v in Sort::ALL {
        assert_eq!(Sort::parse(v.name()), Some(v));
    }
    let g = s.view(View::Starred, NOW, 0);
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].rows.len(), 1);
    assert_eq!(s.task_of(g[0].rows[0]).unwrap().id, x);
    assert_eq!(View::parse("starred"), Some(View::Starred));
    let _ = At::Open(0);
}

#[test]
fn drop_maths() {
    use crate::tree::{Shown, drop_target};
    let r = |id: &str, p: Option<&str>| Shown { id: id.into(), parent: p.map(str::to_string) };
    // A, a1, a2, B, C
    let rows = vec![r("A", None), r("a1", Some("A")), r("a2", Some("A")), r("B", None), r("C", None)];
    // C up between A's subtasks: a subtask of A before a2.
    assert_eq!(drop_target(&rows, "C", 2, 0.0), Some((Some("A".into()), Place::Before("a2".into()))));
    // Same gap dragged left: top level after A.
    assert_eq!(drop_target(&rows, "C", 2, -30.0), Some((None, Place::After("A".into()))));
    // Right of B (C stays put but goes under B).
    assert_eq!(drop_target(&rows, "C", 4, 30.0), Some((Some("B".into()), Place::Top)));
    // Where it is: nothing.
    assert_eq!(drop_target(&rows, "C", 4, 0.0), None);
    // To the very top.
    assert_eq!(drop_target(&rows, "B", 0, 0.0), Some((None, Place::Top)));
    // a2 dragged left in place: out to the top level after A.
    assert_eq!(drop_target(&rows, "a2", 2, -30.0), Some((None, Place::After("A".into()))));
    // A parent never becomes a subtask (one level).
    assert_eq!(drop_target(&rows, "A", 3, 30.0), Some((None, Place::After("C".into()))));
    // After the last subtask, no sideways move: stays in A.
    assert_eq!(drop_target(&rows, "B", 3, 0.0), Some((Some("A".into()), Place::After("a2".into()))));
}
