//! What the window shows: the month grid, the day pop-up, the list and the
//! today panel, the calendar panel (DAY-DESIGN §3, §6–§8).

use glasslet_cal_core::Date;
use glasslet_cal_core::lunar;
use glasslet_day_core::expand::Occurrence;
use glasslet_day_core::time::{Zone, day_ms, from_ms};
use glasslet_day_core::todo::DueItem;
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::i18n::{lang, t, tf};
use glasslet_day_core::event::Moment;

use crate::{
    App, CalRow, CellChip, DateCell, DayRow, DayWindow, GridBand, GridBlock, GridDay, MonthCell,
    Shared, Tint, Tints,
};

pub fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

pub fn tint_named(all: &[Tint], name: &str) -> Tint {
    all.iter()
        .find(|t| t.name == name)
        .cloned()
        .unwrap_or_else(|| all.get(2).cloned().unwrap_or_default())
}

/// A calendar's accent colour.
pub fn accent(ui: &DayWindow, tint: &str) -> Color {
    let all: Vec<Tint> = ui.global::<Tints>().get_all().iter().collect();
    tint_named(&all, tint).accent
}

pub fn today() -> Date {
    from_ms(glasslet_shell::time::now_ms(), &Zone::Floating).date
}

const KO_WD: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];
const EN_WD: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub fn wd_name(w: u8) -> &'static str {
    if lang() == "ko" {
        KO_WD[w as usize % 7]
    } else {
        EN_WD[w as usize % 7]
    }
}

/// "12월 24일 (목)" / "Thu, Dec 24".
pub fn day_text(d: Date) -> String {
    const EN_M: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    if lang() == "ko" {
        format!("{}월 {}일 ({})", d.m, d.d, wd_name(d.weekday()))
    } else {
        format!(
            "{}, {} {}",
            wd_name(d.weekday()),
            EN_M[(d.m - 1) as usize],
            d.d
        )
    }
}

/// Year added when not this year.
pub fn day_text_y(d: Date) -> String {
    if d.y == today().y {
        day_text(d)
    } else if lang() == "ko" {
        format!("{}년 {}", d.y, day_text(d))
    } else {
        format!("{}, {}", day_text(d), d.y)
    }
}

pub fn month_title(y: i32, m: u8) -> String {
    const EN_M: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    if lang() == "ko" {
        format!("{y}년 {m}월")
    } else {
        format!("{} {y}", EN_M[(m - 1) as usize])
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

/// An occurrence's time for a row: "15:00–16:00", "종일", "~ 12/26".
pub fn occ_time(o: &Occurrence, on: Date, h24: bool) -> String {
    let (a, b) = o.days();
    if o.all_day() {
        return if a == b {
            t("All day").into()
        } else {
            format!("{}/{}–{}/{}", a.m, a.d, b.m, b.d)
        };
    }
    let s = from_ms(o.start_ms, &Zone::Floating);
    let e = from_ms(o.end_ms, &Zone::Floating);
    if s.date != on {
        return format!("~ {}", hm(e.h, e.m, h24));
    }
    if o.end_ms <= o.start_ms {
        return hm(s.h, s.m, h24);
    }
    format!("{}–{}", hm(s.h, s.m, h24), hm(e.h, e.m, h24))
}

/// The lunar note of a day by the setting (1: the 1st, 15th and a leap
/// month's start; 2: every day).
fn lunar_note(d: Date, mode: i32) -> String {
    if mode == 0 {
        return String::new();
    }
    let Some(l) = lunar::to_lunar(d) else {
        return String::new();
    };
    if mode == 2 || l.day == 1 || l.day == 15 {
        let leap = if l.leap {
            if lang() == "ko" { "윤" } else { "L" }
        } else {
            ""
        };
        format!(
            "{}{leap}{}.{}",
            if lang() == "ko" { "음 " } else { "" },
            l.month,
            l.day
        )
    } else {
        String::new()
    }
}

fn hidden(a: &App) -> Vec<String> {
    a.settings.hidden.clone()
}

/// Occurrences overlapping [from, to) days, with calendar ids.
/// The shown occurrences with their calendar. Their `uid` is the event's
/// key (`<cal>/<uid>`): the same UID may be in two calendars, and every
/// id the view hands out names the copy it shows.
pub fn occs(a: &App, from: Date, to: Date) -> Vec<(Occurrence, String)> {
    let mut v = a.store.occurrences(day_ms(from), day_ms(to), &hidden(a));
    for (o, cal) in &mut v {
        o.uid = glasslet_day_core::store::key(cal, &o.uid);
    }
    v
}

pub fn dues(a: &App, from: Date, to: Date) -> Vec<DueItem> {
    if !a.settings.todos {
        return Vec::new();
    }
    a.todo.due_between(from, to)
}

fn conflict(a: &App, k: &str) -> bool {
    match a.store.split_key(k) {
        (Some(cal), uid) => a.store.is_conflict(cal, uid),
        (None, uid) => a.store.conflicts.iter().any(|c| c.uid == uid),
    }
}

pub fn cal_tint(a: &App, cal: &str) -> String {
    a.store
        .cal(cal)
        .map(|c| c.tint.clone())
        .unwrap_or_else(|| "azalea".into())
}

// ---------------------------------------------------------------- month

pub fn refresh_month(app: &Shared) {
    let a = app.borrow();
    let ui = &a.ui;
    let (y, m) = a.month;
    let ws = a.shared.week_start;
    let grid = glasslet_cal_core::month_grid(y, m, ws);
    let from = grid[0];
    let to = grid[41].add_days(1);
    let all = occs(&a, from, to);
    let due = dues(&a, from, to.add_days(-1));
    let today = today();
    let h24 = a.shared.h24;
    // V: the moving event is drawn where it is going (§9, §12).
    let moving = a.moving.as_ref().map(|mv| mv.id.clone());
    let shift_days = a
        .moving
        .as_ref()
        .map_or(0, |mv| mv.to.date().days() - mv.from.date().days());
    let mut cells = Vec::with_capacity(42);
    let mut empty = true;
    for (i, d) in grid.iter().enumerate() {
        let hol = if a.settings.holidays {
            a.holidays.in_year(d.y).into_iter().find(|h| h.date == *d)
        } else {
            None
        };
        let mut chips: Vec<CellChip> = Vec::new();
        let mut count = 0;
        for (o, cal) in &all {
            let (s, e) = o.days();
            let is_moving = moving.as_deref() == Some(&o.id());
            let (s, e) = if is_moving {
                (s.add_days(shift_days), e.add_days(shift_days))
            } else {
                (s, e)
            };
            if *d < s || *d > e {
                continue;
            }
            count += 1;
            if d.m == m {
                empty = false;
            }
            let w = from_ms(
                o.start_ms
                    + if is_moving {
                        shift_days * 86_400_000
                    } else {
                        0
                    },
                &Zone::Floating,
            );
            let multi = s != e;
            chips.push(CellChip {
                id: o.id().into(),
                title: o.title.clone().into(),
                time: if crate::platform::phone() || o.all_day() || (multi && *d != s) {
                    SharedString::new()
                } else {
                    hm(w.h, w.m, h24).into()
                },
                accent: accent(ui, &cal_tint(&a, cal)),
                join_left: multi && *d != s && i % 7 != 0,
                join_right: multi && *d != e && i % 7 != 6,
                all_day: o.all_day() || multi,
                moving: is_moving,
            });
        }
        let todos = due.iter().filter(|t| t.due == *d).count() as i32;
        let wd = d.weekday();
        let kind = if wd == 6 || hol.is_some() {
            2
        } else if wd == 5 {
            1
        } else {
            0
        };
        let room = 6usize;
        let more = (count - room as i32).max(0);
        chips.truncate(room);
        let spoken = format!(
            "{}{}{}",
            day_text_y(*d),
            hol.as_ref()
                .map(|h| format!(
                    ", {}",
                    if lang() == "ko" {
                        &h.name_ko
                    } else {
                        &h.name_en
                    }
                ))
                .unwrap_or_default(),
            if count > 0 {
                tf(", {} events", &[&count.to_string()])
            } else {
                String::new()
            }
        );
        cells.push(MonthCell {
            day: i32::from(d.d),
            dim: d.m != m,
            today: *d == today,
            sel: *d == a.cursor,
            kind,
            lunar: lunar_note(*d, a.settings.lunar).into(),
            holiday: hol
                .map(|h| if lang() == "ko" { h.name_ko } else { h.name_en })
                .unwrap_or_default()
                .into(),
            chips: model(chips),
            more,
            todos,
            spoken: spoken.into(),
        });
    }
    // The grid's "+N" counts what does not fit the cell height; the cell
    // view shows as many chips as fit (chip-room), so "more" is a floor.
    // A screen reader's focus follows the key cursor's cell.
    ui.set_cursor_cell(cells.iter().position(|c| c.sel).map_or(-1, |i| i as i32));
    ui.set_cells(model(cells));
    ui.set_month_empty(empty);
    ui.set_hint(
        t(if crate::platform::MOBILE {
            "Tap + to add an event"
        } else {
            "Press C to add an event"
        })
        .into(),
    );
    let wds: Vec<SharedString> = (0..7)
        .map(|i| SharedString::from(wd_name(((ws as usize + i) % 7) as u8)))
        .collect();
    let kinds: Vec<i32> = (0..7)
        .map(|i| match (ws as usize + i) % 7 {
            6 => 2,
            5 => 1,
            _ => 0,
        })
        .collect();
    ui.set_weekdays(model(wds));
    ui.set_weekday_kinds(model(kinds));
}

/// The rows of one day (the pop-up).
pub fn day_rows(a: &App, d: Date) -> (Vec<DayRow>, Vec<String>) {
    let ui = &a.ui;
    let mut rows = Vec::new();
    let mut ids = Vec::new();
    for (o, cal) in occs(a, d, d.add_days(1)) {
        let name = a
            .store
            .cal(&cal)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        let id = o.id();
        rows.push(DayRow {
            kind: 1,
            id: id.clone().into(),
            title: o.title.clone().into(),
            time: occ_time(&o, d, a.shared.h24).into(),
            sub: if o.location.is_empty() {
                name.into()
            } else {
                format!("{name} · {}", o.location).into()
            },
            accent: accent(ui, &cal_tint(a, &cal)),
            done: false,
            recurring: o.recurring,
            sel: a.sel.as_deref() == Some(&id),
            today: false,
            conflict: conflict(a, &o.uid),
        });
        ids.push(id);
    }
    for t in dues(a, d, d) {
        let id = format!("todo:{}", t.id);
        rows.push(DayRow {
            kind: 2,
            id: id.clone().into(),
            title: t.title.clone().into(),
            time: t
                .time
                .map(|(h, m)| hm(h, m, a.shared.h24))
                .unwrap_or_default()
                .into(),
            sub: t.list.1.clone().into(),
            accent: accent(ui, &t.tint),
            done: t.done,
            recurring: t.recurring,
            sel: a.sel.as_deref() == Some(&id),
            today: false,
            conflict: false,
        });
        ids.push(id);
    }
    (rows, ids)
}

pub fn refresh_day(app: &Shared) {
    let (rows, ids) = {
        let a = app.borrow();
        day_rows(&a, a.cursor)
    };
    let mut a = app.borrow_mut();
    let d = a.cursor;
    let col_row = glasslet_cal_core::month_grid(a.month.0, a.month.1, a.shared.week_start)
        .iter()
        .position(|x| *x == d)
        .map_or(-1, |i| i as i32);
    a.ui.set_day_cell(col_row);
    a.ui.set_day_title(day_text_y(d).into());
    if rows.is_empty() {
        a.ui.set_day_rows(model(vec![DayRow {
            kind: 4,
            title: t("No events this day").into(),
            ..DayRow::default()
        }]));
    } else {
        a.ui.set_day_rows(model(rows));
    }
    a.day_ids = ids;
}

// ---------------------------------------------------------------- list

/// The list from `list_from` (or the today panel: overdue tasks, today,
/// tomorrow, the next 7 days).
pub fn refresh_list(app: &Shared) {
    let mut a = app.borrow_mut();
    let today = today();
    let compact = a.compact;
    let (from, to) = if compact {
        (today, today.add_days(9))
    } else {
        (a.list_from, a.list_to)
    };
    let all = occs(&a, from, to);
    let due = dues(&a, from, to.add_days(-1));
    let h24 = a.shared.h24;
    let query = a.search.clone();
    let mut rows: Vec<DayRow> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    if !compact && a.list_from > today.add_days(-3650) && query.is_empty() {
        rows.push(DayRow {
            kind: 3,
            id: "earlier".into(),
            title: t("Show earlier events").into(),
            ..DayRow::default()
        });
        ids.push("earlier".into());
    }
    if compact {
        // Overdue tasks first (§3.5).
        let late: Vec<DueItem> = if a.settings.todos {
            a.todo
                .due_between(today.add_days(-60), today.add_days(-1))
                .into_iter()
                .filter(|t| !t.done)
                .collect()
        } else {
            vec![]
        };
        if !late.is_empty() {
            rows.push(DayRow {
                kind: 0,
                title: t("Overdue tasks").into(),
                conflict: true,
                ..DayRow::default()
            });
            ids.push(String::new());
            for t in late {
                let id = format!("todo:{}", t.id);
                rows.push(DayRow {
                    kind: 2,
                    id: id.clone().into(),
                    title: t.title.into(),
                    time: format!("{}/{}", t.due.m, t.due.d).into(),
                    sub: t.list.1.into(),
                    accent: accent(&a.ui, &t.tint),
                    sel: a.sel.as_deref() == Some(&id),
                    ..DayRow::default()
                });
                ids.push(id);
            }
        }
    }
    let mut d = from;
    let ui = a.ui.clone_strong();
    while d < to {
        let day: Vec<&(Occurrence, String)> = all
            .iter()
            .filter(|(o, _)| {
                let (s, e) = o.days();
                // Multi-day: on its first day, or the window's first day.
                (s == d || (s < d && d == from)) && d <= e
            })
            .collect();
        let tasks: Vec<&DueItem> = due.iter().filter(|t| t.due == d).collect();
        let day: Vec<&(Occurrence, String)> = day
            .into_iter()
            .filter(|(o, _)| {
                query.is_empty()
                    || glasslet_memo_core::search::find(&o.title, &query).is_some()
                    || glasslet_memo_core::search::find(&o.location, &query).is_some()
            })
            .collect();
        let tasks: Vec<&DueItem> = tasks
            .into_iter()
            .filter(|t| {
                query.is_empty() || glasslet_memo_core::search::find(&t.title, &query).is_some()
            })
            .collect();
        let head_always = compact && (d == today || d == today.add_days(1));
        if !day.is_empty() || !tasks.is_empty() || head_always {
            let head = if d == today {
                format!("{} · {}", t("Today"), day_text(d))
            } else if d == today.add_days(1) {
                format!("{} · {}", t("Tomorrow"), day_text(d))
            } else {
                day_text_y(d)
            };
            rows.push(DayRow {
                kind: 0,
                title: head.into(),
                today: d == today,
                ..DayRow::default()
            });
            ids.push(String::new());
            if day.is_empty() && tasks.is_empty() {
                rows.push(DayRow {
                    kind: 4,
                    title: t("Nothing planned").into(),
                    ..DayRow::default()
                });
                ids.push(String::new());
            }
        }
        for (o, cal) in day {
            let id = o.id();
            let name = a.store.cal(cal).map(|c| c.name.clone()).unwrap_or_default();
            rows.push(DayRow {
                kind: 1,
                id: id.clone().into(),
                title: o.title.clone().into(),
                time: occ_time(o, d, h24).into(),
                sub: if o.location.is_empty() {
                    name.into()
                } else {
                    format!("{name} · {}", o.location).into()
                },
                accent: accent(&ui, &cal_tint(&a, cal)),
                recurring: o.recurring,
                sel: a.sel.as_deref() == Some(&id),
                conflict: conflict(&a, &o.uid),
                ..DayRow::default()
            });
            ids.push(id);
        }
        for t in tasks {
            let id = format!("todo:{}", t.id);
            rows.push(DayRow {
                kind: 2,
                id: id.clone().into(),
                title: t.title.clone().into(),
                time: t
                    .time
                    .map(|(h, m)| hm(h, m, h24))
                    .unwrap_or_default()
                    .into(),
                sub: t.list.1.clone().into(),
                accent: accent(&ui, &t.tint),
                done: t.done,
                recurring: t.recurring,
                sel: a.sel.as_deref() == Some(&id),
                ..DayRow::default()
            });
            ids.push(id);
        }
        d = d.add_days(1);
    }
    let only_earlier = rows.iter().all(|r| r.kind == 3);
    if only_earlier {
        rows.clear();
        ids.clear();
    }
    a.ui.set_list_empty(if query.is_empty() {
        t("No events coming up").into()
    } else {
        t("Nothing found").into()
    });
    a.ui.set_rows(model(rows));
    a.list_ids = ids;
}

// ---------------------------------------------------------------- the rest

pub fn refresh_cals(app: &Shared) {
    let a = app.borrow();
    let def = a.store.default_cal().map(|c| c.id.clone());
    let rows: Vec<CalRow> = a
        .store
        .cals
        .iter()
        .map(|c| CalRow {
            id: c.id.clone().into(),
            name: c.name.clone().into(),
            accent: accent(&a.ui, &c.tint),
            shown: !a.settings.hidden.contains(&c.id),
            default: def.as_deref() == Some(c.id.as_str()),
            count: a.store.items.iter().filter(|i| i.cal == c.id).count() as i32,
        })
        .collect();
    a.ui.set_cal_rows(model(rows));
    a.ui.set_show_holidays(a.settings.holidays);
    a.ui.set_show_todos(a.settings.todos);
}

pub fn refresh_header(app: &Shared) {
    let a = app.borrow();
    let ui = &a.ui;
    ui.set_view(a.settings.view.clone().into());
    let p = if a.compact && list_on(&a) {
        day_text_y(today())
    } else if is_grid(&a.settings.view) {
        let (from, n) = grid_range(&a);
        if n == 1 {
            day_text_y(from)
        } else {
            grid_title(from, n)
        }
    } else if a.settings.view == "month" {
        month_title(a.month.0, a.month.1)
    } else if !a.search.is_empty() {
        tf("Search: {}", &[&a.search])
    } else {
        format!("{} ~", day_text_y(a.cursor))
    };
    ui.set_period(p.into());
}

pub fn refresh_all(app: &Shared) {
    crate::pointer::check_cards(app);
    refresh_header(app);
    let (view, compact, day_open, grid) = {
        let a = app.borrow();
        (
            a.settings.view.clone(),
            a.compact,
            a.ui.get_day_open(),
            grid_on(&a),
        )
    };
    if view == "month" && !compact {
        refresh_month(app);
        if day_open {
            refresh_day(app);
        }
    } else if grid {
        refresh_grid(app);
    } else {
        refresh_list(app);
    }
    refresh_cals(app);
    refresh_mini(app);
}

// ---------------------------------------------------------------- the small month

/// A month's 42 cells for the date picker and the side bar's small month:
/// holidays and Sundays red, Saturdays blue, today ringed, `picked` filled.
pub fn date_cells(a: &App, y: i32, m: u8, picked: Option<Date>, lunar_on: bool) -> Vec<DateCell> {
    let today = today();
    glasslet_cal_core::month_grid(y, m, a.shared.week_start)
        .iter()
        .map(|d| {
            let hol = a.holidays.is_holiday(*d);
            let l = if lunar_on {
                lunar::to_lunar(*d)
                    .filter(|l| l.day == 1 || l.day == 15)
                    .map(|l| format!("{}.{}", l.month, l.day))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            DateCell {
                day: i32::from(d.d),
                dim: d.m != m,
                today: *d == today,
                picked: Some(*d) == picked,
                kind: if d.weekday() == 6 || hol {
                    2
                } else if d.weekday() == 5 {
                    1
                } else {
                    0
                },
                lunar: l.into(),
                spoken: day_text_y(*d).into(),
            }
        })
        .collect()
}

/// The side bar's small month (GCAL-PARITY §H): it follows the cursor's
/// month until « ‹ › » step it; the days a time grid shows are a band.
pub fn refresh_mini(app: &Shared) {
    let mut a = app.borrow_mut();
    if a.mini_seen != a.cursor {
        a.mini_seen = a.cursor;
        a.mini_month = (a.cursor.y, a.cursor.m);
    }
    let (y, m) = a.mini_month;
    let cells = date_cells(&a, y, m, Some(a.cursor), false);
    let grid = glasslet_cal_core::month_grid(y, m, a.shared.week_start);
    let (mut ra, mut rb) = (-1, -1);
    if grid_on(&a) {
        let (from, n) = grid_range(&a);
        if n > 1 {
            let to = from.add_days(n - 1);
            let inside: Vec<usize> = grid
                .iter()
                .enumerate()
                .filter(|(_, d)| **d >= from && **d <= to)
                .map(|(i, _)| i)
                .collect();
            if let (Some(f), Some(l)) = (inside.first(), inside.last()) {
                ra = *f as i32;
                rb = *l as i32;
            }
        }
    }
    // A dot on every day with an event (shown calendars), 기현님 2026-12-08.
    let all = occs(&a, grid[0], grid[41].add_days(1));
    let busy: Vec<bool> = grid
        .iter()
        .map(|d| {
            all.iter().any(|(o, _)| {
                let (s, e) = o.days();
                s <= *d && *d <= e
            })
        })
        .collect();
    let ws = a.shared.week_start;
    let ui = &a.ui;
    ui.set_mini_busy(model(busy));
    ui.set_mini_cells(model(cells));
    ui.set_mini_title(month_title(y, m).into());
    ui.set_mini_a(ra);
    ui.set_mini_b(rb);
    let wds: Vec<SharedString> = (0..7)
        .map(|i| SharedString::from(wd_name(((ws as usize + i) % 7) as u8)))
        .collect();
    let kinds: Vec<i32> = (0..7)
        .map(|i| match (ws as usize + i) % 7 {
            6 => 2,
            5 => 1,
            _ => 0,
        })
        .collect();
    ui.set_weekdays(model(wds));
    ui.set_weekday_kinds(model(kinds));
}

// ---------------------------------------------------------------- week, 4 days, day

/// Days in the "4day" view: four on a desktop (and a wide touch window),
/// three in the phone's layout (Google Calendar's 3-day view; the saved
/// name stays "4day", so a synced setting means the same view on both).
pub fn span() -> i64 {
    if crate::platform::phone() { 3 } else { 4 }
}

/// The time grid is on screen: a narrow window (under 520 px) keeps the
/// 1-day and 4-day grids; its week and month give way to the today list
/// (기현님, 2026-12-08).
pub fn grid_on(a: &App) -> bool {
    is_grid(&a.settings.view) && (!a.compact || matches!(a.settings.view.as_str(), "day" | "4day"))
}

/// The list is on screen (the list view, or a narrow window's today list).
pub fn list_on(a: &App) -> bool {
    a.settings.view == "list" || (a.compact && !grid_on(a))
}

/// True for the views with a time grid.
pub fn is_grid(view: &str) -> bool {
    matches!(view, "week" | "4day" | "day")
}

/// The first day and the number of days the grid shows.
pub fn grid_range(a: &App) -> (Date, i64) {
    match a.settings.view.as_str() {
        "week" => {
            let back =
                (i64::from(a.cursor.weekday()) - i64::from(a.shared.week_start % 7)).rem_euclid(7);
            (a.cursor.add_days(-back), 7)
        }
        "4day" => (a.grid_from.unwrap_or(a.cursor), span()),
        _ => (a.cursor, 1),
    }
}

/// Lays out one day's timed pieces side by side where they overlap:
/// (index, lane, lanes).
fn lanes(pieces: &[(f32, f32)]) -> Vec<(usize, i32, i32)> {
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|&a, &b| {
        pieces[a]
            .0
            .total_cmp(&pieces[b].0)
            .then(pieces[b].1.total_cmp(&pieces[a].1))
    });
    let mut out = vec![(0usize, 0i32, 1i32); pieces.len()];
    let mut group: Vec<usize> = Vec::new();
    let mut group_end = f32::MIN;
    let mut lane_ends: Vec<f32> = Vec::new();
    let flush =
        |group: &mut Vec<usize>, lane_ends: &mut Vec<f32>, out: &mut Vec<(usize, i32, i32)>| {
            let n = lane_ends.len().max(1) as i32;
            for &g in group.iter() {
                out[g].2 = n;
            }
            group.clear();
            lane_ends.clear();
        };
    for &i in &order {
        let (s, e) = pieces[i];
        if s >= group_end && !group.is_empty() {
            flush(&mut group, &mut lane_ends, &mut out);
        }
        let lane = match lane_ends.iter().position(|&end| end <= s) {
            Some(l) => {
                lane_ends[l] = e;
                l
            }
            None => {
                lane_ends.push(e);
                lane_ends.len() - 1
            }
        };
        out[i] = (i, lane as i32, 1);
        group.push(i);
        group_end = if group.len() == 1 {
            e
        } else {
            group_end.max(e)
        };
    }
    flush(&mut group, &mut lane_ends, &mut out);
    out
}

pub fn refresh_grid(app: &Shared) {
    // A press on the hours holds its block: no redraw until it is up.
    if app.borrow().drag.is_some() {
        return;
    }
    let a = app.borrow();
    let ui = &a.ui;
    let (from, n) = grid_range(&a);
    let to = from.add_days(n);
    let all = occs(&a, from, to);
    let due = dues(&a, from, to.add_days(-1));
    let today = today();
    let h24 = a.shared.h24;
    let moving = a.moving.as_ref().map(|mv| (mv.id.clone(), mv.to));
    // Day heads.
    let days: Vec<GridDay> = (0..n)
        .map(|i| {
            let d = from.add_days(i);
            let hol = if a.settings.holidays {
                a.holidays.in_year(d.y).into_iter().find(|h| h.date == d)
            } else {
                None
            };
            let wd = d.weekday();
            GridDay {
                label: wd_name(wd).into(),
                num: i32::from(d.d),
                today: d == today,
                sel: d == a.cursor,
                kind: if wd == 6 || hol.is_some() {
                    2
                } else if wd == 5 {
                    1
                } else {
                    0
                },
                holiday: hol
                    .map(|h| if lang() == "ko" { h.name_ko } else { h.name_en })
                    .unwrap_or_default()
                    .into(),
                lunar: lunar_note(d, a.settings.lunar).into(),
                spoken: day_text_y(d).into(),
            }
        })
        .collect();
    // All-day and multi-day bands, packed in rows.
    let mut bands: Vec<GridBand> = Vec::new();
    let mut rows: Vec<Vec<(i64, i64)>> = Vec::new();
    let mut put = |c0: i64, c1: i64| -> i32 {
        for (r, used) in rows.iter_mut().enumerate() {
            if used.iter().all(|&(s, e)| c1 < s || c0 > e) {
                used.push((c0, c1));
                return r as i32;
            }
        }
        rows.push(vec![(c0, c1)]);
        rows.len() as i32 - 1
    };
    let mut timed: Vec<Vec<(f32, f32, usize)>> = vec![Vec::new(); n as usize];
    let mut blocks: Vec<GridBlock> = Vec::new();
    for (o, cal) in &all {
        let id = o.id();
        let (s, e) = o.days();
        let multi = s != e;
        let accent = accent(ui, &cal_tint(&a, cal));
        let is_moving = moving.as_ref().is_some_and(|(mid, _)| *mid == id);
        if o.all_day() || multi {
            // The same cut as the drag's ghost (drag::band_cols).
            let Some((c0, span)) = glasslet_day_core::drag::band_cols(s, e, from, n) else {
                continue;
            };
            let row = put(c0, c0 + span - 1);
            bands.push(GridBand {
                id: id.clone().into(),
                col: c0 as i32,
                span: span as i32,
                row,
                title: o.title.clone().into(),
                accent,
                sel: a.sel.as_deref() == Some(&id),
                task: false,
                done: false,
            });
            continue;
        }
        let (st, en) = match (moving.as_ref(), is_moving) {
            (Some((_, Moment::At(w))), true) => {
                let len = (o.end_ms - o.start_ms).max(0);
                let st = glasslet_day_core::time::to_ms(*w, &Zone::Floating);
                (st, st + len)
            }
            _ => (o.start_ms, o.end_ms),
        };
        let sw = from_ms(st, &Zone::Floating);
        let ew = from_ms(en, &Zone::Floating);
        let col = sw.date.days() - from.days();
        if !(0..n).contains(&col) {
            continue;
        }
        let top = f32::from(sw.h) * 60.0 + f32::from(sw.m);
        let end = if ew.date > sw.date {
            24.0 * 60.0
        } else {
            f32::from(ew.h) * 60.0 + f32::from(ew.m)
        };
        let len = (end - top).max(15.0);
        timed[col as usize].push((top, top + len, blocks.len()));
        blocks.push(GridBlock {
            id: id.clone().into(),
            col: col as i32,
            top,
            len,
            lane: 0,
            lanes: 1,
            title: o.title.clone().into(),
            time: format!("{}–{}", hm(sw.h, sw.m, h24), hm(ew.h, ew.m, h24)).into(),
            sub: o.location.clone().into(),
            accent,
            sel: a.sel.as_deref() == Some(&id),
            moving: is_moving,
            task: false,
            done: false,
        });
    }
    // Tasks: with a time in the grid, without one in the band.
    for t in &due {
        let col = t.due.days() - from.days();
        if !(0..n).contains(&col) {
            continue;
        }
        let id = format!("todo:{}", t.id);
        match t.time {
            Some((h, m)) => {
                let top = f32::from(h) * 60.0 + f32::from(m);
                timed[col as usize].push((top, top + 30.0, blocks.len()));
                blocks.push(GridBlock {
                    id: id.clone().into(),
                    col: col as i32,
                    top,
                    len: 30.0,
                    lane: 0,
                    lanes: 1,
                    title: t.title.clone().into(),
                    time: hm(h, m, h24).into(),
                    sub: t.list.1.clone().into(),
                    accent: accent(ui, &t.tint),
                    sel: a.sel.as_deref() == Some(&id),
                    moving: false,
                    task: true,
                    done: t.done,
                });
            }
            None => {
                let row = put(col, col);
                bands.push(GridBand {
                    id: id.clone().into(),
                    col: col as i32,
                    span: 1,
                    row,
                    title: t.title.clone().into(),
                    accent: accent(ui, &t.tint),
                    sel: a.sel.as_deref() == Some(&id),
                    task: true,
                    done: t.done,
                });
            }
        }
    }
    for col in &timed {
        let pieces: Vec<(f32, f32)> = col.iter().map(|p| (p.0, p.1)).collect();
        for (i, lane, nl) in lanes(&pieces) {
            let b = &mut blocks[col[i].2];
            b.lane = lane;
            b.lanes = nl;
        }
    }
    let now = from_ms(glasslet_shell::time::now_ms(), &Zone::Floating);
    let now_col = now.date.days() - from.days();
    ui.set_grid_days(model(days));
    ui.set_grid_band_rows(rows.len() as i32);
    ui.set_grid_bands(model(bands));
    ui.set_grid_blocks(model(blocks));
    ui.set_now_col(if (0..n).contains(&now_col) {
        now_col as i32
    } else {
        -1
    });
    ui.set_now_min(f32::from(now.h) * 60.0 + f32::from(now.m));
    let hours: Vec<SharedString> = (0..24)
        .map(|h| {
            if h24 {
                format!("{h:02}:00")
            } else {
                hm(h, 0, false)
            }
            .into()
        })
        .collect();
    ui.set_hours(model(hours));
    ui.set_hour_h(a.settings.hour_h as f32);
    let slot_col = a.cursor.days() - from.days();
    ui.set_slot_col(slot_col.clamp(0, n - 1) as i32);
    ui.set_slot_min(a.slot_min as f32);
    ui.set_slot_shown(a.slot_shown);
    ui.set_slot_label(
        format!(
            "{} {}",
            day_text_y(a.cursor),
            hm((a.slot_min / 60) as u8, (a.slot_min % 60) as u8, h24)
        )
        .into(),
    );
    // The zone as Google Calendar labels it: GMT+09.
    let off = glasslet_shell::time::local_offset_secs(glasslet_shell::time::now_ms() / 1000);
    let (sign, o) = if off < 0 { ('-', -off) } else { ('+', off) };
    let label = if o % 3600 == 0 {
        format!("GMT{sign}{:02}", o / 3600)
    } else {
        format!("GMT{sign}{:02}:{:02}", o / 3600, o % 3600 / 60)
    };
    ui.set_zone_label(label.into());
}

/// "2026년 12월" or "2026년 11–12월" for a grid's days.
pub fn grid_title(from: Date, n: i64) -> String {
    let last = from.add_days(n - 1);
    if (from.y, from.m) == (last.y, last.m) {
        month_title(from.y, from.m)
    } else if lang() == "ko" {
        if from.y == last.y {
            format!("{}년 {}–{}월", from.y, from.m, last.m)
        } else {
            format!("{}년 {}월 – {}년 {}월", from.y, from.m, last.y, last.m)
        }
    } else {
        format!(
            "{} – {}",
            month_title(from.y, from.m),
            month_title(last.y, last.m)
        )
    }
}
