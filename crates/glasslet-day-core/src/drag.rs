//! Mouse drags on the time grid, the all-day band and the month (Google
//! Calendar's, docs/GCAL-PARITY.md B.2). Pure maths: the window sends where
//! the pointer is (px), this says which day and minute, the snapped range a
//! new event takes, and where a moved or resized event lands. The keys (`V`,
//! `[` `]`, `Alt+arrows`) stay the way without a drag.

use crate::event::Moment;
use crate::time::Wall;
use glasslet_cal_core::Date;
use glasslet_num::to_int;

/// A press that moves less than this (px, either way) is a click: a shaking
/// hand or foot is not a drag (Memo `b4ae6dd`).
pub const THRESHOLD: f32 = 6.0;
/// Drags snap to 15 minutes (Google); the keys keep 30 (decision D3).
pub const SNAP: i64 = 15;
const DAY: i64 = 1440;

/// Two clicks this close (ms) and near (px, as Slint's own count) are a
/// double click.
pub const DOUBLE_MS: u128 = 500;

/// The second click of a double click? (The details card opened by the
/// first one is over the event by then, so the window counts it here.)
#[must_use]
pub fn is_double(ms: u128, dx: f32, dy: f32) -> bool {
    ms < DOUBLE_MS && dx * dx + dy * dy < 100.0
}

/// Past the hand-tremor threshold?
#[must_use]
pub fn is_drag(dx: f32, dy: f32) -> bool {
    dx.abs() > THRESHOLD || dy.abs() > THRESHOLD
}

/// The time grid as laid out: `x` counts from the first day's left edge,
/// `y` from the grid's top (day heads, then the all-day band, then hours).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub cols: i64,
    pub col_w: f32,
    pub hour_h: f32,
    /// Where the hours start (heads + band), px.
    pub body_top: f32,
    /// How far the hours are scrolled (px, 0 or more).
    pub scroll: f32,
}

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// The all-day band (or the day heads above it) of a column.
    Band { col: i64 },
    /// A column's minute (not snapped, 0..1440).
    Time { col: i64, min: i64 },
}

impl Spot {
    #[must_use]
    pub fn col(&self) -> i64 {
        match *self {
            Spot::Band { col } | Spot::Time { col, .. } => col,
        }
    }
}

impl Grid {
    #[must_use]
    pub fn col(&self, x: f32) -> i64 {
        if self.col_w <= 0.0 {
            return 0;
        }
        to_int::<i64>((x / self.col_w).floor()).clamp(0, (self.cols - 1).max(0))
    }

    #[must_use]
    pub fn spot(&self, x: f32, y: f32) -> Spot {
        let col = self.col(x);
        if y < self.body_top || self.hour_h <= 0.0 {
            return Spot::Band { col };
        }
        Spot::Time {
            col,
            min: self.minute(y),
        }
    }

    /// The minute at `y` (0..1440; above the hours: the first one there).
    fn minute(&self, y: f32) -> i64 {
        if self.hour_h <= 0.0 {
            return 0;
        }
        to_int::<i64>(((y - self.body_top + self.scroll) / self.hour_h * 60.0).floor())
            .clamp(0, DAY - 1)
    }

    /// Where a drag that began at `from` is now: one that began in the
    /// hours stays in them (above them is their top, so a new range or a
    /// length is never lost, and a timed event never jumps back), one that
    /// began in the band stays in it. The band ↔ hours change is the next
    /// step (GCAL-PARITY B.2 M8).
    #[must_use]
    pub fn spot_like(&self, from: Spot, x: f32, y: f32) -> Spot {
        let col = self.col(x);
        match from {
            Spot::Band { .. } => Spot::Band { col },
            Spot::Time { .. } => Spot::Time {
                col,
                min: self.minute(y),
            },
        }
    }
}

/// The days a band bar covers, as shown (local walls; an end at midnight
/// does not cover that day; all-day ends are exclusive).
#[must_use]
pub fn covered_days(start: Moment, end: Moment) -> (Date, Date) {
    match (start, end) {
        (Moment::Day(a), Moment::Day(b)) => (a, b.add_days(-1).max(a)),
        (s, Moment::At(e)) => {
            let a = s.date();
            let last = if e.h == 0 && e.m == 0 && e.s == 0 {
                e.date.add_days(-1)
            } else {
                e.date
            };
            (a, last.max(a))
        }
        (s, e) => (s.date(), e.date().max(s.date())),
    }
}

/// A bar from `first` to `last` in a band of `n` days from `from`: its
/// column and span, cut at the band's ends; None when it is not in it.
#[must_use]
pub fn band_cols(first: Date, last: Date, from: Date, n: i64) -> Option<(i64, i64)> {
    let c0 = (first.days() - from.days()).max(0);
    let c1 = (last.days() - from.days()).min(n - 1);
    (c0 <= c1).then_some((c0, c1 - c0 + 1))
}

/// A stored time moved the way its shown time moved (`shown` → `to`):
/// the grid shows events in local time, the event keeps its own zone, so
/// the drag's change (days, or seconds) is applied, never the local wall.
#[must_use]
pub fn retime(stored: Moment, shown: Moment, to: Moment) -> Moment {
    match (stored, shown, to) {
        (Moment::At(w), Moment::At(a), Moment::At(b)) => {
            Moment::At(w.add_secs(b.secs() - a.secs()))
        }
        (m, a, b) => {
            let days = b.date().days() - a.date().days();
            match m {
                Moment::Day(d) => Moment::Day(d.add_days(days)),
                Moment::At(w) => Moment::At(w.add_secs(days * DAY * 60)),
            }
        }
    }
}

/// Down to the step (`snap_down(37, 15)` = 30).
#[must_use]
pub fn snap_down(min: i64, step: i64) -> i64 {
    min.div_euclid(step) * step
}

/// To the nearest step (`snap_near(38, 15)` = 45).
#[must_use]
pub fn snap_near(min: i64, step: i64) -> i64 {
    (min + step / 2).div_euclid(step) * step
}

/// A drag on empty hours from `a` to `b` (minutes of the press's column):
/// the new event's start and end, snapped (at least one step; up or down).
#[must_use]
pub fn create_range(a: i64, b: i64) -> (i64, i64) {
    let lo = snap_down(a.min(b).clamp(0, DAY - 1), SNAP);
    let hi = (snap_down(a.max(b).clamp(0, DAY - 1), SNAP) + SNAP).min(DAY);
    (lo, hi.max(lo + SNAP))
}

/// A drag across days (the band or the month): the first and last index,
/// whichever way it went.
#[must_use]
pub fn day_range(a: i64, b: i64) -> (i64, i64) {
    (a.min(b), a.max(b))
}

/// The month's cell (0..42) at `x`, `y` from the first cell's corner.
#[must_use]
pub fn month_cell(x: f32, y: f32, cell_w: f32, cell_h: f32) -> i64 {
    if cell_w <= 0.0 || cell_h <= 0.0 {
        return 0;
    }
    let c = to_int::<i64>((x / cell_w).floor()).clamp(0, 6);
    let r = to_int::<i64>((y / cell_h).floor()).clamp(0, 5);
    r * 7 + c
}

fn mins_of(w: Wall) -> i64 {
    i64::from(w.h) * 60 + i64::from(w.m)
}

fn shift(m: Moment, days: i64, mins: i64) -> Moment {
    match m {
        Moment::Day(d) => Moment::Day(d.add_days(days)),
        Moment::At(w) => Moment::At(w.add_secs((days * DAY + mins) * 60)),
    }
}

/// Where an event dragged from `from` to `to` lands: the new start and end.
/// A timed event moves by whole days and by the pointer's minutes, its
/// start snapped to 15 and kept on its day; an all-day one by whole days (a timed event dragged
/// into the band keeps its time; the band ↔ hours change is the next step).
/// The length stays. `None`: it did not move.
#[must_use]
pub fn moved(start: Moment, end: Moment, from: Spot, to: Spot) -> Option<(Moment, Moment)> {
    let days = to.col() - from.col();
    let (start2, end2) = match (start, from, to) {
        (Moment::At(s), Spot::Time { min: m0, .. }, Spot::Time { min: m1, .. }) => {
            let at = mins_of(s);
            // The start stays on its day (Google stops at the column's ends).
            let mins = snap_near(at + (m1 - m0), SNAP).clamp(0, DAY - SNAP) - at;
            (shift(start, days, mins), shift(end, days, mins))
        }
        _ => (shift(start, days, 0), shift(end, days, 0)),
    };
    (start2 != start).then_some((start2, end2))
}

/// The month's drag of an event: whole days (the cells' difference).
#[must_use]
pub fn moved_days(start: Moment, end: Moment, days: i64) -> Option<(Moment, Moment)> {
    (days != 0).then(|| (shift(start, days, 0), shift(end, days, 0)))
}

/// The bottom edge of a timed event dragged by the pointer's minutes: the
/// new end, snapped to 15 and at least 15 minutes after the start. All-day
/// ones keep their end (their length is `[` `]` or the band's drag).
#[must_use]
pub fn resized(start: Moment, end: Moment, from: Spot, to: Spot) -> Option<Moment> {
    let (Moment::At(s), Moment::At(e)) = (start, end) else {
        return None;
    };
    let (Spot::Time { col: c0, min: m0 }, Spot::Time { col: c1, min: m1 }) = (from, to) else {
        return None;
    };
    let raw = (c1 - c0) * DAY + (m1 - m0);
    let at = mins_of(e);
    let mins = snap_near(at + raw, SNAP) - at;
    let n = e.add_secs(mins * 60);
    let n = if n.secs() - s.secs() < SNAP * 60 {
        s.add_secs(SNAP * 60)
    } else {
        n
    };
    (n != e).then_some(Moment::At(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::m;

    /// 7 days of 100 px, hours of 48 px from 80 px down.
    const G: Grid = Grid {
        cols: 7,
        col_w: 100.0,
        hour_h: 48.0,
        body_top: 80.0,
        scroll: 0.0,
    };
    fn time(col: i64, min: i64) -> Spot {
        Spot::Time { col, min }
    }
    fn band(col: i64) -> Spot {
        Spot::Band { col }
    }
    /// A moment in December 2026.
    fn at(s: &str) -> Moment {
        m(&format!("2026-12-{s}"))
    }

    /// A trembling hand's press is a click; so is a double click's second.
    #[test]
    fn shaky_press_is_a_click() {
        assert!(!is_drag(4.0, -4.0) && is_drag(-7.0, 0.0));
        assert!(is_double(200, 3.0, -4.0) && !is_double(600, 0.0, 0.0));
    }

    #[test]
    fn a_drag_stays_where_it_began() {
        assert_eq!(G.spot(250.0, 80.0 + 48.0 * 10.0 + 12.0), time(2, 615));
        // From the hours up into the band: their top, not the band (agy #2).
        assert_eq!(G.spot_like(time(1, 480), 150.0, 10.0), time(1, 0));
        // From the band down into the hours: still the band.
        assert_eq!(G.spot_like(band(0), 350.0, 500.0), band(3));
    }

    /// The event keeps its zone: stored 01:00 in New York, shown 15:00 here.
    #[test]
    fn retime_moves_the_stored_time_by_the_shown_change() {
        let new = retime(at("10T01:00"), at("10T15:00"), at("10T13:00"));
        assert_eq!(new, at("09T23:00"));
    }

    #[test]
    fn moves_snap_the_start_and_keep_the_length() {
        let ten = "10T10:00 10T11:00";
        for (event, from, to, want) in [
            // 37 minutes down is 30 (the nearest 15), a day right.
            (ten, time(2, 620), time(3, 657), "11T10:30 11T11:30"),
            // Up to the column's top: 00:00, not the day before.
            (ten, time(2, 620), time(2, 0), "10T00:00 10T01:00"),
            // Into the band, and all-day: whole days.
            (ten, time(0, 540), band(2), "12T10:00 12T11:00"),
            ("10 12", band(1), band(4), "13 15"),
        ] {
            let both = |s: &str| s.split_once(' ').map(|(a, b)| (at(a), at(b)));
            let (start, end) = both(event).unwrap();
            assert_eq!(moved(start, end, from, to), both(want));
        }
        // Grabbed on its second day: an hour later, not to that day's 01:00.
        let r = moved(at("10T22:00"), at("11T02:00"), time(1, 60), time(1, 120));
        assert_eq!(r, Some((at("10T23:00"), at("11T03:00"))));
    }

    #[test]
    fn resize_bottom_edge() {
        for (to, end) in [
            // Up past the start: 15 minutes long. Next column: past midnight.
            (time(0, 300), Some("10T10:15")),
            (time(1, 60), Some("11T01:00")),
            (time(0, 662), None),
        ] {
            let r = resized(at("10T10:00"), at("10T11:00"), time(0, 660), to);
            assert_eq!(r, end.map(at), "{to:?}");
        }
    }

    #[test]
    fn whole_days_in_the_month_and_the_band() {
        let (start, end) = (at("10"), at("12"));
        assert_eq!(moved_days(start, end, -3), Some((at("07"), at("09"))));
        assert_eq!(moved_days(start, end, 0), None);
        // An end at midnight is not on the next day.
        let days = covered_days(at("10T22:00"), at("11T00:00"));
        assert_eq!(days, (at("10").date(), at("10").date()));
        // In a week from the 13th: cut at either side, or not there.
        let cols = |a: &str, b: &str| band_cols(at(a).date(), at(b).date(), at("13").date(), 7);
        assert_eq!(cols("11", "15"), Some((0, 3)));
        assert_eq!(cols("17", "21"), Some((4, 3)));
        assert_eq!(cols("01", "02"), None);
    }
}
