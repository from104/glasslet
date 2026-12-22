//! Floating due times, the local zone they are read in, and instants
//! (TODO-DESIGN §13.5, CONTRACT §10.4).
//!
//! A due is a wall clock with no zone (`2026-12-24T14:00`, or a date). It
//! becomes an instant only when evaluated: in the zone of the moment
//! ([`Zone`], injected so tests do not depend on the machine). A wall time
//! in a DST gap moves forward, a repeated one takes the earlier (jiff
//! `compatible`).

use glasslet_num::to_int;
use std::fmt;

use glasslet_cal_core::Date;
use glasslet_cal_core::when::Civil;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

/// The zone dues are evaluated in (the system's, or a fixed one in tests).
#[derive(Clone, Debug)]
pub struct Zone(pub TimeZone);

impl Zone {
    #[must_use]
    pub fn system() -> Zone {
        Zone(TimeZone::system())
    }

    pub fn named(name: &str) -> Option<Zone> {
        TimeZone::get(name).ok().map(Zone)
    }

    #[must_use]
    pub fn utc() -> Zone {
        Zone(TimeZone::UTC)
    }

    /// The instant (ms) of a wall time in this zone.
    #[must_use]
    pub fn wall_ms(&self, date: Date, h: u8, m: u8) -> i64 {
        let Ok(dt) = DateTime::new(
            to_int::<i16>(date.y),
            to_int::<i8>(date.m),
            to_int::<i8>(date.d),
            to_int::<i8>(h),
            to_int::<i8>(m),
            0,
            0,
        ) else {
            return 0;
        };
        self.0
            .to_ambiguous_zoned_datetime(dt)
            .compatible()
            .map_or(0, |z| z.timestamp().as_millisecond())
    }

    /// The wall clock at an instant.
    #[must_use]
    pub fn civil(&self, ms: i64) -> Civil {
        let ts = Timestamp::from_millisecond(ms).unwrap_or(Timestamp::UNIX_EPOCH);
        let d = ts.to_zoned_datetime(self.0.clone()).datetime();
        Civil {
            date: Date {
                y: i32::from(d.year()),
                m: to_int::<u8>(d.month()),
                d: to_int::<u8>(d.day()),
            },
            h: to_int::<u8>(d.hour()),
            m: to_int::<u8>(d.minute()),
        }
    }

    /// The local date at an instant.
    #[must_use]
    pub fn today(&self, ms: i64) -> Date {
        self.civil(ms).date
    }

    /// RFC 3339 with this zone's offset at that instant.
    #[must_use]
    pub fn rfc3339(&self, ms: i64) -> String {
        let ts = Timestamp::from_millisecond(ms).unwrap_or(Timestamp::UNIX_EPOCH);
        let off = ts.to_zoned_datetime(self.0.clone()).offset().seconds();
        glasslet_shell::reminders::rfc3339(ms, i64::from(off))
    }
}

/// A floating due: a date, or a date and a wall time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Due {
    pub date: Date,
    pub time: Option<(u8, u8)>,
}

impl Due {
    #[must_use]
    pub fn day(date: Date) -> Due {
        Due { date, time: None }
    }

    #[must_use]
    pub fn at(date: Date, h: u8, m: u8) -> Due {
        Due {
            date,
            time: Some((h, m)),
        }
    }

    /// `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM` (`:SS` allowed and dropped).
    #[must_use]
    pub fn parse(s: &str) -> Option<Due> {
        let s = s.trim();
        let date = Date::parse(s.get(..10)?)?;
        if s.len() == 10 {
            return Some(Due::day(date));
        }
        let b = s.as_bytes();
        if b[10] != b'T'
            || !(s.len() == 16 || s.len() == 19)
            || b[13] != b':'
            || (s.len() == 19 && b[16] != b':')
        {
            return None;
        }
        let h: u8 = s.get(11..13)?.parse().ok()?;
        let m: u8 = s.get(14..16)?.parse().ok()?;
        (h < 24 && m < 60).then_some(Due::at(date, h, m))
    }

    /// The occurrence text (`id@<this>`): the stored form.
    #[must_use]
    pub fn text(&self) -> String {
        self.to_string()
    }

    /// The instant the due starts (a date: its local midnight).
    #[must_use]
    pub fn start_ms(&self, z: &Zone) -> i64 {
        let (h, m) = self.time.unwrap_or((0, 0));
        z.wall_ms(self.date, h, m)
    }

    /// Past its due now: a timed due before now, a date before today.
    #[must_use]
    pub fn overdue(&self, now: i64, z: &Zone) -> bool {
        match self.time {
            Some(_) => self.start_ms(z) < now,
            None => self.date < z.today(now),
        }
    }

    /// For `--json`: a date stays `YYYY-MM-DD`; a time gets the local
    /// offset (and the caller writes `tz: null`).
    #[must_use]
    pub fn json(&self, z: &Zone) -> Value {
        match self.time {
            None => json!(self.date.to_string()),
            Some(_) => json!(z.rfc3339(self.start_ms(z))),
        }
    }
}

impl fmt::Display for Due {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.time {
            None => write!(f, "{}", self.date),
            Some((h, m)) => write!(f, "{}T{h:02}:{m:02}", self.date),
        }
    }
}

/// A human, inclusive last day (`--to 12/26`) → the exclusive end used in
/// storage and computing (CONTRACT §10.4). The one place this happens.
#[must_use]
pub fn end_exclusive(last_day: Date) -> Date {
    last_day.add_days(1)
}

/// The time now (injected for tests).
pub trait Now {
    fn ms(&self) -> i64;
}

/// The real clock.
pub struct SystemNow;

impl Now for SystemNow {
    fn ms(&self) -> i64 {
        glasslet_shell::time::now_ms()
    }
}

/// A fixed time (tests).
pub struct FixedNow(pub i64);

impl Now for FixedNow {
    fn ms(&self) -> i64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn dues_read_and_write() {
        assert_eq!(Due::parse("2026-12-24"), Some(Due::day(d("2026-12-24"))));
        assert_eq!(
            Due::parse("2026-12-24T14:00"),
            Some(Due::at(d("2026-12-24"), 14, 0))
        );
        assert_eq!(
            Due::parse("2026-12-24T14:00:00"),
            Some(Due::at(d("2026-12-24"), 14, 0))
        );
        assert_eq!(Due::parse("2026-12-24T24:00"), None);
        assert_eq!(Due::parse("2026-12-24 14:00"), None);
        assert_eq!(Due::at(d("2026-12-24"), 9, 5).text(), "2026-12-24T09:05");
        // The occurrence id splits back (CONTRACT §2).
        for due in [Due::day(d("2026-12-24")), Due::at(d("2026-12-24"), 14, 0)] {
            let s = format!("01JFQ3K8ZC4T9V6S2N1M7P0XYZ@{due}");
            let (id, occ) = glasslet_shell::id::split(&s);
            assert_eq!(id, "01JFQ3K8ZC4T9V6S2N1M7P0XYZ");
            assert_eq!(occ.and_then(Due::parse), Some(due));
        }
    }

    #[test]
    fn json_and_zones() {
        let seoul = Zone::named("Asia/Seoul").unwrap();
        let due = Due::at(d("2026-12-24"), 14, 0);
        assert_eq!(due.json(&seoul), json!("2026-12-24T14:00:00+09:00"));
        assert_eq!(Due::day(d("2026-12-24")).json(&seoul), json!("2026-12-24"));
        // The same floating due is another instant in another zone.
        let ny = Zone::named("America/New_York").unwrap();
        assert_eq!(due.start_ms(&ny) - due.start_ms(&seoul), 14 * 3_600_000);
        assert_eq!(end_exclusive(d("2026-12-31")), d("2027-01-01"));
    }

    #[test]
    fn dst_gap_and_overlap() {
        let ny = Zone::named("America/New_York").unwrap();
        // 2026-03-08 02:30 does not exist: forward to 03:30 EDT.
        let gap = Due::at(d("2026-03-08"), 2, 30).start_ms(&ny);
        assert_eq!(
            ny.civil(gap),
            Civil {
                date: d("2026-03-08"),
                h: 3,
                m: 30
            }
        );
        // 2026-11-01 01:30 happens twice: the earlier (EDT, -04:00).
        let twice = Due::at(d("2026-11-01"), 1, 30).start_ms(&ny);
        assert_eq!(ny.rfc3339(twice), "2026-11-01T01:30:00-04:00");
    }
}
