//! Glasslet — a small, fast glass-panel calculator.
//!
//! The engine is `glasslet-calc-core`; the view is `ui/app.slint`. This file only
//! starts the app and wires the two: `keymap` and `press` take keys to engine
//! calls, `view` shows the engine's state, `store` keeps the files.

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
mod wire;
mod words;

use std::cell::RefCell;
use std::rc::Rc;

use app::App;
#[cfg(not(target_os = "android"))]
use glasslet_num::to_f32;
use platform::look;
use press::run_key;
use rates::maybe_fetch;
use view::refresh;
#[cfg(not(target_os = "android"))]
use window::{apply_window, restore_window};
use wire::Shared;
use words::apply_lang;

slint::include_modules!();

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), slint::PlatformError> {
    // Errors and panics to the log file (glasslet_shell::logfile).
    let _ = glasslet_shell::logfile::init("calc");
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
    run(&ui)
}

/// The phone build's start (mobile/calc calls it from `android_main`, after
/// `glasslet_mobile_shell::init` and Slint's Android platform).
#[cfg(target_os = "android")]
pub fn android_run() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    ui.set_mobile(true);
    ui.set_text_scale(glasslet_mobile_shell::text_scale());
    glasslet_mobile_shell::java::portrait_on_phones();
    let _theme = glasslet_mobile_shell::look::follow_system();
    glasslet_mobile_shell::follow_fold!(&ui, Posture);
    let r = run(&ui);
    drop(ui);
    glasslet_mobile_shell::finish();
    r
}

/// Everything after the window exists, the same on the desktop and phones.
fn run(ui: &AppWindow) -> Result<(), slint::PlatformError> {
    follow_look(ui);
    let app: Shared = Rc::new(RefCell::new(App::load()));
    // A phone may kill the app once it leaves the screen: save then.
    #[cfg(target_os = "android")]
    glasslet_mobile_shell::on_leave({
        let weak = Rc::downgrade(&app);
        move || {
            if let Some(app) = weak.upgrade()
                && let Ok(mut a) = app.try_borrow_mut()
            {
                a.unsaved.files = true;
                a.save_now();
            }
        }
    });
    #[cfg(not(target_os = "android"))]
    if let Some((w, h)) = app.borrow().prefs.window {
        ui.window()
            .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
    }

    let run = {
        let app = app.clone();
        let weak = ui.as_weak();
        move |id: &str| -> bool {
            weak.upgrade()
                .is_some_and(|ui| run_key(&mut app.borrow_mut(), &ui, id))
        }
    };
    wire::wire_keys(ui, &app, &run);
    wire::wire_records(ui, &app);
    wire::wire_dialogs(ui, &app);
    wire::wire_glass(ui, &app);
    wire::wire_rates(ui, &app);
    maybe_fetch(&mut app.borrow_mut(), ui);
    wire::wire_formula(ui, &app);
    wire::wire_picker(ui, &app);
    wire::wire_pages(ui, &app);
    wire::wire_window(ui, &app);

    // The window exists once the loop runs.
    // X11 drops the "above" request for a window not yet mapped, so give
    // it a moment after the loop starts, then set it again to be sure.
    #[cfg(not(target_os = "android"))]
    for ms in [50, 400] {
        slint::Timer::single_shot(std::time::Duration::from_millis(ms), {
            let app = app.clone();
            let weak = ui.as_weak();
            move || {
                if let Some(ui) = weak.upgrade() {
                    let mut a = app.borrow_mut();
                    a.on_top_applied = None;
                    apply_window(&mut a, &ui);
                }
            }
        });
    }
    apply_lang(&app.borrow(), ui);
    // QCalc shows the tips at start unless turned off.
    {
        let mut a = app.borrow_mut();
        a.tips_open = a.prefs.show_tips;
    }
    ui.set_settle_layout(cfg!(windows) || std::env::var_os("GLASSLET_SETTLE_LAYOUT").is_some());
    refresh(ui, &app.borrow(), None, None);
    #[cfg(not(target_os = "android"))]
    restore_window(ui, &app);
    let _keeper = wire::start_keeper(ui, &app);
    let _sync = wire::start_sync(ui, &app);
    let r = ui.run();
    // Android ends the loop when the app leaves (Back); keep what changed.
    app.borrow_mut().save_now();
    app.borrow_mut().settings_sync.finish_before_quit();
    r
}

/// Light or dark: Calc's own mode and the desktop's choice.
fn follow_look(ui: &AppWindow) {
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
