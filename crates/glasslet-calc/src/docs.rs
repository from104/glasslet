//! The help and about pages and the tips.

use glasslet_calc_core::i18n;
use glasslet_calc_core::i18n::t;

use super::app::App;
use super::{AppWindow, DocRow, platform};

/// The help page, written for Glasslet after `QCalc`'s `HelpPage`.
const HELP: [(&str, &str); 2] = [
    ("ko", include_str!("../docs/help-ko.md")),
    ("en", include_str!("../docs/help-en.md")),
];

/// Icons of the help sections, in order (`QCalc`: features, guide, keys).
const HELP_ICONS: [&str; 3] = ["star", "book", "keyboard"];

/// `QCalc`'s short tips (content/tips), one per `%%` block.
const TIPS: [(&str, &str); 4] = [
    ("ko", include_str!("../docs/tips-ko.md")),
    ("en", include_str!("../docs/tips-en.md")),
    ("ko-phone", include_str!("../docs/tips-phone-ko.md")),
    ("en-phone", include_str!("../docs/tips-phone-en.md")),
];

/// The tips in the current language: (title, body markdown).
pub fn tips() -> Vec<(String, String)> {
    glasslet_shell::tips::parse(glasslet_shell::tips::pick_here(&TIPS, i18n::lang()))
}

/// `QCalc` `ShowTips`: the current tip, `n/15`, and whether it shows at start.
pub fn show_tips(ui: &AppWindow, app: &App) {
    ui.set_tips_open(app.tips_open);
    if !app.tips_open {
        return;
    }
    let all = tips();
    let i = app.tip_index % all.len().max(1);
    if let Some((title, body)) = all.get(i) {
        ui.set_tip_title(title.into());
        ui.set_tip_body(
            slint::StyledText::from_markdown(body)
                .unwrap_or_else(|_| slint::StyledText::from_plain_text(body)),
        );
    }
    ui.set_tip_page(format!("{}/{}", i + 1, all.len()).into());
    ui.set_tips_on_start(app.prefs.show_tips);
}

fn doc_row(kind: i32, text: &str, value: &str, icon: &str, id: &str, open: bool) -> DocRow {
    DocRow {
        kind,
        text: text.into(),
        value: value.into(),
        icon: icon.into(),
        id: id.into(),
        open,
    }
}

/// Help or about as rows. Help: the intro, then `##` sections that open
/// and close (`QCalc`'s expansion items). `**` and `` ` `` are dropped.
pub fn doc_rows(app: &App, page: &str) -> (String, Vec<DocRow>) {
    if page == "about" {
        // The suite's About page (glasslet_shell::about), with QCalc and
        // the result font.
        let rows = glasslet_shell::about::page(
            "Glasslet Calc",
            env!("CARGO_PKG_VERSION"),
            "The successor of QCalc: a small, fast glass-panel calculator, rebuilt in Rust and Slint.",
            if platform::MOBILE {
                "Rust · Slint · bigdecimal · Skia"
            } else {
                "Rust · Slint · bigdecimal · FemtoVG"
            },
            &[
                glasslet_shell::about::extra("QCalc", "from104/qcalc", "code", "link:qcalc", false),
                glasslet_shell::about::extra(
                    "Result font",
                    "Glasslet LCD (DSEG, OFL 1.1)",
                    "article",
                    "",
                    true,
                ),
            ],
        );
        return (
            String::new(),
            rows.iter()
                .map(|l| {
                    let text = if l.translate {
                        t(&l.text).to_string()
                    } else {
                        l.text.clone()
                    };
                    doc_row(l.kind, &text, &l.value, &l.icon, &l.id, false)
                })
                .collect(),
        );
    }
    let lang = if i18n::lang() == "ko" { "ko" } else { "en" };
    let text = HELP.iter().find(|d| d.0 == lang).map_or("", |d| d.1);
    let clean = |s: &str| s.replace("**", "").replace('`', "");
    let mut intro = String::new();
    let mut rows = Vec::new();
    let mut section: Option<usize> = None;
    let mut count = 0;
    for l in text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
    {
        if l.starts_with("# ") {
            continue;
        }
        if let Some(b) = l.strip_prefix("## ") {
            let id = format!("sec:{count}");
            let open = app.doc_open.contains(&id);
            rows.push(doc_row(
                2,
                &clean(b),
                "",
                HELP_ICONS.get(count).copied().unwrap_or("article"),
                &id,
                open,
            ));
            section = Some(count);
            count += 1;
            continue;
        }
        let Some(sec) = section else {
            if intro.is_empty() {
                intro = clean(l);
            }
            continue;
        };
        if !app.doc_open.contains(&format!("sec:{sec}")) {
            continue;
        }
        let (kind, body) =
            if let Some(b) = l.strip_prefix("### ").or_else(|| l.strip_prefix("#### ")) {
                (3, b)
            } else if let Some(b) = l.trim_start().strip_prefix("- ") {
                (4, b)
            } else {
                (5, l)
            };
        rows.push(doc_row(kind, &clean(body), "", "", "", false));
    }
    (intro, rows)
}

#[cfg(test)]
mod tests {
    #[test]
    fn tips_parse() {
        for (lang, src) in super::TIPS {
            let tips = glasslet_shell::tips::parse(src);
            // QCalc's 15 on a desktop; the phone's own, which name taps.
            let n = if lang.ends_with("-phone") { 6 } else { 15 };
            assert_eq!(tips.len(), n, "{lang}");
            for (title, body) in &tips {
                assert!(
                    !title.is_empty() && !body.contains("####"),
                    "{lang}: {title}"
                );
                assert!(
                    slint::StyledText::from_markdown(body).is_ok(),
                    "{lang}: {title}"
                );
            }
        }
    }
}
