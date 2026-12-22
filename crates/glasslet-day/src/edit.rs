//! Writes: undo and redo, delete, new times, copy and paste, tasks.

use glasslet_day_core::event::{Event, Moment};
use glasslet_day_core::expand;
use glasslet_day_core::store::{Change, Scope, WriteError};
use glasslet_day_core::time::Wall;

use crate::app::{Shared, Undo, key_of, now_ms, werr};
use crate::i18n::{t, tf};
use crate::menu::popup;
use crate::select::selected_event;
use crate::sheet;
use crate::view;
use crate::view::today;

pub fn undo(app: &Shared) {
    let Some(u) = app.borrow_mut().undo.pop() else {
        app.borrow_mut().toast(t("Nothing to undo"), 0, "");
        return;
    };
    let now = now_ms();
    let r = {
        let mut a = app.borrow_mut();
        match &u {
            Undo::Text { uid, text, after } => {
                let cur = a.store.text_of(uid);
                let r = a.store.put_back(uid, text, *after, now);
                if let (Ok(()), Some(c)) = (&r, cur) {
                    let back = a.store.seen_of(uid);
                    a.redo.push(Undo::Text {
                        uid: uid.clone(),
                        text: c,
                        after: back,
                    });
                }
                r
            }
            Undo::Moved { uid, cal } => {
                let now_cal = a.store.item(uid).map(|i| i.cal.clone()).unwrap_or_default();
                a.store.move_to_cal(uid, cal, now).map(|()| {
                    // Its key names the calendar it is back in.
                    let new = a.store.in_cal(uid, cal);
                    if a.draft.uid.as_deref() == Some(uid.as_str()) {
                        a.draft.uid = Some(new.clone());
                    }
                    a.redo.push(Undo::Moved {
                        uid: new,
                        cal: now_cal,
                    });
                })
            }
            Undo::Created { uid } => a
                .store
                .remove(uid, Scope::All, now)
                .map(|()| a.redo.push(Undo::Trashed { uid: uid.clone() })),
            Undo::Trashed { uid } => a
                .store
                .restore(uid, now)
                .map(|()| a.redo.push(Undo::Created { uid: uid.clone() })),
        }
    };
    match r {
        Ok(()) => app.borrow_mut().toast(t("Undone"), 0, ""),
        Err(WriteError::Changed(_)) => {
            app.borrow_mut()
                .toast(t("It changed outside, so it cannot be undone"), 1, "");
        }
        Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
    }
    if app.borrow().draft.open {
        let id = app.borrow().draft.uid.clone();
        if let Some(id) = id.filter(|u| app.borrow().store.item(u).is_some()) {
            sheet::open_id(app, &id);
        } else {
            sheet::close(app);
        }
    }
    view::refresh_all(app);
}

pub fn redo(app: &Shared) {
    let Some(u) = app.borrow_mut().redo.pop() else {
        return;
    };
    let now = now_ms();
    let mut a = app.borrow_mut();
    let r = match &u {
        Undo::Text { uid, text, after } => a.store.put_back(uid, text, *after, now),
        Undo::Trashed { uid } => a.store.restore(uid, now),
        Undo::Created { uid } => a.store.remove(uid, Scope::All, now),
        Undo::Moved { uid, cal } => {
            let from = a.store.item(uid).map(|i| i.cal.clone()).unwrap_or_default();
            a.store.move_to_cal(uid, cal, now).map(|()| {
                let uid = a.store.in_cal(uid, cal);
                a.undo.push(Undo::Moved { uid, cal: from });
            })
        }
    };
    if let Err(e) = r {
        a.toast(&werr(&e), 1, "");
    }
    drop(a);
    view::refresh_all(app);
}

/// Delete: an occurrence of a repeat asks which (a menu); else to the trash.
pub fn delete(app: &Shared, id: &str, scope: Option<Scope>) {
    let (uid, rid) = {
        let (u, r) = glasslet_shell::id::split(id);
        (u.to_string(), r.map(str::to_string))
    };
    let recurring = app
        .borrow()
        .store
        .item(&uid)
        .is_some_and(|i| i.event.recurring());
    if recurring && rid.is_some() && scope.is_none() {
        popup(
            app,
            "delete",
            id,
            vec![
                ("this", t("Only this one")),
                ("all", t("All of the repeat")),
            ],
            None,
        );
        return;
    }
    let now = now_ms();
    let before = app.borrow().store.text_of(&uid);
    let scope = scope.unwrap_or(Scope::All);
    let r = app.borrow_mut().store.remove(id, scope, now);
    match r {
        Ok(()) => {
            let mut a = app.borrow_mut();
            if scope == Scope::This && rid.is_some() {
                if let Some(text) = before {
                    let after = a.store.seen_of(&uid);
                    a.push_undo(Undo::Text {
                        uid: uid.clone(),
                        text,
                        after,
                    });
                }
                a.toast(t("Occurrence removed"), 2, "undo");
            } else {
                a.push_undo(Undo::Trashed { uid: uid.clone() });
                a.toast(t("Moved to the trash"), 2, "undo");
            }
            a.sel = None;
            if a.draft.uid.as_deref() == Some(uid.as_str()) {
                a.draft.open = false;
                a.ui.set_sheet_open(false);
            }
        }
        Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
    }
    view::refresh_all(app);
    app.borrow().ui.invoke_focus_keys();
}

/// Moves an event or occurrence to a new start (V, Alt+arrows, the keypad).
pub fn move_to(app: &Shared, id: &str, to: Moment) {
    edit_times(
        app,
        id,
        Some(to),
        None,
        Some(tf("Moved to {}", &[&view::day_text(to.date())])),
    );
}

/// New times for an event or occurrence (V, Alt+arrows, `[` `]`, a drag):
/// a repeat's occurrence changes alone, `U` puts it back, `note` toasts
/// with Undo.
pub fn edit_times(
    app: &Shared,
    id: &str,
    start: Option<Moment>,
    end: Option<Moment>,
    note: Option<String>,
) -> bool {
    let (uid, rid) = {
        let (u, r) = glasslet_shell::id::split(id);
        (u.to_string(), r.map(str::to_string))
    };
    let recurring = app
        .borrow()
        .store
        .item(&uid)
        .is_some_and(|i| i.event.recurring());
    let scope = if recurring && rid.is_some() {
        Scope::This
    } else {
        Scope::All
    };
    let before = app.borrow().store.text_of(&uid);
    let r = app.borrow_mut().store.edit(
        id,
        scope,
        &Change {
            start,
            end,
            ..Change::default()
        },
        now_ms(),
    );
    let ok = match r {
        Ok(shown) => {
            let mut a = app.borrow_mut();
            if let Some(text) = before {
                let after = a.store.seen_of(&uid);
                a.push_undo(Undo::Text { uid, text, after });
            }
            a.sel = Some(shown);
            if let Some(n) = note {
                a.toast(&n, 0, "undo");
            }
            true
        }
        Err(e) => {
            app.borrow_mut().toast(&werr(&e), 1, "");
            false
        }
    };
    view::refresh_all(app);
    ok
}

pub fn occurrence_start(app: &Shared, id: &str) -> Option<Moment> {
    let a = app.borrow();
    let (it, rid) = a.store.resolve(id).ok()?;
    match rid {
        Some(r) => expand::find(&it.event, &r).map(|o| o.start),
        None => Some(it.event.start),
    }
}

/// An occurrence's start instant (ms).
pub fn occurrence_ms(app: &Shared, id: &str) -> Option<i64> {
    let a = app.borrow();
    let (it, rid) = a.store.resolve(id).ok()?;
    match rid {
        Some(r) => expand::find(&it.event, &r).map(|o| o.start_ms),
        None => Some(it.event.start.ms(&it.event.zone)),
    }
}

pub fn shift(m: Moment, days: i64, mins: i64) -> Moment {
    match m {
        Moment::Day(d) => Moment::Day(d.add_days(days + mins / 1440)),
        Moment::At(w) => Moment::At(w.add_secs(days * 86_400 + mins * 60)),
    }
}

/// `[` `]`: shorter / longer by 30 minutes (all-day: a day).
pub fn resize(app: &Shared, more: bool) -> bool {
    let Some(id) = selected_event(app) else {
        return false;
    };
    let Some(occ) = ({
        let a = app.borrow();
        a.store.resolve(&id).ok().and_then(|(it, rid)| match rid {
            Some(r) => expand::find(&it.event, &r),
            None => expand::occurrences(
                &it.event,
                it.event.start.ms(&it.event.zone) - 1,
                it.event.end.ms(&it.event.zone) + 1,
            )
            .into_iter()
            .next(),
        })
    }) else {
        return false;
    };
    let end = match (occ.start, occ.end) {
        (Moment::Day(s), Moment::Day(e)) => Moment::Day(if more {
            e.add_days(1)
        } else {
            e.add_days(-1).max(s.add_days(1))
        }),
        (Moment::At(s), Moment::At(e)) => {
            let n = if more {
                e.add_secs(1800)
            } else {
                e.add_secs(-1800)
            };
            Moment::At(if n.secs() - s.secs() < 900 {
                s.add_secs(900)
            } else {
                n
            })
        }
        _ => return false,
    };
    edit_times(app, &id, None, Some(end), None);
    true
}

pub fn copy(app: &Shared) -> bool {
    let Some(id) = selected_event(app) else {
        return false;
    };
    let ev = {
        let a = app.borrow();
        let Ok((it, rid)) = a.store.resolve(&id) else {
            return false;
        };
        let mut ev = it.event.clone();
        if let Some(o) = rid.as_deref().and_then(|r| expand::find(&it.event, r)) {
            ev.start = o.start;
            ev.end = o.end;
            ev.title = o.title;
        }
        ev
    };
    let mut a = app.borrow_mut();
    a.toast(&tf("Copied: {}", &[&ev.title]), 0, "");
    a.clip = Some(ev);
    true
}

/// A copy of the copied event on the picked day (one time, same hours).
pub fn paste(app: &Shared) -> bool {
    let Some(ev) = app.borrow().clip.clone() else {
        return false;
    };
    let day = app.borrow().cursor;
    let len = ev.length_secs();
    let start = match ev.start {
        Moment::Day(_) => Moment::Day(day),
        Moment::At(w) => Moment::At(Wall { date: day, ..w }),
    };
    let end = match start {
        Moment::Day(d) => Moment::Day(d.add_days((len / 86_400).max(1))),
        Moment::At(w) => Moment::At(w.add_secs(len)),
    };
    let mut n = Event::new("", &ev.title, start, end, ev.zone.clone());
    n.location.clone_from(&ev.location);
    n.note.clone_from(&ev.note);
    n.reminders.clone_from(&ev.reminders);
    n.tags.clone_from(&ev.tags);
    let cal = {
        let a = app.borrow();
        a.store
            .resolve(&ev.uid)
            .map(|(i, _)| i.cal.clone())
            .ok()
            .or_else(|| a.store.default_cal().map(|c| c.id.clone()))
    };
    let Some(cal) = cal else { return false };
    let r = app.borrow_mut().store.create(&cal, n, now_ms());
    match r {
        Ok(uid) => {
            let mut a = app.borrow_mut();
            let uid = key_of(&a, &uid);
            a.push_undo(Undo::Created { uid: uid.clone() });
            a.sel = Some(uid);
            a.toast(t("Pasted"), 0, "undo");
        }
        Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
    }
    view::refresh_all(app);
    true
}

pub fn make_task(app: &Shared, id: &str) {
    let r = {
        let a = app.borrow();
        let Ok((it, rid)) = a.store.resolve(id) else {
            return;
        };
        let start = rid
            .as_deref()
            .and_then(|r| expand::find(&it.event, r))
            .map_or(it.event.start, |o| o.start);
        let time = match start {
            Moment::At(w) => Some((w.h, w.m)),
            Moment::Day(_) => None,
        };
        a.todo.create(
            &it.event.title,
            start.date(),
            time,
            // Links between apps name the event by its UID alone.
            &glasslet_todo_core::Link::new("day", a.store.split_key(id).1).uri(),
        )
    };
    match r {
        Ok(_) => app.borrow_mut().toast(t("Task made"), 0, ""),
        Err(e) => app.borrow_mut().toast(&e, 1, ""),
    }
}

pub fn check_task(app: &Shared, tid: &str) {
    let done = {
        let a = app.borrow();
        let today = today();
        a.todo
            .due_between(today.add_days(-400), today.add_days(400))
            .into_iter()
            .find(|t| t.id == tid)
            .map(|t| (t.done, t.due))
    };
    let Some((was, due)) = done else { return };
    let r = app.borrow().todo.set_done(tid, Some(due), !was);
    if let Err(e) = r {
        app.borrow_mut().toast(&e, 1, "");
    }
    view::refresh_all(app);
}
