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

    fn at(y: i32, m: u8, d: u8, h: u8, mi: u8) -> i64 {
        zone::instant(
            Date::new(y, m, d).unwrap(),
            h,
            mi,
            &zone::zone("Asia/Seoul"),
        )
        .unwrap()
    }

    fn daily(id: &str, h: u8, m: u8) -> Alarm {
        let mut a = Alarm::new(id.into(), h, m, Date::new(2026, 1, 1).unwrap());
        a.tz = "Asia/Seoul".into();
        a.rule = Some(Rule::daily());
        a
    }

    #[test]
    fn rings_on_time_and_moves_on() {
        let h = Holidays::builtin();
        let alarms = vec![daily("a", 7, 30), daily("b", 9, 0)];
        let mut s = Schedule::build(&alarms, &h, at(2026, 12, 1, 6, 0));
        assert_eq!(s.first().unwrap().1, "a");
        let fires = s.due(at(2026, 12, 1, 7, 30), 600_000, &h, |id| {
            alarms.iter().find(|a| a.id == id)
        });
        assert_eq!(
            fires,
            vec![Fire::Ring {
                id: "a".into(),
                at: at(2026, 12, 1, 7, 30),
                late: 0
            }]
        );
        assert_eq!(s.first().unwrap().1, "b");
        assert_eq!(s.of("a"), Some(at(2026, 12, 2, 7, 30)));
    }

    #[test]
    fn late_within_window_rings_beyond_is_missed_once() {
        let h = Holidays::builtin();
        let alarms = vec![daily("a", 7, 30)];
        let mut s = Schedule::build(&alarms, &h, at(2026, 12, 1, 6, 0));
        let f = s.due(at(2026, 12, 1, 7, 37), 600_000, &h, |id| {
            alarms.iter().find(|a| a.id == id)
        });
        assert!(matches!(f[0], Fire::Ring { late: 420_000, .. }));
        // Asleep for three days: one "missed", the last one.
        let mut s = Schedule::build(&alarms, &h, at(2026, 12, 1, 6, 0));
        let f = s.due(at(2026, 12, 4, 12, 0), 600_000, &h, |id| {
            alarms.iter().find(|a| a.id == id)
        });
        assert_eq!(
            f,
            vec![Fire::Missed {
                id: "a".into(),
                at: at(2026, 12, 4, 7, 30)
            }]
        );
        assert_eq!(s.of("a"), Some(at(2026, 12, 5, 7, 30)));
    }

    #[test]
    fn off_alarms_never_ring() {
        let h = Holidays::builtin();
        let mut a = daily("a", 7, 30);
        a.on = false;
        let s = Schedule::build(&[a], &h, at(2026, 12, 1, 6, 0));
        assert!(s.first().is_none());
    }
}
