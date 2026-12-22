//! What the list shows and which rows are picked: the cursor, the
//! selection, going to a list or a filter, search.

use glasslet_num::to_int;
use slint::SharedString;

use crate::app::{App, Shared, Where};
use crate::detail::{flush_detail, open_detail};
use crate::order::end_move;
use crate::quick_add::quick_edited;
use crate::{tree_ui, view};

/// Task ids in the order shown.
pub fn shown_ids(app: &App) -> Vec<String> {
    app.built
        .iter()
        .filter(|b| b.row.kind == 0)
        .filter_map(|b| b.task.clone())
        .collect()
}

/// What an action acts on: the selection, else the cursor.
pub fn targets(app: &App) -> Vec<String> {
    if app.sel.len() > 1 {
        return shown_ids(app)
            .into_iter()
            .filter(|i| app.sel.contains(i))
            .collect();
    }
    app.cursor.clone().into_iter().collect()
}

pub fn set_cursor(app: &Shared, id: &str, extend: bool) {
    {
        let mut a = app.borrow_mut();
        if extend {
            let ids = shown_ids(&a);
            let anchor = a
                .anchor
                .clone()
                .or(a.cursor.clone())
                .unwrap_or_else(|| id.to_string());
            let (i, j) = (
                ids.iter().position(|x| *x == anchor),
                ids.iter().position(|x| x == id),
            );
            if let (Some(i), Some(j)) = (i, j) {
                a.sel = ids[i.min(j)..=i.max(j)].iter().cloned().collect();
            }
            a.anchor = Some(anchor);
        } else {
            a.sel = [id.to_string()].into_iter().collect();
            a.anchor = Some(id.to_string());
        }
        a.cursor = Some(id.to_string());
    }
    view::mark(app);
    view::render(app);
    view::keep_in_view(app);
    // The panel follows the picked row (the sheet stays as it is).
    let follow = {
        let a = app.borrow();
        a.detail.is_some() && a.ui.get_wide() && a.detail.as_deref() != Some(id)
    };
    if follow {
        open_detail(app, id);
    }
}

/// A row that is a task (not a heading or a repeat record).
pub fn is_task_row(app: &App, id: &str) -> bool {
    app.built
        .iter()
        .any(|b| b.row.kind == 0 && b.task.as_deref() == Some(id))
}

pub fn pick(app: &Shared, id: &str, ctrl: bool, shift: bool) {
    // A repeat record (`id@회차`) is not a task: picking it would let
    // Delete or the menu act on the open task of the same id.
    if !is_task_row(&app.borrow(), id) {
        return;
    }
    if ctrl {
        {
            let mut a = app.borrow_mut();
            if let Some(c) = a.cursor.clone()
                && a.sel.is_empty()
            {
                a.sel.insert(c);
            }
            if !a.sel.remove(id) {
                a.sel.insert(id.to_string());
            }
            a.cursor = Some(id.to_string());
            a.anchor = Some(id.to_string());
        }
        view::mark(app);
        view::render(app);
        return;
    }
    set_cursor(app, id, shift);
}

pub fn step_cursor(app: &Shared, n: i32, extend: bool) -> bool {
    let next = {
        let a = app.borrow();
        let ids = shown_ids(&a);
        if ids.is_empty() {
            return false;
        }
        let i = a
            .cursor
            .as_ref()
            .and_then(|c| ids.iter().position(|x| x == c));
        let j = match i {
            None => {
                if n > 0 {
                    0
                } else {
                    ids.len() - 1
                }
            }
            Some(i) => to_int::<usize>(
                (to_int::<i64>(i) + i64::from(n)).clamp(0, to_int::<i64>(ids.len()) - 1),
            ),
        };
        ids[j].clone()
    };
    set_cursor(app, &next, extend);
    true
}

pub fn go(app: &Shared, to: Where) {
    // The window shows one list and one filter (TODO-DESIGN §25): a filter
    // keeps the list, a list keeps the filter. A wide window shows the
    // ticked lists side by side with the focus on `at`.
    let to = {
        let mut a = app.borrow_mut();
        match to {
            Where::View(v) => {
                a.filter = v;
                match &a.at {
                    Where::List(l) if a.store.list(l).is_some() => Where::List(l.clone()),
                    _ => match a
                        .store
                        .lists
                        .iter()
                        .find(|e| !a.hidden.contains(&e.list.id))
                        .or(a.store.lists.first())
                    {
                        Some(e) => Where::List(e.list.id.clone()),
                        None => Where::View(v),
                    },
                }
            }
            Where::List(l) => {
                // A list picked in a wide window is shown: its box ticks.
                if a.ui.get_board_fits() {
                    a.hidden.retain(|h| *h != l);
                }
                Where::List(l)
            }
        }
    };
    tree_ui::cancel_drag(app);
    tree_ui::flush_inline(app);
    flush_detail(app);
    if app.borrow().moving.is_some() {
        end_move(app);
    }
    {
        let mut a = app.borrow_mut();
        a.search = None;
        a.ui.set_searching(false);
        a.at = to;
        a.linger.clear();
        a.moving = None;
        a.ui.set_moving_text(SharedString::new());
        a.cursor = None;
        a.sel.clear();
        a.ui.set_list_y(0.0);
        a.replace_rows.set(true);
        a.slide_seq += 1;
        a.ui.set_slide_seq(a.slide_seq);
        a.save_view();
    }
    let qt = app.borrow().ui.get_quick_text();
    quick_edited(app, &qt);
    let t0 = std::time::Instant::now();
    view::refresh(app);
    // The board shows the list gone to (side bar, G, a new list, open).
    view::board_show_current(app);
    step_cursor(app, 1, false);
    if std::env::var_os("GLASSLET_TODO_PERF").is_some() {
        eprintln!(
            "glasslet-todo: view {:?} {:?}",
            app.borrow().at,
            t0.elapsed()
        );
    }
}

/// The list a row of the board belongs to: a task's, or a finished
/// group's (`done:<list>`).
fn list_of_row(a: &App, id: &str) -> Option<String> {
    if let Some(l) = id.strip_prefix("done:") {
        return Some(l.to_string());
    }
    a.store.list_of(id).map(|l| l.id.clone())
}

/// The board: a press in another column makes its list the one shown
/// (the keys, quick add and the detail act there), without the slide of
/// a view change and without scrolling the board.
pub fn board_focus(app: &Shared, list: &str) {
    {
        let a = app.borrow();
        match view::current_list(&a) {
            Some(cur) if cur != list => {}
            _ => return,
        }
    }
    tree_ui::flush_inline(app);
    flush_detail(app);
    if app.borrow().moving.is_some() {
        end_move(app);
    }
    {
        let mut a = app.borrow_mut();
        a.at = Where::List(list.to_string());
        a.linger.clear();
        a.cursor = None;
        a.sel.clear();
        a.anchor = None;
        a.save_view();
    }
    view::refresh(app);
}

/// A row callback from the board: its column first becomes the current one.
pub fn board_row(app: &Shared, id: &str) {
    let l = {
        let a = app.borrow();
        if !a.board.on {
            return;
        }
        list_of_row(&a, id)
    };
    if let Some(l) = l {
        board_focus(app, &l);
    }
}

pub fn toggle_done_group(app: &Shared, l: &str) {
    {
        let mut a = app.borrow_mut();
        if let Some(i) = a.done_open.iter().position(|x| x == l) {
            a.done_open.remove(i);
        } else {
            a.done_open.push(l.to_string());
        }
        a.save_view();
    }
    view::refresh(app);
}

pub fn search_start(app: &Shared) {
    tree_ui::flush_inline(app);
    {
        let mut a = app.borrow_mut();
        a.store.load_done();
        a.search = Some(a.ui.get_search_text().to_string());
        a.ui.set_searching(true);
        a.cursor = None;
        a.sel.clear();
        a.ui.set_list_y(0.0);
        a.replace_rows.set(true);
    }
    view::refresh(app);
    app.borrow().ui.invoke_focus_search();
}

pub fn search_edited(app: &Shared, q: &str) {
    {
        let mut a = app.borrow_mut();
        a.search = Some(q.to_string());
        a.ui.set_list_y(0.0);
        a.replace_rows.set(true);
    }
    let t0 = std::time::Instant::now();
    view::refresh(app);
    if std::env::var_os("GLASSLET_TODO_PERF").is_some() {
        eprintln!("glasslet-todo: search {q:?} {:?}", t0.elapsed());
    }
}

pub fn search_end(app: &Shared) {
    tree_ui::flush_inline(app);
    {
        let mut a = app.borrow_mut();
        a.search = None;
        a.ui.set_searching(false);
        a.ui.set_search_text(SharedString::new());
        a.replace_rows.set(true);
    }
    view::refresh(app);
    view::board_show_current(app);
    app.borrow().ui.invoke_focus_keys();
}
