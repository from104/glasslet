//! The date picker and the time keypad.

use std::time::Duration;

use glasslet_cal_core::Date;
use glasslet_num::to_int;
use slint::{ComponentHandle, SharedString};

use crate::act::{due_of, set_due, set_remind, set_time};
use crate::app::Shared;
use crate::i18n::t;
use crate::quick_add::quick_due_set;
use crate::view::model;
use crate::{DateCell, i18n, view};

pub fn dp_open(app: &Shared, for_: &str, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    let d = {
        let mut a = app.borrow_mut();
        let d = ids
            .first()
            .and_then(|i| due_of(&a, i))
            .map_or_else(|| view::today(&a), |x| x.date);
        a.dp_for = for_.into();
        a.targets = ids;
        a.dp_month = (d.y, d.m);
        a.ui.set_dp_can_clear(true);
        a.ui.set_popup_open(false);
        a.ui.set_menu_open(false);
        d
    };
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
    let today = view::today(&a);
    let picked = if a.dp_for == "quick" {
        a.quick_due
    } else {
        a.targets
            .first()
            .and_then(|i| due_of(&a, i))
            .map(|d| d.date)
    };
    let cells: Vec<DateCell> = grid
        .iter()
        .map(|d| DateCell {
            day: i32::from(d.d),
            dim: d.m != m,
            today: *d == today,
            picked: Some(*d) == picked,
            kind: if d.weekday() == 6 || a.holidays.is_holiday(*d) {
                2
            } else {
                i32::from(d.weekday() == 5)
            },
            lunar: SharedString::new(),
            spoken: view::date_text(*d, today, "ymd").into(),
        })
        .collect();
    a.ui.set_dp_cells(model(cells));
    let title = if i18n::lang() == "ko" {
        format!("{y}년 {m}월")
    } else {
        format!("{m}/{y}")
    };
    a.ui.set_dp_title(title.into());
    if let Some(c) = cursor_on
        && let Some(i) = grid.iter().position(|x| *x == c)
    {
        a.ui.set_dp_cursor(to_int::<i32>(i));
    }
}

pub fn dp_pick(app: &Shared, d: Option<Date>) {
    if app.borrow().dp_for == "quick" {
        app.borrow().ui.set_dp_open(false);
        quick_due_set(app, d);
        return;
    }
    let ids = {
        let a = app.borrow();
        a.ui.set_dp_open(false);
        a.targets.clone()
    };
    set_due(app, &ids, d);
    refocus(app);
}

pub fn refocus(app: &Shared) {
    app.borrow().ui.invoke_focus_keys();
}

pub fn tk_open(app: &Shared, for_: &str, ids: Vec<String>, title: &str) {
    let mut a = app.borrow_mut();
    a.tk_for = for_.into();
    a.targets = ids;
    a.tk_digits.clear();
    a.ui.set_popup_open(false);
    a.ui.set_tk_title(title.into());
    a.ui.set_tk_text("--:--".into());
    a.ui.set_tk_open(true);
}

pub fn tk_key(app: &Shared, k: &str) {
    match k {
        "cancel" => {
            app.borrow().ui.set_tk_open(false);
            refocus(app);
            return;
        }
        "back" => {
            app.borrow_mut().tk_digits.pop();
        }
        "ok" => {
            let digits = app.borrow().tk_digits.clone();
            let hm = match digits.len() {
                0 => None,
                1 | 2 => Some((digits.parse::<u8>().unwrap_or(0), 0)),
                3 => Some((
                    digits[..1].parse::<u8>().unwrap_or(0),
                    digits[1..].parse::<u8>().unwrap_or(0),
                )),
                _ => Some((
                    digits[..2].parse::<u8>().unwrap_or(0),
                    digits[2..4].parse::<u8>().unwrap_or(0),
                )),
            };
            if hm.is_some_and(|(h, m)| h > 23 || m > 59) {
                app.borrow_mut().toast(t("Not a time"), 1, "");
                return;
            }
            let (for_, ids) = {
                let a = app.borrow();
                a.ui.set_tk_open(false);
                (a.tk_for.clone(), a.targets.clone())
            };
            match for_.as_str() {
                "time" => {
                    for id in &ids {
                        set_time(app, id, hm);
                    }
                }
                "remind" => {
                    if let Some((h, m)) = hm {
                        set_remind(app, &ids, &format!("0d@{h:02}:{m:02}"));
                    }
                }
                _ => {}
            }
            refocus(app);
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
