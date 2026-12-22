//! The history records: search marks, menus, picks and actions.

use std::fmt::Write as _;

use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Mode;
use glasslet_calc_core::{RecordKind, radix, units};
use glasslet_shell::time::datetime;

use super::app::App;
use super::field::{CLIP_BAD, to_64};
use super::platform::{TextClipboard, look};
use super::toast::{toast, toast_for};
use super::{AppWindow, MenuEntry, platform};

/// `text` as styled text with every match of `q` marked, ignoring case
/// (`QCalc` `HighlightText`). Markdown characters are escaped.
pub fn marked(text: &str, q: &str) -> slint::StyledText {
    slint::StyledText::from_markdown(&marked_md(text, q))
        .unwrap_or_else(|_| slint::StyledText::from_plain_text(text))
}

fn marked_md(text: &str, q: &str) -> String {
    fn esc(out: &mut String, s: &[char]) {
        for &c in s {
            match c {
                '\n' => out.push_str("\\\n"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '&' => out.push_str("&amp;"),
                c if c.is_ascii_punctuation() => {
                    out.push('\\');
                    out.push(c);
                }
                c => out.push(c),
            }
        }
    }
    let chars: Vec<char> = text.chars().collect();
    let low: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let ql: Vec<char> = q
        .trim()
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let mut out = String::new();
    let mut i = 0;
    let mut from = 0;
    while !ql.is_empty() && i + ql.len() <= low.len() {
        if low[i..i + ql.len()] == ql[..] {
            esc(&mut out, &chars[from..i]);
            let _ = write!(out, "<font color=\"{}\"><u>", look::mark());
            esc(&mut out, &chars[i..i + ql.len()]);
            out.push_str("</u></font>");
            i += ql.len();
            from = i;
        } else {
            i += 1;
        }
    }
    esc(&mut out, &chars[from..]);
    out
}

/// A record's result as `QCalc` shows and copies it (getRightSideInRecord):
/// grouped, in the input base with its mark in radix mode.
pub fn record_result(app: &App, raw: &str, copy: bool) -> String {
    let n = app.num(raw);
    let rp = app.prefs.radix;
    if app.mode() != Mode::Radix || !rp.show {
        return n;
    }
    match (rp.prefix, copy) {
        (true, _) => format!("{}{n}", radix::prefix(rp.source)),
        (false, true) => format!("{n}({})", rp.source),
        (false, false) => format!("{n}{}", radix::suffix(rp.source)),
    }
}

/// A record menu entry `rec-<kind>:<id>` (`QCalc` `RecordCard` actions).
pub fn record_action(app: &mut App, ui: &AppWindow, p: &str) -> Result<Option<String>, String> {
    let (kind, rid) = p[4..].split_once(':').unwrap_or(("", ""));
    let Some(r) = rid
        .parse::<u64>()
        .ok()
        .and_then(|id| app.calc.record(id).cloned())
    else {
        return Ok(None);
    };
    let formula = match &r.kind {
        RecordKind::Formula(f) => f.clone(),
        _ => String::new(),
    };
    // Narrow: back to the calculator to see the number (QCalc navigateToPath).
    let back = |app: &mut App| {
        if !ui.get_wide() {
            app.open_page("");
        }
    };
    let copy = |app: &mut App, text: String| -> Result<Option<String>, String> {
        if app.clipboard.set(&text) {
            app.buzz(1);
            Ok(Some(t("Copied to clipboard.").into()))
        } else {
            Err(t("Failed to copy to clipboard.").into())
        }
    };
    match kind {
        "memo" => copy(app, r.memo.clone()),
        "disp" => copy(app, record_result(app, &r.result, true)),
        "num" => copy(app, r.result.clone()),
        "time" => copy(app, datetime(r.timestamp)),
        "expr" => copy(app, formula),
        "main" => {
            app.calc.set_number(&r.result);
            back(app);
            Ok(None)
        }
        "sub" => {
            let v: glasslet_calc_core::BigDecimal =
                r.result.parse().map_err(|_| t(CLIP_BAD).to_string())?;
            let back_v = if app.mode() == Mode::Unit {
                let (from, to) = app.prefs.unit.pair();
                units::convert(app.prefs.unit.category().id, to, from, &v).ok()
            } else {
                let c = &app.prefs.currency;
                app.rates.convert(&v, &c.target, &c.source).ok()
            };
            if let Some(v) = back_v {
                app.calc.set_number(&to_64(&v));
            }
            back(app);
            Ok(None)
        }
        "formula" => {
            app.formula.expr = formula;
            back(app);
            app.after.edit_formula = true;
            Ok(None)
        }
        "del" => {
            app.calc.delete_record(r.id);
            toast(2, t("Record deleted."), &format!("restore:{}", r.id));
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// A click on a history record: alone it picks just that one (a tap on a
/// phone adds or drops it), Ctrl adds or drops it, Shift takes the run from the last click (`ids`: the records as
/// shown).
pub fn pick(app: &mut App, ids: &[u64], id: u64, ctrl: bool, shift: bool) {
    // A phone has no Ctrl: a tap adds or drops, as phones' own lists do.
    let ctrl = ctrl || platform::MOBILE;
    let at = |x: u64| ids.iter().position(|i| *i == x);
    match (shift, app.pick_anchor.and_then(at), at(id)) {
        (true, Some(a), Some(b)) => {
            if !ctrl {
                app.picked.clear();
            }
            app.picked.extend(&ids[a.min(b)..=a.max(b)]);
            return;
        }
        _ if ctrl => {
            if !app.picked.remove(&id) {
                app.picked.insert(id);
            }
        }
        _ => {
            app.picked.clear();
            app.picked.insert(id);
        }
    }
    app.pick_anchor = Some(id);
}

/// A record's menu (`QCalc` `RecordCard` q-menu).
pub fn record_menu(app: &App, id: u64) -> Vec<MenuEntry> {
    let Some(r) = app.calc.record(id) else {
        return Vec::new();
    };
    // Right-clicked within several picked records: act on all of them.
    if app.picked.len() > 1 && app.picked.contains(&id) {
        let n = app.picked.len().to_string();
        let e = |kind: &str, label: &str, danger: bool| MenuEntry {
            id: kind.into(),
            label: tf(label, &[&n]).into(),
            danger,
            ..Default::default()
        };
        return vec![
            e("recs-copy", "Copy {} results", false),
            MenuEntry {
                separator: true,
                ..Default::default()
            },
            e("recs-del", "Delete {} records", true),
        ];
    }
    let e = |kind: &str, label: &str, caption: String| MenuEntry {
        id: format!("rec-{kind}:{id}").into(),
        label: t(label).into(),
        caption: caption.into(),
        danger: kind == "del",
        ..Default::default()
    };
    let sep = || MenuEntry {
        separator: true,
        ..Default::default()
    };
    let mut v = Vec::new();
    if !r.memo.is_empty() {
        v.push(e("memo", "Copy memo", String::new()));
        v.push(sep());
    }
    v.push(e(
        "disp",
        "Copy displayed result",
        record_result(app, &r.result, true),
    ));
    v.push(e("num", "Copy result number", r.result.clone()));
    v.push(sep());
    v.push(e("time", "Copy time", datetime(r.timestamp)));
    if let RecordKind::Formula(f) = &r.kind {
        v.push(sep());
        v.push(e("expr", "Copy expression", f.clone()));
        if app.mode() == Mode::Formula {
            v.push(e("formula", "Load to formula field", String::new()));
        }
    }
    v.push(sep());
    v.push(e("main", "Load to main panel", String::new()));
    if matches!(app.mode(), Mode::Unit | Mode::Currency) {
        v.push(e("sub", "Load to sub panel", String::new()));
    }
    v.push(sep());
    v.push(e("del", "Delete result", String::new()));
    v
}

/// History list actions from the panel.
pub fn history_action(app: &mut App, kind: &str, id: u64, text: &str) -> Option<String> {
    match kind {
        "use" => {
            let r = app.calc.record(id)?.result.clone();
            app.calc.load_number(&r);
            None
        }
        "copy-line" => {
            // QCalc's "copy expression", with the memo and time when set.
            let r = app.calc.record(id)?;
            let mut line = format!("{} = {}", r.expression(), r.result);
            if !r.memo.is_empty() {
                line = format!("{line}  # {}", r.memo);
            }
            Some(app.copy(&line).into())
        }
        "copy" => {
            let r = app.calc.record(id)?.result.clone();
            Some(app.copy(&r).into())
        }
        "memo" => {
            app.calc.set_memo(id, text);
            None
        }
        "delete" => {
            app.calc.delete_record(id);
            None
        }
        "undo" => {
            app.calc.undo_delete();
            None
        }
        // QCalc asks first; the answer comes back as "clear-yes" / "import-yes".
        "clear" | "import" => {
            app.confirm = Some(kind.to_string());
            None
        }
        "clear-yes" => {
            app.calc.clear_records();
            app.picked.clear();
            toast(
                2,
                t("Calculation records have been successfully cleared."),
                "unclear",
            );
            None
        }
        "import-yes" => match app.import() {
            Ok(m) => Some(m),
            Err(e) => {
                toast_for(1, &e, "", 5000);
                None
            }
        },
        "export" => {
            app.export();
            None
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::marked_md;

    #[test]
    fn marked_text_parses() {
        for (text, q) in [
            ("1 + 2 × (3)", "2"),
            ("-5", ""),
            ("= 15", "15"),
            ("<b>#1 a_b *x*", "a_b"),
            ("메모 Memo", "memo"),
            ("x\ny", "y"),
        ] {
            let md = marked_md(text, q);
            assert!(
                slint::StyledText::from_markdown(&md).is_ok(),
                "{text:?} → {md:?}"
            );
            assert_eq!(md.contains("<u>"), !q.is_empty(), "{md}");
        }
    }
}
