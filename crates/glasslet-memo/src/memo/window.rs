//! A memo's window: opening, making and showing it.

use crate::app::{App, Left, Shared, Win};
use crate::board::basket::set_baskets;
use crate::board::open_board;
use crate::list::show_list;
use crate::lock::bio::bio_offer;
use crate::lock::{sealed_heading, win_title};
use crate::look::{look_into, tint_names, ui_words, with_keys};
use crate::memo::edit::keys_moved;
use crate::memo::edit::{line_start, sync_src_lines};
use crate::memo::ops::close_win;
use crate::memo::wire::wire_memo;
use crate::memo_ui::MemoUi;
use crate::platform::drag::{self, Mover};
use crate::remind::refresh_reminds;
use crate::{Look, MemoWindow, MenuEntry, UiTxt};
use crate::{platform, view};
use glasslet_memo_core::WinState;
use glasslet_memo_core::i18n::t;
use glasslet_num::{to_f32, to_int};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// Show a memo in its place: on the desktop where it was, or on its board
/// (the board opens, docs/MEMO-BOARD.md). It counts as shown from now on.
pub fn open_memo(app: &Shared, path: &str, focus: bool) {
    {
        let mut a = app.borrow_mut();
        a.prefs.memos.entry(path.to_string()).or_default().state = WinState::Float;
        a.save_prefs();
        a.stale.list = true;
        // Its board's count of hidden memos.
        a.stale.board = true;
    }
    let folder = glasslet_memo_core::store::parent_of(path).to_string();
    // A board lays memo windows out on the desktop; a phone opens the memo
    // itself (the list groups memos by board).
    if !folder.is_empty() && !platform::MOBILE {
        open_board(app, &folder, Some(path));
        if focus {
            let ui = app
                .borrow()
                .win_of(path)
                .map(|i| app.borrow().wins[i].ui.clone_strong());
            if let Some(ui) = ui {
                ready_to_type(&ui);
            }
        }
        return;
    }
    // Out of a board just now: its frame goes, a window comes.
    let frame = app
        .borrow()
        .win_of(path)
        .filter(|&i| app.borrow().wins[i].ui.memo_window().is_none())
        .map(|i| app.borrow().wins[i].id);
    if let Some(id) = frame {
        close_win(app, id);
    }
    let existing = app.borrow().win_of(path);
    let idx = match existing {
        Some(i) => i,
        None => match make_win(app, path) {
            Some(i) => i,
            None => return,
        },
    };
    // A phone opens a locked memo by its own lock at once.
    if platform::MOBILE && focus {
        let id = app.borrow().wins[idx].id;
        bio_offer(app, id);
    }
    let a = app.borrow();
    let state = a.prefs.memos.get(path).cloned().unwrap_or_default();
    let (pos, on_top, monitor) = (state.pos, state.on_top, state.monitor);
    let Some(ui) = a.wins[idx]
        .ui
        .memo_window()
        .map(slint::ComponentHandle::clone_strong)
    else {
        return;
    };
    // A phone shares one window among all: "visible" says nothing there.
    let was = ui.window().is_visible() && !platform::MOBILE;
    drop(a);
    if !was {
        // Created where it was (no jump from the system's place), checked
        // again against the monitors once it shows.
        crate::platform::window::restore_place(
            ui.window(),
            pos,
            monitor.as_ref().map(|(n, p)| (n.as_str(), *p)),
        );
        let _ = ui.show();
        when_ready(&ui, move |ui| {
            let mon = monitor.as_ref().map(|(n, p)| (n.as_str(), *p));
            crate::platform::window::restore_place(ui.window(), pos, mon);
            apply_on_top(ui.window(), on_top);
            ui.set_app_resize(drag::app_resizes(ui.window()));
            after_show(ui);
        });
    }
    if focus {
        bring_to_front(ui.window());
        ready_to_type(&MemoUi::Window(ui));
    }
    refresh_reminds(app, idx);
}

/// Open a memo asked for from outside (a reminder's Open): only a path in
/// the data folder that exists; else the list.
pub fn open_from_outside(app: &Shared, id: &str) {
    let known = glasslet_memo_core::store::is_safe(id) && app.borrow().store.get(id).is_some();
    if known {
        open_memo(app, id, true);
    } else {
        show_list(app, false);
    }
}

/// Live view: it opens rendered; an empty memo starts on its first line.
/// Other views: the source editor, ready to type.
pub fn ready_to_type(ui: &MemoUi) {
    if ui.get_view_mode() == "live" && !ui.get_read_only() {
        if ui.get_source().trim().is_empty() {
            line_start(ui, 0, 0);
        } else {
            ui.invoke_focus_keys();
        }
    } else {
        ui.invoke_focus_editor();
    }
}

/// Run `f` once the platform window exists (Slint makes it lazily, after
/// `show()`, from the event loop), trying every frame for a second.
pub fn when_ready<C: ComponentHandle + 'static>(ui: &C, f: impl FnOnce(&C) + 'static) {
    if crate::platform::native::exists(ui.window()) {
        f(ui);
        return;
    }
    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    let weak = ui.as_weak();
    let mut f = Some(f);
    let mut tries = 0;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            tries += 1;
            let Some(ui) = weak.upgrade() else {
                keep.stop();
                return;
            };
            if crate::platform::native::exists(ui.window()) || tries > 60 {
                if let Some(f) = f.take() {
                    f(&ui);
                }
                keep.stop();
            }
        },
    );
}

/// The glass window's requests once it exists: KDE's blur behind it, and
/// keeping its pixels while it is resized on X11 (no blink).
pub fn after_show<C: ComponentHandle + 'static>(ui: &C) {
    let w = ui.window();
    crate::platform::window::kde_blur_behind(w);
    crate::platform::window::x11_keep_contents(w);
    // Windows: animations keep running while an edge is dragged.
    #[cfg(windows)]
    {
        let weak = ui.as_weak();
        crate::platform::window::live_resize::install(w, move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().request_redraw();
            }
        });
    }
}

pub fn bring_to_front(w: &slint::Window) {
    w.set_minimized(false);
    crate::platform::native::focus(w);
}

pub fn apply_on_top(w: &slint::Window, on: bool) {
    crate::platform::native::set_on_top(w, on);
}

fn make_win(app: &Shared, path: &str) -> Option<usize> {
    let ui = MemoWindow::new().ok()?;
    ui.set_mobile(platform::MOBILE);
    ui_words(&ui.global::<UiTxt>());
    look_into(&ui.global::<Look>());
    let id;
    {
        let mut a = app.borrow_mut();
        a.next_id += 1;
        id = a.next_id;
        let memo = a.store.get(path)?.clone();
        let (text, sealed) = a.shown_text(path)?;
        let card = a.store.card(path);
        let tint_name = card
            .as_ref()
            .map_or(glasslet_memo_core::DEFAULT_TINT, |c| c.tint.as_str())
            .to_string();
        let tint = a.tint_of(&tint_name);
        ui.set_win_id(id);
        ui.set_locked(memo.locked);
        ui.set_lock_bio(a.bio.on);
        if sealed {
            ui.set_lock_heading(sealed_heading(&a, path));
        }
        ui.set_lock_stage(i32::from(sealed));
        ui.set_memo_tints(a.memo_tints.clone());
        ui.set_tint_names(tint_names());
        ui.set_tint_pick(
            glasslet_memo_core::TINTS
                .iter()
                .position(|t| *t == tint_name)
                .map_or(-1, to_int::<i32>),
        );
        ui.set_lines(view::md_lines(&text, tint.accent, 400));
        ui.set_tint(tint);
        ui.set_source(text.into());
        sync_src_lines(&MemoUi::Window(ui.clone_strong()));
        ui.set_memo_title(win_title(memo.locked, a.prefs.lock.hide_titles, &memo.title()).into());
        ui.set_read_only(memo.lossy || sealed);
        if memo.lossy {
            // Say why it cannot be edited (× closes the note).
            ui.set_notice(t("Read only: this file is not plain UTF-8 text, and saving it here could damage it.").into());
        }
        ui.set_conflict(memo.conflict);
        ui.set_motion(a.prefs.motion);
        glasslet_shell::shown::set_animations(a.prefs.motion);
        ui.set_view_mode(a.prefs.view.clone().into());
        ui.set_rendered(
            card.as_ref().is_some_and(|c| c.view == "render")
                || a.prefs.view == "render"
                || a.prefs.view == "live",
        );
        let p = a.prefs.memos.get(path).cloned().unwrap_or_default();
        ui.set_on_top(p.on_top);
        if let Some(alpha) = p.alpha {
            ui.set_glass_alpha(to_f32(alpha));
        }
        let (w, h) = p
            .size
            .or_else(|| {
                card.as_ref()
                    .map(|c| (to_int::<u32>(c.w), to_int::<u32>(c.h) + 30))
            })
            .unwrap_or((260, 280));
        ui.window().set_size(slint::LogicalSize::new(
            to_f32(w.max(200)),
            to_f32(h.max(110)),
        ));
        a.wins.push(Win {
            id,
            path: path.into(),
            ui: MemoUi::Window(ui.clone_strong()),
            mover: Mover::default(),
            dirty: false,
            edited_at: Instant::now(),
            held: false,
            failed: false,
            rows: Vec::new(),
            gutter_from: 0,
            left: Left::default(),
            deleted: None,
        });
    }
    wire_memo(app, &ui, id);
    // Its keys (Ctrl+N, Ctrl+E…) work without a click first, also for the
    // memos brought back at start and those laid on a board. Nothing is
    // edited until asked; opening it to type moves the focus on. (A phone
    // shares one window among all: focus there follows what is on screen.)
    if !platform::MOBILE {
        ui.invoke_focus_keys();
    }
    let i = app.borrow().win(id);
    if let Some(i) = i {
        set_baskets(&app.borrow(), i);
    }
    i
}

pub fn with_win(app: &Weak<RefCell<App>>, id: i32, f: impl FnOnce(&mut App, usize)) {
    let Some(app) = app.upgrade() else { return };
    let Ok(mut a) = app.try_borrow_mut() else {
        return;
    };
    if let Some(i) = a.win(id) {
        f(&mut a, i);
    }
}

/// The memo's glass menu at `at` (window coordinates): a right press on the
/// desktop, a long press on a phone. False where the body is not.
pub fn open_context_menu(ui: &MemoUi, at: (f64, f64)) -> bool {
    let size = ui.size();
    // The body only: below the band, inside the edges.
    if at.1 < 48.0 || at.0 < 6.0 || at.0 > f64::from(size.0) - 6.0 || at.1 > f64::from(size.1) - 6.0
    {
        return false;
    }
    let e = |id: &str, label: &str| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        danger: id.starts_with("delete"),
        ..Default::default()
    };
    let source = ui.get_source_shown();
    // The edited line of the live view, or the source editor.
    let line = ui.get_line_editing();
    let selected = (source && ui.get_has_selection())
        || (line && ui.get_line_has_selection())
        || ui.get_render_has_selection();
    // Focus moves to the menu and clears the selection: keep it.
    let (sa, sc) = if line {
        (ui.get_line_anchor(), ui.get_line_cursor())
    } else {
        (ui.invoke_anchor(), ui.invoke_cursor())
    };
    ui.set_ctx_anchor(sa);
    ui.set_ctx_cursor(sc);
    let editing = (source || line) && !ui.get_read_only();
    let sep = || MenuEntry {
        separator: true,
        ..Default::default()
    };
    let mut items = Vec::new();
    if editing {
        items.push(e("undo", "Undo"));
        items.push(sep());
        if selected {
            items.push(e("cut", "Cut"));
        }
    }
    items.push(e(
        "copy",
        if selected {
            "Copy"
        } else if line {
            "Copy line"
        } else {
            "Copy all"
        },
    ));
    if editing {
        items.push(e("paste", "Paste"));
    }
    if !ui.get_read_only() {
        items.push(e("table", "Insert table"));
    }
    if source || line {
        items.push(sep());
        items.push(e(
            "select-all",
            if line { "Select line" } else { "Select all" },
        ));
    }
    // The … menu's actions, as in the band.
    items.push(sep());
    if !ui.get_read_only() {
        items.push(e("menu:new", "New memo"));
    }
    // Downloads is out of a phone's reach; its ← goes back to the list.
    if !platform::MOBILE {
        items.push(e("menu:save-as", "Save as…"));
        items.push(e("menu:list", "Open memo list"));
    }
    // A locked memo on screen: hide it (and every other) now.
    if ui.get_locked() && ui.get_lock_stage() == 0 {
        items.push(e("menu:hide-locked", "Hide locked memos"));
    }
    items.push(MenuEntry {
        id: "menu:delete".into(),
        label: t("Delete memo").into(),
        danger: true,
        ..Default::default()
    });
    ui.set_ctx_items(ModelRc::new(VecModel::from(with_keys(items))));
    ui.set_ctx_x(to_f32(at.0));
    ui.set_ctx_y(to_f32(at.1));
    ui.set_ctx_open(true);
    true
}

/// A right press in a memo's body opens the glass menu (undo, cut, copy,
/// paste, select all). It is caught from the window's events before the
/// editor sees it: Slint's own context menu cannot take the glass look.
pub fn wire_context_menu(app: &Shared, ui: &MemoWindow, id: i32) {
    use crate::platform::native::Event;
    let weak = ui.as_weak();
    let weak_app = Rc::downgrade(app);
    crate::platform::native::on_event(ui.window(), move |_, ev| {
        match *ev {
            // A press on the desktop or another window closes the pop-ups.
            Event::Focused(false) => {
                if let Some(ui) = weak.upgrade() {
                    ui.invoke_close_popups();
                }
                keys_moved(&weak_app, false, move |a| a.win(id).into_iter().collect());
            }
            Event::Focused(true) => {
                keys_moved(&weak_app, true, move |a| a.win(id).into_iter().collect());
            }
            Event::RightPress(x, y) => {
                let Some(ui) = weak.upgrade() else {
                    return false;
                };
                return open_context_menu(&MemoUi::Window(ui), (f64::from(x), f64::from(y)));
            }
            Event::RightRelease => return true,
            _ => {}
        }
        false
    });
}

/// The system's modifiers (sticky Ctrl included) for a window with no other
/// window-event hook (the list, the board).
/// `on_blur` runs when the window loses the focus (a press on the desktop
/// or another window): its pop-up menus close.
/// `on_focus` runs when it takes the focus.
pub fn wire_os_modifiers<C: ComponentHandle>(
    ui: &C,
    on_blur: impl Fn() + 'static,
    on_focus: impl Fn() + 'static,
) {
    crate::platform::native::on_event(ui.window(), move |_, ev| {
        match *ev {
            crate::platform::native::Event::Focused(false) => on_blur(),
            crate::platform::native::Event::Focused(true) => on_focus(),
            _ => {}
        }
        false
    });
}

/// The window `at` (a board's id, None for the list) took the keys: the
/// toast moves there. Later, as the event may come while the app is borrowed.
pub fn toast_follows(app: &Weak<RefCell<App>>, at: Option<i32>) {
    let weak = app.clone();
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(app) = weak.upgrade() else { return };
        let mut a = app.borrow_mut();
        a.toast_at = at;
        if !a.toasts.is_empty() && a.toast_shown.get() != at {
            a.show_toasts();
        }
    });
}
