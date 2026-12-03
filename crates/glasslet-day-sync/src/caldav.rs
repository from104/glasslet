//! CalDAV (RFC 4791) with WebDAV sync (RFC 6578): iCloud, Naver, Nextcloud,
//! Fastmail, Radicale… One event = one .ics resource; the file is sent and
//! kept as it is, so lines Day does not know travel untouched.

use roxmltree::{Document, Node};

use crate::http::{NetError, Transport, base64, join, send_follow};
use crate::remote::{Changes, Remote, RemoteCal, RemoteError, RemoteItem};

const DAV: &str = "DAV:";
const CAL: &str = "urn:ietf:params:xml:ns:caldav";
const CS: &str = "http://calendarserver.org/ns/";
const APPLE: &str = "http://apple.com/ns/ical/";

pub struct CalDav<'t> {
    pub t: &'t dyn Transport,
    /// The address the user gave (a server or a calendar home).
    pub url: String,
    pub user: String,
    pub password: String,
}

fn el<'a, 'i>(n: Node<'a, 'i>, ns: &str, name: &str) -> Option<Node<'a, 'i>> {
    n.descendants().find(|c| c.is_element() && c.tag_name().name() == name && c.tag_name().namespace() == Some(ns))
}

fn text_of(n: Node, ns: &str, name: &str) -> Option<String> {
    el(n, ns, name).and_then(|c| c.text()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn href_in(n: Node, ns: &str, name: &str) -> Option<String> {
    el(n, ns, name).and_then(|c| el(c, DAV, "href")).and_then(|h| h.text()).map(|s| s.trim().to_string())
}

/// The `<D:response>` elements of a multistatus answer.
fn responses<'a, 'i>(doc: &'a Document<'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    doc.descendants().filter(|n| n.is_element() && n.tag_name().name() == "response" && n.tag_name().namespace() == Some(DAV))
}

/// Unescapes the few XML-escaped bytes ETags and hrefs carry (roxmltree
/// already does entity decoding for text; this strips quotes on weak tags).
fn clean_etag(s: &str) -> String {
    s.trim().to_string()
}

fn status_404(r: Node) -> bool {
    r.children().filter(|c| c.is_element() && c.tag_name().name() == "status").any(|s| s.text().is_some_and(|t| t.contains(" 404")))
}

impl CalDav<'_> {
    fn headers(&self, extra: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut h = vec![("Authorization".to_string(), format!("Basic {}", base64(format!("{}:{}", self.user, self.password).as_bytes())))];
        h.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        h
    }

    fn dav(&self, method: &str, url: &str, depth: &str, body: &str) -> Result<(String, String), NetError> {
        let h = self.headers(&[("Depth", depth), ("Content-Type", "application/xml; charset=utf-8")]);
        let (r, at) = send_follow(self.t, method, url, &h, Some(body))?;
        if r.status != 207 && !r.ok() {
            return Err(NetError::Status(r.status, format!("{method} {at}")));
        }
        Ok((r.body, at))
    }

    /// The calendar home: `.well-known/caldav` → principal → home-set.
    pub fn home(&self) -> Result<String, RemoteError> {
        let start = if self.url.trim_end_matches('/').ends_with(".well-known/caldav") || self.url.matches('/').count() > 3 {
            self.url.clone()
        } else {
            join(&self.url, "/.well-known/caldav")
        };
        let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:current-user-principal/><c:calendar-home-set/></d:prop></d:propfind>"#;
        let (xml, at) = self.dav("PROPFIND", &start, "0", body)?;
        let doc = Document::parse(&xml).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
        if let Some(h) = href_in(doc.root(), CAL, "calendar-home-set") {
            return Ok(join(&at, &h));
        }
        let p = href_in(doc.root(), DAV, "current-user-principal").ok_or_else(|| RemoteError::Other("no CalDAV principal at this address".into()))?;
        let principal = join(&at, &p);
        let (xml, at) = self.dav("PROPFIND", &principal, "0", body)?;
        let doc = Document::parse(&xml).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
        let h = href_in(doc.root(), CAL, "calendar-home-set").ok_or_else(|| RemoteError::Other("no calendar home".into()))?;
        Ok(join(&at, &h))
    }
}

impl Remote for CalDav<'_> {
    fn calendars(&mut self) -> Result<Vec<RemoteCal>, RemoteError> {
        let home = self.home()?;
        let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/"><d:prop><d:resourcetype/><d:displayname/><c:supported-calendar-component-set/><a:calendar-color/><d:current-user-privilege-set/></d:prop></d:propfind>"#;
        let (xml, at) = self.dav("PROPFIND", &home, "1", body)?;
        let doc = Document::parse(&xml).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
        let mut out = Vec::new();
        for r in responses(&doc) {
            let Some(rt) = el(r, DAV, "resourcetype") else { continue };
            if el(rt, CAL, "calendar").is_none() {
                continue;
            }
            // Calendars that hold events (or say nothing).
            if let Some(set) = el(r, CAL, "supported-calendar-component-set") {
                let has_event = set.children().any(|c| c.is_element() && c.attribute("name") == Some("VEVENT"));
                if !has_event {
                    continue;
                }
            }
            let Some(href) = r.children().find(|c| c.tag_name().name() == "href").and_then(|h| h.text()) else { continue };
            let url = join(&at, href.trim());
            let name = text_of(r, DAV, "displayname").unwrap_or_else(|| url.trim_end_matches('/').rsplit('/').next().unwrap_or("calendar").to_string());
            let color = text_of(r, APPLE, "calendar-color").map(|c| c.chars().take(7).collect());
            let read_only = el(r, DAV, "current-user-privilege-set").is_some_and(|p| el(p, DAV, "write").is_none() && el(p, DAV, "all").is_none());
            out.push(RemoteCal { id: url, name, color, read_only });
        }
        Ok(out)
    }

    fn changes(&mut self, cal: &str, token: Option<&str>) -> Result<Changes, RemoteError> {
        // sync-collection with the token, else a full calendar-query.
        if let Some(tok) = token {
            let body = format!(
                r#"<?xml version="1.0"?><d:sync-collection xmlns:d="DAV:"><d:sync-token>{}</d:sync-token><d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>"#,
                xml_escape(tok)
            );
            let h = self.headers(&[("Depth", "1"), ("Content-Type", "application/xml; charset=utf-8")]);
            let (r, at) = send_follow(self.t, "REPORT", cal, &h, Some(&body))?;
            if r.status == 403 || r.status == 409 || r.status == 410 || (r.status == 400 && r.body.contains("valid-sync-token")) {
                return Err(RemoteError::TokenExpired);
            }
            if r.status == 207 {
                let doc = Document::parse(&r.body).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
                let mut changed = Vec::new();
                let mut deleted = Vec::new();
                for resp in responses(&doc) {
                    let Some(href) = resp.children().find(|c| c.tag_name().name() == "href").and_then(|h| h.text()) else { continue };
                    let url = join(&at, href.trim());
                    if url.trim_end_matches('/') == cal.trim_end_matches('/') {
                        continue;
                    }
                    if status_404(resp) {
                        deleted.push(url);
                    } else {
                        changed.push(url);
                    }
                }
                let new_token = text_of(doc.root(), DAV, "sync-token");
                let items = if changed.is_empty() { Vec::new() } else { self.multiget(cal, &changed)? };
                return Ok(Changes { items, deleted, token: new_token, full: false });
            }
            // Not supported: fall back to a full listing.
        }
        let body = r#"<?xml version="1.0"?><c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter></c:calendar-query>"#;
        let (xml, at) = self.dav("REPORT", cal, "1", body)?;
        let items = parse_items(&xml, &at)?;
        // A token for next time (sync-token, if the server has one).
        let tbody = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/"><d:prop><d:sync-token/><cs:getctag/></d:prop></d:propfind>"#;
        let token = self.dav("PROPFIND", cal, "0", tbody).ok().and_then(|(x, _)| {
            let d = Document::parse(&x).ok()?;
            text_of(d.root(), DAV, "sync-token")
        });
        let _ = CS;
        Ok(Changes { items, deleted: Vec::new(), token, full: true })
    }

    fn put(&mut self, cal: &str, href: Option<&str>, etag: Option<&str>, uid: &str, ics: &str) -> Result<(String, String), RemoteError> {
        let url = match href {
            Some(h) => h.to_string(),
            None => {
                let name: String = uid.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
                format!("{}/{name}.ics", cal.trim_end_matches('/'))
            }
        };
        let mut extra: Vec<(&str, &str)> = vec![("Content-Type", "text/calendar; charset=utf-8")];
        match (href, etag) {
            (None, _) => extra.push(("If-None-Match", "*")),
            (Some(_), Some(e)) => extra.push(("If-Match", e)),
            _ => {}
        }
        let h = self.headers(&extra);
        let (r, at) = send_follow(self.t, "PUT", &url, &h, Some(ics))?;
        if r.status == 412 {
            return Err(RemoteError::Conflict);
        }
        if !r.ok() {
            return Err(RemoteError::Net(NetError::Status(r.status, format!("PUT {at}"))));
        }
        let etag = match r.header("etag") {
            Some(e) => clean_etag(e),
            None => {
                // Some servers send no ETag on PUT: ask for it.
                let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:"><d:prop><d:getetag/></d:prop></d:propfind>"#;
                self.dav("PROPFIND", &at, "0", body).ok().and_then(|(x, _)| Document::parse(&x).ok().and_then(|d| text_of(d.root(), DAV, "getetag"))).unwrap_or_default()
            }
        };
        Ok((at, etag))
    }

    fn delete(&mut self, _cal: &str, href: &str, etag: Option<&str>) -> Result<(), RemoteError> {
        let h = match etag {
            Some(e) => self.headers(&[("If-Match", e)]),
            None => self.headers(&[]),
        };
        let (r, _) = send_follow(self.t, "DELETE", href, &h, None)?;
        match r.status {
            200..=299 | 404 | 410 => Ok(()),
            412 => Err(RemoteError::Conflict),
            s => Err(RemoteError::Net(NetError::Status(s, format!("DELETE {href}")))),
        }
    }
}

impl CalDav<'_> {
    fn multiget(&self, cal: &str, hrefs: &[String]) -> Result<Vec<RemoteItem>, RemoteError> {
        let mut out = Vec::new();
        for chunk in hrefs.chunks(50) {
            let list: String = chunk.iter().map(|h| format!("<d:href>{}</d:href>", xml_escape(&path_of(h)))).collect();
            let body = format!(
                r#"<?xml version="1.0"?><c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop>{list}</c:calendar-multiget>"#
            );
            let (xml, at) = self.dav("REPORT", cal, "1", &body)?;
            out.extend(parse_items(&xml, &at)?);
        }
        Ok(out)
    }
}

/// `https://h/a/b.ics` → `/a/b.ics`.
fn path_of(url: &str) -> String {
    let s = url.find("://").map_or(0, |i| i + 3);
    url[s..].find('/').map_or("/".into(), |i| url[s + i..].to_string())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Items of a multistatus with calendar-data.
fn parse_items(xml: &str, at: &str) -> Result<Vec<RemoteItem>, RemoteError> {
    let doc = Document::parse(xml).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
    let mut out = Vec::new();
    for r in responses(&doc) {
        let Some(href) = r.children().find(|c| c.tag_name().name() == "href").and_then(|h| h.text()) else { continue };
        let Some(data) = text_of(r, CAL, "calendar-data") else { continue };
        let etag = text_of(r, DAV, "getetag").map(|e| clean_etag(&e)).unwrap_or_default();
        let uid = data.lines().find_map(|l| l.trim_end_matches('\r').strip_prefix("UID:")).map(|u| u.trim().to_string()).unwrap_or_default();
        out.push(RemoteItem { href: join(at, href.trim()), etag, uid, ics: data });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_items_and_paths() {
        let xml = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/cal/a.ics</d:href><d:propstat><d:prop><d:getetag>"e1"</d:getetag><c:calendar-data>BEGIN:VCALENDAR
BEGIN:VEVENT
UID:a
END:VEVENT
END:VCALENDAR
</c:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
        let items = parse_items(xml, "https://h.com/cal/").unwrap();
        assert_eq!(items[0].href, "https://h.com/cal/a.ics");
        assert_eq!(items[0].etag, "\"e1\"");
        assert_eq!(items[0].uid, "a");
        assert_eq!(path_of("https://h.com/cal/a.ics"), "/cal/a.ics");
    }
}
