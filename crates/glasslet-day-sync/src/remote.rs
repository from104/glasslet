//! What a calendar service gives the sync engine: calendars, changes since a
//! token, and writes of one event (as iCalendar text) at a time.

use crate::http::NetError;

#[derive(Debug, Clone, PartialEq)]
pub struct RemoteCal {
    /// The service's id (CalDAV: the collection URL; Google: the calendar id).
    pub id: String,
    pub name: String,
    /// `#rrggbb` when the service has one.
    pub color: Option<String>,
    pub read_only: bool,
}

/// One event (a series with its changed occurrences).
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteItem {
    /// Where it lives (CalDAV: the .ics URL; Google: the event id).
    pub href: String,
    pub etag: String,
    pub uid: String,
    pub ics: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changes {
    pub items: Vec<RemoteItem>,
    /// hrefs gone since the token.
    pub deleted: Vec<String>,
    pub token: Option<String>,
    /// Everything was listed (no token, or it expired): what is not in
    /// `items` is gone.
    pub full: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RemoteError {
    Net(NetError),
    /// The event changed on the server since its etag (412).
    Conflict,
    /// The token is too old; list everything (410 / invalid sync token).
    TokenExpired,
    /// Not found (already gone).
    Gone,
    Other(String),
}

impl RemoteError {
    /// The network could not be reached (DAY-DESIGN §31.3: wait quietly).
    #[must_use]
    pub fn is_offline(&self) -> bool {
        matches!(self, RemoteError::Net(e) if e.is_offline())
    }

    /// The server understood and will not do it to this event: asking again
    /// gives the same answer. Not what Google also sends as 403 for the whole
    /// account (a rate limit, a missing scope), nor a proxy's page.
    #[must_use]
    pub fn is_refusal(&self) -> bool {
        const ACCOUNT: [&str; 6] = [
            "LimitExceeded",
            "quotaExceeded",
            "insufficientPermissions",
            "accessNotConfigured",
            "SERVICE_DISABLED",
            "ACCESS_TOKEN_SCOPE",
        ];
        matches!(self, RemoteError::Net(NetError::Status(400 | 403, body))
            if body.contains("\"error\"") && !ACCOUNT.iter().any(|r| body.contains(r)))
    }
}

impl From<NetError> for RemoteError {
    fn from(e: NetError) -> Self {
        RemoteError::Net(e)
    }
}

impl std::fmt::Display for RemoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RemoteError::Net(e) => write!(f, "{e}"),
            RemoteError::Conflict => write!(f, "changed on the server meanwhile"),
            RemoteError::TokenExpired => write!(f, "the change list expired"),
            RemoteError::Gone => write!(f, "not on the server"),
            RemoteError::Other(e) => write!(f, "{e}"),
        }
    }
}

pub trait Remote {
    /// The account's calendars.
    ///
    /// # Errors
    ///
    /// `RemoteError` when the server cannot be reached or refuses.
    fn calendars(&mut self) -> Result<Vec<RemoteCal>, RemoteError>;
    /// Changes since `token` (None: everything).
    ///
    /// # Errors
    ///
    /// `RemoteError::TokenExpired` when `token` is too old, else when the server cannot be reached or refuses.
    fn changes(&mut self, cal: &str, token: Option<&str>) -> Result<Changes, RemoteError>;
    /// Creates (`href` None) or replaces (`etag` = what was seen) an event.
    /// Returns its href and new etag.
    ///
    /// # Errors
    ///
    /// `RemoteError::Conflict` when the event changed since `etag`, else when the server cannot be reached or refuses.
    fn put(
        &mut self,
        cal: &str,
        href: Option<&str>,
        etag: Option<&str>,
        uid: &str,
        ics: &str,
    ) -> Result<(String, String), RemoteError>;
    /// Deletes an event.
    ///
    /// # Errors
    ///
    /// `RemoteError::Gone` when it is not there, `Conflict` when it changed since `etag`, else when the server cannot be reached or refuses.
    fn delete(&mut self, cal: &str, href: &str, etag: Option<&str>) -> Result<(), RemoteError>;
    /// Moves an event to another calendar of the account, so it stays one
    /// event. `etag` is the one last agreed on. Returns its href and etag
    /// there, the etag empty when the event was no longer the agreed one (the
    /// texts are compared then); `None` where the server has no move (the
    /// event is then created there and deleted here).
    ///
    /// # Errors
    ///
    /// `RemoteError::Gone` when it is in neither calendar, else when the server cannot be reached or refuses.
    fn move_to(
        &mut self,
        _from: &str,
        _href: &str,
        _etag: &str,
        _to: &str,
        _uid: &str,
    ) -> Result<Option<(String, String)>, RemoteError> {
        Ok(None)
    }
}
