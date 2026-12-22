//! Number bases and bit operations (`QCalc` `RadixConverter.ts` and the bit
//! part of `CalculatorMath.ts`).

use glasslet_num::to_int;
use std::str::FromStr;

use bigdecimal::num_bigint::{BigInt, Sign};
use bigdecimal::{BigDecimal, One, RoundingMode, Signed, Zero};

use crate::CalcError;

/// Fraction digits a conversion writes at most (`QCalc` `maxPrecision`).
pub const MAX_FRACTION_DIGITS: usize = 128;

/// Word sizes in bits; 0 means unlimited (`QCalc` offers 0/4/8/16/32/64).
pub const WORD_SIZES: [u32; 6] = [0, 4, 8, 16, 32, 64];

pub const RADIXES: [u32; 4] = [2, 8, 10, 16];

/// `QCalc`'s `Radix` enum value: `bin` `oct` `dec` `hex`.
#[must_use]
pub fn name(radix: u32) -> &'static str {
    match radix {
        2 => "bin",
        8 => "oct",
        16 => "hex",
        _ => "dec",
    }
}

#[must_use]
pub fn from_name(s: &str) -> Option<u32> {
    Some(match s {
        "bin" => 2,
        "oct" => 8,
        "dec" => 10,
        "hex" => 16,
        _ => return None,
    })
}

/// `0b` `0o` `0x`, none for decimal. (`QCalc`'s table was shifted by one and
/// gave decimal `0x` and hex nothing.)
#[must_use]
pub fn prefix(radix: u32) -> &'static str {
    match radix {
        2 => "0b",
        8 => "0o",
        16 => "0x",
        _ => "",
    }
}

/// Subscript suffix, e.g. `₁₆`.
#[must_use]
pub fn suffix(radix: u32) -> &'static str {
    match radix {
        2 => "₂",
        8 => "₈",
        16 => "₁₆",
        _ => "₁₀",
    }
}

/// Whether `s` is a number in `radix`: optional `-`, digits, one `.`.
#[must_use]
pub fn is_valid(s: &str, radix: u32) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    if body.is_empty() || body == "." || body.matches('.').count() > 1 {
        return false;
    }
    body.chars().all(|c| c == '.' || c.is_digit(radix))
}

/// Decimal number → text in `radix` (upper-case digits, up to
/// [`MAX_FRACTION_DIGITS`] after the point, cut, not rounded, as `QCalc`).
#[must_use]
pub fn to_radix(n: &BigDecimal, radix: u32) -> String {
    if radix == 10 {
        return if n.is_zero() {
            "0".into()
        } else {
            n.normalized().to_plain_string()
        };
    }
    let neg = n.is_negative();
    let abs = n.abs();
    let int = abs.with_scale_round(0, RoundingMode::Down);
    let (digits, _) = int.as_bigint_and_exponent();
    let mut out = digits.to_str_radix(radix).to_uppercase();
    let mut frac = &abs - &int;
    if !frac.is_zero() {
        out.push('.');
        let r = BigDecimal::from(radix);
        for _ in 0..MAX_FRACTION_DIGITS {
            frac *= &r;
            let d = frac.with_scale_round(0, RoundingMode::Down);
            let (dv, _) = d.as_bigint_and_exponent();
            out.push_str(&dv.to_str_radix(radix).to_uppercase());
            frac -= d;
            if frac.is_zero() {
                break;
            }
        }
    }
    if neg && out != "0" {
        format!("-{out}")
    } else {
        out
    }
}

/// Decimal text (as records keep numbers) → text in `radix`.
#[must_use]
pub fn decimal_text_to(s: &str, radix: u32) -> String {
    if radix == 10 {
        return s.to_string();
    }
    BigDecimal::from_str(s).map_or_else(|_| s.to_string(), |n| to_radix(&n, radix))
}

/// Text in `radix` → decimal number.
///
/// # Errors
///
/// `InvalidDigit` for a character the radix lacks.
pub fn from_radix(s: &str, radix: u32) -> Result<BigDecimal, CalcError> {
    let t = s.trim_end_matches('.');
    let t = if t.is_empty() || t == "-" { "0" } else { t };
    if !is_valid(t, radix) {
        return Err(CalcError::InvalidDigit);
    }
    if radix == 10 {
        return BigDecimal::from_str(t).map_err(|_| CalcError::InvalidDigit);
    }
    let (neg, body) = t.strip_prefix('-').map_or((false, t), |b| (true, b));
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    let int = if int.is_empty() { "0" } else { int };
    let mut v = BigDecimal::from(
        BigInt::parse_bytes(int.as_bytes(), radix).ok_or(CalcError::InvalidDigit)?,
    );
    if !frac.is_empty() {
        let num = BigInt::parse_bytes(frac.as_bytes(), radix).ok_or(CalcError::InvalidDigit)?;
        // radix is 2, 8 or 16: num / 2^m = num · 5^m / 10^m, exactly.
        let m = to_int::<u32>(frac.len()) * radix.trailing_zeros();
        v += BigDecimal::new(num * BigInt::from(5).pow(m), i64::from(m));
    }
    Ok(if neg { -v.normalized() } else { v.normalized() })
}

fn whole(n: &BigDecimal) -> BigInt {
    n.abs()
        .with_scale_round(0, RoundingMode::Down)
        .as_bigint_and_exponent()
        .0
}

/// Keep the low `word` bits (0 = unlimited).
fn truncate(v: BigInt, word: u32) -> BigInt {
    if word == 0 {
        v
    } else {
        v % (BigInt::one() << word)
    }
}

/// The bit operations work on |x| floored, as `QCalc`'s preprocessing does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BitOp {
    Shl,
    Shr,
    And,
    Or,
    Xor,
    Nand,
    Nor,
    Xnor,
}

fn not(v: &BigInt, word: u32) -> BigInt {
    let bits = to_int::<u32>(v.bits()).max(word).max(1);
    let mask = (BigInt::one() << bits) - BigInt::one();
    truncate(v ^ mask, word)
}

#[must_use]
pub fn bit_not(n: &BigDecimal, word: u32) -> BigDecimal {
    BigDecimal::from(not(&truncate(whole(n), word), word))
}

/// Applies a bitwise operator to the whole parts of two numbers in a word of `word` bits (0 is unbounded).
///
/// # Errors
///
/// `Overflow` when a shift count does not fit or the result is too large.
pub fn bit_binary(
    op: BitOp,
    a: &BigDecimal,
    b: &BigDecimal,
    word: u32,
) -> Result<BigDecimal, CalcError> {
    let (lhs, rhs) = (whole(a), whole(b));
    let bits = match op {
        BitOp::Shl | BitOp::Shr => {
            let shift: u32 = rhs.try_into().map_err(|_| CalcError::Overflow)?;
            if op == BitOp::Shl {
                if word == 0 && shift > 3400 {
                    return Err(CalcError::Overflow);
                }
                truncate(lhs << shift, word)
            } else {
                truncate(lhs >> shift, word)
            }
        }
        BitOp::And => truncate(lhs & rhs, word),
        BitOp::Or => truncate(lhs | rhs, word),
        BitOp::Xor => truncate(lhs ^ rhs, word),
        BitOp::Nand => not(&truncate(lhs & rhs, word), word),
        BitOp::Nor => not(&truncate(lhs | rhs, word), word),
        BitOp::Xnor => not(&truncate(lhs ^ rhs, word), word),
    };
    debug_assert_ne!(bits.sign(), Sign::Minus);
    Ok(BigDecimal::from(bits))
}

/// Whether a number is already what the bit operations use.
#[must_use]
pub fn is_bit_ready(n: &BigDecimal) -> bool {
    !n.is_negative() && n.is_integer()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(s: &str, from: u32, to: u32) -> String {
        to_radix(&from_radix(s, from).unwrap(), to)
    }

    fn d(s: &str) -> BigDecimal {
        BigDecimal::from_str(s).unwrap()
    }

    #[test]
    fn conversions_from_qcalc_tests() {
        assert_eq!(conv("0", 10, 2), "0");
        assert_eq!(conv("10", 10, 2), "1010");
        assert_eq!(conv("255", 10, 2), "11111111");
        assert_eq!(conv("1", 10, 2), "1");
        assert_eq!(conv("1010", 2, 10), "10");
        assert_eq!(conv("11111111", 2, 10), "255");
        assert_eq!(conv("8", 10, 8), "10");
        assert_eq!(conv("255", 10, 8), "377");
        assert_eq!(conv("377", 8, 10), "255");
        assert_eq!(conv("255", 10, 16), "FF");
        assert_eq!(conv("16", 10, 16), "10");
        assert_eq!(conv("4096", 10, 16), "1000");
        assert_eq!(conv("FF", 16, 10), "255");
        assert_eq!(conv("ff", 16, 10), "255");
        assert_eq!(conv("-10", 10, 2), "-1010");
        assert_eq!(conv("-1010", 2, 10), "-10");
        assert_eq!(conv("0.5", 10, 2), "0.1");
        assert_eq!(conv("0.1", 2, 10), "0.5");
        assert_eq!(conv("11111111", 2, 16), "FF");
        assert_eq!(conv("FF", 16, 2), "11111111");
        assert_eq!(conv(&conv("1000000", 10, 16), 16, 10), "1000000");
        assert_eq!(conv("65535", 10, 2), "1111111111111111");
        assert_eq!(conv("0.A", 16, 10), "0.625");
        assert_eq!(conv("0.1", 10, 2).len(), 2 + MAX_FRACTION_DIGITS);
        assert_eq!(from_radix("12", 2), Err(CalcError::InvalidDigit));
    }

    #[test]
    fn validity() {
        assert!(is_valid("1010", 2) && !is_valid("102", 2));
        assert!(is_valid("777", 8) && !is_valid("8", 8));
        assert!(is_valid("-12.5", 10) && !is_valid("1A", 10));
        assert!(is_valid("fF0", 16) && !is_valid("G", 16));
        assert!(!is_valid("", 10) && !is_valid("1.2.3", 10));
    }

    #[test]
    fn bit_ops_from_qcalc_math() {
        let w = 8;
        let b = |op, x, y| bit_binary(op, &d(x), &d(y), w).unwrap().to_string();
        assert_eq!(b(BitOp::And, "12", "10"), "8");
        assert_eq!(b(BitOp::Or, "12", "10"), "14");
        assert_eq!(b(BitOp::Xor, "12", "10"), "6");
        assert_eq!(b(BitOp::Shl, "1", "3"), "8");
        assert_eq!(b(BitOp::Shl, "255", "1"), "254"); // 8-bit word
        assert_eq!(b(BitOp::Shr, "16", "2"), "4");
        assert_eq!(bit_not(&d("0"), 8).to_string(), "255");
        assert_eq!(bit_not(&d("5"), 8).to_string(), "250");
        assert_eq!(bit_not(&d("5"), 0).to_string(), "2"); // unlimited: own width
        assert_eq!(b(BitOp::Nand, "12", "10"), "247");
        assert_eq!(b(BitOp::Nor, "12", "10"), "241");
        assert_eq!(b(BitOp::Xnor, "12", "10"), "249");
        assert_eq!(
            bit_binary(BitOp::And, &d("300"), &d("511"), 8)
                .unwrap()
                .to_string(),
            "44"
        );
        assert_eq!(
            bit_binary(BitOp::Shl, &d("1"), &d("70"), 64)
                .unwrap()
                .to_string(),
            "0"
        );
        assert_eq!(
            bit_binary(BitOp::Shl, &d("1"), &d("70"), 0)
                .unwrap()
                .to_string(),
            "1180591620717411303424"
        );
    }
}
