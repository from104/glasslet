//! Glasslet Calc for Android, first cut: the standard and programmer
//! modes of glasslet-calc-core on a touch keypad, with history.
//! Arithmetic lives in the core; this file only maps state to the view.
slint::include_modules!();

mod hangul_font;

use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::i18n::{self, t};
use glasslet_calc_core::keys::{self, Mode, Shift};
use glasslet_calc_core::{Calculator, history, radix};
use slint::{ModelRc, SharedString, VecModel};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const HISTORY: &str = "history.csv";
const STATE: &str = "state.json";

struct App {
    calc: Calculator,
    shift: Shift,
    prefs: Prefs,
    dir: PathBuf,
    notice: String,
}

impl App {
    fn mode(&self) -> Mode {
        if self.prefs.mode == Mode::Radix { Mode::Radix } else { Mode::Standard }
    }

    fn apply_mode(&mut self) {
        let r = if self.mode() == Mode::Radix { self.prefs.radix.source } else { 10 };
        self.calc.set_radix(r);
        self.calc.set_word_size(self.prefs.radix.word_size);
    }

    fn num(&self, s: &str) -> String {
        if self.mode() == Mode::Radix && self.prefs.radix.source != 10 {
            self.prefs.format_for(Mode::Radix).group(&radix::decimal_text_to(s, self.prefs.radix.source))
        } else {
            self.prefs.format_for(self.mode()).number(s)
        }
    }

    fn load(dir: PathBuf) -> Self {
        let mut app = App { calc: Calculator::new(), shift: Shift::default(), prefs: Prefs::default(), dir, notice: String::new() };
        if let Ok(text) = std::fs::read_to_string(app.dir.join(HISTORY))
            && let Ok(records) = history::from_csv_with_ids(&text)
        {
            app.calc.load_records_preserving_ids(records);
        }
        if let Ok(text) = std::fs::read_to_string(app.dir.join(STATE))
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&text)
        {
            if v["mode"].as_str() == Some("radix") {
                app.prefs.mode = Mode::Radix;
            }
            let base = |k: &str, d: u32| v[k].as_u64().map(|x| x as u32).filter(|x| radix::RADIXES.contains(x)).unwrap_or(d);
            app.prefs.radix.source = base("source", app.prefs.radix.source);
            app.prefs.radix.target = base("target", app.prefs.radix.target);
            app.calc.set_memory(v["memory"].as_str());
        }
        app.apply_mode();
        app
    }

    /// Writes beside, then renames, so a kill mid-write keeps the old file.
    fn write(&self, name: &str, text: &str) {
        let tmp = self.dir.join(format!("{name}.tmp"));
        let ok = std::fs::write(&tmp, text).and_then(|_| std::fs::File::open(&tmp)?.sync_all()).and_then(|_| std::fs::rename(&tmp, self.dir.join(name)));
        if let Err(e) = ok {
            log::warn!("save {name}: {e}");
        }
    }

    fn save(&self) {
        self.write(HISTORY, &history::to_csv(self.calc.records()));
        let state = serde_json::json!({
            "mode": self.mode().name(),
            "source": self.prefs.radix.source,
            "target": self.prefs.radix.target,
            "memory": self.calc.memory(),
        });
        self.write(STATE, &state.to_string());
    }
}

fn press(app: &mut App, id: &str) -> Result<(), String> {
    match id {
        "mode:calc" | "mode:radix" => {
            app.prefs.mode = if id == "mode:radix" { Mode::Radix } else { Mode::Standard };
            app.apply_mode();
        }
        "radix-src" | "radix-tgt" | "radix-swap" => {
            let r = &mut app.prefs.radix;
            let next = |x: u32| radix::RADIXES[(radix::RADIXES.iter().position(|v| *v == x).unwrap_or(0) + 1) % 4];
            match id {
                "radix-src" => r.source = next(r.source),
                "radix-tgt" => r.target = next(r.target),
                _ => std::mem::swap(&mut r.source, &mut r.target),
            }
            app.apply_mode();
        }
        "clear-history" => app.calc.clear_records(),
        p if p.starts_with("long:") => {
            // The other layer's key; an unlocked shift drops (QCalc handleLongPress).
            let was = app.shift;
            let r = press(app, &p[5..]);
            if was.on && !was.locked {
                app.shift.on = false;
            }
            return r;
        }
        "disabled" => return Err(t("Disabled button").into()),
        _ => {
            let mode = app.mode();
            keys::press(&mut app.calc, &mut app.shift, mode, id).map_err(|e| t(&e.to_string()).to_string())?;
        }
    }
    Ok(())
}

fn refresh(app: &App, ui: &AppWindow) {
    let mode = app.mode();
    let calc = &app.calc;
    let f = app.prefs.format_for(mode);
    let rp = app.prefs.radix;
    ui.set_mode(mode.name().into());
    ui.set_value(calc.display_with(&f).into());
    let num = |s: &str| app.num(s);
    ui.set_expr(calc.pending_expression_with(&num).unwrap_or_default().into());
    ui.set_memory(calc.memory().map(|m| app.num(&m)).unwrap_or_default().into());
    ui.set_notice(app.notice.as_str().into());
    if mode == Mode::Radix {
        ui.set_prefix(SharedString::new());
        ui.set_suffix(radix::suffix(rp.source).into());
        ui.set_sub_value(f.group(&radix::decimal_text_to(&calc.current_number(), rp.target)).into());
        ui.set_sub_suffix(radix::suffix(rp.target).into());
        ui.set_src_label(t(radix::name(rp.source)).into());
        ui.set_tgt_label(t(radix::name(rp.target)).into());
    } else {
        ui.set_prefix(SharedString::new());
        ui.set_suffix(SharedString::new());
    }
    let base = keys::layout(mode, false);
    let top = keys::layout(mode, true);
    let keys: Vec<KeyDef> = base
        .iter()
        .zip(top)
        .map(|(b, s)| {
            let acting = if app.shift.on { s } else { b };
            let other = if app.shift.on { b } else { s };
            let alt = if s.id != b.id { s.label } else { "" };
            KeyDef {
                id: acting.id.into(),
                label: b.label.into(),
                spoken: t(acting.spoken).into(),
                kind: b.kind as i32,
                enabled: keys::enabled(acting, calc.radix()),
                hint: SharedString::new(),
                alt_label: alt.into(),
                alt_active: app.shift.on && !alt.is_empty(),
                alt_id: other.id.into(),
                alt_enabled: keys::enabled(other, calc.radix()),
                shift_label: if s.id != b.id { s.label.into() } else { SharedString::new() },
                tip: SharedString::new(),
                act: 0,
            }
        })
        .collect();
    ui.set_keys(ModelRc::new(VecModel::from(keys)));
    ui.set_shifted(app.shift.on);
    let recs: Vec<Rec> = calc
        .records()
        .iter()
        .map(|r| Rec { id: r.id as i32, expr: r.expression_with(&num).into(), result: app.num(&r.result).into() })
        .collect();
    ui.set_records(ModelRc::new(VecModel::from(recs)));
}

fn texts(ui: &AppWindow) {
    let x = ui.global::<Txt>();
    x.set_standard(t("Calc").into());
    x.set_radix(t("Radix").into());
    x.set_history(t("History").into());
    x.set_no_history(t("No history").into());
    x.set_clear_history(t("Clear history").into());
    x.set_back(t("Back").into());
    x.set_memory(t("Memory ").into());
    x.set_from(t("From").into());
    x.set_to(t("To").into());
    x.set_swap(t("Swap").into());
    x.set_use_result(t("Use this result").into());
}

#[unsafe(no_mangle)]
fn android_main(android: slint::android::AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("glasslet-calc"));
    let dir = android.internal_data_path().unwrap_or_else(|| PathBuf::from("."));
    if let Some(lang) = android.config().language() {
        i18n::set_lang(&lang);
    }
    slint::android::init(android).expect("slint android init");
    hangul_font::ensure();

    let ui = AppWindow::new().expect("window");
    texts(&ui);
    let app = Rc::new(RefCell::new(App::load(dir)));
    refresh(&app.borrow(), &ui);

    let weak = ui.as_weak();
    let a = app.clone();
    ui.on_press(move |id| {
        let Some(ui) = weak.upgrade() else { return };
        let mut app = a.borrow_mut();
        let records = app.calc.records().len();
        app.notice = match press(&mut app, &id) {
            Ok(()) => String::new(),
            Err(e) => e,
        };
        refresh(&app, &ui);
        // Save on what is worth keeping: a new record, the mode, the bases.
        if app.calc.records().len() != records || id.starts_with("mode:") || id.starts_with("radix-") || id == "clear-history" || keys::is_memory(&id) {
            app.save();
        }
    });
    let weak = ui.as_weak();
    let a = app.clone();
    ui.on_use_record(move |rid| {
        let Some(ui) = weak.upgrade() else { return };
        let mut app = a.borrow_mut();
        if let Some(r) = app.calc.record(rid as u64).map(|r| r.result.clone()) {
            app.calc.set_number(&r);
        }
        app.notice.clear();
        refresh(&app, &ui);
        ui.set_history_open(false);
    });

    ui.run().expect("run");
    app.borrow().save();
}
