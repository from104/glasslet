//! Glasslet Day: a glass calendar (docs/DAY-DESIGN.md).
//!
//! The logic is in glasslet-day-core; this crate shows it and sends what the
//! user does. Reading never writes; every write goes through the core's
//! lock (DAY-TODO-CONTRACT §1, §10.1). Clock rings the reminders.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod calendars;
mod date_picker;
mod edit;
mod i18n;
mod inbox;
mod keys;
mod menu;
mod moving;
mod navigate;
mod pages;
mod platform;
mod pointer;
mod quick_line;
mod select;
mod settings;
mod settings_page;
mod sheet;
mod sync;
mod todo_source;
mod view;
mod window;
mod wire;

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use glasslet_cal_core::holidays::Holidays;
use glasslet_day_core::store::{Roots, Store};
use glasslet_num::{to_f32, to_int};
use slint::SharedString;
use slint::{ComponentHandle, Model};

use crate::app::{App, Shared, look_into, now_ms, ui_words};
use crate::calendars::tint_word;
use crate::i18n::{t, tf};
use crate::inbox::{args_command, beat};
use crate::pages::show_tips;
use crate::platform::drag::Mover;
use crate::platform::native::Big;
use crate::settings::Settings;
use crate::view::{model, today};
use crate::window::{apply_on_top, layout_sync, show};
use crate::wire::wire;

slint::include_modules!();

#[cfg_attr(target_os = "android", allow(dead_code))]
const APP_ID: &str = "io.github.from104.glasslet.day";

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), slint::PlatformError> {
    // Errors and panics to the log file (glasslet_shell::logfile).
    glasslet_shell::logfile::init("day");
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "glasslet-day [--open -- ID] [--goto YYYY-MM-DD] [--new [TITLE]] [--fullscreen [on|off]] [--maximize [on|off]]\n\nMore: glasslet-cli day --help"
        );
        return Ok(());
    }
    glasslet_shell::choose_display_server();
    start(args)
}

/// The phone build's entry (mobile/day builds this file as its library).
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android: slint::android::AndroidApp) {
    glasslet_mobile_shell::init(&android);
    // logcat and the log file (glasslet_shell::logfile), once init has set the folders.
    let cat = android_logger::AndroidLogger::new(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glasslet-day"),
    );
    glasslet_shell::logfile::init_with("day", Some(Box::new(cat)));
    if let Err(e) = slint::android::init(android) {
        log::error!("day: {e}");
        glasslet_mobile_shell::finish();
        return;
    }
    glasslet_mobile_shell::hangul_font::ensure();
    // Phones upright; tablets and open foldables turn (and get the
    // desktop's layout once the window is 600 dp wide).
    glasslet_mobile_shell::java::portrait_on_phones();
    let _theme = glasslet_mobile_shell::look::follow_system();
    if let Err(e) = start(Vec::new()) {
        log::error!("day: {e}");
    }
    glasslet_mobile_shell::finish();
}

fn start(args: Vec<String>) -> Result<(), slint::PlatformError> {
    let Some(roots) = Roots::resolve(None) else {
        log::error!("no home folder");
        return Ok(());
    };
    // The renderer first: when OpenGL fails it starts this program again
    // with the software one and waits, so the lock must not be held yet
    // (the second copy would see it taken and end at once).
    crate::platform::window::select_renderer();
    // One Day per PC: a second start hands over its request and ends.
    // Android runs one activity itself; a lock left by the last run (Back
    // keeps the process) would only end this one.
    let Ok(_lock) = (if platform::MOBILE {
        Ok(None)
    } else {
        glasslet_shell::instance::acquire(&roots.state)
    }) else {
        let _ = glasslet_shell::instance::send(&roots.state, &args_command(&args));
        return Ok(());
    };
    let config_root = glasslet_shell::paths::config_root().unwrap_or_else(|| PathBuf::from("."));
    let config = config_root.join("day");
    let settings_file = glasslet_settings_sync::local::SettingsFile::new(&config);
    let settings = Settings::load(&config);
    let shared = glasslet_shell::shared::Shared::load(&config_root);
    let lang = i18n::set_lang(&settings.lang);
    let ui = DayWindow::new()?;
    #[cfg(not(target_os = "android"))]
    slint::set_xdg_app_id(APP_ID)?;
    ui.set_touch(platform::MOBILE);
    let _ = slint::select_bundled_translation(lang);
    ui_words(ui.global::<UiTxt>());

    let mut store = Store::load(roots.clone());
    if store.cals.is_empty() {
        // First run: one calendar (§3.7); an existing vdir is read as it is.
        if let Err(e) = store.ensure_calendar(t("My events")) {
            log::error!("{e}");
        }
    }
    let data = glasslet_shell::paths::data_root().unwrap_or_default();
    let holidays = std::fs::read_to_string(data.join("clock/holidays.json"))
        .ok()
        .and_then(|t| Holidays::with_overrides(&t).ok())
        .unwrap_or_else(Holidays::builtin);
    let clock_state = glasslet_shell::paths::state_root()
        .unwrap_or_default()
        .join("clock");
    let today = today();
    let all: Vec<Tint> = ui.global::<Tints>().get_all().iter().collect();
    ui.set_all_tints(model(all.clone()));
    ui.set_tint_names(model(
        glasslet_shell::tint::TINTS
            .iter()
            .map(|n| SharedString::from(i18n::t(tint_word(n))))
            .collect(),
    ));
    ui.set_tint(view::tint_named(&all, &settings.tint));
    ui.set_tint_pick(to_int::<i32>(
        glasslet_shell::tint::index(&settings.tint).unwrap_or(2),
    ));
    ui.set_glass_alpha(settings.alpha);
    ui.set_motion(settings.motion);
    glasslet_shell::shown::set_animations(settings.motion);
    ui.set_on_top(settings.on_top);
    let (size, pos) = settings::load_window(&roots.state);
    let was_big = settings::load_big(&roots.state);
    if let Some((w, h)) = size {
        // Saved logical (crate::platform::window::geometry).
        ui.window()
            .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
    }

    let app: Shared = Rc::new_cyclic(|me| {
        RefCell::new(App {
            ui,
            me: me.clone(),
            search_prev_view: None,
            zone_name: String::new(),
            slot_min: 9 * 60,
            slot_shown: false,
            grid_from: None,
            roots: roots.clone(),
            store,
            settings,
            shared,
            config,
            config_root,
            clock_state,
            scratch_clock_ok: false,
            holidays,
            // Phone: each app keeps its own data, so Todo's folder is not here;
            // the due row stays away until Todo answers through a ContentProvider
            // (MOBILE-DESIGN §4.2, later).
            todo: if platform::MOBILE {
                Box::new(glasslet_day_core::todo::NoTodo)
            } else {
                Box::new(todo_source::TodoCore::new(None, None, lang))
            },
            month: (today.y, today.m),
            cursor: today,
            list_from: today,
            list_to: today.add_days(60),
            sel: None,
            day_ids: Vec::new(),
            list_ids: Vec::new(),
            search: String::new(),
            quick_mode: "add".into(),
            draft: sheet::Draft::default(),
            sheet_timer: Rc::new(slint::Timer::default()),
            sync: sync::Sync::default(),
            settings_sync: glasslet_settings_sync::auto::Auto::new("day"),
            settings_file,
            sheet_dirty: HashSet::new(),
            dp_for: String::new(),
            dp_month: (today.y, today.m),
            mini_month: (today.y, today.m),
            mini_seen: today,
            tk_for: String::new(),
            tk_digits: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            toasts: Vec::new(),
            toast_seq: 0,
            popup: (String::new(), String::new()),
            confirm: String::new(),
            moving: None,
            drag: None,
            qc: None,
            ev_card: None,
            card_click: None,
            clip: None,
            mover: Mover::default(),
            fullscreen: platform::native::Fullscreen::default(),
            compact: false,
            last_day: today,
            tips: glasslet_shell::tips::Tips::default(),
            slide_seq: 0,
        })
    });
    wire(&app);
    // A full screen the window manager starts at once still saves this;
    // the first run seeds app.slint's preferred size, never the screen's
    // (agy 2차 #11).
    app.borrow()
        .fullscreen
        .seed((size.unwrap_or((760, 580)), pos));
    // Day's reminders are current from the start (§18).
    let _ = glasslet_day_core::reminders::sync(&roots, now_ms());
    {
        let a = app.borrow();
        for c in &a.store.conflicts {
            let _ = c;
        }
    }
    let conflicts = app.borrow().store.conflicts.len();
    if conflicts > 0 {
        app.borrow_mut().toast(
            &tf(
                "{} events have a sync conflict copy (marked !)",
                &[&conflicts.to_string()],
            ),
            1,
            "",
        );
    }
    let problems = app.borrow().store.problems.len();
    if problems > 0 {
        app.borrow_mut().toast(
            &tf(
                "{} files could not be read (glasslet-cli day doctor)",
                &[&problems.to_string()],
            ),
            1,
            "",
        );
    }

    crate::platform::look::follow("day", {
        let weak = Rc::downgrade(&app);
        move |_, _| {
            if let Some(app) = weak.upgrade() {
                look_into(app.borrow().ui.global::<Look>());
            }
        }
    });
    look_into(app.borrow().ui.global::<Look>());

    view::refresh_all(&app);
    sync::load(&app);
    let first = args_command(&args);
    // Created where it was (no jump from the system's place); checked
    // again against the monitors once it shows.
    if let Some(p) = pos {
        crate::platform::window::restore_position(app.borrow().ui.window(), p);
    }
    show(&app);
    // The short tips on the first start (or when asked for at start).
    {
        let mut a = app.borrow_mut();
        let mut show = a.settings.show_tips;
        if a.tips.start(&mut show) {
            a.settings.show_tips = show;
            a.save_settings();
        }
    }
    show_tips(&app);
    {
        let ui = app.borrow().ui.clone_strong();
        let weak = ui.as_weak();
        let on_top = app.borrow().settings.on_top;
        // `--fullscreen on|off` at the start says it, not the last time.
        let was_big = was_big.filter(|_| {
            !first.contains("\"cmd\":\"fullscreen\"") && !first.contains("\"cmd\":\"maximize\"")
        });
        if let Some(k) = was_big {
            app.borrow().fullscreen.choose(k);
        }
        slint::Timer::single_shot(Duration::from_millis(30), move || {
            if let Some(ui) = weak.upgrade() {
                crate::platform::window::kde_blur_behind(ui.window());
                crate::platform::window::x11_keep_contents(ui.window());
                ui.set_app_resize(crate::platform::drag::app_resizes(ui.window()));
                apply_on_top(ui.window(), on_top);
                if let Some(p) = pos {
                    crate::platform::window::restore_position(ui.window(), p);
                }
                // Closed maximized or full screen: opens so, over its normal
                // place (F1).
                if let Some(k) = was_big {
                    ui.set_maxed(k == Big::Max);
                    ui.set_fullscreen(true);
                }
                ui.invoke_focus_keys();
            }
        });
    }
    if !first.contains("\"cmd\":\"show\"") {
        let _ = glasslet_shell::instance::send(&roots.state, &first);
    }
    let timer = slint::Timer::default();
    {
        let weak = Rc::downgrade(&app);
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_secs(1),
            move || {
                if let Some(app) = weak.upgrade() {
                    beat(&app);
                }
            },
        );
    }
    // A phone may kill the app once it leaves the screen: save then.
    #[cfg(target_os = "android")]
    glasslet_mobile_shell::on_leave({
        let weak = Rc::downgrade(&app);
        move || {
            if let Some(app) = weak.upgrade()
                && app.try_borrow_mut().is_ok()
            {
                sheet::flush(&app);
                // The alarms follow what was just written (agy Day #4).
                platform::reminders_beat(&app.borrow().store, now_ms(), true);
            }
        }
    });
    // The first size: a tablet starts in the desktop's layout.
    if platform::MOBILE {
        let weak = Rc::downgrade(&app);
        slint::Timer::single_shot(Duration::from_millis(0), move || {
            if let Some(app) = weak.upgrade() {
                layout_sync(&app);
            }
        });
    }
    let r = slint::run_event_loop();
    if platform::MOBILE && app.try_borrow_mut().is_ok() {
        sheet::flush(&app);
        platform::reminders_beat(&app.borrow().store, now_ms(), true);
    }
    r
}
