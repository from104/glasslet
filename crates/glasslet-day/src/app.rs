//! The app's state, its toasts and the small helpers every part uses.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use glasslet_cal_core::Date;
use glasslet_cal_core::holidays::Holidays;
use glasslet_cal_core::when::Civil;
use glasslet_day_core::event::{Event, Moment};
use glasslet_day_core::store::{Roots, Store, WriteError};
use glasslet_day_core::time::{Zone, from_ms};
use glasslet_day_core::todo::TodoSource;

use crate::i18n::t;
use crate::platform::drag::Mover;
use crate::pointer;
use crate::settings::Settings;
use crate::sheet;
use crate::sync;
use crate::view::model;
use crate::{DayWindow, Look, Toast, UiTxt};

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
pub fn drop_toast(app: &Shared, id: i32) {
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

pub fn now_ms() -> i64 {
    glasslet_shell::time::now_ms()
}

pub fn civil_now() -> Civil {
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

pub fn werr(e: &WriteError) -> String {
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

pub fn look_into(g: &Look<'_>) {
    let (mode, light) = crate::platform::look::current();
    g.set_mode(mode);
    g.set_system_light(light);
    g.set_system_reduce_motion(crate::platform::look::reduce_motion());
    g.set_system_contrast(crate::platform::look::high_contrast());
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
    g.set_glass_opacity(t("Glass opacity").into());
    g.set_color_theme(t("Color theme").into());
}
