//! Language, light or dark, and the shared parts' words, into a window.

use crate::app::Shared;
use crate::pages::settings::refresh_settings;
use crate::platform;
use crate::{Look, MenuEntry, UiTxt};
use glasslet_memo_core::i18n::{self, t};
use glasslet_num::to_index;
use slint::{ModelRc, SharedString, VecModel};

pub fn set_language(code: &str) {
    let lang = if code.is_empty() {
        i18n::system_lang()
    } else {
        code
    };
    i18n::set_lang(lang);
    glasslet_shell::shown::set_lang(lang);
    let _ = slint::select_bundled_translation(lang);
}

/// The light-or-dark modes, as words (`crate::platform::look`).
pub const LOOK_WORDS: [&str; 3] = [
    if platform::MOBILE {
        "Follow the system"
    } else {
        "Follow the desktop"
    },
    "Light",
    "Dark",
];

/// Alt+D (`QCalc`'s key) and the setting: the next mode, for Memo only.
pub fn look_next(app: &Shared) {
    let m = crate::platform::look::next(crate::platform::look::current().0);
    crate::platform::look::set_mode(m);
    app.borrow_mut().toast(t(LOOK_WORDS[to_index(m)]), 0, "");
    if app.borrow().list.get_page() == "settings" {
        refresh_settings(app);
    }
}

/// Memo's light or dark into one window's `Look` (`crate::platform::look`).
pub fn look_into(g: &Look<'_>) {
    let (mode, light) = crate::platform::look::current();
    g.set_mode(mode);
    g.set_system_light(light);
    g.set_system_reduce_motion(crate::platform::look::reduce_motion());
    g.set_system_contrast(crate::platform::look::high_contrast());
}

/// The shared glass parts' words (glasslet-ui `UiTxt`), per window.
pub fn ui_words(g: &UiTxt<'_>) {
    g.set_close(t("Close").into());
    g.set_menu(t("Menu").into());
    g.set_minimize(t("Minimize").into());
    g.set_undo(t("Undo").into());
    g.set_yes(t("Yes").into());
    g.set_no(t("No").into());
}

/// The memo tints' names, as spoken on the swatches.
pub fn tint_names() -> ModelRc<SharedString> {
    let names: Vec<SharedString> = glasslet_memo_core::TINTS
        .iter()
        .map(|n| {
            let mut c = n.chars();
            let cap = c
                .next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default();
            t(&cap).into()
        })
        .collect();
    ModelRc::new(VecModel::from(names))
}

/// The shortcut shown at the right of a menu line, by its id.
pub fn with_keys(mut items: Vec<MenuEntry>) -> Vec<MenuEntry> {
    for it in &mut items {
        let k = match it.id.as_str() {
            "undo" => "Ctrl+Z",
            "cut" => "Ctrl+X",
            // Ctrl+C copies the selection only, not "Copy all".
            "copy" if it.label.as_str() == t("Copy") => "Ctrl+C",
            "paste" => "Ctrl+V",
            "select-all" => "Ctrl+A",
            "new" | "menu:new" => "Ctrl+N",
            "menu:delete" => "Ctrl+D",
            "menu:list" => "Ctrl+F",
            "menu:hide-locked" => "F12",
            "open" => "Enter",
            "delete" => "Delete",
            "unselect" => "Esc",
            _ => "",
        };
        it.key = k.into();
    }
    items
}
