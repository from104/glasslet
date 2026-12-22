//! Importing a .ics file into a calendar (DAY-DESIGN §17, 1차: VEVENTs with
//! IANA time zones; other TZIDs are read in the system zone and stored as UTC).

use glasslet_shell::reminders::{Open, valid_open};

use crate::event::{Event, Moment, read};
use crate::store::{Store, WriteError};
use crate::time::{Zone, from_ms};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub added: usize,
    pub updated: usize,
    /// Already here and not newer.
    pub kept: usize,
    /// UIDs that cannot be ids got new ones (kept as `X-GLASSLET-ORIG-UID`).
    pub new_ids: usize,
    /// Events with a TZID that is not an IANA name, stored as UTC.
    pub to_utc: usize,
    /// VTODOs and other components skipped.
    pub skipped: usize,
}

fn needs_new_id(uid: &str) -> bool {
    !valid_open(&Open {
        app: "day".into(),
        id: uid.into(),
    }) || glasslet_shell::id::split(uid).1.is_some()
}

fn to_utc(ev: &mut Event) {
    let z = ev.zone.clone();
    let mv = |m: Moment| match m {
        Moment::At(w) => Moment::At(from_ms(crate::time::to_ms(w, &z), &Zone::Utc)),
        d @ Moment::Day(_) => d,
    };
    ev.start = mv(ev.start);
    ev.end = mv(ev.end);
    ev.exdates = ev.exdates.iter().map(|m| mv(*m)).collect();
    ev.rdates = ev.rdates.iter().map(|m| mv(*m)).collect();
    for o in &mut ev.overrides {
        o.rid = mv(o.rid);
        o.start = mv(o.start);
        o.end = mv(o.end);
    }
    ev.zone = Zone::Utc;
}

/// Imports `text` into calendar `cal`. With `dry_run` nothing is written.
///
/// # Errors
///
/// `WriteError::Usage` when the text cannot be read, `NotFound` when the calendar is unknown, or the error of creating an event.
pub fn import(
    store: &mut Store,
    cal: &str,
    text: &str,
    now: i64,
    dry_run: bool,
) -> Result<Report, WriteError> {
    let mut rep = Report {
        skipped: text.matches("BEGIN:VTODO").count() + text.matches("BEGIN:VJOURNAL").count(),
        ..Report::default()
    };
    let events = read(text).map_err(WriteError::Usage)?;
    if store.cal(cal).is_none() && !dry_run {
        return Err(WriteError::NotFound(cal.into()));
    }
    for mut ev in events {
        if let Zone::Named(n) = &ev.zone
            && jiff::tz::TimeZone::get(n).is_err()
        {
            to_utc(&mut ev);
            rep.to_utc += 1;
        }
        if needs_new_id(&ev.uid) {
            ev.orig_uid = Some(ev.uid.clone());
            ev.uid = String::new();
            rep.new_ids += 1;
        }
        let key = ev.orig_uid.clone().unwrap_or_else(|| ev.uid.clone());
        // The same UID in another calendar is another event: only `cal` counts.
        let existing = store
            .items
            .iter()
            .filter(|i| i.cal == cal)
            .find(|i| i.event.uid == key || i.event.orig_uid.as_deref() == Some(key.as_str()))
            .map(|i| (i.event.uid.clone(), i.event.seq, i.event.modified.clone()));
        if let Some((uid, seq, modified)) = existing {
            if (ev.seq, &ev.modified) > (seq, &modified) {
                rep.updated += 1;
                if !dry_run {
                    let incoming = ev.clone();
                    store.modify(&crate::store::key(cal, &uid), now, |e| {
                        let keep_uid = e.uid.clone();
                        *e = incoming;
                        e.uid = keep_uid;
                    })?;
                }
            } else {
                rep.kept += 1;
            }
        } else {
            rep.added += 1;
            if !dry_run {
                store.create(cal, ev, now)?;
            }
        }
    }
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Roots;

    #[test]
    fn imports_and_keeps_newer() {
        let base =
            std::env::temp_dir().join(format!("glasslet-day-imp-{}", glasslet_shell::id::new()));
        let mut s = Store::load(Roots::under(&base));
        let cal = s.ensure_calendar("c").unwrap();
        let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a@google.com\nSEQUENCE:1\nSUMMARY:One\nDTSTART;TZID=Asia/Seoul:20261203T150000\nDTEND;TZID=Asia/Seoul:20261203T160000\nEND:VEVENT\nBEGIN:VEVENT\nUID:../evil\nSUMMARY:Two\nDTSTART;TZID=Custom Zone:20261204T090000\nDTEND;TZID=Custom Zone:20261204T100000\nEND:VEVENT\nBEGIN:VTODO\nUID:t\nEND:VTODO\nEND:VCALENDAR\n";
        let r = import(&mut s, &cal, ics, 0, true).unwrap();
        assert_eq!((r.added, r.new_ids, r.to_utc, r.skipped), (2, 1, 1, 1));
        assert_eq!(s.items.len(), 0);
        let r = import(&mut s, &cal, ics, 0, false).unwrap();
        assert_eq!(r.added, 2);
        assert!(s.items.iter().any(|i| i.event.uid == "a@google.com"));
        assert!(
            s.items.iter().any(
                |i| i.event.orig_uid.as_deref() == Some("../evil") && i.event.zone == Zone::Utc
            )
        );
        // Again: same SEQUENCE, kept; the local edit raised SEQUENCE, so an old file never wins.
        let r = import(&mut s, &cal, ics, 0, false).unwrap();
        assert_eq!((r.added, r.kept), (0, 2));
        let _ = std::fs::remove_dir_all(base);
    }
}
