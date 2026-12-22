//! The end of a sync, a mirror's switch or a sign-in: the state it leaves
//! and what is told of it.

use glasslet_todo_sync::Report;
use glasslet_todo_sync::gtasks::service as gtasks;

use super::{Msg, back_off, refresh_settings, show, stamps};
use crate::app::{App, Shared, now_ms};
use crate::i18n::{t, tf};

pub fn finished(app: &Shared, m: Msg) {
    match m {
        Msg::Synced { manual, out } => synced(app, manual, *out),
        Msg::Switched(r) => {
            if !switched(app, r) {
                return;
            }
        }
        Msg::TasksOn(who, r) => tasks_on(app, who, r),
    }
    show(app);
    refresh_settings(app);
}

fn synced(
    app: &Shared,
    manual: bool,
    out: Result<(Report, Option<glasslet_todo_sync::gtasks::Report>), String>,
) {
    // A write here the sync did not make (it wrote nothing) is sent next.
    let wrote = matches!(&out, Ok((r, _)) if r.changed);
    let before = stamps(app);
    let mut a = app.borrow_mut();
    match out {
        Ok((r, m)) => reported(&mut a, &r, m.as_ref(), manual),
        Err(e) => {
            a.sync.error = e;
            back_off(&mut a.sync);
            if manual {
                let msg = tf("Sync failed: {}", &[&a.sync.error]);
                a.toast(&msg, 1, "");
            }
        }
    }
    let user_wrote = !wrote && a.sync.seen.is_some_and(|s| s != before);
    drop(a);
    // What the sync wrote is read now (and not sent back as a write);
    // what reading it flushes (the detail panel's text) is sent.
    crate::beat::reload_if_changed(app);
    let st = stamps(app);
    let mut a = app.borrow_mut();
    if user_wrote || st != before {
        a.sync.dirty_at = Some(now_ms());
    }
    a.sync.seen = Some(st);
}

/// A sync's report: the state after it, its question and its toasts.
fn reported(a: &mut App, r: &Report, m: Option<&glasslet_todo_sync::gtasks::Report>, manual: bool) {
    if let Some(m) = m {
        gtasks_finished(a, m, manual);
    }
    // Tasks' Drive sync off, the mirror on: the mirror's
    // result is the sync's (state, back-off, done) (agy review #12).
    let (m_auth, m_err) = match (m, a.sync.parts.tasks) {
        (Some(m), false) => (
            m.auth,
            m.errors
                .first()
                .cloned()
                .or_else(|| m.blocked.clone())
                .or_else(|| if m.auth { None } else { m.off.clone() }),
        ),
        _ => (false, None),
    };
    let auth = r.auth || m_auth;
    a.sync.auth = auth;
    set_state(a, r, auth, m_err.as_deref(), manual);
    tell(a, r, manual);
    if r.ok() && !auth && m_err.is_none() {
        a.sync.fails = 0;
        a.ui.invoke_sync_done();
    } else if !auth {
        back_off(&mut a.sync);
    }
}

/// The sync's state from the report, with a question when it stopped to ask.
fn set_state(a: &mut App, r: &Report, auth: bool, m_err: Option<&str>, manual: bool) {
    if let Some(c) = &r.clock {
        a.sync.error.clone_from(c);
        a.toast(
            t("Set this PC's clock: it is more than a day off, so tasks do not sync."),
            1,
            "",
        );
    } else if (r.halt.join || r.blocked.is_some()) && !a.confirm.is_empty() {
        // Another question is open: this one comes again at the next run.
        a.sync.error = r.blocked.clone().unwrap_or_default();
    } else if r.halt.join {
        a.sync.error = r.blocked.clone().unwrap_or_default();
        ask_join(a);
    } else if let (Some(b), true) = (&r.blocked, r.halt.can_allow) {
        a.sync.error.clone_from(b);
        let text = deletes_text(r, b);
        a.confirm = "sync-deletes".into();
        a.ui.set_confirm_title(t("Go on with the sync?").into());
        a.ui.set_confirm_text(text.into());
        a.ui.set_confirm_danger(true);
        a.ui.set_confirm_yes(false);
        a.ui.set_confirm_id("sync-deletes".into());
    } else if auth {
        a.sync.error = t("Google sign-in stopped working").to_string();
        a.toast(
            t("Sign in to Google again to keep syncing (Settings)."),
            1,
            "",
        );
    } else if let Some(e) = r.errors.first().map(String::as_str).or(m_err) {
        a.sync.error = e.to_string();
        // The mirror's own toast said it already.
        if manual && !r.errors.is_empty() {
            let msg = tf("Sync failed: {}", &[e]);
            a.toast(&msg, 1, "");
        }
    } else {
        a.sync.error.clear();
        a.sync.last_ok = now_ms();
    }
}

fn ask_join(a: &mut App) {
    let n = a.store.all_tasks().count();
    let email = a.sync.email.clone();
    a.confirm = "sync-join".into();
    a.ui.set_confirm_title(t("Join another Google account?").into());
    a.ui.set_confirm_text(
        tf(
            "This PC's {} tasks are joined with the Drive of {}.",
            &[&n.to_string(), &email],
        )
        .into(),
    );
    a.ui.set_confirm_danger(false);
    a.ui.set_confirm_yes(false);
    a.ui.set_confirm_id("sync-join".into());
}

/// What a sync kept aside, brought back or left alone, told.
fn tell(a: &mut App, r: &Report, manual: bool) {
    if !r.aside.is_empty() {
        a.sync.aside += r.aside.len();
        a.toast(
            t("Merged edits from two PCs; the other values are kept (Settings › Kept values)"),
            0,
            "",
        );
    }
    if !r.restored_lists.is_empty() {
        a.toast(t("A deleted list came back (edited on another PC)"), 0, "");
    }
    if !r.same_names.is_empty() && manual {
        let msg = tf(
            "Two lists have the same name: {}",
            &[&r.same_names.join(", ")],
        );
        a.toast(&msg, 0, "");
    }
    if !r.frozen.is_empty() && manual {
        let msg = tf(
            "{} files left alone (glasslet-cli todo sync status)",
            &[&r.frozen.len().to_string()],
        );
        a.toast(&msg, 1, "");
    }
    if let Some(w) = &r.clock_warn
        && manual
    {
        let msg = tf("Sync: {}", &[w]);
        a.toast(&msg, 0, "");
    }
}

/// A mirror's switch ended. False when none was being switched.
fn switched(app: &Shared, r: Result<(), String>) -> bool {
    let mut a = app.borrow_mut();
    let Some((who, on)) = a.sync.switching.take() else {
        return false;
    };
    match r {
        Ok(()) => {
            if who.is_empty() {
                a.sync.parts.gtasks = on;
                a.sync.gtasks_note.clear();
            }
            if on {
                a.sync.next = 0;
            }
        }
        Err(e) => {
            let msg = tf("Could not change it: {}", &[&e]);
            a.toast(&msg, 1, "");
        }
    }
    true
}

/// Google Tasks access was asked for (`who`: another account's).
fn tasks_on(app: &Shared, who: Option<String>, r: Result<(), String>) {
    let mut a = app.borrow_mut();
    a.sync.signing_in = false;
    a.sync.cancel = None;
    if was_cancelled(&r) {
        a.toast(t("Sign-in cancelled."), 0, "");
        return;
    }
    match (r, who) {
        (Ok(()), Some(email)) => {
            a.sync.next = 0;
            let msg = tf("{}'s Google Tasks lists will show here.", &[&email]);
            a.toast(&msg, 0, "");
        }
        (Ok(()), None) => {
            a.sync.parts.gtasks = true;
            a.sync.gtasks_note.clear();
            a.sync.next = 0;
            a.toast(t("Tasks will also show in Google Tasks."), 0, "");
        }
        (Err(e), _) => {
            let msg = tf("Google sign-in failed: {}", &[&e]);
            a.toast(&msg, 1, "");
        }
    }
}

/// The question before a stopped sync goes on: the many tasks to the
/// trash when that is the stop, else the stop's own words.
fn deletes_text(r: &Report, why: &str) -> String {
    if r.halt.trash_stop {
        tf(
            "This sync sends {} tasks to the trash.",
            &[&r.to_trash.to_string()],
        )
    } else {
        tf("The sync stopped to ask first: {}", &[why])
    }
}

/// A sign-in that ended because the person cancelled it (no error to show).
fn was_cancelled<T>(r: &Result<T, String>) -> bool {
    matches!(r, Err(e) if e.contains("cancelled"))
}

/// What the Google Tasks mirror did, told.
fn gtasks_finished(a: &mut App, m: &glasslet_todo_sync::gtasks::Report, manual: bool) {
    if let Some(off) = &m.off {
        a.sync.parts.gtasks = false;
        a.sync.gtasks_note.clone_from(off);
        a.toast(t("The Google Tasks mirror turned off: Google no longer accepts the sign-in (Settings)."), 1, "");
        return;
    }
    if m.aside > 0 {
        a.sync.aside += m.aside;
        a.toast(t("Edited here and in Google Tasks; this PC's values won, Google's are kept (Settings › Kept values)"), 0, "");
    }
    // Google lists taken in at the first import, joined by name with a list here: said once.
    let joined: Vec<&str> = m
        .lists_taken
        .iter()
        .filter(|(_, j)| *j)
        .map(|(t, _)| t.as_str())
        .collect();
    if !joined.is_empty() {
        let msg = tf(
            "Google Tasks lists joined with the lists of the same name here: {}",
            &[&joined.join(", ")],
        );
        a.toast(&msg, 0, "");
    }
    // Lists of one name folded into one, so Google Tasks has one list.
    if !m.lists_joined.is_empty() {
        let msg = tf(
            "Lists of the same name joined into one (Google Tasks): {}",
            &[&gtasks::joined_names(&m.lists_joined)],
        );
        a.toast(&msg, 0, "");
    }
    for n in &m.notes {
        let msg = tf("Google Tasks: {}", &[n]);
        a.toast(&msg, 0, "");
    }
    if let Some(b) = &m.blocked {
        a.sync.gtasks_note.clone_from(b);
        if a.confirm.is_empty() {
            a.confirm = "sync-deletes".into();
            a.ui.set_confirm_title(t("Go on with the sync?").into());
            a.ui.set_confirm_text(
                t("Many tasks were deleted in Google Tasks. Move them to the trash here too?")
                    .into(),
            );
            a.ui.set_confirm_danger(true);
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id("sync-deletes".into());
        }
    } else if let Some(e) = m.errors.first() {
        a.sync.gtasks_note.clone_from(e);
        if manual {
            let msg = tf("Google Tasks: {}", &[e]);
            a.toast(&msg, 1, "");
        }
    } else {
        a.sync.gtasks_note.clear();
        a.sync.gtasks_last = now_ms();
    }
    if m.pace == glasslet_todo_sync::gtasks::mirror::Pace::Soon {
        // A big first mirror goes on in steps without waiting three minutes
        // (not after a rate limit or the day's cap: those wait).
        a.sync.next = a.sync.next.min(now_ms() + 15_000);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_sign_in_is_no_error() {
        assert!(was_cancelled::<String>(&Err("cancelled".into())));
        assert!(!was_cancelled::<String>(&Err("Google refused".into())));
        assert!(!was_cancelled(&Ok("a@b.c".to_string())));
    }

    #[test]
    fn the_question_tells_the_stop_it_is() {
        let r = Report {
            to_trash: 1,
            blocked: Some(
                "this sync would delete 50 tasks for good (emptied on another PC)".into(),
            ),
            ..Report::default()
        };
        assert!(deletes_text(&r, r.blocked.as_deref().unwrap()).contains("50"));
        let r = Report {
            to_trash: 12,
            halt: glasslet_todo_sync::engine::Halt {
                trash_stop: true,
                ..Default::default()
            },
            ..Report::default()
        };
        assert!(deletes_text(&r, "").contains("12"));
    }
}
