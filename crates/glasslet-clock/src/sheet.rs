//! The sheet that slides up: a new or edited alarm (keypad, weekdays, name,
//! "more" with every repeat rule), a timer, a short name, or a picker (a
//! city, a memo). CLOCK-DESIGN §3.2, §3.3.

use crate::*;
use glasslet_clock_core::cal::Date;
use glasslet_clock_core::cal::rule::{Freq, LeapMode, LunarRule, Rule};
use glasslet_clock_core::{cities, fmt, i18n::tf, parse};
use glasslet_num::to_int;

/// The repeat kinds of "more", in order.
pub(crate) const REPEATS: [&str; 8] = [
    "Days above",
    "Every few days",
    "Every few weeks",
    "Monthly on a day",
    "Monthly on a weekday",
    "Yearly",
    "Lunar yearly",
    "Lunar monthly",
];

#[derive(Default, Clone)]
pub struct Draft {
    /// "alarm", "timer", "label", "city", "memo".
    pub kind: String,
    /// The alarm, timer or stopwatch being edited ("" new).
    pub target: String,
    /// For "label": "timer", "sw".
    pub label_of: String,
    pub digits: String,
    pub pm: bool,
    pub days: [bool; 7],
    pub label: String,
    pub repeat: usize,
    pub interval: u32,
    pub mday: i8,
    pub nth: i8,
    pub nth_wd: u8,
    pub month: u8,
    pub day: u8,
    pub lmonth: u8,
    pub lday: u8,
    pub leap_both: bool,
    /// One time: days after the first possible day.
    pub once_after: i64,
    pub skip_holidays: bool,
    pub skip_next: bool,
    /// 0 never, 1 on a date, 2 after N times.
    pub end: u8,
    pub until_after: i64,
    pub count: u32,
    pub sound: String,
    pub snooze: u32,
    pub memo: Option<String>,
    pub tz: String,
    pub timer_repeat: bool,
    /// Picker rows' ids (memo paths).
    pub picks: Vec<String>,
    /// The sheet to go back to after a picker ("alarm").
    pub back: Option<Box<Draft>>,
    pub created: i64,
    pub start: Option<Date>,
}

// ---------------------------------------------------------------- open

pub fn open_alarm(app: &Shared, id: Option<&str>) {
    let today = view::today();
    let mut d = Draft {
        kind: "alarm".into(),
        interval: 1,
        mday: to_int::<i8>(today.d),
        nth: 1,
        nth_wd: today.weekday(),
        month: today.m,
        day: today.d,
        lmonth: 1,
        lday: 1,
        count: 5,
        ..Default::default()
    };
    if let Some(l) = glasslet_clock_core::cal::lunar::to_lunar(today) {
        d.lmonth = l.month;
        d.lday = l.day;
    }
    if let Some(id) = id {
        let a = app.borrow();
        let Some(al) = a.alarms.get(id) else { return };
        d.target.clone_from(&al.id);
        d.created = al.created;
        d.start = Some(al.start);
        d.label.clone_from(&al.label);
        d.tz.clone_from(&al.tz);
        d.sound.clone_from(&al.sound);
        d.snooze = al.snooze;
        d.memo.clone_from(&al.memo);
        d.skip_holidays = al.skip_holidays;
        d.skip_next = al.skip_next.is_some();
        if a.settings.h24 {
            d.digits = format!("{:02}{:02}", al.hour, al.minute);
        } else {
            let h12 = if al.hour % 12 == 0 { 12 } else { al.hour % 12 };
            d.digits = format!("{h12}{:02}", al.minute);
            d.pm = al.hour >= 12;
        }
        match &al.rule {
            None => d.once_after = al.start.days() - today.days(),
            Some(r) => {
                if let Some(c) = r.count {
                    d.end = 2;
                    d.count = c;
                } else if let Some(u) = r.until {
                    d.end = 1;
                    d.until_after = (u.days() - today.days()).max(0);
                }
                if let Some(l) = &r.lunar {
                    d.repeat = if l.month.is_some() { 6 } else { 7 };
                    d.lmonth = l.month.unwrap_or(1);
                    d.lday = l.day;
                    d.leap_both = l.leap == LeapMode::Both;
                } else {
                    match r.freq {
                        Freq::Daily if r.interval > 1 => {
                            d.repeat = 1;
                            d.interval = r.interval;
                        }
                        Freq::Daily => d.days = [true; 7],
                        Freq::Weekly => {
                            for (_, wd) in &r.by_day {
                                d.days[usize::from(*wd).min(6)] = true;
                            }
                            if r.interval > 1 {
                                d.repeat = 2;
                                d.interval = r.interval;
                            }
                        }
                        Freq::Monthly => {
                            if let Some((n, wd)) = r.by_day.first() {
                                d.repeat = 4;
                                d.nth = *n;
                                d.nth_wd = *wd;
                            } else {
                                d.repeat = 3;
                                d.mday = r
                                    .by_month_day
                                    .first()
                                    .copied()
                                    .unwrap_or(to_int::<i8>(al.start.d));
                            }
                        }
                        Freq::Yearly => {
                            d.repeat = 5;
                            d.month = r.by_month.first().copied().unwrap_or(al.start.m);
                            d.day = r
                                .by_month_day
                                .first()
                                .map_or(al.start.d, |x| x.cast_unsigned());
                        }
                    }
                }
            }
        }
    }
    let more = d.repeat != 0 || d.memo.is_some() || d.skip_holidays || d.end != 0;
    app.borrow_mut().sheet = d;
    {
        let a = app.borrow();
        a.ui.set_sheet_more(more);
        a.ui.set_sheet_title(
            if id.is_some() {
                t("Edit alarm")
            } else {
                t("New alarm")
            }
            .into(),
        );
        a.ui.set_sheet_edit(id.is_some());
    }
    show_sheet(app, "alarm");
}

pub fn open_timer(app: &Shared, id: Option<&str>) {
    let mut d = Draft {
        kind: "timer".into(),
        ..Default::default()
    };
    if let Some(id) = id {
        let a = app.borrow();
        let Some(tm) = a.state.timers.iter().find(|x| x.id == id) else {
            return;
        };
        d.target = id.into();
        d.label.clone_from(&tm.label);
        d.timer_repeat = tm.repeat;
        let s = tm.dur / 1000;
        d.digits = if s >= 3600 {
            format!("{}{:02}{:02}", s / 3600, s % 3600 / 60, s % 60)
        } else {
            format!("{}{:02}", s / 60, s % 60)
        };
    }
    app.borrow_mut().sheet = d;
    {
        let a = app.borrow();
        a.ui.set_sheet_more(false);
        a.ui.set_sheet_title(
            if id.is_some() {
                t("Edit timer")
            } else {
                t("New timer")
            }
            .into(),
        );
        a.ui.set_sheet_edit(id.is_some());
    }
    show_sheet(app, "timer");
}

/// A short name for a timer ("timer") or a stopwatch ("sw").
pub fn open_label(app: &Shared, of: &str, id: &str) {
    let label = {
        let a = app.borrow();
        match of {
            "timer" => a
                .state
                .timers
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.label.clone()),
            _ => a
                .state
                .stopwatches
                .iter()
                .find(|x| x.id == id)
                .map(|x| x.label.clone()),
        }
    };
    let Some(label) = label else { return };
    app.borrow_mut().sheet = Draft {
        kind: "label".into(),
        target: id.into(),
        label_of: of.into(),
        label,
        ..Default::default()
    };
    app.borrow().ui.set_sheet_title(t("Name").into());
    show_sheet(app, "label");
}

pub fn open_city(app: &Shared) {
    app.borrow_mut().sheet = Draft {
        kind: "city".into(),
        ..Default::default()
    };
    {
        let a = app.borrow();
        a.ui.set_sheet_title(t("Add a world clock").into());
        a.ui.set_sheet_query("".into());
    }
    search(app, "");
    show_sheet(app, "city");
}

/// An alarm for this memo (Memo's "Other time or repeat…").
pub fn attach_memo(app: &Shared, id: &str) {
    {
        let mut a = app.borrow_mut();
        a.sheet.memo = Some(id.into());
        a.sheet.label = memo_title(id);
        let l = a.sheet.label.clone();
        a.ui.set_sheet_label(l.into());
        a.ui.set_sheet_more(true);
    }
    refresh(app);
}

fn open_memo_pick(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        let back = std::mem::take(&mut a.sheet);
        a.sheet = Draft {
            kind: "memo".into(),
            back: Some(Box::new(back)),
            ..Default::default()
        };
        a.ui.set_sheet_title(t("Attach a memo").into());
        a.ui.set_sheet_query("".into());
    }
    search(app, "");
    show_sheet(app, "memo");
}

fn show_sheet(app: &Shared, kind: &str) {
    refresh(app);
    let a = app.borrow();
    a.ui.set_menu_open(false);
    a.ui.set_popup_open(false);
    a.ui.set_glass_open(false);
    a.ui.set_sheet(kind.into());
    a.ui.set_sheet_label(a.sheet.label.clone().into());
    let ui = a.ui.clone_strong();
    slint::Timer::single_shot(Duration::from_millis(20), move || ui.invoke_focus_sheet());
}

pub fn close(app: &Shared) {
    let back = app.borrow_mut().sheet.back.take();
    if let Some(b) = back {
        // From a picker back to the alarm it was for.
        let title = if b.target.is_empty() {
            t("New alarm")
        } else {
            t("Edit alarm")
        };
        app.borrow_mut().sheet = *b;
        app.borrow().ui.set_sheet_title(title.into());
        show_sheet(app, "alarm");
        return;
    }
    let a = app.borrow();
    a.ui.set_sheet("".into());
    a.ui.set_sheet_error("".into());
    a.ui.invoke_focus_keys();
}

// ---------------------------------------------------------------- draw

fn row(id: &str, label: &str, kind: i32, on: bool, value: &str) -> SettingRow {
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind,
        on,
        value: value.into(),
        options: ModelRc::default(),
        index: 0,
        enabled: true,
    }
}

fn date_text(d: Date, lang: &str) -> String {
    fmt::day(d, view::today(), lang)
        .replace("Today", t("Today"))
        .replace("Tomorrow", t("Tomorrow"))
}

fn nth_text(n: i8) -> String {
    match n {
        -1 => t("Last").into(),
        n => match glasslet_clock_core::i18n::lang() {
            "ko" => ["첫째", "둘째", "셋째", "넷째", "다섯째"]
                .get(to_int::<usize>((n - 1).max(0)))
                .copied()
                .unwrap_or("")
                .into(),
            _ => ["1st", "2nd", "3rd", "4th", "5th"]
                .get(to_int::<usize>((n - 1).max(0)))
                .copied()
                .unwrap_or("")
                .into(),
        },
    }
}

/// The sheet's numbers, rows and preview from the draft.
pub fn refresh(app: &Shared) {
    let a = app.borrow();
    let d = &a.sheet;
    let lang = a.lang;
    let ui = &a.ui;
    match d.kind.as_str() {
        "alarm" => {
            let (text, ampm) = alarm_time_text(d, a.settings.h24, lang);
            ui.set_sheet_time(text.into());
            ui.set_sheet_ampm(ampm.into());
            ui.set_sheet_days(ModelRc::new(VecModel::from(d.days.to_vec())));
            let today = view::today();
            let wd = if lang == "ko" {
                fmt::WEEKDAYS_KO
            } else {
                fmt::WEEKDAYS_EN
            };
            let mut rows = vec![row("repeat", "Repeat", 2, false, t(REPEATS[d.repeat]))];
            let none = !d.days.iter().any(|x| *x);
            match d.repeat {
                0 if none => rows.push(row(
                    "date",
                    "Date",
                    7,
                    false,
                    &date_text(first_day(d, &a).add_days(d.once_after), lang),
                )),
                1 => rows.push(row(
                    "interval",
                    "Every … days",
                    7,
                    false,
                    &d.interval.to_string(),
                )),
                2 => rows.push(row(
                    "interval",
                    "Every … weeks",
                    7,
                    false,
                    &d.interval.to_string(),
                )),
                3 => rows.push(row(
                    "mday",
                    "Day of the month",
                    7,
                    false,
                    &if d.mday < 0 {
                        t("Last").to_string()
                    } else {
                        d.mday.to_string()
                    },
                )),
                4 => {
                    rows.push(row("nth", "Which week", 7, false, &nth_text(d.nth)));
                    rows.push(row("nthwd", "Weekday", 7, false, wd[usize::from(d.nth_wd)]));
                }
                5 => {
                    rows.push(row("month", "Month", 7, false, &d.month.to_string()));
                    rows.push(row("day", "Day", 7, false, &d.day.to_string()));
                }
                6 => {
                    rows.push(row(
                        "lmonth",
                        "Lunar month",
                        7,
                        false,
                        &d.lmonth.to_string(),
                    ));
                    rows.push(row("lday", "Lunar day", 7, false, &d.lday.to_string()));
                    rows.push(row("leap", "Also in leap months", 1, d.leap_both, ""));
                }
                7 => {
                    rows.push(row("lday", "Lunar day", 7, false, &d.lday.to_string()));
                    rows.push(row("leap", "Also in leap months", 1, d.leap_both, ""));
                }
                _ => {}
            }
            let repeating = d.repeat != 0 || !none;
            if repeating {
                rows.push(row(
                    "holidays",
                    "Not on public holidays",
                    1,
                    d.skip_holidays,
                    "",
                ));
                if !d.target.is_empty() {
                    rows.push(row("skipnext", "Skip the next one", 1, d.skip_next, ""));
                }
                let ends = [t("Never"), t("On a date"), t("After some times")];
                rows.push(row("end", "Ends", 2, false, ends[usize::from(d.end)]));
                if d.end == 1 {
                    rows.push(row(
                        "until",
                        "Last day",
                        7,
                        false,
                        &date_text(today.add_days(d.until_after), lang),
                    ));
                }
                if d.end == 2 {
                    rows.push(row("count", "Times", 7, false, &d.count.to_string()));
                }
            }
            rows.push(row("", "", 0, false, ""));
            let sound = if d.sound.is_empty() {
                a.settings.sound.clone()
            } else {
                d.sound.clone()
            };
            rows.push(row("sound", "Sound", 2, false, t(sound_name(&sound))));
            rows.push(row("try", "Try the sound", 6, false, ""));
            let snooze = if d.snooze == 0 {
                a.settings.snooze
            } else {
                d.snooze
            };
            rows.push(row(
                "snooze",
                "Snooze minutes",
                7,
                false,
                &snooze.to_string(),
            ));
            let tz_name = if d.tz.is_empty() {
                t("This PC's").to_string()
            } else {
                cities::name_of(&d.tz, lang)
            };
            rows.push(row("tz", "Time zone", 2, false, &tz_name));
            rows.push(row("", "", 0, false, ""));
            match &d.memo {
                Some(m) => {
                    rows.push(row("memo-info", "Memo", 5, false, &memo_title(m)));
                    rows.push(row("memo-remove", "Remove the memo", 6, false, ""));
                }
                None => rows.push(row("memo", "Attach a memo…", 6, false, "")),
            }
            ui.set_sheet_rows(ModelRc::new(VecModel::from(rows)));
            // The next five, computed at once.
            let preview = match build_alarm(d, &a) {
                Ok(al) => {
                    let now = glasslet_shell::time::now_ms();
                    let tz = zone::zone(&al.tz);
                    let next: Vec<String> = al
                        .upcoming(now, 5, &a.holidays)
                        .iter()
                        .map(|(t, _)| {
                            let p = zone::parts(*t, &tz);
                            format!(
                                "{} {}",
                                fmt::day(p.date, today, lang),
                                fmt::clock(p.h, p.m, a.settings.h24, lang)
                            )
                        })
                        .collect();
                    ui.set_sheet_error("".into());
                    if next.is_empty() {
                        t("It would never ring.").to_string()
                    } else {
                        format!("{} {}", t("Next:"), next.join(", "))
                    }
                }
                Err(e) => {
                    ui.set_sheet_error(if d.digits.is_empty() {
                        "".into()
                    } else {
                        e.into()
                    });
                    String::new()
                }
            };
            ui.set_sheet_preview(preview.into());
        }
        "timer" => {
            let ms = parse::keypad_duration(&d.digits);
            ui.set_sheet_time(timer_text(&d.digits).into());
            ui.set_sheet_ampm("".into());
            ui.set_sheet_rows(ModelRc::new(VecModel::from(vec![row(
                "trepeat",
                "Start again when it ends",
                1,
                d.timer_repeat,
                "",
            )])));
            ui.set_sheet_preview("".into());
            ui.set_sheet_error(if ms == 0 && !d.digits.is_empty() {
                t("Type a length").into()
            } else {
                "".into()
            });
            ui.set_sheet_more(true);
        }
        _ => {}
    }
}

/// `07:30` / `7:30` + `오전`, or `--:--` while nothing is typed.
/// The time as Save will read it (`7` is 07:00, `730` is 07:30); while
/// the digits are no time yet, the digits as typed.
fn alarm_time_text(d: &Draft, h24: bool, lang: &str) -> (String, String) {
    let ampm = if h24 {
        String::new()
    } else if lang == "ko" {
        (if d.pm { "오후" } else { "오전" }).into()
    } else {
        (if d.pm { "PM" } else { "AM" }).into()
    };
    if d.digits.is_empty() {
        return ("--:--".into(), ampm);
    }
    if let Some((h, m)) = draft_time(d, h24) {
        let shown = if h24 {
            h
        } else if h % 12 == 0 {
            12
        } else {
            h % 12
        };
        return (format!("{shown:02}:{m:02}"), ampm);
    }
    (d.digits.clone(), ampm)
}

fn timer_text(digits: &str) -> String {
    let p = format!("{digits:0>6}");
    let (h, rest) = p.split_at(p.len() - 4);
    let h = h.trim_start_matches('0');
    if h.is_empty() {
        format!("{}:{}", &rest[..2], &rest[2..])
    } else {
        format!("{h}:{}:{}", &rest[..2], &rest[2..])
    }
}

fn sound_name(s: &str) -> &'static str {
    match s {
        "chime" => "Chime",
        "beep" => "Beep",
        _ => "Glass",
    }
}

fn memo_title(id: &str) -> String {
    let root = glasslet_memo_core::data_root_saved();
    std::fs::read_to_string(root.join(id))
        .ok()
        .map(|t| glasslet_memo_core::names::title_of(&t))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            id.rsplit('/')
                .next()
                .unwrap_or(id)
                .trim_end_matches(".md")
                .to_string()
        })
}

/// The day a one-time alarm first can ring: today if its time is still
/// ahead, else tomorrow.
fn first_day(d: &Draft, a: &App) -> Date {
    let today = view::today();
    let Some((h, m)) = draft_time(d, a.settings.h24) else {
        return today;
    };
    let now = glasslet_shell::time::now_ms();
    let tz = zone::zone(&d.tz);
    match zone::instant(today, h, m, &tz) {
        Some(t) if t > now => today,
        _ => today.add_days(1),
    }
}

fn draft_time(d: &Draft, h24: bool) -> Option<(u8, u8)> {
    let (h, m) = parse::keypad_time(&d.digits)?;
    if h24 {
        return Some((h, m));
    }
    if !(1..=12).contains(&h) {
        return None;
    }
    Some(((h % 12) + if d.pm { 12 } else { 0 }, m))
}

/// The alarm the draft describes.
fn build_alarm(d: &Draft, a: &App) -> Result<Alarm, String> {
    let (h, m) = draft_time(d, a.settings.h24).ok_or_else(|| t("Not a time of day").to_string())?;
    let today = view::today();
    let none = !d.days.iter().any(|x| *x);
    let mut start = d.start.unwrap_or(today);
    let mut rule = match d.repeat {
        0 if none => None,
        0 => {
            let days: Vec<u8> = (0..7u8).filter(|i| d.days[usize::from(*i)]).collect();
            Some(if days.len() == 7 {
                Rule::daily()
            } else {
                Rule::weekly(&days)
            })
        }
        1 => {
            let mut r = Rule::daily();
            r.interval = d.interval.max(1);
            Some(r)
        }
        2 => {
            let mut days: Vec<u8> = (0..7u8).filter(|i| d.days[usize::from(*i)]).collect();
            if days.is_empty() {
                days.push(today.weekday());
            }
            let mut r = Rule::weekly(&days);
            r.interval = d.interval.max(1);
            Some(r)
        }
        3 => {
            let mut r = Rule::daily();
            r.freq = Freq::Monthly;
            r.by_month_day = vec![d.mday];
            Some(r)
        }
        4 => {
            let mut r = Rule::daily();
            r.freq = Freq::Monthly;
            r.by_day = vec![(d.nth, d.nth_wd)];
            Some(r)
        }
        5 => {
            let mut r = Rule::daily();
            r.freq = Freq::Yearly;
            r.by_month = vec![d.month];
            r.by_month_day = vec![d.day.cast_signed()];
            Some(r)
        }
        6 | 7 => {
            let mut r = Rule::daily();
            r.freq = if d.repeat == 6 {
                Freq::Yearly
            } else {
                Freq::Monthly
            };
            r.lunar = Some(LunarRule {
                month: (d.repeat == 6).then_some(d.lmonth),
                day: d.lday,
                leap: if d.leap_both {
                    LeapMode::Both
                } else {
                    LeapMode::Normal
                },
            });
            Some(r)
        }
        _ => None,
    };
    if let Some(r) = rule.as_mut() {
        match d.end {
            1 => r.until = Some(today.add_days(d.until_after)),
            2 => r.count = Some(d.count.max(1)),
            _ => {}
        }
        // A new repeating alarm starts today.
        if d.target.is_empty() {
            start = today;
        }
    } else {
        start = first_day(d, a).add_days(d.once_after);
    }
    let id = if d.target.is_empty() {
        glasslet_clock_core::alarm::new_id(glasslet_shell::time::now_ms(), &|s| {
            a.alarms.get(s).is_some()
        })
    } else {
        d.target.clone()
    };
    let mut al = Alarm::new(id, h, m, start);
    al.label = a.ui.get_sheet_label().trim().to_string();
    al.tz.clone_from(&d.tz);
    al.rule = rule;
    al.skip_holidays = d.skip_holidays && al.rule.is_some();
    al.sound.clone_from(&d.sound);
    al.snooze = d.snooze;
    al.memo.clone_from(&d.memo);
    al.created = if d.created == 0 {
        glasslet_shell::time::now_ms()
    } else {
        d.created
    };
    if d.skip_next && al.rule.is_some() {
        let now = glasslet_shell::time::now_ms();
        let mut probe = al.clone();
        probe.skip_next = None;
        al.skip_next = probe.next_after(now, &a.holidays).map(|(_, day)| day);
    }
    Ok(al)
}

// ---------------------------------------------------------------- input

fn key(app: &Shared, k: &str) {
    {
        let mut a = app.borrow_mut();
        let max = if a.sheet.kind == "timer" { 6 } else { 4 };
        let d = &mut a.sheet;
        match k {
            "back" => {
                d.digits.pop();
            }
            "ampm" => d.pm = !d.pm,
            "a" => d.pm = false,
            "p" => d.pm = true,
            "00" => {
                for _ in 0..2 {
                    if d.digits.len() < max && !d.digits.is_empty() {
                        d.digits.push('0');
                    }
                }
            }
            k if k.len() == 1 && k.chars().all(|c| c.is_ascii_digit()) => {
                if d.digits.len() >= max {
                    // A full field starts over (as a microwave's).
                    d.digits.clear();
                }
                if !(d.digits.is_empty() && k == "0" && d.kind == "timer") {
                    d.digits.push_str(k);
                }
            }
            _ => return,
        }
    }
    refresh(app);
}

fn step_i(v: i64, by: i64, lo: i64, hi: i64) -> i64 {
    let n = v + by;
    if n < lo {
        hi
    } else if n > hi {
        lo
    } else {
        n
    }
}

pub fn chose(app: &Shared, id: &str) {
    let (key, arg) = id.split_once(':').map_or((id, ""), |(k, v)| (k, v));
    let by: i64 = arg.trim_start_matches('+').parse().unwrap_or(1);
    match key {
        "memo" => return open_memo_pick(app),
        // Eight kinds: a list to pick from, not eight presses.
        "repeat" if arg.is_empty() => {
            let cur = app.borrow().sheet.repeat;
            let items: Vec<MenuEntry> = REPEATS
                .iter()
                .enumerate()
                .map(|(i, r)| MenuEntry {
                    id: format!("repeat:={i}").into(),
                    label: format!("{}{}", if i == cur { "✓ " } else { "" }, t(r)).into(),
                    ..Default::default()
                })
                .collect();
            let w = app
                .borrow()
                .ui
                .window()
                .size()
                .to_logical(app.borrow().ui.window().scale_factor())
                .width;
            menus::popup(app, "sheet", "", items, (w / 2.0 - 90.0).max(8.0), 120.0);
            return;
        }
        "delete" => {
            let id = app.borrow().sheet.target.clone();
            close(app);
            view::delete_alarms(app, &[id]);
            return;
        }
        "try" => {
            let mut a = app.borrow_mut();
            let s = if a.sheet.sound.is_empty() {
                a.settings.sound.clone()
            } else {
                a.sheet.sound.clone()
            };
            let (dir, vol) = (a.paths.state.clone(), a.settings.volume);
            a.player.preview(&dir, &s, vol);
            if a.player.silent {
                a.toast(t("Sounds are off in this test run"), 0, "");
            }
            return;
        }
        _ => {}
    }
    {
        let mut a = app.borrow_mut();
        let world = a.world.clone();
        let snooze_default = a.settings.snooze;
        let d = &mut a.sheet;
        match key {
            "repeat" => {
                d.repeat = arg
                    .strip_prefix('=')
                    .and_then(|i| i.parse().ok())
                    .unwrap_or(d.repeat + 1)
                    % REPEATS.len();
            }
            "interval" => d.interval = to_int::<u32>(step_i(i64::from(d.interval), by, 1, 99)),
            "mday" => {
                // 1 … 31, then "last" (-1).
                let v = if d.mday < 0 { 32 } else { i64::from(d.mday) };
                let n = step_i(v, by, 1, 32);
                d.mday = if n == 32 { -1 } else { to_int::<i8>(n) };
            }
            "nth" => {
                let v = if d.nth < 0 { 6 } else { i64::from(d.nth) };
                let n = step_i(v, by, 1, 6);
                d.nth = if n == 6 { -1 } else { to_int::<i8>(n) };
            }
            "nthwd" => d.nth_wd = to_int::<u8>(step_i(i64::from(d.nth_wd), by, 0, 6)),
            "month" => d.month = to_int::<u8>(step_i(i64::from(d.month), by, 1, 12)),
            "day" => d.day = to_int::<u8>(step_i(i64::from(d.day), by, 1, 31)),
            "lmonth" => d.lmonth = to_int::<u8>(step_i(i64::from(d.lmonth), by, 1, 12)),
            "lday" => d.lday = to_int::<u8>(step_i(i64::from(d.lday), by, 1, 30)),
            "leap" => d.leap_both = !d.leap_both,
            "date" => d.once_after = (d.once_after + by).max(0),
            "holidays" => d.skip_holidays = !d.skip_holidays,
            "skipnext" => d.skip_next = !d.skip_next,
            "end" => d.end = (d.end + 1) % 3,
            "until" => d.until_after = (d.until_after + by).max(0),
            "count" => d.count = to_int::<u32>(step_i(i64::from(d.count), by, 1, 999)),
            "sound" => {
                let cur = glasslet_clock_core::alarm::SOUNDS
                    .iter()
                    .position(|s| *s == d.sound)
                    .map_or(0, |i| i + 1);
                let next = (cur + 1) % (glasslet_clock_core::alarm::SOUNDS.len() + 1);
                d.sound = if next == 0 {
                    String::new()
                } else {
                    glasslet_clock_core::alarm::SOUNDS[next - 1].into()
                };
            }
            "snooze" => {
                let v = if d.snooze == 0 {
                    snooze_default
                } else {
                    d.snooze
                };
                d.snooze = to_int::<u32>(step_i(i64::from(v), by, 1, 60));
            }
            "tz" => {
                // This PC's zone, then each world clock's.
                let i = world.iter().position(|z| *z == d.tz).map_or(0, |i| i + 1);
                let n = (i + 1) % (world.len() + 1);
                d.tz = if n == 0 {
                    String::new()
                } else {
                    world[n - 1].clone()
                };
            }
            "memo-remove" => d.memo = None,
            "trepeat" => d.timer_repeat = !d.timer_repeat,
            _ => return,
        }
    }
    refresh(app);
}

fn day(app: &Shared, i: usize) {
    {
        let mut a = app.borrow_mut();
        if let Some(x) = a.sheet.days.get_mut(i) {
            *x = !*x;
        }
        // Weekdays mean "these days": back to the plain repeat.
        if a.sheet.repeat != 0 && a.sheet.repeat != 2 {
            a.sheet.repeat = 0;
        }
    }
    refresh(app);
}

/// Save (or start) and close; `false` just closes.
fn done(app: &Shared, ok: bool) {
    if !ok {
        return close(app);
    }
    let kind = app.borrow().sheet.kind.clone();
    match kind.as_str() {
        "alarm" => {
            let built = {
                let a = app.borrow();
                build_alarm(&a.sheet, &a)
            };
            match built {
                Ok(al) => {
                    {
                        let mut a = app.borrow_mut();
                        let next = al.next_after(glasslet_shell::time::now_ms(), &a.holidays);
                        match a.alarms.get_mut(&al.id) {
                            Some(x) => *x = al.clone(),
                            None => a.alarms.list.push(al.clone()),
                        }
                        a.save_alarms();
                        let msg = match next {
                            Some((t, _)) => {
                                let p = zone::parts(t, &zone::zone(&al.tz));
                                tf(
                                    "Rings {} {} ({})",
                                    &[
                                        &fmt::day(p.date, view::today(), a.lang),
                                        &fmt::clock(p.h, p.m, a.settings.h24, a.lang),
                                        &fmt::ahead(t - glasslet_shell::time::now_ms(), a.lang),
                                    ],
                                )
                            }
                            None => t("It would never ring.").to_string(),
                        };
                        a.toast(&msg, 0, "");
                    }
                    close(app);
                    view::refresh_alarms(app);
                    view::refresh_face(app);
                }
                Err(e) => app.borrow().ui.set_sheet_error(e.into()),
            }
        }
        "timer" => {
            let (ms, label, repeat, target) = {
                let a = app.borrow();
                (
                    parse::keypad_duration(&a.sheet.digits),
                    a.ui.get_sheet_label().trim().to_string(),
                    a.sheet.timer_repeat,
                    a.sheet.target.clone(),
                )
            };
            if ms <= 0 {
                app.borrow().ui.set_sheet_error(t("Type a length").into());
                return;
            }
            close(app);
            if target.is_empty() {
                view::start_timer(app, ms, &label, repeat, None);
            } else {
                {
                    let mut a = app.borrow_mut();
                    if let Some(tm) = a.state.timers.iter_mut().find(|x| x.id == target) {
                        tm.dur = ms;
                        tm.label = label;
                        tm.repeat = repeat;
                        tm.reset();
                    }
                    a.save_state();
                }
                view::refresh_timers(app);
            }
        }
        "label" => {
            let (of, id, label) = {
                let a = app.borrow();
                (
                    a.sheet.label_of.clone(),
                    a.sheet.target.clone(),
                    a.ui.get_sheet_label().trim().to_string(),
                )
            };
            {
                let mut a = app.borrow_mut();
                if of == "timer" {
                    if let Some(x) = a.state.timers.iter_mut().find(|x| x.id == id) {
                        x.label = label;
                    }
                } else if let Some(x) = a.state.stopwatches.iter_mut().find(|x| x.id == id) {
                    x.label = label;
                }
                a.save_state();
            }
            close(app);
            view::refresh_timers(app);
            view::refresh_sws(app);
        }
        _ => close(app),
    }
}

/// The picker's search: cities, or memos.
fn search(app: &Shared, q: &str) {
    let kind = app.borrow().sheet.kind.clone();
    let lang = app.borrow().lang;
    let (rows, ids): (Vec<PickRow>, Vec<String>) = if kind == "city" {
        let mut rows: Vec<PickRow> = cities::search(q)
            .into_iter()
            .take(80)
            .map(|c| PickRow {
                id: c.tz.into(),
                title: if lang == "ko" {
                    format!("{} · {}", c.ko, c.country_ko)
                } else {
                    format!("{}, {}", c.en, c.country_en)
                }
                .into(),
                sub: c.tz.into(),
            })
            .collect();
        // An IANA id typed in full.
        if q.contains('/') && zone::valid(q.trim()) && !rows.iter().any(|r| r.id == q.trim()) {
            rows.insert(
                0,
                PickRow {
                    id: q.trim().into(),
                    title: q.trim().into(),
                    sub: t("Time zone").into(),
                },
            );
        }
        (rows, Vec::new())
    } else {
        let root = glasslet_memo_core::data_root_saved();
        let listing = glasslet_memo_core::store::list(&root);
        let mut found: Vec<(u64, String, String)> = listing
            .files
            .iter()
            .filter_map(|(path, modified, _)| {
                let text = std::fs::read_to_string(root.join(path)).ok()?;
                let title = glasslet_memo_core::names::title_of(&text);
                let title = if title.is_empty() {
                    path.clone()
                } else {
                    title
                };
                (q.trim().is_empty()
                    || glasslet_memo_core::search::find(&format!("{title}\n{text}"), q.trim())
                        .is_some())
                .then(|| (*modified, path.clone(), title))
            })
            .collect();
        found.sort_by_key(|b| std::cmp::Reverse(b.0));
        found.truncate(80);
        let ids = found.iter().map(|f| f.1.clone()).collect();
        let rows = found
            .into_iter()
            .map(|(m, path, title)| PickRow {
                id: path.into(),
                title: title.into(),
                sub: glasslet_shell::time::date_of(to_int::<i64>(m)).into(),
            })
            .collect();
        (rows, ids)
    };
    let mut a = app.borrow_mut();
    a.sheet.picks = ids;
    a.ui.set_sheet_picks(ModelRc::new(VecModel::from(rows)));
}

fn pick(app: &Shared, id: &str) {
    let kind = app.borrow().sheet.kind.clone();
    if kind == "city" {
        close(app);
        view::add_city(app, id);
    } else if kind == "memo" {
        if let Some(b) = app.borrow_mut().sheet.back.as_mut() {
            b.memo = Some(id.into());
            b.label = if b.label.is_empty() {
                memo_title(id)
            } else {
                b.label.clone()
            };
        }
        close(app);
    }
}

pub fn wire(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    let w = Rc::downgrade(app);
    let up = move || w.upgrade();
    ui.on_sheet_key({
        let up = up.clone();
        move |k| {
            if let Some(app) = up() {
                key(&app, &k);
            }
        }
    });
    ui.on_sheet_chose({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                chose(&app, &id);
            }
        }
    });
    ui.on_sheet_day({
        let up = up.clone();
        move |i| {
            if let Some(app) = up() {
                day(&app, to_int::<usize>(i.max(0)));
            }
        }
    });
    ui.on_sheet_done({
        let up = up.clone();
        move |ok| {
            if let Some(app) = up() {
                // The name typed so far stays in the draft.
                let l = app.borrow().ui.get_sheet_label().to_string();
                app.borrow_mut().sheet.label = l;
                done(&app, ok);
            }
        }
    });
    ui.on_sheet_search({
        let up = up.clone();
        move |q| {
            if let Some(app) = up() {
                search(&app, &q);
            }
        }
    });
    ui.on_sheet_pick({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                pick(&app, &id);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn short_alarm_digits_show_what_save_stores() {
        let d = |digits: &str| super::Draft {
            digits: digits.into(),
            ..Default::default()
        };
        assert_eq!(super::alarm_time_text(&d("7"), true, "en").0, "07:00");
        assert_eq!(super::alarm_time_text(&d("730"), true, "en").0, "07:30");
        assert_eq!(super::alarm_time_text(&d("19"), true, "en").0, "19:00");
        assert_eq!(super::alarm_time_text(&d("99"), true, "en").0, "99");
        assert_eq!(super::draft_time(&d("7"), true), Some((7, 0)));
        let mut pm = d("730");
        pm.pm = true;
        assert_eq!(super::draft_time(&pm, false), Some((19, 30)));
        assert_eq!(
            super::alarm_time_text(&pm, false, "en"),
            ("07:30".into(), "PM".into())
        );
    }

    #[test]
    fn timer_digits() {
        assert_eq!(super::timer_text("2530"), "25:30");
        assert_eq!(super::timer_text("13000"), "1:30:00");
        assert_eq!(super::timer_text(""), "00:00");
    }
}
