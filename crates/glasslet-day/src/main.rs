//! Glasslet Day: a glass calendar (docs/DAY-DESIGN.md).
//!
//! The logic is in glasslet-day-core; this crate shows it and sends what the
//! user does. Reading never writes; every write goes through the core's
//! lock (DAY-TODO-CONTRACT §1, §10.1). Clock rings the reminders.

#![cfg_attr(windows, windows_subsystem = "windows")]

use glasslet_num::{to_f32, to_index, to_int};
mod i18n;
mod platform;
mod pointer;
mod settings;
mod sheet;
mod sync;
mod todo_source;
mod view;

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::platform::drag::Mover;
use crate::platform::native::Big;
use glasslet_cal_core::Date;
use glasslet_cal_core::holidays::Holidays;
use glasslet_cal_core::when::Civil;
use glasslet_day_core::event::{Event, Moment};
use glasslet_day_core::expand;
use glasslet_day_core::quick::{self, Defaults};
use glasslet_day_core::store::{Change, Roots, Scope, Store, WriteError};
use glasslet_day_core::time::{Wall, Zone, from_ms};
use glasslet_day_core::todo::TodoSource;
use slint::{ComponentHandle, Model, SharedString};

use i18n::{t, tf};
use settings::Settings;
use view::{model, today};

slint::include_modules!();

#[cfg_attr(target_os = "android", allow(dead_code))]
const APP_ID: &str = "io.github.from104.glasslet.day";

pub type Shared = Rc<RefCell<App>>;

/// What `U` puts back.
#[derive(Clone, Debug)]
pub enum Undo {
    /// The file's text before a change.
    Text {
        uid: String,
        text: String,
        after: Option<glasslet_day_core::store::Seen>,
    },
    /// Moved to another calendar (from `cal`).
    Moved {
        uid: String,
        cal: String,
    },
    Created {
        uid: String,
    },
    Trashed {
        uid: String,
    },
}

/// `V`: an event on its way to a new day or time.
/// `V` (or a month drag): `from` and `to` as shown (local), `stored` the
/// event's own start; the change between them goes onto it.
pub struct Moving {
    pub id: String,
    pub from: Moment,
    pub to: Moment,
    pub stored: Moment,
}

pub struct App {
    pub ui: DayWindow,
    /// This app, for timers that outlive a borrow.
    pub me: std::rc::Weak<RefCell<App>>,
    pub search_prev_view: Option<String>,
    pub zone_name: String,
    /// The grid's key cursor: a 30-minute slot of the picked day.
    pub slot_min: i64,
    pub slot_shown: bool,
    /// The 4-day view's first day (the picked day moves inside it).
    pub grid_from: Option<Date>,
    pub roots: Roots,
    pub store: Store,
    pub settings: Settings,
    pub shared: glasslet_shell::shared::Shared,
    pub config: PathBuf,
    pub config_root: PathBuf,
    pub clock_state: PathBuf,
    pub scratch_clock_ok: bool,
    pub holidays: Holidays,
    pub todo: Box<dyn TodoSource>,
    pub month: (i32, u8),
    pub cursor: Date,
    pub list_from: Date,
    pub list_to: Date,
    pub sel: Option<String>,
    pub day_ids: Vec<String>,
    pub list_ids: Vec<String>,
    pub search: String,
    pub quick_mode: String,
    pub draft: sheet::Draft,
    pub sheet_timer: Rc<slint::Timer>,
    pub sync: sync::Sync,
    /// The settings and histories (SUITE-SYNC-DESIGN §6).
    pub settings_sync: glasslet_settings_sync::auto::Auto,
    /// settings.json as the sync and other programs change it (§6).
    pub settings_file: glasslet_settings_sync::local::SettingsFile,
    pub sheet_dirty: HashSet<String>,
    pub dp_for: String,
    pub dp_month: (i32, u8),
    /// The side bar's small month, and the cursor it last followed.
    pub mini_month: (i32, u8),
    pub mini_seen: Date,
    pub tk_for: String,
    pub tk_digits: String,
    pub undo: Vec<Undo>,
    pub redo: Vec<Undo>,
    pub toasts: Vec<Toast>,
    pub toast_seq: i32,
    pub popup: (String, String),
    pub confirm: String,
    pub moving: Option<Moving>,
    /// A press of the mouse on the grid or the month (GCAL-PARITY B.2).
    pub drag: Option<pointer::Drag>,
    /// The quick-create card's event, and the details card's id.
    pub qc: Option<pointer::QuickCard>,
    pub ev_card: Option<String>,
    /// The click that opened the details card: event, when, where (M4).
    pub card_click: Option<(String, std::time::Instant, f32, f32)>,
    pub clip: Option<Event>,
    pub mover: Mover,
    /// Full screen, and the normal geometry under it (GCAL-PARITY §E).
    pub fullscreen: crate::platform::native::Fullscreen,
    pub compact: bool,
    pub last_day: Date,
    /// The short tips dialog (`glasslet_shell::tips`).
    pub tips: glasslet_shell::tips::Tips,
    pub slide_seq: i32,
}

impl App {
    /// Saves the settings over what the sync wrote meanwhile (taken in at
    /// the next beat).
    pub fn save_settings(&mut self) {
        let mine = self.settings.to_text();
        if let Err(e) = self.settings_file.save(&mine) {
            log::error!("cannot save settings: {e}");
        }
    }

    pub fn push_undo(&mut self, u: Undo) {
        self.undo.push(u);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// A toast; `action` "undo" adds the button. Gone after 4 s (7 s with an action).
    pub fn toast(&mut self, text: &str, kind: i32, action: &str) {
        self.toast_seq += 1;
        let id = self.toast_seq;
        self.toasts.push(Toast {
            id,
            text: text.into(),
            kind,
            action: action.into(),
            leaving: false,
        });
        // On the desktop one toast at a time (기현님): a new one takes the
        // place of the last. A phone keeps three.
        if self.toasts.len() > if cfg!(target_os = "android") { 3 } else { 1 } {
            self.toasts.remove(0);
        }
        self.ui.set_toasts(model(self.toasts.clone()));
        let life = if action.is_empty() { 4000 } else { 7000 };
        let w = self.me.clone();
        slint::Timer::single_shot(Duration::from_millis(life), move || {
            if let Some(app) = w.upgrade() {
                drop_toast(&app, id);
            }
        });
    }
}

/// A toast fades, then leaves (the window's list and the app's).
fn drop_toast(app: &Shared, id: i32) {
    {
        let mut a = app.borrow_mut();
        let Some(t0) = a.toasts.iter_mut().find(|x| x.id == id) else {
            return;
        };
        t0.leaving = true;
        let v = a.toasts.clone();
        a.ui.set_toasts(model(v));
    }
    let w = Rc::downgrade(app);
    slint::Timer::single_shot(Duration::from_millis(220), move || {
        if let Some(app) = w.upgrade() {
            let mut a = app.borrow_mut();
            a.toasts.retain(|x| x.id != id);
            let v = a.toasts.clone();
            a.ui.set_toasts(model(v));
        }
    });
}

fn now_ms() -> i64 {
    glasslet_shell::time::now_ms()
}

fn civil_now() -> Civil {
    let w = from_ms(now_ms(), &Zone::Floating);
    Civil {
        date: w.date,
        h: w.h,
        m: w.m,
    }
}

/// The key the view uses for an event just made (`<cal>/<uid>`, as
/// [`view::occs`] hands out), so its selection and sheet match.
pub fn key_of(a: &App, uid: &str) -> String {
    a.store.item(uid).map_or_else(
        || uid.to_string(),
        |i| glasslet_day_core::store::key(&i.cal, &i.event.uid),
    )
}

fn werr(e: &WriteError) -> String {
    match e {
        WriteError::Busy => t("Another program is writing; try again").into(),
        WriteError::Changed(_) => t("It changed outside; shown again").into(),
        WriteError::NotFound(_) => t("Not found").into(),
        WriteError::ReadOnly => {
            t("This repeat came from another app; change one occurrence instead").into()
        }
        // A message with a Korean entry in strings.tsv shows translated.
        WriteError::Usage(m) => t(m).to_string(),
        e => e.to_string(),
    }
}

fn look_into(g: Look<'_>) {
    let (mode, light) = crate::platform::look::current();
    g.set_mode(mode);
    g.set_system_light(light);
    g.set_system_reduce_motion(crate::platform::look::reduce_motion());
    g.set_system_contrast(crate::platform::look::high_contrast());
}

fn ui_words(g: UiTxt<'_>) {
    g.set_close(t("Close").into());
    g.set_menu(t("Menu").into());
    g.set_minimize(t("Minimize").into());
    g.set_undo(t("Undo").into());
    g.set_yes(t("Yes").into());
    g.set_no(t("No").into());
    g.set_on_top_on(t("Always on top, on").into());
    g.set_on_top_off(t("Always on top, off").into());
    g.set_glass_opacity(t("Glass opacity").into());
    g.set_color_theme(t("Color theme").into());
}

// ---------------------------------------------------------------- moving about

fn set_month(app: &Shared, y: i32, m: u8, dir: i32) {
    {
        let mut a = app.borrow_mut();
        if a.month == (y, m) {
            return;
        }
        a.month = (y, m);
        a.slide_seq += 1;
        a.ui.set_slide(dir);
        a.ui.set_slide_seq(a.slide_seq);
        a.ui.set_day_open(false);
    }
    view::refresh_all(app);
}

/// Moves the picked day; the month follows.
fn set_cursor(app: &Shared, d: Date) {
    let (old, month) = {
        let a = app.borrow();
        (a.cursor, a.month)
    };
    app.borrow_mut().cursor = d;
    let grid = view::grid_on(&app.borrow());
    if grid {
        // The grid follows the picked day (a slide toward it when the range moves).
        let (from0, n) = view::grid_range(&app.borrow());
        let mut a = app.borrow_mut();
        if a.settings.view == "4day" {
            let f = a.grid_from.unwrap_or(d);
            if d < f || d >= f.add_days(view::span()) {
                a.grid_from = Some(if d < f {
                    d.add_days(1 - view::span())
                } else {
                    d
                });
            }
        }
        a.month = (d.y, d.m);
        drop(a);
        let (from1, _) = view::grid_range(&app.borrow());
        if from1 != from0 {
            let mut a = app.borrow_mut();
            a.slide_seq += 1;
            a.ui.set_slide(if from1 > from0 { 1 } else { -1 });
            a.ui.set_slide_seq(a.slide_seq);
        }
        let _ = n;
        view::refresh_header(app);
        view::refresh_grid(app);
        view::refresh_mini(app);
        return;
    }
    if (d.y, d.m) == month {
        view::refresh_month(app);
        if app.borrow().ui.get_day_open() {
            view::refresh_day(app);
        }
    } else {
        let dir = if d > old { 1 } else { -1 };
        set_month(app, d.y, d.m, dir);
    }
    // The side bar's small month follows the picked day (agy).
    view::refresh_mini(app);
}

fn step_period(app: &Shared, n: i32) {
    pointer::close_cards(app);
    let (view, cursor) = {
        let a = app.borrow();
        (a.settings.view.clone(), a.cursor)
    };
    if view::grid_on(&app.borrow()) {
        let step = match view.as_str() {
            "week" => 7,
            "4day" => view::span(),
            _ => 1,
        };
        {
            let mut a = app.borrow_mut();
            if view == "4day" {
                let f = a.grid_from.unwrap_or(cursor);
                a.grid_from = Some(f.add_days(view::span() * i64::from(n)));
            }
        }
        set_cursor(app, cursor.add_days(step * i64::from(n)));
        return;
    }
    if view == "month" && !app.borrow().compact {
        let d = Date { d: 1, ..cursor }.add_months(n);
        let d = Date::new(
            d.y,
            d.m,
            cursor.d.min(glasslet_cal_core::days_in_month(d.y, d.m)),
        )
        .unwrap_or(d);
        set_cursor(app, d);
    } else {
        let d = cursor.add_days(7 * i64::from(n));
        {
            let mut a = app.borrow_mut();
            a.cursor = d;
            a.list_from = d;
            a.list_to = d.add_days(60);
        }
        view::refresh_all(app);
        app.borrow().ui.set_list_scroll(0.0);
    }
}

fn go_today(app: &Shared) {
    pointer::close_cards(app);
    let d = today();
    {
        let mut a = app.borrow_mut();
        a.list_from = d;
        a.list_to = d.add_days(60);
        if a.settings.view == "4day" {
            a.grid_from = Some(d);
        }
    }
    set_cursor(app, d);
    view::refresh_all(app);
    app.borrow().ui.set_list_scroll(0.0);
}

fn set_view(app: &Shared, v: &str) {
    pointer::close_cards(app);
    {
        let mut a = app.borrow_mut();
        a.settings.view = v.into();
        a.ui.set_day_open(false);
        a.ui.set_page(SharedString::new());
        if v == "list" {
            let c = a.cursor;
            a.list_from = c.min(today());
            a.list_to = a.list_from.add_days(60);
        }
        if v == "4day" {
            a.grid_from = Some(a.cursor);
        }
        a.save_settings();
    }
    view::refresh_all(app);
    app.borrow().ui.set_list_scroll(0.0);
    if view::is_grid(v) {
        // Open at the working hours (or an hour before now on today).
        let start = {
            let a = app.borrow();
            let now = from_ms(now_ms(), &Zone::Floating);
            if a.cursor == now.date {
                (i64::from(now.h) - 1).max(0)
            } else {
                7
            }
        };
        let hh = to_f32(app.borrow().settings.hour_h);
        app.borrow()
            .ui
            .set_grid_scroll(-(to_f32(start) * hh - 10.0).max(0.0));
    }
}

// ---------------------------------------------------------------- selection

/// The ids shown where the keys work: the day pop-up's, else the list's.
fn current_ids(app: &Shared) -> Vec<String> {
    let a = app.borrow();
    let ids = if a.ui.get_day_open() {
        &a.day_ids
    } else {
        &a.list_ids
    };
    ids.iter()
        .filter(|x| !x.is_empty() && *x != "earlier")
        .cloned()
        .collect()
}

/// The event under the grid's slot cursor becomes the picked one.
fn select_at_slot(app: &Shared) {
    let (d, m) = {
        let a = app.borrow();
        (a.cursor, a.slot_min)
    };
    let at = glasslet_day_core::time::to_ms(
        Wall::new(d, to_int::<u8>(m / 60), to_int::<u8>(m % 60)),
        &Zone::Floating,
    );
    let hit = {
        let a = app.borrow();
        view::occs(&a, d, d.add_days(1))
            .into_iter()
            .find(|(o, _)| !o.all_day() && o.start_ms <= at && at < o.end_ms.max(o.start_ms + 1))
            .map(|(o, _)| o.id())
    };
    app.borrow_mut().sel = hit;
}

/// Scrolls the grid so the slot cursor is in view.
fn keep_slot_in_view(app: &Shared) {
    let a = app.borrow();
    let hh = to_f32(a.settings.hour_h);
    let y = to_f32(a.slot_min) / 60.0 * hh;
    let top = -a.ui.get_grid_scroll();
    let size =
        a.ui.window()
            .size()
            .to_logical(a.ui.window().scale_factor());
    let view_h = (size.height - 260.0).max(120.0);
    if y < top {
        a.ui.set_grid_scroll(-(y - 24.0).max(0.0));
    } else if y + 24.0 > top + view_h {
        a.ui.set_grid_scroll(-(y + hh - view_h).max(0.0));
    }
}

fn select_step(app: &Shared, n: i32) -> bool {
    let ids = current_ids(app);
    if ids.is_empty() {
        return false;
    }
    let cur = app.borrow().sel.clone();
    let i = cur.and_then(|c| ids.iter().position(|x| *x == c)).map_or(
        if n > 0 {
            0
        } else {
            to_int::<i32>(ids.len()) - 1
        },
        |i| (to_int::<i32>(i) + n).clamp(0, to_int::<i32>(ids.len()) - 1),
    );
    app.borrow_mut().sel = Some(ids[to_index(i)].clone());
    refresh_rows(app);
    true
}

fn refresh_rows(app: &Shared) {
    if app.borrow().ui.get_day_open() {
        view::refresh_day(app);
    }
    let list = {
        let a = app.borrow();
        view::list_on(&a)
    };
    if list {
        view::refresh_list(app);
    }
}

/// The selected event's id (`uid[@rid]`), not a task.
fn selected_event(app: &Shared) -> Option<String> {
    app.borrow().sel.clone().filter(|s| !s.starts_with("todo:"))
}

fn open_selected(app: &Shared) -> bool {
    let Some(sel) = app.borrow().sel.clone() else {
        return false;
    };
    if let Some(tid) = sel.strip_prefix("todo:") {
        glasslet_shell::reminders::open(&glasslet_shell::reminders::Open {
            app: "todo".into(),
            id: tid.into(),
        });
        return true;
    }
    // Phone: an event's details page first (edit is a button on it).
    if platform::phone() && pointer::open_event_card_centred(app, &sel) {
        return true;
    }
    sheet::open_id(app, &sel)
}

// ---------------------------------------------------------------- writes

fn undo(app: &Shared) {
    let Some(u) = app.borrow_mut().undo.pop() else {
        app.borrow_mut().toast(t("Nothing to undo"), 0, "");
        return;
    };
    let now = now_ms();
    let r = {
        let mut a = app.borrow_mut();
        match &u {
            Undo::Text { uid, text, after } => {
                let cur = a.store.text_of(uid);
                let r = a.store.put_back(uid, text, *after, now);
                if let (Ok(()), Some(c)) = (&r, cur) {
                    let back = a.store.seen_of(uid);
                    a.redo.push(Undo::Text {
                        uid: uid.clone(),
                        text: c,
                        after: back,
                    });
                }
                r
            }
            Undo::Moved { uid, cal } => {
                let now_cal = a.store.item(uid).map(|i| i.cal.clone()).unwrap_or_default();
                a.store.move_to_cal(uid, cal, now).map(|()| {
                    // Its key names the calendar it is back in.
                    let new = a.store.in_cal(uid, cal);
                    if a.draft.uid.as_deref() == Some(uid.as_str()) {
                        a.draft.uid = Some(new.clone());
                    }
                    a.redo.push(Undo::Moved {
                        uid: new,
                        cal: now_cal,
                    });
                })
            }
            Undo::Created { uid } => a
                .store
                .remove(uid, Scope::All, now)
                .map(|()| a.redo.push(Undo::Trashed { uid: uid.clone() })),
            Undo::Trashed { uid } => a
                .store
                .restore(uid, now)
                .map(|()| a.redo.push(Undo::Created { uid: uid.clone() })),
        }
    };
    match r {
        Ok(()) => app.borrow_mut().toast(t("Undone"), 0, ""),
        Err(WriteError::Changed(_)) => {
            app.borrow_mut()
                .toast(t("It changed outside, so it cannot be undone"), 1, "");
        }
        Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
    }
    if app.borrow().draft.open {
        let id = app.borrow().draft.uid.clone();
        if let Some(id) = id.filter(|u| app.borrow().store.item(u).is_some()) {
            sheet::open_id(app, &id);
        } else {
            sheet::close(app);
        }
    }
    view::refresh_all(app);
}

fn redo(app: &Shared) {
    let Some(u) = app.borrow_mut().redo.pop() else {
        return;
    };
    let now = now_ms();
    let mut a = app.borrow_mut();
    let r = match &u {
        Undo::Text { uid, text, after } => a.store.put_back(uid, text, *after, now),
        Undo::Trashed { uid } => a.store.restore(uid, now),
        Undo::Created { uid } => a.store.remove(uid, Scope::All, now),
        Undo::Moved { uid, cal } => {
            let from = a.store.item(uid).map(|i| i.cal.clone()).unwrap_or_default();
            a.store.move_to_cal(uid, cal, now).map(|()| {
                let uid = a.store.in_cal(uid, cal);
                a.undo.push(Undo::Moved { uid, cal: from });
            })
        }
    };
    if let Err(e) = r {
        a.toast(&werr(&e), 1, "");
    }
    drop(a);
    view::refresh_all(app);
}

/// Delete: an occurrence of a repeat asks which (a menu); else to the trash.
fn delete(app: &Shared, id: &str, scope: Option<Scope>) {
    let (uid, rid) = {
        let (u, r) = glasslet_shell::id::split(id);
        (u.to_string(), r.map(str::to_string))
    };
    let recurring = app
        .borrow()
        .store
        .item(&uid)
        .is_some_and(|i| i.event.recurring());
    if recurring && rid.is_some() && scope.is_none() {
        popup(
            app,
            "delete",
            id,
            vec![
                ("this", t("Only this one")),
                ("all", t("All of the repeat")),
            ],
            None,
        );
        return;
    }
    let now = now_ms();
    let before = app.borrow().store.text_of(&uid);
    let scope = scope.unwrap_or(Scope::All);
    let r = app.borrow_mut().store.remove(id, scope, now);
    match r {
        Ok(()) => {
            let mut a = app.borrow_mut();
            if scope == Scope::This && rid.is_some() {
                if let Some(text) = before {
                    let after = a.store.seen_of(&uid);
                    a.push_undo(Undo::Text {
                        uid: uid.clone(),
                        text,
                        after,
                    });
                }
                a.toast(t("Occurrence removed"), 2, "undo");
            } else {
                a.push_undo(Undo::Trashed { uid: uid.clone() });
                a.toast(t("Moved to the trash"), 2, "undo");
            }
            a.sel = None;
            if a.draft.uid.as_deref() == Some(uid.as_str()) {
                a.draft.open = false;
                a.ui.set_sheet_open(false);
            }
        }
        Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
    }
    view::refresh_all(app);
    app.borrow().ui.invoke_focus_keys();
}

/// Moves an event or occurrence to a new start (V, Alt+arrows, the keypad).
fn move_to(app: &Shared, id: &str, to: Moment) {
    edit_times(
        app,
        id,
        Some(to),
        None,
        Some(tf("Moved to {}", &[&view::day_text(to.date())])),
    );
}

/// New times for an event or occurrence (V, Alt+arrows, `[` `]`, a drag):
/// a repeat's occurrence changes alone, `U` puts it back, `note` toasts
/// with Undo.
fn edit_times(
    app: &Shared,
    id: &str,
    start: Option<Moment>,
    end: Option<Moment>,
    note: Option<String>,
) -> bool {
    let (uid, rid) = {
        let (u, r) = glasslet_shell::id::split(id);
        (u.to_string(), r.map(str::to_string))
    };
    let recurring = app
        .borrow()
        .store
        .item(&uid)
        .is_some_and(|i| i.event.recurring());
    let scope = if recurring && rid.is_some() {
        Scope::This
    } else {
        Scope::All
    };
    let before = app.borrow().store.text_of(&uid);
    let r = app.borrow_mut().store.edit(
        id,
        scope,
        &Change {
            start,
            end,
            ..Change::default()
        },
        now_ms(),
    );
    let ok = match r {
        Ok(shown) => {
            let mut a = app.borrow_mut();
            if let Some(text) = before {
                let after = a.store.seen_of(&uid);
                a.push_undo(Undo::Text { uid, text, after });
            }
            a.sel = Some(shown);
            if let Some(n) = note {
                a.toast(&n, 0, "undo");
            }
            true
        }
        Err(e) => {
            app.borrow_mut().toast(&werr(&e), 1, "");
            false
        }
    };
    view::refresh_all(app);
    ok
}

fn occurrence_start(app: &Shared, id: &str) -> Option<Moment> {
    let a = app.borrow();
    let (it, rid) = a.store.resolve(id).ok()?;
    match rid {
        Some(r) => expand::find(&it.event, &r).map(|o| o.start),
        None => Some(it.event.start),
    }
}

/// An occurrence's start instant (ms).
fn occurrence_ms(app: &Shared, id: &str) -> Option<i64> {
    let a = app.borrow();
    let (it, rid) = a.store.resolve(id).ok()?;
    match rid {
        Some(r) => expand::find(&it.event, &r).map(|o| o.start_ms),
        None => Some(it.event.start.ms(&it.event.zone)),
    }
}

fn shift(m: Moment, days: i64, mins: i64) -> Moment {
    match m {
        Moment::Day(d) => Moment::Day(d.add_days(days + mins / 1440)),
        Moment::At(w) => Moment::At(w.add_secs(days * 86_400 + mins * 60)),
    }
}

/// `[` `]`: shorter / longer by 30 minutes (all-day: a day).
fn resize(app: &Shared, more: bool) -> bool {
    let Some(id) = selected_event(app) else {
        return false;
    };
    let Some(occ) = ({
        let a = app.borrow();
        a.store.resolve(&id).ok().and_then(|(it, rid)| match rid {
            Some(r) => expand::find(&it.event, &r),
            None => expand::occurrences(
                &it.event,
                it.event.start.ms(&it.event.zone) - 1,
                it.event.end.ms(&it.event.zone) + 1,
            )
            .into_iter()
            .next(),
        })
    }) else {
        return false;
    };
    let end = match (occ.start, occ.end) {
        (Moment::Day(s), Moment::Day(e)) => Moment::Day(if more {
            e.add_days(1)
        } else {
            e.add_days(-1).max(s.add_days(1))
        }),
        (Moment::At(s), Moment::At(e)) => {
            let n = if more {
                e.add_secs(1800)
            } else {
                e.add_secs(-1800)
            };
            Moment::At(if n.secs() - s.secs() < 900 {
                s.add_secs(900)
            } else {
                n
            })
        }
        _ => return false,
    };
    edit_times(app, &id, None, Some(end), None);
    true
}

fn copy(app: &Shared) -> bool {
    let Some(id) = selected_event(app) else {
        return false;
    };
    let ev = {
        let a = app.borrow();
        let Ok((it, rid)) = a.store.resolve(&id) else {
            return false;
        };
        let mut ev = it.event.clone();
        if let Some(o) = rid.as_deref().and_then(|r| expand::find(&it.event, r)) {
            ev.start = o.start;
            ev.end = o.end;
            ev.title = o.title;
        }
        ev
    };
    let mut a = app.borrow_mut();
    a.toast(&tf("Copied: {}", &[&ev.title]), 0, "");
    a.clip = Some(ev);
    true
}

/// A copy of the copied event on the picked day (one time, same hours).
fn paste(app: &Shared) -> bool {
    let Some(ev) = app.borrow().clip.clone() else {
        return false;
    };
    let day = app.borrow().cursor;
    let len = ev.length_secs();
    let start = match ev.start {
        Moment::Day(_) => Moment::Day(day),
        Moment::At(w) => Moment::At(Wall { date: day, ..w }),
    };
    let end = match start {
        Moment::Day(d) => Moment::Day(d.add_days((len / 86_400).max(1))),
        Moment::At(w) => Moment::At(w.add_secs(len)),
    };
    let mut n = Event::new("", &ev.title, start, end, ev.zone.clone());
    n.location.clone_from(&ev.location);
    n.note.clone_from(&ev.note);
    n.reminders.clone_from(&ev.reminders);
    n.tags.clone_from(&ev.tags);
    let cal = {
        let a = app.borrow();
        a.store
            .resolve(&ev.uid)
            .map(|(i, _)| i.cal.clone())
            .ok()
            .or_else(|| a.store.default_cal().map(|c| c.id.clone()))
    };
    let Some(cal) = cal else { return false };
    let r = app.borrow_mut().store.create(&cal, n, now_ms());
    match r {
        Ok(uid) => {
            let mut a = app.borrow_mut();
            let uid = key_of(&a, &uid);
            a.push_undo(Undo::Created { uid: uid.clone() });
            a.sel = Some(uid);
            a.toast(t("Pasted"), 0, "undo");
        }
        Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
    }
    view::refresh_all(app);
    true
}

// ---------------------------------------------------------------- pop-ups

/// A phone has no keyboard: drop the trailing key hint, "Move (V)" → "Move".
fn menu_label(l: &str) -> &str {
    if !platform::MOBILE || !l.ends_with(')') {
        return l;
    }
    l.rfind(" (").map_or(l, |i| &l[..i])
}

fn popup(app: &Shared, kind: &str, id: &str, items: Vec<(&str, &str)>, at: Option<(f32, f32)>) {
    let a = &mut *app.borrow_mut();
    a.popup = (kind.into(), id.into());
    let entries: Vec<MenuEntry> = items
        .iter()
        .map(|(i, l)| MenuEntry {
            id: (*i).into(),
            label: menu_label(l).into(),
            caption: SharedString::new(),
            separator: i.is_empty(),
            danger: *i == "delete" || *i == "all-delete",
            key: SharedString::new(),
            ..MenuEntry::default()
        })
        .collect();
    a.ui.set_popup_items(model(entries));
    let size =
        a.ui.window()
            .size()
            .to_logical(a.ui.window().scale_factor());
    let (x, y) = at.unwrap_or((size.width / 2.0 - 90.0, size.height / 3.0));
    a.ui.set_popup_x(x);
    a.ui.set_popup_y(y);
    a.ui.set_popup_open(true);
}

/// The ⋯ menu of an event (O, the menu key, a right click): everything that
/// is only in a menu has a key here (§9).
fn event_menu(app: &Shared, id: &str, at: Option<(f32, f32)>) {
    if let Some(tid) = id.strip_prefix("todo:") {
        popup(
            app,
            "todo",
            tid,
            vec![
                ("done", t("Done / not done")),
                ("open-todo", t("Open in Todo")),
            ],
            at,
        );
        return;
    }
    let recurring = app
        .borrow()
        .store
        .resolve(id)
        .is_ok_and(|(i, _)| i.event.recurring());
    let mut items = vec![
        ("open", t("Open")),
        ("move", t("Move (V)")),
        ("copy", t("Copy (Ctrl+C)")),
        ("duplicate", t("Duplicate")),
    ];
    if app.borrow().todo.available() {
        items.push(("todo", t("Make a task")));
    }
    if recurring {
        items.push(("skip", t("Skip this occurrence")));
    }
    let conflict = {
        let a = app.borrow();
        a.store
            .resolve(id)
            .is_ok_and(|(i, _)| a.store.is_conflict(&i.cal, &i.event.uid))
    };
    if conflict {
        items.push(("keep", t("Keep this copy (other copy to the trash)")));
    }
    items.push(("cal", t("Move to calendar…")));
    items.push(("", ""));
    items.push(("delete", t("To the trash")));
    popup(app, "event", id, items, at);
}

fn popup_chose(app: &Shared, choice: &str) {
    let (kind, id) = app.borrow().popup.clone();
    // The details card's own menu: what it chose replaces the card.
    if kind == "event" {
        pointer::close_cards(app);
    }
    match (kind.as_str(), choice) {
        ("event", "open") => {
            sheet::open_id(app, &id);
        }
        ("event", "move") => start_move(app, &id),
        ("event", "copy") => {
            app.borrow_mut().sel = Some(id);
            copy(app);
        }
        ("event", "duplicate") => {
            app.borrow_mut().sel = Some(id.clone());
            copy(app);
            paste(app);
        }
        ("event", "skip") => delete(app, &id, Some(Scope::This)),
        ("event", "delete") => delete(app, &id, None),
        ("event", "keep") => {
            let file = {
                let a = app.borrow();
                a.store.resolve(&id).map(|(i, _)| i.file.clone()).ok()
            };
            if let Some(f) = file {
                let r = app.borrow_mut().store.keep_conflict(&f, now_ms());
                if let Err(e) = r {
                    app.borrow_mut().toast(&werr(&e), 1, "");
                }
                view::refresh_all(app);
            }
        }
        ("event", "cal") => {
            let cals: Vec<(String, String)> = app
                .borrow()
                .store
                .cals
                .iter()
                .map(|c| (c.id.clone(), c.name.clone()))
                .collect();
            let items: Vec<(&str, &str)> =
                cals.iter().map(|(i, n)| (i.as_str(), n.as_str())).collect();
            popup(app, "to-cal", &id, items, None);
        }
        ("event", "todo") => make_task(app, &id),
        ("to-cal", c) => {
            let uid = glasslet_shell::id::split(&id).0.to_string();
            let from = app
                .borrow()
                .store
                .item(&uid)
                .map(|i| i.cal.clone())
                .unwrap_or_default();
            let r = app.borrow_mut().store.move_to_cal(&uid, c, now_ms());
            match r {
                Ok(()) => {
                    let mut a = app.borrow_mut();
                    // Its key names the new calendar now.
                    a.sel = Some(a.store.in_cal(&id, c));
                    let uid = a.store.in_cal(&uid, c);
                    a.push_undo(Undo::Moved { uid, cal: from });
                }
                Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
            }
            view::refresh_all(app);
        }
        ("delete", "this") => delete(app, &id, Some(Scope::This)),
        ("delete", "all") => delete(app, &id, Some(Scope::All)),
        ("todo", "done") => check_task(app, &id),
        ("todo", "open-todo") => {
            glasslet_shell::reminders::open(&glasslet_shell::reminders::Open {
                app: "todo".into(),
                id,
            });
        }
        ("cell", "new") => pointer::quick_card_on_cursor(app),
        ("cal-add", "new-cal") => cal_act(app, "add", ""),
        ("cal-add", "accounts") => show_page(app, "settings"),
        ("cell", "new-all-day") => {
            let d = app.borrow().cursor;
            sheet::open_new(app, Moment::Day(d), None, "", None);
        }
        ("cell", "paste") => {
            paste(app);
        }
        ("repeat", r) => sheet::set_repeat(app, r),
        ("cal-menu", c) => cal_menu_chose(app, &id, c),
        ("settings", v) => setting_value(app, &id, v),
        ("account", "sync") => sync::start(app, true),
        ("account", "remove") => {
            let mut a = app.borrow_mut();
            a.confirm = format!("acct-rm:{id}");
            a.ui.set_confirm_title(t("Remove this account?").into());
            a.ui.set_confirm_text(
                t("Its calendars stay here but stop syncing. Nothing changes in the cloud.").into(),
            );
            a.ui.set_confirm_danger(true);
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id(a.confirm.clone().into());
        }
        _ => {}
    }
}

fn make_task(app: &Shared, id: &str) {
    let r = {
        let a = app.borrow();
        let Ok((it, rid)) = a.store.resolve(id) else {
            return;
        };
        let start = rid
            .as_deref()
            .and_then(|r| expand::find(&it.event, r))
            .map_or(it.event.start, |o| o.start);
        let time = match start {
            Moment::At(w) => Some((w.h, w.m)),
            Moment::Day(_) => None,
        };
        a.todo.create(
            &it.event.title,
            start.date(),
            time,
            // Links between apps name the event by its UID alone.
            &glasslet_todo_core::Link::new("day", a.store.split_key(id).1).uri(),
        )
    };
    match r {
        Ok(_) => app.borrow_mut().toast(t("Task made"), 0, ""),
        Err(e) => app.borrow_mut().toast(&e, 1, ""),
    }
}

fn check_task(app: &Shared, tid: &str) {
    let done = {
        let a = app.borrow();
        let today = today();
        a.todo
            .due_between(today.add_days(-400), today.add_days(400))
            .into_iter()
            .find(|t| t.id == tid)
            .map(|t| (t.done, t.due))
    };
    let Some((was, due)) = done else { return };
    let r = app.borrow().todo.set_done(tid, Some(due), !was);
    if let Err(e) = r {
        app.borrow_mut().toast(&e, 1, "");
    }
    view::refresh_all(app);
}

fn start_move(app: &Shared, id: &str) {
    let Some(stored) = occurrence_start(app, id) else {
        return;
    };
    // Shown in local time, as the grid draws it (agy #3).
    let from = match stored {
        Moment::At(_) => occurrence_ms(app, id).map_or(stored, |ms| {
            Moment::At(glasslet_day_core::time::from_ms(ms, &Zone::Floating))
        }),
        m @ Moment::Day(_) => m,
    };
    {
        let mut a = app.borrow_mut();
        a.moving = Some(Moving {
            id: id.to_string(),
            from,
            to: from,
            stored,
        });
        a.sel = Some(id.to_string());
        a.ui.set_day_open(false);
        a.ui.set_moving(true);
    }
    moving_text(app);
    view::refresh_all(app);
}

fn moving_text(app: &Shared) {
    let a = app.borrow();
    if let Some(m) = &a.moving {
        let when = match m.to {
            Moment::Day(d) => view::day_text_y(d),
            Moment::At(w) => format!(
                "{} {}",
                view::day_text_y(w.date),
                view::hm(w.h, w.m, a.shared.h24)
            ),
        };
        let text = if platform::MOBILE {
            tf("Tap where it goes · Back: cancel · {}", &[&when])
        } else {
            tf(
                "Moving to {} · arrows move · Enter: here · Esc: back",
                &[&when],
            )
        };
        a.ui.set_moving_text(text.into());
    }
}

fn move_step(app: &Shared, days: i64, mins: i64) {
    {
        let mut a = app.borrow_mut();
        let Some(m) = a.moving.as_mut() else { return };
        m.to = shift(m.to, days, mins);
        let d = m.to.date();
        a.cursor = d;
    }
    let d = app.borrow().cursor;
    let month = app.borrow().month;
    if view::is_grid(&app.borrow().settings.view) {
        moving_text(app);
        set_cursor(app, d);
        return;
    }
    if (d.y, d.m) != month {
        set_month(app, d.y, d.m, if days > 0 { 1 } else { -1 });
    }
    moving_text(app);
    view::refresh_month(app);
}

fn finish_move(app: &Shared, keep: bool) {
    let m = {
        let mut a = app.borrow_mut();
        a.ui.set_moving(false);
        a.moving.take()
    };
    if let Some(m) = m {
        if keep && m.to != m.from {
            move_to(
                app,
                &m.id,
                glasslet_day_core::drag::retime(m.stored, m.from, m.to),
            );
        } else {
            let d = m.from.date();
            set_cursor(app, d);
        }
    }
    view::refresh_all(app);
}

// ---------------------------------------------------------------- new events

fn new_on_cursor(app: &Shared, text: Option<&str>) {
    open_quick(app, "add");
    if let Some(t) = text {
        app.borrow().ui.set_quick_text(t.into());
        quick_edited(app, t);
    }
}

fn open_quick(app: &Shared, mode: &str) {
    {
        let mut a = app.borrow_mut();
        a.quick_mode = mode.into();
        a.ui.set_quick_kind(mode.split(':').next().unwrap_or(mode).into());
        a.ui.set_day_open(false);
        // The side panel would cover the line (rename from its menu, agy Day #11).
        if a.ui.get_panel_mode() {
            a.ui.set_cals_open(false);
        }
        a.ui.set_quick_open(true);
        if mode == "search" {
            a.ui.set_quick_text(a.search.clone().into());
        }
    }
    let w = app.borrow().ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(20), move || {
        if let Some(ui) = w.upgrade() {
            ui.invoke_focus_quick();
        }
    });
    let t0 = app.borrow().ui.get_quick_text().to_string();
    quick_edited(app, &t0);
}

/// Renaming a calendar uses the quick line (F2, the calendar's menu).
fn start_rename(app: &Shared, id: &str, name: &str) {
    app.borrow().ui.set_quick_text(name.into());
    open_quick(app, &format!("rename:{id}"));
}

fn quick_defaults(app: &Shared) -> Defaults {
    let a = app.borrow();
    let time = (view::grid_on(&a) && a.slot_shown)
        .then(|| (to_int::<u8>(a.slot_min / 60), to_int::<u8>(a.slot_min % 60)));
    Defaults {
        date: a.cursor,
        time,
        minutes: to_int::<u32>(a.settings.minutes),
    }
}

/// Adding a CalDAV account asks in the quick line: the address (unless
/// known), the user, then the app password (hidden).
fn ask_caldav(app: &Shared, url: &str) {
    if platform::MOBILE {
        return;
    }
    // The quick line is on the main page.
    app.borrow().ui.set_page(SharedString::new());
    app.borrow().ui.set_quick_text(SharedString::new());
    app.borrow().ui.set_quick_secret(false);
    if url.is_empty() {
        open_quick(app, "dav-url");
    } else {
        open_quick(app, &format!("dav-user:{url}"));
    }
}

fn quick_edited(app: &Shared, text: &str) {
    let mode = app.borrow().quick_mode.clone();
    app.borrow().ui.set_quick_plain(mode == "add");
    if mode.starts_with("dav-") {
        let a = app.borrow();
        a.ui.set_quick_chips(model(vec![]));
        let hint = if mode == "dav-url" {
            t("CalDAV address (https://…) · Enter: next · Esc cancels").to_string()
        } else if let Some(url) = mode.strip_prefix("dav-user:") {
            tf("User name for {} · Enter: next", &[url])
        } else {
            t("App password (hidden; kept in the system keychain) · Enter signs in").to_string()
        };
        a.ui.set_quick_hint(hint.into());
        return;
    }
    if app.borrow().quick_mode.starts_with("rename:") {
        let a = app.borrow();
        a.ui.set_quick_chips(model(vec![]));
        a.ui.set_quick_hint(t("Calendar name · Enter keeps · Esc cancels").into());
        return;
    }
    if app.borrow().quick_mode == "search" {
        app.borrow_mut().search = text.trim().to_string();
        if app.borrow().settings.view != "list" {
            let prev = app.borrow().settings.view.clone();
            app.borrow_mut().search_prev_view = Some(prev);
            set_view(app, "list");
        }
        view::refresh_header(app);
        view::refresh_list(app);
        app.borrow().ui.set_quick_chips(model(vec![]));
        app.borrow()
            .ui
            .set_quick_hint(t("Search: titles and places · Esc clears").into());
        return;
    }
    if text.trim().is_empty() {
        let a = app.borrow();
        a.ui.set_quick_chips(model(vec![]));
        // Touch: no Ctrl key to name.
        let hint = if platform::MOBILE {
            "On {} · Enter adds"
        } else {
            "On {} · Enter adds · Ctrl+E: more"
        };
        a.ui.set_quick_hint(tf(hint, &[&view::day_text(a.cursor)]).into());
        return;
    }
    let d = quick_defaults(app);
    let q = quick::parse(text, civil_now(), &d);
    let h24 = app.borrow().shared.h24;
    let when = match (q.start, q.end) {
        (Moment::Day(a), Moment::Day(b)) if b.days() - a.days() > 1 => {
            format!("{} – {}", view::day_text(a), view::day_text(b.add_days(-1)))
        }
        (Moment::Day(a), _) => format!("{} · {}", view::day_text(a), t("All day")),
        (Moment::At(a), Moment::At(b)) => format!(
            "{} {}–{}",
            view::day_text(a.date),
            view::hm(a.h, a.m, h24),
            view::hm(b.h, b.m, h24)
        ),
        _ => String::new(),
    };
    let mut chips = vec![QuickChip {
        kind: "when".into(),
        text: when.into(),
        alt: false,
    }];
    for alt in &q.alts {
        if let Moment::At(w) = alt {
            chips.push(QuickChip {
                kind: "alt".into(),
                text: format!("↓ {}", view::hm(w.h, w.m, h24)).into(),
                alt: true,
            });
        }
    }
    if let Some(c) = &q.cal {
        let known = app.borrow().store.find_cal(c).map(|x| x.name.clone());
        let label = match known {
            Some(n) => format!("@{n}"),
            None => tf("@{} (new calendar)", &[c]),
        };
        chips.push(QuickChip {
            kind: "cal".into(),
            text: label.into(),
            alt: false,
        });
    }
    for tg in &q.tags {
        chips.push(QuickChip {
            kind: "tag".into(),
            text: format!("#{tg}").into(),
            alt: false,
        });
    }
    let a = app.borrow();
    a.ui.set_quick_chips(model(chips));
    a.ui.set_quick_hint(if q.title.is_empty() {
        t("Then a title").into()
    } else {
        format!("“{}”", q.title).into()
    });
}

/// Removes what a chip read: its words become title text in quotes.
fn quick_chip(app: &Shared, i: i32) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let q = quick::parse(&text, civil_now(), &quick_defaults(app));
    let kind = app
        .borrow()
        .ui
        .get_quick_chips()
        .row_data(to_index(i))
        .map(|c| c.kind.to_string())
        .unwrap_or_default();
    if kind == "alt" {
        // The other reading: write the hour as 24-hour time.
        if let Some(Moment::At(w)) = q.alts.first() {
            let spans: Vec<_> = q
                .chips
                .iter()
                .filter(|(c, _)| *c == quick::Chip::When)
                .flat_map(|(_, r)| r.clone())
                .collect();
            let new = replace_spans(&text, &spans, &format!("{} {:02}:{:02}", w.date, w.h, w.m));
            app.borrow().ui.set_quick_text(new.clone().into());
            quick_edited(app, &new);
        }
        return;
    }
    let want = match kind.as_str() {
        "when" => vec![quick::Chip::When, quick::Chip::Span],
        "cal" => q
            .chips
            .iter()
            .filter(|(c, _)| matches!(c, quick::Chip::Cal(_)))
            .map(|(c, _)| c.clone())
            .collect(),
        "tag" => {
            let label = app
                .borrow()
                .ui
                .get_quick_chips()
                .row_data(to_index(i))
                .map(|c| c.text.trim_start_matches('#').to_string())
                .unwrap_or_default();
            q.chips
                .iter()
                .filter(|(c, _)| matches!(c, quick::Chip::Tag(n) if *n == label))
                .map(|(c, _)| c.clone())
                .take(1)
                .collect()
        }
        _ => vec![],
    };
    let spans: Vec<std::ops::Range<usize>> = q
        .chips
        .iter()
        .filter(|(c, _)| want.contains(c))
        .flat_map(|(_, r)| r.clone())
        .collect();
    let mut out = text.clone();
    let mut sorted = spans.clone();
    sorted.sort_by_key(|r| std::cmp::Reverse(r.start));
    for r in sorted {
        let piece = text[r.clone()].trim_start_matches(['@', '#']).to_string();
        out.replace_range(r, &format!("\"{piece}\""));
    }
    app.borrow().ui.set_quick_text(out.clone().into());
    quick_edited(app, &out);
}

fn replace_spans(text: &str, spans: &[std::ops::Range<usize>], with: &str) -> String {
    let rest = glasslet_cal_core::when::cut(text, spans);
    format!("{with} {rest}").trim().to_string()
}

fn quick_done(app: &Shared, ok: bool) {
    let mode = app.borrow().quick_mode.clone();
    if mode.starts_with("dav-") {
        let text = app.borrow().ui.get_quick_text().to_string();
        let next = if !ok || text.trim().is_empty() {
            None
        } else if mode == "dav-url" {
            Some(format!("dav-user:{}", text.trim()))
        } else if let Some(url) = mode.strip_prefix("dav-user:") {
            Some(format!("dav-pw:{url}\n{}", text.trim()))
        } else {
            if let Some((url, user)) = mode
                .strip_prefix("dav-pw:")
                .and_then(|r| r.split_once('\n'))
            {
                sync::add_caldav(app, url.to_string(), user.to_string(), text.clone());
            }
            None
        };
        {
            let a = app.borrow();
            a.ui.set_quick_text(SharedString::new());
            a.ui.set_quick_secret(next.as_deref().is_some_and(|n| n.starts_with("dav-pw:")));
        }
        if let Some(n) = next {
            open_quick(app, &n);
        } else {
            let mut a = app.borrow_mut();
            a.quick_mode = "add".into();
            a.ui.set_quick_kind("add".into());
            a.ui.set_quick_open(false);
            a.ui.invoke_focus_keys();
        }
        return;
    }
    if let Some(cal) = mode.strip_prefix("rename:") {
        let name = app.borrow().ui.get_quick_text().trim().to_string();
        if ok && !name.is_empty() {
            let r = app.borrow_mut().store.cal_rename(cal, &name);
            if let Err(e) = r {
                app.borrow_mut().toast(&werr(&e), 1, "");
            }
        }
        {
            let mut a = app.borrow_mut();
            a.quick_mode = "add".into();
            a.ui.set_quick_kind("add".into());
            a.ui.set_quick_text(SharedString::new());
            a.ui.set_quick_open(false);
        }
        view::refresh_all(app);
        app.borrow().ui.invoke_focus_keys();
        return;
    }
    if mode == "search" {
        if ok {
            app.borrow().ui.invoke_focus_keys();
        } else {
            let empty = app.borrow().search.is_empty();
            if empty {
                app.borrow().ui.set_quick_open(false);
                app.borrow().ui.invoke_focus_keys();
                // Back to the view before the search (§11).
                let prev = app.borrow_mut().search_prev_view.take();
                if let Some(v) = prev {
                    set_view(app, &v);
                }
                app.borrow_mut().quick_mode = "add".into();
                app.borrow().ui.set_quick_kind("add".into());
            } else {
                app.borrow_mut().search.clear();
                app.borrow().ui.set_quick_text(SharedString::new());
                quick_edited(app, "");
            }
        }
        view::refresh_all(app);
        return;
    }
    if !ok {
        // Esc: closes; the text stays for next time (§4).
        app.borrow().ui.set_quick_open(false);
        app.borrow().ui.invoke_focus_keys();
        return;
    }
    let text = app.borrow().ui.get_quick_text().to_string();
    if text.trim().is_empty() {
        return;
    }
    let q = quick::parse(&text, civil_now(), &quick_defaults(app));
    let now = now_ms();
    let cal = {
        let q_cal = q.cal.clone();
        let found = q_cal
            .as_ref()
            .and_then(|c| app.borrow().store.find_cal(c).map(|x| x.id.clone()));
        match (q_cal, found) {
            (_, Some(id)) => Ok(id),
            (Some(name), None) => app.borrow_mut().store.cal_add(&name, "azalea"),
            (None, None) => app.borrow_mut().store.ensure_calendar(t("My events")),
        }
    };
    let cal = match cal {
        Ok(c) => c,
        Err(e) => {
            app.borrow_mut().toast(&werr(&e), 1, "");
            return;
        }
    };
    let zone = if matches!(q.start, Moment::Day(_)) {
        Zone::Floating
    } else {
        Zone::system()
    };
    let mut ev = Event::new(
        "",
        if q.title.is_empty() {
            t("(No title)")
        } else {
            &q.title
        },
        q.start,
        q.end,
        zone,
    );
    ev.tags.clone_from(&q.tags);
    let remind = app.borrow().settings.remind.clone();
    if let Some(r) = glasslet_day_core::Remind::parse(&remind)
        .filter(|_| !remind.is_empty() && matches!(q.start, Moment::At(_)))
    {
        ev.reminders = vec![r];
    }
    let r = app.borrow_mut().store.create(&cal, ev, now);
    match r {
        Ok(uid) => {
            {
                let mut a = app.borrow_mut();
                let uid = key_of(&a, &uid);
                a.push_undo(Undo::Created { uid: uid.clone() });
                a.sel = Some(uid);
                a.ui.set_quick_text(SharedString::new());
                a.toast(
                    &tf("Added on {}", &[&view::day_text(q.start.date())]),
                    0,
                    "undo",
                );
            }
            set_cursor(app, q.start.date());
            quick_edited(app, "");
        }
        Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
    }
    view::refresh_all(app);
}

fn quick_to_sheet(app: &Shared) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let q = quick::parse(&text, civil_now(), &quick_defaults(app));
    let cal = q
        .cal
        .as_ref()
        .and_then(|c| app.borrow().store.find_cal(c).map(|x| x.id.clone()));
    {
        let a = app.borrow();
        a.ui.set_quick_open(false);
        a.ui.set_quick_text(SharedString::new());
    }
    sheet::open_new(app, q.start, Some(q.end), &q.title, cal);
}

// ---------------------------------------------------------------- date picker, keypad

fn dp_open(app: &Shared, for_: &str, d: Date) {
    {
        let mut a = app.borrow_mut();
        a.dp_for = for_.into();
        a.dp_month = (d.y, d.m);
        a.ui.set_dp_can_clear(false);
    }
    dp_fill(app, Some(d));
    app.borrow().ui.set_dp_open(true);
    let w = app.borrow().ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(20), move || {
        if let Some(ui) = w.upgrade() {
            ui.invoke_focus_dp();
        }
    });
}

fn dp_fill(app: &Shared, cursor_on: Option<Date>) {
    let a = app.borrow();
    let (y, m) = a.dp_month;
    let grid = glasslet_cal_core::month_grid(y, m, a.shared.week_start);
    let picked = match a.dp_for.as_str() {
        "start" => Some(sheet::start_moment_of(&a.draft)),
        "end" => Some(sheet::end_day_of(&a.draft)),
        _ => Some(a.cursor),
    };
    let cells = view::date_cells(&a, y, m, picked, a.settings.lunar > 0);
    a.ui.set_dp_cells(model(cells));
    a.ui.set_dp_title(view::month_title(y, m).into());
    if let Some(c) = cursor_on
        && let Some(i) = grid.iter().position(|x| *x == c)
    {
        a.ui.set_dp_cursor(to_int::<i32>(i));
    }
}

fn dp_pick(app: &Shared, d: Date) {
    let for_ = app.borrow().dp_for.clone();
    app.borrow().ui.set_dp_open(false);
    match for_.as_str() {
        "goto" => {
            set_cursor(app, d);
            let mut a = app.borrow_mut();
            a.list_from = d;
            a.list_to = d.add_days(60);
            drop(a);
            view::refresh_all(app);
            app.borrow().ui.invoke_focus_keys();
        }
        "start" => {
            let m = match sheet::start_moment(app) {
                Moment::Day(_) => Moment::Day(d),
                Moment::At(w) => Moment::At(Wall { date: d, ..w }),
            };
            sheet::set_time(app, "start", m);
        }
        "end" => {
            let m = match sheet::end_moment(app) {
                Moment::Day(_) => Moment::Day(d),
                Moment::At(w) => Moment::At(Wall { date: d, ..w }),
            };
            sheet::set_time(app, "end", m);
        }
        _ => {}
    }
}

fn tk_open(app: &Shared, for_: &str, title: &str) {
    let mut a = app.borrow_mut();
    a.tk_for = for_.into();
    a.tk_digits.clear();
    a.ui.set_tk_title(title.into());
    a.ui.set_tk_text("--:--".into());
    a.ui.set_tk_open(true);
}

fn tk_key(app: &Shared, k: &str) {
    match k {
        "cancel" => {
            app.borrow().ui.set_tk_open(false);
            app.borrow().ui.invoke_focus_sheet();
        }
        "back" => {
            app.borrow_mut().tk_digits.pop();
        }
        "ok" => {
            let digits = app.borrow().tk_digits.clone();
            let (h, m) = match digits.len() {
                1 | 2 => (digits.parse::<u8>().unwrap_or(0), 0),
                3 => (
                    digits[..1].parse::<u8>().unwrap_or(0),
                    digits[1..].parse::<u8>().unwrap_or(0),
                ),
                4 => (
                    digits[..2].parse::<u8>().unwrap_or(0),
                    digits[2..].parse::<u8>().unwrap_or(0),
                ),
                _ => return,
            };
            if h > 23 || m > 59 {
                app.borrow_mut().toast(t("Not a time"), 1, "");
                return;
            }
            let for_ = app.borrow().tk_for.clone();
            app.borrow().ui.set_tk_open(false);
            let base = if for_ == "start" {
                sheet::start_moment(app)
            } else {
                sheet::end_moment(app)
            };
            let date = match base {
                Moment::At(w) => w.date,
                Moment::Day(d) => d,
            };
            sheet::set_time(app, &for_, Moment::At(Wall::new(date, h, m)));
            app.borrow().ui.invoke_focus_sheet();
            return;
        }
        d if d.chars().all(|c| c.is_ascii_digit()) => {
            let mut a = app.borrow_mut();
            for c in d.chars() {
                if a.tk_digits.len() < 4 {
                    a.tk_digits.push(c);
                }
            }
        }
        _ => {}
    }
    let a = app.borrow();
    let dg = &a.tk_digits;
    let shown = match dg.len() {
        0 => "--:--".to_string(),
        1 | 2 => format!("{dg}:--"),
        3 => format!("{}:{}", &dg[..1], &dg[1..]),
        _ => format!("{}:{}", &dg[..2], &dg[2..]),
    };
    a.ui.set_tk_text(shown.into());
}

// ---------------------------------------------------------------- keys

fn key(app: &Shared, k: &str) -> bool {
    if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
        eprintln!("key {k:?}");
    }
    // Esc while dragging: all back (GCAL-PARITY B.2).
    if k == "drag-cancel" {
        return pointer::cancel(app);
    }
    if pointer::is_dragging(app) {
        return true;
    }
    // V: the arrows move the event (§9).
    if app.borrow().moving.is_some() {
        let grid = view::is_grid(&app.borrow().settings.view);
        let timed = app
            .borrow()
            .moving
            .as_ref()
            .is_some_and(|m| matches!(m.to, Moment::At(_)));
        match k {
            "left" => move_step(app, -1, 0),
            "right" => move_step(app, 1, 0),
            "up" if grid && timed => move_step(app, 0, -30),
            "down" if grid && timed => move_step(app, 0, 30),
            "up" => move_step(app, -7, 0),
            "down" => move_step(app, 7, 0),
            "[" => move_step(app, 0, -30),
            "]" => move_step(app, 0, 30),
            "enter" => finish_move(app, true),
            "move-cancel" | "v" => finish_move(app, false),
            _ => return true,
        }
        return true;
    }
    // The calendar panel's keys while it is open (§6): ↑ ↓ pick, Space shows/hides.
    if app.borrow().ui.get_cals_open() && matches!(k, "up" | "down" | "space" | "o") {
        let (n, sel) = {
            let a = app.borrow();
            (to_int::<i32>(a.store.cals.len()), a.ui.get_cal_sel())
        };
        match k {
            "up" => app.borrow().ui.set_cal_sel((sel - 1).max(0)),
            "down" => app.borrow().ui.set_cal_sel((sel + 1).min(n - 1).max(0)),
            // Menu / O: the selected calendar's ⋮ (beside the side bar).
            "o" => {
                let id = app
                    .borrow()
                    .store
                    .cals
                    .get(to_int::<usize>(sel.max(0)))
                    .map(|c| c.id.clone());
                if let Some(id) = id {
                    let y = 200 + sel.max(0) * 32;
                    cal_act(app, &format!("menu:240:{y}"), &id);
                }
            }
            _ => {
                let id = app
                    .borrow()
                    .store
                    .cals
                    .get(to_int::<usize>(sel.max(0)))
                    .map(|c| c.id.clone());
                if let Some(id) = id {
                    cal_act(app, "toggle", &id);
                }
            }
        }
        return true;
    }
    // A key acts on the calendar, so the details card goes (agy #9); `E`
    // opens its event, and the look changes nothing under it.
    if !matches!(k, "e" | "edit" | "look") {
        pointer::close_cards(app);
    }
    let compact = app.borrow().compact;
    let month = app.borrow().settings.view == "month" && !compact;
    let day_open = app.borrow().ui.get_day_open();
    let grid = view::grid_on(&app.borrow());
    match k {
        // Google Calendar's keys: 1/D day, 2/W week, 3/M month, 4/X 4 days, 5/A list.
        "d" | "1" => set_view(app, "day"),
        "w" | "2" => set_view(app, "week"),
        "m" | "3" => set_view(app, "month"),
        "x" | "4" => set_view(app, "4day"),
        "a" | "5" => set_view(app, "list"),
        "t" => go_today(app),
        // Google: K/P back, J/N ahead (`,` `.` PgUp PgDn stay).
        "," | "prev" | "k" | "p" => step_period(app, -1),
        "." | "next" | "j" | "n" => step_period(app, 1),
        "left" | "right" if grid => {
            let c = app.borrow().cursor;
            app.borrow_mut().sel = None;
            set_cursor(app, c.add_days(if k == "left" { -1 } else { 1 }));
        }
        "up" | "down" if grid => {
            {
                let mut a = app.borrow_mut();
                if a.slot_shown {
                    a.slot_min =
                        (a.slot_min + if k == "up" { -30 } else { 30 }).clamp(0, 23 * 60 + 30);
                }
                a.slot_shown = true;
            }
            select_at_slot(app);
            view::refresh_grid(app);
            keep_slot_in_view(app);
        }
        "enter" if grid => {
            if !open_selected(app) {
                new_on_cursor(app, None);
            }
        }
        "left" | "right" | "up" | "down" if month && !day_open => {
            let c = app.borrow().cursor;
            let n = match k {
                "left" => -1,
                "right" => 1,
                "up" => -7,
                _ => 7,
            };
            set_cursor(app, c.add_days(n));
        }
        "up" => return select_step(app, -1),
        "down" => return select_step(app, 1),
        "left" | "right" if day_open => {
            let c = app.borrow().cursor;
            set_cursor(app, c.add_days(if k == "left" { -1 } else { 1 }));
            app.borrow_mut().sel = None;
            view::refresh_day(app);
        }
        "enter" => {
            if month && !day_open {
                app.borrow_mut().sel = None;
                app.borrow().ui.set_day_open(true);
                view::refresh_day(app);
                select_step(app, 1);
            } else if !open_selected(app) {
                return false;
            }
        }
        // C: Google's new event (the quick-create pop-over); Q: the quick line.
        "c" | "new" => pointer::quick_card_on_cursor(app),
        "q" => new_on_cursor(app, None),
        "e" | "edit" => {
            // The details card's event first.
            if let Some(id) = pointer::card_id(app) {
                pointer::ev_act(app, "edit", 0.0, 0.0);
                let _ = id;
                return true;
            }
            return open_selected(app);
        }
        "o" => {
            let Some(id) = app.borrow().sel.clone() else {
                // A day's menu.
                popup(
                    app,
                    "cell",
                    "",
                    vec![
                        ("new", t("New event")),
                        ("new-all-day", t("New all-day event")),
                        ("paste", t("Paste (Ctrl+V)")),
                    ],
                    None,
                );
                return true;
            };
            event_menu(app, &id, None);
        }
        "space" => {
            let Some(sel) = app.borrow().sel.clone() else {
                return false;
            };
            if let Some(tid) = sel.strip_prefix("todo:") {
                check_task(app, tid);
            } else {
                return false;
            }
        }
        "delete" | "backspace" => {
            let Some(id) = selected_event(app) else {
                return false;
            };
            delete(app, &id, None);
        }
        "z" | "u" | "undo" => undo(app),
        "redo" => redo(app),
        "g" => {
            let c = app.borrow().cursor;
            dp_open(app, "goto", c);
        }
        "search" => open_quick(app, "search"),
        "b" => {
            let open = !app.borrow().ui.get_cals_open();
            app.borrow().ui.set_cals_open(open);
        }
        // Google's `+`: add a calendar (the panel opens with its choices).
        "+" | "cal-add" => {
            app.borrow().ui.set_cals_open(true);
            let x = {
                let a = app.borrow();
                // PopupMenu puts its right edge here: in the side bar or panel.
                let w =
                    a.ui.window()
                        .size()
                        .to_logical(a.ui.window().scale_factor())
                        .width;
                if a.ui.get_side_fits() {
                    236.0
                } else {
                    (w * 0.85).min(300.0)
                }
            };
            popup(
                app,
                "cal-add",
                "",
                vec![
                    ("new-cal", t("New calendar")),
                    ("accounts", t("Add an account (Settings)")),
                ],
                Some((x.max(8.0), 110.0)),
            );
        }
        "-" | "=" if grid => {
            let mut a = app.borrow_mut();
            let step = if k == "=" { 8 } else { -8 };
            a.settings.hour_h =
                (a.settings.hour_h + step).clamp(settings::HOUR_MIN, settings::HOUR_MAX);
            let h = a.settings.hour_h;
            a.ui.set_hour_h(to_f32(h));
            a.save_settings();
        }
        "l" => {
            let mut a = app.borrow_mut();
            a.settings.lunar = (a.settings.lunar + 1) % 3;
            let note = [
                t("Lunar dates: off"),
                t("Lunar dates: 1st and 15th"),
                t("Lunar dates: every day"),
            ][to_index(a.settings.lunar)];
            a.toast(note, 0, "");
            a.save_settings();
            drop(a);
            view::refresh_all(app);
        }
        "h" => {
            let mut a = app.borrow_mut();
            a.settings.holidays = !a.settings.holidays;
            a.save_settings();
            drop(a);
            view::refresh_all(app);
        }
        "i" => {
            let mut a = app.borrow_mut();
            a.settings.todos = !a.settings.todos;
            a.save_settings();
            drop(a);
            view::refresh_all(app);
        }
        "v" => {
            let Some(id) = selected_event(app) else {
                return false;
            };
            start_move(app, &id);
        }
        "[" => return resize(app, false),
        "]" => return resize(app, true),
        "alt-left" | "alt-right" | "alt-up" | "alt-down" => {
            let Some(id) = selected_event(app) else {
                return false;
            };
            let Some(from) = occurrence_start(app, &id) else {
                return false;
            };
            let to = match k {
                "alt-left" => shift(from, -1, 0),
                "alt-right" => shift(from, 1, 0),
                "alt-up" => shift(from, -7, 0),
                _ => shift(from, 7, 0),
            };
            move_to(app, &id, to);
            set_cursor(app, to.date());
        }
        "copy" => return copy(app),
        "paste" => return paste(app),
        "quick-sheet" => quick_to_sheet(app),
        "quick-alt" => {
            let has = app
                .borrow()
                .ui
                .get_quick_chips()
                .iter()
                .position(|c| c.kind == "alt");
            if let Some(i) = has {
                quick_chip(app, to_int::<i32>(i));
            }
        }
        "help" | "?" => show_page(app, "help"),
        // Google's R refreshes: sync now, then draw again.
        "sync" | "r" => {
            sync::start(app, true);
            view::refresh_all(app);
        }
        "settings" | "s" => show_page(app, "settings"),
        "look" => crate::platform::look::set_mode(crate::platform::look::next(
            crate::platform::look::current().0,
        )),
        "rename" => {
            let i = app.borrow().ui.get_cal_sel();
            let cal = app
                .borrow()
                .store
                .cals
                .get(to_int::<usize>(i.max(0)))
                .map(|c| (c.id.clone(), c.name.clone()));
            let Some((id, name)) = cal else { return false };
            start_rename(app, &id, &name);
        }
        "unselect" => {
            let had = app.borrow().sel.is_some();
            app.borrow_mut().sel = None;
            refresh_rows(app);
            return had;
        }
        _ => return false,
    }
    true
}

// ---------------------------------------------------------------- pages

fn show_page(app: &Shared, page: &str) {
    match page {
        "settings" => settings_rows(app),
        "help" => help_rows(app),
        "about" => about_rows(app),
        "trash" => trash_rows(app),
        _ => {}
    }
    let a = app.borrow();
    a.ui.set_day_open(false);
    if a.ui.get_panel_mode() {
        a.ui.set_cals_open(false);
    }
    a.ui.set_page(page.into());
}

fn srow(id: &str, label: &str, kind: i32, on: bool, value: &str) -> SettingRow {
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind,
        on,
        value: value.into(),
        options: slint::ModelRc::default(),
        index: 0,
        enabled: true,
    }
}

/// A choice that shows its current value and steps to the next on a press
/// (kind 2, as Clock's settings: the state is always visible).
fn group(id: &str, label: &str, options: &[&str], index: i32) -> SettingRow {
    let i = to_int::<usize>(index.clamp(0, to_int::<i32>(options.len()) - 1));
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind: 2,
        on: false,
        value: t(options[i]).into(),
        options: slint::ModelRc::default(),
        index,
        enabled: true,
    }
}

/// The next choice for a setting pressed (kind 2 rows cycle).
fn next_choice(a: &App, key: &str) -> Option<i32> {
    let cur_len = |cur: i32, n: i32| Some((cur + 1) % n);
    match key {
        "lang" => cur_len(
            match a.settings.lang.as_str() {
                "ko" => 1,
                "en" => 2,
                _ => 0,
            },
            3,
        ),
        "look" => cur_len(crate::platform::look::current().0, 3),
        "week" => cur_len(i32::from(a.shared.week_start == 0), 2),
        "h24" => cur_len(i32::from(!a.shared.h24), 2),
        "lunar" => cur_len(a.settings.lunar, 3),
        "minutes" => cur_len(
            match a.settings.minutes {
                30 => 0,
                120 => 2,
                _ => 1,
            },
            3,
        ),
        "remind" => cur_len(
            match a.settings.remind.as_str() {
                "-10m" => 1,
                "-1h" => 2,
                _ => 0,
            },
            3,
        ),
        "tint" => cur_len(
            to_int::<i32>(glasslet_shell::tint::index(&a.settings.tint).unwrap_or(2)),
            to_int::<i32>(glasslet_shell::tint::TINTS.len()),
        ),
        _ => None,
    }
}

/// Settings another PC (through the sync) or program changed: shown at once.
fn absorb_settings(app: &Shared) {
    let Some(text) = app.borrow_mut().settings_file.changed() else {
        return;
    };
    let new = Settings::parse(&text);
    {
        let mut a = app.borrow_mut();
        if new == a.settings {
            return;
        }
        let old = std::mem::replace(&mut a.settings, new);
        if old.lang != a.settings.lang {
            let l = i18n::set_lang(&a.settings.lang);
            let _ = slint::select_bundled_translation(l);
            ui_words(a.ui.global::<UiTxt>());
        }
        if old.motion != a.settings.motion {
            a.ui.set_motion(a.settings.motion);
            glasslet_shell::shown::set_animations(a.settings.motion);
        }
        if old.tint != a.settings.tint {
            let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
            a.ui.set_tint(view::tint_named(&all, &a.settings.tint));
            a.ui.set_tint_pick(to_int::<i32>(
                glasslet_shell::tint::index(&a.settings.tint).unwrap_or(2),
            ));
        }
    }
    if app.borrow().ui.get_page() == "settings" {
        settings_rows(app);
    }
    view::refresh_all(app);
}

fn settings_rows(app: &Shared) {
    let a = app.borrow();
    let s = &a.settings;
    let lang = match s.lang.as_str() {
        "ko" => 1,
        "en" => 2,
        _ => 0,
    };
    let look = crate::platform::look::current().0;
    let def_cal = a
        .store
        .default_cal()
        .map(|c| c.name.clone())
        .unwrap_or_default();
    let remind = match s.remind.as_str() {
        "-10m" => 1,
        "-1h" => 2,
        _ => 0,
    };
    let tint_names: Vec<&str> = glasslet_shell::tint::TINTS
        .iter()
        .map(|n| tint_word(n))
        .collect();
    let rows = vec![
        group("lang", "Language", &["System", "한국어", "English"], lang),
        group(
            "look",
            "Light or dark",
            &["Follow the desktop", "Light", "Dark"],
            look,
        ),
        srow("motion", "Animations", 1, s.motion, ""),
        srow("", "", 0, false, ""),
        group(
            "week",
            "Week starts on (all Glasslet apps)",
            &["Sunday", "Monday"],
            i32::from(a.shared.week_start == 0),
        ),
        group(
            "h24",
            "Clock (all Glasslet apps)",
            &["24-hour", "12-hour"],
            i32::from(!a.shared.h24),
        ),
        group(
            "lunar",
            "Lunar dates",
            &["Off", "1st and 15th", "Every day"],
            s.lunar,
        ),
        srow("holidays", "Korean holidays", 1, s.holidays, ""),
        srow("todos", "Task due dates (Glasslet Todo)", 1, s.todos, ""),
        srow("", "", 0, false, ""),
        group(
            "tint",
            "Color",
            &tint_names,
            to_int::<i32>(glasslet_shell::tint::index(&s.tint).unwrap_or(2)),
        ),
        srow("defcal", "Default calendar", 2, false, &def_cal),
        group(
            "minutes",
            "New event length",
            &["30 min", "1 hour", "2 hours"],
            match s.minutes {
                30 => 0,
                120 => 2,
                _ => 1,
            },
        ),
        group(
            "remind",
            "New event reminder",
            &["None", "10 min before", "1 hour before"],
            remind,
        ),
    ];
    let mut rows = rows;
    rows.extend(sync::rows(app));
    // Google Drive sync: the Suite's shared block (SUITE-SYNC-DESIGN §8),
    // beside the calendar accounts (their own sign-ins).
    let (lang, now) = (i18n::lang(), glasslet_shell::time::now_ms());
    let ss = &a.settings_sync;
    for r in ss.head(lang, now, false).into_iter().chain(ss.tail(lang)) {
        rows.push(srow(&r.id, &r.label, r.kind_code(), r.on, &r.value));
    }
    if platform::MOBILE {
        // Phone: no Todo to read yet, no window colour bar (the drawer has one too).
        rows.retain(|r| r.id != "todos");
    } else {
        rows.push(srow("", "", 0, false, ""));
        rows.push(srow(
            "folder",
            "Data folder",
            5,
            false,
            &a.roots.day.display().to_string(),
        ));
    }
    if !platform::MOBILE {
        rows.retain(|r| r.id != "tint");
    }
    // Slint's royalty-free license: "Made with Slint" where the app tells about itself.
    rows.push(SettingRow {
        id: "made-with".into(),
        kind: 10,
        value: concat!("Glasslet Day ", env!("CARGO_PKG_VERSION")).into(),
        ..Default::default()
    });
    a.ui.set_settings(model(rows));
}

fn setting(app: &Shared, id: &str) {
    // "Made with Slint" (Slint's license).
    if id == "made-with" {
        return crate::platform::open_url("https://slint.dev");
    }
    if glasslet_settings_sync::panel::is_account_row(id) {
        {
            let cx = glasslet_settings_sync::panel::Ctx {
                open: platform::open_url,
                after: glasslet_settings_sync::panel::settings_on,
                auth_lost: false,
                extra: &[],
            };
            app.borrow_mut()
                .settings_sync
                .press(id, glasslet_shell::time::now_ms(), &cx);
        }
        settings_rows(app);
        return;
    }
    if id.starts_with("sync-") {
        {
            let mut a = app.borrow_mut();
            if id == "sync-now" {
                a.settings_sync.soon();
            } else {
                let cx = glasslet_settings_sync::panel::Ctx {
                    open: platform::open_url,
                    after: glasslet_settings_sync::panel::settings_on,
                    auth_lost: false,
                    extra: &[],
                };
                a.settings_sync
                    .press(id, glasslet_shell::time::now_ms(), &cx);
            }
        }
        settings_rows(app);
        return;
    }
    if id.starts_with("acct") {
        let (key, idx) = match id.strip_prefix("acct-add:") {
            Some(i) => ("acct-add", i.parse::<i32>().ok()),
            None => (id, None),
        };
        sync::setting(app, key, idx);
        return;
    }
    let (key, idx) = match id.split_once(':') {
        Some((k, i)) => (k, i.parse::<i32>().ok()),
        None => (id, next_choice(&app.borrow(), id)),
    };
    {
        let mut a = app.borrow_mut();
        match (key, idx) {
            ("lang", Some(i)) => {
                a.settings.lang = ["", "ko", "en"][to_int::<usize>(i.clamp(0, 2))].into();
                let l = i18n::set_lang(&a.settings.lang);
                let _ = slint::select_bundled_translation(l);
                ui_words(a.ui.global::<UiTxt>());
            }
            ("look", Some(i)) => crate::platform::look::set_mode(i),
            ("motion", _) => {
                a.settings.motion = !a.settings.motion;
                a.ui.set_motion(a.settings.motion);
                glasslet_shell::shown::set_animations(a.settings.motion);
            }
            ("week", Some(i)) => {
                a.shared.week_start = if i == 1 { 0 } else { 6 };
                let _ = a.shared.save(&a.config_root);
            }
            ("h24", Some(i)) => {
                a.shared.h24 = i == 0;
                let _ = a.shared.save(&a.config_root);
            }
            ("lunar", Some(i)) => a.settings.lunar = i,
            ("holidays", _) => a.settings.holidays = !a.settings.holidays,
            ("todos", _) => a.settings.todos = !a.settings.todos,
            ("minutes", Some(i)) => {
                a.settings.minutes = [30, 60, 120][to_int::<usize>(i.clamp(0, 2))]
            }
            ("remind", Some(i)) => {
                a.settings.remind = ["", "-10m", "-1h"][to_int::<usize>(i.clamp(0, 2))].into();
            }
            ("tint", Some(i)) => {
                drop(a);
                // The handler borrows `app` mutably: no borrow may be held here.
                let ui = app.borrow().ui.clone_strong();
                ui.invoke_colour_chosen(i);
                settings_rows(app);
                return;
            }
            ("defcal", _) => {
                drop(a);
                let cals: Vec<(String, String)> = app
                    .borrow()
                    .store
                    .cals
                    .iter()
                    .map(|c| (c.id.clone(), c.name.clone()))
                    .collect();
                let items: Vec<(&str, &str)> =
                    cals.iter().map(|(i, n)| (i.as_str(), n.as_str())).collect();
                popup(app, "settings", "defcal", items, None);
                return;
            }
            _ => return,
        }
        a.save_settings();
    }
    settings_rows(app);
    view::refresh_all(app);
}

fn setting_value(app: &Shared, id: &str, v: &str) {
    if id == "defcal" {
        let r = app.borrow_mut().store.set_default(v);
        if let Err(e) = r {
            app.borrow_mut().toast(&werr(&e), 1, "");
        }
        settings_rows(app);
        view::refresh_cals(app);
    }
}

/// The help's key table (F1, `?`); `help_keys_are_wired` checks each key.
const HELP_KEYS: [(&str, &str); 28] = [
    ("1·D 2·W 3·M 4·X 5·A", "Day · week · month · 4 days · list"),
    ("T", "Today"),
    ("K P · J N", "Previous · next period (also , .  PgUp PgDn)"),
    (
        "← → ↑ ↓",
        "Move the picked day (list: rows; week, 4 days, day: ↑ ↓ a 30-minute slot)",
    ),
    ("Enter", "Open: the day's list, then the event"),
    (
        "C · Ctrl+N",
        "New event: a small card at the picked day and slot",
    ),
    ("Q", "Quick add line: 내일 3시 회의 1시간"),
    (
        "E · Ctrl+E",
        "Open the event's sheet (Ctrl+S saves and closes)",
    ),
    ("O · Menu key", "The picked event's menu"),
    ("V", "Move mode: arrows move, Enter keeps, Esc back"),
    ("Alt+arrows", "Move the picked event a day or a week"),
    ("[  ]", "30 min shorter · longer (all-day: a day)"),
    ("Space", "Task done / not done"),
    ("Delete · Backspace", "To the trash (a repeat asks which)"),
    ("Z · U · Ctrl+Z · Ctrl+Y", "Undo · redo"),
    (
        "G",
        "Go to a date (picker: T today, M next month, W next week)",
    ),
    ("/ · Ctrl+F", "Search"),
    (
        "B · L · H · I",
        "Calendar list (narrow: the side panel) · lunar dates · holidays · task due dates",
    ),
    ("+", "Add a calendar"),
    ("-  =", "Hours lower · taller (week, 4 days, day)"),
    ("R · F5", "Sync now"),
    ("F6", "Short tips"),
    ("Ctrl+C · Ctrl+V", "Copy an event · paste on the picked day"),
    (
        "? · F1 · S · Ctrl+, · Alt+D",
        "Help · settings · light or dark",
    ),
    ("F11", "Full screen"),
    ("Esc", "Closes the top thing first (and stops a drag)"),
    (
        "Mouse",
        "Click: a card; drag: make, move, or the bottom edge for length (no drag: V, E, [ ])",
    ),
    (
        "Quick add",
        "내일 3시 회의 1시간 @업무 #주간 · 12/24~12/26 여행 · \"quoted\" stays text",
    ),
];

fn help_rows(app: &Shared) {
    let keys = HELP_KEYS;
    let mut rows: Vec<DocRow> = keys
        .iter()
        .map(|(k, d)| DocRow {
            kind: 7,
            text: t(d).into(),
            value: (*k).into(),
            icon: SharedString::new(),
            id: SharedString::new(),
            open: false,
        })
        .collect();
    // Cloud calendars (DAY-DESIGN §31.6): Google uses the built-in client, so a browser sign-in is all.
    let doc = |kind: i32, text: &str| DocRow {
        kind,
        text: text.into(),
        value: SharedString::new(),
        icon: SharedString::new(),
        id: SharedString::new(),
        open: false,
    };
    rows.push(doc(3, t("Google Calendar")));
    rows.push(doc(
        4,
        t("Press Settings › Google and sign in in your browser. Nothing to download or set up."),
    ));
    rows.push(doc(3, t("iCloud, Naver, other CalDAV")));
    rows.push(doc(4, t("Make an app password at the service (iCloud: appleid.apple.com; Naver: the security settings), then Settings › iCloud or Naver.")));
    rows.push(doc(
        4,
        t("Passwords and Google sign-ins stay in the system keychain, never in Day's files."),
    ));
    let a = app.borrow();
    a.ui.set_help_rows(model(rows));
    a.ui.set_help_intro(t("Every action has one key (two at most). Sticky keys work: press Alt or Ctrl, then the key.").into());
}

/// The suite's About page (`glasslet_shell::about`).
fn about_rows(app: &Shared) {
    let rows: Vec<DocRow> = glasslet_shell::about::page(
        "Glasslet Day",
        env!("CARGO_PKG_VERSION"),
        "A glass calendar: month, week and day, with Google Calendar and CalDAV.",
        "Rust · Slint · jiff",
        &[],
    )
    .iter()
    .map(|l| DocRow {
        kind: l.kind,
        text: if l.translate {
            t(&l.text).into()
        } else {
            l.text.as_str().into()
        },
        value: l.value.as_str().into(),
        icon: l.icon.as_str().into(),
        id: l.id.as_str().into(),
        open: false,
    })
    .collect();
    let a = app.borrow();
    a.ui.set_help_rows(model(rows));
    a.ui.set_help_intro(SharedString::new());
}

fn trash_rows(app: &Shared) {
    let a = app.borrow();
    let mut rows: Vec<DayRow> = a
        .store
        .trash
        .iter()
        .map(|it| DayRow {
            kind: 1,
            id: glasslet_day_core::store::key(&it.cal, &it.event.uid).into(),
            title: it.event.title.clone().into(),
            time: view::day_text_y(it.event.start.date()).into(),
            sub: a
                .store
                .cal(&it.cal)
                .map(|c| c.name.clone())
                .unwrap_or_default()
                .into(),
            accent: view::accent(
                &a.ui,
                &a.store
                    .cal(&it.cal)
                    .map(|c| c.tint.clone())
                    .unwrap_or_default(),
            ),
            ..DayRow::default()
        })
        .collect();
    if !rows.is_empty() {
        rows.insert(
            0,
            DayRow {
                kind: 4,
                title: t("Kept for 30 days, then deleted.").into(),
                ..DayRow::default()
            },
        );
    }
    a.ui.set_trash_rows(model(rows));
}

fn trash_act(app: &Shared, act: &str, uid: &str) {
    match act {
        "restore" => {
            let r = app.borrow_mut().store.restore(uid, now_ms());
            match r {
                Ok(()) => app.borrow_mut().toast(t("Restored"), 0, ""),
                Err(e) => app.borrow_mut().toast(&werr(&e), 1, ""),
            }
        }
        "purge" => {
            let mut a = app.borrow_mut();
            a.confirm = format!("purge:{uid}");
            let title = a
                .store
                .trash
                .iter()
                .find(|x| glasslet_day_core::store::key(&x.cal, &x.event.uid) == uid)
                .map(|x| x.event.title.clone())
                .unwrap_or_default();
            a.ui.set_confirm_title(t("Delete for good?").into());
            a.ui.set_confirm_text(tf("\"{}\" cannot be brought back.", &[&title]).into());
            a.ui.set_confirm_danger(true);
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id(a.confirm.clone().into());
            return;
        }
        _ => {}
    }
    trash_rows(app);
    view::refresh_all(app);
}

fn confirm_chose(app: &Shared, yes: bool) {
    let c = std::mem::take(&mut app.borrow_mut().confirm);
    app.borrow().ui.set_confirm_id(SharedString::new());
    if !yes {
        app.borrow().ui.invoke_focus_keys();
        return;
    }
    if c == "quit" {
        quit_now(app);
        return;
    }
    if let Some(uid) = c.strip_prefix("purge:") {
        let r = app.borrow_mut().store.purge(uid, now_ms());
        if let Err(e) = r {
            app.borrow_mut().toast(&werr(&e), 1, "");
        }
        trash_rows(app);
    } else if let Some(acc) = c.strip_prefix("acct-rm:") {
        sync::remove(app, acc);
        settings_rows(app);
    } else if let Some(cal) = c.strip_prefix("cal-rm:") {
        let r = app.borrow_mut().store.cal_remove(cal, now_ms());
        if let Err(e) = r {
            app.borrow_mut().toast(&werr(&e), 1, "");
        }
    }
    view::refresh_all(app);
    app.borrow().ui.invoke_focus_keys();
}

// ---------------------------------------------------------------- calendars

fn cal_act(app: &Shared, act: &str, id: &str) {
    match act {
        "toggle" => {
            let mut a = app.borrow_mut();
            match id {
                "!holidays" => a.settings.holidays = !a.settings.holidays,
                "!todos" => a.settings.todos = !a.settings.todos,
                _ => {
                    if let Some(p) = a.settings.hidden.iter().position(|h| h == id) {
                        a.settings.hidden.remove(p);
                    } else {
                        a.settings.hidden.push(id.to_string());
                    }
                }
            }
            a.save_settings();
        }
        "add" => {
            let n = app.borrow().store.cals.len() + 1;
            let tint = glasslet_shell::tint::TINTS[n % 6];
            let r = app
                .borrow_mut()
                .store
                .cal_add(&tf("Calendar {}", &[&n.to_string()]), tint);
            if let Err(e) = r {
                app.borrow_mut().toast(&werr(&e), 1, "");
            }
        }
        a if a.starts_with("menu:") => {
            let mut p = a.split(':').skip(1);
            let x = p.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let y = p.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
            let mut items: Vec<(&str, &str)> = glasslet_shell::tint::TINTS
                .iter()
                .map(|t0| (*t0, i18n::t(tint_word(t0))))
                .collect();
            items.push(("", ""));
            items.push(("rename", t("Rename (F2)")));
            items.push(("default", t("Make default")));
            items.push(("delete", t("To the trash (with its events)")));
            popup(app, "cal-menu", id, items, Some((x, y)));
            return;
        }
        _ => {}
    }
    view::refresh_all(app);
}

fn tint_word(t0: &str) -> &'static str {
    match t0 {
        "autumn" => "Autumn",
        "forest" => "Forest",
        "azalea" => "Azalea",
        "amethyst" => "Amethyst",
        "ocean" => "Ocean",
        _ => "Grey",
    }
}

fn cal_menu_chose(app: &Shared, cal: &str, c: &str) {
    match c {
        "rename" => {
            let name = app
                .borrow()
                .store
                .cal(cal)
                .map(|x| x.name.clone())
                .unwrap_or_default();
            start_rename(app, cal, &name);
            return;
        }
        "default" => {
            let r = app.borrow_mut().store.set_default(cal);
            if let Err(e) = r {
                app.borrow_mut().toast(&werr(&e), 1, "");
            }
        }
        "delete" => {
            let mut a = app.borrow_mut();
            let n = a.store.items.iter().filter(|i| i.cal == cal).count();
            let name = a.store.cal(cal).map(|x| x.name.clone()).unwrap_or_default();
            a.confirm = format!("cal-rm:{cal}");
            a.ui.set_confirm_title(tf("Move \"{}\" to the trash?", &[&name]).into());
            a.ui.set_confirm_text(tf("Its {} events go with it.", &[&n.to_string()]).into());
            a.ui.set_confirm_danger(false);
            a.ui.set_confirm_yes(false);
            a.ui.set_confirm_id(a.confirm.clone().into());
            return;
        }
        tint if glasslet_shell::tint::canonical(tint).is_some() => {
            let r = app.borrow_mut().store.cal_tint(cal, tint);
            if let Err(e) = r {
                app.borrow_mut().toast(&werr(&e), 1, "");
            }
        }
        _ => {}
    }
    view::refresh_all(app);
}

// ---------------------------------------------------------------- inbox, beat

/// Commands from a second start or other apps (screen work only, §19).
fn inbox(app: &Shared) {
    let dir = app.borrow().roots.state.clone();
    for text in glasslet_shell::instance::take(&dir) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        match s("cmd").as_str() {
            "show" => show(app),
            "quit" => quit(app),
            w @ ("fullscreen" | "maximize") => {
                show(app);
                let kind = if w == "maximize" { Big::Max } else { Big::Full };
                set_fullscreen(app, v.get("on").and_then(serde_json::Value::as_bool), kind);
            }
            "open" => {
                show(app);
                let id = s("id");
                if !sheet::open_id(app, &id) {
                    app.borrow_mut().toast(t("That event was not found"), 1, "");
                } else if let Some(m) = occurrence_start(app, &id) {
                    set_cursor(app, m.date());
                }
            }
            // `glasslet-cli day ui KEY`: a key's action (no trash, no quit).
            "key" => {
                show(app);
                let k = s("key");
                // As the window's own keys: nothing acts behind the sheet.
                if app.borrow().draft.open {
                    eprintln!("glasslet-day: the event sheet is open, key {k} not taken");
                } else if UI_KEYS.contains(&k.as_str()) {
                    key(app, &k);
                } else {
                    eprintln!("glasslet-day: not a ui key {k}");
                }
            }
            // `glasslet-cli day ui card ID|new`: the details or quick-create card.
            "card" => {
                show(app);
                let id = s("id");
                // The cards are over the calendar, not a page.
                app.borrow().ui.set_page("".into());
                if app.borrow().draft.open {
                    eprintln!("glasslet-day: the event sheet is open, no card");
                } else if id == "new" || id.is_empty() {
                    pointer::quick_card_on_cursor(app);
                } else if !pointer::open_event_card_centred(app, &id) {
                    app.borrow_mut().toast(t("That event was not found"), 1, "");
                }
            }
            "goto" => {
                show(app);
                if let Some(d) = Date::parse(&s("date")) {
                    set_cursor(app, d);
                }
            }
            "new" => {
                show(app);
                let title = s("title");
                let at = s("at");
                let parse_m = |x: &str| -> Option<Moment> {
                    x.get(..16)
                        .and_then(Wall::parse_rid)
                        .map(Moment::At)
                        .or_else(|| x.get(..10).and_then(Date::parse).map(Moment::Day))
                };
                let all_day = v.get("all_day").and_then(serde_json::Value::as_bool) == Some(true);
                let start = parse_m(&at).map(|m| if all_day { Moment::Day(m.date()) } else { m });
                let start = start.unwrap_or_else(|| Moment::Day(app.borrow().cursor));
                // `end` is inclusive for days (CONTRACT §10.4); `for` is minutes or "1h".
                let end = parse_m(&s("end")).map(|e| match (start, e) {
                    (Moment::Day(_), e) => Moment::Day(e.date().add_days(1)),
                    (_, e) => e,
                });
                let end = end.or_else(|| {
                    let f = v.get("for").map(|x| {
                        x.as_i64()
                            .map_or_else(|| x.as_str().unwrap_or("").to_string(), |n| n.to_string())
                    })?;
                    let mins = quick::minutes(&f)?;
                    Some(match start {
                        Moment::Day(d) => Moment::Day(d.add_days((mins / 1440).max(1))),
                        Moment::At(w) => Moment::At(w.add_secs(mins * 60)),
                    })
                });
                let cal = Some(s("cal"))
                    .filter(|c| !c.is_empty())
                    .and_then(|c| app.borrow().store.find_cal(&c).map(|x| x.id.clone()));
                sheet::open_new(app, start, end, &title, cal);
            }
            other => log::warn!("unknown command {other}"),
        }
    }
}

/// What `glasslet-cli day ui` may press (GCAL-PARITY: every action has a
/// CLI way). Not the trash, undo or quitting: those have their own commands.
use glasslet_day_core::UI_KEYS;

fn args_command(args: &[String]) -> String {
    let after = |flag: &str| {
        args.iter().position(|a| a == flag).and_then(|i| {
            let mut j = i + 1;
            if args.get(j).map(String::as_str) == Some("--") {
                j += 1;
            }
            args.get(j).cloned()
        })
    };
    if let Some(id) = after("--open") {
        return serde_json::json!({"v": 1, "cmd": "open", "id": id}).to_string();
    }
    if let Some(k) = after("--key") {
        return serde_json::json!({"v": 1, "cmd": "key", "key": k}).to_string();
    }
    if let Some(id) = after("--card") {
        return serde_json::json!({"v": 1, "cmd": "card", "id": id}).to_string();
    }
    if let Some(d) = after("--goto") {
        return serde_json::json!({"v": 1, "cmd": "goto", "date": d}).to_string();
    }
    if args.iter().any(|a| a == "--new") {
        return serde_json::json!({"v": 1, "cmd": "new", "title": after("--new").unwrap_or_default()}).to_string();
    }
    for what in ["fullscreen", "maximize"] {
        let flag = format!("--{what}");
        if args.contains(&flag) {
            // A bare `--fullscreen` / `--maximize` means on; `toggle` flips.
            let on = match after(&flag) {
                Some(w) if !w.starts_with("--") => crate::platform::native::on_off(&w),
                _ => Some(true),
            };
            return serde_json::json!({"v": 1, "cmd": what, "on": on}).to_string();
        }
    }
    serde_json::json!({"v": 1, "cmd": "show"}).to_string()
}

/// Once a second: the inbox, files changed outside, midnight.
/// A tapped reminder (phone): what covers the calendar goes, then the
/// event's details open. The editor is saved and closed first; when it
/// waits for the repeat's question, the details do not open.
fn show_reminded(app: &Shared, id: &str) {
    if app.borrow().ui.get_sheet_open() {
        sheet::close(app);
        if app.borrow().ui.get_sheet_open() {
            return;
        }
    }
    {
        let a = app.borrow();
        a.ui.set_page("".into());
        if a.ui.get_panel_mode() {
            a.ui.set_cals_open(false);
        }
        a.ui.set_popup_open(false);
        a.ui.set_glass_open(false);
        a.ui.set_day_open(false);
    }
    pointer::open_event_card_centred(app, id);
}

fn beat(app: &Shared) {
    inbox(app);
    absorb_settings(app);
    sync::tick(app);
    let zone = {
        let mut a = app.borrow_mut();
        let mut z = std::mem::take(&mut a.zone_name);
        let changed = glasslet_day_core::time::zone_changed(&mut z);
        a.zone_name = z;
        changed
    };
    if zone {
        view::refresh_all(app);
    }
    if todo_source::todo_changed() {
        view::refresh_all(app);
    }
    let changed = app.borrow().store.changed_outside();
    if changed {
        app.borrow_mut().store.reload();
        // The open event changed outside: say so before anything is written.
        {
            let mut a = app.borrow_mut();
            let uid = a.draft.uid.clone();
            if a.draft.open
                && let Some(u) = uid
                && a.store.seen_of(&u) != a.draft.base_seen
            {
                a.draft.conflict = true;
            }
        }
        if app.borrow().draft.open {
            sheet::show(app);
        }
        view::refresh_all(app);
        if app.borrow().ui.get_page() == "trash" {
            trash_rows(app);
        }
    }
    // Phone: after the reload and the zone check, so the alarms follow what
    // a sync wrote and the new zone (agy Day #2).
    {
        let a = app.borrow();
        platform::reminders_beat(&a.store, now_ms(), zone);
    }
    // Phone: a tapped reminder opens its event's details, over whatever is
    // open (a page, the drawer, the editor would hide them; agy Day #10).
    for id in platform::reminder_taps() {
        show_reminded(app, &id);
    }
    let d = today();
    if d != app.borrow().last_day {
        app.borrow_mut().last_day = d;
        view::refresh_all(app);
    }
}

const TIPS: [(&str, &str); 4] = [
    ("ko", include_str!("../docs/tips-ko.md")),
    ("en", include_str!("../docs/tips-en.md")),
    ("ko-phone", include_str!("../docs/tips-phone-ko.md")),
    ("en-phone", include_str!("../docs/tips-phone-en.md")),
];

fn tips_list() -> Vec<(String, String)> {
    glasslet_shell::tips::parse(glasslet_shell::tips::pick_here(&TIPS, i18n::lang()))
}

/// A press in the tips dialog or the menu's "Short tips".
fn tips_act(app: &Shared, id: &str) {
    let n = tips_list().len();
    let mut a = app.borrow_mut();
    let mut show = a.settings.show_tips;
    let (_, save) = a.tips.press(id, &mut show, n);
    if save {
        a.settings.show_tips = show;
        a.save_settings();
    }
    drop(a);
    show_tips(app);
}

fn show_tips(app: &Shared) {
    let a = app.borrow();
    let (title, body, page) = a.tips.view(&tips_list());
    a.ui.set_tip_title(title.into());
    a.ui.set_tip_body(
        slint::StyledText::from_markdown(&body)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&body)),
    );
    a.ui.set_tip_page(page.into());
    a.ui.set_tips_on_start(a.settings.show_tips == Some(true));
    a.ui.set_tips_open(a.tips.open);
    if a.tips.open {
        a.ui.invoke_focus_keys();
    }
}

fn show(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    if !ui.window().is_visible() {
        let _ = ui.show();
    }
    ui.window().set_minimized(false);
    crate::platform::native::focus(ui.window());
}

fn remember_geometry(app: &Shared) {
    let a = app.borrow();
    if !a.ui.window().is_visible() {
        return;
    }
    // Never the screen's size (GCAL-PARITY §E.3); full screen is kept apart.
    let (size, pos) = a.fullscreen.normal_geometry(a.ui.window());
    let big = a.ui.get_fullscreen().then(|| a.fullscreen.kind());
    settings::save_window(&a.roots.state, size, pos, big);
}

/// Maximized (`Big::Max`, the title bar button) or full screen
/// (`Big::Full`, F11) on, off or (None) flipped: the glass goes square first
/// and asks for the window through `fullscreen-go` (GCAL-PARITY §E.5). The
/// button restores from either; F11 over maximized goes full screen.
fn set_fullscreen(app: &Shared, want: Option<bool>, kind: Big) {
    let a = app.borrow();
    let shown = a.ui.get_fullscreen();
    let on = want.unwrap_or(!(shown && (kind == Big::Max || a.fullscreen.kind() == kind)));
    if on {
        a.fullscreen.choose(kind);
        a.ui.set_maxed(kind == Big::Max);
        a.ui.set_fullscreen(true);
        if shown {
            a.fullscreen.set(a.ui.window(), true);
        }
    } else {
        // The glass first, so it waits for the resize leaving makes.
        a.ui.set_fullscreen(false);
        a.ui.set_maxed(false);
        a.fullscreen.set(a.ui.window(), false);
    }
}

fn quit(app: &Shared) {
    sheet::flush(app);
    let waiting = {
        let a = app.borrow();
        a.draft.open && (a.draft.pending.is_some() || a.draft.unsaved.is_some())
    };
    if waiting {
        let mut a = app.borrow_mut();
        a.confirm = "quit".into();
        a.ui.set_confirm_title(t("Quit without saving?").into());
        a.ui.set_confirm_text(t("A change in the open event is not saved yet.").into());
        a.ui.set_confirm_danger(true);
        a.ui.set_confirm_yes(false);
        a.ui.set_confirm_id("quit".into());
        return;
    }
    quit_now(app);
}

fn quit_now(app: &Shared) {
    remember_geometry(app);
    let _ = app.borrow().ui.hide();
    sync::finish_before_quit(app);
    let _ = slint::quit_event_loop();
}

fn apply_on_top(w: &slint::Window, on: bool) {
    crate::platform::native::set_on_top(w, on);
}

// ---------------------------------------------------------------- wiring

/// A month cell pressed: its day's list (the same cell again closes), or
/// with `V` the moving event goes there.
fn cell_pressed(app: &Shared, i: i32) {
    let grid = {
        let a = app.borrow();
        glasslet_cal_core::month_grid(a.month.0, a.month.1, a.shared.week_start)
    };
    let d = grid[to_int::<usize>(i.clamp(0, 41))];
    if app.borrow().moving.is_some() {
        // V then a press: there.
        let to = {
            let a = app.borrow();
            a.moving.as_ref().map(|m| match m.to {
                Moment::Day(_) => Moment::Day(d),
                Moment::At(w) => Moment::At(Wall { date: d, ..w }),
            })
        };
        if let Some(to) = to
            && let Some(m) = app.borrow_mut().moving.as_mut()
        {
            m.to = to;
        }
        finish_move(app, true);
        return;
    }
    let (same, open) = {
        let a = app.borrow();
        (a.cursor == d, a.ui.get_day_open())
    };
    app.borrow_mut().sel = None;
    set_cursor(app, d);
    // The same cell again closes; another opens its list (§3.2).
    let ui = app.borrow().ui.clone_strong();
    ui.set_day_open(!(same && open));
    if ui.get_day_open() {
        view::refresh_day(app);
    }
}

/// The window crossed 600 dp (a fold, a turn, a split window) or just got
/// its size: the views follow `DayWindow`'s `mobile` (the phone's layout or
/// the desktop's). Only Android ever changes it.
fn layout_sync(app: &Shared) {
    let phone = app.borrow().ui.get_mobile();
    if phone == platform::phone() {
        return;
    }
    platform::set_phone(phone);
    view::refresh_all(app);
}

fn wire(app: &Shared) {
    let ui = app.borrow().ui.clone_strong();
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    macro_rules! on {
        ($m:ident, |$a:ident $(, $p:ident)*| $body:block) => {{
            let up = up.clone();
            ui.$m(move |$($p),*| {
                if let Some($a) = up() {
                    $body
                }
            });
        }};
    }
    macro_rules! on_ret {
        ($m:ident, $def:expr, |$a:ident $(, $p:ident)*| $body:block) => {{
            let up = up.clone();
            ui.$m(move |$($p),*| match up() {
                Some($a) => $body,
                None => $def,
            });
        }};
    }
    on_ret!(on_key, false, |app, k| { key(&app, &k) });
    on!(on_header, |app, h| {
        match h.as_str() {
            // Phone: straight to the full editor (Google Calendar's +).
            "add" | "add-day" if platform::phone() => pointer::new_event_sheet(&app),
            "add" => pointer::quick_card_on_cursor(&app),
            "add-day" => pointer::quick_card_on_cursor(&app),
            "prev" => step_period(&app, -1),
            "next" => step_period(&app, 1),
            "today" => go_today(&app),
            "month" | "list" | "week" | "4day" | "day" => set_view(&app, &h),
            "cals" => {
                key(&app, "b");
            }
            "goto" => {
                key(&app, "g");
            }
            "pin" => {
                let mut a = app.borrow_mut();
                a.settings.on_top = !a.settings.on_top;
                a.ui.set_on_top(a.settings.on_top);
                apply_on_top(a.ui.window(), a.settings.on_top);
                a.save_settings();
            }
            "minimize" => {
                app.borrow().ui.window().set_minimized(true);
            }
            "maximize" => set_fullscreen(&app, None, Big::Max),
            "fullscreen" => set_fullscreen(&app, None, Big::Full),
            "close" => quit(&app),
            "sync" => sync::start(&app, true),
            _ => {}
        }
    });
    on!(on_layout_changed, |app, _phone| { layout_sync(&app) });
    on!(on_tips_act, |app, id| { tips_act(&app, &id) });
    on!(on_menu_pick, |app, id| {
        match id.as_str() {
            "add" => pointer::quick_card_on_cursor(&app),
            "quick" => new_on_cursor(&app, None),
            "fullscreen" => set_fullscreen(&app, None, Big::Full),
            "tips" => tips_act(&app, "tips"),
            "month" | "list" | "week" | "4day" | "day" => set_view(&app, &id),
            "goto" => {
                key(&app, "g");
            }
            "cals" => {
                key(&app, "b");
            }
            // A touch window's menu (the desktop types /).
            "search" => {
                key(&app, "search");
            }
            "import" => app.borrow_mut().toast(
                t("Import: glasslet-cli day import FILE.ics (the window's import comes in 1.5)"),
                0,
                "",
            ),
            "trash" | "settings" | "help" | "about" => show_page(&app, &id),
            "sync" => sync::start(&app, true),
            "quit" => quit(&app),
            _ => {}
        }
    });
    on!(on_popup_chose, |app, id| { popup_chose(&app, &id) });
    on!(on_cell_pressed, |app, i, x, y| {
        let _ = (x, y);
        cell_pressed(&app, i);
    });
    on!(on_month_press, |app, x, y, ox, oy, cw, ch, moving| {
        pointer::month_press(&app, x, y, ox, oy, cw, ch, moving);
    });
    on!(on_month_drag, |app, x, y| {
        pointer::month_drag(&app, x, y);
    });
    on!(on_month_release, |app, x, y, ok| {
        pointer::month_release(&app, x, y, ok);
    });
    on!(on_grid_press, |app, w, id, x, y, ox, oy, cw, top| {
        pointer::grid_press(&app, &w, &id, x, y, ox, oy, cw, top);
    });
    on!(on_grid_drag, |app, x, y| { pointer::grid_drag(&app, x, y) });
    on_ret!(on_card_press, false, |app, x, y| {
        pointer::card_press(&app, x, y)
    });
    on!(on_grid_release, |app, x, y, ok| {
        pointer::grid_release(&app, x, y, ok);
    });
    on!(on_qc_act, |app, a0| { pointer::qc_act(&app, &a0) });
    on!(on_ev_act, |app, a0, x, y| {
        pointer::ev_act(&app, &a0, x, y);
    });
    on!(on_cell_menu, |app, i, x, y| {
        let grid = {
            let a = app.borrow();
            glasslet_cal_core::month_grid(a.month.0, a.month.1, a.shared.week_start)
        };
        set_cursor(&app, grid[to_int::<usize>(i.clamp(0, 41))]);
        app.borrow_mut().sel = None;
        popup(
            &app,
            "cell",
            "",
            vec![
                ("new", t("New event")),
                ("new-all-day", t("New all-day event")),
                ("paste", t("Paste (Ctrl+V)")),
            ],
            Some((x, y + 40.0)),
        );
    });
    on!(on_row_act, |app, act, id, _where| {
        match act.as_str() {
            "pick" => {
                app.borrow_mut().sel = Some(id.to_string());
                refresh_rows(&app);
            }
            "open" => {
                if id == "earlier" {
                    {
                        let mut a = app.borrow_mut();
                        a.list_from = a.list_from.add_months(-1);
                    }
                    let before = app.borrow().ui.get_list_scroll();
                    view::refresh_list(&app);
                    // Keep the place: the rows above grew.
                    app.borrow().ui.set_list_scroll(before);
                } else {
                    app.borrow_mut().sel = Some(id.to_string());
                    open_selected(&app);
                }
            }
            "check" => {
                if let Some(tid) = id.strip_prefix("todo:") {
                    check_task(&app, tid);
                }
            }
            _ => {}
        }
    });
    on!(on_row_menu, |app, id, _w, x, y| {
        app.borrow_mut().sel = Some(id.to_string());
        refresh_rows(&app);
        event_menu(&app, &id, Some((x, y)));
    });
    on!(on_grid_act, |app, act, id| {
        if act.as_str() == "pick" {
            {
                let mut a = app.borrow_mut();
                a.sel = Some(id.to_string());
                a.slot_shown = false;
            }
            view::refresh_grid(&app);
        } else {
            app.borrow_mut().sel = Some(id.to_string());
            open_selected(&app);
        }
    });
    on!(on_grid_menu, |app, id, x, y| {
        app.borrow_mut().sel = Some(id.to_string());
        view::refresh_grid(&app);
        event_menu(&app, &id, Some((x, y)));
    });
    on!(on_grid_slot, |app, col, min, open| {
        let (from, n) = view::grid_range(&app.borrow());
        let d = from.add_days(i64::from(col).clamp(0, n - 1));
        {
            let mut a = app.borrow_mut();
            a.slot_min = to_int::<i64>(min).clamp(0, 23 * 60 + 30);
            a.slot_shown = true;
            a.sel = None;
        }
        // V: a press on a slot moves there.
        if app.borrow().moving.is_some() {
            let to = Moment::At(Wall::new(
                d,
                to_int::<u8>(to_int::<i64>(min) / 60),
                to_int::<u8>(to_int::<i64>(min) % 60),
            ));
            if let Some(m) = app.borrow_mut().moving.as_mut() {
                m.to = to;
            }
            finish_move(&app, true);
            return;
        }
        set_cursor(&app, d);
        if open && platform::phone() {
            pointer::new_event_sheet(&app);
        } else if open {
            new_on_cursor(&app, None);
        }
    });
    on!(on_grid_head, |app, col| {
        let (from, _) = view::grid_range(&app.borrow());
        app.borrow_mut().cursor = from.add_days(i64::from(col));
        set_view(&app, "day");
    });
    on!(on_quick_edited, |app, t0| { quick_edited(&app, &t0) });
    on!(on_quick_done, |app, ok| { quick_done(&app, ok) });
    on!(on_quick_chip, |app, i| { quick_chip(&app, i) });
    on!(on_sheet_edit, |app, f, v| { sheet::edited(&app, &f, &v) });
    on!(on_sheet_act, |app, a0| {
        let a0 = a0.to_string();
        if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
            eprintln!("sheet {a0:?}");
        }
        match a0.as_str() {
            "close" => sheet::close(&app),
            "create" => {
                sheet::create_now(&app);
                sheet::close(&app);
            }
            "retry" => {
                sheet::flush(&app);
                let ch = app.borrow_mut().draft.unsaved.take();
                sheet::commit(&app, ch.unwrap_or_default());
            }
            "all-day" => sheet::toggle_all_day(&app),
            "start-date" => {
                let d = sheet::start_date(&app);
                dp_open(&app, "start", d);
            }
            "end-date" => {
                let d = sheet::end_date(&app);
                dp_open(&app, "end", d);
            }
            "start-time" => tk_open(&app, "start", t("Starts at")),
            "end-time" => tk_open(&app, "end", t("Ends at")),
            "repeat" => {
                let items = sheet::repeat_choices(&app);
                let refs: Vec<(&str, &str)> = items
                    .iter()
                    .map(|(a, b)| (a.as_str(), b.as_str()))
                    .collect();
                popup(&app, "repeat", "", refs, None);
            }
            "scope-this" => sheet::scope(&app, Some(Scope::This)),
            "scope-all" => sheet::scope(&app, Some(Scope::All)),
            "scope-cancel" => sheet::scope(&app, None),
            "conflict-theirs" => {
                app.borrow_mut().store.reload();
                let id = app.borrow().draft.uid.clone();
                if let Some(id) = id {
                    sheet::open_id(&app, &id);
                }
            }
            "conflict-mine" => {
                sheet::flush(&app);
                app.borrow_mut().store.reload();
                let ch = {
                    let mut a = app.borrow_mut();
                    a.draft.conflict = false;
                    // Mine over theirs: from what is there now.
                    let uid = a.draft.uid.clone();
                    a.draft.base_seen = uid.and_then(|u| a.store.seen_of(&u));
                    a.draft.unsaved.take()
                };
                sheet::commit(&app, ch.unwrap_or_default());
            }
            "start-clock" => {
                #[cfg(not(target_os = "android"))]
                let _ = std::process::Command::new(glasslet_shell::reminders::app_exe("clock"))
                    .arg("--background")
                    .spawn();
                app.borrow_mut().scratch_clock_ok = true;
                sheet::show(&app);
            }
            "todo" => {
                let id = {
                    let a = app.borrow();
                    match (&a.draft.uid, &a.draft.rid) {
                        (Some(u), Some(r)) => Some(format!("{u}@{r}")),
                        (Some(u), None) => Some(u.clone()),
                        _ => None,
                    }
                };
                if let Some(id) = id {
                    make_task(&app, &id);
                }
            }
            "duplicate" => {
                let id = app.borrow().draft.uid.clone();
                if let Some(id) = id {
                    app.borrow_mut().sel = Some(id);
                    copy(&app);
                    paste(&app);
                }
            }
            "delete" => {
                let id = {
                    let a = app.borrow();
                    match (&a.draft.uid, &a.draft.rid) {
                        (Some(u), Some(r)) => Some(format!("{u}@{r}")),
                        (Some(u), None) => Some(u.clone()),
                        _ => None,
                    }
                };
                if let Some(id) = id {
                    delete(&app, &id, None);
                }
            }
            s if s.starts_with("len:") => sheet::set_length(&app, s[4..].parse().unwrap_or(60)),
            s if s.starts_with("cal:") => sheet::set_cal(&app, &s[4..]),
            s if s.starts_with("remind:") => sheet::toggle_remind(&app, &s[7..]),
            _ => {}
        }
    });
    on!(on_dp_step, |app, n| {
        {
            let mut a = app.borrow_mut();
            let (y, m) = a.dp_month;
            let d = Date { y, m, d: 1 }.add_months(n);
            a.dp_month = (d.y, d.m);
        }
        dp_fill(&app, None);
    });
    on!(on_dp_pick, |app, i| {
        let grid = {
            let a = app.borrow();
            glasslet_cal_core::month_grid(a.dp_month.0, a.dp_month.1, a.shared.week_start)
        };
        dp_pick(&app, grid[to_int::<usize>(i.clamp(0, 41))]);
    });
    // The side bar's small month (GCAL-PARITY §H).
    on!(on_mini_step, |app, n| {
        {
            let mut a = app.borrow_mut();
            let (y, m) = a.mini_month;
            let d = Date { y, m, d: 1 }.add_months(n);
            a.mini_month = (d.y, d.m);
        }
        view::refresh_mini(&app);
    });
    on!(on_mini_pick, |app, i| {
        let d = {
            let a = app.borrow();
            glasslet_cal_core::month_grid(a.mini_month.0, a.mini_month.1, a.shared.week_start)
                [to_int::<usize>(i.clamp(0, 41))]
        };
        set_cursor(&app, d);
        {
            let mut a = app.borrow_mut();
            a.list_from = d;
            a.list_to = d.add_days(60);
        }
        view::refresh_all(&app);
    });
    on!(on_dp_act, |app, a0| {
        match a0.as_str() {
            "today" => {
                let d = today();
                app.borrow_mut().dp_month = (d.y, d.m);
                dp_pick(&app, d);
            }
            "next-week" => {
                let d = today().add_days(7);
                dp_pick(&app, d);
            }
            "close" => {
                app.borrow().ui.set_dp_open(false);
                let sheet = app.borrow().draft.open;
                if sheet {
                    app.borrow().ui.invoke_focus_sheet();
                } else {
                    app.borrow().ui.invoke_focus_keys();
                }
            }
            _ => {}
        }
    });
    on!(on_tk_key, |app, k| { tk_key(&app, &k) });
    on!(on_cal_act, |app, a0, id| { cal_act(&app, &a0, &id) });
    on!(on_setting, |app, id| { setting(&app, &id) });
    on!(on_trash_act, |app, a0, id| { trash_act(&app, &a0, &id) });
    on!(on_help_act, |app, id| {
        let _ = app;
        if let Some(url) = glasslet_shell::about::link(&id) {
            platform::open_url(url);
        }
    });
    on!(on_toast_action, |app, id, a0| {
        if a0 == "undo" {
            undo(&app);
        }
        // Any press (the action or ×) takes the toast away.
        drop_toast(&app, id);
    });
    on!(on_confirm_chose, |app, y| { confirm_chose(&app, y) });
    on!(on_move_by, |app, dx, dy, first| {
        let a = app.borrow();
        a.mover.move_by(a.ui.window(), dx, dy, first);
    });
    on!(on_resize_by, |app,
                       ex,
                       ey,
                       dx,
                       dy,
                       first,
                       mw,
                       mh,
                       xw,
                       xh| {
        let a = app.borrow();
        a.mover.resize_within(
            a.ui.window(),
            crate::platform::drag::Resize {
                edge: (ex, ey),
                dx,
                dy,
                first,
                bounds: None,
                min: (mw, mh),
                max: (xw, xh),
            },
        );
    });
    on!(on_compact_changed, |app, c| {
        app.borrow_mut().compact = c;
        view::refresh_all(&app);
    });
    on!(on_colour_chosen, |app, i| {
        let mut a = app.borrow_mut();
        let name = glasslet_shell::tint::TINTS
            .get(to_int::<usize>(i.max(0)))
            .copied()
            .unwrap_or("azalea");
        a.settings.tint = name.into();
        let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
        a.ui.set_tint(view::tint_named(&all, name));
        a.ui.set_tint_pick(i);
        a.save_settings();
    });
    on!(on_alpha_chosen, |app, v| {
        let mut a = app.borrow_mut();
        a.settings.alpha = v.clamp(0.5, 1.0);
        a.save_settings();
    });
    // Sticky keys reach Slint (UX §3), and pop-ups close when focus goes (§1).
    {
        use crate::platform::native::Event;
        let w = ui.as_weak();
        let up = up.clone();
        crate::platform::native::on_event(ui.window(), move |_, ev| {
            if *ev == Event::Focused(false)
                && let Some(ui) = w.upgrade()
            {
                // The keys come back to the window, not to the closed
                // menu's scope (it would keep them, dead, after the focus returns).
                let had = ui.get_menu_open() || ui.get_popup_open();
                ui.set_menu_open(false);
                ui.set_popup_open(false);
                ui.set_glass_open(false);
                if had {
                    if ui.get_sheet_open() {
                        ui.invoke_focus_scope();
                    } else {
                        ui.invoke_focus_keys();
                    }
                }
            }
            // The window manager's own full screen (sway `fullscreen toggle`).
            // Qt sends the resize before its window state changes, so look
            // a moment later.
            if matches!(ev, Event::Resized | Event::Moved)
                && let Some(app) = up()
            {
                // Once soon, once when a slow window state has caught up.
                for ms in [30, 400] {
                    let w = Rc::downgrade(&app);
                    slint::Timer::single_shot(Duration::from_millis(ms), move || {
                        if let Some(app) = w.upgrade()
                            && let Ok(a) = app.try_borrow()
                        {
                            if let Some(on) = a.fullscreen.sync(a.ui.window()) {
                                a.ui.set_fullscreen(on);
                            }
                            let max = a.ui.get_fullscreen() && a.fullscreen.kind() == Big::Max;
                            a.ui.set_maxed(max);
                        }
                    });
                }
            }
            false
        });
    }
    on!(on_fullscreen_go, |app| {
        let a = app.borrow();
        if a.ui.get_fullscreen() {
            a.fullscreen.set(a.ui.window(), true);
        }
    });
    ui.window().on_close_requested({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                quit(&app);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
}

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

#[cfg(test)]
mod tests {
    /// The help's table and the code agree (GCAL-PARITY G.2): every key the
    /// table names reaches `fn key` or the window's key handler.
    #[test]
    fn help_keys_are_wired() {
        let main = std::fs::read_to_string("src/main.rs").unwrap();
        let body = &main[main.find("fn key(app: &Shared, k: &str)").unwrap()
            ..main
                .find("// ---------------------------------------------------------------- pages")
                .unwrap()];
        let slint = std::fs::read_to_string("ui/app.slint").unwrap();
        let mut missing = Vec::new();
        for (keys, words) in super::HELP_KEYS {
            if !super::i18n::all()
                .lines()
                .any(|l| l.split('\t').next() == Some(words))
            {
                missing.push(format!("no Korean: {words}"));
            }
            for tok in keys.split([' ', '·']).filter(|x| !x.is_empty()) {
                let ok = match tok {
                    "←" | "→" | "↑" | "↓" | "Enter" | "Esc" | "Space" | "Mouse" | "Quick"
                    | "add" | "Menu" | "key" | "Alt+arrows" | "Ctrl+," | "Alt+D" => true,
                    "Ctrl+C" | "Ctrl+V" | "Ctrl+E" | "Ctrl+Z" | "Ctrl+Y" | "Ctrl+F" | "Ctrl+N" => {
                        slint.contains(&format!(
                            "e.text.to-lowercase() == \"{}\"",
                            tok[5..].to_lowercase()
                        ))
                    }
                    "PgUp" => slint.contains("Key.PageUp"),
                    "PgDn" => slint.contains("Key.PageDown"),
                    "F1" | "F5" | "F6" | "F11" => slint.contains(&format!("Key.{tok})")),
                    "Delete" => body.contains("\"delete\""),
                    "Backspace" => {
                        slint.contains("Key.Backspace") && body.contains("\"backspace\"")
                    }
                    "+" => {
                        slint.contains("e.text == \"+\"") && body.contains("\"+\" | \"cal-add\"")
                    }
                    "[" | "]" | "-" | "=" | "?" | "/" | "," | "." => {
                        body.contains(&format!("\"{tok}\""))
                            || (tok == "/" && slint.contains("e.text == \"/\""))
                    }
                    t if t.contains('·') => true,
                    t if t.chars().count() == 1 => {
                        body.contains(&format!("\"{}\"", t.to_lowercase()))
                    }
                    _ => false,
                };
                if !ok {
                    missing.push(tok.to_string());
                }
            }
        }
        assert!(
            missing.is_empty(),
            "help names keys the code does not handle: {missing:?}"
        );
    }
}
