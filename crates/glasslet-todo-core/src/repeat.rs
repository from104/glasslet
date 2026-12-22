//! A repeat moves on (TODO-DESIGN §4): one open occurrence; finishing it
//! records history and opens the next.
//!
//! - `from: "due"`: the first rule date strictly after the later of the
//!   finished occurrence's date and today. Missed ones do not stack, and an
//!   early finish does not open the same occurrence again.
//! - `from: "done"`: the day it was finished + the interval (`FREQ`,
//!   `INTERVAL` only).
//! - Past `UNTIL` or `COUNT` there is none: the task finishes as a normal one.

use glasslet_cal_core::Date;
use glasslet_cal_core::rule::Freq;
use glasslet_num::to_int;

use crate::model::{RepeatFrom, Task};
use crate::time::Due;

/// The next due after finishing the open occurrence on `today`.
/// `finished` = how many occurrences are in the history already (COUNT
/// for `from: "done"`).
#[must_use]
pub fn next_due(task: &Task, today: Date, finished: usize) -> Option<Due> {
    let due = task.due?;
    let rep = task.repeat.as_ref()?;
    let rule = rep.rule()?;
    let date = match rep.from {
        RepeatFrom::Due => {
            let anchor = rep.start.unwrap_or(due.date).min(due.date);
            let after = due.date.max(today).add_days(1);
            rule.dates(anchor, after).next()?
        }
        RepeatFrom::Done => {
            // An interval past 100 years is not a repeat (and would overflow).
            let n = i64::from(rule.interval.max(1));
            let (days, months) = match rule.freq {
                Freq::Daily => (n, 0),
                Freq::Weekly => (7 * n, 0),
                Freq::Monthly => (0, n),
                Freq::Yearly => (0, 12 * n),
            };
            if days > 36_600 || months > 1_200 {
                return None;
            }
            let next = if months > 0 {
                today.add_months(to_int::<i32>(months))
            } else {
                today.add_days(days)
            };
            if rule.until.is_some_and(|u| next > u)
                || rule
                    .count
                    .is_some_and(|c| finished as u64 + 1 >= u64::from(c))
            {
                return None;
            }
            next
        }
    };
    Some(Due {
        date,
        time: due.time,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Repeat;
    use glasslet_cal_core::rule::Rule;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }
    fn task(due: Due, rrule: &str, from: RepeatFrom) -> Task {
        let parsed = Rule::parse(rrule).unwrap();
        Task {
            id: "T".into(),
            due: Some(due),
            repeat: Some(Repeat::new(&parsed, from, Some(due.date))),
            ..Task::default()
        }
    }

    #[test]
    fn from_due() {
        // Weekly on Thursday, due Thu 12/3 14:00.
        let t = task(
            Due::at(d("2026-12-03"), 14, 0),
            "FREQ=WEEKLY;BYDAY=TH",
            RepeatFrom::Due,
        );
        // Finished on time: next Thursday, same time.
        assert_eq!(
            next_due(&t, d("2026-12-03"), 0),
            Some(Due::at(d("2026-12-10"), 14, 0))
        );
        // Finished early (Tuesday): still the next one, not the same again.
        assert_eq!(
            next_due(&t, d("2026-12-01"), 0),
            Some(Due::at(d("2026-12-10"), 14, 0))
        );
        // Three weeks late: missed ones do not stack.
        assert_eq!(
            next_due(&t, d("2026-12-24"), 0),
            Some(Due::at(d("2026-12-31"), 14, 0))
        );
        assert_eq!(
            next_due(&t, d("2026-12-25"), 0),
            Some(Due::at(d("2026-12-31"), 14, 0))
        );
    }

    #[test]
    fn from_done() {
        let t = task(
            Due::day(d("2026-12-03")),
            "FREQ=DAILY;INTERVAL=3",
            RepeatFrom::Done,
        );
        assert_eq!(
            next_due(&t, d("2026-12-05"), 0),
            Some(Due::day(d("2026-12-08")))
        );
        let t = task(Due::day(d("2027-01-31")), "FREQ=MONTHLY", RepeatFrom::Done);
        assert_eq!(
            next_due(&t, d("2027-01-31"), 0),
            Some(Due::day(d("2027-02-28")))
        );
    }

    #[test]
    fn ends_and_month_ends() {
        // COUNT=3: the third finish has no next.
        let t = task(
            Due::day(d("2026-12-01")),
            "FREQ=DAILY;COUNT=3",
            RepeatFrom::Due,
        );
        assert_eq!(
            next_due(&t, d("2026-12-01"), 0),
            Some(Due::day(d("2026-12-02")))
        );
        let mut t2 = t.clone();
        t2.due = Some(Due::day(d("2026-12-03")));
        assert_eq!(next_due(&t2, d("2026-12-03"), 2), None);
        // UNTIL.
        let t = task(
            Due::day(d("2026-12-01")),
            "FREQ=WEEKLY;UNTIL=20261210",
            RepeatFrom::Due,
        );
        assert_eq!(
            next_due(&t, d("2026-12-01"), 0),
            Some(Due::day(d("2026-12-08")))
        );
        assert_eq!(next_due(&t, d("2026-12-08"), 1), None);
        let t = task(
            Due::day(d("2026-12-01")),
            "FREQ=DAILY;COUNT=2",
            RepeatFrom::Done,
        );
        assert_eq!(next_due(&t, d("2026-12-01"), 1), None);
        // The month's last day.
        let t = task(
            Due::day(d("2027-01-31")),
            "FREQ=MONTHLY;BYMONTHDAY=-1",
            RepeatFrom::Due,
        );
        assert_eq!(
            next_due(&t, d("2027-01-31"), 0),
            Some(Due::day(d("2027-02-28")))
        );
        // No repeat, no next.
        assert_eq!(
            next_due(
                &Task {
                    due: Some(Due::day(d("2026-12-01"))),
                    ..Task::default()
                },
                d("2026-12-01"),
                0
            ),
            None
        );
    }
}
