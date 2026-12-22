//! The app's state: its open windows, its settings and its toasts.

use crate::board::BoardWin;
use crate::board::delete::BoardPrefsSaved;
use crate::lock::win_title;
use crate::memo_ui::MemoUi;
use crate::platform::drag::Mover;
use crate::{ListItem, ListWindow, MenuWindow, Tint, Toast};
use crate::{platform, sync, view};
use glasslet_memo_core::i18n::tf;
use glasslet_memo_core::search::Prepared;
use glasslet_memo_core::store::{Trashed, TrashedBoard};
use glasslet_memo_core::{Prefs, Store};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Save this long after the last key (MEMO-DESIGN §4).
pub const SAVE_AFTER: Duration = Duration::from_millis(500);

/// A deleted memo's window offers Undo this long before it goes.
pub const UNDO_FOR: Duration = Duration::from_secs(5);

pub struct Win {
    pub id: i32,
    pub path: String,
    pub ui: MemoUi,
    pub mover: Mover,
    pub dirty: bool,
    pub edited_at: Instant,
    /// Changed outside while typed in: no autosave until the user chooses.
    pub held: bool,
    /// The last save failed: tried again a little later, said in the window.
    pub failed: bool,
    /// Source view: where each source line lies (y, height), and the line
    /// a margin drag started on.
    pub rows: Vec<(f32, f32)>,
    pub gutter_from: usize,
    /// Deleted, showing Undo until this time.
    pub deleted: Option<(Instant, Trashed)>,
}

pub struct ToastEntry {
    pub toast: Toast,
    pub until: Instant,
}

/// Two presses this close are one double press (the list's board names).
pub const DOUBLE_PRESS: std::time::Duration = std::time::Duration::from_millis(500);

/// What needs building again.
#[derive(Default)]
pub struct Stale {
    /// The list (after saves, scans, renames).
    pub list: bool,
    pub board: bool,
    /// Synced keys were taken into the prefs and the windows still show the
    /// old ones.
    pub prefs: bool,
}

/// Locked memos: when they shut, and what waits for a password.
pub struct LockState {
    /// Locked memos open in this run were last used then (auto-lock).
    pub used: Instant,
    /// A lock or unlock asked in a memo window that waits for the password:
    /// (window id, true = lock).
    pub ask: Option<(i32, bool)>,
    /// The chooser's "New password" waits for one of the passwords first
    /// (the new key joins the recovery key that an open v2 key tells).
    pub new_after: bool,
    /// The lock shuts as soon as no locked memo's text waits for a save.
    pub due: bool,
}

/// The phone's own lock (MEMO-LOCK-DESIGN §9.5).
pub struct Bio {
    /// The phone keeps the keys behind it.
    pub on: bool,
    /// What its prompt is for now: ("open", window id) or ("save", 0).
    pub wait: Option<(&'static str, i32)>,
    pub timer: slint::Timer,
}

pub struct App {
    pub store: Store,
    pub prefs: Prefs,
    /// The short tips dialog in the list window (`glasslet_shell::tips`).
    pub tips: glasslet_shell::tips::Tips,
    pub prefs_file: Option<PathBuf>,
    /// Its folder of settings and inbox (`<config>/memo`).
    pub config_dir: Option<PathBuf>,
    /// Every glass tint (glasslet-ui Tints) and the seven a memo can take.
    pub tints: Vec<Tint>,
    pub memo_tints: ModelRc<Tint>,
    pub wins: Vec<Win>,
    pub next_id: i32,
    pub list: ListWindow,
    pub list_mover: Mover,
    pub list_paths: Vec<String>,
    /// The open boards' windows (several at once).
    pub boards: Vec<BoardWin>,
    pub next_board: i32,
    /// A memo window being dragged near the open board: (its id, 1 in from
    /// the desktop or 2 out of the board), and whether it is over the anchor.
    /// (memo id, 1 in or 2 out, board id, over the anchor).
    pub board_drop: Option<(i32, i32, i32, bool)>,
    /// The glide of a memo dropped into or out of the board (kept alive).
    pub glide: Option<slint::Timer>,
    /// A frame's place goes onto its card when its edge rests.
    pub frame_save: Option<(i32, slint::Timer)>,
    pub prepared: HashMap<String, (u64, usize, Prepared)>,
    pub undo: Vec<Trashed>,
    /// How many of `undo`'s last entries each delete took (a delete of
    /// several picked memos is undone at once).
    pub undo_groups: Vec<usize>,
    /// Deleted boards, for their toast's Undo (newest last).
    /// With each, its memos' settings (shown or hidden, places) as they were.
    pub board_undo: Vec<(TrashedBoard, BoardPrefsSaved)>,
    /// A board delete being asked: its folder and the window asking (a
    /// board window's id, or -1 for the list).
    pub board_ask: Option<(String, i32)>,
    /// The memos picked in the list (by path), and where a Shift range starts.
    pub selected: std::collections::HashSet<String>,
    pub sel_anchor: Option<usize>,
    /// The list's last fold press (place, when): a second one on the same
    /// board within `DOUBLE_PRESS` opens the board instead. Slint's
    /// double-clicked cannot tell, the fold rebuilds the row in between.
    pub last_fold: Option<(String, std::time::Instant)>,
    /// The window that last took the keys: a board's id, or None for the
    /// list. The one toast shows there.
    pub toast_at: Option<i32>,
    /// Where the toasts were last put (as `toast_at`): a focus that lands
    /// there leaves them, so a press on a toast is not cut by a rebuild.
    pub toast_shown: std::cell::Cell<Option<i32>>,
    pub list_model: Rc<VecModel<ListItem>>,
    pub toasts: Vec<ToastEntry>,
    pub toast_seq: i32,
    /// What a pop-up menu is about (a memo's path, a board).
    pub popup_target: String,
    pub confirm_arg: String,
    pub stale: Stale,
    /// A board's menu window (one at a time, made once): over the board's
    /// memo windows, which a menu drawn in the board would lie under.
    pub menu: Option<MenuWindow>,
    /// Whose menu is open: (board id, "hidden" or "area").
    pub menu_for: Option<(i32, &'static str)>,
    /// The last menu closed because it lost the keys: when, and whose. A
    /// press on its own button right after only closes it (toggle).
    pub menu_shut: Option<(Instant, i32, &'static str)>,
    /// The open menu has had the keys (only then does losing them close it).
    pub menu_focused: bool,
    /// A test run (scratch folders): no autostart entry.
    pub scratch: bool,
    pub lock: LockState,
    /// What the list's password dialog is for: "change", or
    /// "lock:FOLDER", "unlock:FOLDER", "new:FOLDER" (a board).
    pub pw_for: String,
    /// Screen locks seen so far (MEMO-LOCK-DESIGN §9.4).
    pub screen_locks: u32,
    pub bio: Bio,
    /// settings.json as this app last wrote or read it.
    pub prefs_mtime: Option<std::time::SystemTime>,
    /// Google Drive sync (MEMO-SYNC-DESIGN).
    pub sync: sync::Sync,
    /// Every app's settings and histories (SUITE-SYNC-DESIGN §6).
    pub settings_sync: glasslet_settings_sync::auto::Auto,
    /// A tray icon is up: closing every window leaves the app there.
    pub has_tray: bool,
    /// A phone: the board whose memos the list shows (a sub-list, entered
    /// and left as a phone's folders are); None for the top list.
    pub list_board: Option<String>,
}

pub type Shared = Rc<RefCell<App>>;

pub type Size = (u32, u32);

pub type Pos = (i32, i32);

pub type MonitorPlace = (String, (f64, f64));

pub fn data_root(prefs: &Prefs) -> PathBuf {
    glasslet_memo_core::data_root(prefs)
}

impl App {
    pub fn save_prefs(&mut self) {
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
            self.stale.prefs = true;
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
    pub fn set_hide_titles(&mut self, hide: bool) {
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
        self.stale.board = true;
        self.stale.list = true;
        for w in self.wins.iter().filter(|w| w.ui.get_locked()) {
            let src = w.ui.get_source();
            w.ui.set_memo_title(win_title(true, hide, &src).into());
        }
    }

    /// The keys that sync between PCs (language, view, animations, rename,
    /// the list's tint) from settings.json when another program changed it.
    /// True when one changed.
    pub fn absorb_prefs(&mut self) -> bool {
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

    pub fn tint_of(&self, name: &str) -> Tint {
        view::tint_named(&self.tints, name)
    }

    pub fn card_tint(&mut self, path: &str) -> String {
        self.store
            .card(path)
            .map_or_else(|| glasslet_memo_core::DEFAULT_TINT.to_string(), |c| c.tint)
    }

    pub fn win(&self, id: i32) -> Option<usize> {
        self.wins.iter().position(|w| w.id == id)
    }

    pub fn win_of(&self, path: &str) -> Option<usize> {
        self.wins
            .iter()
            .position(|w| w.path == path && w.deleted.is_none())
    }

    /// What a memo's window shows: its text, opened when it is locked
    /// (`true`: locked and the lock is not open, nothing to show).
    pub fn shown_text(&mut self, path: &str) -> Option<(String, bool)> {
        let m = self.store.get(path)?;
        if !m.locked {
            return Some((m.text.clone(), false));
        }
        Some(match self.store.plain(path) {
            Ok(t) => {
                self.lock.used = Instant::now();
                (t, false)
            }
            Err(_) => (String::new(), true),
        })
    }

    pub fn prepared(&mut self, path: &str) -> Option<&Prepared> {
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

    pub fn any_visible(&self) -> bool {
        self.wins.iter().any(|w| w.ui.is_visible())
            || self.list.window().is_visible()
            || self.boards.iter().any(|b| b.ui.window().is_visible())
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
    pub fn show_toasts(&self) {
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
