//! One sync of an account (DAY-DESIGN §31.2): take the server's changes,
//! send the local ones, and never lose either side (both changed → the
//! server's copy in place, the local one kept as a conflict copy).

use std::collections::BTreeSet;

use glasslet_day_core::store::{Scope, Store, key, tint_of_color};

use crate::account::{Account, CalState, Link, State, hash};
use crate::remote::{Changes, Remote, RemoteError};
use glasslet_google::http::NetError;

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Report {
    pub pulled: usize,
    pub pushed: usize,
    pub removed_here: usize,
    pub removed_there: usize,
    pub conflicts: usize,
    pub new_calendars: usize,
    pub errors: Vec<String>,
    /// How many of `errors` are "the network could not be reached".
    pub offline: usize,
    /// What kind the first error is (the settings show it short).
    pub kind: Option<ErrorKind>,
}

/// What went wrong, in a word the settings can show translated (the full
/// text stays in the error log).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ErrorKind {
    /// The network could not be reached.
    Offline,
    /// The account needs signing in again (401/403, no token).
    SignIn,
    /// The server answered with an error, or something not understood.
    Server,
    /// Changed on the server meanwhile: synced again next time.
    Changed,
    /// The server refused to move an event to another calendar: put back here.
    PutBack,
    /// This device's event files could not be written.
    Local,
    /// Anything else.
    #[default]
    Other,
}

impl ErrorKind {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            ErrorKind::Offline => "offline",
            ErrorKind::SignIn => "sign-in",
            ErrorKind::Server => "server",
            ErrorKind::Changed => "changed",
            ErrorKind::PutBack => "put-back",
            ErrorKind::Local => "local",
            ErrorKind::Other => "other",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> ErrorKind {
        match s {
            "offline" => ErrorKind::Offline,
            "sign-in" => ErrorKind::SignIn,
            "server" => ErrorKind::Server,
            "changed" => ErrorKind::Changed,
            "put-back" => ErrorKind::PutBack,
            "local" => ErrorKind::Local,
            _ => ErrorKind::Other,
        }
    }

    fn of(e: &RemoteError) -> ErrorKind {
        match e {
            RemoteError::Net(NetError::Auth(_)) => ErrorKind::SignIn,
            RemoteError::Net(n) if n.is_offline() => ErrorKind::Offline,
            RemoteError::Conflict => ErrorKind::Changed,
            _ => ErrorKind::Server,
        }
    }
}

impl Report {
    pub fn add(&mut self, o: Report) {
        self.pulled += o.pulled;
        self.pushed += o.pushed;
        self.removed_here += o.removed_here;
        self.removed_there += o.removed_there;
        self.conflicts += o.conflicts;
        self.new_calendars += o.new_calendars;
        self.errors.extend(o.errors);
        self.offline += o.offline;
        self.kind = self.kind.or(o.kind);
    }

    /// An error of `kind`.
    pub fn fail(&mut self, kind: ErrorKind, msg: String) {
        self.errors.push(msg);
        self.kind = self.kind.or(Some(kind));
    }

    /// Notes a server error (`what: e`).
    fn remote_error(&mut self, what: &str, e: &RemoteError) {
        self.fail(
            ErrorKind::of(e),
            if what.is_empty() {
                e.to_string()
            } else {
                format!("{what}: {e}")
            },
        );
        self.offline += usize::from(e.is_offline());
    }

    /// Every error is "offline" (none other): wait quietly (§31.3).
    #[must_use]
    pub fn only_offline(&self) -> bool {
        !self.errors.is_empty() && self.offline == self.errors.len()
    }
}

/// Links every remote calendar not linked yet to a new local calendar
/// (named as on the server, the nearest tint to its colour).
///
/// # Errors
///
/// `RemoteError` when the calendar list cannot be read, or a local calendar cannot be added.
pub fn link_calendars(
    store: &mut Store,
    acc: &mut Account,
    remote: &mut dyn Remote,
) -> Result<usize, RemoteError> {
    let cals = remote.calendars()?;
    let mut n = 0;
    for c in cals {
        if acc.calendars.iter().any(|l| l.remote == c.id) || acc.ignored.contains(&c.id) {
            continue;
        }
        let tint = c.color.as_deref().map_or("ocean", tint_of_color);
        let local = store
            .cal_add(&c.name, tint)
            .map_err(|e| RemoteError::Other(e.to_string()))?;
        acc.calendars.push(Link {
            remote: c.id,
            local,
            name: c.name,
            read_only: c.read_only,
        });
        n += 1;
    }
    Ok(n)
}

/// Equal but for line ends (XML answers turn CRLF into LF).
fn same_text(a: &str, b: &str) -> bool {
    a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

/// The event's text when it is in this calendar.
/// The same UID in another calendar is another event (Google gives an
/// invited event one iCalUID in every calendar it is in), so this looks in
/// `cal` only.
fn text_in(store: &Store, uid: &str, cal: &str) -> Option<String> {
    store
        .items
        .iter()
        .any(|i| i.event.uid == uid && i.cal == cal)
        .then(|| store.text_of(&key(cal, uid)))
        .flatten()
}

/// The server's text with its UID changed to ours (a server that gave the
/// event a UID of its own; the state links the two by href).
fn with_uid(ics: &str, from: &str, to: &str) -> String {
    ics.split_inclusive('\n')
        .map(|l| {
            let bare = l.trim_end_matches(['\r', '\n']);
            match bare.split_once(':') {
                Some((name, v))
                    if name
                        .split(';')
                        .next()
                        .is_some_and(|n| n.eq_ignore_ascii_case("UID"))
                        && v.trim() == from =>
                {
                    format!("{name}:{to}{}", &l[bare.len()..])
                }
                _ => l.to_string(),
            }
        })
        .collect()
}

/// Whether a server item is unchanged since we last agreed on it.
fn same_etag(s: &crate::account::ItemState, etag: &str) -> bool {
    !s.etag.is_empty() && s.etag == etag
}

/// Syncs one linked calendar.
pub fn sync_calendar(
    store: &mut Store,
    remote: &mut dyn Remote,
    link: &Link,
    cs: &mut CalState,
    hold: &BTreeSet<String>,
    now: i64,
) -> Report {
    let mut rep = Report::default();
    let changes = match remote.changes(&link.remote, cs.token.as_deref()) {
        Err(RemoteError::TokenExpired) => {
            cs.token = None;
            remote.changes(&link.remote, None)
        }
        r => r,
    };
    let mut changes = match changes {
        Ok(c) => c,
        Err(e) => {
            rep.remote_error(&link.name, &e);
            return rep;
        }
    };
    // Something here must be looked at again next time: list everything then.
    let mut again = false;
    // A held move is settled first: written back here meanwhile, the event
    // would be in both calendars, and its state says where it was.
    changes.items.retain(|i| {
        let waits = hold.contains(&i.uid)
            || hold
                .iter()
                .any(|u| cs.items.get(u).is_some_and(|s| s.href == i.href));
        again |= waits;
        !waits
    });
    let listed = pull_items(store, link, cs, &mut changes, now, &mut rep, &mut again);
    let mut gone = gone_uids(cs, &changes, &listed);
    gone.retain(|u| !hold.contains(u));
    remove_gone(store, link, cs, gone, now, &mut rep, &mut again);
    if !link.read_only {
        push_local(store, remote, link, cs, hold, &mut rep, &mut again);
    }
    // The token moves on only when everything in this round is settled.
    cs.token = if again {
        None
    } else {
        changes.token.or(cs.token.take())
    };
    rep
}

/// The server's changes, written here. Returns the hrefs listed.
fn pull_items(
    store: &mut Store,
    link: &Link,
    cs: &mut CalState,
    changes: &mut Changes,
    now: i64,
    rep: &mut Report,
    again: &mut bool,
) -> BTreeSet<String> {
    let mut listed: BTreeSet<String> = BTreeSet::new();
    for item in &mut changes.items {
        if item.uid.is_empty() {
            continue;
        }
        listed.insert(item.href.clone());
        // Our UID for this href, when the server named the event its own way.
        if let Some(ours) = cs
            .items
            .iter()
            .find(|(u, s)| s.href == item.href && **u != item.uid)
            .map(|(u, _)| u.clone())
        {
            item.ics = with_uid(&item.ics, &item.uid, &ours);
            item.uid = ours;
        }
        let local = text_in(store, &item.uid, &link.local);
        let st = cs.items.get(&item.uid).cloned();
        let result = match (&local, &st) {
            // Unchanged there since we last agreed: only local changes, sent below.
            (Some(_), Some(s)) if same_etag(s, &item.etag) => continue,
            (Some(text), _) if same_text(text, &item.ics) => Ok(false),
            // Unchanged here: theirs.
            (Some(text), Some(s)) if hash(text) == s.hash => {
                store.write_raw(&link.local, &item.ics, now).map(|_| true)
            }
            // Both changed (or never agreed): theirs in place, ours kept beside it.
            (Some(text), _) => store
                .replace_keeping(&link.local, &item.ics, text, now)
                .map(|_| {
                    rep.conflicts += 1;
                    true
                }),
            // Deleted here, unchanged there: the deletion is sent below.
            (None, Some(s)) if same_etag(s, &item.etag) => continue,
            // New there, or changed there after a deletion here: theirs comes back.
            (None, _) => store.write_raw(&link.local, &item.ics, now).map(|_| true),
        };
        match result {
            Ok(wrote) => {
                if wrote {
                    rep.pulled += 1;
                }
                let h = if wrote {
                    hash(&item.ics)
                } else {
                    local.as_deref().map_or_else(|| hash(&item.ics), hash)
                };
                cs.items.insert(
                    item.uid.clone(),
                    crate::account::ItemState {
                        href: item.href.clone(),
                        etag: item.etag.clone(),
                        hash: h,
                    },
                );
            }
            Err(e) => {
                rep.fail(ErrorKind::Local, format!("{}: {e}", item.uid));
                *again = true;
            }
        }
    }
    listed
}

/// The UIDs of items gone on the server.
fn gone_uids(cs: &CalState, changes: &Changes, listed: &BTreeSet<String>) -> Vec<String> {
    if changes.full {
        cs.items
            .iter()
            .filter(|(_, s)| !listed.contains(&s.href))
            .map(|(u, _)| u.clone())
            .collect()
    } else {
        cs.items
            .iter()
            .filter(|(_, s)| changes.deleted.contains(&s.href))
            .map(|(u, _)| u.clone())
            .collect()
    }
}

/// Items gone on the server, removed here when unchanged here.
fn remove_gone(
    store: &mut Store,
    link: &Link,
    cs: &mut CalState,
    gone: Vec<String>,
    now: i64,
    rep: &mut Report,
    again: &mut bool,
) {
    for uid in gone {
        let st = cs.items.remove(&uid).unwrap_or_default();
        if let Some(text) = text_in(store, &uid, &link.local)
            && hash(&text) == st.hash
        {
            match store.remove(&key(&link.local, &uid), Scope::All, now) {
                Ok(()) => rep.removed_here += 1,
                Err(e) => {
                    rep.fail(ErrorKind::Local, format!("{uid}: {e}"));
                    cs.items.insert(uid, st);
                    *again = true;
                }
            }
        }
        // Changed here meanwhile: kept, and sent again as new below.
    }
}

/// Local changes sent, and local deletions sent as deletions.
fn push_local(
    store: &Store,
    remote: &mut dyn Remote,
    link: &Link,
    cs: &mut CalState,
    hold: &BTreeSet<String>,
    rep: &mut Report,
    again: &mut bool,
) {
    let local: Vec<(String, String)> = store
        .items
        .iter()
        .filter(|i| i.cal == link.local && !i.shared_file)
        .filter_map(|i| {
            Some((
                i.event.uid.clone(),
                store.text_of(&key(&i.cal, &i.event.uid))?,
            ))
        })
        .collect();
    let here: BTreeSet<String> = local.iter().map(|(u, _)| u.clone()).collect();
    for (uid, text) in local {
        if hold.contains(&uid) {
            *again = true;
            continue;
        }
        let h = hash(&text);
        let st = cs.items.get(&uid).cloned();
        if st.as_ref().is_some_and(|s| s.hash == h) {
            continue;
        }
        let r = match &st {
            None => remote.put(&link.remote, None, None, &uid, &text),
            Some(s) => remote.put(&link.remote, Some(&s.href), Some(&s.etag), &uid, &text),
        };
        match r {
            Ok((href, etag)) => {
                cs.items.insert(
                    uid,
                    crate::account::ItemState {
                        href,
                        etag,
                        hash: h,
                    },
                );
                rep.pushed += 1;
            }
            Err(RemoteError::Conflict) => {
                // Changed there meanwhile: the next sync lists all and keeps both.
                *again = true;
                rep.fail(
                    ErrorKind::Changed,
                    format!("{uid}: changed on the server meanwhile; synced again next time"),
                );
            }
            Err(e) => {
                *again = true;
                rep.remote_error(&uid, &e);
            }
        }
    }
    // Deleted here (in the trash, or moved to another calendar): deleted
    // there. Never for an event this store could not show: a duplicate
    // UID (a conflict) or a calendar with unreadable files.
    let unsure = |uid: &str| {
        store.is_conflict(&link.local, uid)
            || store
                .items
                .iter()
                .any(|i| i.event.uid == uid && i.cal == link.local)
    };
    let cal_dir = store.cal(&link.local).map(|c| c.dir.clone());
    let unreadable = cal_dir.is_some_and(|d| store.problems.iter().any(|(f, _)| f.starts_with(&d)));
    let gone_here: Vec<String> = cs
        .items
        .keys()
        .filter(|u| !here.contains(*u))
        .cloned()
        .collect();
    for uid in gone_here {
        if unreadable || unsure(&uid) {
            continue;
        }
        if hold.contains(&uid) {
            *again = true;
            continue;
        }
        let st = cs.items.get(&uid).cloned().unwrap_or_default();
        match remote.delete(&link.remote, &st.href, Some(&st.etag)) {
            Ok(()) | Err(RemoteError::Gone) => {
                cs.items.remove(&uid);
                rep.removed_there += 1;
            }
            Err(RemoteError::Conflict) => {
                // Changed there: it comes back here on the next full listing.
                *again = true;
                cs.items.remove(&uid);
                rep.fail(
                    ErrorKind::Changed,
                    format!("{uid}: changed on the server meanwhile; kept"),
                );
            }
            Err(e) => {
                *again = true;
                rep.remote_error(&uid, &e);
            }
        }
    }
}

/// Events moved here from one calendar of the account to another go as
/// moves, before the calendars' own rounds: Google refuses a new event with
/// an iCalUID it already has in another calendar (403), and a move keeps the
/// one event. The state goes with the event, so the rounds below send only
/// a changed text. Never when either side is unsure: a duplicate UID, a
/// calendar with unreadable files, or the UID in more than one other place.
/// A move that failed is held: neither side is touched this time, so it never
/// loses the event on the server. A move that can never go (the server refuses
/// it, or one side is read only) is undone here, with an error that says so:
/// left as it was, every later sync would fail on it.
fn move_between(
    store: &mut Store,
    acc: &Account,
    remote: &mut dyn Remote,
    state: &mut State,
    now: i64,
) -> (Report, BTreeSet<String>) {
    let mut rep = Report::default();
    let mut hold = BTreeSet::new();
    let unreadable = |cal: &str| {
        store
            .cal(cal)
            .is_some_and(|c| store.problems.iter().any(|(f, _)| f.starts_with(&c.dir)))
    };
    let links: Vec<&Link> = acc
        .calendars
        .iter()
        .filter(|l| store.cal(&l.local).is_some() && !unreadable(&l.local))
        .collect();
    let has = |uid: &str, cal: &str| {
        store
            .items
            .iter()
            .any(|i| i.event.uid == uid && i.cal == cal)
    };
    let mut moves = Vec::new();
    for from in &links {
        let Some(cs) = state.cals.get(&from.remote) else {
            continue;
        };
        for uid in cs.items.keys() {
            if has(uid, &from.local) || store.is_conflict(&from.local, uid) {
                continue;
            }
            let to: Vec<&&Link> = links
                .iter()
                .filter(|t| {
                    t.remote != from.remote
                        && has(uid, &t.local)
                        && !store.is_conflict(&t.local, uid)
                        && !state
                            .cals
                            .get(&t.remote)
                            .is_some_and(|c| c.items.contains_key(uid))
                })
                .collect();
            if let [to] = to[..] {
                moves.push(((*from).clone(), (**to).clone(), uid.clone()));
            }
        }
    }
    for (from, to, uid) in moves {
        let Some(st) = state
            .cals
            .get(&from.remote)
            .and_then(|c| c.items.get(&uid))
            .cloned()
        else {
            continue;
        };
        let r = if from.read_only || to.read_only {
            Err(None)
        } else {
            remote
                .move_to(&from.remote, &st.href, &st.etag, &to.remote, &uid)
                .map_err(Some)
        };
        match r {
            Ok(Some((href, etag))) => {
                if let Some(c) = state.cals.get_mut(&from.remote) {
                    c.items.remove(&uid);
                }
                state.cals.entry(to.remote).or_default().items.insert(
                    uid,
                    crate::account::ItemState {
                        href,
                        etag,
                        hash: st.hash,
                    },
                );
                rep.pushed += 1;
            }
            // Gone there: deleted meanwhile, and what is here is sent as new.
            Ok(None) | Err(Some(RemoteError::Gone)) => {}
            Err(Some(e)) if !e.is_refusal() => {
                rep.remote_error(&uid, &e);
                hold.insert(uid);
            }
            Err(e) => {
                if let Some(e) = e {
                    log::warn!("calendar sync: {uid} cannot move: {e}");
                }
                if !put_back(store, &from, &to, &uid, now, &mut rep) {
                    hold.insert(uid);
                }
            }
        }
    }
    (rep, hold)
}

/// Undoes a move here that the server will not do. Whether it could.
fn put_back(
    store: &mut Store,
    from: &Link,
    to: &Link,
    uid: &str,
    now: i64,
    rep: &mut Report,
) -> bool {
    let k = key(&to.local, uid);
    let title = store
        .item(&k)
        .map_or_else(|| uid.to_string(), |i| i.event.title.clone());
    match store.move_to_cal(&k, &from.local, now) {
        Ok(()) => {
            rep.fail(
                ErrorKind::PutBack,
                format!(
                    "{title}: cannot move to {}; put back in {}",
                    to.name, from.name
                ),
            );
            true
        }
        Err(e) => {
            rep.fail(ErrorKind::Local, format!("{uid}: {e}"));
            false
        }
    }
}

/// Syncs every linked calendar of an account (new remote calendars are
/// linked first).
pub fn sync_account(
    store: &mut Store,
    acc: &mut Account,
    remote: &mut dyn Remote,
    state: &mut State,
    now: i64,
) -> Report {
    let mut rep = Report::default();
    match link_calendars(store, acc, remote) {
        Ok(n) => rep.new_calendars = n,
        Err(e) => {
            rep.remote_error("", &e);
            state.last_error = e.to_string();
            state.last_error_kind = ErrorKind::of(&e);
            log::warn!("calendar sync: {e}");
            return rep;
        }
    }
    let (moved, hold) = move_between(store, acc, remote, state, now);
    rep.add(moved);
    for link in acc.calendars.clone() {
        if store.cal(&link.local).is_none() {
            // The local calendar was removed: stop syncing it, for good.
            acc.calendars.retain(|l| l.local != link.local);
            if !acc.ignored.contains(&link.remote) {
                acc.ignored.push(link.remote.clone());
            }
            state.cals.remove(&link.remote);
            continue;
        }
        let cs = state.cals.entry(link.remote.clone()).or_default();
        rep.add(sync_calendar(store, remote, &link, cs, &hold, now));
    }
    if rep.errors.is_empty() {
        state.last_ok = now;
        state.last_error.clear();
        state.last_error_kind = ErrorKind::Other;
    } else {
        state.last_error = rep.errors.join("; ");
        state.last_error_kind = rep.kind.unwrap_or(ErrorKind::Other);
        log::warn!("calendar sync: {}", state.last_error);
    }
    rep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::account::{Accounts, Kind};
    use crate::remote::{RemoteCal, RemoteItem};
    use crate::test_util::{Here, account, all_day};
    use std::collections::BTreeMap;

    const X: &str = "x@google.com";
    const HREF: &str = "/cal/x.ics";

    /// One server calendar: href → (etag, ics), and when each changed.
    #[derive(Default)]
    struct Cal {
        items: BTreeMap<String, (String, String)>,
        changed: BTreeMap<String, u32>,
        deleted: BTreeMap<String, u32>,
        n: u32,
    }

    impl Cal {
        fn put(&mut self, href: &str, ics: &str) -> String {
            self.n += 1;
            let etag = format!("\"{}\"", self.n);
            self.items.insert(href.into(), (etag.clone(), ics.into()));
            self.changed.insert(href.into(), self.n);
            self.deleted.remove(href);
            etag
        }
        fn delete(&mut self, href: &str) {
            self.n += 1;
            self.items.remove(href);
            self.deleted.insert(href.into(), self.n);
        }
    }

    /// An in-memory server with Google's rule of one event per iCalUID: a new
    /// event with an iCalUID another calendar has is refused (403); a move
    /// works, or fails with `move_error`.
    #[derive(Default)]
    struct Fake {
        cals: BTreeMap<String, Cal>,
        move_error: Option<RemoteError>,
        log: Vec<String>,
    }

    impl Fake {
        fn cal(&mut self, id: &str) -> &mut Cal {
            self.cals.entry(id.into()).or_default()
        }
    }

    fn refused() -> RemoteError {
        RemoteError::Net(NetError::Status(
            403,
            r#"{"error":{"errors":[{"reason":"forbidden"}]}}"#.into(),
        ))
    }

    fn uid_of(ics: &str) -> String {
        let uid = ics.lines().find_map(|l| l.strip_prefix("UID:"));
        uid.unwrap_or_default().to_string()
    }

    impl Remote for Fake {
        fn calendars(&mut self) -> Result<Vec<RemoteCal>, RemoteError> {
            let cal = |id: &String| RemoteCal {
                id: id.clone(),
                name: id.clone(),
                color: Some("#e05c9a".into()),
                read_only: false,
            };
            Ok(self.cals.keys().map(cal).collect())
        }
        fn changes(&mut self, cal: &str, token: Option<&str>) -> Result<Changes, RemoteError> {
            let c = self.cal(cal);
            let since: u32 = token.map_or(0, |t| t.parse().unwrap());
            let new = |m: &BTreeMap<String, u32>| -> Vec<String> {
                let hrefs = m.iter().filter(|(_, n)| **n > since);
                hrefs.map(|(h, _)| h.clone()).collect()
            };
            let item = |href: String| {
                let (etag, ics) = c.items.get(&href)?.clone();
                let uid = uid_of(&ics);
                Some(RemoteItem {
                    href,
                    etag,
                    uid,
                    ics,
                })
            };
            Ok(Changes {
                items: new(&c.changed).into_iter().filter_map(item).collect(),
                deleted: token.map_or_else(Vec::new, |_| new(&c.deleted)),
                token: Some(c.n.to_string()),
                full: token.is_none(),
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
            self.log.push(format!("put {cal}"));
            let has = |c: &Cal| c.items.values().any(|(_, i)| uid_of(i) == uid);
            if href.is_none() && self.cals.iter().any(|(id, c)| id != cal && has(c)) {
                return Err(refused());
            }
            let href = href.map_or_else(|| format!("/cal/{uid}.ics"), str::to_string);
            let c = self.cal(cal);
            if let (Some(e), Some((now, _))) = (etag, c.items.get(&href))
                && e != now
            {
                return Err(RemoteError::Conflict);
            }
            let etag = c.put(&href, ics);
            Ok((href, etag))
        }
        fn delete(&mut self, cal: &str, href: &str, _: Option<&str>) -> Result<(), RemoteError> {
            self.log.push(format!("delete {cal}"));
            self.cal(cal).delete(href);
            Ok(())
        }
        fn move_to(
            &mut self,
            from: &str,
            href: &str,
            etag: &str,
            to: &str,
            _uid: &str,
        ) -> Result<Option<(String, String)>, RemoteError> {
            self.log.push(format!("move {from} {to}"));
            if let Some(e) = &self.move_error {
                return Err(e.clone());
            }
            let item = self.cal(from).items.get(href).cloned();
            let (was, ics) = item.ok_or(RemoteError::Gone)?;
            self.cal(from).delete(href);
            let now = self.cal(to).put(href, &ics);
            let now = if was == etag { now } else { String::new() };
            Ok(Some((href.to_string(), now)))
        }
    }

    fn ics(uid: &str, title: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{title}\r\nDTSTART;VALUE=DATE:20261210\r\nDTEND;VALUE=DATE:20261211\r\nX-SERVER-ONLY:keep me\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    /// Two calendars, "room" with one event and "team", synced once.
    struct Two {
        h: Here,
        srv: Fake,
    }

    impl Two {
        fn new() -> Two {
            let mut t = Two {
                h: Here::new(Kind::CalDav),
                srv: Fake::default(),
            };
            t.server_edit("room", "Project");
            t.srv.cal("team");
            let r = t.ok();
            assert_eq!((r.new_calendars, r.pulled), (2, 1));
            t
        }

        /// Moves the event from room to team here.
        fn moved() -> Two {
            let mut t = Two::new();
            let team = t.h.local("team");
            t.h.store.move_to_cal(&t.key("room"), &team, 0).unwrap();
            t
        }

        fn sync(&mut self) -> Report {
            self.srv.log.clear();
            self.h.sync(&mut self.srv)
        }

        /// A sync with no error.
        fn ok(&mut self) -> Report {
            let r = self.sync();
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            r
        }

        /// Nothing is left to do: nothing sent, nothing written.
        fn settled(&mut self) {
            let r = self.ok();
            assert_eq!((r.pulled, r.pushed, r.conflicts), (0, 0, 0));
            assert!(self.srv.log.is_empty(), "{:?}", self.srv.log);
        }

        fn key(&self, cal: &str) -> String {
            key(&self.h.local(cal), X)
        }

        fn server_edit(&mut self, cal: &str, title: &str) {
            self.srv.cal(cal).put(HREF, &ics(X, title));
        }

        fn edit(&mut self, cal: &str, title: &str) {
            let k = self.key(cal);
            let set = |e: &mut glasslet_day_core::Event| e.title = title.into();
            self.h.store.modify(&k, 0, set).unwrap();
        }

        fn there(&self, cal: &str) -> Option<&str> {
            let item = self.srv.cals[cal].items.get(HREF);
            item.map(|(_, t)| t.as_str())
        }

        fn here(&self, cal: &str) -> Option<String> {
            self.h.store.text_of(&self.key(cal))
        }

        /// The event's title in room and in team, here.
        fn titles(&self) -> [Option<String>; 2] {
            ["room", "team"].map(|c| Some(self.h.store.item(&self.key(c))?.event.title.clone()))
        }
    }

    #[test]
    fn both_ways_and_conflicts() {
        let mut t = Two::new();
        let room = t.h.local("room");
        assert_eq!(t.here("room").unwrap(), ics(X, "Project"));
        assert_eq!(t.h.store.cal(&room).unwrap().tint, "azalea");
        // A new event and an edit go up; a line Day does not know stays.
        let new = all_day("Mine", "2026-12-11");
        let uid = t.h.store.create(&room, new, 0).unwrap();
        t.edit("room", "Edited here");
        assert_eq!(t.ok().pushed, 2);
        let there = t.there("room").unwrap();
        assert!(there.contains("Edited here") && there.contains("X-SERVER-ONLY:keep me"));
        let mine = format!("/cal/{uid}.ics");
        assert!(t.srv.cals["room"].items.contains_key(&mine));
        t.settled();
        // Both sides change one event: the server's in place, ours kept as a
        // conflict copy, and nothing goes back.
        t.server_edit("room", "Server again");
        t.edit("room", "Here again");
        assert_eq!(t.sync().conflicts, 1);
        assert!(t.h.store.conflicts.iter().any(|c| c.uid == X));
        assert!(t.here("room").unwrap().contains("Server again"));
        t.settled();
        // Deleted on the server: to the trash here.
        t.srv.cal("room").delete(&mine);
        assert_eq!(t.sync().removed_here, 1);
        assert!(t.h.store.item(&uid).is_none());
    }

    /// The same server calendar linked by two accounts: each gets its own
    /// copy, and neither deletes anything there.
    #[test]
    fn linked_twice_deletes_nothing() {
        let mut t = Two::new();
        t.h.acc = account("a2", Kind::CalDav);
        t.h.state = State::default();
        assert_eq!(t.ok().pulled, 1);
        assert!(t.srv.log.is_empty(), "{:?}", t.srv.log);
        let copies = t.h.store.items.iter().filter(|i| i.event.uid == X);
        assert_eq!(copies.count(), 2);
        t.settled();
        // A calendar removed here is not made again, and nothing goes from the server.
        let local = t.h.local("room");
        t.h.store.cal_remove(&local, 0).unwrap();
        for _ in 0..2 {
            assert_eq!(t.ok().new_calendars, 0);
            assert!(t.srv.log.is_empty(), "{:?}", t.srv.log);
        }
        assert_eq!(t.h.acc.ignored, ["room"]);
        assert!(t.h.acc.calendars.iter().all(|l| l.remote == "team"));
        assert!(t.there("room").is_some());
        // Kept in the file: lost, they would be linked once more.
        let list = vec![t.h.acc.clone()];
        let saved = Accounts { list };
        saved.save(&t.h.base).unwrap();
        assert_eq!(Accounts::load(&t.h.base), saved);
    }

    /// The same event (one iCalUID) in two calendars of an account, as Google
    /// does for an invitation: both come down with no error, and a change or
    /// deletion of one copy leaves the other alone.
    #[test]
    fn same_uid_in_two_calendars() {
        let some = |t: &str| Some(t.to_string());
        let mut t = Two::new();
        t.server_edit("team", "Party");
        assert_eq!(t.ok().pulled, 1);
        assert_eq!(t.titles(), [some("Project"), some("Party")]);
        assert_eq!(t.h.store.conflicts.len(), 0);
        t.settled();
        // An edit here of the team copy goes to team only.
        let room_file = t.h.store.item(&t.key("room")).unwrap().file.clone();
        let before = std::fs::read(&room_file).unwrap();
        t.edit("team", "Edited");
        assert_eq!(t.ok().pushed, 1);
        assert!(t.there("team").unwrap().contains("Edited"));
        assert!(t.there("room").unwrap().contains("Project"));
        assert_eq!(std::fs::read(&room_file).unwrap(), before);
        // A server change to room comes to room only.
        t.server_edit("room", "Moved");
        assert_eq!(t.ok().pulled, 1);
        assert_eq!(t.titles(), [some("Moved"), some("Edited")]);
        // Deleted in the server's room: only the room copy goes to the trash.
        t.srv.cal("room").delete(HREF);
        assert_eq!(t.ok().removed_here, 1);
        assert_eq!(t.titles(), [None, some("Edited")]);
        // Deleted here from team: deleted in the server's team only.
        t.server_edit("room", "Back");
        t.ok();
        t.h.store.remove(&t.key("team"), Scope::All, 0).unwrap();
        assert_eq!(t.ok().removed_there, 1);
        assert!(t.there("team").is_none() && t.there("room").is_some());
        assert_eq!(t.titles(), [some("Back"), None]);
    }

    /// An event moved here to another calendar of the account goes as one
    /// move and nothing else (Google refuses a second event with its iCalUID:
    /// 2026-12-21, 403 on every sync).
    #[test]
    fn moved_to_another_calendar_is_one_move() {
        let mut t = Two::moved();
        t.ok();
        assert_eq!(t.srv.log, ["move room team"]);
        assert!(t.there("room").is_none() && t.there("team").is_some());
        t.settled();
        assert!(t.here("room").is_none() && t.here("team").is_some());
    }

    /// A move the server will never do is undone here, said once, and the
    /// next sync is fine. So is a move to or from a read-only calendar, which
    /// would have deleted the event on the server.
    #[test]
    fn a_refused_move_is_put_back() {
        for read_only in [None, Some("room"), Some("team")] {
            let mut t = Two::moved();
            t.srv.move_error = Some(refused());
            for l in &mut t.h.acc.calendars {
                l.read_only = Some(l.remote.as_str()) == read_only;
            }
            let r = t.sync();
            assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
            assert_eq!(r.kind, Some(ErrorKind::PutBack));
            assert!(t.srv.log.iter().all(|l| l == "move room team"));
            assert!(t.there("room").is_some() && t.there("team").is_none());
            assert!(t.here("room").is_some() && t.here("team").is_none());
            t.settled();
        }
    }

    /// A move that failed for now is held: no create, no delete, and a change
    /// made there meanwhile does not bring a second copy. It goes later.
    #[test]
    fn a_failed_move_is_held_and_goes_later() {
        let reason = |r: &str| format!(r#"{{"error":{{"errors":[{{"reason":"{r}"}}]}}}}"#);
        for (status, body) in [
            (403, reason("rateLimitExceeded")),
            (403, reason("insufficientPermissions")),
            (403, "null".into()),
            (503, String::new()),
        ] {
            let mut t = Two::moved();
            t.srv.move_error = Some(RemoteError::Net(NetError::Status(status, body)));
            for title in ["Changed there", "Changed again"] {
                t.server_edit("room", title);
                let r = t.sync();
                assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
                assert_eq!(t.srv.log, ["move room team"]);
                assert!(t.here("room").is_none() && t.here("team").is_some());
            }
            t.srv.move_error = None;
            assert_eq!(t.ok().conflicts, 0);
            assert!(t.here("team").unwrap().contains("Changed again"));
            t.settled();
        }
    }

    /// Changed on the server and moved here before that change came down: the
    /// change comes with the move. Edited here too: both are kept.
    #[test]
    fn moved_here_keeps_a_change_made_there_meanwhile() {
        for edited in [false, true] {
            let mut t = Two::moved();
            if edited {
                t.edit("team", "Mine");
            }
            t.server_edit("room", "Changed there");
            let r = t.ok();
            assert_eq!(t.srv.log, ["move room team"]);
            assert_eq!(r.conflicts, usize::from(edited));
            assert!(t.there("team").unwrap().contains("Changed there"));
            assert!(t.here("team").unwrap().contains("Changed there"));
        }
    }

    /// Moved and edited here, unchanged there: a move, then the edit.
    #[test]
    fn moved_and_edited_here_makes_no_copy() {
        let mut t = Two::moved();
        t.edit("team", "Mine");
        assert_eq!(t.ok().conflicts, 0);
        assert_eq!(t.srv.log, ["move room team", "put team"]);
        assert!(t.there("team").unwrap().contains("Mine"));
        t.settled();
    }

    /// Deleted on the server and moved here meanwhile: kept here, sent as new.
    #[test]
    fn moved_here_and_deleted_there_is_sent_as_new() {
        let mut t = Two::moved();
        t.srv.cal("room").delete(HREF);
        t.ok();
        assert_eq!(t.srv.log, ["move room team", "put team"]);
        assert!(t.here("team").is_some());
        t.settled();
    }

    /// A state written before v2 skipped such events while its token moved
    /// on: it lists everything once, so they come down. Later the token stays.
    #[test]
    fn old_state_lists_everything_once() {
        let h = Here::new(Kind::CalDav);
        std::fs::create_dir_all(h.base.join("sync")).unwrap();
        let old = r#"{"v":1,"cals":{"c":{"token":"9","items":{"u":{"href":"h","etag":"e","hash":"ff"}}}},"last_ok":0,"last_error":"x"}"#;
        std::fs::write(State::file(&h.base, "a"), old).unwrap();
        let mut st = State::load(&h.base, "a");
        let c = st.cals.get_mut("c").unwrap();
        assert_eq!(c.token, None);
        assert_eq!(c.items["u"].hash, 0xff);
        c.token = Some("10".into());
        st.save(&h.base, "a").unwrap();
        assert_eq!(State::load(&h.base, "a"), st);
    }
}
