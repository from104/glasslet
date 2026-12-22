//! Saving memos and remembering window places.

use crate::app::{MonitorPlace, Pos, Shared, Size};
use crate::lock::win_title;
use crate::platform;
use glasslet_memo_core::i18n::t;
use glasslet_memo_core::prefs::Geometry;
use slint::ComponentHandle;
use std::time::{Duration, Instant};

/// Save a window's memo if it changed (autosave: the file keeps its name).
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
        if matches!(wrote, Ok(false)) {
            a.wins[i].held = true;
            ui.set_outside_change(true);
            return;
        }
        if wrote.is_err() {
            a.wins[i].edited_at = Instant::now() + Duration::from_secs(3);
            if !a.wins[i].failed {
                a.wins[i].failed = true;
                ui.set_notice(t("Could not save. Trying again…").into());
                a.toast(t("Could not save the memo."), 1, "");
            }
            return;
        }
        a.wins[i].held = false;
        a.wins[i].dirty = false;
        if a.wins[i].failed {
            a.wins[i].failed = false;
            ui.set_notice("".into());
        }
        ui.set_memo_title(win_title(ui.get_locked(), a.prefs.hide_locked_titles, &text).into());
        a.stale.list = true;
        a.stale.board = true;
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
        .map(|(w, m)| {
            let (s, p) = crate::platform::window::geometry(m.window());
            (
                w.path.clone(),
                s,
                p,
                crate::platform::window::monitor_place(m.window()),
            )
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
    if a.list.window().is_visible() {
        let (s, p) = crate::platform::window::geometry(a.list.window());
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
