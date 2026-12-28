//! The view's callbacks, wired to the app: each takes what the user did,
//! changes the state and shows it again.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use glasslet_calc_core::currency::Rates;
use glasslet_calc_core::i18n::{self, t};
use glasslet_calc_core::keys::Mode;
use glasslet_num::to_int;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::AppWindow;
use super::app::App;
use super::field::field_menu;
use super::keymap::key_id;
use super::picker::{chose, star};
use super::platform::open_url;
use super::records::{history_action, pick, record_action, record_menu};
use super::settings::setting;
use super::toast::{TOASTS, drop_toast, toast};
use super::view::{refresh, show_confirm};
use super::window::apply_window;
#[cfg(not(target_os = "android"))]
use super::window::{Geometry, remember, remember_size, window_geometry};
use super::words::apply_lang;

pub type Shared = Rc<RefCell<App>>;

/// The keys: the pad, the keyboard, menus, toasts and Enter in the formula.
pub fn wire_keys(ui: &AppWindow, app: &Shared, run: &(impl Fn(&str) -> bool + Clone + 'static)) {
    let debug = std::env::var_os("GLASSLET_DEBUG_KEYS").is_some();
    ui.on_press({
        let run = run.clone();
        move |id| {
            run(&id);
        }
    });
    ui.on_key_text({
        let app = app.clone();
        let run = run.clone();
        move |text, ctrl, alt| {
            if debug {
                eprintln!("key={:?} ctrl={ctrl} alt={alt}", text.as_str());
            }
            let (shift, mode) = {
                let a = app.borrow();
                (a.shift, a.mode())
            };
            // On the history with records picked: Delete and Esc act on them;
            // Ctrl+A picks every record shown.
            let (on_record, picks) = {
                let a = app.borrow();
                (a.page == "record", !a.picked.is_empty())
            };
            if on_record && !alt {
                match (ctrl, text.as_str()) {
                    (false, "\u{7f}") if picks => return run("recs-del"),
                    (false, "\u{1b}") if picks => return run("recs-none"),
                    (true, "a" | "A") => return run("recs-all"),
                    _ => {}
                }
            }
            key_id(&text, ctrl, alt, shift, mode).is_some_and(|id| run(&id))
        }
    });
    TOASTS.with(|m| ui.set_toasts(ModelRc::from(m.clone())));
    ui.on_toast_action({
        let run = run.clone();
        move |id, action| {
            TOASTS.with(|m| drop_toast(m, id));
            if !action.is_empty() {
                run(&action);
            }
        }
    });
    ui.on_popup_chose({
        let run = run.clone();
        move |id| {
            run(&id);
        }
    });
    ui.on_formula_accept({
        let run = run.clone();
        move || {
            run("eq");
        }
    });
}

/// The history: its records, their menu and the search.
pub fn wire_records(ui: &AppWindow, app: &Shared) {
    ui.on_history_action({
        let app = app.clone();
        let weak = ui.as_weak();
        move |kind, id, text| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            if kind == "pick" {
                let ids: Vec<u64> = ui
                    .get_records()
                    .iter()
                    .map(|r| to_int::<u64>(r.id))
                    .collect();
                pick(
                    &mut a,
                    &ids,
                    to_int::<u64>(id),
                    text.contains('c'),
                    text.contains('s'),
                );
                refresh(&ui, &a, None, None);
                return;
            }
            if kind == "use" {
                // A double click: the record's number into the calculator.
                let r = record_action(&mut a, &ui, &format!("rec-main:{id}"));
                let (error, notice) = match &r {
                    Ok(n) => (None, n.as_deref()),
                    Err(e) => (Some(e.as_str()), None),
                };
                refresh(&ui, &a, error, notice);
                a.save();
                return;
            }
            let mut notice = history_action(&mut a, &kind, to_int::<u64>(id), &text);
            if kind == "delete" {
                // QCalc: a warning with Undo for 8 s.
                notice = None;
                toast(2, t("Record deleted."), &format!("restore:{id}"));
            }
            refresh(&ui, &a, None, notice.as_deref());
            if let Some(id) = a.confirm.take() {
                show_confirm(&ui, &id);
            }
            if a.save() {
                refresh(&ui, &a, None, None);
            }
        }
    });
    ui.on_record_menu({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id, x, y| {
            let Some(ui) = weak.upgrade() else { return };
            let items = record_menu(&app.borrow(), to_int::<u64>(id));
            if items.is_empty() {
                return;
            }
            ui.set_popup_items(ModelRc::new(VecModel::from(items)));
            ui.set_popup_x(x);
            ui.set_popup_y(y);
            ui.set_popup_open(true);
        }
    });
    ui.on_search_edited({
        let app = app.clone();
        let weak = ui.as_weak();
        move |q| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.query = q.to_string();
            refresh(&ui, &a, None, None);
        }
    });
}

/// The yes/no dialog's answer and the result fields' menu.
pub fn wire_dialogs(ui: &AppWindow, app: &Shared) {
    ui.on_confirm_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id, yes| {
            let Some(ui) = weak.upgrade() else { return };
            if !yes {
                return;
            }
            let mut a = app.borrow_mut();
            let answer = format!("{id}-yes");
            let notice = if matches!(id.as_str(), "reset" | "settings-import") {
                let n = setting(&mut a, &answer);
                apply_window(&mut a, &ui);
                n
            } else {
                history_action(&mut a, &answer, 0, "")
            };
            if std::mem::take(&mut a.after.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice.as_deref());
            a.save();
        }
    });
    ui.on_field_menu({
        let app = app.clone();
        let weak = ui.as_weak();
        move |which, x, y| {
            let Some(ui) = weak.upgrade() else { return };
            let items = field_menu(&mut app.borrow_mut(), which == "sub");
            ui.set_popup_items(ModelRc::new(VecModel::from(items)));
            ui.set_popup_x(x);
            ui.set_popup_y(y);
            ui.set_popup_open(true);
        }
    });
}

/// The tint and the opacity in the glass bar.
pub fn wire_glass(ui: &AppWindow, app: &Shared) {
    ui.on_set_opacity({
        let app = app.clone();
        let weak = ui.as_weak();
        move |v| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.prefs.glass_opacity = to_int::<u8>(v.clamp(50, 100));
            refresh(&ui, &a, None, None);
            a.save();
        }
    });
    ui.on_set_tint({
        let app = app.clone();
        let weak = ui.as_weak();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.prefs.tint = i;
            refresh(&ui, &a, None, None);
            a.save();
        }
    });
}

/// Rates that came from the network.
pub fn wire_rates(ui: &AppWindow, app: &Shared) {
    ui.on_rates_fetched({
        let app = app.clone();
        let weak = ui.as_weak();
        move |json| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.fetching = false;
            let notice = match Rates::from_json(&json) {
                Some(r) => {
                    a.rates = r;
                    a.unsaved.rates = true;
                    a.save();
                    t("Rates updated")
                }
                None => t("Could not update rates; using saved rates"),
            };
            refresh(&ui, &a, None, Some(notice));
        }
    });
}

/// The formula field: typing and its history.
pub fn wire_formula(ui: &AppWindow, app: &Shared) {
    ui.on_formula_edited({
        let app = app.clone();
        let weak = ui.as_weak();
        move |t| {
            {
                let mut a = app.borrow_mut();
                a.formula.set(&t);
                // The draft is kept (saved by the 2 s keeper or on leaving).
                a.unsaved.files = true;
            }
            // Keep the property in step, so clearing it later is a change.
            if let Some(ui) = weak.upgrade() {
                ui.set_formula_text(t);
            }
        }
    });
    ui.on_formula_history({
        let app = app.clone();
        let weak = ui.as_weak();
        move |up| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let App { formula, calc, .. } = &mut *a;
            if up {
                formula.history_up(calc);
            } else {
                formula.history_down(calc);
            }
            refresh(&ui, &a, None, None);
        }
    });
}

/// The picker: a choice, a favourite and its search.
pub fn wire_picker(ui: &AppWindow, app: &Shared) {
    ui.on_picker_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let notice = chose(&mut a, &id);
            apply_window(&mut a, &ui);
            if std::mem::take(&mut a.after.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice.as_deref());
            if std::mem::take(&mut a.after.focus_picker) {
                ui.invoke_open_picker();
            }
            a.save();
        }
    });
    ui.on_picker_star({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            star(&mut a, &id);
            refresh(&ui, &a, None, None);
            a.save();
        }
    });
    ui.on_picker_search({
        let app = app.clone();
        let weak = ui.as_weak();
        move |q| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.pick_query = q.to_string();
            refresh(&ui, &a, None, None);
        }
    });
}

/// The settings, help and about pages.
pub fn wire_pages(ui: &AppWindow, app: &Shared) {
    ui.on_page_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let notice = setting(&mut a, &id);
            apply_window(&mut a, &ui);
            if std::mem::take(&mut a.after.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice.as_deref());
            if let Some(id) = a.confirm.take() {
                show_confirm(&ui, &id);
            }
            if std::mem::take(&mut a.after.focus_picker) {
                ui.invoke_open_picker();
            }
            a.save();
        }
    });
    ui.on_doc_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            if id.starts_with("sec:") {
                let id = id.to_string();
                if !a.doc_open.remove(&id) {
                    a.doc_open.insert(id);
                }
            } else if let Some(m) = id.strip_prefix("mode:").and_then(Mode::from_name) {
                a.prefs.mode = m;
                a.apply_mode();
                if !ui.get_wide() {
                    a.open_page("");
                }
            } else if let Some(url) = glasslet_shell::about::link(&id) {
                open_url(url);
            }
            refresh(&ui, &a, None, None);
            a.save();
        }
    });
    ui.on_page_search({
        let app = app.clone();
        let weak = ui.as_weak();
        move |q| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.page_query = q.to_string();
            refresh(&ui, &a, None, None);
        }
    });
}

/// Moving, resizing, minimizing and closing the window.
pub fn wire_window(ui: &AppWindow, app: &Shared) {
    #[cfg(not(target_os = "android"))]
    ui.on_move_by({
        let weak = ui.as_weak();
        let mover = glasslet_shell::drag::Mover::default();
        move |dx, dy, first| {
            if let Some(ui) = weak.upgrade() {
                mover.move_by(ui.window(), dx, dy, first);
            }
        }
    });
    #[cfg(not(target_os = "android"))]
    ui.on_resize_by({
        let weak = ui.as_weak();
        let mover = glasslet_shell::drag::Mover::default();
        move |ex, ey, dx, dy, first, mw, mh, xw, xh| {
            if let Some(ui) = weak.upgrade() {
                mover.resize_within(
                    ui.window(),
                    glasslet_shell::drag::Resize {
                        edge: (ex, ey),
                        dx,
                        dy,
                        first,
                        bounds: None,
                        min: (mw, mh),
                        max: (xw, xh),
                    },
                );
            }
        }
    });
    ui.on_window_minimize({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().set_minimized(true);
            }
        }
    });
    ui.on_window_close({
        let app = app.clone();
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                #[cfg(not(target_os = "android"))]
                remember_size(&app, &ui);
                app.borrow_mut().save();
                let _ = ui.hide();
            }
        }
    });
    #[cfg(not(target_os = "android"))]
    ui.window().on_close_requested({
        let app = app.clone();
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                remember_size(&app, &ui);
            }
            slint::CloseRequestResponse::HideWindow
        }
    });
}

/// Every two seconds: the window's place, unsaved changes and edits from
/// outside. Runs while the timer is kept.
pub fn start_keeper(ui: &AppWindow, app: &Shared) -> slint::Timer {
    let keeper = slint::Timer::default();
    keeper.start(slint::TimerMode::Repeated, Duration::from_secs(2), {
        let app = app.clone();
        let weak = ui.as_weak();
        #[cfg(not(target_os = "android"))]
        let mut last: Option<Option<Geometry>> = None;
        move || {
            let Some(ui) = weak.upgrade() else { return };
            #[cfg(not(target_os = "android"))]
            {
                let now = window_geometry(&ui);
                if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
                    eprintln!(
                        "geometry {now:?} physical {:?} scale {}",
                        ui.window().size(),
                        ui.window().scale_factor()
                    );
                }
                // The first look only records where it starts.
                if last.is_some() && now.is_some() && last != Some(now) {
                    remember(&mut app.borrow_mut(), &ui);
                }
                last = Some(now);
            }
            let mut needs_refresh = false;
            {
                let mut a = app.borrow_mut();
                if a.unsaved.files || a.unsaved.rates {
                    needs_refresh |= a.save();
                }
                needs_refresh |= a.reload_external();
            }
            if needs_refresh {
                refresh(&ui, &app.borrow(), None, None);
            }
        }
    });
    keeper
}

/// Settings and history over Google Drive, on their own schedule
/// (SUITE-SYNC-DESIGN §6); quiet: a row in Settings only.
pub fn start_sync(ui: &AppWindow, app: &Shared) -> slint::Timer {
    let settings_tick = slint::Timer::default();
    settings_tick.start(slint::TimerMode::Repeated, Duration::from_secs(1), {
        let app = app.clone();
        let weak = ui.as_weak();
        move || {
            let changed = app
                .borrow_mut()
                .settings_sync
                .tick(glasslet_shell::time::now_ms(), false);
            // A sign-in's or sign-out's end, for when Settings is closed.
            if let Some((bad, words)) = app.borrow_mut().settings_sync.panel.take_news(i18n::lang())
            {
                toast(i32::from(bad), &words, "");
            }
            if changed && let Some(ui) = weak.upgrade() {
                refresh(&ui, &app.borrow(), None, None);
            }
        }
    });
    settings_tick
}
