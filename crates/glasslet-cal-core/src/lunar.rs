//! The Korean lunar calendar (KASI basis), lunar years 1900–2050.
//!
//! Korea and China share the lunisolar method but compute it for different
//! meridians, so some new moons, and some leap months, fall on different
//! dates (for example 2017: Korea has a leap 5th month, China a leap 6th).
//! This module follows the Korean (KASI) data only; see `lunar_table.rs`
//! for the source and its license.
//!
//! Supported range: solar 1900-01-31 (lunar 1900-01-01) to solar 2050-12-31
//! (lunar 2050-11-18), where the source data ends.

use crate::Date;
use crate::lunar_table::{DATA, FIRST_YEAR, TABLE};
use glasslet_num::{to_index, to_int};

/// A date in the Korean lunar calendar. `leap` marks the leap month
/// (윤달) that follows the normal month of the same number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LunarDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub leap: bool,
}

/// First supported lunar year.
pub const MIN_YEAR: i32 = 1900;
/// Last supported lunar year (only up to its 11th month, day 18).
pub const MAX_YEAR: i32 = 2050;
/// First supported solar date (lunar 1900-01-01).
pub const FIRST_DATE: Date = Date {
    y: 1900,
    m: 1,
    d: 31,
};
/// Last supported solar date (lunar 2050-11-18).
pub const LAST_DATE: Date = Date {
    y: 2050,
    m: 12,
    d: 31,
};

fn entry(year: i32) -> Option<u32> {
    (MIN_YEAR..=MAX_YEAR)
        .contains(&year)
        .then(|| TABLE[to_index(year - FIRST_YEAR)])
}

fn new_year_days(year: i32, e: u32) -> i64 {
    Date {
        y: year,
        m: 1,
        d: 1,
    }
    .days()
        + i64::from((e >> 17) & 0x3f)
}

fn leap_of(e: u32) -> u8 {
    ((e >> 13) & 0xf) as u8
}

fn month_count(e: u32) -> usize {
    if leap_of(e) == 0 { 12 } else { 13 }
}

fn len_at(e: u32, i: usize) -> u8 {
    29 + ((e >> i) & 1) as u8
}

/// Index (0-based, calendar order) of a month within its year.
fn index_of(e: u32, month: u8, leap: bool) -> Option<usize> {
    if !(1..=12).contains(&month) {
        return None;
    }
    let lm = leap_of(e);
    if leap && lm != month {
        return None;
    }
    let i = usize::from(month) - 1;
    Some(if lm != 0 && (month > lm || leap) {
        i + 1
    } else {
        i
    })
}

/// The `(month, leap)` at a calendar-order index.
fn month_at(e: u32, i: usize) -> (u8, bool) {
    let lm = usize::from(leap_of(e));
    if lm == 0 || i < lm {
        (to_int::<u8>(i) + 1, false)
    } else if i == lm {
        (to_int::<u8>(lm), true)
    } else {
        (to_int::<u8>(i), false)
    }
}

/// The leap month of a lunar year, if it has one (`None` also outside the range).
pub fn leap_month(year: i32) -> Option<u8> {
    entry(year).map(leap_of).filter(|&m| m != 0)
}

/// Length (29 or 30) of a lunar month; `None` if the month does not exist
/// (no such leap month) or the year is out of range.
#[must_use]
pub fn month_days(year: i32, month: u8, leap: bool) -> Option<u8> {
    let e = entry(year)?;
    index_of(e, month, leap).map(|i| len_at(e, i))
}

/// The months of a lunar year in calendar order: `(month, leap, days)`.
#[must_use]
pub fn months(year: i32) -> Vec<(u8, bool, u8)> {
    entry(year)
        .map(|e| {
            (0..month_count(e))
                .map(|i| {
                    let (m, l) = month_at(e, i);
                    (m, l, len_at(e, i))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The solar date of lunar new year (1st month, 1st day) of `year`.
#[must_use]
pub fn new_year(year: i32) -> Option<Date> {
    entry(year).map(|e| Date::from_days(new_year_days(year, e)))
}

/// Converts a solar date; `None` outside [`FIRST_DATE`]..=[`LAST_DATE`].
#[must_use]
pub fn to_lunar(d: Date) -> Option<LunarDate> {
    if d < FIRST_DATE || d > LAST_DATE {
        return None;
    }
    let days = d.days();
    let mut year = d.y;
    let mut e = entry(year)?;
    if days < new_year_days(year, e) {
        year -= 1;
        e = entry(year)?;
    }
    let mut k = days - new_year_days(year, e);
    for i in 0..month_count(e) {
        let len = i64::from(len_at(e, i));
        if k < len {
            let (month, leap) = month_at(e, i);
            return Some(LunarDate {
                year,
                month,
                day: to_int::<u8>(k) + 1,
                leap,
            });
        }
        k -= len;
    }
    None
}

/// Converts a lunar date; `None` if that month or day does not exist (no
/// such leap month, day 30 of a 29-day month) or it is outside the range.
#[must_use]
pub fn to_solar(l: LunarDate) -> Option<Date> {
    let e = entry(l.year)?;
    let i = index_of(e, l.month, l.leap)?;
    if l.day == 0 || l.day > len_at(e, i) {
        return None;
    }
    let before: i64 = (0..i).map(|j| i64::from(len_at(e, j))).sum();
    let d = Date::from_days(new_year_days(l.year, e) + before + i64::from(l.day) - 1);
    (d <= LAST_DATE).then_some(d)
}

/// Number of leap months in the years before each table year (and after the last).
static LEAPS_BEFORE: [u8; 152] = {
    let mut out = [0u8; 152];
    let mut i = 0;
    while i < 151 {
        out[i + 1] = out[i] + (((DATA[i] >> 13) & 0xf) != 0) as u8;
        i += 1;
    }
    out
};

/// Months (normal and leap) before lunar `year`'s first month, from 1900.
fn months_before(year: i32) -> i64 {
    let i = to_index(year - FIRST_YEAR);
    to_int::<i64>(i) * 12 + i64::from(LEAPS_BEFORE[i])
}

/// Ordinal of a lunar month counted from 1900's first month. With
/// `with_leap` every month counts; without it only normal months count
/// (and a leap month gets the ordinal of its normal month).
pub(crate) fn month_ordinal(year: i32, month: u8, leap: bool, with_leap: bool) -> Option<i64> {
    let e = entry(year)?;
    let i = index_of(e, month, leap)?;
    Some(if with_leap {
        months_before(year) + to_int::<i64>(i)
    } else {
        i64::from(year - FIRST_YEAR) * 12 + i64::from(month) - 1
    })
}

/// The `(year, month, leap)` of an ordinal from [`month_ordinal`].
pub(crate) fn month_from_ordinal(o: i64, with_leap: bool) -> Option<(i32, u8, bool)> {
    if o < 0 {
        return None;
    }
    if !with_leap {
        let year = FIRST_YEAR + to_int::<i32>(o / 12);
        entry(year)?;
        return Some((year, to_int::<u8>(o % 12) + 1, false));
    }
    // Binary search for the last year whose first month is at or before `o`.
    let (mut lo, mut hi) = (MIN_YEAR, MAX_YEAR + 1);
    while hi - lo > 1 {
        let mid = i32::midpoint(lo, hi);
        if months_before(mid) <= o {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let year = lo;
    let e = entry(year)?;
    if o - months_before(year) >= to_int::<i64>(month_count(e)) {
        return None;
    }
    let (m, l) = month_at(e, to_index(o - months_before(year)));
    Some((year, m, l))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }
    fn l(year: i32, month: u8, day: u8, leap: bool) -> LunarDate {
        LunarDate {
            year,
            month,
            day,
            leap,
        }
    }

    #[test]
    fn seollal_and_chuseok_anchors() {
        // Published Korean dates (KASI / government calendars), not the table.
        let seollal = [
            (2000, "2000-02-05"),
            (2010, "2010-02-14"),
            (2017, "2017-01-28"),
            (2020, "2020-01-25"),
            (2023, "2023-01-22"),
            (2024, "2024-02-10"),
            (2025, "2025-01-29"),
            (2026, "2026-02-17"),
            (2027, "2027-02-07"),
        ];
        for (y, s) in seollal {
            assert_eq!(to_solar(l(y, 1, 1, false)), Some(d(s)), "seollal {y}");
            assert_eq!(new_year(y), Some(d(s)));
            assert_eq!(to_lunar(d(s)), Some(l(y, 1, 1, false)));
        }
        let chuseok = [
            (2020, "2020-10-01"),
            (2023, "2023-09-29"),
            (2024, "2024-09-17"),
            (2025, "2025-10-06"),
            (2026, "2026-09-25"),
        ];
        for (y, s) in chuseok {
            assert_eq!(to_solar(l(y, 8, 15, false)), Some(d(s)), "chuseok {y}");
        }
        // Buddha's Birthday 2025 and 2026 (public calendars).
        assert_eq!(to_solar(l(2025, 4, 8, false)), Some(d("2025-05-05")));
        assert_eq!(to_solar(l(2026, 4, 8, false)), Some(d("2026-05-24")));
    }

    #[test]
    fn leap_months() {
        assert_eq!(leap_month(2020), Some(4));
        assert_eq!(leap_month(2023), Some(2));
        assert_eq!(leap_month(2025), Some(6));
        assert_eq!(leap_month(2028), Some(5));
        assert_eq!(leap_month(2017), Some(5)); // Korea; China has a leap 6th
        assert_eq!(leap_month(2026), None);
        assert_eq!(leap_month(1899), None);
        // 2023 leap 2nd month started on 2023-03-22.
        assert_eq!(to_solar(l(2023, 2, 1, true)), Some(d("2023-03-22")));
        assert_eq!(to_lunar(d("2023-03-22")), Some(l(2023, 2, 1, true)));
        assert_eq!(to_solar(l(2026, 6, 1, true)), None);
        assert_eq!(month_days(2026, 6, true), None);
        assert_eq!(months(2025).len(), 13);
        assert_eq!(months(2026).len(), 12);
    }

    #[test]
    fn month_lengths_and_invalid_days() {
        for y in MIN_YEAR..=MAX_YEAR {
            let ms = months(y);
            assert!(ms.iter().all(|&(_, _, n)| n == 29 || n == 30));
            let total: u32 = ms.iter().map(|&(_, _, n)| u32::from(n)).sum();
            assert!((353..=385).contains(&total), "{y}: {total}");
            for &(m, leap, n) in &ms {
                assert_eq!(month_days(y, m, leap), Some(n));
                if n == 29 && (y, m) < (2050, 11) {
                    assert_eq!(to_solar(l(y, m, 30, leap)), None);
                }
            }
        }
        assert_eq!(to_solar(l(2026, 1, 0, false)), None);
        assert_eq!(to_solar(l(2026, 13, 1, false)), None);
    }

    #[test]
    fn full_round_trip() {
        let mut prev: Option<LunarDate> = None;
        let mut n = FIRST_DATE.days();
        while n <= LAST_DATE.days() {
            let s = Date::from_days(n);
            let x = to_lunar(s).unwrap();
            assert_eq!(to_solar(x), Some(s), "{s}");
            if let Some(p) = prev {
                // Each day is the next day of the same month or day 1 of the next.
                assert!(x.day == p.day + 1 || x.day == 1, "{s}");
            }
            prev = Some(x);
            n += 1;
        }
        assert_eq!(prev, Some(l(2050, 11, 18, false)));
    }

    #[test]
    fn range_edges() {
        assert_eq!(to_lunar(d("1900-01-30")), None);
        assert_eq!(to_lunar(FIRST_DATE), Some(l(1900, 1, 1, false)));
        assert_eq!(to_lunar(d("2051-01-01")), None);
        assert_eq!(to_solar(l(2050, 11, 18, false)), Some(LAST_DATE));
        assert_eq!(to_solar(l(2050, 11, 19, false)), None);
        assert_eq!(to_solar(l(2051, 1, 1, false)), None);
        assert_eq!(to_solar(l(1899, 12, 1, false)), None);
    }

    #[test]
    fn ordinals() {
        assert_eq!(month_ordinal(1900, 1, false, true), Some(0));
        assert_eq!(month_ordinal(1901, 1, false, false), Some(12));
        // 1900 has a leap 8th month: 13 months in all.
        assert_eq!(leap_month(1900), Some(8));
        assert_eq!(month_ordinal(1901, 1, false, true), Some(13));
        assert_eq!(month_ordinal(1900, 8, true, true), Some(8));
        assert_eq!(month_ordinal(1900, 9, false, true), Some(9));
    }
}
