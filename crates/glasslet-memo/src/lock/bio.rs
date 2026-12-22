//! The phone's own lock in place of the password (MEMO-LOCK-DESIGN §9.5).

use crate::app::Shared;
use crate::lock::password::ask_password;
use crate::lock::{lock_do, lock_strays, reveal_locked};
use crate::memo::window::ready_to_type;
use crate::pages::settings::refresh_settings;
use crate::platform;
use glasslet_memo_core::i18n::t;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The phone's own lock (fingerprint, PIN) opens the lock: its prompt now,
/// for window `id` hiding a locked memo.
pub fn bio_offer(app: &Shared, id: i32) {
    // Only a window that hides a locked memo (lock stage 1).
    let go = {
        let a = app.borrow();
        a.bio.on
            && a.bio.wait.is_none()
            && a.win(id)
                .is_some_and(|i| a.wins[i].ui.get_lock_stage() == 1)
    };
    if !go {
        return;
    }
    if platform::bio("open", t("Open locked memos")).is_none() {
        return;
    }
    app.borrow_mut().bio.wait = Some(("open", id));
    bio_poll(app);
}

/// Keep the open keys behind the phone's own lock (the setting turned on).
pub fn bio_save(app: &Shared) {
    let keys = {
        let a = app.borrow();
        if a.bio.wait.is_some() {
            return;
        }
        a.store.vault.export_keys()
    };
    // Shut: the password first, then this again (pw_go).
    if keys.is_empty() {
        ask_password(app, "bio:");
        return;
    }
    if !platform::bio_save(&keys, t("Open locked memos with this phone's lock")) {
        app.borrow_mut().toast(
            t("Could not keep the keys behind this phone's lock."),
            1,
            "",
        );
        return;
    }
    app.borrow_mut().bio.wait = Some(("save", 0));
    bio_poll(app);
}

/// Wait for the phone's prompt to answer (LockBio.take).
fn bio_poll(app: &Shared) {
    let weak = Rc::downgrade(app);
    app.borrow().bio.timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(150),
        move || {
            let Some(app) = weak.upgrade() else { return };
            // A failed call ends the wait as a cancel would.
            let r = platform::bio("take", "").unwrap_or_else(|| "err:".into());
            if r.is_empty() {
                return;
            }
            app.borrow().bio.timer.stop();
            let wait = app.borrow_mut().bio.wait.take();
            bio_answer(&app, wait, &r);
        },
    );
}

fn bio_answer(app: &Shared, wait: Option<(&'static str, i32)>, r: &str) {
    use glasslet_memo_core::lock::Vault;
    let Some((what, id)) = wait else { return };
    if r == "gone" {
        app.borrow_mut().bio.on = false;
        set_bio_on_windows(app);
        app.borrow_mut().toast(
            t("This phone's lock can no longer open locked memos (the screen lock was removed, or its key is damaged). Open them with the password, then turn it on again in settings."),
            1,
            "",
        );
        refresh_settings(app);
        return;
    }
    if what == "save" {
        let on = r == "saved";
        app.borrow_mut().bio.on = on;
        set_bio_on_windows(app);
        app.borrow_mut().toast(
            t(if on {
                "Locked memos now open with this phone's lock too."
            } else {
                "Could not keep the keys behind this phone's lock."
            }),
            i32::from(!on),
            "",
        );
        refresh_settings(app);
        return;
    }
    // "open": the keys, or a cancel (the password field stays).
    if r != "ok" {
        return;
    }
    let Some(bytes) = platform::bio_keys() else {
        return;
    };
    let opened = {
        let mut a = app.borrow_mut();
        let texts: Vec<String> = a
            .store
            .memos
            .iter()
            .filter(|m| m.locked)
            .map(|m| m.text.clone())
            .collect();
        match Vault::import_keys(&bytes, texts.iter().map(String::as_str)) {
            Ok(v) => {
                a.store.vault.absorb(v);
                a.lock.used = Instant::now();
                true
            }
            Err(_) => false,
        }
    };
    // Kept keys that open no locked memo (all were unlocked and the lock
    // set up anew): they go, and the password opens.
    if !opened {
        let _ = platform::bio("forget", "");
        app.borrow_mut().bio.on = false;
        set_bio_on_windows(app);
        app.borrow_mut().toast(
            t("This phone's lock no longer matches the locked memos. Open them with the password, then turn it on again in settings."),
            1,
            "",
        );
        refresh_settings(app);
        return;
    }
    reveal_locked(app);
    lock_strays(app);
    let ui = app
        .borrow()
        .win(id)
        .map(|i| app.borrow().wins[i].ui.clone_strong());
    // A plain memo being locked (lock_start) leaves its panel; a locked
    // one left the panel in reveal_locked if its key opened, else stays.
    if let Some(ui) = ui.as_ref().filter(|u| !u.get_locked()) {
        ui.set_lock_can_cancel(false);
        ui.set_lock_stage(0);
    }
    let ask = app.borrow_mut().lock.ask.take();
    if let Some((wid, lock)) = ask {
        lock_do(app, wid, lock);
    }
    if let Some(ui) = ui {
        ready_to_type(&ui);
    }
}

pub fn set_bio_on_windows(app: &Shared) {
    let a = app.borrow();
    for w in &a.wins {
        w.ui.set_lock_bio(a.bio.on);
    }
}
