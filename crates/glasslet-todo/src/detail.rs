//! The detail panel: opening, closing, and writing what is typed in it.

use std::cell::Cell;
use std::time::Duration;

use glasslet_todo_core::{Change, WriteError};

use crate::act::{check, delete, star};
use crate::app::Shared;
use crate::i18n::t;
use crate::menus::{list_menu, remind_menu};
use crate::ops::{Fail, Op, apply_r};
use crate::pick::search_end;
use crate::pickers::{dp_open, tk_open};
use crate::{tree_ui, view};

thread_local! {
    /// The "changed outside" question waits for the key to be let go.
    pub static ASK_ON_UP: Cell<bool> = const { Cell::new(false) };
}

pub fn open_detail(app: &Shared, id: &str) {
    if !flush_detail(app) {
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.detail = Some(id.to_string());
        a.detail_dirty.clear();
        a.ui.set_detail_open(true);
    }
    view::fill_detail(app);
}

/// False when the detail stays (what was typed could not be written yet).
fn close_detail(app: &Shared) -> bool {
    if !flush_detail(app) {
        return false;
    }
    let mut a = app.borrow_mut();
    a.detail = None;
    a.ui.set_detail_open(false);
    a.ui.invoke_focus_keys();
    true
}

pub fn detail_edit(app: &Shared, field: &str) {
    let mut a = app.borrow_mut();
    a.detail_dirty.insert(field.to_string());
    // Saved 500 ms after typing stops (§7).
    let w = a.me.clone();
    a.detail_timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(500),
        move || {
            if let Some(app) = w.upgrade() {
                flush_detail(&app);
            }
        },
    );
}

/// Writes what was typed in the detail panel (one undo step).
/// False while the "changed outside" question is up: the caller must then
/// keep the panel (closing it would drop what was typed).
pub fn flush_detail(app: &Shared) -> bool {
    let (id, ch) = {
        let mut a = app.borrow_mut();
        a.detail_timer.stop();
        // Waiting for "keep mine or load the new text": nothing is written.
        if a.confirm.starts_with("detail:") {
            return false;
        }
        if a.detail_dirty.is_empty() {
            return true;
        }
        let Some(id) = a.detail.clone() else {
            a.detail_dirty.clear();
            return true;
        };
        let dirty = std::mem::take(&mut a.detail_dirty);
        let mut ch = Change::default();
        if dirty.contains("title") {
            let title = a.ui.get_d_title().trim().to_string();
            if !title.is_empty() {
                ch.title = Some(title);
            }
        }
        if dirty.contains("note") {
            ch.note = Some(a.ui.get_d_note().to_string());
        }
        if dirty.contains("tags") {
            ch.tags = Some(
                a.ui.get_d_tags()
                    .split([' ', ','])
                    .map(|s| s.trim().trim_start_matches('#').to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            );
        }
        (id, ch)
    };
    if ch.title.is_none() && ch.note.is_none() && ch.tags.is_none() {
        return true;
    }
    let fields: Vec<&str> = [
        ("title", ch.title.is_some()),
        ("note", ch.note.is_some()),
        ("tags", ch.tags.is_some()),
    ]
    .into_iter()
    .filter(|x| x.1)
    .map(|x| x.0)
    .collect();
    let r = apply_r(app, vec![Op::Edit(id.clone(), ch)], vec![], true);
    if let Err(f) = r {
        // What was typed stays in the fields (a reload must not overwrite it).
        let mut a = app.borrow_mut();
        a.detail_dirty
            .extend(fields.iter().map(std::string::ToString::to_string));
        if matches!(f, Fail::Refused(WriteError::Changed(_)))
            && a.detail.as_deref() == Some(id.as_str())
        {
            // Changed outside while typing: never overwrite, ask (§7).
            a.confirm = format!("detail:{id}");
            a.ui.set_confirm_title(t("This task changed outside").into());
            a.ui.set_confirm_text(t("It changed outside while you typed. Yes keeps what you typed; No shows the new text.").into());
            a.ui.set_confirm_danger(false);
            a.ui.set_confirm_yes(true);
            // Raised by a key (Esc in the field, Esc or a click to close):
            // shown when the key is let go, else its release would also
            // answer the question (no) and drop the text.
            if a.ui.get_held() {
                ASK_ON_UP.with(|x| x.set(true));
            } else {
                let c = a.confirm.clone();
                a.ui.set_confirm_id(c.into());
            }
        }
    }
    view::refresh(app);
    !app.borrow().confirm.starts_with("detail:")
}

pub fn detail_act(app: &Shared, act: &str) {
    let Some(id) = app.borrow().detail.clone() else {
        return;
    };
    match act {
        "close" => {
            close_detail(app);
        }
        "save" => {
            flush_detail(app);
            view::fill_detail(app);
        }
        "star" => star(app, vec![id]),
        "check" => check(app, &id),
        "due" => dp_open(app, "due", vec![id]),
        "time" => {
            let has = app
                .borrow()
                .store
                .get(&id)
                .is_some_and(|t0| t0.due.is_some());
            if has {
                tk_open(app, "time", vec![id], t("Due time (empty = all day)"));
            }
        }
        "remind" => remind_menu(app, vec![id], None),
        "list" => list_menu(app, "move", vec![id], None),
        "delete" => delete(app, vec![id]),
        // A phone's detail: a new subtask under this one, typed in its row.
        // Not while the detail stays (its write is asked about), and the
        // new row is drawn in the list, not in search results (agy Todo #10).
        "sub" => {
            if !close_detail(app) {
                return;
            }
            if app.borrow().search.is_some() {
                search_end(app);
            }
            tree_ui::add_sub(app, &id);
        }
        _ => {}
    }
}
