//! Timers and stopwatches, any number of each (CLOCK-DESIGN §3.3, §3.4).
//!
//! Times are milliseconds on the caller's clock. The app passes a steady
//! clock (the wall time at start plus a monotonic count), so a change of the
//! system time never stretches a running timer or stopwatch; what is saved
//! still reads as wall time, so they carry on after a restart.

use glasslet_num::{to_f32, to_f64};
use glasslet_shell::reminders::Open;
use serde_json::{Value, json};
use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq)]
pub struct Timer {
    pub id: String,
    pub label: String,
    /// The set length.
    pub dur: i64,
    /// Running: when it ends.
    pub ends_at: Option<i64>,
    /// Not running: what is left.
    pub remain: i64,
    /// Starts again when it ends ("every 50 minutes").
    pub repeat: bool,
    /// Started for something in another app (a Todo item).
    pub link: Option<Open>,
    /// It ended at this time and is waiting to be cleared.
    pub done_at: Option<i64>,
}

impl Timer {
    #[must_use]
    pub fn new(id: String, dur: i64, label: String) -> Timer {
        Timer {
            id,
            label,
            dur,
            ends_at: None,
            remain: dur,
            repeat: false,
            link: None,
            done_at: None,
        }
    }

    #[must_use]
    pub fn running(&self) -> bool {
        self.ends_at.is_some()
    }

    #[must_use]
    pub fn remaining(&self, now: i64) -> i64 {
        self.ends_at.map_or(self.remain, |e| (e - now).max(0))
    }

    /// 0.0 at the start, 1.0 at the end.
    #[must_use]
    pub fn progress(&self, now: i64) -> f32 {
        if self.dur <= 0 {
            return 1.0;
        }
        to_f32((1.0 - to_f64(self.remaining(now)) / to_f64(self.dur)).clamp(0.0, 1.0))
    }

    pub fn start(&mut self, now: i64) {
        if self.remain <= 0 {
            self.remain = self.dur;
        }
        self.ends_at = Some(now + self.remain);
        self.done_at = None;
    }

    pub fn pause(&mut self, now: i64) {
        self.remain = self.remaining(now);
        self.ends_at = None;
    }

    pub fn toggle(&mut self, now: i64) {
        if self.running() {
            self.pause(now);
        } else {
            self.start(now);
        }
    }

    pub fn reset(&mut self) {
        self.ends_at = None;
        self.remain = self.dur;
        self.done_at = None;
    }

    /// +1 min, +5 min. A finished timer starts again with the added time.
    pub fn add(&mut self, ms: i64, now: i64) {
        if let Some(e) = self.ends_at.as_mut() {
            *e += ms;
        } else if self.done_at.is_some() {
            self.remain = ms;
            self.dur = self.dur.max(ms);
            self.start(now);
            return;
        } else {
            self.remain += ms;
        }
        let left = self.remaining(now);
        if left > self.dur {
            self.dur = left;
        }
    }

    /// Ends it if its time has come: true once, when it ends. A repeating
    /// timer starts its next round from where the last one ended.
    pub fn tick(&mut self, now: i64) -> bool {
        let Some(e) = self.ends_at else { return false };
        if now < e {
            return false;
        }
        self.done_at = Some(e);
        if self.repeat && self.dur > 0 {
            let mut next = e + self.dur;
            while next <= now {
                next += self.dur;
            }
            self.ends_at = Some(next);
        } else {
            self.ends_at = None;
            self.remain = 0;
        }
        true
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id, "label": self.label, "dur_ms": self.dur,
            "ends_at": self.ends_at, "remain_ms": self.remain, "repeat": self.repeat,
            "link": self.link.as_ref().map(|l| json!({"app": l.app, "id": l.id})),
            "done_at": self.done_at,
        })
    }

    pub fn from_json(v: &Value) -> Option<Timer> {
        let link = v.get("link").and_then(Value::as_object).and_then(|m| {
            Some(Open {
                app: m.get("app")?.as_str()?.into(),
                id: m.get("id")?.as_str()?.into(),
            })
        });
        Some(Timer {
            id: v.get("id")?.as_str()?.to_string(),
            label: v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            dur: v.get("dur_ms")?.as_i64()?,
            ends_at: v.get("ends_at").and_then(Value::as_i64),
            remain: v.get("remain_ms").and_then(Value::as_i64).unwrap_or(0),
            repeat: v.get("repeat").and_then(Value::as_bool).unwrap_or(false),
            link,
            done_at: v.get("done_at").and_then(Value::as_i64),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stopwatch {
    pub id: String,
    pub label: String,
    /// Time gathered before the current run.
    pub acc: i64,
    /// Running since.
    pub run_since: Option<i64>,
    /// Lap marks, as total times.
    pub laps: Vec<i64>,
}

impl Stopwatch {
    #[must_use]
    pub fn new(id: String, label: String) -> Stopwatch {
        Stopwatch {
            id,
            label,
            acc: 0,
            run_since: None,
            laps: Vec::new(),
        }
    }

    #[must_use]
    pub fn running(&self) -> bool {
        self.run_since.is_some()
    }

    #[must_use]
    pub fn elapsed(&self, now: i64) -> i64 {
        self.acc + self.run_since.map_or(0, |s| (now - s).max(0))
    }

    pub fn toggle(&mut self, now: i64) {
        match self.run_since.take() {
            Some(s) => self.acc += (now - s).max(0),
            None => self.run_since = Some(now),
        }
    }

    pub fn lap(&mut self, now: i64) {
        let t = self.elapsed(now);
        if t > 0 {
            self.laps.push(t);
        }
    }

    pub fn reset(&mut self) {
        self.acc = 0;
        self.run_since = None;
        self.laps.clear();
    }

    /// Each lap's own length (not the running total).
    #[must_use]
    pub fn splits(&self) -> Vec<i64> {
        let mut prev = 0;
        self.laps
            .iter()
            .map(|t| {
                let s = t - prev;
                prev = *t;
                s
            })
            .collect()
    }

    /// The indexes of the fastest and slowest lap (with at least two laps).
    #[must_use]
    pub fn extremes(&self) -> Option<(usize, usize)> {
        let s = self.splits();
        if s.len() < 2 {
            return None;
        }
        let min = s.iter().enumerate().min_by_key(|(_, v)| **v)?.0;
        let max = s.iter().enumerate().max_by_key(|(_, v)| **v)?.0;
        Some((min, max))
    }

    /// Laps as tab-separated text (number, lap, total), for the clipboard.
    #[must_use]
    pub fn laps_tsv(&self, csv: bool) -> String {
        let sep = if csv { "," } else { "\t" };
        let mut out = format!("#{sep}lap{sep}total\n");
        for (i, (s, t)) in self.splits().iter().zip(&self.laps).enumerate() {
            let _ = writeln!(
                out,
                "{}{sep}{}{sep}{}",
                i + 1,
                crate::fmt::stopwatch(*s),
                crate::fmt::stopwatch(*t)
            );
        }
        out
    }

    /// Laps as an md table (for a new memo).
    #[must_use]
    pub fn laps_md(&self, title: &str) -> String {
        let mut out = format!("# {title}\n\n| # | lap | total |\n|---|---|---|\n");
        for (i, (s, t)) in self.splits().iter().zip(&self.laps).enumerate() {
            let _ = writeln!(
                out,
                "| {} | {} | {} |",
                i + 1,
                crate::fmt::stopwatch(*s),
                crate::fmt::stopwatch(*t)
            );
        }
        out
    }

    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({"id": self.id, "label": self.label, "acc_ms": self.acc, "run_since": self.run_since, "laps": self.laps})
    }

    pub fn from_json(v: &Value) -> Option<Stopwatch> {
        Some(Stopwatch {
            id: v.get("id")?.as_str()?.to_string(),
            label: v
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            acc: v.get("acc_ms").and_then(Value::as_i64).unwrap_or(0),
            run_since: v.get("run_since").and_then(Value::as_i64),
            laps: v
                .get("laps")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_i64).collect())
                .unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_pause_resume_and_end() {
        let mut t = Timer::new("t".into(), 60_000, String::new());
        t.start(1_000);
        assert_eq!(t.remaining(31_000), 30_000);
        t.pause(31_000);
        assert_eq!(t.remaining(999_999), 30_000, "paused time does not move");
        t.start(100_000);
        assert!(!t.tick(129_999));
        assert!(t.tick(130_000));
        assert_eq!(t.done_at, Some(130_000));
        assert!(!t.running());
        assert!(!t.tick(200_000), "rings once");
    }

    #[test]
    fn timer_repeats_and_survives_a_restart() {
        let mut t = Timer::new("t".into(), 10_000, "stretch".into());
        t.repeat = true;
        t.start(0);
        assert!(t.tick(35_000));
        assert_eq!(
            t.ends_at,
            Some(40_000),
            "next round lines up with the old ends"
        );
        let back = Timer::from_json(&t.to_json()).unwrap();
        assert_eq!(back, t);
    }

    #[test]
    fn timer_add_time() {
        let mut t = Timer::new("t".into(), 60_000, String::new());
        t.start(0);
        t.add(300_000, 10_000);
        assert_eq!(t.remaining(10_000), 350_000);
        assert_eq!(t.dur, 350_000, "the ring stays full");
        t.tick(360_000);
        t.add(60_000, 400_000);
        assert!(t.running());
        assert_eq!(t.remaining(400_000), 60_000);
    }

    #[test]
    fn stopwatch_laps() {
        let mut s = Stopwatch::new("s".into(), String::new());
        s.toggle(0);
        s.lap(10_000);
        s.lap(15_000);
        s.lap(30_000);
        s.toggle(40_000);
        assert_eq!(s.elapsed(99_999), 40_000);
        assert_eq!(s.splits(), vec![10_000, 5_000, 15_000]);
        assert_eq!(s.extremes(), Some((1, 2)));
        assert!(
            s.laps_tsv(false)
                .lines()
                .nth(2)
                .unwrap()
                .starts_with("2\t00:05.00")
        );
        assert_eq!(Stopwatch::from_json(&s.to_json()).unwrap(), s);
    }
}
