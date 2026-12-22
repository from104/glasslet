//! The keys, and what a row's own buttons do.

use glasslet_todo_core::View;

use crate::act::{check, check_targets, delete, restore_record, set_star, star};
use crate::app::{Shared, Where, werr};
use crate::detail::open_detail;
use crate::i18n::t;
use crate::menus::{list_menu, remind_menu, row_menu};
use crate::ops::{redo, undo};
use crate::order::{cancel_move, end_move, shift_order, start_move};
use crate::pick::{
    go, is_task_row, search_end, search_start, shown_ids, step_cursor, targets, toggle_done_group,
};
use crate::pickers::dp_open;
use crate::quick_add::new_task;
use crate::{pages, sync, tree_ui, view};

pub fn key(app: &Shared, k: &str) -> bool {
    if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
        eprintln!("glasslet-todo: key {k:?}");
    }
    if app.borrow().moving.is_some() {
        return move_key(app, k);
    }
    match k {
        "look" => crate::platform::look::set_mode(crate::platform::look::next(
            crate::platform::look::current().0,
        )),
        "undo" | "u" => undo(app),
        "redo" => redo(app),
        "settings" => pages::show(app, "settings"),
        "help" => pages::show(app, "help"),
        "page-closed" => {}
        "sign-in-cancel" => return sync::cancel_sign_in(app),
        "search" => search_start(app),
        "sync" => sync::start(app, true, false, false),
        "search-end" => search_end(app),
        "inline-end" => tree_ui::flush_inline(app),
        "search-go" => {
            step_cursor(app, 1, false);
        }
        "move-end" => end_move(app),
        "n" => new_task(app),
        "1" => go(app, Where::View(View::Today)),
        "2" => go(app, Where::View(View::Upcoming)),
        "3" => go(app, Where::View(View::Overdue)),
        "4" => go(app, Where::View(View::Done)),
        "5" => go(app, Where::View(View::All)),
        "6" => go(app, Where::View(View::Starred)),
        "up" => return step_cursor(app, -1, false),
        "down" => return step_cursor(app, 1, false),
        "shift-up" => return step_cursor(app, -1, true),
        "shift-down" => return step_cursor(app, 1, true),
        "home" => return step_cursor(app, -100_000, false),
        "end" => return step_cursor(app, 100_000, false),
        "pgup" => return step_cursor(app, -8, false),
        "pgdn" => return step_cursor(app, 8, false),
        "all" => {
            {
                let mut a = app.borrow_mut();
                a.sel = shown_ids(&a).into_iter().collect();
            }
            view::mark(app);
            view::render(app);
        }
        "unselect" => {
            let had = !app.borrow().sel.is_empty();
            {
                let mut a = app.borrow_mut();
                a.sel.clear();
                a.anchor = None;
            }
            view::mark(app);
            view::render(app);
            return had;
        }
        "h" => {
            let l = match &app.borrow().at {
                Where::List(l) => l.clone(),
                Where::View(_) => return false,
            };
            toggle_done_group(app, &l);
        }
        "alt-up" => return shift_order(app, -1),
        "alt-down" => return shift_order(app, 1),
        "move-top" => return shift_order(app, -100_000),
        "move-bottom" => return shift_order(app, 100_000),
        // Tab with a task picked; with none it goes to the next button.
        "tab" | "backtab" => {
            let picked = !app.borrow().sel.is_empty();
            return picked && picked_key(app, if k == "tab" { "indent" } else { "outdent" });
        }
        "v" => return start_move(app),
        "g" => list_menu(app, "goto", vec![], None),
        _ => return picked_key(app, k),
    }
    true
}

/// V: arrows move the task, Enter or Esc end.
fn move_key(app: &Shared, k: &str) -> bool {
    match k {
        "up" | "alt-up" => {
            shift_order(app, -1);
        }
        "down" | "alt-down" => {
            shift_order(app, 1);
        }
        "home" | "move-top" => {
            shift_order(app, -100_000);
        }
        "end" | "move-bottom" => {
            shift_order(app, 100_000);
        }
        "enter" | "v" => end_move(app),
        // Esc: back where it was (§10.7).
        "move-end" | "escape" => cancel_move(app),
        // Help and settings still open (the move ends where it is).
        "help" | "settings" => {
            end_move(app);
            return key(app, k);
        }
        _ => {}
    }
    true
}

/// The keys that act on the picked tasks.
fn picked_key(app: &Shared, k: &str) -> bool {
    let ids = targets(&app.borrow());
    if ids.is_empty() {
        return false;
    }
    match k {
        // Google Tasks: Enter edits the title in its row (T1);
        // E opens the details (as Day's E opens the sheet).
        "enter" | "rename" => tree_ui::start_edit(app, &ids[0]),
        "e" => open_detail(app, &ids[0]),
        "indent" => tree_ui::indent(app, &ids, true),
        "outdent" => tree_ui::indent(app, &ids, false),
        "a" | "add-sub" => tree_ui::add_sub(app, &ids[0]),
        "star-on" | "star-off" => set_star(app, &ids, k == "star-on"),
        "space" => check_targets(app),
        "delete" => delete(app, &ids),
        "s" => star(app, &ids),
        "d" => dp_open(app, "due", ids),
        "b" => remind_menu(app, &ids, None),
        "m" => list_menu(app, "move", ids, None),
        "o" => row_menu(app, None),
        _ => return false,
    }
    true
}

pub fn row_act(app: &Shared, act: &str, id: &str) {
    match act {
        "open" => {
            if app.borrow().store.get(id).is_some() {
                open_detail(app, id);
            }
        }
        "check" => {
            if app.borrow().store.get(id).is_some() {
                check(app, id);
            } else {
                restore_record(app, id);
            }
        }
        "toggle-done" => {
            if let Some(l) = id.strip_prefix("done:") {
                toggle_done_group(app, l);
            }
        }
        // A repeat record's row (`id@회차`) is no task: its end buttons do nothing.
        "due" | "star" if !is_task_row(&app.borrow(), id) => {}
        "due" => dp_open(app, "due", vec![id.to_string()]),
        "rename" if is_task_row(&app.borrow(), id) => tree_ui::start_edit(app, id),
        "star" => star(app, &[id.to_string()]),
        "aside" => {
            let r = app.borrow_mut().store.put_aside(std::path::Path::new(id));
            match r {
                Ok(()) => app
                    .borrow_mut()
                    .toast(t("The copy is kept in trash/conflicts"), 0, ""),
                Err(e) => {
                    let m = werr(&e);
                    app.borrow_mut().toast(&m, 1, "");
                }
            }
            view::refresh(app);
        }
        _ => {}
    }
}
