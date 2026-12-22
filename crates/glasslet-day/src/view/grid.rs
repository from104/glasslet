//! The time grid: week, 4 days, day (GCAL-PARITY).

use glasslet_cal_core::Date;
use glasslet_day_core::event::Moment;
use glasslet_day_core::expand::Occurrence;
use glasslet_day_core::time::{Zone, from_ms};
use glasslet_day_core::todo::DueItem;
use glasslet_num::{to_f32, to_index, to_int};
use slint::{Color, SharedString};

use super::{
    accent, cal_tint, day_kind, day_text_y, dues, hm, holiday_name, holiday_on, lunar_note, model,
    month_title, occs, today, wd_name,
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

/// The grid's days as they are laid out: the bands and the timed blocks.
struct Layout<'a> {
    a: &'a App,
    from: Date,
    days: i64,
    /// `V`: the moving event and where it goes.
    moving: Option<(String, Moment)>,
    bands: Vec<GridBand>,
    /// The columns taken in each band row.
    rows: Vec<Vec<(i64, i64)>>,
    blocks: Vec<GridBlock>,
    /// Each day's timed pieces: top, bottom, index in `blocks`.
    timed: Vec<Vec<(f32, f32, usize)>>,
}

impl Layout<'_> {
    /// The first band row with the columns `c0..=c1` free.
    fn band_row(&mut self, c0: i64, c1: i64) -> i32 {
        for (r, used) in self.rows.iter_mut().enumerate() {
            if used.iter().all(|&(s, e)| c1 < s || c0 > e) {
                used.push((c0, c1));
                return to_int::<i32>(r);
            }
        }
        self.rows.push(vec![(c0, c1)]);
        to_int::<i32>(self.rows.len()) - 1
    }

    fn push_block(&mut self, block: GridBlock) {
        let piece = (block.top, block.top + block.len, self.blocks.len());
        self.timed[to_index(block.col)].push(piece);
        self.blocks.push(block);
    }

    fn event(&mut self, o: &Occurrence, cal: &str) {
        let (first, last) = o.days();
        let accent = accent(&self.a.ui, &cal_tint(self.a, cal));
        if o.all_day() || first != last {
            self.event_band(o, (first, last), accent);
        } else {
            self.event_block(o, accent);
        }
    }

    /// An all-day or multi-day event.
    fn event_band(&mut self, o: &Occurrence, (first, last): (Date, Date), accent: Color) {
        // The same cut as the drag's ghost (drag::band_cols).
        let Some((col, span)) =
            glasslet_day_core::drag::band_cols(first, last, self.from, self.days)
        else {
            return;
        };
        let id = o.id();
        let row = self.band_row(col, col + span - 1);
        self.bands.push(GridBand {
            sel: self.a.sel.as_deref() == Some(&id),
            id: id.into(),
            col: to_int::<i32>(col),
            span: to_int::<i32>(span),
            row,
            title: o.title.clone().into(),
            accent,
            task: false,
            done: false,
        });
    }

    fn event_block(&mut self, o: &Occurrence, accent: Color) {
        let id = o.id();
        let moving = self.moving.as_ref().filter(|(mid, _)| *mid == id);
        let is_moving = moving.is_some();
        let (start_ms, end_ms) = match moving {
            Some((_, Moment::At(w))) => {
                let len = (o.end_ms - o.start_ms).max(0);
                let at = glasslet_day_core::time::to_ms(*w, &Zone::Floating);
                (at, at + len)
            }
            _ => (o.start_ms, o.end_ms),
        };
        let start = from_ms(start_ms, &Zone::Floating);
        let end = from_ms(end_ms, &Zone::Floating);
        let col = start.date.days() - self.from.days();
        if !(0..self.days).contains(&col) {
            return;
        }
        let top = f32::from(start.h) * 60.0 + f32::from(start.m);
        let bottom = if end.date > start.date {
            24.0 * 60.0
        } else {
            f32::from(end.h) * 60.0 + f32::from(end.m)
        };
        let h24 = self.a.shared.h24;
        self.push_block(GridBlock {
            sel: self.a.sel.as_deref() == Some(&id),
            id: id.into(),
            col: to_int::<i32>(col),
            top,
            len: (bottom - top).max(15.0),
            lane: 0,
            lanes: 1,
            title: o.title.clone().into(),
            time: format!("{}–{}", hm(start.h, start.m, h24), hm(end.h, end.m, h24)).into(),
            sub: o.location.clone().into(),
            accent,
            moving: is_moving,
            task: false,
            done: false,
        });
    }

    /// A task: with a time in the grid, without one in the band.
    fn task(&mut self, task: &DueItem) {
        let col = task.due.days() - self.from.days();
        if !(0..self.days).contains(&col) {
            return;
        }
        let id = format!("todo:{}", task.id);
        let sel = self.a.sel.as_deref() == Some(&id);
        let accent = accent(&self.a.ui, &task.tint);
        if let Some((h, m)) = task.time {
            self.push_block(GridBlock {
                id: id.into(),
                col: to_int::<i32>(col),
                top: f32::from(h) * 60.0 + f32::from(m),
                len: 30.0,
                lane: 0,
                lanes: 1,
                title: task.title.clone().into(),
                time: hm(h, m, self.a.shared.h24).into(),
                sub: task.list.1.clone().into(),
                accent,
                sel,
                moving: false,
                task: true,
                done: task.done,
            });
        } else {
            let row = self.band_row(col, col);
            self.bands.push(GridBand {
                id: id.into(),
                col: to_int::<i32>(col),
                span: 1,
                row,
                title: task.title.clone().into(),
                accent,
                sel,
                task: true,
                done: task.done,
            });
        }
    }

    /// Overlapping blocks go side by side.
    fn set_lanes(&mut self) {
        for col in &self.timed {
            let pieces: Vec<(f32, f32)> = col.iter().map(|p| (p.0, p.1)).collect();
            for (i, lane, count) in lanes(&pieces) {
                let block = &mut self.blocks[col[i].2];
                block.lane = lane;
                block.lanes = count;
            }
        }
    }
}

/// The heads over the days.
fn day_heads(a: &App, from: Date, days: i64) -> Vec<GridDay> {
    let today = today();
    (0..days)
        .map(|i| {
            let d = from.add_days(i);
            let hol = holiday_on(a, d);
            GridDay {
                label: wd_name(d.weekday()).into(),
                num: i32::from(d.d),
                today: d == today,
                sel: d == a.cursor,
                kind: day_kind(d, hol.is_some()),
                holiday: hol.map(holiday_name).unwrap_or_default().into(),
                lunar: lunar_note(d, a.settings.lunar).into(),
                spoken: day_text_y(d).into(),
            }
        })
        .collect()
}

pub fn refresh_grid(app: &Shared) {
    // A press on the hours holds its block: no redraw until it is up.
    if app.borrow().drag.is_some() {
        return;
    }
    let a = app.borrow();
    let ui = &a.ui;
    let (from, days) = grid_range(&a);
    let to = from.add_days(days);
    let mut layout = Layout {
        a: &a,
        from,
        days,
        moving: a.moving.as_ref().map(|mv| (mv.id.clone(), mv.to)),
        bands: Vec::new(),
        rows: Vec::new(),
        blocks: Vec::new(),
        timed: vec![Vec::new(); to_index(days)],
    };
    for (o, cal) in &occs(&a, from, to) {
        layout.event(o, cal);
    }
    for task in &dues(&a, from, to.add_days(-1)) {
        layout.task(task);
    }
    layout.set_lanes();
    ui.set_grid_days(model(day_heads(&a, from, days)));
    ui.set_grid_band_rows(to_int::<i32>(layout.rows.len()));
    ui.set_grid_bands(model(layout.bands));
    ui.set_grid_blocks(model(layout.blocks));
    set_hours(&a, from, days);
    ui.set_zone_label(zone_label().into());
}

/// The hours beside the grid, the line at now and the key cursor's slot.
fn set_hours(a: &App, from: Date, days: i64) {
    let ui = &a.ui;
    let h24 = a.shared.h24;
    let now = from_ms(glasslet_shell::time::now_ms(), &Zone::Floating);
    let now_col = now.date.days() - from.days();
    ui.set_now_col(if (0..days).contains(&now_col) {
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
    ui.set_slot_col(to_int::<i32>(slot_col.clamp(0, days - 1)));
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
}

/// The zone as Google Calendar labels it: GMT+09.
fn zone_label() -> String {
    let off = glasslet_shell::time::local_offset_secs(glasslet_shell::time::now_ms() / 1000);
    let (sign, secs) = if off < 0 { ('-', -off) } else { ('+', off) };
    if secs % 3600 == 0 {
        format!("GMT{sign}{:02}", secs / 3600)
    } else {
        format!("GMT{sign}{:02}:{:02}", secs / 3600, secs % 3600 / 60)
    }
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
