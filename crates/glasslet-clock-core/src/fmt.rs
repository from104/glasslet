//! Times as text, in Korean or English.

pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
pub const WEEKDAYS_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
pub const WEEKDAYS_KO: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

/// How far a zone's clock is from the one here: `8시간 늦음`, `4 h 30 min
/// ahead`.
#[must_use]
pub fn apart(secs: i32, lang: &str) -> String {
    let ko = lang == "ko";
    let a = secs.unsigned_abs() / 60;
    let (h, m) = (a / 60, a % 60);
    let far = match (ko, h, m) {
        (true, 0, 0) => return "같은 시각".into(),
        (false, 0, 0) => return "same time".into(),
        (true, 0, _) => format!("{m}분"),
        (true, _, 0) => format!("{h}시간"),
        (true, ..) => format!("{h}시간 {m}분"),
        (false, 0, _) => format!("{m} min"),
        (false, _, 0) => format!("{h} h"),
        (false, ..) => format!("{h} h {m} min"),
    };
    let way = match (ko, secs > 0) {
        (true, true) => "빠름",
        (true, false) => "늦음",
        (false, true) => "ahead",
        (false, false) => "behind",
    };
    format!("{far} {way}")
}

/// The weekday and the date in words: `일요일`, `12월 27일`; `Sunday`,
/// `December 27`.
#[must_use]
pub fn date_words(d: glasslet_cal_core::Date, lang: &str) -> (String, String) {
    const DAYS: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    const LONG: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let wd = usize::from(d.weekday());
    if lang == "ko" {
        (
            format!("{}요일", WEEKDAYS_KO[wd]),
            format!("{}월 {}일", d.m, d.d),
        )
    } else {
        (
            DAYS[wd].into(),
            format!("{} {}", LONG[usize::from(d.m) - 1], d.d),
        )
    }
}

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
    fn words_for_the_tiles() {
        let d = glasslet_cal_core::Date::parse("2026-12-27").unwrap();
        assert_eq!(date_words(d, "ko"), ("일요일".into(), "12월 27일".into()));
        assert_eq!(date_words(d, "en"), ("Sunday".into(), "December 27".into()));
        assert_eq!(apart(-8 * 3600, "ko"), "8시간 늦음");
        assert_eq!(apart(16200, "en"), "4 h 30 min ahead");
        assert_eq!(apart(0, "ko"), "같은 시각");
    }
}
