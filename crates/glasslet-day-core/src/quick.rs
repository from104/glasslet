//! Quick add: one line → an event (DAY-DESIGN §4, CONTRACT §6).
//!
//! "내일 3시 회의 1시간 @업무 #주간" → 내일 15:00–16:00 "회의", calendar
//! 업무, tag 주간. Dates and times use cal-core's shared readers; `@name`
//! picks a calendar, `#word` adds a tag; text in quotes is never read.

use std::ops::Range;

use glasslet_cal_core::Date;
use glasslet_cal_core::when::{Civil, Hm, SpanKind, cut, parse_span, parse_when};

use crate::event::Moment;
use crate::time::Wall;

/// What the line does not say.
#[derive(Clone, Copy, Debug)]
pub struct Defaults {
    /// The chosen day.
    pub date: Date,
    /// The chosen time (a grid slot), if any.
    pub time: Option<Hm>,
    /// Length of a timed event without one, in minutes.
    pub minutes: u32,
}

/// One part read from the line (a chip under the input).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chip {
    When,
    Span,
    Cal(String),
    Tag(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quick {
    pub title: String,
    pub start: Moment,
    /// Exclusive.
    pub end: Moment,
    /// The `@name` asked for (resolved by the caller).
    pub cal: Option<String>,
    pub tags: Vec<String>,
    /// Parts read, with their byte ranges in the line.
    pub chips: Vec<(Chip, Vec<Range<usize>>)>,
    pub ambiguous: bool,
    /// Other starts for an ambiguous time.
    pub alts: Vec<Moment>,
}

/// Minutes in "10", "10m", "1h", "2d", "1w", "1시간", "30분".
#[must_use]
pub fn minutes(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Ok(n) = s.parse::<i64>() {
        return Some(n).filter(|m| m.abs() <= 3660 * 1440);
    }
    if let Some(n) = s
        .strip_suffix('d')
        .or_else(|| s.strip_suffix('일'))
        .and_then(|n| n.parse::<i64>().ok())
    {
        return n.checked_mul(1440).filter(|m| m.abs() <= 3660 * 1440);
    }
    if let Some(n) = s
        .strip_suffix('w')
        .or_else(|| s.strip_suffix('주'))
        .and_then(|n| n.parse::<i64>().ok())
    {
        return n.checked_mul(7 * 1440).filter(|m| m.abs() <= 3660 * 1440);
    }
    let now = Civil {
        date: Date {
            y: 2000,
            m: 1,
            d: 1,
        },
        h: 0,
        m: 0,
    };
    match parse_span(s, now)?.kind {
        SpanKind::Minutes(m) => Some(i64::from(m)),
        _ => None,
    }
}

/// `@name` and `#tag` words outside quotes, with their ranges.
fn marks(text: &str) -> Vec<(char, String, Range<usize>)> {
    let mut out = Vec::new();
    let mut quote = false;
    let mut i = 0;
    let b = text.as_bytes();
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            quote = !quote;
            i += 1;
            continue;
        }
        if !quote && (c == b'@' || c == b'#') && (i == 0 || b[i - 1].is_ascii_whitespace()) {
            let start = i;
            let mut j = i + 1;
            while j < b.len() && !b[j].is_ascii_whitespace() {
                j += 1;
            }
            if j > i + 1 {
                out.push((c as char, text[i + 1..j].to_string(), start..j));
            }
            i = j;
            continue;
        }
        i += 1;
    }
    out
}

/// Blank out byte ranges with spaces (offsets stay the same).
fn blank(text: &str, ranges: &[Range<usize>]) -> String {
    let mut s = text.as_bytes().to_vec();
    for r in ranges {
        for b in &mut s[r.clone()] {
            *b = b' ';
        }
    }
    String::from_utf8(s).unwrap_or_default()
}

/// Reads a quick-add line.
#[must_use]
pub fn parse(text: &str, now: Civil, defaults: &Defaults) -> Quick {
    let mut chips = Vec::new();
    let mut used: Vec<Range<usize>> = Vec::new();
    let mut cal = None;
    let mut tags = Vec::new();
    for (kind, name, range) in marks(text) {
        if kind == '@' && cal.is_none() {
            cal = Some(name.clone());
            chips.push((Chip::Cal(name), vec![range.clone()]));
            used.push(range);
        } else if kind == '#' {
            tags.push(name.clone());
            chips.push((Chip::Tag(name), vec![range.clone()]));
            used.push(range);
        }
    }
    let span = parse_span(&blank(text, &used), now);
    if let Some(s) = &span {
        used.extend(s.spans.iter().cloned());
        chips.push((Chip::Span, s.spans.clone()));
    }
    let when = parse_when(&blank(text, &used), now);
    if let Some(w) = &when {
        used.extend(w.spans.iter().cloned());
        chips.push((Chip::When, w.spans.clone()));
    }
    // A time alone on today's page: the reader's "nearest ahead" day (3시 at
    // 18:00 is tomorrow); on another chosen day, that day.
    let date = when
        .as_ref()
        .filter(|w| w.date_given || (w.time.is_some() && defaults.date == now.date))
        .map_or(defaults.date, |w| w.date);
    let time =
        when.as_ref()
            .and_then(|w| w.time)
            .or(if when.as_ref().is_some_and(|w| w.date_given) {
                None
            } else {
                defaults.time
            });
    let len = |m: u32| i64::from(m) * 60;
    let (start, end) = match span.as_ref().map(|s| &s.kind) {
        Some(SpanKind::Dates(a, b)) => (Moment::Day(*a), Moment::Day(b.add_days(1))),
        Some(SpanKind::Times(s, e)) => {
            let a = Wall::new(date, s.0, s.1);
            let mut b = Wall::new(date, e.0, e.1);
            if b <= a {
                b = Wall::new(date.add_days(1), e.0, e.1);
            }
            (Moment::At(a), Moment::At(b))
        }
        Some(SpanKind::Minutes(m)) => match time {
            Some(t) => {
                let a = Wall::new(date, t.0, t.1);
                (Moment::At(a), Moment::At(a.add_secs(len(*m))))
            }
            // A length of whole days without a time: all-day.
            None => (
                Moment::Day(date),
                Moment::Day(date.add_days(i64::from(*m / 1440).max(1))),
            ),
        },
        None => match time {
            Some(t) => {
                let a = Wall::new(date, t.0, t.1);
                (Moment::At(a), Moment::At(a.add_secs(len(defaults.minutes))))
            }
            None => (Moment::Day(date), Moment::Day(date.add_days(1))),
        },
    };
    let ambiguous =
        when.as_ref().is_some_and(|w| w.ambiguous) || span.as_ref().is_some_and(|s| s.ambiguous);
    let alts = when
        .as_ref()
        .map(|w| {
            w.alts
                .iter()
                .filter_map(|(dt, t)| {
                    t.map(|t| {
                        Moment::At(Wall::new(
                            if w.date_given || defaults.date == now.date {
                                *dt
                            } else {
                                date
                            },
                            t.0,
                            t.1,
                        ))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let title = cut(text, &used).replace('"', "").trim().to_string();
    Quick {
        title,
        start,
        end,
        cal,
        tags,
        chips,
        ambiguous,
        alts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }
    fn now() -> Civil {
        Civil {
            date: d("2026-12-03"),
            h: 10,
            m: 0,
        }
    }
    fn def() -> Defaults {
        Defaults {
            date: d("2026-12-03"),
            time: None,
            minutes: 60,
        }
    }
    fn at(day: &str, h: u8, m: u8) -> Moment {
        Moment::At(Wall::new(d(day), h, m))
    }

    #[test]
    fn full_line() {
        let q = parse("내일 3시 회의 1시간 @업무 #주간", now(), &def());
        assert_eq!(q.title, "회의");
        assert_eq!(q.start, at("2026-12-04", 15, 0));
        assert_eq!(q.end, at("2026-12-04", 16, 0));
        assert_eq!(q.cal.as_deref(), Some("업무"));
        assert_eq!(q.tags, vec!["주간"]);
        assert!(q.ambiguous);
        assert_eq!(q.alts, vec![at("2026-12-04", 3, 0)]);
    }

    #[test]
    fn shapes() {
        let q = parse("12/24~12/26 여행", now(), &def());
        assert_eq!(
            (q.start, q.end),
            (Moment::Day(d("2026-12-24")), Moment::Day(d("2026-12-27")))
        );
        assert_eq!(q.title, "여행");
        let q = parse("금요일 3시~5시 세미나", now(), &def());
        assert_eq!(
            (q.start, q.end),
            (at("2026-12-04", 15, 0), at("2026-12-04", 17, 0))
        );
        let q = parse("치과", now(), &def());
        assert_eq!(
            (q.start, q.end),
            (Moment::Day(d("2026-12-03")), Moment::Day(d("2026-12-04")))
        );
        let q = parse(
            "점심",
            now(),
            &Defaults {
                time: Some((12, 30)),
                ..def()
            },
        );
        assert_eq!(
            (q.start, q.end),
            (at("2026-12-03", 12, 30), at("2026-12-03", 13, 30))
        );
        // A time alone goes on the chosen day.
        let q = parse(
            "14:00 통화",
            now(),
            &Defaults {
                date: d("2026-12-10"),
                ..def()
            },
        );
        assert_eq!(q.start, at("2026-12-10", 14, 0));
        let q = parse("\"내일\" 쓰기 #글", now(), &def());
        assert_eq!(q.title, "내일 쓰기");
        assert_eq!(q.start, Moment::Day(d("2026-12-03")));
    }

    #[test]
    fn a_passed_hour_today_is_tomorrow() {
        let q = parse(
            "3시 회의",
            Civil {
                date: d("2026-12-03"),
                h: 18,
                m: 0,
            },
            &def(),
        );
        assert_eq!(q.start, at("2026-12-04", 15, 0));
        let q = parse("오후 3시~5시 회의", now(), &def());
        assert_eq!(
            (q.start, q.end),
            (at("2026-12-03", 15, 0), at("2026-12-03", 17, 0))
        );
        assert_eq!(q.title, "회의");
    }

    #[test]
    fn minute_words() {
        assert_eq!(minutes("10"), Some(10));
        assert_eq!(minutes("1h"), Some(60));
        assert_eq!(minutes("2d"), Some(2880));
        assert_eq!(minutes("1시간"), Some(60));
        assert_eq!(minutes("x"), None);
    }
}
