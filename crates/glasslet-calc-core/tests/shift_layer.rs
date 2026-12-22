//! Ported from `QCalc` `CalculatorMath.test.ts`, `CalculatorMemory.test.ts`
//! and the unary part of `CalculatorOperationHandler.test.ts`.

use glasslet_calc_core::{BinaryOp, CalcError, Calculator, Constant, MemoryOp, UnaryOp};

fn with(n: &str) -> Calculator {
    let mut c = Calculator::new();
    c.paste(n);
    c
}

fn un(n: &str, op: UnaryOp) -> Result<String, CalcError> {
    let mut c = with(n);
    c.unary(op)?;
    Ok(c.current_number())
}

fn bin(a: &str, op: BinaryOp, b: &str) -> Result<String, CalcError> {
    let mut c = with(a);
    c.binary(op)?;
    c.paste(b);
    c.equal()?;
    Ok(c.current_number())
}

fn close(s: &str, want: f64) -> bool {
    (s.parse::<f64>().unwrap() - want).abs() < 1e-10
}

#[test]
fn int_and_frac() {
    assert_eq!(un("3.7", UnaryOp::Int).unwrap(), "3");
    assert_eq!(un("-3.7", UnaryOp::Int).unwrap(), "-4");
    assert_eq!(un("5", UnaryOp::Int).unwrap(), "5");
    assert_eq!(un("3.75", UnaryOp::Frac).unwrap(), "0.75");
    assert_eq!(un("5", UnaryOp::Frac).unwrap(), "0");
    assert_eq!(un("-3.75", UnaryOp::Frac).unwrap(), "-0.75");
}

#[test]
fn factorial() {
    assert_eq!(un("0", UnaryOp::Factorial).unwrap(), "1");
    assert_eq!(un("1", UnaryOp::Factorial).unwrap(), "1");
    assert_eq!(un("5", UnaryOp::Factorial).unwrap(), "120");
    assert_eq!(un("10", UnaryOp::Factorial).unwrap(), "3628800");
    assert_eq!(
        un("-3", UnaryOp::Factorial),
        Err(CalcError::NegativeFactorial)
    );
    assert_eq!(un("2.5", UnaryOp::Factorial), Err(CalcError::Undefined));
    assert_eq!(un("1000", UnaryOp::Factorial), Err(CalcError::Overflow));
}

#[test]
fn exp10() {
    assert_eq!(un("0", UnaryOp::Exp10).unwrap(), "1");
    assert_eq!(un("1", UnaryOp::Exp10).unwrap(), "10");
    assert_eq!(un("3", UnaryOp::Exp10).unwrap(), "1000");
    assert_eq!(un("-2", UnaryOp::Exp10).unwrap(), "0.01");
    assert!(close(&un("0.5", UnaryOp::Exp10).unwrap(), 10f64.sqrt()));
    assert_eq!(un("5000", UnaryOp::Exp10), Err(CalcError::Overflow));
}

#[test]
fn trig_in_degrees() {
    assert_eq!(un("30", UnaryOp::Sin).unwrap(), "0.5");
    assert_eq!(un("90", UnaryOp::Sin).unwrap(), "1");
    assert_eq!(un("180", UnaryOp::Sin).unwrap(), "0");
    assert_eq!(un("-30", UnaryOp::Sin).unwrap(), "-0.5");
    assert_eq!(un("390", UnaryOp::Sin).unwrap(), "0.5");
    assert_eq!(un("90", UnaryOp::Cos).unwrap(), "0");
    assert_eq!(un("60", UnaryOp::Cos).unwrap(), "0.5");
    assert_eq!(un("180", UnaryOp::Cos).unwrap(), "-1");
    assert_eq!(un("45", UnaryOp::Tan).unwrap(), "1");
    assert!(close(
        &un("10", UnaryOp::Sin).unwrap(),
        10f64.to_radians().sin()
    ));
    assert!(close(
        &un("37.5", UnaryOp::Tan).unwrap(),
        37.5f64.to_radians().tan()
    ));
    assert_eq!(un("90", UnaryOp::Tan), Err(CalcError::Undefined));
}

#[test]
fn mod_pow_root() {
    assert_eq!(bin("10", BinaryOp::Mod, "3").unwrap(), "1");
    assert_eq!(bin("10", BinaryOp::Mod, "5").unwrap(), "0");
    assert_eq!(bin("-7", BinaryOp::Mod, "3").unwrap(), "-1");
    assert_eq!(bin("10", BinaryOp::Mod, "0"), Err(CalcError::DivideByZero));
    assert_eq!(bin("2", BinaryOp::Pow, "10").unwrap(), "1024");
    assert_eq!(bin("3", BinaryOp::Pow, "0").unwrap(), "1");
    assert_eq!(bin("5", BinaryOp::Pow, "2").unwrap(), "25");
    assert_eq!(bin("2", BinaryOp::Pow, "-2").unwrap(), "0.25");
    assert!(close(&bin("2", BinaryOp::Pow, "0.5").unwrap(), 2f64.sqrt()));
    assert_eq!(bin("-8", BinaryOp::Pow, "0.5"), Err(CalcError::Undefined));
    assert_eq!(bin("10", BinaryOp::Pow, "2000"), Err(CalcError::Overflow));
    assert_eq!(bin("4", BinaryOp::Root, "2").unwrap(), "2");
    assert_eq!(bin("27", BinaryOp::Root, "3").unwrap(), "3");
    assert_eq!(bin("16", BinaryOp::Root, "4").unwrap(), "2");
    // QCalc gave NaN here: odd roots of negatives are real.
    assert_eq!(bin("-8", BinaryOp::Root, "3").unwrap(), "-2");
    assert_eq!(bin("-4", BinaryOp::Root, "2"), Err(CalcError::NegativeRoot));
    assert_eq!(
        bin("4", BinaryOp::Root, "-2"),
        Err(CalcError::NegativeRootIndex)
    );
}

#[test]
fn constants() {
    let mut c = Calculator::new();
    c.set_constant(Constant::Pi);
    assert!(close(&c.current_number(), std::f64::consts::PI));
    assert_eq!(c.current_number().len(), 65); // "3." + 63 digits: 64 significant
    c.set_constant(Constant::E);
    assert!(close(&c.current_number(), std::f64::consts::E));
    c.set_constant(Constant::HalfPi);
    assert!(close(&c.current_number(), std::f64::consts::FRAC_PI_2));
    c.set_constant(Constant::Ln2);
    assert!(close(&c.current_number(), std::f64::consts::LN_2));
    c.set_constant(Constant::Ln10);
    assert!(close(&c.current_number(), std::f64::consts::LN_10));
    c.set_constant(Constant::Phi);
    assert!(close(&c.current_number(), std::f64::consts::GOLDEN_RATIO));
    // A digit after a constant starts a new number.
    c.add_digit(7).unwrap();
    assert_eq!(c.current_number(), "7");
}

#[test]
fn memory() {
    let mut c = with("5");
    assert_eq!(c.memory(), None);
    assert_eq!(c.memory_op(MemoryOp::Recall), Err(CalcError::NoMemory));
    assert_eq!(c.memory_op(MemoryOp::Clear), Err(CalcError::NoMemory));
    assert_eq!(c.memory_op(MemoryOp::Add), Err(CalcError::NoMemory));
    c.memory_op(MemoryOp::Save).unwrap();
    assert_eq!(c.memory().as_deref(), Some("5"));
    c.paste("3");
    c.memory_op(MemoryOp::Add).unwrap();
    assert_eq!(c.memory().as_deref(), Some("8"));
    c.memory_op(MemoryOp::Sub).unwrap();
    assert_eq!(c.memory().as_deref(), Some("5"));
    c.memory_op(MemoryOp::Mul).unwrap();
    assert_eq!(c.memory().as_deref(), Some("15"));
    c.memory_op(MemoryOp::Div).unwrap();
    assert_eq!(c.memory().as_deref(), Some("5"));
    c.paste("0");
    assert_eq!(c.memory_op(MemoryOp::Div), Err(CalcError::DivideByZero));
    c.paste("9");
    c.memory_op(MemoryOp::Save).unwrap(); // overwrite
    c.paste("1");
    c.memory_op(MemoryOp::Recall).unwrap();
    assert_eq!(c.current_number(), "9");
    c.add_digit(2).unwrap(); // recall acts like a result
    assert_eq!(c.current_number(), "2");
    c.reset(); // C keeps memory
    assert_eq!(c.memory().as_deref(), Some("9"));
    c.memory_op(MemoryOp::Clear).unwrap();
    assert_eq!(c.memory(), None);
}

#[test]
fn quick_operations() {
    let mut c = with("7");
    c.binary_with_number(BinaryOp::Mul, 1000).unwrap();
    assert_eq!(c.current_number(), "7000");
    c.binary_with_number(BinaryOp::Div, 100).unwrap();
    assert_eq!(c.current_number(), "70");
    c.binary_with_number(BinaryOp::Sub, 5).unwrap();
    assert_eq!(c.current_number(), "65");
    assert_eq!(c.records()[0].expression(), "70 − 5");
    assert_eq!(c.records().len(), 3);
}

#[test]
fn record_text() {
    let mut c = with("27");
    c.binary(BinaryOp::Root).unwrap();
    c.paste("3");
    c.equal().unwrap();
    assert_eq!(c.records()[0].expression(), "27 ^ (1/3)");
    c.unary(UnaryOp::Factorial).unwrap();
    assert_eq!(c.records()[0].expression(), "(3)!");
    c.unary(UnaryOp::Sin).unwrap();
    assert_eq!(c.records()[0].expression(), "sin(6°)");
}

#[test]
fn radix_mode() {
    use glasslet_calc_core::Notice;
    use glasslet_calc_core::radix::BitOp;
    let mut c = Calculator::new();
    c.paste("255");
    c.set_radix(16);
    assert_eq!(c.input_buffer(), "FF");
    c.set_radix(2);
    assert_eq!(c.input_buffer(), "11111111");
    c.set_radix(10);
    c.paste("-5.7");
    c.binary(BinaryOp::Bit(BitOp::And)).unwrap();
    assert_eq!(c.take_notice(), Some(Notice::BitReady));
    assert_eq!(c.previous_number(), "5");
    c.paste("3");
    c.equal().unwrap();
    assert_eq!(c.current_number(), "1");
    assert_eq!(c.take_notice(), None);
    c.set_word_size(8);
    c.paste("1");
    c.unary(UnaryOp::Not).unwrap();
    assert_eq!(c.current_number(), "254");
    assert_eq!(c.records()[0].expression(), "NOT 1");
    c.set_radix(16);
    c.paste("1f");
    assert_eq!(c.current_number(), "31");
    c.reset();
    assert_eq!(c.radix(), 16);
    assert_eq!(c.word_size(), 8);
}
