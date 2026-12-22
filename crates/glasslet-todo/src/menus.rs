//! The pop-up menus and what a choice in them does.

use std::cell::Cell;
use std::time::Duration;

use glasslet_todo_core::Due;
use slint::ComponentHandle;

use crate::act::{check_targets, delete, due_of, move_to_list, set_remind, star};
use crate::app::{Shared, Where};
use crate::detail::open_detail;
use crate::i18n::t;
use crate::ops::{Op, apply};
use crate::order::reorder_to;
use crate::pick::{go, targets};
use crate::pickers::{dp_open, tk_open};
use crate::side::side_chose;
use crate::view::model;
use crate::{MenuEntry, pages, platform, tree_ui, view};

thread_local! {
    /// A menu's choice is running: the menu just closed in this same turn.
    pub static IN_CHOSE: Cell<bool> = const { Cell::new(false) };
}

pub fn entry(id: &str, label: &str, key: &str) -> MenuEntry {
    MenuEntry {
        id: id.into(),
        label: label.into(),
        key: key.into(),
        ..MenuEntry::default()
    }
}

pub fn sep() -> MenuEntry {
    MenuEntry {
        separator: true,
        ..MenuEntry::default()
    }
}

pub fn show_popup(
    app: &Shared,
    kind: &str,
    id: &str,
    items: Vec<MenuEntry>,
    at: Option<(f32, f32)>,
) {
    let mut a = app.borrow_mut();
    a.popup = (kind.into(), id.into());
    let (x, y) = at.unwrap_or_else(|| {
        let y = a
            .cursor
            .as_deref()
            .and_then(|c| view::place_of(&a, c))
            .map_or(120.0, |(y, _)| y + a.ui.get_list_y() + 120.0);
        (
            a.ui.window()
                .size()
                .to_logical(a.ui.window().scale_factor())
                .width
                * 0.3
                + 200.0,
            y,
        )
    });
    // A cursor row scrolled above the list would put the menu off the top.
    let y = y.max(44.0);
    a.ui.set_menu_open(false);
    a.ui.set_glass_open(false);
    a.ui.set_popup_items(model(items));
    a.ui.set_popup_x(x);
    a.ui.set_popup_y(y);
    if IN_CHOSE.with(std::cell::Cell::get) {
        // A sub-menu from a menu's choice: open = false → true in one turn
        // would not count as a change, so the menu would get no focus and
        // keep the old highlight. Open it on the next turn.
        let w = a.ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(16), move || {
            if let Some(ui) = w.upgrade() {
                ui.set_popup_open(true);
            }
        });
    } else {
        a.ui.set_popup_open(true);
    }
}

pub fn row_menu(app: &Shared, at: Option<(f32, f32)>) {
    let ids = targets(&app.borrow());
    let Some(first) = ids.first().cloned() else {
        return;
    };
    let (done, star) = app
        .borrow()
        .store
        .get(&first)
        .map_or((false, false), |t0| (t0.done, t0.star));
    app.borrow_mut().targets.clone_from(&ids);
    let mut items = vec![
        entry(
            "check",
            if done { t("Not done") } else { t("Done") },
            "Space",
        ),
        entry("due", t("Due…"), "D"),
        entry("remind", t("Reminder…"), "B"),
        entry(
            "star",
            if star { t("Unstar") } else { t("Star") },
            if star { "-" } else { "+" },
        ),
        entry("move", t("Move to list…"), "M"),
    ];
    if ids.len() == 1 {
        items.push(entry("open", t("Details"), "E"));
        items.push(entry("rename", t("Edit title"), "Enter"));
        if !done {
            items.push(entry("sub", t("Add a subtask"), "A"));
        }
    }
    let is_sub = app.borrow().store.parent_of(&first).is_some();
    if !done {
        items.push(if is_sub {
            entry("outdent", t("Not a subtask"), "Shift+Tab")
        } else {
            entry("indent", t("Make a subtask"), "Tab")
        });
    }
    items.push(sep());
    items.push(entry("top", t("To the top"), "Ctrl+Shift+↑"));
    items.push(entry("bottom", t("To the bottom"), "Ctrl+Shift+↓"));
    items.push(sep());
    let mut del = entry("delete", t("To the trash"), "Del");
    del.danger = true;
    items.push(del);
    show_popup(app, "row", &first, items, at);
}

pub fn list_menu(app: &Shared, kind: &str, ids: Vec<String>, at: Option<(f32, f32)>) {
    let items: Vec<MenuEntry> = {
        let a = app.borrow();
        let cur = ids
            .first()
            .and_then(|i| a.store.list_of(i))
            .map(|l| l.id.clone());
        a.store
            .lists
            .iter()
            .map(|e| {
                let mut m = entry(&e.list.id, &e.list.name, "");
                if cur.as_deref() == Some(e.list.id.as_str()) {
                    m.caption = t("now").into();
                }
                m
            })
            .collect()
    };
    if kind == "move" && ids.is_empty() {
        return;
    }
    app.borrow_mut().targets = ids;
    show_popup(app, kind, "", items, at);
}

pub fn remind_menu(app: &Shared, ids: &[String], at: Option<(f32, f32)>) {
    // Only tasks with a due can ring; minute offsets only when every one has a time
    // (a date-only due starts at 00:00, so −10 min would ring the night before).
    let (ids, timed): (Vec<String>, bool) = {
        let a = app.borrow();
        let dues: Vec<(String, Due)> = ids
            .iter()
            .filter_map(|i| due_of(&a, i).map(|d| (i.clone(), d)))
            .collect();
        let timed = dues.iter().all(|(_, d)| d.time.is_some());
        (dues.into_iter().map(|x| x.0).collect(), timed)
    };
    if ids.is_empty() {
        app.borrow_mut().toast(t("Set a due first (D)"), 1, "");
        return;
    }
    let mut items = if timed {
        vec![
            entry("0m", t("At the due time"), ""),
            entry("-10m", t("10 min before"), ""),
            entry("-1h", t("1 hour before"), ""),
            entry(
                "-1d@09:00",
                &view::remind_text(&app.borrow(), "-1d@09:00"),
                "",
            ),
        ]
    } else {
        vec![
            entry(
                "0d@09:00",
                &view::remind_text(&app.borrow(), "0d@09:00"),
                "",
            ),
            entry(
                "-1d@09:00",
                &view::remind_text(&app.borrow(), "-1d@09:00"),
                "",
            ),
        ]
    };
    items.push(entry("custom", t("At a time…"), ""));
    items.push(entry("off", t("No reminder"), ""));
    // Clock rings the reminders; say so when it is not running (§9.2).
    // A phone posts its own reminders (platform::post_reminders).
    let clock_off =
        !platform::MOBILE && !glasslet_shell::instance::running(&app.borrow().clock_state);
    if clock_off {
        items.push(sep());
        let mut m = entry("start-clock", t("Clock is off, so it will not ring"), "");
        m.caption = t("Start Clock").into();
        m.danger = true;
        items.push(m);
    }
    app.borrow_mut().targets = ids;
    show_popup(app, "remind", "", items, at);
}

pub fn popup_chose(app: &Shared, choice: &str) {
    let (kind, pid) = app.borrow().popup.clone();
    let ids = app.borrow().targets.clone();
    match kind.as_str() {
        "row" => match choice {
            "check" => check_targets(app),
            "due" => dp_open(app, "due", ids),
            "remind" => remind_menu(app, &ids, None),
            "star" => star(app, &ids),
            "move" => list_menu(app, "move", ids, None),
            "open" => open_detail(app, &pid),
            "rename" => tree_ui::start_edit(app, &pid),
            "sub" => tree_ui::add_sub(app, &pid),
            "indent" => tree_ui::indent(app, &ids, true),
            "outdent" => tree_ui::indent(app, &ids, false),
            "top" => reorder_to(app, ids, true),
            "bottom" => reorder_to(app, ids, false),
            "delete" => delete(app, &ids),
            _ => {}
        },
        "move" => move_to_list(app, &ids, choice),
        "goto" => go(app, Where::List(choice.to_string())),
        "remind" => match choice {
            "custom" => tk_open(app, "remind", ids, t("Remind at (on the due day)")),
            "off" => set_remind(app, &ids, ""),
            "start-clock" => start_clock(app),
            r => set_remind(app, &ids, r),
        },
        "side" => side_chose(app, &pid, choice),
        "sort" => {
            {
                let mut a = app.borrow_mut();
                if choice == "mine" {
                    a.sort.remove(&pid);
                } else {
                    a.sort.insert(pid.clone(), choice.to_string());
                }
                a.save_view();
                a.replace_rows.set(false);
            }
            view::refresh(app);
        }
        "tint" => {
            apply(
                app,
                vec![Op::ListTint(pid.clone(), choice.to_string())],
                vec![],
            );
            view::refresh(app);
        }
        "deflist" => {
            let mut a = app.borrow_mut();
            a.settings.default_list = choice.to_string();
            a.save_settings();
            drop(a);
            pages::settings_rows(app);
        }
        _ => {}
    }
}

fn start_clock(app: &Shared) {
    if glasslet_shell::paths::is_scratch() {
        app.borrow_mut()
            .toast(t("A scratch run does not start Clock"), 0, "");
        return;
    }
    let exe = std::env::current_exe().ok().and_then(|p| {
        p.parent().map(|d| {
            d.join(if cfg!(windows) {
                "glasslet-clock.exe"
            } else {
                "glasslet-clock"
            })
        })
    });
    match exe
        .filter(|p| p.exists())
        .map(|p| std::process::Command::new(p).arg("--background").spawn())
    {
        Some(Ok(_)) => app.borrow_mut().toast(t("Clock started"), 0, ""),
        _ => app
            .borrow_mut()
            .toast(t("Clock was not found next to Todo"), 1, ""),
    }
}
