//! The rows of what the window shows, built from the core's views.

use std::fmt::Write as _;

use glasslet_cal_core::Date;
use glasslet_num::{to_f32, to_int};
use glasslet_todo_core::{At, Head, Row, Sort, Task, View};

use super::board::{board_filters, filter_ids};
use super::text::{chip_text, due_text, head_text, note_lines};
use super::{accent, today};
use crate::TaskRow;
use crate::app::{App, Where};
use crate::i18n::{t, tf};

/// Rows name their list where nothing else does: not in a list, not in
/// All (grouped under list headings).
pub fn show_list(app: &App) -> bool {
    !matches!(app.at, Where::List(_) | Where::View(View::All)) || app.search.is_some()
}

/// A task row's height from what it shows: the title, then notes, a line
/// of marks (reminder, steps, list, tags) and the date chip. parts.slint
/// `TaskRowView` places them with the same steps.
pub fn task_height(notes: usize, meta: bool, chip: bool) -> f32 {
    let touch = crate::platform::MOBILE;
    if notes == 0 && !meta && !chip {
        return height(0);
    }
    let (top, title, line, chip_h, bottom) = if touch {
        (7.0, 26.0, 18.0, 32.0, 9.0)
    } else {
        (3.0, 22.0, 16.0, 28.0, 7.0)
    };
    top + title
        + line * to_f32(notes)
        + if meta { line + 2.0 } else { 0.0 }
        + if chip { chip_h } else { 0.0 }
        + bottom
}

/// One row before it is placed: its key, height and (for a task) its id.
#[derive(Clone)]
pub struct Built {
    pub row: TaskRow,
    pub key: String,
    pub h: f32,
    /// A task the keys can pick (open or finished tasks, not headings).
    pub task: Option<String>,
}

/// A row's height by kind (parts.slint `TaskRowView.full` draws the same):
/// taller on a phone, for a finger.
pub fn height(kind: i32) -> f32 {
    match (kind, crate::platform::MOBILE) {
        (1, false) => 30.0,
        (2, false) => 34.0,
        (1, true) | (4, false) => 40.0,
        (_, false) => 46.0,
        (2, true) => 48.0,
        (4, true) => 52.0,
        (_, true) => 60.0,
    }
}

fn plain(kind: i32, id: &str, title: &str) -> Built {
    let row = TaskRow {
        kind,
        id: id.into(),
        title: title.into(),
        spoken: title.into(),
        ..TaskRow::default()
    };
    Built {
        key: format!("{kind}:{id}"),
        h: height(kind),
        row,
        task: None,
    }
}

/// A task's row.
pub fn task_row(app: &App, li: usize, t0: &Task, today: Date, now: i64) -> Built {
    let list = &app.store.lists[li].list;
    let overdue = !t0.done && t0.due.is_some_and(|d| d.overdue(now, &app.store.zone));
    let sub = t0.due.map(|d| due_text(app, &d, today)).unwrap_or_default();
    let chip = t0
        .due
        .map(|d| chip_text(app, &d, today, overdue))
        .unwrap_or_default();
    let notes = note_lines(&t0.note);
    let show_list = show_list(app);
    let (ticked, all) = glasslet_todo_core::extra::steps(&t0.note);
    let steps = if all > 0 {
        format!("{ticked}/{all}")
    } else {
        String::new()
    };
    let tags = t0
        .tags
        .iter()
        .map(|x| format!("#{x}"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut spoken = t0.title.clone();
    if !sub.is_empty() {
        let _ = write!(spoken, ", {} {sub}", t("due"));
    }
    if overdue {
        let _ = write!(spoken, ", {}", t("overdue"));
    }
    if t0.star {
        let _ = write!(spoken, ", {}", t("starred"));
    }
    let _ = write!(
        spoken,
        ", {}",
        if t0.done { t("done") } else { t("not done") }
    );
    let remind = t0.remind.is_some() && !t0.done;
    // What the row shows under the title, said too: a screen reader user
    // does not see the steps, the list or the tags (the texts are hidden).
    if remind {
        let _ = write!(spoken, ", {}", t("reminder"));
    }
    if all > 0 {
        let _ = write!(
            spoken,
            ", {}",
            tf(
                "Steps {} of {} done",
                &[&ticked.to_string(), &all.to_string()]
            )
        );
    }
    if show_list {
        let _ = write!(spoken, ", {}", list.name);
    }
    if !tags.is_empty() {
        let _ = write!(spoken, ", {tags}");
    }
    let meta = remind || !steps.is_empty() || !tags.is_empty() || show_list;
    let h = task_height(notes.len(), meta, !chip.is_empty());
    let row = TaskRow {
        kind: 0,
        id: t0.id.clone().into(),
        title: t0.title.clone().into(),
        chip: chip.into(),
        note1: notes.first().cloned().unwrap_or_default().into(),
        note2: notes.get(1).cloned().unwrap_or_default().into(),
        full_h: h,
        list: list.name.clone().into(),
        tags: tags.into(),
        steps: steps.into(),
        accent: accent(app, &list.tint),
        overdue,
        done: t0.done,
        star: t0.star,
        remind,
        // A phone has no keyboard cursor or selection to show (Google Tasks).
        selected: !crate::platform::MOBILE && app.sel.contains(&t0.id),
        cursor: !crate::platform::MOBILE && app.cursor.as_deref() == Some(t0.id.as_str()),
        moving: app.moving.as_deref() == Some(t0.id.as_str()),
        fresh: app.fresh.contains(&t0.id),
        spoken: spoken.into(),
        ..TaskRow::default()
    };
    Built {
        key: format!("0:{}", t0.id),
        h,
        row,
        task: Some(t0.id.clone()),
    }
}

fn row_built(app: &App, r: Row, today: Date, now: i64) -> Option<Built> {
    match r.at {
        At::History(i) => {
            let h = app.store.lists[r.list].done.as_ref()?.data.history.get(i)?;
            let (id, due) = h.split();
            let mut b = plain(3, &h.id, &h.title);
            b.row.sub = due
                .map(|d| due_text(app, &d, today))
                .unwrap_or_default()
                .into();
            b.row.done = true;
            b.row.accent = accent(app, &app.store.lists[r.list].list.tint);
            b.row.list = app.store.lists[r.list].list.name.clone().into();
            b.row.spoken = format!("{}, {}", h.title, t("repeat record")).into();
            let _ = id;
            Some(b)
        }
        _ => app
            .store
            .task_of(r)
            .map(|t0| task_row(app, r.list, t0, today, now)),
    }
}

/// What a conflict copy belongs to: its list's name, else the file's name
/// (a trash or unknown copy).
pub fn conflict_name(app: &App, list: Option<&str>, file: &std::path::Path) -> String {
    list.and_then(|l| app.store.list(l)).map_or_else(
        || {
            file.file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()
        },
        |l| l.name.clone(),
    )
}

/// Conflict copies: `(file, words)` for a notice until the user puts them
/// aside (§13.3).
fn notices(app: &App) -> Vec<(String, String)> {
    app.store
        .conflicts
        .iter()
        .filter(|c| match (&app.at, &c.list) {
            (Where::List(l), Some(cl)) => l == cl,
            (Where::View(View::All), _) => true,
            _ => false,
        })
        .map(|c| {
            let name = conflict_name(app, c.list.as_deref(), &c.file);
            (
                c.file.display().to_string(),
                tf(
                    "{}: a sync conflict copy waits (this list shows this PC's version)",
                    &[&name],
                ),
            )
        })
        .collect()
}

/// Every row of what the window shows now (before lingering rows).
pub fn build(app: &mut App) -> Vec<Built> {
    let now = crate::app::now_ms();
    let today = today(app);
    let mut out: Vec<Built> = Vec::new();
    let notices = notices(app);
    // The board filters its columns (filters and lists at once, §24.3).
    app.filter_ids = filter_ids(app, now);
    if let Some(q) = app.search.clone().filter(|_| !board_filters(app)) {
        let hits: Vec<_> = app
            .store
            .search_in(&q, now, &mut app.search_index)
            .into_iter()
            .filter(|h| !app.hidden.contains(&app.store.lists[h.row.list].list.id))
            .collect();
        let mut done_head = false;
        for h in &hits {
            if h.done && !done_head {
                out.push(plain(1, "h:done", t("Finished")));
                done_head = true;
            }
            if let Some(b) = row_built(app, h.row, today, now) {
                out.push(b);
            }
        }
        return out;
    }
    for (file, text) in notices {
        out.push(plain(4, &file, &text));
    }
    match app.at.clone() {
        Where::View(v) => view_built(app, v, today, now, &mut out),
        Where::List(id) => list_built(app, &id, today, now, &mut out),
    }
    crate::tree_ui::put_draft(app, &mut out);
    put_lingers(app, today, now, &mut out);
    out
}

/// A view's rows, under its headings.
fn view_built(app: &mut App, v: View, today: Date, now: i64, out: &mut Vec<Built>) {
    if v == View::Done {
        app.store.load_done();
    }
    let groups = app.store.view(v, now, app.shared.week_start);
    for mut g in groups {
        // Every view leaves out the unticked lists (side bar boxes).
        g.rows
            .retain(|r| !app.hidden.contains(&app.store.lists[r.list].list.id));
        if g.rows.is_empty() {
            continue;
        }
        let mut h = plain(
            1,
            &format!("h:{:?}", g.head),
            &head_text(app, &g.head, today),
        );
        h.row.overdue = g.head == Head::Overdue;
        out.push(h);
        // The all view shows subtasks under their parents (hand order).
        let rows: Vec<(Row, bool)> = if v == View::All {
            app.store
                .tree(&g.rows, Sort::Mine)
                .into_iter()
                .map(|x| (x.row, x.sub))
                .collect()
        } else {
            g.rows.iter().map(|r| (*r, false)).collect()
        };
        for (r, sub) in rows {
            if let Some(mut b) = row_built(app, r, today, now) {
                b.row.indent = sub;
                out.push(b);
            }
        }
    }
}

/// A task just finished stays where it was for a moment (§6).
fn put_lingers(app: &App, today: Date, now: i64, out: &mut Vec<Built>) {
    for l in &app.linger {
        let shown = out
            .iter()
            .position(|b| b.task.as_deref() == Some(l.id.as_str()));
        let Some((li, at)) = app.store.find(&l.id) else {
            continue;
        };
        let Some(t0) = app.store.task(li, at) else {
            continue;
        };
        let mut b = task_row(app, li, t0, today, now);
        b.row.leaving = l.leaving;
        if l.leaving {
            b.h = 0.0;
        }
        if let Some(i) = shown {
            out[i] = b;
        } else {
            let at = l.index.min(out.len());
            out.insert(at, b);
        }
    }
}

/// A list's rows: its open tasks as a tree, then the finished group (the
/// list shown, and each column of the board).
pub fn list_built(app: &mut App, id: &str, today: Date, now: i64, out: &mut Vec<Built>) {
    let open_done = app.done_open.iter().any(|d| d == id);
    // Older finished tasks count while the group is folded too.
    app.store.ensure_done_of(id);
    let (open, done) = app.store.list_rows(id);
    let sort = app
        .sort
        .get(id)
        .and_then(|s| Sort::parse(s))
        .unwrap_or_default();
    // A filter on the board: only the matching tasks (and the parents of
    // matching subtasks); the finished group only for Done or a search.
    let (open, done, open_done) = match &app.filter_ids {
        None => (open, done, open_done),
        Some(ids) => {
            let keep = |rows: Vec<Row>| -> Vec<Row> {
                let mut want: std::collections::HashSet<String> = std::collections::HashSet::new();
                for r in &rows {
                    let Some(t0) = app.store.task_of(*r) else {
                        continue;
                    };
                    if ids.contains(&t0.id) {
                        want.insert(t0.id.clone());
                        if let Some(p) = &t0.parent {
                            want.insert(p.clone());
                        }
                    }
                }
                rows.into_iter()
                    .filter(|r| {
                        app.store
                            .task_of(*r)
                            .is_some_and(|t0| want.contains(&t0.id))
                    })
                    .collect()
            };
            (keep(open), keep(done), true)
        }
    };
    for x in app.store.tree(&open, sort) {
        if let Some(mut b) = row_built(app, x.row, today, now) {
            b.row.indent = x.sub;
            out.push(b);
        }
    }
    let lingering: Vec<&str> = app.linger.iter().map(|l| l.id.as_str()).collect();
    let done: Vec<Row> = done
        .into_iter()
        .filter(|r| {
            app.store
                .task_of(*r)
                .is_none_or(|t0| !lingering.contains(&t0.id.as_str()))
        })
        .collect();
    if !done.is_empty() {
        let mut g = plain(
            2,
            &format!("done:{id}"),
            &tf("Finished ({})", &[&done.len().to_string()]),
        );
        g.row.open = open_done;
        g.row.count = to_int::<i32>(done.len());
        g.row.spoken = format!(
            "{}, {}",
            g.row.title,
            if open_done { t("open") } else { t("closed") }
        )
        .into();
        out.push(g);
        if open_done {
            for r in &done {
                if let Some(b) = row_built(app, *r, today, now) {
                    out.push(b);
                }
            }
        }
    }
}
