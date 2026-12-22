//! Calendar core shared by Glasslet Clock, Day and Todo.
//!
//! - [`Date`]: proleptic Gregorian civil dates (no time of day, no zones).
//! - [`lunar`]: the Korean lunar calendar (KASI basis), 1900–2050.
//! - [`holidays`]: Korean public holidays with substitute holidays.
//! - [`rule`]: an RFC 5545 RRULE subset with lunar extensions and
//!   short repeat phrases in Korean and English.

use glasslet_num::to_int;
pub mod holidays;
pub mod lunar;
mod lunar_table;
mod phrase;
pub mod rule;
pub mod when;

use std::fmt;

/// A civil date in the proleptic Gregorian calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    pub y: i32,
    pub m: u8,
    pub d: u8,
}

/// True when `y` is a Gregorian leap year.
#[must_use]
pub fn is_leap_year(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Number of days in month `m` (1–12) of year `y`; 0 for an invalid month.
#[must_use]
pub fn days_in_month(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(y) => 29,
        2 => 28,
        _ => 0,
    }
}

impl Date {
    /// A validated date; `None` if the month or day does not exist.
    #[must_use]
    pub fn new(y: i32, m: u8, d: u8) -> Option<Date> {
        (d >= 1 && d <= days_in_month(y, m)).then_some(Date { y, m, d })
    }

    /// The date `days` days after 1970-01-01 (negative = before).
    #[must_use]
    pub fn from_days(days: i64) -> Date {
        // Howard Hinnant's civil_from_days.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = to_int::<u8>(doy - (153 * mp + 2) / 5 + 1);
        let m = to_int::<u8>(if mp < 10 { mp + 3 } else { mp - 9 });
        let y = yoe + era * 400 + i64::from(m <= 2);
        Date {
            y: to_int::<i32>(y),
            m,
            d,
        }
    }

    /// Days since 1970-01-01 (negative = before).
    #[must_use]
    pub fn days(self) -> i64 {
        // Howard Hinnant's days_from_civil.
        let y = i64::from(self.y) - i64::from(self.m <= 2);
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let m = i64::from(self.m);
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + i64::from(self.d) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// Day of the week: 0 = Monday … 6 = Sunday.
    #[must_use]
    pub fn weekday(self) -> u8 {
        // 1970-01-01 was a Thursday (3).
        to_int::<u8>((self.days() + 3).rem_euclid(7))
    }

    /// The date `n` days later (or earlier when `n` is negative).
    #[must_use]
    pub fn add_days(self, n: i64) -> Date {
        Date::from_days(self.days() + n)
    }

    /// The date `n` months later; the day is clamped to the month's end
    /// (2026-01-31 + 1 month = 2026-02-28).
    #[must_use]
    pub fn add_months(self, n: i32) -> Date {
        let mi = i64::from(self.y) * 12 + i64::from(self.m) - 1 + i64::from(n);
        let y = to_int::<i32>(mi.div_euclid(12));
        let m = to_int::<u8>(mi.rem_euclid(12) + 1);
        Date {
            y,
            m,
            d: self.d.min(days_in_month(y, m)),
        }
    }

    /// Parses `YYYY-MM-DD` (four-digit year).
    #[must_use]
    pub fn parse(s: &str) -> Option<Date> {
        let bytes = s.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        let y = to_int::<i32>(digits(&bytes[0..4])?);
        let m = to_int::<u8>(digits(&bytes[5..7])?);
        let d = to_int::<u8>(digits(&bytes[8..10])?);
        Date::new(y, m, d)
    }

    /// Parses the compact form `YYYYMMDD` used by iCalendar.
    #[must_use]
    pub fn parse_compact(s: &str) -> Option<Date> {
        let b = s.as_bytes();
        if b.len() != 8 {
            return None;
        }
        Date::new(
            to_int::<i32>(digits(&b[0..4])?),
            to_int::<u8>(digits(&b[4..6])?),
            to_int::<u8>(digits(&b[6..8])?),
        )
    }

    /// The compact iCalendar form `YYYYMMDD`.
    #[must_use]
    pub fn to_compact(self) -> String {
        format!("{:04}{:02}{:02}", self.y, self.m, self.d)
    }
}

/// The 42 days (6 weeks) a month view shows for `y`-`m`, starting on
/// `week_start` (0 = Monday … 6 = Sunday), with days of the months around.
#[must_use]
pub fn month_grid(y: i32, m: u8, week_start: u8) -> Vec<Date> {
    let first = Date { y, m, d: 1 };
    let back = (i64::from(first.weekday()) - i64::from(week_start % 7)).rem_euclid(7);
    let start = first.add_days(-back);
    (0..42).map(|i| start.add_days(i)).collect()
}

fn digits(b: &[u8]) -> Option<u32> {
    b.iter().try_fold(0u32, |acc, &c| {
        c.is_ascii_digit().then(|| acc * 10 + u32::from(c - b'0'))
    })
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn days_round_trip() {
        assert_eq!(d("1970-01-01").days(), 0);
        assert_eq!(d("2000-03-01").days(), 11_017);
        assert_eq!(d("1969-12-31").days(), -1);
        for n in -800_000..800_000 {
            let x = Date::from_days(n);
            assert_eq!(x.days(), n);
            assert!(Date::new(x.y, x.m, x.d).is_some());
        }
    }

    #[test]
    fn weekday_and_leap() {
        assert_eq!(d("2026-12-02").weekday(), 2); // Wednesday
        assert_eq!(d("1970-01-01").weekday(), 3);
        assert_eq!(d("2024-02-10").weekday(), 5);
        assert!(is_leap_year(2000) && is_leap_year(2024));
        assert!(!is_leap_year(1900) && !is_leap_year(2026));
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2026, 13), 0);
    }

    #[test]
    fn grid() {
        // December 2026 starts on a Tuesday.
        let g = month_grid(2026, 12, 6);
        assert_eq!(g[0], d("2026-11-29"));
        assert_eq!(g[2], d("2026-12-01"));
        assert_eq!(g.len(), 42);
        assert_eq!(month_grid(2026, 12, 0)[0], d("2026-11-30"));
    }

    #[test]
    fn arithmetic() {
        assert_eq!(d("2026-01-31").add_months(1), d("2026-02-28"));
        assert_eq!(d("2024-01-31").add_months(1), d("2024-02-29"));
        assert_eq!(d("2026-03-15").add_months(-15), d("2024-12-15"));
        assert_eq!(d("2026-12-31").add_days(1), d("2027-01-01"));
        assert_eq!(d("2026-03-01").add_days(-1), d("2026-02-28"));
    }

    #[test]
    fn parse_and_display() {
        assert_eq!(d("2026-02-17").to_string(), "2026-02-17");
        assert_eq!(Date::parse("2026-02-30"), None);
        assert_eq!(Date::parse("2026-2-01"), None);
        assert_eq!(Date::parse("20260201"), None);
        assert_eq!(Date::parse("2026-0a-01"), None);
        assert_eq!(Date::parse_compact("20271231"), Some(d("2027-12-31")));
        assert_eq!(d("0987-01-05").to_compact(), "09870105");
        assert!(d("2026-01-01") < d("2026-01-02"));
    }
}
