//! A small HTTP client for CalDAV and Google APIs (ureq with the system TLS, as
//! Calc's rates and Clock's update check). Any method, redirects followed
//! by hand (keeping the method: PROPFIND on `/.well-known/caldav`), status
//! codes returned, not raised.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum NetError {
    /// No connection, DNS, TLS, timeout.
    Net(String),
    /// 401/403.
    Auth(String),
    /// Any other unexpected status.
    Status(u16, String),
    /// The server's answer was not understood.
    Parse(String),
    /// A plain `http://` address that is not on this machine.
    Insecure,
}

impl NetError {
    /// The network could not be reached (no connection, DNS, TLS, timeout):
    /// wait quietly and try again; not a server's answer.
    #[must_use]
    pub fn is_offline(&self) -> bool {
        matches!(self, NetError::Net(_))
    }
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::Net(e) => write!(f, "network: {e}"),
            NetError::Auth(e) => write!(f, "sign-in failed: {e}"),
            NetError::Status(s, e) => write!(f, "server answered {s}: {e}"),
            NetError::Parse(e) => write!(f, "could not read the server's answer: {e}"),
            NetError::Insecure => write!(
                f,
                "only https:// addresses on the account's own site (or this computer)"
            ),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Resp {
    pub status: u16,
    /// Lower-case header names.
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

impl Resp {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
    #[must_use]
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Sends requests. A test can swap the transport.
pub trait Transport {
    /// Sends one request and returns the status, headers and body.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request or an unexpected status.
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<Resp, NetError>;
}

pub struct Ureq {
    agent: ureq::Agent,
}

impl Default for Ureq {
    fn default() -> Self {
        let tls = ureq::tls::TlsConfig::builder();
        // The system TLS trusts the system's roots. ureq's default is its
        // bundled web roots with the system's turned off, and Schannel then
        // refuses every Google host: "unable to find any user-specified
        // roots in the final cert chain" (DEVELOP-en.md "HTTPS roots").
        #[cfg(feature = "tls-native")]
        let tls = tls
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier);
        // rustls keeps the bundled web roots: Android apps have no system
        // store to link, and rustls checks anchors by key, not by bytes.
        #[cfg(all(feature = "tls-rustls", not(feature = "tls-native")))]
        let tls = tls.provider(ureq::tls::TlsProvider::Rustls);
        let tls = tls.build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .max_redirects(0)
            .allow_non_standard_methods(true)
            .timeout_global(Some(Duration::from_secs(40)))
            .user_agent(concat!("glasslet/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Ureq { agent }
    }
}

impl Transport for Ureq {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<Resp, NetError> {
        let mut b = ureq::http::Request::builder().method(method).uri(url);
        for (k, v) in headers {
            b = b.header(k.as_str(), v.as_str());
        }
        let req = b
            .body(body.unwrap_or("").to_string())
            .map_err(|e| NetError::Net(e.to_string()))?;
        let resp = self
            .agent
            .run(req)
            .map_err(|e| NetError::Net(e.to_string()))?;
        let status = resp.status().as_u16();
        let headers = resp
            .headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_ascii_lowercase(),
                    v.to_str().unwrap_or("").to_string(),
                )
            })
            .collect();
        let mut body = resp.into_body();
        let text = body
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| NetError::Net(e.to_string()))?;
        Ok(Resp {
            status,
            headers,
            body: text,
        })
    }
}

/// The scheme and host of an address (lowercase, no port); None when it has
/// a user name or password in it, or no host.
#[must_use]
pub fn host_of(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    let auth = rest.split(['/', '?', '#']).next()?;
    if auth.contains('@') || auth.is_empty() {
        return None;
    }
    let host = if auth.starts_with('[') {
        auth.split_inclusive(']').next()?
    } else {
        auth.split(':').next()?
    };
    (!host.is_empty()).then(|| (scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

/// True for https://, or http:// to this computer (tests, a local server).
#[must_use]
pub fn allowed(url: &str) -> bool {
    match host_of(url) {
        Some((s, _)) if s == "https" => true,
        Some((s, h)) if s == "http" => matches!(h.as_str(), "localhost" | "127.0.0.1" | "[::1]"),
        _ => false,
    }
}

/// The site of a host: its last two labels (three for names like
/// `example.co.kr`), so `p12-caldav.icloud.com` and `caldav.icloud.com` match.
fn site(host: &str) -> String {
    let labels: Vec<&str> = host.split('.').collect();
    let n = labels.len();
    let keep = if n >= 3 && labels[n - 1].len() == 2 && labels[n - 2].len() <= 3 {
        3
    } else {
        2
    };
    labels[n.saturating_sub(keep)..].join(".")
}

/// Whether a sign-in may go to `b` when the account is at `a`.
#[must_use]
pub fn same_site(a: &str, b: &str) -> bool {
    match (host_of(a), host_of(b)) {
        (Some((_, x)), Some((_, y))) => x == y || site(&x) == site(&y),
        _ => false,
    }
}

/// Resolves `href` (absolute, `/path` or relative) against `base`.
#[must_use]
pub fn join(base: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let host_end = base[scheme_end..]
        .find('/')
        .map_or(base.len(), |i| scheme_end + i);
    if href.starts_with('/') {
        return format!("{}{href}", &base[..host_end]);
    }
    let dir = match base.rfind('/') {
        Some(i) if i >= host_end => &base[..=i],
        _ => return format!("{}/{href}", &base[..host_end]),
    };
    format!("{dir}{href}")
}

/// Sends, following up to 5 redirects with the same method and body, only
/// within the same site (the sign-in goes with every request).
///
/// # Errors
///
/// `Insecure` for a plain `http://` address that is not on this machine, `NetError` on a failed request.
pub fn send_follow(
    t: &dyn Transport,
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> Result<(Resp, String), NetError> {
    let first = url.to_string();
    let mut url = url.to_string();
    for _ in 0..5 {
        if !allowed(&url) {
            return Err(NetError::Insecure);
        }
        let r = t.send(method, &url, headers, body)?;
        if matches!(r.status, 301 | 302 | 303 | 307 | 308)
            && let Some(loc) = r.header("location")
        {
            url = join(&url, loc);
            if !same_site(&first, &url) {
                return Err(NetError::Insecure);
            }
            continue;
        }
        // An expired sync token is a 403 the caller handles (RFC 6578 §3.2).
        if r.status == 403 && r.body.contains("valid-sync-token") {
            return Ok((r, url));
        }
        if r.status == 401 || r.status == 403 {
            return Err(NetError::Auth(format!("{} {}", r.status, url)));
        }
        return Ok((r, url));
    }
    Err(NetError::Net("too many redirects".into()))
}

/// Base64 (standard alphabet, padded) for Basic sign-in.
#[must_use]
pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            A[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            A[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Base64url without padding (PKCE).
#[must_use]
pub fn base64url(data: &[u8]) -> String {
    base64(data)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_string()
}

/// `a=b&c=d` with percent-encoding.
#[must_use]
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", pct(k), pct(v)))
        .collect::<Vec<_>>()
        .join("&")
}

#[must_use]
pub fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// (method, address, body) of a request.
    pub(crate) type Sent = (String, String, String);

    /// Answers by address (status, body); keeps what was sent.
    pub(crate) struct Fake {
        pub answer: fn(&str) -> (u16, &'static str),
        pub sent: std::cell::RefCell<Vec<Sent>>,
    }

    impl Transport for Fake {
        fn send(
            &self,
            method: &str,
            url: &str,
            _: &[(String, String)],
            body: Option<&str>,
        ) -> Result<Resp, NetError> {
            let sent = (method.into(), url.into(), body.unwrap_or("").into());
            self.sent.borrow_mut().push(sent);
            let (status, body) = (self.answer)(url);
            Ok(Resp {
                status,
                body: body.into(),
                ..Resp::default()
            })
        }
    }

    #[test]
    fn secrets_go_only_to_safe_addresses_of_the_same_site() {
        for url in ["https://a", "http://127.0.0.1:8080/", "http://[::1]:80/x"] {
            assert!(allowed(url), "{url}");
        }
        for url in [
            "http://example.com/",
            "http://localhost.evil.com/",
            "http://127.0.0.1@evil.com/",
            "https://user:pw@host.com/",
        ] {
            assert!(!allowed(url), "{url}");
        }
        let icloud = |b| same_site("https://caldav.icloud.com/", b);
        assert!(icloud("https://p12-caldav.icloud.com:443/1/"));
        assert!(!icloud("https://evil.com/icloud.com/"));
        // "co.kr" is no site.
        assert!(!same_site(
            "https://a.example.co.kr/",
            "https://other.co.kr/"
        ));
    }

    /// The TLS setup is built at the handshake, so reach one: a local
    /// listener that hangs up. A root setting the build lacks (ureq panics
    /// on those) would show here, offline, on every platform.
    #[test]
    fn tls_setup_reaches_a_handshake() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || drop(listener.accept()));
        let r = Ureq::default().send("GET", &url, &[], None);
        assert!(matches!(r, Err(NetError::Net(_))));
        server.join().unwrap();
    }
}
