//! Short repeat phrases in Korean and English for [`Rule::describe`].
//!
//! The phrase uses only the rule, not its start date, so a rule without
//! BY* parts reads as just its period ("매월" / "Monthly").

use crate::rule::{Freq, LeapMode, Rule};
use glasslet_num::to_index;

const KO_DAY: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
const EN_DAY: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const EN_DAY_LONG: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const EN_MONTH: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];
const KO_NTH: [&str; 5] = ["첫째", "둘째", "셋째", "넷째", "다섯째"];

pub(crate) fn describe(r: &Rule, lang: &str) -> String {
    let ko = lang == "ko";
    let mut s = if ko { korean(r) } else { english(r) };
    if let Some(u) = r.until {
        s += &if ko {
            format!(", {u}까지")
        } else {
            format!(", until {u}")
        };
    }
    if let Some(c) = r.count {
        s += &if ko {
            format!(", {c}번")
        } else if c == 1 {
            ", once".to_string()
        } else {
            format!(", {c} times")
        };
    }
    s
}

fn interval(r: &Rule) -> u32 {
    r.interval.max(1)
}

/// Sorted, unique weekdays of BYDAY.
fn weekdays(r: &Rule) -> Vec<u8> {
    let mut v: Vec<u8> = r.by_day.iter().map(|&(_, w)| w % 7).collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn en_ordinal(n: i32) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn ko_nth(n: i8) -> String {
    match n {
        -1 => "마지막".into(),
        1..=5 => KO_NTH[to_index(n) - 1].into(),
        n if n < 0 => format!("끝에서 {}번째", -n),
        n => format!("{n}번째"),
    }
}

fn en_nth(n: i8) -> String {
    match n {
        -1 => "last".into(),
        n if n < 0 => format!("{} to last", en_ordinal(-i32::from(n))),
        n => en_ordinal(i32::from(n)),
    }
}

fn ko_by_day(r: &Rule) -> String {
    let parts: Vec<String> = r
        .by_day
        .iter()
        .map(|&(n, w)| {
            let day = format!("{}요일", KO_DAY[usize::from(w % 7)]);
            if n == 0 {
                format!("매주 {day}")
            } else {
                format!("{} {day}", ko_nth(n))
            }
        })
        .collect();
    parts.join("·")
}

fn en_by_day(r: &Rule) -> String {
    let parts: Vec<String> = r
        .by_day
        .iter()
        .map(|&(n, w)| {
            let day = EN_DAY_LONG[usize::from(w % 7)];
            if n == 0 {
                format!("every {day}")
            } else {
                format!("the {} {day}", en_nth(n))
            }
        })
        .collect();
    en_list(&parts)
}

fn en_list(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [a] => a.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

fn ko_month_days(r: &Rule) -> String {
    let parts: Vec<String> = r
        .by_month_day
        .iter()
        .map(|&d| match d {
            -1 => "말일".to_string(),
            d if d < 0 => format!("말일 {}일 전", -d - 1),
            d => format!("{d}일"),
        })
        .collect();
    parts.join("·")
}

fn en_month_days(r: &Rule) -> String {
    let parts: Vec<String> = r
        .by_month_day
        .iter()
        .map(|&d| match d {
            -1 => "the last day".to_string(),
            d if d < 0 => format!("the {} to last day", en_ordinal(-i32::from(d))),
            d => format!("the {}", en_ordinal(i32::from(d))),
        })
        .collect();
    en_list(&parts)
}

fn ko_weekday_set(days: &[u8]) -> String {
    match days {
        [0, 1, 2, 3, 4] => "평일".into(),
        [5, 6] => "주말".into(),
        _ => days
            .iter()
            .map(|&w| KO_DAY[usize::from(w)])
            .collect::<Vec<_>>()
            .join("·"),
    }
}

fn en_weekday_set(days: &[u8]) -> Option<String> {
    match days {
        [0, 1, 2, 3, 4] => None,
        [5, 6] => None,
        _ => Some(
            days.iter()
                .map(|&w| EN_DAY[usize::from(w)])
                .collect::<Vec<_>>()
                .join(", "),
        ),
    }
}

fn korean(r: &Rule) -> String {
    let n = interval(r);
    if let Some(l) = &r.lunar {
        let leap = if l.leap == LeapMode::Both {
            " (윤달 포함)"
        } else {
            ""
        };
        return match (r.freq, l.month) {
            (Freq::Yearly, Some(m)) if n == 1 => format!("음력 매년 {m}.{}{leap}", l.day),
            (Freq::Yearly, Some(m)) => format!("음력 {n}년마다 {m}.{}{leap}", l.day),
            (Freq::Yearly, None) if n == 1 => format!("음력 매년 {}일{leap}", l.day),
            (Freq::Yearly, None) => format!("음력 {n}년마다 {}일{leap}", l.day),
            _ if n == 1 => format!("음력 매월 {}일{leap}", l.day),
            _ => format!("음력 {n}개월마다 {}일{leap}", l.day),
        };
    }
    match r.freq {
        Freq::Daily if n == 1 => "매일".into(),
        Freq::Daily => format!("{n}일마다"),
        Freq::Weekly => {
            let days = weekdays(r);
            match (n, days.len()) {
                (1, 7) => "매일".into(),
                (1, 0) => "매주".into(),
                (1, 1) => format!("매주 {}요일", KO_DAY[usize::from(days[0])]),
                (1, _) => ko_weekday_set(&days),
                (_, 0) => format!("{n}주마다"),
                _ => format!("{n}주마다 {}", ko_weekday_set(&days)),
            }
        }
        Freq::Monthly => {
            let head = if n == 1 {
                "매월".to_string()
            } else {
                format!("{n}개월마다")
            };
            if !r.by_month_day.is_empty() {
                format!("{head} {}", ko_month_days(r))
            } else if !r.by_day.is_empty() {
                format!("{head} {}", ko_by_day(r))
            } else {
                head
            }
        }
        Freq::Yearly => {
            let head = if n == 1 {
                "매년".to_string()
            } else {
                format!("{n}년마다")
            };
            let months = r
                .by_month
                .iter()
                .map(|m| format!("{m}월"))
                .collect::<Vec<_>>()
                .join("·");
            let what = if !r.by_month_day.is_empty() {
                ko_month_days(r)
            } else if !r.by_day.is_empty() {
                ko_by_day(r)
            } else {
                String::new()
            };
            [head, months, what]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        }
    }
}

fn english(r: &Rule) -> String {
    let n = interval(r);
    if let Some(l) = &r.lunar {
        let leap = if l.leap == LeapMode::Both {
            " (incl. leap month)"
        } else {
            ""
        };
        return match (r.freq, l.month) {
            (Freq::Yearly, Some(m)) if n == 1 => format!("Lunar yearly {m}.{}{leap}", l.day),
            (Freq::Yearly, Some(m)) => format!("Lunar every {n} years {m}.{}{leap}", l.day),
            (Freq::Yearly, None) if n == 1 => {
                format!("Lunar yearly on the {}{leap}", en_ordinal(l.day.into()))
            }
            (Freq::Yearly, None) => format!(
                "Lunar every {n} years on the {}{leap}",
                en_ordinal(l.day.into())
            ),
            _ if n == 1 => format!("Lunar monthly on the {}{leap}", en_ordinal(l.day.into())),
            _ => format!(
                "Lunar every {n} months on the {}{leap}",
                en_ordinal(l.day.into())
            ),
        };
    }
    match r.freq {
        Freq::Daily if n == 1 => "Every day".into(),
        Freq::Daily => format!("Every {n} days"),
        Freq::Weekly => {
            let days = weekdays(r);
            let set = en_weekday_set(&days);
            match (n, days.len()) {
                (1, 7) => "Every day".into(),
                (1, 0) => "Weekly".into(),
                (1, 1) => format!("Every {}", EN_DAY_LONG[usize::from(days[0])]),
                (1, _) => set.unwrap_or_else(|| {
                    if days[0] == 0 {
                        "Weekdays".into()
                    } else {
                        "Weekends".into()
                    }
                }),
                (_, 0) => format!("Every {n} weeks"),
                _ => {
                    let set = set.unwrap_or_else(|| {
                        if days[0] == 0 {
                            "weekdays".into()
                        } else {
                            "weekends".into()
                        }
                    });
                    format!("Every {n} weeks on {set}")
                }
            }
        }
        Freq::Monthly => {
            let head = if n == 1 {
                "Monthly".to_string()
            } else {
                format!("Every {n} months")
            };
            if !r.by_month_day.is_empty() {
                format!("{head} on {}", en_month_days(r))
            } else if !r.by_day.is_empty() {
                format!("{head} on {}", en_by_day(r))
            } else {
                head
            }
        }
        Freq::Yearly => {
            let head = if n == 1 {
                "Yearly".to_string()
            } else {
                format!("Every {n} years")
            };
            let months: Vec<&str> = r
                .by_month
                .iter()
                .map(|&m| EN_MONTH[usize::from(m.clamp(1, 12)) - 1])
                .collect();
            let months = months.join(", ");
            if !r.by_month_day.is_empty()
                && r.by_month.len() == 1
                && r.by_month_day.iter().all(|&d| d > 0)
            {
                let days: Vec<String> = r
                    .by_month_day
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect();
                format!("{head} on {months} {}", days.join(", "))
            } else if !r.by_month_day.is_empty() {
                let of = if months.is_empty() {
                    String::new()
                } else {
                    format!(" of {months}")
                };
                format!("{head} on {}{of}", en_month_days(r))
            } else if !r.by_day.is_empty() {
                let of = if months.is_empty() {
                    String::new()
                } else {
                    format!(" of {months}")
                };
                format!("{head} on {}{of}", en_by_day(r))
            } else if !months.is_empty() {
                format!("{head} in {months}")
            } else {
                head
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::rule::{LeapMode, Rule};

    fn both(r: &Rule) -> (String, String) {
        (r.describe("ko"), r.describe("en"))
    }
    fn p(s: &str) -> Rule {
        Rule::parse(s).unwrap()
    }

    #[test]
    fn spec_phrases() {
        let cases: [(Rule, &str, &str); 13] = [
            (Rule::daily(), "매일", "Every day"),
            (Rule::weekly(&[0, 1, 2, 3, 4]), "평일", "Weekdays"),
            (Rule::weekly(&[5, 6]), "주말", "Weekends"),
            (Rule::weekly(&[0, 2, 4]), "월·수·금", "Mon, Wed, Fri"),
            (
                p("FREQ=WEEKLY;INTERVAL=2;BYDAY=TU"),
                "2주마다 화",
                "Every 2 weeks on Tue",
            ),
            (
                p("FREQ=MONTHLY;BYMONTHDAY=15"),
                "매월 15일",
                "Monthly on the 15th",
            ),
            (
                p("FREQ=MONTHLY;BYMONTHDAY=-1"),
                "매월 말일",
                "Monthly on the last day",
            ),
            (
                p("FREQ=MONTHLY;BYDAY=-1FR"),
                "매월 마지막 금요일",
                "Monthly on the last Friday",
            ),
            (
                p("FREQ=MONTHLY;BYDAY=3TU"),
                "매월 셋째 화요일",
                "Monthly on the 3rd Tuesday",
            ),
            (
                p("FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=15"),
                "매년 3월 15일",
                "Yearly on Mar 15",
            ),
            (
                Rule::lunar_yearly(3, 15, LeapMode::Normal),
                "음력 매년 3.15",
                "Lunar yearly 3.15",
            ),
            (
                Rule::lunar_monthly(15, LeapMode::Normal),
                "음력 매월 15일",
                "Lunar monthly on the 15th",
            ),
            (p("FREQ=DAILY;INTERVAL=3"), "3일마다", "Every 3 days"),
        ];
        for (r, ko, en) in cases {
            assert_eq!(
                both(&r),
                (ko.to_string(), en.to_string()),
                "{}",
                r.to_rrule()
            );
        }
    }

    #[test]
    fn suffixes_and_fallbacks() {
        let mut r = p("FREQ=DAILY;UNTIL=20271231");
        assert_eq!(
            both(&r),
            (
                "매일, 2027-12-31까지".into(),
                "Every day, until 2027-12-31".into()
            )
        );
        r.until = None;
        r.count = Some(5);
        assert_eq!(both(&r), ("매일, 5번".into(), "Every day, 5 times".into()));
        r.count = Some(1);
        assert_eq!(r.describe("en"), "Every day, once");
        assert_eq!(both(&p("FREQ=MONTHLY")), ("매월".into(), "Monthly".into()));
        assert_eq!(both(&p("FREQ=YEARLY")), ("매년".into(), "Yearly".into()));
        assert_eq!(both(&Rule::weekly(&[])), ("매주".into(), "Weekly".into()));
        assert_eq!(
            both(&Rule::weekly(&[1])),
            ("매주 화요일".into(), "Every Tuesday".into())
        );
        assert_eq!(
            both(&Rule::weekly(&[0, 1, 2, 3, 4, 5, 6])),
            ("매일".into(), "Every day".into())
        );
        assert_eq!(
            both(&p("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TU,WE,TH,FR")),
            ("2주마다 평일".into(), "Every 2 weeks on weekdays".into())
        );
        assert_eq!(
            both(&p("FREQ=MONTHLY;INTERVAL=3;BYMONTHDAY=1,15")),
            (
                "3개월마다 1일·15일".into(),
                "Every 3 months on the 1st and the 15th".into()
            )
        );
        assert_eq!(
            both(&p("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH")),
            (
                "매년 11월 넷째 목요일".into(),
                "Yearly on the 4th Thursday of Nov".into()
            )
        );
        assert_eq!(
            both(&p("FREQ=YEARLY;BYMONTH=6")),
            ("매년 6월".into(), "Yearly in Jun".into())
        );
        assert_eq!(
            both(&Rule::lunar_yearly(6, 1, LeapMode::Both)),
            (
                "음력 매년 6.1 (윤달 포함)".into(),
                "Lunar yearly 6.1 (incl. leap month)".into()
            )
        );
        assert_eq!(
            Rule::lunar_monthly(1, LeapMode::Normal).describe("en"),
            "Lunar monthly on the 1st"
        );
        assert_eq!(
            p("FREQ=MONTHLY;BYMONTHDAY=22").describe("en"),
            "Monthly on the 22nd"
        );
        assert_eq!(
            p("FREQ=MONTHLY;BYMONTHDAY=11").describe("en"),
            "Monthly on the 11th"
        );
    }
}
