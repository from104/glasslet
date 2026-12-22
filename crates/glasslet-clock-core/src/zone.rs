//! Time zones (jiff): wall-clock times to instants and back.
//!
//! An alarm is a wall-clock time in a zone ("" = the system's). DST follows
//! RFC 5545 (jiff's `Compatible`): a time that does not exist (spring
//! forward) rings an hour later, a time that exists twice rings the first.

use glasslet_cal_core::Date;
use glasslet_num::to_int;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// The zone named `name`, or the system's for "" or an unknown name.
#[must_use]
pub fn zone(name: &str) -> TimeZone {
    if name.is_empty() {
        return TimeZone::system();
    }
    TimeZone::get(name).unwrap_or_else(|_| TimeZone::system())
}

/// Whether `name` is a zone this PC knows.
#[must_use]
pub fn valid(name: &str) -> bool {
    TimeZone::get(name).is_ok()
}

/// The system zone's IANA name, if it has one.
#[must_use]
pub fn system_name() -> String {
    TimeZone::system().iana_name().unwrap_or("").to_string()
}

/// Forget cached zone data (the system zone changed).
pub fn reset() {
    jiff::tz::db().reset();
}

/// The instant (ms) of `date` at `h:m` in `tz`.
#[must_use]
pub fn instant(date: Date, h: u8, m: u8, tz: &TimeZone) -> Option<i64> {
    let dt = DateTime::new(
        to_int::<i16>(date.y),
        to_int::<i8>(date.m),
        to_int::<i8>(date.d),
        to_int::<i8>(h),
        to_int::<i8>(m),
        0,
        0,
    )
    .ok()?;
    let z = tz.to_ambiguous_zoned_datetime(dt).compatible().ok()?;
    Some(z.timestamp().as_millisecond())
}

/// Wall-clock parts of `ms` in `tz`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub date: Date,
    pub h: u8,
    pub m: u8,
    pub s: u8,
    pub ms: u16,
    /// Seconds east of UTC.
    pub offset: i32,
}

#[must_use]
pub fn parts(ms: i64, tz: &TimeZone) -> Parts {
    let ts = Timestamp::from_millisecond(ms).unwrap_or(Timestamp::UNIX_EPOCH);
    let z = ts.to_zoned_datetime(tz.clone());
    let d = z.datetime();
    Parts {
        date: Date {
            y: i32::from(d.year()),
            m: to_int::<u8>(d.month()),
            d: to_int::<u8>(d.day()),
        },
        h: to_int::<u8>(d.hour()),
        m: to_int::<u8>(d.minute()),
        s: to_int::<u8>(d.second()),
        ms: to_int::<u16>(d.millisecond()),
        offset: z.offset().seconds(),
    }
}

/// `+9`, `-3:30`: the difference of two offsets in hours (for world clocks).
#[must_use]
pub fn offset_text(diff_secs: i32) -> String {
    let sign = if diff_secs < 0 { '-' } else { '+' };
    let a = diff_secs.unsigned_abs();
    if a.is_multiple_of(3600) {
        format!("{sign}{}", a / 3600)
    } else {
        format!("{sign}{}:{:02}", a / 3600, a % 3600 / 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seoul_has_no_dst() {
        let tz = zone("Asia/Seoul");
        let t = instant(
            Date {
                y: 2026,
                m: 12,
                d: 1,
            },
            7,
            30,
            &tz,
        )
        .unwrap();
        assert_eq!(t, 1_796_077_800_000);
        let p = parts(t, &tz);
        assert_eq!((p.h, p.m, p.offset), (7, 30, 9 * 3600));
    }

    #[test]
    fn dst_gap_and_fold() {
        let ny = zone("America/New_York");
        // 2026-03-08 02:30 does not exist: rings at 03:30 EDT.
        let gap = instant(
            Date {
                y: 2026,
                m: 3,
                d: 8,
            },
            2,
            30,
            &ny,
        )
        .unwrap();
        let p = parts(gap, &ny);
        assert_eq!((p.h, p.m), (3, 30));
        // 2026-11-01 01:30 exists twice: the first (EDT, -4).
        let fold = instant(
            Date {
                y: 2026,
                m: 11,
                d: 1,
            },
            1,
            30,
            &ny,
        )
        .unwrap();
        assert_eq!(parts(fold, &ny).offset, -4 * 3600);
    }

    #[test]
    fn offsets() {
        assert_eq!(offset_text(9 * 3600), "+9");
        assert_eq!(offset_text(-(3 * 3600 + 1800)), "-3:30");
        assert_eq!(offset_text(0), "+0");
    }
}
