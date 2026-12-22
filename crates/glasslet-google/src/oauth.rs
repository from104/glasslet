//! Google OAuth 2.0 for installed apps (shared by Day and Memo): the
//! client file, PKCE with a loopback redirect in the system browser, and
//! refreshing. Each app asks for its own scopes and keeps its own refresh
//! token in the OS keychain.

use glasslet_num::to_int;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::http::{NetError, Resp, Transport, base64url, form};

/// The Suite's Google OAuth client file: `<config>/google-client.json`,
/// else Day's older place `<config>/day/google-client.json`. Returns the
/// first that exists, or the Suite place when neither does.
#[must_use]
pub fn client_file(config_root: &Path) -> PathBuf {
    let suite = config_root.join("google-client.json");
    let day = config_root.join("day").join("google-client.json");
    if !suite.exists() && day.exists() {
        day
    } else {
        suite
    }
}

/// The Suite's own OAuth client, baked in at build time (see build.rs):
/// a "Desktop app" client, so signing in needs only the browser. `None`
/// in a build made without one.
#[must_use]
pub fn builtin_client() -> Option<Client> {
    const TEXT: &str = include_str!(concat!(env!("OUT_DIR"), "/builtin-client.json"));
    (!TEXT.trim().is_empty())
        .then(|| Client::parse(TEXT).ok())
        .flatten()
}

/// True when signing in can start: a client file of the person's own, or
/// the built-in client.
#[must_use]
pub fn has_client(config_root: &Path) -> bool {
    client_file(config_root).exists() || builtin_client().is_some()
}

/// The client to sign in with: a client file the person gave (it wins, so
/// one can use their own Google Cloud project), else the built-in one.
///
/// # Errors
///
/// When the client file cannot be read and no built-in client exists, or its text is not a Google OAuth client file.
pub fn load_client(config_root: &Path) -> Result<Client, String> {
    match std::fs::read_to_string(client_file(config_root)) {
        Ok(t) => Client::parse(&t),
        Err(_) => builtin_client()
            .ok_or_else(|| "no Google OAuth client file yet; give it once (see Help)".to_string()),
    }
}

/// Keeps a client file for the whole Suite (checked first).
///
/// # Errors
///
/// When the text is not a Google OAuth client file, or the file cannot be written.
pub fn save_client(config_root: &Path, text: &str) -> Result<Client, String> {
    let c = Client::parse(text)?;
    std::fs::create_dir_all(config_root).map_err(|e| e.to_string())?;
    let f = config_root.join("google-client.json");
    glasslet_shell::paths::write_atomic(&f, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600));
    }
    Ok(c)
}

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
    ///
    /// # Errors
    ///
    /// When the text is not JSON, has no `installed` object or no client id.
    pub fn parse(text: &str) -> Result<Client, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let o = v
            .get("installed")
            .or_else(|| v.get("web"))
            .ok_or("not a Google OAuth client file (no \"installed\")")?;
        let s = |k: &str, d: &str| o.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
        let id = s("client_id", "");
        if id.is_empty() {
            return Err("no client_id in the file".into());
        }
        // Google's own addresses always: a file never decides where the
        // sign-in or the tokens go.
        Ok(Client {
            id,
            secret: s("client_secret", ""),
            auth_uri: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_uri: "https://oauth2.googleapis.com/token".into(),
        })
    }
}

// ---------------------------------------------------------------- PKCE

/// SHA-256 (FIPS 180-4), for the PKCE challenge only.
#[must_use]
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];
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
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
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
/// 32 random bytes from the system (RFC 7636 §4.1), base64url: 43 characters.
///
/// # Panics
///
/// When the system has no random numbers.
#[must_use]
pub fn verifier() -> String {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).expect("the system's random numbers");
    base64url(&b)
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    /// When the access token stops working (ms).
    pub expires: i64,
    /// The scopes Google granted (its `scope` answer; empty when it did
    /// not say). The consent screen lets a person untick some.
    pub scope: Vec<String>,
    /// Who signed in: the `email` of the `id_token` (asked with the
    /// `openid email` scopes; "" when Google sent none). The token itself
    /// is not kept.
    pub email: String,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never a token in a log or a panic message.
        f.debug_struct("Tokens")
            .field("access", &"…")
            .field("refresh", &"…")
            .field("expires", &self.expires)
            .field("email", &self.email)
            .finish()
    }
}

fn tokens_from(v: &Value, now: i64, old_refresh: &str) -> Result<Tokens, NetError> {
    let access = v
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            NetError::Auth(
                v.get("error_description")
                    .or(v.get("error"))
                    .and_then(Value::as_str)
                    .unwrap_or("no token")
                    .to_string(),
            )
        })?;
    Ok(Tokens {
        access: access.to_string(),
        refresh: v
            .get("refresh_token")
            .and_then(Value::as_str)
            .unwrap_or(old_refresh)
            .to_string(),
        expires: now + v.get("expires_in").and_then(Value::as_i64).unwrap_or(3600) * 1000 - 60_000,
        scope: v
            .get("scope")
            .and_then(Value::as_str)
            .map(|s| s.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default(),
        email: v
            .get("id_token")
            .and_then(Value::as_str)
            .map(id_token_email)
            .unwrap_or_default(),
    })
}

/// The `email` claim of an ID token. Read without checking its signature:
/// it came straight from Google's token endpoint over TLS, which Google's
/// `OpenID` Connect guide allows. "" when it cannot be read.
pub fn id_token_email(jwt: &str) -> String {
    let Some(body) = jwt.split('.').nth(1) else {
        return String::new();
    };
    let Some(bytes) = base64url_decode(body) else {
        return String::new();
    };
    let v: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    // An address Google has not checked names no one for sure: the
    // caller then asks Google by other means (agy implementation audit #11).
    if v.get("email_verified").and_then(Value::as_bool) == Some(false) {
        return String::new();
    }
    v.get("email")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_lowercase()
}

/// Base64url without padding (the JWT form); `None` on a bad character.
fn base64url_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        }))
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes().filter(|c| *c != b'=') {
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(to_int::<u8>((acc >> bits) & 0xff));
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// How the consent page is asked for (the account is the person's choice
/// in the browser; these only suggest it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    /// Names the app on the page the browser lands on.
    pub app: String,
    /// `login_hint`: the account to suggest (signing one account in again).
    pub hint: Option<String>,
    /// Show Google's account chooser even when one account is signed in
    /// in the browser (adding another account).
    pub choose: bool,
}

/// Signs in in the system browser for `scopes` (`app` names the app on
/// the page the browser lands on): listens on 127.0.0.1, opens Google's
/// page with `open`, and waits for the code (5 minutes). Returns tokens.
///
/// # Errors
///
/// `NetError` when the browser or the loopback listener fails, the person refuses or the time runs out, or Google refuses the code.
pub fn sign_in(
    t: &dyn Transport,
    c: &Client,
    scopes: &str,
    app: &str,
    open: &dyn Fn(&str),
    now: impl Fn() -> i64,
) -> Result<Tokens, NetError> {
    sign_in_until(
        t,
        c,
        scopes,
        app,
        open,
        now,
        &std::sync::atomic::AtomicBool::new(false),
    )
}

/// [`sign_in`] that stops (an `Auth("cancelled")` error) as soon as
/// `cancel` is set: the app's "cancel" while the browser is open.
///
/// # Errors
///
/// As `sign_in`, and `Auth("cancelled")` once `cancel` is set.
pub fn sign_in_until(
    t: &dyn Transport,
    c: &Client,
    scopes: &str,
    app: &str,
    open: &dyn Fn(&str),
    now: impl Fn() -> i64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Tokens, NetError> {
    sign_in_asking(
        t,
        c,
        scopes,
        &Ask {
            app: app.to_string(),
            ..Ask::default()
        },
        open,
        now,
        cancel,
    )
}

/// The consent page's address (without the parts that change each time).
fn auth_url(
    c: &Client,
    redirect: &str,
    scopes: &str,
    challenge: &str,
    state: &str,
    ask: &Ask,
) -> String {
    let prompt = if ask.choose {
        "consent select_account"
    } else {
        "consent"
    };
    let mut q = vec![
        ("client_id", c.id.as_str()),
        ("redirect_uri", redirect),
        ("response_type", "code"),
        ("scope", scopes),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("access_type", "offline"),
        ("prompt", prompt),
        ("include_granted_scopes", "true"),
    ];
    if let Some(h) = ask.hint.as_deref().filter(|h| !h.is_empty()) {
        q.push(("login_hint", h));
    }
    format!("{}?{}", c.auth_uri, form(&q))
}

/// [`sign_in_until`] with a hint or the account chooser ([`Ask`]).
///
/// # Errors
///
/// As `sign_in_until`.
pub fn sign_in_asking(
    t: &dyn Transport,
    c: &Client,
    scopes: &str,
    ask: &Ask,
    open: &dyn Fn(&str),
    now: impl Fn() -> i64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Tokens, NetError> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| NetError::Net(e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| NetError::Net(e.to_string()))?
        .port();
    let redirect = format!("http://127.0.0.1:{port}");
    let ver = verifier();
    let challenge = base64url(&sha256(ver.as_bytes()));
    let state = verifier();
    let url = auth_url(c, &redirect, scopes, &challenge, &state, ask);
    open(&url);
    // Polled, so a browser that never comes back ends at the deadline.
    listener
        .set_nonblocking(true)
        .map_err(|e| NetError::Net(e.to_string()))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    let code = loop {
        if std::time::Instant::now() > deadline {
            return Err(NetError::Auth("timed out waiting for the browser".into()));
        }
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(NetError::Auth("cancelled".into()));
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
        let q = path.split_once('?').map_or("", |x| x.1);
        let get = |k: &str| {
            q.split('&')
                .find_map(|p| p.strip_prefix(&format!("{k}=")))
                .map(unpct)
        };
        let ok = get("state").as_deref() == Some(state.as_str()) && get("code").is_some();
        let accept = req
            .lines()
            .find_map(|l| {
                l.split_once(':')
                    .filter(|(k, _)| k.eq_ignore_ascii_case("accept-language"))
                    .map(|(_, v)| v.trim().to_string())
            })
            .unwrap_or_default();
        let page = crate::page::html(&ask.app, ok, crate::page::Style::now(&accept));
        let _ = s.write_all(crate::page::response(&page).as_bytes());
        if let Some(err) = get("error").filter(|_| get("state").as_deref() == Some(state.as_str()))
        {
            return Err(NetError::Auth(err));
        }
        if ok {
            break get("code").unwrap_or_default();
        }
    };
    let body = form(&[
        ("code", &code),
        ("client_id", &c.id),
        ("client_secret", &c.secret),
        ("redirect_uri", &redirect),
        ("grant_type", "authorization_code"),
        ("code_verifier", &ver),
    ]);
    let send = || {
        t.send(
            "POST",
            &c.token_uri,
            &[(
                "Content-Type".into(),
                "application/x-www-form-urlencoded".into(),
            )],
            Some(&body),
        )
    };
    let wait = || std::thread::sleep(std::time::Duration::from_secs(1));
    let r = send_until_back(send, wait, cfg!(target_os = "android"), deadline, cancel)?;
    let v: Value = serde_json::from_str(&r.body).map_err(|e| NetError::Parse(e.to_string()))?;
    tokens_from(&v, now(), "")
}

/// Sends the code for tokens. On Android an app in the background has no
/// network (the system's `APP_BACKGROUND` firewall) and the code comes while
/// the browser is in front: `retry` sends again until the person is back in
/// the app, the deadline passes or the sign-in is cancelled.
fn send_until_back(
    send: impl Fn() -> Result<Resp, NetError>,
    wait: impl Fn(),
    retry: bool,
    deadline: std::time::Instant,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<Resp, NetError> {
    loop {
        match send() {
            Err(NetError::Net(_))
                if retry
                    && std::time::Instant::now() < deadline
                    && !cancel.load(std::sync::atomic::Ordering::Relaxed) =>
            {
                wait();
            }
            r => return r,
        }
    }
}

fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 3 <= b.len()
            && let Some(Ok(x)) = s.get(i + 1..i + 3).map(|h| u8::from_str_radix(h, 16))
        {
            out.push(x);
            i += 3;
            continue;
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A fresh access token from the refresh token.
///
/// # Errors
///
/// `Auth` when Google refuses the refresh token, `NetError` on a failed request.
pub fn refresh(t: &dyn Transport, c: &Client, refresh: &str, now: i64) -> Result<Tokens, NetError> {
    let body = form(&[
        ("client_id", &c.id),
        ("client_secret", &c.secret),
        ("refresh_token", refresh),
        ("grant_type", "refresh_token"),
    ]);
    let r = t.send(
        "POST",
        &c.token_uri,
        &[(
            "Content-Type".into(),
            "application/x-www-form-urlencoded".into(),
        )],
        Some(&body),
    )?;
    if r.status == 400 || r.status == 401 {
        return Err(NetError::Auth(
            "Google sign-in expired; sign in again".into(),
        ));
    }
    // Google busy or down: try later, the sign-in is fine.
    if !r.ok() {
        return Err(NetError::Status(
            r.status,
            r.body.chars().take(200).collect(),
        ));
    }
    let v: Value = serde_json::from_str(&r.body).map_err(|e| NetError::Parse(e.to_string()))?;
    tokens_from(&v, now, refresh)
}

/// Where a Google client gets its access tokens. Desktop apps keep a
/// refresh token ([`RefreshToken`]); a phone can hand in tokens from its
/// own sign-in (MOBILE-DESIGN), so API clients never own the refresh token.
pub trait TokenSource {
    /// An `Authorization` header value valid now.
    ///
    /// # Errors
    ///
    /// `NetError` when no token can be had.
    fn bearer(&mut self, t: &dyn Transport, now: i64) -> Result<String, NetError>;
}

/// A refresh token and the client it belongs to; refreshes when needed.
pub struct RefreshToken {
    pub client: Client,
    pub tokens: Tokens,
}

impl TokenSource for RefreshToken {
    fn bearer(&mut self, t: &dyn Transport, now: i64) -> Result<String, NetError> {
        if self.tokens.access.is_empty() || now >= self.tokens.expires {
            self.tokens = refresh(t, &self.client, &self.tokens.refresh, now)?;
        }
        Ok(format!("Bearer {}", self.tokens.access))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn granted_scopes_come_from_the_answer() {
        let v: Value = serde_json::from_str(r#"{"access_token":"a","refresh_token":"r","expires_in":3599,"scope":"https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/tasks"}"#).unwrap();
        let t = tokens_from(&v, 0, "").unwrap();
        assert_eq!(t.scope.len(), 2);
        assert!(
            format!("{t:?}").find("\"a\"").is_none(),
            "no token in Debug"
        );
    }

    #[test]
    fn id_token_gives_the_email() {
        // {"sub":"1","email":"A@X.com"} with the header and signature stubbed.
        let body = crate::http::base64url(br#"{"sub":"1","email":"A@X.com"}"#);
        assert_eq!(id_token_email(&format!("h.{body}.s")), "a@x.com");
        assert_eq!(id_token_email("nonsense"), "");
        assert_eq!(id_token_email("h.***.s"), "");
        let v: Value = serde_json::json!({"access_token": "a", "id_token": format!("h.{body}.s")});
        assert_eq!(tokens_from(&v, 0, "").unwrap().email, "a@x.com");
    }

    #[test]
    fn the_address_asks_as_told() {
        let c = Client {
            id: "cid".into(),
            secret: "s".into(),
            auth_uri: "https://a".into(),
            token_uri: "https://t".into(),
        };
        let plain = auth_url(&c, "http://127.0.0.1:1", "x y", "ch", "st", &Ask::default());
        assert!(
            plain.contains("prompt=consent&")
                && plain.contains("include_granted_scopes=true")
                && !plain.contains("login_hint")
        );
        let again = auth_url(
            &c,
            "r",
            "x",
            "ch",
            "st",
            &Ask {
                hint: Some("a@x.com".into()),
                ..Ask::default()
            },
        );
        assert!(again.contains("login_hint=a%40x.com"), "{again}");
        let add = auth_url(
            &c,
            "r",
            "x",
            "ch",
            "st",
            &Ask {
                choose: true,
                ..Ask::default()
            },
        );
        assert!(
            add.contains("prompt=consent%20select_account")
                || add.contains("prompt=consent+select_account"),
            "{add}"
        );
    }

    struct TokenAnswer;
    impl Transport for TokenAnswer {
        fn send(
            &self,
            _: &str,
            _: &str,
            _: &[(String, String)],
            _: Option<&str>,
        ) -> Result<crate::http::Resp, NetError> {
            Ok(crate::http::Resp {
                status: 200,
                headers: std::collections::BTreeMap::default(),
                body: r#"{"access_token":"a","refresh_token":"r","expires_in":3599}"#.into(),
            })
        }
    }

    #[test]
    fn the_browser_gets_the_glass_page_in_its_language() {
        let c = Client {
            id: "cid".into(),
            secret: "s".into(),
            auth_uri: "https://a".into(),
            token_uri: "https://t".into(),
        };
        let got = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let g = got.clone();
        // The "browser": comes back to the loopback with the code, asking for Korean.
        let open = move |url: &str| {
            let q = url.split_once('?').unwrap().1;
            let get = |k: &str| {
                q.split('&')
                    .find_map(|p| p.strip_prefix(&format!("{k}=")))
                    .map(unpct)
                    .unwrap()
            };
            let (redirect, state) = (get("redirect_uri"), get("state"));
            let g = g.clone();
            std::thread::spawn(move || {
                let mut s =
                    std::net::TcpStream::connect(redirect.trim_start_matches("http://")).unwrap();
                s.write_all(format!("GET /?state={state}&code=c HTTP/1.1\r\nHost: x\r\nAccept-Language: ko-KR,ko;q=0.9\r\n\r\n").as_bytes()).unwrap();
                let mut out = String::new();
                s.read_to_string(&mut out).unwrap();
                *g.lock().unwrap() = out;
            });
        };
        let t = sign_in_asking(
            &TokenAnswer,
            &c,
            "x",
            &Ask {
                app: "Glasslet".into(),
                ..Ask::default()
            },
            &open,
            || 0,
            &std::sync::atomic::AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(t.refresh, "r");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while got.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let r = got.lock().unwrap().clone();
        let (head, body) = r.split_once("\r\n\r\n").unwrap();
        assert!(
            head.contains("Content-Type: text/html; charset=utf-8")
                && head.contains("default-src 'none'"),
            "{head}"
        );
        assert!(
            head.contains(&format!("Content-Length: {}\r\n", body.len())),
            "{head}"
        );
        assert!(body.contains("lang=\"ko\"") && body.contains("로그인했습니다"));
    }

    #[test]
    fn token_request_waits_for_the_network_on_android() {
        use std::cell::Cell;
        use std::sync::atomic::AtomicBool;
        let far = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let never = AtomicBool::new(false);
        let tries = Cell::new(0);
        let send = || {
            tries.set(tries.get() + 1);
            if tries.get() < 3 {
                Err(NetError::Net("Permission denied (os error 13)".into()))
            } else {
                Ok(Resp {
                    status: 200,
                    ..Default::default()
                })
            }
        };
        assert!(send_until_back(send, || (), true, far, &never).is_ok());
        assert_eq!(tries.get(), 3);
        // The desktop fails at once; a server's answer is never sent again.
        tries.set(0);
        assert!(send_until_back(send, || (), false, far, &never).is_err());
        assert_eq!(tries.get(), 1);
        let auth = || -> Result<Resp, NetError> {
            tries.set(tries.get() + 1);
            Err(NetError::Auth("invalid_grant".into()))
        };
        tries.set(0);
        assert!(send_until_back(auth, || (), true, far, &never).is_err());
        assert_eq!(tries.get(), 1);
        // A cancel or the deadline ends the wait.
        let off = || -> Result<Resp, NetError> { Err(NetError::Net("down".into())) };
        let cancelled = AtomicBool::new(true);
        assert!(send_until_back(off, || (), true, far, &cancelled).is_err());
        let past = std::time::Instant::now();
        assert!(send_until_back(off, || (), true, past, &never).is_err());
    }
}
