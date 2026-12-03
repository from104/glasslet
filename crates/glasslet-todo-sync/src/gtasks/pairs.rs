//! `<todo>/gtasks.json`: which Glasslet list and task is which Google
//! Tasks list and item (TODO-SYNC-DESIGN §12.2). It travels with the data
//! (folder sync as a file, Google Drive as its own document carried by the
//! mirror), so two PCs never make the same item twice.
//!
//! Merging is a union: missing never removes a pair. A pair goes only by a
//! record: `dropped` (an item id) or `dropped_lists` (a list id), kept 30
//! days. Same key, two items: the smaller item id stays, the other is
//! dropped (and deleted from Google by the mirror).

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

/// Drive document name and kind (never a name Todo's or Memo's engine reads).
pub const DOC: &str = "todo/gtasks.json";
pub const KIND: &str = "todo-gtasks";
pub const FILE: &str = "gtasks.json";
const KEEP_MS: i64 = 30 * 86_400_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pair {
    /// Google list id.
    pub l: String,
    /// Google item id.
    pub g: String,
    /// Moves so far: the later move wins a merge.
    pub m: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pairs {
    /// Glasslet list id → Google list id.
    pub lists: BTreeMap<String, String>,
    /// `<task id>` or `<task id>@<occurrence>` → item.
    pub tasks: BTreeMap<String, Pair>,
    /// Item id → when dropped (ms).
    pub dropped: BTreeMap<String, i64>,
    /// Google list id → when dropped (ms): a twin list being emptied.
    pub dropped_lists: BTreeMap<String, i64>,
    /// Unknown keys (a newer version's), kept.
    pub extra: Map<String, Value>,
}

/// The task id of a pair key.
pub fn task_of(key: &str) -> &str {
    key.split_once('@').map_or(key, |(id, _)| id)
}

impl Pairs {
    pub fn parse(text: &str) -> Result<Pairs, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let Value::Object(mut o) = v else { return Err("not an object".into()) };
        if o.get("v").and_then(Value::as_u64).unwrap_or(1) > 1 {
            return Err("a newer version".into());
        }
        let mut p = Pairs::default();
        if let Some(Value::Object(l)) = o.remove("lists") {
            p.lists = l.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).collect();
        }
        if let Some(Value::Object(t)) = o.remove("tasks") {
            for (k, v) in t {
                let s = |n: &str| v.get(n).and_then(Value::as_str).unwrap_or("").to_string();
                let pair = Pair { l: s("l"), g: s("g"), m: v.get("m").and_then(Value::as_u64).unwrap_or(0) };
                if !pair.l.is_empty() && !pair.g.is_empty() {
                    p.tasks.insert(k, pair);
                }
            }
        }
        let times = |v: Option<Value>| -> BTreeMap<String, i64> { v.and_then(|v| v.as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_i64()?))).collect())).unwrap_or_default() };
        p.dropped = times(o.remove("dropped"));
        p.dropped_lists = times(o.remove("dropped_lists"));
        o.remove("v");
        p.extra = o;
        Ok(p)
    }

    pub fn to_text(&self) -> String {
        let mut o = self.extra.clone();
        o.insert("v".into(), json!(1));
        o.insert("lists".into(), json!(self.lists));
        let tasks: Map<String, Value> = self
            .tasks
            .iter()
            .map(|(k, p)| {
                let mut v = json!({"l": p.l, "g": p.g});
                if p.m > 0 {
                    v["m"] = json!(p.m);
                }
                (k.clone(), v)
            })
            .collect();
        o.insert("tasks".into(), Value::Object(tasks));
        o.insert("dropped".into(), json!(self.dropped));
        o.insert("dropped_lists".into(), json!(self.dropped_lists));
        serde_json::to_string_pretty(&Value::Object(o)).unwrap_or_default() + "\n"
    }

    /// Drops an item: its pairs go, and every copy of this file learns it.
    pub fn drop_item(&mut self, g: &str, now: i64) {
        self.dropped.entry(g.to_string()).or_insert(now);
        self.tasks.retain(|_, p| p.g != g);
    }

    /// The union of two (order does not matter; twice is the same). A twin
    /// dropped here is recorded at `now`.
    pub fn merge(&self, other: &Pairs, now: i64) -> Pairs {
        let mut out = Pairs { extra: self.extra.clone(), ..Pairs::default() };
        for (k, v) in &other.extra {
            out.extra.entry(k.clone()).or_insert_with(|| v.clone());
        }
        for d in [&self.dropped, &other.dropped] {
            for (g, at) in d {
                let e = out.dropped.entry(g.clone()).or_insert(*at);
                *e = (*e).min(*at);
            }
        }
        for d in [&self.dropped_lists, &other.dropped_lists] {
            for (l, at) in d {
                let e = out.dropped_lists.entry(l.clone()).or_insert(*at);
                *e = (*e).min(*at);
            }
        }
        let when = now;
        for (k, b) in self.lists.iter().chain(other.lists.iter()) {
            match out.lists.get(k).cloned() {
                None => {
                    out.lists.insert(k.clone(), b.clone());
                }
                Some(a) if a != *b => {
                    let (win, lose) = if a < *b { (a, b.clone()) } else { (b.clone(), a) };
                    out.lists.insert(k.clone(), win);
                    out.dropped_lists.entry(lose).or_insert(when);
                }
                Some(_) => {}
            }
        }
        for (k, b) in self.tasks.iter().chain(other.tasks.iter()) {
            match out.tasks.get(k).cloned() {
                None => {
                    out.tasks.insert(k.clone(), b.clone());
                }
                Some(a) if a.g != b.g => {
                    let (win, lose) = if a.g < b.g { (a, b.clone()) } else { (b.clone(), a) };
                    out.dropped.entry(lose.g.clone()).or_insert(when);
                    out.tasks.insert(k.clone(), win);
                }
                Some(a) if a != *b => {
                    // Same item, moved on one side: more moves win, then the smaller list.
                    let win = if (b.m, std::cmp::Reverse(&b.l)) > (a.m, std::cmp::Reverse(&a.l)) { b.clone() } else { a };
                    out.tasks.insert(k.clone(), win);
                }
                Some(_) => {}
            }
        }
        let dropped = out.dropped.clone();
        out.tasks.retain(|_, p| !dropped.contains_key(&p.g));
        let dl = out.dropped_lists.clone();
        out.lists.retain(|_, l| !dl.contains_key(l));
        out
    }

    /// Forgets records older than 30 days.
    pub fn tidy(&mut self, now: i64) {
        self.dropped.retain(|_, at| *at >= now - KEEP_MS);
        self.dropped_lists.retain(|_, at| *at >= now - KEEP_MS);
    }

    /// The pair keys of one task (its id, or `id@…`).
    pub fn keys_of(&self, id: &str) -> Vec<String> {
        self.tasks.keys().filter(|k| task_of(k) == id).cloned().collect()
    }

    /// Google list id → Glasslet list id.
    pub fn list_of(&self, tl: &str) -> Option<&str> {
        self.lists.iter().find(|(_, v)| *v == tl).map(|(k, _)| k.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(l: &str, g: &str) -> Pair {
        Pair { l: l.into(), g: g.into(), m: 0 }
    }

    #[test]
    fn merge_is_a_union_that_keeps_the_smaller_twin_and_drops_the_other() {
        let mut a = Pairs::default();
        a.lists.insert("L1".into(), "T1".into());
        a.tasks.insert("x".into(), p("T1", "g2"));
        a.tasks.insert("y".into(), p("T1", "g5"));
        a.dropped.insert("g9".into(), 100);
        let mut b = Pairs::default();
        b.lists.insert("L1".into(), "T0".into());
        b.tasks.insert("x".into(), p("T1", "g1"));
        b.tasks.insert("z".into(), p("T1", "g9"));
        let m = a.merge(&b, 7);
        assert_eq!(m, b.merge(&a, 7));
        assert_eq!(m, m.merge(&a, 8).merge(&b, 9));
        assert_eq!(m.lists["L1"], "T0");
        assert!(m.dropped_lists.contains_key("T1"));
        assert_eq!(m.tasks["x"].g, "g1");
        assert!(m.dropped.contains_key("g2"));
        assert!(!m.tasks.contains_key("z"), "a dropped item never comes back");
        assert_eq!(m.tasks["y"].g, "g5");
        let back = Pairs::parse(&m.to_text()).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn the_later_move_wins_and_unknown_keys_stay() {
        let mut a = Pairs::default();
        a.tasks.insert("x".into(), Pair { l: "T2".into(), g: "g1".into(), m: 1 });
        a.extra.insert("future".into(), json!(1));
        let mut b = Pairs::default();
        b.tasks.insert("x".into(), p("T1", "g1"));
        let m = a.merge(&b, 7);
        assert_eq!(m.tasks["x"].l, "T2");
        assert_eq!(b.merge(&a, 7).tasks["x"].l, "T2");
        assert_eq!(Pairs::parse(&m.to_text()).unwrap().extra["future"], json!(1));
        assert!(Pairs::parse(r#"{"v":2}"#).is_err());
    }

    #[test]
    fn records_expire_after_thirty_days() {
        let mut a = Pairs::default();
        a.drop_item("g1", 0);
        a.tidy(KEEP_MS + 1);
        assert!(a.dropped.is_empty());
    }
}
