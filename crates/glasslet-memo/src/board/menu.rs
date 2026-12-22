//! A board's menu window.

use crate::app::{App, Shared};
use crate::look::{look_into, ui_words};
use crate::memo::window::{bring_to_front, when_ready};
use crate::platform;
use crate::platform::drag;
use crate::{BoardWindow, Look, MenuEntry, MenuWindow, Motion, UiTxt};
use glasslet_memo_core::WinState;
use glasslet_memo_core::i18n::t;
use glasslet_num::to_int;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The hidden memos of a board (newest first).
pub fn hidden_of(a: &App, folder: &str) -> Vec<String> {
    let mut v: Vec<&glasslet_memo_core::store::Memo> = a
        .store
        .memos
        .iter()
        .filter(|m| {
            m.board() == folder
                && a.prefs
                    .memos
                    .get(&m.path)
                    .is_some_and(|p| p.state == WinState::Hidden)
        })
        .collect();
    v.sort_by_key(|m| std::cmp::Reverse(m.modified));
    v.into_iter().map(|m| m.path.clone()).collect()
}

/// The hidden memos of a board as a menu under its header button: one
/// picked shows again (and takes the keys), or all of them.
pub fn hidden_menu(app: &Shared, id: i32, folder: &str, x: f32, y: f32) {
    let items = {
        let a = app.borrow();
        let short = |s: &str, n: usize| {
            if s.chars().count() > n {
                format!("{}…", s.chars().take(n).collect::<String>())
            } else {
                s.to_string()
            }
        };
        let mut items: Vec<MenuEntry> = hidden_of(&a, folder)
            .iter()
            .filter_map(|p| a.store.memos.iter().find(|m| &m.path == p))
            .map(|m| {
                let title = m.title();
                let label = if title.trim().is_empty() {
                    t("Untitled").to_string()
                } else {
                    short(title.trim(), 24)
                };
                // The next line with words, so two memos with one title differ.
                let next = if m.locked { "" } else { m.text.as_str() }
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .nth(1)
                    .unwrap_or("");
                let next = next.trim_start_matches(['#', '-', '*', '>', ' ']);
                MenuEntry {
                    id: format!("show:{}", m.path).into(),
                    label: label.into(),
                    caption: short(next, 32).into(),
                    ..Default::default()
                }
            })
            .collect();
        if items.len() > 1 {
            items.push(MenuEntry {
                separator: true,
                ..Default::default()
            });
            items.push(MenuEntry {
                id: "show-hidden".into(),
                label: t("Show all").into(),
                ..Default::default()
            });
        }
        items
    };
    if items.is_empty() {
        return;
    }
    // Under the button, its right edge at the button's.
    open_menu(app, id, "hidden", items, (x - 236.0, y + 6.0 - 8.0), true);
}

/// Whether `kind` of board `id` is open, or closed a moment ago by the
/// press that is asking now (it took the keys from the menu).
pub fn menu_was(app: &Shared, id: i32, kind: &str) -> bool {
    let a = app.borrow();
    a.menu_for.is_some_and(|(b, k)| b == id && k == kind)
        || a.menu_shut.is_some_and(|(t, b, k)| {
            b == id && k == kind && t.elapsed() < Duration::from_millis(400)
        })
}

/// The menu window, made once.
fn make_menu(app: &Shared) -> Option<MenuWindow> {
    let m = MenuWindow::new().ok()?;
    m.set_mobile(platform::MOBILE);
    let weak = Rc::downgrade(app);
    m.on_chose(move |choice| {
        let weak = weak.clone();
        // Out of the menu's own callback first.
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(app) = weak.upgrade() else { return };
            let owner = app.borrow().menu_for;
            close_menu(&app);
            let board = owner.and_then(|(b, _)| {
                app.borrow()
                    .bw(b)
                    .map(|i| app.borrow().boards[i].ui.clone_strong())
            });
            if let Some(b) = board {
                b.invoke_popup_chose(choice);
            }
        });
    });
    let weak = Rc::downgrade(app);
    m.on_dismiss(move || {
        let weak = weak.clone();
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(app) = weak.upgrade() else { return };
            let owner = app.borrow().menu_for;
            close_menu(&app);
            // The keys back to the board.
            if let Some(b) = owner.and_then(|(b, _)| {
                app.borrow()
                    .bw(b)
                    .map(|i| app.borrow().boards[i].ui.clone_strong())
            }) {
                bring_to_front(b.window());
                b.invoke_focus_keys();
            }
        });
    });
    menu_events(app, &m);
    app.borrow_mut().menu = Some(m.clone_strong());
    Some(m)
}

/// The menu closes when another window takes the keys.
fn menu_events(app: &Shared, m: &MenuWindow) {
    use crate::platform::native::Event;
    let weak = Rc::downgrade(app);
    crate::platform::native::on_event(m.window(), move |_, ev| {
        let Some(app) = weak.upgrade() else {
            return false;
        };
        match *ev {
            // Whether it had the keys is read now, at the event: a new
            // window reports a loss before it gets them.
            Event::Focused(true) => {
                if let Ok(mut a) = app.try_borrow_mut()
                    && a.menu_for.is_some()
                {
                    a.menu_focused = true;
                }
            }
            // Another window took the keys: the menu closes.
            Event::Focused(false) => {
                let had = app
                    .try_borrow_mut()
                    .is_ok_and(|mut a| std::mem::take(&mut a.menu_focused));
                if had {
                    let weak = weak.clone();
                    slint::Timer::single_shot(Duration::ZERO, move || {
                        let Some(app) = weak.upgrade() else { return };
                        let owner = app.borrow().menu_for;
                        if let Some((b, k)) = owner {
                            app.borrow_mut().menu_shut = Some((Instant::now(), b, k));
                            close_menu(&app);
                        }
                    });
                }
            }
            _ => {}
        }
        false
    });
}

/// Where the menu window goes on screen (physical) for `at` in the board,
/// its height in logical px: on the screen, so a menu at the screen's right
/// or bottom edge opens to the other side.
fn menu_place(board: &BoardWindow, at: (f32, f32), height: f32, right: bool) -> Option<(i32, i32)> {
    let (bx, by, _, _) = drag::outer_rect(board.window())?;
    let k = crate::platform::native::scale_factor(board.window());
    let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
    let (mut x, mut y) = (bx + px(at.0), by + px(at.1));
    if let Some((mx, my, mw, mh)) = drag::monitor_at(board.window(), x, y) {
        let (w, hh) = (px(252.0), px(height));
        if x + w > mx + to_int::<i32>(mw) {
            x = if right {
                mx + to_int::<i32>(mw) - w
            } else {
                x - w + px(32.0)
            };
        }
        if y + hh > my + to_int::<i32>(mh) {
            y = (my + to_int::<i32>(mh) - hh).max(my);
        }
        x = x.max(mx);
    }
    Some((x, y))
}

/// Open a board's menu at `at` (logical px in the board window: the menu
/// window's top left) in its own window, kept above the board and taking
/// the keys. `right`: placed by its right edge when the screen is short.
pub fn open_menu(
    app: &Shared,
    id: i32,
    kind: &'static str,
    items: Vec<MenuEntry>,
    at: (f32, f32),
    right: bool,
) {
    close_menu(app);
    let (board, tint) = {
        let a = app.borrow();
        let Some(bi) = a.bw(id) else { return };
        (a.boards[bi].ui.clone_strong(), a.boards[bi].ui.get_tint())
    };
    // (Taken out first: the match must not hold the app borrowed.)
    let made = app
        .borrow()
        .menu
        .as_ref()
        .map(slint::ComponentHandle::clone_strong);
    let menu = if let Some(m) = made {
        m
    } else {
        let Some(m) = make_menu(app) else { return };
        m
    };
    ui_words(&menu.global::<UiTxt>());
    look_into(&menu.global::<Look>());
    menu.set_tint(tint);
    menu.global::<Motion>().set_on(app.borrow().prefs.motion);
    // Its height: the entries (as PopupMenu draws them), at most 420 px
    // (it scrolls), and room for the shadow.
    let rows: f32 = items
        .iter()
        .map(|e| {
            if e.separator {
                9.0
            } else if e.caption.is_empty() {
                34.0
            } else {
                46.0
            }
        })
        .sum();
    let h = (rows + 12.0).min(420.0) + 8.0 + 24.0;
    menu.set_items(ModelRc::new(VecModel::from(items)));
    menu.set_open(false);
    menu.window().set_size(slint::LogicalSize::new(252.0, h));
    {
        let mut a = app.borrow_mut();
        a.menu_for = Some((id, kind));
        a.menu_shut = None;
        a.menu_focused = false;
    }
    board.set_hidden_menu(kind == "hidden");
    board.set_menu_open(true);
    let Some((x, y)) = menu_place(&board, at, h, right) else {
        return;
    };
    // Created at its place (no flash elsewhere first).
    drag::place(menu.window(), x, y);
    let _ = menu.show();
    when_ready(&menu, move |m| {
        crate::platform::window::keep_above(m.window(), Some(board.window()));
        drag::place(m.window(), x, y);
        bring_to_front(m.window());
        m.set_open(true);
    });
}

/// Close the board menu (if open) and unlight its board's button.
pub fn close_menu(app: &Shared) {
    let (menu, owner) = {
        let mut a = app.borrow_mut();
        (
            a.menu.as_ref().map(slint::ComponentHandle::clone_strong),
            a.menu_for.take(),
        )
    };
    if let Some(m) = menu {
        m.set_open(false);
        // After its fade out, unless it opened again meanwhile.
        let w = m.as_weak();
        slint::Timer::single_shot(
            Duration::from_millis(if app.borrow().prefs.motion { 170 } else { 0 }),
            move || {
                if let Some(m) = w.upgrade()
                    && !m.get_open()
                {
                    let _ = m.hide();
                }
            },
        );
    }
    if let Some((b, _)) = owner {
        let ui = app
            .borrow()
            .bw(b)
            .map(|i| app.borrow().boards[i].ui.clone_strong());
        if let Some(ui) = ui {
            ui.set_menu_open(false);
            ui.set_hidden_menu(false);
        }
    }
}
