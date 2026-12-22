//! Unit conversion (`QCalc` `UnitConverter.ts`).

use std::str::FromStr;

use bigdecimal::{BigDecimal, Zero};

use crate::CalcError;

mod table;
pub use table::CATEGORIES;

/// How a unit relates to its category's base unit.
#[derive(Debug)]
pub enum Scale {
    /// One of this unit is this many base units.
    Linear(&'static str),
    /// `unit = base × a + b` (temperatures; the base is °C).
    Affine(&'static str, &'static str),
}

#[derive(Debug)]
pub struct Unit {
    pub id: &'static str,
    pub desc: &'static str,
    pub scale: Scale,
}

#[derive(Debug)]
pub struct Category {
    /// `QCalc`'s key, e.g. `length`, `electricCharge`.
    pub id: &'static str,
    pub name: &'static str,
    pub units: &'static [Unit],
}

#[must_use]
pub fn category(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.id == id)
}

impl Category {
    #[must_use]
    pub fn unit(&self, id: &str) -> Option<&'static Unit> {
        self.units.iter().find(|u| u.id == id)
    }

    /// `QCalc`'s defaults: the first unit, then the second.
    #[must_use]
    pub fn default_units(&self) -> (&'static str, &'static str) {
        (
            self.units[0].id,
            self.units.get(1).unwrap_or(&self.units[0]).id,
        )
    }
}

fn lit(s: &str) -> BigDecimal {
    BigDecimal::from_str(s).expect("valid unit literal")
}

impl Unit {
    fn to_base(&self, x: &BigDecimal) -> BigDecimal {
        match self.scale {
            Scale::Linear(f) => x * lit(f),
            Scale::Affine(a, b) => (x - lit(b)) / lit(a),
        }
    }

    fn base_to_unit(&self, x: &BigDecimal) -> Result<BigDecimal, CalcError> {
        Ok(match self.scale {
            Scale::Linear(f) => {
                let f = lit(f);
                if f.is_zero() {
                    return Err(CalcError::DivideByZero);
                }
                x / f
            }
            Scale::Affine(a, b) => x * lit(a) + lit(b),
        })
    }
}

/// Convert `x` between two units of a category. The caller rounds to 64
/// digits like any other result.
///
/// # Errors
///
/// `Undefined` for an unknown category or unit, `DivideByZero` for a unit with a zero factor, or the error of the arithmetic.
pub fn convert(
    category: &str,
    from: &str,
    to: &str,
    x: &BigDecimal,
) -> Result<BigDecimal, CalcError> {
    let c = self::category(category).ok_or(CalcError::Undefined)?;
    let (f, t) = (
        c.unit(from).ok_or(CalcError::Undefined)?,
        c.unit(to).ok_or(CalcError::Undefined)?,
    );
    if from == to {
        return Ok(x.clone());
    }
    t.base_to_unit(&f.to_base(x))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookupError {
    UnknownCategory(String),
    UnknownUnit(String),
    IncompatibleUnits {
        from: String,
        to: String,
    },
    AmbiguousCategory {
        from: String,
        to: String,
        categories: Vec<&'static str>,
    },
}

impl std::fmt::Display for LookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LookupError::UnknownCategory(c) => write!(f, "Unknown unit category: {c}"),
            LookupError::UnknownUnit(u) => write!(f, "Unknown unit: {u}"),
            LookupError::IncompatibleUnits { from, to } => {
                write!(f, "No unit category contains both '{from}' and '{to}'")
            }
            LookupError::AmbiguousCategory {
                from,
                to,
                categories,
            } => {
                write!(
                    f,
                    "Ambiguous units '{from}' -> '{to}' (matches categories: {}; pass --category)",
                    categories.join(", ")
                )
            }
        }
    }
}

impl std::error::Error for LookupError {}

/// ASCII-friendly aliases for units containing Unicode symbols (° μ ² ³).
fn ascii_alias(s: &str) -> Option<&'static str> {
    Some(match s {
        "um" => "μm",
        "us" => "μs",
        "uC" => "μC",
        "urad" => "μrad",
        "mm2" => "mm²",
        "cm2" => "cm²",
        "m2" => "m²",
        "km2" => "km²",
        "in2" => "in²",
        "ft2" => "ft²",
        "yd2" => "yd²",
        "mi2" => "mi²",
        "cd/m2" => "cd/m²",
        "mm3" => "mm³",
        "cm3" => "cm³",
        "m3" => "m³",
        "km3" => "km³",
        "in3" => "in³",
        "ft3" => "ft³",
        "yd3" => "yd³",
        "mi3" => "mi³",
        "C" | "degC" => "°C",
        "F" | "degF" => "°F",
        "R" | "degR" => "°R",
        "De" | "degDe" => "°De",
        "N" | "degN" => "°N",
        "Ro" | "degRo" => "°Rø",
        "Re" | "degRe" => "°Ré",
        _ => return None,
    })
}

fn find_unit_exact(c: &'static Category, query: &str) -> Option<&'static Unit> {
    c.unit(query)
}

fn find_unit_alias(c: &'static Category, query: &str) -> Option<&'static Unit> {
    c.unit(query)
        .or_else(|| ascii_alias(query).and_then(|a| c.unit(a)))
}

fn find_unit_ci(c: &'static Category, query: &str) -> Option<&'static Unit> {
    find_unit_alias(c, query).or_else(|| {
        let q = query.to_lowercase();
        let mut matches = c.units.iter().filter(|u| {
            u.id.to_lowercase() == q
                || ascii_alias(query).is_some_and(|a| u.id.eq_ignore_ascii_case(a))
                || u.desc.to_lowercase() == q
        });
        let first = matches.next()?;
        matches.next().is_none().then_some(first)
    })
}

/// Find a category by id or English name (case-insensitive).
#[must_use]
pub fn find_category(query: &str) -> Option<&'static Category> {
    category(query).or_else(|| {
        CATEGORIES
            .iter()
            .find(|c| c.id.eq_ignore_ascii_case(query) || c.name.eq_ignore_ascii_case(query))
    })
}

/// Resolve `(from, to)` into a matching `(Category, Unit, Unit)`, preferring
/// exact case-sensitive matches, then ASCII symbol aliases (`C` -> `°C`,
/// `m2` -> `m²`), then unique case-insensitive matches.
///
/// # Errors
///
/// `LookupError` when the category or a unit is unknown, the units are of different categories, or the category is ambiguous.
pub fn resolve_pair(
    category_hint: Option<&str>,
    from: &str,
    to: &str,
) -> Result<(&'static Category, &'static Unit, &'static Unit), LookupError> {
    type Matcher = fn(&'static Category, &str) -> Option<&'static Unit>;
    if let Some(cat_q) = category_hint {
        let c = find_category(cat_q).ok_or_else(|| LookupError::UnknownCategory(cat_q.into()))?;
        let f = find_unit_ci(c, from).ok_or_else(|| LookupError::UnknownUnit(from.into()))?;
        let t = find_unit_ci(c, to).ok_or_else(|| LookupError::UnknownUnit(to.into()))?;
        return Ok((c, f, t));
    }

    for matcher in [
        find_unit_exact as Matcher,
        find_unit_alias as Matcher,
        find_unit_ci as Matcher,
    ] {
        let hits: Vec<(&'static Category, &'static Unit, &'static Unit)> = CATEGORIES
            .iter()
            .filter_map(|c| Some((c, matcher(c, from)?, matcher(c, to)?)))
            .collect();
        match hits.len() {
            1 => return Ok(hits[0]),
            n if n > 1 => {
                return Err(LookupError::AmbiguousCategory {
                    from: from.into(),
                    to: to.into(),
                    categories: hits.into_iter().map(|(c, _, _)| c.id).collect(),
                });
            }
            _ => {}
        }
    }

    let known = |q: &str| CATEGORIES.iter().any(|c| find_unit_ci(c, q).is_some());
    if !known(from) {
        return Err(LookupError::UnknownUnit(from.into()));
    }
    if !known(to) {
        return Err(LookupError::UnknownUnit(to.into()));
    }
    Err(LookupError::IncompatibleUnits {
        from: from.into(),
        to: to.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_from_qcalc_tests() {
        for (category, from, to, x, want) in [
            ("length", "in", "cm", "1", "2.54"),
            ("temp", "°C", "°F", "100", "212"),
            ("temp", "°C", "°De", "100", "0"),
            ("temp", "°C", "K", "0", "273.15"),
            ("temp", "°F", "°Ré", "212", "80"),
            ("data", "B", "b", "1", "8"),
        ] {
            let r = convert(category, from, to, &lit(x)).unwrap();
            let shown = crate::format::NumberFormat::default().number(&r.to_string());
            assert_eq!(shown, want, "{x} {from} to {to}");
        }
    }

    #[test]
    fn resolve_pair_exact_alias_and_ambiguity() {
        for (from, to, category, units) in [
            // No degree sign needed.
            ("C", "F", "temp", ("°C", "°F")),
            // Minutes or meters, by the other unit.
            ("m", "km", "length", ("m", "km")),
            // Bytes and bits.
            ("MB", "B", "data", ("MB", "B")),
            ("Mb", "b", "data", ("Mb", "b")),
        ] {
            let (c, f, t) = resolve_pair(None, from, to).unwrap();
            assert_eq!((c.id, (f.id, t.id)), (category, units));
        }
        let r = resolve_pair(None, "m", "m");
        assert!(matches!(r, Err(LookupError::AmbiguousCategory { .. })));
        let r = resolve_pair(None, "km", "kg");
        assert!(matches!(r, Err(LookupError::IncompatibleUnits { .. })));
    }
}
