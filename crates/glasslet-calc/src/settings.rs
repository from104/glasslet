//! The settings page and its changes.

use super::app::{App, Pick};
use super::platform::look;
use super::toast::{toast, toast_for};
use super::words::TINT_NAMES;
use super::{SettingRow, platform};
use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::i18n;
use glasslet_calc_core::i18n::t;
use glasslet_calc_core::keys::{Mode, Shift};
use glasslet_num::{to_index, to_int};
use slint::{ModelRc, SharedString, VecModel};

/// The light-or-dark modes, as words (`glasslet_shell::look`).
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
pub fn look_next() {
    let m = look::next(look::current().0);
    look::set_mode(m);
    toast(0, t(LOOK_WORDS[to_index(m)]), "");
}

/// Languages offered for now (기현님: Korean and English first).
const OFFERED: [&str; 3] = ["system", "ko", "en"];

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

/// The settings page, in `QCalc`'s order (SettingCard.vue).
pub fn setting_rows(app: &App) -> Vec<SettingRow> {
    let p = &app.prefs;
    let f = p.format_for(app.mode());
    let gap = || row("", "", 0, false, "", &[], 0, true);
    let mut v = vec![
        row(
            "init",
            "Initialize panel at start (Alt+I)",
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
            "Apply number format per calculator (Alt+N)",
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
            "Digit grouping unit (Alt+,)",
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
            "Light or dark (Alt+D)",
            2,
            false,
            t(LOOK_WORDS[to_int::<usize>(look::current().0.clamp(0, 2))]),
            &[],
            0,
            true,
        ),
    ];
    // QCalc's phone app: a buzz on copy and paste, and the tint here (the
    // desktop has it in the glass bar).
    if platform::MOBILE {
        let tint = TINT_NAMES[p.tint.rem_euclid(to_int::<i32>(TINT_NAMES.len())) as usize];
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
            "Show unit (Alt+\\)",
            1,
            p.unit.show,
            "",
            &[],
            0,
            true,
        )),
        Mode::Currency => v.push(row(
            "show-symbol",
            "Show symbol (Alt+\\)",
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
                "Show radix (Alt+\\)",
                1,
                p.radix.show,
                "",
                &[],
                0,
                true,
            ));
            v.push(row(
                "radix-type",
                "Radix display (Ctrl+Alt+\\)",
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
pub fn sync_press(app: &mut App, id: &str) {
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

/// The settings list (`QCalc` `SettingCard`), as picker rows: label, value.
pub fn settings_rows(app: &App) -> Vec<(&'static str, &'static str, String)> {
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
            t(LOOK_WORDS[to_int::<usize>(look::current().0.clamp(0, 2))]).into(),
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
            format!("{}{scope}", t(PLACES[to_int::<usize>(f.decimal_level + 1)])),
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
pub fn setting(app: &mut App, id: &str) -> Option<String> {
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
            app.prefs.format_mut(mode).decimal_level = to_int::<i8>(index.unwrap_or(0)) - 1;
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
