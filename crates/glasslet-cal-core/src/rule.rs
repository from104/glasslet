//! Repeat rules: an RFC 5545 RRULE subset plus a Korean lunar extension.
//!
//! Supported parts: `FREQ` (DAILY, WEEKLY, MONTHLY, YEARLY), `INTERVAL`,
//! `BYDAY` (with ±n), `BYMONTHDAY` (negative = from the month's end),
//! `BYMONTH`, `UNTIL`, `COUNT` and `WKST=MO`. EXDATEs and the lunar part
//! live in the struct, not in the RRULE string.

use crate::{Date, days_in_month, lunar};
use glasslet_num::to_int;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// Which lunar months a lunar rule fires in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeapMode {
    /// Only the normal month.
    Normal,
    /// The normal month and, when the year has one, the leap month of the same number.
    Both,
}

/// The lunar part of a rule (stored as `{"lunar":{"month":3,"day":15,"leap":"normal"}}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LunarRule {
    /// `None` = every lunar month.
    pub month: Option<u8>,
    pub day: u8,
    pub leap: LeapMode,
}

/// A repeat rule. `start` (DTSTART) is passed to [`Rule::dates`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub freq: Freq,
    /// Every n-th period; 0 is treated as 1.
    pub interval: u32,
    /// `(n, weekday)`, weekday 0 = Monday; n = 0 every, 1..5 nth, -1 last
    /// (-5..-1 count from the end; YEARLY without BYMONTH takes ±1..53 in the year).
    pub by_day: Vec<(i8, u8)>,
    /// 1..31, or -1 = last day (-31..-1 count from the end).
    pub by_month_day: Vec<i8>,
    pub by_month: Vec<u8>,
    /// Last allowed date (inclusive).
    pub until: Option<Date>,
    /// Number of occurrences counted from `start`, EXDATEs included.
    pub count: Option<u32>,
    pub exdates: Vec<Date>,
    pub lunar: Option<LunarRule>,
}

const WEEKDAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
/// How far past the last useful date a search goes before it gives up.
const HORIZON_DAYS: i64 = 400 * 366;

impl Rule {
    fn empty(freq: Freq) -> Rule {
        Rule {
            freq,
            interval: 1,
            by_day: Vec::new(),
            by_month_day: Vec::new(),
            by_month: Vec::new(),
            until: None,
            count: None,
            exdates: Vec::new(),
            lunar: None,
        }
    }

    /// Every day.
    #[must_use]
    pub fn daily() -> Rule {
        Rule::empty(Freq::Daily)
    }

    /// Every week on the given weekdays (0 = Monday); empty = the start's weekday.
    #[must_use]
    pub fn weekly(days: &[u8]) -> Rule {
        Rule {
            by_day: days.iter().map(|&d| (0, d)).collect(),
            ..Rule::empty(Freq::Weekly)
        }
    }

    /// Lunar `month`/`day` every lunar year (FREQ=YEARLY).
    #[must_use]
    pub fn lunar_yearly(month: u8, day: u8, leap: LeapMode) -> Rule {
        Rule {
            lunar: Some(LunarRule {
                month: Some(month),
                day,
                leap,
            }),
            ..Rule::empty(Freq::Yearly)
        }
    }

    /// Lunar `day` every lunar month (FREQ=MONTHLY).
    #[must_use]
    pub fn lunar_monthly(day: u8, leap: LeapMode) -> Rule {
        Rule {
            lunar: Some(LunarRule {
                month: None,
                day,
                leap,
            }),
            ..Rule::empty(Freq::Monthly)
        }
    }

    /// Parses an RRULE value such as
    /// `FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,-1FR;UNTIL=20271231` (an `RRULE:`
    /// prefix is allowed; UNTIL may be a date or a date-time, whose date part
    /// is kept). Unsupported parts are an error, so nothing is silently lost.
    ///
    /// # Errors
    ///
    /// When the text is not ASCII, a part is unknown or malformed, or `FREQ` is missing or unsupported.
    pub fn parse(rrule: &str) -> Result<Rule, String> {
        let s = rrule.trim();
        if !s.is_ascii() {
            return Err("non-ASCII text in the parsed".into());
        }
        let s = if s.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("RRULE:")) {
            &s[6..]
        } else {
            s
        };
        let mut freq = None;
        let mut parsed = Rule::empty(Freq::Daily);
        for part in s.split(';').filter(|p| !p.is_empty()) {
            let (key, v) = part
                .split_once('=')
                .ok_or_else(|| format!("bad part \"{part}\""))?;
            let v = v.trim();
            let bad = || format!("bad {key} \"{v}\"");
            match key.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    freq = Some(match v.to_ascii_uppercase().as_str() {
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        _ => return Err(format!("unsupported FREQ \"{v}\"")),
                    });
                }
                "INTERVAL" => {
                    parsed.interval = v.parse().ok().filter(|&n| n >= 1).ok_or_else(bad)?;
                }
                "COUNT" => parsed.count = Some(v.parse().ok().filter(|&n| n >= 1).ok_or_else(bad)?),
                "UNTIL" => {
                    let date = v
                        .get(..8)
                        .filter(|_| v.len() == 8 || v.as_bytes()[8] == b'T');
                    parsed.until = Some(
                        date.and_then(Date::parse_compact)
                            .or_else(|| Date::parse(v))
                            .ok_or_else(bad)?,
                    );
                }
                "BYDAY" => {
                    for item in v.split(',') {
                        let item = item.trim().to_ascii_uppercase();
                        let (num, wd) = item.split_at(item.len().saturating_sub(2));
                        let wd =
                            to_int::<u8>(WEEKDAYS.iter().position(|&w| w == wd).ok_or_else(bad)?);
                        let n: i8 = if num.is_empty() {
                            0
                        } else {
                            num.trim_start_matches('+').parse().map_err(|_| bad())?
                        };
                        if n.unsigned_abs() > 53 || (!num.is_empty() && n == 0) {
                            return Err(bad());
                        }
                        parsed.by_day.push((n, wd));
                    }
                }
                "BYMONTHDAY" => {
                    for item in v.split(',') {
                        let n: i8 = item.trim().parse().map_err(|_| bad())?;
                        if n == 0 || n.unsigned_abs() > 31 {
                            return Err(bad());
                        }
                        parsed.by_month_day.push(n);
                    }
                }
                "BYMONTH" => {
                    for item in v.split(',') {
                        parsed.by_month.push(
                            item.trim()
                                .parse()
                                .ok()
                                .filter(|m| (1..=12).contains(m))
                                .ok_or_else(bad)?,
                        );
                    }
                }
                "WKST" if v.eq_ignore_ascii_case("MO") => {}
                other => return Err(format!("unsupported part \"{other}\"")),
            }
        }
        // RFC 5545 forbids UNTIL with COUNT; both are accepted here and the
        // series ends at whichever comes first.
        parsed.freq = freq.ok_or("FREQ is missing")?;
        Ok(parsed)
    }

    /// The RRULE value (without `RRULE:`); the lunar part and EXDATEs are not included.
    pub fn to_rrule(&self) -> String {
        let freq = match self.freq {
            Freq::Daily => "DAILY",
            Freq::Weekly => "WEEKLY",
            Freq::Monthly => "MONTHLY",
            Freq::Yearly => "YEARLY",
        };
        let mut s = format!("FREQ={freq}");
        if self.interval > 1 {
            let _ = write!(s, ";INTERVAL={}", self.interval);
        }
        let join = |it: Vec<String>| it.join(",");
        if !self.by_day.is_empty() {
            let days = self.by_day.iter().map(|&(n, d)| {
                let w = WEEKDAYS[usize::from(d % 7)];
                if n == 0 {
                    w.to_string()
                } else {
                    format!("{n}{w}")
                }
            });
            let _ = write!(s, ";BYDAY={}", join(days.collect()));
        }
        if !self.by_month_day.is_empty() {
            let _ = write!(
                s,
                ";BYMONTHDAY={}",
                join(self.by_month_day.iter().map(i8::to_string).collect())
            );
        }
        if !self.by_month.is_empty() {
            let _ = write!(
                s,
                ";BYMONTH={}",
                join(self.by_month.iter().map(u8::to_string).collect())
            );
        }
        if let Some(u) = self.until {
            let _ = write!(s, ";UNTIL={}", u.to_compact());
        }
        if let Some(c) = self.count {
            let _ = write!(s, ";COUNT={c}");
        }
        s
    }

    /// Occurrence dates on or after `from`, in order, for a series that
    /// starts at `start` (DTSTART).
    ///
    /// - `start` anchors INTERVAL (the day, the Monday-based week, the month
    ///   or the year of `start`) and COUNT. `start` is an occurrence only if
    ///   it matches the rule; dates before `start` never are.
    /// - Without BY* parts the rule repeats `start`'s weekday (WEEKLY), day of
    ///   month (MONTHLY) or month and day (YEARLY); a month without that day
    ///   is skipped, not clamped (RFC 5545).
    /// - YEARLY with BYMONTHDAY but no BYMONTH means those days in every
    ///   month; with BYDAY only, ±n counts within the year.
    /// - EXDATEs are left out but still use up COUNT. UNTIL is inclusive.
    /// - Lunar rules: FREQ=YEARLY fires on lunar `month`/`day` every
    ///   INTERVAL lunar years (`month` None = `start`'s lunar month); any
    ///   other FREQ fires on lunar `day` every INTERVAL lunar months. With
    ///   [`LeapMode::Normal`] leap months are skipped and not counted; with
    ///   [`LeapMode::Both`] they fire and count. Day 30 in a 29-day month
    ///   falls on day 29. The solar BY* parts are ignored.
    /// - A rule that cannot match ends the iterator: solar searches stop 400
    ///   years past the last date found (or `start`/`from`), lunar ones at
    ///   the end of the lunar table (2050-12-31).
    pub fn dates(&self, start: Date, from: Date) -> impl Iterator<Item = Date> + '_ {
        Dates::new(self, start, from)
    }

    /// The first occurrence on or after `from`.
    #[must_use]
    pub fn next_on_or_after(&self, start: Date, from: Date) -> Option<Date> {
        self.dates(start, from).next()
    }

    /// A short phrase such as "2주마다 화" or "Every 2 weeks on Tue";
    /// `lang` "ko" is Korean, anything else English.
    #[must_use]
    pub fn describe(&self, lang: &str) -> String {
        crate::phrase::describe(self, lang)
    }
}

/// Lunar iteration state: the period index maps to a lunar year or month ordinal.
#[derive(Clone, Copy)]
enum LunarKind {
    /// First lunar year, month.
    Yearly(i32, u8),
    /// First month ordinal; counts leap months when true.
    Monthly(i64, bool),
}

/// Candidates of one period: one day, week or month, so at most 31
/// distinct days. Kept inline so an iterator never allocates.
#[derive(Clone, Copy)]
struct Buf {
    d: [Date; 31],
    len: usize,
}

impl Buf {
    const EMPTY: Buf = Buf {
        d: [Date { y: 0, m: 1, d: 1 }; 31],
        len: 0,
    };

    fn push(&mut self, x: Date) {
        if self.len < 31 && !self.d[..self.len].contains(&x) {
            self.d[self.len] = x;
            self.len += 1;
        }
    }
}

struct Dates<'a> {
    rule: &'a Rule,
    start: Date,
    interval: i64,
    /// Next period index (YEARLY: 12 per year, one per month).
    p: i64,
    buf: Buf,
    pos: usize,
    count_left: Option<u32>,
    horizon: i64,
    from: Date,
    lunar: Option<(LunarKind, u8, LeapMode)>,
    /// YEARLY: bit m set = month m is expanded.
    months: u16,
    done: bool,
}

fn month_index(d: Date) -> i64 {
    i64::from(d.y) * 12 + i64::from(d.m) - 1
}

fn week_start(d: Date) -> i64 {
    d.days() - i64::from(d.weekday())
}

/// True if some BYMONTH/BYMONTHDAY pair exists in some year.
fn feasible(r: &Rule) -> bool {
    r.by_month_day.is_empty()
        || (1..=12u8).any(|m| {
            (r.by_month.is_empty() || r.by_month.contains(&m))
                && r.by_month_day
                    .iter()
                    .any(|&md| md.unsigned_abs() <= days_in_month(2000, m))
        })
}

impl<'a> Dates<'a> {
    fn new(rule: &'a Rule, start: Date, from: Date) -> Dates<'a> {
        let interval = i64::from(rule.interval.max(1));
        let months = if !rule.by_month.is_empty() {
            rule.by_month.iter().fold(0, |a, &m| a | 1 << m)
        } else if !rule.by_month_day.is_empty() || !rule.by_day.is_empty() {
            0x1ffe
        } else {
            1 << start.m
        };
        let mut it = Dates {
            rule,
            start,
            interval,
            p: 0,
            buf: Buf::EMPTY,
            pos: 0,
            count_left: rule.count,
            horizon: start.max(from).days() + HORIZON_DAYS,
            from,
            lunar: None,
            months,
            done: false,
        };
        if let Some(l) = &rule.lunar {
            it.init_lunar(l);
        } else {
            it.done = !feasible(rule);
            if rule.count.is_none() && from > start {
                it.p = match rule.freq {
                    Freq::Daily => (from.days() - start.days()) / interval,
                    Freq::Weekly => (week_start(from) - week_start(start)) / (7 * interval),
                    Freq::Monthly => (month_index(from) - month_index(start)) / interval,
                    Freq::Yearly => i64::from(from.y - start.y) / interval * 12,
                };
            }
            if rule.freq == Freq::Yearly {
                it.p = it.wanted_month_at_or_after(it.p);
            }
        }
        it
    }

    /// YEARLY: the first period index at or after `p` whose month is expanded.
    fn wanted_month_at_or_after(&self, p: i64) -> i64 {
        let m = to_int::<u32>(p.rem_euclid(12)); // 0-based month
        let ahead = u32::from(self.months >> 1) & 0xfff;
        let later = ahead >> m;
        if later != 0 {
            p + i64::from(later.trailing_zeros())
        } else {
            // First wanted month of the next year (`months` is never empty).
            p - i64::from(m) + 12 + i64::from(ahead.trailing_zeros())
        }
    }

    fn init_lunar(&mut self, l: &LunarRule) {
        if l.day == 0
            || l.day > 30
            || l.month.is_some_and(|m| !(1..=12).contains(&m))
            || self.start > lunar::LAST_DATE
        {
            self.done = true;
            return;
        }
        let s = lunar::to_lunar(self.start.max(lunar::FIRST_DATE)).expect("in range");
        let skip = self.rule.count.is_none() && self.from > self.start;
        if self.from > lunar::LAST_DATE {
            self.done = true;
            return;
        }
        let f = lunar::to_lunar(self.from.max(lunar::FIRST_DATE)).expect("in range");
        let kind = if self.rule.freq == Freq::Yearly {
            let month = l.month.unwrap_or(s.month);
            if skip {
                let gap = i64::from(f.year - s.year);
                // Skip `from`'s own year when its month is already past.
                let past = gap % self.interval == 0 && f.month > month;
                self.p = gap / self.interval + i64::from(past);
            }
            LunarKind::Yearly(s.year, month)
        } else {
            let both = l.leap == LeapMode::Both;
            let o = |x: lunar::LunarDate| {
                lunar::month_ordinal(x.year, x.month, x.leap, both).expect("valid")
            };
            if skip {
                let gap = o(f) - o(s);
                // Skip `from`'s own month when its day is already past
                // (and, without leap months, when `from` is in a leap month).
                let past = gap % self.interval == 0 && (f.day > l.day || (f.leap && !both));
                self.p = gap / self.interval + i64::from(past);
            }
            LunarKind::Monthly(o(s), both)
        };
        self.lunar = Some((kind, l.day, l.leap));
    }

    /// Fills `buf` with period `p`'s candidates in order. Returns the
    /// earliest date the period can hold, or `None` when there are no more periods.
    fn fill(&mut self, p: i64) -> Option<i64> {
        self.buf.len = 0;
        self.pos = 0;
        let first = if let Some((kind, day, leap)) = self.lunar {
            self.fill_lunar(kind, day, leap, p)?
        } else {
            self.fill_solar(p)?
        };
        self.buf.d[..self.buf.len].sort_unstable();
        Some(first)
    }

    fn fill_solar(&mut self, p: i64) -> Option<i64> {
        let rule = self.rule;
        let step = p * self.interval;
        let in_months = |m: u8| rule.by_month.is_empty() || rule.by_month.contains(&m);
        match rule.freq {
            Freq::Daily => {
                let d = self.start.add_days(step);
                if in_months(d.m) && day_matches(rule, d) {
                    self.buf.push(d);
                }
                Some(d.days())
            }
            Freq::Weekly => {
                let ws = week_start(self.start) + 7 * step;
                let mut mask = rule.by_day.iter().fold(0u8, |m, &(_, w)| m | 1 << (w % 7));
                if mask == 0 {
                    mask = 1 << self.start.weekday();
                }
                for w in (0..7).filter(|w| mask & 1 << w != 0) {
                    let d = Date::from_days(ws + i64::from(w));
                    if in_months(d.m)
                        && (rule.by_month_day.is_empty() || month_day_matches(rule, d))
                    {
                        self.buf.push(d);
                    }
                }
                Some(ws)
            }
            Freq::Monthly => {
                let mi = month_index(self.start) + step;
                let (y, m) = (
                    to_int::<i32>(mi.div_euclid(12)),
                    to_int::<u8>(mi.rem_euclid(12) + 1),
                );
                if in_months(m) {
                    expand_month(rule, self.start, y, m, &mut self.buf);
                }
                Some(Date { y, m, d: 1 }.days())
            }
            Freq::Yearly => {
                let y = i64::from(self.start.y) + p.div_euclid(12) * self.interval;
                let Ok(y) = i32::try_from(y) else { return None };
                let m = to_int::<u8>(p.rem_euclid(12) + 1);
                if self.months & 1 << m != 0 {
                    if rule.by_month.is_empty()
                        && rule.by_month_day.is_empty()
                        && !rule.by_day.is_empty()
                    {
                        expand_year_by_day(rule, y, m, &mut self.buf);
                    } else {
                        expand_month(rule, self.start, y, m, &mut self.buf);
                    }
                }
                Some(Date { y, m, d: 1 }.days())
            }
        }
    }

    fn fill_lunar(&mut self, kind: LunarKind, day: u8, leap: LeapMode, p: i64) -> Option<i64> {
        let at = |year: i32, month: u8, is_leap: bool| {
            let len = lunar::month_days(year, month, is_leap)?;
            lunar::to_solar(lunar::LunarDate {
                year,
                month,
                day: day.min(len),
                leap: is_leap,
            })
        };
        match kind {
            LunarKind::Yearly(y0, month) => {
                let year = i32::try_from(i64::from(y0) + p * self.interval).ok()?;
                let first = lunar::new_year(year)?;
                if let Some(d) = at(year, month, false) {
                    self.buf.push(d);
                }
                if leap == LeapMode::Both
                    && lunar::leap_month(year) == Some(month)
                    && let Some(d) = at(year, month, true)
                {
                    self.buf.push(d);
                }
                Some(first.days())
            }
            LunarKind::Monthly(o0, both) => {
                let (year, month, is_leap) =
                    lunar::month_from_ordinal(o0 + p * self.interval, both)?;
                let d = at(year, month, is_leap)?;
                self.buf.push(d);
                Some(d.days() - i64::from(day))
            }
        }
    }

    /// The next period index worth filling after `p`: YEARLY skips months
    /// it does not expand; DAILY with BYMONTH jumps to the next wanted month.
    fn next_period(&self, p: i64) -> i64 {
        let r = self.rule;
        if self.lunar.is_some() {
            return p + 1;
        }
        if r.freq == Freq::Yearly {
            return self.wanted_month_at_or_after(p + 1);
        }
        if r.freq != Freq::Daily || r.by_month.is_empty() {
            return p + 1;
        }
        let d = self.start.add_days(p * self.interval);
        if r.by_month.contains(&d.m) {
            return p + 1;
        }
        let mut first = Date {
            y: d.y,
            m: d.m,
            d: 1,
        };
        for _ in 0..12 {
            first = first.add_months(1);
            if r.by_month.contains(&first.m) {
                break;
            }
        }
        let gap = first.days() - self.start.days();
        (gap + self.interval - 1) / self.interval
    }
}

impl Iterator for Dates<'_> {
    type Item = Date;

    fn next(&mut self) -> Option<Date> {
        while !self.done {
            if self.pos < self.buf.len {
                let d = self.buf.d[self.pos];
                self.pos += 1;
                if d < self.start {
                    continue;
                }
                if self.rule.until.is_some_and(|u| d > u) {
                    break;
                }
                if let Some(c) = self.count_left {
                    if c == 0 {
                        break;
                    }
                    self.count_left = Some(c - 1);
                }
                if d < self.from || self.rule.exdates.contains(&d) {
                    continue;
                }
                self.horizon = d.days() + HORIZON_DAYS;
                return Some(d);
            }
            let p = self.p;
            match self.fill(p) {
                Some(first)
                    if first <= self.horizon
                        && self.rule.until.is_none_or(|u| first <= u.days()) =>
                {
                    self.p = self.next_period(p);
                }
                _ => break,
            }
        }
        self.done = true;
        None
    }
}

fn month_day_matches(r: &Rule, d: Date) -> bool {
    let dim = to_int::<i8>(days_in_month(d.y, d.m));
    r.by_month_day.iter().any(|&md| {
        if md > 0 {
            md == to_int::<i8>(d.d)
        } else {
            dim + 1 + md == to_int::<i8>(d.d)
        }
    })
}

/// DAILY filters: BYMONTHDAY and BYDAY weekdays (their ±n is ignored).
fn day_matches(r: &Rule, d: Date) -> bool {
    (r.by_month_day.is_empty() || month_day_matches(r, d))
        && (r.by_day.is_empty() || r.by_day.iter().any(|&(_, w)| w % 7 == d.weekday()))
}

/// The matching days of month `m` of `y`.
fn expand_month(r: &Rule, start: Date, y: i32, m: u8, out: &mut Buf) {
    let dim = days_in_month(y, m);
    if !r.by_month_day.is_empty() {
        for &md in &r.by_month_day {
            let d = if md > 0 {
                i32::from(md)
            } else {
                i32::from(dim) + 1 + i32::from(md)
            };
            if d >= 1 && d <= i32::from(dim) {
                let date = Date {
                    y,
                    m,
                    d: to_int::<u8>(d),
                };
                if r.by_day.is_empty() || r.by_day.iter().any(|&(_, w)| w % 7 == date.weekday()) {
                    out.push(date);
                }
            }
        }
    } else if !r.by_day.is_empty() {
        let fw = Date { y, m, d: 1 }.weekday();
        for &(n, w) in &r.by_day {
            let first_w = 1 + (w % 7 + 7 - fw) % 7; // day of the first such weekday
            let count = (dim - first_w) / 7 + 1;
            if n == 0 {
                (0..count).for_each(|k| {
                    out.push(Date {
                        y,
                        m,
                        d: first_w + 7 * k,
                    });
                });
            } else {
                let k = if n > 0 {
                    i16::from(n) - 1
                } else {
                    i16::from(count) + i16::from(n)
                };
                if (0..i16::from(count)).contains(&k) {
                    out.push(Date {
                        y,
                        m,
                        d: first_w + 7 * to_int::<u8>(k),
                    });
                }
            }
        }
    } else if start.d <= dim {
        out.push(Date { y, m, d: start.d });
    }
}

/// YEARLY with BYDAY and no BYMONTH/BYMONTHDAY: ±n counts within the
/// year; only the days that fall in month `m` are added.
fn expand_year_by_day(r: &Rule, y: i32, m: u8, out: &mut Buf) {
    let jan1 = Date { y, m: 1, d: 1 };
    let len = if crate::is_leap_year(y) { 366 } else { 365 };
    let first_weekday = jan1.weekday();
    for &(n, w) in &r.by_day {
        if n == 0 {
            let fwm = Date { y, m, d: 1 }.weekday();
            let first_w = 1 + (w % 7 + 7 - fwm) % 7;
            (first_w..=days_in_month(y, m))
                .step_by(7)
                .for_each(|d| out.push(Date { y, m, d }));
            continue;
        }
        let first = i64::from((w % 7 + 7 - first_weekday) % 7);
        let count = (len - 1 - first) / 7 + 1;
        let index = if n > 0 {
            i64::from(n) - 1
        } else {
            count + i64::from(n)
        };
        if (0..count).contains(&index) {
            let d = Date::from_days(jan1.days() + first + 7 * index);
            if d.m == m {
                out.push(d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }
    fn take(r: &Rule, start: &str, from: &str, n: usize) -> Vec<String> {
        r.dates(d(start), d(from))
            .take(n)
            .map(|x| x.to_string())
            .collect()
    }
    fn rule(s: &str) -> Rule {
        Rule::parse(s).unwrap()
    }

    #[test]
    fn parse_and_round_trip() {
        let r = rule(
            "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,-1FR;BYMONTHDAY=-1;BYMONTH=3;UNTIL=20271231",
        );
        assert_eq!(r.freq, Freq::Weekly);
        assert_eq!(r.interval, 2);
        assert_eq!(r.by_day, vec![(0, 0), (-1, 4)]);
        assert_eq!(r.by_month_day, vec![-1]);
        assert_eq!(r.by_month, vec![3]);
        assert_eq!(r.until, Some(d("2027-12-31")));
        assert_eq!(
            r.to_rrule(),
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,-1FR;BYMONTHDAY=-1;BYMONTH=3;UNTIL=20271231"
        );
        assert_eq!(rule(&r.to_rrule()), r);
        // The task's example, UNTIL and COUNT together.
        let spec =
            "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,-1FR;BYMONTHDAY=-1;BYMONTH=3;UNTIL=20271231;COUNT=5";
        assert_eq!(rule(spec).to_rrule(), spec);
        let c = rule("freq=monthly;byday=+3tu;count=5");
        assert_eq!(c.to_rrule(), "FREQ=MONTHLY;BYDAY=3TU;COUNT=5");
        assert_eq!(rule(&c.to_rrule()), c);
        assert_eq!(
            rule("FREQ=DAILY;UNTIL=20271231T235959Z").until,
            Some(d("2027-12-31"))
        );
        assert_eq!(
            rule("FREQ=DAILY;UNTIL=2027-12-31").until,
            Some(d("2027-12-31"))
        );
        assert_eq!(rule("FREQ=DAILY;WKST=MO"), Rule::daily());
        for bad in [
            "",
            "INTERVAL=2",
            "FREQ=HOURLY",
            "FREQ=DAILY;BYSETPOS=1",
            "FREQ=DAILY;INTERVAL=0",
            "FREQ=DAILY;BYDAY=XX",
            "FREQ=DAILY;BYDAY=0MO",
            "FREQ=DAILY;BYMONTHDAY=32",
            "FREQ=DAILY;BYMONTH=13",
            "FREQ=DAILY;UNTIL=2027",
            "FREQ=DAILY;WKST=SU",
            "FREQ",
            "ab한글",
            "FREQ=WEEKLY;BYDAY=월",
            "한글ab",
            "FREQ=WEEKLY;BYDAY=1월",
        ] {
            assert!(Rule::parse(bad).is_err(), "{bad}");
        }
        // Lunar part and EXDATEs are not in the string.
        let mut l = Rule::lunar_yearly(3, 15, LeapMode::Normal);
        l.exdates.push(d("2027-04-21"));
        assert_eq!(l.to_rrule(), "FREQ=YEARLY");
    }

    #[test]
    fn daily_and_weekly() {
        assert_eq!(
            take(&Rule::daily(), "2026-12-30", "2026-01-01", 3),
            ["2026-12-30", "2026-12-31", "2027-01-01"]
        );
        let every3 = rule("FREQ=DAILY;INTERVAL=3");
        assert_eq!(
            take(&every3, "2026-12-01", "2026-12-05", 2),
            ["2026-12-07", "2026-12-10"]
        );
        // Every other week on Tuesday, anchored on the start's week.
        let biweekly = rule("FREQ=WEEKLY;INTERVAL=2;BYDAY=TU");
        assert_eq!(
            take(&biweekly, "2026-12-02", "2026-12-02", 3),
            ["2026-12-15", "2026-12-29", "2027-01-12"]
        );
        assert_eq!(
            take(&biweekly, "2026-12-02", "2027-06-02", 1),
            ["2027-06-15"]
        );
        let mwf = Rule::weekly(&[0, 2, 4]);
        assert_eq!(
            take(&mwf, "2026-12-02", "2026-12-02", 4),
            ["2026-12-02", "2026-12-04", "2026-12-07", "2026-12-09"]
        );
        // No BYDAY: the start's weekday.
        assert_eq!(
            take(&Rule::weekly(&[]), "2026-12-02", "2026-12-03", 1),
            ["2026-12-09"]
        );
        // DAILY with BYMONTH jumps to the wanted months.
        let feb = rule("FREQ=DAILY;BYMONTH=2;BYDAY=MO");
        assert_eq!(
            take(&feb, "2026-03-01", "2026-03-01", 2),
            ["2027-02-01", "2027-02-08"]
        );
    }

    #[test]
    fn monthly() {
        let last = rule("FREQ=MONTHLY;BYMONTHDAY=-1");
        assert_eq!(
            take(&last, "2026-01-15", "2026-01-15", 3),
            ["2026-01-31", "2026-02-28", "2026-03-31"]
        );
        let last_fri = rule("FREQ=MONTHLY;BYDAY=-1FR");
        assert_eq!(
            take(&last_fri, "2026-12-01", "2026-12-01", 2),
            ["2026-12-25", "2027-01-29"]
        );
        let third_tue = rule("FREQ=MONTHLY;BYDAY=3TU");
        assert_eq!(
            take(&third_tue, "2026-12-01", "2026-12-01", 2),
            ["2026-12-15", "2027-01-19"]
        );
        // Day 31 skips short months (no clamping).
        let d31 = rule("FREQ=MONTHLY");
        assert_eq!(
            take(&d31, "2026-01-31", "2026-01-31", 3),
            ["2026-01-31", "2026-03-31", "2026-05-31"]
        );
        // Fifth Monday only in months that have one.
        let fifth = rule("FREQ=MONTHLY;BYDAY=5MO");
        assert_eq!(
            take(&fifth, "2026-12-01", "2026-12-01", 2),
            ["2027-03-29", "2027-05-31"]
        );
        // The start is not an occurrence when it does not match.
        assert_eq!(
            take(
                &rule("FREQ=MONTHLY;BYMONTHDAY=15"),
                "2026-12-02",
                "2026-01-01",
                1
            ),
            ["2026-12-15"]
        );
        // Every 2 months, from a far `from`.
        let bi = rule("FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=1");
        assert_eq!(take(&bi, "2026-01-01", "2040-02-02", 1), ["2040-03-01"]);
    }

    #[test]
    fn yearly() {
        let r = rule("FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=15");
        assert_eq!(
            take(&r, "2026-01-01", "2026-03-16", 2),
            ["2027-03-15", "2028-03-15"]
        );
        let leap_day = rule("FREQ=YEARLY");
        assert_eq!(
            take(&leap_day, "2024-02-29", "2024-03-01", 1),
            ["2028-02-29"]
        );
        // Never matches: ends instead of searching forever.
        assert_eq!(
            take(
                &rule("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30"),
                "2026-01-01",
                "2026-01-01",
                1
            )
            .len(),
            0
        );
        assert_eq!(
            take(
                &rule("FREQ=YEARLY;BYMONTH=4;BYMONTHDAY=31;BYDAY=MO"),
                "2026-01-01",
                "2026-01-01",
                1
            )
            .len(),
            0
        );
        // Rare but real: 5th Monday in February (2044-02-29).
        let rare = rule("FREQ=YEARLY;BYMONTH=2;BYDAY=5MO");
        assert_eq!(take(&rare, "2026-01-01", "2026-01-01", 1), ["2044-02-29"]);
        // BYDAY within the year: the 20th Monday and the last Sunday.
        let y = rule("FREQ=YEARLY;BYDAY=20MO,-1SU");
        assert_eq!(
            take(&y, "2026-01-01", "2026-01-01", 2),
            ["2026-05-18", "2026-12-27"]
        );
        // BYMONTHDAY without BYMONTH: every month.
        assert_eq!(
            take(
                &rule("FREQ=YEARLY;BYMONTHDAY=1"),
                "2026-01-01",
                "2026-01-02",
                1
            ),
            ["2026-02-01"]
        );
        // Thanksgiving-style: 4th Thursday of November.
        let tg = rule("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH");
        assert_eq!(
            take(&tg, "2026-01-01", "2026-01-01", 2),
            ["2026-11-26", "2027-11-25"]
        );
    }

    #[test]
    fn until_count_exdates() {
        let r = rule("FREQ=DAILY;UNTIL=20261203");
        assert_eq!(
            take(&r, "2026-12-01", "2026-11-01", 9),
            ["2026-12-01", "2026-12-02", "2026-12-03"]
        );
        let mut c = rule("FREQ=WEEKLY;BYDAY=MO,FR;COUNT=4");
        c.exdates.push(d("2026-12-04"));
        // COUNT counts from start; the EXDATE still uses up one.
        assert_eq!(
            take(&c, "2026-12-01", "2026-12-01", 9),
            ["2026-12-07", "2026-12-11", "2026-12-14"]
        );
        assert_eq!(
            take(&c, "2026-12-01", "2026-12-08", 9),
            ["2026-12-11", "2026-12-14"]
        );
        assert_eq!(take(&c, "2026-12-01", "2026-12-15", 9).len(), 0);
        let mut x = Rule::daily();
        x.exdates = vec![d("2026-12-02")];
        assert_eq!(
            take(&x, "2026-12-01", "2026-12-01", 2),
            ["2026-12-01", "2026-12-03"]
        );
        // A huge interval ends instead of wrapping around.
        let huge = rule("FREQ=YEARLY;INTERVAL=4294967295");
        assert_eq!(take(&huge, "2026-12-02", "2026-12-02", 2), ["2026-12-02"]);
        let mut huge_lunar = Rule::lunar_yearly(1, 1, LeapMode::Normal);
        huge_lunar.interval = u32::MAX;
        assert_eq!(
            take(&huge_lunar, "2026-02-17", "2026-02-17", 2),
            ["2026-02-17"]
        );
        // Interval 0 in the struct acts as 1.
        x.interval = 0;
        assert_eq!(take(&x, "2026-12-01", "2026-12-03", 1), ["2026-12-03"]);
    }

    #[test]
    fn lunar_yearly() {
        // Lunar 3/15: 2026-05-01, 2027-04-21; 2025 has a leap 6th month.
        let r = Rule::lunar_yearly(3, 15, LeapMode::Normal);
        assert_eq!(
            take(&r, "2026-01-01", "2026-01-01", 2),
            ["2026-05-01", "2027-04-21"]
        );
        // Both: the leap 6th month of 2025 fires too.
        let b = Rule::lunar_yearly(6, 1, LeapMode::Both);
        assert_eq!(
            take(&b, "2025-01-01", "2025-01-01", 3),
            ["2025-06-25", "2025-07-25", "2026-07-14"]
        );
        let n = Rule::lunar_yearly(6, 1, LeapMode::Normal);
        assert_eq!(
            take(&n, "2025-01-01", "2025-01-01", 2),
            ["2025-06-25", "2026-07-14"]
        );
        // Day 30 in a 29-day month falls on day 29.
        for (s, ld) in r_dates(
            &Rule::lunar_yearly(1, 30, LeapMode::Normal),
            "1990-01-01",
            40,
        ) {
            let len = lunar::month_days(ld.year, 1, false).unwrap();
            assert_eq!(ld.day, len, "{s}");
        }
        // Stops at the end of the table.
        let all: Vec<Date> = r.dates(d("2040-01-01"), d("2040-01-01")).collect();
        assert_eq!(all.len(), 11);
        assert_eq!(all.last().unwrap().y, 2050);
        assert_eq!(r.dates(d("2051-01-01"), d("2051-01-01")).count(), 0);
        // Jumping to a far `from`.
        assert_eq!(take(&r, "1990-01-01", "2026-05-02", 1), ["2027-04-21"]);
    }

    fn r_dates(r: &Rule, start: &str, n: usize) -> Vec<(Date, lunar::LunarDate)> {
        r.dates(d(start), d(start))
            .take(n)
            .map(|x| (x, lunar::to_lunar(x).unwrap()))
            .collect()
    }

    #[test]
    fn lunar_monthly() {
        let r = Rule::lunar_monthly(15, LeapMode::Normal);
        let got = r_dates(&r, "2025-05-01", 4);
        let months: Vec<(u8, bool)> = got.iter().map(|(_, l)| (l.month, l.leap)).collect();
        // 2025-05-01 is lunar 4/4; 2025 has a leap 6th month, which Normal skips.
        assert_eq!(months, [(4, false), (5, false), (6, false), (7, false)]);
        let both = Rule::lunar_monthly(15, LeapMode::Both);
        let months: Vec<(u8, bool)> = r_dates(&both, "2025-05-01", 4)
            .iter()
            .map(|(_, l)| (l.month, l.leap))
            .collect();
        assert_eq!(months, [(4, false), (5, false), (6, false), (6, true)]);
        assert!(
            r_dates(&both, "2025-05-01", 4)
                .iter()
                .all(|(_, l)| l.day == 15)
        );
        // Every 2 lunar months, jumping ahead.
        let mut two = Rule::lunar_monthly(1, LeapMode::Normal);
        two.interval = 2;
        let a: Vec<Date> = two
            .dates(d("2026-02-17"), d("2026-02-17"))
            .take(40)
            .collect();
        let b: Vec<Date> = two.dates(d("2026-02-17"), a[30]).take(10).collect();
        assert_eq!(&a[30..40], &b[..]);
        let mut every: Vec<Date> = both.dates(d("2050-01-01"), d("2050-01-01")).collect();
        assert_eq!(
            every.pop(),
            lunar::to_solar(lunar::LunarDate {
                year: 2050,
                month: 11,
                day: 15,
                leap: false
            })
        );
        // COUNT with lunar.
        let mut c = Rule::lunar_monthly(1, LeapMode::Both);
        c.count = Some(3);
        assert_eq!(c.dates(d("2025-01-01"), d("2025-01-01")).count(), 3);
    }

    #[test]
    fn next_occurrence_is_fast() {
        // 10,000 assorted rules, next occurrence from a far date.
        let rules = [
            rule("FREQ=DAILY"),
            rule("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE"),
            rule("FREQ=MONTHLY;BYDAY=-1FR"),
            rule("FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=15"),
            rule("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29"),
            Rule::lunar_yearly(8, 15, LeapMode::Normal),
            Rule::lunar_monthly(1, LeapMode::Both),
        ];
        let (start, from) = (d("2001-01-01"), d("2026-12-02"));
        let t = std::time::Instant::now();
        let mut n = 0;
        for i in 0..10_000 {
            let r = &rules[i % rules.len()];
            n += usize::from(r.next_on_or_after(start, from).is_some());
        }
        assert_eq!(n, 10_000);
        eprintln!("10,000 next occurrences: {:?}", t.elapsed());
        // Generous bound for debug builds.
        assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
    }
}
