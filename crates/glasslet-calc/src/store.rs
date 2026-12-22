//! Files: settings, history and rates on disk, import and export.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime};

use glasslet_calc_core::currency::Rates;
use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::formula::Input;
use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Shift;
use glasslet_calc_core::{Calculator, Record, history};
use glasslet_shell::paths::{DirLock, app_config_dir, mtime, write_atomic};
use glasslet_shell::time::now_ms;

use super::app::{After, App, Unsaved};
use super::field::CLIP_BAD;
use super::platform;
use super::toast::toast_for;

const SETTINGS: &str = "settings.json";
const RATES: &str = "rates.json";
const HISTORY: &str = "history.csv";

/// What a write did: the file's new time, or that it failed; `None` for a
/// file that had nothing to write.
type Wrote = Option<Result<Option<SystemTime>, ()>>;

/// Files on their way to the disk, and what is on disk once they are there.
pub struct Writing {
    /// Settings, history, rates.
    done: Receiver<[Wrote; 3]>,
    settings: String,
    prefs: Prefs,
    csv: String,
    records: Vec<Record>,
    /// The rates were among them.
    rates: bool,
}

fn put(file: Option<(PathBuf, String)>) -> Wrote {
    let (path, text) = file?;
    Some(
        write_atomic(&path, &text)
            .map(|()| mtime(&path))
            .map_err(drop),
    )
}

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
        Self::load_from(app_config_dir("calc", &[SETTINGS, HISTORY, RATES]))
    }

    /// The app as the files in `dir` have it; nothing is kept without one.
    fn load_from(dir: Option<PathBuf>) -> Self {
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
            writing: None,
            mtimes: Default::default(),
            clipboard: platform::Clipboard::default(),
            dir,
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
    ///
    /// The files are written on a thread of their own, which holds the lock
    /// until they are on the disk: a busy disk takes seconds for that, and
    /// this is called for every key. A save asked for meanwhile is marked the
    /// same way. [`App::save_now`] waits for the disk.
    pub fn save(&mut self) -> bool {
        if self.still_writing(false) {
            self.unsaved.files = true;
            return false;
        }
        self.write_out(true)
    }

    /// Save and wait until it is on the disk: before the app ends.
    pub fn save_now(&mut self) {
        self.still_writing(true);
        self.write_out(false);
        self.still_writing(true);
    }

    fn write_out(&mut self, on_thread: bool) -> bool {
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

        let Ok(Some(lock)) = DirLock::try_acquire_for(&dir, Duration::from_millis(50)) else {
            self.unsaved.files = true;
            return false;
        };

        let mut merged_external = false;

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
        let mut history_file = None;
        if final_csv == disk_csv {
            self.saved.1 = disk_csv;
            self.saved_records = self.calc.records().to_vec();
            self.mtimes.1 = mtime(&hist_path);
        } else {
            history_file = Some((hist_path, final_csv.clone()));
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
        let mut settings_file = None;
        if final_settings == disk_settings {
            self.saved.0 = disk_settings;
            self.saved_prefs = self.prefs.clone();
            self.mtimes.0 = mtime(&set_path);
        } else {
            settings_file = Some((set_path, final_settings.clone()));
        }

        // 3. Rates: flush deferred rate update under the same lock.
        let rates_file = std::mem::take(&mut self.unsaved.rates)
            .then(|| (dir.join(RATES), self.rates.to_json()));

        self.unsaved.files = false;
        if settings_file.is_some() || history_file.is_some() || rates_file.is_some() {
            let (tell, done) = channel();
            self.writing = Some(Writing {
                done,
                settings: final_settings,
                prefs: self.prefs.clone(),
                csv: final_csv,
                records: self.calc.records().to_vec(),
                rates: rates_file.is_some(),
            });
            let write = move || {
                let wrote = [put(settings_file), put(history_file), put(rates_file)];
                drop(lock);
                let _ = tell.send(wrote);
            };
            if on_thread {
                // One that does not start drops `tell`: seen as a failed write.
                let _ = std::thread::Builder::new().spawn(write);
            } else {
                write();
            }
        }
        merged_external
    }

    /// Takes in a write that ended. True while one still runs (never after
    /// `wait`). What is on disk changes only here, so a failed write is tried
    /// again and still merges against the last text known to be there.
    fn still_writing(&mut self, wait: bool) -> bool {
        let Some(w) = self.writing.take() else {
            return false;
        };
        let wrote = if wait {
            w.done.recv().ok()
        } else {
            match w.done.try_recv() {
                Err(TryRecvError::Empty) => {
                    self.writing = Some(w);
                    return true;
                }
                r => r.ok(),
            }
        };
        // The thread ended without a word: what it had is written again.
        let [settings, history, rates] =
            wrote.unwrap_or([Some(Err(())), Some(Err(())), w.rates.then_some(Err(()))]);
        match settings {
            Some(Ok(t)) => {
                self.saved.0 = w.settings;
                self.saved_prefs = w.prefs;
                self.mtimes.0 = t;
            }
            Some(Err(())) => self.unsaved.files = true,
            None => {}
        }
        match history {
            Some(Ok(t)) => {
                self.saved.1 = w.csv;
                self.saved_records = w.records;
                self.mtimes.1 = t;
            }
            Some(Err(())) => self.unsaved.files = true,
            None => {}
        }
        match rates {
            Some(Ok(t)) => self.mtimes.2 = t,
            Some(Err(())) => self.unsaved.rates = true,
            None => {}
        }
        false
    }

    /// Reload history, rates, or settings if an external process (e.g.
    /// `glasslet-cli`) modified the files on disk. Preserves record IDs.
    pub fn reload_external(&mut self) -> bool {
        // Our own write is no edit from outside.
        if self.still_writing(false) {
            return false;
        }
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
    use super::*;

    /// An app on an empty folder of its own.
    fn app(name: &str) -> (App, PathBuf) {
        let dir = std::env::temp_dir().join(format!("glasslet-calc-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = App::load_from(Some(dir.clone()));
        (a, dir)
    }

    #[test]
    fn a_save_during_a_write_is_kept_for_the_next() {
        let (mut a, dir) = app("during");
        let (tell, done) = channel();
        a.writing = Some(Writing {
            done,
            settings: String::new(),
            prefs: a.prefs.clone(),
            csv: String::new(),
            records: Vec::new(),
            rates: false,
        });
        a.prefs.tint = 2;
        a.save();
        assert!(a.unsaved.files && !a.reload_external());
        tell.send([None; 3]).unwrap();
        a.save_now();
        let text = std::fs::read_to_string(dir.join(SETTINGS)).unwrap();
        assert!(!a.unsaved.files && text == a.prefs.to_json(None) && text == a.saved.0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failed_write_is_tried_again() {
        let (mut a, dir) = app("failed");
        // A folder where the file belongs: the rename onto it fails.
        std::fs::create_dir_all(dir.join(SETTINGS)).unwrap();
        a.prefs.tint = 1;
        a.save_now();
        assert!(
            a.unsaved.files && a.saved.0.is_empty(),
            "not the merge base"
        );
        std::fs::remove_dir(dir.join(SETTINGS)).unwrap();
        a.save_now();
        assert!(!a.unsaved.files && dir.join(SETTINGS).is_file());
        std::fs::remove_dir_all(dir).unwrap();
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
