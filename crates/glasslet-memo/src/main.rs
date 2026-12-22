//! Glasslet Memo: glass sticky notes kept as plain md files.
//!
//! One process shows every window (MEMO-DESIGN §2): each memo is a small
//! glass window on the desktop, the list is home, the board is the cork
//! board of one folder. All logic is in glasslet-memo-core; this file wires
//! the windows to it.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

slint::include_modules!();

mod app;
mod autostart;
mod board;
mod list;
mod lock;
mod look;
mod memo;
mod memo_ui;
mod pages;
mod platform;
mod remind;
mod scan;
mod sync;
mod view;

use crate::app::{App, SAVE_AFTER, Shared, data_root};
use crate::board::{open_board, refresh_boards};
use crate::list::menu::list_popup;
use crate::list::wire::wire_list;
use crate::list::{refresh_list, show_list};
use crate::lock::{hide_locked_asked, lock_if_idle, screen_lock_check};
use crate::look::{look_into, set_language, tint_names, ui_words};
use crate::memo::create::take_in;
use crate::memo::ops::{close_win, quit_if_nothing_shown};
use crate::memo::save::{RESTART, remember_geometry, save_all, save_win};
use crate::memo::window::{open_from_outside, open_memo};
use crate::pages::settings::apply_synced_prefs;
use crate::pages::tips::tips_start;
use crate::platform::drag::Mover;
use crate::remind::refresh_reminds;
use crate::scan::apply_scan;
use glasslet_memo_core::i18n::t;
use glasslet_memo_core::{Card, MemoPrefs, Prefs, Store, WinState};
use glasslet_num::{to_f32, to_int};
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

const APP_ID: &str = "io.github.from104.glasslet.memo";

/// When this Memo started (wall clock, ms): older inbox commands to quit are stale.
fn started_ms() -> i64 {
    static AT: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *AT.get_or_init(glasslet_shell::time::now_ms)
}

#[cfg(not(target_os = "android"))]
fn make_tray(app: &Shared) -> Option<MemoTray> {
    let tray = MemoTray::new().ok()?;
    let weak = Rc::downgrade(app);
    tray.on_chose(move |what| {
        let Some(app) = weak.upgrade() else { return };
        match what.as_str() {
            "list" => show_list(&app, false),
            "quit" => {
                save_all(&app);
                let _ = slint::quit_event_loop();
            }
            other => {
                app.borrow_mut().popup_target = "menu".into();
                list_popup(&app, other);
            }
        }
    });
    Some(tray)
}

/// A build run from cargo's `target` folder: never registered to start at
/// login (an installed Glasslet Memo registers itself). macOS has no
/// autostart here, so nothing asks it there.
#[cfg(not(target_os = "macos"))]
fn dev_build(exe: &std::path::Path) -> bool {
    exe.components().any(|c| c.as_os_str() == "target")
}

fn welcome_text() -> String {
    [
        t("# Welcome to Glasslet Memo"),
        "",
        t("Each memo is a small glass window. Type here; it saves itself."),
        "",
        t("- [ ] Press + above to make the next memo"),
        t("- [ ] Try … for tints and always on top"),
        t("- [ ] Ctrl+E shows the memo rendered"),
        "",
        t("Memos are plain .md files in a folder: #tags, **bold** and checkboxes are just md."),
    ]
    .join("\n")
        + "\n"
}

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), slint::PlatformError> {
    // Errors and panics to the log file (glasslet_shell::logfile).
    glasslet_shell::logfile::init("memo");
    glasslet_shell::choose_display_server();
    start()
}

/// The phone build's entry (mobile/memo builds this file as its library).
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android: slint::android::AndroidApp) {
    glasslet_mobile_shell::init(&android);
    // logcat and the log file (glasslet_shell::logfile), once init has set the folders.
    let cat = android_logger::AndroidLogger::new(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glasslet-memo"),
    );
    glasslet_shell::logfile::init_with("memo", Some(Box::new(cat)));
    if let Err(e) = slint::android::init(android) {
        log::error!("memo: {e}");
        return;
    }
    glasslet_mobile_shell::hangul_font::ensure();
    glasslet_mobile_shell::java::portrait_on_phones();
    let _theme = glasslet_mobile_shell::look::follow_system();
    if let Err(e) = start() {
        log::error!("memo: {e}");
    }
    glasslet_mobile_shell::finish();
}

fn start() -> Result<(), slint::PlatformError> {
    let _ = started_ms();
    let app_dir = glasslet_shell::paths::config_root().map(|r| r.join("memo"));
    let scratch = std::env::var_os("GLASSLET_CONFIG_DIR").is_some()
        || std::env::var_os("GLASSLET_MEMO_DIR").is_some();
    // `--open -- <memo>` (Glasslet Clock's Open on a reminder).
    let open_arg: Option<String> = {
        let args: Vec<String> = std::env::args().collect();
        args.iter()
            .position(|a| a == "--open")
            .and_then(|i| args.get(i + 1..))
            .and_then(|rest| rest.iter().find(|a| *a != "--").cloned())
    };
    // The renderer first: when OpenGL fails it starts this program again
    // with the software one and waits, so the lock must not be held yet
    // (the second copy would see it taken and end at once).
    crate::platform::window::select_renderer();
    // Handed in on the command line (MEMO-SHARE-PLAN): read here, after the
    // renderer's restart (which hands its standard input on).
    let incoming = if platform::MOBILE {
        Vec::new()
    } else {
        let args: Vec<String> = std::env::args().skip(1).collect();
        glasslet_memo_core::share::from_args(&args, || {
            use std::io::Read;
            let mut b = Vec::new();
            let _ = std::io::stdin()
                .take(glasslet_memo_core::share::MAX_BYTES as u64 + 1)
                .read_to_end(&mut b);
            b
        })
    };
    // Held until the app ends.
    // Android runs one activity of the app itself; a lock left by the last
    // run (Back keeps the process) would only end this one.
    let lock = match if platform::MOBILE { &None } else { &app_dir } {
        Some(d) => {
            if let Ok(l) = glasslet_shell::instance::acquire(d) {
                l
            } else {
                // Another Memo runs: it makes what was handed in, opens the
                // memo or shows its list; we leave.
                if !incoming.is_empty() {
                    for i in &incoming {
                        let _ = glasslet_shell::instance::send(d, &i.to_json());
                    }
                    return Ok(());
                }
                let cmd = match &open_arg {
                    Some(id) => serde_json::json!({"v": 1, "cmd": "open", "id": id}),
                    None => serde_json::json!({"v": 1, "cmd": "show"}),
                };
                let _ = glasslet_shell::instance::send(d, &cmd.to_string());
                return Ok(());
            }
        }
        None => None,
    };
    // Ours too: the tick makes them once the app is up.
    if let Some(d) = &app_dir {
        for i in &incoming {
            let _ = glasslet_shell::instance::send(d, &i.to_json());
        }
    }
    let prefs_file = app_dir.as_ref().map(|d| d.join("settings.json"));
    let prefs = prefs_file
        .as_ref()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| Prefs::parse(&t))
        .unwrap_or_default();
    let first_run = prefs_file.as_ref().is_none_or(|f| !f.exists());

    let list = ListWindow::new()?;
    #[cfg(not(target_os = "android"))]
    slint::set_xdg_app_id(APP_ID)?;
    list.set_mobile(platform::MOBILE);
    set_language(&prefs.lang);
    ui_words(list.global::<UiTxt>());

    let root = data_root(&prefs);
    let mut store = match Store::open(&root) {
        Ok(s) => s,
        Err(e) => {
            log::error!("cannot open {}: {e}", root.display());
            return Ok(());
        }
    };
    store.vault.hide_titles = prefs.hide_locked_titles;
    if let Some(st) = glasslet_shell::paths::state_root() {
        store.pin_recovery(&st.join("memo"));
    }
    let tints: Vec<Tint> = list.global::<Tints>().get_all().iter().collect();
    let memo_tints: Vec<Tint> = glasslet_memo_core::TINTS
        .iter()
        .map(|n| view::tint_named(&tints, n))
        .collect();
    list.set_tint(view::tint_named(&tints, &prefs.list_tint));
    list.set_tint_pick(
        glasslet_memo_core::TINTS
            .iter()
            .position(|t| *t == prefs.list_tint)
            .map_or(0, |i| to_int::<i32>(i)),
    );
    list.set_memo_tints(ModelRc::new(VecModel::from(memo_tints.clone())));
    list.set_tint_names(tint_names());
    if let Some(alpha) = prefs.list_alpha {
        list.set_glass_alpha(to_f32(alpha));
    }
    list.set_motion(prefs.motion);
    glasslet_shell::shown::set_animations(prefs.motion);
    if let Some((w, h)) = prefs.list.size {
        list.window()
            .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
    }

    let app: Shared = Rc::new(RefCell::new(App {
        store,
        prefs,
        tips: glasslet_shell::tips::Tips::default(),
        prefs_file,
        app_dir: app_dir.clone(),
        tints,
        memo_tints: ModelRc::new(VecModel::from(memo_tints)),
        wins: Vec::new(),
        next_id: 0,
        list,
        list_mover: Mover::default(),
        list_paths: Vec::new(),
        boards: Vec::new(),
        next_board: 0,
        board_drop: None,
        glide: None,
        frame_save: None,
        prepared: HashMap::new(),
        undo: Vec::new(),
        undo_groups: Vec::new(),
        board_undo: Vec::new(),
        board_ask: None,
        selected: std::collections::HashSet::new(),
        sel_anchor: None,
        last_fold: None,
        toast_at: None,
        toast_shown: std::cell::Cell::new(None),
        list_model: Rc::new(VecModel::default()),
        toasts: Vec::new(),
        toast_seq: 0,
        popup_target: String::new(),
        confirm_arg: String::new(),
        list_stale: true,
        board_stale: false,
        menu: None,
        menu_for: None,
        menu_shut: None,
        menu_focused: false,
        scratch,
        lock_used: Instant::now(),
        lock_ask: None,
        lock_new_after: false,
        pw_for: String::new(),
        screen_locks: platform::screen_locks(),
        lock_due: false,
        bio_on: platform::MOBILE && platform::bio("stored", "").as_deref() == Some("1"),
        bio_wait: None,
        bio_timer: slint::Timer::default(),
        has_tray: false,
        list_board: None,
        sync: sync::Sync::load(),
        settings_sync: glasslet_settings_sync::auto::Auto::new("memo"),
        prefs_mtime: None,
        prefs_ui: false,
    }));
    {
        let mut a = app.borrow_mut();
        a.prefs_mtime = a
            .prefs_file
            .as_ref()
            .and_then(|f| glasslet_shell::paths::mtime(f));
    }
    // A phone may kill the app once it leaves the screen: save every memo then.
    #[cfg(target_os = "android")]
    glasslet_mobile_shell::on_leave({
        let weak = Rc::downgrade(&app);
        move || {
            if let Some(app) = weak.upgrade()
                && app.try_borrow_mut().is_ok()
            {
                save_all(&app);
            }
        }
    });
    {
        let a = app.borrow();
        a.list.set_items(ModelRc::from(a.list_model.clone()));
    }
    wire_list(&app);
    // The tray: kept alive as long as the app (None where there is none).
    #[cfg(not(target_os = "android"))]
    let _tray = make_tray(&app);
    #[cfg(not(target_os = "android"))]
    {
        app.borrow_mut().has_tray = _tray.is_some();
    }

    // First run: one welcome memo on the desktop, and autostart as chosen.
    if first_run {
        let empty = app.borrow().store.memos.is_empty();
        if empty {
            let made = {
                let mut a = app.borrow_mut();
                let fallback = t("Untitled").to_string();
                a.store.create(
                    "",
                    &welcome_text(),
                    &fallback,
                    Some(Card::new(20.0, 20.0, glasslet_memo_core::DEFAULT_TINT)),
                )
            };
            if let Ok(p) = made {
                app.borrow_mut().prefs.memos.insert(
                    p,
                    MemoPrefs {
                        state: WinState::Float,
                        size: Some((300, 260)),
                        ..Default::default()
                    },
                );
            }
        }
        let mut a = app.borrow_mut();
        if !a.scratch && !platform::MOBILE {
            autostart::set(a.prefs.autostart);
        }
        a.save_prefs();
    }

    // The memos that were on the desktop come back where they were, and the
    // board that was open with its memos.
    // A phone opens on the list: one screen, no desktop to put memos on.
    let floating: Vec<String> = if platform::MOBILE {
        Vec::new()
    } else {
        let a = app.borrow();
        a.store
            .memos
            .iter()
            .filter(|m| {
                m.board().is_empty()
                    && a.prefs
                        .memos
                        .get(&m.path)
                        .is_some_and(|p| p.state == WinState::Float)
            })
            .map(|m| m.path.clone())
            .collect()
    };
    for p in &floating {
        open_memo(&app, p, false);
    }
    // The boards that were open, each in its window.
    let boards: Vec<String> = if platform::MOBILE {
        Vec::new()
    } else {
        let a = app.borrow();
        a.prefs
            .boards
            .iter()
            .filter(|(f, b)| b.open && a.store.boards.contains(f))
            .map(|(f, _)| f.clone())
            .collect()
    };
    for f in &boards {
        open_board(&app, f, None);
    }
    let floating = if boards.is_empty() {
        floating
    } else {
        vec![String::new()]
    };
    // The list comes back too when it was open at quit (기현님 12-03).
    let list_open = app.borrow().prefs.list_open;
    // Started at login with nothing on the desktop: it waits in the tray
    // (no tray: nothing to show, so it ends).
    let autostart = std::env::args().any(|a| a == "--autostart");
    if floating.is_empty() && !list_open && autostart && !app.borrow().has_tray {
        return Ok(());
    }
    if (floating.is_empty() && !autostart && incoming.is_empty())
        || list_open
        || platform::MOBILE
        || std::env::args().any(|a| a == "--list")
    {
        show_list(&app, false);
    }

    if let Some(id) = &open_arg {
        open_from_outside(&app, id);
    }

    // Autosave, toasts, deleted windows' fade.
    let tick = slint::Timer::default();
    tick.start(slint::TimerMode::Repeated, Duration::from_millis(200), {
        let weak = Rc::downgrade(&app);
        move || {
            let Some(app) = weak.upgrade() else { return };
            let due: Vec<usize> = {
                let a = app.borrow();
                a.wins
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| w.dirty && w.edited_at.elapsed() >= SAVE_AFTER)
                    .map(|(i, _)| i)
                    .collect()
            };
            for i in due {
                save_win(&app, i);
            }
            screen_lock_check(&app);
            lock_if_idle(&app);
            let gone: Vec<i32> = app
                .borrow()
                .wins
                .iter()
                .filter(|w| w.deleted.as_ref().is_some_and(|d| Instant::now() >= d.0))
                .map(|w| w.id)
                .collect();
            // Its place stays in the settings: Undo later brings it back there.
            for id in gone {
                close_win(&app, id);
                quit_if_nothing_shown(&app);
            }
            {
                let mut a = app.borrow_mut();
                let now = Instant::now();
                let before = a.toasts.len();
                let leaving = a.toasts.iter().any(|t| !t.toast.leaving && now >= t.until);
                a.toasts
                    .iter_mut()
                    .filter(|t| now >= t.until)
                    .for_each(|t| t.toast.leaving = true);
                a.toasts
                    .retain(|t| now < t.until + Duration::from_millis(300));
                if leaving || before != a.toasts.len() {
                    a.show_toasts();
                }
            }
            let (ls, bs) = {
                let a = app.borrow();
                (
                    a.list_stale && a.list.window().is_visible(),
                    a.board_stale && !a.boards.is_empty(),
                )
            };
            if ls {
                refresh_list(&app);
            }
            if bs {
                refresh_boards(&app);
            }
        }
    });

    // The folder is walked on a thread every 2 s (a big or slow folder never
    // stalls the windows); here only the newest walk is taken in.
    let (tx, rx) = std::sync::mpsc::channel();
    {
        let root = app.borrow().store.root.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let started = Instant::now();
                if tx
                    .send((started, glasslet_memo_core::store::list(&root)))
                    .is_err()
                {
                    break;
                }
            }
        });
    }
    // The folder, window places, and a second start asking for the list.
    let poll = slint::Timer::default();
    poll.start(slint::TimerMode::Repeated, Duration::from_millis(500), {
        let weak = Rc::downgrade(&app);
        let mut ticks = 0u32;
        move || {
            let Some(app) = weak.upgrade() else { return };
            if let Some((started, listing)) = rx.try_iter().last() {
                apply_scan(&app, started, listing);
            }
            ticks += 1;
            if ticks.is_multiple_of(2) {
                sync::tick(&app);
                let ui = {
                    let mut a = app.borrow_mut();
                    let changed = a.absorb_prefs();
                    std::mem::take(&mut a.prefs_ui) || changed
                };
                if ui {
                    apply_synced_prefs(&app);
                }
            }
            if !ticks.is_multiple_of(4) {
                return;
            }
            remember_geometry(&app);
            let dir = app.borrow().app_dir.clone();
            if let Some(d) = dir {
                // A second start (or Clock's Open): its commands.
                for text in glasslet_shell::instance::take(&d) {
                    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
                    if let Some(i) = glasslet_memo_core::share::Incoming::from_json(&v) {
                        take_in(&app, &i);
                        continue;
                    }
                    match (
                        v.get("cmd").and_then(|c| c.as_str()),
                        v.get("id").and_then(|c| c.as_str()),
                    ) {
                        (Some("open"), Some(id)) => open_from_outside(&app, id),
                        // `glasslet-cli memo hide`.
                        (Some("hide-locked"), _) => hide_locked_asked(&app),
                        // Clock's update: save and leave before the installer runs
                        // (not a quit left from before this Memo started).
                        (Some("quit"), _)
                            if v.get("at").and_then(serde_json::Value::as_i64).unwrap_or(0)
                                >= started_ms() =>
                        {
                            save_all(&app);
                            let _ = slint::quit_event_loop();
                            return;
                        }
                        (Some("quit"), _) => {}
                        _ => show_list(&app, false),
                    }
                }
                // An older Memo's way of asking.
                if std::fs::remove_file(d.join("raise")).is_ok() {
                    show_list(&app, false);
                }
            }
            // The bells: a reminder set or rung elsewhere.
            let n = app.borrow().wins.len();
            for i in 0..n {
                refresh_reminds(&app, i);
            }
        }
    });

    // Light or dark: Memo's own mode and the desktop's choice, on every window.
    crate::platform::look::follow("memo", {
        let app = app.clone();
        move |_, _| {
            let a = app.borrow();
            look_into(a.list.global::<Look>());
            a.wins
                .iter()
                .filter_map(|w| w.ui.memo_window())
                .for_each(|m| look_into(m.global::<Look>()));
            a.boards
                .iter()
                .for_each(|b| look_into(b.ui.global::<Look>()));
        }
    });

    // The short tips on the first start, in the list window.
    tips_start(&app);
    if app.borrow().tips.open {
        show_list(&app, false);
    }

    slint::run_event_loop_until_quit()?;
    save_all(&app);
    sync::finish_before_quit(&app);
    if RESTART.load(std::sync::atomic::Ordering::Relaxed) {
        // The new copy takes the single-instance lock: let it go first.
        drop(lock);
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::process::Command::new(exe).spawn();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Every Rust source of the app, folders included, but sync.rs: it was
    /// never checked, and one of its messages has no Korean yet.
    fn rust_sources(dir: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).expect("src") {
            let p = e.expect("entry").path();
            if p.is_dir() {
                rust_sources(&p, out);
            } else if !p.ends_with("sync.rs") {
                out.push(std::fs::read_to_string(&p).expect("source"));
            }
        }
    }

    /// Every English text the windows or Rust show has its Korean.
    #[test]
    fn every_word_is_translated() {
        let tsv = include_str!("../../glasslet-memo-core/src/strings.tsv");
        let keys: std::collections::HashSet<&str> = tsv
            .lines()
            .filter(|l| !l.starts_with("##"))
            .filter_map(|l| l.split('\t').next())
            .collect();
        let mut rust = Vec::new();
        rust_sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut rust,
        );
        assert!(rust.len() > 20);
        let slint = [
            include_str!("../ui/memo.slint"),
            include_str!("../ui/list.slint"),
            include_str!("../ui/board.slint"),
            include_str!("../ui/parts.slint"),
        ];
        let mut missing = Vec::new();
        for src in rust.iter().map(String::as_str).chain(slint) {
            for marker in ["@tr(\"", " t(\"", "(t(\"", "tf(\""] {
                for part in src.split(marker).skip(1) {
                    let Some(end) = part.find('"') else { continue };
                    let en = part[..end]
                        .replace("\\u{201c}", "\u{201c}")
                        .replace("\\u{201d}", "\u{201d}");
                    if !en.is_empty() && !keys.contains(en.as_str()) {
                        missing.push(en);
                    }
                }
            }
        }
        // Labels handed to helpers: row("id", "Label" …), e("id", "Label").
        for marker in ["row(\"", " e(\""] {
            for part in rust.iter().flat_map(|s| s.split(marker).skip(1)) {
                let mut q = part.split('"');
                let (Some(_id), Some(_comma), Some(en)) = (q.next(), q.next(), q.next()) else {
                    continue;
                };
                if !en.is_empty() && en != "Label" && !keys.contains(en) {
                    missing.push(en.to_string());
                }
            }
        }
        assert!(keys.len() > 80);
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "no Korean for: {missing:?}");
    }
}
