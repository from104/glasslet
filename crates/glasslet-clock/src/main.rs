// Glasslet Clock: a glass analog clock, alarms, timers and stopwatches
// (docs/CLOCK-DESIGN.md). One process stays in the tray and rings; the
// window is shown when asked. All rules live in glasslet-clock-core.

#![cfg_attr(windows, windows_subsystem = "windows")]

use glasslet_num::to_int;
mod menus;
mod platform;
mod ring;
mod sheet;
mod sound;
mod todo;
#[cfg_attr(target_os = "android", path = "update_off.rs")]
mod update;
mod view;

slint::include_modules!();

use crate::platform::drag::Mover;
use glasslet_clock_core::alarm::Alarm;
use glasslet_clock_core::cal::holidays::Holidays;
use glasslet_clock_core::i18n::t;
use glasslet_clock_core::schedule::{Fire, Schedule};
use glasslet_clock_core::settings::Settings;
use glasslet_clock_core::store::{self, Alarms, Other, Paths, Snooze, State};
use glasslet_clock_core::timers::{Stopwatch, Timer};
use glasslet_clock_core::{cmd, zone};
use glasslet_shell::reminders::{self, Ack};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant, SystemTime};

pub const APP_ID: &str = "io.github.from104.glasslet.clock";
pub const UNDO_FOR: Duration = Duration::from_secs(6);

pub struct ToastEntry {
    pub toast: Toast,
    pub until: Instant,
}

/// What Ctrl+Z puts back.
pub enum Undo {
    /// Deleted alarms (they are in the trash).
    Alarms(Vec<Alarm>),
    Timer(Timer, usize),
    Stopwatch(Stopwatch, usize),
    World(String, usize),
}

/// Reminder files other apps' cores must write again.
pub struct Due {
    /// Day's (a Day reminder was answered). CONTRACT §10.2.
    pub day: bool,
    /// The same for Todo's reminders (TODO-DESIGN §9.2).
    pub todo: bool,
    /// A "완료" could not be written, so this PC's acks are applied again.
    pub todo_acks: bool,
}

/// Where this run lives.
pub struct Place {
    pub has_tray: bool,
    /// A test run in scratch folders.
    pub scratch: bool,
}

pub struct App {
    /// The short tips dialog (`glasslet_shell::tips`).
    pub tips: glasslet_shell::tips::Tips,
    /// Settings over Google Drive (SUITE-SYNC-DESIGN §6).
    pub settings_sync: glasslet_settings_sync::auto::Auto,
    pub paths: Paths,
    pub settings: Settings,
    pub lang: &'static str,
    pub alarms: Alarms,
    pub alarms_seen: Option<SystemTime>,
    /// settings.json as last written or read here, and whether synced keys
    /// came in and the window still shows the old ones.
    pub settings_seen: Option<SystemTime>,
    pub settings_ui: bool,
    pub holidays: Holidays,
    pub sched: Schedule,
    pub state: State,
    pub state_dirty: bool,
    pub others: Vec<Other>,
    pub others_seen: Vec<Option<SystemTime>>,
    pub acks: Vec<Ack>,
    pub device: String,
    pub due: Due,
    /// The days Day's and Todo's reminders were last written (once a day).
    pub day_synced_on: i64,
    pub todo_synced_on: i64,
    /// Focus timers' "완료" that found Todo's lock busy: `(open_id, since)`,
    /// tried again on each beat (a timer writes no ack to fall back on).
    pub todo_retry: Vec<(String, i64)>,
    pub world: Vec<String>,
    pub presets: Vec<i64>,

    pub ui: ClockWindow,
    pub mover: Mover,
    pub tray: Option<ClockTray>,
    pub place: Place,
    pub ring_ui: Option<RingWindow>,
    pub ring_mover: Mover,
    pub ringing: Vec<ring::Ringing>,
    pub ring_since: Option<Instant>,
    pub player: sound::Player,
    pub notes: (
        std::sync::mpsc::Sender<crate::platform::desktop::Answer>,
        std::sync::mpsc::Receiver<crate::platform::desktop::Answer>,
    ),

    /// The steady clock: wall time at start plus a monotonic count, for
    /// timers and stopwatches (a change of the system time does not move them).
    pub wall0: i64,
    pub boot0: i64,

    /// Ids behind the alarm list's rows ("" heading, "other:N" another app's).
    pub row_ids: Vec<String>,
    pub selected: HashSet<String>,
    pub sel_anchor: Option<usize>,
    pub timer_sel: Option<String>,
    pub sw_sel: Option<String>,
    pub sheet: sheet::Draft,
    pub undo: Vec<Undo>,
    pub toasts: Vec<ToastEntry>,
    pub toast_seq: i32,
    pub popup: (String, String),
    pub confirm: String,
    /// The update check (update.rs).
    pub upd: update::Upd,
    pub first_tick: bool,
}

pub type Shared = Rc<RefCell<App>>;

impl App {
    #[must_use]
    pub fn steady(&self) -> i64 {
        self.wall0 + boot_ms() - self.boot0
    }

    pub fn toast(&mut self, text: &str, kind: i32, action: &str) {
        self.toast_seq += 1;
        let toast = Toast {
            id: self.toast_seq,
            text: text.into(),
            kind,
            action: action.into(),
            leaving: false,
        };
        self.toasts.retain(|t| !t.toast.leaving);
        self.toasts.push(ToastEntry {
            toast,
            until: Instant::now() + UNDO_FOR,
        });
        // On the desktop one toast at a time (기현님): a new one takes the
        // place of the last. A phone keeps three.
        if self.toasts.len() > if cfg!(target_os = "android") { 3 } else { 1 } {
            self.toasts.remove(0);
        }
        self.show_toasts();
    }

    pub fn show_toasts(&self) {
        let v: Vec<Toast> = self.toasts.iter().map(|t| t.toast.clone()).collect();
        self.ui.set_toasts(ModelRc::new(VecModel::from(v)));
    }

    /// Save the alarms and re-plan them (each change of an alarm ends here).
    pub fn save_alarms(&mut self) {
        let now = glasslet_shell::time::now_ms();
        if let Err(e) = store::save_alarms(&self.paths, &self.alarms, &self.holidays, now) {
            self.toast(
                &glasslet_clock_core::i18n::tf("Could not save: {}", &[&e.to_string()]),
                1,
                "",
            );
        }
        self.alarms_seen =
            glasslet_shell::paths::mtime(&reminders::file(&self.paths.reminders, "clock"));
        self.sched = Schedule::build(&self.alarms.list, &self.holidays, now);
    }

    pub fn save_settings(&mut self) {
        // The Suite's sync writes this file under the same lock, for a moment.
        let _lock = glasslet_shell::paths::DirLock::try_acquire_for(
            &self.paths.config,
            std::time::Duration::from_secs(1),
        )
        .ok()
        .flatten();
        // Settings another PC changed (through the sync) since our last
        // write: take them in first, so this save does not undo them.
        if self.absorb_settings() {
            self.settings_ui = true;
        }
        if let Err(e) = self.settings.save(&self.paths) {
            log::error!("cannot save settings: {e}");
        }
        self.settings_seen = glasslet_shell::paths::mtime(&self.paths.settings());
    }

    /// The keys that sync between PCs, from settings.json when another
    /// program changed it (SUITE-SYNC-DESIGN §6). True when one changed.
    pub fn absorb_settings(&mut self) -> bool {
        let f = self.paths.settings();
        let m = glasslet_shell::paths::mtime(&f);
        if m == self.settings_seen {
            return false;
        }
        self.settings_seen = m;
        let Ok(text) = std::fs::read_to_string(&f) else {
            return false;
        };
        let d = Settings::parse(&text);
        let s = &mut self.settings;
        let before = s.clone();
        s.lang = d.lang;
        s.h24 = d.h24;
        s.numbers = d.numbers;
        s.dial.sweep = d.dial.sweep;
        s.face = d.face;
        s.dial.digital = d.dial.digital;
        s.dial.show_date = d.dial.show_date;
        s.show_lunar = d.show_lunar;
        s.sound = d.sound;
        s.volume = d.volume;
        s.snooze = d.snooze;
        s.late_min = d.late_min;
        s.tint = d.tint;
        s.motion = d.motion;
        s.sort = d.sort;
        *s != before
    }

    pub fn save_state(&mut self) {
        if let Err(e) = self.state.save(&self.paths) {
            log::error!("cannot save state: {e}");
        }
        self.state_dirty = false;
    }

    pub fn save_acks(&self) {
        let _ = reminders::save_acks(&self.paths.reminders, &self.device, &self.acks);
    }

    pub fn ack(&mut self, key: &str, state: &str, until: Option<i64>) {
        let now = glasslet_shell::time::now_ms();
        self.acks.retain(|a| a.key != key);
        self.acks.push(Ack {
            key: key.into(),
            state: state.into(),
            when: now,
            until,
        });
        self.save_acks();
        // A Day reminder answered for good: Day writes its next one (Day may
        // be closed, so Clock asks Day's core; CONTRACT §5, §10.2).
        if key.starts_with("day:") && matches!(state, "done" | "dismissed" | "missed") {
            self.due.day = true;
        }
        if key.starts_with("todo:") && matches!(state, "done" | "dismissed" | "missed") {
            self.due.todo = true;
        }
    }

    /// Anything that would be lost by quitting (asked once before quit).
    pub fn busy(&self) -> bool {
        self.alarms.list.iter().any(|a| a.on) || self.state.timers.iter().any(Timer::running)
    }
}

/// The language for Rust and Slint words.
#[must_use]
pub fn set_language(code: &str) -> &'static str {
    let lang = glasslet_clock_core::i18n::set_lang(code);
    glasslet_shell::shown::set_lang(lang);
    let _ = slint::select_bundled_translation(lang);
    lang
}

pub fn ui_words(g: &UiTxt<'_>) {
    g.set_close(t("Close").into());
    g.set_menu(t("Menu").into());
    g.set_minimize(t("Minimize").into());
    g.set_undo(t("Undo").into());
    g.set_yes(t("Yes").into());
    g.set_no(t("No").into());
    g.set_on_top_on(t("Always on top, on").into());
    g.set_on_top_off(t("Always on top, off").into());
}

pub fn look_into(g: &Look<'_>) {
    let (mode, light) = crate::platform::look::current();
    g.set_mode(mode);
    g.set_system_light(light);
    g.set_system_reduce_motion(crate::platform::look::reduce_motion());
    g.set_system_contrast(crate::platform::look::high_contrast());
}

/// The window's requests once it exists (KDE blur, no blink on resize), as
/// Memo's windows.
pub fn after_show<C: ComponentHandle + 'static>(ui: &C) {
    let w = ui.window();
    crate::platform::window::kde_blur_behind(w);
    crate::platform::window::x11_keep_contents(w);
}

/// Sticky keys reach Slint (UX §3) through the shell's window hook, which
/// also tells when the window loses the keys (`on_blur`) and takes them
/// back (`on_focus`).
pub fn wire_os_modifiers<C: ComponentHandle>(
    ui: &C,
    on_blur: impl Fn() + 'static,
    on_focus: impl Fn() + 'static,
) {
    crate::platform::native::on_event(ui.window(), move |_, ev| {
        match *ev {
            crate::platform::native::Event::Focused(false) => on_blur(),
            crate::platform::native::Event::Focused(true) => on_focus(),
            _ => {}
        }
        false
    });
}

pub fn apply_on_top(w: &slint::Window, on: bool) {
    crate::platform::native::set_on_top(w, on);
}

/// Show the main window and bring it forward.
pub fn show(app: &Shared, tab: Option<i32>) {
    let ui = app.borrow().ui.clone_strong();
    if let Some(t) = tab {
        view::set_tab(app, t);
    }
    let was = ui.window().is_visible();
    if !was {
        let (on_top, pos) = (app.borrow().settings.pc.on_top, app.borrow().settings.pos);
        // Created there (no jump from the system's place); checked against
        // the monitors once it shows.
        if let Some(p) = pos {
            crate::platform::window::restore_position(ui.window(), p);
        }
        let _ = ui.show();
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(30), move || {
            if let Some(ui) = weak.upgrade() {
                after_show(&ui);
                ui.set_app_resize(crate::platform::drag::app_resizes(ui.window()));
                apply_on_top(ui.window(), on_top);
                if let Some(p) = pos {
                    crate::platform::window::restore_position(ui.window(), p);
                }
            }
        });
    }
    ui.window().set_minimized(false);
    crate::platform::native::focus(ui.window());
    view::refresh_all(app);
    ui.invoke_focus_keys();
}

/// Close: to the tray when there is one; else minimize (UX: no ghost).
pub fn close(app: &Shared) {
    remember_geometry(app);
    let (tray, ui) = {
        let a = app.borrow();
        (a.place.has_tray, a.ui.clone_strong())
    };
    if tray {
        let _ = ui.hide();
        return;
    }
    ui.window().set_minimized(true);
    let told = app.borrow().settings.app.no_tray_told;
    if !told {
        let mut a = app.borrow_mut();
        a.settings.app.no_tray_told = true;
        a.save_settings();
        a.toast(
            t("No tray here: Clock stays open (minimized) so alarms ring. Quit from the ≡ menu."),
            0,
            "",
        );
    }
}

pub fn quit(app: &Shared) {
    remember_geometry(app);
    {
        let mut a = app.borrow_mut();
        a.state.last_check = glasslet_shell::time::now_ms();
        a.save_state();
        a.player.stop();
    }
    let _ = slint::quit_event_loop();
}

pub fn remember_geometry(app: &Shared) {
    let mut a = app.borrow_mut();
    if !a.ui.window().is_visible() {
        return;
    }
    let ((w, h), pos) = crate::platform::window::geometry(a.ui.window());
    let size = Some((w, h));
    if a.settings.size != size || (pos.is_some() && a.settings.pos != pos) {
        a.settings.size = size;
        if pos.is_some() {
            a.settings.pos = pos;
        }
        a.save_settings();
    }
}

// ---------------------------------------------------------------- the beat

/// A phone kills a closed app: what is to ring next goes to `AlarmManager`
/// (mobile/shared Alarms.java), which rings through a notice and brings the
/// app up; the app then rings as on the desktop (late, within `late_min`).
/// Sent only when the list changes.
#[cfg(target_os = "android")]
static PHONE_FRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The alarm list and the schedule entries it gives for the next week.
#[cfg(target_os = "android")]
type Week = (Vec<Alarm>, Vec<(i64, String)>);

#[cfg(target_os = "android")]
fn phone_alarms(app: &Shared, now: i64) {
    thread_local! {
        static SENT: RefCell<Option<Vec<(i64, String)>>> = const { RefCell::new(None) };
        // The alarms' next week, worked out again only when the schedule changes.
        static WEEK: RefCell<Week> = const { RefCell::new((Vec::new(), Vec::new())) };
    }
    // Opened from an alarm notice that the app does not ring (missed, or
    // too late): the notice goes, or it would sound on.
    if PHONE_FRESH.swap(false, std::sync::atomic::Ordering::Relaxed)
        && app.borrow().ringing.is_empty()
    {
        glasslet_mobile_shell::java::stop_sound(true);
    }
    let list = {
        let a = app.borrow();
        let steady = a.steady();
        let mut list: Vec<(i64, String)> = Vec::new();
        if a.settings.pc.ring_here {
            // Not only each alarm's next time: a repeating alarm must ring
            // tomorrow too, though nobody opened the app today.
            let week = WEEK.with(|w| {
                let mut w = w.borrow_mut();
                // Again when an alarm changed or a week entry passed.
                if w.0 != a.alarms.list || w.1.first().is_some_and(|(at, _)| *at <= now) {
                    let mut all: Vec<(i64, String)> = Vec::new();
                    for d in 0..8 {
                        let s = Schedule::build(&a.alarms.list, &a.holidays, now + d * 86_400_000);
                        all.extend(s.all().iter().cloned());
                    }
                    all.sort();
                    all.dedup();
                    all.retain(|(at, _)| *at < now + 8 * 86_400_000);
                    *w = (a.alarms.list.clone(), all);
                }
                w.1.clone()
            });
            for (at, id) in week.iter().take(12) {
                let title = a
                    .alarms
                    .get(id)
                    .map(|x| x.label.clone())
                    .filter(|l| !l.is_empty())
                    .unwrap_or_else(|| t("Alarm").to_string());
                list.push((*at, title));
            }
        }
        for tm in &a.state.timers {
            if let Some(end) = tm.ends_at {
                let title = if tm.label.is_empty() {
                    t("Timer").to_string()
                } else {
                    tm.label.clone()
                };
                list.push((now + (end - steady), title));
            }
        }
        for s in &a.state.snoozes {
            list.push((s.until, s.title.clone()));
        }
        list.retain(|(at, _)| *at > now);
        list.sort_by_key(|x| x.0);
        list.truncate(16);
        list
    };
    let changed = SENT.with(|s| {
        let mut s = s.borrow_mut();
        // A second's drift of a timer's end is no change.
        let same = s.as_ref().is_some_and(|old| {
            old.len() == list.len()
                && old
                    .iter()
                    .zip(&list)
                    .all(|(a, b)| (a.0 - b.0).abs() < 2_000 && a.1 == b.1)
        });
        if !same {
            *s = Some(list.clone());
        }
        !same
    });
    if changed {
        glasslet_mobile_shell::java::schedule_alarms(&list);
    }
}

/// Once a second: alarms, timers, snoozes, the inbox, files changed outside.
fn beat(app: &Shared) {
    let now = glasslet_shell::time::now_ms();
    let steady = app.borrow().steady();
    reload_if_changed(app, now);
    update::beat(app);

    // Alarms. A clock that went back re-plans from here.
    let mut fires = Vec::new();
    {
        let mut a = app.borrow_mut();
        if now + 5_000 < a.state.last_check {
            a.sched = Schedule::build(&a.alarms.list, &a.holidays, now);
        }
        let window = i64::from(a.settings.late_min) * 60_000;
        let ring_here = a.settings.pc.ring_here;
        let App {
            sched,
            alarms,
            holidays,
            ..
        } = &mut *a;
        if ring_here {
            let list = &alarms.list;
            fires = sched.due(now, window, holidays, |id| list.iter().find(|x| x.id == id));
        }
        a.state.last_check = now;
        a.first_tick = false;
    }
    // What rang is written down at once: a crash or kill right after
    // must not ring it again on the next start.
    if !fires.is_empty() {
        app.borrow_mut().state_dirty = true;
    }
    for f in fires {
        ring::alarm_fired(app, f, now);
    }

    day_sync(app, now);
    todo_sync(app, now);

    // Other apps' reminders and snoozes.
    ring::others_due(app, now);
    ring::snoozes_due(app, now);

    // Timers.
    let ended: Vec<Timer> = {
        let mut a = app.borrow_mut();
        let mut out = Vec::new();
        for tm in &mut a.state.timers {
            if tm.tick(steady) {
                out.push(tm.clone());
            }
        }
        if !out.is_empty() {
            a.state_dirty = true;
        }
        out
    };
    for tm in ended {
        ring::timer_ended(app, &tm, now);
    }
    #[cfg(target_os = "android")]
    phone_alarms(app, now);

    // Desktop notification buttons.
    let answers: Vec<crate::platform::desktop::Answer> = app.borrow().notes.1.try_iter().collect();
    for ans in answers {
        match ans.action.as_str() {
            "snooze" => ring::act(app, "snooze", &ans.tag),
            "dismiss" | "default" => ring::act(app, "dismiss", &ans.tag),
            _ => {}
        }
    }

    ring::beat(app);
    inbox(app);

    let dirty = app.borrow().state_dirty;
    if dirty {
        app.borrow_mut().save_state();
    } else if now / 60_000 != (now - 1000) / 60_000 {
        // The last check, once a minute: missed alarms after a crash.
        app.borrow_mut().save_state();
    }
    view::beat(app);
}

/// Show settings another PC changed: language, dial, tint, animations.
fn apply_synced_settings(app: &Shared) {
    {
        use slint::Model;
        let mut a = app.borrow_mut();
        let code = a.settings.lang.clone();
        a.lang = set_language(&code);
        let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
        a.ui.set_tint(view::tint_named(&all, &a.settings.tint));
        a.ui.set_tint_pick(to_int::<i32>(
            glasslet_shell::tint::index(&a.settings.tint).unwrap_or(4),
        ));
        a.ui.set_motion(a.settings.motion);
        glasslet_shell::shown::set_animations(a.settings.motion);
        a.ui.set_h24(a.settings.h24);
        a.ui.set_numbers(i32::from(a.settings.numbers));
    }
    view::words(app);
    if app.borrow().ui.get_page() == "settings" {
        menus::refresh_settings(app);
    }
    view::refresh_all(app);
}

/// The alarms file, the other apps' files, and the holidays: read again
/// when changed outside (the CLI, another PC through sync).
fn reload_if_changed(app: &Shared, now: i64) {
    let show = {
        let mut a = app.borrow_mut();
        let changed = a.absorb_settings();
        std::mem::take(&mut a.settings_ui) || changed
    };
    if show {
        apply_synced_settings(app);
    }
    let (alarm_file, other_files, seen, others_seen) = {
        let a = app.borrow();
        let r = &a.paths.reminders;
        (
            reminders::file(r, "clock"),
            ["memo", "day", "todo"].map(|s| reminders::file(r, s)),
            a.alarms_seen,
            a.others_seen.clone(),
        )
    };
    let m = glasslet_shell::paths::mtime(&alarm_file);
    if m != seen {
        let loaded = store::load_alarms(&app.borrow().paths);
        let mut a = app.borrow_mut();
        a.alarms_seen = m;
        match loaded {
            Ok(al) => {
                a.alarms = al;
                a.sched = Schedule::build(&a.alarms.list, &a.holidays, now);
            }
            Err(reminders::LoadError::Bad(f)) => {
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                a.toast(
                    &glasslet_clock_core::i18n::tf(
                        "The alarms file was damaged; kept as {}",
                        &[&name],
                    ),
                    1,
                    "",
                );
                a.alarms = Alarms::default();
            }
            Err(_) => {}
        }
        drop(a);
        view::refresh_alarms(app);
    }
    let now_seen: Vec<Option<SystemTime>> = other_files
        .iter()
        .map(|f| glasslet_shell::paths::mtime(f))
        .collect();
    if now_seen != others_seen {
        let (others, bad) = store::others(&app.borrow().paths);
        let mut a = app.borrow_mut();
        a.others = others;
        a.others_seen = now_seen;
        for b in bad {
            a.toast(
                &glasslet_clock_core::i18n::tf("A reminders file was damaged; kept as {}", &[&b]),
                1,
                "",
            );
        }
        // Acks of reminders that are gone or moved.
        let live: HashSet<String> = a
            .others
            .iter()
            .map(|o| reminders::ack_key(&o.source, &o.item.id, &o.item.at))
            .chain(a.state.snoozes.iter().map(|s| s.key.clone()))
            .collect();
        let before = a.acks.len();
        reminders::clean_acks(&mut a.acks, &live, now);
        if a.acks.len() != before {
            a.save_acks();
        }
        // A snooze of a reminder that was cancelled or moved goes too.
        let keep: HashSet<String> = a
            .others
            .iter()
            .map(|o| reminders::ack_key(&o.source, &o.item.id, &o.item.at))
            .collect();
        let n = a.state.snoozes.len();
        a.state
            .snoozes
            .retain(|s| s.source == "clock" || s.source == "timer" || keep.contains(&s.key));
        if n != a.state.snoozes.len() {
            a.state_dirty = true;
        }
        drop(a);
        view::refresh_alarms(app);
    }
}

/// Writes Day's reminders again after a Day reminder was answered and once
/// a day, so a repeating event keeps reminding while Day is closed.
fn day_sync(app: &Shared, now: i64) {
    let today = now.div_euclid(86_400_000);
    let due = {
        let a = app.borrow();
        a.due.day || a.day_synced_on != today
    };
    if !due {
        return;
    }
    // Only when Day has data here; never makes Day's folders. A failed
    // write (Day's lock busy) is tried again on the next beat.
    let r = match glasslet_day_core::Roots::resolve(None) {
        Some(roots) if roots.day.is_dir() => glasslet_day_core::reminders::sync(&roots, now),
        _ => Ok(false),
    };
    let mut a = app.borrow_mut();
    match r {
        Ok(changed) => {
            a.due.day = false;
            a.day_synced_on = today;
            // Read day.json again even within the same mtime second.
            if changed {
                a.others_seen.clear();
            }
        }
        Err(e) => log::warn!("Day reminders: {e}"),
    }
}

/// Writes Todo's reminders again after a Todo reminder was answered and
/// once a day (also at start), and applies this PC's `done` acks once a day
/// and after a "완료" that could not be written (TODO-DESIGN §9.2).
fn todo_sync(app: &Shared, now: i64) {
    let retry = std::mem::take(&mut app.borrow_mut().todo_retry);
    if !retry.is_empty() {
        let mut retry = retry;
        let finished = todo::roots().is_some_and(|roots| todo::retry(&roots, &mut retry, now));
        let mut a = app.borrow_mut();
        a.todo_retry.extend(retry);
        if finished {
            a.due.todo = true;
            a.others_seen.clear();
        }
    }
    let today = now.div_euclid(86_400_000);
    let (due, acks) = {
        let a = app.borrow();
        let new_day = a.todo_synced_on != today;
        (
            a.due.todo || a.due.todo_acks || new_day,
            a.due.todo_acks || new_day,
        )
    };
    if !due {
        return;
    }
    // Only when Todo has data here; a failed write (Todo's lock busy) is
    // tried again on the next beat.
    let r = match todo::roots() {
        Some(roots) => todo::sync(&roots, now, acks),
        None => Ok(false),
    };
    let mut a = app.borrow_mut();
    match r {
        Ok(changed) => {
            a.due.todo = false;
            a.due.todo_acks = false;
            a.todo_synced_on = today;
            if changed {
                a.others_seen.clear();
            }
        }
        Err(e) => log::warn!("Todo reminders: {e}"),
    }
}

/// "완료" on a ringing whose target is a Todo task (a Todo reminder, or a
/// focus timer linked to one): Todo's core finishes that occurrence and
/// records the ack key (CONTRACT §10.3). Called with no borrow held.
pub fn todo_done(app: &Shared, open_id: &str, ack_key: Option<&str>, now: i64) {
    let Some(roots) = todo::roots() else { return };
    match todo::done(&roots, open_id, ack_key, now) {
        Ok(finished) => {
            let mut a = app.borrow_mut();
            a.due.todo = true;
            // todo.json was written in that write: read it again even within
            // the same mtime tick.
            if finished {
                a.others_seen.clear();
            }
        }
        Err(e) => {
            log::warn!("Todo done {open_id}: {e}");
            // A reminder's ack is written: apply_acks finishes it on a later
            // beat. A timer has none: it waits in todo_retry.
            let mut a = app.borrow_mut();
            a.due.todo_acks |= ack_key.is_some();
            if ack_key.is_none() && e == glasslet_todo_core::WriteError::Busy {
                a.todo_retry.push((open_id.to_string(), now));
            }
            a.due.todo = true;
        }
    }
}

/// `timer.start` from the inbox.
fn timer_start_cmd(app: &Shared, v: &serde_json::Value, label: &str) {
    let dur = v
        .get("dur_ms")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let link = v.get("link").and_then(|l| {
        Some(reminders::Open {
            app: l.get("app")?.as_str()?.into(),
            id: l.get("id")?.as_str()?.into(),
        })
    });
    if dur > 0 {
        view::start_timer(
            app,
            dur,
            label,
            v.get("repeat")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            link,
        );
    }
}

/// The inbox's words for a timer that is there. `stop` keeps the timer
/// (stopped at its full length) like the stopwatch's; `rm` removes it.
fn timer_cmd(app: &Shared, what: &str, id: &str) {
    let steady = app.borrow().steady();
    let mut a = app.borrow_mut();
    if what == "timer.rm" {
        a.state.timers.retain(|x| x.id != id);
    } else if let Some(tm) = a.state.timers.iter_mut().find(|x| x.id == id) {
        match what {
            "timer.pause" => tm.pause(steady),
            "timer.resume" => tm.start(steady),
            _ => tm.reset(),
        }
    }
    a.state_dirty = true;
}

/// The same for a stopwatch.
fn sw_cmd(app: &Shared, what: &str, id: &str) {
    let steady = app.borrow().steady();
    let mut a = app.borrow_mut();
    if what == "sw.rm" {
        a.state.stopwatches.retain(|x| x.id != id);
    } else if let Some(w) = a.state.stopwatches.iter_mut().find(|x| x.id == id) {
        match what {
            "sw.lap" => w.lap(steady),
            "sw.stop" if w.running() => w.toggle(steady),
            "sw.resume" if !w.running() => w.toggle(steady),
            "sw.reset" => w.reset(),
            _ => {}
        }
    }
    a.state_dirty = true;
}

/// Commands left in the inbox (a second start, the CLI, another app).
fn inbox(app: &Shared) {
    let dir = app.borrow().paths.state.clone();
    for text in glasslet_shell::instance::take(&dir) {
        let Some((c, v)) = cmd::parse(&text) else {
            continue;
        };
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let id = s("id");
        match c.as_str() {
            "show" => {
                let tab = match s("tab").as_str() {
                    "clock" => Some(0),
                    "alarm" | "alarms" => Some(1),
                    "timer" | "timers" => Some(2),
                    "sw" | "stopwatch" => Some(3),
                    _ => None,
                };
                show(app, tab);
            }
            "reload" => {
                app.borrow_mut().alarms_seen = None;
            }
            // Calc's and Memo's "Look for updates", or `glasslet-cli`.
            "update.check" => update::check(app, true),
            "alarm.new" => {
                show(app, Some(1));
                sheet::open_alarm(app, None);
                let memo = s("memo");
                let o = reminders::Open {
                    app: "memo".into(),
                    id: memo.clone(),
                };
                if reminders::valid_open(&o) {
                    sheet::attach_memo(app, &memo);
                }
            }
            "quiet" => {
                let mut a = app.borrow_mut();
                a.state.quiet_until = v.get("until").and_then(serde_json::Value::as_i64);
                a.state_dirty = true;
            }
            "timer.start" => {
                timer_start_cmd(app, &v, &s("label"));
            }
            "timer.pause" | "timer.resume" | "timer.stop" | "timer.reset" | "timer.rm" => {
                timer_cmd(app, &c, &id);
            }
            "timer.add" => {
                let steady = app.borrow().steady();
                let ms = v.get("ms").and_then(serde_json::Value::as_i64).unwrap_or(0);
                let mut a = app.borrow_mut();
                if let Some(tm) = a.state.timers.iter_mut().find(|x| x.id == id) {
                    tm.add(ms, steady);
                }
                a.state_dirty = true;
            }
            "sw.start" => view::new_stopwatch(app, &s("label"), true),
            "sw.lap" | "sw.stop" | "sw.reset" | "sw.resume" | "sw.rm" => {
                sw_cmd(app, &c, &id);
            }
            _ => {}
        }
    }
    let dirty = app.borrow().state_dirty;
    if dirty {
        app.borrow_mut().save_state();
        view::refresh_timers(app);
        view::refresh_sws(app);
    }
}

// ---------------------------------------------------------------- start

fn args_command(args: &[String]) -> String {
    // Memo's "Other time or repeat…": the alarm sheet with that memo.
    if let Some(i) = args.iter().position(|a| a == "--remind-memo")
        && let Some(m) = args.get(i + 1)
    {
        return serde_json::json!({"v": 1, "cmd": "alarm.new", "memo": m}).to_string();
    }
    if let Some(i) = args.iter().position(|a| a == "--timer")
        && let Some(d) = args
            .get(i + 1)
            .and_then(|d| glasslet_clock_core::parse::duration(d))
    {
        let label = args
            .iter()
            .position(|a| a == "--label")
            .and_then(|j| args.get(j + 1))
            .cloned()
            .unwrap_or_default();
        return cmd::timer_start(d, &label, false, None);
    }
    let tab = args
        .iter()
        .position(|a| a == "--tab")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_default();
    cmd::show(&tab)
}

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), slint::PlatformError> {
    // Errors and panics to the log file (glasslet_shell::logfile).
    let _ = glasslet_shell::logfile::init("clock");
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "glasslet-clock [--background] [--tab clock|alarms|timers|stopwatch] [--timer 25m [--label L]] [--remind-memo PATH]\n\nMore: glasslet-cli clock --help"
        );
        return Ok(());
    }
    glasslet_shell::choose_display_server();
    start(&args)
}

/// The phone build's entry (mobile/clock builds this file as its library).
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "Rust" fn android_main(android: slint::android::AndroidApp) {
    glasslet_mobile_shell::init(&android);
    // logcat and the log file (glasslet_shell::logfile), once init has set the folders.
    let cat = android_logger::AndroidLogger::new(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("glasslet-clock"),
    );
    glasslet_shell::logfile::init_with("clock", Some(Box::new(cat)));
    if let Err(e) = slint::android::init(android) {
        log::error!("clock: {e}");
        return;
    }
    glasslet_mobile_shell::hangul_font::ensure();
    glasslet_mobile_shell::java::portrait_on_phones();
    glasslet_mobile_shell::java::ask_notifications();
    let _theme = glasslet_mobile_shell::look::follow_system();
    if let Err(e) = start(&[]) {
        log::error!("clock: {e}");
    }
    glasslet_mobile_shell::finish();
}

/// What the start found, told once the window is wired.
struct Found {
    first_run: bool,
    /// The damaged alarms file's kept copy, or why it was not read.
    alarm_err: Option<String>,
    hol_err: Option<String>,
}

/// The window and the state from the files.
fn load_app(paths: Paths, scratch: bool) -> Result<(Shared, Found), slint::PlatformError> {
    let settings = Settings::load(&paths);
    let settings_mtime = glasslet_shell::paths::mtime(&paths.settings());
    let first_run = !paths.settings().exists();
    let lang = set_language(&settings.lang);
    let ui = ClockWindow::new()?;
    #[cfg(not(target_os = "android"))]
    slint::set_xdg_app_id(APP_ID)?;
    ui.set_mobile(platform::MOBILE);
    // Slint's words: after the first window exists.
    let _ = slint::select_bundled_translation(lang);
    ui_words(&ui.global::<UiTxt>());

    let now = glasslet_shell::time::now_ms();
    let (holidays, hol_err) = store::load_holidays(&paths);
    let (alarms, alarm_err) = match store::load_alarms(&paths) {
        Ok(a) => (a, None),
        Err(reminders::LoadError::Bad(f)) => (Alarms::default(), Some(f.display().to_string())),
        Err(reminders::LoadError::Io(e)) => (Alarms::default(), Some(e)),
    };
    let mut state = State::load(&paths);
    // Missed alarms since the app last looked (sleep, PC off, crash).
    if state.last_check <= 0 || state.last_check > now {
        state.last_check = now;
    }
    let sched = Schedule::build(&alarms.list, &holidays, state.last_check);
    let device = reminders::device_id(&paths.state);
    let acks = reminders::load_acks(&paths.reminders, &device);
    let world = store::load_cities(&paths);
    let presets = store::load_presets(&paths);
    let has_tray = !scratch && crate::platform::desktop::tray_host()
        || std::env::var_os("GLASSLET_CLOCK_TRAY").is_some();
    let silent = scratch && std::env::var_os("GLASSLET_CLOCK_SOUND").is_none();
    let timer_sel = state.timers.first().map(|t| t.id.clone());
    let sw_sel = state.stopwatches.first().map(|s| s.id.clone());

    let app: Shared = Rc::new(RefCell::new(App {
        tips: glasslet_shell::tips::Tips::default(),
        settings_sync: glasslet_settings_sync::auto::Auto::new("clock"),
        paths,
        settings,
        lang,
        alarms,
        alarms_seen: None,
        settings_seen: settings_mtime,
        settings_ui: false,
        holidays,
        sched,
        state,
        state_dirty: false,
        others: Vec::new(),
        others_seen: Vec::new(),
        acks,
        device,
        due: Due {
            day: true,
            todo: true,
            todo_acks: false,
        },
        day_synced_on: 0,
        todo_synced_on: 0,
        todo_retry: Vec::new(),
        world,
        presets,
        ui,
        mover: Mover::default(),
        tray: None,
        place: Place { has_tray, scratch },
        ring_ui: None,
        ring_mover: Mover::default(),
        ringing: Vec::new(),
        ring_since: None,
        player: sound::Player::new(silent),
        notes: std::sync::mpsc::channel(),
        wall0: now,
        boot0: boot_ms(),
        row_ids: Vec::new(),
        selected: HashSet::new(),
        sel_anchor: None,
        timer_sel,
        sw_sel,
        sheet: sheet::Draft::default(),
        undo: Vec::new(),
        toasts: Vec::new(),
        toast_seq: 0,
        popup: (String::new(), String::new()),
        confirm: String::new(),
        upd: update::Upd::default(),
        first_tick: true,
    }));
    let found = Found {
        first_run,
        alarm_err,
        hol_err,
    };
    Ok((app, found))
}

/// Damaged files, and what only the first run does.
fn after_load(app: &Shared, found: Found) {
    if let Some(e) = found.alarm_err {
        app.borrow_mut().toast(
            &glasslet_clock_core::i18n::tf("The alarms file was damaged; kept as {}", &[&e]),
            1,
            "",
        );
    }
    if let Some(e) = found.hol_err {
        app.borrow_mut().toast(
            &glasslet_clock_core::i18n::tf("holidays.json was not read: {}", &[&e]),
            1,
            "",
        );
    }
    if found.first_run {
        let mut a = app.borrow_mut();
        if !a.place.scratch && !platform::MOBILE {
            menus::autostart(a.settings.app.autostart);
        }
        a.save_settings();
    }
}

/// Started at login: the tray only (no tray: minimized, so it can be found).
fn first_show(app: &Shared, args: &[String], background: bool) {
    let first_cmd = args_command(args);
    if background {
        if !app.borrow().place.has_tray {
            show(app, None);
            let ui = app.borrow().ui.clone_strong();
            ui.window().set_minimized(true);
        }
    } else {
        show(app, None);
        // The short tips on the first start (not when started at login).
        menus::tips_start(app);
        // `--timer`, `--tab` on a first start.
        let dir = app.borrow().paths.state.clone();
        if first_cmd != cmd::show("") {
            let _ = glasslet_shell::instance::send(&dir, &first_cmd);
        }
    }
}

/// Settings over Google Drive, on their own schedule (SUITE-SYNC-DESIGN
/// §6); quiet: a row in Settings only.
fn settings_timer(app: &Shared) -> slint::Timer {
    let settings_tick = slint::Timer::default();
    settings_tick.start(slint::TimerMode::Repeated, Duration::from_millis(1000), {
        let weak: Weak<RefCell<App>> = Rc::downgrade(app);
        move || {
            if let Some(app) = weak.upgrade() {
                let changed = app
                    .borrow_mut()
                    .settings_sync
                    .tick(glasslet_shell::time::now_ms(), false);
                // A sign-in's or sign-out's end, for when Settings is closed.
                let news = app
                    .borrow_mut()
                    .settings_sync
                    .panel
                    .take_news(glasslet_clock_core::i18n::lang());
                if let Some((bad, words)) = news {
                    app.borrow_mut().toast(&words, i32::from(bad), "");
                }
                if changed {
                    menus::refresh_settings(&app);
                }
            }
        }
    });
    settings_tick
}

/// The hands and running numbers: smooth only while the window shows;
/// hidden, minimized or in the tray, nothing runs but the 1 s beat. The
/// frames' timer, and the one that stops and starts it.
fn frame_timers(app: &Shared) -> (Rc<slint::Timer>, slint::Timer) {
    let frame = Rc::new(slint::Timer::default());
    let frame_tick = {
        let weak: Weak<RefCell<App>> = Rc::downgrade(app);
        let mut last = Instant::now();
        move || {
            let Some(app) = weak.upgrade() else { return };
            if view::wants_frames(&app) || last.elapsed() >= Duration::from_millis(250) {
                last = Instant::now();
                view::frame(&app);
            }
        }
    };
    frame.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        frame_tick,
    );
    let frame_gate = slint::Timer::default();
    frame_gate.start(slint::TimerMode::Repeated, Duration::from_millis(500), {
        let weak: Weak<RefCell<App>> = Rc::downgrade(app);
        let frame = frame.clone();
        move || {
            let Some(app) = weak.upgrade() else { return };
            let shown = view::shown(&app);
            if shown && !frame.running() {
                frame.restart();
            } else if !shown && frame.running() {
                frame.stop();
            }
        }
    });
    (frame, frame_gate)
}

/// Toasts fade on their own.
fn toast_timer(app: &Shared) -> slint::Timer {
    let toast_tick = slint::Timer::default();
    toast_tick.start(slint::TimerMode::Repeated, Duration::from_millis(200), {
        let weak: Weak<RefCell<App>> = Rc::downgrade(app);
        move || {
            let Some(app) = weak.upgrade() else { return };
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
    });
    toast_tick
}

fn start(args: &[String]) -> Result<(), slint::PlatformError> {
    #[cfg(target_os = "android")]
    PHONE_FRESH.store(true, std::sync::atomic::Ordering::Relaxed);
    let Some(paths) = Paths::new(None, None) else {
        log::error!("no home folder");
        return Ok(());
    };
    // The renderer first: when OpenGL fails it starts this program again
    // with the software one and waits, so the lock must not be held yet
    // (the second copy would see it taken and end at once).
    crate::platform::window::select_renderer();
    // One Clock per PC: a second start hands over its request and ends.
    // Android runs one activity itself; a lock left by the last run (Back
    // keeps the process) would only end this one.
    let Ok(_lock) = (if platform::MOBILE {
        Ok(None)
    } else {
        glasslet_shell::instance::acquire(&paths.state)
    }) else {
        let _ = glasslet_shell::instance::send(&paths.state, &args_command(args));
        return Ok(());
    };
    let background = args
        .iter()
        .any(|a| a == "--background" || a == "--autostart");
    // A phone sets GLASSLET_CONFIG_DIR to its private folder: that is the real one.
    let scratch = !platform::MOBILE && glasslet_shell::paths::is_scratch();
    let (app, found) = load_app(paths, scratch)?;
    // A phone may kill the app once it leaves the screen: save then.
    #[cfg(target_os = "android")]
    glasslet_mobile_shell::on_leave({
        let weak = Rc::downgrade(&app);
        move || {
            if let Some(app) = weak.upgrade()
                && let Ok(mut a) = app.try_borrow_mut()
            {
                a.state.last_check = glasslet_shell::time::now_ms();
                a.save_state();
            }
        }
    });
    let seen =
        glasslet_shell::paths::mtime(&reminders::file(&app.borrow().paths.reminders, "clock"));
    app.borrow_mut().alarms_seen = seen;

    view::setup(&app);
    menus::wire(&app);
    sheet::wire(&app);
    if app.borrow().place.has_tray {
        let tray = menus::make_tray(&app);
        app.borrow_mut().tray = tray;
    }
    after_load(&app, found);

    // Light or dark: Clock's own mode and the desktop's, on every window.
    crate::platform::look::follow("clock", {
        let app = app.clone();
        move |_, _| {
            let a = app.borrow();
            look_into(&a.ui.global::<Look>());
            if let Some(r) = &a.ring_ui {
                look_into(&r.global::<Look>());
            }
        }
    });

    first_show(&app, args, background);

    // Once a second: the beat (cheap: a sorted list and a few file times).
    let tick = slint::Timer::default();
    tick.start(slint::TimerMode::Repeated, Duration::from_millis(1000), {
        let weak: Weak<RefCell<App>> = Rc::downgrade(&app);
        move || {
            if let Some(app) = weak.upgrade() {
                beat(&app);
            }
        }
    });
    beat(&app);
    let _settings_tick = settings_timer(&app);
    let _frames = frame_timers(&app);
    let _toast_tick = toast_timer(&app);

    slint::run_event_loop_until_quit()?;
    let mut a = app.borrow_mut();
    a.state.last_check = glasslet_shell::time::now_ms();
    a.save_state();
    a.settings_sync.finish_before_quit();
    Ok(())
}

/// A clock that never jumps with the system time and keeps counting while
/// the PC sleeps (a timer set before a suspend ends on time after it).
#[cfg(any(target_os = "linux", target_os = "android"))]
#[must_use]
pub fn boot_ms() -> i64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime only writes the timespec we hand it.
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &raw mut ts) } != 0 {
        return glasslet_shell::time::now_ms();
    }
    ts.tv_sec * 1000 + ts.tv_nsec / 1_000_000
}

/// Windows' and macOS's monotonic clocks keep counting through sleep.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn boot_ms() -> i64 {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    to_int(START.get_or_init(Instant::now).elapsed().as_millis())
}

#[must_use]
pub fn dev_build(exe: &std::path::Path) -> bool {
    exe.components().any(|c| c.as_os_str() == "target")
}

#[cfg(test)]
mod tests {
    /// Every @tr in the Slint files and every t("…"), tf("…") and menu or
    /// settings row label in the Rust files has a Korean line in
    /// strings.tsv (UI-CHECKLIST §5).
    #[test]
    fn every_word_is_translated() {
        let tsv = glasslet_clock_core::i18n::all();
        let have: std::collections::HashSet<&str> = tsv
            .lines()
            .filter(|l| !l.starts_with("##"))
            .filter_map(|l| l.split('\t').next())
            .collect();
        let mut words: Vec<String> = Vec::new();
        // The string right after `pat`, when `pat` starts a call.
        let take = |text: &str, pat: &str, second: bool, out: &mut Vec<String>| {
            let mut from = 0;
            while let Some(i) = text[from..].find(pat) {
                let at = from + i;
                from = at + pat.len();
                if at > 0
                    && text[..at]
                        .chars()
                        .last()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
                {
                    continue;
                }
                let mut rest = &text[from..];
                if second {
                    let Some(j) = rest.find("\", \"") else {
                        continue;
                    };
                    if rest[..j].contains('"') || rest[..j].contains(')') {
                        continue;
                    }
                    rest = &rest[j + 4..];
                }
                if let Some(end) = rest.find('"') {
                    out.push(rest[..end].to_string());
                }
            }
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for (dir, ext) in [
            ("src", "rs"),
            ("ui", "slint"),
            ("../glasslet-ui/ui", "slint"),
        ] {
            for e in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
                if e.path().extension().is_none_or(|x| x != ext) {
                    continue;
                }
                let text = std::fs::read_to_string(e.path()).unwrap_or_default();
                if ext == "slint" {
                    take(&text, "@tr(\"", false, &mut words);
                } else {
                    for p in ["t(\"", "tf(\""] {
                        take(&text, p, false, &mut words);
                    }
                    for p in ["row(\"", "entry(\"", "danger(\""] {
                        take(&text, p, true, &mut words);
                    }
                }
            }
        }
        words.extend(
            crate::sheet::REPEATS
                .iter()
                .chain(crate::menus::LOOK_WORDS.iter())
                .map(std::string::ToString::to_string),
        );
        let mut missing: Vec<String> = words
            .into_iter()
            .filter(|w| !w.is_empty() && !w.contains('\\') && !have.contains(w.as_str()))
            .collect();
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "no Korean for:\n{}", missing.join("\n"));
    }
}
