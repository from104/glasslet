//! Boards: opening, refreshing and renaming them.

pub mod basket;
pub mod calls;
pub mod delete;
pub mod dragging;
pub mod frames;
pub mod menu;
pub mod place;
pub mod wire;

use crate::app::{App, Shared};
use crate::board::basket::set_baskets;
use crate::board::menu::{close_menu, hidden_of};
use crate::board::place::{place_board_memos, raise_board_memos};
use crate::board::wire::wire_board;
use crate::list::refresh_list;
use crate::look::{look_into, tint_names, ui_words};
use crate::memo::ops::quit_if_nothing_shown;
use crate::memo::save::{remember_geometry, save_win};
use crate::memo::window::{after_show, apply_on_top, bring_to_front, when_ready};
use crate::platform::drag::{self, Mover};
use crate::{BoardWindow, Look, UiTxt};
use crate::{memo_ui, platform, remind};
use glasslet_memo_core::WinState;
use glasslet_memo_core::i18n::t;
use glasslet_memo_core::search;
use glasslet_num::{to_f32, to_int};
use slint::{ComponentHandle, ModelRc, SharedString};
use std::rc::Rc;
use std::time::Duration;

/// One board's window: every board can be open at once, each in its own
/// window (기현님 12-02); `id` stays while the folder is renamed.
pub struct BoardWin {
    pub id: i32,
    pub folder: String,
    pub ui: BoardWindow,
    pub mover: Mover,
    /// Its search: the matching memos, and which one Enter brought forward.
    pub hits: Vec<String>,
    pub hit: usize,
    /// Its memos, drawn inside it.
    pub frames: memo_ui::Frames,
    /// A frame's edge drag: (memo id, its rectangle when the drag started).
    pub frame_start: std::cell::Cell<Option<(i32, Rect)>>,
    /// Maximized by the title bar button: the normal size is what is saved.
    pub big: crate::platform::native::Fullscreen,
}

/// A rectangle: x, y, width, height.
type Rect = (i32, i32, u32, u32);

impl App {
    pub fn bw(&self, id: i32) -> Option<usize> {
        self.boards.iter().position(|b| b.id == id)
    }

    /// The window of the board `folder`, if it is shown.
    pub fn shown_board(&self, folder: &str) -> Option<&BoardWin> {
        self.boards
            .iter()
            .find(|b| b.folder == folder && b.ui.window().is_visible())
    }
}

/// Open the board `folder` in its own window (a new one, or its window to
/// the front); `focus` is a memo of it to bring forward. Boards open from
/// the memo list only (기현님).
pub fn open_board(app: &Shared, folder: &str, focus: Option<&str>) {
    if platform::MOBILE {
        return;
    }
    if folder.is_empty() || !app.borrow().store.boards.iter().any(|b| b == folder) {
        return;
    }
    let existing = app.borrow().boards.iter().position(|b| b.folder == folder);
    let i = if let Some(i) = existing {
        i
    } else {
        let Ok(ui) = BoardWindow::new() else { return };
        ui.set_mobile(platform::MOBILE);
        ui_words(&ui.global::<UiTxt>());
        look_into(&ui.global::<Look>());
        let id = {
            let mut a = app.borrow_mut();
            a.next_board += 1;
            let id = a.next_board;
            let p = a.prefs.boards.get(folder).cloned().unwrap_or_default();
            ui.set_motion(a.prefs.motion);
            glasslet_shell::shown::set_animations(a.prefs.motion);
            ui.set_memo_tints(a.memo_tints.clone());
            ui.set_tint_names(tint_names());
            ui.set_on_top(p.on_top);
            if let Some(alpha) = p.alpha {
                ui.set_glass_alpha(to_f32(alpha));
            }
            if let Some((w, h)) = p.geom.size {
                ui.window()
                    .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
            }
            let frames = memo_ui::Frames::default();
            ui.set_frames(ModelRc::from(frames.model.clone()));
            a.boards.push(BoardWin {
                id,
                folder: folder.into(),
                ui: ui.clone_strong(),
                mover: Mover::default(),
                hits: Vec::new(),
                hit: 0,
                frames,
                frame_start: std::cell::Cell::default(),
                big: platform::native::Fullscreen::default(),
            });
            id
        };
        wire_board(app, &ui, id);
        app.borrow().boards.len() - 1
    };
    let (ui, id, pos, on_top) = {
        let mut a = app.borrow_mut();
        let e = a.prefs.boards.entry(folder.to_string()).or_default();
        let (pos, on_top) = (e.geom.pos, e.on_top);
        if !e.open {
            e.open = true;
            a.save_prefs();
        }
        let _ = a.store.sync_board(folder, glasslet_memo_core::DEFAULT_TINT);
        (a.boards[i].ui.clone_strong(), a.boards[i].id, pos, on_top)
    };
    refresh_board(app, id);
    if ui.window().is_visible() {
        place_board_memos(app);
        bring_to_front(ui.window());
        raise_board_memos(app, focus);
    } else {
        crate::platform::window::restore_place(ui.window(), pos, None);
        let _ = ui.show();
        let weak = Rc::downgrade(app);
        let focus = focus.map(str::to_string);
        when_ready(&ui, move |ui| {
            crate::platform::window::restore_place(ui.window(), pos, None);
            apply_on_top(ui.window(), on_top);
            ui.set_app_resize(drag::app_resizes(ui.window()));
            after_show(ui);
            // Its memos, and again once the board is laid out (its area
            // has no size before, so they are not yet kept inside).
            if let Some(app) = weak.upgrade() {
                place_board_memos(&app);
                raise_board_memos(&app, focus.as_deref());
            }
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::from_millis(250), move || {
                if let Some(app) = weak.upgrade() {
                    place_board_memos(&app);
                }
            });
        });
        bring_to_front(ui.window());
    }
    // Its keys work at once, without a click first.
    if focus.is_none() {
        ui.invoke_focus_keys();
    }
}

/// A board's inner area (where its memos may be) on screen, physical
/// pixels; None while it is hidden or where windows have no known place.
pub fn board_area(a: &App, folder: &str) -> Option<(i32, i32, u32, u32)> {
    let ui = &a.shown_board(folder)?.ui;
    let (x, y, _, _) = drag::outer_rect(ui.window())?;
    let k = crate::platform::native::scale_factor(ui.window());
    let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
    Some((
        x + px(ui.get_area_x()),
        y + px(ui.get_area_y()),
        to_int::<u32>(px(ui.get_area_w()).max(1)),
        to_int::<u32>(px(ui.get_area_h()).max(1)),
    ))
}

/// The memos shown on open boards now (every open board's shown memos).
pub fn board_paths(a: &App) -> Vec<String> {
    a.store
        .memos
        .iter()
        .filter(|m| {
            !m.board().is_empty()
                && a.shown_board(m.board()).is_some()
                && a.prefs
                    .memos
                    .get(&m.path)
                    .is_none_or(|p| p.state != WinState::Hidden)
        })
        .map(|m| m.path.clone())
        .collect()
}

/// Every open board's header again (after saves, scans, a language switch).
pub fn refresh_boards(app: &Shared) {
    app.borrow_mut().stale.board = false;
    let ids: Vec<i32> = app.borrow().boards.iter().map(|b| b.id).collect();
    for id in ids {
        refresh_board(app, id);
    }
}

/// A board's header: its name, colour and search state. A board whose
/// folder is gone closes.
pub fn refresh_board(app: &Shared, id: i32) {
    let mut a = app.borrow_mut();
    let Some(bi) = a.bw(id) else { return };
    let ui = a.boards[bi].ui.clone_strong();
    let folder = a.boards[bi].folder.clone();
    if !a.store.boards.contains(&folder) {
        drop(a);
        hide_board(app, id);
        return;
    }
    let _ = a
        .store
        .sync_board(&folder, glasslet_memo_core::DEFAULT_TINT);
    let query = ui.get_query().to_string();
    let memos: Vec<String> = a
        .store
        .memos
        .iter()
        .filter(|m| m.board() == folder)
        .map(|m| m.path.clone())
        .collect();
    let mut hits = Vec::new();
    if !query.trim().is_empty() {
        for p in &memos {
            if a.prepared(p)
                .and_then(|pr| search::find_prepared(pr, &query))
                .is_some()
            {
                hits.push(p.clone());
            }
        }
    }
    // Search lights the matching memo windows on the board.
    if !query.trim().is_empty() || !a.boards[bi].hits.is_empty() {
        for w in a.wins.iter().filter(|w| memos.contains(&w.path)) {
            w.ui.set_glow(hits.contains(&w.path));
        }
    }
    let hits_text = if query.trim().is_empty() {
        String::new()
    } else if hits.is_empty() {
        t("None here").to_string()
    } else {
        format!(
            "{}/{}",
            (a.boards[bi].hit % hits.len().max(1)) + 1,
            hits.len()
        )
    };
    ui.set_hits_text(hits_text.into());
    ui.set_board_name(folder.replace('/', " › ").into());
    // A password board whose key is shut: its cover (MEMO-LOCK-KEYS §3).
    let shut = a.store.board_shut(&folder);
    let stage = ui.get_board_lock_stage();
    if shut && stage == 0 {
        ui.set_board_lock_error("".into());
        ui.set_board_lock_stage(1);
        ui.set_board_lock_focus(ui.get_board_lock_focus() + 1);
    } else if !shut && stage != 0 {
        ui.set_board_lock_stage(0);
    }
    // The board's own colour: a memo tint (autumn when none is set).
    let bg = a.store.board(&folder).bg_tint();
    let tint = a.tint_of(bg);
    if ui.get_tint() != tint {
        ui.set_tint(tint);
    }
    ui.set_tint_pick(
        glasslet_memo_core::TINTS
            .iter()
            .position(|t| *t == bg)
            .map_or(0, to_int::<i32>),
    );
    ui.set_has_board(true);
    ui.set_memo_count(to_int::<i32>(memos.len()));
    ui.set_hidden_count(to_int::<i32>(hidden_of(&a, &folder).len()));
    a.boards[bi].hits = hits;
}

/// Rename a board (its folder) in place: open memos, settings and the
/// board windows follow the new path (sub-boards too).
pub fn rename_board(app: &Shared, id: i32, name: &str) {
    let Some(folder) = ({
        let a = app.borrow();
        a.bw(id).map(|i| a.boards[i].folder.clone())
    }) else {
        return;
    };
    rename_board_folder(app, &folder, name);
}

/// A phone: the list shows one board's memos (a sub-list).
pub fn enter_board(app: &Shared, folder: &str) {
    {
        let mut a = app.borrow_mut();
        a.list_board = Some(folder.to_string());
        let name = folder.replace('/', " › ");
        a.list.set_sub_board(folder.into());
        a.list.set_sub_name(name.into());
    }
    refresh_list(app);
}

/// A phone: back from a sub-list to the top list.
pub fn leave_board(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        a.list_board = None;
        a.list.set_sub_board(SharedString::new());
    }
    refresh_list(app);
}

/// A board renamed by its folder (the board window's title, a phone's sub-list).
pub fn rename_board_folder(app: &Shared, folder: &str, name: &str) {
    let folder = folder.to_string();
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    // What is typed goes into the files first: they move with the folder.
    let open: Vec<usize> = {
        let a = app.borrow();
        a.wins
            .iter()
            .enumerate()
            .filter(|(_, w)| w.path.starts_with(&format!("{folder}/")))
            .map(|(i, _)| i)
            .collect()
    };
    for i in open {
        save_win(app, i);
    }
    let r = app.borrow_mut().store.rename_board(&folder, name);
    let to = if let Ok(to) = r {
        // Reminders of every memo in it follow the folder.
        remind::moved(&folder, &to);
        to
    } else {
        app.borrow_mut()
            .toast(t("Could not rename the board."), 1, "");
        return;
    };
    if to != folder {
        let mut a = app.borrow_mut();
        let moved = |p: &str| {
            if p == folder {
                Some(to.clone())
            } else {
                p.strip_prefix(&folder)
                    .filter(|r| r.starts_with('/'))
                    .map(|r| format!("{to}{r}"))
            }
        };
        let keys: Vec<String> = a
            .prefs
            .memos
            .keys()
            .filter(|k| moved(k).is_some())
            .cloned()
            .collect();
        for k in keys {
            if let Some(n) = moved(&k) {
                a.prefs.rename(&k, &n);
            }
        }
        let bkeys: Vec<String> = a
            .prefs
            .boards
            .keys()
            .filter(|k| moved(k).is_some())
            .cloned()
            .collect();
        for k in bkeys {
            if let (Some(n), Some(v)) = (moved(&k), a.prefs.boards.remove(&k)) {
                a.prefs.boards.insert(n, v);
            }
        }
        for w in &mut a.wins {
            if let Some(n) = moved(&w.path) {
                w.path = n;
            }
        }
        for b in &mut a.boards {
            if let Some(n) = moved(&b.folder) {
                b.folder = n;
            }
        }
        for u in &mut a.undo {
            if let Some(n) = moved(&u.path) {
                u.path = n;
            }
        }
        for f in &mut a.prefs.list_folded {
            if let Some(n) = moved(f) {
                *f = n;
            }
        }
        a.save_prefs();
        a.stale.list = true;
        for i in 0..a.wins.len() {
            set_baskets(&a, i);
        }
        // A phone's sub-list follows its board.
        if a.list_board.as_deref() == Some(folder.as_str()) {
            a.list_board = Some(to.clone());
            a.list.set_sub_board(to.as_str().into());
            a.list.set_sub_name(to.replace('/', " › ").into());
        }
    }
    refresh_boards(app);
    refresh_list(app);
}

/// Close a board: its memos go with it (still shown memos of the board,
/// back when it opens again). Its window goes.
pub fn hide_board(app: &Shared, id: i32) {
    if app.borrow().menu_for.is_some_and(|(b, _)| b == id) {
        close_menu(app);
    }
    remember_geometry(app);
    let gone = {
        let mut a = app.borrow_mut();
        let Some(i) = a.bw(id) else { return };
        let b = a.boards.remove(i);
        if let Some(e) = a.prefs.boards.get_mut(&b.folder) {
            e.open = false;
        }
        a.save_prefs();
        b
    };
    let _ = gone.ui.hide();
    place_board_memos(app);
    quit_if_nothing_shown(app);
}
