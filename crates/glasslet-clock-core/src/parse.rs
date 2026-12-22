//! What people type: times, lengths, days (CLOCK-DESIGN §10).

use glasslet_num::to_int;
/// `07:30`, `7:30`, `0730`, `730`, `7`, `19`, `7:30pm`, `7pm`, `7:30 AM`,
/// `오후 7시 30분`, `오전 7시`, `7시 반`, `19시` → (hour, minute).
#[must_use]
pub fn time(s: &str) -> Option<(u8, u8)> {
    let t = s.trim().to_lowercase();
    if t.is_empty() {
        return None;
    }
    let mut pm = None;
    let mut rest = t.as_str();
    for (word, is_pm) in [
        ("오전", false),
        ("오후", true),
        ("am", false),
        ("pm", true),
        ("a.m.", false),
        ("p.m.", true),
    ] {
        if let Some(r) = rest.strip_prefix(word) {
            pm = Some(is_pm);
            rest = r;
        } else if let Some(r) = rest.strip_suffix(word) {
            pm = Some(is_pm);
            rest = r;
        }
    }
    let rest = rest.trim();
    let (h, m) = if rest.contains('시') {
        let (h, m) = rest.split_once('시')?;
        let h: u32 = h.trim().parse().ok()?;
        let m = m.trim().trim_end_matches('분').trim();
        let m: u32 = if m.is_empty() {
            0
        } else if m == "반" {
            30
        } else {
            m.parse().ok()?
        };
        (h, m)
    } else if let Some((h, m)) = rest.split_once(':') {
        (h.trim().parse().ok()?, m.trim().parse().ok()?)
    } else {
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) || rest.len() > 4 {
            return None;
        }
        let n: u32 = rest.parse().ok()?;
        if rest.len() <= 2 {
            (n, 0)
        } else {
            (n / 100, n % 100)
        }
    };
    let h = match pm {
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        Some(_) if h > 12 => return None,
        _ => h,
    };
    (h < 24 && m < 60).then_some((to_int::<u8>(h), to_int::<u8>(m)))
}

/// `25m`, `1h30m`, `90s`, `1h`, `1:30:00`, `25:30` (min:sec), `25` (min),
/// `1시간 30분`, `90초` → milliseconds.
#[must_use]
pub fn duration(text: &str) -> Option<i64> {
    let compact: String = text
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if compact.is_empty() {
        return None;
    }
    if compact.contains(':') {
        let parts: Vec<i64> = compact
            .split(':')
            .map(|piece| piece.parse().ok())
            .collect::<Option<_>>()?;
        let secs = match parts.as_slice() {
            [min, sec] if *sec < 60 => min * 60 + sec,
            [hour, min, sec] if *min < 60 && *sec < 60 => hour * 3600 + min * 60 + sec,
            _ => return None,
        };
        return (secs > 0).then_some(secs * 1000);
    }
    if compact.chars().all(|c| c.is_ascii_digit()) {
        let minutes: i64 = compact.parse().ok()?;
        return (minutes > 0).then_some(minutes * 60_000);
    }
    let mut total = 0i64;
    let mut num = String::new();
    let mut chars = compact.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num.push(c);
            continue;
        }
        let mut unit = c.to_string();
        // 시간, min, sec, hr …
        while let Some(&n) = chars.peek() {
            if n.is_ascii_digit() || n == '.' {
                break;
            }
            unit.push(n);
            chars.next();
        }
        let v: f64 = num.parse().ok()?;
        num.clear();
        let ms = match unit.as_str() {
            "h" | "hr" | "hrs" | "hour" | "hours" | "시간" => 3_600_000.0,
            "m" | "min" | "mins" | "minute" | "minutes" | "분" => 60_000.0,
            "s" | "sec" | "secs" | "second" | "seconds" | "초" => 1000.0,
            _ => return None,
        };
        total += to_int::<i64>(v * ms);
    }
    if !num.is_empty() {
        return None;
    }
    (total > 0).then_some(total)
}

/// Keypad digits, right-aligned as h mm ss: `2530` → 25:30, `130000` → 1:30:00.
pub fn keypad_duration(digits: &str) -> i64 {
    let digit_values: Vec<i64> = digits
        .chars()
        .filter_map(|c| c.to_digit(10))
        .map(i64::from)
        .collect();
    let count = digit_values.len();
    let get = |from_end: usize| {
        if from_end < count {
            digit_values[count - 1 - from_end]
        } else {
            0
        }
    };
    let secs = get(0) + get(1) * 10;
    let mins = get(2) + get(3) * 10;
    let mut h = 0;
    for i in (4..count).rev() {
        h = h * 10 + get(i);
    }
    ((h * 3600) + mins * 60 + secs) * 1000
}

/// Keypad digits as a time of day: `0730`, `730` → 07:30; `7` → 07:00.
#[must_use]
pub fn keypad_time(digits: &str) -> Option<(u8, u8)> {
    time(digits)
}

/// Days of the week (0 = Monday): `mon-fri`, `weekdays`, `daily`,
/// `weekend`, `mon,wed`, `월-금`, `평일`, `주말`, `월,수,금`.
#[must_use]
pub fn days(s: &str) -> Option<Vec<u8>> {
    let t = s.trim().to_lowercase();
    match t.as_str() {
        "daily" | "everyday" | "every-day" | "all" | "매일" => return Some((0..7).collect()),
        "weekdays" | "weekday" | "평일" => return Some((0..5).collect()),
        "weekend" | "weekends" | "주말" => return Some(vec![5, 6]),
        _ => {}
    }
    let mut out = Vec::new();
    for part in t.split([',', ' ', '·']).filter(|p| !p.is_empty()) {
        if let Some((first, last)) = part.split_once('-') {
            let (first, last) = (weekday(first)?, weekday(last)?);
            let mut day = first;
            loop {
                out.push(day);
                if day == last {
                    break;
                }
                day = (day + 1) % 7;
            }
        } else {
            out.push(weekday(part)?);
        }
    }
    out.sort_unstable();
    out.dedup();
    (!out.is_empty()).then_some(out)
}

/// `mon`, `monday`, `월`, `월요일` → 0.
#[must_use]
pub fn weekday(s: &str) -> Option<u8> {
    let t = s.trim().to_lowercase();
    let en = ["mo", "tu", "we", "th", "fr", "sa", "su"];
    let ko = ["월", "화", "수", "목", "금", "토", "일"];
    if let Some(i) = ko.iter().position(|k| t == *k || t == format!("{k}요일")) {
        return Some(to_int::<u8>(i));
    }
    if t.len() >= 2 {
        return en.iter().position(|e| t.starts_with(e)).map(to_int::<u8>);
    }
    None
}

/// `2w`, `3d`, `2주`, `3일` → (days or weeks, n); true = weeks.
#[must_use]
pub fn every(s: &str) -> Option<(bool, u32)> {
    let t = s.trim().to_lowercase();
    let (num, weeks) = if let Some(n) = t.strip_suffix('w').or_else(|| t.strip_suffix('주')) {
        (n, true)
    } else {
        let n = t.strip_suffix('d').or_else(|| t.strip_suffix('일'))?;
        (n, false)
    };
    let n: u32 = num.trim().parse().ok()?;
    (n > 0).then_some((weeks, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        for (s, want) in [
            ("07:30", (7, 30)),
            ("7:30", (7, 30)),
            ("0730", (7, 30)),
            ("730", (7, 30)),
            ("7", (7, 0)),
            ("19", (19, 0)),
            ("7:30pm", (19, 30)),
            ("7pm", (19, 0)),
            ("12am", (0, 0)),
            ("12:15 PM", (12, 15)),
            ("오후 7시 30분", (19, 30)),
            ("오전 7시", (7, 0)),
            ("7시 반", (7, 30)),
            ("19시", (19, 0)),
        ] {
            assert_eq!(time(s), Some(want), "{s}");
        }
        for s in ["24:00", "7:60", "abc", "13pm", "", "12345"] {
            assert_eq!(time(s), None, "{s}");
        }
    }

    #[test]
    fn durations() {
        assert_eq!(duration("25m"), Some(1_500_000));
        assert_eq!(duration("1h30m"), Some(5_400_000));
        assert_eq!(duration("90s"), Some(90_000));
        assert_eq!(duration("1:30:00"), Some(5_400_000));
        assert_eq!(duration("25:30"), Some(1_530_000));
        assert_eq!(duration("25"), Some(1_500_000));
        assert_eq!(duration("1시간 30분"), Some(5_400_000));
        assert_eq!(duration("1.5h"), Some(5_400_000));
        assert_eq!(duration("0"), None);
        assert_eq!(duration("5x"), None);
        assert_eq!(keypad_duration("2530"), 1_530_000);
        assert_eq!(keypad_duration("13000"), 5_400_000);
        assert_eq!(keypad_duration("90"), 90_000);
    }

    #[test]
    fn day_lists() {
        assert_eq!(days("mon-fri"), Some(vec![0, 1, 2, 3, 4]));
        assert_eq!(days("평일"), Some(vec![0, 1, 2, 3, 4]));
        assert_eq!(days("weekend"), Some(vec![5, 6]));
        assert_eq!(days("mon,wed"), Some(vec![0, 2]));
        assert_eq!(days("월,수,금"), Some(vec![0, 2, 4]));
        assert_eq!(days("fri-mon"), Some(vec![0, 4, 5, 6]));
        assert_eq!(days("xyz"), None);
        assert_eq!(every("2w"), Some((true, 2)));
        assert_eq!(every("3일"), Some((false, 3)));
    }
}
