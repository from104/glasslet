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

use crate::i18n::{t, tf};
use crate::view::{self, model};
use crate::{GridGhost, Moving, PickChip, Shared};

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

#[allow(clippy::too_many_arguments)]
pub fn grid_press(
    app: &Shared,
    what: &str,
    id: &str,
    wx: f32,
    wy: f32,
    ox: f32,
    oy: f32,
    cw: f32,
    top: f32,
) {
    close_cards(app);
    let grid = {
        let a = app.borrow();
        let (_, n) = view::grid_range(&a);
        Grid {
            cols: n,
            col_w: cw,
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
    let (from_day, n) = view::grid_range(&app.borrow());
    let g = {
        let a = app.borrow();
        let Some(d) = a.drag.as_ref() else { return };
        let col_of = |m: Moment| to_int::<i32>((m.date().days() - from_day.days()).clamp(0, n - 1));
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
                let Some((s, e)) = d.times else { return };
                let (s2, e2) = drag::moved(s, e, d.from, d.to).unwrap_or((s, e));
                // A bar in the band (all-day, or timed over several days)
                // stays a bar, cut at the band's ends like view.rs draws it.
                let band = d.what == "band-move" || matches!(s2, Moment::Day(_));
                if band {
                    let (first, last) = drag::covered_days(s2, e2);
                    let Some((col, span)) = drag::band_cols(first, last, from_day, n) else {
                        return;
                    };
                    GridGhost {
                        band,
                        col: to_int::<i32>(col),
                        span: to_int::<i32>(span),
                        ..base
                    }
                } else {
                    let top = mins(s2);
                    let len = span_mins(s2, e2).min(1440 - top).max(15);
                    drop(a);
                    let time = hm_range(app, top, top + span_mins(s2, e2));
                    GridGhost {
                        col: col_of(s2),
                        top: to_f32(top),
                        len: to_f32(len),
                        time: time.into(),
                        ..base
                    }
                }
            }
            "resize" => {
                let Some((s, e)) = d.times else { return };
                let e2 = drag::resized(s, e, d.from, d.to).unwrap_or(e);
                let top = mins(s);
                let total = span_mins(s, e2);
                drop(a);
                GridGhost {
                    col: col_of(s),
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
    let (from_day, n) = view::grid_range(&app.borrow());
    let day_of = |col: i64| from_day.add_days(col.clamp(0, n - 1));
    let (cx, cy) = (wx + 12.0, wy - 24.0);
    if d.moving_mode {
        // V, then a press: there (the old way, kept).
        let to = match (d.from, app.borrow().moving.as_ref().map(|m| m.to)) {
            (Spot::Time { col, min }, Some(Moment::At(_))) => Moment::At(Wall::new(
                day_of(col),
                to_int::<u8>(min / 60),
                to_int::<u8>(drag::snap_down(min % 60, 30)),
            )),
            (s, Some(Moment::At(w))) => Moment::At(Wall {
                date: day_of(s.col()),
                ..w
            }),
            (s, _) => Moment::Day(day_of(s.col())),
        };
        if let Some(m) = app.borrow_mut().moving.as_mut() {
            m.to = to;
        }
        crate::finish_move(app, true);
        return;
    }
    if !d.dragging {
        // A click (a shaky one too).
        match d.what.as_str() {
            "new" => {
                let Spot::Time { col, min } = d.from else {
                    return;
                };
                let slot = drag::snap_down(min, 30);
                let mins = app.borrow().settings.minutes;
                let day = day_of(col);
                {
                    let mut a = app.borrow_mut();
                    a.slot_min = slot.clamp(0, 23 * 60 + 30);
                    a.slot_shown = true;
                    a.sel = None;
                }
                crate::set_cursor(app, day);
                let s = Wall::new(day, to_int::<u8>(slot / 60), to_int::<u8>(slot % 60));
                let e = s.add_secs(mins * 60);
                ghost_for_card(app, col, slot, mins, &d);
                open_quick_card(app, Moment::At(s), Moment::At(e), cx, cy);
            }
            "band-new" => {
                let day = day_of(d.from.col());
                app.borrow_mut().sel = None;
                crate::set_cursor(app, day);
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
                card_clicked(app, &d.id, wx, wy);
            }
        }
        return;
    }
    match d.what.as_str() {
        "new" => {
            let (Spot::Time { col, min: m0 }, Spot::Time { min: m1, .. }) = (d.from, d.to) else {
                settle_ghost(app);
                return;
            };
            let (lo, hi) = drag::create_range(m0, m1);
            let day = day_of(col);
            let s = Wall::new(day, to_int::<u8>(lo / 60), to_int::<u8>(lo % 60));
            let e = Wall::new(day, 0, 0).add_secs(hi * 60);
            open_quick_card(app, Moment::At(s), Moment::At(e), cx, cy);
        }
        "band-new" => {
            let (lo, hi) = drag::day_range(d.from.col(), d.to.col());
            open_quick_card(
                app,
                Moment::Day(day_of(lo)),
                Moment::Day(day_of(hi).add_days(1)),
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
                crate::edit_times(
                    app,
                    &d.id,
                    Some(s3),
                    Some(e3),
                    Some(tf("Moved to {}", &[&when_text(app, s2, e2)])),
                );
                crate::set_cursor(app, s2.date());
            } else {
                view::refresh_all(app);
            }
        }
        "resize" => {
            settle_ghost(app);
            let Some((s, e)) = d.times else { return };
            if let Some(e2) = drag::resized(s, e, d.from, d.to) {
                let (_, e3) = to_stored(d.stored, (s, e), (s, e2));
                crate::edit_times(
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
        .map(|i| to_int::<i64>(i))
}

fn chip_room(ch: f32) -> i64 {
    to_int::<i64>(((ch - 42.0) / 16.0).floor()).max(0)
}

#[allow(clippy::too_many_arguments)]
pub fn month_press(
    app: &Shared,
    wx: f32,
    wy: f32,
    ox: f32,
    oy: f32,
    cw: f32,
    ch: f32,
    moving: bool,
) {
    close_cards(app);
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
        crate::cell_pressed(app, to_int::<i32>(cell));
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
                crate::set_view(app, "day");
            }
            "month-more" => crate::cell_pressed(app, to_int::<i32>(cell)),
            "month-move" => {
                open_event_card(app, &d.id, cx, cy);
                card_clicked(app, &d.id, wx, wy);
            }
            _ => {
                app.borrow_mut().sel = None;
                crate::set_cursor(app, day(cell));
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
                    crate::edit_times(
                        app,
                        &d.id,
                        Some(s3),
                        Some(e3),
                        Some(tf("Moved to {}", &[&view::day_text(s2.date())])),
                    );
                    crate::set_cursor(app, s2.date());
                }
                None => view::refresh_month(app),
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- cards

fn qc_chips(app: &Shared) -> Vec<PickChip> {
    let a = app.borrow();
    let cal =
        a.qc.as_ref()
            .and_then(|q| q.cal.clone())
            .or_else(|| a.store.default_cal().map(|c| c.id.clone()))
            .unwrap_or_default();
    a.store
        .cals
        .iter()
        .filter(|c| !a.settings.hidden.contains(&c.id))
        .map(|c| PickChip {
            id: c.id.clone().into(),
            label: c.name.clone().into(),
            on: c.id == cal,
            accent: view::accent(&a.ui, &view::cal_tint(&a, &c.id)),
        })
        .collect()
}

/// The quick-create card (M1, M2, `C`) for this time, by the pointer.
pub fn open_quick_card(app: &Shared, start: Moment, end: Moment, x: f32, y: f32) {
    close_event_card(app);
    let when = when_text(app, start, end);
    app.borrow_mut().qc = Some(QuickCard {
        start,
        end,
        cal: None,
    });
    let chips = qc_chips(app);
    let ui = app.borrow().ui.clone_strong();
    ui.set_day_open(false);
    ui.set_qc_when(when.into());
    ui.set_qc_title(SharedString::new());
    ui.set_qc_cals(model(chips));
    ui.set_qc_x(x);
    ui.set_qc_y(y);
    ui.set_qc_open(true);
    // At once (the card is visible from its first frame): a title typed
    // right after `C` all goes in, none to the calendar (agy #4).
    ui.invoke_focus_qc();
}

/// `C`: the card at the picked day and slot (all-day without a slot).
/// The phone's + (and a tap on empty hours): the full editor at once, at
/// the picked slot, else the next whole hour of the picked day (Google
/// Calendar's new event).
pub fn new_event_sheet(app: &Shared) {
    let (day, slot, grid, minutes) = {
        let a = app.borrow();
        (
            a.cursor,
            a.slot_shown.then_some(a.slot_min),
            view::is_grid(&a.settings.view),
            a.settings.minutes,
        )
    };
    let m = match (grid, slot) {
        (true, Some(m)) => m,
        _ if day == view::today() => (i64::from(crate::civil_now().h) + 1).min(23) * 60,
        _ => 9 * 60,
    };
    let s = Wall::new(day, to_int::<u8>(m / 60), to_int::<u8>(m % 60));
    crate::sheet::open_new(
        app,
        Moment::At(s),
        Some(Moment::At(s.add_secs(minutes * 60))),
        "",
        None,
    );
}

pub fn quick_card_on_cursor(app: &Shared) {
    let (day, slot, grid, minutes, size) = {
        let a = app.borrow();
        let grid = view::grid_on(&a);
        let size =
            a.ui.window()
                .size()
                .to_logical(a.ui.window().scale_factor());
        (
            a.cursor,
            a.slot_shown.then_some(a.slot_min),
            grid,
            a.settings.minutes,
            (size.width, size.height),
        )
    };
    let (x, y) = (size.0 / 2.0 - 160.0, size.1 / 3.0);
    match (grid, slot) {
        (true, Some(m)) => {
            let s = Wall::new(day, to_int::<u8>(m / 60), to_int::<u8>(m % 60));
            let (from_day, _) = view::grid_range(&app.borrow());
            let col = day.days() - from_day.days();
            let accent = default_accent(app, None);
            set_ghost(
                app,
                GridGhost {
                    shown: true,
                    band: false,
                    col: to_int::<i32>(col),
                    span: 1,
                    top: to_f32(m),
                    len: to_f32(minutes),
                    title: t("(No title)").into(),
                    time: hm_range(app, m, m + minutes).into(),
                    accent,
                    settle: false,
                },
            );
            open_quick_card(
                app,
                Moment::At(s),
                Moment::At(s.add_secs(minutes * 60)),
                x,
                y,
            );
        }
        _ => open_quick_card(app, Moment::Day(day), Moment::Day(day.add_days(1)), x, y),
    }
}

fn close_quick_card(app: &Shared) {
    let had = app.borrow_mut().qc.take().is_some();
    let ui = app.borrow().ui.clone_strong();
    ui.set_qc_open(false);
    ui.set_month_ghost_a(-1);
    ui.set_month_ghost_b(-1);
    if had {
        settle_ghost(app);
    }
}

fn close_event_card(app: &Shared) {
    app.borrow_mut().ev_card = None;
    app.borrow().ui.set_ev_open(false);
}

/// The click that opens an event's details card, kept for a double click.
fn card_clicked(app: &Shared, id: &str, wx: f32, wy: f32) {
    app.borrow_mut().card_click = Some((id.to_string(), std::time::Instant::now(), wx, wy));
}

/// A press on the cards' backdrop (window coordinates). A double click on
/// an event (M4): the first click opened its details card, whose backdrop
/// takes the second, and Slint starts counting again on a new item, so it
/// is counted here: the card goes and the event's sheet opens. True then.
pub fn card_press(app: &Shared, wx: f32, wy: f32) -> bool {
    let Some((id, at, x0, y0)) = app.borrow_mut().card_click.take() else {
        return false;
    };
    if !drag::is_double(at.elapsed().as_millis(), wx - x0, wy - y0)
        || app.borrow().ev_card.as_deref() != Some(id.as_str())
    {
        return false;
    }
    close_event_card(app);
    crate::sheet::open_id(app, &id)
}

/// The cards show only over the calendar itself, for an event that is
/// still there: not over a page or the sheet, not while `V` moves, and not
/// after their event went (deleted, undone, changed outside). Checked on
/// every redraw, so no path that changes these can leave one behind.
pub fn check_cards(app: &Shared) {
    let (blocked, gone) = {
        let a = app.borrow();
        let blocked = a.draft.open || a.moving.is_some() || !a.ui.get_page().is_empty();
        (
            blocked,
            a.ev_card
                .as_ref()
                .is_some_and(|id| a.store.resolve(id).is_err()),
        )
    };
    if blocked {
        close_cards(app);
    } else if gone {
        close_event_card(app);
    }
}

/// Both cards away (another press, a new period or view, the sheet).
pub fn close_cards(app: &Shared) {
    if app.borrow().qc.is_some() || app.borrow().ui.get_qc_open() {
        close_quick_card(app);
    }
    if app.borrow().ui.get_ev_open() {
        close_event_card(app);
    }
}

pub fn qc_act(app: &Shared, act: &str) {
    let Some((start, end, cal)) = app
        .borrow()
        .qc
        .as_ref()
        .map(|q| (q.start, q.end, q.cal.clone()))
    else {
        app.borrow().ui.set_qc_open(false);
        return;
    };
    let title = app.borrow().ui.get_qc_title().to_string();
    match act {
        "save" => match crate::sheet::create_from(app, start, end, &title, cal) {
            Ok(uid) => {
                close_quick_card(app);
                let note = tf("Saved: {}", &[&when_text_plain(&app.borrow(), start)]);
                {
                    let mut a = app.borrow_mut();
                    a.sel = Some(crate::key_of(&a, &uid));
                    a.toast(&note, 0, "undo");
                }
                view::refresh_all(app);
                app.borrow().ui.invoke_focus_keys();
            }
            // Not written: the card stays with what was typed, and says why.
            Err(e) => app.borrow_mut().toast(&crate::werr(&e), 1, ""),
        },
        "more" => {
            close_quick_card(app);
            crate::sheet::open_new(app, start, Some(end), &title, cal);
        }
        "close" => {
            close_quick_card(app);
            app.borrow().ui.invoke_focus_keys();
        }
        c if c.starts_with("cal:") => {
            if let Some(q) = app.borrow_mut().qc.as_mut() {
                q.cal = Some(c[4..].to_string());
            }
            let chips = qc_chips(app);
            app.borrow().ui.set_qc_cals(model(chips));
        }
        _ => {}
    }
}

fn when_text_plain(a: &crate::App, s: Moment) -> String {
    match s {
        Moment::Day(d) => view::day_text(d),
        Moment::At(w) => format!(
            "{} {}",
            view::day_text(w.date),
            view::hm(w.h, w.m, a.shared.h24)
        ),
    }
}

/// An event's details card (M3) by the pointer.
pub fn open_event_card(app: &Shared, id: &str, x: f32, y: f32) {
    if id.starts_with("todo:") {
        return;
    }
    close_quick_card(app);
    let Some(o) = occurrence(app, id) else { return };
    let (cal_name, accent, people, locked, note) = {
        let a = app.borrow();
        let Ok((it, _)) = a.store.resolve(id) else {
            return;
        };
        let name = a
            .store
            .cal(&it.cal)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        // A file of several events (an exported calendar) is not written.
        (
            name,
            view::accent(&a.ui, &view::cal_tint(&a, &it.cal)),
            it.event.attendees(),
            it.shared_file,
            it.event.note.clone(),
        )
    };
    let (s, e) = shown(&o);
    let when = when_text(app, s, e);
    {
        let mut a = app.borrow_mut();
        a.sel = Some(id.to_string());
        a.ev_card = Some(id.to_string());
    }
    view::refresh_grid(app);
    view::refresh_month(app);
    let ui = app.borrow().ui.clone_strong();
    ui.set_day_open(false);
    ui.set_ev_title(o.title.into());
    ui.set_ev_when(when.into());
    ui.set_ev_cal(cal_name.into());
    ui.set_ev_accent(accent);
    ui.set_ev_place(o.location.into());
    ui.set_ev_people(people.join(", ").into());
    ui.set_ev_repeat(o.recurring);
    ui.set_ev_locked(locked);
    ui.set_ev_note(note.into());
    ui.set_ev_x(x);
    ui.set_ev_y(y);
    ui.set_ev_open(true);
    ui.invoke_focus_keys();
}

/// `C` on an empty day opens the card; `E` on an open card the sheet.
pub fn card_id(app: &Shared) -> Option<String> {
    app.borrow().ev_card.clone()
}

pub fn ev_act(app: &Shared, act: &str, x: f32, y: f32) {
    let Some(id) = app.borrow().ev_card.clone() else {
        app.borrow().ui.set_ev_open(false);
        return;
    };
    match act {
        "edit" => {
            close_event_card(app);
            crate::sheet::open_id(app, &id);
        }
        "delete" => {
            close_event_card(app);
            crate::delete(app, &id, None);
        }
        "menu" => crate::event_menu(app, &id, Some((x, y + 4.0))),
        // The phone's details page: a copy on the same day (as the menu's).
        "duplicate" => {
            close_event_card(app);
            app.borrow_mut().sel = Some(id);
            if crate::copy(app) {
                crate::paste(app);
            }
        }
        _ => {
            close_event_card(app);
            app.borrow().ui.invoke_focus_keys();
        }
    }
}

/// For the CLI and `day ui`: the card of an event by id (centred).
pub fn open_event_card_centred(app: &Shared, id: &str) -> bool {
    let size = {
        let a = app.borrow();
        a.ui.window()
            .size()
            .to_logical(a.ui.window().scale_factor())
    };
    let Some(o) = occurrence(app, id) else {
        return false;
    };
    crate::set_cursor(app, shown(&o).0.date());
    // The occurrence's own id: its trash asks "only this one or all" (agy #22).
    open_event_card(app, &o.id(), size.width / 2.0 - 160.0, size.height / 3.0);
    true
}
