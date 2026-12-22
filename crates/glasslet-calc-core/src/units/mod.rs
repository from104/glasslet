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
    fn to_base(&self, x: &BigDecimal) -> Result<BigDecimal, CalcError> {
        Ok(match self.scale {
            Scale::Linear(f) => x * lit(f),
            Scale::Affine(a, b) => (x - lit(b)) / lit(a),
        })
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
    t.base_to_unit(&f.to_base(x)?)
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
    if let Some(cat_q) = category_hint {
        let c = find_category(cat_q).ok_or_else(|| LookupError::UnknownCategory(cat_q.into()))?;
        let f = find_unit_ci(c, from).ok_or_else(|| LookupError::UnknownUnit(from.into()))?;
        let t = find_unit_ci(c, to).ok_or_else(|| LookupError::UnknownUnit(to.into()))?;
        return Ok((c, f, t));
    }

    type Matcher = fn(&'static Category, &str) -> Option<&'static Unit>;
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

    fn conv(c: &str, from: &str, to: &str, x: &str) -> String {
        let r = convert(c, from, to, &lit(x)).unwrap();
        crate::format::NumberFormat {
            use_grouping: false,
            ..Default::default()
        }
        .number(&r.to_string())
    }

    #[test]
    fn table_matches_qcalc() {
        assert_eq!(CATEGORIES.len(), 16);
        assert_eq!(CATEGORIES.iter().map(|c| c.units.len()).sum::<usize>(), 175);
        let len = category("length").unwrap();
        assert!(len.unit("m").is_some() && len.unit("km").is_some() && len.unit("cm").is_some());
        assert_eq!(len.unit("km").unwrap().desc, "Kilometer");
        assert_eq!(len.default_units(), ("pm", "nm"));
        assert!(category("invalid").is_none());
        for c in CATEGORIES {
            for (i, u) in c.units.iter().enumerate() {
                assert!(
                    c.units[i + 1..].iter().all(|v| v.id != u.id),
                    "{} {}",
                    c.id,
                    u.id
                );
                if let Scale::Linear(f) = u.scale {
                    assert!(!lit(f).is_zero(), "{} {}", c.id, u.id);
                }
            }
        }
    }

    #[test]
    fn conversions_from_qcalc_tests() {
        assert_eq!(conv("length", "km", "m", "1"), "1000");
        assert_eq!(conv("length", "m", "km", "1000"), "1");
        assert_eq!(conv("length", "m", "cm", "1"), "100");
        assert_eq!(conv("length", "cm", "m", "100"), "1");
        assert_eq!(conv("weight", "kg", "g", "1"), "1000");
        assert_eq!(conv("weight", "g", "kg", "1000"), "1");
        assert_eq!(conv("temp", "°C", "°F", "0"), "32");
        assert_eq!(conv("temp", "°C", "°F", "100"), "212");
        assert_eq!(conv("temp", "°F", "°C", "32"), "0");
        assert_eq!(conv("temp", "°C", "K", "0"), "273.15");
        assert_eq!(conv("temp", "K", "°C", "273.15"), "0");
        assert_eq!(conv("length", "m", "m", "42"), "42");
        assert_eq!(conv("temp", "°C", "°De", "100"), "0");
        assert_eq!(conv("temp", "°F", "°Ré", "212"), "80");
        assert_eq!(conv("length", "in", "cm", "1"), "2.54");
        assert!(convert("length", "m", "zz", &lit("1")).is_err());
    }

    #[test]
    fn resolve_pair_exact_alias_and_ambiguity() {
        let (c, f, t) = resolve_pair(None, "km", "mi").unwrap();
        assert_eq!((c.id, f.id, t.id), ("length", "km", "mi"));
        // Temperature ASCII aliases work without needing the degree symbol.
        let (c, f, t) = resolve_pair(None, "C", "F").unwrap();
        assert_eq!((c.id, f.id, t.id), ("temp", "°C", "°F"));
        // Electric charge exact match wins for C -> mAh.
        let (c, f, t) = resolve_pair(None, "C", "mAh").unwrap();
        assert_eq!((c.id, f.id, t.id), ("electricCharge", "C", "mAh"));
        // Case sensitivity preserves MB (Byte) vs Mb (bit).
        let (c, f, t) = resolve_pair(None, "MB", "B").unwrap();
        assert_eq!((c.id, f.id, t.id), ("data", "MB", "B"));
        let (c, f, t) = resolve_pair(None, "Mb", "b").unwrap();
        assert_eq!((c.id, f.id, t.id), ("data", "Mb", "b"));
        // Disambiguates m by partner unit.
        assert_eq!(resolve_pair(None, "m", "s").unwrap().0.id, "time");
        assert_eq!(resolve_pair(None, "m", "km").unwrap().0.id, "length");
        // m -> m is ambiguous without --category, resolved with it.
        assert!(matches!(
            resolve_pair(None, "m", "m"),
            Err(LookupError::AmbiguousCategory { .. })
        ));
        assert_eq!(
            resolve_pair(Some("length"), "m", "m").unwrap().0.id,
            "length"
        );
        // Cross-category fails cleanly.
        assert!(matches!(
            resolve_pair(None, "km", "kg"),
            Err(LookupError::IncompatibleUnits { .. })
        ));
    }
}
