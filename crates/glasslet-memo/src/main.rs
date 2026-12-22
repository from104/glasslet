//! Glasslet Memo: glass sticky notes kept as plain md files.
//!
//! One process shows every window (MEMO-DESIGN §2): each memo is a small
//! glass window on the desktop, the list is home, the board is the cork
//! board of one folder. All logic is in glasslet-memo-core; this file wires
//! the windows to it.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use glasslet_num::{to_f32, to_index, to_int};
slint::include_modules!();

mod memo_ui;
mod platform;
mod remind;
mod sync;
mod view;

use crate::memo_ui::MemoUi;
use crate::platform::drag::{self, Mover};
use glasslet_memo_core::i18n::{self, t, tf};
use glasslet_memo_core::search::{self, Prepared};
use glasslet_memo_core::store::{Change, Trashed, TrashedBoard};
use glasslet_memo_core::{Card, MemoPrefs, Prefs, Store, WinState, md, prefs::Geometry};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

const APP_ID: &str = "io.github.from104.glasslet.memo";

/// When this Memo started (wall clock, ms): older inbox commands to quit are stale.
fn started_ms() -> i64 {
    static AT: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *AT.get_or_init(glasslet_shell::time::now_ms)
}
/// Save this long after the last key (MEMO-DESIGN §4).
const SAVE_AFTER: Duration = Duration::from_millis(500);
/// A deleted memo's window offers Undo this long before it goes.
const UNDO_FOR: Duration = Duration::from_secs(5);

struct Win {
    id: i32,
    path: String,
    ui: MemoUi,
    mover: Mover,
    dirty: bool,
    edited_at: Instant,
    /// Changed outside while typed in: no autosave until the user chooses.
    held: bool,
    /// The last save failed: tried again a little later, said in the window.
    failed: bool,
    /// Source view: where each source line lies (y, height), and the line
    /// a margin drag started on.
    rows: Vec<(f32, f32)>,
    gutter_from: usize,
    /// Deleted, showing Undo until this time.
    deleted: Option<(Instant, Trashed)>,
}

struct ToastEntry {
    toast: Toast,
    until: Instant,
}

/// Two presses this close are one double press (the list's board names).
const DOUBLE_PRESS: std::time::Duration = std::time::Duration::from_millis(500);

struct App {
    store: Store,
    prefs: Prefs,
    /// The short tips dialog in the list window (`glasslet_shell::tips`).
    tips: glasslet_shell::tips::Tips,
    prefs_file: Option<PathBuf>,
    app_dir: Option<PathBuf>,
    /// Every glass tint (glasslet-ui Tints) and the seven a memo can take.
    tints: Vec<Tint>,
    memo_tints: ModelRc<Tint>,
    wins: Vec<Win>,
    next_id: i32,
    list: ListWindow,
    list_mover: Mover,
    list_paths: Vec<String>,
    /// The open boards' windows (several at once).
    boards: Vec<BoardWin>,
    next_board: i32,
    /// A memo window being dragged near the open board: (its id, 1 in from
    /// the desktop or 2 out of the board), and whether it is over the anchor.
    /// (memo id, 1 in or 2 out, board id, over the anchor).
    board_drop: Option<(i32, i32, i32, bool)>,
    /// The glide of a memo dropped into or out of the board (kept alive).
    glide: Option<slint::Timer>,
    /// A frame's place goes onto its card when its edge rests.
    frame_save: Option<(i32, slint::Timer)>,
    prepared: HashMap<String, (u64, usize, Prepared)>,
    undo: Vec<Trashed>,
    /// How many of `undo`'s last entries each delete took (a delete of
    /// several picked memos is undone at once).
    undo_groups: Vec<usize>,
    /// Deleted boards, for their toast's Undo (newest last).
    /// With each, its memos' settings (shown or hidden, places) as they were.
    board_undo: Vec<(TrashedBoard, BoardPrefsSaved)>,
    /// A board delete being asked: its folder and the window asking (a
    /// board window's id, or -1 for the list).
    board_ask: Option<(String, i32)>,
    /// The memos picked in the list (by path), and where a Shift range starts.
    selected: std::collections::HashSet<String>,
    sel_anchor: Option<usize>,
    /// The list's last fold press (place, when): a second one on the same
    /// board within `DOUBLE_PRESS` opens the board instead. Slint's
    /// double-clicked cannot tell, the fold rebuilds the row in between.
    last_fold: Option<(String, std::time::Instant)>,
    /// The window that last took the keys: a board's id, or None for the
    /// list. The one toast shows there.
    toast_at: Option<i32>,
    /// Where the toasts were last put (as `toast_at`): a focus that lands
    /// there leaves them, so a press on a toast is not cut by a rebuild.
    toast_shown: std::cell::Cell<Option<i32>>,
    list_model: Rc<VecModel<ListItem>>,
    toasts: Vec<ToastEntry>,
    toast_seq: i32,
    /// What a pop-up menu is about (a memo's path, a board).
    popup_target: String,
    confirm_arg: String,
    /// The list needs building again (after saves, scans, renames).
    list_stale: bool,
    board_stale: bool,
    /// A board's menu window (one at a time, made once): over the board's
    /// memo windows, which a menu drawn in the board would lie under.
    menu: Option<MenuWindow>,
    /// Whose menu is open: (board id, "hidden" or "area").
    menu_for: Option<(i32, &'static str)>,
    /// The last menu closed because it lost the keys: when, and whose. A
    /// press on its own button right after only closes it (toggle).
    menu_shut: Option<(Instant, i32, &'static str)>,
    /// The open menu has had the keys (only then does losing them close it).
    menu_focused: bool,
    /// A test run (scratch folders): no autostart entry.
    scratch: bool,
    /// Locked memos open in this run were last used then (auto-lock).
    lock_used: Instant,
    /// A lock or unlock asked in a memo window that waits for the password:
    /// (window id, true = lock).
    lock_ask: Option<(i32, bool)>,
    /// The chooser's "New password" waits for one of the passwords first
    /// (the new key joins the recovery key that an open v2 key tells).
    lock_new_after: bool,
    /// What the list's password dialog is for: "change", or
    /// "lock:FOLDER", "unlock:FOLDER", "new:FOLDER" (a board).
    pw_for: String,
    /// Screen locks seen so far (MEMO-LOCK-DESIGN §9.4).
    screen_locks: u32,
    /// The lock shuts as soon as no locked memo's text waits for a save.
    lock_due: bool,
    /// The phone keeps the keys behind its own lock (§9.5), and what its
    /// prompt is for now: ("open", window id) or ("save", 0).
    bio_on: bool,
    bio_wait: Option<(&'static str, i32)>,
    bio_timer: slint::Timer,
    /// settings.json as this app last wrote or read it, and whether synced
    /// keys were taken in and the windows still show the old ones.
    prefs_mtime: Option<std::time::SystemTime>,
    prefs_ui: bool,
    /// Google Drive sync (MEMO-SYNC-DESIGN).
    sync: sync::Sync,
    /// Every app's settings and histories (SUITE-SYNC-DESIGN §6).
    settings_sync: glasslet_settings_sync::auto::Auto,
    /// A tray icon is up: closing every window leaves the app there.
    has_tray: bool,
    /// A phone: the board whose memos the list shows (a sub-list, entered
    /// and left as a phone's folders are); None for the top list.
    list_board: Option<String>,
}

type Shared = Rc<RefCell<App>>;
type Size = (u32, u32);
type Pos = (i32, i32);
type MonitorPlace = (String, (f64, f64));

fn data_root(prefs: &Prefs) -> PathBuf {
    glasslet_memo_core::data_root(prefs)
}

fn set_language(code: &str) {
    let lang = if code.is_empty() {
        i18n::system_lang()
    } else {
        code
    };
    i18n::set_lang(lang);
    glasslet_shell::shown::set_lang(lang);
    let _ = slint::select_bundled_translation(lang);
}

/// The shared glass parts' words (glasslet-ui `UiTxt`), per window.
/// The light-or-dark modes, as words (`crate::platform::look`).
const LOOK_WORDS: [&str; 3] = [
    if platform::MOBILE {
        "Follow the system"
    } else {
        "Follow the desktop"
    },
    "Light",
    "Dark",
];

/// Alt+D (`QCalc`'s key) and the setting: the next mode, for Memo only.
fn look_next(app: &Shared) {
    let m = crate::platform::look::next(crate::platform::look::current().0);
    crate::platform::look::set_mode(m);
    app.borrow_mut().toast(t(LOOK_WORDS[to_index(m)]), 0, "");
    if app.borrow().list.get_page() == "settings" {
        refresh_settings(app);
    }
}

/// Memo's light or dark into one window's `Look` (`crate::platform::look`).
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
}

impl App {
    fn save_prefs(&mut self) {
        // The sync writes this file under the same lock (for a moment only).
        let _lock = self
            .prefs_file
            .as_ref()
            .and_then(|f| f.parent())
            .and_then(|d| {
                glasslet_shell::paths::DirLock::try_acquire_for(d, Duration::from_secs(1))
                    .ok()
                    .flatten()
            });
        // Settings synced from another PC since our last write: take them in
        // first, so this write does not undo them (SUITE-SYNC-DESIGN §6).
        if self.absorb_prefs() {
            self.prefs_ui = true;
        }
        if let Some(f) = &self.prefs_file {
            let _ = glasslet_memo_core::write_atomic(f, &self.prefs.to_json());
            self.prefs_mtime = glasslet_shell::paths::mtime(f);
        }
    }

    /// Locked memos with or without their `# title` line. Open: every
    /// locked memo is written again now; shut: at its next save
    /// (MEMO-LOCK-DESIGN §9.2). From the settings, or from settings.json
    /// when `glasslet-cli memo lock --titles` changed it.
    fn set_hide_titles(&mut self, hide: bool) {
        self.prefs.lock.hide_titles = hide;
        self.store.vault.hide_titles = hide;
        if self.store.vault.is_open() {
            let (_, failed) = self.store.reseal_all();
            if failed > 0 {
                let msg = tf(
                    "{} locked memos could not be written again; they change at their next save.",
                    &[&failed.to_string()],
                );
                self.toast(&msg, 1, "");
            }
        }
        self.board_stale = true;
        self.list_stale = true;
        for w in self.wins.iter().filter(|w| w.ui.get_locked()) {
            let src = w.ui.get_source();
            w.ui.set_memo_title(win_title(true, hide, &src).into());
        }
    }

    /// The keys that sync between PCs (language, view, animations, rename,
    /// the list's tint) from settings.json when another program changed it.
    /// True when one changed.
    fn absorb_prefs(&mut self) -> bool {
        let Some(f) = self.prefs_file.clone() else {
            return false;
        };
        let m = glasslet_shell::paths::mtime(&f);
        if m == self.prefs_mtime {
            return false;
        }
        self.prefs_mtime = m;
        let Some(disk) = std::fs::read_to_string(&f).ok().map(|t| Prefs::parse(&t)) else {
            return false;
        };
        let p = &mut self.prefs;
        let changed = p.lang != disk.lang
            || p.view != disk.view
            || p.motion != disk.motion
            || p.general.rename_with_title != disk.general.rename_with_title
            || p.list_tint != disk.list_tint;
        let hide = disk.lock.hide_titles != p.lock.hide_titles;
        p.lang = disk.lang;
        p.view = disk.view;
        p.motion = disk.motion;
        p.general.rename_with_title = disk.general.rename_with_title;
        p.list_tint = disk.list_tint;
        // `glasslet-cli memo lock --titles` (not synced between PCs).
        if hide {
            self.set_hide_titles(disk.lock.hide_titles);
        }
        changed || hide
    }

    fn tint_of(&self, name: &str) -> Tint {
        view::tint_named(&self.tints, name)
    }

    fn card_tint(&mut self, path: &str) -> String {
        self.store
            .card(path)
            .map_or_else(|| glasslet_memo_core::DEFAULT_TINT.to_string(), |c| c.tint)
    }

    fn win(&self, id: i32) -> Option<usize> {
        self.wins.iter().position(|w| w.id == id)
    }

    fn win_of(&self, path: &str) -> Option<usize> {
        self.wins
            .iter()
            .position(|w| w.path == path && w.deleted.is_none())
    }

    /// What a memo's window shows: its text, opened when it is locked
    /// (`true`: locked and the lock is not open, nothing to show).
    fn shown_text(&mut self, path: &str) -> Option<(String, bool)> {
        let m = self.store.get(path)?;
        if !m.locked {
            return Some((m.text.clone(), false));
        }
        Some(match self.store.plain(path) {
            Ok(t) => {
                self.lock_used = Instant::now();
                (t, false)
            }
            Err(_) => (String::new(), true),
        })
    }

    fn prepared(&mut self, path: &str) -> Option<&Prepared> {
        let m = self.store.get(path)?;
        let (stamp, len) = (m.modified, m.text.len());
        let fresh = self
            .prepared
            .get(path)
            .is_some_and(|p| p.0 == stamp && p.1 == len);
        if !fresh {
            // A locked memo is found by its title only.
            let p = if m.locked {
                Prepared::new(&m.title())
            } else {
                Prepared::new(&m.text)
            };
            self.prepared.insert(path.to_string(), (stamp, len, p));
        }
        self.prepared.get(path).map(|p| &p.2)
    }

    fn any_visible(&self) -> bool {
        self.wins.iter().any(|w| w.ui.is_visible())
            || self.list.window().is_visible()
            || self.boards.iter().any(|b| b.ui.window().is_visible())
    }

    fn toast(&mut self, text: &str, kind: i32, action: &str) {
        self.toast_seq += 1;
        let toast = Toast {
            id: self.toast_seq,
            text: text.into(),
            kind,
            action: action.into(),
            leaving: false,
        };
        self.toasts.push(ToastEntry {
            toast,
            until: Instant::now() + UNDO_FOR,
        });
        // On the desktop one toast at a time (기현님): a new one takes the
        // place of the last. A phone keeps three.
        if platform::MOBILE {
            self.toasts.retain(|t| !t.toast.leaving);
            if self.toasts.len() > 3 {
                self.toasts.remove(0);
            }
        } else {
            self.toasts.retain(|t| t.toast.id == self.toast_seq);
        }
        self.show_toasts();
    }

    /// The one toast shows in one window, where the user is: the board or
    /// the list that last took the keys, else the list, else a shown board.
    fn show_toasts(&self) {
        let v: Vec<Toast> = self.toasts.iter().map(|t| t.toast.clone()).collect();
        let model = ModelRc::new(VecModel::from(v));
        let none = || ModelRc::new(VecModel::<Toast>::default());
        let shown = |b: &&BoardWin| b.ui.window().is_visible();
        let at = match self.toast_at {
            Some(id) => self
                .boards
                .iter()
                .filter(shown)
                .find(|b| b.id == id)
                .map(|b| b.id),
            None => None,
        }
        .or_else(|| {
            if self.list.window().is_visible() {
                None
            } else {
                self.boards.iter().find(shown).map(|b| b.id)
            }
        });
        self.toast_shown.set(at);
        self.list
            .set_toasts(if at.is_none() { model.clone() } else { none() });
        for b in &self.boards {
            b.ui.set_toasts(if at == Some(b.id) {
                model.clone()
            } else {
                none()
            });
        }
    }
}

// ---------------------------------------------------------------- memo windows

/// Show a memo's window (made if needed), where it was.
/// Show a memo in its place: on the desktop where it was, or on its board
/// (the board opens, docs/MEMO-BOARD.md). It counts as shown from now on.
fn open_memo(app: &Shared, path: &str, focus: bool) {
    {
        let mut a = app.borrow_mut();
        a.prefs.memos.entry(path.to_string()).or_default().state = WinState::Float;
        a.save_prefs();
        a.list_stale = true;
        // Its board's count of hidden memos.
        a.board_stale = true;
    }
    let folder = glasslet_memo_core::store::parent_of(path).to_string();
    // A board lays memo windows out on the desktop; a phone opens the memo
    // itself (the list groups memos by board).
    if !folder.is_empty() && !platform::MOBILE {
        open_board(app, &folder, Some(path));
        if focus {
            let ui = app
                .borrow()
                .win_of(path)
                .map(|i| app.borrow().wins[i].ui.clone_strong());
            if let Some(ui) = ui {
                ready_to_type(&ui);
            }
        }
        return;
    }
    // Out of a board just now: its frame goes, a window comes.
    let frame = app
        .borrow()
        .win_of(path)
        .filter(|&i| app.borrow().wins[i].ui.memo_window().is_none())
        .map(|i| app.borrow().wins[i].id);
    if let Some(id) = frame {
        close_win(app, id);
    }
    let existing = app.borrow().win_of(path);
    let idx = match existing {
        Some(i) => i,
        None => match make_win(app, path) {
            Some(i) => i,
            None => return,
        },
    };
    // A phone opens a locked memo by its own lock at once.
    if platform::MOBILE && focus {
        let id = app.borrow().wins[idx].id;
        bio_offer(app, id);
    }
    let a = app.borrow();
    let state = a.prefs.memos.get(path).cloned().unwrap_or_default();
    let (pos, on_top, monitor) = (state.pos, state.on_top, state.monitor);
    let Some(ui) = a.wins[idx]
        .ui
        .memo_window()
        .map(slint::ComponentHandle::clone_strong)
    else {
        return;
    };
    // A phone shares one window among all: "visible" says nothing there.
    let was = ui.window().is_visible() && !platform::MOBILE;
    drop(a);
    if !was {
        // Created where it was (no jump from the system's place), checked
        // again against the monitors once it shows.
        crate::platform::window::restore_place(
            ui.window(),
            pos,
            monitor.as_ref().map(|(n, p)| (n.as_str(), *p)),
        );
        let _ = ui.show();
        when_ready(&ui, move |ui| {
            let mon = monitor.as_ref().map(|(n, p)| (n.as_str(), *p));
            crate::platform::window::restore_place(ui.window(), pos, mon);
            apply_on_top(ui.window(), on_top);
            ui.set_app_resize(drag::app_resizes(ui.window()));
            after_show(ui);
        });
    }
    if focus {
        bring_to_front(ui.window());
        ready_to_type(&MemoUi::Window(ui));
    }
    refresh_reminds(app, idx);
}

/// Open a memo asked for from outside (a reminder's Open): only a path in
/// the data folder that exists; else the list.
fn open_from_outside(app: &Shared, id: &str) {
    let known = glasslet_memo_core::store::is_safe(id) && app.borrow().store.get(id).is_some();
    if known {
        open_memo(app, id, true);
    } else {
        show_list(app, false);
    }
}

/// A memo window's reminder: the bell's time and the "Remind me" choices.
fn refresh_reminds(app: &Shared, i: usize) {
    let a = app.borrow();
    let Some(w) = a.wins.get(i) else { return };
    let next = remind::next_of(&w.path);
    let text = next
        .map(|t| {
            if remind::later_day(t) {
                format!("{} {}", t_day(t), remind::hm(t))
            } else {
                remind::hm(t)
            }
        })
        .unwrap_or_default();
    let now = glasslet_shell::time::now_ms();
    let mut items: Vec<MenuEntry> = remind::choices(now)
        .into_iter()
        .map(|(id, at)| {
            let label = match id.as_str() {
                "in10" => t("In 10 minutes").to_string(),
                "in30" => t("In 30 minutes").to_string(),
                "in60" => t("In an hour").to_string(),
                "evening" => tf("This evening, {}", &[&remind::hm(at)]),
                _ => tf("Tomorrow, {}", &[&remind::hm(at)]),
            };
            MenuEntry {
                id: format!("remind:{id}").into(),
                label: label.into(),
                ..Default::default()
            }
        })
        .collect();
    items.push(MenuEntry {
        id: "remind:other".into(),
        label: t("Other time or repeat…").into(),
        ..Default::default()
    });
    if next.is_some() {
        items.push(MenuEntry {
            id: "remind:off".into(),
            label: t("No reminder").into(),
            danger: true,
            ..Default::default()
        });
    }
    if w.ui.get_remind_text() != text.as_str() {
        w.ui.set_remind_text(text.into());
    }
    w.ui.set_reminds(ModelRc::new(VecModel::from(items)));
}

/// `12/3` of a day that is not today.
fn t_day(t: i64) -> String {
    let d =
        glasslet_shell::time::date_of(t + glasslet_shell::time::local_offset_secs(t / 1000) * 1000);
    let (m, dd) = (
        d.get(5..7).unwrap_or("").trim_start_matches('0'),
        d.get(8..10).unwrap_or("").trim_start_matches('0'),
    );
    format!("{m}/{dd}")
}

/// "Remind me": a quick choice, Clock's sheet for any time or repeat, or off.
fn remind_chose(app: &Shared, i: usize, what: &str) {
    let (path, title) = {
        let a = app.borrow();
        let Some(w) = a.wins.get(i) else { return };
        (w.path.clone(), memo_label(&a, &w.path))
    };
    match what {
        "off" => {
            remind::remove(&path);
        }
        "other" => {
            // Clock's own alarm sheet, with this memo attached.
            let exe = glasslet_shell::reminders::app_exe("clock");
            if std::process::Command::new(exe)
                .args(["--remind-memo", &path])
                .spawn()
                .is_err()
            {
                app.borrow_mut()
                    .toast(t("Glasslet Clock is not installed."), 1, "");
            }
        }
        id => {
            let now = glasslet_shell::time::now_ms();
            let Some((_, at)) = remind::choices(now).into_iter().find(|(c, _)| c == id) else {
                return;
            };
            remind::set(&path, &title, at);
            let running = glasslet_shell::paths::state_root()
                .is_some_and(|d| glasslet_shell::instance::running(&d.join("clock")));
            let msg = if running {
                tf("Reminder at {}", &[&remind::hm(at)])
            } else {
                tf(
                    "Reminder at {}. Glasslet Clock rings it; start Clock.",
                    &[&remind::hm(at)],
                )
            };
            app.borrow_mut().toast(&msg, 0, "");
        }
    }
    refresh_reminds(app, i);
}

/// Live view: it opens rendered; an empty memo starts on its first line.
/// Other views: the source editor, ready to type.
fn ready_to_type(ui: &MemoUi) {
    if ui.get_view_mode() == "live" && !ui.get_read_only() {
        if ui.get_source().trim().is_empty() {
            line_start(ui, 0, 0);
        } else {
            ui.invoke_focus_keys();
        }
    } else {
        ui.invoke_focus_editor();
    }
}

/// Run `f` once the platform window exists (Slint makes it lazily, after
/// `show()`, from the event loop), trying every frame for a second.
fn when_ready<C: ComponentHandle + 'static>(ui: &C, f: impl FnOnce(&C) + 'static) {
    if crate::platform::native::exists(ui.window()) {
        f(ui);
        return;
    }
    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    let weak = ui.as_weak();
    let mut f = Some(f);
    let mut tries = 0;
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            tries += 1;
            let Some(ui) = weak.upgrade() else {
                keep.stop();
                return;
            };
            if crate::platform::native::exists(ui.window()) || tries > 60 {
                if let Some(f) = f.take() {
                    f(&ui);
                }
                keep.stop();
            }
        },
    );
}

/// The glass window's requests once it exists: KDE's blur behind it, and
/// keeping its pixels while it is resized on X11 (no blink).
fn after_show<C: ComponentHandle + 'static>(ui: &C) {
    let w = ui.window();
    crate::platform::window::kde_blur_behind(w);
    crate::platform::window::x11_keep_contents(w);
    // Windows: animations keep running while an edge is dragged.
    #[cfg(windows)]
    {
        let weak = ui.as_weak();
        crate::platform::window::live_resize::install(w, move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().request_redraw();
            }
        });
    }
}

fn bring_to_front(w: &slint::Window) {
    w.set_minimized(false);
    crate::platform::native::focus(w);
}

fn apply_on_top(w: &slint::Window, on: bool) {
    crate::platform::native::set_on_top(w, on);
}

fn make_win(app: &Shared, path: &str) -> Option<usize> {
    let ui = MemoWindow::new().ok()?;
    ui.set_mobile(platform::MOBILE);
    ui_words(ui.global::<UiTxt>());
    look_into(ui.global::<Look>());
    let id;
    {
        let mut a = app.borrow_mut();
        a.next_id += 1;
        id = a.next_id;
        let memo = a.store.get(path)?.clone();
        let (text, sealed) = a.shown_text(path)?;
        let card = a.store.card(path);
        let tint_name = card
            .as_ref()
            .map_or(glasslet_memo_core::DEFAULT_TINT, |c| c.tint.as_str())
            .to_string();
        let tint = a.tint_of(&tint_name);
        ui.set_win_id(id);
        ui.set_locked(memo.locked);
        ui.set_lock_bio(a.bio_on);
        if sealed {
            ui.set_lock_heading(sealed_heading(&a, path));
        }
        ui.set_lock_stage(i32::from(sealed));
        ui.set_memo_tints(a.memo_tints.clone());
        ui.set_tint_names(tint_names());
        ui.set_tint_pick(
            glasslet_memo_core::TINTS
                .iter()
                .position(|t| *t == tint_name)
                .map_or(-1, |i| to_int::<i32>(i)),
        );
        ui.set_lines(view::md_lines(&text, tint.accent, 400));
        ui.set_tint(tint);
        ui.set_source(text.into());
        sync_src_lines(&MemoUi::Window(ui.clone_strong()));
        ui.set_memo_title(win_title(memo.locked, a.prefs.lock.hide_titles, &memo.title()).into());
        ui.set_read_only(memo.lossy || sealed);
        if memo.lossy {
            // Say why it cannot be edited (× closes the note).
            ui.set_notice(t("Read only: this file is not plain UTF-8 text, and saving it here could damage it.").into());
        }
        ui.set_conflict(memo.conflict);
        ui.set_motion(a.prefs.motion);
        glasslet_shell::shown::set_animations(a.prefs.motion);
        ui.set_view_mode(a.prefs.view.clone().into());
        ui.set_rendered(
            card.as_ref().is_some_and(|c| c.view == "render")
                || a.prefs.view == "render"
                || a.prefs.view == "live",
        );
        let p = a.prefs.memos.get(path).cloned().unwrap_or_default();
        ui.set_on_top(p.on_top);
        if let Some(alpha) = p.alpha {
            ui.set_glass_alpha(to_f32(alpha));
        }
        let (w, h) = p
            .size
            .or_else(|| {
                card.as_ref()
                    .map(|c| (to_int::<u32>(c.w), to_int::<u32>(c.h) + 30))
            })
            .unwrap_or((260, 280));
        ui.window().set_size(slint::LogicalSize::new(
            to_f32(w.max(200)),
            to_f32(h.max(110)),
        ));
        a.wins.push(Win {
            id,
            path: path.into(),
            ui: MemoUi::Window(ui.clone_strong()),
            mover: Mover::default(),
            dirty: false,
            edited_at: Instant::now(),
            held: false,
            failed: false,
            rows: Vec::new(),
            gutter_from: 0,
            deleted: None,
        });
    }
    wire_memo(app, &ui, id);
    // Its keys (Ctrl+N, Ctrl+E…) work without a click first, also for the
    // memos brought back at start and those laid on a board. Nothing is
    // edited until asked; opening it to type moves the focus on. (A phone
    // shares one window among all: focus there follows what is on screen.)
    if !platform::MOBILE {
        ui.invoke_focus_keys();
    }
    let i = app.borrow().win(id);
    if let Some(i) = i {
        set_baskets(&app.borrow(), i);
    }
    i
}

fn with_win(app: &Weak<RefCell<App>>, id: i32, f: impl FnOnce(&mut App, usize)) {
    let Some(app) = app.upgrade() else { return };
    let Ok(mut a) = app.try_borrow_mut() else {
        return;
    };
    if let Some(i) = a.win(id) {
        f(&mut a, i);
    }
}

/// The memo's glass menu at `at` (window coordinates): a right press on the
/// desktop, a long press on a phone. False where the body is not.
fn open_context_menu(ui: &MemoUi, at: (f64, f64)) -> bool {
    let size = ui.size();
    // The body only: below the band, inside the edges.
    if at.1 < 48.0 || at.0 < 6.0 || at.0 > f64::from(size.0) - 6.0 || at.1 > f64::from(size.1) - 6.0
    {
        return false;
    }
    let e = |id: &str, label: &str| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        danger: id.starts_with("delete"),
        ..Default::default()
    };
    let source = ui.get_source_shown();
    // The edited line of the live view, or the source editor.
    let line = ui.get_line_editing();
    let selected = (source && ui.get_has_selection())
        || (line && ui.get_line_has_selection())
        || ui.get_render_has_selection();
    // Focus moves to the menu and clears the selection: keep it.
    let (sa, sc) = if line {
        (ui.get_line_anchor(), ui.get_line_cursor())
    } else {
        (ui.invoke_anchor(), ui.invoke_cursor())
    };
    ui.set_ctx_anchor(sa);
    ui.set_ctx_cursor(sc);
    let editing = (source || line) && !ui.get_read_only();
    let sep = || MenuEntry {
        separator: true,
        ..Default::default()
    };
    let mut items = Vec::new();
    if editing {
        items.push(e("undo", "Undo"));
        items.push(sep());
        if selected {
            items.push(e("cut", "Cut"));
        }
    }
    items.push(e(
        "copy",
        if selected {
            "Copy"
        } else if line {
            "Copy line"
        } else {
            "Copy all"
        },
    ));
    if editing {
        items.push(e("paste", "Paste"));
    }
    if !ui.get_read_only() {
        items.push(e("table", "Insert table"));
    }
    if source || line {
        items.push(sep());
        items.push(e(
            "select-all",
            if line { "Select line" } else { "Select all" },
        ));
    }
    // The … menu's actions, as in the band.
    items.push(sep());
    if !ui.get_read_only() {
        items.push(e("menu:new", "New memo"));
    }
    // Downloads is out of a phone's reach; its ← goes back to the list.
    if !platform::MOBILE {
        items.push(e("menu:save-as", "Save as…"));
        items.push(e("menu:list", "Open memo list"));
    }
    // A locked memo on screen: hide it (and every other) now.
    if ui.get_locked() && ui.get_lock_stage() == 0 {
        items.push(e("menu:hide-locked", "Hide locked memos"));
    }
    items.push(MenuEntry {
        id: "menu:delete".into(),
        label: t("Delete memo").into(),
        danger: true,
        ..Default::default()
    });
    ui.set_ctx_items(ModelRc::new(VecModel::from(with_keys(items))));
    ui.set_ctx_x(to_f32(at.0));
    ui.set_ctx_y(to_f32(at.1));
    ui.set_ctx_open(true);
    true
}

/// A right press in a memo's body opens the glass menu (undo, cut, copy,
/// paste, select all). It is caught from the window's events before the
/// editor sees it: Slint's own context menu cannot take the glass look.
fn wire_context_menu(ui: &MemoWindow) {
    use crate::platform::native::Event;
    let weak = ui.as_weak();
    crate::platform::native::on_event(ui.window(), move |_, ev| {
        match *ev {
            // A press on the desktop or another window closes the pop-ups.
            Event::Focused(false) => {
                if let Some(ui) = weak.upgrade() {
                    ui.invoke_close_popups();
                }
            }
            Event::RightPress(x, y) => {
                let Some(ui) = weak.upgrade() else {
                    return false;
                };
                return open_context_menu(&MemoUi::Window(ui), (f64::from(x), f64::from(y)));
            }
            Event::RightRelease => return true,
            _ => {}
        }
        false
    });
}

/// The system's modifiers (sticky Ctrl included) for a window with no other
/// window-event hook (the list, the board).
/// `on_blur` runs when the window loses the focus (a press on the desktop
/// or another window): its pop-up menus close.
/// `on_focus` runs when it takes the focus.
fn wire_os_modifiers<C: ComponentHandle>(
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

/// The window `at` (a board's id, None for the list) took the keys: the
/// toast moves there. Later, as the event may come while the app is borrowed.
fn toast_follows(app: &Weak<RefCell<App>>, at: Option<i32>) {
    let weak = app.clone();
    slint::Timer::single_shot(Duration::ZERO, move || {
        let Some(app) = weak.upgrade() else { return };
        let mut a = app.borrow_mut();
        a.toast_at = at;
        if !a.toasts.is_empty() && a.toast_shown.get() != at {
            a.show_toasts();
        }
    });
}

fn wire_memo(app: &Shared, ui: &MemoWindow, id: i32) {
    let weak = Rc::downgrade(app);
    wire_context_menu(ui);
    ui.on_edited({
        let weak = weak.clone();
        move |text| on_memo_edited(&weak, id, text)
    });
    ui.on_move_by({
        let weak = weak.clone();
        move |dx, dy, first| {
            with_win(&weak, id, |a, i| {
                // On its board it stays inside the board.
                let path = &a.wins[i].path;
                let bounds = if board_paths(a).contains(path) {
                    board_area(a, glasslet_memo_core::store::parent_of(path))
                } else {
                    None
                };
                let w = &a.wins[i];
                let Some(mw) = w.ui.memo_window() else { return };
                w.mover.move_within(mw.window(), dx, dy, first, bounds);
                drop_hint(a, i);
            });
        }
    });
    ui.on_resize_by({
        let weak = weak.clone();
        move |ex, ey, dx, dy, first, mw, mh, xw, xh| {
            with_win(&weak, id, |a, i| {
                let path = &a.wins[i].path;
                let bounds = if board_paths(a).contains(path) {
                    board_area(a, glasslet_memo_core::store::parent_of(path))
                } else {
                    None
                };
                let w = &a.wins[i];
                let Some(m) = w.ui.memo_window() else { return };
                w.mover.resize_within(
                    m.window(),
                    drag::Resize {
                        edge: (ex, ey),
                        dx,
                        dy,
                        first,
                        bounds,
                        min: (mw, mh),
                        max: (xw, xh),
                    },
                );
            });
        }
    });
    ui.on_move_end({
        let weak = weak.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                drop_end(&app, id);
            }
        }
    });
    ui.on_new_memo({
        let weak = weak.clone();
        move || on_memo_new_memo(&weak, id)
    });
    ui.on_hide_memo({
        let weak = weak.clone();
        move || on_memo_hide_memo(&weak, id)
    });
    // A phone's long press on the words: the menu a right press opens.
    ui.on_long_press({
        let ui_weak = ui.as_weak();
        move |x, y| {
            if let Some(ui) = ui_weak.upgrade() {
                open_context_menu(&MemoUi::Window(ui), (f64::from(x), f64::from(y)));
            }
        }
    });
    ui.window().on_close_requested({
        let weak = weak.clone();
        move || {
            if let Some(app) = weak.upgrade() {
                hide_memo(&app, id);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
    ui.on_focus_changed({
        let weak = weak.clone();
        move |focused| on_memo_focus_changed(&weak, id, focused)
    });
    ui.on_row_geom({
        let weak = weak.clone();
        move |k, y, h| on_memo_row_geom(&weak, id, k, y, h)
    });
    ui.on_gutter({
        let weak = weak.clone();
        move |kind, y| on_memo_gutter(&weak, id, kind, y)
    });
    ui.on_line_start({
        let weak = weak.clone();
        move |line, cursor| on_memo_line_start(&weak, id, line, cursor)
    });
    ui.on_edit_here({
        let weak = weak.clone();
        move |line, off| on_memo_edit_here(&weak, id, line, off)
    });
    ui.on_source_offset({
        let weak = weak.clone();
        move |line, off| on_memo_source_offset(&weak, id, line, off)
    });
    ui.on_line_edited({
        let weak = weak.clone();
        move |text| on_memo_line_edited(&weak, id, text)
    });
    ui.on_line_key({
        let weak = weak.clone();
        move |key, anchor, cursor| on_memo_line_key(&weak, id, key, anchor, cursor)
    });
    ui.on_alpha_chosen({
        let weak = weak.clone();
        move |alpha| on_memo_alpha_chosen(&weak, id, alpha)
    });
    ui.on_save_as({
        let weak = weak.clone();
        move |name| on_memo_save_as(&weak, id, name)
    });
    ui.on_view_chosen({
        let weak = weak.clone();
        move |rendered| on_memo_view_chosen(&weak, id, rendered)
    });
    ui.on_render_now({
        let weak = weak.clone();
        move || on_memo_render_now(&weak, id)
    });
    ui.on_menu_chose({
        let weak = weak.clone();
        move |what| on_memo_menu_chose(&weak, id, what)
    });
    ui.on_toggle_task({
        let weak = weak.clone();
        move |line| on_memo_toggle_task(&weak, id, line)
    });
    ui.on_open_link(|url| {
        let u = url.to_lowercase();
        if u.starts_with("http://") || u.starts_with("https://") || u.starts_with("mailto:") {
            crate::platform::open_url(&url);
        }
    });
    ui.on_command({
        let weak = weak.clone();
        move |cmd, anchor, cursor| on_memo_command(&weak, id, cmd, anchor, cursor)
    });
    ui.on_undo_delete({
        let weak = weak.clone();
        move || on_memo_undo_delete(&weak, id)
    });
    ui.on_outside_choice({
        let weak = weak.clone();
        move |theirs| on_memo_outside_choice(&weak, id, theirs)
    });
    ui.on_lock_answer({
        let weak = weak.clone();
        move |what, a, b| on_memo_lock_answer(&weak, id, what, a, b)
    });
}

fn on_memo_edited(weak: &Weak<RefCell<App>>, id: i32, _text: SharedString) {
    with_win(weak, id, |a, i| {
        a.wins[i].dirty = true;
        a.wins[i].edited_at = Instant::now();
        sync_src_lines(&a.wins[i].ui);
    });
}

fn on_memo_new_memo(weak: &Weak<RefCell<App>>, id: i32) {
    if let Some(app) = weak.upgrade() {
        let from = app
            .borrow()
            .win(id)
            .map(|i| app.borrow().wins[i].path.clone());
        new_memo(&app, from.as_deref(), None);
    }
}

fn on_memo_hide_memo(weak: &Weak<RefCell<App>>, id: i32) {
    if let Some(app) = weak.upgrade() {
        hide_memo(&app, id);
    }
}

fn on_memo_focus_changed(weak: &Weak<RefCell<App>>, id: i32, focused: bool) {
    let weak = weak.clone();
    // Leaving the window saves now (deferred: we may be inside a borrow).
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        if let Some(app) = weak.upgrade() {
            let i = app.borrow().win(id);
            if let Some(i) = i {
                let ui = app.borrow().wins[i].ui.clone_strong();
                // Moving between lines of the live view hands the focus
                // from one row to the next: only a real leave counts.
                if !focused && !ui.invoke_is_focused() {
                    save_and_name(&app, i);
                    ui.set_edit_line(-1);
                    live_relines(&ui);
                }
            }
        }
    });
}

fn on_memo_row_geom(weak: &Weak<RefCell<App>>, id: i32, k: i32, y: f32, h: f32) {
    with_win(weak, id, |a, i| {
        let rows = &mut a.wins[i].rows;
        let k = to_int::<usize>(k.max(0));
        if rows.len() <= k {
            rows.resize(k + 1, (0.0, 0.0));
        }
        rows[k] = (y, h);
        if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
            eprintln!("row {k}: y {y} h {h}");
        }
    });
}

fn on_memo_gutter(weak: &Weak<RefCell<App>>, id: i32, kind: SharedString, y: f32) {
    if let Some(app) = weak.upgrade() {
        if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
            let i = app.borrow().win(id);
            if let Some(i) = i {
                let a = app.borrow();
                eprintln!(
                    "gutter {kind} y {y} editor {} rows {} rows {:?}",
                    a.wins[i].ui.get_editor_h(),
                    a.wins[i].ui.get_rows_h(),
                    a.wins[i].rows
                );
            }
        }
        gutter(&app, id, &kind, y);
    }
}

fn on_memo_line_start(weak: &Weak<RefCell<App>>, id: i32, line: i32, cursor: i32) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    if let Some(i) = i {
        let ui = app.borrow().wins[i].ui.clone_strong();
        if !ui.get_read_only() {
            line_start(&ui, line, cursor);
        }
    }
}

fn on_memo_edit_here(weak: &Weak<RefCell<App>>, id: i32, line: i32, off: i32) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    if let Some(i) = i {
        let ui = app.borrow().wins[i].ui.clone_strong();
        if ui.get_read_only() {
            return;
        }
        let at = source_offset(&ui, line, off);
        if ui.get_view_mode() == "live" {
            let src = ui.get_source().to_string();
            let start = md::source_line_span(&src, to_int::<usize>(line.max(0))).0;
            line_start(
                &ui,
                line,
                if off < 0 {
                    -1
                } else {
                    to_int::<i32>(at - start)
                },
            );
        } else {
            ui.invoke_focus_editor();
            ui.invoke_select(to_int::<i32>(at), to_int::<i32>(at));
        }
    }
}

fn on_memo_source_offset(weak: &Weak<RefCell<App>>, id: i32, line: i32, off: i32) -> i32 {
    let Some(app) = weak.upgrade() else { return 0 };
    let i = app.borrow().win(id);
    let Some(i) = i else { return 0 };
    let ui = app.borrow().wins[i].ui.clone_strong();
    to_int::<i32>(source_offset(&ui, line, off))
}

fn on_memo_line_edited(weak: &Weak<RefCell<App>>, id: i32, text: SharedString) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let ui = app.borrow().wins[i].ui.clone_strong();
    let l = ui.get_edit_line();
    if l < 0 {
        return;
    }
    if text.contains('\n') {
        // A paste of several lines: they become lines.
        let t = text.replace("\r\n", "\n");
        let len = t.len();
        line_replace(&app, id, &ui, to_index(l), 1, &t, len);
        return;
    }
    let src = md::replace_lines(&ui.get_source(), to_index(l), 1, &[text.as_str()]);
    ui.set_source(src.into());
    let mut a = app.borrow_mut();
    a.wins[i].dirty = true;
    a.wins[i].edited_at = Instant::now();
}

fn on_memo_line_key(
    weak: &Weak<RefCell<App>>,
    id: i32,
    key: SharedString,
    anchor: i32,
    cursor: i32,
) -> bool {
    let Some(app) = weak.upgrade() else {
        return false;
    };
    live_key(
        &app,
        id,
        &key,
        to_int::<usize>(anchor.max(0)),
        to_int::<usize>(cursor.max(0)),
    )
}

fn on_memo_alpha_chosen(weak: &Weak<RefCell<App>>, id: i32, alpha: f32) {
    with_win(weak, id, |a, i| {
        let path = a.wins[i].path.clone();
        a.prefs.memos.entry(path).or_default().alpha = Some(f64::from(alpha));
        a.save_prefs();
    });
}

fn on_memo_save_as(weak: &Weak<RefCell<App>>, id: i32, name: SharedString) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    save_win(&app, i);
    let (ui, path) = {
        let a = app.borrow();
        (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
    };
    let dir = glasslet_shell::paths::export_dir();
    let r = app
        .borrow_mut()
        .store
        .save_as(&path, &dir, &name, t("Untitled"));
    if let Ok(f) = r {
        ui.set_notice_ok(true);
        ui.set_notice(tf("Saved as {}", &[&f.display().to_string()]).into());
    } else {
        ui.set_notice_ok(false);
        ui.set_notice(t("Could not save the copy.").into());
    }
    // The note goes after a while (a failure stays a little longer).
    let weak = ui.as_weak();
    let shown = ui.get_notice();
    let wait = if ui.get_notice_ok() { 5 } else { 10 };
    slint::Timer::single_shot(Duration::from_secs(wait), move || {
        if let Some(ui) = weak.upgrade()
            && ui.get_notice() == shown
        {
            ui.set_notice("".into());
            ui.set_notice_ok(false);
        }
    });
}

fn on_memo_view_chosen(weak: &Weak<RefCell<App>>, id: i32, rendered: bool) {
    with_win(weak, id, |a, i| {
        let path = a.wins[i].path.clone();
        let _ = a.store.update_card(&path, |c| {
            c.view = if rendered { "render" } else { "source" }.into();
        });
    });
}

fn on_memo_render_now(weak: &Weak<RefCell<App>>, id: i32) {
    with_win(weak, id, |a, i| {
        live_relines(&a.wins[i].ui);
    });
}

fn on_memo_menu_chose(weak: &Weak<RefCell<App>>, id: i32, what: SharedString) {
    if let Some(app) = weak.upgrade() {
        memo_menu(&app, id, &what);
    }
}

fn on_memo_toggle_task(weak: &Weak<RefCell<App>>, id: i32, line: i32) {
    if let Some(app) = weak.upgrade() {
        let i = app.borrow().win(id);
        if let Some(i) = i {
            let ui = app.borrow().wins[i].ui.clone_strong();
            if let Some(new) = md::toggle_task(&ui.get_source(), to_index(line)) {
                ui.set_source(new.clone().into());
                live_relines(&ui);
                app.borrow_mut().wins[i].dirty = true;
                save_win(&app, i);
            }
        }
    }
}

fn on_memo_command(
    weak: &Weak<RefCell<App>>,
    id: i32,
    cmd: SharedString,
    anchor: i32,
    cursor: i32,
) -> bool {
    let Some(app) = weak.upgrade() else {
        return false;
    };
    memo_command(
        &app,
        id,
        &cmd,
        to_int::<usize>(anchor.max(0)),
        to_int::<usize>(cursor.max(0)),
    )
}

fn on_memo_undo_delete(weak: &Weak<RefCell<App>>, id: i32) {
    let Some(app) = weak.upgrade() else { return };
    let tr = app
        .borrow()
        .win(id)
        .and_then(|i| app.borrow().wins[i].deleted.as_ref().map(|d| d.1.clone()));
    if let Some(tr) = tr {
        undo_trash(&app, &tr);
    }
}

fn on_memo_outside_choice(weak: &Weak<RefCell<App>>, id: i32, theirs: bool) {
    let Some(app) = weak.upgrade() else { return };
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let ui = app.borrow().wins[i].ui.clone_strong();
    ui.set_outside_change(false);
    if theirs {
        // From the disk itself: the store may not have looked yet.
        let path = app.borrow().wins[i].path.clone();
        let theirs = {
            let mut a = app.borrow_mut();
            a.store.reload(&path);
            a.shown_text(&path)
        };
        // Locked elsewhere while the lock is shut here: hidden again.
        if let Some((_, true)) = theirs {
            ui.set_source("".into());
            ui.set_edit_line(-1);
            ui.set_lines(ModelRc::default());
            ui.set_locked(true);
            ui.set_read_only(true);
            ui.set_lock_ask(sealed_heading(&app.borrow(), &path), "".into());
            ui.set_lock_stage(1);
            let mut a = app.borrow_mut();
            a.wins[i].dirty = false;
            a.wins[i].held = false;
            return;
        }
        let locked = app.borrow().store.get(&path).is_some_and(|m| m.locked);
        ui.set_locked(locked);
        let theirs = theirs.map(|(t, _)| t);
        let Some(text) = theirs else {
            // Deleted outside, and that is what the user takes.
            let id = app.borrow().wins[i].id;
            app.borrow_mut().prefs.memos.remove(&path);
            close_win(&app, id);
            quit_if_nothing_shown(&app);
            return;
        };
        ui.set_source(text.clone().into());
        ui.set_edit_line(-1);
        ui.set_lines(view::md_lines(&text, ui.get_tint().accent, 400));
        sync_src_lines(&ui);
        let mut a = app.borrow_mut();
        a.wins[i].dirty = false;
        a.wins[i].held = false;
        a.list_stale = true;
    } else {
        app.borrow_mut().wins[i].dirty = true;
        save_win_as(&app, i, true, false);
        // Its file was gone (deleted outside): the store knows it again.
        app.borrow_mut().list_stale = true;
    }
}

// ---------------------------------------------------------------- the source's margin

/// The source view's lines for its margin (kept with the text).
fn sync_src_lines(ui: &MemoUi) {
    let src = ui.get_source();
    let lines: Vec<SharedString> = md::source_lines(&src)
        .into_iter()
        .map(SharedString::from)
        .collect();
    ui.set_src_lines(ModelRc::new(VecModel::from(lines)));
}

/// A press or drag in the margin at `y`: whole lines selected, from the
/// line the press was on to the one under the pointer.
fn gutter(app: &Shared, id: i32, kind: &str, y: f32) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let (ui, row) = {
        let a = app.borrow();
        let w = &a.wins[i];
        let n = w.rows.len();
        let row = w
            .rows
            .iter()
            .position(|(ry, rh)| y < ry + rh)
            .unwrap_or(n.saturating_sub(1));
        (w.ui.clone_strong(), row)
    };
    if kind == "down" {
        app.borrow_mut().wins[i].gutter_from = row;
    }
    let from = app.borrow().wins[i].gutter_from;
    let (a, b) = (from.min(row), from.max(row));
    // Byte offsets of each line's start.
    let src = ui.get_source();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(src.match_indices('\n').map(|(k, _)| k + 1))
        .collect();
    let start = starts.get(a).copied().unwrap_or(src.len());
    let end = starts.get(b + 1).copied().unwrap_or(src.len());
    ui.invoke_focus_editor();
    // Dragging up keeps the cursor at the top, as a selection does.
    if row < from {
        ui.invoke_select(to_int::<i32>(end), to_int::<i32>(start));
    } else {
        ui.invoke_select(to_int::<i32>(start), to_int::<i32>(end));
    }
}

// ---------------------------------------------------------------- live editing

/// The live view's lines: rendered, with a row for the line being edited.
fn live_relines(ui: &MemoUi) {
    let l = ui.get_edit_line();
    let edit = (l >= 0 && ui.get_view_mode() == "live").then_some(to_index(l));
    ui.set_lines(view::md_lines_with(
        &ui.get_source(),
        ui.get_tint().accent,
        400,
        edit,
    ));
    sync_src_lines(ui);
}

/// The offset in the memo's source of a place in a rendered line: `off`
/// counts in the line's words as shown (no md signs); -1 = the line's start,
/// past the words = its end.
fn source_offset(ui: &MemoUi, line: i32, off: i32) -> usize {
    use slint::Model;
    let src = ui.get_source().to_string();
    let (start, end) = md::source_line_span(&src, to_int::<usize>(line.max(0)));
    let row = ui.get_lines().iter().find(|l| l.line == line);
    let (words, raw) = row
        .map(|l| (l.plain.to_string(), l.text.raw_text()))
        .unwrap_or_default();
    start + md::source_offset_of(&src[start..end], &words, &raw, i64::from(off))
}

/// Start editing source line `line` (-1: the last) with the cursor at
/// `cursor` (-1: its end).
fn line_start(ui: &MemoUi, line: i32, cursor: i32) {
    let src = ui.get_source().to_string();
    let lines = md::source_lines(&src);
    let l = if line < 0 {
        lines.len() - 1
    } else {
        to_index(line).min(lines.len() - 1)
    };
    let text = lines[l];
    let mut c = if cursor < 0 {
        text.len()
    } else {
        to_index(cursor).min(text.len())
    };
    while !text.is_char_boundary(c) {
        c -= 1;
    }
    ui.set_edit_text(text.into());
    ui.set_edit_cursor(to_int::<i32>(c));
    // Another row becomes the editor: the rows are made again so the new
    // one takes the focus where the cursor goes.
    ui.set_edit_line(-1);
    live_relines(ui);
    ui.set_edit_line(to_int::<i32>(l));
    live_relines(ui);
}

/// Put `new` (one or more lines, joined by \n) in place of source lines
/// `at..at + count` and edit the line holding byte `cursor` of `new`.
fn line_replace(
    app: &Shared,
    id: i32,
    ui: &MemoUi,
    at: usize,
    count: usize,
    new: &str,
    cursor: usize,
) {
    let parts: Vec<&str> = new.split('\n').collect();
    let src = md::replace_lines(&ui.get_source(), at, count, &parts);
    ui.set_source(src.into());
    // Which of the new lines the cursor is on, and where in it.
    let (mut k, mut c) = (0usize, cursor.min(new.len()));
    for p in &parts {
        if c <= p.len() {
            break;
        }
        c -= p.len() + 1;
        k += 1;
    }
    let k = k.min(parts.len() - 1);
    with_win(&Rc::downgrade(app), id, |a, i| {
        a.wins[i].dirty = true;
        a.wins[i].edited_at = Instant::now();
    });
    line_start(ui, to_int::<i32>(at + k), to_int::<i32>(c));
}

fn live_key(app: &Shared, id: i32, key: &str, anchor: usize, cursor: usize) -> bool {
    let i = app.borrow().win(id);
    let Some(i) = i else { return false };
    let ui = app.borrow().wins[i].ui.clone_strong();
    let l = ui.get_edit_line();
    if l < 0 {
        return false;
    }
    let l = to_index(l);
    let src = ui.get_source().to_string();
    let lines = md::source_lines(&src);
    let Some(&cur) = lines.get(l) else {
        return false;
    };
    match key {
        "enter" => {
            // A list goes on (or ends on an empty item); else the line splits.
            // With the next line, so a table row knows whether it is the last.
            let (with, count) = match lines.get(l + 1) {
                Some(next) => (format!("{cur}\n{next}"), 2),
                None => (cur.to_string(), 1),
            };
            let e = md::enter(&with, cursor).unwrap_or_else(|| {
                let c = cursor.min(cur.len());
                md::Edit {
                    text: format!("{}\n{}", &with[..c], &with[c..]),
                    anchor: c + 1,
                    cursor: c + 1,
                }
            });
            line_replace(app, id, &ui, l, count, &e.text, e.cursor);
        }
        "join-up" => {
            if l == 0 {
                return false;
            }
            let prev = lines[l - 1];
            let joined = format!("{prev}{cur}");
            line_replace(app, id, &ui, l - 1, 2, &joined, prev.len());
        }
        "join-down" => {
            if cursor < cur.len() || l + 1 >= lines.len() {
                return false;
            }
            let joined = format!("{cur}{}", lines[l + 1]);
            line_replace(app, id, &ui, l, 2, &joined, cur.len());
        }
        "up" | "down" => {
            let to = if key == "up" {
                l.checked_sub(1)
            } else {
                Some(l + 1).filter(|n| *n < lines.len())
            };
            let Some(to) = to else { return true };
            // The same column, by letters.
            let col = cur[..cursor.min(cur.len())].chars().count();
            let target = lines[to];
            let c = target
                .char_indices()
                .nth(col)
                .map_or(target.len(), |(b, _)| b);
            line_start(&ui, to_int::<i32>(to), to_int::<i32>(c));
        }
        "done" => {
            ui.set_edit_line(-1);
            live_relines(&ui);
            // The window keeps the keys (Ctrl+E…) once no line is edited.
            ui.invoke_focus_keys();
        }
        cmd => {
            let e = match cmd {
                "bold" => md::wrap(cur, anchor, cursor, "**"),
                "italic" => md::wrap(cur, anchor, cursor, "*"),
                "code" => md::wrap(cur, anchor, cursor, "`"),
                "strike" => md::wrap(cur, anchor, cursor, "~~"),
                "link" => md::link(cur, anchor, cursor),
                "check" => md::toggle_checkbox(cur, anchor, cursor),
                "h1" | "h2" | "h3" => md::heading(cur, cursor, cmd.as_bytes()[1] - b'0'),
                _ => return false,
            };
            line_replace(app, id, &ui, l, 1, &e.text, e.cursor);
        }
    }
    true
}

/// The list's sync button and F5 in every window: sign in again when the
/// sign-in is lost, sync now when sync is on, else the settings page.
fn sync_key(app: &Shared) {
    let (auth, on) = (app.borrow().sync.auth, app.borrow().sync.on);
    if auth {
        sync::sign_in_again(app);
    } else if on {
        sync::start(app, true, false);
    } else {
        show_page(app, "settings");
    }
}

fn memo_command(app: &Shared, id: i32, cmd: &str, anchor: usize, cursor: usize) -> bool {
    let i = app.borrow().win(id);
    let Some(i) = i else { return false };
    let ui = app.borrow().wins[i].ui.clone_strong();
    if ui.get_read_only()
        && !matches!(
            cmd,
            "delete" | "find" | "help" | "sync" | "settings" | "look"
        )
    {
        return false;
    }
    let src = ui.get_source().to_string();
    if cmd == "table" {
        // The source: at the cursor. Rendered: after the edited line, else
        // at the end; then the header's first cell is edited.
        let shown = ui.get_source_shown();
        let at = if shown {
            cursor
        } else if ui.get_edit_line() >= 0 {
            md::source_line_span(&src, to_index(ui.get_edit_line())).1
        } else {
            src.len()
        };
        let e = md::insert_table(&src, at);
        ui.set_source(e.text.clone().into());
        sync_src_lines(&ui);
        {
            let mut a = app.borrow_mut();
            a.wins[i].dirty = true;
            a.wins[i].edited_at = Instant::now();
        }
        if shown {
            ui.invoke_select(to_int::<i32>(e.cursor), to_int::<i32>(e.cursor));
        } else {
            let line = e.text[..e.cursor].matches('\n').count();
            let start = md::source_line_span(&e.text, line).0;
            if ui.get_view_mode() == "live" {
                line_start(&ui, to_int::<i32>(line), to_int::<i32>(e.cursor - start));
            } else {
                live_relines(&ui);
            }
        }
        return true;
    }
    let edit = match cmd {
        "enter" => md::enter(&src, cursor),
        "bold" => Some(md::wrap(&src, anchor, cursor, "**")),
        "italic" => Some(md::wrap(&src, anchor, cursor, "*")),
        "code" => Some(md::wrap(&src, anchor, cursor, "`")),
        "strike" => Some(md::wrap(&src, anchor, cursor, "~~")),
        "link" => Some(md::link(&src, anchor, cursor)),
        "check" => Some(md::toggle_checkbox(&src, anchor, cursor)),
        "h1" | "h2" | "h3" => Some(md::heading(&src, cursor, cmd.as_bytes()[1] - b'0')),
        "delete" => {
            delete_memo(app, id);
            return true;
        }
        "help" => {
            show_page(app, "help");
            return true;
        }
        "settings" => {
            show_page(app, "settings");
            return true;
        }
        "sync" => {
            sync_key(app);
            return true;
        }
        "look" => {
            look_next(app);
            return true;
        }
        "find" => {
            show_list(app, true);
            return true;
        }
        _ => None,
    };
    let Some(e) = edit else { return false };
    ui.set_source(e.text.into());
    sync_src_lines(&ui);
    ui.invoke_select(to_int::<i32>(e.anchor), to_int::<i32>(e.cursor));
    let mut a = app.borrow_mut();
    a.wins[i].dirty = true;
    a.wins[i].edited_at = Instant::now();
    true
}

/// Save a window's memo if it changed (autosave: the file keeps its name).
/// A file someone else changed since we last saw it is not overwritten:
/// the window asks first (Keep mine / Load theirs).
fn save_win(app: &Shared, i: usize) {
    save_win_as(app, i, false, false);
}

/// Save, and rename the file after its title: when the window is left or
/// hidden, not while the title is being typed (each rename is a sync event).
fn save_and_name(app: &Shared, i: usize) {
    save_win_as(app, i, false, true);
}

fn save_win_as(app: &Shared, i: usize, force: bool, rename: bool) {
    let mut a = app.borrow_mut();
    if a.wins[i].deleted.is_some() || (a.wins[i].held && !force) {
        return;
    }
    let ui = a.wins[i].ui.clone_strong();
    let path = a.wins[i].path.clone();
    if a.wins[i].dirty {
        let text = ui.get_source().to_string();
        if !force && a.store.changed_on_disk(&path) {
            a.wins[i].held = true;
            ui.set_outside_change(true);
            return;
        }
        // Clean only once it is on disk: a failed save is tried again. The
        // check is made again under the write lock (a sync may have written
        // the file since the check above).
        // A locked memo's window whose file went: written locked again.
        let gone_locked = ui.get_locked() && a.store.get(&path).is_none();
        let wrote = if gone_locked {
            a.store.write_sealed(&path, &text).map(|()| true)
        } else if force {
            a.store.write(&path, &text).map(|()| true)
        } else {
            a.store.write_checked(&path, &text)
        };
        if matches!(wrote, Ok(false)) {
            a.wins[i].held = true;
            ui.set_outside_change(true);
            return;
        }
        if wrote.is_err() {
            a.wins[i].edited_at = Instant::now() + Duration::from_secs(3);
            if !a.wins[i].failed {
                a.wins[i].failed = true;
                ui.set_notice(t("Could not save. Trying again…").into());
                a.toast(t("Could not save the memo."), 1, "");
            }
            return;
        }
        a.wins[i].held = false;
        a.wins[i].dirty = false;
        if a.wins[i].failed {
            a.wins[i].failed = false;
            ui.set_notice("".into());
        }
        ui.set_memo_title(win_title(ui.get_locked(), a.prefs.lock.hide_titles, &text).into());
        a.list_stale = true;
        a.board_stale = true;
    }
    // Memos have no names (files are ids, 기현님 2026-11-29): nothing to
    // rename. "Save as" makes a named copy instead.
    let _ = (rename, path);
}

/// Start again after this run ends (a new data folder).
static RESTART: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn restart(app: &Shared) {
    save_all(app);
    RESTART.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = slint::quit_event_loop();
}

fn save_all(app: &Shared) {
    let n = app.borrow().wins.len();
    for i in 0..n {
        save_and_name(app, i);
    }
    remember_geometry(app);
}

/// Note where each window is (memos, list, board).
fn remember_geometry(app: &Shared) {
    // A phone has one full-screen window: no places or sizes to keep.
    if platform::MOBILE {
        return;
    }
    let mut a = app.borrow_mut();
    let mut changed = false;
    let geo: Vec<(String, Size, Option<Pos>, Option<MonitorPlace>)> = a
        .wins
        .iter()
        .filter_map(|w| {
            w.ui.memo_window()
                .filter(|m| m.window().is_visible() && w.deleted.is_none())
                .map(|m| (w, m))
        })
        .map(|(w, m)| {
            let (s, p) = crate::platform::window::geometry(m.window());
            (
                w.path.clone(),
                s,
                p,
                crate::platform::window::monitor_place(m.window()),
            )
        })
        .collect();
    for (path, size, pos, mon) in geo {
        let e = a.prefs.memos.entry(path).or_default();
        let pos = pos.or(e.pos);
        let mon = mon.or_else(|| e.monitor.clone());
        // Rounded as saved, so an unmoved window writes nothing.
        let mon = mon.map(|(n, (x, y))| (n, (x.round(), y.round())));
        if e.size != Some(size) || e.pos != pos || e.monitor != mon {
            e.size = Some(size);
            e.pos = pos;
            e.monitor = mon;
            changed = true;
        }
    }
    if a.list.window().is_visible() {
        let (s, p) = crate::platform::window::geometry(a.list.window());
        let g = Geometry {
            size: Some(s),
            pos: p.or(a.prefs.list.pos),
        };
        if g != a.prefs.list {
            a.prefs.list = g;
            changed = true;
        }
    }
    type Placed = (String, (u32, u32), Option<(i32, i32)>);
    let shown: Vec<Placed> = a
        .boards
        .iter()
        .filter(|b| b.ui.window().is_visible())
        .map(|b| {
            // The title bar button shows the window manager's state.
            let w = b.ui.window();
            b.ui.set_is_max(w.is_maximized());
            b.big.sync(w);
            let (s, p) = b.big.normal_geometry(w);
            (b.folder.clone(), s, p)
        })
        .collect();
    for (folder, s, p) in shown {
        let e = a.prefs.boards.entry(folder).or_default();
        let g = Geometry {
            size: Some(s),
            pos: p.or(e.geom.pos),
        };
        if g != e.geom {
            e.geom = g;
            changed = true;
        }
    }
    if changed {
        a.save_prefs();
    }
}

/// × on a memo: hide it (not delete). An empty memo goes to the trash.
fn hide_memo(app: &Shared, id: i32) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    if app.borrow().wins[i].deleted.is_some() {
        return;
    }
    save_and_name(app, i);
    // Changed outside while typed in: it stays until the user chooses.
    if app.borrow().wins[i].held {
        let ui = app.borrow().wins[i].ui.clone_strong();
        ui.bring_to_front();
        return;
    }
    remember_geometry(app);
    let mut a = app.borrow_mut();
    let path = a.wins[i].path.clone();
    let ui = a.wins[i].ui.clone_strong();
    // A locked memo whose key is shut shows no text (lock stage 1 and up):
    // that is not an empty memo, and closing it never trashes it.
    let empty = ui.get_source().trim().is_empty() && ui.get_lock_stage() == 0;
    // A hidden window kept its renderer and surfaces (about 5 MB each: 40
    // memos opened and closed once held 196 MB). Saved and asking nothing,
    // it goes; opening the memo makes a new one. A phone shares one window.
    let w = &a.wins[i];
    let drop_win = empty
        || (!platform::MOBILE
            && ui.memo_window().is_some()
            && !w.dirty
            && !w.failed
            && ui.get_lock_stage() <= 1);
    if empty {
        let _ = a.store.trash(&path);
        a.prefs.memos.remove(&path);
    } else {
        // Hidden, on the desktop as on a board (the list shows it again).
        a.prefs.memos.entry(path).or_default().state = WinState::Hidden;
    }
    if drop_win {
        a.wins.remove(i);
        if a.lock_ask.is_some_and(|(w, _)| w == id) {
            a.lock_ask = None;
            a.lock_new_after = false;
        }
    }
    a.save_prefs();
    a.list_stale = true;
    a.board_stale = true;
    drop(a);
    let _ = ui.hide();
    if drop_win {
        ui.forget();
    }
    quit_if_nothing_shown(app);
}

/// The last window closed: the app stays in the tray (Quit is there). Only
/// without a tray does it end, so it never runs unseen.
fn quit_if_nothing_shown(app: &Shared) {
    // A phone has one screen: what closed gives it back to the list.
    if platform::MOBILE {
        save_all(app);
        show_list(app, false);
        return;
    }
    if app.borrow().has_tray {
        save_all(app);
        return;
    }
    if !app.borrow().any_visible() {
        save_all(app);
        let _ = slint::quit_event_loop();
    }
}

/// Delete (Ctrl+D, the menu): to the trash at once, no question. The
/// window shows Undo for a few seconds; Ctrl+Z in the list undoes it too.
fn delete_memo(app: &Shared, id: i32) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    // What the window shows is what goes to the trash (also when the file
    // changed outside meanwhile).
    let held = app.borrow().wins[i].held;
    save_win_as(app, i, held, false);
    let mut a = app.borrow_mut();
    let path = a.wins[i].path.clone();
    let label = memo_label(&a, &path);
    match a.store.trash(&path) {
        Ok(tr) => {
            // Its reminder goes with it (and comes back with Undo).
            remind::trashed(&path);
            a.undo.push(tr.clone());
            a.undo_groups.push(1);
            a.wins[i].deleted = Some((Instant::now() + UNDO_FOR, tr));
            a.list_stale = true;
            a.board_stale = true;
            let ui = a.wins[i].ui.clone_strong();
            ui.set_menu_open(false);
            ui.set_deleted(true);
            if a.list.window().is_visible() || a.boards.iter().any(|b| b.ui.window().is_visible()) {
                a.toast(
                    &tf("Moved \u{201c}{}\u{201d} to the trash", &[&label]),
                    2,
                    "undo",
                );
            }
        }
        Err(_) => a.toast(t("Could not delete the memo."), 1, ""),
    }
}

/// What a toast calls a memo: its title (the file name is an id).
fn memo_label(a: &App, path: &str) -> String {
    let title = a
        .store
        .get(path)
        .map(glasslet_memo_core::Memo::title)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| t("Untitled").to_string());
    if title.chars().count() > 24 {
        title.chars().take(23).collect::<String>() + "…"
    } else {
        title
    }
}

/// Undo the last delete (Ctrl+Z, a toast's Undo): every memo it took.
fn undo_delete(app: &Shared) -> bool {
    let n = app.borrow_mut().undo_groups.pop().unwrap_or(1);
    let mut any = false;
    for _ in 0..n {
        let tr = app.borrow().undo.last().cloned();
        match tr {
            Some(tr) => any |= undo_trash(app, &tr),
            None => break,
        }
    }
    any
}

/// Bring one deleted memo back where it was; a window still showing Undo
/// for it simply stays.
fn undo_trash(app: &Shared, tr: &Trashed) -> bool {
    let res = app.borrow_mut().store.untrash(tr);
    let mut a = app.borrow_mut();
    a.undo.retain(|u| u.trash_path != tr.trash_path);
    a.toasts
        .iter_mut()
        .for_each(|t| t.toast.leaving |= t.toast.action == "undo");
    a.show_toasts();
    let Ok(path) = res else {
        a.toast(t("Could not restore the memo."), 1, "");
        return false;
    };
    a.prefs.rename(&tr.path, &path);
    remind::untrashed(&tr.path, &path);
    a.list_stale = true;
    a.board_stale = true;
    let win = a.wins.iter().position(|w| {
        w.deleted
            .as_ref()
            .is_some_and(|d| d.1.trash_path == tr.trash_path)
    });
    if let Some(i) = win {
        a.wins[i].deleted = None;
        a.wins[i].path = path;
        a.wins[i].ui.set_deleted(false);
        return true;
    }
    let floating = a
        .prefs
        .memos
        .get(&path)
        .is_some_and(|m| m.state == WinState::Float);
    drop(a);
    if floating {
        open_memo(app, &path, true);
    }
    true
}

fn close_win(app: &Shared, id: i32) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let w = app.borrow_mut().wins.remove(i);
    let _ = w.ui.hide();
    w.ui.forget();
}

fn memo_menu(app: &Shared, id: i32, what: &str) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    let (ui, path) = {
        let a = app.borrow();
        (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
    };
    if let Some(n) = what.strip_prefix("tint:") {
        let Some(name) = n
            .parse::<usize>()
            .ok()
            .and_then(|k| glasslet_memo_core::TINTS.get(k))
        else {
            return;
        };
        let mut a = app.borrow_mut();
        let _ = a.store.update_card(&path, |c| c.tint = (*name).to_string());
        let tint = a.tint_of(name);
        ui.set_tint(tint);
        live_relines(&ui);
        ui.set_tint_pick(n.parse().unwrap_or(0));
        a.list_stale = true;
        a.board_stale = true;
        return;
    }
    ui.set_menu_open(false);
    match what {
        "on-top" => {
            let mut a = app.borrow_mut();
            let e = a.prefs.memos.entry(path.clone()).or_default();
            e.on_top = !e.on_top;
            let on = e.on_top;
            a.save_prefs();
            ui.set_on_top(on);
            // On a board the pin keeps it above that board's memos only.
            let on_board = board_paths(&a).contains(&path);
            drop(a);
            // (On a board the pin lifts its frame: board.slint.)
            if let (false, Some(m)) = (on_board, ui.memo_window()) {
                apply_on_top(m.window(), on);
            }
        }
        "list" => show_list(app, false),
        "list-toggle" => toggle_list(app),
        "board-new" => {
            let r = app
                .borrow_mut()
                .store
                .new_board("", t("New board"), t("Board"));
            match r {
                Ok(f) => move_to_basket(app, id, &f),
                Err(_) => app.borrow_mut().toast(t("Could not make a board."), 1, ""),
            }
        }
        other if other.starts_with("board:") => move_to_basket(app, id, &other["board:".len()..]),
        other if other.starts_with("remind:") => remind_chose(app, i, &other["remind:".len()..]),
        "delete" => delete_memo(app, id),
        "lock" => lock_start(app, id, true),
        "unlock" => lock_start(app, id, false),
        "hide-locked" => hide_locked_asked(app),
        // The phone's share sheet: its title and md text (MEMO-SHARE-PLAN).
        "share" => {
            save_win(app, i);
            share_path(app, &path, false);
        }
        "share-file" => {
            save_win(app, i);
            share_path(app, &path, true);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- the lock

/// Lock (or unlock for good) a memo from its window. Unlocking needs the
/// memo shown (its key open). Locking asks which password (MEMO-LOCK-KEYS
/// §5): an open one, a new one, or another one already in use; the very
/// first one comes with the recovery key. A password board's memo takes
/// the board's key.
fn lock_start(app: &Shared, id: i32, lock: bool) {
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    save_win(app, i);
    let (ui, path) = {
        let a = app.borrow();
        (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
    };
    let folder = glasslet_memo_core::store::parent_of(&path).to_string();
    let board_key = app.borrow_mut().store.board_key(&folder).is_some();
    if !lock || board_key {
        lock_do(app, id, lock);
        return;
    }
    let first = {
        let mut a = app.borrow_mut();
        a.lock_ask = Some((id, lock));
        a.lock_new_after = false;
        a.store.vault.keys().is_empty() && a.store.key_uses().is_empty()
    };
    ui.set_lock_error("".into());
    ui.set_lock_can_cancel(true);
    if first {
        // A recovery key kept on this device (all locked memos since
        // unlocked) is used again: no new one is shown.
        let has_rec = app.borrow().store.vault.has_recovery();
        ui.set_lock_first(!has_rec);
        ui.set_lock_stage(2);
    } else {
        ui.set_lock_keys(lock_choices(app));
        ui.set_lock_stage(5);
    }
}

/// A key as the lock's chooser shows it: its name (the old app password,
/// or "Password 1a2b3c4d" without one), and how many memos it locks.
fn lock_key_row(info: &glasslet_memo_core::lock::KeyInfo, memos: usize) -> LockKey {
    let label = if !info.name.is_empty() {
        info.name.clone()
    } else if !info.v2 {
        t("The app password").to_string()
    } else {
        tf("Password {}", &[&info.short()])
    };
    LockKey {
        id: glasslet_memo_core::lock::id_hex(&info.id).into(),
        label: label.into(),
        sub: tf("Memos: {}", &[&memos.to_string()]).into(),
    }
}

/// The chooser's rows: the open keys (the one in use first), a new
/// password, and another one of this folder not open yet.
fn lock_choices(app: &Shared) -> Vec<LockKey> {
    let mut a = app.borrow_mut();
    let uses = a.store.key_uses();
    let count = |id: &[u8; 16]| {
        uses.iter()
            .find(|u| &u.info.id == id)
            .map_or(0, |u| u.memos)
    };
    let cur = a.store.vault.current();
    let mut keys = a.store.vault.keys();
    keys.sort_by_key(|k| Some(k.id) != cur);
    let mut out: Vec<LockKey> = keys.iter().map(|k| lock_key_row(k, count(&k.id))).collect();
    out.push(LockKey {
        id: "new".into(),
        label: t("New password").into(),
        sub: t("Only it opens this memo").into(),
    });
    if uses.iter().any(|u| !a.store.vault.is_key_open(&u.info.id)) {
        out.push(LockKey {
            id: "other".into(),
            label: t("Another password").into(),
            sub: t("One your other memos use").into(),
        });
    }
    out
}

/// Stage 1 over a sealed memo: its key's name heads it ("" none).
fn sealed_heading(a: &App, path: &str) -> SharedString {
    a.store
        .get(path)
        .and_then(|m| glasslet_memo_core::lock::key_info(&m.text))
        .map(|k| k.name)
        .unwrap_or_default()
        .into()
}

/// The chooser's answer: a key open here locks the memo now; "new" asks
/// a new password; "other" asks one in use.
fn lock_key_chosen(app: &Shared, id: i32, key: &str) {
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let ui = app.borrow().wins[i].ui.clone_strong();
    match key {
        "new" => {
            let (has_v2, has_rec) = {
                let mut a = app.borrow_mut();
                (a.store.has_v2_key(), a.store.vault.has_recovery())
            };
            if has_v2 && !has_rec {
                // The new key is sealed to the recovery key, which only an
                // open v2 key tells: one of the passwords first.
                app.borrow_mut().lock_new_after = true;
                ui.set_lock_ask(
                    t("Your password").into(),
                    t("A new password joins your recovery key: type one of your passwords first.")
                        .into(),
                );
                ui.set_lock_stage(1);
            } else {
                ui.set_lock_first(!has_v2 && !has_rec);
                ui.set_lock_stage(2);
            }
        }
        "other" => {
            ui.set_lock_ask(
                t("Another password").into(),
                t("Type the password to lock this memo with.").into(),
            );
            ui.set_lock_stage(1);
        }
        hex => {
            let found = {
                let mut a = app.borrow_mut();
                let k = a
                    .store
                    .vault
                    .keys()
                    .into_iter()
                    .find(|k| glasslet_memo_core::lock::id_hex(&k.id) == hex);
                if let Some(k) = &k {
                    a.store.vault.set_current(&k.id);
                }
                k.is_some()
            };
            if !found {
                // Shut meanwhile (F12, the idle minutes): choose again.
                ui.set_lock_keys(lock_choices(app));
                return;
            }
            let ask = app.borrow_mut().lock_ask.take();
            if let Some((wid, lock)) = ask {
                lock_do(app, wid, lock);
            }
        }
    }
}

/// The lock is open: lock or unlock the memo of window `id`.
fn lock_do(app: &Shared, id: i32, lock: bool) {
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let (ui, path) = {
        let a = app.borrow();
        (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
    };
    // Its own question (if it asked) is answered.
    if matches!(ui.get_lock_stage(), 1 | 2 | 5) && !(ui.get_locked() && ui.get_read_only()) {
        ui.set_lock_stage(0);
        ui.set_lock_can_cancel(false);
    }
    let done = {
        let mut a = app.borrow_mut();
        a.lock_used = Instant::now();
        let r = if lock {
            a.store.lock(&path)
        } else {
            a.store.unlock(&path)
        };
        a.list_stale = true;
        a.board_stale = true;
        r.is_ok()
    };
    if done {
        ui.set_locked(lock);
        app.borrow_mut().toast(
            t(if lock {
                "Memo locked."
            } else {
                "Memo unlocked for good."
            }),
            0,
            "",
        );
        // A memo just locked hides at once, not after the idle minutes.
        if lock {
            hide_locked_now(app);
        }
    } else {
        app.borrow_mut().toast(
            t(if lock {
                "Could not lock the memo."
            } else {
                "Could not unlock the memo."
            }),
            1,
            "",
        );
    }
}

fn on_memo_lock_answer(
    weak: &Weak<RefCell<App>>,
    id: i32,
    what: SharedString,
    p1: SharedString,
    p2: SharedString,
) {
    let Some(app) = weak.upgrade() else { return };
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let ui = app.borrow().wins[i].ui.clone_strong();
    ui.set_lock_error("".into());
    let set = what.strip_prefix("set:").map(str::to_string);
    match what.as_str() {
        "cancel" => {
            let path = {
                let mut a = app.borrow_mut();
                a.lock_ask = None;
                a.lock_new_after = false;
                a.wins[i].path.clone()
            };
            // A locked memo stays hidden while its key is shut.
            let sealed = ui.get_read_only() && ui.get_locked();
            if sealed {
                ui.set_lock_ask(sealed_heading(&app.borrow(), &path), "".into());
            }
            ui.set_lock_stage(i32::from(sealed));
            ui.set_lock_can_cancel(false);
        }
        "done" => {
            ui.set_recovery("".into());
            ui.set_lock_stage(0);
            // A lock asked for while the key was shown shuts now.
            lock_if_idle(&app);
            // The lock shut while the key was shown: hide the text now.
            if app.borrow().store.vault.is_open() {
                ready_to_type(&ui);
            } else {
                shut_lock(&app);
            }
        }
        "bio" => bio_offer(&app, id),
        w if w.starts_with("key:") => lock_key_chosen(&app, id, &w[4..]),
        _ if set.is_some() && p1.is_empty() => ui.set_lock_error(t("Type a password.").into()),
        _ if set.is_some() && p1 != p2 => ui.set_lock_error(t("The two passwords differ.").into()),
        _ if set.is_some() || what == "open" || what == "recovery" => {
            let back = ui.get_lock_stage();
            ui.set_lock_stage(4);
            // Argon2 takes a moment: the "Opening…" frame shows first.
            let weak = weak.clone();
            let what = if set.is_some() {
                "set".to_string()
            } else {
                what.to_string()
            };
            let name = set.unwrap_or_default();
            let p1 = glasslet_memo_core::lock::Zeroizing::new(p1.to_string());
            slint::Timer::single_shot(Duration::from_millis(40), move || {
                let Some(app) = weak.upgrade() else { return };
                lock_open(&app, id, &what, &p1, &name, back);
            });
        }
        _ => {}
    }
}

/// Open a key with a password (this window's memo's key, or for a lock
/// the key it opens) or every key with the recovery key, or make a new
/// key; then do what was asked and show the hidden memos it opens.
fn lock_open(app: &Shared, id: i32, what: &str, secret: &str, name: &str, back: i32) {
    use glasslet_memo_core::lock::LockError;
    let Some(i) = app.borrow().win(id) else {
        return;
    };
    let ui = app.borrow().wins[i].ui.clone_strong();
    let mut recovery = None;
    let opened: Result<Option<[u8; 16]>, LockError> = {
        let mut a = app.borrow_mut();
        let path = a.wins[i].path.clone();
        // This window's memo, sealed: only its own key is tried.
        let own = a
            .store
            .get(&path)
            .filter(|m| m.locked)
            .map(|m| m.text.clone())
            .filter(|t| !a.store.vault.opens(t));
        let r = match (what, own) {
            ("set", _) => {
                let new_rec = !a.store.has_v2_key() && !a.store.vault.has_recovery();
                a.store.vault.new_key(secret, name, new_rec).map(|k| {
                    recovery = k.recovery;
                    Some(k.id)
                })
            }
            ("open", Some(t)) => a
                .store
                .vault
                .open_with_password(secret, &t)
                .map(|k| Some(k.id)),
            ("open", None) => a.store.open_by_password(secret).map(|k| Some(k.id)),
            (_, Some(t)) => a
                .store
                .vault
                .open_with_recovery(secret, &t)
                .map(|k| Some(k.id)),
            (_, None) => a.store.open_by_recovery(secret).map(|_| None),
        };
        if r.is_ok() {
            a.lock_used = Instant::now();
        }
        r
    };
    let key = match opened {
        Ok(k) => k,
        Err(e) => {
            ui.set_lock_stage(back);
            ui.set_lock_error(
                t(match e {
                    LockError::Wrong if what == "recovery" => "That recovery key does not open it.",
                    LockError::Wrong => "Wrong password.",
                    LockError::NoRecovery => {
                        "Open one of your locked memos first: a new password joins its recovery key."
                    }
                    LockError::NoKey => "No locked memo uses a password yet.",
                    _ => "The locked memo could not be read.",
                })
                .into(),
            );
            return;
        }
    };
    let new_after = std::mem::take(&mut app.borrow_mut().lock_new_after);
    // A lock asked for here: the password typed (or the new one) locks it.
    let asking = app.borrow().lock_ask.is_some_and(|(w, l)| w == id && l);
    if let Some(k) = key
        && (what == "set" || (asking && !new_after))
    {
        app.borrow_mut().store.vault.set_current(&k);
    }
    // Every hidden memo of the keys open now shows, this one too.
    reveal_locked(app);
    lock_strays(app);
    refresh_boards(app);
    if new_after {
        ui.set_lock_first(false);
        ui.set_lock_stage(2);
        return;
    }
    ui.set_lock_can_cancel(false);
    ui.set_lock_stage(0);
    // The recovery key shows before the lock is done: a memo locked now
    // hides only once the key is written down ("done").
    let shown = recovery.is_some();
    if let Some(r) = recovery {
        ui.set_recovery(r.as_str().into());
        ui.set_lock_stage(3);
    }
    let ask = app.borrow_mut().lock_ask.take();
    if let Some((wid, lock)) = ask {
        lock_do(app, wid, lock);
    }
    if !shown && app.borrow().store.vault.is_open() {
        ready_to_type(&ui);
    }
}

/// The lock opened: every window hiding a locked memo shows it.
fn reveal_locked(app: &Shared) {
    // Said where it is seen: on the memos it opens (a phone shows only the
    // memo; the list may be closed), and as a toast after the caller's own
    // ("Memo locked." would take its place at once).
    let warn = app.borrow_mut().store.vault.take_recovery_mismatch();
    if warn {
        let weak = Rc::downgrade(app);
        slint::Timer::single_shot(Duration::from_millis(600), move || {
            if let Some(app) = weak.upgrade() {
                app.borrow_mut().toast(t("A locked memo names another recovery key than this device keeps. If no second recovery key was made, someone who knows its password changed it. New keys still use the recovery key kept here."), 1, "");
            }
        });
    }
    let n = app.borrow().wins.len();
    for i in 0..n {
        let (ui, path) = {
            let a = app.borrow();
            (a.wins[i].ui.clone_strong(), a.wins[i].path.clone())
        };
        // Hidden: asking (1) or opening (4).
        if !(ui.get_locked() && matches!(ui.get_lock_stage(), 1 | 4)) {
            continue;
        }
        let shown = app.borrow_mut().shown_text(&path);
        let Some((text, false)) = shown else { continue };
        let lossy = app.borrow().store.get(&path).is_some_and(|m| m.lossy);
        ui.set_source(text.into());
        ui.set_edit_line(-1);
        live_relines(&ui);
        ui.set_read_only(lossy);
        ui.set_lock_can_cancel(false);
        ui.set_lock_stage(0);
        if warn {
            ui.set_notice(t("A locked memo names another recovery key than this device keeps. If no second recovery key was made, someone who knows its password changed it. New keys still use the recovery key kept here.").into());
        }
    }
}

/// Shut the lock after the chosen minutes without use: locked memos'
/// windows are saved and hide their text again.
fn lock_if_idle(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        if !a.store.vault.is_open() {
            a.lock_due = false;
            return;
        }
        if a.prefs.lock.after == 0 && !a.lock_due {
            return;
        }
        // A recovery key on screen is in use.
        if a.wins.iter().any(|w| w.ui.get_lock_stage() == 3) || !a.list.get_pw_recovery().is_empty()
        {
            a.lock_used = Instant::now();
            return;
        }
        // Typing in a locked memo counts as use.
        let typing = a
            .wins
            .iter()
            .filter(|w| w.ui.get_locked())
            .map(|w| w.edited_at)
            .max();
        if let Some(t) = typing
            && t > a.lock_used
        {
            a.lock_used = t;
        }
        if !a.lock_due
            && a.lock_used.elapsed() < Duration::from_secs(u64::from(a.prefs.lock.after) * 60)
        {
            return;
        }
        // Unsaved or held text stays until it is on disk.
        if a.wins
            .iter()
            .any(|w| w.ui.get_locked() && (w.dirty || w.held))
        {
            return;
        }
    }
    shut_lock(app);
}

/// Forget the lock's keys; locked memos' windows hide their text.
fn shut_lock(app: &Shared) {
    let mut a = app.borrow_mut();
    a.store.vault.shut();
    a.lock_due = false;
    a.lock_ask = None;
    a.lock_new_after = false;
    for w in &a.wins {
        if !w.ui.get_locked() || w.ui.get_lock_stage() == 3 {
            continue;
        }
        w.ui.set_lock_ask(sealed_heading(&a, &w.path), "".into());
        w.ui.set_source("".into());
        w.ui.set_edit_line(-1);
        w.ui.set_lines(ModelRc::default());
        w.ui.set_src_lines(ModelRc::default());
        w.ui.set_read_only(true);
        w.ui.set_lock_can_cancel(false);
        w.ui.set_lock_stage(1);
    }
    a.list_stale = true;
    // Password boards cover again.
    a.board_stale = true;
}

/// A memo window's title: a locked memo's own only while titles are not
/// hidden (the window bar and the screen reader show it).
fn win_title(locked: bool, hide: bool, text: &str) -> String {
    if locked && hide {
        t("Locked memo").to_string()
    } else {
        glasslet_memo_core::names::title_of(text)
    }
}

/// The screen locked (the phone's screen went off): locked memos close
/// now, after their windows' text is saved (MEMO-LOCK-DESIGN §9.4).
fn screen_lock_check(app: &Shared) {
    let n = platform::screen_locks();
    let due = {
        let mut a = app.borrow_mut();
        if n == a.screen_locks {
            return;
        }
        a.screen_locks = n;
        a.prefs.lock.on_screen_lock && a.store.vault.is_open()
    };
    if due {
        hide_locked_now(app);
    }
}

/// Shut the lock now (a memo just locked, the … menu's "Hide locked memos",
/// F12, `glasslet-cli memo hide`, the screen lock): locked memos' windows
/// save their text, then hide it (MEMO-LOCK-DESIGN §9.6). Text held by an
/// outside change, or a recovery key on screen, keeps the lock open until
/// it is done; returns false then.
fn hide_locked_now(app: &Shared) -> bool {
    if !app.borrow().store.vault.is_open() {
        return true;
    }
    let dirty: Vec<usize> = app
        .borrow()
        .wins
        .iter()
        .enumerate()
        .filter(|(_, w)| w.ui.get_locked() && w.dirty)
        .map(|(i, _)| i)
        .collect();
    for i in dirty {
        save_win(app, i);
    }
    app.borrow_mut().lock_due = true;
    lock_if_idle(app);
    !app.borrow().store.vault.is_open()
}

/// "Hide locked memos" asked for: a note when the lock cannot shut yet.
fn hide_locked_asked(app: &Shared) {
    if hide_locked_now(app) {
        return;
    }
    let key = app.borrow().wins.iter().any(|w| w.ui.get_lock_stage() == 3);
    if !key {
        app.borrow_mut()
            .toast(t("Locked memos hide once their text is saved."), 1, "");
    }
}

/// The phone's own lock (fingerprint, PIN) opens the lock: its prompt now,
/// for window `id` hiding a locked memo.
fn bio_offer(app: &Shared, id: i32) {
    // Only a window that hides a locked memo (lock stage 1).
    let go = {
        let a = app.borrow();
        a.bio_on
            && a.bio_wait.is_none()
            && a.win(id)
                .is_some_and(|i| a.wins[i].ui.get_lock_stage() == 1)
    };
    if !go {
        return;
    }
    if platform::bio("open", t("Open locked memos")).is_none() {
        return;
    }
    app.borrow_mut().bio_wait = Some(("open", id));
    bio_poll(app);
}

/// Keep the open keys behind the phone's own lock (the setting turned on).
fn bio_save(app: &Shared) {
    let keys = {
        let a = app.borrow();
        if a.bio_wait.is_some() {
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
    app.borrow_mut().bio_wait = Some(("save", 0));
    bio_poll(app);
}

/// Wait for the phone's prompt to answer (LockBio.take).
fn bio_poll(app: &Shared) {
    let weak = Rc::downgrade(app);
    app.borrow().bio_timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(150),
        move || {
            let Some(app) = weak.upgrade() else { return };
            // A failed call ends the wait as a cancel would.
            let r = platform::bio("take", "").unwrap_or_else(|| "err:".into());
            if r.is_empty() {
                return;
            }
            app.borrow().bio_timer.stop();
            let wait = app.borrow_mut().bio_wait.take();
            bio_answer(&app, wait, &r);
        },
    );
}

fn bio_answer(app: &Shared, wait: Option<(&'static str, i32)>, r: &str) {
    use glasslet_memo_core::lock::Vault;
    let Some((what, id)) = wait else { return };
    if r == "gone" {
        app.borrow_mut().bio_on = false;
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
        app.borrow_mut().bio_on = on;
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
                a.lock_used = Instant::now();
                true
            }
            Err(_) => false,
        }
    };
    // Kept keys that open no locked memo (all were unlocked and the lock
    // set up anew): they go, and the password opens.
    if !opened {
        let _ = platform::bio("forget", "");
        app.borrow_mut().bio_on = false;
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
    let ask = app.borrow_mut().lock_ask.take();
    if let Some((wid, lock)) = ask {
        lock_do(app, wid, lock);
    }
    if let Some(ui) = ui {
        ready_to_type(&ui);
    }
}

fn set_bio_on_windows(app: &Shared) {
    let a = app.borrow();
    for w in &a.wins {
        w.ui.set_lock_bio(a.bio_on);
    }
}

/// Plain memos that came into a locked board (a sync, an older app):
/// locked now, while the lock is open.
fn lock_strays(app: &Shared) {
    let done = app.borrow_mut().store.lock_strays();
    if done.is_empty() {
        return;
    }
    let mut a = app.borrow_mut();
    for p in &done {
        if let Some(i) = a.win_of(p) {
            a.wins[i].ui.set_locked(true);
        }
    }
    a.list_stale = true;
    a.board_stale = true;
}

/// The list's password dialog: change a password (`change`), set a
/// board's own password (`lock:FOLDER`), or open a key for a board's
/// unlock or new memo, or the phone's lock (`unlock:`, `new:`, `bio:`).
fn ask_password(app: &Shared, what: &str) {
    // The dialog lives in the list: shown and in front (a board window
    // may cover it).
    show_list(app, false);
    let mut a = app.borrow_mut();
    a.pw_for = what.to_string();
    // Opened by the recovery key (the password forgotten) for one key: no
    // current password to ask, the new one is that key's. With more keys
    // open that way the current password picks the key.
    let by_rec = a
        .store
        .vault
        .keys()
        .iter()
        .filter(|k| a.store.vault.by_recovery(&k.id))
        .count();
    // A board's new password joins the recovery key, which only an open v2
    // key tells: one of the passwords in use first.
    let join = what.starts_with("lock:") && a.store.has_v2_key() && !a.store.vault.has_recovery();
    let (mode, ask_current, heading, note, go) = match what.split_once(':') {
        None => (1, by_rec != 1, "", "", ""),
        Some(("lock", _)) => (
            1,
            join,
            "Board password",
            if join {
                "Type one of your passwords first, then the board's own. Only it opens the board, and the recovery key."
            } else {
                "Only this password opens the board, and the recovery key. Memos you add to it lock with it."
            },
            "Lock",
        ),
        Some(("bio", _)) => (
            2,
            true,
            "",
            "Type the password once; then this phone's lock opens locked memos.",
            "",
        ),
        Some(("new", _)) => (
            2,
            true,
            "",
            "This board is locked: a new memo in it needs the lock open.",
            "",
        ),
        _ => (2, true, "", "Unlocking a board needs the lock open.", ""),
    };
    let tr = |s: &str| -> SharedString {
        if s.is_empty() {
            SharedString::default()
        } else {
            t(s).into()
        }
    };
    a.list.set_pw_mode(mode);
    a.list.set_pw_ask_current(ask_current);
    a.list.set_pw_heading(tr(heading));
    a.list.set_pw_note(tr(note));
    a.list.set_pw_go_label(tr(go));
    a.list.set_pw_error("".into());
    a.list.set_pw_busy(false);
    a.list.set_pw_open(true);
}

fn on_pw_answer(app: &Shared, what: &str, p0: &str, p1: &str, p2: &str) {
    let list = app.borrow().list.clone_strong();
    if what == "done" {
        // The new recovery key was seen: the lock may shut now.
        list.set_pw_recovery("".into());
        lock_if_idle(app);
        return;
    }
    if what == "cancel" {
        if !list.get_pw_busy() {
            list.set_pw_open(false);
            app.borrow_mut().pw_for.clear();
        }
        return;
    }
    let set = list.get_pw_mode() == 1;
    let err = if set && list.get_pw_ask_current() && p0.is_empty() {
        Some("Type the current password.")
    } else if set && p1.is_empty() || !set && p0.is_empty() {
        Some("Type a password.")
    } else if set && p1 != p2 {
        Some("The two passwords differ.")
    } else {
        None
    };
    if let Some(e) = err {
        list.set_pw_error(t(e).into());
        return;
    }
    list.set_pw_error("".into());
    list.set_pw_busy(true);
    let weak = Rc::downgrade(app);
    let (p0, p1) = (
        glasslet_memo_core::lock::Zeroizing::new(p0.to_string()),
        glasslet_memo_core::lock::Zeroizing::new(p1.to_string()),
    );
    // Argon2 takes a moment: the "Opening…" frame shows first.
    slint::Timer::single_shot(Duration::from_millis(40), move || {
        let Some(app) = weak.upgrade() else { return };
        pw_go(&app, &p0, &p1);
    });
}

/// The words for a lock error in the list's dialog.
fn pw_error_text(e: &glasslet_memo_core::lock::LockError) -> &'static str {
    use glasslet_memo_core::lock::LockError;
    match e {
        LockError::Wrong => "Wrong password.",
        LockError::NoRecovery => {
            "Open one of your locked memos first: a new password joins its recovery key."
        }
        LockError::NoKey => "No locked memo uses a password yet.",
        _ => "The locked memo could not be read.",
    }
}

fn pw_go(app: &Shared, current: &str, new: &str) {
    use glasslet_memo_core::lock::LockError;
    let list = app.borrow().list.clone_strong();
    // Taken now: a follow-up below may ask again (its own pw_for).
    let what = std::mem::take(&mut app.borrow_mut().pw_for);
    let board_new = what.strip_prefix("lock:").map(str::to_string);
    // The key the password is for: the one it opens, or (a change after
    // the recovery key) the key that key opened.
    let key: Result<Option<[u8; 16]>, LockError> = {
        let mut a = app.borrow_mut();
        let r = if board_new.is_some() {
            if list.get_pw_ask_current() {
                a.store.open_by_password(current).map(|_| None)
            } else {
                Ok(None)
            }
        } else if what == "change" && !list.get_pw_ask_current() {
            a.store
                .vault
                .keys()
                .into_iter()
                .find(|k| a.store.vault.by_recovery(&k.id))
                .map(|k| Some(k.id))
                .ok_or(LockError::Closed)
        } else {
            a.store.open_by_password(current).map(|k| Some(k.id))
        };
        if r.is_ok() {
            a.lock_used = Instant::now();
        }
        r
    };
    let key = match key {
        Ok(k) => k,
        Err(e) => {
            list.set_pw_busy(false);
            list.set_pw_error(t(pw_error_text(&e)).into());
            return;
        }
    };
    reveal_locked(app);
    refresh_boards(app);
    let new_rec = {
        let mut a = app.borrow_mut();
        !a.store.has_v2_key() && !a.store.vault.has_recovery()
    };
    if let Some(folder) = board_new {
        let name = folder.rsplit('/').next().unwrap_or(&folder).to_string();
        let r = app.borrow_mut().store.vault.new_key(new, &name, new_rec);
        list.set_pw_busy(false);
        match r {
            Ok(k) => {
                list.set_pw_open(false);
                if let Some(rec) = &k.recovery {
                    list.set_pw_recovery(rec.as_str().into());
                }
                board_lock_with(app, &folder, k.id);
            }
            Err(e) => list.set_pw_error(t(pw_error_text(&e)).into()),
        }
        return;
    }
    if what == "change" {
        let Some(id) = key else { return };
        let r = app.borrow_mut().store.change_password(&id, new, new_rec);
        list.set_pw_busy(false);
        let (k, n, failed) = match r {
            Ok(x) => x,
            Err(e) => {
                list.set_pw_error(
                    t(if matches!(e, LockError::NoRecovery) {
                        pw_error_text(&e)
                    } else {
                        "Could not change the password."
                    })
                    .into(),
                );
                return;
            }
        };
        list.set_pw_open(false);
        if let Some(rec) = &k.recovery {
            list.set_pw_recovery(rec.as_str().into());
        }
        let msg = if failed == 0 {
            tf("Password changed ({} locked memos).", &[&n.to_string()])
        } else {
            tf(
                "Password changed; {} memos still open with the old one. Change it again to retry.",
                &[&failed.to_string()],
            )
        };
        app.borrow_mut().toast(&msg, i32::from(failed != 0), "");
        return;
    }
    list.set_pw_busy(false);
    list.set_pw_open(false);
    lock_strays(app);
    match what.split_once(':') {
        Some(("unlock", f)) => board_lock(app, f, false),
        Some(("new", f)) => new_memo(app, None, Some(f)),
        Some(("bio", _)) => bio_save(app),
        _ => {}
    }
}

/// Lock a board with its own password (asked in the list), or unlock it
/// (MEMO-LOCK-KEYS §3): a password board needs its cover open first; an
/// old locked board asks for the password of its memos when shut.
fn board_lock(app: &Shared, folder: &str, on: bool) {
    if on {
        ask_password(app, &format!("lock:{folder}"));
        return;
    }
    let (covered, key) = {
        let mut a = app.borrow_mut();
        (a.store.board_shut(folder), a.store.board_key(folder))
    };
    if covered {
        open_board(app, folder, None);
        app.borrow_mut()
            .toast(t("Open the board with its password first."), 1, "");
        return;
    }
    let needs = {
        let a = app.borrow();
        key.is_none()
            && a.store
                .memos
                .iter()
                .any(|m| m.board() == folder && m.locked && !a.store.vault.opens(&m.text))
    };
    if needs {
        ask_password(app, &format!("unlock:{folder}"));
        return;
    }
    save_board_wins(app, folder);
    let r = {
        let mut a = app.borrow_mut();
        a.lock_used = Instant::now();
        a.list_stale = true;
        a.board_stale = true;
        a.store.lock_board(folder, false)
    };
    board_wins_locked(app, folder);
    let failed = r.is_err();
    app.borrow_mut().toast(
        t(if failed {
            "Could not unlock the board."
        } else {
            "Board unlocked: its memos are plain again."
        }),
        i32::from(failed),
        "",
    );
    refresh_boards(app);
}

/// Make `folder` a password board of the open key `key`, then hide.
fn board_lock_with(app: &Shared, folder: &str, key: [u8; 16]) {
    save_board_wins(app, folder);
    let r = {
        let mut a = app.borrow_mut();
        a.lock_used = Instant::now();
        a.list_stale = true;
        a.board_stale = true;
        a.store.lock_board_with(folder, key)
    };
    board_wins_locked(app, folder);
    let (msg, bad) = match r {
        Ok((_, 0)) => (t("Board locked with its own password.").to_string(), false),
        Ok((_, left)) => (
            tf(
                "Board locked with its own password; {} memos of other passwords stay as they are.",
                &[&left.to_string()],
            ),
            true,
        ),
        Err(_) => (t("Could not lock the board.").to_string(), true),
    };
    app.borrow_mut().toast(&msg, i32::from(bad), "");
    // Also after a partial failure: the memos it did lock hide.
    hide_locked_now(app);
    refresh_boards(app);
}

/// Unsaved text of a board's windows goes in first (as it is now).
fn save_board_wins(app: &Shared, folder: &str) {
    let dirty: Vec<usize> = app
        .borrow()
        .wins
        .iter()
        .enumerate()
        .filter(|(_, w)| w.dirty && glasslet_memo_core::store::parent_of(&w.path) == folder)
        .map(|(i, _)| i)
        .collect();
    for i in dirty {
        save_win(app, i);
    }
}

/// The board's open windows show their memos' state.
fn board_wins_locked(app: &Shared, folder: &str) {
    let a = app.borrow();
    for w in &a.wins {
        if glasslet_memo_core::store::parent_of(&w.path) == folder {
            w.ui.set_locked(a.store.get(&w.path).is_some_and(|m| m.locked));
        }
    }
}

/// A password board's cover answered: open its key (password or the
/// recovery key), then its memos show.
fn on_board_lock_answer(app: &Shared, bid: i32, what: &str, secret: &str) {
    let Some(bi) = app.borrow().bw(bid) else {
        return;
    };
    let ui = app.borrow().boards[bi].ui.clone_strong();
    ui.set_board_lock_error("".into());
    if what != "open" && what != "recovery" {
        return;
    }
    let back = ui.get_board_lock_stage();
    ui.set_board_lock_stage(4);
    let weak = Rc::downgrade(app);
    let what = what.to_string();
    let secret = glasslet_memo_core::lock::Zeroizing::new(secret.to_string());
    // Argon2 takes a moment: the "Opening…" frame shows first.
    slint::Timer::single_shot(Duration::from_millis(40), move || {
        let Some(app) = weak.upgrade() else { return };
        board_open(&app, bid, &what, &secret, back);
    });
}

fn board_open(app: &Shared, bid: i32, what: &str, secret: &str, back: i32) {
    use glasslet_memo_core::lock::LockError;
    let Some(bi) = app.borrow().bw(bid) else {
        return;
    };
    let (ui, folder) = {
        let a = app.borrow();
        (a.boards[bi].ui.clone_strong(), a.boards[bi].folder.clone())
    };
    let r = {
        let mut a = app.borrow_mut();
        let r = if what == "open" {
            a.store.open_board(&folder, secret)
        } else {
            a.store.open_board_by_recovery(&folder, secret)
        };
        if r.is_ok() {
            a.lock_used = Instant::now();
        }
        r
    };
    if let Err(e) = r {
        ui.set_board_lock_stage(back);
        ui.set_board_lock_error(
            t(match e {
                LockError::Wrong if what == "recovery" => "That recovery key does not open it.",
                LockError::Wrong => "Wrong password.",
                _ => "The locked board could not be read.",
            })
            .into(),
        );
        ui.set_board_lock_focus(ui.get_board_lock_focus() + 1);
        return;
    }
    ui.set_board_lock_stage(0);
    reveal_locked(app);
    lock_strays(app);
    refresh_boards(app);
    // The cover's field is gone: the board takes the keys (F12, F1…).
    ui.invoke_focus_keys();
}

/// The phone's share sheet with a memo: its title and md text, or (`file`)
/// a .md file named after its title (MEMO-SHARE-PLAN).
fn share_path(app: &Shared, path: &str, file: bool) {
    let opened = app.borrow_mut().shown_text(path);
    let text = match opened {
        Some((t, false)) => t,
        Some((_, true)) => {
            if !app.borrow().list.window().is_visible() {
                show_list(app, false);
            }
            app.borrow_mut()
                .toast(t("Open the lock first: this memo is locked."), 1, "");
            return;
        }
        None => String::new(),
    };
    let name = glasslet_memo_core::names::title_of(&text);
    let name = if name.is_empty() {
        t("Untitled").to_string()
    } else {
        name
    };
    let shared = if file {
        let stem = glasslet_memo_core::names::stem_from_title(&name, t("Untitled"));
        crate::platform::share_file(&name, &format!("{stem}.md"), &text)
    } else {
        crate::platform::share(&name, &text)
    };
    if !shared {
        // Toasts show in the list.
        if !app.borrow().list.window().is_visible() {
            show_list(app, false);
        }
        app.borrow_mut()
            .toast(t("Could not share this memo."), 1, "");
    }
}

/// Where a memo can go (a board is a folder, a basket of its own): the
/// desktop (the data folder's top) unless it is there, and every board
/// but its own.
fn baskets(a: &App, path: &str) -> Vec<MenuEntry> {
    let here = glasslet_memo_core::store::parent_of(path);
    let mut out = Vec::new();
    if !here.is_empty() {
        out.push(MenuEntry {
            id: "board:".into(),
            label: t(if platform::MOBILE { "Memos" } else { "Desktop" }).into(),
            ..Default::default()
        });
    }
    for b in a
        .store
        .boards
        .iter()
        .filter(|b| !b.is_empty() && b.as_str() != here)
    {
        out.push(MenuEntry {
            id: format!("board:{b}").into(),
            label: b.replace('/', " › ").into(),
            ..Default::default()
        });
    }
    out
}

/// What a memo window offers for moving, kept in step with the folders.
fn set_baskets(a: &App, i: usize) {
    let w = &a.wins[i];
    w.ui.set_baskets(ModelRc::new(VecModel::from(baskets(a, &w.path))));
    w.ui.set_in_board(!glasslet_memo_core::store::parent_of(&w.path).is_empty());
}

/// Move a memo window's memo to another place (docs/MEMO-BOARD.md): the
/// file moves to that folder, at a free place there with its size kept. On
/// the open board it shows at once; to another board it goes with that board
/// (boards open from the memo list only); to the desktop, the window stays
/// where it is on screen.
fn move_to_basket(app: &Shared, id: i32, folder: &str) {
    move_to_basket_at(app, id, folder, None);
}

/// [`move_to_basket`], to a board at `at` (board-relative logical pixels)
/// instead of a free place: where it was dropped.
fn move_to_basket_at(app: &Shared, id: i32, folder: &str, at: Option<(f64, f64)>) {
    let i = app.borrow().win(id);
    let Some(i) = i else { return };
    // A frame leaving its board: where it stands on screen now (physical),
    // read before saving puts frames back at their cards.
    let from_board = frame_on_screen(&app.borrow(), id);
    let size = app.borrow().wins[i].ui.size();
    save_and_name(app, i);
    remember_geometry(app);
    let (path, ui) = {
        let a = app.borrow();
        (a.wins[i].path.clone(), a.wins[i].ui.clone_strong())
    };
    let spot = (!folder.is_empty())
        .then(|| at.unwrap_or_else(|| app.borrow_mut().store.board_mut(folder).free_spot(4)));
    let r = app.borrow_mut().store.move_to(&path, folder);
    let Ok(new) = r else {
        app.borrow_mut().toast(t("Could not move the memo."), 1, "");
        return;
    };
    if let Some((x, y)) = spot {
        let _ = app.borrow_mut().store.update_card(&new, |c| {
            c.x = x;
            c.y = y;
            c.w = f64::from(size.0).round();
            c.h = f64::from(size.1).round();
        });
    }
    {
        let mut a = app.borrow_mut();
        a.prefs.rename(&path, &new);
        remind::moved(&path, &new);
        a.prefs.memos.entry(new.clone()).or_default().state = WinState::Float;
        a.save_prefs();
        a.wins[i].path.clone_from(&new);
        // Into a locked board: locked now (the lock shuts its window too).
        let locked = a.store.get(&new).is_some_and(|m| m.locked);
        a.wins[i].ui.set_locked(locked);
        set_baskets(&a, i);
        a.list_stale = true;
        a.board_stale = true;
    }
    if folder.is_empty() {
        // Out of its board: a desktop memo where it stood, its pin over
        // every app again. A frame becomes a window there.
        if let Some((x, y, w, h)) = from_board {
            let mut a = app.borrow_mut();
            let e = a.prefs.memos.entry(new.clone()).or_default();
            e.pos = Some((x, y));
            e.size = Some((w, h));
            // An older monitor place would win over this one.
            e.monitor = None;
            a.save_prefs();
        }
        place_board_memos(app);
        open_memo(app, &new, true);
        remember_geometry(app);
    } else {
        // Into a board: it shows there when that board is open (boards
        // open from the memo list only, 기현님); else it goes with it.
        let open = app.borrow().shown_board(folder).is_some();
        if open {
            if let Some(m) = ui.memo_window() {
                apply_on_top(m.window(), false);
            }
            place_board_memos(app);
            raise_board_memos(app, Some(&new));
        } else {
            if ui.memo_window().is_none() {
                close_win(app, id);
            }
            let _ = ui.hide();
            let label = folder.replace('/', " › ");
            app.borrow_mut().toast(&tf("Moved to {}", &[&label]), 0, "");
            // A phone: the memo leaves the screen, the list comes back.
            if platform::MOBILE {
                show_list(app, false);
            }
        }
    }
}

/// A new memo: beside `from` (same tint and place), as Sticky Notes does.
/// In a board's folder it opens on that board, at a free place.
fn new_memo(app: &Shared, from: Option<&str>, folder: Option<&str>) {
    let place = folder
        .map(str::to_string)
        .or_else(|| from.map(|p| glasslet_memo_core::store::parent_of(p).to_string()))
        .unwrap_or_default();
    // A password board opens on its own cover.
    let covered = app.borrow_mut().store.board_shut(&place);
    if covered {
        open_board(app, &place, None);
        return;
    }
    let shut = {
        let mut a = app.borrow_mut();
        !a.store.vault.is_open() && a.store.board_locked(&place)
    };
    if shut {
        ask_password(app, &format!("new:{place}"));
        return;
    }
    make_memo(app, from, folder, "");
}

/// Something handed in (a share, `--new`, `--import`): a new memo on the
/// desktop (the list's top on a phone), opened; or why it was not taken.
fn take_in(app: &Shared, i: &glasslet_memo_core::share::Incoming) {
    match i.memo() {
        Ok(text) => make_memo(app, None, None, &text),
        Err(r) => {
            // Toasts show in the list: bring it up to say why.
            if !app.borrow().list.window().is_visible() {
                show_list(app, false);
            }
            app.borrow_mut().toast(t(r.message()), 1, "");
        }
    }
}

fn make_memo(app: &Shared, from: Option<&str>, folder: Option<&str>, text: &str) {
    let (folder, tint) = {
        let mut a = app.borrow_mut();
        let folder = folder
            .map(str::to_string)
            .or_else(|| from.map(|p| glasslet_memo_core::store::parent_of(p).to_string()))
            .unwrap_or_default();
        let tint = from.map_or_else(
            || glasslet_memo_core::DEFAULT_TINT.to_string(),
            |p| a.card_tint(p),
        );
        (folder, tint)
    };
    let place = from
        .and_then(|p| app.borrow().win_of(p))
        .map(|i| app.borrow().wins[i].ui.clone_strong());
    let created = {
        let mut a = app.borrow_mut();
        let (x, y) = a.store.board_mut(&folder).free_spot(4);
        let mut card = Card::new(x, y, &tint);
        card.z = a.store.board_mut(&folder).top_z() + 1;
        // On a board the card is the window's place and size.
        if !folder.is_empty() {
            card.w = 260.0;
            card.h = 260.0;
        }
        let fallback = t("Untitled").to_string();
        a.store.create(&folder, text, &fallback, Some(card))
    };
    let Ok(path) = created else {
        app.borrow_mut().toast(t("Could not make a memo."), 1, "");
        return;
    };
    // On the desktop: right of the memo it came from, else below it.
    let pos = place.filter(|_| folder.is_empty()).and_then(|w| {
        let w = w.memo_window()?;
        let (x, y, ww, wh) = drag::outer_rect(w.window())?;
        let (mx, my, mw, mh) = drag::monitor_at(w.window(), x, y)?;
        let gap = to_int::<i32>(12.0 * crate::platform::native::scale_factor(w.window()));
        if x + to_int::<i32>(ww) * 2 + gap <= mx + to_int::<i32>(mw) {
            Some((x + to_int::<i32>(ww) + gap, y))
        } else if y + to_int::<i32>(wh) * 2 + gap <= my + to_int::<i32>(mh) {
            Some((x, y + to_int::<i32>(wh) + gap))
        } else {
            Some((x + 3 * gap, y + 3 * gap))
        }
    });
    {
        let mut a = app.borrow_mut();
        let (size, alpha) = from
            .and_then(|p| a.prefs.memos.get(p))
            .map_or((None, None), |m| (m.size, m.alpha));
        a.prefs.memos.insert(
            path.clone(),
            MemoPrefs {
                state: WinState::Float,
                pos,
                size,
                on_top: false,
                monitor: None,
                alpha,
            },
        );
        a.save_prefs();
    }
    open_memo(app, &path, true);
}

// ---------------------------------------------------------------- the list

pub(crate) fn show_list(app: &Shared, search: bool) {
    refresh_list(app);
    let (ui, pos, first) = {
        let a = app.borrow();
        (
            a.list.clone_strong(),
            a.prefs.list.pos,
            !a.list.window().is_visible() || platform::MOBILE,
        )
    };
    if first {
        if !app.borrow().prefs.list_open {
            let mut a = app.borrow_mut();
            a.prefs.list_open = true;
            a.save_prefs();
        }
        crate::platform::window::restore_place(ui.window(), pos, None);
        let _ = ui.show();
        when_ready(&ui, move |ui| {
            crate::platform::window::restore_place(ui.window(), pos, None);
            ui.set_app_resize(drag::app_resizes(ui.window()));
            after_show(ui);
        });
    }
    bring_to_front(ui.window());
    if search {
        ui.invoke_focus_search();
    } else {
        ui.invoke_focus_keys();
    }
}

fn refresh_list(app: &Shared) {
    let mut a = app.borrow_mut();
    a.list_stale = false;
    let query = a.list.get_query().to_string();
    let mut items = Vec::new();
    let mut paths = Vec::new();
    let memos: Vec<(String, String, u64, bool, String)> = a
        .store
        .memos
        .iter()
        .map(|m| {
            (
                m.path.clone(),
                // A locked memo: its title and a word, never its text.
                if m.locked {
                    let title = m.title();
                    let title = if title.is_empty() {
                        t("Locked memo").to_string()
                    } else {
                        title
                    };
                    format!("{title}\n{}", t("Locked"))
                } else {
                    m.text.clone()
                },
                m.modified,
                m.conflict,
                m.board().to_string(),
            )
        })
        .collect();
    let mut found: HashMap<String, search::Found> = HashMap::new();
    let mut order: Vec<usize> = (0..memos.len()).collect();
    if query.trim().is_empty() {
        // Grouped by board, the root's first, each newest first.
        let boards = a.store.boards.clone();
        order.sort_by_key(|&k| {
            (
                boards
                    .iter()
                    .position(|b| *b == memos[k].4)
                    .unwrap_or(usize::MAX),
                k,
            )
        });
    } else {
        let mut hits = Vec::new();
        for (k, (path, ..)) in memos.iter().enumerate() {
            if let Some(f) = a
                .prepared(path)
                .and_then(|p| search::find_prepared(p, &query))
            {
                hits.push((k, f));
            }
        }
        hits.sort_by(|x, y| y.1.score.cmp(&x.1.score).then(x.0.cmp(&y.0)));
        order = hits.iter().map(|h| h.0).collect();
        for (k, f) in hits {
            found.insert(memos[k].0.clone(), f);
        }
    }
    // Picks of memos that are gone (deleted, moved) drop.
    let alive: std::collections::HashSet<String> = memos.iter().map(|m| m.0.clone()).collect();
    a.selected.retain(|p| alive.contains(p));
    let grouped = query.trim().is_empty() && a.store.boards.len() > 1;
    // A phone: in a board, its memos only; on top, a board is one row to enter.
    let sub = a.list_board.clone();
    if let Some(b) = &sub {
        order.retain(|&k| memos[k].4 == *b);
    }
    let grouped = grouped && sub.is_none();
    let mut last_board: Option<String> = None;
    let fallback = t("Untitled").to_string();
    for k in order {
        let (path, text, modified, conflict, board) = &memos[k];
        if grouped && last_board.as_deref() != Some(board.as_str()) {
            // A phone has no desktop: its loose memos are just memos.
            let name = if board.is_empty() {
                t(if platform::MOBILE { "Memos" } else { "Desktop" }).to_string()
            } else {
                board.replace('/', " › ")
            };
            // A board's heading opens it (its path says which); `date`
            // carries the place for folding.
            let head = if board.is_empty() {
                String::new()
            } else {
                format!("board:{board}")
            };
            let folded = a.prefs.list_folded.contains(board);
            // A phone's board row says how many memos are inside.
            let name = if platform::MOBILE && !board.is_empty() {
                format!(
                    "{} · {}",
                    name,
                    memos.iter().filter(|m| m.4 == *board).count()
                )
            } else {
                name
            };
            items.push(ListItem {
                kind: 1,
                plain: name.to_uppercase().into(),
                path: head.into(),
                date: board.clone().into(),
                folded,
                ..Default::default()
            });
            paths.push(String::new());
            last_board = Some(board.clone());
        }
        // A folded place shows its heading only (a phone's boards always:
        // their memos are a level down).
        if grouped
            && (a.prefs.list_folded.contains(board) || (platform::MOBILE && !board.is_empty()))
        {
            continue;
        }
        let ranges = found
            .get(path)
            .map(|f| f.ranges.clone())
            .unwrap_or_default();
        let (ts, ss) = view::excerpt(text, &ranges);
        let title_plain = if ts.is_empty() {
            fallback.clone()
        } else {
            text[ts.clone()].to_string()
        };
        let title = if ts.is_empty() {
            slint::StyledText::from_plain_text(&fallback)
        } else {
            view::marked(&text[ts.clone()], &view::ranges_in(&ranges, &ts))
        };
        // A search shows the words as typed, with the hits; else the md signs go.
        let snippet = if ranges.is_empty() {
            slint::StyledText::from_plain_text(&md::plain(&text[ss.clone()]))
        } else {
            view::marked(&text[ss.clone()], &view::ranges_in(&ranges, &ss))
        };
        // Shown in its place, or hidden (the heading says which place).
        let state = if a
            .prefs
            .memos
            .get(path)
            .is_some_and(|m| m.state == WinState::Hidden)
        {
            2
        } else {
            0
        };
        let tint_name = a.card_tint(path);
        items.push(ListItem {
            kind: 0,
            path: path.clone().into(),
            title,
            plain: title_plain.into(),
            snippet,
            date: view::when(*modified).into(),
            tint: a.tint_of(&tint_name),
            state,
            conflict: *conflict,
            locked: a.store.get(path).is_some_and(|m| m.locked),
            selected: a.selected.contains(path),
            folded: false,
        });
        paths.push(path.clone());
    }
    // Boards with no memos yet still show, each its own place.
    if grouped {
        let empty: Vec<String> = a
            .store
            .boards
            .iter()
            .filter(|b| !b.is_empty() && !a.store.memos.iter().any(|m| m.board() == b.as_str()))
            .cloned()
            .collect();
        for b in empty {
            let folded = a.prefs.list_folded.contains(&b);
            items.push(ListItem {
                kind: 1,
                plain: b.replace('/', " › ").to_uppercase().into(),
                path: format!("board:{b}").into(),
                date: b.clone().into(),
                folded,
                ..Default::default()
            });
            paths.push(String::new());
        }
    }
    // In a phone's board, its memos are the ones counted.
    let n = match &sub {
        Some(b) => a
            .store
            .memos
            .iter()
            .filter(|m| m.board() == b.as_str())
            .count(),
        None => a.store.memos.len(),
    };
    a.list.set_count(
        if query.trim().is_empty() {
            n.to_string()
        } else {
            format!("{} / {n}", found.len())
        }
        .into(),
    );
    a.list_model.set_vec(items);
    let cur = a.list.get_current();
    if cur >= to_int::<i32>(paths.len()) {
        a.list.set_current(-1);
    }
    a.list_paths = paths;
    // Open memo windows that match glow; their basket lists follow the folders.
    for w in &a.wins {
        w.ui.set_glow(!query.trim().is_empty() && found.contains_key(&w.path));
    }
    for i in 0..a.wins.len() {
        set_baskets(&a, i);
    }
}

fn list_menu(app: &Shared, x: f32, y: f32) {
    let a = app.borrow();
    let e = |id: &str, label: &str, caption: &str| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        caption: caption.into(),
        danger: id.starts_with("delete"),
        ..Default::default()
    };
    let sep = MenuEntry {
        separator: true,
        ..Default::default()
    };
    let mut items = vec![
        e("new", "New memo", "Ctrl+N"),
        e("new-board", "New board", ""),
        e("board", "Board view", ""),
        sep.clone(),
        e("show-all", "Show all memos", ""),
        e("hide-all", "Hide all memos", ""),
        sep,
        e("trash", "Trash", ""),
        e("settings", "Settings", ""),
        e("help", "Help", "F1"),
    ];
    // Memo windows to show or hide, and the board window, are desktop things.
    if platform::MOBILE {
        items.retain(|e| !matches!(e.id.as_str(), "show-all" | "hide-all" | "board"));
        items.dedup_by(|a, b| a.separator && b.separator);
    }
    a.list
        .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
    a.list.set_popup_x(x);
    a.list.set_popup_y(y);
    a.list.set_popup_open(true);
    drop(a);
    app.borrow_mut().popup_target = "menu".into();
}

/// Show the picks on the rows (in place: a row being double-clicked stays).
fn show_picks(a: &App) {
    for i in 0..a.list_model.row_count() {
        if let Some(mut r) = a.list_model.row_data(i) {
            let on = r.kind == 0 && a.selected.contains(r.path.as_str());
            if r.selected != on {
                r.selected = on;
                a.list_model.set_row_data(i, r);
            }
        }
    }
}

/// A row pressed: it alone is picked; Ctrl adds or removes it; Shift picks
/// every memo from the last pick to it.
fn list_pick(app: &Shared, i: usize, ctrl: bool, shift: bool) {
    let mut a = app.borrow_mut();
    let paths = a.list_paths.clone();
    let Some(p) = paths.get(i).filter(|p| !p.is_empty()).cloned() else {
        return;
    };
    match (shift, a.sel_anchor) {
        (true, Some(from)) => {
            if !ctrl {
                a.selected.clear();
            }
            let (lo, hi) = (from.min(i), from.max(i));
            for q in paths[lo..=hi.min(paths.len() - 1)]
                .iter()
                .filter(|q| !q.is_empty())
            {
                a.selected.insert(q.clone());
            }
        }
        _ if ctrl => {
            if !a.selected.remove(&p) {
                a.selected.insert(p);
            }
            a.sel_anchor = Some(i);
        }
        _ => {
            a.selected.clear();
            a.selected.insert(p);
            a.sel_anchor = Some(i);
        }
    }
    show_picks(&a);
}

/// The picked memos in list order (or `path` alone when it is not picked).
fn picked(a: &App, path: &str) -> Vec<String> {
    if !a.selected.contains(path) {
        return vec![path.to_string()];
    }
    a.list_paths
        .iter()
        .filter(|p| a.selected.contains(*p))
        .cloned()
        .collect()
}

/// Delete several memos at once: one toast, one Undo for all.
fn delete_many(app: &Shared, paths: &[String]) {
    if paths.len() == 1 {
        delete_path(app, &paths[0]);
        return;
    }
    let mut done = 0;
    for p in paths {
        // An open window saves what is typed (that is what goes to the
        // trash and what Undo brings back), then closes.
        let open = app.borrow().win_of(p);
        if let Some(i) = open {
            let held = app.borrow().wins[i].held;
            save_win_as(app, i, held, false);
            let id = app.borrow().wins[i].id;
            close_win(app, id);
        }
        let r = app.borrow_mut().store.trash(p);
        if let Ok(tr) = r {
            let mut a = app.borrow_mut();
            a.undo.push(tr);
            done += 1;
        }
    }
    let mut a = app.borrow_mut();
    a.undo_groups.push(done);
    a.selected.clear();
    a.save_prefs();
    a.toast(
        &tf("Moved {} memos to the trash", &[&done.to_string()]),
        2,
        "undo",
    );
    a.list_stale = true;
    a.board_stale = true;
}

fn item_menu(app: &Shared, path: &str, x: f32, y: f32) {
    let show = |a: &App, items: Vec<MenuEntry>, target: &str| {
        a.list
            .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
        a.list.set_popup_x(x + 220.0);
        a.list.set_popup_y(y);
        a.list.set_popup_open(true);
        target.to_string()
    };
    let e = |id: &str, label: &str| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        danger: id == "purge",
        ..Default::default()
    };
    // A board's row (a right press; a phone's long press).
    if let Some(folder) = path.strip_prefix("board:") {
        let mut items = vec![
            e("board-open", "Open"),
            e("board-new", "New memo"),
            e("board-rename", "Rename board"),
            if app.borrow_mut().store.board_locked(folder) {
                e("board-unlock", "Unlock board")
            } else {
                e("board-lock", "Lock board")
            },
            MenuEntry {
                separator: true,
                ..Default::default()
            },
        ];
        items.push(MenuEntry {
            id: "board-delete".into(),
            label: t("Delete board").into(),
            danger: true,
            ..Default::default()
        });
        let target = show(&app.borrow(), items, &format!("board:{folder}"));
        app.borrow_mut().popup_target = target;
        return;
    }
    // The empty part of the list: what the ≡ menu starts with.
    if path.is_empty() {
        let mut items = vec![
            e("new", "New memo"),
            e("new-board", "New board"),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("show-all", "Show all memos"),
            e("hide-all", "Hide all memos"),
        ];
        if platform::MOBILE {
            items.truncate(2);
        }
        let target = show(&app.borrow(), items, "menu");
        app.borrow_mut().popup_target = target;
        return;
    }
    if path.starts_with("trash:") {
        let items = vec![
            e("restore", "Restore"),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("purge", "Delete for good"),
        ];
        let target = show(&app.borrow(), items, path);
        app.borrow_mut().popup_target = target;
        return;
    }
    // A right press on a memo that is not picked picks it alone.
    if !app.borrow().selected.contains(path) {
        let i = app.borrow().list_paths.iter().position(|p| p == path);
        if let Some(i) = i {
            list_pick(app, i, false, false);
        }
    }
    let n = picked(&app.borrow(), path).len();
    if n > 1 {
        let mut a = app.borrow_mut();
        let e = |id: &str, label: String| MenuEntry {
            id: id.into(),
            label: label.into(),
            caption: SharedString::default(),
            danger: id.starts_with("delete"),
            ..Default::default()
        };
        let items = vec![
            e("open-picked", tf("Open {} memos", &[&n.to_string()])),
            e("hide-picked", tf("Hide {} memos", &[&n.to_string()])),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("select-all", t("Select all").into()),
            e("unselect", t("Clear the selection").into()),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("delete-picked", tf("Delete {} memos", &[&n.to_string()])),
        ];
        a.list
            .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
        a.list.set_popup_x(x + 220.0);
        a.list.set_popup_y(y);
        a.list.set_popup_open(true);
        a.popup_target = path.into();
        return;
    }
    let mut a = app.borrow_mut();
    let e = |id: &str, label: &str| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        caption: SharedString::default(),
        danger: id.starts_with("delete"),
        ..Default::default()
    };
    let floating = a
        .prefs
        .memos
        .get(path)
        .is_some_and(|m| m.state == WinState::Float);
    let mut items = vec![e("open", "Open")];
    if floating {
        items.push(e("hide", "Hide"));
    }
    if !glasslet_memo_core::store::parent_of(path).is_empty() {
        items.push(e("on-board", "Show on the board"));
    }
    // Into another basket: the desktop or a board.
    for b in baskets(&a, path) {
        let folder = b.id.strip_prefix("board:").unwrap_or("").to_string();
        items.push(MenuEntry {
            id: format!("move:{folder}").into(),
            label: tf("Move to {}", &[&b.label]).into(),
            caption: SharedString::default(),
            ..Default::default()
        });
    }
    items.push(MenuEntry {
        separator: true,
        ..Default::default()
    });
    items.push(e("select-all", "Select all"));
    items.push(MenuEntry {
        separator: true,
        ..Default::default()
    });
    items.push(e("delete", "Delete"));
    // A phone shows one memo at a time: no hiding, no board window, no
    // picking several to open or hide.
    if platform::MOBILE {
        items.retain(|e| !matches!(e.id.as_str(), "hide" | "on-board" | "select-all"));
        items.dedup_by(|a, b| a.separator && b.separator);
        // The phone's share sheet, after Open.
        items.insert(1, e("share", "Share"));
        items.insert(2, e("share-file", "Share as a file"));
    }
    a.list
        .set_popup_items(ModelRc::new(VecModel::from(with_keys(items))));
    a.list.set_popup_x(x + 220.0);
    a.list.set_popup_y(y);
    a.list.set_popup_open(true);
    a.popup_target = path.into();
}

fn list_popup(app: &Shared, id: &str) {
    let target = app.borrow().popup_target.clone();
    if let Some(folder) = target.strip_prefix("board:") {
        match id {
            "board-open" if platform::MOBILE => enter_board(app, folder),
            "board-open" => open_board(app, folder, None),
            "board-new" => new_memo(app, None, Some(folder)),
            "board-rename" if platform::MOBILE => {
                enter_board(app, folder);
                app.borrow().list.invoke_start_rename_sub();
            }
            "board-rename" => {
                open_board(app, folder, None);
                let b = app
                    .borrow()
                    .boards
                    .iter()
                    .find(|b| b.folder == folder)
                    .map(|b| b.ui.clone_strong());
                if let Some(b) = b {
                    b.invoke_start_rename();
                }
            }
            "board-delete" => ask_delete_board(app, folder, -1),
            "board-lock" => board_lock(app, folder, true),
            "board-unlock" => board_lock(app, folder, false),
            _ => {}
        }
        return;
    }
    if let Some(p) = target.strip_prefix("trash:") {
        trash_action(app, id, p);
        return;
    }
    if target == "menu" {
        match id {
            "new" => new_memo(app, None, None),
            "new-board" => {
                let r = app
                    .borrow_mut()
                    .store
                    .new_board("", t("New board"), t("Board"));
                match r {
                    Ok(b) => {
                        open_board(app, &b, None);
                        // A phone opens no board window: the list shows the new board.
                        if platform::MOBILE {
                            app.borrow_mut().list_stale = true;
                            refresh_list(app);
                        }
                    }
                    Err(_) => app.borrow_mut().toast(t("Could not make a board."), 1, ""),
                }
            }
            "board" => {
                let f = app
                    .borrow()
                    .store
                    .boards
                    .iter()
                    .find(|b| !b.is_empty())
                    .cloned();
                if let Some(f) = f {
                    open_board(app, &f, None);
                }
            }
            "show-all" => {
                let paths: Vec<String> = app
                    .borrow()
                    .store
                    .memos
                    .iter()
                    .map(|m| m.path.clone())
                    .filter(|p| {
                        app.borrow()
                            .prefs
                            .memos
                            .get(p)
                            .is_some_and(|m| m.state == WinState::Hidden)
                    })
                    .collect();
                for p in paths {
                    open_memo(app, &p, false);
                }
            }
            "hide-all" => {
                let ids: Vec<i32> = app
                    .borrow()
                    .wins
                    .iter()
                    .filter(|w| w.ui.is_visible())
                    .map(|w| w.id)
                    .collect();
                for id in ids {
                    hide_memo(app, id);
                }
            }
            "trash" => show_page(app, "trash"),
            "settings" => show_page(app, "settings"),
            "help" => show_page(app, "help"),
            "about" => show_page(app, "about"),
            "tips" => tips_act(app, "tips"),
            _ => {}
        }
        return;
    }
    match id {
        "open-picked" => {
            for p in picked(&app.borrow(), &target) {
                open_memo(app, &p, false);
            }
        }
        "hide-picked" => {
            let ids: Vec<i32> = picked(&app.borrow(), &target)
                .iter()
                .filter_map(|p| app.borrow().win_of(p).map(|i| app.borrow().wins[i].id))
                .collect();
            for id in ids {
                hide_memo(app, id);
            }
        }
        "delete-picked" => {
            let ps = picked(&app.borrow(), &target);
            delete_many(app, &ps);
        }
        "select-all" => {
            list_key(app, "select-all");
        }
        "unselect" => {
            list_key(app, "unselect");
        }
        "open" => open_memo(app, &target, true),
        "hide" => {
            let w = app
                .borrow()
                .win_of(&target)
                .map(|i| app.borrow().wins[i].id);
            if let Some(w) = w {
                hide_memo(app, w);
            }
        }
        "on-board" => {
            let folder = glasslet_memo_core::store::parent_of(&target).to_string();
            open_board(app, &folder, Some(&target));
        }
        "delete" => delete_path(app, &target),
        "share" => share_path(app, &target, false),
        "share-file" => share_path(app, &target, true),
        _ => {
            if let Some(folder) = id.strip_prefix("move:") {
                let open = app
                    .borrow()
                    .win_of(&target)
                    .map(|i| app.borrow().wins[i].id);
                match open {
                    Some(w) => move_to_basket(app, w, folder),
                    None => move_memo(app, &target, folder),
                }
            }
        }
    }
}

fn move_memo(app: &Shared, path: &str, folder: &str) {
    let open = app.borrow().win_of(path);
    if let Some(i) = open {
        save_win(app, i);
    }
    let r = app.borrow_mut().store.move_to(path, folder);
    match r {
        Ok(new) => {
            let mut a = app.borrow_mut();
            a.prefs.rename(path, &new);
            remind::moved(path, &new);
            let shown = a
                .prefs
                .memos
                .get(&new)
                .is_none_or(|m| m.state == WinState::Float);
            let locked = a.store.get(&new).is_some_and(|m| m.locked);
            if let Some(i) = a.win_of(path) {
                a.wins[i].path.clone_from(&new);
                a.wins[i].ui.set_locked(locked);
                let _ = a.wins[i].ui.hide();
            }
            a.save_prefs();
            a.list_stale = true;
            a.board_stale = true;
            drop(a);
            // A shown memo shows in its new place (a board only while it is open).
            if shown && folder.is_empty() {
                open_memo(app, &new, true);
            } else {
                place_board_memos(app);
            }
        }
        Err(_) => app.borrow_mut().toast(t("Could not move the memo."), 1, ""),
    }
}

/// Delete from the list or board (whether or not its window is open).
fn delete_path(app: &Shared, path: &str) {
    let open = app.borrow().win_of(path).map(|i| app.borrow().wins[i].id);
    if let Some(id) = open {
        delete_memo(app, id);
        return;
    }
    let label = memo_label(&app.borrow(), path);
    let r = app.borrow_mut().store.trash(path);
    let mut a = app.borrow_mut();
    match r {
        Ok(tr) => {
            remind::trashed(path);
            a.prefs.memos.remove(path);
            a.save_prefs();
            a.undo.push(tr);
            a.undo_groups.push(1);
            a.toast(
                &tf("Moved \u{201c}{}\u{201d} to the trash", &[&label]),
                2,
                "undo",
            );
            a.list_stale = true;
            a.board_stale = true;
        }
        Err(_) => a.toast(t("Could not delete the memo."), 1, ""),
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
    let mut show = a.prefs.show_tips;
    let (_, save) = a.tips.press(id, &mut show, n);
    if save {
        a.prefs.show_tips = show;
        a.save_prefs();
    }
    drop(a);
    show_tips(app);
}

/// The short tips on the first start (or when asked for at start).
fn tips_start(app: &Shared) {
    let mut a = app.borrow_mut();
    let mut show = a.prefs.show_tips;
    if a.tips.start(&mut show) {
        a.prefs.show_tips = show;
        a.save_prefs();
    }
    drop(a);
    show_tips(app);
}

fn show_tips(app: &Shared) {
    let a = app.borrow();
    let (title, body, page) = a.tips.view(&tips_list());
    let ui = &a.list;
    ui.set_tip_title(title.into());
    ui.set_tip_body(
        slint::StyledText::from_markdown(&body)
            .unwrap_or_else(|_| slint::StyledText::from_plain_text(&body)),
    );
    ui.set_tip_page(page.into());
    ui.set_tips_on_start(a.prefs.show_tips == Some(true));
    ui.set_tips_open(a.tips.open);
    if a.tips.open {
        ui.invoke_focus_keys();
    }
}

/// The suite's About page (`glasslet_shell::about`).
fn about_rows() -> ModelRc<DocRow> {
    let rows: Vec<DocRow> = glasslet_shell::about::page(
        "Glasslet Memo",
        env!("CARGO_PKG_VERSION"),
        "Glass sticky notes: memos as Markdown files, boards, and Google Drive sync.",
        "Rust · Slint",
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
    ModelRc::new(VecModel::from(rows))
}

fn show_page(app: &Shared, page: &str) {
    show_list(app, false);
    match page {
        "settings" => refresh_settings(app),
        "trash" => refresh_trash(app),
        "help" => app.borrow().list.set_help_text(help_text().into()),
        "about" => app.borrow().list.set_about_rows(about_rows()),
        _ => {}
    }
    app.borrow().list.set_page(page.into());
}

/// The memo tints' names, as spoken on the swatches.
fn tint_names() -> ModelRc<SharedString> {
    let names: Vec<SharedString> = glasslet_memo_core::TINTS
        .iter()
        .map(|n| {
            let mut c = n.chars();
            let cap = c
                .next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default();
            t(&cap).into()
        })
        .collect();
    ModelRc::new(VecModel::from(names))
}

/// The shortcut shown at the right of a menu line, by its id.
fn with_keys(mut items: Vec<MenuEntry>) -> Vec<MenuEntry> {
    for it in &mut items {
        let k = match it.id.as_str() {
            "undo" => "Ctrl+Z",
            "cut" => "Ctrl+X",
            // Ctrl+C copies the selection only, not "Copy all".
            "copy" if it.label.as_str() == t("Copy") => "Ctrl+C",
            "paste" => "Ctrl+V",
            "select-all" => "Ctrl+A",
            "new" | "menu:new" => "Ctrl+N",
            "menu:delete" => "Ctrl+D",
            "menu:list" => "Ctrl+F",
            "menu:hide-locked" => "F12",
            "open" => "Enter",
            "delete" => "Delete",
            "unselect" => "Esc",
            _ => "",
        };
        it.key = k.into();
    }
    items
}

/// New rows for a list the user may be stepping through with the keys:
/// same length, the rows change in place (the focused one stays); else a
/// new model.
fn keep_rows<T: Clone + PartialEq + 'static>(cur: ModelRc<T>, new: Vec<T>) -> Option<ModelRc<T>> {
    use slint::Model;
    if cur.row_count() == new.len() && !new.is_empty() {
        for (i, r) in new.into_iter().enumerate() {
            if cur.row_data(i).as_ref() != Some(&r) {
                cur.set_row_data(i, r);
            }
        }
        None
    } else {
        Some(ModelRc::new(VecModel::from(new)))
    }
}

fn help_text() -> String {
    [
        t("Each memo is a small glass window on the desktop. It stays where you left it, also after a restart."),
        "",
        t("A memo is a plain .md file, a board is a folder: open them with any editor."),
        "",
        t("To delete a board, use its menu: a right press on the bare board or on its name in the list (a long press on a phone). Its memos go to the trash."),
        "",
        t("Keys in a memo"),
        "",
    ]
    .join("\n")
        + &[
            ("Ctrl+N", "New memo"),
            ("Ctrl+E", "Source ↔ rendered"),
            ("Ctrl+B / Ctrl+I", "Bold / italic"),
            ("Ctrl+K", "Link"),
            ("Ctrl+L", "Checkbox"),
            ("Ctrl+1 … 3", "Heading"),
            ("Ctrl+W", "Hide memo"),
            ("Ctrl+T", "Strikethrough"),
            ("Ctrl+D", "Delete memo"),
            ("Ctrl+F", "Search memos"),
            ("F12", "Hide locked memos"),
            ("Menu key · Shift+F10", "Menu"),
            ("Ctrl+,", "Settings"),
            ("F5", "Sync now"),
            ("Esc", "Close a pop-up"),
            ("F1", "Help"),
        ]
        .iter()
        .map(|(k, v)| format!("{k}  —  {}", t(v)))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n\n"
        + t("Keys in the list")
        + "\n"
        + &[
            ("/ · Ctrl+F", "Search"),
            ("↑ ↓ · Enter", "Choose, open"),
            ("Home End PgUp PgDn", "Jump in the list"),
            ("Ctrl+click · Shift+click", "Pick several"),
            ("Ctrl+A", "Pick all"),
            ("Delete", "Delete memo"),
            ("Ctrl+Z", "Undo delete"),
            ("Ctrl+N", "New memo"),
            ("F12", "Hide locked memos"),
            ("Menu key · Shift+F10", "Menu"),
            ("Ctrl+,", "Settings"),
            ("F5", "Sync now"),
            ("F6", "Short tips"),
            ("? · F1", "Help"),
            ("Esc", "Back"),
        ]
        .iter()
        .map(|(k, v)| format!("{k}  —  {}", t(v)))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n\n"
        + t("Keys on a board")
        + "\n"
        + &[
            ("Ctrl+N", "New memo"),
            ("Ctrl+F", "Search"),
            ("F2", "Rename board"),
            ("F12", "Hide locked memos"),
            ("Menu key · Shift+F10", "Menu"),
            ("Ctrl+,", "Settings"),
            ("F5", "Sync now"),
            ("Esc", "Close a pop-up"),
            ("? · F1", "Help"),
        ]
            .iter()
            .map(|(k, v)| format!("{k}  —  {}", t(v)))
            .collect::<Vec<_>>()
            .join("\n")
        + "\n\n"
        + &[
            t("Sync"),
            "",
            t("Google Drive: Settings → Google Drive sync. Memos go to a hidden app folder in your Drive; every PC signed in to the same account gets them."),
            t("Once, in Google Cloud Console (the same project as Glasslet Day): turn on the Google Drive API, add the drive.appdata scope to the consent screen, make a Desktop OAuth client and download its JSON to Downloads. Put the consent screen in production, or Google ends the sign-in after 7 days."),
            t("Nothing is lost: a memo edited on two PCs keeps both (a conflict copy), a memo deleted on one PC goes to the trash on the others, and an edit wins over a delete."),
            t("A synced folder instead: Settings → Change the data folder… (Dropbox, OneDrive, Syncthing). That program does the syncing; its conflict copies show apart."),
            t("Command line: glasslet-cli memo sync, memo sync status."),
        ]
        .join("\n")
}

fn refresh_trash(app: &Shared) {
    let a = app.borrow();
    let fallback = t("Untitled");
    let rows: Vec<TrashRow> = a
        .store
        .trash_list()
        .into_iter()
        .map(|it| {
            let title = glasslet_memo_core::names::title_of(&it.text);
            let locked = glasslet_memo_core::lock::is_locked(&it.text);
            let snippet: String = if locked {
                t("Locked").to_string()
            } else {
                it.text
                    .lines()
                    .skip(1)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(80)
                    .collect()
            };
            TrashRow {
                path: it.path.into(),
                title: if title.is_empty() {
                    fallback.into()
                } else {
                    title.into()
                },
                snippet: snippet.into(),
                date: view::when(it.modified).into(),
            }
        })
        .collect();
    a.list.set_trash(ModelRc::new(VecModel::from(rows)));
}

fn row(
    id: &str,
    label: &str,
    kind: i32,
    on: bool,
    value: &str,
    options: &[&str],
    index: i32,
) -> SettingRow {
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind,
        on,
        value: value.into(),
        options: view::strings(&options.iter().map(|o| t(o)).collect::<Vec<_>>()),
        index,
        enabled: true,
    }
}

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

fn refresh_settings(app: &Shared) {
    let a = app.borrow();
    let p = &a.prefs;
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
    let lang_name = [t("System"), "한국어", "English"][to_index(lang)];
    let view_name = t(["Live", "Auto", "Source", "Rendered"][to_index(view)]);
    let mut rows = vec![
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
        row("", "", 0, false, "", &[], 0),
        row(
            "autostart",
            "Start at login",
            1,
            p.general.autostart,
            "",
            &[],
            0,
        ),
        row("motion", "Animations", 1, p.motion, "", &[], 0),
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
            a.bio_on,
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
        row("", "", 0, false, "", &[], 0),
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
    if !p.data_dir.is_empty() && std::env::var_os("GLASSLET_MEMO_DIR").is_none() {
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
    // Google Drive sync: the Suite's shared block (SUITE-SYNC-DESIGN §8),
    // then the memos part (phones too since 0.4.3, 기현님 2026-12-17).
    let (lang, now) = (
        glasslet_memo_core::i18n::lang(),
        glasslet_shell::time::now_ms(),
    );
    let ss = &a.settings_sync;
    let sync_row = |r: glasslet_settings_sync::panel::Row| {
        row(&r.id, &r.label, r.kind_code(), r.on, &r.value, &[], 0)
    };
    rows.extend(ss.head(lang, now, a.sync.auth).into_iter().map(sync_row));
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
    // No lock set up yet: no password to change, nothing to keep.
    if a.store.a_locked_text().is_none() && !a.store.vault.is_open() {
        rows.retain(|r| r.id != "lock-password" && r.id != "lock-bio");
    }
    // The phone's own lock: only a phone that has one set up.
    if !platform::MOBILE || (!a.bio_on && platform::bio("available", "").as_deref() != Some("1")) {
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
    // Slint's royalty-free license: "Made with Slint" where the app tells about itself.
    rows.push(SettingRow {
        id: "made-with".into(),
        kind: 10,
        value: concat!("Glasslet Memo ", env!("CARGO_PKG_VERSION")).into(),
        ..Default::default()
    });
    if let Some(m) = keep_rows(a.list.get_settings(), rows) {
        a.list.set_settings(m);
    }
}

fn setting(app: &Shared, id: &str) {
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
    let idx = idx.or_else(|| {
        let a = app.borrow();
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
    });
    {
        let mut a = app.borrow_mut();
        match (key, idx) {
            ("lang", Some(i)) => {
                a.prefs.lang = ["", "ko", "en"][i.min(2)].into();
                set_language(&a.prefs.lang.clone());
                ui_words(a.list.global::<UiTxt>());
                a.list.set_tint_names(tint_names());
                a.wins.iter().for_each(|w| {
                    if let Some(m) = w.ui.memo_window() {
                        ui_words(m.global::<UiTxt>());
                    }
                    w.ui.set_tint_names(tint_names());
                });
                for b in &a.boards {
                    ui_words(b.ui.global::<UiTxt>());
                    b.ui.set_tint_names(tint_names());
                }
            }
            ("look", Some(i)) => crate::platform::look::set_mode(to_int::<i32>(i.min(2))),
            ("view", Some(i)) => {
                a.prefs.view = ["live", "auto", "source", "render"][i.min(3)].into();
                let v: SharedString = a.prefs.view.clone().into();
                // Each window shows the chosen view at once.
                let render = a.prefs.view == "render" || a.prefs.view == "live";
                a.wins.iter().for_each(|w| {
                    w.ui.set_view_mode(v.clone());
                    w.ui.set_rendered(render);
                });
            }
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
                a.lock_used = Instant::now();
            }
            ("lock-screen", _) => a.prefs.lock.on_screen_lock = !a.prefs.lock.on_screen_lock,
            ("lock-titles", _) => {
                // A change on disk first (another PC, the CLI): the save
                // after this must not take this choice back.
                if a.absorb_prefs() {
                    a.prefs_ui = true;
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
                if a.bio_on {
                    let _ = platform::bio("forget", "");
                    a.bio_on = false;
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
        a.list_stale = true;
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
fn apply_synced_prefs(app: &Shared) {
    {
        let a = app.borrow();
        set_language(&a.prefs.lang.clone());
        ui_words(a.list.global::<UiTxt>());
        a.list.set_tint_names(tint_names());
        let v: SharedString = a.prefs.view.clone().into();
        let render = a.prefs.view == "render" || a.prefs.view == "live";
        let m = a.prefs.motion;
        a.list.set_motion(m);
        glasslet_shell::shown::set_animations(m);
        for w in &a.wins {
            if let Some(m) = w.ui.memo_window() {
                ui_words(m.global::<UiTxt>());
            }
            w.ui.set_tint_names(tint_names());
            w.ui.set_view_mode(v.clone());
            w.ui.set_rendered(render);
            w.ui.set_motion(m);
        }
        for b in &a.boards {
            ui_words(b.ui.global::<UiTxt>());
            b.ui.set_tint_names(tint_names());
            b.ui.set_motion(m);
        }
        list_tint_into(&a);
    }
    app.borrow_mut().list_stale = true;
    refresh_settings(app);
    refresh_boards(app);
}

fn trash_action(app: &Shared, action: &str, path: &str) {
    match action {
        "restore" => {
            let r = app.borrow_mut().store.restore(path);
            match r {
                Ok(p) => {
                    let label = memo_label(&app.borrow(), &p);
                    app.borrow_mut()
                        .toast(&tf("Restored \u{201c}{}\u{201d}", &[&label]), 0, "");
                    // Back on the desktop if that is where it was.
                    let floating = app
                        .borrow()
                        .prefs
                        .memos
                        .get(path)
                        .is_some_and(|m| m.state == WinState::Float);
                    app.borrow_mut().prefs.rename(path, &p);
                    remind::untrashed(path, &p);
                    if floating {
                        open_memo(app, &p, false);
                    }
                }
                Err(_) => app
                    .borrow_mut()
                    .toast(t("Could not restore the memo."), 1, ""),
            }
            app.borrow_mut().list_stale = true;
        }
        "purge" | "empty" => {
            let mut a = app.borrow_mut();
            a.confirm_arg = path.into();
            let (title, text) = if action == "purge" {
                (
                    "Delete for good?",
                    "This memo will be gone for good. This cannot be undone.",
                )
            } else {
                (
                    "Empty the trash?",
                    "Every memo in the trash will be gone for good. This cannot be undone.",
                )
            };
            a.list.set_confirm_title(t(title).into());
            a.list.set_confirm_text(t(text).into());
            a.list.set_confirm_yes(false);
            a.list.set_confirm_id(action.into());
            return;
        }
        _ => {}
    }
    refresh_trash(app);
}

fn confirm(app: &Shared, yes: bool) {
    let id = app.borrow().list.get_confirm_id().to_string();
    app.borrow().list.set_confirm_id("".into());
    // Answered already (a click on the fading dialog or its shade).
    if id.is_empty() {
        return;
    }
    if id.starts_with("board-delete") {
        return board_confirm(app, -1, &id, yes);
    }
    if !yes {
        return;
    }
    let arg = app.borrow().confirm_arg.clone();
    match id.as_str() {
        "sync-deletes" => return sync::start(app, true, true),
        "move-folder" => return sync::move_folder(app, &arg),
        _ => {}
    }
    let mut a = app.borrow_mut();
    // Gone for good: so is the memo's place on this screen (a memo now at
    // that path keeps its own).
    let forget = |a: &mut App, p: &str| {
        if a.store.purge(p).is_ok() && a.store.get(p).is_none() {
            a.prefs.memos.remove(p);
        }
    };
    match id.as_str() {
        "purge" => forget(&mut a, &arg),
        "empty" => {
            for it in a.store.trash_list() {
                forget(&mut a, &it.path);
            }
        }
        _ => {}
    }
    a.save_prefs();
    a.undo.clear();
    drop(a);
    refresh_trash(app);
}

fn list_key(app: &Shared, key: &str) -> bool {
    let (cur, paths) = {
        let a = app.borrow();
        (a.list.get_current(), a.list_paths.clone())
    };
    let step = |from: i32, by: i32| -> i32 {
        let mut i = from;
        for _ in 0..paths.len() {
            i += by;
            if i < 0 || i >= to_int::<i32>(paths.len()) {
                return from;
            }
            if !paths[to_index(i)].is_empty() {
                return i;
            }
        }
        from
    };
    match key {
        "hide-locked" => hide_locked_asked(app),
        "down" => app.borrow().list.set_current(step(cur, 1)),
        "up" => app.borrow().list.set_current(step(cur, -1)),
        "first" => app.borrow().list.set_current(step(-1, 1)),
        "last" => app
            .borrow()
            .list
            .set_current(step(to_int::<i32>(paths.len()), -1)),
        "page-down" | "page-up" => {
            let by = if key == "page-down" { 1 } else { -1 };
            let at = (0..8).fold(cur, |i, _| step(i, by));
            app.borrow().list.set_current(at);
        }
        "open" => {
            let many: Vec<String> = {
                let a = app.borrow();
                a.list_paths
                    .iter()
                    .filter(|p| a.selected.contains(*p))
                    .cloned()
                    .collect()
            };
            if many.len() > 1 {
                for p in many {
                    open_memo(app, &p, false);
                }
                return true;
            }
            let i = if cur < 0 { step(-1, 1) } else { cur };
            if let Some(p) = paths
                .get(to_int::<usize>(i.max(0)))
                .filter(|p| !p.is_empty())
            {
                open_memo(app, p, true);
            }
        }
        "delete" => {
            let many: Vec<String> = {
                let a = app.borrow();
                a.list_paths
                    .iter()
                    .filter(|p| a.selected.contains(*p))
                    .cloned()
                    .collect()
            };
            if many.len() > 1 {
                delete_many(app, &many);
                return true;
            }
            if let Some(p) = paths
                .get(to_int::<usize>(cur.max(0)))
                .filter(|p| !p.is_empty() && cur >= 0)
            {
                delete_path(app, p);
            }
        }
        "select-all" => {
            let mut a = app.borrow_mut();
            a.selected = paths.iter().filter(|p| !p.is_empty()).cloned().collect();
            show_picks(&a);
        }
        "unselect" => {
            let mut a = app.borrow_mut();
            if a.selected.is_empty() {
                return false;
            }
            a.selected.clear();
            show_picks(&a);
        }
        "new" => new_memo(app, None, None),
        "undo" => return undo_delete(app),
        "help" => show_page(app, "help"),
        "settings" => show_page(app, "settings"),
        "sync" => sync_key(app),
        "look" => look_next(app),
        _ => return false,
    }
    true
}

/// The list window's tint, from the prefs (with its pick on the glass bar).
fn list_tint_into(a: &App) {
    let name = a.prefs.list_tint.as_str();
    a.list.set_tint(a.tint_of(name));
    a.list.set_tint_pick(
        glasslet_memo_core::TINTS
            .iter()
            .position(|t| *t == name)
            .map_or(0, |i| to_int::<i32>(i)),
    );
}

fn wire_list(app: &Shared) {
    let ui = app.borrow().list.clone_strong();
    wire_os_modifiers(
        &ui,
        {
            let weak = ui.as_weak();
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_popup_open(false);
                    ui.set_menu_open(false);
                    ui.set_glass_open(false);
                }
            }
        },
        {
            let weak = Rc::downgrade(app);
            move || toast_follows(&weak, None)
        },
    );
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    // The list's own colour and opacity (settings.json `list`), as a memo's.
    ui.on_colour_chosen({
        let up = up.clone();
        move |i| {
            let Some(app) = up() else { return };
            let Some(name) = usize::try_from(i)
                .ok()
                .and_then(|k| glasslet_memo_core::TINTS.get(k))
            else {
                return;
            };
            let mut a = app.borrow_mut();
            a.prefs.list_tint = (*name).into();
            a.save_prefs();
            list_tint_into(&a);
        }
    });
    ui.on_alpha_chosen({
        let up = up.clone();
        move |alpha| {
            if let Some(app) = up() {
                let mut a = app.borrow_mut();
                a.prefs.list_alpha = Some(f64::from(alpha));
                a.save_prefs();
            }
        }
    });
    ui.on_search({
        let up = up.clone();
        move |_| {
            if let Some(app) = up() {
                app.borrow().list.set_current(-1);
                refresh_list(&app);
            }
        }
    });
    ui.on_open({
        let up = up.clone();
        move |p| {
            if let Some(app) = up() {
                if let Some(f) = p.strip_prefix("fold:") {
                    // Fold or unfold a place's memos; kept for the next start.
                    // A double press on a board's name: the first press's fold
                    // is taken back and the board opens.
                    let double = {
                        let mut a = app.borrow_mut();
                        let now = std::time::Instant::now();
                        let double = !f.is_empty()
                            && a.last_fold.as_ref().is_some_and(|(k, at)| {
                                k == f && now.duration_since(*at) < DOUBLE_PRESS
                            });
                        a.last_fold = if double {
                            None
                        } else {
                            Some((f.to_string(), now))
                        };
                        double
                    };
                    {
                        let mut a = app.borrow_mut();
                        match a.prefs.list_folded.iter().position(|x| x == f) {
                            Some(i) => {
                                a.prefs.list_folded.remove(i);
                            }
                            None => a.prefs.list_folded.push(f.to_string()),
                        }
                        a.save_prefs();
                    }
                    refresh_list(&app);
                    if double {
                        open_board(&app, f, None);
                    }
                    return;
                }
                // Anything else between two presses: no double press.
                app.borrow_mut().last_fold = None;
                match p.strip_prefix("board:") {
                    Some(f) if platform::MOBILE => enter_board(&app, f),
                    Some(f) => open_board(&app, f, None),
                    None => open_memo(&app, &p, true),
                }
            }
        }
    });
    ui.on_pick({
        let up = up.clone();
        move |i, ctrl, shift| {
            if let Some(app) = up() {
                list_pick(&app, to_int::<usize>(i.max(0)), ctrl, shift);
            }
        }
    });
    // A phone's sub-list (a board's memos): back to the top, and its name.
    ui.on_leave_sub({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                leave_board(&app);
            }
        }
    });
    ui.on_rename_sub({
        let up = up.clone();
        move |name| {
            if let Some(app) = up() {
                let folder = app.borrow().list_board.clone();
                if let Some(f) = folder {
                    rename_board_folder(&app, &f, &name);
                }
            }
        }
    });
    ui.on_item_menu({
        let up = up.clone();
        move |p, x, y| {
            if let Some(app) = up() {
                item_menu(&app, &p, x, y);
            }
        }
    });
    ui.on_header({
        let up = up.clone();
        move |what, x, y| {
            let Some(app) = up() else { return };
            let was_open = app.borrow().list.get_popup_open();
            app.borrow().list.set_popup_open(false);
            app.borrow().list.set_menu_open(false);
            match what.as_str() {
                "menu" if was_open => {}
                "menu" => list_menu(&app, x, y),
                "new" => {
                    let board = app.borrow().list_board.clone();
                    new_memo(&app, None, board.as_deref());
                }
                "board" => {
                    let f = app
                        .borrow()
                        .store
                        .boards
                        .iter()
                        .find(|b| !b.is_empty())
                        .cloned();
                    if let Some(f) = f {
                        open_board(&app, &f, None);
                    }
                }
                "minimize" => {
                    app.borrow().list.window().set_minimized(true);
                }
                "close" => hide_list(&app),
                "sync" => sync_key(&app),
                _ => {}
            }
        }
    });
    ui.window().on_close_requested({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                hide_list(&app);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
    ui.on_popup_chose({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                list_popup(&app, &id);
            }
        }
    });
    ui.on_tips_act({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                tips_act(&app, &id);
            }
        }
    });
    ui.on_menu_pick({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                app.borrow_mut().popup_target = "menu".into();
                list_popup(&app, &id);
            }
        }
    });
    ui.on_setting({
        let up = up.clone();
        move |id| {
            if let Some(app) = up() {
                setting(&app, &id);
            }
        }
    });
    ui.on_trash_action({
        let up = up.clone();
        move |a, p| {
            if let Some(app) = up() {
                trash_action(&app, &a, &p);
            }
        }
    });
    ui.on_toast_action({
        let up = up.clone();
        move |id, action| {
            if let Some(app) = up() {
                toast_action(&app, id, &action);
            }
        }
    });
    ui.on_confirm_chose({
        let up = up.clone();
        move |y| {
            if let Some(app) = up() {
                confirm(&app, y);
            }
        }
    });
    ui.on_pw_answer({
        let up = up.clone();
        move |w, a, b, c| {
            if let Some(app) = up() {
                on_pw_answer(&app, &w, &a, &b, &c);
            }
        }
    });
    ui.on_move_by({
        let up = up.clone();
        move |dx, dy, first| {
            if let Some(app) = up() {
                let a = app.borrow();
                a.list_mover.move_by(a.list.window(), dx, dy, first);
            }
        }
    });
    ui.on_resize_by({
        let up = up.clone();
        move |ex, ey, dx, dy, first, mw, mh, xw, xh| {
            if let Some(app) = up() {
                let a = app.borrow();
                a.list_mover.resize_within(
                    a.list.window(),
                    drag::Resize {
                        edge: (ex, ey),
                        dx,
                        dy,
                        first,
                        bounds: None,
                        min: (mw, mh),
                        max: (xw, xh),
                    },
                );
            }
        }
    });
    ui.on_key({
        let up = up.clone();
        move |k| up().is_some_and(|app| list_key(&app, &k))
    });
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

/// A toast's button: its action (Undo), or × (no action): it goes.
fn toast_action(app: &Shared, id: i32, action: &str) {
    {
        let mut a = app.borrow_mut();
        a.toasts
            .iter_mut()
            .filter(|t| t.toast.id == id)
            .for_each(|t| t.toast.leaving = true);
        a.show_toasts();
    }
    if action == "undo" {
        undo_delete(app);
    }
    if action == "undo-board" {
        undo_board(app);
    }
    if action == "sync-signin" {
        sync::sign_in_again(app);
    }
}

/// The title bar's list button (a memo's, a board's): the list shows, or
/// hides when it is already shown and not minimized.
fn toggle_list(app: &Shared) {
    let shown = {
        let a = app.borrow();
        let w = a.list.window();
        w.is_visible() && !w.is_minimized() && !platform::MOBILE
    };
    if shown {
        hide_list(app);
    } else {
        show_list(app, false);
    }
}

fn hide_list(app: &Shared) {
    remember_geometry(app);
    {
        let mut a = app.borrow_mut();
        a.prefs.list_open = false;
        a.save_prefs();
    }
    let ui = app.borrow().list.clone_strong();
    ui.set_page("".into());
    let _ = ui.hide();
    quit_if_nothing_shown(app);
}

// ---------------------------------------------------------------- the boards

/// One board's window: every board can be open at once, each in its own
/// window (기현님 12-02); `id` stays while the folder is renamed.
struct BoardWin {
    id: i32,
    folder: String,
    ui: BoardWindow,
    mover: Mover,
    /// Its search: the matching memos, and which one Enter brought forward.
    hits: Vec<String>,
    hit: usize,
    /// Its memos, drawn inside it.
    frames: memo_ui::Frames,
    /// A frame's edge drag: (memo id, its rectangle when the drag started).
    frame_start: std::cell::Cell<Option<(i32, Rect)>>,
    /// Maximized by the title bar button: the normal size is what is saved.
    big: crate::platform::native::Fullscreen,
}

/// A rectangle: x, y, width, height.
type Rect = (i32, i32, u32, u32);

impl App {
    fn bw(&self, id: i32) -> Option<usize> {
        self.boards.iter().position(|b| b.id == id)
    }

    /// The window of the board `folder`, if it is shown.
    fn shown_board(&self, folder: &str) -> Option<&BoardWin> {
        self.boards
            .iter()
            .find(|b| b.folder == folder && b.ui.window().is_visible())
    }
}

/// Open the board `folder` in its own window (a new one, or its window to
/// the front); `focus` is a memo of it to bring forward. Boards open from
/// the memo list only (기현님).
fn open_board(app: &Shared, folder: &str, focus: Option<&str>) {
    if platform::MOBILE {
        return;
    }
    if folder.is_empty() || !app.borrow().store.boards.iter().any(|b| b == folder) {
        return;
    }
    let existing = app.borrow().boards.iter().position(|b| b.folder == folder);
    let i = if let Some(i) = existing {
        i
    } else {
        let Ok(ui) = BoardWindow::new() else { return };
        ui.set_mobile(platform::MOBILE);
        ui_words(ui.global::<UiTxt>());
        look_into(ui.global::<Look>());
        let id = {
            let mut a = app.borrow_mut();
            a.next_board += 1;
            let id = a.next_board;
            let p = a.prefs.boards.get(folder).cloned().unwrap_or_default();
            ui.set_motion(a.prefs.motion);
            glasslet_shell::shown::set_animations(a.prefs.motion);
            ui.set_memo_tints(a.memo_tints.clone());
            ui.set_tint_names(tint_names());
            ui.set_on_top(p.on_top);
            if let Some(alpha) = p.alpha {
                ui.set_glass_alpha(to_f32(alpha));
            }
            if let Some((w, h)) = p.geom.size {
                ui.window()
                    .set_size(slint::LogicalSize::new(to_f32(w), to_f32(h)));
            }
            let frames = memo_ui::Frames::default();
            ui.set_frames(ModelRc::from(frames.model.clone()));
            a.boards.push(BoardWin {
                id,
                folder: folder.into(),
                ui: ui.clone_strong(),
                mover: Mover::default(),
                hits: Vec::new(),
                hit: 0,
                frames,
                frame_start: std::cell::Cell::default(),
                big: platform::native::Fullscreen::default(),
            });
            id
        };
        wire_board(app, &ui, id);
        app.borrow().boards.len() - 1
    };
    let (ui, id, pos, on_top) = {
        let mut a = app.borrow_mut();
        let e = a.prefs.boards.entry(folder.to_string()).or_default();
        let (pos, on_top) = (e.geom.pos, e.on_top);
        if !e.open {
            e.open = true;
            a.save_prefs();
        }
        let _ = a.store.sync_board(folder, glasslet_memo_core::DEFAULT_TINT);
        (a.boards[i].ui.clone_strong(), a.boards[i].id, pos, on_top)
    };
    refresh_board(app, id);
    if ui.window().is_visible() {
        place_board_memos(app);
        bring_to_front(ui.window());
        raise_board_memos(app, focus);
    } else {
        crate::platform::window::restore_place(ui.window(), pos, None);
        let _ = ui.show();
        let weak = Rc::downgrade(app);
        let focus = focus.map(str::to_string);
        when_ready(&ui, move |ui| {
            crate::platform::window::restore_place(ui.window(), pos, None);
            apply_on_top(ui.window(), on_top);
            ui.set_app_resize(drag::app_resizes(ui.window()));
            after_show(ui);
            // Its memos, and again once the board is laid out (its area
            // has no size before, so they are not yet kept inside).
            if let Some(app) = weak.upgrade() {
                place_board_memos(&app);
                raise_board_memos(&app, focus.as_deref());
            }
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::from_millis(250), move || {
                if let Some(app) = weak.upgrade() {
                    place_board_memos(&app);
                }
            });
        });
        bring_to_front(ui.window());
    }
    // Its keys work at once, without a click first.
    if focus.is_none() {
        ui.invoke_focus_keys();
    }
}

/// A board's inner area (where its memos may be) on screen, physical
/// pixels; None while it is hidden or where windows have no known place.
fn board_area(a: &App, folder: &str) -> Option<(i32, i32, u32, u32)> {
    let b = &a.shown_board(folder)?.ui;
    let (x, y, _, _) = drag::outer_rect(b.window())?;
    let k = crate::platform::native::scale_factor(b.window());
    let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
    Some((
        x + px(b.get_area_x()),
        y + px(b.get_area_y()),
        to_int::<u32>(px(b.get_area_w()).max(1)),
        to_int::<u32>(px(b.get_area_h()).max(1)),
    ))
}

/// The memos shown on open boards now (every open board's shown memos).
fn board_paths(a: &App) -> Vec<String> {
    a.store
        .memos
        .iter()
        .filter(|m| {
            !m.board().is_empty()
                && a.shown_board(m.board()).is_some()
                && a.prefs
                    .memos
                    .get(&m.path)
                    .is_none_or(|p| p.state != WinState::Hidden)
        })
        .map(|m| m.path.clone())
        .collect()
}

/// Draw each open board's memos as frames inside it, each at its place on
/// the board (its card: board-relative logical pixels). A memo's frame goes
/// when it leaves its board (or the board closes), and a desktop memo's
/// window goes when it comes onto an open board. Called when a board shows,
/// moves or changes size, and after a memo moves between places.
/// A frame is on the open board of its memo's folder (a memo moved from one
/// open board to another is still drawn on the first until it goes).
fn frame_at_home(a: &App, w: &Win) -> bool {
    let MemoUi::Frame(f) = &w.ui else { return true };
    let folder = glasslet_memo_core::store::parent_of(&w.path);
    a.boards.iter().any(|b| {
        b.folder == folder
            && b.ui.window().is_visible()
            && Rc::ptr_eq(&b.frames.model, &f.frames.model)
    })
}

fn place_board_memos(app: &Shared) {
    // (Its cards are where frames are put back.)
    flush_frame_save(app);
    let here = board_paths(&app.borrow());
    // Frames whose memo is no longer on an open board, and windows of memos
    // that are now on one: saved, then gone (a frame becomes a window in
    // open_memo, a window becomes a frame below).
    let gone: Vec<(usize, i32)> = {
        let a = app.borrow();
        a.wins
            .iter()
            .enumerate()
            .filter(|(_, w)| {
                w.deleted.is_none()
                    && (w.ui.memo_window().is_none() != here.contains(&w.path)
                        || (w.ui.memo_window().is_none() && !w.ui.is_visible())
                        || !frame_at_home(&a, w))
            })
            .map(|(i, w)| (i, w.id))
            .collect()
    };
    for (i, id) in gone.into_iter().rev() {
        save_and_name(app, i);
        close_win(app, id);
    }
    for p in &here {
        let idx = app.borrow().win_of(p);
        let idx = match idx {
            Some(i) => i,
            None => match make_frame(app, p) {
                Some(i) => i,
                None => continue,
            },
        };
        place_frame(&mut app.borrow_mut(), idx);
    }
}

/// A frame at its card's place, kept inside its board's area.
fn place_frame(a: &mut App, idx: usize) {
    let path = a.wins[idx].path.clone();
    let Some(c) = a.store.card(&path) else { return };
    let MemoUi::Frame(f) = &a.wins[idx].ui else {
        return;
    };
    let (aw, ah) = (f.board.get_area_w(), f.board.get_area_h());
    let (mut fw, mut fh) = (to_f32(c.w).max(FRAME_MIN.0), to_f32(c.h).max(FRAME_MIN.1));
    let (mut x, mut y) = (to_f32(c.x), to_f32(c.y));
    // (Before the board is laid out its area has no size yet.)
    if aw > 0.0 && ah > 0.0 {
        fw = fw.min(aw);
        fh = fh.min(ah);
        x = x.clamp(0.0, aw - fw);
        y = y.clamp(0.0, ah - fh);
    }
    let now = f.card();
    if (now.x, now.y, now.w, now.h) != (x, y, fw, fh) {
        f.update(|r| {
            r.x = x;
            r.y = y;
            r.w = fw;
            r.h = fh;
        });
    }
}

/// A frame's least size: the … menu opens inside it (as `MemoWindow`'s).
const FRAME_MIN: (f32, f32) = (260.0, 144.0);

/// A memo of an open board as a frame in that board's window.
fn make_frame(app: &Shared, path: &str) -> Option<usize> {
    let folder = glasslet_memo_core::store::parent_of(path).to_string();
    let ui = {
        let mut a = app.borrow_mut();
        let bi = a
            .boards
            .iter()
            .position(|b| b.folder == folder && b.ui.window().is_visible())?;
        let memo = a.store.get(path)?.clone();
        let (text, sealed) = a.shown_text(path)?;
        let card = a.store.card(path);
        a.next_id += 1;
        let id = a.next_id;
        let tint_name = card
            .as_ref()
            .map_or(glasslet_memo_core::DEFAULT_TINT, |c| c.tint.as_str())
            .to_string();
        let tint = a.tint_of(&tint_name);
        let p = a.prefs.memos.get(path).cloned().unwrap_or_default();
        let row = FrameCard {
            id,
            w: FRAME_MIN.0,
            h: FRAME_MIN.1,
            z: card.as_ref().map_or(0.0, |c| to_f32(c.z)),
            tint_pick: glasslet_memo_core::TINTS
                .iter()
                .position(|t| *t == tint_name)
                .map_or(-1, |i| to_int::<i32>(i)),
            lines: view::md_lines(&text, tint.accent, 400),
            tint,
            on_top: p.on_top,
            read_only: memo.lossy || sealed,
            locked: memo.locked,
            lock_stage: i32::from(sealed),
            source: text.into(),
            memo_title: memo.title().into(),
            notice: if memo.lossy {
                t("Read only: this file is not plain UTF-8 text, and saving it here could damage it.").into()
            } else {
                SharedString::new()
            },
            conflict: memo.conflict,
            view_mode: a.prefs.view.clone().into(),
            rendered: card.as_ref().is_some_and(|c| c.view == "render")
                || a.prefs.view == "render"
                || a.prefs.view == "live",
            glass_alpha: p.alpha.map_or(0.9, |v| to_f32(v)),
            edit_line: -1,
            ..Default::default()
        };
        let frames = a.boards[bi].frames.clone();
        frames.model.push(row);
        let ui = MemoUi::Frame(memo_ui::Frame {
            board: a.boards[bi].ui.clone_strong(),
            frames,
            id,
        });
        a.wins.push(Win {
            id,
            path: path.into(),
            ui: ui.clone_strong(),
            mover: Mover::default(),
            dirty: false,
            edited_at: Instant::now(),
            held: false,
            failed: false,
            rows: Vec::new(),
            gutter_from: 0,
            deleted: None,
        });
        ui
    };
    sync_src_lines(&ui);
    let i = app.borrow().win_of(path);
    if let Some(i) = i {
        set_baskets(&app.borrow(), i);
    }
    i
}

/// Where a frame is on screen now (x, y physical; w, h logical): it leaves
/// its board as a window there.
fn frame_on_screen(a: &App, id: i32) -> Option<(i32, i32, u32, u32)> {
    let i = a.win(id)?;
    let MemoUi::Frame(f) = &a.wins[i].ui else {
        return None;
    };
    let c = f.card();
    let (bx, by, _, _) = drag::outer_rect(f.board.window())?;
    let k = crate::platform::native::scale_factor(f.board.window());
    let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
    Some((
        bx + px(f.board.get_area_x() + c.x),
        by + px(f.board.get_area_y() + c.y),
        to_int::<u32>(c.w.round()),
        to_int::<u32>(c.h.round()),
    ))
}

/// Bring the memo a board was opened for to the front, so it has the
/// keys.
fn raise_board_memos(app: &Shared, focus: Option<&str>) {
    let Some(focus) = focus else { return };
    let ui = app
        .borrow()
        .win_of(focus)
        .map(|i| app.borrow().wins[i].ui.clone_strong());
    if let Some(ui) = ui {
        ui.bring_to_front();
    }
}

/// A board's drop anchor on screen (physical pixels).
fn anchor_rect(b: &BoardWindow) -> Option<(i32, i32, u32, u32)> {
    if !b.window().is_visible() {
        return None;
    }
    let (x, y, _, _) = drag::outer_rect(b.window())?;
    let k = crate::platform::native::scale_factor(b.window());
    let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
    Some((
        x + px(b.get_anchor_x()),
        y + px(b.get_anchor_y()),
        to_int::<u32>(px(b.get_anchor_w()).max(1)),
        to_int::<u32>(px(b.get_anchor_h()).max(1)),
    ))
}

/// While a desktop memo window is dragged: near an open board, that
/// board's anchor shows, lit while the memo's grip (top middle) is over it
/// (기현님): dropped there, it goes in.
fn drop_hint(a: &mut App, i: usize) {
    let id = a.wins[i].id;
    let Some(mw) = a.wins[i].ui.memo_window() else {
        return;
    };
    if !glasslet_memo_core::store::parent_of(&a.wins[i].path).is_empty() {
        return;
    }
    // Where the drag asked it to be (the window manager may lag behind).
    let me = drag::outer_rect(mw.window()).map(|r| {
        a.wins[i]
            .mover
            .target()
            .map_or(r, |(x, y)| (x, y, r.2, r.3))
    });
    let mut found: Option<(i32, bool)> = None;
    for b in a.boards.iter().filter(|b| b.ui.window().is_visible()) {
        let k = crate::platform::native::scale_factor(b.ui.window());
        let (Some((mx, my, mw, mh)), Some((bx, by, bw, bh)), Some((ax, ay, aw, ah))) =
            (me, drag::outer_rect(b.ui.window()), anchor_rect(&b.ui))
        else {
            continue;
        };
        // Near the board: the memo overlaps it, or nearly.
        let pad = to_int::<i32>(60.0 * k);
        let near = mx < bx + to_int::<i32>(bw) + pad
            && mx + to_int::<i32>(mw) > bx - pad
            && my < by + to_int::<i32>(bh) + pad
            && my + to_int::<i32>(mh) > by - pad;
        if !near {
            continue;
        }
        let area_top = by + to_int::<i32>((f64::from(b.ui.get_area_y()) * k).round());
        let hot = over_anchor((mx, my, mw), (ax, ay, aw, ah), (by, area_top), k);
        // The lit one wins; else the first near.
        if found.is_none_or(|f| hot && !f.1) {
            found = Some((b.id, hot));
        }
    }
    a.board_drop = found.map(|(b, hot)| (id, 1, b, hot));
    show_drop(a, found.map(|(b, hot)| (b, 1, hot)));
}

/// The boards' anchors: the one (board id, mode 1 in / 2 out, lit) shows.
fn show_drop(a: &App, on: Option<(i32, i32, bool)>) {
    for b in &a.boards {
        let (mode, hot) = match on {
            Some((bid, mode, hot)) if bid == b.id => (mode, hot),
            _ => (0, false),
        };
        if b.ui.get_drop_mode() != mode {
            b.ui.set_drop_mode(mode);
        }
        if b.ui.get_drop_hot() != hot {
            b.ui.set_drop_hot(hot);
        }
    }
}

/// Whether a dragged memo (x, y, width; physical) is over a board's anchor
/// (x, y, w, h): its title band (the top 46 logical px) lies on the board's
/// header row, from the board's top to the top of its area, and its middle
/// is at the anchor. Only the title's height counts, not more below
/// (기현님).
fn over_anchor(
    memo: (i32, i32, u32),
    anchor: (i32, i32, u32, u32),
    header: (i32, i32),
    k: f64,
) -> bool {
    let (mx, my, mw) = memo;
    let (ax, _, aw, _) = anchor;
    let (top, area_top) = header;
    let band = to_int::<i32>(46.0 * k);
    let slack = to_int::<i32>(4.0 * k);
    let pad = to_int::<i32>(28.0 * k);
    let mid = mx + to_int::<i32>(mw) / 2;
    mid > ax - pad && mid < ax + to_int::<i32>(aw) + pad && my < area_top + slack && my + band > top
}

/// A desktop memo's drag ended: over an anchor it glides in.
fn drop_end(app: &Shared, id: i32) {
    let drop = {
        let mut a = app.borrow_mut();
        show_drop(&a, None);
        a.board_drop.take()
    };
    let Some((did, _, bid, hot)) = drop else {
        return;
    };
    if did != id || !hot {
        return;
    }
    let (ui, anchor, area, k, folder) = {
        let a = app.borrow();
        let Some(i) = a.win(id) else { return };
        let Some(bi) = a.bw(bid) else { return };
        let b = &a.boards[bi];
        let Some(m) = a.wins[i].ui.memo_window() else {
            return;
        };
        (
            m.clone_strong(),
            anchor_rect(&b.ui),
            board_area(&a, &b.folder),
            crate::platform::native::scale_factor(b.ui.window()),
            b.folder.clone(),
        )
    };
    let (Some(anchor), Some(area), Some(me)) = (anchor, area, drag::outer_rect(ui.window())) else {
        return;
    };
    let gap = to_int::<i32>(8.0 * k);
    // In: under the anchor, at the top of the board.
    let to = drag::clamp_into(
        (
            anchor.0 + to_int::<i32>(anchor.2) / 2 - to_int::<i32>(me.2) / 2,
            area.1 + gap,
            me.2,
            me.3,
        ),
        Some(area),
    );
    let at = (f64::from(to.0 - area.0) / k, f64::from(to.1 - area.1) / k);
    glide(app, &ui, to, move |app| {
        move_to_basket_at(app, id, &folder, Some(at));
    });
}

/// Slide a memo window to `to` (physical) in a fifth of a second, eased,
/// then `done`; at once when animation is off.
fn glide(app: &Shared, ui: &MemoWindow, to: (i32, i32), done: impl FnOnce(&Shared) + 'static) {
    let from = drag::outer_rect(ui.window()).map_or(to, |r| (r.0, r.1));
    // A window gliding is a move: none with the desktop's reduced motion.
    if !app.borrow().prefs.motion || crate::platform::look::reduce_motion() || from == to {
        drag::place(ui.window(), to.0, to.1);
        done(app);
        return;
    }
    const STEPS: u32 = 12;
    let step = std::cell::Cell::new(0u32);
    let done = std::cell::RefCell::new(Some(done));
    let weak_ui = ui.as_weak();
    let weak = Rc::downgrade(app);
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(16),
        move || {
            let n = step.get() + 1;
            if n > STEPS {
                return;
            }
            step.set(n);
            let p = f64::from(n) / f64::from(STEPS);
            let e = 1.0 - (1.0 - p).powi(3);
            if let Some(ui) = weak_ui.upgrade() {
                let x = from.0 + to_int::<i32>((f64::from(to.0 - from.0) * e).round());
                let y = from.1 + to_int::<i32>((f64::from(to.1 - from.1) * e).round());
                drag::place(ui.window(), x, y);
            }
            // Out of this timer's own call before it is dropped.
            if n >= STEPS
                && let (Some(app), Some(f)) = (weak.upgrade(), done.borrow_mut().take())
            {
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(t) = app.borrow_mut().glide.take() {
                        t.stop();
                    }
                    f(&app);
                });
            }
        },
    );
    app.borrow_mut().glide = Some(timer);
}

/// The other frames of a board and its area (logical, board coordinates):
/// what a frame being moved or resized pulls to.
fn frame_pulls(f: &memo_ui::Frame) -> glasslet_shell::snap::Targets {
    let (aw, ah) = (f.board.get_area_w(), f.board.get_area_h());
    let r = |x: f32, y: f32, w: f32, h: f32| {
        (
            to_int::<i32>(x.round()),
            to_int::<i32>(y.round()),
            to_int::<u32>(w.round().max(1.0)),
            to_int::<u32>(h.round().max(1.0)),
        )
    };
    let others = f
        .frames
        .model
        .iter()
        .filter(|c| c.id != f.id)
        .map(|c| r(c.x, c.y, c.w, c.h))
        .collect();
    glasslet_shell::snap::Targets {
        areas: vec![r(0.0, 0.0, aw, ah)],
        others,
    }
}

/// A frame dragged by its band: it moves inside its board, pulled to the
/// board's edges and its other memos. Pushed up out of the area over the
/// board's anchor, it lights the anchor: let go there, it goes out.
fn frame_move_by(app: &Shared, id: i32, dx: f32, dy: f32) {
    let Ok(mut a) = app.try_borrow_mut() else {
        return;
    };
    let Some(i) = a.win(id) else { return };
    let MemoUi::Frame(f) = &a.wins[i].ui else {
        return;
    };
    let c = f.card();
    let (aw, ah) = (f.board.get_area_w(), f.board.get_area_h());
    let want = (c.x + dx, c.y + dy);
    let pull = glasslet_shell::snap::Pull::at_scale(1.0);
    let (sx, sy) = glasslet_shell::snap::snap_move(
        (
            to_int::<i32>(want.0.round()),
            to_int::<i32>(want.1.round()),
            to_int::<u32>(c.w.round()),
            to_int::<u32>(c.h.round()),
        ),
        &frame_pulls(f),
        pull,
    );
    let x = to_f32(sx).clamp(0.0, (aw - c.w).max(0.0));
    let y = to_f32(sy).clamp(0.0, (ah - c.h).max(0.0));
    f.update(|r| {
        r.x = x;
        r.y = y;
    });
    // Out: its band pushed against the board's header, under the anchor.
    let mid = f.board.get_area_x() + x + c.w / 2.0;
    let (ax, aw2) = (f.board.get_anchor_x(), f.board.get_anchor_w());
    let hot = want.1 < -4.0 && mid > ax - 28.0 && mid < ax + aw2 + 28.0;
    let bid = a
        .boards
        .iter()
        .find(|b| b.frames.row_of(id).is_some())
        .map(|b| b.id);
    if let Some(bid) = bid {
        a.board_drop = Some((id, 2, bid, hot));
        show_drop(&a, Some((bid, 2, hot)));
    }
}

/// A frame's drag ended: over the anchor it goes out to the desktop; else
/// its place is kept on its card.
fn frame_move_end(app: &Shared, id: i32) {
    let drop = {
        let mut a = app.borrow_mut();
        show_drop(&a, None);
        a.board_drop.take()
    };
    if let Some((did, 2, _, true)) = drop
        && did == id
    {
        move_to_basket(app, id, "");
        return;
    }
    save_frame_place(app, id);
}

/// A frame's edge dragged: it grows or shrinks inside its board, its other
/// edges kept, its moving edge pulled as a move is.
fn frame_resize_by(app: &Shared, id: i32, ex: i32, ey: i32, dx: f32, dy: f32, first: bool) {
    let Ok(a) = app.try_borrow() else { return };
    let Some(i) = a.win(id) else { return };
    let MemoUi::Frame(f) = &a.wins[i].ui else {
        return;
    };
    let c = f.card();
    let r = |x: f32, y: f32, w: f32, h: f32| {
        (
            to_int::<i32>(x.round()),
            to_int::<i32>(y.round()),
            to_int::<u32>(w.round().max(1.0)),
            to_int::<u32>(h.round().max(1.0)),
        )
    };
    let now = r(c.x, c.y, c.w, c.h);
    let Some(bi) = a.boards.iter().position(|b| b.frames.row_of(id).is_some()) else {
        return;
    };
    let start = {
        let s = &a.boards[bi].frame_start;
        if first || s.get().is_none_or(|(sid, _)| sid != id) {
            s.set(Some((id, now)));
        }
        s.get().map_or(now, |(_, r)| r)
    };
    let area = r(0.0, 0.0, f.board.get_area_w(), f.board.get_area_h());
    let size = (
        (to_int::<u32>(FRAME_MIN.0), to_int::<u32>(FRAME_MIN.1)),
        (area.2, area.3),
    );
    let n = glasslet_shell::snap::resize_rect(
        now,
        start,
        (ex, ey),
        (to_int::<i32>(dx.round()), to_int::<i32>(dy.round())),
        Some(area),
        size,
    );
    let n = glasslet_shell::snap::snap_resize(
        n,
        (ex, ey),
        &frame_pulls(f),
        glasslet_shell::snap::Pull::at_scale(1.0),
        size,
    );
    if n != now {
        f.update(|c| {
            c.x = to_f32(n.0);
            c.y = to_f32(n.1);
            c.w = to_f32(n.2);
            c.h = to_f32(n.3);
        });
    }
    drop(a);
    save_frame_place_later(app, id);
}

/// A frame's place and size onto its card (board.json).
fn save_frame_place(app: &Shared, id: i32) {
    let (path, c) = {
        let a = app.borrow();
        let Some(i) = a.win(id) else { return };
        let MemoUi::Frame(f) = &a.wins[i].ui else {
            return;
        };
        (a.wins[i].path.clone(), f.card())
    };
    let (x, y, w, h) = (
        f64::from(c.x).round(),
        f64::from(c.y).round(),
        f64::from(c.w).round(),
        f64::from(c.h).round(),
    );
    let same = app
        .borrow_mut()
        .store
        .card(&path)
        .is_some_and(|k| (k.x, k.y, k.w, k.h) == (x, y, w, h));
    if !same {
        let _ = app.borrow_mut().store.update_card(&path, |k| {
            k.x = x;
            k.y = y;
            k.w = w;
            k.h = h;
        });
    }
}

/// A frame's stacking onto its card, so the board opens again in the order
/// it was left and a new memo goes above them all.
fn save_frame_z(app: &Shared, id: i32) {
    let (path, z) = {
        let Ok(a) = app.try_borrow() else { return };
        let Some(i) = a.win(id) else { return };
        let MemoUi::Frame(f) = &a.wins[i].ui else {
            return;
        };
        (a.wins[i].path.clone(), to_int::<i64>(f.card().z.round()))
    };
    let Ok(mut a) = app.try_borrow_mut() else {
        return;
    };
    if a.store.card(&path).is_some_and(|k| k.z != z) {
        let _ = a.store.update_card(&path, |k| k.z = z);
    }
}

/// As [`save_frame_place`], once the edge has rested a moment.
fn save_frame_place_later(app: &Shared, id: i32) {
    // Another frame's pending place is kept first.
    if app
        .borrow()
        .frame_save
        .as_ref()
        .is_some_and(|(k, _)| *k != id)
    {
        flush_frame_save(app);
    }
    let weak = Rc::downgrade(app);
    let t = slint::Timer::default();
    t.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(400),
        move || {
            if let Some(app) = weak.upgrade() {
                save_frame_place(&app, id);
            }
        },
    );
    app.borrow_mut().frame_save = Some((id, t));
}

/// A frame's place still waiting to be kept is kept now.
fn flush_frame_save(app: &Shared) {
    let pending = app.borrow_mut().frame_save.take();
    if let Some((id, _)) = pending {
        save_frame_place(app, id);
    }
}

/// The topmost frame of a board under a point of its window (logical).
fn frame_at(a: &App, board: i32, at: (f32, f32)) -> Option<(MemoUi, (f32, f32))> {
    let b = &a.boards[a.bw(board)?];
    let (ox, oy) = (b.ui.get_area_x(), b.ui.get_area_y());
    let c = b
        .frames
        .model
        .iter()
        .filter(|c| {
            at.0 >= ox + c.x && at.0 < ox + c.x + c.w && at.1 >= oy + c.y && at.1 < oy + c.y + c.h
        })
        .max_by(|p, q| {
            (p.z + if p.on_top { 100_000.0 } else { 0.0 })
                .total_cmp(&(q.z + if q.on_top { 100_000.0 } else { 0.0 }))
        })?;
    let ui = MemoUi::Frame(memo_ui::Frame {
        board: b.ui.clone_strong(),
        frames: b.frames.clone(),
        id: c.id,
    });
    Some((ui, (at.0 - ox - c.x, at.1 - oy - c.y)))
}

// ---------------------------------------------------------------- board delete

/// Ask before deleting a board (기현님: a big delete asks twice). A board
/// with memos asks again, saying how many; an empty one asks once. The
/// question shows in the window that asked (`from`: a board window's id,
/// -1 the list). One question at a time: a new one closes the last.
fn ask_delete_board(app: &Shared, folder: &str, from: i32) {
    if folder.is_empty() {
        return;
    }
    close_board_question(app);
    let (memos, subs) = app.borrow().store.board_size(folder);
    let name = folder.replace('/', " › ");
    app.borrow_mut().board_ask = Some((folder.to_string(), from));
    let title = tf("Delete the board \u{201c}{}\u{201d}?", &[&name]);
    let text = if memos == 0 && subs == 0 {
        t("The board is empty.").to_string()
    } else if subs == 0 {
        tf(
            "It holds {} memos. They go to the trash with it.",
            &[&memos.to_string()],
        )
    } else {
        tf(
            "It holds {} memos and {} boards. They go to the trash with it.",
            &[&memos.to_string(), &subs.to_string()],
        )
    };
    let id = if memos == 0 {
        "board-delete"
    } else {
        "board-delete-1"
    };
    board_question(app, id, &title, &text);
}

/// Where the board-delete question shows: the board window that asked, the
/// list (-1); None when that board window has closed.
enum AskWin {
    Board(BoardWindow),
    List(ListWindow),
}

fn ask_win(app: &Shared) -> Option<AskWin> {
    let a = app.borrow();
    let (_, from) = a.board_ask.clone()?;
    if from < 0 {
        return Some(AskWin::List(a.list.clone_strong()));
    }
    a.bw(from)
        .map(|i| AskWin::Board(a.boards[i].ui.clone_strong()))
}

/// Show a board-delete question in the window that asked (no borrow held:
/// the dialog takes the keys at once, and that may call back).
fn board_question(app: &Shared, id: &str, title: &str, text: &str) {
    match ask_win(app) {
        Some(AskWin::Board(b)) => {
            b.set_confirm_title(title.into());
            b.set_confirm_text(text.into());
            b.set_confirm_yes(false);
            b.set_confirm_id(id.into());
        }
        Some(AskWin::List(l)) => {
            l.set_confirm_title(title.into());
            l.set_confirm_text(text.into());
            l.set_confirm_yes(false);
            l.set_confirm_id(id.into());
        }
        // The board window that asked has closed: no question.
        None => app.borrow_mut().board_ask = None,
    }
}

/// Take down an open board-delete question (a new one replaces it).
fn close_board_question(app: &Shared) {
    match ask_win(app) {
        Some(AskWin::Board(b)) if b.get_confirm_id().starts_with("board-delete") => {
            b.set_confirm_id("".into());
        }
        Some(AskWin::List(l)) if l.get_confirm_id().starts_with("board-delete") => {
            l.set_confirm_id("".into());
        }
        _ => {}
    }
    app.borrow_mut().board_ask = None;
}

/// An answer to a board-delete question from window `from`: the first yes
/// asks again (after the first dialog has gone, so the second is seen as
/// new); a yes to the last deletes. Only the window that asked counts.
fn board_confirm(app: &Shared, from: i32, id: &str, yes: bool) {
    let ask = app.borrow().board_ask.clone();
    let Some((folder, asked)) = ask else { return };
    if asked != from || !matches!(id, "board-delete-1" | "board-delete") {
        return;
    }
    if !yes {
        app.borrow_mut().board_ask = None;
        return;
    }
    if id == "board-delete-1" {
        let weak = Rc::downgrade(app);
        slint::Timer::single_shot(Duration::from_millis(300), move || {
            let Some(app) = weak.upgrade() else { return };
            if app
                .borrow()
                .board_ask
                .as_ref()
                .is_none_or(|(f, w)| *f != folder || *w != from)
            {
                return;
            }
            // Gone or emptied meanwhile (another program, a sync): ask anew.
            let (memos, _) = app.borrow().store.board_size(&folder);
            if memos == 0 {
                if app.borrow().store.boards.contains(&folder) {
                    ask_delete_board(&app, &folder, from);
                } else {
                    app.borrow_mut().board_ask = None;
                }
                return;
            }
            let name = folder.replace('/', " › ");
            let title = tf("Really delete {} memos?", &[&memos.to_string()]);
            let text = tf(
                "The board \u{201c}{}\u{201d} and its {} memos go to the trash. Undo brings them back.",
                &[&name, &memos.to_string()],
            );
            board_question(&app, "board-delete", &title, &text);
        });
        return;
    }
    app.borrow_mut().board_ask = None;
    delete_board(app, &folder);
}

/// What a board delete takes from the settings, for its Undo: each memo's
/// (shown or hidden, places), the board windows', the list's folds.
struct BoardPrefsSaved {
    memos: Vec<(String, MemoPrefs)>,
    boards: Vec<(String, glasslet_memo_core::BoardPrefs)>,
    folded: Vec<String>,
}

/// Delete a board: what its open memos typed is saved, its windows close,
/// its memos and sub-boards go to the trash (`store.trash_board`), and a
/// toast offers Undo. The next Drive sync deletes it on other PCs too.
fn delete_board(app: &Shared, folder: &str) {
    let inside =
        |p: &str| p == folder || p.strip_prefix(folder).is_some_and(|r| r.starts_with('/'));
    let in_board = |p: &str| inside(glasslet_memo_core::store::parent_of(p));
    // Settings as they are now (before a window's closing changes them).
    let saved = {
        let a = app.borrow();
        BoardPrefsSaved {
            memos: a
                .prefs
                .memos
                .iter()
                .filter(|(p, _)| in_board(p))
                .map(|(p, m)| (p.clone(), m.clone()))
                .collect(),
            boards: a
                .prefs
                .boards
                .iter()
                .filter(|(b, _)| inside(b))
                .map(|(b, m)| (b.clone(), m.clone()))
                .collect(),
            folded: a
                .prefs
                .list_folded
                .iter()
                .filter(|b| inside(b))
                .cloned()
                .collect(),
        }
    };
    // What is typed goes into the files first; then the windows close.
    let open: Vec<i32> = {
        let a = app.borrow();
        a.wins
            .iter()
            .filter(|w| in_board(&w.path) && w.deleted.is_none())
            .map(|w| w.id)
            .collect()
    };
    for id in open {
        let i = app.borrow().win(id);
        if let Some(i) = i {
            let held = app.borrow().wins[i].held;
            save_win_as(app, i, held, false);
        }
        close_win(app, id);
    }
    // The list stays up, so the Undo toast is seen (a desktop).
    let boards: Vec<i32> = app
        .borrow()
        .boards
        .iter()
        .filter(|b| inside(&b.folder))
        .map(|b| b.id)
        .collect();
    if !boards.is_empty() && !platform::MOBILE {
        show_list(app, false);
    }
    for id in boards {
        hide_board(app, id);
    }
    let r = app.borrow_mut().store.trash_board(folder);
    let in_sub = app.borrow().list_board.as_deref().is_some_and(&inside);
    {
        let mut a = app.borrow_mut();
        a.list_stale = true;
        a.board_stale = true;
        a.selected.retain(|p| !in_board(p));
        a.sel_anchor = None;
    }
    let Ok(tb) = r else {
        // Nothing moved (trash_board puts back what it had moved).
        app.borrow_mut()
            .toast(t("Could not delete the board."), 1, "");
        refresh_list(app);
        return;
    };
    for m in &tb.memos {
        remind::trashed(&m.path);
    }
    {
        let mut a = app.borrow_mut();
        a.prefs.memos.retain(|p, _| !in_board(p));
        a.prefs.boards.retain(|b, _| !inside(b));
        a.prefs.list_folded.retain(|b| !inside(b));
        a.save_prefs();
        let name = folder.replace('/', " › ");
        let n = tb.memos.len();
        let text = if n == 0 {
            tf("Deleted the board \u{201c}{}\u{201d}", &[&name])
        } else {
            tf(
                "Moved the board \u{201c}{}\u{201d} and {} memos to the trash",
                &[&name, &n.to_string()],
            )
        };
        if tb.kept {
            a.toast(t("Files that are not memos stayed in its folder."), 1, "");
        }
        a.toast(&text, 2, "undo-board");
        a.board_undo.push((tb, saved));
    }
    if in_sub {
        leave_board(app);
    } else {
        refresh_list(app);
    }
}

/// A board delete's Undo: the board, its sub-boards, layouts, memos and
/// their settings back. Memos no longer in the trash (emptied meanwhile)
/// cannot come back: the toast says how many did.
fn undo_board(app: &Shared) {
    let tb = app.borrow_mut().board_undo.pop();
    let Some((tb, saved)) = tb else { return };
    let r = app.borrow_mut().store.untrash_board(&tb);
    let mut a = app.borrow_mut();
    let name = tb.folder.replace('/', " › ");
    match r {
        Ok(back) => {
            for (old, new) in &back {
                remind::untrashed(old, new);
                if let Some((_, m)) = saved.memos.iter().find(|(p, _)| p == old) {
                    a.prefs.memos.insert(new.clone(), m.clone());
                }
            }
            for (b, m) in &saved.boards {
                let mut m = m.clone();
                // Its window stays shut until opened again.
                m.open = false;
                a.prefs.boards.insert(b.clone(), m);
            }
            for b in &saved.folded {
                if !a.prefs.list_folded.contains(b) {
                    a.prefs.list_folded.push(b.clone());
                }
            }
            a.save_prefs();
            if back.len() == tb.memos.len() {
                a.toast(
                    &tf("Restored the board \u{201c}{}\u{201d}", &[&name]),
                    0,
                    "",
                );
            } else {
                let text = tf(
                    "Restored the board \u{201c}{}\u{201d} with {} of {} memos (the others left the trash)",
                    &[&name, &back.len().to_string(), &tb.memos.len().to_string()],
                );
                a.toast(&text, 1, "");
            }
        }
        Err(_) => a.toast(t("Could not restore the board."), 1, ""),
    }
    a.list_stale = true;
    a.board_stale = true;
    drop(a);
    refresh_list(app);
}

/// Every open board's header again (after saves, scans, a language switch).
fn refresh_boards(app: &Shared) {
    app.borrow_mut().board_stale = false;
    let ids: Vec<i32> = app.borrow().boards.iter().map(|b| b.id).collect();
    for id in ids {
        refresh_board(app, id);
    }
}

/// A board's header: its name, colour and search state. A board whose
/// folder is gone closes.
fn refresh_board(app: &Shared, id: i32) {
    let mut a = app.borrow_mut();
    let Some(bi) = a.bw(id) else { return };
    let ui = a.boards[bi].ui.clone_strong();
    let folder = a.boards[bi].folder.clone();
    if !a.store.boards.contains(&folder) {
        drop(a);
        hide_board(app, id);
        return;
    }
    let _ = a
        .store
        .sync_board(&folder, glasslet_memo_core::DEFAULT_TINT);
    let query = ui.get_query().to_string();
    let memos: Vec<String> = a
        .store
        .memos
        .iter()
        .filter(|m| m.board() == folder)
        .map(|m| m.path.clone())
        .collect();
    let mut hits = Vec::new();
    if !query.trim().is_empty() {
        for p in &memos {
            if a.prepared(p)
                .and_then(|pr| search::find_prepared(pr, &query))
                .is_some()
            {
                hits.push(p.clone());
            }
        }
    }
    // Search lights the matching memo windows on the board.
    if !query.trim().is_empty() || !a.boards[bi].hits.is_empty() {
        for w in a.wins.iter().filter(|w| memos.contains(&w.path)) {
            w.ui.set_glow(hits.contains(&w.path));
        }
    }
    let hits_text = if query.trim().is_empty() {
        String::new()
    } else if hits.is_empty() {
        t("None here").to_string()
    } else {
        format!(
            "{}/{}",
            (a.boards[bi].hit % hits.len().max(1)) + 1,
            hits.len()
        )
    };
    ui.set_hits_text(hits_text.into());
    ui.set_board_name(folder.replace('/', " › ").into());
    // A password board whose key is shut: its cover (MEMO-LOCK-KEYS §3).
    let shut = a.store.board_shut(&folder);
    let stage = ui.get_board_lock_stage();
    if shut && stage == 0 {
        ui.set_board_lock_error("".into());
        ui.set_board_lock_stage(1);
        ui.set_board_lock_focus(ui.get_board_lock_focus() + 1);
    } else if !shut && stage != 0 {
        ui.set_board_lock_stage(0);
    }
    // The board's own colour: a memo tint (autumn when none is set).
    let bg = a.store.board_mut(&folder).bg_tint();
    let tint = a.tint_of(bg);
    if ui.get_tint() != tint {
        ui.set_tint(tint);
    }
    ui.set_tint_pick(
        glasslet_memo_core::TINTS
            .iter()
            .position(|t| *t == bg)
            .map_or(0, |i| to_int::<i32>(i)),
    );
    ui.set_has_board(true);
    ui.set_memo_count(to_int::<i32>(memos.len()));
    ui.set_hidden_count(to_int::<i32>(hidden_of(&a, &folder).len()));
    a.boards[bi].hits = hits;
}

/// Rename a board (its folder) in place: open memos, settings and the
/// board windows follow the new path (sub-boards too).
fn rename_board(app: &Shared, id: i32, name: &str) {
    let Some(folder) = ({
        let a = app.borrow();
        a.bw(id).map(|i| a.boards[i].folder.clone())
    }) else {
        return;
    };
    rename_board_folder(app, &folder, name);
}

/// A phone: the list shows one board's memos (a sub-list).
fn enter_board(app: &Shared, folder: &str) {
    {
        let mut a = app.borrow_mut();
        a.list_board = Some(folder.to_string());
        let name = folder.replace('/', " › ");
        a.list.set_sub_board(folder.into());
        a.list.set_sub_name(name.into());
    }
    refresh_list(app);
}

/// A phone: back from a sub-list to the top list.
fn leave_board(app: &Shared) {
    {
        let mut a = app.borrow_mut();
        a.list_board = None;
        a.list.set_sub_board(SharedString::new());
    }
    refresh_list(app);
}

/// A board renamed by its folder (the board window's title, a phone's sub-list).
fn rename_board_folder(app: &Shared, folder: &str, name: &str) {
    let folder = folder.to_string();
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    // What is typed goes into the files first: they move with the folder.
    let open: Vec<usize> = {
        let a = app.borrow();
        a.wins
            .iter()
            .enumerate()
            .filter(|(_, w)| w.path.starts_with(&format!("{folder}/")))
            .map(|(i, _)| i)
            .collect()
    };
    for i in open {
        save_win(app, i);
    }
    let r = app.borrow_mut().store.rename_board(&folder, name);
    let to = if let Ok(to) = r {
        // Reminders of every memo in it follow the folder.
        remind::moved(&folder, &to);
        to
    } else {
        app.borrow_mut()
            .toast(t("Could not rename the board."), 1, "");
        return;
    };
    if to != folder {
        let mut a = app.borrow_mut();
        let moved = |p: &str| {
            if p == folder {
                Some(to.clone())
            } else {
                p.strip_prefix(&folder)
                    .filter(|r| r.starts_with('/'))
                    .map(|r| format!("{to}{r}"))
            }
        };
        let keys: Vec<String> = a
            .prefs
            .memos
            .keys()
            .filter(|k| moved(k).is_some())
            .cloned()
            .collect();
        for k in keys {
            if let Some(n) = moved(&k) {
                a.prefs.rename(&k, &n);
            }
        }
        let bkeys: Vec<String> = a
            .prefs
            .boards
            .keys()
            .filter(|k| moved(k).is_some())
            .cloned()
            .collect();
        for k in bkeys {
            if let (Some(n), Some(v)) = (moved(&k), a.prefs.boards.remove(&k)) {
                a.prefs.boards.insert(n, v);
            }
        }
        for w in &mut a.wins {
            if let Some(n) = moved(&w.path) {
                w.path = n;
            }
        }
        for b in &mut a.boards {
            if let Some(n) = moved(&b.folder) {
                b.folder = n;
            }
        }
        for u in &mut a.undo {
            if let Some(n) = moved(&u.path) {
                u.path = n;
            }
        }
        for f in &mut a.prefs.list_folded {
            if let Some(n) = moved(f) {
                *f = n;
            }
        }
        a.save_prefs();
        a.list_stale = true;
        for i in 0..a.wins.len() {
            set_baskets(&a, i);
        }
        // A phone's sub-list follows its board.
        if a.list_board.as_deref() == Some(folder.as_str()) {
            a.list_board = Some(to.clone());
            a.list.set_sub_board(to.as_str().into());
            a.list.set_sub_name(to.replace('/', " › ").into());
        }
    }
    refresh_boards(app);
    refresh_list(app);
}

/// The board's memo frames speak as memo windows do, each call with its
/// memo's id.
fn wire_frames(app: &Shared, ui: &BoardWindow, frames: memo_ui::Frames) {
    let weak = Rc::downgrade(app);
    ui.on_frame_outs({
        let f = frames.clone();
        move |id, outs| {
            f.outs.borrow_mut().insert(id, outs);
        }
    });
    ui.on_frame_born({
        let f = frames.clone();
        move |id, outs| {
            f.outs.borrow_mut().insert(id, outs);
            f.born(id);
        }
    });
    ui.on_frame_cmd_done({
        let f = frames.clone();
        move |id| {
            f.command_done(id);
        }
    });
    macro_rules! fwd {
        ($on:ident, $h:ident ($($a:ident),*)) => {
            ui.$on({
                let weak = weak.clone();
                move |id $(, $a)*| $h(&weak, id $(, $a)*)
            });
        };
    }
    fwd!(on_frame_alpha_chosen, on_memo_alpha_chosen(alpha));
    fwd!(on_frame_save_as, on_memo_save_as(name));
    fwd!(on_frame_line_start, on_memo_line_start(line, cursor));
    fwd!(on_frame_edit_here, on_memo_edit_here(line, off));
    fwd!(on_frame_source_offset, on_memo_source_offset(line, off));
    fwd!(on_frame_row_geom, on_memo_row_geom(k, y, h));
    fwd!(on_frame_gutter, on_memo_gutter(kind, y));
    fwd!(on_frame_line_edited, on_memo_line_edited(text));
    fwd!(on_frame_line_key, on_memo_line_key(key, anchor, cursor));
    fwd!(on_frame_undo_delete, on_memo_undo_delete());
    fwd!(on_frame_edited, on_memo_edited(text));
    fwd!(on_frame_new_memo, on_memo_new_memo());
    fwd!(on_frame_hide_memo, on_memo_hide_memo());
    fwd!(on_frame_menu_chose, on_memo_menu_chose(what));
    fwd!(on_frame_toggle_task, on_memo_toggle_task(line));
    fwd!(on_frame_command, on_memo_command(cmd, anchor, cursor));
    fwd!(on_frame_render_now, on_memo_render_now());
    fwd!(on_frame_view_chosen, on_memo_view_chosen(rendered));
    fwd!(on_frame_outside_choice, on_memo_outside_choice(theirs));
    fwd!(on_frame_lock_answer, on_memo_lock_answer(what, p1, p2));
    ui.on_frame_focus_changed({
        let weak = weak.clone();
        move |id, focused| {
            on_memo_focus_changed(&weak, id, focused);
            if focused && let Some(app) = weak.upgrade() {
                let ui = app
                    .try_borrow()
                    .ok()
                    .and_then(|a| a.win(id).map(|i| a.wins[i].ui.clone_strong()));
                if let Some(MemoUi::Frame(f)) = ui {
                    f.frames.raise(id);
                    save_frame_z(&app, id);
                }
            }
        }
    });
    ui.on_frame_long_press({
        let weak = weak.clone();
        move |id, x, y| {
            let Some(app) = weak.upgrade() else { return };
            let ui = app
                .try_borrow()
                .ok()
                .and_then(|a| a.win(id).map(|i| a.wins[i].ui.clone_strong()));
            if let Some(ui) = ui {
                open_context_menu(&ui, (f64::from(x), f64::from(y)));
            }
        }
    });
    ui.on_frame_move_by({
        let weak = weak.clone();
        move |id, dx, dy, _first| {
            if let Some(app) = weak.upgrade() {
                frame_move_by(&app, id, dx, dy);
            }
        }
    });
    ui.on_frame_move_end({
        let weak = weak.clone();
        move |id| {
            if let Some(app) = weak.upgrade() {
                frame_move_end(&app, id);
            }
        }
    });
    ui.on_frame_edge_drag({
        let weak = weak.clone();
        move |id, ex, ey, dx, dy, first| {
            if let Some(app) = weak.upgrade() {
                frame_resize_by(&app, id, ex, ey, dx, dy, first);
            }
        }
    });
    ui.on_frame_open_link(|_, url| {
        let u = url.to_lowercase();
        if u.starts_with("http://") || u.starts_with("https://") || u.starts_with("mailto:") {
            crate::platform::open_url(&url);
        }
    });
}

fn wire_board(app: &Shared, ui: &BoardWindow, id: i32) {
    {
        use crate::platform::native::Event;
        let weak_ui = ui.as_weak();
        let weak_app = Rc::downgrade(app);
        crate::platform::native::on_event(ui.window(), move |_, ev| {
            match *ev {
                Event::Focused(true) => toast_follows(&weak_app, Some(id)),
                // A press on the desktop or another window closes the
                // pop-ups, the frames' too.
                Event::Focused(false) => {
                    if let Some(ui) = weak_ui.upgrade() {
                        ui.invoke_close_popups();
                    }
                    if let Some(app) = weak_app.upgrade()
                        && let Ok(a) = app.try_borrow()
                        && let Some(bi) = a.bw(id)
                    {
                        for c in a.boards[bi].frames.model.iter() {
                            if c.menu_open || c.ctx_open {
                                MemoUi::Frame(memo_ui::Frame {
                                    board: a.boards[bi].ui.clone_strong(),
                                    frames: a.boards[bi].frames.clone(),
                                    id: c.id,
                                })
                                .close_popups();
                            }
                        }
                    }
                }
                // A right press on a frame's body: its glass menu (caught
                // before the editor sees it, as a memo window's).
                Event::RightPress(x, y) => {
                    let Some(app) = weak_app.upgrade() else {
                        return false;
                    };
                    let Ok(a) = app.try_borrow() else {
                        return false;
                    };
                    let Some((ui, at)) = frame_at(&a, id, (x, y)) else {
                        return false;
                    };
                    drop(a);
                    return open_context_menu(&ui, (f64::from(at.0), f64::from(at.1)));
                }
                Event::RightRelease => {
                    // Only when its press opened a frame's menu.
                    let Some(app) = weak_app.upgrade() else {
                        return false;
                    };
                    let Ok(a) = app.try_borrow() else {
                        return false;
                    };
                    return a
                        .bw(id)
                        .is_some_and(|bi| a.boards[bi].frames.model.iter().any(|c| c.ctx_open));
                }
                // Its menu does not stay behind; resized, its memos stay
                // inside (after this event, outside any borrow of the app).
                Event::Moved | Event::Resized => {
                    let resized = matches!(*ev, Event::Resized);
                    let weak_app = weak_app.clone();
                    slint::Timer::single_shot(Duration::ZERO, move || {
                        if let Some(app) = weak_app.upgrade() {
                            if app.borrow().menu_for.is_some_and(|(b, _)| b == id) {
                                close_menu(&app);
                            }
                            if resized {
                                place_board_memos(&app);
                            }
                        }
                    });
                }
                _ => {}
            }
            false
        });
    }
    let frames = app
        .borrow()
        .bw(id)
        .map(|i| app.borrow().boards[i].frames.clone())
        .unwrap_or_default();
    wire_frames(app, ui, frames);
    let weak = Rc::downgrade(app);
    let up = move || weak.upgrade();
    // This board's window and folder now (renames keep the id).
    let me = move |app: &Shared| -> Option<(BoardWindow, String)> {
        let a = app.borrow();
        let i = a.bw(id)?;
        Some((a.boards[i].ui.clone_strong(), a.boards[i].folder.clone()))
    };
    ui.on_board_lock_answer({
        let up = up.clone();
        move |what, p1, _| {
            if let Some(app) = up() {
                on_board_lock_answer(&app, id, &what, &p1);
            }
        }
    });
    ui.on_area_menu({
        let up = up.clone();
        move |x, y| {
            let Some(app) = up() else { return };
            let e = |id: &str, label: &str| MenuEntry {
                id: id.into(),
                label: t(label).into(),
                ..Default::default()
            };
            let sep = || MenuEntry {
                separator: true,
                ..Default::default()
            };
            let danger = MenuEntry {
                id: "delete-board".into(),
                label: t("Delete board").into(),
                danger: true,
                ..Default::default()
            };
            let locked = me(&app).is_some_and(|(_, f)| app.borrow_mut().store.board_locked(&f));
            let items = vec![
                e("new-here", "New memo"),
                sep(),
                e("rename-board", "Rename board"),
                e("colour", "Color and opacity"),
                if locked {
                    e("unlock-board", "Unlock board")
                } else {
                    e("lock-board", "Lock board")
                },
                sep(),
                danger,
            ];
            // The menu's left edge at the pointer.
            open_menu(
                &app,
                id,
                "area",
                with_keys(items),
                (x - 16.0, y + 6.0 - 8.0),
                false,
            );
        }
    });
    ui.on_rename({
        let up = up.clone();
        move |name| {
            if let Some(app) = up() {
                rename_board(&app, id, &name);
            }
        }
    });
    ui.on_confirm_chose({
        let up = up.clone();
        move |y| {
            let Some(app) = up() else { return };
            let Some((b, _)) = me(&app) else { return };
            // A click on the fading dialog or its shade after it was
            // answered says nothing.
            let cid = b.get_confirm_id().to_string();
            if cid.is_empty() {
                return;
            }
            b.set_confirm_id("".into());
            board_confirm(&app, id, &cid, y);
        }
    });
    // The board's colour (board.json `bg`, so it travels with the folder).
    ui.on_colour_chosen({
        let up = up.clone();
        move |i| {
            let Some(app) = up() else { return };
            let Some((_, folder)) = me(&app) else { return };
            let Some(bg) = usize::try_from(i)
                .ok()
                .and_then(|k| glasslet_memo_core::TINTS.get(k))
            else {
                return;
            };
            {
                let mut a = app.borrow_mut();
                a.store.board_mut(&folder).bg = (*bg).into();
                let _ = a.store.save_board(&folder);
            }
            refresh_board(&app, id);
        }
    });
    // The glass's opacity, this machine's (as a memo window's).
    ui.on_alpha_chosen({
        let up = up.clone();
        move |alpha| {
            let Some(app) = up() else { return };
            let Some((_, folder)) = me(&app) else { return };
            let mut a = app.borrow_mut();
            a.prefs.boards.entry(folder).or_default().alpha = Some(f64::from(alpha));
            a.save_prefs();
        }
    });
    ui.on_search({
        let up = up.clone();
        move |_| {
            if let Some(app) = up() {
                // Looked up first: the shared borrow must end before the
                // mutable one (it crashed the app, 기현님).
                let i = app.borrow().bw(id);
                if let Some(i) = i {
                    app.borrow_mut().boards[i].hit = 0;
                }
                refresh_board(&app, id);
            }
        }
    });
    ui.on_toast_action({
        let up = up.clone();
        move |tid, action| {
            if let Some(app) = up() {
                toast_action(&app, tid, &action);
            }
        }
    });
    ui.on_next_hit({
        let up = up.clone();
        move |_| {
            let Some(app) = up() else { return };
            let next = {
                let mut a = app.borrow_mut();
                let Some(i) = a.bw(id) else { return };
                let b = &mut a.boards[i];
                if b.hits.is_empty() {
                    return;
                }
                b.hit = (b.hit + 1) % b.hits.len();
                b.hits[b.hit].clone()
            };
            refresh_board(&app, id);
            // The next match comes to the front.
            let w = app
                .borrow()
                .win_of(&next)
                .map(|i| app.borrow().wins[i].ui.clone_strong());
            if let Some(w) = w {
                w.bring_to_front();
            }
        }
    });
    ui.on_header({
        let up = up.clone();
        move |what, x, y| {
            let Some(app) = up() else { return };
            let Some((b, folder)) = me(&app) else { return };
            // Any header button closes an open menu; its own button again
            // only closes it.
            let was_hidden = menu_was(&app, id, "hidden");
            close_menu(&app);
            match what.as_str() {
                "hidden" if was_hidden => {}
                "hidden" => hidden_menu(&app, id, &folder, x, y),
                "help" => show_page(&app, "help"),
                "settings" => show_page(&app, "settings"),
                "sync" => sync_key(&app),
                "hide-locked" => hide_locked_asked(&app),
                "look" => look_next(&app),
                "on-top" => {
                    let mut a = app.borrow_mut();
                    let e = a.prefs.boards.entry(folder).or_default();
                    e.on_top = !e.on_top;
                    let on = e.on_top;
                    a.save_prefs();
                    b.set_on_top(on);
                    apply_on_top(b.window(), on);
                }
                "new" => new_memo(&app, None, Some(&folder)),
                "list-toggle" => toggle_list(&app),
                "maximize" => {
                    let a = app.borrow();
                    if let Some(bw) = a.boards.iter().find(|x| x.id == id) {
                        let w = bw.ui.window();
                        bw.big.choose(crate::platform::native::Big::Max);
                        bw.big.set(w, !w.is_maximized());
                    }
                }
                "minimize" => {
                    b.window().set_minimized(true);
                }
                "close" => hide_board(&app, id),
                _ => {}
            }
        }
    });
    ui.window().on_close_requested({
        let up = up.clone();
        move || {
            if let Some(app) = up() {
                hide_board(&app, id);
            }
            slint::CloseRequestResponse::KeepWindowShown
        }
    });
    ui.on_popup_chose({
        let up = up.clone();
        move |choice| {
            let Some(app) = up() else { return };
            let Some((b, folder)) = me(&app) else { return };
            match choice.as_str() {
                "new-here" => b.invoke_header("new".into(), 0.0, 0.0),
                "show-hidden" => {
                    let paths = hidden_of(&app.borrow(), &folder);
                    for p in paths {
                        open_memo(&app, &p, false);
                    }
                    app.borrow_mut().board_stale = true;
                    refresh_board(&app, id);
                }
                c if c.starts_with("show:") => {
                    open_memo(&app, &c[5..], true);
                    refresh_board(&app, id);
                }
                "rename-board" => b.invoke_start_rename(),
                "colour" => b.set_glass_open(true),
                "delete-board" => ask_delete_board(&app, &folder, id),
                "lock-board" => board_lock(&app, &folder, true),
                "unlock-board" => board_lock(&app, &folder, false),
                _ => {}
            }
        }
    });
    ui.on_move_by({
        let up = up.clone();
        move |dx, dy, first| {
            if let Some(app) = up() {
                let a = app.borrow();
                if let Some(i) = a.bw(id) {
                    a.boards[i]
                        .mover
                        .move_by(a.boards[i].ui.window(), dx, dy, first);
                }
            }
        }
    });
    ui.on_resize_by({
        let up = up.clone();
        move |ex, ey, dx, dy, first, mw, mh, xw, xh| {
            if let Some(app) = up() {
                let a = app.borrow();
                if let Some(i) = a.bw(id) {
                    a.boards[i].mover.resize_within(
                        a.boards[i].ui.window(),
                        drag::Resize {
                            edge: (ex, ey),
                            dx,
                            dy,
                            first,
                            bounds: None,
                            min: (mw, mh),
                            max: (xw, xh),
                        },
                    );
                }
            }
        }
    });
}

/// The hidden memos of a board (newest first).
fn hidden_of(a: &App, folder: &str) -> Vec<String> {
    let mut v: Vec<&glasslet_memo_core::store::Memo> = a
        .store
        .memos
        .iter()
        .filter(|m| {
            m.board() == folder
                && a.prefs
                    .memos
                    .get(&m.path)
                    .is_some_and(|p| p.state == WinState::Hidden)
        })
        .collect();
    v.sort_by_key(|m| std::cmp::Reverse(m.modified));
    v.into_iter().map(|m| m.path.clone()).collect()
}

/// The hidden memos of a board as a menu under its header button: one
/// picked shows again (and takes the keys), or all of them.
fn hidden_menu(app: &Shared, id: i32, folder: &str, x: f32, y: f32) {
    let items = {
        let a = app.borrow();
        let short = |s: &str, n: usize| {
            if s.chars().count() > n {
                format!("{}…", s.chars().take(n).collect::<String>())
            } else {
                s.to_string()
            }
        };
        let mut items: Vec<MenuEntry> = hidden_of(&a, folder)
            .iter()
            .filter_map(|p| a.store.memos.iter().find(|m| &m.path == p))
            .map(|m| {
                let title = m.title();
                let label = if title.trim().is_empty() {
                    t("Untitled").to_string()
                } else {
                    short(title.trim(), 24)
                };
                // The next line with words, so two memos with one title differ.
                let next = if m.locked { "" } else { m.text.as_str() }
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .nth(1)
                    .unwrap_or("");
                let next = next.trim_start_matches(['#', '-', '*', '>', ' ']);
                MenuEntry {
                    id: format!("show:{}", m.path).into(),
                    label: label.into(),
                    caption: short(next, 32).into(),
                    ..Default::default()
                }
            })
            .collect();
        if items.len() > 1 {
            items.push(MenuEntry {
                separator: true,
                ..Default::default()
            });
            items.push(MenuEntry {
                id: "show-hidden".into(),
                label: t("Show all").into(),
                ..Default::default()
            });
        }
        items
    };
    if items.is_empty() {
        return;
    }
    // Under the button, its right edge at the button's.
    open_menu(app, id, "hidden", items, (x - 236.0, y + 6.0 - 8.0), true);
}

/// Whether `kind` of board `id` is open, or closed a moment ago by the
/// press that is asking now (it took the keys from the menu).
fn menu_was(app: &Shared, id: i32, kind: &str) -> bool {
    let a = app.borrow();
    a.menu_for.is_some_and(|(b, k)| b == id && k == kind)
        || a.menu_shut.is_some_and(|(t, b, k)| {
            b == id && k == kind && t.elapsed() < Duration::from_millis(400)
        })
}

/// Open a board's menu at `at` (logical px in the board window: the menu
/// window's top left) in its own window, kept above the board and taking
/// the keys. `right`: placed by its right edge when the screen is short.
fn open_menu(
    app: &Shared,
    id: i32,
    kind: &'static str,
    items: Vec<MenuEntry>,
    at: (f32, f32),
    right: bool,
) {
    close_menu(app);
    let (board, tint) = {
        let a = app.borrow();
        let Some(bi) = a.bw(id) else { return };
        (a.boards[bi].ui.clone_strong(), a.boards[bi].ui.get_tint())
    };
    // (Taken out first: the match must not hold the app borrowed.)
    let made = app
        .borrow()
        .menu
        .as_ref()
        .map(slint::ComponentHandle::clone_strong);
    let menu = if let Some(m) = made {
        m
    } else {
        let Ok(m) = MenuWindow::new() else { return };
        m.set_mobile(platform::MOBILE);
        let weak = Rc::downgrade(app);
        m.on_chose(move |choice| {
            let weak = weak.clone();
            // Out of the menu's own callback first.
            slint::Timer::single_shot(Duration::ZERO, move || {
                let Some(app) = weak.upgrade() else { return };
                let owner = app.borrow().menu_for;
                close_menu(&app);
                let board = owner.and_then(|(b, _)| {
                    app.borrow()
                        .bw(b)
                        .map(|i| app.borrow().boards[i].ui.clone_strong())
                });
                if let Some(b) = board {
                    b.invoke_popup_chose(choice);
                }
            });
        });
        let weak = Rc::downgrade(app);
        m.on_dismiss(move || {
            let weak = weak.clone();
            slint::Timer::single_shot(Duration::ZERO, move || {
                let Some(app) = weak.upgrade() else { return };
                let owner = app.borrow().menu_for;
                close_menu(&app);
                // The keys back to the board.
                if let Some(b) = owner.and_then(|(b, _)| {
                    app.borrow()
                        .bw(b)
                        .map(|i| app.borrow().boards[i].ui.clone_strong())
                }) {
                    bring_to_front(b.window());
                    b.invoke_focus_keys();
                }
            });
        });
        {
            use crate::platform::native::Event;
            let weak = Rc::downgrade(app);
            crate::platform::native::on_event(m.window(), move |_, ev| {
                let Some(app) = weak.upgrade() else {
                    return false;
                };
                match *ev {
                    // Whether it had the keys is read now, at the event: a new
                    // window reports a loss before it gets them.
                    Event::Focused(true) => {
                        if let Ok(mut a) = app.try_borrow_mut()
                            && a.menu_for.is_some()
                        {
                            a.menu_focused = true;
                        }
                    }
                    // Another window took the keys: the menu closes.
                    Event::Focused(false) => {
                        let had = app
                            .try_borrow_mut()
                            .is_ok_and(|mut a| std::mem::take(&mut a.menu_focused));
                        if had {
                            let weak = weak.clone();
                            slint::Timer::single_shot(Duration::ZERO, move || {
                                let Some(app) = weak.upgrade() else { return };
                                let owner = app.borrow().menu_for;
                                if let Some((b, k)) = owner {
                                    app.borrow_mut().menu_shut = Some((Instant::now(), b, k));
                                    close_menu(&app);
                                }
                            });
                        }
                    }
                    _ => {}
                }
                false
            });
        }
        app.borrow_mut().menu = Some(m.clone_strong());
        m
    };
    ui_words(menu.global::<UiTxt>());
    look_into(menu.global::<Look>());
    menu.set_tint(tint);
    menu.global::<Motion>().set_on(app.borrow().prefs.motion);
    // Its height: the entries (as PopupMenu draws them), at most 420 px
    // (it scrolls), and room for the shadow.
    let rows: f32 = items
        .iter()
        .map(|e| {
            if e.separator {
                9.0
            } else if e.caption.is_empty() {
                34.0
            } else {
                46.0
            }
        })
        .sum();
    let h = (rows + 12.0).min(420.0) + 8.0 + 24.0;
    menu.set_items(ModelRc::new(VecModel::from(items)));
    menu.set_open(false);
    menu.window().set_size(slint::LogicalSize::new(252.0, h));
    {
        let mut a = app.borrow_mut();
        a.menu_for = Some((id, kind));
        a.menu_shut = None;
        a.menu_focused = false;
    }
    board.set_hidden_menu(kind == "hidden");
    board.set_menu_open(true);
    let Some((bx, by, _, _)) = drag::outer_rect(board.window()) else {
        return;
    };
    let k = crate::platform::native::scale_factor(board.window());
    let px = |v: f32| to_int::<i32>((f64::from(v) * k).round());
    let (mut x, mut y) = (bx + px(at.0), by + px(at.1));
    // On the screen: a menu at the screen's right or bottom edge opens
    // to the other side.
    if let Some((mx, my, mw, mh)) = drag::monitor_at(board.window(), x, y) {
        let (w, hh) = (px(252.0), px(h));
        if x + w > mx + to_int::<i32>(mw) {
            x = if right {
                mx + to_int::<i32>(mw) - w
            } else {
                x - w + px(32.0)
            };
        }
        if y + hh > my + to_int::<i32>(mh) {
            y = (my + to_int::<i32>(mh) - hh).max(my);
        }
        x = x.max(mx);
    }
    // Created at its place (no flash elsewhere first).
    drag::place(menu.window(), x, y);
    let _ = menu.show();
    when_ready(&menu, move |m| {
        crate::platform::window::keep_above(m.window(), Some(board.window()));
        drag::place(m.window(), x, y);
        bring_to_front(m.window());
        m.set_open(true);
    });
}

/// Close the board menu (if open) and unlight its board's button.
fn close_menu(app: &Shared) {
    let (menu, owner) = {
        let mut a = app.borrow_mut();
        (
            a.menu.as_ref().map(slint::ComponentHandle::clone_strong),
            a.menu_for.take(),
        )
    };
    if let Some(m) = menu {
        m.set_open(false);
        // After its fade out, unless it opened again meanwhile.
        let w = m.as_weak();
        slint::Timer::single_shot(
            Duration::from_millis(if app.borrow().prefs.motion { 170 } else { 0 }),
            move || {
                if let Some(m) = w.upgrade()
                    && !m.get_open()
                {
                    let _ = m.hide();
                }
            },
        );
    }
    if let Some((b, _)) = owner {
        let ui = app
            .borrow()
            .bw(b)
            .map(|i| app.borrow().boards[i].ui.clone_strong());
        if let Some(ui) = ui {
            ui.set_menu_open(false);
            ui.set_hidden_menu(false);
        }
    }
}

/// Close a board: its memos go with it (still shown memos of the board,
/// back when it opens again). Its window goes.
fn hide_board(app: &Shared, id: i32) {
    if app.borrow().menu_for.is_some_and(|(b, _)| b == id) {
        close_menu(app);
    }
    remember_geometry(app);
    let gone = {
        let mut a = app.borrow_mut();
        let Some(i) = a.bw(id) else { return };
        let b = a.boards.remove(i);
        if let Some(e) = a.prefs.boards.get_mut(&b.folder) {
            e.open = false;
        }
        a.save_prefs();
        b
    };
    let _ = gone.ui.hide();
    place_board_memos(app);
    quit_if_nothing_shown(app);
}

// ---------------------------------------------------------------- outside changes

/// The folder changed outside the app (an editor, a sync, the CLI): take
/// it in. A file renamed outside keeps its window (same text, gone + new).
fn apply_scan(app: &Shared, started: Instant, listing: glasslet_memo_core::store::Listing) {
    let boards_changed = app.borrow_mut().store.reload_changed_boards();
    let changes = app.borrow_mut().store.apply_if_fresh(started, listing);
    if boards_changed || !changes.is_empty() {
        sync::outside_change(app);
    }
    if changes.is_empty() {
        if boards_changed {
            let mut a = app.borrow_mut();
            a.list_stale = true;
            a.board_stale = true;
            drop(a);
            // A board locked elsewhere: its plain memos lock here.
            lock_strays(app);
        }
        return;
    }
    for c in &changes {
        match c {
            Change::Added(_) => {}
            // Renamed or moved outside: the window and its place follow.
            Change::Renamed(from, to) => {
                let mut a = app.borrow_mut();
                a.prefs.rename(from, to);
                remind::moved(from, to);
                a.prepared.remove(from);
                if let Some(i) = a.win_of(from) {
                    a.wins[i].path.clone_from(to);
                }
            }
            Change::Changed(p) => {
                let i = app.borrow().win_of(p);
                if let Some(i) = i {
                    let (ui, dirty) = {
                        let a = app.borrow();
                        (a.wins[i].ui.clone_strong(), a.wins[i].dirty)
                    };
                    let (text, sealed, locked) = {
                        let mut a = app.borrow_mut();
                        let locked = a.store.get(p).is_some_and(|m| m.locked);
                        let (t, s) = a.shown_text(p).unwrap_or_default();
                        (t, s, locked)
                    };
                    ui.set_locked(locked);
                    // Locked elsewhere while the lock is shut here: hidden.
                    if sealed && !dirty {
                        ui.set_lock_ask(sealed_heading(&app.borrow(), p), "".into());
                        ui.set_lock_stage(1);
                        ui.set_read_only(true);
                    }
                    // Unlocked elsewhere: the question goes, the text shows.
                    let asked = app
                        .borrow()
                        .lock_ask
                        .is_some_and(|(w, _)| app.borrow().wins.get(i).is_some_and(|x| x.id == w));
                    if !locked && !sealed && ui.get_lock_stage() == 1 && !asked {
                        let lossy = app.borrow().store.get(p).is_some_and(|m| m.lossy);
                        ui.set_lock_stage(0);
                        ui.set_lock_can_cancel(false);
                        ui.set_read_only(lossy);
                    }
                    if text == ui.get_source().as_str() {
                        continue;
                    }
                    if dirty {
                        ui.set_outside_change(true);
                        app.borrow_mut().wins[i].held = true;
                    } else {
                        ui.set_source(text.clone().into());
                        ui.set_edit_line(-1);
                        ui.set_lines(view::md_lines(&text, ui.get_tint().accent, 400));
                        sync_src_lines(&ui);
                        let hide = app.borrow().prefs.lock.hide_titles;
                        ui.set_memo_title(win_title(ui.get_locked(), hide, &text).into());
                    }
                }
            }
            // Deleted outside. A window on the desktop never just goes: it
            // asks (Keep mine writes it back, Load theirs closes it).
            Change::Removed(p) => {
                let open = app.borrow().win_of(p);
                let mut a = app.borrow_mut();
                a.prepared.remove(p);
                match open {
                    Some(i) if a.wins[i].ui.is_visible() || a.wins[i].dirty => {
                        a.wins[i].held = true;
                        a.wins[i].dirty = true;
                        a.wins[i].ui.set_outside_change(true);
                    }
                    Some(i) => {
                        let w = a.wins.remove(i);
                        let _ = w.ui.hide();
                        w.ui.forget();
                        a.prefs.memos.remove(p);
                    }
                    None => {
                        a.prefs.memos.remove(p);
                    }
                }
            }
        }
    }
    // Plain memos synced into a locked board lock while the lock is open.
    lock_strays(app);
    let mut a = app.borrow_mut();
    a.save_prefs();
    a.list_stale = true;
    a.board_stale = true;
}

// ---------------------------------------------------------------- one instance

mod autostart {
    /// Start at login, memo windows where they were (MEMO-DESIGN §2).
    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn set(on: bool) {
        // In Flatpak XDG_CONFIG_HOME is the sandbox's own; the session
        // reads the host's ~/.config/autostart (the manifest grants
        // --filesystem=xdg-config/autostart:create).
        let flatpak = std::env::var_os("FLATPAK_ID").is_some();
        let Some(dir) = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|_| !flatpak)
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config"))
            })
        else {
            return;
        };
        let name = format!("{}.desktop", super::APP_ID);
        let file = dir.join("autostart").join(name);
        if !on {
            let _ = std::fs::remove_file(file);
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        if super::dev_build(&exe) {
            return;
        }
        // Flatpak starts through its own launcher; an AppImage
        // through its file (current_exe is inside a mount that goes away).
        let exec = if flatpak {
            // One Flatpak holds the whole Suite (io.github.from104.glasslet).
            let id =
                std::env::var("FLATPAK_ID").unwrap_or_else(|_| "io.github.from104.glasslet".into());
            format!("flatpak run --command=glasslet-memo {id} --autostart")
        } else if let Some(img) = std::env::var_os("APPIMAGE") {
            format!("\"{}\" --autostart", std::path::Path::new(&img).display())
        } else {
            format!("\"{}\" --autostart", exe.display())
        };
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=Glasslet Memo\nExec={exec}\nIcon={}\nX-GNOME-Autostart-enabled=true\nNoDisplay=false\n",
            super::APP_ID
        );
        let _ = glasslet_memo_core::write_atomic(&file, &text);
    }

    #[cfg(windows)]
    pub fn set(on: bool) {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut cmd = std::process::Command::new("reg");
        if on {
            let Ok(exe) = std::env::current_exe() else {
                return;
            };
            if super::dev_build(&exe) {
                return;
            }
            cmd.args([
                "add",
                key,
                "/v",
                "Glasslet Memo",
                "/t",
                "REG_SZ",
                "/d",
                &format!("\"{}\" --autostart", exe.display()),
                "/f",
            ]);
        } else {
            cmd.args(["delete", key, "/v", "Glasslet Memo", "/f"]);
        }
        // reg.exe is a console program: no console window flashing up.
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = cmd.creation_flags(CREATE_NO_WINDOW).output();
    }

    #[cfg(target_os = "macos")]
    pub fn set(_on: bool) {}
}

/// A build run from cargo's `target` folder: never registered to start at
/// login (an installed Glasslet Memo registers itself). macOS has no
/// autostart here, so nothing asks it there.
#[cfg(not(target_os = "macos"))]
fn dev_build(exe: &std::path::Path) -> bool {
    exe.components().any(|c| c.as_os_str() == "target")
}

// ---------------------------------------------------------------- start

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
    // Held until the app ends.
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
    store.vault.hide_titles = prefs.lock.hide_titles;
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
            autostart::set(a.prefs.general.autostart);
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
    /// Every English text the windows or Rust show has its Korean.
    #[test]
    fn every_word_is_translated() {
        let tsv = include_str!("../../glasslet-memo-core/src/strings.tsv");
        let keys: std::collections::HashSet<&str> = tsv
            .lines()
            .filter(|l| !l.starts_with("##"))
            .filter_map(|l| l.split('\t').next())
            .collect();
        let sources = [
            include_str!("main.rs"),
            include_str!("../ui/memo.slint"),
            include_str!("../ui/list.slint"),
            include_str!("../ui/board.slint"),
            include_str!("../ui/parts.slint"),
        ];
        let mut missing = Vec::new();
        for src in sources {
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
            for part in sources[0].split(marker).skip(1) {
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

// The drop zone (over_anchor).
#[cfg(test)]
mod drop_tests {
    use super::over_anchor;

    #[test]
    fn anchor_zone_is_the_title_row() {
        // Board at y 100; header row 100..148 (area top); anchor 400..700.
        let anchor = (400, 110, 300, 28);
        let header = (100, 148);
        // A board memo pushed against the area's top, under the anchor: hot.
        assert!(over_anchor((450, 148, 260), anchor, header, 1.0));
        // A title height lower (the old zone reached 72 px below): not.
        assert!(!over_anchor((450, 160, 260), anchor, header, 1.0));
        assert!(!over_anchor((450, 200, 260), anchor, header, 1.0));
        // A desktop memo whose title is on the header row: hot.
        assert!(over_anchor((450, 90, 260), anchor, header, 1.0));
        // Wholly above the board: not.
        assert!(!over_anchor((450, 40, 260), anchor, header, 1.0));
        // Beside the anchor: not.
        assert!(!over_anchor((150, 148, 260), anchor, header, 1.0));
        // Scaled: the same in logical pixels.
        assert!(over_anchor(
            (900, 296, 520),
            (800, 220, 600, 56),
            (200, 296),
            2.0
        ));
        assert!(!over_anchor(
            (900, 330, 520),
            (800, 220, 600, 56),
            (200, 296),
            2.0
        ));
    }
}
