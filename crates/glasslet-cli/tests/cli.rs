use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

/// The CLI with every folder in a scratch place of its own.
struct Cli(PathBuf);

impl Drop for Cli {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The words of a command line; 'quotes' around a word keep its spaces.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, part) in line.split('\'').enumerate() {
        if i % 2 == 1 {
            out.push(part.to_string());
        } else {
            out.extend(part.split_whitespace().map(str::to_string));
        }
    }
    out
}

impl Cli {
    fn new(name: &str) -> Self {
        let p =
            std::env::temp_dir().join(format!("glasslet-cli-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }

    /// The config root, Todo's, Day's and Memo's data, state: never the
    /// user's real ones, whatever the environment holds.
    fn cmd(&self, line: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_glasslet-cli"));
        c.arg("--config-dir")
            .arg(&self.0)
            .args(words(line))
            .env("GLASSLET_CONFIG_DIR", &self.0)
            .env("GLASSLET_TODO_DIR", self.path("todo-data"))
            .env("GLASSLET_DAY_DIR", self.path("day-data"))
            .env("GLASSLET_MEMO_DIR", self.path("memo-data"))
            .env_remove("GLASSLET_STATE_DIR")
            .env_remove("GLASSLET_DATA_DIR")
            .env("LANG", "en_US.UTF-8");
        c
    }

    fn run(&self, line: &str) -> Output {
        self.cmd(line).output().unwrap()
    }

    /// The same with `input` on stdin.
    fn pipe(&self, line: &str, input: &str) -> Output {
        let mut child = self
            .cmd(line)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        child.wait_with_output().unwrap()
    }

    /// The command fails with this exit code; what it says on stderr.
    #[track_caller]
    fn fails(&self, code: i32, line: &str) -> String {
        failed(code, &self.run(line))
    }

    /// The plain output of a command that works.
    #[track_caller]
    fn text(&self, line: &str) -> String {
        good(&self.run(line))
    }

    /// The `--json` output of a command that works.
    #[track_caller]
    fn json(&self, line: &str) -> Value {
        parsed(&self.run(&format!("--json {line}")))
    }

    #[track_caller]
    fn json_in(&self, line: &str, input: &str) -> Value {
        parsed(&self.pipe(&format!("--json {line}"), input))
    }

    /// The items of a `--json` list command.
    #[track_caller]
    fn items(&self, line: &str) -> Vec<Value> {
        self.json(line)["items"].as_array().unwrap().clone()
    }

    /// One field of each listed item.
    #[track_caller]
    fn list(&self, line: &str, field: &str) -> Vec<String> {
        self.items(line).iter().map(|i| text(&i[field])).collect()
    }

    /// Runs a command that makes or changes one item: its id.
    #[track_caller]
    fn id(&self, line: &str) -> String {
        text(&self.json(line)["item"]["id"])
    }
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

#[track_caller]
fn failed(code: i32, o: &Output) -> String {
    assert_eq!(o.status.code(), Some(code), "{o:?}");
    err(o)
}

#[track_caller]
fn good(o: &Output) -> String {
    assert_eq!(o.status.code(), Some(0), "{}", err(o));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

#[track_caller]
fn parsed(o: &Output) -> Value {
    let s = good(o);
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("not JSON ({e}): {s}"))
}

#[track_caller]
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_else(|| panic!("no text: {v}")).into()
}

#[track_caller]
fn starts(v: &Value, prefix: &str) {
    assert!(text(v).starts_with(prefix), "{v} is not {prefix}...");
}

/// The `--json` field names are the CLI's contract with scripts.
#[track_caller]
fn has_keys(v: &Value, keys: &str) {
    for k in keys.split_whitespace() {
        assert!(v.get(k).is_some(), "no {k} in {v}");
    }
}

// ---------------------------------------------------------------- calc

#[test]
fn calc_formulas_units_currency_and_radix() {
    let c = Cli::new("calc");
    for (line, want) in [
        ("2^64+1", "18446744073709551617"),
        // Negative values without `--` are not options.
        ("'-2^8 + 1'", "-255"),
        ("-sin(30)", "-0.5"),
        ("unit 10 km mi --places 4", "6.2137"),
        ("cur 42.5 eur EUR", "42.5"),
        ("radix ff --to 2", "11111111"),
        ("radix bit xor 0xF0 0x0F --to 16 --prefix", "0xFF"),
        ("radix -ff --to 10", "-255"),
        ("radix --to 10 -- -f", "-15"),
    ] {
        assert_eq!(c.text(&format!("calc {line}")), want, "{line}");
    }
    let v = c.json("calc '0.1 + 0.2'");
    assert_eq!(
        (&v["result"], &v["expression"]),
        (&json!("0.3"), &json!("0.1 + 0.2"))
    );
    let v = c.json("calc unit -40 C F");
    assert_eq!(
        (&v["from"], &v["to"], &v["result"]),
        (&json!("°C"), &json!("°F"), &json!("-40"))
    );
    let v = c.json("calc cur 100 USD KRW --offline");
    assert_eq!(v["source"], "builtin");
    assert!(text(&v["result"]).parse::<f64>().unwrap() > 100_000.0);
    let v = c.json("calc radix 0xFF --to 10");
    assert_eq!(
        (&v["from"], &v["to"], &v["result"]),
        (&json!(16), &json!(10), &json!("255"))
    );
    // Values on stdin; `@` is the line before.
    assert_eq!(good(&c.pipe("calc", "sin(30) + cos(60)\n")), "1");
    assert_eq!(good(&c.pipe("calc --lines", "1 + 2\n@ * 10\n")), "3\n30");
    assert_eq!(good(&c.pipe("calc unit in cm", "1\n")), "2.54");
}

#[test]
fn calc_history_trash_restore_purge_and_memory() {
    let c = Cli::new("history");
    assert_eq!(c.json("calc '12 + 3' --save --memo first")["id"], 1);
    let v = c.json("calc '@ * 2' --save");
    assert_eq!((&v["result"], &v["id"]), (&json!("30"), &json!(2)));
    assert_eq!(c.json("calc history rm 1")["purged"], false);
    assert!(c.path("calc/trash/history.json").is_file());
    // Every list has the one shape {"v": 1, "items": [...]}.
    let v = c.json("calc history ls");
    assert_eq!(
        (&v["v"], v["items"].as_array().unwrap().len()),
        (&json!(1), 1)
    );
    c.text("calc history restore 1");
    assert_eq!(c.items("calc history ls").len(), 2);
    c.text("calc history rm 2 --purge");
    assert_eq!(c.items("calc history trash").len(), 0);

    c.text("calc memory set 10");
    assert_eq!(c.text("calc memory add 5"), "15");
    assert_eq!(c.text("calc '$ * 3'"), "45");
}

#[test]
fn a_corrupt_settings_file_is_not_overwritten() {
    let c = Cli::new("corrupt-settings");
    let settings = c.path("calc/settings.json");
    fs::create_dir_all(c.path("calc")).unwrap();
    fs::write(&settings, "{not valid json").unwrap();
    for line in ["calc memory set 777", "calc -s 1+1"] {
        c.fails(1, line);
        assert_eq!(fs::read_to_string(&settings).unwrap(), "{not valid json");
    }
}

/// 1: an error. 2: bad usage. 3: needs a running app.
#[test]
fn exit_codes_follow_the_spec() {
    let c = Cli::new("exit");
    c.text("--version");
    let e: Value = serde_json::from_str(&c.fails(1, "calc '1 / 0' --json")).unwrap();
    assert_eq!(e["exitCode"], 1);
    for (code, line) in [
        (2, "unknown-cmd"),
        (2, "calc -z 1+1"),
        (2, "calc radix 10 --to 99"),
        (2, "calc unit abc km mi"),
        (2, "clock alarm add 25:99"),
        (2, "clock bogus"),
        (2, "clock now --format %H"),
        (1, "clock alarm on zzzz"),
        (3, "clock timer start 5m"),
        (2, "day add x"),
        (1, "day show nope"),
        (2, "todo add"),
        (2, "todo bogus"),
        (1, "todo show nope"),
        (1, "todo skip nope"),
        // A reminder needs a due.
        (2, "todo add x --remind -10m"),
        (2, "todo add x --due 2030-01-10 --repeat 'every fortnight'"),
        (2, "todo ls --sort nope"),
        (2, "todo list add y --tint sky"),
        (2, "memo nope"),
    ] {
        c.fails(code, line);
    }
    assert!(
        !c.path("todo-data/lists").exists(),
        "an error writes nothing"
    );
}

// ---------------------------------------------------------------- clock

#[test]
fn clock_alarms_lunar_and_holidays() {
    let c = Cli::new("clock");
    let v = c.json("clock alarm add 07:30 --label wake --days mon-fri --skip-holidays");
    // The saved format's names (CLOCK-DESIGN §7), pinned.
    has_keys(
        &v,
        "id at title rrule time tz start lunar skip_holidays skip_next on sound snooze memo next",
    );
    assert_eq!(v["time"], "07:30");
    assert_eq!(v["rrule"], "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
    let id = text(&v["id"]);
    assert_eq!(c.list("clock alarm ls", "id"), [id.as_str()]);
    c.text(&format!("clock alarm rm {}", &id[..5]));
    assert_eq!(c.items("clock alarm ls").len(), 0);
    c.text(&format!("clock alarm restore {id}"));
    assert_eq!(c.items("clock alarm ls").len(), 1);

    let v = c.json("clock lunar 2026-09-25");
    assert_eq!(
        (&v["lunar"]["month"], &v["lunar"]["day"]),
        (&json!(8), &json!(15)),
        "추석"
    );
    assert_eq!(
        c.text("clock lunar --to-solar 1.1 --year 2027"),
        "2027-02-07"
    );
    let days = c.list("clock holidays --year 2026", "date");
    assert!(days.contains(&"2026-06-03".into()), "{days:?}");
}

// ---------------------------------------------------------------- day

#[test]
fn day_add_ls_edit_rm_restore() {
    let c = Cli::new("day-crud");
    let ls = "day ls --from 2030-01-01 --to 2030-01-24";
    let v = c.json("day add '팀 회의' --at '2030-01-10 15:00' --for 1h --days thu --remind -10m");
    assert_eq!(v["v"], 1);
    has_keys(
        &v["item"],
        "id title cal tint all_day start end tz rrule repeat lunar exdates reminders tags \
         location note links read_only_rule",
    );
    starts(&v["item"]["start"], "2030-01-10T15:00:00");
    let uid = text(&v["item"]["id"]);
    // Weekly: three Thursdays in the window, ids with occurrences.
    let items = c.items(ls);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["id"], format!("{uid}@2030-01-10T15:00"));
    has_keys(
        &items[0],
        "kind id series title start end tz all_day cal tint links",
    );
    // Skip one, move one (this only), rename all.
    c.text(&format!("day skip {uid}@2030-01-17T15:00"));
    c.text(&format!(
        "day mv {uid}@2030-01-24T15:00 --at '2030-01-24 17:00'"
    ));
    c.text(&format!("day edit {} --title '주간 회의'", &uid[..12]));
    assert_eq!(c.list(ls, "title"), ["주간 회의", "주간 회의"]);
    starts(&c.items(ls)[1]["start"], "2030-01-24T17:00");
    c.text(&format!("day rm {uid}"));
    assert_eq!(c.items(ls).len(), 0);
    c.text(&format!("day restore {uid}"));
    assert_eq!(c.items(ls).len(), 2);
}

#[test]
fn day_all_day_quick_and_import() {
    let c = Cli::new("day-quick");
    // `--to` is the last day, `end` is exclusive.
    let v = c.json("day add 여행 --at 2030-12-24 --to 2030-12-26");
    assert_eq!(
        (&v["item"]["start"], &v["item"]["end"]),
        (&json!("2030-12-24"), &json!("2030-12-27"))
    );
    let v = c.json("day quick --dry-run '2030-03-05 14:00 치과 30분 @병원 #건강'");
    assert_eq!(v["item"]["title"], "치과");
    starts(&v["item"]["start"], "2030-03-05T14:00");
    starts(&v["item"]["end"], "2030-03-05T14:30");

    // `%` in a UID: `day todo` links to that very UID.
    let ics = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:100%done\nSUMMARY:Imported\n\
        DTSTART;TZID=Asia/Seoul:20301203T150000\nDTEND;TZID=Asia/Seoul:20301203T160000\n\
        ATTENDEE:mailto:k@x\nEND:VEVENT\nEND:VCALENDAR\n";
    assert_eq!(c.json_in("day import -", ics)["added"], 1);
    let kinds = c.list(
        "agenda --from 2030-12-01 --to 2030-12-31 --holidays",
        "kind",
    );
    assert!(kinds.contains(&"event".into()) && kinds.contains(&"holiday".into()));
    let task = text(&c.json("day todo 100%done")["todo"]);
    let v = c.json(&format!("todo show {task}"));
    assert_eq!(v["item"]["links"][0]["id"], "100%done");
    let v = c.json("day doctor");
    assert_eq!((&v["events"], &v["conflicts"]), (&json!(2), &json!([])));
}

/// An hour without am or pm: a note by default, exit 2 with --strict.
#[test]
fn an_ambiguous_hour_is_a_note_or_strict_refuses_it() {
    let c = Cli::new("strict");
    for (app, rest) in [
        ("day", "add x --at '2030-03-05 3시' --dry-run"),
        ("todo", "add 'x 2030-01-10 3시' --parse --dry-run"),
    ] {
        let o = c.run(&format!("{app} {rest}"));
        good(&o);
        assert!(err(&o).contains("read as"), "{o:?}");
        c.fails(2, &format!("{app} --strict {rest}"));
    }
    c.fails(2, "todo --strict add x --due '2030-01-10 3시'");
    // One such line of many: none is added.
    let lines = "우유 2030-01-10\n빵 2030-01-10 3시\n";
    failed(2, &c.pipe("todo --strict add - --parse", lines));
    assert!(!c.path("todo-data/lists").exists());
}

// ---------------------------------------------------------------- todo

#[test]
fn todo_add_parse_ls_show_and_json_keys() {
    let c = Cli::new("todo-add");
    let v = c.json("todo add '보고서 2030-01-10 15:00 @업무 #보고 !' --parse --remind -10m");
    assert_eq!(v["v"], 1);
    let it = &v["item"];
    has_keys(
        it,
        "id title due tz done star tags list tint recurring remind_at links uri note repeat remind",
    );
    assert_eq!(it["title"], "보고서");
    starts(&it["due"], "2030-01-10T15:00:00");
    starts(&it["remind_at"], "2030-01-10T14:50:00");
    assert_eq!(it["list"]["name"], "업무");
    assert_eq!((&it["tags"], &it["star"]), (&json!(["보고"]), &json!(true)));
    let id = text(&it["id"]);
    assert_eq!(it["uri"], format!("glasslet:todo/{id}"));
    // Without --parse the marks stay in the title.
    let v = c.json("todo add '끝! @업무' --due 2030-01-11");
    assert_eq!(v["item"]["title"], "끝! @업무");
    assert_eq!(v["item"]["due"], "2030-01-11");
    assert_eq!(v["item"]["list"]["id"], "tasks");
    // By list (초성), by tag, by period; show by a prefix.
    assert_eq!(c.list("todo ls --list ㅇㅁ", "id"), [id.as_str()]);
    assert_eq!(c.list("todo ls --tag 보고", "id"), [id.as_str()]);
    assert_eq!(
        c.list("todo ls --from 2030-01-11 --to 2030-01-11", "title"),
        ["끝! @업무"]
    );
    assert_eq!(c.id(&format!("todo show {}", &id[..18])), id);
    let plain = c.text("todo ls");
    assert!(
        plain.contains("○ 보고서 ★") && plain.ends_with("2 tasks"),
        "{plain}"
    );
    // Reading never writes: no list from a --list that is not there.
    c.fails(1, "todo ls --list 없는목록");
    assert_eq!(c.items("todo list ls").len(), 2);
}

#[test]
fn todo_stdin_lines_and_an_ambiguous_id() {
    let c = Cli::new("todo-stdin");
    let v = c.json_in(
        "todo add - --parse --tag 장보기",
        "우유 @장보기\n\n빵 @장보기 #아침\n",
    );
    let items = v["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    // `@장보기` made one list, used by both lines.
    assert_eq!(items[0]["list"]["id"], items[1]["list"]["id"]);
    assert_eq!(items[1]["tags"], json!(["아침", "장보기"]));
    // Two tasks made in one go share the time part of their ids.
    let (a, b) = (text(&items[0]["id"]), text(&items[1]["id"]));
    let same = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y);
    let said = c.fails(2, &format!("todo done {}", &a[..same.count()]));
    assert!(said.contains(&a) && said.contains(&b), "{said}");
    assert_eq!(c.items("todo ls --view done").len(), 0);
}

#[test]
fn todo_done_undone_repeat_skip_and_expect_due() {
    let c = Cli::new("todo-done");
    let v = c.json("todo add '주간 보고' --due '2030-01-07 10:00' --repeat '매주 월'");
    let id = text(&v["item"]["id"]);
    assert_eq!(v["item"]["repeat"]["rrule"], "FREQ=WEEKLY;BYDAY=MO");
    // Not the open occurrence: nothing changes (exit 0, listed as unchanged).
    let v = c.json(&format!("todo done {id} --expect-due 2030-01-14T10:00"));
    assert_eq!(v["unchanged"], json!([id]));
    let v = c.json(&format!("todo done {id} --expect-due '2030-01-07 10:00'"));
    starts(&v["items"][0]["due"], "2030-01-14T10:00");
    assert_eq!(v["unchanged"], json!([]));
    // The finished occurrence is in the done view; undone brings it back.
    let done = c.list("todo ls --view done", "occurrence");
    assert_eq!(done, [format!("{id}@2030-01-07T10:00")]);
    let v = c.json(&format!("todo undone {id}"));
    starts(&v["items"][0]["due"], "2030-01-07T10:00");
    // skip moves on without history; mv --at keeps the time for a date alone.
    let v = c.json(&format!("todo skip {id}"));
    starts(&v["item"]["due"], "2030-01-14T10:00");
    assert_eq!(c.items("todo ls --view done").len(), 0);
    let v = c.json(&format!("todo mv {id} --at 2030-02-03"));
    starts(&v["items"][0]["due"], "2030-02-03T10:00");
    // due: what Day shows, finished ones too.
    let x = c.id("todo add x --due 2030-02-04");
    c.text(&format!("todo done {x}"));
    let due = c.items("todo due --from 2030-02-01 --to 2030-02-04");
    assert_eq!(due.len(), 2);
    has_keys(&due[0], "id title due tz done list tint star recurring");
    assert_eq!(due[1]["done"], true);
}

#[test]
fn todo_edit_and_dry_run() {
    let c = Cli::new("todo-edit");
    let a = c.id("todo add a --tag x --due 2030-01-10 --remind -10m");
    let v = c.json(&format!(
        "todo edit {a} --title A --tag y --untag x --star --link glasslet:memo/회의.md"
    ));
    assert_eq!(
        (&v["item"]["title"], &v["item"]["tags"]),
        (&json!("A"), &json!(["y"]))
    );
    assert_eq!(v["item"]["links"][0]["app"], "memo");
    // A dry run follows the real edit's rules (a reminder needs a due) and writes nothing.
    let v = c.json(&format!("todo edit {a} --no-due --unstar --dry-run"));
    assert_eq!(
        (&v["item"]["due"], &v["item"]["remind"]),
        (&Value::Null, &Value::Null)
    );
    let v = c.json(&format!("todo show {a}"));
    assert_eq!(
        (&v["item"]["star"], &v["item"]["due"]),
        (&json!(true), &json!("2030-01-10"))
    );
    c.fails(2, &format!("todo edit {a} --title '' --dry-run"));
    // Hand order: the newest is on top; b goes below a.
    let b = c.id("todo add b");
    c.text(&format!("todo order {b} --after {a}"));
    assert_eq!(c.list("todo ls", "title"), ["A", "b"]);
}

#[test]
fn todo_lists_trash_restore_and_purge() {
    let c = Cli::new("todo-lists");
    let b = c.id("todo add b");
    let home = c.id("todo list add 집 --tint ocean");
    c.text(&format!("todo mv {b} --list 집"));
    assert_eq!(
        c.json(&format!("todo show {b}"))["item"]["list"]["id"],
        home.as_str()
    );
    c.text("todo list rename 집 우리집");
    assert_eq!(
        c.json("todo list tint 우리집 forest")["item"]["tint"],
        "forest"
    );
    // A list goes to the trash with its tasks, and comes back with them.
    c.text("todo list rm 우리집");
    c.fails(1, &format!("todo show {b}"));
    c.text("todo list restore 우리집");
    assert_eq!(c.id(&format!("todo show {b}")), b);
    c.fails(2, "todo list rm tasks");

    // One bad id: nothing is deleted.
    let a = c.id("todo add A");
    c.fails(1, &format!("todo rm {a} NOSUCH"));
    assert_eq!(c.id(&format!("todo show {a}")), a);
    c.text(&format!("todo rm {a}"));
    assert_eq!(c.list("todo trash ls", "id"), [a.as_str()]);
    c.text(&format!("todo restore {}", &a[..20]));
    assert_eq!(c.id(&format!("todo show {a}")), a);
    // --purge finds a task in the trash too, and prints its full id.
    c.text(&format!("todo rm {a}"));
    let v = c.json(&format!("todo rm --purge {}", &a[..20]));
    assert_eq!(v["removed"], json!([a]));
    c.text(&format!("todo rm {b}"));
    assert_eq!(c.json("todo trash empty")["purged"], 1);
    assert_eq!(c.items("todo trash ls").len(), 0);
}

#[test]
fn todo_doctor_sees_corrupt_files() {
    let c = Cli::new("todo-doctor");
    c.text("todo add x");
    let v = c.json("todo doctor");
    assert_eq!(
        (&v["reminders_ok"], &v["conflicts"]),
        (&json!(true), &json!([]))
    );
    let reminders = PathBuf::from(text(&v["reminders"]));
    fs::create_dir_all(&reminders).unwrap();
    fs::write(reminders.join("todo.json"), "{oops").unwrap();
    fs::write(c.path("todo-data/lists/tasks.done.json"), "{oops").unwrap();
    let v = c.json("todo doctor");
    assert_eq!(v["reminders_ok"], false);
    let files = v["problems"].as_array().unwrap();
    assert!(
        files
            .iter()
            .any(|p| text(&p["file"]).ends_with("tasks.done.json")),
        "{v}"
    );
}

#[test]
fn todo_data_dir_and_day_links() {
    let c = Cli::new("todo-links");
    // --data-dir (the root) without GLASSLET_TODO_DIR: <root>/todo.
    let root = c.path("root");
    let line = format!("todo --data-dir '{}' add 여기", root.display());
    good(
        &c.cmd(&line)
            .env_remove("GLASSLET_TODO_DIR")
            .output()
            .unwrap(),
    );
    assert!(root.join("todo/lists/tasks.json").is_file());
    // `day todo` makes a linked task; the agenda shows both.
    let ev = c.id("day add 회의 --at '2030-01-10 15:00'");
    let task = text(&c.json(&format!("day todo {ev}"))["todo"]);
    let v = c.json(&format!("todo show {task}"));
    assert_eq!(
        (&v["item"]["links"][0]["app"], &v["item"]["links"][0]["id"]),
        (&json!("day"), &json!(ev))
    );
    assert_eq!(
        c.list("agenda --from 2030-01-10 --to 2030-01-10", "kind"),
        ["event", "todo"]
    );
    // A Day event that links to a task shows in `todo show`.
    let ev = c.id(&format!(
        "day add x --at '2030-01-11 10:00' --link glasslet:todo/{task}"
    ));
    let v = c.json(&format!("todo show {task}"));
    let from = v["item"]["linked_from"].as_array().unwrap();
    assert!(from.iter().any(|x| text(x).ends_with(&ev)), "{v}");
}

#[test]
fn todo_subtasks_move_star_and_sort() {
    let c = Cli::new("todo-sub");
    // A new task goes to the top: C, B, A in turn make A, B, C.
    let last = c.id("todo add C");
    let b = c.id("todo add B");
    let a = c.id("todo add A");
    let v = c.json(&format!("todo add A1 --parent {}", &a[..18]));
    assert_eq!(
        (&v["item"]["parent"], &v["item"]["list"]["id"]),
        (&json!(a), &json!("tasks"))
    );
    let a1 = text(&v["item"]["id"]);
    let a2 = c.id(&format!("todo add A2 --parent {a}"));
    let plain = c.text("todo ls");
    assert!(
        plain.starts_with("○ A") && plain.contains("\n    ○ A1"),
        "{plain}"
    );
    // A subtask has no subtasks, and stays in its parent's list.
    c.fails(2, &format!("todo add x --parent {a1}"));
    c.fails(2, &format!("todo add 'x @새목록' --parse --parent {a}"));
    c.fails(2, &format!("todo move {a2} --parent {a} --no-parent"));
    c.fails(2, &format!("todo move {a2} --up --down"));

    // Each step: the command, whether it changed anything, the parent and the order after it.
    let top = Value::Null;
    let (in_a, in_b) = (json!(a), json!(b));
    for (line, changed, parent, order) in [
        (format!("indent {b}"), true, &in_a, "A A1 A2 B C"),
        (format!("indent {b}"), false, &in_a, "A A1 A2 B C"),
        (format!("move {b} --up"), true, &in_a, "A A1 B A2 C"),
        (format!("move {b} --down"), true, &in_a, "A A1 A2 B C"),
        (format!("move {b} --down"), false, &in_a, "A A1 A2 B C"),
        (format!("outdent {b}"), true, &top, "A A1 A2 B C"),
        (format!("outdent {b}"), false, &top, "A A1 A2 B C"),
        (
            format!("move {last} --parent {b}"),
            true,
            &in_b,
            "A A1 A2 B C",
        ),
        (
            format!("move {last} --no-parent --top"),
            true,
            &top,
            "C A A1 A2 B",
        ),
        // A place under the same parent is a change; --no-parent alone too.
        (
            format!("move {a2} --top --parent {a}"),
            true,
            &in_a,
            "C A A2 A1 B",
        ),
        (format!("move {a1} --no-parent"), true, &top, "C A A2 A1 B"),
        (
            format!("move {a1} --parent {a}"),
            true,
            &in_a,
            "C A A2 A1 B",
        ),
    ] {
        let v = c.json(&format!("todo {line}"));
        assert_eq!(
            (&v["changed"], &v["item"]["parent"]),
            (&json!(changed), parent),
            "{line}"
        );
        assert_eq!(c.list("todo ls", "title").join(" "), order, "{line}");
    }
    // Starred first: the top-level task, the subtasks under theirs.
    let v = c.json(&format!("todo star {b}"));
    assert_eq!(v["items"][0]["star"], true);
    assert_eq!(
        c.list("todo ls --sort starred", "title"),
        ["B", "C", "A", "A2", "A1"]
    );
    assert_eq!(c.list("todo ls --view starred", "title"), ["B"]);
    c.text(&format!("todo unstar {b}"));
    assert_eq!(c.items("todo ls --view starred").len(), 0);
}

// ---------------------------------------------------------------- memo

#[test]
fn memo_board_delete_asks_for_yes_when_it_holds_memos() {
    let c = Cli::new("memo-board");
    let data = c.path("memo-data");
    fs::create_dir_all(data.join("업무/회의")).unwrap();
    fs::create_dir_all(data.join("빈 판")).unwrap();
    fs::write(data.join("업무/할 일.md"), "할 일").unwrap();
    fs::write(data.join("업무/회의/안건.md"), "안건").unwrap();
    let boards = c.items("memo board list");
    let work = boards.iter().find(|b| b["board"] == "업무").unwrap();
    assert_eq!((&work["memos"], &work["boards"]), (&json!(2), &json!(1)));
    // With memos: refused without --yes, nothing moved.
    c.fails(3, "memo board delete 업무");
    assert!(data.join("업무/할 일.md").exists());
    c.text("memo board delete 업무 --yes");
    assert!(!data.join("업무").exists());
    assert!(data.join(".glasslet/trash/업무/회의/안건.md").exists());
    // Empty: no --yes needed. Unknown: an error.
    c.text("memo board delete '빈 판'");
    assert!(!data.join("빈 판").exists());
    c.fails(1, "memo board delete 없음");
}

#[test]
fn memo_new_find_edit_trash() {
    let c = Cli::new("memo-notes");
    let data = c.path("memo-data");
    let v = c.json("memo new 본문 --title '회의 안건' --tint ocean --created 2019-05-05");
    assert_eq!(v["memo"]["tint"], "ocean");
    let id = text(&v["memo"]["id"]);
    assert!(id.starts_with("20190505-000000-"), "{id}");
    let saved = fs::read_to_string(data.join(format!("{id}.md"))).unwrap();
    assert_eq!(saved, "# 회의 안건\n\n본문\n");
    c.text("memo board new 업무");
    c.text("memo new 장보기 --board '업무 › '");
    // 초성 search, as the app's; a title or an id's start names a memo.
    assert_eq!(c.list("memo search ㅎㅇ", "id"), [id.as_str()]);
    c.text("memo edit '회의 안건' 덧붙임 --append");
    let v = c.json("memo show 20190505");
    assert_eq!(v["memo"]["text"], "# 회의 안건\n\n본문\n덧붙임\n");
    // Both ids start with 2.
    c.fails(2, "memo show 2");
    c.text(&format!("memo mv {id} 업무"));
    assert!(data.join(format!("업무/{id}.md")).exists());
    c.text(&format!("memo rm {id}"));
    assert!(data.join(format!(".glasslet/trash/업무/{id}.md")).exists());
    c.fails(3, "memo trash empty");
    c.text("memo restore 회의");
    assert!(data.join(format!("업무/{id}.md")).exists());
}

/// A locked memo's `# title` stays plain unless titles are hidden: the write
/// warns, `memo lock --titles hide` seals it. Then a new password.
#[test]
fn memo_lock_hides_titles_and_takes_a_new_password() {
    let c = Cli::new("memo-titles");
    let id = text(&c.json("memo new 1234 --title '통장 비번'")["memo"]["id"]);
    let file = c.path(&format!("memo-data/{id}.md"));
    let v = c.json_in(&format!("memo lock {id} --set --password-stdin"), "one\n");
    assert!(text(&v["warnings"][0]).contains("plain text"));
    let disk = fs::read_to_string(&file).unwrap();
    assert!(
        disk.contains("통장 비번") && !disk.contains("1234"),
        "{disk}"
    );
    // The password is needed: every locked memo is written again.
    c.fails(4, "memo lock --titles hide");
    let v = c.json_in("memo lock --titles hide --password-stdin", "one\n");
    assert_eq!(v["rewritten"], 1);
    assert!(!fs::read_to_string(&file).unwrap().contains("통장 비번"));

    let key = c.list("memo key ls", "key").remove(0);
    c.json_in(
        &format!("memo key passwd {key} --password-stdin"),
        "one\nuno\n",
    );
    let show = format!("memo show {id} --raw --password-stdin");
    failed(4, &c.pipe(&show, "one\n"));
    let shown = good(&c.pipe(&show, "uno\n"));
    assert!(
        shown.contains("통장 비번") && shown.contains("1234"),
        "{shown}"
    );
}

/// Keys apart (MEMO-LOCK-KEYS): a password board takes many memos with one
/// password, each key opens only its own memos, one recovery key.
#[test]
fn memo_password_board_and_keys() {
    let c = Cli::new("memo-keys");
    let a = text(&c.json("memo new a")["memo"]["id"]);
    let line = format!("memo lock {a} --new-key --name 일반 --password-stdin");
    assert!(text(&c.json_in(&line, "one\n")["recovery"]).len() > 30);
    // No key open: the board's key is sealed to the recovery key this device
    // keeps (its public half is pinned in the state folder); none is made.
    c.text("memo board new 금고");
    let v = c.json_in(
        "memo lock --board 금고 --new-key --password-stdin",
        "금고암호\n",
    );
    assert!(v["recovery"].is_null());
    let state = fs::read_dir(c.path("state/memo")).unwrap().flatten();
    assert!(state.into_iter().any(|e| e.file_name() == "recovery-pin"));
    // A file line is never a new key's password.
    let pw = c.path("pw.txt");
    fs::write(&pw, "금고암호\n").unwrap();
    let pw = format!("--password-file '{}'", pw.display());
    c.fails(2, &format!("memo lock --board 금고 --new-key {pw}"));

    // One password for the whole import; every file is sealed.
    let lines = "{\"text\":\"번호 1\",\"title\":\"비밀 1\"}\n{\"text\":\"번호 2\"}\n";
    c.json_in(&format!("memo import --jsonl --board 금고 {pw}"), lines);
    let sealed: Vec<String> = fs::read_dir(c.path("memo-data/금고"))
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
        .map(|e| fs::read_to_string(e.path()).unwrap())
        .collect();
    assert_eq!(sealed.len(), 2);
    for f in &sealed {
        assert!(f.starts_with("<!-- glasslet-lock v2"));
        assert!(!f.contains("번호") && !f.contains("비밀"), "{f}");
    }
    let keys = c.items("memo key ls");
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(
        keys.iter()
            .any(|k| k["memos"] == 2 && k["boards"][0] == "금고")
    );
    c.fails(4, &format!("memo show {a} {pw}"));
    // Unlocking the board makes its memos plain.
    assert_eq!(
        c.json(&format!("memo unlock --board 금고 {pw}"))["memos"],
        2
    );
}

/// `memo import --jsonl`: the lines' own dates, and a bad line makes nothing.
#[test]
fn memo_import_jsonl() {
    let c = Cli::new("memo-jsonl");
    let import = "memo import --jsonl";
    let bad = "{\"text\":\"a\"}\n{\"text\":\"b\",\"board\":\"없음\"}\n";
    assert!(failed(2, &c.pipe(import, bad)).contains("line 2"));
    assert_eq!(c.items("memo ls").len(), 0);
    // A number is Unix ms.
    let good = "{\"text\":\"a\",\"created\":\"2018-03-01 09:30\"}\n\n\
        {\"text\":\"b\",\"tint\":\"ocean\",\"created\":1700000000000}\n";
    let v = c.json_in(import, good);
    let m = v["memos"].as_array().unwrap();
    assert_eq!(m.len(), 2);
    starts(&m[0]["id"], "20180301-093000-");
    starts(&m[0]["modified"], "2018-03-01 09:30");
    starts(&m[1]["id"], "2023111");
    assert_eq!(m[1]["tint"], "ocean");
    // Ten digits are seconds, not taken; before 1970 neither.
    for bad in ["1700000000", "1969-07-20"] {
        c.fails(2, &format!("memo new c --created {bad}"));
    }
    // A password with nothing locked would write plain text: refused.
    let line = format!("{import} --password-stdin");
    failed(2, &c.pipe(&line, "pw\n{\"text\":\"pin\"}\n"));
}

// ---------------------------------------------------------------- sync, help

/// `sync pause` writes an end the apps read; it is never longer than a day
/// and `sync resume` ends it.
#[test]
fn sync_pause_and_resume() {
    let c = Cli::new("sync-pause");
    c.fails(2, "sync pause --for 25h");
    let end = c.json("sync pause --for 30m")["paused_until_ms"].clone();
    assert!(end.is_i64());
    assert_eq!(c.json("memo sync status")["paused_until_ms"], end);
    assert_eq!(c.json("memo sync resume")["was_paused"], true);
    assert!(c.json("sync status")["paused_until_ms"].is_null());
}

/// Every file under `dir` with its bytes, log files left out.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        if e.file_name().to_string_lossy().contains("log") {
            continue;
        }
        let p = e.path();
        if p.is_dir() {
            out.extend(tree(&p));
        } else {
            out.push((p.clone(), fs::read(&p).unwrap()));
        }
    }
    out.sort();
    out
}

/// `--help` after any subcommand prints help, exits 0 and changes nothing
/// (`day quick --help` once added an event named "--help"; `calc memory
/// clear --help` cleared the memory).
#[test]
fn help_anywhere_runs_nothing() {
    let c = Cli::new("help-runs-nothing");
    for line in [
        "memo new x",
        "todo add x",
        "day add x --at '2026-12-24 10:00'",
        "calc memory set 5",
        "calc 1+1 --save",
    ] {
        c.text(line);
    }
    let before = tree(&c.0);
    for line in [
        "memo new",
        "memo import --jsonl",
        "memo lock --titles hide",
        "memo hide",
        "memo rm",
        "memo trash empty",
        "memo board delete x",
        "todo add y",
        "todo done x",
        "todo rm x",
        "todo trash empty",
        "todo list add z",
        "day quick '내일 3시'",
        "day add y",
        "day rm x",
        "day import f.ics",
        "day cal add z",
        "day sync",
        "clock snooze-all 10m",
        "clock alarm add 07:00",
        "clock timer start 5m",
        "calc memory clear",
        "calc history clear",
        "sync off",
        "sync pause",
        "google remove a@b.c",
    ] {
        for flag in ["--help", "-h"] {
            let help = c.text(&format!("{line} {flag}"));
            assert!(!help.is_empty(), "{line} {flag}");
            assert!(tree(&c.0) == before, "{line} {flag} changed a file");
        }
    }
}
