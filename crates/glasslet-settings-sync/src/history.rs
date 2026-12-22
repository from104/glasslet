//! Calc's history across PCs (SUITE-SYNC-DESIGN §4.2). An entry is known
//! by what it is (time, numbers, operator, formula), not by its id: Calc
//! counts ids from 1 on every PC. On Drive the history is Calc's own CSV
//! with every id 0, newest first; here ids are given again.

use std::collections::{BTreeMap, BTreeSet};

use glasslet_calc_core::Record;
use glasslet_calc_core::history::{code, from_csv_with_ids, to_csv};

/// What an entry is (its memo can change; this cannot).
#[must_use]
pub fn key(r: &Record) -> String {
    let formula = match &r.kind {
        glasslet_calc_core::RecordKind::Formula(f) => f.as_str(),
        _ => "",
    };
    [
        r.timestamp.to_string(),
        r.left.clone(),
        code(&r.kind),
        r.argument.clone().unwrap_or_default(),
        r.result.clone(),
        formula.to_string(),
    ]
    .join("\u{1f}")
}

fn order(v: &mut [Record]) {
    v.sort_by(|a, b| {
        b.timestamp
            .cmp(&a.timestamp)
            .then_with(|| key(a).cmp(&key(b)))
    });
}

/// The Drive form: ids 0, newest first.
#[must_use]
pub fn to_doc(records: &[Record]) -> String {
    let mut v: Vec<Record> = records
        .iter()
        .cloned()
        .map(|mut r| {
            r.id = 0;
            r
        })
        .collect();
    order(&mut v);
    to_csv(&v)
}

/// This PC's file: Calc's CSV with this PC's ids.
#[must_use]
pub fn to_csv_ids(records: &[Record]) -> String {
    to_csv(records)
}

#[must_use]
pub fn from_doc(text: &str) -> Option<Vec<Record>> {
    from_csv_with_ids(text).ok()
}

/// Entry by entry: one side deleted an entry the other did not touch →
/// gone; one side edited its memo → that memo; new on either side → kept.
/// No base (a first sync): everything from both sides. Then Calc's cap.
#[must_use]
pub fn merge(base: Option<&[Record]>, here: &[Record], there: &[Record]) -> Vec<Record> {
    let by = |v: &[Record]| -> BTreeMap<String, Record> {
        v.iter().map(|r| (key(r), r.clone())).collect()
    };
    let (b, h, t) = (base.map(by), by(here), by(there));
    let keys: BTreeSet<&String> = h.keys().chain(t.keys()).collect();
    let mut out = Vec::new();
    for k in keys {
        let bm = b.as_ref().and_then(|b| b.get(k)).map(|r| r.memo.as_str());
        let r = match (h.get(k), t.get(k)) {
            (Some(hr), Some(tr)) => {
                let mut r = hr.clone();
                r.memo = match bm {
                    Some(bm) if hr.memo == bm => tr.memo.clone(),
                    None if hr.memo.is_empty() => tr.memo.clone(),
                    _ => hr.memo.clone(),
                };
                r
            }
            (Some(one), None) | (None, Some(one)) => match bm {
                // In the last sync, gone on the other side: deleted there,
                // unless this side changed its memo since.
                Some(bm) if one.memo == bm => continue,
                _ => one.clone(),
            },
            (None, None) => continue,
        };
        out.push(r);
    }
    order(&mut out);
    out.truncate(glasslet_calc_core::MAX_RECORDS);
    out
}

/// Ids for this PC: an entry it had keeps its id, new ones count on from
/// the largest (oldest first, so ids grow with time).
#[must_use]
pub fn renumber(local: &[Record], merged: Vec<Record>) -> Vec<Record> {
    let had: BTreeMap<String, u64> = local.iter().map(|r| (key(r), r.id)).collect();
    let mut next = local.iter().map(|r| r.id).max().unwrap_or(0) + 1;
    let mut out = merged;
    for r in out.iter_mut().rev() {
        if let Some(id) = had.get(&key(r)) {
            r.id = *id;
        } else {
            r.id = next;
            next += 1;
        }
    }
    out
}
