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

    fn task(due: &str, rrule: &str, from: RepeatFrom) -> Task {
        let due = Due::parse(due).unwrap();
        let parsed = Rule::parse(&format!("FREQ={rrule}")).unwrap();
        Task {
            due: Some(due),
            repeat: Some(Repeat::new(&parsed, from, Some(due.date))),
            ..Task::default()
        }
    }
    /// The due after finishing `t` on `on`; "" = the repeat ends.
    fn next(t: &Task, on: &str, finished: usize) -> String {
        let next = next_due(t, Date::parse(on).unwrap(), finished);
        next.map(|d| d.text()).unwrap_or_default()
    }

    #[test]
    fn from_due_and_from_done() {
        let t = task("2026-12-03T14:00", "WEEKLY;BYDAY=TH", RepeatFrom::Due);
        for (on, want) in [
            ("2026-12-03", "2026-12-10T14:00"),
            ("2026-12-01", "2026-12-10T14:00"), // early: not the same again
            ("2026-12-24", "2026-12-31T14:00"), // late: missed ones do not stack
        ] {
            assert_eq!(next(&t, on, 0), want, "{on}");
        }
        let t = task("2027-01-31", "MONTHLY;BYMONTHDAY=-1", RepeatFrom::Due);
        assert_eq!(next(&t, "2027-01-31", 0), "2027-02-28");
        // From the day it was done.
        let t = task("2026-12-03", "DAILY;INTERVAL=3", RepeatFrom::Done);
        assert_eq!(next(&t, "2026-12-05", 0), "2026-12-08");
    }

    #[test]
    fn count_and_until_end_it() {
        for from in [RepeatFrom::Due, RepeatFrom::Done] {
            let mut t = task("2026-12-01", "DAILY;COUNT=2", from);
            assert_eq!(next(&t, "2026-12-01", 0), "2026-12-02");
            t.due = Due::parse("2026-12-02");
            assert_eq!(next(&t, "2026-12-02", 1), "");
        }
        let t = task("2026-12-01", "WEEKLY;UNTIL=20261210", RepeatFrom::Due);
        assert_eq!(next(&t, "2026-12-01", 0), "2026-12-08");
        assert_eq!(next(&t, "2026-12-08", 1), "");
    }
}
