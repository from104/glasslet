//! The window's callbacks, each to the function that does it.

use std::rc::Rc;
use std::time::Duration;

use glasslet_cal_core::Date;
use glasslet_num::to_int;
use slint::{ComponentHandle, Model};

use crate::app::{Shared, Where, drop_toast};
use crate::beat::reload_if_changed;
use crate::confirm::confirm_chose;
use crate::detail::{ASK_ON_UP, detail_act, detail_edit};
use crate::i18n::t;
use crate::keys::{key, row_act};
use crate::menus::{IN_CHOSE, popup_chose, row_menu};
use crate::ops::{retry, undo};
use crate::pick::is_task_row;
use crate::pick::{board_focus, board_row, pick, search_edited, search_start, set_cursor};
use crate::pickers::{dp_fill, dp_pick, refocus, tk_key};
use crate::platform::native::{Big, Event};
use crate::quick_add::{new_task, quick_chip, quick_done, quick_due_open, quick_edited, quick_key};
use crate::side::{side_edit_done, side_menu, side_pick, start_list_edit};
use crate::tips::tips_act;
use crate::window::{apply_on_top, quit, set_fullscreen};
use crate::{Tint, Tints, TodoWin, TodoWindow, pages, sync, tree_ui, view};

/// `on!(ui, app, on_x, |app, args| { … })`: the callback holds the app weakly.
macro_rules! on {
    ($ui:ident, $from:ident, $m:ident, |$a:ident $(, $p:ident)*| $body:block) => {{
        let weak = Rc::downgrade($from);
        $ui.$m(move |$($p),*| {
            if let Some($a) = weak.upgrade() {
                $body
            }
        });
    }};
}

pub fn wire(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    wire_commands(&ui, app);
    wire_side_and_quick(&ui, app);
    wire_rows(&ui, app);
    wire_detail_and_pickers(&ui, app);
    wire_answers(&ui, app);
    wire_window(&ui, app);
    wire_events(&ui, app);
}

/// The keys, the header and the menu.
fn wire_commands(ui: &TodoWindow, app: &Shared) {
    {
        let weak = Rc::downgrade(app);
        ui.on_key(move |k| match weak.upgrade() {
            Some(app) => key(&app, &k),
            None => false,
        });
    }
    on!(ui, app, on_header, |app, h| {
        match h.as_str() {
            "add" => new_task(&app),
            "quick-due" => quick_due_open(&app),
            "new-list" => start_list_edit(&app, "+new"),
            "retry" => retry(&app),
            "pin" => {
                let mut a = app.borrow_mut();
                a.win.on_top = !a.win.on_top;
                a.ui.set_on_top(a.win.on_top);
                apply_on_top(a.ui.window(), a.win.on_top);
                a.win.save(&a.roots.state);
            }
            "minimize" => {
                app.borrow().ui.window().set_minimized(true);
            }
            "maximize" => set_fullscreen(&app, None, Big::Max),
            "fullscreen" => set_fullscreen(&app, None, Big::Full),
            "close" => quit(&app),
            "sync" => sync::start(&app, true, false, false),
            _ => {}
        }
    });
    // A fold, a turn or a split window crossed 600 dp: the rows again.
    on!(ui, app, on_layout_changed, |app, _phone| {
        view::render(&app);
        // The tips name buttons, which are elsewhere now.
        if app.borrow().tips.open {
            crate::tips::show_tips(&app);
        }
    });
    on!(ui, app, on_tips_act, |app, id| { tips_act(&app, &id) });
    on!(ui, app, on_menu_pick, |app, id| {
        match id.as_str() {
            "tips" => tips_act(&app, "tips"),
            "add" => new_task(&app),
            "new-list" => start_list_edit(&app, "+new"),
            "fullscreen" => set_fullscreen(&app, None, Big::Full),
            "search" => search_start(&app),
            "list-menu" => {
                let l = match &app.borrow().at {
                    Where::List(l) => Some(l.clone()),
                    Where::View(_) => None,
                };
                match l {
                    Some(l) => side_menu(&app, &format!("l:{l}"), Some((260.0, 90.0))),
                    None => app.borrow_mut().toast(t("Open a list first (G)"), 0, ""),
                }
            }
            "trash" | "settings" | "help" | "about" => pages::show(&app, &id),
            "quit" => quit(&app),
            _ => {}
        }
    });
}

/// The side bar, quick add and search.
fn wire_side_and_quick(ui: &TodoWindow, app: &Shared) {
    on!(ui, app, on_side_pick, |app, id| { side_pick(&app, &id) });
    on!(ui, app, on_side_menu, |app, id, x, y| {
        side_menu(&app, &id, Some((x, y)));
    });
    on!(ui, app, on_side_edit_done, |app, ok| {
        side_edit_done(&app, ok);
    });
    on!(ui, app, on_quick_edited, |app, text| {
        quick_edited(&app, &text);
    });
    on!(ui, app, on_quick_done, |app, ok| { quick_done(&app, ok) });
    on!(ui, app, on_quick_chip, |app, i, alt| {
        quick_chip(&app, i, alt);
    });
    on!(ui, app, on_quick_key, |app, k| { quick_key(&app, &k) });
    on!(ui, app, on_search_edited, |app, q| {
        search_edited(&app, &q);
    });
}

/// The rows and the board's columns.
fn wire_rows(ui: &TodoWindow, app: &Shared) {
    on!(ui, app, on_list_scrolled, |app, _y| { view::render(&app) });
    on!(ui, app, on_row_pick, |app, id, c, s| {
        board_row(&app, &id);
        // Another row picked: the row being edited keeps what was typed.
        tree_ui::flush_inline(&app);
        pick(&app, &id, c, s);
    });
    on!(ui, app, on_row_edit_live, |app, id, text| {
        app.borrow_mut().edit_live = Some((id.to_string(), text.to_string()));
    });
    on!(ui, app, on_row_act, |app, a0, id| {
        board_row(&app, &id);
        // A row's button ends the edit open now with what was typed
        // (agy 2차 #9); a rename starts its own (it flushes another row).
        if a0 != "rename" {
            tree_ui::flush_inline(&app);
        }
        row_act(&app, &a0, &id);
    });
    on!(ui, app, on_row_edit, |app, id, text, how| {
        tree_ui::edit_done(&app, &id, &text, &how);
    });
    on!(ui, app, on_board_changed, |app| {
        // The window crossed the board's width (§25.6): the same list and
        // filter, alone or as the focused column. Widening shows the list
        // even if its box was off.
        {
            let mut a = app.borrow_mut();
            if a.ui.get_board_fits()
                && let Where::List(l) = a.at.clone()
                && a.hidden.contains(&l)
            {
                a.hidden.retain(|h| *h != l);
                a.save_view();
            }
        }
        tree_ui::cancel_drag(&app);
        tree_ui::flush_inline(&app);
        view::refresh(&app);
        view::board_show_current(&app);
        view::keep_in_view(&app);
    });
    on!(ui, app, on_col_act, |app, a0, id| {
        board_focus(&app, &id);
        if a0 == "add" {
            new_task(&app);
        }
    });
    on!(ui, app, on_col_scrolled, |app, id, y| {
        app.borrow_mut().board.scroll.insert(id.to_string(), y);
    });
    {
        let weak = Rc::downgrade(app);
        ui.on_row_drag(move |id, dx, dy, phase| match weak.upgrade() {
            Some(app) => tree_ui::drag(&app, &id, dx, dy, phase),
            None => false,
        });
    }
    on!(ui, app, on_row_menu, |app, id, x, y| {
        board_row(&app, &id);
        if !is_task_row(&app.borrow(), &id) {
            return;
        }
        tree_ui::flush_inline(&app);
        // A right click on a picked row acts on the whole selection (UI-CHECKLIST §2).
        let picked = app.borrow().sel.contains(id.as_str());
        if !picked {
            set_cursor(&app, &id, false);
        }
        row_menu(&app, Some((x, y)));
    });
}

/// The detail panel, the date picker, the keypad and the pop-ups.
fn wire_detail_and_pickers(ui: &TodoWindow, app: &Shared) {
    on!(ui, app, on_detail_edit, |app, f, _v| {
        detail_edit(&app, &f);
    });
    on!(ui, app, on_detail_act, |app, a0| { detail_act(&app, &a0) });
    on!(ui, app, on_dp_step, |app, n| {
        {
            let mut a = app.borrow_mut();
            let (y, m) = a.dp_month;
            let d = Date { y, m, d: 1 }.add_months(n);
            a.dp_month = (d.y, d.m);
        }
        dp_fill(&app, None);
    });
    on!(ui, app, on_dp_pick, |app, i| {
        let grid = {
            let a = app.borrow();
            glasslet_cal_core::month_grid(a.dp_month.0, a.dp_month.1, a.shared.week_start)
        };
        dp_pick(&app, Some(grid[to_int::<usize>(i.clamp(0, 41))]));
    });
    on!(ui, app, on_dp_act, |app, a0| {
        match a0.as_str() {
            "today" => {
                let d = view::today(&app.borrow());
                dp_pick(&app, Some(d));
            }
            "next-week" => {
                let d = view::today(&app.borrow()).add_days(7);
                dp_pick(&app, Some(d));
            }
            "clear" => dp_pick(&app, None),
            "close" => {
                app.borrow().ui.set_dp_open(false);
                refocus(&app);
            }
            _ => {}
        }
    });
    on!(ui, app, on_tk_key, |app, k| { tk_key(&app, &k) });
    on!(ui, app, on_popup_chose, |app, c| {
        IN_CHOSE.with(|x| x.set(true));
        popup_chose(&app, &c);
        IN_CHOSE.with(|x| x.set(false));
    });
}

/// Settings, the trash, a toast's button and the question.
fn wire_answers(ui: &TodoWindow, app: &Shared) {
    on!(ui, app, on_setting, |app, id| { pages::setting(&app, &id) });
    on!(ui, app, on_trash_act, |app, a0, id| {
        pages::trash_act(&app, &a0, &id);
    });
    on!(ui, app, on_toast_action, |app, id, a0| {
        if a0 == "undo" {
            undo(&app);
        }
        drop_toast(&app, id);
    });
    on!(ui, app, on_confirm_chose, |app, y| {
        confirm_chose(&app, y);
    });
    on!(ui, app, on_key_up, |app| {
        if ASK_ON_UP.with(|x| x.replace(false)) {
            let a = app.borrow();
            if a.confirm.starts_with("detail:") {
                a.ui.set_confirm_id(a.confirm.clone().into());
            }
        }
    });
}

/// Moving and sizing, the glass, full screen and closing.
fn wire_window(ui: &TodoWindow, app: &Shared) {
    on!(ui, app, on_move_by, |app, dx, dy, first| {
        let a = app.borrow();
        a.mover.move_by(a.ui.window(), dx, dy, first);
    });
    on!(ui, app, on_resize_by, |app,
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
    on!(ui, app, on_closed_popups, |app| {
        let _ = app;
    });
    on!(ui, app, on_colour_chosen, |app, i| {
        let mut a = app.borrow_mut();
        let name = glasslet_shell::tint::TINTS
            .get(to_int::<usize>(i.max(0)))
            .copied()
            .unwrap_or("forest");
        a.win.tint = name.into();
        let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
        a.ui.set_tint(view::tint_named(&all, name));
        a.ui.set_tint_pick(i);
        a.win.save(&a.roots.state);
    });
    on!(ui, app, on_alpha_chosen, |app, v| {
        let mut a = app.borrow_mut();
        a.win.alpha = v.clamp(0.5, 1.0);
        a.win.save(&a.roots.state);
    });
    on!(ui, app, on_fullscreen_go, |app| {
        let a = app.borrow();
        if a.ui.get_fullscreen() {
            a.fullscreen.set(a.ui.window(), true);
        }
    });
    ui.window().on_close_requested({
        let weak = Rc::downgrade(app);
        move || {
            if let Some(app) = weak.upgrade() {
                quit(&app);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
}

/// Sticky keys reach Slint (UX §3); pop-ups close when focus goes (§1);
/// a regained focus reads changed files at once (§13.2).
fn wire_events(ui: &TodoWindow, app: &Shared) {
    let weak = Rc::downgrade(app);
    crate::platform::native::on_event(ui.window(), move |_, ev| {
        // The window manager's own full screen (sway `fullscreen toggle`).
        // Qt sends the resize before its window state changes, so look
        // a moment later.
        if matches!(ev, Event::Resized | Event::Moved)
            && let Some(app) = weak.upgrade()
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
        if let Event::Focused(f) = *ev
            && let Some(app) = weak.upgrade()
        {
            app.borrow().ui.global::<TodoWin>().set_active(f);
            if f {
                let w = Rc::downgrade(&app);
                slint::Timer::single_shot(Duration::from_millis(1), move || {
                    if let Some(app) = w.upgrade() {
                        reload_if_changed(&app);
                        sync::on_focus(&app);
                    }
                });
            } else {
                let _ = app.borrow().ui.invoke_close_popups();
            }
        }
        false
    });
}
