//! Day's reminders for Clock: `<data>/reminders/day.json` (CONTRACT §5,
//! §10.2; DAY-DESIGN §18).
//!
//! One writer, [`sync`]: after every write (inside the lock), when Day
//! starts, and when Clock has written the final ack of a Day reminder and
//! once a day. It writes, for each event and reminder:
//! - the **next** reminder time still ahead, and
//! - each **past** reminder of the last 24 hours that was already in the
//!   file, while its occurrence is still there with the same reminder time
//!   (acks are not read: the item must stay so Clock keeps its dismiss or
//!   snooze ack; a reminder made after its time is never written, so Clock
//!   does not report it as missed).
//!
//! Items carry no `rrule`. The output is sorted, and the file is written
//! only when its text changes.

use std::fs;
use std::io;

use glasslet_shell::paths::DirLock;
use glasslet_shell::reminders::{self, Item, Open};

use crate::event::{Event, Moment, Remind};
use crate::expand::{self, Occurrence};
use crate::store::{Roots, Store};
use crate::time::{Zone, from_ms};

const SOURCE: &str = "day";
const DAY_MS: i64 = 86_400_000;

fn item_id(o: &Occurrence, r: &Remind) -> String {
    format!("{}#{}", o.id(), r.text())
}

fn note(o: &Occurrence) -> String {
    let when = match o.start {
        Moment::Day(_) => String::new(),
        Moment::At(_) => {
            let w = from_ms(o.start_ms, &Zone::Floating);
            format!("{:02}:{:02}", w.h, w.m)
        }
    };
    match (when.is_empty(), o.location.is_empty()) {
        (false, false) => format!("{when} · {}", o.location),
        (false, true) => when,
        (true, false) => o.location.clone(),
        (true, true) => String::new(),
    }
}

fn make(o: &Occurrence, r: &Remind, at: i64) -> Item {
    Item {
        id: item_id(o, r),
        at: crate::time::rfc3339(at, &Zone::Floating),
        title: o.title.clone(),
        note: note(o),
        open: Some(Open {
            app: "day".into(),
            id: o.id(),
        }),
        actions: vec!["open".into()],
        rrule: None,
        extra: serde_json::Map::default(),
    }
}

/// The occurrence an item id points at (`uid[@rid]#offset`).
fn find(store: &Store, id: &str) -> Option<(Occurrence, Remind, Event)> {
    let (base, off) = id.rsplit_once('#')?;
    let r = Remind::parse(off)?;
    let (uid, rid) = glasslet_shell::id::split(base);
    // The same UID may be in several calendars, each with its own reminders.
    let ev = store
        .items
        .iter()
        .find(|i| i.event.uid == uid && i.event.reminders.contains(&r))?
        .event
        .clone();
    let o = match rid {
        Some(rid) => expand::find(&ev, rid)?,
        None if !ev.recurring() => {
            let (a, b) = (ev.start.ms(&ev.zone), ev.end.ms(&ev.zone));
            expand::occurrences(&ev, a - 1, b.max(a) + 1)
                .into_iter()
                .next()?
        }
        None => return None,
    };
    Some((o, r, ev))
}

/// An event's longest reminder lead and its earliest start that can still
/// remind (a lead of 70 days looks from 70 days ahead, not 64 occurrences
/// from today).
fn leads(ev: &Event) -> (i64, i64) {
    let lead = ev
        .reminders
        .iter()
        .map(|r| match *r {
            Remind::Before(m) => m * 60_000,
            Remind::DayAt { days, .. } => (days + 1) * DAY_MS,
        })
        .max()
        .unwrap_or(0)
        .max(0);
    let min_lead = ev
        .reminders
        .iter()
        .map(|r| match *r {
            Remind::Before(m) => m * 60_000,
            Remind::DayAt { days, .. } => (days - 1) * DAY_MS,
        })
        .min()
        .unwrap_or(0);
    (lead, min_lead)
}

/// A phone's queue (MOBILE-DAY): the reminders after `after`, soonest
/// first, at most `max`, with up to `per` occurrences of each event and
/// reminder. Clock's [`items`] has only the next one of each, as Clock
/// asks again after it rings; Android's alarms ring while Day is closed,
/// so a repeating event needs its next ones queued too.
pub fn upcoming(store: &Store, after: i64, per: usize, max: usize) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for it in &store.items {
        let ev = &it.event;
        if ev.reminders.is_empty() || ev.deleted.is_some() {
            continue;
        }
        let (lead, min_lead) = leads(ev);
        let occs = expand::next(ev, after + min_lead - 2 * DAY_MS, 64);
        for r in &ev.reminders {
            let ahead = occs
                .iter()
                .filter(|o| o.start_ms + DAY_MS + lead > after)
                .map(|o| (o, r.at(o.start, &ev.zone)))
                .filter(|(_, at)| *at > after);
            for (o, at) in ahead.take(per) {
                let item = make(o, r, at);
                if !out.iter().any(|x| x.id == item.id) {
                    out.push(item);
                }
            }
        }
    }
    out.sort_by(|a, b| a.at_ms().cmp(&b.at_ms()).then_with(|| a.id.cmp(&b.id)));
    out.truncate(max);
    out
}

/// The items to write now, given the ones in the file.
pub fn items(store: &Store, now: i64, previous: &[Item]) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    // Past ones already published, unchanged, within 24 hours.
    for p in previous {
        let Some(at) = p.at_ms() else { continue };
        if at > now || at <= now - DAY_MS {
            continue;
        }
        if let Some((o, r, ev)) = find(store, &p.id)
            && r.at(o.start, &ev.zone) == at
        {
            let mut it = make(&o, &r, at);
            it.at.clone_from(&p.at);
            out.push(it);
        }
    }
    // The next one ahead for each event and reminder.
    for it in &store.items {
        let ev = &it.event;
        if ev.reminders.is_empty() || ev.deleted.is_some() {
            continue;
        }
        let (lead, min_lead) = leads(ev);
        let occs = expand::next(ev, now + min_lead - 2 * DAY_MS, 64);
        for r in &ev.reminders {
            if let Some((o, at)) = occs
                .iter()
                .filter(|o| o.start_ms + DAY_MS + lead > now)
                .map(|o| (o, r.at(o.start, &ev.zone)))
                .find(|(_, at)| *at > now)
            {
                let item = make(o, r, at);
                if !out.iter().any(|x| x.id == item.id) {
                    out.push(item);
                }
            }
        }
    }
    out.sort_by(|a, b| a.at_ms().cmp(&b.at_ms()).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Writes `day.json` from `store` (the caller holds Day's lock). Returns
/// whether the file changed.
pub(crate) fn sync_locked(store: &Store, now: i64) -> io::Result<bool> {
    let dir = &store.roots().reminders;
    let previous = reminders::read(dir, SOURCE).unwrap_or_default();
    let next = items(store, now, &previous);
    // Our own conflict copies are derived data: remove them.
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.starts_with("day")
                && std::path::Path::new(&n)
                    .extension()
                    .is_some_and(|x| x == "json")
                && n != "day.json"
                && (n.contains("conflict") || n.contains("conflicted"))
            {
                let _ = fs::remove_file(e.path());
            }
        }
    }
    let text = reminders::to_text(&next);
    let file = reminders::file(dir, SOURCE);
    if fs::read_to_string(&file).ok().as_deref() == Some(text.as_str()) {
        return Ok(false);
    }
    if next.is_empty() && !file.exists() {
        return Ok(false);
    }
    reminders::save(dir, SOURCE, &next)?;
    Ok(true)
}

/// Reads Day's data and writes `day.json` (Clock, Day at start, the CLI).
///
/// # Errors
///
/// When the data folder is busy for 400 ms, or when a file cannot be read or written.
pub fn sync(roots: &Roots, now: i64) -> io::Result<bool> {
    // Short wait: Clock calls this on its own beat and tries again later.
    let _l = DirLock::try_acquire_for(&roots.state, std::time::Duration::from_millis(400))?
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Day's data is busy"))?;
    let store = Store::load(roots.clone());
    sync_locked(&store, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Change, Scope};
    use crate::time::{Wall, to_ms};
    use glasslet_cal_core::Date;
    use std::path::PathBuf;

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }
    fn tmp() -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("glasslet-day-rem-{}", glasslet_shell::id::new()));
        fs::create_dir_all(&p).unwrap();
        p
    }
    fn local(day: &str, h: u8, m: u8) -> i64 {
        to_ms(Wall::new(d(day), h, m), &Zone::Floating)
    }
    fn timed(day: &str, h: u8) -> Event {
        let mut e = Event::new(
            "",
            "회의",
            Moment::At(Wall::new(d(day), h, 0)),
            Moment::At(Wall::new(d(day), h + 1, 0)),
            Zone::Floating,
        );
        e.reminders = vec![Remind::Before(10)];
        e
    }
    fn file(roots: &Roots) -> Vec<Item> {
        reminders::read(&roots.reminders, "day").unwrap_or_default()
    }

    #[test]
    fn next_and_past_items() {
        let base = tmp();
        let roots = Roots::under(&base);
        let mut s = Store::load(roots.clone());
        let cal = s.ensure_calendar("c").unwrap();
        let mut ev = timed("2026-12-03", 15);
        ev.rule = Some(glasslet_cal_core::rule::Rule::daily());
        let t0 = local("2026-12-03", 9, 0);
        let uid = s.create(&cal, ev, t0).unwrap();
        let f = file(&roots);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].id, format!("{uid}@2026-12-03T15:00#-10m"));
        assert_eq!(f[0].at_ms(), Some(local("2026-12-03", 14, 50)));
        assert_eq!(
            f[0].open.as_ref().unwrap().id,
            format!("{uid}@2026-12-03T15:00")
        );
        assert!(f[0].rrule.is_none());
        // After it rang (Clock calls sync): the past one stays, the next is added.
        let t1 = local("2026-12-03", 14, 55);
        assert!(sync(&roots, t1).unwrap());
        let f = file(&roots);
        assert_eq!(f.len(), 2);
        assert_eq!(f[1].id, format!("{uid}@2026-12-04T15:00#-10m"));
        // A dismissed one does not come back after another write: the past
        // item keeps the same id and time, so Clock's ack still matches.
        let key = reminders::ack_key("day", &f[0].id, &f[0].at);
        s.reload();
        s.edit(
            &uid,
            Scope::All,
            &Change {
                location: Some("3층".into()),
                ..Change::default()
            },
            local("2026-12-03", 15, 30),
        )
        .unwrap();
        let g = file(&roots);
        assert_eq!(reminders::ack_key("day", &g[0].id, &g[0].at), key);
        // 24 hours later it is gone.
        sync(&roots, local("2026-12-04", 15, 0)).unwrap();
        assert!(file(&roots).iter().all(|i| i.id != f[0].id));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_phone_queues_the_next_occurrences_of_a_repeating_event() {
        let base = tmp();
        let roots = Roots::under(&base);
        let mut s = Store::load(roots.clone());
        let cal = s.ensure_calendar("c").unwrap();
        let mut ev = timed("2026-12-03", 15);
        ev.rule = Some(glasslet_cal_core::rule::Rule::daily());
        let uid = s.create(&cal, ev, local("2026-12-03", 9, 0)).unwrap();
        s.create(&cal, timed("2026-12-04", 10), local("2026-12-03", 9, 0))
            .unwrap();
        let now = local("2026-12-03", 9, 0);
        // Clock's list has one of the daily event; a phone's has the next ones.
        assert_eq!(items(&s, now, &[]).len(), 2);
        let q = upcoming(&s, now, 4, 64);
        let daily: Vec<_> = q.iter().filter(|i| i.id.starts_with(&uid)).collect();
        assert_eq!(daily.len(), 4);
        assert_eq!(daily[1].id, format!("{uid}@2026-12-04T15:00#-10m"));
        assert_eq!(q.len(), 5);
        assert!(q.windows(2).all(|w| w[0].at_ms() <= w[1].at_ms()));
        // Ids are per occurrence, the cap holds, and only times after `after`.
        let mut ids: Vec<_> = q.iter().map(|i| i.id.clone()).collect();
        ids.dedup();
        assert_eq!(ids.len(), 5);
        assert_eq!(upcoming(&s, now, 4, 3).len(), 3);
        let later = local("2026-12-03", 14, 50);
        assert!(
            upcoming(&s, later, 4, 64)
                .iter()
                .all(|i| i.at_ms().unwrap() > later)
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_reminder_made_after_its_time_is_not_written() {
        let base = tmp();
        let roots = Roots::under(&base);
        let mut s = Store::load(roots.clone());
        let cal = s.ensure_calendar("c").unwrap();
        s.create(&cal, timed("2026-12-03", 15), local("2026-12-03", 14, 55))
            .unwrap();
        assert_eq!(file(&roots).len(), 0);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn moved_or_removed_occurrence_drops_its_past_item() {
        let base = tmp();
        let roots = Roots::under(&base);
        let mut s = Store::load(roots.clone());
        let cal = s.ensure_calendar("c").unwrap();
        let uid = s
            .create(&cal, timed("2026-12-03", 15), local("2026-12-03", 9, 0))
            .unwrap();
        sync(&roots, local("2026-12-03", 14, 55)).unwrap();
        assert_eq!(file(&roots).len(), 1);
        s.edit(
            &uid,
            Scope::All,
            &Change {
                start: Some(Moment::At(Wall::new(d("2026-12-03"), 16, 0))),
                ..Change::default()
            },
            local("2026-12-03", 14, 56),
        )
        .unwrap();
        let f = file(&roots);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].at_ms(), Some(local("2026-12-03", 15, 50)));
        // Unchanged data: the file is not written again.
        assert!(!sync(&roots, local("2026-12-03", 14, 57)).unwrap());
        let _ = fs::remove_dir_all(base);
    }
}
