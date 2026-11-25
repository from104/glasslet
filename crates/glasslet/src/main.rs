//! Glasslet — a small, fast glass-panel calculator.
//!
//! The engine is `glasslet-core`; the view is `ui/app.slint`. This file only
//! connects them: key ids to engine calls, keyboard text to key ids, and
//! engine state back to the view.

use std::cell::RefCell;
use std::rc::Rc;

use glasslet_core::{BinaryOp, CalcError, Calculator, UnaryOp, display_number};
use slint::{ModelRc, SharedString, VecModel};

slint::include_modules!();

/// Run one key (ids from `ui/app.slint`). Returns false for an unknown id.
fn press(calc: &mut Calculator, ui: &AppWindow, id: &str) -> Result<bool, CalcError> {
    match id {
        "add" => calc.binary(BinaryOp::Add)?,
        "sub" => calc.binary(BinaryOp::Sub)?,
        "mul" => calc.binary(BinaryOp::Mul)?,
        "div" => calc.binary(BinaryOp::Div)?,
        "sq" => calc.unary(UnaryOp::Square)?,
        "sqrt" => calc.unary(UnaryOp::Sqrt)?,
        "rec" => calc.unary(UnaryOp::Reciprocal)?,
        "pct" => calc.percent()?,
        "sign" => calc.change_sign(),
        "clr" => calc.reset(),
        "back" => calc.delete_digit_or_dot(),
        "eq" => calc.equal()?,
        "dot" => calc.add_dot(),
        "tint" => ui.set_tint_index(ui.get_tint_index() + 1),
        d if d.len() == 2 && d.starts_with('d') => match d.as_bytes()[1] {
            b @ b'0'..=b'9' => calc.add_digit(b - b'0'),
            _ => return Ok(false),
        },
        _ => return Ok(false),
    }
    Ok(true)
}

/// Keyboard text → key id; same shortcuts as QCalc's standardButtons.
/// Slint sends special keys as private-use / control characters.
fn key_id(text: &str) -> Option<String> {
    let id = match text {
        "\n" | "\r" | "=" => "eq",
        "\u{8}" => "back",
        "\u{7f}" | "\u{1b}" => "clr",
        "+" => "add",
        "-" => "sub",
        "*" => "mul",
        "/" => "div",
        "%" | "k" => "pct",
        "." | "," => "dot",
        "u" => "sq",
        "i" => "sqrt",
        "l" => "rec",
        "j" => "sign",
        "t" => "tint",
        d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => return Some(format!("d{d}")),
        _ => return None,
    };
    Some(id.into())
}

fn refresh(ui: &AppWindow, calc: &Calculator, error: Option<CalcError>) {
    ui.set_display(calc.display().into());
    ui.set_pending(calc.pending_expression().unwrap_or_default().into());
    let lines: Vec<SharedString> = calc
        .records()
        .iter()
        .take(3)
        .rev()
        .map(|r| format!("{} = {}", r.expression(), display_number(&r.result)).into())
        .collect();
    ui.set_history(ModelRc::new(VecModel::from(lines)));
    ui.set_error(error.map(|e| e.to_string()).unwrap_or_default().into());
}

fn main() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    // Wayland app id / X11 class, so the desktop matches the .desktop file.
    // It needs the platform that AppWindow::new() starts, and must come
    // before the window is shown.
    slint::set_xdg_app_id("io.github.from104.glasslet")?;
    let calc = Rc::new(RefCell::new(Calculator::new()));
    let debug = std::env::var_os("GLASSLET_DEBUG_KEYS").is_some();

    let run = {
        let calc = calc.clone();
        let weak = ui.as_weak();
        move |id: &str| -> bool {
            let Some(ui) = weak.upgrade() else { return false };
            let mut c = calc.borrow_mut();
            let (used, err) = match press(&mut c, &ui, id) {
                Ok(used) => (used, None),
                Err(e) => (true, Some(e)),
            };
            refresh(&ui, &c, err);
            used
        }
    };

    ui.on_press({
        let run = run.clone();
        move |id| {
            run(&id);
        }
    });
    ui.on_key_text(move |text, has_modifier| {
        if debug {
            eprintln!("key={:?} modifier={has_modifier}", text.as_str());
        }
        if has_modifier {
            return false;
        }
        key_id(&text).is_some_and(|id| run(&id))
    });

    refresh(&ui, &calc.borrow(), None);
    ui.run()
}

#[cfg(test)]
mod tests {
    use super::key_id;

    #[test]
    fn keyboard_map() {
        assert_eq!(key_id("7").as_deref(), Some("d7"));
        assert_eq!(key_id("\n").as_deref(), Some("eq"));
        assert_eq!(key_id("\u{8}").as_deref(), Some("back"));
        assert_eq!(key_id("*").as_deref(), Some("mul"));
        assert_eq!(key_id("x"), None);
    }
}
