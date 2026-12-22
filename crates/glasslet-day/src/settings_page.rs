//! The Settings page.

use glasslet_num::to_int;
use slint::{ComponentHandle, Model};

use crate::app::{App, Shared, ui_words, werr};
use crate::calendars::tint_word;
use crate::i18n;
use crate::i18n::t;
use crate::menu::popup;
use crate::platform;
use crate::settings::Settings;
use crate::sync;
use crate::view;
use crate::view::model;
use crate::{SettingRow, Tint, Tints, UiTxt};

pub fn srow(id: &str, label: &str, kind: i32, on: bool, value: &str) -> SettingRow {
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind,
        on,
        value: value.into(),
        options: slint::ModelRc::default(),
        index: 0,
        enabled: true,
    }
}

/// A choice that shows its current value and steps to the next on a press
/// (kind 2, as Clock's settings: the state is always visible).
fn group(id: &str, label: &str, options: &[&str], index: i32) -> SettingRow {
    let i = to_int::<usize>(index.clamp(0, to_int::<i32>(options.len()) - 1));
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind: 2,
        on: false,
        value: t(options[i]).into(),
        options: slint::ModelRc::default(),
        index,
        enabled: true,
    }
}

/// The next choice for a setting pressed (kind 2 rows cycle).
fn next_choice(a: &App, key: &str) -> Option<i32> {
    let cur_len = |cur: i32, n: i32| Some((cur + 1) % n);
    match key {
        "lang" => cur_len(
            match a.settings.lang.as_str() {
                "ko" => 1,
                "en" => 2,
                _ => 0,
            },
            3,
        ),
        "look" => cur_len(crate::platform::look::current().0, 3),
        "week" => cur_len(i32::from(a.shared.week_start == 0), 2),
        "h24" => cur_len(i32::from(!a.shared.h24), 2),
        "lunar" => cur_len(a.settings.lunar, 3),
        "minutes" => cur_len(
            match a.settings.minutes {
                30 => 0,
                120 => 2,
                _ => 1,
            },
            3,
        ),
        "remind" => cur_len(
            match a.settings.remind.as_str() {
                "-10m" => 1,
                "-1h" => 2,
                _ => 0,
            },
            3,
        ),
        "tint" => cur_len(
            to_int::<i32>(glasslet_shell::tint::index(&a.settings.tint).unwrap_or(2)),
            to_int::<i32>(glasslet_shell::tint::TINTS.len()),
        ),
        _ => None,
    }
}

/// Settings another PC (through the sync) or program changed: shown at once.
pub fn absorb_settings(app: &Shared) {
    let Some(text) = app.borrow_mut().settings_file.changed() else {
        return;
    };
    let new = Settings::parse(&text);
    {
        let mut a = app.borrow_mut();
        if new == a.settings {
            return;
        }
        let old = std::mem::replace(&mut a.settings, new);
        if old.lang != a.settings.lang {
            let l = i18n::set_lang(&a.settings.lang);
            let _ = slint::select_bundled_translation(l);
            ui_words(a.ui.global::<UiTxt>());
        }
        if old.motion != a.settings.motion {
            a.ui.set_motion(a.settings.motion);
            glasslet_shell::shown::set_animations(a.settings.motion);
        }
        if old.tint != a.settings.tint {
            let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
            a.ui.set_tint(view::tint_named(&all, &a.settings.tint));
            a.ui.set_tint_pick(to_int::<i32>(
                glasslet_shell::tint::index(&a.settings.tint).unwrap_or(2),
            ));
        }
    }
    if app.borrow().ui.get_page() == "settings" {
        settings_rows(app);
    }
    view::refresh_all(app);
}

pub fn settings_rows(app: &Shared) {
    let a = app.borrow();
    let s = &a.settings;
    let lang = match s.lang.as_str() {
        "ko" => 1,
        "en" => 2,
        _ => 0,
    };
    let look = crate::platform::look::current().0;
    let def_cal = a
        .store
        .default_cal()
        .map(|c| c.name.clone())
        .unwrap_or_default();
    let remind = match s.remind.as_str() {
        "-10m" => 1,
        "-1h" => 2,
        _ => 0,
    };
    let tint_names: Vec<&str> = glasslet_shell::tint::TINTS
        .iter()
        .map(|n| tint_word(n))
        .collect();
    let rows = vec![
        group("lang", "Language", &["System", "한국어", "English"], lang),
        group(
            "look",
            "Light or dark",
            &["Follow the desktop", "Light", "Dark"],
            look,
        ),
        srow("motion", "Animations", 1, s.motion, ""),
        srow("", "", 0, false, ""),
        group(
            "week",
            "Week starts on (all Glasslet apps)",
            &["Sunday", "Monday"],
            i32::from(a.shared.week_start == 0),
        ),
        group(
            "h24",
            "Clock (all Glasslet apps)",
            &["24-hour", "12-hour"],
            i32::from(!a.shared.h24),
        ),
        group(
            "lunar",
            "Lunar dates",
            &["Off", "1st and 15th", "Every day"],
            s.lunar,
        ),
        srow("holidays", "Korean holidays", 1, s.holidays, ""),
        srow("todos", "Task due dates (Glasslet Todo)", 1, s.todos, ""),
        srow("", "", 0, false, ""),
        group(
            "tint",
            "Color",
            &tint_names,
            to_int::<i32>(glasslet_shell::tint::index(&s.tint).unwrap_or(2)),
        ),
        srow("defcal", "Default calendar", 2, false, &def_cal),
        group(
            "minutes",
            "New event length",
            &["30 min", "1 hour", "2 hours"],
            match s.minutes {
                30 => 0,
                120 => 2,
                _ => 1,
            },
        ),
        group(
            "remind",
            "New event reminder",
            &["None", "10 min before", "1 hour before"],
            remind,
        ),
    ];
    let mut rows = rows;
    rows.extend(sync::rows(app));
    // Google Drive sync: the Suite's shared block (SUITE-SYNC-DESIGN §8),
    // beside the calendar accounts (their own sign-ins).
    let (lang, now) = (i18n::lang(), glasslet_shell::time::now_ms());
    let ss = &a.settings_sync;
    for r in ss.head(lang, now, false).into_iter().chain(ss.tail(lang)) {
        rows.push(srow(&r.id, &r.label, r.kind_code(), r.on, &r.value));
    }
    if platform::MOBILE {
        // Phone: no Todo to read yet, no window colour bar (the drawer has one too).
        rows.retain(|r| r.id != "todos");
    } else {
        rows.push(srow("", "", 0, false, ""));
        rows.push(srow(
            "folder",
            "Data folder",
            5,
            false,
            &a.roots.day.display().to_string(),
        ));
    }
    if !platform::MOBILE {
        rows.retain(|r| r.id != "tint");
    }
    // Slint's royalty-free license: "Made with Slint" where the app tells about itself.
    rows.push(SettingRow {
        id: "made-with".into(),
        kind: 10,
        value: concat!("Glasslet Day ", env!("CARGO_PKG_VERSION")).into(),
        ..Default::default()
    });
    a.ui.set_settings(model(rows));
}

pub fn setting(app: &Shared, id: &str) {
    // "Made with Slint" (Slint's license).
    if id == "made-with" {
        return crate::platform::open_url("https://slint.dev");
    }
    if glasslet_settings_sync::panel::is_account_row(id) {
        {
            let cx = glasslet_settings_sync::panel::Ctx {
                open: platform::open_url,
                after: glasslet_settings_sync::panel::settings_on,
                auth_lost: false,
                extra: &[],
            };
            app.borrow_mut()
                .settings_sync
                .press(id, glasslet_shell::time::now_ms(), &cx);
        }
        settings_rows(app);
        return;
    }
    if id.starts_with("sync-") {
        {
            let mut a = app.borrow_mut();
            if id == "sync-now" {
                a.settings_sync.soon();
            } else {
                let cx = glasslet_settings_sync::panel::Ctx {
                    open: platform::open_url,
                    after: glasslet_settings_sync::panel::settings_on,
                    auth_lost: false,
                    extra: &[],
                };
                a.settings_sync
                    .press(id, glasslet_shell::time::now_ms(), &cx);
            }
        }
        settings_rows(app);
        return;
    }
    if id.starts_with("acct") {
        let (key, idx) = match id.strip_prefix("acct-add:") {
            Some(i) => ("acct-add", i.parse::<i32>().ok()),
            None => (id, None),
        };
        sync::setting(app, key, idx);
        return;
    }
    let (key, idx) = match id.split_once(':') {
        Some((k, i)) => (k, i.parse::<i32>().ok()),
        None => (id, next_choice(&app.borrow(), id)),
    };
    {
        let mut a = app.borrow_mut();
        match (key, idx) {
            ("lang", Some(i)) => {
                a.settings.lang = ["", "ko", "en"][to_int::<usize>(i.clamp(0, 2))].into();
                let l = i18n::set_lang(&a.settings.lang);
                let _ = slint::select_bundled_translation(l);
                ui_words(a.ui.global::<UiTxt>());
            }
            ("look", Some(i)) => crate::platform::look::set_mode(i),
            ("motion", _) => {
                a.settings.motion = !a.settings.motion;
                a.ui.set_motion(a.settings.motion);
                glasslet_shell::shown::set_animations(a.settings.motion);
            }
            ("week", Some(i)) => {
                a.shared.week_start = if i == 1 { 0 } else { 6 };
                let _ = a.shared.save(&a.config_root);
            }
            ("h24", Some(i)) => {
                a.shared.h24 = i == 0;
                let _ = a.shared.save(&a.config_root);
            }
            ("lunar", Some(i)) => a.settings.lunar = i,
            ("holidays", _) => a.settings.holidays = !a.settings.holidays,
            ("todos", _) => a.settings.todos = !a.settings.todos,
            ("minutes", Some(i)) => {
                a.settings.minutes = [30, 60, 120][to_int::<usize>(i.clamp(0, 2))]
            }
            ("remind", Some(i)) => {
                a.settings.remind = ["", "-10m", "-1h"][to_int::<usize>(i.clamp(0, 2))].into();
            }
            ("tint", Some(i)) => {
                drop(a);
                // The handler borrows `app` mutably: no borrow may be held here.
                let ui = app.borrow().ui.clone_strong();
                ui.invoke_colour_chosen(i);
                settings_rows(app);
                return;
            }
            ("defcal", _) => {
                drop(a);
                let cals: Vec<(String, String)> = app
                    .borrow()
                    .store
                    .cals
                    .iter()
                    .map(|c| (c.id.clone(), c.name.clone()))
                    .collect();
                let items: Vec<(&str, &str)> =
                    cals.iter().map(|(i, n)| (i.as_str(), n.as_str())).collect();
                popup(app, "settings", "defcal", items, None);
                return;
            }
            _ => return,
        }
        a.save_settings();
    }
    settings_rows(app);
    view::refresh_all(app);
}

pub fn setting_value(app: &Shared, id: &str, v: &str) {
    if id == "defcal" {
        let r = app.borrow_mut().store.set_default(v);
        if let Err(e) = r {
            app.borrow_mut().toast(&werr(&e), 1, "");
        }
        settings_rows(app);
        view::refresh_cals(app);
    }
}
