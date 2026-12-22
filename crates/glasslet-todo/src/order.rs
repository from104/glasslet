//! Hand order: one place up or down, V's move mode, top and bottom.

use glasslet_num::{to_index, to_int};
use glasslet_todo_core::{Place, View};
use slint::SharedString;

use crate::app::Shared;
use crate::i18n::{t, tf};
use crate::ops::{Op, Step, apply, place_now};
use crate::pick::shown_ids;
use crate::{tree_ui, view};

/// Alt+↑↓ and V: one place up or down, inside a list's hand order.
pub fn shift_order(app: &Shared, n: i32) -> bool {
    let ordered = {
        let a = app.borrow();
        a.search.is_none() && a.filter == View::All
    };
    if !ordered {
        app.borrow_mut()
            .toast(t("Date views cannot be reordered"), 0, "");
        return true;
    }
    let (id, other, up) = {
        let a = app.borrow();
        let Some(id) = a.cursor.clone() else {
            return false;
        };
        let Some(li) = a.store.find(&id).map(|x| x.0) else {
            return false;
        };
        if !tree_ui::hand_sorted(&a) {
            drop(a);
            app.borrow_mut().toast(
                t("Sorted lists keep their order: choose My order to move tasks"),
                0,
                "",
            );
            return true;
        }
        // Neighbours: open rows of the same list and parent, as shown.
        let par = a.store.parent_of(&id);
        let same: Vec<String> = shown_ids(&a)
            .into_iter()
            .filter(|i| {
                a.store.find(i).is_some_and(|(l, _)| l == li)
                    && a.store.get(i).is_some_and(|t0| !t0.done)
                    && a.store.parent_of(i) == par
            })
            .collect();
        let Some(i) = same.iter().position(|x| *x == id) else {
            return false;
        };
        // Ctrl+Shift+↑↓, V's Home/End: to the first or last place.
        let j = (to_int::<i64>(i) + i64::from(n)).clamp(0, to_int::<i64>(same.len()) - 1);
        if j == to_int::<i64>(i) {
            return true;
        }
        (id, same[to_index(j)].clone(), n < 0)
    };
    let place = if up {
        Place::Before(other)
    } else {
        Place::After(other)
    };
    let moving = app.borrow().moving.is_some();
    let before = app.borrow().undo.len();
    apply(app, vec![Op::Order(id.clone(), place)], vec![]);
    if moving {
        // V makes one undo step when it ends, not one per arrow.
        let mut a = app.borrow_mut();
        if a.undo.len() > before {
            a.undo.pop();
        }
    }
    view::refresh(app);
    view::keep_in_view(app);
    true
}

pub fn start_move(app: &Shared) -> bool {
    let id = app.borrow().cursor.clone();
    let Some(id) = id else { return false };
    let ordered = {
        let a = app.borrow();
        a.search.is_none() && a.filter == View::All
    };
    if !ordered {
        app.borrow_mut()
            .toast(t("Date views cannot be reordered"), 0, "");
        return true;
    }
    // A sorted list: no move mode whose every step is refused (agy review #24).
    if !tree_ui::hand_sorted(&app.borrow()) {
        app.borrow_mut().toast(
            t("Sorted lists keep their order: choose My order to move tasks"),
            0,
            "",
        );
        return true;
    }
    // A finished task has no hand order to move in.
    if app.borrow().store.get(&id).is_none_or(|t0| t0.done) {
        return false;
    }
    {
        let mut a = app.borrow_mut();
        let title = a
            .store
            .get(&id)
            .map(|t0| t0.title.clone())
            .unwrap_or_default();
        a.move_start = place_now(&a.store, &id);
        a.moving = Some(id);
        a.ui.set_moving_text(tf("Moving “{}”: ↑ ↓, then Enter or Esc", &[&title]).into());
    }
    view::mark(app);
    view::render(app);
    true
}

/// V ends: where the task is now stays, as one undo step.
pub fn end_move(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        let id = a.moving.take();
        let start = a.move_start.take();
        if let (Some(id), Some(start)) = (id, start) {
            let now = place_now(&a.store, &id);
            if let Some(now) = now.filter(|p| *p != start) {
                a.push_step(Step {
                    undo: vec![Op::Order(id.clone(), start)],
                    redo: vec![Op::Order(id, now)],
                });
            }
        }
        a.ui.set_moving_text(SharedString::new());
    }
    view::mark(app);
    view::render(app);
}

pub fn cancel_move(app: &Shared) {
    let back = {
        let mut a = app.borrow_mut();
        let id = a.moving.take();
        let start = a.move_start.take();
        a.ui.set_moving_text(SharedString::new());
        id.zip(start)
            .filter(|(id, start)| place_now(&a.store, id).as_ref() != Some(start))
    };
    if let Some((id, start)) = back {
        let before = app.borrow().undo.len();
        apply(app, vec![Op::Order(id, start)], vec![]);
        let mut a = app.borrow_mut();
        if a.undo.len() > before {
            a.undo.pop();
        }
    }
    view::refresh(app);
    view::mark(app);
    view::render(app);
}

pub fn reorder_to(app: &Shared, ids: Vec<String>, top: bool) {
    // Only where hand order shows: never an unseen change (agy review #24).
    let refused = {
        let a = app.borrow();
        if a.search.is_some() || a.filter != View::All {
            Some(t("Date views cannot be reordered"))
        } else if !tree_ui::hand_sorted(&a) {
            Some(t(
                "Sorted lists keep their order: choose My order to move tasks",
            ))
        } else {
            None
        }
    };
    if let Some(m) = refused {
        app.borrow_mut().toast(m, 0, "");
        return;
    }
    let ids: Vec<String> = {
        let a = app.borrow();
        ids.into_iter()
            .filter(|i| a.store.get(i).is_some_and(|t0| !t0.done))
            .collect()
    };
    let ops: Vec<Op> = if top {
        ids.iter()
            .rev()
            .map(|i| Op::Order(i.clone(), Place::Top))
            .collect()
    } else {
        ids.iter()
            .map(|i| Op::Order(i.clone(), Place::Bottom))
            .collect()
    };
    apply(app, ops, vec![]);
    view::refresh(app);
    view::keep_in_view(app);
}
