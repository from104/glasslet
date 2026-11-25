//! Glasslet — a small, fast glass-panel calculator.
//!
//! The engine is `glasslet-core`; the view is `ui/app.slint`. This file only
//! connects them: key ids to engine calls, keyboard text to key ids, and
//! engine state back to the view.

use std::cell::RefCell;
use std::rc::Rc;

use glasslet_core::keys::{self, Shift};
use glasslet_core::{CalcError, Calculator, display_number};
use slint::{ModelRc, SharedString, VecModel};

slint::include_modules!();

/// The view's own keys; everything else goes to the engine.
fn press(calc: &mut Calculator, shift: &mut Shift, ui: &AppWindow, id: &str) -> Result<bool, CalcError> {
    if id == "tint" {
        ui.set_tint_index(ui.get_tint_index() + 1);
        return Ok(true);
    }
    keys::press(calc, shift, id)
}

/// Keyboard text → key id. `p` cycles the tint (QCalc's `t` is ⁿ√x).
fn key_id(text: &str, ctrl: bool, shift: Shift) -> Option<String> {
    if text == "p" && !ctrl {
        return Some("tint".into());
    }
    keys::key_id(text, ctrl, shift)
}

fn refresh(ui: &AppWindow, calc: &Calculator, shift: Shift, error: Option<CalcError>) {
    ui.set_display(calc.display().into());
    ui.set_shifted(shift.on);
    ui.set_shift_locked(shift.locked);
    ui.set_memory(calc.memory().map(|m| display_number(&m)).unwrap_or_default().into());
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
    let shift = Rc::new(RefCell::new(Shift::default()));
    let debug = std::env::var_os("GLASSLET_DEBUG_KEYS").is_some();

    let run = {
        let calc = calc.clone();
        let shift = shift.clone();
        let weak = ui.as_weak();
        move |id: &str| -> bool {
            let Some(ui) = weak.upgrade() else { return false };
            let mut c = calc.borrow_mut();
            let mut s = shift.borrow_mut();
            let (used, err) = match press(&mut c, &mut s, &ui, id) {
                Ok(used) => (used, None),
                Err(e) => (true, Some(e)),
            };
            refresh(&ui, &c, *s, err);
            used
        }
    };

    ui.on_press({
        let run = run.clone();
        move |id| {
            run(&id);
        }
    });
    ui.on_key_text({
        let shift = shift.clone();
        move |text, ctrl, other_modifier| {
            if debug {
                eprintln!("key={:?} ctrl={ctrl} other={other_modifier}", text.as_str());
            }
            if other_modifier {
                return false;
            }
            let s = *shift.borrow();
            key_id(&text, ctrl, s).is_some_and(|id| run(&id))
        }
    });

    refresh(&ui, &calc.borrow(), Shift::default(), None);
    ui.run()
}

#[cfg(test)]
mod tests {
    use super::key_id;
    use glasslet_core::keys::Shift;

    #[test]
    fn keyboard_map() {
        let s = Shift::default();
        assert_eq!(key_id("7", false, s).as_deref(), Some("d7"));
        assert_eq!(key_id("p", false, s).as_deref(), Some("tint"));
        assert_eq!(key_id("t", false, s).as_deref(), Some("root"));
        assert_eq!(key_id("y", false, s), None);
    }
}
