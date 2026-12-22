//! What the window shows: the face, the lists, the cards. The state lives
//! in `App`; these functions copy it into the Slint properties.

use crate::*;
use glasslet_clock_core::cal::{Date, lunar};
use glasslet_clock_core::{cities, fmt, i18n::tf};
use glasslet_num::{to_f32, to_int};
use slint::{Model, SharedString};

pub fn strings(items: &[&str]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items
            .iter()
            .map(|s| SharedString::from(*s))
            .collect::<Vec<_>>(),
    ))
}

pub fn tint_named(all: &[Tint], name: &str) -> Tint {
    let name = glasslet_shell::tint::canonical(name).unwrap_or(name);
    all.iter()
        .find(|t| t.name == name)
        .or_else(|| all.get(4))
        .cloned()
        .unwrap_or_default()
}

pub fn tint_names() -> ModelRc<SharedString> {
    let names: Vec<&str> = glasslet_shell::tint::TINTS
        .iter()
        .map(|n| match *n {
            "autumn" => t("Autumn"),
            "forest" => t("Forest"),
            "azalea" => t("Azalea"),
            "amethyst" => t("Amethyst"),
            "ocean" => t("Ocean"),
            _ => t("Grey"),
        })
        .collect();
    strings(&names)
}

/// The words that depend on the language.
pub fn words(app: &Shared) {
    let a = app.borrow();
    let ko = a.lang == "ko";
    let days = if ko {
        fmt::WEEKDAYS_KO
    } else {
        fmt::WEEKDAYS_EN
    };
    a.ui.set_day_names(strings(&days));
    a.ui.set_tint_names(tint_names());
    ui_words(&a.ui.global::<UiTxt>());
}

/// Once, at start: the fixed models and the window's settings.
pub fn setup(app: &Shared) {
    words(app);
    let a = app.borrow();
    let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
    a.ui.set_all_tints(ModelRc::new(VecModel::from(all.clone())));
    a.ui.set_tint(tint_named(&all, &a.settings.tint));
    a.ui.set_tint_pick(to_int::<i32>(
        glasslet_shell::tint::index(&a.settings.tint).unwrap_or(4),
    ));
    a.ui.set_glass_alpha(a.settings.alpha);
    a.ui.set_motion(a.settings.motion);
    glasslet_shell::shown::set_animations(a.settings.motion);
    a.ui.set_on_top(a.settings.pc.on_top);
    a.ui.set_h24(a.settings.h24);
    a.ui.set_numbers(i32::from(a.settings.numbers));
    a.ui.set_tab(i32::from(a.settings.tab));
    if let Some((w, h)) = a.settings.size {
        a.ui.window()
            .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
    }
    if let Some((x, y)) = a.settings.pos {
        crate::platform::window::restore_position(a.ui.window(), (x, y));
    }
}

pub fn set_tab(app: &Shared, tab: i32) {
    let tab = tab.clamp(0, 3);
    {
        let mut a = app.borrow_mut();
        a.ui.set_tab(tab);
        a.ui.set_page("".into());
        if a.settings.tab != to_int::<u8>(tab) {
            a.settings.tab = to_int::<u8>(tab);
            a.save_settings();
        }
    }
    refresh_all(app);
}

pub fn refresh_all(app: &Shared) {
    refresh_alarms(app);
    refresh_timers(app);
    refresh_sws(app);
    refresh_face(app);
    frame(app);
}

// ---------------------------------------------------------------- the face

fn local_now(now: i64) -> zone::Parts {
    zone::parts(now, &zone::zone(""))
}

/// The face's inner lines, the marks, the world clocks, the "today" line.
/// Changes once a minute at most.
pub fn refresh_face(app: &Shared) {
    let a = app.borrow();
    let now = glasslet_shell::time::now_ms();
    let p = local_now(now);
    let ko = a.lang == "ko";
    let s = &a.settings;
    let wd = usize::from(p.date.weekday());
    let top = if !s.dial.show_date {
        String::new()
    } else if ko {
        format!("{}.{} ({})", p.date.m, p.date.d, fmt::WEEKDAYS_KO[wd])
    } else {
        format!(
            "{}, {} {}",
            fmt::WEEKDAYS_EN[wd],
            fmt::MONTHS[usize::from(p.date.m) - 1],
            p.date.d
        )
    };
    let bottom = if s.show_lunar
        && let Some(l) = lunar::to_lunar(p.date)
    {
        let leap = if l.leap {
            if ko { "윤" } else { "leap " }
        } else {
            ""
        };
        if ko {
            format!("음 {leap}{}.{}", l.month, l.day)
        } else {
            format!("Lunar {leap}{}.{}", l.month, l.day)
        }
    } else {
        String::new()
    };
    a.ui.set_face_top(top.into());
    a.ui.set_face_bottom(bottom.into());
    a.ui.set_numbers(i32::from(s.numbers));

    // Alarms in the next 12 hours, as dots on the rim.
    let tz = zone::zone("");
    let marks: Vec<DialMark> = a
        .sched
        .all()
        .iter()
        .take_while(|(t, _)| *t <= now + 12 * 3_600_000)
        .filter_map(|(t, id)| {
            let al = a.alarms.get(id)?;
            let q = zone::parts(*t, &tz);
            let angle = f32::from(q.h % 12) * 30.0 + f32::from(q.m) * 0.5;
            let label = if al.label.is_empty() {
                fmt::clock(q.h, q.m, s.h24, a.lang)
            } else {
                format!("{} {}", fmt::clock(q.h, q.m, s.h24, a.lang), al.label)
            };
            Some(DialMark {
                angle,
                label: label.into(),
            })
        })
        .take(24)
        .collect();
    a.ui.set_marks(ModelRc::new(VecModel::from(marks)));

    // The "today" line: what other apps have next today.
    let today_line = a
        .others
        .iter()
        .filter(|o| o.at > now && zone::parts(o.at, &tz).date == p.date)
        .take(2)
        .map(|o| {
            let q = zone::parts(o.at, &tz);
            format!("{} {}", fmt::clock(q.h, q.m, s.h24, a.lang), o.item.title)
        })
        .collect::<Vec<_>>();
    let line = if today_line.is_empty() {
        String::new()
    } else {
        format!("{} {}", t("Next:"), today_line.join(" · "))
    };
    a.ui.set_today_line(line.into());

    // World clocks.
    let here = p.offset;
    let world: Vec<WorldClock> = a
        .world
        .iter()
        .map(|z| {
            let q = zone::parts(now, &zone::zone(z));
            let day = match q.date.days() - p.date.days() {
                1 => t("Tomorrow"),
                -1 => t("Yesterday"),
                _ => "",
            };
            WorldClock {
                tz: z.into(),
                name: cities::name_of(z, a.lang).into(),
                offset: zone::offset_text(q.offset - here).into(),
                time: fmt::clock(q.h, q.m, s.h24, a.lang).into(),
                hours: f32::from(q.h % 12) + f32::from(q.m) / 60.0,
                minutes: f32::from(q.m),
                night: q.h < 6 || q.h >= 18,
                day: day.into(),
            }
        })
        .collect();
    a.ui.set_world(ModelRc::new(VecModel::from(world)));
}

/// The window is on screen (shown and not minimized).
pub fn shown(app: &Shared) -> bool {
    let a = app.borrow();
    let w = a.ui.window();
    w.is_visible() && !w.is_minimized()
}

/// Whether the hands or numbers should move every frame now.
pub fn wants_frames(app: &Shared) -> bool {
    let a = app.borrow();
    if !a.ui.window().is_visible() {
        return false;
    }
    let tab = a.ui.get_tab();
    (tab == 0 && a.settings.dial.sweep)
        || (tab == 3 && a.state.stopwatches.iter().any(Stopwatch::running))
}

/// "AM"/"PM", or "오전"/"오후" in Korean.
fn half_of_day(lang: &str, h: u8) -> &'static str {
    match (lang == "ko", h < 12) {
        (true, true) => "오전",
        (true, false) => "오후",
        (false, true) => "AM",
        (false, false) => "PM",
    }
}

/// The hands and the digits of the face.
fn draw_face(a: &App, now: i64) {
    let p = local_now(now);
    let s = &a.settings;
    let sec = if s.dial.sweep {
        f32::from(p.s) + f32::from(p.ms) / 1000.0
    } else {
        f32::from(p.s)
    };
    let min = f32::from(p.m) + sec / 60.0;
    a.ui.set_seconds(sec);
    a.ui.set_minutes(if s.dial.sweep {
        min
    } else {
        f32::from(p.m) + f32::from(p.s) / 60.0
    });
    a.ui.set_hours(f32::from(p.h % 12) + min / 60.0);
    a.ui.set_show_seconds(true);
    // A face of digits already says the time: no line under it.
    let digital = if !s.dial.digital || s.face != "analog" {
        String::new()
    } else if s.h24 {
        format!("{:02}:{:02}:{:02}", p.h, p.m, p.s)
    } else {
        let h12 = if p.h.is_multiple_of(12) { 12 } else { p.h % 12 };
        let ampm = half_of_day(a.lang, p.h);
        if a.lang == "ko" {
            format!("{ampm} {h12}:{:02}:{:02}", p.m, p.s)
        } else {
            format!("{h12}:{:02}:{:02} {ampm}", p.m, p.s)
        }
    };
    a.ui.set_digital(digital.into());
    let style = match s.face.as_str() {
        "digital" => 1,
        "flip" => 2,
        _ => 0,
    };
    if a.ui.get_face_style() != style {
        a.ui.set_face_style(style);
    }
    if style != 0 {
        let (hh, half) = if s.h24 {
            (format!("{:02}", p.h), "")
        } else {
            let h12 = if p.h.is_multiple_of(12) { 12 } else { p.h % 12 };
            (h12.to_string(), half_of_day(a.lang, p.h))
        };
        a.ui.set_face_hh(hh.into());
        a.ui.set_face_mm(format!("{:02}", p.m).into());
        a.ui.set_face_ss(format!("{:02}", p.s).into());
        a.ui.set_face_ampm(half.into());
    }
}

/// The face's foot: the soonest running timer, else the next alarm.
fn draw_foot(a: &App, now: i64, steady: i64) {
    let foot = a
        .state
        .timers
        .iter()
        .filter(|tm| tm.running())
        .min_by_key(|tm| tm.remaining(steady))
        .map(|tm| format!("⏱ {}", fmt::hms(tm.remaining(steady))))
        .or_else(|| {
            let (t, _) = a.sched.first()?;
            (t - now < 12 * 3_600_000).then(|| {
                let q = local_now(t);
                format!("⏰ {}", fmt::clock(q.h, q.m, a.settings.h24, a.lang))
            })
        })
        .unwrap_or_default();
    if a.ui.get_face_foot() != foot.as_str() {
        a.ui.set_face_foot(foot.into());
    }
}

/// Running timers and stopwatches, in place.
fn draw_running(a: &App, steady: i64) {
    let tm_model = a.ui.get_timers();
    for i in 0..tm_model.row_count() {
        let Some(mut row) = tm_model.row_data(i) else {
            continue;
        };
        let Some(tm) = a.state.timers.iter().find(|x| x.id == row.id.as_str()) else {
            continue;
        };
        let left: SharedString = fmt::hms(tm.remaining(steady)).into();
        let prog = tm.progress(steady);
        if row.left != left || (row.progress - prog).abs() > 0.0005 || row.running != tm.running() {
            row.left = left;
            row.progress = prog;
            row.running = tm.running();
            tm_model.set_row_data(i, row);
        }
    }
    let sw_model = a.ui.get_sws();
    for i in 0..sw_model.row_count() {
        let Some(mut row) = sw_model.row_data(i) else {
            continue;
        };
        let Some(w) = a.state.stopwatches.iter().find(|x| x.id == row.id.as_str()) else {
            continue;
        };
        let tx: SharedString = fmt::stopwatch(w.elapsed(steady)).into();
        if row.time != tx {
            row.time = tx;
            sw_model.set_row_data(i, row);
        }
    }
    if let Some(w) = a
        .sw_sel
        .as_ref()
        .and_then(|id| a.state.stopwatches.iter().find(|x| &x.id == id))
    {
        let big = fmt::stopwatch(w.elapsed(steady));
        if a.ui.get_sw_big() != big.as_str() {
            a.ui.set_sw_big(big.into());
        }
    }
}

/// Every frame while visible (else four times a second): hands, the
/// digital line, the running timers and stopwatches.
pub fn frame(app: &Shared) {
    let a = app.borrow();
    if !a.ui.window().is_visible() {
        return;
    }
    let now = glasslet_shell::time::now_ms();
    let steady = a.steady();
    let size =
        a.ui.window()
            .size()
            .to_logical(a.ui.window().scale_factor());
    let compact = size.width < 260.0 || size.height < 300.0;
    if a.ui.get_compact() != compact {
        a.ui.set_compact(compact);
    }
    draw_face(&a, now);
    draw_foot(&a, now, steady);
    draw_running(&a, steady);
}

/// Once a second: the minute-level parts.
pub fn beat(app: &Shared) {
    let now = glasslet_shell::time::now_ms();
    let visible = app.borrow().ui.window().is_visible();
    if visible && (now / 1000) % 60 == 0 {
        refresh_face(app);
        refresh_alarms(app);
    }
    // The tray says what comes next.
    let a = app.borrow();
    if let Some(tray) = &a.tray {
        let steady = a.steady();
        let tip = a
            .state
            .timers
            .iter()
            .filter(|tm| tm.running())
            .min_by_key(|tm| tm.remaining(steady))
            .map(|tm| format!("Glasslet Clock · ⏱ {}", fmt::hms(tm.remaining(steady))))
            .or_else(|| {
                let (t, _) = a.sched.first()?;
                let q = local_now(t);
                Some(format!(
                    "Glasslet Clock · ⏰ {} {}",
                    fmt::day(q.date, local_now(now).date, a.lang),
                    fmt::clock(q.h, q.m, a.settings.h24, a.lang)
                ))
            })
            .unwrap_or_else(|| "Glasslet Clock".into());
        if tray.get_tip() != tip.as_str() {
            tray.set_tip(tip.into());
        }
    }
}

// ---------------------------------------------------------------- alarms

/// What every row of the alarm list needs.
struct ListCx {
    now: i64,
    today: Date,
    lang: &'static str,
    h24: bool,
    /// The search, trimmed.
    query: String,
}

impl ListCx {
    fn matches(&self, al: &Alarm) -> bool {
        if self.query.is_empty() {
            return true;
        }
        let hay = format!(
            "{} {} {}",
            al.time_text(),
            al.label,
            al.repeat_text(self.lang)
        );
        glasslet_memo_core::search::find(&hay, &self.query).is_some()
    }

    fn clock(&self, at: i64) -> String {
        let p = local_now(at);
        fmt::clock(p.h, p.m, self.h24, self.lang)
    }

    /// The day and the time of day.
    fn day_clock(&self, at: i64) -> String {
        let day = fmt::day(local_now(at).date, self.today, self.lang);
        format!("{day} {}", self.clock(at))
    }
}

/// The alarms with their next ringing, in the order asked for.
fn sorted_alarms(a: &App, by_time: bool) -> Vec<(Option<i64>, &Alarm)> {
    let mut items: Vec<(Option<i64>, &Alarm)> = a
        .alarms
        .list
        .iter()
        .map(|al| (if al.on { a.sched.of(&al.id) } else { None }, al))
        .collect();
    if by_time {
        items.sort_by_key(|(_, al)| (!al.on, al.hour, al.minute, al.created));
    } else {
        items.sort_by_key(|(n, al)| {
            (
                n.is_none(),
                n.unwrap_or(i64::MAX),
                al.hour,
                al.minute,
                al.created,
            )
        });
    }
    items
}

/// The heading an alarm stands under.
fn group_of(next: Option<i64>, by_time: bool, cx: &ListCx) -> &'static str {
    match next {
        None => t("Off"),
        Some(_) if by_time => t("On"),
        Some(n) => {
            let d = local_now(n).date.days() - cx.today.days();
            match d {
                0 => t("Today"),
                1 => t("Tomorrow"),
                2..=6 => t("This week"),
                _ => t("Later"),
            }
        }
    }
}

fn heading(text: &str) -> AlarmRow {
    AlarmRow {
        kind: 1,
        label: text.into(),
        ..Default::default()
    }
}

fn alarm_row(al: &Alarm, next: Option<i64>, selected: bool, cx: &ListCx) -> AlarmRow {
    let (time, ampm) = if cx.h24 {
        (al.time_text(), String::new())
    } else {
        let h12 = if al.hour.is_multiple_of(12) {
            12
        } else {
            al.hour % 12
        };
        let ap = half_of_day(cx.lang, al.hour);
        (format!("{h12}:{:02}", al.minute), ap.to_string())
    };
    let next_text = next
        .map(|n| format!("{} · {}", cx.day_clock(n), fmt::ahead(n - cx.now, cx.lang)))
        .unwrap_or_default();
    let mut repeat = al.repeat_text(cx.lang);
    if !al.tz.is_empty() {
        repeat = format!("{repeat} · {}", cities::name_of(&al.tz, cx.lang));
    }
    if al.skip_next.is_some() {
        repeat = format!("{repeat} · {}", t("next one skipped"));
    }
    AlarmRow {
        kind: 0,
        id: al.id.clone().into(),
        time: time.into(),
        ampm: ampm.into(),
        label: if al.label.is_empty() {
            t("Alarm").into()
        } else {
            al.label.clone().into()
        },
        repeat: repeat.into(),
        next: next_text.into(),
        on: al.on,
        selected,
        memo: al.memo.is_some(),
    }
}

/// Other apps' reminders, read only (Memo now; Day and Todo later): their
/// rows and row ids.
fn other_rows(a: &App, cx: &ListCx) -> Vec<(AlarmRow, String)> {
    a.others
        .iter()
        .enumerate()
        .filter_map(|(i, o)| store::other_next(o, cx.now - 60_000).map(|at| (i, o, at)))
        .filter(|(_, o, _)| {
            cx.query.is_empty()
                || glasslet_memo_core::search::find(&o.item.title, &cx.query).is_some()
        })
        .map(|(i, o, at)| {
            let source = match o.source.as_str() {
                "memo" => t("Memo"),
                "day" => t("Day"),
                "todo" => t("Todo"),
                s => s,
            };
            let id = format!("other:{i}");
            let row = AlarmRow {
                kind: 2,
                id: id.as_str().into(),
                time: cx.day_clock(at).into(),
                label: if o.item.title.is_empty() {
                    o.item.id.clone().into()
                } else {
                    o.item.title.clone().into()
                },
                repeat: source.into(),
                memo: true,
                on: true,
                ..Default::default()
            };
            (row, id)
        })
        .collect()
}

/// The line at the top: the next ringing, or until when all is quiet.
fn next_line(a: &App, cx: &ListCx) -> String {
    let next_text = match a.sched.first() {
        Some((at, _)) => tf(
            "Next alarm: {} {} ({})",
            &[
                fmt::day(local_now(at).date, cx.today, cx.lang).as_str(),
                &cx.clock(at),
                &fmt::ahead(at - cx.now, cx.lang),
            ],
        ),
        None if !a.alarms.list.is_empty() => t("No alarm is on").into(),
        None => String::new(),
    };
    a.state
        .quiet_until
        .filter(|u| *u > cx.now)
        .map_or(next_text, |u| {
            tf("All alarms quiet until {}", &[&cx.clock(u)])
        })
}

/// The alarm list: grouped, sorted, filtered by the search.
pub fn refresh_alarms(app: &Shared) {
    let mut a = app.borrow_mut();
    let now = glasslet_shell::time::now_ms();
    let cx = ListCx {
        now,
        today: local_now(now).date,
        lang: a.lang,
        h24: a.settings.h24,
        query: a.ui.get_query().trim().to_string(),
    };
    let by_time = a.settings.sort == "time";

    let mut rows: Vec<AlarmRow> = Vec::new();
    let mut ids: Vec<String> = Vec::new();
    let mut group = String::new();
    for (next, al) in sorted_alarms(&a, by_time) {
        if !cx.matches(al) {
            continue;
        }
        let g = group_of(next, by_time, &cx);
        if g != group {
            group = g.to_string();
            rows.push(heading(g));
            ids.push(String::new());
        }
        rows.push(alarm_row(al, next, a.selected.contains(&al.id), &cx));
        ids.push(al.id.clone());
    }
    let others = other_rows(&a, &cx);
    if !others.is_empty() {
        rows.push(heading(t("From other apps")));
        ids.push(String::new());
        for (row, id) in others {
            rows.push(row);
            ids.push(id);
        }
    }
    a.ui.set_next_alarm(next_line(&a, &cx).into());
    a.ui.set_alarm_search(a.alarms.list.len() >= 10);
    let cur = a.ui.get_current();
    if cur >= to_int::<i32>(rows.len()) {
        a.ui.set_current(to_int::<i32>(rows.len()) - 1);
    }
    // Same number of rows: change them in place, so a row being clicked
    // (a double-click on it) is not made anew between the two presses.
    let cur = a.ui.get_alarms();
    if cur.row_count() == rows.len() && !rows.is_empty() {
        for (i, r) in rows.into_iter().enumerate() {
            if cur.row_data(i).as_ref() != Some(&r) {
                cur.set_row_data(i, r);
            }
        }
    } else {
        a.ui.set_alarms(ModelRc::new(VecModel::from(rows)));
    }
    a.row_ids = ids;
}

/// A row pressed: pick it (Ctrl adds or removes, Shift a range), as Memo's list.
pub fn alarm_pick(app: &Shared, i: usize, ctrl: bool, shift: bool) {
    {
        let mut a = app.borrow_mut();
        let Some(id) = a
            .row_ids
            .get(i)
            .cloned()
            .filter(|id| !id.is_empty() && !id.starts_with("other:"))
        else {
            return;
        };
        if shift && let Some(from) = a.sel_anchor {
            let (lo, hi) = if from <= i { (from, i) } else { (i, from) };
            if !ctrl {
                a.selected.clear();
            }
            let ids: Vec<String> = a.row_ids[lo..=hi]
                .iter()
                .filter(|x| !x.is_empty() && !x.starts_with("other:"))
                .cloned()
                .collect();
            a.selected.extend(ids);
        } else if ctrl {
            if !a.selected.remove(&id) {
                a.selected.insert(id);
            }
            a.sel_anchor = Some(i);
        } else {
            a.selected.clear();
            a.selected.insert(id);
            a.sel_anchor = Some(i);
        }
    }
    refresh_alarms(app);
}

/// The alarms an action applies to: the selection, else the current row.
pub fn picked(app: &Shared) -> Vec<String> {
    let a = app.borrow();
    if !a.selected.is_empty() {
        return a
            .alarms
            .list
            .iter()
            .filter(|al| a.selected.contains(&al.id))
            .map(|al| al.id.clone())
            .collect();
    }
    let cur = a.ui.get_current();
    a.row_ids
        .get(to_int::<usize>(cur.max(0)))
        .filter(|id| !id.is_empty() && !id.starts_with("other:"))
        .cloned()
        .into_iter()
        .collect()
}

pub fn set_alarms_on(app: &Shared, ids: &[String], on: Option<bool>) {
    {
        let mut a = app.borrow_mut();
        let all_on = ids
            .iter()
            .all(|id| a.alarms.get(id).is_some_and(|al| al.on));
        let to = on.unwrap_or(!all_on);
        for id in ids {
            if let Some(al) = a.alarms.get_mut(id) {
                al.on = to;
            }
        }
        a.save_alarms();
    }
    refresh_alarms(app);
    refresh_face(app);
}

/// Delete alarms: to the trash, with Undo on a toast and Ctrl+Z.
pub fn delete_alarms(app: &Shared, ids: &[String]) {
    if ids.is_empty() {
        return;
    }
    {
        let mut a = app.borrow_mut();
        let gone: Vec<Alarm> = a
            .alarms
            .list
            .iter()
            .filter(|al| ids.contains(&al.id))
            .cloned()
            .collect();
        a.alarms.list.retain(|al| !ids.contains(&al.id));
        let now = glasslet_shell::time::now_ms();
        let _ = store::trash(&a.paths, &gone, now);
        a.save_alarms();
        for id in ids {
            a.selected.remove(id);
        }
        let n = gone.len();
        a.undo.push(Undo::Alarms(gone));
        let msg = if n == 1 {
            t("Alarm deleted").to_string()
        } else {
            tf("{} alarms deleted", &[&n.to_string()])
        };
        a.toast(&msg, 2, "undo");
    }
    refresh_alarms(app);
    refresh_face(app);
}

pub fn undo(app: &Shared) -> bool {
    let Some(u) = app.borrow_mut().undo.pop() else {
        return false;
    };
    {
        let mut a = app.borrow_mut();
        let now = glasslet_shell::time::now_ms();
        match u {
            Undo::Alarms(list) => {
                let ids: Vec<String> = list.iter().map(|al| al.id.clone()).collect();
                let back = store::untrash(&a.paths, &ids, now).unwrap_or_default();
                let back = if back.is_empty() { list } else { back };
                a.alarms.list.extend(back);
                a.save_alarms();
            }
            Undo::Timer(tm, i) => {
                let i = i.min(a.state.timers.len());
                a.state.timers.insert(i, tm);
                a.state_dirty = true;
            }
            Undo::Stopwatch(w, i) => {
                let i = i.min(a.state.stopwatches.len());
                a.state.stopwatches.insert(i, w);
                a.state_dirty = true;
            }
            Undo::World(z, i) => {
                let i = i.min(a.world.len());
                a.world.insert(i, z);
                let _ = store::save_cities(&a.paths, &a.world);
            }
        }
        // The toast that offered this Undo goes.
        a.toasts
            .iter_mut()
            .filter(|x| x.toast.action == "undo")
            .for_each(|x| x.toast.leaving = true);
        a.toast(t("Undone"), 0, "");
    }
    refresh_all(app);
    true
}

// ---------------------------------------------------------------- timers

pub fn refresh_timers(app: &Shared) {
    let mut a = app.borrow_mut();
    let steady = a.steady();
    if a.timer_sel
        .as_ref()
        .is_none_or(|id| !a.state.timers.iter().any(|x| &x.id == id))
    {
        a.timer_sel = a.state.timers.first().map(|x| x.id.clone());
    }
    // Soonest first; finished ones at the top while they wait.
    let mut order: Vec<&Timer> = a.state.timers.iter().collect();
    order.sort_by_key(|tm| (tm.done_at.is_none(), !tm.running(), tm.remaining(steady)));
    let cards: Vec<TimerCard> = order
        .iter()
        .map(|tm| TimerCard {
            id: tm.id.clone().into(),
            label: tm.label.clone().into(),
            left: fmt::hms(tm.remaining(steady)).into(),
            total: fmt::hms(tm.dur).into(),
            progress: tm.progress(steady),
            running: tm.running(),
            done: tm.done_at.is_some() && !tm.running(),
            repeat: tm.repeat,
            selected: a.timer_sel.as_deref() == Some(tm.id.as_str()),
        })
        .collect();
    let sel = cards
        .iter()
        .position(|c| c.selected)
        .map_or(-1, to_int::<i32>);
    a.ui.set_timers(ModelRc::new(VecModel::from(cards)));
    a.ui.set_timer_sel(sel);
    let presets: Vec<String> = a.presets.iter().map(|ms| short_len(*ms)).collect();
    let refs: Vec<&str> = presets.iter().map(String::as_str).collect();
    a.ui.set_presets(strings(&refs));
}

/// `5 min`, `1 h 30`, `90 s` (preset chips).
pub fn short_len(ms: i64) -> String {
    let s = ms / 1000;
    let ko = glasslet_clock_core::i18n::lang() == "ko";
    if s % 60 != 0 {
        return if ko {
            format!("{s}초")
        } else {
            format!("{s} s")
        };
    }
    let m = s / 60;
    if m < 60 || m % 60 != 0 && m < 120 {
        if m >= 60 {
            return if ko {
                format!("{}시간 {}분", m / 60, m % 60)
            } else {
                format!("{} h {}", m / 60, m % 60)
            };
        }
        return if ko {
            format!("{m}분")
        } else {
            format!("{m} min")
        };
    }
    if m % 60 == 0 {
        if ko {
            format!("{}시간", m / 60)
        } else {
            format!("{} h", m / 60)
        }
    } else if ko {
        format!("{}시간 {}분", m / 60, m % 60)
    } else {
        format!("{} h {}", m / 60, m % 60)
    }
}

pub fn start_timer(
    app: &Shared,
    dur: i64,
    label: &str,
    repeat: bool,
    link: Option<reminders::Open>,
) {
    {
        let mut a = app.borrow_mut();
        let steady = a.steady();
        let id = glasslet_clock_core::alarm::new_id(glasslet_shell::time::now_ms(), &|s| {
            a.state.timers.iter().any(|x| x.id == s)
        });
        let mut tm = Timer::new(id.clone(), dur, label.into());
        tm.repeat = repeat;
        tm.link = link;
        tm.start(steady);
        a.state.timers.push(tm);
        a.timer_sel = Some(id);
        a.save_state();
    }
    refresh_timers(app);
}

pub fn timer_act(app: &Shared, id: &str, act: &str) {
    match act {
        "edit" => return sheet::open_timer(app, Some(id)),
        "rename" => return sheet::open_label(app, "timer", id),
        _ => {}
    }
    {
        let mut a = app.borrow_mut();
        let steady = a.steady();
        let Some(i) = a.state.timers.iter().position(|x| x.id == id) else {
            return;
        };
        match act {
            "select" => a.timer_sel = Some(id.into()),
            "toggle" => a.state.timers[i].toggle(steady),
            "restart" => {
                a.state.timers[i].reset();
                a.state.timers[i].start(steady);
            }
            "reset" => a.state.timers[i].reset(),
            "add1" => a.state.timers[i].add(60_000, steady),
            "add5" => a.state.timers[i].add(300_000, steady),
            "repeat" => a.state.timers[i].repeat = !a.state.timers[i].repeat,
            "delete" => {
                let tm = a.state.timers.remove(i);
                a.undo.push(Undo::Timer(tm, i));
                a.toast(t("Timer deleted"), 2, "undo");
            }
            "preset" => {
                let d = a.state.timers[i].dur;
                if !a.presets.contains(&d) {
                    a.presets.push(d);
                    a.presets.sort_unstable();
                    let _ = store::save_presets(&a.paths, &a.presets);
                }
            }
            _ => return,
        }
        a.state_dirty = true;
        a.save_state();
    }
    refresh_timers(app);
}

// ---------------------------------------------------------------- stopwatches

pub fn refresh_sws(app: &Shared) {
    let mut a = app.borrow_mut();
    let steady = a.steady();
    if a.sw_sel
        .as_ref()
        .is_none_or(|id| !a.state.stopwatches.iter().any(|x| &x.id == id))
    {
        a.sw_sel = a.state.stopwatches.first().map(|x| x.id.clone());
    }
    let cards: Vec<SwCard> = a
        .state
        .stopwatches
        .iter()
        .map(|w| SwCard {
            id: w.id.clone().into(),
            label: w.label.clone().into(),
            time: fmt::stopwatch(w.elapsed(steady)).into(),
            running: w.running(),
            laps: to_int::<i32>(w.laps.len()),
            selected: a.sw_sel.as_deref() == Some(w.id.as_str()),
        })
        .collect();
    let sel = cards
        .iter()
        .position(|c| c.selected)
        .map_or(-1, to_int::<i32>);
    a.ui.set_sws(ModelRc::new(VecModel::from(cards)));
    a.ui.set_sw_sel(sel);
    let laps: Vec<LapRow> = a
        .sw_sel
        .as_ref()
        .and_then(|id| a.state.stopwatches.iter().find(|x| &x.id == id))
        .map(|w| {
            let ext = w.extremes();
            let mut rows: Vec<LapRow> = w
                .splits()
                .iter()
                .zip(&w.laps)
                .enumerate()
                .map(|(i, (s, tot))| LapRow {
                    n: format!("#{}", i + 1).into(),
                    lap: fmt::stopwatch(*s).into(),
                    total: fmt::stopwatch(*tot).into(),
                    kind: match ext {
                        Some((lo, _)) if lo == i => 1,
                        Some((_, hi)) if hi == i => 2,
                        _ => 0,
                    },
                })
                .collect();
            rows.reverse();
            rows
        })
        .unwrap_or_default();
    a.ui.set_laps(ModelRc::new(VecModel::from(laps)));
    if let Some(w) = a
        .sw_sel
        .as_ref()
        .and_then(|id| a.state.stopwatches.iter().find(|x| &x.id == id))
    {
        a.ui.set_sw_big(fmt::stopwatch(w.elapsed(steady)).into());
    }
}

pub fn new_stopwatch(app: &Shared, label: &str, start: bool) {
    {
        let mut a = app.borrow_mut();
        let steady = a.steady();
        let id = glasslet_clock_core::alarm::new_id(glasslet_shell::time::now_ms(), &|s| {
            a.state.stopwatches.iter().any(|x| x.id == s)
        });
        let n = a.state.stopwatches.len() + 1;
        let label = if label.is_empty() && n > 1 {
            tf("Stopwatch {}", &[&n.to_string()])
        } else {
            label.to_string()
        };
        let mut w = Stopwatch::new(id.clone(), label);
        if start {
            w.toggle(steady);
        }
        a.state.stopwatches.push(w);
        a.sw_sel = Some(id);
        a.save_state();
    }
    refresh_sws(app);
}

pub fn sw_act(app: &Shared, id: &str, act: &str) {
    if act == "rename" {
        return sheet::open_label(app, "sw", id);
    }
    if act == "memo" {
        return laps_to_memo(app, id);
    }
    {
        let mut a = app.borrow_mut();
        let steady = a.steady();
        let Some(i) = a.state.stopwatches.iter().position(|x| x.id == id) else {
            return;
        };
        match act {
            "select" => a.sw_sel = Some(id.into()),
            "toggle" => a.state.stopwatches[i].toggle(steady),
            "lap" => a.state.stopwatches[i].lap(steady),
            "reset" => a.state.stopwatches[i].reset(),
            "copy" | "csv" => {
                let text = a.state.stopwatches[i].laps_tsv(act == "csv");
                copy_text(&text);
                a.toast(t("Laps copied"), 0, "");
                return;
            }
            "delete" => {
                let w = a.state.stopwatches.remove(i);
                a.undo.push(Undo::Stopwatch(w, i));
                a.toast(t("Stopwatch deleted"), 2, "undo");
            }
            _ => return,
        }
        a.state_dirty = true;
        a.save_state();
    }
    refresh_sws(app);
}

/// The clipboard (through the desktop's tools; no clipboard crate here).
pub fn copy_text(text: &str) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let tries: &[(&str, &[&str])] = if cfg!(windows) {
        &[("clip", &[])]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["-b", "-i"]),
        ]
    };
    for (cmd, args) in tries {
        if let Ok(mut c) = Command::new(cmd)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut i) = c.stdin.take() {
                let _ = i.write_all(text.as_bytes());
            }
            let _ = c.wait();
            return;
        }
    }
}

/// Laps as an md table in a new memo (CLOCK-DESIGN §6.3), then open it.
fn laps_to_memo(app: &Shared, id: &str) {
    let text = {
        let a = app.borrow();
        let Some(w) = a.state.stopwatches.iter().find(|x| x.id == id) else {
            return;
        };
        let title = if w.label.is_empty() {
            t("Stopwatch").to_string()
        } else {
            w.label.clone()
        };
        let now = glasslet_shell::time::now_ms();
        w.laps_md(&format!(
            "{title} {}",
            glasslet_shell::time::datetime(now).get(..16).unwrap_or("")
        ))
    };
    let root = glasslet_memo_core::data_root_saved();
    let made =
        glasslet_memo_core::Store::open(&root).and_then(|mut s| s.create("", &text, "laps", None));
    let mut a = app.borrow_mut();
    match made {
        Ok(path) => {
            a.toast(t("Sent to a new memo"), 0, "");
            let _ = reminders::open(&reminders::Open {
                app: "memo".into(),
                id: path,
            });
        }
        Err(e) => a.toast(&tf("Could not make the memo: {}", &[&e.to_string()]), 1, ""),
    }
}

// ---------------------------------------------------------------- world

pub fn world_act(app: &Shared, tz: &str, act: &str) {
    {
        let mut a = app.borrow_mut();
        let Some(i) = a.world.iter().position(|z| z == tz) else {
            return;
        };
        match act {
            "remove" => {
                let z = a.world.remove(i);
                a.undo.push(Undo::World(z, i));
                a.toast(t("World clock removed"), 2, "undo");
            }
            "left" if i > 0 => a.world.swap(i, i - 1),
            "right" if i + 1 < a.world.len() => a.world.swap(i, i + 1),
            _ => return,
        }
        let _ = store::save_cities(&a.paths, &a.world);
    }
    refresh_face(app);
}

pub fn add_city(app: &Shared, tz: &str) {
    {
        let mut a = app.borrow_mut();
        if !zone::valid(tz) {
            a.toast(&tf("Unknown time zone: {}", &[tz]), 1, "");
            return;
        }
        if !a.world.iter().any(|z| z == tz) {
            a.world.push(tz.into());
            let _ = store::save_cities(&a.paths, &a.world);
        }
    }
    refresh_face(app);
}

/// Today in the system zone (for drafts and the lunar line).
pub fn today() -> Date {
    local_now(glasslet_shell::time::now_ms()).date
}
