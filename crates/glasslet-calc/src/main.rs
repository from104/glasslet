//! Glasslet — a small, fast glass-panel calculator.
//!
//! The engine is `glasslet-calc-core`; the view is `ui/app.slint`. This file only
//! connects them: key ids to engine calls, keyboard text to key ids, engine
//! state back to the view, plus files and the clipboard.

// No console window behind the app on Windows (release builds).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use glasslet_calc_core::currency::{self, Rates};
use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::formula::{self, Input};
use glasslet_calc_core::history;
use glasslet_calc_core::i18n::{self, t, tf};
use glasslet_calc_core::keys::{self, Mode, Shift};
use glasslet_calc_core::radix;
use glasslet_calc_core::units;
use glasslet_calc_core::{BinaryOp, Calculator, Notice, Record, RecordKind};
use glasslet_shell::paths::{DirLock, app_config_dir, mtime, write_atomic};
use glasslet_shell::time::{datetime, now_ms};
use slint::{Model, ModelRc, SharedString, VecModel};

mod platform;
use platform::{look, open_url};

slint::include_modules!();

/// "Clipboard has no number" (QCalc clipboardIsEmptyOrContainsDataThatCannotBePasted).
const CLIP_BAD: &str = "The clipboard is empty or contains data that cannot be pasted.";

thread_local! {
    /// The toasts on screen (QCalc's Notify at the top).
    static TOASTS: Rc<VecModel<Toast>> = Rc::new(VecModel::default());
    static TOAST_ID: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    /// Hides the memory again 3 s after the result field showed it.
    static MEMORY_TIMER: slint::Timer = slint::Timer::default();
}

/// The light-or-dark modes, as words (glasslet_shell::look).
const LOOK_WORDS: [&str; 3] = [
    if platform::MOBILE {
        "Follow the system"
    } else {
        "Follow the desktop"
    },
    "Light",
    "Dark",
];

/// Alt+D and the setting: the next mode, saved for Calc only and shown now.
fn look_next() {
    let m = look::next(look::current().0);
    look::set_mode(m);
    toast(0, t(LOOK_WORDS[m as usize]), "");
}

/// QCalc's notifications (NotificationUtils): kind 0 done and 1 error for
/// 2 s, 2 a warning with an action (Undo) for 8 s. `\n` breaks the line.
fn toast(kind: i32, text: &str, action: &str) {
    toast_for(kind, text, action, if kind == 2 { 8000 } else { 2000 });
}

/// [`toast`] for `ms` (QCalc's `$q.notify` without a timeout: 5 s).
fn toast_for(kind: i32, text: &str, action: &str, ms: u64) {
    if text.is_empty() {
        return;
    }
    // The strings table writes a line break as a backslash and `n`.
    let text = text.replace("\\n", "\n");
    let id = TOAST_ID.with(|c| {
        c.set(c.get() + 1);
        c.get()
    });
    TOASTS.with(|m| {
        m.push(Toast {
            id,
            text: text.as_str().into(),
            kind,
            action: action.into(),
            leaving: false,
        });
        // On the desktop one toast at a time (기현님): a new one takes the
        // place of the last. A phone keeps three.
        while m.row_count() > if cfg!(target_os = "android") { 3 } else { 1 } {
            m.remove(0);
        }
        let m = m.clone();
        slint::Timer::single_shot(Duration::from_millis(ms), move || drop_toast(&m, id));
    });
}

/// Fade the toast out, then take it away.
fn drop_toast(m: &Rc<VecModel<Toast>>, id: i32) {
    let find = move |m: &VecModel<Toast>| {
        (0..m.row_count()).find(|&i| m.row_data(i).is_some_and(|t| t.id == id))
    };
    let Some(i) = find(m) else { return };
    if let Some(mut t) = m.row_data(i) {
        t.leaving = true;
        m.set_row_data(i, t);
    }
    let m = m.clone();
    slint::Timer::single_shot(Duration::from_millis(160), move || {
        if let Some(i) = find(&m) {
            m.remove(i);
        }
    });
}

/// Say `text` through the live region. A zero-width space alternates at the
/// end, so the same result twice is still a change (QCalc re-keys its node).
fn announce(ui: &AppWindow, text: &str) {
    thread_local!(static FLIP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    let flip = FLIP.with(|f| {
        f.set(!f.get());
        f.get()
    });
    ui.set_announce(format!("{text}{}", if flip { "\u{200b}" } else { "" }).into());
}

/// Show the memory in the result field for 3 s (showMemoryTemporarily).
fn show_memory(ui: &AppWindow) {
    ui.set_memory_shown(true);
    let weak = ui.as_weak();
    MEMORY_TIMER.with(|t| {
        t.start(
            slint::TimerMode::SingleShot,
            Duration::from_secs(3),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_memory_shown(false);
                }
            },
        )
    });
}

/// The modes with a second (converted) field.
fn has_sub(m: Mode) -> bool {
    matches!(m, Mode::Unit | Mode::Currency | Mode::Radix)
}

/// The line above the number (QCalc calculationExpression): the last
/// calculation while its result is shown, the left number while the
/// second one is typed, else nothing.
fn field_label(app: &App) -> String {
    let calc = &app.calc;
    let cur = calc.current_number();
    if let Some(last) = calc.records().first() {
        let formula = matches!(last.kind, RecordKind::Formula(_));
        if last.result == cur && (formula || calc.needs_reset()) {
            return format!("{} =", last.expression_with(&|s| app.num(s)));
        }
    }
    if calc.operator().is_some() && !calc.needs_reset() {
        let n = app.num(&calc.previous_number());
        let rp = app.prefs.radix;
        return match (app.mode() == Mode::Radix && rp.show, rp.prefix) {
            (false, _) => n,
            (true, true) => format!("{}{n}", radix::prefix(rp.source)),
            (true, false) => format!("{n}{}", radix::suffix(rp.source)),
        };
    }
    String::new()
}

/// The pending operator's icon in the result field (QCalc operatorIcons).
fn op_icon(app: &App) -> &'static str {
    use glasslet_calc_core::radix::BitOp;
    if app.mode() == Mode::Formula {
        return "";
    }
    match app.calc.operator() {
        None => "",
        Some(BinaryOp::Add) => "op-add",
        Some(BinaryOp::Sub) => "op-sub",
        Some(BinaryOp::Mul) => "op-mul",
        Some(BinaryOp::Div) => "op-div",
        Some(BinaryOp::Mod) => "op-mod",
        Some(BinaryOp::Pow) => "op-pow",
        Some(BinaryOp::Root) => "op-root",
        Some(BinaryOp::Bit(b)) => match b {
            BitOp::Shl => "op-shl",
            BitOp::Shr => "op-shr",
            BitOp::And => "op-and",
            BitOp::Or => "op-or",
            BitOp::Xor => "op-xor",
            BitOp::Nand => "op-nand",
            BitOp::Nor => "op-nor",
            BitOp::Xnor => "op-xnor",
        },
    }
}

/// Copy a field (QCalc handleCopy): `number` = the bare number, else the
/// field as shown with its unit, symbol or base mark.
fn copy_field(app: &mut App, sub: bool, number: bool) -> Result<String, String> {
    let text = if number {
        field_number(app, sub)
    } else {
        field_text(app, sub)
    };
    if !app.clipboard.set(&text) {
        return Err(t("Could not copy").into());
    }
    app.buzz(1);
    let msg = match (number, sub) {
        (false, false) => "The displayed result has been copied.\\n{}",
        (false, true) => "The sub panel result has been copied.\\n{}",
        (true, false) => "The result number has been copied.\\n{}",
        (true, true) => "The sub panel result number has been copied.\\n{}",
    };
    Ok(tf(msg, &[&text]))
}

/// The base the field is typed and shown in (10 outside radix mode).
fn field_radix(app: &App, sub: bool) -> u32 {
    match (app.mode(), sub) {
        (Mode::Radix, false) => app.prefs.radix.source,
        (Mode::Radix, true) => app.prefs.radix.target,
        _ => 10,
    }
}

/// Paste the clipboard's number (QCalc handlePaste). Into the converted
/// field it is converted back, so the field shows the pasted number.
fn paste_field(app: &mut App, sub: bool) -> Result<String, String> {
    let text = app.paste_text().unwrap_or_default();
    let radix = field_radix(app, sub);
    let n = glasslet_calc_core::filter_number(&text, radix);
    if n.is_empty() {
        return Err(t(CLIP_BAD).into());
    }
    let mode = app.mode();
    if !sub {
        app.calc.paste(&text);
        app.buzz(1);
        return Ok(t("The number has been pasted from the clipboard.").into());
    }
    match mode {
        Mode::Radix => {
            let src = app.calc.radix();
            app.calc.set_radix(radix);
            app.calc.paste(&text);
            app.calc.set_radix(src);
        }
        _ => {
            let v: glasslet_calc_core::BigDecimal =
                n.parse().map_err(|_| t(CLIP_BAD).to_string())?;
            let back = if mode == Mode::Unit {
                let (a, b) = app.prefs.unit.pair();
                units::convert(app.prefs.unit.category().id, b, a, &v).ok()
            } else {
                let c = &app.prefs.currency;
                app.rates.convert(&v, &c.target, &c.source).ok()
            };
            app.calc
                .paste(&to_64(&back.ok_or_else(|| t(CLIP_BAD).to_string())?));
        }
    }
    app.buzz(1);
    Ok(t("The number has been pasted\\nfrom the clipboard to the sub panel.").into())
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

/// QCalc's yes/no dialogs.
fn show_confirm(ui: &AppWindow, id: &str) {
    let (title, text) = match id {
        "clear" => (
            "Confirm Clear Records",
            "Clear all calculation records? You can undo it right after.",
        ),
        "import" => (
            "Confirm Import Records",
            "Are you sure you want to overwrite current calculation records with the ones from the selected file?",
        ),
        "reset" => (
            "Confirm Reset",
            "Are you sure you want to reset all settings? This action cannot be undone.",
        ),
        "settings-import" => (
            "Confirm Import",
            "Are you sure you want to overwrite current settings with the ones from the selected file?",
        ),
        _ => return,
    };
    ui.set_confirm_title(t(title).into());
    ui.set_confirm_text(t(text).into());
    ui.set_confirm_yes(false);
    ui.set_confirm_id(id.into());
}

/// `text` as styled text with every match of `q` marked, ignoring case
/// (QCalc HighlightText). Markdown characters are escaped.
fn marked(text: &str, q: &str) -> slint::StyledText {
    slint::StyledText::from_markdown(&marked_md(text, q))
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(text))
}

fn marked_md(text: &str, q: &str) -> String {
    fn esc(out: &mut String, s: &[char]) {
        for &c in s {
            match c {
                '\n' => out.push_str("\\\n"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '&' => out.push_str("&amp;"),
                c if c.is_ascii_punctuation() => {
                    out.push('\\');
                    out.push(c);
                }
                c => out.push(c),
            }
        }
    }
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let ql: Vec<char> = q
        .trim()
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let mut out = String::new();
    let mut i = 0;
    let mut from = 0;
    while !ql.is_empty() && i + ql.len() <= low.len() {
        if low[i..i + ql.len()] == ql[..] {
            esc(&mut out, &chars[from..i]);
            out.push_str(&format!("<font color=\"{}\"><u>", look::mark()));
            esc(&mut out, &chars[i..i + ql.len()]);
            out.push_str("</u></font>");
            i += ql.len();
            from = i;
        } else {
            i += 1;
        }
    }
    esc(&mut out, &chars[from..]);
    out
}

/// A record's result as QCalc shows and copies it (getRightSideInRecord):
/// grouped, in the input base with its mark in radix mode.
fn record_result(app: &App, raw: &str, copy: bool) -> String {
    let n = app.num(raw);
    let rp = app.prefs.radix;
    if app.mode() != Mode::Radix || !rp.show {
        return n;
    }
    match (rp.prefix, copy) {
        (true, _) => format!("{}{n}", radix::prefix(rp.source)),
        (false, true) => format!("{n}({})", rp.source),
        (false, false) => format!("{n}{}", radix::suffix(rp.source)),
    }
}

/// A record menu entry `rec-<kind>:<id>` (QCalc RecordCard actions).
fn record_action(app: &mut App, ui: &AppWindow, p: &str) -> Result<Option<String>, String> {
    let (kind, rid) = p[4..].split_once(':').unwrap_or(("", ""));
    let Some(r) = rid
        .parse::<u64>()
        .ok()
        .and_then(|id| app.calc.record(id).cloned())
    else {
        return Ok(None);
    };
    let formula = match &r.kind {
        RecordKind::Formula(f) => f.clone(),
        _ => String::new(),
    };
    // Narrow: back to the calculator to see the number (QCalc navigateToPath).
    let back = |app: &mut App| {
        if !ui.get_wide() {
            app.open_page("");
        }
    };
    let copy = |app: &mut App, text: String| -> Result<Option<String>, String> {
        match app.clipboard.set(&text) {
            true => {
                app.buzz(1);
                Ok(Some(t("Copied to clipboard.").into()))
            }
            false => Err(t("Failed to copy to clipboard.").into()),
        }
    };
    match kind {
        "memo" => copy(app, r.memo.clone()),
        "disp" => copy(app, record_result(app, &r.result, true)),
        "num" => copy(app, r.result.clone()),
        "time" => copy(app, datetime(r.timestamp)),
        "expr" => copy(app, formula),
        "main" => {
            app.calc.set_number(&r.result);
            back(app);
            Ok(None)
        }
        "sub" => {
            let v: glasslet_calc_core::BigDecimal =
                r.result.parse().map_err(|_| t(CLIP_BAD).to_string())?;
            let back_v = if app.mode() == Mode::Unit {
                let (a, b) = app.prefs.unit.pair();
                units::convert(app.prefs.unit.category().id, b, a, &v).ok()
            } else {
                let c = &app.prefs.currency;
                app.rates.convert(&v, &c.target, &c.source).ok()
            };
            if let Some(v) = back_v {
                app.calc.set_number(&to_64(&v));
            }
            back(app);
            Ok(None)
        }
        "formula" => {
            app.formula.expr = formula;
            back(app);
            app.edit_formula = true;
            Ok(None)
        }
        "del" => {
            app.calc.delete_record(r.id);
            toast(2, t("Record deleted."), &format!("restore:{}", r.id));
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// A click on a history record: alone it picks just that one (a tap on a
/// phone adds or drops it), Ctrl adds or drops it, Shift takes the run from the last click (`ids`: the records as
/// shown).
fn pick(app: &mut App, ids: &[u64], id: u64, ctrl: bool, shift: bool) {
    // A phone has no Ctrl: a tap adds or drops, as phones' own lists do.
    let ctrl = ctrl || platform::MOBILE;
    let at = |x: u64| ids.iter().position(|i| *i == x);
    match (shift, app.pick_anchor.and_then(at), at(id)) {
        (true, Some(a), Some(b)) => {
            if !ctrl {
                app.picked.clear();
            }
            app.picked.extend(&ids[a.min(b)..=a.max(b)]);
            return;
        }
        _ if ctrl => {
            if !app.picked.remove(&id) {
                app.picked.insert(id);
            }
        }
        _ => {
            app.picked.clear();
            app.picked.insert(id);
        }
    }
    app.pick_anchor = Some(id);
}

/// A record's menu (QCalc RecordCard q-menu).
fn record_menu(app: &App, id: u64) -> Vec<MenuEntry> {
    let Some(r) = app.calc.record(id) else {
        return Vec::new();
    };
    // Right-clicked within several picked records: act on all of them.
    if app.picked.len() > 1 && app.picked.contains(&id) {
        let n = app.picked.len().to_string();
        let e = |kind: &str, label: &str, danger: bool| MenuEntry {
            id: kind.into(),
            label: tf(label, &[&n]).into(),
            danger,
            ..Default::default()
        };
        return vec![
            e("recs-copy", "Copy {} results", false),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("recs-del", "Delete {} records", true),
        ];
    }
    let e = |kind: &str, label: &str, caption: String| MenuEntry {
        id: format!("rec-{kind}:{id}").into(),
        label: t(label).into(),
        caption: caption.into(),
        danger: kind == "del",
        ..Default::default()
    };
    let sep = || MenuEntry {
        separator: true,
        ..Default::default()
    };
    let mut v = Vec::new();
    if !r.memo.is_empty() {
        v.push(e("memo", "Copy memo", String::new()));
        v.push(sep());
    }
    v.push(e(
        "disp",
        "Copy displayed result",
        record_result(app, &r.result, true),
    ));
    v.push(e("num", "Copy result number", r.result.clone()));
    v.push(sep());
    v.push(e("time", "Copy time", datetime(r.timestamp)));
    if let RecordKind::Formula(f) = &r.kind {
        v.push(sep());
        v.push(e("expr", "Copy expression", f.clone()));
        if app.mode() == Mode::Formula {
            v.push(e("formula", "Load to formula field", String::new()));
        }
    }
    v.push(sep());
    v.push(e("main", "Load to main panel", String::new()));
    if matches!(app.mode(), Mode::Unit | Mode::Currency) {
        v.push(e("sub", "Load to sub panel", String::new()));
    }
    v.push(sep());
    v.push(e("del", "Delete result", String::new()));
    v
}

/// The result field's menu (QCalc ResultField q-menu), with what each
/// entry copies or pastes as its caption.
fn field_menu(app: &mut App, sub: bool) -> Vec<MenuEntry> {
    let w = if sub { "-sub" } else { "" };
    let clip = app.paste_text().unwrap_or_default();
    let paste = glasslet_calc_core::filter_number(&clip, field_radix(app, sub));
    let e = |id: String, label: &str, caption: String| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        caption: caption.into(),
        ..Default::default()
    };
    vec![
        e(
            format!("copy{w}"),
            "Copy displayed result",
            field_text(app, sub),
        ),
        e(
            format!("copy-num{w}"),
            "Copy result number",
            field_number(app, sub),
        ),
        MenuEntry {
            separator: true,
            ..Default::default()
        },
        e(format!("paste{w}"), "Paste", paste),
    ]
}

const SETTINGS: &str = "settings.json";

/// Three-way merge of two JSON settings against the last read (objects
/// key by key; a side that changed a key wins; both: `here`; a key one
/// side lacks keeps the other's).
fn merge3(
    b: &serde_json::Value,
    h: &serde_json::Value,
    t: &serde_json::Value,
) -> serde_json::Value {
    use serde_json::Value;
    if h == t {
        return h.clone();
    }
    match (h, t) {
        (Value::Object(ho), Value::Object(to)) => {
            let mut out = ho.clone();
            for (k, tv) in to {
                let v = match ho.get(k) {
                    Some(hv) => merge3(b.get(k).unwrap_or(hv), hv, tv),
                    None => tv.clone(),
                };
                out.insert(k.clone(), v);
            }
            Value::Object(out)
        }
        _ => {
            if h == b {
                t.clone()
            } else {
                h.clone()
            }
        }
    }
}
const RATES: &str = "rates.json";
const HISTORY: &str = "history.csv";

struct App {
    /// Settings and history over Google Drive (SUITE-SYNC-DESIGN §6).
    settings_sync: glasslet_settings_sync::auto::Auto,
    calc: Calculator,
    shift: Shift,
    prefs: Prefs,
    query: String,
    /// What is on disk, to skip writes that change nothing.
    saved: (String, String),
    /// Baseline prefs and records matching `saved`, for 3-way merge on concurrent CLI writes.
    saved_prefs: Prefs,
    saved_records: Vec<Record>,
    /// Deferred save flags when `.lock` was briefly held by another process.
    dirty: bool,
    rates_dirty: bool,
    /// Last seen file mtimes (settings, history, rates) to detect CLI edits.
    mtimes: (
        Option<std::time::SystemTime>,
        Option<std::time::SystemTime>,
        Option<std::time::SystemTime>,
    ),
    /// Kept alive: on X11 and Wayland the copied text lives as long as this.
    clipboard: platform::Clipboard,
    dir: Option<PathBuf>,
    /// What the open picker chooses, and its search text.
    picker: Option<Pick>,
    pick_query: String,
    /// Move the keyboard into the picker after the next refresh.
    focus_picker: bool,
    formula: Input,
    /// The page beside or instead of the calculator ("" = none).
    page: String,
    /// The pages Back returns to, the last on top (History → Settings →
    /// Back = History).
    page_back: Vec<String>,
    /// History records picked (Ctrl/Shift+click, Ctrl+A) and the click a
    /// Shift+click ranges from.
    picked: std::collections::BTreeSet<u64>,
    pick_anchor: Option<u64>,
    page_query: String,
    /// What the view showed last, to pick the transition (mode, page).
    shown: std::cell::RefCell<(Option<Mode>, String)>,
    /// Help sections that are open.
    doc_open: std::collections::HashSet<String>,
    /// The language setting changed: refresh the view's text.
    lang_changed: bool,
    /// Always-on-top as last given to the window.
    on_top_applied: Option<bool>,
    rates: Rates,
    /// A fetch is running.
    fetching: bool,
    /// A yes/no question to show (QCalc dialog): "clear", "import".
    confirm: Option<String>,
    /// Open the formula field after the next refresh (record → formula).
    edit_formula: bool,
    /// QCalc's tips dialog, and the tip it shows.
    tips_open: bool,
    tip_index: usize,
    /// The key place whose shift function just ran (QCalc action tooltip).
    act: std::cell::Cell<Option<usize>>,
    act_seq: std::cell::Cell<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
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

/// Modes ported so far, in QCalc's tab order.
const MODES: [(Mode, &str); 5] = [
    (Mode::Standard, "Calc"),
    (Mode::Unit, "Unit"),
    (Mode::Currency, "Currency"),
    (Mode::Radix, "Radix"),
    (Mode::Formula, "Formula"),
];

fn mode_available(m: Mode) -> bool {
    MODES.iter().any(|(x, _)| *x == m)
}

impl App {
    /// Show a page ("" = the calculator); the one shown goes on the Back stack.
    fn open_page(&mut self, p: &str) {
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
    fn close_page(&mut self) {
        self.page = self.page_back.pop().unwrap_or_default();
        self.picked.clear();
    }

    fn load() -> Self {
        let mut app = App {
            settings_sync: glasslet_settings_sync::auto::Auto::new("calc"),
            calc: Calculator::new(),
            shift: Shift::default(),
            prefs: Prefs::default(),
            query: String::new(),
            saved: Default::default(),
            saved_prefs: Prefs::default(),
            saved_records: Vec::new(),
            dirty: false,
            rates_dirty: false,
            mtimes: Default::default(),
            clipboard: platform::Clipboard::default(),
            dir: app_config_dir("calc", &[SETTINGS, HISTORY, RATES]),
            picker: None,
            pick_query: String::new(),
            focus_picker: false,
            formula: Input::default(),
            page: String::new(),
            page_back: Vec::new(),
            picked: Default::default(),
            pick_anchor: None,
            page_query: String::new(),
            doc_open: Default::default(),
            shown: Default::default(),
            lang_changed: false,
            on_top_applied: None,
            rates: Rates::default(),
            fetching: false,
            act: Default::default(),
            confirm: None,
            edit_formula: false,
            tips_open: false,
            tip_index: 0,
            act_seq: Default::default(),
        };
        if let Some(dir) = app.dir.clone() {
            if let Ok(text) = std::fs::read_to_string(dir.join(SETTINGS)) {
                let _ = app.prefs.merge_json(&text);
                app.saved.0 = text;
                app.formula.expr = app.prefs.formula_draft.clone();
            }
            if let Some(r) = std::fs::read_to_string(dir.join(RATES))
                .ok()
                .and_then(|t| Rates::from_json(&t))
            {
                app.rates = r;
            }
            if let Ok(text) = std::fs::read_to_string(dir.join(HISTORY)) {
                if let Ok(records) = history::from_csv_with_ids(&text) {
                    app.calc.load_records_preserving_ids(records);
                }
                app.saved.1 = text;
            }
            app.saved_prefs = app.prefs.clone();
            app.saved_records = app.calc.records().to_vec();
            app.mtimes = (
                mtime(&dir.join(SETTINGS)),
                mtime(&dir.join(HISTORY)),
                mtime(&dir.join(RATES)),
            );
        }
        app.calc.set_memory(app.prefs.memory.as_deref());
        if let Some(c) = app.prefs.current.clone().filter(|_| !app.prefs.init_panel) {
            app.calc.load_number(&c);
        }
        if app.prefs.shift_locked {
            app.shift = Shift {
                on: true,
                locked: true,
            };
        }
        app.apply_mode();
        app
    }

    fn mode(&self) -> Mode {
        if mode_available(self.prefs.mode) {
            self.prefs.mode
        } else {
            Mode::Standard
        }
    }

    /// Typing base and word size follow the mode and the radix settings.
    fn apply_mode(&mut self) {
        let r = if self.mode() == Mode::Radix {
            self.prefs.radix.source
        } else {
            10
        };
        self.calc.set_radix(r);
        self.calc.set_word_size(self.prefs.radix.word_size);
    }

    fn step_mode(&mut self, by: isize) {
        let i = MODES
            .iter()
            .position(|(m, _)| *m == self.mode())
            .unwrap_or(0) as isize;
        let n = MODES.len() as isize;
        self.prefs.mode = MODES[((i + by) % n + n) as usize % MODES.len()].0;
        self.apply_mode();
    }

    /// A decimal number as the view writes it: in the input base with
    /// grouping in radix mode, else with the number format.
    fn num(&self, s: &str) -> String {
        if self.mode() == Mode::Radix && self.prefs.radix.source != 10 {
            self.prefs
                .format_for(Mode::Radix)
                .group(&radix::decimal_text_to(s, self.prefs.radix.source))
        } else {
            self.prefs.format_for(self.mode()).number(s)
        }
    }

    /// Save modified settings/history/rates under a short-timeout lock,
    /// performing a 3-way merge if `glasslet-cli` updated files on disk since
    /// our last sync. Never blocks the UI for long and never writes without
    /// holding the lock; if the lock is busy, marks `dirty` for retry on the
    /// next tick. Returns `true` when external CLI state was merged in.
    fn save(&mut self) -> bool {
        let Some(dir) = self.dir.clone() else {
            return false;
        };
        let gui_memory = self.calc.memory();
        let gui_current = (!self.prefs.init_panel).then(|| self.calc.current_number());
        self.prefs.memory = gui_memory;
        self.prefs.shift_locked = self.shift.locked;
        self.prefs.current = gui_current;
        self.prefs.formula_draft = self.formula.expr.clone();

        let pending_settings = self.prefs.to_json(None) != self.saved.0;
        let pending_history = history::to_csv(self.calc.records()) != self.saved.1;
        if !pending_settings && !pending_history && !self.dirty && !self.rates_dirty {
            return false;
        }

        let Ok(Some(_lock)) = DirLock::try_acquire_for(&dir, Duration::from_millis(50)) else {
            self.dirty = true;
            return false;
        };

        let mut merged_external = false;
        let mut all_ok = true;

        // 1. History: 3-way merge if disk changed externally since last sync.
        let hist_path = dir.join(HISTORY);
        let disk_csv = std::fs::read_to_string(&hist_path).unwrap_or_default();
        if !disk_csv.is_empty()
            && disk_csv != self.saved.1
            && let Ok(disk_records) = history::from_csv_with_ids(&disk_csv)
        {
            let merged =
                history::merge_records(&self.saved_records, self.calc.records(), &disk_records);
            if merged != self.calc.records() {
                self.calc.load_records_preserving_ids(merged);
                merged_external = true;
            }
        }
        let final_csv = history::to_csv(self.calc.records());
        if final_csv != disk_csv {
            if write_atomic(&hist_path, &final_csv).is_ok() {
                self.saved.1 = final_csv;
                self.saved_records = self.calc.records().to_vec();
                self.mtimes.1 = mtime(&hist_path);
            } else {
                all_ok = false;
            }
        } else {
            self.saved.1 = disk_csv;
            self.saved_records = self.calc.records().to_vec();
            self.mtimes.1 = mtime(&hist_path);
        }

        // 2. Settings: preserve external CLI updates (memory / currentNumber)
        // when the GUI did not change those fields since last sync.
        let set_path = dir.join(SETTINGS);
        let disk_settings = std::fs::read_to_string(&set_path).unwrap_or_default();
        if !disk_settings.is_empty() && disk_settings != self.saved.0 {
            // Changed outside since our last read or write (the CLI, or the
            // Suite's sync from another PC): every key merges three ways, so a
            // save here never undoes theirs (SUITE-SYNC-DESIGN §6).
            let parse = |t: &str| serde_json::from_str::<serde_json::Value>(t).ok();
            if let (Some(base), Some(here), Some(there)) = (
                parse(&self.saved.0),
                parse(&self.prefs.to_json(None)),
                parse(&disk_settings),
            ) {
                let merged = merge3(&base, &here, &there);
                let lang = self.prefs.language.clone();
                let mut p = self.prefs.clone();
                if p.merge_json(&merged.to_string()).is_ok() {
                    self.prefs = p;
                    self.calc.set_memory(self.prefs.memory.as_deref());
                    if self.prefs.language != lang {
                        self.lang_changed = true;
                    }
                    self.apply_mode();
                    merged_external = true;
                }
            }
        }
        let final_settings = self.prefs.to_json(None);
        if final_settings != disk_settings {
            if write_atomic(&set_path, &final_settings).is_ok() {
                self.saved.0 = final_settings;
                self.saved_prefs = self.prefs.clone();
                self.mtimes.0 = mtime(&set_path);
            } else {
                all_ok = false;
            }
        } else {
            self.saved.0 = disk_settings;
            self.saved_prefs = self.prefs.clone();
            self.mtimes.0 = mtime(&set_path);
        }

        // 3. Rates: flush deferred rate update under the same lock.
        if self.rates_dirty {
            let rates_path = dir.join(RATES);
            if write_atomic(&rates_path, &self.rates.to_json()).is_ok() {
                self.mtimes.2 = mtime(&rates_path);
                self.rates_dirty = false;
            } else {
                all_ok = false;
            }
        }

        self.dirty = !all_ok;
        merged_external
    }

    /// Reload history, rates, or settings if an external process (e.g.
    /// `glasslet-cli`) modified the files on disk. Preserves record IDs.
    fn reload_external(&mut self) -> bool {
        let Some(dir) = self.dir.clone() else {
            return false;
        };
        let hist_path = dir.join(HISTORY);
        let rates_path = dir.join(RATES);
        let set_path = dir.join(SETTINGS);
        let hm = mtime(&hist_path);
        let rm = mtime(&rates_path);
        let sm = mtime(&set_path);
        if hm == self.mtimes.1 && rm == self.mtimes.2 && sm == self.mtimes.0 {
            return false;
        }
        // Wait briefly so we do not observe a mid-transaction CLI update.
        let Ok(Some(_lock)) = DirLock::try_acquire_for(&dir, Duration::from_millis(20)) else {
            return false;
        };
        let mut changed = false;

        let hm = mtime(&hist_path);
        if hm != self.mtimes.1 {
            self.mtimes.1 = hm;
            if let Ok(text) = std::fs::read_to_string(&hist_path)
                && text != self.saved.1
                && let Ok(records) = history::from_csv_with_ids(&text)
            {
                self.calc.load_records_preserving_ids(records);
                self.saved.1 = text;
                self.saved_records = self.calc.records().to_vec();
                changed = true;
            }
        }

        let rm = mtime(&rates_path);
        if rm != self.mtimes.2 {
            self.mtimes.2 = rm;
            if let Some(r) = std::fs::read_to_string(&rates_path)
                .ok()
                .and_then(|t| Rates::from_json(&t))
            {
                self.rates = r;
                changed = true;
            }
        }

        let sm = mtime(&set_path);
        if sm != self.mtimes.0 {
            self.mtimes.0 = sm;
            if let Ok(text) = std::fs::read_to_string(&set_path)
                && text != self.saved.0
                && self.prefs.merge_json(&text).is_ok()
            {
                self.calc.set_memory(self.prefs.memory.as_deref());
                // A tab, word size or language from another PC shows at once.
                self.apply_mode();
                self.lang_changed = true;
                self.saved.0 = text;
                self.saved_prefs = self.prefs.clone();
                changed = true;
            }
        }

        changed
    }

    fn copy(&mut self, text: &str) -> &'static str {
        if self.clipboard.set(text) {
            self.buzz(1);
            t("Copied")
        } else {
            t("Could not copy")
        }
    }

    fn paste_text(&mut self) -> Option<String> {
        self.clipboard.get()
    }

    /// QCalc's haptics (phones; nothing on a desktop): 0 a key, 1 copy or paste.
    fn buzz(&self, strength: i32) {
        if self.prefs.haptics {
            platform::haptic(strength);
        }
    }

    /// Import from the clipboard: history CSV or settings JSON as text, or
    /// the path / `file://` URI of such a file (what a file manager copies).
    fn import(&mut self) -> Result<String, String> {
        let Some(text) = self.paste_text() else {
            return Err(t(CLIP_BAD).into());
        };
        let first = text.lines().next().unwrap_or("").trim();
        let path = first
            .strip_prefix("file://")
            .map(percent_decode)
            .unwrap_or_else(|| first.to_string());
        let body = if Path::new(&path).is_file() {
            match std::fs::read_to_string(&path) {
                Ok(b) => b,
                Err(e) => return Err(tf("Could not read the file: {}", &[&e.to_string()])),
            }
        } else {
            text
        };
        if let Ok(records) = history::from_csv(&body) {
            self.calc.load_records(records);
            return Ok(t("Calculation records have been successfully imported.").into());
        }
        let mut prefs = self.prefs.clone();
        match prefs.merge_json(&body) {
            Ok(records) => {
                self.prefs = prefs;
                self.calc.set_memory(self.prefs.memory.as_deref());
                self.shift = if self.prefs.shift_locked { Shift { on: true, locked: true } } else { Shift::default() };
                self.apply_mode();
                if let Some(rs) = records {
                    self.calc.load_records(rs);
                }
                self.lang_changed = true;
                Ok(t("Settings have been successfully imported.").into())
            }
            Err(_) => Err(t("Failed to import calculation records. The file may be corrupt or in the wrong format.").into()),
        }
    }

    /// QCalc's settings export: everything, history included.
    fn export_settings(&self) {
        let name = format!("glasslet-settings-{}.json", now_ms());
        match platform::export(&name, &self.prefs.to_json(Some(self.calc.records()))) {
            Ok(Some(path)) => toast_for(
                0,
                &format!(
                    "{}\n{}",
                    t("Settings have been successfully exported."),
                    tf("(Saved to: {})", &[&path])
                ),
                "",
                5000,
            ),
            Ok(None) => {}
            Err(_) => toast_for(1, t("Failed to export settings."), "", 5000),
        }
    }

    /// Always on top (X11, Windows, macOS; Wayland has no such request).
    #[cfg(target_os = "android")]
    fn apply_window(&mut self, _ui: &AppWindow) {}

    #[cfg(not(target_os = "android"))]
    fn apply_window(&mut self, ui: &AppWindow) {
        use glasslet_shell::window::{kde_blur_behind, x11_keep_contents};
        let want = self.prefs.always_on_top;
        if self.on_top_applied != Some(want) {
            // Before the window exists there is nothing to set yet.
            if glasslet_shell::native::exists(ui.window()) {
                glasslet_shell::native::set_on_top(ui.window(), want);
                self.on_top_applied = Some(want);
                kde_blur_behind(ui.window());
                x11_keep_contents(ui.window());
                ui.set_app_resize(glasslet_shell::drag::app_resizes(ui.window()));
                apply_size_limits(ui);
                #[cfg(windows)]
                if glasslet_shell::window::live_resize::install(ui.window(), {
                    let weak = ui.as_weak();
                    move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.window().request_redraw();
                        }
                    }
                }) {
                    // Animations run during the drag now: no need to wait.
                    ui.set_settle_layout(false);
                }
            }
        }
    }

    /// QCalc exportRecordsToCSV: a warning with nothing to export.
    fn export(&self) {
        if self.calc.records().is_empty() {
            toast_for(
                2,
                t("There are no calculation records to export."),
                "",
                5000,
            );
            return;
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let name = format!("glasslet-records-{stamp}.csv");
        match platform::export(&name, &history::to_csv(self.calc.records())) {
            Ok(Some(path)) => toast_for(
                0,
                &format!(
                    "{}\n{}",
                    t("Calculation records have been successfully exported."),
                    tf("(Saved to: {})", &[&path])
                ),
                "",
                5000,
            ),
            Ok(None) => {}
            Err(_) => toast_for(1, t("Failed to export calculation records."), "", 5000),
        }
    }
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(Ok(v)) = s.get(i + 1..i + 3).map(|h| u8::from_str_radix(h, 16))
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Keys the view handles itself. Returns the notice to show, if any.
/// Errors are messages for the display.
fn press(app: &mut App, ui: &AppWindow, id: &str) -> Result<Option<String>, String> {
    let notice = match id {
        "tint" => {
            app.prefs.tint += 1;
            None
        }
        "history" => {
            if app.page == "record" {
                app.close_page()
            } else {
                app.open_page("record")
            }
            None
        }
        p if p.starts_with("page:") => {
            let want = &p[5..];
            // Back ("page:"), or the same page again, closes it: back where it was.
            if want.is_empty() || app.page == want {
                app.close_page()
            } else {
                app.open_page(want)
            }
            app.page_query.clear();
            None
        }
        p if p.starts_with("go:") => {
            // F1–F4: a second press closes the page (as its button).
            let want = p[3..].to_string();
            if app.page == want {
                app.close_page()
            } else {
                app.open_page(&want)
            }
            app.page_query.clear();
            None
        }
        "close-page" => {
            // QCalc closeSubPage: wide keeps the history beside the keys.
            if app.page.is_empty() || (ui.get_wide() && app.page == "record") {
                return Ok(Some(String::new()));
            }
            app.close_page();
            None
        }
        "tips" => {
            app.tips_open = true;
            None
        }
        "tip-prev" | "tip-next" => {
            let n = tips().len().max(1);
            app.tip_index = if id == "tip-next" {
                (app.tip_index + 1) % n
            } else {
                (app.tip_index + n - 1) % n
            };
            None
        }
        "tips-close" => {
            app.tips_open = false;
            None
        }
        "tips-on-start" => {
            app.prefs.show_tips = !app.prefs.show_tips;
            None
        }
        "menu" => {
            app.picker = Some(Pick::Menu);
            app.pick_query.clear();
            app.focus_picker = true;
            None
        }
        "toggle-grouping" => {
            let m = app.mode();
            let f = app.prefs.format_mut(m);
            f.use_grouping = !f.use_grouping;
            None
        }
        "places-" | "places+" => {
            let m = app.mode();
            let f = app.prefs.format_mut(m);
            f.decimal_level = if id == "places+" {
                (f.decimal_level + 1).min(5)
            } else {
                (f.decimal_level - 1).max(-1)
            };
            None
        }
        "toggle-added-label" => {
            app.prefs.show_added_label = !app.prefs.show_added_label;
            None
        }
        "toggle-init" => {
            app.prefs.init_panel = !app.prefs.init_panel;
            None
        }
        "toggle-per-mode" => {
            app.prefs.per_mode = !app.prefs.per_mode;
            None
        }
        "quit" => {
            #[cfg(not(target_os = "android"))]
            remember(app, ui);
            app.save();
            let _ = ui.hide();
            None
        }
        "search" => {
            if !ui.get_wide() {
                app.open_page("record");
            }
            ui.set_search_shown(true);
            ui.invoke_focus_search();
            None
        }
        "copy" | "copy-sub" | "copy-num" | "copy-num-sub" => {
            let sub = id.ends_with("-sub");
            if sub && !has_sub(app.mode()) {
                return Ok(Some(String::new()));
            }
            Some(copy_field(app, sub, id.starts_with("copy-num"))?)
        }
        "paste" | "paste-sub" => {
            let sub = id == "paste-sub";
            if sub && !has_sub(app.mode()) {
                return Ok(Some(String::new()));
            }
            Some(paste_field(app, sub)?)
        }
        "disabled" => Some(t("Disabled button").into()),
        p if p.starts_with("rec-") => return record_action(app, ui, p),
        p if p.starts_with("restore:") => {
            // One id, or several (a picked set), put back last first.
            for id in p[8..].split(',').rev().filter_map(|s| s.parse().ok()) {
                app.calc.restore_deleted(id);
            }
            None
        }
        "unclear" => {
            app.calc.undo_clear();
            None
        }
        "recs-all" => {
            app.picked = ui.get_records().iter().map(|r| r.id as u64).collect();
            None
        }
        "recs-none" => {
            app.picked.clear();
            None
        }
        "recs-copy" => {
            let text: Vec<String> = app
                .calc
                .records()
                .iter()
                .filter(|r| app.picked.contains(&r.id))
                .map(|r| r.result.clone())
                .collect();
            match app.clipboard.set(&text.join("\n")) {
                true => {
                    app.buzz(1);
                    Some(t("Copied to clipboard.").into())
                }
                false => return Err(t("Failed to copy to clipboard.").into()),
            }
        }
        "recs-del" => {
            let ids: Vec<u64> = std::mem::take(&mut app.picked).into_iter().collect();
            for id in &ids {
                app.calc.delete_record(*id);
            }
            let list: Vec<String> = ids.iter().map(u64::to_string).collect();
            toast(
                2,
                &tf("{} records deleted.", &[&ids.len().to_string()]),
                &format!("restore:{}", list.join(",")),
            );
            None
        }
        p if p.starts_with("long:") => {
            // QCalc handleLongPress: the other layer's key; an unlocked shift drops.
            let was = app.shift;
            let r = press(app, ui, &p[5..]);
            if was.on && !was.locked {
                app.shift.on = false;
            }
            return r;
        }
        "mem-show" => {
            if app.calc.memory().is_some() {
                show_memory(ui);
            }
            None
        }
        "undo" => {
            app.calc.undo_delete();
            None
        }
        "font-" => {
            app.prefs.record_font_size = app.prefs.record_font_size.saturating_sub(1);
            None
        }
        "font-cycle" => {
            app.prefs.record_font_size = (app.prefs.record_font_size + 1) % 3;
            None
        }
        "font+" => {
            app.prefs.record_font_size = (app.prefs.record_font_size + 1).min(2);
            None
        }
        "group-unit" => {
            let mode = app.mode();
            let f = app.prefs.format_mut(mode);
            f.grouping_unit = if f.grouping_unit == 3 { 4 } else { 3 };
            None
        }
        "mode-next" => {
            app.step_mode(1);
            None
        }
        "mode-prev" => {
            app.step_mode(-1);
            None
        }
        m if m.starts_with("mode:") => {
            let Some(mode) = Mode::from_name(&m[5..]).filter(|m| mode_available(*m)) else {
                return Ok(Some(t("Not ported yet").into()));
            };
            app.prefs.mode = mode;
            app.apply_mode();
            None
        }
        "pick-cat" | "pick-src" | "pick-tgt" => {
            app.picker = Some(match id {
                "pick-cat" => Pick::Category,
                "pick-src" => Pick::UnitFrom,
                _ => Pick::UnitTo,
            });
            app.pick_query.clear();
            app.focus_picker = true;
            None
        }
        "cur-src" | "cur-tgt" => {
            app.picker = Some(if id == "cur-src" {
                Pick::CurFrom
            } else {
                Pick::CurTo
            });
            app.pick_query.clear();
            app.focus_picker = true;
            None
        }
        "cur-swap" => {
            let v = {
                let c = &app.prefs.currency;
                app.calc
                    .current_value()
                    .and_then(|v| app.rates.convert(&v, &c.source, &c.target).ok())
            };
            let c = &mut app.prefs.currency;
            std::mem::swap(&mut c.source, &mut c.target);
            if let Some(v) = v {
                app.calc.load_number(&to_64(&v));
            }
            None
        }
        "cur-symbol" => {
            app.prefs.currency.show_symbol = !app.prefs.currency.show_symbol;
            None
        }
        "rates" => {
            if app.fetching {
                Some(t("Updating rates…").into())
            } else {
                fetch_rates(ui.as_weak());
                app.fetching = true;
                Some(t("Updating rates…").into())
            }
        }
        "unit-swap" => {
            // QCalc: the converted value becomes the number (UnitPanel handleUnitSwap).
            let (a, b) = app.prefs.unit.pair();
            let cat = app.prefs.unit.category().id;
            let v = app
                .calc
                .current_value()
                .and_then(|v| units::convert(cat, a, b, &v).ok());
            app.prefs.unit.set_pair(b, a);
            if let Some(v) = v {
                app.calc.load_number(&to_64(&v));
            }
            None
        }
        "unit-show" => {
            app.prefs.unit.show = !app.prefs.unit.show;
            None
        }
        "radix-src" | "radix-tgt" | "radix-swap" | "word" | "radix-show" | "radix-affix" => {
            if app.mode() != Mode::Radix {
                return Ok(Some(String::new()));
            }
            let r = &mut app.prefs.radix;
            let next = |x: u32| {
                radix::RADIXES[(radix::RADIXES.iter().position(|v| *v == x).unwrap_or(0) + 1) % 4]
            };
            match id {
                "radix-src" => r.source = next(r.source),
                "radix-tgt" => r.target = next(r.target),
                "radix-swap" => std::mem::swap(&mut r.source, &mut r.target),
                "word" => {
                    let i = radix::WORD_SIZES
                        .iter()
                        .position(|v| *v == r.word_size)
                        .unwrap_or(0);
                    r.word_size = radix::WORD_SIZES[(i + 1) % radix::WORD_SIZES.len()];
                }
                "radix-show" => r.show = !r.show,
                _ => r.prefix = !r.prefix,
            }
            app.apply_mode();
            None
        }
        "look" => {
            look_next();
            None
        }
        "pin" => {
            app.prefs.always_on_top = !app.prefs.always_on_top;
            app.apply_window(ui);
            // The pin in the glass bar shows the state (기현님: no toast).
            None
        }
        "settings" => {
            app.open_page("settings");
            None
        }
        "help" => {
            app.picker = Some(Pick::Help);
            app.pick_query.clear();
            app.focus_picker = true;
            None
        }
        "edit" => {
            if app.mode() != Mode::Formula {
                return Ok(Some(String::new()));
            }
            ui.invoke_edit_formula();
            None
        }
        _ if app.mode() == Mode::Formula && formula_key(app, ui, id)? => None,
        _ => {
            let mode = app.mode();
            // QCalc: a key that is off (a digit the base lacks) only says so.
            let def = keys::layout(mode, false)
                .iter()
                .chain(keys::layout(mode, true))
                .find(|d| d.id == id);
            if def.is_some_and(|d| !keys::enabled(d, app.calc.radix())) {
                return Ok(Some(t("Disabled button").into()));
            }
            let used = keys::press(&mut app.calc, &mut app.shift, mode, id)
                .map_err(|e| t(&e.to_string()).to_string())?;
            return Ok(if used { None } else { Some(String::new()) });
        }
    };
    Ok(notice)
}

/// History list actions from the panel.
fn history_action(app: &mut App, kind: &str, id: u64, text: &str) -> Option<String> {
    match kind {
        "use" => {
            let r = app.calc.record(id)?.result.clone();
            app.calc.load_number(&r);
            None
        }
        "copy-line" => {
            // QCalc's "copy expression", with the memo and time when set.
            let r = app.calc.record(id)?;
            let mut line = format!("{} = {}", r.expression(), r.result);
            if !r.memo.is_empty() {
                line = format!("{line}  # {}", r.memo);
            }
            Some(app.copy(&line).into())
        }
        "copy" => {
            let r = app.calc.record(id)?.result.clone();
            Some(app.copy(&r).into())
        }
        "memo" => {
            app.calc.set_memo(id, text);
            None
        }
        "delete" => {
            app.calc.delete_record(id);
            None
        }
        "undo" => {
            app.calc.undo_delete();
            None
        }
        // QCalc asks first; the answer comes back as "clear-yes" / "import-yes".
        "clear" | "import" => {
            app.confirm = Some(kind.to_string());
            None
        }
        "clear-yes" => {
            app.calc.clear_records();
            app.picked.clear();
            toast(
                2,
                t("Calculation records have been successfully cleared."),
                "unclear",
            );
            None
        }
        "import-yes" => match app.import() {
            Ok(m) => Some(m),
            Err(e) => {
                toast_for(1, &e, "", 5000);
                None
            }
        },
        "export" => {
            app.export();
            None
        }
        _ => None,
    }
}

/// Keyboard text → key id. `p` cycles the tint (QCalc's `t` is ⁿ√x), `y`
/// shows the history, ← → change the mode (QCalc). With Ctrl: QCalc's C/V,
/// F (search), Z (undo), [ ] (history text size), 1–5 (mode), Tab.
/// Ctrl+PgUp/PgDn change the mode. With Alt: `,` switches 3/4-digit
/// grouping, `\` shows the base mark, C/V (and Insert) copy and paste the
/// converted field; Ctrl+`\` puts the base mark before or after. No
/// three-key chords: built for people with disabilities. Radix mode: `\` swaps the bases, `<` `>`
/// change them, `#` the word size.
fn key_id(text: &str, ctrl: bool, alt: bool, shift: Shift, mode: Mode) -> Option<String> {
    if ctrl
        && !alt
        && let Some(m) = text.parse::<usize>().ok().filter(|n| (1..=5).contains(n))
    {
        let names = ["calc", "unit", "currency", "radix", "formula"];
        return Some(format!("mode:{}", names[m - 1]));
    }
    let radix = mode == Mode::Radix;
    let unit = mode == Mode::Unit;
    let cur = mode == Mode::Currency;
    let own = match (ctrl, alt, text) {
        (false, false, " ") if mode == Mode::Formula => "edit",
        (_, false, "\u{f702}") => "mode-prev",
        (_, false, "\u{f703}") => "mode-next",
        (true, false, "\t") => "mode-next",
        (true, false, "\u{f72c}") => "mode-prev",
        (true, false, "\u{f72d}") => "mode-next",
        (false, false, "\\") if cur => "cur-swap",
        (false, false, "<") if cur => "cur-src",
        (false, false, ">") if cur => "cur-tgt",
        (false, false, "#") if cur => "rates",
        (false, true, "\\") if cur => "cur-symbol",
        (false, false, "\\") if unit => "unit-swap",
        (false, false, "#") if unit => "pick-cat",
        (false, false, "<") if unit => "pick-src",
        (false, false, ">") if unit => "pick-tgt",
        (false, true, "\\") if unit => "unit-show",
        (false, false, "\\") if radix => "radix-swap",
        (false, false, "<") if radix => "radix-src",
        (false, false, ">") if radix => "radix-tgt",
        (false, false, "#") if radix => "word",
        (false, true, "\\") => "radix-show",
        (true, false, "\\") => "radix-affix",
        (false, false, "p") => "tint",
        (false, false, "y") => "page:record",
        (false, false, "o") => "page:settings",
        (false, false, ",") => "toggle-grouping",
        (false, false, "[") => "places-",
        (false, false, "]") => "places+",
        (false, false, ";") => "toggle-added-label",
        (false, false, "q") => "quit",
        // QCalc: F1 help, F2 about, F3 settings, F4 record, F5 tips; Escape
        // closes the page.
        (false, false, "\u{f704}") => "go:help",
        (false, false, "\u{f705}") => "go:about",
        (false, false, "\u{f706}") => "go:settings",
        (false, false, "\u{f707}") => "go:record",
        (false, false, "\u{f708}") => "tips",
        (false, false, "\u{1b}") => "close-page",
        (false, true, "t") => "pin",
        // QCalc Alt+D: the desktop's look → light → dark (this app only).
        (false, true, "d" | "D") => "look",
        (false, true, "i") => "toggle-init",
        (false, true, "n") => "toggle-per-mode",
        (true, false, "c") => "copy",
        (true, false, "v") => "paste",
        (false, true, "c" | "C") => "copy-sub",
        (false, true, "v" | "V") => "paste-sub",
        (true, false, "\u{f727}") => "copy",
        (false, true, "\u{f727}") => "copy-sub",
        // Shift+Insert (the view adds "S" for the shift).
        (false, false, "\u{f727}S") => "paste",
        (true, false, "f" | "F") => "search",
        (true, false, "z" | "Z") => "undo",
        (true, false, "[") => "font-",
        (true, false, "]") => "font+",
        (false, true, ",") => "group-unit",
        (_, true, _) => return None,
        _ => return keys::key_id(text, ctrl, shift, mode).map(Into::into),
    };
    Some(own.into())
}

fn get_text(agent: &ureq::Agent, url: &str) -> Option<String> {
    agent.get(url).call().ok()?.body_mut().read_to_string().ok()
}

/// Fetch rates on a worker thread (QCalc's two sources, merged); the
/// result comes back to the UI thread through the window.
fn fetch_rates(weak: slint::Weak<AppWindow>) {
    std::thread::spawn(move || {
        let tls = platform::tls();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(std::time::Duration::from_secs(15)))
            .build()
            .into();
        let fr = get_text(&agent, currency::FRANKFURTER_URL)
            .and_then(|t| currency::parse_frankfurter(&t));
        let fa = get_text(&agent, currency::FAWAZAHMED0_URL)
            .or_else(|| get_text(&agent, currency::FAWAZAHMED0_FALLBACK_URL))
            .and_then(|t| currency::parse_fawazahmed0(&t));
        let rates = Rates::merge(fr, fa, now_ms());
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_rates_fetched(rates.map(|r| r.to_json()).unwrap_or_default().into())
        });
    });
}

/// In currency mode, fetch when the rates are over 12 hours old (only
/// then: other modes make no network requests).
fn maybe_fetch(app: &mut App, ui: &AppWindow) {
    if app.mode() == Mode::Currency && !app.fetching && app.rates.is_stale(now_ms()) {
        app.fetching = true;
        fetch_rates(ui.as_weak());
    }
}

/// Keys the app itself handles (beyond the keypad tables).
const APP_KEYS: &[(&str, &str)] = &[
    ("← →", "Change mode"),
    ("Ctrl+1…5", "Change mode"),
    ("y", "History"),
    ("o", "Settings"),
    ("p", "Change tint"),
    ("Alt+D", "Light or dark"),
    ("Ctrl+C", "Copy result"),
    ("Ctrl+V", "Paste a number"),
    ("Ctrl+F", "Search history"),
    ("Ctrl+Z", "Undo delete"),
    ("Ctrl+[ ]", "History text size"),
    ("Alt+,", "Digits per group"),
    (
        "< > #",
        "Choose source, target, category / word size / update rates",
    ),
    ("\\", "Swap"),
    ("Space", "Type a formula"),
    ("F1 F2 F3 F4", "Help, About, Settings, History"),
    ("F5", "Tips"),
    ("Esc", "Close the page or a list"),
    (
        "' + key",
        "The shift-layer key in the same place (' Del = MC)",
    ),
    ("Ctrl + key", "Memory keys (Ctrl+Del = MC, Ctrl+Enter = MS)"),
];

/// A keyboard text as it is written on a key.
fn key_name(k: &str) -> &str {
    match k {
        "\u{7f}" => "Del",
        "\u{1b}" => "Esc",
        "\u{8}" => "Backspace",
        "\n" => "Enter",
        "\r" => "",
        _ => k,
    }
}

/// QCalc's hover tooltip on a key: its shortcut keys, e.g. `Del, Esc`;
/// a shift-layer key adds `C-…` (memory) or `' …` (the shift, then the key).
fn key_tip(b: &keys::KeyDef, s: &keys::KeyDef, shifted: bool) -> String {
    let names = |d: &keys::KeyDef| -> Vec<String> {
        d.keys
            .iter()
            .map(|k| key_name(k))
            .filter(|k| !k.is_empty())
            .map(|k| {
                if k == " " {
                    "Space".into()
                } else {
                    k.to_string()
                }
            })
            .collect()
    };
    let mut out = names(if shifted { s } else { b });
    if shifted && s.id != b.id {
        if keys::is_memory(s.id) {
            out.extend(names(b).iter().map(|k| format!("C-{k}")));
        } else if b.kind != 0 && s.kind != 0 {
            out.extend(names(b).iter().map(|k| format!("' {k}")));
        }
    }
    out.dedup();
    out.join(", ")
}

/// A keyboard text as a short key-cap label.
fn hint(k: &str) -> &str {
    match k {
        "\u{7f}" => "Del",
        "\u{8}" => "Bksp",
        "\n" => "Enter",
        "u" | "i" | "j" | "k" | "l" | "r" | "t" | "f" | "g" | "h" | "q" | "w" | "e" | "a" | "s"
        | "d" | "z" | "x" | "c" | "v" | "b" | "'" | "%" | "(" | ")" | "@" | "$" | "?" | "Q"
        | "W" | "E" => k,
        _ => "",
    }
}

fn formula_error(e: &formula::FormulaError) -> String {
    use formula::FormulaError as F;
    match e {
        F::Syntax => t("Check the formula").into(),
        F::Paren => t("Parentheses do not match").into(),
        F::UnknownSymbol(s) => tf("Unknown name: {}", &[s]),
        F::Calc(c) => t(&c.to_string()).into(),
    }
}

/// Languages offered for now (기현님: Korean and English first).
const OFFERED: [&str; 3] = ["system", "ko", "en"];

/// Apply the language setting: the core's tables, then the view's text.
fn apply_lang(app: &App, ui: &AppWindow) {
    let code = if app.prefs.language == "system" {
        i18n::system_lang()
    } else {
        app.prefs.language.as_str()
    };
    i18n::set_lang(code);
    glasslet_shell::shown::set_lang(code);
    let x = ui.global::<Txt>();
    // The shell's own words (glasslet-ui).
    let s = ui.global::<UiTxt>();
    s.set_add_favorite(t("Add to favorites").into());
    s.set_on_top_off(t("Always on top, off").into());
    s.set_on_top_on(t("Always on top, on").into());
    x.set_change_tint(t("Change tint, now ").into());
    x.set_clear(t("Clear").into());
    x.set_clear_history(t("Clear history").into());
    s.set_close(t("Close").into());
    x.set_converted(t("Converted, ").into());
    x.set_copy(t("Copy").into());
    x.set_copy_result(t("Copy result").into());
    x.set_copy_line(t("Copy the whole line").into());
    x.set_csv(t("CSV ⤓").into());
    x.set_delete(t("Delete").into());
    x.set_delete_record(t("Delete record").into());
    x.set_display(t("Display").into());
    x.set_edit_memo(t("Edit memo").into());
    x.set_export_csv(t("Export history as CSV").into());
    s.set_favorite(t("Favorite, ").into());
    x.set_formula(t("Formula").into());
    x.set_hide_history(t("Hide history").into());
    x.set_history_title(t("History").into());
    x.set_import(t("Import history or settings from the clipboard").into());
    x.set_memo(t("Memo").into());
    x.set_memory(t("Memory ").into());
    s.set_minimize(t("Minimize").into());
    x.set_no_history(t("No history").into());
    s.set_remove_favorite(t("Remove from favorites").into());
    x.set_result(t("Result ").into());
    s.set_search_in(t("Search ").into());
    x.set_search(t("Search").into());
    x.set_search_history(t("Search history").into());
    x.set_settings(t("Settings").into());
    x.set_shift_locked(t("Shift locked").into());
    x.set_shift_on(t("Shift on").into());
    x.set_app_title(t("Calculator").into());
    x.set_shift_mark(t("SHIFT").into());
    x.set_lock_mark(t("LOCK").into());
    x.set_show_history(t("Show history").into());
    x.set_formula_hint(t("Space: type a formula").into());
    s.set_undo(t("Undo").into());
    x.set_undo_delete(t("Undo delete").into());
    x.set_use(t("Use").into());
    x.set_use_result(t("Use this result").into());
    x.set_cancel(t("Cancel").into());
    x.set_save(t("Save").into());
    x.set_record_menu(t("Record menu").into());
    x.set_close_search(t("Close search").into());
    x.set_no_search_result(t("No search results.").into());
    x.set_scroll_to_top(t("Scroll to top").into());
    x.set_text_bigger(t("Larger text").into());
    x.set_text_smaller(t("Smaller text").into());
    x.set_text_size(t("Text size").into());
    s.set_yes(t("Yes").into());
    s.set_glass_controls(t("Tint, opacity and always on top").into());
    s.set_close_window(t("Close window").into());
    x.set_tips(t("Tips").into());
    x.set_cap_calc(t("Calculator").into());
    x.set_cap_unit(t("Unit Converter").into());
    x.set_cap_currency(t("Currency Converter").into());
    x.set_cap_radix(t("Radix Converter").into());
    x.set_cap_formula(t("Formula Calculator").into());
    x.set_cap_record(t("Record Screen").into());
    x.set_cap_tips(t("Tips dialog").into());
    x.set_cap_help(t("Features and Usage").into());
    x.set_cap_about(t("About the app").into());
    x.set_tips_title(t("Short tips").into());
    x.set_prev_tip(t("Previous tip").into());
    x.set_next_tip(t("Next tip").into());
    x.set_show_tips_on_start(t("Show tips on start").into());
    s.set_no(t("No").into());
    x.set_history(t("history").into());
    x.set_settings_word(t("settings").into());
    x.set_help(t("Help").into());
    x.set_about(t("About").into());
    x.set_back(t("Back").into());
    s.set_menu(t("Menu").into());
    s.set_glass_opacity(t("Glass opacity").into());
    s.set_color_theme(t("Color theme").into());
    let names: Vec<SharedString> = TINT_NAMES
        .iter()
        .map(|n| SharedString::from(t(n)))
        .collect();
    ui.set_tint_names(ModelRc::new(VecModel::from(names)));
}

/// Tint names as shown, in `format::TINTS` order (Memo's names too).
const TINT_NAMES: [&str; 6] = ["Autumn", "Forest", "Azalea", "Amethyst", "Ocean", "Grey"];

/// A value as decimal text, rounded to the engine's 64 digits.
fn to_64(v: &glasslet_calc_core::BigDecimal) -> String {
    let r = v.with_precision_round(
        std::num::NonZeroU64::new(64).expect("non-zero"),
        glasslet_calc_core::RoundingMode::HalfUp,
    );
    r.normalized().to_plain_string()
}

/// A category's name in the current language.
fn cat_name(c: &units::Category) -> &'static str {
    i18n::name(&format!("cat.{}", c.id)).unwrap_or(c.name)
}

/// A unit's description in the current language.
fn unit_desc(c: &units::Category, u: &units::Unit) -> &'static str {
    i18n::name(&format!("unit.{}.{}", c.id, u.id)).unwrap_or(u.desc)
}

/// A currency's name in the current language.
fn cur_name(id: &str) -> &'static str {
    i18n::name(&format!("cur.{id}"))
        .or_else(|| currency::info(id).map(|c| c.1))
        .unwrap_or("")
}

fn conv(id: &str, label: &str, spoken: &str) -> ConvButton {
    ConvButton {
        id: id.into(),
        label: label.into(),
        spoken: spoken.into(),
        caption: SharedString::new(),
    }
}

/// A select box with a caption, as QCalc's q-select.
fn select(id: &str, caption: &str, label: &str, spoken: &str) -> ConvButton {
    ConvButton {
        id: id.into(),
        label: label.into(),
        spoken: spoken.into(),
        caption: caption.into(),
    }
}

/// The picker's title, matching items and the current choice.
fn picker_items(app: &App) -> (String, Vec<PickItem>, String) {
    let Some(pick) = app.picker else {
        return Default::default();
    };
    let (title, mut items, current) = picker_list(app, pick);
    if let Some(favs) = favorites(app, pick) {
        for it in &mut items {
            it.fav = i32::from(favs.iter().any(|f| f.as_str() == it.id.as_str()));
        }
        items.sort_by_key(|it| -it.fav); // stable: favorites first, table order kept
    }
    (title, items, current)
}

/// The favorites list a picker uses, if any.
fn favorites(app: &App, pick: Pick) -> Option<&Vec<String>> {
    let p = &app.prefs;
    match pick {
        Pick::Category => Some(&p.unit.favorite_categories),
        Pick::UnitFrom | Pick::UnitTo => p.unit.favorite_units.get(p.unit.category().id),
        Pick::CurFrom | Pick::CurTo => Some(&p.currency.favorites),
        Pick::Help | Pick::Settings | Pick::Tint | Pick::Keys | Pick::Menu => None,
    }
    .or(match pick {
        Pick::UnitFrom | Pick::UnitTo => Some(&EMPTY),
        _ => None,
    })
}

static EMPTY: Vec<String> = Vec::new();

/// ★ on a picker item.
fn star(app: &mut App, id: &str) {
    use glasslet_calc_core::format::toggle_favorite;
    let p = &mut app.prefs;
    match app.picker {
        Some(Pick::Category) => toggle_favorite(&mut p.unit.favorite_categories, id),
        Some(Pick::UnitFrom | Pick::UnitTo) => {
            let c = p.unit.category().id.to_string();
            toggle_favorite(p.unit.favorite_units.entry(c).or_default(), id);
        }
        Some(Pick::CurFrom | Pick::CurTo) => toggle_favorite(&mut p.currency.favorites, id),
        _ => {}
    }
}

fn picker_list(app: &App, pick: Pick) -> (String, Vec<PickItem>, String) {
    let q = app.pick_query.trim().to_lowercase();
    let hit = |a: &str, b: &str| {
        q.is_empty() || a.to_lowercase().contains(&q) || b.to_lowercase().contains(&q)
    };
    let item = |id: &str, label: &str, detail: &str| PickItem {
        id: id.into(),
        label: label.into(),
        detail: detail.into(),
        fav: -1,
    };
    let up = &app.prefs.unit;
    let (from, to) = up.pair();
    match pick {
        Pick::Help => (
            t("Functions").into(),
            formula::FUNCTIONS
                .iter()
                .map(|(n, _, _, d)| (format!("{n}("), t(d)))
                .chain(
                    formula::CONSTANTS
                        .iter()
                        .map(|(n, d)| (n.to_string(), t(d))),
                )
                .filter(|(n, d)| hit(n, d))
                .map(|(n, d)| item(&n, &n, d))
                .collect(),
            String::new(),
        ),
        Pick::Menu => {
            let mut rows: Vec<PickItem> = MODES
                .iter()
                .map(|(m, l)| item(&format!("mode:{}", m.name()), t(l), ""))
                .collect();
            for (id, l) in [
                ("page:record", "History"),
                ("page:settings", "Settings"),
                ("page:help", "Help"),
                ("page:about", "About"),
            ] {
                rows.push(item(id, t(l), ""));
            }
            (
                t("Menu").into(),
                rows.into_iter().filter(|r| hit(&r.label, "")).collect(),
                format!("mode:{}", app.mode().name()),
            )
        }
        Pick::Settings => (
            t("Settings").into(),
            settings_rows(app)
                .into_iter()
                .filter(|(_, l, v)| hit(t(l), v))
                .map(|(id, l, v)| item(id, t(l), &v))
                .collect(),
            String::new(),
        ),
        Pick::Keys => {
            let mut rows: Vec<(String, String)> = Vec::new();
            for layer in [false, true] {
                for k in keys::layout(app.mode(), layer) {
                    let keys: Vec<&str> = k
                        .keys
                        .iter()
                        .map(|x| key_name(x))
                        .filter(|x| !x.is_empty())
                        .collect();
                    if !keys.is_empty() {
                        rows.push((keys.join(" "), format!("{} · {}", k.label, t(k.spoken))));
                    }
                }
            }
            for (k, what) in APP_KEYS {
                rows.push(((*k).into(), t(what).into()));
            }
            (
                t("Keyboard shortcuts").into(),
                rows.iter()
                    .filter(|(k, v)| hit(k, v))
                    .enumerate()
                    .map(|(i, (k, v))| item(&i.to_string(), k, v))
                    .collect(),
                String::new(),
            )
        }
        Pick::Tint => (
            t("Tint").into(),
            glasslet_calc_core::format::TINTS
                .iter()
                .enumerate()
                .filter(|(_, n)| hit(n, ""))
                .map(|(i, n)| item(&i.to_string(), n, t(TINT_NAMES[i])))
                .collect(),
            app.prefs
                .tint
                .rem_euclid(glasslet_calc_core::format::TINTS.len() as i32)
                .to_string(),
        ),
        Pick::CurFrom | Pick::CurTo => (
            t(if pick == Pick::CurFrom { "From" } else { "To" }).into(),
            app.rates
                .available()
                .filter(|c| hit(c.0, cur_name(c.0)) || hit(c.1, ""))
                .map(|c| {
                    item(
                        c.0,
                        c.0,
                        &format!("{} {}", cur_name(c.0), if c.2 != c.0 { c.2 } else { "" }),
                    )
                })
                .collect(),
            if pick == Pick::CurFrom {
                app.prefs.currency.source.clone()
            } else {
                app.prefs.currency.target.clone()
            },
        ),
        Pick::Category => (
            t("Category").into(),
            units::CATEGORIES
                .iter()
                .filter(|c| hit(cat_name(c), c.id))
                .map(|c| {
                    item(
                        c.id,
                        cat_name(c),
                        &tf("{} units", &[&c.units.len().to_string()]),
                    )
                })
                .collect(),
            up.category().id.into(),
        ),
        Pick::UnitFrom | Pick::UnitTo => (
            t(if pick == Pick::UnitFrom { "From" } else { "To" }).into(),
            {
                let c = up.category();
                c.units
                    .iter()
                    .filter(|u| hit(u.id, unit_desc(c, u)) || hit(u.desc, ""))
                    .map(|u| item(u.id, u.id, unit_desc(c, u)))
                    .collect()
            },
            if pick == Pick::UnitFrom { from } else { to }.into(),
        ),
    }
}

/// A picker choice; empty id = closed without choosing.
fn chose(app: &mut App, id: &str) -> Option<String> {
    let pick = app.picker.take();
    app.pick_query.clear();
    if id.is_empty() {
        return None;
    }
    if pick == Some(Pick::Menu) {
        if let Some(p) = id.strip_prefix("page:") {
            app.open_page(p);
        } else if let Some(m) = id.strip_prefix("mode:").and_then(Mode::from_name) {
            app.prefs.mode = m;
            app.apply_mode();
            if !app.page.is_empty() && app.page != "record" {
                app.open_page("");
            }
        }
        return None;
    }
    if pick == Some(Pick::Settings) {
        app.picker = Some(Pick::Settings);
        return setting(app, id);
    }
    if matches!(pick, Some(Pick::Keys)) {
        return None;
    }
    if pick == Some(Pick::Tint) {
        app.prefs.tint = id.parse().unwrap_or(0);
        return None;
    }
    let up = &mut app.prefs.unit;
    let (from, to) = up.pair();
    match pick {
        Some(Pick::Help) => {
            let f = &mut app.formula;
            formula::append(&mut f.expr, id);
        }
        Some(Pick::CurFrom) => app.prefs.currency.source = id.into(),
        Some(Pick::CurTo) => app.prefs.currency.target = id.into(),
        Some(Pick::Category) => up.category = id.into(),
        Some(Pick::UnitFrom) => up.set_pair(id, to),
        Some(Pick::UnitTo) => up.set_pair(from, id),
        _ => {}
    }
    None
}

fn lang_label(code: &str) -> String {
    if code == "system" {
        let sys = i18n::system_lang();
        let own = i18n::LANGS
            .iter()
            .find(|(c, _)| *c == sys)
            .map_or(sys, |l| l.1);
        return format!("{} ({own})", t("System"));
    }
    i18n::LANGS
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(code, |l| l.1)
        .to_string()
}

/// One settings row for the view.
#[allow(clippy::too_many_arguments)]
fn row(
    id: &str,
    label: &str,
    kind: i32,
    on: bool,
    value: &str,
    options: &[&str],
    index: i32,
    enabled: bool,
) -> SettingRow {
    let opts: Vec<SharedString> = options.iter().map(|o| SharedString::from(t(o))).collect();
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind,
        on,
        value: value.into(),
        options: ModelRc::new(VecModel::from(opts)),
        index,
        enabled,
    }
}

/// The settings page, in QCalc's order (SettingCard.vue).
fn setting_rows(app: &App) -> Vec<SettingRow> {
    let p = &app.prefs;
    let f = p.format_for(app.mode());
    let gap = || row("", "", 0, false, "", &[], 0, true);
    let mut v = vec![
        row(
            "init",
            "Initialize panel at start (Alt-I)",
            1,
            p.init_panel,
            "",
            &[],
            0,
            true,
        ),
        gap(),
        row(
            "per-mode",
            "Apply number format per calculator (Alt-N)",
            1,
            p.per_mode,
            "",
            &[],
            0,
            true,
        ),
        row(
            "grouping",
            "Show digit grouping (,)",
            1,
            f.use_grouping,
            "",
            &[],
            0,
            true,
        ),
        row(
            "group-unit",
            "Digit grouping unit (Alt-,)",
            3,
            false,
            "",
            &["3", "4"],
            i32::from(f.grouping_unit == 4),
            true,
        ),
        row(
            "places",
            "Decimal places ([,])",
            3,
            false,
            "",
            &["∞", "0", "2", "4", "6", "8", "16"],
            i32::from(f.decimal_level) + 1,
            true,
        ),
        gap(),
        row(
            "added-label",
            "Show button added label (;)",
            1,
            p.show_added_label,
            "",
            &[],
            0,
            true,
        ),
        row(
            "animations",
            "Screen transitions",
            1,
            p.animations,
            "",
            &[],
            0,
            true,
        ),
        // Calc's own look, as Alt+D sets it (each app keeps its own).
        row(
            "look",
            "Light or dark (Alt-D)",
            2,
            false,
            t(LOOK_WORDS[look::current().0.clamp(0, 2) as usize]),
            &[],
            0,
            true,
        ),
    ];
    // QCalc's phone app: a buzz on copy and paste, and the tint here (the
    // desktop has it in the glass bar).
    if platform::MOBILE {
        let tint = TINT_NAMES[p.tint.rem_euclid(TINT_NAMES.len() as i32) as usize];
        v.push(row("tint", "Tint", 2, false, t(tint), &[], 0, true));
        v.push(row(
            "haptics",
            "Haptics mode",
            1,
            p.haptics,
            "",
            &[],
            0,
            true,
        ));
    }
    match app.mode() {
        Mode::Unit => v.push(row(
            "show-unit",
            "Show unit (Alt-\\)",
            1,
            p.unit.show,
            "",
            &[],
            0,
            true,
        )),
        Mode::Currency => v.push(row(
            "show-symbol",
            "Show symbol (Alt-\\)",
            1,
            p.currency.show_symbol,
            "",
            &[],
            0,
            true,
        )),
        Mode::Radix => {
            v.push(row(
                "show-radix",
                "Show radix (Alt-\\)",
                1,
                p.radix.show,
                "",
                &[],
                0,
                true,
            ));
            v.push(row(
                "radix-type",
                "Radix display (Ctrl-Alt-\\)",
                2,
                false,
                t(if p.radix.prefix { "Prefix" } else { "Suffix" }),
                &[],
                0,
                p.radix.show,
            ));
        }
        _ => {}
    }
    let system = p.language == "system";
    let shown = if system {
        i18n::system_lang()
    } else {
        p.language.as_str()
    };
    let lang_name = i18n::LANGS
        .iter()
        .find(|(c, _)| *c == shown)
        .map_or(shown, |l| l.1);
    v.extend([
        gap(),
        row(
            "system-lang",
            "Use system language",
            1,
            system,
            "",
            &[],
            0,
            true,
        ),
        row("lang", "Language", 2, false, lang_name, &[], 0, !system),
        gap(),
        row(
            "manage",
            "Settings management",
            4,
            false,
            "",
            &["Reset", "Export", "Import"],
            0,
            true,
        ),
        row("keys", "Keyboard shortcuts", 6, false, "", &[], 0, true),
    ]);
    // Google Drive sync: the Suite's shared block (SUITE-SYNC-DESIGN §8).
    let (lang, now) = (i18n::lang(), glasslet_shell::time::now_ms());
    let s = &app.settings_sync;
    for r in s.head(lang, now, false).into_iter().chain(s.tail(lang)) {
        v.push(row(
            &r.id,
            &r.label,
            r.kind_code(),
            r.on,
            &r.value,
            &[],
            0,
            true,
        ));
    }
    v.push(gap());
    v.push(row(
        "",
        "Version",
        5,
        false,
        env!("CARGO_PKG_VERSION"),
        &[],
        0,
        true,
    ));
    v
}

/// A row of the shared Google block pressed.
fn sync_press(app: &mut App, id: &str) {
    if id == "sync-now" {
        app.settings_sync.soon();
        return;
    }
    let cx = glasslet_settings_sync::panel::Ctx {
        open: platform::open_url,
        after: glasslet_settings_sync::panel::settings_on,
        auth_lost: false,
        extra: &[],
    };
    app.settings_sync
        .press(id, glasslet_shell::time::now_ms(), &cx);
}

const PLACES: [&str; 7] = ["Auto", "0", "2", "4", "6", "8", "16"];

/// The settings list (QCalc `SettingCard`), as picker rows: label, value.
fn settings_rows(app: &App) -> Vec<(&'static str, &'static str, String)> {
    let p = &app.prefs;
    let f = p.format_for(app.mode());
    let on = |b: bool| t(if b { "On" } else { "Off" }).to_string();
    let scope = if p.per_mode {
        format!(" ({})", app.mode().name())
    } else {
        String::new()
    };
    vec![
        ("lang", "Language", lang_label(&p.language)),
        ("tint", "Tint", p.tint_name().to_string()),
        (
            "look",
            "Light or dark",
            t(LOOK_WORDS[look::current().0.clamp(0, 2) as usize]).into(),
        ),
        ("per-mode", "Number format per mode", on(p.per_mode)),
        ("grouping", "Group digits", on(f.use_grouping) + &scope),
        (
            "group-unit",
            "Digits per group",
            format!("{}{scope}", f.grouping_unit),
        ),
        (
            "places",
            "Decimal places",
            format!("{}{scope}", t(PLACES[(f.decimal_level + 1) as usize])),
        ),
        (
            "font",
            "History text size",
            t(["Small", "Medium", "Large"][p.record_font_size.min(2) as usize]).into(),
        ),
        (
            "added-label",
            "Show shift labels on keys (;)",
            on(p.show_added_label),
        ),
        ("opacity", "Glass opacity", format!("{}%", p.glass_opacity)),
        ("top", "Always on top", on(p.always_on_top)),
        ("init", "Start at 0", on(p.init_panel)),
        (
            "export",
            "Export settings and history",
            t("to Downloads").into(),
        ),
        (
            "import",
            "Import from the clipboard",
            t("CSV or JSON").into(),
        ),
        ("keys", "Keyboard shortcuts", String::new()),
        (
            "about",
            "About Glasslet",
            format!("v{}", env!("CARGO_PKG_VERSION")),
        ),
        ("reset", "Reset settings", String::new()),
    ]
}

/// Change one setting. Returns a notice.
fn setting(app: &mut App, id: &str) -> Option<String> {
    if glasslet_settings_sync::panel::is_account_row(id) {
        sync_press(app, id);
        return None;
    }
    let mode = app.mode();
    // Sliders and button groups send "id:index".
    let (id, index) = match id.split_once(':') {
        Some((a, b)) => (a, b.parse::<usize>().ok()),
        None => (id, None),
    };
    let id = match (id, index) {
        ("manage", Some(0)) => "reset",
        ("manage", Some(1)) => "export",
        ("manage", Some(2)) => "import",
        _ => id,
    };
    if id.starts_with("sync-") {
        sync_press(app, id);
        return None;
    }
    match id {
        "group-unit" if index.is_some() => {
            app.prefs.format_mut(mode).grouping_unit = if index == Some(1) { 4 } else { 3 }
        }
        "places" if index.is_some() => {
            app.prefs.format_mut(mode).decimal_level = index.unwrap_or(0) as i8 - 1
        }
        "system-lang" => {
            app.prefs.language = if app.prefs.language == "system" {
                i18n::system_lang().into()
            } else {
                "system".into()
            };
            app.lang_changed = true;
        }
        "lang" if app.prefs.language != "system" => {
            app.prefs.language = if app.prefs.language == "ko" {
                "en".into()
            } else {
                "ko".into()
            };
            app.lang_changed = true;
        }
        "show-unit" => app.prefs.unit.show = !app.prefs.unit.show,
        "show-symbol" => app.prefs.currency.show_symbol = !app.prefs.currency.show_symbol,
        "show-radix" => app.prefs.radix.show = !app.prefs.radix.show,
        "radix-type" => app.prefs.radix.prefix = !app.prefs.radix.prefix,
        "tint" => {
            app.picker = Some(Pick::Tint);
            app.focus_picker = true;
        }
        "keys" => {
            app.picker = Some(Pick::Keys);
            app.focus_picker = true;
        }
        "about" => app.open_page("about"),
        "lang" => {
            let i = OFFERED
                .iter()
                .position(|l| *l == app.prefs.language)
                .unwrap_or(0);
            app.prefs.language = OFFERED[(i + 1) % OFFERED.len()].into();
            app.lang_changed = true;
        }
        "per-mode" => app.prefs.per_mode = !app.prefs.per_mode,
        "grouping" => {
            let f = app.prefs.format_mut(mode);
            f.use_grouping = !f.use_grouping;
        }
        "group-unit" => {
            let f = app.prefs.format_mut(mode);
            f.grouping_unit = if f.grouping_unit == 3 { 4 } else { 3 };
        }
        "places" => {
            let f = app.prefs.format_mut(mode);
            f.decimal_level = if f.decimal_level >= 5 {
                -1
            } else {
                f.decimal_level + 1
            };
        }
        "font" => app.prefs.record_font_size = (app.prefs.record_font_size + 1) % 3,
        "animations" => app.prefs.animations = !app.prefs.animations,
        "haptics" => app.prefs.haptics = !app.prefs.haptics,
        "added-label" => app.prefs.show_added_label = !app.prefs.show_added_label,
        "top" => app.prefs.always_on_top = !app.prefs.always_on_top,
        "look" => look_next(),
        "opacity" => {
            use glasslet_calc_core::format::GLASS_OPACITY;
            let i = GLASS_OPACITY
                .iter()
                .position(|o| *o == app.prefs.glass_opacity)
                .unwrap_or(0);
            app.prefs.glass_opacity = GLASS_OPACITY[(i + 1) % GLASS_OPACITY.len()];
        }
        "init" => app.prefs.init_panel = !app.prefs.init_panel,
        "export" => {
            app.export_settings();
            return None;
        }
        // QCalc asks first (yes/no dialog); "…-yes" is the answer.
        "import" => {
            app.confirm = Some("settings-import".into());
            return None;
        }
        "reset" => {
            app.confirm = Some("reset".into());
            return None;
        }
        "settings-import-yes" => {
            return match app.import() {
                Ok(m) => Some(m),
                Err(e) => {
                    toast_for(1, &e, "", 5000);
                    None
                }
            };
        }
        "reset-yes" => {
            let window = app.prefs.window;
            let window_pos = app.prefs.window_pos;
            app.prefs = Prefs {
                window,
                window_pos,
                ..Prefs::default()
            };
            app.lang_changed = true;
            app.shift = Shift::default();
            app.apply_mode();
            return Some(t("Settings have been successfully reset.").into());
        }
        _ => {}
    }
    None
}

/// Formula-mode keys; false when the key is not one (memory, shift…).
fn formula_key(app: &mut App, ui: &AppWindow, id: &str) -> Result<bool, String> {
    let f = &mut app.formula;
    match id {
        "clr" => {
            f.clear();
            app.calc.reset();
        }
        "back" => f.back(),
        "eq" if f.expr.trim().is_empty() => ui.invoke_edit_formula(),
        // QCalc: `$` with no memory only says so.
        "a:$" if app.calc.memory().is_none() => {
            return Err(t("There is no memory to recall.").into());
        }
        "eq" => f.evaluate(&mut app.calc).map_err(|e| formula_error(&e))?,
        _ => {
            if !f.key(id) {
                return Ok(false);
            }
            if keys::layout(Mode::Formula, true).iter().any(|k| k.id == id)
                && !keys::layout(Mode::Formula, false)
                    .iter()
                    .any(|k| k.id == id)
                && !app.shift.locked
            {
                app.shift.on = false;
            }
        }
    }
    Ok(true)
}

/// (prefix, number, suffix) of the result field (`sub` = the converted
/// field): the number in QCalc's digital font, the unit, symbol or base
/// mark in the normal font beside it.
fn field_parts(app: &App, sub: bool) -> (String, String, String) {
    let calc = &app.calc;
    let fmt = app.prefs.format_for(app.mode());
    let f = &fmt;
    let mode = app.mode();
    let rp = app.prefs.radix;
    let up = &app.prefs.unit;
    let (from, to) = up.pair();
    let cp = &app.prefs.currency;
    type Parts = (String, String, String);
    let unit_parts = |n: String, u: &str| -> Parts {
        (
            String::new(),
            n,
            if up.show {
                u.to_string()
            } else {
                String::new()
            },
        )
    };
    let cur_parts = |n: String, id: &str| -> Parts {
        match currency::info(id) {
            Some((_, _, sym)) if cp.show_symbol && sym.chars().count() <= 2 => {
                (sym.to_string(), n, String::new())
            }
            Some((_, _, sym)) if cp.show_symbol => (String::new(), n, sym.to_string()),
            _ => (String::new(), n, String::new()),
        }
    };
    let radix_parts = |n: String, r: u32| -> Parts {
        match (rp.show, rp.prefix) {
            (false, _) => (String::new(), n, String::new()),
            (true, true) => (radix::prefix(r).to_string(), n, String::new()),
            (true, false) => (String::new(), n, radix::suffix(r).to_string()),
        }
    };
    if !sub {
        let display = calc.display_with(f);
        return match mode {
            Mode::Radix => radix_parts(display, rp.source),
            Mode::Unit => unit_parts(display, from),
            Mode::Currency => cur_parts(display, &cp.source),
            _ => (String::new(), display, String::new()),
        };
    }
    match mode {
        Mode::Radix => radix_parts(
            f.group(&radix::decimal_text_to(&calc.current_number(), rp.target)),
            rp.target,
        ),
        Mode::Unit => match sub_value(app) {
            Some(v) => unit_parts(f.number(&v.to_string()), to),
            None => Default::default(),
        },
        Mode::Currency => match sub_value(app) {
            Some(v) => cur_parts(f.number(&v.to_string()), &cp.target),
            None => Default::default(),
        },
        _ => Default::default(),
    }
}

/// The memory as the converted field shows it (QCalc memoryValue, sub).
fn sub_memory(app: &App) -> String {
    let Some(m) = app.calc.memory() else {
        return String::new();
    };
    let f = app.prefs.format_for(app.mode());
    match app.mode() {
        Mode::Radix => f.group(&radix::decimal_text_to(&m, app.prefs.radix.target)),
        Mode::Unit | Mode::Currency => {
            let Ok(v) = m.parse::<glasslet_calc_core::BigDecimal>() else {
                return String::new();
            };
            let out = if app.mode() == Mode::Unit {
                let (a, b) = app.prefs.unit.pair();
                units::convert(app.prefs.unit.category().id, a, b, &v).ok()
            } else {
                let c = &app.prefs.currency;
                app.rates.convert(&v, &c.source, &c.target).ok()
            };
            out.map(|v| f.number(&v.to_string())).unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// The converted value (unit or currency mode).
fn sub_value(app: &App) -> Option<glasslet_calc_core::BigDecimal> {
    let v = app.calc.current_value()?;
    match app.mode() {
        Mode::Unit => {
            let (a, b) = app.prefs.unit.pair();
            units::convert(app.prefs.unit.category().id, a, b, &v).ok()
        }
        Mode::Currency => app
            .rates
            .convert(&v, &app.prefs.currency.source, &app.prefs.currency.target)
            .ok(),
        _ => None,
    }
}

/// The field as one line, as QCalc copies it ("1,234 m", "$5", "FF₁₆").
fn field_text(app: &App, sub: bool) -> String {
    let (pre, num, suf) = field_parts(app, sub);
    match app.mode() {
        // QCalc formatDisplayResult: `FF(16)`, `$5` / `CHF5`, `3 m`.
        Mode::Radix if !suf.is_empty() => format!("{num}({})", field_radix(app, sub)),
        Mode::Currency => format!("{pre}{suf}{num}"),
        Mode::Unit if !suf.is_empty() => format!("{num} {suf}"),
        _ => format!("{pre}{num}{suf}"),
    }
}

/// The bare number, as QCalc's "copy result number": decimal digits
/// without grouping (in the field's base in radix mode).
fn field_number(app: &App, sub: bool) -> String {
    let calc = &app.calc;
    if app.mode() == Mode::Radix {
        let r = field_radix(app, sub);
        let mark = if app.prefs.radix.show && app.prefs.radix.prefix {
            radix::prefix(r)
        } else {
            ""
        };
        return format!(
            "{mark}{}",
            radix::decimal_text_to(&calc.current_number(), r)
        );
    }
    if sub {
        return sub_value(app).map(|v| to_64(&v)).unwrap_or_default();
    }
    calc.current_number()
}

/// Start QCalc's transitions when the mode or the page changed since the
/// last refresh: modes slide in their direction, history fades, other
/// pages slide in from the right; back in a narrow window the calculator
/// comes in from the left.
fn play_transitions(ui: &AppWindow, app: &App) {
    let mode = app.mode();
    let mut shown = app.shown.borrow_mut();
    let (last_mode, last_page) = (shown.0, shown.1.clone());
    *shown = (Some(mode), app.page.clone());
    let Some(last_mode) = last_mode else { return };
    if last_mode != mode {
        let idx = |m: Mode| MODES.iter().position(|(x, _)| *x == m).unwrap_or(0) as i32;
        let n = MODES.len() as i32;
        let step = (idx(mode) - idx(last_mode)).rem_euclid(n);
        ui.invoke_play_mode(if step == n - 1 { -1.0 } else { 1.0 });
    }
    if last_page != app.page {
        let wide = ui.get_wide();
        if app.page.is_empty() && !wide {
            ui.invoke_play_mode(-1.0);
        } else {
            let shown_page = if app.page.is_empty() {
                "record"
            } else {
                app.page.as_str()
            };
            let was = if last_page.is_empty() {
                "record"
            } else {
                last_page.as_str()
            };
            if shown_page != was || !wide {
                ui.invoke_play_page(shown_page == "record");
            }
        }
    }
}

fn refresh(ui: &AppWindow, app: &App, error: Option<String>, notice: Option<String>) {
    // Before the new mode shows, keep the old face for the swipe.
    let old_mode = ui.get_mode();
    if app.prefs.animations && !old_mode.is_empty() && old_mode != app.mode().name() {
        ui.set_ghost_face(FaceData {
            line: ui.get_field_label(),
            op_icon: ui.get_op_icon(),
            memory_shown: false,
            sub_memory: SharedString::new(),
            display: ui.get_display(),
            display_prefix: ui.get_display_prefix(),
            display_suffix: ui.get_display_suffix(),
            sub_display: ui.get_sub_display(),
            sub_prefix: ui.get_sub_prefix(),
            sub_suffix: ui.get_sub_suffix(),
            mode: old_mode,
            memory: ui.get_memory(),
        });
        ui.set_ghost_keys(ui.get_keys());
        ui.set_ghost_conv_bar(ui.get_conv_bar());
    }
    let calc = &app.calc;
    let mode = app.mode();
    let rp = app.prefs.radix;
    let up = &app.prefs.unit;
    let (from, to) = up.pair();
    let cp = &app.prefs.currency;
    let ((pre, num, suf), (spre, snum, ssuf)) = (field_parts(app, false), field_parts(app, true));
    ui.set_display(num.into());
    ui.set_display_prefix(pre.into());
    ui.set_display_suffix(suf.into());
    ui.set_sub_display(snum.into());
    ui.set_sub_prefix(spre.into());
    ui.set_sub_suffix(ssuf.into());
    let bar: Vec<ConvButton> = match mode {
        Mode::Radix => {
            let label = |r: u32| radix::name(r).to_uppercase();
            let ws = tf(
                "{} bit",
                &[&if rp.word_size == 0 {
                    "∞".to_string()
                } else {
                    rp.word_size.to_string()
                }],
            );
            vec![
                select(
                    "radix-src",
                    t("Input"),
                    &label(rp.source),
                    &tf("Input base {}, change", &[&label(rp.source)]),
                ),
                conv("radix-swap", "⇄", t("Swap bases")),
                select(
                    "radix-tgt",
                    t("Shown"),
                    &label(rp.target),
                    &tf("Shown base {}, change", &[&label(rp.target)]),
                ),
                select(
                    "word",
                    t("Word size"),
                    &ws,
                    &tf("Word size {}, change", &[&ws]),
                ),
            ]
        }
        Mode::Unit => {
            let c = up.category();
            let desc = |u: &str| c.unit(u).map_or("", |u| unit_desc(c, u));
            vec![
                select(
                    "pick-cat",
                    t("Category"),
                    cat_name(c),
                    &tf("Category {}, change", &[cat_name(c)]),
                ),
                select(
                    "pick-src",
                    desc(from),
                    from,
                    &tf("From {}, change", &[desc(from)]),
                ),
                conv("unit-swap", "⇄", t("Swap units")),
                select("pick-tgt", desc(to), to, &tf("To {}, change", &[desc(to)])),
            ]
        }
        Mode::Currency => {
            let name = cur_name;
            let when = if app.fetching {
                t("updating…").to_string()
            } else if app.rates.fetched_at == 0 {
                tf("rates {}", &[&currency::FALLBACK_DATE[..10]])
            } else {
                tf(
                    "rates {}",
                    &[&glasslet_shell::time::day(
                        app.rates.fetched_at,
                        i18n::lang(),
                    )],
                )
            };
            vec![
                select(
                    "cur-src",
                    name(&cp.source),
                    &cp.source,
                    &tf("From {}, change", &[name(&cp.source)]),
                ),
                conv("cur-swap", "⇄", t("Swap currencies")),
                select(
                    "cur-tgt",
                    name(&cp.target),
                    &cp.target,
                    &tf("To {}, change", &[name(&cp.target)]),
                ),
                conv(
                    "rates",
                    &when,
                    &tf("Exchange rates from {}, update", &[&when]),
                ),
            ]
        }
        _ => Vec::new(),
    };
    ui.set_conv_bar(ModelRc::new(VecModel::from(bar)));
    let (title, items, current) = picker_items(app);
    ui.set_picker_title(title.into());
    ui.set_picker_items(ModelRc::new(VecModel::from(items)));
    ui.set_picker_current(current.into());
    ui.set_mode(mode.name().into());
    let tabs: Vec<ModeTab> = MODES
        .iter()
        .map(|(m, l)| ModeTab {
            id: m.name().into(),
            label: t(l).into(),
        })
        .collect();
    ui.set_modes(ModelRc::new(VecModel::from(tabs)));
    // QCalc's added label: with it, keys keep their main label and show
    // the shift function small on top (bright while shifted); without it,
    // the shift swaps the labels.
    let added = app.prefs.show_added_label;
    let base = keys::layout(mode, false);
    let top = keys::layout(mode, true);
    let act = app.act.take();
    let keys: Vec<KeyDef> = base
        .iter()
        .zip(top)
        .enumerate()
        .map(|(i, (b, s))| {
            let acting = if app.shift.on { s } else { b };
            let other = if app.shift.on { b } else { s };
            let shown = if added { b } else { acting };
            let alt = if added && s.id != b.id { s.label } else { "" };
            let enabled = keys::enabled(acting, calc.radix());
            KeyDef {
                id: acting.id.into(),
                label: shown.label.into(),
                spoken: t(acting.spoken).into(),
                kind: shown.kind as i32,
                enabled,
                hint: hint(acting.keys.first().copied().unwrap_or("")).into(),
                alt_label: alt.into(),
                alt_active: added && app.shift.on && !alt.is_empty(),
                alt_id: other.id.into(),
                alt_enabled: keys::enabled(other, calc.radix()),
                shift_label: if s.id != b.id {
                    s.label.into()
                } else {
                    SharedString::new()
                },
                tip: if enabled {
                    key_tip(b, s, app.shift.on).into()
                } else {
                    t("Disabled button").into()
                },
                act: if act == Some(i) { app.act_seq.get() } else { 0 },
            }
        })
        .collect();
    ui.set_keys(ModelRc::new(VecModel::from(keys)));
    let page = app.page.as_str();
    // A pop-up belongs to the page it opened on.
    if ui.get_page() != page {
        ui.set_popup_open(false);
    }
    ui.set_page(page.into());
    let shown = if page.is_empty() { "record" } else { page };
    ui.set_page_title(
        t(match shown {
            "settings" => "Settings",
            "help" => "Help",
            "about" => "About",
            _ => "History",
        })
        .into(),
    );
    let q = app.page_query.trim().to_lowercase();
    let _ = q;
    if let Some(m) = keep_rows(
        ui.get_setting_rows(),
        if shown == "settings" {
            setting_rows(app)
        } else {
            Vec::new()
        },
    ) {
        ui.set_setting_rows(m);
    }
    let (intro, rows) = if shown == "help" || shown == "about" {
        doc_rows(app, shown)
    } else {
        Default::default()
    };
    ui.set_doc_intro(intro.into());
    ui.set_doc_rows(ModelRc::new(VecModel::from(rows)));
    let buttons: Vec<DocButton> = MODES
        .iter()
        .map(|(m, l)| DocButton {
            id: format!("mode:{}", m.name()).into(),
            label: t(l).into(),
            icon: m.name().into(),
        })
        .collect();
    ui.set_doc_buttons(ModelRc::new(VecModel::from(buttons)));
    ui.set_on_top(app.prefs.always_on_top);
    ui.set_glass_alpha(f32::from(app.prefs.glass_opacity) / 100.0);
    ui.set_motion(app.prefs.animations);
    glasslet_shell::shown::set_animations(app.prefs.animations);
    play_transitions(ui, app);
    ui.set_shifted(app.shift.on);
    ui.set_shift_locked(app.shift.locked);
    ui.set_memory(
        calc.memory()
            .map(|m| app.num(&m))
            .unwrap_or_default()
            .into(),
    );
    ui.set_sub_memory(sub_memory(app).into());
    ui.set_pending(
        calc.pending_expression_with(&|s| app.num(s))
            .unwrap_or_default()
            .into(),
    );
    let lines: Vec<SharedString> = calc
        .records()
        .iter()
        .take(3)
        .rev()
        .map(|r| {
            format!(
                "{} = {}",
                r.expression_with(&|s| app.num(s)),
                app.num(&r.result)
            )
            .into()
        })
        .collect();
    ui.set_history(ModelRc::new(VecModel::from(lines)));
    // QCalc searches the memo, the shown calculation and the time, and only
    // while the search bar is open.
    let q = if ui.get_search_shown() {
        app.query.trim().to_lowercase()
    } else {
        String::new()
    };
    let items: Vec<HistoryItem> = calc
        .records()
        .iter()
        .filter_map(|r| {
            let expr = r.expression_with(&|s| app.num(s));
            let result = format!("= {}", record_result(app, &r.result, false));
            let stamp = datetime(r.timestamp);
            let time = glasslet_shell::time::when(r.timestamp, i18n::lang(), true);
            let hit = |s: &str| s.to_lowercase().contains(&q);
            if !(q.is_empty()
                || r.matches(&q)
                || hit(&expr)
                || hit(&result)
                || hit(&time)
                || hit(&stamp)
                || hit(&r.memo))
            {
                return None;
            }
            Some(HistoryItem {
                id: r.id as i32,
                memo_st: marked(&r.memo, &q),
                expr_st: marked(&expr, &q),
                result_st: marked(&result, &q),
                time_st: marked(&time, &q),
                expr: expr.into(),
                result: result.into(),
                memo: r.memo.clone().into(),
                time: time.into(),
                picked: app.picked.contains(&r.id),
            })
        })
        .collect();
    ui.set_records(ModelRc::new(VecModel::from(items)));
    ui.set_record_total(calc.records().len() as i32);
    ui.set_record_font_size(app.prefs.record_font_size as i32);
    ui.set_history_open(app.prefs.history_open);
    ui.set_tint_index(app.prefs.tint);
    ui.set_can_undo(calc.can_undo_delete());
    if let Some(e) = error.filter(|e| !e.is_empty()) {
        toast(1, &e, "");
    }
    ui.set_formula_text(app.formula.expr.clone().into());
    if mode == Mode::Formula && !app.formula.last.is_empty() {
        ui.set_pending(app.formula.last.clone().into());
    }
    if let Some(n) = notice.filter(|n| !n.is_empty()) {
        toast(0, &n, "");
    }
    ui.set_field_label(field_label(app).into());
    ui.set_op_icon(op_icon(app).into());
    show_tips(ui, app);
}

#[cfg(not(target_os = "android"))]
/// Save the window size and everything else before closing.
fn remember_size(app: &Rc<RefCell<App>>, ui: &AppWindow) {
    remember(&mut app.borrow_mut(), ui);
}

#[cfg(not(target_os = "android"))]
fn remember(app: &mut App, ui: &AppWindow) {
    let (size, pos) = window_geometry(ui);
    app.prefs.window = Some(size);
    if pos.is_some() {
        app.prefs.window_pos = pos;
    }
    app.save();
}

/// The window's size and, where the platform tells, its place.
type Geometry = ((u32, u32), Option<(i32, i32)>);

#[cfg(not(target_os = "android"))]
fn window_geometry(ui: &AppWindow) -> Geometry {
    glasslet_shell::window::geometry(ui.window())
}

#[cfg(not(target_os = "android"))]
/// QCalc's window limits (at least 400 × 604 here); Rust sets the maximum.
fn apply_size_limits(ui: &AppWindow) {
    if let Some((w, h)) = glasslet_shell::window::size_limits(ui.window(), (400.0, 604.0)) {
        ui.set_max_window_width(w);
        ui.set_max_window_height(h);
    }
}

#[cfg(not(target_os = "android"))]
fn restore_position(ui: &AppWindow, pos: (i32, i32)) {
    glasslet_shell::window::restore_position(ui.window(), pos);
}

/// The help page, written for Glasslet after QCalc's HelpPage.
const HELP: [(&str, &str); 2] = [
    ("ko", include_str!("../docs/help-ko.md")),
    ("en", include_str!("../docs/help-en.md")),
];

/// Icons of the help sections, in order (QCalc: features, guide, keys).
const HELP_ICONS: [&str; 3] = ["star", "book", "keyboard"];

/// QCalc's short tips (content/tips), one per `%%` block.
const TIPS: [(&str, &str); 2] = [
    ("ko", include_str!("../docs/tips-ko.md")),
    ("en", include_str!("../docs/tips-en.md")),
];

/// The tips in the current language: (title, body markdown). StyledText
/// has no headings, so a second heading becomes an underlined line.
fn tips() -> Vec<(String, String)> {
    let lang = i18n::lang();
    let src = TIPS.iter().find(|(l, _)| *l == lang).unwrap_or(&TIPS[1]).1;
    // A Windows checkout may turn the files' line ends into CRLF.
    src.replace("\r\n", "\n")
        .split("\n%%\n")
        .map(|tip| {
            let mut title = String::new();
            let mut body = Vec::new();
            for line in tip.trim().lines() {
                match line.strip_prefix("#### ") {
                    Some(h) if title.is_empty() => title = h.to_string(),
                    Some(h) => body.push(format!("<u>{h}</u>")),
                    None => body.push(line.to_string()),
                }
            }
            (title, body.join("\n").trim().to_string())
        })
        .collect()
}

/// QCalc ShowTips: the current tip, `n/15`, and whether it shows at start.
fn show_tips(ui: &AppWindow, app: &App) {
    ui.set_tips_open(app.tips_open);
    if !app.tips_open {
        return;
    }
    let all = tips();
    let i = app.tip_index % all.len().max(1);
    if let Some((title, body)) = all.get(i) {
        ui.set_tip_title(title.into());
        ui.set_tip_body(
            slint::StyledText::from_markdown(body)
                .unwrap_or_else(|_| slint::StyledText::from_plain_text(body)),
        );
    }
    ui.set_tip_page(format!("{}/{}", i + 1, all.len()).into());
    ui.set_tips_on_start(app.prefs.show_tips);
}

fn doc_row(kind: i32, text: &str, value: &str, icon: &str, id: &str, open: bool) -> DocRow {
    DocRow {
        kind,
        text: text.into(),
        value: value.into(),
        icon: icon.into(),
        id: id.into(),
        open,
    }
}

/// Help or about as rows. Help: the intro, then `##` sections that open
/// and close (QCalc's expansion items). `**` and `` ` `` are dropped.
fn doc_rows(app: &App, page: &str) -> (String, Vec<DocRow>) {
    if page == "about" {
        let v = format!("v{}", env!("CARGO_PKG_VERSION"));
        return (
            String::new(),
            vec![
                doc_row(1, "Glasslet", &v, "", "", false),
                doc_row(
                    5,
                    t(
                        "The successor of QCalc: a small, fast glass-panel calculator, rebuilt in Rust and Slint.",
                    ),
                    "",
                    "",
                    "",
                    false,
                ),
                doc_row(
                    9,
                    if platform::MOBILE {
                        "Rust · Slint · bigdecimal · Skia"
                    } else {
                        "Rust · Slint · bigdecimal · FemtoVG"
                    },
                    "",
                    "",
                    "",
                    false,
                ),
                doc_row(7, t("Developer"), "Seo Kihyun", "person", "", false),
                doc_row(7, t("License"), "MIT License", "gavel", "", false),
                doc_row(
                    7,
                    "GitHub",
                    "from104/glasslet",
                    "code",
                    "link:github",
                    false,
                ),
                doc_row(7, "QCalc", "from104/qcalc", "code", "link:qcalc", false),
                doc_row(
                    7,
                    t("Result font"),
                    "Glasslet LCD (DSEG, OFL 1.1)",
                    "article",
                    "",
                    false,
                ),
                doc_row(
                    7,
                    t("Third-party licenses"),
                    "docs/LICENSES.md",
                    "article",
                    "link:licenses",
                    false,
                ),
                doc_row(
                    9,
                    "Copyright © 2026 Seo Kihyun. MIT License.",
                    "",
                    "",
                    "",
                    false,
                ),
                // Slint's royalty-free license.
                doc_row(10, "", "", "", "link:slint", false),
            ],
        );
    }
    let lang = if i18n::lang() == "ko" { "ko" } else { "en" };
    let text = HELP.iter().find(|d| d.0 == lang).map_or("", |d| d.1);
    let clean = |s: &str| s.replace("**", "").replace('`', "");
    let mut intro = String::new();
    let mut rows = Vec::new();
    let mut section: Option<usize> = None;
    let mut count = 0;
    for l in text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
    {
        if l.starts_with("# ") {
            continue;
        }
        if let Some(b) = l.strip_prefix("## ") {
            let id = format!("sec:{count}");
            let open = app.doc_open.contains(&id);
            rows.push(doc_row(
                2,
                &clean(b),
                "",
                HELP_ICONS.get(count).copied().unwrap_or("article"),
                &id,
                open,
            ));
            section = Some(count);
            count += 1;
            continue;
        }
        let Some(sec) = section else {
            if intro.is_empty() {
                intro = clean(l);
            }
            continue;
        };
        if !app.doc_open.contains(&format!("sec:{sec}")) {
            continue;
        }
        let (kind, body) =
            if let Some(b) = l.strip_prefix("### ").or_else(|| l.strip_prefix("#### ")) {
                (3, b)
            } else if let Some(b) = l.trim_start().strip_prefix("- ") {
                (4, b)
            } else {
                (5, l)
            };
        rows.push(doc_row(kind, &clean(body), "", "", "", false));
    }
    (intro, rows)
}

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), slint::PlatformError> {
    // Errors and panics to the log file (glasslet_shell::logfile).
    glasslet_shell::logfile::init("calc");
    glasslet_shell::choose_display_server();
    // Qt on Linux; else see-through glass needs a window with alpha: the
    // OpenGL renderer has it, the software one (no GPU, opaque) is the
    // fallback. SLINT_BACKEND still overrides.
    glasslet_shell::window::select_renderer();
    let ui = AppWindow::new()?;
    // Wayland app id / X11 class, so the desktop matches the .desktop file.
    // It needs the platform that AppWindow::new() starts, and must come
    // before the window is shown.
    slint::set_xdg_app_id("io.github.from104.glasslet.calc")?;
    // The desktop's sticky Ctrl/Alt reach the keys (Slint follows only key
    // presses), and leaving the window closes its pop-ups.
    {
        let weak = ui.as_weak();
        glasslet_shell::native::on_event(ui.window(), move |_, ev| {
            if *ev == glasslet_shell::native::Event::Focused(false)
                && let Some(ui) = weak.upgrade()
            {
                ui.invoke_close_popups();
            }
            false
        });
    }
    run(ui)
}

/// The phone build's start (mobile/calc calls it from `android_main`, after
/// glasslet_mobile_shell::init and Slint's Android platform).
#[cfg(target_os = "android")]
pub fn android_run() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    ui.set_mobile(true);
    glasslet_mobile_shell::java::portrait_on_phones();
    let _theme = glasslet_mobile_shell::look::follow_system();
    let r = run(ui);
    glasslet_mobile_shell::finish();
    r
}

/// Everything after the window exists, the same on the desktop and phones.
fn run(ui: AppWindow) -> Result<(), slint::PlatformError> {
    // Light or dark: Calc's own mode and the desktop's choice.
    {
        let weak = ui.as_weak();
        look::follow("calc", move |mode, light| {
            if let Some(ui) = weak.upgrade() {
                let g = ui.global::<Look>();
                g.set_mode(mode);
                g.set_system_light(light);
                g.set_system_reduce_motion(look::reduce_motion());
                g.set_system_contrast(look::high_contrast());
            }
        });
    }
    let app = Rc::new(RefCell::new(App::load()));
    // A phone may kill the app once it leaves the screen: save then.
    #[cfg(target_os = "android")]
    glasslet_mobile_shell::on_leave({
        let weak = Rc::downgrade(&app);
        move || {
            if let Some(app) = weak.upgrade()
                && let Ok(mut a) = app.try_borrow_mut()
            {
                a.dirty = true;
                a.save();
            }
        }
    });
    let debug = std::env::var_os("GLASSLET_DEBUG_KEYS").is_some();
    #[cfg(not(target_os = "android"))]
    if let Some((w, h)) = app.borrow().prefs.window {
        ui.window()
            .set_size(slint::LogicalSize::new(w as f32, h as f32));
    }

    let run = {
        let app = app.clone();
        let weak = ui.as_weak();
        move |id: &str| -> bool {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            let mut a = app.borrow_mut();
            ui.global::<Tip>().invoke_unhover("".into());
            let before = a.shift;
            let last_before = a.calc.records().first().map(|r| r.id);
            let (used, err, mut notice) = match press(&mut a, &ui, id) {
                Ok(Some(n)) if n.is_empty() => (false, None, None),
                Ok(n) => (true, None, Some(n.unwrap_or_default())),
                Err(e) => (true, Some(e), Some(String::new())),
            };
            if let Some(n) = a.calc.take_notice() {
                notice = Some(match n {
                    Notice::BitReady => t("Made whole and positive for the bit operation").into(),
                    Notice::BitDone => t("Made whole and positive, then calculated").into(),
                });
            }
            // QCalc: MS MR and M± show the memory for 3 s; MS MR MC say so.
            let long = id.starts_with("long:");
            let id = id.strip_prefix("long:").unwrap_or(id);
            // QCalc displayActionTooltip: after a long press without the
            // shift, or a shifted press when keys lack the added label.
            if used
                && (if long {
                    !before.on
                } else {
                    before.on && !a.prefs.show_added_label
                })
            {
                let mode = a.mode();
                let place = keys::layout(mode, true).iter().position(|d| d.id == id);
                if let Some(i) = place.filter(|&i| {
                    keys::layout(mode, false)[i].id != id && !matches!(id, "shift" | "lock")
                }) {
                    a.act.set(Some(i));
                    a.act_seq.set(a.act_seq.get() + 1);
                }
            }
            if err.is_none() && a.mode() != Mode::Formula {
                let has = a.calc.memory().is_some();
                if has && matches!(id, "ms" | "mr" | "madd" | "msub" | "mmul" | "mdiv") {
                    show_memory(&ui);
                }
                let said = match id {
                    "ms" if has => "Saved to memory.",
                    "mr" if has => "Memory recalled.",
                    "mc" if !has => "Memory cleared.",
                    _ => "",
                };
                if !said.is_empty() {
                    notice = Some(t(said).into());
                }
            }
            if used {
                maybe_fetch(&mut a, &ui);
                // QCalc announces a completed calculation to screen readers.
                let calc = &a.calc;
                let done = calc
                    .records()
                    .first()
                    .filter(|r| Some(r.id) != last_before)
                    .is_some_and(|r| calc.needs_reset() && calc.current_number() == r.result);
                if done && err.is_none() {
                    announce(&ui, &tf("Result: {}", &[&field_text(&a, false)]));
                }
                refresh(&ui, &a, err, notice);
                if std::mem::take(&mut a.focus_picker) {
                    ui.invoke_open_picker();
                }
                if std::mem::take(&mut a.edit_formula) {
                    ui.invoke_edit_formula();
                }
                if a.save() {
                    refresh(&ui, &a, None, None);
                }
            }
            used
        }
    };

    ui.on_press({
        let run = run.clone();
        move |id| {
            run(&id);
        }
    });
    ui.on_key_text({
        let app = app.clone();
        let run = run.clone();
        move |text, ctrl, alt| {
            if debug {
                eprintln!("key={:?} ctrl={ctrl} alt={alt}", text.as_str());
            }
            let (shift, mode) = {
                let a = app.borrow();
                (a.shift, a.mode())
            };
            // On the history with records picked: Delete and Esc act on them;
            // Ctrl+A picks every record shown.
            let (on_record, picks) = {
                let a = app.borrow();
                (a.page == "record", !a.picked.is_empty())
            };
            if on_record && !alt {
                match (ctrl, text.as_str()) {
                    (false, "\u{7f}") if picks => return run("recs-del"),
                    (false, "\u{1b}") if picks => return run("recs-none"),
                    (true, "a" | "A") => return run("recs-all"),
                    _ => {}
                }
            }
            key_id(&text, ctrl, alt, shift, mode).is_some_and(|id| run(&id))
        }
    });
    ui.on_history_action({
        let app = app.clone();
        let weak = ui.as_weak();
        move |kind, id, text| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            if kind == "pick" {
                let ids: Vec<u64> = ui.get_records().iter().map(|r| r.id as u64).collect();
                pick(
                    &mut a,
                    &ids,
                    id as u64,
                    text.contains('c'),
                    text.contains('s'),
                );
                refresh(&ui, &a, None, None);
                return;
            }
            if kind == "use" {
                // A double click: the record's number into the calculator.
                let r = record_action(&mut a, &ui, &format!("rec-main:{id}"));
                refresh(&ui, &a, r.as_ref().err().cloned(), r.ok().flatten());
                a.save();
                return;
            }
            let mut notice = history_action(&mut a, &kind, id as u64, &text);
            if kind == "delete" {
                // QCalc: a warning with Undo for 8 s.
                notice = None;
                toast(2, t("Record deleted."), &format!("restore:{id}"));
            }
            refresh(&ui, &a, None, notice);
            if let Some(id) = a.confirm.take() {
                show_confirm(&ui, &id);
            }
            if a.save() {
                refresh(&ui, &a, None, None);
            }
        }
    });
    ui.on_confirm_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id, yes| {
            let Some(ui) = weak.upgrade() else { return };
            if !yes {
                return;
            }
            let mut a = app.borrow_mut();
            let answer = format!("{id}-yes");
            let notice = if matches!(id.as_str(), "reset" | "settings-import") {
                let n = setting(&mut a, &answer);
                a.apply_window(&ui);
                n
            } else {
                history_action(&mut a, &answer, 0, "")
            };
            if std::mem::take(&mut a.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice);
            a.save();
        }
    });
    ui.on_record_menu({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id, x, y| {
            let Some(ui) = weak.upgrade() else { return };
            let items = record_menu(&app.borrow(), id as u64);
            if items.is_empty() {
                return;
            }
            ui.set_popup_items(ModelRc::new(VecModel::from(items)));
            ui.set_popup_x(x);
            ui.set_popup_y(y);
            ui.set_popup_open(true);
        }
    });
    TOASTS.with(|m| ui.set_toasts(ModelRc::from(m.clone())));
    ui.on_toast_action({
        let run = run.clone();
        move |id, action| {
            TOASTS.with(|m| drop_toast(m, id));
            if !action.is_empty() {
                run(&action);
            }
        }
    });
    ui.on_field_menu({
        let app = app.clone();
        let weak = ui.as_weak();
        move |which, x, y| {
            let Some(ui) = weak.upgrade() else { return };
            let items = field_menu(&mut app.borrow_mut(), which == "sub");
            ui.set_popup_items(ModelRc::new(VecModel::from(items)));
            ui.set_popup_x(x);
            ui.set_popup_y(y);
            ui.set_popup_open(true);
        }
    });
    ui.on_popup_chose({
        let run = run.clone();
        move |id| {
            run(&id);
        }
    });
    ui.on_set_opacity({
        let app = app.clone();
        let weak = ui.as_weak();
        move |v| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.prefs.glass_opacity = v.clamp(50, 100) as u8;
            refresh(&ui, &a, None, None);
            a.save();
        }
    });
    ui.on_set_tint({
        let app = app.clone();
        let weak = ui.as_weak();
        move |i| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.prefs.tint = i;
            refresh(&ui, &a, None, None);
            a.save();
        }
    });
    ui.on_rates_fetched({
        let app = app.clone();
        let weak = ui.as_weak();
        move |json| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.fetching = false;
            let notice = match Rates::from_json(&json) {
                Some(r) => {
                    a.rates = r;
                    a.rates_dirty = true;
                    a.save();
                    t("Rates updated")
                }
                None => t("Could not update rates; using saved rates"),
            };
            refresh(&ui, &a, None, Some(notice.into()));
        }
    });
    maybe_fetch(&mut app.borrow_mut(), &ui);
    ui.on_formula_edited({
        let app = app.clone();
        let weak = ui.as_weak();
        move |t| {
            {
                let mut a = app.borrow_mut();
                a.formula.set(&t);
                // The draft is kept (saved by the 2 s keeper or on leaving).
                a.dirty = true;
            }
            // Keep the property in step, so clearing it later is a change.
            if let Some(ui) = weak.upgrade() {
                ui.set_formula_text(t);
            }
        }
    });
    ui.on_formula_accept({
        let run = run.clone();
        move || {
            run("eq");
        }
    });
    ui.on_formula_history({
        let app = app.clone();
        let weak = ui.as_weak();
        move |up| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let App { formula, calc, .. } = &mut *a;
            if up {
                formula.history_up(calc)
            } else {
                formula.history_down(calc)
            }
            refresh(&ui, &a, None, None);
        }
    });
    ui.on_picker_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let notice = chose(&mut a, &id);
            a.apply_window(&ui);
            if std::mem::take(&mut a.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice);
            if std::mem::take(&mut a.focus_picker) {
                ui.invoke_open_picker();
            }
            a.save();
        }
    });
    ui.on_page_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let notice = setting(&mut a, &id);
            a.apply_window(&ui);
            if std::mem::take(&mut a.lang_changed) {
                apply_lang(&a, &ui);
            }
            refresh(&ui, &a, None, notice);
            if let Some(id) = a.confirm.take() {
                show_confirm(&ui, &id);
            }
            if std::mem::take(&mut a.focus_picker) {
                ui.invoke_open_picker();
            }
            a.save();
        }
    });
    ui.on_doc_chose({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            if id.starts_with("sec:") {
                let id = id.to_string();
                if !a.doc_open.remove(&id) {
                    a.doc_open.insert(id);
                }
            } else if let Some(m) = id.strip_prefix("mode:").and_then(Mode::from_name) {
                a.prefs.mode = m;
                a.apply_mode();
                if !ui.get_wide() {
                    a.open_page("");
                }
            } else if id == "link:github" {
                open_url("https://github.com/from104/glasslet");
            } else if id == "link:licenses" {
                open_url("https://github.com/from104/glasslet/blob/main/docs/LICENSES.md");
            } else if id == "link:qcalc" {
                open_url("https://github.com/from104/qcalc");
            } else if id == "link:slint" {
                open_url("https://slint.dev");
            }
            refresh(&ui, &a, None, None);
            a.save();
        }
    });
    ui.on_page_search({
        let app = app.clone();
        let weak = ui.as_weak();
        move |q| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.page_query = q.to_string();
            refresh(&ui, &a, None, None);
        }
    });
    ui.on_picker_star({
        let app = app.clone();
        let weak = ui.as_weak();
        move |id| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            star(&mut a, &id);
            refresh(&ui, &a, None, None);
            a.save();
        }
    });
    ui.on_picker_search({
        let app = app.clone();
        let weak = ui.as_weak();
        move |q| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.pick_query = q.to_string();
            refresh(&ui, &a, None, None);
        }
    });
    ui.on_search_edited({
        let app = app.clone();
        let weak = ui.as_weak();
        move |q| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.query = q.to_string();
            refresh(&ui, &a, None, None);
        }
    });
    #[cfg(not(target_os = "android"))]
    ui.on_move_by({
        let weak = ui.as_weak();
        let mover = glasslet_shell::drag::Mover::default();
        move |dx, dy, first| {
            if let Some(ui) = weak.upgrade() {
                mover.move_by(ui.window(), dx, dy, first);
            }
        }
    });
    #[cfg(not(target_os = "android"))]
    ui.on_resize_by({
        let weak = ui.as_weak();
        let mover = glasslet_shell::drag::Mover::default();
        move |ex, ey, dx, dy, first, mw, mh, xw, xh| {
            if let Some(ui) = weak.upgrade() {
                mover.resize_within(
                    ui.window(),
                    glasslet_shell::drag::Resize {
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
    ui.on_window_minimize({
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                ui.window().set_minimized(true);
            }
        }
    });
    ui.on_window_close({
        let app = app.clone();
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                #[cfg(not(target_os = "android"))]
                remember_size(&app, &ui);
                app.borrow_mut().save();
                let _ = ui.hide();
            }
        }
    });
    #[cfg(not(target_os = "android"))]
    ui.window().on_close_requested({
        let app = app.clone();
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                remember_size(&app, &ui);
            }
            slint::CloseRequestResponse::HideWindow
        }
    });

    // The window exists once the loop runs.
    // X11 drops the "above" request for a window not yet mapped, so give
    // it a moment after the loop starts, then set it again to be sure.
    for ms in [50, 400] {
        slint::Timer::single_shot(std::time::Duration::from_millis(ms), {
            let app = app.clone();
            let weak = ui.as_weak();
            move || {
                if let Some(ui) = weak.upgrade() {
                    let mut a = app.borrow_mut();
                    a.on_top_applied = None;
                    a.apply_window(&ui);
                }
            }
        });
    }
    apply_lang(&app.borrow(), &ui);
    // QCalc shows the tips at start unless turned off.
    {
        let mut a = app.borrow_mut();
        a.tips_open = a.prefs.show_tips;
    }
    ui.set_settle_layout(cfg!(windows) || std::env::var_os("GLASSLET_SETTLE_LAYOUT").is_some());
    refresh(&ui, &app.borrow(), None, None);
    // The window's place and size come back once it is on screen (before,
    // the platform has no window to move), and are kept every two seconds
    // when they change, so a crash, a logout or a kill loses little.
    #[cfg(not(target_os = "android"))]
    let (saved_size, saved_pos) = (app.borrow().prefs.window, app.borrow().prefs.window_pos);
    // Created where it was, so it does not first appear where the system
    // puts new windows and then jump (Windows); checked again once shown.
    #[cfg(not(target_os = "android"))]
    if let Some((w, h)) = saved_size {
        ui.window()
            .set_size(slint::LogicalSize::new(w as f32, h as f32));
    }
    #[cfg(not(target_os = "android"))]
    if let Some(p) = saved_pos {
        restore_position(&ui, p);
    }
    #[cfg(not(target_os = "android"))]
    for ms in [30, 300] {
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(ms), move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some((w, h)) = saved_size {
                ui.window()
                    .set_size(slint::LogicalSize::new(w as f32, h as f32));
            }
            if let Some(p) = saved_pos {
                restore_position(&ui, p);
            }
        });
    }
    let keeper = slint::Timer::default();
    keeper.start(slint::TimerMode::Repeated, Duration::from_secs(2), {
        let app = app.clone();
        let weak = ui.as_weak();
        let mut last: Option<Geometry> = None;
        move || {
            let Some(ui) = weak.upgrade() else { return };
            #[cfg(not(target_os = "android"))]
            {
                let now = window_geometry(&ui);
                if std::env::var_os("GLASSLET_DEBUG_KEYS").is_some() {
                    eprintln!(
                        "geometry {now:?} physical {:?} scale {}",
                        ui.window().size(),
                        ui.window().scale_factor()
                    );
                }
                // The first look only records where it starts.
                if last.is_some() && last != Some(now) {
                    remember(&mut app.borrow_mut(), &ui);
                }
                last = Some(now);
            }
            #[cfg(target_os = "android")]
            let _ = &mut last;
            let mut needs_refresh = false;
            {
                let mut a = app.borrow_mut();
                if a.dirty || a.rates_dirty {
                    needs_refresh |= a.save();
                }
                needs_refresh |= a.reload_external();
            }
            if needs_refresh {
                refresh(&ui, &app.borrow(), None, None);
            }
        }
    });
    // Settings and history over Google Drive, on their own schedule
    // (SUITE-SYNC-DESIGN §6); quiet: a row in Settings only.
    let settings_tick = slint::Timer::default();
    settings_tick.start(slint::TimerMode::Repeated, Duration::from_secs(1), {
        let app = app.clone();
        let weak = ui.as_weak();
        move || {
            let changed = app
                .borrow_mut()
                .settings_sync
                .tick(glasslet_shell::time::now_ms(), false);
            // A sign-in's or sign-out's end, for when Settings is closed.
            if let Some((bad, words)) = app.borrow_mut().settings_sync.panel.take_news(i18n::lang())
            {
                toast(i32::from(bad), &words, "");
            }
            if changed && let Some(ui) = weak.upgrade() {
                refresh(&ui, &app.borrow(), None, None);
            }
        }
    });
    let r = ui.run();
    // Android ends the loop when the app leaves (Back); keep what changed.
    app.borrow_mut().save();
    app.borrow_mut().settings_sync.finish_before_quit();
    r
}

#[cfg(test)]
mod tests {
    use super::{key_id, marked_md, percent_decode};
    use glasslet_calc_core::keys::{Mode, Shift};

    #[test]
    fn keyboard_map() {
        let s = Shift::default();
        let k = |t, c, a| key_id(t, c, a, s, Mode::Standard);
        assert_eq!(k("7", false, false).as_deref(), Some("d7"));
        assert_eq!(k("p", false, false).as_deref(), Some("tint"));
        assert_eq!(k("y", false, false).as_deref(), Some("page:record"));
        assert_eq!(k("t", false, false).as_deref(), Some("root"));
        assert_eq!(k("c", true, false).as_deref(), Some("copy"));
        assert_eq!(k("c", false, true).as_deref(), Some("copy-sub"));
        assert_eq!(k("\\", true, false).as_deref(), Some("radix-affix"));
        assert_eq!(k("\u{f72c}", true, false).as_deref(), Some("mode-prev"));
        assert_eq!(k("v", true, false).as_deref(), Some("paste"));
        assert_eq!(k("v", false, true).as_deref(), Some("paste-sub"));
        assert_eq!(k("+", true, false).as_deref(), Some("madd"));
        assert_eq!(k(",", false, true).as_deref(), Some("group-unit"));
        assert_eq!(k("4", true, false).as_deref(), Some("mode:radix"));
        assert_eq!(k("\u{f703}", false, false).as_deref(), Some("mode-next"));
        assert_eq!(k("\\", false, false), None);
        assert_eq!(k("7", false, true), None);
        assert_eq!(k("o", false, false).as_deref(), Some("page:settings"));
        assert_eq!(k(",", false, false).as_deref(), Some("toggle-grouping"));
        assert_eq!(k("q", false, false).as_deref(), Some("quit"));
        assert_eq!(k("n", false, false), None);
        let r = |t| key_id(t, false, false, s, Mode::Radix);
        assert_eq!(r("\\").as_deref(), Some("radix-swap"));
        assert_eq!(r("j").as_deref(), Some("and"));
    }

    #[test]
    fn marked_text_parses() {
        for (text, q) in [
            ("1 + 2 × (3)", "2"),
            ("-5", ""),
            ("= 15", "15"),
            ("<b>#1 a_b *x*", "a_b"),
            ("메모 Memo", "memo"),
            ("x\ny", "y"),
        ] {
            let md = marked_md(text, q);
            assert!(
                slint::StyledText::from_markdown(&md).is_ok(),
                "{text:?} → {md:?}"
            );
            assert_eq!(md.contains("<u>"), !q.is_empty(), "{md}");
        }
    }

    #[test]
    fn tips_parse() {
        for (lang, _) in super::TIPS {
            glasslet_calc_core::i18n::set_lang(lang);
            let tips = super::tips();
            assert_eq!(tips.len(), 15, "{lang}");
            for (title, body) in &tips {
                assert!(
                    !title.is_empty() && !body.contains("####"),
                    "{lang}: {title}"
                );
                assert!(
                    slint::StyledText::from_markdown(body).is_ok(),
                    "{lang}: {title}"
                );
            }
        }
    }

    #[test]
    fn file_uri() {
        assert_eq!(
            percent_decode("/home/a/My%20Files/x.csv"),
            "/home/a/My Files/x.csv"
        );
        assert_eq!(percent_decode("/a%2"), "/a%2");
    }
}

#[cfg(test)]
mod setting_tests {
    use super::*;

    #[test]
    fn sliders_and_groups() {
        let dir = std::env::temp_dir().join(format!("glasslet-test-{}", std::process::id()));
        // SAFETY: the test sets its own config folder before anything reads it.
        unsafe { std::env::set_var("GLASSLET_CONFIG_DIR", &dir) };
        let mut app = App::load();
        setting(&mut app, "places:3");
        assert_eq!(app.prefs.format.decimal_level, 2);
        setting(&mut app, "places:0");
        assert_eq!(app.prefs.format.decimal_level, -1);
        setting(&mut app, "group-unit:1");
        assert_eq!(app.prefs.format.grouping_unit, 4);
        setting(&mut app, "group-unit:0");
        assert_eq!(app.prefs.format.grouping_unit, 3);
        let _ = std::fs::remove_dir_all(dir);
    }
}
