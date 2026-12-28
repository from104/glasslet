//! The window's buttons, keys, menus (≡ and right-click), settings, trash,
//! help, the tray, and start at login.

use crate::*;
use glasslet_clock_core::settings::FACES;
use glasslet_clock_core::{fmt, i18n::tf};
use glasslet_num::{to_index, to_int};
use slint::Model;

fn entry(id: &str, label: &str, key: &str) -> MenuEntry {
    MenuEntry {
        id: id.into(),
        label: t(label).into(),
        key: key.into(),
        ..Default::default()
    }
}

fn danger(id: &str, label: &str, key: &str) -> MenuEntry {
    MenuEntry {
        danger: true,
        ..entry(id, label, key)
    }
}

fn sep() -> MenuEntry {
    MenuEntry {
        separator: true,
        ..Default::default()
    }
}

pub fn popup(app: &Shared, kind: &str, id: &str, items: Vec<MenuEntry>, x: f32, y: f32) {
    let mut a = app.borrow_mut();
    a.popup = (kind.into(), id.into());
    a.ui.set_menu_open(false);
    a.ui.set_glass_open(false);
    a.ui.set_popup_items(ModelRc::new(VecModel::from(items)));
    a.ui.set_popup_x(x);
    a.ui.set_popup_y(y);
    a.ui.set_popup_open(true);
}

/// For `n` picked alarms.
fn alarm_menu(n: usize) -> Vec<MenuEntry> {
    let mut v = Vec::new();
    if n == 1 {
        v.push(entry("edit", "Edit", "Enter"));
    }
    v.push(entry("on", "Turn on", ""));
    v.push(entry("off", "Turn off", ""));
    if n == 1 {
        v.push(entry("skip", "Skip the next one", ""));
        v.push(entry("dup", "Duplicate", ""));
    }
    v.push(sep());
    v.push(danger(
        "delete",
        if n > 1 { "Delete these" } else { "Delete" },
        "Delete",
    ));
    v
}

fn timer_menu(a: &App, id: &str) -> Option<Vec<MenuEntry>> {
    let tm = a.state.timers.iter().find(|x| x.id == id)?;
    let mut v = vec![
        entry(
            "toggle",
            if tm.running() { "Pause" } else { "Start" },
            "Space",
        ),
        entry("reset", "Reset", "R"),
        entry("add1", "One more minute", ""),
        entry("add5", "Five more minutes", ""),
        entry("edit", "Edit", "E"),
        entry("rename", "Rename", ""),
        entry(
            "repeat",
            if tm.repeat {
                "Do not start again"
            } else {
                "Start again when it ends"
            },
            "",
        ),
    ];
    if !a.presets.contains(&tm.dur) {
        v.push(entry("preset", "Keep as a preset", ""));
    }
    v.push(sep());
    v.push(danger("delete", "Delete", "Delete"));
    Some(v)
}

fn sw_menu(a: &App, id: &str) -> Option<Vec<MenuEntry>> {
    let w = a.state.stopwatches.iter().find(|x| x.id == id)?;
    let mut v = vec![
        entry(
            "toggle",
            if w.running() { "Stop" } else { "Start" },
            "Space",
        ),
        entry("lap", "Lap", "L"),
        entry("reset", "Reset", "R"),
        entry("rename", "Rename", ""),
    ];
    if !w.laps.is_empty() {
        v.push(sep());
        v.push(entry("copy", "Copy laps", "Ctrl+C"));
        v.push(entry("csv", "Copy laps as CSV", ""));
        v.push(entry("memo", "Send laps to a new memo", ""));
    }
    v.push(sep());
    v.push(danger("delete", "Delete", "Delete"));
    Some(v)
}

fn face_menu(s: &Settings) -> Vec<MenuEntry> {
    vec![
        entry("city", "Add a world clock", ""),
        sep(),
        entry(
            "face",
            if s.face == "flip" {
                "Face with hands"
            } else {
                "Flip clock face"
            },
            "F",
        ),
        entry("numbers", "Numbers on the face", ""),
        entry(
            "sweep",
            if s.dial.sweep {
                "Ticking seconds hand"
            } else {
                "Sweeping seconds hand"
            },
            "",
        ),
        entry(
            "digital",
            if s.dial.digital {
                "Hide the digital time"
            } else {
                "Show the digital time"
            },
            "",
        ),
        entry(
            "lunar",
            if s.show_lunar {
                "Hide the lunar date"
            } else {
                "Show the lunar date"
            },
            "",
        ),
        sep(),
        entry("settings", "Settings", "Ctrl+,"),
    ]
}

/// What the first screen's + makes.
fn add_menu() -> Vec<MenuEntry> {
    vec![
        entry("add", "New alarm", ""),
        entry("timer", "New timer", ""),
        entry("sw", "New stopwatch", ""),
        entry("city", "Add a world clock", ""),
    ]
}

/// A tile of the first screen: what its page's + makes.
fn home_menu(id: &str) -> Vec<MenuEntry> {
    add_menu()
        .into_iter()
        .zip(["1", "2", "3", "4"])
        .filter_map(|(e, tab)| (tab == id).then_some(e))
        .collect()
}

/// The empty part of a list.
fn list_menu(tab: i32) -> Vec<MenuEntry> {
    match tab {
        1 => vec![
            entry("new", "New alarm", "N"),
            entry("select-all", "Select all", "Ctrl+A"),
            entry("sort", "Sort by time / next", ""),
        ],
        2 => vec![entry("new", "New timer", "N")],
        3 => vec![entry("new", "New stopwatch", "N")],
        0 => add_menu(),
        _ => vec![entry("new", "Add a world clock", "N")],
    }
}

/// The right button: the same actions as the buttons and keys.
fn item_menu(app: &Shared, kind: &str, id: &str, x: f32, y: f32) {
    let items = match kind {
        "alarm" => {
            // A row outside the selection: it becomes the selection.
            {
                let mut a = app.borrow_mut();
                if !a.selected.contains(id) {
                    a.selected.clear();
                    a.selected.insert(id.into());
                }
            }
            view::refresh_alarms(app);
            let n = app.borrow().selected.len();
            alarm_menu(n)
        }
        "other" => vec![entry("open", "Open in its app", "Enter")],
        "timer" => {
            let Some(v) = timer_menu(&app.borrow(), id) else {
                return;
            };
            v
        }
        "sw" => {
            let Some(v) = sw_menu(&app.borrow(), id) else {
                return;
            };
            v
        }
        "world" => vec![
            entry("left", "Move left", ""),
            entry("right", "Move right", ""),
            sep(),
            danger("remove", "Remove", ""),
        ],
        "preset" => vec![
            entry("start", "Start", ""),
            danger("remove", "Remove the preset", ""),
        ],
        "trash" => vec![
            entry("restore", "Restore", ""),
            danger("purge", "Delete for good", ""),
        ],
        "face" => face_menu(&app.borrow().settings),
        "home" => home_menu(id),
        _ => list_menu(app.borrow().ui.get_pane_tab()),
    };
    popup(app, kind, id, items, x, y);
}

fn popup_chose(app: &Shared, what: &str) {
    let (kind, id) = app.borrow().popup.clone();
    match kind.as_str() {
        "alarm" => {
            let ids = view::picked(app);
            match what {
                "edit" => sheet::open_alarm(app, Some(&id)),
                "on" => view::set_alarms_on(app, &ids, Some(true)),
                "off" => view::set_alarms_on(app, &ids, Some(false)),
                "delete" => view::delete_alarms(app, &ids),
                "skip" => skip_next(app, &id),
                "dup" => {
                    {
                        let mut a = app.borrow_mut();
                        let Some(mut al) = a.alarms.get(&id).cloned() else {
                            return;
                        };
                        al.id = glasslet_clock_core::alarm::new_id(
                            glasslet_shell::time::now_ms(),
                            &|s| a.alarms.get(s).is_some(),
                        );
                        al.created = glasslet_shell::time::now_ms();
                        a.alarms.list.push(al);
                        a.save_alarms();
                    }
                    view::refresh_alarms(app);
                }
                _ => {}
            }
        }
        "other" => open_other(app, &id),
        "sheet" => sheet::chose(app, what),
        "timer" => view::timer_act(app, &id, what),
        "sw" => view::sw_act(app, &id, what),
        "world" => view::world_act(app, &id, what),
        "preset" => {
            let i: usize = id.parse().unwrap_or(usize::MAX);
            if what == "start" {
                preset(app, i);
            } else {
                let mut a = app.borrow_mut();
                if i < a.presets.len() {
                    a.presets.remove(i);
                    store::save_presets(&a.paths, &a.presets);
                }
                drop(a);
                view::refresh_timers(app);
            }
        }
        "trash" => trash_act(app, what, &id),
        "home" => menu_pick(app, what),
        "face" => match what {
            "city" => sheet::open_city(app),
            "settings" => show_page(app, "settings"),
            other => setting(app, other),
        },
        _ => match what {
            "new" => header(app, "add"),
            "select-all" => {
                key(app, "select-all");
            }
            "sort" => setting(app, "sort"),
            _ => {}
        },
    }
}

fn skip_next(app: &Shared, id: &str) {
    {
        let mut a = app.borrow_mut();
        let now = glasslet_shell::time::now_ms();
        let hol = a.holidays.clone();
        let Some(al) = a.alarms.get_mut(id) else {
            return;
        };
        if al.skip_next.is_some() {
            al.skip_next = None;
        } else {
            al.skip_next = al.next_after(now, &hol).map(|(_, d)| d);
        }
        a.save_alarms();
    }
    view::refresh_alarms(app);
}

fn open_other(app: &Shared, row_id: &str) {
    let a = app.borrow();
    let Some(i) = row_id
        .strip_prefix("other:")
        .and_then(|n| n.parse::<usize>().ok())
    else {
        return;
    };
    let Some(o) = a.others.get(i) else { return };
    match o.item.open.clone().filter(reminders::valid_open) {
        Some(op) if !reminders::open(&op) => {
            drop(a);
            app.borrow_mut().toast(t("Could not open it"), 1, "");
        }
        _ => {}
    }
}

fn preset(app: &Shared, i: usize) {
    let ms = app.borrow().presets.get(i).copied();
    if let Some(ms) = ms {
        view::start_timer(app, ms, "", false, None);
    }
}

pub fn header(app: &Shared, what: &str) {
    match what {
        "add" => {
            let tab = app.borrow().ui.get_pane_tab();
            match tab {
                1 => sheet::open_alarm(app, None),
                2 => sheet::open_timer(app, None),
                3 => view::new_stopwatch(app, "", false),
                4 => sheet::open_city(app),
                _ => {
                    // Under the button, at the right of the title row.
                    let w = {
                        let a = app.borrow();
                        let w = a.ui.window();
                        w.size().to_logical(w.scale_factor()).width
                    };
                    popup(app, "home", "", add_menu(), w - 40.0, 44.0);
                }
            }
        }
        "pin" => {
            let mut a = app.borrow_mut();
            a.settings.pc.on_top = !a.settings.pc.on_top;
            let on = a.settings.pc.on_top;
            a.ui.set_on_top(on);
            apply_on_top(a.ui.window(), on);
            a.save_settings();
        }
        "minimize" => {
            app.borrow().ui.window().set_minimized(true);
        }
        "close" => close(app),
        #[cfg(target_os = "android")]
        "unblock" => glasslet_mobile_shell::java::alarm_unblock(),
        _ => {}
    }
}

fn menu_pick(app: &Shared, id: &str) {
    match id {
        "add" => {
            view::set_tab(app, 1);
            sheet::open_alarm(app, None);
        }
        "timer" => {
            view::set_tab(app, 2);
            sheet::open_timer(app, None);
        }
        "sw" => {
            view::set_tab(app, 3);
            view::new_stopwatch(app, "", false);
        }
        "city" => {
            view::set_tab(app, 4);
            sheet::open_city(app);
        }
        "trash" | "settings" | "help" | "about" => show_page(app, id),
        "tips" => tips_act(app, "tips"),
        "quit" => ask_quit(app),
        _ => {}
    }
}

/// Quit, asking once when alarms are on or timers run (they would not ring).
pub fn ask_quit(app: &Shared) {
    if !app.borrow().busy() {
        return quit(app);
    }
    let mut a = app.borrow_mut();
    a.confirm = "quit".into();
    a.ui.set_confirm_title(t("Quit Glasslet Clock?").into());
    a.ui.set_confirm_text(t("Alarms and timers will not ring until Clock runs again.").into());
    a.ui.set_confirm_yes(false);
    a.ui.set_confirm_id("quit".into());
}

fn confirm(app: &Shared, yes: bool) {
    let what = std::mem::take(&mut app.borrow_mut().confirm);
    app.borrow().ui.set_confirm_id("".into());
    app.borrow().ui.set_confirm_danger(true);
    if !yes && what == "update" {
        crate::update::decline(app);
    }
    if !yes {
        app.borrow().ui.invoke_focus_keys();
        return;
    }
    match what.as_str() {
        "quit" => quit(app),
        "update" => crate::update::accept(app),
        "empty" => {
            {
                let a = app.borrow();
                let ids: Vec<String> = store::load_trash(&a.paths)
                    .into_iter()
                    .map(|(al, _)| al.id)
                    .collect();
                let _ = store::untrash(&a.paths, &ids, glasslet_shell::time::now_ms());
            }
            refresh_trash(app);
        }
        _ => {}
    }
}

const TIPS: [(&str, &str); 4] = [
    ("ko", include_str!("../docs/tips-ko.md")),
    ("en", include_str!("../docs/tips-en.md")),
    ("ko-phone", include_str!("../docs/tips-phone-ko.md")),
    ("en-phone", include_str!("../docs/tips-phone-en.md")),
];

/// `two`: the clock beside the alarms, a phone's words change.
fn tips_list(two: bool) -> Vec<(String, String)> {
    use glasslet_shell::tips;
    let lang = glasslet_clock_core::i18n::lang();
    tips::parse(&tips::for_width(tips::pick_here(&TIPS, lang), two))
}

/// A press in the tips dialog or the menu's "Short tips".
pub fn tips_act(app: &Shared, id: &str) {
    let mut a = app.borrow_mut();
    let n = tips_list(a.ui.get_two()).len();
    let mut show = a.settings.show_tips;
    let (_, save) = a.tips.press(id, &mut show, n);
    if save {
        a.settings.show_tips = show;
        a.save_settings();
    }
    drop(a);
    show_tips(app);
}

/// The short tips on the first start (or when asked for at start).
pub fn tips_start(app: &Shared) {
    let mut a = app.borrow_mut();
    let mut show = a.settings.show_tips;
    if a.tips.start(&mut show) {
        a.settings.show_tips = show;
        a.save_settings();
    }
    drop(a);
    show_tips(app);
}

/// The panes changed: open tips name buttons, which are elsewhere now.
pub fn tips_again(app: &Shared) {
    if app.borrow().tips.open {
        show_tips(app);
    }
}

fn show_tips(app: &Shared) {
    let a = app.borrow();
    let (title, body, page) = a.tips.view(&tips_list(a.ui.get_two()));
    let ui = &a.ui;
    ui.set_tip_title(title.into());
    ui.set_tip_body(
        slint::StyledText::from_markdown(&body)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&body)),
    );
    ui.set_tip_page(page.into());
    ui.set_tips_on_start(a.settings.show_tips == Some(true));
    ui.set_tips_open(a.tips.open);
    if a.tips.open {
        ui.invoke_focus_keys();
    }
}

/// The suite's About page (`glasslet_shell::about`).
fn about_rows() -> ModelRc<DocRow> {
    let rows: Vec<DocRow> = glasslet_shell::about::page(
        "Glasslet Clock",
        env!("CARGO_PKG_VERSION"),
        "A glass clock: world clocks, alarms, timers and a stopwatch.",
        "Rust · Slint",
        &[],
    )
    .iter()
    .map(|l| DocRow {
        kind: l.kind,
        text: if l.translate {
            glasslet_clock_core::i18n::t(&l.text).into()
        } else {
            l.text.as_str().into()
        },
        value: l.value.as_str().into(),
        icon: l.icon.as_str().into(),
        id: l.id.as_str().into(),
        open: false,
    })
    .collect();
    ModelRc::new(VecModel::from(rows))
}

pub fn show_page(app: &Shared, page: &str) {
    match page {
        "settings" => refresh_settings(app),
        "trash" => refresh_trash(app),
        "help" => {
            let ui = app.borrow().ui.clone_strong();
            ui.set_help_text(help_text().into());
        }
        "about" => app.borrow().ui.set_about_rows(about_rows()),
        _ => {}
    }
    let a = app.borrow();
    a.ui.set_sheet("".into());
    a.ui.set_page(page.into());
    a.ui.invoke_focus_keys();
}

// ---------------------------------------------------------------- keys

/// The arrows, Home and End on the alarms: tiles side by side in `cols`
/// columns, the first `alarms` of `rows`; then a heading and a line for each
/// reminder of another app. The new place, from `cur` (-1: none yet).
fn alarm_place(k: &str, cur: i32, cols: i32, alarms: i32, rows: i32) -> i32 {
    let first_line = alarms + 1;
    if cur < 0 {
        return match k {
            "last" => rows - 1,
            _ if alarms > 0 => 0,
            _ => first_line,
        };
    }
    // On a line, or left on the heading when the last alarm went.
    if cur >= alarms {
        return match k {
            "down" | "right" => (cur + 1).min(rows - 1),
            "first" if alarms > 0 => 0,
            "first" => first_line,
            "last" => rows - 1,
            _ if cur > first_line => cur - 1,
            _ if alarms > 0 => alarms - 1,
            _ => cur,
        };
    }
    match k {
        "first" => 0,
        "last" => (rows - 1).max(alarms - 1),
        "left" => (cur - 1).max(0),
        "right" => (cur + 1).min(alarms - 1),
        "up" => {
            if cur >= cols {
                cur - cols
            } else {
                cur
            }
        }
        // Down: the row under it, a shorter last row's end, then the lines.
        _ if cur + cols < alarms => cur + cols,
        _ if cur / cols < (alarms - 1) / cols => alarms - 1,
        _ if rows > first_line => first_line,
        _ => cur,
    }
}

fn alarm_step(app: &Shared, k: &str) -> bool {
    let a = app.borrow();
    let rows = to_int::<i32>(a.row_ids.len());
    if rows == 0 {
        return false;
    }
    let (cur, cols) = (a.ui.get_current(), a.ui.get_alarm_cols().max(1));
    a.ui.set_current(alarm_place(k, cur, cols, a.ui.get_alarm_count(), rows));
    true
}

/// ↑ and ↓ among the timers (tab 2) or the stopwatches (tab 3).
fn card_step(app: &Shared, tab: i32, k: &str) {
    let mut a = app.borrow_mut();
    let ids: Vec<String> = if tab == 2 {
        a.ui.get_timers().iter().map(|c| c.id.to_string()).collect()
    } else {
        a.state.stopwatches.iter().map(|w| w.id.clone()).collect()
    };
    let cur = if tab == 2 {
        a.timer_sel.clone()
    } else {
        a.sw_sel.clone()
    };
    let i = to_int::<i32>(
        cur.and_then(|c| ids.iter().position(|x| *x == c))
            .unwrap_or(0),
    );
    let j = (i + if k == "down" { 1 } else { -1 }).clamp(0, to_int::<i32>(ids.len()) - 1);
    if let Some(id) = ids.get(to_int::<usize>(j.max(0))).cloned() {
        if tab == 2 {
            a.timer_sel = Some(id);
        } else {
            a.sw_sel = Some(id);
        }
    }
    drop(a);
    view::refresh_timers(app);
    view::refresh_sws(app);
}

/// The current row's id in the alarm list ("" none, or a heading).
fn current_row(a: &App) -> String {
    a.row_ids
        .get(to_int::<usize>(a.ui.get_current().max(0)))
        .cloned()
        .unwrap_or_default()
}

/// The Menu key (or Shift+F10): what a right press on the current
/// row, or on the tab, offers; for a keyboard, a pointer or a switch.
fn menu_key(app: &Shared, tab: i32) {
    let (kind, id, x, y) = {
        let a = app.borrow();
        let w = a.ui.window();
        let size = w.size().to_logical(w.scale_factor());
        let id = if tab == 1 {
            current_row(&a)
        } else {
            String::new()
        };
        let kind = match tab {
            0 => "face",
            1 if id.starts_with("other:") => "other",
            1 if !id.is_empty() => "alarm",
            _ => "list",
        };
        // The menu opens left of its point (PopupMenu): centred.
        (kind, id, size.width / 2.0 + 110.0, size.height / 3.0)
    };
    item_menu(app, kind, &id, x, y);
}

/// The keys of the alarms tab. True when handled.
fn alarm_key(app: &Shared, k: &str) -> bool {
    match k {
        "select-all" => {
            {
                let mut a = app.borrow_mut();
                let ids: Vec<String> = a.alarms.list.iter().map(|x| x.id.clone()).collect();
                a.selected = ids.into_iter().collect();
            }
            view::refresh_alarms(app);
        }
        "left" | "right" | "down" | "up" | "first" | "last" => return alarm_step(app, k),
        "open" | "e" => {
            let id = current_row(&app.borrow());
            if id.starts_with("other:") {
                open_other(app, &id);
            } else if !id.is_empty() {
                sheet::open_alarm(app, Some(&id));
            }
        }
        "space" => {
            let ids = view::picked(app);
            view::set_alarms_on(app, &ids, None);
        }
        "delete" => {
            let ids = view::picked(app);
            view::delete_alarms(app, &ids);
        }
        _ => return false,
    }
    true
}

/// The keys of the timers tab.
fn timer_key(app: &Shared, k: &str) -> bool {
    let act = match k {
        "down" | "up" => {
            card_step(app, 2, k);
            return true;
        }
        "space" | "open" => "toggle",
        "r" => "reset",
        "e" => "edit",
        "delete" => "delete",
        _ => return false,
    };
    let Some(id) = app.borrow().timer_sel.clone() else {
        return false;
    };
    view::timer_act(app, &id, act);
    true
}

/// The keys of the stopwatch tab.
fn sw_key(app: &Shared, k: &str) -> bool {
    let act = match k {
        "down" | "up" => {
            card_step(app, 3, k);
            return true;
        }
        "space" | "open" => "toggle",
        "l" => "lap",
        "r" => "reset",
        "delete" => "delete",
        "copy" => "copy",
        _ => return false,
    };
    let id = app.borrow().sw_sel.clone();
    let Some(id) = id else {
        if k == "space" {
            view::new_stopwatch(app, "", true);
            return true;
        }
        return false;
    };
    view::sw_act(app, &id, act);
    true
}

/// One-key shortcuts (CLOCK-DESIGN §3.6). True when handled.
pub fn key(app: &Shared, k: &str) -> bool {
    if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
        eprintln!("key: {k:?}");
    }
    // The page the keys act on; in two panes the first screen is always in
    // sight, so the arrows go round the other four.
    let (tab, two, folded) = {
        let a = app.borrow();
        (a.ui.get_pane_tab(), a.ui.get_two(), a.ui.get_folded())
    };
    // With alarms on show, ← and → go from tile to tile.
    let away = tab != 1 || app.borrow().row_ids.is_empty();
    match k {
        "look" => {
            let m = crate::platform::look::next(crate::platform::look::current().0);
            crate::platform::look::set_mode(m);
            app.borrow_mut().toast(t(LOOK_WORDS[to_index(m)]), 0, "");
            if app.borrow().ui.get_page() == "settings" {
                refresh_settings(app);
            }
        }
        "help" => show_page(app, "help"),
        "settings" => show_page(app, "settings"),
        // F5: the settings sync now (a no-op while it is off).
        "sync" => app.borrow_mut().settings_sync.soon(),
        "undo" => return view::undo(app),
        "1" | "2" | "3" | "4" | "5" => view::set_tab(app, k.parse::<i32>().unwrap_or(1) - 1),
        "left" if away && two => view::set_tab(app, (tab + 2) % 4 + 1),
        "right" if away && two => view::set_tab(app, tab % 4 + 1),
        "left" if away => view::set_tab(app, (tab + 4) % 5),
        "right" if away => view::set_tab(app, (tab + 1) % 5),
        "add" | "n" => header(app, "add"),
        "f" if tab == 0 || two || folded => {
            setting(app, "face");
            let f = app.borrow().settings.face.clone();
            app.borrow_mut().toast(t(face_word(&f)), 0, "");
        }
        "search" | "/" => {
            if tab != 1 {
                view::set_tab(app, 1);
            }
            app.borrow().ui.set_alarm_search(true);
            app.borrow().ui.invoke_focus_search();
        }
        "unselect" => {
            let had = !app.borrow().selected.is_empty();
            app.borrow_mut().selected.clear();
            view::refresh_alarms(app);
            return had;
        }
        "menu" => menu_key(app, tab),
        _ => {
            return match tab {
                1 => alarm_key(app, k),
                2 => timer_key(app, k),
                3 => sw_key(app, k),
                _ => false,
            };
        }
    }
    true
}

// ---------------------------------------------------------------- settings

pub const LOOK_WORDS: [&str; 3] = [
    if crate::platform::MOBILE {
        "Follow the system"
    } else {
        "Follow the desktop"
    },
    "Light",
    "Dark",
];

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

/// The name of a face, as the settings row and the toast say it.
fn face_word(face: &str) -> &'static str {
    if face == "flip" {
        "Digital (flip clock)"
    } else {
        "Hands"
    }
}

/// The face's rows.
fn face_rows(s: &Settings) -> Vec<SettingRow> {
    let face = t(face_word(&s.face));
    let numbers = [t("None"), t("12 · 3 · 6 · 9"), t("All twelve")][usize::from(s.numbers.min(2))];
    vec![
        row("", "", 0, false, ""),
        row("face", "Face", 2, false, face),
        row("numbers", "Numbers on the face", 2, false, numbers),
        row("sweep", "Seconds hand sweeps", 1, s.dial.sweep, ""),
        row(
            "digital",
            "Digital time under the face",
            1,
            s.dial.digital,
            "",
        ),
        row("date", "Date on the face", 1, s.dial.show_date, ""),
        row("lunar", "Lunar date on the face", 1, s.show_lunar, ""),
        row("", "", 0, false, ""),
    ]
}

/// The rows about sounds, snoozing and what rings here.
fn ring_rows(s: &Settings) -> Vec<SettingRow> {
    let sound = match s.sound.as_str() {
        "chime" => t("Chime"),
        "beep" => t("Beep"),
        _ => t("Glass"),
    };
    vec![
        row("sound", "Alarm sound", 2, false, sound),
        row("try", "Try the sound", 6, false, ""),
        row("volume", "Volume", 7, false, &format!("{}%", s.volume)),
        row("snooze", "Snooze minutes", 7, false, &s.snooze.to_string()),
        row(
            "late",
            "Ring late alarms up to (min)",
            7,
            false,
            &s.late_min.to_string(),
        ),
        row(
            "ring_here",
            if crate::platform::MOBILE {
                "This phone rings alarms"
            } else {
                "This PC rings alarms"
            },
            1,
            s.pc.ring_here,
            "",
        ),
        row(
            "sort",
            "Alarms in order of",
            2,
            false,
            if s.sort == "time" {
                t("Time of day")
            } else {
                t("Next to ring")
            },
        ),
        row("", "", 0, false, ""),
    ]
}

pub fn refresh_settings(app: &Shared) {
    let a = app.borrow();
    let s = &a.settings;
    let lang_name = match s.lang.as_str() {
        "ko" => "한국어",
        "en" => "English",
        _ => t("System"),
    };
    let mut rows = vec![
        row("lang", "Language", 2, false, lang_name),
        row(
            "look",
            "Light or dark",
            2,
            false,
            t(LOOK_WORDS[to_int::<usize>(crate::platform::look::current().0.clamp(0, 2))]),
        ),
        row("h24", "24-hour time", 1, s.h24, ""),
    ];
    rows.extend(face_rows(s));
    rows.extend(ring_rows(s));
    rows.extend([
        row("autostart", "Start at login", 1, s.app.autostart, ""),
        row("motion", "Animations", 1, s.motion, ""),
        row(
            "update",
            "Look for updates every day",
            1,
            s.app.update_check,
            "",
        ),
        row("update-now", "Look for updates now", 6, false, ""),
        row("", "", 0, false, ""),
        row(
            "holidays-info",
            "Holidays",
            5,
            false,
            t("Korea, built in + holidays.json"),
        ),
        row("open-data", "Open the data folder", 6, false, ""),
    ]);
    // Google Drive sync: the Suite's shared block (SUITE-SYNC-DESIGN §8).
    let (lang, now) = (
        glasslet_clock_core::i18n::lang(),
        glasslet_shell::time::now_ms(),
    );
    let ss = &a.settings_sync;
    for r in ss.head(lang, now, false).into_iter().chain(ss.tail(lang)) {
        rows.push(row(&r.id, &r.label, r.kind_code(), r.on, &r.value));
    }
    if cfg!(target_os = "macos") {
        rows.retain(|r| r.id != "autostart");
    }
    // A phone: no login start, the store updates it, no folder to open.
    if crate::platform::MOBILE {
        rows.retain(|r| {
            !matches!(
                r.id.as_str(),
                "autostart" | "update" | "update-now" | "open-data"
            )
        });
    }
    // Slint's royalty-free license: "Made with Slint" where the app tells about itself.
    rows.push(SettingRow {
        id: "made-with".into(),
        kind: 10,
        value: concat!("Glasslet Clock ", env!("CARGO_PKG_VERSION")).into(),
        ..Default::default()
    });
    a.ui.set_settings(ModelRc::new(VecModel::from(rows)));
}

/// A row of the Suite's shared sync block.
fn press_sync(app: &Shared, id: &str) {
    let cx = glasslet_settings_sync::panel::Ctx {
        open: crate::platform::open_url,
        after: glasslet_settings_sync::panel::settings_on,
        auth_lost: false,
        extra: &[],
    };
    app.borrow_mut()
        .settings_sync
        .press(id, glasslet_shell::time::now_ms(), &cx);
}

/// One press on a settings row; false when nothing is to be saved.
fn change(a: &mut App, key: &str, by: i64) -> bool {
    let scratch = a.place.scratch;
    let s = &mut a.settings;
    match key {
        "lang" => {
            let i = ["", "ko", "en"]
                .iter()
                .position(|l| *l == s.lang)
                .unwrap_or(0);
            s.lang = ["", "ko", "en"][(i + 1) % 3].into();
            let code = s.lang.clone();
            a.lang = set_language(&code);
        }
        "look" => crate::platform::look::set_mode(crate::platform::look::next(
            crate::platform::look::current().0,
        )),
        "h24" => s.h24 = !s.h24,
        "face" => {
            let i = FACES.iter().position(|f| *f == s.face).unwrap_or(0);
            s.face = FACES[(i + 1) % FACES.len()].into();
        }
        "numbers" => s.numbers = (s.numbers + 1) % 3,
        "sweep" => s.dial.sweep = !s.dial.sweep,
        "digital" => s.dial.digital = !s.dial.digital,
        "date" => s.dial.show_date = !s.dial.show_date,
        "lunar" => s.show_lunar = !s.show_lunar,
        "sound" => {
            let i = glasslet_clock_core::alarm::SOUNDS
                .iter()
                .position(|x| *x == s.sound)
                .unwrap_or(0);
            s.sound = glasslet_clock_core::alarm::SOUNDS[(i + 1) % 3].into();
        }
        "try" => {
            let (dir, name, vol) = (
                a.paths.state.clone(),
                a.settings.sound.clone(),
                a.settings.volume,
            );
            a.player.preview(&dir, &name, vol);
            if a.player.silent {
                a.toast(t("Sounds are off in this test run"), 0, "");
            }
            return false;
        }
        "volume" => s.volume = to_int::<u8>((i64::from(s.volume) + by * 10).clamp(10, 100)),
        "snooze" => s.snooze = to_int::<u32>((i64::from(s.snooze) + by).clamp(1, 60)),
        "late" => s.late_min = to_int::<u32>((i64::from(s.late_min) + by * 5).clamp(0, 240)),
        "ring_here" => s.pc.ring_here = !s.pc.ring_here,
        "update" => s.app.update_check = !s.app.update_check,
        "sort" => {
            s.sort = if s.sort == "time" {
                "next".into()
            } else {
                "time".into()
            }
        }
        "autostart" => {
            s.app.autostart = !s.app.autostart;
            let on = s.app.autostart;
            if !scratch {
                autostart(on);
            }
        }
        "motion" => {
            s.motion = !s.motion;
            let m = s.motion;
            a.ui.set_motion(m);
            glasslet_shell::shown::set_animations(m);
        }
        "open-data" => {
            let dir = a.paths.reminders.clone();
            let _ = std::fs::create_dir_all(&dir);
            if !scratch {
                crate::platform::open_url(&dir.display().to_string());
            }
            return false;
        }
        _ => return false,
    }
    true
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
        press_sync(app, id);
        return refresh_settings(app);
    }
    let (key, arg) = id.split_once(':').map_or((id, ""), |(k, v)| (k, v));
    let by: i64 = arg.trim_start_matches('+').parse().unwrap_or(1);
    if key == "update-now" {
        return crate::update::check(app, true);
    }
    if key.starts_with("sync-") {
        if key == "sync-now" {
            app.borrow_mut().settings_sync.soon();
        } else {
            press_sync(app, key);
        }
        return refresh_settings(app);
    }
    {
        let mut a = app.borrow_mut();
        if !change(&mut a, key, by) {
            return;
        }
        a.save_settings();
        let (h24, numbers) = (a.settings.h24, a.settings.numbers);
        a.ui.set_h24(h24);
        a.ui.set_numbers(i32::from(numbers));
    }
    if key == "lang" {
        view::words(app);
        if app.borrow().ui.get_page() == "help" {
            app.borrow().ui.set_help_text(help_text().into());
        }
    }
    if app.borrow().ui.get_page() == "settings" {
        refresh_settings(app);
    }
    view::refresh_all(app);
}

// ---------------------------------------------------------------- trash

pub fn refresh_trash(app: &Shared) {
    let a = app.borrow();
    let mut list = store::load_trash(&a.paths);
    list.sort_by_key(|(_, when)| -when);
    let rows: Vec<AlarmRow> = list
        .iter()
        .map(|(al, when)| AlarmRow {
            kind: 0,
            id: al.id.clone().into(),
            time: al.time_text().into(),
            label: if al.label.is_empty() {
                t("Alarm").into()
            } else {
                al.label.clone().into()
            },
            repeat: al.repeat_text(a.lang).into(),
            next: tf(
                "deleted {}",
                &[&fmt::ago(glasslet_shell::time::now_ms() - when, a.lang)],
            )
            .into(),
            ..Default::default()
        })
        .collect();
    a.ui.set_trash(ModelRc::new(VecModel::from(rows)));
}

fn trash_act(app: &Shared, what: &str, id: &str) {
    match what {
        "restore" => {
            {
                let mut a = app.borrow_mut();
                let back =
                    store::untrash(&a.paths, &[id.to_string()], glasslet_shell::time::now_ms())
                        .unwrap_or_default();
                let n = back.len();
                a.alarms.list.extend(back);
                a.save_alarms();
                if n > 0 {
                    a.toast(t("Alarm restored"), 0, "");
                }
            }
            view::refresh_alarms(app);
        }
        "purge" => {
            let a = app.borrow();
            let _ = store::untrash(&a.paths, &[id.to_string()], glasslet_shell::time::now_ms());
        }
        "empty" => {
            let mut a = app.borrow_mut();
            a.confirm = "empty".into();
            a.ui.set_confirm_title(t("Empty the trash?").into());
            a.ui.set_confirm_text(t("The alarms in the trash will be gone for good.").into());
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id("empty".into());
            return;
        }
        _ => return,
    }
    refresh_trash(app);
}

// ---------------------------------------------------------------- help

pub fn help_text() -> String {
    [
        t("Glasslet Clock"),
        "",
        t("1 the first screen · 2 Alarms · 3 Timers · 4 Stopwatch · 5 World clocks, or ← →. Esc: back to the first screen."),
        t("On the alarms the arrow keys go from tile to tile."),
        t("+, N or Ctrl+N: add (a world clock, an alarm, a timer, a stopwatch)."),
        t("F on the first screen: hands or the flip clock."),
        t("Space: switch the chosen alarm on or off; start or pause the chosen timer or stopwatch."),
        t("L: lap · R: reset · E: edit · Enter: open · Delete: delete (to the trash)."),
        t("/ or Ctrl+F: search alarms · Ctrl+A: select all · Esc: close or clear."),
        t("Ctrl+Z: undo · Ctrl+,: settings · Alt+D: light or dark · F1 or ?: this help."),
        t("F5: sync now · F6: short tips · Ctrl+C: copy laps · Menu key: the menu."),
        "",
        t("Alarms: type the time on the keypad (0730 is 07:30), press the days, Save. More options holds every repeat: every few days or weeks, a day of the month, the last Friday, yearly, and lunar dates (leap months ring only when you ask)."),
        t("Ringing: Enter dismisses, S or Esc snoozes (keys work after a moment, so a key meant for another window does not answer it)."),
        t("Right-click anything for its menu. Ctrl+click and Shift+click pick several alarms."),
        t("Reminders set in Memo show under From other apps and ring here."),
        "",
        t("The command line: glasslet-cli clock --help"),
    ]
    .join("\n")
}

// ---------------------------------------------------------------- tray, login

pub fn make_tray(app: &Shared) -> Option<ClockTray> {
    let tray = ClockTray::new().ok()?;
    let weak = Rc::downgrade(app);
    tray.on_chose(move |what| {
        let Some(app) = weak.upgrade() else { return };
        match what.as_str() {
            "show" => show(&app, None),
            "alarm" => {
                show(&app, Some(1));
                sheet::open_alarm(&app, None);
            }
            "timer" => {
                show(&app, Some(2));
                sheet::open_timer(&app, None);
            }
            "quit" => {
                show(&app, None);
                ask_quit(&app);
            }
            _ => {}
        }
    });
    Some(tray)
}

/// Start at login, in the tray (CLOCK-DESIGN §2).
#[cfg(all(unix, not(target_os = "macos")))]
pub fn autostart(on: bool) {
    // Flatpak: the host's ~/.config/autostart (the manifest grants it).
    let flatpak = std::env::var_os("FLATPAK_ID").is_some();
    let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|_| !flatpak)
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
    else {
        return;
    };
    let name = format!("{APP_ID}.desktop");
    let file = dir.join("autostart").join(name);
    if !on {
        let _ = std::fs::remove_file(file);
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if dev_build(&exe) {
        return;
    }
    let exec = if flatpak {
        // One Flatpak holds the whole Suite (io.github.from104.glasslet).
        let id =
            std::env::var("FLATPAK_ID").unwrap_or_else(|_| "io.github.from104.glasslet".into());
        format!("flatpak run --command=glasslet-clock {id} --background")
    } else if let Some(img) = std::env::var_os("APPIMAGE") {
        format!("\"{}\" --background", std::path::Path::new(&img).display())
    } else {
        format!("\"{}\" --background", exe.display())
    };
    let text = format!(
        "[Desktop Entry]\nType=Application\nName=Glasslet Clock\nExec={exec}\nIcon={APP_ID}\nX-GNOME-Autostart-enabled=true\nNoDisplay=false\n"
    );
    let _ = glasslet_shell::paths::write_atomic(&file, &text);
}

#[cfg(windows)]
pub fn autostart(on: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut cmd = std::process::Command::new("reg");
    if on {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        if dev_build(&exe) {
            return;
        }
        cmd.args([
            "add",
            key,
            "/v",
            "Glasslet Clock",
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{}\" --background", exe.display()),
            "/f",
        ]);
    } else {
        cmd.args(["delete", key, "/v", "Glasslet Clock", "/f"]);
    }
    let _ = cmd.creation_flags(CREATE_NO_WINDOW).output();
}

#[cfg(target_os = "macos")]
pub fn autostart(_on: bool) {}

// ---------------------------------------------------------------- wiring

/// A callback of the window that does nothing once the app is gone.
macro_rules! on {
    ($ui:ident, $up:ident, $method:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {
        $ui.$method({
            let up = $up.clone();
            move |$($arg),*| {
                if let Some($app) = up() {
                    $body;
                }
            }
        });
    };
}

pub fn wire(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    let w = Rc::downgrade(app);
    let up = move || w.upgrade();
    on!(ui, up, on_header, |app, w| header(&app, &w));
    on!(ui, up, on_tab_chosen, |app, i| view::set_tab(&app, i));
    ui.on_key({
        let up = up.clone();
        move |k| up().is_some_and(|app| key(&app, &k))
    });
    on!(ui, up, on_menu_pick, |app, id| menu_pick(&app, &id));
    on!(ui, up, on_tips_act, |app, id| tips_act(&app, &id));
    on!(ui, up, on_panes_changed, |app| tips_again(&app));
    on!(ui, up, on_popup_chose, |app, id| popup_chose(&app, &id));
    on!(ui, up, on_item_menu, |app, kind, id, x, y| item_menu(
        &app, &kind, &id, x, y
    ));
    on!(ui, up, on_search, |app, _q| view::refresh_alarms(&app));
    on!(ui, up, on_alarm_pick, |app, i, ctrl, shift| {
        view::alarm_pick(&app, to_int::<usize>(i.max(0)), ctrl, shift);
    });
    on!(ui, up, on_alarm_open, |app, id| sheet::open_alarm(
        &app,
        Some(&id)
    ));
    on!(ui, up, on_alarm_toggle, |app, id| view::alarm_toggle(
        &app, &id
    ));
    on!(ui, up, on_other_open, |app, id| open_other(&app, &id));
    on!(ui, up, on_timer_act, |app, id, a| view::timer_act(
        &app, &id, &a
    ));
    on!(ui, up, on_preset, |app, i| preset(
        &app,
        to_int::<usize>(i.max(0))
    ));
    on!(ui, up, on_sw_act, |app, id, a| view::sw_act(&app, &id, &a));
    on!(ui, up, on_world_act, |app, id, a| view::world_act(
        &app, &id, &a
    ));
    on!(ui, up, on_setting, |app, id| setting(&app, &id));
    on!(ui, up, on_trash_act, |app, what, id| trash_act(
        &app, &what, &id
    ));
    on!(ui, up, on_confirm_chose, |app, y| confirm(&app, y));
    on!(ui, up, on_toast_action, |app, id, action| {
        {
            let mut a = app.borrow_mut();
            a.toasts
                .iter_mut()
                .filter(|t| t.toast.id == id)
                .for_each(|t| t.toast.leaving = true);
            a.show_toasts();
        }
        if action == "undo" {
            view::undo(&app);
        }
    });
    wire_window(app, &ui);
}

/// Moving, resizing, the glass, the focus and the close button.
fn wire_window(app: &Shared, ui: &ClockWindow) {
    let w = Rc::downgrade(app);
    let up = move || w.upgrade();
    on!(ui, up, on_move_by, |app, dx, dy, first| {
        let a = app.borrow();
        a.mover.move_by(a.ui.window(), dx, dy, first);
    });
    on!(ui, up, on_resize_by, |app,
                               ex,
                               ey,
                               dx,
                               dy,
                               first,
                               mw,
                               mh,
                               xw,
                               xh| {
        let a = app.borrow();
        a.mover.resize_within(
            a.ui.window(),
            crate::platform::drag::Resize {
                edge: (ex, ey),
                dx,
                dy,
                first,
                bounds: None,
                min: (mw, mh),
                max: (xw, xh),
            },
        );
    });
    on!(ui, up, on_colour_chosen, |app, i| {
        let mut a = app.borrow_mut();
        let name = glasslet_shell::tint::TINTS
            .get(to_int::<usize>(i.max(0)))
            .copied()
            .unwrap_or("ocean");
        a.settings.tint = name.into();
        let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
        a.ui.set_tint(view::tint_named(&all, name));
        a.ui.set_tint_pick(i);
        a.save_settings();
    });
    on!(ui, up, on_alpha_chosen, |app, v| {
        let mut a = app.borrow_mut();
        a.settings.alpha = v.clamp(0.5, 1.0);
        a.save_settings();
    });
    // Focus lost: pop-ups close (UX §1).
    let weak = ui.as_weak();
    let back = ui.as_weak();
    // Saved once the window rests: closed while maximized, this is the place
    // it comes back to.
    let rest = slint::Timer::default();
    let placed = up.clone();
    wire_os_modifiers(
        ui,
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_menu_open(false);
                ui.set_popup_open(false);
                ui.set_glass_open(false);
            }
        },
        // Focus back with the tips open: the keys go to them again, not
        // nowhere (Esc missed the tips). Other fields keep their focus.
        move || {
            if let Some(ui) = back.upgrade()
                && ui.get_tips_open()
                && ui.get_confirm_id().is_empty()
            {
                ui.invoke_focus_keys();
            }
        },
        move || {
            let up = placed.clone();
            rest.start(
                slint::TimerMode::SingleShot,
                Duration::from_millis(500),
                move || {
                    if let Some(app) = up() {
                        remember_geometry(&app);
                    }
                },
            );
        },
    );
    ui.window().on_close_requested({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                close(&app);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
}

#[cfg(test)]
mod tests {
    use super::alarm_place as go;

    #[test]
    fn arrows_on_the_alarm_tiles() {
        // Five tiles in two columns, a heading, two lines: rows 0-4, 5, 6-7.
        assert_eq!(go("down", -1, 2, 5, 8), 0);
        assert_eq!(go("down", 1, 2, 5, 8), 3);
        assert_eq!(go("down", 3, 2, 5, 8), 4); // no tile under it: the last
        assert_eq!(go("down", 4, 2, 5, 8), 6); // over the heading
        assert_eq!(go("up", 6, 2, 5, 8), 4);
        assert_eq!(go("up", 1, 2, 5, 8), 1);
        assert_eq!(go("right", 4, 2, 5, 8), 4);
        assert_eq!(go("last", 0, 2, 5, 8), 7);
        assert_eq!(go("last", 0, 2, 5, 5), 4);
        assert_eq!(go("last", -1, 2, 5, 8), 7);
        assert_eq!(go("down", -1, 2, 0, 3), 1); // only lines
        assert_eq!(go("up", 1, 2, 0, 3), 1);
        assert_eq!(go("first", 2, 2, 0, 3), 1);
        assert_eq!(go("right", 0, 2, 0, 3), 1); // off the heading
    }
}
