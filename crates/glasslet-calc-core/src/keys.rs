//! The keypad: one 4×6 layout per mode and its shift layer, as data
//! (`QCalc` `CalcButtonSet.ts`). The view draws these; keyboard text is
//! looked up in the same tables, so a key's letter and its place never
//! drift apart.

use crate::radix::BitOp;
use crate::{BinaryOp, CalcError, Calculator, Constant, MemoryOp, UnaryOp};
use glasslet_num::to_int;

/// Calculator modes (`QCalc` tabs, Ctrl+1…5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Standard,
    Unit,
    Currency,
    Radix,
    Formula,
}

impl Mode {
    /// `QCalc` `currentTab` names.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Mode::Standard => "calc",
            Mode::Unit => "unit",
            Mode::Currency => "currency",
            Mode::Radix => "radix",
            Mode::Formula => "formula",
        }
    }

    #[must_use]
    pub fn from_name(s: &str) -> Option<Mode> {
        Some(match s {
            "calc" => Mode::Standard,
            "unit" => Mode::Unit,
            "currency" => Mode::Currency,
            "radix" => Mode::Radix,
            "formula" => Mode::Formula,
            _ => return None,
        })
    }
}

/// One key: id sent to [`press`], label, screen-reader name, look
/// (0 digit, 1 function, 2 accent, 3 shift) and keyboard texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyDef {
    pub id: &'static str,
    pub label: &'static str,
    pub spoken: &'static str,
    pub kind: u8,
    pub keys: &'static [&'static str],
}

const fn k(
    id: &'static str,
    label: &'static str,
    spoken: &'static str,
    kind: u8,
    keys: &'static [&'static str],
) -> KeyDef {
    KeyDef {
        id,
        label,
        spoken,
        kind,
        keys,
    }
}

type Layout = [KeyDef; 24];

const STANDARD: Layout = [
    k("sq", "x²", "Square", 1, &["u"]),
    k("sqrt", "√x", "Square root", 1, &["i"]),
    k("clr", "C", "Clear", 1, &["\u{7f}"]),
    k("back", "⌫", "Backspace", 1, &["\u{8}"]),
    k("sign", "±", "Change sign", 1, &["j"]),
    k("pct", "%", "Percent", 1, &["%", "k"]),
    k("rec", "1/x", "Reciprocal", 1, &["l"]),
    k("div", "÷", "Divide", 1, &["/"]),
    k("d7", "7", "7", 0, &["7"]),
    k("d8", "8", "8", 0, &["8"]),
    k("d9", "9", "9", 0, &["9"]),
    k("mul", "×", "Multiply", 1, &["*"]),
    k("d4", "4", "4", 0, &["4"]),
    k("d5", "5", "5", 0, &["5"]),
    k("d6", "6", "6", 0, &["6"]),
    k("sub", "−", "Minus", 1, &["-"]),
    k("d1", "1", "1", 0, &["1"]),
    k("d2", "2", "2", 0, &["2"]),
    k("d3", "3", "3", 0, &["3"]),
    k("add", "+", "Plus", 1, &["+"]),
    k("shift", "⇧", "Shift", 3, &["'"]),
    k("d0", "0", "0", 0, &["0"]),
    k("dot", ".", "Decimal point", 0, &["."]),
    k("eq", "=", "Equals", 2, &["\n", "\r", "="]),
];

const STANDARD_SHIFT: Layout = [
    k("pow", "xⁿ", "Power", 1, &["r"]),
    k("root", "ⁿ√x", "Root", 1, &["t"]),
    k("mc", "MC", "Memory clear", 1, &[]),
    k("mr", "MR", "Memory recall", 1, &[]),
    k("exp10", "10ⁿ", "Ten to the power", 1, &["f"]),
    k("mod", "x%y", "Modulo", 1, &["g"]),
    k("fact", "x!", "Factorial", 1, &["h"]),
    k("mdiv", "M÷", "Memory divide", 1, &[]),
    k("sin", "sin", "Sine, degrees", 1, &["Q"]),
    k("cos", "cos", "Cosine, degrees", 1, &["W"]),
    k("tan", "tan", "Tangent, degrees", 1, &["E"]),
    k("mmul", "M×", "Memory multiply", 1, &[]),
    k("hpi", "π/2", "Half pi", 0, &["a"]),
    k("ln10", "ln10", "Natural log of ten", 0, &["s"]),
    k("ln2", "ln2", "Natural log of two", 0, &["d"]),
    k("msub", "M−", "Memory subtract", 1, &[]),
    k("pi", "π", "Pi", 0, &["z"]),
    k("phi", "φ", "Golden ratio", 0, &["x"]),
    k("e", "e", "Euler's number", 0, &["c"]),
    k("madd", "M+", "Memory add", 1, &[]),
    k("lock", "⇪", "Shift lock", 3, &[]),
    k("int", "int", "Integer part", 1, &["v"]),
    k("frac", "frac", "Fraction part", 1, &["b"]),
    k("ms", "MS", "Memory save", 2, &[]),
];

/// Replace keys at places (index, key).
const fn with(mut base: Layout, changes: &[(usize, KeyDef)]) -> Layout {
    let mut i = 0;
    while i < changes.len() {
        base[changes[i].0] = changes[i].1;
        i += 1;
    }
    base
}

const RADIX: Layout = with(
    STANDARD,
    &[
        (0, k("shl", "x<<y", "Shift left by", 1, &["u"])),
        (1, k("shr", "x>>y", "Shift right by", 1, &["i"])),
        (4, k("and", "AND", "Bitwise and", 1, &["j"])),
        (5, k("or", "OR", "Bitwise or", 1, &["k"])),
        (6, k("xor", "XOR", "Bitwise exclusive or", 1, &["l"])),
    ],
);

const RADIX_SHIFT: Layout = with(
    STANDARD_SHIFT,
    &[
        (0, k("shl1", "x<<1", "Shift left one", 1, &["r"])),
        (1, k("shr1", "x>>1", "Shift right one", 1, &["t"])),
        (4, k("shl4", "x<<4", "Shift left four", 1, &["f"])),
        (5, k("shr4", "x>>4", "Shift right four", 1, &["g"])),
        (6, k("not", "NOT", "Bitwise not", 1, &["h"])),
        (8, k("nand", "NAND", "Bitwise not and", 1, &["Q"])),
        (9, k("nor", "NOR", "Bitwise not or", 1, &["W"])),
        (10, k("xnor", "XNOR", "Bitwise not exclusive or", 1, &["E"])),
        (12, k("dD", "D", "D", 0, &["a"])),
        (13, k("dE", "E", "E", 0, &["s"])),
        (14, k("dF", "F", "F", 0, &["d"])),
        (16, k("dA", "A", "A", 0, &["z"])),
        (17, k("dB", "B", "B", 0, &["x"])),
        (18, k("dC", "C", "C", 0, &["c"])),
    ],
);

const UNIT_SHIFT: Layout = with(
    STANDARD_SHIFT,
    &[
        (4, k("x2", "×2", "Times 2", 1, &["f"])),
        (5, k("x3", "×3", "Times 3", 1, &["g"])),
        (6, k("x5", "×5", "Times 5", 1, &["h"])),
        (8, k("q2", "÷2", "Divided by 2", 1, &["Q"])),
        (9, k("q3", "÷3", "Divided by 3", 1, &["W"])),
        (10, k("q5", "÷5", "Divided by 5", 1, &["E"])),
        (12, k("x10", "×10", "Times 10", 1, &["a"])),
        (13, k("x100", "×100", "Times 100", 1, &["s"])),
        (14, k("x1000", "×1000", "Times 1000", 1, &["d"])),
        (16, k("q10", "÷10", "Divided by 10", 1, &["z"])),
        (17, k("q100", "÷100", "Divided by 100", 1, &["x"])),
        (18, k("q1000", "÷1000", "Divided by 1000", 1, &["c"])),
    ],
);

const CURRENCY_SHIFT: Layout = with(
    UNIT_SHIFT,
    &[
        (4, k("p5", "+5", "Plus 5", 1, &["f"])),
        (5, k("p10", "+10", "Plus 10", 1, &["g"])),
        (6, k("p100", "+100", "Plus 100", 1, &["h"])),
        (8, k("m5", "−5", "Minus 5", 1, &["Q"])),
        (9, k("m10", "−10", "Minus 10", 1, &["W"])),
        (10, k("m100", "−100", "Minus 100", 1, &["E"])),
    ],
);

/// Formula mode: `QCalc`'s extra top row, and keys that build the formula
/// text (`a:` appends, `w:` wraps the last token; see `formula::Input`).
const FORMULA: [KeyDef; 28] = [
    k("a:(", "(", "Open parenthesis", 1, &["("]),
    k("a:)", ")", "Close parenthesis", 1, &[")"]),
    k("a:@", "@", "Current number", 1, &["@"]),
    k("help", "?", "Functions and constants", 2, &["?"]),
    k("w:sq", "x²", "Square", 1, &["u"]),
    k("w:sqrt", "√x", "Square root", 1, &["i"]),
    k("clr", "C", "Clear", 1, &["\u{7f}"]),
    k("back", "⌫", "Backspace", 1, &["\u{8}"]),
    k("w:neg", "±", "Negate", 1, &["j"]),
    k("a:%", "%", "Percent", 1, &["%", "k"]),
    k("w:rec", "1/x", "Reciprocal", 1, &["l"]),
    k("a:/", "÷", "Divide", 1, &["/"]),
    k("a:7", "7", "7", 0, &["7"]),
    k("a:8", "8", "8", 0, &["8"]),
    k("a:9", "9", "9", 0, &["9"]),
    k("a:*", "×", "Multiply", 1, &["*"]),
    k("a:4", "4", "4", 0, &["4"]),
    k("a:5", "5", "5", 0, &["5"]),
    k("a:6", "6", "6", 0, &["6"]),
    k("a:-", "−", "Minus", 1, &["-"]),
    k("a:1", "1", "1", 0, &["1"]),
    k("a:2", "2", "2", 0, &["2"]),
    k("a:3", "3", "3", 0, &["3"]),
    k("a:+", "+", "Plus", 1, &["+"]),
    k("shift", "⇧", "Shift", 3, &["'"]),
    k("a:0", "0", "0", 0, &["0"]),
    k("a:.", ".", "Decimal point", 0, &["."]),
    k("eq", "=", "Calculate", 2, &["\n", "\r", "="]),
];

const FORMULA_SHIFT: [KeyDef; 28] = [
    FORMULA[0],
    FORMULA[1],
    k("a:$", "$", "Memory value", 1, &["$"]),
    FORMULA[3],
    k("a:^", "xⁿ", "Power", 1, &["r", "^"]),
    k("w:nroot", "ⁿ√x", "Root", 1, &["t"]),
    STANDARD_SHIFT[2],
    STANDARD_SHIFT[3],
    k("w:exp10", "10ⁿ", "Ten to the power", 1, &["f"]),
    k("a:%#mod", "x%y", "Modulo", 1, &["g"]),
    k("w:fact", "x!", "Factorial", 1, &["h", "!"]),
    STANDARD_SHIFT[7],
    k("w:sin", "sin", "Sine, degrees", 1, &["Q"]),
    k("w:cos", "cos", "Cosine, degrees", 1, &["W"]),
    k("w:tan", "tan", "Tangent, degrees", 1, &["E"]),
    STANDARD_SHIFT[11],
    k("a:pi/2", "π/2", "Half pi", 0, &["a"]),
    k("a:log10(", "log10", "Log base 10", 1, &["s"]),
    k("a:log2(", "log2", "Log base 2", 1, &["d"]),
    STANDARD_SHIFT[15],
    k("a:pi", "π", "Pi", 0, &["z"]),
    k("a:phi", "φ", "Golden ratio", 0, &["x"]),
    k("a:e", "e", "Euler's number", 0, &["c"]),
    STANDARD_SHIFT[19],
    STANDARD_SHIFT[20],
    k("w:int", "int", "Integer part", 1, &["v"]),
    k("w:frac", "frac", "Fraction part", 1, &["b"]),
    STANDARD_SHIFT[23],
];

/// The keys of a mode, shifted or not: 24 keys (4×6), or 28 in formula mode.
#[must_use]
pub fn layout(mode: Mode, shifted: bool) -> &'static [KeyDef] {
    match (mode, shifted) {
        (Mode::Formula, false) => &FORMULA,
        (Mode::Formula, true) => &FORMULA_SHIFT,
        (Mode::Radix, false) => &RADIX,
        (Mode::Radix, true) => &RADIX_SHIFT,
        (Mode::Unit, true) => &UNIT_SHIFT,
        (Mode::Currency, true) => &CURRENCY_SHIFT,
        (_, false) => &STANDARD,
        (_, true) => &STANDARD_SHIFT,
    }
}

fn digit_value(id: &str) -> Option<u8> {
    let d = id.strip_prefix('d')?;
    let mut c = d.chars();
    let v = c.next()?.to_digit(16)?;
    c.next().is_none().then_some(to_int::<u8>(v))
}

/// Whether a key works in this radix (digits the base lacks are off).
#[must_use]
pub fn enabled(def: &KeyDef, radix: u32) -> bool {
    digit_value(def.id).is_none_or(|v| u32::from(v) < radix)
}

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

fn place(layout: &[KeyDef], id: &str) -> Option<usize> {
    layout.iter().position(|d| d.id == id)
}

fn quick(id: &str) -> Option<(BinaryOp, i64)> {
    use BinaryOp::{Add, Bit, Div, Mul, Sub};
    Some(match id {
        "x2" => (Mul, 2),
        "x3" => (Mul, 3),
        "x5" => (Mul, 5),
        "q2" => (Div, 2),
        "q3" => (Div, 3),
        "q5" => (Div, 5),
        "x10" => (Mul, 10),
        "x100" => (Mul, 100),
        "x1000" => (Mul, 1000),
        "q10" => (Div, 10),
        "q100" => (Div, 100),
        "q1000" => (Div, 1000),
        "p5" => (Add, 5),
        "p10" => (Add, 10),
        "p100" => (Add, 100),
        "m5" => (Sub, 5),
        "m10" => (Sub, 10),
        "m100" => (Sub, 100),
        "shl1" => (Bit(BitOp::Shl), 1),
        "shr1" => (Bit(BitOp::Shr), 1),
        "shl4" => (Bit(BitOp::Shl), 4),
        "shr4" => (Bit(BitOp::Shr), 4),
        _ => return None,
    })
}

/// Run one key id. `Ok(false)` means the id is unknown.
///
/// # Errors
///
/// With the calculator's error for the key (division by zero, overflow, a digit the radix lacks, and so on).
pub fn press(
    calc: &mut Calculator,
    shift: &mut Shift,
    mode: Mode,
    id: &str,
) -> Result<bool, CalcError> {
    if matches!(id, "shift" | "lock") {
        shift.press();
        return Ok(true);
    }
    if place(layout(mode, false), id).is_none() && place(layout(mode, true), id).is_some() {
        shift.used();
    }
    if let Some(d) = digit_value(id) {
        calc.add_digit(d)?;
        return Ok(true);
    }
    if let Some((op, n)) = quick(id) {
        calc.binary_with_number(op, n)?;
        return Ok(true);
    }
    match id {
        "add" => calc.binary(BinaryOp::Add)?,
        "sub" => calc.binary(BinaryOp::Sub)?,
        "mul" => calc.binary(BinaryOp::Mul)?,
        "div" => calc.binary(BinaryOp::Div)?,
        "pow" => calc.binary(BinaryOp::Pow)?,
        "root" => calc.binary(BinaryOp::Root)?,
        "mod" => calc.binary(BinaryOp::Mod)?,
        "shl" => calc.binary(BinaryOp::Bit(BitOp::Shl))?,
        "shr" => calc.binary(BinaryOp::Bit(BitOp::Shr))?,
        "and" => calc.binary(BinaryOp::Bit(BitOp::And))?,
        "or" => calc.binary(BinaryOp::Bit(BitOp::Or))?,
        "xor" => calc.binary(BinaryOp::Bit(BitOp::Xor))?,
        "nand" => calc.binary(BinaryOp::Bit(BitOp::Nand))?,
        "nor" => calc.binary(BinaryOp::Bit(BitOp::Nor))?,
        "xnor" => calc.binary(BinaryOp::Bit(BitOp::Xnor))?,
        "not" => calc.unary(UnaryOp::Not)?,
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
        _ => return Ok(false),
    }
    Ok(true)
}

#[must_use]
pub fn is_memory(id: &str) -> bool {
    matches!(id, "mc" | "mr" | "mdiv" | "mmul" | "msub" | "madd" | "ms")
}

/// Keyboard text → key id, from the layout tables.
/// - A base key's text gives that key; with the shift on, a function key
///   gives the shifted key in the same place (`'` then Delete = MC).
/// - Shift-layer letters work directly (`r` = xⁿ, `q` = sin).
/// - With Ctrl, base keys reach the memory key in their place, as `QCalc`'s
///   Ctrl+Delete = MC, Ctrl+Plus = M+, Ctrl+Enter = MS.
#[must_use]
pub fn key_id(text: &str, ctrl: bool, shift: Shift, mode: Mode) -> Option<&'static str> {
    let base = layout(mode, false);
    let top = layout(mode, true);
    let at = base.iter().position(|d| d.keys.contains(&text));
    if ctrl {
        return at.map(|i| top[i].id).filter(|id| is_memory(id));
    }
    if let Some(i) = at {
        let shifted = top[i];
        if shift.on && base[i].kind != 0 && base[i].id != "shift" && shifted.kind != 0 {
            return Some(shifted.id);
        }
        return Some(base[i].id);
    }
    top.iter().find(|d| d.keys.contains(&text)).map(|d| d.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_cycle() {
        let mut s = Shift::default();
        s.press();
        assert_eq!(
            s,
            Shift {
                on: true,
                locked: false
            }
        );
        s.press();
        assert_eq!(
            s,
            Shift {
                on: true,
                locked: true
            }
        );
        s.press();
        assert_eq!(s, Shift::default());
    }

    #[test]
    fn shift_drops_after_one_key_unless_locked() {
        let mut c = Calculator::new();
        let mut s = Shift::default();
        let m = Mode::Standard;
        press(&mut c, &mut s, m, "d9").unwrap();
        press(&mut c, &mut s, m, "shift").unwrap();
        press(&mut c, &mut s, m, "fact").unwrap();
        assert!(!s.on);
        assert_eq!(c.current_number(), "362880");
        s.press();
        s.press();
        press(&mut c, &mut s, m, "pi").unwrap();
        press(&mut c, &mut s, m, "int").unwrap();
        assert!(s.on && s.locked);
        assert_eq!(c.current_number(), "3");
    }

    #[test]
    fn keyboard() {
        let off = Shift::default();
        let on = Shift {
            on: true,
            locked: false,
        };
        let m = Mode::Standard;
        assert_eq!(key_id("7", false, off, m), Some("d7"));
        assert_eq!(key_id("\n", false, off, m), Some("eq"));
        assert_eq!(key_id("Q", false, off, m), Some("sin"));
        assert_eq!(key_id("q", false, off, m), None); // bare q types nothing
        assert_eq!(key_id("t", false, off, m), Some("root"));
        assert_eq!(key_id("\u{7f}", false, on, m), Some("mc"));
        assert_eq!(key_id("7", false, on, m), Some("d7"));
        assert_eq!(key_id("'", false, on, m), Some("shift"));
        assert_eq!(key_id("+", true, off, m), Some("madd"));
        assert_eq!(key_id("\n", true, off, m), Some("ms"));
        assert_eq!(key_id("7", true, off, m), None);
        assert_eq!(key_id("y", false, off, m), None);
    }

    #[test]
    fn radix_keys() {
        let off = Shift::default();
        let m = Mode::Radix;
        assert_eq!(key_id("j", false, off, m), Some("and"));
        assert_eq!(key_id("a", false, off, m), Some("dD"));
        assert_eq!(key_id("E", false, off, m), Some("xnor"));
        assert_eq!(key_id("f", false, off, m), Some("shl4"));
        let mut c = Calculator::new();
        let mut s = Shift::default();
        c.set_radix(16);
        for id in ["dF", "dF", "and", "dF", "d0", "eq"] {
            press(&mut c, &mut s, m, id).unwrap();
        }
        assert_eq!(c.current_number(), "240");
        assert_eq!(c.input_buffer(), "F0");
        c.set_radix(2);
        assert_eq!(press(&mut c, &mut s, m, "d2"), Err(CalcError::InvalidDigit));
        assert!(!enabled(&RADIX[17], 2) && enabled(&RADIX[16], 2));
    }

    #[test]
    fn quick_keys() {
        let mut c = Calculator::new();
        let mut s = Shift::default();
        press(&mut c, &mut s, Mode::Currency, "d7").unwrap();
        press(&mut c, &mut s, Mode::Currency, "p100").unwrap();
        assert_eq!(c.current_number(), "107");
        assert_eq!(key_id("c", false, s, Mode::Unit), Some("q1000"));
    }

    #[test]
    fn every_layout_has_unique_ids_and_keys() {
        for mode in [
            Mode::Standard,
            Mode::Unit,
            Mode::Currency,
            Mode::Radix,
            Mode::Formula,
        ] {
            assert_eq!(layout(mode, false).len(), layout(mode, true).len());
            let all: Vec<_> = layout(mode, false)
                .iter()
                .chain(layout(mode, true))
                .collect();
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    if a == b {
                        continue; // the same key on both layers
                    }
                    assert_ne!(a.id, b.id, "{mode:?}");
                    for t in a.keys {
                        assert!(
                            !b.keys.contains(t),
                            "{mode:?} key {t:?} on {} and {}",
                            a.id,
                            b.id
                        );
                    }
                }
            }
        }
    }
}
