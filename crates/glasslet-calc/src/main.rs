//! Glasslet — a small, fast glass-panel calculator.
//!
//! The engine is `glasslet-calc-core`; the view is `ui/app.slint`. This file only
//! connects them: key ids to engine calls, keyboard text to key ids, engine
//! state back to the view, plus files and the clipboard.

// No console window behind the app on Windows (release builds).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod app;
mod docs;
mod field;
mod keymap;
mod picker;
mod platform;
mod press;
mod rates;
mod records;
mod settings;
mod store;
mod toast;
mod view;
mod window;
mod words;

use app::App;
use field::{field_menu, field_text};
use glasslet_calc_core::currency::Rates;
use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Mode;
use glasslet_calc_core::{Notice, i18n, keys};
use glasslet_num::{to_f32, to_int};
use keymap::key_id;
use picker::{chose, star};
use platform::{look, open_url};
use press::press;
use rates::maybe_fetch;
use records::{history_action, pick, record_action, record_menu};
use settings::setting;
use slint::Model;
use slint::{ModelRc, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use toast::{TOASTS, announce, drop_toast, toast};
use view::{refresh, show_confirm, show_memory};
use window::{Geometry, remember, remember_size, restore_position, window_geometry};
use words::apply_lang;

slint::include_modules!();

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), slint::PlatformError> {
    // Errors and panics to the log file (glasslet_shell::logfile).
    glasslet_shell::logfile::init("calc");
    glasslet_shell::choose_display_server();
    // Qt on Linux; else see-through glass needs a window with alpha: the
    // OpenGL renderer has it, the software one (no GPU, opaque) is the
    // fallback. SLINT_BACKEND still overrides.
    glasslet_shell::window::select_renderer();
    let ui = AppWindow::new()?;
    // Wayland app id / X11 class, so the desktop matches the .desktop file.
    // It needs the platform that AppWindow::new() starts, and must come
    // before the window is shown.
    slint::set_xdg_app_id("io.github.from104.glasslet.calc")?;
    // The desktop's sticky Ctrl/Alt reach the keys (Slint follows only key
    // presses), and leaving the window closes its pop-ups.
    {
        let weak = ui.as_weak();
        glasslet_shell::native::on_event(ui.window(), move |_, ev| {
            if *ev == glasslet_shell::native::Event::Focused(false)
                && let Some(ui) = weak.upgrade()
            {
                ui.invoke_close_popups();
            }
            false
        });
    }
    run(ui)
}

/// The phone build's start (mobile/calc calls it from `android_main`, after
/// glasslet_mobile_shell::init and Slint's Android platform).
#[cfg(target_os = "android")]
pub fn android_run() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    ui.set_mobile(true);
    ui.set_text_scale(glasslet_mobile_shell::text_scale());
    glasslet_mobile_shell::java::portrait_on_phones();
    let _theme = glasslet_mobile_shell::look::follow_system();
    let r = run(ui);
    glasslet_mobile_shell::finish();
    r
}

/// Everything after the window exists, the same on the desktop and phones.
fn run(ui: AppWindow) -> Result<(), slint::PlatformError> {
    // Light or dark: Calc's own mode and the desktop's choice.
    {
        let weak = ui.as_weak();
        look::follow("calc", move |mode, light| {
            if let Some(ui) = weak.upgrade() {
                let g = ui.global::<Look>();
                g.set_mode(mode);
                g.set_system_light(light);
                g.set_system_reduce_motion(look::reduce_motion());
                g.set_system_contrast(look::high_contrast());
            }
        });
    }
    let app = Rc::new(RefCell::new(App::load()));
    // A phone may kill the app once it leaves the screen: save then.
    #[cfg(target_os = "android")]
    glasslet_mobile_shell::on_leave({
        let weak = Rc::downgrade(&app);
        move || {
            if let Some(app) = weak.upgrade()
                && let Ok(mut a) = app.try_borrow_mut()
            {
                a.dirty = true;
                a.save();
            }
        }
    });
    let debug = std::env::var_os("GLASSLET_DEBUG_KEYS").is_some();
    #[cfg(not(target_os = "android"))]
    if let Some((w, h)) = app.borrow().prefs.window {
        ui.window()
            .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
    }

    let run = {
        let app = app.clone();
        let weak = ui.as_weak();
        move |id: &str| -> bool {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            let mut a = app.borrow_mut();
            ui.global::<Tip>().invoke_unhover("".into());
            let before = a.shift;
            let last_before = a.calc.records().first().map(|r| r.id);
            let (used, err, mut notice) = match press(&mut a, &ui, id) {
                Ok(Some(n)) if n.is_empty() => (false, None, None),
                Ok(n) => (true, None, Some(n.unwrap_or_default())),
                Err(e) => (true, Some(e), Some(String::new())),
            };
            if let Some(n) = a.calc.take_notice() {
                notice = Some(match n {
                    Notice::BitReady => t("Made whole and positive for the bit operation").into(),
                    Notice::BitDone => t("Made whole and positive, then calculated").into(),
                });
            }
            // QCalc: MS MR and M± show the memory for 3 s; MS MR MC say so.
            let long = id.starts_with("long:");
            let id = id.strip_prefix("long:").unwrap_or(id);
            // QCalc displayActionTooltip: after a long press without the
            // shift, or a shifted press when keys lack the added label.
            if used
                && (if long {
                    !before.on
                } else {
                    before.on && !a.prefs.show_added_label
                })
            {
                let mode = a.mode();
                let place = keys::layout(mode, true).iter().position(|d| d.id == id);
                if let Some(i) = place.filter(|&i| {
                    keys::layout(mode, false)[i].id != id && !matches!(id, "shift" | "lock")
                }) {
                    a.act.set(Some(i));
                    a.act_seq.set(a.act_seq.get() + 1);
                }
            }
            if err.is_none() && a.mode() != Mode::Formula {
                let has = a.calc.memory().is_some();
                if has && matches!(id, "ms" | "mr" | "madd" | "msub" | "mmul" | "mdiv") {
                    show_memory(&ui);
                }
                let said = match id {
                    "ms" if has => "Saved to memory.",
                    "mr" if has => "Memory recalled.",
                    "mc" if !has => "Memory cleared.",
                    _ => "",
                };
                if !said.is_empty() {
                    notice = Some(t(said).into());
                }
            }
            if used {
                maybe_fetch(&mut a, &ui);
                // QCalc announces a completed calculation to screen readers.
                let calc = &a.calc;
                let done = calc
                    .records()
                    .first()
                    .filter(|r| Some(r.id) != last_before)
                    .is_some_and(|r| calc.needs_reset() && calc.current_number() == r.result);
                if done && err.is_none() {
                    announce(&ui, &tf("Result: {}", &[&field_text(&a, false)]));
                }
                refresh(&ui, &a, err, notice);
                if std::mem::take(&mut a.focus_picker) {
                    ui.invoke_open_picker();
                }
                if std::mem::take(&mut a.edit_formula) {
                    ui.invoke_edit_formula();
                }
                if a.save() {
                    refresh(&ui, &a, None, None);
                }
            }
            used
        }
    };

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
                refresh(&ui, &a, r.as_ref().err().cloned(), r.ok().flatten());
                a.save();
                return;
            }
            let mut notice = history_action(&mut a, &kind, to_int::<u64>(id), &text);
            if kind == "delete" {
                // QCalc: a warning with Undo for 8 s.
                notice = None;
                toast(2, t("Record deleted."), &format!("restore:{id}"));
            }
            refresh(&ui, &a, None, notice);
            if let Some(id) = a.confirm.take() {
                show_confirm(&ui, &id);
            }
            if a.save() {
                refresh(&ui, &a, None, None);
            }
        }
    });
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
                a.apply_window(&ui);
                n
            } else {
                history_action(&mut a, &answer, 0, "")
            };
            if std::mem::take(&mut a.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice);
            a.save();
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
    ui.on_popup_chose({
        let run = run.clone();
        move |id| {
            run(&id);
        }
    });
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
                    a.rates_dirty = true;
                    a.save();
                    t("Rates updated")
                }
                None => t("Could not update rates; using saved rates"),
            };
            refresh(&ui, &a, None, Some(notice.into()));
        }
    });
    maybe_fetch(&mut app.borrow_mut(), &ui);
    ui.on_formula_edited({
        let app = app.clone();
        let weak = ui.as_weak();
        move |t| {
            {
                let mut a = app.borrow_mut();
                a.formula.set(&t);
                // The draft is kept (saved by the 2 s keeper or on leaving).
                a.dirty = true;
            }
            // Keep the property in step, so clearing it later is a change.
            if let Some(ui) = weak.upgrade() {
                ui.set_formula_text(t);
            }
        }
    });
    ui.on_formula_accept({
        let run = run.clone();
        move || {
            run("eq");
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
    ui.on_picker_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let notice = chose(&mut a, &id);
            a.apply_window(&ui);
            if std::mem::take(&mut a.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice);
            if std::mem::take(&mut a.focus_picker) {
                ui.invoke_open_picker();
            }
            a.save();
        }
    });
    ui.on_page_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let notice = setting(&mut a, &id);
            a.apply_window(&ui);
            if std::mem::take(&mut a.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice);
            if let Some(id) = a.confirm.take() {
                show_confirm(&ui, &id);
            }
            if std::mem::take(&mut a.focus_picker) {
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

    // The window exists once the loop runs.
    // X11 drops the "above" request for a window not yet mapped, so give
    // it a moment after the loop starts, then set it again to be sure.
    for ms in [50, 400] {
        slint::Timer::single_shot(std::time::Duration::from_millis(ms), {
            let app = app.clone();
            let weak = ui.as_weak();
            move || {
                if let Some(ui) = weak.upgrade() {
                    let mut a = app.borrow_mut();
                    a.on_top_applied = None;
                    a.apply_window(&ui);
                }
            }
        });
    }
    apply_lang(&app.borrow(), &ui);
    // QCalc shows the tips at start unless turned off.
    {
        let mut a = app.borrow_mut();
        a.tips_open = a.prefs.show_tips;
    }
    ui.set_settle_layout(cfg!(windows) || std::env::var_os("GLASSLET_SETTLE_LAYOUT").is_some());
    refresh(&ui, &app.borrow(), None, None);
    // The window's place and size come back once it is on screen (before,
    // the platform has no window to move), and are kept every two seconds
    // when they change, so a crash, a logout or a kill loses little.
    #[cfg(not(target_os = "android"))]
    let (saved_size, saved_pos) = (app.borrow().prefs.window, app.borrow().prefs.window_pos);
    // Created where it was, so it does not first appear where the system
    // puts new windows and then jump (Windows); checked again once shown.
    #[cfg(not(target_os = "android"))]
    if let Some((w, h)) = saved_size {
        ui.window()
            .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
    }
    #[cfg(not(target_os = "android"))]
    if let Some(p) = saved_pos {
        restore_position(&ui, p);
    }
    #[cfg(not(target_os = "android"))]
    for ms in [30, 300] {
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(ms), move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some((w, h)) = saved_size {
                ui.window()
                    .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
            }
            if let Some(p) = saved_pos {
                restore_position(&ui, p);
            }
        });
    }
    let keeper = slint::Timer::default();
    keeper.start(slint::TimerMode::Repeated, Duration::from_secs(2), {
        let app = app.clone();
        let weak = ui.as_weak();
        let mut last: Option<Geometry> = None;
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
                if last.is_some() && last != Some(now) {
                    remember(&mut app.borrow_mut(), &ui);
                }
                last = Some(now);
            }
            #[cfg(target_os = "android")]
            let _ = &mut last;
            let mut needs_refresh = false;
            {
                let mut a = app.borrow_mut();
                if a.dirty || a.rates_dirty {
                    needs_refresh |= a.save();
                }
                needs_refresh |= a.reload_external();
            }
            if needs_refresh {
                refresh(&ui, &app.borrow(), None, None);
            }
        }
    });
    // Settings and history over Google Drive, on their own schedule
    // (SUITE-SYNC-DESIGN §6); quiet: a row in Settings only.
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
    let r = ui.run();
    // Android ends the loop when the app leaves (Back); keep what changed.
    app.borrow_mut().save();
    app.borrow_mut().settings_sync.finish_before_quit();
    r
}
