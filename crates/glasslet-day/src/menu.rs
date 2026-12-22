//! The pop-up menus and what they chose.

use glasslet_day_core::event::Moment;
use glasslet_day_core::store::Scope;
use slint::ComponentHandle;
use slint::SharedString;

use crate::MenuEntry;
use crate::app::{Shared, Undo, now_ms, werr};
use crate::calendars::{cal_act, cal_menu_chose};
use crate::edit::{check_task, copy, delete, make_task, paste};
use crate::i18n::t;
use crate::moving::start_move;
use crate::pages::show_page;
use crate::platform;
use crate::pointer;
use crate::settings_page::setting_value;
use crate::sheet;
use crate::sync;
use crate::view;
use crate::view::model;

/// A phone has no keyboard: drop the trailing key hint, "Move (V)" → "Move".
fn menu_label(l: &str) -> &str {
    if !platform::MOBILE || !l.ends_with(')') {
        return l;
    }
    l.rfind(" (").map_or(l, |i| &l[..i])
}

pub fn popup(app: &Shared, kind: &str, id: &str, items: Vec<(&str, &str)>, at: Option<(f32, f32)>) {
    let a = &mut *app.borrow_mut();
    a.popup = (kind.into(), id.into());
    let entries: Vec<MenuEntry> = items
        .iter()
        .map(|(i, l)| MenuEntry {
            id: (*i).into(),
            label: menu_label(l).into(),
            caption: SharedString::new(),
            separator: i.is_empty(),
            danger: *i == "delete" || *i == "all-delete",
            key: SharedString::new(),
            ..MenuEntry::default()
        })
        .collect();
    a.ui.set_popup_items(model(entries));
    let size =
        a.ui.window()
            .size()
            .to_logical(a.ui.window().scale_factor());
    let (x, y) = at.unwrap_or((size.width / 2.0 - 90.0, size.height / 3.0));
    a.ui.set_popup_x(x);
    a.ui.set_popup_y(y);
    a.ui.set_popup_open(true);
}

/// The ⋯ menu of an event (O, the menu key, a right click): everything that
/// is only in a menu has a key here (§9).
pub fn event_menu(app: &Shared, id: &str, at: Option<(f32, f32)>) {
    if let Some(tid) = id.strip_prefix("todo:") {
        popup(
            app,
            "todo",
            tid,
            vec![
                ("done", t("Done / not done")),
                ("open-todo", t("Open in Todo")),
            ],
            at,
        );
        return;
    }
    let recurring = app
        .borrow()
        .store
        .resolve(id)
        .is_ok_and(|(i, _)| i.event.recurring());
    let mut items = vec![
        ("open", t("Open")),
        ("move", t("Move (V)")),
        ("copy", t("Copy (Ctrl+C)")),
        ("duplicate", t("Duplicate")),
    ];
    if app.borrow().todo.available() {
        items.push(("todo", t("Make a task")));
    }
    if recurring {
        items.push(("skip", t("Skip this occurrence")));
    }
    let conflict = {
        let a = app.borrow();
        a.store
            .resolve(id)
            .is_ok_and(|(i, _)| a.store.is_conflict(&i.cal, &i.event.uid))
    };
    if conflict {
        items.push(("keep", t("Keep this copy (other copy to the trash)")));
    }
    items.push(("cal", t("Move to calendar…")));
    items.push(("", ""));
    items.push(("delete", t("To the trash")));
    popup(app, "event", id, items, at);
}

pub fn popup_chose(app: &Shared, choice: &str) {
    let (kind, id) = app.borrow().popup.clone();
    // The details card's own menu: what it chose replaces the card.
    if kind == "event" {
        pointer::close_cards(app);
    }
    match (kind.as_str(), choice) {
        ("event", "open") => {
            sheet::open_id(app, &id);
        }
        ("event", "move") => start_move(app, &id),
        ("event", "copy") => {
            app.borrow_mut().sel = Some(id);
            copy(app);
        }
        ("event", "duplicate") => {
            app.borrow_mut().sel = Some(id.clone());
            copy(app);
            paste(app);
        }
        ("event", "skip") => delete(app, &id, Some(Scope::This)),
        ("event", "delete") => delete(app, &id, None),
        ("event", "keep") => {
            let file = {
                let a = app.borrow();
                a.store.resolve(&id).map(|(i, _)| i.file.clone()).ok()
            };
            if let Some(f) = file {
                let r = app.borrow_mut().store.keep_conflict(&f, now_ms());
                if let Err(e) = r {
                    app.borrow_mut().toast(&werr(&e), 1, "");
                }
                view::refresh_all(app);
            }
        }
        ("event", "cal") => {
            let cals: Vec<(String, String)> = app
                .borrow()
                .store
                .cals
                .iter()
                .map(|c| (c.id.clone(), c.name.clone()))
                .collect();
            let items: Vec<(&str, &str)> =
                cals.iter().map(|(i, n)| (i.as_str(), n.as_str())).collect();
            popup(app, "to-cal", &id, items, None);
        }
        ("event", "todo") => make_task(app, &id),
        ("to-cal", c) => {
            let uid = glasslet_shell::id::split(&id).0.to_string();
            let from = app
                .borrow()
                .store
                .item(&uid)
                .map(|i| i.cal.clone())
                .unwrap_or_default();
            let r = app.borrow_mut().store.move_to_cal(&uid, c, now_ms());
            match r {
                Ok(()) => {
                    let mut a = app.borrow_mut();
                    // Its key names the new calendar now.
                    a.sel = Some(a.store.in_cal(&id, c));
                    let uid = a.store.in_cal(&uid, c);
                    a.push_undo(Undo::Moved { uid, cal: from });
                }
                Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
            }
            view::refresh_all(app);
        }
        ("delete", "this") => delete(app, &id, Some(Scope::This)),
        ("delete", "all") => delete(app, &id, Some(Scope::All)),
        ("todo", "done") => check_task(app, &id),
        ("todo", "open-todo") => {
            glasslet_shell::reminders::open(&glasslet_shell::reminders::Open {
                app: "todo".into(),
                id,
            });
        }
        ("cell", "new") => pointer::quick_card_on_cursor(app),
        ("cal-add", "new-cal") => cal_act(app, "add", ""),
        ("cal-add", "accounts") => show_page(app, "settings"),
        ("cell", "new-all-day") => {
            let d = app.borrow().cursor;
            sheet::open_new(app, Moment::Day(d), None, "", None);
        }
        ("cell", "paste") => {
            paste(app);
        }
        ("repeat", r) => sheet::set_repeat(app, r),
        ("cal-menu", c) => cal_menu_chose(app, &id, c),
        ("settings", v) => setting_value(app, &id, v),
        ("account", "sync") => sync::start(app, true),
        ("account", "remove") => {
            let mut a = app.borrow_mut();
            a.confirm = format!("acct-rm:{id}");
            a.ui.set_confirm_title(t("Remove this account?").into());
            a.ui.set_confirm_text(
                t("Its calendars stay here but stop syncing. Nothing changes in the cloud.").into(),
            );
            a.ui.set_confirm_danger(true);
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id(a.confirm.clone().into());
        }
        _ => {}
    }
}
