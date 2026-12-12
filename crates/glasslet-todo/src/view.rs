//! What the window shows: the side bar, the rows (a window of them, each at
//! its place), the detail panel. Built from the core's views; nothing here
//! changes data.

use std::rc::Rc;

use glasslet_cal_core::Date;
use glasslet_todo_core::{At, Due, Head, Row, Sort, Task, View};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::i18n::{lang, t, tf};
use crate::{App, BoardCol, Shared, SideItem, TaskRow, Tint, Tints, Where};

pub fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn tint_named(all: &[Tint], name: &str) -> Tint {
    all.iter()
        .find(|t| t.name == name)
        .cloned()
        .unwrap_or_else(|| all.get(1).cloned().unwrap_or_default())
}

pub fn accent(app: &App, tint: &str) -> Color {
    let all: Vec<Tint> = app.ui.global::<Tints>().get_all().iter().collect();
    tint_named(&all, tint).accent
}

const KO_WD: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
const EN_WD: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const EN_M: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn wd_name(w: u8) -> &'static str {
    if lang() == "ko" {
        KO_WD[w as usize % 7]
    } else {
        EN_WD[w as usize % 7]
    }
}

/// "12/24 (목)" / "Thu 12/24" ("ymd": "2026-12-24 (목)"); the year only when
/// it is not this year's.
pub fn date_text(d: Date, today: Date, style: &str) -> String {
    let core = if style == "ymd" || d.y != today.y {
        format!("{}-{:02}-{:02}", d.y, d.m, d.d)
    } else {
        format!("{}/{}", d.m, d.d)
    };
    if lang() == "ko" {
        format!("{core} ({})", wd_name(d.weekday()))
    } else {
        format!("{} {core}", wd_name(d.weekday()))
    }
}

pub fn hm(h: u8, m: u8, h24: bool) -> String {
    if h24 {
        format!("{h:02}:{m:02}")
    } else if lang() == "ko" {
        format!(
            "{} {}:{m:02}",
            if h < 12 { "오전" } else { "오후" },
            if h.is_multiple_of(12) { 12 } else { h % 12 }
        )
    } else {
        format!(
            "{}:{m:02}{}",
            if h.is_multiple_of(12) { 12 } else { h % 12 },
            if h < 12 { "am" } else { "pm" }
        )
    }
}

/// A due as a row shows it: "오늘 15:00", "내일", "12/24 (목)".
pub fn due_text(app: &App, due: &Due, today: Date) -> String {
    let day = match due.date.days() - today.days() {
        0 => t("Today").to_string(),
        1 => t("Tomorrow").to_string(),
        -1 => t("Yesterday").to_string(),
        _ => date_text(due.date, today, &app.shared.date_style),
    };
    match due.time {
        Some((h, m)) => format!("{day} {}", hm(h, m, app.shared.h24)),
        None => day,
    }
}

/// A task's date chip (Google Tasks): "6일 전" late, else "12월 17일 (목)",
/// "오늘", "내일", with the time when there is one.
pub fn chip_text(app: &App, due: &Due, today: Date, late: bool) -> String {
    let n = today.days() - due.date.days();
    if late && n >= 2 {
        return match n {
            2..=6 => tf("{} days ago", &[&n.to_string()]),
            7..=13 => t("1 week ago").to_string(),
            14..=29 => tf("{} weeks ago", &[&(n / 7).to_string()]),
            30..=59 => t("1 month ago").to_string(),
            60..=364 => tf("{} months ago", &[&(n / 30).to_string()]),
            365..=729 => t("1 year ago").to_string(),
            _ => tf("{} years ago", &[&(n / 365).to_string()]),
        };
    }
    let day = match -n {
        0 => t("Today").to_string(),
        1 => t("Tomorrow").to_string(),
        -1 => t("Yesterday").to_string(),
        _ if app.shared.date_style != "ymd" && due.date.y == today.y && lang() == "ko" => format!(
            "{}월 {}일 ({})",
            due.date.m,
            due.date.d,
            wd_name(due.date.weekday())
        ),
        _ => date_text(due.date, today, &app.shared.date_style),
    };
    match due.time {
        Some((h, m)) => format!("{day}, {}", hm(h, m, app.shared.h24)),
        None => day,
    }
}

/// Up to two lines of a task's notes for its row (Google Tasks shows the
/// notes under the title); checklist lines are counted, not shown.
pub fn note_lines(note: &str) -> Vec<String> {
    let step = |l: &str| {
        let l = l.trim_start_matches(['-', '*', '+']).trim_start();
        l.starts_with("[ ]") || l.starts_with("[x]") || l.starts_with("[X]")
    };
    note.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !step(l))
        .take(2)
        .map(str::to_string)
        .collect()
}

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
        + line * notes as f32
        + if meta { line + 2.0 } else { 0.0 }
        + if chip { chip_h } else { 0.0 }
        + bottom
}

/// A reminder in words: "10분 전", "전날 9:00".
pub fn remind_text(app: &App, r: &str) -> String {
    match r {
        "0m" => t("At the due time").into(),
        "-10m" => t("10 min before").into(),
        "-1h" => t("1 hour before").into(),
        "-1d@09:00" => tf("The day before, {}", &[&hm(9, 0, app.shared.h24)]),
        "0d@09:00" => tf("That day, {}", &[&hm(9, 0, app.shared.h24)]),
        other => {
            if let Some((d, hm0)) = other.split_once('@') {
                let (h, m) = hm0
                    .split_once(':')
                    .map(|(h, m)| (h.parse().unwrap_or(9), m.parse().unwrap_or(0)))
                    .unwrap_or((9, 0));
                if d == "0d" {
                    tf("That day, {}", &[&hm(h, m, app.shared.h24)])
                } else {
                    tf(
                        "{} days before, {}",
                        &[
                            d.trim_start_matches('-').trim_end_matches('d'),
                            &hm(h, m, app.shared.h24),
                        ],
                    )
                }
            } else if let Some(n) = other.strip_prefix('-').and_then(|x| x.strip_suffix('m')) {
                tf("{} min before", &[n])
            } else if let Some(n) = other.strip_prefix('-').and_then(|x| x.strip_suffix('h')) {
                tf("{} hours before", &[n])
            } else {
                other.to_string()
            }
        }
    }
}

pub fn today(app: &App) -> Date {
    app.store.zone.today(crate::now_ms())
}

fn head_text(app: &App, h: &Head, today: Date) -> String {
    match h {
        Head::Overdue => t("Overdue").into(),
        Head::Today => t("Today").into(),
        Head::Tomorrow => t("Tomorrow").into(),
        Head::ThisWeek => t("Later this week").into(),
        Head::NextWeek => t("Next week").into(),
        Head::Month(y, m) => {
            if lang() == "ko" {
                if *y == today.y {
                    format!("{m}월")
                } else {
                    format!("{y}년 {m}월")
                }
            } else if *y == today.y {
                EN_M[(*m as usize).saturating_sub(1) % 12].to_string()
            } else {
                format!("{} {y}", EN_M[(*m as usize).saturating_sub(1) % 12])
            }
        }
        Head::List(id) => app
            .store
            .list(id)
            .map(|l| l.name.clone())
            .unwrap_or_default(),
        Head::Day(d) => date_text(*d, today, &app.shared.date_style),
    }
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
        (4, false) => 40.0,
        (_, false) => 46.0,
        (1, true) => 40.0,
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
        spoken += &format!(", {} {sub}", t("due"));
    }
    if overdue {
        spoken += &format!(", {}", t("overdue"));
    }
    if t0.star {
        spoken += &format!(", {}", t("starred"));
    }
    spoken += &format!(", {}", if t0.done { t("done") } else { t("not done") });
    let remind = t0.remind.is_some() && !t0.done;
    // What the row shows under the title, said too: a screen reader user
    // does not see the steps, the list or the tags (the texts are hidden).
    if remind {
        spoken += &format!(", {}", t("reminder"));
    }
    if all > 0 {
        spoken += &format!(
            ", {}",
            tf(
                "Steps {} of {} done",
                &[&ticked.to_string(), &all.to_string()]
            )
        );
    }
    if show_list {
        spoken += &format!(", {}", list.name);
    }
    if !tags.is_empty() {
        spoken += &format!(", {tags}");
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

/// Every row of what the window shows now (before lingering rows).
/// What a conflict copy belongs to: its list's name, else the file's name
/// (a trash or unknown copy).
pub fn conflict_name(app: &App, list: Option<&str>, file: &std::path::Path) -> String {
    list.and_then(|l| app.store.list(l))
        .map(|l| l.name.clone())
        .unwrap_or_else(|| {
            file.file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
}

pub fn build(app: &mut App) -> Vec<Built> {
    let now = crate::now_ms();
    let today = today(app);
    let mut out: Vec<Built> = Vec::new();
    // Conflict copies: a notice until the user puts them aside (§13.3).
    let notices: Vec<(String, String)> = app
        .store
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
        .collect();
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
        for h in hits.iter() {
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
        Where::View(v) => {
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
        Where::List(id) => list_built(app, &id, today, now, &mut out),
    }
    crate::tree_ui::put_draft(app, &mut out);
    // A task just finished stays where it was for a moment (§6).
    let lingers = app.linger.clone();
    for l in lingers {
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
        match shown {
            Some(i) => out[i] = b,
            None => {
                let at = l.index.min(out.len());
                out.insert(at, b);
            }
        }
    }
    out
}

/// A list's rows: its open tasks as a tree, then the finished group (the
/// list shown, and each column of the board).
fn list_built(app: &mut App, id: &str, today: Date, now: i64, out: &mut Vec<Built>) {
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
        g.row.count = done.len() as i32;
        g.row.spoken = format!(
            "{}, {}",
            g.row.title,
            if open_done { t("open") } else { t("closed") }
        )
        .into();
        out.push(g);
        if open_done {
            for r in done.iter() {
                if let Some(b) = row_built(app, *r, today, now) {
                    out.push(b);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- board

/// A column's width and the gap after it (app.slint `BoardColumn`).
pub const COL_STRIDE: f32 = 310.0;
/// A column's heading above its rows (app.slint `BoardColumn`).
pub const COL_HEAD: f32 = 86.0;

/// The board (TODO-DESIGN §24): a big window shows every list side by
/// side while a list is open. The list shown is the current column (its
/// rows are `App::built`); the others are built here.
#[derive(Default)]
pub struct Board {
    pub on: bool,
    pub cols: Rc<VecModel<BoardCol>>,
    /// Each list's rows in the window, kept so rows animate in place.
    pub models: std::collections::HashMap<String, Rc<VecModel<TaskRow>>>,
    /// The other lists' rows.
    pub built: std::collections::HashMap<String, Vec<Built>>,
    /// How far each column is scrolled (for the drop maths).
    pub scroll: std::collections::HashMap<String, f32>,
}

/// The list shown, when the board is on.
pub fn current_list(a: &App) -> Option<&str> {
    match &a.at {
        Where::List(l) if a.board.on => Some(l.as_str()),
        _ => None,
    }
}

fn board_wanted(a: &App) -> bool {
    a.ui.get_board_fits() && matches!(a.at, Where::List(_))
}

/// The filter or a search acts inside the list shown, or inside each
/// column of the board (a narrow window searches its one list, §25.4).
fn board_filters(a: &App) -> bool {
    matches!(a.at, Where::List(_))
}

/// The tasks the board's filter keeps (None: every task). A search typed
/// on the board filters it the same way.
fn filter_ids(app: &mut App, now: i64) -> Option<std::collections::HashSet<String>> {
    if !board_filters(app) {
        return None;
    }
    let rows: Vec<Row> = match app.search.clone() {
        Some(q) if !q.trim().is_empty() => app
            .store
            .search_in(&q, now, &mut app.search_index)
            .into_iter()
            .map(|h| h.row)
            .collect(),
        Some(_) => return None,
        None if app.filter == View::All => return None,
        None => {
            if app.filter == View::Done {
                app.store.load_done();
            }
            app.store
                .view(app.filter, now, app.shared.week_start)
                .into_iter()
                .flat_map(|g| g.rows)
                .collect()
        }
    };
    Some(
        rows.into_iter()
            .filter_map(|r| app.store.task_of(r).map(|t0| t0.id.clone()))
            .collect(),
    )
}

/// The board's columns: the lists ticked in the side bar, in their order
/// (the column the keys are in stays, ticked or not).
pub fn board_lists(a: &App) -> Vec<String> {
    let cur = match &a.at {
        Where::List(l) => Some(l.as_str()),
        _ => None,
    };
    a.store
        .lists
        .iter()
        .map(|e| e.list.id.clone())
        .filter(|id| !a.hidden.contains(id) || Some(id.as_str()) == cur)
        .collect()
}

/// The other columns' rows again (after `built`).
fn build_board(app: &Shared) {
    let mut a = app.borrow_mut();
    let on = board_wanted(&a);
    if a.board.on != on {
        a.board.on = on;
        a.ui.set_board(on);
        // Back to the single list: it is filled again from nothing.
        a.replace_rows.set(true);
    }
    if !on {
        a.board.built.clear();
        // New columns start at the top: no old scroll in the drop maths.
        a.board.scroll.clear();
        return;
    }
    let cur = match &a.at {
        Where::List(l) => l.clone(),
        _ => return,
    };
    let now = crate::now_ms();
    let today = today(&a);
    let ids = board_lists(&a);
    let mut map = std::collections::HashMap::new();
    for id in ids {
        if id == cur {
            continue;
        }
        let mut out = Vec::new();
        list_built(&mut a, &id, today, now, &mut out);
        map.insert(id, out);
    }
    a.board.built = map;
}

/// A list's rows as the board has them (the current one's are `built`).
pub fn rows_of<'a>(a: &'a App, list: &str) -> &'a [Built] {
    if current_list(a) == Some(list) {
        return &a.built;
    }
    a.board.built.get(list).map(|v| v.as_slice()).unwrap_or(&[])
}

/// The board's columns placed: every row (a list is short), each list in
/// its own model.
fn render_board(app: &Shared) {
    let (cols, placed) = {
        let a = app.borrow();
        let counts = glasslet_todo_core::due::open_counts(&a.store);
        let cur = current_list(&a).unwrap_or("").to_string();
        let mut cols = Vec::new();
        let mut placed = Vec::new();
        for id in board_lists(&a) {
            let Some(l) = a.store.list(&id) else { continue };
            let built = rows_of(&a, &l.id);
            let mut y = 4.0f32;
            let mut rows = Vec::with_capacity(built.len());
            for b in built {
                let mut r = b.row.clone();
                r.y = y;
                rows.push(r);
                y += b.h;
            }
            let empty = !built.iter().any(|b| matches!(b.row.kind, 0 | 2 | 3));
            cols.push(BoardCol {
                id: l.id.clone().into(),
                name: l.name.clone().into(),
                accent: accent(&a, &l.tint),
                current: l.id == cur,
                count: counts.get(&l.id).copied().unwrap_or(0) as i32,
                rows_height: y,
                empty,
                ..BoardCol::default()
            });
            placed.push((l.id.clone(), rows));
        }
        (cols, placed)
    };
    // The single list is not drawn under the board.
    let single = app.borrow().rows.clone();
    if single.row_count() > 0 {
        single.set_vec(Vec::new());
    }
    let models: Vec<Rc<VecModel<TaskRow>>> = {
        let mut a = app.borrow_mut();
        let keep: std::collections::HashSet<String> = placed.iter().map(|p| p.0.clone()).collect();
        a.board.models.retain(|k, _| keep.contains(k));
        placed
            .iter()
            .map(|(id, _)| {
                a.board
                    .models
                    .entry(id.clone())
                    .or_insert_with(|| Rc::new(VecModel::default()))
                    .clone()
            })
            .collect()
    };
    for ((_, rows), m) in placed.into_iter().zip(&models) {
        sync_rows(m, rows);
    }
    let cm = app.borrow().board.cols.clone();
    for (i, (mut c, m)) in cols.into_iter().zip(models).enumerate() {
        c.rows = ModelRc::from(m);
        match cm.row_data(i) {
            Some(old) => {
                // A scroll asked for stays asked; a slot now showing another
                // list (lists reordered or removed) goes to where that one was.
                c.scroll_seq = old.scroll_seq;
                if old.id == c.id {
                    c.scroll_to = old.scroll_to;
                } else {
                    c.scroll_to = -app
                        .borrow()
                        .board
                        .scroll
                        .get(c.id.as_str())
                        .copied()
                        .unwrap_or(0.0);
                    c.scroll_seq += 1;
                }
                if old != c {
                    cm.set_row_data(i, c);
                }
            }
            None => {
                // A column back (its box ticked again): where it was scrolled,
                // as the drop maths remember it.
                let mut c = c;
                c.scroll_to = -app
                    .borrow()
                    .board
                    .scroll
                    .get(c.id.as_str())
                    .copied()
                    .unwrap_or(0.0);
                cm.push(c)
            }
        }
    }
    let n = board_lists(&app.borrow()).len();
    while cm.row_count() > n {
        cm.remove(cm.row_count() - 1);
    }
}

/// Scrolls a column so `y..y+h` of its rows is in view.
fn board_keep(app: &Shared, list: &str, y: f32, h: f32) {
    let a = app.borrow();
    let Some(i) = board_lists(&a).iter().position(|l| l == list) else {
        return;
    };
    let view_h = a.ui.get_list_height() - COL_HEAD - 14.0;
    if view_h <= 1.0 {
        return;
    }
    let top = a.board.scroll.get(list).copied().unwrap_or(0.0);
    let to = if y < top + 4.0 {
        (y - 8.0).max(0.0)
    } else if y + h > top + view_h - 4.0 {
        (y + h - view_h + 8.0).max(0.0)
    } else {
        return;
    };
    let cm = a.board.cols.clone();
    drop(a);
    if let Some(mut c) = cm.row_data(i) {
        c.scroll_to = -to;
        c.scroll_seq += 1;
        cm.set_row_data(i, c);
    }
}

/// The board scrolls sideways to the current column (a pick from the side
/// bar or the keys).
pub fn board_show_current(app: &Shared) {
    let a = app.borrow();
    let Some(cur) = current_list(&a) else { return };
    let Some(i) = board_lists(&a).iter().position(|l| l == cur) else {
        return;
    };
    a.ui.set_board_x_to(-(i as f32) * COL_STRIDE);
    a.ui.set_board_x_seq(a.ui.get_board_x_seq() + 1);
}

pub fn empty_text(app: &App) -> String {
    if app.filter_ids.is_some() && app.search.is_none() {
        return t("No task matches this filter").into();
    }
    if app.search.is_some() {
        return t("No task matches. Words: @list #tag ! done overdue").into();
    }
    match &app.at {
        Where::View(View::Upcoming) => {
            t("Nothing due later. Tasks with a due after today show here.").into()
        }
        Where::View(View::Overdue) => t("Nothing overdue.").into(),
        Where::View(View::Done) => t("Finished tasks gather here.").into(),
        _ if crate::platform::MOBILE => t("No tasks yet. Tap + to add one.").into(),
        _ => t("Press N or click Add a task").into(),
    }
}

/// The rows again from the store, then placed.
pub fn refresh(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        // One box stays ticked, and only boxes of lists that exist (§25.3).
        let order: Vec<String> = a.store.lists.iter().map(|e| e.list.id.clone()).collect();
        let keep = match &a.at {
            Where::List(l) => Some(l.clone()),
            _ => None,
        };
        let before = a.hidden.len();
        glasslet_todo_core::ticks::repair(&order, &mut a.hidden, keep.as_deref());
        let mut moved = a.hidden.len() != before;
        match a.at.clone() {
            // The list shown went (trash, undo of its making, removed
            // outside): its neighbour on the board takes the focus.
            Where::List(l) if a.store.list(&l).is_none() => {
                let place = a.at_place;
                let next = glasslet_todo_core::ticks::focus_after(&order, &a.hidden, &l, place)
                    .or_else(|| order.first().cloned());
                a.at = match next {
                    Some(n) => Where::List(n),
                    None => Where::View(a.filter),
                };
                a.cursor = None;
                a.sel.clear();
                moved = true;
            }
            // No list yet (a first run) and now one: show it.
            Where::View(_) if !order.is_empty() => {
                let first = order
                    .iter()
                    .find(|o| !a.hidden.contains(o))
                    .unwrap_or(&order[0])
                    .clone();
                a.at = Where::List(first);
                moved = true;
            }
            _ => {}
        }
        if let Where::List(l) = &a.at {
            a.at_place = order.iter().position(|o| o == l).unwrap_or(0);
        }
        if moved {
            a.save_view();
        }
        // The task in the panel went: no ghost panel whose buttons all fail.
        if a.detail
            .as_deref()
            .is_some_and(|d| a.store.get(d).is_none())
        {
            a.detail = None;
            a.detail_dirty.clear();
            a.detail_timer.stop();
            a.ui.set_detail_open(false);
            a.ui.invoke_focus_keys();
        }
    }
    let built = build(&mut app.borrow_mut());
    {
        let mut a = app.borrow_mut();
        // The cursor and selection only hold tasks still shown.
        let ids: std::collections::HashSet<&str> =
            built.iter().filter_map(|b| b.task.as_deref()).collect();
        // A cursor whose row went (done, deleted, moved) goes to the row now at its place.
        let lost = a.cursor.as_deref().is_some_and(|c| !ids.contains(c));
        if lost {
            let old: Vec<&str> = a
                .built
                .iter()
                .filter(|b| b.row.kind == 0)
                .filter_map(|b| b.task.as_deref())
                .collect();
            let i = a
                .cursor
                .as_deref()
                .and_then(|c| old.iter().position(|x| *x == c))
                .unwrap_or(0);
            let new: Vec<&str> = built
                .iter()
                .filter(|b| b.row.kind == 0)
                .filter_map(|b| b.task.as_deref())
                .collect();
            let next = new.get(i).or(new.last()).map(|s| s.to_string());
            a.sel.clear();
            if let Some(n) = &next {
                a.sel.insert(n.clone());
            }
            a.cursor = next;
        }
        let keep: Vec<String> = a
            .sel
            .iter()
            .filter(|s| ids.contains(s.as_str()))
            .cloned()
            .collect();
        a.sel = keep.into_iter().collect();
        if a.cursor.as_deref().is_some_and(|c| !ids.contains(c)) {
            a.cursor = None;
        }
        // Shift+↑↓ extends from the anchor: one that went is the cursor now.
        if a.anchor.as_deref().is_some_and(|c| !ids.contains(c)) {
            a.anchor = a.cursor.clone();
        }
        // The row being edited is not drawn any more (done, moved, filtered
        // out): its edit ends with what was typed, not left open with no
        // field (agy 2차 #9). flush_inline refreshes again with no edit.
        let gone = a.edit.as_deref().is_some_and(|e| !ids.contains(e));
        if gone {
            drop(a);
            crate::tree_ui::flush_inline(app);
            return;
        }
        a.built = built;
        let empty = !a
            .built
            .iter()
            .any(|b| b.row.kind == 0 || b.row.kind == 3 || b.row.kind == 2);
        a.ui.set_empty(empty);
        let et = empty_text(&a);
        a.ui.set_empty_text(et.into());
        a.ui.set_show_list(show_list(&a));
        a.ui.set_at_list(matches!(a.at, Where::List(_)));
        a.ui.set_filtering(a.filter_ids.is_some());
    }
    let was = app.borrow().board.on;
    build_board(app);
    let lost = {
        let a = app.borrow();
        // The board came or went: the dragged row was made anew.
        a.board.on != was
            || a.drag.as_ref().is_some_and(|d| {
                let shown =
                    |b: &[Built]| b.iter().any(|x| x.task.as_deref() == Some(d.id.as_str()));
                !(shown(&a.built) || a.board.built.values().any(|v| shown(v)))
            })
    };
    if lost {
        crate::tree_ui::cancel_drag(app);
    }
    // Rows that changed state (selection, cursor) are rebuilt with flags.
    mark(app);
    render(app);
    side(app);
    heading(app);
}

/// Selection, cursor and move flags on the built rows (no store reads).
pub fn mark(app: &Shared) {
    let mut a = app.borrow_mut();
    let a = &mut *a;
    for b in &mut a.built {
        if let Some(id) = &b.task {
            b.row.selected = !crate::platform::MOBILE && a.sel.contains(id);
            b.row.cursor = !crate::platform::MOBILE && a.cursor.as_deref() == Some(id.as_str());
            b.row.moving = a.moving.as_deref() == Some(id.as_str());
            b.row.fresh = a.fresh.contains(id);
            b.row.editing = a.edit.as_deref() == Some(id.as_str());
        }
    }
}

/// Places the rows and hands the window only those near the visible part.
pub fn render(app: &Shared) {
    if app.borrow().board.on {
        render_board(app);
        return;
    }
    let a = app.borrow();
    let mut y = 4.0f32;
    let mut placed: Vec<TaskRow> = Vec::with_capacity(a.built.len());
    let top = -a.ui.get_list_y() - 300.0;
    let bottom = -a.ui.get_list_y() + a.ui.get_list_height().max(400.0) + 300.0;
    let mut cursor_row = -1;
    for (i, b) in a.built.iter().enumerate() {
        // The row being edited stays made (its field holds the typing).
        if (y + b.h >= top && y <= bottom) || b.row.editing {
            // Only a row that is made can take a screen reader's focus.
            if b.row.cursor {
                cursor_row = i as i32;
            }
            let mut r = b.row.clone();
            r.y = y;
            r.index = i as i32;
            placed.push(r);
        }
        y += b.h;
    }
    a.ui.set_rows_height(y);
    a.ui.set_cursor_row(cursor_row);
    let m = a.rows.clone();
    let replace = a.replace_rows.get();
    drop(a);
    if replace {
        app.borrow().replace_rows.set(false);
        m.set_vec(placed);
    } else {
        sync_rows(&m, placed);
    }
}

fn row_key(r: &TaskRow) -> String {
    format!("{}:{}", r.kind, r.id)
}

/// Updates the window's rows by key: kept rows change in place (so their
/// place and state animate), gone rows go, new rows are added.
fn sync_rows(m: &Rc<VecModel<TaskRow>>, new: Vec<TaskRow>) {
    let mut want: std::collections::HashMap<String, TaskRow> =
        new.into_iter().map(|r| (row_key(&r), r)).collect();
    let mut order: Vec<String> = Vec::new();
    for i in (0..m.row_count()).rev() {
        let Some(old) = m.row_data(i) else { continue };
        match want.remove(&row_key(&old)) {
            Some(r) => {
                if r != old {
                    m.set_row_data(i, r);
                }
            }
            None => {
                m.remove(i);
            }
        }
    }
    order.extend(want.keys().cloned());
    order.sort();
    for k in order {
        if let Some(r) = want.remove(&k) {
            m.push(r);
        }
    }
}

/// The y of a task's row, and its height.
pub fn place_of(app: &App, id: &str) -> Option<(f32, f32)> {
    let mut y = 4.0f32;
    for b in &app.built {
        if b.task.as_deref() == Some(id) {
            return Some((y, b.h));
        }
        y += b.h;
    }
    None
}

/// Scrolls so the cursor's row is in view.
pub fn keep_in_view(app: &Shared) {
    let board = {
        let a = app.borrow();
        match (current_list(&a), a.cursor.as_deref()) {
            (Some(l), Some(c)) => place_of(&a, c).map(|(y, h)| (l.to_string(), y, h)),
            _ => None,
        }
    };
    if let Some((l, y, h)) = board {
        board_keep(app, &l, y, h);
        return;
    }
    if app.borrow().board.on {
        return;
    }
    let moved = {
        let a = app.borrow();
        let Some(c) = a.cursor.clone() else { return };
        let Some((y, h)) = place_of(&a, &c) else {
            return;
        };
        let view_h = a.ui.get_list_height();
        // Not laid out yet (before the window shows): no height to keep in.
        if view_h <= 1.0 {
            return;
        }
        let top = -a.ui.get_list_y();
        if y < top + 4.0 {
            a.ui.set_list_y(-(y - 8.0).max(0.0));
            true
        } else if y + h > top + view_h - 4.0 {
            a.ui.set_list_y(-(y + h - view_h + 8.0).max(0.0));
            true
        } else {
            false
        }
    };
    if moved {
        render(app);
    }
}

/// The side bar: five views, then the lists.
/// The views above the LISTS heading in the sidebar (rows of 32 px).
pub const SIDE_VIEWS: usize = 7;
/// The Create button above them (Google Tasks' "만들기").
pub const SIDE_TOP: f32 = 56.0;
/// A view's or list's row: taller for a finger (parts.slint SideItemView).
pub const SIDE_ROW: f32 = if crate::platform::MOBILE { 40.0 } else { 32.0 };

pub fn side(app: &Shared) {
    let a = app.borrow();
    let now = crate::now_ms();
    // The views count the ticked lists only (what their filter shows).
    // A narrow window shows one list: its panel counts that list (§25.4).
    let one = match &a.at {
        Where::List(l) if !a.ui.get_board_fits() => Some(l.clone()),
        _ => None,
    };
    let n_of = |v: View| -> usize {
        a.store
            .view(v, now, a.shared.week_start)
            .iter()
            .flat_map(|g| g.rows.iter())
            .filter(|r| {
                let id = &a.store.lists[r.list].list.id;
                match &one {
                    Some(l) => id == l,
                    None => !a.hidden.contains(id),
                }
            })
            .count()
    };
    let (today_n, overdue_n) = (n_of(View::Today), n_of(View::Overdue));
    let counts = glasslet_todo_core::due::open_counts(&a.store);
    let mut items = vec![
        SideItem {
            id: "create".into(),
            kind: 3,
            label: t("Create").into(),
            ..SideItem::default()
        },
        // The views and search under one heading (기현님: "필터").
        SideItem {
            id: "h:filters".into(),
            kind: 2,
            label: t("FILTERS").into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:all".into(),
            kind: 0,
            label: t("All tasks").into(),
            icon: crate::icon(&a, "all"),
            key: "5".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:starred".into(),
            kind: 0,
            label: t("Starred tasks").into(),
            icon: crate::icon(&a, "starred"),
            count: n_of(View::Starred) as i32,
            key: "6".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:today".into(),
            kind: 0,
            label: t("Today").into(),
            icon: crate::icon(&a, "today"),
            count: today_n as i32,
            key: "1".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:upcoming".into(),
            kind: 0,
            label: t("Upcoming").into(),
            icon: crate::icon(&a, "upcoming"),
            key: "2".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:overdue".into(),
            kind: 0,
            label: t("Overdue").into(),
            icon: crate::icon(&a, "overdue"),
            count: overdue_n as i32,
            danger: overdue_n > 0,
            key: "3".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "v:done".into(),
            kind: 0,
            label: t("Finished").into(),
            icon: crate::icon(&a, "done"),
            key: "4".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "search".into(),
            kind: 0,
            label: t("Search").into(),
            key: "/".into(),
            ..SideItem::default()
        },
        SideItem {
            id: "h:lists".into(),
            kind: 2,
            label: t("LISTS").into(),
            ..SideItem::default()
        },
    ];
    debug_assert_eq!(
        items.iter().filter(|x| x.kind == 0).count(),
        SIDE_VIEWS,
        "start_list_edit places its field by this"
    );
    for e in &a.store.lists {
        let l = &e.list;
        items.push(SideItem {
            id: format!("l:{}", l.id).into(),
            kind: 1,
            label: l.name.clone().into(),
            count: counts.get(&l.id).copied().unwrap_or(0) as i32,
            accent: accent(&a, &l.tint),
            mark: a
                .store
                .conflicts
                .iter()
                .any(|c| c.list.as_deref() == Some(l.id.as_str())),
            // In All tasks or not (Google Tasks' boxes).
            boxed: true,
            checked: !a.hidden.contains(&l.id),
            ..SideItem::default()
        });
    }
    // Two picks at once (§25.3): the filter has the band, the list with
    // the focus its own mark.
    let cur = match &a.search {
        Some(_) => "search".to_string(),
        None => format!("v:{}", crate::view_word(a.filter)),
    };
    let list_cur = match &a.at {
        Where::List(l) => format!("l:{l}"),
        _ => String::new(),
    };
    a.ui.set_side_list(list_cur.into());
    let mut y = 0.0f32;
    let mut band = -1.0f32;
    for it in &items {
        let h = match it.kind {
            2 => 26.0,
            3 => SIDE_TOP,
            _ => SIDE_ROW,
        };
        if it.id == cur.as_str() {
            band = y;
        }
        y += h;
    }
    a.ui.set_side_band_y(band);
    a.ui.set_side_current(cur.into());
    a.ui.set_side_items(model(items));
}

pub fn heading(app: &Shared) {
    let a = app.borrow();
    // The board is named by its filter; one list by its name, and the
    // filter on it (§25.4: "장보기 · 오늘").
    let h = match (&a.search, &a.at) {
        // A narrow window searches the list shown: its name says where.
        (Some(_), Where::List(l)) if !a.board.on => format!(
            "{} · {}",
            a.store.list(l).map(|l| l.name.as_str()).unwrap_or(""),
            t("Search")
        ),
        (Some(_), _) => t("Search").to_string(),
        (None, Where::View(v)) => crate::view_name(*v).to_string(),
        (None, Where::List(_)) if a.board.on => crate::view_name(a.filter).to_string(),
        (None, Where::List(l)) => {
            let name = a.store.list(l).map(|l| l.name.clone()).unwrap_or_default();
            if a.filter == View::All {
                name
            } else {
                format!("{name} · {}", crate::view_name(a.filter))
            }
        }
    };
    a.ui.set_heading(h.into());
}

/// The detail panel from the task it shows.
pub fn fill_detail(app: &Shared) {
    let a = app.borrow();
    let Some(id) = a.detail.clone() else { return };
    let Some((li, at)) = a.store.find(&id) else {
        return;
    };
    let Some(t0) = a.store.task(li, at) else {
        return;
    };
    let now = crate::now_ms();
    let today = today(&a);
    let list = &a.store.lists[li].list;
    let ui = &a.ui;
    if !a.detail_dirty.contains("title") {
        ui.set_d_title(t0.title.clone().into());
    }
    if !a.detail_dirty.contains("note") {
        ui.set_d_note(t0.note.clone().into());
    }
    if !a.detail_dirty.contains("tags") {
        ui.set_d_tags(t0.tags.join(" ").into());
    }
    match t0.due {
        Some(d) => {
            ui.set_d_due(due_text(&a, &Due::day(d.date), today).into());
            ui.set_d_due_on(true);
            ui.set_d_overdue(!t0.done && d.overdue(now, &a.store.zone));
            ui.set_d_time(
                d.time
                    .map(|(h, m)| hm(h, m, a.shared.h24))
                    .unwrap_or_else(|| t("Any time").into())
                    .into(),
            );
            ui.set_d_time_on(d.time.is_some());
        }
        None => {
            ui.set_d_due(t("No due").into());
            ui.set_d_due_on(false);
            ui.set_d_overdue(false);
            ui.set_d_time_on(false);
        }
    }
    ui.set_d_remind(
        t0.remind
            .as_ref()
            .map(|r| remind_text(&a, r.text()))
            .unwrap_or_else(|| t("No reminder").into())
            .into(),
    );
    ui.set_d_remind_on(t0.remind.is_some());
    ui.set_d_list(list.name.clone().into());
    ui.set_d_list_accent(accent(&a, &list.tint));
    ui.set_d_star(t0.star);
    ui.set_d_done(t0.done);
    let (ticked, all) = glasslet_todo_core::extra::steps(&t0.note);
    ui.set_d_steps(if all > 0 {
        tf(
            "Steps {} of {} done",
            &[&ticked.to_string(), &all.to_string()],
        )
        .into()
    } else {
        SharedString::new()
    });
    let when = |s: &str| {
        glasslet_todo_core::model::ms_of(Some(s))
            .map(|ms| glasslet_shell::time::when(ms, lang(), true))
            .unwrap_or_default()
    };
    let mut meta = tf("Made {}", &[&when(&t0.created)]);
    if let Some(d) = &t0.done_at
        && t0.done
    {
        meta += &format!(" · {}", tf("Finished {}", &[&when(d)]));
    }
    ui.set_d_meta(meta.into());
}
