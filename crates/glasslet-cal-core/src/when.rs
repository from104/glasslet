//! Date and time words people type: "내일 3시", "다음주 금 오후 2시", "12/24",
//! "+3d", "tomorrow 2pm", lengths and ranges ("1시간", "3시~5시").
//!
//! One shared reader for Day's and Todo's quick add and the CLI's
//! `--at`/`--due`/`--for` (DAY-TODO-CONTRACT §6, §10.4). The result is a
//! civil value without a time zone; the caller adds the zone. Each result
//! carries the byte ranges of the words it used, so callers cut the title
//! the same way, and `ambiguous` with the other readings.
//!
//! The one rule for an hour with no 오전/오후 (§10.4): 1–6 o'clock is the
//! afternoon; any other hour is the nearest one still ahead.

use glasslet_num::to_int;
use std::ops::Range;

use crate::Date;

/// Now as a civil date and time of day (local wall clock).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Civil {
    pub date: Date,
    pub h: u8,
    pub m: u8,
}

/// A time of day.
pub type Hm = (u8, u8);

/// A date with an optional time, read from words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct When {
    pub date: Date,
    pub time: Option<Hm>,
    /// The date came from the words (not filled in from the time).
    pub date_given: bool,
    /// Byte ranges of the words used, in order.
    pub spans: Vec<Range<usize>>,
    /// Another reading was possible (`3시` = 03:00 or 15:00).
    pub ambiguous: bool,
    /// The other readings, best first.
    pub alts: Vec<(Date, Option<Hm>)>,
}

/// A length or a range read from words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpanKind {
    /// "1시간", "90분", "2h".
    Minutes(u32),
    /// "3시~5시", "14:00-16:00" (end after start; may pass midnight).
    Times(Hm, Hm),
    /// "12/24~12/26": both days included.
    Dates(Date, Date),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub kind: SpanKind,
    pub spans: Vec<Range<usize>>,
    pub ambiguous: bool,
}

/// One whitespace-separated word with its byte range.
#[derive(Clone, Copy, Debug)]
struct Word<'a> {
    s: &'a str,
    at: usize,
}

impl Word<'_> {
    fn range(&self) -> Range<usize> {
        self.at..self.at + self.s.len()
    }
}

/// Words outside quotes ("…" and '…' stay title text).
fn words(text: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut quote: Option<char> = None;
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        if c == '"' || c == '“' || c == '”' {
            if let Some(s) = start.take() {
                out.push(Word {
                    s: &text[s..i],
                    at: s,
                });
            }
            quote = Some(if c == '“' { '”' } else { c });
            continue;
        }
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push(Word {
                    s: &text[s..i],
                    at: s,
                });
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start
        && quote.is_none()
    {
        out.push(Word {
            s: &text[s..],
            at: s,
        });
    }
    out
}

/// A word without a trailing particle: "3시에" → "3시", "내일부터" → "내일".
fn bare(s: &str) -> &str {
    for suf in ["까지", "부터", "에는", "에", "엔"] {
        if let Some(b) = s.strip_suffix(suf)
            && !b.is_empty()
        {
            return b;
        }
    }
    s.trim_end_matches([',', '.'])
}

const KO_DAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
const EN_DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const EN_MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// A weekday word: "금요일", "금욜", "fri", "friday" (a lone "금" only after
/// 다음주/이번주, where it cannot be anything else).
fn weekday(s: &str, lone_ok: bool) -> Option<u8> {
    let l = s.to_lowercase();
    for (i, k) in KO_DAYS.iter().enumerate() {
        if l == format!("{k}요일") || l == format!("{k}욜") || (lone_ok && l == *k) {
            return Some(to_int::<u8>(i));
        }
    }
    for (i, e) in EN_DAYS.iter().enumerate() {
        if l.len() >= 3
            && l.starts_with(e)
            && (l.len() == 3
                || "monday tuesday wednesday thursday friday saturday sunday"
                    .split(' ')
                    .any(|f| f == l))
        {
            return Some(to_int::<u8>(i));
        }
    }
    None
}

fn num(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 4 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// A date in one word (relative to `today`).
fn date_word(s: &str, today: Date) -> Option<Date> {
    let l = s.to_lowercase();
    match l.as_str() {
        "오늘" | "today" => return Some(today),
        "내일" | "tomorrow" | "tmr" => return Some(today.add_days(1)),
        "모레" | "내일모레" => return Some(today.add_days(2)),
        "글피" => return Some(today.add_days(3)),
        "어제" | "yesterday" => return Some(today.add_days(-1)),
        _ => {}
    }
    // +3d, +2w, +1m
    if let Some(rest) = l.strip_prefix('+') {
        let (n, unit) = rest.split_at(
            rest.find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len()),
        );
        let n = i64::from(num(n)?);
        return match unit {
            "" | "d" | "일" => Some(today.add_days(n)),
            "w" | "주" => Some(today.add_days(7 * n)),
            "m" | "달" | "개월" => Some(today.add_months(to_int::<i32>(n))),
            _ => None,
        };
    }
    if let Some(d) = Date::parse(&l) {
        return Some(d);
    }
    // 12/24, 12.24 (this year, or next year when already past)
    for sep in ['/', '.'] {
        if let Some((a, b)) = l.split_once(sep) {
            let (m, d) = (num(a)?, num(b)?);
            return month_day(m, d, today);
        }
    }
    // 12월24일, 24일
    if let Some(rest) = l.strip_suffix('일') {
        if let Some((m, d)) = rest.split_once('월') {
            return month_day(num(m)?, num(d)?, today);
        }
        let d = num(rest).filter(|d| (1..=31).contains(d))?;
        let this = Date::new(today.y, today.m, to_int::<u8>(d));
        return match this {
            Some(x) if x >= today => Some(x),
            _ => {
                let n = today.add_months(1);
                Date::new(n.y, n.m, to_int::<u8>(d))
            }
        };
    }
    None
}

/// "dec", "december" (whole words only: "deck" is not December).
fn en_month(s: &str) -> Option<usize> {
    const FULL: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let l = s.to_lowercase();
    EN_MONTHS
        .iter()
        .position(|m| *m == l)
        .or_else(|| FULL.iter().position(|m| *m == l))
        .or_else(|| if l == "sept" { Some(8) } else { None })
}

fn month_day(m: u32, d: u32, today: Date) -> Option<Date> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let this = Date::new(today.y, to_int::<u8>(m), to_int::<u8>(d))?;
    if this >= today {
        Some(this)
    } else {
        Date::new(today.y + 1, to_int::<u8>(m), to_int::<u8>(d))
    }
}

/// A time read from words before the hour/minute rule: `hour` is 0–23 when
/// `pm`/`am` is known, else 1–12 with `free` set.
#[derive(Clone, Copy, Debug)]
struct RawTime {
    h: u8,
    m: u8,
    /// No 오전/오후, and the hour could be either.
    free: bool,
    /// Had its own am/pm (2pm): a 오전/오후 word before it does not apply.
    own: bool,
}

/// "오후", "pm" words that set the half of the day.
fn meridiem(s: &str) -> Option<bool> {
    match s.to_lowercase().as_str() {
        "오후" | "저녁" | "밤" | "낮" | "pm" | "p.m." => Some(true),
        "오전" | "아침" | "새벽" | "am" | "a.m." => Some(false),
        _ => None,
    }
}

/// A time in one word: 14:00, 3시, 3시30분, 3시반, 2pm, 2:30pm, 정오.
fn time_word(s: &str) -> Option<RawTime> {
    let l = s.to_lowercase();
    if l == "정오" || l == "noon" {
        return Some(RawTime {
            h: 12,
            m: 0,
            free: false,
            own: true,
        });
    }
    if l == "자정" || l == "midnight" {
        return Some(RawTime {
            h: 0,
            m: 0,
            free: false,
            own: true,
        });
    }
    let (l, pm) = if let Some(x) = l.strip_suffix("pm") {
        (x.to_string(), Some(true))
    } else if let Some(x) = l.strip_suffix("am") {
        (x.to_string(), Some(false))
    } else {
        (l, None)
    };
    let (h, m, padded) = if let Some((a, b)) = l.split_once(':') {
        let (h, m) = (num(a)?, num(b)?);
        if b.len() != 2 {
            return None;
        }
        (h, m, a.len() == 2)
    } else if let Some(rest) = l.strip_suffix('분') {
        let (a, b) = rest.split_once('시')?;
        (num(a)?, num(b)?, false)
    } else if let Some(rest) = l.strip_suffix("시반") {
        (num(rest)?, 30, false)
    } else if let Some(rest) = l.strip_suffix('시') {
        (num(rest)?, 0, false)
    } else if pm.is_some() {
        (num(&l)?, 0, false)
    } else {
        return None;
    };
    if h > 24 || m > 59 {
        return None;
    }
    let h = if h == 24 { 0 } else { to_int::<u8>(h) };
    match pm {
        Some(true) if (1..=12).contains(&h) => Some(RawTime {
            h: if h == 12 { 12 } else { h + 12 },
            m: to_int::<u8>(m),
            free: false,
            own: true,
        }),
        Some(false) if (1..=12).contains(&h) => Some(RawTime {
            h: if h == 12 { 0 } else { h },
            m: to_int::<u8>(m),
            free: false,
            own: true,
        }),
        Some(_) => None,
        None => Some(RawTime {
            h,
            m: to_int::<u8>(m),
            free: !padded && (1..=12).contains(&h) && h != 12,
            own: false,
        }),
    }
}

/// Applies the hour rule to a free hour: 1–6 → afternoon; else the nearest
/// one ahead of `now` (on `date`, which may be today). Returns the chosen
/// hour and the other one.
fn settle(t: RawTime, date: Option<Date>, now: Civil) -> (Hm, Option<Hm>) {
    if !t.free {
        return ((t.h, t.m), None);
    }
    let am = (t.h, t.m);
    let pm = (t.h + 12, t.m);
    if (1..=6).contains(&t.h) {
        return (pm, Some(am));
    }
    let today = date.is_none_or(|d| d == now.date);
    if today && am <= (now.h, now.m) && pm > (now.h, now.m) {
        (pm, Some(am))
    } else {
        (am, Some(pm))
    }
}

/// Reads a date and/or a time from `text` (see the module notes).
pub fn parse_when(text: &str, now: Civil) -> Option<When> {
    let ws = words(text);
    let mut spans: Vec<Range<usize>> = Vec::new();
    let mut date: Option<Date> = None;
    let mut time: Option<RawTime> = None;
    let mut half: Option<bool> = None;
    let mut i = 0;
    while i < ws.len() {
        let w = ws[i];
        let b = bare(w.s);
        let next = ws.get(i + 1).map(|n| bare(n.s));
        // Two words first.
        if date.is_none() {
            let week = match b {
                "다음주" | "담주" => Some(7),
                "이번주" => Some(0),
                "다다음주" => Some(14),
                _ if b.eq_ignore_ascii_case("next") => Some(7),
                _ if b.eq_ignore_ascii_case("this") => Some(0),
                _ => None,
            };
            if let (Some(off), Some(n)) = (week, next)
                && let Some(wd) = weekday(n, true)
            {
                let monday = now.date.add_days(-i64::from(now.date.weekday()));
                date = Some(monday.add_days(off + i64::from(wd)));
                spans.extend([w.range(), ws[i + 1].range()]);
                i += 2;
                continue;
            }
            // "3일 후", "2주 뒤", "in 3 days"
            if let Some(n) = next
                && matches!(n, "후" | "뒤" | "있다가")
                && let Some(d) = date_word(&format!("+{b}"), now.date)
            {
                date = Some(d);
                spans.extend([w.range(), ws[i + 1].range()]);
                i += 2;
                continue;
            }
            // "12월 24일", "dec 24"
            if let (Some(m), Some(n)) = (b.strip_suffix('월').and_then(num), next)
                && let Some(d) = n.strip_suffix('일').and_then(num)
                && let Some(x) = month_day(m, d, now.date)
            {
                date = Some(x);
                spans.extend([w.range(), ws[i + 1].range()]);
                i += 2;
                continue;
            }
            if let Some(mi) = en_month(b)
                && let Some(d) = next.and_then(num)
                && let Some(x) = month_day(to_int::<u32>(mi) + 1, d, now.date)
            {
                date = Some(x);
                spans.extend([w.range(), ws[i + 1].range()]);
                i += 2;
                continue;
            }
        }
        if time.is_none() {
            // "3시 30분"
            if let (Some(h), Some(n)) = (b.strip_suffix('시').and_then(num), next)
                && let Some(m) = n.strip_suffix('분').and_then(num)
                && h <= 24
                && m < 60
            {
                time = time_word(&format!("{h}시{m}분"));
                spans.extend([w.range(), ws[i + 1].range()]);
                i += 2;
                continue;
            }
        }
        if half.is_none()
            && time.is_none()
            && let Some(p) = meridiem(b)
            && next.and_then(time_word).is_some()
        {
            half = Some(p);
            spans.push(w.range());
            i += 1;
            continue;
        }
        if date.is_none() {
            if let Some(d) = date_word(b, now.date) {
                date = Some(d);
                spans.push(w.range());
                i += 1;
                continue;
            }
            if let Some(wd) = weekday(b, false) {
                let ahead = (i64::from(wd) - i64::from(now.date.weekday())).rem_euclid(7);
                date = Some(now.date.add_days(ahead));
                spans.push(w.range());
                i += 1;
                continue;
            }
        }
        if time.is_none()
            && let Some(t) = time_word(b)
        {
            time = Some(t);
            spans.push(w.range());
            i += 1;
            continue;
        }
        i += 1;
    }
    if date.is_none() && time.is_none() {
        return None;
    }
    // 오전/오후 before an hour without its own am/pm: 오전 12시 = 00:00,
    // 오후 03:00 = 15:00.
    if let (Some(p), Some(t)) = (half, time.as_mut())
        && !t.own
        && t.h <= 12
    {
        t.h = match (p, t.h) {
            (true, h) if h < 12 => h + 12,
            (false, 12) => 0,
            (_, h) => h,
        };
        t.free = false;
    }
    let (time, other) = match time {
        Some(t) => {
            let (a, b) = settle(t, date, now);
            (Some(a), b)
        }
        None => (None, None),
    };
    let date_given = date.is_some();
    let day = match (date, time) {
        (Some(d), _) => d,
        // Only a time: today when still ahead, else tomorrow.
        (None, Some(t)) => {
            if t > (now.h, now.m) {
                now.date
            } else {
                now.date.add_days(1)
            }
        }
        (None, None) => unreachable!(),
    };
    let alts = other
        .map(|o| {
            let d = if date_given || o > (now.h, now.m) {
                day
            } else {
                now.date.add_days(1)
            };
            vec![(d, Some(o))]
        })
        .unwrap_or_default();
    spans.sort_by_key(|r| r.start);
    Some(When {
        date: day,
        time,
        date_given,
        spans,
        ambiguous: !alts.is_empty(),
        alts,
    })
}

/// Minutes in one word: "1시간", "90분", "1시간30분", "2h", "30m", "1h30m".
fn minutes_word(s: &str) -> Option<u32> {
    let l = s.to_lowercase();
    let mut total = 0u32;
    let mut cur = String::new();
    let mut any = false;
    let mut rest = l.as_str();
    while !rest.is_empty() {
        let c = rest.chars().next()?;
        if c.is_ascii_digit() {
            cur.push(c);
            rest = &rest[1..];
            continue;
        }
        let n: u32 = cur.parse().ok().filter(|n| *n <= 100_000)?;
        cur.clear();
        let (mul, len) = if rest.starts_with("시간") {
            (60, "시간".len())
        } else if rest.starts_with("분") {
            (1, "분".len())
        } else if rest.starts_with("hours") {
            (60, 5)
        } else if rest.starts_with("hour") {
            (60, 4)
        } else if rest.starts_with("hr") {
            (60, 2)
        } else if rest.starts_with("min") {
            (1, if rest.starts_with("mins") { 4 } else { 3 })
        } else if rest.starts_with('h') {
            (60, 1)
        } else if rest.starts_with('m') {
            (1, 1)
        } else {
            return None;
        };
        total = total.checked_add(n.checked_mul(mul)?)?;
        any = true;
        rest = &rest[len..];
    }
    if !cur.is_empty() || !any || total == 0 {
        return None;
    }
    Some(total)
}

/// Reads a length ("1시간", "1시간 30분") or a range ("3시~5시", "14:00-16:00",
/// "12/24~12/26") from `text`.
#[must_use]
pub fn parse_span(text: &str, now: Civil) -> Option<Span> {
    let ws = words(text);
    for (i, w) in ws.iter().enumerate() {
        let b = bare(w.s);
        // A range in one word, or "A ~ B" in three.
        let (pair, used): (Option<(String, String)>, Vec<Range<usize>>) = if b == "~" {
            if i > 0 && i + 1 < ws.len() {
                (
                    Some((bare(ws[i - 1].s).to_string(), bare(ws[i + 1].s).to_string())),
                    vec![ws[i - 1].range(), w.range(), ws[i + 1].range()],
                )
            } else {
                (None, vec![])
            }
        } else if let Some((a, c)) = b.split_once('~') {
            if c.is_empty() {
                (
                    ws.get(i + 1)
                        .map(|n| (a.to_string(), bare(n.s).to_string())),
                    vec![
                        w.range(),
                        ws.get(i + 1).map(Word::range).unwrap_or(w.range()),
                    ],
                )
            } else {
                (Some((a.to_string(), c.to_string())), vec![w.range()])
            }
        } else if b == "~" && i > 0 && i + 1 < ws.len() {
            (
                Some((bare(ws[i - 1].s).to_string(), bare(ws[i + 1].s).to_string())),
                vec![ws[i - 1].range(), w.range(), ws[i + 1].range()],
            )
        } else if let Some((a, c)) = b
            .split_once('-')
            .filter(|(a, c)| a.contains(':') && c.contains(':'))
        {
            (Some((a.to_string(), c.to_string())), vec![w.range()])
        } else {
            (None, vec![])
        };
        if let Some((a, c)) = pair {
            // 오전/오후 right before the range: "오후 3시~5시".
            let half = if i > 0 && b != "~" {
                meridiem(bare(ws[i - 1].s))
            } else if i > 1 {
                meridiem(bare(ws[i - 2].s))
            } else {
                None
            };
            let (a, c) = match half {
                Some(p) => (format!("{a}{}", if p { "pm" } else { "am" }), c),
                None => (a, c),
            };
            let used = if half.is_some() {
                std::iter::once(if b == "~" {
                    ws[i - 2].range()
                } else {
                    ws[i - 1].range()
                })
                .chain(used)
                .collect()
            } else {
                used
            };
            let x = time_word(&a)
                .or_else(|| time_word(a.trim_end_matches("pm").trim_end_matches("am")));
            if let (Some(x), Some(y)) = (x, time_word(&c)) {
                let (s, _) = settle(x, None, Civil { h: 0, m: 0, ..now });
                let s = if x.free && (1..=6).contains(&x.h) {
                    s
                } else if x.free {
                    (x.h, x.m)
                } else {
                    s
                };
                let mut e = (y.h, y.m);
                // The end follows the start's half of the day: 3시~5시 = 15–17.
                if y.free && s.0 >= 12 && e.0 < 12 {
                    e.0 += 12;
                }
                if e <= s && e.0 < 12 && y.free {
                    e.0 += 12;
                }
                return Some(Span {
                    kind: SpanKind::Times(s, e),
                    spans: used,
                    ambiguous: x.free || y.free,
                });
            }
            if let (Some(x), Some(y)) = (date_word(&a, now.date), date_word(&c, now.date)) {
                let y = if y < x {
                    Date::new(y.y + 1, y.m, y.d).unwrap_or(y)
                } else {
                    y
                };
                return Some(Span {
                    kind: SpanKind::Dates(x, y),
                    spans: used,
                    ambiguous: false,
                });
            }
            // "12/24~26": the end is a day of the same month.
            if let (Some(x), Some(d)) = (date_word(&a, now.date), num(c.trim_end_matches('일')))
                && let Some(y) = Date::new(x.y, x.m, to_int::<u8>(d)).filter(|y| *y >= x)
            {
                return Some(Span {
                    kind: SpanKind::Dates(x, y),
                    spans: used,
                    ambiguous: false,
                });
            }
        }
        if let Some(m) = minutes_word(b) {
            // "1시간 30분"
            if let Some(n) = ws.get(i + 1)
                && let Some(m2) = minutes_word(bare(n.s))
                    .filter(|_| bare(n.s).ends_with('분') || bare(n.s).ends_with('m'))
                && m % 60 == 0
            {
                return Some(Span {
                    kind: SpanKind::Minutes(m.checked_add(m2)?),
                    spans: vec![w.range(), n.range()],
                    ambiguous: false,
                });
            }
            return Some(Span {
                kind: SpanKind::Minutes(m),
                spans: vec![w.range()],
                ambiguous: false,
            });
        }
    }
    None
}

/// "오늘", "내일", "3일 후", "2일 지남" (en: "today", "in 3 days", "2 days ago").
#[must_use]
pub fn relative(date: Date, today: Date, lang: &str) -> String {
    let n = date.days() - today.days();
    let ko = lang == "ko";
    match (n, ko) {
        (0, true) => "오늘".into(),
        (1, true) => "내일".into(),
        (2, true) => "모레".into(),
        (-1, true) => "어제".into(),
        (n, true) if n > 0 => format!("{n}일 후"),
        (n, true) => format!("{}일 지남", -n),
        (0, false) => "today".into(),
        (1, false) => "tomorrow".into(),
        (-1, false) => "yesterday".into(),
        (n, false) if n > 0 => format!("in {n} days"),
        (n, false) => format!("{} days ago", -n),
    }
}

/// The text left after cutting `spans` out, with spaces tidied.
#[must_use]
pub fn cut(text: &str, spans: &[Range<usize>]) -> String {
    let mut out = String::new();
    let mut last = 0;
    let mut sorted: Vec<&Range<usize>> = spans.iter().collect();
    sorted.sort_by_key(|r| r.start);
    for r in sorted {
        if r.start >= last {
            out.push_str(&text[last..r.start]);
            last = r.end;
        }
    }
    out.push_str(&text[last..]);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }
    // 2026-12-03 is a Thursday.
    fn now(h: u8, m: u8) -> Civil {
        Civil {
            date: d("2026-12-03"),
            h,
            m,
        }
    }
    fn w(t: &str, n: Civil) -> When {
        parse_when(t, n).unwrap_or_else(|| panic!("no parse: {t}"))
    }

    #[test]
    fn days_and_times() {
        let x = w("내일 3시 회의", now(10, 0));
        assert_eq!((x.date, x.time), (d("2026-12-04"), Some((15, 0))));
        assert!(x.ambiguous);
        assert_eq!(x.alts, vec![(d("2026-12-04"), Some((3, 0)))]);
        assert_eq!(cut("내일 3시 회의", &x.spans), "회의");

        let x = w("오후 2시 치과", now(10, 0));
        assert_eq!(x.time, Some((14, 0)));
        assert!(!x.ambiguous);
        assert_eq!(x.date, d("2026-12-03"));

        let x = w("모레 14:30", now(10, 0));
        assert_eq!((x.date, x.time), (d("2026-12-05"), Some((14, 30))));
        let x = w("오늘 3시반", now(10, 0));
        assert_eq!(x.time, Some((15, 30)));
        let x = w("3시 30분에 전화", now(10, 0));
        assert_eq!(x.time, Some((15, 30)));
        assert_eq!(cut("3시 30분에 전화", &x.spans), "전화");
        let x = w("tomorrow 2pm lunch", now(10, 0));
        assert_eq!((x.date, x.time), (d("2026-12-04"), Some((14, 0))));
        let x = w("정오", now(13, 0));
        assert_eq!((x.date, x.time), (d("2026-12-04"), Some((12, 0))));
    }

    #[test]
    fn hour_rule() {
        // 9시 at 10:00 today → 21:00 (nearest ahead), at 08:00 → 09:00.
        assert_eq!(w("9시", now(10, 0)).time, Some((21, 0)));
        assert_eq!(w("9시", now(8, 0)).time, Some((9, 0)));
        // 9시 at 22:00: tomorrow 09:00.
        let x = w("9시", now(22, 0));
        assert_eq!((x.date, x.time), (d("2026-12-04"), Some((9, 0))));
        // On a named day: morning, with the evening as the other reading.
        let x = w("금요일 9시", now(10, 0));
        assert_eq!((x.date, x.time), (d("2026-12-04"), Some((9, 0))));
        assert!(x.ambiguous);
        // 24-hour and padded hours are not ambiguous.
        assert!(!w("09:00", now(8, 0)).ambiguous);
        assert!(!w("15시", now(8, 0)).ambiguous);
        // 오전 3시 is 3 in the morning.
        assert_eq!(w("내일 오전 3시", now(8, 0)).time, Some((3, 0)));
    }

    #[test]
    fn dates() {
        let n = now(10, 0);
        assert_eq!(w("12/24 파티", n).date, d("2026-12-24"));
        assert_eq!(w("1/5", n).date, d("2027-01-05"));
        assert_eq!(w("12월 24일", n).date, d("2026-12-24"));
        assert_eq!(w("12월24일", n).date, d("2026-12-24"));
        assert_eq!(w("2027-03-01", n).date, d("2027-03-01"));
        assert_eq!(w("1일", n).date, d("2027-01-01"));
        assert_eq!(w("+3d", n).date, d("2026-12-06"));
        assert_eq!(w("+2w", n).date, d("2026-12-17"));
        assert_eq!(w("3일 후", n).date, d("2026-12-06"));
        assert_eq!(w("dec 25", n).date, d("2026-12-25"));
        // Thursday: 금요일 is tomorrow, 목요일 today, 다음주 월 is 12-07.
        assert_eq!(w("금요일", n).date, d("2026-12-04"));
        assert_eq!(w("목요일", n).date, d("2026-12-03"));
        assert_eq!(w("다음주 월", n).date, d("2026-12-07"));
        assert_eq!(w("이번주 토", n).date, d("2026-12-05"));
        assert_eq!(w("next fri", n).date, d("2026-12-11"));
        let x = w("내일", n);
        assert_eq!(x.time, None);
        assert!(x.date_given);
    }

    #[test]
    fn meridiem_words_and_bad_numbers() {
        let n = now(10, 0);
        assert_eq!(w("오전 12시", n).time, Some((0, 0)));
        assert_eq!(w("오후 03:00", n).time, Some((15, 0)));
        assert_eq!(w("오전 2pm", n).time, Some((14, 0)));
        assert!(parse_when("market 5", n).is_none());
        assert!(parse_when("deck 12", n).is_none());
        assert!(parse_when("257/258", n).is_none());
        assert!(parse_when("260일", n).is_none());
        assert_eq!(
            parse_span("오전 9시~11시", n).unwrap().kind,
            SpanKind::Times((9, 0), (11, 0))
        );
        assert_eq!(
            parse_span("오후 3시~5시", n).unwrap().kind,
            SpanKind::Times((15, 0), (17, 0))
        );
        assert!(parse_span("100000000시간", n).is_none());
    }

    #[test]
    fn quotes_and_nothing() {
        assert!(parse_when("\"내일\" 쓰기", now(10, 0)).is_none());
        assert!(parse_when("회의", now(10, 0)).is_none());
        // A lone 월 is not Monday (it would eat 월례 회의 etc.).
        assert!(parse_when("월 보고", now(10, 0)).is_none());
    }

    #[test]
    fn spans() {
        let n = now(10, 0);
        let s = |t: &str| parse_span(t, n).unwrap().kind;
        assert_eq!(s("1시간"), SpanKind::Minutes(60));
        assert_eq!(s("90분"), SpanKind::Minutes(90));
        assert_eq!(s("1시간30분"), SpanKind::Minutes(90));
        assert_eq!(s("1시간 30분 회의"), SpanKind::Minutes(90));
        assert_eq!(s("2h"), SpanKind::Minutes(120));
        assert_eq!(s("1h30m"), SpanKind::Minutes(90));
        assert_eq!(s("3시~5시"), SpanKind::Times((15, 0), (17, 0)));
        assert_eq!(s("14:00-16:30"), SpanKind::Times((14, 0), (16, 30)));
        assert_eq!(s("10시~12시"), SpanKind::Times((10, 0), (12, 0)));
        assert_eq!(s("11시~1시"), SpanKind::Times((11, 0), (13, 0)));
        assert_eq!(
            s("12/24~12/26"),
            SpanKind::Dates(d("2026-12-24"), d("2026-12-26"))
        );
        assert_eq!(
            s("12/24~26"),
            SpanKind::Dates(d("2026-12-24"), d("2026-12-26"))
        );
        assert_eq!(s("3시 ~ 5시"), SpanKind::Times((15, 0), (17, 0)));
        assert!(parse_span("회의", n).is_none());
        assert!(parse_span("3시", n).is_none());
    }

    #[test]
    fn relative_words() {
        let t = d("2026-12-03");
        assert_eq!(relative(t, t, "ko"), "오늘");
        assert_eq!(relative(d("2026-12-06"), t, "ko"), "3일 후");
        assert_eq!(relative(d("2026-12-01"), t, "ko"), "2일 지남");
        assert_eq!(relative(d("2026-12-04"), t, "en"), "tomorrow");
    }
}
