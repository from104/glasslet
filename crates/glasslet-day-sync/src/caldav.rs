//! CalDAV (RFC 4791) with WebDAV sync (RFC 6578): iCloud, Naver, Nextcloud,
//! Fastmail, Radicale… One event = one .ics resource; the file is sent and
//! kept as it is, so lines Day does not know travel untouched.

use roxmltree::{Document, Node};
use std::fmt::Write as _;

use crate::http::{NetError, Transport, base64, join, same_site, send_follow};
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
    n.descendants().find(|c| {
        c.is_element() && c.tag_name().name() == name && c.tag_name().namespace() == Some(ns)
    })
}

fn text_of(n: Node, ns: &str, name: &str) -> Option<String> {
    el(n, ns, name)
        .and_then(|c| c.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn href_in(n: Node, ns: &str, name: &str) -> Option<String> {
    el(n, ns, name)
        .and_then(|c| el(c, DAV, "href"))
        .and_then(|h| h.text())
        .map(|s| s.trim().to_string())
}

/// The `<D:response>` elements of a multistatus answer.
fn responses<'a, 'i>(doc: &'a Document<'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    doc.descendants().filter(|n| {
        n.is_element() && n.tag_name().name() == "response" && n.tag_name().namespace() == Some(DAV)
    })
}

fn clean_etag(s: &str) -> String {
    s.trim().to_string()
}

/// A weak `ETag` (`W/"…"`) cannot be used in If-Match (RFC 9110 §13.1.1).
fn strong(etag: Option<&str>) -> Option<&str> {
    etag.filter(|e| !e.is_empty() && !e.starts_with("W/"))
}

/// A property from the `200` propstat of a response (a server lists the
/// ones it does not have under `404`).
fn prop<'a, 'i>(r: Node<'a, 'i>, ns: &str, name: &str) -> Option<Node<'a, 'i>> {
    r.children()
        .filter(|c| c.is_element() && c.tag_name().name() == "propstat")
        .filter(|ps| {
            ps.children()
                .find(|c| c.tag_name().name() == "status")
                .and_then(|st| st.text())
                .is_none_or(|t| t.contains(" 200"))
        })
        .find_map(|ps| el(ps, ns, name))
}

fn prop_text(r: Node, ns: &str, name: &str) -> Option<String> {
    prop(r, ns, name)
        .and_then(|c| c.text())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// The UID of a calendar object (folded or with parameters).
fn uid_of(ics: &str) -> String {
    if let Some(e) = glasslet_day_core::event::read(ics)
        .ok()
        .and_then(|v| v.into_iter().next())
    {
        return e.uid;
    }
    ics.lines()
        .find_map(|l| {
            let l = l.trim_end_matches('\r');
            let (name, v) = l.split_once(':')?;
            (name.split(';').next()?.eq_ignore_ascii_case("UID")).then(|| v.trim().to_string())
        })
        .unwrap_or_default()
}

fn status_404(r: Node) -> bool {
    r.children()
        .filter(|c| c.is_element() && c.tag_name().name() == "status")
        .any(|s| s.text().is_some_and(|t| t.contains(" 404")))
}

impl CalDav<'_> {
    fn headers(&self, extra: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut h = vec![(
            "Authorization".to_string(),
            format!(
                "Basic {}",
                base64(format!("{}:{}", self.user, self.password).as_bytes())
            ),
        )];
        h.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        h
    }

    /// An address the server gave (an href or a redirect), only on the
    /// account's own site: the password goes with every request.
    fn at(&self, base: &str, href: &str) -> Result<String, RemoteError> {
        let u = join(base, href);
        if !same_site(&self.url, &u) {
            return Err(RemoteError::Net(NetError::Insecure));
        }
        Ok(u)
    }

    fn dav(
        &self,
        method: &str,
        url: &str,
        depth: &str,
        body: &str,
    ) -> Result<(String, String), NetError> {
        let h = self.headers(&[
            ("Depth", depth),
            ("Content-Type", "application/xml; charset=utf-8"),
        ]);
        let (r, at) = send_follow(self.t, method, url, &h, Some(body))?;
        if r.status != 207 && !r.ok() {
            return Err(NetError::Status(r.status, format!("{method} {at}")));
        }
        Ok((r.body, at))
    }

    /// The calendar home: `.well-known/caldav` → principal → home-set.
    ///
    /// # Errors
    ///
    /// `RemoteError` when the server cannot be reached or answers without a calendar home.
    pub fn home(&self) -> Result<String, RemoteError> {
        let given = self
            .url
            .trim_end_matches('/')
            .ends_with(".well-known/caldav")
            || self.url.matches('/').count() > 3;
        if !given {
            // .well-known first (RFC 6764); servers without it are asked at the address itself.
            if let Ok(h) = self.home_from(&join(&self.url, "/.well-known/caldav")) {
                return Ok(h);
            }
        }
        self.home_from(&self.url)
    }

    fn home_from(&self, start: &str) -> Result<String, RemoteError> {
        let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:current-user-principal/><c:calendar-home-set/></d:prop></d:propfind>"#;
        let (xml, at) = self.dav("PROPFIND", start, "0", body)?;
        let doc =
            Document::parse(&xml).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
        if let Some(h) = href_in(doc.root(), CAL, "calendar-home-set") {
            return self.at(&at, &h);
        }
        let p = href_in(doc.root(), DAV, "current-user-principal")
            .ok_or_else(|| RemoteError::Other("no CalDAV principal at this address".into()))?;
        let principal = self.at(&at, &p)?;
        let (xml, at) = self.dav("PROPFIND", &principal, "0", body)?;
        let doc =
            Document::parse(&xml).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
        let h = href_in(doc.root(), CAL, "calendar-home-set")
            .ok_or_else(|| RemoteError::Other("no calendar home".into()))?;
        self.at(&at, &h)
    }
}

impl Remote for CalDav<'_> {
    fn calendars(&mut self) -> Result<Vec<RemoteCal>, RemoteError> {
        let home = self.home()?;
        let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/"><d:prop><d:resourcetype/><d:displayname/><c:supported-calendar-component-set/><a:calendar-color/><d:current-user-privilege-set/></d:prop></d:propfind>"#;
        let (xml, at) = self.dav("PROPFIND", &home, "1", body)?;
        let doc =
            Document::parse(&xml).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
        let mut out = Vec::new();
        for r in responses(&doc) {
            let Some(rt) = prop(r, DAV, "resourcetype") else {
                continue;
            };
            if el(rt, CAL, "calendar").is_none() {
                continue;
            }
            // Calendars that hold events (or say nothing).
            if let Some(set) = prop(r, CAL, "supported-calendar-component-set") {
                let has_event = set
                    .children()
                    .any(|c| c.is_element() && c.attribute("name") == Some("VEVENT"));
                if !has_event {
                    continue;
                }
            }
            let Some(href) = r
                .children()
                .find(|c| c.tag_name().name() == "href")
                .and_then(|h| h.text())
            else {
                continue;
            };
            let url = self.at(&at, href.trim())?;
            let name = prop_text(r, DAV, "displayname").unwrap_or_else(|| {
                url.trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("calendar")
                    .to_string()
            });
            let color = prop_text(r, APPLE, "calendar-color").map(|c| c.chars().take(7).collect());
            // No privilege list: writable (the server says no when it is not).
            let read_only = prop(r, DAV, "current-user-privilege-set").is_some_and(|p| {
                ["write", "write-content", "all"]
                    .iter()
                    .all(|w| el(p, DAV, w).is_none())
            });
            out.push(RemoteCal {
                id: url,
                name,
                color,
                read_only,
            });
        }
        Ok(out)
    }

    fn changes(&mut self, cal: &str, token: Option<&str>) -> Result<Changes, RemoteError> {
        // sync-collection (RFC 6578): with the token, or empty for everything
        // and a first token in one answer; else a full calendar-query.
        let body = format!(
            r#"<?xml version="1.0"?><d:sync-collection xmlns:d="DAV:"><d:sync-token>{}</d:sync-token><d:sync-level>1</d:sync-level><d:prop><d:getetag/></d:prop></d:sync-collection>"#,
            xml_escape(token.unwrap_or(""))
        );
        let h = self.headers(&[
            ("Depth", "0"),
            ("Content-Type", "application/xml; charset=utf-8"),
        ]);
        let (r, at) = send_follow(self.t, "REPORT", cal, &h, Some(&body))?;
        if token.is_some()
            && (r.status == 403
                || r.status == 409
                || r.status == 410
                || (r.status == 400 && r.body.contains("valid-sync-token")))
        {
            return Err(RemoteError::TokenExpired);
        }
        if r.status == 207 {
            let doc = Document::parse(&r.body)
                .map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
            let mut changed = Vec::new();
            let mut deleted = Vec::new();
            for resp in responses(&doc) {
                let Some(href) = resp
                    .children()
                    .find(|c| c.tag_name().name() == "href")
                    .and_then(|h| h.text())
                else {
                    continue;
                };
                let url = self.at(&at, href.trim())?;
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
            let items = if changed.is_empty() {
                Vec::new()
            } else {
                self.multiget(cal, &changed)?
            };
            return Ok(Changes {
                items,
                deleted,
                token: new_token,
                full: token.is_none(),
            });
        }
        // No sync-collection: the token first (so a change made meanwhile
        // is seen next time), then everything.
        let tbody = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/"><d:prop><d:sync-token/><cs:getctag/></d:prop></d:propfind>"#;
        let token = self
            .dav("PROPFIND", cal, "0", tbody)
            .ok()
            .and_then(|(x, _)| {
                let d = Document::parse(&x).ok()?;
                text_of(d.root(), DAV, "sync-token")
            });
        let _ = CS;
        let body = r#"<?xml version="1.0"?><c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter></c:calendar-query>"#;
        let (xml, at) = self.dav("REPORT", cal, "1", body)?;
        let items = self.parse_items(&xml, &at)?;
        Ok(Changes {
            items,
            deleted: Vec::new(),
            token,
            full: true,
        })
    }

    fn put(
        &mut self,
        cal: &str,
        href: Option<&str>,
        etag: Option<&str>,
        uid: &str,
        ics: &str,
    ) -> Result<(String, String), RemoteError> {
        let url = if let Some(h) = href {
            h.to_string()
        } else {
            let name: String = uid
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            format!("{}/{name}.ics", cal.trim_end_matches('/'))
        };
        let mut extra: Vec<(&str, &str)> = vec![("Content-Type", "text/calendar; charset=utf-8")];
        match (href, strong(etag)) {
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
            return Err(RemoteError::Net(NetError::Status(
                r.status,
                format!("PUT {at}"),
            )));
        }
        let etag = if let Some(e) = r.header("etag") {
            clean_etag(e)
        } else {
            // Some servers send no ETag on PUT: ask for it.
            let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:"><d:prop><d:getetag/></d:prop></d:propfind>"#;
            self.dav("PROPFIND", &at, "0", body)
                .ok()
                .and_then(|(x, _)| {
                    Document::parse(&x)
                        .ok()
                        .and_then(|d| text_of(d.root(), DAV, "getetag"))
                })
                .unwrap_or_default()
        };
        Ok((at, etag))
    }

    fn delete(&mut self, _cal: &str, href: &str, etag: Option<&str>) -> Result<(), RemoteError> {
        let h = match strong(etag) {
            Some(e) => self.headers(&[("If-Match", e)]),
            None => self.headers(&[]),
        };
        let (r, _) = send_follow(self.t, "DELETE", href, &h, None)?;
        match r.status {
            200..=299 | 404 | 410 => Ok(()),
            412 => Err(RemoteError::Conflict),
            s => Err(RemoteError::Net(NetError::Status(
                s,
                format!("DELETE {href}"),
            ))),
        }
    }
}

impl CalDav<'_> {
    fn multiget(&self, cal: &str, hrefs: &[String]) -> Result<Vec<RemoteItem>, RemoteError> {
        let mut out = Vec::new();
        for chunk in hrefs.chunks(50) {
            let list = chunk.iter().fold(String::new(), |mut out, h| {
                let _ = write!(out, "<d:href>{}</d:href>", xml_escape(&path_of(h)));
                out
            });
            let body = format!(
                r#"<?xml version="1.0"?><c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop>{list}</c:calendar-multiget>"#
            );
            let (xml, at) = self.dav("REPORT", cal, "1", &body)?;
            out.extend(self.parse_items(&xml, &at)?);
        }
        Ok(out)
    }
}

/// `https://h/a/b.ics` → `/a/b.ics`.
fn path_of(url: &str) -> String {
    let s = url.find("://").map_or(0, |i| i + 3);
    url[s..]
        .find('/')
        .map_or("/".into(), |i| url[s + i..].to_string())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl CalDav<'_> {
    /// Items of a multistatus with calendar-data.
    fn parse_items(&self, xml: &str, at: &str) -> Result<Vec<RemoteItem>, RemoteError> {
        let doc =
            Document::parse(xml).map_err(|e| RemoteError::Net(NetError::Parse(e.to_string())))?;
        let mut out = Vec::new();
        for r in responses(&doc) {
            let Some(href) = r
                .children()
                .find(|c| c.tag_name().name() == "href")
                .and_then(|h| h.text())
            else {
                continue;
            };
            let Some(data) = prop_text(r, CAL, "calendar-data") else {
                continue;
            };
            let etag = prop_text(r, DAV, "getetag")
                .map(|e| clean_etag(&e))
                .unwrap_or_default();
            let uid = uid_of(&data);
            out.push(RemoteItem {
                href: self.at(at, href.trim())?,
                etag,
                uid,
                ics: data,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoNet;
    impl Transport for NoNet {
        fn send(
            &self,
            _: &str,
            _: &str,
            _: &[(String, String)],
            _: Option<&str>,
        ) -> Result<crate::http::Resp, NetError> {
            Err(NetError::Net("no network in tests".into()))
        }
    }

    #[test]
    fn reads_items_and_paths() {
        let xml = r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/cal/a.ics</d:href><d:propstat><d:prop><d:getetag>"e1"</d:getetag><c:calendar-data>BEGIN:VCALENDAR
BEGIN:VEVENT
UID:a
END:VEVENT
END:VCALENDAR
</c:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
        let dav = CalDav {
            t: &NoNet,
            url: "https://h.com/".into(),
            user: "u".into(),
            password: "p".into(),
        };
        let items = dav.parse_items(xml, "https://h.com/cal/").unwrap();
        assert_eq!(items[0].href, "https://h.com/cal/a.ics");
        assert_eq!(items[0].etag, "\"e1\"");
        assert_eq!(items[0].uid, "a");
        assert_eq!(path_of("https://h.com/cal/a.ics"), "/cal/a.ics");
        // An href on another site is refused (the password would go there).
        let evil = xml.replace(
            "<d:href>/cal/a.ics</d:href>",
            "<d:href>https://evil.com/a.ics</d:href>",
        );
        assert!(dav.parse_items(&evil, "https://h.com/cal/").is_err());
        // A property under a 404 propstat is not there.
        let r = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/c/</d:href><d:propstat><d:prop><d:displayname>Home</d:displayname></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat><d:propstat><d:prop><d:current-user-privilege-set/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response></d:multistatus>"#;
        let doc = Document::parse(r).unwrap();
        let resp = responses(&doc).next().unwrap();
        assert!(prop(resp, DAV, "current-user-privilege-set").is_none());
        assert_eq!(prop_text(resp, DAV, "displayname").as_deref(), Some("Home"));
        assert_eq!(
            uid_of(
                "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID;X=1:abc\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
            ),
            "abc"
        );
        assert_eq!(strong(Some("W/\"x\"")), None);
    }
}
