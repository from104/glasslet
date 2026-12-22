//! Changes made to the md files outside the app.

use crate::app::Shared;
use crate::lock::{lock_strays, sealed_heading, win_title};
use crate::memo::edit::sync_src_lines;
use crate::{remind, sync, view};
use glasslet_memo_core::store::Change;
use std::time::Instant;

/// The folder changed outside the app (an editor, a sync, the CLI): take
/// it in. A file renamed outside keeps its window (same text, gone + new).
pub fn apply_scan(app: &Shared, started: Instant, listing: glasslet_memo_core::store::Listing) {
    let boards_changed = app.borrow_mut().store.reload_changed_boards();
    let changes = app.borrow_mut().store.apply_if_fresh(started, listing);
    if boards_changed || !changes.is_empty() {
        sync::outside_change(app);
    }
    if changes.is_empty() {
        if boards_changed {
            let mut a = app.borrow_mut();
            a.stale.list = true;
            a.stale.board = true;
            drop(a);
            // A board locked elsewhere: its plain memos lock here.
            lock_strays(app);
        }
        return;
    }
    for c in &changes {
        match c {
            Change::Added(_) => {}
            // Renamed or moved outside: the window and its place follow.
            Change::Renamed(from, to) => {
                let mut a = app.borrow_mut();
                a.prefs.rename(from, to);
                remind::moved(from, to);
                a.prepared.remove(from);
                if let Some(i) = a.win_of(from) {
                    a.wins[i].path.clone_from(to);
                }
            }
            Change::Changed(p) => {
                let i = app.borrow().win_of(p);
                if let Some(i) = i {
                    let (ui, dirty) = {
                        let a = app.borrow();
                        (a.wins[i].ui.clone_strong(), a.wins[i].dirty)
                    };
                    let (text, sealed, locked) = {
                        let mut a = app.borrow_mut();
                        let locked = a.store.get(p).is_some_and(|m| m.locked);
                        let (text, sealed) = a.shown_text(p).unwrap_or_default();
                        (text, sealed, locked)
                    };
                    ui.set_locked(locked);
                    // Locked elsewhere while the lock is shut here: hidden.
                    if sealed && !dirty {
                        ui.set_lock_ask(sealed_heading(&app.borrow(), p), "".into());
                        ui.set_lock_stage(1);
                        ui.set_read_only(true);
                    }
                    // Unlocked elsewhere: the question goes, the text shows.
                    let asked =
                        app.borrow().lock.ask.is_some_and(|(w, _)| {
                            app.borrow().wins.get(i).is_some_and(|x| x.id == w)
                        });
                    if !locked && !sealed && ui.get_lock_stage() == 1 && !asked {
                        let lossy = app.borrow().store.get(p).is_some_and(|m| m.lossy);
                        ui.set_lock_stage(0);
                        ui.set_lock_can_cancel(false);
                        ui.set_read_only(lossy);
                    }
                    if text == ui.get_source().as_str() {
                        continue;
                    }
                    if dirty {
                        ui.set_outside_change(true);
                        app.borrow_mut().wins[i].held = true;
                    } else {
                        ui.set_source(text.clone().into());
                        ui.set_edit_line(-1);
                        ui.set_lines(view::md_lines(&text, ui.get_tint().accent, 400));
                        sync_src_lines(&ui);
                        let hide = app.borrow().prefs.hide_locked_titles;
                        ui.set_memo_title(win_title(ui.get_locked(), hide, &text).into());
                    }
                }
            }
            // Deleted outside. A window on the desktop never just goes: it
            // asks (Keep mine writes it back, Load theirs closes it).
            Change::Removed(p) => {
                let open = app.borrow().win_of(p);
                let mut a = app.borrow_mut();
                a.prepared.remove(p);
                match open {
                    Some(i) if a.wins[i].ui.is_visible() || a.wins[i].dirty => {
                        a.wins[i].held = true;
                        a.wins[i].dirty = true;
                        a.wins[i].ui.set_outside_change(true);
                    }
                    Some(i) => {
                        let w = a.wins.remove(i);
                        let _ = w.ui.hide();
                        w.ui.forget();
                        a.prefs.memos.remove(p);
                    }
                    None => {
                        a.prefs.memos.remove(p);
                    }
                }
            }
        }
    }
    // Plain memos synced into a locked board lock while the lock is open.
    lock_strays(app);
    let mut a = app.borrow_mut();
    a.save_prefs();
    a.stale.list = true;
    a.stale.board = true;
}
