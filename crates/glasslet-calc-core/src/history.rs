//! History in QCalc's CSV format (`useRecordManager.ts`), used both for
//! export/import and for Glasslet's own `history.csv`:
//! `id,previousNumber,operator,argumentNumber,resultNumber,memo,timestamp`,
//! newest first. Operator codes are QCalc's `Operator` enum values.

use crate::radix::BitOp;
use crate::{BinaryOp, Record, RecordKind, UnaryOp};

/// QCalc's columns, then `expression` (formula text), which QCalc's
/// importer ignores.
const HEADER: &str = "id,previousNumber,operator,argumentNumber,resultNumber,memo,timestamp,expression";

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

/// QCalc operator code of a record kind. Percent is `%,×` / `%,÷`.
pub fn code(kind: &RecordKind) -> String {
    match kind {
        RecordKind::Binary(op) => binary_code(*op).into(),
        RecordKind::Unary(op) => unary_code(*op).into(),
        RecordKind::Percent(op) => format!("%,{}", binary_code(*op)),
        RecordKind::Other(c) => c.clone(),
        RecordKind::Formula(_) => "formula".into(),
    }
}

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
        let cells = [&id, &r.left, &op, r.argument.as_deref().unwrap_or(""), &r.result, &r.memo, &ts, formula];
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

/// Parse a QCalc or Glasslet history CSV (newest first). Columns are found
/// by header name, so their order does not matter. Rows without a result
/// are skipped.
pub fn from_csv(text: &str) -> Result<Vec<Record>, CsvError> {
    let mut rows = rows(text).into_iter();
    let header = rows.next().ok_or(CsvError)?;
    let col = |name: &str| header.iter().position(|h| h.trim() == name);
    let (prev, op, res) = match (col("previousNumber"), col("operator"), col("resultNumber")) {
        (Some(p), Some(o), Some(r)) => (p, o, r),
        _ => return Err(CsvError),
    };
    let (arg, memo, ts, expr) = (col("argumentNumber"), col("memo"), col("timestamp"), col("expression"));
    let get = |row: &Vec<String>, i: Option<usize>| i.and_then(|i| row.get(i)).cloned().unwrap_or_default();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_round_trip() {
        for c in ["+", "-", "×", "÷", "pow", "root", "mod", "pow2", "sqrt", "rec", "fct", "exp10", "int", "frac", "sin", "cos", "tan", "%,×", "%,÷", "bitAnd", "bitNot", "bitSftL", "bitXnor", "fooBar"] {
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
        let u = Record { kind: RecordKind::Unary(UnaryOp::Sqrt), argument: None, memo: String::new(), ..r.clone() };
        let f = Record { kind: RecordKind::Formula("sqrt(4), \"x\"".into()), left: String::new(), argument: None, ..r.clone() };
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
}
