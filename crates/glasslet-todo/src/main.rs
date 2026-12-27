//! Glasslet Todo: a glass task list (docs/TODO-DESIGN.md). The window shows
//! the core's state and sends actions; every change goes through
//! glasslet-todo-core (lock, read again, write, reminders sync).

#![cfg_attr(windows, windows_subsystem = "windows")]

mod act;
mod app;
mod beat;
mod confirm;
mod detail;
mod i18n;
mod inbox;
mod keys;
mod menus;
mod ops;
mod order;
mod pages;
mod pick;
mod pickers;
mod platform;
mod quick_add;
mod settings;
mod side;
mod sync;
mod tips;
mod tree_ui;
mod view;
mod window;
mod wire;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use glasslet_num::{to_f32, to_int};
use glasslet_todo_core::{Roots, Store, View};
use slint::{ComponentHandle, Model, VecModel};

use crate::app::{App, Shared, Where, look_into, now_ms, words};
use crate::beat::{beat, phone_reminders, tell_conflicts};
use crate::detail::flush_detail;
use crate::i18n::{t, tf};
use crate::inbox::{args_command, inbox};
use crate::ops::drain_pending;
use crate::pick::{go, step_cursor};
use crate::platform::drag::Mover;
use crate::platform::native::Big;
use crate::settings::{Settings, ViewState, WindowState};
use crate::tips::tips_start;
use crate::view::model;
use crate::window::{apply_on_top, remember_window, show};
use crate::wire::wire;

slint::include_modules!();

#[cfg(not(target_os = "android"))]
const APP_ID: &str = "io.github.from104.glasslet.todo";

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), slint::PlatformError> {
    // Errors and panics to the log file (glasslet_shell::logfile).
    let _ = glasslet_shell::logfile::init("todo");
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "glasslet-todo [--open -- ID] [--new [TITLE]] [--add [-|TEXT] [--title T]] [--fullscreen [on|off]] [--maximize [on|off]]\n\n--new fills the quick-add line; --add makes a task at once (\"-\": standard input).\nMore: glasslet-cli todo --help"
        );
        return Ok(());
    }
    glasslet_shell::choose_display_server();
    start(&args)
}

/// The phone build's entry (mobile/todo builds this file as its library).
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "Rust" fn android_main(android: slint::android::AndroidApp) {
    glasslet_mobile_shell::init(&android);
    // logcat and the log file (glasslet_shell::logfile), once init has set the folders.
    let cat = android_logger::AndroidLogger::new(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glasslet-todo"),
    );
    glasslet_shell::logfile::init_with("todo", Some(Box::new(cat)));
    if let Err(e) = slint::android::init(android) {
        log::error!("todo: {e}");
        glasslet_mobile_shell::finish();
        return;
    }
    glasslet_mobile_shell::hangul_font::ensure();
    glasslet_mobile_shell::java::portrait_on_phones();
    let _theme = glasslet_mobile_shell::look::follow_system();
    if let Err(e) = start(&[]) {
        log::error!("todo: {e}");
    }
    glasslet_mobile_shell::finish();
}

fn start(args: &[String]) -> Result<(), slint::PlatformError> {
    let t_start = std::time::Instant::now();
    let Some(roots) = Roots::resolve(None) else {
        log::error!("no home folder");
        return Ok(());
    };
    // The renderer first: when OpenGL fails it starts this program again
    // with the software one and waits, so the lock must not be held yet
    // (the second copy would see it taken and end at once).
    crate::platform::window::select_renderer();
    // One Todo per PC: a second start hands over its request and ends.
    // Android runs one activity itself; a lock left by the last run (Back
    // keeps the process) would only end this one.
    let Ok(_lock) = (if platform::MOBILE {
        Ok(None)
    } else {
        glasslet_shell::instance::acquire(&roots.state).map(Some)
    }) else {
        let _ = glasslet_shell::instance::send(&roots.state, &args_command(args));
        return Ok(());
    };
    let app = make_app(&roots)?;
    wire(&app);
    // A phone may kill the app once it leaves the screen: what is typed is
    // written then, and the reminders go to Android.
    #[cfg(target_os = "android")]
    glasslet_mobile_shell::on_leave({
        let weak = Rc::downgrade(&app);
        move || {
            if let Some(app) = weak.upgrade()
                && app.try_borrow_mut().is_ok()
            {
                leave(&app);
            }
        }
    });
    // A full screen the window manager starts at once still saves this;
    // the first run seeds app.slint's preferred size, never the screen's
    // (agy 2차 #11).
    {
        let a = app.borrow();
        a.fullscreen
            .seed((a.win.size.unwrap_or((440, 620)), a.win.pos));
    }
    words(&app);
    sync::show(&app);
    tell_conflicts(&app);
    tell_problems(&app);
    follow_look(&app);

    // The saved list and filter (an old `v:<filter>` gives the filter and
    // the first ticked list), the board at once in a wide window.
    let f = app.borrow().filter;
    go(&app, Where::View(f));
    step_cursor(&app, 1, false);
    let first = args_command(args);
    let pos = app.borrow().win.pos;
    // Created where it was (no jump from the system's place); checked
    // again against the monitors once it shows.
    if let Some(p) = pos {
        crate::platform::window::restore_position(app.borrow().ui.window(), p);
    }
    show(&app);
    tips_start(&app);
    settle_window(&app, &first, pos);
    if std::env::var_os("GLASSLET_TODO_PERF").is_some() {
        let n = app.borrow().store.all_tasks().count();
        eprintln!(
            "glasslet-todo: shown in {:?} ({n} tasks)",
            t_start.elapsed()
        );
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
    let r = slint::run_event_loop();
    // A phone's Back leaves the loop without quit(): save as when leaving,
    // and call off a sign-in that waits (agy Todo #6).
    if platform::MOBILE && app.try_borrow_mut().is_ok() {
        leave(&app);
        sync::cancel_sign_in(&app);
    }
    glasslet_shell::later::flush();
    r
}

/// The window, the store and the saved settings and view, as one app.
fn make_app(roots: &Roots) -> Result<Shared, slint::PlatformError> {
    let config_root = glasslet_shell::paths::config_root().unwrap_or_else(|| PathBuf::from("."));
    let config = config_root.join("todo");
    let settings_file = glasslet_settings_sync::local::SettingsFile::new(&config);
    let settings = Settings::load(&config);
    let win = WindowState::load(&roots.state);
    let vs = ViewState::load(&roots.state);
    let shared = glasslet_shell::shared::Shared::load(&config_root);
    let lang = i18n::set_lang(&settings.lang);
    let ui = TodoWindow::new()?;
    #[cfg(not(target_os = "android"))]
    slint::set_xdg_app_id(APP_ID)?;
    ui.set_touch(platform::MOBILE);
    let _ = slint::select_bundled_translation(lang);

    let mut store = Store::load(roots.clone());
    // The Korean "Tasks" string is the default list's stored name ("할일",
    // as the CLI and Day make it); lists of one name merge in sync, so keep it.
    store.default_name = t("Tasks").into();
    let today = store.zone.today(now_ms());
    dress(&ui, &settings, &win);
    let (at, filter) = left_at(&vs, &store);
    let rows = Rc::new(VecModel::<TaskRow>::default());
    ui.set_rows(rows.clone().into());
    let clock_state = glasslet_shell::paths::state_root()
        .unwrap_or_default()
        .join("clock");

    let app: Shared = Rc::new_cyclic(|me| {
        RefCell::new(App {
            ui,
            me: me.clone(),
            roots: roots.clone(),
            store,
            settings,
            tips: glasslet_shell::tips::Tips::default(),
            win,
            shared,
            config_root,
            clock_state,
            at,
            search: None,
            search_index: glasslet_todo_core::search::Index::default(),
            built: Vec::new(),
            rows,
            replace_rows: Cell::new(true),
            cursor: None,
            sel: BTreeSet::new(),
            anchor: None,
            linger: Vec::new(),
            fresh: HashSet::new(),
            done_open: vs.done_open,
            sort: vs.sort,
            filter,
            at_place: 0,
            filter_ids: None,
            hidden: vs.hidden,
            edit: None,
            draft: None,
            edit_live: None,
            drag: None,
            board: view::Board::default(),
            moving: None,
            move_start: None,
            detail: None,
            detail_dirty: HashSet::new(),
            detail_timer: Rc::new(slint::Timer::default()),
            dp_for: String::new(),
            dp_month: (today.y, today.m),
            tk_for: String::new(),
            tk_digits: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            toasts: Vec::new(),
            toast_seq: 0,
            popup: (String::new(), String::new()),
            targets: Vec::new(),
            confirm: String::new(),
            pending: Vec::new(),
            retry_wait: 0,
            retry_at: 0,
            mover: Mover::default(),
            fullscreen: platform::native::Fullscreen::default(),
            last_day: today,
            told_conflicts: HashSet::new(),
            holidays: holidays(),
            last_beat: now_ms(),
            slide_seq: 0,
            quick_alt: None,
            quick_no_default: false,
            quick_due: None,
            side_edit: String::new(),
            sync: sync::Sync::load(),
            settings_sync: glasslet_settings_sync::auto::Auto::new("todo"),
            settings_file,
        })
    });
    {
        let a = app.borrow();
        a.ui.set_board_cols(a.board.cols.clone().into());
    }
    Ok(app)
}

/// The list and the filter shown last time.
fn left_at(vs: &ViewState, store: &Store) -> (Where, View) {
    // §25.1: the list in `at`, the filter in `filter` (older files kept
    // a filter in `at`: go() finds the list).
    let old_view = vs.at.strip_prefix("v:").and_then(View::parse);
    let filter = View::parse(&vs.filter).or(old_view).unwrap_or(View::All);
    let at = match vs.at.split_once(':') {
        Some(("l", l)) if store.list(l).is_some() => Where::List(l.to_string()),
        _ => Where::View(filter),
    };
    (at, filter)
}

/// The window's glass, motion and size as it was left.
fn dress(ui: &TodoWindow, settings: &Settings, win: &WindowState) {
    let all: Vec<Tint> = ui.global::<Tints>().get_all().iter().collect();
    ui.set_all_tints(model(all.clone()));
    ui.set_tint(view::tint_named(&all, &win.tint));
    ui.set_tint_pick(to_int::<i32>(
        glasslet_shell::tint::index(&win.tint).unwrap_or(1),
    ));
    ui.set_glass_alpha(win.alpha);
    ui.set_motion(settings.motion);
    glasslet_shell::shown::set_animations(settings.motion);
    ui.set_on_top(win.on_top);
    if let Some((w, h)) = win.size {
        // geometry() keeps the logical size; physical would shrink it on HiDPI.
        ui.window()
            .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
    }
}

/// Public holidays, with Clock's overrides.
fn holidays() -> glasslet_cal_core::holidays::Holidays {
    std::fs::read_to_string(
        glasslet_shell::paths::data_root()
            .unwrap_or_default()
            .join("clock/holidays.json"),
    )
    .ok()
    .and_then(|t| glasslet_cal_core::holidays::Holidays::with_overrides(&t).ok())
    .unwrap_or_else(glasslet_cal_core::holidays::Holidays::builtin)
}

fn tell_problems(app: &Shared) {
    let problems = app.borrow().store.problems.len();
    if problems > 0 {
        app.borrow_mut().toast(
            &tf(
                "{} files could not be read (glasslet-cli todo doctor)",
                &[&problems.to_string()],
            ),
            1,
            "",
        );
    }
}

/// Light or dark now, and each time the desktop changes it.
fn follow_look(app: &Shared) {
    crate::platform::look::follow("todo", {
        let weak = Rc::downgrade(app);
        move |_, _| {
            if let Some(app) = weak.upgrade() {
                look_into(&app.borrow().ui.global::<Look>());
            }
        }
    });
    look_into(&app.borrow().ui.global::<Look>());
}

/// A moment after the window shows: its place, always on top, the big
/// window it was closed as, and the commands that wait.
fn settle_window(app: &Shared, first: &str, pos: Option<(i32, i32)>) {
    let ui = app.borrow().ui.clone_strong();
    let weak = ui.as_weak();
    let wapp = Rc::downgrade(app);
    let on_top = app.borrow().win.on_top;
    // `--fullscreen on|off` at the start says it, not the last time.
    let told = first.contains("\"cmd\":\"fullscreen\"") || first.contains("\"cmd\":\"maximize\"");
    let was_big = {
        let a = app.borrow();
        let big = if told {
            None
        } else if a.win.fullscreen {
            Some(Big::Full)
        } else {
            a.win.maximized.then_some(Big::Max)
        };
        if let Some(k) = big {
            a.fullscreen.choose(k);
        }
        big
    };
    slint::Timer::single_shot(Duration::from_millis(30), move || {
        if let Some(ui) = weak.upgrade() {
            crate::platform::window::kde_blur_behind(ui.window());
            crate::platform::window::x11_keep_contents(ui.window());
            ui.set_app_resize(crate::platform::drag::app_resizes(ui.window()));
            apply_on_top(ui.window(), on_top);
            if let Some(p) = pos {
                crate::platform::window::restore_position(ui.window(), p);
            } else {
                crate::platform::window::keep_in_work_area(ui.window());
            }
            // Closed maximized or full screen: opens so, over its normal
            // place (F1).
            if let Some(k) = was_big {
                ui.set_maxed(k == Big::Max);
                ui.set_fullscreen(true);
            }
            ui.invoke_focus_keys();
        }
        // Commands left from before this start (and this start's own,
        // like --new), after the focus above so a field keeps it.
        if let Some(app) = wapp.upgrade() {
            inbox(&app);
            phone_reminders(&app);
        }
    });
}

/// A phone: the app leaves the screen and may be killed without warning.
fn leave(app: &Shared) {
    tree_ui::flush_inline(app);
    flush_detail(app);
    // What waited for the lock (agy Todo #6).
    drain_pending(app);
    remember_window(app);
    app.borrow().save_view();
    phone_reminders(app);
}
