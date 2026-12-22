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
    use crate::remote::{Changes, RemoteCal, RemoteItem};
    use glasslet_day_core::store::Roots;
    use std::collections::BTreeMap;

    /// An in-memory server: href → (etag, ics); a counter for etags and tokens.
    #[derive(Default)]
    struct Fake {
        items: BTreeMap<String, (String, String)>,
        n: u32,
        log: Vec<String>,
        since: BTreeMap<String, u32>,
        changed: BTreeMap<String, u32>,
        deleted: BTreeMap<String, u32>,
    }

    impl Fake {
        fn bump(&mut self) -> u32 {
            self.n += 1;
            self.n
        }
        fn server_put(&mut self, href: &str, ics: &str) {
            let n = self.bump();
            self.items
                .insert(href.into(), (format!("\"{n}\""), ics.into()));
            self.changed.insert(href.into(), n);
        }
        fn server_delete(&mut self, href: &str) {
            let n = self.bump();
            self.items.remove(href);
            self.deleted.insert(href.into(), n);
        }
    }

    fn uid_of(ics: &str) -> String {
        ics.lines()
            .find_map(|l| l.trim_end_matches('\r').strip_prefix("UID:"))
            .unwrap_or("")
            .to_string()
    }

    impl Remote for Fake {
        fn calendars(&mut self) -> Result<Vec<RemoteCal>, RemoteError> {
            Ok(vec![RemoteCal {
                id: "cal".into(),
                name: "Work".into(),
                color: Some("#3c8ce0".into()),
                read_only: false,
            }])
        }
        fn changes(&mut self, _cal: &str, token: Option<&str>) -> Result<Changes, RemoteError> {
            let tok = self.n;
            let _ = &self.since;
            match token.and_then(|t| t.parse::<u32>().ok()) {
                None => Ok(Changes {
                    items: self
                        .items
                        .iter()
                        .map(|(h, (e, i))| RemoteItem {
                            href: h.clone(),
                            etag: e.clone(),
                            uid: uid_of(i),
                            ics: i.clone(),
                        })
                        .collect(),
                    deleted: vec![],
                    token: Some(tok.to_string()),
                    full: true,
                }),
                Some(t) => Ok(Changes {
                    items: self
                        .changed
                        .iter()
                        .filter(|(_, n)| **n > t)
                        .filter_map(|(h, _)| {
                            self.items.get(h).map(|(e, i)| RemoteItem {
                                href: h.clone(),
                                etag: e.clone(),
                                uid: uid_of(i),
                                ics: i.clone(),
                            })
                        })
                        .collect(),
                    deleted: self
                        .deleted
                        .iter()
                        .filter(|(_, n)| **n > t)
                        .map(|(h, _)| h.clone())
                        .collect(),
                    token: Some(tok.to_string()),
                    full: false,
                }),
            }
        }
        fn put(
            &mut self,
            _cal: &str,
            href: Option<&str>,
            etag: Option<&str>,
            uid: &str,
            ics: &str,
        ) -> Result<(String, String), RemoteError> {
            let href = href.map_or_else(|| format!("/cal/{uid}.ics"), str::to_string);
            if let (Some(e), Some((cur, _))) = (etag, self.items.get(&href))
                && e != cur
            {
                return Err(RemoteError::Conflict);
            }
            self.log.push(format!("put {href}"));
            self.server_put(&href, ics);
            Ok((href.clone(), self.items[&href].0.clone()))
        }
        fn delete(
            &mut self,
            _cal: &str,
            href: &str,
            _etag: Option<&str>,
        ) -> Result<(), RemoteError> {
            self.log.push(format!("delete {href}"));
            self.server_delete(href);
            Ok(())
        }
    }

    fn ics(uid: &str, title: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{title}\r\nDTSTART;VALUE=DATE:20261210\r\nDTEND;VALUE=DATE:20261211\r\nX-SERVER-ONLY:keep me\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    }

    #[test]
    fn both_ways_and_conflicts() {
        let base =
            std::env::temp_dir().join(format!("glasslet-sync-{}", glasslet_shell::id::new()));
        let mut store = Store::load(Roots::under(&base));
        let mut acc = Account {
            id: "a".into(),
            kind: crate::account::Kind::CalDav,
            name: "t".into(),
            url: String::new(),
            user: String::new(),
            calendars: vec![],
            on: true,
            ignored: vec![],
            email: String::new(),
            suite: String::new(),
        };
        let mut state = State::default();
        let mut srv = Fake::default();
        srv.server_put("/cal/s1.ics", &ics("s1", "From server"));
        // 1. First sync: the calendar is linked and the event comes down as it is.
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.new_calendars, r.pulled, r.errors.len()), (1, 1, 0));
        assert_eq!(store.text_of("s1").unwrap(), ics("s1", "From server"));
        assert_eq!(store.cal(&acc.calendars[0].local).unwrap().tint, "ocean");
        // 2. A local event goes up; a local edit goes up with the server's etag.
        let local = acc.calendars[0].local.clone();
        let uid = store
            .create(
                &local,
                glasslet_day_core::Event::new(
                    "",
                    "Mine",
                    glasslet_day_core::Moment::Day(glasslet_cal_core::Date {
                        y: 2026,
                        m: 12,
                        d: 11,
                    }),
                    glasslet_day_core::Moment::Day(glasslet_cal_core::Date {
                        y: 2026,
                        m: 12,
                        d: 12,
                    }),
                    glasslet_day_core::Zone::Floating,
                ),
                0,
            )
            .unwrap();
        store
            .modify("s1", 0, |e| e.title = "Edited here".into())
            .unwrap();
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.pushed, r.errors.len()), (2, 0));
        assert!(srv.items["/cal/s1.ics"].1.contains("Edited here"));
        assert!(srv.items["/cal/s1.ics"].1.contains("X-SERVER-ONLY:keep me"));
        assert!(srv.items.contains_key(&format!("/cal/{uid}.ics")));
        // 3. Nothing changed: nothing sent.
        srv.log.clear();
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.pulled, r.pushed), (0, 0));
        assert_eq!(srv.log, [] as [std::string::String; 0]);
        // 4. Both sides change one event: the server's in place, ours kept as a conflict copy.
        srv.server_put("/cal/s1.ics", &ics("s1", "Server again"));
        store
            .modify("s1", 0, |e| e.title = "Here again".into())
            .unwrap();
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!(r.conflicts, 1);
        assert!(store.conflicts.iter().any(|c| c.uid == "s1"));
        assert!(
            store.text_of("s1").unwrap().contains("Server again"),
            "the server's copy is the one shown"
        );
        // ... and the next sync sends nothing back.
        srv.log.clear();
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.pushed, r.pulled), (0, 0));
        assert!(srv.log.is_empty(), "{:?}", srv.log);
        // 5. Deleted on the server → to the trash here; deleted here → deleted there.
        srv.server_delete(&format!("/cal/{uid}.ics"));
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!(r.removed_here, 1);
        assert!(store.item(&uid).is_none());
        let _ = std::fs::remove_dir_all(base);
    }

    /// The same server calendar linked by two accounts: each gets its own
    /// copy, and neither deletes anything there.
    #[test]
    fn linked_twice_deletes_nothing() {
        let base =
            std::env::temp_dir().join(format!("glasslet-sync-{}", glasslet_shell::id::new()));
        let mut store = Store::load(Roots::under(&base));
        let mk = |id: &str| Account {
            id: id.into(),
            kind: crate::account::Kind::CalDav,
            name: id.into(),
            url: String::new(),
            user: String::new(),
            calendars: vec![],
            on: true,
            ignored: vec![],
            email: String::new(),
            suite: String::new(),
        };
        let (mut a1, mut a2) = (mk("a1"), mk("a2"));
        let (mut s1, mut s2) = (State::default(), State::default());
        let mut srv = Fake::default();
        srv.server_put("/cal/s1.ics", &ics("s1", "From server"));
        sync_account(&mut store, &mut a1, &mut srv, &mut s1, 0);
        let r = sync_account(&mut store, &mut a2, &mut srv, &mut s2, 0);
        assert_eq!((r.pulled, r.errors.len()), (1, 0), "{:?}", r.errors);
        assert_eq!(
            store.items.iter().filter(|i| i.event.uid == "s1").count(),
            2
        );
        sync_account(&mut store, &mut a2, &mut srv, &mut s2, 0);
        assert!(
            !srv.log.iter().any(|l| l.starts_with("delete")),
            "{:?}",
            srv.log
        );
        assert!(srv.items.contains_key("/cal/s1.ics"));
        // A calendar removed here is not made again, and nothing goes from the server.
        let local = a2.calendars[0].local.clone();
        store.cal_remove(&local, 0).unwrap();
        srv.log.clear();
        let r = sync_account(&mut store, &mut a2, &mut srv, &mut s2, 0);
        assert_eq!(r.new_calendars, 0);
        assert!(a2.calendars.is_empty() && a2.ignored == vec!["cal".to_string()]);
        let r = sync_account(&mut store, &mut a2, &mut srv, &mut s2, 0);
        assert_eq!(r.new_calendars, 0);
        assert_eq!(srv.log, [] as [std::string::String; 0]);
        let _ = std::fs::remove_dir_all(base);
    }

    /// Several server calendars, each a [`Fake`].
    #[derive(Default)]
    struct Multi {
        cals: BTreeMap<String, Fake>,
    }

    impl Remote for Multi {
        fn calendars(&mut self) -> Result<Vec<RemoteCal>, RemoteError> {
            Ok(self
                .cals
                .keys()
                .map(|id| RemoteCal {
                    id: id.clone(),
                    name: id.clone(),
                    color: None,
                    read_only: false,
                })
                .collect())
        }
        fn changes(&mut self, cal: &str, token: Option<&str>) -> Result<Changes, RemoteError> {
            self.cals
                .get_mut(cal)
                .ok_or(RemoteError::Gone)?
                .changes(cal, token)
        }
        fn put(
            &mut self,
            cal: &str,
            href: Option<&str>,
            etag: Option<&str>,
            uid: &str,
            ics: &str,
        ) -> Result<(String, String), RemoteError> {
            self.cals
                .get_mut(cal)
                .ok_or(RemoteError::Gone)?
                .put(cal, href, etag, uid, ics)
        }
        fn delete(&mut self, cal: &str, href: &str, etag: Option<&str>) -> Result<(), RemoteError> {
            self.cals
                .get_mut(cal)
                .ok_or(RemoteError::Gone)?
                .delete(cal, href, etag)
        }
    }

    fn account(id: &str) -> Account {
        Account {
            id: id.into(),
            kind: crate::account::Kind::CalDav,
            name: id.into(),
            url: String::new(),
            user: String::new(),
            calendars: vec![],
            on: true,
            ignored: vec![],
            email: String::new(),
            suite: String::new(),
        }
    }

    /// One account, the same event (one iCalUID) in two of its calendars,
    /// as Google does for an invitation: both come down with no error, and
    /// a change or deletion of one copy leaves the other alone.
    fn local_of(acc: &Account, remote: &str) -> String {
        acc.calendars
            .iter()
            .find(|l| l.remote == remote)
            .unwrap()
            .local
            .clone()
    }

    #[test]
    fn same_uid_in_two_calendars() {
        let base =
            std::env::temp_dir().join(format!("glasslet-sync-{}", glasslet_shell::id::new()));
        let mut store = Store::load(Roots::under(&base));
        let mut acc = account("a");
        let mut state = State::default();
        let mut srv = Multi::default();
        for (c, t) in [("home", "Party (home)"), ("work", "Party (work)")] {
            let mut f = Fake::default();
            f.server_put("/cal/x.ics", &ics("x@google.com", t));
            srv.cals.insert(c.into(), f);
        }
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.new_calendars, r.pulled), (2, 2));
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(state.last_error, "");
        let local = local_of;
        let (home, work) = (local(&acc, "home"), local(&acc, "work"));
        assert_eq!(
            store.conflicts,
            [] as [glasslet_day_core::store::Conflict; 0]
        );
        let text = |s: &Store, c: &str| s.text_of(&key(c, "x@google.com")).unwrap();
        assert!(text(&store, &home).contains("Party (home)"));
        assert!(text(&store, &work).contains("Party (work)"));
        // A bare UID names no single copy for a change.
        assert!(matches!(
            store.edit(
                "x@google.com",
                Scope::All,
                &glasslet_day_core::store::Change::default(),
                0
            ),
            Err(glasslet_day_core::store::WriteError::Ambiguous(_))
        ));
        // Nothing changed: nothing sent, still no error.
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.pulled, r.pushed, r.errors.len()), (0, 0, 0));
        // An edit here of the work copy goes to work only.
        let home_file =
            std::fs::read(&store.item(&key(&home, "x@google.com")).unwrap().file).unwrap();
        store
            .modify(&key(&work, "x@google.com"), 0, |e| {
                e.title = "Edited".into();
            })
            .unwrap();
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.pushed, r.errors.len()), (1, 0), "{:?}", r.errors);
        assert!(srv.cals["work"].items["/cal/x.ics"].1.contains("Edited"));
        assert!(
            srv.cals["home"].items["/cal/x.ics"]
                .1
                .contains("Party (home)")
        );
        assert_eq!(
            std::fs::read(&store.item(&key(&home, "x@google.com")).unwrap().file).unwrap(),
            home_file,
            "the home copy's file is untouched"
        );
        // A server change to home comes to home only.
        srv.cals
            .get_mut("home")
            .unwrap()
            .server_put("/cal/x.ics", &ics("x@google.com", "Moved (home)"));
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.pulled, r.errors.len()), (1, 0));
        assert!(text(&store, &home).contains("Moved (home)"));
        assert!(text(&store, &work).contains("Edited"));
        // Deleted on the server's home: only the home copy goes to the trash.
        srv.cals
            .get_mut("home")
            .unwrap()
            .server_delete("/cal/x.ics");
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.removed_here, r.errors.len()), (1, 0));
        assert!(store.item(&key(&home, "x@google.com")).is_none());
        assert!(text(&store, &work).contains("Edited"));
        // Deleted here from work: deleted on the server's work only.
        srv.cals
            .get_mut("home")
            .unwrap()
            .server_put("/cal/x.ics", &ics("x@google.com", "Back"));
        sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        store
            .remove(&key(&work, "x@google.com"), Scope::All, 0)
            .unwrap();
        let r = sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        assert_eq!((r.removed_there, r.errors.len()), (1, 0), "{:?}", r.errors);
        assert!(!srv.cals["work"].items.contains_key("/cal/x.ics"));
        assert!(srv.cals["home"].items.contains_key("/cal/x.ics"));
        assert!(text(&store, &home).contains("Back"));
        // Moving a copy into a calendar that holds that UID is refused.
        let mut f = Fake::default();
        f.server_put("/cal/x.ics", &ics("x@google.com", "Third"));
        srv.cals.insert("other".into(), f);
        sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
        let other = local(&acc, "other");
        assert!(matches!(
            store.move_to_cal(&key(&other, "x@google.com"), &home, 0),
            Err(glasslet_day_core::store::WriteError::Usage(_))
        ));
        let _ = std::fs::remove_dir_all(base);
    }

    /// Google's rule over [`Multi`]: one event per iCalUID, so a new event
    /// with an iCalUID another calendar has is refused (403); a move works,
    /// or fails with `move_error`.
    #[derive(Default)]
    struct OneUid {
        srv: Multi,
        move_error: Option<RemoteError>,
        log: Vec<String>,
    }

    fn refused() -> RemoteError {
        RemoteError::Net(NetError::Status(
            403,
            r#"{"error":{"errors":[{"reason":"forbidden"}]}}"#.into(),
        ))
    }

    impl Remote for OneUid {
        fn calendars(&mut self) -> Result<Vec<RemoteCal>, RemoteError> {
            self.srv.calendars()
        }
        fn changes(&mut self, cal: &str, token: Option<&str>) -> Result<Changes, RemoteError> {
            self.srv.changes(cal, token)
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
            let elsewhere = self
                .srv
                .cals
                .iter()
                .any(|(c, f)| c != cal && f.items.values().any(|(_, i)| uid_of(i) == uid));
            if href.is_none() && elsewhere {
                return Err(refused());
            }
            self.srv.put(cal, href, etag, uid, ics)
        }
        fn delete(&mut self, cal: &str, href: &str, etag: Option<&str>) -> Result<(), RemoteError> {
            self.log.push(format!("delete {cal}"));
            self.srv.delete(cal, href, etag)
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
            let f = self.srv.cals.get_mut(from).ok_or(RemoteError::Gone)?;
            let (tag, ics) = f.items.get(href).cloned().ok_or(RemoteError::Gone)?;
            f.server_delete(href);
            let t = self.srv.cals.get_mut(to).ok_or(RemoteError::Gone)?;
            t.server_put(href, &ics);
            let now = if tag == etag {
                t.items[href].0.clone()
            } else {
                String::new()
            };
            Ok(Some((href.to_string(), now)))
        }
    }

    /// Two calendars, "room" with one event and "team", synced once.
    struct Two {
        base: std::path::PathBuf,
        store: Store,
        acc: Account,
        state: State,
        srv: OneUid,
        room: String,
        team: String,
    }

    const X: &str = "x@google.com";
    const HREF: &str = "/cal/x.ics";

    impl Two {
        fn new() -> Two {
            let base =
                std::env::temp_dir().join(format!("glasslet-sync-{}", glasslet_shell::id::new()));
            let mut store = Store::load(Roots::under(&base));
            let mut acc = account("a");
            let mut state = State::default();
            let mut srv = OneUid::default();
            let mut room = Fake::default();
            room.server_put(HREF, &ics(X, "Project"));
            srv.srv.cals.insert("room".into(), room);
            srv.srv.cals.insert("team".into(), Fake::default());
            sync_account(&mut store, &mut acc, &mut srv, &mut state, 0);
            let local = |c: &str| {
                let l = acc.calendars.iter().find(|l| l.remote == c).unwrap();
                l.local.clone()
            };
            let (room, team) = (local("room"), local("team"));
            Two {
                base,
                store,
                acc,
                state,
                srv,
                room,
                team,
            }
        }

        /// Moves the event from room to team here.
        fn moved() -> Two {
            let mut t = Two::new();
            t.store.move_to_cal(&key(&t.room, X), &t.team, 0).unwrap();
            t
        }

        fn sync(&mut self) -> Report {
            self.srv.log.clear();
            sync_account(
                &mut self.store,
                &mut self.acc,
                &mut self.srv,
                &mut self.state,
                0,
            )
        }

        fn server_edit(&mut self, cal: &str, title: &str) {
            let c = self.srv.srv.cals.get_mut(cal).unwrap();
            c.server_put(HREF, &ics(X, title));
        }

        fn there(&self, cal: &str) -> Option<&str> {
            let c = &self.srv.srv.cals[cal];
            c.items.get(HREF).map(|(_, t)| t.as_str())
        }

        fn here(&self, cal: &str) -> Option<String> {
            self.store.text_of(&key(cal, X))
        }

        fn settled(&mut self) {
            let r = self.sync();
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert_eq!((r.pulled, r.pushed, r.conflicts), (0, 0, 0));
            assert!(self.srv.log.is_empty(), "{:?}", self.srv.log);
        }
    }

    impl Drop for Two {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// An event moved here to another calendar of the account goes as one
    /// move and nothing else (Google refuses a second event with its iCalUID:
    /// 2026-12-21, 403 on every sync).
    #[test]
    fn moved_to_another_calendar_is_one_move() {
        let mut t = Two::moved();
        let r = t.sync();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(t.srv.log, ["move room team"]);
        assert!(t.there("room").is_none() && t.there("team").is_some());
        t.settled();
        assert!(t.here(&t.room).is_none() && t.here(&t.team).is_some());
    }

    /// A move the server will never do is undone here, said once, and the
    /// next sync is fine. So is a move to or from a read-only calendar, which
    /// would have deleted the event on the server.
    #[test]
    fn a_refused_move_is_put_back() {
        for read_only in [None, Some("room"), Some("team")] {
            let mut t = Two::moved();
            t.srv.move_error = Some(refused());
            for l in &mut t.acc.calendars {
                l.read_only = Some(l.remote.as_str()) == read_only;
            }
            let r = t.sync();
            assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
            assert_eq!(r.kind, Some(ErrorKind::PutBack));
            assert!(t.srv.log.iter().all(|l| l == "move room team"));
            assert!(t.there("room").is_some() && t.there("team").is_none());
            assert!(t.here(&t.room).is_some() && t.here(&t.team).is_none());
            t.settled();
        }
    }

    /// A move that failed for now is held: no create, no delete, and a change
    /// made there meanwhile does not bring a second copy. It goes later.
    #[test]
    fn a_failed_move_is_held_and_goes_later() {
        let reason = |r: &str| {
            NetError::Status(
                403,
                format!(r#"{{"error":{{"errors":[{{"reason":"{r}"}}]}}}}"#),
            )
        };
        for e in [
            reason("rateLimitExceeded"),
            reason("insufficientPermissions"),
            NetError::Status(403, "null".into()),
            NetError::Status(503, String::new()),
        ] {
            let mut t = Two::moved();
            t.srv.move_error = Some(RemoteError::Net(e));
            for title in ["Changed there", "Changed again"] {
                t.server_edit("room", title);
                let r = t.sync();
                assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
                assert_eq!(t.srv.log, ["move room team"]);
                assert!(t.here(&t.room).is_none() && t.here(&t.team).is_some());
            }
            t.srv.move_error = None;
            let r = t.sync();
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert_eq!(r.conflicts, 0);
            assert!(t.here(&t.team).unwrap().contains("Changed again"));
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
                let mine = t.here(&t.team).unwrap().replace("Project", "Mine");
                t.store.write_raw(&t.team, &mine, 0).unwrap();
            }
            t.server_edit("room", "Changed there");
            let r = t.sync();
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert_eq!(t.srv.log, ["move room team"]);
            assert_eq!(r.conflicts, usize::from(edited));
            assert!(t.there("team").unwrap().contains("Changed there"));
            assert!(t.here(&t.team).unwrap().contains("Changed there"));
        }
    }

    /// Moved and edited here, unchanged there: a move, then the edit.
    #[test]
    fn moved_and_edited_here_makes_no_copy() {
        let mut t = Two::moved();
        let mine = t.here(&t.team).unwrap().replace("Project", "Mine");
        t.store.write_raw(&t.team, &mine, 0).unwrap();
        let r = t.sync();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(t.srv.log, ["move room team", "put team"]);
        assert_eq!(r.conflicts, 0);
        assert!(t.there("team").unwrap().contains("Mine"));
        t.settled();
    }

    /// Deleted on the server and moved here meanwhile: kept here, sent as new.
    #[test]
    fn moved_here_and_deleted_there_is_sent_as_new() {
        let mut t = Two::moved();
        t.srv.srv.cals.get_mut("room").unwrap().server_delete(HREF);
        let r = t.sync();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(t.srv.log, ["move room team", "put team"]);
        assert!(t.here(&t.team).is_some());
        t.settled();
    }

    /// A state written before v2 skipped such events while its token moved
    /// on: it lists everything once, so they come down.
    #[test]
    fn old_state_lists_everything_once() {
        let dir = std::env::temp_dir().join(format!("glasslet-sync-{}", glasslet_shell::id::new()));
        std::fs::create_dir_all(dir.join("sync")).unwrap();
        std::fs::write(
            State::file(&dir, "a"),
            r#"{"v":1,"cals":{"c":{"token":"9","items":{}}},"last_ok":0,"last_error":"x"}"#,
        )
        .unwrap();
        let st = State::load(&dir, "a");
        assert_eq!(st.cals["c"].token, None);
        st.save(&dir, "a").unwrap();
        let mut st = State::load(&dir, "a");
        st.cals.get_mut("c").unwrap().token = Some("10".into());
        st.save(&dir, "a").unwrap();
        assert_eq!(
            State::load(&dir, "a").cals["c"].token.as_deref(),
            Some("10")
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
