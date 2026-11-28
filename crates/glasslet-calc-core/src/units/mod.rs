//! Unit conversion (QCalc `UnitConverter.ts`).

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
    /// QCalc's key, e.g. `length`, `electricCharge`.
    pub id: &'static str,
    pub name: &'static str,
    pub units: &'static [Unit],
}

pub fn category(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.id == id)
}

impl Category {
    pub fn unit(&self, id: &str) -> Option<&'static Unit> {
        self.units.iter().find(|u| u.id == id)
    }

    /// QCalc's defaults: the first unit, then the second.
    pub fn default_units(&self) -> (&'static str, &'static str) {
        (self.units[0].id, self.units.get(1).unwrap_or(&self.units[0]).id)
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
pub fn convert(category: &str, from: &str, to: &str, x: &BigDecimal) -> Result<BigDecimal, CalcError> {
    let c = self::category(category).ok_or(CalcError::Undefined)?;
    let (f, t) = (c.unit(from).ok_or(CalcError::Undefined)?, c.unit(to).ok_or(CalcError::Undefined)?);
    if from == to {
        return Ok(x.clone());
    }
    t.base_to_unit(&f.to_base(x)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conv(c: &str, from: &str, to: &str, x: &str) -> String {
        let r = convert(c, from, to, &lit(x)).unwrap();
        crate::format::NumberFormat { use_grouping: false, ..Default::default() }.number(&r.to_string())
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
                assert!(c.units[i + 1..].iter().all(|v| v.id != u.id), "{} {}", c.id, u.id);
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
}
