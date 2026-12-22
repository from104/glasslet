//! Three-way merges of settings (JSON, key by key) and histories (entry by
//! entry). SUITE-SYNC-DESIGN §4 and §11.

use serde_json::{Map, Value};

/// Settings: objects key by key, anything else as one value. A side that
/// changed a key wins over one that did not; both changed: `here`. A key
/// missing on one side is never a deletion (an older app may not know it):
/// the other side's value stays. No base (a first sync): `there` wins,
/// so a new PC's defaults never overwrite the settings everyone has.
#[must_use]
pub fn merge(base: Option<&Value>, here: &Value, there: &Value) -> Value {
    match base {
        None => merge3(here, here, there),
        Some(b) => merge3(b, here, there),
    }
}

fn merge3(b: &Value, h: &Value, t: &Value) -> Value {
    if h == t {
        return h.clone();
    }
    match (h, t) {
        (Value::Object(ho), Value::Object(to)) => {
            let empty = Map::new();
            let bo = b.as_object().unwrap_or(&empty);
            let mut out = Map::new();
            for k in ho.keys().chain(to.keys()) {
                if out.contains_key(k) {
                    continue;
                }
                let v = match (ho.get(k), to.get(k)) {
                    (Some(hv), Some(tv)) => merge3(bo.get(k).unwrap_or(hv), hv, tv),
                    (Some(hv), None) => hv.clone(),
                    (None, Some(tv)) => tv.clone(),
                    (None, None) => continue,
                };
                out.insert(k.clone(), v);
            }
            Value::Object(out)
        }
        _ => {
            if h == b {
                t.clone()
            } else {
                h.clone()
            }
        }
    }
}

/// Remove `pointers` (JSON pointers such as `/glasslet/x`) from a copy.
pub fn strip(v: &Value, pointers: &[&str]) -> Value {
    let mut v = v.clone();
    for p in pointers {
        let Some((parent, last)) = p.rsplit_once('/') else {
            continue;
        };
        if let Some(o) = v.pointer_mut(parent).and_then(Value::as_object_mut) {
            o.remove(last);
        }
    }
    v
}

/// Only `pointers` of `v` (the rest left out).
///
/// # Panics
///
/// When a pointer is empty or goes through an array.
#[must_use]
pub fn pick(v: &Value, pointers: &[&str]) -> Value {
    let mut out = Value::Object(Map::new());
    for p in pointers {
        let Some(x) = v.pointer(p) else { continue };
        let parts: Vec<&str> = p.split('/').skip(1).collect();
        let mut cur = &mut out;
        for part in &parts[..parts.len() - 1] {
            let o = cur.as_object_mut().expect("objects all the way");
            cur = o
                .entry(part.to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if !cur.is_object() {
                *cur = Value::Object(Map::new());
            }
        }
        if let (Some(o), Some(last)) = (cur.as_object_mut(), parts.last()) {
            o.insert(last.to_string(), x.clone());
        }
    }
    out
}

/// Put every value of `synced` into `full` (this PC's whole file), keeping
/// the keys `synced` does not have (this PC's window places and the like).
#[must_use]
pub fn overlay(full: &Value, synced: &Value) -> Value {
    match (full, synced) {
        (Value::Object(f), Value::Object(s)) => {
            let mut out = f.clone();
            for (k, sv) in s {
                let v = match f.get(k) {
                    Some(fv) => overlay(fv, sv),
                    None => sv.clone(),
                };
                out.insert(k.clone(), v);
            }
            Value::Object(out)
        }
        _ => synced.clone(),
    }
}

/// The same JSON as text, keys sorted (`serde_json`'s map is ordered), so
/// formatting and key order never look like a change.
#[must_use]
pub fn canon(v: &Value) -> String {
    v.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_merge_three_ways() {
        let b = json!({"a": 1, "b": 1, "o": {"x": 1, "y": 1}});
        let h = json!({"a": 2, "b": 1, "o": {"x": 2, "y": 1}});
        let t = json!({"a": 1, "b": 3, "o": {"x": 1, "y": 3}, "new": 5});
        assert_eq!(
            merge(Some(&b), &h, &t),
            json!({"a": 2, "b": 3, "o": {"x": 2, "y": 3}, "new": 5})
        );
        // Both changed: here.
        assert_eq!(
            merge(Some(&json!({"a": 1})), &json!({"a": 7}), &json!({"a": 8})),
            json!({"a": 7})
        );
        // A key missing on one side is kept from the other.
        assert_eq!(
            merge(Some(&b), &json!({"a": 1}), &json!({"a": 1, "b": 2})),
            json!({"a": 1, "b": 2})
        );
        // First sync: Drive's values win.
        assert_eq!(
            merge(
                None,
                &json!({"tint": "grey", "mine": 1}),
                &json!({"tint": "ocean"})
            ),
            json!({"tint": "ocean", "mine": 1})
        );
    }

    #[test]
    fn strip_and_overlay_keep_this_pcs_places() {
        let full = json!({"glasslet": {"x": 10, "tint": "grey"}, "settings": {"locale": "ko"}});
        let s = strip(&full, &["/glasslet/x", "/nope/z"]);
        assert_eq!(
            s,
            json!({"glasslet": {"tint": "grey"}, "settings": {"locale": "ko"}})
        );
        assert_eq!(
            pick(&full, &["/glasslet/tint", "/none"]),
            json!({"glasslet": {"tint": "grey"}})
        );
        let back = overlay(&full, &json!({"glasslet": {"tint": "ocean"}}));
        assert_eq!(
            back,
            json!({"glasslet": {"x": 10, "tint": "ocean"}, "settings": {"locale": "ko"}})
        );
    }
}
