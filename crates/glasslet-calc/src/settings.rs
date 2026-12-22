//! The settings page and its changes.

use glasslet_calc_core::format::Prefs;
use glasslet_calc_core::i18n;
use glasslet_calc_core::i18n::t;
use glasslet_calc_core::keys::{Mode, Shift};
use glasslet_num::{to_index, to_int};
use slint::{ModelRc, SharedString, VecModel};

use super::app::{App, Pick};
use super::platform::look;
use super::toast::{toast, toast_for};
use super::words::TINT_NAMES;
use super::{SettingRow, platform};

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

/// One settings row for the view: enabled, with no value and no choices.
fn row(id: &str, label: &str, kind: i32) -> SettingRow {
    SettingRow {
        id: id.into(),
        label: t(label).into(),
        kind,
        on: false,
        value: SharedString::new(),
        options: ModelRc::new(VecModel::default()),
        index: 0,
        enabled: true,
    }
}

/// A row that is on or off.
fn on_off(id: &str, label: &str, on: bool) -> SettingRow {
    SettingRow {
        on,
        ..row(id, label, 1)
    }
}

/// A row that shows its value and changes it when pressed.
fn valued(id: &str, label: &str, value: &str) -> SettingRow {
    SettingRow {
        value: value.into(),
        ..row(id, label, 2)
    }
}

/// A row of choices: a slider or segments (kind 3), or buttons (kind 4).
fn choices(id: &str, label: &str, kind: i32, options: &[&str], index: i32) -> SettingRow {
    let opts: Vec<SharedString> = options.iter().map(|o| SharedString::from(t(o))).collect();
    SettingRow {
        options: ModelRc::new(VecModel::from(opts)),
        index,
        ..row(id, label, kind)
    }
}

/// The line between two groups.
fn gap() -> SettingRow {
    row("", "", 0)
}

/// The settings page, in `QCalc`'s order (SettingCard.vue).
pub fn setting_rows(app: &App) -> Vec<SettingRow> {
    let p = &app.prefs;
    let f = p.format_for(app.mode());
    let mut v = vec![
        on_off(
            "init",
            "Initialize panel at start (Alt+I)",
            p.behaviour.init_panel,
        ),
        gap(),
        on_off(
            "per-mode",
            "Apply number format per calculator (Alt+N)",
            p.behaviour.per_mode,
        ),
        on_off("grouping", "Show digit grouping (,)", f.use_grouping),
        choices(
            "group-unit",
            "Digit grouping unit (Alt+,)",
            3,
            &["3", "4"],
            i32::from(f.grouping_unit == 4),
        ),
        choices(
            "places",
            "Decimal places ([,])",
            3,
            &["∞", "0", "2", "4", "6", "8", "16"],
            i32::from(f.decimal_level) + 1,
        ),
        gap(),
        on_off(
            "added-label",
            "Show button added label (;)",
            p.look.show_added_label,
        ),
        on_off("animations", "Screen transitions", p.look.animations),
        // Calc's own look, as Alt+D sets it (each app keeps its own).
        valued("look", "Light or dark (Alt+D)", t(look_word())),
    ];
    // QCalc's phone app: a buzz on copy and paste, and the tint here (the
    // desktop has it in the glass bar).
    if platform::MOBILE {
        let tint = TINT_NAMES[to_index(p.tint.rem_euclid(to_int::<i32>(TINT_NAMES.len())))];
        v.push(valued("tint", "Tint", t(tint)));
        v.push(on_off("haptics", "Haptics mode", p.haptics));
    }
    v.extend(mode_rows(app));
    v.push(gap());
    v.extend(language_rows(app));
    v.extend([
        gap(),
        choices(
            "manage",
            "Settings management",
            4,
            &["Reset", "Export", "Import"],
            0,
        ),
        row("keys", "Keyboard shortcuts", 6),
    ]);
    // Google Drive sync: the Suite's shared block (SUITE-SYNC-DESIGN §8).
    let (lang, now) = (i18n::lang(), glasslet_shell::time::now_ms());
    let s = &app.settings_sync;
    for r in s.head(lang, now, false).into_iter().chain(s.tail(lang)) {
        v.push(SettingRow {
            on: r.on,
            value: r.value.as_str().into(),
            ..row(&r.id, &r.label, r.kind_code())
        });
    }
    v.push(gap());
    v.push(SettingRow {
        value: env!("CARGO_PKG_VERSION").into(),
        ..row("", "Version", 5)
    });
    v
}

/// The rows only the current mode has.
fn mode_rows(app: &App) -> Vec<SettingRow> {
    let p = &app.prefs;
    match app.mode() {
        Mode::Unit => vec![on_off("show-unit", "Show unit (Alt+\\)", p.unit.show)],
        Mode::Currency => vec![on_off(
            "show-symbol",
            "Show symbol (Alt+\\)",
            p.currency.show_symbol,
        )],
        Mode::Radix => vec![
            on_off("show-radix", "Show radix (Alt+\\)", p.radix.show),
            SettingRow {
                enabled: p.radix.show,
                ..valued(
                    "radix-type",
                    "Radix display (Ctrl+\\)",
                    t(if p.radix.prefix { "Prefix" } else { "Suffix" }),
                )
            },
        ],
        _ => Vec::new(),
    }
}

/// The system's language or one of the app's own.
fn language_rows(app: &App) -> [SettingRow; 2] {
    let p = &app.prefs;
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
    [
        on_off("system-lang", "Use system language", system),
        SettingRow {
            enabled: !system,
            ..valued("lang", "Language", lang_name)
        },
    ]
}

/// The light-or-dark mode in use, as a word.
fn look_word() -> &'static str {
    LOOK_WORDS[to_int::<usize>(look::current().0.clamp(0, 2))]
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
    let scope = if p.behaviour.per_mode {
        format!(" ({})", app.mode().name())
    } else {
        String::new()
    };
    vec![
        ("lang", "Language", lang_label(&p.language)),
        ("tint", "Tint", p.tint_name().to_string()),
        ("look", "Light or dark", t(look_word()).into()),
        (
            "per-mode",
            "Number format per mode",
            on(p.behaviour.per_mode),
        ),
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
            on(p.look.show_added_label),
        ),
        ("opacity", "Glass opacity", format!("{}%", p.glass_opacity)),
        ("top", "Always on top", on(p.window_flags.always_on_top)),
        ("init", "Start at 0", on(p.behaviour.init_panel)),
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
    if format_setting(app, id, index) || language_setting(app, id) || toggle_setting(app, id) {
        return None;
    }
    match id {
        "tint" => {
            app.picker = Some(Pick::Tint);
            app.after.focus_picker = true;
        }
        "keys" => {
            app.picker = Some(Pick::Keys);
            app.after.focus_picker = true;
        }
        "about" => app.open_page("about"),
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
            app.after.lang_changed = true;
            app.shift = Shift::default();
            app.apply_mode();
            return Some(t("Settings have been successfully reset.").into());
        }
        _ => {}
    }
    None
}

/// The number format of the current mode.
fn format_setting(app: &mut App, id: &str, index: Option<usize>) -> bool {
    let mode = app.mode();
    match id {
        "group-unit" if index.is_some() => {
            app.prefs.format_mut(mode).grouping_unit = if index == Some(1) { 4 } else { 3 };
        }
        "places" if index.is_some() => {
            app.prefs.format_mut(mode).decimal_level = to_int::<i8>(index.unwrap_or(0)) - 1;
        }
        "per-mode" => app.prefs.behaviour.per_mode = !app.prefs.behaviour.per_mode,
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
        _ => return false,
    }
    true
}

/// The language, from the settings page or the picker.
fn language_setting(app: &mut App, id: &str) -> bool {
    match id {
        "system-lang" => {
            app.prefs.language = if app.prefs.language == "system" {
                i18n::system_lang().into()
            } else {
                "system".into()
            };
            app.after.lang_changed = true;
        }
        "lang" if app.prefs.language != "system" => {
            app.prefs.language = if app.prefs.language == "ko" {
                "en".into()
            } else {
                "ko".into()
            };
            app.after.lang_changed = true;
        }
        "lang" => {
            let i = OFFERED
                .iter()
                .position(|l| *l == app.prefs.language)
                .unwrap_or(0);
            app.prefs.language = OFFERED[(i + 1) % OFFERED.len()].into();
            app.after.lang_changed = true;
        }
        _ => return false,
    }
    true
}

/// What a press turns on or off, or steps to its next value.
fn toggle_setting(app: &mut App, id: &str) -> bool {
    match id {
        "show-unit" => app.prefs.unit.show = !app.prefs.unit.show,
        "show-symbol" => app.prefs.currency.show_symbol = !app.prefs.currency.show_symbol,
        "show-radix" => app.prefs.radix.show = !app.prefs.radix.show,
        "radix-type" => app.prefs.radix.prefix = !app.prefs.radix.prefix,
        "font" => app.prefs.record_font_size = (app.prefs.record_font_size + 1) % 3,
        "animations" => app.prefs.look.animations = !app.prefs.look.animations,
        "haptics" => app.prefs.haptics = !app.prefs.haptics,
        "added-label" => app.prefs.look.show_added_label = !app.prefs.look.show_added_label,
        "top" => app.prefs.window_flags.always_on_top = !app.prefs.window_flags.always_on_top,
        "look" => look_next(),
        "opacity" => {
            use glasslet_calc_core::format::GLASS_OPACITY;
            let i = GLASS_OPACITY
                .iter()
                .position(|o| *o == app.prefs.glass_opacity)
                .unwrap_or(0);
            app.prefs.glass_opacity = GLASS_OPACITY[(i + 1) % GLASS_OPACITY.len()];
        }
        "init" => app.prefs.behaviour.init_panel = !app.prefs.behaviour.init_panel,
        _ => return false,
    }
    true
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
