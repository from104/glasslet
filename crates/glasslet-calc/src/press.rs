//! A pressed key id to its action.

use super::AppWindow;
use super::app::{App, Pick, mode_available};
use super::docs::tips;
use super::field::{copy_field, has_sub, paste_field, to_64};
use super::rates::fetch_rates;
use super::records::record_action;
use super::settings::{look_next, sync_press};
use super::toast::toast;
use super::view::show_memory;
use super::window::remember;
use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Mode;
use glasslet_calc_core::{formula, keys, radix, units};
use glasslet_num::to_int;
use slint::ComponentHandle;
use slint::Model;

/// Keys the view handles itself. Returns the notice to show, if any.
/// Errors are messages for the display.
pub fn press(app: &mut App, ui: &AppWindow, id: &str) -> Result<Option<String>, String> {
    let notice = match id {
        "tint" => {
            app.prefs.tint += 1;
            None
        }
        "history" => {
            if app.page == "record" {
                app.close_page();
            } else {
                app.open_page("record");
            }
            None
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
            None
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
        // F5: the settings sync now (a no-op while it is off).
        "sync-now" => {
            sync_press(app, "sync-now");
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
            app.picked = ui
                .get_records()
                .iter()
                .map(|r| to_int::<u64>(r.id))
                .collect();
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
            if app.clipboard.set(&text.join("\n")) {
                app.buzz(1);
                Some(t("Copied to clipboard.").into())
            } else {
                return Err(t("Failed to copy to clipboard.").into());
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
