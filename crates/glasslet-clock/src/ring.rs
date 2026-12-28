//! Ringing (CLOCK-DESIGN §3.5): the window over everything, the sound, the
//! desktop notification, snooze and dismiss, missed alarms, and the other
//! apps' reminders with their acks.

use crate::*;
use glasslet_clock_core::{fmt, i18n::tf};
use slint::Model;

/// Ten minutes without an answer: it stops by itself.
const RING_FOR: Duration = Duration::from_secs(600);
/// Keys reach the ringing window only after this (a key meant elsewhere).
const KEY_GUARD: Duration = Duration::from_millis(700);

#[derive(Clone, Debug)]
pub struct Ringing {
    /// The ack key (`source:id@at`).
    pub key: String,
    /// "clock", "timer", "memo", "day", "todo".
    pub source: String,
    pub id: String,
    pub title: String,
    pub note: String,
    pub open: Option<reminders::Open>,
    /// When it was due (ms).
    pub at: i64,
    pub late: i64,
    pub sound: String,
    pub snooze: u32,
}

fn add(app: &Shared, r: Ringing) {
    let now = glasslet_shell::time::now_ms();
    {
        let mut a = app.borrow_mut();
        if a.ringing.iter().any(|x| x.key == r.key) {
            return;
        }
        // Quiet for a while (`snooze-all`): note it, do not ring.
        if a.state.quiet_until.is_some_and(|u| u > now) {
            store::log(&a.paths, "quiet", &r.key, &r.title, now);
            return;
        }
        store::log(&a.paths, "rang", &r.key, &r.title, now);
        if !a.place.scratch {
            let tx = a.notes.0.clone();
            let when = zone::parts(r.at, &zone::zone(""));
            crate::platform::desktop::notify(
                "Glasslet Clock",
                APP_ID,
                &r.title,
                &fmt::clock(when.h, when.m, a.settings.h24, a.lang),
                &[("snooze", t("Snooze")), ("dismiss", t("Dismiss"))],
                &r.key,
                Some(tx),
            );
        }
        a.ringing.push(r);
        a.ringing.sort_by_key(|x| x.at);
        if a.ring_since.is_none() {
            a.ring_since = Some(Instant::now());
        }
        // One sound for all: the newest's.
        let (dir, vol) = (a.paths.state.clone(), a.settings.volume);
        let sound = a
            .ringing
            .last()
            .map(|x| {
                if x.sound.is_empty() {
                    a.settings.sound.clone()
                } else {
                    x.sound.clone()
                }
            })
            .unwrap_or_default();
        a.player.start(&dir, &sound, vol);
    }
    show_ring(app);
}

/// An alarm came due (or was missed).
pub fn alarm_fired(app: &Shared, f: Fire, now: i64) {
    let (id, at, late, missed) = match f {
        Fire::Ring { id, at, late } => (id, at, late, false),
        Fire::Missed { id, at } => (id, at, 0, true),
    };
    let al = {
        let mut a = app.borrow_mut();
        let Some(al) = a.alarms.get(&id).cloned() else {
            return;
        };
        // A one-time alarm switches off once it rang; a skipped date that
        // passed is forgotten.
        let mut changed = false;
        if let Some(x) = a.alarms.get_mut(&id) {
            if x.rule.is_none() {
                x.on = false;
                changed = true;
            }
            if x.skip_next.is_some_and(|d| d < view::today()) {
                x.skip_next = None;
                changed = true;
            }
        }
        if changed {
            a.save_alarms();
        }
        al
    };
    let key = reminders::ack_key("clock", &al.id, &reminders::rfc3339_local(at));
    let title = if al.label.is_empty() {
        t("Alarm").to_string()
    } else {
        al.label.clone()
    };
    if missed {
        let mut a = app.borrow_mut();
        store::log(&a.paths, "missed", &key, &title, now);
        let p = zone::parts(at, &zone::zone(&al.tz));
        let msg = tf(
            "Missed alarm: {} {}",
            &[&fmt::clock(p.h, p.m, a.settings.h24, a.lang), &title],
        );
        a.toast(&msg, 1, "");
        if !a.place.scratch {
            crate::platform::desktop::notify(
                "Glasslet Clock",
                APP_ID,
                t("Missed alarm"),
                &msg,
                &[],
                &key,
                None,
            );
        }
        drop(a);
        view::refresh_alarms(app);
        return;
    }
    let note = al.memo.as_ref().map(|m| first_line(m)).unwrap_or_default();
    add(
        app,
        Ringing {
            key,
            source: "clock".into(),
            id: al.id.clone(),
            title,
            note,
            open: al.memo.as_ref().map(|m| reminders::Open {
                app: "memo".into(),
                id: m.clone(),
            }),
            at,
            late,
            sound: al.sound.clone(),
            snooze: al.snooze,
        },
    );
    view::refresh_alarms(app);
}

/// The first words of a memo (shown when it rings).
fn first_line(id: &str) -> String {
    let root = glasslet_memo_core::data_root_saved();
    std::fs::read_to_string(root.join(id))
        .ok()
        .and_then(|t| {
            t.lines()
                .map(|l| l.trim().trim_start_matches('#').trim())
                .find(|l| !l.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default()
}

/// Other apps' reminders whose time came (each ringing once per PC: acks).
pub fn others_due(app: &Shared, now: i64) {
    let due: Vec<Ringing> = {
        let a = app.borrow();
        if !a.settings.pc.ring_here {
            return;
        }
        let window = i64::from(a.settings.late_min) * 60_000;
        a.others
            .iter()
            .filter_map(|o| {
                let at = if o.at <= now { o.at } else { return None };
                let key = reminders::ack_key(&o.source, &o.item.id, &o.item.at);
                if a.acks.iter().any(|k| k.key == key)
                    || a.state.snoozes.iter().any(|s| s.key == key)
                {
                    return None;
                }
                Some((o, at, key))
            })
            .map(|(o, at, key)| Ringing {
                key,
                source: o.source.clone(),
                id: o.item.id.clone(),
                title: if o.item.title.is_empty() {
                    o.item.id.clone()
                } else {
                    o.item.title.clone()
                },
                note: o.item.note.clone(),
                open: o.item.open.clone().filter(reminders::valid_open),
                at,
                late: if now - at > window { -1 } else { now - at },
                sound: String::new(),
                snooze: 0,
            })
            .collect()
    };
    for r in due {
        if r.late < 0 {
            // Too late to ring: a missed note, and it will not come back.
            let mut a = app.borrow_mut();
            a.ack(&r.key, "missed", None);
            store::log(&a.paths, "missed", &r.key, &r.title, now);
            let msg = tf("Missed reminder: {}", &[&r.title]);
            a.toast(&msg, 1, "");
            continue;
        }
        add(app, r);
    }
}

pub fn snoozes_due(app: &Shared, now: i64) {
    let due: Vec<Snooze> = {
        let mut a = app.borrow_mut();
        let (due, keep): (Vec<Snooze>, Vec<Snooze>) = std::mem::take(&mut a.state.snoozes)
            .into_iter()
            .partition(|s| s.until <= now);
        a.state.snoozes = keep;
        if !due.is_empty() {
            a.state_dirty = true;
        }
        due
    };
    for s in due {
        let (sound, snooze) = {
            let a = app.borrow();
            a.alarms
                .get(&s.id)
                .filter(|_| s.source == "clock")
                .map(|al| (al.sound.clone(), al.snooze))
                .unwrap_or_default()
        };
        add(
            app,
            Ringing {
                key: s.key,
                source: s.source,
                id: s.id,
                title: s.title,
                note: s.note,
                open: s.open,
                at: s.until,
                late: 0,
                sound,
                snooze,
            },
        );
    }
}

pub fn timer_ended(app: &Shared, tm: &Timer, now: i64) {
    let title = if tm.label.is_empty() {
        t("Timer").to_string()
    } else {
        tm.label.clone()
    };
    let at = tm.done_at.unwrap_or(now);
    add(
        app,
        Ringing {
            key: format!("timer:{}@{at}", tm.id),
            source: "timer".into(),
            id: tm.id.clone(),
            title,
            note: if tm.repeat {
                t("It starts again by itself.").into()
            } else {
                String::new()
            },
            open: tm.link.clone(),
            at,
            late: 0,
            sound: String::new(),
            snooze: 0,
        },
    );
    view::refresh_timers(app);
}

/// Snooze one: a timer gets a few more minutes, the rest ring again.
fn snooze(a: &mut App, r: &Ringing, now: i64) {
    let mins = if r.snooze == 0 {
        a.settings.snooze
    } else {
        r.snooze
    };
    let until = now + i64::from(mins) * 60_000;
    if r.source == "timer" {
        // A timer snoozes as "a few more minutes".
        let steady = a.steady();
        if let Some(tm) = a.state.timers.iter_mut().find(|x| x.id == r.id) {
            tm.add(i64::from(mins) * 60_000, steady);
        }
    } else {
        a.state.snoozes.push(Snooze {
            key: r.key.clone(),
            source: r.source.clone(),
            id: r.id.clone(),
            title: r.title.clone(),
            note: r.note.clone(),
            open: r.open.clone(),
            until,
        });
        if r.source != "clock" {
            a.ack(&r.key, "snoozed", Some(until));
        }
    }
    a.state_dirty = true;
    store::log(&a.paths, "snoozed", &r.key, &r.title, now);
    let msg = tf("Again in {} min", &[&mins.to_string()]);
    a.toast(&msg, 0, "");
}

/// Snooze, dismiss, open, done, dismiss-all; `key` "" = the first.
pub fn act(app: &Shared, what: &str, key: &str) {
    let now = glasslet_shell::time::now_ms();
    if what == "dismiss-all" {
        let keys: Vec<String> = app.borrow().ringing.iter().map(|r| r.key.clone()).collect();
        for k in keys {
            act(app, "dismiss", &k);
        }
        return;
    }
    let r = {
        let mut a = app.borrow_mut();
        let i = if key.is_empty() {
            (!a.ringing.is_empty()).then_some(0)
        } else {
            a.ringing.iter().position(|r| r.key == key)
        };
        let Some(i) = i else { return };
        a.ringing.remove(i)
    };
    // Answered here: its desktop notification goes too.
    crate::platform::desktop::close(&r.key);
    let mut todo_done: Option<(String, Option<String>)> = None;
    {
        let mut a = app.borrow_mut();
        match what {
            "snooze" => {
                snooze(&mut a, &r, now);
            }
            "done" => {
                if r.source != "clock" && r.source != "timer" {
                    a.ack(&r.key, "done", None);
                }
                store::log(&a.paths, "done", &r.key, &r.title, now);
                // A Todo reminder or a focus timer on a task: finished below,
                // through Todo's core, once this borrow is let go.
                if let Some(o) = &r.open
                    && o.app == "todo"
                {
                    todo_done = Some((o.id.clone(), (r.source == "todo").then(|| r.key.clone())));
                }
            }
            "auto" => {
                if r.source != "clock" && r.source != "timer" {
                    a.ack(&r.key, "missed", None);
                }
                store::log(&a.paths, "auto-stopped", &r.key, &r.title, now);
                let msg = tf("No answer: stopped {}", &[&r.title]);
                a.toast(&msg, 1, "");
            }
            _ => {
                if r.source != "clock" && r.source != "timer" {
                    a.ack(&r.key, "dismissed", None);
                }
                store::log(&a.paths, "dismissed", &r.key, &r.title, now);
            }
        }
        if what == "open"
            && let Some(o) = &r.open
            && !reminders::open(o)
        {
            a.toast(t("Could not open it"), 1, "");
        }
        if r.source == "timer" && what != "snooze" {
            // A finished one-time timer leaves the list when dismissed.
            if let Some(i) = a
                .state
                .timers
                .iter()
                .position(|x| x.id == r.id && !x.repeat && !x.running())
            {
                a.state.timers.remove(i);
            }
            a.state_dirty = true;
        }
        if a.ringing.is_empty() {
            a.player.stop();
            a.ring_since = None;
        }
    }
    if let Some((id, key)) = todo_done {
        crate::todo_done(app, &id, key.as_deref(), now);
    }
    show_ring(app);
    view::refresh_alarms(app);
    view::refresh_timers(app);
}

/// Dismiss what rang up to `at` (a phone's alarm notice, dismissed there).
#[cfg(target_os = "android")]
pub fn dismiss_until(app: &Shared, at: i64) {
    let keys: Vec<String> = app
        .borrow()
        .ringing
        .iter()
        .filter(|r| r.at <= at)
        .map(|r| r.key.clone())
        .collect();
    for k in keys {
        act(app, "dismiss", &k);
    }
}

/// A phone: the ring fills the one window (its size is known only once the
/// app's surface is up, maybe after the ring started).
fn fit_phone(r: &RingWindow) {
    if !crate::platform::MOBILE {
        return;
    }
    let w = r.window();
    let s = w.size().to_logical(w.scale_factor());
    if s.width > 0.0
        && s.height > 0.0
        && (s.width.to_bits() != r.get_phone_width().to_bits()
            || s.height.to_bits() != r.get_phone_height().to_bits())
    {
        r.set_phone_width(s.width);
        r.set_phone_height(s.height);
    }
}

/// Once a second: the sound's next round, the ten-minute stop.
pub fn beat(app: &Shared) {
    if let Some(r) = app.borrow().ring_ui.as_ref() {
        fit_phone(r);
    }
    let stop = {
        let mut a = app.borrow_mut();
        a.player.tick();
        a.ring_since.is_some_and(|s| s.elapsed() >= RING_FOR)
    };
    if stop {
        let keys: Vec<String> = app.borrow().ringing.iter().map(|r| r.key.clone()).collect();
        for k in keys {
            act(app, "auto", &k);
        }
    }
}

/// Show, update or hide the ringing window.
fn show_ring(app: &Shared) {
    let empty = app.borrow().ringing.is_empty();
    if empty {
        let r = app.borrow_mut().ring_ui.take();
        if let Some(r) = r {
            // A phone has one window: the clock comes back in its place.
            if crate::platform::MOBILE {
                let ui = app.borrow().ui.clone_strong();
                let _ = ui.show();
            }
            let _ = r.hide();
            // Without a focused item Back would leave the app from any page.
            if crate::platform::MOBILE {
                let ui = app.borrow().ui.clone_strong();
                ui.invoke_focus_keys();
            }
        }
        return;
    }
    let made = app.borrow().ring_ui.is_some();
    if !made {
        let Ok(r) = RingWindow::new() else { return };
        r.set_mobile(crate::platform::MOBILE);
        fit_phone(&r);
        ui_words(&r.global::<UiTxt>());
        look_into(&r.global::<Look>());
        let all: Vec<Tint> = r.global::<Tints>().get_all().iter().collect();
        // The design's amber is the Suite's autumn (six tints, UX §4).
        r.set_tint(view::tint_named(&all, "autumn"));
        r.set_motion(app.borrow().settings.motion);
        let w = Rc::downgrade(app);
        r.on_act({
            let w = w.clone();
            move |what, key| {
                if let Some(app) = w.upgrade() {
                    act(&app, &what, &key);
                }
            }
        });
        r.on_key({
            let w = w.clone();
            move |k| {
                let Some(app) = w.upgrade() else { return false };
                act(&app, &k, "");
                true
            }
        });
        r.on_move_by({
            let w = w.clone();
            move |dx, dy, first| {
                if let Some(app) = w.upgrade() {
                    let a = app.borrow();
                    if let Some(r) = &a.ring_ui {
                        a.ring_mover.move_by(r.window(), dx, dy, first);
                    }
                }
            }
        });
        wire_os_modifiers(&r, || {}, || {}, || {});
        let _ = r.show();
        let weak = r.as_weak();
        slint::Timer::single_shot(Duration::from_millis(30), move || {
            if let Some(r) = weak.upgrade() {
                after_show(&r);
                apply_on_top(r.window(), true);
            }
        });
        // Keys only after a moment (a key typed for another window).
        r.set_armed(false);
        let weak = r.as_weak();
        slint::Timer::single_shot(KEY_GUARD, move || {
            if let Some(r) = weak.upgrade() {
                r.set_armed(true);
            }
        });
        app.borrow_mut().ring_ui = Some(r);
    }
    let a = app.borrow();
    let Some(r) = &a.ring_ui else { return };
    let tz = zone::zone("");
    let items: Vec<RingItem> = a
        .ringing
        .iter()
        .map(|x| {
            let p = zone::parts(x.at, &tz);
            RingItem {
                key: x.key.clone().into(),
                title: x.title.clone().into(),
                when: fmt::clock(p.h, p.m, a.settings.h24, a.lang).into(),
                note: x.note.clone().into(),
                can_open: x.open.is_some(),
                can_done: x.source == "todo" || x.open.as_ref().is_some_and(|o| o.app == "todo"),
            }
        })
        .collect();
    let first = &a.ringing[0];
    r.set_late(if first.late >= 60_000 {
        tf("{} min late", &[&(first.late / 60_000).to_string()]).into()
    } else {
        "".into()
    });
    r.set_items(ModelRc::new(VecModel::from(items)));
}
