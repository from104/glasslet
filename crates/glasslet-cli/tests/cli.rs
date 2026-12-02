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

// ---------------------------------------------------------------- clock

/// The clock commands with every Suite folder in a scratch place.
fn clock(dir: &Path, args: &[&str]) -> Output {
    Command::new(bin())
        .arg("--config-dir")
        .arg(dir)
        .arg("clock")
        .args(args)
        .env("GLASSLET_DATA_DIR", dir.join("data"))
        .env("GLASSLET_STATE_DIR", dir.join("state"))
        .env("GLASSLET_MEMO_DIR", dir.join("memo"))
        .output()
        .expect("run glasslet-cli clock")
}

#[test]
fn clock_alarm_add_ls_rm_restore() {
    let t = TempDir::new("clock-alarm");
    let out = clock(t.path(), &["--json", "alarm", "add", "07:30", "--label", "wake", "--days", "mon-fri", "--skip-holidays"]);
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    // The saved format's names (CLOCK-DESIGN §7), pinned.
    for k in ["id", "at", "title", "rrule", "time", "tz", "start", "lunar", "skip_holidays", "skip_next", "on", "sound", "snooze", "memo", "next"] {
        assert!(v.get(k).is_some(), "missing {k} in {v}");
    }
    assert_eq!(v["time"], "07:30");
    assert_eq!(v["rrule"], "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
    let id = v["id"].as_str().unwrap().to_string();

    let ls: Value = serde_json::from_slice(&clock(t.path(), &["--json", "alarm", "ls"]).stdout).unwrap();
    assert_eq!(ls.as_array().unwrap().len(), 1);

    assert_eq!(clock(t.path(), &["alarm", "rm", &id[..5]]).status.code(), Some(0));
    let ls: Value = serde_json::from_slice(&clock(t.path(), &["--json", "alarm", "ls"]).stdout).unwrap();
    assert!(ls.as_array().unwrap().is_empty());
    assert_eq!(clock(t.path(), &["alarm", "restore", &id]).status.code(), Some(0));
    let ls: Value = serde_json::from_slice(&clock(t.path(), &["--json", "alarm", "ls"]).stdout).unwrap();
    assert_eq!(ls.as_array().unwrap().len(), 1);
}

#[test]
fn clock_exit_codes() {
    let t = TempDir::new("clock-exit");
    // 2: bad usage.
    assert_eq!(clock(t.path(), &["alarm", "add", "25:99"]).status.code(), Some(2));
    assert_eq!(clock(t.path(), &["bogus"]).status.code(), Some(2));
    assert_eq!(clock(t.path(), &["now", "--format", "%H"]).status.code(), Some(2));
    // 1: an error (no such alarm).
    assert_eq!(clock(t.path(), &["alarm", "on", "zzzz"]).status.code(), Some(1));
    // 3: the command needs a running Clock.
    assert_eq!(clock(t.path(), &["timer", "start", "5m"]).status.code(), Some(3));
}

#[test]
fn clock_lunar_and_holidays() {
    let t = TempDir::new("clock-lunar");
    let out = clock(t.path(), &["--json", "lunar", "2026-09-25"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!((v["lunar"]["month"].as_u64(), v["lunar"]["day"].as_u64()), (Some(8), Some(15)), "2026 추석");
    let out = clock(t.path(), &["lunar", "--to-solar", "1.1", "--year", "2027"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "2027-02-07");
    let h: Value = serde_json::from_slice(&clock(t.path(), &["--json", "holidays", "--year", "2026"]).stdout).unwrap();
    assert!(h.as_array().unwrap().iter().any(|x| x["date"] == "2026-06-03"));
}

fn json(o: &Output) -> Value {
    serde_json::from_str(&stdout(o)).unwrap_or_else(|e| panic!("not JSON ({e}): {}", stdout(o)))
}

#[test]
fn day_add_ls_edit_rm_restore() {
    let t = TempDir::new("day-crud");
    let d = t.path();
    let o = run(d, &["--json", "day", "add", "팀 회의", "--at", "2030-01-10 15:00", "--for", "1h", "--days", "thu", "--remind", "-10m", "--tag", "주간"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json(&o);
    let uid = v["item"]["id"].as_str().unwrap().to_string();
    assert!(v["item"]["start"].as_str().unwrap().starts_with("2030-01-10T15:00:00"));
    // Weekly: three Thursdays in the window, `end` exclusive, ids with occurrences.
    let v = json(&run(d, &["--json", "day", "ls", "--from", "2030-01-01", "--to", "2030-01-24"]));
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["id"], format!("{uid}@2030-01-10T15:00"));
    assert!(items[0]["cal"]["name"].as_str().is_some());
    // Skip one, move one (this only), rename all.
    assert!(run(d, &["day", "skip", &format!("{uid}@2030-01-17T15:00")]).status.success());
    assert!(run(d, &["day", "mv", &format!("{uid}@2030-01-24T15:00"), "--at", "2030-01-24 17:00"]).status.success());
    assert!(run(d, &["day", "edit", &uid[..12], "--title", "주간 회의"]).status.success());
    let v = json(&run(d, &["--json", "day", "ls", "--from", "2030-01-01", "--to", "2030-01-24"]));
    let titles: Vec<&str> = v["items"].as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap()).collect();
    assert_eq!(titles, vec!["주간 회의", "주간 회의"]);
    assert!(v["items"][1]["start"].as_str().unwrap().starts_with("2030-01-24T17:00"));
    // Trash and back.
    assert!(run(d, &["day", "rm", &uid]).status.success());
    assert_eq!(json(&run(d, &["--json", "day", "ls", "--from", "2030-01-01", "--to", "2030-01-24"]))["items"].as_array().unwrap().len(), 0);
    assert!(run(d, &["day", "restore", &uid]).status.success());
    assert_eq!(json(&run(d, &["--json", "day", "ls", "--from", "2030-01-01", "--to", "2030-01-24"]))["items"].as_array().unwrap().len(), 2);
}

#[test]
fn day_all_day_ends_and_quick() {
    let t = TempDir::new("day-quick");
    let d = t.path();
    let v = json(&run(d, &["--json", "day", "add", "여행", "--at", "2030-12-24", "--to", "2030-12-26"]));
    assert_eq!(v["item"]["start"], "2030-12-24");
    assert_eq!(v["item"]["end"], "2030-12-27");
    let o = run(d, &["--json", "day", "quick", "--dry-run", "2030-03-05 14:00 치과 30분 @병원 #건강"]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json(&o);
    assert_eq!(v["item"]["title"], "치과");
    assert!(v["item"]["start"].as_str().unwrap().starts_with("2030-03-05T14:00"));
    assert!(v["item"]["end"].as_str().unwrap().starts_with("2030-03-05T14:30"));
    // An ambiguous hour: a note by default, exit 2 with --strict.
    let o = run(d, &["day", "add", "x", "--at", "2030-03-05 3시", "--dry-run"]);
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("read as"));
    assert_eq!(run(d, &["day", "--strict", "add", "x", "--at", "2030-03-05 3시", "--dry-run"]).status.code(), Some(2));
    // Usage errors are 2, a missing id is 1.
    assert_eq!(run(d, &["day", "add", "x"]).status.code(), Some(2));
    assert_eq!(run(d, &["day", "show", "nope"]).status.code(), Some(1));
}

#[test]
fn day_import_and_agenda() {
    let t = TempDir::new("day-import");
    let d = t.path();
    let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a@google.com\nSUMMARY:Imported\nDTSTART;TZID=Asia/Seoul:20301203T150000\nDTEND;TZID=Asia/Seoul:20301203T160000\nATTENDEE:mailto:k@x\nEND:VEVENT\nEND:VCALENDAR\n";
    let o = run_stdin(d, &["--json", "day", "import", "-"], ics);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(json(&o)["added"], 1);
    let v = json(&run(d, &["--json", "agenda", "--from", "2030-12-01", "--to", "2030-12-31", "--holidays"]));
    let kinds: Vec<&str> = v["items"].as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"event"));
    assert!(kinds.contains(&"holiday"));
    let v = json(&run(d, &["--json", "day", "doctor"]));
    assert_eq!(v["events"], 1);
    assert_eq!(v["conflicts"].as_array().unwrap().len(), 0);
}

/// The `--json` field names are the CLI's contract (DAY-DESIGN §20, v:1).
#[test]
fn day_json_keys_are_fixed() {
    let t = TempDir::new("day-json");
    let d = t.path();
    let v = json(&run(d, &["--json", "day", "add", "x", "--at", "2030-01-10 15:00", "--days", "thu", "--remind", "-10m"]));
    let item = v["item"].as_object().unwrap();
    for k in ["id", "title", "cal", "tint", "all_day", "start", "end", "tz", "rrule", "repeat", "lunar", "exdates", "reminders", "tags", "location", "note", "links", "read_only_rule"] {
        assert!(item.contains_key(k), "event JSON lacks {k}");
    }
    assert_eq!(v["v"], 1);
    let v = json(&run(d, &["--json", "day", "ls", "--from", "2030-01-01", "--to", "2030-01-12"]));
    let o = v["items"][0].as_object().unwrap();
    for k in ["kind", "id", "series", "title", "start", "end", "tz", "all_day", "cal", "tint", "links"] {
        assert!(o.contains_key(k), "occurrence JSON lacks {k}");
    }
}
