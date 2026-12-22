//! Formula mode (`QCalc` `formulaStore.ts`, `FormulaMath.ts`): an
//! expression parser over 64-digit decimals, and the key-by-key expression
//! builder (`append`, `wrapLastToken`, `canAppend`).
//!
//! `QCalc` evaluated with mathjs. Glasslet supports what `QCalc`'s help lists:
//! `+ − * / ^ %` (`%` between numbers is the remainder, after one it is
//! percent), `!`, parentheses, implicit multiplication (`2pi`, `2(3)`),
//! `@` (the current number), `$` (memory), constants `pi e phi tau`,
//! `deg`/`rad` after a number, and the functions in [`FUNCTIONS`].
//! Angles are degrees, as in `QCalc`.

use glasslet_num::to_int;
use std::str::FromStr;

use bigdecimal::{BigDecimal, RoundingMode, Signed, Zero};

use crate::{CalcError, math, round};

/// Function names with argument counts (min, max), for the help list too.
pub const FUNCTIONS: &[(&str, usize, usize, &str)] = &[
    ("sqrt", 1, 1, "square root"),
    ("cbrt", 1, 1, "cube root"),
    ("nthRoot", 2, 2, "nthRoot(x, n): n-th root"),
    ("abs", 1, 1, "absolute value"),
    ("ceil", 1, 1, "round up"),
    ("floor", 1, 1, "round down"),
    ("round", 1, 2, "round(x, n): round to n places"),
    ("exp", 1, 1, "e to the power"),
    ("log", 1, 2, "log(x): natural log; log(x, base)"),
    ("ln", 1, 1, "natural log"),
    ("log10", 1, 1, "log base 10"),
    ("log2", 1, 1, "log base 2"),
    ("factorial", 1, 1, "n!"),
    ("gcd", 2, 16, "greatest common divisor"),
    ("lcm", 2, 16, "least common multiple"),
    ("max", 1, 64, "largest"),
    ("min", 1, 64, "smallest"),
    ("mod", 2, 2, "mod(a, b): remainder"),
    ("pow", 2, 2, "pow(a, b): power"),
    ("sin", 1, 1, "sine, degrees"),
    ("cos", 1, 1, "cosine, degrees"),
    ("tan", 1, 1, "tangent, degrees"),
    ("asin", 1, 1, "arcsine, degrees"),
    ("acos", 1, 1, "arccosine, degrees"),
    ("atan", 1, 1, "arctangent, degrees"),
    ("atan2", 2, 2, "atan2(y, x), degrees"),
];

pub const CONSTANTS: &[(&str, &str)] = &[
    ("pi", "π = 3.14159…"),
    ("e", "e = 2.71828…"),
    ("phi", "φ = 1.61803…"),
    ("tau", "τ = 2π"),
    ("@", "the current number"),
    ("$", "the memory"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormulaError {
    Syntax,
    /// Parentheses do not match.
    Paren,
    UnknownSymbol(String),
    Calc(CalcError),
}

impl std::fmt::Display for FormulaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FormulaError::Syntax => f.write_str("Check the formula"),
            FormulaError::Paren => f.write_str("Parentheses do not match"),
            FormulaError::UnknownSymbol(s) => write!(f, "Unknown name: {s}"),
            FormulaError::Calc(e) => e.fmt(f),
        }
    }
}

impl From<CalcError> for FormulaError {
    fn from(e: CalcError) -> Self {
        FormulaError::Calc(e)
    }
}

type R<T> = Result<T, FormulaError>;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(BigDecimal),
    Ident(String),
    Op(char),
}

fn lex(src: &str) -> R<Vec<Tok>> {
    let mut out = Vec::new();
    let cs: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && cs.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.') {
                i += 1;
            }
            // 1e5, 2.5E-3
            if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') {
                let mut j = i + 1;
                if j < cs.len() && (cs[j] == '+' || cs[j] == '-') {
                    j += 1;
                }
                if j < cs.len() && cs[j].is_ascii_digit() {
                    while j < cs.len() && cs[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            let text: String = cs[start..i].iter().collect();
            if text.matches('.').count() > 1 {
                return Err(FormulaError::Syntax);
            }
            out.push(Tok::Num(
                BigDecimal::from_str(&text).map_err(|_| FormulaError::Syntax)?,
            ));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(cs[start..i].iter().collect()));
        } else if "+-*/^%!(),@$×÷−π".contains(c) {
            out.push(match c {
                '×' => Tok::Op('*'),
                '÷' => Tok::Op('/'),
                '−' => Tok::Op('-'),
                'π' => Tok::Ident("pi".into()),
                c => Tok::Op(c),
            });
            i += 1;
        } else {
            return Err(FormulaError::Syntax);
        }
    }
    Ok(out)
}

/// Values for `@` and `$`.
pub struct Scope<'a> {
    pub current: &'a BigDecimal,
    pub memory: Option<&'a BigDecimal>,
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    scope: &'a Scope<'a>,
}

fn w(n: &BigDecimal) -> R<BigDecimal> {
    // Keep intermediate values bounded like every other result.
    let n = round(n);
    let (int, scale) = n.as_bigint_and_exponent();
    let mag = to_int::<i64>(int.magnitude().to_string().len()) - 1 - scale;
    if !n.is_zero() && mag > crate::MAX_EXPONENT {
        return Err(CalcError::Overflow.into());
    }
    Ok(n)
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::Op(c)) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> R<BigDecimal> {
        let mut v = self.term()?;
        loop {
            if self.eat('+') {
                v = w(&(v + self.term()?))?;
            } else if self.eat('-') {
                v = w(&(v - self.term()?))?;
            } else {
                return Ok(v);
            }
        }
    }

    /// Whether the next token can start an operand (for implicit `×`).
    fn starts_operand(&self) -> bool {
        matches!(
            self.peek(),
            Some(Tok::Ident(_) | Tok::Num(_) | Tok::Op('(' | '@' | '$'))
        )
    }

    fn term(&mut self) -> R<BigDecimal> {
        let mut v = self.unary()?;
        loop {
            if self.eat('*') {
                v = w(&(v * self.unary()?))?;
            } else if self.eat('/') {
                let d = self.unary()?;
                if d.is_zero() {
                    return Err(CalcError::DivideByZero.into());
                }
                v = w(&(v / d))?;
            } else if self.peek() == Some(&Tok::Op('%')) && self.next_is_operand(1) {
                self.pos += 1;
                v = w(&(math::rem(&v, &self.unary()?)?))?;
            } else if self.starts_operand() && !matches!(self.peek(), Some(Tok::Num(_))) {
                v = w(&(v * self.power()?))?;
            } else {
                return Ok(v);
            }
        }
    }

    fn next_is_operand(&self, ahead: usize) -> bool {
        matches!(
            self.toks.get(self.pos + ahead),
            Some(Tok::Ident(_) | Tok::Num(_) | Tok::Op('(' | '@' | '$' | '-' | '+'))
        )
    }

    fn unary(&mut self) -> R<BigDecimal> {
        if self.eat('-') {
            return Ok(-self.unary()?);
        }
        if self.eat('+') {
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> R<BigDecimal> {
        let base = self.postfix()?;
        if self.eat('^') {
            let exp = self.unary()?;
            return w(&(math::pow(&base, &exp)?));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> R<BigDecimal> {
        let mut v = self.primary()?;
        loop {
            if self.eat('!') {
                v = math::factorial(&v)?;
            } else if self.peek() == Some(&Tok::Op('%')) && !self.next_is_operand(1) {
                self.pos += 1;
                v = w(&(v / BigDecimal::from(100)))?;
            } else if let Some(Tok::Ident(u)) = self.peek() {
                match u.as_str() {
                    "deg" => self.pos += 1,
                    "rad" => {
                        self.pos += 1;
                        v = w(&(v * BigDecimal::from(180) / math::constant(math::Constant::Pi)))?;
                    }
                    _ => return Ok(v),
                }
            } else {
                return Ok(v);
            }
        }
    }

    fn primary(&mut self) -> R<BigDecimal> {
        let tok = self
            .toks
            .get(self.pos)
            .cloned()
            .ok_or(FormulaError::Syntax)?;
        self.pos += 1;
        match tok {
            Tok::Num(n) => Ok(n),
            Tok::Op('(') => {
                let v = self.expr()?;
                if !self.eat(')') {
                    return Err(FormulaError::Paren);
                }
                Ok(v)
            }
            Tok::Op(')') => Err(FormulaError::Paren),
            Tok::Op('@') => Ok(self.scope.current.clone()),
            Tok::Op('$') => self
                .scope
                .memory
                .cloned()
                .ok_or(FormulaError::Calc(CalcError::NoMemory)),
            Tok::Op(_) => Err(FormulaError::Syntax),
            Tok::Ident(name) => {
                if self.eat('(') {
                    let mut args = Vec::new();
                    if !self.eat(')') {
                        loop {
                            args.push(self.expr()?);
                            if self.eat(')') {
                                break;
                            }
                            if !self.eat(',') {
                                return Err(if self.peek().is_none() {
                                    FormulaError::Paren
                                } else {
                                    FormulaError::Syntax
                                });
                            }
                        }
                    }
                    return call(&name, &args);
                }
                constant(&name)
            }
        }
    }
}

fn constant(name: &str) -> R<BigDecimal> {
    use math::Constant as C;
    Ok(match name {
        "pi" | "PI" => math::constant(C::Pi),
        "e" | "E" => math::constant(C::E),
        "phi" => math::constant(C::Phi),
        "tau" => math::constant(C::Pi) * BigDecimal::from(2),
        _ => return Err(FormulaError::UnknownSymbol(name.into())),
    })
}

fn int_arg(n: &BigDecimal) -> R<BigDecimal> {
    if n.is_integer() {
        Ok(n.abs())
    } else {
        Err(CalcError::Undefined.into())
    }
}

fn gcd(a: BigDecimal, b: BigDecimal) -> BigDecimal {
    let (mut a, mut b) = (a, b);
    while !b.is_zero() {
        let r = &a % &b;
        a = b;
        b = r;
    }
    a
}

fn call(name: &str, args: &[BigDecimal]) -> R<BigDecimal> {
    let Some(&(_, min, max, _)) = FUNCTIONS.iter().find(|f| f.0 == name) else {
        return Err(FormulaError::UnknownSymbol(name.into()));
    };
    if args.len() < min || args.len() > max {
        return Err(FormulaError::Syntax);
    }
    let x = &args[0];
    let ln = |v: &BigDecimal| math::ln(v).map_err(FormulaError::from);
    let v = match name {
        "sqrt" => {
            if x.is_negative() {
                return Err(CalcError::NegativeRoot.into());
            }
            x.sqrt().unwrap_or_default()
        }
        "cbrt" => math::root(x, &BigDecimal::from(3))?,
        "nthRoot" => math::root(x, &args[1])?,
        "abs" => x.abs(),
        "ceil" => x.with_scale_round(0, RoundingMode::Ceiling),
        "floor" => math::floor(x),
        "round" => {
            let places = args
                .get(1)
                .map(int_arg)
                .transpose()?
                .and_then(|p| p.to_string().parse::<i64>().ok())
                .unwrap_or(0);
            x.with_scale_round(places, RoundingMode::HalfUp)
        }
        "exp" => math::exp(x)?,
        "log" if args.len() == 2 => {
            let b = ln(&args[1])?;
            if b.is_zero() {
                return Err(CalcError::DivideByZero.into());
            }
            ln(x)? / b
        }
        "log" | "ln" => ln(x)?,
        "log10" => ln(x)? / math::constant(math::Constant::Ln10),
        "log2" => ln(x)? / math::constant(math::Constant::Ln2),
        "factorial" => math::factorial(x)?,
        "gcd" => {
            let mut g = int_arg(x)?;
            for v in &args[1..] {
                g = gcd(g, int_arg(v)?);
            }
            g
        }
        "lcm" => {
            let mut l = int_arg(x)?;
            for v in &args[1..] {
                let v = int_arg(v)?;
                if l.is_zero() || v.is_zero() {
                    l = BigDecimal::zero();
                } else {
                    let g = gcd(l.clone(), v.clone());
                    l = w(&(&l / g * v))?;
                }
            }
            l
        }
        "max" => args.iter().max().cloned().unwrap_or_default(),
        "min" => args.iter().min().cloned().unwrap_or_default(),
        "mod" => math::rem(x, &args[1])?,
        "pow" => math::pow(x, &args[1])?,
        "sin" => math::sin_deg(x),
        "cos" => math::cos_deg(x),
        "tan" => math::tan_deg(x)?,
        "asin" => math::asin_deg(x)?,
        "acos" => math::acos_deg(x)?,
        "atan" => math::atan_deg(x),
        "atan2" => math::atan2_deg(x, &args[1])?,
        _ => return Err(FormulaError::UnknownSymbol(name.into())),
    };
    w(&v)
}

/// Evaluate a formula. The result is rounded to 64 digits.
///
/// # Errors
///
/// `Syntax` or `Paren` for a malformed formula, `UnknownSymbol` for an unbound name, `Calc` for an arithmetic error.
pub fn evaluate(src: &str, scope: &Scope) -> R<BigDecimal> {
    let toks = lex(src)?;
    if toks.is_empty() {
        return Err(FormulaError::Syntax);
    }
    let depth = toks.iter().fold(0i32, |d, t| match t {
        Tok::Op('(') => d + 1,
        Tok::Op(')') => d - 1,
        _ => d,
    });
    if depth != 0 {
        return Err(FormulaError::Paren);
    }
    let mut p = Parser {
        toks,
        pos: 0,
        scope,
    };
    let v = p.expr()?;
    if p.pos != p.toks.len() {
        return Err(if p.peek() == Some(&Tok::Op(')')) {
            FormulaError::Paren
        } else {
            FormulaError::Syntax
        });
    }
    w(&v)
}

// ---- the expression builder (key by key) --------------------------------

fn is_op(c: char) -> bool {
    "+-*/^%".contains(c)
}

/// `QCalc` `canAppend`: whether `s` may follow the expression.
#[must_use]
pub fn can_append(expr: &str, s: &str) -> bool {
    let expr = expr.trim_end();
    let first = s.chars().next().unwrap_or(' ');
    let is_digit = first.is_ascii_digit();
    let is_operator = s.len() == 1 && is_op(first);
    let is_open = s == "(" || (first.is_ascii_alphabetic() && s.ends_with('('));
    let is_close = s == ")";
    let is_decimal = s == ".";
    let is_placeholder = s == "@" || s == "$";
    let is_constant =
        (first.is_ascii_alphabetic() || first == '@' || first == '$') && !s.ends_with('(');
    let Some(last) = expr.chars().last() else {
        return !is_close && !is_decimal;
    };
    if is_placeholder && (last.is_ascii_alphanumeric() || ".@$)".contains(last)) {
        return false;
    }
    let depth = to_int::<i64>(expr.matches('(').count()) - to_int::<i64>(expr.matches(')').count());
    if last == '@' || last == '$' {
        if is_digit || is_decimal || is_placeholder {
            return false;
        }
        return is_operator || (is_close && depth > 0);
    }
    if last.is_ascii_digit() {
        if is_digit {
            return true;
        }
        if is_decimal {
            let token: String = expr
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            return !token.contains('.');
        }
        return is_operator || (is_close && depth > 0);
    }
    if last == '.' {
        return is_digit;
    }
    if last.is_ascii_alphabetic() {
        return is_operator || (is_close && depth > 0);
    }
    if is_op(last) {
        if is_close || is_decimal {
            return false;
        }
        return is_digit || is_constant || is_open || s == "-";
    }
    if last == '(' {
        return is_digit || is_constant || is_open || s == "-";
    }
    if last == ')' {
        return is_operator || (is_close && depth > 0);
    }
    true
}

/// `QCalc` `append`: an operator first puts `@` before it.
pub fn append(expr: &mut String, s: &str) {
    if expr.is_empty() && s.starts_with(['+', '-', '*', '/', '^', '%']) {
        *expr = format!("@{s}");
    } else if can_append(expr, s) {
        expr.push_str(s);
    }
}

/// Where the last token starts (`QCalc` `_findWrapStart`): after the last
/// top-level `+`/`−`, else 0.
fn wrap_start(expr: &str) -> usize {
    let mut depth = 0;
    for (i, c) in expr.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => depth -= 1,
            '+' | '-' if depth == 0 && i > 0 => return i + 1,
            _ => {}
        }
    }
    0
}

/// `QCalc` `wrapLastToken`: `(x)^2`, `sqrt(x)`… around the last token, or
/// around `@` when the expression is empty.
pub fn wrap_last(expr: &mut String, f: impl Fn(&str) -> String) {
    let e = expr.trim_end().to_string();
    if e.is_empty() {
        *expr = f("@");
        return;
    }
    if e.ends_with(['+', '-', '*', '/', '^', '%', ',', '(']) {
        return;
    }
    let start = wrap_start(&e);
    *expr = format!("{}{}", &e[..start], f(e[start..].trim()));
}

/// The value a placeholder stands for, as written into a record.
#[must_use]
pub fn resolve(expr: &str, scope: &Scope) -> String {
    let plain = |n: &BigDecimal| {
        if n.is_zero() {
            "0".to_string()
        } else {
            n.normalized().to_plain_string()
        }
    };
    let mut out = expr.replace('@', &plain(scope.current));
    if let Some(m) = scope.memory {
        out = out.replace('$', &plain(m));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(s: &str) -> String {
        let cur = BigDecimal::from(5);
        let mem = BigDecimal::from(7);
        let r = evaluate(
            s,
            &Scope {
                current: &cur,
                memory: Some(&mem),
            },
        )
        .unwrap();
        crate::format::NumberFormat {
            use_grouping: false,
            ..Default::default()
        }
        .number(&r.to_string())
    }

    fn err(s: &str) -> FormulaError {
        let cur = BigDecimal::from(1);
        evaluate(
            s,
            &Scope {
                current: &cur,
                memory: None,
            },
        )
        .unwrap_err()
    }

    #[test]
    fn qcalc_formula_tests() {
        assert_eq!(ev("sin(90)"), "1");
        assert_eq!(ev("cos(0)"), "1");
        assert_eq!(ev("cos(90)"), "0");
        assert_eq!(ev("tan(45)"), "1");
        assert_eq!(ev("sin(30)+cos(60)"), "1");
        assert_eq!(ev("asin(1)"), "90");
        assert_eq!(ev("acos(0)"), "90");
        assert_eq!(ev("atan(1)"), "45");
        assert_eq!(ev("atan2(1,1)"), "45");
        assert_eq!(ev("atan2(-1,-1)"), "-135");
        assert_eq!(ev("2+3*4"), "14");
        assert_eq!(ev("sqrt(16)"), "4");
        assert_eq!(err("sin("), FormulaError::Paren);
        assert_eq!(err("(1+2"), FormulaError::Paren);
        assert_eq!(err("1+2)"), FormulaError::Paren);
        assert_eq!(err("x+1"), FormulaError::UnknownSymbol("x".into()));
        assert_eq!(err("$+1"), FormulaError::Calc(CalcError::NoMemory));
        assert_eq!(err("1++"), FormulaError::Syntax);
        assert_eq!(err("1/0"), FormulaError::Calc(CalcError::DivideByZero));
    }

    #[test]
    fn syntax() {
        assert_eq!(ev("-2^2"), "-4");
        assert_eq!(ev("2^3^2"), "512");
        assert_eq!(ev("2pi"), ev("2*pi"));
        assert_eq!(ev("2(3+4)"), "14");
        assert_eq!(ev("(1+2)(3)"), "9");
        assert_eq!(ev("10 % 4"), "2");
        assert_eq!(ev("50%"), "0.5");
        assert_eq!(ev("200*10%"), "20");
        assert_eq!(ev("5!"), "120");
        assert_eq!(ev("@*2+$"), "17");
        assert_eq!(ev("1e3+1.5E-1"), "1000.15");
        assert_eq!(ev("sin((pi/2) rad)"), "1");
        assert_eq!(ev("sin(30 deg)"), "0.5");
        assert_eq!(ev("nthRoot(27,3)"), "3");
        assert_eq!(ev("log(1000, 10)"), "3");
        assert_eq!(ev("log10(1000)"), "3");
        assert_eq!(ev("log2(8)"), "3");
        assert_eq!(ev("ln(e)"), "1");
        assert_eq!(ev("gcd(12, 18)"), "6");
        assert_eq!(ev("lcm(4, 6)"), "12");
        assert_eq!(ev("max(1, 9, 3) - min(4, 2)"), "7");
        assert_eq!(ev("round(2.567, 2)"), "2.57");
        assert_eq!(ev("ceil(1.2) + floor(-1.2) + abs(-3)"), "3");
        assert_eq!(ev("3 × 4 ÷ 2 − 1"), "5");
    }

    #[test]
    fn builder() {
        let mut e = String::new();
        append(&mut e, "+");
        assert_eq!(e, "@+");
        append(&mut e, ")");
        assert_eq!(e, "@+");
        append(&mut e, "3");
        append(&mut e, ".");
        append(&mut e, "5");
        append(&mut e, ".");
        assert_eq!(e, "@+3.5");
        wrap_last(&mut e, |s| format!("sqrt({s})"));
        assert_eq!(e, "@+sqrt(3.5)");
        append(&mut e, "@");
        assert_eq!(e, "@+sqrt(3.5)");
        let mut e = String::new();
        wrap_last(&mut e, |s| format!("({s})^2"));
        assert_eq!(e, "(@)^2");
        let mut e = "2*(1+3)".to_string();
        wrap_last(&mut e, |s| format!("-({s})"));
        assert_eq!(e, "-(2*(1+3))");
        assert!(can_append("3*", "-"));
        assert!(!can_append("3*", ")"));
        assert!(can_append("(3", ")"));
        assert!(!can_append("3", ")"));
        assert!(can_append("", "sin("));
        assert!(!can_append("pi", "2"));
    }
}

/// The formula being built in formula mode, with `QCalc`'s ↑/↓ history.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Input {
    pub expr: String,
    /// The last evaluated formula, shown above the result.
    pub last: String,
    hist: Option<usize>,
    saved: String,
}

fn wrap_fn(name: &str) -> Option<fn(&str) -> String> {
    Some(match name {
        "sq" => |s| format!("({s})^2"),
        "sqrt" => |s| format!("sqrt({s})"),
        "neg" => |s| format!("-({s})"),
        "rec" => |s| format!("1/({s})"),
        "nroot" => |s| format!("nthRoot({s},"),
        "exp10" => |s| format!("10^({s})"),
        "fact" => |s| format!("factorial({s})"),
        "sin" => |s| format!("sin({s})"),
        "cos" => |s| format!("cos({s})"),
        "tan" => |s| format!("tan({s})"),
        "int" => |s| format!("floor({s})"),
        "frac" => |s| format!("({s} - floor({s}))"),
        _ => return None,
    })
}

impl Input {
    /// A formula key: `a:<text>` appends, `w:<name>` wraps the last token.
    /// Returns false for ids that are not formula keys.
    pub fn key(&mut self, id: &str) -> bool {
        let id = id.split('#').next().unwrap_or(id);
        if let Some(text) = id.strip_prefix("a:") {
            append(&mut self.expr, text);
        } else if let Some(f) = id.strip_prefix("w:").and_then(wrap_fn) {
            wrap_last(&mut self.expr, f);
        } else {
            return false;
        }
        self.hist = None;
        true
    }

    pub fn back(&mut self) {
        self.expr.pop();
    }

    pub fn clear(&mut self) {
        self.expr.clear();
        self.last.clear();
        self.hist = None;
    }

    /// Evaluate into the calculator, record it, and start a new formula.
    ///
    /// # Errors
    ///
    /// As the free function `evaluate`, with the scope taken from the calculator.
    pub fn evaluate(&mut self, calc: &mut crate::Calculator) -> Result<(), FormulaError> {
        let expr = self.expr.trim().to_string();
        if expr.is_empty() {
            return Ok(());
        }
        let current = calc.current_value().unwrap_or_default();
        let memory = calc
            .memory()
            .map(|m| BigDecimal::from_str(&m).unwrap_or_default());
        let scope = Scope {
            current: &current,
            memory: memory.as_ref(),
        };
        let value = evaluate(&expr, &scope)?;
        let resolved = resolve(&expr, &scope);
        calc.formula_result(&resolved, &value);
        self.last = resolved;
        self.expr.clear();
        self.hist = None;
        Ok(())
    }

    /// Check without evaluating into the calculator (`QCalc` `expressionError`).
    #[must_use]
    pub fn error(&self, calc: &crate::Calculator) -> Option<FormulaError> {
        let expr = self.expr.trim();
        if expr.is_empty() {
            return None;
        }
        let current = calc.current_value().unwrap_or_default();
        let memory = calc
            .memory()
            .map(|m| BigDecimal::from_str(&m).unwrap_or_default());
        evaluate(
            expr,
            &Scope {
                current: &current,
                memory: memory.as_ref(),
            },
        )
        .err()
    }

    fn history(calc: &crate::Calculator) -> Vec<String> {
        calc.records()
            .iter()
            .filter_map(|r| match &r.kind {
                crate::RecordKind::Formula(f) => Some(f.clone()),
                _ => None,
            })
            .collect()
    }

    /// ↑: older formulas from the history.
    pub fn history_up(&mut self, calc: &crate::Calculator) {
        let h = Self::history(calc);
        let next = self.hist.map_or(0, |i| i + 1);
        if next < h.len() {
            if self.hist.is_none() {
                self.saved = self.expr.clone();
            }
            self.hist = Some(next);
            self.expr.clone_from(&h[next]);
        }
    }

    /// ↓: newer, then back to what was being typed.
    pub fn history_down(&mut self, calc: &crate::Calculator) {
        match self.hist {
            None => {}
            Some(0) => {
                self.hist = None;
                self.expr = std::mem::take(&mut self.saved);
            }
            Some(i) => {
                self.hist = Some(i - 1);
                self.expr.clone_from(&Self::history(calc)[i - 1]);
            }
        }
    }

    /// The editor changed the text directly.
    pub fn set(&mut self, text: &str) {
        self.expr = text.to_string();
        self.hist = None;
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;
    use crate::Calculator;

    #[test]
    fn evaluate_records_and_history() {
        let mut c = Calculator::new();
        c.paste("4");
        let mut f = Input::default();
        for k in ["w:sqrt", "a:+", "a:1", "a:0"] {
            f.key(k);
        }
        assert_eq!(f.expr, "sqrt(@)+10");
        f.evaluate(&mut c).unwrap();
        assert_eq!(c.current_number(), "12");
        assert_eq!(f.last, "sqrt(4)+10");
        assert_eq!(c.records()[0].expression(), "sqrt(4)+10");
        f.key("a:%#mod");
        assert_eq!(f.expr, "@%");
        f.set("2^10");
        f.evaluate(&mut c).unwrap();
        assert_eq!(c.current_number(), "1024");
        f.set("1+");
        f.history_up(&c);
        assert_eq!(f.expr, "2^10");
        f.history_up(&c);
        assert_eq!(f.expr, "sqrt(4)+10");
        f.history_up(&c);
        assert_eq!(f.expr, "sqrt(4)+10");
        f.history_down(&c);
        f.history_down(&c);
        assert_eq!(f.expr, "1+");
        f.set("(1+2");
        assert_eq!(f.error(&c), Some(FormulaError::Paren));
        assert_eq!(f.evaluate(&mut c), Err(FormulaError::Paren));
        assert_eq!(f.expr, "(1+2");
    }
}
