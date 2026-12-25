//! Moving about: the month, the picked day, the views.

use glasslet_cal_core::Date;
use glasslet_day_core::time::{Zone, from_ms};
use glasslet_num::to_f32;
use slint::SharedString;

use crate::app::{Shared, now_ms};
use crate::pointer;
use crate::view;
use crate::view::today;

pub fn set_month(app: &Shared, y: i32, m: u8, dir: i32) {
    {
        let mut a = app.borrow_mut();
        if a.month == (y, m) {
            return;
        }
        a.month = (y, m);
        a.slide_seq += 1;
        a.ui.set_slide(dir);
        a.ui.set_slide_seq(a.slide_seq);
        a.ui.set_day_open(false);
    }
    view::refresh_all(app);
}

/// Moves the picked day; the month follows.
pub fn set_cursor(app: &Shared, d: Date) {
    let (old, month) = {
        let a = app.borrow();
        (a.cursor, a.month)
    };
    app.borrow_mut().cursor = d;
    let grid = view::grid_on(&app.borrow());
    if grid {
        // The grid follows the picked day (a slide toward it when the range moves).
        let (from0, n) = view::grid_range(&app.borrow());
        let mut a = app.borrow_mut();
        if a.settings.view == "4day" {
            let f = a.grid_from.unwrap_or(d);
            if d < f || d >= f.add_days(view::span()) {
                a.grid_from = Some(if d < f {
                    d.add_days(1 - view::span())
                } else {
                    d
                });
            }
        }
        a.month = (d.y, d.m);
        drop(a);
        let (from1, _) = view::grid_range(&app.borrow());
        if from1 != from0 {
            let mut a = app.borrow_mut();
            a.slide_seq += 1;
            a.ui.set_slide(if from1 > from0 { 1 } else { -1 });
            a.ui.set_slide_seq(a.slide_seq);
        }
        let _ = n;
        view::refresh_header(app);
        view::refresh_grid(app);
        view::refresh_mini(app);
        return;
    }
    if (d.y, d.m) == month {
        view::refresh_month(app);
        if app.borrow().ui.get_day_open() {
            view::refresh_day(app);
        }
    } else {
        let dir = if d > old { 1 } else { -1 };
        set_month(app, d.y, d.m, dir);
    }
    // The side bar's small month follows the picked day (agy).
    view::refresh_mini(app);
}

pub fn step_period(app: &Shared, n: i32) {
    pointer::close_cards(app);
    let (view, cursor) = {
        let a = app.borrow();
        (a.settings.view.clone(), a.cursor)
    };
    if view::grid_on(&app.borrow()) {
        let step = match view.as_str() {
            "week" => 7,
            "4day" => view::span(),
            _ => 1,
        };
        {
            let mut a = app.borrow_mut();
            if view == "4day" {
                let f = a.grid_from.unwrap_or(cursor);
                a.grid_from = Some(f.add_days(view::span() * i64::from(n)));
            }
        }
        set_cursor(app, cursor.add_days(step * i64::from(n)));
        return;
    }
    if view == "month" && !app.borrow().compact {
        let d = Date { d: 1, ..cursor }.add_months(n);
        let d = Date::new(
            d.y,
            d.m,
            cursor.d.min(glasslet_cal_core::days_in_month(d.y, d.m)),
        )
        .unwrap_or(d);
        set_cursor(app, d);
    } else {
        let d = cursor.add_days(7 * i64::from(n));
        {
            let mut a = app.borrow_mut();
            a.cursor = d;
            a.list_from = d;
            a.list_to = d.add_days(60);
        }
        view::refresh_all(app);
        app.borrow().ui.set_list_scroll(0.0);
    }
}

pub fn go_today(app: &Shared) {
    pointer::close_cards(app);
    let d = today();
    {
        let mut a = app.borrow_mut();
        a.list_from = d;
        a.list_to = d.add_days(60);
        if a.settings.view == "4day" {
            a.grid_from = Some(d);
        }
    }
    set_cursor(app, d);
    view::refresh_all(app);
    app.borrow().ui.set_list_scroll(0.0);
}

/// A view the user picked.
pub fn set_view(app: &Shared, v: &str) {
    app.borrow_mut().settings.view_picked = true;
    show_view(app, v);
}

/// Another view, by the app itself (the search, a fold).
pub fn show_view(app: &Shared, v: &str) {
    pointer::close_cards(app);
    {
        let mut a = app.borrow_mut();
        a.settings.view = v.into();
        a.ui.set_day_open(false);
        a.ui.set_page(SharedString::new());
        if v == "list" {
            let c = a.cursor;
            a.list_from = c.min(today());
            a.list_to = a.list_from.add_days(60);
        }
        if v == "4day" {
            a.grid_from = Some(a.cursor);
        }
        a.save_settings();
    }
    view::refresh_all(app);
    app.borrow().ui.set_list_scroll(0.0);
    if view::is_grid(v) {
        // Open at the working hours (or an hour before now on today).
        let start = {
            let a = app.borrow();
            let now = from_ms(now_ms(), &Zone::Floating);
            if a.cursor == now.date {
                (i64::from(now.h) - 1).max(0)
            } else {
                7
            }
        };
        let hh = to_f32(app.borrow().settings.hour_h);
        app.borrow()
            .ui
            .set_grid_scroll(-(to_f32(start) * hh - 10.0).max(0.0));
    }
}
