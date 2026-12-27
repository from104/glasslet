//! An alarm: a wall-clock time, a repeat rule and options, kept as an item
//! of `reminders/clock.json` (CLOCK-DESIGN §7) so every Suite app reads it.

use crate::zone;
use glasslet_cal_core::Date;
use glasslet_cal_core::holidays::Holidays;
use glasslet_cal_core::rule::{Freq, LeapMode, LunarRule, Rule};
use glasslet_num::to_int;
use glasslet_shell::reminders::{Item, Open};
use serde_json::{Map, Value, json};

pub const SOUNDS: [&str; 3] = ["glass", "chime", "beep"];

#[derive(Clone, Debug, PartialEq)]
pub struct Alarm {
    pub id: String,
    pub hour: u8,
    pub minute: u8,
    pub label: String,
    /// IANA zone; "" = the system's (follows the PC when it travels).
    pub tz: String,
    /// The series start (DTSTART). A one-time alarm rings on this date.
    pub start: Date,
    /// None = once, on `start`.
    pub rule: Option<Rule>,
    pub skip_holidays: bool,
    /// The one coming ringing to skip (its date).
    pub skip_next: Option<Date>,
    pub on: bool,
    /// "" = the setting's default.
    pub sound: String,
    /// Minutes; 0 = the setting's default.
    pub snooze: u32,
    /// A memo to show and open when it rings (its id in Memo).
    pub memo: Option<String>,
    /// When it was made (ms), for "time order" ties.
    pub created: i64,
    /// Fields from a newer version, kept.
    pub extra: Map<String, Value>,
}

impl Alarm {
    #[must_use]
    pub fn new(id: String, hour: u8, minute: u8, start: Date) -> Alarm {
        Alarm {
            id,
            hour,
            minute,
            label: String::new(),
            tz: String::new(),
            start,
            rule: None,
            skip_holidays: false,
            skip_next: None,
            on: true,
            sound: String::new(),
            snooze: 0,
            memo: None,
            created: 0,
            extra: Map::new(),
        }
    }

    /// `07:30`.
    #[must_use]
    pub fn time_text(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// The next ringing strictly after `after` (ms): its instant and date.
    /// Holidays and the one skipped date are left out. None when the series
    /// has ended (or a one-time alarm is past).
    #[must_use]
    pub fn next_after(&self, after: i64, holidays: &Holidays) -> Option<(i64, Date)> {
        let tz = zone::zone(&self.tz);
        let Some(rule) = &self.rule else {
            let t = zone::instant(self.start, self.hour, self.minute, &tz)?;
            return (t > after).then_some((t, self.start));
        };
        // A day back covers zones east of the instant's own day.
        let from = zone::parts(after, &tz).date.add_days(-1).max(self.start);
        for d in rule.dates(self.start, from).take(2000) {
            if self.skip_holidays && holidays.is_holiday(d) {
                continue;
            }
            if self.skip_next == Some(d) {
                continue;
            }
            let Some(t) = zone::instant(d, self.hour, self.minute, &tz) else {
                continue;
            };
            if t > after {
                return Some((t, d));
            }
        }
        None
    }

    /// Switch on or off. A one-time alarm that is past gets the next day its
    /// time comes: on its old date it would never ring.
    pub fn switch(&mut self, on: bool, now: i64) {
        self.on = on;
        let tz = zone::zone(&self.tz);
        let past = |d| zone::instant(d, self.hour, self.minute, &tz).is_none_or(|t| t <= now);
        if on && self.rule.is_none() && past(self.start) {
            let today = zone::parts(now, &tz).date;
            self.start = if past(today) {
                today.add_days(1)
            } else {
                today
            };
        }
    }

    /// The next `n` ringings after `after`.
    #[must_use]
    pub fn upcoming(&self, after: i64, n: usize, holidays: &Holidays) -> Vec<(i64, Date)> {
        let mut out = Vec::new();
        let mut t = after;
        while out.len() < n {
            let Some(x) = self.next_after(t, holidays) else {
                break;
            };
            t = x.0;
            out.push(x);
        }
        out
    }

    /// The repeat in words ("평일", "Once, Dec 24").
    #[must_use]
    pub fn repeat_text(&self, lang: &str) -> String {
        let ko = lang == "ko";
        let mut s = match &self.rule {
            None => {
                if ko {
                    format!("한 번, {}월 {}일", self.start.m, self.start.d)
                } else {
                    format!(
                        "Once, {} {}",
                        crate::fmt::MONTHS[usize::from(self.start.m) - 1],
                        self.start.d
                    )
                }
            }
            Some(r) => r.describe(lang),
        };
        if self.skip_holidays {
            s.push_str(if ko {
                ", 공휴일 제외"
            } else {
                ", not on holidays"
            });
        }
        s
    }

    /// As an item of `clock.json`; `next` is the coming ringing for apps
    /// that only read `at`.
    pub fn to_item(&self, next: Option<i64>) -> Item {
        let mut extra = self.extra.clone();
        extra.insert("time".into(), json!(self.time_text()));
        extra.insert("tz".into(), json!(self.tz));
        extra.insert("start".into(), json!(self.start.to_string()));
        let lunar = self.rule.as_ref().and_then(|r| r.lunar.as_ref()).map(|l| {
            json!({"month": l.month, "day": l.day, "leap": if l.leap == LeapMode::Both { "both" } else { "normal" }})
        });
        extra.insert("lunar".into(), lunar.unwrap_or(Value::Null));
        let ex: Vec<String> = self
            .rule
            .as_ref()
            .map(|r| r.exdates.iter().map(Date::to_string).collect())
            .unwrap_or_default();
        if !ex.is_empty() {
            extra.insert("exdates".into(), json!(ex));
        }
        extra.insert("skip_holidays".into(), json!(self.skip_holidays));
        extra.insert(
            "skip_next".into(),
            self.skip_next.map_or(Value::Null, |d| json!(d.to_string())),
        );
        extra.insert("on".into(), json!(self.on));
        extra.insert("sound".into(), json!(self.sound));
        extra.insert("snooze".into(), json!(self.snooze));
        extra.insert(
            "memo".into(),
            self.memo.as_ref().map_or(Value::Null, |m| json!(m)),
        );
        extra.insert("created".into(), json!(self.created));
        Item {
            id: self.id.clone(),
            at: next
                .map(glasslet_shell::reminders::rfc3339_local)
                .unwrap_or_default(),
            title: self.label.clone(),
            note: String::new(),
            open: self.memo.as_ref().map(|m| Open {
                app: "memo".into(),
                id: m.clone(),
            }),
            actions: Vec::new(),
            rrule: self.rule.as_ref().map(Rule::to_rrule),
            extra,
        }
    }

    pub fn from_item(it: &Item) -> Option<Alarm> {
        let x = &it.extra;
        let s = |k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let (hour, minute) = crate::parse::time(&s("time"))?;
        let start = Date::parse(&s("start")).or_else(|| {
            it.at_ms()
                .map(|ms| zone::parts(ms, &zone::zone(&s("tz"))).date)
        })?;
        let mut rule = match &it.rrule {
            Some(r) => Some(Rule::parse(r).ok()?),
            None => None,
        };
        if let Some(l) = x.get("lunar").and_then(Value::as_object) {
            let lr = LunarRule {
                month: l.get("month").and_then(Value::as_u64).map(to_int::<u8>),
                day: to_int::<u8>(l.get("day").and_then(Value::as_u64).unwrap_or(1)),
                leap: if l.get("leap").and_then(Value::as_str) == Some("both") {
                    LeapMode::Both
                } else {
                    LeapMode::Normal
                },
            };
            let r = rule.get_or_insert_with(|| {
                let mut r = Rule::daily();
                r.freq = if lr.month.is_some() {
                    Freq::Yearly
                } else {
                    Freq::Monthly
                };
                r
            });
            r.lunar = Some(lr);
        }
        if let (Some(r), Some(ex)) = (rule.as_mut(), x.get("exdates").and_then(Value::as_array)) {
            r.exdates = ex
                .iter()
                .filter_map(Value::as_str)
                .filter_map(Date::parse)
                .collect();
        }
        let known = [
            "time",
            "tz",
            "start",
            "lunar",
            "exdates",
            "skip_holidays",
            "skip_next",
            "on",
            "sound",
            "snooze",
            "memo",
            "created",
        ];
        Some(Alarm {
            id: it.id.clone(),
            hour,
            minute,
            label: it.title.clone(),
            tz: s("tz"),
            start,
            rule,
            skip_holidays: x
                .get("skip_holidays")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            skip_next: x
                .get("skip_next")
                .and_then(Value::as_str)
                .and_then(Date::parse),
            on: x.get("on").and_then(Value::as_bool).unwrap_or(true),
            sound: s("sound"),
            snooze: to_int::<u32>(x.get("snooze").and_then(Value::as_u64).unwrap_or(0)),
            memo: x
                .get("memo")
                .and_then(Value::as_str)
                .filter(|m| !m.is_empty())
                .map(str::to_string),
            created: x.get("created").and_then(Value::as_i64).unwrap_or(0),
            extra: x
                .iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        })
    }
}

/// A new alarm id: time-based, short, unique in practice.
pub fn new_id(now: i64, taken: &dyn Fn(&str) -> bool) -> String {
    let mut n = to_int::<u64>(now);
    loop {
        let id = to_base36(n);
        if !taken(&id) {
            return id;
        }
        n += 1;
    }
}

fn to_base36(mut n: u64) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }
    fn seoul(h: u8, m: u8, start: &str, rule: Option<Rule>) -> Alarm {
        let mut a = Alarm::new("x1".into(), h, m, d(start));
        a.tz = "Asia/Seoul".into();
        a.rule = rule;
        a
    }

    #[test]
    fn next_ring_skips_holidays_and_one_day() {
        let next = |a: &Alarm, day: &str, h: u8| {
            let now = zone::instant(d(day), h, 0, &zone::zone("Asia/Seoul")).unwrap();
            a.next_after(now, &Holidays::builtin()).map(|x| x.1)
        };
        // Friday 2026-12-25 is Christmas.
        let mut a = seoul(7, 30, "2026-12-01", Some(Rule::weekly(&[0, 1, 2, 3, 4])));
        assert_eq!(next(&a, "2026-12-24", 20), Some(d("2026-12-25")));
        a.skip_holidays = true;
        assert_eq!(next(&a, "2026-12-24", 20), Some(d("2026-12-28")));
        a.skip_next = Some(d("2026-12-28"));
        assert_eq!(next(&a, "2026-12-24", 20), Some(d("2026-12-29")));
        // Without a rule it rings once.
        let once = seoul(9, 0, "2026-12-24", None);
        assert_eq!(next(&once, "2026-12-24", 8), Some(d("2026-12-24")));
        assert_eq!(next(&once, "2026-12-24", 9), None);
    }

    #[test]
    fn a_past_one_time_alarm_switched_on_rings_next() {
        let on = |start: &str, h: u8| {
            let mut a = seoul(9, 0, start, None);
            a.switch(
                true,
                zone::instant(d("2026-12-28"), h, 0, &zone::zone("Asia/Seoul")).unwrap(),
            );
            a.start
        };
        assert_eq!(on("2026-12-25", 8), d("2026-12-28"));
        assert_eq!(on("2026-12-25", 9), d("2026-12-29"));
        assert_eq!(on("2027-01-05", 9), d("2027-01-05")); // still to come
    }

    #[test]
    fn item_round_trip_with_lunar_and_unknown_fields() {
        let r = Rule::lunar_yearly(3, 15, LeapMode::Normal);
        let mut a = seoul(6, 5, "2026-01-01", Some(r));
        a.label = "생신".into();
        a.memo = Some("가족/생신.md".into());
        a.extra.insert("future".into(), json!(true));
        let text = glasslet_shell::reminders::to_text(&[a.to_item(None)]);
        let items = glasslet_shell::reminders::parse(&text).unwrap();
        assert_eq!(Alarm::from_item(&items[0]).unwrap(), a);
    }
}
