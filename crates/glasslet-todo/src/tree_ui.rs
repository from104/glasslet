//! Google Tasks' row behaviour (GCAL-PARITY B.3, B.4, C.3): the title edited
//! in its row, a new row typed in place below it, subtasks (`]` `[` `A`),
//! and dragging a row to reorder it or to make it a subtask. The maths of
//! where a drop lands is in the core (`tree::drop_target`).

use glasslet_todo_core::tree::{Shown, column_at, cross_drop, drop_target};
use glasslet_todo_core::{NewTask, Place, Sort, View, WriteError};
use slint::{ComponentHandle, SharedString};

use crate::TaskRow;
use crate::app::{App, Shared, Where};
use crate::i18n::t;
use crate::ops::{Op, Step};
use crate::view::{self, Built};

/// A new row typed in place.
#[derive(Clone, Debug)]
pub struct Draft {
    /// Row id (`draft:N`): a late focus-out of an older draft is told apart.
    pub id: String,
    pub list: String,
    pub parent: Option<String>,
    pub place: Place,
}

/// A row being dragged: the gap it is over and how far it went sideways.
#[derive(Clone, Debug)]
pub struct Drag {
    pub id: String,
    pub target: Option<(Option<String>, Place)>,
    /// The board: over another list's column, that list and the place
    /// there (`None`: a sorted list, which places it itself).
    pub cross: Option<(String, Option<Place>)>,
}

thread_local! {
    static DRAFTS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// The list shown keeps hand order (drag, Ctrl+↑↓, `]` `[` work).
pub fn hand_sorted(a: &App) -> bool {
    // A filtered board hides tasks: the rows above are not the real ones.
    if a.filter_ids.is_some() {
        return false;
    }
    match &a.at {
        Where::List(l) => list_by_hand(a, l),
        Where::View(_) => true,
    }
}

/// A list keeps hand order.
fn list_by_hand(a: &App, list: &str) -> bool {
    a.sort
        .get(list)
        .and_then(|s| Sort::parse(s))
        .unwrap_or_default()
        == Sort::Mine
}

fn set_editing(app: &Shared, on: bool) {
    app.borrow().ui.set_inline_editing(on);
    if !on {
        app.borrow().ui.invoke_focus_keys();
        return;
    }
    // After the row is drawn: its field takes the keyboard.
    let w = app.borrow().ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(40), move || {
        if let Some(ui) = w.upgrade()
            && ui.get_inline_editing()
        {
            ui.set_edit_focus(ui.get_edit_focus() + 1);
        }
    });
}

/// Enter, F2, a click on the title: the title becomes a field in its row.
pub fn start_edit(app: &Shared, id: &str) {
    if app.borrow().store.get(id).is_none() {
        return;
    }
    // Another row's edit ends with what was typed (agy review #6).
    if app.borrow().edit.as_deref() != Some(id) {
        flush_inline(app);
    }
    {
        let mut a = app.borrow_mut();
        a.draft = None;
        a.edit = Some(id.to_string());
        a.cursor = Some(id.to_string());
        a.sel = [id.to_string()].into_iter().collect();
    }
    set_editing(app, true);
    view::refresh(app);
    view::keep_in_view(app);
}

/// The row edit or new row open now ends with what was typed (a view
/// change, a search, a page, another row, quitting, Esc from the list):
/// nothing typed is lost and no edit stays open with no field drawn.
pub fn flush_inline(app: &Shared) {
    let (row, live) = {
        let a = app.borrow();
        (
            a.edit
                .clone()
                .or_else(|| a.draft.as_ref().map(|d| d.id.clone())),
            a.edit_live.clone(),
        )
    };
    let Some(row) = row else {
        if app.borrow().ui.get_inline_editing() {
            set_editing(app, false);
        }
        return;
    };
    if let Some((_, text)) = live.filter(|(r, _)| *r == row) {
        edit_done(app, &row, &text, "flush");
    } else {
        {
            let mut a = app.borrow_mut();
            a.edit = None;
            a.draft = None;
        }
        set_editing(app, false);
        view::refresh(app);
    }
}

/// The field in a row is left: `how` is enter, esc, blur, up or down.
/// The title is kept in every case (Google Tasks: Esc ends the edit too).
/// indent and outdent (Tab, Shift+Tab) keep the field open.
pub fn edit_done(app: &Shared, row: &str, text: &str, how: &str) {
    if matches!(how, "indent" | "outdent") {
        edit_indent(app, row, text, how == "indent");
        return;
    }
    if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
        eprintln!("glasslet-todo: edit {row} {how}");
    }
    let text = text.trim().to_string();
    if app
        .borrow()
        .edit_live
        .as_ref()
        .is_some_and(|(r, _)| r == row)
    {
        app.borrow_mut().edit_live = None;
    }
    let draft = app.borrow().draft.clone();
    if let Some(d) = draft.filter(|d| d.id == row) {
        app.borrow_mut().draft = None;
        let made = if text.is_empty() {
            None
        } else {
            commit_draft(app, &d, &text)
        };
        set_editing(app, false);
        view::refresh(app);
        match (made, how) {
            // Enter again: the next new row below the one just made.
            (Some(id), "enter") => open_below(app, &id),
            (Some(id), _) => {
                crate::pick::set_cursor(app, &id, false);
            }
            _ => {}
        }
        return;
    }
    let id = match app.borrow().edit.clone() {
        Some(id) if id == row => id,
        _ => return,
    };
    app.borrow_mut().edit = None;
    let old = app.borrow().store.get(&id).map(|t0| t0.title.clone());
    if let Some(old) = old
        && !text.is_empty()
        && text != old
    {
        crate::ops::apply(
            app,
            vec![Op::Edit(
                id.clone(),
                glasslet_todo_core::Change {
                    title: Some(text),
                    ..Default::default()
                },
            )],
            vec![],
        );
    }
    set_editing(app, false);
    view::refresh(app);
    view::fill_detail(app);
    match how {
        "enter" => open_below(app, &id),
        "up" | "down" => {
            crate::pick::step_cursor(app, if how == "up" { -1 } else { 1 }, false);
            let c = app.borrow().cursor.clone();
            if let Some(c) = c.filter(|c| *c != id) {
                start_edit(app, &c);
            }
        }
        _ => {}
    }
}

/// Tab, Shift+Tab in a title field: the row goes under the task above, or
/// back to the top level, and typing goes on.
fn edit_indent(app: &Shared, row: &str, text: &str, deeper: bool) {
    let draft = app.borrow().draft.clone().filter(|d| d.id == row);
    // A late key of a field that is no longer the open one.
    if draft.is_none() && app.borrow().edit.as_deref() != Some(row) {
        return;
    }
    if !can_indent(app) {
        return;
    }
    // A field drawn anew by the move starts from what was typed.
    app.borrow_mut().edit_live = Some((row.to_string(), text.to_string()));
    if let Some(mut d) = draft {
        let to = {
            let a = app.borrow();
            match (deeper, d.parent.take()) {
                (true, None) => a
                    .built
                    .iter()
                    .position(|b| b.row.id == row)
                    .and_then(|i| parent_above(&a, i, Some(d.list.as_str()), &[]))
                    .map(|p| (Some(p), Place::Bottom)),
                (false, Some(p)) => Some((None, Place::After(p))),
                _ => None,
            }
        };
        let Some((parent, place)) = to else { return };
        d.parent = parent;
        d.place = place;
        app.borrow_mut().draft = Some(d);
        view::refresh(app);
    } else {
        let ids = [row.to_string()];
        let moved = indent_ops(&app.borrow(), &ids, deeper);
        if moved.is_empty() {
            return;
        }
        // The title typed so far and the move are one undo step.
        let title = text.trim();
        let renamed = app
            .borrow()
            .store
            .get(row)
            .is_some_and(|t0| !title.is_empty() && t0.title != title);
        let mut ops = Vec::new();
        if renamed {
            ops.push(Op::Edit(
                row.to_string(),
                glasslet_todo_core::Change {
                    title: Some(title.to_string()),
                    ..Default::default()
                },
            ));
        }
        ops.extend(moved);
        crate::ops::apply(app, ops, vec![]);
        view::refresh(app);
    }
    set_editing(app, true);
    view::keep_in_view(app);
}

/// A new row right below `id` (Google Tasks' Enter): a parent with open
/// subtasks gets a first subtask, else a sibling after it.
pub fn open_below(app: &Shared, id: &str) {
    let d = {
        let a = app.borrow();
        let Some(l) = a.store.list_of(id).map(|l| l.id.clone()) else {
            return;
        };
        if a.store.get(id).is_none_or(|t0| t0.done) {
            return;
        }
        let kids = a.store.children_of(id);
        let shown_kids = kids.iter().any(|k| {
            a.built
                .iter()
                .any(|b| b.task.as_deref() == Some(k.as_str()))
        });
        if a.store.parent_of(id).is_none() && shown_kids && hand_sorted(&a) {
            Draft {
                id: next_id(),
                list: l,
                parent: Some(id.to_string()),
                place: Place::Top,
            }
        } else {
            Draft {
                id: next_id(),
                list: l,
                parent: a.store.parent_of(id),
                place: Place::After(id.to_string()),
            }
        }
    };
    open_draft(app, d);
}

/// Create, Add a task, `N`: a new row at the top of `list` (Google Tasks).
pub fn open_top(app: &Shared, list: &str) {
    // The default list is made by the first write, so a new install has none
    // yet; `N` still opens the row (it said "Press N" and did nothing).
    if app.borrow().store.list(list).is_none() && list != glasslet_todo_core::store::DEFAULT_LIST {
        return;
    }
    open_draft(
        app,
        Draft {
            id: next_id(),
            list: list.to_string(),
            parent: None,
            place: Place::Top,
        },
    );
}

/// `A`, Ctrl+Alt+Enter: a new subtask at the end of the task's subtasks
/// (a subtask's: of its parent, one level like Google Tasks).
pub fn add_sub(app: &Shared, id: &str) {
    let d = {
        let a = app.borrow();
        let Some(l) = a.store.list_of(id).map(|l| l.id.clone()) else {
            return;
        };
        if a.store.get(id).is_none_or(|t0| t0.done) {
            return;
        }
        let p = a.store.parent_of(id).unwrap_or_else(|| id.to_string());
        Draft {
            id: next_id(),
            list: l,
            parent: Some(p),
            place: Place::Bottom,
        }
    };
    open_draft(app, d);
}

fn next_id() -> String {
    DRAFTS.with(|n| {
        n.set(n.get() + 1);
        format!("draft:{}", n.get())
    })
}

fn open_draft(app: &Shared, d: Draft) {
    // Search results draw no new row (it would wait unseen, agy review #7).
    if app.borrow().search.is_some() {
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.edit = None;
        a.draft = Some(d);
    }
    set_editing(app, true);
    view::refresh(app);
    // Scroll the new row into view.
    let y = {
        let a = app.borrow();
        let mut y = 4.0f32;
        let mut at = None;
        for b in &a.built {
            if b.key.starts_with("0:draft:") {
                at = Some((y, b.h));
            }
            y += b.h;
        }
        at
    };
    if app.borrow().board.on {
        // The board's column scrolls instead (the cursor is on the draft).
        view::keep_in_view(app);
        view::render(app);
        return;
    }
    if let Some((y, h)) = y {
        let a = app.borrow();
        let top = -a.ui.get_list_y();
        let vh = a.ui.get_list_height();
        if vh > 1.0 && (y < top || y + h > top + vh) {
            a.ui.set_list_y(-(y + h - vh + 8.0).max(0.0).min(y));
        }
        drop(a);
        view::render(app);
    }
}

/// Puts the draft row where it goes among the built rows.
pub fn put_draft(app: &App, out: &mut Vec<Built>) {
    let Some(d) = &app.draft else { return };
    let pos = |id: &str| out.iter().position(|b| b.task.as_deref() == Some(id));
    // After a row and the subtasks drawn under it.
    let past_kids = |out: &Vec<Built>, i: usize| {
        let mut j = i + 1;
        while j < out.len() && out[j].row.indent && out[j].row.kind == 0 {
            j += 1;
        }
        j
    };
    let at = match (&d.place, &d.parent) {
        (Place::After(x), None) => pos(x).map(|i| past_kids(out, i)),
        (Place::After(x), Some(_)) => pos(x).map(|i| i + 1),
        (Place::Before(x), _) => pos(x),
        (Place::Top, Some(p)) => pos(p).map(|i| i + 1),
        (Place::Bottom, Some(p)) => pos(p).map(|i| past_kids(out, i)),
        _ => None,
    };
    let at = at.unwrap_or_else(|| {
        out.iter()
            .position(|b| b.row.kind == 0 || b.row.kind == 2)
            .unwrap_or(out.len())
    });
    let accent = app
        .store
        .list(&d.list)
        .map(|l| view::accent(app, &l.tint))
        .unwrap_or_default();
    // Typed text stays when Tab moves the new row.
    let typed = app
        .edit_live
        .as_ref()
        .filter(|(r, _)| *r == d.id)
        .map(|(_, x)| SharedString::from(x.as_str()))
        .unwrap_or_default();
    let row = TaskRow {
        kind: 0,
        id: d.id.clone().into(),
        title: typed,
        spoken: t("New task").into(),
        accent,
        indent: d.parent.is_some(),
        editing: true,
        fresh: true,
        ..TaskRow::default()
    };
    out.insert(
        at,
        Built {
            key: format!("0:{}", d.id),
            h: view::height(0),
            row,
            task: None,
        },
    );
}

fn commit_draft(app: &Shared, d: &Draft, title: &str) -> Option<String> {
    let now = crate::app::now_ms();
    // A row added under a filter keeps showing there: Today gives it today,
    // Starred a star.
    let (due, star) = {
        let a = app.borrow();
        let due = crate::quick_add::default_due(&a)
            .map(|date| glasslet_todo_core::Due { date, time: None });
        (due, a.filter == View::Starred)
    };
    let new = NewTask {
        title: title.to_string(),
        parent: d.parent.clone(),
        due,
        star,
        ..NewTask::default()
    };
    // Writes that wait go first; when the disk or lock still fails, the new
    // task waits with them, not dropped with the row (agy 2차 #9).
    if !app.borrow().pending.is_empty() {
        crate::ops::drain_pending(app);
    }
    // No list yet: `None` makes the default list (open_top).
    let target = {
        let a = app.borrow();
        (a.store.list(&d.list).is_some() || d.list != glasslet_todo_core::store::DEFAULT_LIST)
            .then(|| d.list.clone())
    };
    let r = if app.borrow().pending.is_empty() {
        app.borrow_mut()
            .store
            .create(target.as_deref(), new.clone(), now)
    } else {
        Err(WriteError::Busy)
    };
    let id = match r {
        Ok(id) => id,
        Err(e) if crate::ops::kept_back(&e) => {
            {
                let mut a = app.borrow_mut();
                a.pending.push(Op::Create {
                    list: target,
                    new,
                    bottom: d.parent.is_some(),
                });
                if a.retry_wait == 0 {
                    a.retry_wait = 1;
                    a.retry_at = now + 1000;
                }
            }
            crate::ops::unsaved_banner(app);
            return None;
        }
        Err(e) => {
            let m = crate::app::werr(&e);
            app.borrow_mut().toast(&m, 1, "");
            return None;
        }
    };
    // Made at the top (a subtask: at the end of its subtasks); then its place.
    let default_place = if d.parent.is_some() {
        Place::Bottom
    } else {
        Place::Top
    };
    if d.place != default_place {
        let _ = app.borrow_mut().store.reorder(&id, &d.place, now);
    }
    let mut a = app.borrow_mut();
    a.push_step(Step {
        undo: vec![Op::Delete(id.clone())],
        redo: vec![Op::Restore(id.clone())],
    });
    a.fresh.insert(id.clone());
    a.cursor = Some(id.clone());
    a.sel = [id.clone()].into_iter().collect();
    drop(a);
    let w = std::rc::Rc::downgrade(app);
    let fid = id.clone();
    slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
        if let Some(app) = w.upgrade() {
            app.borrow_mut().fresh.remove(&fid);
            view::mark(&app);
        }
    });
    Some(id)
}

/// Subtasks are made by hand order only; elsewhere a toast says so.
fn can_indent(app: &Shared) -> bool {
    let ok = {
        let a = app.borrow();
        hand_sorted(&a) && a.filter == View::All && a.search.is_none()
    };
    if !ok {
        app.borrow_mut()
            .toast(t("Subtasks are made in a list in My order"), 0, "");
    }
    ok
}

/// The open top-level task shown above row `i`, in the same list.
fn parent_above(a: &App, i: usize, list: Option<&str>, skip: &[String]) -> Option<String> {
    a.built[..i]
        .iter()
        .rev()
        .filter(|b| b.row.kind == 0 && !b.row.indent && !b.row.done)
        .filter_map(|b| b.task.clone())
        .find(|x| a.store.list_of(x).map(|l| l.id.as_str()) == list && !skip.contains(x))
}

/// Tab Shift+Tab, `]` `[` (Ctrl+] Ctrl+[): under the task above / back to
/// the top level.
pub fn indent(app: &Shared, ids: &[String], deeper: bool) {
    if !can_indent(app) {
        return;
    }
    let ops = indent_ops(&app.borrow(), ids, deeper);
    if ops.is_empty() {
        return;
    }
    crate::ops::apply(app, ops, vec![]);
    view::refresh(app);
    view::keep_in_view(app);
}

fn indent_ops(a: &App, ids: &[String], deeper: bool) -> Vec<Op> {
    let mut ops = Vec::new();
    // Outdented subtasks of one parent follow each other after it (agy review #20).
    let mut after: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for id in ids {
        if a.store.get(id).is_none_or(|t0| t0.done) {
            continue;
        }
        match (deeper, a.store.parent_of(id)) {
            (true, None) => {
                if !a.store.children_of(id).is_empty() {
                    continue;
                }
                let list = a.store.list_of(id).map(|l| l.id.as_str());
                let above = a
                    .built
                    .iter()
                    .position(|b| b.task.as_deref() == Some(id.as_str()))
                    .and_then(|i| parent_above(a, i, list, ids));
                let above = above.or_else(|| {
                    // Several picked: the first picked one's parent (in
                    // the same list) takes the rest.
                    ops.iter().find_map(|o: &Op| {
                        if let Op::Parent(_, Some(p), _) = o {
                            Some(p.clone())
                        } else {
                            None
                        }
                        .filter(|p| a.store.list_of(p).map(|l| l.id.as_str()) == list)
                    })
                });
                if let Some(p) = above {
                    ops.push(Op::Parent(id.clone(), Some(p), Place::Bottom));
                }
            }
            (false, Some(p)) => {
                let at = after.get(&p).cloned().unwrap_or_else(|| p.clone());
                after.insert(p, id.clone());
                ops.push(Op::Parent(id.clone(), None, Place::After(at)));
            }
            _ => {}
        }
    }
    ops
}

/// A drag whose row went (another view, a search, the task done or
/// removed meanwhile, the board gone): its line, card and scroll lock go.
pub fn cancel_drag(app: &Shared) {
    if app.borrow_mut().drag.take().is_none() && !app.borrow().ui.get_row_dragging() {
        return;
    }
    let a = app.borrow();
    a.ui.set_drop_y(-1.0);
    a.ui.set_drop_col(SharedString::new());
    a.ui.set_row_dragging(false);
}

/// The open rows of a list as drawn, for the drop maths.
fn shown_rows(a: &App, built: &[Built]) -> Vec<(Shown, f32, f32)> {
    let mut y = 4.0f32;
    let mut out = Vec::new();
    for b in built {
        if let Some(id) = &b.task
            && b.row.kind == 0
            && !b.row.done
            && !b.row.leaving
        {
            let parent = if b.row.indent {
                a.store.parent_of(id)
            } else {
                None
            };
            out.push((
                Shown {
                    id: id.clone(),
                    parent,
                },
                y,
                b.h,
            ));
        }
        y += b.h;
    }
    out
}

/// A row's drag: `phase` 0 start, 1 move, 2 drop, 3 cancel; `dx` `dy` from
/// where it was pressed.
/// Phase 0 answers whether the row may be dragged here (else it is not
/// lifted at all, agy review #15); the other phases answer true.
pub fn drag(app: &Shared, id: &str, dx: f32, dy: f32, phase: i32) -> bool {
    match phase {
        0 => return lift(app, id),
        1 => drag_to(app, id, dx, dy),
        _ => drag_end(app, id, phase == 2),
    }
    true
}

/// Lifts the row when it may be dragged here.
fn lift(app: &Shared, id: &str) -> bool {
    let (ok, board, by_hand) = {
        let a = app.borrow();
        let board = a.board.on;
        let list = a.store.list_of(id).map(|l| l.id.clone());
        // On the board any column's task lifts (its list is not
        // the one shown, perhaps); else only the list shown's.
        let here = if board {
            list.is_some()
        } else {
            matches!(a.at, Where::List(_))
        };
        let ok = here
            && a.search.is_none()
            && a.moving.is_none()
            && a.store.get(id).is_some_and(|t0| !t0.done);
        (ok, board, list.is_some_and(|l| list_by_hand(&a, &l)))
    };
    if !ok {
        return false;
    }
    // A sorted list keeps its order; on the board it may still go
    // to another list.
    if !by_hand && !board {
        // A finger's long press is the menu too: no toast there.
        if !crate::platform::MOBILE {
            app.borrow_mut().toast(
                t("Sorted lists keep their order: choose My order to move tasks"),
                0,
                "",
            );
        }
        return false;
    }
    let mut a = app.borrow_mut();
    a.drag = Some(Drag {
        id: id.to_string(),
        target: None,
        cross: None,
    });
    a.ui.set_row_dragging(true);
    true
}

/// The dragged row over its place: the drop it would make, and the line.
fn drag_to(app: &Shared, id: &str, dx: f32, dy: f32) {
    let (y, x, col) = {
        let mut a = app.borrow_mut();
        let Some(d) = a.drag.clone().filter(|d| d.id == id) else {
            return;
        };
        let Some(src) = a.store.list_of(id).map(|l| l.id.clone()) else {
            return;
        };
        let built: Vec<Built> = if a.board.on {
            view::rows_of(&a, &src).to_vec()
        } else {
            a.built.clone()
        };
        let rows = shown_rows(&a, &built);
        let Some((_, y0, h0)) = rows.iter().find(|r| r.0.id == id).cloned() else {
            return;
        };
        let centre = y0 + h0 / 2.0 + dy;
        // The board: the column under it.
        let over = if a.board.on {
            let ids = view::board_lists(&a);
            let from = ids.iter().position(|l| *l == src).unwrap_or(0);
            ids.get(column_at(from, dx, view::COL_STRIDE, ids.len()))
                .cloned()
        } else {
            None
        };
        if let Some(dst) = over.filter(|l| *l != src) {
            // Into another list: in its column's terms (each scrolls on its own).
            let sc = |l: &str| a.board.scroll.get(l).copied().unwrap_or(0.0);
            let c = centre - sc(&src) + sc(&dst);
            let theirs = shown_rows(&a, view::rows_of(&a, &dst));
            let (place, line) = cross_drop(&theirs, c);
            let by_hand = list_by_hand(&a, &dst);
            a.drag = Some(Drag {
                target: None,
                cross: Some((dst.clone(), by_hand.then_some(place))),
                ..d
            });
            (if by_hand { line } else { -1.0 }, 0.0, dst)
        } else {
            let col = if a.board.on {
                src.clone()
            } else {
                String::new()
            };
            if list_by_hand(&a, &src) {
                let (target, line_y, sub) = own_drop(&rows, id, dx, centre);
                a.drag = Some(Drag {
                    target,
                    cross: None,
                    ..d
                });
                if a.drag.as_ref().is_some_and(|d| d.target.is_none()) {
                    (-1.0, 0.0, col)
                } else {
                    (line_y, if sub { 1.0 } else { 0.0 }, col)
                }
            } else {
                a.drag = Some(Drag {
                    target: None,
                    cross: None,
                    ..d
                });
                (-1.0, 0.0, col)
            }
        }
    };
    let a = app.borrow();
    a.ui.set_drop_y(y);
    a.ui.set_drop_sub(x > 0.5);
    a.ui.set_drop_col(col.into());
}

/// The drop of `id` in its own list with its centre at `centre`: the
/// target, the line's y, and whether it becomes a subtask.
fn own_drop(
    rows: &[(Shown, f32, f32)],
    id: &str,
    dx: f32,
    centre: f32,
) -> (Option<(Option<String>, Place)>, f32, bool) {
    let rest: Vec<&(Shown, f32, f32)> = rows
        .iter()
        .filter(|r| r.0.id != id && r.0.parent.as_deref() != Some(id))
        .collect();
    let slot = rest.iter().filter(|r| r.1 + r.2 / 2.0 < centre).count();
    let shown: Vec<Shown> = rows.iter().map(|r| r.0.clone()).collect();
    // On the board the sideways move picks the column too:
    // a subtask is made within half a column.
    let target = drop_target(&shown, id, slot, dx);
    // The line: at the top of the row below the gap; a drop
    // after a top-level task lands below its subtasks, and so
    // does the line (agy review #17).
    let y0 = rows.iter().find(|r| r.0.id == id).map_or(0.0, |r| r.1);
    let gap = match rest.get(slot) {
        Some(r) => r.1,
        None => rest.last().map_or(y0, |r| r.1 + r.2),
    };
    let line_y = match &target {
        Some((None, Place::After(top))) => rest
            .iter()
            .filter(|r| r.0.id == *top || r.0.parent.as_deref() == Some(top.as_str()))
            .map(|r| r.1 + r.2)
            .reduce(f32::max)
            .unwrap_or(gap),
        _ => gap,
    };
    let sub = target.as_ref().is_some_and(|t0| t0.0.is_some());
    (target, line_y, sub)
}

/// The row let go: `dropped`, or the drag called off.
fn drag_end(app: &Shared, id: &str, dropped: bool) {
    let d = app.borrow_mut().drag.take();
    {
        let a = app.borrow();
        a.ui.set_drop_y(-1.0);
        a.ui.set_drop_col(SharedString::new());
        a.ui.set_row_dragging(false);
    }
    let Some(d) = d.filter(|d| d.id == id && dropped) else {
        view::render(app);
        return;
    };
    if let Some((dst, place)) = d.cross {
        // Into another list, as one step (one undo): its subtasks go
        // along; a subtask alone is a top-level task there.
        let mut ops = vec![Op::Move(id.to_string(), dst.clone())];
        if let Some(p) = place {
            ops.push(Op::Order(id.to_string(), p));
        }
        if crate::ops::apply(app, ops, vec![]) {
            let name = app
                .borrow()
                .store
                .list(&dst)
                .map(|l| l.name.clone())
                .unwrap_or_default();
            app.borrow_mut()
                .toast(&crate::i18n::tf("Moved to {}", &[&name]), 0, "undo");
            // The keys follow it to its new list.
            crate::pick::board_focus(app, &dst);
            crate::pick::set_cursor(app, id, false);
            view::fill_detail(app);
        }
        view::refresh(app);
        return;
    }
    if let Some((parent, place)) = d.target {
        let same_parent = app.borrow().store.parent_of(id) == parent;
        let op = if same_parent {
            Op::Order(id.to_string(), place)
        } else {
            Op::Parent(id.to_string(), parent, place)
        };
        crate::ops::apply(app, vec![op], vec![]);
        crate::pick::set_cursor(app, id, false);
    }
    view::refresh(app);
}
