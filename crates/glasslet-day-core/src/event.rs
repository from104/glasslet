//! The event model: one VEVENT series with its moved or changed occurrences
//! (RECURRENCE-ID), read from and written to iCalendar (DAY-DESIGN §14.3).

use glasslet_cal_core::rule::{LeapMode, LunarRule, Rule};
use glasslet_cal_core::{Date, lunar};

use crate::ics::{Component, Node, Prop, escape};
use crate::time::{Wall, Zone, from_ms, ics_wall, parse_ics_wall, to_ms};

/// The suite's format version, written as `X-GLASSLET-V`.
pub const FORMAT: u32 = 1;
/// Lunar repeats are computed up to this year (the lunar table's end).
pub const LUNAR_LAST_YEAR: i32 = 2050;

/// A start or end: a date (all-day) or a wall time in the event's zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Moment {
    Day(Date),
    At(Wall),
}

impl Moment {
    #[must_use]
    pub fn date(&self) -> Date {
        match self {
            Moment::Day(d) => *d,
            Moment::At(w) => w.date,
        }
    }

    /// The occurrence id part: `YYYY-MM-DD` or `YYYY-MM-DDTHH:MM`.
    #[must_use]
    pub fn rid(&self) -> String {
        match self {
            Moment::Day(d) => d.to_string(),
            Moment::At(w) => w.rid(),
        }
    }

    pub fn parse_rid(s: &str) -> Option<Moment> {
        if s.len() == 10 {
            Date::parse(s).map(Moment::Day)
        } else {
            Wall::parse_rid(s).map(Moment::At)
        }
    }

    /// The instant in ms (a date is local midnight).
    #[must_use]
    pub fn ms(&self, z: &Zone) -> i64 {
        match self {
            Moment::Day(d) => crate::time::day_ms(*d),
            Moment::At(w) => to_ms(*w, z),
        }
    }
}

/// When to remind, relative to an occurrence's start (stored relative,
/// DAY-DESIGN §5, §18).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Remind {
    /// Minutes before the start (0 = at the start; negative = after).
    Before(i64),
    /// `days` before the start's date at `h:m` (all-day events: `-1d@09:00`).
    DayAt { days: i64, h: u8, m: u8 },
}

impl Remind {
    /// `-10m`, `0`, `-2h`, `-1d@09:00`, `-2d`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Remind> {
        let s = s.trim();
        if s == "0" || s == "-0m" {
            return Some(Remind::Before(0));
        }
        if let Some((d, t)) = s.split_once('@') {
            let days = d
                .trim_start_matches('-')
                .trim_end_matches('d')
                .parse::<i64>()
                .ok()?;
            let (h, m) = t.split_once(':')?;
            let (h, m) = (h.parse::<u8>().ok()?, m.parse::<u8>().ok()?);
            if h > 23 || m > 59 {
                return None;
            }
            return Some(Remind::DayAt { days, h, m });
        }
        let neg = s.starts_with('-');
        let body = s.trim_start_matches(['-', '+']);
        let mins = crate::quick::minutes(body)?;
        Some(Remind::Before(if neg || !s.starts_with('+') {
            mins
        } else {
            -mins
        }))
    }

    #[must_use]
    pub fn text(&self) -> String {
        match *self {
            Remind::Before(0) => "0".into(),
            Remind::Before(m) if m > 0 && m % 1440 == 0 => format!("-{}d", m / 1440),
            Remind::Before(m) if m > 0 && m % 60 == 0 => format!("-{}h", m / 60),
            Remind::Before(m) if m > 0 => format!("-{m}m"),
            Remind::Before(m) => format!("+{}m", -m),
            Remind::DayAt { days, h, m } => format!("-{days}d@{h:02}:{m:02}"),
        }
    }

    /// The reminder's instant for an occurrence starting at `start`.
    #[must_use]
    pub fn at(&self, start: Moment, z: &Zone) -> i64 {
        match *self {
            Remind::Before(m) => start.ms(z) - m * 60_000,
            Remind::DayAt { days, h, m } => to_ms(
                Wall::new(start.date().add_days(-days), h, m),
                &Zone::Floating,
            ),
        }
    }

    /// The RFC 5545 TRIGGER value.
    fn trigger(&self) -> String {
        match *self {
            Remind::Before(0) => "PT0S".into(),
            Remind::Before(m) if m > 0 => format!("-PT{m}M"),
            Remind::Before(m) => format!("PT{}M", -m),
            Remind::DayAt { days, h, m } => {
                // Relative to the start's midnight: days before, then the hour.
                let mins = days * 1440 - i64::from(h) * 60 - i64::from(m);
                if mins >= 0 {
                    format!("-PT{mins}M")
                } else {
                    format!("PT{}M", -mins)
                }
            }
        }
    }

    fn from_trigger(v: &str) -> Option<Remind> {
        let v = v.trim();
        let (neg, body) = match v.strip_prefix('-') {
            Some(b) => (true, b),
            None => (false, v.trim_start_matches('+')),
        };
        let body = body.strip_prefix('P')?;
        let (days, t) = match body.split_once('T') {
            Some((d, t)) => (d, t),
            None => (body, ""),
        };
        let mut mins = 0i64;
        let mut n = String::new();
        // Checked: a huge TRIGGER is not a reminder (no overflow).
        let mut add = |n: &mut String, per: i64, div: i64| -> Option<()> {
            let v = std::mem::take(n).parse::<i64>().ok()?;
            mins = mins.checked_add(v.checked_mul(per)? / div)?;
            Some(())
        };
        for c in days.chars() {
            match c {
                '0'..='9' => n.push(c),
                'W' => add(&mut n, 7 * 1440, 1)?,
                'D' => add(&mut n, 1440, 1)?,
                _ => return None,
            }
        }
        for c in t.chars() {
            match c {
                '0'..='9' => n.push(c),
                'H' => add(&mut n, 60, 1)?,
                'M' => add(&mut n, 1, 1)?,
                'S' => add(&mut n, 1, 60)?,
                _ => return None,
            }
        }
        if mins.abs() > 3660 * 1440 {
            return None;
        }
        Some(Remind::Before(if neg { mins } else { -mins }))
    }
}

/// A changed occurrence of a series (RECURRENCE-ID).
#[derive(Clone, Debug, PartialEq)]
pub struct Override {
    /// The occurrence it replaces (series zone wall time or date).
    pub rid: Moment,
    pub start: Moment,
    pub end: Moment,
    pub title: String,
    pub location: String,
    pub note: String,
    /// STATUS:CANCELLED (kept, not shown).
    pub cancelled: bool,
    /// Lines this reader does not know, in order.
    pub extra: Vec<Node>,
}

/// One series (or single event) as stored in one .ics file.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub uid: String,
    pub title: String,
    pub start: Moment,
    /// Exclusive: an all-day event's end is the day after its last day.
    pub end: Moment,
    pub zone: Zone,
    /// A rule this core can compute.
    pub rule: Option<Rule>,
    /// The RRULE as read when this core cannot compute it (read-only series).
    pub rule_raw: Option<String>,
    pub lunar: Option<LunarRule>,
    pub rdates: Vec<Moment>,
    pub exdates: Vec<Moment>,
    pub overrides: Vec<Override>,
    pub reminders: Vec<Remind>,
    pub tags: Vec<String>,
    pub location: String,
    pub note: String,
    /// `glasslet:<app>/<id>` links.
    pub links: Vec<String>,
    pub seq: u32,
    /// RFC 5545 stamp of the last local change (`LAST-MODIFIED`).
    pub modified: String,
    pub orig_uid: Option<String>,
    /// When it went to the trash (`X-GLASSLET-DELETED`).
    pub deleted: Option<String>,
    /// VCALENDAR lines and components this reader does not know (VTIMEZONE…).
    pub cal_extra: Vec<Node>,
    /// VEVENT lines and components this reader does not know.
    pub extra: Vec<Node>,
}

impl Event {
    /// A new single event.
    #[must_use]
    pub fn new(uid: &str, title: &str, start: Moment, end: Moment, zone: Zone) -> Event {
        Event {
            uid: uid.into(),
            title: title.into(),
            start,
            end,
            zone,
            rule: None,
            rule_raw: None,
            lunar: None,
            rdates: Vec::new(),
            exdates: Vec::new(),
            overrides: Vec::new(),
            reminders: Vec::new(),
            tags: Vec::new(),
            location: String::new(),
            note: String::new(),
            links: Vec::new(),
            seq: 0,
            modified: String::new(),
            orig_uid: None,
            deleted: None,
            cal_extra: Vec::new(),
            extra: Vec::new(),
        }
    }

    #[must_use]
    pub fn all_day(&self) -> bool {
        matches!(self.start, Moment::Day(_))
    }

    #[must_use]
    pub fn recurring(&self) -> bool {
        self.rule.is_some()
            || self.rule_raw.is_some()
            || self.lunar.is_some()
            || !self.rdates.is_empty()
    }

    /// The people invited (`ATTENDEE`, kept as read): their name or
    /// address, for showing only (GCAL-PARITY S-a: read-only).
    #[must_use]
    pub fn attendees(&self) -> Vec<String> {
        self.extra
            .iter()
            .filter_map(|n| match n {
                Node::Prop(p) if p.name == "ATTENDEE" => {
                    let addr = p.value.trim();
                    let addr = addr
                        .strip_prefix("mailto:")
                        .or_else(|| addr.strip_prefix("MAILTO:"))
                        .unwrap_or(addr);
                    let who = p
                        .param("CN")
                        .map(str::trim)
                        .filter(|c| !c.is_empty())
                        .unwrap_or(addr);
                    (!who.is_empty()).then(|| who.to_string())
                }
                _ => None,
            })
            .collect()
    }

    /// A series this core cannot change as a whole (unknown rule parts).
    #[must_use]
    pub fn read_only(&self) -> bool {
        self.rule_raw.is_some()
    }

    /// The length: days for all-day, seconds for timed.
    #[must_use]
    pub fn length_secs(&self) -> i64 {
        match (self.start, self.end) {
            (Moment::Day(a), Moment::Day(b)) => (b.days() - a.days()).max(1) * 86_400,
            (Moment::At(a), Moment::At(b)) => (b.secs() - a.secs()).max(0),
            _ => 3600,
        }
    }

    /// Marks a local change: SEQUENCE + 1 and LAST-MODIFIED now.
    pub fn touch(&mut self, now_ms: i64) {
        self.seq += 1;
        self.modified = ics_wall(from_ms(now_ms, &Zone::Utc), true);
    }
}

/// Reads a DATE or DATE-TIME property into a moment and its zone.
fn moment(p: &Prop) -> Option<(Moment, Zone)> {
    let v = p.value.trim();
    if p.param("VALUE")
        .is_some_and(|x| x.eq_ignore_ascii_case("DATE"))
        || v.len() == 8
    {
        return Date::parse_compact(v).map(|d| (Moment::Day(d), Zone::Floating));
    }
    let (w, utc) = parse_ics_wall(v)?;
    let z = if utc {
        Zone::Utc
    } else if let Some(t) = p.param("TZID") {
        Zone::Named(t.trim_start_matches('/').to_string())
    } else {
        Zone::Floating
    };
    Some((Moment::At(w), z))
}

/// Moves a moment read in `from` into the series zone `to`.
fn in_zone(m: Moment, from: &Zone, to: &Zone) -> Moment {
    match m {
        Moment::At(w) if from != to => Moment::At(from_ms(to_ms(w, from), to)),
        m => m,
    }
}

/// Reads all values of a multi-value DATE/DATE-TIME property.
fn moments(p: &Prop, series: &Zone) -> Vec<Moment> {
    p.value
        .split(',')
        .filter_map(|v| {
            let one = Prop {
                value: v.to_string(),
                ..p.clone()
            };
            moment(&one).map(|(m, z)| in_zone(m, &z, series))
        })
        .collect()
}

/// Reads `X-GLASSLET-LUNAR:3-15;LEAP=normal` (month 0 = every month).
fn lunar_rule(v: &str) -> Option<LunarRule> {
    let mut parts = v.split(';');
    let md = parts.next()?;
    let (m, d) = md.split_once('-')?;
    let (m, d) = (m.trim().parse::<u8>().ok()?, d.trim().parse::<u8>().ok()?);
    let leap = parts
        .find_map(|p| p.strip_prefix("LEAP="))
        .map_or(LeapMode::Normal, |l| {
            if l.eq_ignore_ascii_case("both") {
                LeapMode::Both
            } else {
                LeapMode::Normal
            }
        });
    Some(LunarRule {
        month: (m != 0).then_some(m),
        day: d,
        leap,
    })
}

fn lunar_text(l: &LunarRule) -> String {
    format!(
        "{}-{};LEAP={}",
        l.month.unwrap_or(0),
        l.day,
        if l.leap == LeapMode::Both {
            "both"
        } else {
            "normal"
        }
    )
}

const KNOWN: &[&str] = &[
    "UID",
    "DTSTAMP",
    "LAST-MODIFIED",
    "SEQUENCE",
    "X-GLASSLET-V",
    "SUMMARY",
    "DTSTART",
    "DTEND",
    "DURATION",
    "RRULE",
    "RDATE",
    "EXDATE",
    "X-GLASSLET-LUNAR",
    "LOCATION",
    "DESCRIPTION",
    "CATEGORIES",
    "X-GLASSLET-LINK",
    "X-GLASSLET-ORIG-UID",
    "X-GLASSLET-DELETED",
    "RECURRENCE-ID",
];

/// What an override (RECURRENCE-ID) VEVENT has that this reader writes back;
/// everything else (STATUS, alarms, categories …) is kept as it was.
const OVERRIDE_KNOWN: &[&str] = &[
    "UID",
    "DTSTAMP",
    "RECURRENCE-ID",
    "SEQUENCE",
    "SUMMARY",
    "DTSTART",
    "DTEND",
    "DURATION",
    "LOCATION",
    "DESCRIPTION",
];

/// A DISPLAY alarm → a reminder; other alarms are kept as unknown.
fn alarm(c: &Component) -> Option<Remind> {
    if !c
        .prop("ACTION")
        .is_some_and(|a| a.value.trim().eq_ignore_ascii_case("DISPLAY"))
    {
        return None;
    }
    if let Some(r) = c
        .prop("X-GLASSLET-REMIND")
        .and_then(|p| Remind::parse(&p.value))
    {
        return Some(r);
    }
    let t = c.prop("TRIGGER")?;
    if t.param("VALUE")
        .is_some_and(|v| v.eq_ignore_ascii_case("DATE-TIME"))
        || t.param("RELATED")
            .is_some_and(|v| v.eq_ignore_ascii_case("END"))
    {
        return None;
    }
    Remind::from_trigger(&t.value)
}

/// Duration `PT1H30M`, `P1D` → seconds.
fn duration_secs(v: &str) -> Option<i64> {
    let r = Remind::from_trigger(&format!("-{}", v.trim().trim_start_matches('+')))?;
    match r {
        Remind::Before(m) => Some(m * 60),
        Remind::DayAt { .. } => None,
    }
}

fn add_secs(m: Moment, secs: i64) -> Moment {
    match m {
        Moment::Day(d) => Moment::Day(d.add_days((secs / 86_400).max(1))),
        Moment::At(w) => Moment::At(w.add_secs(secs)),
    }
}

/// The start, end, zone of a VEVENT.
fn span(c: &Component) -> Option<(Moment, Moment, Zone)> {
    let (start, zone) = moment(c.prop("DTSTART")?)?;
    let end = if let Some((e, ez)) = c.prop("DTEND").and_then(moment) {
        in_zone(e, &ez, &zone)
    } else if let Some(d) = c.prop("DURATION").and_then(|p| duration_secs(&p.value)) {
        add_secs(start, d)
    } else {
        match start {
            Moment::Day(d) => Moment::Day(d.add_days(1)),
            Moment::At(w) => Moment::At(w),
        }
    };
    // An end not after the start (bad files): one day / the start.
    let end = match (start, end) {
        (Moment::Day(a), Moment::Day(b)) if b <= a => Moment::Day(a.add_days(1)),
        (Moment::At(a), Moment::At(b)) if b < a => Moment::At(a),
        (Moment::Day(a), Moment::At(_)) => Moment::Day(a.add_days(1)),
        (Moment::At(a), Moment::Day(_)) => Moment::At(a),
        (_, e) => e,
    };
    Some((start, end, zone))
}

fn unknown(c: &Component, known: &[&str], alarms_known: bool) -> Vec<Node> {
    c.children
        .iter()
        .filter(|n| match n {
            // RDATE periods are not read: kept as they are.
            Node::Prop(p)
                if p.name == "RDATE"
                    && p.param("VALUE")
                        .is_some_and(|v| v.eq_ignore_ascii_case("PERIOD")) =>
            {
                true
            }
            Node::Prop(p) => !known.contains(&p.name.as_str()),
            Node::Comp(s) => !(alarms_known && s.name == "VALARM" && alarm(s).is_some()),
        })
        .cloned()
        .collect()
}

/// UNTIL written in UTC (`…Z`) is a moment: its date in the series' zone.
fn until_in_zone(rrule: &str, z: &Zone) -> Option<Date> {
    let v = rrule
        .split(';')
        .find_map(|p| p.trim().strip_prefix("UNTIL="))?;
    let (w, utc) = parse_ics_wall(v)?;
    if !utc {
        return None;
    }
    Some(from_ms(to_ms(w, &Zone::Utc), z).date)
}

/// One VEVENT that is no override, as an event.
fn read_event(
    c: &Component,
    uid: &str,
    (start, end, zone): (Moment, Moment, Zone),
    cal_extra: &[Node],
) -> Event {
    let text = |n: &str| c.prop(n).map(super::ics::Prop::text).unwrap_or_default();
    let mut ev = Event::new(uid, &text("SUMMARY"), start, end, zone.clone());
    ev.cal_extra = cal_extra.to_vec();
    ev.location = text("LOCATION");
    ev.note = text("DESCRIPTION");
    ev.seq = c
        .prop("SEQUENCE")
        .and_then(|p| p.value.trim().parse().ok())
        .unwrap_or(0);
    ev.modified = c
        .prop("LAST-MODIFIED")
        .map(|p| p.value.trim().to_string())
        .unwrap_or_default();
    ev.orig_uid = c
        .prop("X-GLASSLET-ORIG-UID")
        .map(|p| p.value.trim().to_string());
    ev.deleted = c
        .prop("X-GLASSLET-DELETED")
        .map(|p| p.value.trim().to_string());
    ev.lunar = c
        .prop("X-GLASSLET-LUNAR")
        .and_then(|p| lunar_rule(&p.value));
    if let Some(r) = c.prop("RRULE") {
        match Rule::parse(&r.value) {
            Ok(mut rule) => {
                if let Some(u) = until_in_zone(&r.value, &ev.zone) {
                    rule.until = Some(u);
                }
                ev.rule = Some(rule);
            }
            Err(_) => ev.rule_raw = Some(r.value.clone()),
        }
    }
    for p in c.props() {
        match p.name.as_str() {
            "EXDATE" => ev.exdates.extend(moments(p, &ev.zone)),
            "RDATE"
                if p.param("VALUE")
                    .is_none_or(|v| !v.eq_ignore_ascii_case("PERIOD")) =>
            {
                ev.rdates.extend(moments(p, &ev.zone));
            }
            "CATEGORIES" => ev.tags.extend(split_list(&p.value)),
            "X-GLASSLET-LINK" => ev.links.push(p.value.trim().to_string()),
            _ => {}
        }
    }
    // A lunar series keeps its RDATEs for other apps only.
    if ev.lunar.is_some() {
        ev.rdates.clear();
    }
    ev.reminders = c
        .comps()
        .filter(|s| s.name == "VALARM")
        .filter_map(alarm)
        .collect();
    ev.extra = unknown(c, KNOWN, true);
    ev
}

/// Puts the overrides in their series; one without its series becomes an event of its own.
fn join_overrides(out: &mut Vec<Event>, pending: Vec<(String, Override, Zone, Zone, Prop)>) {
    for (uid, mut o, rz, oz, rp) in pending {
        if let Some(ev) = out.iter_mut().find(|e| e.uid == uid) {
            o.rid = in_zone(o.rid, &rz, &ev.zone);
            o.start = in_zone(o.start, &oz, &ev.zone);
            o.end = in_zone(o.end, &oz, &ev.zone);
            ev.overrides.push(o);
        } else {
            // A changed occurrence without its series (an invitation for one
            // date): an event of its own, its RECURRENCE-ID kept as it was.
            let mut ev = Event::new(&uid, &o.title, o.start, o.end, oz);
            ev.location = o.location;
            ev.note = o.note;
            ev.extra = std::iter::once(Node::Prop(rp)).chain(o.extra).collect();
            out.push(ev);
        }
    }
}

/// Reads the events of one .ics text (one series per UID; overrides join
/// their series). Files with several UIDs give several events.
///
/// # Errors
///
/// When the text is not valid iCalendar (see `ics::parse`).
pub fn read(text: &str) -> Result<Vec<Event>, String> {
    let top = crate::ics::parse(text)?;
    let mut out: Vec<Event> = Vec::new();
    // Overrides wait for their series; their times are moved into the
    // series' zone when joined (an override may be written in UTC).
    let mut pending: Vec<(String, Override, Zone, Zone, Prop)> = Vec::new();
    for cal in top.iter().filter(|c| c.name == "VCALENDAR") {
        let cal_extra: Vec<Node> = cal
            .children
            .iter()
            .filter(|n| match n {
                Node::Prop(p) => !matches!(p.name.as_str(), "VERSION" | "PRODID" | "CALSCALE"),
                Node::Comp(c) => c.name != "VEVENT",
            })
            .cloned()
            .collect();
        for c in cal.comps().filter(|c| c.name == "VEVENT") {
            let Some(uid) = c
                .prop("UID")
                .map(|p| p.value.trim().to_string())
                .filter(|u| !u.is_empty())
            else {
                continue;
            };
            let Some((start, end, zone)) = span(c) else {
                continue;
            };
            let text = |n: &str| c.prop(n).map(super::ics::Prop::text).unwrap_or_default();
            if let Some(rp) = c.prop("RECURRENCE-ID") {
                let Some((rid, rz)) = moment(rp) else {
                    continue;
                };
                pending.push((
                    uid,
                    Override {
                        rid,
                        start,
                        end,
                        title: text("SUMMARY"),
                        location: text("LOCATION"),
                        note: text("DESCRIPTION"),
                        cancelled: c
                            .prop("STATUS")
                            .is_some_and(|s| s.value.trim().eq_ignore_ascii_case("CANCELLED")),
                        extra: unknown(c, OVERRIDE_KNOWN, false),
                    },
                    rz,
                    zone.clone(),
                    rp.clone(),
                ));
                continue;
            }
            out.push(read_event(c, &uid, (start, end, zone), &cal_extra));
        }
    }
    join_overrides(&mut out, pending);
    Ok(out)
}

/// Splits a comma list with `\,` escapes.
fn split_list(v: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut esc = false;
    for c in v.chars() {
        if esc {
            cur.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == ',' {
            out.push(std::mem::take(&mut cur).trim().to_string());
        } else {
            cur.push(c);
        }
    }
    out.push(cur.trim().to_string());
    out.retain(|s| !s.is_empty());
    out
}

fn moment_prop(name: &str, m: Moment, z: &Zone) -> Prop {
    match (m, z) {
        (Moment::Day(d), _) => Prop::new(name, &d.to_compact()).with("VALUE", "DATE"),
        (Moment::At(w), Zone::Utc) => Prop::new(name, &ics_wall(w, true)),
        (Moment::At(w), Zone::Floating) => Prop::new(name, &ics_wall(w, false)),
        (Moment::At(w), Zone::Named(n)) => Prop::new(name, &ics_wall(w, false)).with("TZID", n),
    }
}

/// The RRULE text, with UNTIL as a UTC date-time for timed series (RFC 5545).
fn rrule_text(rule: &Rule, start: Moment, zone: &Zone) -> String {
    let text = rule.to_rrule();
    let text = text.strip_prefix("RRULE:").unwrap_or(&text).to_string();
    match (rule.until, start) {
        (Some(u), Moment::At(w)) => {
            // The last allowed start is that day at the series' time.
            let last = Wall { date: u, ..w };
            let utc = from_ms(to_ms(last, zone), &Zone::Utc);
            let until = ics_wall(utc, !matches!(zone, Zone::Floating));
            text.split(';')
                .map(|part| {
                    if part.starts_with("UNTIL=") {
                        format!("UNTIL={until}")
                    } else {
                        part.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(";")
        }
        _ => text,
    }
}

/// Lunar occurrences as solar dates from `from` to [`LUNAR_LAST_YEAR`].
#[must_use]
pub fn lunar_dates(l: &LunarRule, start: Date, from: Date) -> Vec<Date> {
    let r = match l.month {
        Some(m) => Rule::lunar_yearly(m, l.day, l.leap),
        None => Rule::lunar_monthly(l.day, l.leap),
    };
    let last = Date::new(LUNAR_LAST_YEAR, 12, 31).unwrap_or(from);
    let _ = lunar::to_lunar(start);
    r.dates(start, from).take_while(|d| *d <= last).collect()
}

fn alarm_comp(r: &Remind) -> Component {
    let mut a = Component::new("VALARM");
    a.push(Prop::new("ACTION", "DISPLAY"));
    a.push(Prop::new("TRIGGER", &r.trigger()));
    if matches!(r, Remind::DayAt { .. }) {
        a.push(Prop::new("X-GLASSLET-REMIND", &r.text()));
    }
    a.push(Prop::new("DESCRIPTION", "Reminder"));
    a
}

/// The event as a whole .ics file (CRLF, folded).
#[must_use]
pub fn write(ev: &Event, now_ms: i64) -> String {
    let mut cal = Component::new("VCALENDAR");
    cal.push(Prop::new("VERSION", "2.0"));
    cal.push(Prop::new("PRODID", "-//Glasslet//Day 0.1//KO"));
    cal.children.extend(ev.cal_extra.iter().cloned());
    let stamp = ics_wall(from_ms(now_ms, &Zone::Utc), true);
    let mut c = Component::new("VEVENT");
    c.push(Prop::new("UID", &ev.uid));
    c.push(Prop::new("DTSTAMP", &stamp));
    if !ev.modified.is_empty() {
        c.push(Prop::new("LAST-MODIFIED", &ev.modified));
    }
    c.push(Prop::new("SEQUENCE", &ev.seq.to_string()));
    c.push(Prop::new("X-GLASSLET-V", &FORMAT.to_string()));
    c.push(Prop::new("SUMMARY", &escape(&ev.title)));
    c.push(moment_prop("DTSTART", ev.start, &ev.zone));
    c.push(moment_prop("DTEND", ev.end, &ev.zone));
    if let Some(raw) = &ev.rule_raw {
        c.push(Prop::new("RRULE", raw));
    } else if let Some(r) = &ev.rule {
        c.push(Prop::new("RRULE", &rrule_text(r, ev.start, &ev.zone)));
    }
    if let Some(l) = &ev.lunar {
        // Other apps see the solar dates; Glasslet computes from the lunar rule.
        for d in lunar_dates(l, ev.start.date(), ev.start.date())
            .into_iter()
            .filter(|d| *d != ev.start.date())
        {
            let m = match ev.start {
                Moment::Day(_) => Moment::Day(d),
                Moment::At(w) => Moment::At(Wall { date: d, ..w }),
            };
            c.push(moment_prop("RDATE", m, &ev.zone));
        }
        c.push(Prop::new("X-GLASSLET-LUNAR", &lunar_text(l)));
    } else {
        for m in &ev.rdates {
            c.push(moment_prop("RDATE", *m, &ev.zone));
        }
    }
    for m in &ev.exdates {
        c.push(moment_prop("EXDATE", *m, &ev.zone));
    }
    if !ev.location.is_empty() {
        c.push(Prop::new("LOCATION", &escape(&ev.location)));
    }
    if !ev.note.is_empty() {
        c.push(Prop::new("DESCRIPTION", &escape(&ev.note)));
    }
    if !ev.tags.is_empty() {
        c.push(Prop::new(
            "CATEGORIES",
            &ev.tags
                .iter()
                .map(|t| escape(t))
                .collect::<Vec<_>>()
                .join(","),
        ));
    }
    for l in &ev.links {
        c.push(Prop::new("X-GLASSLET-LINK", l));
    }
    if let Some(o) = &ev.orig_uid {
        c.push(Prop::new("X-GLASSLET-ORIG-UID", o));
    }
    if let Some(d) = &ev.deleted {
        c.push(Prop::new("X-GLASSLET-DELETED", d));
    }
    c.children.extend(ev.extra.iter().cloned());
    for r in &ev.reminders {
        c.children.push(Node::Comp(alarm_comp(r)));
    }
    cal.children.push(Node::Comp(c));
    for o in &ev.overrides {
        let mut x = Component::new("VEVENT");
        x.push(Prop::new("UID", &ev.uid));
        x.push(Prop::new("DTSTAMP", &stamp));
        x.push(moment_prop("RECURRENCE-ID", o.rid, &ev.zone));
        x.push(Prop::new("SEQUENCE", &ev.seq.to_string()));
        x.push(Prop::new("SUMMARY", &escape(&o.title)));
        x.push(moment_prop("DTSTART", o.start, &ev.zone));
        x.push(moment_prop("DTEND", o.end, &ev.zone));
        if !o.location.is_empty() {
            x.push(Prop::new("LOCATION", &escape(&o.location)));
        }
        if !o.note.is_empty() {
            x.push(Prop::new("DESCRIPTION", &escape(&o.note)));
        }
        // STATUS (cancelled or not) stays in `extra` as it was read.
        x.children.extend(o.extra.iter().cloned());
        cal.children.push(Node::Comp(x));
    }
    cal.to_text()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Other//EN\r\nX-WR-CALNAME:Work\r\nBEGIN:VEVENT\r\nUID:abc@example.com\r\nSEQUENCE:2\r\nSUMMARY:팀 회의\r\nDTSTART;TZID=Asia/Seoul:20261203T150000\r\nDTEND;TZID=Asia/Seoul:20261203T160000\r\nRRULE:FREQ=WEEKLY;BYDAY=TH;UNTIL=20270325T060000Z\r\nEXDATE;TZID=Asia/Seoul:20261224T150000\r\nCATEGORIES:주간,회의\r\nATTENDEE;CN=Kim:mailto:k@example.com\r\nX-GLASSLET-LINK:glasslet:todo/01JX\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nBEGIN:VALARM\r\nACTION:EMAIL\r\nTRIGGER:-PT1H\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:abc@example.com\r\nRECURRENCE-ID;TZID=Asia/Seoul:20261217T150000\r\nDTSTART;TZID=Asia/Seoul:20261217T170000\r\nDTEND;TZID=Asia/Seoul:20261217T180000\r\nSUMMARY:팀 회의 (늦게)\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }

    #[test]
    fn attendees_are_read_only_names() {
        let e = &read(FILE).unwrap()[0];
        assert_eq!(e.attendees(), vec!["Kim".to_string()]);
        let t = FILE.replace(
            "ATTENDEE;CN=Kim:mailto:k@example.com",
            "ATTENDEE:mailto:lee@example.com\r\nATTENDEE;CN=\"Park, J\":MAILTO:p@example.com",
        );
        assert_eq!(
            read(&t).unwrap()[0].attendees(),
            vec!["lee@example.com".to_string(), "Park, J".to_string()]
        );
        // Kept as read when written again.
        assert!(write(e, 0).contains("ATTENDEE;CN=Kim:mailto:k@example.com"));
    }

    #[test]
    fn reads_a_series() {
        let evs = read(FILE).unwrap();
        assert_eq!(evs.len(), 1);
        let e = &evs[0];
        assert_eq!(e.title, "팀 회의");
        assert_eq!(e.zone, Zone::Named("Asia/Seoul".into()));
        assert_eq!(e.start, Moment::At(Wall::new(d("2026-12-03"), 15, 0)));
        assert_eq!(e.rule.as_ref().unwrap().until, Some(d("2027-03-25")));
        assert_eq!(
            e.exdates,
            vec![Moment::At(Wall::new(d("2026-12-24"), 15, 0))]
        );
        assert_eq!(e.tags, vec!["주간", "회의"]);
        assert_eq!(e.links, vec!["glasslet:todo/01JX"]);
        assert_eq!(e.reminders, vec![Remind::Before(10)]);
        assert_eq!(e.overrides.len(), 1);
        assert_eq!(
            e.overrides[0].rid,
            Moment::At(Wall::new(d("2026-12-17"), 15, 0))
        );
        assert_eq!(
            e.overrides[0].start,
            Moment::At(Wall::new(d("2026-12-17"), 17, 0))
        );
        // ATTENDEE and the EMAIL alarm are kept as unknown.
        assert!(
            e.extra
                .iter()
                .any(|n| matches!(n, Node::Prop(p) if p.name == "ATTENDEE"))
        );
        assert!(
            e.extra
                .iter()
                .any(|n| matches!(n, Node::Comp(c) if c.name == "VALARM"))
        );
        assert!(
            e.cal_extra
                .iter()
                .any(|n| matches!(n, Node::Prop(p) if p.name == "X-WR-CALNAME"))
        );
    }

    #[test]
    fn write_then_read_is_the_same_event() {
        let e = read(FILE).unwrap().remove(0);
        let text = write(&e, 0);
        assert!(text.contains("ATTENDEE;CN=Kim:mailto:k@example.com\r\n"));
        assert!(text.contains("ACTION:EMAIL"));
        assert!(text.contains("X-WR-CALNAME:Work"));
        assert!(text.contains("UNTIL=20270325T060000Z"));
        let back = read(&text).unwrap().remove(0);
        assert_eq!(back.title, e.title);
        assert_eq!(back.start, e.start);
        assert_eq!(back.rule, e.rule);
        assert_eq!(back.exdates, e.exdates);
        assert_eq!(back.overrides.len(), 1);
        assert_eq!(back.overrides[0].start, e.overrides[0].start);
        assert_eq!(back.reminders, e.reminders);
        assert_eq!(back.extra, e.extra);
    }

    #[test]
    fn all_day_and_lunar() {
        let mut e = Event::new(
            "b",
            "엄마 생신",
            Moment::Day(d("2027-04-21")),
            Moment::Day(d("2027-04-22")),
            Zone::Floating,
        );
        e.lunar = Some(LunarRule {
            month: Some(3),
            day: 15,
            leap: LeapMode::Normal,
        });
        e.reminders = vec![Remind::DayAt {
            days: 1,
            h: 9,
            m: 0,
        }];
        let text = write(&e, 0);
        assert!(text.contains("DTSTART;VALUE=DATE:20270421"));
        assert!(!text.contains("RRULE"));
        assert!(text.contains("RDATE;VALUE=DATE:"));
        assert!(text.contains("X-GLASSLET-LUNAR:3-15;LEAP=normal"));
        assert!(text.contains("X-GLASSLET-REMIND:-1d@09:00"));
        let back = read(&text).unwrap().remove(0);
        assert_eq!(back.lunar, e.lunar);
        assert_eq!(back.rdates.len(), 0);
        assert_eq!(back.reminders, e.reminders);
        assert!(back.all_day());
    }

    #[test]
    fn reminders_text() {
        for s in ["-10m", "0", "-1h", "-1d", "-1d@09:00", "-2d@20:00"] {
            assert_eq!(Remind::parse(s).unwrap().text(), s);
        }
        assert_eq!(Remind::from_trigger("-P1DT2H"), Some(Remind::Before(1560)));
        assert_eq!(Remind::from_trigger("PT15M"), Some(Remind::Before(-15)));
    }

    #[test]
    fn utc_until_and_utc_override_stay_in_the_series_zone() {
        // 08:00 in Seoul is the day before in UTC.
        let t = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:m\nSUMMARY:Morning\nDTSTART;TZID=Asia/Seoul:20261203T080000\nDTEND;TZID=Asia/Seoul:20261203T090000\nRRULE:FREQ=WEEKLY;UNTIL=20261223T230000Z\nSTATUS:CONFIRMED\nRDATE;VALUE=PERIOD:20261205T010000Z/PT1H\nEND:VEVENT\nBEGIN:VEVENT\nUID:m\nRECURRENCE-ID:20261209T230000Z\nDTSTART:20261210T000000Z\nDTEND:20261210T010000Z\nSUMMARY:Later\nSTATUS:CONFIRMED\nBEGIN:VALARM\nACTION:DISPLAY\nTRIGGER:-PT5M\nEND:VALARM\nEND:VEVENT\nEND:VCALENDAR\n";
        let e = read(t).unwrap().remove(0);
        assert_eq!(e.rule.as_ref().unwrap().until, Some(d("2026-12-24")));
        assert_eq!(
            e.overrides[0].rid,
            Moment::At(Wall::new(d("2026-12-10"), 8, 0))
        );
        assert_eq!(
            e.overrides[0].start,
            Moment::At(Wall::new(d("2026-12-10"), 9, 0))
        );
        // Written and read again: the same (no day lost per save).
        let back = read(&write(&e, 0)).unwrap().remove(0);
        assert_eq!(back.rule.as_ref().unwrap().until, Some(d("2026-12-24")));
        assert_eq!(back.overrides[0].start, e.overrides[0].start);
        let text = write(&back, 0);
        assert!(text.contains("STATUS:CONFIRMED"));
        assert!(text.contains("RDATE;VALUE=PERIOD:20261205T010000Z/PT1H"));
        assert_eq!(text.matches("ACTION:DISPLAY").count(), 1);
    }

    #[test]
    fn orphan_override_is_an_event_of_its_own() {
        let t = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:o\nRECURRENCE-ID:20261209T230000Z\nDTSTART:20261210T000000Z\nDTEND:20261210T010000Z\nSUMMARY:One time\nEND:VEVENT\nEND:VCALENDAR\n";
        let e = read(t).unwrap().remove(0);
        assert_eq!(e.title, "One time");
        assert!(write(&e, 0).contains("RECURRENCE-ID:20261209T230000Z"));
    }

    #[test]
    fn unknown_rule_is_read_only() {
        let t = FILE.replace(
            "FREQ=WEEKLY;BYDAY=TH;UNTIL=20270325T060000Z",
            "FREQ=HOURLY;INTERVAL=2",
        );
        let e = read(&t).unwrap().remove(0);
        assert!(e.read_only());
        assert!(write(&e, 0).contains("RRULE:FREQ=HOURLY;INTERVAL=2"));
    }
}
