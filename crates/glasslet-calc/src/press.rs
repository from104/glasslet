//! A pressed key id to its action.

use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Mode;
use glasslet_calc_core::{Notice, formula, keys, radix, units};
use glasslet_num::to_int;
use slint::{ComponentHandle, Model};

use super::app::{App, Pick, mode_available};
use super::docs::tips;
use super::field::{copy_field, field_text, has_sub, paste_field, to_64};
use super::platform::TextClipboard;
use super::rates::{fetch_rates, maybe_fetch};
use super::records::record_action;
use super::settings::{look_next, sync_press};
use super::toast::{announce, toast};
use super::view::{refresh, show_memory};
use super::window::apply_window;
#[cfg(not(target_os = "android"))]
use super::window::remember;
use super::{AppWindow, Tip};

/// What a key did: the notice to show, if any (an empty one = the key was not
/// used), or an error for the display.
type Outcome = Result<Option<String>, String>;

/// The key has no use here.
const UNUSED: Outcome = Ok(Some(String::new()));

/// Keys the view handles itself, then the calculator's. Returns the notice to
/// show, if any. Errors are messages for the display.
fn press(app: &mut App, ui: &AppWindow, id: &str) -> Outcome {
    if let Some(other) = id.strip_prefix("long:") {
        // QCalc handleLongPress: the other layer's key; an unlocked shift drops.
        let was = app.shift;
        let r = press(app, ui, other);
        if was.on && !was.locked {
            app.shift.on = false;
        }
        return r;
    }
    if page_key(app, ui, id)
        || tips_key(app, id)
        || look_key(app, ui, id)
        || format_key(app, id)
        || record_key(app, ui, id)
        || picker_key(app, id)
        || convert_key(app, id)
    {
        return Ok(None);
    }
    match id {
        "close-page" => {
            // QCalc closeSubPage: wide keeps the history beside the keys.
            if app.page.is_empty() || (ui.get_wide() && app.page == "record") {
                return UNUSED;
            }
            app.close_page();
            Ok(None)
        }
        "copy" | "copy-sub" | "copy-num" | "copy-num-sub" | "paste" | "paste-sub" => {
            clipboard_key(app, id)
        }
        "disabled" => Ok(Some(t("Disabled button").into())),
        p if p.starts_with("rec-") => record_action(app, ui, p),
        "recs-copy" => copy_picked(app),
        m if m.starts_with("mode:") => {
            let Some(mode) = Mode::from_name(&m[5..]).filter(|m| mode_available(*m)) else {
                return Ok(Some(t("Not ported yet").into()));
            };
            app.prefs.mode = mode;
            app.apply_mode();
            Ok(None)
        }
        "rates" => {
            if !app.fetching {
                fetch_rates(ui.as_weak());
                app.fetching = true;
            }
            Ok(Some(t("Updating rates…").into()))
        }
        "radix-src" | "radix-tgt" | "radix-swap" | "word" | "radix-show" | "radix-affix" => {
            radix_key(app, id)
        }
        "edit" => {
            if app.mode() != Mode::Formula {
                return UNUSED;
            }
            ui.invoke_edit_formula();
            Ok(None)
        }
        _ => calc_key(app, ui, id),
    }
}

/// The pages, the search and the window.
fn page_key(app: &mut App, ui: &AppWindow, id: &str) -> bool {
    match id {
        "history" => {
            if app.page == "record" {
                app.close_page();
            } else {
                app.open_page("record");
            }
        }
        p if p.starts_with("page:") => {
            let want = &p[5..];
            // Back ("page:"), or the same page again, closes it: back where it was.
            if want.is_empty() || app.page == want {
                app.close_page();
            } else {
                app.open_page(want);
            }
            app.page_query.clear();
        }
        p if p.starts_with("go:") => {
            // F1–F4: a second press closes the page (as its button).
            let want = p[3..].to_string();
            if app.page == want {
                app.close_page();
            } else {
                app.open_page(&want);
            }
            app.page_query.clear();
        }
        // F5: the settings sync now (a no-op while it is off).
        "sync-now" => {
            sync_press(app, "sync-now");
        }
        "quit" => {
            #[cfg(not(target_os = "android"))]
            remember(app, ui);
            app.save();
            let _ = ui.hide();
        }
        "search" => {
            if !ui.get_wide() {
                app.open_page("record");
            }
            ui.set_search_shown(true);
            ui.invoke_focus_search();
        }
        "settings" => {
            app.open_page("settings");
        }
        _ => return false,
    }
    true
}

/// The tips dialog.
fn tips_key(app: &mut App, id: &str) -> bool {
    match id {
        "tips" => {
            app.tips_open = true;
        }
        "tip-prev" | "tip-next" => {
            let n = tips().len().max(1);
            app.tip_index = if id == "tip-next" {
                (app.tip_index + 1) % n
            } else {
                (app.tip_index + n - 1) % n
            };
        }
        "tips-close" => {
            app.tips_open = false;
        }
        "tips-on-start" => {
            app.prefs.show_tips = !app.prefs.show_tips;
        }
        _ => return false,
    }
    true
}

/// The glass and what the window shows of it.
fn look_key(app: &mut App, ui: &AppWindow, id: &str) -> bool {
    match id {
        "tint" => {
            app.prefs.tint += 1;
        }
        "mem-show" => {
            if app.calc.memory().is_some() {
                show_memory(ui);
            }
        }
        "look" => {
            look_next();
        }
        "pin" => {
            app.prefs.window_flags.always_on_top = !app.prefs.window_flags.always_on_top;
            apply_window(app, ui);
            // The pin in the glass bar shows the state (기현님: no toast).
        }
        _ => return false,
    }
    true
}

/// How numbers and the records are written.
fn format_key(app: &mut App, id: &str) -> bool {
    match id {
        "toggle-grouping" => {
            let m = app.mode();
            let f = app.prefs.format_mut(m);
            f.use_grouping = !f.use_grouping;
        }
        "places-" | "places+" => {
            let m = app.mode();
            let f = app.prefs.format_mut(m);
            f.decimal_level = if id == "places+" {
                (f.decimal_level + 1).min(5)
            } else {
                (f.decimal_level - 1).max(-1)
            };
        }
        "toggle-added-label" => {
            app.prefs.look.show_added_label = !app.prefs.look.show_added_label;
        }
        "toggle-init" => {
            app.prefs.behaviour.init_panel = !app.prefs.behaviour.init_panel;
        }
        "toggle-per-mode" => {
            app.prefs.behaviour.per_mode = !app.prefs.behaviour.per_mode;
        }
        "font-" => {
            app.prefs.record_font_size = app.prefs.record_font_size.saturating_sub(1);
        }
        "font-cycle" => {
            app.prefs.record_font_size = (app.prefs.record_font_size + 1) % 3;
        }
        "font+" => {
            app.prefs.record_font_size = (app.prefs.record_font_size + 1).min(2);
        }
        "group-unit" => {
            let mode = app.mode();
            let f = app.prefs.format_mut(mode);
            f.grouping_unit = if f.grouping_unit == 3 { 4 } else { 3 };
        }
        _ => return false,
    }
    true
}

/// The records: undo, and the picked ones.
fn record_key(app: &mut App, ui: &AppWindow, id: &str) -> bool {
    match id {
        p if p.starts_with("restore:") => {
            // One id, or several (a picked set), put back last first.
            for id in p[8..].split(',').rev().filter_map(|s| s.parse().ok()) {
                app.calc.restore_deleted(id);
            }
        }
        "unclear" => {
            app.calc.undo_clear();
        }
        "recs-all" => {
            app.picked = ui
                .get_records()
                .iter()
                .map(|r| to_int::<u64>(r.id))
                .collect();
        }
        "recs-none" => {
            app.picked.clear();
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
        }
        "undo" => {
            app.calc.undo_delete();
        }
        _ => return false,
    }
    true
}

/// The keys that open a picker.
fn picker_key(app: &mut App, id: &str) -> bool {
    match id {
        "menu" => {
            app.picker = Some(Pick::Menu);
            app.pick_query.clear();
            app.after.focus_picker = true;
        }
        "pick-cat" | "pick-src" | "pick-tgt" => {
            app.picker = Some(match id {
                "pick-cat" => Pick::Category,
                "pick-src" => Pick::UnitFrom,
                _ => Pick::UnitTo,
            });
            app.pick_query.clear();
            app.after.focus_picker = true;
        }
        "cur-src" | "cur-tgt" => {
            app.picker = Some(if id == "cur-src" {
                Pick::CurFrom
            } else {
                Pick::CurTo
            });
            app.pick_query.clear();
            app.after.focus_picker = true;
        }
        "help" => {
            app.picker = Some(Pick::Help);
            app.pick_query.clear();
            app.after.focus_picker = true;
        }
        _ => return false,
    }
    true
}

/// The mode, and the units and currencies to convert between.
fn convert_key(app: &mut App, id: &str) -> bool {
    match id {
        "mode-next" => {
            app.step_mode(1);
        }
        "mode-prev" => {
            app.step_mode(-1);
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
        }
        "cur-symbol" => {
            app.prefs.currency.show_symbol = !app.prefs.currency.show_symbol;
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
        }
        "unit-show" => {
            app.prefs.unit.show = !app.prefs.unit.show;
        }
        _ => return false,
    }
    true
}

/// Copy or paste a field; the converted one only where there is one.
fn clipboard_key(app: &mut App, id: &str) -> Outcome {
    let sub = id.ends_with("-sub");
    if sub && !has_sub(app.mode()) {
        return UNUSED;
    }
    if id.starts_with("paste") {
        paste_field(app, sub).map(Some)
    } else {
        copy_field(app, sub, id.starts_with("copy-num")).map(Some)
    }
}

/// The picked records' results, one a line.
fn copy_picked(app: &mut App) -> Outcome {
    let text: Vec<String> = app
        .calc
        .records()
        .iter()
        .filter(|r| app.picked.contains(&r.id))
        .map(|r| r.result.clone())
        .collect();
    if app.clipboard.set(&text.join("\n")) {
        app.buzz(1);
        Ok(Some(t("Copied to clipboard.").into()))
    } else {
        Err(t("Failed to copy to clipboard.").into())
    }
}

/// The bases and the word size.
fn radix_key(app: &mut App, id: &str) -> Outcome {
    if app.mode() != Mode::Radix {
        return UNUSED;
    }
    let r = &mut app.prefs.radix;
    let next =
        |x: u32| radix::RADIXES[(radix::RADIXES.iter().position(|v| *v == x).unwrap_or(0) + 1) % 4];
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
    Ok(None)
}

/// The calculator's own keys.
fn calc_key(app: &mut App, ui: &AppWindow, id: &str) -> Outcome {
    if app.mode() == Mode::Formula && formula_key(app, ui, id)? {
        return Ok(None);
    }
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
    if used { Ok(None) } else { UNUSED }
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

fn formula_error(e: &formula::FormulaError) -> String {
    use formula::FormulaError as F;
    match e {
        F::Syntax => t("Check the formula").into(),
        F::Paren => t("Parentheses do not match").into(),
        F::UnknownSymbol(s) => tf("Unknown name: {}", &[s]),
        F::Calc(c) => t(&c.to_string()).into(),
    }
}

/// A key id from the pad, the keyboard, a menu or a toast: its action, what
/// the memory and the tooltips say about it, then the view and the files.
/// False when nothing used the key.
pub fn run_key(a: &mut App, ui: &AppWindow, id: &str) -> bool {
    ui.global::<Tip>().invoke_unhover("".into());
    let before = a.shift;
    let last_before = a.calc.records().first().map(|r| r.id);
    let (used, err, mut notice) = match press(a, ui, id) {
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
            before.on && !a.prefs.look.show_added_label
        })
    {
        let mode = a.mode();
        let place = keys::layout(mode, true).iter().position(|d| d.id == id);
        if let Some(i) = place
            .filter(|&i| keys::layout(mode, false)[i].id != id && !matches!(id, "shift" | "lock"))
        {
            a.act.set(Some(i));
            a.act_seq.set(a.act_seq.get() + 1);
        }
    }
    if err.is_none() && a.mode() != Mode::Formula {
        let has = a.calc.memory().is_some();
        if has && matches!(id, "ms" | "mr" | "madd" | "msub" | "mmul" | "mdiv") {
            show_memory(ui);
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
        maybe_fetch(a, ui);
        // QCalc announces a completed calculation to screen readers.
        let calc = &a.calc;
        let done = calc
            .records()
            .first()
            .filter(|r| Some(r.id) != last_before)
            .is_some_and(|r| calc.needs_reset() && calc.current_number() == r.result);
        if done && err.is_none() {
            announce(ui, &tf("Result: {}", &[&field_text(a, false)]));
        }
        refresh(ui, a, err.as_deref(), notice.as_deref());
        if std::mem::take(&mut a.after.focus_picker) {
            ui.invoke_open_picker();
        }
        if std::mem::take(&mut a.after.edit_formula) {
            ui.invoke_edit_formula();
        }
        if a.save() {
            refresh(ui, a, None, None);
        }
    }
    used
}
