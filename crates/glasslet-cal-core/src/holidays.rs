//! Korean public holidays (관공서의 공휴일) with substitute holidays.
//!
//! Rules follow 「관공서의 공휴일에 관한 규정」 and 「공휴일에 관한 법률」:
//!
//! - Solar: 1/1, 3/1 삼일절, 5/5 어린이날, 6/6 현충일, 8/15 광복절, 10/3 개천절,
//!   12/25 기독탄신일; 10/9 한글날 (to 1990 and from 2013); 7/17 제헌절 (to 2007
//!   and from 2026); 5/1 노동절 (from 2026); 4/5 식목일 (to 2005); 10/1 국군의 날
//!   (to 1990); 1/2 (to 1998).
//! - Lunar: 설날 (last day of the 12th month, 1/1, 1/2), 부처님오신날 4/8,
//!   추석 (8/14, 8/15, 8/16). Lunar days exist only for 1900–2050; outside
//!   that range they are left out.
//! - Substitute holidays (대체공휴일), first applied in 2014:
//!   설날·추석 when one day falls on a Sunday or on another holiday (from 2014);
//!   어린이날 on a Saturday, Sunday or another holiday (from 2014);
//!   삼일절·광복절·개천절·한글날 likewise (from 2021-08-04, first used 2021-08-16);
//!   부처님오신날·기독탄신일 likewise (from 2023-05-04, first used 2023-05-29);
//!   노동절·제헌절 likewise (from 2026). 1/1 and 현충일 never get one. The
//!   substitute is the first weekday after the holiday that is not a
//!   holiday or another substitute. When several holidays share a weekday,
//!   that day counts for one of them and the others are owed a day (2025-05-05
//!   어린이날 + 부처님오신날 → one substitute on 2025-05-06).
//! - Election days and temporary holidays (임시공휴일) are built in from 2024
//!   only, from official announcements (see `EXTRA`). Earlier and future ones
//!   must come from the user's `holidays.json`.
//!
//! The rule history before 1990 is not modelled in detail.

use crate::{Date, lunar};
use std::collections::BTreeMap;

/// One holiday. `substitute` is true for a 대체공휴일.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holiday {
    pub date: Date,
    pub name_ko: String,
    pub name_en: String,
    pub substitute: bool,
}

/// Election days and temporary holidays, each confirmed from an official
/// announcement or major press (2024 KASI 월력요항; cabinet decisions
/// 2024-09 for 10/1, 2025-01-14 for 1/27, 2025-04-08 for 6/3; KASI 2026
/// 월력요항 for 2026-06-03). None are announced for 2027 as of 2026-12.
const EXTRA: &[(i32, u8, u8, &str, &str)] = &[
    (2024, 4, 10, "국회의원선거", "National Assembly election"),
    (
        2024,
        10,
        1,
        "임시공휴일(국군의 날)",
        "Temporary holiday (Armed Forces Day)",
    ),
    (2025, 1, 27, "임시공휴일", "Temporary holiday"),
    (2025, 6, 3, "대통령선거", "Presidential election"),
    (2026, 6, 3, "전국동시지방선거", "Local elections"),
];

/// How a holiday is compensated when it is lost.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sub {
    /// Never (1/1, 현충일, elections, temporary holidays, old rules).
    Never,
    /// When on a Sunday or another holiday (설날, 추석).
    SundayOrOverlap,
    /// When on a Saturday, Sunday or another holiday.
    WeekendOrOverlap,
}

struct Base {
    date: Date,
    ko: &'static str,
    en: &'static str,
    sub: Sub,
}

/// How each kind of holiday gets a substitute in `year`:
/// (national, Buddha's Birthday, Children's Day, lunar new year and Chuseok).
fn substitution_rules(year: i32) -> (Sub, Sub, Sub, Sub) {
    use Sub::{Never, SundayOrOverlap, WeekendOrOverlap};
    // The 2021 rule began on 08-04 and the 2023 rule on 05-04; no covered
    // holiday of those years fell on a weekend before the start date.
    let national = if year >= 2021 {
        WeekendOrOverlap
    } else {
        Never
    };
    let buddhist = if year >= 2023 {
        WeekendOrOverlap
    } else {
        Never
    };
    let children = if year >= 2014 {
        WeekendOrOverlap
    } else {
        Never
    };
    let lunar_sub = if year >= 2014 { SundayOrOverlap } else { Never };
    (national, buddhist, children, lunar_sub)
}

fn base(year: i32) -> Vec<Base> {
    use Sub::{Never, WeekendOrOverlap};
    let mut v = Vec::new();
    let mut solar = |m: u8, d: u8, ko, en, sub| {
        v.push(Base {
            date: Date { y: year, m, d },
            ko,
            en,
            sub,
        });
    };
    let (national, buddhist, children, lunar_sub) = substitution_rules(year);

    solar(1, 1, "1월 1일", "New Year's Day", Never);
    if year <= 1998 {
        solar(1, 2, "1월 2일", "New Year holiday", Never);
    }
    solar(3, 1, "3·1절", "Independence Movement Day", national);
    if year <= 2005 {
        solar(4, 5, "식목일", "Arbor Day", Never);
    }
    if year >= 2026 {
        solar(5, 1, "노동절", "Labor Day", WeekendOrOverlap);
    }
    solar(5, 5, "어린이날", "Children's Day", children);
    solar(6, 6, "현충일", "Memorial Day", Never);
    if year <= 2007 || year >= 2026 {
        let s = if year >= 2026 {
            WeekendOrOverlap
        } else {
            Never
        };
        solar(7, 17, "제헌절", "Constitution Day", s);
    }
    solar(8, 15, "광복절", "Liberation Day", national);
    if year <= 1990 {
        solar(10, 1, "국군의 날", "Armed Forces Day", Never);
    }
    solar(10, 3, "개천절", "National Foundation Day", national);
    if year <= 1990 || year >= 2013 {
        solar(10, 9, "한글날", "Hangeul Day", national);
    }
    solar(12, 25, "기독탄신일", "Christmas Day", buddhist);

    let lunar_day = |m: u8, d: u8| {
        lunar::to_solar(lunar::LunarDate {
            year,
            month: m,
            day: d,
            leap: false,
        })
    };
    if let Some(ny) = lunar::new_year(year) {
        for k in -1..=1 {
            v.push(Base {
                date: ny.add_days(k),
                ko: "설날",
                en: "Seollal",
                sub: lunar_sub,
            });
        }
    }
    if let Some(b) = lunar_day(4, 8) {
        v.push(Base {
            date: b,
            ko: "부처님오신날",
            en: "Buddha's Birthday",
            sub: buddhist,
        });
    }
    if let Some(c) = lunar_day(8, 15) {
        for k in -1..=1 {
            v.push(Base {
                date: c.add_days(k),
                ko: "추석",
                en: "Chuseok",
                sub: lunar_sub,
            });
        }
    }
    for &(y, m, d, ko, en) in EXTRA {
        if y == year {
            v.push(Base {
                date: Date { y, m, d },
                ko,
                en,
                sub: Never,
            });
        }
    }
    v
}

/// The built-in holidays of a year (rules plus built-in election and
/// temporary holidays), sorted by date; a date can appear more than once
/// when two holidays fall on it (2025-05-05).
#[must_use]
pub fn korean(year: i32) -> Vec<Holiday> {
    let mut by_day: BTreeMap<Date, Vec<Base>> = BTreeMap::new();
    for b in base(year) {
        by_day.entry(b.date).or_default().push(b);
    }
    let mut out = Vec::new();
    let mut owed: Vec<(Date, &'static str, &'static str)> = Vec::new();
    for (date, list) in &mut by_day {
        // A day off absorbs one holiday; prefer the one with the weakest claim.
        list.sort_by_key(|b| b.sub);
        let wd = date.weekday();
        // Sunday is a holiday already; Saturday absorbs only 설날/추석 (and
        // holidays without a substitute rule).
        let mut free_day = wd != 6;
        for b in list.iter() {
            let absorbed = match wd {
                6 => false,
                5 => b.sub != Sub::WeekendOrOverlap && std::mem::take(&mut free_day),
                _ => std::mem::take(&mut free_day),
            };
            if !absorbed && b.sub != Sub::Never {
                owed.push((*date, b.ko, b.en));
            }
            out.push(Holiday {
                date: *date,
                name_ko: b.ko.into(),
                name_en: b.en.into(),
                substitute: false,
            });
        }
    }
    let mut taken: Vec<Date> = Vec::new();
    for (date, ko, en) in owed {
        let mut d = date.add_days(1);
        while d.weekday() >= 5 || by_day.contains_key(&d) || taken.contains(&d) {
            d = d.add_days(1);
        }
        taken.push(d);
        out.push(Holiday {
            date: d,
            name_ko: format!("대체공휴일({ko})"),
            name_en: format!("Substitute holiday ({en})"),
            substitute: true,
        });
    }
    out.sort_by_key(|h| h.date);
    out
}

/// The built-in holidays plus the user's overrides from `holidays.json`.
///
/// Format: `{"v":1,"add":[{"date":"2026-06-03","name":"지방선거","name_en":"Local elections"}],
/// "remove":["2026-05-25"]}`. `name_en` is optional (defaults to `name`).
/// A removed date drops every holiday on it; added days are never
/// substitutes and do not move built-in substitute days.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Holidays {
    add: Vec<Holiday>,
    remove: Vec<Date>,
}

impl Holidays {
    /// The built-in set only.
    #[must_use]
    pub fn builtin() -> Holidays {
        Holidays::default()
    }

    /// The built-in set with the user's overrides; an error names the bad part.
    ///
    /// # Errors
    ///
    /// When the text is not JSON, `v` is not 1, a date is bad, or `add` and `remove` are not lists of the right shape.
    pub fn with_overrides(json: &str) -> Result<Holidays, String> {
        let v: serde_json::Value =
            serde_json::from_str(json).map_err(|e| format!("holidays.json: {e}"))?;
        let obj = v.as_object().ok_or("holidays.json: not an object")?;
        match obj.get("v").and_then(serde_json::Value::as_u64) {
            Some(1) => {}
            _ => return Err("holidays.json: \"v\" must be 1".into()),
        }
        let date_of = |x: &serde_json::Value| {
            x.as_str()
                .and_then(Date::parse)
                .ok_or_else(|| format!("holidays.json: bad date {x}"))
        };
        let mut h = Holidays::default();
        if let Some(add) = obj.get("add") {
            for item in add
                .as_array()
                .ok_or("holidays.json: \"add\" must be a list")?
            {
                let date = date_of(item.get("date").unwrap_or(&serde_json::Value::Null))?;
                let name = item
                    .get("name")
                    .and_then(|x| x.as_str())
                    .ok_or("holidays.json: \"add\" item needs a \"name\"")?;
                let name_en = item.get("name_en").and_then(|x| x.as_str()).unwrap_or(name);
                h.add.push(Holiday {
                    date,
                    name_ko: name.into(),
                    name_en: name_en.into(),
                    substitute: false,
                });
            }
        }
        if let Some(rm) = obj.get("remove") {
            for x in rm
                .as_array()
                .ok_or("holidays.json: \"remove\" must be a list")?
            {
                h.remove.push(date_of(x)?);
            }
        }
        Ok(h)
    }

    /// True if `d` is a public holiday (weekends alone do not count).
    #[must_use]
    pub fn is_holiday(&self, d: Date) -> bool {
        if self.remove.contains(&d) {
            return false;
        }
        self.add.iter().any(|h| h.date == d) || korean(d.y).iter().any(|h| h.date == d)
    }

    /// All holidays of `year`, sorted by date.
    #[must_use]
    pub fn in_year(&self, year: i32) -> Vec<Holiday> {
        let mut v: Vec<Holiday> = korean(year)
            .into_iter()
            .filter(|h| !self.remove.contains(&h.date))
            .collect();
        v.extend(
            self.add
                .iter()
                .filter(|h| h.date.y == year && !self.remove.contains(&h.date))
                .cloned(),
        );
        v.sort_by_key(|h| h.date);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A year's dates as `MM-DD`, substitutes with a `*`.
    fn list(days: &[Holiday]) -> Vec<String> {
        let text = |h: &Holiday| {
            let star = if h.substitute { "*" } else { "" };
            format!("{:02}-{:02}{star}", h.date.m, h.date.d)
        };
        days.iter().map(text).collect()
    }

    /// Official lists: KASI 월력요항 (astro.kasi.re.kr calendarData) for each
    /// year, plus the election and temporary holidays announced later.
    #[test]
    fn official_lists() {
        for row in [
            "2024 01-01 02-09 02-10 02-11 02-12* 03-01 04-10 05-05 05-06* 05-15 06-06 08-15 09-16 09-17 09-18 10-01 10-03 10-09 12-25",
            "2025 01-01 01-27 01-28 01-29 01-30 03-01 03-03* 05-05 05-05 05-06* 06-03 06-06 08-15 10-03 10-05 10-06 10-07 10-08* 10-09 12-25",
            "2026 01-01 02-16 02-17 02-18 03-01 03-02* 05-01 05-05 05-24 05-25* 06-03 06-06 07-17 08-15 08-17* 09-24 09-25 09-26 10-03 10-05* 10-09 12-25",
            "2027 01-01 02-06 02-07 02-08 02-09* 03-01 05-01 05-03* 05-05 05-13 06-06 07-17 07-19* 08-15 08-16* 09-14 09-15 09-16 10-03 10-04* 10-09 10-11* 12-25 12-27*",
        ] {
            let (year, want) = row.split_once(' ').unwrap();
            assert_eq!(list(&korean(year.parse().unwrap())).join(" "), want);
        }
    }

    /// Years with no 대체공휴일 yet, the first one, an overlap, and the wider rules.
    #[test]
    fn rule_history() {
        for (year, want) in [
            (2013, ""),
            (2014, "09-10*"),
            (2017, "01-30* 10-06*"),
            (2021, "08-16* 10-04* 10-11*"),
            (2023, "01-24* 05-29*"),
        ] {
            let mut days = korean(year);
            days.retain(|h| h.substitute);
            assert_eq!(list(&days).join(" "), want, "{year}");
        }
        // Past the lunar table only solar days stay.
        assert_eq!(korean(2051).len(), 10);
    }

    #[test]
    fn overrides() {
        let file = |t: &str| Holidays::with_overrides(t);
        let h = file(
            r#"{"v":1,"add":[{"date":"2028-04-12","name":"국회의원선거"}],"remove":["2026-05-25"]}"#,
        )
        .unwrap();
        for (day, off) in [
            ("2028-04-12", true),
            ("2026-05-25", false),
            // A Sunday is not a holiday.
            ("2026-12-06", false),
        ] {
            assert_eq!(h.is_holiday(Date::parse(day).unwrap()), off, "{day}");
        }
        assert!(file(r#"{"v":2}"#).is_err());
        assert!(file(r#"{"v":1,"remove":["2026-13-01"]}"#).is_err());
    }
}
