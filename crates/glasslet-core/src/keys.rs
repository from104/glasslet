//! Key ids and the shift layer of the standard keypad (QCalc
//! `CalcButtonSet.ts`, standard mode). The view sends ids; this module
//! turns them into engine calls.

use crate::{BinaryOp, CalcError, Calculator, Constant, MemoryOp, UnaryOp};

/// Shift state: `'` shifts the next key; `'` while shifted locks the
/// shift; `'` while locked turns both off (handleShift / handleShiftLock).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shift {
    pub on: bool,
    pub locked: bool,
}

impl Shift {
    pub fn press(&mut self) {
        if self.locked {
            *self = Shift::default();
        } else if self.on {
            self.locked = true;
        } else {
            self.on = true;
        }
    }

    /// After a shifted key, an unlocked shift drops.
    fn used(&mut self) {
        if !self.locked {
            self.on = false;
        }
    }
}

/// The shifted key at the same place as a base key, for the keys whose
/// keyboard shortcut should reach the shift layer (`'` then `Delete` = MC).
/// Digits and the dot stay digits.
pub fn shifted(id: &str) -> Option<&'static str> {
    Some(match id {
        "sq" => "pow",
        "sqrt" => "root",
        "clr" => "mc",
        "back" => "mr",
        "sign" => "exp10",
        "pct" => "mod",
        "rec" => "fact",
        "div" => "mdiv",
        "mul" => "mmul",
        "sub" => "msub",
        "add" => "madd",
        "eq" => "ms",
        _ => return None,
    })
}

/// Whether an id belongs to the shift layer (so pressing it drops shift).
fn is_shift_layer(id: &str) -> bool {
    matches!(
        id,
        "pow" | "root" | "mc" | "mr" | "exp10" | "mod" | "fact" | "mdiv" | "sin" | "cos" | "tan"
            | "mmul" | "hpi" | "ln10" | "ln2" | "msub" | "pi" | "phi" | "e" | "madd" | "int"
            | "frac" | "ms"
    )
}

/// Run one key id. `Ok(false)` means the id is unknown.
pub fn press(calc: &mut Calculator, shift: &mut Shift, id: &str) -> Result<bool, CalcError> {
    if matches!(id, "shift" | "lock") {
        shift.press();
        return Ok(true);
    }
    if is_shift_layer(id) {
        shift.used();
    }
    match id {
        "add" => calc.binary(BinaryOp::Add)?,
        "sub" => calc.binary(BinaryOp::Sub)?,
        "mul" => calc.binary(BinaryOp::Mul)?,
        "div" => calc.binary(BinaryOp::Div)?,
        "pow" => calc.binary(BinaryOp::Pow)?,
        "root" => calc.binary(BinaryOp::Root)?,
        "mod" => calc.binary(BinaryOp::Mod)?,
        "sq" => calc.unary(UnaryOp::Square)?,
        "sqrt" => calc.unary(UnaryOp::Sqrt)?,
        "rec" => calc.unary(UnaryOp::Reciprocal)?,
        "fact" => calc.unary(UnaryOp::Factorial)?,
        "exp10" => calc.unary(UnaryOp::Exp10)?,
        "int" => calc.unary(UnaryOp::Int)?,
        "frac" => calc.unary(UnaryOp::Frac)?,
        "sin" => calc.unary(UnaryOp::Sin)?,
        "cos" => calc.unary(UnaryOp::Cos)?,
        "tan" => calc.unary(UnaryOp::Tan)?,
        "pct" => calc.percent()?,
        "sign" => calc.change_sign(),
        "clr" => calc.reset(),
        "back" => calc.delete_digit_or_dot(),
        "eq" => calc.equal()?,
        "dot" => calc.add_dot(),
        "pi" => calc.set_constant(Constant::Pi),
        "hpi" => calc.set_constant(Constant::HalfPi),
        "e" => calc.set_constant(Constant::E),
        "phi" => calc.set_constant(Constant::Phi),
        "ln2" => calc.set_constant(Constant::Ln2),
        "ln10" => calc.set_constant(Constant::Ln10),
        "ms" => calc.memory_op(MemoryOp::Save)?,
        "mr" => calc.memory_op(MemoryOp::Recall)?,
        "mc" => calc.memory_op(MemoryOp::Clear)?,
        "madd" => calc.memory_op(MemoryOp::Add)?,
        "msub" => calc.memory_op(MemoryOp::Sub)?,
        "mmul" => calc.memory_op(MemoryOp::Mul)?,
        "mdiv" => calc.memory_op(MemoryOp::Div)?,
        d if d.len() == 2 && d.starts_with('d') => match d.as_bytes()[1] {
            b @ b'0'..=b'9' => calc.add_digit(b - b'0'),
            _ => return Ok(false),
        },
        _ => return Ok(false),
    }
    Ok(true)
}

/// Keyboard text → key id. Same letters as QCalc; the shift layer letters
/// work directly, and `q w e` give sin cos tan without Shift. With `ctrl`,
/// QCalc's memory shortcuts (Ctrl+Delete = MC, …). With the shift on,
/// base function keys reach the key in the same place.
pub fn key_id(text: &str, ctrl: bool, shift: Shift) -> Option<String> {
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
        "'" => "shift",
        "r" => "pow",
        "t" => "root",
        "f" => "exp10",
        "g" => "mod",
        "h" => "fact",
        "q" | "Q" => "sin",
        "w" | "W" => "cos",
        "e" | "E" => "tan",
        "a" => "hpi",
        "s" => "ln10",
        "d" => "ln2",
        "z" => "pi",
        "x" => "phi",
        "c" => "e",
        "v" => "int",
        "b" => "frac",
        d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
            return (!ctrl).then(|| format!("d{d}"));
        }
        _ => return None,
    };
    if ctrl {
        // Ctrl+Plus is M+, Ctrl+Equal / Ctrl+Enter is MS.
        return match id {
            "clr" | "back" | "div" | "mul" | "sub" | "add" | "eq" => shifted(id).map(Into::into),
            _ => None,
        };
    }
    if shift.on
        && let Some(s) = shifted(id)
    {
        return Some(s.into());
    }
    Some(id.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_cycle() {
        let mut s = Shift::default();
        s.press();
        assert_eq!(s, Shift { on: true, locked: false });
        s.press();
        assert_eq!(s, Shift { on: true, locked: true });
        s.press();
        assert_eq!(s, Shift::default());
    }

    #[test]
    fn shift_drops_after_one_key_unless_locked() {
        let mut c = Calculator::new();
        let mut s = Shift::default();
        press(&mut c, &mut s, "d9").unwrap();
        press(&mut c, &mut s, "shift").unwrap();
        press(&mut c, &mut s, "fact").unwrap();
        assert!(!s.on);
        assert_eq!(c.current_number(), "362880");
        s.press();
        s.press();
        press(&mut c, &mut s, "pi").unwrap();
        press(&mut c, &mut s, "int").unwrap();
        assert!(s.on && s.locked);
        assert_eq!(c.current_number(), "3");
    }

    #[test]
    fn keyboard() {
        let off = Shift::default();
        let on = Shift { on: true, locked: false };
        assert_eq!(key_id("7", false, off).as_deref(), Some("d7"));
        assert_eq!(key_id("\n", false, off).as_deref(), Some("eq"));
        assert_eq!(key_id("q", false, off).as_deref(), Some("sin"));
        assert_eq!(key_id("t", false, off).as_deref(), Some("root"));
        assert_eq!(key_id("\u{7f}", false, on).as_deref(), Some("mc"));
        assert_eq!(key_id("7", false, on).as_deref(), Some("d7"));
        assert_eq!(key_id("+", true, off).as_deref(), Some("madd"));
        assert_eq!(key_id("\n", true, off).as_deref(), Some("ms"));
        assert_eq!(key_id("7", true, off), None);
        assert_eq!(key_id("y", false, off), None);
    }
}
