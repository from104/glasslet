//! New memos and texts shared into Memo.

use crate::app::Shared;
use crate::board::open_board;
use crate::list::show_list;
use crate::lock::password::ask_password;
use crate::memo::window::open_memo;
use crate::platform::drag;
use glasslet_memo_core::i18n::t;
use glasslet_memo_core::{Card, MemoPrefs, WinState};
use glasslet_num::to_int;
use slint::ComponentHandle;

/// A new memo: beside `from` (same tint and place), as Sticky Notes does.
/// In a board's folder it opens on that board, at a free place.
pub fn new_memo(app: &Shared, from: Option<&str>, folder: Option<&str>) {
    let place = folder
        .map(str::to_string)
        .or_else(|| from.map(|p| glasslet_memo_core::store::parent_of(p).to_string()))
        .unwrap_or_default();
    // A password board opens on its own cover.
    let covered = app.borrow_mut().store.board_shut(&place);
    if covered {
        open_board(app, &place, None);
        return;
    }
    let shut = {
        let mut a = app.borrow_mut();
        !a.store.vault.is_open() && a.store.board_locked(&place)
    };
    if shut {
        ask_password(app, &format!("new:{place}"));
        return;
    }
    make_memo(app, from, folder, "");
}

/// Something handed in (a share, `--new`, `--import`): a new memo on the
/// desktop (the list's top on a phone), opened; or why it was not taken.
pub fn take_in(app: &Shared, i: &glasslet_memo_core::share::Incoming) {
    match i.memo() {
        Ok(text) => make_memo(app, None, None, &text),
        Err(r) => {
            // Toasts show in the list: bring it up to say why.
            if !app.borrow().list.window().is_visible() {
                show_list(app, false);
            }
            app.borrow_mut().toast(t(r.message()), 1, "");
        }
    }
}

fn make_memo(app: &Shared, from: Option<&str>, folder: Option<&str>, text: &str) {
    let (folder, tint) = {
        let mut a = app.borrow_mut();
        let folder = folder
            .map(str::to_string)
            .or_else(|| from.map(|p| glasslet_memo_core::store::parent_of(p).to_string()))
            .unwrap_or_default();
        let tint = from.map_or_else(
            || glasslet_memo_core::DEFAULT_TINT.to_string(),
            |p| a.card_tint(p),
        );
        (folder, tint)
    };
    let place = from
        .and_then(|p| app.borrow().win_of(p))
        .map(|i| app.borrow().wins[i].ui.clone_strong());
    let created = {
        let mut a = app.borrow_mut();
        let (x, y) = a.store.board_mut(&folder).free_spot(4);
        let mut card = Card::new(x, y, &tint);
        card.z = a.store.board_mut(&folder).top_z() + 1;
        // On a board the card is the window's place and size.
        if !folder.is_empty() {
            card.w = 260.0;
            card.h = 260.0;
        }
        let fallback = t("Untitled").to_string();
        a.store.create(&folder, text, &fallback, Some(card))
    };
    let Ok(path) = created else {
        app.borrow_mut().toast(t("Could not make a memo."), 1, "");
        return;
    };
    // On the desktop: right of the memo it came from, else below it.
    let pos = place.filter(|_| folder.is_empty()).and_then(|w| {
        let w = w.memo_window()?;
        let (x, y, ww, wh) = drag::outer_rect(w.window())?;
        let (mx, my, mw, mh) = drag::monitor_at(w.window(), x, y)?;
        let gap = to_int::<i32>(12.0 * crate::platform::native::scale_factor(w.window()));
        if x + to_int::<i32>(ww) * 2 + gap <= mx + to_int::<i32>(mw) {
            Some((x + to_int::<i32>(ww) + gap, y))
        } else if y + to_int::<i32>(wh) * 2 + gap <= my + to_int::<i32>(mh) {
            Some((x, y + to_int::<i32>(wh) + gap))
        } else {
            Some((x + 3 * gap, y + 3 * gap))
        }
    });
    {
        let mut a = app.borrow_mut();
        let (size, alpha) = from
            .and_then(|p| a.prefs.memos.get(p))
            .map_or((None, None), |m| (m.size, m.alpha));
        a.prefs.memos.insert(
            path.clone(),
            MemoPrefs {
                state: WinState::Float,
                pos,
                size,
                on_top: false,
                monitor: None,
                alpha,
            },
        );
        a.save_prefs();
    }
    open_memo(app, &path, true);
}
