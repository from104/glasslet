//! Google Calendar API v3 (DAY-DESIGN §31.4).
//!
//! Sign-in: OAuth 2.0 for installed apps with PKCE and a loopback redirect
//! (the system browser; scopes `calendar.events` and
//! `calendar.calendarlist.readonly`). The refresh token is kept in the OS
//! keychain by the caller.
//!
//! An event and its changed occurrences (Google: separate events with
//! `recurringEventId`) become one iCalendar series, as Day keeps them.

use std::io::{Read, Write};
use std::net::TcpListener;

use glasslet_day_core::event::{Event, Moment, Remind, read};
use glasslet_day_core::time::{Zone, from_ms};
use serde_json::{Value, json};

use crate::account::hash;
use crate::http::{NetError, Transport, base64url, form, pct};
use crate::remote::{Changes, Remote, RemoteCal, RemoteError, RemoteItem};

const API: &str = "https://www.googleapis.com/calendar/v3";
pub const SCOPES: &str = "https://www.googleapis.com/auth/calendar.events https://www.googleapis.com/auth/calendar.calendarlist.readonly";

/// The OAuth client from Google Cloud (the downloaded JSON).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    pub id: String,
    pub secret: String,
    pub auth_uri: String,
    pub token_uri: String,
}

impl Client {
    /// Reads Google's `client_secret_….json` ("installed" app).
    pub fn parse(text: &str) -> Result<Client, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let o = v.get("installed").or_else(|| v.get("web")).ok_or("not a Google OAuth client file (no \"installed\")")?;
        let s = |k: &str, d: &str| o.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
        let id = s("client_id", "");
        if id.is_empty() {
            return Err("no client_id in the file".into());
        }
        Ok(Client { id, secret: s("client_secret", ""), auth_uri: s("auth_uri", "https://accounts.google.com/o/oauth2/auth"), token_uri: s("token_uri", "https://oauth2.googleapis.com/token") })
    }
}

// ---------------------------------------------------------------- PKCE

/// SHA-256 (FIPS 180-4), for the PKCE challenge only.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    let mut out = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

/// A random-enough PKCE verifier (from the id noise, 3 × 26 chars).
pub fn verifier() -> String {
    format!("{}{}{}", glasslet_shell::id::new(), glasslet_shell::id::new(), glasslet_shell::id::new()).to_lowercase()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    /// When the access token stops working (ms).
    pub expires: i64,
}

fn tokens_from(v: &Value, now: i64, old_refresh: &str) -> Result<Tokens, NetError> {
    let access = v.get("access_token").and_then(Value::as_str).ok_or_else(|| NetError::Auth(v.get("error_description").or(v.get("error")).and_then(Value::as_str).unwrap_or("no token").to_string()))?;
    Ok(Tokens {
        access: access.to_string(),
        refresh: v.get("refresh_token").and_then(Value::as_str).unwrap_or(old_refresh).to_string(),
        expires: now + v.get("expires_in").and_then(Value::as_i64).unwrap_or(3600) * 1000 - 60_000,
    })
}

/// Signs in in the system browser: listens on 127.0.0.1, opens Google's
/// page with `open`, and waits for the code (5 minutes). Returns tokens.
pub fn sign_in(t: &dyn Transport, c: &Client, open: &dyn Fn(&str), now: impl Fn() -> i64) -> Result<Tokens, NetError> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| NetError::Net(e.to_string()))?;
    let port = listener.local_addr().map_err(|e| NetError::Net(e.to_string()))?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let ver = verifier();
    let challenge = base64url(&sha256(ver.as_bytes()));
    let state = glasslet_shell::id::new();
    let url = format!(
        "{}?{}",
        c.auth_uri,
        form(&[("client_id", &c.id), ("redirect_uri", &redirect), ("response_type", "code"), ("scope", SCOPES), ("code_challenge", &challenge), ("code_challenge_method", "S256"), ("state", &state), ("access_type", "offline"), ("prompt", "consent")])
    );
    open(&url);
    // Polled, so a browser that never comes back ends at the deadline.
    listener.set_nonblocking(true).map_err(|e| NetError::Net(e.to_string()))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    let code = loop {
        if std::time::Instant::now() > deadline {
            return Err(NetError::Auth("timed out waiting for the browser".into()));
        }
        let mut s = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(150));
                continue;
            }
            Err(e) => return Err(NetError::Net(e.to_string())),
        };
        let _ = s.set_nonblocking(false);
        let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        let mut buf = [0u8; 4096];
        let n = s.read(&mut buf).unwrap_or(0);
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
        let q = path.split_once('?').map(|x| x.1).unwrap_or("");
        let get = |k: &str| q.split('&').find_map(|p| p.strip_prefix(&format!("{k}="))).map(unpct);
        let ok = get("state").as_deref() == Some(state.as_str()) && get("code").is_some();
        let page = if ok { "Glasslet Day is signed in. You can close this tab." } else { "Glasslet Day: sign-in did not finish. You can close this tab." };
        let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes());
        if let Some(err) = get("error") {
            return Err(NetError::Auth(err));
        }
        if ok {
            break get("code").unwrap_or_default();
        }
    };
    let body = form(&[("code", &code), ("client_id", &c.id), ("client_secret", &c.secret), ("redirect_uri", &redirect), ("grant_type", "authorization_code"), ("code_verifier", &ver)]);
    let r = t.send("POST", &c.token_uri, &[("Content-Type".into(), "application/x-www-form-urlencoded".into())], Some(&body))?;
    let v: Value = serde_json::from_str(&r.body).map_err(|e| NetError::Parse(e.to_string()))?;
    tokens_from(&v, now(), "")
}

fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 3 <= b.len() {
            if let Some(Ok(x)) = s.get(i + 1..i + 3).map(|h| u8::from_str_radix(h, 16)) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A fresh access token from the refresh token.
pub fn refresh(t: &dyn Transport, c: &Client, refresh: &str, now: i64) -> Result<Tokens, NetError> {
    let body = form(&[("client_id", &c.id), ("client_secret", &c.secret), ("refresh_token", refresh), ("grant_type", "refresh_token")]);
    let r = t.send("POST", &c.token_uri, &[("Content-Type".into(), "application/x-www-form-urlencoded".into())], Some(&body))?;
    if r.status == 400 || r.status == 401 {
        return Err(NetError::Auth("Google sign-in expired; sign in again".into()));
    }
    let v: Value = serde_json::from_str(&r.body).map_err(|e| NetError::Parse(e.to_string()))?;
    tokens_from(&v, now, refresh)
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

    fn call(&mut self, method: &str, url: &str, body: Option<&Value>, extra: &[(&str, &str)]) -> Result<(u16, Value), NetError> {
        let mut h = vec![("Authorization".to_string(), self.bearer()?)];
        if body.is_some() {
            h.push(("Content-Type".into(), "application/json".into()));
        }
        h.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let text = body.map(|b| b.to_string());
        let r = self.t.send(method, url, &h, text.as_deref())?;
        if r.status == 401 {
            return Err(NetError::Auth("Google refused the sign-in".into()));
        }
        let v = if r.body.trim().is_empty() { Value::Null } else { serde_json::from_str(&r.body).unwrap_or(Value::Null) };
        Ok((r.status, v))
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
                return Err(RemoteError::Net(NetError::Status(st, v.get("error").and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or("").to_string())));
            }
            items.extend(v.get("items").and_then(Value::as_array).cloned().unwrap_or_default());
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
const GOOGLE_HOLDS: &[&str] = &["UID", "DTSTAMP", "SUMMARY", "DTSTART", "DTEND", "DURATION", "RRULE", "EXDATE", "RDATE", "LOCATION", "DESCRIPTION", "SEQUENCE", "LAST-MODIFIED", "CREATED", "X-GOOGLE-ID", "RECURRENCE-ID"];
const EXTRA_KEY: &str = "glasslet";

/// The VEVENT blocks of a text, unfolded: (RECURRENCE-ID line or "", lines).
fn vevents(ics: &str) -> Vec<(String, Vec<String>)> {
    let mut lines: Vec<String> = Vec::new();
    for l in ics.split('\n').map(|l| l.trim_end_matches('\r')) {
        match (l.strip_prefix(' ').or_else(|| l.strip_prefix('\t')), lines.last_mut()) {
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
                let rid = c.iter().find(|x| x.starts_with("RECURRENCE-ID")).cloned().unwrap_or_default();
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
        let name = l.split([':', ';']).next().unwrap_or("").to_ascii_uppercase();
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
        n += 1;
    }
    // Pieces left from a longer earlier version are cleared (null deletes in a PATCH).
    for k in n..n + 4 {
        map.entry(format!("{EXTRA_KEY}{k}")).or_insert(Value::Null);
    }
    json!({"private": map})
}

fn extras_from(v: &Value) -> Vec<String> {
    let Some(p) = v.get("extendedProperties").and_then(|e| e.get("private")).and_then(Value::as_object) else { return vec![] };
    let mut keys: Vec<(usize, &str)> = p.iter().filter_map(|(k, v)| Some((k.strip_prefix(EXTRA_KEY)?.parse().ok()?, v.as_str()?))).collect();
    keys.sort();
    keys.iter().flat_map(|(_, s)| s.lines().map(str::to_string)).filter(|l| {
        let name = l.split([':', ';']).next().unwrap_or("").to_ascii_uppercase();
        !GOOGLE_HOLDS.contains(&name.as_str()) && !l.starts_with("BEGIN:VEVENT") && !l.starts_with("END:VEVENT") && !l.starts_with("END:VCALENDAR")
    }).collect()
}

/// Two RECURRENCE-ID lines for the same moment (written with or without a zone).
fn same_rid(a: &str, b: &str) -> bool {
    let v = |x: &str| x.rsplit(':').next().unwrap_or("").trim_end_matches('Z').to_string();
    v(a) == v(b)
}

fn esc(s: &str) -> String {
    glasslet_day_core::ics::escape(s)
}

fn ics_moment(name: &str, m: Moment, zone: &Zone) -> String {
    match (m, zone) {
        (Moment::Day(d), _) => format!("{name};VALUE=DATE:{}", d.to_compact()),
        (Moment::At(w), Zone::Named(z)) => format!("{name};TZID={z}:{}", glasslet_day_core::time::ics_wall(w, false)),
        (Moment::At(w), Zone::Utc) => format!("{name}:{}", glasslet_day_core::time::ics_wall(w, true)),
        (Moment::At(w), Zone::Floating) => format!("{name}:{}", glasslet_day_core::time::ics_wall(w, false)),
    }
}

/// The iCalendar text of a series from its Google events (master first or
/// not; exceptions carry `recurringEventId`).
pub fn to_ics(master: &Value, exceptions: &[&Value]) -> String {
    let zone = master.get("start").and_then(|s| s.get("timeZone")).and_then(Value::as_str).map(|z| Zone::Named(z.to_string())).unwrap_or_else(Zone::system);
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut l = vec!["BEGIN:VCALENDAR".to_string(), "VERSION:2.0".into(), "PRODID:-//Glasslet//Day (Google)//EN".into(), "BEGIN:VEVENT".into()];
    l.push(format!("UID:{}", s(master, "iCalUID")));
    l.push(format!("SUMMARY:{}", esc(&s(master, "summary"))));
    if let Some(m) = master.get("start").and_then(|v| moment(v, &zone)) {
        l.push(ics_moment("DTSTART", m, &zone));
    }
    if let Some(m) = master.get("end").and_then(|v| moment(v, &zone)) {
        l.push(ics_moment("DTEND", m, &zone));
    }
    for r in master.get("recurrence").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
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
    if rem.and_then(|r| r.get("useDefault")).and_then(Value::as_bool) != Some(true) {
        for o in rem.and_then(|r| r.get("overrides")).and_then(Value::as_array).into_iter().flatten() {
            if o.get("method").and_then(Value::as_str) == Some("popup")
                && let Some(m) = o.get("minutes").and_then(Value::as_i64)
            {
                l.extend(["BEGIN:VALARM".into(), "ACTION:DISPLAY".into(), format!("TRIGGER:-PT{m}M"), "DESCRIPTION:Reminder".into(), "END:VALARM".into()]);
            }
        }
    }
    l.push("END:VEVENT".into());
    for e in exceptions.iter().filter(|e| s(e, "status") != "cancelled") {
        let Some(rid) = e.get("originalStartTime").and_then(|v| moment(v, &zone)) else { continue };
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
        let loc = s(e, "location");
        if !loc.is_empty() {
            l.push(format!("LOCATION:{}", esc(&loc)));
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
pub fn master_json(ev: &Event) -> Value {
    let z = &ev.zone;
    let mut rec: Vec<String> = Vec::new();
    // The repeat lines as written in the file (RRULE, EXDATE, RDATE).
    let text = glasslet_day_core::event::write(ev, 0);
    for line in text.split("\r\n") {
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
            _ => None,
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
pub fn instance_id(master: &str, rid: Moment, zone: &Zone) -> String {
    match rid {
        Moment::Day(d) => format!("{master}_{}", d.to_compact()),
        Moment::At(w) => format!("{master}_{}", glasslet_day_core::time::ics_wall(from_ms(glasslet_day_core::time::to_ms(w, zone), &Zone::Utc), true)),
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
                RemoteCal { id: s("id"), name: if s("summaryOverride").is_empty() { s("summary") } else { s("summaryOverride") }, color: Some(s("backgroundColor")).filter(|x| !x.is_empty()), read_only: !(role == "owner" || role == "writer") }
            })
            .collect())
    }

    fn changes(&mut self, cal: &str, token: Option<&str>) -> Result<Changes, RemoteError> {
        let base = format!("{API}/calendars/{}/events?maxResults=250&showDeleted=true", pct(cal));
        let (items, last) = match token {
            Some(t) => self.list(&format!("{base}&syncToken={}", pct(t)))?,
            None => self.list(&base)?,
        };
        let new_token = last.get("nextSyncToken").and_then(Value::as_str).map(str::to_string);
        let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        // The series touched: in a full list everything is here; otherwise
        // fetch each touched series whole (master and exceptions) by iCalUID.
        let mut uids: Vec<String> = items.iter().map(|e| s(e, "iCalUID")).filter(|u| !u.is_empty()).collect();
        uids.sort();
        uids.dedup();
        let mut out = Changes { token: new_token, full: token.is_none(), ..Changes::default() };
        for uid in uids {
            let group: Vec<Value> = if token.is_none() {
                items.iter().filter(|e| s(e, "iCalUID") == uid).cloned().collect()
            } else {
                self.list(&format!("{base}&iCalUID={}", pct(&uid)))?.0
            };
            let master = group.iter().find(|e| s(e, "recurringEventId").is_empty());
            let Some(master) = master else { continue };
            if s(master, "status") == "cancelled" {
                out.deleted.push(s(master, "id"));
                continue;
            }
            let ex: Vec<&Value> = group.iter().filter(|e| !s(e, "recurringEventId").is_empty()).collect();
            let etag = format!("{:016x}", hash(&group.iter().map(|e| s(e, "etag")).collect::<Vec<_>>().join(",")));
            out.items.push(RemoteItem { href: s(master, "id"), etag, uid: uid.clone(), ics: to_ics(master, &ex) });
        }
        Ok(out)
    }

    fn put(&mut self, cal: &str, href: Option<&str>, _etag: Option<&str>, uid: &str, ics: &str) -> Result<(String, String), RemoteError> {
        let ev = read(ics).map_err(RemoteError::Other)?.into_iter().next().ok_or_else(|| RemoteError::Other("no event".into()))?;
        let blocks = vevents(ics);
        let extra_of = |rid: &str| blocks.iter().find(|(r, _)| r == rid).map(|(_, l)| extras(l)).unwrap_or_default();
        let mut body = master_json(&ev);
        body["extendedProperties"] = extras_json(&extra_of(""));
        let id = match href {
            None => {
                body["iCalUID"] = json!(uid);
                // Nothing to clear in a new event (nulls only mean "delete" in a PATCH).
                if let Some(m) = body["extendedProperties"]["private"].as_object_mut() {
                    m.retain(|_, v| !v.is_null());
                }
                let (st, v) = self.call("POST", &format!("{API}/calendars/{}/events", pct(cal)), Some(&body), &[])?;
                if !(200..300).contains(&st) {
                    return Err(RemoteError::Net(NetError::Status(st, v.to_string())));
                }
                v.get("id").and_then(Value::as_str).unwrap_or("").to_string()
            }
            Some(id) => {
                let (st, v) = self.call("PATCH", &format!("{API}/calendars/{}/events/{}", pct(cal), pct(id)), Some(&body), &[])?;
                match st {
                    412 => return Err(RemoteError::Conflict),
                    404 | 410 => return Err(RemoteError::Gone),
                    200..=299 => {}
                    _ => return Err(RemoteError::Net(NetError::Status(st, v.to_string()))),
                }
                id.to_string()
            }
        };
        // Changed occurrences: each is Google's instance with its own times.
        for o in &ev.overrides {
            let iid = instance_id(&id, o.rid, &ev.zone);
            let rid_line = ics_moment("RECURRENCE-ID", o.rid, &ev.zone);
            let rid_extra = blocks.iter().find(|(r, _)| !r.is_empty() && same_rid(r, &rid_line)).map(|(_, l)| extras(l)).unwrap_or_default();
            let b = json!({"summary": o.title, "location": o.location, "description": o.note, "start": when_json(o.start, &ev.zone), "end": when_json(o.end, &ev.zone), "extendedProperties": extras_json(&rid_extra)});
            let (st, v) = self.call("PATCH", &format!("{API}/calendars/{}/events/{}", pct(cal), pct(&iid)), Some(&b), &[])?;
            if !(200..300).contains(&st) {
                return Err(RemoteError::Net(NetError::Status(st, v.to_string())));
            }
        }
        // An empty etag: the next sync takes Google's own form back once.
        Ok((id, String::new()))
    }

    fn delete(&mut self, cal: &str, href: &str, _etag: Option<&str>) -> Result<(), RemoteError> {
        let (st, v) = self.call("DELETE", &format!("{API}/calendars/{}/events/{}", pct(cal), pct(href)), None, &[])?;
        match st {
            200..=299 | 404 | 410 => Ok(()),
            412 => Err(RemoteError::Conflict),
            _ => Err(RemoteError::Net(NetError::Status(st, v.to_string()))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glasslet_day_core::time::Wall;

    #[test]
    fn sha256_known_values() {
        let hex = |b: [u8; 32]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        assert_eq!(hex(sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        // RFC 7636 appendix B.
        assert_eq!(base64url(&sha256(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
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
        assert_eq!(ev.overrides[0].start, Moment::At(Wall::new(glasslet_cal_core::Date::parse("2026-12-10").unwrap(), 17, 0)));
        // Back to Google's fields.
        let j = master_json(&ev);
        assert_eq!(j["start"]["timeZone"], "Asia/Seoul");
        assert_eq!(j["start"]["dateTime"], "2026-12-03T15:00:00+09:00");
        assert!(j["recurrence"].as_array().unwrap().iter().any(|r| r.as_str().unwrap().starts_with("RRULE:FREQ=WEEKLY")));
        assert!(j["recurrence"].as_array().unwrap().iter().any(|r| r.as_str().unwrap().starts_with("EXDATE")));
        assert_eq!(j["reminders"]["overrides"][0]["minutes"], 10);
        assert_eq!(instance_id("m1", ev.overrides[0].rid, &ev.zone), "m1_20261210T060000Z");
    }

    #[test]
    fn day_lines_ride_along() {
        let ics = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:u2\r\nDTSTAMP:20261201T000000Z\r\nSUMMARY:생일\r\nDTSTART;VALUE=DATE:20270315\r\nDTEND;VALUE=DATE:20270316\r\nCATEGORIES:가족\r\nX-GLASSLET-LUNAR:03-15\r\nX-GLASSLET-LINK:glasslet:todo/01ABC\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nX-SOMETHING;P=1:long\r\n  line\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let b = vevents(ics);
        assert_eq!(b.len(), 1);
        let ex = extras(&b[0].1);
        assert_eq!(ex, vec!["CATEGORIES:가족", "X-GLASSLET-LUNAR:03-15", "X-GLASSLET-LINK:glasslet:todo/01ABC", "X-SOMETHING;P=1:long line"]);
        let j = extras_json(&ex);
        assert!(j["private"]["glasslet1"].is_null());
        let google: Value = json!({"id":"g","iCalUID":"u2","summary":"생일","start":{"date":"2027-03-15"},"end":{"date":"2027-03-16"},"extendedProperties": j});
        let back = to_ics(&google, &[]);
        for l in &ex {
            assert!(back.contains(l.as_str()), "{l} missing in {back}");
        }
        // Long extras split into pieces and come back whole.
        let many: Vec<String> = (0..60).map(|i| format!("X-GLASSLET-NOTE{i}:{}", "가".repeat(20))).collect();
        let j = extras_json(&many);
        assert!(j["private"].as_object().unwrap().values().filter_map(Value::as_str).all(|s| s.len() <= 1024));
        assert_eq!(extras_from(&json!({"extendedProperties": j})), many);
    }
}
