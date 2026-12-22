//! Functions that `bigdecimal` lacks: constants, `ln`, `exp`, real powers
//! and roots, factorial, and trigonometry in degrees.
//!
//! Each works at [`WORK`] significant digits and leaves the final rounding
//! to 64 digits to the caller, so results such as `sin 30° = 0.5` and
//! `³√27 = 3` come out exact, as they do in `QCalc` (mathjs `BigNumber`).

use glasslet_num::{to_f64, to_int};
use std::num::NonZeroU64;
use std::str::FromStr;

use bigdecimal::{BigDecimal, One, RoundingMode, Signed, ToPrimitive, Zero};

use crate::CalcError;

/// Working precision for series, well above the 64 digits we keep.
const WORK: u64 = 90;

// 100 significant digits each.
const PI: &str = "3.141592653589793238462643383279502884197169399375105820974944592307816406286208998628034825342117068";
const E: &str = "2.718281828459045235360287471352662497757247093699959574966967627724076630353547594571382178525166427";
const LN2: &str = "0.6931471805599453094172321214581765680755001343602552541206800094933936219696947156058633269964186875";
const LN10: &str = "2.302585092994045684017991454684364207601101488628772976033327900967572609677352480235997205089598298";
const PHI: &str = "1.618033988749894848204586834365638117720309179805762862135448622705260462818902449707207204189391137";

/// Constants on the shift layer (`CalculatorMath` CONSTANTS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Constant {
    Pi,
    HalfPi,
    E,
    Ln2,
    Ln10,
    Phi,
}

fn lit(s: &str) -> BigDecimal {
    BigDecimal::from_str(s).expect("valid constant")
}

fn work(n: &BigDecimal) -> BigDecimal {
    n.with_precision_round(
        NonZeroU64::new(WORK).expect("non-zero"),
        RoundingMode::HalfEven,
    )
}

fn pi() -> BigDecimal {
    lit(PI)
}

#[must_use]
pub fn constant(c: Constant) -> BigDecimal {
    match c {
        Constant::Pi => pi(),
        Constant::HalfPi => pi() / BigDecimal::from(2),
        Constant::E => lit(E),
        Constant::Ln2 => lit(LN2),
        Constant::Ln10 => lit(LN10),
        Constant::Phi => lit(PHI),
    }
}

/// Smallest term worth adding: 10^-(WORK+5).
fn epsilon() -> BigDecimal {
    BigDecimal::new(1.into(), to_int::<i64>(WORK + 5))
}

#[must_use]
pub fn is_integer(n: &BigDecimal) -> bool {
    n.is_integer()
}

/// Truncate towards zero.
#[must_use]
pub fn trunc(n: &BigDecimal) -> BigDecimal {
    n.with_scale_round(0, RoundingMode::Down)
}

#[must_use]
pub fn floor(n: &BigDecimal) -> BigDecimal {
    n.with_scale_round(0, RoundingMode::Floor)
}

/// Remainder with the sign of the dividend (decimal.js `mod`, `ROUND_DOWN`).
///
/// # Errors
///
/// `DivideByZero` when the divisor is zero.
pub fn rem(a: &BigDecimal, b: &BigDecimal) -> Result<BigDecimal, CalcError> {
    if b.is_zero() {
        return Err(CalcError::DivideByZero);
    }
    Ok(a % b)
}

/// e^x.
///
/// # Errors
///
/// `Overflow` when the result is past the overflow guard.
pub fn exp(x: &BigDecimal) -> Result<BigDecimal, CalcError> {
    // e^2400 ≈ 10^1042: past the overflow guard either way.
    let approx = x.to_f64().unwrap_or(0.0);
    if approx > 2400.0 {
        return Err(CalcError::Overflow);
    }
    if approx < -2400.0 {
        return Ok(BigDecimal::zero());
    }
    // Halve until |x| < 0.001, sum the series, then square back.
    let mut k = 0u32;
    let mut r = x.clone();
    let small = BigDecimal::new(1.into(), 3);
    while r.abs() > small {
        r = work(&(r / BigDecimal::from(2)));
        k += 1;
    }
    let eps = epsilon();
    let mut sum = BigDecimal::one();
    let mut term = BigDecimal::one();
    for i in 1u32.. {
        term = work(&(&term * &r / BigDecimal::from(i)));
        if term.abs() < eps {
            break;
        }
        sum += &term;
    }
    for _ in 0..k {
        sum = work(&sum.square());
    }
    Ok(sum)
}

/// Natural log, x > 0.
///
/// # Errors
///
/// `Undefined` when `x` is not positive.
///
/// # Panics
///
/// Never in practice: each `expect` is on a constant or on a square root of a positive number.
pub fn ln(x: &BigDecimal) -> Result<BigDecimal, CalcError> {
    if !x.is_positive() {
        return Err(CalcError::Undefined);
    }
    // x = mantissa · 10^exp10 with 1 ≤ mantissa < 10
    let (int, scale) = x.as_bigint_and_exponent();
    let digits = to_int::<i64>(int.magnitude().to_string().len());
    let exp10 = digits - 1 - scale;
    let mantissa = BigDecimal::new(int, digits - 1);
    // mantissa^(1/16) is within 1.16 of 1, so the atanh series converges fast.
    let mut root = mantissa;
    for _ in 0..4 {
        root = work(&root.sqrt().expect("positive"));
    }
    let ratio = work(&((&root - BigDecimal::one()) / (&root + BigDecimal::one())));
    let z2 = work(&ratio.square());
    let eps = epsilon();
    let mut sum = ratio.clone();
    let mut power = ratio;
    for i in (3u32..).step_by(2) {
        power = work(&(&power * &z2));
        let term = work(&(&power / BigDecimal::from(i)));
        if term.abs() < eps {
            break;
        }
        sum += term;
    }
    Ok(work(
        &(sum * BigDecimal::from(32) + lit(LN10) * BigDecimal::from(exp10)),
    ))
}

/// Integer power by squaring. Callers check the size first.
fn powi(base: &BigDecimal, exp: u64) -> BigDecimal {
    let mut result = BigDecimal::one();
    let mut b = base.clone();
    let mut e = exp;
    while e > 0 {
        if e & 1 == 1 {
            result = work(&(&result * &b));
        }
        e >>= 1;
        if e > 0 {
            b = work(&b.square());
        }
    }
    result
}

/// Rough log10 |x|, enough to see an overflow coming.
fn log10_estimate(x: &BigDecimal) -> f64 {
    let (int, scale) = x.as_bigint_and_exponent();
    let s = int.magnitude().to_string();
    let lead: f64 = s[..s.len().min(15)].parse().unwrap_or(1.0);
    lead.log10() + to_f64(s.len().saturating_sub(15)) - to_f64(scale)
}

/// a^b (`xⁿ`, `10ⁿ`).
///
/// # Errors
///
/// `DivideByZero` for zero to a negative power, `Overflow` when the result is too large, `Undefined` when there is no real result.
pub fn pow(a: &BigDecimal, b: &BigDecimal) -> Result<BigDecimal, CalcError> {
    if b.is_zero() {
        return Ok(BigDecimal::one());
    }
    if a.is_zero() {
        return if b.is_negative() {
            Err(CalcError::DivideByZero)
        } else {
            Ok(BigDecimal::zero())
        };
    }
    let size = log10_estimate(a) * b.to_f64().unwrap_or(f64::INFINITY);
    if size > 1100.0 {
        return Err(CalcError::Overflow);
    }
    if size < -1100.0 {
        return Ok(BigDecimal::zero());
    }
    if is_integer(b) {
        let e = b.abs().to_u64().ok_or(CalcError::Overflow)?;
        let p = powi(a, e);
        return Ok(if b.is_negative() {
            work(&(BigDecimal::one() / p))
        } else {
            p
        });
    }
    if a.is_negative() {
        return Err(CalcError::Undefined);
    }
    exp(&work(&(b * ln(a)?)))
}

/// The `n`-th root of `x` (`ⁿ√x`). Odd roots of negatives are real.
///
/// # Errors
///
/// `NegativeRootIndex` for a negative index, `NegativeRoot` for an even root of a negative number, `Undefined` for a zero index.
pub fn root(x: &BigDecimal, n: &BigDecimal) -> Result<BigDecimal, CalcError> {
    if n.is_negative() {
        return Err(CalcError::NegativeRootIndex);
    }
    if n.is_zero() {
        return Err(CalcError::Undefined);
    }
    if x.is_zero() {
        return Ok(BigDecimal::zero());
    }
    let odd = is_integer(n) && !(trunc(n) % BigDecimal::from(2)).is_zero();
    if x.is_negative() {
        if !is_integer(n) {
            return Err(CalcError::Undefined);
        }
        if !odd {
            return Err(CalcError::NegativeRoot);
        }
        return Ok(-root(&x.abs(), n)?);
    }
    exp(&work(&(ln(x)? / n)))
}

/// n! for whole n ≥ 0 (mathjs `BigNumber` factorial is integer-only).
///
/// # Errors
///
/// `NegativeFactorial` for a negative number, `Undefined` for a fraction, `Overflow` when the result is too large.
pub fn factorial(n: &BigDecimal) -> Result<BigDecimal, CalcError> {
    if n.is_negative() {
        return Err(CalcError::NegativeFactorial);
    }
    if !is_integer(n) {
        return Err(CalcError::Undefined);
    }
    // 450! ≈ 10^1000
    let n = n
        .to_u64()
        .filter(|&v| v <= 450)
        .ok_or(CalcError::Overflow)?;
    let mut acc = BigDecimal::one();
    for i in 2..=n {
        acc = work(&(acc * BigDecimal::from(i)));
    }
    Ok(acc)
}

/// sin of an angle in degrees. Exact at multiples of 30° and 45° after rounding.
#[must_use]
pub fn sin_deg(d: &BigDecimal) -> BigDecimal {
    let full = BigDecimal::from(360);
    let mut a = d % &full;
    if a.is_negative() {
        a += &full;
    }
    // a in [0, 360)
    let (a, sign) = if a > 180 {
        (a - BigDecimal::from(180), -1)
    } else {
        (a, 1)
    };
    let a = if a > 90 { BigDecimal::from(180) - a } else { a };
    // a in [0, 90]
    let v = if a > 45 {
        cos_series(&rad(&(BigDecimal::from(90) - a)))
    } else {
        sin_series(&rad(&a))
    };
    if sign < 0 { -v } else { v }
}

#[must_use]
pub fn cos_deg(d: &BigDecimal) -> BigDecimal {
    sin_deg(&(d + BigDecimal::from(90)))
}

/// tan in degrees; undefined where cos is 0 (`QCalc` showed a huge number).
///
/// # Errors
///
/// `Undefined` where the cosine is zero.
///
/// # Panics
///
/// Never in practice: each `expect` is on a constant or on a square root of a positive number.
pub fn tan_deg(d: &BigDecimal) -> Result<BigDecimal, CalcError> {
    let c = cos_deg(d);
    let c64 = c.with_precision_round(
        NonZeroU64::new(crate::PRECISION).expect("non-zero"),
        RoundingMode::HalfUp,
    );
    if c64.is_zero() {
        return Err(CalcError::Undefined);
    }
    Ok(work(&(sin_deg(d) / c)))
}

fn rad(deg: &BigDecimal) -> BigDecimal {
    work(&(deg * pi() / BigDecimal::from(180)))
}

fn sin_series(x: &BigDecimal) -> BigDecimal {
    series(x.clone(), x, 1)
}

fn cos_series(x: &BigDecimal) -> BigDecimal {
    series(BigDecimal::one(), x, 0)
}

/// Σ (−1)^k x^(2k+start) / (2k+start)!
fn series(first: BigDecimal, x: &BigDecimal, start: u32) -> BigDecimal {
    if x.is_zero() {
        return first;
    }
    let x2 = work(&x.square());
    let eps = epsilon();
    let mut sum = first.clone();
    let mut term = first;
    let mut i = start;
    loop {
        let d = BigDecimal::from((i + 1) * (i + 2));
        term = work(&(-(&term * &x2) / d));
        if term.abs() < eps {
            break;
        }
        sum += &term;
        i += 2;
    }
    sum
}

/// atan in degrees.
#[must_use]
pub fn atan_deg(x: &BigDecimal) -> BigDecimal {
    work(&(atan_rad(x) * BigDecimal::from(180) / pi()))
}

/// atan in radians: |x| > 1 folds to π/2 − atan(1/x), then two halvings
/// (atan x = 2·atan(x / (1 + √(1 + x²)))) before the series.
fn atan_rad(x: &BigDecimal) -> BigDecimal {
    if x.is_zero() {
        return BigDecimal::zero();
    }
    if x.abs() > BigDecimal::one() {
        let half_pi = pi() / BigDecimal::from(2);
        let r = atan_rad(&work(&(BigDecimal::one() / x)));
        return if x.is_positive() {
            work(&(half_pi - r))
        } else {
            work(&(-half_pi - r))
        };
    }
    let mut y = x.clone();
    for _ in 0..2 {
        let root = work(&((BigDecimal::one() + y.square()).sqrt().expect("positive")));
        y = work(&(&y / (BigDecimal::one() + root)));
    }
    // atan y = y − y³/3 + y⁵/5 − …
    let y2 = work(&y.square());
    let eps = epsilon();
    let mut sum = y.clone();
    let mut power = y;
    for i in (3u32..).step_by(2) {
        power = work(&(-(&power * &y2)));
        let term = work(&(&power / BigDecimal::from(i)));
        if term.abs() < eps {
            break;
        }
        sum += term;
    }
    work(&(sum * BigDecimal::from(4)))
}

/// asin in degrees, |x| ≤ 1.
///
/// # Errors
///
/// `Undefined` when `|x|` is above 1.
///
/// # Panics
///
/// Never in practice: each `expect` is on a constant or on a square root of a positive number.
pub fn asin_deg(x: &BigDecimal) -> Result<BigDecimal, CalcError> {
    if x.abs() > BigDecimal::one() {
        return Err(CalcError::Undefined);
    }
    if x.abs() == BigDecimal::one() {
        return Ok(BigDecimal::from(90) * BigDecimal::from(if x.is_negative() { -1 } else { 1 }));
    }
    let d = work(&((BigDecimal::one() - x.square()).sqrt().expect("positive")));
    Ok(atan_deg(&work(&(x / d))))
}

/// acos in degrees, |x| ≤ 1.
///
/// # Errors
///
/// `Undefined` when `|x|` is above 1.
pub fn acos_deg(x: &BigDecimal) -> Result<BigDecimal, CalcError> {
    Ok(BigDecimal::from(90) - asin_deg(x)?)
}

/// atan2(y, x) in degrees, in (−180, 180].
///
/// # Errors
///
/// Never in practice: every input has a result.
pub fn atan2_deg(y: &BigDecimal, x: &BigDecimal) -> Result<BigDecimal, CalcError> {
    if x.is_zero() {
        return match y.sign() {
            bigdecimal::num_bigint::Sign::Plus => Ok(BigDecimal::from(90)),
            bigdecimal::num_bigint::Sign::Minus => Ok(BigDecimal::from(-90)),
            bigdecimal::num_bigint::Sign::NoSign => Ok(BigDecimal::zero()),
        };
    }
    let a = atan_deg(&work(&(y / x)));
    Ok(if x.is_positive() {
        a
    } else if y.is_negative() {
        a - BigDecimal::from(180)
    } else {
        a + BigDecimal::from(180)
    })
}
