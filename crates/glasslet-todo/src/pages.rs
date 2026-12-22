//! The pages over the list: settings, trash, help (TODO-DESIGN §3, §10).

use glasslet_num::to_int;
use glasslet_todo_core::store::{DAY_MS, TRASH_DAYS};
use slint::{ComponentHandle, SharedString};

use crate::app::{App, Shared, now_ms, ui_words, werr};
use crate::i18n::{t, tf};
use crate::view::{self, model};
use crate::{DocRow, SettingRow, TaskRow, UiTxt};

/// The keys (the help page shows this table, so help and code agree).
pub const KEYS: [(&str, &str); 32] = [
    ("N · Ctrl+N", "Quick add (Enter adds, the field stays)"),
    ("/ · Ctrl+F", "Search the lists shown"),
    ("L", "Lists and filters panel (a narrow window)"),
    (
        "1 2 3 4 5 6",
        "Today · upcoming · overdue · finished · all · starred",
    ),
    ("↑ ↓  Home End", "Pick a task"),
    (
        "Shift+↑↓ · Ctrl+A",
        "Pick more · pick all (Ctrl+click, Shift+click too)",
    ),
    (
        "Enter · F2",
        "Edit the title (a click too); Enter again: a new task below",
    ),
    ("E", "Details (a double click too)"),
    ("Space", "Done / not done"),
    ("Delete", "To the trash (undo with U)"),
    (
        "Tab Shift+Tab · ] [ · Ctrl+] Ctrl+[",
        "Make a subtask · back to the top level",
    ),
    ("A · Ctrl+Alt+Enter", "Add a subtask"),
    ("Ctrl+↑↓ · Alt+↑↓", "Move one place (lists and All)"),
    ("Ctrl+Shift+↑↓", "To the top · to the bottom"),
    (
        "V",
        "Move mode: ↑ ↓ move, Home End to the ends, Enter or Esc ends",
    ),
    (
        "↕ ↔",
        "Drag a row: reorder; right makes a subtask, left undoes it",
    ),
    ("D", "Due (picker: T today, W next week, 0 none)"),
    ("B", "Reminder (Clock rings it)"),
    ("S · + = · -", "Star on or off · star · unstar"),
    ("M · G", "Move to a list · go to a list"),
    ("H", "Fold or open the finished group"),
    ("O · . · Menu key", "The task menu (right click too)"),
    ("U · Ctrl+Z · Ctrl+Y", "Undo · redo (20 steps)"),
    ("Esc", "Closes the top thing first"),
    ("F1 · ? · Ctrl+/", "Help (this page)"),
    ("Ctrl+, · Alt+D", "Settings · light or dark"),
    ("F11", "Full screen"),
    ("F5", "Sync with Google Drive now"),
    ("F6", "Short tips"),
    ("Esc, Tab", "Every button, with a ring"),
    ("⋯", "List menu: sort by my order, date, star, recent"),
    (
        "Quick add",
        "보고서 내일 3시 @업무 #보고 ! · \"3월 보고서\" stays text",
    ),
];

pub fn show(app: &Shared, page: &str) {
    // What the page covers is put away: typed text written, the panel
    // closed, move mode and pop-ups ended.
    crate::tree_ui::flush_inline(app);
    if !crate::detail::flush_detail(app) {
        return;
    }
    if app.borrow().moving.is_some() {
        crate::order::end_move(app);
    }
    app.borrow_mut().detail = None;
    match page {
        "settings" => settings_rows(app),
        "help" => help_rows(app),
        "about" => about_rows(app),
        "trash" => trash_rows(app),
        _ => {}
    }
    let a = app.borrow();
    a.ui.set_detail_open(false);
    let _ = a.ui.invoke_close_popups();
    a.ui.set_page(page.into());
    // The focused field may hide under the page; keys must still arrive.
    a.ui.invoke_focus_keys();
}

fn srow(id: &str, label: &str, kind: i32, on: bool, value: &str) -> SettingRow {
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

/// A choice that shows its value and steps to the next on a press.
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

const REMINDS: [&str; 4] = ["", "0m", "-10m", "-1h"];

pub fn settings_rows(app: &Shared) {
    let a = app.borrow();
    let mut rows = app_rows(&a);
    // A phone's data folder is the app's own (nothing to open or choose).
    if !crate::platform::MOBILE {
        rows.push(srow("", "", 0, false, ""));
        rows.push(srow(
            "folder",
            "Data folder",
            5,
            false,
            &a.roots.todo.display().to_string(),
        ));
    }
    rows.extend(google_rows(&a));
    // Kept values stay reachable after signing out.
    if !crate::platform::MOBILE {
        let wide = |id: &str, label: String| SettingRow {
            id: id.into(),
            label: label.into(),
            kind: 6,
            on: false,
            value: SharedString::new(),
            options: slint::ModelRc::default(),
            index: 0,
            enabled: true,
        };
        rows.push(wide(
            "sync-kept",
            tf("Open kept values ({})", &[&a.sync.aside.to_string()]),
        ));
    }
    // Slint's royalty-free license: "Made with Slint" where the app tells about itself.
    rows.push(SettingRow {
        id: "made-with".into(),
        kind: 10,
        value: concat!("Glasslet Todo ", env!("CARGO_PKG_VERSION")).into(),
        ..Default::default()
    });
    a.ui.set_settings(model(rows));
}

/// Todo's own settings and the Suite's shared ones.
fn app_rows(a: &App) -> Vec<SettingRow> {
    let s = &a.settings;
    let lang = match s.lang.as_str() {
        "ko" => 1,
        "en" => 2,
        _ => 0,
    };
    let def = a.store.list(&s.default_list).map_or_else(
        || {
            a.store
                .lists
                .first()
                .map_or_else(|| t("Tasks").into(), |l| l.list.name.clone())
        },
        |l| l.name.clone(),
    );
    let remind = to_int::<i32>(REMINDS.iter().position(|r| *r == s.remind).unwrap_or(0));
    vec![
        group("lang", "Language", &["System", "한국어", "English"], lang),
        group(
            "look",
            "Light or dark",
            &["Follow the desktop", "Light", "Dark"],
            crate::platform::look::current().0,
        ),
        srow("motion", "Animations", 1, s.motion, ""),
        srow("", "", 0, false, ""),
        srow("deflist", "Default list", 2, false, &def),
        group(
            "newpos",
            "New tasks go",
            &["To the top", "To the bottom"],
            i32::from(s.new_bottom),
        ),
        srow("linger", "Clear finished rows at once", 1, s.no_linger, ""),
        group(
            "remind",
            "Default reminder (a due with a time)",
            &["None", "At the due time", "10 min before", "1 hour before"],
            remind,
        ),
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
            "datestyle",
            "Dates (all Glasslet apps)",
            &["12/24", "2026-12-24"],
            i32::from(a.shared.date_style == "ymd"),
        ),
    ]
}

/// Google Drive sync: the Suite's shared block (SUITE-SYNC-DESIGN §8),
/// then the tasks part (TODO-SYNC-DESIGN §14) and the Google Tasks mirror.
fn google_rows(a: &App) -> Vec<SettingRow> {
    let sy = &a.sync;
    let (lang, now) = (crate::i18n::lang(), crate::app::now_ms());
    let ss = &a.settings_sync;
    let w = |en| glasslet_settings_sync::panel::word(lang, en);
    let sync_row = |r: glasslet_settings_sync::panel::Row| {
        srow(&r.id, &r.label, r.kind_code(), r.on, &r.value)
    };
    let mut rows: Vec<SettingRow> = Vec::new();
    rows.extend(ss.head(lang, now, sy.auth).into_iter().map(sync_row));
    if ss.panel.available() || ss.panel.signed_in() {
        rows.push(srow("sync-tasks", &w("Sync tasks"), 1, sy.parts.tasks, ""));
        rows.push(srow(
            "sync-tasks-status",
            &w("Tasks"),
            5,
            false,
            &crate::sync::summary(sy),
        ));
    }
    if sy.parts.google {
        // The Google Tasks mirror (§12, §13): what shows there and what stays here.
        rows.push(srow(
            "sync-gtasks",
            "Also show in Google Tasks",
            1,
            crate::sync::switch_shown(sy, "", sy.parts.gtasks) || sy.signing_in,
            "",
        ));
        rows.push(srow(
            "sync-gtasks-shown",
            "Shown in Google Tasks, Calendar, Gmail",
            5,
            false,
            t("titles, notes, dates, done, subtasks, order"),
        ));
        rows.push(srow(
            "sync-gtasks-stays",
            "Only here",
            5,
            false,
            t("tags, stars, repeat rules, reminders, due times"),
        ));
        if sy.parts.gtasks || !sy.gtasks_note.is_empty() {
            rows.push(srow(
                "sync-gtasks-status",
                "Google Tasks",
                5,
                false,
                &crate::sync::gtasks_summary(sy),
            ));
        }
    }
    // Other Google accounts' Tasks lists (docs/GOOGLE-ACCOUNTS-DESIGN.md §6).
    for o in crate::sync::others(sy) {
        let label = tf("Google Tasks of {}", &[&o.email]);
        let note = if !o.last_error.is_empty() {
            o.last_error.clone()
        } else if o.on {
            String::new()
        } else {
            o.off_note.clone()
        };
        rows.push(srow(
            &format!("gtasks-acct:{}", o.id),
            &label,
            1,
            crate::sync::switch_shown(sy, &o.id, o.on),
            &note,
        ));
    }
    rows.extend(ss.tail(lang).into_iter().map(sync_row));
    rows
}

pub fn setting(app: &Shared, id: &str) {
    // "Made with Slint" (Slint's license).
    if id == "made-with" {
        return crate::platform::open_url("https://slint.dev");
    }
    // The About page's links.
    if let Some(url) = glasslet_shell::about::link(id) {
        return crate::platform::open_url(url);
    }
    if glasslet_settings_sync::panel::is_account_row(id) {
        return crate::sync::press(app, id);
    }
    let (key, idx) = match id.split_once(':') {
        Some((k, i)) => (k, i.parse::<i32>().ok()),
        None => (id, None),
    };
    if pressed(app, key, id) || !change(&mut app.borrow_mut(), key, idx) {
        return;
    }
    crate::app::words(app);
    settings_rows(app);
    view::refresh(app);
}

/// The rows that do something other than change a setting. False: not one
/// of them.
fn pressed(app: &Shared, key: &str, id: &str) -> bool {
    match key {
        "sync-account" | "sync-settings" => {
            crate::sync::press(app, key);
        }
        "sync-tasks" => {
            crate::sync::toggle_tasks(app);
        }
        "sync-gtasks" => {
            crate::sync::toggle_gtasks(app);
        }
        "gtasks-acct" => {
            if let Some(acct) = id.split_once(':').map(|x| x.1) {
                crate::sync::toggle_gtasks_for(app, acct);
            }
        }
        "sync-now" => {
            crate::sync::start(app, true, false, false);
        }
        "sync-kept" => {
            crate::sync::open_kept(app);
        }
        "deflist" => {
            let items = {
                let a = app.borrow();
                a.store
                    .lists
                    .iter()
                    .map(|e| crate::MenuEntry {
                        id: e.list.id.clone().into(),
                        label: e.list.name.clone().into(),
                        ..Default::default()
                    })
                    .collect()
            };
            crate::menus::show_popup(app, "deflist", "", items, None);
        }
        _ => return false,
    }
    true
}

/// Changes the setting `key` (to `idx`, else to its next value) and saves.
/// False: no such setting.
fn change(a: &mut App, key: &str, idx: Option<i32>) -> bool {
    let next = |cur: i32, n: i32| idx.unwrap_or((cur + 1) % n);
    match key {
        "lang" => {
            let cur = match a.settings.lang.as_str() {
                "ko" => 1,
                "en" => 2,
                _ => 0,
            };
            a.settings.lang = ["", "ko", "en"][to_int::<usize>(next(cur, 3).clamp(0, 2))].into();
            let l = crate::i18n::set_lang(&a.settings.lang);
            let _ = slint::select_bundled_translation(l);
            ui_words(&a.ui.global::<UiTxt>());
        }
        "look" => crate::platform::look::set_mode(next(crate::platform::look::current().0, 3)),
        "motion" => {
            a.settings.motion = !a.settings.motion;
            a.ui.set_motion(a.settings.motion);
            glasslet_shell::shown::set_animations(a.settings.motion);
        }
        "linger" => a.settings.no_linger = !a.settings.no_linger,
        "newpos" => a.settings.new_bottom = next(i32::from(a.settings.new_bottom), 2) == 1,
        "remind" => {
            let cur = to_int::<i32>(
                REMINDS
                    .iter()
                    .position(|r| *r == a.settings.remind)
                    .unwrap_or(0),
            );
            a.settings.remind = REMINDS[to_int::<usize>(next(cur, 4).clamp(0, 3))].into();
        }
        "week" => {
            let cur = i32::from(a.shared.week_start == 0);
            a.shared.week_start = if next(cur, 2) == 1 { 0 } else { 6 };
            let _ = a.shared.save(&a.config_root);
        }
        "h24" => {
            let cur = i32::from(!a.shared.h24);
            a.shared.h24 = next(cur, 2) == 0;
            let _ = a.shared.save(&a.config_root);
        }
        "datestyle" => {
            let cur = i32::from(a.shared.date_style == "ymd");
            a.shared.date_style = if next(cur, 2) == 1 { "ymd" } else { "md" }.into();
            let _ = a.shared.save(&a.config_root);
        }
        _ => return false,
    }
    a.save_settings();
    true
}

/// The suite's About page (`glasslet_shell::about`).
pub fn about_rows(app: &Shared) {
    let rows: Vec<DocRow> = glasslet_shell::about::page(
        "Glasslet Todo",
        env!("CARGO_PKG_VERSION"),
        "A glass to-do list with lists, filters and Google Tasks.",
        "Rust · Slint",
        &[],
    )
    .iter()
    .map(|l| DocRow {
        kind: l.kind,
        text: if l.translate {
            t(&l.text).into()
        } else {
            l.text.as_str().into()
        },
        value: l.value.as_str().into(),
        icon: l.icon.as_str().into(),
        id: l.id.as_str().into(),
        open: false,
    })
    .collect();
    let a = app.borrow();
    a.ui.set_help_rows(model(rows));
    a.ui.set_help_intro(SharedString::new());
}

pub fn help_rows(app: &Shared) {
    let rows: Vec<DocRow> = KEYS
        .iter()
        .map(|(k, d)| DocRow {
            kind: 7,
            text: t(d).into(),
            value: (*k).into(),
            icon: SharedString::new(),
            id: SharedString::new(),
            open: false,
        })
        .collect();
    let a = app.borrow();
    a.ui.set_help_rows(model(rows));
    a.ui.set_help_intro(t("Every action has one key. Sticky keys work: press Alt or Ctrl, then the key. Repeats, focus timers and the small window come in the next release.").into());
}

pub fn trash_rows(app: &Shared) {
    let a = app.borrow();
    let now = now_ms();
    let left = |at: &str| {
        let ms = glasslet_todo_core::model::ms_of(Some(at)).unwrap_or(now);
        ((ms + TRASH_DAYS * DAY_MS - now) / DAY_MS).max(0)
    };
    let mut rows: Vec<TaskRow> = Vec::new();
    if !a.store.trash.is_empty() || !a.store.trash_lists.is_empty() {
        rows.push(TaskRow {
            kind: 1,
            id: "h:trash".into(),
            title: t("Kept for 30 days, then deleted").into(),
            ..TaskRow::default()
        });
    }
    for l in &a.store.trash_lists {
        rows.push(TaskRow {
            kind: 3,
            id: format!("list:{}", l.id).into(),
            title: tf("List {}", &[&l.name]).into(),
            sub: tf("{} days left", &[&left(&l.deleted_at).to_string()]).into(),
            spoken: tf("List {}", &[&l.name]).into(),
            ..TaskRow::default()
        });
    }
    for it in &a.store.trash {
        let list = a.store.list(&it.list);
        rows.push(TaskRow {
            kind: 3,
            id: it.task.id.clone().into(),
            title: it.task.title.clone().into(),
            sub: tf("{} days left", &[&left(&it.deleted_at).to_string()]).into(),
            list: list.map(|l| l.name.clone()).unwrap_or_default().into(),
            accent: list.map(|l| view::accent(&a, &l.tint)).unwrap_or_default(),
            spoken: it.task.title.clone().into(),
            ..TaskRow::default()
        });
    }
    a.ui.set_trash_rows(model(rows));
}

fn ask(app: &Shared, id: &str, title: &str, text: &str) {
    let mut a = app.borrow_mut();
    a.confirm = id.into();
    a.ui.set_confirm_title(title.into());
    a.ui.set_confirm_text(text.into());
    a.ui.set_confirm_danger(true);
    a.ui.set_confirm_yes(false);
    a.ui.set_confirm_id(id.into());
}

pub fn trash_act(app: &Shared, act: &str, id: &str) {
    match act {
        "restore" => {
            let r = {
                let mut a = app.borrow_mut();
                match id.strip_prefix("list:") {
                    Some(l) => a.store.list_restore(l, now_ms()),
                    None => a.store.restore(id, now_ms()),
                }
            };
            match r {
                Ok(()) => {
                    let mut a = app.borrow_mut();
                    let s = crate::ops::Step {
                        undo: vec![match id.strip_prefix("list:") {
                            Some(l) => crate::ops::Op::ListRemove(l.into()),
                            None => crate::ops::Op::Delete(id.into()),
                        }],
                        redo: vec![match id.strip_prefix("list:") {
                            Some(l) => crate::ops::Op::ListRestore(l.into()),
                            None => crate::ops::Op::Restore(id.into()),
                        }],
                    };
                    a.push_step(s);
                    a.toast(t("Restored"), 0, "");
                }
                Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
            }
        }
        "purge" => {
            if id.starts_with("list:") {
                app.borrow_mut()
                    .toast(t("A list leaves with Empty the trash"), 0, "");
                return;
            }
            let title = app
                .borrow()
                .store
                .trash
                .iter()
                .find(|x| x.task.id == id)
                .map(|x| x.task.title.clone())
                .unwrap_or_default();
            ask(
                app,
                &format!("purge:{id}"),
                t("Delete for good?"),
                &tf("“{}” cannot be brought back.", &[&title]),
            );
            return;
        }
        "empty" => {
            let n = { app.borrow().store.trash.len() + app.borrow().store.trash_lists.len() };
            ask(
                app,
                "empty",
                t("Empty the trash?"),
                &tf(
                    "{} items are deleted for good. This cannot be undone.",
                    &[&n.to_string()],
                ),
            );
            return;
        }
        _ => {}
    }
    trash_rows(app);
    view::refresh(app);
}

/// A confirm answered yes (trash).
pub fn confirmed(app: &Shared, c: &str) {
    let r = if let Some(id) = c.strip_prefix("purge:") {
        app.borrow_mut().store.purge(id, now_ms())
    } else if c == "empty" {
        app.borrow_mut().store.empty_trash(now_ms()).map(|_| ())
    } else {
        return;
    };
    if let Err(e) = r {
        app.borrow_mut().toast(&werr(&e), 1, "");
    }
    trash_rows(app);
    view::refresh(app);
}
