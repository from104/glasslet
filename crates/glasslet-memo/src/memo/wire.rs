//! A memo window's callbacks.

use crate::MemoWindow;
use crate::app::{App, Shared};
use crate::board::dragging::{drop_end, drop_hint};
use crate::board::{board_area, board_paths};
use crate::lock::{on_memo_lock_answer, sealed_heading};
use crate::memo::create::new_memo;
use crate::memo::edit::{
    gutter, line_replace, line_start, live_key, live_relines, memo_command, source_offset,
    sync_src_lines,
};
use crate::memo::ops::{close_win, hide_memo, memo_menu, quit_if_nothing_shown, undo_trash};
use crate::memo::pane;
use crate::memo::save::{save_on_leave, save_win, save_win_as};
use crate::memo::window::{open_context_menu, wire_context_menu, with_win};
use crate::memo_ui::MemoUi;
use crate::platform::drag;
use crate::view;
use glasslet_memo_core::i18n::{t, tf};
use glasslet_memo_core::md;
use glasslet_num::{to_index, to_int};
use slint::{ComponentHandle, ModelRc};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

pub fn wire_memo(app: &Shared, ui: &MemoWindow, id: i32) {
    let weak = Rc::downgrade(app);
    wire_context_menu(app, ui, id);
    ui.on_edited({
        let weak = weak.clone();
        move |_text| on_memo_edited(&weak, id)
    });
    ui.on_move_by({
        let weak = weak.clone();
        move |dx, dy, first| {
            with_win(&weak, id, |a, i| {
                // On its board it stays inside the board.
                let path = &a.wins[i].path;
                let bounds = if board_paths(a).contains(path) {
                    board_area(a, glasslet_memo_core::store::parent_of(path))
                } else {
                    None
                };
                let w = &a.wins[i];
                let Some(mw) = w.ui.memo_window() else { return };
                w.mover.move_within(mw.window(), dx, dy, first, bounds);
                drop_hint(a, i);
            });
        }
    });
    ui.on_resize_by({
        let weak = weak.clone();
        move |ex, ey, dx, dy, first, mw, mh, xw, xh| {
            with_win(&weak, id, |a, i| {
                let path = &a.wins[i].path;
                let bounds = if board_paths(a).contains(path) {
                    board_area(a, glasslet_memo_core::store::parent_of(path))
                } else {
                    None
                };
                let w = &a.wins[i];
                let Some(m) = w.ui.memo_window() else { return };
                w.mover.resize_within(
                    m.window(),
                    drag::Resize {
                        edge: (ex, ey),
                        dx,
                        dy,
                        first,
                        bounds,
                        min: (mw, mh),
                        max: (xw, xh),
                    },
                );
            });
        }
    });
    ui.on_move_end({
        let weak = weak.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                drop_end(&app, id);
            }
        }
    });
    ui.on_new_memo({
        let weak = weak.clone();
        move || on_memo_new_memo(&weak, id)
    });
    ui.on_hide_memo({
        let weak = weak.clone();
        move || on_memo_hide_memo(&weak, id)
    });
    // A phone's long press on the words: the menu a right press opens.
    ui.on_long_press({
        let ui_weak = ui.as_weak();
        move |x, y| {
            if let Some(ui) = ui_weak.upgrade() {
                open_context_menu(&MemoUi::Window(ui), (f64::from(x), f64::from(y)));
            }
        }
    });
    ui.window().on_close_requested({
        let weak = weak.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                hide_memo(&app, id);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
    wire_edits(ui, &weak, id);
}

/// The memo's text, its menu and its questions.
fn wire_edits(ui: &MemoWindow, weak: &Weak<RefCell<App>>, id: i32) {
    ui.on_focus_changed({
        let weak = weak.clone();
        move |focused| on_memo_focus_changed(&weak, id, focused)
    });
    ui.on_row_geom({
        let weak = weak.clone();
        move |k, y, h| on_memo_row_geom(&weak, id, k, y, h)
    });
    ui.on_gutter({
        let weak = weak.clone();
        move |kind, y| on_memo_gutter(&weak, id, &kind, y)
    });
    ui.on_line_start({
        let weak = weak.clone();
        move |line, cursor| on_memo_line_start(&weak, id, line, cursor)
    });
    ui.on_edit_here({
        let weak = weak.clone();
        move |line, off| on_memo_edit_here(&weak, id, line, off)
    });
    ui.on_source_offset({
        let weak = weak.clone();
        move |line, off| on_memo_source_offset(&weak, id, line, off)
    });
    ui.on_line_edited({
        let weak = weak.clone();
        move |text| on_memo_line_edited(&weak, id, &text)
    });
    ui.on_line_key({
        let weak = weak.clone();
        move |key, anchor, cursor| on_memo_line_key(&weak, id, &key, anchor, cursor)
    });
    ui.on_alpha_chosen({
        let weak = weak.clone();
        move |alpha| on_memo_alpha_chosen(&weak, id, alpha)
    });
    ui.on_save_as({
        let weak = weak.clone();
        move |name| on_memo_save_as(&weak, id, &name)
    });
    ui.on_view_chosen({
        let weak = weak.clone();
        move |rendered| on_memo_view_chosen(&weak, id, rendered)
    });
    ui.on_render_now({
        let weak = weak.clone();
        move || on_memo_render_now(&weak, id)
    });
    ui.on_menu_chose({
        let weak = weak.clone();
        move |what| on_memo_menu_chose(&weak, id, &what)
    });
    ui.on_toggle_task({
        let weak = weak.clone();
        move |line| on_memo_toggle_task(&weak, id, line)
    });
    ui.on_open_link(|url| {
        let u = url.to_lowercase();
        if u.starts_with("http://") || u.starts_with("https://") || u.starts_with("mailto:") {
            crate::platform::open_url(&url);
        }
    });
    ui.on_command({
        let weak = weak.clone();
        move |cmd, anchor, cursor| on_memo_command(&weak, id, &cmd, anchor, cursor)
    });
    ui.on_undo_delete({
        let weak = weak.clone();
        move || on_memo_undo_delete(&weak, id)
    });
    ui.on_outside_choice({
        let weak = weak.clone();
        move |theirs| on_memo_outside_choice(&weak, id, theirs)
    });
    ui.on_lock_answer({
        let weak = weak.clone();
        move |what, a, b| on_memo_lock_answer(&weak, id, &what, &a, &b)
    });
}

pub fn on_memo_edited(weak: &Weak<RefCell<App>>, id: i32) {
    with_win(weak, id, |a, i| {
        a.wins[i].dirty = true;
        a.wins[i].edited_at = Instant::now();
        sync_src_lines(&a.wins[i].ui);
    });
}

pub fn on_memo_new_memo(weak: &Weak<RefCell<App>>, id: i32) {
    if let Some(app) = weak.upgrade() {
        let from = app
            .borrow()
            .win(id)
            .map(|i| app.borrow().wins[i].path.clone());
        new_memo(&app, from.as_deref(), None);
    }
}

pub fn on_memo_hide_memo(weak: &Weak<RefCell<App>>, id: i32) {
    if let Some(app) = weak.upgrade() {
        if !crate::platform::MOBILE {
            hide_memo(&app, id);
        } else if !pane::to_list(&app) {
            // Also a deleted memo that still shows its Undo.
            crate::list::show_list(&app, false);
        }
    }
}

pub fn on_memo_focus_changed(weak: &Weak<RefCell<App>>, id: i32, focused: bool) {
    let weak = weak.clone();
    // Leaving the window saves now (deferred: we may be inside a borrow).
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        if let Some(app) = weak.upgrade() {
            let i = app.borrow().win(id);
            if let Some(i) = i {
                if focused {
                    app.borrow_mut().pane.auto = false;
                }
                let ui = app.borrow().wins[i].ui.clone_strong();
                // Moving between lines of the live view hands the focus
                // from one row to the next: only a real leave counts.
                if !focused && !ui.invoke_is_focused() {
                    save_on_leave(&app, i);
                    // An empty memo keeps its line: coming back, the keys go
                    // in it again.
                    if !ui.get_source().trim().is_empty() {
                        ui.set_edit_line(-1);
                        live_relines(&ui);
                    }
                }
            }
        }
    });
}

pub fn on_memo_row_geom(weak: &Weak<RefCell<App>>, id: i32, k: i32, y: f32, h: f32) {
    with_win(weak, id, |a, i| {
        let rows = &mut a.wins[i].rows;
        let k = to_int::<usize>(k.max(0));
        if rows.len() <= k {
            rows.resize(k + 1, (0.0, 0.0));
        }
        rows[k] = (y, h);
        if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
            eprintln!("row {k}: y {y} h {h}");
        }
    });
}

pub fn on_memo_gutter(weak: &Weak<RefCell<App>>, id: i32, kind: &str, y: f32) {
    if let Some(app) = weak.upgrade() {
        if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
            let i = app.borrow().win(id);
            if let Some(i) = i {
                let a = app.borrow();
                eprintln!(
                    "gutter {kind} y {y} editor {} rows {} rows {:?}",
                    a.wins[i].ui.get_editor_h(),
                    a.wins[i].ui.get_rows_h(),
                    a.wins[i].rows
                );
            }
        }
        gutter(&app, id, kind, y);
    }
}

pub fn on_memo_line_start(weak: &Weak<RefCell<App>>, id: i32, line: i32, cursor: i32) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    if let Some(i) = i {
        let ui = app.borrow().wins[i].ui.clone_strong();
        if !ui.get_read_only() {
            line_start(&ui, line, cursor);
        }
    }
}

pub fn on_memo_edit_here(weak: &Weak<RefCell<App>>, id: i32, line: i32, off: i32) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    if let Some(i) = i {
        let ui = app.borrow().wins[i].ui.clone_strong();
        if ui.get_read_only() {
            return;
        }
        let at = source_offset(&ui, line, off);
        if ui.get_view_mode() == "live" {
            let src = ui.get_source().to_string();
            let start = md::source_line_span(&src, to_int::<usize>(line.max(0))).0;
            line_start(
                &ui,
                line,
                if off < 0 {
                    -1
                } else {
                    to_int::<i32>(at - start)
                },
            );
        } else {
            ui.invoke_focus_editor();
            ui.invoke_select(to_int::<i32>(at), to_int::<i32>(at));
        }
    }
}

pub fn on_memo_source_offset(weak: &Weak<RefCell<App>>, id: i32, line: i32, off: i32) -> i32 {
    let Some(app) = weak.upgrade() else { return 0 };
    let i = app.borrow().win(id);
    let Some(i) = i else { return 0 };
    let ui = app.borrow().wins[i].ui.clone_strong();
    to_int::<i32>(source_offset(&ui, line, off))
}

pub fn on_memo_line_edited(weak: &Weak<RefCell<App>>, id: i32, text: &str) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let ui = app.borrow().wins[i].ui.clone_strong();
    let l = ui.get_edit_line();
    if l < 0 {
        return;
    }
    if text.contains('\n') {
        // A paste of several lines: they become lines.
        let t = text.replace("\r\n", "\n");
        let len = t.len();
        line_replace(&app, id, &ui, to_index(l), 1, &t, len);
        return;
    }
    let src = md::replace_lines(&ui.get_source(), to_index(l), 1, &[text]);
    ui.set_source(src.into());
    let mut a = app.borrow_mut();
    a.wins[i].dirty = true;
    a.wins[i].edited_at = Instant::now();
}

pub fn on_memo_line_key(
    weak: &Weak<RefCell<App>>,
    id: i32,
    key: &str,
    anchor: i32,
    cursor: i32,
) -> bool {
    let Some(app) = weak.upgrade() else {
        return false;
    };
    live_key(
        &app,
        id,
        key,
        to_int::<usize>(anchor.max(0)),
        to_int::<usize>(cursor.max(0)),
    )
}

pub fn on_memo_alpha_chosen(weak: &Weak<RefCell<App>>, id: i32, alpha: f32) {
    with_win(weak, id, |a, i| {
        let path = a.wins[i].path.clone();
        a.prefs.memos.entry(path).or_default().alpha = Some(f64::from(alpha));
        a.save_prefs();
    });
}

pub fn on_memo_save_as(weak: &Weak<RefCell<App>>, id: i32, name: &str) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    save_win(&app, i);
    let (ui, path) = {
        let a = app.borrow();
        (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
    };
    let dir = glasslet_shell::paths::export_dir();
    let r = app
        .borrow_mut()
        .store
        .save_as(&path, &dir, name, t("Untitled"));
    if let Ok(f) = r {
        ui.set_notice_ok(true);
        ui.set_notice(tf("Saved as {}", &[&f.display().to_string()]).into());
    } else {
        ui.set_notice_ok(false);
        ui.set_notice(t("Could not save the copy.").into());
    }
    // The note goes after a while (a failure stays a little longer).
    let weak = ui.as_weak();
    let shown = ui.get_notice();
    let wait = if ui.get_notice_ok() { 5 } else { 10 };
    slint::Timer::single_shot(Duration::from_secs(wait), move || {
        if let Some(ui) = weak.upgrade()
            && ui.get_notice() == shown
        {
            ui.set_notice("".into());
            ui.set_notice_ok(false);
        }
    });
}

pub fn on_memo_view_chosen(weak: &Weak<RefCell<App>>, id: i32, rendered: bool) {
    with_win(weak, id, |a, i| {
        let path = a.wins[i].path.clone();
        let _ = a.store.update_card(&path, |c| {
            c.view = if rendered { "render" } else { "source" }.into();
        });
    });
}

pub fn on_memo_render_now(weak: &Weak<RefCell<App>>, id: i32) {
    with_win(weak, id, |a, i| {
        live_relines(&a.wins[i].ui);
    });
}

pub fn on_memo_menu_chose(weak: &Weak<RefCell<App>>, id: i32, what: &str) {
    if let Some(app) = weak.upgrade() {
        memo_menu(&app, id, what);
    }
}

pub fn on_memo_toggle_task(weak: &Weak<RefCell<App>>, id: i32, line: i32) {
    if let Some(app) = weak.upgrade() {
        let i = app.borrow().win(id);
        if let Some(i) = i {
            let ui = app.borrow().wins[i].ui.clone_strong();
            if let Some(new) = md::toggle_task(&ui.get_source(), to_index(line)) {
                ui.set_source(new.clone().into());
                live_relines(&ui);
                app.borrow_mut().wins[i].dirty = true;
                save_win(&app, i);
            }
        }
    }
}

pub fn on_memo_command(
    weak: &Weak<RefCell<App>>,
    id: i32,
    cmd: &str,
    anchor: i32,
    cursor: i32,
) -> bool {
    let Some(app) = weak.upgrade() else {
        return false;
    };
    memo_command(
        &app,
        id,
        cmd,
        to_int::<usize>(anchor.max(0)),
        to_int::<usize>(cursor.max(0)),
    )
}

pub fn on_memo_undo_delete(weak: &Weak<RefCell<App>>, id: i32) {
    let Some(app) = weak.upgrade() else { return };
    let tr = app
        .borrow()
        .win(id)
        .and_then(|i| app.borrow().wins[i].deleted.as_ref().map(|d| d.1.clone()));
    if let Some(tr) = tr {
        undo_trash(&app, &tr);
    }
}

pub fn on_memo_outside_choice(weak: &Weak<RefCell<App>>, id: i32, theirs: bool) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let ui = app.borrow().wins[i].ui.clone_strong();
    ui.set_outside_change(false);
    if theirs {
        // From the disk itself: the store may not have looked yet.
        let path = app.borrow().wins[i].path.clone();
        let theirs = {
            let mut a = app.borrow_mut();
            a.store.reload(&path);
            a.shown_text(&path)
        };
        // Locked elsewhere while the lock is shut here: hidden again.
        if let Some((_, true)) = theirs {
            ui.set_source("".into());
            ui.set_edit_line(-1);
            ui.set_lines(ModelRc::default());
            ui.set_locked(true);
            ui.set_read_only(true);
            ui.set_lock_ask(sealed_heading(&app.borrow(), &path), "".into());
            ui.set_lock_stage(1);
            let mut a = app.borrow_mut();
            a.wins[i].dirty = false;
            a.wins[i].held = false;
            return;
        }
        let locked = app.borrow().store.get(&path).is_some_and(|m| m.locked);
        ui.set_locked(locked);
        let theirs = theirs.map(|(t, _)| t);
        let Some(text) = theirs else {
            // Deleted outside, and that is what the user takes.
            let id = app.borrow().wins[i].id;
            app.borrow_mut().prefs.memos.remove(&path);
            close_win(&app, id);
            quit_if_nothing_shown(&app);
            return;
        };
        ui.set_source(text.clone().into());
        ui.set_edit_line(-1);
        ui.set_lines(view::md_lines(&text, ui.get_tint().accent, 400));
        sync_src_lines(&ui);
        let mut a = app.borrow_mut();
        a.wins[i].dirty = false;
        a.wins[i].held = false;
        a.stale.list = true;
    } else {
        app.borrow_mut().wins[i].dirty = true;
        save_win_as(&app, i, true, false);
        // Its file was gone (deleted outside): the store knows it again.
        app.borrow_mut().stale.list = true;
    }
}
