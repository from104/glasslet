//! The board: the lists side by side in a big window (TODO-DESIGN §24).

use std::rc::Rc;

use glasslet_num::{to_f32, to_int};
use glasslet_todo_core::{Row, View};
use slint::{Model, ModelRc, VecModel};

use super::rows::{Built, list_built};
use super::{accent, sync_rows, today};
use crate::app::{App, Shared, Where};
use crate::{BoardCol, TaskRow};

/// A column's width and the gap after it (app.slint `BoardColumn`).
pub const COL_STRIDE: f32 = 310.0;
/// A column's heading above its rows (app.slint `BoardColumn`).
pub const COL_HEAD: f32 = 86.0;

/// The board (TODO-DESIGN §24): a big window shows every list side by
/// side while a list is open. The list shown is the current column (its
/// rows are `App::built`); the others are built here.
#[derive(Default)]
pub struct Board {
    pub on: bool,
    pub cols: Rc<VecModel<BoardCol>>,
    /// Each list's rows in the window, kept so rows animate in place.
    pub models: std::collections::HashMap<String, Rc<VecModel<TaskRow>>>,
    /// The other lists' rows.
    pub built: std::collections::HashMap<String, Vec<Built>>,
    /// How far each column is scrolled (for the drop maths).
    pub scroll: std::collections::HashMap<String, f32>,
}

/// The list shown, when the board is on.
pub fn current_list(a: &App) -> Option<&str> {
    match &a.at {
        Where::List(l) if a.board.on => Some(l.as_str()),
        _ => None,
    }
}

fn board_wanted(a: &App) -> bool {
    a.ui.get_board_fits() && matches!(a.at, Where::List(_))
}

/// The filter or a search acts inside the list shown, or inside each
/// column of the board (a narrow window searches its one list, §25.4).
pub fn board_filters(a: &App) -> bool {
    matches!(a.at, Where::List(_))
}

/// The tasks the board's filter keeps (None: every task). A search typed
/// on the board filters it the same way.
pub fn filter_ids(app: &mut App, now: i64) -> Option<std::collections::HashSet<String>> {
    if !board_filters(app) {
        return None;
    }
    let rows: Vec<Row> = match app.search.clone() {
        Some(q) if !q.trim().is_empty() => app
            .store
            .search_in(&q, now, &mut app.search_index)
            .into_iter()
            .map(|h| h.row)
            .collect(),
        Some(_) => return None,
        None if app.filter == View::All => return None,
        None => {
            if app.filter == View::Done {
                app.store.load_done();
            }
            app.store
                .view(app.filter, now, app.shared.week_start)
                .into_iter()
                .flat_map(|g| g.rows)
                .collect()
        }
    };
    Some(
        rows.into_iter()
            .filter_map(|r| app.store.task_of(r).map(|t0| t0.id.clone()))
            .collect(),
    )
}

/// The board's columns: the lists ticked in the side bar, in their order
/// (the column the keys are in stays, ticked or not).
pub fn board_lists(a: &App) -> Vec<String> {
    let cur = match &a.at {
        Where::List(l) => Some(l.as_str()),
        Where::View(_) => None,
    };
    a.store
        .lists
        .iter()
        .map(|e| e.list.id.clone())
        .filter(|id| !a.hidden.contains(id) || Some(id.as_str()) == cur)
        .collect()
}

/// The other columns' rows again (after `built`).
pub fn build_board(app: &Shared) {
    let mut a = app.borrow_mut();
    let on = board_wanted(&a);
    if a.board.on != on {
        a.board.on = on;
        a.ui.set_board(on);
        // Back to the single list: it is filled again from nothing.
        a.replace_rows.set(true);
    }
    if !on {
        a.board.built.clear();
        // New columns start at the top: no old scroll in the drop maths.
        a.board.scroll.clear();
        return;
    }
    let cur = match &a.at {
        Where::List(l) => l.clone(),
        Where::View(_) => return,
    };
    let now = crate::app::now_ms();
    let today = today(&a);
    let ids = board_lists(&a);
    let mut map = std::collections::HashMap::new();
    for id in ids {
        if id == cur {
            continue;
        }
        let mut out = Vec::new();
        list_built(&mut a, &id, today, now, &mut out);
        map.insert(id, out);
    }
    a.board.built = map;
}

/// A list's rows as the board has them (the current one's are `built`).
pub fn rows_of<'a>(a: &'a App, list: &str) -> &'a [Built] {
    if current_list(a) == Some(list) {
        return &a.built;
    }
    a.board
        .built
        .get(list)
        .map(std::vec::Vec::as_slice)
        .unwrap_or(&[])
}

/// The board's columns placed: every row (a list is short), each list in
/// its own model.
pub fn render_board(app: &Shared) {
    let (cols, placed) = {
        let a = app.borrow();
        let counts = glasslet_todo_core::due::open_counts(&a.store);
        let cur = current_list(&a).unwrap_or("").to_string();
        let mut cols = Vec::new();
        let mut placed = Vec::new();
        for id in board_lists(&a) {
            let Some(l) = a.store.list(&id) else { continue };
            let built = rows_of(&a, &l.id);
            let mut y = 4.0f32;
            let mut rows = Vec::with_capacity(built.len());
            for b in built {
                let mut r = b.row.clone();
                r.y = y;
                rows.push(r);
                y += b.h;
            }
            let empty = !built.iter().any(|b| matches!(b.row.kind, 0 | 2 | 3));
            cols.push(BoardCol {
                id: l.id.clone().into(),
                name: l.name.clone().into(),
                accent: accent(&a, &l.tint),
                current: l.id == cur,
                count: to_int::<i32>(counts.get(&l.id).copied().unwrap_or(0)),
                rows_height: y,
                empty,
                ..BoardCol::default()
            });
            placed.push((l.id.clone(), rows));
        }
        (cols, placed)
    };
    // The single list is not drawn under the board.
    let single = app.borrow().rows.clone();
    if single.row_count() > 0 {
        single.set_vec(Vec::new());
    }
    let models: Vec<Rc<VecModel<TaskRow>>> = {
        let mut a = app.borrow_mut();
        let keep: std::collections::HashSet<String> = placed.iter().map(|p| p.0.clone()).collect();
        a.board.models.retain(|k, _| keep.contains(k));
        placed
            .iter()
            .map(|(id, _)| {
                a.board
                    .models
                    .entry(id.clone())
                    .or_insert_with(|| Rc::new(VecModel::default()))
                    .clone()
            })
            .collect()
    };
    for ((_, rows), m) in placed.into_iter().zip(&models) {
        sync_rows(m, rows);
    }
    let cm = app.borrow().board.cols.clone();
    for (i, (mut c, m)) in cols.into_iter().zip(models).enumerate() {
        c.rows = ModelRc::from(m);
        if let Some(old) = cm.row_data(i) {
            // A scroll asked for stays asked; a slot now showing another
            // list (lists reordered or removed) goes to where that one was.
            c.scroll_seq = old.scroll_seq;
            if old.id == c.id {
                c.scroll_to = old.scroll_to;
            } else {
                c.scroll_to = -app
                    .borrow()
                    .board
                    .scroll
                    .get(c.id.as_str())
                    .copied()
                    .unwrap_or(0.0);
                c.scroll_seq += 1;
            }
            if old != c {
                cm.set_row_data(i, c);
            }
        } else {
            // A column back (its box ticked again): where it was scrolled,
            // as the drop maths remember it.
            let mut c = c;
            c.scroll_to = -app
                .borrow()
                .board
                .scroll
                .get(c.id.as_str())
                .copied()
                .unwrap_or(0.0);
            cm.push(c);
        }
    }
    let n = board_lists(&app.borrow()).len();
    while cm.row_count() > n {
        cm.remove(cm.row_count() - 1);
    }
}

/// Scrolls a column so `y..y+h` of its rows is in view.
pub fn board_keep(app: &Shared, list: &str, y: f32, h: f32) {
    let a = app.borrow();
    let Some(i) = board_lists(&a).iter().position(|l| l == list) else {
        return;
    };
    let view_h = a.ui.get_list_height() - COL_HEAD - 14.0;
    if view_h <= 1.0 {
        return;
    }
    let top = a.board.scroll.get(list).copied().unwrap_or(0.0);
    let to = if y < top + 4.0 {
        (y - 8.0).max(0.0)
    } else if y + h > top + view_h - 4.0 {
        (y + h - view_h + 8.0).max(0.0)
    } else {
        return;
    };
    let cm = a.board.cols.clone();
    drop(a);
    if let Some(mut c) = cm.row_data(i) {
        c.scroll_to = -to;
        c.scroll_seq += 1;
        cm.set_row_data(i, c);
    }
}

/// The board scrolls sideways to the current column (a pick from the side
/// bar or the keys).
pub fn board_show_current(app: &Shared) {
    let a = app.borrow();
    let Some(cur) = current_list(&a) else { return };
    let Some(i) = board_lists(&a).iter().position(|l| l == cur) else {
        return;
    };
    a.ui.set_board_x_to(-to_f32(i) * COL_STRIDE);
    a.ui.set_board_x_seq(a.ui.get_board_x_seq() + 1);
}
