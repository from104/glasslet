//! Glasslet calculator engine. It is a port of `QCalc`'s TypeScript core
//! (`src/core/calculator` in github.com/from104/qcalc).
//!
//! Scope so far: the decimal "basic" calculator — digit entry,
//! `+ - × ÷`, repeated `=`, `%` after `×`/`÷`, `x²`, `√x`, `1/x`, `±`,
//! backspace and clear, plus the calculation history.
//!
//! Numbers are arbitrary-precision decimals rounded to 64 significant digits
//! after every operation, matching mathjs `BigNumber` with `precision: 64`.

use glasslet_num::to_int;
use std::fmt;
use std::num::NonZeroU64;
use std::str::FromStr;

/// Re-exported for the view, which handles converted values.
pub use bigdecimal::{BigDecimal, RoundingMode};
use bigdecimal::{Signed, Zero};

pub mod currency;
pub mod format;
pub mod formula;
pub mod history;
pub mod i18n;
pub mod keys;
pub mod math;
pub mod radix;
pub mod units;
pub use math::Constant;

/// Significant digits kept after each operation (mathjs `precision: 64`).
pub const PRECISION: u64 = 64;
/// History is capped like `CalculatorRecord`'s `MAX_RECORDS`.
pub const MAX_RECORDS: usize = 100;
/// Results whose decimal exponent leaves ±`MAX_EXPONENT` are an overflow.
pub const MAX_EXPONENT: i64 = 1000;
/// Digits a user can type into one number.
pub const MAX_INPUT_DIGITS: usize = 20;
/// Significant digits shown for a result (the display rounds, the value keeps 64).
pub const DISPLAY_DIGITS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    /// `xⁿ`
    Pow,
    /// `ⁿ√x`: the left number is the radicand, the right one the index.
    Root,
    /// `x%y`: remainder with the sign of x.
    Mod,
    /// Bit operations (radix mode) on |x| floored, cut to the word size.
    Bit(radix::BitOp),
}

impl BinaryOp {
    #[must_use]
    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Add => "+",
            BinaryOp::Sub => "−",
            BinaryOp::Mul => "×",
            BinaryOp::Div => "÷",
            BinaryOp::Pow => "^",
            BinaryOp::Root => "ⁿ√",
            BinaryOp::Mod => "mod",
            BinaryOp::Bit(b) => match b {
                radix::BitOp::Shl => "<<",
                radix::BitOp::Shr => ">>",
                radix::BitOp::And => "AND",
                radix::BitOp::Or => "OR",
                radix::BitOp::Xor => "XOR",
                radix::BitOp::Nand => "NAND",
                radix::BitOp::Nor => "NOR",
                radix::BitOp::Xnor => "XNOR",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnaryOp {
    Square,
    Sqrt,
    Reciprocal,
    /// `x!`
    Factorial,
    /// `10ⁿ`
    Exp10,
    /// `int`: floor, as `QCalc` does (−3.7 → −4).
    Int,
    /// `frac`: the part after the point, with the sign of x.
    Frac,
    /// Trigonometry in degrees.
    Sin,
    Cos,
    Tan,
    /// Bit NOT within the word size (radix mode).
    Not,
}

/// Memory keys: MS, MR, MC, M+, M−, M×, M÷.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryOp {
    Save,
    Recall,
    Clear,
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalcError {
    DivideByZero,
    NegativeRoot,
    NegativeRootIndex,
    NegativeFactorial,
    Overflow,
    /// No real result: tan 90°, 2.5!, (−8)^0.5, 0th root.
    Undefined,
    /// MR, MC, M± with nothing saved.
    NoMemory,
    /// A digit the current radix does not have.
    InvalidDigit,
}

impl fmt::Display for CalcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CalcError::DivideByZero => f.write_str("Cannot divide by zero"),
            CalcError::NegativeRoot => f.write_str("Root of a negative number"),
            CalcError::NegativeRootIndex => f.write_str("Root index is negative"),
            CalcError::NegativeFactorial => f.write_str("Factorial of a negative number"),
            CalcError::Overflow => f.write_str("Result is too large"),
            CalcError::Undefined => f.write_str("Result is undefined"),
            CalcError::NoMemory => f.write_str("Memory is empty"),
            CalcError::InvalidDigit => f.write_str("Not a digit in this base"),
        }
    }
}

impl std::error::Error for CalcError {}

/// What a history entry did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Binary(BinaryOp),
    Unary(UnaryOp),
    /// `a × b %` or `a ÷ b %`
    Percent(BinaryOp),
    /// A `QCalc` operator code Glasslet cannot run yet (kept from an import).
    Other(String),
    /// A formula, with `@` and `$` already replaced by their values.
    Formula(String),
}

/// One history entry. Numbers are plain decimal strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub kind: RecordKind,
    pub left: String,
    pub argument: Option<String>,
    pub result: String,
    pub id: u64,
    pub memo: String,
    /// Milliseconds since the Unix epoch.
    pub timestamp: i64,
}

impl Record {
    /// Left side as shown in the history list, e.g. `12 + 3`, `5²`, `√16`.
    #[must_use]
    pub fn expression(&self) -> String {
        self.expression_with(&format_number)
    }

    /// [`Record::expression`] with numbers written by `num` (grouping, radix).
    pub fn expression_with(&self, num: &dyn Fn(&str) -> String) -> String {
        let l = num(&self.left);
        let a = self.argument.as_deref().map(num).unwrap_or_default();
        match &self.kind {
            RecordKind::Binary(BinaryOp::Root) => format!("{l} ^ (1/{a})"),
            RecordKind::Binary(op) => format!("{l} {} {a}", op.symbol()),
            RecordKind::Percent(op) => format!("{l} {} {a}%", op.symbol()),
            RecordKind::Unary(UnaryOp::Square) => format!("({l})²"),
            RecordKind::Unary(UnaryOp::Sqrt) => format!("√({l})"),
            RecordKind::Unary(UnaryOp::Reciprocal) => format!("1/({l})"),
            RecordKind::Unary(UnaryOp::Factorial) => format!("({l})!"),
            RecordKind::Unary(UnaryOp::Exp10) => format!("10 ^ {l}"),
            RecordKind::Unary(UnaryOp::Int) => format!("int({l})"),
            RecordKind::Unary(UnaryOp::Frac) => format!("frac({l})"),
            RecordKind::Unary(UnaryOp::Sin) => format!("sin({l}°)"),
            RecordKind::Unary(UnaryOp::Cos) => format!("cos({l}°)"),
            RecordKind::Unary(UnaryOp::Tan) => format!("tan({l}°)"),
            RecordKind::Unary(UnaryOp::Not) => format!("NOT {l}"),
            RecordKind::Formula(f) => f.clone(),
            RecordKind::Other(code) => format!("{l} {code} {a}").trim_end().to_string(),
        }
    }
}

/// Round a decimal to Glasslet's 64 significant digits.
#[must_use]
pub fn round_precision(n: &BigDecimal) -> BigDecimal {
    round(n)
}

/// Canonical plain string of a 64-digit rounded decimal.
#[must_use]
pub fn plain_number(n: &BigDecimal) -> String {
    plain(&round(n))
}

pub(crate) fn round(n: &BigDecimal) -> BigDecimal {
    let prec = NonZeroU64::new(PRECISION).expect("non-zero precision");
    n.with_precision_round(prec, RoundingMode::HalfUp)
        .normalized()
}

/// Decimal exponent of the leading digit: 1234 → 3, 0.05 → -2. Zero → 0.
fn magnitude(n: &BigDecimal) -> i64 {
    if n.is_zero() {
        return 0;
    }
    let (int, scale) = n.as_bigint_and_exponent();
    let digits = to_int::<i64>(int.magnitude().to_string().len());
    digits - 1 - scale
}

/// Reject results too large to show or to keep computing with; a tiny
/// result flushes to zero.
fn checked(n: &BigDecimal) -> Result<BigDecimal, CalcError> {
    let n = round(n);
    let m = magnitude(&n);
    if m > MAX_EXPONENT {
        Err(CalcError::Overflow)
    } else if m < -MAX_EXPONENT {
        Ok(BigDecimal::zero())
    } else {
        Ok(n)
    }
}

/// Canonical plain string of a number (`toFixed()` equivalent).
fn plain(n: &BigDecimal) -> String {
    if n.is_zero() {
        return "0".into();
    }
    n.normalized().to_plain_string()
}

fn parse(s: &str) -> BigDecimal {
    let t = s.trim_end_matches('.');
    let t = if t.is_empty() || t == "-" { "0" } else { t };
    BigDecimal::from_str(t).unwrap_or_else(|_| BigDecimal::zero())
}

fn binary(
    op: BinaryOp,
    a: &BigDecimal,
    b: &BigDecimal,
    word: u32,
) -> Result<BigDecimal, CalcError> {
    checked(&match op {
        BinaryOp::Add => a + b,
        BinaryOp::Sub => a - b,
        BinaryOp::Mul => a * b,
        BinaryOp::Div => {
            if b.is_zero() {
                return Err(CalcError::DivideByZero);
            }
            a / b
        }
        BinaryOp::Pow => math::pow(a, b)?,
        BinaryOp::Root => math::root(a, b)?,
        BinaryOp::Mod => math::rem(a, b)?,
        BinaryOp::Bit(bit) => radix::bit_binary(bit, a, b, word)?,
    })
}

fn unary(op: UnaryOp, n: &BigDecimal, word: u32) -> Result<BigDecimal, CalcError> {
    checked(&match op {
        UnaryOp::Square => n.square(),
        UnaryOp::Sqrt => {
            if n.is_negative() {
                return Err(CalcError::NegativeRoot);
            }
            n.sqrt().unwrap_or_else(BigDecimal::zero)
        }
        UnaryOp::Reciprocal => {
            if n.is_zero() {
                return Err(CalcError::DivideByZero);
            }
            BigDecimal::from(1) / n
        }
        UnaryOp::Factorial => math::factorial(n)?,
        UnaryOp::Exp10 => math::pow(&BigDecimal::from(10), n)?,
        UnaryOp::Int => math::floor(n),
        UnaryOp::Frac => n - math::trunc(n),
        UnaryOp::Sin => math::sin_deg(n),
        UnaryOp::Cos => math::cos_deg(n),
        UnaryOp::Tan => math::tan_deg(n)?,
        UnaryOp::Not => radix::bit_not(n, word),
    })
}

/// The calculator state machine (`CalculatorState` + `InputHandler` +
/// `OperationHandler` in the TypeScript core).
#[derive(Clone, Debug)]
pub struct Calculator {
    previous: BigDecimal,
    repeated: BigDecimal,
    operator: Option<BinaryOp>,
    buffer_reset: bool,
    current: BigDecimal,
    buffer: String,
    /// Last binary calculation, used by `%`.
    snapshot: Option<(BigDecimal, BigDecimal)>,
    /// Newest first.
    records: Vec<Record>,
    memory: Option<BigDecimal>,
    next_id: u64,
    /// Base of typing and display (2, 8, 10, 16); the value stays decimal.
    radix: u32,
    /// Bits kept by bit operations; 0 = unlimited.
    word_size: u32,
    /// Set when a bit operation replaced the number by |x| floored.
    notice: Option<Notice>,
    /// Deleted records, newest last, for undo (each delete's toast can put
    /// its own record back).
    deleted: Vec<Record>,
    /// The records a clear removed, for its Undo.
    cleared: Vec<Record>,
}

impl Default for Calculator {
    fn default() -> Self {
        Self::new()
    }
}

impl Calculator {
    #[must_use]
    pub fn new() -> Self {
        Self {
            previous: BigDecimal::zero(),
            repeated: BigDecimal::zero(),
            operator: None,
            buffer_reset: false,
            current: BigDecimal::zero(),
            buffer: "0".into(),
            snapshot: None,
            records: Vec::new(),
            memory: None,
            next_id: 1,
            radix: 10,
            word_size: 32,
            notice: None,
            deleted: Vec::new(),
            cleared: Vec::new(),
        }
    }

    // ---- read side -------------------------------------------------------

    /// The text being typed, raw (no grouping), e.g. `"-12.5"` or `"3."`.
    #[must_use]
    pub fn input_buffer(&self) -> &str {
        &self.buffer
    }
    /// The current value, unless the typed text is not a number yet.
    #[must_use]
    pub fn current_value(&self) -> Option<BigDecimal> {
        Some(self.current.clone())
    }
    #[must_use]
    pub fn current_number(&self) -> String {
        plain(&self.current)
    }
    #[must_use]
    pub fn previous_number(&self) -> String {
        plain(&self.previous)
    }
    #[must_use]
    pub fn operator(&self) -> Option<BinaryOp> {
        self.operator
    }
    /// The display is a result: the next digit starts a new number
    /// (`QCalc` needsBufferReset).
    #[must_use]
    pub fn needs_reset(&self) -> bool {
        self.buffer_reset
    }
    /// The saved memory value, if any.
    pub fn memory(&self) -> Option<String> {
        self.memory.as_ref().map(plain)
    }
    #[must_use]
    pub fn records(&self) -> &[Record] {
        &self.records
    }
    /// The pending expression shown above the display, e.g. `12 +`.
    #[must_use]
    pub fn pending_expression(&self) -> Option<String> {
        self.pending_expression_with(&format_number)
    }

    /// The left number, as decimal text, for the view to format.
    pub fn pending_expression_with(&self, num: &dyn Fn(&str) -> String) -> Option<String> {
        self.operator
            .map(|op| format!("{} {}", num(&plain(&self.previous)), op.symbol()))
    }

    // ---- input -----------------------------------------------------------

    /// Type a digit 0–15; digits the radix lacks are an error.
    ///
    /// # Errors
    ///
    /// `InvalidDigit` when the current radix lacks the digit.
    pub fn add_digit(&mut self, digit: u8) -> Result<(), CalcError> {
        let d = char::from_digit(u32::from(digit), self.radix)
            .ok_or(CalcError::InvalidDigit)?
            .to_ascii_uppercase();
        let typed = self
            .buffer
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .count();
        if !self.buffer_reset && self.buffer != "0" && typed >= max_input_digits(self.radix) {
            return Ok(());
        }
        if self.buffer == "0" || self.buffer_reset {
            self.buffer = d.to_string();
            self.buffer_reset = false;
        } else {
            self.buffer.push(d);
        }
        self.sync_from_buffer();
        Ok(())
    }

    pub fn add_dot(&mut self) {
        if self.buffer_reset {
            self.buffer = "0.".into();
            self.buffer_reset = false;
        } else if !self.buffer.contains('.') {
            self.buffer.push('.');
        }
    }

    pub fn delete_digit_or_dot(&mut self) {
        let chars = self.buffer.trim_start_matches('-').chars().count();
        if chars <= 1 || self.buffer == "-0" {
            self.buffer = "0".into();
        } else {
            self.buffer.pop();
        }
        self.sync_from_buffer();
    }

    pub fn change_sign(&mut self) {
        if self.buffer != "0" {
            self.buffer = match self.buffer.strip_prefix('-') {
                Some(rest) => rest.to_string(),
                None => format!("-{}", self.buffer),
            };
        }
        self.sync_from_buffer();
    }

    /// Paste: keep the radix's digits, one dot and a leading minus
    /// (filterNumberCharacters).
    pub fn paste(&mut self, text: &str) {
        let out = filter_number(text, self.radix);
        self.buffer = if out.is_empty() { "0".into() } else { out };
        self.buffer_reset = false;
        self.sync_from_buffer();
    }

    /// C: clears the calculation but keeps history and memory.
    pub fn reset(&mut self) {
        let records = std::mem::take(&mut self.records);
        let memory = self.memory.take();
        let (next_id, deleted) = (self.next_id, std::mem::take(&mut self.deleted));
        let (radix, word_size) = (self.radix, self.word_size);
        *self = Self::new();
        self.radix = radix;
        self.word_size = word_size;
        self.records = records;
        self.memory = memory;
        self.next_id = next_id;
        self.deleted = deleted;
    }

    /// Clear the history; [`Calculator::undo_clear`] brings it back.
    pub fn clear_records(&mut self) {
        self.cleared = std::mem::take(&mut self.records);
        self.deleted.clear();
    }

    /// Put back what the last clear removed, behind any record made since.
    /// Returns whether there was something.
    pub fn undo_clear(&mut self) -> bool {
        if self.cleared.is_empty() {
            return false;
        }
        let mut old = std::mem::take(&mut self.cleared);
        self.records.append(&mut old);
        true
    }

    /// Restore saved memory (persistence, settings import).
    pub fn set_memory(&mut self, value: Option<&str>) {
        self.memory = value.map(parse);
    }

    /// Replace the history, newest first (load, CSV import). Keeps at most
    /// [`MAX_RECORDS`] and gives every record a fresh, unique id.
    pub fn load_records(&mut self, records: Vec<Record>) {
        self.records = records;
        self.records.truncate(MAX_RECORDS);
        for r in self.records.iter_mut().rev() {
            r.id = self.next_id;
            self.next_id += 1;
        }
        self.deleted.clear();
    }

    /// Replace the history while preserving positive unique record IDs from
    /// disk, so reloading `history.csv` never shifts IDs seen by `glasslet-cli`.
    pub fn load_records_preserving_ids(&mut self, mut records: Vec<Record>) {
        records.truncate(MAX_RECORDS);
        let mut seen = std::collections::HashSet::new();
        let valid = records.iter().all(|r| r.id > 0 && seen.insert(r.id));
        if valid {
            let max_id = records.iter().map(|r| r.id).max().unwrap_or(0);
            self.records = records;
            self.next_id = self.next_id.max(max_id + 1);
            self.deleted.clear();
        } else {
            self.load_records(records);
        }
    }

    #[must_use]
    pub fn record(&self, id: u64) -> Option<&Record> {
        self.records.iter().find(|r| r.id == id)
    }

    pub fn set_memo(&mut self, id: u64, memo: &str) -> bool {
        match self.records.iter_mut().find(|r| r.id == id) {
            Some(r) => {
                r.memo = memo.trim().to_string();
                true
            }
            None => false,
        }
    }

    pub fn delete_record(&mut self, id: u64) -> bool {
        match self.records.iter().position(|r| r.id == id) {
            Some(i) => {
                self.deleted.push(self.records.remove(i));
                if self.deleted.len() > 20 {
                    self.deleted.remove(0);
                }
                true
            }
            None => false,
        }
    }

    #[must_use]
    pub fn can_undo_delete(&self) -> bool {
        !self.deleted.is_empty()
    }

    /// Put back the last deleted record. Returns whether there was one.
    pub fn undo_delete(&mut self) -> bool {
        match self.deleted.pop() {
            Some(r) => {
                self.put_back(r);
                true
            }
            None => false,
        }
    }

    /// Put back the deleted record `id` where it was (`QCalc` restoreRecord).
    pub fn restore_deleted(&mut self, id: u64) -> bool {
        let Some(k) = self.deleted.iter().position(|r| r.id == id) else {
            return false;
        };
        let r = self.deleted.remove(k);
        self.put_back(r);
        true
    }

    /// Ids grow with time and the list is newest first, so a record goes
    /// back before the first older one (right even when undone out of order).
    fn put_back(&mut self, r: Record) {
        let at = self
            .records
            .iter()
            .position(|x| x.id < r.id)
            .unwrap_or(self.records.len());
        self.records.insert(at, r);
        self.records.truncate(MAX_RECORDS);
    }

    /// Put a number in the display to keep typing on (`QCalc` offBufferReset:
    /// a history result loaded into the calculator).
    pub fn set_number(&mut self, raw: &str) {
        self.current = parse(raw);
        self.buffer_reset = false;
        self.sync_to_buffer();
    }

    /// Load a number into the display as a result (history → calculator).
    pub fn load_number(&mut self, raw: &str) {
        self.current = parse(raw);
        self.buffer_reset = true;
        self.sync_to_buffer();
    }

    // ---- operations ------------------------------------------------------

    /// Applies a binary operator to the entered number, or chains it.
    ///
    /// # Errors
    ///
    /// With the error of the pending operation, such as `DivideByZero` or `Overflow`.
    pub fn binary(&mut self, op: BinaryOp) -> Result<(), CalcError> {
        if matches!(op, BinaryOp::Bit(_)) {
            self.bit_ready(Notice::BitReady);
        }
        if self.operator.is_none() {
            self.previous = self.current.clone();
        } else {
            self.pre_calculate()?;
            self.current = self.previous.clone();
        }
        self.operator = Some(op);
        self.buffer_reset = true;
        self.sync_to_buffer();
        Ok(())
    }

    /// Completes the pending operation.
    ///
    /// # Errors
    ///
    /// With the error of the pending operation, such as `DivideByZero` or `Overflow`.
    pub fn equal(&mut self) -> Result<(), CalcError> {
        if matches!(self.operator, Some(BinaryOp::Bit(_))) && !self.buffer_reset {
            self.bit_ready(Notice::BitDone);
        }
        if self.operator.is_none() {
            self.previous = self.current.clone();
        } else {
            self.pre_calculate()?;
            self.current = self.previous.clone();
            self.operator = None;
            self.buffer_reset = true;
            self.repeated = BigDecimal::zero();
        }
        self.sync_to_buffer();
        Ok(())
    }

    /// Applies a unary operator to the current number.
    ///
    /// # Errors
    ///
    /// With the error of the operator, such as `NegativeRoot`, `NegativeFactorial` or `Undefined`.
    pub fn unary(&mut self, op: UnaryOp) -> Result<(), CalcError> {
        if op == UnaryOp::Not {
            self.bit_ready(Notice::BitDone);
        }
        let result = unary(op, &self.current, self.word_size)?;
        self.push_record(Record {
            kind: RecordKind::Unary(op),
            left: plain(&self.current),
            argument: None,
            result: plain(&result),
            ..Record::default()
        });
        self.current = result;
        self.repeated = BigDecimal::zero();
        self.buffer_reset = true;
        self.sync_to_buffer();
        Ok(())
    }

    /// `op` then `n` then `=` in one key, e.g. `×10` on the unit and
    /// currency shift layers (executeWithNumber).
    ///
    /// # Errors
    ///
    /// With the error of `binary` or of the pending operation.
    pub fn binary_with_number(&mut self, op: BinaryOp, n: i64) -> Result<(), CalcError> {
        self.binary(op)?;
        self.current = BigDecimal::from(n);
        self.repeated = self.current.clone();
        self.equal()
    }

    /// A formula's value becomes the result, recorded with its text.
    pub fn formula_result(&mut self, formula: &str, value: &BigDecimal) {
        let value = round(value);
        self.push_record(Record {
            kind: RecordKind::Formula(formula.to_string()),
            result: plain(&value),
            ..Record::default()
        });
        self.current = value;
        self.operator = None;
        self.buffer_reset = true;
        self.sync_to_buffer();
    }

    /// Put a constant in the display. It acts like a result, so the next
    /// digit starts a new number (`QCalc` appended to π instead).
    pub fn set_constant(&mut self, c: Constant) {
        self.current = round(&math::constant(c));
        self.buffer_reset = true;
        self.sync_to_buffer();
    }

    /// MS MR MC M+ M− M× M÷ on the current number. Every one but MC leaves
    /// the display as a result, so typing starts a new number.
    ///
    /// # Errors
    ///
    /// `NoMemory` when recalling or combining with nothing saved, or the error of the arithmetic.
    pub fn memory_op(&mut self, op: MemoryOp) -> Result<(), CalcError> {
        if op == MemoryOp::Save {
            self.memory = Some(self.current.clone());
        } else {
            let saved = self.memory.as_ref().ok_or(CalcError::NoMemory)?;
            let n = &self.current;
            match op {
                MemoryOp::Recall => self.current = saved.clone(),
                MemoryOp::Clear => {
                    self.memory = None;
                    return Ok(());
                }
                MemoryOp::Add => self.memory = Some(binary(BinaryOp::Add, saved, n, 0)?),
                MemoryOp::Sub => self.memory = Some(binary(BinaryOp::Sub, saved, n, 0)?),
                MemoryOp::Mul => self.memory = Some(binary(BinaryOp::Mul, saved, n, 0)?),
                MemoryOp::Div => self.memory = Some(binary(BinaryOp::Div, saved, n, 0)?),
                MemoryOp::Save => unreachable!(),
            }
        }
        self.buffer_reset = true;
        self.sync_to_buffer();
        Ok(())
    }

    #[must_use]
    pub fn radix(&self) -> u32 {
        self.radix
    }

    /// Switch the base of typing and display; the value does not change.
    pub fn set_radix(&mut self, radix: u32) {
        if radix::RADIXES.contains(&radix) {
            self.radix = radix;
            self.sync_to_buffer();
        }
    }

    #[must_use]
    pub fn word_size(&self) -> u32 {
        self.word_size
    }

    pub fn set_word_size(&mut self, bits: u32) {
        if radix::WORD_SIZES.contains(&bits) {
            self.word_size = bits;
        }
    }

    /// A message from the last operation, read once.
    pub fn take_notice(&mut self) -> Option<Notice> {
        self.notice.take()
    }

    /// `%` only acts after `×` or `÷` (CalculatorOperationHandler.percent).
    ///
    /// # Errors
    ///
    /// With the error of the pending operation, such as `DivideByZero`.
    pub fn percent(&mut self) -> Result<(), CalcError> {
        let Some(op @ (BinaryOp::Mul | BinaryOp::Div)) = self.operator else {
            return Ok(());
        };
        // Nothing typed after the operator (`5 × %`): no calculation runs,
        // so there is no record to replace. The TS core removed the newest
        // record anyway; here only the record this call made is replaced.
        let before = self.records.len();
        self.snapshot = None;
        self.pre_calculate()?;
        if self.records.len() > before {
            self.records.remove(0);
        }
        let (left, arg) = self
            .snapshot
            .take()
            .unwrap_or_else(|| (self.previous.clone(), self.current.clone()));
        let hundred = BigDecimal::from(100);
        let result = checked(&match op {
            BinaryOp::Div => &self.previous * &hundred,
            _ => &self.previous / &hundred,
        })?;
        self.push_record(Record {
            kind: RecordKind::Percent(op),
            left: plain(&left),
            argument: Some(plain(&arg)),
            result: plain(&result),
            ..Record::default()
        });
        self.previous = result.clone();
        self.current = result;
        self.operator = None;
        self.repeated = BigDecimal::zero();
        self.buffer_reset = true;
        self.sync_to_buffer();
        Ok(())
    }

    // ---- internals -------------------------------------------------------

    fn pre_calculate(&mut self) -> Result<(), CalcError> {
        let Some(op) = self.operator else {
            return Ok(());
        };
        let arg = if self.buffer_reset {
            self.repeated.clone()
        } else {
            self.current.clone()
        };
        if self.buffer_reset && arg.is_zero() {
            return Ok(());
        }
        let result = binary(op, &self.previous, &arg, self.word_size)?;
        if !self.buffer_reset {
            self.repeated = arg.clone();
        }
        self.push_record(Record {
            kind: RecordKind::Binary(op),
            left: plain(&self.previous),
            argument: Some(plain(&arg)),
            result: plain(&result),
            ..Record::default()
        });
        self.snapshot = Some((self.previous.clone(), arg));
        self.previous = result;
        Ok(())
    }

    fn push_record(&mut self, mut record: Record) {
        record.id = self.next_id;
        self.next_id += 1;
        record.timestamp = now_ms();
        self.records.insert(0, record);
        self.records.truncate(MAX_RECORDS);
    }

    fn sync_from_buffer(&mut self) {
        self.current = if self.radix == 10 {
            parse(&self.buffer)
        } else {
            radix::from_radix(&self.buffer, self.radix).unwrap_or_else(|_| BigDecimal::zero())
        };
    }

    fn sync_to_buffer(&mut self) {
        self.buffer = if self.radix == 10 {
            plain(&self.current)
        } else {
            radix::to_radix(&self.current, self.radix)
        };
    }

    /// Before a bit operation: replace the number by |x| floored, and say so.
    fn bit_ready(&mut self, notice: Notice) {
        if !radix::is_bit_ready(&self.current) {
            self.current = self.current.abs().with_scale_round(0, RoundingMode::Down);
            self.sync_to_buffer();
            self.notice = Some(notice);
        }
    }
}

/// The number in pasted text (`QCalc` filterNumberCharacters): the radix's
/// digits, one dot and a leading minus; a base mark (`0x`, `(16)`) and
/// grouping are dropped. Empty when the text has no digit.
#[must_use]
pub fn filter_number(text: &str, radix: u32) -> String {
    let mut text = text.trim().to_string();
    for r in [2, 8, 10, 16] {
        text = text.replace(&format!("({r})"), "");
    }
    // QCalc: the number's characters and `-` stay; a `-` before them all
    // makes it negative (`$ -1,234` → -1234, `5-3` → 53).
    let negative = text
        .chars()
        .find(|c| c.is_digit(radix) || *c == '.' || *c == '-')
        == Some('-');
    let body = text.trim_start_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.');
    let mark = radix::prefix(radix);
    let body = if !mark.is_empty()
        && body.len() > mark.len()
        && body[..mark.len()].eq_ignore_ascii_case(mark)
    {
        &body[mark.len()..]
    } else {
        body
    };
    let only: String = body
        .chars()
        .filter(|c| c.is_digit(radix) || *c == '.')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if !only.chars().any(|c| c != '.') {
        return String::new();
    }
    let mut parts = only.splitn(2, '.');
    let int = parts.next().filter(|s| !s.is_empty()).unwrap_or("0");
    let mut out = int.to_string();
    if let Some(frac) = parts.next() {
        out.push('.');
        out.push_str(&frac.replace('.', ""));
    }
    if negative {
        out.insert(0, '-');
    }
    out
}

/// Things worth telling the user that are not errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The left number was made a whole, non-negative number for a bit op.
    BitReady,
    /// The number was made whole and non-negative, then the bit op ran.
    BitDone,
}

fn max_input_digits(radix: u32) -> usize {
    match radix {
        2 => 64,
        8 => 22,
        16 => 16,
        _ => MAX_INPUT_DIGITS,
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| to_int::<i64>(d.as_millis()))
}

impl Default for Record {
    fn default() -> Self {
        Self {
            kind: RecordKind::Other(String::new()),
            left: String::new(),
            argument: None,
            result: String::new(),
            id: 0,
            memo: String::new(),
            timestamp: 0,
        }
    }
}

impl Record {
    /// Search: the expression, the result or the memo contains `q`
    /// (case-insensitive; grouping commas ignored).
    #[must_use]
    pub fn matches(&self, q: &str) -> bool {
        let q = q.trim().to_lowercase().replace(',', "");
        if q.is_empty() {
            return true;
        }
        let hay = format!("{} = {} {}", self.expression(), self.result, self.memo)
            .to_lowercase()
            .replace(',', "");
        hay.contains(&q)
    }
}

/// The text the main display shows for a number: up to [`DISPLAY_DIGITS`]
/// significant digits, grouped; scientific (`1.2345e+40`) when it cannot fit.
///
/// # Panics
///
/// Never in practice: the only `expect` is on a non-zero constant.
#[must_use]
pub fn display_number(raw: &str) -> String {
    let n = parse(raw);
    if n.is_zero() {
        return "0".into();
    }
    let m = magnitude(&n);
    let max = to_int::<i64>(DISPLAY_DIGITS);
    if (-5..max).contains(&m) {
        // keep `max` significant digits, as fraction digits after the point
        let scale = (max - 1 - m).max(0);
        let r = n.with_scale_round(scale, RoundingMode::HalfUp);
        if magnitude(&r) < max {
            return format_number(&plain(&r));
        }
    }
    let mantissa_digits = NonZeroU64::new(10).expect("non-zero");
    let r = n.with_precision_round(mantissa_digits, RoundingMode::HalfUp);
    let m = magnitude(&r);
    let (int, _) = r.normalized().as_bigint_and_exponent();
    let digits = int.magnitude().to_string();
    let sign = if r.is_negative() { "-" } else { "" };
    let (head, tail) = digits.split_at(1);
    let tail = tail.trim_end_matches('0');
    let dot = if tail.is_empty() { "" } else { "." };
    format!("{sign}{head}{dot}{tail}e{m:+}")
}

/// What the display shows: while typing, the typed text (grouped);
/// after an operation, the rounded result.
impl Calculator {
    /// [`Calculator::display`] with the user's number format.
    pub fn display_with(&self, f: &format::NumberFormat) -> String {
        if self.radix != 10 {
            return f.group(&self.buffer);
        }
        if self.buffer_reset
            || self.buffer.chars().filter(char::is_ascii_digit).count() > DISPLAY_DIGITS
        {
            f.number(&self.buffer)
        } else {
            f.group(&self.buffer)
        }
    }

    pub fn display(&self) -> String {
        if self.buffer_reset
            || self.buffer.chars().filter(char::is_ascii_digit).count() > DISPLAY_DIGITS
        {
            display_number(&self.buffer)
        } else {
            format_number(&self.buffer)
        }
    }
}

/// Group the integer part by thousands (`1234567.5` → `1,234,567.5`).
/// Keeps a trailing dot so typing `3.` shows `3.`.
#[must_use]
pub fn format_number(raw: &str) -> String {
    let (sign, rest) = match raw.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", raw),
    };
    let (int, frac) = match rest.find('.') {
        Some(i) => (&rest[..i], Some(&rest[i..])),
        None => (rest, None),
    };
    let mut grouped = String::with_capacity(int.len() + int.len() / 3);
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{sign}{grouped}{}", frac.unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(c: &mut Calculator, s: &str) {
        for ch in s.chars() {
            match ch {
                '0'..='9' => c.add_digit(ch as u8 - b'0').unwrap(),
                '.' => c.add_dot(),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn initial_state() {
        let c = Calculator::new();
        assert_eq!(c.current_number(), "0");
        assert_eq!(c.input_buffer(), "0");
        assert_eq!(c.operator(), None);
        assert_eq!(c.records(), []);
    }

    #[test]
    fn digits_dot_sign_backspace() {
        let mut c = Calculator::new();
        typed(&mut c, "123");
        assert_eq!(c.current_number(), "123");
        let mut c = Calculator::new();
        typed(&mut c, "3.14");
        assert_eq!(c.current_number(), "3.14");
        c.change_sign();
        assert_eq!(c.input_buffer(), "-3.14");
        c.delete_digit_or_dot();
        c.delete_digit_or_dot();
        assert_eq!(c.input_buffer(), "-3.");
        c.delete_digit_or_dot();
        c.delete_digit_or_dot();
        assert_eq!(c.input_buffer(), "0");
    }

    #[test]
    fn basic_binary() {
        for (a, op, b, want) in [
            ("3", BinaryOp::Add, "4", "7"),
            ("10", BinaryOp::Sub, "3", "7"),
            ("6", BinaryOp::Mul, "7", "42"),
            ("20", BinaryOp::Div, "4", "5"),
        ] {
            let mut c = Calculator::new();
            typed(&mut c, a);
            c.binary(op).unwrap();
            typed(&mut c, b);
            c.equal().unwrap();
            assert_eq!(c.current_number(), want);
        }
    }

    #[test]
    fn divide_by_zero_is_an_error() {
        let mut c = Calculator::new();
        typed(&mut c, "5");
        c.binary(BinaryOp::Div).unwrap();
        typed(&mut c, "0");
        assert_eq!(c.equal(), Err(CalcError::DivideByZero));
        assert_eq!(c.records(), []);
    }

    #[test]
    fn chained_operations() {
        // 1 + 2 + 3 = 6
        let mut c = Calculator::new();
        typed(&mut c, "1");
        c.binary(BinaryOp::Add).unwrap();
        typed(&mut c, "2");
        c.binary(BinaryOp::Add).unwrap();
        assert_eq!(c.current_number(), "3");
        typed(&mut c, "3");
        c.equal().unwrap();
        assert_eq!(c.current_number(), "6");
        // 2 × 3 + 4 = 10 (left to right, like the TS core)
        let mut c = Calculator::new();
        typed(&mut c, "2");
        c.binary(BinaryOp::Mul).unwrap();
        typed(&mut c, "3");
        c.binary(BinaryOp::Add).unwrap();
        typed(&mut c, "4");
        c.equal().unwrap();
        assert_eq!(c.current_number(), "10");
    }

    #[test]
    fn records_newest_first() {
        let mut c = Calculator::new();
        typed(&mut c, "3");
        c.binary(BinaryOp::Add).unwrap();
        typed(&mut c, "4");
        c.equal().unwrap();
        c.unary(UnaryOp::Square).unwrap();
        assert_eq!(c.records().len(), 2);
        assert_eq!(c.records()[0].expression(), "(7)²");
        assert_eq!(c.records()[0].result, "49");
        assert_eq!(c.records()[1].expression(), "3 + 4");
    }

    #[test]
    fn unary_ops() {
        let mut c = Calculator::new();
        typed(&mut c, "5");
        c.unary(UnaryOp::Square).unwrap();
        assert_eq!(c.current_number(), "25");
        let mut c = Calculator::new();
        typed(&mut c, "16");
        c.unary(UnaryOp::Sqrt).unwrap();
        assert_eq!(c.current_number(), "4");
        let mut c = Calculator::new();
        typed(&mut c, "4");
        c.unary(UnaryOp::Reciprocal).unwrap();
        assert_eq!(c.current_number(), "0.25");
        // digit after a unary result starts a new number
        c.add_digit(7).unwrap();
        assert_eq!(c.input_buffer(), "7");
    }

    #[test]
    fn unary_errors() {
        let mut c = Calculator::new();
        assert_eq!(c.unary(UnaryOp::Reciprocal), Err(CalcError::DivideByZero));
        typed(&mut c, "9");
        c.change_sign();
        assert_eq!(c.unary(UnaryOp::Sqrt), Err(CalcError::NegativeRoot));
        assert_eq!(c.current_number(), "-9");
    }

    #[test]
    fn percent_after_div_and_mul() {
        let mut c = Calculator::new();
        typed(&mut c, "50");
        c.binary(BinaryOp::Div).unwrap();
        typed(&mut c, "200");
        c.percent().unwrap();
        assert_eq!(c.current_number(), "25");
        assert_eq!(c.records().len(), 1);
        assert_eq!(c.records()[0].expression(), "50 ÷ 200%");

        let mut c = Calculator::new();
        typed(&mut c, "200");
        c.binary(BinaryOp::Mul).unwrap();
        typed(&mut c, "10");
        c.percent().unwrap();
        assert_eq!(c.current_number(), "20");
        assert_eq!(c.operator(), None);
    }

    #[test]
    fn percent_after_add_does_nothing() {
        let mut c = Calculator::new();
        typed(&mut c, "100");
        c.binary(BinaryOp::Add).unwrap();
        typed(&mut c, "10");
        c.percent().unwrap();
        assert_eq!(c.operator(), Some(BinaryOp::Add));
        assert_eq!(c.current_number(), "10");
    }

    #[test]
    fn equal_after_equal_keeps_result() {
        // 2 + 3 = = → 8
        let mut c = Calculator::new();
        typed(&mut c, "2");
        c.binary(BinaryOp::Add).unwrap();
        typed(&mut c, "3");
        c.equal().unwrap();
        assert_eq!(c.current_number(), "5");
        // The TS core clears `repeated` on `=`, so a second `=` does not
        // repeat `+ 3`; it only copies current to previous.
        c.equal().unwrap();
        assert_eq!(c.current_number(), "5");
    }

    #[test]
    fn operator_then_operator_does_not_calculate_twice() {
        // 5 + + → pending 5 +, then 2 = → 7 (repeated is 0 so the second + is skipped)
        let mut c = Calculator::new();
        typed(&mut c, "5");
        c.binary(BinaryOp::Add).unwrap();
        c.binary(BinaryOp::Add).unwrap();
        assert_eq!(c.records().len(), 0);
        typed(&mut c, "2");
        c.equal().unwrap();
        assert_eq!(c.current_number(), "7");
    }

    #[test]
    fn precision_64_digits() {
        let mut c = Calculator::new();
        typed(&mut c, "1");
        c.binary(BinaryOp::Div).unwrap();
        typed(&mut c, "3");
        c.equal().unwrap();
        let n = c.current_number();
        assert_eq!(n.len(), 2 + 64, "0. + 64 digits: {n}");
        assert!(n.ends_with('3'));
        // 0.1 + 0.2 is exact in decimal
        let mut c = Calculator::new();
        typed(&mut c, "0.1");
        c.binary(BinaryOp::Add).unwrap();
        typed(&mut c, "0.2");
        c.equal().unwrap();
        assert_eq!(c.current_number(), "0.3");
    }

    #[test]
    fn repeated_square_stays_bounded() {
        let mut c = Calculator::new();
        typed(&mut c, "99");
        for _ in 0..8 {
            c.unary(UnaryOp::Square).unwrap();
        }
        let digits = c
            .current_number()
            .chars()
            .filter(char::is_ascii_digit)
            .count();
        assert!(
            digits > 64,
            "integer part grows, significant digits stay 64"
        );
    }

    #[test]
    fn paste_filters() {
        let mut c = Calculator::new();
        c.paste("-1,234.5.6 kg");
        assert_eq!(c.input_buffer(), "-1234.56");
        assert_eq!(c.current_number(), "-1234.56");
    }

    #[test]
    fn filter_number_drops_base_marks() {
        assert_eq!(filter_number("0xff(16)", 16), "FF");
        assert_eq!(filter_number("0b1010", 2), "1010");
        assert_eq!(filter_number("0b1010", 16), "0B1010");
        assert_eq!(filter_number("-1,234 $", 10), "-1234");
        assert_eq!(filter_number("$ -1,234", 10), "-1234");
        assert_eq!(filter_number("$-5", 10), "-5");
        assert_eq!(filter_number("5-3", 10), "53");
        assert_eq!(filter_number("-0xff", 16), "-FF");
        assert_eq!(filter_number("abc", 10), "");
        assert_eq!(filter_number(".", 10), "");
    }

    #[test]
    fn each_delete_restores_its_own_record() {
        let mut c = Calculator::new();
        for _ in 0..3 {
            c.add_digit(2).unwrap();
            c.unary(UnaryOp::Square).unwrap();
        }
        let ids: Vec<u64> = c.records().iter().map(|r| r.id).collect();
        c.delete_record(ids[0]);
        c.delete_record(ids[2]);
        assert!(c.restore_deleted(ids[0]));
        assert_eq!(
            c.records().iter().map(|r| r.id).collect::<Vec<_>>(),
            vec![ids[0], ids[1]]
        );
        assert!(c.undo_delete());
        assert_eq!(c.records().iter().map(|r| r.id).collect::<Vec<_>>(), ids);
        assert!(!c.restore_deleted(ids[0]));
    }

    #[test]
    fn clear_is_undone_behind_newer_records() {
        let mut c = Calculator::new();
        for _ in 0..2 {
            c.add_digit(3).unwrap();
            c.unary(UnaryOp::Square).unwrap();
        }
        let old: Vec<u64> = c.records().iter().map(|r| r.id).collect();
        c.clear_records();
        assert_eq!(c.records(), []);
        c.add_digit(4).unwrap();
        c.unary(UnaryOp::Square).unwrap();
        assert!(c.undo_clear());
        let now: Vec<u64> = c.records().iter().map(|r| r.id).collect();
        assert_eq!(now.len(), 3);
        assert_eq!(&now[1..], &old[..]);
        assert!(!c.undo_clear());
    }

    #[test]
    fn needs_reset_after_result_only() {
        let mut c = Calculator::new();
        c.add_digit(2).unwrap();
        assert!(!c.needs_reset());
        c.binary(BinaryOp::Add).unwrap();
        assert!(c.needs_reset());
        c.add_digit(3).unwrap();
        assert!(!c.needs_reset());
        c.equal().unwrap();
        assert!(c.needs_reset());
    }

    #[test]
    fn grouping() {
        assert_eq!(format_number("1234567.891"), "1,234,567.891");
        assert_eq!(format_number("-1000"), "-1,000");
        assert_eq!(format_number("999"), "999");
        assert_eq!(format_number("3."), "3.");
    }

    #[test]
    fn percent_with_nothing_typed_does_not_panic_or_eat_history() {
        let mut c = Calculator::new();
        typed(&mut c, "2");
        c.unary(UnaryOp::Square).unwrap();
        // 5 × %  — no argument typed
        c.reset();
        typed(&mut c, "5");
        c.binary(BinaryOp::Mul).unwrap();
        c.percent().unwrap();
        assert_eq!(c.current_number(), "0.05");
        assert_eq!(c.records().len(), 2, "the x² record survives");
        assert_eq!(c.records()[1].expression(), "(2)²");
        let mut c = Calculator::new();
        c.binary(BinaryOp::Div).unwrap();
        c.percent().unwrap();
        assert_eq!(c.current_number(), "0");
    }

    #[test]
    fn huge_results_overflow_instead_of_growing() {
        let mut c = Calculator::new();
        typed(&mut c, "99");
        let mut err = None;
        for _ in 0..20 {
            if let Err(e) = c.unary(UnaryOp::Square) {
                err = Some(e);
                break;
            }
        }
        assert_eq!(err, Some(CalcError::Overflow));
        assert!(c.current_number().len() < 1100);
    }

    #[test]
    fn typing_is_capped() {
        let mut c = Calculator::new();
        for _ in 0..30 {
            c.add_digit(9).unwrap();
        }
        assert_eq!(c.input_buffer().len(), MAX_INPUT_DIGITS);
    }

    #[test]
    fn display_rounds_to_fit() {
        assert_eq!(
            display_number("0.3333333333333333333333333333333333333333333333333333333333333333"),
            "0.3333333333333333"
        );
        assert_eq!(
            display_number("0.6666666666666666666666666666666666666666666666666666666666666667"),
            "0.6666666666666667"
        );
        assert_eq!(display_number("1234567.891"), "1,234,567.891");
        assert_eq!(display_number("-42"), "-42");
        assert_eq!(
            display_number("12345678901234567890"),
            "1.234567890e+19".replace("890e", "89e")
        );
        assert_eq!(display_number("0.0000001234"), "1.234e-7");
        assert_eq!(display_number("0.00001234"), "0.00001234");
        assert_eq!(display_number("1e40"), "1e+40");
        let mut c = Calculator::new();
        typed(&mut c, "1");
        c.binary(BinaryOp::Div).unwrap();
        typed(&mut c, "3");
        c.equal().unwrap();
        assert_eq!(c.display(), "0.3333333333333333");
        typed(&mut c, "3.");
        assert_eq!(c.display(), "3.");
    }

    #[test]
    fn reset_keeps_history() {
        let mut c = Calculator::new();
        typed(&mut c, "2");
        c.unary(UnaryOp::Square).unwrap();
        c.reset();
        assert_eq!(c.current_number(), "0");
        assert_eq!(c.records().len(), 1);
    }
}
