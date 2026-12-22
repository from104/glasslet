//! What the window shows: the side bar, the rows (a window of them, each at
//! its place), the detail panel. Built from the core's views; nothing here
//! changes data.

mod board;
mod panel;
mod rows;
mod text;

use std::rc::Rc;

use glasslet_cal_core::Date;
use glasslet_num::to_int;
use glasslet_todo_core::View;
use slint::{Color, ComponentHandle, Model, ModelRc, VecModel};

pub use board::{Board, COL_STRIDE, board_lists, board_show_current, current_list, rows_of};
pub use panel::{SIDE_ROW, SIDE_TOP, SIDE_VIEWS, fill_detail, heading, side};
pub use rows::{Built, build, conflict_name, height, show_list};
pub use text::{date_text, due_text, remind_text, wd_name};

use crate::app::{App, Shared, Where};
use crate::i18n::t;
use crate::{TaskRow, Tint, Tints};
use board::{board_keep, build_board, render_board};

pub fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn tint_named(all: &[Tint], name: &str) -> Tint {
    all.iter()
        .find(|t| t.name == name)
        .cloned()
        .unwrap_or_else(|| all.get(1).cloned().unwrap_or_default())
}

pub fn accent(app: &App, tint: &str) -> Color {
    let all: Vec<Tint> = app.ui.global::<Tints>().get_all().iter().collect();
    tint_named(&all, tint).accent
}

pub fn today(app: &App) -> Date {
    app.store.zone.today(crate::app::now_ms())
}

pub fn empty_text(app: &App) -> String {
    if app.filter_ids.is_some() && app.search.is_none() {
        return t("No task matches this filter").into();
    }
    if app.search.is_some() {
        return t("No task matches. Words: @list #tag ! done overdue").into();
    }
    match &app.at {
        Where::View(View::Upcoming) => {
            t("Nothing due later. Tasks with a due after today show here.").into()
        }
        Where::View(View::Overdue) => t("Nothing overdue.").into(),
        Where::View(View::Done) => t("Finished tasks gather here.").into(),
        _ if crate::platform::MOBILE => t("No tasks yet. Tap + to add one.").into(),
        _ => t("Press N or click Add a task").into(),
    }
}

/// The rows again from the store, then placed.
pub fn refresh(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        // One box stays ticked, and only boxes of lists that exist (§25.3).
        let order: Vec<String> = a.store.lists.iter().map(|e| e.list.id.clone()).collect();
        let keep = match &a.at {
            Where::List(l) => Some(l.clone()),
            Where::View(_) => None,
        };
        let before = a.hidden.len();
        glasslet_todo_core::ticks::repair(&order, &mut a.hidden, keep.as_deref());
        let mut moved = a.hidden.len() != before;
        match a.at.clone() {
            // The list shown went (trash, undo of its making, removed
            // outside): its neighbour on the board takes the focus.
            Where::List(l) if a.store.list(&l).is_none() => {
                let place = a.at_place;
                let next = glasslet_todo_core::ticks::focus_after(&order, &a.hidden, &l, place)
                    .or_else(|| order.first().cloned());
                a.at = match next {
                    Some(n) => Where::List(n),
                    None => Where::View(a.filter),
                };
                a.cursor = None;
                a.sel.clear();
                moved = true;
            }
            // No list yet (a first run) and now one: show it.
            Where::View(_) if !order.is_empty() => {
                let first = order
                    .iter()
                    .find(|o| !a.hidden.contains(o))
                    .unwrap_or(&order[0])
                    .clone();
                a.at = Where::List(first);
                moved = true;
            }
            _ => {}
        }
        if let Where::List(l) = &a.at {
            a.at_place = order.iter().position(|o| o == l).unwrap_or(0);
        }
        if moved {
            a.save_view();
        }
        // The task in the panel went: no ghost panel whose buttons all fail.
        if a.detail
            .as_deref()
            .is_some_and(|d| a.store.get(d).is_none())
        {
            a.detail = None;
            a.detail_dirty.clear();
            a.detail_timer.stop();
            a.ui.set_detail_open(false);
            a.ui.invoke_focus_keys();
        }
    }
    let built = build(&mut app.borrow_mut());
    {
        let mut a = app.borrow_mut();
        // The cursor and selection only hold tasks still shown.
        let ids: std::collections::HashSet<&str> =
            built.iter().filter_map(|b| b.task.as_deref()).collect();
        // A cursor whose row went (done, deleted, moved) goes to the row now at its place.
        let lost = a.cursor.as_deref().is_some_and(|c| !ids.contains(c));
        if lost {
            let old: Vec<&str> = a
                .built
                .iter()
                .filter(|b| b.row.kind == 0)
                .filter_map(|b| b.task.as_deref())
                .collect();
            let i = a
                .cursor
                .as_deref()
                .and_then(|c| old.iter().position(|x| *x == c))
                .unwrap_or(0);
            let new: Vec<&str> = built
                .iter()
                .filter(|b| b.row.kind == 0)
                .filter_map(|b| b.task.as_deref())
                .collect();
            let next = new
                .get(i)
                .or(new.last())
                .map(std::string::ToString::to_string);
            a.sel.clear();
            if let Some(n) = &next {
                a.sel.insert(n.clone());
            }
            a.cursor = next;
        }
        let keep: Vec<String> = a
            .sel
            .iter()
            .filter(|s| ids.contains(s.as_str()))
            .cloned()
            .collect();
        a.sel = keep.into_iter().collect();
        if a.cursor.as_deref().is_some_and(|c| !ids.contains(c)) {
            a.cursor = None;
        }
        // Shift+↑↓ extends from the anchor: one that went is the cursor now.
        if a.anchor.as_deref().is_some_and(|c| !ids.contains(c)) {
            a.anchor = a.cursor.clone();
        }
        // The row being edited is not drawn any more (done, moved, filtered
        // out): its edit ends with what was typed, not left open with no
        // field (agy 2차 #9). flush_inline refreshes again with no edit.
        let gone = a.edit.as_deref().is_some_and(|e| !ids.contains(e));
        if gone {
            drop(a);
            crate::tree_ui::flush_inline(app);
            return;
        }
        a.built = built;
        let empty = !a
            .built
            .iter()
            .any(|b| b.row.kind == 0 || b.row.kind == 3 || b.row.kind == 2);
        a.ui.set_empty(empty);
        let et = empty_text(&a);
        a.ui.set_empty_text(et.into());
        a.ui.set_show_list(show_list(&a));
        a.ui.set_at_list(matches!(a.at, Where::List(_)));
        a.ui.set_filtering(a.filter_ids.is_some());
    }
    let was = app.borrow().board.on;
    build_board(app);
    let lost = {
        let a = app.borrow();
        // The board came or went: the dragged row was made anew.
        a.board.on != was
            || a.drag.as_ref().is_some_and(|d| {
                let shown =
                    |b: &[Built]| b.iter().any(|x| x.task.as_deref() == Some(d.id.as_str()));
                !(shown(&a.built) || a.board.built.values().any(|v| shown(v)))
            })
    };
    if lost {
        crate::tree_ui::cancel_drag(app);
    }
    // Rows that changed state (selection, cursor) are rebuilt with flags.
    mark(app);
    render(app);
    side(app);
    heading(app);
}

/// Selection, cursor and move flags on the built rows (no store reads).
pub fn mark(app: &Shared) {
    let mut a = app.borrow_mut();
    let a = &mut *a;
    for b in &mut a.built {
        if let Some(id) = &b.task {
            b.row.selected = !crate::platform::MOBILE && a.sel.contains(id);
            b.row.cursor = !crate::platform::MOBILE && a.cursor.as_deref() == Some(id.as_str());
            b.row.moving = a.moving.as_deref() == Some(id.as_str());
            b.row.fresh = a.fresh.contains(id);
            b.row.editing = a.edit.as_deref() == Some(id.as_str());
        }
    }
}

/// Places the rows and hands the window only those near the visible part.
pub fn render(app: &Shared) {
    if app.borrow().board.on {
        render_board(app);
        return;
    }
    let a = app.borrow();
    let mut y = 4.0f32;
    let mut placed: Vec<TaskRow> = Vec::with_capacity(a.built.len());
    let top = -a.ui.get_list_y() - 300.0;
    let bottom = -a.ui.get_list_y() + a.ui.get_list_height().max(400.0) + 300.0;
    let mut cursor_row = -1;
    for (i, b) in a.built.iter().enumerate() {
        // The row being edited stays made (its field holds the typing).
        if (y + b.h >= top && y <= bottom) || b.row.editing {
            // Only a row that is made can take a screen reader's focus.
            if b.row.cursor {
                cursor_row = to_int::<i32>(i);
            }
            let mut r = b.row.clone();
            r.y = y;
            r.index = to_int::<i32>(i);
            placed.push(r);
        }
        y += b.h;
    }
    a.ui.set_rows_height(y);
    a.ui.set_cursor_row(cursor_row);
    let m = a.rows.clone();
    let replace = a.replace_rows.get();
    drop(a);
    if replace {
        app.borrow().replace_rows.set(false);
        m.set_vec(placed);
    } else {
        sync_rows(&m, placed);
    }
}

fn row_key(r: &TaskRow) -> String {
    format!("{}:{}", r.kind, r.id)
}

/// Updates the window's rows by key: kept rows change in place (so their
/// place and state animate), gone rows go, new rows are added.
fn sync_rows(m: &Rc<VecModel<TaskRow>>, new: Vec<TaskRow>) {
    let mut want: std::collections::HashMap<String, TaskRow> =
        new.into_iter().map(|r| (row_key(&r), r)).collect();
    let mut order: Vec<String> = Vec::new();
    for i in (0..m.row_count()).rev() {
        let Some(old) = m.row_data(i) else { continue };
        match want.remove(&row_key(&old)) {
            Some(r) => {
                if r != old {
                    m.set_row_data(i, r);
                }
            }
            None => {
                m.remove(i);
            }
        }
    }
    order.extend(want.keys().cloned());
    order.sort();
    for k in order {
        if let Some(r) = want.remove(&k) {
            m.push(r);
        }
    }
}

/// The y of a task's row, and its height.
pub fn place_of(app: &App, id: &str) -> Option<(f32, f32)> {
    let mut y = 4.0f32;
    for b in &app.built {
        if b.task.as_deref() == Some(id) {
            return Some((y, b.h));
        }
        y += b.h;
    }
    None
}

/// Scrolls so the cursor's row is in view.
pub fn keep_in_view(app: &Shared) {
    let board = {
        let a = app.borrow();
        match (current_list(&a), a.cursor.as_deref()) {
            (Some(l), Some(c)) => place_of(&a, c).map(|(y, h)| (l.to_string(), y, h)),
            _ => None,
        }
    };
    if let Some((l, y, h)) = board {
        board_keep(app, &l, y, h);
        return;
    }
    if app.borrow().board.on {
        return;
    }
    let moved = {
        let a = app.borrow();
        let Some(c) = a.cursor.clone() else { return };
        let Some((y, h)) = place_of(&a, &c) else {
            return;
        };
        let view_h = a.ui.get_list_height();
        // Not laid out yet (before the window shows): no height to keep in.
        if view_h <= 1.0 {
            return;
        }
        let top = -a.ui.get_list_y();
        if y < top + 4.0 {
            a.ui.set_list_y(-(y - 8.0).max(0.0));
            true
        } else if y + h > top + view_h - 4.0 {
            a.ui.set_list_y(-(y + h - view_h + 8.0).max(0.0));
            true
        } else {
            false
        }
    };
    if moved {
        render(app);
    }
}
