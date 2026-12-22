//! What the window shows: the month grid, the day pop-up, the list and the
//! today panel, the calendar panel (DAY-DESIGN §3, §6–§8).

use glasslet_cal_core::Date;
use glasslet_cal_core::lunar;
use glasslet_day_core::expand::Occurrence;
use glasslet_day_core::time::{Zone, day_ms, from_ms};
use glasslet_day_core::todo::DueItem;
use glasslet_num::to_int;
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::i18n::{lang, t, tf};

use crate::app::{App, Shared};
use crate::{CalRow, CellChip, DateCell, DayRow, DayWindow, MonthCell, Tint, Tints};

mod grid;
use grid::grid_title;
pub use grid::{grid_on, grid_range, is_grid, list_on, refresh_grid, span};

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
        .map_or_else(|| "azalea".into(), |c| c.tint.clone())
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
        let todos = to_int::<i32>(due.iter().filter(|t| t.due == *d).count());
        let wd = d.weekday();
        let kind = if wd == 6 || hol.is_some() {
            2
        } else {
            i32::from(wd == 5)
        };
        let room = 6usize;
        let more = (count - to_int::<i32>(room)).max(0);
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
    ui.set_cursor_cell(
        cells
            .iter()
            .position(|c| c.sel)
            .map_or(-1, |i| to_int::<i32>(i)),
    );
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
        .map(|i| SharedString::from(wd_name(to_int::<u8>((ws as usize + i) % 7))))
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
        .map_or(-1, |i| to_int::<i32>(i));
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
            count: to_int::<i32>(a.store.items.iter().filter(|i| i.cal == c.id).count()),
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
                } else {
                    i32::from(d.weekday() == 5)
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
                ra = to_int::<i32>(*f);
                rb = to_int::<i32>(*l);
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
        .map(|i| SharedString::from(wd_name(to_int::<u8>((ws as usize + i) % 7))))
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
