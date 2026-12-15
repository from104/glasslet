//! `glasslet-cli calc` subcommand backed by `glasslet-calc-core`.

use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use glasslet_calc_core::currency::{self, Rates};
use glasslet_calc_core::format::{NumberFormat, Prefs};
use glasslet_calc_core::formula::{self, Scope};
use glasslet_calc_core::history::{self, TrashEntry};
use glasslet_calc_core::radix::{self, BitOp};
use glasslet_calc_core::units;
use glasslet_calc_core::{
    BigDecimal, Calculator, MAX_RECORDS, MemoryOp, Record, RecordKind, RoundingMode,
};
use glasslet_shell::paths::{DirLock, app_config_dir_in, config_root_or, write_atomic};
use glasslet_shell::time::{datetime, now_ms};
use serde_json::{Value, json};

use crate::cli::{
    CliError, CliResult, GlobalOpts, is_flag, is_help, print_out, read_stdin_all,
    read_stdin_if_piped,
};

const SETTINGS: &str = "settings.json";
const HISTORY: &str = "history.csv";
const RATES: &str = "rates.json";
const LEGACY: &[&str] = &[SETTINGS, HISTORY, RATES];

const CALC_HELP: &str = "\
Usage:
  glasslet-cli calc <EXPR> [OPTIONS]
  glasslet-cli calc eval <EXPR> [OPTIONS]
  glasslet-cli calc unit <VALUE> <FROM> <TO> [OPTIONS]
  glasslet-cli calc unit ls [CATEGORY]
  glasslet-cli calc cur <AMOUNT> <FROM> <TO> [OPTIONS]
  glasslet-cli calc cur update
  glasslet-cli calc cur ls [--search <QUERY>]
  glasslet-cli calc radix <VALUE> [--from <BASE>] [--to <BASE>] [OPTIONS]
  glasslet-cli calc radix bit <OP> <A> [B] [OPTIONS]
  glasslet-cli calc history [ls|show|memo|rm|clear|trash|restore|export|import]
  glasslet-cli calc memory [get|set|clear|add|sub|mul|div]
  glasslet-cli calc functions

Evaluate options:
  -s, --save               Save calculation to history.csv and currentNumber
  -m, --memo <TEXT>        Memo for saved record (implies --save)
      --places <N>         Round output to N decimal places (half-even)
      --format             Format with saved NumberFormat settings
      --current <NUM>      Override '@' (current number)
      --memory <NUM>       Override '$' (memory value)
      --lines              Evaluate each non-empty line from stdin

Global options:
      --json               Machine-readable JSON output
      --config-dir <DIR>   Override Glasslet Suite config root
  -h, --help               Show this help";

pub fn run(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    if args.is_empty() {
        if let Some(piped) = read_stdin_if_piped()? {
            return run_eval(&[piped], opts);
        }
        return Err(CliError::usage(
            "Missing calc expression or subcommand (try `glasslet-cli calc --help`)",
        ));
    }

    if args.len() == 1 && is_help(&args[0]) {
        println!("{CALC_HELP}");
        return Ok(());
    }

    match args[0].as_str() {
        "eval" => run_eval(&args[1..], opts),
        "unit" | "units" => run_unit(&args[1..], opts),
        "cur" | "currency" => run_currency(&args[1..], opts),
        "radix" | "base" => run_radix(&args[1..], opts),
        "history" | "hist" => run_history(&args[1..], opts),
        "memory" | "mem" => run_memory(&args[1..], opts),
        "functions" | "fn" => run_functions(&args[1..], opts),
        _ => run_eval(args, opts),
    }
}

// ---- storage helpers -----------------------------------------------------

fn calc_dir(opts: &GlobalOpts) -> CliResult<PathBuf> {
    let root = config_root_or(opts.config_dir.as_deref())
        .ok_or_else(|| CliError::err("Could not determine config directory (pass --config-dir)"))?;
    Ok(app_config_dir_in(&root, "calc", LEGACY))
}

fn load_prefs(dir: &Path) -> Prefs {
    let mut prefs = Prefs::default();
    if let Ok(text) = fs::read_to_string(dir.join(SETTINGS)) {
        let _ = prefs.merge_json(&text);
    }
    prefs
}

/// Load `settings.json` before modifying it. Returns defaults only when the
/// file does not exist; refuses to overwrite an unreadable or corrupted file.
fn load_prefs_for_write(dir: &Path) -> CliResult<Prefs> {
    let path = dir.join(SETTINGS);
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Prefs::default()),
        Err(e) => {
            return Err(CliError::err(format!(
                "Failed to read {} (refusing to overwrite): {e}",
                path.display()
            )));
        }
    };
    let mut prefs = Prefs::default();
    prefs.merge_json(&text).map_err(|_| {
        CliError::err(format!(
            "{} is invalid or corrupted (refusing to overwrite with defaults)",
            path.display()
        ))
    })?;
    Ok(prefs)
}

/// True when a `-...` token in `calc` looks like a negated math expression
/// (e.g. `-pi`, `-sin(30)`, `-e`, `-sqrt(9)`, `-2^8`) rather than a CLI flag.
fn looks_like_negative_expr(arg: &str) -> bool {
    if arg.starts_with("--") || matches!(arg, "-s" | "-m" | "-h") {
        return false;
    }
    let Some(rest) = arg.strip_prefix('-') else {
        return false;
    };
    let Some(first) = rest.chars().next() else {
        return false; // bare "-" means stdin
    };
    if first.is_ascii_digit() || matches!(first, '.' | '(' | '@' | '$' | 'π') {
        return true;
    }
    let ident: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if matches!(ident.as_str(), "pi" | "PI" | "e" | "E" | "phi" | "tau")
        || formula::FUNCTIONS
            .iter()
            .any(|&(name, _, _, _)| name == ident)
    {
        return true;
    }
    rest.chars().any(|c| {
        matches!(
            c,
            '+' | '-' | '*' | '/' | '^' | '%' | '!' | '(' | ')' | '×' | '÷' | '−'
        )
    })
}

/// True when a `-...` token in `calc radix` looks like a negative radix literal
/// (e.g. `-ff`, `-0xFF`, `-101`) rather than a radix flag.
fn looks_like_negative_radix(arg: &str) -> bool {
    if arg.starts_with("--") || matches!(arg, "-f" | "-t" | "-h" | "-w") {
        return false;
    }
    let Some(rest) = arg.strip_prefix('-') else {
        return false;
    };
    let body = rest
        .strip_prefix("0x")
        .or_else(|| rest.strip_prefix("0X"))
        .or_else(|| rest.strip_prefix("0b"))
        .or_else(|| rest.strip_prefix("0B"))
        .or_else(|| rest.strip_prefix("0o"))
        .or_else(|| rest.strip_prefix("0O"))
        .unwrap_or(rest);
    !body.is_empty() && body.chars().all(|c| c.is_ascii_hexdigit() || c == '.')
}

fn load_history(dir: &Path) -> CliResult<Vec<Record>> {
    let path = dir.join(HISTORY);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| CliError::err(format!("Failed to read history: {e}")))?;
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    history::from_csv_with_ids(&text).map_err(|e| CliError::err(e.to_string()))
}

fn save_history(dir: &Path, records: &[Record]) -> CliResult<()> {
    write_atomic(&dir.join(HISTORY), &history::to_csv(records))
        .map_err(|e| CliError::err(format!("Failed to write history: {e}")))
}

fn trash_path(dir: &Path) -> PathBuf {
    dir.join("trash").join("history.json")
}

fn load_trash(dir: &Path) -> CliResult<Vec<TrashEntry>> {
    let path = trash_path(dir);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&path)
        .map_err(|e| CliError::err(format!("Failed to read trash: {e}")))?;
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    history::trash_from_json(&text).map_err(|e| CliError::err(e.to_string()))
}

fn save_trash(dir: &Path, entries: &[TrashEntry]) -> CliResult<()> {
    write_atomic(&trash_path(dir), &history::trash_to_json(entries))
        .map_err(|e| CliError::err(format!("Failed to write trash: {e}")))
}

fn parse_decimal(s: &str, label: &str) -> CliResult<BigDecimal> {
    let cleaned = s.trim().replace(',', "");
    BigDecimal::from_str(&cleaned).map_err(|_| CliError::usage(format!("Invalid {label}: '{s}'")))
}

fn format_output(
    raw: &str,
    places: Option<u32>,
    use_prefs_format: bool,
    prefs_fmt: NumberFormat,
) -> String {
    if let Some(p) = places {
        let n = BigDecimal::from_str(raw).unwrap_or_default();
        let r = n.with_scale_round(i64::from(p), RoundingMode::HalfEven);
        let s = r.to_plain_string();
        let s = if s.starts_with('-') && s.trim_start_matches(['-', '0', '.']).is_empty() {
            s[1..].to_string()
        } else {
            s
        };
        if use_prefs_format {
            prefs_fmt.group(&s)
        } else {
            s
        }
    } else if use_prefs_format {
        prefs_fmt.number(raw)
    } else {
        raw.to_string()
    }
}

// ---- calc eval -----------------------------------------------------------

fn run_eval(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut save = false;
    let mut memo = String::new();
    let mut places: Option<u32> = None;
    let mut use_format = false;
    let mut current_override: Option<String> = None;
    let mut memory_override: Option<String> = None;
    let mut lines_mode = false;
    let mut expr_parts: Vec<String> = Vec::new();
    let mut passthrough = false;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if !passthrough && a == "--" {
            passthrough = true;
            i += 1;
            continue;
        }
        if !passthrough && is_help(a) {
            println!("{CALC_HELP}");
            return Ok(());
        }
        if !passthrough && is_flag(a) && !looks_like_negative_expr(a) {
            match a.as_str() {
                "-s" | "--save" => save = true,
                "-m" | "--memo" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--memo requires text"))?;
                    memo = v.clone();
                    save = true;
                    i += 1;
                }
                "--places" | "--precision" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--places requires a number"))?;
                    places = Some(
                        v.parse::<u32>()
                            .map_err(|_| CliError::usage(format!("Invalid --places: '{v}'")))?,
                    );
                    i += 1;
                }
                "--format" => use_format = true,
                "--current" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--current requires a number"))?;
                    current_override = Some(v.clone());
                    i += 1;
                }
                "--memory" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--memory requires a number"))?;
                    memory_override = Some(v.clone());
                    i += 1;
                }
                "--lines" => lines_mode = true,
                _ => return Err(CliError::usage(format!("Unknown option for calc: {a}"))),
            }
        } else {
            expr_parts.push(a.clone());
        }
        i += 1;
    }

    let raw_input = if expr_parts.is_empty() {
        read_stdin_if_piped()?.ok_or_else(|| {
            CliError::usage("Missing expression (pass an expression or pipe via stdin)")
        })?
    } else if expr_parts.len() == 1 && expr_parts[0] == "-" {
        read_stdin_all()?
    } else {
        expr_parts.join(" ")
    };

    let dir = calc_dir(opts)?;
    let prefs = load_prefs(&dir);
    let current = match current_override {
        Some(s) => parse_decimal(&s, "current value")?,
        None => prefs
            .current
            .as_deref()
            .and_then(|s| BigDecimal::from_str(s).ok())
            .unwrap_or_default(),
    };
    let memory = match memory_override {
        Some(s) => Some(parse_decimal(&s, "memory value")?),
        None => prefs
            .memory
            .as_deref()
            .and_then(|s| BigDecimal::from_str(s).ok()),
    };

    if lines_mode {
        let mut results_json = Vec::new();
        let mut plain_lines = Vec::new();
        let mut cur = current;
        for line in raw_input.lines() {
            let expr = line.trim();
            if expr.is_empty() {
                continue;
            }
            let scope = Scope {
                current: &cur,
                memory: memory.as_ref(),
            };
            let val = formula::evaluate(expr, &scope).map_err(|e| CliError::err(e.to_string()))?;
            let exact = glasslet_calc_core::plain_number(&val);
            let shown = format_output(&exact, places, use_format, prefs.format);
            let mut item = json!({ "expression": expr, "result": exact });
            if places.is_some() || use_format {
                item["formatted"] = json!(shown);
            }
            if save {
                let id = append_formula_record(&dir, expr, &exact, &memo)?;
                item["saved"] = json!(true);
                item["id"] = json!(id);
            }
            cur = val;
            results_json.push(item);
            plain_lines.push(shown);
        }
        print_out(opts, &Value::Array(results_json), &plain_lines.join("\n"));
        return Ok(());
    }

    let expr = raw_input.trim();
    if expr.is_empty() {
        return Err(CliError::usage("Expression is empty"));
    }
    let scope = Scope {
        current: &current,
        memory: memory.as_ref(),
    };
    let val = formula::evaluate(expr, &scope).map_err(|e| CliError::err(e.to_string()))?;
    let exact = glasslet_calc_core::plain_number(&val);
    let shown = format_output(&exact, places, use_format, prefs.format);

    let mut out = json!({
        "expression": expr,
        "result": exact,
    });
    if places.is_some() || use_format {
        out["formatted"] = json!(shown);
    }
    if save {
        let id = append_formula_record(&dir, expr, &exact, &memo)?;
        out["saved"] = json!(true);
        out["id"] = json!(id);
    }
    print_out(opts, &out, &shown);
    Ok(())
}

fn append_formula_record(dir: &Path, expr: &str, result: &str, memo: &str) -> CliResult<u64> {
    let _lock = DirLock::acquire(dir)
        .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;
    let mut prefs = load_prefs_for_write(dir)?;
    let mut records = load_history(dir)?;
    let next_id = records.iter().map(|r| r.id).max().unwrap_or(0) + 1;
    records.insert(
        0,
        Record {
            kind: RecordKind::Formula(expr.to_string()),
            left: String::new(),
            argument: None,
            result: result.to_string(),
            id: next_id,
            memo: memo.trim().to_string(),
            timestamp: now_ms(),
        },
    );
    records.truncate(MAX_RECORDS);
    save_history(dir, &records)?;

    prefs.current = Some(result.to_string());
    write_atomic(&dir.join(SETTINGS), &prefs.to_json(None))
        .map_err(|e| CliError::err(format!("Failed to write settings: {e}")))?;
    Ok(next_id)
}

// ---- calc unit -----------------------------------------------------------

const UNIT_HELP: &str = "\
Usage:
  glasslet-cli calc unit <VALUE> <FROM> <TO> [OPTIONS]
  glasslet-cli calc unit ls [CATEGORY]

Options:
  -c, --category <CAT>     Unit category (disambiguates units like 'm')
      --places <N>         Round output to N decimal places (half-even)
      --format             Format with saved NumberFormat settings
      --with-unit          Append target unit id to plain text output
  -h, --help               Show this help";

fn run_unit(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    if args.first().is_some_and(|a| is_help(a)) {
        println!("{UNIT_HELP}");
        return Ok(());
    }
    if args
        .first()
        .is_some_and(|a| matches!(a.as_str(), "ls" | "list"))
    {
        return run_unit_list(&args[1..], opts);
    }

    let mut category: Option<String> = None;
    let mut places: Option<u32> = None;
    let mut use_format = false;
    let mut with_unit = false;
    let mut pos: Vec<String> = Vec::new();
    let mut passthrough = false;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if !passthrough && a == "--" {
            passthrough = true;
            i += 1;
            continue;
        }
        if !passthrough && is_help(a) {
            println!("{UNIT_HELP}");
            return Ok(());
        }
        if !passthrough && is_flag(a) {
            match a.as_str() {
                "-c" | "--category" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--category requires a name"))?;
                    category = Some(v.clone());
                    i += 1;
                }
                "--places" | "--precision" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--places requires a number"))?;
                    places = Some(
                        v.parse::<u32>()
                            .map_err(|_| CliError::usage(format!("Invalid --places: '{v}'")))?,
                    );
                    i += 1;
                }
                "--format" => use_format = true,
                "--with-unit" => with_unit = true,
                _ => {
                    return Err(CliError::usage(format!(
                        "Unknown option for calc unit: {a}"
                    )));
                }
            }
        } else {
            pos.push(a.clone());
        }
        i += 1;
    }

    let (val_str, from_q, to_q) = match pos.as_slice() {
        [v, f, t] if v == "-" => (read_stdin_all()?, f.as_str(), t.as_str()),
        [v, f, t] => (v.clone(), f.as_str(), t.as_str()),
        [f, t] => {
            let v = read_stdin_if_piped()?.ok_or_else(|| {
                CliError::usage("Usage: glasslet-cli calc unit <VALUE> <FROM> <TO>")
            })?;
            (v, f.as_str(), t.as_str())
        }
        _ => {
            return Err(CliError::usage(
                "Usage: glasslet-cli calc unit <VALUE> <FROM> <TO>",
            ));
        }
    };

    let amount = parse_decimal(&val_str, "value")?;
    let (cat, from_u, to_u) = units::resolve_pair(category.as_deref(), from_q, to_q)
        .map_err(|e| CliError::err(e.to_string()))?;
    let converted = units::convert(cat.id, from_u.id, to_u.id, &amount)
        .map_err(|e| CliError::err(e.to_string()))?;
    let exact = glasslet_calc_core::plain_number(&converted);
    let prefs = calc_dir(opts).map(|d| load_prefs(&d)).unwrap_or_default();
    let shown = format_output(&exact, places, use_format, prefs.format);
    let plain = if with_unit {
        format!("{shown} {}", to_u.id)
    } else {
        shown.clone()
    };

    let mut out = json!({
        "category": cat.id,
        "from": from_u.id,
        "to": to_u.id,
        "input": glasslet_calc_core::plain_number(&amount),
        "result": exact,
    });
    if places.is_some() || use_format {
        out["formatted"] = json!(shown);
    }
    print_out(opts, &out, &plain);
    Ok(())
}

fn run_unit_list(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    if args.len() > 1 {
        return Err(CliError::usage(
            "Usage: glasslet-cli calc unit ls [CATEGORY]",
        ));
    }
    if let Some(cat_q) = args.first() {
        let cat = units::find_category(cat_q)
            .ok_or_else(|| CliError::err(format!("Unknown unit category: {cat_q}")))?;
        let items: Vec<Value> = cat
            .units
            .iter()
            .map(|u| json!({ "id": u.id, "description": u.desc }))
            .collect();
        let plain = cat
            .units
            .iter()
            .map(|u| format!("{}\t{}", u.id, u.desc))
            .collect::<Vec<_>>()
            .join("\n");
        print_out(
            opts,
            &json!({ "category": cat.id, "name": cat.name, "units": items }),
            &plain,
        );
    } else {
        let items: Vec<Value> = units::CATEGORIES
            .iter()
            .map(|c| json!({ "id": c.id, "name": c.name, "count": c.units.len() }))
            .collect();
        let plain = units::CATEGORIES
            .iter()
            .map(|c| format!("{}\t{}\t({})", c.id, c.name, c.units.len()))
            .collect::<Vec<_>>()
            .join("\n");
        print_out(
            opts,
            &json!({ "v": 1, "categories": items, "items": items }),
            &plain,
        );
    }
    Ok(())
}

// ---- calc cur ------------------------------------------------------------

const CUR_HELP: &str = "\
Usage:
  glasslet-cli calc cur <AMOUNT> <FROM> <TO> [OPTIONS]
  glasslet-cli calc cur rate <FROM> <TO> [OPTIONS]
  glasslet-cli calc cur update
  glasslet-cli calc cur ls [--search <QUERY>]

Options:
      --update             Fetch latest rates (Frankfurter + fawazahmed0)
      --offline            Use only cached/built-in rates (no network)
      --places <N>         Round output to N decimal places (half-even)
      --format             Format with saved NumberFormat settings
      --symbol             Prepend currency symbol to plain text output
  -h, --help               Show this help";

fn load_rates(dir: &Path) -> (Rates, &'static str) {
    if let Ok(text) = fs::read_to_string(dir.join(RATES))
        && let Some(r) = Rates::from_json(&text)
    {
        return (r, "cached");
    }
    (Rates::default(), "builtin")
}

fn fetch_rates_sync() -> CliResult<Rates> {
    // The system TLS and its own roots (DEVELOP-en.md "HTTPS roots").
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let get = |url: &str| -> Option<String> {
        agent.get(url).call().ok()?.body_mut().read_to_string().ok()
    };
    let fr = get(currency::FRANKFURTER_URL).and_then(|t| currency::parse_frankfurter(&t));
    let fa = get(currency::FAWAZAHMED0_URL)
        .or_else(|| get(currency::FAWAZAHMED0_FALLBACK_URL))
        .and_then(|t| currency::parse_fawazahmed0(&t));
    Rates::merge(fr, fa, now_ms())
        .ok_or_else(|| CliError::err("Failed to fetch exchange rates from network"))
}

fn save_rates(dir: &Path, rates: &Rates) -> CliResult<()> {
    let _lock = DirLock::acquire(dir)
        .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;
    write_atomic(&dir.join(RATES), &rates.to_json())
        .map_err(|e| CliError::err(format!("Failed to write rates: {e}")))
}

fn run_currency(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    if args.first().is_some_and(|a| is_help(a)) {
        println!("{CUR_HELP}");
        return Ok(());
    }
    match args.first().map(String::as_str) {
        Some("update") => run_currency_update(opts),
        Some("ls" | "list") => run_currency_list(&args[1..], opts),
        Some("rate") => {
            let mut forwarded = vec!["1".to_string()];
            forwarded.extend_from_slice(&args[1..]);
            run_currency_convert(&forwarded, opts)
        }
        _ => run_currency_convert(args, opts),
    }
}

fn run_currency_update(opts: &GlobalOpts) -> CliResult<()> {
    let dir = calc_dir(opts)?;
    let rates = fetch_rates_sync()?;
    save_rates(&dir, &rates)?;
    let out = json!({
        "updated": true,
        "count": rates.rates.len(),
        "fetchedAt": rates.fetched_at,
        "path": dir.join(RATES).to_string_lossy(),
    });
    let plain = format!(
        "Updated {} currency rates ({})",
        rates.rates.len(),
        datetime(rates.fetched_at)
    );
    print_out(opts, &out, &plain);
    Ok(())
}

fn run_currency_list(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut query: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--search" | "-q" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| CliError::usage("--search requires a query"))?;
                query = Some(v.to_lowercase());
                i += 2;
            }
            a if is_help(a) => {
                println!("{CUR_HELP}");
                return Ok(());
            }
            other => {
                return Err(CliError::usage(format!(
                    "Unknown argument for calc cur ls: {other}"
                )));
            }
        }
    }
    let dir = calc_dir(opts)?;
    let (rates, source) = load_rates(&dir);
    let mut items = Vec::new();
    let mut lines = Vec::new();
    for &(code, name, sym, _) in rates.available() {
        if let Some(q) = &query
            && !code.to_lowercase().contains(q)
            && !name.to_lowercase().contains(q)
        {
            continue;
        }
        let rate = rates.rates.get(code).cloned().unwrap_or_default();
        items.push(json!({ "code": code, "name": name, "symbol": sym, "perEur": rate }));
        lines.push(format!("{code}\t{sym}\t{name}\t{rate}"));
    }
    print_out(
        opts,
        &json!({ "v": 1, "source": source, "fetchedAt": rates.fetched_at, "currencies": items, "items": items }),
        &lines.join("\n"),
    );
    Ok(())
}

fn run_currency_convert(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut update = false;
    let mut offline = false;
    let mut places: Option<u32> = None;
    let mut use_format = false;
    let mut show_symbol = false;
    let mut pos: Vec<String> = Vec::new();
    let mut passthrough = false;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if !passthrough && a == "--" {
            passthrough = true;
            i += 1;
            continue;
        }
        if !passthrough && is_help(a) {
            println!("{CUR_HELP}");
            return Ok(());
        }
        if !passthrough && is_flag(a) {
            match a.as_str() {
                "--update" => update = true,
                "--offline" => offline = true,
                "--places" | "--precision" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--places requires a number"))?;
                    places = Some(
                        v.parse::<u32>()
                            .map_err(|_| CliError::usage(format!("Invalid --places: '{v}'")))?,
                    );
                    i += 1;
                }
                "--format" => use_format = true,
                "--symbol" => show_symbol = true,
                _ => return Err(CliError::usage(format!("Unknown option for calc cur: {a}"))),
            }
        } else {
            pos.push(a.clone());
        }
        i += 1;
    }

    let (val_str, from_raw, to_raw) = match pos.as_slice() {
        [v, f, t] if v == "-" => (read_stdin_all()?, f.as_str(), t.as_str()),
        [v, f, t] => (v.clone(), f.as_str(), t.as_str()),
        [f, t] => {
            let v = read_stdin_if_piped()?.ok_or_else(|| {
                CliError::usage("Usage: glasslet-cli calc cur <AMOUNT> <FROM> <TO>")
            })?;
            (v, f.as_str(), t.as_str())
        }
        _ => {
            return Err(CliError::usage(
                "Usage: glasslet-cli calc cur <AMOUNT> <FROM> <TO>",
            ));
        }
    };

    let amount = parse_decimal(&val_str, "amount")?;
    let from = from_raw.to_uppercase();
    let to = to_raw.to_uppercase();
    if currency::info(&from).is_none() {
        return Err(CliError::err(format!("Unknown currency: '{from_raw}'")));
    }
    let Some((_, _, to_sym)) = currency::info(&to) else {
        return Err(CliError::err(format!("Unknown currency: '{to_raw}'")));
    };

    let dir = calc_dir(opts)?;
    let (rates, source) = if update && !offline {
        let r = fetch_rates_sync()?;
        let _ = save_rates(&dir, &r);
        (r, "fetched")
    } else {
        load_rates(&dir)
    };

    let converted = rates
        .convert(&amount, &from, &to)
        .map_err(|e| CliError::err(e.to_string()))?;
    let unit_rate = rates
        .convert(&BigDecimal::from(1), &from, &to)
        .map_err(|e| CliError::err(e.to_string()))?;
    let exact = glasslet_calc_core::plain_number(&converted);
    let rate_str = glasslet_calc_core::plain_number(&unit_rate);
    let prefs = load_prefs(&dir);
    let shown = format_output(&exact, places, use_format, prefs.format);
    let plain = if show_symbol {
        format!("{to_sym}{shown}")
    } else {
        shown.clone()
    };

    let mut out = json!({
        "from": from,
        "to": to,
        "symbol": to_sym,
        "input": glasslet_calc_core::plain_number(&amount),
        "result": exact,
        "rate": rate_str,
        "source": source,
        "fetchedAt": rates.fetched_at,
    });
    if source == "builtin" {
        out["fallbackDate"] = json!(currency::FALLBACK_DATE);
        if !opts.json {
            let date = currency::FALLBACK_DATE
                .split('T')
                .next()
                .unwrap_or(currency::FALLBACK_DATE);
            eprintln!(
                "note: using built-in fallback rates ({date}); run 'glasslet-cli calc cur update' to refresh"
            );
        }
    }
    if places.is_some() || use_format {
        out["formatted"] = json!(shown);
    }
    print_out(opts, &out, &plain);
    Ok(())
}

// ---- calc radix ----------------------------------------------------------

const RADIX_HELP: &str = "\
Usage:
  glasslet-cli calc radix <VALUE> [--from <BASE>] [--to <BASE>] [OPTIONS]
  glasslet-cli calc radix bit <OP> <A> [B] [--from <BASE>] [--to <BASE>] [--word <BITS>]

Bases: 2|bin, 8|oct, 10|dec, 16|hex (auto-detected from 0x/0b/0o or hex digits if omitted)
Bit ops: and, or, xor, not, nand, nor, xnor, shl (<<), shr (>>)
Word sizes: 0 (unlimited), 4, 8, 16, 32 (default), 64

Options:
  -f, --from <BASE>        Input base
  -t, --to <BASE>          Target base (omit or pass --all to show all four bases)
      --all                Show all four bases (bin, oct, dec, hex)
      --prefix             Prefix result with 0b / 0o / 0x
      --suffix             Suffix result with ₂ / ₈ / ₁₀ / ₁₆
  -w, --word <BITS>        Word size for bit ops (0, 4, 8, 16, 32, 64)
  -h, --help               Show this help";

fn parse_base(s: &str) -> CliResult<u32> {
    let lower = s.to_lowercase();
    match lower.as_str() {
        "2" | "bin" | "binary" => Ok(2),
        "8" | "oct" | "octal" => Ok(8),
        "10" | "dec" | "decimal" => Ok(10),
        "16" | "hex" | "hexadecimal" => Ok(16),
        _ => Err(CliError::usage(format!(
            "Invalid base '{s}' (expected 2/bin, 8/oct, 10/dec, 16/hex)"
        ))),
    }
}

/// Detect base from `0x`/`0b`/`0o` prefix or hex letters `a-f`, returning
/// `(base, stripped_value)`.
fn detect_and_strip_radix(raw: &str, explicit: Option<u32>) -> (u32, String) {
    let s = raw.trim();
    let (neg, body) = s.strip_prefix('-').map_or((false, s), |b| (true, b));
    let (detected, rest) =
        if let Some(r) = body.strip_prefix("0x").or_else(|| body.strip_prefix("0X")) {
            (Some(16), r)
        } else if let Some(r) = body.strip_prefix("0b").or_else(|| body.strip_prefix("0B")) {
            (Some(2), r)
        } else if let Some(r) = body.strip_prefix("0o").or_else(|| body.strip_prefix("0O")) {
            (Some(8), r)
        } else {
            (None, body)
        };
    let base = match (explicit, detected) {
        (Some(b), Some(d)) if b == d => b,
        (Some(b), _) => b,
        (None, Some(d)) => d,
        (None, None) => {
            if body.chars().any(|c| matches!(c, 'a'..='f' | 'A'..='F')) {
                16
            } else {
                10
            }
        }
    };
    let clean = match (explicit, detected) {
        (Some(b), Some(d)) if b != d => body,
        _ => rest,
    };
    let out = if neg {
        format!("-{clean}")
    } else {
        clean.to_string()
    };
    (base, out)
}

fn mark_radix(text: &str, base: u32, prefix: bool, suffix: bool) -> String {
    if prefix {
        let (sign, body) = text.strip_prefix('-').map_or(("", text), |b| ("-", b));
        format!("{sign}{}{body}", radix::prefix(base))
    } else if suffix {
        format!("{text}{}", radix::suffix(base))
    } else {
        text.to_string()
    }
}

fn run_radix(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    if args.first().is_some_and(|a| is_help(a)) {
        println!("{RADIX_HELP}");
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "bit") {
        return run_radix_bit(&args[1..], opts);
    }

    let mut from_base: Option<u32> = None;
    let mut to_base: Option<u32> = None;
    let mut show_all = false;
    let mut prefix = false;
    let mut suffix = false;
    let mut pos: Vec<String> = Vec::new();
    let mut passthrough = false;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if !passthrough && a == "--" {
            passthrough = true;
            i += 1;
            continue;
        }
        if !passthrough && is_help(a) {
            println!("{RADIX_HELP}");
            return Ok(());
        }
        if !passthrough && is_flag(a) && !looks_like_negative_radix(a) {
            match a.as_str() {
                "-f" | "--from" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--from requires a base"))?;
                    from_base = Some(parse_base(v)?);
                    i += 1;
                }
                "-t" | "--to" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--to requires a base"))?;
                    to_base = Some(parse_base(v)?);
                    i += 1;
                }
                "--all" => show_all = true,
                "--prefix" => prefix = true,
                "--suffix" => suffix = true,
                _ => {
                    return Err(CliError::usage(format!(
                        "Unknown option for calc radix: {a}"
                    )));
                }
            }
        } else {
            pos.push(a.clone());
        }
        i += 1;
    }

    let raw = match pos.as_slice() {
        [v] if v == "-" => read_stdin_all()?,
        [v] => v.clone(),
        [] => read_stdin_if_piped()?.ok_or_else(|| {
            CliError::usage("Usage: glasslet-cli calc radix <VALUE> [--from <BASE>] [--to <BASE>]")
        })?,
        _ => {
            return Err(CliError::usage(
                "Too many positional arguments for calc radix",
            ));
        }
    };

    let raw_trimmed = raw.trim();
    let (base, stripped) = detect_and_strip_radix(raw_trimmed, from_base);
    let decimal = radix::from_radix(&stripped, base).map_err(|_| {
        CliError::usage(format!("'{raw_trimmed}' is not a valid base-{base} number"))
    })?;

    if show_all || to_base.is_none() {
        let bin = mark_radix(&radix::to_radix(&decimal, 2), 2, prefix, suffix);
        let oct = mark_radix(&radix::to_radix(&decimal, 8), 8, prefix, suffix);
        let dec = mark_radix(&radix::to_radix(&decimal, 10), 10, prefix, suffix);
        let hex = mark_radix(&radix::to_radix(&decimal, 16), 16, prefix, suffix);
        let out = json!({
            "input": raw_trimmed,
            "from": base,
            "bin": bin,
            "oct": oct,
            "dec": dec,
            "hex": hex,
        });
        let plain = format!("bin: {bin}\noct: {oct}\ndec: {dec}\nhex: {hex}");
        print_out(opts, &out, &plain);
        return Ok(());
    }

    let target = to_base.unwrap();
    let converted = mark_radix(&radix::to_radix(&decimal, target), target, prefix, suffix);
    let out = json!({
        "input": raw_trimmed,
        "from": base,
        "to": target,
        "result": converted,
        "decimal": radix::to_radix(&decimal, 10),
    });
    print_out(opts, &out, &converted);
    Ok(())
}

fn run_radix_bit(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut from_base: Option<u32> = None;
    let mut to_base: Option<u32> = None;
    let mut word_size: u32 = 32;
    let mut prefix = false;
    let mut suffix = false;
    let mut pos: Vec<String> = Vec::new();
    let mut passthrough = false;

    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if !passthrough && a == "--" {
            passthrough = true;
            i += 1;
            continue;
        }
        if !passthrough && is_help(a) {
            println!("{RADIX_HELP}");
            return Ok(());
        }
        if !passthrough && is_flag(a) && !looks_like_negative_radix(a) {
            match a.as_str() {
                "-f" | "--from" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--from requires a base"))?;
                    from_base = Some(parse_base(v)?);
                    i += 1;
                }
                "-t" | "--to" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--to requires a base"))?;
                    to_base = Some(parse_base(v)?);
                    i += 1;
                }
                "-w" | "--word" => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| CliError::usage("--word requires a bit width"))?;
                    let w: u32 = v
                        .parse()
                        .map_err(|_| CliError::usage(format!("Invalid --word: '{v}'")))?;
                    if !radix::WORD_SIZES.contains(&w) {
                        return Err(CliError::usage(
                            "Word size must be one of 0, 4, 8, 16, 32, 64",
                        ));
                    }
                    word_size = w;
                    i += 1;
                }
                "--prefix" => prefix = true,
                "--suffix" => suffix = true,
                _ => {
                    return Err(CliError::usage(format!(
                        "Unknown option for calc radix bit: {a}"
                    )));
                }
            }
        } else {
            pos.push(a.clone());
        }
        i += 1;
    }

    let op_str = pos
        .first()
        .ok_or_else(|| CliError::usage("Usage: glasslet-cli calc radix bit <OP> <A> [B]"))?
        .to_lowercase();

    let parse_arg = |raw: &str| -> CliResult<(u32, BigDecimal)> {
        let (b, stripped) = detect_and_strip_radix(raw, from_base);
        let d = radix::from_radix(&stripped, b)
            .map_err(|_| CliError::usage(format!("'{raw}' is not a valid base-{b} number")))?;
        Ok((b, d))
    };

    let (result_dec, default_to) = if op_str == "not" {
        if pos.len() != 2 {
            return Err(CliError::usage(
                "Usage: glasslet-cli calc radix bit not <A>",
            ));
        }
        let (b, a) = parse_arg(&pos[1])?;
        (radix::bit_not(&a, word_size), b)
    } else {
        let op = match op_str.as_str() {
            "and" => BitOp::And,
            "or" => BitOp::Or,
            "xor" => BitOp::Xor,
            "nand" => BitOp::Nand,
            "nor" => BitOp::Nor,
            "xnor" => BitOp::Xnor,
            "shl" | "<<" => BitOp::Shl,
            "shr" | ">>" => BitOp::Shr,
            _ => {
                return Err(CliError::usage(format!(
                    "Unknown bit operation: '{op_str}'"
                )));
            }
        };
        if pos.len() != 3 {
            return Err(CliError::usage(format!(
                "Usage: glasslet-cli calc radix bit {op_str} <A> <B>"
            )));
        }
        let (ba, a) = parse_arg(&pos[1])?;
        let (_, b) = parse_arg(&pos[2])?;
        let r =
            radix::bit_binary(op, &a, &b, word_size).map_err(|e| CliError::err(e.to_string()))?;
        (r, ba)
    };

    let target = to_base.unwrap_or(default_to);
    let formatted = mark_radix(
        &radix::to_radix(&result_dec, target),
        target,
        prefix,
        suffix,
    );
    let out = json!({
        "op": op_str,
        "wordSize": word_size,
        "to": target,
        "result": formatted,
        "decimal": radix::to_radix(&result_dec, 10),
    });
    print_out(opts, &out, &formatted);
    Ok(())
}

// ---- calc history --------------------------------------------------------

const HISTORY_HELP: &str = "\
Usage:
  glasslet-cli calc history [ls] [--limit <N>] [--search <QUERY>]
  glasslet-cli calc history show <ID>
  glasslet-cli calc history memo <ID> <TEXT>
  glasslet-cli calc history rm <ID> [--purge]
  glasslet-cli calc history clear [--purge]
  glasslet-cli calc history trash
  glasslet-cli calc history restore [ID | --all]
  glasslet-cli calc history export [--output <FILE>]
  glasslet-cli calc history import <FILE | -> [--replace]";

fn record_json(r: &Record) -> Value {
    json!({
        "id": r.id,
        "expression": r.expression(),
        "operator": history::code(&r.kind),
        "left": r.left,
        "argument": r.argument,
        "result": r.result,
        "memo": r.memo,
        "timestamp": r.timestamp,
        "datetime": datetime(r.timestamp),
    })
}

fn record_line(r: &Record) -> String {
    let ts = datetime(r.timestamp);
    if r.memo.is_empty() {
        format!("{}\t{}\t{} = {}", r.id, ts, r.expression(), r.result)
    } else {
        format!(
            "{}\t{}\t{} = {}\t# {}",
            r.id,
            ts,
            r.expression(),
            r.result,
            r.memo
        )
    }
}

fn run_history(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    if args.is_empty() {
        return run_history_ls(&[], opts);
    }
    if is_help(&args[0]) {
        println!("{HISTORY_HELP}");
        return Ok(());
    }
    match args[0].as_str() {
        "ls" | "list" => run_history_ls(&args[1..], opts),
        "show" => run_history_show(&args[1..], opts),
        "memo" => run_history_memo(&args[1..], opts),
        "rm" | "delete" | "del" => run_history_rm(&args[1..], opts),
        "clear" => run_history_clear(&args[1..], opts),
        "trash" => run_history_trash(opts),
        "restore" => run_history_restore(&args[1..], opts),
        "export" => run_history_export(&args[1..], opts),
        "import" => run_history_import(&args[1..], opts),
        a if is_flag(a) => run_history_ls(args, opts),
        other => Err(CliError::usage(format!(
            "Unknown history subcommand: '{other}'"
        ))),
    }
}

fn run_history_ls(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut limit: Option<usize> = None;
    let mut search: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-n" | "--limit" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| CliError::usage("--limit requires a number"))?;
                limit = Some(
                    v.parse()
                        .map_err(|_| CliError::usage(format!("Invalid --limit: '{v}'")))?,
                );
                i += 2;
            }
            "-q" | "--search" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| CliError::usage("--search requires text"))?;
                search = Some(v.to_lowercase());
                i += 2;
            }
            a if is_help(a) => {
                println!("{HISTORY_HELP}");
                return Ok(());
            }
            other => {
                return Err(CliError::usage(format!(
                    "Unknown option for history ls: {other}"
                )));
            }
        }
    }
    let dir = calc_dir(opts)?;
    let mut records = load_history(&dir)?;
    if let Some(q) = &search {
        records.retain(|r| {
            r.expression().to_lowercase().contains(q)
                || r.result.to_lowercase().contains(q)
                || r.memo.to_lowercase().contains(q)
                || datetime(r.timestamp).to_lowercase().contains(q)
        });
    }
    if let Some(n) = limit {
        records.truncate(n);
    }
    let items: Vec<Value> = records.iter().map(record_json).collect();
    let plain = records
        .iter()
        .map(record_line)
        .collect::<Vec<_>>()
        .join("\n");
    print_out(
        opts,
        &json!({ "v": 1, "records": items, "items": items }),
        &plain,
    );
    Ok(())
}

fn parse_id(s: &str) -> CliResult<u64> {
    s.parse::<u64>()
        .map_err(|_| CliError::usage(format!("Invalid record ID: '{s}'")))
}

fn run_history_show(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let id_str = args
        .first()
        .ok_or_else(|| CliError::usage("Usage: glasslet-cli calc history show <ID>"))?;
    let id = parse_id(id_str)?;
    let dir = calc_dir(opts)?;
    let records = load_history(&dir)?;
    let rec = records
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| CliError::err(format!("Record {id} not found")))?;
    print_out(opts, &record_json(rec), &record_line(rec));
    Ok(())
}

fn run_history_memo(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    if args.len() < 2 {
        return Err(CliError::usage(
            "Usage: glasslet-cli calc history memo <ID> <TEXT>",
        ));
    }
    let id = parse_id(&args[0])?;
    let text = if args[1] == "-" {
        read_stdin_all()?
    } else {
        args[1..].join(" ")
    };
    let dir = calc_dir(opts)?;
    let _lock = DirLock::acquire(&dir)
        .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;
    let mut records = load_history(&dir)?;
    let rec = records
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or_else(|| CliError::err(format!("Record {id} not found")))?;
    rec.memo = text.trim().to_string();
    let updated = rec.clone();
    save_history(&dir, &records)?;
    print_out(opts, &record_json(&updated), &record_line(&updated));
    Ok(())
}

fn run_history_rm(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut purge = false;
    let mut ids = Vec::new();
    for a in args {
        if a == "--purge" {
            purge = true;
        } else if is_help(a) {
            println!("{HISTORY_HELP}");
            return Ok(());
        } else if is_flag(a) {
            return Err(CliError::usage(format!(
                "Unknown option for history rm: {a}"
            )));
        } else {
            ids.push(parse_id(a)?);
        }
    }
    if ids.is_empty() {
        return Err(CliError::usage(
            "Usage: glasslet-cli calc history rm <ID>... [--purge]",
        ));
    }

    let dir = calc_dir(opts)?;
    let _lock = DirLock::acquire(&dir)
        .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;
    let mut records = load_history(&dir)?;
    let mut removed = Vec::new();
    for id in &ids {
        let Some(pos) = records.iter().position(|r| r.id == *id) else {
            return Err(CliError::err(format!("Record {id} not found")));
        };
        removed.push(records.remove(pos));
    }
    save_history(&dir, &records)?;

    if !purge {
        let mut trash = load_trash(&dir)?;
        let now = now_ms();
        for r in &removed {
            trash.push(TrashEntry {
                deleted_at: now,
                record: r.clone(),
            });
        }
        save_trash(&dir, &trash)?;
    }

    let out = json!({
        "removed": removed.iter().map(|r| r.id).collect::<Vec<_>>(),
        "purged": purge,
    });
    let plain = if purge {
        format!("Permanently deleted {} record(s)", removed.len())
    } else {
        format!(
            "Moved {} record(s) to trash (restore with `glasslet-cli calc history restore`)",
            removed.len()
        )
    };
    print_out(opts, &out, &plain);
    Ok(())
}

fn run_history_clear(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut purge = false;
    for a in args {
        match a.as_str() {
            "--purge" => purge = true,
            a if is_help(a) => {
                println!("{HISTORY_HELP}");
                return Ok(());
            }
            other => {
                return Err(CliError::usage(format!(
                    "Unknown option for history clear: {other}"
                )));
            }
        }
    }
    let dir = calc_dir(opts)?;
    let _lock = DirLock::acquire(&dir)
        .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;
    let records = load_history(&dir)?;
    let count = records.len();
    save_history(&dir, &[])?;
    if !purge && !records.is_empty() {
        let mut trash = load_trash(&dir)?;
        let now = now_ms();
        for r in records {
            trash.push(TrashEntry {
                deleted_at: now,
                record: r,
            });
        }
        save_trash(&dir, &trash)?;
    }
    let out = json!({ "cleared": count, "purged": purge });
    let plain = if purge {
        format!("Permanently cleared {count} record(s)")
    } else {
        format!("Moved {count} record(s) to trash")
    };
    print_out(opts, &out, &plain);
    Ok(())
}

fn run_history_trash(opts: &GlobalOpts) -> CliResult<()> {
    let dir = calc_dir(opts)?;
    let trash = load_trash(&dir)?;
    let items: Vec<Value> = trash
        .iter()
        .map(|e| {
            json!({
                "deletedAt": e.deleted_at,
                "deletedDatetime": datetime(e.deleted_at),
                "record": record_json(&e.record),
            })
        })
        .collect();
    let plain = trash
        .iter()
        .map(|e| {
            format!(
                "{}\tdeleted {}\t{} = {}",
                e.record.id,
                datetime(e.deleted_at),
                e.record.expression(),
                e.record.result
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    print_out(
        opts,
        &json!({ "v": 1, "schemaVersion": history::TRASH_SCHEMA_VERSION, "entries": items, "items": items }),
        &plain,
    );
    Ok(())
}

fn run_history_restore(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut restore_all = false;
    let mut target_id: Option<u64> = None;
    for a in args {
        if a == "--all" {
            restore_all = true;
        } else if is_help(a) {
            println!("{HISTORY_HELP}");
            return Ok(());
        } else if is_flag(a) {
            return Err(CliError::usage(format!(
                "Unknown option for history restore: {a}"
            )));
        } else {
            target_id = Some(parse_id(a)?);
        }
    }

    let dir = calc_dir(opts)?;
    let _lock = DirLock::acquire(&dir)
        .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;
    let mut trash = load_trash(&dir)?;
    if trash.is_empty() {
        return Err(CliError::err("History trash is empty"));
    }

    let restored: Vec<Record> = if restore_all {
        std::mem::take(&mut trash)
            .into_iter()
            .map(|e| e.record)
            .collect()
    } else if let Some(id) = target_id {
        let pos = trash
            .iter()
            .rposition(|e| e.record.id == id)
            .ok_or_else(|| CliError::err(format!("Record {id} not found in trash")))?;
        vec![trash.remove(pos).record]
    } else {
        vec![trash.pop().unwrap().record]
    };

    let mut records = load_history(&dir)?;
    for mut r in restored.clone() {
        if records.iter().any(|x| x.id == r.id) || r.id == 0 {
            r.id = records.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        }
        let at = records
            .iter()
            .position(|x| x.id < r.id)
            .unwrap_or(records.len());
        records.insert(at, r);
    }
    records.truncate(MAX_RECORDS);
    save_history(&dir, &records)?;
    save_trash(&dir, &trash)?;

    let out = json!({
        "restored": restored.iter().map(record_json).collect::<Vec<_>>(),
    });
    let plain = format!("Restored {} record(s)", restored.len());
    print_out(opts, &out, &plain);
    Ok(())
}

fn run_history_export(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut output: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                let v = args
                    .get(i + 1)
                    .ok_or_else(|| CliError::usage("--output requires a file path"))?;
                output = Some(PathBuf::from(v));
                i += 2;
            }
            a if is_help(a) => {
                println!("{HISTORY_HELP}");
                return Ok(());
            }
            other => {
                return Err(CliError::usage(format!(
                    "Unknown option for history export: {other}"
                )));
            }
        }
    }
    let dir = calc_dir(opts)?;
    let records = load_history(&dir)?;
    let csv = history::to_csv(&records);
    if let Some(path) = output {
        write_atomic(&path, &csv)
            .map_err(|e| CliError::err(format!("Failed to write {}: {e}", path.display())))?;
        print_out(
            opts,
            &json!({ "exported": records.len(), "path": path.to_string_lossy() }),
            &format!("Exported {} record(s) to {}", records.len(), path.display()),
        );
    } else if opts.json {
        print_out(opts, &json!({ "count": records.len(), "csv": csv }), "");
    } else {
        print!("{csv}");
        if !csv.ends_with('\n') {
            println!();
        }
    }
    Ok(())
}

fn run_history_import(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut replace = false;
    let mut source: Option<String> = None;
    for a in args {
        if a == "--replace" {
            replace = true;
        } else if is_help(a) {
            println!("{HISTORY_HELP}");
            return Ok(());
        } else if is_flag(a) {
            return Err(CliError::usage(format!(
                "Unknown option for history import: {a}"
            )));
        } else if source.is_none() {
            source = Some(a.clone());
        } else {
            return Err(CliError::usage(
                "Usage: glasslet-cli calc history import <FILE | -> [--replace]",
            ));
        }
    }
    let text = match source.as_deref() {
        Some("-") => read_stdin_all()?,
        Some(path) => fs::read_to_string(path)
            .map_err(|e| CliError::err(format!("Failed to read '{path}': {e}")))?,
        None => read_stdin_if_piped()?.ok_or_else(|| {
            CliError::usage("Usage: glasslet-cli calc history import <FILE | -> [--replace]")
        })?,
    };
    let incoming = history::from_csv_with_ids(&text).map_err(|e| CliError::err(e.to_string()))?;
    let imported_count = incoming.len();
    let dir = calc_dir(opts)?;
    let _lock = DirLock::acquire(&dir)
        .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;

    let mut records = if replace {
        Vec::new()
    } else {
        load_history(&dir)?
    };
    let start_id = records.iter().map(|r| r.id).max().unwrap_or(0) + 1;
    // Insert incoming records oldest-first at the front so their order is preserved.
    for (next_id, mut r) in (start_id..).zip(incoming.into_iter().rev()) {
        r.id = next_id;
        records.insert(0, r);
    }
    records.truncate(MAX_RECORDS);
    save_history(&dir, &records)?;

    print_out(
        opts,
        &json!({ "imported": imported_count, "total": records.len(), "replaced": replace }),
        &format!(
            "Imported {imported_count} record(s) (total: {})",
            records.len()
        ),
    );
    Ok(())
}

// ---- calc memory ---------------------------------------------------------

const MEMORY_HELP: &str = "\
Usage:
  glasslet-cli calc memory [get]
  glasslet-cli calc memory set <VALUE>
  glasslet-cli calc memory clear
  glasslet-cli calc memory <add|sub|mul|div> <VALUE>";

fn run_memory(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let sub = args.first().map(String::as_str).unwrap_or("get");
    if is_help(sub) {
        println!("{MEMORY_HELP}");
        return Ok(());
    }
    let dir = calc_dir(opts)?;
    if sub == "get" {
        let prefs = load_prefs(&dir);
        let plain = prefs.memory.clone().unwrap_or_default();
        print_out(opts, &json!({ "memory": prefs.memory }), &plain);
        return Ok(());
    }
    if sub == "clear" {
        let _lock = DirLock::acquire(&dir)
            .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;
        let mut prefs = load_prefs_for_write(&dir)?;
        prefs.memory = None;
        write_atomic(&dir.join(SETTINGS), &prefs.to_json(None))
            .map_err(|e| CliError::err(format!("Failed to write settings: {e}")))?;
        print_out(opts, &json!({ "memory": Value::Null }), "Memory cleared");
        return Ok(());
    }

    let op = match sub {
        "set" | "save" => MemoryOp::Save,
        "add" | "+" => MemoryOp::Add,
        "sub" | "-" => MemoryOp::Sub,
        "mul" | "*" => MemoryOp::Mul,
        "div" | "/" => MemoryOp::Div,
        other => return Err(CliError::usage(format!("Unknown memory action: '{other}'"))),
    };

    let val_arg = match args.get(1).map(String::as_str) {
        Some("--") => args.get(2).map(String::as_str),
        other => other,
    };
    let val_str = match val_arg {
        Some("-") => read_stdin_all()?,
        Some(v) => v.to_string(),
        None => read_stdin_if_piped()?.ok_or_else(|| {
            CliError::usage(format!("Usage: glasslet-cli calc memory {sub} <VALUE>"))
        })?,
    };
    let val = parse_decimal(&val_str, "value")?;
    let val_plain = glasslet_calc_core::plain_number(&val);

    let _lock = DirLock::acquire(&dir)
        .map_err(|e| CliError::err(format!("Failed to lock calc directory: {e}")))?;
    let mut prefs = load_prefs_for_write(&dir)?;
    let mut calc = Calculator::new();
    calc.set_memory(prefs.memory.as_deref());
    calc.set_number(&val_plain);
    calc.memory_op(op)
        .map_err(|e| CliError::err(e.to_string()))?;
    prefs.memory = calc.memory();
    write_atomic(&dir.join(SETTINGS), &prefs.to_json(None))
        .map_err(|e| CliError::err(format!("Failed to write settings: {e}")))?;
    let res = prefs.memory.clone().unwrap_or_default();
    print_out(opts, &json!({ "memory": prefs.memory }), &res);
    Ok(())
}

// ---- calc functions ------------------------------------------------------

fn run_functions(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    if args.first().is_some_and(|a| is_help(a)) {
        println!("Usage: glasslet-cli calc functions [--json]");
        return Ok(());
    }
    let fns: Vec<Value> = formula::FUNCTIONS
        .iter()
        .map(|&(name, min, max, desc)| json!({ "name": name, "minArgs": min, "maxArgs": max, "description": desc }))
        .collect();
    let consts: Vec<Value> = formula::CONSTANTS
        .iter()
        .map(|&(name, desc)| json!({ "name": name, "description": desc }))
        .collect();
    let mut lines = Vec::new();
    lines.push("Functions:".to_string());
    for &(name, _, _, desc) in formula::FUNCTIONS {
        lines.push(format!("  {name:<12} {desc}"));
    }
    lines.push(String::new());
    lines.push("Constants:".to_string());
    for &(name, desc) in formula::CONSTANTS {
        lines.push(format!("  {name:<12} {desc}"));
    }
    print_out(
        opts,
        &json!({ "functions": fns, "constants": consts }),
        &lines.join("\n"),
    );
    Ok(())
}
