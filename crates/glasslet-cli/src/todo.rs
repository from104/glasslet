//! `glasslet-cli todo`: Glasslet Todo from the command line (TODO-DESIGN §14,
//! DAY-TODO-CONTRACT §8, §10.6). It shares glasslet-todo-core with the app;
//! Todo need not be running. Reading commands never write (no default list,
//! no list from an `@name`), and neither does `--dry-run`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use crate::cli::{CliError, CliResult, EXIT_USAGE, GlobalOpts, is_help, print_out, read_stdin_all};
use crate::day::{no_more, take_all, take_flag, take_opt};
use glasslet_cal_core::Date;
use glasslet_cal_core::rule::Rule;
use glasslet_cal_core::when::{Civil, parse_when, relative};
use glasslet_clock_core::parse;
use glasslet_todo_core::due::task_json;
use glasslet_todo_core::model::History;
use glasslet_todo_core::quick::{self, ListPick};
use glasslet_todo_core::store::At;
use glasslet_todo_core::{
    Change, Due, Expect, Link, NewTask, Place, Remind, Repeat, RepeatFrom, Roots, Row, Sort, Store,
    Task, View, WriteError,
};
use serde_json::{Value, json};

pub(crate) const HELP: &str = "\
glasslet-cli todo — Glasslet Todo (tasks) from the command line

Usage:
  todo add TITLE|- [--due WHEN] [--list L] [--parent ID] [--note TEXT|-] [--star] [--tag T]... [--remind -10m]
           [--repeat RULE] [--repeat-from due|done] [--link glasslet:memo/…]... [--parse] [--dry-run]
           (\"-\" adds one task per line of standard input; marks in the title only with --parse:
            \"보고서 내일 3시 @업무 #보고 !\" → due, list, tag, star)
  todo ls [--list L] [--view today|upcoming|overdue|done|starred|all] [--sort mine|date|starred|recent]
          [--today|--week|--month|--from WHEN --to WHEN] [--search Q] [--tag T]... [--star] [--limit N]
          (a list and the all view show subtasks indented under their parent; --json has \"parent\")
  todo show ID                       every field, links both ways, the next reminder
  todo open ID                       show it in Glasslet Todo
  todo fullscreen [on|off]           Glasslet Todo full screen (no word: flip)
  todo maximize [on|off]             Glasslet Todo maximized to the work area (no word: flip)
  todo edit ID [add's options] [--title T] [--no-due] [--no-remind] [--no-repeat] [--unstar] [--untag T]...
  todo done|undone ID... [--expect-due WHEN]   a repeat finishes (or opens again) one occurrence
  todo skip ID                       a repeat's open occurrence moves on without being done
  todo mv ID... [--list L] [--at WHEN]
  todo move ID (--up|--down|--top|--bottom|--before ID|--after ID) [--parent ID|--no-parent]
                                     a place among its siblings, or under another parent
  todo indent|outdent ID             make it a subtask of the task above it | back to the top level
  todo star|unstar ID...
  todo order ID (--before ID|--after ID|--top|--bottom)
  todo rm ID... [--purge]            to the trash (--purge deletes for good)
  todo restore ID...                 from the trash
  todo trash ls | trash empty
  todo list ls | list add NAME [--tint T] | list rename L NAME | list tint L T | list rm L | list restore L
  todo due [--from WHEN --to WHEN]   due tasks, finished ones too (what Day shows)
  todo doctor                        folders, conflict copies, unreadable files, reminders
  todo sync [now|status|on|off|backups]   with Google Drive (todo sync --help)

RULE: daily|매일, weekdays|평일, weekend|주말, weekly|매주 [mon,wed|월,수], mon-fri|월-금,
  every 2w|3d (2주, 3일), monthly|매월, yearly|매년, or an RRULE (FREQ=WEEKLY;BYDAY=MO).
WHEN: 2026-12-24, 12/24, 내일, 금요일, 다음주 월, +3d, 14:00, 오후 3시, \"내일 3시\", tomorrow 2pm.
  An hour alone (3시) is read as 1–6 → afternoon, else the nearest one ahead; a note goes
  to stderr; --strict makes it exit 2 instead.
ID: the start of an id is enough (several matches: exit 2 and the candidates).
L: a list's name, the start of it, its 초성 (ㅇㅁ), or its id.
Options: --json, --config-dir DIR, --data-dir DIR (or GLASSLET_TODO_DIR), --strict.
Exit codes: 0 ok, 1 error, 2 usage.";

struct Ctx<'a> {
    opts: &'a GlobalOpts,
    store: Store,
    /// `--data-dir` (Day's folder for `show`'s incoming links).
    data_dir: Option<PathBuf>,
    strict: bool,
    lang: &'static str,
    now: i64,
}

impl Ctx<'_> {
    fn ko(&self) -> bool {
        self.lang == "ko"
    }

    fn today(&self) -> Date {
        self.store.today(self.now)
    }

    fn civil(&self) -> Civil {
        self.store.zone.civil(self.now)
    }

    fn list_id(&self, q: &str) -> CliResult<String> {
        self.store
            .find_list(q)
            .map(|l| l.id.clone())
            .ok_or_else(|| CliError::err(format!("no list \"{q}\" (todo list ls)")))
    }

    fn task(&self, id: &str) -> CliResult<&Task> {
        self.store
            .get(id)
            .ok_or_else(|| CliError::err(format!("no task {id}")))
    }
}

fn werr(e: WriteError) -> CliError {
    match e {
        WriteError::Ambiguous(_) | WriteError::Usage(_) => CliError::usage(e.to_string()),
        e => CliError::err(e.to_string()),
    }
}

/// The first argument when it is not an option.
fn first_arg(a: &mut Vec<String>, usage: &str) -> CliResult<String> {
    match a.first() {
        Some(t) if t == "-" || !t.starts_with("--") => Ok(a.remove(0)),
        _ => Err(CliError::usage(usage.to_string())),
    }
}

pub fn run(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut args = args.to_vec();
    let data_dir = take_opt(&mut args, "--data-dir")?.map(PathBuf::from);
    let strict = take_flag(&mut args, "--strict");
    if args.is_empty() || is_help(&args[0]) {
        println!("{HELP}");
        return Ok(());
    }
    if args[0] == "sync" {
        if data_dir.is_some() {
            return Err(CliError::usage(
                "todo sync syncs the data folder of the settings (GLASSLET_TODO_DIR or --config-dir), not --data-dir",
            ));
        }
        return crate::todo_sync::run(&args[1..], opts);
    }
    let roots = Roots::resolve_with(opts.config_dir.as_deref(), data_dir.as_deref())
        .ok_or_else(|| CliError::err("no home folder"))?;
    let lang = if std::env::var("LANG").unwrap_or_default().starts_with("ko") {
        "ko"
    } else {
        "en"
    };
    let mut store = Store::load(roots);
    store.default_name = if lang == "ko" { "할일" } else { "Tasks" }.into();
    let mut ctx = Ctx {
        opts,
        store,
        data_dir,
        strict,
        lang,
        now: glasslet_shell::time::now_ms(),
    };
    let rest = &args[1..];
    match args[0].as_str() {
        "add" => add(&mut ctx, rest),
        "ls" => ls(&mut ctx, rest),
        "show" => show(&mut ctx, rest),
        "open" => open(&mut ctx, rest),
        w @ ("fullscreen" | "maximize") => crate::day::fullscreen(ctx.opts, "todo", w, rest),
        "edit" => edit(&mut ctx, rest),
        "done" => done(&mut ctx, rest, true),
        "undone" => done(&mut ctx, rest, false),
        "skip" => skip(&mut ctx, rest),
        "mv" | "move" if rest.iter().any(|x| PLACE_FLAGS.contains(&x.as_str())) => {
            place(&mut ctx, rest)
        }
        "mv" | "move" => mv(&mut ctx, rest),
        "indent" => step(&mut ctx, rest, true),
        "outdent" => step(&mut ctx, rest, false),
        "star" => star(&mut ctx, rest, true),
        "unstar" => star(&mut ctx, rest, false),
        "order" => order(&mut ctx, rest),
        "rm" | "remove" | "delete" => rm(&mut ctx, rest),
        "restore" => restore(&mut ctx, rest),
        "trash" => trash(&mut ctx, rest),
        "list" | "lists" => list(&mut ctx, rest),
        "due" => due(&mut ctx, rest),
        "doctor" => {
            no_more(rest)?;
            doctor(&mut ctx);
            Ok(())
        }
        other => Err(CliError::usage(format!(
            "unknown todo command '{other}' (try `glasslet-cli todo --help`)"
        ))),
    }
}

// ---------------------------------------------------------------- dates

fn fmt_due(d: Due) -> String {
    match d.time {
        Some((h, m)) => format!("{} {h:02}:{m:02}", d.date),
        None => d.date.to_string(),
    }
}

/// A WHEN argument → a floating due.
fn when_arg(ctx: &Ctx, s: &str) -> CliResult<Due> {
    if let Some(d) = Due::parse(s) {
        return Ok(d);
    }
    let w = parse_when(s, ctx.civil())
        .ok_or_else(|| CliError::usage(format!("not a date or time: {s}")))?;
    let due = Due {
        date: w.date,
        time: w.time,
    };
    if w.ambiguous {
        let alts: Vec<String> = w
            .alts
            .iter()
            .map(|(d, t)| fmt_due(Due { date: *d, time: *t }))
            .collect();
        if ctx.strict {
            return Err(CliError {
                code: EXIT_USAGE,
                message: format!("\"{s}\" could be {} or {}", fmt_due(due), alts.join(", ")),
            });
        }
        eprintln!(
            "note: \"{s}\" read as {} (also possible: {}); use 24-hour time or --strict",
            fmt_due(due),
            alts.join(", ")
        );
    }
    Ok(due)
}

/// `--today|--week|--month|--from --to` → the days, both included.
fn period(ctx: &Ctx, a: &mut Vec<String>) -> CliResult<Option<(Date, Date)>> {
    let today = ctx.today();
    if take_flag(a, "--today") {
        return Ok(Some((today, today)));
    }
    if take_flag(a, "--week") {
        return Ok(Some((today, today.add_days(6))));
    }
    if take_flag(a, "--month") {
        return Ok(Some((today, today.add_months(1).add_days(-1))));
    }
    let from = take_opt(a, "--from")?
        .map(|s| when_arg(ctx, &s))
        .transpose()?;
    let to = take_opt(a, "--to")?
        .map(|s| when_arg(ctx, &s))
        .transpose()?;
    if from.is_none() && to.is_none() {
        return Ok(None);
    }
    let f = from.map_or(today, |d| d.date);
    let t = to.map_or(f.add_days(6), |d| d.date);
    if t < f {
        return Err(CliError::usage("--to is before --from"));
    }
    Ok(Some((f, t)))
}

/// "12/24(목) 14:00" / "Thu 12/24 14:00".
fn human_due(ctx: &Ctx, d: Due) -> String {
    let wd = d.date.weekday() as usize;
    let day = if ctx.ko() {
        format!(
            "{}/{}({})",
            d.date.m,
            d.date.d,
            ["월", "화", "수", "목", "금", "토", "일"][wd]
        )
    } else {
        format!(
            "{} {}/{}",
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][wd],
            d.date.m,
            d.date.d
        )
    };
    match d.time {
        Some((h, m)) => format!("{day} {h:02}:{m:02}"),
        None => day,
    }
}

/// "내일 14:00", "3일 지남".
fn rel_due(ctx: &Ctx, d: Due) -> String {
    let r = relative(d.date, ctx.today(), ctx.lang);
    match d.time {
        Some((h, m)) => format!("{r} {h:02}:{m:02}"),
        None => r,
    }
}

// ---------------------------------------------------------------- repeats

/// RULE → a rule; a weekly one without days takes the due's weekday.
fn repeat_rule(s: &str, due: Due) -> CliResult<Rule> {
    let t = s.trim();
    let bad = || CliError::usage(format!("--repeat: cannot read \"{s}\" (see todo --help)"));
    if t.to_uppercase().contains("FREQ=") {
        return Rule::parse(t.trim_start_matches("RRULE:"))
            .map_err(|e| CliError::usage(format!("--repeat: {e}")));
    }
    let l = t.to_lowercase();
    let simple = |r: &str| Rule::parse(r).map_err(|e| CliError::usage(format!("--repeat: {e}")));
    match l.as_str() {
        "monthly" | "매월" | "매달" => return simple("FREQ=MONTHLY"),
        "yearly" | "매년" => return simple("FREQ=YEARLY"),
        "weekly" | "매주" => return Ok(Rule::weekly(&[due.date.weekday()])),
        _ => {}
    }
    let every = l
        .strip_prefix("every ")
        .or_else(|| l.strip_prefix("매 "))
        .unwrap_or(&l);
    if let Some((weeks, n)) = parse::every(every) {
        let mut r = if weeks {
            Rule::weekly(&[due.date.weekday()])
        } else {
            Rule::daily()
        };
        r.interval = n;
        return Ok(r);
    }
    let days = l
        .strip_prefix("weekly ")
        .or_else(|| l.strip_prefix("매주 "))
        .unwrap_or(&l);
    let wd = parse::days(days).ok_or_else(bad)?;
    Ok(if wd.len() == 7 {
        Rule::daily()
    } else {
        Rule::weekly(&wd)
    })
}

fn repeat_from(s: &str) -> CliResult<RepeatFrom> {
    match s {
        "due" => Ok(RepeatFrom::Due),
        "done" => Ok(RepeatFrom::Done),
        _ => Err(CliError::usage("--repeat-from due|done")),
    }
}

// ---------------------------------------------------------------- output

fn short(id: &str) -> String {
    // 10 characters are the time alone: two tasks of one second would look the same.
    id.chars().take(14).collect()
}

fn list_name(ctx: &Ctx, li: usize) -> String {
    ctx.store
        .lists
        .get(li)
        .map(|e| e.list.name.clone())
        .unwrap_or_default()
}

fn task_line(ctx: &Ctx, li: usize, t: &Task) -> String {
    let mark = if t.done { "●" } else { "○" };
    let star = if t.star { " ★" } else { "" };
    let rep = if t.recurring() { " ↻" } else { "" };
    let due = t.due.map(|d| rel_due(ctx, d)).unwrap_or_default();
    let tags = t.tags.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, " #{x}");
        s
    });
    format!(
        "{mark} {}{star}{rep}  {due}  [{}]{tags}  {}",
        t.title,
        list_name(ctx, li),
        short(&t.id)
    )
}

fn history_json(ctx: &Ctx, li: usize, h: &History) -> Value {
    let l = &ctx.store.lists[li].list;
    let (id, occ) = h.split();
    json!({"id": id, "occurrence": h.id, "title": h.title, "done": true, "done_at": h.done_at,
           "due": occ.map(|d| d.json(&ctx.store.zone)), "tz": null, "list": {"id": l.id, "name": l.name}, "history": true})
}

fn history_line(ctx: &Ctx, li: usize, h: &History) -> String {
    let due = h.split().1.map(|d| rel_due(ctx, d)).unwrap_or_default();
    format!(
        "● {} ↻  {due}  [{}]  {}",
        h.title,
        list_name(ctx, li),
        short(&h.id)
    )
}

fn summary(ctx: &Ctx, tasks: &[&Task]) -> String {
    let n = tasks.len();
    let over = tasks
        .iter()
        .filter(|t| !t.done && t.due.is_some_and(|d| d.overdue(ctx.now, &ctx.store.zone)))
        .count();
    match (ctx.ko(), over) {
        (true, 0) => format!("{n}개"),
        (true, o) => format!("{n}개 · 지난 마감 {o}"),
        (false, 0) => format!("{n} task{}", if n == 1 { "" } else { "s" }),
        (false, o) => format!("{n} task{} · {o} overdue", if n == 1 { "" } else { "s" }),
    }
}

/// The task (after a change) as `--json` shows it.
fn item(ctx: &Ctx, id: &str) -> CliResult<Value> {
    Ok(tjson(ctx, ctx.task(id)?))
}

/// A task as `--json` shows it, with `parent` (an id, or null) too.
fn tjson(ctx: &Ctx, t: &Task) -> Value {
    let mut v = task_json(&ctx.store, t);
    v["parent"] = json!(ctx.store.parent_of(&t.id));
    v
}

// ---------------------------------------------------------------- add / edit

/// The options add and edit share.
#[derive(Default)]
struct Fields {
    title: Option<String>,
    note: Option<String>,
    due: Option<Due>,
    remind: Option<Remind>,
    repeat: Option<String>,
    repeat_from: Option<RepeatFrom>,
    star: bool,
    tags: Vec<String>,
    links: Vec<Link>,
    list: Option<String>,
}

fn fields(ctx: &Ctx, a: &mut Vec<String>, stdin_taken: bool) -> CliResult<Fields> {
    let mut f = Fields {
        title: take_opt(a, "--title")?,
        ..Fields::default()
    };
    if let Some(n) = take_opt(a, "--note")? {
        f.note = Some(if n == "-" {
            if stdin_taken {
                return Err(CliError::usage(
                    "standard input holds the titles; --note - cannot read it too",
                ));
            }
            read_stdin_all()?.trim_end().to_string()
        } else {
            n
        });
    }
    f.due = take_opt(a, "--due")?
        .map(|s| when_arg(ctx, &s))
        .transpose()?;
    f.remind = take_opt(a, "--remind")?
        .map(|s| {
            Remind::parse(&s)
                .ok_or_else(|| CliError::usage(format!("--remind -10m|0m|-1h|-1d@09:00, not {s}")))
        })
        .transpose()?;
    f.repeat = take_opt(a, "--repeat")?;
    f.repeat_from = take_opt(a, "--repeat-from")?
        .map(|s| repeat_from(&s))
        .transpose()?;
    f.star = take_flag(a, "--star");
    f.tags = take_all(a, "--tag")?
        .into_iter()
        .map(|t| t.trim_start_matches('#').to_string())
        .filter(|t| !t.is_empty())
        .collect();
    f.links = take_all(a, "--link")?
        .iter()
        .map(|l| {
            Link::from_uri(l)
                .ok_or_else(|| CliError::usage(format!("--link glasslet:<app>/<id>, not {l}")))
        })
        .collect::<CliResult<_>>()?;
    f.list = take_opt(a, "--list")?;
    Ok(f)
}

/// Where a new task goes.
#[derive(Clone)]
enum Target {
    Default,
    Existing(String),
    /// A list made first (an `@name` no list has).
    New(String),
}

struct Plan {
    target: Target,
    new: NewTask,
}

fn plan(
    ctx: &Ctx,
    line: &str,
    f: &Fields,
    parse_marks: bool,
    list: Option<&String>,
) -> CliResult<Plan> {
    let mut new = NewTask {
        title: line.trim().to_string(),
        note: f.note.clone().unwrap_or_default(),
        ..NewTask::default()
    };
    let mut pick = None;
    if parse_marks {
        let lists: Vec<(String, String)> = ctx
            .store
            .lists
            .iter()
            .map(|e| (e.list.id.clone(), e.list.name.clone()))
            .collect();
        let q = quick::parse(line, ctx.civil(), &lists, None, &[]);
        if q.ambiguous {
            let alts: Vec<String> = q.alts.iter().map(|d| fmt_due(*d)).collect();
            let read = q.due.map(fmt_due).unwrap_or_default();
            if ctx.strict {
                return Err(CliError::usage(format!(
                    "\"{line}\": the time could be {read} or {}",
                    alts.join(", ")
                )));
            }
            eprintln!(
                "note: \"{line}\": read as {read} (also possible: {}); use 24-hour time or --strict",
                alts.join(", ")
            );
        }
        new.title = q.title;
        new.due = q.due;
        new.tags = q.tags;
        new.star = q.star;
        pick = q.list;
    }
    if new.title.is_empty() {
        return Err(CliError::usage(format!("\"{line}\": a task needs a title")));
    }
    if f.due.is_some() {
        new.due = f.due;
    }
    for t in &f.tags {
        if !new.tags.contains(t) {
            new.tags.push(t.clone());
        }
    }
    new.star |= f.star;
    new.remind.clone_from(&f.remind);
    new.links.clone_from(&f.links);
    if let Some(r) = &f.repeat {
        let d = new
            .due
            .ok_or_else(|| CliError::usage("--repeat needs a due (--due WHEN)"))?;
        new.repeat = Some(Repeat::new(
            &repeat_rule(r, d)?,
            f.repeat_from.unwrap_or(RepeatFrom::Due),
            None,
        ));
    } else if f.repeat_from.is_some() {
        return Err(CliError::usage("--repeat-from goes with --repeat"));
    }
    if new.remind.is_some() && new.due.is_none() {
        return Err(CliError::usage("--remind needs a due (--due WHEN)"));
    }
    let target = match (list, pick) {
        (Some(id), _) => Target::Existing(id.clone()),
        (None, Some(ListPick::Existing(id))) => Target::Existing(id),
        (None, Some(ListPick::New(name))) => Target::New(name),
        (None, None) => Target::Default,
    };
    Ok(Plan { target, new })
}

/// What a planned task would look like (`--dry-run`).
fn dry_json(ctx: &Ctx, p: &Plan) -> Value {
    let mut repeat = p.new.repeat.clone();
    if let (Some(r), Some(d)) = (repeat.as_mut(), p.new.due) {
        r.start = r.start.or(Some(d.date));
    }
    let t = Task {
        title: p.new.title.clone(),
        note: p.new.note.clone(),
        due: p.new.due,
        remind: p.new.remind.clone(),
        repeat,
        star: p.new.star,
        tags: p.new.tags.clone(),
        links: p.new.links.clone(),
        parent: p.new.parent.clone(),
        ..Task::default()
    };
    let mut v = task_json(&ctx.store, &t);
    v["id"] = Value::Null;
    v["uri"] = Value::Null;
    v["list"] = match &p.target {
        Target::Existing(id) => ctx.store.list(id).map_or(Value::Null, |l| json!({"id": l.id, "name": l.name})),
        Target::New(name) => json!({"id": null, "name": name, "new": true}),
        Target::Default => ctx.store.list(glasslet_todo_core::store::DEFAULT_LIST).map_or_else(|| json!({"id": glasslet_todo_core::store::DEFAULT_LIST, "name": ctx.store.default_name}), |l| json!({"id": l.id, "name": l.name})),
    };
    v
}

/// "추가: 주간 보고 · 12/24(목) 14:00 · @업무".
fn added_line(ctx: &Ctx, title: &str, due: Option<Due>, list: &str, dry: bool) -> String {
    let mut s = match (ctx.ko(), dry) {
        (true, false) => format!("추가: {title}"),
        (true, true) => format!("추가 예정: {title}"),
        (false, false) => format!("added: {title}"),
        (false, true) => format!("would add: {title}"),
    };
    if let Some(d) = due {
        let _ = write!(s, " · {}", human_due(ctx, d));
    }
    let _ = write!(s, " · @{list}");
    s
}

/// The name of the list a planned task goes to.
fn target_name(ctx: &Ctx, p: &Plan) -> String {
    match &p.target {
        Target::Existing(id) => ctx
            .store
            .list(id)
            .map(|l| l.name.clone())
            .unwrap_or_default(),
        Target::New(n) => n.clone(),
        Target::Default => ctx
            .store
            .list(glasslet_todo_core::store::DEFAULT_LIST)
            .map_or_else(|| ctx.store.default_name.clone(), |l| l.name.clone()),
    }
}

/// Makes the planned tasks; an `@name` no list has is made once.
fn create_all(ctx: &mut Ctx, plans: Vec<Plan>) -> CliResult<Vec<String>> {
    let mut made: BTreeMap<String, String> = BTreeMap::new();
    let mut ids = Vec::new();
    for p in plans {
        let lid = match &p.target {
            Target::Default => None,
            Target::Existing(id) => Some(id.clone()),
            Target::New(name) => Some(if let Some(id) = made.get(name) {
                id.clone()
            } else {
                let id = ctx.store.list_add(name, None, ctx.now).map_err(werr)?;
                made.insert(name.clone(), id.clone());
                id
            }),
        };
        ids.push(
            ctx.store
                .create(lid.as_deref(), p.new, ctx.now)
                .map_err(werr)?,
        );
    }
    Ok(ids)
}

fn add(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let dry = take_flag(&mut a, "--dry-run");
    let parse_marks = take_flag(&mut a, "--parse");
    let parent = take_opt(&mut a, "--parent")?;
    let title = first_arg(&mut a, "todo add TITLE|- [options]")?;
    let from_stdin = title == "-";
    let f = fields(ctx, &mut a, from_stdin)?;
    no_more(&a)?;
    if f.title.is_some() {
        return Err(CliError::usage(
            "todo add takes the title as its first argument, not --title",
        ));
    }
    let lines: Vec<String> = if from_stdin {
        read_stdin_all()?
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        vec![title]
    };
    if lines.is_empty() {
        return Err(CliError::usage("no titles on standard input"));
    }
    let list = f.list.as_deref().map(|q| ctx.list_id(q)).transpose()?;
    // Every line is read before anything is written (--strict stops them all).
    let mut plans: Vec<Plan> = lines
        .iter()
        .map(|l| plan(ctx, l, &f, parse_marks, list.as_ref()))
        .collect::<CliResult<_>>()?;
    if let Some(q) = &parent {
        // A subtask goes in its parent's list, at the end of its subtasks.
        let pid = ctx.store.resolve_loading(q).map_err(werr)?;
        for p in &mut plans {
            if matches!(p.target, Target::New(_)) {
                return Err(CliError::usage(
                    "a subtask goes in its parent's list: no @newlist with --parent",
                ));
            }
            p.new.parent = Some(pid.clone());
        }
    }
    if dry {
        let items: Vec<Value> = plans.iter().map(|p| dry_json(ctx, p)).collect();
        let plain = plans
            .iter()
            .map(|p| added_line(ctx, &p.new.title, p.new.due, &target_name(ctx, p), true))
            .collect::<Vec<_>>()
            .join("\n");
        let v = if from_stdin {
            json!({"v": 1, "dry_run": true, "items": items})
        } else {
            json!({"v": 1, "dry_run": true, "item": items[0]})
        };
        print_out(ctx.opts, &v, &plain);
        return Ok(());
    }
    let ids = create_all(ctx, plans)?;
    let items: Vec<Value> = ids
        .iter()
        .map(|id| item(ctx, id))
        .collect::<CliResult<_>>()?;
    let plain = ids
        .iter()
        .filter_map(|id| {
            let (li, at) = ctx.store.find(id)?;
            let t = ctx.store.task(li, at)?;
            Some(added_line(ctx, &t.title, t.due, &list_name(ctx, li), false))
        })
        .collect::<Vec<_>>()
        .join("\n");
    let v = if from_stdin {
        json!({"v": 1, "items": items})
    } else {
        json!({"v": 1, "item": items[0]})
    };
    print_out(ctx.opts, &v, &plain);
    Ok(())
}

/// The change that `todo edit`'s options make to `t`; what `ch` already
/// takes away (`--no-due` …) stays.
fn change_fields(ch: &mut Change, t: &Task, f: &Fields, untag: &[String]) -> CliResult<()> {
    ch.title.clone_from(&f.title);
    ch.note.clone_from(&f.note);
    if ch.due.is_none()
        && let Some(d) = f.due
    {
        ch.due = Some(Some(d));
    }
    if ch.remind.is_none()
        && let Some(r) = &f.remind
    {
        ch.remind = Some(Some(r.clone()));
    }
    if ch.repeat.is_none() {
        if let Some(rule) = &f.repeat {
            let due = ch
                .due
                .unwrap_or(t.due)
                .ok_or_else(|| CliError::usage("--repeat needs a due (--due WHEN)"))?;
            ch.repeat = Some(Some(Repeat::new(
                &repeat_rule(rule, due)?,
                f.repeat_from.unwrap_or(RepeatFrom::Due),
                None,
            )));
        } else if let Some(from) = f.repeat_from {
            let mut repeat = t
                .repeat
                .clone()
                .ok_or_else(|| CliError::usage("--repeat-from: the task does not repeat"))?;
            repeat.from = from;
            ch.repeat = Some(Some(repeat));
        }
    }
    if f.star {
        ch.star = Some(true);
    }
    if !f.tags.is_empty() || !untag.is_empty() {
        let mut tags: Vec<String> = t
            .tags
            .iter()
            .filter(|x| {
                !untag
                    .iter()
                    .any(|u| u.trim_start_matches('#') == x.as_str())
            })
            .cloned()
            .collect();
        tags.extend(f.tags.iter().filter(|x| !t.tags.contains(x)).cloned());
        ch.tags = Some(tags);
    }
    if !f.links.is_empty() {
        let mut links = t.links.clone();
        links.extend(f.links.iter().filter(|l| !t.links.contains(l)).cloned());
        ch.links = Some(links);
    }
    Ok(())
}

/// The task as it would be (`--dry-run`), refused as the real edit does.
fn dry_edit(ctx: &Ctx, t: &Task, ch: &Change, to_list: Option<&str>) -> CliResult<Value> {
    let mut n = t.clone();
    if let Some(x) = &ch.title {
        n.title.clone_from(x);
    }
    if let Some(x) = &ch.note {
        n.note.clone_from(x);
    }
    // The same rules as the real edit (ops::edit): no due, no reminder
    // or repeat; an empty title or a reminder without a due is refused.
    if ch.title.as_deref().is_some_and(|x| x.trim().is_empty()) {
        return Err(CliError::usage("a task needs a title"));
    }
    if let Some(x) = ch.due {
        n.due = x;
        if x.is_none() {
            n.remind = None;
            n.repeat = None;
        }
    }
    if let Some(x) = &ch.remind {
        n.remind.clone_from(x);
    }
    if let Some(x) = &ch.repeat {
        n.repeat.clone_from(x);
    }
    if n.due.is_none() && (n.remind.is_some() || n.repeat.is_some()) {
        return Err(CliError::usage("a reminder or a repeat needs a due"));
    }
    if let Some(x) = ch.star {
        n.star = x;
    }
    if let Some(x) = &ch.tags {
        n.tags.clone_from(x);
    }
    if let Some(x) = &ch.links {
        n.links.clone_from(x);
    }
    let mut v = task_json(&ctx.store, &n);
    if let Some(l) = to_list.and_then(|l| ctx.store.list(l)) {
        v["list"] = json!({"id": l.id, "name": l.name});
    }
    Ok(v)
}

fn edit(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let dry = take_flag(&mut a, "--dry-run");
    let mut ch = Change::default();
    if take_flag(&mut a, "--no-due") {
        ch.due = Some(None);
    }
    if take_flag(&mut a, "--no-remind") {
        ch.remind = Some(None);
    }
    if take_flag(&mut a, "--no-repeat") {
        ch.repeat = Some(None);
    }
    if take_flag(&mut a, "--unstar") {
        ch.star = Some(false);
    }
    let untag = take_all(&mut a, "--untag")?;
    let q = first_arg(&mut a, "todo edit ID [options]")?;
    let f = fields(ctx, &mut a, false)?;
    no_more(&a)?;
    let id = ctx.store.resolve_loading(&q).map_err(werr)?;
    let task = ctx.task(&id)?.clone();
    change_fields(&mut ch, &task, &f, &untag)?;
    let to_list = f.list.as_deref().map(|q| ctx.list_id(q)).transpose()?;
    if dry {
        let v = dry_edit(ctx, &task, &ch, to_list.as_deref())?;
        print_out(
            ctx.opts,
            &json!({"v": 1, "dry_run": true, "item": v}),
            &format!("would change {id}"),
        );
        return Ok(());
    }
    ctx.store.edit(&id, &ch, ctx.now).map_err(werr)?;
    if let Some(l) = &to_list {
        ctx.store.move_to(&id, l, ctx.now).map_err(werr)?;
    }
    let msg = if ctx.ko() {
        format!("바꿈: {}", ctx.task(&id)?.title)
    } else {
        format!("changed: {}", ctx.task(&id)?.title)
    };
    print_out(ctx.opts, &json!({"v": 1, "item": item(ctx, &id)?}), &msg);
    Ok(())
}

// ---------------------------------------------------------------- reading

/// What `todo ls` narrows its rows to.
struct Wanted {
    list: Option<String>,
    star: bool,
    /// Lower case, without `#`.
    tags: Vec<String>,
    period: Option<(Date, Date)>,
}

/// The finished occurrence a row stands for.
fn history_of<'a>(ctx: &'a Ctx, r: &Row) -> Option<&'a History> {
    match r.at {
        At::History(i) => ctx.store.lists[r.list]
            .done
            .as_ref()
            .and_then(|d| d.data.history.get(i)),
        _ => None,
    }
}

fn matching(ctx: &Ctx, rows: Vec<Row>, want: &Wanted) -> Vec<Row> {
    let in_period = |due: Option<Due>| {
        want.period
            .is_none_or(|(from, to)| due.is_some_and(|d| d.date >= from && d.date <= to))
    };
    let mut kept: Vec<Row> = Vec::new();
    for r in rows {
        if want
            .list
            .as_ref()
            .is_some_and(|l| ctx.store.lists[r.list].list.id != *l)
            || kept.contains(&r)
        {
            continue;
        }
        let ok = match (ctx.store.task_of(r), history_of(ctx, &r)) {
            (Some(t), _) => {
                (!want.star || t.star)
                    && want
                        .tags
                        .iter()
                        .all(|q| t.tags.iter().any(|x| x.to_lowercase() == *q))
                    && in_period(t.due)
            }
            (None, Some(h)) => !want.star && want.tags.is_empty() && in_period(h.split().1),
            _ => false,
        };
        if ok {
            kept.push(r);
        }
    }
    kept
}

fn ls(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let list = take_opt(&mut a, "--list")?;
    let view = take_opt(&mut a, "--view")?
        .map(|v| {
            View::parse(&v)
                .ok_or_else(|| CliError::usage("--view today|upcoming|overdue|done|starred|all"))
        })
        .transpose()?;
    let search = take_opt(&mut a, "--search")?;
    let tags = take_all(&mut a, "--tag")?;
    let star = take_flag(&mut a, "--star");
    let sort = take_opt(&mut a, "--sort")?
        .map(|v| Sort::parse(&v).ok_or_else(|| CliError::usage("--sort mine|date|starred|recent")))
        .transpose()?;
    let limit = take_opt(&mut a, "--limit")?
        .map(|n| n.parse::<usize>().map_err(|_| CliError::usage("--limit N")))
        .transpose()?;
    let per = period(ctx, &mut a)?;
    no_more(&a)?;
    let lid = list.as_deref().map(|q| ctx.list_id(q)).transpose()?;
    if search.is_some() || view == Some(View::Done) {
        ctx.store.load_done();
    }
    let now = ctx.now;
    let in_view: Vec<Row> = ctx
        .store
        .view(view.unwrap_or(View::All), now, 0)
        .into_iter()
        .flat_map(|g| g.rows)
        .collect();
    let rows: Vec<Row> = match &search {
        // The search's own order; a view given narrows it.
        Some(q) => ctx
            .store
            .search(q, now)
            .into_iter()
            .map(|h| h.row)
            .filter(|r| view.is_none() || in_view.contains(r))
            .collect(),
        None => in_view,
    };
    let mut kept = matching(
        ctx,
        rows,
        &Wanted {
            list: lid,
            star,
            tags: tags
                .iter()
                .map(|t| t.trim_start_matches('#').to_lowercase())
                .collect(),
            period: per,
        },
    );
    // Subtasks sit under their parent (a list or the all view; --sort picks the order).
    let mut subs = vec![false; kept.len()];
    let as_tree = sort.is_some() || (search.is_none() && matches!(view, None | Some(View::All)));
    if as_tree && kept.iter().all(|r| ctx.store.task_of(*r).is_some()) {
        let tr = ctx.store.tree(&kept, sort.unwrap_or_default());
        kept = tr.iter().map(|t| t.row).collect();
        subs = tr.iter().map(|t| t.sub).collect();
    }
    if let Some(n) = limit {
        kept.truncate(n);
    }
    let mut js = Vec::new();
    let mut lines = Vec::new();
    let mut tasks: Vec<&Task> = Vec::new();
    for (i, r) in kept.iter().enumerate() {
        if let Some(t) = ctx.store.task_of(*r) {
            js.push(tjson(ctx, t));
            let line = task_line(ctx, r.list, t);
            lines.push(if subs[i] { format!("    {line}") } else { line });
            tasks.push(t);
        } else if let Some(h) = history_of(ctx, r) {
            js.push(history_json(ctx, r.list, h));
            lines.push(history_line(ctx, r.list, h));
        }
    }
    let mut sum = summary(ctx, &tasks);
    if kept.len() > tasks.len() {
        sum = if ctx.ko() {
            format!("{sum} · 끝낸 회차 {}", kept.len() - tasks.len())
        } else {
            format!("{sum} · {} finished occurrences", kept.len() - tasks.len())
        };
    }
    if lines.is_empty() {
        lines.push(if ctx.ko() {
            "할 일 없음".into()
        } else {
            "no tasks".into()
        });
    } else {
        lines.push(sum);
    }
    print_out(ctx.opts, &json!({"v": 1, "items": js}), &lines.join("\n"));
    Ok(())
}

fn show(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let q = args
        .first()
        .ok_or_else(|| CliError::usage("todo show ID"))?;
    no_more(&args[1..])?;
    let id = ctx.store.resolve_loading(q).map_err(werr)?;
    ctx.store.load_done();
    let (li, at) = ctx
        .store
        .find(&id)
        .ok_or_else(|| CliError::err(format!("no task {id}")))?;
    let t = ctx
        .store
        .task(li, at)
        .ok_or_else(|| CliError::err(format!("no task {id}")))?;
    let mut v = task_json(&ctx.store, t);
    // Incoming: other tasks, and Day events (a "시간 잡기" link lives only
    // on the event, CONTRACT §2), when Day has data here.
    let mut from: Vec<String> = ctx
        .store
        .links_to("todo", &id)
        .iter()
        .map(|x| Link::new("todo", x).uri())
        .collect();
    if let Some(dr) = glasslet_day_core::store::Roots::resolve_with(
        ctx.opts.config_dir.as_deref(),
        ctx.data_dir.as_deref(),
    )
    .filter(|r| r.day.is_dir())
    {
        from.extend(
            glasslet_day_core::store::Store::load(dr)
                .links_to("todo", &id)
                .iter()
                .map(|u| Link::new("day", u).uri()),
        );
    }
    v["linked_from"] = json!(from);
    let mut lines = vec![format!(
        "{} {}  ({})",
        if t.done { "●" } else { "○" },
        t.title,
        t.id
    )];
    lines.push(format!("list: {}", list_name(ctx, li)));
    if let Some(d) = t.due {
        lines.push(format!("due: {} ({})", human_due(ctx, d), rel_due(ctx, d)));
    }
    if let Some(r) = &t.remind {
        lines.push(format!(
            "remind: {}{}",
            r.text(),
            v["remind_at"]
                .as_str()
                .map(|s| format!(" → {s}"))
                .unwrap_or_default()
        ));
    }
    if let Some(r) = &t.repeat {
        let what = r.rule().map_or(r.rrule.clone(), |x| x.describe(ctx.lang));
        lines.push(format!(
            "repeat: {what} (from {})",
            if r.from == RepeatFrom::Done {
                "done"
            } else {
                "due"
            }
        ));
    }
    if t.star {
        lines.push("★".into());
    }
    if !t.tags.is_empty() {
        lines.push(format!(
            "tags: {}",
            t.tags
                .iter()
                .map(|x| format!("#{x}"))
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    for l in &t.links {
        lines.push(format!("link: {}", l.uri()));
    }
    for x in &from {
        lines.push(format!("linked from: {x}"));
    }
    if !t.note.is_empty() {
        lines.push(t.note.clone());
    }
    print_out(ctx.opts, &json!({"v": 1, "item": v}), &lines.join("\n"));
    Ok(())
}

fn open(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let q = args
        .first()
        .ok_or_else(|| CliError::usage("todo open ID"))?;
    no_more(&args[1..])?;
    let id = ctx.store.resolve_loading(q).map_err(werr)?;
    let full = ctx.task(&id)?.occ_id();
    let o = glasslet_shell::reminders::Open {
        app: "todo".into(),
        id: full.clone(),
    };
    if !glasslet_shell::reminders::open(&o) {
        return Err(CliError::err("could not start glasslet-todo"));
    }
    print_out(ctx.opts, &json!({"v": 1, "opened": full}), "");
    Ok(())
}

fn due(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let per = period(ctx, &mut a)?;
    no_more(&a)?;
    let today = ctx.today();
    let (from, to) = per.unwrap_or((today, today.add_days(6)));
    ctx.store.load_done();
    let z = &ctx.store.zone;
    let items = ctx.store.due_between(from, to);
    let js: Vec<Value> = items
        .iter()
        .map(|t| {
            let due = Due { date: t.due, time: t.time };
            json!({"id": t.id, "title": t.title, "due": due.json(z), "tz": null, "done": t.done, "list": {"id": t.list.0, "name": t.list.1}, "tint": t.tint, "star": t.star, "recurring": t.recurring})
        })
        .collect();
    let plain = if items.is_empty() {
        if ctx.ko() {
            "이 기간에 마감 없음".into()
        } else {
            "nothing due in this period".to_string()
        }
    } else {
        items
            .iter()
            .map(|t| {
                format!(
                    "{}  {} {}{}  [{}]  {}",
                    fmt_due(Due {
                        date: t.due,
                        time: t.time
                    }),
                    if t.done { "●" } else { "○" },
                    t.title,
                    if t.star { " ★" } else { "" },
                    t.list.1,
                    short(&t.id)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    print_out(
        ctx.opts,
        &json!({"v": 1, "from": from.to_string(), "to": to.to_string(), "items": js}),
        &plain,
    );
    Ok(())
}

// ---------------------------------------------------------------- changes

fn ids_of(a: &[String], usage: &str) -> CliResult<Vec<String>> {
    if a.is_empty() {
        return Err(CliError::usage(usage.to_string()));
    }
    if let Some(x) = a.iter().find(|x| x.starts_with("--")) {
        return Err(CliError::usage(format!("unexpected '{x}'")));
    }
    Ok(a.to_vec())
}

fn done(ctx: &mut Ctx, args: &[String], finish: bool) -> CliResult<()> {
    let mut a = args.to_vec();
    let expect = match take_opt(&mut a, "--expect-due")? {
        Some(s) => Expect::Due(Some(when_arg(ctx, &s)?)),
        None => Expect::Any,
    };
    let ids = ids_of(
        &a,
        if finish {
            "todo done ID... [--expect-due WHEN]"
        } else {
            "todo undone ID... [--expect-due WHEN]"
        },
    )?;
    // Every id is resolved before anything is written.
    let full: Vec<String> = ids
        .iter()
        .map(|q| ctx.store.resolve_loading(q).map_err(werr))
        .collect::<CliResult<_>>()?;
    let mut items = Vec::new();
    let mut unchanged = Vec::new();
    let mut lines = Vec::new();
    for id in &full {
        let changed = if finish {
            ctx.store.done(id, expect, ctx.now)
        } else {
            ctx.store.undone(id, expect, ctx.now)
        }
        .map_err(werr)?;
        let t = ctx.task(id)?;
        if changed {
            lines.push(match (ctx.ko(), finish) {
                (true, true) => format!("완료: {}", t.title),
                (true, false) => format!("되살림: {}", t.title),
                (false, true) => format!("done: {}", t.title),
                (false, false) => format!("open again: {}", t.title),
            });
        } else {
            unchanged.push(id.clone());
            let why = if finish {
                "already finished, or not the expected occurrence"
            } else {
                "not finished, or not the expected occurrence"
            };
            eprintln!("note: {id}: nothing changed ({why})");
        }
        items.push(task_json(&ctx.store, t));
    }
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": items, "unchanged": unchanged}),
        &lines.join("\n"),
    );
    Ok(())
}

fn skip(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let q = args
        .first()
        .ok_or_else(|| CliError::usage("todo skip ID"))?;
    no_more(&args[1..])?;
    let id = ctx.store.resolve_loading(q).map_err(werr)?;
    if !ctx.task(&id)?.recurring() {
        return Err(CliError::usage(format!("{id} does not repeat")));
    }
    let changed = ctx.store.skip(&id, ctx.now).map_err(werr)?;
    if !changed {
        return Err(CliError::err(format!(
            "{id}: no next occurrence to move to"
        )));
    }
    let t = ctx.task(&id)?;
    let next = t.due.map(|d| human_due(ctx, d)).unwrap_or_default();
    let msg = if ctx.ko() {
        format!("건너뜀: {} → {next}", t.title)
    } else {
        format!("skipped: {} → {next}", t.title)
    };
    print_out(ctx.opts, &json!({"v": 1, "item": item(ctx, &id)?}), &msg);
    Ok(())
}

fn mv(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let list = take_opt(&mut a, "--list")?;
    let at = take_opt(&mut a, "--at")?
        .map(|s| when_arg(ctx, &s))
        .transpose()?;
    let ids = ids_of(&a, "todo mv ID... [--list L] [--at WHEN]")?;
    if list.is_none() && at.is_none() {
        return Err(CliError::usage("todo mv needs --list L or --at WHEN"));
    }
    let lid = list.as_deref().map(|q| ctx.list_id(q)).transpose()?;
    let full: Vec<String> = ids
        .iter()
        .map(|q| ctx.store.resolve_loading(q).map_err(werr))
        .collect::<CliResult<_>>()?;
    let mut items = Vec::new();
    for id in &full {
        if let Some(d) = at {
            // A date alone keeps the task's time.
            let old = ctx.task(id)?.due;
            let due = match (d.time, old.and_then(|o| o.time)) {
                (None, Some((h, m))) => Due::at(d.date, h, m),
                _ => d,
            };
            ctx.store
                .edit(
                    id,
                    &Change {
                        due: Some(Some(due)),
                        ..Change::default()
                    },
                    ctx.now,
                )
                .map_err(werr)?;
        }
        if let Some(l) = &lid {
            ctx.store.move_to(id, l, ctx.now).map_err(werr)?;
        }
        items.push(item(ctx, id)?);
    }
    let word = if ctx.ko() { "옮김" } else { "moved" };
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": items}),
        &format!(
            "{word}: {}",
            full.iter().map(|x| short(x)).collect::<Vec<_>>().join(", ")
        ),
    );
    Ok(())
}

/// The options of `todo move` that place a task (the rest of `mv` changes its list or due).
const PLACE_FLAGS: [&str; 8] = [
    "--up",
    "--down",
    "--top",
    "--bottom",
    "--before",
    "--after",
    "--parent",
    "--no-parent",
];

const MOVE_USAGE: &str =
    "todo move ID (--up|--down|--top|--bottom|--before ID|--after ID) [--parent ID|--no-parent]";

/// `todo move ID --up|--down|--top|--bottom|--before ID|--after ID|--parent ID|--no-parent`:
/// one place among the siblings, or under another parent (a subtask of it, or the top level).
fn place(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let (up, down, top, bottom) = (
        take_flag(&mut a, "--up"),
        take_flag(&mut a, "--down"),
        take_flag(&mut a, "--top"),
        take_flag(&mut a, "--bottom"),
    );
    let (before, after) = (take_opt(&mut a, "--before")?, take_opt(&mut a, "--after")?);
    let parent = take_opt(&mut a, "--parent")?;
    let no_parent = take_flag(&mut a, "--no-parent");
    let q = first_arg(&mut a, MOVE_USAGE)?;
    no_more(&a)?;
    if parent.is_some() && no_parent {
        return Err(CliError::usage(
            "--parent ID and --no-parent exclude each other",
        ));
    }
    if [up, down, top, bottom, before.is_some(), after.is_some()]
        .iter()
        .filter(|x| **x)
        .count()
        > 1
    {
        return Err(CliError::usage(
            "one of --up, --down, --top, --bottom, --before ID, --after ID",
        ));
    }
    let id = ctx.store.resolve_loading(&q).map_err(werr)?;
    let place = if top {
        Some(Place::Top)
    } else if bottom {
        Some(Place::Bottom)
    } else if let Some(b) = &before {
        Some(Place::Before(ctx.store.resolve_loading(b).map_err(werr)?))
    } else if let Some(b) = &after {
        Some(Place::After(ctx.store.resolve_loading(b).map_err(werr)?))
    } else {
        None
    };
    let changed = if parent.is_some() || no_parent {
        if up || down {
            return Err(CliError::usage(
                "--up and --down move among the siblings; give --parent/--no-parent with --top, --bottom, --before or --after",
            ));
        }
        let old = ctx.store.parent_of(&id);
        let new = match &parent {
            Some(p) => Some(ctx.store.resolve_loading(p).map_err(werr)?),
            None => None,
        };
        let placed = place.is_some();
        match (place, &new) {
            (None, Some(_)) => ctx
                .store
                .set_parent(&id, new.as_deref(), &Place::Bottom, ctx.now)
                .map_err(werr)?,
            // Back to the top level takes the place right after its old parent.
            (None, None) => {
                if let Some(o) = old.clone() {
                    ctx.store
                        .set_parent(&id, None, &Place::After(o), ctx.now)
                        .map_err(werr)?;
                }
            }
            (Some(pl), _) => ctx
                .store
                .set_parent(&id, new.as_deref(), &pl, ctx.now)
                .map_err(werr)?,
        }
        // A place given moves it among its siblings even under the same parent (agy review #19).
        old != new || placed
    } else if up || down {
        ctx.store.move_step(&id, up, ctx.now).map_err(werr)?
    } else if let Some(pl) = place {
        ctx.store.reorder(&id, &pl, ctx.now).map_err(werr)?;
        true
    } else {
        return Err(CliError::usage(MOVE_USAGE));
    };
    let text = match (ctx.ko(), changed) {
        (true, true) => "옮김",
        (true, false) => "그대로 (더 못 감)",
        (false, true) => "moved",
        (false, false) => "unchanged (nowhere to go)",
    };
    print_out(
        ctx.opts,
        &json!({"v": 1, "changed": changed, "item": item(ctx, &id)?}),
        text,
    );
    Ok(())
}

/// `todo indent|outdent ID`: under the open task above it (at the end of its subtasks), or back to the top level after its parent.
fn step(ctx: &mut Ctx, args: &[String], indent: bool) -> CliResult<()> {
    let mut a = args.to_vec();
    let q = first_arg(
        &mut a,
        if indent {
            "todo indent ID"
        } else {
            "todo outdent ID"
        },
    )?;
    no_more(&a)?;
    let id = ctx.store.resolve_loading(&q).map_err(werr)?;
    let changed = if indent {
        ctx.store.indent(&id, ctx.now)
    } else {
        ctx.store.outdent(&id, ctx.now)
    }
    .map_err(werr)?;
    let text = match (ctx.ko(), indent, changed) {
        (true, true, true) => "들여씀",
        (true, false, true) => "내어씀",
        (true, true, false) => "그대로 (이미 하위 할 일이거나 위에 할 일이 없음)",
        (true, false, false) => "그대로 (하위 할 일이 아님)",
        (false, true, true) => "indented",
        (false, false, true) => "outdented",
        (false, true, false) => "unchanged (already a subtask, or no task above)",
        (false, false, false) => "unchanged (not a subtask)",
    };
    print_out(
        ctx.opts,
        &json!({"v": 1, "changed": changed, "item": item(ctx, &id)?}),
        text,
    );
    Ok(())
}

/// `todo star|unstar ID...`.
fn star(ctx: &mut Ctx, args: &[String], on: bool) -> CliResult<()> {
    let ids = ids_of(
        args,
        if on {
            "todo star ID..."
        } else {
            "todo unstar ID..."
        },
    )?;
    let full: Vec<String> = ids
        .iter()
        .map(|q| ctx.store.resolve_loading(q).map_err(werr))
        .collect::<CliResult<_>>()?;
    let mut items = Vec::new();
    for id in &full {
        ctx.store.set_star(id, on, ctx.now).map_err(werr)?;
        items.push(item(ctx, id)?);
    }
    let word = match (ctx.ko(), on) {
        (true, true) => "별표",
        (true, false) => "별표 뺌",
        (false, true) => "starred",
        (false, false) => "unstarred",
    };
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": items}),
        &format!(
            "{word}: {}",
            full.iter().map(|x| short(x)).collect::<Vec<_>>().join(", ")
        ),
    );
    Ok(())
}

fn order(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let before = take_opt(&mut a, "--before")?;
    let after = take_opt(&mut a, "--after")?;
    let (top, bottom) = (take_flag(&mut a, "--top"), take_flag(&mut a, "--bottom"));
    let q = first_arg(
        &mut a,
        "todo order ID (--before ID|--after ID|--top|--bottom)",
    )?;
    no_more(&a)?;
    if [before.is_some(), after.is_some(), top, bottom]
        .iter()
        .filter(|x| **x)
        .count()
        != 1
    {
        return Err(CliError::usage(
            "todo order ID needs one of --before ID, --after ID, --top, --bottom",
        ));
    }
    let id = ctx.store.resolve_loading(&q).map_err(werr)?;
    let place = if top {
        Place::Top
    } else if bottom {
        Place::Bottom
    } else if let Some(b) = before {
        Place::Before(ctx.store.resolve_loading(&b).map_err(werr)?)
    } else {
        Place::After(
            ctx.store
                .resolve_loading(after.as_deref().unwrap_or_default())
                .map_err(werr)?,
        )
    };
    ctx.store.reorder(&id, &place, ctx.now).map_err(werr)?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "item": item(ctx, &id)?}),
        if ctx.ko() {
            "순서 바꿈"
        } else {
            "reordered"
        },
    );
    Ok(())
}

fn rm(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let purge = take_flag(&mut a, "--purge");
    let ids = ids_of(&a, "todo rm ID... [--purge]")?;
    // Every id is resolved before anything is deleted (one bad id: none go).
    // --purge: a task in the trash or a live one, one match over both.
    let mut full = Vec::new();
    for q in &ids {
        full.push(
            if purge {
                ctx.store.purge_target(q).map(|x| x.1)
            } else {
                ctx.store.resolve_loading(q)
            }
            .map_err(werr)?,
        );
    }
    let mut done = Vec::new();
    for id in full {
        if purge {
            done.push(ctx.store.purge_id(&id, ctx.now).map_err(werr)?);
        } else {
            ctx.store.delete(&id, ctx.now).map_err(werr)?;
            done.push(id);
        }
    }
    let word = match (ctx.ko(), purge) {
        (true, true) => "영구 삭제",
        (true, false) => "휴지통으로 (todo restore ID)",
        (false, true) => "deleted",
        (false, false) => "moved to the trash (todo restore ID)",
    };
    print_out(
        ctx.opts,
        &json!({"v": 1, "removed": done, "purged": purge}),
        &format!("{word}: {}", done.join(", ")),
    );
    Ok(())
}

fn restore(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let ids = ids_of(args, "todo restore ID...")?;
    // Every id is resolved in the trash first (one bad id: none come back).
    let mut back = Vec::new();
    for q in &ids {
        let id = ctx
            .store
            .trash
            .iter()
            .map(|t| t.task.id.clone())
            .find(|t| t == q);
        let id = if let Some(id) = id {
            id
        } else {
            let hits: Vec<String> = ctx
                .store
                .trash
                .iter()
                .filter(|t| t.task.id.starts_with(q.as_str()))
                .map(|t| t.task.id.clone())
                .collect();
            match hits.len() {
                0 => return Err(werr(WriteError::NotFound(q.clone()))),
                1 => hits[0].clone(),
                _ => return Err(werr(WriteError::Ambiguous(hits))),
            }
        };
        back.push(id);
    }
    for id in &back {
        ctx.store.restore(id, ctx.now).map_err(werr)?;
    }
    let items: Vec<Value> = back
        .iter()
        .filter_map(|id| ctx.store.get(id).map(|t| task_json(&ctx.store, t)))
        .collect();
    let word = if ctx.ko() { "되돌림" } else { "restored" };
    print_out(
        ctx.opts,
        &json!({"v": 1, "restored": back, "items": items}),
        &format!("{word}: {}", back.join(", ")),
    );
    Ok(())
}

fn trash(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let sub = args.first().map_or("ls", String::as_str);
    no_more(args.get(1..).unwrap_or_default())?;
    match sub {
        "ls" | "list" => {
            let mut js: Vec<Value> = ctx.store.trash.iter().map(|t| json!({"kind": "task", "id": t.task.id, "title": t.task.title, "list": t.list, "deleted_at": t.deleted_at})).collect();
            js.extend(ctx.store.trash_lists.iter().map(
                |t| json!({"kind": "list", "id": t.id, "name": t.name, "deleted_at": t.deleted_at}),
            ));
            let mut lines: Vec<String> = ctx
                .store
                .trash
                .iter()
                .map(|t| {
                    format!(
                        "{}  {}  ({})",
                        short(&t.task.id),
                        t.task.title,
                        t.deleted_at
                    )
                })
                .collect();
            lines.extend(
                ctx.store
                    .trash_lists
                    .iter()
                    .map(|t| format!("{}  [{}]  ({})", short(&t.id), t.name, t.deleted_at)),
            );
            if lines.is_empty() {
                lines.push(if ctx.ko() {
                    "휴지통이 비었습니다".into()
                } else {
                    "the trash is empty".into()
                });
            }
            print_out(ctx.opts, &json!({"v": 1, "items": js}), &lines.join("\n"));
        }
        "empty" => {
            let n = ctx.store.empty_trash(ctx.now).map_err(werr)?;
            print_out(
                ctx.opts,
                &json!({"v": 1, "purged": n}),
                &if ctx.ko() {
                    format!("영구 삭제 {n}개")
                } else {
                    format!("deleted {n} for good")
                },
            );
        }
        other => return Err(CliError::usage(format!("todo trash ls|empty, not {other}"))),
    }
    Ok(())
}

fn list_json(ctx: &Ctx, id: &str) -> Value {
    let counts = glasslet_todo_core::due::open_counts(&ctx.store);
    match ctx.store.list_index(id) {
        Some(i) => {
            let e = &ctx.store.lists[i];
            json!({"id": e.list.id, "name": e.list.name, "tint": glasslet_shell::tint::canonical(&e.list.tint).unwrap_or("forest"), "open": counts.get(&e.list.id).copied().unwrap_or(0), "read_only": e.read_only(), "default": e.list.id == glasslet_todo_core::store::DEFAULT_LIST})
        }
        None => json!({"id": id}),
    }
}

fn list_ls(ctx: &Ctx) {
    let js: Vec<Value> = ctx
        .store
        .lists
        .iter()
        .map(|e| list_json(ctx, &e.list.id))
        .collect();
    let counts = glasslet_todo_core::due::open_counts(&ctx.store);
    let plain = ctx
        .store
        .lists
        .iter()
        .map(|e| {
            format!(
                "{}  {}  ({}) {}",
                short(&e.list.id),
                e.list.name,
                e.list.tint,
                counts.get(&e.list.id).copied().unwrap_or(0)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    print_out(ctx.opts, &json!({"v": 1, "items": js}), &plain);
}

fn list_add(ctx: &mut Ctx, mut args: Vec<String>) -> CliResult<()> {
    let tint = take_opt(&mut args, "--tint")?;
    let name = first_arg(&mut args, "todo list add NAME [--tint T]")?;
    no_more(&args)?;
    if let Some(t) = &tint
        && glasslet_shell::tint::canonical(t).is_none()
    {
        return Err(CliError::usage(format!(
            "--tint {}",
            glasslet_shell::tint::TINTS.join("|")
        )));
    }
    let id = ctx
        .store
        .list_add(&name, tint.as_deref(), ctx.now)
        .map_err(werr)?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "item": list_json(ctx, &id)}),
        &format!("added list {name} ({id})"),
    );
    Ok(())
}

fn list(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let sub = args.first().map_or("ls", String::as_str);
    let mut rest: Vec<String> = args.iter().skip(1).cloned().collect();
    let now = ctx.now;
    match sub {
        "ls" | "list" => {
            no_more(&rest)?;
            list_ls(ctx);
        }
        "add" => list_add(ctx, rest)?,
        "rename" => {
            let (Some(l), Some(n)) = (rest.first(), rest.get(1)) else {
                return Err(CliError::usage("todo list rename L NAME"));
            };
            no_more(&rest[2..])?;
            let id = ctx.list_id(l)?;
            ctx.store.list_rename(&id, n, now).map_err(werr)?;
            print_out(
                ctx.opts,
                &json!({"v": 1, "item": list_json(ctx, &id)}),
                "renamed",
            );
        }
        "tint" => {
            let (Some(l), Some(t)) = (rest.first(), rest.get(1)) else {
                return Err(CliError::usage("todo list tint L TINT"));
            };
            no_more(&rest[2..])?;
            if glasslet_shell::tint::canonical(t).is_none() {
                return Err(CliError::usage(format!(
                    "tint {}",
                    glasslet_shell::tint::TINTS.join("|")
                )));
            }
            let id = ctx.list_id(l)?;
            ctx.store.list_tint(&id, t, now).map_err(werr)?;
            print_out(
                ctx.opts,
                &json!({"v": 1, "item": list_json(ctx, &id)}),
                "tint set",
            );
        }
        "rm" | "remove" | "delete" => {
            if rest.iter().any(|x| x == "--purge") {
                return Err(CliError::usage(
                    "todo list rm --purge is not there yet: the list goes to the trash, then `todo trash empty`",
                ));
            }
            let l = first_arg(&mut rest, "todo list rm L")?;
            no_more(&rest)?;
            let id = ctx.list_id(&l)?;
            let n = ctx.store.list_remove(&id, now).map_err(werr)?;
            print_out(
                ctx.opts,
                &json!({"v": 1, "id": id, "open": n}),
                &format!(
                    "list {id} and its {n} open tasks moved to the trash (todo list restore {id})"
                ),
            );
        }
        "restore" => {
            let l = first_arg(&mut rest, "todo list restore L")?;
            no_more(&rest)?;
            let id = ctx.store.trash_list(&l).map_err(werr)?.id;
            ctx.store.list_restore(&id, now).map_err(werr)?;
            print_out(
                ctx.opts,
                &json!({"v": 1, "item": list_json(ctx, &id)}),
                &format!("restored list {id}"),
            );
        }
        other => {
            return Err(CliError::usage(format!(
                "todo list ls|add|rename|tint|rm|restore, not {other}"
            )));
        }
    }
    Ok(())
}

fn doctor(ctx: &mut Ctx) {
    // The done files too: one that cannot be read is a problem.
    ctx.store.load_done();
    let s = &ctx.store;
    let r = s.roots();
    let conflicts: Vec<Value> = s.conflicts.iter().map(|c| json!({"kind": format!("{:?}", c.kind).to_lowercase(), "list": c.list, "file": c.file})).collect();
    let mut problems_l: Vec<(PathBuf, String)> = s.problems.clone();
    // A reminders file that cannot be read is not "up to date".
    let written = match glasslet_shell::reminders::read(&r.reminders, "todo") {
        Ok(w) => Some(w),
        Err(e) => {
            let why = match e {
                glasslet_shell::reminders::LoadError::Bad(_) => {
                    "corrupt reminders file".to_string()
                }
                glasslet_shell::reminders::LoadError::Io(e) => e,
            };
            problems_l.push((glasslet_shell::reminders::file(&r.reminders, "todo"), why));
            None
        }
    };
    let reminders_ok = written
        .as_ref()
        .is_some_and(|w| glasslet_todo_core::reminders::items(s, ctx.now, w) == *w);
    let problems: Vec<Value> = problems_l
        .iter()
        .map(|(f, e)| json!({"file": f, "error": e}))
        .collect();
    let running = glasslet_shell::instance::running(&r.state);
    let clock_running = r
        .state
        .parent()
        .is_some_and(|p| glasslet_shell::instance::running(&p.join("clock")));
    let tasks: usize = s.lists.iter().map(|e| e.list.items.len()).sum();
    // Drive sync (TODO-SYNC-DESIGN §14): its state, frozen documents, values kept aside.
    let sync = glasslet_todo_sync::State::load(&r.state);
    let kept = std::fs::read_dir(r.trash().join("conflicts")).map_or(0, std::iter::Iterator::count);
    let sync_v = json!({"last_ok": sync.last_ok, "last_error": sync.last_error, "docs": sync.docs.len(), "frozen": sync.frozen, "kept_aside": kept});
    let v = json!({
        "v": 1,
        "data": r.todo, "state": r.state, "reminders": r.reminders,
        "lists": s.lists.len(), "tasks": tasks, "trash": s.trash.len() + s.trash_lists.len(),
        "conflicts": conflicts, "problems": problems, "reminders_ok": reminders_ok,
        "todo_running": running, "clock_running": clock_running, "sync": sync_v,
    });
    let mut lines = vec![
        format!("data:      {}", r.todo.display()),
        format!("state:     {}", r.state.display()),
        format!(
            "reminders: {} ({})",
            r.reminders.display(),
            if reminders_ok {
                "up to date"
            } else {
                "out of date: written at the next change"
            }
        ),
        format!(
            "{} lists, {} tasks, {} in the trash; Todo {}, Clock {}",
            s.lists.len(),
            tasks,
            s.trash.len() + s.trash_lists.len(),
            if running { "running" } else { "not running" },
            if clock_running {
                "running"
            } else {
                "not running"
            }
        ),
    ];
    if sync.last_ok > 0 || !sync.last_error.is_empty() {
        let when = if sync.last_ok > 0 {
            glasslet_shell::time::datetime(sync.last_ok)
        } else {
            "never".into()
        };
        lines.push(format!(
            "Drive sync: last {when}, {} documents{}",
            sync.docs.len(),
            if sync.last_error.is_empty() {
                String::new()
            } else {
                format!(" · last error: {}", sync.last_error)
            }
        ));
    }
    for f in &sync.frozen {
        lines.push(format!("frozen in sync: {f}"));
    }
    if kept > 0 {
        lines.push(format!(
            "kept aside by merges: {kept} in {}",
            r.trash().join("conflicts").display()
        ));
    }
    for c in &s.conflicts {
        lines.push(format!("conflict copy: {}", c.file.display()));
    }
    for (f, e) in &problems_l {
        lines.push(format!("unreadable: {} ({e})", f.display()));
    }
    print_out(ctx.opts, &v, &lines.join("\n"));
}
