//! Saving memos and remembering window places.

use crate::app::{App, MonitorPlace, Pos, SAVE_AFTER, Shared, Size};
use crate::lock::win_title;
use crate::platform;
use glasslet_memo_core::i18n::t;
use glasslet_memo_core::prefs::Geometry;
use slint::ComponentHandle;
use std::time::{Duration, Instant};

/// The pause in typing came (every tick, `due`: the windows to save): one
/// memo is written on the writing thread, so a busy disk never holds up the
/// typing. The window stays dirty until the text is on the disk. Whatever
/// else saves, moves, locks or closes a memo waits for the write first.
pub fn autosave(app: &Shared, due: &[usize]) {
    if take_saved(app, false) {
        return;
    }
    let Some(i) = due.iter().copied().find(|&i| {
        let w = &app.borrow().wins[i];
        w.dirty && !w.held && w.deleted.is_none() && w.edited_at.elapsed() >= SAVE_AFTER
    }) else {
        return;
    };
    let mut a = app.borrow_mut();
    let path = a.wins[i].path.clone();
    let text = a.wins[i].ui.get_source().to_string();
    if a.store.get(&path).is_none() {
        drop(a);
        save_win(app, i);
        return;
    }
    match a.store.write_later(&path, &text) {
        Ok(()) => a.saving = text,
        Err(e) => saved(&mut a, i, &text, &Err(e)),
    }
}

/// The keyboard left the window, which stays: its autosave comes now. Behind
/// another one still running, at a next tick.
pub fn save_on_leave(app: &Shared, i: usize) {
    if let Some(past) = Instant::now().checked_sub(SAVE_AFTER)
        && !app.borrow().wins[i].failed
    {
        app.borrow_mut().wins[i].edited_at = past;
    }
    autosave(app, &[i]);
}

/// Take in the autosave that ended (`wait`: once it did). True while it runs.
fn take_saved(app: &Shared, wait: bool) -> bool {
    let mut a = app.borrow_mut();
    if wait {
        a.store.settle();
    }
    let Some((path, wrote)) = a.store.saved() else {
        return a.store.saving();
    };
    let text = std::mem::take(&mut a.saving);
    if let Some(i) = a.win_of(&path) {
        saved(&mut a, i, &text, &wrote);
    }
    false
}

/// What came of writing a window's `text`.
fn saved(a: &mut App, i: usize, text: &str, wrote: &std::io::Result<bool>) {
    let ui = a.wins[i].ui.clone_strong();
    match wrote {
        Ok(true) => {}
        Ok(false) => {
            a.wins[i].held = true;
            ui.set_outside_change(true);
            return;
        }
        Err(_) => {
            a.wins[i].edited_at = Instant::now() + Duration::from_secs(3);
            if !a.wins[i].failed {
                a.wins[i].failed = true;
                ui.set_notice(t("Could not save. Trying again…").into());
                a.toast(t("Could not save the memo."), 1, "");
            }
            return;
        }
    }
    a.wins[i].held = false;
    // Typed in meanwhile: still to be saved.
    a.wins[i].dirty = ui.get_source() != text;
    if a.wins[i].failed {
        a.wins[i].failed = false;
        ui.set_notice("".into());
    }
    ui.set_memo_title(win_title(ui.get_locked(), a.prefs.lock.hide_titles, text).into());
    a.stale.list = true;
    a.stale.board = true;
}

/// Save a window's memo if it changed (the file keeps its name).
/// A file someone else changed since we last saw it is not overwritten:
/// the window asks first (Keep mine / Load theirs).
pub fn save_win(app: &Shared, i: usize) {
    save_win_as(app, i, false, false);
}

/// Save, and rename the file after its title: when the window is left or
/// hidden, not while the title is being typed (each rename is a sync event).
pub fn save_and_name(app: &Shared, i: usize) {
    save_win_as(app, i, false, true);
}

pub fn save_win_as(app: &Shared, i: usize, force: bool, rename: bool) {
    take_saved(app, true);
    let mut a = app.borrow_mut();
    if a.wins[i].deleted.is_some() || (a.wins[i].held && !force) {
        return;
    }
    let ui = a.wins[i].ui.clone_strong();
    let path = a.wins[i].path.clone();
    if a.wins[i].dirty {
        let text = ui.get_source().to_string();
        if !force && a.store.changed_on_disk(&path) {
            a.wins[i].held = true;
            ui.set_outside_change(true);
            return;
        }
        // Clean only once it is on disk: a failed save is tried again. The
        // check is made again under the write lock (a sync may have written
        // the file since the check above).
        // A locked memo's window whose file went: written locked again.
        let gone_locked = ui.get_locked() && a.store.get(&path).is_none();
        let wrote = if gone_locked {
            a.store.write_sealed(&path, &text).map(|()| true)
        } else if force {
            a.store.write(&path, &text).map(|()| true)
        } else {
            a.store.write_checked(&path, &text)
        };
        saved(&mut a, i, &text, &wrote);
    }
    // Memos have no names (files are ids, 기현님 2026-11-29): nothing to
    // rename. "Save as" makes a named copy instead.
    let _ = (rename, path);
}

/// Start again after this run ends (a new data folder).
pub static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn restart(app: &Shared) {
    save_all(app);
    RESTART.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = slint::quit_event_loop();
}

pub fn save_all(app: &Shared) {
    take_saved(app, true);
    let n = app.borrow().wins.len();
    for i in 0..n {
        save_and_name(app, i);
    }
    remember_geometry(app);
}

/// A board window's folder, size and place.
type Placed = (String, Size, Option<Pos>);

/// Note where each window is (memos, list, board).
pub fn remember_geometry(app: &Shared) {
    // A phone has one full-screen window: no places or sizes to keep.
    if platform::MOBILE {
        return;
    }
    let mut a = app.borrow_mut();
    let mut changed = false;
    let geo: Vec<(String, Size, Option<Pos>, Option<MonitorPlace>)> = a
        .wins
        .iter()
        .filter_map(|w| {
            w.ui.memo_window()
                .filter(|m| m.window().is_visible() && w.deleted.is_none())
                .map(|m| (w, m))
        })
        .filter_map(|(w, m)| {
            // Maximized or minimized: the last normal place stays.
            let (s, p) = crate::platform::window::normal_geometry(m.window())?;
            Some((
                w.path.clone(),
                s,
                p,
                crate::platform::window::monitor_place(m.window()),
            ))
        })
        .collect();
    for (path, size, pos, mon) in geo {
        let e = a.prefs.memos.entry(path).or_default();
        let pos = pos.or(e.pos);
        let mon = mon.or_else(|| e.monitor.clone());
        // Rounded as saved, so an unmoved window writes nothing.
        let mon = mon.map(|(n, (x, y))| (n, (x.round(), y.round())));
        if e.size != Some(size) || e.pos != pos || e.monitor != mon {
            e.size = Some(size);
            e.pos = pos;
            e.monitor = mon;
            changed = true;
        }
    }
    if a.list.window().is_visible()
        && let Some((s, p)) = crate::platform::window::normal_geometry(a.list.window())
    {
        let g = Geometry {
            size: Some(s),
            pos: p.or(a.prefs.list.pos),
        };
        if g != a.prefs.list {
            a.prefs.list = g;
            changed = true;
        }
    }
    let shown: Vec<Placed> = a
        .boards
        .iter()
        .filter(|b| b.ui.window().is_visible())
        .map(|b| {
            // The title bar button shows the window manager's state.
            let w = b.ui.window();
            b.ui.set_is_max(w.is_maximized());
            let _ = b.big.sync(w);
            let (s, p) = b.big.normal_geometry(w);
            (b.folder.clone(), s, p)
        })
        .collect();
    for (folder, s, p) in shown {
        let e = a.prefs.boards.entry(folder).or_default();
        let g = Geometry {
            size: Some(s),
            pos: p.or(e.geom.pos),
        };
        if g != e.geom {
            e.geom = g;
            changed = true;
        }
    }
    if changed {
        a.save_prefs();
    }
}
