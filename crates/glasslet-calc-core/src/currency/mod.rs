//! Currency conversion (`QCalc` `CurrencyConverter.ts`): 340 currencies,
//! rates against EUR. Rates come from Frankfurter (central banks) merged
//! over fawazahmed0's currency-api (crypto, metals); without network, the
//! last saved rates or `QCalc`'s built-in snapshot. Fetching is the app's
//! job; this module only parses, merges and converts.

use std::collections::BTreeMap;
use std::str::FromStr;

use bigdecimal::{BigDecimal, Zero};
use serde_json::Value;

use crate::CalcError;

mod table;
pub use table::{CURRENCIES, FALLBACK_DATE};

pub const FRANKFURTER_URL: &str = "https://api.frankfurter.dev/v1/latest?base=EUR";
pub const FAWAZAHMED0_URL: &str = "https://latest.currency-api.pages.dev/v1/currencies/eur.json";
pub const FAWAZAHMED0_FALLBACK_URL: &str =
    "https://cdn.jsdelivr.net/npm/@fawazahmed0/currency-api@latest/v1/currencies/eur.json";
/// Fetch again after 12 hours (`QCalc` `updateInterval`).
pub const UPDATE_INTERVAL_MS: i64 = 12 * 60 * 60 * 1000;

/// (id, name, symbol) of a known currency.
#[must_use]
pub fn info(id: &str) -> Option<(&'static str, &'static str, &'static str)> {
    CURRENCIES
        .iter()
        .find(|c| c.0 == id)
        .map(|c| (c.0, c.1, c.2))
}

/// Rates: units of each currency per 1 EUR, as decimal text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rates {
    pub rates: BTreeMap<String, String>,
    /// Milliseconds since the epoch when fetched; 0 = built-in snapshot.
    pub fetched_at: i64,
}

impl Default for Rates {
    /// `QCalc`'s built-in snapshot.
    fn default() -> Self {
        let rates = CURRENCIES
            .iter()
            .filter(|c| !c.3.is_empty())
            .map(|c| (c.0.to_string(), c.3.to_string()))
            .collect();
        Self {
            rates,
            fetched_at: 0,
        }
    }
}

fn number_text(v: &Value) -> Option<String> {
    match v {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
    .filter(|s| BigDecimal::from_str(s).is_ok_and(|d| d > BigDecimal::zero()))
}

/// Frankfurter: `{"rates": {"USD": 1.08, …}}`.
#[must_use]
pub fn parse_frankfurter(text: &str) -> Option<BTreeMap<String, String>> {
    let v: Value = serde_json::from_str(text).ok()?;
    let m = v.get("rates")?.as_object()?;
    Some(
        m.iter()
            .filter_map(|(k, v)| Some((k.to_uppercase(), number_text(v)?)))
            .collect(),
    )
}

/// fawazahmed0: `{"eur": {"usd": 1.08, …}}`.
#[must_use]
pub fn parse_fawazahmed0(text: &str) -> Option<BTreeMap<String, String>> {
    let v: Value = serde_json::from_str(text).ok()?;
    let m = v.get("eur")?.as_object()?;
    Some(
        m.iter()
            .filter_map(|(k, v)| Some((k.to_uppercase(), number_text(v)?)))
            .collect(),
    )
}

impl Rates {
    /// Merge fetched sources: Frankfurter wins over fawazahmed0, EUR = 1,
    /// unknown codes dropped. None when both failed.
    #[must_use]
    pub fn merge(
        frankfurter: Option<BTreeMap<String, String>>,
        fawazahmed0: Option<BTreeMap<String, String>>,
        now_ms: i64,
    ) -> Option<Rates> {
        if frankfurter.is_none() && fawazahmed0.is_none() {
            return None;
        }
        let mut rates = fawazahmed0.unwrap_or_default();
        rates.extend(frankfurter.unwrap_or_default());
        rates.insert("EUR".into(), "1".into());
        rates.retain(|k, _| info(k).is_some());
        Some(Rates {
            rates,
            fetched_at: now_ms,
        })
    }

    #[must_use]
    pub fn is_stale(&self, now_ms: i64) -> bool {
        self.fetched_at == 0 || now_ms - self.fetched_at > UPDATE_INTERVAL_MS
    }

    /// Currencies that have a rate, in table order.
    pub fn available(
        &self,
    ) -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str, &'static str)>
    {
        CURRENCIES.iter().filter(|c| self.rates.contains_key(c.0))
    }

    fn rate(&self, id: &str) -> Result<BigDecimal, CalcError> {
        self.rates
            .get(id)
            .and_then(|r| BigDecimal::from_str(r).ok())
            .filter(|r| !r.is_zero())
            .ok_or(CalcError::Undefined)
    }

    /// `amount` of `from` in `to`.
    ///
    /// # Errors
    ///
    /// When the currency has no rate or its rate is zero.
    pub fn convert(
        &self,
        amount: &BigDecimal,
        from: &str,
        to: &str,
    ) -> Result<BigDecimal, CalcError> {
        if from == to {
            return Ok(amount.clone());
        }
        Ok(amount * self.rate(to)? / self.rate(from)?)
    }

    /// The cache file: `{"fetchedAt": ms, "base": "EUR", "rates": {…}}`.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::json!({ "fetchedAt": self.fetched_at, "base": "EUR", "rates": self.rates })
            .to_string()
    }

    pub fn from_json(text: &str) -> Option<Rates> {
        let v: Value = serde_json::from_str(text).ok()?;
        if v.get("base").and_then(Value::as_str) != Some("EUR") {
            return None;
        }
        let rates: BTreeMap<String, String> = v
            .get("rates")?
            .as_object()?
            .iter()
            .filter(|(k, _)| info(k).is_some())
            .filter_map(|(k, v)| Some((k.clone(), number_text(v)?)))
            .collect();
        (!rates.is_empty()).then(|| Rates {
            rates,
            fetched_at: v.get("fetchedAt").and_then(Value::as_i64).unwrap_or(0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> BigDecimal {
        BigDecimal::from_str(s).unwrap()
    }

    #[test]
    fn snapshot() {
        let r = Rates::default();
        assert_eq!(CURRENCIES.len(), 340);
        assert_eq!(r.rates.len(), 340);
        assert_eq!(r.rates["EUR"], "1");
        assert!(r.is_stale(1));
        assert_eq!(info("USD").unwrap().2, "$");
        assert_eq!(r.convert(&d("2"), "EUR", "EUR").unwrap(), d("2"));
    }

    #[test]
    fn merge_and_convert() {
        let fr =
            parse_frankfurter(r#"{"amount":1.0,"base":"EUR","rates":{"USD":1.25,"KRW":1500}}"#);
        let fa = parse_fawazahmed0(
            r#"{"date":"x","eur":{"usd":1.2,"btc":0.00001,"zzz":3,"krw":"bad"}}"#,
        );
        let r = Rates::merge(fr, fa, 100).unwrap();
        assert_eq!(r.rates["USD"], "1.25"); // Frankfurter wins
        assert_eq!(r.rates["BTC"], "0.00001");
        assert!(!r.rates.contains_key("ZZZ"));
        assert_eq!(r.convert(&d("10"), "USD", "KRW").unwrap(), d("12000"));
        assert_eq!(r.convert(&d("1"), "USD", "XXX"), Err(CalcError::Undefined));
        assert!(Rates::merge(None, None, 1).is_none());
        assert!(!r.is_stale(100 + UPDATE_INTERVAL_MS));
        assert!(r.is_stale(101 + UPDATE_INTERVAL_MS));
        let back = Rates::from_json(&r.to_json()).unwrap();
        assert_eq!(back, r);
        assert!(Rates::from_json("{}").is_none());
    }
}
