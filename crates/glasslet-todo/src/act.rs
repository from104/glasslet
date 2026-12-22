//! Task actions: check, delete, star, move, due and reminder.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use glasslet_cal_core::Date;
use glasslet_todo_core::{Change, Due, Remind, View};

use crate::app::{App, Linger, Shared};
use crate::i18n::{t, tf};
use crate::ops::{Op, apply, op_id};
use crate::pick::{set_cursor, shown_ids, targets};
use crate::view;

/// How long a finished row stays before it folds away.
const LINGER_MS: u64 = 800;

thread_local! {
    static LINGER_SEQ: Cell<u64> = const { Cell::new(0) };
}

pub fn due_of(app: &App, id: &str) -> Option<Due> {
    app.store.get(id).and_then(|t0| t0.due)
}

pub fn check(app: &Shared, id: &str) {
    let (done, due, lingering) = {
        let a = app.borrow();
        let Some(t0) = a.store.get(id) else { return };
        (
            t0.done,
            t0.due,
            a.linger.iter().any(|l| l.id == id && !l.leaving),
        )
    };
    if done {
        // A second press while it lingers takes it back.
        app.borrow_mut().linger.retain(|l| l.id != id);
        apply(app, vec![Op::Undone(id.to_string(), due)], vec![]);
        let _ = lingering;
        view::refresh(app);
        view::fill_detail(app);
        return;
    }
    let index = app
        .borrow()
        .built
        .iter()
        .position(|b| b.task.as_deref() == Some(id))
        .unwrap_or(0);
    if !apply(app, vec![Op::Done(id.to_string(), due)], vec![]) {
        view::refresh(app);
        return;
    }
    // A repeat stays open (its next occurrence): no lingering row, whose
    // second press would finish the next one too.
    let next = app
        .borrow()
        .store
        .get(id)
        .filter(|t0| !t0.done)
        .and_then(|t0| t0.due);
    if let Some(d) = next {
        let today = view::today(&app.borrow());
        let when = view::due_text(&app.borrow(), &d, today);
        app.borrow_mut()
            .toast(&tf("Done; next on {}", &[&when]), 0, "undo");
    }
    let linger = {
        let a = app.borrow();
        next.is_none() && !a.settings.no_linger && a.filter != View::Done && a.search.is_none()
    };
    if linger {
        let seq = LINGER_SEQ.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        app.borrow_mut().linger.push(Linger {
            id: id.to_string(),
            index,
            leaving: false,
            seq,
        });
        let w = Rc::downgrade(app);
        slint::Timer::single_shot(Duration::from_millis(LINGER_MS), move || {
            if let Some(app) = w.upgrade() {
                fold_away(&app, seq);
            }
        });
    }
    view::refresh(app);
    view::fill_detail(app);
}

/// A repeat record's circle: the open task goes back to that occurrence
/// and the record goes (TODO-DESIGN §6).
pub fn restore_record(app: &Shared, rec: &str) {
    let (id, occ) = glasslet_shell::id::split(rec);
    let Some(occ) = occ.and_then(Due::parse) else {
        return;
    };
    if apply(app, vec![Op::Undone(id.to_string(), Some(occ))], vec![]) {
        app.borrow_mut()
            .toast(t("The repeat is back at that date"), 0, "undo");
    }
    view::refresh(app);
    view::fill_detail(app);
}

/// The lingering row folds (height to 0), then leaves.
fn fold_away(app: &Shared, seq: u64) {
    {
        let mut a = app.borrow_mut();
        let Some(l) = a.linger.iter_mut().find(|l| l.seq == seq) else {
            return;
        };
        l.leaving = true;
    }
    view::refresh(app);
    let w = Rc::downgrade(app);
    let ms = if app.borrow().settings.motion { 260 } else { 0 };
    slint::Timer::single_shot(Duration::from_millis(ms), move || {
        if let Some(app) = w.upgrade() {
            app.borrow_mut().linger.retain(|l| l.seq != seq);
            view::refresh(&app);
        }
    });
}

pub fn check_targets(app: &Shared) {
    let ids = targets(&app.borrow());
    if ids.len() == 1 {
        check(app, &ids[0]);
        return;
    }
    if ids.is_empty() {
        return;
    }
    // Several: all done, or all back when all were done.
    let ops: Vec<Op> = {
        let a = app.borrow();
        let all_done = ids.iter().all(|i| a.store.get(i).is_some_and(|t0| t0.done));
        // A subtask whose parent is chosen too goes with it (the cascade).
        let mut ids: Vec<&String> = ids
            .iter()
            .filter(|i| all_done || a.store.parent_of(i).is_none_or(|p| !ids.contains(&p)))
            .collect();
        // Back: parents first. A subtask reopened first reopens its parent
        // too, and the parent's own reopen then fails (agy 2차 #8b).
        ids.sort_by_key(|i| a.store.get(i).is_some_and(|t0| t0.parent.is_some()));
        ids.iter()
            .map(|i| {
                if all_done {
                    Op::Undone((*i).clone(), due_of(&a, i))
                } else {
                    Op::Done((*i).clone(), due_of(&a, i))
                }
            })
            .filter(|op| {
                matches!(op, Op::Undone(..)) || a.store.get(op_id(op)).is_some_and(|t0| !t0.done)
            })
            .collect()
    };
    let n = ops.len();
    if apply(app, ops, vec![]) {
        app.borrow_mut()
            .toast(&tf("{} tasks changed", &[&n.to_string()]), 0, "undo");
    }
    view::refresh(app);
    view::fill_detail(app);
}

pub fn delete(app: &Shared, ids: Vec<String>) {
    // A subtask whose parent goes too goes with it (the cascade): no
    // second delete that finds it gone (agy review #8).
    let ids: Vec<String> = {
        let a = app.borrow();
        ids.iter()
            .filter(|i| a.store.parent_of(i).is_none_or(|p| !ids.contains(&p)))
            .cloned()
            .collect()
    };
    if ids.is_empty() {
        return;
    }
    let title = app
        .borrow()
        .store
        .get(&ids[0])
        .map(|t0| t0.title.clone())
        .unwrap_or_default();
    let ops = ids.iter().map(|i| Op::Delete(i.clone())).collect();
    if !apply(app, ops, vec![]) {
        view::refresh(app);
        return;
    }
    let msg = if ids.len() == 1 {
        tf("“{}” went to the trash", &[&title])
    } else {
        tf("{} tasks went to the trash", &[&ids.len().to_string()])
    };
    app.borrow_mut().toast(&msg, 2, "undo");
    {
        let mut a = app.borrow_mut();
        if a.detail.as_ref().is_some_and(|d| ids.contains(d)) {
            a.detail = None;
            a.detail_dirty.clear();
            a.ui.set_detail_open(false);
            // The panel's button had the focus; keys must still arrive.
            a.ui.invoke_focus_keys();
        }
    }
    // The cursor goes to the next row.
    let next = {
        let a = app.borrow();
        let all = shown_ids(&a);
        let i = all.iter().position(|x| *x == ids[0]).unwrap_or(0);
        all.iter()
            .skip(i)
            .find(|x| !ids.contains(x))
            .cloned()
            .or_else(|| all.iter().take(i).rev().find(|x| !ids.contains(x)).cloned())
    };
    view::refresh(app);
    if let Some(n) = next {
        set_cursor(app, &n, false);
    }
}

pub fn set_star(app: &Shared, ids: Vec<String>, on: bool) {
    let ops: Vec<Op> = {
        let a = app.borrow();
        ids.iter()
            .filter(|i| a.store.get(i).is_some_and(|t0| t0.star != on))
            .map(|i| {
                Op::Edit(
                    i.clone(),
                    Change {
                        star: Some(on),
                        ..Change::default()
                    },
                )
            })
            .collect()
    };
    if !ops.is_empty() {
        apply(app, ops, vec![]);
    }
    view::refresh(app);
    view::fill_detail(app);
}

pub fn star(app: &Shared, ids: Vec<String>) {
    let ops: Vec<Op> = {
        let a = app.borrow();
        let on = ids
            .iter()
            .any(|i| a.store.get(i).is_some_and(|t0| !t0.star));
        ids.iter()
            .map(|i| {
                Op::Edit(
                    i.clone(),
                    Change {
                        star: Some(on),
                        ..Change::default()
                    },
                )
            })
            .collect()
    };
    apply(app, ops, vec![]);
    view::refresh(app);
    view::fill_detail(app);
}

pub fn move_to_list(app: &Shared, ids: Vec<String>, list: &str) {
    let ops: Vec<Op> = {
        let a = app.borrow();
        // A subtask whose parent moves too goes along with it, still its
        // subtask: moved alone first it would leave the parent (agy 2차 #8a).
        ids.iter()
            .filter(|i| {
                a.store.list_of(i).is_some_and(|l| l.id != list)
                    && a.store.parent_of(i).is_none_or(|p| !ids.contains(&p))
            })
            .map(|i| Op::Move(i.clone(), list.to_string()))
            .collect()
    };
    let n = ops.len();
    if n == 0 {
        return;
    }
    if apply(app, ops, vec![]) {
        let name = app
            .borrow()
            .store
            .list(list)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        app.borrow_mut()
            .toast(&tf("Moved to {}", &[&name]), 0, "undo");
    }
    view::refresh(app);
    view::fill_detail(app);
}

pub fn set_due(app: &Shared, ids: Vec<String>, date: Option<Date>) {
    let ops: Vec<Op> = {
        let a = app.borrow();
        ids.iter()
            .filter_map(|i| {
                let t0 = a.store.get(i)?;
                let due = date.map(|d| Due {
                    date: d,
                    time: t0.due.and_then(|x| x.time),
                });
                let mut ch = Change {
                    due: Some(due),
                    ..Change::default()
                };
                if due.is_none() && t0.remind.is_some() {
                    ch.remind = Some(None);
                }
                if due.is_none() && t0.repeat.is_some() {
                    ch.repeat = Some(None);
                }
                // A first due takes the default reminder (§3 settings).
                if t0.due.is_none() && due.is_some() && t0.remind.is_none() {
                    ch.remind = Some(default_remind(&a, due));
                }
                Some(Op::Edit(i.clone(), ch))
            })
            .collect()
    };
    apply(app, ops, vec![]);
    view::refresh(app);
    view::fill_detail(app);
}

pub fn default_remind(a: &App, due: Option<Due>) -> Option<Remind> {
    let due = due?;
    if a.settings.remind.is_empty() {
        return None;
    }
    if due.time.is_some() {
        Remind::parse(&a.settings.remind)
    } else {
        Remind::parse("0d@09:00")
    }
}

pub fn set_time(app: &Shared, id: &str, time: Option<(u8, u8)>) {
    let ch = {
        let a = app.borrow();
        let Some(t0) = a.store.get(id) else { return };
        let Some(d) = t0.due else { return };
        let mut ch = Change {
            due: Some(Some(Due { date: d.date, time })),
            ..Change::default()
        };
        // A reminder in minutes needs a time; a day's reminder needs none.
        if let Some(r) = &t0.remind
            && time.is_none()
            && !r.text().contains('@')
        {
            ch.remind = Some(Remind::parse("0d@09:00"));
        }
        ch
    };
    apply(app, vec![Op::Edit(id.to_string(), ch)], vec![]);
    view::refresh(app);
    view::fill_detail(app);
}

pub fn set_remind(app: &Shared, ids: Vec<String>, r: &str) {
    let ops: Vec<Op> = ids
        .iter()
        .map(|i| {
            Op::Edit(
                i.clone(),
                Change {
                    remind: Some(Remind::parse(r)),
                    ..Change::default()
                },
            )
        })
        .collect();
    apply(app, ops, vec![]);
    view::refresh(app);
    view::fill_detail(app);
}
