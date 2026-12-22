//! Google Drive API v3, the app data folder only (`drive.appdata`): a
//! hidden folder per app that the user's Drive does not show. Its files
//! cannot be trashed (Google), so callers keep their own tombstones.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::http::{NetError, Transport, pct};
use crate::oauth::{Client, RefreshToken, TokenSource, Tokens};

/// The one scope Memo asks for.
pub const SCOPE_APPDATA: &str = "https://www.googleapis.com/auth/drive.appdata";
const FIELDS: &str = "id,name,md5Checksum,modifiedTime,size,appProperties";

/// A file in the app data folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub id: String,
    pub name: String,
    /// Lower-case hex MD5 of the content (Drive's own).
    pub md5: String,
    /// `modifiedTime`, RFC 3339 (shown only, never compared).
    pub modified: String,
    pub size: u64,
    pub props: BTreeMap<String, String>,
}

impl File {
    fn from(v: &Value) -> Option<File> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let id = s("id");
        if id.is_empty() {
            return None;
        }
        let props = v
            .get("appProperties")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| v.as_str().map(|x| (k.clone(), x.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        Some(File {
            id,
            name: s("name"),
            md5: s("md5Checksum"),
            modified: s("modifiedTime"),
            size: s("size").parse().unwrap_or(0),
            props,
        })
    }
}

/// Drive with a signed-in user. `api` and `upload` are Google's own
/// addresses (a test points them at a fake).
pub struct Drive<'t> {
    pub t: &'t dyn Transport,
    pub auth: Box<dyn TokenSource + 't>,
    pub now: i64,
    pub api: String,
}

/// What a call can end in: the network's errors, or "not there".
#[must_use]
pub fn not_found(e: &NetError) -> bool {
    matches!(e, NetError::Status(404, _))
}

impl<'t> Drive<'t> {
    /// With a refresh token (desktop).
    pub fn new(t: &'t dyn Transport, client: Client, refresh_token: &str, now: i64) -> Self {
        Self::with_tokens(
            t,
            client,
            Tokens {
                refresh: refresh_token.to_string(),
                ..Tokens::default()
            },
            now,
        )
    }

    /// With tokens just got from a sign-in.
    pub fn with_tokens(t: &'t dyn Transport, client: Client, tokens: Tokens, now: i64) -> Self {
        Self::with_source(t, Box::new(RefreshToken { client, tokens }), now)
    }

    /// With any token source (a phone's own sign-in).
    pub fn with_source(t: &'t dyn Transport, auth: Box<dyn TokenSource + 't>, now: i64) -> Self {
        Drive {
            t,
            auth,
            now,
            api: "https://www.googleapis.com".into(),
        }
    }

    fn bearer(&mut self) -> Result<String, NetError> {
        // The clock now, not when the run began (a long run outlives a token).
        let now = self.now.max(glasslet_shell::time::now_ms());
        self.auth.bearer(self.t, now)
    }

    /// One call; any status but 2xx is an error (401/403 auth, else Status).
    fn call(
        &mut self,
        method: &str,
        url: &str,
        ctype: Option<&str>,
        body: Option<&str>,
    ) -> Result<String, NetError> {
        let mut h = vec![("Authorization".to_string(), self.bearer()?)];
        if let Some(c) = ctype {
            h.push(("Content-Type".into(), c.into()));
        }
        let r = self.t.send(method, url, &h, body)?;
        if r.ok() {
            return Ok(r.body);
        }
        let v = serde_json::from_str::<Value>(&r.body).ok();
        let message = v
            .as_ref()
            .and_then(|v| {
                v.pointer("/error/message")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| r.body.chars().take(200).collect());
        let reason = v
            .as_ref()
            .and_then(|v| v.pointer("/error/errors/0/reason").and_then(Value::as_str))
            .unwrap_or("");
        // 403 is also Drive's rate limits, quotas and "API not enabled": only
        // a refused permission is a sign-in problem (that pauses the sync).
        let auth = r.status == 401
            || (r.status == 403
                && matches!(
                    reason,
                    "insufficientPermissions" | "authError" | "appNotAuthorizedToFile"
                ));
        Err(if auth {
            NetError::Auth(message)
        } else {
            NetError::Status(
                r.status,
                if reason.is_empty() {
                    message
                } else {
                    format!("{message} ({reason})")
                },
            )
        })
    }

    fn json(&mut self, method: &str, url: &str, body: Option<&Value>) -> Result<Value, NetError> {
        let text = body.map(Value::to_string);
        let r = self.call(
            method,
            url,
            body.map(|_| "application/json; charset=UTF-8"),
            text.as_deref(),
        )?;
        if r.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&r).map_err(|e| NetError::Parse(e.to_string()))
    }

    /// Every file in the app data folder, all pages. Fails as a whole: a
    /// partial list is never returned (a sync must not take "missing" for
    /// "deleted").
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request, or `Parse` for an incomplete list.
    pub fn list(&mut self) -> Result<Vec<File>, NetError> {
        let mut out = Vec::new();
        let mut page = String::new();
        loop {
            let mut url = format!(
                "{}/drive/v3/files?spaces=appDataFolder&pageSize=1000&fields=nextPageToken,incompleteSearch,files({FIELDS})",
                self.api
            );
            if !page.is_empty() {
                url.push_str("&pageToken=");
                url.push_str(&pct(&page));
            }
            let v = self.json("GET", &url, None)?;
            if v.get("incompleteSearch").and_then(Value::as_bool) == Some(true) {
                return Err(NetError::Parse("Drive gave an incomplete list".into()));
            }
            let files = v
                .get("files")
                .and_then(Value::as_array)
                .ok_or_else(|| NetError::Parse("no file list".into()))?;
            out.extend(files.iter().filter_map(File::from));
            match v.get("nextPageToken").and_then(Value::as_str) {
                Some(t) if !t.is_empty() => page = t.to_string(),
                _ => return Ok(out),
            }
        }
    }

    /// One file's metadata now.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request, or `Parse` when the answer holds no file.
    pub fn get(&mut self, id: &str) -> Result<File, NetError> {
        let v = self.json(
            "GET",
            &format!("{}/drive/v3/files/{}?fields={FIELDS}", self.api, pct(id)),
            None,
        )?;
        File::from(&v).ok_or_else(|| NetError::Parse("no file".into()))
    }

    /// A file's content (text: Glasslet keeps only UTF-8 there).
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request.
    pub fn download(&mut self, id: &str) -> Result<String, NetError> {
        self.call(
            "GET",
            &format!("{}/drive/v3/files/{}?alt=media", self.api, pct(id)),
            None,
            None,
        )
    }

    fn multipart(meta: &Value, content: &str) -> (String, String) {
        // A boundary that is not in the content.
        let mut n = 0u32;
        let boundary = loop {
            let b = format!("glasslet-part-{n:08x}");
            if !content.contains(&b) {
                break b;
            }
            n += 1;
        };
        let body = format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: text/plain; charset=UTF-8\r\n\r\n{content}\r\n--{boundary}--\r\n"
        );
        (format!("multipart/related; boundary={boundary}"), body)
    }

    /// A new file in the app data folder.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request.
    pub fn create(
        &mut self,
        name: &str,
        props: &BTreeMap<String, String>,
        content: &str,
    ) -> Result<File, NetError> {
        let meta = json!({ "name": name, "parents": ["appDataFolder"], "mimeType": "text/markdown", "appProperties": props });
        let (ct, body) = Self::multipart(&meta, content);
        let url = format!(
            "{}/upload/drive/v3/files?uploadType=multipart&fields={FIELDS}",
            self.api
        );
        let r = self.call("POST", &url, Some(&ct), Some(&body))?;
        let v: Value = serde_json::from_str(&r).map_err(|e| NetError::Parse(e.to_string()))?;
        File::from(&v).ok_or_else(|| NetError::Parse("no file".into()))
    }

    /// Change a file: its name, its properties (`None` value removes one),
    /// and its content when given.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request.
    pub fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        props: &BTreeMap<String, Option<String>>,
        content: Option<&str>,
    ) -> Result<File, NetError> {
        let mut meta = serde_json::Map::new();
        if let Some(n) = name {
            meta.insert("name".into(), json!(n));
        }
        if !props.is_empty() {
            meta.insert(
                "appProperties".into(),
                Value::Object(
                    props
                        .iter()
                        .map(|(k, v)| (k.clone(), v.as_ref().map_or(Value::Null, |s| json!(s))))
                        .collect(),
                ),
            );
        }
        let meta = Value::Object(meta);
        let r = if let Some(c) = content {
            let (ct, body) = Self::multipart(&meta, c);
            let url = format!(
                "{}/upload/drive/v3/files/{}?uploadType=multipart&fields={FIELDS}",
                self.api,
                pct(id)
            );
            self.call("PATCH", &url, Some(&ct), Some(&body))?
        } else {
            let url = format!("{}/drive/v3/files/{}?fields={FIELDS}", self.api, pct(id));
            let body = meta.to_string();
            self.call(
                "PATCH",
                &url,
                Some("application/json; charset=UTF-8"),
                Some(&body),
            )?
        };
        let v: Value = serde_json::from_str(&r).map_err(|e| NetError::Parse(e.to_string()))?;
        File::from(&v).ok_or_else(|| NetError::Parse("no file".into()))
    }

    /// Delete for good (only for tombstones past their time).
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request; an item that is gone already is no error.
    pub fn delete(&mut self, id: &str) -> Result<(), NetError> {
        match self.call(
            "DELETE",
            &format!("{}/drive/v3/files/{}", self.api, pct(id)),
            None,
            None,
        ) {
            Err(e) if not_found(&e) => Ok(()),
            r => r.map(|_| ()),
        }
    }

    /// The signed-in user's email (shown in settings), if Drive tells it.
    ///
    /// # Errors
    ///
    /// `NetError` on a failed request.
    pub fn email(&mut self) -> Result<String, NetError> {
        let v = self.json(
            "GET",
            &format!("{}/drive/v3/about?fields=user(emailAddress)", self.api),
            None,
        )?;
        Ok(v.pointer("/user/emailAddress")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Resp;
    use std::cell::RefCell;

    struct Fake {
        seen: RefCell<Vec<(String, String, String)>>,
    }

    impl Transport for Fake {
        fn send(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: Option<&str>,
        ) -> Result<Resp, NetError> {
            let ct = headers
                .iter()
                .find(|h| h.0 == "Content-Type")
                .map(|h| h.1.clone())
                .unwrap_or_default();
            self.seen.borrow_mut().push((
                method.into(),
                url.into(),
                format!("{ct}\n{}", body.unwrap_or("")),
            ));
            let body = if url.contains("oauth2") {
                r#"{"access_token":"A","expires_in":3600}"#.to_string()
            } else if url.contains("pageToken=p2") {
                r#"{"files":[{"id":"2","name":"b.md","md5Checksum":"x"}]}"#.to_string()
            } else if url.contains("/drive/v3/files?") && !url.contains("upload") {
                r#"{"nextPageToken":"p2","files":[{"id":"1","name":"업무/a.md","md5Checksum":"y","appProperties":{"k":"memo"}}]}"#.to_string()
            } else if url.contains("/x?") {
                return Ok(Resp { status: 403, body: r#"{"error":{"message":"Quota exceeded","errors":[{"reason":"userRateLimitExceeded"}]}}"#.into(), ..Resp::default() });
            } else {
                r#"{"id":"9","name":"n.md","md5Checksum":"z"}"#.to_string()
            };
            Ok(Resp {
                status: 200,
                body,
                ..Resp::default()
            })
        }
    }

    fn client() -> Client {
        Client::parse(r#"{"installed":{"client_id":"c","client_secret":"s"}}"#).unwrap()
    }

    #[test]
    fn lists_every_page_and_sends_multipart() {
        let f = Fake {
            seen: RefCell::new(vec![]),
        };
        let mut d = Drive::new(&f, client(), "R", 0);
        let files = d.list().unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "업무/a.md");
        assert_eq!(files[0].props.get("k").map(String::as_str), Some("memo"));
        let mut props = BTreeMap::new();
        props.insert("k".to_string(), "memo".to_string());
        d.create("n.md", &props, "hello\r\n").unwrap();
        let (m, url, body) = f.seen.borrow().last().cloned().unwrap();
        assert_eq!(m, "POST");
        assert!(url.contains("uploadType=multipart"));
        assert!(body.starts_with("multipart/related; boundary=glasslet-part-"));
        assert!(body.contains("\"parents\":[\"appDataFolder\"]") && body.contains("hello\r\n"));
        let mut gone = BTreeMap::new();
        gone.insert("gone".to_string(), None);
        d.update("9", Some("m.md"), &gone, None).unwrap();
        let (m, _, body) = f.seen.borrow().last().cloned().unwrap();
        assert_eq!(m, "PATCH");
        assert!(body.contains("\"gone\":null"));
        // A rate limit is not a lost sign-in.
        assert!(matches!(d.download("x"), Err(NetError::Status(403, _))));
    }
}
