//! The side bar: its picks, a list's menu, and its name field.

use glasslet_num::to_f32;
use glasslet_todo_core::{Place, View};
use slint::SharedString;

use crate::app::{Shared, Where, now_ms, tint_word, werr};
use crate::i18n::{t, tf};
use crate::menus::{entry, popup_chose, sep, show_popup};
use crate::ops::{Op, Step, apply};
use crate::pick::{go, search_start};
use crate::quick_add::new_task;
use crate::{MenuEntry, tree_ui, view};

pub fn side_pick(app: &Shared, id: &str) {
    if id == "create" {
        return new_task(app);
    }
    if id == "search" {
        return search_start(app);
    }
    // A list's box: on the board or not. One box always stays ticked, and
    // the focus leaves a list whose box goes (TODO-DESIGN §25.3).
    if let Some(l) = id.strip_prefix("x:").map(|l| l.trim_start_matches("l:")) {
        let refused = {
            let mut a = app.borrow_mut();
            let order: Vec<String> = a.store.lists.iter().map(|e| e.list.id.clone()).collect();
            if let Some(i) = a.hidden.iter().position(|h| h == l) {
                a.hidden.remove(i);
                false
            } else if !glasslet_todo_core::ticks::can_untick(&order, &a.hidden, l) {
                true
            } else {
                a.hidden.push(l.to_string());
                if a.at == Where::List(l.to_string()) {
                    let place = a.at_place;
                    if let Some(n) =
                        glasslet_todo_core::ticks::focus_after(&order, &a.hidden, l, place)
                    {
                        a.at = Where::List(n);
                        a.cursor = None;
                        a.sel.clear();
                        a.anchor = None;
                    }
                }
                false
            }
        };
        if refused {
            let mut a = app.borrow_mut();
            a.toast(t("One list stays shown"), 2, "");
            a.ui.set_tick_refused(l.into());
            let n = a.ui.get_tick_refused_seq() + 1;
            a.ui.set_tick_refused_seq(n);
            return;
        }
        tree_ui::flush_inline(app);
        app.borrow().save_view();
        view::refresh(app);
        view::board_show_current(app);
        return;
    }
    if let Some(v) = id.strip_prefix("v:").and_then(View::parse) {
        go(app, Where::View(v));
    } else if let Some(l) = id.strip_prefix("l:") {
        go(app, Where::List(l.to_string()));
    }
}

pub fn side_menu(app: &Shared, id: &str, at: Option<(f32, f32)>) {
    let Some(l) = id.strip_prefix("l:") else {
        return;
    };
    let is_default = l == glasslet_todo_core::store::DEFAULT_LIST;
    // Google Tasks' list menu: the sorts first, the current one ticked, then
    // the list's own actions.
    let cur = app
        .borrow()
        .sort
        .get(l)
        .cloned()
        .unwrap_or_else(|| "mine".into());
    let mut items: Vec<MenuEntry> = glasslet_todo_core::Sort::ALL
        .iter()
        .map(|so| MenuEntry {
            tickable: true,
            checked: so.name() == cur,
            ..entry(&format!("sort:{}", so.name()), sort_word(*so), "")
        })
        .collect();
    items.insert(
        0,
        MenuEntry {
            heading: true,
            ..entry("", t("Sort by"), "")
        },
    );
    // Then as Google Tasks: rename, delete; clear the finished; and
    // Glasslet's own (tint, order) last.
    items.extend([sep(), entry("rename", t("Rename list"), "")]);
    if !is_default {
        let mut d = entry("remove", t("Delete list"), "");
        d.danger = true;
        items.push(d);
    }
    items.extend([
        sep(),
        entry("clear", t("Delete all completed tasks"), ""),
        sep(),
        entry("tint", t("Tint…"), ""),
        entry("up", t("Move up"), ""),
        entry("down", t("Move down"), ""),
    ]);
    show_popup(app, "side", l, items, at);
}

fn sort_word(so: glasslet_todo_core::Sort) -> &'static str {
    match so {
        glasslet_todo_core::Sort::Mine => t("As I ordered"),
        glasslet_todo_core::Sort::Date => t("Date"),
        glasslet_todo_core::Sort::Starred => t("Starred first"),
        glasslet_todo_core::Sort::Recent => t("Recently added"),
        glasslet_todo_core::Sort::Title => t("Title"),
    }
}

pub fn side_chose(app: &Shared, l: &str, choice: &str) {
    if let Some(so) = choice.strip_prefix("sort:") {
        app.borrow_mut().popup = ("sort".into(), l.to_string());
        return popup_chose(app, so);
    }
    match choice {
        "rename" => start_list_edit(app, l),
        "sort" => {
            // Google Tasks' list sorts: my order, date, starred, recent.
            let cur = app
                .borrow()
                .sort
                .get(l)
                .cloned()
                .unwrap_or_else(|| "mine".into());
            let items: Vec<MenuEntry> = glasslet_todo_core::Sort::ALL
                .iter()
                .map(|so| {
                    let mut m = entry(so.name(), sort_word(*so), "");
                    if so.name() == cur {
                        m.caption = t("now").into();
                    }
                    m
                })
                .collect();
            show_popup(app, "sort", l, items, None);
        }
        "tint" => {
            let items: Vec<MenuEntry> = glasslet_shell::tint::TINTS
                .iter()
                .map(|n| entry(n, t(tint_word(n)), ""))
                .collect();
            show_popup(app, "tint", l, items, None);
        }
        "up" | "down" => {
            let place = {
                let a = app.borrow();
                let Some(i) = a.store.list_index(l) else {
                    return;
                };
                let j = if choice == "up" {
                    i.checked_sub(1)
                } else {
                    Some(i + 1).filter(|j| *j < a.store.lists.len())
                };
                let Some(j) = j else { return };
                let other = a.store.lists[j].list.id.clone();
                if choice == "up" {
                    Place::Before(other)
                } else {
                    Place::After(other)
                }
            };
            apply(app, vec![Op::ListOrder(l.to_string(), place)], vec![]);
            view::refresh(app);
        }
        "clear" => {
            let mut a = app.borrow_mut();
            let name = a.store.list(l).map(|x| x.name.clone()).unwrap_or_default();
            a.confirm = format!("clear:{l}");
            a.ui.set_confirm_title(t("Finished tasks to the trash?").into());
            a.ui.set_confirm_text(
                tf(
                    "The finished tasks of {} go to the trash (kept 30 days).",
                    &[&name],
                )
                .into(),
            );
            a.ui.set_confirm_danger(false);
            a.ui.set_confirm_yes(false);
            let c = a.confirm.clone();
            a.ui.set_confirm_id(c.into());
        }
        "remove" => {
            let name = app
                .borrow()
                .store
                .list(l)
                .map(|x| x.name.clone())
                .unwrap_or_default();
            if apply(app, vec![Op::ListRemove(l.to_string())], vec![]) {
                app.borrow_mut()
                    .toast(&tf("List {} went to the trash", &[&name]), 2, "undo");
            }
            // The list shown went: refresh gives the focus to its neighbour.
            view::refresh(app);
            view::board_show_current(app);
        }
        _ => {}
    }
}

pub fn start_list_edit(app: &Shared, l: &str) {
    let mut a = app.borrow_mut();
    let name = if l == "+new" {
        String::new()
    } else {
        a.store.list(l).map(|x| x.name.clone()).unwrap_or_default()
    };
    a.side_edit = l.to_string();
    // The views, the LISTS heading, then the lists (as view::side lays them).
    if let Some(i) = a.store.list_index(l) {
        a.ui.set_side_edit_y(
            view::SIDE_TOP
                + 26.0
                + to_f32(view::SIDE_VIEWS) * view::SIDE_ROW
                + 26.0
                + to_f32(i) * view::SIDE_ROW,
        );
    }
    a.ui.set_side_edit_text(name.into());
    a.ui.set_side_edit_id(if l == "+new" {
        "+new".into()
    } else {
        format!("l:{l}").into()
    });
}

pub fn side_edit_done(app: &Shared, ok: bool) {
    let (l, name) = {
        let mut a = app.borrow_mut();
        let l = std::mem::take(&mut a.side_edit);
        a.ui.set_side_edit_id(SharedString::new());
        (l, a.ui.get_side_edit_text().trim().to_string())
    };
    if !ok || name.is_empty() {
        return;
    }
    if l == "+new" {
        let r = app.borrow_mut().store.list_add(&name, None, now_ms());
        match r {
            Ok(id) => {
                app.borrow_mut().push_step(Step {
                    undo: vec![Op::ListRemove(id.clone())],
                    redo: vec![Op::ListRestore(id.clone())],
                });
                go(app, Where::List(id));
            }
            Err(e) => {
                let m = werr(&e);
                app.borrow_mut().toast(&m, 1, "");
            }
        }
    } else {
        apply(app, vec![Op::ListName(l, name)], vec![]);
        view::refresh(app);
    }
}
