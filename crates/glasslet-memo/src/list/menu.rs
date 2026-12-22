//! The list's pop-up menus and their commands.

use crate::MenuEntry;
use crate::app::{App, Shared};
use crate::board::basket::{baskets, move_to_basket};
use crate::board::delete::ask_delete_board;
use crate::board::{enter_board, open_board};
use crate::list::pick::{delete_many, list_pick, picked};
use crate::list::refresh_list;
use crate::list::wire::list_key;
use crate::lock::board::board_lock;
use crate::look::with_keys;
use crate::memo::create::new_memo;
use crate::memo::ops::{delete_path, hide_memo, move_memo, share_path};
use crate::memo::window::open_memo;
use crate::pages::show_page;
use crate::pages::tips::tips_act;
use crate::pages::trash::trash_action;
use crate::platform;
use glasslet_memo_core::WinState;
use glasslet_memo_core::i18n::{t, tf};
use slint::{ComponentHandle, ModelRc, VecModel};

pub fn list_menu(app: &Shared, x: f32, y: f32) {
    let a = app.borrow();
    let e = |id: &str, label: &str, caption: &str| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        caption: caption.into(),
        danger: id.starts_with("delete"),
        ..Default::default()
    };
    let sep = MenuEntry {
        separator: true,
        ..Default::default()
    };
    let mut items = vec![
        e("new", "New memo", "Ctrl+N"),
        e("new-board", "New board", ""),
        e("board", "Board view", ""),
        sep.clone(),
        e("show-all", "Show all memos", ""),
        e("hide-all", "Hide all memos", ""),
        sep,
        e("trash", "Trash", ""),
        e("settings", "Settings", ""),
        e("help", "Help", "F1"),
    ];
    // Memo windows to show or hide, and the board window, are desktop things.
    if platform::MOBILE {
        items.retain(|e| !matches!(e.id.as_str(), "show-all" | "hide-all" | "board"));
        items.dedup_by(|a, b| a.separator && b.separator);
    }
    a.list
        .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
    a.list.set_popup_x(x);
    a.list.set_popup_y(y);
    a.list.set_popup_open(true);
    drop(a);
    app.borrow_mut().popup_target = "menu".into();
}

fn separator() -> MenuEntry {
    MenuEntry {
        separator: true,
        ..Default::default()
    }
}

/// An entry of a row's menu; `label` is already in the user's language.
fn entry(id: &str, label: &str) -> MenuEntry {
    MenuEntry {
        id: id.into(),
        label: label.into(),
        danger: id.starts_with("delete") || id == "purge" || id == "board-delete",
        ..Default::default()
    }
}

/// A board's row (a right press; a phone's long press).
fn board_entries(app: &Shared, folder: &str) -> Vec<MenuEntry> {
    vec![
        entry("board-open", t("Open")),
        entry("board-new", t("New memo")),
        entry("board-rename", t("Rename board")),
        if app.borrow_mut().store.board_locked(folder) {
            entry("board-unlock", t("Unlock board"))
        } else {
            entry("board-lock", t("Lock board"))
        },
        separator(),
        entry("board-delete", t("Delete board")),
    ]
}

/// The empty part of the list: what the ≡ menu starts with.
fn empty_part_entries() -> Vec<MenuEntry> {
    let mut items = vec![
        entry("new", t("New memo")),
        entry("new-board", t("New board")),
        separator(),
        entry("show-all", t("Show all memos")),
        entry("hide-all", t("Hide all memos")),
    ];
    if platform::MOBILE {
        items.truncate(2);
    }
    items
}

/// Several picked memos.
fn picked_entries(n: usize) -> Vec<MenuEntry> {
    let n = n.to_string();
    vec![
        entry("open-picked", &tf("Open {} memos", &[&n])),
        entry("hide-picked", &tf("Hide {} memos", &[&n])),
        separator(),
        entry("select-all", t("Select all")),
        entry("unselect", t("Clear the selection")),
        separator(),
        entry("delete-picked", &tf("Delete {} memos", &[&n])),
    ]
}

/// One memo.
fn memo_entries(a: &App, path: &str) -> Vec<MenuEntry> {
    let floating = a
        .prefs
        .memos
        .get(path)
        .is_some_and(|m| m.state == WinState::Float);
    let mut items = vec![entry("open", t("Open"))];
    if floating {
        items.push(entry("hide", t("Hide")));
    }
    if !glasslet_memo_core::store::parent_of(path).is_empty() {
        items.push(entry("on-board", t("Show on the board")));
    }
    // Into another basket: the desktop or a board.
    for b in baskets(a, path) {
        let folder = b.id.strip_prefix("board:").unwrap_or("");
        items.push(entry(
            &format!("move:{folder}"),
            &tf("Move to {}", &[&b.label]),
        ));
    }
    items.push(separator());
    items.push(entry("select-all", t("Select all")));
    items.push(separator());
    items.push(entry("delete", t("Delete")));
    // A phone shows one memo at a time: no hiding, no board window, no
    // picking several to open or hide.
    if platform::MOBILE {
        items.retain(|e| !matches!(e.id.as_str(), "hide" | "on-board" | "select-all"));
        items.dedup_by(|a, b| a.separator && b.separator);
        // The phone's share sheet, after Open.
        items.insert(1, entry("share", t("Share")));
        items.insert(2, entry("share-file", t("Share as a file")));
    }
    items
}

pub fn item_menu(app: &Shared, path: &str, x: f32, y: f32) {
    let mut target = path;
    let items = if let Some(folder) = path.strip_prefix("board:") {
        board_entries(app, folder)
    } else if path.is_empty() {
        target = "menu";
        empty_part_entries()
    } else if path.starts_with("trash:") {
        vec![
            entry("restore", t("Restore")),
            separator(),
            entry("purge", t("Delete for good")),
        ]
    } else {
        // A right press on a memo that is not picked picks it alone.
        if !app.borrow().selected.contains(path) {
            let i = app.borrow().list_paths.iter().position(|p| p == path);
            if let Some(i) = i {
                list_pick(app, i, false, false);
            }
        }
        let a = app.borrow();
        let n = picked(&a, path).len();
        if n > 1 {
            picked_entries(n)
        } else {
            memo_entries(&a, path)
        }
    };
    let mut a = app.borrow_mut();
    a.list
        .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
    a.list.set_popup_x(x + 220.0);
    a.list.set_popup_y(y);
    a.list.set_popup_open(true);
    a.popup_target = target.into();
}

/// A pop-up menu's answer, for what it was opened on.
pub fn list_popup(app: &Shared, id: &str) {
    let target = app.borrow().popup_target.clone();
    if let Some(folder) = target.strip_prefix("board:") {
        board_popup(app, folder, id);
    } else if let Some(p) = target.strip_prefix("trash:") {
        trash_action(app, id, p);
    } else if target == "menu" {
        menu_popup(app, id);
    } else {
        memo_popup(app, &target, id);
    }
}

fn board_popup(app: &Shared, folder: &str, id: &str) {
    match id {
        "board-open" if platform::MOBILE => enter_board(app, folder),
        "board-open" => open_board(app, folder, None),
        "board-new" => new_memo(app, None, Some(folder)),
        "board-rename" if platform::MOBILE => {
            enter_board(app, folder);
            app.borrow().list.invoke_start_rename_sub();
        }
        "board-rename" => {
            open_board(app, folder, None);
            let b = app
                .borrow()
                .boards
                .iter()
                .find(|b| b.folder == folder)
                .map(|b| b.ui.clone_strong());
            if let Some(b) = b {
                b.invoke_start_rename();
            }
        }
        "board-delete" => ask_delete_board(app, folder, -1),
        "board-lock" => board_lock(app, folder, true),
        "board-unlock" => board_lock(app, folder, false),
        _ => {}
    }
}

fn menu_popup(app: &Shared, id: &str) {
    match id {
        "new" => new_memo(app, None, None),
        "new-board" => {
            let r = app
                .borrow_mut()
                .store
                .new_board("", t("New board"), t("Board"));
            match r {
                Ok(b) => {
                    open_board(app, &b, None);
                    // A phone opens no board window: the list shows the new board.
                    if platform::MOBILE {
                        app.borrow_mut().stale.list = true;
                        refresh_list(app);
                    }
                }
                Err(_) => app.borrow_mut().toast(t("Could not make a board."), 1, ""),
            }
        }
        "board" => {
            let f = app
                .borrow()
                .store
                .boards
                .iter()
                .find(|b| !b.is_empty())
                .cloned();
            if let Some(f) = f {
                open_board(app, &f, None);
            }
        }
        "show-all" => {
            let paths: Vec<String> = app
                .borrow()
                .store
                .memos
                .iter()
                .map(|m| m.path.clone())
                .filter(|p| {
                    app.borrow()
                        .prefs
                        .memos
                        .get(p)
                        .is_some_and(|m| m.state == WinState::Hidden)
                })
                .collect();
            for p in paths {
                open_memo(app, &p, false);
            }
        }
        "hide-all" => {
            let ids: Vec<i32> = app
                .borrow()
                .wins
                .iter()
                .filter(|w| w.ui.is_visible())
                .map(|w| w.id)
                .collect();
            for id in ids {
                hide_memo(app, id);
            }
        }
        "trash" => show_page(app, "trash"),
        "settings" => show_page(app, "settings"),
        "help" => show_page(app, "help"),
        "about" => show_page(app, "about"),
        "tips" => tips_act(app, "tips"),
        _ => {}
    }
}

fn memo_popup(app: &Shared, target: &str, id: &str) {
    match id {
        "open-picked" => {
            // Not in the `for` line: the borrow would last through the loop.
            let paths = picked(&app.borrow(), target);
            for p in paths {
                open_memo(app, &p, false);
            }
        }
        "hide-picked" => {
            let ids: Vec<i32> = picked(&app.borrow(), target)
                .iter()
                .filter_map(|p| app.borrow().win_of(p).map(|i| app.borrow().wins[i].id))
                .collect();
            for id in ids {
                hide_memo(app, id);
            }
        }
        "delete-picked" => {
            let ps = picked(&app.borrow(), target);
            delete_many(app, &ps);
        }
        "select-all" => {
            list_key(app, "select-all");
        }
        "unselect" => {
            list_key(app, "unselect");
        }
        "open" => open_memo(app, target, true),
        "hide" => {
            let w = app.borrow().win_of(target).map(|i| app.borrow().wins[i].id);
            if let Some(w) = w {
                hide_memo(app, w);
            }
        }
        "on-board" => {
            let folder = glasslet_memo_core::store::parent_of(target).to_string();
            open_board(app, &folder, Some(target));
        }
        "delete" => delete_path(app, target),
        "share" => share_path(app, target, false),
        "share-file" => share_path(app, target, true),
        _ => {
            if let Some(folder) = id.strip_prefix("move:") {
                let open = app.borrow().win_of(target).map(|i| app.borrow().wins[i].id);
                match open {
                    Some(w) => move_to_basket(app, w, folder),
                    None => move_memo(app, target, folder),
                }
            }
        }
    }
}
