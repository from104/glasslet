//! Files: settings, history and rates on disk, import and export.

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use glasslet_calc_core::currency::Rates;
use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::formula::Input;
use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Shift;
use glasslet_calc_core::{Calculator, history};
use glasslet_shell::paths::{DirLock, app_config_dir, mtime, write_atomic};
use glasslet_shell::time::now_ms;

use super::app::{After, App, Unsaved};
use super::field::CLIP_BAD;
use super::platform;
use super::toast::toast_for;

const SETTINGS: &str = "settings.json";
const RATES: &str = "rates.json";
const HISTORY: &str = "history.csv";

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

impl App {
    pub fn load() -> Self {
        let mut app = App {
            settings_sync: glasslet_settings_sync::auto::Auto::new("calc"),
            calc: Calculator::new(),
            shift: Shift::default(),
            prefs: Prefs::default(),
            query: String::new(),
            saved: Default::default(),
            saved_prefs: Prefs::default(),
            saved_records: Vec::new(),
            unsaved: Unsaved::default(),
            mtimes: Default::default(),
            clipboard: platform::Clipboard::default(),
            dir: app_config_dir("calc", &[SETTINGS, HISTORY, RATES]),
            picker: None,
            pick_query: String::new(),
            after: After::default(),
            formula: Input::default(),
            page: String::new(),
            page_back: Vec::new(),
            picked: std::collections::BTreeSet::default(),
            pick_anchor: None,
            page_query: String::new(),
            doc_open: std::collections::HashSet::default(),
            shown: RefCell::default(),
            #[cfg(not(target_os = "android"))]
            on_top_applied: None,
            rates: Rates::default(),
            fetching: false,
            act: std::cell::Cell::default(),
            confirm: None,
            tips_open: false,
            tip_index: 0,
            act_seq: std::cell::Cell::default(),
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
        if let Some(c) = app
            .prefs
            .current
            .clone()
            .filter(|_| !app.prefs.behaviour.init_panel)
        {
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

    /// Save modified settings/history/rates under a short-timeout lock,
    /// performing a 3-way merge if `glasslet-cli` updated files on disk since
    /// our last sync. Never blocks the UI for long and never writes without
    /// holding the lock; if the lock is busy, marks `dirty` for retry on the
    /// next tick. Returns `true` when external CLI state was merged in.
    pub fn save(&mut self) -> bool {
        let Some(dir) = self.dir.clone() else {
            return false;
        };
        let gui_memory = self.calc.memory();
        let gui_current = (!self.prefs.behaviour.init_panel).then(|| self.calc.current_number());
        self.prefs.memory = gui_memory;
        self.prefs.shift_locked = self.shift.locked;
        self.prefs.current = gui_current;
        self.prefs.formula_draft = self.formula.expr.clone();

        let pending_settings = self.prefs.to_json(None) != self.saved.0;
        let pending_history = history::to_csv(self.calc.records()) != self.saved.1;
        if !pending_settings && !pending_history && !self.unsaved.files && !self.unsaved.rates {
            return false;
        }

        let Ok(Some(_lock)) = DirLock::try_acquire_for(&dir, Duration::from_millis(50)) else {
            self.unsaved.files = true;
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
        if final_csv == disk_csv {
            self.saved.1 = disk_csv;
            self.saved_records = self.calc.records().to_vec();
            self.mtimes.1 = mtime(&hist_path);
        } else if write_atomic(&hist_path, &final_csv).is_ok() {
            self.saved.1 = final_csv;
            self.saved_records = self.calc.records().to_vec();
            self.mtimes.1 = mtime(&hist_path);
        } else {
            all_ok = false;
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
                        self.after.lang_changed = true;
                    }
                    self.apply_mode();
                    merged_external = true;
                }
            }
        }
        let final_settings = self.prefs.to_json(None);
        if final_settings == disk_settings {
            self.saved.0 = disk_settings;
            self.saved_prefs = self.prefs.clone();
            self.mtimes.0 = mtime(&set_path);
        } else if write_atomic(&set_path, &final_settings).is_ok() {
            self.saved.0 = final_settings;
            self.saved_prefs = self.prefs.clone();
            self.mtimes.0 = mtime(&set_path);
        } else {
            all_ok = false;
        }

        // 3. Rates: flush deferred rate update under the same lock.
        if self.unsaved.rates {
            let rates_path = dir.join(RATES);
            if write_atomic(&rates_path, &self.rates.to_json()).is_ok() {
                self.mtimes.2 = mtime(&rates_path);
                self.unsaved.rates = false;
            } else {
                all_ok = false;
            }
        }

        self.unsaved.files = !all_ok;
        merged_external
    }

    /// Reload history, rates, or settings if an external process (e.g.
    /// `glasslet-cli`) modified the files on disk. Preserves record IDs.
    pub fn reload_external(&mut self) -> bool {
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
                self.after.lang_changed = true;
                self.saved.0 = text;
                self.saved_prefs = self.prefs.clone();
                changed = true;
            }
        }

        changed
    }

    /// Import from the clipboard: history CSV or settings JSON as text, or
    /// the path / `file://` URI of such a file (what a file manager copies).
    pub fn import(&mut self) -> Result<String, String> {
        let Some(text) = self.paste_text() else {
            return Err(t(CLIP_BAD).into());
        };
        let first = text.lines().next().unwrap_or("").trim();
        let path = first
            .strip_prefix("file://")
            .map_or_else(|| first.to_string(), percent_decode);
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
                self.after.lang_changed = true;
                Ok(t("Settings have been successfully imported.").into())
            }
            Err(_) => Err(t("Failed to import calculation records. The file may be corrupt or in the wrong format.").into()),
        }
    }

    /// `QCalc`'s settings export: everything, history included.
    pub fn export_settings(&self) {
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
            Err(()) => toast_for(1, t("Failed to export settings."), "", 5000),
        }
    }

    /// `QCalc` exportRecordsToCSV: a warning with nothing to export.
    pub fn export(&self) {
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
            Err(()) => toast_for(1, t("Failed to export calculation records."), "", 5000),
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

#[cfg(test)]
mod tests {
    use super::percent_decode;

    #[test]
    fn file_uri() {
        assert_eq!(
            percent_decode("/home/a/My%20Files/x.csv"),
            "/home/a/My Files/x.csv"
        );
        assert_eq!(percent_decode("/a%2"), "/a%2");
    }
}
