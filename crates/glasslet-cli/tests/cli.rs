use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_glasslet-cli")
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("glasslet-cli-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(bin())
        .arg("--config-dir")
        .arg(dir)
        .args(args)
        .output()
        .expect("run glasslet-cli")
}

fn run_stdin(dir: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(bin())
        .arg("--config-dir")
        .arg(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn glasslet-cli");
    child.stdin.as_mut().unwrap().write_all(input.as_bytes()).unwrap();
    child.wait_with_output().expect("wait glasslet-cli")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[test]
fn calc_formula_examples_and_json() {
    let d = TempDir::new("formula");
    let o = run(d.path(), &["calc", "2^64+1"]);
    assert!(o.status.success(), "{:?}", o);
    assert_eq!(stdout(&o), "18446744073709551617");

    let o = run(d.path(), &["calc", "0.1 + 0.2", "--json"]);
    assert!(o.status.success());
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["result"], "0.3");
    assert_eq!(v["expression"], "0.1 + 0.2");

    // Negative expressions without `--` work cleanly (numbers, constants, functions).
    let o = run(d.path(), &["calc", "-2^8 + 1"]);
    assert!(o.status.success());
    assert_eq!(stdout(&o), "-255");

    let o = run(d.path(), &["calc", "-pi"]);
    assert!(o.status.success(), "{:?}", o);
    assert!(stdout(&o).starts_with("-3.141592653589793"));

    let o = run(d.path(), &["calc", "-sin(30)"]);
    assert!(o.status.success(), "{:?}", o);
    assert_eq!(stdout(&o), "-0.5");

    // Genuine unknown short options still fail with exit code 2.
    assert_eq!(run(d.path(), &["calc", "-z", "1+1"]).status.code(), Some(2));

    // Stdin evaluation (implicit and explicit `-`) and `--lines`.
    let o = run_stdin(d.path(), &["calc"], "sin(30) + cos(60)\n");
    assert!(o.status.success());
    assert_eq!(stdout(&o), "1");

    let o = run_stdin(d.path(), &["calc", "--lines"], "1 + 2\n@ * 10\n");
    assert!(o.status.success());
    assert_eq!(stdout(&o), "3\n30");
}

#[test]
fn calc_unit_conversions_and_aliases() {
    let d = TempDir::new("unit");
    let o = run(d.path(), &["calc", "unit", "10", "km", "mi", "--places", "4"]);
    assert!(o.status.success(), "{:?}", o);
    assert_eq!(stdout(&o), "6.2137");

    // Negative temperature with ASCII aliases (C -> °C, F -> °F).
    let o = run(d.path(), &["calc", "unit", "-40", "C", "F", "--json"]);
    assert!(o.status.success(), "{:?}", o);
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["category"], "temp");
    assert_eq!(v["from"], "°C");
    assert_eq!(v["to"], "°F");
    assert_eq!(v["result"], "-40");

    // Piped stdin value for unit conversion.
    let o = run_stdin(d.path(), &["calc", "unit", "in", "cm"], "1\n");
    assert!(o.status.success());
    assert_eq!(stdout(&o), "2.54");
}

#[test]
fn calc_currency_offline_and_json() {
    let d = TempDir::new("cur");
    let o = run(d.path(), &["calc", "cur", "100", "USD", "KRW", "--offline", "--json"]);
    assert!(o.status.success(), "{:?}", o);
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["from"], "USD");
    assert_eq!(v["to"], "KRW");
    assert_eq!(v["source"], "builtin");
    assert!(v["result"].as_str().unwrap().parse::<f64>().unwrap() > 100_000.0);

    // Same currency is exact identity; plain text emits fallback note to stderr.
    let o = run(d.path(), &["calc", "cur", "42.5", "eur", "EUR"]);
    assert!(o.status.success());
    assert_eq!(stdout(&o), "42.5");
    assert!(String::from_utf8_lossy(&o.stderr).contains("built-in fallback rates"));
}

#[test]
fn calc_radix_and_bit_ops() {
    let d = TempDir::new("radix");
    // Exact example from SUITE-PLAN.md: `calc radix ff --to 2`
    let o = run(d.path(), &["calc", "radix", "ff", "--to", "2"]);
    assert!(o.status.success(), "{:?}", o);
    assert_eq!(stdout(&o), "11111111");

    let o = run(d.path(), &["calc", "radix", "0xFF", "--to", "10", "--json"]);
    assert!(o.status.success());
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["from"], 16);
    assert_eq!(v["to"], 10);
    assert_eq!(v["result"], "255");

    let o = run(d.path(), &["calc", "radix", "bit", "xor", "0xF0", "0x0F", "--to", "16", "--prefix"]);
    assert!(o.status.success());
    assert_eq!(stdout(&o), "0xFF");

    // `--` passthrough and negative hex literals work cleanly.
    let o = run(d.path(), &["calc", "radix", "--", "-1"]);
    assert!(o.status.success(), "{:?}", o);
    assert!(stdout(&o).contains("dec: -1"));

    let o = run(d.path(), &["calc", "radix", "--to", "2", "--", "-1"]);
    assert!(o.status.success(), "{:?}", o);
    assert_eq!(stdout(&o), "-1");

    let o = run(d.path(), &["calc", "radix", "-ff", "--to", "10"]);
    assert!(o.status.success(), "{:?}", o);
    assert_eq!(stdout(&o), "-255");

    let o = run(d.path(), &["calc", "radix", "--to", "10", "--", "-f"]);
    assert!(o.status.success(), "{:?}", o);
    assert_eq!(stdout(&o), "-15");
}

#[test]
fn calc_history_trash_restore_and_purge() {
    let d = TempDir::new("history");
    // Save two records.
    let o1 = run(d.path(), &["calc", "12 + 3", "--save", "--memo", "first", "--json"]);
    assert!(o1.status.success(), "{:?}", o1);
    let v1: Value = serde_json::from_str(&stdout(&o1)).unwrap();
    assert_eq!(v1["id"], 1);

    let o2 = run(d.path(), &["calc", "@ * 2", "--save", "--memo", "second", "--json"]);
    assert!(o2.status.success(), "{:?}", o2);
    let v2: Value = serde_json::from_str(&stdout(&o2)).unwrap();
    assert_eq!(v2["result"], "30");
    assert_eq!(v2["id"], 2);

    // Soft-delete record 1 -> moves to trash/history.json.
    let rm = run(d.path(), &["calc", "history", "rm", "1", "--json"]);
    assert!(rm.status.success());
    let rm_v: Value = serde_json::from_str(&stdout(&rm)).unwrap();
    assert_eq!(rm_v["purged"], false);
    assert!(d.path().join("calc/trash/history.json").is_file());

    let ls = run(d.path(), &["calc", "history", "ls", "--json"]);
    let ls_v: Value = serde_json::from_str(&stdout(&ls)).unwrap();
    assert_eq!(ls_v["records"].as_array().unwrap().len(), 1);

    // Restore brings record 1 back.
    let res = run(d.path(), &["calc", "history", "restore", "1", "--json"]);
    assert!(res.status.success());
    let ls = run(d.path(), &["calc", "history", "ls", "--json"]);
    let ls_v: Value = serde_json::from_str(&stdout(&ls)).unwrap();
    assert_eq!(ls_v["records"].as_array().unwrap().len(), 2);

    // Permanent delete with --purge does not put record in trash.
    let purge = run(d.path(), &["calc", "history", "rm", "2", "--purge", "--json"]);
    assert!(purge.status.success());
    let trash = run(d.path(), &["calc", "history", "trash", "--json"]);
    let trash_v: Value = serde_json::from_str(&stdout(&trash)).unwrap();
    assert_eq!(trash_v["entries"].as_array().unwrap().len(), 0);
}

#[test]
fn calc_memory_and_formula_dollar_scope() {
    let d = TempDir::new("memory");
    assert!(run(d.path(), &["calc", "memory", "set", "10"]).status.success());
    let add = run(d.path(), &["calc", "memory", "add", "5"]);
    assert!(add.status.success());
    assert_eq!(stdout(&add), "15");

    let eval = run(d.path(), &["calc", "$ * 3"]);
    assert!(eval.status.success());
    assert_eq!(stdout(&eval), "45");
}

#[test]
fn exit_codes_follow_spec() {
    let d = TempDir::new("exit");
    // 0: success
    assert_eq!(run(d.path(), &["--version"]).status.code(), Some(0));
    // 1: runtime/calculation error (divide by zero)
    let div0 = run(d.path(), &["calc", "1 / 0", "--json"]);
    assert_eq!(div0.status.code(), Some(1));
    let err_v: Value = serde_json::from_str(&String::from_utf8_lossy(&div0.stderr)).unwrap();
    assert_eq!(err_v["exitCode"], 1);
    // 1: planned subcommand not yet implemented
    assert_eq!(run(d.path(), &["memo", "ls"]).status.code(), Some(1));
    // 2: invalid usage
    assert_eq!(run(d.path(), &["unknown-cmd"]).status.code(), Some(2));
    assert_eq!(run(d.path(), &["calc", "radix", "10", "--to", "99"]).status.code(), Some(2));
    assert_eq!(run(d.path(), &["calc", "unit", "abc", "km", "mi"]).status.code(), Some(2));
}

#[test]
fn corrupted_settings_file_is_not_overwritten() {
    let d = TempDir::new("corrupt-settings");
    let calc_dir = d.path().join("calc");
    std::fs::create_dir_all(&calc_dir).unwrap();
    let settings = calc_dir.join("settings.json");
    std::fs::write(&settings, "{not valid json").unwrap();

    let o = run(d.path(), &["calc", "memory", "set", "777"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{not valid json");

    let o = run(d.path(), &["calc", "-s", "1+1"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{not valid json");
}
