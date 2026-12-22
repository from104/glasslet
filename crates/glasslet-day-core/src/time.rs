//! Wall-clock times, zones and instants (jiff), and the iCalendar forms.

use glasslet_cal_core::Date;
use glasslet_num::to_int;
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;

/// How a time of an event is pinned.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    /// No zone: the same wall clock everywhere (iCalendar "floating").
    Floating,
    /// UTC (`…Z`).
    Utc,
    /// An IANA zone name (`TZID=Asia/Seoul`).
    Named(String),
}

impl Zone {
    #[must_use]
    pub fn tz(&self) -> TimeZone {
        match self {
            Zone::Floating => TimeZone::system(),
            Zone::Utc => TimeZone::UTC,
            Zone::Named(n) => TimeZone::get(n).unwrap_or_else(|_| TimeZone::system()),
        }
    }

    /// The zone name for JSON (`null` for floating, "UTC").
    #[must_use]
    pub fn name(&self) -> Option<String> {
        match self {
            Zone::Floating => None,
            Zone::Utc => Some("UTC".into()),
            Zone::Named(n) => Some(n.clone()),
        }
    }

    /// The system's zone by name (falls back to floating when it has none).
    #[must_use]
    pub fn system() -> Zone {
        match TimeZone::system().iana_name() {
            Some(n) if !n.is_empty() => Zone::Named(n.to_string()),
            _ => Zone::Floating,
        }
    }
}

/// A wall-clock date and time (to the second).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Wall {
    pub date: Date,
    pub h: u8,
    pub m: u8,
    pub s: u8,
}

impl Wall {
    #[must_use]
    pub fn new(date: Date, h: u8, m: u8) -> Wall {
        Wall { date, h, m, s: 0 }
    }

    /// `YYYY-MM-DDTHH:MM` (an occurrence id; seconds only when not zero).
    #[must_use]
    pub fn rid(&self) -> String {
        if self.s == 0 {
            format!("{}T{:02}:{:02}", self.date, self.h, self.m)
        } else {
            format!("{}T{:02}:{:02}:{:02}", self.date, self.h, self.m, self.s)
        }
    }

    #[must_use]
    pub fn parse_rid(s: &str) -> Option<Wall> {
        let date = Date::parse(s.get(..10)?)?;
        if s.as_bytes().get(10) != Some(&b'T') {
            return None;
        }
        let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<u8>().ok();
        if !(s.len() == 16 || s.len() == 19)
            || s.as_bytes()[13] != b':'
            || (s.len() == 19 && s.as_bytes()[16] != b':')
        {
            return None;
        }
        let (h, m) = (n(11..13)?, n(14..16)?);
        let sec = if s.len() == 19 { n(17..19)? } else { 0 };
        if h > 23 || m > 59 || sec > 59 {
            return None;
        }
        Some(Wall { date, h, m, s: sec })
    }

    /// Seconds since 0000-03-01-ish (for differences only).
    #[must_use]
    pub fn secs(&self) -> i64 {
        self.date.days() * 86_400
            + i64::from(self.h) * 3600
            + i64::from(self.m) * 60
            + i64::from(self.s)
    }

    #[must_use]
    pub fn from_secs(t: i64) -> Wall {
        let date = Date::from_days(t.div_euclid(86_400));
        let r = t.rem_euclid(86_400);
        Wall {
            date,
            h: to_int::<u8>(r / 3600),
            m: to_int::<u8>(r % 3600 / 60),
            s: to_int::<u8>(r % 60),
        }
    }

    #[must_use]
    pub fn add_secs(&self, n: i64) -> Wall {
        Wall::from_secs(self.secs() + n)
    }
}

/// The instant (ms) of a wall time in a zone (DST gaps move forward, a
/// repeated hour takes the first: RFC 5545, jiff `compatible`).
#[must_use]
pub fn to_ms(w: Wall, z: &Zone) -> i64 {
    let Ok(dt) = DateTime::new(
        to_int::<i16>(w.date.y),
        to_int::<i8>(w.date.m),
        to_int::<i8>(w.date.d),
        to_int::<i8>(w.h),
        to_int::<i8>(w.m),
        to_int::<i8>(w.s),
        0,
    ) else {
        return 0;
    };
    z.tz()
        .to_ambiguous_zoned_datetime(dt)
        .compatible()
        .map_or(0, |z| z.timestamp().as_millisecond())
}

/// The wall time of an instant in a zone.
#[must_use]
pub fn from_ms(ms: i64, z: &Zone) -> Wall {
    let ts = Timestamp::from_millisecond(ms).unwrap_or(Timestamp::UNIX_EPOCH);
    let d = ts.to_zoned_datetime(z.tz()).datetime();
    Wall {
        date: Date {
            y: i32::from(d.year()),
            m: to_int::<u8>(d.month()),
            d: to_int::<u8>(d.day()),
        },
        h: to_int::<u8>(d.hour()),
        m: to_int::<u8>(d.minute()),
        s: to_int::<u8>(d.second()),
    }
}

/// Local midnight of `date` (the system zone) in ms.
#[must_use]
pub fn day_ms(date: Date) -> i64 {
    to_ms(Wall::new(date, 0, 0), &Zone::Floating)
}

/// RFC 3339 with the offset of `z` at that instant.
#[must_use]
pub fn rfc3339(ms: i64, z: &Zone) -> String {
    let ts = Timestamp::from_millisecond(ms).unwrap_or(Timestamp::UNIX_EPOCH);
    let zd = ts.to_zoned_datetime(z.tz());
    glasslet_shell::reminders::rfc3339(ms, i64::from(zd.offset().seconds()))
}

/// `20261203T150000` / `20261203T060000Z`.
#[must_use]
pub fn ics_wall(w: Wall, utc: bool) -> String {
    format!(
        "{}T{:02}{:02}{:02}{}",
        w.date.to_compact(),
        w.h,
        w.m,
        w.s,
        if utc { "Z" } else { "" }
    )
}

/// Reads `20261203T150000[Z]` → (wall, `is_utc`).
#[must_use]
pub fn parse_ics_wall(v: &str) -> Option<(Wall, bool)> {
    let v = v.trim();
    let (body, utc) = match v.strip_suffix('Z').or_else(|| v.strip_suffix('z')) {
        Some(b) => (b, true),
        None => (v, false),
    };
    if body.len() != 15 || body.as_bytes()[8] != b'T' {
        return None;
    }
    let date = Date::parse_compact(&body[..8])?;
    let n = |r: std::ops::Range<usize>| body.get(r)?.parse::<u8>().ok();
    let w = Wall {
        date,
        h: n(9..11)?,
        m: n(11..13)?,
        s: n(13..15)?,
    };
    if w.h > 23 || w.m > 59 || w.s > 60 {
        return None;
    }
    Some((w, utc))
}

/// The system zone's name now, and forgetting cached zone data when it
/// changed (DAY-DESIGN §15). Returns true when it changed since `last`.
pub fn zone_changed(last: &mut String) -> bool {
    let now = TimeZone::system().iana_name().unwrap_or("").to_string();
    if *last == now {
        return false;
    }
    let first = last.is_empty();
    *last = now;
    if !first {
        jiff::tz::db().reset();
    }
    !first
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

    #[test]
    fn walls_and_zones() {
        let seoul = Zone::Named("Asia/Seoul".into());
        let w = Wall::new(Date::new(2026, 12, 3).unwrap(), 15, 0);
        let ms = to_ms(w, &seoul);
        assert_eq!(from_ms(ms, &seoul), w);
        assert_eq!(
            from_ms(ms, &Zone::Utc),
            Wall::new(Date::new(2026, 12, 3).unwrap(), 6, 0)
        );
        assert_eq!(rfc3339(ms, &seoul), "2026-12-03T15:00:00+09:00");
        assert_eq!(w.rid(), "2026-12-03T15:00");
        assert_eq!(Wall::parse_rid("2026-12-03T15:00"), Some(w));
        assert_eq!(parse_ics_wall("20261203T150000"), Some((w, false)));
        assert_eq!(ics_wall(w, true), "20261203T150000Z");
    }

    #[test]
    fn dst_gap_moves_forward() {
        let ny = Zone::Named("America/New_York".into());
        // 2026-03-08 02:30 does not exist in New York: 03:30 EDT.
        let w = Wall::new(Date::new(2026, 3, 8).unwrap(), 2, 30);
        let ms = to_ms(w, &ny);
        assert_eq!(
            from_ms(ms, &ny),
            Wall::new(Date::new(2026, 3, 8).unwrap(), 3, 30)
        );
    }
}
