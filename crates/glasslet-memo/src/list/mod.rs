//! The list window: its rows, showing and hiding it.

pub mod menu;
pub mod pick;
pub mod wire;

use crate::ListItem;
use crate::app::{App, Shared};
use crate::board::basket::set_baskets;
use crate::memo::ops::quit_if_nothing_shown;
use crate::memo::pane;
use crate::memo::save::remember_geometry;
use crate::memo::window::{after_show, bring_to_front, when_ready};
use crate::platform::drag;
use crate::{platform, view};
use glasslet_memo_core::i18n::t;
use glasslet_memo_core::search;
use glasslet_memo_core::{WinState, md};
use glasslet_num::to_int;
use slint::ComponentHandle;
use std::collections::{HashMap, HashSet};

pub fn show_list(app: &Shared, search: bool) {
    // A phone's memo over the list goes back under it (one that asks
    // something stays, with the keys).
    let stays = platform::MOBILE && !app.borrow().list.get_two() && !pane::clear(app);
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
            if pos.is_none() {
                crate::platform::window::settle_in_work_area(ui);
            }
            ui.set_app_resize(drag::app_resizes(ui.window()));
            after_show(ui);
        });
    }
    bring_to_front(ui.window());
    if stays {
        return;
    }
    // Folded away beside a memo, it could not be seen to have the keys.
    ui.set_list_folded(false);
    if search {
        ui.invoke_focus_search();
    } else {
        ui.invoke_focus_keys();
    }
}

/// A memo as the list shows and searches it.
struct Entry {
    path: String,
    /// Its text; of a locked memo its title and a word, never its text.
    text: String,
    modified: u64,
    conflict: bool,
    board: String,
}

fn entries(a: &App) -> Vec<Entry> {
    a.store
        .memos
        .iter()
        .map(|m| Entry {
            path: m.path.clone(),
            text: if m.locked {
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
            modified: m.modified,
            conflict: m.conflict,
            board: m.board().to_string(),
        })
        .collect()
}

/// Which memos show, in order, and where a search hit them.
fn ordered(
    a: &mut App,
    memos: &[Entry],
    query: &str,
) -> (Vec<usize>, HashMap<String, search::Found>) {
    let mut found: HashMap<String, search::Found> = HashMap::new();
    if query.trim().is_empty() {
        // Grouped by board, the root's first, each newest first.
        let mut order: Vec<usize> = (0..memos.len()).collect();
        let boards = &a.store.boards;
        order.sort_by_key(|&k| {
            (
                boards
                    .iter()
                    .position(|b| *b == memos[k].board)
                    .unwrap_or(usize::MAX),
                k,
            )
        });
        return (order, found);
    }
    let mut hits = Vec::new();
    for (k, m) in memos.iter().enumerate() {
        if let Some(f) = a
            .prepared(&m.path)
            .and_then(|p| search::find_prepared(p, query))
        {
            hits.push((k, f));
        }
    }
    hits.sort_by(|x, y| y.1.score.cmp(&x.1.score).then(x.0.cmp(&y.0)));
    let order = hits.iter().map(|h| h.0).collect();
    for (k, f) in hits {
        found.insert(memos[k].path.clone(), f);
    }
    (order, found)
}

/// The heading over a place's memos.
fn heading(a: &App, memos: &[Entry], board: &str) -> ListItem {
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
    // A phone's board row says how many memos are inside.
    let name = if platform::MOBILE && !board.is_empty() {
        format!(
            "{} · {}",
            name,
            memos.iter().filter(|m| m.board == board).count()
        )
    } else {
        name
    };
    ListItem {
        kind: 1,
        plain: name.to_uppercase().into(),
        path: head.into(),
        date: board.into(),
        folded: a.prefs.list_folded.iter().any(|f| f == board),
        ..Default::default()
    }
}

/// A memo's row, its search hits marked.
fn memo_row(a: &mut App, m: &Entry, found: Option<&search::Found>) -> ListItem {
    let text = &m.text;
    let ranges = found.map(|f| f.ranges.clone()).unwrap_or_default();
    let (title_at, snippet_at) = view::excerpt(text, &ranges);
    let fallback = t("Untitled");
    let (plain, title) = if title_at.is_empty() {
        (
            fallback.to_string(),
            slint::StyledText::from_plain_text(fallback),
        )
    } else {
        let s = &text[title_at.clone()];
        (
            s.to_string(),
            view::marked(s, &view::ranges_in(&ranges, &title_at)),
        )
    };
    // A search shows the words as typed, with the hits; else the md signs go.
    let snippet = if ranges.is_empty() {
        slint::StyledText::from_plain_text(&md::plain(&text[snippet_at]))
    } else {
        view::marked(
            &text[snippet_at.clone()],
            &view::ranges_in(&ranges, &snippet_at),
        )
    };
    // Shown in its place, or hidden (the heading says which place).
    let hidden = a
        .prefs
        .memos
        .get(&m.path)
        .is_some_and(|p| p.state == WinState::Hidden);
    let tint_name = a.card_tint(&m.path);
    ListItem {
        kind: 0,
        path: m.path.clone().into(),
        title,
        plain: plain.into(),
        snippet,
        date: view::when(m.modified).into(),
        tint: a.tint_of(&tint_name),
        state: if hidden { 2 } else { 0 },
        conflict: m.conflict,
        locked: a.store.get(&m.path).is_some_and(|m| m.locked),
        selected: a.selected.contains(&m.path),
        folded: false,
    }
}

/// Boards with no memos yet still show, each its own place.
fn empty_boards(a: &App) -> Vec<ListItem> {
    a.store
        .boards
        .iter()
        .filter(|b| !b.is_empty() && !a.store.memos.iter().any(|m| m.board() == b.as_str()))
        .map(|b| ListItem {
            kind: 1,
            plain: b.replace('/', " › ").to_uppercase().into(),
            path: format!("board:{b}").into(),
            date: b.into(),
            folded: a.prefs.list_folded.contains(b),
            ..Default::default()
        })
        .collect()
}

pub fn refresh_list(app: &Shared) {
    let mut a = app.borrow_mut();
    a.stale.list = false;
    let query = a.list.get_query().to_string();
    let searching = !query.trim().is_empty();
    let mut items = Vec::new();
    let mut paths = Vec::new();
    let memos = entries(&a);
    let (mut order, found) = ordered(&mut a, &memos, &query);
    // Picks of memos that are gone (deleted, moved) drop.
    let alive: HashSet<&str> = memos.iter().map(|m| m.path.as_str()).collect();
    a.selected.retain(|p| alive.contains(p.as_str()));
    // A phone: in a board, its memos only; on top, a board is one row to enter.
    let sub = a.list_board.clone();
    if let Some(b) = &sub {
        order.retain(|&k| memos[k].board == *b);
    }
    let grouped = !searching && a.store.boards.len() > 1 && sub.is_none();
    let mut last_board: Option<&str> = None;
    for k in order {
        let m = &memos[k];
        if grouped && last_board != Some(m.board.as_str()) {
            items.push(heading(&a, &memos, &m.board));
            paths.push(String::new());
            last_board = Some(&m.board);
        }
        // A folded place shows its heading only (a phone's boards always:
        // their memos are a level down).
        if grouped
            && (a.prefs.list_folded.contains(&m.board) || (platform::MOBILE && !m.board.is_empty()))
        {
            continue;
        }
        items.push(memo_row(&mut a, m, found.get(&m.path)));
        paths.push(m.path.clone());
    }
    if grouped {
        for b in empty_boards(&a) {
            items.push(b);
            paths.push(String::new());
        }
    }
    // In a phone's board, its memos are the ones counted.
    let n = match &sub {
        Some(b) => memos.iter().filter(|m| m.board == *b).count(),
        None => memos.len(),
    };
    a.list.set_count(
        if searching {
            format!("{} / {n}", found.len())
        } else {
            n.to_string()
        }
        .into(),
    );
    a.list_model.set_vec(items);
    let cur = a.list.get_current();
    if cur >= to_int::<i32>(paths.len()) {
        a.list.set_current(-1);
    }
    a.list_paths = paths;
    let shown = pane::shown(&a).map(|(_, p)| p).unwrap_or_default();
    a.list.set_open_path(shown.into());
    // Open memo windows that match glow; their basket lists follow the folders.
    for w in &a.wins {
        w.ui.set_glow(searching && found.contains_key(&w.path));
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
            .map_or(0, to_int::<i32>),
    );
}

/// The title bar's list button (a memo's, a board's): the list shows, or
/// hides when it is already shown and not minimized.
pub fn toggle_list(app: &Shared) {
    // A phone's list folds away beside the memo.
    if platform::MOBILE {
        let list = app.borrow().list.clone_strong();
        if list.get_two() {
            list.set_list_folded(!list.get_list_folded());
        } else {
            show_list(app, false);
        }
        return;
    }
    let shown = {
        let a = app.borrow();
        let w = a.list.window();
        w.is_visible() && !w.is_minimized()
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
