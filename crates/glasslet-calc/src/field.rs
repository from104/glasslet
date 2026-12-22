//! The result field and the converted field: their text, menu, copy and paste.

use glasslet_calc_core::i18n::{t, tf};
use glasslet_calc_core::keys::Mode;
use glasslet_calc_core::{BinaryOp, RecordKind, currency, radix, units};

use super::MenuEntry;
use super::app::App;
use super::platform::TextClipboard;

/// "Clipboard has no number" (`QCalc` clipboardIsEmptyOrContainsDataThatCannotBePasted).
pub const CLIP_BAD: &str = "The clipboard is empty or contains data that cannot be pasted.";

/// The modes with a second (converted) field.
pub fn has_sub(m: Mode) -> bool {
    matches!(m, Mode::Unit | Mode::Currency | Mode::Radix)
}

/// The line above the number (`QCalc` calculationExpression): the last
/// calculation while its result is shown, the left number while the
/// second one is typed, else nothing.
pub fn field_label(app: &App) -> String {
    let calc = &app.calc;
    let cur = calc.current_number();
    if let Some(last) = calc.records().first() {
        let formula = matches!(last.kind, RecordKind::Formula(_));
        if last.result == cur && (formula || calc.needs_reset()) {
            return format!("{} =", last.expression_with(&|s| app.num(s)));
        }
    }
    if calc.operator().is_some() && !calc.needs_reset() {
        let n = app.num(&calc.previous_number());
        let rp = app.prefs.radix;
        return match (app.mode() == Mode::Radix && rp.show, rp.prefix) {
            (false, _) => n,
            (true, true) => format!("{}{n}", radix::prefix(rp.source)),
            (true, false) => format!("{n}{}", radix::suffix(rp.source)),
        };
    }
    String::new()
}

/// The pending operator's icon in the result field (`QCalc` operatorIcons).
pub fn op_icon(app: &App) -> &'static str {
    use glasslet_calc_core::radix::BitOp;
    if app.mode() == Mode::Formula {
        return "";
    }
    match app.calc.operator() {
        None => "",
        Some(BinaryOp::Add) => "op-add",
        Some(BinaryOp::Sub) => "op-sub",
        Some(BinaryOp::Mul) => "op-mul",
        Some(BinaryOp::Div) => "op-div",
        Some(BinaryOp::Mod) => "op-mod",
        Some(BinaryOp::Pow) => "op-pow",
        Some(BinaryOp::Root) => "op-root",
        Some(BinaryOp::Bit(b)) => match b {
            BitOp::Shl => "op-shl",
            BitOp::Shr => "op-shr",
            BitOp::And => "op-and",
            BitOp::Or => "op-or",
            BitOp::Xor => "op-xor",
            BitOp::Nand => "op-nand",
            BitOp::Nor => "op-nor",
            BitOp::Xnor => "op-xnor",
        },
    }
}

/// Copy a field (`QCalc` handleCopy): `number` = the bare number, else the
/// field as shown with its unit, symbol or base mark.
pub fn copy_field(app: &mut App, sub: bool, number: bool) -> Result<String, String> {
    let text = if number {
        field_number(app, sub)
    } else {
        field_text(app, sub)
    };
    if !app.clipboard.set(&text) {
        return Err(t("Could not copy").into());
    }
    app.buzz(1);
    let msg = match (number, sub) {
        (false, false) => "The displayed result has been copied.\\n{}",
        (false, true) => "The sub panel result has been copied.\\n{}",
        (true, false) => "The result number has been copied.\\n{}",
        (true, true) => "The sub panel result number has been copied.\\n{}",
    };
    Ok(tf(msg, &[&text]))
}

/// The base the field is typed and shown in (10 outside radix mode).
fn field_radix(app: &App, sub: bool) -> u32 {
    match (app.mode(), sub) {
        (Mode::Radix, false) => app.prefs.radix.source,
        (Mode::Radix, true) => app.prefs.radix.target,
        _ => 10,
    }
}

/// Paste the clipboard's number (`QCalc` handlePaste). Into the converted
/// field it is converted back, so the field shows the pasted number.
pub fn paste_field(app: &mut App, sub: bool) -> Result<String, String> {
    let text = app.paste_text().unwrap_or_default();
    let radix = field_radix(app, sub);
    let n = glasslet_calc_core::filter_number(&text, radix);
    if n.is_empty() {
        return Err(t(CLIP_BAD).into());
    }
    let mode = app.mode();
    if !sub {
        app.calc.paste(&text);
        app.buzz(1);
        return Ok(t("The number has been pasted from the clipboard.").into());
    }
    if mode == Mode::Radix {
        let src = app.calc.radix();
        app.calc.set_radix(radix);
        app.calc.paste(&text);
        app.calc.set_radix(src);
    } else {
        let v: glasslet_calc_core::BigDecimal = n.parse().map_err(|_| t(CLIP_BAD).to_string())?;
        let back = if mode == Mode::Unit {
            let (a, b) = app.prefs.unit.pair();
            units::convert(app.prefs.unit.category().id, b, a, &v).ok()
        } else {
            let c = &app.prefs.currency;
            app.rates.convert(&v, &c.target, &c.source).ok()
        };
        app.calc
            .paste(&to_64(&back.ok_or_else(|| t(CLIP_BAD).to_string())?));
    }
    app.buzz(1);
    Ok(t("The number has been pasted\\nfrom the clipboard to the sub panel.").into())
}

/// The result field's menu (`QCalc` `ResultField` q-menu), with what each
/// entry copies or pastes as its caption.
pub fn field_menu(app: &mut App, sub: bool) -> Vec<MenuEntry> {
    let w = if sub { "-sub" } else { "" };
    let clip = app.paste_text().unwrap_or_default();
    let paste = glasslet_calc_core::filter_number(&clip, field_radix(app, sub));
    let e = |id: String, label: &str, caption: String| MenuEntry {
        id: id.into(),
        label: t(label).into(),
        caption: caption.into(),
        ..Default::default()
    };
    vec![
        e(
            format!("copy{w}"),
            "Copy displayed result",
            field_text(app, sub),
        ),
        e(
            format!("copy-num{w}"),
            "Copy result number",
            field_number(app, sub),
        ),
        MenuEntry {
            separator: true,
            ..Default::default()
        },
        e(format!("paste{w}"), "Paste", paste),
    ]
}

/// A field's prefix, number and suffix.
type Parts = (String, String, String);

/// (prefix, number, suffix) of the result field (`sub` = the converted
/// field): the number in `QCalc`'s digital font, the unit, symbol or base
/// mark in the normal font beside it.
pub fn field_parts(app: &App, sub: bool) -> Parts {
    let calc = &app.calc;
    let fmt = app.prefs.format_for(app.mode());
    let f = &fmt;
    let mode = app.mode();
    let rp = app.prefs.radix;
    let up = &app.prefs.unit;
    let (from, to) = up.pair();
    let cp = &app.prefs.currency;
    let unit_parts = |n: String, u: &str| -> Parts {
        (
            String::new(),
            n,
            if up.show {
                u.to_string()
            } else {
                String::new()
            },
        )
    };
    let cur_parts = |n: String, id: &str| -> Parts {
        match currency::info(id) {
            Some((_, _, sym)) if cp.show_symbol && sym.chars().count() <= 2 => {
                (sym.to_string(), n, String::new())
            }
            Some((_, _, sym)) if cp.show_symbol => (String::new(), n, sym.to_string()),
            _ => (String::new(), n, String::new()),
        }
    };
    let radix_parts = |n: String, r: u32| -> Parts {
        match (rp.show, rp.prefix) {
            (false, _) => (String::new(), n, String::new()),
            (true, true) => (radix::prefix(r).to_string(), n, String::new()),
            (true, false) => (String::new(), n, radix::suffix(r).to_string()),
        }
    };
    if !sub {
        let display = calc.display_with(f);
        return match mode {
            Mode::Radix => radix_parts(display, rp.source),
            Mode::Unit => unit_parts(display, from),
            Mode::Currency => cur_parts(display, &cp.source),
            _ => (String::new(), display, String::new()),
        };
    }
    match mode {
        Mode::Radix => radix_parts(
            f.group(&radix::decimal_text_to(&calc.current_number(), rp.target)),
            rp.target,
        ),
        Mode::Unit => match sub_value(app) {
            Some(v) => unit_parts(f.number(&v.to_string()), to),
            None => Default::default(),
        },
        Mode::Currency => match sub_value(app) {
            Some(v) => cur_parts(f.number(&v.to_string()), &cp.target),
            None => Default::default(),
        },
        _ => Default::default(),
    }
}

/// The memory as the converted field shows it (`QCalc` memoryValue, sub).
pub fn sub_memory(app: &App) -> String {
    let Some(m) = app.calc.memory() else {
        return String::new();
    };
    let f = app.prefs.format_for(app.mode());
    match app.mode() {
        Mode::Radix => f.group(&radix::decimal_text_to(&m, app.prefs.radix.target)),
        Mode::Unit | Mode::Currency => {
            let Ok(v) = m.parse::<glasslet_calc_core::BigDecimal>() else {
                return String::new();
            };
            let out = if app.mode() == Mode::Unit {
                let (from, to) = app.prefs.unit.pair();
                units::convert(app.prefs.unit.category().id, from, to, &v).ok()
            } else {
                let c = &app.prefs.currency;
                app.rates.convert(&v, &c.source, &c.target).ok()
            };
            out.map_or_else(String::new, |v| f.number(&v.to_string()))
        }
        _ => String::new(),
    }
}

/// The converted value (unit or currency mode).
fn sub_value(app: &App) -> Option<glasslet_calc_core::BigDecimal> {
    let v = app.calc.current_value()?;
    match app.mode() {
        Mode::Unit => {
            let (a, b) = app.prefs.unit.pair();
            units::convert(app.prefs.unit.category().id, a, b, &v).ok()
        }
        Mode::Currency => app
            .rates
            .convert(&v, &app.prefs.currency.source, &app.prefs.currency.target)
            .ok(),
        _ => None,
    }
}

/// The field as one line, as `QCalc` copies it ("1,234 m", "$5", "FF₁₆").
pub fn field_text(app: &App, sub: bool) -> String {
    let (pre, num, suf) = field_parts(app, sub);
    match app.mode() {
        // QCalc formatDisplayResult: `FF(16)`, `$5` / `CHF5`, `3 m`.
        Mode::Radix if !suf.is_empty() => format!("{num}({})", field_radix(app, sub)),
        Mode::Currency => format!("{pre}{suf}{num}"),
        Mode::Unit if !suf.is_empty() => format!("{num} {suf}"),
        _ => format!("{pre}{num}{suf}"),
    }
}

/// The bare number, as `QCalc`'s "copy result number": decimal digits
/// without grouping (in the field's base in radix mode).
fn field_number(app: &App, sub: bool) -> String {
    let calc = &app.calc;
    if app.mode() == Mode::Radix {
        let r = field_radix(app, sub);
        let mark = if app.prefs.radix.show && app.prefs.radix.prefix {
            radix::prefix(r)
        } else {
            ""
        };
        return format!(
            "{mark}{}",
            radix::decimal_text_to(&calc.current_number(), r)
        );
    }
    if sub {
        return sub_value(app).map_or_else(String::new, |v| to_64(&v));
    }
    calc.current_number()
}

/// A value as decimal text, rounded to the engine's 64 digits.
pub fn to_64(v: &glasslet_calc_core::BigDecimal) -> String {
    let r = v.with_precision_round(
        std::num::NonZeroU64::new(64).expect("non-zero"),
        glasslet_calc_core::RoundingMode::HalfUp,
    );
    r.normalized().to_plain_string()
}
