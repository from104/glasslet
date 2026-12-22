//! The settings page.

use crate::app::{App, Shared};
use crate::board::refresh_boards;
use crate::list::{list_tint_into, refresh_list};
use crate::lock::bio::{bio_save, set_bio_on_windows};
use crate::lock::password::ask_password;
use crate::look::{LOOK_WORDS, set_language, tint_names, ui_words};
use crate::pages::keep_rows;
use crate::pages::tips::help_text;
use crate::pages::trash::row;
use crate::{SettingRow, UiTxt, autostart};
use crate::{platform, sync};
use glasslet_memo_core::Prefs;
use glasslet_memo_core::i18n::{t, tf};
use glasslet_num::{to_index, to_int};
use slint::{ComponentHandle, SharedString};
use std::time::Instant;

/// The auto-lock's choices, in minutes (0: until Memo quits).
const LOCK_AFTER: [u32; 5] = [1, 5, 15, 60, 0];

fn lock_after_words(m: u32) -> String {
    match m {
        0 => t("When Memo quits").to_string(),
        1 => t("1 minute").to_string(),
        60 => t("1 hour").to_string(),
        n => tf("{} minutes", &[&n.to_string()]),
    }
}

/// Language, how memos show, light or dark.
fn view_rows(p: &Prefs) -> Vec<SettingRow> {
    let lang = match p.lang.as_str() {
        "ko" => 1,
        "en" => 2,
        _ => 0,
    };
    let view = match p.view.as_str() {
        "auto" => 1,
        "source" => 2,
        "render" => 3,
        _ => 0,
    };
    let lang_name = [t("System"), "한국어", "English"][to_index(lang)];
    let view_name = t(["Live", "Auto", "Source", "Rendered"][to_index(view)]);
    vec![
        row("lang", "Language", 2, false, lang_name, &[], 0),
        row("view", "How memos show", 2, false, view_name, &[], 0),
        row(
            "look",
            "Light or dark",
            2,
            false,
            t(LOOK_WORDS[to_int::<usize>(crate::platform::look::current().0.clamp(0, 2))]),
            &[],
            0,
        ),
    ]
}

/// When and how locked memos close.
fn lock_rows(p: &Prefs, bio_on: bool) -> Vec<SettingRow> {
    vec![
        row(
            "lock-after",
            "Locked memos close after",
            2,
            false,
            &lock_after_words(p.lock.after),
            &[],
            0,
        ),
        row(
            "lock-screen",
            "Lock them when the screen locks",
            1,
            p.lock.on_screen_lock,
            "",
            &[],
            0,
        ),
        row(
            "lock-titles",
            "Hide locked memos' titles",
            1,
            p.lock.hide_titles,
            "",
            &[],
            0,
        ),
        row(
            "lock-bio",
            "Open with this phone's lock (fingerprint, PIN)",
            1,
            bio_on,
            "",
            &[],
            0,
        ),
        row(
            "lock-password",
            "Change the lock password…",
            6,
            false,
            "",
            &[],
            0,
        ),
    ]
}

/// The data folder.
fn folder_rows(a: &App) -> Vec<SettingRow> {
    // The folder's last two parts (the row has no room for a whole path).
    let parts: Vec<String> = a
        .store
        .root
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let short = if parts.len() > 2 {
        format!("…/{}", parts[parts.len() - 2..].join("/"))
    } else {
        a.store.root.display().to_string()
    };
    let mut rows = vec![
        row("folder", "Data folder", 5, false, &short, &[], 0),
        row("open-folder", "Open the data folder", 6, false, "", &[], 0),
        row(
            "move-folder",
            "Change the data folder…",
            6,
            false,
            "",
            &[],
            0,
        ),
    ];
    // A chosen folder: the way back to the usual one.
    if !a.prefs.data_dir.is_empty() && std::env::var_os("GLASSLET_MEMO_DIR").is_none() {
        rows.push(row(
            "reset-folder",
            "Back to the default folder…",
            6,
            false,
            "",
            &[],
            0,
        ));
    }
    rows
}

/// Google Drive sync: the Suite's shared block (SUITE-SYNC-DESIGN §8), then
/// the memos part (phones too since 0.4.3, 기현님 2026-12-17).
fn sync_rows(a: &App) -> Vec<SettingRow> {
    let (lang, now) = (
        glasslet_memo_core::i18n::lang(),
        glasslet_shell::time::now_ms(),
    );
    let ss = &a.settings_sync;
    let sync_row = |r: glasslet_settings_sync::panel::Row| {
        row(&r.id, &r.label, r.kind_code(), r.on, &r.value, &[], 0)
    };
    let mut rows: Vec<SettingRow> = ss
        .head(lang, now, a.sync.auth)
        .into_iter()
        .map(sync_row)
        .collect();
    if ss.panel.available() || ss.panel.signed_in() {
        // (The shared block's words, the same in every app.)
        let (part, part_status) = (
            glasslet_settings_sync::panel::word(lang, "Sync memos"),
            glasslet_settings_sync::panel::word(lang, "Memos"),
        );
        let ids = ["sync-memos", "sync-memos-status"];
        rows.push(row(ids[0], &part, 1, a.sync.memos, "", &[], 0));
        rows.push(row(
            ids[1],
            &part_status,
            5,
            false,
            &sync::summary(&a.sync),
            &[],
            0,
        ));
    }
    rows.extend(ss.tail(lang).into_iter().map(sync_row));
    rows
}

/// The rows that mean nothing here now go.
fn drop_rows(a: &App, rows: &mut Vec<SettingRow>) {
    // No lock set up yet: no password to change, nothing to keep.
    if a.store.a_locked_text().is_none() && !a.store.vault.is_open() {
        rows.retain(|r| r.id != "lock-password" && r.id != "lock-bio");
    }
    // The phone's own lock: only a phone that has one set up.
    if !platform::MOBILE || (!a.bio.on && platform::bio("available", "").as_deref() != Some("1")) {
        rows.retain(|r| r.id != "lock-bio");
    }
    // A folder dialog only where the system has one (else the CLI).
    if !cfg!(any(target_os = "linux", windows)) {
        rows.retain(|r| r.id != "move-folder");
    }
    // A phone: no login start, the folder is the app's own, and the first
    // builds keep memos on the phone only (기현님 2026-12-04).
    if platform::MOBILE {
        rows.retain(|r| {
            !matches!(
                r.id.as_str(),
                "autostart" | "folder" | "open-folder" | "move-folder" | "reset-folder"
            )
        });
    }
    // Start at login does nothing on macOS yet: no row for it there.
    if cfg!(target_os = "macos") {
        rows.retain(|r| r.id != "autostart");
    }
}

pub fn refresh_settings(app: &Shared) {
    let a = app.borrow();
    let p = &a.prefs;
    let mut rows = view_rows(p);
    rows.push(row("", "", 0, false, "", &[], 0));
    rows.push(row(
        "autostart",
        "Start at login",
        1,
        p.general.autostart,
        "",
        &[],
        0,
    ));
    rows.push(row("motion", "Animations", 1, p.motion, "", &[], 0));
    rows.extend(lock_rows(p, a.bio.on));
    rows.push(row("", "", 0, false, "", &[], 0));
    rows.extend(folder_rows(&a));
    rows.extend(sync_rows(&a));
    drop_rows(&a, &mut rows);
    // Slint's royalty-free license: "Made with Slint" where the app tells about itself.
    rows.push(SettingRow {
        id: "made-with".into(),
        kind: 10,
        value: concat!("Glasslet Memo ", env!("CARGO_PKG_VERSION")).into(),
        ..Default::default()
    });
    if let Some(m) = keep_rows(&a.list.get_settings(), rows) {
        a.list.set_settings(m);
    }
}

/// The choice after the one set, of a select row; None for other rows.
fn next_choice(a: &App, key: &str) -> Option<usize> {
    match key {
        "lang" => Some(
            (["", "ko", "en"]
                .iter()
                .position(|l| *l == a.prefs.lang)
                .unwrap_or(0)
                + 1)
                % 3,
        ),
        "view" => Some(
            (["live", "auto", "source", "render"]
                .iter()
                .position(|v| *v == a.prefs.view)
                .unwrap_or(0)
                + 1)
                % 4,
        ),
        "look" => Some(to_int::<usize>(crate::platform::look::next(
            crate::platform::look::current().0,
        ))),
        "lock-after" => Some(
            (LOCK_AFTER
                .iter()
                .position(|m| *m == a.prefs.lock.after)
                .unwrap_or(1)
                + 1)
                % LOCK_AFTER.len(),
        ),
        _ => None,
    }
}

/// The language, in every window at once.
fn set_lang_pref(a: &mut App, i: usize) {
    a.prefs.lang = ["", "ko", "en"][i.min(2)].into();
    set_language(&a.prefs.lang.clone());
    ui_words(&a.list.global::<UiTxt>());
    a.list.set_tint_names(tint_names());
    a.wins.iter().for_each(|w| {
        if let Some(m) = w.ui.memo_window() {
            ui_words(&m.global::<UiTxt>());
        }
        w.ui.set_tint_names(tint_names());
    });
    for b in &a.boards {
        ui_words(&b.ui.global::<UiTxt>());
        b.ui.set_tint_names(tint_names());
    }
}

/// How memos show, in every window at once.
fn set_view_pref(a: &mut App, i: usize) {
    a.prefs.view = ["live", "auto", "source", "render"][i.min(3)].into();
    let v: SharedString = a.prefs.view.clone().into();
    // Each window shows the chosen view at once.
    let render = a.prefs.view == "render" || a.prefs.view == "live";
    a.wins.iter().for_each(|w| {
        w.ui.set_view_mode(v.clone());
        w.ui.set_rendered(render);
    });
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
        return sync::press(app, id);
    }
    let (key, idx) = id
        .split_once(':')
        .map_or((id, None), |(k, i)| (k, i.parse::<usize>().ok()));
    // A select row cycles on each press.
    let idx = idx.or_else(|| next_choice(&app.borrow(), key));
    {
        let mut a = app.borrow_mut();
        match (key, idx) {
            ("lang", Some(i)) => set_lang_pref(&mut a, i),
            ("look", Some(i)) => crate::platform::look::set_mode(to_int::<i32>(i.min(2))),
            ("view", Some(i)) => set_view_pref(&mut a, i),
            ("autostart", _) => {
                a.prefs.general.autostart = !a.prefs.general.autostart;
                if !a.scratch {
                    autostart::set(a.prefs.general.autostart);
                }
            }
            ("motion", _) => {
                a.prefs.motion = !a.prefs.motion;
                let m = a.prefs.motion;
                a.list.set_motion(m);
                glasslet_shell::shown::set_animations(m);
                a.wins.iter().for_each(|w| w.ui.set_motion(m));
                a.boards.iter().for_each(|b| b.ui.set_motion(m));
            }
            ("lock-after", Some(i)) => {
                a.prefs.lock.after = LOCK_AFTER[i.min(LOCK_AFTER.len() - 1)];
                a.lock.used = Instant::now();
            }
            ("lock-screen", _) => a.prefs.lock.on_screen_lock = !a.prefs.lock.on_screen_lock,
            ("lock-titles", _) => {
                // A change on disk first (another PC, the CLI): the save
                // after this must not take this choice back.
                if a.absorb_prefs() {
                    a.stale.prefs = true;
                }
                let hide = !a.prefs.lock.hide_titles;
                a.set_hide_titles(hide);
            }
            ("lock-password", _) => {
                drop(a);
                ask_password(app, "change");
                return;
            }
            ("lock-bio", _) => {
                if a.bio.on {
                    let _ = platform::bio("forget", "");
                    a.bio.on = false;
                    drop(a);
                    set_bio_on_windows(app);
                    refresh_settings(app);
                } else {
                    drop(a);
                    bio_save(app);
                }
                return;
            }
            ("open-folder", _) => crate::platform::open_url(&a.store.root.display().to_string()),
            (
                "sync-account" | "sync-settings" | "sync-memos" | "sync-now" | "move-folder"
                | "folder" | "reset-folder",
                _,
            ) => {
                drop(a);
                match key {
                    "sync-account" | "sync-settings" => sync::press(app, key),
                    "sync-memos" => sync::toggle(app),
                    "sync-now" => sync::start(app, true, false),
                    "reset-folder" => sync::reset_folder(app),
                    _ => sync::pick_folder_start(app),
                }
                return;
            }
            _ => return,
        }
        a.save_prefs();
        a.stale.list = true;
    }
    refresh_settings(app);
    if key == "lang" {
        refresh_list(app);
        // An open board shows its words in the new language too.
        refresh_boards(app);
        if app.borrow().list.get_page() == "help" {
            app.borrow().list.set_help_text(help_text().into());
        }
    }
}

/// Show settings another PC changed (through the sync): language, view,
/// animations, the list's tint.
pub fn apply_synced_prefs(app: &Shared) {
    {
        let a = app.borrow();
        set_language(&a.prefs.lang.clone());
        ui_words(&a.list.global::<UiTxt>());
        a.list.set_tint_names(tint_names());
        let v: SharedString = a.prefs.view.clone().into();
        let render = a.prefs.view == "render" || a.prefs.view == "live";
        let m = a.prefs.motion;
        a.list.set_motion(m);
        glasslet_shell::shown::set_animations(m);
        for w in &a.wins {
            if let Some(m) = w.ui.memo_window() {
                ui_words(&m.global::<UiTxt>());
            }
            w.ui.set_tint_names(tint_names());
            w.ui.set_view_mode(v.clone());
            w.ui.set_rendered(render);
            w.ui.set_motion(m);
        }
        for b in &a.boards {
            ui_words(&b.ui.global::<UiTxt>());
            b.ui.set_tint_names(tint_names());
            b.ui.set_motion(m);
        }
        list_tint_into(&a);
    }
    app.borrow_mut().stale.list = true;
    refresh_settings(app);
    refresh_boards(app);
}
