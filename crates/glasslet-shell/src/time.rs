//! Local time without a time crate.

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// `YYYY-MM-DD` (UTC) of a millisecond timestamp.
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

/// Seconds east of UTC at `secs` (the system time zone).
#[cfg(unix)]
pub fn local_offset_secs(secs: i64) -> i64 {
    // SAFETY: localtime_r only writes the tm we hand it.
    unsafe {
        let t = secs as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff
    }
}

/// Windows: the time zone's bias now (minutes west of UTC), with daylight
/// saving when it is in effect.
#[cfg(windows)]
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
        let id = GetTimeZoneInformation(&mut tz);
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
