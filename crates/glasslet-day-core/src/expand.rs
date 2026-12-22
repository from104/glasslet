//! Occurrences of a series inside a window (DAY-DESIGN §15, §16, §22).

use glasslet_cal_core::Date;

use crate::event::{Event, Moment, lunar_dates};
use crate::time::{Wall, Zone};

/// One shown occurrence.
#[derive(Clone, Debug, PartialEq)]
pub struct Occurrence {
    pub uid: String,
    /// The occurrence id part (`None` for a single event).
    pub rid: Option<String>,
    pub start: Moment,
    pub end: Moment,
    pub start_ms: i64,
    pub end_ms: i64,
    pub title: String,
    pub location: String,
    pub recurring: bool,
    /// A changed occurrence (RECURRENCE-ID).
    pub changed: bool,
    pub read_only: bool,
}

impl Occurrence {
    /// `uid@rid` or `uid` (CONTRACT §2).
    #[must_use]
    pub fn id(&self) -> String {
        match &self.rid {
            Some(r) => format!("{}@{r}", self.uid),
            None => self.uid.clone(),
        }
    }

    #[must_use]
    pub fn all_day(&self) -> bool {
        matches!(self.start, Moment::Day(_))
    }

    /// The first and last day it covers (an all-day end is exclusive).
    #[must_use]
    pub fn days(&self) -> (Date, Date) {
        if let (Moment::Day(a), Moment::Day(b)) = (self.start, self.end) {
            (a, b.add_days(-1).max(a))
        } else {
            let a = crate::time::from_ms(self.start_ms, &Zone::Floating).date;
            // An end at midnight does not cover that day.
            let b =
                crate::time::from_ms((self.end_ms - 1).max(self.start_ms), &Zone::Floating).date;
            (a, b.max(a))
        }
    }
}

fn at_date(base: Moment, d: Date) -> Moment {
    match base {
        Moment::Day(_) => Moment::Day(d),
        Moment::At(w) => Moment::At(Wall { date: d, ..w }),
    }
}

fn end_of(ev: &Event, start: Moment) -> Moment {
    match start {
        Moment::Day(d) => Moment::Day(d.add_days((ev.length_secs() / 86_400).max(1))),
        Moment::At(w) => Moment::At(w.add_secs(ev.length_secs())),
    }
}

fn occ(
    ev: &Event,
    rid: Option<String>,
    start: Moment,
    end: Moment,
    title: &str,
    location: &str,
    changed: bool,
) -> Occurrence {
    Occurrence {
        uid: ev.uid.clone(),
        rid,
        start,
        end,
        start_ms: start.ms(&ev.zone),
        end_ms: end.ms(&ev.zone),
        title: title.to_string(),
        location: location.to_string(),
        recurring: ev.recurring(),
        changed,
        read_only: ev.read_only(),
    }
}

/// The base start dates of the series on or after `from` (rule, lunar,
/// RDATE; the first start always counts).
fn base_dates(ev: &Event, from: Date, until: Date) -> Vec<Date> {
    let start = ev.start.date();
    let mut out: Vec<Date> = if let Some(l) = &ev.lunar {
        let mut v = lunar_dates(l, start, from.max(start));
        if start >= from {
            v.insert(0, start);
        }
        v.into_iter().take_while(|d| *d <= until).collect()
    } else if let Some(r) = &ev.rule {
        // DTSTART is the first occurrence even when the rule would not pick
        // it, and it counts toward COUNT (RFC 5545).
        let picks_start = r.next_on_or_after(start, start) == Some(start);
        let r2;
        let r = if !picks_start && r.count.is_some() {
            let mut c = r.clone();
            c.count = c.count.map(|n| n.saturating_sub(1));
            r2 = c;
            &r2
        } else {
            r
        };
        if r.count == Some(0) {
            Vec::new()
        } else {
            r.dates(start, from)
                .take_while(|d| *d <= until)
                .take(5000)
                .collect()
        }
    } else if start >= from && start <= until {
        vec![start]
    } else {
        Vec::new()
    };
    // A read-only series shows its first occurrence (DAY-DESIGN §16).
    if ev.rule.is_none()
        && ev.rule_raw.is_some()
        && out.is_empty()
        && start >= from
        && start <= until
    {
        out.push(start);
    }
    if ev.rule.is_some() && start >= from && start <= until && !out.contains(&start) {
        out.push(start);
    }
    if ev.lunar.is_none() {
        out.extend(
            ev.rdates
                .iter()
                .map(Moment::date)
                .filter(|d| *d >= from && *d <= until),
        );
    }
    out.sort();
    out.dedup();
    out
}

/// Occurrences that overlap `[from_ms, to_ms)`, sorted by start.
#[must_use]
pub fn occurrences(ev: &Event, from_ms: i64, to_ms: i64) -> Vec<Occurrence> {
    if ev.deleted.is_some() {
        return Vec::new();
    }
    let len_days = ev.length_secs() / 86_400 + 2;
    let from = crate::time::from_ms(from_ms, &ev.zone)
        .date
        .add_days(-len_days);
    let until = crate::time::from_ms(to_ms, &ev.zone).date.add_days(1);
    let mut out = Vec::new();
    let recurring = ev.recurring();
    for d in base_dates(ev, from, until) {
        let start = at_date(ev.start, d);
        let rid = start.rid();
        if ev.exdates.contains(&start) || ev.overrides.iter().any(|o| o.rid == start) {
            continue;
        }
        let o = occ(
            ev,
            recurring.then_some(rid),
            start,
            end_of(ev, start),
            &ev.title,
            &ev.location,
            false,
        );
        if o.end_ms > from_ms && o.start_ms < to_ms
            || (o.start_ms == o.end_ms && o.start_ms >= from_ms && o.start_ms < to_ms)
        {
            out.push(o);
        }
    }
    for x in &ev.overrides {
        if x.cancelled || ev.exdates.contains(&x.rid) {
            continue;
        }
        let o = occ(
            ev,
            Some(x.rid.rid()),
            x.start,
            x.end,
            &x.title,
            &x.location,
            true,
        );
        if o.end_ms > from_ms && o.start_ms < to_ms
            || (o.start_ms == o.end_ms && o.start_ms >= from_ms && o.start_ms < to_ms)
        {
            out.push(o);
        }
    }
    out.sort_by(|a, b| {
        a.start_ms
            .cmp(&b.start_ms)
            .then_with(|| a.title.cmp(&b.title))
    });
    out
}

/// The occurrence with id part `rid`, wherever it is (also outside a window).
#[must_use]
pub fn find(ev: &Event, rid: &str) -> Option<Occurrence> {
    let m = Moment::parse_rid(rid)?;
    if ev.exdates.contains(&m) {
        return None;
    }
    if let Some(x) = ev.overrides.iter().find(|o| o.rid == m) {
        if x.cancelled {
            return None;
        }
        return Some(occ(
            ev,
            Some(x.rid.rid()),
            x.start,
            x.end,
            &x.title,
            &x.location,
            true,
        ));
    }
    let d = m.date();
    if base_dates(ev, d, d).contains(&d) && at_date(ev.start, d) == m {
        return Some(occ(
            ev,
            Some(rid.to_string()),
            m,
            end_of(ev, m),
            &ev.title,
            &ev.location,
            false,
        ));
    }
    None
}

/// The next occurrences starting at or after `after_ms`.
#[must_use]
pub fn next(ev: &Event, after_ms: i64, count: usize) -> Vec<Occurrence> {
    let mut out = Vec::new();
    let mut from = after_ms;
    // Widen the window a year at a time (rules are sparse at most yearly).
    for _ in 0..60 {
        let to = from + 366 * 86_400_000;
        for o in occurrences(ev, from, to) {
            if o.start_ms >= after_ms && !out.iter().any(|p: &Occurrence| p.id() == o.id()) {
                out.push(o);
            }
        }
        if out.len() >= count || (!ev.recurring() && !out.is_empty()) {
            break;
        }
        if !ev.recurring() && to > ev.start.ms(&ev.zone) {
            break;
        }
        // A series that has ended (UNTIL) or the lunar table's end: stop.
        let last = ev
            .rule
            .as_ref()
            .and_then(|r| r.until)
            .or(ev.lunar.as_ref().map(|_| Date {
                y: crate::event::LUNAR_LAST_YEAR,
                m: 12,
                d: 31,
            }));
        if last.is_some_and(|u| crate::time::day_ms(u.add_days(1)) < to)
            && ev.overrides.iter().all(|o| o.start.ms(&ev.zone) < to)
            && ev.rdates.iter().all(|r| r.ms(&ev.zone) < to)
        {
            break;
        }
        from = to;
    }
    out.sort_by_key(|o| o.start_ms);
    out.truncate(count);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Override, read};
    use crate::time::to_ms;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    const FILE: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nSUMMARY:Weekly\r\nDTSTART;TZID=Asia/Seoul:20261203T150000\r\nDTEND;TZID=Asia/Seoul:20261203T160000\r\nRRULE:FREQ=WEEKLY;BYDAY=TH;COUNT=6\r\nEXDATE;TZID=Asia/Seoul:20261224T150000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=Asia/Seoul:20261217T150000\r\nDTSTART;TZID=Asia/Seoul:20261218T090000\r\nDTEND;TZID=Asia/Seoul:20261218T100000\r\nSUMMARY:Moved\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn seoul(s: &str, h: u8) -> i64 {
        to_ms(Wall::new(d(s), h, 0), &Zone::Named("Asia/Seoul".into()))
    }

    #[test]
    fn weekly_with_exception_and_move() {
        let ev = read(FILE).unwrap().remove(0);
        let all = occurrences(&ev, seoul("2026-12-01", 0), seoul("2027-02-01", 0));
        let ids: Vec<String> = all.iter().map(super::Occurrence::id).collect();
        assert_eq!(
            ids,
            vec![
                "s@2026-12-03T15:00",
                "s@2026-12-10T15:00",
                "s@2026-12-17T15:00",
                "s@2026-12-31T15:00",
                "s@2027-01-07T15:00"
            ]
        );
        let moved = &all[2];
        assert!(moved.changed);
        assert_eq!(moved.title, "Moved");
        assert_eq!(moved.start, Moment::At(Wall::new(d("2026-12-18"), 9, 0)));
        // A window holding only the moved one finds it.
        let w = occurrences(&ev, seoul("2026-12-18", 0), seoul("2026-12-19", 0));
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].id(), "s@2026-12-17T15:00");
        assert!(find(&ev, "2026-12-10T15:00").is_some());
        assert!(find(&ev, "2026-12-24T15:00").is_none());
        assert!(find(&ev, "2026-12-11T15:00").is_none());
    }

    #[test]
    fn count_includes_a_start_the_rule_would_not_pick() {
        // 2026-12-03 is a Thursday; BYDAY=MO;COUNT=2 → 12-03 and 12-07 only.
        let mut ev = Event::new(
            "c",
            "x",
            Moment::Day(d("2026-12-03")),
            Moment::Day(d("2026-12-04")),
            Zone::Floating,
        );
        let mut r = glasslet_cal_core::rule::Rule::weekly(&[0]);
        r.count = Some(2);
        ev.rule = Some(r);
        let all = occurrences(
            &ev,
            crate::time::day_ms(d("2026-12-01")),
            crate::time::day_ms(d("2027-01-01")),
        );
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn all_day_multi_day_and_next() {
        let ev = Event::new(
            "a",
            "Trip",
            Moment::Day(d("2026-12-24")),
            Moment::Day(d("2026-12-27")),
            Zone::Floating,
        );
        let o = occurrences(
            &ev,
            crate::time::day_ms(d("2026-12-26")),
            crate::time::day_ms(d("2026-12-27")),
        );
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].days(), (d("2026-12-24"), d("2026-12-26")));
        assert_eq!(
            occurrences(
                &ev,
                crate::time::day_ms(d("2026-12-27")),
                crate::time::day_ms(d("2026-12-28"))
            )
            .len(),
            0
        );
        let n = next(&ev, 0, 3);
        assert_eq!(n.len(), 1);
    }

    #[test]
    fn dst_keeps_wall_time() {
        let ny = Zone::Named("America/New_York".into());
        let mut ev = Event::new(
            "n",
            "NY",
            Moment::At(Wall::new(d("2026-03-01"), 9, 0)),
            Moment::At(Wall::new(d("2026-03-01"), 10, 0)),
            ny.clone(),
        );
        ev.rule = Some(glasslet_cal_core::rule::Rule::daily());
        let o = occurrences(
            &ev,
            to_ms(Wall::new(d("2026-03-07"), 0, 0), &ny),
            to_ms(Wall::new(d("2026-03-10"), 0, 0), &ny),
        );
        assert_eq!(o.len(), 3);
        for x in &o {
            assert_eq!(crate::time::from_ms(x.start_ms, &ny).h, 9);
        }
        let _ = Override {
            rid: ev.start,
            start: ev.start,
            end: ev.end,
            title: String::new(),
            location: String::new(),
            note: String::new(),
            cancelled: false,
            extra: vec![],
        };
    }

    #[test]
    fn lunar_birthday_next_years() {
        let mut ev = Event::new(
            "l",
            "생신",
            Moment::Day(d("2026-05-01")),
            Moment::Day(d("2026-05-02")),
            Zone::Floating,
        );
        // Lunar 3-15 in 2026 is 2026-05-01.
        ev.lunar = Some(glasslet_cal_core::rule::LunarRule {
            month: Some(3),
            day: 15,
            leap: glasslet_cal_core::rule::LeapMode::Normal,
        });
        let n = next(&ev, crate::time::day_ms(d("2026-06-01")), 2);
        assert_eq!(n.len(), 2);
        for o in &n {
            let l = glasslet_cal_core::lunar::to_lunar(o.start.date()).unwrap();
            assert_eq!((l.month, l.day), (3, 15));
        }
    }
}
