//! `V`: an event on its way to a new day or time.

use glasslet_day_core::event::Moment;
use glasslet_day_core::time::{Wall, Zone};
use glasslet_num::to_int;
use slint::ComponentHandle;

use crate::app::{Moving, Shared};
use crate::edit::{move_to, occurrence_ms, occurrence_start, shift};
use crate::i18n::tf;
use crate::navigate::{set_cursor, set_month};
use crate::platform;
use crate::view;

pub fn start_move(app: &Shared, id: &str) {
    let Some(stored) = occurrence_start(app, id) else {
        return;
    };
    // Shown in local time, as the grid draws it (agy #3).
    let from = match stored {
        Moment::At(_) => occurrence_ms(app, id).map_or(stored, |ms| {
            Moment::At(glasslet_day_core::time::from_ms(ms, &Zone::Floating))
        }),
        m @ Moment::Day(_) => m,
    };
    {
        let mut a = app.borrow_mut();
        a.moving = Some(Moving {
            id: id.to_string(),
            from,
            to: from,
            stored,
        });
        a.sel = Some(id.to_string());
        a.ui.set_day_open(false);
        a.ui.set_moving(true);
    }
    moving_text(app);
    view::refresh_all(app);
}

fn moving_text(app: &Shared) {
    let a = app.borrow();
    if let Some(m) = &a.moving {
        let when = match m.to {
            Moment::Day(d) => view::day_text_y(d),
            Moment::At(w) => format!(
                "{} {}",
                view::day_text_y(w.date),
                view::hm(w.h, w.m, a.shared.h24)
            ),
        };
        let text = if platform::MOBILE {
            tf("Tap where it goes · Back: cancel · {}", &[&when])
        } else {
            tf(
                "Moving to {} · arrows move · Enter: here · Esc: back",
                &[&when],
            )
        };
        a.ui.set_moving_text(text.into());
    }
}

pub fn move_step(app: &Shared, days: i64, mins: i64) {
    {
        let mut a = app.borrow_mut();
        let Some(m) = a.moving.as_mut() else { return };
        m.to = shift(m.to, days, mins);
        let d = m.to.date();
        a.cursor = d;
    }
    let d = app.borrow().cursor;
    let month = app.borrow().month;
    if view::is_grid(&app.borrow().settings.view) {
        moving_text(app);
        set_cursor(app, d);
        return;
    }
    if (d.y, d.m) != month {
        set_month(app, d.y, d.m, if days > 0 { 1 } else { -1 });
    }
    moving_text(app);
    view::refresh_month(app);
}

pub fn finish_move(app: &Shared, keep: bool) {
    let m = {
        let mut a = app.borrow_mut();
        a.ui.set_moving(false);
        a.moving.take()
    };
    if let Some(m) = m {
        if keep && m.to != m.from {
            move_to(
                app,
                &m.id,
                glasslet_day_core::drag::retime(m.stored, m.from, m.to),
            );
        } else {
            let d = m.from.date();
            set_cursor(app, d);
        }
    }
    view::refresh_all(app);
}

/// A month cell pressed: its day's list (the same cell again closes), or
/// with `V` the moving event goes there.
pub fn cell_pressed(app: &Shared, i: i32) {
    let grid = {
        let a = app.borrow();
        glasslet_cal_core::month_grid(a.month.0, a.month.1, a.shared.week_start)
    };
    let d = grid[to_int::<usize>(i.clamp(0, 41))];
    if app.borrow().moving.is_some() {
        // V then a press: there.
        let to = {
            let a = app.borrow();
            a.moving.as_ref().map(|m| match m.to {
                Moment::Day(_) => Moment::Day(d),
                Moment::At(w) => Moment::At(Wall { date: d, ..w }),
            })
        };
        if let Some(to) = to
            && let Some(m) = app.borrow_mut().moving.as_mut()
        {
            m.to = to;
        }
        finish_move(app, true);
        return;
    }
    let (same, open) = {
        let a = app.borrow();
        (a.cursor == d, a.ui.get_day_open())
    };
    app.borrow_mut().sel = None;
    set_cursor(app, d);
    // The same cell again closes; another opens its list (§3.2).
    let ui = app.borrow().ui.clone_strong();
    ui.set_day_open(!(same && open));
    if ui.get_day_open() {
        view::refresh_day(app);
    }
}
