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
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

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

pub fn item_menu(app: &Shared, path: &str, x: f32, y: f32) {
    let show = |a: &App, items: Vec<MenuEntry>, target: &str| {
        a.list
            .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
        a.list.set_popup_x(x + 220.0);
        a.list.set_popup_y(y);
        a.list.set_popup_open(true);
        target.to_string()
    };
    let e = |id: &str, label: &str| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        danger: id == "purge",
        ..Default::default()
    };
    // A board's row (a right press; a phone's long press).
    if let Some(folder) = path.strip_prefix("board:") {
        let mut items = vec![
            e("board-open", "Open"),
            e("board-new", "New memo"),
            e("board-rename", "Rename board"),
            if app.borrow_mut().store.board_locked(folder) {
                e("board-unlock", "Unlock board")
            } else {
                e("board-lock", "Lock board")
            },
            MenuEntry {
                separator: true,
                ..Default::default()
            },
        ];
        items.push(MenuEntry {
            id: "board-delete".into(),
            label: t("Delete board").into(),
            danger: true,
            ..Default::default()
        });
        let target = show(&app.borrow(), items, &format!("board:{folder}"));
        app.borrow_mut().popup_target = target;
        return;
    }
    // The empty part of the list: what the ≡ menu starts with.
    if path.is_empty() {
        let mut items = vec![
            e("new", "New memo"),
            e("new-board", "New board"),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("show-all", "Show all memos"),
            e("hide-all", "Hide all memos"),
        ];
        if platform::MOBILE {
            items.truncate(2);
        }
        let target = show(&app.borrow(), items, "menu");
        app.borrow_mut().popup_target = target;
        return;
    }
    if path.starts_with("trash:") {
        let items = vec![
            e("restore", "Restore"),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("purge", "Delete for good"),
        ];
        let target = show(&app.borrow(), items, path);
        app.borrow_mut().popup_target = target;
        return;
    }
    // A right press on a memo that is not picked picks it alone.
    if !app.borrow().selected.contains(path) {
        let i = app.borrow().list_paths.iter().position(|p| p == path);
        if let Some(i) = i {
            list_pick(app, i, false, false);
        }
    }
    let n = picked(&app.borrow(), path).len();
    if n > 1 {
        let mut a = app.borrow_mut();
        let e = |id: &str, label: String| MenuEntry {
            id: id.into(),
            label: label.into(),
            caption: SharedString::default(),
            danger: id.starts_with("delete"),
            ..Default::default()
        };
        let items = vec![
            e("open-picked", tf("Open {} memos", &[&n.to_string()])),
            e("hide-picked", tf("Hide {} memos", &[&n.to_string()])),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("select-all", t("Select all").into()),
            e("unselect", t("Clear the selection").into()),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("delete-picked", tf("Delete {} memos", &[&n.to_string()])),
        ];
        a.list
            .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
        a.list.set_popup_x(x + 220.0);
        a.list.set_popup_y(y);
        a.list.set_popup_open(true);
        a.popup_target = path.into();
        return;
    }
    let mut a = app.borrow_mut();
    let e = |id: &str, label: &str| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        caption: SharedString::default(),
        danger: id.starts_with("delete"),
        ..Default::default()
    };
    let floating = a
        .prefs
        .memos
        .get(path)
        .is_some_and(|m| m.state == WinState::Float);
    let mut items = vec![e("open", "Open")];
    if floating {
        items.push(e("hide", "Hide"));
    }
    if !glasslet_memo_core::store::parent_of(path).is_empty() {
        items.push(e("on-board", "Show on the board"));
    }
    // Into another basket: the desktop or a board.
    for b in baskets(&a, path) {
        let folder = b.id.strip_prefix("board:").unwrap_or("").to_string();
        items.push(MenuEntry {
            id: format!("move:{folder}").into(),
            label: tf("Move to {}", &[&b.label]).into(),
            caption: SharedString::default(),
            ..Default::default()
        });
    }
    items.push(MenuEntry {
        separator: true,
        ..Default::default()
    });
    items.push(e("select-all", "Select all"));
    items.push(MenuEntry {
        separator: true,
        ..Default::default()
    });
    items.push(e("delete", "Delete"));
    // A phone shows one memo at a time: no hiding, no board window, no
    // picking several to open or hide.
    if platform::MOBILE {
        items.retain(|e| !matches!(e.id.as_str(), "hide" | "on-board" | "select-all"));
        items.dedup_by(|a, b| a.separator && b.separator);
        // The phone's share sheet, after Open.
        items.insert(1, e("share", "Share"));
        items.insert(2, e("share-file", "Share as a file"));
    }
    a.list
        .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
    a.list.set_popup_x(x + 220.0);
    a.list.set_popup_y(y);
    a.list.set_popup_open(true);
    a.popup_target = path.into();
}

pub fn list_popup(app: &Shared, id: &str) {
    let target = app.borrow().popup_target.clone();
    if let Some(folder) = target.strip_prefix("board:") {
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
        return;
    }
    if let Some(p) = target.strip_prefix("trash:") {
        trash_action(app, id, p);
        return;
    }
    if target == "menu" {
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
                            app.borrow_mut().list_stale = true;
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
        return;
    }
    match id {
        "open-picked" => {
            for p in picked(&app.borrow(), &target) {
                open_memo(app, &p, false);
            }
        }
        "hide-picked" => {
            let ids: Vec<i32> = picked(&app.borrow(), &target)
                .iter()
                .filter_map(|p| app.borrow().win_of(p).map(|i| app.borrow().wins[i].id))
                .collect();
            for id in ids {
                hide_memo(app, id);
            }
        }
        "delete-picked" => {
            let ps = picked(&app.borrow(), &target);
            delete_many(app, &ps);
        }
        "select-all" => {
            list_key(app, "select-all");
        }
        "unselect" => {
            list_key(app, "unselect");
        }
        "open" => open_memo(app, &target, true),
        "hide" => {
            let w = app
                .borrow()
                .win_of(&target)
                .map(|i| app.borrow().wins[i].id);
            if let Some(w) = w {
                hide_memo(app, w);
            }
        }
        "on-board" => {
            let folder = glasslet_memo_core::store::parent_of(&target).to_string();
            open_board(app, &folder, Some(&target));
        }
        "delete" => delete_path(app, &target),
        "share" => share_path(app, &target, false),
        "share-file" => share_path(app, &target, true),
        _ => {
            if let Some(folder) = id.strip_prefix("move:") {
                let open = app
                    .borrow()
                    .win_of(&target)
                    .map(|i| app.borrow().wins[i].id);
                match open {
                    Some(w) => move_to_basket(app, w, folder),
                    None => move_memo(app, &target, folder),
                }
            }
        }
    }
}
