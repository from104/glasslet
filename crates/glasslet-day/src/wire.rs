//! The window's callbacks.

use std::rc::Rc;
use std::time::Duration;

use glasslet_cal_core::Date;
use glasslet_day_core::event::Moment;
use glasslet_day_core::store::Scope;
use glasslet_day_core::time::Wall;
use glasslet_num::to_int;
use slint::{ComponentHandle, Model};

use crate::app::{Shared, drop_toast};
use crate::calendars::cal_act;
use crate::date_picker::{dp_fill, dp_open, dp_pick, tk_key, tk_open};
use crate::edit::{check_task, copy, delete, make_task, paste, undo};
use crate::i18n::t;
use crate::keys::key;
use crate::menu::{event_menu, popup, popup_chose};
use crate::moving::{cell_pressed, finish_move};
use crate::navigate::{go_today, set_cursor, set_view, step_period};
use crate::pages::{confirm_chose, show_page, tips_act, trash_act};
use crate::platform;
use crate::platform::native::Big;
use crate::pointer;
use crate::quick_line::{new_on_cursor, quick_chip, quick_done, quick_edited};
use crate::select::{open_selected, refresh_rows};
use crate::settings_page::setting;
use crate::sheet;
use crate::sync;
use crate::view;
use crate::view::today;
use crate::window::{apply_on_top, layout_sync, quit, set_fullscreen};
use crate::{Tint, Tints};

pub fn wire(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    macro_rules! on {
        ($m:ident, |$a:ident $(, $p:ident)*| $body:block) => {{
            let up = up.clone();
            ui.$m(move |$($p),*| {
                if let Some($a) = up() {
                    $body
                }
            });
        }};
    }
    macro_rules! on_ret {
        ($m:ident, $def:expr, |$a:ident $(, $p:ident)*| $body:block) => {{
            let up = up.clone();
            ui.$m(move |$($p),*| match up() {
                Some($a) => $body,
                None => $def,
            });
        }};
    }
    on_ret!(on_key, false, |app, k| { key(&app, &k) });
    on!(on_header, |app, h| {
        match h.as_str() {
            // Phone: straight to the full editor (Google Calendar's +).
            "add" | "add-day" if platform::phone() => pointer::new_event_sheet(&app),
            "add" => pointer::quick_card_on_cursor(&app),
            "add-day" => pointer::quick_card_on_cursor(&app),
            "prev" => step_period(&app, -1),
            "next" => step_period(&app, 1),
            "today" => go_today(&app),
            "month" | "list" | "week" | "4day" | "day" => set_view(&app, &h),
            "cals" => {
                key(&app, "b");
            }
            "goto" => {
                key(&app, "g");
            }
            "pin" => {
                let mut a = app.borrow_mut();
                a.settings.on_top = !a.settings.on_top;
                a.ui.set_on_top(a.settings.on_top);
                apply_on_top(a.ui.window(), a.settings.on_top);
                a.save_settings();
            }
            "minimize" => {
                app.borrow().ui.window().set_minimized(true);
            }
            "maximize" => set_fullscreen(&app, None, Big::Max),
            "fullscreen" => set_fullscreen(&app, None, Big::Full),
            "close" => quit(&app),
            "sync" => sync::start(&app, true),
            _ => {}
        }
    });
    on!(on_layout_changed, |app, _phone| { layout_sync(&app) });
    on!(on_tips_act, |app, id| { tips_act(&app, &id) });
    on!(on_menu_pick, |app, id| {
        match id.as_str() {
            "add" => pointer::quick_card_on_cursor(&app),
            "quick" => new_on_cursor(&app, None),
            "fullscreen" => set_fullscreen(&app, None, Big::Full),
            "tips" => tips_act(&app, "tips"),
            "month" | "list" | "week" | "4day" | "day" => set_view(&app, &id),
            "goto" => {
                key(&app, "g");
            }
            "cals" => {
                key(&app, "b");
            }
            // A touch window's menu (the desktop types /).
            "search" => {
                key(&app, "search");
            }
            "import" => app.borrow_mut().toast(
                t("Import: glasslet-cli day import FILE.ics (the window's import comes in 1.5)"),
                0,
                "",
            ),
            "trash" | "settings" | "help" | "about" => show_page(&app, &id),
            "sync" => sync::start(&app, true),
            "quit" => quit(&app),
            _ => {}
        }
    });
    on!(on_popup_chose, |app, id| { popup_chose(&app, &id) });
    on!(on_cell_pressed, |app, i, x, y| {
        let _ = (x, y);
        cell_pressed(&app, i);
    });
    on!(on_month_press, |app, x, y, ox, oy, cw, ch, moving| {
        pointer::month_press(&app, x, y, ox, oy, cw, ch, moving);
    });
    on!(on_month_drag, |app, x, y| {
        pointer::month_drag(&app, x, y);
    });
    on!(on_month_release, |app, x, y, ok| {
        pointer::month_release(&app, x, y, ok);
    });
    on!(on_grid_press, |app, w, id, x, y, ox, oy, cw, top| {
        pointer::grid_press(&app, &w, &id, x, y, ox, oy, cw, top);
    });
    on!(on_grid_drag, |app, x, y| { pointer::grid_drag(&app, x, y) });
    on_ret!(on_card_press, false, |app, x, y| {
        pointer::card_press(&app, x, y)
    });
    on!(on_grid_release, |app, x, y, ok| {
        pointer::grid_release(&app, x, y, ok);
    });
    on!(on_qc_act, |app, a0| { pointer::qc_act(&app, &a0) });
    on!(on_ev_act, |app, a0, x, y| {
        pointer::ev_act(&app, &a0, x, y);
    });
    on!(on_cell_menu, |app, i, x, y| {
        let grid = {
            let a = app.borrow();
            glasslet_cal_core::month_grid(a.month.0, a.month.1, a.shared.week_start)
        };
        set_cursor(&app, grid[to_int::<usize>(i.clamp(0, 41))]);
        app.borrow_mut().sel = None;
        popup(
            &app,
            "cell",
            "",
            vec![
                ("new", t("New event")),
                ("new-all-day", t("New all-day event")),
                ("paste", t("Paste (Ctrl+V)")),
            ],
            Some((x, y + 40.0)),
        );
    });
    on!(on_row_act, |app, act, id, _where| {
        match act.as_str() {
            "pick" => {
                app.borrow_mut().sel = Some(id.to_string());
                refresh_rows(&app);
            }
            "open" => {
                if id == "earlier" {
                    {
                        let mut a = app.borrow_mut();
                        a.list_from = a.list_from.add_months(-1);
                    }
                    let before = app.borrow().ui.get_list_scroll();
                    view::refresh_list(&app);
                    // Keep the place: the rows above grew.
                    app.borrow().ui.set_list_scroll(before);
                } else {
                    app.borrow_mut().sel = Some(id.to_string());
                    open_selected(&app);
                }
            }
            "check" => {
                if let Some(tid) = id.strip_prefix("todo:") {
                    check_task(&app, tid);
                }
            }
            _ => {}
        }
    });
    on!(on_row_menu, |app, id, _w, x, y| {
        app.borrow_mut().sel = Some(id.to_string());
        refresh_rows(&app);
        event_menu(&app, &id, Some((x, y)));
    });
    on!(on_grid_act, |app, act, id| {
        if act.as_str() == "pick" {
            {
                let mut a = app.borrow_mut();
                a.sel = Some(id.to_string());
                a.slot_shown = false;
            }
            view::refresh_grid(&app);
        } else {
            app.borrow_mut().sel = Some(id.to_string());
            open_selected(&app);
        }
    });
    on!(on_grid_menu, |app, id, x, y| {
        app.borrow_mut().sel = Some(id.to_string());
        view::refresh_grid(&app);
        event_menu(&app, &id, Some((x, y)));
    });
    on!(on_grid_slot, |app, col, min, open| {
        let (from, n) = view::grid_range(&app.borrow());
        let d = from.add_days(i64::from(col).clamp(0, n - 1));
        {
            let mut a = app.borrow_mut();
            a.slot_min = to_int::<i64>(min).clamp(0, 23 * 60 + 30);
            a.slot_shown = true;
            a.sel = None;
        }
        // V: a press on a slot moves there.
        if app.borrow().moving.is_some() {
            let to = Moment::At(Wall::new(
                d,
                to_int::<u8>(to_int::<i64>(min) / 60),
                to_int::<u8>(to_int::<i64>(min) % 60),
            ));
            if let Some(m) = app.borrow_mut().moving.as_mut() {
                m.to = to;
            }
            finish_move(&app, true);
            return;
        }
        set_cursor(&app, d);
        if open && platform::phone() {
            pointer::new_event_sheet(&app);
        } else if open {
            new_on_cursor(&app, None);
        }
    });
    on!(on_grid_head, |app, col| {
        let (from, _) = view::grid_range(&app.borrow());
        app.borrow_mut().cursor = from.add_days(i64::from(col));
        set_view(&app, "day");
    });
    on!(on_quick_edited, |app, t0| { quick_edited(&app, &t0) });
    on!(on_quick_done, |app, ok| { quick_done(&app, ok) });
    on!(on_quick_chip, |app, i| { quick_chip(&app, i) });
    on!(on_sheet_edit, |app, f, v| { sheet::edited(&app, &f, &v) });
    on!(on_sheet_act, |app, a0| {
        let a0 = a0.to_string();
        if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
            eprintln!("sheet {a0:?}");
        }
        match a0.as_str() {
            "close" => sheet::close(&app),
            "create" => {
                sheet::create_now(&app);
                sheet::close(&app);
            }
            "retry" => {
                sheet::flush(&app);
                let ch = app.borrow_mut().draft.unsaved.take();
                sheet::commit(&app, ch.unwrap_or_default());
            }
            "all-day" => sheet::toggle_all_day(&app),
            "start-date" => {
                let d = sheet::start_date(&app);
                dp_open(&app, "start", d);
            }
            "end-date" => {
                let d = sheet::end_date(&app);
                dp_open(&app, "end", d);
            }
            "start-time" => tk_open(&app, "start", t("Starts at")),
            "end-time" => tk_open(&app, "end", t("Ends at")),
            "repeat" => {
                let items = sheet::repeat_choices(&app);
                let refs: Vec<(&str, &str)> = items
                    .iter()
                    .map(|(a, b)| (a.as_str(), b.as_str()))
                    .collect();
                popup(&app, "repeat", "", refs, None);
            }
            "scope-this" => sheet::scope(&app, Some(Scope::This)),
            "scope-all" => sheet::scope(&app, Some(Scope::All)),
            "scope-cancel" => sheet::scope(&app, None),
            "conflict-theirs" => {
                app.borrow_mut().store.reload();
                let id = app.borrow().draft.uid.clone();
                if let Some(id) = id {
                    sheet::open_id(&app, &id);
                }
            }
            "conflict-mine" => {
                sheet::flush(&app);
                app.borrow_mut().store.reload();
                let ch = {
                    let mut a = app.borrow_mut();
                    a.draft.conflict = false;
                    // Mine over theirs: from what is there now.
                    let uid = a.draft.uid.clone();
                    a.draft.base_seen = uid.and_then(|u| a.store.seen_of(&u));
                    a.draft.unsaved.take()
                };
                sheet::commit(&app, ch.unwrap_or_default());
            }
            "start-clock" => {
                #[cfg(not(target_os = "android"))]
                let _ = std::process::Command::new(glasslet_shell::reminders::app_exe("clock"))
                    .arg("--background")
                    .spawn();
                app.borrow_mut().scratch_clock_ok = true;
                sheet::show(&app);
            }
            "todo" => {
                let id = {
                    let a = app.borrow();
                    match (&a.draft.uid, &a.draft.rid) {
                        (Some(u), Some(r)) => Some(format!("{u}@{r}")),
                        (Some(u), None) => Some(u.clone()),
                        _ => None,
                    }
                };
                if let Some(id) = id {
                    make_task(&app, &id);
                }
            }
            "duplicate" => {
                let id = app.borrow().draft.uid.clone();
                if let Some(id) = id {
                    app.borrow_mut().sel = Some(id);
                    copy(&app);
                    paste(&app);
                }
            }
            "delete" => {
                let id = {
                    let a = app.borrow();
                    match (&a.draft.uid, &a.draft.rid) {
                        (Some(u), Some(r)) => Some(format!("{u}@{r}")),
                        (Some(u), None) => Some(u.clone()),
                        _ => None,
                    }
                };
                if let Some(id) = id {
                    delete(&app, &id, None);
                }
            }
            s if s.starts_with("len:") => sheet::set_length(&app, s[4..].parse().unwrap_or(60)),
            s if s.starts_with("cal:") => sheet::set_cal(&app, &s[4..]),
            s if s.starts_with("remind:") => sheet::toggle_remind(&app, &s[7..]),
            _ => {}
        }
    });
    on!(on_dp_step, |app, n| {
        {
            let mut a = app.borrow_mut();
            let (y, m) = a.dp_month;
            let d = Date { y, m, d: 1 }.add_months(n);
            a.dp_month = (d.y, d.m);
        }
        dp_fill(&app, None);
    });
    on!(on_dp_pick, |app, i| {
        let grid = {
            let a = app.borrow();
            glasslet_cal_core::month_grid(a.dp_month.0, a.dp_month.1, a.shared.week_start)
        };
        dp_pick(&app, grid[to_int::<usize>(i.clamp(0, 41))]);
    });
    // The side bar's small month (GCAL-PARITY §H).
    on!(on_mini_step, |app, n| {
        {
            let mut a = app.borrow_mut();
            let (y, m) = a.mini_month;
            let d = Date { y, m, d: 1 }.add_months(n);
            a.mini_month = (d.y, d.m);
        }
        view::refresh_mini(&app);
    });
    on!(on_mini_pick, |app, i| {
        let d = {
            let a = app.borrow();
            glasslet_cal_core::month_grid(a.mini_month.0, a.mini_month.1, a.shared.week_start)
                [to_int::<usize>(i.clamp(0, 41))]
        };
        set_cursor(&app, d);
        {
            let mut a = app.borrow_mut();
            a.list_from = d;
            a.list_to = d.add_days(60);
        }
        view::refresh_all(&app);
    });
    on!(on_dp_act, |app, a0| {
        match a0.as_str() {
            "today" => {
                let d = today();
                app.borrow_mut().dp_month = (d.y, d.m);
                dp_pick(&app, d);
            }
            "next-week" => {
                let d = today().add_days(7);
                dp_pick(&app, d);
            }
            "close" => {
                app.borrow().ui.set_dp_open(false);
                let sheet = app.borrow().draft.open;
                if sheet {
                    app.borrow().ui.invoke_focus_sheet();
                } else {
                    app.borrow().ui.invoke_focus_keys();
                }
            }
            _ => {}
        }
    });
    on!(on_tk_key, |app, k| { tk_key(&app, &k) });
    on!(on_cal_act, |app, a0, id| { cal_act(&app, &a0, &id) });
    on!(on_setting, |app, id| { setting(&app, &id) });
    on!(on_trash_act, |app, a0, id| { trash_act(&app, &a0, &id) });
    on!(on_help_act, |app, id| {
        let _ = app;
        if let Some(url) = glasslet_shell::about::link(&id) {
            platform::open_url(url);
        }
    });
    on!(on_toast_action, |app, id, a0| {
        if a0 == "undo" {
            undo(&app);
        }
        // Any press (the action or ×) takes the toast away.
        drop_toast(&app, id);
    });
    on!(on_confirm_chose, |app, y| { confirm_chose(&app, y) });
    on!(on_move_by, |app, dx, dy, first| {
        let a = app.borrow();
        a.mover.move_by(a.ui.window(), dx, dy, first);
    });
    on!(on_resize_by, |app,
                       ex,
                       ey,
                       dx,
                       dy,
                       first,
                       mw,
                       mh,
                       xw,
                       xh| {
        let a = app.borrow();
        a.mover.resize_within(
            a.ui.window(),
            crate::platform::drag::Resize {
                edge: (ex, ey),
                dx,
                dy,
                first,
                bounds: None,
                min: (mw, mh),
                max: (xw, xh),
            },
        );
    });
    on!(on_compact_changed, |app, c| {
        app.borrow_mut().compact = c;
        view::refresh_all(&app);
    });
    on!(on_colour_chosen, |app, i| {
        let mut a = app.borrow_mut();
        let name = glasslet_shell::tint::TINTS
            .get(to_int::<usize>(i.max(0)))
            .copied()
            .unwrap_or("azalea");
        a.settings.tint = name.into();
        let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
        a.ui.set_tint(view::tint_named(&all, name));
        a.ui.set_tint_pick(i);
        a.save_settings();
    });
    on!(on_alpha_chosen, |app, v| {
        let mut a = app.borrow_mut();
        a.settings.alpha = v.clamp(0.5, 1.0);
        a.save_settings();
    });
    // Sticky keys reach Slint (UX §3), and pop-ups close when focus goes (§1).
    {
        use crate::platform::native::Event;
        let w = ui.as_weak();
        let up = up.clone();
        crate::platform::native::on_event(ui.window(), move |_, ev| {
            if *ev == Event::Focused(false)
                && let Some(ui) = w.upgrade()
            {
                // The keys come back to the window, not to the closed
                // menu's scope (it would keep them, dead, after the focus returns).
                let had = ui.get_menu_open() || ui.get_popup_open();
                ui.set_menu_open(false);
                ui.set_popup_open(false);
                ui.set_glass_open(false);
                if had {
                    if ui.get_sheet_open() {
                        ui.invoke_focus_scope();
                    } else {
                        ui.invoke_focus_keys();
                    }
                }
            }
            // The window manager's own full screen (sway `fullscreen toggle`).
            // Qt sends the resize before its window state changes, so look
            // a moment later.
            if matches!(ev, Event::Resized | Event::Moved)
                && let Some(app) = up()
            {
                // Once soon, once when a slow window state has caught up.
                for ms in [30, 400] {
                    let w = Rc::downgrade(&app);
                    slint::Timer::single_shot(Duration::from_millis(ms), move || {
                        if let Some(app) = w.upgrade()
                            && let Ok(a) = app.try_borrow()
                        {
                            if let Some(on) = a.fullscreen.sync(a.ui.window()) {
                                a.ui.set_fullscreen(on);
                            }
                            let max = a.ui.get_fullscreen() && a.fullscreen.kind() == Big::Max;
                            a.ui.set_maxed(max);
                        }
                    });
                }
            }
            false
        });
    }
    on!(on_fullscreen_go, |app| {
        let a = app.borrow();
        if a.ui.get_fullscreen() {
            a.fullscreen.set(a.ui.window(), true);
        }
    });
    ui.window().on_close_requested({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                quit(&app);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
}
