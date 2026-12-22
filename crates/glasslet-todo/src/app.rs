//! The app's state, its toasts, and the words it sets on the window.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use glasslet_cal_core::Date;
use glasslet_cal_core::when::Civil;
use glasslet_num::to_int;
use glasslet_todo_core::{Place, Roots, Store, View, WriteError};
use slint::{ComponentHandle, SharedString, VecModel};

use crate::i18n::t;
use crate::ops::{Op, Step};
use crate::platform::drag::Mover;
use crate::settings::{Settings, ViewState, WindowState};
use crate::view::{Built, model};
use crate::{Look, TaskRow, Toast, TodoIcons, TodoWindow, UiTxt, sync, tree_ui, view};

pub type Shared = Rc<RefCell<App>>;

/// What the list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    View(View),
    List(String),
}

/// Undo steps kept (TODO-DESIGN §6).
const UNDO_STEPS: usize = 20;

/// A finished row staying in place (then folding away).
#[derive(Clone, Debug)]
pub struct Linger {
    pub id: String,
    pub index: usize,
    pub leaving: bool,
    /// Which check this is: a timer of an earlier check of the same task
    /// (checked, taken back, checked again) must not fold this one.
    pub seq: u64,
}

pub struct App {
    pub ui: TodoWindow,
    /// The short tips dialog (`glasslet_shell::tips`).
    pub tips: glasslet_shell::tips::Tips,
    pub me: std::rc::Weak<RefCell<App>>,
    pub roots: Roots,
    pub store: Store,
    pub settings: Settings,
    pub win: WindowState,
    pub shared: glasslet_shell::shared::Shared,
    pub config: PathBuf,
    pub config_root: PathBuf,
    pub clock_state: PathBuf,
    pub at: Where,
    pub search: Option<String>,
    pub search_index: glasslet_todo_core::search::Index,
    pub built: Vec<Built>,
    pub rows: Rc<VecModel<TaskRow>>,
    pub replace_rows: Cell<bool>,
    pub cursor: Option<String>,
    pub sel: BTreeSet<String>,
    pub anchor: Option<String>,
    pub linger: Vec<Linger>,
    pub fresh: HashSet<String>,
    pub done_open: Vec<String>,
    /// Each list's sort (`Sort::name`), none = my order.
    pub sort: std::collections::BTreeMap<String, String>,
    /// The filter on the list shown, or on every column of the board
    /// (All: every task). `at` is the list with the focus (§25).
    pub filter: View,
    /// Where the focused list stood in the list order (a deleted list's
    /// neighbour takes the focus).
    pub at_place: usize,
    /// The task ids that filter (or a search on the board) keeps.
    pub filter_ids: Option<std::collections::HashSet<String>>,
    /// Lists All tasks leaves out (unticked in the side bar).
    pub hidden: Vec<String>,
    /// The task whose title is edited in its row (Enter, F2, a click).
    pub edit: Option<String>,
    /// A new row being typed in place (Enter while editing, A).
    pub draft: Option<tree_ui::Draft>,
    /// The text typed so far in the row field: (row id, text). Kept so a
    /// view change, another row's edit or quitting never loses it.
    pub edit_live: Option<(String, String)>,
    /// A row being dragged.
    pub drag: Option<tree_ui::Drag>,
    /// The lists side by side in a big window (TODO-DESIGN §24).
    pub board: view::Board,
    pub moving: Option<String>,
    /// Where the moving task was when V started (Esc puts it back).
    pub move_start: Option<Place>,
    pub detail: Option<String>,
    pub detail_dirty: HashSet<String>,
    pub detail_timer: Rc<slint::Timer>,
    pub dp_for: String,
    pub dp_month: (i32, u8),
    pub tk_for: String,
    pub tk_digits: String,
    pub undo: Vec<Step>,
    pub redo: Vec<Step>,
    pub toasts: Vec<Toast>,
    pub toast_seq: i32,
    pub popup: (String, String),
    pub targets: Vec<String>,
    pub confirm: String,
    pub pending: Vec<Op>,
    pub retry_wait: u64,
    pub retry_at: i64,
    pub mover: Mover,
    /// Full screen, and the normal geometry under it (GCAL-PARITY §E).
    pub fullscreen: crate::platform::native::Fullscreen,
    pub last_day: Date,
    /// Conflict copies already told in a toast (a new one is told while running).
    pub told_conflicts: HashSet<PathBuf>,
    /// Public holidays (red in the date picker, CONTRACT §6), with Clock's overrides.
    pub holidays: glasslet_cal_core::holidays::Holidays,
    /// The last beat's time: a timed due passed since then turns overdue.
    pub last_beat: i64,
    pub slide_seq: i32,
    pub quick_alt: Option<usize>,
    pub quick_no_default: bool,
    /// The sheet's date (a phone), over the words' date.
    pub quick_due: Option<Date>,
    pub side_edit: String,
    /// Google Drive sync (TODO-SYNC-DESIGN §11).
    pub sync: sync::Sync,
    /// The settings and histories (SUITE-SYNC-DESIGN §6).
    pub settings_sync: glasslet_settings_sync::auto::Auto,
    /// settings.json as the sync and other programs change it (§6).
    pub settings_file: glasslet_settings_sync::local::SettingsFile,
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

    pub fn save_view(&self) {
        let at = match &self.at {
            Where::View(v) => format!("v:{}", view_word(*v)),
            Where::List(l) => format!("l:{l}"),
        };
        let filter = view_word(self.filter).to_string();
        ViewState {
            at,
            done_open: self.done_open.clone(),
            sort: self.sort.clone(),
            hidden: self.hidden.clone(),
            filter,
        }
        .save(&self.roots.state);
    }

    pub fn push_step(&mut self, s: Step) {
        if s.undo.is_empty() {
            return;
        }
        self.undo.push(s);
        if self.undo.len() > UNDO_STEPS {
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

#[must_use]
pub fn now_ms() -> i64 {
    glasslet_shell::time::now_ms()
}

pub fn civil_now(app: &App) -> Civil {
    app.store.zone.civil(now_ms())
}

#[must_use]
pub fn view_word(v: View) -> &'static str {
    match v {
        View::Today => "today",
        View::Upcoming => "upcoming",
        View::Overdue => "overdue",
        View::Done => "done",
        View::All => "all",
        View::Starred => "starred",
    }
}

#[must_use]
pub fn view_name(v: View) -> &'static str {
    match v {
        View::Today => t("Today"),
        View::Upcoming => t("Upcoming"),
        View::Overdue => t("Overdue"),
        View::Done => t("Finished"),
        View::All => t("All tasks"),
        View::Starred => t("Starred tasks"),
    }
}

pub fn icon(app: &App, name: &str) -> SharedString {
    let g = app.ui.global::<TodoIcons>();
    match name {
        "today" => g.get_today(),
        "upcoming" => g.get_upcoming(),
        "overdue" => g.get_overdue(),
        "done" => g.get_done(),
        "starred" => g.get_starred(),
        _ => g.get_all(),
    }
}

pub fn werr(e: &WriteError) -> String {
    match e {
        WriteError::Busy => t("Another program is writing; try again").into(),
        WriteError::Changed(_) => t("It changed outside; shown again").into(),
        WriteError::NotFound(_) => t("Not found (changed outside?)").into(),
        WriteError::ReadOnly(_) => t("This list is from a newer Glasslet; read only").into(),
        WriteError::Usage(m) if m.contains("needs a due") => t("Set a due first").into(),
        e => e.to_string(),
    }
}

pub fn look_into(g: Look<'_>) {
    let (mode, light) = crate::platform::look::current();
    g.set_mode(mode);
    g.set_system_light(light);
    g.set_system_reduce_motion(crate::platform::look::reduce_motion());
    g.set_system_contrast(crate::platform::look::high_contrast());
}

pub fn ui_words(g: UiTxt<'_>) {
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
    g.set_glass_controls(t("Tint, opacity and always on top").into());
    g.set_close_window(t("Close window").into());
}

pub fn words(app: &Shared) {
    let a = app.borrow();
    ui_words(a.ui.global::<UiTxt>());
    a.ui.set_quick_example(t("Report tomorrow 3pm @work #weekly !").into());
    a.ui.set_weekdays(model(
        (0..7)
            .map(|i| {
                SharedString::from(view::wd_name(to_int::<u8>(
                    (a.shared.week_start as usize + i) % 7,
                )))
            })
            .collect(),
    ));
    a.ui.set_tint_names(model(
        glasslet_shell::tint::TINTS
            .iter()
            .map(|n| SharedString::from(t(tint_word(n))))
            .collect(),
    ));
}

#[must_use]
pub fn tint_word(t0: &str) -> &'static str {
    match t0 {
        "autumn" => "Autumn",
        "forest" => "Forest",
        "azalea" => "Azalea",
        "amethyst" => "Amethyst",
        "ocean" => "Ocean",
        _ => "Grey",
    }
}
