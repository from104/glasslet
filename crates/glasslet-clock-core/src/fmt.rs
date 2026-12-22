//! Times as text, in Korean or English.

pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
pub const WEEKDAYS_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
pub const WEEKDAYS_KO: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

/// A timer's length or what is left: `5:00`, `25:30`, `1:02:03`.
#[must_use]
pub fn hms(ms: i64) -> String {
    // Rounded up: a timer shows 0:00 only when it has ended.
    let s = (ms.max(0) + 999) / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// A stopwatch: `00:12.34`, `12:03.40`, `1:02:03.45`.
#[must_use]
pub fn stopwatch(ms: i64) -> String {
    let ms = ms.max(0);
    let cs = ms / 10 % 100;
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}.{cs:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{:02}:{:02}.{cs:02}", s / 60, s % 60)
    }
}

/// A time of day: `07:30`, `7:30 AM`, `오전 7:30`.
#[must_use]
pub fn clock(h: u8, m: u8, h24: bool, lang: &str) -> String {
    if h24 {
        return format!("{h:02}:{m:02}");
    }
    let h12 = if h.is_multiple_of(12) { 12 } else { h % 12 };
    if lang == "ko" {
        format!("{} {h12}:{m:02}", if h < 12 { "오전" } else { "오후" })
    } else {
        format!("{h12}:{m:02} {}", if h < 12 { "AM" } else { "PM" })
    }
}

/// How far ahead: `in 16 h 5 min` / `16시간 5분 후`, `in 3 days`.
#[must_use]
pub fn ahead(ms: i64, lang: &str) -> String {
    let ko = lang == "ko";
    let min = (ms.max(0) + 59_999) / 60_000;
    if min < 1 {
        return (if ko { "곧" } else { "now" }).into();
    }
    if min < 60 {
        return if ko {
            format!("{min}분 후")
        } else {
            format!("in {min} min")
        };
    }
    let h = min / 60;
    let m = min % 60;
    if h < 48 {
        return match (ko, m) {
            (true, 0) => format!("{h}시간 후"),
            (true, _) => format!("{h}시간 {m}분 후"),
            (false, 0) => format!("in {h} h"),
            (false, _) => format!("in {h} h {m} min"),
        };
    }
    let d = h / 24;
    if ko {
        format!("{d}일 후")
    } else {
        format!("in {d} days")
    }
}

/// How long ago: `2분 전` / `2 min ago`.
#[must_use]
pub fn ago(ms: i64, lang: &str) -> String {
    let ko = lang == "ko";
    let min = ms.max(0) / 60_000;
    match (ko, min) {
        (true, 0) => "방금".into(),
        (false, 0) => "just now".into(),
        (true, m) if m < 60 => format!("{m}분 전"),
        (false, m) if m < 60 => format!("{m} min ago"),
        (true, m) => format!("{}시간 전", m / 60),
        (false, m) => format!("{} h ago", m / 60),
    }
}

/// A date near today: `오늘`, `내일`, `12/2(수)` / `Today`, `Tomorrow`, `Wed 12/2`.
#[must_use]
pub fn day(d: glasslet_cal_core::Date, today: glasslet_cal_core::Date, lang: &str) -> String {
    let ko = lang == "ko";
    let diff = d.days() - today.days();
    let wd = usize::from(d.weekday());
    match diff {
        0 => (if ko { "오늘" } else { "Today" }).into(),
        1 => (if ko { "내일" } else { "Tomorrow" }).into(),
        _ if ko => format!("{}/{}({})", d.m, d.d, WEEKDAYS_KO[wd]),
        _ => format!("{} {}/{}", WEEKDAYS_EN[wd], d.m, d.d),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        assert_eq!(hms(300_000), "5:00");
        assert_eq!(hms(1_530_000), "25:30");
        assert_eq!(hms(3_723_000), "1:02:03");
        assert_eq!(hms(1), "0:01");
        assert_eq!(stopwatch(12_340), "00:12.34");
        assert_eq!(stopwatch(3_723_450), "1:02:03.45");
        assert_eq!(clock(19, 5, true, "en"), "19:05");
        assert_eq!(clock(19, 5, false, "en"), "7:05 PM");
        assert_eq!(clock(0, 5, false, "ko"), "오전 12:05");
        assert_eq!(ahead(16 * 3_600_000 + 5 * 60_000, "ko"), "16시간 5분 후");
        assert_eq!(ahead(30_000, "en"), "in 1 min");
        assert_eq!(ago(120_000, "ko"), "2분 전");
    }
}
