//! The time grid: week, 4 days, day (GCAL-PARITY).

use glasslet_cal_core::Date;
use glasslet_day_core::event::Moment;
use glasslet_day_core::time::{Zone, from_ms};
use glasslet_num::{to_f32, to_index, to_int};
use slint::SharedString;

use super::{
    accent, cal_tint, day_text_y, dues, hm, lunar_note, model, month_title, occs, today, wd_name,
};
use crate::app::{App, Shared};
use crate::i18n::lang;
use crate::{GridBand, GridBlock, GridDay};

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
            let n = to_int::<i32>(lane_ends.len().max(1));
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
        let lane = if let Some(l) = lane_ends.iter().position(|&end| end <= s) {
            lane_ends[l] = e;
            l
        } else {
            lane_ends.push(e);
            lane_ends.len() - 1
        };
        out[i] = (i, to_int::<i32>(lane), 1);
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
                } else {
                    i32::from(wd == 5)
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
                return to_int::<i32>(r);
            }
        }
        rows.push(vec![(c0, c1)]);
        to_int::<i32>(rows.len()) - 1
    };
    let mut timed: Vec<Vec<(f32, f32, usize)>> = vec![Vec::new(); to_index(n)];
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
                col: to_int::<i32>(c0),
                span: to_int::<i32>(span),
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
        timed[to_index(col)].push((top, top + len, blocks.len()));
        blocks.push(GridBlock {
            id: id.clone().into(),
            col: to_int::<i32>(col),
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
        if let Some((h, m)) = t.time {
            let top = f32::from(h) * 60.0 + f32::from(m);
            timed[to_index(col)].push((top, top + 30.0, blocks.len()));
            blocks.push(GridBlock {
                id: id.clone().into(),
                col: to_int::<i32>(col),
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
        } else {
            let row = put(col, col);
            bands.push(GridBand {
                id: id.clone().into(),
                col: to_int::<i32>(col),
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
    ui.set_grid_band_rows(to_int::<i32>(rows.len()));
    ui.set_grid_bands(model(bands));
    ui.set_grid_blocks(model(blocks));
    ui.set_now_col(if (0..n).contains(&now_col) {
        to_int::<i32>(now_col)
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
    ui.set_hour_h(to_f32(a.settings.hour_h));
    let slot_col = a.cursor.days() - from.days();
    ui.set_slot_col(to_int::<i32>(slot_col.clamp(0, n - 1)));
    ui.set_slot_min(to_f32(a.slot_min));
    ui.set_slot_shown(a.slot_shown);
    ui.set_slot_label(
        format!(
            "{} {}",
            day_text_y(a.cursor),
            hm(
                to_int::<u8>(a.slot_min / 60),
                to_int::<u8>(a.slot_min % 60),
                h24
            )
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
