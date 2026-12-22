//! The About page every app shows (기현님, 2026-12-12: one page in all five
//! apps). Rows for glasslet-ui's `DocPage` (`DocRow`): 1 a heading with a
//! value, 5 a paragraph, 7 an icon row (a press opens `id`), 9 a small
//! centred line, 10 "Made with Slint". Texts in English; the app translates
//! the ones `translate` marks.

/// One `DocRow`.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: i32,
    pub text: String,
    pub value: String,
    pub icon: String,
    pub id: String,
    /// The text is an English UI string the app's `t()` translates.
    pub translate: bool,
}

fn line(kind: i32, text: &str, value: &str, icon: &str, id: &str, translate: bool) -> Line {
    Line {
        kind,
        text: text.into(),
        value: value.into(),
        icon: icon.into(),
        id: id.into(),
        translate,
    }
}

/// The page for `app` ("Glasslet Memo"), `version` ("0.4.1"), its one-line
/// description (English, translated by the app), the libraries line, and
/// rows of its own (a font, an oracle project) before the licenses.
#[must_use]
pub fn page(app: &str, version: &str, blurb: &str, made_of: &str, extra: &[Line]) -> Vec<Line> {
    let mut v = vec![
        line(1, app, &format!("v{version}"), "", "", false),
        line(5, blurb, "", "", "", true),
        line(9, made_of, "", "", "", false),
        line(7, "Developer", "Seo Kihyun", "person", "", true),
        line(7, "License", "MIT License", "gavel", "", true),
        line(
            7,
            "GitHub",
            "from104/glasslet",
            "code",
            "link:github",
            false,
        ),
    ];
    v.extend(extra.iter().cloned());
    v.push(line(
        7,
        "Third-party licenses",
        "docs/LICENSES.md",
        "article",
        "link:licenses",
        true,
    ));
    v.push(line(
        9,
        "Copyright © 2026 Seo Kihyun. MIT License.",
        "",
        "",
        "",
        false,
    ));
    // Slint's royalty-free license.
    v.push(line(10, "", "", "", "link:slint", false));
    v
}

/// An extra row for `page`: an icon row that opens `id` (or nothing).
#[must_use]
pub fn extra(text: &str, value: &str, icon: &str, id: &str, translate: bool) -> Line {
    line(7, text, value, icon, id, translate)
}

/// The web page a row's `id` opens, if it is one of the page's links.
#[must_use]
pub fn link(id: &str) -> Option<&'static str> {
    Some(match id {
        "link:github" => "https://github.com/from104/glasslet",
        "link:licenses" => "https://github.com/from104/glasslet/blob/main/docs/LICENSES.md",
        "link:qcalc" => "https://github.com/from104/qcalc",
        "link:slint" => "https://slint.dev",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_has_the_same_rows_in_every_app() {
        let a = page("Glasslet Memo", "0.4.1", "x", "Rust", &[]);
        assert_eq!(a[0].text, "Glasslet Memo");
        assert_eq!(a[0].value, "v0.4.1");
        assert_eq!(a.last().map(|l| l.kind), Some(10));
        let ids: Vec<&str> = a
            .iter()
            .map(|l| l.id.as_str())
            .filter(|i| !i.is_empty())
            .collect();
        assert_eq!(ids, ["link:github", "link:licenses", "link:slint"]);
        assert!(ids.iter().all(|i| link(i).is_some()));
        let b = page(
            "Glasslet Calc",
            "0.4.1",
            "y",
            "Rust",
            &[extra("QCalc", "from104/qcalc", "code", "link:qcalc", false)],
        );
        assert_eq!(b.len(), a.len() + 1);
        assert_eq!(link("nothing"), None);
    }
}
