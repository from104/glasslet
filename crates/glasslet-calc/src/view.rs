//! The engine's state to the view.

use std::time::Duration;

use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Mode;
use glasslet_calc_core::{currency, i18n, keys, radix};
use glasslet_num::to_int;
use glasslet_shell::time::datetime;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::app::{App, MODES};
use super::docs::{doc_rows, show_tips};
use super::field::{field_label, field_parts, op_icon, sub_memory};
use super::keymap::{hint, key_tip};
use super::picker::picker_items;
use super::records::{marked, record_result};
use super::settings::setting_rows;
use super::toast::toast;
use super::words::{cat_name, cur_name, unit_desc};
use super::{AppWindow, ConvButton, DocButton, FaceData, HistoryItem, KeyDef, ModeTab};

thread_local! {
    /// Hides the memory again 3 s after the result field showed it.
    static MEMORY_TIMER: slint::Timer = slint::Timer::default();
}

/// Show the memory in the result field for 3 s (showMemoryTemporarily).
pub fn show_memory(ui: &AppWindow) {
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
        );
    });
}

/// New rows for a list the user may be stepping through with the keys:
/// same length, the rows change in place (the focused one stays); else a
/// new model.
fn keep_rows<T: Clone + PartialEq + 'static>(cur: &ModelRc<T>, new: Vec<T>) -> Option<ModelRc<T>> {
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

/// `QCalc`'s yes/no dialogs.
pub fn show_confirm(ui: &AppWindow, id: &str) {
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

fn conv(id: &str, label: &str, spoken: &str) -> ConvButton {
    ConvButton {
        id: id.into(),
        label: label.into(),
        spoken: spoken.into(),
        caption: SharedString::new(),
    }
}

/// A select box with a caption, as `QCalc`'s q-select.
fn select(id: &str, caption: &str, label: &str, spoken: &str) -> ConvButton {
    ConvButton {
        id: id.into(),
        label: label.into(),
        spoken: spoken.into(),
        caption: caption.into(),
    }
}

/// Start `QCalc`'s transitions when the mode or the page changed since the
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
        let idx = |m: Mode| to_int::<i32>(MODES.iter().position(|(x, _)| *x == m).unwrap_or(0));
        let n = to_int::<i32>(MODES.len());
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

/// Show the whole state, then what the last action has to say.
pub fn refresh(ui: &AppWindow, app: &App, error: Option<&str>, notice: Option<&str>) {
    let mode = app.mode();
    keep_old_face(ui, app);
    show_fields(ui, app);
    ui.set_conv_bar(ModelRc::new(VecModel::from(match mode {
        Mode::Radix => radix_bar(app),
        Mode::Unit => unit_bar(app),
        Mode::Currency => currency_bar(app),
        _ => Vec::new(),
    })));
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
    ui.set_keys(ModelRc::new(VecModel::from(key_faces(app))));
    show_page(ui, app);
    show_look(ui, app);
    play_transitions(ui, app);
    show_state(ui, app);
    show_history(ui, app);
    if let Some(e) = error.filter(|e| !e.is_empty()) {
        toast(1, e, "");
    }
    ui.set_formula_text(app.formula.expr.clone().into());
    if mode == Mode::Formula && !app.formula.last.is_empty() {
        ui.set_pending(app.formula.last.clone().into());
    }
    if let Some(n) = notice.filter(|n| !n.is_empty()) {
        toast(0, n, "");
    }
    ui.set_field_label(field_label(app).into());
    ui.set_op_icon(op_icon(app).into());
    show_tips(ui, app);
}

/// Before the new mode shows, keep the old face for the swipe.
fn keep_old_face(ui: &AppWindow, app: &App) {
    let old_mode = ui.get_mode();
    if app.prefs.look.animations && !old_mode.is_empty() && old_mode != app.mode().name() {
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
}

/// The result field and the converted one.
fn show_fields(ui: &AppWindow, app: &App) {
    let (prefix, number, suffix) = field_parts(app, false);
    ui.set_display(number.into());
    ui.set_display_prefix(prefix.into());
    ui.set_display_suffix(suffix.into());
    let (prefix, number, suffix) = field_parts(app, true);
    ui.set_sub_display(number.into());
    ui.set_sub_prefix(prefix.into());
    ui.set_sub_suffix(suffix.into());
}

/// The bases and the word size between the fields.
fn radix_bar(app: &App) -> Vec<ConvButton> {
    let rp = app.prefs.radix;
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

/// The category and the units between the fields.
fn unit_bar(app: &App) -> Vec<ConvButton> {
    let up = &app.prefs.unit;
    let (from, to) = up.pair();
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

/// The currencies and the age of the rates between the fields.
fn currency_bar(app: &App) -> Vec<ConvButton> {
    let cp = &app.prefs.currency;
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

/// The keypad's faces. `QCalc`'s added label: with it, keys keep their main
/// label and show the shift function small on top (bright while shifted);
/// without it, the shift swaps the labels.
fn key_faces(app: &App) -> Vec<KeyDef> {
    let calc = &app.calc;
    let mode = app.mode();
    let added = app.prefs.look.show_added_label;
    let base = keys::layout(mode, false);
    let top = keys::layout(mode, true);
    let act = app.act.take();
    base.iter()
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
                kind: i32::from(shown.kind),
                enabled,
                hint: hint(acting.keys.first().copied().unwrap_or("")).into(),
                alt_label: alt.into(),
                alt_active: added && app.shift.on && !alt.is_empty(),
                alt_id: other.id.into(),
                alt_enabled: keys::enabled(other, calc.radix()),
                shift_label: if s.id == b.id {
                    SharedString::new()
                } else {
                    s.label.into()
                },
                tip: if enabled {
                    key_tip(b, s, app.shift.on).into()
                } else {
                    t("Disabled button").into()
                },
                act: if act == Some(i) { app.act_seq.get() } else { 0 },
            }
        })
        .collect()
}

/// The page beside or instead of the calculator.
fn show_page(ui: &AppWindow, app: &App) {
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
    if let Some(m) = keep_rows(
        &ui.get_setting_rows(),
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
}

/// The glass and its motion.
fn show_look(ui: &AppWindow, app: &App) {
    ui.set_on_top(app.prefs.window_flags.always_on_top);
    ui.set_glass_alpha(f32::from(app.prefs.glass_opacity) / 100.0);
    ui.set_motion(app.prefs.look.animations);
    glasslet_shell::shown::set_animations(app.prefs.look.animations);
}

/// The shift, the memory and the calculation so far.
fn show_state(ui: &AppWindow, app: &App) {
    let calc = &app.calc;
    ui.set_shifted(app.shift.on);
    ui.set_shift_locked(app.shift.locked);
    ui.set_memory(
        calc.memory()
            .map_or_else(String::new, |m| app.num(&m))
            .into(),
    );
    ui.set_sub_memory(sub_memory(app).into());
    ui.set_pending(
        calc.pending_expression_with(&|s| app.num(s))
            .unwrap_or_default()
            .into(),
    );
}

/// The last lines, and the records as the search leaves them.
fn show_history(ui: &AppWindow, app: &App) {
    let calc = &app.calc;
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
                id: to_int::<i32>(r.id),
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
    ui.set_record_total(to_int::<i32>(calc.records().len()));
    ui.set_record_font_size(i32::from(app.prefs.record_font_size));
    ui.set_history_open(app.prefs.window_flags.history_open);
    ui.set_tint_index(app.prefs.tint);
    ui.set_can_undo(calc.can_undo_delete());
}
