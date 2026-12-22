use std::fmt::Write as _;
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
        let p =
            std::env::temp_dir().join(format!("glasslet-cli-test-{name}-{}", std::process::id()));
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

/// The CLI with every folder in `dir`: the config root, Todo's, Day's and
/// Memo's data, state (never the user's real ones, whatever the environment holds).
fn cmd(dir: &Path) -> Command {
    let mut c = Command::new(bin());
    c.arg("--config-dir")
        .arg(dir)
        .env("GLASSLET_CONFIG_DIR", dir)
        .env("GLASSLET_TODO_DIR", dir.join("todo-data"))
        .env("GLASSLET_DAY_DIR", dir.join("day-data"))
        .env("GLASSLET_MEMO_DIR", dir.join("memo-data"))
        .env_remove("GLASSLET_STATE_DIR")
        .env_remove("GLASSLET_DATA_DIR")
        .env("LANG", "en_US.UTF-8");
    c
}

fn run(dir: &Path, args: &[&str]) -> Output {
    cmd(dir).args(args).output().expect("run glasslet-cli")
}

fn run_stdin(dir: &Path, args: &[&str], input: &str) -> Output {
    let mut child = cmd(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn glasslet-cli");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().expect("wait glasslet-cli")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[test]
fn calc_formula_examples_and_json() {
    let d = TempDir::new("formula");
    let o = run(d.path(), &["calc", "2^64+1"]);
    assert!(o.status.success(), "{o:?}");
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
    assert!(o.status.success(), "{o:?}");
    assert!(stdout(&o).starts_with("-3.141592653589793"));

    let o = run(d.path(), &["calc", "-sin(30)"]);
    assert!(o.status.success(), "{o:?}");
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
    let o = run(
        d.path(),
        &["calc", "unit", "10", "km", "mi", "--places", "4"],
    );
    assert!(o.status.success(), "{o:?}");
    assert_eq!(stdout(&o), "6.2137");

    // Negative temperature with ASCII aliases (C -> °C, F -> °F).
    let o = run(d.path(), &["calc", "unit", "-40", "C", "F", "--json"]);
    assert!(o.status.success(), "{o:?}");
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
    let o = run(
        d.path(),
        &["calc", "cur", "100", "USD", "KRW", "--offline", "--json"],
    );
    assert!(o.status.success(), "{o:?}");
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
    assert!(o.status.success(), "{o:?}");
    assert_eq!(stdout(&o), "11111111");

    let o = run(d.path(), &["calc", "radix", "0xFF", "--to", "10", "--json"]);
    assert!(o.status.success());
    let v: Value = serde_json::from_str(&stdout(&o)).unwrap();
    assert_eq!(v["from"], 16);
    assert_eq!(v["to"], 10);
    assert_eq!(v["result"], "255");

    let o = run(
        d.path(),
        &[
            "calc", "radix", "bit", "xor", "0xF0", "0x0F", "--to", "16", "--prefix",
        ],
    );
    assert!(o.status.success());
    assert_eq!(stdout(&o), "0xFF");

    // `--` passthrough and negative hex literals work cleanly.
    let o = run(d.path(), &["calc", "radix", "--", "-1"]);
    assert!(o.status.success(), "{o:?}");
    assert!(stdout(&o).contains("dec: -1"));

    let o = run(d.path(), &["calc", "radix", "--to", "2", "--", "-1"]);
    assert!(o.status.success(), "{o:?}");
    assert_eq!(stdout(&o), "-1");

    let o = run(d.path(), &["calc", "radix", "-ff", "--to", "10"]);
    assert!(o.status.success(), "{o:?}");
    assert_eq!(stdout(&o), "-255");

    let o = run(d.path(), &["calc", "radix", "--to", "10", "--", "-f"]);
    assert!(o.status.success(), "{o:?}");
    assert_eq!(stdout(&o), "-15");
}

#[test]
fn calc_history_trash_restore_and_purge() {
    let d = TempDir::new("history");
    // Save two records.
    let o1 = run(
        d.path(),
        &["calc", "12 + 3", "--save", "--memo", "first", "--json"],
    );
    assert!(o1.status.success(), "{o1:?}");
    let v1: Value = serde_json::from_str(&stdout(&o1)).unwrap();
    assert_eq!(v1["id"], 1);

    let o2 = run(
        d.path(),
        &["calc", "@ * 2", "--save", "--memo", "second", "--json"],
    );
    assert!(o2.status.success(), "{o2:?}");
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
    // Every list has the one shape {"v": 1, "items": [...]}.
    assert_eq!(ls_v["v"], 1);
    assert_eq!(ls_v["items"].as_array().unwrap().len(), 1);
    assert!(ls_v.get("records").is_none());

    // Restore brings record 1 back.
    let res = run(d.path(), &["calc", "history", "restore", "1", "--json"]);
    assert!(res.status.success());
    let ls = run(d.path(), &["calc", "history", "ls", "--json"]);
    let ls_v: Value = serde_json::from_str(&stdout(&ls)).unwrap();
    assert_eq!(ls_v["items"].as_array().unwrap().len(), 2);

    // Permanent delete with --purge does not put record in trash.
    let purge = run(
        d.path(),
        &["calc", "history", "rm", "2", "--purge", "--json"],
    );
    assert!(purge.status.success());
    let trash = run(d.path(), &["calc", "history", "trash", "--json"]);
    let trash_v: Value = serde_json::from_str(&stdout(&trash)).unwrap();
    assert_eq!(trash_v["items"].as_array().unwrap().len(), 0);
    assert!(trash_v.get("entries").is_none());
}

#[test]
fn calc_memory_and_formula_dollar_scope() {
    let d = TempDir::new("memory");
    assert!(
        run(d.path(), &["calc", "memory", "set", "10"])
            .status
            .success()
    );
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
    // 2: invalid usage
    assert_eq!(run(d.path(), &["unknown-cmd"]).status.code(), Some(2));
    assert_eq!(
        run(d.path(), &["calc", "radix", "10", "--to", "99"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run(d.path(), &["calc", "unit", "abc", "km", "mi"])
            .status
            .code(),
        Some(2)
    );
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
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        "{not valid json"
    );

    let o = run(d.path(), &["calc", "-s", "1+1"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        "{not valid json"
    );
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
    let out = clock(
        t.path(),
        &[
            "--json",
            "alarm",
            "add",
            "07:30",
            "--label",
            "wake",
            "--days",
            "mon-fri",
            "--skip-holidays",
        ],
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    // The saved format's names (CLOCK-DESIGN §7), pinned.
    for k in [
        "id",
        "at",
        "title",
        "rrule",
        "time",
        "tz",
        "start",
        "lunar",
        "skip_holidays",
        "skip_next",
        "on",
        "sound",
        "snooze",
        "memo",
        "next",
    ] {
        assert!(v.get(k).is_some(), "missing {k} in {v}");
    }
    assert_eq!(v["time"], "07:30");
    assert_eq!(v["rrule"], "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
    let id = v["id"].as_str().unwrap().to_string();

    let ls: Value =
        serde_json::from_slice(&clock(t.path(), &["--json", "alarm", "ls"]).stdout).unwrap();
    assert_eq!(ls["items"].as_array().unwrap().len(), 1);

    assert_eq!(
        clock(t.path(), &["alarm", "rm", &id[..5]]).status.code(),
        Some(0)
    );
    let ls: Value =
        serde_json::from_slice(&clock(t.path(), &["--json", "alarm", "ls"]).stdout).unwrap();
    assert_eq!(ls["items"].as_array().unwrap().len(), 0);
    assert_eq!(
        clock(t.path(), &["alarm", "restore", &id]).status.code(),
        Some(0)
    );
    let ls: Value =
        serde_json::from_slice(&clock(t.path(), &["--json", "alarm", "ls"]).stdout).unwrap();
    assert_eq!(ls["items"].as_array().unwrap().len(), 1);
}

#[test]
fn clock_exit_codes() {
    let t = TempDir::new("clock-exit");
    // 2: bad usage.
    assert_eq!(
        clock(t.path(), &["alarm", "add", "25:99"]).status.code(),
        Some(2)
    );
    assert_eq!(clock(t.path(), &["bogus"]).status.code(), Some(2));
    assert_eq!(
        clock(t.path(), &["now", "--format", "%H"]).status.code(),
        Some(2)
    );
    // 1: an error (no such alarm).
    assert_eq!(
        clock(t.path(), &["alarm", "on", "zzzz"]).status.code(),
        Some(1)
    );
    // 3: the command needs a running Clock.
    assert_eq!(
        clock(t.path(), &["timer", "start", "5m"]).status.code(),
        Some(3)
    );
}

#[test]
fn clock_lunar_and_holidays() {
    let t = TempDir::new("clock-lunar");
    let out = clock(t.path(), &["--json", "lunar", "2026-09-25"]);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        (v["lunar"]["month"].as_u64(), v["lunar"]["day"].as_u64()),
        (Some(8), Some(15)),
        "2026 추석"
    );
    let out = clock(t.path(), &["lunar", "--to-solar", "1.1", "--year", "2027"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "2027-02-07");
    let h: Value =
        serde_json::from_slice(&clock(t.path(), &["--json", "holidays", "--year", "2026"]).stdout)
            .unwrap();
    assert!(
        h["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["date"] == "2026-06-03")
    );
}

fn json(o: &Output) -> Value {
    serde_json::from_str(&stdout(o)).unwrap_or_else(|e| panic!("not JSON ({e}): {}", stdout(o)))
}

/// What `day ls` shows from 2030-01-01 to 2030-01-24.
fn day_items(d: &Path) -> Vec<Value> {
    let v = json(&run(
        d,
        &[
            "--json",
            "day",
            "ls",
            "--from",
            "2030-01-01",
            "--to",
            "2030-01-24",
        ],
    ));
    v["items"].as_array().unwrap().clone()
}

#[test]
fn day_add_ls_edit_rm_restore() {
    let t = TempDir::new("day-crud");
    let d = t.path();
    let o = run(
        d,
        &[
            "--json",
            "day",
            "add",
            "팀 회의",
            "--at",
            "2030-01-10 15:00",
            "--for",
            "1h",
            "--days",
            "thu",
            "--remind",
            "-10m",
            "--tag",
            "주간",
        ],
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json(&o);
    let uid = v["item"]["id"].as_str().unwrap().to_string();
    assert!(
        v["item"]["start"]
            .as_str()
            .unwrap()
            .starts_with("2030-01-10T15:00:00")
    );
    // Weekly: three Thursdays in the window, `end` exclusive, ids with occurrences.
    let items = day_items(d);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["id"], format!("{uid}@2030-01-10T15:00"));
    assert!(items[0]["cal"]["name"].as_str().is_some());
    // Skip one, move one (this only), rename all.
    assert!(
        run(d, &["day", "skip", &format!("{uid}@2030-01-17T15:00")])
            .status
            .success()
    );
    assert!(
        run(
            d,
            &[
                "day",
                "mv",
                &format!("{uid}@2030-01-24T15:00"),
                "--at",
                "2030-01-24 17:00"
            ]
        )
        .status
        .success()
    );
    assert!(
        run(d, &["day", "edit", &uid[..12], "--title", "주간 회의"])
            .status
            .success()
    );
    let items = day_items(d);
    let titles: Vec<&str> = items.iter().map(|i| i["title"].as_str().unwrap()).collect();
    assert_eq!(titles, vec!["주간 회의", "주간 회의"]);
    assert!(
        items[1]["start"]
            .as_str()
            .unwrap()
            .starts_with("2030-01-24T17:00")
    );
    // Trash and back.
    assert!(run(d, &["day", "rm", &uid]).status.success());
    assert_eq!(day_items(d).len(), 0);
    assert!(run(d, &["day", "restore", &uid]).status.success());
    assert_eq!(day_items(d).len(), 2);
}

#[test]
fn day_all_day_ends_and_quick() {
    let t = TempDir::new("day-quick");
    let d = t.path();
    let v = json(&run(
        d,
        &[
            "--json",
            "day",
            "add",
            "여행",
            "--at",
            "2030-12-24",
            "--to",
            "2030-12-26",
        ],
    ));
    assert_eq!(v["item"]["start"], "2030-12-24");
    assert_eq!(v["item"]["end"], "2030-12-27");
    let o = run(
        d,
        &[
            "--json",
            "day",
            "quick",
            "--dry-run",
            "2030-03-05 14:00 치과 30분 @병원 #건강",
        ],
    );
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v = json(&o);
    assert_eq!(v["item"]["title"], "치과");
    assert!(
        v["item"]["start"]
            .as_str()
            .unwrap()
            .starts_with("2030-03-05T14:00")
    );
    assert!(
        v["item"]["end"]
            .as_str()
            .unwrap()
            .starts_with("2030-03-05T14:30")
    );
    // An ambiguous hour: a note by default, exit 2 with --strict.
    let o = run(
        d,
        &["day", "add", "x", "--at", "2030-03-05 3시", "--dry-run"],
    );
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("read as"));
    assert_eq!(
        run(
            d,
            &[
                "day",
                "--strict",
                "add",
                "x",
                "--at",
                "2030-03-05 3시",
                "--dry-run"
            ]
        )
        .status
        .code(),
        Some(2)
    );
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
    let v = json(&run(
        d,
        &[
            "--json",
            "agenda",
            "--from",
            "2030-12-01",
            "--to",
            "2030-12-31",
            "--holidays",
        ],
    ));
    let kinds: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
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
    let v = json(&run(
        d,
        &[
            "--json",
            "day",
            "add",
            "x",
            "--at",
            "2030-01-10 15:00",
            "--days",
            "thu",
            "--remind",
            "-10m",
        ],
    ));
    let item = v["item"].as_object().unwrap();
    for k in [
        "id",
        "title",
        "cal",
        "tint",
        "all_day",
        "start",
        "end",
        "tz",
        "rrule",
        "repeat",
        "lunar",
        "exdates",
        "reminders",
        "tags",
        "location",
        "note",
        "links",
        "read_only_rule",
    ] {
        assert!(item.contains_key(k), "event JSON lacks {k}");
    }
    assert_eq!(v["v"], 1);
    let v = json(&run(
        d,
        &[
            "--json",
            "day",
            "ls",
            "--from",
            "2030-01-01",
            "--to",
            "2030-01-12",
        ],
    ));
    let o = v["items"][0].as_object().unwrap();
    for k in [
        "kind", "id", "series", "title", "start", "end", "tz", "all_day", "cal", "tint", "links",
    ] {
        assert!(o.contains_key(k), "occurrence JSON lacks {k}");
    }
}

// ---------------------------------------------------------------- todo

fn okp(o: &Output) {
    assert!(
        o.status.success(),
        "exit {:?}: {}",
        o.status.code(),
        String::from_utf8_lossy(&o.stderr)
    );
}

fn ok(o: &Output) -> Value {
    assert!(
        o.status.success(),
        "exit {:?}: {}",
        o.status.code(),
        String::from_utf8_lossy(&o.stderr)
    );
    json(o)
}

/// How many items a `--json` list command shows.
fn count(d: &Path, args: &[&str]) -> usize {
    ok(&run(d, args))["items"].as_array().unwrap().len()
}

#[test]
fn todo_add_parse_ls_show_and_json_keys() {
    let t = TempDir::new("todo-add");
    let d = t.path();
    let v = ok(&run(
        d,
        &[
            "--json",
            "todo",
            "add",
            "보고서 2030-01-10 15:00 @업무 #보고 !",
            "--parse",
            "--remind",
            "-10m",
        ],
    ));
    assert_eq!(v["v"], 1);
    let it = &v["item"];
    for k in [
        "id",
        "title",
        "due",
        "tz",
        "done",
        "star",
        "tags",
        "list",
        "tint",
        "recurring",
        "remind_at",
        "links",
        "uri",
        "note",
        "repeat",
        "remind",
    ] {
        assert!(it.get(k).is_some(), "task JSON lacks {k}");
    }
    assert_eq!(it["title"], "보고서");
    assert!(
        it["due"]
            .as_str()
            .unwrap()
            .starts_with("2030-01-10T15:00:00")
    );
    assert!(
        it["remind_at"]
            .as_str()
            .unwrap()
            .starts_with("2030-01-10T14:50:00")
    );
    assert_eq!(it["tz"], Value::Null);
    assert_eq!(it["list"]["name"], "업무");
    assert_eq!(it["tags"][0], "보고");
    assert_eq!(it["star"], true);
    let id = it["id"].as_str().unwrap().to_string();
    assert_eq!(it["uri"], format!("glasslet:todo/{id}"));
    // Without --parse the marks stay in the title.
    let v = ok(&run(
        d,
        &["--json", "todo", "add", "끝! @업무", "--due", "2030-01-11"],
    ));
    assert_eq!(v["item"]["title"], "끝! @업무");
    assert_eq!(v["item"]["due"], "2030-01-11");
    assert_eq!(v["item"]["list"]["id"], "tasks");
    // ls: by list (초성 and name), by tag, by period; show by a prefix.
    assert_eq!(count(d, &["--json", "todo", "ls"]), 2);
    assert_eq!(count(d, &["--json", "todo", "ls", "--list", "ㅇㅁ"]), 1);
    assert_eq!(
        ok(&run(d, &["--json", "todo", "ls", "--tag", "보고"]))["items"][0]["id"],
        id.as_str()
    );
    let day = "2030-01-11";
    assert_eq!(
        count(d, &["--json", "todo", "ls", "--from", day, "--to", day]),
        1
    );
    assert_eq!(
        ok(&run(d, &["--json", "todo", "show", &id[..18]]))["item"]["id"],
        id.as_str()
    );
    let plain = stdout(&run(d, &["todo", "ls"]));
    assert!(plain.contains("○ 보고서 ★"), "{plain}");
    assert!(plain.ends_with("2 tasks"), "{plain}");
    // Reading never writes: no list from a --list that is not there.
    assert_eq!(
        run(d, &["todo", "ls", "--list", "없는목록"]).status.code(),
        Some(1)
    );
    assert_eq!(count(d, &["--json", "todo", "list", "ls"]), 2);
}

#[test]
fn todo_exit_codes_strict_and_ambiguous_ids() {
    let t = TempDir::new("todo-exit");
    let d = t.path();
    // Usage is 2, a missing task is 1.
    assert_eq!(run(d, &["todo", "add"]).status.code(), Some(2));
    assert_eq!(run(d, &["todo", "bogus"]).status.code(), Some(2));
    assert_eq!(run(d, &["todo", "show", "nope"]).status.code(), Some(1));
    assert_eq!(
        run(d, &["todo", "add", "x", "--remind", "-10m"])
            .status
            .code(),
        Some(2),
        "a reminder needs a due"
    );
    assert_eq!(
        run(
            d,
            &[
                "todo",
                "add",
                "x",
                "--due",
                "2030-01-10",
                "--repeat",
                "every fortnight"
            ]
        )
        .status
        .code(),
        Some(2)
    );
    // An hour alone: a note by default, 2 with --strict (nothing written either way: --dry-run).
    let o = run(
        d,
        &["todo", "add", "x 2030-01-10 3시", "--parse", "--dry-run"],
    );
    assert!(o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("read as"));
    assert_eq!(
        run(
            d,
            &[
                "todo",
                "--strict",
                "add",
                "x 2030-01-10 3시",
                "--parse",
                "--dry-run"
            ]
        )
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run(
            d,
            &["todo", "--strict", "add", "x", "--due", "2030-01-10 3시"]
        )
        .status
        .code(),
        Some(2)
    );
    assert!(
        !d.join("todo-data/lists").exists(),
        "a dry run and a usage error write nothing"
    );
    // Two tasks made in one go share the time part of their ids.
    let v = ok(&run_stdin(d, &["--json", "todo", "add", "-"], "a\nb\n"));
    let ids: Vec<String> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect();
    let common = ids[0]
        .chars()
        .zip(ids[1].chars())
        .take_while(|(a, b)| a == b)
        .count();
    assert!(common >= 1);
    let o = run(d, &["--json", "todo", "done", &ids[0][..common]]);
    assert_eq!(o.status.code(), Some(2), "an ambiguous prefix");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        err.contains(&ids[0]) && err.contains(&ids[1]),
        "the candidates: {err}"
    );
    assert_eq!(
        ok(&run(d, &["--json", "todo", "ls", "--view", "done"]))["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn todo_stdin_lines_and_strict_all_or_nothing() {
    let t = TempDir::new("todo-stdin");
    let d = t.path();
    // One ambiguous line with --strict: none of the lines is added.
    let o = run_stdin(
        d,
        &["todo", "--strict", "add", "-", "--parse"],
        "우유 2030-01-10\n빵 2030-01-10 3시\n",
    );
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(
        ok(&run(d, &["--json", "todo", "ls"]))["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let v = ok(&run_stdin(
        d,
        &["--json", "todo", "add", "-", "--parse", "--tag", "장보기"],
        "우유 @장보기\n\n빵 @장보기 #아침\n",
    ));
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    // `@장보기` made one list, used by both lines.
    assert_eq!(items[0]["list"]["id"], items[1]["list"]["id"]);
    assert_eq!(items[0]["list"]["name"], "장보기");
    assert_eq!(items[1]["tags"], serde_json::json!(["아침", "장보기"]));
}

#[test]
fn todo_done_undone_repeat_skip_and_expect_due() {
    let t = TempDir::new("todo-done");
    let d = t.path();
    let v = ok(&run(
        d,
        &[
            "--json",
            "todo",
            "add",
            "주간 보고",
            "--due",
            "2030-01-07 10:00",
            "--repeat",
            "매주 월",
        ],
    ));
    let id = v["item"]["id"].as_str().unwrap().to_string();
    assert_eq!(v["item"]["recurring"], true);
    assert_eq!(v["item"]["repeat"]["rrule"], "FREQ=WEEKLY;BYDAY=MO");
    // Not the open occurrence: nothing changes (exit 0, listed as unchanged).
    let v = ok(&run(
        d,
        &[
            "--json",
            "todo",
            "done",
            &id,
            "--expect-due",
            "2030-01-14T10:00",
        ],
    ));
    assert_eq!(v["unchanged"][0], id.as_str());
    let v = ok(&run(
        d,
        &[
            "--json",
            "todo",
            "done",
            &id,
            "--expect-due",
            "2030-01-07 10:00",
        ],
    ));
    assert!(
        v["items"][0]["due"]
            .as_str()
            .unwrap()
            .starts_with("2030-01-14T10:00")
    );
    assert_eq!(v["unchanged"].as_array().unwrap().len(), 0);
    // The finished occurrence is in the done view; undone brings it back.
    let done = ok(&run(d, &["--json", "todo", "ls", "--view", "done"]));
    assert_eq!(
        done["items"][0]["occurrence"],
        format!("{id}@2030-01-07T10:00")
    );
    let v = ok(&run(d, &["--json", "todo", "undone", &id]));
    assert!(
        v["items"][0]["due"]
            .as_str()
            .unwrap()
            .starts_with("2030-01-07T10:00")
    );
    // skip moves on without history; mv --at keeps the time for a date alone.
    let v = ok(&run(d, &["--json", "todo", "skip", &id]));
    assert!(
        v["item"]["due"]
            .as_str()
            .unwrap()
            .starts_with("2030-01-14T10:00")
    );
    let v = ok(&run(
        d,
        &["--json", "todo", "mv", &id, "--at", "2030-02-03"],
    ));
    assert!(
        v["items"][0]["due"]
            .as_str()
            .unwrap()
            .starts_with("2030-02-03T10:00")
    );
    assert_eq!(run(d, &["todo", "skip", "nope"]).status.code(), Some(1));
}

#[test]
fn todo_due_shows_finished_ones_too() {
    let t = TempDir::new("todo-due");
    let d = t.path();
    okp(&run(
        d,
        &[
            "todo",
            "add",
            "주간 보고",
            "--due",
            "2030-02-03 10:00",
            "--repeat",
            "매주 일",
        ],
    ));
    // due: what Day shows, finished ones too.
    let v = ok(&run(
        d,
        &["--json", "todo", "add", "x", "--due", "2030-02-04"],
    ));
    let x = v["item"]["id"].as_str().unwrap().to_string();
    okp(&run(d, &["todo", "done", &x]));
    let v = ok(&run(
        d,
        &[
            "--json",
            "todo",
            "due",
            "--from",
            "2030-02-01",
            "--to",
            "2030-02-28",
        ],
    ));
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[1]["done"], true);
    for k in [
        "id",
        "title",
        "due",
        "tz",
        "done",
        "list",
        "tint",
        "star",
        "recurring",
    ] {
        assert!(items[0].get(k).is_some(), "due JSON lacks {k}");
    }
}

#[test]
fn todo_edit_and_order() {
    let dir = TempDir::new("todo-edit");
    let d = dir.path();
    let a = ok(&run(d, &["--json", "todo", "add", "a", "--tag", "x"]))["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let b = ok(&run(d, &["--json", "todo", "add", "b"]))["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let v = ok(&run(
        d,
        &[
            "--json",
            "todo",
            "edit",
            &a,
            "--title",
            "A",
            "--tag",
            "y",
            "--untag",
            "x",
            "--star",
            "--due",
            "2030-03-01",
            "--link",
            "glasslet:memo/회의.md",
        ],
    ));
    assert_eq!(v["item"]["title"], "A");
    assert_eq!(v["item"]["tags"], serde_json::json!(["y"]));
    assert_eq!(v["item"]["links"][0]["app"], "memo");
    let v = ok(&run(
        d,
        &[
            "--json",
            "todo",
            "edit",
            &a,
            "--no-due",
            "--unstar",
            "--dry-run",
        ],
    ));
    assert_eq!(v["item"]["due"], Value::Null);
    assert_eq!(
        ok(&run(d, &["--json", "todo", "show", &a]))["item"]["star"],
        true,
        "a dry run writes nothing"
    );
    // Hand order: the newest is on top; b goes below a.
    okp(&run(d, &["todo", "order", &b, "--after", &a]));
    let ids: Vec<String> = ok(&run(d, &["--json", "todo", "ls", "--list", "tasks"]))["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, vec![a.clone(), b.clone()]);
    assert_eq!(run(d, &["todo", "order", &a]).status.code(), Some(2));
}

#[test]
fn todo_lists_add_rename_tint_rm_restore() {
    let dir = TempDir::new("todo-lists");
    let d = dir.path();
    let b = todo_id(d, &["--json", "todo", "add", "b"]);
    let l = ok(&run(
        d,
        &["--json", "todo", "list", "add", "집", "--tint", "ocean"],
    ))["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        run(d, &["todo", "list", "add", "y", "--tint", "sky"])
            .status
            .code(),
        Some(2)
    );
    okp(&run(d, &["todo", "mv", &b, "--list", "집"]));
    assert_eq!(
        ok(&run(d, &["--json", "todo", "show", &b]))["item"]["list"]["id"],
        l.as_str()
    );
    okp(&run(d, &["todo", "list", "rename", "집", "우리집"]));
    assert_eq!(
        ok(&run(
            d,
            &["--json", "todo", "list", "tint", "우리집", "forest"]
        ))["item"]["tint"],
        "forest"
    );
    okp(&run(d, &["todo", "list", "rm", "우리집"]));
    assert_eq!(run(d, &["todo", "show", &b]).status.code(), Some(1));
    okp(&run(d, &["todo", "list", "restore", "우리집"]));
    assert_eq!(
        ok(&run(d, &["--json", "todo", "show", &b]))["item"]["title"],
        "b"
    );
    assert_eq!(
        run(d, &["todo", "list", "rm", "tasks"]).status.code(),
        Some(2),
        "not the default list"
    );
}

#[test]
fn todo_trash_restore_and_purge() {
    let dir = TempDir::new("todo-trash");
    let d = dir.path();
    let a = todo_id(d, &["--json", "todo", "add", "A"]);
    let b = todo_id(d, &["--json", "todo", "add", "b"]);
    // Trash: rm, restore by a prefix, purge.
    okp(&run(d, &["todo", "rm", &a]));
    let v = ok(&run(d, &["--json", "todo", "trash", "ls"]));
    assert_eq!(v["items"][0]["id"], a.as_str());
    okp(&run(d, &["todo", "restore", &a[..20]]));
    assert_eq!(
        ok(&run(d, &["--json", "todo", "show", &a]))["item"]["title"],
        "A"
    );
    okp(&run(d, &["todo", "rm", &a]));
    assert_eq!(
        ok(&run(d, &["--json", "todo", "trash", "empty"]))["purged"],
        1
    );
    okp(&run(d, &["todo", "rm", "--purge", &b]));
    assert_eq!(
        ok(&run(d, &["--json", "todo", "trash", "ls"]))["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let v = ok(&run(d, &["--json", "todo", "doctor"]));
    assert_eq!(v["reminders_ok"], true);
    assert_eq!(v["conflicts"].as_array().unwrap().len(), 0);
}

#[test]
fn todo_data_dir_and_day_links() {
    let t = TempDir::new("todo-day");
    let d = t.path();
    // --data-dir (the root) without GLASSLET_TODO_DIR: <root>/todo.
    let root = d.join("root");
    let o = cmd(d)
        .env_remove("GLASSLET_TODO_DIR")
        .args(["todo", "--data-dir"])
        .arg(&root)
        .args(["add", "여기"])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(root.join("todo/lists/tasks.json").is_file());
    // `day todo` makes a linked task; agenda shows Todo's dues.
    let ev = ok(&run(
        d,
        &["--json", "day", "add", "회의", "--at", "2030-01-10 15:00"],
    ))["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let tid = ok(&run(d, &["--json", "day", "todo", &ev]))["todo"]
        .as_str()
        .unwrap()
        .to_string();
    let v = ok(&run(d, &["--json", "todo", "show", &tid]));
    assert_eq!(v["item"]["links"][0]["app"], "day");
    assert_eq!(v["item"]["links"][0]["id"], ev.as_str());
    let v = ok(&run(
        d,
        &[
            "--json",
            "agenda",
            "--from",
            "2030-01-10",
            "--to",
            "2030-01-10",
        ],
    ));
    let kinds: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, vec!["event", "todo"]);
}

/// Antigravity review (2026-12-03): rm/restore resolve every id first,
/// `--purge` is one match over trash and list, edit --dry-run follows the
/// real edit's rules, doctor sees corrupt files, `show` lists Day's links,
/// and `day todo` encodes the event id.
#[test]
fn todo_review_fixes() {
    let dir = TempDir::new("todo-review");
    let d = dir.path();
    let a = ok(&run(
        d,
        &[
            "--json",
            "todo",
            "add",
            "하나",
            "--due",
            "2030-01-10 15:00",
            "--remind",
            "-10m",
        ],
    ))["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    // One bad id: nothing is deleted.
    assert!(!run(d, &["todo", "rm", &a, "NOSUCH"]).status.success());
    assert_eq!(
        ok(&run(d, &["--json", "todo", "show", &a]))["item"]["id"],
        a.as_str()
    );
    // A reminder needs a due, also in a dry run; an empty title is refused.
    let v = ok(&run(
        d,
        &["--json", "todo", "edit", &a, "--no-due", "--dry-run"],
    ));
    assert!(v["item"]["remind"].is_null(), "{v}");
    assert_eq!(
        run(d, &["todo", "edit", &a, "--title", "", "--dry-run"])
            .status
            .code(),
        Some(2)
    );
    // --purge by the full id of a trashed task prints the full id.
    okp(&run(d, &["todo", "rm", &a]));
    let v = ok(&run(d, &["--json", "todo", "rm", "--purge", &a[..20]]));
    assert_eq!(v["removed"][0], a.as_str());
    // doctor: a corrupt done file and a corrupt reminders file.
    let second = ok(&run(d, &["--json", "todo", "add", "둘"]))["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::write(d.join("todo-data/lists/tasks.done.json"), "{oops").unwrap();
    let v = ok(&run(d, &["--json", "todo", "doctor"]));
    let rem = PathBuf::from(v["reminders"].as_str().unwrap());
    assert!(
        v["problems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["file"].as_str().unwrap().ends_with("tasks.done.json")),
        "{v}"
    );
    std::fs::create_dir_all(&rem).unwrap();
    std::fs::write(rem.join("todo.json"), "{oops").unwrap();
    let v = ok(&run(d, &["--json", "todo", "doctor"]));
    assert_eq!(v["reminders_ok"], false);
    // A Day event linking to the task shows in `todo show`.
    let ev = ok(&run(
        d,
        &[
            "--json",
            "day",
            "add",
            "시간 잡기",
            "--at",
            "2030-01-11 10:00",
            "--link",
            &format!("glasslet:todo/{second}"),
        ],
    ))["item"]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let v = ok(&run(d, &["--json", "todo", "show", &second]));
    assert!(
        v["item"]["linked_from"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x.as_str().unwrap().ends_with(&ev)),
        "{v}"
    );
    // `day todo` of an event whose UID holds `%`: the task links to that UID.
    let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:100%done\nSUMMARY:Imported\nDTSTART;TZID=Asia/Seoul:20301203T150000\nDTEND;TZID=Asia/Seoul:20301203T160000\nEND:VEVENT\nEND:VCALENDAR\n";
    ok(&run_stdin(d, &["--json", "day", "import", "-"], ics));
    let tid = ok(&run(d, &["--json", "day", "todo", "100%done"]))["todo"]
        .as_str()
        .unwrap()
        .to_string();
    let v = ok(&run(d, &["--json", "todo", "show", &tid]));
    assert_eq!(v["item"]["links"][0]["id"], "100%done");
}

fn todo_id(d: &Path, args: &[&str]) -> String {
    ok(&run(d, args))["item"]["id"]
        .as_str()
        .unwrap()
        .to_string()
}

fn todo_titles(d: &Path, extra: &[&str]) -> Vec<String> {
    let mut a = vec!["--json", "todo", "ls"];
    a.extend_from_slice(extra);
    ok(&run(d, &a))["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn todo_subtasks_indent_move_and_tree_ls() {
    let dir = TempDir::new("todo-sub");
    let d = dir.path();
    // A new task goes to the top: C, B, A in turn make A, B, C.
    todo_id(d, &["--json", "todo", "add", "C"]);
    let b = todo_id(d, &["--json", "todo", "add", "B"]);
    let a = todo_id(d, &["--json", "todo", "add", "A"]);
    assert_eq!(
        ok(&run(d, &["--json", "todo", "show", &a]))["item"]["parent"],
        Value::Null
    );
    // add --parent: a subtask of A, in A's list.
    let v = ok(&run(
        d,
        &["--json", "todo", "add", "A1", "--parent", &a[..18]],
    ));
    assert_eq!(v["item"]["parent"], a.as_str());
    assert_eq!(v["item"]["list"]["id"], "tasks");
    let a1 = v["item"]["id"].as_str().unwrap().to_string();
    todo_id(d, &["--json", "todo", "add", "A2", "--parent", &a]);
    assert_eq!(todo_titles(d, &[]), ["A", "A1", "A2", "B", "C"]);
    let plain = stdout(&run(d, &["todo", "ls"]));
    assert!(plain.contains("\n    ○ A1"), "{plain}");
    assert!(plain.starts_with("○ A"), "{plain}");
    // A subtask cannot have subtasks; a new list for a subtask is refused.
    assert_eq!(
        run(d, &["todo", "add", "x", "--parent", &a1]).status.code(),
        Some(2)
    );
    assert_eq!(
        run(d, &["todo", "add", "x @새목록", "--parse", "--parent", &a])
            .status
            .code(),
        Some(2)
    );
    // indent B: under A, at the end; again: no change.
    let v = ok(&run(d, &["--json", "todo", "indent", &b]));
    assert_eq!(v["changed"], true);
    assert_eq!(v["item"]["parent"], a.as_str());
    assert_eq!(
        ok(&run(d, &["--json", "todo", "indent", &b]))["changed"],
        false
    );
    assert_eq!(todo_titles(d, &[]), ["A", "A1", "A2", "B", "C"]);
    // move --up swaps B with A2, --down puts it back; at the end nothing changes.
    assert_eq!(
        ok(&run(d, &["--json", "todo", "move", &b, "--up"]))["changed"],
        true
    );
    assert_eq!(todo_titles(d, &[]), ["A", "A1", "B", "A2", "C"]);
    assert_eq!(
        ok(&run(d, &["--json", "todo", "move", &b, "--down"]))["changed"],
        true
    );
    assert_eq!(
        ok(&run(d, &["--json", "todo", "move", &b, "--down"]))["changed"],
        false
    );
    // outdent B: back to the top level, right after A.
    let v = ok(&run(d, &["--json", "todo", "outdent", &b]));
    assert_eq!(v["changed"], true);
    assert_eq!(v["item"]["parent"], Value::Null);
    assert_eq!(
        ok(&run(d, &["--json", "todo", "outdent", &b]))["changed"],
        false
    );
    assert_eq!(todo_titles(d, &[]), ["A", "A1", "A2", "B", "C"]);
}

#[test]
fn todo_move_to_a_parent_star_and_sort() {
    let dir = TempDir::new("todo-move");
    let d = dir.path();
    let last = todo_id(d, &["--json", "todo", "add", "C"]);
    let b = todo_id(d, &["--json", "todo", "add", "B"]);
    let a = todo_id(d, &["--json", "todo", "add", "A"]);
    let a1 = todo_id(d, &["--json", "todo", "add", "A1", "--parent", &a]);
    let a2 = todo_id(d, &["--json", "todo", "add", "A2", "--parent", &a]);
    // move --parent / --no-parent, and a place among the siblings.
    assert_eq!(
        ok(&run(d, &["--json", "todo", "move", &last, "--parent", &b]))["item"]["parent"],
        b.as_str()
    );
    assert_eq!(
        ok(&run(
            d,
            &["--json", "todo", "move", &last, "--no-parent", "--top"]
        ))["item"]["parent"],
        Value::Null
    );
    assert_eq!(todo_titles(d, &[]), ["C", "A", "A1", "A2", "B"]);
    assert_eq!(
        ok(&run(d, &["--json", "todo", "move", &a2, "--top"]))["item"]["parent"],
        a.as_str()
    );
    assert_eq!(todo_titles(d, &[]), ["C", "A", "A2", "A1", "B"]);
    assert_eq!(
        run(d, &["todo", "move", &a2, "--parent", &a, "--no-parent"])
            .status
            .code(),
        Some(2)
    );
    assert_eq!(
        run(d, &["todo", "move", &a2, "--up", "--down"])
            .status
            .code(),
        Some(2)
    );
    // agy review #19: --no-parent alone; a place under the same parent is a change.
    let v = ok(&run(
        d,
        &["--json", "todo", "move", &a1, "--top", "--parent", &a],
    ));
    assert_eq!(v["changed"], true);
    assert_eq!(todo_titles(d, &[]), ["C", "A", "A1", "A2", "B"]);
    let v = ok(&run(d, &["--json", "todo", "move", &a1, "--no-parent"]));
    assert_eq!(
        (v["changed"].clone(), v["item"]["parent"].clone()),
        (Value::Bool(true), Value::Null)
    );
    assert_eq!(todo_titles(d, &[]), ["C", "A", "A2", "A1", "B"]);
    assert_eq!(
        ok(&run(d, &["--json", "todo", "move", &a1, "--parent", &a]))["item"]["parent"],
        a.as_str()
    );
    assert_eq!(todo_titles(d, &[]), ["C", "A", "A2", "A1", "B"]);
    // star / unstar; --sort starred puts the starred top-level task first, with its subtasks under it.
    let v = ok(&run(d, &["--json", "todo", "star", &b[..18]]));
    assert_eq!(v["items"][0]["star"], true);
    assert_eq!(
        todo_titles(d, &["--sort", "starred"]),
        ["B", "C", "A", "A2", "A1"]
    );
    assert_eq!(todo_titles(d, &["--sort", "recent"])[0], "A");
    assert_eq!(todo_titles(d, &["--view", "starred"]), ["B"]);
    assert_eq!(
        run(d, &["todo", "ls", "--sort", "nope"]).status.code(),
        Some(2)
    );
    assert_eq!(
        ok(&run(d, &["--json", "todo", "unstar", &b]))["items"][0]["star"],
        false
    );
    assert_eq!(todo_titles(d, &["--view", "starred"]).len(), 0);
    // The subtask's JSON carries its parent in ls too.
    let items = ok(&run(d, &["--json", "todo", "ls"]))["items"].clone();
    assert_eq!(
        items
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["parent"] == a.as_str())
            .count(),
        2
    );
}

#[test]
fn memo_board_delete_asks_for_yes_when_it_holds_memos() {
    let d = TempDir::new("memo-board");
    let data = d.path().join("memo-data");
    std::fs::create_dir_all(data.join("업무/회의")).unwrap();
    std::fs::create_dir_all(data.join("빈 판")).unwrap();
    std::fs::write(data.join("업무/할 일.md"), "할 일").unwrap();
    std::fs::write(data.join("업무/회의/안건.md"), "안건").unwrap();
    let list = run(d.path(), &["memo", "board", "list", "--json"]);
    let v: Value = serde_json::from_slice(&list.stdout).unwrap();
    assert!(
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["board"] == "업무" && b["memos"] == 2 && b["boards"] == 1),
        "{v}"
    );
    // With memos: refused without --yes (exit 3), nothing moved.
    assert_eq!(
        run(d.path(), &["memo", "board", "delete", "업무"])
            .status
            .code(),
        Some(3)
    );
    assert!(data.join("업무/할 일.md").exists());
    let out = run(d.path(), &["memo", "board", "delete", "업무", "--yes"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!data.join("업무").exists());
    assert!(data.join(".glasslet/trash/업무/회의/안건.md").exists());
    // Empty: no --yes needed. Unknown: an error.
    assert_eq!(
        run(d.path(), &["memo", "board", "delete", "빈 판"])
            .status
            .code(),
        Some(0)
    );
    assert!(!data.join("빈 판").exists());
    assert_eq!(
        run(d.path(), &["memo", "board", "delete", "없음"])
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn memo_notes_new_find_edit_trash() {
    let d = TempDir::new("memo-notes");
    let data = d.path().join("memo-data");
    let new = ok(&run(
        d.path(),
        &[
            "--json",
            "memo",
            "new",
            "본문",
            "--title",
            "회의 안건",
            "--tint",
            "ocean",
        ],
    ));
    let id = new["memo"]["id"].as_str().unwrap().to_string();
    assert_eq!(new["memo"]["tint"], "ocean");
    assert_eq!(
        std::fs::read_to_string(data.join(format!("{id}.md"))).unwrap(),
        "# 회의 안건\n\n본문\n"
    );
    okp(&run(d.path(), &["memo", "board", "new", "업무"]));
    okp(&run(
        d.path(),
        &["memo", "new", "장보기", "--board", "업무 › "],
    ));
    // 초성 search, as the app's.
    let found = ok(&run(d.path(), &["--json", "memo", "search", "ㅎㅇ"]));
    assert_eq!(found["items"].as_array().unwrap().len(), 1);
    assert_eq!(found["items"][0]["id"], id.as_str());
    // A title finds it; --append adds a line.
    okp(&run(
        d.path(),
        &["memo", "edit", "회의 안건", "덧붙임", "--append"],
    ));
    // The shortest prefix no other memo shares: the board memo made in the
    // same second can share the first random letters too.
    let all = ok(&run(d.path(), &["--json", "memo", "ls"]));
    let common = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["id"].as_str())
        .filter(|other| *other != id)
        .map(|other| {
            id.bytes()
                .zip(other.bytes())
                .take_while(|(a, b)| a == b)
                .count()
        })
        .max()
        .unwrap_or(0);
    let prefix = &id[..(common + 1).max(17)];
    let shown = ok(&run(d.path(), &["--json", "memo", "show", prefix]));
    assert_eq!(shown["memo"]["text"], "# 회의 안건\n\n본문\n덧붙임\n");
    // Two memos made in one second share the id's start: exit 2.
    assert_eq!(run(d.path(), &["memo", "show", "2"]).status.code(), Some(2));
    okp(&run(d.path(), &["memo", "mv", &id, "업무"]));
    assert!(data.join(format!("업무/{id}.md")).exists());
    okp(&run(d.path(), &["memo", "rm", &id]));
    assert!(data.join(format!(".glasslet/trash/업무/{id}.md")).exists());
    // Emptying a full trash asks for --yes.
    assert_eq!(
        run(d.path(), &["memo", "trash", "empty"]).status.code(),
        Some(3)
    );
    okp(&run(d.path(), &["memo", "restore", "회의"]));
    assert!(data.join(format!("업무/{id}.md")).exists());
    assert_eq!(run(d.path(), &["memo", "nope"]).status.code(), Some(2));
}

/// A locked memo's `# title` stays plain unless titles are hidden: the
/// write warns, and `memo lock --titles hide` seals it.
#[test]
fn memo_locked_title_warns_and_can_be_sealed() {
    let dir = TempDir::new("memo-titles");
    let d = dir.path();
    let o = run(
        d,
        &["--json", "memo", "new", "1234", "--title", "통장 비번"],
    );
    let id = json(&o)["memo"]["id"].as_str().unwrap().to_string();
    let o = run_stdin(
        d,
        &["--json", "memo", "lock", &id, "--set", "--password-stdin"],
        "pw\n",
    );
    assert!(o.status.success(), "{o:?}");
    assert!(
        json(&o)["warnings"][0]
            .as_str()
            .unwrap()
            .contains("plain text")
    );
    let file = d.join("memo-data").join(format!("{id}.md"));
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("통장 비번")
    );
    // The password is needed: every locked memo is written again.
    assert_eq!(
        run(d, &["memo", "lock", "--titles", "hide"]).status.code(),
        Some(4)
    );
    let o = run_stdin(
        d,
        &[
            "--json",
            "memo",
            "lock",
            "--titles",
            "hide",
            "--password-stdin",
        ],
        "pw\n",
    );
    assert!(o.status.success(), "{o:?}");
    assert_eq!(json(&o)["rewritten"], 1);
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap()
            .contains("통장 비번")
    );
    let o = run_stdin(
        d,
        &["memo", "show", &id, "--raw", "--password-stdin"],
        "pw\n",
    );
    assert!(stdout(&o).contains("통장 비번"), "{o:?}");
    // A new memo in a locked board now gets no title line either.
    assert!(run(d, &["memo", "board", "new", "비밀"]).status.success());
    assert!(
        run_stdin(
            d,
            &["memo", "lock", "--board", "비밀", "--password-stdin"],
            "pw\n"
        )
        .status
        .success()
    );
    let o = run_stdin(
        d,
        &[
            "--json",
            "memo",
            "new",
            "x",
            "--title",
            "카드",
            "--board",
            "비밀",
            "--password-stdin",
        ],
        "pw\n",
    );
    assert!(o.status.success(), "{o:?}");
    assert!(json(&o).get("warnings").is_none());
}

/// A locked memo with the password "one" (its id, and the recovery key made
/// then), and the board 금고 with its own password.
fn password_board(d: &Path) -> (String, String) {
    // A first key elsewhere, with its own password.
    let o = run(d, &["--json", "memo", "new", "a", "--title", "일반"]);
    let a = json(&o)["memo"]["id"].as_str().unwrap().to_string();
    let o = run_stdin(
        d,
        &[
            "--json",
            "memo",
            "lock",
            &a,
            "--new-key",
            "--name",
            "일반",
            "--password-stdin",
        ],
        "one\n",
    );
    assert!(o.status.success(), "{o:?}");
    let rec = json(&o)["recovery"].as_str().unwrap().to_string();
    // The password board: a new key, its password on stdin.
    assert!(run(d, &["memo", "board", "new", "금고"]).status.success());
    let o = run_stdin(
        d,
        &[
            "--json",
            "memo",
            "lock",
            "--board",
            "금고",
            "--new-key",
            "--password-stdin",
        ],
        "금고암호\n",
    );
    // No key open: the new key is sealed to the recovery key this device
    // keeps (its public half is pinned in the state folder); none is made.
    assert!(o.status.success(), "{o:?}");
    assert!(json(&o)["recovery"].is_null());
    let pin = std::fs::read_dir(d.join("state").join("memo"))
        .unwrap()
        .flatten()
        .any(|e| e.file_name() == "recovery-pin");
    assert!(pin);
    (a, rec)
}

/// Notes into the board 금고, all sealed.
fn import_secrets(d: &Path, pwf: &str) {
    // 23 secrets in one import, one password.
    let lines = (0..23).fold(String::new(), |mut s, i| {
        let _ = writeln!(s, "{{\"text\":\"번호 {i}\",\"title\":\"비밀 {i}\"}}");
        s
    });
    let o = run_stdin(
        d,
        &[
            "--json",
            "memo",
            "import",
            "--jsonl",
            "--board",
            "금고",
            "--password-file",
            pwf,
        ],
        &lines,
    );
    assert!(o.status.success(), "{o:?}");
    let data = d.join("memo-data").join("금고");
    let files: Vec<String> = std::fs::read_dir(&data)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .map(|e| std::fs::read_to_string(e.path()).unwrap())
        .collect();
    assert_eq!(files.len(), 23);
    for f in &files {
        assert!(f.starts_with("<!-- glasslet-lock v2"));
        assert!(!f.contains("번호") && !f.contains("비밀"), "{f}");
    }
}

/// Keys apart (MEMO-LOCK-KEYS): a password board takes many memos with
/// one password, each key opens only its own memos, one recovery key.
#[test]
fn memo_password_board_and_keys() {
    let dir = TempDir::new("memo-keys");
    let d = dir.path();
    let pwf = d.join("pw.txt");
    std::fs::write(&pwf, "금고암호\n").unwrap();
    let pwf = pwf.to_str().unwrap();
    let (a, rec) = password_board(d);
    // A file line is never a new key's password.
    std::fs::write(d.join("pw.txt"), "one\n").unwrap();
    let o = run(
        d,
        &[
            "memo",
            "lock",
            "--board",
            "금고",
            "--new-key",
            "--password-file",
            pwf,
        ],
    );
    assert_eq!(o.status.code(), Some(2), "{o:?}");
    std::fs::write(d.join("pw.txt"), "금고암호\n").unwrap();
    import_secrets(d, pwf);
    let o = run(d, &["--json", "memo", "key", "ls"]);
    let keys = json(&o)["items"].as_array().unwrap().clone();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(
        keys.iter()
            .any(|k| k["memos"] == 23 && k["boards"][0] == "금고")
    );
    // Each password opens its own memos only.
    let one = keys.iter().find(|k| k["name"] == "일반").unwrap()["key"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        run_stdin(d, &["memo", "show", &a, "--password-stdin"], "금고암호\n")
            .status
            .code(),
        Some(4)
    );
    assert!(
        run_stdin(d, &["memo", "show", &a, "--password-stdin"], "one\n")
            .status
            .success()
    );
    // A new password for the first key: a new key id, the same name.
    let o = run_stdin(
        d,
        &["--json", "memo", "key", "passwd", &one, "--password-stdin"],
        "one\nuno\n",
    );
    assert!(o.status.success(), "{o:?}");
    assert!(
        run_stdin(d, &["memo", "show", &a, "--password-stdin"], "uno\n")
            .status
            .success()
    );
    assert_eq!(
        run_stdin(d, &["memo", "show", &a, "--password-stdin"], "one\n")
            .status
            .code(),
        Some(4)
    );
    // Unlocking the board makes its memos plain; the recovery key is one.
    let o = run(
        d,
        &[
            "--json",
            "memo",
            "unlock",
            "--board",
            "금고",
            "--password-file",
            pwf,
        ],
    );
    assert!(o.status.success(), "{o:?}");
    assert_eq!(json(&o)["memos"], 23);
    assert!(rec.len() > 30);
}

/// `memo import --jsonl`: one password for every line, the lines' own
/// dates, and a bad line makes nothing.
#[test]
fn memo_import_jsonl() {
    let dir = TempDir::new("memo-jsonl");
    let d = dir.path();
    let bad = "{\"text\":\"a\"}\n{\"text\":\"b\",\"board\":\"없음\"}\n";
    let o = run_stdin(d, &["memo", "import", "--jsonl"], bad);
    assert_eq!(o.status.code(), Some(2), "{o:?}");
    assert!(String::from_utf8_lossy(&o.stderr).contains("line 2"));
    assert_eq!(
        json(&run(d, &["--json", "memo", "ls"]))["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let good = "{\"text\":\"a\",\"created\":\"2018-03-01 09:30\"}\n\n{\"title\":\"t\",\"text\":\"b\",\"tint\":\"ocean\"}\n";
    let o = run_stdin(d, &["--json", "memo", "import", "--jsonl"], good);
    assert!(o.status.success(), "{o:?}");
    let m = json(&o)["memos"].as_array().unwrap().clone();
    assert_eq!(m.len(), 2);
    assert!(m[0]["id"].as_str().unwrap().starts_with("20180301-093000-"));
    assert_eq!(
        m[0]["modified"].as_str().unwrap().get(..16),
        Some("2018-03-01 09:30")
    );
    assert_eq!(m[1]["tint"], "ocean");
    let o = run(
        d,
        &["--json", "memo", "new", "c", "--created", "2019-05-05"],
    );
    assert!(
        json(&o)["memo"]["id"]
            .as_str()
            .unwrap()
            .starts_with("20190505-000000-")
    );
    // Ten digits are seconds, not taken; before 1970 neither.
    for bad in ["1700000000", "1969-07-20"] {
        let o = run(d, &["memo", "new", "c", "--created", bad]);
        assert_eq!(o.status.code(), Some(2), "{bad}: {o:?}");
    }
    // A number in a line is Unix ms.
    let o = run_stdin(
        d,
        &["--json", "memo", "import", "--jsonl"],
        "{\"text\":\"n\",\"created\":1700000000000}\n",
    );
    assert!(
        json(&o)["memos"][0]["id"]
            .as_str()
            .unwrap()
            .starts_with("2023111"),
        "{o:?}"
    );
    // A password with nothing locked would write plain text: refused.
    let o = run_stdin(
        d,
        &["memo", "import", "--jsonl", "--password-stdin"],
        "pw\n{\"text\":\"pin\"}\n",
    );
    assert_eq!(o.status.code(), Some(2), "{o:?}");
}

/// `sync pause` writes an end the apps read; it is never longer than a
/// day and `sync resume` ends it.
#[test]
fn sync_pause_and_resume() {
    let dir = TempDir::new("sync-pause");
    let d = dir.path();
    assert_eq!(
        run(d, &["sync", "pause", "--for", "25h"]).status.code(),
        Some(2)
    );
    let o = run(d, &["--json", "sync", "pause", "--for", "30m"]);
    assert!(o.status.success(), "{o:?}");
    let end = json(&o)["paused_until_ms"].as_i64().unwrap();
    let o = run(d, &["--json", "memo", "sync", "status"]);
    assert_eq!(json(&o)["paused_until_ms"].as_i64(), Some(end));
    let o = run(d, &["--json", "memo", "sync", "resume"]);
    assert_eq!(json(&o)["was_paused"], true);
    let o = run(d, &["--json", "sync", "status"]);
    assert!(json(&o)["paused_until_ms"].is_null());
}

/// Every file under `dir` (path, length), log files left out.
fn tree(dir: &Path) -> Vec<(String, u64)> {
    fn walk(d: &Path, root: &Path, out: &mut Vec<(String, u64)>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().to_string();
            if rel.contains("log") {
                continue;
            }
            if p.is_dir() {
                walk(&p, root, out);
            } else {
                out.push((rel, e.metadata().map_or(0, |m| m.len())));
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v.sort();
    v
}

/// `--help` after any subcommand prints help, exits 0 and changes nothing
/// (`day quick --help` once added an event named "--help"; `calc memory
/// clear --help` cleared the memory).
#[test]
fn help_anywhere_runs_nothing() {
    let dir = TempDir::new("help-runs-nothing");
    let d = dir.path();
    assert!(run(d, &["memo", "new", "x"]).status.success());
    assert!(run(d, &["todo", "add", "x"]).status.success());
    assert!(
        run(d, &["day", "add", "x", "--at", "2026-12-24 10:00"])
            .status
            .success()
    );
    assert!(run(d, &["calc", "memory", "set", "5"]).status.success());
    let before = tree(d);
    let cases: &[&[&str]] = &[
        &["memo", "new"],
        &["memo", "import"],
        &["memo", "ls"],
        &["memo", "search"],
        &["memo", "show"],
        &["memo", "edit"],
        &["memo", "lock"],
        &["memo", "unlock"],
        &["memo", "hide"],
        &["memo", "mv"],
        &["memo", "tint"],
        &["memo", "open"],
        &["memo", "rm"],
        &["memo", "restore"],
        &["memo", "trash", "empty"],
        &["memo", "board", "delete", "x"],
        &["memo", "sync", "off"],
        &["todo", "add", "y"],
        &["todo", "ls"],
        &["todo", "done", "x"],
        &["todo", "rm", "x"],
        &["todo", "trash", "empty"],
        &["todo", "list", "add", "z"],
        &["todo", "sync", "off"],
        &["day", "quick", "내일 3시"],
        &["day", "add", "y"],
        &["day", "rm", "x"],
        &["day", "import", "f.ics"],
        &["day", "cal", "add", "z"],
        &["day", "sync"],
        &["agenda"],
        &["clock", "resume-all"],
        &["clock", "snooze-all", "10m"],
        &["clock", "alarm", "add", "07:00"],
        &["clock", "timer", "start", "5m"],
        &["clock", "face", "next"],
        &["calc", "memory", "clear"],
        &["calc", "history", "clear"],
        &["sync", "off"],
        &["sync", "pause"],
        &["memo", "sync", "pause"],
        &["memo", "import", "--jsonl"],
        &["memo", "lock", "--titles", "hide"],
        &["sync", "memos", "off"],
        &["google", "remove", "a@b.c"],
    ];
    for c in cases {
        for flag in ["--help", "-h"] {
            let mut a = c.to_vec();
            a.push(flag);
            let out = run(d, &a);
            assert!(out.status.success(), "{a:?}: {out:?}");
            assert!(!out.stdout.is_empty(), "{a:?}: no help");
            assert_eq!(tree(d), before, "{a:?} changed a file");
        }
    }
    let out = run(d, &["calc", "memory", "--json"]);
    assert!(
        String::from_utf8_lossy(&out.stdout).contains('5'),
        "memory kept"
    );
}
