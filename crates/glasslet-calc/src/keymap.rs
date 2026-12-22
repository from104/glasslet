//! Keyboard text to key ids, and the keys' written names.

use glasslet_calc_core::keys;
use glasslet_calc_core::keys::{Mode, Shift};

/// Keyboard text → key id. `p` cycles the tint (`QCalc`'s `t` is ⁿ√x), `y`
/// shows the history, ← → change the mode (`QCalc`). With Ctrl: `QCalc`'s C/V,
/// F (search), Z (undo), [ ] (history text size), 1–5 (mode), Tab.
/// Ctrl+PgUp/PgDn change the mode. With Alt: `,` switches 3/4-digit
/// grouping, `\` shows the base mark, C/V (and Insert) copy and paste the
/// converted field; Ctrl+`\` puts the base mark before or after. No
/// three-key chords: built for people with disabilities. Radix mode: `\` swaps the bases, `<` `>`
/// change them, `#` the word size.
pub fn key_id(text: &str, ctrl: bool, alt: bool, shift: Shift, mode: Mode) -> Option<String> {
    if ctrl
        && !alt
        && let Some(m) = text.parse::<usize>().ok().filter(|n| (1..=5).contains(n))
    {
        let names = ["calc", "unit", "currency", "radix", "formula"];
        return Some(format!("mode:{}", names[m - 1]));
    }
    let radix = mode == Mode::Radix;
    let unit = mode == Mode::Unit;
    let cur = mode == Mode::Currency;
    let own = match (ctrl, alt, text) {
        (false, false, " ") if mode == Mode::Formula => "edit",
        (_, false, "\u{f702}") => "mode-prev",
        (_, false, "\u{f703}") => "mode-next",
        (true, false, "\t") => "mode-next",
        (true, false, "\u{f72c}") => "mode-prev",
        (true, false, "\u{f72d}") => "mode-next",
        (false, false, "\\") if cur => "cur-swap",
        (false, false, "<") if cur => "cur-src",
        (false, false, ">") if cur => "cur-tgt",
        (false, false, "#") if cur => "rates",
        (false, true, "\\") if cur => "cur-symbol",
        (false, false, "\\") if unit => "unit-swap",
        (false, false, "#") if unit => "pick-cat",
        (false, false, "<") if unit => "pick-src",
        (false, false, ">") if unit => "pick-tgt",
        (false, true, "\\") if unit => "unit-show",
        (false, false, "\\") if radix => "radix-swap",
        (false, false, "<") if radix => "radix-src",
        (false, false, ">") if radix => "radix-tgt",
        (false, false, "#") if radix => "word",
        (false, true, "\\") => "radix-show",
        (true, false, "\\") => "radix-affix",
        (false, false, "p") => "tint",
        (false, false, "y") => "page:record",
        (false, false, "o") => "page:settings",
        // The Suite's settings key (docs/SHORTCUTS.md).
        (true, false, ",") => "page:settings",
        (false, false, ",") => "toggle-grouping",
        (false, false, "[") => "places-",
        (false, false, "]") => "places+",
        (false, false, ";") => "toggle-added-label",
        // QCalc's F1 help, F3 settings and F4 record stay; F5 syncs and F6
        // shows the tips, as in every Suite app (docs/SHORTCUTS.md). Escape
        // closes the page.
        (false, false, "\u{f704}") => "go:help",
        (false, false, "\u{f706}") => "go:settings",
        (false, false, "\u{f707}") => "go:record",
        (false, false, "\u{f708}") => "sync-now",
        (false, false, "\u{f709}") => "tips",
        (false, false, "\u{1b}") => "close-page",
        (false, true, "t") => "pin",
        // QCalc Alt+D: the desktop's look → light → dark (this app only).
        (false, true, "d" | "D") => "look",
        (false, true, "i") => "toggle-init",
        (false, true, "n") => "toggle-per-mode",
        (true, false, "c") => "copy",
        (true, false, "v") => "paste",
        (false, true, "c" | "C") => "copy-sub",
        (false, true, "v" | "V") => "paste-sub",
        (true, false, "\u{f727}") => "copy",
        (false, true, "\u{f727}") => "copy-sub",
        // Shift+Insert (the view adds "S" for the shift).
        (false, false, "\u{f727}S") => "paste",
        (true, false, "f" | "F") => "search",
        (true, false, "z" | "Z") => "undo",
        (true, false, "[") => "font-",
        (true, false, "]") => "font+",
        (false, true, ",") => "group-unit",
        (_, true, _) => return None,
        _ => return keys::key_id(text, ctrl, shift, mode).map(Into::into),
    };
    Some(own.into())
}

/// Keys the app itself handles (beyond the keypad tables).
pub const APP_KEYS: &[(&str, &str)] = &[
    ("← →", "Change mode"),
    ("Ctrl+1…5", "Change mode"),
    ("y", "History"),
    ("o · Ctrl+,", "Settings"),
    ("p", "Change tint"),
    ("Alt+D", "Light or dark"),
    ("Ctrl+C", "Copy result"),
    ("Ctrl+V", "Paste a number"),
    ("Ctrl+F", "Search history"),
    ("Ctrl+Z", "Undo delete"),
    ("Ctrl+[ ]", "History text size"),
    ("Alt+,", "Digits per group"),
    (
        "< > #",
        "Choose source, target, category / word size / update rates",
    ),
    ("\\", "Swap"),
    ("Space", "Type a formula"),
    ("F1 F3 F4", "Help, Settings, History"),
    ("F5", "Sync now"),
    ("F6", "Tips"),
    ("Esc", "Close the page or a list"),
    (
        "' + key",
        "The shift-layer key in the same place (' Del = MC)",
    ),
    ("Ctrl + key", "Memory keys (Ctrl+Del = MC, Ctrl+Enter = MS)"),
];

/// A keyboard text as it is written on a key.
pub fn key_name(k: &str) -> &str {
    match k {
        "\u{7f}" => "Del",
        "\u{1b}" => "Esc",
        "\u{8}" => "Backspace",
        "\n" => "Enter",
        "\r" => "",
        _ => k,
    }
}

/// `QCalc`'s hover tooltip on a key: its shortcut keys, e.g. `Del, Esc`;
/// a shift-layer key adds `C-…` (memory) or `' …` (the shift, then the key).
pub fn key_tip(b: &keys::KeyDef, s: &keys::KeyDef, shifted: bool) -> String {
    let names = |d: &keys::KeyDef| -> Vec<String> {
        d.keys
            .iter()
            .map(|k| key_name(k))
            .filter(|k| !k.is_empty())
            .map(|k| {
                if k == " " {
                    "Space".into()
                } else {
                    k.to_string()
                }
            })
            .collect()
    };
    let mut out = names(if shifted { s } else { b });
    if shifted && s.id != b.id {
        if keys::is_memory(s.id) {
            out.extend(names(b).iter().map(|k| format!("C-{k}")));
        } else if b.kind != 0 && s.kind != 0 {
            out.extend(names(b).iter().map(|k| format!("' {k}")));
        }
    }
    out.dedup();
    out.join(", ")
}

/// A keyboard text as a short key-cap label.
pub fn hint(k: &str) -> &str {
    match k {
        "\u{7f}" => "Del",
        "\u{8}" => "Bksp",
        "\n" => "Enter",
        "u" | "i" | "j" | "k" | "l" | "r" | "t" | "f" | "g" | "h" | "q" | "w" | "e" | "a" | "s"
        | "d" | "z" | "x" | "c" | "v" | "b" | "'" | "%" | "(" | ")" | "@" | "$" | "?" | "Q"
        | "W" | "E" => k,
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::key_id;
    use glasslet_calc_core::keys::{Mode, Shift};

    #[test]
    fn keyboard_map() {
        let s = Shift::default();
        let k = |t, c, a| key_id(t, c, a, s, Mode::Standard);
        assert_eq!(k("7", false, false).as_deref(), Some("d7"));
        assert_eq!(k("p", false, false).as_deref(), Some("tint"));
        assert_eq!(k("y", false, false).as_deref(), Some("page:record"));
        assert_eq!(k("t", false, false).as_deref(), Some("root"));
        assert_eq!(k("c", true, false).as_deref(), Some("copy"));
        assert_eq!(k("c", false, true).as_deref(), Some("copy-sub"));
        assert_eq!(k("\\", true, false).as_deref(), Some("radix-affix"));
        assert_eq!(k("\u{f72c}", true, false).as_deref(), Some("mode-prev"));
        assert_eq!(k("v", true, false).as_deref(), Some("paste"));
        assert_eq!(k("v", false, true).as_deref(), Some("paste-sub"));
        assert_eq!(k("+", true, false).as_deref(), Some("madd"));
        assert_eq!(k(",", false, true).as_deref(), Some("group-unit"));
        assert_eq!(k("4", true, false).as_deref(), Some("mode:radix"));
        assert_eq!(k("\u{f703}", false, false).as_deref(), Some("mode-next"));
        assert_eq!(k("\\", false, false), None);
        assert_eq!(k("7", false, true), None);
        assert_eq!(k("o", false, false).as_deref(), Some("page:settings"));
        assert_eq!(k(",", false, false).as_deref(), Some("toggle-grouping"));
        assert_eq!(k(",", true, false).as_deref(), Some("page:settings"));
        // No key quits (docs/SHORTCUTS.md); F2 is free, F5 syncs, F6 tips.
        assert_eq!(k("q", false, false), None);
        assert_eq!(k("\u{f705}", false, false), None);
        assert_eq!(k("\u{f708}", false, false).as_deref(), Some("sync-now"));
        assert_eq!(k("\u{f709}", false, false).as_deref(), Some("tips"));
        assert_eq!(k("n", false, false), None);
        let r = |t| key_id(t, false, false, s, Mode::Radix);
        assert_eq!(r("\\").as_deref(), Some("radix-swap"));
        assert_eq!(r("j").as_deref(), Some("and"));
    }
}
