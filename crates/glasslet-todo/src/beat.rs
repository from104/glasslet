//! The once-a-second beat: files and settings changed outside, midnight,
//! a phone's reminders.

use std::path::PathBuf;

use glasslet_todo_core::Due;
use slint::ComponentHandle;

use crate::act::check;
use crate::app::{Shared, now_ms, ui_words, words};
use crate::detail::flush_detail;
use crate::i18n::tf;
use crate::inbox::{inbox, open_task, to_front};
use crate::ops::retry;
use crate::quick_add::quick_edited;
use crate::settings::Settings;
use crate::{UiTxt, pages, platform, sync, tree_ui, view};

/// Files changed outside: what was typed is written first, then all is read again.
pub fn reload_if_changed(app: &Shared) {
    let changed = app.borrow().store.changed_outside();
    if !changed {
        return;
    }
    flush_detail(app);
    // The row edit or new row is written before the reload (agy 2차 #9).
    tree_ui::flush_inline(app);
    app.borrow_mut().store.reload();
    tell_conflicts(app);
    view::refresh(app);
    view::fill_detail(app);
    if app.borrow().ui.get_page() == "trash" {
        pages::trash_rows(app);
    }
}

/// A toast for sync conflict copies not told yet (at start and when one
/// arrives while running, CONTRACT §10.1).
pub fn tell_conflicts(app: &Shared) {
    let names: Vec<String> = {
        let mut a = app.borrow_mut();
        let new: Vec<(Option<String>, PathBuf)> = a
            .store
            .conflicts
            .iter()
            .filter(|c| !a.told_conflicts.contains(&c.file))
            .map(|c| (c.list.clone(), c.file.clone()))
            .collect();
        let mut n = Vec::new();
        for (l, f) in new {
            n.push(view::conflict_name(&a, l.as_deref(), &f));
            a.told_conflicts.insert(f);
        }
        n.dedup();
        n
    };
    if !names.is_empty() {
        app.borrow_mut().toast(
            &tf("Sync conflict in {} (marked !)", &[&names.join(", ")]),
            2,
            "",
        );
    }
}

/// Settings another PC (through the sync) or program changed: shown at once.
fn absorb_settings(app: &Shared) {
    let Some(text) = app.borrow_mut().settings_file.changed() else {
        return;
    };
    let new = Settings::parse(&text);
    {
        let mut a = app.borrow_mut();
        if new == a.settings {
            return;
        }
        let old = std::mem::replace(&mut a.settings, new);
        if old.lang != a.settings.lang {
            let l = crate::i18n::set_lang(&a.settings.lang);
            let _ = slint::select_bundled_translation(l);
            ui_words(&a.ui.global::<UiTxt>());
        }
        if old.motion != a.settings.motion {
            a.ui.set_motion(a.settings.motion);
            glasslet_shell::shown::set_animations(a.settings.motion);
        }
    }
    words(app);
    if app.borrow().ui.get_page() == "settings" {
        pages::settings_rows(app);
    }
    view::refresh(app);
}

/// Once a second: the inbox, a retry, files changed outside, midnight.
pub fn beat(app: &Shared) {
    inbox(app);
    phone_reminders(app);
    absorb_settings(app);
    let due_retry = {
        let a = app.borrow();
        !a.pending.is_empty() && now_ms() >= a.retry_at
    };
    if due_retry {
        retry(app);
    }
    reload_if_changed(app);
    let d = view::today(&app.borrow());
    if d == app.borrow().last_day {
        // A timed due passed while open: it is overdue now (§16).
        let now = now_ms();
        let passed = {
            let a = app.borrow();
            let prev = a.last_beat;
            a.store
                .lists
                .iter()
                .flat_map(|e| e.list.items.iter())
                .any(|t0| {
                    !t0.done
                        && t0.due.is_some_and(|d| {
                            d.time.is_some()
                                && !d.overdue(prev, &a.store.zone)
                                && d.overdue(now, &a.store.zone)
                        })
                })
        };
        if passed {
            view::refresh(app);
            view::fill_detail(app);
        }
    } else {
        app.borrow_mut().last_day = d;
        view::refresh(app);
        view::fill_detail(app);
        // Quick add's "Today" chip is a new day too.
        let qt = app.borrow().ui.get_quick_text();
        quick_edited(app, &qt);
    }
    app.borrow_mut().last_beat = now_ms();
    sync::tick(app);
}

/// Phone: taps and Done presses on reminder notices (written down by
/// Android even while the app was closed), then the next reminders handed
/// to Android again if they changed (platform.rs). Nothing on a desktop.
pub fn phone_reminders(app: &Shared) {
    if !platform::MOBILE {
        return;
    }
    for (kind, occ) in platform::reminder_events() {
        match kind.as_str() {
            "open" => {
                to_front(app);
                open_task(app, &occ);
            }
            "done" => {
                // Only the occurrence the notice was for, while still open.
                let (id, d) = glasslet_shell::id::split(&occ);
                let (id, due) = (id.to_string(), d.and_then(Due::parse));
                let open = app
                    .borrow()
                    .store
                    .get(&id)
                    .is_some_and(|t0| !t0.done && (due.is_none() || t0.due == due));
                if open {
                    check(app, &id);
                }
            }
            _ => {}
        }
    }
    let a = app.borrow();
    platform::post_reminders(&a.store, now_ms());
}
