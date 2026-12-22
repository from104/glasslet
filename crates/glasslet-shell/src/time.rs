//! Local time without a time crate.

use glasslet_num::to_int;
/// Milliseconds since the Unix epoch.
#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| to_int::<i64>(d.as_millis()))
}

/// The wait before the next try after `fails` failures in a row: `base`,
/// then doubling, at most `max` (every app's sync backs off with this).
#[must_use]
pub fn retry_wait(base: i64, fails: u32, max: i64) -> i64 {
    base.saturating_mul(1i64 << fails.saturating_sub(1).min(30))
        .min(max)
}

#[cfg(test)]
mod retry_tests {
    use super::retry_wait;

    #[test]
    fn waits_double_up_to_the_most() {
        let min = 60_000;
        let w = |base, max| {
            (1..=7)
                .map(|f| retry_wait(base, f, max) / min)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            w(3 * min, 30 * min),
            [3, 6, 12, 24, 30, 30, 30],
            "Memo, Todo"
        );
        assert_eq!(w(min, 30 * min), [1, 2, 4, 8, 16, 30, 30], "Day, settings");
        assert_eq!(retry_wait(min, 0, 30 * min), min);
        assert_eq!(retry_wait(min, u32::MAX, 30 * min), 30 * min);
    }
}

/// `YYYY-MM-DD` (UTC) of a millisecond timestamp.
#[must_use]
pub fn date_of(ms: i64) -> String {
    // Civil-from-days (Howard Hinnant), no time crate needed.
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `YYYY-MM-DD HH:MM:SS.mmm` in the local time zone.
#[must_use]
pub fn datetime(ms: i64) -> String {
    let local = ms + local_offset_secs(ms.div_euclid(1000)) * 1000;
    let t = local.rem_euclid(86_400_000);
    format!(
        "{} {:02}:{:02}:{:02}.{:03}",
        date_of(local),
        t / 3_600_000,
        t / 60_000 % 60,
        t / 1000 % 60,
        t % 1000
    )
}

/// A local timestamp as people read it, by language (`"ko"` or else
/// English): "14:05" today, "11월 28일 14:05" / "Nov 28, 14:05" this year,
/// "2025. 11. 28. 14:05" / "Nov 28, 2025, 14:05" before. `clock: false`
/// leaves the time out except for today.
#[must_use]
pub fn when(ms: i64, lang: &str, clock: bool) -> String {
    when_in(&datetime(now_ms()), &datetime(ms), lang, clock)
}

/// The local day of a timestamp, by language: "11월 28일" / "Nov 28" this
/// year, with the year before.
#[must_use]
pub fn day(ms: i64, lang: &str) -> String {
    let now = datetime(now_ms());
    let then = datetime(ms);
    let (y, m, d) = parts(&then);
    let same_year = now[..4] == then[..4];
    day_text(y, m, d, same_year, lang)
}

fn parts(t: &str) -> (&str, usize, u32) {
    (
        &t[..4],
        t[5..7].parse().unwrap_or(1),
        t[8..10].parse().unwrap_or(1),
    )
}

fn day_text(y: &str, m: usize, d: u32, same_year: bool, lang: &str) -> String {
    const MON: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    match (lang == "ko", same_year) {
        (true, true) => format!("{m}월 {d}일"),
        (true, false) => format!("{y}. {m}. {d}."),
        (false, true) => format!("{} {d}", MON[m.clamp(1, 12) - 1]),
        (false, false) => format!("{} {d}, {y}", MON[m.clamp(1, 12) - 1]),
    }
}

fn when_in(now: &str, then: &str, lang: &str, clock: bool) -> String {
    let hm = &then[11..16];
    if now[..10] == then[..10] {
        return hm.to_string();
    }
    let (y, m, d) = parts(then);
    let day = day_text(y, m, d, now[..4] == then[..4], lang);
    match (clock, lang == "ko") {
        (false, _) => day,
        (true, true) => format!("{day} {hm}"),
        (true, false) => format!("{day}, {hm}"),
    }
}

#[cfg(test)]
mod when_tests {
    #[test]
    fn by_language() {
        let now = "2026-11-30 10:00:00.000";
        assert_eq!(
            super::when_in(now, "2026-11-30 09:05:00.000", "ko", true),
            "09:05"
        );
        assert_eq!(
            super::when_in(now, "2026-11-28 14:05:00.000", "ko", true),
            "11월 28일 14:05"
        );
        assert_eq!(
            super::when_in(now, "2026-11-28 14:05:00.000", "en", true),
            "Nov 28, 14:05"
        );
        assert_eq!(
            super::when_in(now, "2025-11-28 14:05:00.000", "en", true),
            "Nov 28, 2025, 14:05"
        );
        assert_eq!(
            super::when_in(now, "2025-11-28 14:05:00.000", "ko", false),
            "2025. 11. 28."
        );
    }
}

/// Seconds east of UTC at `secs` (the system time zone).
#[cfg(unix)]
#[must_use]
pub fn local_offset_secs(secs: i64) -> i64 {
    // SAFETY: localtime_r only writes the tm we hand it.
    unsafe {
        let t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&raw const t, &raw mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff
    }
}

/// Windows: the time zone's bias now (minutes west of UTC), with daylight
/// saving when it is in effect.
#[cfg(windows)]
#[must_use]
pub fn local_offset_secs(_secs: i64) -> i64 {
    #[repr(C)]
    struct SystemTime([u16; 8]);
    #[repr(C)]
    struct TimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTime,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTime,
        daylight_bias: i32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTimeZoneInformation(info: *mut TimeZoneInformation) -> u32;
    }
    // SAFETY: the call fills the struct we hand it, laid out as the Win32 one.
    unsafe {
        let mut tz: TimeZoneInformation = std::mem::zeroed();
        let id = GetTimeZoneInformation(&raw mut tz);
        let bias = match id {
            1 => tz.bias + tz.standard_bias,
            2 => tz.bias + tz.daylight_bias,
            0 => tz.bias,
            _ => return 0,
        };
        -i64::from(bias) * 60
    }
}

#[cfg(not(any(unix, windows)))]
pub fn local_offset_secs(_secs: i64) -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::datetime;

    #[test]
    fn local_time_format() {
        let s = datetime(0);
        assert_eq!(s.len(), "1970-01-01 00:00:00.000".len(), "{s}");
        assert!(s.ends_with(".000"));
    }
}
