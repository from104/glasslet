//! The view's words and the names of units and currencies in the current language.

use super::app::App;
use super::{AppWindow, Txt, UiTxt};
use glasslet_calc_core::i18n::t;
use glasslet_calc_core::{currency, i18n, units};
use slint::ComponentHandle;
use slint::{ModelRc, SharedString, VecModel};

/// Apply the language setting: the core's tables, then the view's text.
pub fn apply_lang(app: &App, ui: &AppWindow) {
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
pub const TINT_NAMES: [&str; 6] = ["Autumn", "Forest", "Azalea", "Amethyst", "Ocean", "Grey"];

/// A category's name in the current language.
pub fn cat_name(c: &units::Category) -> &'static str {
    i18n::name(&format!("cat.{}", c.id)).unwrap_or(c.name)
}

/// A unit's description in the current language.
pub fn unit_desc(c: &units::Category, u: &units::Unit) -> &'static str {
    i18n::name(&format!("unit.{}.{}", c.id, u.id)).unwrap_or(u.desc)
}

/// A currency's name in the current language.
pub fn cur_name(id: &str) -> &'static str {
    i18n::name(&format!("cur.{id}"))
        .or_else(|| currency::info(id).map(|c| c.1))
        .unwrap_or("")
}
