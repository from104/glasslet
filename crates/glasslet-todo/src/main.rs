//! Glasslet Todo: a glass task list (docs/TODO-DESIGN.md). The window shows
//! the core's state and sends actions; every change goes through
//! glasslet-todo-core (lock, read again, write, reminders sync).

#![cfg_attr(windows, windows_subsystem = "windows")]

use glasslet_num::{to_f32, to_index, to_int};
mod i18n;
mod pages;
mod platform;
mod settings;
mod sync;
mod tree_ui;
mod view;

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use crate::platform::drag::Mover;
use crate::platform::native::Big;
use glasslet_cal_core::Date;
use glasslet_cal_core::when::Civil;
use glasslet_todo_core::quick::{self, ChipKind, ListPick};
use glasslet_todo_core::{
    Change, Due, Expect, NewTask, Place, Remind, Roots, Store, View, WriteError,
};
use slint::{ComponentHandle, Model, SharedString, VecModel};

use i18n::{t, tf};
use settings::{Settings, ViewState, WindowState};
use view::{Built, model};

slint::include_modules!();

#[cfg_attr(target_os = "android", allow(dead_code))]
const APP_ID: &str = "io.github.from104.glasslet.todo";
/// Undo steps kept (TODO-DESIGN §6).
const UNDO_STEPS: usize = 20;
/// How long a finished row stays before it folds away.
const LINGER_MS: u64 = 800;

pub type Shared = Rc<RefCell<App>>;

/// What the list shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    View(View),
    List(String),
}

/// One change through the core. Each has an inverse, computed before it runs.
#[derive(Clone, Debug)]
pub enum Op {
    Create {
        list: Option<String>,
        new: NewTask,
        bottom: bool,
    },
    Done(String, Option<Due>),
    Undone(String, Option<Due>),
    Delete(String),
    Restore(String),
    Edit(String, Change),
    Move(String, String),
    Order(String, Place),
    /// A new parent (`None`: top level) and a place among the new siblings.
    Parent(String, Option<String>, Place),
    ListAdd(String),
    ListRemove(String),
    ListRestore(String),
    ListName(String, String),
    ListTint(String, String),
    ListOrder(String, Place),
}

/// One undo step: what puts it back, and what does it again.
#[derive(Clone, Debug)]
pub struct Step {
    pub undo: Vec<Op>,
    pub redo: Vec<Op>,
}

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

thread_local! {
    static LINGER_SEQ: Cell<u64> = const { Cell::new(0) };
    /// The "changed outside" question waits for the key to be let go.
    static ASK_ON_UP: Cell<bool> = const { Cell::new(false) };
    /// A menu's choice is running: the menu just closed in this same turn.
    static IN_CHOSE: Cell<bool> = const { Cell::new(false) };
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

#[must_use]
pub fn now_ms() -> i64 {
    glasslet_shell::time::now_ms()
}

fn civil_now(app: &App) -> Civil {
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

fn werr(e: &WriteError) -> String {
    match e {
        WriteError::Busy => t("Another program is writing; try again").into(),
        WriteError::Changed(_) => t("It changed outside; shown again").into(),
        WriteError::NotFound(_) => t("Not found (changed outside?)").into(),
        WriteError::ReadOnly(_) => t("This list is from a newer Glasslet; read only").into(),
        WriteError::Usage(m) if m.contains("needs a due") => t("Set a due first").into(),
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
    g.set_glass_controls(t("Tint, opacity and always on top").into());
    g.set_close_window(t("Close window").into());
}

fn words(app: &Shared) {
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

// ---------------------------------------------------------------- changes

fn expect(d: Option<Due>) -> Expect {
    Expect::Due(d)
}

/// Runs one op through the core.
fn run(store: &mut Store, op: &Op, now: i64) -> Result<(), WriteError> {
    match op {
        Op::Create { list, new, bottom } => {
            let id = store.create(list.as_deref(), new.clone(), now)?;
            if *bottom {
                store.reorder(&id, Place::Bottom, now)?;
            }
            Ok(())
        }
        Op::Done(id, d) => store.done(id, expect(*d), now).and_then(|ok| {
            if ok {
                Ok(())
            } else {
                Err(WriteError::Changed(id.clone()))
            }
        }),
        Op::Undone(id, d) => store.undone(id, expect(*d), now).and_then(|ok| {
            if ok {
                Ok(())
            } else {
                Err(WriteError::Changed(id.clone()))
            }
        }),
        Op::Delete(id) => store.delete(id, now),
        Op::Restore(id) => store.restore(id, now),
        Op::Edit(id, ch) => store.edit(id, ch, now),
        Op::Move(id, l) => store.move_to(id, l, now),
        Op::Order(id, p) => store.reorder(id, p.clone(), now),
        Op::Parent(id, p, at) => store.set_parent(id, p.as_deref(), at.clone(), now),
        Op::ListAdd(name) => store.list_add(name, None, now).map(|_| ()),
        Op::ListRemove(l) => store.list_remove(l, now).map(|_| ()),
        Op::ListRestore(l) => store.list_restore(l, now),
        Op::ListName(l, n) => store.list_rename(l, n, now),
        Op::ListTint(l, ti) => store.list_tint(l, ti, now),
        Op::ListOrder(l, p) => store.list_reorder(l, p.clone(), now),
    }
}

/// Where a task sits in its list's hand order, as a place to come back to
/// (among its siblings: subtasks of the same parent, or the top level).
fn place_now(store: &Store, id: &str) -> Option<Place> {
    let (li, _) = store.find(id)?;
    let l = &store.lists[li].list;
    let me = l
        .items
        .iter()
        .find(|t0| t0.id == id)
        .and_then(|t0| glasslet_todo_core::tree::parent_in(l, t0));
    let mut keys: Vec<(String, String)> = l
        .items
        .iter()
        .filter(|t0| glasslet_todo_core::tree::parent_in(l, t0) == me)
        .map(|t0| (t0.order.clone(), t0.id.clone()))
        .collect();
    keys.sort();
    let i = keys.iter().position(|k| k.1 == id)?;
    Some(if i == 0 {
        Place::Top
    } else {
        Place::After(keys[i - 1].1.clone())
    })
}

/// Like [`place_now`], after the nearest previous sibling that is not in
/// `skip` (moved in the same step: back later, or not at all).
fn place_now_skip(
    store: &Store,
    id: &str,
    skip: &std::collections::BTreeSet<String>,
) -> Option<Place> {
    let (li, _) = store.find(id)?;
    let l = &store.lists[li].list;
    let me = l
        .items
        .iter()
        .find(|t0| t0.id == id)
        .and_then(|t0| glasslet_todo_core::tree::parent_in(l, t0));
    let mut keys: Vec<(String, String)> = l
        .items
        .iter()
        .filter(|t0| {
            glasslet_todo_core::tree::parent_in(l, t0) == me
                && (t0.id == id || !skip.contains(&t0.id))
        })
        .map(|t0| (t0.order.clone(), t0.id.clone()))
        .collect();
    keys.sort();
    let i = keys.iter().position(|k| k.1 == id)?;
    Some(if i == 0 {
        Place::Top
    } else {
        Place::After(keys[i - 1].1.clone())
    })
}

/// What a cascading op (a parent's done or delete) will take along: its
/// subtasks, with their due (agy review #8). Read before it runs.
fn cascade_before(store: &Store, op: &Op) -> Vec<(String, Option<Due>)> {
    let kids = |id: &str, open: bool| -> Vec<(String, Option<Due>)> {
        let Some((li, glasslet_todo_core::At::Open(_))) = store.find(id) else {
            return Vec::new();
        };
        let l = &store.lists[li].list;
        l.items
            .iter()
            .filter(|t0| {
                glasslet_todo_core::tree::parent_in(l, t0) == Some(id) && (!open || !t0.done)
            })
            .map(|t0| (t0.id.clone(), t0.due))
            .collect()
    };
    match op {
        Op::Done(id, _) => kids(id, true),
        Op::Delete(id) => kids(id, false),
        // Reopening a subtask reopens its finished parent: undo finishes it again.
        Op::Undone(id, _) => store
            .get(id)
            .and_then(|t0| t0.parent.clone())
            .filter(|p| store.get(p).is_some_and(|pt| pt.done))
            .map(|p| vec![(p.clone(), store.get(&p).and_then(|pt| pt.due))])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The ops that undo what the cascade did (read after `op` ran).
fn cascade_undo(store: &Store, op: &Op, kids: Vec<(String, Option<Due>)>) -> Vec<Op> {
    match op {
        // Finished, or a repeat moved on to its next due (agy 2차 #8c).
        Op::Done(..) => kids
            .into_iter()
            .filter(|(c, d)| store.get(c).is_some_and(|t0| t0.done || t0.due != *d))
            .map(|(c, d)| Op::Undone(c, d))
            .collect(),
        Op::Delete(_) => kids
            .into_iter()
            .filter(|(c, _)| store.get(c).is_none() && store.trash.iter().any(|x| x.task.id == *c))
            .map(|(c, _)| Op::Restore(c))
            .collect(),
        Op::Undone(..) => kids
            .into_iter()
            .filter(|(p, _)| store.get(p).is_some_and(|pt| !pt.done))
            .map(|(p, d)| Op::Done(p, d))
            .collect(),
        _ => Vec::new(),
    }
}

/// Runs `op`; returns the ops that undo it (the op first, then what its
/// cascade took).
fn run_undoable(
    store: &mut Store,
    op: &Op,
    now: i64,
    batch: &std::collections::BTreeSet<String>,
) -> Result<Vec<Op>, WriteError> {
    let mut inv = inverse(store, op, batch);
    let kids = cascade_before(store, op);
    run(store, op, now)?;
    inv.extend(cascade_undo(store, op, kids));
    Ok(inv)
}

/// The ops that undo `op`, from the state before it runs. `batch`: the
/// ids the same step changes.
fn inverse(store: &Store, op: &Op, batch: &std::collections::BTreeSet<String>) -> Vec<Op> {
    if let Op::Move(id, _) = op {
        // Back to its list, and to its parent and place there: a subtask
        // moved alone leaves its parent (agy review #8).
        let Some(old) = store.list_of(id).map(|l| l.id.clone()) else {
            return Vec::new();
        };
        let mut v = vec![Op::Move(id.clone(), old)];
        if let Some(place) = place_now_skip(store, id, batch) {
            v.push(match store.parent_of(id) {
                Some(p) => Op::Parent(id.clone(), Some(p), place),
                None => Op::Order(id.clone(), place),
            });
        }
        return v;
    }
    inverse_one(store, op).into_iter().collect()
}

fn inverse_one(store: &Store, op: &Op) -> Option<Op> {
    Some(match op {
        Op::Create { .. } | Op::ListAdd(_) => return None,
        Op::Done(id, d) => Op::Undone(id.clone(), *d),
        Op::Undone(id, d) => Op::Done(id.clone(), *d),
        Op::Delete(id) => Op::Restore(id.clone()),
        Op::Restore(id) => Op::Delete(id.clone()),
        Op::Edit(id, ch) => {
            let t0 = store.get(id)?;
            Op::Edit(
                id.clone(),
                Change {
                    title: ch.title.as_ref().map(|_| t0.title.clone()),
                    note: ch.note.as_ref().map(|_| t0.note.clone()),
                    due: ch.due.as_ref().map(|_| t0.due),
                    remind: ch.remind.as_ref().map(|_| t0.remind.clone()),
                    repeat: ch.repeat.as_ref().map(|_| t0.repeat.clone()),
                    star: ch.star.map(|_| t0.star),
                    tags: ch.tags.as_ref().map(|_| t0.tags.clone()),
                    links: ch.links.as_ref().map(|_| t0.links.clone()),
                },
            )
        }
        Op::Move(id, _) => Op::Move(id.clone(), store.list_of(id)?.id.clone()),
        Op::Order(id, _) => Op::Order(id.clone(), place_now(store, id)?),
        Op::Parent(id, _, _) => Op::Parent(id.clone(), store.parent_of(id), place_now(store, id)?),
        Op::ListRemove(l) => Op::ListRestore(l.clone()),
        Op::ListRestore(l) => Op::ListRemove(l.clone()),
        Op::ListName(l, _) => Op::ListName(l.clone(), store.list(l)?.name.clone()),
        Op::ListTint(l, _) => Op::ListTint(l.clone(), store.list(l)?.tint.clone()),
        Op::ListOrder(l, _) => {
            let i = store.list_index(l)?;
            Op::ListOrder(
                l.clone(),
                if i == 0 {
                    Place::Top
                } else {
                    Place::After(store.lists[i - 1].list.id.clone())
                },
            )
        }
    })
}

fn kept_back(e: &WriteError) -> bool {
    matches!(e, WriteError::Busy | WriteError::Io(_))
}

/// Why [`apply_r`] did not write: kept to retry, or refused (toasted).
enum Fail {
    Kept,
    Refused(WriteError),
}

/// Runs ops as one undo step (extra inverse ops come first in the undo).
/// A write that cannot reach the disk is kept and retried ("저장 안 됨").
fn apply(app: &Shared, ops: Vec<Op>, extra_undo: Vec<Op>) -> bool {
    apply_r(app, ops, extra_undo, false).is_ok()
}

/// `asks`: the caller asks about an outside change itself (no toast for it).
fn apply_r(app: &Shared, ops: Vec<Op>, extra_undo: Vec<Op>, asks: bool) -> Result<(), Fail> {
    // Writes that wait go first: a newer one must not land before them
    // and then be overwritten by the retry.
    if !app.borrow().pending.is_empty() {
        drain_pending(app);
        if !app.borrow().pending.is_empty() {
            app.borrow_mut().pending.extend(ops);
            unsaved_banner(app);
            return Err(Fail::Kept);
        }
    }
    let now = now_ms();
    let mut done_ops = Vec::new();
    let mut undo = Vec::new();
    let mut r = Ok(());
    {
        let mut a = app.borrow_mut();
        let batch: std::collections::BTreeSet<String> = ops
            .iter()
            .map(|op| op_id(op).to_string())
            .filter(|i| !i.is_empty())
            .collect();
        for (i, op) in ops.iter().enumerate() {
            match run_undoable(&mut a.store, op, now, &batch) {
                Ok(inv) => {
                    done_ops.push(op.clone());
                    undo.splice(0..0, inv);
                }
                Err(e) if kept_back(&e) => {
                    a.pending.extend(ops[i..].iter().cloned());
                    a.retry_wait = 1;
                    a.retry_at = now + 1000;
                    r = Err(Fail::Kept);
                    break;
                }
                Err(e) => {
                    if !(asks && matches!(e, WriteError::Changed(_))) {
                        let m = werr(&e);
                        a.toast(&m, 1, "");
                    }
                    r = Err(Fail::Refused(e));
                    break;
                }
            }
        }
        let mut u = extra_undo;
        u.extend(undo);
        if !done_ops.is_empty() {
            a.push_step(Step {
                undo: u,
                redo: done_ops,
            });
        }
    }
    unsaved_banner(app);
    r
}

fn unsaved_banner(app: &Shared) {
    let a = app.borrow();
    let text = if a.pending.is_empty() {
        String::new()
    } else {
        tf(
            "Not saved: {} changes wait (the disk or lock failed)",
            &[&a.pending.len().to_string()],
        )
    };
    a.ui.set_unsaved(text.into());
}

/// Writes what waits, in order, as far as it goes.
fn drain_pending(app: &Shared) {
    let ops = std::mem::take(&mut app.borrow_mut().pending);
    if ops.is_empty() {
        return;
    }
    let now = now_ms();
    let mut left = Vec::new();
    {
        let mut a = app.borrow_mut();
        for (i, op) in ops.iter().enumerate() {
            match run(&mut a.store, op, now) {
                Ok(()) => {}
                Err(e) if kept_back(&e) => {
                    left.extend(ops[i..].iter().cloned());
                    break;
                }
                Err(e) => {
                    let m = werr(&e);
                    a.toast(&m, 1, "");
                }
            }
        }
        if left.is_empty() {
            a.retry_wait = 0;
            a.toast(t("Saved"), 0, "");
        } else {
            a.retry_wait = (a.retry_wait * 2).clamp(1, 30);
            a.retry_at = now + to_int::<i64>(a.retry_wait) * 1000;
        }
        a.pending = left;
    }
    unsaved_banner(app);
}

fn retry(app: &Shared) {
    if app.borrow().pending.is_empty() {
        return;
    }
    drain_pending(app);
    view::refresh(app);
}

/// Runs an undo or redo side; a write that cannot reach the disk waits
/// with the rest (in order), so the step still moves to the other stack.
fn run_step(app: &Shared, ops: &[Op]) {
    let now = now_ms();
    let waiting = !app.borrow().pending.is_empty();
    let mut a = app.borrow_mut();
    if waiting {
        a.pending.extend(ops.iter().cloned());
        return;
    }
    for (i, op) in ops.iter().enumerate() {
        match run(&mut a.store, op, now) {
            Ok(()) => {}
            Err(e) if kept_back(&e) => {
                a.pending.extend(ops[i..].iter().cloned());
                a.retry_wait = 1;
                a.retry_at = now + 1000;
                break;
            }
            Err(e) => {
                let m = tf("A step was skipped: {}", &[&werr(&e)]);
                a.toast(&m, 1, "");
            }
        }
    }
}

fn undo(app: &Shared) {
    let Some(step) = app.borrow_mut().undo.pop() else {
        app.borrow_mut().toast(t("Nothing to undo"), 0, "");
        return;
    };
    run_step(app, &step.undo);
    {
        let mut a = app.borrow_mut();
        a.linger.clear();
        a.redo.push(step);
    }
    unsaved_banner(app);
    // The toast's Undo is spent.
    let spent: Vec<i32> = app
        .borrow()
        .toasts
        .iter()
        .filter(|x| x.action == "undo")
        .map(|x| x.id)
        .collect();
    for id in spent {
        drop_toast(app, id);
    }
    view::refresh(app);
    view::fill_detail(app);
}

fn redo(app: &Shared) {
    let Some(step) = app.borrow_mut().redo.pop() else {
        app.borrow_mut().toast(t("Nothing to redo"), 0, "");
        return;
    };
    run_step(app, &step.redo);
    app.borrow_mut().undo.push(step);
    unsaved_banner(app);
    view::refresh(app);
    view::fill_detail(app);
}

// ---------------------------------------------------------------- picking

/// Task ids in the order shown.
fn shown_ids(app: &App) -> Vec<String> {
    app.built
        .iter()
        .filter(|b| b.row.kind == 0)
        .filter_map(|b| b.task.clone())
        .collect()
}

/// What an action acts on: the selection, else the cursor.
fn targets(app: &App) -> Vec<String> {
    if app.sel.len() > 1 {
        return shown_ids(app)
            .into_iter()
            .filter(|i| app.sel.contains(i))
            .collect();
    }
    app.cursor.clone().into_iter().collect()
}

fn set_cursor(app: &Shared, id: &str, extend: bool) {
    {
        let mut a = app.borrow_mut();
        if extend {
            let ids = shown_ids(&a);
            let anchor = a
                .anchor
                .clone()
                .or(a.cursor.clone())
                .unwrap_or_else(|| id.to_string());
            let (i, j) = (
                ids.iter().position(|x| *x == anchor),
                ids.iter().position(|x| x == id),
            );
            if let (Some(i), Some(j)) = (i, j) {
                a.sel = ids[i.min(j)..=i.max(j)].iter().cloned().collect();
            }
            a.anchor = Some(anchor);
        } else {
            a.sel = [id.to_string()].into_iter().collect();
            a.anchor = Some(id.to_string());
        }
        a.cursor = Some(id.to_string());
    }
    view::mark(app);
    view::render(app);
    view::keep_in_view(app);
    // The panel follows the picked row (the sheet stays as it is).
    let follow = {
        let a = app.borrow();
        a.detail.is_some() && a.ui.get_wide() && a.detail.as_deref() != Some(id)
    };
    if follow {
        open_detail(app, id);
    }
}

/// A row that is a task (not a heading or a repeat record).
fn is_task_row(app: &App, id: &str) -> bool {
    app.built
        .iter()
        .any(|b| b.row.kind == 0 && b.task.as_deref() == Some(id))
}

fn pick(app: &Shared, id: &str, ctrl: bool, shift: bool) {
    // A repeat record (`id@회차`) is not a task: picking it would let
    // Delete or the menu act on the open task of the same id.
    if !is_task_row(&app.borrow(), id) {
        return;
    }
    if ctrl {
        {
            let mut a = app.borrow_mut();
            if let Some(c) = a.cursor.clone()
                && a.sel.is_empty()
            {
                a.sel.insert(c);
            }
            if !a.sel.remove(id) {
                a.sel.insert(id.to_string());
            }
            a.cursor = Some(id.to_string());
            a.anchor = Some(id.to_string());
        }
        view::mark(app);
        view::render(app);
        return;
    }
    set_cursor(app, id, shift);
}

fn step_cursor(app: &Shared, n: i32, extend: bool) -> bool {
    let next = {
        let a = app.borrow();
        let ids = shown_ids(&a);
        if ids.is_empty() {
            return false;
        }
        let i = a
            .cursor
            .as_ref()
            .and_then(|c| ids.iter().position(|x| x == c));
        let j = match i {
            None => {
                if n > 0 {
                    0
                } else {
                    ids.len() - 1
                }
            }
            Some(i) => to_int::<usize>(
                (to_int::<i64>(i) + i64::from(n)).clamp(0, to_int::<i64>(ids.len()) - 1),
            ),
        };
        ids[j].clone()
    };
    set_cursor(app, &next, extend);
    true
}

fn go(app: &Shared, to: Where) {
    // The window shows one list and one filter (TODO-DESIGN §25): a filter
    // keeps the list, a list keeps the filter. A wide window shows the
    // ticked lists side by side with the focus on `at`.
    let to = {
        let mut a = app.borrow_mut();
        match to {
            Where::View(v) => {
                a.filter = v;
                match &a.at {
                    Where::List(l) if a.store.list(l).is_some() => Where::List(l.clone()),
                    _ => match a
                        .store
                        .lists
                        .iter()
                        .find(|e| !a.hidden.contains(&e.list.id))
                        .or(a.store.lists.first())
                    {
                        Some(e) => Where::List(e.list.id.clone()),
                        None => Where::View(v),
                    },
                }
            }
            Where::List(l) => {
                // A list picked in a wide window is shown: its box ticks.
                if a.ui.get_board_fits() {
                    a.hidden.retain(|h| *h != l);
                }
                Where::List(l)
            }
        }
    };
    tree_ui::cancel_drag(app);
    tree_ui::flush_inline(app);
    flush_detail(app);
    if app.borrow().moving.is_some() {
        end_move(app);
    }
    {
        let mut a = app.borrow_mut();
        a.search = None;
        a.ui.set_searching(false);
        a.at = to;
        a.linger.clear();
        a.moving = None;
        a.ui.set_moving_text(SharedString::new());
        a.cursor = None;
        a.sel.clear();
        a.ui.set_list_y(0.0);
        a.replace_rows.set(true);
        a.slide_seq += 1;
        a.ui.set_slide_seq(a.slide_seq);
        a.save_view();
    }
    let qt = app.borrow().ui.get_quick_text();
    quick_edited(app, &qt);
    let t0 = std::time::Instant::now();
    view::refresh(app);
    // The board shows the list gone to (side bar, G, a new list, open).
    view::board_show_current(app);
    step_cursor(app, 1, false);
    if std::env::var_os("GLASSLET_TODO_PERF").is_some() {
        eprintln!(
            "glasslet-todo: view {:?} {:?}",
            app.borrow().at,
            t0.elapsed()
        );
    }
}

fn side_pick(app: &Shared, id: &str) {
    if id == "create" {
        return new_task(app);
    }
    if id == "search" {
        return search_start(app);
    }
    // A list's box: on the board or not. One box always stays ticked, and
    // the focus leaves a list whose box goes (TODO-DESIGN §25.3).
    if let Some(l) = id.strip_prefix("x:").map(|l| l.trim_start_matches("l:")) {
        let refused = {
            let mut a = app.borrow_mut();
            let order: Vec<String> = a.store.lists.iter().map(|e| e.list.id.clone()).collect();
            if let Some(i) = a.hidden.iter().position(|h| h == l) {
                a.hidden.remove(i);
                false
            } else if !glasslet_todo_core::ticks::can_untick(&order, &a.hidden, l) {
                true
            } else {
                a.hidden.push(l.to_string());
                if a.at == Where::List(l.to_string()) {
                    let place = a.at_place;
                    if let Some(n) =
                        glasslet_todo_core::ticks::focus_after(&order, &a.hidden, l, place)
                    {
                        a.at = Where::List(n);
                        a.cursor = None;
                        a.sel.clear();
                        a.anchor = None;
                    }
                }
                false
            }
        };
        if refused {
            let mut a = app.borrow_mut();
            a.toast(t("One list stays shown"), 2, "");
            a.ui.set_tick_refused(l.into());
            let n = a.ui.get_tick_refused_seq() + 1;
            a.ui.set_tick_refused_seq(n);
            return;
        }
        tree_ui::flush_inline(app);
        app.borrow().save_view();
        view::refresh(app);
        view::board_show_current(app);
        return;
    }
    if let Some(v) = id.strip_prefix("v:").and_then(View::parse) {
        go(app, Where::View(v));
    } else if let Some(l) = id.strip_prefix("l:") {
        go(app, Where::List(l.to_string()));
    }
}

/// The list a row of the board belongs to: a task's, or a finished
/// group's (`done:<list>`).
fn list_of_row(a: &App, id: &str) -> Option<String> {
    if let Some(l) = id.strip_prefix("done:") {
        return Some(l.to_string());
    }
    a.store.list_of(id).map(|l| l.id.clone())
}

/// The board: a press in another column makes its list the one shown
/// (the keys, quick add and the detail act there), without the slide of
/// a view change and without scrolling the board.
fn board_focus(app: &Shared, list: &str) {
    {
        let a = app.borrow();
        match view::current_list(&a) {
            Some(cur) if cur != list => {}
            _ => return,
        }
    }
    tree_ui::flush_inline(app);
    flush_detail(app);
    if app.borrow().moving.is_some() {
        end_move(app);
    }
    {
        let mut a = app.borrow_mut();
        a.at = Where::List(list.to_string());
        a.linger.clear();
        a.cursor = None;
        a.sel.clear();
        a.anchor = None;
        a.save_view();
    }
    view::refresh(app);
}

/// A row callback from the board: its column first becomes the current one.
fn board_row(app: &Shared, id: &str) {
    let l = {
        let a = app.borrow();
        if !a.board.on {
            return;
        }
        list_of_row(&a, id)
    };
    if let Some(l) = l {
        board_focus(app, &l);
    }
}

// ---------------------------------------------------------------- task actions

fn due_of(app: &App, id: &str) -> Option<Due> {
    app.store.get(id).and_then(|t0| t0.due)
}

fn check(app: &Shared, id: &str) {
    let (done, due, lingering) = {
        let a = app.borrow();
        let Some(t0) = a.store.get(id) else { return };
        (
            t0.done,
            t0.due,
            a.linger.iter().any(|l| l.id == id && !l.leaving),
        )
    };
    if done {
        // A second press while it lingers takes it back.
        app.borrow_mut().linger.retain(|l| l.id != id);
        apply(app, vec![Op::Undone(id.to_string(), due)], vec![]);
        let _ = lingering;
        view::refresh(app);
        view::fill_detail(app);
        return;
    }
    let index = app
        .borrow()
        .built
        .iter()
        .position(|b| b.task.as_deref() == Some(id))
        .unwrap_or(0);
    if !apply(app, vec![Op::Done(id.to_string(), due)], vec![]) {
        view::refresh(app);
        return;
    }
    // A repeat stays open (its next occurrence): no lingering row, whose
    // second press would finish the next one too.
    let next = app
        .borrow()
        .store
        .get(id)
        .filter(|t0| !t0.done)
        .and_then(|t0| t0.due);
    if let Some(d) = next {
        let today = view::today(&app.borrow());
        let when = view::due_text(&app.borrow(), &d, today);
        app.borrow_mut()
            .toast(&tf("Done; next on {}", &[&when]), 0, "undo");
    }
    let linger = {
        let a = app.borrow();
        next.is_none() && !a.settings.no_linger && a.filter != View::Done && a.search.is_none()
    };
    if linger {
        let seq = LINGER_SEQ.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        app.borrow_mut().linger.push(Linger {
            id: id.to_string(),
            index,
            leaving: false,
            seq,
        });
        let w = Rc::downgrade(app);
        slint::Timer::single_shot(Duration::from_millis(LINGER_MS), move || {
            if let Some(app) = w.upgrade() {
                fold_away(&app, seq);
            }
        });
    }
    view::refresh(app);
    view::fill_detail(app);
}

/// A repeat record's circle: the open task goes back to that occurrence
/// and the record goes (TODO-DESIGN §6).
fn restore_record(app: &Shared, rec: &str) {
    let (id, occ) = glasslet_shell::id::split(rec);
    let Some(occ) = occ.and_then(Due::parse) else {
        return;
    };
    if apply(app, vec![Op::Undone(id.to_string(), Some(occ))], vec![]) {
        app.borrow_mut()
            .toast(t("The repeat is back at that date"), 0, "undo");
    }
    view::refresh(app);
    view::fill_detail(app);
}

/// The lingering row folds (height to 0), then leaves.
fn fold_away(app: &Shared, seq: u64) {
    {
        let mut a = app.borrow_mut();
        let Some(l) = a.linger.iter_mut().find(|l| l.seq == seq) else {
            return;
        };
        l.leaving = true;
    }
    view::refresh(app);
    let w = Rc::downgrade(app);
    let ms = if app.borrow().settings.motion { 260 } else { 0 };
    slint::Timer::single_shot(Duration::from_millis(ms), move || {
        if let Some(app) = w.upgrade() {
            app.borrow_mut().linger.retain(|l| l.seq != seq);
            view::refresh(&app);
        }
    });
}

fn check_targets(app: &Shared) {
    let ids = targets(&app.borrow());
    if ids.len() == 1 {
        check(app, &ids[0]);
        return;
    }
    if ids.is_empty() {
        return;
    }
    // Several: all done, or all back when all were done.
    let ops: Vec<Op> = {
        let a = app.borrow();
        let all_done = ids.iter().all(|i| a.store.get(i).is_some_and(|t0| t0.done));
        // A subtask whose parent is chosen too goes with it (the cascade).
        let mut ids: Vec<&String> = ids
            .iter()
            .filter(|i| all_done || a.store.parent_of(i).is_none_or(|p| !ids.contains(&p)))
            .collect();
        // Back: parents first. A subtask reopened first reopens its parent
        // too, and the parent's own reopen then fails (agy 2차 #8b).
        ids.sort_by_key(|i| a.store.get(i).is_some_and(|t0| t0.parent.is_some()));
        ids.iter()
            .map(|i| {
                if all_done {
                    Op::Undone((*i).clone(), due_of(&a, i))
                } else {
                    Op::Done((*i).clone(), due_of(&a, i))
                }
            })
            .filter(|op| {
                matches!(op, Op::Undone(..)) || a.store.get(op_id(op)).is_some_and(|t0| !t0.done)
            })
            .collect()
    };
    let n = ops.len();
    if apply(app, ops, vec![]) {
        app.borrow_mut()
            .toast(&tf("{} tasks changed", &[&n.to_string()]), 0, "undo");
    }
    view::refresh(app);
    view::fill_detail(app);
}

fn op_id(op: &Op) -> &str {
    match op {
        Op::Done(i, _)
        | Op::Undone(i, _)
        | Op::Delete(i)
        | Op::Restore(i)
        | Op::Edit(i, _)
        | Op::Move(i, _)
        | Op::Order(i, _) => i,
        _ => "",
    }
}

fn delete(app: &Shared, ids: Vec<String>) {
    // A subtask whose parent goes too goes with it (the cascade): no
    // second delete that finds it gone (agy review #8).
    let ids: Vec<String> = {
        let a = app.borrow();
        ids.iter()
            .filter(|i| a.store.parent_of(i).is_none_or(|p| !ids.contains(&p)))
            .cloned()
            .collect()
    };
    if ids.is_empty() {
        return;
    }
    let title = app
        .borrow()
        .store
        .get(&ids[0])
        .map(|t0| t0.title.clone())
        .unwrap_or_default();
    let ops = ids.iter().map(|i| Op::Delete(i.clone())).collect();
    if !apply(app, ops, vec![]) {
        view::refresh(app);
        return;
    }
    let msg = if ids.len() == 1 {
        tf("“{}” went to the trash", &[&title])
    } else {
        tf("{} tasks went to the trash", &[&ids.len().to_string()])
    };
    app.borrow_mut().toast(&msg, 2, "undo");
    {
        let mut a = app.borrow_mut();
        if a.detail.as_ref().is_some_and(|d| ids.contains(d)) {
            a.detail = None;
            a.detail_dirty.clear();
            a.ui.set_detail_open(false);
            // The panel's button had the focus; keys must still arrive.
            a.ui.invoke_focus_keys();
        }
    }
    // The cursor goes to the next row.
    let next = {
        let a = app.borrow();
        let all = shown_ids(&a);
        let i = all.iter().position(|x| *x == ids[0]).unwrap_or(0);
        all.iter()
            .skip(i)
            .find(|x| !ids.contains(x))
            .cloned()
            .or_else(|| all.iter().take(i).rev().find(|x| !ids.contains(x)).cloned())
    };
    view::refresh(app);
    if let Some(n) = next {
        set_cursor(app, &n, false);
    }
}

fn set_star(app: &Shared, ids: Vec<String>, on: bool) {
    let ops: Vec<Op> = {
        let a = app.borrow();
        ids.iter()
            .filter(|i| a.store.get(i).is_some_and(|t0| t0.star != on))
            .map(|i| {
                Op::Edit(
                    i.clone(),
                    Change {
                        star: Some(on),
                        ..Change::default()
                    },
                )
            })
            .collect()
    };
    if !ops.is_empty() {
        apply(app, ops, vec![]);
    }
    view::refresh(app);
    view::fill_detail(app);
}

fn star(app: &Shared, ids: Vec<String>) {
    let ops: Vec<Op> = {
        let a = app.borrow();
        let on = ids
            .iter()
            .any(|i| a.store.get(i).is_some_and(|t0| !t0.star));
        ids.iter()
            .map(|i| {
                Op::Edit(
                    i.clone(),
                    Change {
                        star: Some(on),
                        ..Change::default()
                    },
                )
            })
            .collect()
    };
    apply(app, ops, vec![]);
    view::refresh(app);
    view::fill_detail(app);
}

/// Alt+↑↓ and V: one place up or down, inside a list's hand order.
fn shift_order(app: &Shared, n: i32) -> bool {
    let ordered = {
        let a = app.borrow();
        a.search.is_none() && a.filter == View::All
    };
    if !ordered {
        app.borrow_mut()
            .toast(t("Date views cannot be reordered"), 0, "");
        return true;
    }
    let (id, other, up) = {
        let a = app.borrow();
        let Some(id) = a.cursor.clone() else {
            return false;
        };
        let Some(li) = a.store.find(&id).map(|x| x.0) else {
            return false;
        };
        if !tree_ui::hand_sorted(&a) {
            drop(a);
            app.borrow_mut().toast(
                t("Sorted lists keep their order: choose My order to move tasks"),
                0,
                "",
            );
            return true;
        }
        // Neighbours: open rows of the same list and parent, as shown.
        let par = a.store.parent_of(&id);
        let same: Vec<String> = shown_ids(&a)
            .into_iter()
            .filter(|i| {
                a.store.find(i).is_some_and(|(l, _)| l == li)
                    && a.store.get(i).is_some_and(|t0| !t0.done)
                    && a.store.parent_of(i) == par
            })
            .collect();
        let Some(i) = same.iter().position(|x| *x == id) else {
            return false;
        };
        // Ctrl+Shift+↑↓, V's Home/End: to the first or last place.
        let j = (to_int::<i64>(i) + i64::from(n)).clamp(0, to_int::<i64>(same.len()) - 1);
        if j == to_int::<i64>(i) {
            return true;
        }
        (id, same[to_index(j)].clone(), n < 0)
    };
    let place = if up {
        Place::Before(other)
    } else {
        Place::After(other)
    };
    let moving = app.borrow().moving.is_some();
    let before = app.borrow().undo.len();
    apply(app, vec![Op::Order(id.clone(), place)], vec![]);
    if moving {
        // V makes one undo step when it ends, not one per arrow.
        let mut a = app.borrow_mut();
        if a.undo.len() > before {
            a.undo.pop();
        }
    }
    view::refresh(app);
    view::keep_in_view(app);
    true
}

fn start_move(app: &Shared) -> bool {
    let id = app.borrow().cursor.clone();
    let Some(id) = id else { return false };
    let ordered = {
        let a = app.borrow();
        a.search.is_none() && a.filter == View::All
    };
    if !ordered {
        app.borrow_mut()
            .toast(t("Date views cannot be reordered"), 0, "");
        return true;
    }
    // A sorted list: no move mode whose every step is refused (agy review #24).
    if !tree_ui::hand_sorted(&app.borrow()) {
        app.borrow_mut().toast(
            t("Sorted lists keep their order: choose My order to move tasks"),
            0,
            "",
        );
        return true;
    }
    // A finished task has no hand order to move in.
    if app.borrow().store.get(&id).is_none_or(|t0| t0.done) {
        return false;
    }
    {
        let mut a = app.borrow_mut();
        let title = a
            .store
            .get(&id)
            .map(|t0| t0.title.clone())
            .unwrap_or_default();
        a.move_start = place_now(&a.store, &id);
        a.moving = Some(id);
        a.ui.set_moving_text(tf("Moving “{}”: ↑ ↓, then Enter or Esc", &[&title]).into());
    }
    view::mark(app);
    view::render(app);
    true
}

/// V ends: where the task is now stays, as one undo step.
fn end_move(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        let id = a.moving.take();
        let start = a.move_start.take();
        if let (Some(id), Some(start)) = (id, start) {
            let now = place_now(&a.store, &id);
            if let Some(now) = now.filter(|p| *p != start) {
                a.push_step(Step {
                    undo: vec![Op::Order(id.clone(), start)],
                    redo: vec![Op::Order(id, now)],
                });
            }
        }
        a.ui.set_moving_text(SharedString::new());
    }
    view::mark(app);
    view::render(app);
}

fn cancel_move(app: &Shared) {
    let back = {
        let mut a = app.borrow_mut();
        let id = a.moving.take();
        let start = a.move_start.take();
        a.ui.set_moving_text(SharedString::new());
        id.zip(start)
            .filter(|(id, start)| place_now(&a.store, id).as_ref() != Some(start))
    };
    if let Some((id, start)) = back {
        let before = app.borrow().undo.len();
        apply(app, vec![Op::Order(id, start)], vec![]);
        let mut a = app.borrow_mut();
        if a.undo.len() > before {
            a.undo.pop();
        }
    }
    view::refresh(app);
    view::mark(app);
    view::render(app);
}

fn reorder_to(app: &Shared, ids: Vec<String>, top: bool) {
    // Only where hand order shows: never an unseen change (agy review #24).
    let refused = {
        let a = app.borrow();
        if a.search.is_some() || a.filter != View::All {
            Some(t("Date views cannot be reordered"))
        } else if !tree_ui::hand_sorted(&a) {
            Some(t(
                "Sorted lists keep their order: choose My order to move tasks",
            ))
        } else {
            None
        }
    };
    if let Some(m) = refused {
        app.borrow_mut().toast(m, 0, "");
        return;
    }
    let ids: Vec<String> = {
        let a = app.borrow();
        ids.into_iter()
            .filter(|i| a.store.get(i).is_some_and(|t0| !t0.done))
            .collect()
    };
    let ops: Vec<Op> = if top {
        ids.iter()
            .rev()
            .map(|i| Op::Order(i.clone(), Place::Top))
            .collect()
    } else {
        ids.iter()
            .map(|i| Op::Order(i.clone(), Place::Bottom))
            .collect()
    };
    apply(app, ops, vec![]);
    view::refresh(app);
    view::keep_in_view(app);
}

fn move_to_list(app: &Shared, ids: Vec<String>, list: &str) {
    let ops: Vec<Op> = {
        let a = app.borrow();
        // A subtask whose parent moves too goes along with it, still its
        // subtask: moved alone first it would leave the parent (agy 2차 #8a).
        ids.iter()
            .filter(|i| {
                a.store.list_of(i).is_some_and(|l| l.id != list)
                    && a.store.parent_of(i).is_none_or(|p| !ids.contains(&p))
            })
            .map(|i| Op::Move(i.clone(), list.to_string()))
            .collect()
    };
    let n = ops.len();
    if n == 0 {
        return;
    }
    if apply(app, ops, vec![]) {
        let name = app
            .borrow()
            .store
            .list(list)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        app.borrow_mut()
            .toast(&tf("Moved to {}", &[&name]), 0, "undo");
    }
    view::refresh(app);
    view::fill_detail(app);
}

fn set_due(app: &Shared, ids: Vec<String>, date: Option<Date>) {
    let ops: Vec<Op> = {
        let a = app.borrow();
        ids.iter()
            .filter_map(|i| {
                let t0 = a.store.get(i)?;
                let due = date.map(|d| Due {
                    date: d,
                    time: t0.due.and_then(|x| x.time),
                });
                let mut ch = Change {
                    due: Some(due),
                    ..Change::default()
                };
                if due.is_none() && t0.remind.is_some() {
                    ch.remind = Some(None);
                }
                if due.is_none() && t0.repeat.is_some() {
                    ch.repeat = Some(None);
                }
                // A first due takes the default reminder (§3 settings).
                if t0.due.is_none() && due.is_some() && t0.remind.is_none() {
                    ch.remind = Some(default_remind(&a, due));
                }
                Some(Op::Edit(i.clone(), ch))
            })
            .collect()
    };
    apply(app, ops, vec![]);
    view::refresh(app);
    view::fill_detail(app);
}

fn default_remind(a: &App, due: Option<Due>) -> Option<Remind> {
    let due = due?;
    if a.settings.remind.is_empty() {
        return None;
    }
    if due.time.is_some() {
        Remind::parse(&a.settings.remind)
    } else {
        Remind::parse("0d@09:00")
    }
}

fn set_time(app: &Shared, id: &str, time: Option<(u8, u8)>) {
    let ch = {
        let a = app.borrow();
        let Some(t0) = a.store.get(id) else { return };
        let Some(d) = t0.due else { return };
        let mut ch = Change {
            due: Some(Some(Due { date: d.date, time })),
            ..Change::default()
        };
        // A reminder in minutes needs a time; a day's reminder needs none.
        if let Some(r) = &t0.remind
            && time.is_none()
            && !r.text().contains('@')
        {
            ch.remind = Some(Remind::parse("0d@09:00"));
        }
        ch
    };
    apply(app, vec![Op::Edit(id.to_string(), ch)], vec![]);
    view::refresh(app);
    view::fill_detail(app);
}

fn set_remind(app: &Shared, ids: Vec<String>, r: &str) {
    let ops: Vec<Op> = ids
        .iter()
        .map(|i| {
            Op::Edit(
                i.clone(),
                Change {
                    remind: Some(Remind::parse(r)),
                    ..Change::default()
                },
            )
        })
        .collect();
    apply(app, ops, vec![]);
    view::refresh(app);
    view::fill_detail(app);
}

// ---------------------------------------------------------------- detail

fn open_detail(app: &Shared, id: &str) {
    if !flush_detail(app) {
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.detail = Some(id.to_string());
        a.detail_dirty.clear();
        a.ui.set_detail_open(true);
    }
    view::fill_detail(app);
}

/// False when the detail stays (what was typed could not be written yet).
fn close_detail(app: &Shared) -> bool {
    if !flush_detail(app) {
        return false;
    }
    let mut a = app.borrow_mut();
    a.detail = None;
    a.ui.set_detail_open(false);
    a.ui.invoke_focus_keys();
    true
}

fn detail_edit(app: &Shared, field: &str) {
    let mut a = app.borrow_mut();
    a.detail_dirty.insert(field.to_string());
    // Saved 500 ms after typing stops (§7).
    let w = a.me.clone();
    a.detail_timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(500),
        move || {
            if let Some(app) = w.upgrade() {
                flush_detail(&app);
            }
        },
    );
}

/// Writes what was typed in the detail panel (one undo step).
/// False while the "changed outside" question is up: the caller must then
/// keep the panel (closing it would drop what was typed).
fn flush_detail(app: &Shared) -> bool {
    let (id, ch) = {
        let mut a = app.borrow_mut();
        a.detail_timer.stop();
        // Waiting for "keep mine or load the new text": nothing is written.
        if a.confirm.starts_with("detail:") {
            return false;
        }
        if a.detail_dirty.is_empty() {
            return true;
        }
        let Some(id) = a.detail.clone() else {
            a.detail_dirty.clear();
            return true;
        };
        let dirty = std::mem::take(&mut a.detail_dirty);
        let mut ch = Change::default();
        if dirty.contains("title") {
            let title = a.ui.get_d_title().trim().to_string();
            if !title.is_empty() {
                ch.title = Some(title);
            }
        }
        if dirty.contains("note") {
            ch.note = Some(a.ui.get_d_note().to_string());
        }
        if dirty.contains("tags") {
            ch.tags = Some(
                a.ui.get_d_tags()
                    .split([' ', ','])
                    .map(|s| s.trim().trim_start_matches('#').to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            );
        }
        (id, ch)
    };
    if ch.title.is_none() && ch.note.is_none() && ch.tags.is_none() {
        return true;
    }
    let fields: Vec<&str> = [
        ("title", ch.title.is_some()),
        ("note", ch.note.is_some()),
        ("tags", ch.tags.is_some()),
    ]
    .into_iter()
    .filter(|x| x.1)
    .map(|x| x.0)
    .collect();
    let r = apply_r(app, vec![Op::Edit(id.clone(), ch)], vec![], true);
    if let Err(f) = r {
        // What was typed stays in the fields (a reload must not overwrite it).
        let mut a = app.borrow_mut();
        a.detail_dirty
            .extend(fields.iter().map(std::string::ToString::to_string));
        if matches!(f, Fail::Refused(WriteError::Changed(_)))
            && a.detail.as_deref() == Some(id.as_str())
        {
            // Changed outside while typing: never overwrite, ask (§7).
            a.confirm = format!("detail:{id}");
            a.ui.set_confirm_title(t("This task changed outside").into());
            a.ui.set_confirm_text(t("It changed outside while you typed. Yes keeps what you typed; No shows the new text.").into());
            a.ui.set_confirm_danger(false);
            a.ui.set_confirm_yes(true);
            // Raised by a key (Esc in the field, Esc or a click to close):
            // shown when the key is let go, else its release would also
            // answer the question (no) and drop the text.
            if a.ui.get_held() {
                ASK_ON_UP.with(|x| x.set(true));
            } else {
                let c = a.confirm.clone();
                a.ui.set_confirm_id(c.into());
            }
        }
    }
    view::refresh(app);
    !app.borrow().confirm.starts_with("detail:")
}

fn detail_act(app: &Shared, act: &str) {
    let Some(id) = app.borrow().detail.clone() else {
        return;
    };
    match act {
        "close" => {
            close_detail(app);
        }
        "save" => {
            flush_detail(app);
            view::fill_detail(app);
        }
        "star" => star(app, vec![id]),
        "check" => check(app, &id),
        "due" => dp_open(app, "due", vec![id]),
        "time" => {
            let has = app
                .borrow()
                .store
                .get(&id)
                .is_some_and(|t0| t0.due.is_some());
            if has {
                tk_open(app, "time", vec![id], t("Due time (empty = all day)"));
            }
        }
        "remind" => remind_menu(app, vec![id], None),
        "list" => list_menu(app, "move", vec![id], None),
        "delete" => delete(app, vec![id]),
        // A phone's detail: a new subtask under this one, typed in its row.
        // Not while the detail stays (its write is asked about), and the
        // new row is drawn in the list, not in search results (agy Todo #10).
        "sub" => {
            if !close_detail(app) {
                return;
            }
            if app.borrow().search.is_some() {
                search_end(app);
            }
            tree_ui::add_sub(app, &id);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- date picker, keypad

fn dp_open(app: &Shared, for_: &str, ids: Vec<String>) {
    if ids.is_empty() {
        return;
    }
    let d = {
        let mut a = app.borrow_mut();
        let d = ids
            .first()
            .and_then(|i| due_of(&a, i))
            .map_or_else(|| view::today(&a), |x| x.date);
        a.dp_for = for_.into();
        a.targets = ids;
        a.dp_month = (d.y, d.m);
        a.ui.set_dp_can_clear(true);
        a.ui.set_popup_open(false);
        a.ui.set_menu_open(false);
        d
    };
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
    let today = view::today(&a);
    let picked = if a.dp_for == "quick" {
        a.quick_due
    } else {
        a.targets
            .first()
            .and_then(|i| due_of(&a, i))
            .map(|d| d.date)
    };
    let cells: Vec<DateCell> = grid
        .iter()
        .map(|d| DateCell {
            day: i32::from(d.d),
            dim: d.m != m,
            today: *d == today,
            picked: Some(*d) == picked,
            kind: if d.weekday() == 6 || a.holidays.is_holiday(*d) {
                2
            } else {
                i32::from(d.weekday() == 5)
            },
            lunar: SharedString::new(),
            spoken: view::date_text(*d, today, "ymd").into(),
        })
        .collect();
    a.ui.set_dp_cells(model(cells));
    let title = if i18n::lang() == "ko" {
        format!("{y}년 {m}월")
    } else {
        format!("{m}/{y}")
    };
    a.ui.set_dp_title(title.into());
    if let Some(c) = cursor_on
        && let Some(i) = grid.iter().position(|x| *x == c)
    {
        a.ui.set_dp_cursor(to_int::<i32>(i));
    }
}

fn dp_pick(app: &Shared, d: Option<Date>) {
    if app.borrow().dp_for == "quick" {
        app.borrow().ui.set_dp_open(false);
        quick_due_set(app, d);
        return;
    }
    let ids = {
        let a = app.borrow();
        a.ui.set_dp_open(false);
        a.targets.clone()
    };
    set_due(app, ids, d);
    refocus(app);
}

fn refocus(app: &Shared) {
    app.borrow().ui.invoke_focus_keys();
}

fn tk_open(app: &Shared, for_: &str, ids: Vec<String>, title: &str) {
    let mut a = app.borrow_mut();
    a.tk_for = for_.into();
    a.targets = ids;
    a.tk_digits.clear();
    a.ui.set_popup_open(false);
    a.ui.set_tk_title(title.into());
    a.ui.set_tk_text("--:--".into());
    a.ui.set_tk_open(true);
}

fn tk_key(app: &Shared, k: &str) {
    match k {
        "cancel" => {
            app.borrow().ui.set_tk_open(false);
            refocus(app);
            return;
        }
        "back" => {
            app.borrow_mut().tk_digits.pop();
        }
        "ok" => {
            let digits = app.borrow().tk_digits.clone();
            let hm = match digits.len() {
                0 => None,
                1 | 2 => Some((digits.parse::<u8>().unwrap_or(0), 0)),
                3 => Some((
                    digits[..1].parse::<u8>().unwrap_or(0),
                    digits[1..].parse::<u8>().unwrap_or(0),
                )),
                _ => Some((
                    digits[..2].parse::<u8>().unwrap_or(0),
                    digits[2..4].parse::<u8>().unwrap_or(0),
                )),
            };
            if hm.is_some_and(|(h, m)| h > 23 || m > 59) {
                app.borrow_mut().toast(t("Not a time"), 1, "");
                return;
            }
            let (for_, ids) = {
                let a = app.borrow();
                a.ui.set_tk_open(false);
                (a.tk_for.clone(), a.targets.clone())
            };
            match for_.as_str() {
                "time" => {
                    for id in &ids {
                        set_time(app, id, hm);
                    }
                }
                "remind" => {
                    if let Some((h, m)) = hm {
                        set_remind(app, ids, &format!("0d@{h:02}:{m:02}"));
                    }
                }
                _ => {}
            }
            refocus(app);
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

// ---------------------------------------------------------------- menus

fn entry(id: &str, label: &str, key: &str) -> MenuEntry {
    MenuEntry {
        id: id.into(),
        label: label.into(),
        key: key.into(),
        ..MenuEntry::default()
    }
}

fn sep() -> MenuEntry {
    MenuEntry {
        separator: true,
        ..MenuEntry::default()
    }
}

fn show_popup(app: &Shared, kind: &str, id: &str, items: Vec<MenuEntry>, at: Option<(f32, f32)>) {
    let mut a = app.borrow_mut();
    a.popup = (kind.into(), id.into());
    let (x, y) = at.unwrap_or_else(|| {
        let y = a
            .cursor
            .as_deref()
            .and_then(|c| view::place_of(&a, c))
            .map_or(120.0, |(y, _)| y + a.ui.get_list_y() + 120.0);
        (
            a.ui.window()
                .size()
                .to_logical(a.ui.window().scale_factor())
                .width
                * 0.3
                + 200.0,
            y,
        )
    });
    // A cursor row scrolled above the list would put the menu off the top.
    let y = y.max(44.0);
    a.ui.set_menu_open(false);
    a.ui.set_glass_open(false);
    a.ui.set_popup_items(model(items));
    a.ui.set_popup_x(x);
    a.ui.set_popup_y(y);
    if IN_CHOSE.with(std::cell::Cell::get) {
        // A sub-menu from a menu's choice: open = false → true in one turn
        // would not count as a change, so the menu would get no focus and
        // keep the old highlight. Open it on the next turn.
        let w = a.ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(16), move || {
            if let Some(ui) = w.upgrade() {
                ui.set_popup_open(true);
            }
        });
    } else {
        a.ui.set_popup_open(true);
    }
}

fn row_menu(app: &Shared, at: Option<(f32, f32)>) {
    let ids = targets(&app.borrow());
    let Some(first) = ids.first().cloned() else {
        return;
    };
    let (done, star) = app
        .borrow()
        .store
        .get(&first)
        .map_or((false, false), |t0| (t0.done, t0.star));
    app.borrow_mut().targets.clone_from(&ids);
    let mut items = vec![
        entry(
            "check",
            if done { t("Not done") } else { t("Done") },
            "Space",
        ),
        entry("due", t("Due…"), "D"),
        entry("remind", t("Reminder…"), "B"),
        entry(
            "star",
            if star { t("Unstar") } else { t("Star") },
            if star { "-" } else { "+" },
        ),
        entry("move", t("Move to list…"), "M"),
    ];
    if ids.len() == 1 {
        items.push(entry("open", t("Details"), "E"));
        items.push(entry("rename", t("Edit title"), "Enter"));
        if !done {
            items.push(entry("sub", t("Add a subtask"), "A"));
        }
    }
    let is_sub = app.borrow().store.parent_of(&first).is_some();
    if !done {
        items.push(if is_sub {
            entry("outdent", t("Not a subtask"), "[")
        } else {
            entry("indent", t("Make a subtask"), "]")
        });
    }
    items.push(sep());
    items.push(entry("top", t("To the top"), "Ctrl+Shift+↑"));
    items.push(entry("bottom", t("To the bottom"), "Ctrl+Shift+↓"));
    items.push(sep());
    let mut del = entry("delete", t("To the trash"), "Del");
    del.danger = true;
    items.push(del);
    show_popup(app, "row", &first, items, at);
}

fn list_menu(app: &Shared, kind: &str, ids: Vec<String>, at: Option<(f32, f32)>) {
    let items: Vec<MenuEntry> = {
        let a = app.borrow();
        let cur = ids
            .first()
            .and_then(|i| a.store.list_of(i))
            .map(|l| l.id.clone());
        a.store
            .lists
            .iter()
            .map(|e| {
                let mut m = entry(&e.list.id, &e.list.name, "");
                if cur.as_deref() == Some(e.list.id.as_str()) {
                    m.caption = t("now").into();
                }
                m
            })
            .collect()
    };
    if kind == "move" && ids.is_empty() {
        return;
    }
    app.borrow_mut().targets = ids;
    show_popup(app, kind, "", items, at);
}

fn remind_menu(app: &Shared, ids: Vec<String>, at: Option<(f32, f32)>) {
    // Only tasks with a due can ring; minute offsets only when every one has a time
    // (a date-only due starts at 00:00, so −10 min would ring the night before).
    let (ids, timed): (Vec<String>, bool) = {
        let a = app.borrow();
        let dues: Vec<(String, Due)> = ids
            .iter()
            .filter_map(|i| due_of(&a, i).map(|d| (i.clone(), d)))
            .collect();
        let timed = dues.iter().all(|(_, d)| d.time.is_some());
        (dues.into_iter().map(|x| x.0).collect(), timed)
    };
    if ids.is_empty() {
        app.borrow_mut().toast(t("Set a due first (D)"), 1, "");
        return;
    }
    let mut items = if timed {
        vec![
            entry("0m", t("At the due time"), ""),
            entry("-10m", t("10 min before"), ""),
            entry("-1h", t("1 hour before"), ""),
            entry(
                "-1d@09:00",
                &view::remind_text(&app.borrow(), "-1d@09:00"),
                "",
            ),
        ]
    } else {
        vec![
            entry(
                "0d@09:00",
                &view::remind_text(&app.borrow(), "0d@09:00"),
                "",
            ),
            entry(
                "-1d@09:00",
                &view::remind_text(&app.borrow(), "-1d@09:00"),
                "",
            ),
        ]
    };
    items.push(entry("custom", t("At a time…"), ""));
    items.push(entry("off", t("No reminder"), ""));
    // Clock rings the reminders; say so when it is not running (§9.2).
    // A phone posts its own reminders (platform::post_reminders).
    let clock_off =
        !platform::MOBILE && !glasslet_shell::instance::running(&app.borrow().clock_state);
    if clock_off {
        items.push(sep());
        let mut m = entry("start-clock", t("Clock is off, so it will not ring"), "");
        m.caption = t("Start Clock").into();
        m.danger = true;
        items.push(m);
    }
    app.borrow_mut().targets = ids;
    show_popup(app, "remind", "", items, at);
}

fn side_menu(app: &Shared, id: &str, at: Option<(f32, f32)>) {
    let Some(l) = id.strip_prefix("l:") else {
        return;
    };
    let is_default = l == glasslet_todo_core::store::DEFAULT_LIST;
    // Google Tasks' list menu: the sorts first, the current one ticked, then
    // the list's own actions.
    let cur = app
        .borrow()
        .sort
        .get(l)
        .cloned()
        .unwrap_or_else(|| "mine".into());
    let mut items: Vec<MenuEntry> = glasslet_todo_core::Sort::ALL
        .iter()
        .map(|so| MenuEntry {
            tickable: true,
            checked: so.name() == cur,
            ..entry(&format!("sort:{}", so.name()), sort_word(*so), "")
        })
        .collect();
    items.insert(
        0,
        MenuEntry {
            heading: true,
            ..entry("", t("Sort by"), "")
        },
    );
    // Then as Google Tasks: rename, delete; clear the finished; and
    // Glasslet's own (tint, order) last.
    items.extend([sep(), entry("rename", t("Rename list"), "")]);
    if !is_default {
        let mut d = entry("remove", t("Delete list"), "");
        d.danger = true;
        items.push(d);
    }
    items.extend([
        sep(),
        entry("clear", t("Delete all completed tasks"), ""),
        sep(),
        entry("tint", t("Tint…"), ""),
        entry("up", t("Move up"), ""),
        entry("down", t("Move down"), ""),
    ]);
    show_popup(app, "side", l, items, at);
}

fn popup_chose(app: &Shared, choice: &str) {
    let (kind, pid) = app.borrow().popup.clone();
    let ids = app.borrow().targets.clone();
    match kind.as_str() {
        "row" => match choice {
            "check" => check_targets(app),
            "due" => dp_open(app, "due", ids),
            "remind" => remind_menu(app, ids, None),
            "star" => star(app, ids),
            "move" => list_menu(app, "move", ids, None),
            "open" => open_detail(app, &pid),
            "rename" => tree_ui::start_edit(app, &pid),
            "sub" => tree_ui::add_sub(app, &pid),
            "indent" => tree_ui::indent(app, ids, true),
            "outdent" => tree_ui::indent(app, ids, false),
            "top" => reorder_to(app, ids, true),
            "bottom" => reorder_to(app, ids, false),
            "delete" => delete(app, ids),
            _ => {}
        },
        "move" => move_to_list(app, ids, choice),
        "goto" => go(app, Where::List(choice.to_string())),
        "remind" => match choice {
            "custom" => tk_open(app, "remind", ids, t("Remind at (on the due day)")),
            "off" => set_remind(app, ids, ""),
            "start-clock" => start_clock(app),
            r => set_remind(app, ids, r),
        },
        "side" => side_chose(app, &pid, choice),
        "sort" => {
            {
                let mut a = app.borrow_mut();
                if choice == "mine" {
                    a.sort.remove(&pid);
                } else {
                    a.sort.insert(pid.clone(), choice.to_string());
                }
                a.save_view();
                a.replace_rows.set(false);
            }
            view::refresh(app);
        }
        "tint" => {
            apply(
                app,
                vec![Op::ListTint(pid.clone(), choice.to_string())],
                vec![],
            );
            view::refresh(app);
        }
        "deflist" => {
            let mut a = app.borrow_mut();
            a.settings.default_list = choice.to_string();
            a.save_settings();
            drop(a);
            pages::settings_rows(app);
        }
        _ => {}
    }
}

fn sort_word(so: glasslet_todo_core::Sort) -> &'static str {
    match so {
        glasslet_todo_core::Sort::Mine => t("As I ordered"),
        glasslet_todo_core::Sort::Date => t("Date"),
        glasslet_todo_core::Sort::Starred => t("Starred first"),
        glasslet_todo_core::Sort::Recent => t("Recently added"),
        glasslet_todo_core::Sort::Title => t("Title"),
    }
}

fn side_chose(app: &Shared, l: &str, choice: &str) {
    if let Some(so) = choice.strip_prefix("sort:") {
        app.borrow_mut().popup = ("sort".into(), l.to_string());
        return popup_chose(app, so);
    }
    match choice {
        "rename" => start_list_edit(app, l),
        "sort" => {
            // Google Tasks' list sorts: my order, date, starred, recent.
            let cur = app
                .borrow()
                .sort
                .get(l)
                .cloned()
                .unwrap_or_else(|| "mine".into());
            let items: Vec<MenuEntry> = glasslet_todo_core::Sort::ALL
                .iter()
                .map(|so| {
                    let mut m = entry(so.name(), sort_word(*so), "");
                    if so.name() == cur {
                        m.caption = t("now").into();
                    }
                    m
                })
                .collect();
            show_popup(app, "sort", l, items, None);
        }
        "tint" => {
            let items: Vec<MenuEntry> = glasslet_shell::tint::TINTS
                .iter()
                .map(|n| entry(n, t(tint_word(n)), ""))
                .collect();
            show_popup(app, "tint", l, items, None);
        }
        "up" | "down" => {
            let place = {
                let a = app.borrow();
                let Some(i) = a.store.list_index(l) else {
                    return;
                };
                let j = if choice == "up" {
                    i.checked_sub(1)
                } else {
                    Some(i + 1).filter(|j| *j < a.store.lists.len())
                };
                let Some(j) = j else { return };
                let other = a.store.lists[j].list.id.clone();
                if choice == "up" {
                    Place::Before(other)
                } else {
                    Place::After(other)
                }
            };
            apply(app, vec![Op::ListOrder(l.to_string(), place)], vec![]);
            view::refresh(app);
        }
        "clear" => {
            let mut a = app.borrow_mut();
            let name = a.store.list(l).map(|x| x.name.clone()).unwrap_or_default();
            a.confirm = format!("clear:{l}");
            a.ui.set_confirm_title(t("Finished tasks to the trash?").into());
            a.ui.set_confirm_text(
                tf(
                    "The finished tasks of {} go to the trash (kept 30 days).",
                    &[&name],
                )
                .into(),
            );
            a.ui.set_confirm_danger(false);
            a.ui.set_confirm_yes(false);
            let c = a.confirm.clone();
            a.ui.set_confirm_id(c.into());
        }
        "remove" => {
            let name = app
                .borrow()
                .store
                .list(l)
                .map(|x| x.name.clone())
                .unwrap_or_default();
            if apply(app, vec![Op::ListRemove(l.to_string())], vec![]) {
                app.borrow_mut()
                    .toast(&tf("List {} went to the trash", &[&name]), 2, "undo");
            }
            // The list shown went: refresh gives the focus to its neighbour.
            view::refresh(app);
            view::board_show_current(app);
        }
        _ => {}
    }
}

fn start_clock(app: &Shared) {
    if glasslet_shell::paths::is_scratch() {
        app.borrow_mut()
            .toast(t("A scratch run does not start Clock"), 0, "");
        return;
    }
    let exe = std::env::current_exe().ok().and_then(|p| {
        p.parent().map(|d| {
            d.join(if cfg!(windows) {
                "glasslet-clock.exe"
            } else {
                "glasslet-clock"
            })
        })
    });
    match exe
        .filter(|p| p.exists())
        .map(|p| std::process::Command::new(p).arg("--background").spawn())
    {
        Some(Ok(_)) => app.borrow_mut().toast(t("Clock started"), 0, ""),
        _ => app
            .borrow_mut()
            .toast(t("Clock was not found next to Todo"), 1, ""),
    }
}

// ---------------------------------------------------------------- lists

fn start_list_edit(app: &Shared, l: &str) {
    let mut a = app.borrow_mut();
    let name = if l == "+new" {
        String::new()
    } else {
        a.store.list(l).map(|x| x.name.clone()).unwrap_or_default()
    };
    a.side_edit = l.to_string();
    // The views, the LISTS heading, then the lists (as view::side lays them).
    if let Some(i) = a.store.list_index(l) {
        a.ui.set_side_edit_y(
            view::SIDE_TOP
                + 26.0
                + to_f32(view::SIDE_VIEWS) * view::SIDE_ROW
                + 26.0
                + to_f32(i) * view::SIDE_ROW,
        );
    }
    a.ui.set_side_edit_text(name.into());
    a.ui.set_side_edit_id(if l == "+new" {
        "+new".into()
    } else {
        format!("l:{l}").into()
    });
}

fn side_edit_done(app: &Shared, ok: bool) {
    let (l, name) = {
        let mut a = app.borrow_mut();
        let l = std::mem::take(&mut a.side_edit);
        a.ui.set_side_edit_id(SharedString::new());
        (l, a.ui.get_side_edit_text().trim().to_string())
    };
    if !ok || name.is_empty() {
        return;
    }
    if l == "+new" {
        let r = app.borrow_mut().store.list_add(&name, None, now_ms());
        match r {
            Ok(id) => {
                app.borrow_mut().push_step(Step {
                    undo: vec![Op::ListRemove(id.clone())],
                    redo: vec![Op::ListRestore(id.clone())],
                });
                go(app, Where::List(id));
            }
            Err(e) => {
                let m = werr(&e);
                app.borrow_mut().toast(&m, 1, "");
            }
        }
    } else {
        apply(app, vec![Op::ListName(l, name)], vec![]);
        view::refresh(app);
    }
}

// ---------------------------------------------------------------- quick add

fn lists_named(app: &App) -> Vec<(String, String)> {
    app.store
        .lists
        .iter()
        .map(|e| (e.list.id.clone(), e.list.name.clone()))
        .collect()
}

pub(crate) fn default_due(app: &App) -> Option<Date> {
    // The filter, not `at`: `at` stays a list once one exists (§25).
    (app.filter == View::Today && !app.quick_no_default).then(|| view::today(app))
}

fn quick_edited(app: &Shared, text: &str) {
    let mut a = app.borrow_mut();
    // A date picked before the title is typed still wins over Today's
    // default (agy Todo #11).
    if text.trim().is_empty() && a.quick_due.is_none() {
        a.quick_no_default = false;
        a.quick_alt = None;
    }
    let q = quick::parse(text, civil_now(&a), &lists_named(&a), default_due(&a), &[]);
    if !q.ambiguous {
        a.quick_alt = None;
    }
    let today = view::today(&a);
    let mut chips: Vec<QChip> = Vec::new();
    if text.trim().is_empty() {
        a.ui.set_quick_chips(model(chips));
        a.ui.set_quick_hint(SharedString::new());
        return;
    }
    for c in &q.chips {
        let (kind, text0) = match &c.kind {
            ChipKind::Due | ChipKind::DefaultDue => {
                let d = a.quick_alt.and_then(|i| q.alts.get(i).copied()).or(q.due);
                (
                    "due",
                    d.map(|d| view::due_text(&a, &d, today)).unwrap_or_default(),
                )
            }
            ChipKind::List(ListPick::Existing(id)) => (
                "list",
                format!(
                    "@{}",
                    a.store.list(id).map(|l| l.name.clone()).unwrap_or_default()
                ),
            ),
            ChipKind::List(ListPick::New(n)) => ("list", tf("New list {}", &[n])),
            ChipKind::Tag(tg) => ("tag", format!("#{tg}")),
            ChipKind::Star => ("star", "★".to_string()),
        };
        chips.push(QChip {
            kind: kind.into(),
            text: text0.into(),
            alt: false,
            on: false,
        });
    }
    // Another reading of the hour: ↓ ↑ pick (§5).
    for (i, d) in q.alts.iter().enumerate().take(2) {
        chips.push(QChip {
            kind: format!("alt:{i}").into(),
            text: format!("↓ {}", view::due_text(&a, d, today)).into(),
            alt: true,
            on: a.quick_alt == Some(i),
        });
    }
    let hint = if q.ambiguous {
        t("Another reading: ↓ ↑")
    } else {
        ""
    };
    a.ui.set_quick_chips(model(chips));
    a.ui.set_quick_hint(hint.into());
}

/// × on a chip: its words go back to the title (quoted, so they stay text).
fn quick_chip(app: &Shared, i: i32, alt: bool) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let kind = app
        .borrow()
        .ui
        .get_quick_chips()
        .row_data(to_index(i))
        .map(|c| c.kind.to_string())
        .unwrap_or_default();
    if alt {
        if let Some(n) = kind
            .strip_prefix("alt:")
            .and_then(|n| n.parse::<usize>().ok())
        {
            let mut a = app.borrow_mut();
            a.quick_alt = if a.quick_alt == Some(n) {
                None
            } else {
                Some(n)
            };
        }
        quick_edited(app, &text);
        return;
    }
    let q = {
        let a = app.borrow();
        quick::parse(&text, civil_now(&a), &lists_named(&a), default_due(&a), &[])
    };
    let Some(c) = q.chips.get(to_index(i)) else {
        return;
    };
    if c.kind == ChipKind::DefaultDue {
        app.borrow_mut().quick_no_default = true;
        quick_edited(app, &text);
        return;
    }
    // A removed date leaves the task undated, not "Today" again.
    if c.kind == ChipKind::Due {
        app.borrow_mut().quick_no_default = true;
    }
    let mut out = text.clone();
    let mut spans = c.ranges.clone();
    spans.sort_by_key(|r| std::cmp::Reverse(r.start));
    for r in spans {
        if r.end <= text.len() {
            let piece = text[r.clone()].to_string();
            out.replace_range(r, &format!("\"{piece}\""));
        }
    }
    app.borrow().ui.set_quick_text(out.clone().into());
    quick_edited(app, &out);
}

fn quick_key(app: &Shared, k: &str) {
    let text = app.borrow().ui.get_quick_text().to_string();
    let n = {
        let a = app.borrow();
        // Only two alternatives are shown as chips.
        quick::parse(&text, civil_now(&a), &lists_named(&a), default_due(&a), &[])
            .alts
            .len()
            .min(2)
    };
    if n == 0 {
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.quick_alt = match (a.quick_alt, k) {
            (None, "down") => Some(0),
            (Some(i), "down") => Some((i + 1).min(n - 1)),
            (Some(0), "up") => None,
            (Some(i), "up") => Some(i - 1),
            (x, _) => x,
        };
    }
    quick_edited(app, &text);
}

/// + or N: the quick-add field (a phone: its sheet, Google Tasks').
fn new_task(app: &Shared) {
    // A title typed in a row is kept first (its field's blur would take the
    // keys back from quick add later), and a search ends (its field hides
    // quick add).
    tree_ui::flush_inline(app);
    if app.borrow().search.is_some() {
        search_end(app);
    }
    let (mobile, list) = {
        let a = app.borrow();
        let list = match &a.at {
            Where::List(l) => l.clone(),
            // A view: the default list (Settings), as quick add did.
            Where::View(_) => {
                let d = a.settings.default_list.clone();
                if a.store.list(&d).is_some() {
                    d
                } else {
                    glasslet_todo_core::store::DEFAULT_LIST.to_string()
                }
            }
        };
        (a.ui.get_mobile(), list)
    };
    // The phone's layout (a wide Android window has the desktop's rows).
    if mobile {
        app.borrow().ui.set_sheet_open(true);
    } else {
        // Google Tasks: a new row at the top of the list, typed in place.
        tree_ui::open_top(app, &list);
    }
}

/// The sheet's date button (a phone): the date picker for the task being added.
fn quick_due_open(app: &Shared) {
    let d = {
        let mut a = app.borrow_mut();
        let d = a.quick_due.unwrap_or_else(|| view::today(&a));
        a.dp_for = "quick".into();
        a.targets = Vec::new();
        a.dp_month = (d.y, d.m);
        a.ui.set_dp_can_clear(a.quick_due.is_some());
        d
    };
    dp_fill(app, Some(d));
    app.borrow().ui.set_dp_open(true);
}

fn quick_due_set(app: &Shared, d: Option<Date>) {
    let text = {
        let mut a = app.borrow_mut();
        a.quick_due = d;
        // A date picked here wins over Today's default.
        a.quick_no_default = d.is_some() || a.quick_no_default;
        let text = d
            .map(|d| {
                view::due_text(
                    &a,
                    &Due {
                        date: d,
                        time: None,
                    },
                    view::today(&a),
                )
            })
            .unwrap_or_default();
        a.ui.set_quick_due(text.into());
        a.ui.get_quick_text()
    };
    quick_edited(app, &text);
}

/// The quick-add line (a phone: its sheet) empty again, with nothing kept.
fn reset_quick(a: &mut App) {
    a.quick_alt = None;
    a.quick_no_default = false;
    a.quick_due = None;
    a.ui.set_quick_text(SharedString::new());
    a.ui.set_quick_note(SharedString::new());
    a.ui.set_quick_star(false);
    a.ui.set_quick_due(SharedString::new());
}

fn quick_done(app: &Shared, ok: bool) {
    if !ok {
        return;
    }
    let text = app.borrow().ui.get_quick_text().to_string();
    let (q, alt, in_list) = {
        let a = app.borrow();
        let q = quick::parse(&text, civil_now(&a), &lists_named(&a), default_due(&a), &[]);
        // The sheet's date button (a phone) picks the date, not the words.
        let alt = a
            .quick_due
            .map(|d| Due {
                date: d,
                time: q.due.and_then(|x| x.time),
            })
            .or_else(|| a.quick_alt.and_then(|i| q.alts.get(i).copied()));
        let in_list = match &a.at {
            Where::List(l) => Some(l.clone()),
            Where::View(_) => None,
        };
        (q, alt, in_list)
    };
    if q.title.trim().is_empty() {
        if !text.trim().is_empty() {
            app.borrow_mut().toast(t("A task needs a title"), 1, "");
        }
        return;
    }
    let mut undo_extra = Vec::new();
    let list = match &q.list {
        Some(ListPick::Existing(id)) => Some(id.clone()),
        Some(ListPick::New(name)) => {
            let r = app.borrow_mut().store.list_add(name, None, now_ms());
            match r {
                Ok(id) => {
                    undo_extra.push(Op::ListRemove(id.clone()));
                    Some(id)
                }
                Err(e) => {
                    let m = werr(&e);
                    app.borrow_mut().toast(&m, 1, "");
                    return;
                }
            }
        }
        None => in_list.or_else(|| {
            let a = app.borrow();
            Some(a.settings.default_list.clone())
                .filter(|l| !l.is_empty() && a.store.list(l).is_some())
        }),
    };
    let due = alt.or(q.due);
    let (new, bottom) = {
        let a = app.borrow();
        let note = a.ui.get_quick_note().trim_end().to_string();
        (
            NewTask {
                title: q.title.clone(),
                due,
                star: q.star || a.ui.get_quick_star(),
                tags: q.tags.clone(),
                note,
                remind: default_remind(&a, due),
                ..NewTask::default()
            },
            a.settings.new_bottom,
        )
    };
    add_task(app, list, new, bottom, undo_extra, true);
}

/// Make `new` in `list` with an undo step, select it and say where it went
/// when that is not on screen. `quick`: it came from the quick-add line,
/// which empties after.
fn add_task(
    app: &Shared,
    list: Option<String>,
    new: NewTask,
    bottom: bool,
    undo_extra: Vec<Op>,
    quick: bool,
) -> Option<String> {
    let now = now_ms();
    let r = app
        .borrow_mut()
        .store
        .create(list.as_deref(), new.clone(), now);
    match r {
        Ok(id) => {
            if bottom {
                let _ = app.borrow_mut().store.reorder(&id, Place::Bottom, now);
            }
            let mut undo = vec![Op::Delete(id.clone())];
            let mut redo: Vec<Op> = undo_extra
                .iter()
                .filter_map(|op| {
                    if let Op::ListRemove(l) = op {
                        Some(Op::ListRestore(l.clone()))
                    } else {
                        None
                    }
                })
                .collect();
            redo.push(Op::Restore(id.clone()));
            undo.extend(undo_extra);
            app.borrow_mut().push_step(Step { undo, redo });
            {
                let mut a = app.borrow_mut();
                a.fresh.insert(id.clone());
                if quick {
                    reset_quick(&mut a);
                }
            }
            if quick {
                quick_edited(app, "");
            }
            view::refresh(app);
            {
                let mut a = app.borrow_mut();
                a.cursor = Some(id.clone());
                a.sel = [id.clone()].into_iter().collect();
            }
            view::mark(app);
            view::render(app);
            view::keep_in_view(app);
            // Shown somewhere else? Say where it went.
            let shown = app
                .borrow()
                .built
                .iter()
                .any(|b| b.task.as_deref() == Some(id.as_str()));
            if !shown {
                let name = app
                    .borrow()
                    .store
                    .list_of(&id)
                    .map(|l| l.name.clone())
                    .unwrap_or_default();
                app.borrow_mut()
                    .toast(&tf("Added to {}", &[&name]), 0, "undo");
            }
            let w = Rc::downgrade(app);
            let made = id.clone();
            slint::Timer::single_shot(Duration::from_millis(400), move || {
                if let Some(app) = w.upgrade() {
                    app.borrow_mut().fresh.remove(&id);
                    view::mark(&app);
                }
            });
            Some(made)
        }
        Err(e) if kept_back(&e) => {
            let mut a = app.borrow_mut();
            a.pending.push(Op::Create { list, new, bottom });
            a.retry_wait = 1;
            a.retry_at = now + 1000;
            // Kept for later: the next task starts clean (agy Todo #11).
            if quick {
                reset_quick(&mut a);
            }
            drop(a);
            if quick {
                quick_edited(app, "");
            }
            unsaved_banner(app);
            None
        }
        Err(e) => {
            let m = werr(&e);
            app.borrow_mut().toast(&m, 1, "");
            None
        }
    }
}

// ---------------------------------------------------------------- search

fn search_start(app: &Shared) {
    tree_ui::flush_inline(app);
    {
        let mut a = app.borrow_mut();
        a.store.load_done();
        a.search = Some(a.ui.get_search_text().to_string());
        a.ui.set_searching(true);
        a.cursor = None;
        a.sel.clear();
        a.ui.set_list_y(0.0);
        a.replace_rows.set(true);
    }
    view::refresh(app);
    app.borrow().ui.invoke_focus_search();
}

fn search_edited(app: &Shared, q: &str) {
    {
        let mut a = app.borrow_mut();
        a.search = Some(q.to_string());
        a.ui.set_list_y(0.0);
        a.replace_rows.set(true);
    }
    let t0 = std::time::Instant::now();
    view::refresh(app);
    if std::env::var_os("GLASSLET_TODO_PERF").is_some() {
        eprintln!("glasslet-todo: search {q:?} {:?}", t0.elapsed());
    }
}

fn search_end(app: &Shared) {
    tree_ui::flush_inline(app);
    {
        let mut a = app.borrow_mut();
        a.search = None;
        a.ui.set_searching(false);
        a.ui.set_search_text(SharedString::new());
        a.replace_rows.set(true);
    }
    view::refresh(app);
    view::board_show_current(app);
    app.borrow().ui.invoke_focus_keys();
}

// ---------------------------------------------------------------- keys

fn key(app: &Shared, k: &str) -> bool {
    if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
        eprintln!("glasslet-todo: key {k:?}");
    }
    // V: arrows move the task, Enter or Esc end.
    if app.borrow().moving.is_some() {
        match k {
            "up" | "alt-up" => {
                shift_order(app, -1);
            }
            "down" | "alt-down" => {
                shift_order(app, 1);
            }
            "home" | "move-top" => {
                shift_order(app, -100_000);
            }
            "end" | "move-bottom" => {
                shift_order(app, 100_000);
            }
            "enter" | "v" => end_move(app),
            // Esc: back where it was (§10.7).
            "move-end" | "escape" => cancel_move(app),
            // Help and settings still open (the move ends where it is).
            "help" | "settings" => {
                end_move(app);
                return key(app, k);
            }
            _ => {}
        }
        return true;
    }
    match k {
        "look" => crate::platform::look::set_mode(crate::platform::look::next(
            crate::platform::look::current().0,
        )),
        "undo" | "u" => undo(app),
        "redo" => redo(app),
        "settings" => pages::show(app, "settings"),
        "help" => pages::show(app, "help"),
        "page-closed" => {}
        "sign-in-cancel" => return sync::cancel_sign_in(app),
        "search" => search_start(app),
        "sync" => sync::start(app, true, false, false),
        "search-end" => search_end(app),
        "inline-end" => tree_ui::flush_inline(app),
        "search-go" => {
            step_cursor(app, 1, false);
        }
        "move-end" => end_move(app),
        "n" => new_task(app),
        "1" => go(app, Where::View(View::Today)),
        "2" => go(app, Where::View(View::Upcoming)),
        "3" => go(app, Where::View(View::Overdue)),
        "4" => go(app, Where::View(View::Done)),
        "5" => go(app, Where::View(View::All)),
        "6" => go(app, Where::View(View::Starred)),
        "up" => return step_cursor(app, -1, false),
        "down" => return step_cursor(app, 1, false),
        "shift-up" => return step_cursor(app, -1, true),
        "shift-down" => return step_cursor(app, 1, true),
        "home" => return step_cursor(app, -100_000, false),
        "end" => return step_cursor(app, 100_000, false),
        "pgup" => return step_cursor(app, -8, false),
        "pgdn" => return step_cursor(app, 8, false),
        "all" => {
            {
                let mut a = app.borrow_mut();
                a.sel = shown_ids(&a).into_iter().collect();
            }
            view::mark(app);
            view::render(app);
        }
        "unselect" => {
            let had = !app.borrow().sel.is_empty();
            {
                let mut a = app.borrow_mut();
                a.sel.clear();
                a.anchor = None;
            }
            view::mark(app);
            view::render(app);
            return had;
        }
        "h" => {
            let l = match &app.borrow().at {
                Where::List(l) => l.clone(),
                Where::View(_) => return false,
            };
            toggle_done_group(app, &l);
        }
        "alt-up" => return shift_order(app, -1),
        "alt-down" => return shift_order(app, 1),
        "move-top" => return shift_order(app, -100_000),
        "move-bottom" => return shift_order(app, 100_000),
        "v" => return start_move(app),
        "g" => list_menu(app, "goto", vec![], None),
        _ => {
            // The rest act on the picked tasks.
            let ids = targets(&app.borrow());
            if ids.is_empty() {
                return false;
            }
            match k {
                // Google Tasks: Enter edits the title in its row (T1);
                // E opens the details (as Day's E opens the sheet).
                "enter" | "rename" => tree_ui::start_edit(app, &ids[0]),
                "e" => open_detail(app, &ids[0]),
                "indent" => tree_ui::indent(app, ids, true),
                "outdent" => tree_ui::indent(app, ids, false),
                "a" | "add-sub" => tree_ui::add_sub(app, &ids[0]),
                "star-on" | "star-off" => set_star(app, ids, k == "star-on"),
                "space" => check_targets(app),
                "delete" => delete(app, ids),
                "s" => star(app, ids),
                "d" => dp_open(app, "due", ids),
                "b" => remind_menu(app, ids, None),
                "m" => list_menu(app, "move", ids, None),
                "o" => row_menu(app, None),
                _ => return false,
            }
        }
    }
    true
}

fn toggle_done_group(app: &Shared, l: &str) {
    {
        let mut a = app.borrow_mut();
        if let Some(i) = a.done_open.iter().position(|x| x == l) {
            a.done_open.remove(i);
        } else {
            a.done_open.push(l.to_string());
        }
        a.save_view();
    }
    view::refresh(app);
}

fn row_act(app: &Shared, act: &str, id: &str) {
    match act {
        "open" => {
            if app.borrow().store.get(id).is_some() {
                open_detail(app, id);
            }
        }
        "check" => {
            if app.borrow().store.get(id).is_some() {
                check(app, id);
            } else {
                restore_record(app, id);
            }
        }
        "toggle-done" => {
            if let Some(l) = id.strip_prefix("done:") {
                toggle_done_group(app, l);
            }
        }
        // A repeat record's row (`id@회차`) is no task: its end buttons do nothing.
        "due" | "star" if !is_task_row(&app.borrow(), id) => {}
        "due" => dp_open(app, "due", vec![id.to_string()]),
        "rename" if is_task_row(&app.borrow(), id) => tree_ui::start_edit(app, id),
        "star" => star(app, vec![id.to_string()]),
        "aside" => {
            let r = app.borrow_mut().store.put_aside(std::path::Path::new(id));
            match r {
                Ok(()) => app
                    .borrow_mut()
                    .toast(t("The copy is kept in trash/conflicts"), 0, ""),
                Err(e) => {
                    let m = werr(&e);
                    app.borrow_mut().toast(&m, 1, "");
                }
            }
            view::refresh(app);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- inbox, beat

/// Another app's request comes first: pages, search, move mode and
/// pop-ups are put away.
fn to_front(app: &Shared) {
    if app.borrow().ui.get_page() != "" {
        app.borrow().ui.set_page(SharedString::new());
    }
    if app.borrow().moving.is_some() {
        end_move(app);
    }
    if app.borrow().search.is_some() {
        search_end(app);
    }
    let _ = app.borrow().ui.invoke_close_popups();
}

fn open_task(app: &Shared, occ: &str) {
    // The last `@` only, and only before a date (CONTRACT §2).
    let (id, due) = match glasslet_shell::id::split(occ) {
        (i, Some(d)) => (i.to_string(), Due::parse(d)),
        (i, None) => (i.to_string(), None),
    };
    let found = {
        let mut a = app.borrow_mut();
        a.store
            .resolve_loading(&id)
            .ok()
            .and_then(|i| a.store.list_of(&i).map(|l| (i.clone(), l.id.clone())))
    };
    let Some((id, list)) = found else {
        app.borrow_mut().toast(t("That task was not found"), 1, "");
        return;
    };
    go(app, Where::List(list));
    let fold = {
        let a = app.borrow();
        let l = a
            .store
            .list_of(&id)
            .map(|l| l.id.clone())
            .unwrap_or_default();
        (a.store.get(&id).is_some_and(|t0| t0.done) && !a.done_open.contains(&l)).then_some(l)
    };
    if let Some(l) = fold {
        toggle_done_group(app, &l);
    }
    set_cursor(app, &id, false);
    open_detail(app, &id);
    if due.is_some() && app.borrow().store.get(&id).is_some_and(|t0| t0.due != due) {
        app.borrow_mut()
            .toast(t("That occurrence is already finished"), 0, "");
    }
}

/// Screen work from a second start or other apps (§9.5).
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
                to_front(app);
                open_task(app, &s("id"));
            }
            // Shared in (Android's share and text-selection menus, `--add`):
            // a task at once, as Memo makes a memo (MEMO-SHARE-PLAN).
            "new" if v.get("text").is_some() => {
                show(app);
                to_front(app);
                let title = Some(s("title")).filter(|t| !t.trim().is_empty());
                take_in(app, title.as_deref(), &s("text"));
            }
            "refused" => {
                show(app);
                let why = glasslet_memo_core::share::Incoming::from_json(&v)
                    .and_then(|i| match i {
                        glasslet_memo_core::share::Incoming::Refused(r) => Some(r),
                        glasslet_memo_core::share::Incoming::New { .. } => None,
                    })
                    .unwrap_or(glasslet_memo_core::share::Refused::NotText);
                app.borrow_mut().toast(refused(why), 1, "");
            }
            "new" => {
                show(app);
                to_front(app);
                let mut text = s("title");
                let due = s("due");
                if !due.is_empty() {
                    text = format!("{text} {due}");
                }
                let list = s("list");
                if !list.is_empty() {
                    // The list by id or name is shown (a name may hold spaces,
                    // which `@name` cannot); an unknown one becomes `@name`.
                    let known = app
                        .borrow()
                        .store
                        .lists
                        .iter()
                        .find(|e| e.list.id == list || e.list.name == list)
                        .map(|e| e.list.id.clone());
                    match known {
                        Some(l) => go(app, Where::List(l)),
                        None => {
                            text = format!(
                                "{text} @{}",
                                list.split_whitespace().collect::<Vec<_>>().join("_")
                            );
                        }
                    }
                }
                app.borrow().ui.set_quick_text(text.trim().into());
                quick_edited(app, text.trim());
                app.borrow().ui.invoke_focus_quick();
            }
            other => log::warn!("unknown command {other}"),
        }
    }
}

/// Why a share was not taken, in Todo's words.
fn refused(r: glasslet_memo_core::share::Refused) -> &'static str {
    use glasslet_memo_core::share::Refused;
    match r {
        Refused::Empty => t("There was nothing to put in a task."),
        Refused::TooBig => t("Only text up to 1 MB can be taken."),
        Refused::NotText | Refused::TooMany => t("Only text can be taken."),
    }
}

/// A share as a new task: in the list on screen, else the default list;
/// its details open so a date can follow.
fn take_in(app: &Shared, title: Option<&str>, text: &str) {
    let (title, note) = match glasslet_todo_core::share::task_of(title, text) {
        Ok(x) => x,
        Err(r) => {
            app.borrow_mut().toast(refused(r), 1, "");
            return;
        }
    };
    let (list, bottom) = {
        let a = app.borrow();
        let list = match &a.at {
            Where::List(l) => Some(l.clone()),
            Where::View(_) => Some(a.settings.default_list.clone())
                .filter(|l| !l.is_empty() && a.store.list(l).is_some()),
        };
        (list, a.settings.new_bottom)
    };
    let new = NewTask {
        title,
        note,
        ..NewTask::default()
    };
    if let Some(id) = add_task(app, list, new, bottom, Vec::new(), false) {
        // A filter such as Upcoming would not show a task with no date, and
        // it seemed gone once its details closed: drop the filter and show
        // its list. (`at` is a list whenever one exists; the filter is apart.)
        let to = {
            let a = app.borrow();
            (a.filter != View::All)
                .then(|| a.store.list_of(&id).map(|l| l.id.clone()))
                .flatten()
        };
        if let Some(l) = to {
            go(app, Where::View(View::All));
            go(app, Where::List(l));
        }
        open_detail(app, &id);
    }
}

/// `--add [-|TEXT] [--title T]`: the inbox command for a task made at once
/// (standard input for `-`, read and checked here, 1 MiB).
fn add_command(args: &[String]) -> Option<String> {
    use glasslet_memo_core::share::{Incoming, MAX_BYTES, Refused, text_of};
    let i = args.iter().position(|a| a == "--add")?;
    let title = args
        .iter()
        .position(|a| a == "--title")
        .and_then(|j| args.get(j + 1))
        .cloned();
    let text = match args.get(i + 1).map(String::as_str) {
        Some("-") => {
            use std::io::Read;
            let mut b = Vec::new();
            match std::io::stdin()
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut b)
            {
                Ok(_) => text_of(&b),
                // Half a text is not taken.
                Err(e) => {
                    eprintln!("glasslet-todo: standard input: {e}");
                    Err(Refused::NotText)
                }
            }
        }
        Some(t) if !t.starts_with("--") => Ok(t.to_string()),
        _ => Ok(String::new()),
    };
    let cmd = match text {
        Ok(text)
            if text.trim().is_empty() && title.as_deref().is_none_or(|t| t.trim().is_empty()) =>
        {
            Incoming::Refused(Refused::Empty)
        }
        Ok(text) => Incoming::New { title, text },
        Err(r) => Incoming::Refused(r),
    };
    Some(cmd.to_json())
}

fn args_command(args: &[String]) -> String {
    if let Some(c) = add_command(args) {
        return c;
    }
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

/// Files changed outside: what was typed is written first, then all is read again.
fn reload_if_changed(app: &Shared) {
    let changed = app.borrow().store.changed_outside();
    if !changed {
        return;
    }
    flush_detail(app);
    // The row edit or new row is written before the reload (agy 2차 #9).
    tree_ui::flush_inline(app);
    app.borrow_mut().store.reload();
    tell_conflicts(app);
    view::refresh(app);
    view::fill_detail(app);
    if app.borrow().ui.get_page() == "trash" {
        pages::trash_rows(app);
    }
}

/// A toast for sync conflict copies not told yet (at start and when one
/// arrives while running, CONTRACT §10.1).
fn tell_conflicts(app: &Shared) {
    let names: Vec<String> = {
        let mut a = app.borrow_mut();
        let new: Vec<(Option<String>, PathBuf)> = a
            .store
            .conflicts
            .iter()
            .filter(|c| !a.told_conflicts.contains(&c.file))
            .map(|c| (c.list.clone(), c.file.clone()))
            .collect();
        let mut n = Vec::new();
        for (l, f) in new {
            n.push(view::conflict_name(&a, l.as_deref(), &f));
            a.told_conflicts.insert(f);
        }
        n.dedup();
        n
    };
    if !names.is_empty() {
        app.borrow_mut().toast(
            &tf("Sync conflict in {} (marked !)", &[&names.join(", ")]),
            2,
            "",
        );
    }
}

/// Once a second: the inbox, a retry, files changed outside, midnight.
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
            let l = crate::i18n::set_lang(&a.settings.lang);
            let _ = slint::select_bundled_translation(l);
            ui_words(a.ui.global::<UiTxt>());
        }
        if old.motion != a.settings.motion {
            a.ui.set_motion(a.settings.motion);
            glasslet_shell::shown::set_animations(a.settings.motion);
        }
    }
    words(app);
    if app.borrow().ui.get_page() == "settings" {
        pages::settings_rows(app);
    }
    view::refresh(app);
}

fn beat(app: &Shared) {
    inbox(app);
    phone_reminders(app);
    absorb_settings(app);
    let due_retry = {
        let a = app.borrow();
        !a.pending.is_empty() && now_ms() >= a.retry_at
    };
    if due_retry {
        retry(app);
    }
    reload_if_changed(app);
    let d = view::today(&app.borrow());
    if d == app.borrow().last_day {
        // A timed due passed while open: it is overdue now (§16).
        let now = now_ms();
        let passed = {
            let a = app.borrow();
            let prev = a.last_beat;
            a.store
                .lists
                .iter()
                .flat_map(|e| e.list.items.iter())
                .any(|t0| {
                    !t0.done
                        && t0.due.is_some_and(|d| {
                            d.time.is_some()
                                && !d.overdue(prev, &a.store.zone)
                                && d.overdue(now, &a.store.zone)
                        })
                })
        };
        if passed {
            view::refresh(app);
            view::fill_detail(app);
        }
    } else {
        app.borrow_mut().last_day = d;
        view::refresh(app);
        view::fill_detail(app);
        // Quick add's "Today" chip is a new day too.
        let qt = app.borrow().ui.get_quick_text();
        quick_edited(app, &qt);
    }
    app.borrow_mut().last_beat = now_ms();
    sync::tick(app);
}

/// Phone: taps and Done presses on reminder notices (written down by
/// Android even while the app was closed), then the next reminders handed
/// to Android again if they changed (platform.rs). Nothing on a desktop.
fn phone_reminders(app: &Shared) {
    if !platform::MOBILE {
        return;
    }
    for (kind, occ) in platform::reminder_events() {
        match kind.as_str() {
            "open" => {
                to_front(app);
                open_task(app, &occ);
            }
            "done" => {
                // Only the occurrence the notice was for, while still open.
                let (id, d) = glasslet_shell::id::split(&occ);
                let (id, due) = (id.to_string(), d.and_then(Due::parse));
                let open = app
                    .borrow()
                    .store
                    .get(&id)
                    .is_some_and(|t0| !t0.done && (due.is_none() || t0.due == due));
                if open {
                    check(app, &id);
                }
            }
            _ => {}
        }
    }
    let a = app.borrow();
    platform::post_reminders(&a.store, now_ms());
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
pub fn tips_act(app: &Shared, id: &str) {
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

/// The short tips on the first start (or when asked for at start).
pub fn tips_start(app: &Shared) {
    let mut a = app.borrow_mut();
    let mut show = a.settings.show_tips;
    if a.tips.start(&mut show) {
        a.settings.show_tips = show;
        a.save_settings();
    }
    drop(a);
    show_tips(app);
}

fn show_tips(app: &Shared) {
    let a = app.borrow();
    let (title, body, page) = a.tips.view(&tips_list());
    let ui = &a.ui;
    ui.set_tip_title(title.into());
    ui.set_tip_body(
        slint::StyledText::from_markdown(&body)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&body)),
    );
    ui.set_tip_page(page.into());
    ui.set_tips_on_start(a.settings.show_tips == Some(true));
    ui.set_tips_open(a.tips.open);
    if a.tips.open {
        ui.invoke_focus_keys();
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

fn remember_window(app: &Shared) {
    let mut a = app.borrow_mut();
    if a.ui.window().is_visible() {
        // Never the screen's size (GCAL-PARITY §E.3); full screen is kept apart.
        let (size, pos) = a.fullscreen.normal_geometry(a.ui.window());
        a.win.size = Some(size);
        a.win.pos = pos;
        let big = a.ui.get_fullscreen().then(|| a.fullscreen.kind());
        a.win.fullscreen = big == Some(Big::Full);
        a.win.maximized = big == Some(Big::Max);
    }
    a.win.save(&a.roots.state);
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
    tree_ui::flush_inline(app);
    if !flush_detail(app) {
        return;
    }
    let waiting = !app.borrow().pending.is_empty();
    if waiting {
        let mut a = app.borrow_mut();
        a.confirm = "quit".into();
        a.ui.set_confirm_title(t("Quit without saving?").into());
        a.ui.set_confirm_text(
            tf(
                "{} changes could not be written yet. They are lost if you quit now.",
                &[&a.pending.len().to_string()],
            )
            .into(),
        );
        a.ui.set_confirm_danger(true);
        a.ui.set_confirm_yes(false);
        a.ui.set_confirm_id("quit".into());
        return;
    }
    quit_now(app);
}

fn quit_now(app: &Shared) {
    remember_window(app);
    sync::finish_before_quit(app);
    let _ = slint::quit_event_loop();
}

fn apply_on_top(w: &slint::Window, on: bool) {
    crate::platform::native::set_on_top(w, on);
}

fn confirm_chose(app: &Shared, yes: bool) {
    let c = std::mem::take(&mut app.borrow_mut().confirm);
    app.borrow().ui.set_confirm_id(SharedString::new());
    if c.starts_with("detail:") {
        // Read the new text first: then the write of what was typed goes over it.
        app.borrow_mut().store.reload();
        if yes {
            flush_detail(app);
        } else {
            app.borrow_mut().detail_dirty.clear();
        }
        view::refresh(app);
        view::fill_detail(app);
        refocus(app);
        return;
    }
    if !yes {
        refocus(app);
        return;
    }
    if c == "quit" {
        quit_now(app);
        return;
    }
    if let Some(l) = c.strip_prefix("clear:") {
        // Undo puts each back (they are in the trash).
        let ids: Vec<String> = {
            let mut a = app.borrow_mut();
            a.store.load_done();
            // Subtasks first: the redo's deletes never meet one a parent
            // took along; the undo puts parents back first (agy 2차 #7).
            a.store
                .list_index(l)
                .map(|li| Store::finished_in(&a.store, li))
                .unwrap_or_default()
        };
        let r = app.borrow_mut().store.clear_finished(l, now_ms());
        match r {
            Ok(0) => app.borrow_mut().toast(t("No finished tasks"), 0, ""),
            Ok(n) => {
                let mut a = app.borrow_mut();
                a.push_step(Step {
                    undo: ids.iter().rev().map(|i| Op::Restore(i.clone())).collect(),
                    redo: ids.iter().map(|i| Op::Delete(i.clone())).collect(),
                });
                a.toast(
                    &tf("{} finished tasks went to the trash", &[&n.to_string()]),
                    2,
                    "undo",
                );
            }
            Err(e) => {
                let m = werr(&e);
                app.borrow_mut().toast(&m, 1, "");
            }
        }
        view::refresh(app);
    } else if !sync::confirmed(app, &c) {
        pages::confirmed(app, &c);
    }
    refocus(app);
}

// ---------------------------------------------------------------- wiring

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
    {
        let up = up.clone();
        ui.on_key(move |k| match up() {
            Some(app) => key(&app, &k),
            None => false,
        });
    }
    on!(on_header, |app, h| {
        match h.as_str() {
            "add" => new_task(&app),
            "quick-due" => quick_due_open(&app),
            "new-list" => start_list_edit(&app, "+new"),
            "retry" => retry(&app),
            "pin" => {
                let mut a = app.borrow_mut();
                a.win.on_top = !a.win.on_top;
                a.ui.set_on_top(a.win.on_top);
                apply_on_top(a.ui.window(), a.win.on_top);
                a.win.save(&a.roots.state);
            }
            "minimize" => {
                app.borrow().ui.window().set_minimized(true);
            }
            "maximize" => set_fullscreen(&app, None, Big::Max),
            "fullscreen" => set_fullscreen(&app, None, Big::Full),
            "close" => quit(&app),
            "sync" => sync::start(&app, true, false, false),
            _ => {}
        }
    });
    // A fold, a turn or a split window crossed 600 dp: the rows again.
    on!(on_layout_changed, |app, _phone| { view::render(&app) });
    on!(on_tips_act, |app, id| { tips_act(&app, &id) });
    on!(on_menu_pick, |app, id| {
        match id.as_str() {
            "tips" => tips_act(&app, "tips"),
            "add" => new_task(&app),
            "new-list" => start_list_edit(&app, "+new"),
            "fullscreen" => set_fullscreen(&app, None, Big::Full),
            "search" => search_start(&app),
            "list-menu" => {
                let l = match &app.borrow().at {
                    Where::List(l) => Some(l.clone()),
                    Where::View(_) => None,
                };
                match l {
                    Some(l) => side_menu(&app, &format!("l:{l}"), Some((260.0, 90.0))),
                    None => app.borrow_mut().toast(t("Open a list first (G)"), 0, ""),
                }
            }
            "trash" | "settings" | "help" | "about" => pages::show(&app, &id),
            "quit" => quit(&app),
            _ => {}
        }
    });
    on!(on_side_pick, |app, id| { side_pick(&app, &id) });
    on!(on_side_menu, |app, id, x, y| {
        side_menu(&app, &id, Some((x, y)));
    });
    on!(on_side_edit_done, |app, ok| { side_edit_done(&app, ok) });
    on!(on_quick_edited, |app, text| { quick_edited(&app, &text) });
    on!(on_quick_done, |app, ok| { quick_done(&app, ok) });
    on!(on_quick_chip, |app, i, alt| { quick_chip(&app, i, alt) });
    on!(on_quick_key, |app, k| { quick_key(&app, &k) });
    on!(on_search_edited, |app, q| { search_edited(&app, &q) });
    on!(on_list_scrolled, |app, _y| { view::render(&app) });
    on!(on_row_pick, |app, id, c, s| {
        board_row(&app, &id);
        // Another row picked: the row being edited keeps what was typed.
        tree_ui::flush_inline(&app);
        pick(&app, &id, c, s);
    });
    on!(on_row_edit_live, |app, id, text| {
        app.borrow_mut().edit_live = Some((id.to_string(), text.to_string()));
    });
    on!(on_row_act, |app, a0, id| {
        board_row(&app, &id);
        // A row's button ends the edit open now with what was typed
        // (agy 2차 #9); a rename starts its own (it flushes another row).
        if a0 != "rename" {
            tree_ui::flush_inline(&app);
        }
        row_act(&app, &a0, &id);
    });
    on!(on_row_edit, |app, id, text, how| {
        tree_ui::edit_done(&app, &id, &text, &how);
    });
    on!(on_board_changed, |app| {
        // The window crossed the board's width (§25.6): the same list and
        // filter, alone or as the focused column. Widening shows the list
        // even if its box was off.
        {
            let mut a = app.borrow_mut();
            if a.ui.get_board_fits()
                && let Where::List(l) = a.at.clone()
                && a.hidden.contains(&l)
            {
                a.hidden.retain(|h| *h != l);
                a.save_view();
            }
        }
        tree_ui::cancel_drag(&app);
        tree_ui::flush_inline(&app);
        view::refresh(&app);
        view::board_show_current(&app);
        view::keep_in_view(&app);
    });
    on!(on_col_act, |app, a0, id| {
        board_focus(&app, &id);
        if a0 == "add" {
            new_task(&app);
        }
    });
    on!(on_col_scrolled, |app, id, y| {
        app.borrow_mut().board.scroll.insert(id.to_string(), y);
    });
    {
        let up = up.clone();
        ui.on_row_drag(move |id, dx, dy, phase| match up() {
            Some(app) => tree_ui::drag(&app, &id, dx, dy, phase),
            None => false,
        });
    }
    on!(on_row_menu, |app, id, x, y| {
        board_row(&app, &id);
        if !is_task_row(&app.borrow(), &id) {
            return;
        }
        tree_ui::flush_inline(&app);
        // A right click on a picked row acts on the whole selection (UI-CHECKLIST §2).
        let picked = app.borrow().sel.contains(id.as_str());
        if !picked {
            set_cursor(&app, &id, false);
        }
        row_menu(&app, Some((x, y)));
    });
    on!(on_detail_edit, |app, f, _v| { detail_edit(&app, &f) });
    on!(on_detail_act, |app, a0| { detail_act(&app, &a0) });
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
        dp_pick(&app, Some(grid[to_int::<usize>(i.clamp(0, 41))]));
    });
    on!(on_dp_act, |app, a0| {
        match a0.as_str() {
            "today" => {
                let d = view::today(&app.borrow());
                dp_pick(&app, Some(d));
            }
            "next-week" => {
                let d = view::today(&app.borrow()).add_days(7);
                dp_pick(&app, Some(d));
            }
            "clear" => dp_pick(&app, None),
            "close" => {
                app.borrow().ui.set_dp_open(false);
                refocus(&app);
            }
            _ => {}
        }
    });
    on!(on_tk_key, |app, k| { tk_key(&app, &k) });
    on!(on_popup_chose, |app, c| {
        IN_CHOSE.with(|x| x.set(true));
        popup_chose(&app, &c);
        IN_CHOSE.with(|x| x.set(false));
    });
    on!(on_setting, |app, id| { pages::setting(&app, &id) });
    on!(on_trash_act, |app, a0, id| {
        pages::trash_act(&app, &a0, &id);
    });
    on!(on_toast_action, |app, id, a0| {
        if a0 == "undo" {
            undo(&app);
        }
        drop_toast(&app, id);
    });
    on!(on_confirm_chose, |app, y| { confirm_chose(&app, y) });
    on!(on_key_up, |app| {
        if ASK_ON_UP.with(|x| x.replace(false)) {
            let a = app.borrow();
            if a.confirm.starts_with("detail:") {
                a.ui.set_confirm_id(a.confirm.clone().into());
            }
        }
    });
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
    on!(on_closed_popups, |app| {
        let _ = app;
    });
    on!(on_colour_chosen, |app, i| {
        let mut a = app.borrow_mut();
        let name = glasslet_shell::tint::TINTS
            .get(to_int::<usize>(i.max(0)))
            .copied()
            .unwrap_or("forest");
        a.win.tint = name.into();
        let all: Vec<Tint> = a.ui.global::<Tints>().get_all().iter().collect();
        a.ui.set_tint(view::tint_named(&all, name));
        a.ui.set_tint_pick(i);
        a.win.save(&a.roots.state);
    });
    on!(on_alpha_chosen, |app, v| {
        let mut a = app.borrow_mut();
        a.win.alpha = v.clamp(0.5, 1.0);
        a.win.save(&a.roots.state);
    });
    // Sticky keys reach Slint (UX §3); pop-ups close when focus goes (§1);
    // a regained focus reads changed files at once (§13.2).
    {
        use crate::platform::native::Event;
        let up = up.clone();
        crate::platform::native::on_event(ui.window(), move |_, ev| {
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
            if let Event::Focused(f) = *ev
                && let Some(app) = up()
            {
                app.borrow().ui.global::<TodoWin>().set_active(f);
                if f {
                    let w = Rc::downgrade(&app);
                    slint::Timer::single_shot(Duration::from_millis(1), move || {
                        if let Some(app) = w.upgrade() {
                            reload_if_changed(&app);
                            sync::on_focus(&app);
                        }
                    });
                } else {
                    let _ = app.borrow().ui.invoke_close_popups();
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
    glasslet_shell::logfile::init("todo");
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "glasslet-todo [--open -- ID] [--new [TITLE]] [--add [-|TEXT] [--title T]] [--fullscreen [on|off]] [--maximize [on|off]]\n\n--new fills the quick-add line; --add makes a task at once (\"-\": standard input).\nMore: glasslet-cli todo --help"
        );
        return Ok(());
    }
    glasslet_shell::choose_display_server();
    start(args)
}

/// The phone build's entry (mobile/todo builds this file as its library).
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android: slint::android::AndroidApp) {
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
    if let Err(e) = start(Vec::new()) {
        log::error!("todo: {e}");
    }
    glasslet_mobile_shell::finish();
}

fn start(args: Vec<String>) -> Result<(), slint::PlatformError> {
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
        let _ = glasslet_shell::instance::send(&roots.state, &args_command(&args));
        return Ok(());
    };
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
    // §25.1: the list in `at`, the filter in `filter` (older files kept
    // a filter in `at`: go() finds the list).
    let old_view = vs.at.strip_prefix("v:").and_then(View::parse);
    let filter = View::parse(&vs.filter).or(old_view).unwrap_or(View::All);
    let at = match vs.at.split_once(':') {
        Some(("l", l)) if store.list(l).is_some() => Where::List(l.to_string()),
        _ => Where::View(filter),
    };
    let rows = Rc::new(VecModel::<TaskRow>::default());
    ui.set_rows(rows.clone().into());
    let clock_state = glasslet_shell::paths::state_root()
        .unwrap_or_default()
        .join("clock");
    let pos = win.pos;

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
            config,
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
            holidays: std::fs::read_to_string(
                glasslet_shell::paths::data_root()
                    .unwrap_or_default()
                    .join("clock/holidays.json"),
            )
            .ok()
            .and_then(|t| glasslet_cal_core::holidays::Holidays::with_overrides(&t).ok())
            .unwrap_or_else(glasslet_cal_core::holidays::Holidays::builtin),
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

    crate::platform::look::follow("todo", {
        let weak = Rc::downgrade(&app);
        move |_, _| {
            if let Some(app) = weak.upgrade() {
                look_into(app.borrow().ui.global::<Look>());
            }
        }
    });
    look_into(app.borrow().ui.global::<Look>());

    // The saved list and filter (an old `v:<filter>` gives the filter and
    // the first ticked list), the board at once in a wide window.
    let f = app.borrow().filter;
    go(&app, Where::View(f));
    step_cursor(&app, 1, false);
    let first = args_command(&args);
    // Created where it was (no jump from the system's place); checked
    // again against the monitors once it shows.
    if let Some(p) = pos {
        crate::platform::window::restore_position(app.borrow().ui.window(), p);
    }
    show(&app);
    tips_start(&app);
    {
        let ui = app.borrow().ui.clone_strong();
        let weak = ui.as_weak();
        let wapp = Rc::downgrade(&app);
        let on_top = app.borrow().win.on_top;
        // `--fullscreen on|off` at the start says it, not the last time.
        let told =
            first.contains("\"cmd\":\"fullscreen\"") || first.contains("\"cmd\":\"maximize\"");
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
    r
}

/// A phone: the app leaves the screen and may be killed without warning.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn leave(app: &Shared) {
    tree_ui::flush_inline(app);
    flush_detail(app);
    // What waited for the lock (agy Todo #6).
    drain_pending(app);
    remember_window(app);
    app.borrow().save_view();
    phone_reminders(app);
}

#[cfg(test)]
mod undo_tests {
    //! Undo of cascading subtask ops (agy review #8).
    use super::*;

    const NOW: i64 = 1_780_000_000_000;

    fn tmp() -> (std::path::PathBuf, Store) {
        let p =
            std::env::temp_dir().join(format!("glasslet-todo-undo-{}", glasslet_shell::id::new()));
        std::fs::create_dir_all(&p).unwrap();
        (p.clone(), Store::load(glasslet_todo_core::Roots::under(&p)))
    }
    fn add(s: &mut Store, title: &str, parent: Option<&str>) -> String {
        s.create(
            None,
            NewTask {
                title: title.into(),
                parent: parent.map(str::to_string),
                ..NewTask::default()
            },
            NOW,
        )
        .unwrap()
    }
    /// One step as `apply_r` runs it, then its undo as `run_step` does.
    fn step_and_undo(s: &mut Store, ops: Vec<Op>) {
        let batch = ops.iter().map(|op| op_id(op).to_string()).collect();
        let mut undo = Vec::new();
        for op in &ops {
            let inv = run_undoable(s, op, NOW, &batch).unwrap();
            undo.splice(0..0, inv);
        }
        for op in &undo {
            run(s, op, NOW + 1).unwrap();
        }
    }

    #[test]
    fn undo_brings_back_the_subtasks_a_delete_or_done_took() {
        let (dir, mut s) = tmp();
        let p = add(&mut s, "p", None);
        let c1 = add(&mut s, "c1", Some(&p));
        let c2 = add(&mut s, "c2", Some(&p));
        step_and_undo(&mut s, vec![Op::Delete(p.clone())]);
        for c in [&c1, &c2] {
            assert_eq!(
                s.parent_of(c).as_deref(),
                Some(p.as_str()),
                "{c} back under p"
            );
        }
        assert!(s.trash.is_empty());
        step_and_undo(&mut s, vec![Op::Done(p.clone(), None)]);
        for id in [&p, &c1, &c2] {
            assert!(!s.get(id).unwrap().done, "{id} open again");
        }
        // Reopening a subtask reopened its parent; undo finishes both again.
        s.done(&p, Expect::Any, NOW).unwrap();
        step_and_undo(&mut s, vec![Op::Undone(c1.clone(), None)]);
        assert!(s.get(&p).unwrap().done && s.get(&c1).unwrap().done);
        s.undone(&p, Expect::Any, NOW).unwrap();
        for c in [&c1, &c2] {
            s.undone(c, Expect::Any, NOW).unwrap();
        }
        // A subtask finished before stays finished.
        s.done(&c2, Expect::Any, NOW).unwrap();
        step_and_undo(&mut s, vec![Op::Done(p.clone(), None)]);
        assert!(!s.get(&c1).unwrap().done && s.get(&c2).unwrap().done);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn undo_of_a_parents_done_takes_back_a_repeating_subtasks_step() {
        // agy 2차 #8c: the cascade moved a repeating subtask to its next
        // due (not done); the undo put only finished ones back.
        let (dir, mut s) = tmp();
        let p = add(&mut s, "p", None);
        let rule = glasslet_cal_core::rule::Rule::parse("FREQ=DAILY").unwrap();
        let due = Some(Due::day(Date {
            y: 2026,
            m: 5,
            d: 28,
        }));
        let new = NewTask {
            title: "c".into(),
            parent: Some(p.clone()),
            due,
            repeat: Some(glasslet_todo_core::Repeat::new(
                &rule,
                glasslet_todo_core::RepeatFrom::Due,
                None,
            )),
            ..NewTask::default()
        };
        let c = s.create(None, new, NOW).unwrap();
        step_and_undo(&mut s, vec![Op::Done(p.clone(), None)]);
        assert!(!s.get(&p).unwrap().done);
        assert_eq!(s.get(&c).unwrap().due, due, "the repeat is back at its due");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reopening_a_parent_and_its_subtask_together_goes_parent_first() {
        // agy 2차 #8b: the subtask first reopens the parent, whose own
        // reopen then fails; check_targets puts parents first.
        let (dir, mut s) = tmp();
        let p = add(&mut s, "p", None);
        let c = add(&mut s, "c", Some(&p));
        s.done(&p, Expect::Any, NOW).unwrap();
        assert!(run(&mut s, &Op::Undone(c.clone(), None), NOW).is_ok());
        assert!(matches!(
            run(&mut s, &Op::Undone(p.clone(), None), NOW),
            Err(WriteError::Changed(_))
        ));
        s.done(&p, Expect::Any, NOW).unwrap();
        step_and_undo(
            &mut s,
            vec![Op::Undone(p.clone(), None), Op::Undone(c.clone(), None)],
        );
        assert!(s.get(&p).unwrap().done && s.get(&c).unwrap().done);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn undo_of_a_move_puts_a_subtask_back_under_its_parent_in_place() {
        let (dir, mut s) = tmp();
        let other = s.list_add("other", None, NOW).unwrap();
        let p = add(&mut s, "p", None);
        let c1 = add(&mut s, "c1", Some(&p));
        let c2 = add(&mut s, "c2", Some(&p));
        let c3 = add(&mut s, "c3", Some(&p));
        step_and_undo(&mut s, vec![Op::Move(c2.clone(), other.clone())]);
        assert_eq!(
            s.list_of(&c2).unwrap().id,
            glasslet_todo_core::store::DEFAULT_LIST
        );
        assert_eq!(s.children_of(&p), [c1.clone(), c2.clone(), c3.clone()]);
        // Two moved in one step come back in place too.
        step_and_undo(
            &mut s,
            vec![
                Op::Move(c1.clone(), other.clone()),
                Op::Move(c2.clone(), other.clone()),
            ],
        );
        assert_eq!(s.children_of(&p), [c1, c2, c3]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
