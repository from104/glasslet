//! Changes: every one runs through the core as an [`Op`], with its undo
//! step; writes that cannot reach the disk wait and are tried again.

use glasslet_num::to_int;
use glasslet_todo_core::{Change, Due, Expect, NewTask, Place, Store, WriteError};

use crate::app::{Shared, drop_toast, now_ms, werr};
use crate::i18n::{t, tf};
use crate::view;

/// One change through the core. Each has an inverse, computed before it runs.
#[derive(Clone, Debug)]
pub enum Op {
    Create {
        list: Option<String>,
        new: NewTask,
        bottom: bool,
    },
    Done(String, Option<Due>),
    Undone(String, Option<Due>),
    Delete(String),
    Restore(String),
    Edit(String, Change),
    Move(String, String),
    Order(String, Place),
    /// A new parent (`None`: top level) and a place among the new siblings.
    Parent(String, Option<String>, Place),
    ListAdd(String),
    ListRemove(String),
    ListRestore(String),
    ListName(String, String),
    ListTint(String, String),
    ListOrder(String, Place),
}

/// One undo step: what puts it back, and what does it again.
#[derive(Clone, Debug)]
pub struct Step {
    pub undo: Vec<Op>,
    pub redo: Vec<Op>,
}

fn expect(d: Option<Due>) -> Expect {
    Expect::Due(d)
}

/// Runs one op through the core.
fn run(store: &mut Store, op: &Op, now: i64) -> Result<(), WriteError> {
    match op {
        Op::Create { list, new, bottom } => {
            let id = store.create(list.as_deref(), new.clone(), now)?;
            if *bottom {
                store.reorder(&id, Place::Bottom, now)?;
            }
            Ok(())
        }
        Op::Done(id, d) => store.done(id, expect(*d), now).and_then(|ok| {
            if ok {
                Ok(())
            } else {
                Err(WriteError::Changed(id.clone()))
            }
        }),
        Op::Undone(id, d) => store.undone(id, expect(*d), now).and_then(|ok| {
            if ok {
                Ok(())
            } else {
                Err(WriteError::Changed(id.clone()))
            }
        }),
        Op::Delete(id) => store.delete(id, now),
        Op::Restore(id) => store.restore(id, now),
        Op::Edit(id, ch) => store.edit(id, ch, now),
        Op::Move(id, l) => store.move_to(id, l, now),
        Op::Order(id, p) => store.reorder(id, p.clone(), now),
        Op::Parent(id, p, at) => store.set_parent(id, p.as_deref(), at.clone(), now),
        Op::ListAdd(name) => store.list_add(name, None, now).map(|_| ()),
        Op::ListRemove(l) => store.list_remove(l, now).map(|_| ()),
        Op::ListRestore(l) => store.list_restore(l, now),
        Op::ListName(l, n) => store.list_rename(l, n, now),
        Op::ListTint(l, ti) => store.list_tint(l, ti, now),
        Op::ListOrder(l, p) => store.list_reorder(l, p.clone(), now),
    }
}

/// Where a task sits in its list's hand order, as a place to come back to
/// (among its siblings: subtasks of the same parent, or the top level).
pub fn place_now(store: &Store, id: &str) -> Option<Place> {
    let (li, _) = store.find(id)?;
    let l = &store.lists[li].list;
    let me = l
        .items
        .iter()
        .find(|t0| t0.id == id)
        .and_then(|t0| glasslet_todo_core::tree::parent_in(l, t0));
    let mut keys: Vec<(String, String)> = l
        .items
        .iter()
        .filter(|t0| glasslet_todo_core::tree::parent_in(l, t0) == me)
        .map(|t0| (t0.order.clone(), t0.id.clone()))
        .collect();
    keys.sort();
    let i = keys.iter().position(|k| k.1 == id)?;
    Some(if i == 0 {
        Place::Top
    } else {
        Place::After(keys[i - 1].1.clone())
    })
}

/// Like [`place_now`], after the nearest previous sibling that is not in
/// `skip` (moved in the same step: back later, or not at all).
fn place_now_skip(
    store: &Store,
    id: &str,
    skip: &std::collections::BTreeSet<String>,
) -> Option<Place> {
    let (li, _) = store.find(id)?;
    let l = &store.lists[li].list;
    let me = l
        .items
        .iter()
        .find(|t0| t0.id == id)
        .and_then(|t0| glasslet_todo_core::tree::parent_in(l, t0));
    let mut keys: Vec<(String, String)> = l
        .items
        .iter()
        .filter(|t0| {
            glasslet_todo_core::tree::parent_in(l, t0) == me
                && (t0.id == id || !skip.contains(&t0.id))
        })
        .map(|t0| (t0.order.clone(), t0.id.clone()))
        .collect();
    keys.sort();
    let i = keys.iter().position(|k| k.1 == id)?;
    Some(if i == 0 {
        Place::Top
    } else {
        Place::After(keys[i - 1].1.clone())
    })
}

/// What a cascading op (a parent's done or delete) will take along: its
/// subtasks, with their due (agy review #8). Read before it runs.
fn cascade_before(store: &Store, op: &Op) -> Vec<(String, Option<Due>)> {
    let kids = |id: &str, open: bool| -> Vec<(String, Option<Due>)> {
        let Some((li, glasslet_todo_core::At::Open(_))) = store.find(id) else {
            return Vec::new();
        };
        let l = &store.lists[li].list;
        l.items
            .iter()
            .filter(|t0| {
                glasslet_todo_core::tree::parent_in(l, t0) == Some(id) && (!open || !t0.done)
            })
            .map(|t0| (t0.id.clone(), t0.due))
            .collect()
    };
    match op {
        Op::Done(id, _) => kids(id, true),
        Op::Delete(id) => kids(id, false),
        // Reopening a subtask reopens its finished parent: undo finishes it again.
        Op::Undone(id, _) => store
            .get(id)
            .and_then(|t0| t0.parent.clone())
            .filter(|p| store.get(p).is_some_and(|pt| pt.done))
            .map(|p| vec![(p.clone(), store.get(&p).and_then(|pt| pt.due))])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The ops that undo what the cascade did (read after `op` ran).
fn cascade_undo(store: &Store, op: &Op, kids: Vec<(String, Option<Due>)>) -> Vec<Op> {
    match op {
        // Finished, or a repeat moved on to its next due (agy 2차 #8c).
        Op::Done(..) => kids
            .into_iter()
            .filter(|(c, d)| store.get(c).is_some_and(|t0| t0.done || t0.due != *d))
            .map(|(c, d)| Op::Undone(c, d))
            .collect(),
        Op::Delete(_) => kids
            .into_iter()
            .filter(|(c, _)| store.get(c).is_none() && store.trash.iter().any(|x| x.task.id == *c))
            .map(|(c, _)| Op::Restore(c))
            .collect(),
        Op::Undone(..) => kids
            .into_iter()
            .filter(|(p, _)| store.get(p).is_some_and(|pt| !pt.done))
            .map(|(p, d)| Op::Done(p, d))
            .collect(),
        _ => Vec::new(),
    }
}

/// Runs `op`; returns the ops that undo it (the op first, then what its
/// cascade took).
fn run_undoable(
    store: &mut Store,
    op: &Op,
    now: i64,
    batch: &std::collections::BTreeSet<String>,
) -> Result<Vec<Op>, WriteError> {
    let mut inv = inverse(store, op, batch);
    let kids = cascade_before(store, op);
    run(store, op, now)?;
    inv.extend(cascade_undo(store, op, kids));
    Ok(inv)
}

/// The ops that undo `op`, from the state before it runs. `batch`: the
/// ids the same step changes.
fn inverse(store: &Store, op: &Op, batch: &std::collections::BTreeSet<String>) -> Vec<Op> {
    if let Op::Move(id, _) = op {
        // Back to its list, and to its parent and place there: a subtask
        // moved alone leaves its parent (agy review #8).
        let Some(old) = store.list_of(id).map(|l| l.id.clone()) else {
            return Vec::new();
        };
        let mut v = vec![Op::Move(id.clone(), old)];
        if let Some(place) = place_now_skip(store, id, batch) {
            v.push(match store.parent_of(id) {
                Some(p) => Op::Parent(id.clone(), Some(p), place),
                None => Op::Order(id.clone(), place),
            });
        }
        return v;
    }
    inverse_one(store, op).into_iter().collect()
}

fn inverse_one(store: &Store, op: &Op) -> Option<Op> {
    Some(match op {
        Op::Create { .. } | Op::ListAdd(_) => return None,
        Op::Done(id, d) => Op::Undone(id.clone(), *d),
        Op::Undone(id, d) => Op::Done(id.clone(), *d),
        Op::Delete(id) => Op::Restore(id.clone()),
        Op::Restore(id) => Op::Delete(id.clone()),
        Op::Edit(id, ch) => {
            let t0 = store.get(id)?;
            Op::Edit(
                id.clone(),
                Change {
                    title: ch.title.as_ref().map(|_| t0.title.clone()),
                    note: ch.note.as_ref().map(|_| t0.note.clone()),
                    due: ch.due.as_ref().map(|_| t0.due),
                    remind: ch.remind.as_ref().map(|_| t0.remind.clone()),
                    repeat: ch.repeat.as_ref().map(|_| t0.repeat.clone()),
                    star: ch.star.map(|_| t0.star),
                    tags: ch.tags.as_ref().map(|_| t0.tags.clone()),
                    links: ch.links.as_ref().map(|_| t0.links.clone()),
                },
            )
        }
        Op::Move(id, _) => Op::Move(id.clone(), store.list_of(id)?.id.clone()),
        Op::Order(id, _) => Op::Order(id.clone(), place_now(store, id)?),
        Op::Parent(id, _, _) => Op::Parent(id.clone(), store.parent_of(id), place_now(store, id)?),
        Op::ListRemove(l) => Op::ListRestore(l.clone()),
        Op::ListRestore(l) => Op::ListRemove(l.clone()),
        Op::ListName(l, _) => Op::ListName(l.clone(), store.list(l)?.name.clone()),
        Op::ListTint(l, _) => Op::ListTint(l.clone(), store.list(l)?.tint.clone()),
        Op::ListOrder(l, _) => {
            let i = store.list_index(l)?;
            Op::ListOrder(
                l.clone(),
                if i == 0 {
                    Place::Top
                } else {
                    Place::After(store.lists[i - 1].list.id.clone())
                },
            )
        }
    })
}

pub fn kept_back(e: &WriteError) -> bool {
    matches!(e, WriteError::Busy | WriteError::Io(_))
}

/// Why [`apply_r`] did not write: kept to retry, or refused (toasted).
pub enum Fail {
    Kept,
    Refused(WriteError),
}

/// Runs ops as one undo step (extra inverse ops come first in the undo).
/// A write that cannot reach the disk is kept and retried ("저장 안 됨").
pub fn apply(app: &Shared, ops: Vec<Op>, extra_undo: Vec<Op>) -> bool {
    apply_r(app, ops, extra_undo, false).is_ok()
}

/// `asks`: the caller asks about an outside change itself (no toast for it).
pub fn apply_r(app: &Shared, ops: Vec<Op>, extra_undo: Vec<Op>, asks: bool) -> Result<(), Fail> {
    // Writes that wait go first: a newer one must not land before them
    // and then be overwritten by the retry.
    if !app.borrow().pending.is_empty() {
        drain_pending(app);
        if !app.borrow().pending.is_empty() {
            app.borrow_mut().pending.extend(ops);
            unsaved_banner(app);
            return Err(Fail::Kept);
        }
    }
    let now = now_ms();
    let mut done_ops = Vec::new();
    let mut undo = Vec::new();
    let mut r = Ok(());
    {
        let mut a = app.borrow_mut();
        let batch: std::collections::BTreeSet<String> = ops
            .iter()
            .map(|op| op_id(op).to_string())
            .filter(|i| !i.is_empty())
            .collect();
        for (i, op) in ops.iter().enumerate() {
            match run_undoable(&mut a.store, op, now, &batch) {
                Ok(inv) => {
                    done_ops.push(op.clone());
                    undo.splice(0..0, inv);
                }
                Err(e) if kept_back(&e) => {
                    a.pending.extend(ops[i..].iter().cloned());
                    a.retry_wait = 1;
                    a.retry_at = now + 1000;
                    r = Err(Fail::Kept);
                    break;
                }
                Err(e) => {
                    if !(asks && matches!(e, WriteError::Changed(_))) {
                        let m = werr(&e);
                        a.toast(&m, 1, "");
                    }
                    r = Err(Fail::Refused(e));
                    break;
                }
            }
        }
        let mut u = extra_undo;
        u.extend(undo);
        if !done_ops.is_empty() {
            a.push_step(Step {
                undo: u,
                redo: done_ops,
            });
        }
    }
    unsaved_banner(app);
    r
}

pub fn unsaved_banner(app: &Shared) {
    let a = app.borrow();
    let text = if a.pending.is_empty() {
        String::new()
    } else {
        tf(
            "Not saved: {} changes wait (the disk or lock failed)",
            &[&a.pending.len().to_string()],
        )
    };
    a.ui.set_unsaved(text.into());
}

/// Writes what waits, in order, as far as it goes.
pub fn drain_pending(app: &Shared) {
    let ops = std::mem::take(&mut app.borrow_mut().pending);
    if ops.is_empty() {
        return;
    }
    let now = now_ms();
    let mut left = Vec::new();
    {
        let mut a = app.borrow_mut();
        for (i, op) in ops.iter().enumerate() {
            match run(&mut a.store, op, now) {
                Ok(()) => {}
                Err(e) if kept_back(&e) => {
                    left.extend(ops[i..].iter().cloned());
                    break;
                }
                Err(e) => {
                    let m = werr(&e);
                    a.toast(&m, 1, "");
                }
            }
        }
        if left.is_empty() {
            a.retry_wait = 0;
            a.toast(t("Saved"), 0, "");
        } else {
            a.retry_wait = (a.retry_wait * 2).clamp(1, 30);
            a.retry_at = now + to_int::<i64>(a.retry_wait) * 1000;
        }
        a.pending = left;
    }
    unsaved_banner(app);
}

pub fn retry(app: &Shared) {
    if app.borrow().pending.is_empty() {
        return;
    }
    drain_pending(app);
    view::refresh(app);
}

/// Runs an undo or redo side; a write that cannot reach the disk waits
/// with the rest (in order), so the step still moves to the other stack.
fn run_step(app: &Shared, ops: &[Op]) {
    let now = now_ms();
    let waiting = !app.borrow().pending.is_empty();
    let mut a = app.borrow_mut();
    if waiting {
        a.pending.extend(ops.iter().cloned());
        return;
    }
    for (i, op) in ops.iter().enumerate() {
        match run(&mut a.store, op, now) {
            Ok(()) => {}
            Err(e) if kept_back(&e) => {
                a.pending.extend(ops[i..].iter().cloned());
                a.retry_wait = 1;
                a.retry_at = now + 1000;
                break;
            }
            Err(e) => {
                let m = tf("A step was skipped: {}", &[&werr(&e)]);
                a.toast(&m, 1, "");
            }
        }
    }
}

pub fn undo(app: &Shared) {
    let Some(step) = app.borrow_mut().undo.pop() else {
        app.borrow_mut().toast(t("Nothing to undo"), 0, "");
        return;
    };
    run_step(app, &step.undo);
    {
        let mut a = app.borrow_mut();
        a.linger.clear();
        a.redo.push(step);
    }
    unsaved_banner(app);
    // The toast's Undo is spent.
    let spent: Vec<i32> = app
        .borrow()
        .toasts
        .iter()
        .filter(|x| x.action == "undo")
        .map(|x| x.id)
        .collect();
    for id in spent {
        drop_toast(app, id);
    }
    view::refresh(app);
    view::fill_detail(app);
}

pub fn redo(app: &Shared) {
    let Some(step) = app.borrow_mut().redo.pop() else {
        app.borrow_mut().toast(t("Nothing to redo"), 0, "");
        return;
    };
    run_step(app, &step.redo);
    app.borrow_mut().undo.push(step);
    unsaved_banner(app);
    view::refresh(app);
    view::fill_detail(app);
}

pub fn op_id(op: &Op) -> &str {
    match op {
        Op::Done(i, _)
        | Op::Undone(i, _)
        | Op::Delete(i)
        | Op::Restore(i)
        | Op::Edit(i, _)
        | Op::Move(i, _)
        | Op::Order(i, _) => i,
        _ => "",
    }
}

#[cfg(test)]
mod undo_tests {
    //! Undo of cascading subtask ops (agy review #8).
    use super::*;
    use glasslet_cal_core::Date;

    const NOW: i64 = 1_780_000_000_000;

    fn tmp() -> (std::path::PathBuf, Store) {
        let p =
            std::env::temp_dir().join(format!("glasslet-todo-undo-{}", glasslet_shell::id::new()));
        std::fs::create_dir_all(&p).unwrap();
        (p.clone(), Store::load(glasslet_todo_core::Roots::under(&p)))
    }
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
    /// One step as `apply_r` runs it, then its undo as `run_step` does.
    fn step_and_undo(s: &mut Store, ops: Vec<Op>) {
        let batch = ops.iter().map(|op| op_id(op).to_string()).collect();
        let mut undo = Vec::new();
        for op in &ops {
            let inv = run_undoable(s, op, NOW, &batch).unwrap();
            undo.splice(0..0, inv);
        }
        for op in &undo {
            run(s, op, NOW + 1).unwrap();
        }
    }

    #[test]
    fn undo_brings_back_the_subtasks_a_delete_or_done_took() {
        let (dir, mut s) = tmp();
        let p = add(&mut s, "p", None);
        let c1 = add(&mut s, "c1", Some(&p));
        let c2 = add(&mut s, "c2", Some(&p));
        step_and_undo(&mut s, vec![Op::Delete(p.clone())]);
        for c in [&c1, &c2] {
            assert_eq!(
                s.parent_of(c).as_deref(),
                Some(p.as_str()),
                "{c} back under p"
            );
        }
        assert!(s.trash.is_empty());
        step_and_undo(&mut s, vec![Op::Done(p.clone(), None)]);
        for id in [&p, &c1, &c2] {
            assert!(!s.get(id).unwrap().done, "{id} open again");
        }
        // Reopening a subtask reopened its parent; undo finishes both again.
        s.done(&p, Expect::Any, NOW).unwrap();
        step_and_undo(&mut s, vec![Op::Undone(c1.clone(), None)]);
        assert!(s.get(&p).unwrap().done && s.get(&c1).unwrap().done);
        s.undone(&p, Expect::Any, NOW).unwrap();
        for c in [&c1, &c2] {
            s.undone(c, Expect::Any, NOW).unwrap();
        }
        // A subtask finished before stays finished.
        s.done(&c2, Expect::Any, NOW).unwrap();
        step_and_undo(&mut s, vec![Op::Done(p.clone(), None)]);
        assert!(!s.get(&c1).unwrap().done && s.get(&c2).unwrap().done);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn undo_of_a_parents_done_takes_back_a_repeating_subtasks_step() {
        // agy 2차 #8c: the cascade moved a repeating subtask to its next
        // due (not done); the undo put only finished ones back.
        let (dir, mut s) = tmp();
        let p = add(&mut s, "p", None);
        let rule = glasslet_cal_core::rule::Rule::parse("FREQ=DAILY").unwrap();
        let due = Some(Due::day(Date {
            y: 2026,
            m: 5,
            d: 28,
        }));
        let new = NewTask {
            title: "c".into(),
            parent: Some(p.clone()),
            due,
            repeat: Some(glasslet_todo_core::Repeat::new(
                &rule,
                glasslet_todo_core::RepeatFrom::Due,
                None,
            )),
            ..NewTask::default()
        };
        let c = s.create(None, new, NOW).unwrap();
        step_and_undo(&mut s, vec![Op::Done(p.clone(), None)]);
        assert!(!s.get(&p).unwrap().done);
        assert_eq!(s.get(&c).unwrap().due, due, "the repeat is back at its due");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reopening_a_parent_and_its_subtask_together_goes_parent_first() {
        // agy 2차 #8b: the subtask first reopens the parent, whose own
        // reopen then fails; check_targets puts parents first.
        let (dir, mut s) = tmp();
        let p = add(&mut s, "p", None);
        let c = add(&mut s, "c", Some(&p));
        s.done(&p, Expect::Any, NOW).unwrap();
        assert!(run(&mut s, &Op::Undone(c.clone(), None), NOW).is_ok());
        assert!(matches!(
            run(&mut s, &Op::Undone(p.clone(), None), NOW),
            Err(WriteError::Changed(_))
        ));
        s.done(&p, Expect::Any, NOW).unwrap();
        step_and_undo(
            &mut s,
            vec![Op::Undone(p.clone(), None), Op::Undone(c.clone(), None)],
        );
        assert!(s.get(&p).unwrap().done && s.get(&c).unwrap().done);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn undo_of_a_move_puts_a_subtask_back_under_its_parent_in_place() {
        let (dir, mut s) = tmp();
        let other = s.list_add("other", None, NOW).unwrap();
        let p = add(&mut s, "p", None);
        let c1 = add(&mut s, "c1", Some(&p));
        let c2 = add(&mut s, "c2", Some(&p));
        let c3 = add(&mut s, "c3", Some(&p));
        step_and_undo(&mut s, vec![Op::Move(c2.clone(), other.clone())]);
        assert_eq!(
            s.list_of(&c2).unwrap().id,
            glasslet_todo_core::store::DEFAULT_LIST
        );
        assert_eq!(s.children_of(&p), [c1.clone(), c2.clone(), c3.clone()]);
        // Two moved in one step come back in place too.
        step_and_undo(
            &mut s,
            vec![
                Op::Move(c1.clone(), other.clone()),
                Op::Move(c2.clone(), other.clone()),
            ],
        );
        assert_eq!(s.children_of(&p), [c1, c2, c3]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
