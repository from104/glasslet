//! What the keys calculate. Ported from `QCalc` `CalculatorMath.test.ts`,
//! `CalculatorMemory.test.ts` and `CalculatorOperationHandler.test.ts`.

use glasslet_calc_core::history::kind;
use glasslet_calc_core::radix::BitOp;
use glasslet_calc_core::{
    BinaryOp, CalcError, Calculator, Constant, MemoryOp, Notice, Record, RecordKind, UnaryOp,
};

/// Runs keys with a space between: numbers, and operators by their codes in
/// the history file.
fn run(keys: &str) -> Result<Calculator, CalcError> {
    let mut c = Calculator::new();
    for k in keys.split(' ') {
        match (k, kind(k)) {
            ("=", _) => c.equal()?,
            ("%", _) => c.percent()?,
            (_, RecordKind::Binary(op)) => c.binary(op)?,
            (_, RecordKind::Unary(op)) => c.unary(op)?,
            _ => c.paste(k),
        }
    }
    Ok(c)
}

/// The number after the keys, or the error.
fn result(keys: &str) -> String {
    run(keys).map_or_else(|e| format!("{e:?}"), |c| c.current_number())
}

/// The oracle is `QCalc`, but for the odd root of a negative (it gave NaN).
#[test]
fn arithmetic() {
    for (keys, want) in [
        ("3 + 4 =", "7"),
        ("20 ÷ 4 =", "5"),
        ("0.1 + 0.2 =", "0.3"),
        ("5 ÷ 0 =", "DivideByZero"),
        ("0 rec", "DivideByZero"),
        ("10 mod 0 =", "DivideByZero"),
        ("4 root -2 =", "NegativeRootIndex"),
        // Left to right; a second operator or `=` does not calculate again.
        ("2 × 3 + 4 =", "10"),
        ("2 + 3 = =", "5"),
        ("200 × 10 %", "20"),
        ("100 + 10 %", "10"),
        ("5 × %", "0.05"),
        ("-9 sqrt", "NegativeRoot"),
        ("-3.75 frac", "-0.75"),
        ("10 fct", "3628800"),
        ("-3 fct", "NegativeFactorial"),
        ("2.5 fct", "Undefined"),
        ("1000 fct", "Overflow"),
        ("30 sin", "0.5"),
        ("45 tan", "1"),
        ("90 tan", "Undefined"),
        ("-7 mod 3 =", "-1"),
        ("2 pow 10 =", "1024"),
        ("2 pow -2 =", "0.25"),
        ("-8 pow 0.5 =", "Undefined"),
        ("10 pow 2000 =", "Overflow"),
        ("-8 root 3 =", "-2"),
        ("-4 root 2 =", "NegativeRoot"),
    ] {
        assert_eq!(result(keys), want, "{keys}");
    }
}

#[test]
fn precision_is_64_digits_and_bounded() {
    assert_eq!(result("1 ÷ 3 ="), format!("0.{}", "3".repeat(64)));
    assert_eq!(result("2 pow 0.5 =")[..16], 2f64.sqrt().to_string()[..16]);
    let mut c = Calculator::new();
    for (constant, digits) in [
        (Constant::Pi, "3.14159265358979323846264338327950288"),
        (Constant::E, "2.71828182845904523536028747135266249"),
        (Constant::Phi, "1.61803398874989484820458683436563811"),
    ] {
        c.set_constant(constant);
        assert!(c.current_number().starts_with(digits), "{constant:?}");
    }
    // A result that would grow without end is an error.
    let squares = "99".to_string() + &" pow2".repeat(20);
    assert_eq!(result(&squares), "Overflow");
}

#[test]
fn records_show_what_was_calculated() {
    let shown = |keys: &str| -> Vec<String> {
        let c = run(keys).unwrap();
        c.records().iter().map(Record::expression).collect()
    };
    assert_eq!(shown("27 root 3 = fct"), ["(3)!", "27 ^ (1/3)"]);
    assert_eq!(shown("50 ÷ 200 % sin"), ["sin(25°)", "50 ÷ 200%"]);
    // No number typed after `×`: the older record stays.
    assert_eq!(shown("2 pow2 5 × %")[1..], ["(2)²"]);
}

#[test]
fn typing() {
    // A digit after a result starts a new number.
    let mut c = run("4 rec").unwrap();
    c.add_digit(3).unwrap();
    c.add_dot();
    c.add_digit(1).unwrap();
    c.change_sign();
    c.delete_digit_or_dot();
    assert_eq!(c.input_buffer(), "-3.");
    for _ in 0..30 {
        c.add_digit(9).unwrap();
    }
    let digits = c.input_buffer().matches('9').count();
    assert_eq!(digits, glasslet_calc_core::MAX_INPUT_DIGITS - 1);
}

#[test]
fn memory() {
    let mut c = run("5").unwrap();
    assert_eq!(c.memory_op(MemoryOp::Recall), Err(CalcError::NoMemory));
    c.memory_op(MemoryOp::Save).unwrap();
    c.paste("3");
    for (op, want) in [
        (MemoryOp::Add, "8"),
        (MemoryOp::Sub, "5"),
        (MemoryOp::Mul, "15"),
        (MemoryOp::Div, "5"),
    ] {
        c.memory_op(op).unwrap();
        assert_eq!(c.memory().as_deref(), Some(want));
    }
    c.reset(); // C keeps memory
    c.memory_op(MemoryOp::Recall).unwrap();
    assert_eq!(c.current_number(), "5");
}

#[test]
fn deleted_and_cleared_records_come_back() {
    let ids = |c: &Calculator| -> Vec<u64> { c.records().iter().map(|r| r.id).collect() };
    let mut c = run("2 pow2 pow2 pow2").unwrap();
    let old = ids(&c);
    c.delete_record(old[0]);
    c.delete_record(old[2]);
    assert!(c.restore_deleted(old[0]));
    assert_eq!(ids(&c), old[..2]);
    assert!(c.undo_delete());
    assert_eq!(ids(&c), old);
    assert!(!c.restore_deleted(old[0]));
    // A clear is undone behind newer records.
    c.clear_records();
    assert_eq!(ids(&c).len(), 0);
    c.unary(UnaryOp::Sqrt).unwrap();
    assert!(c.undo_clear());
    assert_eq!(ids(&c)[1..], old);
    assert!(!c.undo_clear());
}

#[test]
fn radix_mode() {
    let mut c = run("-5.7").unwrap();
    // Bit operators take whole numbers, and say so.
    c.binary(BinaryOp::Bit(BitOp::And)).unwrap();
    assert_eq!(c.take_notice(), Some(Notice::BitReady));
    c.paste("3");
    c.equal().unwrap();
    assert_eq!(c.current_number(), "1");
    c.set_word_size(8);
    c.unary(UnaryOp::Not).unwrap();
    c.set_radix(16);
    assert_eq!((c.input_buffer(), &*c.current_number()), ("FE", "254"));
}
