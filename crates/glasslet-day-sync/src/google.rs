//! Google Calendar API v3 (DAY-DESIGN §31.4).
//!
//! Sign-in: OAuth 2.0 for installed apps with PKCE and a loopback redirect
//! (the system browser; scopes `calendar.events` and
//! `calendar.calendarlist.readonly`). The refresh token is kept in the OS
//! keychain by the caller.
//!
//! An event and its changed occurrences (Google: separate events with
//! `recurringEventId`) become one iCalendar series, as Day keeps them.

use glasslet_day_core::event::{Event, Moment, Remind, read};
use glasslet_day_core::time::{Zone, from_ms};
use serde_json::{Value, json};

use crate::account::hash;
use crate::http::{NetError, Transport, pct};
use crate::remote::{Changes, Remote, RemoteCal, RemoteError, RemoteItem};

const API: &str = "https://www.googleapis.com/calendar/v3";
pub const SCOPES: &str = "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.calendarlist.readonly";

pub use glasslet_google::oauth::{Client, Tokens, refresh, sha256, verifier};

/// Signs in for Day's calendar scopes.
///
/// # Errors
///
/// `NetError` when the sign-in fails, is refused, or runs out of time.
pub fn sign_in(
    t: &dyn Transport,
    c: &Client,
    open: &dyn Fn(&str),
    now: impl Fn() -> i64,
) -> Result<Tokens, NetError> {
    glasslet_google::oauth::sign_in(t, c, SCOPES, "Glasslet Day", open, now)
}

// ---------------------------------------------------------------- the API

pub struct Google<'t> {
    pub t: &'t dyn Transport,
    pub client: Client,
    pub tokens: Tokens,
    pub now: i64,
}

impl Google<'_> {
    fn bearer(&mut self) -> Result<String, NetError> {
        if self.tokens.access.is_empty() || self.now >= self.tokens.expires {
            self.tokens = refresh(self.t, &self.client, &self.tokens.refresh, self.now)?;
        }
        Ok(format!("Bearer {}", self.tokens.access))
    }

    fn call(
        &mut self,
        method: &str,
        url: &str,
        body: Option<&Value>,
        extra: &[(&str, &str)],
    ) -> Result<(u16, Value), NetError> {
        let mut h = vec![("Authorization".to_string(), self.bearer()?)];
        if body.is_some() {
            h.push(("Content-Type".into(), "application/json".into()));
        }
        h.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let text = body.map(std::string::ToString::to_string);
        let r = self.t.send(method, url, &h, text.as_deref())?;
        if r.status == 401 {
            return Err(NetError::Auth("Google refused the sign-in".into()));
        }
        let v = if r.body.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&r.body).unwrap_or(Value::Null)
        };
        Ok((r.status, v))
    }

    /// The account's address: the primary calendar's id is the account's
    /// email (lower case). Used once, to link an older Day sign-in to its
    /// Suite account (docs/GOOGLE-ACCOUNTS-DESIGN.md §4.2).
    ///
    /// # Errors
    ///
    /// `NetError` when the request fails or the answer has no email.
    pub fn primary_email(&mut self) -> Result<String, NetError> {
        let (status, v) = self.call("GET", &format!("{API}/calendars/primary"), None, &[])?;
        if status != 200 {
            return Err(NetError::Status(status, "the primary calendar".into()));
        }
        let id = v
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_lowercase();
        if id.contains('@') {
            Ok(id)
        } else {
            Err(NetError::Parse(
                "the primary calendar has no address".into(),
            ))
        }
    }

    /// All pages of a list call; returns the items and the last page's object.
    fn list(&mut self, url: &str) -> Result<(Vec<Value>, Value), RemoteError> {
        let mut items = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let u = match &page {
                Some(p) => format!("{url}&pageToken={}", pct(p)),
                None => url.to_string(),
            };
            let (st, v) = self.call("GET", &u, None, &[])?;
            if st == 410 {
                return Err(RemoteError::TokenExpired);
            }
            if !(200..300).contains(&st) {
                return Err(RemoteError::Net(NetError::Status(
                    st,
                    v.get("error")
                        .and_then(|e| e.get("message"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                )));
            }
            items.extend(
                v.get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
            );
            match v.get("nextPageToken").and_then(Value::as_str) {
                Some(p) => page = Some(p.to_string()),
                None => return Ok((items, v)),
            }
        }
    }
}

/// Google's date or date-time → a moment in the event's zone.
fn moment(v: &Value, zone: &Zone) -> Option<Moment> {
    if let Some(d) = v.get("date").and_then(Value::as_str) {
        return glasslet_cal_core::Date::parse(d).map(Moment::Day);
    }
    let ms = glasslet_shell::reminders::parse_rfc3339(v.get("dateTime")?.as_str()?)?;
    Some(Moment::At(from_ms(ms, zone)))
}

/// Properties Google keeps in its own fields; every other line of an event
/// (tags, links, lunar dates, Day's X- lines, lines Day does not know) rides
/// in the event's private extended properties and comes back on the way down.
const GOOGLE_HOLDS: &[&str] = &[
    "UID",
    "DTSTAMP",
    "SUMMARY",
    "DTSTART",
    "DTEND",
    "DURATION",
    "RRULE",
    "EXDATE",
    "RDATE",
    "LOCATION",
    "DESCRIPTION",
    "SEQUENCE",
    "LAST-MODIFIED",
    "CREATED",
    "X-GOOGLE-ID",
    "RECURRENCE-ID",
];
const EXTRA_KEY: &str = "glasslet";

/// The VEVENT blocks of a text, unfolded: (RECURRENCE-ID line or "", lines).
fn vevents(ics: &str) -> Vec<(String, Vec<String>)> {
    let mut lines: Vec<String> = Vec::new();
    for l in ics.split('\n').map(|l| l.trim_end_matches('\r')) {
        match (
            l.strip_prefix(' ').or_else(|| l.strip_prefix('\t')),
            lines.last_mut(),
        ) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => lines.push(l.to_string()),
        }
    }
    let mut out = Vec::new();
    let mut cur: Option<Vec<String>> = None;
    let mut depth = 0;
    for l in lines {
        if l == "BEGIN:VEVENT" {
            cur = Some(Vec::new());
            depth = 0;
            continue;
        }
        if l == "END:VEVENT" {
            if let Some(c) = cur.take() {
                let rid = c
                    .iter()
                    .find(|x| x.starts_with("RECURRENCE-ID"))
                    .cloned()
                    .unwrap_or_default();
                out.push((rid, c));
            }
            continue;
        }
        if let Some(c) = cur.as_mut() {
            if l.starts_with("BEGIN:") {
                depth += 1;
            }
            if depth == 0 || !c.is_empty() {
                c.push(l.clone());
            }
            if l.starts_with("END:") {
                depth -= 1;
            }
        }
    }
    out
}

/// The lines Google cannot hold (alarms are its reminders, so they stay out).
fn extras(lines: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_alarm = false;
    for l in lines {
        if l == "BEGIN:VALARM" {
            in_alarm = true;
        }
        let name = l
            .split([':', ';'])
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if !in_alarm && !GOOGLE_HOLDS.contains(&name.as_str()) && !l.is_empty() {
            out.push(l.clone());
        }
        if l == "END:VALARM" {
            in_alarm = false;
        }
    }
    out
}

/// Extended properties hold 1024 characters a value: the lines go in pieces.
fn extras_json(lines: &[String]) -> Value {
    let mut map = serde_json::Map::new();
    let mut piece = String::new();
    let mut n = 0;
    for l in lines {
        if !piece.is_empty() && piece.len() + l.len() + 1 > 1000 {
            map.insert(format!("{EXTRA_KEY}{n}"), json!(std::mem::take(&mut piece)));
            n += 1;
        }
        if !piece.is_empty() {
            piece.push('\n');
        }
        piece.push_str(l);
    }
    if !piece.is_empty() {
        map.insert(format!("{EXTRA_KEY}{n}"), json!(piece));
    }
    json!({"private": map})
}

/// Pieces Google still holds from a longer earlier version: null deletes them
/// in a PATCH. Only keys that exist: Google answers 400 "Required" to a null
/// for a key it does not have.
fn clear_stale(body: &mut Value, server: &Value) {
    let Some(have) = server
        .get("extendedProperties")
        .and_then(|e| e.get("private"))
        .and_then(Value::as_object)
    else {
        return;
    };
    let Some(map) = body
        .get_mut("extendedProperties")
        .and_then(|e| e.get_mut("private"))
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    for k in have.keys() {
        let ours = k
            .strip_prefix(EXTRA_KEY)
            .is_some_and(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()));
        if ours && !map.contains_key(k) {
            map.insert(k.clone(), Value::Null);
        }
    }
}

fn extras_from(v: &Value) -> Vec<String> {
    let Some(p) = v
        .get("extendedProperties")
        .and_then(|e| e.get("private"))
        .and_then(Value::as_object)
    else {
        return vec![];
    };
    let mut keys: Vec<(usize, &str)> = p
        .iter()
        .filter_map(|(k, v)| Some((k.strip_prefix(EXTRA_KEY)?.parse().ok()?, v.as_str()?)))
        .collect();
    keys.sort_unstable();
    keys.iter()
        .flat_map(|(_, s)| s.lines().map(str::to_string))
        .filter(|l| {
            let name = l
                .split([':', ';'])
                .next()
                .unwrap_or("")
                .to_ascii_uppercase();
            !GOOGLE_HOLDS.contains(&name.as_str())
                && !l.starts_with("BEGIN:VEVENT")
                && !l.starts_with("END:VEVENT")
                && !l.starts_with("END:VCALENDAR")
        })
        .collect()
}

/// Two RECURRENCE-ID lines for the same moment (written with or without a zone).
fn same_rid(a: &str, b: &str) -> bool {
    let v = |x: &str| {
        x.rsplit(':')
            .next()
            .unwrap_or("")
            .trim_end_matches('Z')
            .to_string()
    };
    v(a) == v(b)
}

fn esc(s: &str) -> String {
    glasslet_day_core::ics::escape(s)
}

fn ics_moment(name: &str, m: Moment, zone: &Zone) -> String {
    match (m, zone) {
        (Moment::Day(d), _) => format!("{name};VALUE=DATE:{}", d.to_compact()),
        (Moment::At(w), Zone::Named(z)) => format!(
            "{name};TZID={z}:{}",
            glasslet_day_core::time::ics_wall(w, false)
        ),
        (Moment::At(w), Zone::Utc) => {
            format!("{name}:{}", glasslet_day_core::time::ics_wall(w, true))
        }
        (Moment::At(w), Zone::Floating) => {
            format!("{name}:{}", glasslet_day_core::time::ics_wall(w, false))
        }
    }
}

/// The iCalendar text of a series from its Google events (master first or
/// not; exceptions carry `recurringEventId`).
pub fn to_ics(master: &Value, exceptions: &[&Value]) -> String {
    let zone = master
        .get("start")
        .and_then(|s| s.get("timeZone"))
        .and_then(Value::as_str)
        .map_or_else(Zone::system, |z| Zone::Named(z.to_string()));
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut l = vec![
        "BEGIN:VCALENDAR".to_string(),
        "VERSION:2.0".into(),
        "PRODID:-//Glasslet//Day (Google)//EN".into(),
        "BEGIN:VEVENT".into(),
    ];
    l.push(format!("UID:{}", s(master, "iCalUID")));
    l.push(format!("SUMMARY:{}", esc(&s(master, "summary"))));
    if let Some(m) = master.get("start").and_then(|v| moment(v, &zone)) {
        l.push(ics_moment("DTSTART", m, &zone));
    }
    if let Some(m) = master.get("end").and_then(|v| moment(v, &zone)) {
        l.push(ics_moment("DTEND", m, &zone));
    }
    for r in master
        .get("recurrence")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        l.push(r.to_string());
    }
    // Cancelled occurrences are EXDATEs here.
    for e in exceptions.iter().filter(|e| s(e, "status") == "cancelled") {
        if let Some(m) = e.get("originalStartTime").and_then(|v| moment(v, &zone)) {
            l.push(ics_moment("EXDATE", m, &zone));
        }
    }
    for (k, p) in [("location", "LOCATION"), ("description", "DESCRIPTION")] {
        let v = s(master, k);
        if !v.is_empty() {
            l.push(format!("{p}:{}", esc(&v)));
        }
    }
    l.push(format!("X-GOOGLE-ID:{}", s(master, "id")));
    l.extend(extras_from(master));
    let rem = master.get("reminders");
    if rem
        .and_then(|r| r.get("useDefault"))
        .and_then(Value::as_bool)
        != Some(true)
    {
        for o in rem
            .and_then(|r| r.get("overrides"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if o.get("method").and_then(Value::as_str) == Some("popup")
                && let Some(m) = o.get("minutes").and_then(Value::as_i64)
            {
                l.extend([
                    "BEGIN:VALARM".into(),
                    "ACTION:DISPLAY".into(),
                    format!("TRIGGER:-PT{m}M"),
                    "DESCRIPTION:Reminder".into(),
                    "END:VALARM".into(),
                ]);
            }
        }
    }
    l.push("END:VEVENT".into());
    for e in exceptions.iter().filter(|e| s(e, "status") != "cancelled") {
        let Some(rid) = e.get("originalStartTime").and_then(|v| moment(v, &zone)) else {
            continue;
        };
        l.push("BEGIN:VEVENT".into());
        l.push(format!("UID:{}", s(master, "iCalUID")));
        l.push(ics_moment("RECURRENCE-ID", rid, &zone));
        l.push(format!("SUMMARY:{}", esc(&s(e, "summary"))));
        if let Some(m) = e.get("start").and_then(|v| moment(v, &zone)) {
            l.push(ics_moment("DTSTART", m, &zone));
        }
        if let Some(m) = e.get("end").and_then(|v| moment(v, &zone)) {
            l.push(ics_moment("DTEND", m, &zone));
        }
        for (k, p) in [("location", "LOCATION"), ("description", "DESCRIPTION")] {
            let v = s(e, k);
            if !v.is_empty() {
                l.push(format!("{p}:{}", esc(&v)));
            }
        }
        l.push(format!("X-GOOGLE-ID:{}", s(e, "id")));
        l.extend(extras_from(e));
        l.push("END:VEVENT".into());
    }
    l.push("END:VCALENDAR".into());
    l.join("\r\n") + "\r\n"
}

fn when_json(m: Moment, zone: &Zone) -> Value {
    match m {
        Moment::Day(d) => json!({"date": d.to_string()}),
        Moment::At(w) => {
            let ms = glasslet_day_core::time::to_ms(w, zone);
            let mut v = json!({"dateTime": glasslet_day_core::time::rfc3339(ms, zone)});
            if let Zone::Named(n) = zone {
                v["timeZone"] = json!(n);
            }
            v
        }
    }
}

/// The fields Day owns, for insert or PATCH (others on Google stay).
#[must_use]
pub fn master_json(ev: &Event) -> Value {
    let z = &ev.zone;
    let mut rec: Vec<String> = Vec::new();
    // The repeat lines as written in the file (RRULE, EXDATE, RDATE).
    let text = glasslet_day_core::event::write(ev, 0)
        .replace("\r\n ", "")
        .replace("\r\n\t", "");
    for line in text
        .split("\r\n")
        .take_while(|l| !l.starts_with("END:VEVENT"))
    {
        if line.starts_with("RRULE") || line.starts_with("EXDATE") || line.starts_with("RDATE") {
            rec.push(line.to_string());
        }
    }
    let overrides: Vec<Value> = ev
        .reminders
        .iter()
        .filter_map(|r| match *r {
            Remind::Before(m) if m >= 0 => Some(json!({"method": "popup", "minutes": m})),
            Remind::DayAt { days, h, m } => Some(json!({"method": "popup", "minutes": days * 1440 - i64::from(h) * 60 - i64::from(m)})).filter(|v| v["minutes"].as_i64().unwrap_or(-1) >= 0),
            Remind::Before(_) => None,
        })
        .collect();
    json!({
        "summary": ev.title, "description": ev.note, "location": ev.location,
        "start": when_json(ev.start, z), "end": when_json(ev.end, z),
        "recurrence": rec,
        "reminders": {"useDefault": false, "overrides": overrides},
    })
}

/// Google's id of one occurrence: `<master>_<start in UTC basic>`.
#[must_use]
pub fn instance_id(master: &str, rid: Moment, zone: &Zone) -> String {
    match rid {
        Moment::Day(d) => format!("{master}_{}", d.to_compact()),
        Moment::At(w) => format!(
            "{master}_{}",
            glasslet_day_core::time::ics_wall(
                from_ms(glasslet_day_core::time::to_ms(w, zone), &Zone::Utc),
                true
            )
        ),
    }
}

impl Remote for Google<'_> {
    fn calendars(&mut self) -> Result<Vec<RemoteCal>, RemoteError> {
        let (items, _) = self.list(&format!("{API}/users/me/calendarList?maxResults=250"))?;
        Ok(items
            .iter()
            .filter(|c| !c.get("deleted").and_then(Value::as_bool).unwrap_or(false))
            .map(|c| {
                let s = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let role = s("accessRole");
                RemoteCal {
                    id: s("id"),
                    name: if s("summaryOverride").is_empty() {
                        s("summary")
                    } else {
                        s("summaryOverride")
                    },
                    color: Some(s("backgroundColor")).filter(|x| !x.is_empty()),
                    read_only: !(role == "owner" || role == "writer"),
                }
            })
            .collect())
    }

    fn changes(&mut self, cal: &str, token: Option<&str>) -> Result<Changes, RemoteError> {
        let base = format!(
            "{API}/calendars/{}/events?maxResults=250&showDeleted=true",
            pct(cal)
        );
        let (items, last) = match token {
            Some(t) => self.list(&format!("{base}&syncToken={}", pct(t)))?,
            None => self.list(&base)?,
        };
        let new_token = last
            .get("nextSyncToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let mut out = Changes {
            token: new_token,
            full: token.is_none(),
            ..Changes::default()
        };
        // The series touched. A cancelled item may come without its iCalUID:
        // a whole event is gone by its id; an occurrence names its series.
        let mut uids: Vec<String> = Vec::new();
        let mut partial: Vec<String> = Vec::new();
        for e in &items {
            let u = s(e, "iCalUID");
            if !u.is_empty() {
                uids.push(u);
            } else if !s(e, "recurringEventId").is_empty() {
                let id = s(e, "recurringEventId");
                let listed = items.iter().find(|m| s(m, "id") == id);
                let mut u = listed.map(|m| s(m, "iCalUID")).unwrap_or_default();
                if u.is_empty() {
                    let (st, m) = self.call(
                        "GET",
                        &format!("{API}/calendars/{}/events/{}", pct(cal), pct(&id)),
                        None,
                        &[],
                    )?;
                    if (200..300).contains(&st) {
                        u = s(&m, "iCalUID");
                    }
                }
                if !u.is_empty() {
                    partial.push(u.clone());
                    uids.push(u);
                }
            } else if s(e, "status") == "cancelled" {
                out.deleted.push(s(e, "id"));
            }
        }
        uids.sort();
        uids.dedup();
        for uid in uids {
            // In a full list everything is here; otherwise the whole series
            // again. So too when an occurrence came without its iCalUID: read
            // the one way, the series has one tag.
            let whole = token.is_none() && !partial.contains(&uid);
            let group: Vec<Value> = if whole {
                items
                    .iter()
                    .filter(|e| s(e, "iCalUID") == uid)
                    .cloned()
                    .collect()
            } else {
                self.series(cal, &uid)?
            };
            // An occurrence without its series here (an invitation to one
            // date): it stands as an event of its own.
            let master = group
                .iter()
                .find(|e| s(e, "recurringEventId").is_empty())
                .or_else(|| (group.len() == 1).then(|| &group[0]));
            let Some(master) = master else { continue };
            if s(master, "status") == "cancelled" {
                out.deleted.push(s(master, "id"));
                continue;
            }
            let ex: Vec<&Value> = group
                .iter()
                .filter(|e| !s(e, "recurringEventId").is_empty() && !std::ptr::eq(*e, master))
                .collect();
            out.items.push(RemoteItem {
                href: s(master, "id"),
                etag: group_etag(&group, master),
                uid: uid.clone(),
                ics: to_ics(master, &ex),
            });
        }
        Ok(out)
    }

    fn put(
        &mut self,
        cal: &str,
        href: Option<&str>,
        etag: Option<&str>,
        uid: &str,
        ics: &str,
    ) -> Result<(String, String), RemoteError> {
        let ev = read(ics)
            .map_err(RemoteError::Other)?
            .into_iter()
            .next()
            .ok_or_else(|| RemoteError::Other("no event".into()))?;
        let blocks = vevents(ics);
        let extra_of = |rid: &str| {
            blocks
                .iter()
                .find(|(r, _)| r == rid)
                .map(|(_, l)| extras(l))
                .unwrap_or_default()
        };
        let mut body = master_json(&ev);
        body["extendedProperties"] = extras_json(&extra_of(""));
        let id = match href {
            None => {
                let mut b = body.clone();
                b["iCalUID"] = json!(uid);
                let (st, v) = self.call(
                    "POST",
                    &format!("{API}/calendars/{}/events", pct(cal)),
                    Some(&b),
                    &[],
                )?;
                if st == 409 {
                    // Already there (an earlier push that did not finish): change that one.
                    let found = self
                        .series(cal, uid)?
                        .into_iter()
                        .find(|e| e.get("recurringEventId").is_none())
                        .and_then(|e| e.get("id").and_then(Value::as_str).map(str::to_string));
                    let id = found.ok_or(RemoteError::Conflict)?;
                    self.patch_event(cal, &id, &body, None, true)?;
                    id
                } else if (200..300).contains(&st) {
                    v.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string()
                } else {
                    return Err(RemoteError::Net(NetError::Status(st, v.to_string())));
                }
            }
            Some(id) => {
                // Only if Google's copy is still the one we last saw.
                let master_etag = etag
                    .and_then(|e| e.split_once('|'))
                    .map(|(_, m)| m)
                    .filter(|m| !m.is_empty());
                self.patch_event(cal, id, &body, master_etag, true)?;
                id.to_string()
            }
        };
        // Changed occurrences: each is Google's instance with its own times.
        for o in &ev.overrides {
            let rid_line = ics_moment("RECURRENCE-ID", o.rid, &ev.zone);
            let block = blocks
                .iter()
                .find(|(r, _)| !r.is_empty() && same_rid(r, &rid_line));
            let rid_extra = block.map(|(_, l)| extras(l)).unwrap_or_default();
            let iid = block
                .and_then(|(_, l)| {
                    l.iter()
                        .find_map(|x| x.strip_prefix("X-GOOGLE-ID:"))
                        .map(str::to_string)
                })
                .filter(|x| !x.is_empty())
                .unwrap_or_else(|| instance_id(&id, o.rid, &ev.zone));
            let b = json!({"summary": o.title, "location": o.location, "description": o.note, "start": when_json(o.start, &ev.zone), "end": when_json(o.end, &ev.zone), "extendedProperties": extras_json(&rid_extra)});
            self.patch_event(cal, &iid, &b, None, false)?;
        }
        // The series as Google has it now: the next listing of our own change matches.
        let group = self.series(cal, uid)?;
        let etag = group
            .iter()
            .find(|e| e.get("id").and_then(Value::as_str) == Some(id.as_str()))
            .map(|m| group_etag(&group, m))
            .unwrap_or_default();
        Ok((id, etag))
    }

    fn delete(&mut self, cal: &str, href: &str, etag: Option<&str>) -> Result<(), RemoteError> {
        let master_etag = etag
            .and_then(|e| e.split_once('|'))
            .map(|(_, m)| m)
            .filter(|m| !m.is_empty());
        let h: Vec<(&str, &str)> = master_etag
            .map(|e| vec![("If-Match", e)])
            .unwrap_or_default();
        let (st, v) = self.call(
            "DELETE",
            &format!("{API}/calendars/{}/events/{}", pct(cal), pct(href)),
            None,
            &h,
        )?;
        match st {
            200..=299 | 404 | 410 => Ok(()),
            412 => Err(RemoteError::Conflict),
            _ => Err(RemoteError::Net(NetError::Status(st, v.to_string()))),
        }
    }

    /// `events.move`: Google keeps an event's iCalUID for its one event, so
    /// a new event with that iCalUID in another calendar is refused (403).
    fn move_to(
        &mut self,
        from: &str,
        href: &str,
        etag: &str,
        to: &str,
        uid: &str,
    ) -> Result<Option<(String, String)>, RemoteError> {
        let tag_of = |group: &[Value], id: &str| {
            group
                .iter()
                .find(|e| e.get("id").and_then(Value::as_str) == Some(id))
                .map(|m| group_etag(group, m))
                .unwrap_or_default()
        };
        // The move changes the ETag, so a change made there meanwhile shows
        // only before it.
        let agreed = !etag.is_empty() && tag_of(&self.series(from, uid)?, href) == etag;
        let (st, v) = self.call(
            "POST",
            &format!(
                "{API}/calendars/{}/events/{}/move?destination={}",
                pct(from),
                pct(href),
                pct(to)
            ),
            None,
            &[],
        )?;
        match st {
            200..=299 => {}
            404 | 410 => {
                // Moved already (an answer that got lost): it is there.
                let there = self.series(to, uid)?.iter().any(|e| {
                    e.get("id").and_then(Value::as_str) == Some(href)
                        && e.get("status").and_then(Value::as_str) != Some("cancelled")
                });
                return if there {
                    Ok(Some((href.to_string(), String::new())))
                } else {
                    Err(RemoteError::Gone)
                };
            }
            _ => return Err(RemoteError::Net(NetError::Status(st, v.to_string()))),
        }
        let id = v
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(href)
            .to_string();
        // It has moved: an error now must not look like a move that failed.
        let etag = if agreed {
            self.series(to, uid)
                .map(|g| tag_of(&g, &id))
                .unwrap_or_default()
        } else {
            String::new()
        };
        Ok(Some((id, etag)))
    }
}

impl Google<'_> {
    /// PATCH one event; a series or single event first reads Google's copy,
    /// for the pieces it holds now.
    fn patch_event(
        &mut self,
        cal: &str,
        id: &str,
        body: &Value,
        if_match: Option<&str>,
        master: bool,
    ) -> Result<(), RemoteError> {
        let url = format!("{API}/calendars/{}/events/{}", pct(cal), pct(id));
        let mut body = body.clone();
        let mut if_match = if_match.map(str::to_string);
        // A series or single event: Google's copy first, for the pieces it
        // holds now. Not for an occurrence: Google shows it with the
        // series' pieces, which are not the occurrence's own.
        if master {
            let (st, now) = self.call("GET", &url, None, &[])?;
            match st {
                404 | 410 => return Err(RemoteError::Gone),
                200..=299 => {}
                _ => return Err(RemoteError::Net(NetError::Status(st, now.to_string()))),
            }
            clear_stale(&mut body, &now);
            // Changed between the GET and the PATCH: a conflict, not a 400.
            if if_match.is_none() {
                if_match = now.get("etag").and_then(Value::as_str).map(str::to_string);
            }
        }
        let h: Vec<(&str, &str)> = if_match
            .as_deref()
            .map(|e| vec![("If-Match", e)])
            .unwrap_or_default();
        let (st, v) = self.call("PATCH", &url, Some(&body), &h)?;
        match st {
            412 => Err(RemoteError::Conflict),
            404 | 410 => Err(RemoteError::Gone),
            200..=299 => Ok(()),
            _ => Err(RemoteError::Net(NetError::Status(st, v.to_string()))),
        }
    }

    /// A series whole: its master and changed or cancelled occurrences.
    fn series(&mut self, cal: &str, uid: &str) -> Result<Vec<Value>, RemoteError> {
        Ok(self
            .list(&format!(
                "{API}/calendars/{}/events?maxResults=250&showDeleted=true&iCalUID={}",
                pct(cal),
                pct(uid)
            ))?
            .0)
    }
}

/// One tag for a series (any change in it changes the tag), with the
/// master's own `ETag` after `|` for If-Match.
fn group_etag(group: &[Value], master: &Value) -> String {
    let mut tags: Vec<&str> = group
        .iter()
        .filter_map(|e| e.get("etag").and_then(Value::as_str))
        .collect();
    tags.sort_unstable();
    let m = master.get("etag").and_then(Value::as_str).unwrap_or("");
    format!("{:016x}|{m}", hash(&tags.join(",")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::base64url;
    use glasslet_day_core::time::Wall;
    use std::fmt::Write as _;

    #[test]
    fn sha256_known_values() {
        let hex = |bytes: [u8; 32]| {
            bytes.iter().fold(String::new(), |mut out, x| {
                let _ = write!(out, "{x:02x}");
                out
            })
        };
        assert_eq!(
            hex(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        // RFC 7636 appendix B.
        assert_eq!(
            base64url(&sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn client_file() {
        let c = Client::parse(r#"{"installed":{"client_id":"x.apps.googleusercontent.com","client_secret":"s","auth_uri":"https://accounts.google.com/o/oauth2/auth","token_uri":"https://oauth2.googleapis.com/token"}}"#).unwrap();
        assert_eq!(c.id, "x.apps.googleusercontent.com");
        assert!(Client::parse("{}").is_err());
    }

    #[test]
    fn google_events_to_a_series_and_back() {
        let master: Value = serde_json::from_str(r#"{"id":"m1","iCalUID":"u1@google.com","status":"confirmed","summary":"팀 회의","location":"3층",
            "start":{"dateTime":"2026-12-03T15:00:00+09:00","timeZone":"Asia/Seoul"},"end":{"dateTime":"2026-12-03T16:00:00+09:00","timeZone":"Asia/Seoul"},
            "recurrence":["RRULE:FREQ=WEEKLY;BYDAY=TH"],"reminders":{"useDefault":false,"overrides":[{"method":"popup","minutes":10}]}}"#).unwrap();
        let moved: Value = serde_json::from_str(r#"{"id":"m1_20261210T060000Z","iCalUID":"u1@google.com","recurringEventId":"m1","status":"confirmed","summary":"팀 회의 (늦게)",
            "originalStartTime":{"dateTime":"2026-12-10T15:00:00+09:00","timeZone":"Asia/Seoul"},"start":{"dateTime":"2026-12-10T17:00:00+09:00"},"end":{"dateTime":"2026-12-10T18:00:00+09:00"}}"#).unwrap();
        let cancelled: Value = serde_json::from_str(r#"{"id":"m1_20261217T060000Z","iCalUID":"u1@google.com","recurringEventId":"m1","status":"cancelled",
            "originalStartTime":{"dateTime":"2026-12-17T15:00:00+09:00","timeZone":"Asia/Seoul"}}"#).unwrap();
        let text = to_ics(&master, &[&moved, &cancelled]);
        let ev = read(&text).unwrap().remove(0);
        assert_eq!(ev.uid, "u1@google.com");
        assert_eq!(ev.zone, Zone::Named("Asia/Seoul".into()));
        assert!(ev.rule.is_some());
        assert_eq!(ev.reminders, vec![Remind::Before(10)]);
        assert_eq!(ev.exdates.len(), 1);
        assert_eq!(ev.overrides.len(), 1);
        assert_eq!(
            ev.overrides[0].start,
            Moment::At(Wall::new(
                glasslet_cal_core::Date::parse("2026-12-10").unwrap(),
                17,
                0
            ))
        );
        // Back to Google's fields.
        let j = master_json(&ev);
        assert_eq!(j["start"]["timeZone"], "Asia/Seoul");
        assert_eq!(j["start"]["dateTime"], "2026-12-03T15:00:00+09:00");
        assert!(
            j["recurrence"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r.as_str().unwrap().starts_with("RRULE:FREQ=WEEKLY"))
        );
        assert!(
            j["recurrence"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r.as_str().unwrap().starts_with("EXDATE"))
        );
        assert_eq!(j["reminders"]["overrides"][0]["minutes"], 10);
        assert_eq!(
            instance_id("m1", ev.overrides[0].rid, &ev.zone),
            "m1_20261210T060000Z"
        );
    }

    #[test]
    fn day_lines_ride_along() {
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u2\r\nDTSTAMP:20261201T000000Z\r\nSUMMARY:생일\r\nDTSTART;VALUE=DATE:20270315\r\nDTEND;VALUE=DATE:20270316\r\nCATEGORIES:가족\r\nX-GLASSLET-LUNAR:03-15\r\nX-GLASSLET-LINK:glasslet:todo/01ABC\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nX-SOMETHING;P=1:long\r\n  line\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let b = vevents(ics);
        assert_eq!(b.len(), 1);
        let ex = extras(&b[0].1);
        assert_eq!(
            ex,
            vec![
                "CATEGORIES:가족",
                "X-GLASSLET-LUNAR:03-15",
                "X-GLASSLET-LINK:glasslet:todo/01ABC",
                "X-SOMETHING;P=1:long line"
            ]
        );
        let j = extras_json(&ex);
        // No null for a key Google may not have: that is a 400 "Required".
        assert!(j["private"].get("glasslet1").is_none());
        let google: Value = json!({"id":"g","iCalUID":"u2","summary":"생일","start":{"date":"2027-03-15"},"end":{"date":"2027-03-16"},"extendedProperties": j});
        let back = to_ics(&google, &[]);
        for l in &ex {
            assert!(back.contains(l.as_str()), "{l} missing in {back}");
        }
        // Long extras split into pieces and come back whole.
        let many: Vec<String> = (0..60)
            .map(|i| format!("X-GLASSLET-NOTE{i}:{}", "가".repeat(20)))
            .collect();
        let j = extras_json(&many);
        assert!(
            j["private"]
                .as_object()
                .unwrap()
                .values()
                .filter_map(Value::as_str)
                .all(|s| s.len() <= 1024)
        );
        assert_eq!(extras_from(&json!({"extendedProperties": j})), many);
    }

    #[test]
    fn stale_pieces_cleared_only_where_google_has_them() {
        let mut body = json!({"extendedProperties": extras_json(&["X-GLASSLET-V:1".into()])});
        let server = json!({"extendedProperties": {"private": {"glasslet0": "a", "glasslet1": "b", "other": "c"}}});
        clear_stale(&mut body, &server);
        let p = &body["extendedProperties"]["private"];
        assert_eq!(p["glasslet0"], "X-GLASSLET-V:1");
        assert!(p.get("glasslet1").is_some_and(Value::is_null));
        assert!(p.get("glasslet2").is_none() && p.get("other").is_none());
    }

    /// Google's API in memory: list (with iCalUID), insert, patch, move. An
    /// event's calendar is in its `_cal`; none is "primary".
    #[derive(Default)]
    struct FakeGoogle {
        events: std::cell::RefCell<Vec<Value>>,
        n: std::cell::Cell<u32>,
        log: std::cell::RefCell<Vec<String>>,
        /// Nulls sent for keys the event did not have (Google: 400 "Required").
        nulls: std::cell::Cell<usize>,
        /// A second calendar, "team".
        team: bool,
        /// Moves are done but answered with 503, as if the answer got lost.
        lose_move: std::cell::Cell<bool>,
    }

    fn resp(status: u16, body: String) -> crate::http::Resp {
        crate::http::Resp {
            status,
            headers: std::collections::BTreeMap::default(),
            body,
        }
    }

    fn last_segment(u: &str) -> String {
        u.split('?')
            .next()
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap()
            .to_string()
    }

    fn cal_of(e: &Value) -> &str {
        e["_cal"].as_str().unwrap_or("primary")
    }

    impl FakeGoogle {
        fn bump(&self) -> String {
            self.n.set(self.n.get() + 1);
            format!("\"e{}\"", self.n.get())
        }

        /// Google merges the map: null deletes a key it has, and is
        /// "Required" for a key it does not have. Whether it could.
        fn merge_private(&self, e: &mut Value, props: &Value) -> bool {
            let new = props["private"].as_object().cloned().unwrap_or_default();
            let missing = new
                .iter()
                .filter(|(k, v)| {
                    v.is_null() && e["extendedProperties"]["private"].get(*k).is_none()
                })
                .count();
            if missing > 0 {
                self.nulls.set(self.nulls.get() + missing);
                return false;
            }
            if !e["extendedProperties"]["private"].is_object() {
                e["extendedProperties"] = json!({"private": {}});
            }
            let have = e["extendedProperties"]["private"].as_object_mut().unwrap();
            for (k, v) in new {
                if v.is_null() {
                    have.remove(&k);
                } else {
                    have.insert(k, v);
                }
            }
            true
        }

        /// The whole series goes; a cancelled event stays behind. The status.
        fn moved(&self, evs: &mut Vec<Value>, cal: &str, id: &str, to: &str) -> u16 {
            if !evs
                .iter()
                .any(|e| cal_of(e) == cal && e["id"] == id && e["status"] != "cancelled")
            {
                return 404;
            }
            for e in evs
                .iter_mut()
                .filter(|e| cal_of(e) == cal && (e["id"] == id || e["recurringEventId"] == id))
            {
                e["_cal"] = json!(to);
                e["etag"] = json!(self.bump());
            }
            evs.push(json!({"id": id, "status": "cancelled", "_cal": cal}));
            if self.lose_move.get() { 503 } else { 200 }
        }
    }

    impl Transport for FakeGoogle {
        fn send(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: Option<&str>,
        ) -> Result<crate::http::Resp, NetError> {
            let ok = |v: Value| Ok(resp(200, v.to_string()));
            let id_in = last_segment;
            if url.contains("oauth2.googleapis.com/token") {
                return ok(json!({"access_token": "acc", "expires_in": 3600}));
            }
            self.log.borrow_mut().push(format!(
                "{method} {}",
                url.split('?').next().unwrap().rsplit('/').next().unwrap()
            ));
            let bump = || self.bump();
            let mut evs = self.events.borrow_mut();
            let cal = url
                .split("/calendars/")
                .nth(1)
                .and_then(|u| u.split('/').next())
                .unwrap_or_default();
            match method {
                "GET" if url.contains("/calendarList") => {
                    let mut l =
                        vec![json!({"id": "primary", "summary": "Me", "accessRole": "owner"})];
                    if self.team {
                        l.push(json!({"id": "team", "summary": "Team", "accessRole": "writer"}));
                    }
                    ok(json!({ "items": l }))
                }
                "POST" if url.contains("/move?destination=") => {
                    let id = id_in(url.split("/move?").next().unwrap());
                    let to = url.split("destination=").nth(1).unwrap();
                    Ok(resp(
                        self.moved(&mut evs, cal, &id, to),
                        json!({"id": id}).to_string(),
                    ))
                }
                "GET" if !url.split('?').next().unwrap().ends_with("/events") => {
                    let id = id_in(url);
                    match evs.iter().find(|e| e["id"] == id.as_str()) {
                        Some(e) => ok(e.clone()),
                        None => Ok(resp(404, String::new())),
                    }
                }
                "GET" => {
                    let want = url
                        .split("iCalUID=")
                        .nth(1)
                        .map(|u| u.split('&').next().unwrap().replace("%40", "@"));
                    let items: Vec<Value> = evs
                        .iter()
                        .filter(|e| cal_of(e) == cal)
                        // Of a series every occurrence, also one shown
                        // without its iCalUID.
                        .filter(|e| {
                            want.as_deref().is_none_or(|w| {
                                e["iCalUID"] == w
                                    || evs.iter().any(|m| {
                                        m["iCalUID"] == w && m["id"] == e["recurringEventId"]
                                    })
                            })
                        })
                        .cloned()
                        .collect();
                    ok(json!({"items": items, "nextSyncToken": format!("t{}", self.n.get())}))
                }
                "POST" => {
                    let mut e: Value = serde_json::from_str(body.unwrap()).unwrap();
                    e["id"] = json!(format!("g{}", evs.len() + 1));
                    e["etag"] = json!(bump());
                    evs.push(e.clone());
                    ok(e)
                }
                "PATCH" => {
                    let id = id_in(url);
                    let Some(e) = evs.iter_mut().find(|e| e["id"] == id.as_str()) else {
                        return Ok(resp(404, String::new()));
                    };
                    if let Some((_, m)) = headers.iter().find(|(k, _)| k == "If-Match")
                        && e["etag"] != m.as_str()
                    {
                        return Ok(resp(412, String::new()));
                    }
                    let b: Value = serde_json::from_str(body.unwrap()).unwrap();
                    for (k, v) in b.as_object().unwrap() {
                        if k != "extendedProperties" {
                            e[k] = v.clone();
                            continue;
                        }
                        if !self.merge_private(e, v) {
                            return Ok(resp(400, r#"{"error":{"message":"Required"}}"#.into()));
                        }
                    }
                    e["etag"] = json!(bump());
                    ok(e.clone())
                }
                _ => ok(Value::Null),
            }
        }
    }

    #[test]
    fn google_round_trip_keeps_day_lines_and_settles() {
        use crate::account::{Account, Kind, State};
        use glasslet_day_core::store::{Roots, Store};
        let base =
            std::env::temp_dir().join(format!("glasslet-gsync-{}", glasslet_shell::id::new()));
        let mut store = Store::load(Roots::under(&base));
        let fake = FakeGoogle::default();
        let client = Client {
            id: "c".into(),
            secret: "s".into(),
            auth_uri: String::new(),
            token_uri: "https://oauth2.googleapis.com/token".into(),
        };
        let mut g = Google {
            t: &fake,
            client,
            tokens: Tokens {
                refresh: "r".into(),
                ..Tokens::default()
            },
            now: 0,
        };
        let mut acc = Account {
            id: "g".into(),
            kind: Kind::Google,
            name: "G".into(),
            url: String::new(),
            user: String::new(),
            calendars: vec![],
            on: true,
            ignored: vec![],
            email: String::new(),
            suite: String::new(),
        };
        let mut st = State::default();
        crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
        let cal = acc.calendars[0].local.clone();
        let mut ev = Event::new(
            "",
            "Birthday",
            Moment::Day(glasslet_cal_core::Date {
                y: 2027,
                m: 3,
                d: 15,
            }),
            Moment::Day(glasslet_cal_core::Date {
                y: 2027,
                m: 3,
                d: 16,
            }),
            Zone::Floating,
        );
        ev.tags = vec!["family".into()];
        let uid = store.create(&cal, ev, 0).unwrap();
        let before = store.text_of(&uid).unwrap();
        let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
        assert_eq!((r.pushed, r.errors.len()), (1, 0), "{:?}", r.errors);
        // The next sync sees its own change and leaves the file alone.
        fake.log.borrow_mut().clear();
        let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
        assert_eq!(
            (r.pulled, r.pushed, r.conflicts),
            (0, 0, 0),
            "{:?}",
            fake.log.borrow()
        );
        assert_eq!(store.text_of(&uid).unwrap(), before);
        // Changed on Google (title): it comes down with the tag still there.
        {
            let mut evs = fake.events.borrow_mut();
            evs[0]["summary"] = json!("Birthday!");
            evs[0]["etag"] = json!("\"other\"");
        }
        let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
        assert_eq!(r.pulled, 1);
        let now = store.text_of(&uid).unwrap();
        assert!(now.contains("Birthday!") && now.contains("family"), "{now}");
        // Edited here, tag gone: Google's piece is deleted, and nothing is
        // sent as null for a piece Google never had (400 "Required").
        store.modify(&uid, 0, |e| e.tags.clear()).unwrap();
        let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
        assert_eq!((r.pushed, r.errors.len()), (1, 0), "{:?}", r.errors);
        let xp = fake.events.borrow()[0]["extendedProperties"]["private"].clone();
        assert!(!xp.to_string().contains("family"), "{xp}");
        // Edited again with no pieces at all: the same PATCH Day sent before.
        store.modify(&uid, 0, |e| e.title = "Moved".into()).unwrap();
        let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
        assert_eq!((r.pushed, r.errors.len()), (1, 0), "{:?}", r.errors);
        assert_eq!(fake.events.borrow()[0]["summary"], "Moved");
        assert_eq!(fake.nulls.get(), 0);
        // A stale edit is refused by If-Match: changed there meanwhile.
        store.modify(&uid, 0, |e| e.title = "Mine".into()).unwrap();
        fake.events.borrow_mut()[0]["etag"] = json!("\"newer\"");
        let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
        assert_eq!(r.errors.len() + r.conflicts, 1, "{r:?}");
        let _ = std::fs::remove_dir_all(base);
    }

    /// A series moved here to another calendar: one `events.move`, no copy,
    /// quiet after. Also when its answer got lost: the next sync finds the
    /// event there instead of failing or making a second one.
    #[test]
    fn a_series_moves_once_even_when_the_answer_is_lost() {
        use crate::account::{Account, Kind, State};
        use glasslet_day_core::store::{Roots, Store, key};
        for lost in [false, true] {
            let base =
                std::env::temp_dir().join(format!("glasslet-gmove-{}", glasslet_shell::id::new()));
            let mut store = Store::load(Roots::under(&base));
            let fake = FakeGoogle {
                team: true,
                ..FakeGoogle::default()
            };
            // One date is cancelled, and names only its series.
            *fake.events.borrow_mut() = vec![
                json!({"id": "s1", "iCalUID": "s1@google.com", "etag": "\"a\"", "status": "confirmed", "summary": "Weekly",
                    "start": {"date": "2027-03-15"}, "end": {"date": "2027-03-16"}, "recurrence": ["RRULE:FREQ=WEEKLY"]}),
                json!({"id": "s1_20270322", "recurringEventId": "s1", "etag": "\"b\"", "status": "cancelled",
                    "originalStartTime": {"date": "2027-03-22"}}),
            ];
            let mut g = Google {
                t: &fake,
                client: Client {
                    id: "c".into(),
                    secret: "s".into(),
                    auth_uri: String::new(),
                    token_uri: "https://oauth2.googleapis.com/token".into(),
                },
                tokens: Tokens {
                    refresh: "r".into(),
                    ..Tokens::default()
                },
                now: 0,
            };
            let mut acc = Account {
                id: "g".into(),
                kind: Kind::Google,
                name: "G".into(),
                url: String::new(),
                user: String::new(),
                calendars: vec![],
                on: true,
                ignored: vec![],
                email: String::new(),
                suite: String::new(),
            };
            let mut st = State::default();
            let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
            assert_eq!((r.pulled, r.errors.len()), (1, 0), "{:?}", r.errors);
            let (me, team) = (
                acc.calendars[0].local.clone(),
                acc.calendars[1].local.clone(),
            );
            let uid = "s1@google.com";
            // The cancelled date is off here from the first listing on.
            assert!(
                store
                    .text_of(&key(&me, uid))
                    .unwrap()
                    .contains("EXDATE;VALUE=DATE:20270322")
            );
            store.move_to_cal(&key(&me, uid), &team, 0).unwrap();
            fake.lose_move.set(lost);
            let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
            assert_eq!(r.errors.len(), usize::from(lost), "{:?}", r.errors);
            if lost {
                let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
                assert!(r.errors.is_empty(), "{:?}", r.errors);
                assert_eq!(r.conflicts, 0);
            }
            fake.log.borrow_mut().clear();
            let r = crate::engine::sync_account(&mut store, &mut acc, &mut g, &mut st, 0);
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert_eq!((r.pulled, r.pushed, r.conflicts), (0, 0, 0));
            assert!(fake.log.borrow().iter().all(|l| l.starts_with("GET")));
            assert!(store.text_of(&key(&me, uid)).is_none());
            assert!(store.text_of(&key(&team, uid)).is_some());
            let _ = std::fs::remove_dir_all(base);
        }
    }
}
