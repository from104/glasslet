//! A small HTTP client for CalDAV and Google (ureq with the system TLS, as
//! Calc's rates and Clock's update check). Any method, redirects followed
//! by hand (keeping the method: PROPFIND on `/.well-known/caldav`), status
//! codes returned, not raised.

use std::collections::BTreeMap;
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

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::Net(e) => write!(f, "network: {e}"),
            NetError::Auth(e) => write!(f, "sign-in failed: {e}"),
            NetError::Status(s, e) => write!(f, "server answered {s}: {e}"),
            NetError::Parse(e) => write!(f, "could not read the server's answer: {e}"),
            NetError::Insecure => write!(f, "only https:// addresses (or this computer)"),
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
        self.headers.get(&name.to_ascii_lowercase()).map(String::as_str)
    }
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Sends requests. A test can swap the transport.
pub trait Transport {
    fn send(&self, method: &str, url: &str, headers: &[(String, String)], body: Option<&str>) -> Result<Resp, NetError>;
}

pub struct Ureq {
    agent: ureq::Agent,
}

impl Default for Ureq {
    fn default() -> Self {
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .max_redirects(0)
            .allow_non_standard_methods(true)
            .timeout_global(Some(Duration::from_secs(40)))
            .user_agent(concat!("glasslet-day/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Ureq { agent }
    }
}

impl Transport for Ureq {
    fn send(&self, method: &str, url: &str, headers: &[(String, String)], body: Option<&str>) -> Result<Resp, NetError> {
        let mut b = ureq::http::Request::builder().method(method).uri(url);
        for (k, v) in headers {
            b = b.header(k.as_str(), v.as_str());
        }
        let req = b.body(body.unwrap_or("").to_string()).map_err(|e| NetError::Net(e.to_string()))?;
        let resp = self.agent.run(req).map_err(|e| NetError::Net(e.to_string()))?;
        let status = resp.status().as_u16();
        let headers = resp.headers().iter().map(|(k, v)| (k.as_str().to_ascii_lowercase(), v.to_str().unwrap_or("").to_string())).collect();
        let mut body = resp.into_body();
        let text = body.with_config().limit(64 * 1024 * 1024).read_to_string().map_err(|e| NetError::Net(e.to_string()))?;
        Ok(Resp { status, headers, body: text })
    }
}

/// True for https://, or http:// to this computer (tests, a local server).
pub fn allowed(url: &str) -> bool {
    let l = url.to_ascii_lowercase();
    l.starts_with("https://") || l.starts_with("http://localhost") || l.starts_with("http://127.0.0.1") || l.starts_with("http://[::1]")
}

/// Resolves `href` (absolute, `/path` or relative) against `base`.
pub fn join(base: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let host_end = base[scheme_end..].find('/').map_or(base.len(), |i| scheme_end + i);
    if href.starts_with('/') {
        return format!("{}{href}", &base[..host_end]);
    }
    let dir = match base.rfind('/') {
        Some(i) if i >= host_end => &base[..=i],
        _ => return format!("{}/{href}", &base[..host_end]),
    };
    format!("{dir}{href}")
}

/// Sends, following up to 5 redirects with the same method and body.
pub fn send_follow(t: &dyn Transport, method: &str, url: &str, headers: &[(String, String)], body: Option<&str>) -> Result<(Resp, String), NetError> {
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
            continue;
        }
        if r.status == 401 || r.status == 403 {
            return Err(NetError::Auth(format!("{} {}", r.status, url)));
        }
        return Ok((r, url));
    }
    Err(NetError::Net("too many redirects".into()))
}

/// Base64 (standard alphabet, padded) for Basic sign-in.
pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Base64url without padding (PKCE).
pub fn base64url(data: &[u8]) -> String {
    base64(data).replace('+', "-").replace('/', "_").trim_end_matches('=').to_string()
}

/// `a=b&c=d` with percent-encoding.
pub fn form(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{}={}", pct(k), pct(v))).collect::<Vec<_>>().join("&")
}

pub fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(base64(b"user:pass"), "dXNlcjpwYXNz");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64url(&[0xfb, 0xff]), "-_8");
        assert_eq!(join("https://h.com/a/b/", "c.ics"), "https://h.com/a/b/c.ics");
        assert_eq!(join("https://h.com/a/b/", "/x/"), "https://h.com/x/");
        assert_eq!(join("https://h.com", "/x/"), "https://h.com/x/");
        assert!(allowed("https://a"));
        assert!(allowed("http://127.0.0.1:8080/"));
        assert!(!allowed("http://example.com/"));
        assert_eq!(pct("a b/c"), "a%20b%2Fc");
    }
}
