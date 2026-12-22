//! The list window: its rows, showing and hiding it.

pub mod menu;
pub mod pick;
pub mod wire;

use crate::ListItem;
use crate::app::{App, Shared};
use crate::board::basket::set_baskets;
use crate::memo::ops::quit_if_nothing_shown;
use crate::memo::save::remember_geometry;
use crate::memo::window::{after_show, bring_to_front, when_ready};
use crate::platform::drag;
use crate::{platform, view};
use glasslet_memo_core::i18n::t;
use glasslet_memo_core::search;
use glasslet_memo_core::{WinState, md};
use glasslet_num::to_int;
use slint::ComponentHandle;
use std::collections::HashMap;

pub fn show_list(app: &Shared, search: bool) {
    refresh_list(app);
    let (ui, pos, first) = {
        let a = app.borrow();
        (
            a.list.clone_strong(),
            a.prefs.list.pos,
            !a.list.window().is_visible() || platform::MOBILE,
        )
    };
    if first {
        if !app.borrow().prefs.list_open {
            let mut a = app.borrow_mut();
            a.prefs.list_open = true;
            a.save_prefs();
        }
        crate::platform::window::restore_place(ui.window(), pos, None);
        let _ = ui.show();
        when_ready(&ui, move |ui| {
            crate::platform::window::restore_place(ui.window(), pos, None);
            ui.set_app_resize(drag::app_resizes(ui.window()));
            after_show(ui);
        });
    }
    bring_to_front(ui.window());
    if search {
        ui.invoke_focus_search();
    } else {
        ui.invoke_focus_keys();
    }
}

pub fn refresh_list(app: &Shared) {
    let mut a = app.borrow_mut();
    a.list_stale = false;
    let query = a.list.get_query().to_string();
    let mut items = Vec::new();
    let mut paths = Vec::new();
    let memos: Vec<(String, String, u64, bool, String)> = a
        .store
        .memos
        .iter()
        .map(|m| {
            (
                m.path.clone(),
                // A locked memo: its title and a word, never its text.
                if m.locked {
                    let title = m.title();
                    let title = if title.is_empty() {
                        t("Locked memo").to_string()
                    } else {
                        title
                    };
                    format!("{title}\n{}", t("Locked"))
                } else {
                    m.text.clone()
                },
                m.modified,
                m.conflict,
                m.board().to_string(),
            )
        })
        .collect();
    let mut found: HashMap<String, search::Found> = HashMap::new();
    let mut order: Vec<usize> = (0..memos.len()).collect();
    if query.trim().is_empty() {
        // Grouped by board, the root's first, each newest first.
        let boards = a.store.boards.clone();
        order.sort_by_key(|&k| {
            (
                boards
                    .iter()
                    .position(|b| *b == memos[k].4)
                    .unwrap_or(usize::MAX),
                k,
            )
        });
    } else {
        let mut hits = Vec::new();
        for (k, (path, ..)) in memos.iter().enumerate() {
            if let Some(f) = a
                .prepared(path)
                .and_then(|p| search::find_prepared(p, &query))
            {
                hits.push((k, f));
            }
        }
        hits.sort_by(|x, y| y.1.score.cmp(&x.1.score).then(x.0.cmp(&y.0)));
        order = hits.iter().map(|h| h.0).collect();
        for (k, f) in hits {
            found.insert(memos[k].0.clone(), f);
        }
    }
    // Picks of memos that are gone (deleted, moved) drop.
    let alive: std::collections::HashSet<String> = memos.iter().map(|m| m.0.clone()).collect();
    a.selected.retain(|p| alive.contains(p));
    let grouped = query.trim().is_empty() && a.store.boards.len() > 1;
    // A phone: in a board, its memos only; on top, a board is one row to enter.
    let sub = a.list_board.clone();
    if let Some(b) = &sub {
        order.retain(|&k| memos[k].4 == *b);
    }
    let grouped = grouped && sub.is_none();
    let mut last_board: Option<String> = None;
    let fallback = t("Untitled").to_string();
    for k in order {
        let (path, text, modified, conflict, board) = &memos[k];
        if grouped && last_board.as_deref() != Some(board.as_str()) {
            // A phone has no desktop: its loose memos are just memos.
            let name = if board.is_empty() {
                t(if platform::MOBILE { "Memos" } else { "Desktop" }).to_string()
            } else {
                board.replace('/', " › ")
            };
            // A board's heading opens it (its path says which); `date`
            // carries the place for folding.
            let head = if board.is_empty() {
                String::new()
            } else {
                format!("board:{board}")
            };
            let folded = a.prefs.list_folded.contains(board);
            // A phone's board row says how many memos are inside.
            let name = if platform::MOBILE && !board.is_empty() {
                format!(
                    "{} · {}",
                    name,
                    memos.iter().filter(|m| m.4 == *board).count()
                )
            } else {
                name
            };
            items.push(ListItem {
                kind: 1,
                plain: name.to_uppercase().into(),
                path: head.into(),
                date: board.clone().into(),
                folded,
                ..Default::default()
            });
            paths.push(String::new());
            last_board = Some(board.clone());
        }
        // A folded place shows its heading only (a phone's boards always:
        // their memos are a level down).
        if grouped
            && (a.prefs.list_folded.contains(board) || (platform::MOBILE && !board.is_empty()))
        {
            continue;
        }
        let ranges = found
            .get(path)
            .map(|f| f.ranges.clone())
            .unwrap_or_default();
        let (ts, ss) = view::excerpt(text, &ranges);
        let title_plain = if ts.is_empty() {
            fallback.clone()
        } else {
            text[ts.clone()].to_string()
        };
        let title = if ts.is_empty() {
            slint::StyledText::from_plain_text(&fallback)
        } else {
            view::marked(&text[ts.clone()], &view::ranges_in(&ranges, &ts))
        };
        // A search shows the words as typed, with the hits; else the md signs go.
        let snippet = if ranges.is_empty() {
            slint::StyledText::from_plain_text(&md::plain(&text[ss.clone()]))
        } else {
            view::marked(&text[ss.clone()], &view::ranges_in(&ranges, &ss))
        };
        // Shown in its place, or hidden (the heading says which place).
        let state = if a
            .prefs
            .memos
            .get(path)
            .is_some_and(|m| m.state == WinState::Hidden)
        {
            2
        } else {
            0
        };
        let tint_name = a.card_tint(path);
        items.push(ListItem {
            kind: 0,
            path: path.clone().into(),
            title,
            plain: title_plain.into(),
            snippet,
            date: view::when(*modified).into(),
            tint: a.tint_of(&tint_name),
            state,
            conflict: *conflict,
            locked: a.store.get(path).is_some_and(|m| m.locked),
            selected: a.selected.contains(path),
            folded: false,
        });
        paths.push(path.clone());
    }
    // Boards with no memos yet still show, each its own place.
    if grouped {
        let empty: Vec<String> = a
            .store
            .boards
            .iter()
            .filter(|b| !b.is_empty() && !a.store.memos.iter().any(|m| m.board() == b.as_str()))
            .cloned()
            .collect();
        for b in empty {
            let folded = a.prefs.list_folded.contains(&b);
            items.push(ListItem {
                kind: 1,
                plain: b.replace('/', " › ").to_uppercase().into(),
                path: format!("board:{b}").into(),
                date: b.clone().into(),
                folded,
                ..Default::default()
            });
            paths.push(String::new());
        }
    }
    // In a phone's board, its memos are the ones counted.
    let n = match &sub {
        Some(b) => a
            .store
            .memos
            .iter()
            .filter(|m| m.board() == b.as_str())
            .count(),
        None => a.store.memos.len(),
    };
    a.list.set_count(
        if query.trim().is_empty() {
            n.to_string()
        } else {
            format!("{} / {n}", found.len())
        }
        .into(),
    );
    a.list_model.set_vec(items);
    let cur = a.list.get_current();
    if cur >= to_int::<i32>(paths.len()) {
        a.list.set_current(-1);
    }
    a.list_paths = paths;
    // Open memo windows that match glow; their basket lists follow the folders.
    for w in &a.wins {
        w.ui.set_glow(!query.trim().is_empty() && found.contains_key(&w.path));
    }
    for i in 0..a.wins.len() {
        set_baskets(&a, i);
    }
}

/// The list window's tint, from the prefs (with its pick on the glass bar).
pub fn list_tint_into(a: &App) {
    let name = a.prefs.list_tint.as_str();
    a.list.set_tint(a.tint_of(name));
    a.list.set_tint_pick(
        glasslet_memo_core::TINTS
            .iter()
            .position(|t| *t == name)
            .map_or(0, |i| to_int::<i32>(i)),
    );
}

/// The title bar's list button (a memo's, a board's): the list shows, or
/// hides when it is already shown and not minimized.
pub fn toggle_list(app: &Shared) {
    let shown = {
        let a = app.borrow();
        let w = a.list.window();
        w.is_visible() && !w.is_minimized() && !platform::MOBILE
    };
    if shown {
        hide_list(app);
    } else {
        show_list(app, false);
    }
}

pub fn hide_list(app: &Shared) {
    remember_geometry(app);
    {
        let mut a = app.borrow_mut();
        a.prefs.list_open = false;
        a.save_prefs();
    }
    let ui = app.borrow().list.clone_strong();
    ui.set_page("".into());
    let _ = ui.hide();
    quit_if_nothing_shown(app);
}
