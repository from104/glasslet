//! `glasslet-cli day` and `glasslet-cli agenda`: Glasslet Day from the
//! command line (DAY-DESIGN §20, DAY-TODO-CONTRACT §8, §10.6). It shares
//! glasslet-day-core with the app; Day need not be running.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::cli::{CliError, CliResult, EXIT_USAGE, GlobalOpts, is_help, print_out, read_stdin_all};
use glasslet_cal_core::Date;
use glasslet_cal_core::holidays::Holidays;
use glasslet_cal_core::rule::{Freq, LeapMode, LunarRule, Rule};
use glasslet_cal_core::when::{Civil, parse_when};
use glasslet_clock_core::parse;
use glasslet_day_core::event::{Event, Moment, Remind};
use glasslet_day_core::expand::{self, Occurrence};
use glasslet_day_core::quick::{self, Defaults};
use glasslet_day_core::store::{Change, Roots, Scope, Store, WriteError, key};
use glasslet_day_core::time::{Wall, Zone, from_ms, rfc3339};
use glasslet_day_core::todo::TodoSource;

use crate::todo_source::TodoCore;
use serde_json::{Value, json};

pub(crate) const HELP: &str = "\
glasslet-cli day — Glasslet Day (calendar) from the command line

Usage:
  day ls [--today|--week|--month|--from WHEN --to WHEN] [--cal C]... [--search Q] [--tag T] [--series]
  day show ID[@OCCURRENCE]
  day add \"TITLE\" --at WHEN [--for 1h|--to WHEN] [--all-day] [--cal C] [--tz ZONE]
         [--days mon-fri|daily|weekend|mon,wed | --every 2w|3d | --monthly 15|last|\"3rd tue\"
          | --yearly 03-15 | --lunar 03-15 [--leap both] | --rrule R] [--until WHEN|--count N]
         [--remind -10m]... [--where L] [--note TEXT|-] [--tag T]... [--link glasslet:todo/ID]... [--dry-run]
  day quick \"내일 3시 회의 1시간 @업무 #주간\" [--dry-run]   the quick-add reader
  day edit ID[@OCC] [--title T] [add's options] [--scope this|all]
  day mv ID[@OCC] --at WHEN [--scope this|all]
  day rm ID[@OCC]... [--scope this|all] [--purge]  (to the trash; --purge deletes for good)
  day restore ID...                                from the trash
  day skip ID@OCC                                  drop one occurrence
  day next ID [--count 5]                          the coming occurrences
  day todo ID[@OCC]                                make a linked Glasslet Todo task
  day open ID[@OCC]                                show it in Glasslet Day
  day fullscreen [on|off]                          Glasslet Day full screen (no word: flip)
  day maximize [on|off]                            Glasslet Day maximized to the work area (no word: flip)
  day ui KEY                                       Press a key in the window: d w m x a t j/n k/p
                                                   c (new event card) q b i l h r s g z backspace ? + - =
  day ui card ID|new                               An event's details card, or the quick-create card
  day cal ls | cal add NAME [--tint T] | cal rename C NAME | cal tint C T | cal default C | cal rm C
  day import FILE.ics|- [--cal C] [--dry-run]      VEVENTs (IANA time zones)
  day doctor                                       folders, conflicts, unreadable files

  day account ls                                   synced accounts (Google, CalDAV)
  day account add caldav URL --user U              password (an app password) from standard input
  day account add google [--client FILE.json]      sign in in the browser (DAY-DESIGN §31.6)
  day account rm ID                                stop syncing (local calendars stay)
  day sync [--account ID]                          two-way sync now

  agenda [--today|--week|--month|--from WHEN --to WHEN] [--holidays]   events + Todo due dates

WHEN: 2026-12-24, 12/24, 내일, 금요일, 다음주 월, +3d, 14:00, 오후 3시, \"내일 3시\", tomorrow 2pm.
  An hour alone (3시) is read by one rule: 1–6 → afternoon, else the nearest one ahead;
  a warning goes to stderr; --strict makes it exit 2 instead.
Ends: --to is inclusive for days (12/24 --to 12/26 = three days); JSON `end` is exclusive.
Options: --json, --config-dir DIR, --data-dir DIR (or GLASSLET_DAY_DIR).
IDs: a UID in more than one calendar (a Google invitation) is CAL/UID, as list prints it.
Exit codes: 0 ok, 1 error, 2 usage (also an id that matches several events).";

struct Ctx<'a> {
    opts: &'a GlobalOpts,
    config_day: PathBuf,
    store: Store,
    strict: bool,
    lang: &'static str,
    /// Glasslet Todo through its core (agenda, `day todo`).
    todo: TodoCore,
}

impl<'a> Ctx<'a> {
    fn open(opts: &'a GlobalOpts, data_dir: Option<&Path>, strict: bool) -> CliResult<Self> {
        let roots = Roots::resolve_with(opts.config_dir.as_deref(), data_dir)
            .ok_or_else(|| CliError::err("no home folder"))?;
        let lang = if std::env::var("LANG").unwrap_or_default().starts_with("ko") {
            "ko"
        } else {
            "en"
        };
        let config_day = glasslet_shell::paths::config_root_or(opts.config_dir.as_deref())
            .ok_or_else(|| CliError::err("no home folder"))?
            .join("day");
        let todo = TodoCore::new(opts.config_dir.as_deref(), data_dir, lang);
        Ok(Self {
            opts,
            config_day,
            store: Store::load(roots),
            strict,
            lang,
            todo,
        })
    }
}

fn now_ms() -> i64 {
    glasslet_shell::time::now_ms()
}

fn civil_now() -> Civil {
    let w = from_ms(now_ms(), &Zone::Floating);
    Civil {
        date: w.date,
        h: w.h,
        m: w.m,
    }
}

pub(crate) fn take_opt(args: &mut Vec<String>, name: &str) -> CliResult<Option<String>> {
    let eq = format!("{name}=");
    if let Some(i) = args.iter().position(|a| a == name) {
        if i + 1 >= args.len() {
            return Err(CliError::usage(format!("{name} needs a value")));
        }
        let v = args.remove(i + 1);
        args.remove(i);
        return Ok(Some(v));
    }
    if let Some(i) = args.iter().position(|a| a.starts_with(&eq)) {
        let v = args.remove(i)[eq.len()..].to_string();
        return Ok(Some(v));
    }
    Ok(None)
}

pub(crate) fn take_all(args: &mut Vec<String>, name: &str) -> CliResult<Vec<String>> {
    let mut out = Vec::new();
    while let Some(v) = take_opt(args, name)? {
        out.push(v);
    }
    Ok(out)
}

pub(crate) fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

pub(crate) fn no_more(args: &[String]) -> CliResult<()> {
    match args.first() {
        Some(a) => Err(CliError::usage(format!("unexpected '{a}'"))),
        None => Ok(()),
    }
}

fn werr(e: WriteError) -> CliError {
    match e {
        WriteError::Ambiguous(_) | WriteError::Usage(_) => CliError::usage(e.to_string()),
        e => CliError::err(e.to_string()),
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
    let mut ctx = Ctx::open(opts, data_dir.as_deref(), strict)?;
    let rest = &args[1..];
    match args[0].as_str() {
        "ls" | "list" => ls(&ctx, rest),
        "show" => show(&ctx, rest),
        "add" => add(&mut ctx, rest),
        "quick" => quick_cmd(&mut ctx, rest),
        "edit" => edit(&mut ctx, rest, false),
        "mv" | "move" => edit(&mut ctx, rest, true),
        "rm" | "remove" | "delete" => rm(&mut ctx, rest),
        "restore" => restore(&mut ctx, rest),
        "skip" => skip(&mut ctx, rest),
        "next" => next(&ctx, rest),
        "todo" => todo(&ctx, rest),
        "open" => open(&ctx, rest),
        w @ ("fullscreen" | "maximize") => fullscreen(ctx.opts, "day", w, rest),
        "ui" => ui(ctx.opts, rest),
        "cal" | "cals" => cal(&mut ctx, rest),
        "import" => import(&mut ctx, rest),
        "account" | "accounts" => account(&mut ctx, rest),
        "sync" => sync(&mut ctx, rest),
        "doctor" => {
            no_more(rest)?;
            doctor(&ctx);
            Ok(())
        }
        other => Err(CliError::usage(format!(
            "unknown day command '{other}' (try `glasslet-cli day --help`)"
        ))),
    }
}

/// A line of the agenda: when (ms), its JSON and its text.
type Row = (i64, Value, String);

/// `glasslet-cli agenda`.
pub fn agenda(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut args = args.to_vec();
    if args.first().is_some_and(|a| is_help(a)) {
        println!("{HELP}");
        return Ok(());
    }
    let data_dir = take_opt(&mut args, "--data-dir")?.map(PathBuf::from);
    let strict = take_flag(&mut args, "--strict");
    let holidays = take_flag(&mut args, "--holidays");
    let ctx = Ctx::open(opts, data_dir.as_deref(), strict)?;
    let (from, to) = period(&ctx, &mut args)?;
    no_more(&args)?;
    let mut rows: Vec<Row> = Vec::new();
    for (o, cal) in ctx.store.occurrences(from, to, &[]) {
        rows.push((
            o.start_ms,
            occ_json(&ctx, &o, &cal),
            occ_line(&ctx, &o, &cal),
        ));
    }
    let first = from_ms(from, &Zone::Floating).date;
    let last = from_ms(to - 1, &Zone::Floating).date;
    todo_rows(&ctx, first, last, &mut rows);
    if holidays {
        holiday_rows(&ctx, first, last, &mut rows);
    }
    rows.sort_by_key(|r| r.0);
    let plain = if rows.is_empty() {
        "nothing in this period".to_string()
    } else {
        rows.iter()
            .map(|r| r.2.clone())
            .collect::<Vec<_>>()
            .join("\n")
    };
    print_out(
        opts,
        &json!({"v": 1, "items": rows.iter().map(|r| r.1.clone()).collect::<Vec<_>>()}),
        &plain,
    );
    Ok(())
}

/// Todo tasks due from `first` to `last`.
fn todo_rows(ctx: &Ctx, first: Date, last: Date, rows: &mut Vec<Row>) {
    for t in ctx.todo.due_between(first, last) {
        let at = Moment::At(Wall::new(
            t.due,
            t.time.map_or(0, |x| x.0),
            t.time.map_or(0, |x| x.1),
        ))
        .ms(&Zone::Floating);
        let due = match t.time {
            Some(_) => rfc3339(at, &Zone::Floating),
            None => t.due.to_string(),
        };
        let v = json!({"kind": "todo", "id": t.id, "title": t.title, "due": due, "tz": null, "done": t.done, "list": {"id": t.list.0, "name": t.list.1}, "tint": t.tint, "star": t.star, "recurring": t.recurring});
        let when = t
            .time
            .map_or(String::new(), |(h, m)| format!("  {h:02}:{m:02}"));
        rows.push((
            at,
            v,
            format!(
                "{}{when}  {} {}",
                t.due,
                if t.done { "●" } else { "○" },
                t.title
            ),
        ));
    }
}

/// Holidays from `first` to `last`.
fn holiday_rows(ctx: &Ctx, first: Date, last: Date, rows: &mut Vec<Row>) {
    let data = glasslet_shell::paths::data_root().unwrap_or_default();
    let h = std::fs::read_to_string(data.join("clock/holidays.json"))
        .ok()
        .and_then(|t| Holidays::with_overrides(&t).ok())
        .unwrap_or_else(Holidays::builtin);
    let mut d = first;
    while d <= last {
        for x in h.in_year(d.y).into_iter().filter(|x| x.date == d) {
            let name = if ctx.lang == "ko" {
                x.name_ko.clone()
            } else {
                x.name_en.clone()
            };
            rows.push((
                glasslet_day_core::time::day_ms(d),
                json!({"kind": "holiday", "date": d.to_string(), "title": name}),
                format!("{d}  ★ {name}"),
            ));
        }
        d = d.add_days(1);
    }
}

// ---------------------------------------------------------------- dates

/// A WHEN argument → a moment (all-day when no time).
fn when_arg(ctx: &Ctx, s: &str) -> CliResult<(Date, Option<(u8, u8)>)> {
    if let Some(d) = Date::parse(s) {
        return Ok((d, None));
    }
    let w = parse_when(s, civil_now())
        .ok_or_else(|| CliError::usage(format!("not a date or time: {s}")))?;
    if w.ambiguous {
        let alts: Vec<String> = w.alts.iter().map(|(d, t)| fmt_dt(*d, *t)).collect();
        if ctx.strict {
            return Err(CliError {
                code: EXIT_USAGE,
                message: format!(
                    "\"{s}\" could be {} or {}",
                    fmt_dt(w.date, w.time),
                    alts.join(", ")
                ),
            });
        }
        eprintln!(
            "note: \"{s}\" read as {} (also possible: {}); use 24-hour time or --strict",
            fmt_dt(w.date, w.time),
            alts.join(", ")
        );
    }
    Ok((w.date, w.time))
}

fn fmt_dt(d: Date, t: Option<(u8, u8)>) -> String {
    match t {
        Some((h, m)) => format!("{d} {h:02}:{m:02}"),
        None => d.to_string(),
    }
}

/// `--today|--week|--month|--from --to` → [from, to) in ms (default: 7 days).
fn period(ctx: &Ctx, args: &mut Vec<String>) -> CliResult<(i64, i64)> {
    let today = civil_now().date;
    let day = glasslet_day_core::time::day_ms;
    if take_flag(args, "--today") {
        return Ok((day(today), day(today.add_days(1))));
    }
    if take_flag(args, "--month") {
        return Ok((day(today), day(today.add_months(1))));
    }
    let week = take_flag(args, "--week");
    let from = take_opt(args, "--from")?;
    let to = take_opt(args, "--to")?;
    if week || (from.is_none() && to.is_none()) {
        return Ok((day(today), day(today.add_days(7))));
    }
    let start = match &from {
        Some(s) => {
            let (date, time) = when_arg(ctx, s)?;
            let (h, m) = time.unwrap_or((0, 0));
            Moment::At(Wall::new(date, h, m)).ms(&Zone::Floating)
        }
        None => day(today),
    };
    let end = match &to {
        Some(s) => match when_arg(ctx, s)? {
            (date, Some((h, m))) => Moment::At(Wall::new(date, h, m)).ms(&Zone::Floating),
            // A day is included.
            (date, None) => day(date.add_days(1)),
        },
        None => start + 7 * 86_400_000,
    };
    if end <= start {
        return Err(CliError::usage("--to is before --from"));
    }
    Ok((start, end))
}

// ---------------------------------------------------------------- output

fn moment_json(m: Moment, ms: i64, z: &Zone) -> Value {
    match m {
        Moment::Day(d) => json!(d.to_string()),
        Moment::At(_) => json!(rfc3339(ms, z)),
    }
}

fn cal_json(ctx: &Ctx, cal: &str) -> Value {
    let name = ctx
        .store
        .cal(cal)
        .map_or_else(|| cal.to_string(), |c| c.name.clone());
    json!({"id": cal, "name": name})
}

fn occ_json(ctx: &Ctx, o: &Occurrence, cal: &str) -> Value {
    let ev = ctx.store.item(&key(cal, &o.uid)).map(|i| i.event.clone());
    let z = ev.as_ref().map_or(Zone::Floating, |e| e.zone.clone());
    let tint = ctx
        .store
        .cal(cal)
        .map(|c| c.tint.clone())
        .unwrap_or_default();
    json!({
        "kind": "event",
        "id": ctx.store.key_for(cal, &o.id()),
        "series": o.uid,
        "rid": o.rid,
        "title": o.title,
        "all_day": o.all_day(),
        "start": moment_json(o.start, o.start_ms, &z),
        "end": moment_json(o.end, o.end_ms, &z),
        "tz": if o.all_day() { None } else { z.name() },
        "cal": cal_json(ctx, cal),
        "tint": tint,
        "location": o.location,
        "recurring": o.recurring,
        "changed": o.changed,
        "tags": ev.as_ref().map(|e| e.tags.clone()).unwrap_or_default(),
        "links": links_json(&ev.as_ref().map(|e| e.links.clone()).unwrap_or_default()),
        "reminders": ev.as_ref().map(|e| e.reminders.iter().map(Remind::text).collect::<Vec<_>>()).unwrap_or_default(),
    })
}

fn occ_line(ctx: &Ctx, o: &Occurrence, cal: &str) -> String {
    let (first, last) = o.days();
    let when = if o.all_day() {
        if first == last {
            format!("{first}  종일      ")
        } else {
            format!("{first}~{last}")
        }
    } else {
        let s = from_ms(o.start_ms, &Zone::Floating);
        let e = from_ms(o.end_ms, &Zone::Floating);
        format!("{}  {:02}:{:02}-{:02}:{:02}", s.date, s.h, s.m, e.h, e.m)
    };
    let name = ctx.store.cal(cal).map_or(cal, |c| c.name.as_str());
    let rep = if o.recurring { " ↻" } else { "" };
    format!(
        "{when}  {}{rep}  [{name}]  {}",
        o.title,
        short_in(ctx, cal, &o.id())
    )
}

/// `glasslet:todo/ID` → `{"app":"todo","id":"ID"}` (CONTRACT §2).
fn links_json(links: &[String]) -> Value {
    Value::Array(
        links
            .iter()
            .map(
                |l| match l.strip_prefix("glasslet:").and_then(|r| r.split_once('/')) {
                    Some((app, id)) => json!({"app": app, "id": id}),
                    None => json!({"uri": l}),
                },
            )
            .collect(),
    )
}

/// [`short`], with the calendar when the UID is in more than one.
fn short_in(ctx: &Ctx, cal: &str, id: &str) -> String {
    let s = short(id);
    if ctx.store.key_for(cal, id) == id {
        s
    } else {
        key(cal, &s)
    }
}

fn short(id: &str) -> String {
    let (uid, rid) = glasslet_shell::id::split(id);
    let u: String = uid.chars().take(10).collect();
    match rid {
        Some(r) => format!("{u}@{r}"),
        None => u,
    }
}

fn event_json(ctx: &Ctx, ev: &Event, cal: &str) -> Value {
    let z = &ev.zone;
    json!({
        "kind": "event",
        "id": ctx.store.key_for(cal, &ev.uid),
        "title": ev.title,
        "all_day": ev.all_day(),
        "start": moment_json(ev.start, ev.start.ms(z), z),
        "end": moment_json(ev.end, ev.end.ms(z), z),
        "tz": if ev.all_day() { None } else { z.name() },
        "cal": cal_json(ctx, cal),
        "tint": ctx.store.cal(cal).map(|c| c.tint.clone()).unwrap_or_default(),
        "lunar": ev.lunar.as_ref().map(|l| json!({"month": l.month, "day": l.day, "leap": if l.leap == LeapMode::Both { "both" } else { "normal" }})),
        "repeat": ev.rule.as_ref().map(|r| r.describe(ctx.lang)).or_else(|| ev.lunar.as_ref().map(|l| format!("lunar {}-{}", l.month.unwrap_or(0), l.day))).or_else(|| ev.rule_raw.clone()),
        "rrule": ev.rule.as_ref().map(Rule::to_rrule).or_else(|| ev.rule_raw.clone()),
        "exdates": ev.exdates.iter().map(Moment::rid).collect::<Vec<_>>(),
        "changed": ev.overrides.iter().map(|o| o.rid.rid()).collect::<Vec<_>>(),
        "location": ev.location,
        "note": ev.note,
        "tags": ev.tags,
        "links": links_json(&ev.links),
        "reminders": ev.reminders.iter().map(Remind::text).collect::<Vec<_>>(),
        "seq": ev.seq,
        "read_only_rule": ev.read_only(),
    })
}

// ---------------------------------------------------------------- commands

fn ls(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let cals = take_all(&mut a, "--cal")?;
    let search = take_opt(&mut a, "--search")?;
    let tag = take_opt(&mut a, "--tag")?;
    let series = take_flag(&mut a, "--series");
    let (from, to) = period(ctx, &mut a)?;
    no_more(&a)?;
    let want: Vec<String> = cals
        .iter()
        .map(|c| {
            ctx.store
                .find_cal(c)
                .map(|x| x.id.clone())
                .ok_or_else(|| CliError::err(format!("no calendar {c}")))
        })
        .collect::<CliResult<_>>()?;
    let keep = |uid: &str, title: &str, cal: &str| {
        let ev = ctx.store.item(&key(cal, uid));
        (want.is_empty() || want.iter().any(|w| w == cal))
            && search.as_ref().is_none_or(|q| {
                glasslet_memo_core::search::find(title, q).is_some()
                    || ev.is_some_and(|e| {
                        glasslet_memo_core::search::find(&e.event.note, q).is_some()
                    })
            })
            && tag
                .as_ref()
                .is_none_or(|t| ev.is_some_and(|e| e.event.tags.iter().any(|x| x == t)))
    };
    if series {
        let items: Vec<_> = ctx
            .store
            .items
            .iter()
            .filter(|i| keep(&i.event.uid, &i.event.title, &i.cal))
            .collect();
        let js: Vec<Value> = items
            .iter()
            .map(|i| event_json(ctx, &i.event, &i.cal))
            .collect();
        let plain = items
            .iter()
            .map(|i| {
                format!(
                    "{}  {}  [{}]",
                    short_in(ctx, &i.cal, &i.event.uid),
                    i.event.title,
                    i.cal
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        print_out(ctx.opts, &json!({"v": 1, "items": js}), &plain);
        return Ok(());
    }
    let occ: Vec<(Occurrence, String)> = ctx
        .store
        .occurrences(from, to, &[])
        .into_iter()
        .filter(|(o, c)| keep(&o.uid, &o.title, c))
        .collect();
    let js: Vec<Value> = occ.iter().map(|(o, c)| occ_json(ctx, o, c)).collect();
    let plain = if occ.is_empty() {
        "no events in this period".into()
    } else {
        occ.iter()
            .map(|(o, c)| occ_line(ctx, o, c))
            .collect::<Vec<_>>()
            .join("\n")
    };
    print_out(ctx.opts, &json!({"v": 1, "items": js}), &plain);
    Ok(())
}

fn show(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let id = args.first().ok_or_else(|| CliError::usage("day show ID"))?;
    no_more(&args[1..])?;
    let (it, rid) = ctx.store.resolve(id).map_err(werr)?;
    let mut v = event_json(ctx, &it.event, &it.cal);
    if let Some(r) = &rid {
        let o = expand::find(&it.event, r)
            .ok_or_else(|| CliError::err(format!("no occurrence {id}")))?;
        v["occurrence"] = occ_json(ctx, &o, &it.cal);
    }
    let e = &it.event;
    let mut lines = vec![format!("{}  ({})", e.title, e.uid)];
    lines.push(format!("when: {} → {}", e.start.rid(), e.end.rid()));
    if let Some(r) = v["repeat"].as_str() {
        lines.push(format!("repeat: {r}"));
    }
    if !e.location.is_empty() {
        lines.push(format!("where: {}", e.location));
    }
    if !e.reminders.is_empty() {
        lines.push(format!(
            "remind: {}",
            e.reminders
                .iter()
                .map(Remind::text)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !e.note.is_empty() {
        lines.push(e.note.clone());
    }
    print_out(ctx.opts, &json!({"v": 1, "item": v}), &lines.join("\n"));
    Ok(())
}

/// The repeat options of `day add` and `day edit`, as typed.
struct RepeatArgs {
    days: Option<String>,
    every: Option<String>,
    monthly: Option<String>,
    yearly: Option<String>,
    lunar: Option<String>,
    leap: Option<String>,
    rrule: Option<String>,
    until: Option<String>,
    count: Option<String>,
    no_repeat: bool,
}

impl RepeatArgs {
    fn take(args: &mut Vec<String>) -> CliResult<Self> {
        let repeat = Self {
            days: take_opt(args, "--days")?,
            every: take_opt(args, "--every")?,
            monthly: take_opt(args, "--monthly")?,
            yearly: take_opt(args, "--yearly")?,
            lunar: take_opt(args, "--lunar")?,
            leap: take_opt(args, "--leap")?,
            rrule: take_opt(args, "--rrule")?,
            until: take_opt(args, "--until")?,
            count: take_opt(args, "--count")?,
            no_repeat: take_flag(args, "--no-repeat"),
        };
        let kinds = [
            repeat.days.is_some() && repeat.every.is_none(),
            repeat.every.is_some(),
            repeat.monthly.is_some(),
            repeat.yearly.is_some(),
            repeat.lunar.is_some(),
            repeat.rrule.is_some(),
            repeat.no_repeat,
        ]
        .iter()
        .filter(|x| **x)
        .count();
        if kinds > 1 {
            return Err(CliError::usage(
                "one repeat kind at a time (--days, --every, --monthly, --yearly, --lunar, --rrule, --no-repeat)",
            ));
        }
        Ok(repeat)
    }

    /// The rule asked for (at most one kind, see `take`), without its end.
    fn kind(&self, start_day: Date) -> CliResult<Option<Rule>> {
        let week_days = self
            .days
            .as_ref()
            .map(|d| parse::days(d).ok_or_else(|| CliError::usage(format!("--days: {d}"))))
            .transpose()?;
        Ok(if let Some(e) = &self.every {
            let (weeks, n) = parse::every(e)
                .ok_or_else(|| CliError::usage(format!("--every 2w|3d, not {e}")))?;
            let mut r = if weeks {
                Rule::weekly(week_days.as_deref().unwrap_or(&[start_day.weekday()]))
            } else {
                Rule::daily()
            };
            r.interval = n;
            Some(r)
        } else if let Some(days) = &week_days {
            Some(if days.len() == 7 {
                Rule::daily()
            } else {
                Rule::weekly(days)
            })
        } else if let Some(m) = &self.monthly {
            Some(monthly_rule(m)?)
        } else if let Some(y) = &self.yearly {
            Some(yearly_rule(y)?)
        } else if let Some(r) = &self.rrule {
            Some(Rule::parse(r).map_err(|e| CliError::usage(format!("--rrule: {e}")))?)
        } else {
            None
        })
    }

    /// Puts the repeat into `ch`; `base` is the event's own rule (edit).
    fn apply(
        &self,
        ctx: &Ctx,
        start_day: Date,
        base: Option<&Rule>,
        ch: &mut Change,
    ) -> CliResult<()> {
        let mut rule = self.kind(start_day)?;
        // --until/--count alone change the event's own rule (edit).
        if rule.is_none() && (self.until.is_some() || self.count.is_some()) {
            rule = base.cloned();
            if rule.is_none() {
                return Err(CliError::usage(
                    "--until/--count need a repeat (--days, --every, --monthly, --yearly, --rrule)",
                ));
            }
        }
        if let Some(r) = rule.as_mut() {
            if let Some(u) = &self.until {
                r.until = Some(when_arg(ctx, u)?.0);
                r.count = None;
            }
            if let Some(c) = &self.count {
                r.count = Some(
                    c.parse()
                        .ok()
                        .filter(|n| *n >= 1)
                        .ok_or_else(|| CliError::usage("--count N (1 or more)"))?,
                );
                r.until = None;
            }
        }
        if self.no_repeat {
            ch.rule = Some(None);
            ch.lunar = Some(None);
        } else if let Some(r) = rule {
            ch.rule = Some(Some(r));
            ch.lunar = Some(None);
        }
        if let Some(l) = &self.lunar {
            ch.lunar = Some(Some(lunar_rule(l, self.leap.as_deref())?));
            ch.rule = Some(None);
        }
        Ok(())
    }
}

/// `--monthly 15`, `last`, `"3rd tue"` or `"last fri"`.
fn monthly_rule(m: &str) -> CliResult<Rule> {
    let mut r = Rule::daily();
    r.freq = Freq::Monthly;
    let ml = m.trim().to_lowercase();
    if ml == "last" {
        r.by_month_day = vec![-1];
    } else if let Ok(d) = ml.parse::<i8>() {
        if !(1..=31).contains(&d) {
            return Err(CliError::usage("--monthly 1..31, last, or \"3rd tue\""));
        }
        r.by_month_day = vec![d];
    } else {
        let mut it = ml.split_whitespace();
        let (Some(n), Some(w)) = (it.next(), it.next()) else {
            return Err(CliError::usage("--monthly 15|last|\"3rd tue\""));
        };
        let n: i8 = match n {
            "last" | "마지막" => -1,
            "1st" | "first" | "첫째" => 1,
            "2nd" | "second" | "둘째" => 2,
            "3rd" | "third" | "셋째" => 3,
            "4th" | "fourth" | "넷째" => 4,
            "5th" | "fifth" | "다섯째" => 5,
            _ => return Err(CliError::usage(format!("--monthly: which week? {n}"))),
        };
        r.by_day = vec![(
            n,
            parse::weekday(w).ok_or_else(|| CliError::usage(format!("--monthly: weekday? {w}")))?,
        )];
    }
    Ok(r)
}

/// `--yearly 03-15`.
fn yearly_rule(y: &str) -> CliResult<Rule> {
    let (m, d) = y
        .split_once(['-', '.', '/'])
        .and_then(|(m, d)| Some((m.parse::<u8>().ok()?, d.parse::<i8>().ok()?)))
        .filter(|(m, d)| (1..=12).contains(m) && (1..=31).contains(d))
        .ok_or_else(|| CliError::usage("--yearly MM-DD"))?;
    let mut r = Rule::daily();
    r.freq = Freq::Yearly;
    r.by_month = vec![m];
    r.by_month_day = vec![d];
    Ok(r)
}

/// `--lunar 03-15`, with `--leap`.
fn lunar_rule(l: &str, leap: Option<&str>) -> CliResult<LunarRule> {
    let (m, d) = l
        .split_once(['-', '.', '/'])
        .and_then(|(m, d)| Some((m.parse::<u8>().ok()?, d.parse::<u8>().ok()?)))
        .filter(|(m, d)| (1..=12).contains(m) && (1..=30).contains(d))
        .ok_or_else(|| CliError::usage("--lunar MM-DD (lunar month 1..12, day 1..30)"))?;
    let leap = match leap {
        None | Some("normal") => LeapMode::Normal,
        Some("both") => LeapMode::Both,
        Some(x) => return Err(CliError::usage(format!("--leap normal|both, not {x}"))),
    };
    Ok(LunarRule {
        month: Some(m),
        day: d,
        leap,
    })
}

/// `--at`, `--for`, `--to`, `--all-day` and `--tz` into `ch`; the event's
/// start, new or as it was (`base`).
fn when_options(
    ctx: &Ctx,
    args: &mut Vec<String>,
    base: Option<Moment>,
    ch: &mut Change,
) -> CliResult<Option<Moment>> {
    let at = take_opt(args, "--at")?;
    let dur = take_opt(args, "--for")?;
    let to = take_opt(args, "--to")?;
    let all_day = take_flag(args, "--all-day");
    if let Some(z) = take_opt(args, "--tz")? {
        if jiff::tz::TimeZone::get(&z).is_err() && z != "UTC" {
            return Err(CliError::usage(format!("unknown time zone: {z}")));
        }
        ch.zone = Some(if z == "UTC" {
            Zone::Utc
        } else {
            Zone::Named(z)
        });
    }
    if let Some(s) = &at {
        let (d, t) = when_arg(ctx, s)?;
        ch.start = Some(match (t, all_day) {
            (Some((h, m)), false) => Moment::At(Wall::new(d, h, m)),
            _ => Moment::Day(d),
        });
    }
    let start = ch.start.or(base);
    if let Some(s) = &to {
        let (d, t) = when_arg(ctx, s)?;
        ch.end = Some(match (start, t) {
            (Some(Moment::Day(_)), _) | (None, None) => Moment::Day(d.add_days(1)),
            (Some(Moment::At(_)) | None, Some((h, m))) => Moment::At(Wall::new(d, h, m)),
            (Some(Moment::At(w)), None) => Moment::At(Wall { date: d, ..w }),
        });
    } else if let Some(s) = &dur {
        let mins = quick::minutes(s)
            .filter(|m| *m > 0)
            .ok_or_else(|| CliError::usage(format!("--for 30m|1h|2d, not {s}")))?;
        ch.end = Some(match start {
            Some(Moment::At(w)) => Moment::At(w.add_secs(mins * 60)),
            Some(Moment::Day(d)) => Moment::Day(d.add_days((mins / 1440).max(1))),
            None => return Err(CliError::usage("--for needs --at")),
        });
    }
    Ok(start)
}

/// The options that are not about the time.
fn detail_options(args: &mut Vec<String>, ch: &mut Change) -> CliResult<()> {
    let reminds = take_all(args, "--remind")?;
    if !reminds.is_empty() {
        ch.reminders = Some(
            reminds
                .iter()
                .filter(|r| r.as_str() != "none")
                .map(|r| {
                    Remind::parse(r).ok_or_else(|| {
                        CliError::usage(format!("--remind -10m|0|-1d@09:00, not {r}"))
                    })
                })
                .collect::<CliResult<_>>()?,
        );
    }
    if let Some(w) = take_opt(args, "--where")? {
        ch.location = Some(w);
    }
    if let Some(n) = take_opt(args, "--note")? {
        ch.note = Some(if n == "-" {
            read_stdin_all()?.trim_end().to_string()
        } else {
            n
        });
    }
    let tags = take_all(args, "--tag")?;
    if !tags.is_empty() {
        ch.tags = Some(tags);
    }
    let links = take_all(args, "--link")?;
    if !links.is_empty() {
        for l in &links {
            let ok = l
                .strip_prefix("glasslet:")
                .and_then(|r| r.split_once('/'))
                .is_some_and(|(app, id)| {
                    glasslet_shell::reminders::valid_open(&glasslet_shell::reminders::Open {
                        app: app.into(),
                        id: glasslet_shell::id::split(id).0.into(),
                    })
                });
            if !ok {
                return Err(CliError::usage(format!("--link glasslet:todo/ID, not {l}")));
            }
        }
        ch.links = Some(links);
    }
    Ok(())
}

/// Reads the shared options of add/edit into a change.
fn change_from(
    ctx: &Ctx,
    args: &mut Vec<String>,
    base_start: Option<Moment>,
    base_rule: Option<&Rule>,
) -> CliResult<Change> {
    let mut ch = Change::default();
    if let Some(t) = take_opt(args, "--title")? {
        ch.title = Some(t);
    }
    let start = when_options(ctx, args, base_start, &mut ch)?;
    let repeat = RepeatArgs::take(args)?;
    let start_day = start.map_or_else(|| civil_now().date, |m| m.date());
    repeat.apply(ctx, start_day, base_rule, &mut ch)?;
    detail_options(args, &mut ch)?;
    Ok(ch)
}

fn pick_cal(ctx: &mut Ctx, q: Option<&str>) -> CliResult<String> {
    match q {
        Some(q) => ctx
            .store
            .find_cal(q)
            .map(|c| c.id.clone())
            .ok_or_else(|| CliError::err(format!("no calendar \"{q}\" (day cal ls)"))),
        None => ctx
            .store
            .ensure_calendar(if ctx.lang == "ko" {
                "내 일정"
            } else {
                "My events"
            })
            .map_err(werr),
    }
}

fn add(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let dry = take_flag(&mut a, "--dry-run");
    let cal = take_opt(&mut a, "--cal")?;
    let title = match a.first() {
        Some(t) if !t.starts_with("--") => a.remove(0),
        _ => return Err(CliError::usage("day add \"TITLE\" --at WHEN [options]")),
    };
    if !a.iter().any(|x| x == "--at" || x.starts_with("--at=")) {
        return Err(CliError::usage("day add needs --at WHEN"));
    }
    let ch = change_from(ctx, &mut a, None, None)?;
    no_more(&a)?;
    let start = ch.start.ok_or_else(|| CliError::usage("--at WHEN"))?;
    let end = ch.end.unwrap_or(match start {
        Moment::Day(d) => Moment::Day(d.add_days(1)),
        Moment::At(w) => Moment::At(w.add_secs(3600)),
    });
    let zone = ch.zone.clone().unwrap_or_else(|| {
        if matches!(start, Moment::Day(_)) {
            Zone::Floating
        } else {
            Zone::system()
        }
    });
    let mut ev = Event::new("", &title, start, end, zone);
    let mut ch = ch;
    ch.start = None;
    ch.end = None;
    ch.title = None;
    ev.rule = ch.rule.clone().flatten();
    ev.lunar = ch.lunar.clone().flatten();
    ev.reminders = ch.reminders.clone().unwrap_or_default();
    ev.location = ch.location.clone().unwrap_or_default();
    ev.note = ch.note.clone().unwrap_or_default();
    ev.tags = ch.tags.clone().unwrap_or_default();
    ev.links = ch.links.clone().unwrap_or_default();
    if dry {
        let v = event_json(ctx, &ev, cal.as_deref().unwrap_or(""));
        print_out(
            ctx.opts,
            &json!({"v": 1, "dry_run": true, "item": v}),
            &format!(
                "would add: {} {} → {}",
                ev.title,
                ev.start.rid(),
                ev.end.rid()
            ),
        );
        return Ok(());
    }
    let cal = pick_cal(ctx, cal.as_deref())?;
    let uid = ctx.store.create(&cal, ev, now_ms()).map_err(werr)?;
    let it = ctx
        .store
        .item(&uid)
        .ok_or_else(|| CliError::err("not saved"))?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "item": event_json(ctx, &it.event, &it.cal)}),
        &format!("added {uid}"),
    );
    Ok(())
}

/// What quick-add read out of `text`, piece by piece.
fn chips_json(text: &str, q: &quick::Quick) -> Vec<Value> {
    q.chips
        .iter()
        .map(|(chip, ranges)| {
            let words = || {
                ranges
                    .iter()
                    .map(|r| text[r.clone()].to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let (kind, val) = match chip {
                quick::Chip::When => ("when", words()),
                quick::Chip::Span => ("span", words()),
                quick::Chip::Cal(n) => ("cal", n.clone()),
                quick::Chip::Tag(n) => ("tag", n.clone()),
            };
            json!({"kind": kind, "text": val})
        })
        .collect()
}

fn quick_cmd(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let dry = take_flag(&mut a, "--dry-run");
    let text = if a.is_empty() {
        read_stdin_all()?.trim().to_string()
    } else {
        a.join(" ")
    };
    if text.is_empty() {
        return Err(CliError::usage("day quick \"TEXT\""));
    }
    let now = civil_now();
    let q = quick::parse(
        &text,
        now,
        &Defaults {
            date: now.date,
            time: None,
            minutes: 60,
        },
    );
    if q.ambiguous {
        if ctx.strict {
            return Err(CliError::usage(format!(
                "\"{text}\": the time could be read more than one way"
            )));
        }
        eprintln!(
            "note: read as {} (also possible: {})",
            q.start.rid(),
            q.alts
                .iter()
                .map(Moment::rid)
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let chips = chips_json(&text, &q);
    let zone = if matches!(q.start, Moment::Day(_)) {
        Zone::Floating
    } else {
        Zone::system()
    };
    let title = if q.title.is_empty() {
        "(제목 없음)".to_string()
    } else {
        q.title.clone()
    };
    let mut ev = Event::new("", &title, q.start, q.end, zone);
    ev.tags.clone_from(&q.tags);
    if dry {
        let v = event_json(ctx, &ev, q.cal.as_deref().unwrap_or(""));
        print_out(
            ctx.opts,
            &json!({"v": 1, "dry_run": true, "item": v, "chips": chips, "ambiguous": q.ambiguous, "alts": q.alts.iter().map(Moment::rid).collect::<Vec<_>>()}),
            &format!(
                "would add: {} {} → {}",
                ev.title,
                ev.start.rid(),
                ev.end.rid()
            ),
        );
        return Ok(());
    }
    let cal = match &q.cal {
        Some(n) => match ctx.store.find_cal(n) {
            Some(c) => c.id.clone(),
            None => ctx.store.cal_add(n, "azalea").map_err(werr)?,
        },
        None => pick_cal(ctx, None)?,
    };
    let uid = ctx.store.create(&cal, ev, now_ms()).map_err(werr)?;
    let it = ctx
        .store
        .item(&uid)
        .ok_or_else(|| CliError::err("not saved"))?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "item": event_json(ctx, &it.event, &it.cal), "chips": chips}),
        &format!("added {uid}: {} {}", it.event.title, it.event.start.rid()),
    );
    Ok(())
}

fn edit(ctx: &mut Ctx, args: &[String], mv: bool) -> CliResult<()> {
    let mut a = args.to_vec();
    let id = match a.first() {
        Some(t) if !t.starts_with("--") => a.remove(0),
        _ => {
            return Err(CliError::usage(if mv {
                "day mv ID --at WHEN"
            } else {
                "day edit ID [options]"
            }));
        }
    };
    let scope = take_opt(&mut a, "--scope")?
        .map(|s| Scope::parse(&s).ok_or_else(|| CliError::usage("--scope this|all")))
        .transpose()?;
    let cal = take_opt(&mut a, "--cal")?;
    let (base, rid, base_rule) = {
        let (it, rid) = ctx.store.resolve(&id).map_err(werr)?;
        let base = match &rid {
            Some(r) => expand::find(&it.event, r).map(|o| o.start),
            None => Some(it.event.start),
        };
        (base, rid, it.event.rule.clone())
    };
    let all_day = a.iter().any(|x| x == "--all-day");
    if mv && !a.iter().any(|x| x == "--at" || x.starts_with("--at=")) {
        return Err(CliError::usage("day mv ID --at WHEN"));
    }
    let mut ch = change_from(ctx, &mut a, base, base_rule.as_ref())?;
    no_more(&a)?;
    // A date alone on a timed event keeps its time; --all-day makes it all-day.
    match (ch.start, base) {
        (Some(Moment::Day(d)), Some(Moment::At(w))) if !all_day => {
            ch.start = Some(Moment::At(Wall { date: d, ..w }));
        }
        (None, Some(Moment::At(w))) if all_day => {
            ch.start = Some(Moment::Day(w.date));
            ch.end = ch.end.or(Some(Moment::Day(w.date.add_days(1))));
        }
        _ => {}
    }
    if all_day && ch.zone.is_none() {
        ch.zone = Some(Zone::Floating);
    }
    let scope = scope.unwrap_or(if rid.is_some() {
        Scope::This
    } else {
        Scope::All
    });
    let now = now_ms();
    let mut shown = ctx.store.edit(&id, scope, &ch, now).map_err(werr)?;
    if let Some(c) = cal {
        let cid = ctx
            .store
            .find_cal(&c)
            .map(|x| x.id.clone())
            .ok_or_else(|| CliError::err(format!("no calendar {c}")))?;
        let uid = glasslet_shell::id::split(&shown).0.to_string();
        ctx.store.move_to_cal(&uid, &cid, now).map_err(werr)?;
        // The id in its new calendar.
        let rest = ctx.store.split_key(&shown).1.to_string();
        shown = ctx.store.key_for(&cid, &rest);
    }
    let (it, _) = ctx.store.resolve(&shown).map_err(werr)?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "id": shown, "item": event_json(ctx, &it.event, &it.cal)}),
        &format!("changed {shown}"),
    );
    Ok(())
}

fn rm(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let purge = take_flag(&mut a, "--purge");
    let scope = take_opt(&mut a, "--scope")?
        .map(|s| Scope::parse(&s).ok_or_else(|| CliError::usage("--scope this|all")))
        .transpose()?;
    if a.is_empty() {
        return Err(CliError::usage("day rm ID..."));
    }
    let now = now_ms();
    let mut done = Vec::new();
    for id in &a {
        if purge {
            // The store finds it in the trash or the events, by id or its start.
            ctx.store.purge(id, now).map_err(werr)?;
        } else {
            let rid = glasslet_shell::id::split(id).1.is_some();
            ctx.store
                .remove(
                    id,
                    scope.unwrap_or(if rid { Scope::This } else { Scope::All }),
                    now,
                )
                .map_err(werr)?;
        }
        done.push(id.clone());
    }
    let word = if purge {
        "deleted"
    } else {
        "moved to the trash (day restore ID)"
    };
    print_out(
        ctx.opts,
        &json!({"v": 1, "removed": done, "purged": purge}),
        &format!("{word}: {}", done.join(", ")),
    );
    Ok(())
}

fn restore(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    if args.is_empty() {
        return Err(CliError::usage("day restore ID..."));
    }
    for id in args {
        ctx.store.restore(id, now_ms()).map_err(werr)?;
    }
    print_out(
        ctx.opts,
        &json!({"v": 1, "restored": args}),
        &format!("restored: {}", args.join(", ")),
    );
    Ok(())
}

fn skip(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let id = args
        .first()
        .ok_or_else(|| CliError::usage("day skip ID@OCCURRENCE"))?;
    no_more(&args[1..])?;
    if glasslet_shell::id::split(id).1.is_none() {
        return Err(CliError::usage(
            "day skip needs ID@OCCURRENCE (see day next ID)",
        ));
    }
    ctx.store.remove(id, Scope::This, now_ms()).map_err(werr)?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "skipped": id}),
        &format!("skipped {id}"),
    );
    Ok(())
}

fn next(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let n: usize = take_opt(&mut a, "--count")?
        .map(|c| c.parse().map_err(|_| CliError::usage("--count N")))
        .transpose()?
        .unwrap_or(5);
    let id = a
        .first()
        .cloned()
        .ok_or_else(|| CliError::usage("day next ID [--count 5]"))?;
    no_more(&a[1..])?;
    let (it, _) = ctx.store.resolve(&id).map_err(werr)?;
    let occ = expand::next(&it.event, now_ms(), n);
    let js: Vec<Value> = occ.iter().map(|o| occ_json(ctx, o, &it.cal)).collect();
    let plain = occ
        .iter()
        .map(|o| occ_line(ctx, o, &it.cal))
        .collect::<Vec<_>>()
        .join("\n");
    print_out(ctx.opts, &json!({"v": 1, "items": js}), &plain);
    Ok(())
}

fn todo(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let id = args
        .first()
        .ok_or_else(|| CliError::usage("day todo ID[@OCC]"))?;
    no_more(&args[1..])?;
    let (it, rid) = ctx.store.resolve(id).map_err(werr)?;
    let start = match &rid {
        Some(r) => expand::find(&it.event, r)
            .map(|o| o.start)
            .ok_or_else(|| CliError::err("no such occurrence"))?,
        None => it.event.start,
    };
    let time = match start {
        Moment::At(w) => Some((w.h, w.m)),
        Moment::Day(_) => None,
    };
    // Percent-encoded (CONTRACT §2): a UID may hold `%` or spaces.
    let link = glasslet_todo_core::Link::new(
        "day",
        &match &rid {
            Some(r) => format!("{}@{r}", it.event.uid),
            None => it.event.uid.clone(),
        },
    )
    .uri();
    let title = it.event.title.clone();
    // Day's store is only read here; Todo's core takes its own lock (§10.1).
    let tid = ctx
        .todo
        .create(&title, start.date(), time, &link)
        .map_err(CliError::err)?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "todo": tid}),
        &format!("made task {tid}"),
    );
    Ok(())
}

fn open(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let id = args
        .first()
        .ok_or_else(|| CliError::usage("day open ID[@OCC]"))?;
    no_more(&args[1..])?;
    let (it, rid) = ctx.store.resolve(id).map_err(werr)?;
    let full = match rid {
        Some(r) => format!("{}@{r}", it.event.uid),
        None => it.event.uid.clone(),
    };
    // The copy asked for, when the UID is in more than one calendar.
    let full = ctx.store.key_for(&it.cal, &full);
    let o = glasslet_shell::reminders::Open {
        app: "day".into(),
        id: full.clone(),
    };
    if !glasslet_shell::reminders::open(&o) {
        return Err(CliError::err("could not start glasslet-day"));
    }
    print_out(ctx.opts, &json!({"v": 1, "opened": full}), "");
    Ok(())
}

use glasslet_shell::fullscreen::on_off;

/// `day fullscreen [on|off]`, `todo maximize [on|off]` (`what`): the app's
/// `--fullscreen` / `--maximize` start, which a running app takes through
/// its inbox.
pub(crate) fn fullscreen(
    opts: &GlobalOpts,
    app: &str,
    what: &str,
    args: &[String],
) -> CliResult<()> {
    let word = args.first().map(String::as_str);
    if let Some(w) = word
        && w != "toggle"
        && on_off(w).is_none()
    {
        return Err(CliError::usage(format!("{app} {what} [on|off]")));
    }
    no_more(args.get(1..).unwrap_or(&[]))?;
    let mut cmd = glasslet_shell::reminders::app_command(app);
    cmd.args([format!("--{what}").as_str(), word.unwrap_or("toggle")]);
    scratch_env(opts, &mut cmd);
    if cmd.spawn().is_err() {
        return Err(CliError::err(format!("could not start glasslet-{app}")));
    }
    print_out(opts, &json!({"v": 1, what: word.and_then(on_off)}), "");
    Ok(())
}

/// `--config-dir` reaches the app it starts (its `data/` and `state/`, so
/// its instance and inbox, follow from it as in `glasslet_shell::paths`):
/// a test run talks to the test window, never to the real one.
fn scratch_env(opts: &GlobalOpts, cmd: &mut std::process::Command) {
    if let Some(d) = &opts.config_dir {
        cmd.env("GLASSLET_CONFIG_DIR", d);
    }
}

/// `day ui KEY` / `day ui card ID|new`: what the keys and the mouse do,
/// sent to the running window (it starts if needed). GCAL-PARITY B.
fn ui(opts: &GlobalOpts, args: &[String]) -> CliResult<()> {
    let usage = || CliError::usage("day ui KEY | day ui card ID|new");
    let (flag, word) = match args.first().map(String::as_str) {
        Some("card") => (
            "--card",
            args.get(1).cloned().unwrap_or_else(|| "new".into()),
        ),
        Some(k) if glasslet_day_core::UI_KEYS.contains(&k.to_lowercase().as_str()) => {
            ("--key", k.to_lowercase())
        }
        _ => return Err(usage()),
    };
    no_more(
        args.get(if flag == "--card" { 2 } else { 1 }..)
            .unwrap_or(&[]),
    )?;
    let mut cmd = glasslet_shell::reminders::app_command("day");
    cmd.args([flag, "--", &word]);
    scratch_env(opts, &mut cmd);
    if cmd.spawn().is_err() {
        return Err(CliError::err("could not start glasslet-day"));
    }
    print_out(
        opts,
        &json!({"v": 1, "ui": if flag == "--card" { "card" } else { "key" }, "arg": word}),
        "",
    );
    Ok(())
}

fn cal_ls(ctx: &Ctx) {
    let def = ctx.store.default_cal().map(|c| c.id.clone());
    let js: Vec<Value> = ctx
        .store
        .cals
        .iter()
        .map(|c| json!({"id": c.id, "name": c.name, "tint": c.tint, "default": Some(&c.id) == def.as_ref(), "events": ctx.store.items.iter().filter(|i| i.cal == c.id).count()}))
        .collect();
    let plain = ctx
        .store
        .cals
        .iter()
        .map(|c| {
            format!(
                "{}  {}  ({}){}",
                c.id,
                c.name,
                c.tint,
                if Some(&c.id) == def.as_ref() {
                    "  *"
                } else {
                    ""
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    print_out(ctx.opts, &json!({"v": 1, "items": js}), &plain);
}

fn cal_add(ctx: &mut Ctx, mut args: Vec<String>) -> CliResult<()> {
    let tint = take_opt(&mut args, "--tint")?.unwrap_or_else(|| "azalea".into());
    let name = args
        .first()
        .cloned()
        .ok_or_else(|| CliError::usage("day cal add NAME [--tint T]"))?;
    no_more(&args[1..])?;
    if glasslet_shell::tint::canonical(&tint).is_none() {
        return Err(CliError::usage(format!(
            "--tint {}",
            glasslet_shell::tint::TINTS.join("|")
        )));
    }
    let id = ctx.store.cal_add(&name, &tint).map_err(werr)?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "id": id}),
        &format!("added calendar {id}"),
    );
    Ok(())
}

fn cal(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let sub = args.first().map_or("ls", String::as_str);
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    let find = |ctx: &Ctx, q: &str| {
        ctx.store
            .find_cal(q)
            .map(|c| c.id.clone())
            .ok_or_else(|| CliError::err(format!("no calendar {q}")))
    };
    match sub {
        "ls" | "list" => {
            no_more(&rest)?;
            cal_ls(ctx);
        }
        "add" => cal_add(ctx, rest)?,
        "rename" => {
            let (c, n) = (rest.first(), rest.get(1));
            let (Some(c), Some(n)) = (c, n) else {
                return Err(CliError::usage("day cal rename C NAME"));
            };
            no_more(&rest[2..])?;
            let id = find(ctx, c)?;
            ctx.store.cal_rename(&id, n).map_err(werr)?;
            print_out(ctx.opts, &json!({"v": 1, "id": id}), "renamed");
        }
        "tint" => {
            let (Some(c), Some(t)) = (rest.first(), rest.get(1)) else {
                return Err(CliError::usage("day cal tint C TINT"));
            };
            no_more(&rest[2..])?;
            let id = find(ctx, c)?;
            ctx.store.cal_tint(&id, t).map_err(werr)?;
            print_out(ctx.opts, &json!({"v": 1, "id": id}), "tint set");
        }
        "default" => {
            let c = rest
                .first()
                .ok_or_else(|| CliError::usage("day cal default C"))?;
            no_more(&rest[1..])?;
            let id = find(ctx, c)?;
            ctx.store.set_default(&id).map_err(werr)?;
            print_out(ctx.opts, &json!({"v": 1, "id": id}), "default set");
        }
        "rm" | "remove" | "delete" => {
            let c = rest
                .first()
                .ok_or_else(|| CliError::usage("day cal rm C"))?;
            no_more(&rest[1..])?;
            let id = find(ctx, c)?;
            let n = ctx.store.cal_remove(&id, now_ms()).map_err(werr)?;
            print_out(
                ctx.opts,
                &json!({"v": 1, "id": id, "events": n}),
                &format!("calendar {id} and {n} events moved to the trash folder"),
            );
        }
        other => {
            return Err(CliError::usage(format!(
                "day cal ls|add|rename|tint|default|rm, not {other}"
            )));
        }
    }
    Ok(())
}

fn import(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let dry = take_flag(&mut a, "--dry-run");
    let cal = take_opt(&mut a, "--cal")?;
    let f = a
        .first()
        .cloned()
        .ok_or_else(|| CliError::usage("day import FILE.ics|-"))?;
    no_more(&a[1..])?;
    let text = if f == "-" {
        read_stdin_all()?
    } else {
        std::fs::read_to_string(&f).map_err(|e| CliError::err(format!("{f}: {e}")))?
    };
    // A dry run never writes, not even the first calendar.
    let cal = if dry && cal.is_none() && ctx.store.default_cal().is_none() {
        String::new()
    } else {
        pick_cal(ctx, cal.as_deref())?
    };
    let r = glasslet_day_core::import::import(&mut ctx.store, &cal, &text, now_ms(), dry)
        .map_err(werr)?;
    let v = json!({"v": 1, "dry_run": dry, "added": r.added, "updated": r.updated, "kept": r.kept, "new_ids": r.new_ids, "to_utc": r.to_utc, "skipped": r.skipped});
    print_out(
        ctx.opts,
        &v,
        &format!(
            "{}added {}, updated {}, kept {}; new ids {}, stored as UTC {}, skipped (VTODO…) {}",
            if dry { "(dry run) " } else { "" },
            r.added,
            r.updated,
            r.kept,
            r.new_ids,
            r.to_utc,
            r.skipped
        ),
    );
    Ok(())
}

fn doctor(ctx: &Ctx) {
    let r = ctx.store.roots();
    let conflicts: Vec<Value> = ctx
        .store
        .conflicts
        .iter()
        .map(|c| json!({"uid": c.uid, "shown": c.shown, "others": c.others}))
        .collect();
    let problems: Vec<Value> = ctx
        .store
        .problems
        .iter()
        .map(|(f, e)| json!({"file": f, "error": e}))
        .collect();
    let running = glasslet_shell::instance::running(&r.state);
    let v = json!({
        "v": 1,
        "data": r.day, "state": r.state, "reminders": r.reminders,
        "calendars": ctx.store.cals.len(), "events": ctx.store.items.len(), "trash": ctx.store.trash.len(),
        "conflicts": conflicts, "problems": problems, "day_running": running,
    });
    let mut lines = vec![
        format!("data:      {}", r.day.display()),
        format!("state:     {}", r.state.display()),
        format!("reminders: {}", r.reminders.display()),
        format!(
            "{} calendars, {} events, {} in the trash; Day {}",
            ctx.store.cals.len(),
            ctx.store.items.len(),
            ctx.store.trash.len(),
            if running { "running" } else { "not running" }
        ),
    ];
    for c in &ctx.store.conflicts {
        lines.push(format!(
            "conflict: {} shown from {}, also {}",
            c.uid,
            c.shown.display(),
            c.others
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for (f, e) in &ctx.store.problems {
        lines.push(format!("unreadable: {} ({e})", f.display()));
    }
    print_out(ctx.opts, &v, &lines.join("\n"));
}

// ---------------------------------------------------------------- sync

fn report_json(r: &glasslet_day_sync::Report) -> Value {
    json!({"pulled": r.pulled, "pushed": r.pushed, "removed_here": r.removed_here, "removed_there": r.removed_there, "conflicts": r.conflicts, "new_calendars": r.new_calendars, "errors": r.errors})
}

fn report_line(name: &str, r: &glasslet_day_sync::Report) -> String {
    let mut s = format!(
        "{name}: {} in, {} out, {} removed here, {} removed there",
        r.pulled, r.pushed, r.removed_here, r.removed_there
    );
    if r.conflicts > 0 {
        let _ = write!(s, ", {} conflicts kept (day doctor)", r.conflicts);
    }
    if r.new_calendars > 0 {
        let _ = write!(s, ", {} new calendars", r.new_calendars);
    }
    for e in &r.errors {
        let _ = write!(s, "\n  error: {e}");
    }
    s
}

fn account_ls(ctx: &Ctx, state_day: &Path) {
    let accs = glasslet_day_sync::Accounts::load(&ctx.config_day);
    let js: Vec<Value> = accs
        .list
        .iter()
        .map(|a| {
            let st = glasslet_day_sync::State::load(state_day, &a.id);
            json!({"id": a.id, "kind": a.kind.name(), "name": a.name, "url": a.url, "on": a.on, "calendars": a.calendars.iter().map(|l| json!({"name": l.name, "cal": l.local, "read_only": l.read_only})).collect::<Vec<_>>(), "last_ok": st.last_ok, "last_error": st.last_error})
        })
        .collect();
    let plain = if accs.list.is_empty() {
        "no accounts (day account add google | caldav URL --user U)".to_string()
    } else {
        accs.list
            .iter()
            .map(|a| {
                format!(
                    "{}  {}  {}  ({} calendars)",
                    a.id,
                    a.kind.name(),
                    a.name,
                    a.calendars.len()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    print_out(ctx.opts, &json!({"v": 1, "items": js}), &plain);
}

/// `day account add caldav URL --user U`: the password comes on standard input.
fn add_caldav(
    ctx: &mut Ctx,
    state_day: &Path,
    args: &mut Vec<String>,
) -> CliResult<(glasslet_day_sync::Account, glasslet_day_sync::Report)> {
    let now = now_ms();
    let user = take_opt(args, "--user")?.ok_or_else(|| CliError::usage("--user U"))?;
    // Never a password on the command line (other users can see it): only "-".
    if take_opt(args, "--password")?.is_some_and(|p| p != "-") {
        return Err(CliError::usage(
            "--password takes only - (the password comes on standard input)",
        ));
    }
    let url = args
        .first()
        .cloned()
        .ok_or_else(|| CliError::usage("day account add caldav URL --user U"))?;
    no_more(&args[1..])?;
    // The password only from standard input (never an argument).
    if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        eprintln!("password (an app password for iCloud/Naver), then Enter and Ctrl+D:");
    }
    let pw = read_stdin_all()?.trim_end_matches(['\n', '\r']).to_string();
    if pw.is_empty() {
        return Err(CliError::usage("no password on standard input"));
    }
    glasslet_day_sync::service::add_caldav(
        &mut ctx.store,
        &ctx.config_day,
        state_day,
        &url,
        &user,
        &pw,
        now,
    )
    .map_err(CliError::err)
}

/// `day account add google [--client FILE]`: sign in in the browser.
fn add_google(
    ctx: &mut Ctx,
    state_day: &Path,
    args: &mut Vec<String>,
) -> CliResult<(glasslet_day_sync::Account, glasslet_day_sync::Report)> {
    let client = take_opt(args, "--client")?;
    no_more(args)?;
    let text = client
        .map(|f| std::fs::read_to_string(&f).map_err(|e| CliError::err(format!("{f}: {e}"))))
        .transpose()?;
    let open = |url: &str| {
        eprintln!("Opening Google sign-in in your browser…\n(if it does not open: {url})");
        glasslet_shell::open_url(url);
    };
    glasslet_day_sync::service::add_google(
        &mut ctx.store,
        &ctx.config_day,
        state_day,
        text.as_deref(),
        &open,
        now_ms,
    )
    .map_err(CliError::err)
}

fn account_add(ctx: &mut Ctx, state_day: &Path, mut args: Vec<String>) -> CliResult<()> {
    let kind = args.first().cloned().ok_or_else(|| {
        CliError::usage("day account add caldav URL --user U | add google [--client FILE]")
    })?;
    args.remove(0);
    let (acc, rep) = match kind.as_str() {
        "caldav" => add_caldav(ctx, state_day, &mut args)?,
        "google" => add_google(ctx, state_day, &mut args)?,
        other => {
            return Err(CliError::usage(format!(
                "day account add caldav|google, not {other}"
            )));
        }
    };
    print_out(
        ctx.opts,
        &json!({"v": 1, "id": acc.id, "name": acc.name, "report": report_json(&rep)}),
        &format!(
            "added {} ({})\n{}",
            acc.id,
            acc.name,
            report_line(&acc.name, &rep)
        ),
    );
    Ok(())
}

fn account(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let sub = args.first().map_or("ls", String::as_str);
    let rest = args.get(1..).unwrap_or(&[]);
    let state_day = ctx.store.roots().state.clone();
    match sub {
        "ls" | "list" => {
            no_more(rest)?;
            account_ls(ctx, &state_day);
        }
        "add" => account_add(ctx, &state_day, rest.to_vec())?,
        "rm" | "remove" | "delete" => {
            let id = rest
                .first()
                .cloned()
                .ok_or_else(|| CliError::usage("day account rm ID"))?;
            no_more(&rest[1..])?;
            let acc = glasslet_day_sync::service::remove(&ctx.config_day, &state_day, &id)
                .map_err(CliError::err)?;
            print_out(
                ctx.opts,
                &json!({"v": 1, "removed": acc.id}),
                &format!(
                    "removed {} (its calendars stay here, no longer synced)",
                    acc.name
                ),
            );
        }
        other => {
            return Err(CliError::usage(format!(
                "day account ls|add|rm, not {other}"
            )));
        }
    }
    Ok(())
}

fn sync(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let only = take_opt(&mut a, "--account")?;
    no_more(&a)?;
    let state_day = ctx.store.roots().state.clone();
    let out = glasslet_day_sync::service::sync_all(
        &mut ctx.store,
        &ctx.config_day,
        &state_day,
        only.as_deref(),
        now_ms(),
    );
    if out.is_empty() {
        return Err(CliError::err("no accounts to sync (day account add …)"));
    }
    let failed = out.iter().any(|(_, r)| !r.errors.is_empty());
    let js: Vec<Value> = out
        .iter()
        .map(|(n, r)| json!({"account": n, "report": report_json(r)}))
        .collect();
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": js}),
        &out.iter()
            .map(|(n, r)| report_line(n, r))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    if failed {
        return Err(CliError::err("some calendars did not sync (see above)"));
    }
    Ok(())
}
