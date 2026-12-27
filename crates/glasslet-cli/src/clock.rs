//! `glasslet-cli clock`: alarms, timers, stopwatches, the lunar calendar and
//! holidays from the command line (CLOCK-DESIGN §10). It shares
//! glasslet-clock-core with the app: the alarms file is the contract.
//! Timers and stopwatches live in the running Clock; their commands go to its
//! inbox (exit 3 when Clock is not running).

use crate::cli::{CliError, CliResult, GlobalOpts, is_help, print_out};
use glasslet_clock_core::alarm::{Alarm, SOUNDS};
use glasslet_clock_core::cal::Date;
use glasslet_clock_core::cal::holidays::Holidays;
use glasslet_clock_core::cal::lunar::{self, LunarDate};
use glasslet_clock_core::cal::rule::{Freq, LeapMode, LunarRule, Rule};
use glasslet_clock_core::store::{self, Paths, State};
use glasslet_clock_core::{cmd, fmt, parse, zone};
use glasslet_num::to_int;
use glasslet_shell::reminders;
use serde_json::{Value, json};
use std::fmt::Write as _;

pub const EXIT_NOT_RUNNING: i32 = 3;

pub(crate) const HELP: &str = "\
glasslet-cli clock — Glasslet Clock from the command line

Usage:
  clock now [--tz ZONE]... [--lunar]             the time here (and in other zones)
  clock lunar 2026-12-01                          solar → lunar (Korea, KASI; 1900–2050)
  clock lunar --to-solar 10.12 [--year 2026] [--leap]
  clock holidays [--year 2026]                    Korean public holidays (+ holidays.json)

  clock alarm ls [--all|--on|--off] [--today|--week] [--sort next|time] [--search Q]
  clock alarm add 07:30 [--label L]
        [--days mon-fri|daily|weekend|mon,wed] [--date 2026-12-24]
        [--every 2w|3d] [--monthly 15|last|\"3rd tue\"|\"last fri\"] [--yearly 03-15]
        [--lunar 03-15|15 [--leap both]] [--rrule \"FREQ=…\"]
        [--until DATE|--count N] [--skip-holidays] [--tz ZONE]
        [--sound glass|chime|beep] [--snooze 5] [--memo PATH] [--off] [--dry-run]
  clock alarm edit ID [the same options]
  clock alarm on|off|rm|restore ID...             several ids at once; the start of an id is enough
  clock alarm skip ID                             skip the next one (again: undo)
  clock alarm next [--count 5] [ID]               the coming ringings
  clock alarm export                              the alarms as JSON
  clock alarm import FILE.json                    add alarms from an export

  clock timer start 25m [--label L] [--repeat] [--link todo:ID] [--start-app]   (3)
  clock timer ls
  clock timer pause|resume|stop|reset|rm ID | add-time ID +5m                    (3)
                                                  stop keeps the timer at its full length; rm removes it
  clock stopwatch start [--label L] | lap|stop|resume|reset|rm ID                (3)
  clock stopwatch ls [--laps] [--csv]

  clock remind \"take medicine\" --at 21:00 | --in 30m [--memo PATH]   a one-time alarm
  clock reminders ls [--source memo|day|todo|clock] [--upcoming 24h]
  clock history [--since 7d]                      rang, missed, dismissed …
  clock snooze-all 1h | clock resume-all          all alarms quiet for a while
  clock doctor                                    is Clock running, folders, tray, sound
  clock face [analog|flip|next]                   the clock face (no word: show it)

Options: --json, --config-dir DIR, --data-dir DIR
Times: 07:30, 7:30pm, 0730, 오후 7시 30분. Lengths: 25m, 1h30m, 90s, 1:30:00.
Exit codes: 0 ok, 1 error, 2 usage, 3 Clock is not running (commands marked (3)).";

struct Ctx<'a> {
    opts: &'a GlobalOpts,
    paths: Paths,
    lang: &'static str,
}

pub fn run(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut args = args.to_vec();
    let data_dir = take_opt(&mut args, "--data-dir")?.map(std::path::PathBuf::from);
    if args.is_empty() || is_help(&args[0]) {
        println!("{HELP}");
        return Ok(());
    }
    let paths = Paths::new(opts.config_dir.as_deref(), data_dir.as_deref())
        .ok_or_else(|| CliError::err("no home folder"))?;
    let settings = glasslet_clock_core::settings::Settings::load(&paths);
    let ctx = Ctx {
        opts,
        lang: settings.language(),
        paths,
    };
    let rest = &args[1..];
    match args[0].as_str() {
        "now" => now(&ctx, rest),
        "lunar" => lunar_cmd(&ctx, rest),
        "holidays" => holidays(&ctx, rest),
        "alarm" | "alarms" => alarm(&ctx, rest),
        "timer" | "timers" => timer(&ctx, rest),
        "stopwatch" | "sw" => stopwatch(&ctx, rest),
        "remind" => remind(&ctx, rest),
        "reminders" => reminders_cmd(&ctx, rest),
        "history" => history(&ctx, rest),
        "snooze-all" => quiet(&ctx, rest.first().map(String::as_str)),
        "resume-all" => quiet(&ctx, None),
        "doctor" => {
            doctor(&ctx);
            Ok(())
        }
        "face" => face(&ctx, rest),
        other => Err(CliError::usage(format!(
            "unknown clock command '{other}' (try `glasslet-cli clock --help`)"
        ))),
    }
}

// ---------------------------------------------------------------- options

/// Take `--name VALUE` (or `--name=VALUE`) out of `args`.
fn take_opt(args: &mut Vec<String>, name: &str) -> CliResult<Option<String>> {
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

fn take_all(args: &mut Vec<String>, name: &str) -> CliResult<Vec<String>> {
    let mut out = Vec::new();
    while let Some(v) = take_opt(args, name)? {
        out.push(v);
    }
    Ok(out)
}

fn take_flag(args: &mut Vec<String>, name: &str) -> bool {
    match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

fn no_more(args: &[String]) -> CliResult<()> {
    match args.first() {
        Some(a) => Err(CliError::usage(format!("unexpected '{a}'"))),
        None => Ok(()),
    }
}

fn date_arg(s: &str) -> CliResult<Date> {
    Date::parse(s).ok_or_else(|| CliError::usage(format!("not a date (YYYY-MM-DD): {s}")))
}

fn now_ms() -> i64 {
    glasslet_shell::time::now_ms()
}

fn today() -> Date {
    zone::parts(now_ms(), &zone::zone("")).date
}

fn when_text(ctx: &Ctx, t: i64, tz: &str) -> String {
    let p = zone::parts(t, &zone::zone(tz));
    let wd = if ctx.lang == "ko" {
        fmt::WEEKDAYS_KO
    } else {
        fmt::WEEKDAYS_EN
    }[usize::from(p.date.weekday())];
    format!("{} ({wd}) {:02}:{:02}", p.date, p.h, p.m)
}

// ---------------------------------------------------------------- now, lunar, holidays

fn now(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let zones = take_all(&mut a, "--tz")?;
    let with_lunar = take_flag(&mut a, "--lunar");
    if take_opt(&mut a, "--format")?.is_some() {
        return Err(CliError::usage("--format is not supported yet; use --json"));
    }
    no_more(&a)?;
    let t = now_ms();
    let mut list = vec![String::new()];
    list.extend(zones);
    let mut rows = Vec::new();
    let mut text = Vec::new();
    for z in &list {
        if !z.is_empty() && !zone::valid(z) {
            return Err(CliError::usage(format!("unknown time zone: {z}")));
        }
        let p = zone::parts(t, &zone::zone(z));
        let name = if z.is_empty() {
            zone::system_name()
        } else {
            z.clone()
        };
        let l = lunar::to_lunar(p.date);
        let mut line = format!(
            "{} {:02}:{:02}:{:02} {} ({})",
            p.date,
            p.h,
            p.m,
            p.s,
            name,
            zone::offset_text(p.offset)
        );
        if with_lunar && let Some(l) = l {
            let _ = write!(
                line,
                "  lunar {}{}.{}",
                if l.leap { "leap " } else { "" },
                l.month,
                l.day
            );
        }
        text.push(line);
        rows.push(json!({
            "tz": name, "date": p.date.to_string(), "time": format!("{:02}:{:02}:{:02}", p.h, p.m, p.s), "offset_s": p.offset,
            "lunar": l.filter(|_| with_lunar).map(|l| json!({"year": l.year, "month": l.month, "day": l.day, "leap": l.leap})),
        }));
    }
    print_out(ctx.opts, &json!({"v": 1, "items": rows}), &text.join("\n"));
    Ok(())
}

fn lunar_cmd(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut args = args.to_vec();
    if let Some(md) = take_opt(&mut args, "--to-solar")? {
        let year = take_opt(&mut args, "--year")?
            .map(|y| {
                y.parse::<i32>()
                    .map_err(|_| CliError::usage("--year needs a number"))
            })
            .transpose()?
            .unwrap_or(today().y);
        let leap = take_flag(&mut args, "--leap");
        no_more(&args)?;
        let (m, d) = month_day(&md)?;
        let l = LunarDate {
            year,
            month: m,
            day: d,
            leap,
        };
        let s = lunar::to_solar(l).ok_or_else(|| {
            CliError::err(format!(
                "no such lunar date: {year} {}{m}.{d}",
                if leap { "leap " } else { "" }
            ))
        })?;
        print_out(
            ctx.opts,
            &json!({"solar": s.to_string(), "lunar": {"year": year, "month": m, "day": d, "leap": leap}}),
            &s.to_string(),
        );
        return Ok(());
    }
    let d = match args.first() {
        Some(s) => date_arg(s)?,
        None => today(),
    };
    if args.len() > 1 {
        return Err(CliError::usage(format!("unexpected '{}'", args[1])));
    }
    let l = lunar::to_lunar(d).ok_or_else(|| {
        CliError::err(format!(
            "outside the lunar table ({}–{})",
            lunar::MIN_YEAR,
            lunar::MAX_YEAR
        ))
    })?;
    let text = format!(
        "{}{}.{} (lunar {})",
        if l.leap { "leap " } else { "" },
        l.month,
        l.day,
        l.year
    );
    print_out(
        ctx.opts,
        &json!({"solar": d.to_string(), "lunar": {"year": l.year, "month": l.month, "day": l.day, "leap": l.leap}}),
        &text,
    );
    Ok(())
}

/// `03-15`, `3.15`, `3/15`.
fn month_day(s: &str) -> CliResult<(u8, u8)> {
    let parts: Vec<&str> = s.split(['-', '.', '/']).collect();
    match parts.as_slice() {
        [m, d] => {
            let m: u8 = m
                .trim()
                .parse()
                .map_err(|_| CliError::usage(format!("not a month-day: {s}")))?;
            let d: u8 = d
                .trim()
                .parse()
                .map_err(|_| CliError::usage(format!("not a month-day: {s}")))?;
            if (1..=12).contains(&m) && (1..=31).contains(&d) {
                Ok((m, d))
            } else {
                Err(CliError::usage(format!("not a month-day: {s}")))
            }
        }
        _ => Err(CliError::usage(format!("not a month-day (MM-DD): {s}"))),
    }
}

fn holidays(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let year = take_opt(&mut a, "--year")?
        .map(|y| {
            y.parse::<i32>()
                .map_err(|_| CliError::usage("--year needs a number"))
        })
        .transpose()?
        .unwrap_or(today().y);
    no_more(&a)?;
    let (h, err) = store::load_holidays(&ctx.paths);
    if let Some(e) = err {
        eprintln!("warning: holidays.json not read: {e}");
    }
    let list = h.in_year(year);
    let text: Vec<String> = list
        .iter()
        .map(|x| {
            format!(
                "{}  {}{}",
                x.date,
                if ctx.lang == "ko" {
                    &x.name_ko
                } else {
                    &x.name_en
                },
                if x.substitute {
                    if ctx.lang == "ko" {
                        " (대체)"
                    } else {
                        " (substitute)"
                    }
                } else {
                    ""
                }
            )
        })
        .collect();
    let rows: Vec<Value> = list.iter().map(|x| json!({"date": x.date.to_string(), "name_ko": x.name_ko, "name_en": x.name_en, "substitute": x.substitute})).collect();
    print_out(ctx.opts, &json!({"v": 1, "items": rows}), &text.join("\n"));
    Ok(())
}

// ---------------------------------------------------------------- alarms

fn load(ctx: &Ctx) -> CliResult<(store::Alarms, Holidays)> {
    let alarms = store::load_alarms(&ctx.paths).map_err(|e| match e {
        reminders::LoadError::Bad(f) => CliError::err(format!(
            "the alarms file was damaged; kept as {}",
            f.display()
        )),
        reminders::LoadError::Io(e) => CliError::err(e),
    })?;
    Ok((alarms, store::load_holidays(&ctx.paths).0))
}

fn save(ctx: &Ctx, alarms: &store::Alarms, h: &Holidays) -> CliResult<()> {
    store::save_alarms(&ctx.paths, alarms, h, now_ms())
        .map_err(|e| CliError::err(format!("cannot save: {e}")))?;
    // A running Clock sees the file change; this makes it immediate.
    if glasslet_shell::instance::running(&ctx.paths.state) {
        let _ = glasslet_shell::instance::send(&ctx.paths.state, &cmd::reload());
    }
    Ok(())
}

fn one<'a>(alarms: &'a store::Alarms, id: &str) -> CliResult<&'a Alarm> {
    let m = alarms.matching(id);
    match m.len() {
        0 => Err(CliError::err(format!("no alarm '{id}'"))),
        1 => Ok(m[0]),
        _ => Err(CliError::usage(format!(
            "'{id}' matches {} alarms; type more of the id",
            m.len()
        ))),
    }
}

fn alarm_json(a: &Alarm, h: &Holidays) -> Value {
    let next = if a.on {
        a.next_after(now_ms(), h).map(|x| x.0)
    } else {
        None
    };
    let mut v = a.to_item(next).to_json();
    v["next"] = next.map_or(Value::Null, |t| json!(reminders::rfc3339_local(t)));
    v
}

fn alarm_line(ctx: &Ctx, a: &Alarm, h: &Holidays) -> String {
    let next = if a.on {
        a.next_after(now_ms(), h)
            .map(|x| when_text(ctx, x.0, &a.tz))
    } else {
        None
    };
    format!(
        "{:<8} {} {} {:<20} {}{}",
        a.id,
        if a.on { "on " } else { "off" },
        a.time_text(),
        if a.label.is_empty() { "-" } else { &a.label },
        a.repeat_text(ctx.lang),
        next.map(|n| format!("  → {n}")).unwrap_or_default()
    )
}

fn alarm(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let Some(sub) = args.first() else {
        return Err(CliError::usage(
            "clock alarm ls|add|edit|on|off|rm|restore|skip|next|export|import",
        ));
    };
    let rest = &args[1..];
    match sub.as_str() {
        "ls" | "list" => alarm_ls(ctx, rest),
        "add" => alarm_add(ctx, rest, None),
        "edit" => {
            let id = rest
                .first()
                .ok_or_else(|| CliError::usage("clock alarm edit ID [options]"))?;
            alarm_add(ctx, &rest[1..], Some(id))
        }
        "on" | "off" | "rm" | "skip" => alarm_change(ctx, sub, rest),
        "restore" => alarm_restore(ctx, rest),
        "next" => alarm_next(ctx, rest),
        "export" => alarm_export(ctx, rest),
        "import" => alarm_import(ctx, rest),
        other => Err(CliError::usage(format!("unknown: clock alarm {other}"))),
    }
}

/// `on`, `off`, `rm` and `skip`: `sub` on every alarm named.
fn alarm_change(ctx: &Ctx, sub: &str, args: &[String]) -> CliResult<()> {
    if args.is_empty() {
        return Err(CliError::usage(format!("clock alarm {sub} ID...")));
    }
    let (mut alarms, h) = load(ctx)?;
    let mut ids = Vec::new();
    for q in args {
        ids.push(one(&alarms, q)?.id.clone());
    }
    match sub {
        "rm" => {
            let gone: Vec<Alarm> = alarms
                .list
                .iter()
                .filter(|a| ids.contains(&a.id))
                .cloned()
                .collect();
            store::trash(&ctx.paths, &gone, now_ms()).map_err(|e| CliError::err(e.to_string()))?;
            alarms.list.retain(|a| !ids.contains(&a.id));
        }
        "skip" => {
            for id in &ids {
                if let Some(a) = alarms.get_mut(id) {
                    a.skip_next = if a.skip_next.is_some() {
                        None
                    } else {
                        let mut probe = a.clone();
                        probe.skip_next = None;
                        probe.next_after(now_ms(), &h).map(|x| x.1)
                    };
                }
            }
        }
        _ => {
            for id in &ids {
                if let Some(a) = alarms.get_mut(id) {
                    a.switch(sub == "on", glasslet_shell::time::now_ms());
                }
            }
        }
    }
    save(ctx, &alarms, &h)?;
    let rows: Vec<Value> = ids
        .iter()
        .map(|id| json!({"id": id, "done": sub}))
        .collect();
    let text = match sub {
        "rm" => format!(
            "{} alarm(s) to the trash (restore with `clock alarm restore ID`)",
            ids.len()
        ),
        "skip" => ids
            .iter()
            .filter_map(|id| alarms.get(id))
            .map(|a| match a.skip_next {
                Some(d) => format!("{}: skips {d}", a.id),
                None => format!("{}: no skip", a.id),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => format!("{} alarm(s) {sub}", ids.len()),
    };
    print_out(ctx.opts, &json!({"v": 1, "items": rows}), &text);
    Ok(())
}

fn alarm_restore(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    if args.is_empty() {
        return Err(CliError::usage("clock alarm restore ID..."));
    }
    let (mut alarms, h) = load(ctx)?;
    let back =
        store::untrash(&ctx.paths, args, now_ms()).map_err(|e| CliError::err(e.to_string()))?;
    if back.is_empty() {
        return Err(CliError::err("nothing like that in the trash"));
    }
    let ids: Vec<String> = back.iter().map(|a| a.id.clone()).collect();
    alarms.list.extend(back);
    save(ctx, &alarms, &h)?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": ids}),
        &format!("restored: {}", ids.join(", ")),
    );
    Ok(())
}

fn alarm_next(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let n: usize = take_opt(&mut a, "--count")?
        .map(|c| {
            c.parse()
                .map_err(|_| CliError::usage("--count needs a number"))
        })
        .transpose()?
        .unwrap_or(5);
    let (alarms, h) = load(ctx)?;
    let list: Vec<&Alarm> = match a.first() {
        Some(q) => vec![one(&alarms, q)?],
        None => alarms.list.iter().filter(|x| x.on).collect(),
    };
    let mut all: Vec<(i64, &Alarm)> = list
        .iter()
        .flat_map(|al| {
            al.upcoming(now_ms(), n, &h)
                .into_iter()
                .map(move |(t, _)| (t, *al))
        })
        .collect();
    all.sort_by_key(|x| x.0);
    all.truncate(n);
    let rows: Vec<Value> = all
        .iter()
        .map(|(t, al)| json!({"id": al.id, "at": reminders::rfc3339_local(*t), "label": al.label}))
        .collect();
    let text: Vec<String> = all
        .iter()
        .map(|(t, al)| format!("{}  {} {}", when_text(ctx, *t, &al.tz), al.id, al.label))
        .collect();
    print_out(ctx.opts, &json!({"v": 1, "items": rows}), &text.join("\n"));
    Ok(())
}

fn alarm_export(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    if take_flag(&mut a, "--ics") {
        return Err(CliError::err(
            ".ics export comes in the second step (CLOCK-DESIGN §12); use JSON for now",
        ));
    }
    no_more(&a)?;
    let (alarms, h) = load(ctx)?;
    let items: Vec<reminders::Item> = alarms
        .list
        .iter()
        .map(|al| al.to_item(al.next_after(now_ms(), &h).map(|x| x.0)))
        .collect();
    print!("{}", reminders::to_text(&items));
    Ok(())
}

fn alarm_import(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let f = args
        .first()
        .ok_or_else(|| CliError::usage("clock alarm import FILE.json"))?;
    if std::path::Path::new(f).extension() == Some("ics".as_ref()) {
        return Err(CliError::err(
            ".ics import comes in the second step (CLOCK-DESIGN §12)",
        ));
    }
    let text = std::fs::read_to_string(f).map_err(|e| CliError::err(format!("{f}: {e}")))?;
    let items = reminders::parse(&text).map_err(|e| CliError::err(format!("{f}: {e}")))?;
    let (mut alarms, h) = load(ctx)?;
    let mut n = 0;
    for it in items {
        let Some(mut al) = Alarm::from_item(&it) else {
            continue;
        };
        if alarms.get(&al.id).is_some() {
            al.id = glasslet_clock_core::alarm::new_id(now_ms(), &|s| alarms.get(s).is_some());
        }
        alarms.list.push(al);
        n += 1;
    }
    save(ctx, &alarms, &h)?;
    print_out(
        ctx.opts,
        &json!({"imported": n}),
        &format!("{n} alarm(s) imported"),
    );
    Ok(())
}

fn alarm_ls(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let only_on = take_flag(&mut a, "--on");
    let only_off = take_flag(&mut a, "--off");
    let _all = take_flag(&mut a, "--all");
    let today_only = take_flag(&mut a, "--today");
    let week = take_flag(&mut a, "--week");
    let sort = take_opt(&mut a, "--sort")?.unwrap_or_else(|| "next".into());
    let search = take_opt(&mut a, "--search")?;
    no_more(&a)?;
    let (alarms, h) = load(ctx)?;
    let now = now_ms();
    let today = today();
    let mut list: Vec<(Option<i64>, &Alarm)> = alarms
        .list
        .iter()
        .filter(|x| if x.on { !only_off } else { !only_on })
        .map(|x| {
            (
                if x.on {
                    x.next_after(now, &h).map(|n| n.0)
                } else {
                    None
                },
                x,
            )
        })
        .filter(|(n, _)| {
            let days = n.map(|t| zone::parts(t, &zone::zone("")).date.days() - today.days());
            (!today_only || days == Some(0)) && (!week || days.is_some_and(|d| d < 7))
        })
        .filter(|(_, x)| {
            search.as_ref().is_none_or(|q| {
                glasslet_memo_core::search::find(
                    &format!("{} {} {}", x.time_text(), x.label, x.repeat_text(ctx.lang)),
                    q,
                )
                .is_some()
            })
        })
        .collect();
    match sort.as_str() {
        "time" => list.sort_by_key(|(_, x)| (x.hour, x.minute)),
        "next" => list.sort_by_key(|(n, x)| (n.is_none(), n.unwrap_or(0), x.hour, x.minute)),
        s => return Err(CliError::usage(format!("--sort next|time, not {s}"))),
    }
    let rows: Vec<Value> = list.iter().map(|(_, x)| alarm_json(x, &h)).collect();
    let text: Vec<String> = list.iter().map(|(_, x)| alarm_line(ctx, x, &h)).collect();
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": rows}),
        &if text.is_empty() {
            "no alarms".into()
        } else {
            text.join("\n")
        },
    );
    Ok(())
}

/// The repeat options of `alarm add` and `alarm edit`, as typed.
struct Repeat {
    days: Option<String>,
    date: Option<String>,
    every: Option<String>,
    monthly: Option<String>,
    yearly: Option<String>,
    lunar: Option<String>,
    leap: Option<String>,
    rrule: Option<String>,
    until: Option<String>,
    count: Option<String>,
}

impl Repeat {
    /// Taken out of `args`, which must then be empty.
    fn take(args: &mut Vec<String>) -> CliResult<Self> {
        let repeat = Self {
            days: take_opt(args, "--days")?,
            date: take_opt(args, "--date")?,
            every: take_opt(args, "--every")?,
            monthly: take_opt(args, "--monthly")?,
            yearly: take_opt(args, "--yearly")?,
            lunar: take_opt(args, "--lunar")?,
            leap: take_opt(args, "--leap")?,
            rrule: take_opt(args, "--rrule")?,
            until: take_opt(args, "--until")?,
            count: take_opt(args, "--count")?,
        };
        no_more(args)?;
        let kinds = [
            repeat.days.is_some() && repeat.every.is_none(),
            repeat.date.is_some(),
            repeat.every.is_some(),
            repeat.monthly.is_some(),
            repeat.yearly.is_some(),
            repeat.lunar.is_some(),
            repeat.rrule.is_some(),
        ]
        .iter()
        .filter(|x| **x)
        .count();
        if kinds > 1 {
            return Err(CliError::usage(
                "one repeat kind at a time (--days, --date, --every, --monthly, --yearly, --lunar, --rrule)",
            ));
        }
        Ok(repeat)
    }

    /// The alarm's rule and start as asked (at most one kind, see `take`);
    /// none given leaves them.
    fn apply(&self, al: &mut Alarm) -> CliResult<()> {
        let week_days = self
            .days
            .as_ref()
            .map(|d| parse::days(d).ok_or_else(|| CliError::usage(format!("--days: {d}"))))
            .transpose()?;
        let rule = if let Some(e) = &self.every {
            Some(every_rule(e, week_days.as_deref())?)
        } else if let Some(days) = &week_days {
            Some(if days.len() == 7 {
                Rule::daily()
            } else {
                Rule::weekly(days)
            })
        } else if let Some(m) = &self.monthly {
            Some(monthly_rule(m)?)
        } else if let Some(y) = &self.yearly {
            let (m, d) = month_day(y)?;
            let mut r = Rule::daily();
            r.freq = Freq::Yearly;
            r.by_month = vec![m];
            r.by_month_day = vec![to_int::<i8>(d)];
            Some(r)
        } else if let Some(l) = &self.lunar {
            Some(lunar_rule(l, self.leap.as_deref())?)
        } else if let Some(rr) = &self.rrule {
            Some(Rule::parse(rr).map_err(|e| CliError::usage(format!("--rrule: {e}")))?)
        } else {
            None
        };
        if let Some(d) = &self.date {
            al.start = date_arg(d)?;
            al.rule = None;
        } else if rule.is_some() {
            // A new rule starts today (a one-time --date keeps its date).
            al.start = today();
            al.rule = rule;
        }
        if self.until.is_some() || self.count.is_some() {
            let Some(r) = al.rule.as_mut() else {
                return Err(CliError::usage("--until/--count need a repeat"));
            };
            r.until = self.until.as_deref().map(date_arg).transpose()?;
            r.count = self
                .count
                .as_ref()
                .map(|c| {
                    c.parse::<u32>()
                        .map_err(|_| CliError::usage("--count needs a number"))
                })
                .transpose()?;
        }
        Ok(())
    }
}

/// `--every 2w|3d`, on `week_days` when given.
fn every_rule(e: &str, week_days: Option<&[u8]>) -> CliResult<Rule> {
    let (weeks, n) =
        parse::every(e).ok_or_else(|| CliError::usage(format!("--every 2w|3d, not {e}")))?;
    let mut r = if weeks {
        Rule::weekly(week_days.unwrap_or(&[today().weekday()]))
    } else {
        Rule::daily()
    };
    r.interval = n;
    Ok(r)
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
            return Err(CliError::usage("--monthly 1..31 or last"));
        }
        r.by_month_day = vec![d];
    } else {
        let mut it = ml.split_whitespace();
        let (Some(n), Some(w)) = (it.next(), it.next()) else {
            return Err(CliError::usage("--monthly \"3rd tue\" or \"last fri\""));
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
        let w =
            parse::weekday(w).ok_or_else(|| CliError::usage(format!("--monthly: weekday? {w}")))?;
        r.by_day = vec![(n, w)];
    }
    Ok(r)
}

/// `--lunar 03-15` (yearly) or `15` (monthly).
fn lunar_rule(l: &str, leap: Option<&str>) -> CliResult<Rule> {
    let leap = match leap {
        None | Some("normal") => LeapMode::Normal,
        Some("both") => LeapMode::Both,
        Some(x) => return Err(CliError::usage(format!("--leap normal|both, not {x}"))),
    };
    let mut r = Rule::daily();
    if l.contains(['-', '.', '/']) {
        let (m, d) = month_day(l)?;
        r.freq = Freq::Yearly;
        r.lunar = Some(LunarRule {
            month: Some(m),
            day: d,
            leap,
        });
    } else {
        let d: u8 = l
            .parse()
            .map_err(|_| CliError::usage("--lunar MM-DD (yearly) or DD (monthly)"))?;
        r.freq = Freq::Monthly;
        r.lunar = Some(LunarRule {
            month: None,
            day: d.clamp(1, 30),
            leap,
        });
    }
    Ok(r)
}

/// `alarm add TIME`: a new alarm at the time that `args` starts with.
fn new_alarm(args: &mut Vec<String>, alarms: &store::Alarms) -> CliResult<Alarm> {
    let t = args
        .first()
        .filter(|x| !x.starts_with("--"))
        .cloned()
        .ok_or_else(|| CliError::usage("clock alarm add TIME [options]"))?;
    args.remove(0);
    let (hh, mm) = parse::time(&t).ok_or_else(|| CliError::usage(format!("not a time: {t}")))?;
    let mut al = Alarm::new(
        glasslet_clock_core::alarm::new_id(now_ms(), &|s| alarms.get(s).is_some()),
        hh,
        mm,
        today(),
    );
    al.created = now_ms();
    Ok(al)
}

/// The options that are not about the repeat.
fn alarm_options(args: &mut Vec<String>, al: &mut Alarm) -> CliResult<()> {
    if let Some(l) = take_opt(args, "--label")? {
        al.label = l;
    }
    if let Some(z) = take_opt(args, "--tz")? {
        if !z.is_empty() && !zone::valid(&z) {
            return Err(CliError::usage(format!("unknown time zone: {z}")));
        }
        al.tz = z;
    }
    if let Some(s) = take_opt(args, "--sound")? {
        if !SOUNDS.contains(&s.as_str()) {
            return Err(CliError::usage(format!("--sound {}", SOUNDS.join("|"))));
        }
        al.sound = s;
    }
    if let Some(s) = take_opt(args, "--snooze")? {
        al.snooze = s
            .parse()
            .map_err(|_| CliError::usage("--snooze needs minutes"))?;
    }
    if let Some(m) = take_opt(args, "--memo")? {
        let o = reminders::Open {
            app: "memo".into(),
            id: m.clone(),
        };
        if !m.is_empty() && !reminders::valid_open(&o) {
            return Err(CliError::usage(
                "--memo: a path inside Memo's folder, like work/plan.md",
            ));
        }
        al.memo = (!m.is_empty()).then_some(m);
    }
    if take_flag(args, "--off") {
        al.on = false;
    }
    if take_flag(args, "--on") {
        al.switch(true, glasslet_shell::time::now_ms());
    }
    if take_flag(args, "--skip-holidays") {
        al.skip_holidays = true;
    }
    if take_flag(args, "--no-skip-holidays") {
        al.skip_holidays = false;
    }
    Ok(())
}

/// `add` and `edit`: the options make (or change) an alarm.
fn alarm_add(ctx: &Ctx, args: &[String], edit: Option<&String>) -> CliResult<()> {
    let mut args = args.to_vec();
    let (mut alarms, h) = load(ctx)?;
    let dry = take_flag(&mut args, "--dry-run");
    let mut al = match edit {
        Some(id) => one(&alarms, id)?.clone(),
        None => new_alarm(&mut args, &alarms)?,
    };
    if edit.is_some()
        && let Some(t) = take_opt(&mut args, "--time")?
    {
        let (hh, mm) =
            parse::time(&t).ok_or_else(|| CliError::usage(format!("not a time: {t}")))?;
        al.hour = hh;
        al.minute = mm;
    }
    alarm_options(&mut args, &mut al)?;
    let repeat = Repeat::take(&mut args)?;
    repeat.apply(&mut al)?;
    // A one-time alarm whose time passed today rings tomorrow.
    if al.rule.is_none()
        && repeat.date.is_none()
        && edit.is_none()
        && al.next_after(now_ms(), &h).is_none()
    {
        al.start = today().add_days(1);
    }
    let next = if al.on {
        al.next_after(now_ms(), &h)
    } else {
        None
    };
    let mut v = alarm_json(&al, &h);
    v["dry_run"] = json!(dry);
    let mut text = alarm_line(ctx, &al, &h);
    if next.is_none() && al.on {
        text.push_str("\nwarning: it would never ring");
    }
    if !dry {
        match alarms.get_mut(&al.id) {
            Some(x) => *x = al.clone(),
            None => alarms.list.push(al.clone()),
        }
        save(ctx, &alarms, &h)?;
        if !glasslet_shell::instance::running(&ctx.paths.state) {
            eprintln!(
                "warning: Glasslet Clock is not running, so it will not ring until it starts"
            );
        }
    }
    print_out(ctx.opts, &v, &text);
    Ok(())
}

fn remind(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let at = take_opt(&mut a, "--at")?;
    let inn = take_opt(&mut a, "--in")?;
    let memo = take_opt(&mut a, "--memo")?;
    let text = a
        .first()
        .cloned()
        .ok_or_else(|| CliError::usage("clock remind \"TEXT\" --at 21:00 | --in 30m"))?;
    a.remove(0);
    no_more(&a)?;
    let (mut alarms, h) = load(ctx)?;
    let tz = zone::zone("");
    let (date, hh, mm) = match (at, inn) {
        (Some(t), None) => {
            let (hh, mm) =
                parse::time(&t).ok_or_else(|| CliError::usage(format!("not a time: {t}")))?;
            let d = today();
            let d = if zone::instant(d, hh, mm, &tz).is_some_and(|x| x > now_ms()) {
                d
            } else {
                d.add_days(1)
            };
            (d, hh, mm)
        }
        (None, Some(dur)) => {
            let ms = parse::duration(&dur)
                .ok_or_else(|| CliError::usage(format!("not a length: {dur}")))?;
            // To the minute: an alarm is a time of day.
            let p = zone::parts(now_ms() + ms + 59_999, &tz);
            (p.date, p.h, p.m)
        }
        _ => return Err(CliError::usage("give one of --at TIME or --in LENGTH")),
    };
    let mut al = Alarm::new(
        glasslet_clock_core::alarm::new_id(now_ms(), &|s| alarms.get(s).is_some()),
        hh,
        mm,
        date,
    );
    al.label = text;
    al.created = now_ms();
    al.memo = memo.filter(|m| !m.is_empty());
    alarms.list.push(al.clone());
    save(ctx, &alarms, &h)?;
    if !glasslet_shell::instance::running(&ctx.paths.state) {
        eprintln!("warning: Glasslet Clock is not running, so it will not ring until it starts");
    }
    print_out(ctx.opts, &alarm_json(&al, &h), &alarm_line(ctx, &al, &h));
    Ok(())
}

fn reminders_cmd(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    if a.first().is_some_and(|x| x == "ls" || x == "list") {
        a.remove(0);
    }
    let source = take_opt(&mut a, "--source")?;
    let upcoming = take_opt(&mut a, "--upcoming")?
        .map(|d| {
            parse::duration(&d).ok_or_else(|| CliError::usage(format!("--upcoming 24h, not {d}")))
        })
        .transpose()?;
    no_more(&a)?;
    let now = now_ms();
    let (alarms, h) = load(ctx)?;
    let mut rows: Vec<(i64, String, String, String)> = Vec::new();
    for al in alarms.list.iter().filter(|x| x.on) {
        if let Some((t, _)) = al.next_after(now, &h) {
            rows.push((t, "clock".into(), al.id.clone(), al.label.clone()));
        }
    }
    let (others, bad) = store::others(&ctx.paths);
    for b in bad {
        eprintln!("warning: a reminders file was damaged; kept as {b}");
    }
    for o in &others {
        if let Some(t) = store::other_next(o, now) {
            rows.push((t, o.source.clone(), o.item.id.clone(), o.item.title.clone()));
        }
    }
    rows.retain(|r| {
        source.as_ref().is_none_or(|s| &r.1 == s) && upcoming.is_none_or(|u| r.0 <= now + u)
    });
    rows.sort_by_key(|r| r.0);
    let json_rows: Vec<Value> = rows.iter().map(|(t, s, id, title)| json!({"at": reminders::rfc3339_local(*t), "source": s, "id": id, "title": title})).collect();
    let text: Vec<String> = rows
        .iter()
        .map(|(t, s, id, title)| format!("{}  {s:<5} {title} ({id})", when_text(ctx, *t, "")))
        .collect();
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": json_rows}),
        &if text.is_empty() {
            "nothing coming".into()
        } else {
            text.join("\n")
        },
    );
    Ok(())
}

fn history(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let since = take_opt(&mut a, "--since")?.unwrap_or_else(|| "7d".into());
    no_more(&a)?;
    let ms = match since.strip_suffix('d') {
        Some(n) => {
            n.parse::<i64>()
                .map_err(|_| CliError::usage("--since 7d"))?
                * 86_400_000
        }
        None => parse::duration(&since).ok_or_else(|| CliError::usage("--since 7d | 12h"))?,
    };
    let rows = store::history(&ctx.paths, now_ms() - ms);
    let text: Vec<String> = rows
        .iter()
        .map(|v| {
            let t = v.get("t").and_then(Value::as_i64).unwrap_or(0);
            format!(
                "{}  {:<12} {}",
                glasslet_shell::time::datetime(t).get(..16).unwrap_or(""),
                v.get("ev").and_then(Value::as_str).unwrap_or(""),
                v.get("title").and_then(Value::as_str).unwrap_or("")
            )
        })
        .collect();
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": rows}),
        &if text.is_empty() {
            "nothing in that time".into()
        } else {
            text.join("\n")
        },
    );
    Ok(())
}

// ---------------------------------------------------------------- the running Clock

fn need_running(ctx: &Ctx, start_app: bool) -> CliResult<()> {
    if glasslet_shell::instance::running(&ctx.paths.state) {
        return Ok(());
    }
    if start_app {
        reminders::app_command("clock")
            .arg("--background")
            .spawn()
            .map_err(|e| CliError::err(format!("cannot start Glasslet Clock: {e}")))?;
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            if glasslet_shell::instance::running(&ctx.paths.state) {
                return Ok(());
            }
        }
    }
    Err(CliError {
        code: EXIT_NOT_RUNNING,
        message: "Glasslet Clock is not running (start it, or add --start-app)".into(),
    })
}

/// Send a command and wait (up to 2 s) for Clock to write a state where
/// `done` holds. A running timer makes Clock write its state on its own, so a
/// changed file alone may still be the state from before the command.
fn send_and_wait(ctx: &Ctx, text: &str, done: impl Fn(&State) -> bool) -> CliResult<State> {
    let f = ctx.paths.state_file();
    let mut before = glasslet_shell::paths::mtime(&f);
    glasslet_shell::instance::send(&ctx.paths.state, text)
        .map_err(|e| CliError::err(e.to_string()))?;
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        let now = glasslet_shell::paths::mtime(&f);
        if now != before {
            before = now;
            let s = State::load(&ctx.paths);
            if done(&s) {
                return Ok(s);
            }
        }
    }
    Ok(State::load(&ctx.paths))
}

/// One timer's JSON, to see whether a command changed it.
fn timer_of(s: &State, id: &str) -> Option<Value> {
    s.timers
        .iter()
        .find(|t| t.id == id)
        .map(glasslet_clock_core::timers::Timer::to_json)
}

/// One stopwatch's JSON, to see whether a command changed it.
fn stopwatch_of(s: &State, id: &str) -> Option<Value> {
    s.stopwatches
        .iter()
        .find(|w| w.id == id)
        .map(glasslet_clock_core::timers::Stopwatch::to_json)
}

/// A running Clock's steady clock is its wall clock at start; this is close.
fn timer_json(t: &glasslet_clock_core::timers::Timer) -> Value {
    let mut v = t.to_json();
    v["remaining_ms"] = json!(t.remaining(now_ms()));
    v
}

fn timer_line(t: &glasslet_clock_core::timers::Timer) -> String {
    let state = if t.running() {
        "running"
    } else if t.done_at.is_some() {
        "done"
    } else if t.remain == t.dur {
        "stopped"
    } else {
        "paused"
    };
    format!(
        "{:<8} {:<8} {:>9} / {:<9} {}{}",
        t.id,
        state,
        fmt::hms(t.remaining(now_ms())),
        fmt::hms(t.dur),
        t.label,
        if t.repeat { " (repeats)" } else { "" }
    )
}

fn find_id<'a>(ids: impl Iterator<Item = &'a String>, q: &str) -> CliResult<String> {
    let all: Vec<&String> = ids.collect();
    if let Some(x) = all.iter().find(|x| x.as_str() == q) {
        return Ok((*x).clone());
    }
    let m: Vec<&&String> = all.iter().filter(|x| x.starts_with(q)).collect();
    match m.len() {
        1 => Ok((*m[0]).clone()),
        0 => Err(CliError::err(format!("no such id '{q}'"))),
        n => Err(CliError::usage(format!(
            "'{q}' matches {n}; type more of the id"
        ))),
    }
}

fn timer(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let Some(sub) = args.first() else {
        return Err(CliError::usage(
            "clock timer start|ls|pause|resume|stop|reset|add-time",
        ));
    };
    let rest = &args[1..];
    match sub.as_str() {
        "ls" | "list" => timer_ls(ctx, rest),
        "start" => timer_start(ctx, rest),
        "pause" | "resume" | "stop" | "reset" | "rm" | "remove" | "delete" | "add-time" => {
            timer_change(ctx, sub, rest)
        }
        other => Err(CliError::usage(format!("unknown: clock timer {other}"))),
    }
}

fn timer_ls(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    no_more(args)?;
    let s = State::load(&ctx.paths);
    let rows: Vec<Value> = s.timers.iter().map(timer_json).collect();
    let text: Vec<String> = s.timers.iter().map(timer_line).collect();
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": rows}),
        &if text.is_empty() {
            "no timers".into()
        } else {
            text.join("\n")
        },
    );
    Ok(())
}

fn timer_start(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let label = take_opt(&mut a, "--label")?.unwrap_or_default();
    let repeat = take_flag(&mut a, "--repeat");
    let start_app = take_flag(&mut a, "--start-app");
    let link = take_opt(&mut a, "--link")?;
    let dur = a
        .first()
        .cloned()
        .ok_or_else(|| CliError::usage("clock timer start 25m"))?;
    a.remove(0);
    no_more(&a)?;
    let ms =
        parse::duration(&dur).ok_or_else(|| CliError::usage(format!("not a length: {dur}")))?;
    let link = link
        .map(|l| {
            let (app, id) = l
                .split_once(':')
                .ok_or_else(|| CliError::usage("--link app:ID"))?;
            let o = reminders::Open {
                app: app.into(),
                id: id.into(),
            };
            if reminders::valid_open(&o) {
                Ok((o.app, o.id))
            } else {
                Err(CliError::usage("--link: memo|day|todo:ID"))
            }
        })
        .transpose()?;
    need_running(ctx, start_app)?;
    let before: Vec<String> = State::load(&ctx.paths)
        .timers
        .into_iter()
        .map(|t| t.id)
        .collect();
    let s = send_and_wait(
        ctx,
        &cmd::timer_start(
            ms,
            &label,
            repeat,
            link.as_ref().map(|(a, b)| (a.as_str(), b.as_str())),
        ),
        |s| s.timers.iter().any(|t| !before.contains(&t.id)),
    )?;
    let new = s.timers.iter().find(|t| !before.contains(&t.id));
    match new {
        Some(t) => print_out(ctx.opts, &timer_json(t), &timer_line(t)),
        None => print_out(ctx.opts, &json!({"sent": true}), "sent to Glasslet Clock"),
    }
    Ok(())
}

/// `sub` on the timer that `args` names.
fn timer_change(ctx: &Ctx, sub: &str, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let q = a
        .first()
        .cloned()
        .ok_or_else(|| CliError::usage(format!("clock timer {sub} ID")))?;
    a.remove(0);
    let add = if sub == "add-time" {
        let v = a.first().cloned().unwrap_or_else(|| "+1m".into());
        if !a.is_empty() {
            a.remove(0);
        }
        Some(
            parse::duration(v.trim_start_matches('+'))
                .ok_or_else(|| CliError::usage(format!("not a length: {v}")))?,
        )
    } else {
        None
    };
    no_more(&a)?;
    need_running(ctx, false)?;
    let s = State::load(&ctx.paths);
    let id = find_id(s.timers.iter().map(|t| &t.id), &q)?;
    let text = if let Some(ms) = add {
        cmd::timer_add(&id, ms)
    } else {
        let verb = match sub {
            "remove" | "delete" => "rm",
            s => s,
        };
        cmd::on(&format!("timer.{verb}"), &id)
    };
    let old = timer_of(&s, &id);
    let s = send_and_wait(ctx, &text, |s| timer_of(s, &id) != old)?;
    match s.timers.iter().find(|t| t.id == id) {
        Some(t) => print_out(ctx.opts, &timer_json(t), &timer_line(t)),
        None => print_out(
            ctx.opts,
            &json!({"id": id, "removed": true}),
            &format!("{id} removed"),
        ),
    }
    Ok(())
}

fn stopwatch(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    let Some(sub) = args.first() else {
        return Err(CliError::usage(
            "clock stopwatch start|ls|lap|stop|resume|reset|rm",
        ));
    };
    let mut a = args[1..].to_vec();
    let line = |w: &glasslet_clock_core::timers::Stopwatch| {
        format!(
            "{:<8} {:<8} {} {}{}",
            w.id,
            if w.running() { "running" } else { "stopped" },
            fmt::stopwatch(w.elapsed(now_ms())),
            w.label,
            if w.laps.is_empty() {
                String::new()
            } else {
                format!(" ({} laps)", w.laps.len())
            }
        )
    };
    match sub.as_str() {
        "ls" | "list" => {
            let laps = take_flag(&mut a, "--laps");
            let csv = take_flag(&mut a, "--csv");
            no_more(&a)?;
            let s = State::load(&ctx.paths);
            let rows: Vec<Value> = s
                .stopwatches
                .iter()
                .map(|w| {
                    let mut v = w.to_json();
                    v["elapsed_ms"] = json!(w.elapsed(now_ms()));
                    v
                })
                .collect();
            let mut text = Vec::new();
            for w in &s.stopwatches {
                text.push(line(w));
                if laps || csv {
                    text.push(w.laps_tsv(csv).trim_end().to_string());
                }
            }
            print_out(
                ctx.opts,
                &json!({"v": 1, "items": rows}),
                &if text.is_empty() {
                    "no stopwatches".into()
                } else {
                    text.join("\n")
                },
            );
            Ok(())
        }
        "start" => {
            let label = take_opt(&mut a, "--label")?.unwrap_or_default();
            let start_app = take_flag(&mut a, "--start-app");
            no_more(&a)?;
            need_running(ctx, start_app)?;
            let before: Vec<String> = State::load(&ctx.paths)
                .stopwatches
                .into_iter()
                .map(|w| w.id)
                .collect();
            let s = send_and_wait(ctx, &cmd::sw_start(&label), |s| {
                s.stopwatches.iter().any(|w| !before.contains(&w.id))
            })?;
            match s.stopwatches.iter().find(|w| !before.contains(&w.id)) {
                Some(w) => print_out(ctx.opts, &w.to_json(), &line(w)),
                None => print_out(ctx.opts, &json!({"sent": true}), "sent to Glasslet Clock"),
            }
            Ok(())
        }
        "lap" | "stop" | "resume" | "reset" | "rm" => {
            let q = a
                .first()
                .cloned()
                .ok_or_else(|| CliError::usage(format!("clock stopwatch {sub} ID")))?;
            a.remove(0);
            no_more(&a)?;
            need_running(ctx, false)?;
            let s = State::load(&ctx.paths);
            let id = find_id(s.stopwatches.iter().map(|w| &w.id), &q)?;
            let old = stopwatch_of(&s, &id);
            let s = send_and_wait(ctx, &cmd::on(&format!("sw.{sub}"), &id), |s| {
                stopwatch_of(s, &id) != old
            })?;
            match s.stopwatches.iter().find(|w| w.id == id) {
                Some(w) => print_out(ctx.opts, &w.to_json(), &line(w)),
                None => print_out(
                    ctx.opts,
                    &json!({"id": id, "removed": true}),
                    &format!("{id} removed"),
                ),
            }
            Ok(())
        }
        other => Err(CliError::usage(format!("unknown: clock stopwatch {other}"))),
    }
}

/// `snooze-all 1h`: every alarm quiet that long; `resume-all`: back on.
fn quiet(ctx: &Ctx, dur: Option<&str>) -> CliResult<()> {
    let until = dur
        .map(|d| parse::duration(d).ok_or_else(|| CliError::usage(format!("not a length: {d}"))))
        .transpose()?
        .map(|ms| now_ms() + ms);
    if glasslet_shell::instance::running(&ctx.paths.state) {
        send_and_wait(ctx, &cmd::quiet(until), |s| s.quiet_until == until)?;
    } else {
        let mut s = State::load(&ctx.paths);
        s.quiet_until = until;
        s.save(&ctx.paths)
            .map_err(|e| CliError::err(e.to_string()))?;
    }
    let text = match until {
        Some(u) => format!("all alarms quiet until {}", when_text(ctx, u, "")),
        None => "alarms ring again".into(),
    };
    print_out(ctx.opts, &json!({"quiet_until": until}), &text);
    Ok(())
}

/// Show or set the face. A running Clock picks the change up from
/// settings.json (SUITE-SYNC-DESIGN §6).
fn face(ctx: &Ctx, args: &[String]) -> CliResult<()> {
    use glasslet_clock_core::settings::{FACES, Settings, face_named};
    let mut s = Settings::load(&ctx.paths);
    if let Some(word) = args.first() {
        let to = match word.as_str() {
            "next" => {
                let i = FACES.iter().position(|f| *f == s.face).unwrap_or(0);
                FACES[(i + 1) % FACES.len()]
            }
            w => face_named(w).ok_or_else(|| {
                CliError::usage(format!("not a face: {w} (analog, flip or next)"))
            })?,
        };
        if args.len() > 1 {
            return Err(CliError::usage("clock face takes one word"));
        }
        s.face = to.into();
        s.save(&ctx.paths)
            .map_err(|e| CliError::err(e.to_string()))?;
    }
    print_out(ctx.opts, &json!({"face": s.face}), &s.face);
    Ok(())
}

fn doctor(ctx: &Ctx) {
    let running = glasslet_shell::instance::running(&ctx.paths.state);
    let player = ["pw-play", "paplay", "aplay"]
        .iter()
        .find(|p| {
            std::process::Command::new(p)
                .arg("--version")
                .output()
                .is_ok()
        })
        .copied();
    let (others, bad) = store::others(&ctx.paths);
    let alarms = store::load_alarms(&ctx.paths);
    let v = json!({
        "running": running,
        "config": ctx.paths.config.display().to_string(),
        "reminders": ctx.paths.reminders.display().to_string(),
        "state": ctx.paths.state.display().to_string(),
        "alarms": alarms.as_ref().map(|a| a.list.len()).ok(),
        "alarms_file_ok": alarms.is_ok(),
        "other_reminders": others.len(),
        "damaged_files": bad,
        "time_zone": zone::system_name(),
        "sound_player": player,
        "lunar_range": format!("{}–{}", lunar::MIN_YEAR, lunar::MAX_YEAR),
    });
    let text = format!(
        "Clock running:   {}\nconfig:          {}\nreminders:       {}\nstate:           {}\nalarms:          {}\nother reminders: {}\ntime zone:       {}\nsound player:    {}\nlunar table:     {}–{}",
        if running {
            "yes"
        } else {
            "no (alarms will not ring)"
        },
        ctx.paths.config.display(),
        ctx.paths.reminders.display(),
        ctx.paths.state.display(),
        alarms
            .as_ref()
            .map_or_else(|_| "file damaged".into(), |a| a.list.len().to_string()),
        others.len(),
        zone::system_name(),
        player.unwrap_or("none found (pw-play, paplay, aplay)"),
        lunar::MIN_YEAR,
        lunar::MAX_YEAR
    );
    print_out(ctx.opts, &v, &text);
}
