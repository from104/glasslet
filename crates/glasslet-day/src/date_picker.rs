//! The date picker and the time keypad.

use std::time::Duration;

use glasslet_cal_core::Date;
use glasslet_day_core::event::Moment;
use glasslet_day_core::time::Wall;
use glasslet_num::to_int;
use slint::ComponentHandle;

use crate::app::Shared;
use crate::i18n::t;
use crate::navigate::set_cursor;
use crate::sheet;
use crate::view;
use crate::view::model;

pub fn dp_open(app: &Shared, for_: &str, d: Date) {
    {
        let mut a = app.borrow_mut();
        a.dp_for = for_.into();
        a.dp_month = (d.y, d.m);
        a.ui.set_dp_can_clear(false);
    }
    dp_fill(app, Some(d));
    app.borrow().ui.set_dp_open(true);
    let w = app.borrow().ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(20), move || {
        if let Some(ui) = w.upgrade() {
            ui.invoke_focus_dp();
        }
    });
}

pub fn dp_fill(app: &Shared, cursor_on: Option<Date>) {
    let a = app.borrow();
    let (y, m) = a.dp_month;
    let grid = glasslet_cal_core::month_grid(y, m, a.shared.week_start);
    let picked = match a.dp_for.as_str() {
        "start" => Some(sheet::start_moment_of(&a.draft)),
        "end" => Some(sheet::end_day_of(&a.draft)),
        _ => Some(a.cursor),
    };
    let cells = view::date_cells(&a, y, m, picked, a.settings.lunar > 0);
    a.ui.set_dp_cells(model(cells));
    a.ui.set_dp_title(view::month_title(y, m).into());
    if let Some(c) = cursor_on
        && let Some(i) = grid.iter().position(|x| *x == c)
    {
        a.ui.set_dp_cursor(to_int::<i32>(i));
    }
}

pub fn dp_pick(app: &Shared, d: Date) {
    let for_ = app.borrow().dp_for.clone();
    app.borrow().ui.set_dp_open(false);
    match for_.as_str() {
        "goto" => {
            set_cursor(app, d);
            let mut a = app.borrow_mut();
            a.list_from = d;
            a.list_to = d.add_days(60);
            drop(a);
            view::refresh_all(app);
            app.borrow().ui.invoke_focus_keys();
        }
        "start" => {
            let m = match sheet::start_moment(app) {
                Moment::Day(_) => Moment::Day(d),
                Moment::At(w) => Moment::At(Wall { date: d, ..w }),
            };
            sheet::set_time(app, "start", m);
        }
        "end" => {
            let m = match sheet::end_moment(app) {
                Moment::Day(_) => Moment::Day(d),
                Moment::At(w) => Moment::At(Wall { date: d, ..w }),
            };
            sheet::set_time(app, "end", m);
        }
        _ => {}
    }
}

pub fn tk_open(app: &Shared, for_: &str, title: &str) {
    let mut a = app.borrow_mut();
    a.tk_for = for_.into();
    a.tk_digits.clear();
    a.ui.set_tk_title(title.into());
    a.ui.set_tk_text("--:--".into());
    a.ui.set_tk_open(true);
}

pub fn tk_key(app: &Shared, k: &str) {
    match k {
        "cancel" => {
            app.borrow().ui.set_tk_open(false);
            app.borrow().ui.invoke_focus_sheet();
        }
        "back" => {
            app.borrow_mut().tk_digits.pop();
        }
        "ok" => {
            let digits = app.borrow().tk_digits.clone();
            let (h, m) = match digits.len() {
                1 | 2 => (digits.parse::<u8>().unwrap_or(0), 0),
                3 => (
                    digits[..1].parse::<u8>().unwrap_or(0),
                    digits[1..].parse::<u8>().unwrap_or(0),
                ),
                4 => (
                    digits[..2].parse::<u8>().unwrap_or(0),
                    digits[2..].parse::<u8>().unwrap_or(0),
                ),
                _ => return,
            };
            if h > 23 || m > 59 {
                app.borrow_mut().toast(t("Not a time"), 1, "");
                return;
            }
            let for_ = app.borrow().tk_for.clone();
            app.borrow().ui.set_tk_open(false);
            let base = if for_ == "start" {
                sheet::start_moment(app)
            } else {
                sheet::end_moment(app)
            };
            let date = match base {
                Moment::At(w) => w.date,
                Moment::Day(d) => d,
            };
            sheet::set_time(app, &for_, Moment::At(Wall::new(date, h, m)));
            app.borrow().ui.invoke_focus_sheet();
            return;
        }
        d if d.chars().all(|c| c.is_ascii_digit()) => {
            let mut a = app.borrow_mut();
            for c in d.chars() {
                if a.tk_digits.len() < 4 {
                    a.tk_digits.push(c);
                }
            }
        }
        _ => {}
    }
    let a = app.borrow();
    let dg = &a.tk_digits;
    let shown = match dg.len() {
        0 => "--:--".to_string(),
        1 | 2 => format!("{dg}:--"),
        3 => format!("{}:{}", &dg[..1], &dg[1..]),
        _ => format!("{}:{}", &dg[..2], &dg[2..]),
    };
    a.ui.set_tk_text(shown.into());
}
