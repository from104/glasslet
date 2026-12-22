//! `merge` (TODO-SYNC-DESIGN §5, §15): every row of the table, both
//! orders, twice, and random edits on two PCs that must meet.

use glasslet_num::to_int;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

use crate::merge::*;
use crate::model::{DoneFile, Gone, History, List, Repeat, RepeatFrom, Task};
use crate::store::DAY_MS;
use crate::time::{Due, Zone};

const NOW: i64 = 1_796_000_000_000; // 2026-11-30

fn ms_at(min: i64) -> i64 {
    NOW - 5 * DAY_MS + min * 60_000
}
/// Minutes after a fixed instant, as RFC 3339 (UTC).
fn at(min: i64) -> String {
    Zone::utc().rfc3339(ms_at(min))
}

fn task(id: &str, upd: i64) -> Task {
    Task {
        id: id.into(),
        title: id.to_lowercase(),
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

/// A and B in "tasks", W in "work".
fn base() -> Snapshot {
    let tasks = list("tasks", vec![task("A", 10), task("B", 10)]);
    snap(vec![tasks, list("work", vec![task("W", 10)])])
}

/// Merges both ways and twice: the same bytes every time.
fn m(base: Option<&Snapshot>, a: &Snapshot, b: &Snapshot) -> Merged {
    let opts = Opts {
        now: NOW,
        frozen: BTreeSet::new(),
    };
    let x = merge(base, a, b, &opts).expect("merge");
    let y = merge(base, b, a, &opts).expect("merge swapped");
    let text = encode(&x.result);
    assert_eq!(text, encode(&y.result), "order matters");
    assert_eq!(x.aside, y.aside);
    let again = merge(Some(&x.result), &x.result, &x.result, &opts).unwrap();
    assert_eq!(encode(&again.result), text, "not idempotent");
    assert_eq!(again.aside.len(), 0);
    let nobase = merge(None, &x.result, &x.result, &opts).unwrap();
    assert_eq!(encode(&nobase.result), text);
    x
}

/// The list a task is in, and the task.
fn find<'a>(r: &'a Merged, id: &str) -> Option<(&'a str, &'a Task)> {
    r.result.lists.iter().find_map(|(lid, l)| {
        let done = l.done.iter().flat_map(|d| d.items.iter());
        let hit = l.list.items.iter().chain(done).find(|t| t.id == id);
        hit.map(|t| (lid.as_str(), t))
    })
}
fn get<'a>(r: &'a Merged, id: &str) -> &'a Task {
    find(r, id).unwrap().1
}
fn place<'a>(r: &'a Merged, id: &str) -> Option<&'a str> {
    find(r, id).map(|x| x.0)
}

fn set<'a>(s: &'a mut Snapshot, lid: &str) -> &'a mut ListSet {
    s.lists.get_mut(lid).unwrap()
}
fn done_file<'a>(s: &'a mut Snapshot, lid: &str) -> &'a mut DoneFile {
    set(s, lid).done.get_or_insert_with(|| DoneFile {
        v: 1,
        ..DoneFile::default()
    })
}

fn edit(s: &mut Snapshot, id: &str, when: i64, f: impl FnOnce(&mut Task)) {
    let mut items = s.lists.values_mut().flat_map(|l| &mut l.list.items);
    let t = items.find(|t| t.id == id).unwrap();
    f(t);
    t.updated = at(when);
}

/// Takes a task out of its list and leaves the tombstone.
fn take(s: &mut Snapshot, lid: &str, id: &str, when: i64, to: Option<&str>) -> Task {
    let l = &mut set(s, lid).list;
    l.gone.push(Gone {
        id: id.into(),
        at: at(when),
        why: if to.is_some() { "moved" } else { "deleted" }.into(),
        to: to.map(Into::into),
        extra: Map::default(),
    });
    let p = l.items.iter().position(|t| t.id == id).unwrap();
    l.items.remove(p)
}

fn delete(s: &mut Snapshot, lid: &str, id: &str, when: i64) {
    let entry = TrashEntry {
        task: take(s, lid, id, when, None),
        list: lid.into(),
        deleted_at: at(when),
        extra: Map::default(),
    };
    s.trash.insert(id.into(), entry);
}

fn move_to(s: &mut Snapshot, from: &str, to: &str, id: &str, when: i64) {
    let t = take(s, from, id, when, Some(to));
    set(s, to).list.items.push(t);
}

/// Gone for good, with its record.
fn purge(s: &mut Snapshot, id: &str, when: i64) {
    s.trash.remove(id);
    set(s, "tasks").list.items.retain(|t| t.id != id);
    s.purged.insert(id.into(), at(when));
}

#[test]
fn both_changed_fields_merge_and_the_loser_is_kept() {
    let mut base = base();
    let future = |n: i64| ("future".to_string(), json!(n));
    edit(&mut base, "A", 10, |t| t.extra.extend([future(1)]));
    let (mut a, mut b) = (base.clone(), base.clone());
    // This PC's clock is a year behind: what it alone changed still wins.
    edit(&mut a, "A", -500_000, |t| {
        t.title = "a title".into();
        t.parent = Some("B".into());
        t.extra.extend([future(2)]); // a field of a newer Glasslet
    });
    edit(&mut b, "A", 30, |t| {
        t.title = "b title".into();
        t.note = "b note".into();
    });
    let r = m(Some(&base), &a, &b);
    let t = get(&r, "A");
    assert_eq!((t.title.as_str(), t.note.as_str()), ("b title", "b note"));
    assert_eq!(t.parent.as_deref(), Some("B"));
    assert_eq!(t.extra["future"], json!(2));
    assert_eq!(t.updated, at(30));
    assert_eq!(r.aside.len(), 1);
    assert_eq!(r.aside[0].task["title"], "a title");
}

#[test]
fn delete_against_edit_the_edit_wins_and_the_trash_copy_is_kept() {
    let (mut a, mut b) = (base(), base());
    edit(&mut b, "A", 25, |t| t.note = "b's".into());
    delete(&mut b, "tasks", "A", 30);
    let r = m(Some(&base()), &a, &b);
    assert_eq!(place(&r, "A"), None);
    assert!(r.result.trash.contains_key("A") && r.aside.is_empty());
    edit(&mut a, "A", 20, |t| t.title = "edited".into());
    let r = m(Some(&base()), &a, &b);
    assert_eq!(get(&r, "A").title, "edited");
    assert!(r.result.trash.is_empty());
    let gone = &r.result.lists["tasks"].list.gone;
    assert!(gone.is_empty(), "the tombstone goes");
    assert_eq!(r.aside.len(), 1, "b's trashed copy differs");
}

#[test]
fn a_move_holds_against_an_edit_and_the_later_move_wins() {
    let mut base = base();
    base.lists.insert("x".into(), list("x", vec![]));
    let (mut a, mut b) = (base.clone(), base.clone());
    move_to(&mut a, "tasks", "work", "A", 20);
    edit(&mut b, "A", 30, |t| t.note = "n".into());
    let r = m(Some(&base), &a, &b);
    assert_eq!(place(&r, "A"), Some("work"));
    assert_eq!(get(&r, "A").note, "n");
    assert_eq!(r.result.lists["tasks"].list.gone.len(), 1);
    move_to(&mut b, "tasks", "x", "A", 40);
    let r = m(Some(&base), &a, &b);
    assert_eq!(place(&r, "A"), Some("x"));
}

#[test]
fn absence_is_not_a_delete() {
    let mut b = base();
    set(&mut b, "tasks").list.items.clear(); // a hand-edited file
    let r = m(Some(&base()), &base(), &b);
    assert_eq!(place(&r, "A"), Some("tasks"));
    // Trash rows too: a lost trash file is put back…
    let mut base = base();
    delete(&mut base, "tasks", "A", 30);
    let mut c = base.clone();
    c.trash.clear();
    let r = m(Some(&base), &base, &c);
    assert!(r.result.trash.contains_key("A"));
    // …unless it is so old that it expired on that PC.
    let old = Zone::utc().rfc3339(NOW - 25 * DAY_MS);
    base.trash.get_mut("A").unwrap().deleted_at = old;
    let r = m(Some(&base), &base, &c);
    assert!(!r.result.trash.contains_key("A"));
}

#[test]
fn purge_records_travel_and_an_edit_beats_them() {
    let mut base = base();
    delete(&mut base, "tasks", "B", 15);
    let (mut a, mut b) = (base.clone(), base.clone());
    // b empties its trash (B) and purges live A for good.
    purge(&mut b, "B", 40);
    purge(&mut b, "A", 40);
    let r = m(Some(&base), &a, &b);
    assert!(!r.result.trash.contains_key("B") && place(&r, "A").is_none());
    assert_eq!(r.result.purged.len(), 2);
    // a edited A since the base: A stays and the record goes.
    edit(&mut a, "A", 50, |t| t.title = "kept".into());
    let r = m(Some(&base), &a, &b);
    assert_eq!(get(&r, "A").title, "kept");
    assert!(r.result.purged.keys().eq(["B"]));
}

fn daily() -> Repeat {
    let rule = glasslet_cal_core::rule::Rule::daily();
    Repeat::new(&rule, RepeatFrom::Due, None)
}

/// A daily R, due 11-26.
fn repeat_base() -> Snapshot {
    let mut t = task("R", 10);
    t.due = Due::parse("2026-11-26");
    t.repeat = Some(daily());
    snap(vec![list("tasks", vec![t])])
}

/// Finishes R's 11-26.
fn finish(s: &mut Snapshot, when: i64) {
    edit(s, "R", when, |t| t.due = Due::parse("2026-11-27"));
    done_file(s, "tasks").history.push(History {
        id: "R@2026-11-26".into(),
        title: "r".into(),
        done_at: at(when),
        extra: Map::default(),
    });
}

#[test]
fn an_undone_occurrence_stays_undone() {
    let mut base = repeat_base();
    finish(&mut base, 20);
    // a undoes it: the row goes, the due comes back.
    let mut a = base.clone();
    done_file(&mut a, "tasks").history.clear();
    edit(&mut a, "R", 30, |t| {
        t.due = Due::parse("2026-11-26");
        t.undone_at = Some(at(30));
    });
    // #9: also when a PC lost its base.
    for known in [Some(&base), None] {
        let mut r = m(known, &a, &base);
        assert_eq!(get(&r, "R").due, Due::parse("2026-11-26"));
        assert_eq!(done_file(&mut r.result, "tasks").history.len(), 0);
    }
}

#[test]
fn finish_against_moved_due_keeps_the_later_due_and_the_loser() {
    let base = repeat_base();
    let (mut a, mut b) = (base.clone(), base.clone());
    finish(&mut a, 20);
    // Newer, but its due is a finished occurrence's day.
    let evening = "2026-11-26T18:00";
    edit(&mut b, "R", 40, |t| t.due = Due::parse(evening));
    let r = m(Some(&base), &a, &b);
    assert_eq!(get(&r, "R").due, Due::parse("2026-11-27"));
    assert!(r.aside.iter().any(|x| x.task["due"] == evening));
}

#[test]
fn first_sync_of_two_pcs_with_data_is_a_union_in_one_default_list() {
    let pc = |own: &str, work: &str, upd| {
        let mine = list("tasks", vec![task(own, upd)]);
        let mut s = snap(vec![mine, list(work, vec![task(work, 10)])]);
        // #22: keys of a newer Glasslet in the done file merge, both ways.
        let extra = &mut done_file(&mut s, "tasks").extra;
        extra.insert(own.into(), json!(1));
        s
    };
    let r = m(None, &pc("A1", "WORKA", 10), &pc("B1", "WORKB", 12));
    assert!(r.result.lists.keys().eq(["WORKA", "WORKB", "tasks"]));
    let tasks = &r.result.lists["tasks"];
    assert!(tasks.done.as_ref().unwrap().extra.keys().eq(["A1", "B1"]));
    let items = &tasks.list.items;
    assert!(items.iter().map(|t| t.id.as_str()).eq(["A1", "B1"]));
    assert!(items[0].order < items[1].order, "the same keys are spread");
    assert_eq!(r.aside.len(), 0);
}

#[test]
fn first_sync_deleted_elsewhere_goes_to_the_trash_unless_edited_after() {
    let mut a = base();
    edit(&mut a, "B", 50, |_| {});
    let mut b = a.clone();
    delete(&mut b, "tasks", "A", 30);
    delete(&mut b, "tasks", "B", 30);
    b.trash.clear(); // purged without a record (an old version)
    let r = m(None, &a, &b);
    assert!(r.result.trash.contains_key("A"));
    assert_eq!(place(&r, "B"), Some("tasks"), "edited after: kept");
}

#[test]
fn a_deleted_list_stays_deleted_unless_the_other_side_edited_it() {
    let deleted = |ms: i64| {
        let mut s = base();
        set(&mut s, "work").deleted = Some(ms);
        s
    };
    // #6: deleted, and the trash emptied, before a sync; #5: long expired (no record).
    let mut expired = base();
    expired.lists.remove("work");
    let mut emptied = expired.clone();
    emptied.purged.insert("list:work".into(), at(50));
    let mut edited = base();
    edit(&mut edited, "W", 60, |t| t.title = "w2".into());
    let (young, old) = (deleted(ms_at(40)), deleted(NOW - 31 * DAY_MS));
    for (known, a, b, want) in [
        (Some(&base()), &young, &base(), "trash"),
        (Some(&base()), &young, &edited, "live"),
        (Some(&base()), &emptied, &base(), "gone"),
        (Some(&young), &emptied, &young, "gone"),
        (Some(&base()), &emptied, &edited, "live"),
        (Some(&old), &expired, &old, "gone"),
        (None, &expired, &old, "gone"),
        (None, &expired, &young, "trash"),
    ] {
        let r = m(known, a, b);
        let got = match r.result.lists.get("work") {
            None => "gone",
            Some(l) if l.deleted.is_some() => "trash",
            Some(_) => "live",
        };
        assert_eq!(got, want, "{a:?} {b:?}");
        assert!(want != "gone" || place(&r, "W").is_none() && r.aside.is_empty());
    }
    // The default list is never deleted.
    let mut c = base();
    set(&mut c, "tasks").deleted = Some(NOW);
    let r = m(Some(&base()), &base(), &c);
    assert!(r.result.lists["tasks"].deleted.is_none());
}

#[test]
fn a_move_into_a_frozen_list_takes_nothing_away() {
    let mut b = base();
    take(&mut b, "tasks", "A", 20, Some("NEWER"));
    let opts = Opts {
        now: NOW,
        frozen: ["NEWER".to_string()].into(),
    };
    let r = merge(Some(&base()), &base(), &b, &opts).unwrap();
    assert_eq!(place(&r, "A"), Some("tasks"));
}

#[test]
fn documents_round_trip_and_bad_ones_freeze() {
    let mut s = base();
    delete(&mut s, "tasks", "A", 20);
    s.purged.insert("Z".into(), at(1));
    done_file(&mut s, "tasks").items.push(task("D", 1));
    let docs = encode(&s);
    assert_eq!(encode(&decode(&docs).snap), docs);
    let mut evil = s.lists["work"].list.clone();
    evil.items.push(task("../evil", 1));
    for (name, text, frozen) in [
        (list_doc("work"), r#"{"v":9,"id":"work"}"#.into(), "work"),
        (list_doc("work"), evil.to_text(), "work"),
        (done_doc("tasks"), "{".into(), "tasks"),
    ] {
        let mut bad = docs.clone();
        bad.get_mut(&name).unwrap().text = text;
        let d = decode(&bad);
        assert_eq!(d.frozen, [frozen.to_string()].into());
        assert!(!d.snap.lists.contains_key(frozen) && !d.trash_frozen);
    }
    assert!(parse_name("todo/lists/../x.json").is_none());
    assert!(parse_name("todo/lists/a b.json").is_none());
}

// ------------------------------------------------------------ random

struct Lcg(u64);

impl Lcg {
    fn pick(&mut self, n: usize) -> usize {
        let next = self.0.wrapping_mul(6_364_136_223_846_793_005);
        self.0 = next.wrapping_add(1_442_695_040_888_963_407);
        to_int::<usize>((self.0 >> 33) % n.max(1) as u64)
    }
}

fn all_ids(s: &Snapshot) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = s.trash.keys().cloned().collect();
    for l in s.lists.values() {
        let done = l.done.iter().flat_map(|d| &d.items);
        out.extend(l.list.items.iter().chain(done).map(|t| t.id.clone()));
    }
    out
}

fn random_edits(s: &mut Snapshot, r: &mut Lcg, tag: &str, t0: i64) {
    for when in t0..t0 + 6 {
        let lid = ["tasks", "work"][r.pick(2)];
        let to = ["tasks", "work"][r.pick(2)];
        let items = &mut set(s, lid).list.items;
        let index = r.pick(items.len());
        let id = items.get(index).map(|t| t.id.clone());
        match (r.pick(6), id) {
            (0, _) => {
                let mut new = task(&format!("{tag}{when}"), when);
                new.order = char::from(b'a' + to_int::<u8>(r.pick(20))).to_string();
                items.push(new);
            }
            (1, Some(id)) => edit(s, &id, when, |t| t.title = format!("{tag} {when}")),
            (2, Some(id)) => edit(s, &id, when, |t| {
                t.done = !t.done;
                t.done_at = Some(at(when));
            }),
            (3, Some(id)) => delete(s, lid, &id, when),
            (4, Some(id)) if to != lid => move_to(s, lid, to, &id, when),
            (5, _) if !s.trash.is_empty() => {
                // Restore one.
                let id = s.trash.keys().nth(r.pick(s.trash.len())).unwrap().clone();
                let entry = s.trash.remove(&id).unwrap();
                let l = &mut set(s, &entry.list).list;
                l.gone.retain(|gone| gone.id != id);
                l.items.push(entry.task);
                edit(s, &id, when, |_| {});
            }
            _ => {}
        }
    }
}

#[test]
fn random_edits_on_two_pcs_meet_and_lose_nothing() {
    for seed in 0..300u64 {
        let mut r = Lcg(seed * 7919 + 1);
        let mut base = base();
        random_edits(&mut base, &mut r, "z", 11);
        let (mut a, mut b) = (base.clone(), base.clone());
        random_edits(&mut a, &mut r, "a", 100);
        let t0 = 100 + to_int::<i64>(r.pick(3));
        random_edits(&mut b, &mut r, "b", t0);
        for known in [Some(&base), None] {
            let x = m(known, &a, &b);
            let mut kept = all_ids(&x.result);
            kept.extend(x.aside.iter().map(|a| a.id.clone()));
            for id in all_ids(&a).union(&all_ids(&b)) {
                assert!(kept.contains(id), "seed {seed}: {id} lost");
            }
        }
    }
}

// ------------------------------------------------ Antigravity review (2026-12)

#[test]
fn a_task_in_both_files_reads_as_todo_core_does() {
    // #7: undone after done (same list): the list copy wins, not the done file.
    let mut done = task("T", 10);
    done.done = true;
    done.done_at = Some(at(10));
    let mut undone = task("T", 20);
    undone.undone_at = Some(at(20));
    let mut s = snap(vec![list("tasks", vec![undone])]);
    done_file(&mut s, "tasks").items.push(done.clone());
    assert!(!get(&m(None, &s, &s), "T").done, "the undone copy shows");
    // Moved out of work's done file into tasks (newer): it stays in tasks.
    let mut moved = done.clone();
    moved.updated = at(30);
    let mut s = snap(vec![list("tasks", vec![moved]), list("work", vec![])]);
    done_file(&mut s, "work").items.push(done);
    assert_eq!(place(&m(None, &s, &s), "T"), Some("tasks"));
}

#[test]
fn new_order_keys_alone_do_not_bring_deleted_things_back() {
    // #12: tidy numbers a list again (no `updated`) on a; b deletes.
    let mut a = base();
    for l in a.lists.values_mut() {
        l.list.order = "q".into();
        for t in &mut l.list.items {
            t.order = format!("k{}", t.id);
        }
    }
    let mut b = base();
    delete(&mut b, "tasks", "A", 30);
    set(&mut b, "work").deleted = Some(NOW - DAY_MS);
    let r = m(Some(&base()), &a, &b);
    assert!(r.result.trash.contains_key("A"), "deleted stays deleted");
    assert!(r.result.lists["work"].deleted.is_some());
    assert!(r.restored_lists.is_empty() && r.aside.is_empty());
    // And a purge.
    let mut c = base();
    purge(&mut c, "B", 40);
    assert_eq!(place(&m(Some(&base()), &a, &c), "B"), None);
}

#[test]
fn a_reminder_or_repeat_never_loses_its_due() {
    // #19: a clears the due, b adds a repeat.
    let mut base = base();
    edit(&mut base, "A", 10, |t| t.due = Due::parse("2026-12-24"));
    let (mut a, mut b) = (base.clone(), base.clone());
    edit(&mut a, "A", 20, |t| t.due = None);
    edit(&mut b, "A", 30, |t| t.repeat = Some(daily()));
    let r = m(Some(&base), &a, &b);
    let t = get(&r, "A");
    assert!(t.repeat.is_some() && t.due.is_some(), "{t:?}");
    let cleared = |x: &Aside| x.task.get("due").is_none_or(Value::is_null);
    assert!(r.aside.iter().any(cleared), "the cleared copy is kept");
}

#[test]
fn done_and_undone_in_the_same_second_stays_undone() {
    // #21
    let (mut a, mut b) = (base(), base());
    for s in [&mut a, &mut b] {
        edit(s, "A", 10, |t| t.done_at = Some(at(10)));
    }
    edit(&mut a, "A", 10, |t| t.done = true);
    edit(&mut b, "A", 10, |t| t.undone_at = Some(at(10)));
    assert!(!get(&m(None, &a, &b), "A").done);
}

#[test]
fn a_purged_list_without_a_base_keeps_what_the_other_side_changed() {
    // #13: c moved A into work and edited W (no base); a deleted and purged work.
    let mut c = base();
    move_to(&mut c, "tasks", "work", "A", 18);
    edit(&mut c, "W", 18, |t| t.title = "w by c".into());
    let mut a = base();
    set(&mut a, "work").deleted = Some(ms_at(20));
    a.purged.insert("list:work".into(), at(21));
    let r = m(None, &c, &a);
    assert!(!r.result.lists.contains_key("work"));
    assert_eq!(place(&r, "A"), Some("tasks"), "back where a has it");
    let kept = r.aside.iter().any(|x| x.task["title"] == "w by c");
    assert!(kept, "the edit is kept aside");
}
