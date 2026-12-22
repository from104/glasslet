//! Commands from a second start or other apps, and the beat once a second.

use glasslet_cal_core::Date;
// What `glasslet-cli day ui` may press (GCAL-PARITY: every action has a
// CLI way). Not the trash, undo or quitting: those have their own commands.
use glasslet_day_core::UI_KEYS;
use glasslet_day_core::event::Moment;
use glasslet_day_core::quick;
use glasslet_day_core::time::Wall;

use crate::app::{Shared, now_ms};
use crate::edit::occurrence_start;
use crate::i18n::t;
use crate::keys::key;
use crate::navigate::set_cursor;
use crate::pages::trash_rows;
use crate::platform;
use crate::platform::native::Big;
use crate::pointer;
use crate::settings_page::absorb_settings;
use crate::sheet;
use crate::sync;
use crate::todo_source;
use crate::view;
use crate::view::today;
use crate::window::{quit, set_fullscreen, show};

/// Commands from a second start or other apps (screen work only, §19).
fn inbox(app: &Shared) {
    let dir = app.borrow().roots.state.clone();
    for text in glasslet_shell::instance::take(&dir) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        match s("cmd").as_str() {
            "show" => show(app),
            "quit" => quit(app),
            w @ ("fullscreen" | "maximize") => {
                show(app);
                let kind = if w == "maximize" { Big::Max } else { Big::Full };
                set_fullscreen(app, v.get("on").and_then(serde_json::Value::as_bool), kind);
            }
            "open" => {
                show(app);
                let id = s("id");
                if !sheet::open_id(app, &id) {
                    app.borrow_mut().toast(t("That event was not found"), 1, "");
                } else if let Some(m) = occurrence_start(app, &id) {
                    set_cursor(app, m.date());
                }
            }
            // `glasslet-cli day ui KEY`: a key's action (no trash, no quit).
            "key" => {
                show(app);
                let k = s("key");
                // As the window's own keys: nothing acts behind the sheet.
                if app.borrow().draft.open {
                    eprintln!("glasslet-day: the event sheet is open, key {k} not taken");
                } else if UI_KEYS.contains(&k.as_str()) {
                    key(app, &k);
                } else {
                    eprintln!("glasslet-day: not a ui key {k}");
                }
            }
            // `glasslet-cli day ui card ID|new`: the details or quick-create card.
            "card" => {
                show(app);
                let id = s("id");
                // The cards are over the calendar, not a page.
                app.borrow().ui.set_page("".into());
                if app.borrow().draft.open {
                    eprintln!("glasslet-day: the event sheet is open, no card");
                } else if id == "new" || id.is_empty() {
                    pointer::quick_card_on_cursor(app);
                } else if !pointer::open_event_card_centred(app, &id) {
                    app.borrow_mut().toast(t("That event was not found"), 1, "");
                }
            }
            "goto" => {
                show(app);
                if let Some(d) = Date::parse(&s("date")) {
                    set_cursor(app, d);
                }
            }
            "new" => {
                show(app);
                let title = s("title");
                let at = s("at");
                let parse_m = |x: &str| -> Option<Moment> {
                    x.get(..16)
                        .and_then(Wall::parse_rid)
                        .map(Moment::At)
                        .or_else(|| x.get(..10).and_then(Date::parse).map(Moment::Day))
                };
                let all_day = v.get("all_day").and_then(serde_json::Value::as_bool) == Some(true);
                let start = parse_m(&at).map(|m| if all_day { Moment::Day(m.date()) } else { m });
                let start = start.unwrap_or_else(|| Moment::Day(app.borrow().cursor));
                // `end` is inclusive for days (CONTRACT §10.4); `for` is minutes or "1h".
                let end = parse_m(&s("end")).map(|e| match (start, e) {
                    (Moment::Day(_), e) => Moment::Day(e.date().add_days(1)),
                    (_, e) => e,
                });
                let end = end.or_else(|| {
                    let f = v.get("for").map(|x| {
                        x.as_i64()
                            .map_or_else(|| x.as_str().unwrap_or("").to_string(), |n| n.to_string())
                    })?;
                    let mins = quick::minutes(&f)?;
                    Some(match start {
                        Moment::Day(d) => Moment::Day(d.add_days((mins / 1440).max(1))),
                        Moment::At(w) => Moment::At(w.add_secs(mins * 60)),
                    })
                });
                let cal = Some(s("cal"))
                    .filter(|c| !c.is_empty())
                    .and_then(|c| app.borrow().store.find_cal(&c).map(|x| x.id.clone()));
                sheet::open_new(app, start, end, &title, cal);
            }
            other => log::warn!("unknown command {other}"),
        }
    }
}

pub fn args_command(args: &[String]) -> String {
    let after = |flag: &str| {
        args.iter().position(|a| a == flag).and_then(|i| {
            let mut j = i + 1;
            if args.get(j).map(String::as_str) == Some("--") {
                j += 1;
            }
            args.get(j).cloned()
        })
    };
    if let Some(id) = after("--open") {
        return serde_json::json!({"v": 1, "cmd": "open", "id": id}).to_string();
    }
    if let Some(k) = after("--key") {
        return serde_json::json!({"v": 1, "cmd": "key", "key": k}).to_string();
    }
    if let Some(id) = after("--card") {
        return serde_json::json!({"v": 1, "cmd": "card", "id": id}).to_string();
    }
    if let Some(d) = after("--goto") {
        return serde_json::json!({"v": 1, "cmd": "goto", "date": d}).to_string();
    }
    if args.iter().any(|a| a == "--new") {
        return serde_json::json!({"v": 1, "cmd": "new", "title": after("--new").unwrap_or_default()}).to_string();
    }
    for what in ["fullscreen", "maximize"] {
        let flag = format!("--{what}");
        if args.contains(&flag) {
            // A bare `--fullscreen` / `--maximize` means on; `toggle` flips.
            let on = match after(&flag) {
                Some(w) if !w.starts_with("--") => crate::platform::native::on_off(&w),
                _ => Some(true),
            };
            return serde_json::json!({"v": 1, "cmd": what, "on": on}).to_string();
        }
    }
    serde_json::json!({"v": 1, "cmd": "show"}).to_string()
}

/// A tapped reminder (phone): what covers the calendar goes, then the
/// event's details open. The editor is saved and closed first; when it
/// waits for the repeat's question, the details do not open.
fn show_reminded(app: &Shared, id: &str) {
    if app.borrow().ui.get_sheet_open() {
        sheet::close(app);
        if app.borrow().ui.get_sheet_open() {
            return;
        }
    }
    {
        let a = app.borrow();
        a.ui.set_page("".into());
        if a.ui.get_panel_mode() {
            a.ui.set_cals_open(false);
        }
        a.ui.set_popup_open(false);
        a.ui.set_glass_open(false);
        a.ui.set_day_open(false);
    }
    pointer::open_event_card_centred(app, id);
}

/// Once a second: the inbox, files changed outside, midnight.
pub fn beat(app: &Shared) {
    inbox(app);
    absorb_settings(app);
    sync::tick(app);
    let zone = {
        let mut a = app.borrow_mut();
        let mut z = std::mem::take(&mut a.zone_name);
        let changed = glasslet_day_core::time::zone_changed(&mut z);
        a.zone_name = z;
        changed
    };
    if zone {
        view::refresh_all(app);
    }
    if todo_source::todo_changed() {
        view::refresh_all(app);
    }
    let changed = app.borrow().store.changed_outside();
    if changed {
        app.borrow_mut().store.reload();
        // The open event changed outside: say so before anything is written.
        {
            let mut a = app.borrow_mut();
            let uid = a.draft.uid.clone();
            if a.draft.open
                && let Some(u) = uid
                && a.store.seen_of(&u) != a.draft.base_seen
            {
                a.draft.conflict = true;
            }
        }
        if app.borrow().draft.open {
            sheet::show(app);
        }
        view::refresh_all(app);
        if app.borrow().ui.get_page() == "trash" {
            trash_rows(app);
        }
    }
    // Phone: after the reload and the zone check, so the alarms follow what
    // a sync wrote and the new zone (agy Day #2).
    {
        let a = app.borrow();
        platform::reminders_beat(&a.store, now_ms(), zone);
    }
    // Phone: a tapped reminder opens its event's details, over whatever is
    // open (a page, the drawer, the editor would hide them; agy Day #10).
    for id in platform::reminder_taps() {
        show_reminded(app, &id);
    }
    let d = today();
    if d != app.borrow().last_day {
        app.borrow_mut().last_day = d;
        view::refresh_all(app);
    }
}
