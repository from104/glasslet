//! History in `QCalc`'s CSV format (`useRecordManager.ts`), used both for
//! export/import and for Glasslet's own `history.csv`:
//! `id,previousNumber,operator,argumentNumber,resultNumber,memo,timestamp`,
//! newest first. Operator codes are `QCalc`'s `Operator` enum values.

use serde_json::{Value, json};

use crate::radix::BitOp;
use crate::{BinaryOp, Record, RecordKind, UnaryOp};

/// Schema version for `trash/history.json` (shared between GUI and CLI).
pub const TRASH_SCHEMA_VERSION: u32 = 1;

/// `QCalc`'s columns, then `expression` (formula text), which `QCalc`'s
/// importer ignores.
const HEADER: &str =
    "id,previousNumber,operator,argumentNumber,resultNumber,memo,timestamp,expression";

fn binary_code(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "×",
        BinaryOp::Div => "÷",
        BinaryOp::Pow => "pow",
        BinaryOp::Root => "root",
        BinaryOp::Mod => "mod",
        BinaryOp::Bit(b) => match b {
            BitOp::Shl => "bitSftL",
            BitOp::Shr => "bitSftR",
            BitOp::And => "bitAnd",
            BitOp::Or => "bitOr",
            BitOp::Xor => "bitXor",
            BitOp::Nand => "bitNand",
            BitOp::Nor => "bitNor",
            BitOp::Xnor => "bitXnor",
        },
    }
}

fn unary_code(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Square => "pow2",
        UnaryOp::Sqrt => "sqrt",
        UnaryOp::Reciprocal => "rec",
        UnaryOp::Factorial => "fct",
        UnaryOp::Exp10 => "exp10",
        UnaryOp::Int => "int",
        UnaryOp::Frac => "frac",
        UnaryOp::Sin => "sin",
        UnaryOp::Cos => "cos",
        UnaryOp::Tan => "tan",
        UnaryOp::Not => "bitNot",
    }
}

/// `QCalc` operator code of a record kind. Percent is `%,×` / `%,÷`.
#[must_use]
pub fn code(kind: &RecordKind) -> String {
    match kind {
        RecordKind::Binary(op) => binary_code(*op).into(),
        RecordKind::Unary(op) => unary_code(*op).into(),
        RecordKind::Percent(op) => format!("%,{}", binary_code(*op)),
        RecordKind::Other(c) => c.clone(),
        RecordKind::Formula(_) => "formula".into(),
    }
}

#[must_use]
pub fn kind(code: &str) -> RecordKind {
    use BinaryOp as B;
    use UnaryOp as U;
    let binary = |c: &str| {
        Some(match c {
            "+" => B::Add,
            "-" | "−" => B::Sub,
            "×" | "*" => B::Mul,
            "÷" | "/" => B::Div,
            "pow" => B::Pow,
            "root" => B::Root,
            "mod" => B::Mod,
            "bitSftL" => B::Bit(BitOp::Shl),
            "bitSftR" => B::Bit(BitOp::Shr),
            "bitAnd" => B::Bit(BitOp::And),
            "bitOr" => B::Bit(BitOp::Or),
            "bitXor" => B::Bit(BitOp::Xor),
            "bitNand" => B::Bit(BitOp::Nand),
            "bitNor" => B::Bit(BitOp::Nor),
            "bitXnor" => B::Bit(BitOp::Xnor),
            _ => return None,
        })
    };
    if let Some(op) = code.strip_prefix("%,").and_then(binary) {
        return RecordKind::Percent(op);
    }
    if let Some(op) = binary(code) {
        return RecordKind::Binary(op);
    }
    let unary = match code {
        "pow2" => U::Square,
        "sqrt" => U::Sqrt,
        "rec" => U::Reciprocal,
        "fct" => U::Factorial,
        "exp10" => U::Exp10,
        "int" => U::Int,
        "frac" => U::Frac,
        "sin" => U::Sin,
        "cos" => U::Cos,
        "tan" => U::Tan,
        "bitNot" => U::Not,
        _ => return RecordKind::Other(code.into()),
    };
    RecordKind::Unary(unary)
}

fn field(out: &mut String, v: &str) {
    if v.contains([',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&v.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(v);
    }
}

/// Records (newest first) as CSV, CRLF line ends like Papa.unparse.
#[must_use]
pub fn to_csv(records: &[Record]) -> String {
    let mut out = String::from(HEADER);
    for r in records {
        out.push_str("\r\n");
        let id = r.id.to_string();
        let ts = r.timestamp.to_string();
        let op = code(&r.kind);
        let formula = match &r.kind {
            RecordKind::Formula(f) => f.as_str(),
            _ => "",
        };
        let cells = [
            &id,
            &r.left,
            &op,
            r.argument.as_deref().unwrap_or(""),
            &r.result,
            &r.memo,
            &ts,
            formula,
        ];
        for (i, c) in cells.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            field(&mut out, c);
        }
    }
    out
}

/// RFC 4180 rows: quoted fields, doubled quotes, newlines inside quotes.
fn rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => cell.push(c),
            (false, '"') if cell.is_empty() => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut cell)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}

#[derive(Debug, PartialEq, Eq)]
pub struct CsvError;

impl std::fmt::Display for CsvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Not a QCalc/Glasslet history file")
    }
}

/// Parse a `QCalc` or Glasslet history CSV (newest first). Columns are found
/// by header name, so their order does not matter. Rows without a result
/// are skipped.
///
/// # Errors
///
/// When the text has no header row or lacks the columns a record needs.
pub fn from_csv(text: &str) -> Result<Vec<Record>, CsvError> {
    let mut rows = rows(text).into_iter();
    let header = rows.next().ok_or(CsvError)?;
    let col = |name: &str| header.iter().position(|h| h.trim() == name);
    let (Some(prev), Some(op), Some(res)) =
        (col("previousNumber"), col("operator"), col("resultNumber"))
    else {
        return Err(CsvError);
    };
    let (arg, memo, ts, expr) = (
        col("argumentNumber"),
        col("memo"),
        col("timestamp"),
        col("expression"),
    );
    let get = |row: &Vec<String>, i: Option<usize>| {
        i.and_then(|i| row.get(i)).cloned().unwrap_or_default()
    };
    Ok(rows
        .filter(|row| row.get(res).is_some_and(|r| !r.trim().is_empty()))
        .map(|row| {
            let argument = get(&row, arg);
            let code = get(&row, Some(op));
            let formula = get(&row, expr);
            Record {
                kind: if code == "formula" || (code.is_empty() && !formula.is_empty()) {
                    RecordKind::Formula(formula)
                } else {
                    kind(&code)
                },
                left: get(&row, Some(prev)),
                argument: (!argument.is_empty()).then_some(argument),
                result: get(&row, Some(res)),
                id: 0,
                memo: get(&row, memo),
                timestamp: get(&row, ts).trim().parse().unwrap_or(0),
            }
        })
        .collect())
}

/// Parse a `QCalc` or Glasslet history CSV (newest first), keeping positive
/// unique `id` values when present and otherwise assigning sequential ids
/// oldest-first (`1..=n`).
///
/// # Errors
///
/// When the text has no header row or lacks the columns a record needs.
pub fn from_csv_with_ids(text: &str) -> Result<Vec<Record>, CsvError> {
    let mut rows_iter = rows(text).into_iter();
    let header = rows_iter.next().ok_or(CsvError)?;
    let col = |name: &str| header.iter().position(|h| h.trim() == name);
    let (Some(prev), Some(op), Some(res)) =
        (col("previousNumber"), col("operator"), col("resultNumber"))
    else {
        return Err(CsvError);
    };
    let (id_col, arg, memo, ts, expr) = (
        col("id"),
        col("argumentNumber"),
        col("memo"),
        col("timestamp"),
        col("expression"),
    );
    let get = |row: &Vec<String>, i: Option<usize>| {
        i.and_then(|i| row.get(i)).cloned().unwrap_or_default()
    };
    let mut out: Vec<Record> = rows_iter
        .filter(|row| row.get(res).is_some_and(|r| !r.trim().is_empty()))
        .map(|row| {
            let argument = get(&row, arg);
            let code = get(&row, Some(op));
            let formula = get(&row, expr);
            Record {
                kind: if code == "formula" || (code.is_empty() && !formula.is_empty()) {
                    RecordKind::Formula(formula)
                } else {
                    kind(&code)
                },
                left: get(&row, Some(prev)),
                argument: (!argument.is_empty()).then_some(argument),
                result: get(&row, Some(res)),
                id: get(&row, id_col).trim().parse().unwrap_or(0),
                memo: get(&row, memo),
                timestamp: get(&row, ts).trim().parse().unwrap_or(0),
            }
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let valid_ids = out.iter().all(|r| r.id > 0 && seen.insert(r.id));
    if !valid_ids {
        for (i, r) in out.iter_mut().rev().enumerate() {
            r.id = (i + 1) as u64;
        }
    }
    Ok(out)
}

/// Three-way merge of `local` (e.g. GUI in-memory records) onto `disk` (e.g.
/// `history.csv` modified concurrently by `glasslet-cli`) relative to `base`
/// (the last disk snapshot `local` loaded or saved).
///
/// - External additions, deletions, and memo edits present in `disk` are kept.
/// - Local deletions (present in `base`, absent from `local`) remove that ID.
/// - Local memo edits (changed between `base` and `local`) update that ID.
/// - Local additions (absent from `base`) are inserted without clobbering
///   external records; if an ID collides with an external addition, the local
///   addition gets `max_id + 1`.
/// - Result is ordered newest-first (`timestamp` desc, `id` desc) and capped
///   at [`crate::MAX_RECORDS`].
#[must_use]
pub fn merge_records(base: &[Record], local: &[Record], disk: &[Record]) -> Vec<Record> {
    use std::collections::{HashMap, HashSet};

    let base_by_id: HashMap<u64, &Record> = base.iter().map(|r| (r.id, r)).collect();
    let local_by_id: HashMap<u64, &Record> = local.iter().map(|r| (r.id, r)).collect();

    // Start from `disk`, applying local deletions and local memo edits.
    let mut merged: Vec<Record> = Vec::with_capacity(disk.len() + local.len());
    for d in disk {
        if let Some(b) = base_by_id.get(&d.id) {
            match local_by_id.get(&d.id) {
                None => continue, // deleted locally
                Some(l) => {
                    let mut r = d.clone();
                    if l.memo != b.memo {
                        r.memo.clone_from(&l.memo);
                    }
                    merged.push(r);
                }
            }
        } else {
            // Externally added record: preserve as-is (including its ID).
            merged.push(d.clone());
        }
    }

    let mut used_ids: HashSet<u64> = merged.iter().map(|r| r.id).collect();
    let mut next_id = used_ids.iter().copied().max().unwrap_or(0) + 1;

    // Append records newly created locally (oldest-first so IDs grow with time).
    for l in local.iter().rev() {
        if base_by_id.contains_key(&l.id) {
            continue;
        }
        // Avoid duplicating an identical record already on disk.
        let dup = merged.iter().any(|m| {
            m.timestamp == l.timestamp
                && m.kind == l.kind
                && m.left == l.left
                && m.argument == l.argument
                && m.result == l.result
        });
        if dup {
            continue;
        }
        let mut r = l.clone();
        if r.id == 0 || used_ids.contains(&r.id) {
            r.id = next_id;
            next_id += 1;
        } else {
            next_id = next_id.max(r.id + 1);
        }
        used_ids.insert(r.id);
        merged.push(r);
    }

    merged.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| b.id.cmp(&a.id)));
    merged.truncate(crate::MAX_RECORDS);
    merged
}

/// One record stored in `<config-dir>/calc/trash/history.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashEntry {
    pub deleted_at: i64,
    pub record: Record,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TrashError;

impl std::fmt::Display for TrashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Invalid history trash file")
    }
}

impl std::error::Error for TrashError {}

/// Serialize trashed history entries to a versioned JSON document.
#[must_use]
pub fn trash_to_json(entries: &[TrashEntry]) -> String {
    let items: Vec<Value> = entries
        .iter()
        .map(|e| {
            let formula = match &e.record.kind {
                RecordKind::Formula(f) => f.as_str(),
                _ => "",
            };
            json!({
                "deletedAt": e.deleted_at,
                "record": {
                    "id": e.record.id,
                    "previousNumber": e.record.left,
                    "operator": code(&e.record.kind),
                    "argumentNumber": e.record.argument.as_deref().unwrap_or(""),
                    "resultNumber": e.record.result,
                    "memo": e.record.memo,
                    "timestamp": e.record.timestamp,
                    "expression": formula,
                }
            })
        })
        .collect();
    let doc = json!({
        "schemaVersion": TRASH_SCHEMA_VERSION,
        "app": "glasslet-calc",
        "entries": items,
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// Parse a versioned `trash/history.json` document.
///
/// # Errors
///
/// When the text is not JSON, has another schema version or lacks the list of entries.
pub fn trash_from_json(text: &str) -> Result<Vec<TrashEntry>, TrashError> {
    let v: Value = serde_json::from_str(text).map_err(|_| TrashError)?;
    let ver = v
        .get("schemaVersion")
        .and_then(Value::as_u64)
        .ok_or(TrashError)?;
    if ver != u64::from(TRASH_SCHEMA_VERSION) {
        return Err(TrashError);
    }
    let arr = v
        .get("entries")
        .and_then(Value::as_array)
        .ok_or(TrashError)?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let deleted_at = item.get("deletedAt").and_then(Value::as_i64).unwrap_or(0);
        let rec = item.get("record").ok_or(TrashError)?;
        let s = |k: &str| {
            rec.get(k)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let op = s("operator");
        let expr = s("expression");
        let arg = s("argumentNumber");
        let result = s("resultNumber");
        if result.is_empty() {
            continue;
        }
        out.push(TrashEntry {
            deleted_at,
            record: Record {
                kind: if op == "formula" || (op.is_empty() && !expr.is_empty()) {
                    RecordKind::Formula(expr)
                } else {
                    kind(&op)
                },
                left: s("previousNumber"),
                argument: (!arg.is_empty()).then_some(arg),
                result,
                id: rec.get("id").and_then(Value::as_u64).unwrap_or(0),
                memo: s("memo"),
                timestamp: rec.get("timestamp").and_then(Value::as_i64).unwrap_or(0),
            },
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for c in [
            "+", "-", "×", "÷", "pow", "root", "mod", "pow2", "sqrt", "rec", "fct", "exp10", "int",
            "frac", "sin", "cos", "tan", "%,×", "%,÷", "bitAnd", "bitNot", "bitSftL", "bitXnor",
            "fooBar",
        ] {
            assert_eq!(code(&kind(c)), c);
        }
    }

    #[test]
    fn csv_round_trip_with_quotes() {
        let r = Record {
            kind: RecordKind::Percent(BinaryOp::Mul),
            left: "50".into(),
            argument: Some("10".into()),
            result: "5".into(),
            id: 0, // ids are reassigned on load
            memo: "tip, \"lunch\"\nsecond line".into(),
            timestamp: 1_700_000_000_000,
        };
        let u = Record {
            kind: RecordKind::Unary(UnaryOp::Sqrt),
            argument: None,
            memo: String::new(),
            ..r.clone()
        };
        let f = Record {
            kind: RecordKind::Formula("sqrt(4), \"x\"".into()),
            left: String::new(),
            argument: None,
            ..r.clone()
        };
        let csv = to_csv(&[r.clone(), u.clone(), f.clone()]);
        assert!(csv.starts_with(HEADER));
        assert_eq!(from_csv(&csv).unwrap(), vec![r, u, f]);
    }

    #[test]
    fn qcalc_export_imports() {
        // As Papa.unparse writes QCalc 0.13 records.
        let csv = "id,previousNumber,operator,argumentNumber,resultNumber,memo,timestamp\r\n\
                   3,12,+,3,15,,1731400000000\r\n\
                   2,9,sqrt,,3,root,1731300000000\r\n\
                   1,5,future,3,1,,1731200000000";
        let rs = from_csv(csv).unwrap();
        assert_eq!(rs.len(), 3);
        assert_eq!(rs[0].expression(), "12 + 3");
        assert_eq!(rs[1].kind, RecordKind::Unary(UnaryOp::Sqrt));
        assert_eq!(rs[1].memo, "root");
        assert_eq!(rs[2].kind, RecordKind::Other("future".into()));
        assert_eq!(rs[2].timestamp, 1_731_200_000_000);
        assert_eq!(from_csv("a,b\n1,2"), Err(CsvError));
        assert_eq!(from_csv(""), Err(CsvError));
    }

    #[test]
    fn trash_json_versioned_round_trip() {
        let entries = vec![
            TrashEntry {
                deleted_at: 1_700_000_005_000,
                record: Record {
                    kind: RecordKind::Binary(BinaryOp::Add),
                    left: "12".into(),
                    argument: Some("3".into()),
                    result: "15".into(),
                    id: 7,
                    memo: "sum".into(),
                    timestamp: 1_700_000_000_000,
                },
            },
            TrashEntry {
                deleted_at: 1_700_000_006_000,
                record: Record {
                    kind: RecordKind::Formula("2^64+1".into()),
                    left: String::new(),
                    argument: None,
                    result: "18446744073709551617".into(),
                    id: 8,
                    memo: String::new(),
                    timestamp: 1_700_000_001_000,
                },
            },
        ];
        let json_text = trash_to_json(&entries);
        assert!(json_text.contains("\"schemaVersion\": 1"));
        assert_eq!(trash_from_json(&json_text).unwrap(), entries);
        assert_eq!(
            trash_from_json(r#"{"schemaVersion":99,"entries":[]}"#),
            Err(TrashError)
        );
        assert_eq!(trash_from_json("{}"), Err(TrashError));
    }

    #[test]
    fn merge_records_keeps_concurrent_cli_and_gui_writes_and_preserves_ids() {
        let mk = |id, expr: &str, res: &str, ts, memo: &str| Record {
            kind: RecordKind::Formula(expr.into()),
            left: String::new(),
            argument: None,
            result: res.into(),
            id,
            memo: memo.into(),
            timestamp: ts,
        };
        let base = vec![mk(1, "1+1", "2", 1000, "")];
        // CLI added id=2 ("100+1"=101) to disk.
        let disk = vec![
            mk(2, "100+1", "101", 2000, "cli"),
            mk(1, "1+1", "2", 1000, ""),
        ];
        // Before GUI reloaded, GUI also added a record (locally id=2, "5+5"=10)
        // and edited memo on id=1.
        let local = vec![
            mk(2, "5+5", "10", 2500, "gui"),
            mk(1, "1+1", "2", 1000, "edited"),
        ];

        let merged = merge_records(&base, &local, &disk);
        assert_eq!(merged.len(), 3);
        // Newest first: GUI's record reassigned to id=3; CLI's id=2 stays id=2!
        assert_eq!((merged[0].id, merged[0].result.as_str()), (3, "10"));
        assert_eq!(
            (
                merged[1].id,
                merged[1].result.as_str(),
                merged[1].memo.as_str()
            ),
            (2, "101", "cli")
        );
        assert_eq!((merged[2].id, merged[2].memo.as_str()), (1, "edited"));

        // Local deletion of id=1 removes id=1 while keeping CLI's id=2.
        let local_del = vec![];
        let merged_del = merge_records(&base, &local_del, &disk);
        assert_eq!(merged_del.len(), 1);
        assert_eq!(merged_del[0].id, 2);
    }
}
