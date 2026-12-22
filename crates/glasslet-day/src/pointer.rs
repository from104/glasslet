//! The mouse, the way Google Calendar works (docs/GCAL-PARITY.md B.2): a
//! click on empty time opens the quick-create card, a click on an event its
//! details card, and drags make, move and resize events. The window sends
//! the pointer (window coordinates); `glasslet_day_core::drag` does the
//! maths; this file keeps the state and shows the ghost. Nothing here
//! redraws the grid's blocks while the button is down (a redraw would end
//! the press), the month redraws under one pointer area that stays.

use glasslet_num::{to_f32, to_index, to_int};
use std::time::Duration;

use glasslet_day_core::drag::{self, Grid, Spot};
use glasslet_day_core::event::Moment;
use glasslet_day_core::expand;
use glasslet_day_core::time::{Wall, Zone, from_ms};
use slint::{ComponentHandle, Model, SharedString};

use crate::GridGhost;
use crate::app::{Moving, Shared};
use crate::i18n::{t, tf};
use crate::view;

mod cards;
use cards::{card_clicked, open_event_card, open_quick_card};
pub use cards::{
    card_id, card_press, check_cards, close_cards, ev_act, new_event_sheet,
    open_event_card_centred, qc_act, quick_card_on_cursor,
};

/// Where a press started and what it holds.
pub struct Drag {
    /// "new", "move", "resize", "band-new", "band-move", "task" (grid);
    /// "month-new", "month-move", "month-day", "month-more" (month).
    what: String,
    id: String,
    x0: f32,
    y0: f32,
    ox: f32,
    oy: f32,
    grid: Grid,
    cell: (f32, f32),
    from: Spot,
    to: Spot,
    /// The event's times as shown (local; move, resize).
    times: Option<(Moment, Moment)>,
    /// And as stored (its own zone): the drag's change goes onto these.
    stored: Option<(Moment, Moment)>,
    title: String,
    accent: slint::Color,
    dragging: bool,
    /// `V` was on: a press says "move here", not a card.
    moving_mode: bool,
}

/// Where a press is (window coordinates).
#[derive(Clone, Copy)]
pub struct Press {
    pub at: (f32, f32),
    /// The pressed area's top left.
    pub origin: (f32, f32),
}

/// The quick-create card's event.
pub struct QuickCard {
    start: Moment,
    end: Moment,
    cal: Option<String>,
}

fn occurrence(app: &Shared, id: &str) -> Option<expand::Occurrence> {
    let a = app.borrow();
    let (it, rid) = a.store.resolve(id).ok()?;
    let mut o = if let Some(r) = rid {
        expand::find(&it.event, &r)
    } else {
        let ev = &it.event;
        expand::occurrences(ev, ev.start.ms(&ev.zone) - 1, ev.end.ms(&ev.zone) + 1)
            .into_iter()
            .next()
    }?;
    // Its id names its calendar, like the view's (crate::view::occs).
    o.uid = glasslet_day_core::store::key(&it.cal, &o.uid);
    Some(o)
}

/// An occurrence's times as the grid draws them: timed ones in local time
/// (view.rs), whatever zone the event keeps.
fn shown(o: &expand::Occurrence) -> (Moment, Moment) {
    match (o.start, o.end) {
        (Moment::At(_), Moment::At(_)) => (
            Moment::At(from_ms(o.start_ms, &Zone::Floating)),
            Moment::At(from_ms(o.end_ms, &Zone::Floating)),
        ),
        x => x,
    }
}

/// A shown range moved to `to`, put back on the stored times.
fn to_stored(
    stored: Option<(Moment, Moment)>,
    shown: (Moment, Moment),
    to: (Moment, Moment),
) -> (Moment, Moment) {
    match stored {
        Some((s, e)) => (
            drag::retime(s, shown.0, to.0),
            drag::retime(e, shown.1, to.1),
        ),
        None => to,
    }
}

fn mins(m: Moment) -> i64 {
    match m {
        Moment::At(w) => i64::from(w.h) * 60 + i64::from(w.m),
        Moment::Day(_) => 0,
    }
}

fn span_mins(s: Moment, e: Moment) -> i64 {
    match (s, e) {
        (Moment::At(a), Moment::At(b)) => (b.secs() - a.secs()) / 60,
        (a, b) => (b.date().days() - a.date().days()) * 1440,
    }
}

fn when_text(app: &Shared, s: Moment, e: Moment) -> String {
    let h24 = app.borrow().shared.h24;
    match (s, e) {
        (Moment::Day(a), Moment::Day(b)) => {
            let last = b.add_days(-1).max(a);
            if last == a {
                view::day_text_y(a)
            } else {
                format!("{} – {}", view::day_text(a), view::day_text_y(last))
            }
        }
        (Moment::At(a), Moment::At(b))
            if a.date == b.date || (b.h == 0 && b.m == 0 && b.date == a.date.add_days(1)) =>
        {
            format!(
                "{} · {} – {}",
                view::day_text_y(a.date),
                view::hm(a.h, a.m, h24),
                view::hm(b.h, b.m, h24)
            )
        }
        (Moment::At(a), Moment::At(b)) => format!(
            "{} {} – {} {}",
            view::day_text(a.date),
            view::hm(a.h, a.m, h24),
            view::day_text_y(b.date),
            view::hm(b.h, b.m, h24)
        ),
        _ => view::day_text_y(s.date()),
    }
}

fn hm_range(app: &Shared, a: i64, b: i64) -> String {
    let h24 = app.borrow().shared.h24;
    let f = |m: i64| {
        view::hm(
            to_int::<u8>(m.rem_euclid(1440) / 60),
            (m.rem_euclid(1440) % 60) as u8,
            h24,
        )
    };
    format!("{} – {}", f(a), f(b))
}

fn default_accent(app: &Shared, cal: Option<&str>) -> slint::Color {
    let a = app.borrow();
    let cal = cal
        .map(str::to_string)
        .or_else(|| a.store.default_cal().map(|c| c.id.clone()))
        .unwrap_or_default();
    view::accent(&a.ui, &view::cal_tint(&a, &cal))
}

fn set_ghost(app: &Shared, g: GridGhost) {
    app.borrow().ui.set_ghost(g);
}

/// The ghost eases to its place and fades (Motion.move), then is gone.
fn settle_ghost(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    let mut g = ui.get_ghost();
    if !g.shown {
        return;
    }
    g.settle = true;
    ui.set_ghost(g);
    let w = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(260), move || {
        if let Some(ui) = w.upgrade() {
            let mut g = ui.get_ghost();
            if g.settle {
                g.shown = false;
                g.settle = false;
                ui.set_ghost(g);
            }
        }
    });
}

pub fn is_dragging(app: &Shared) -> bool {
    app.borrow().drag.as_ref().is_some_and(|d| d.dragging)
}

// ---------------------------------------------------------------- grid

pub fn grid_press(app: &Shared, what: &str, id: &str, press: Press, col_w: f32, top: f32) {
    close_cards(app);
    let ((wx, wy), (ox, oy)) = (press.at, press.origin);
    let grid = {
        let a = app.borrow();
        let (_, n) = view::grid_range(&a);
        Grid {
            cols: n,
            col_w,
            hour_h: to_f32(a.settings.hour_h),
            body_top: top,
            scroll: (-a.ui.get_grid_scroll()).max(0.0),
        }
    };
    let from = grid.spot(wx - ox, wy - oy);
    let (times, stored, title, accent) = if matches!(what, "move" | "resize" | "band-move") {
        let o = occurrence(app, id);
        let ui = app.borrow().ui.clone_strong();
        let accent = ui
            .get_grid_blocks()
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.accent)
            .or_else(|| {
                ui.get_grid_bands()
                    .iter()
                    .find(|b| b.id == id)
                    .map(|b| b.accent)
            });
        (
            o.as_ref().map(shown),
            o.as_ref().map(|o| (o.start, o.end)),
            o.map(|o| o.title).unwrap_or_default(),
            accent.unwrap_or_else(|| default_accent(app, None)),
        )
    } else {
        (
            None,
            None,
            t("(No title)").to_string(),
            default_accent(app, None),
        )
    };
    let moving_mode = app.borrow().moving.is_some();
    app.borrow_mut().drag = Some(Drag {
        what: what.into(),
        id: id.into(),
        x0: wx,
        y0: wy,
        ox,
        oy,
        grid,
        cell: (0.0, 0.0),
        from,
        to: from,
        times,
        stored,
        title,
        accent,
        dragging: false,
        moving_mode,
    });
}

pub fn grid_drag(app: &Shared, wx: f32, wy: f32) {
    let start = {
        let mut a = app.borrow_mut();
        // The wheel may scroll the hours while the button is down.
        let scroll = (-a.ui.get_grid_scroll()).max(0.0);
        let Some(d) = a.drag.as_mut() else { return };
        if d.moving_mode || d.what == "task" || d.what.starts_with("month") {
            return;
        }
        if !d.dragging && !drag::is_drag(wx - d.x0, wy - d.y0) {
            return;
        }
        let first = !d.dragging;
        d.dragging = true;
        d.grid.scroll = scroll;
        let to = d.grid.spot_like(d.from, wx - d.ox, wy - d.oy);
        if !first && to == d.to {
            return;
        }
        d.to = to;
        first
    };
    if start {
        let a = app.borrow();
        a.ui.set_dragging(true);
        let d = a.drag.as_ref().expect("drag");
        if matches!(d.what.as_str(), "move" | "resize" | "band-move") {
            a.ui.set_drag_id(d.id.clone().into());
        }
    }
    show_grid_ghost(app);
}

fn show_grid_ghost(app: &Shared) {
    let (from_day, days) = view::grid_range(&app.borrow());
    let g = {
        let a = app.borrow();
        let Some(d) = a.drag.as_ref() else { return };
        let col_of =
            |at: Moment| to_int::<i32>((at.date().days() - from_day.days()).clamp(0, days - 1));
        let base = GridGhost {
            shown: true,
            band: false,
            col: 0,
            span: 1,
            top: 0.0,
            len: 30.0,
            title: d.title.clone().into(),
            time: SharedString::new(),
            accent: d.accent,
            settle: false,
        };
        match d.what.as_str() {
            "new" => {
                let (Spot::Time { col, min: m0 }, Spot::Time { min: m1, .. }) = (d.from, d.to)
                else {
                    return;
                };
                let (lo, hi) = drag::create_range(m0, m1);
                drop(a);
                GridGhost {
                    col: to_int::<i32>(col),
                    top: to_f32(lo),
                    len: to_f32(hi - lo),
                    time: hm_range(app, lo, hi).into(),
                    ..base
                }
            }
            "band-new" => {
                let (lo, hi) = drag::day_range(d.from.col(), d.to.col());
                GridGhost {
                    band: true,
                    col: to_int::<i32>(lo),
                    span: to_int::<i32>(hi - lo + 1),
                    ..base
                }
            }
            "move" | "band-move" => {
                let Some((start, end)) = d.times else {
                    return;
                };
                let (start, end) = drag::moved(start, end, d.from, d.to).unwrap_or((start, end));
                // A bar in the band (all-day, or timed over several days)
                // stays a bar, cut at the band's ends like view.rs draws it.
                let band = d.what == "band-move" || matches!(start, Moment::Day(_));
                if band {
                    let (first, last) = drag::covered_days(start, end);
                    let Some((col, span)) = drag::band_cols(first, last, from_day, days) else {
                        return;
                    };
                    GridGhost {
                        band,
                        col: to_int::<i32>(col),
                        span: to_int::<i32>(span),
                        ..base
                    }
                } else {
                    let top = mins(start);
                    let len = span_mins(start, end).min(1440 - top).max(15);
                    drop(a);
                    let time = hm_range(app, top, top + span_mins(start, end));
                    GridGhost {
                        col: col_of(start),
                        top: to_f32(top),
                        len: to_f32(len),
                        time: time.into(),
                        ..base
                    }
                }
            }
            "resize" => {
                let Some((start, end)) = d.times else {
                    return;
                };
                let end = drag::resized(start, end, d.from, d.to).unwrap_or(end);
                let top = mins(start);
                let total = span_mins(start, end);
                drop(a);
                GridGhost {
                    col: col_of(start),
                    top: to_f32(top),
                    len: to_f32(total.min(1440 - top)),
                    time: hm_range(app, top, top + total).into(),
                    ..base
                }
            }
            _ => return,
        }
    };
    set_ghost(app, g);
}

/// The button is up (`ok` false: the press was taken away).
pub fn grid_release(app: &Shared, wx: f32, wy: f32, ok: bool) {
    let Some(mut d) = app.borrow_mut().drag.take() else {
        return;
    };
    if ok && d.dragging && !d.what.starts_with("month") {
        // Where it is let go (the hours may have scrolled since the last move).
        d.grid.scroll = (-app.borrow().ui.get_grid_scroll()).max(0.0);
        d.to = d.grid.spot_like(d.from, wx - d.ox, wy - d.oy);
    }
    {
        let a = app.borrow();
        a.ui.set_dragging(false);
        a.ui.set_drag_id(SharedString::new());
    }
    if !ok {
        settle_ghost(app);
        view::refresh_all(app);
        return;
    }
    let land = {
        let (from_day, days) = view::grid_range(&app.borrow());
        Landing {
            from_day,
            days,
            at: (wx, wy),
        }
    };
    if d.moving_mode {
        grid_moving_press(app, &d, &land);
    } else if d.dragging {
        grid_dropped(app, &d, &land);
    } else {
        grid_clicked(app, &d, &land);
    }
}

/// Where the button came up on the grid.
struct Landing {
    from_day: glasslet_cal_core::Date,
    days: i64,
    at: (f32, f32),
}

impl Landing {
    fn day(&self, col: i64) -> glasslet_cal_core::Date {
        self.from_day.add_days(col.clamp(0, self.days - 1))
    }

    /// Where a card opens: beside the pointer.
    fn card(&self) -> (f32, f32) {
        (self.at.0 + 12.0, self.at.1 - 24.0)
    }
}

/// `V`, then a press: there (the old way, kept).
fn grid_moving_press(app: &Shared, d: &Drag, land: &Landing) {
    let to = match (d.from, app.borrow().moving.as_ref().map(|m| m.to)) {
        (Spot::Time { col, min }, Some(Moment::At(_))) => Moment::At(Wall::new(
            land.day(col),
            to_int::<u8>(min / 60),
            to_int::<u8>(drag::snap_down(min % 60, 30)),
        )),
        (s, Some(Moment::At(w))) => Moment::At(Wall {
            date: land.day(s.col()),
            ..w
        }),
        (s, _) => Moment::Day(land.day(s.col())),
    };
    if let Some(m) = app.borrow_mut().moving.as_mut() {
        m.to = to;
    }
    crate::moving::finish_move(app, true);
}

/// A click (a shaky one too).
fn grid_clicked(app: &Shared, d: &Drag, land: &Landing) {
    let (cx, cy) = land.card();
    match d.what.as_str() {
        "new" => {
            let Spot::Time { col, min } = d.from else {
                return;
            };
            let slot = drag::snap_down(min, 30);
            let mins = app.borrow().settings.minutes;
            let day = land.day(col);
            {
                let mut a = app.borrow_mut();
                a.slot_min = slot.clamp(0, 23 * 60 + 30);
                a.slot_shown = true;
                a.sel = None;
            }
            crate::navigate::set_cursor(app, day);
            let s = Wall::new(day, to_int::<u8>(slot / 60), to_int::<u8>(slot % 60));
            let e = s.add_secs(mins * 60);
            ghost_for_card(app, col, slot, mins, d);
            open_quick_card(app, Moment::At(s), Moment::At(e), cx, cy);
        }
        "band-new" => {
            let day = land.day(d.from.col());
            app.borrow_mut().sel = None;
            crate::navigate::set_cursor(app, day);
            set_ghost(
                app,
                GridGhost {
                    shown: true,
                    band: true,
                    col: to_int::<i32>(d.from.col()),
                    span: 1,
                    top: 0.0,
                    len: 0.0,
                    title: d.title.clone().into(),
                    time: SharedString::new(),
                    accent: d.accent,
                    settle: false,
                },
            );
            open_quick_card(app, Moment::Day(day), Moment::Day(day.add_days(1)), cx, cy);
        }
        "task" => {
            app.borrow_mut().sel = Some(d.id.clone());
            view::refresh_grid(app);
        }
        _ => {
            open_event_card(app, &d.id, cx, cy);
            card_clicked(app, &d.id, land.at.0, land.at.1);
        }
    }
}

/// A drag let go: a new event's card, or the event's new times.
fn grid_dropped(app: &Shared, d: &Drag, land: &Landing) {
    let (cx, cy) = land.card();
    match d.what.as_str() {
        "new" => {
            let (Spot::Time { col, min: m0 }, Spot::Time { min: m1, .. }) = (d.from, d.to) else {
                settle_ghost(app);
                return;
            };
            let (lo, hi) = drag::create_range(m0, m1);
            let day = land.day(col);
            let s = Wall::new(day, to_int::<u8>(lo / 60), to_int::<u8>(lo % 60));
            let e = Wall::new(day, 0, 0).add_secs(hi * 60);
            open_quick_card(app, Moment::At(s), Moment::At(e), cx, cy);
        }
        "band-new" => {
            let (lo, hi) = drag::day_range(d.from.col(), d.to.col());
            open_quick_card(
                app,
                Moment::Day(land.day(lo)),
                Moment::Day(land.day(hi).add_days(1)),
                cx,
                cy,
            );
        }
        "move" | "band-move" => {
            settle_ghost(app);
            let Some((s, e)) = d.times else { return };
            if let Some((s2, e2)) = drag::moved(s, e, d.from, d.to) {
                app.borrow_mut().slot_shown = false;
                let (s3, e3) = to_stored(d.stored, (s, e), (s2, e2));
                crate::edit::edit_times(
                    app,
                    &d.id,
                    Some(s3),
                    Some(e3),
                    Some(tf("Moved to {}", &[&when_text(app, s2, e2)])),
                );
                crate::navigate::set_cursor(app, s2.date());
            } else {
                view::refresh_all(app);
            }
        }
        "resize" => {
            settle_ghost(app);
            let Some((s, e)) = d.times else { return };
            if let Some(e2) = drag::resized(s, e, d.from, d.to) {
                let (_, e3) = to_stored(d.stored, (s, e), (s, e2));
                crate::edit::edit_times(
                    app,
                    &d.id,
                    None,
                    Some(e3),
                    Some(tf("Now {}", &[&when_text(app, s, e2)])),
                );
            } else {
                view::refresh_all(app);
            }
        }
        _ => settle_ghost(app),
    }
}

fn ghost_for_card(app: &Shared, col: i64, top: i64, len: i64, d: &Drag) {
    let time = hm_range(app, top, top + len);
    set_ghost(
        app,
        GridGhost {
            shown: true,
            band: false,
            col: to_int::<i32>(col),
            span: 1,
            top: to_f32(top),
            len: to_f32(len),
            title: d.title.clone().into(),
            time: time.into(),
            accent: d.accent,
            settle: false,
        },
    );
}

/// `Esc` while dragging: everything goes back.
pub fn cancel(app: &Shared) -> bool {
    let Some(d) = app.borrow_mut().drag.take() else {
        return false;
    };
    {
        let a = app.borrow();
        a.ui.set_dragging(false);
        a.ui.set_drag_id(SharedString::new());
        a.ui.set_month_ghost_a(-1);
        a.ui.set_month_ghost_b(-1);
    }
    if d.what == "month-move" {
        app.borrow_mut().moving = None;
        view::refresh_month(app);
    }
    // The ghost eases back to where the drag began, then fades.
    if let (Some((s, e)), true) = (
        d.times,
        matches!(d.what.as_str(), "move" | "resize" | "band-move"),
    ) {
        let (from_day, n) = view::grid_range(&app.borrow());
        let ui = app.borrow().ui.clone_strong();
        let mut g = ui.get_ghost();
        g.col = to_int::<i32>((s.date().days() - from_day.days()).clamp(0, n - 1));
        g.top = to_f32(mins(s));
        g.len = to_f32(span_mins(s, e).min(1440 - mins(s)));
        ui.set_ghost(g);
    }
    settle_ghost(app);
    true
}

// ---------------------------------------------------------------- month

fn month_index(app: &Shared, d: glasslet_cal_core::Date) -> Option<i64> {
    let a = app.borrow();
    glasslet_cal_core::month_grid(a.month.0, a.month.1, a.shared.week_start)
        .iter()
        .position(|x| *x == d)
        .map(to_int::<i64>)
}

fn chip_room(ch: f32) -> i64 {
    to_int::<i64>(((ch - 42.0) / 16.0).floor()).max(0)
}

pub fn month_press(app: &Shared, press: Press, cell_size: (f32, f32), moving: bool) {
    close_cards(app);
    let ((wx, wy), (ox, oy), (cw, ch)) = (press.at, press.origin, cell_size);
    let (x, y) = (wx - ox, wy - oy);
    let cell = drag::month_cell(x, y, cw, ch);
    let (lx, ly) = (x - to_f32(cell % 7) * cw, y - to_f32(cell / 7) * ch);
    let c = app.borrow().ui.get_cells().row_data(to_index(cell));
    let mut what = "month-new";
    let mut id = String::new();
    if let Some(c) = &c {
        let room = chip_room(ch);
        let shown = to_int::<i64>(c.chips.row_count()).min(room);
        let hidden = i64::from(c.more) + (to_int::<i64>(c.chips.row_count()) - room).max(0);
        if ly < 28.0 && (lx - cw / 2.0).abs() <= 14.0 {
            what = "month-day";
        } else if hidden > 0 && ly > ch - 16.0 && lx > cw - 30.0 {
            what = "month-more";
        } else if ly >= 30.0 {
            let k = to_int::<i64>(((ly - 30.0) / 16.0).floor());
            if k < shown
                && let Some(chip) = c.chips.row_data(to_index(k))
            {
                what = "month-move";
                id = chip.id.to_string();
            }
        }
    }
    let o = (what == "month-move")
        .then(|| occurrence(app, &id))
        .flatten();
    let (times, stored) = (o.as_ref().map(shown), o.as_ref().map(|o| (o.start, o.end)));
    let from = Spot::Band { col: cell };
    app.borrow_mut().drag = Some(Drag {
        what: what.into(),
        id,
        x0: wx,
        y0: wy,
        ox,
        oy,
        grid: Grid {
            cols: 42,
            col_w: cw,
            hour_h: 0.0,
            body_top: 0.0,
            scroll: 0.0,
        },
        cell: (cw, ch),
        from,
        to: from,
        times,
        stored,
        title: String::new(),
        accent: default_accent(app, None),
        dragging: false,
        moving_mode: moving,
    });
}

pub fn month_drag(app: &Shared, wx: f32, wy: f32) {
    let (what, cell, changed, first) = {
        let mut a = app.borrow_mut();
        let Some(d) = a.drag.as_mut() else { return };
        if d.moving_mode || !matches!(d.what.as_str(), "month-new" | "month-move") {
            return;
        }
        if !d.dragging && !drag::is_drag(wx - d.x0, wy - d.y0) {
            return;
        }
        let first = !d.dragging;
        d.dragging = true;
        let cell = drag::month_cell(wx - d.ox, wy - d.oy, d.cell.0, d.cell.1);
        let changed = Spot::Band { col: cell } != d.to;
        d.to = Spot::Band { col: cell };
        (d.what.clone(), cell, changed, first)
    };
    if first {
        app.borrow().ui.set_dragging(true);
    }
    if !(changed || first) {
        return;
    }
    let from = app.borrow().drag.as_ref().map_or(cell, |d| d.from.col());
    if what == "month-new" {
        let (lo, hi) = drag::day_range(from, cell);
        let a = app.borrow();
        a.ui.set_month_ghost_a(to_int::<i32>(lo));
        a.ui.set_month_ghost_b(to_int::<i32>(hi));
        return;
    }
    // A chip: drawn where it goes (the V way, without the band).
    let (id, times, stored) = {
        let a = app.borrow();
        let d = a.drag.as_ref().expect("drag");
        (d.id.clone(), d.times, d.stored)
    };
    let (Some((s, e)), Some((ss, _))) = (times, stored) else {
        return;
    };
    let to = drag::moved_days(s, e, cell - from).map_or(s, |(s2, _)| s2);
    app.borrow_mut().moving = Some(Moving {
        id,
        from: s,
        to,
        stored: ss,
    });
    view::refresh_month(app);
}

pub fn month_release(app: &Shared, wx: f32, wy: f32, ok: bool) {
    let Some(d) = app.borrow_mut().drag.take() else {
        return;
    };
    {
        let a = app.borrow();
        a.ui.set_dragging(false);
        a.ui.set_month_ghost_a(-1);
        a.ui.set_month_ghost_b(-1);
    }
    if d.what == "month-move" && d.dragging {
        app.borrow_mut().moving = None;
    }
    let cell = d.from.col();
    if !ok {
        view::refresh_month(app);
        return;
    }
    if d.moving_mode {
        crate::moving::cell_pressed(app, to_int::<i32>(cell));
        return;
    }
    let grid = {
        let a = app.borrow();
        glasslet_cal_core::month_grid(a.month.0, a.month.1, a.shared.week_start)
    };
    let day = |i: i64| grid[to_int::<usize>(i.clamp(0, 41))];
    let (cx, cy) = (wx + 12.0, wy - 24.0);
    if !d.dragging {
        match d.what.as_str() {
            "month-day" => {
                app.borrow_mut().cursor = day(cell);
                crate::navigate::set_view(app, "day");
            }
            "month-more" => crate::moving::cell_pressed(app, to_int::<i32>(cell)),
            "month-move" => {
                open_event_card(app, &d.id, cx, cy);
                card_clicked(app, &d.id, wx, wy);
            }
            _ => {
                app.borrow_mut().sel = None;
                crate::navigate::set_cursor(app, day(cell));
                // A day of the next or last month turns the page: find it again.
                let at = to_int::<i32>(month_index(app, day(cell)).unwrap_or(-1));
                app.borrow().ui.set_month_ghost_a(at);
                app.borrow().ui.set_month_ghost_b(at);
                open_quick_card(
                    app,
                    Moment::Day(day(cell)),
                    Moment::Day(day(cell).add_days(1)),
                    cx,
                    cy,
                );
            }
        }
        return;
    }
    let to = d.to.col();
    match d.what.as_str() {
        "month-new" => {
            let (lo, hi) = drag::day_range(cell, to);
            app.borrow().ui.set_month_ghost_a(to_int::<i32>(lo));
            app.borrow().ui.set_month_ghost_b(to_int::<i32>(hi));
            open_quick_card(
                app,
                Moment::Day(day(lo)),
                Moment::Day(day(hi).add_days(1)),
                cx,
                cy,
            );
        }
        "month-move" => {
            let Some((s, e)) = d.times else { return };
            match drag::moved_days(s, e, to - cell) {
                Some((s2, e2)) => {
                    let (s3, e3) = to_stored(d.stored, (s, e), (s2, e2));
                    crate::edit::edit_times(
                        app,
                        &d.id,
                        Some(s3),
                        Some(e3),
                        Some(tf("Moved to {}", &[&view::day_text(s2.date())])),
                    );
                    crate::navigate::set_cursor(app, s2.date());
                }
                None => view::refresh_month(app),
            }
        }
        _ => {}
    }
}
