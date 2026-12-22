//! A board's layout: `<folder>/.glasslet/board.json`, keyed by file name.
//!
//! `{"v":1, "bg":"autumn", "zoom":1, "pan":[0,0], "cards":{"a.md":{"x":120,
//! "y":80,"w":240,"h":180,"z":3,"tint":"ocean","view":"render"}}}`.
//! Keys this version does not know are kept as they were.

use glasslet_num::to_f64;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The board file's format version.
pub const VERSION: i64 = 1;

/// A board's colour when its file names none (or the old "cork").
pub const DEFAULT_BG: &str = "autumn";

/// A card's size when nothing else is known (also a new memo window's).
pub const CARD_W: f64 = 240.0;
pub const CARD_H: f64 = 180.0;
/// Gap between auto-placed cards.
const GAP: f64 = 20.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub z: i64,
    pub tint: String,
    /// "source" or "render".
    pub view: String,
    other: Map<String, Value>,
}

impl Card {
    #[must_use]
    pub fn new(x: f64, y: f64, tint: &str) -> Self {
        Card {
            x,
            y,
            w: CARD_W,
            h: CARD_H,
            z: 0,
            tint: tint.into(),
            view: "source".into(),
            other: Map::new(),
        }
    }

    fn from_json(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        let num = |k: &str, d: f64| {
            o.get(k)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
                .unwrap_or(d)
        };
        let text = |k: &str, d: &str| o.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
        let mut other = o.clone();
        for k in ["x", "y", "w", "h", "z", "tint", "view"] {
            other.remove(k);
        }
        Some(Card {
            x: num("x", 0.0),
            y: num("y", 0.0),
            w: num("w", CARD_W).max(60.0),
            h: num("h", CARD_H).max(40.0),
            z: o.get("z").and_then(Value::as_i64).unwrap_or(0),
            tint: {
                let t = text("tint", crate::DEFAULT_TINT);
                glasslet_shell::tint::canonical(&t).map_or(t, Into::into)
            },
            view: text("view", "source"),
            other,
        })
    }

    fn to_json(&self) -> Value {
        let mut o = self.other.clone();
        o.insert("x".into(), json!(self.x.round()));
        o.insert("y".into(), json!(self.y.round()));
        o.insert("w".into(), json!(self.w.round()));
        o.insert("h".into(), json!(self.h.round()));
        o.insert("z".into(), json!(self.z));
        o.insert("tint".into(), json!(self.tint));
        o.insert("view".into(), json!(self.view));
        Value::Object(o)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub bg: String,
    pub zoom: f64,
    pub pan: (f64, f64),
    pub cards: BTreeMap<String, Card>,
    /// Every memo of the board is locked, new ones too (MEMO-LOCK-DESIGN §9.3).
    pub locked: bool,
    /// A password board's key (MEMO-LOCK-KEYS §3): the base64 of a locked
    /// empty text of that key, so its password opens with no memo in it.
    pub lock_key: Option<String>,
    other: Map<String, Value>,
}

impl Default for Board {
    fn default() -> Self {
        Board {
            bg: DEFAULT_BG.into(),
            zoom: 1.0,
            pan: (0.0, 0.0),
            cards: BTreeMap::new(),
            locked: false,
            lock_key: None,
            other: Map::new(),
        }
    }
}

impl Board {
    /// Read `board.json` text; anything broken gives an empty board rather
    /// than an error (the md files are what matters).
    pub fn parse(text: &str) -> Self {
        let Ok(Value::Object(mut o)) = serde_json::from_str::<Value>(text) else {
            return Board::default();
        };
        let mut b = Board::default();
        if let Some(s) = o.get("bg").and_then(Value::as_str) {
            b.bg = s.into();
        }
        if let Some(z) = o
            .get("zoom")
            .and_then(Value::as_f64)
            .filter(|z| z.is_finite() && *z > 0.0)
        {
            b.zoom = z.clamp(0.25, 3.0);
        }
        if let Some([x, y]) = o.get("pan").and_then(Value::as_array).map(Vec::as_slice) {
            b.pan = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
        }
        if let Some(Value::Object(cards)) = o.get("cards") {
            for (k, v) in cards {
                if let Some(c) = Card::from_json(v) {
                    b.cards.insert(k.clone(), c);
                }
            }
        }
        b.locked = o.get("locked").and_then(Value::as_bool).unwrap_or(false);
        b.lock_key = o
            .get("lockKey")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        for k in ["v", "bg", "zoom", "pan", "cards", "locked", "lockKey"] {
            o.remove(k);
        }
        b.other = o;
        b
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        let mut o = self.other.clone();
        o.insert("v".into(), json!(VERSION));
        o.insert("bg".into(), json!(self.bg));
        o.insert("zoom".into(), json!((self.zoom * 100.0).round() / 100.0));
        o.insert(
            "pan".into(),
            json!([self.pan.0.round(), self.pan.1.round()]),
        );
        let cards: Map<String, Value> = self
            .cards
            .iter()
            .map(|(k, c)| (k.clone(), c.to_json()))
            .collect();
        o.insert("cards".into(), Value::Object(cards));
        if self.locked {
            o.insert("locked".into(), json!(true));
        }
        if let Some(k) = &self.lock_key {
            o.insert("lockKey".into(), json!(k));
        }
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    /// The board's own colour (MEMO-DESIGN §2): one of the memo tints. The
    /// old "cork" (gone since the board became a big memo), a missing `bg`
    /// or a value this version does not know is shown as autumn, the
    /// cork's glass; an unknown value is kept in the file as written.
    #[must_use]
    pub fn bg_tint(&self) -> &'static str {
        glasslet_shell::tint::canonical(&self.bg).unwrap_or(DEFAULT_BG)
    }

    /// The highest z, so a card brought forward goes above all others.
    #[must_use]
    pub fn top_z(&self) -> i64 {
        self.cards.values().map(|c| c.z).max().unwrap_or(0)
    }

    /// A free place for a new card: the first cell, row by row in a grid of
    /// card-sized cells `cols` wide, that no card overlaps.
    #[must_use]
    pub fn free_spot(&self, cols: usize) -> (f64, f64) {
        let cols = cols.max(1);
        for i in 0.. {
            let (cx, cy) = (
                to_f64(i % cols) * (CARD_W + GAP) + GAP,
                to_f64(i / cols) * (CARD_H + GAP) + GAP,
            );
            let hit = self.cards.values().any(|c| {
                cx < c.x + c.w && cx + CARD_W > c.x && cy < c.y + c.h && cy + CARD_H > c.y
            });
            if !hit {
                return (cx, cy);
            }
        }
        unreachable!()
    }

    /// Give every listed file a card (new ones at free places, tint
    /// `tint`), and drop cards whose file is gone. True when it changed.
    pub fn sync(&mut self, names: &[&str], tint: &str) -> bool {
        let before = self.cards.len();
        self.cards.retain(|k, _| names.contains(&k.as_str()));
        let mut changed = before != self.cards.len();
        for n in names {
            if !self.cards.contains_key(*n) {
                let (x, y) = self.free_spot(4);
                let z = self.top_z() + 1;
                let mut c = Card::new(x, y, tint);
                c.z = z;
                self.cards.insert((*n).to_string(), c);
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_unknown_keys() {
        let text = r#"{"v":1,"bg":"cork","zoom":1.5,"pan":[10,20],"later":true,
            "cards":{"회의 메모.md":{"x":120,"y":80,"w":240,"h":180,"z":3,"tint":"ocean","view":"render","pinned":1}}}"#;
        let b = Board::parse(text);
        assert_eq!(b.zoom, 1.5);
        assert_eq!(b.pan, (10.0, 20.0));
        let c = &b.cards["회의 메모.md"];
        assert_eq!(
            (c.x, c.y, c.z, c.tint.as_str(), c.view.as_str()),
            (120.0, 80.0, 3, "ocean", "render")
        );
        let again = Board::parse(&b.to_json());
        assert_eq!(again, b);
        assert!(b.to_json().contains("\"later\": true"));
        assert!(b.to_json().contains("\"pinned\": 1"));
        assert!(b.to_json().contains("\"v\": 1"));
    }

    #[test]
    fn bg_is_a_tint() {
        // Old files (no bg, or the cork that is gone) show autumn.
        assert_eq!(Board::parse("{}").bg_tint(), "autumn");
        assert_eq!(Board::parse(r#"{"bg":"cork"}"#).bg_tint(), "autumn");
        let b = Board::parse(r#"{"bg":"ocean"}"#);
        assert_eq!(b.bg_tint(), "ocean");
        assert_eq!(Board::parse(&b.to_json()).bg, "ocean");
        // Unknown: kept as written, shown as autumn.
        let later = Board::parse(r#"{"bg":"dots"}"#);
        assert_eq!((later.bg.as_str(), later.bg_tint()), ("dots", "autumn"));
        assert!(later.to_json().contains("\"bg\": \"dots\""));
    }

    #[test]
    fn broken_is_empty() {
        assert_eq!(Board::parse("{not json"), Board::default());
        assert_eq!(Board::parse("[]"), Board::default());
    }

    #[test]
    fn sync_places_new_cards_apart() {
        let mut b = Board::default();
        assert!(b.sync(&["a.md", "b.md"], "ocean"));
        let (a, c) = (&b.cards["a.md"], &b.cards["b.md"]);
        assert!(a.x + a.w <= c.x || c.x + c.w <= a.x || a.y + a.h <= c.y);
        assert!(b.sync(&["b.md"], "ocean"));
        assert!(!b.cards.contains_key("a.md"));
        assert!(!b.sync(&["b.md"], "ocean"));
    }
}
