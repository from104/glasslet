//! Dates, reminders and notes in words.

use glasslet_cal_core::Date;
use glasslet_todo_core::{Due, Head};

use crate::app::App;
use crate::i18n::{lang, t, tf};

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
                let (h, m) = hm0.split_once(':').map_or((9, 0), |(h, m)| {
                    (h.parse().unwrap_or(9), m.parse().unwrap_or(0))
                });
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

pub fn head_text(app: &App, h: &Head, today: Date) -> String {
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
