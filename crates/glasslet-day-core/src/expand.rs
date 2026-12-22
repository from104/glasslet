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
    use crate::event::read;
    use crate::test_util::{event, m};
    use crate::time::from_ms;
    use glasslet_cal_core::rule::Rule;

    const FILE: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nSUMMARY:Weekly\r\nDTSTART;TZID=Asia/Seoul:20261203T150000\r\nDTEND;TZID=Asia/Seoul:20261203T160000\r\nRRULE:FREQ=WEEKLY;BYDAY=TH;COUNT=6\r\nEXDATE;TZID=Asia/Seoul:20261224T150000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;TZID=Asia/Seoul:20261217T150000\r\nDTSTART;TZID=Asia/Seoul:20261218T090000\r\nDTEND;TZID=Asia/Seoul:20261218T100000\r\nSUMMARY:Moved\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    /// What is shown from midnight to midnight in the event's zone.
    fn shown(ev: &Event, from: &str, to: &str) -> Vec<Occurrence> {
        let ms = |day: &str| m(&format!("{day}T00:00")).ms(&ev.zone);
        occurrences(ev, ms(from), ms(to))
    }

    #[test]
    fn weekly_with_exception_and_move() {
        let ev = read(FILE).unwrap().remove(0);
        let all = shown(&ev, "2026-12-01", "2027-02-01");
        let ids: Vec<String> = all.iter().map(Occurrence::id).collect();
        let days = [
            "2026-12-03",
            "2026-12-10",
            "2026-12-17",
            "2026-12-31",
            "2027-01-07",
        ];
        assert_eq!(ids, days.map(|d| format!("s@{d}T15:00")));
        assert_eq!(all[2].title, "Moved");
        assert_eq!(all[2].start, m("2026-12-18T09:00"));
        // A window holding only the moved one finds it.
        let w = shown(&ev, "2026-12-18", "2026-12-19");
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].id(), "s@2026-12-17T15:00");
        assert!(find(&ev, "2026-12-10T15:00").is_some());
        assert!(find(&ev, "2026-12-24T15:00").is_none());
    }

    #[test]
    fn count_includes_a_start_the_rule_would_not_pick() {
        // 2026-12-03 is a Thursday; BYDAY=MO;COUNT=2 → 12-03 and 12-07 only.
        let mut ev = event("x", "2026-12-03", "2026-12-04", Zone::Floating);
        let mut r = Rule::weekly(&[0]);
        r.count = Some(2);
        ev.rule = Some(r);
        assert_eq!(shown(&ev, "2026-12-01", "2027-01-01").len(), 2);
    }

    #[test]
    fn an_all_day_event_ends_before_its_end_day() {
        let ev = event("Trip", "2026-12-24", "2026-12-27", Zone::Floating);
        let last = shown(&ev, "2026-12-26", "2026-12-27");
        assert_eq!(last.len(), 1);
        let days = (m("2026-12-24").date(), m("2026-12-26").date());
        assert_eq!(last[0].days(), days);
        assert_eq!(shown(&ev, "2026-12-27", "2026-12-28").len(), 0);
    }

    #[test]
    fn dst_keeps_wall_time() {
        let ny = Zone::Named("America/New_York".into());
        let mut ev = event("NY", "2026-03-01T02:30", "2026-03-01T10:00", ny.clone());
        ev.rule = Some(Rule::daily());
        let o = shown(&ev, "2026-03-07", "2026-03-10");
        let starts = o.iter().map(|x| from_ms(x.start_ms, &ny).rid());
        // 02:30 does not exist on the 8th.
        let want = ["2026-03-07T02:30", "2026-03-08T03:30", "2026-03-09T02:30"];
        assert!(starts.eq(want));
    }
}
