//! The Google Tasks REST API, as much as the mirror needs, behind a trait
//! so tests use [`super::fake::FakeTasks`] (TODO-SYNC-DESIGN §12).
//!
//! Checked on developers.google.com/workspace/tasks/reference/rest/v1
//! (2026-12-03): base `https://tasks.googleapis.com/tasks/v1`; tasks.list
//! `GET lists/{tasklist}/tasks` (maxResults default 20, max 100;
//! showCompleted default true, showDeleted/showHidden/showAssigned default
//! false); get/patch/delete `lists/{tasklist}/tasks/{task}`; insert `POST
//! lists/{tasklist}/tasks`; move `POST …/tasks/{task}/move?destinationTasklist=`;
//! tasklists `users/@me/lists` (maxResults default and max 1000).
//!
//! Subtasks and order (checked 2026-12-06 on the same reference): `parent`
//! and `position` are output only (a patch cannot change them); insert and
//! move take `parent` and `previous` query parameters, and leaving out
//! `previous` puts the task first among its siblings (leaving out `parent`:
//! the top level). `position` strings compare lexicographically among
//! siblings. Repeating and assigned tasks can neither have nor be subtasks;
//! a completed-and-hidden task cannot be nested nor be a `previous`.

use glasslet_google::http::{NetError, Transport};
use glasslet_google::oauth::TokenSource;
use serde_json::{Map, Value, json};
use std::fmt::Write as _;

pub const BASE: &str = "https://tasks.googleapis.com/tasks/v1";
/// The scope the mirror needs (added to the Suite's sign-in).
pub const SCOPE: &str = glasslet_drive::account::SCOPE_TASKS;
/// Longest title and notes Google keeps (characters).
pub const TITLE_MAX: usize = 1024;
pub const NOTES_MAX: usize = 8192;

/// Where a Google task comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    /// Made in Google Tasks.
    #[default]
    Own,
    /// Assigned from Docs or Chat: never mirrored (deleting it deletes the
    /// original).
    Assigned,
}

/// A Google task, as far as the mirror reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GTask {
    pub id: String,
    pub etag: String,
    pub title: String,
    pub notes: String,
    /// `YYYY-MM-DD` (Google keeps only the date).
    pub due: Option<String>,
    pub completed: bool,
    pub deleted: bool,
    pub hidden: bool,
    /// Server time, RFC 3339.
    pub updated: String,
    /// Where the task comes from: assigned ones are never mirrored.
    pub origin: Origin,
    /// The parent item's id (one level only).
    pub parent: Option<String>,
    /// Order among its siblings (compared as strings).
    pub position: String,
}

/// Where an insert or a move puts a task: under `parent` (`None`: top
/// level), right after `previous` (`None`: first among its siblings).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    pub parent: Option<String>,
    pub previous: Option<String>,
}

impl Spot {
    /// `parent=…&previous=…` (empty when both are `None`), without `?` or `&` in front.
    #[must_use]
    pub fn query(&self) -> String {
        let mut q = Vec::new();
        if let Some(p) = &self.parent {
            q.push(format!("parent={}", enc(p)));
        }
        if let Some(p) = &self.previous {
            q.push(format!("previous={}", enc(p)));
        }
        q.join("&")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GList {
    pub id: String,
    pub title: String,
}

/// One page of `tasks.list`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub items: Vec<GTask>,
    pub next: Option<String>,
}

/// What a write sends; `None` leaves a field alone (a patch sends only these).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fields {
    pub title: Option<String>,
    pub notes: Option<String>,
    /// `Some(None)` clears the due.
    pub due: Option<Option<String>>,
    pub completed: Option<bool>,
}

impl Fields {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self == &Fields::default()
    }

    #[must_use]
    pub fn json(&self) -> Value {
        let mut o = Map::new();
        if let Some(t) = &self.title {
            o.insert("title".into(), json!(t));
        }
        if let Some(n) = &self.notes {
            o.insert("notes".into(), json!(n));
        }
        match &self.due {
            Some(Some(d)) => {
                o.insert("due".into(), json!(format!("{d}T00:00:00.000Z")));
            }
            Some(None) => {
                o.insert("due".into(), Value::Null);
            }
            None => {}
        }
        match self.completed {
            Some(true) => {
                o.insert("status".into(), json!("completed"));
            }
            Some(false) => {
                // Both, so the completion date goes too (TODO-SYNC §12.1).
                o.insert("status".into(), json!("needsAction"));
                o.insert("completed".into(), Value::Null);
            }
            None => {}
        }
        Value::Object(o)
    }
}

/// Why a call failed.
#[derive(Clone, Debug, PartialEq)]
pub enum TErr {
    /// 401, or the sign-in could not be refreshed: sign in again.
    Auth(String),
    /// 403 that is not a rate limit (scope not granted, API not enabled).
    Denied(String),
    /// 404/410.
    NotFound,
    /// 429, or 403 with a rate-limit reason.
    Limit(String),
    /// 5xx.
    Server(u16, String),
    /// Any other 4xx (this item only).
    Bad(u16, String),
    /// No connection, timeout, or an answer that could not be read.
    Net(String),
}

impl std::fmt::Display for TErr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TErr::Auth(e) => write!(f, "Google sign-in no longer works: {e}"),
            TErr::Denied(e) => write!(f, "Google Tasks refused: {e}"),
            TErr::NotFound => write!(f, "not found in Google Tasks"),
            TErr::Limit(e) => write!(f, "Google Tasks rate limit: {e}"),
            TErr::Server(s, e) | TErr::Bad(s, e) => write!(f, "Google Tasks answered {s}: {e}"),
            TErr::Net(e) => write!(f, "network: {e}"),
        }
    }
}

/// The calls the mirror makes. Lists are read whole (every page).
pub trait TasksApi {
    /// All the account's lists.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn tasklists(&mut self) -> Result<Vec<GList>, TErr>;
    /// Makes a list.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn insert_tasklist(&mut self, title: &str) -> Result<GList, TErr>;
    /// Deletes a list with its tasks.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn delete_tasklist(&mut self, list: &str) -> Result<(), TErr>;
    /// One page: completed, hidden and deleted tasks included, assigned ones not.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn list(
        &mut self,
        list: &str,
        updated_min: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, TErr>;
    /// One task.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn get(&mut self, list: &str, id: &str) -> Result<GTask, TErr>;
    /// Makes a task at a place.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn insert(&mut self, list: &str, f: &Fields, at: &Spot) -> Result<GTask, TErr>;
    /// Changes the given fields of a task.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn patch(&mut self, list: &str, id: &str, f: &Fields) -> Result<GTask, TErr>;
    /// Deletes a task.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn delete(&mut self, list: &str, id: &str) -> Result<(), TErr>;
    /// To another list: there at the top level, first.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn move_to(&mut self, list: &str, id: &str, dest: &str) -> Result<GTask, TErr>;
    /// Within its list: under a parent and after a sibling.
    ///
    /// # Errors
    ///
    /// Returns a `TErr` when Google refuses the call or the network fails.
    fn place(&mut self, list: &str, id: &str, at: &Spot) -> Result<GTask, TErr>;
}

/// Reads a task resource.
pub fn task_of(v: &Value) -> Option<GTask> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let id = s("id");
    if id.is_empty() {
        return None;
    }
    let due = v
        .get("due")
        .and_then(Value::as_str)
        .and_then(|d| d.get(..10))
        .map(str::to_string);
    Some(GTask {
        id,
        etag: s("etag"),
        title: s("title"),
        notes: s("notes"),
        due,
        completed: s("status") == "completed",
        deleted: v.get("deleted").and_then(Value::as_bool).unwrap_or(false),
        hidden: v.get("hidden").and_then(Value::as_bool).unwrap_or(false),
        updated: s("updated"),
        origin: if v.get("assignmentInfo").is_some_and(|a| !a.is_null()) {
            Origin::Assigned
        } else {
            Origin::Own
        },
        parent: v
            .get("parent")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .map(str::to_string),
        position: s("position"),
    })
}

/// Percent-encodes a path segment or query value.
#[must_use]
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

/// The real API over a transport and the Suite's token.
pub struct Google<'t> {
    t: &'t dyn Transport,
    auth: Box<dyn TokenSource + 't>,
    base: String,
}

impl<'t> Google<'t> {
    pub fn new(t: &'t dyn Transport, auth: Box<dyn TokenSource + 't>) -> Self {
        Google {
            t,
            auth,
            base: BASE.into(),
        }
    }

    fn call(&mut self, method: &str, url: &str, body: Option<&Value>) -> Result<Value, TErr> {
        let bearer = self
            .auth
            .bearer(self.t, glasslet_shell::time::now_ms())
            .map_err(|e| match e {
                NetError::Auth(m) => TErr::Auth(m),
                NetError::Status(s, m) if s >= 500 => TErr::Server(s, m),
                e => TErr::Net(e.to_string()),
            })?;
        let mut h = vec![("Authorization".to_string(), bearer)];
        let text = body.map(Value::to_string);
        if text.is_some() {
            h.push((
                "Content-Type".into(),
                "application/json; charset=UTF-8".into(),
            ));
        }
        let r = self
            .t
            .send(method, url, &h, text.as_deref())
            .map_err(|e| TErr::Net(e.to_string()))?;
        if r.ok() {
            if r.body.trim().is_empty() {
                return Ok(Value::Null);
            }
            return serde_json::from_str(&r.body)
                .map_err(|e| TErr::Net(format!("could not read the answer: {e}")));
        }
        Err(status_err(r.status, &r.body))
    }

    fn task(&mut self, method: &str, url: &str, body: Option<&Value>) -> Result<GTask, TErr> {
        let v = self.call(method, url, body)?;
        task_of(&v).ok_or_else(|| TErr::Net("no task in the answer".into()))
    }

    fn url(&self, list: &str, id: Option<&str>) -> String {
        match id {
            Some(id) => format!("{}/lists/{}/tasks/{}", self.base, enc(list), enc(id)),
            None => format!("{}/lists/{}/tasks", self.base, enc(list)),
        }
    }
}

/// An HTTP status (not 2xx) as a [`TErr`].
#[must_use]
pub fn status_err(status: u16, body: &str) -> TErr {
    let v = serde_json::from_str::<Value>(body).ok();
    let message = v
        .as_ref()
        .and_then(|v| {
            v.pointer("/error/message")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.chars().take(200).collect());
    let reason = v
        .as_ref()
        .and_then(|v| v.pointer("/error/errors/0/reason").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let rate = matches!(
        reason.as_str(),
        "rateLimitExceeded" | "userRateLimitExceeded" | "quotaExceeded" | "dailyLimitExceeded"
    ) || v
        .as_ref()
        .and_then(|v| v.pointer("/error/status").and_then(Value::as_str))
        == Some("RESOURCE_EXHAUSTED");
    let refused = matches!(
        reason.as_str(),
        "insufficientPermissions" | "accessNotConfigured" | "authError" | "forbidden"
    ) || v
        .as_ref()
        .and_then(|v| v.pointer("/error/status").and_then(Value::as_str))
        == Some("PERMISSION_DENIED");
    let m = if reason.is_empty() {
        message
    } else {
        format!("{message} ({reason})")
    };
    match status {
        401 => TErr::Auth(m),
        // Only a refused permission turns the mirror off; any other 403
        // (a quota whose shape is not known) waits and goes on.
        403 if !rate && refused => TErr::Denied(m),
        429 | 403 => TErr::Limit(m),
        404 | 410 => TErr::NotFound,
        s if s >= 500 => TErr::Server(s, m),
        s => TErr::Bad(s, m),
    }
}

impl TasksApi for Google<'_> {
    fn tasklists(&mut self) -> Result<Vec<GList>, TErr> {
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut url = format!("{}/users/@me/lists?maxResults=1000", self.base);
            if let Some(p) = &page {
                let _ = write!(url, "&pageToken={}", enc(p));
            }
            let v = self.call("GET", &url, None)?;
            for i in v
                .get("items")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(id) = i.get("id").and_then(Value::as_str) {
                    out.push(GList {
                        id: id.into(),
                        title: i.get("title").and_then(Value::as_str).unwrap_or("").into(),
                    });
                }
            }
            page = v
                .get("nextPageToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if page.is_none() {
                return Ok(out);
            }
        }
    }

    fn insert_tasklist(&mut self, title: &str) -> Result<GList, TErr> {
        let url = format!("{}/users/@me/lists", self.base);
        let v = self.call("POST", &url, Some(&json!({ "title": title })))?;
        let id = v
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| TErr::Net("no list id in the answer".into()))?;
        Ok(GList {
            id: id.into(),
            title: v
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(title)
                .into(),
        })
    }

    fn delete_tasklist(&mut self, list: &str) -> Result<(), TErr> {
        let url = format!("{}/users/@me/lists/{}", self.base, enc(list));
        self.call("DELETE", &url, None).map(|_| ())
    }

    fn list(
        &mut self,
        list: &str,
        updated_min: Option<&str>,
        page: Option<&str>,
    ) -> Result<Page, TErr> {
        let mut url = format!(
            "{}?maxResults=100&showCompleted=true&showHidden=true&showDeleted=true",
            self.url(list, None)
        );
        if let Some(m) = updated_min {
            let _ = write!(url, "&updatedMin={}", enc(m));
        }
        if let Some(p) = page {
            let _ = write!(url, "&pageToken={}", enc(p));
        }
        let v = self.call("GET", &url, None)?;
        let items = v
            .get("items")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(task_of)
            .collect();
        Ok(Page {
            items,
            next: v
                .get("nextPageToken")
                .and_then(Value::as_str)
                .map(str::to_string),
        })
    }

    fn get(&mut self, list: &str, id: &str) -> Result<GTask, TErr> {
        let url = self.url(list, Some(id));
        self.task("GET", &url, None)
    }

    fn insert(&mut self, list: &str, f: &Fields, at: &Spot) -> Result<GTask, TErr> {
        let q = at.query();
        let url = if q.is_empty() {
            self.url(list, None)
        } else {
            format!("{}?{q}", self.url(list, None))
        };
        self.task("POST", &url, Some(&f.json()))
    }

    fn patch(&mut self, list: &str, id: &str, f: &Fields) -> Result<GTask, TErr> {
        let url = self.url(list, Some(id));
        self.task("PATCH", &url, Some(&f.json()))
    }

    fn delete(&mut self, list: &str, id: &str) -> Result<(), TErr> {
        let url = self.url(list, Some(id));
        match self.call("DELETE", &url, None) {
            Ok(_) | Err(TErr::NotFound) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn move_to(&mut self, list: &str, id: &str, dest: &str) -> Result<GTask, TErr> {
        let url = format!(
            "{}/move?destinationTasklist={}",
            self.url(list, Some(id)),
            enc(dest)
        );
        self.task("POST", &url, None)
    }

    fn place(&mut self, list: &str, id: &str, at: &Spot) -> Result<GTask, TErr> {
        let q = at.query();
        let url = if q.is_empty() {
            format!("{}/move", self.url(list, Some(id)))
        } else {
            format!("{}/move?{q}", self.url(list, Some(id)))
        };
        self.task("POST", &url, None)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use glasslet_google::http::Resp;

    use super::*;

    struct T(
        RefCell<Vec<(String, String, Option<String>)>>,
        RefCell<Vec<Resp>>,
    );
    impl Transport for T {
        fn send(
            &self,
            method: &str,
            url: &str,
            _h: &[(String, String)],
            body: Option<&str>,
        ) -> Result<Resp, NetError> {
            self.0
                .borrow_mut()
                .push((method.into(), url.into(), body.map(str::to_string)));
            Ok(self.1.borrow_mut().remove(0))
        }
    }
    struct Tok;
    impl TokenSource for Tok {
        fn bearer(&mut self, _t: &dyn Transport, _now: i64) -> Result<String, NetError> {
            Ok("Bearer x".into())
        }
    }
    fn resp(status: u16, body: &str) -> Resp {
        Resp {
            status,
            body: body.into(),
            ..Resp::default()
        }
    }

    #[test]
    fn list_asks_for_everything_a_page_of_100_and_reads_the_fields() {
        let transport = T(
            RefCell::new(vec![]),
            RefCell::new(vec![resp(
                200,
                r#"{"items":[{"id":"a","etag":"e","title":"t","notes":"n","status":"completed","due":"2026-12-24T00:00:00.000Z","hidden":true,"updated":"2026-12-03T00:00:00.000Z"}],"nextPageToken":"p2"}"#,
            )]),
        );
        let mut google = Google::new(&transport, Box::new(Tok));
        let page = google
            .list("L/1", Some("2026-12-03T00:00:00.000Z"), Some("p+1"))
            .unwrap();
        let (method, url, _) = transport.0.borrow()[0].clone();
        assert_eq!(method, "GET");
        assert!(url.starts_with("https://tasks.googleapis.com/tasks/v1/lists/L%2F1/tasks?maxResults=100&showCompleted=true&showHidden=true&showDeleted=true"), "{url}");
        assert!(
            url.contains("updatedMin=2026-12-03T00%3A00%3A00.000Z")
                && url.contains("pageToken=p%2B1")
                && !url.contains("showAssigned"),
            "{url}"
        );
        assert_eq!(page.next.as_deref(), Some("p2"));
        let item = &page.items[0];
        assert_eq!(
            (
                item.due.as_deref(),
                item.completed,
                item.hidden,
                item.notes.as_str()
            ),
            (Some("2026-12-24"), true, true, "n")
        );
    }

    #[test]
    fn uncompleting_sends_needs_action_and_a_null_completed_and_only_given_fields() {
        let f = Fields {
            completed: Some(false),
            due: Some(None),
            ..Fields::default()
        };
        assert_eq!(
            f.json(),
            json!({"status": "needsAction", "completed": null, "due": null})
        );
        let f = Fields {
            title: Some("x".into()),
            due: Some(Some("2026-12-24".into())),
            completed: Some(true),
            ..Fields::default()
        };
        assert_eq!(
            f.json(),
            json!({"title": "x", "due": "2026-12-24T00:00:00.000Z", "status": "completed"})
        );
    }

    #[test]
    fn statuses_map_to_what_the_mirror_does() {
        let rate = r#"{"error":{"message":"m","errors":[{"reason":"userRateLimitExceeded"}]}}"#;
        let scope = r#"{"error":{"message":"m","errors":[{"reason":"insufficientPermissions"}]}}"#;
        assert!(matches!(status_err(401, ""), TErr::Auth(_)));
        assert!(matches!(status_err(403, rate), TErr::Limit(_)));
        assert!(matches!(status_err(403, scope), TErr::Denied(_)));
        assert!(matches!(
            status_err(
                403,
                r#"{"error":{"status":"PERMISSION_DENIED","message":"m"}}"#
            ),
            TErr::Denied(_)
        ));
        assert!(
            matches!(
                status_err(403, r#"{"error":{"message":"something else"}}"#),
                TErr::Limit(_)
            ),
            "unknown 403: wait, not off"
        );
        assert!(matches!(status_err(429, ""), TErr::Limit(_)));
        assert!(matches!(status_err(503, ""), TErr::Server(503, _)));
        assert_eq!(status_err(404, ""), TErr::NotFound);
        assert!(matches!(status_err(400, ""), TErr::Bad(400, _)));
    }

    #[test]
    fn delete_of_a_gone_item_is_fine_and_move_names_the_destination() {
        let t = T(
            RefCell::new(vec![]),
            RefCell::new(vec![resp(404, ""), resp(200, r#"{"id":"a"}"#)]),
        );
        let mut g = Google::new(&t, Box::new(Tok));
        g.delete("L", "a").unwrap();
        g.move_to("L", "a", "M").unwrap();
        let log = t.0.borrow();
        assert_eq!(log[0].0, "DELETE");
        assert_eq!(
            log[1].1,
            "https://tasks.googleapis.com/tasks/v1/lists/L/tasks/a/move?destinationTasklist=M"
        );
    }

    #[test]
    fn insert_and_place_send_parent_and_previous_and_parent_position_are_read() {
        let t = T(
            RefCell::new(vec![]),
            RefCell::new(vec![
                resp(
                    200,
                    r#"{"id":"c","parent":"p","position":"00000000000000000001"}"#,
                ),
                resp(200, r#"{"id":"c"}"#),
                resp(200, r#"{"id":"c"}"#),
            ]),
        );
        let mut g = Google::new(&t, Box::new(Tok));
        let c = g
            .insert(
                "L",
                &Fields::default(),
                &Spot {
                    parent: Some("p".into()),
                    previous: Some("b".into()),
                },
            )
            .unwrap();
        assert_eq!(
            (c.parent.as_deref(), c.position.as_str()),
            (Some("p"), "00000000000000000001")
        );
        g.place("L", "c", &Spot::default()).unwrap();
        g.place(
            "L",
            "c",
            &Spot {
                parent: None,
                previous: Some("a".into()),
            },
        )
        .unwrap();
        let log = t.0.borrow();
        assert_eq!(
            log[0].1,
            "https://tasks.googleapis.com/tasks/v1/lists/L/tasks?parent=p&previous=b"
        );
        assert_eq!(
            log[1].1,
            "https://tasks.googleapis.com/tasks/v1/lists/L/tasks/c/move"
        );
        assert_eq!(
            log[2].1,
            "https://tasks.googleapis.com/tasks/v1/lists/L/tasks/c/move?previous=a"
        );
    }
}
