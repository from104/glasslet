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

    fn d(n: u8) -> Date {
        Date::new(2026, 12, n).unwrap()
    }
    fn at(n: u8, h: u8, m: u8) -> Moment {
        Moment::At(Wall::new(d(n), h, m))
    }
    const G: Grid = Grid {
        cols: 7,
        col_w: 100.0,
        hour_h: 48.0,
        body_top: 80.0,
        scroll: 0.0,
    };

    #[test]
    fn shaky_press_is_a_click() {
        assert!(!is_drag(4.0, -4.0), "a 4 px wobble is a click");
        assert!(!is_drag(6.0, 0.0));
        assert!(is_drag(0.0, 10.0), "10 px is a drag");
        assert!(is_drag(-7.0, 0.0));
    }

    #[test]
    fn double_click() {
        assert!(is_double(200, 3.0, -4.0));
        assert!(!is_double(600, 0.0, 0.0), "too slow");
        assert!(!is_double(100, 12.0, 0.0), "too far");
    }

    #[test]
    fn spot_under_the_pointer() {
        assert_eq!(G.spot(150.0, 20.0), Spot::Band { col: 1 });
        assert_eq!(
            G.spot(250.0, 80.0 + 48.0 * 10.0 + 12.0),
            Spot::Time { col: 2, min: 615 }
        );
        // Scrolled 7 hours down.
        let g = Grid {
            scroll: 48.0 * 7.0,
            ..G
        };
        assert_eq!(g.spot(0.0, 80.0), Spot::Time { col: 0, min: 420 });
        // Past the edges: clamped.
        assert_eq!(
            G.spot(-30.0, 80.0 + 48.0 * 30.0),
            Spot::Time { col: 0, min: 1439 }
        );
        assert_eq!(G.spot(9999.0, 80.0), Spot::Time { col: 6, min: 0 });
    }

    #[test]
    fn snaps() {
        assert_eq!(snap_down(37, 15), 30);
        assert_eq!(snap_near(37, 15), 30);
        assert_eq!(snap_near(38, 15), 45);
        assert_eq!(snap_near(-8, 15), -15);
        assert_eq!(snap_down(-1, 15), -15);
    }

    #[test]
    fn create_range_both_ways_and_clamped() {
        assert_eq!(
            create_range(607, 680),
            (600, 690),
            "10:07 → 11:20 makes 10:00–11:30"
        );
        assert_eq!(create_range(680, 607), (600, 690), "upward too");
        assert_eq!(create_range(600, 600), (600, 615), "at least 15 minutes");
        assert_eq!(create_range(1430, 1500), (1425, 1440), "ends at midnight");
        assert_eq!(create_range(-20, 10), (0, 15), "starts at 0");
        // The slot under the pointer is in (agy #12 checked): the first
        // pixel row of 11:00 is the 11:00–11:15 slot, like the next row.
        assert_eq!(create_range(600, 660), (600, 675));
    }

    #[test]
    fn a_drag_stays_where_it_began() {
        // From the hours up into the band: their top, not the band (agy #2).
        let from = Spot::Time { col: 1, min: 480 };
        assert_eq!(
            G.spot_like(from, 150.0, 10.0),
            Spot::Time { col: 1, min: 0 }
        );
        let g = Grid {
            scroll: 48.0 * 7.0,
            ..G
        };
        assert_eq!(
            g.spot_like(from, 150.0, 10.0),
            Spot::Time {
                col: 1,
                min: 7 * 60 - 88
            }
        );
        assert_eq!(
            G.spot_like(from, 250.0, 80.0 + 48.0 * 10.0),
            Spot::Time { col: 2, min: 600 }
        );
        // From the band down into the hours: still the band.
        assert_eq!(
            G.spot_like(Spot::Band { col: 0 }, 350.0, 500.0),
            Spot::Band { col: 3 }
        );
        // So a create still has a range and a resize still a length.
        let to = G.spot_like(from, 150.0, 10.0);
        let Spot::Time { min, .. } = to else { panic!() };
        assert_eq!(create_range(480, min), (0, 495));
        assert_eq!(
            resized(at(10, 8, 0), at(10, 9, 0), from, to),
            Some(at(10, 8, 15))
        );
        assert_eq!(
            moved(at(10, 8, 0), at(10, 9, 0), from, to),
            Some((at(10, 0, 0), at(10, 1, 0)))
        );
    }

    #[test]
    fn band_bars_are_cut_at_the_band() {
        assert_eq!(
            covered_days(Moment::Day(d(10)), Moment::Day(d(15))),
            (d(10), d(14))
        );
        assert_eq!(covered_days(at(10, 22, 0), at(11, 2, 0)), (d(10), d(11)));
        assert_eq!(
            covered_days(at(10, 22, 0), at(11, 0, 0)),
            (d(10), d(10)),
            "midnight is not the next day"
        );
        // A week from the 13th: a 5-day bar from the 11th starts at 0, 3 long.
        assert_eq!(band_cols(d(11), d(15), d(13), 7), Some((0, 3)));
        // One past Saturday is cut at the last column.
        assert_eq!(band_cols(d(17), d(21), d(13), 7), Some((4, 3)));
        assert_eq!(band_cols(d(1), d(2), d(13), 7), None);
    }

    #[test]
    fn retime_moves_the_stored_time_by_the_shown_change() {
        // Stored 01:00 in New York, shown 15:00 here; dragged to 13:00 here.
        let stored = at(10, 1, 0);
        assert_eq!(retime(stored, at(10, 15, 0), at(10, 13, 0)), at(9, 23, 0));
        assert_eq!(retime(stored, at(10, 15, 0), at(11, 15, 30)), at(11, 1, 30));
        // All-day: days.
        assert_eq!(
            retime(Moment::Day(d(10)), Moment::Day(d(10)), Moment::Day(d(12))),
            Moment::Day(d(12))
        );
        // A timed one in the band: days, time kept.
        assert_eq!(retime(stored, at(10, 15, 0), at(12, 15, 0)), at(12, 1, 0));
    }

    #[test]
    fn day_ranges_and_month_cells() {
        assert_eq!(day_range(5, 2), (2, 5));
        assert_eq!(month_cell(250.0, 130.0, 100.0, 60.0), 2 * 7 + 2);
        assert_eq!(
            month_cell(-5.0, 9999.0, 100.0, 60.0),
            35,
            "clamped to the last row"
        );
        assert_eq!(month_cell(800.0, 0.0, 100.0, 60.0), 6);
    }

    #[test]
    fn move_timed_snaps_start_and_keeps_length() {
        let (s, e) = (at(10, 10, 0), at(10, 11, 0));
        // 37 minutes down → 10:30 (nearest 15), a day right.
        let r = moved(
            s,
            e,
            Spot::Time { col: 2, min: 620 },
            Spot::Time { col: 3, min: 657 },
        );
        assert_eq!(r, Some((at(11, 10, 30), at(11, 11, 30))));
        // Up to the column's top: 00:00, not the day before.
        let r = moved(
            s,
            e,
            Spot::Time { col: 2, min: 620 },
            Spot::Time { col: 2, min: 0 },
        );
        assert_eq!(r, Some((at(10, 0, 0), at(10, 1, 0))));
        // An odd start snaps to the grid.
        let r = moved(
            at(10, 10, 7),
            at(10, 10, 52),
            Spot::Time { col: 0, min: 610 },
            Spot::Time { col: 0, min: 640 },
        );
        assert_eq!(r, Some((at(10, 10, 30), at(10, 11, 15))));
        // A few minutes: no change.
        assert_eq!(
            moved(
                s,
                e,
                Spot::Time { col: 2, min: 620 },
                Spot::Time { col: 2, min: 625 }
            ),
            None
        );
    }

    #[test]
    fn move_from_a_continuation_uses_the_pointer_delta() {
        // 22:00 → 02:00 next day, grabbed on its second day at 01:00.
        let (s, e) = (at(10, 22, 0), at(11, 2, 0));
        let r = moved(
            s,
            e,
            Spot::Time { col: 1, min: 60 },
            Spot::Time { col: 1, min: 120 },
        );
        assert_eq!(
            r,
            Some((at(10, 23, 0), at(11, 3, 0))),
            "an hour later, not moved to the grabbed day's 01:00"
        );
    }

    #[test]
    fn move_all_day_and_band() {
        let (s, e) = (Moment::Day(d(10)), Moment::Day(d(12)));
        assert_eq!(
            moved(s, e, Spot::Band { col: 1 }, Spot::Band { col: 4 }),
            Some((Moment::Day(d(13)), Moment::Day(d(15))))
        );
        assert_eq!(
            moved(s, e, Spot::Band { col: 4 }, Spot::Band { col: 4 }),
            None
        );
        // A timed one dragged into the band: days only, time kept.
        assert_eq!(
            moved(
                at(10, 9, 0),
                at(10, 10, 0),
                Spot::Time { col: 0, min: 540 },
                Spot::Band { col: 2 }
            ),
            Some((at(12, 9, 0), at(12, 10, 0)))
        );
        assert_eq!(
            moved_days(s, e, -3),
            Some((Moment::Day(d(7)), Moment::Day(d(9))))
        );
        assert_eq!(moved_days(s, e, 0), None);
    }

    #[test]
    fn resize_bottom_edge() {
        let (s, e) = (at(10, 10, 0), at(10, 11, 0));
        assert_eq!(
            resized(
                s,
                e,
                Spot::Time { col: 0, min: 660 },
                Spot::Time { col: 0, min: 708 }
            ),
            Some(at(10, 11, 45))
        );
        // Up past the start: 15 minutes long.
        assert_eq!(
            resized(
                s,
                e,
                Spot::Time { col: 0, min: 660 },
                Spot::Time { col: 0, min: 300 }
            ),
            Some(at(10, 10, 15))
        );
        // Into the next column: past midnight.
        assert_eq!(
            resized(
                s,
                e,
                Spot::Time { col: 0, min: 660 },
                Spot::Time { col: 1, min: 60 }
            ),
            Some(at(11, 1, 0))
        );
        // All-day: not by the edge.
        assert_eq!(
            resized(
                Moment::Day(d(1)),
                Moment::Day(d(2)),
                Spot::Band { col: 0 },
                Spot::Band { col: 1 }
            ),
            None
        );
        assert_eq!(
            resized(
                s,
                e,
                Spot::Time { col: 0, min: 660 },
                Spot::Time { col: 0, min: 662 }
            ),
            None
        );
    }
}
