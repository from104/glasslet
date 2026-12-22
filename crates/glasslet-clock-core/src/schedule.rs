//! Which alarm rings next, and what rang while the app was not looking.
//!
//! The next time of every alarm is computed once and kept sorted; it is
//! computed again only for an alarm that rang or changed (CLOCK-DESIGN §5),
//! so thousands of alarms cost nothing between ringings.

use crate::alarm::Alarm;
use glasslet_cal_core::holidays::Holidays;

/// What `due` found for one alarm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fire {
    /// Ring now; `late` ms after its time (0 when on time).
    Ring { id: String, at: i64, late: i64 },
    /// Its time passed too long ago (sleep, PC off): say so, do not ring.
    /// Only the last missed ringing of each alarm is reported.
    Missed { id: String, at: i64 },
}

#[derive(Default)]
pub struct Schedule {
    /// (next instant, alarm id), soonest first.
    next: Vec<(i64, String)>,
}

impl Schedule {
    /// Compute every alarm's next ringing after `now`.
    #[must_use]
    pub fn build(alarms: &[Alarm], holidays: &Holidays, now: i64) -> Schedule {
        let mut next: Vec<(i64, String)> = alarms
            .iter()
            .filter(|a| a.on)
            .filter_map(|a| a.next_after(now, holidays).map(|(t, _)| (t, a.id.clone())))
            .collect();
        next.sort();
        Schedule { next }
    }

    /// The soonest (instant, id).
    #[must_use]
    pub fn first(&self) -> Option<(i64, &str)> {
        self.next.first().map(|(t, id)| (*t, id.as_str()))
    }

    /// The next ringing of one alarm.
    #[must_use]
    pub fn of(&self, id: &str) -> Option<i64> {
        self.next.iter().find(|(_, i)| i == id).map(|(t, _)| *t)
    }

    /// All (instant, id), soonest first.
    #[must_use]
    pub fn all(&self) -> &[(i64, String)] {
        &self.next
    }

    /// Recompute one alarm (it was added, edited, switched or rang).
    pub fn update(&mut self, alarm: Option<&Alarm>, id: &str, holidays: &Holidays, after: i64) {
        self.next.retain(|(_, i)| i != id);
        if let Some(a) = alarm.filter(|a| a.on)
            && let Some((t, _)) = a.next_after(after, holidays)
        {
            let at = self.next.partition_point(|x| x.0 <= t);
            self.next.insert(at, (t, id.to_string()));
        }
    }

    /// Every alarm whose time is at or before `now`: rung when it is at
    /// most `window` ms late, else missed. Each such alarm is moved on to
    /// its next ringing after `now`. `find` looks an alarm up by id.
    pub fn due<'a>(
        &mut self,
        now: i64,
        window: i64,
        holidays: &Holidays,
        find: impl Fn(&str) -> Option<&'a Alarm>,
    ) -> Vec<Fire> {
        let n = self.next.partition_point(|x| x.0 <= now);
        let due: Vec<(i64, String)> = self.next.drain(..n).collect();
        let mut out = Vec::new();
        for (first, id) in due {
            let Some(a) = find(&id) else { continue };
            // After a long sleep a daily alarm passed several times: the last.
            let mut last = first;
            let mut guard = 0;
            while let Some((t, _)) = a.next_after(last, holidays) {
                if t > now || guard > 10_000 {
                    break;
                }
                last = t;
                guard += 1;
            }
            out.push(if now - last <= window {
                Fire::Ring {
                    id: id.clone(),
                    at: last,
                    late: now - last,
                }
            } else {
                Fire::Missed {
                    id: id.clone(),
                    at: last,
                }
            });
            self.update(Some(a), &id, holidays, now);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone;
    use glasslet_cal_core::Date;
    use glasslet_cal_core::rule::Rule;

    /// A time in December 2026 in Seoul.
    fn at(day: u8, h: u8, m: u8) -> i64 {
        let day = Date::new(2026, 12, day).unwrap();
        zone::instant(day, h, m, &zone::zone("Asia/Seoul")).unwrap()
    }
    fn daily(id: &str, h: u8, m: u8) -> Alarm {
        let mut a = Alarm::new(id.into(), h, m, Date::new(2026, 1, 1).unwrap());
        a.tz = "Asia/Seoul".into();
        a.rule = Some(Rule::daily());
        a
    }

    #[test]
    fn rings_on_time_late_or_is_missed_once() {
        let h = Holidays::builtin();
        let mut off = daily("off", 7, 0);
        off.on = false;
        let alarms = [daily("a", 7, 30), daily("b", 9, 0), off];
        let ring = |at, late| Fire::Ring {
            id: "a".into(),
            at,
            late,
        };
        let missed = |id: &str, at| Fire::Missed { id: id.into(), at };
        for (now, want, next) in [
            (at(1, 7, 30), vec![ring(at(1, 7, 30), 0)], at(2, 7, 30)),
            (
                at(1, 7, 37),
                vec![ring(at(1, 7, 30), 420_000)],
                at(2, 7, 30),
            ),
            // Asleep for three days: one "missed" each, the last one.
            (
                at(4, 12, 0),
                vec![missed("a", at(4, 7, 30)), missed("b", at(4, 9, 0))],
                at(5, 7, 30),
            ),
        ] {
            let mut s = Schedule::build(&alarms, &h, at(1, 6, 0));
            assert_eq!(s.first().unwrap().1, "a");
            let fires = s.due(now, 600_000, &h, |id| alarms.iter().find(|a| a.id == id));
            assert_eq!(fires, want);
            assert_eq!((s.of("a"), s.of("off")), (Some(next), None));
        }
    }
}
