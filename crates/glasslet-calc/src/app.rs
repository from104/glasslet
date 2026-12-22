//! The app's state, its pages and its calculator mode.

use std::path::PathBuf;

use glasslet_calc_core::currency::Rates;
use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::formula::Input;
use glasslet_calc_core::i18n::t;
use glasslet_calc_core::keys::{Mode, Shift};
use glasslet_calc_core::{Calculator, Record, radix};
use glasslet_num::{to_index, to_int};

use super::platform;
use super::platform::TextClipboard;

/// Deferred saves, for when `.lock` was briefly held by another process.
#[derive(Default)]
pub struct Unsaved {
    /// Settings and history.
    pub files: bool,
    pub rates: bool,
}

/// What the view still has to do after an action.
#[derive(Default)]
pub struct After {
    /// Move the keyboard into the picker after the next refresh.
    pub focus_picker: bool,
    /// Open the formula field after the next refresh (record → formula).
    pub edit_formula: bool,
    /// The language setting changed: refresh the view's text.
    pub lang_changed: bool,
}

pub struct App {
    /// Settings and history over Google Drive (SUITE-SYNC-DESIGN §6).
    pub settings_sync: glasslet_settings_sync::auto::Auto,
    pub calc: Calculator,
    pub shift: Shift,
    pub prefs: Prefs,
    pub query: String,
    /// What is on disk, to skip writes that change nothing.
    pub saved: (String, String),
    /// Baseline prefs and records matching `saved`, for 3-way merge on concurrent CLI writes.
    pub saved_prefs: Prefs,
    pub saved_records: Vec<Record>,
    pub unsaved: Unsaved,
    /// A write on its way to the disk (`store.rs`).
    pub writing: Option<super::store::Writing>,
    /// Last seen file mtimes (settings, history, rates) to detect CLI edits.
    pub mtimes: (
        Option<std::time::SystemTime>,
        Option<std::time::SystemTime>,
        Option<std::time::SystemTime>,
    ),
    /// Kept alive: on X11 and Wayland the copied text lives as long as this.
    pub clipboard: platform::Clipboard,
    pub dir: Option<PathBuf>,
    /// What the open picker chooses, and its search text.
    pub picker: Option<Pick>,
    pub pick_query: String,
    pub after: After,
    pub formula: Input,
    /// The page beside or instead of the calculator ("" = none).
    pub page: String,
    /// The pages Back returns to, the last on top (History → Settings →
    /// Back = History).
    pub page_back: Vec<String>,
    /// History records picked (Ctrl/Shift+click, Ctrl+A) and the click a
    /// Shift+click ranges from.
    pub picked: std::collections::BTreeSet<u64>,
    pub pick_anchor: Option<u64>,
    pub page_query: String,
    /// What the view showed last, to pick the transition (mode, page).
    pub shown: std::cell::RefCell<(Option<Mode>, String)>,
    /// Help sections that are open.
    pub doc_open: std::collections::HashSet<String>,
    /// Always-on-top as last given to the window.
    #[cfg(not(target_os = "android"))]
    pub on_top_applied: Option<bool>,
    pub rates: Rates,
    /// A fetch is running.
    pub fetching: bool,
    /// A yes/no question to show (`QCalc` dialog): "clear", "import".
    pub confirm: Option<String>,
    /// `QCalc`'s tips dialog, and the tip it shows.
    pub tips_open: bool,
    pub tip_index: usize,
    /// The key place whose shift function just ran (`QCalc` action tooltip).
    pub act: std::cell::Cell<Option<usize>>,
    pub act_seq: std::cell::Cell<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// The ≡ menu: modes and pages.
    Menu,
    Settings,
    /// Keyboard shortcuts of the current mode (read-only list).
    Keys,
    Tint,
    CurFrom,
    CurTo,
    /// Formula functions and constants (`?`).
    Help,
    Category,
    UnitFrom,
    UnitTo,
}

/// Modes ported so far, in `QCalc`'s tab order.
pub const MODES: [(Mode, &str); 5] = [
    (Mode::Standard, "Calc"),
    (Mode::Unit, "Unit"),
    (Mode::Currency, "Currency"),
    (Mode::Radix, "Radix"),
    (Mode::Formula, "Formula"),
];

pub fn mode_available(m: Mode) -> bool {
    MODES.iter().any(|(x, _)| *x == m)
}

impl App {
    /// Show a page ("" = the calculator); the one shown goes on the Back stack.
    pub fn open_page(&mut self, p: &str) {
        if p == self.page {
            return;
        }
        if p.is_empty() {
            self.page_back.clear();
        } else if !self.page.is_empty() {
            let was = std::mem::take(&mut self.page);
            self.page_back.retain(|x| x != p && *x != was);
            self.page_back.push(was);
        }
        self.page = p.to_string();
    }

    /// Back: the page before, or the calculator.
    pub fn close_page(&mut self) {
        self.page = self.page_back.pop().unwrap_or_default();
        self.picked.clear();
    }

    pub fn mode(&self) -> Mode {
        if mode_available(self.prefs.mode) {
            self.prefs.mode
        } else {
            Mode::Standard
        }
    }

    /// Typing base and word size follow the mode and the radix settings.
    pub fn apply_mode(&mut self) {
        let r = if self.mode() == Mode::Radix {
            self.prefs.radix.source
        } else {
            10
        };
        self.calc.set_radix(r);
        self.calc.set_word_size(self.prefs.radix.word_size);
    }

    pub fn step_mode(&mut self, by: isize) {
        let i = to_int::<isize>(
            MODES
                .iter()
                .position(|(m, _)| *m == self.mode())
                .unwrap_or(0),
        );
        let n = to_int::<isize>(MODES.len());
        self.prefs.mode = MODES[to_index((i + by) % n + n) % MODES.len()].0;
        self.apply_mode();
    }

    /// A decimal number as the view writes it: in the input base with
    /// grouping in radix mode, else with the number format.
    pub fn num(&self, s: &str) -> String {
        if self.mode() == Mode::Radix && self.prefs.radix.source != 10 {
            self.prefs
                .format_for(Mode::Radix)
                .group(&radix::decimal_text_to(s, self.prefs.radix.source))
        } else {
            self.prefs.format_for(self.mode()).number(s)
        }
    }

    pub fn copy(&mut self, text: &str) -> &'static str {
        if self.clipboard.set(text) {
            self.buzz(1);
            t("Copied")
        } else {
            t("Could not copy")
        }
    }

    pub fn paste_text(&mut self) -> Option<String> {
        self.clipboard.get()
    }

    /// `QCalc`'s haptics (phones; nothing on a desktop): 0 a key, 1 copy or paste.
    pub fn buzz(&self, strength: i32) {
        if self.prefs.haptics {
            platform::haptic(strength);
        }
    }
}
