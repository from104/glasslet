//! Clock looks for a new Glasslet release for the whole Suite: once a day
//! from the beat, or now from the settings page (docs/PACKAGING-PLAN.md §5).
//! The network runs on a thread; its answer waits in `Upd::mail` until the
//! next beat picks it up on the UI thread.

use crate::*;
use glasslet_clock_core::i18n::tf;
use glasslet_shell::update::{self as up, Format, Release, Started};
use std::sync::{Arc, Mutex};

enum Mail {
    /// The check's answer; `manual` when the person asked.
    Checked {
        manual: bool,
        result: Result<Option<Release>, String>,
    },
    Downloaded(Result<std::path::PathBuf, String>),
    Installed(Result<(), String>),
}

#[derive(Default)]
pub struct Upd {
    mail: Arc<Mutex<Vec<Mail>>>,
    /// The release offered in the dialog.
    offer: Option<Release>,
    busy: bool,
    /// Steady ms of the next look at the daily stamp (0: not yet planned).
    next: i64,
}

/// After a start, wait this long (the network may not be up at login).
const FIRST_MS: i64 = 2 * 60 * 1000;
/// After a check that failed.
const RETRY_MS: i64 = 60 * 60 * 1000;
/// How often to look at the daily stamp otherwise.
const LOOK_MS: i64 = 10 * 60 * 1000;

fn post(mail: &Arc<Mutex<Vec<Mail>>>, m: Mail) {
    if let Ok(mut v) = mail.lock() {
        v.push(m);
    }
}

/// From the beat: a daily check when it is due and allowed.
pub fn beat(app: &Shared) {
    let mail: Vec<Mail> = {
        let a = app.borrow();
        a.upd
            .mail
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default()
    };
    for m in mail {
        receive(app, m);
    }
    let (on, busy, state, now) = {
        let a = app.borrow();
        (
            a.settings.app.update_check,
            a.upd.busy,
            a.paths.state.clone(),
            a.steady(),
        )
    };
    if !on || busy || !up::may_check() {
        return;
    }
    let next = app.borrow().upd.next;
    if next == 0 {
        app.borrow_mut().upd.next = now + FIRST_MS;
        return;
    }
    if now < next {
        return;
    }
    app.borrow_mut().upd.next = now + LOOK_MS;
    if up::due(&state, glasslet_shell::time::now_ms()) {
        check(app, false);
    }
}

/// Look now (`manual`: the settings page's button, which answers even when
/// there is nothing new).
pub fn check(app: &Shared, manual: bool) {
    if manual && !up::may_check() {
        app.borrow_mut().toast(
            t("Updates are not checked in a test run or a development build"),
            0,
            "",
        );
        return;
    }
    let mut a = app.borrow_mut();
    if a.upd.busy {
        return;
    }
    a.upd.busy = true;
    if manual {
        a.toast(t("Looking for a new version…"), 0, "");
    }
    let mail = a.upd.mail.clone();
    std::thread::spawn(move || {
        let result = up::check(up::format());
        post(&mail, Mail::Checked { manual, result });
    });
}

fn receive(app: &Shared, m: Mail) {
    match m {
        Mail::Checked { manual, result } => {
            {
                let mut a = app.borrow_mut();
                a.upd.busy = false;
                let state = a.paths.state.clone();
                if result.is_ok() {
                    up::mark_checked(&state, glasslet_shell::time::now_ms());
                } else {
                    a.upd.next = a.steady() + RETRY_MS;
                }
            }
            let skipped = up::skipped(&app.borrow().paths.state);
            match result {
                // The daily check leaves a version the person said no to.
                Ok(Some(r)) if !manual && skipped.as_deref() == Some(r.version.as_str()) => {}
                Ok(Some(r)) => offer(app, r),
                Ok(None) if manual => app.borrow_mut().toast(
                    &tf("Glasslet {} is the newest", &[up::current()]),
                    0,
                    "",
                ),
                Err(e) if manual => {
                    app.borrow_mut()
                        .toast(&tf("Could not look for updates: {}", &[&e]), 1, "");
                }
                _ => {}
            }
        }
        Mail::Downloaded(Ok(file)) => install(app, &file),
        Mail::Downloaded(Err(e)) | Mail::Installed(Err(e)) => {
            let mut a = app.borrow_mut();
            a.upd.busy = false;
            a.toast(&tf("The update failed: {}", &[&e]), 1, "");
        }
        Mail::Installed(Ok(())) => {
            app.borrow_mut()
                .toast(t("Glasslet is updated. Clock starts again."), 0, "");
            restart(app);
        }
    }
}

/// Ask in Clock's own window (Windows has no notification buttons here).
fn offer(app: &Shared, r: Release) {
    let format = up::format();
    let mut text = r.notes.clone();
    if !text.is_empty() {
        text.push_str("\n\n");
    }
    let file = up::asset_name(format, &r.version).unwrap_or_default();
    if format == Format::Msi {
        text.push_str(t("Install it now? Calc and Memo close and open again."));
    } else if format.installs() {
        text.push_str(t(
            "Install it now? Clock starts again; open Calc and Memo again to use the new version.",
        ));
    } else if let Some(cmd) = up::manual_command(format, &file) {
        text.push_str(&tf(
            "Download {} from the release page, then run: {}",
            &[&file, &cmd],
        ));
        text.push_str("\n\n");
        text.push_str(t("Open the release page?"));
    } else {
        text.push_str(t("Open the release page?"));
    }
    text.push('\n');
    text.push_str(t(
        "No: this version is not offered again (Settings can still look).",
    ));
    show(app, None);
    let mut a = app.borrow_mut();
    a.confirm = "update".into();
    a.ui.set_confirm_title(tf("Glasslet {} is out", &[&r.version]).into());
    a.ui.set_confirm_text(text.into());
    a.ui.set_confirm_yes(false);
    a.ui.set_confirm_danger(false);
    a.ui.set_confirm_id("update".into());
    a.upd.offer = Some(r);
}

/// No in the dialog: not this version again (the settings button still finds it).
pub fn decline(app: &Shared) {
    let Some(r) = app.borrow_mut().upd.offer.take() else {
        return;
    };
    up::skip(&app.borrow().paths.state, &r.version);
}

/// Yes in the dialog.
pub fn accept(app: &Shared) {
    let Some(r) = app.borrow_mut().upd.offer.take() else {
        return;
    };
    let format = up::format();
    if !format.installs() || !up::allowed() {
        // A test run opens nothing on the person's desktop.
        if !app.borrow().place.scratch {
            crate::platform::open_url(&r.page);
        }
        return;
    }
    let mut a = app.borrow_mut();
    a.upd.busy = true;
    a.toast(t("Downloading the update…"), 0, "");
    let mail = a.upd.mail.clone();
    let dir = a.paths.state.join("update");
    std::thread::spawn(move || {
        let r = up::download(&r, &dir);
        post(&mail, Mail::Downloaded(r));
    });
}

fn install(app: &Shared, file: &std::path::Path) {
    let mail = app.borrow().upd.mail.clone();
    let memo = glasslet_shell::paths::config_root().map(|r| r.join("memo"));
    let done = move |r| post(&mail, Mail::Installed(r));
    match up::install(up::format(), file, memo.as_deref(), done) {
        // The MSI's script starts Clock again after it.
        Ok(Started::Msi) => quit(app),
        Ok(Started::Package) => app.borrow_mut().toast(t("Installing the update…"), 0, ""),
        Err(e) => {
            let mut a = app.borrow_mut();
            a.upd.busy = false;
            a.toast(&tf("The update failed: {}", &[&e]), 1, "");
        }
    }
}

/// After a deb or rpm update: start the new Clock and leave. The new one
/// waits a moment for this one's lock.
fn restart(app: &Shared) {
    if up::format() == Format::Other {
        return;
    }
    #[cfg(unix)]
    {
        let exe = std::env::current_exe().ok();
        // The path stays; the package replaced the file behind it.
        let exe = exe.map(|e| {
            e.to_string_lossy()
                .trim_end_matches(" (deleted)")
                .to_string()
        });
        if let Some(exe) = exe {
            let _ = std::process::Command::new("sh")
                .arg("-c")
                .arg("sleep 2; exec \"$0\" --background")
                .arg(exe)
                .spawn();
        }
    }
    quit(app);
}
