//! Number format settings and the settings file.
//!
//! The settings file has the shape of `QCalc`'s settings export
//! (`useSettingsManager.ts`, schemaVersion 2), so a `QCalc` export imports
//! as is, and Glasslet keeps its own extras under `"glasslet"`.

use glasslet_num::to_int;
use std::collections::BTreeMap;
use std::num::NonZeroU64;
use std::str::FromStr;

use bigdecimal::{BigDecimal, RoundingMode, Zero};
use serde_json::{Map, Value, json};

use crate::history;
use crate::keys::Mode;
use crate::radix;
use crate::units;
use crate::{DISPLAY_DIGITS, Record, RecordKind};

/// Glass tints, in the view's order: the Suite's six, shared with Memo.
pub use glasslet_shell::tint::TINTS;

/// The tint a new Calc starts with (its icon's colour).
pub const DEFAULT_TINT: i32 = 3;

/// `QCalc` `DECIMAL_PLACES`: setting level → places (−1 = as many as needed).
pub const DECIMAL_PLACES: [i32; 7] = [-1, 0, 2, 4, 6, 8, 16];

/// How numbers are written: `QCalc` `useGrouping`, `groupingUnit`, `decimalPlaces`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NumberFormat {
    pub use_grouping: bool,
    /// 3 (1,000,000) or 4 (100,0000).
    pub grouping_unit: u8,
    /// Level −1..=5, an index into [`DECIMAL_PLACES`] shifted by one.
    pub decimal_level: i8,
}

impl Default for NumberFormat {
    fn default() -> Self {
        Self {
            use_grouping: true,
            grouping_unit: 3,
            decimal_level: -1,
        }
    }
}

impl NumberFormat {
    #[must_use]
    pub fn places(&self) -> i32 {
        DECIMAL_PLACES[to_int::<usize>(self.decimal_level.clamp(-1, 5) + 1)]
    }

    /// Group the integer part; keeps a trailing dot while typing.
    #[must_use]
    pub fn group(&self, raw: &str) -> String {
        let (sign, rest) = raw.strip_prefix('-').map_or(("", raw), |r| ("-", r));
        let (int, frac) = rest
            .find('.')
            .map_or((rest, ""), |i| (&rest[..i], &rest[i..]));
        if !self.use_grouping || int.contains('e') {
            return raw.to_string();
        }
        let unit = self.grouping_unit.clamp(3, 4) as usize;
        let mut out = String::with_capacity(raw.len() + int.len() / unit);
        out.push_str(sign);
        for (i, c) in int.chars().enumerate() {
            if i > 0 && (int.len() - i) % unit == 0 {
                out.push(',');
            }
            out.push(c);
        }
        out.push_str(frac);
        out
    }

    /// A result as shown: fixed places when set (half-even, padded, as
    /// `formatDecimalPlaces`), else up to 16 significant digits; scientific
    /// when it cannot fit.
    #[must_use]
    pub fn number(&self, raw: &str) -> String {
        let places = self.places();
        let n =
            BigDecimal::from_str(raw.trim_end_matches('.')).unwrap_or_else(|_| BigDecimal::zero());
        if places >= 0 && !n.is_zero() && magnitude(&n) < to_int::<i64>(DISPLAY_DIGITS) {
            let r = n.with_scale_round(i64::from(places), RoundingMode::HalfEven);
            let s = r.to_plain_string();
            let s = if s.starts_with('-') && s.trim_start_matches(['-', '0', '.']).is_empty() {
                s[1..].to_string()
            } else {
                s
            };
            return self.group(&s);
        }
        let shown = scientific_or_plain(&n);
        self.group(&shown)
    }
}

fn magnitude(n: &BigDecimal) -> i64 {
    if n.is_zero() {
        return 0;
    }
    let (int, scale) = n.as_bigint_and_exponent();
    to_int::<i64>(int.magnitude().to_string().len()) - 1 - scale
}

/// Up to 16 significant digits, or `1.2345e+40` when that cannot fit.
fn scientific_or_plain(n: &BigDecimal) -> String {
    if n.is_zero() {
        return "0".into();
    }
    let m = magnitude(n);
    let max = to_int::<i64>(DISPLAY_DIGITS);
    if (-5..max).contains(&m) {
        let r = n.with_scale_round((max - 1 - m).max(0), RoundingMode::HalfUp);
        if magnitude(&r) < max {
            return r.normalized().to_plain_string();
        }
    }
    let r = n.with_precision_round(NonZeroU64::new(10).expect("non-zero"), RoundingMode::HalfUp);
    let m = magnitude(&r);
    let (int, _) = r.normalized().as_bigint_and_exponent();
    let digits = int.magnitude().to_string();
    let sign = if int.sign() == bigdecimal::num_bigint::Sign::Minus {
        "-"
    } else {
        ""
    };
    let (head, tail) = digits.split_at(1);
    let tail = tail.trim_end_matches('0');
    let dot = if tail.is_empty() { "" } else { "." };
    format!("{sign}{head}{dot}{tail}e{m:+}")
}

/// How the keys and screens look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LookFlags {
    /// `QCalc` `showButtonAddedLabel`: each key also shows its shift-layer
    /// label, small above the main one.
    pub show_added_label: bool,
    /// Glasslet's own: each key shows its keyboard letter.
    pub key_hints: bool,
    /// Screen transitions (Glasslet's own; on by default).
    pub animations: bool,
}

/// How the calculator treats numbers and its panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BehaviourFlags {
    /// `QCalc` `numberFormatPerCalculator`: each mode keeps its own format.
    pub per_mode: bool,
    /// `QCalc` `initPanel`: start with 0 instead of the last number.
    pub init_panel: bool,
}

/// The window's own state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowFlags {
    pub always_on_top: bool,
    pub history_open: bool,
}

/// Everything Glasslet remembers between runs, apart from the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prefs {
    pub format: NumberFormat,
    /// History text size, 0..=2 (`QCalc` `recordFontSize`).
    pub record_font_size: u8,
    pub shift_locked: bool,
    pub memory: Option<String>,
    pub tint: i32,
    pub window: Option<(u32, u32)>,
    /// Where the window was (physical pixels, top left), where the platform
    /// can tell (not native Wayland).
    pub window_pos: Option<(i32, i32)>,
    /// The formula being typed and not yet sent, so a restart keeps it.
    pub formula_draft: String,
    pub mode: Mode,
    pub radix: RadixPrefs,
    pub unit: UnitPrefs,
    pub currency: CurrencyPrefs,
    pub behaviour: BehaviourFlags,
    pub mode_formats: BTreeMap<String, NumberFormat>,
    pub window_flags: WindowFlags,
    pub look: LookFlags,
    /// `QCalc` `hapticsMode`: a buzz on copy and paste (phones).
    pub haptics: bool,
    /// The number on the display when the app closed.
    pub current: Option<String>,
    /// Glass opacity in percent (Glasslet's own).
    pub glass_opacity: u8,
    /// `system` or a language code (`QCalc` `useSystemLocale`, `locale`).
    pub language: String,
    /// `QCalc` `showTips`: the tips dialog at start.
    pub show_tips: bool,
}

/// Steps the opacity setting cycles through.
pub const GLASS_OPACITY: [u8; 5] = [100, 90, 78, 65, 50];

/// Modes that can have their own number format (`QCalc`'s four).
pub const FORMAT_MODES: [&str; 4] = ["calc", "unit", "currency", "radix"];

impl Prefs {
    /// The number format for a mode, own or shared.
    #[must_use]
    pub fn format_for(&self, mode: Mode) -> NumberFormat {
        if self.behaviour.per_mode
            && let Some(f) = self.mode_formats.get(mode.name())
        {
            return *f;
        }
        self.format
    }

    /// The format that settings change in this mode.
    pub fn format_mut(&mut self, mode: Mode) -> &mut NumberFormat {
        if self.behaviour.per_mode && FORMAT_MODES.contains(&mode.name()) {
            let shared = self.format;
            return self
                .mode_formats
                .entry(mode.name().into())
                .or_insert(shared);
        }
        &mut self.format
    }
}

fn read_format(f: &Value, into: &mut NumberFormat) {
    if let Some(b) = f.get("useGrouping").and_then(Value::as_bool) {
        into.use_grouping = b;
    }
    if let Some(u) = int(f.get("groupingUnit")).filter(|u| matches!(u, 3 | 4)) {
        into.grouping_unit = to_int::<u8>(u);
    }
    if let Some(d) = int(f.get("decimalPlaces")).filter(|d| (-1..=5).contains(d)) {
        into.decimal_level = to_int::<i8>(d);
    }
}

fn format_json(f: NumberFormat) -> Value {
    json!({ "useGrouping": f.use_grouping, "groupingUnit": f.grouping_unit, "decimalPlaces": f.decimal_level })
}

/// `QCalc` `currencyStore`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrencyPrefs {
    pub source: String,
    pub target: String,
    pub show_symbol: bool,
    pub favorites: Vec<String>,
}

impl Default for CurrencyPrefs {
    fn default() -> Self {
        Self {
            source: "USD".into(),
            target: "KRW".into(),
            show_symbol: true,
            favorites: Vec::new(),
        }
    }
}

/// `QCalc` `unitStore`: the category, and the chosen units per category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitPrefs {
    pub category: String,
    pub source: BTreeMap<String, String>,
    pub target: BTreeMap<String, String>,
    pub show: bool,
    /// `QCalc` `favoriteCategories`, `favoriteUnits` (per category).
    pub favorite_categories: Vec<String>,
    pub favorite_units: BTreeMap<String, Vec<String>>,
}

impl Default for UnitPrefs {
    fn default() -> Self {
        Self {
            category: "length".into(),
            source: BTreeMap::new(),
            target: BTreeMap::new(),
            show: true,
            favorite_categories: Vec::new(),
            favorite_units: BTreeMap::new(),
        }
    }
}

impl UnitPrefs {
    #[must_use]
    pub fn category(&self) -> &'static units::Category {
        units::category(&self.category).unwrap_or(&units::CATEGORIES[0])
    }

    /// Source and target unit of the current category, falling back to
    /// `QCalc`'s defaults when unset or unknown.
    #[must_use]
    pub fn pair(&self) -> (&'static str, &'static str) {
        let c = self.category();
        let (ds, dt) = c.default_units();
        let pick = |m: &BTreeMap<String, String>, d| {
            m.get(c.id).and_then(|u| c.unit(u)).map_or(d, |u| u.id)
        };
        (pick(&self.source, ds), pick(&self.target, dt))
    }

    pub fn set_pair(&mut self, source: &str, target: &str) {
        let id = self.category().id.to_string();
        self.source.insert(id.clone(), source.into());
        self.target.insert(id, target.into());
    }
}

/// `QCalc` `radixStore`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RadixPrefs {
    pub source: u32,
    pub target: u32,
    pub word_size: u32,
    /// Show the base next to numbers.
    pub show: bool,
    /// `0x` before (true) or `₁₆` after (false, `QCalc`'s default).
    pub prefix: bool,
}

impl Default for RadixPrefs {
    fn default() -> Self {
        Self {
            source: 10,
            target: 16,
            word_size: 32,
            show: true,
            prefix: false,
        }
    }
}

impl RadixPrefs {
    /// A number in `radix` with its base mark, if shown.
    #[must_use]
    pub fn mark(&self, text: &str, radix: u32) -> String {
        if !self.show {
            return text.to_string();
        }
        if self.prefix {
            let (sign, body) = text.strip_prefix('-').map_or(("", text), |b| ("-", b));
            format!("{sign}{}{body}", radix::prefix(radix))
        } else {
            format!("{text}{}", radix::suffix(radix))
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            format: NumberFormat::default(),
            record_font_size: 1,
            shift_locked: false,
            memory: None,
            tint: DEFAULT_TINT,
            window: None,
            window_pos: None,
            formula_draft: String::new(),
            mode: Mode::Standard,
            radix: RadixPrefs::default(),
            unit: UnitPrefs::default(),
            currency: CurrencyPrefs::default(),
            behaviour: BehaviourFlags {
                per_mode: false,
                init_panel: false,
            },
            mode_formats: BTreeMap::new(),
            window_flags: WindowFlags {
                always_on_top: false,
                history_open: false,
            },
            look: LookFlags {
                show_added_label: true,
                key_hints: false,
                animations: true,
            },
            haptics: true,
            current: None,
            glass_opacity: 90,
            language: "system".into(),
            show_tips: true,
        }
    }
}

fn get<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| v.get(k))
}

/// `QCalc` stores numbers in JSON either as numbers or strings.
fn int(v: Option<&Value>) -> Option<i64> {
    match v? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SettingsError;

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Not a QCalc/Glasslet settings file")
    }
}

impl Prefs {
    /// The tint's name (saved by name, so the list can change).
    #[must_use]
    pub fn tint_name(&self) -> &'static str {
        TINTS[self.tint.rem_euclid(to_int::<i32>(TINTS.len())) as usize]
    }

    /// Read a Glasslet settings file or a `QCalc` settings export. Missing
    /// keys keep their current value. Records inside (`QCalc` `calc.records`)
    /// come back separately, newest first.
    ///
    /// # Errors
    ///
    /// When the text is not JSON or holds none of the `settings` and `glasslet` keys.
    pub fn merge_json(&mut self, text: &str) -> Result<Option<Vec<Record>>, SettingsError> {
        let v: Value = serde_json::from_str(text).map_err(|_| SettingsError)?;
        if !v.is_object() || !(v.get("settings").is_some() || v.get("glasslet").is_some()) {
            return Err(SettingsError);
        }
        if let Some(st) = v.get("settings") {
            self.merge_settings(st);
        }
        let system = get(&v, &["settings", "useSystemLocale"]).and_then(Value::as_bool);
        let locale = get(&v, &["settings", "locale"]).and_then(Value::as_str);
        match (system, locale) {
            (Some(true), _) => self.language = "system".into(),
            (_, Some(l)) if crate::i18n::LANGS.iter().any(|(c, _)| *c == l) => {
                self.language = l.into();
            }
            _ => {}
        }
        if let Some(c) = get(&v, &["calc", "currentNumber"]).and_then(Value::as_str) {
            self.current = (!c.is_empty()).then(|| c.to_string());
        }
        if let Some(s) =
            int(get(&v, &["settings", "recordFontSize"])).filter(|s| (0..=2).contains(s))
        {
            self.record_font_size = to_int::<u8>(s);
        }
        if let Some(b) = get(&v, &["calc", "isShiftLocked"]).and_then(Value::as_bool) {
            self.shift_locked = b;
        }
        if let Some(m) = get(&v, &["calc", "memory"]) {
            self.memory = m.as_str().filter(|s| !s.is_empty()).map(Into::into);
        }
        if let Some(i) = get(&v, &["themes", "currentTheme"])
            .and_then(Value::as_str)
            .and_then(glasslet_shell::tint::index)
        {
            self.tint = to_int::<i32>(i);
        }
        if let Some(m) = get(&v, &["ui", "currentTab"])
            .and_then(Value::as_str)
            .and_then(Mode::from_name)
        {
            self.mode = m;
        }
        if let Some(r) = v.get("radix") {
            self.merge_radix(r);
        }
        if let Some(u) = v.get("unit") {
            self.merge_unit(u);
        }
        if let Some(c) = v.get("currency") {
            self.merge_currency(c);
        }
        if let Some(g) = v.get("glasslet") {
            self.merge_glasslet(g);
        }
        Ok(get(&v, &["calc", "records"])
            .and_then(Value::as_array)
            .map(|a| records_from_json(a)))
    }

    /// The `settings` object: number formats, the switches and the language.
    fn merge_settings(&mut self, st: &Value) {
        // QCalc with numberFormatPerCalculator keeps the standard calculator's
        // format under settings.calc.
        read_format(st, &mut self.format);
        if let Some(b) = st.get("numberFormatPerCalculator").and_then(Value::as_bool) {
            self.behaviour.per_mode = b;
        }
        for m in FORMAT_MODES {
            if let Some(f) = st.get(m).filter(|f| f.is_object()) {
                let mut nf = self.format;
                read_format(f, &mut nf);
                self.mode_formats.insert(m.into(), nf);
            }
        }
        for (key, slot) in [
            ("alwaysOnTop", &mut self.window_flags.always_on_top),
            ("initPanel", &mut self.behaviour.init_panel),
            ("showButtonAddedLabel", &mut self.look.show_added_label),
            ("hapticsMode", &mut self.haptics),
        ] {
            if let Some(b) = st.get(key).and_then(Value::as_bool) {
                *slot = b;
            }
        }
    }

    fn merge_radix(&mut self, r: &Value) {
        let rp = &mut self.radix;
        if let Some(w) =
            int(r.get("wordSize")).filter(|w| radix::WORD_SIZES.contains(&to_int::<u32>(*w)))
        {
            rp.word_size = to_int::<u32>(w);
        }
        if let Some(x) = r
            .get("sourceRadix")
            .and_then(Value::as_str)
            .and_then(radix::from_name)
        {
            rp.source = x;
        }
        if let Some(x) = r
            .get("targetRadix")
            .and_then(Value::as_str)
            .and_then(radix::from_name)
        {
            rp.target = x;
        }
        if let Some(b) = r.get("showRadix").and_then(Value::as_bool) {
            rp.show = b;
        }
        if let Some(t) = r.get("radixType").and_then(Value::as_str) {
            rp.prefix = t == "prefix";
        }
    }

    fn merge_unit(&mut self, u: &Value) {
        if let Some(c) = u
            .get("selectedCategory")
            .and_then(Value::as_str)
            .filter(|c| units::category(c).is_some())
        {
            self.unit.category = c.into();
        }
        let map = |key: &str| -> Option<BTreeMap<String, String>> {
            Some(
                u.get(key)?
                    .as_object()?
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                    .collect(),
            )
        };
        if let Some(m) = map("sourceUnits") {
            self.unit.source = m;
        }
        if let Some(m) = map("targetUnits") {
            self.unit.target = m;
        }
        if let Some(b) = u.get("showUnit").and_then(Value::as_bool) {
            self.unit.show = b;
        }
        if let Some(list) = strings(u.get("favoriteCategories")) {
            self.unit.favorite_categories = list
                .into_iter()
                .filter(|c| units::category(c).is_some())
                .collect();
        }
        if let Some(m) = u.get("favoriteUnits").and_then(Value::as_object) {
            self.unit.favorite_units = m
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), strings(Some(v))?)))
                .collect();
        }
    }

    fn merge_currency(&mut self, c: &Value) {
        let known = |k: &str| {
            c.get(k)
                .and_then(Value::as_str)
                .filter(|id| crate::currency::info(id).is_some())
        };
        if let Some(id) = known("sourceCurrency") {
            self.currency.source = id.into();
        }
        if let Some(id) = known("targetCurrency") {
            self.currency.target = id.into();
        }
        if let Some(b) = c.get("showSymbol").and_then(Value::as_bool) {
            self.currency.show_symbol = b;
        }
        if let Some(list) = strings(c.get("favoriteCurrencies")) {
            self.currency.favorites = list
                .into_iter()
                .filter(|id| crate::currency::info(id).is_some())
                .collect();
        }
    }

    /// Glasslet's own `glasslet` object.
    fn merge_glasslet(&mut self, g: &Value) {
        // A name since the six tints; an index into the old thirteen before.
        let old = |i: i64| {
            glasslet_shell::tint::OLD_CALC_TINTS
                .get(usize::try_from(i).ok()?)
                .copied()
        };
        let name = g
            .get("tint")
            .and_then(|t| t.as_str().or_else(|| old(t.as_i64()?)));
        if let Some(i) = name.and_then(glasslet_shell::tint::index) {
            self.tint = to_int::<i32>(i);
        }
        if let (Some(w), Some(h)) = (int(g.get("width")), int(g.get("height"))) {
            self.window = Some((
                to_int::<u32>(w.clamp(200, 10_000)),
                to_int::<u32>(h.clamp(200, 10_000)),
            ));
        }
        if let (Some(x), Some(y)) = (int(g.get("x")), int(g.get("y"))) {
            self.window_pos = Some((
                to_int::<i32>(x.clamp(-100_000, 100_000)),
                to_int::<i32>(y.clamp(-100_000, 100_000)),
            ));
        }
        if let Some(b) = g.get("animations").and_then(Value::as_bool) {
            self.look.animations = b;
        }
        if let Some(b) = g.get("keyHints").and_then(Value::as_bool) {
            self.look.key_hints = b;
        }
        if let Some(b) = g.get("showTips").and_then(Value::as_bool) {
            self.show_tips = b;
        }
        if let Some(o) = int(g.get("glassOpacity"))
            .filter(|o| (30..=100).contains(o))
            .map(|o| o.max(50))
        {
            self.glass_opacity = to_int::<u8>(o);
        }
        if let Some(s) = g.get("formulaDraft").and_then(Value::as_str) {
            self.formula_draft = s.to_string();
        }
        if let Some(b) = g.get("historyOpen").and_then(Value::as_bool) {
            self.window_flags.history_open = b;
        }
    }

    /// The settings file. With `records`, the history goes inside too, as a
    /// `QCalc` export has it (for the settings export, not the saved file).
    pub fn to_json(&self, records: Option<&[Record]>) -> String {
        let mut calc = Map::new();
        calc.insert("isShiftLocked".into(), json!(self.shift_locked));
        calc.insert(
            "memory".into(),
            json!(self.memory.clone().unwrap_or_default()),
        );
        calc.insert(
            "currentNumber".into(),
            json!(self.current.clone().unwrap_or_default()),
        );
        if let Some(rs) = records {
            calc.insert(
                "records".into(),
                Value::Array(rs.iter().map(record_to_json).collect()),
            );
        }
        let mut g = Map::new();
        g.insert("tint".into(), json!(self.tint_name()));
        g.insert("historyOpen".into(), json!(self.window_flags.history_open));
        if !self.formula_draft.is_empty() {
            g.insert("formulaDraft".into(), json!(self.formula_draft));
        }
        g.insert("glassOpacity".into(), json!(self.glass_opacity));
        g.insert("keyHints".into(), json!(self.look.key_hints));
        g.insert("animations".into(), json!(self.look.animations));
        g.insert("showTips".into(), json!(self.show_tips));
        if let Some((x, y)) = self.window_pos {
            g.insert("x".into(), json!(x));
            g.insert("y".into(), json!(y));
        }
        if let Some((w, h)) = self.window {
            g.insert("width".into(), json!(w));
            g.insert("height".into(), json!(h));
        }
        let v = json!({
            "schemaVersion": 2,
            "app": "glasslet",
            "settings": {
                "useGrouping": self.format.use_grouping,
                "groupingUnit": self.format.grouping_unit,
                "decimalPlaces": self.format.decimal_level,
                "recordFontSize": self.record_font_size,
                "numberFormatPerCalculator": self.behaviour.per_mode,
                "calc": format_json(self.mode_formats.get("calc").copied().unwrap_or(self.format)),
                "unit": format_json(self.mode_formats.get("unit").copied().unwrap_or(self.format)),
                "currency": format_json(self.mode_formats.get("currency").copied().unwrap_or(self.format)),
                "radix": format_json(self.mode_formats.get("radix").copied().unwrap_or(self.format)),
                "alwaysOnTop": self.window_flags.always_on_top,
                "initPanel": self.behaviour.init_panel,
                "showButtonAddedLabel": self.look.show_added_label,
                "hapticsMode": self.haptics,
                "useSystemLocale": self.language == "system",
                "locale": if self.language == "system" { crate::i18n::system_lang() } else { self.language.as_str() },
            },
            "calc": Value::Object(calc),
            "ui": { "currentTab": self.mode.name() },
            "themes": { "currentTheme": self.tint_name() },
            "currency": {
                "sourceCurrency": self.currency.source,
                "targetCurrency": self.currency.target,
                "showSymbol": self.currency.show_symbol,
                "favoriteCurrencies": self.currency.favorites,
            },
            "unit": {
                "selectedCategory": self.unit.category,
                "sourceUnits": self.unit.source,
                "targetUnits": self.unit.target,
                "showUnit": self.unit.show,
                "favoriteCategories": self.unit.favorite_categories,
                "favoriteUnits": self.unit.favorite_units,
            },
            "radix": {
                "wordSize": self.radix.word_size,
                "sourceRadix": radix::name(self.radix.source),
                "targetRadix": radix::name(self.radix.target),
                "showRadix": self.radix.show,
                "radixType": if self.radix.prefix { "prefix" } else { "suffix" },
            },
            "glasslet": Value::Object(g),
        });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }
}

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    Some(
        v?.as_array()?
            .iter()
            .filter_map(|s| s.as_str().map(Into::into))
            .collect(),
    )
}

/// Add or remove `id` in a favorites list.
pub fn toggle_favorite(list: &mut Vec<String>, id: &str) {
    match list.iter().position(|x| x == id) {
        Some(i) => {
            list.remove(i);
        }
        None => list.push(id.into()),
    }
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// `QCalc` `ResultRecord` objects → records, skipping broken ones.
fn records_from_json(a: &[Value]) -> Vec<Record> {
    a.iter()
        .filter_map(|r| {
            let cr = r.get("calculationResult")?;
            let result = text(cr.get("resultNumber"));
            if result.is_empty() {
                return None;
            }
            let op = match cr.get("operator") {
                Some(Value::Array(parts)) => parts
                    .iter()
                    .map(|p| text(Some(p)))
                    .collect::<Vec<_>>()
                    .join(","),
                other => text(other),
            };
            let arg = text(cr.get("argumentNumber"));
            let formula = text(r.get("expression"));
            Some(Record {
                kind: if r.get("mode").and_then(Value::as_str) == Some("formula")
                    || (op.is_empty() && !formula.is_empty())
                {
                    RecordKind::Formula(formula)
                } else {
                    history::kind(&op)
                },
                left: text(cr.get("previousNumber")),
                argument: (!arg.is_empty()).then_some(arg),
                result,
                id: 0,
                memo: text(r.get("memo")),
                timestamp: int(r.get("timestamp")).unwrap_or(0),
            })
        })
        .collect()
}

fn record_to_json(r: &Record) -> Value {
    let code = history::code(&r.kind);
    let op = match code.split_once(',') {
        Some((a, b)) => json!([a, b]),
        None => json!(code),
    };
    if let RecordKind::Formula(f) = &r.kind {
        return json!({
            "id": r.id,
            "calculationResult": { "previousNumber": "", "operator": [], "resultNumber": r.result },
            "memo": r.memo,
            "timestamp": r.timestamp,
            "mode": "formula",
            "expression": f,
        });
    }
    json!({
        "id": r.id,
        "calculationResult": {
            "previousNumber": r.left,
            "operator": op,
            "argumentNumber": r.argument.clone().unwrap_or_default(),
            "resultNumber": r.result,
        },
        "memo": r.memo,
        "timestamp": r.timestamp,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BinaryOp;

    #[test]
    fn grouping() {
        let mut f = NumberFormat::default();
        assert_eq!(f.group("1234567.891"), "1,234,567.891");
        assert_eq!(f.group("-123"), "-123");
        assert_eq!(f.group("3."), "3.");
        f.grouping_unit = 4;
        assert_eq!(f.group("123456789"), "1,2345,6789");
        f.use_grouping = false;
        assert_eq!(f.group("123456789"), "123456789");
    }

    #[test]
    fn decimal_places() {
        let mut f = NumberFormat::default();
        assert_eq!(f.number("2.5"), "2.5");
        f.decimal_level = 0;
        assert_eq!(f.number("2.5"), "2"); // half-even, as QCalc
        assert_eq!(f.number("3.5"), "4");
        f.decimal_level = 1; // 2 places
        assert_eq!(f.number("1234.5"), "1,234.50");
        assert_eq!(f.number("0.125"), "0.12");
        assert_eq!(f.number("-0.001"), "0.00");
        f.decimal_level = 5; // 16 places
        assert_eq!(f.number("1"), "1.0000000000000000");
        f.decimal_level = -1;
        assert_eq!(f.number("1e40"), "1e+40");
    }

    #[test]
    fn qcalc_settings_import() {
        let qcalc = r#"{"schemaVersion":2,"app":"qcalc","exportedAt":1,
          "ui":{"currentTab":"radix","showTips":false},
          "radix":{"wordSize":16,"sourceRadix":"hex","targetRadix":"bin","showRadix":true,"radixType":"prefix"},
          "unit":{"selectedCategory":"weight","sourceUnits":{"weight":"lb","length":"zz"},"targetUnits":{"weight":"kg"},"showUnit":true,"favoriteCategories":["temp","nope"]},
          "themes":{"currentTheme":"ocean","darkMode":"dark","userThemes":{}},
          "currency":{"sourceCurrency":"EUR","targetCurrency":"JPY","showSymbol":false,"favoriteCurrencies":["JPY","XXXX"]},
          "settings":{"useGrouping":true,"groupingUnit":4,"decimalPlaces":2,"recordFontSize":2,
                      "numberFormatPerCalculator":false,"locale":"ko"},
          "calc":{"isMemoryVisible":false,"isShiftLocked":true,"records":[
            {"id":2,"calculationResult":{"previousNumber":"50","operator":["%","×"],"argumentNumber":"10","resultNumber":"5"},"memo":"tip","timestamp":1731400000000},
            {"id":1,"calculationResult":{"previousNumber":"9","operator":"sqrt","resultNumber":"3"},"memo":"","timestamp":1731300000000}]}}"#;
        let mut p = Prefs::default();
        let rs = p.merge_json(qcalc).unwrap().unwrap();
        assert_eq!(
            p.format,
            NumberFormat {
                use_grouping: true,
                grouping_unit: 4,
                decimal_level: 2
            }
        );
        assert_eq!(p.record_font_size, 2);
        assert!(p.shift_locked);
        assert_eq!(p.mode, Mode::Radix);
        assert_eq!(
            p.radix,
            RadixPrefs {
                source: 16,
                target: 2,
                word_size: 16,
                show: true,
                prefix: true
            }
        );
        assert_eq!(p.radix.mark("-FF", 16), "-0xFF");
        assert_eq!(p.unit.pair(), ("lb", "kg"));
        assert_eq!(p.unit.favorite_categories, vec!["temp".to_string()]);
        assert_eq!(
            (p.currency.source.as_str(), p.currency.target.as_str()),
            ("EUR", "JPY")
        );
        assert_eq!(p.currency.favorites, vec!["JPY".to_string()]);
        assert_eq!(TINTS[glasslet_num::to_index(p.tint)], "ocean");
        let mut f = vec!["a".to_string()];
        toggle_favorite(&mut f, "b");
        toggle_favorite(&mut f, "a");
        assert_eq!(f, vec!["b".to_string()]);
        p.unit.category = "length".into();
        assert_eq!(p.unit.pair(), ("pm", "nm")); // unknown "zz" falls back
        assert_eq!(rs.len(), 2);
        assert_eq!(rs[0].kind, RecordKind::Percent(BinaryOp::Mul));
        assert_eq!(rs[0].memo, "tip");
        assert_eq!(rs[1].argument, None);
    }

    #[test]
    fn per_calculator_format() {
        let qcalc = r#"{"settings":{"useGrouping":true,"numberFormatPerCalculator":true,
          "calc":{"useGrouping":false,"groupingUnit":3,"decimalPlaces":0}}}"#;
        let mut p = Prefs::default();
        assert_eq!(p.merge_json(qcalc).unwrap(), None);
        assert!(p.behaviour.per_mode);
        let calc = p.format_for(Mode::Standard);
        assert!(!calc.use_grouping);
        assert_eq!(calc.decimal_level, 0);
        assert!(p.format_for(Mode::Unit).use_grouping); // the shared format
        p.format_mut(Mode::Unit).grouping_unit = 4;
        assert_eq!(p.format_for(Mode::Unit).grouping_unit, 4);
        assert_eq!(p.format.grouping_unit, 3);
        p.behaviour.per_mode = false;
        assert!(p.format_for(Mode::Standard).use_grouping);
    }

    #[test]
    fn old_tints_move_to_the_six() {
        let mut p = Prefs::default();
        assert_eq!(p.tint_name(), "amethyst");
        p.merge_json(r#"{"glasslet":{"tint":10}}"#).unwrap(); // slate
        assert_eq!(p.tint_name(), "grey");
        p.merge_json(r#"{"glasslet":{"tint":8}}"#).unwrap(); // ocean
        assert_eq!(p.tint_name(), "ocean");
        p.merge_json(r#"{"glasslet":{"tint":"forest"}}"#).unwrap();
        assert_eq!(p.tint_name(), "forest");
        p.merge_json(r#"{"settings":{},"themes":{"currentTheme":"default"}}"#)
            .unwrap(); // QCalc's green
        assert_eq!(p.tint_name(), "forest");
        let mut q = Prefs::default();
        q.merge_json(&p.to_json(None)).unwrap();
        assert_eq!(q.tint_name(), "forest");
    }

    #[test]
    fn own_file_round_trip() {
        let p = Prefs {
            format: NumberFormat {
                use_grouping: false,
                grouping_unit: 4,
                decimal_level: 3,
            },
            record_font_size: 0,
            shift_locked: true,
            memory: Some("42.5".into()),
            tint: 2,
            window: Some((720, 680)),
            window_pos: Some((-40, 120)),
            formula_draft: "2*(3+".into(),
            mode: Mode::Radix,
            radix: RadixPrefs {
                source: 2,
                target: 8,
                word_size: 0,
                show: false,
                prefix: true,
            },
            unit: UnitPrefs {
                category: "temp".into(),
                source: BTreeMap::from([("temp".into(), "°F".into())]),
                target: BTreeMap::from([("temp".into(), "K".into())]),
                show: false,
                favorite_categories: vec!["data".into()],
                favorite_units: BTreeMap::from([("temp".into(), vec!["K".into()])]),
            },
            currency: CurrencyPrefs {
                source: "BTC".into(),
                target: "EUR".into(),
                show_symbol: false,
                favorites: vec!["KRW".into()],
            },
            behaviour: BehaviourFlags {
                per_mode: true,
                init_panel: true,
            },
            mode_formats: FORMAT_MODES
                .iter()
                .map(|m| {
                    (
                        m.to_string(),
                        NumberFormat {
                            use_grouping: false,
                            grouping_unit: 4,
                            decimal_level: 3,
                        },
                    )
                })
                .collect(),
            window_flags: WindowFlags {
                always_on_top: true,
                history_open: true,
            },
            look: LookFlags {
                show_added_label: false,
                key_hints: true,
                animations: false,
            },
            haptics: true,
            current: Some("12.5".into()),
            glass_opacity: 65,
            language: "ko".into(),
            show_tips: false,
        };
        let r = Record {
            kind: RecordKind::Binary(BinaryOp::Sub),
            left: "5".into(),
            argument: Some("2".into()),
            result: "3".into(),
            memo: "m".into(),
            timestamp: 9,
            id: 4,
        };
        let text = p.to_json(Some(std::slice::from_ref(&r)));
        let mut q = Prefs::default();
        let rs = q.merge_json(&text).unwrap().unwrap();
        assert_eq!(q, p);
        assert_eq!(rs, vec![Record { id: 0, ..r }]);
        assert_eq!(Prefs::default().merge_json("[1]"), Err(SettingsError));
        assert_eq!(Prefs::default().merge_json("{}"), Err(SettingsError));
    }
}
