//! Quick add: the line (a phone: its sheet), its chips, and making the task.

use std::rc::Rc;
use std::time::Duration;

use glasslet_cal_core::Date;
use glasslet_num::to_index;
use glasslet_todo_core::quick::{ChipKind, ListPick};
use glasslet_todo_core::{Due, NewTask, Place, View, quick};
use slint::{Model, SharedString};

use crate::act::default_remind;
use crate::app::{App, Shared, Where, civil_now, now_ms, werr};
use crate::i18n::{t, tf};
use crate::ops::{Op, Step, kept_back, unsaved_banner};
use crate::pick::search_end;
use crate::pickers::dp_fill;
use crate::view::model;
use crate::{QChip, tree_ui, view};

fn lists_named(app: &App) -> Vec<(String, String)> {
    app.store
        .lists
        .iter()
        .map(|e| (e.list.id.clone(), e.list.name.clone()))
        .collect()
}

pub fn default_due(app: &App) -> Option<Date> {
    // The filter, not `at`: `at` stays a list once one exists (§25).
    (app.filter == View::Today && !app.quick_no_default).then(|| view::today(app))
}

pub fn quick_edited(app: &Shared, text: &str) {
    let mut a = app.borrow_mut();
    // A date picked before the title is typed still wins over Today's
    // default (agy Todo #11).
    if text.trim().is_empty() && a.quick_due.is_none() {
        a.quick_no_default = false;
        a.quick_alt = None;
    }
    let q = quick::parse(text, civil_now(&a), &lists_named(&a), default_due(&a), &[]);
    if !q.ambiguous {
        a.quick_alt = None;
    }
    let today = view::today(&a);
    let mut chips: Vec<QChip> = Vec::new();
    if text.trim().is_empty() {
        a.ui.set_quick_chips(model(chips));
        a.ui.set_quick_hint(SharedString::new());
        return;
    }
    for c in &q.chips {
        let (kind, text0) = match &c.kind {
            ChipKind::Due | ChipKind::DefaultDue => {
                let d = a.quick_alt.and_then(|i| q.alts.get(i).copied()).or(q.due);
                (
                    "due",
                    d.map(|d| view::due_text(&a, &d, today)).unwrap_or_default(),
                )
            }
            ChipKind::List(ListPick::Existing(id)) => (
                "list",
                format!(
                    "@{}",
                    a.store.list(id).map(|l| l.name.clone()).unwrap_or_default()
                ),
            ),
            ChipKind::List(ListPick::New(n)) => ("list", tf("New list {}", &[n])),
            ChipKind::Tag(tg) => ("tag", format!("#{tg}")),
            ChipKind::Star => ("star", "★".to_string()),
        };
        chips.push(QChip {
            kind: kind.into(),
            text: text0.into(),
            alt: false,
            on: false,
        });
    }
    // Another reading of the hour: ↓ ↑ pick (§5).
    for (i, d) in q.alts.iter().enumerate().take(2) {
        chips.push(QChip {
            kind: format!("alt:{i}").into(),
            text: format!("↓ {}", view::due_text(&a, d, today)).into(),
            alt: true,
            on: a.quick_alt == Some(i),
        });
    }
    let hint = if q.ambiguous {
        t("Another reading: ↓ ↑")
    } else {
        ""
    };
    a.ui.set_quick_chips(model(chips));
    a.ui.set_quick_hint(hint.into());
}

/// × on a chip: its words go back to the title (quoted, so they stay text).
pub fn quick_chip(app: &Shared, i: i32, alt: bool) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let kind = app
        .borrow()
        .ui
        .get_quick_chips()
        .row_data(to_index(i))
        .map(|c| c.kind.to_string())
        .unwrap_or_default();
    if alt {
        if let Some(n) = kind
            .strip_prefix("alt:")
            .and_then(|n| n.parse::<usize>().ok())
        {
            let mut a = app.borrow_mut();
            a.quick_alt = if a.quick_alt == Some(n) {
                None
            } else {
                Some(n)
            };
        }
        quick_edited(app, &text);
        return;
    }
    let q = {
        let a = app.borrow();
        quick::parse(&text, civil_now(&a), &lists_named(&a), default_due(&a), &[])
    };
    let Some(c) = q.chips.get(to_index(i)) else {
        return;
    };
    if c.kind == ChipKind::DefaultDue {
        app.borrow_mut().quick_no_default = true;
        quick_edited(app, &text);
        return;
    }
    // A removed date leaves the task undated, not "Today" again.
    if c.kind == ChipKind::Due {
        app.borrow_mut().quick_no_default = true;
    }
    let mut out = text.clone();
    let mut spans = c.ranges.clone();
    spans.sort_by_key(|r| std::cmp::Reverse(r.start));
    for r in spans {
        if r.end <= text.len() {
            let piece = text[r.clone()].to_string();
            out.replace_range(r, &format!("\"{piece}\""));
        }
    }
    app.borrow().ui.set_quick_text(out.clone().into());
    quick_edited(app, &out);
}

pub fn quick_key(app: &Shared, k: &str) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let n = {
        let a = app.borrow();
        // Only two alternatives are shown as chips.
        quick::parse(&text, civil_now(&a), &lists_named(&a), default_due(&a), &[])
            .alts
            .len()
            .min(2)
    };
    if n == 0 {
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.quick_alt = match (a.quick_alt, k) {
            (None, "down") => Some(0),
            (Some(i), "down") => Some((i + 1).min(n - 1)),
            (Some(0), "up") => None,
            (Some(i), "up") => Some(i - 1),
            (x, _) => x,
        };
    }
    quick_edited(app, &text);
}

/// + or N: the quick-add field (a phone: its sheet, Google Tasks').
pub fn new_task(app: &Shared) {
    // A title typed in a row is kept first (its field's blur would take the
    // keys back from quick add later), and a search ends (its field hides
    // quick add).
    tree_ui::flush_inline(app);
    if app.borrow().search.is_some() {
        search_end(app);
    }
    let (mobile, list) = {
        let a = app.borrow();
        let list = match &a.at {
            Where::List(l) => l.clone(),
            // A view: the default list (Settings), as quick add did.
            Where::View(_) => {
                let d = a.settings.default_list.clone();
                if a.store.list(&d).is_some() {
                    d
                } else {
                    glasslet_todo_core::store::DEFAULT_LIST.to_string()
                }
            }
        };
        (a.ui.get_mobile(), list)
    };
    // The phone's layout (a wide Android window has the desktop's rows).
    if mobile {
        app.borrow().ui.set_sheet_open(true);
    } else {
        // Google Tasks: a new row at the top of the list, typed in place.
        tree_ui::open_top(app, &list);
    }
}

/// The sheet's date button (a phone): the date picker for the task being added.
pub fn quick_due_open(app: &Shared) {
    let d = {
        let mut a = app.borrow_mut();
        let d = a.quick_due.unwrap_or_else(|| view::today(&a));
        a.dp_for = "quick".into();
        a.targets = Vec::new();
        a.dp_month = (d.y, d.m);
        a.ui.set_dp_can_clear(a.quick_due.is_some());
        d
    };
    dp_fill(app, Some(d));
    app.borrow().ui.set_dp_open(true);
}

pub fn quick_due_set(app: &Shared, d: Option<Date>) {
    let text = {
        let mut a = app.borrow_mut();
        a.quick_due = d;
        // A date picked here wins over Today's default.
        a.quick_no_default = d.is_some() || a.quick_no_default;
        let text = d
            .map(|d| {
                view::due_text(
                    &a,
                    &Due {
                        date: d,
                        time: None,
                    },
                    view::today(&a),
                )
            })
            .unwrap_or_default();
        a.ui.set_quick_due(text.into());
        a.ui.get_quick_text()
    };
    quick_edited(app, &text);
}

/// The quick-add line (a phone: its sheet) empty again, with nothing kept.
fn reset_quick(a: &mut App) {
    a.quick_alt = None;
    a.quick_no_default = false;
    a.quick_due = None;
    a.ui.set_quick_text(SharedString::new());
    a.ui.set_quick_note(SharedString::new());
    a.ui.set_quick_star(false);
    a.ui.set_quick_due(SharedString::new());
}

pub fn quick_done(app: &Shared, ok: bool) {
    if !ok {
        return;
    }
    let text = app.borrow().ui.get_quick_text().to_string();
    let (q, alt, in_list) = {
        let a = app.borrow();
        let q = quick::parse(&text, civil_now(&a), &lists_named(&a), default_due(&a), &[]);
        // The sheet's date button (a phone) picks the date, not the words.
        let alt = a
            .quick_due
            .map(|d| Due {
                date: d,
                time: q.due.and_then(|x| x.time),
            })
            .or_else(|| a.quick_alt.and_then(|i| q.alts.get(i).copied()));
        let in_list = match &a.at {
            Where::List(l) => Some(l.clone()),
            Where::View(_) => None,
        };
        (q, alt, in_list)
    };
    if q.title.trim().is_empty() {
        if !text.trim().is_empty() {
            app.borrow_mut().toast(t("A task needs a title"), 1, "");
        }
        return;
    }
    let mut undo_extra = Vec::new();
    let list = match &q.list {
        Some(ListPick::Existing(id)) => Some(id.clone()),
        Some(ListPick::New(name)) => {
            let r = app.borrow_mut().store.list_add(name, None, now_ms());
            match r {
                Ok(id) => {
                    undo_extra.push(Op::ListRemove(id.clone()));
                    Some(id)
                }
                Err(e) => {
                    let m = werr(&e);
                    app.borrow_mut().toast(&m, 1, "");
                    return;
                }
            }
        }
        None => in_list.or_else(|| {
            let a = app.borrow();
            Some(a.settings.default_list.clone())
                .filter(|l| !l.is_empty() && a.store.list(l).is_some())
        }),
    };
    let due = alt.or(q.due);
    let (new, bottom) = {
        let a = app.borrow();
        let note = a.ui.get_quick_note().trim_end().to_string();
        (
            NewTask {
                title: q.title.clone(),
                due,
                star: q.star || a.ui.get_quick_star(),
                tags: q.tags.clone(),
                note,
                remind: default_remind(&a, due),
                ..NewTask::default()
            },
            a.settings.new_bottom,
        )
    };
    add_task(app, list, new, bottom, undo_extra, true);
}

/// Make `new` in `list` with an undo step, select it and say where it went
/// when that is not on screen. `quick`: it came from the quick-add line,
/// which empties after.
pub fn add_task(
    app: &Shared,
    list: Option<String>,
    new: NewTask,
    bottom: bool,
    undo_extra: Vec<Op>,
    quick: bool,
) -> Option<String> {
    let now = now_ms();
    let r = app
        .borrow_mut()
        .store
        .create(list.as_deref(), new.clone(), now);
    match r {
        Ok(id) => {
            if bottom {
                let _ = app.borrow_mut().store.reorder(&id, &Place::Bottom, now);
            }
            let mut undo = vec![Op::Delete(id.clone())];
            let mut redo: Vec<Op> = undo_extra
                .iter()
                .filter_map(|op| {
                    if let Op::ListRemove(l) = op {
                        Some(Op::ListRestore(l.clone()))
                    } else {
                        None
                    }
                })
                .collect();
            redo.push(Op::Restore(id.clone()));
            undo.extend(undo_extra);
            app.borrow_mut().push_step(Step { undo, redo });
            {
                let mut a = app.borrow_mut();
                a.fresh.insert(id.clone());
                if quick {
                    reset_quick(&mut a);
                }
            }
            if quick {
                quick_edited(app, "");
            }
            view::refresh(app);
            {
                let mut a = app.borrow_mut();
                a.cursor = Some(id.clone());
                a.sel = [id.clone()].into_iter().collect();
            }
            view::mark(app);
            view::render(app);
            view::keep_in_view(app);
            // Shown somewhere else? Say where it went.
            let shown = app
                .borrow()
                .built
                .iter()
                .any(|b| b.task.as_deref() == Some(id.as_str()));
            if !shown {
                let name = app
                    .borrow()
                    .store
                    .list_of(&id)
                    .map(|l| l.name.clone())
                    .unwrap_or_default();
                app.borrow_mut()
                    .toast(&tf("Added to {}", &[&name]), 0, "undo");
            }
            let w = Rc::downgrade(app);
            let made = id.clone();
            slint::Timer::single_shot(Duration::from_millis(400), move || {
                if let Some(app) = w.upgrade() {
                    app.borrow_mut().fresh.remove(&id);
                    view::mark(&app);
                }
            });
            Some(made)
        }
        Err(e) if kept_back(&e) => {
            let mut a = app.borrow_mut();
            a.pending.push(Op::Create { list, new, bottom });
            a.retry_wait = 1;
            a.retry_at = now + 1000;
            // Kept for later: the next task starts clean (agy Todo #11).
            if quick {
                reset_quick(&mut a);
            }
            drop(a);
            if quick {
                quick_edited(app, "");
            }
            unsaved_banner(app);
            None
        }
        Err(e) => {
            let m = werr(&e);
            app.borrow_mut().toast(&m, 1, "");
            None
        }
    }
}
