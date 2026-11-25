//! Glasslet — a small, fast glass-panel calculator.
//!
//! The engine is `glasslet-core`; the view is `ui/app.slint`. This file only
//! connects them: key ids to engine calls, keyboard text to key ids, engine
//! state back to the view, plus files and the clipboard.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use glasslet_core::format::Prefs;
use glasslet_core::history;
use glasslet_core::keys::{self, Shift};
use glasslet_core::{CalcError, Calculator};
use slint::{ModelRc, SharedString, VecModel};

slint::include_modules!();

const SETTINGS: &str = "settings.json";
const HISTORY: &str = "history.csv";

struct App {
    calc: Calculator,
    shift: Shift,
    prefs: Prefs,
    query: String,
    /// What is on disk, to skip writes that change nothing.
    saved: (String, String),
    /// Kept alive: on X11 and Wayland the copied text lives as long as this.
    clipboard: Option<arboard::Clipboard>,
    dir: Option<PathBuf>,
}

/// `$GLASSLET_CONFIG_DIR`, else the platform config folder + `glasslet`.
fn config_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("GLASSLET_CONFIG_DIR") {
        return Some(d.into());
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("glasslet"))
}

/// Exports go to Downloads when it exists, else home.
fn export_dir() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| ".".into());
    let downloads = home.join("Downloads");
    if downloads.is_dir() { downloads } else { home }
}

/// Write via a temporary file and rename, so a crash never leaves half a file.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

impl App {
    fn load() -> Self {
        let mut app = App {
            calc: Calculator::new(),
            shift: Shift::default(),
            prefs: Prefs::default(),
            query: String::new(),
            saved: Default::default(),
            clipboard: None,
            dir: config_dir(),
        };
        if let Some(dir) = app.dir.clone() {
            if let Ok(text) = std::fs::read_to_string(dir.join(SETTINGS)) {
                let _ = app.prefs.merge_json(&text);
                app.saved.0 = text;
            }
            if let Ok(text) = std::fs::read_to_string(dir.join(HISTORY)) {
                if let Ok(records) = history::from_csv(&text) {
                    app.calc.load_records(records);
                }
                app.saved.1 = text;
            }
        }
        app.calc.set_memory(app.prefs.memory.as_deref());
        if app.prefs.shift_locked {
            app.shift = Shift { on: true, locked: true };
        }
        app
    }

    fn save(&mut self) {
        let Some(dir) = self.dir.clone() else { return };
        self.prefs.memory = self.calc.memory();
        self.prefs.shift_locked = self.shift.locked;
        let settings = self.prefs.to_json(None);
        if settings != self.saved.0 && write_atomic(&dir.join(SETTINGS), &settings).is_ok() {
            self.saved.0 = settings;
        }
        let csv = history::to_csv(self.calc.records());
        if csv != self.saved.1 && write_atomic(&dir.join(HISTORY), &csv).is_ok() {
            self.saved.1 = csv;
        }
    }

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }

    fn copy(&mut self, text: &str) -> &'static str {
        match self.clipboard().map(|c| c.set_text(text.to_string())) {
            Some(Ok(())) => "Copied",
            _ => "Could not copy",
        }
    }

    fn paste_text(&mut self) -> Option<String> {
        self.clipboard()?.get_text().ok()
    }

    /// Import from the clipboard: history CSV or settings JSON as text, or
    /// the path / `file://` URI of such a file (what a file manager copies).
    fn import(&mut self) -> String {
        let Some(text) = self.paste_text() else { return "Clipboard is empty".into() };
        let first = text.lines().next().unwrap_or("").trim();
        let path = first.strip_prefix("file://").map(percent_decode).unwrap_or_else(|| first.to_string());
        let body = if Path::new(&path).is_file() {
            match std::fs::read_to_string(&path) {
                Ok(b) => b,
                Err(e) => return format!("Could not read the file: {e}"),
            }
        } else {
            text
        };
        if let Ok(records) = history::from_csv(&body) {
            let n = records.len();
            self.calc.load_records(records);
            return format!("Imported {n} records");
        }
        let mut prefs = self.prefs.clone();
        match prefs.merge_json(&body) {
            Ok(records) => {
                self.prefs = prefs;
                self.calc.set_memory(self.prefs.memory.as_deref());
                self.shift = if self.prefs.shift_locked { Shift { on: true, locked: true } } else { Shift::default() };
                if let Some(rs) = records {
                    self.calc.load_records(rs);
                }
                "Settings imported".into()
            }
            Err(_) => "Copy a QCalc/Glasslet CSV or JSON file first".into(),
        }
    }

    fn export(&self) -> String {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let path = export_dir().join(format!("glasslet-records-{stamp}.csv"));
        match write_atomic(&path, &history::to_csv(self.calc.records())) {
            Ok(()) => format!("Saved to {}", path.display()),
            Err(e) => format!("Could not save: {e}"),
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
fn press(app: &mut App, ui: &AppWindow, id: &str) -> Result<Option<String>, CalcError> {
    let notice = match id {
        "tint" => {
            app.prefs.tint += 1;
            None
        }
        "history" => {
            app.prefs.history_open = !app.prefs.history_open;
            None
        }
        "search" => {
            app.prefs.history_open = true;
            ui.set_history_open(true);
            ui.invoke_focus_search();
            None
        }
        "copy" => {
            let text = app.calc.current_number();
            Some(app.copy(&text).to_string())
        }
        "paste" => match app.paste_text() {
            Some(t) if t.chars().any(|c| c.is_ascii_digit()) => {
                app.calc.paste(&t);
                None
            }
            _ => Some("Nothing to paste".into()),
        },
        "undo" => {
            app.calc.undo_delete();
            None
        }
        "font-" => {
            app.prefs.record_font_size = app.prefs.record_font_size.saturating_sub(1);
            None
        }
        "font+" => {
            app.prefs.record_font_size = (app.prefs.record_font_size + 1).min(2);
            None
        }
        "group-unit" => {
            let f = &mut app.prefs.format;
            f.grouping_unit = if f.grouping_unit == 3 { 4 } else { 3 };
            None
        }
        _ => {
            let used = keys::press(&mut app.calc, &mut app.shift, id)?;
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
            Some("Deleted — Undo puts it back".into())
        }
        "undo" => {
            app.calc.undo_delete();
            None
        }
        "clear" => {
            app.calc.clear_records();
            Some("History cleared".into())
        }
        "export" => Some(app.export()),
        "import" => Some(app.import()),
        _ => None,
    }
}

/// Keyboard text → key id. `p` cycles the tint (QCalc's `t` is ⁿ√x), `y`
/// shows the history. With Ctrl: QCalc's C/V, F (search), Z (undo),
/// [ ] (history text size). With Alt: `,` switches 3/4-digit grouping.
fn key_id(text: &str, ctrl: bool, alt: bool, shift: Shift) -> Option<String> {
    let own = match (ctrl, alt, text) {
        (false, false, "p") => "tint",
        (false, false, "y") => "history",
        (true, false, "c" | "C") => "copy",
        (true, false, "v" | "V") => "paste",
        (true, false, "f" | "F") => "search",
        (true, false, "z" | "Z") => "undo",
        (true, false, "[") => "font-",
        (true, false, "]") => "font+",
        (false, true, ",") => "group-unit",
        (_, true, _) => return None,
        _ => return keys::key_id(text, ctrl, shift),
    };
    Some(own.into())
}

fn refresh(ui: &AppWindow, app: &App, error: Option<CalcError>, notice: Option<String>) {
    let calc = &app.calc;
    let f = &app.prefs.format;
    ui.set_display(calc.display_with(f).into());
    ui.set_shifted(app.shift.on);
    ui.set_shift_locked(app.shift.locked);
    ui.set_memory(calc.memory().map(|m| f.number(&m)).unwrap_or_default().into());
    ui.set_pending(calc.pending_expression().unwrap_or_default().into());
    let lines: Vec<SharedString> = calc
        .records()
        .iter()
        .take(3)
        .rev()
        .map(|r| format!("{} = {}", r.expression(), f.number(&r.result)).into())
        .collect();
    ui.set_history(ModelRc::new(VecModel::from(lines)));
    let items: Vec<HistoryItem> = calc
        .records()
        .iter()
        .filter(|r| r.matches(&app.query))
        .map(|r| HistoryItem {
            id: r.id as i32,
            expr: r.expression().into(),
            result: f.number(&r.result).into(),
            memo: r.memo.clone().into(),
        })
        .collect();
    ui.set_records(ModelRc::new(VecModel::from(items)));
    ui.set_record_font_size(app.prefs.record_font_size as i32);
    ui.set_history_open(app.prefs.history_open);
    ui.set_tint_index(app.prefs.tint);
    ui.set_can_undo(calc.can_undo_delete());
    ui.set_error(error.map(|e| e.to_string()).unwrap_or_default().into());
    if let Some(n) = notice {
        ui.set_notice(n.into());
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    // Wayland app id / X11 class, so the desktop matches the .desktop file.
    // It needs the platform that AppWindow::new() starts, and must come
    // before the window is shown.
    slint::set_xdg_app_id("io.github.from104.glasslet")?;
    let app = Rc::new(RefCell::new(App::load()));
    let debug = std::env::var_os("GLASSLET_DEBUG_KEYS").is_some();
    if let Some((w, h)) = app.borrow().prefs.window {
        ui.window().set_size(slint::LogicalSize::new(w as f32, h as f32));
    }

    let run = {
        let app = app.clone();
        let weak = ui.as_weak();
        move |id: &str| -> bool {
            let Some(ui) = weak.upgrade() else { return false };
            let mut a = app.borrow_mut();
            let (used, err, notice) = match press(&mut a, &ui, id) {
                Ok(Some(n)) if n.is_empty() => (false, None, None),
                Ok(n) => (true, None, Some(n.unwrap_or_default())),
                Err(e) => (true, Some(e), Some(String::new())),
            };
            if used {
                refresh(&ui, &a, err, notice);
                a.save();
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
        move |text, ctrl, alt| {
            if debug {
                eprintln!("key={:?} ctrl={ctrl} alt={alt}", text.as_str());
            }
            let shift = app.borrow().shift;
            key_id(&text, ctrl, alt, shift).is_some_and(|id| run(&id))
        }
    });
    ui.on_history_action({
        let app = app.clone();
        let weak = ui.as_weak();
        move |kind, id, text| {
            let Some(ui) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            let notice = history_action(&mut a, &kind, id as u64, &text);
            refresh(&ui, &a, None, Some(notice.unwrap_or_default()));
            a.save();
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
    ui.window().on_close_requested({
        let app = app.clone();
        let weak = ui.as_weak();
        move || {
            if let Some(ui) = weak.upgrade() {
                let size = ui.window().size().to_logical(ui.window().scale_factor());
                let mut a = app.borrow_mut();
                a.prefs.window = Some((size.width.round() as u32, size.height.round() as u32));
                a.save();
            }
            slint::CloseRequestResponse::HideWindow
        }
    });

    refresh(&ui, &app.borrow(), None, None);
    ui.run()
}

#[cfg(test)]
mod tests {
    use super::{key_id, percent_decode};
    use glasslet_core::keys::Shift;

    #[test]
    fn keyboard_map() {
        let s = Shift::default();
        assert_eq!(key_id("7", false, false, s).as_deref(), Some("d7"));
        assert_eq!(key_id("p", false, false, s).as_deref(), Some("tint"));
        assert_eq!(key_id("y", false, false, s).as_deref(), Some("history"));
        assert_eq!(key_id("t", false, false, s).as_deref(), Some("root"));
        assert_eq!(key_id("c", true, false, s).as_deref(), Some("copy"));
        assert_eq!(key_id("+", true, false, s).as_deref(), Some("madd"));
        assert_eq!(key_id(",", false, true, s).as_deref(), Some("group-unit"));
        assert_eq!(key_id("7", false, true, s), None);
        assert_eq!(key_id("o", false, false, s), None);
    }

    #[test]
    fn file_uri() {
        assert_eq!(percent_decode("/home/a/My%20Files/x.csv"), "/home/a/My Files/x.csv");
        assert_eq!(percent_decode("/a%2"), "/a%2");
    }
}
