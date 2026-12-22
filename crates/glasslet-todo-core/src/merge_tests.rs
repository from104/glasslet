//! `merge` (TODO-SYNC-DESIGN §5, §15): every row of the table, both
//! orders, twice, and random edits on two PCs that must meet.

use glasslet_num::to_int;
use std::collections::{BTreeMap, BTreeSet};

use crate::merge::*;
use crate::model::{DoneFile, Gone, History, List, Task};
use crate::store::DAY_MS;
use crate::time::Due;

const NOW: i64 = 1_796_000_000_000; // 2026-11-30

fn at(min: i64) -> String {
    // Minutes after a fixed instant, as RFC 3339 (UTC).
    let ms = NOW - 5 * DAY_MS + min * 60_000;
    crate::time::Zone::utc().rfc3339(ms)
}

fn task(id: &str, title: &str, upd: i64) -> Task {
    Task {
        id: id.into(),
        title: title.into(),
        order: "m".into(),
        created: at(0),
        updated: at(upd),
        ..Task::default()
    }
}

fn list(id: &str, items: Vec<Task>) -> ListSet {
    ListSet {
        list: List {
            v: 1,
            id: id.into(),
            name: id.into(),
            tint: "forest".into(),
            order: "m".into(),
            updated: at(0),
            items,
            ..List::default()
        },
        done: None,
        deleted: None,
    }
}

fn snap(lists: Vec<ListSet>) -> Snapshot {
    Snapshot {
        lists: lists.into_iter().map(|l| (l.list.id.clone(), l)).collect(),
        ..Snapshot::default()
    }
}

fn opts() -> Opts {
    Opts {
        now: NOW,
        frozen: BTreeSet::new(),
    }
}

/// Merges both ways and twice: the same bytes every time.
fn m(base: Option<&Snapshot>, a: &Snapshot, b: &Snapshot) -> Merged {
    let x = merge(base, a, b, &opts()).expect("merge");
    let y = merge(base, b, a, &opts()).expect("merge swapped");
    assert_eq!(encode(&x.result), encode(&y.result), "order matters");
    assert_eq!(x.aside, y.aside);
    let again = merge(Some(&x.result), &x.result, &x.result, &opts()).unwrap();
    assert_eq!(encode(&again.result), encode(&x.result), "not idempotent");
    assert_eq!(again.aside.len(), 0);
    let nobase = merge(None, &x.result, &x.result, &opts()).unwrap();
    assert_eq!(encode(&nobase.result), encode(&x.result));
    x
}

fn get<'a>(s: &'a Snapshot, id: &str) -> Option<(&'a str, &'a Task)> {
    s.lists.iter().find_map(|(lid, l)| {
        l.list
            .items
            .iter()
            .chain(l.done.iter().flat_map(|d| d.items.iter()))
            .find(|t| t.id == id)
            .map(|t| (lid.as_str(), t))
    })
}

fn delete(s: &mut Snapshot, lid: &str, id: &str, when: i64) {
    let l = s.lists.get_mut(lid).unwrap();
    let p = l.list.items.iter().position(|t| t.id == id).unwrap();
    let t = l.list.items.remove(p);
    l.list.gone.push(Gone {
        id: id.into(),
        at: at(when),
        why: "deleted".into(),
        to: None,
        extra: serde_json::Map::default(),
    });
    s.trash.insert(
        id.into(),
        TrashEntry {
            task: t,
            list: lid.into(),
            deleted_at: at(when),
            extra: serde_json::Map::default(),
        },
    );
}

fn move_to(s: &mut Snapshot, from: &str, to: &str, id: &str, when: i64) {
    let l = s.lists.get_mut(from).unwrap();
    let p = l.list.items.iter().position(|t| t.id == id).unwrap();
    let t = l.list.items.remove(p);
    l.list.gone.push(Gone {
        id: id.into(),
        at: at(when),
        why: "moved".into(),
        to: Some(to.into()),
        extra: serde_json::Map::default(),
    });
    s.lists.get_mut(to).unwrap().list.items.push(t);
}

fn edit(s: &mut Snapshot, id: &str, f: impl FnOnce(&mut Task)) {
    for l in s.lists.values_mut() {
        if let Some(t) = l.list.items.iter_mut().find(|t| t.id == id) {
            f(t);
            return;
        }
    }
    panic!("no {id}");
}

#[test]
fn one_side_changed_wins_whatever_the_clocks() {
    let base = snap(vec![list("tasks", vec![task("A", "old", 10)])]);
    let mut a = base.clone();
    // This PC's clock is a year behind: still wins, it alone changed the title.
    edit(&mut a, "A", |t| {
        t.title = "new".into();
        t.updated = at(-500_000);
    });
    let r = m(Some(&base), &a, &base);
    assert_eq!(get(&r.result, "A").unwrap().1.title, "new");
    assert_eq!(r.aside.len(), 0);
}

#[test]
fn both_changed_fields_merge_and_the_loser_is_kept() {
    let base = snap(vec![list("tasks", vec![task("A", "t", 10)])]);
    let (mut a, mut b) = (base.clone(), base.clone());
    edit(&mut a, "A", |t| {
        t.title = "a title".into();
        t.star = true;
        t.updated = at(20);
    });
    edit(&mut b, "A", |t| {
        t.title = "b title".into();
        t.note = "b note".into();
        t.updated = at(30);
    });
    let r = m(Some(&base), &a, &b);
    let t = get(&r.result, "A").unwrap().1;
    assert_eq!(
        (t.title.as_str(), t.star, t.note.as_str()),
        ("b title", true, "b note")
    );
    assert_eq!(t.updated, at(30));
    assert_eq!(r.aside.len(), 1);
    assert_eq!(r.aside[0].task["title"], "a title");
}

#[test]
fn equal_updated_picks_the_larger_value_on_every_pc() {
    let base = snap(vec![list("tasks", vec![task("A", "t", 10)])]);
    let (mut a, mut b) = (base.clone(), base.clone());
    edit(&mut a, "A", |t| t.title = "apple".into());
    edit(&mut b, "A", |t| t.title = "banana".into());
    let r = m(Some(&base), &a, &b);
    assert_eq!(get(&r.result, "A").unwrap().1.title, "banana");
}

#[test]
fn delete_against_edit_the_edit_wins_and_the_trash_copy_is_kept() {
    let base = snap(vec![list("tasks", vec![task("A", "t", 10)])]);
    let (mut a, mut b) = (base.clone(), base.clone());
    edit(&mut a, "A", |t| {
        t.title = "edited".into();
        t.updated = at(20);
    });
    edit(&mut b, "A", |t| {
        t.note = "b's".into();
        t.updated = at(25);
    });
    delete(&mut b, "tasks", "A", 30);
    let r = m(Some(&base), &a, &b);
    let t = get(&r.result, "A").unwrap().1;
    assert_eq!(t.title, "edited");
    assert!(r.result.trash.is_empty());
    assert!(
        r.result.lists["tasks"].list.gone.is_empty(),
        "the tombstone goes"
    );
    assert_eq!(r.aside.len(), 1, "b's trashed copy differs");
}

#[test]
fn delete_against_nothing_deletes() {
    let base = snap(vec![list(
        "tasks",
        vec![task("A", "t", 10), task("B", "u", 10)],
    )]);
    let mut b = base.clone();
    delete(&mut b, "tasks", "A", 30);
    let r = m(Some(&base), &base, &b);
    assert!(get(&r.result, "A").is_none());
    assert!(r.result.trash.contains_key("A"));
    assert_eq!(r.result.lists["tasks"].list.gone.len(), 1);
    assert_eq!(r.aside.len(), 0);
}

#[test]
fn move_and_edit_both_hold() {
    let base = snap(vec![
        list("tasks", vec![task("A", "t", 10)]),
        list("work", vec![]),
    ]);
    let (mut a, mut b) = (base.clone(), base.clone());
    move_to(&mut a, "tasks", "work", "A", 20);
    edit(&mut b, "A", |t| {
        t.note = "n".into();
        t.updated = at(30);
    });
    let r = m(Some(&base), &a, &b);
    let (lid, t) = get(&r.result, "A").unwrap();
    assert_eq!((lid, t.note.as_str()), ("work", "n"));
    assert_eq!(r.result.lists["tasks"].list.gone.len(), 1);
}

#[test]
fn moves_to_two_lists_the_later_move_wins() {
    let base = snap(vec![
        list("tasks", vec![task("A", "t", 10)]),
        list("x", vec![]),
        list("y", vec![]),
    ]);
    let (mut a, mut b) = (base.clone(), base.clone());
    move_to(&mut a, "tasks", "x", "A", 20);
    move_to(&mut b, "tasks", "y", "A", 40);
    let r = m(Some(&base), &a, &b);
    assert_eq!(get(&r.result, "A").unwrap().0, "y");
}

#[test]
fn absence_is_not_a_delete() {
    let base = snap(vec![list("tasks", vec![task("A", "t", 10)])]);
    let mut b = base.clone();
    b.lists.get_mut("tasks").unwrap().list.items.clear(); // a hand-edited file
    let r = m(Some(&base), &base, &b);
    assert!(get(&r.result, "A").is_some());
    // Trash rows too: a lost trash file is put back.
    let mut base2 = base.clone();
    delete(&mut base2, "tasks", "A", 30);
    let mut c = base2.clone();
    c.trash.clear();
    let r = m(Some(&base2), &base2, &c);
    assert!(r.result.trash.contains_key("A"));
}

#[test]
fn old_trash_missing_on_one_side_is_not_put_back() {
    let mut base = snap(vec![list("tasks", vec![task("A", "t", 10)])]);
    delete(&mut base, "tasks", "A", 0);
    base.trash.get_mut("A").unwrap().deleted_at =
        crate::time::Zone::utc().rfc3339(NOW - 25 * DAY_MS);
    let mut b = base.clone();
    b.trash.clear(); // expired on that PC
    let r = m(Some(&base), &base, &b);
    assert!(!r.result.trash.contains_key("A"));
}

#[test]
fn purge_records_travel_and_an_edit_beats_them() {
    let mut base = snap(vec![list(
        "tasks",
        vec![task("A", "t", 10), task("B", "u", 10)],
    )]);
    delete(&mut base, "tasks", "B", 15);
    let (mut a, mut b) = (base.clone(), base.clone());
    // b empties its trash (B) and purges live A for good.
    b.trash.clear();
    b.purged.insert("B".into(), at(40));
    b.lists
        .get_mut("tasks")
        .unwrap()
        .list
        .items
        .retain(|t| t.id != "A");
    b.purged.insert("A".into(), at(40));
    let r = m(Some(&base), &a, &b);
    assert!(!r.result.trash.contains_key("B") && get(&r.result, "A").is_none());
    assert_eq!(r.result.purged.len(), 2);
    // a edited A since the base: A stays and the record goes.
    edit(&mut a, "A", |t| {
        t.title = "kept".into();
        t.updated = at(50);
    });
    let r = m(Some(&base), &a, &b);
    assert_eq!(get(&r.result, "A").unwrap().1.title, "kept");
    assert!(!r.result.purged.contains_key("A"));
    assert!(r.result.purged.contains_key("B"));
}

fn repeat_base() -> Snapshot {
    let mut t = task("R", "water", 10);
    t.due = Due::parse("2026-11-26");
    t.repeat = Some(crate::model::Repeat::new(
        &glasslet_cal_core::rule::Rule::parse("FREQ=DAILY").unwrap(),
        crate::model::RepeatFrom::Due,
        None,
    ));
    let mut l = list("tasks", vec![t]);
    l.done = Some(DoneFile {
        v: 1,
        history: vec![History {
            id: "R@2026-11-25".into(),
            title: "water".into(),
            done_at: at(5),
            extra: serde_json::Map::default(),
        }],
        ..DoneFile::default()
    });
    snap(vec![l])
}

fn finish(s: &mut Snapshot, occ: &str, next: &str, when: i64) {
    edit(s, "R", |t| {
        t.due = Due::parse(next);
        t.updated = at(when);
    });
    s.lists
        .get_mut("tasks")
        .unwrap()
        .done
        .as_mut()
        .unwrap()
        .history
        .push(History {
            id: format!("R@{occ}"),
            title: "water".into(),
            done_at: at(when),
            extra: serde_json::Map::default(),
        });
}

#[test]
fn an_undone_occurrence_stays_undone() {
    let mut base = repeat_base();
    finish(&mut base, "2026-11-26", "2026-11-27", 20);
    // a undoes it: the row goes, the due comes back.
    let mut a = base.clone();
    a.lists
        .get_mut("tasks")
        .unwrap()
        .done
        .as_mut()
        .unwrap()
        .history
        .retain(|h| h.id != "R@2026-11-26");
    edit(&mut a, "R", |t| {
        t.due = Due::parse("2026-11-26");
        t.undone_at = Some(at(30));
        t.updated = at(30);
    });
    let r = m(Some(&base), &a, &base);
    let t = get(&r.result, "R").unwrap().1;
    assert_eq!(t.due.unwrap().text(), "2026-11-26");
    assert!(
        !r.result.lists["tasks"]
            .done
            .as_ref()
            .unwrap()
            .history
            .iter()
            .any(|h| h.id == "R@2026-11-26")
    );
}

#[test]
fn finish_against_moved_due_keeps_the_later_due_and_the_loser() {
    let base = repeat_base();
    let (mut a, mut b) = (base.clone(), base.clone());
    finish(&mut a, "2026-11-26", "2026-11-27", 20);
    edit(&mut b, "R", |t| {
        t.due = Due::parse("2026-11-26T18:00");
        t.updated = at(40); // newer, but its due is a finished occurrence's day
    });
    let r = m(Some(&base), &a, &b);
    assert_eq!(
        get(&r.result, "R").unwrap().1.due.unwrap().text(),
        "2026-11-27"
    );
    assert!(r.aside.iter().any(|x| x.task["due"] == "2026-11-26T18:00"));
}

#[test]
fn first_sync_of_two_pcs_with_data_is_a_union_in_one_default_list() {
    let mut a = snap(vec![
        list("tasks", vec![task("A1", "a", 10)]),
        list("WORKA", vec![task("A2", "a2", 10)]),
    ]);
    let b = snap(vec![
        list("tasks", vec![task("B1", "b", 12)]),
        list("WORKB", vec![task("B2", "b2", 10)]),
    ]);
    a.lists.get_mut("tasks").unwrap().list.name = "할일".into();
    let r = m(None, &a, &b);
    assert_eq!(r.result.lists.len(), 3);
    let tasks: Vec<&str> = r.result.lists["tasks"]
        .list
        .items
        .iter()
        .map(|t| t.id.as_str())
        .collect();
    assert_eq!(tasks, ["A1", "B1"]);
    assert_eq!(r.aside.len(), 0);
}

#[test]
fn first_sync_deleted_elsewhere_goes_to_the_trash_unless_edited_after() {
    let a = snap(vec![list(
        "tasks",
        vec![task("A", "t", 10), task("B", "u", 50)],
    )]);
    let mut b = a.clone();
    delete(&mut b, "tasks", "A", 30);
    delete(&mut b, "tasks", "B", 30);
    b.trash.clear(); // purged without a record (an old version)
    let r = m(None, &a, &b);
    assert!(
        r.result.trash.contains_key("A"),
        "not edited after the delete: to the trash"
    );
    assert!(get(&r.result, "B").is_some(), "edited after: kept");
}

#[test]
fn a_deleted_list_comes_back_when_the_other_side_edited_it() {
    let base = snap(vec![
        list("tasks", vec![]),
        list("work", vec![task("A", "t", 10)]),
    ]);
    let (mut a, mut b) = (base.clone(), base.clone());
    b.lists.get_mut("work").unwrap().deleted = Some(NOW - DAY_MS);
    let r = m(Some(&base), &a, &b);
    assert!(
        r.result.lists["work"].deleted.is_some(),
        "untouched: deleted"
    );
    edit(&mut a, "A", |t| {
        t.title = "edited".into();
        t.updated = at(40);
    });
    let r = m(Some(&base), &a, &b);
    assert!(r.result.lists["work"].deleted.is_none());
    assert_eq!(r.restored_lists, ["work"]);
    // The default list is never deleted.
    let mut c = base.clone();
    c.lists.get_mut("tasks").unwrap().deleted = Some(NOW);
    assert!(
        m(Some(&base), &base, &c).result.lists["tasks"]
            .deleted
            .is_none()
    );
}

#[test]
fn a_purged_list_goes_with_its_tasks() {
    let mut base = snap(vec![
        list("tasks", vec![]),
        list("work", vec![task("A", "t", 10)]),
    ]);
    base.lists.get_mut("work").unwrap().deleted = Some(NOW - DAY_MS);
    let mut b = base.clone();
    b.lists.remove("work");
    b.purged.insert(
        "list:work".into(),
        crate::time::Zone::utc().rfc3339(NOW - 1000),
    );
    let r = m(Some(&base), &base, &b);
    assert!(!r.result.lists.contains_key("work"));
    assert!(get(&r.result, "A").is_none());
}

#[test]
fn a_move_into_a_frozen_list_takes_nothing_away() {
    let base = snap(vec![list("tasks", vec![task("A", "t", 10)])]);
    let mut b = base.clone();
    b.lists.get_mut("tasks").unwrap().list.items.clear();
    b.lists.get_mut("tasks").unwrap().list.gone.push(Gone {
        id: "A".into(),
        at: at(20),
        why: "moved".into(),
        to: Some("NEWER".into()),
        extra: serde_json::Map::default(),
    });
    let o = Opts {
        now: NOW,
        frozen: ["NEWER".to_string()].into(),
    };
    let r = merge(Some(&base), &base, &b, &o).unwrap();
    assert!(get(&r.result, "A").is_some());
}

#[test]
fn same_order_keys_are_spread() {
    let a = snap(vec![list("tasks", vec![task("A", "t", 10)])]);
    let b = snap(vec![list("tasks", vec![task("B", "u", 10)])]);
    let r = m(None, &a, &b);
    let keys: Vec<&str> = r.result.lists["tasks"]
        .list
        .items
        .iter()
        .map(|t| t.order.as_str())
        .collect();
    assert_eq!(keys.len(), 2);
    assert!(keys[0] < keys[1], "{keys:?}");
}

#[test]
fn unknown_fields_are_merged_by_key() {
    let mut t = task("A", "t", 10);
    t.extra.insert("future".into(), serde_json::json!(1));
    let base = snap(vec![list("tasks", vec![t])]);
    let (mut a, mut b) = (base.clone(), base.clone());
    edit(&mut a, "A", |t| {
        t.extra.insert("future".into(), serde_json::json!(2));
    });
    edit(&mut b, "A", |t| {
        t.title = "b".into();
        t.updated = at(20);
    });
    let r = m(Some(&base), &a, &b);
    let t = get(&r.result, "A").unwrap().1;
    assert_eq!(
        (t.title.as_str(), &t.extra["future"]),
        ("b", &serde_json::json!(2))
    );
}

#[test]
fn documents_round_trip_and_bad_ones_freeze() {
    let mut s = snap(vec![
        list("tasks", vec![task("A", "t", 10)]),
        list("work", vec![]),
    ]);
    delete(&mut s, "tasks", "A", 20);
    s.purged.insert("Z".into(), at(1));
    let docs = encode(&s);
    let d = decode(&docs);
    assert_eq!(encode(&d.snap), docs);
    let mut bad = docs.clone();
    bad.insert(
        list_doc("work"),
        Doc {
            text: "{\"v\":9,\"id\":\"work\"}".into(),
            deleted: None,
        },
    );
    bad.insert(
        done_doc("tasks"),
        Doc {
            text: "{".into(),
            deleted: None,
        },
    );
    let d = decode(&bad);
    assert_eq!(d.frozen, ["tasks".to_string(), "work".to_string()].into());
    assert!(d.snap.lists.is_empty() && !d.trash_frozen);
    assert!(parse_name("todo/lists/../x.json").is_none());
    assert!(parse_name("todo/lists/a b.json").is_none());
    let mut bad_id = docs.clone();
    let mut l = s.lists["work"].list.clone();
    l.items.push(task("../evil", "x", 1));
    bad_id.insert(
        list_doc("work"),
        Doc {
            text: l.to_text(),
            deleted: None,
        },
    );
    assert!(decode(&bad_id).frozen.contains("work"));
}

// ------------------------------------------------------------ random

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn pick(&mut self, n: usize) -> usize {
        to_int::<usize>(self.next() % n.max(1) as u64)
    }
}

fn all_ids(s: &Snapshot) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = s.trash.keys().cloned().collect();
    for l in s.lists.values() {
        out.extend(l.list.items.iter().map(|t| t.id.clone()));
        out.extend(
            l.done
                .iter()
                .flat_map(|d| d.items.iter().map(|t| t.id.clone())),
        );
    }
    out
}

fn random_edits(s: &mut Snapshot, r: &mut Lcg, tag: &str, t0: i64) {
    let lids: Vec<String> = s.lists.keys().cloned().collect();
    for step in 0..6 {
        let when = t0 + step;
        let lid = lids[r.pick(lids.len())].clone();
        let n = s.lists[&lid].list.items.len();
        match r.pick(6) {
            0 => {
                let id = format!("{tag}{when}");
                let mut picked = task(&id, "new", when);
                picked.order = format!("{}", (b'a' + to_int::<u8>(r.pick(20))) as char);
                s.lists.get_mut(&lid).unwrap().list.items.push(picked);
            }
            1 | 2 if n > 0 => {
                let index = r.pick(n);
                let picked = &mut s.lists.get_mut(&lid).unwrap().list.items[index];
                if r.pick(2) == 0 {
                    picked.title = format!("{tag} {when}");
                } else {
                    picked.done = !picked.done;
                    picked.done_at = Some(at(when));
                }
                picked.updated = at(when);
            }
            3 if n > 0 => {
                let id = s.lists[&lid].list.items[r.pick(n)].id.clone();
                delete(s, &lid, &id, when);
            }
            4 if n > 0 => {
                let to = lids[r.pick(lids.len())].clone();
                if to != lid {
                    let id = s.lists[&lid].list.items[r.pick(n)].id.clone();
                    move_to(s, &lid, &to, &id, when);
                }
            }
            5 if !s.trash.is_empty() => {
                // Restore one.
                let id = s.trash.keys().nth(r.pick(s.trash.len())).unwrap().clone();
                let entry = s.trash.remove(&id).unwrap();
                let mut picked = entry.task;
                picked.updated = at(when);
                let to = if s.lists.contains_key(&entry.list) {
                    entry.list
                } else {
                    "tasks".into()
                };
                let list = s.lists.get_mut(&to).unwrap();
                list.list.gone.retain(|gone| gone.id != id);
                list.list.items.push(picked);
            }
            _ => {}
        }
    }
}

#[test]
fn random_edits_on_two_pcs_meet_and_lose_nothing() {
    for seed in 0..300u64 {
        let mut r = Lcg(seed * 7919 + 1);
        let mut base = snap(vec![
            list(
                "tasks",
                vec![task("T1", "a", 1), task("T2", "b", 1), task("T3", "c", 1)],
            ),
            list("work", vec![task("W1", "w", 1)]),
        ]);
        random_edits(&mut base, &mut r, "z", 2);
        let (mut a, mut b) = (base.clone(), base.clone());
        random_edits(&mut a, &mut r, "a", 100);
        let t0 = 100 + to_int::<i64>(r.pick(3));
        random_edits(&mut b, &mut r, "b", t0);
        for bs in [Some(&base), None] {
            let task_x = m(bs, &a, &b);
            let ids = all_ids(&task_x.result);
            let aside: BTreeSet<String> = task_x.aside.iter().map(|a| a.id.clone()).collect();
            for id in all_ids(&a).union(&all_ids(&b)) {
                assert!(
                    ids.contains(id) || aside.contains(id),
                    "seed {seed}: {id} lost"
                );
            }
            // Both PCs take the result: the next sync changes nothing.
            let y = m(Some(&task_x.result), &task_x.result, &task_x.result);
            assert_eq!(encode(&y.result), encode(&task_x.result));
        }
    }
}

#[test]
fn canon_ignores_order_of_items() {
    let a = list("tasks", vec![task("A", "t", 1), task("B", "u", 1)]);
    let mut b = a.clone();
    b.list.items.reverse();
    assert_ne!(a.list.to_text(), b.list.to_text());
    assert_eq!(
        canon(&list_doc("tasks"), &a.list.to_text()),
        canon(&list_doc("tasks"), &b.list.to_text())
    );
    let _ = BTreeMap::<String, String>::new();
}

// ------------------------------------------------ Antigravity review (2026-12)

fn done_list(lid: &str, items: Vec<Task>, done: Vec<Task>) -> ListSet {
    let mut l = list(lid, items);
    l.done = Some(DoneFile {
        v: 1,
        items: done,
        ..DoneFile::default()
    });
    l
}

#[test]
fn a_task_in_both_files_reads_as_todo_core_does() {
    // #7: undone after done (same list): the list copy wins, not the done file.
    let mut done = task("T", "t", 10);
    done.done = true;
    done.done_at = Some(at(10));
    let mut u = task("T", "t", 20);
    u.undone_at = Some(at(20));
    let s = snap(vec![done_list("tasks", vec![u], vec![done.clone()])]);
    let r = m(None, &s, &s);
    let (lid, found) = get(&r.result, "T").unwrap();
    assert!(lid == "tasks" && !found.done, "the undone copy shows");
    // Moved out of work's done file into tasks (newer): it stays in tasks.
    let mut mv = task("T", "t", 30);
    mv.done = true;
    mv.done_at = Some(at(10));
    let s = snap(vec![
        list("tasks", vec![mv]),
        done_list("work", vec![], vec![done]),
    ]);
    let r = m(None, &s, &s);
    assert_eq!(get(&r.result, "T").unwrap().0, "tasks");
}

#[test]
fn an_undone_occurrence_stays_undone_without_a_base() {
    // #9: a finished R@2026-11-26; b (lost its base) had it and undid it later.
    let mut a = repeat_base();
    finish(&mut a, "2026-11-26", "2026-11-27", 20);
    let mut b = a.clone();
    b.lists
        .get_mut("tasks")
        .unwrap()
        .done
        .as_mut()
        .unwrap()
        .history
        .retain(|h| h.id != "R@2026-11-26");
    edit(&mut b, "R", |t| {
        t.due = Due::parse("2026-11-26");
        t.undone_at = Some(at(30));
        t.updated = at(30);
    });
    let r = m(None, &a, &b);
    assert_eq!(
        get(&r.result, "R").unwrap().1.due.unwrap().text(),
        "2026-11-26"
    );
    assert!(
        !r.result.lists["tasks"]
            .done
            .as_ref()
            .unwrap()
            .history
            .iter()
            .any(|h| h.id == "R@2026-11-26")
    );
}

#[test]
fn new_order_keys_alone_do_not_bring_deleted_things_back() {
    // #12: tidy numbers a list again (no `updated`) on a; b deletes.
    let base = snap(vec![
        list("tasks", vec![task("A", "t", 10), task("B", "u", 10)]),
        list("work", vec![task("W", "w", 10)]),
    ]);
    let mut a = base.clone();
    for l in a.lists.values_mut() {
        l.list.order = "q".into();
        for t in &mut l.list.items {
            t.order = format!("k{}", t.id);
        }
    }
    let mut b = base.clone();
    delete(&mut b, "tasks", "A", 30);
    b.lists.get_mut("work").unwrap().deleted = Some(NOW - DAY_MS);
    let r = m(Some(&base), &a, &b);
    assert!(r.result.trash.contains_key("A"), "deleted stays deleted");
    assert!(
        r.result.lists["work"].deleted.is_some(),
        "the list stays deleted"
    );
    assert!(r.restored_lists.is_empty() && r.aside.is_empty());
    // And a purge.
    let mut c = base.clone();
    c.lists
        .get_mut("tasks")
        .unwrap()
        .list
        .items
        .retain(|t| t.id != "B");
    c.purged.insert("B".into(), at(40));
    assert!(get(&m(Some(&base), &a, &c).result, "B").is_none());
}

#[test]
fn a_reminder_or_repeat_never_loses_its_due() {
    // #19: a clears the due, b adds a repeat.
    let mut t0 = task("T", "t", 10);
    t0.due = Due::parse("2026-12-24");
    let base = snap(vec![list("tasks", vec![t0])]);
    let (mut a, mut b) = (base.clone(), base.clone());
    edit(&mut a, "T", |t| {
        t.due = None;
        t.updated = at(20);
    });
    edit(&mut b, "T", |t| {
        t.repeat = Some(crate::model::Repeat::new(
            &glasslet_cal_core::rule::Rule::parse("FREQ=DAILY").unwrap(),
            crate::model::RepeatFrom::Due,
            None,
        ));
        t.updated = at(30);
    });
    let r = m(Some(&base), &a, &b);
    let t = get(&r.result, "T").unwrap().1;
    assert!(t.repeat.is_some() && t.due.is_some(), "{t:?}");
    assert!(
        r.aside
            .iter()
            .any(|x| x.task.get("due").is_none_or(serde_json::Value::is_null)),
        "the cleared copy is kept"
    );
}

#[test]
fn done_and_undone_in_the_same_second_stays_undone() {
    // #21
    let mut d = task("T", "t", 10);
    d.done = true;
    d.done_at = Some(at(10));
    let mut u = d.clone();
    u.done = false;
    u.undone_at = Some(at(10));
    let r = m(
        None,
        &snap(vec![list("tasks", vec![d])]),
        &snap(vec![list("tasks", vec![u])]),
    );
    assert!(!get(&r.result, "T").unwrap().1.done);
}

#[test]
fn unknown_keys_of_done_files_merge_the_same_both_ways() {
    // #22 (m() checks both orders)
    let mut a = snap(vec![done_list("tasks", vec![], vec![])]);
    let mut b = a.clone();
    a.lists
        .get_mut("tasks")
        .unwrap()
        .done
        .as_mut()
        .unwrap()
        .extra
        .insert("x".into(), serde_json::json!(1));
    b.lists
        .get_mut("tasks")
        .unwrap()
        .done
        .as_mut()
        .unwrap()
        .extra
        .insert("future".into(), serde_json::json!(2));
    let r = m(None, &a, &b);
    let e = &r.result.lists["tasks"].done.as_ref().unwrap().extra;
    assert!(e.contains_key("x") && e.contains_key("future"));
}

#[test]
fn a_deleted_list_long_expired_on_one_side_is_not_put_back() {
    // #5: a's trash emptied it after 30 days (no record); Drive still has it.
    let mut base = snap(vec![
        list("tasks", vec![]),
        list("work", vec![task("W", "w", 10)]),
    ]);
    base.lists.get_mut("work").unwrap().deleted = Some(NOW - 31 * DAY_MS);
    let mut a = base.clone();
    a.lists.remove("work");
    let r = m(Some(&base), &a, &base);
    assert!(!r.result.lists.contains_key("work"));
    assert!(get(&r.result, "W").is_none());
    // Without a base: only after the trash's 30 days.
    assert!(!m(None, &a, &base).result.lists.contains_key("work"));
    let mut young = base.clone();
    young.lists.get_mut("work").unwrap().deleted = Some(NOW - 2 * DAY_MS);
    assert!(m(None, &a, &young).result.lists.contains_key("work"));
}

#[test]
fn a_list_deleted_and_emptied_before_a_sync_stays_gone() {
    // #6: a deletes work and empties the trash; b untouched.
    let base = snap(vec![
        list("tasks", vec![]),
        list("work", vec![task("W", "w", 10)]),
    ]);
    let mut a = base.clone();
    a.lists.remove("work");
    a.purged.insert("list:work".into(), at(50));
    let r = m(Some(&base), &a, &base);
    assert!(!r.result.lists.contains_key("work"), "not back as live");
    assert!(get(&r.result, "W").is_none() && r.aside.is_empty());
    // b edited it since: it stays.
    let mut b = base.clone();
    edit(&mut b, "W", |t| {
        t.title = "w2".into();
        t.updated = at(60);
    });
    assert!(
        m(Some(&base), &a, &b).result.lists["work"]
            .deleted
            .is_none()
    );
}

#[test]
fn a_purged_list_without_a_base_keeps_what_the_other_side_changed() {
    // #13: c moved T into work and edited W (no base); a deleted and purged work.
    let start = snap(vec![
        list("tasks", vec![task("T", "t", 10)]),
        list("work", vec![task("W", "w", 10)]),
    ]);
    let mut c = start.clone();
    move_to(&mut c, "tasks", "work", "T", 18);
    edit(&mut c, "W", |t| {
        t.title = "w by c".into();
        t.updated = at(18);
    });
    let mut a = start.clone();
    a.lists.get_mut("work").unwrap().deleted = Some(ms_at(20));
    a.purged.insert("list:work".into(), at(21));
    let r = m(None, &c, &a);
    assert!(!r.result.lists.contains_key("work"));
    assert_eq!(
        get(&r.result, "T").map(|x| x.0),
        Some("tasks"),
        "T goes back where a has it"
    );
    assert!(
        r.aside.iter().any(|x| x.task["title"] == "w by c"),
        "the edit is kept aside"
    );
}

fn ms_at(min: i64) -> i64 {
    NOW - 5 * DAY_MS + min * 60_000
}

#[test]
fn parent_merges_by_field_and_old_files_have_no_key() {
    let base = snap(vec![list(
        "tasks",
        vec![task("P", "parent", 10), task("A", "a", 10)],
    )]);
    let (mut a, mut b) = (base.clone(), base.clone());
    // One PC indents A under P, the other renames it: both stay.
    edit(&mut a, "A", |task| {
        task.parent = Some("P".into());
        task.updated = at(20);
    });
    edit(&mut b, "A", |task| {
        task.title = "renamed".into();
        task.updated = at(30);
    });
    let merged = m(Some(&base), &a, &b);
    let task = get(&merged.result, "A").unwrap().1;
    assert_eq!(
        (task.parent.as_deref(), task.title.as_str()),
        (Some("P"), "renamed")
    );
    assert_eq!(merged.aside.len(), 0);
    // Outdent on one side (key gone) beats an unchanged other side.
    let r2 = m(
        Some(&merged.result),
        &{
            let mut outdented = merged.result.clone();
            edit(&mut outdented, "A", |task| {
                task.parent = None;
                task.updated = at(40);
            });
            outdented
        },
        &merged.result,
    );
    assert!(get(&r2.result, "A").unwrap().1.parent.is_none());
    // An older Glasslet (no `parent` field) keeps the key in `extra`: it reads
    // and writes the same JSON, so it never drops a subtask.
    let json = get(&merged.result, "A").unwrap().1.to_json();
    assert_eq!(json["parent"], serde_json::json!("P"));
}
