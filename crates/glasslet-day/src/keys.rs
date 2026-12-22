//! The window's keys.

use glasslet_day_core::event::Moment;
use glasslet_num::{to_f32, to_index, to_int};
use slint::{ComponentHandle, Model};

use crate::app::Shared;
use crate::calendars::cal_act;
use crate::date_picker::dp_open;
use crate::edit::{
    check_task, copy, delete, move_to, occurrence_start, paste, redo, resize, shift, undo,
};
use crate::i18n::t;
use crate::menu::{event_menu, popup};
use crate::moving::{finish_move, move_step, start_move};
use crate::navigate::{go_today, set_cursor, set_view, step_period};
use crate::pages::show_page;
use crate::pointer;
use crate::quick_line::{new_on_cursor, open_quick, quick_chip, quick_to_sheet, start_rename};
use crate::select::{
    keep_slot_in_view, open_selected, refresh_rows, select_at_slot, select_step, selected_event,
};
use crate::settings;
use crate::sync;
use crate::view;

/// A key of the window; false: not taken.
pub fn key(app: &Shared, k: &str) -> bool {
    if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
        eprintln!("key {k:?}");
    }
    // Esc while dragging: all back (GCAL-PARITY B.2).
    if k == "drag-cancel" {
        return pointer::cancel(app);
    }
    if pointer::is_dragging(app) {
        return true;
    }
    // V: the arrows move the event (§9).
    if app.borrow().moving.is_some() {
        moving_key(app, k);
        return true;
    }
    // The calendar panel's keys while it is open (§6): ↑ ↓ pick, Space shows/hides.
    if app.borrow().ui.get_cals_open() && matches!(k, "up" | "down" | "space" | "o") {
        cal_list_key(app, k);
        return true;
    }
    // A key acts on the calendar, so the details card goes (agy #9); `E`
    // opens its event, and the look changes nothing under it.
    if !matches!(k, "e" | "edit" | "look") {
        pointer::close_cards(app);
    }
    // The grid's keys come before the same keys of the other views.
    go_key(app, k)
        .or_else(|| grid_key(app, k))
        .or_else(|| pick_key(app, k))
        .or_else(|| event_key(app, k))
        .or_else(|| shown_key(app, k))
        .or_else(|| page_key(app, k))
        .unwrap_or(false)
}

fn moving_key(app: &Shared, k: &str) {
    let grid = view::is_grid(&app.borrow().settings.view);
    let timed = app
        .borrow()
        .moving
        .as_ref()
        .is_some_and(|m| matches!(m.to, Moment::At(_)));
    match k {
        "left" => move_step(app, -1, 0),
        "right" => move_step(app, 1, 0),
        "up" if grid && timed => move_step(app, 0, -30),
        "down" if grid && timed => move_step(app, 0, 30),
        "up" => move_step(app, -7, 0),
        "down" => move_step(app, 7, 0),
        "[" => move_step(app, 0, -30),
        "]" => move_step(app, 0, 30),
        "enter" => finish_move(app, true),
        "move-cancel" | "v" => finish_move(app, false),
        _ => {}
    }
}

fn cal_list_key(app: &Shared, k: &str) {
    let (n, sel) = {
        let a = app.borrow();
        (to_int::<i32>(a.store.cals.len()), a.ui.get_cal_sel())
    };
    match k {
        "up" => app.borrow().ui.set_cal_sel((sel - 1).max(0)),
        "down" => app.borrow().ui.set_cal_sel((sel + 1).min(n - 1).max(0)),
        // Menu / O: the selected calendar's ⋮ (beside the side bar).
        "o" => {
            let id = app
                .borrow()
                .store
                .cals
                .get(to_int::<usize>(sel.max(0)))
                .map(|c| c.id.clone());
            if let Some(id) = id {
                let y = 200 + sel.max(0) * 32;
                cal_act(app, &format!("menu:240:{y}"), &id);
            }
        }
        _ => {
            let id = app
                .borrow()
                .store
                .cals
                .get(to_int::<usize>(sel.max(0)))
                .map(|c| c.id.clone());
            if let Some(id) = id {
                cal_act(app, "toggle", &id);
            }
        }
    }
}

/// Keys that choose a view or a period.
fn go_key(app: &Shared, k: &str) -> Option<bool> {
    match k {
        // Google Calendar's keys: 1/D day, 2/W week, 3/M month, 4/X 4 days, 5/A list.
        "d" | "1" => set_view(app, "day"),
        "w" | "2" => set_view(app, "week"),
        "m" | "3" => set_view(app, "month"),
        "x" | "4" => set_view(app, "4day"),
        "a" | "5" => set_view(app, "list"),
        "t" => go_today(app),
        // Google: K/P back, J/N ahead (`,` `.` PgUp PgDn stay).
        "," | "prev" | "k" | "p" => step_period(app, -1),
        "." | "next" | "j" | "n" => step_period(app, 1),
        "g" => {
            let c = app.borrow().cursor;
            dp_open(app, "goto", c);
        }
        _ => return None,
    }
    Some(true)
}

/// The time grid's own keys: the day, the slot, the hours' height.
fn grid_key(app: &Shared, k: &str) -> Option<bool> {
    if !view::grid_on(&app.borrow()) {
        return None;
    }
    match k {
        "left" | "right" => {
            let c = app.borrow().cursor;
            app.borrow_mut().sel = None;
            set_cursor(app, c.add_days(if k == "left" { -1 } else { 1 }));
        }
        "up" | "down" => {
            {
                let mut a = app.borrow_mut();
                if a.slot_shown {
                    a.slot_min =
                        (a.slot_min + if k == "up" { -30 } else { 30 }).clamp(0, 23 * 60 + 30);
                }
                a.slot_shown = true;
            }
            select_at_slot(app);
            view::refresh_grid(app);
            keep_slot_in_view(app);
        }
        "enter" => {
            if !open_selected(app) {
                new_on_cursor(app, None);
            }
        }
        "-" | "=" => {
            let mut a = app.borrow_mut();
            let step = if k == "=" { 8 } else { -8 };
            a.settings.hour_h =
                (a.settings.hour_h + step).clamp(settings::HOUR_MIN, settings::HOUR_MAX);
            let h = a.settings.hour_h;
            a.ui.set_hour_h(to_f32(h));
            a.save_settings();
        }
        _ => return None,
    }
    Some(true)
}

/// The arrows and Enter over the month, a day's list and the list.
fn pick_key(app: &Shared, k: &str) -> Option<bool> {
    let day_open = app.borrow().ui.get_day_open();
    let month = {
        let a = app.borrow();
        a.settings.view == "month" && !a.compact
    };
    match k {
        "left" | "right" | "up" | "down" if month && !day_open => {
            let c = app.borrow().cursor;
            let n = match k {
                "left" => -1,
                "right" => 1,
                "up" => -7,
                _ => 7,
            };
            set_cursor(app, c.add_days(n));
        }
        "up" => return Some(select_step(app, -1)),
        "down" => return Some(select_step(app, 1)),
        "left" | "right" if day_open => {
            let c = app.borrow().cursor;
            set_cursor(app, c.add_days(if k == "left" { -1 } else { 1 }));
            app.borrow_mut().sel = None;
            view::refresh_day(app);
        }
        "enter" => {
            if month && !day_open {
                app.borrow_mut().sel = None;
                app.borrow().ui.set_day_open(true);
                view::refresh_day(app);
                select_step(app, 1);
            } else if !open_selected(app) {
                return Some(false);
            }
        }
        "unselect" => {
            let had = app.borrow().sel.is_some();
            app.borrow_mut().sel = None;
            refresh_rows(app);
            return Some(had);
        }
        _ => return None,
    }
    Some(true)
}

/// New events and what is done to the picked one.
fn event_key(app: &Shared, k: &str) -> Option<bool> {
    match k {
        // C: Google's new event (the quick-create pop-over); Q: the quick line.
        "c" | "new" => pointer::quick_card_on_cursor(app),
        "q" => new_on_cursor(app, None),
        "e" | "edit" => {
            // The details card's event first.
            if pointer::card_id(app).is_some() {
                pointer::ev_act(app, "edit", 0.0, 0.0);
                return Some(true);
            }
            return Some(open_selected(app));
        }
        "o" => {
            let Some(id) = app.borrow().sel.clone() else {
                // A day's menu.
                popup(
                    app,
                    "cell",
                    "",
                    &[
                        ("new", t("New event")),
                        ("new-all-day", t("New all-day event")),
                        ("paste", t("Paste (Ctrl+V)")),
                    ],
                    None,
                );
                return Some(true);
            };
            event_menu(app, &id, None);
        }
        "space" => {
            let Some(sel) = app.borrow().sel.clone() else {
                return Some(false);
            };
            if let Some(tid) = sel.strip_prefix("todo:") {
                check_task(app, tid);
            } else {
                return Some(false);
            }
        }
        "delete" | "backspace" => {
            let Some(id) = selected_event(app) else {
                return Some(false);
            };
            delete(app, &id, None);
        }
        "z" | "u" | "undo" => undo(app),
        "redo" => redo(app),
        "v" => {
            let Some(id) = selected_event(app) else {
                return Some(false);
            };
            start_move(app, &id);
        }
        "[" => return Some(resize(app, false)),
        "]" => return Some(resize(app, true)),
        "alt-left" | "alt-right" | "alt-up" | "alt-down" => {
            let Some(id) = selected_event(app) else {
                return Some(false);
            };
            let Some(from) = occurrence_start(app, &id) else {
                return Some(false);
            };
            let to = match k {
                "alt-left" => shift(from, -1, 0),
                "alt-right" => shift(from, 1, 0),
                "alt-up" => shift(from, -7, 0),
                _ => shift(from, 7, 0),
            };
            move_to(app, &id, to);
            set_cursor(app, to.date());
        }
        "copy" => return Some(copy(app)),
        "paste" => return Some(paste(app)),
        "quick-sheet" => quick_to_sheet(app),
        "quick-alt" => {
            let has = app
                .borrow()
                .ui
                .get_quick_chips()
                .iter()
                .position(|c| c.kind == "alt");
            if let Some(i) = has {
                quick_chip(app, to_int::<i32>(i));
            }
        }
        _ => return None,
    }
    Some(true)
}

/// What is shown beside the events.
fn shown_key(app: &Shared, k: &str) -> Option<bool> {
    match k {
        "b" => {
            let open = !app.borrow().ui.get_cals_open();
            app.borrow().ui.set_cals_open(open);
        }
        "l" => {
            let mut a = app.borrow_mut();
            a.settings.lunar = (a.settings.lunar + 1) % 3;
            let note = [
                t("Lunar dates: off"),
                t("Lunar dates: 1st and 15th"),
                t("Lunar dates: every day"),
            ][to_index(a.settings.lunar)];
            a.toast(note, 0, "");
            a.save_settings();
            drop(a);
            view::refresh_all(app);
        }
        "h" => {
            let mut a = app.borrow_mut();
            a.settings.show.holidays = !a.settings.show.holidays;
            a.save_settings();
            drop(a);
            view::refresh_all(app);
        }
        "i" => {
            let mut a = app.borrow_mut();
            a.settings.show.todos = !a.settings.show.todos;
            a.save_settings();
            drop(a);
            view::refresh_all(app);
        }
        "look" => crate::platform::look::set_mode(crate::platform::look::next(
            crate::platform::look::current().0,
        )),
        _ => return None,
    }
    Some(true)
}

/// Search, the calendars, the pages and the sync.
fn page_key(app: &Shared, k: &str) -> Option<bool> {
    match k {
        "search" => open_quick(app, "search"),
        // Google's `+`: add a calendar (the panel opens with its choices).
        "+" | "cal-add" => {
            app.borrow().ui.set_cals_open(true);
            let x = {
                let a = app.borrow();
                // PopupMenu puts its right edge here: in the side bar or panel.
                let w =
                    a.ui.window()
                        .size()
                        .to_logical(a.ui.window().scale_factor())
                        .width;
                if a.ui.get_side_fits() {
                    236.0
                } else {
                    (w * 0.85).min(300.0)
                }
            };
            popup(
                app,
                "cal-add",
                "",
                &[
                    ("new-cal", t("New calendar")),
                    ("accounts", t("Add an account (Settings)")),
                ],
                Some((x.max(8.0), 110.0)),
            );
        }
        "help" | "?" => show_page(app, "help"),
        // Google's R refreshes: sync now, then draw again.
        "sync" | "r" => {
            sync::start(app, true);
            view::refresh_all(app);
        }
        "settings" | "s" => show_page(app, "settings"),
        "rename" => {
            let i = app.borrow().ui.get_cal_sel();
            let cal = app
                .borrow()
                .store
                .cals
                .get(to_int::<usize>(i.max(0)))
                .map(|c| (c.id.clone(), c.name.clone()));
            let Some((id, name)) = cal else {
                return Some(false);
            };
            start_rename(app, &id, &name);
        }
        _ => return None,
    }
    Some(true)
}
