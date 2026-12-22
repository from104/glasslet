//! Picking several memos in the list.

use crate::app::{App, Shared};
use crate::memo::ops::{close_win, delete_path};
use crate::memo::save::save_win_as;
use glasslet_memo_core::i18n::tf;
use slint::Model;

/// Show the picks on the rows (in place: a row being double-clicked stays).
pub fn show_picks(a: &App) {
    for i in 0..a.list_model.row_count() {
        if let Some(mut r) = a.list_model.row_data(i) {
            let on = r.kind == 0 && a.selected.contains(r.path.as_str());
            if r.selected != on {
                r.selected = on;
                a.list_model.set_row_data(i, r);
            }
        }
    }
}

/// A row pressed: it alone is picked; Ctrl adds or removes it; Shift picks
/// every memo from the last pick to it.
pub fn list_pick(app: &Shared, i: usize, ctrl: bool, shift: bool) {
    let mut a = app.borrow_mut();
    let paths = a.list_paths.clone();
    let Some(p) = paths.get(i).filter(|p| !p.is_empty()).cloned() else {
        return;
    };
    match (shift, a.sel_anchor) {
        (true, Some(from)) => {
            if !ctrl {
                a.selected.clear();
            }
            let (lo, hi) = (from.min(i), from.max(i));
            for q in paths[lo..=hi.min(paths.len() - 1)]
                .iter()
                .filter(|q| !q.is_empty())
            {
                a.selected.insert(q.clone());
            }
        }
        _ if ctrl => {
            if !a.selected.remove(&p) {
                a.selected.insert(p);
            }
            a.sel_anchor = Some(i);
        }
        _ => {
            a.selected.clear();
            a.selected.insert(p);
            a.sel_anchor = Some(i);
        }
    }
    show_picks(&a);
}

/// The picked memos in list order (or `path` alone when it is not picked).
pub fn picked(a: &App, path: &str) -> Vec<String> {
    if !a.selected.contains(path) {
        return vec![path.to_string()];
    }
    a.list_paths
        .iter()
        .filter(|p| a.selected.contains(*p))
        .cloned()
        .collect()
}

/// Delete several memos at once: one toast, one Undo for all.
pub fn delete_many(app: &Shared, paths: &[String]) {
    if paths.len() == 1 {
        delete_path(app, &paths[0]);
        return;
    }
    let mut done = 0;
    for p in paths {
        // An open window saves what is typed (that is what goes to the
        // trash and what Undo brings back), then closes.
        let open = app.borrow().win_of(p);
        if let Some(i) = open {
            let held = app.borrow().wins[i].held;
            save_win_as(app, i, held, false);
            let id = app.borrow().wins[i].id;
            close_win(app, id);
        }
        let r = app.borrow_mut().store.trash(p);
        if let Ok(tr) = r {
            let mut a = app.borrow_mut();
            a.undo.push(tr);
            done += 1;
        }
    }
    let mut a = app.borrow_mut();
    a.undo_groups.push(done);
    a.selected.clear();
    a.save_prefs();
    a.toast(
        &tf("Moved {} memos to the trash", &[&done.to_string()]),
        2,
        "undo",
    );
    a.list_stale = true;
    a.board_stale = true;
}
