//! `glasslet-cli todo sync …` (TODO-SYNC-DESIGN §14): Todo's part of the
//! Suite's Google Drive sync, alone. Signing in is `glasslet-cli sync google`.

use glasslet_drive::Paths;
use glasslet_todo_sync::gtasks::service as gtasks;
use glasslet_todo_sync::service;
use serde_json::json;

use crate::cli::{CliError, CliResult, GlobalOpts, print_out};
use crate::day::{no_more, take_flag, take_opt};

pub const HELP: &str = "\
glasslet-cli todo sync [now] [--allow-deletes] [--join-account]   sync tasks with Google Drive now
glasslet-cli todo sync status      on/off, account, last sync, documents, frozen, kept aside
glasslet-cli todo sync on|off      tasks in the Suite's Drive sync (sign in: glasslet-cli sync google)
glasslet-cli todo sync backups     copies kept before a sync changed a file
glasslet-cli todo sync tasks on [--list ID]... | off
                                   also show tasks in Google Tasks (two-way; tags, stars, repeat
                                   rules, reminders and due times stay here). `on` asks Google for
                                   Tasks access in the browser when the sign-in has none yet.
                                   Google's lists, tasks, subtasks and order come too (a Glasslet
                                   list of the same name is joined with its Google list).
glasslet-cli todo sync tasks import
                                   sync now and tell which Google lists were taken (every sync does)
--allow-deletes: go on past a safety stop. --join-account: this PC's tasks were synced with
another Google account; join them with this one.
Exit codes: 0 ok, 1 error or stopped (--json: \"blocked\"), 2 usage.";

fn paths(opts: &GlobalOpts) -> CliResult<Paths> {
    match &opts.config_dir {
        Some(c) => Ok(Paths::under(c.clone())),
        None => Paths::default_places().ok_or_else(|| CliError::err("no home folder")),
    }
}

pub fn run(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let p = paths(opts)?;
    let mut rest = args.to_vec();
    let sub = match rest.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => {
            println!("{HELP}");
            return Ok(());
        }
        Some("now" | "status" | "on" | "off" | "backups" | "tasks") => rest.remove(0),
        _ => "now".to_string(),
    };
    match sub.as_str() {
        "now" => {
            let allow = take_flag(&mut rest, "--allow-deletes");
            let join = take_flag(&mut rest, "--join-account");
            no_more(&rest)?;
            let (r, m) = service::sync_all(&p, allow, join).map_err(CliError::err)?;
            let mut js = json!({"v": 1, "todo": service::json(&r)});
            let mut plain = service::line(&r);
            if let Some(m) = &m {
                js["gtasks"] = gtasks::json(m);
                plain += &format!("\n{}", gtasks::line(m));
            }
            print_out(opts, &js, &plain);
            if let Some(c) = &r.clock {
                return Err(CliError::err(c.clone()));
            }
            if r.halt.join {
                return Err(CliError::err(
                    "another Google account: run again with --join-account to join this PC's tasks with it",
                ));
            }
            if r.blocked.is_some() {
                return Err(CliError::err(
                    "stopped by a safety check (run again with --allow-deletes to go on)",
                ));
            }
            if r.auth {
                return Err(CliError::err(
                    "Google sign-in no longer works; run `glasslet-cli sync google` again",
                ));
            }
            if !r.ok() {
                return Err(CliError::err("the sync did not finish (see above)"));
            }
            if let Some(m) = &m {
                if m.off.is_some() {
                    return Err(CliError::err(
                        "the Google Tasks mirror turned itself off (see above)",
                    ));
                }
                if m.blocked.is_some() {
                    return Err(CliError::err(
                        "Google Tasks deletes were held back (run again with --allow-deletes to take them)",
                    ));
                }
                if !m.ok() {
                    return Err(CliError::err(
                        "the Google Tasks mirror did not finish (see above)",
                    ));
                }
            }
        }
        "status" => {
            no_more(&rest)?;
            let s = service::status(&p);
            let when = if s.last_ok > 0 {
                glasslet_shell::time::datetime(s.last_ok)
            } else {
                "never".into()
            };
            let mut plain = format!(
                "tasks sync: {}{}\nsigned in here: {}\nlast sync: {when}\ndocuments on Drive: {}",
                if s.on { "on" } else { "off" },
                if s.email.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", s.email)
                },
                if s.signed_in { "yes" } else { "no" },
                s.docs
            );
            if !s.frozen.is_empty() {
                plain += &format!("\nfrozen: {}", s.frozen.join("; "));
            }
            if s.aside > 0 {
                plain += &format!("\nkept aside (trash/conflicts): {}", s.aside);
            }
            if !s.last_error.is_empty() {
                plain += &format!("\nlast error: {}", s.last_error);
            }
            let g = gtasks::status(&p);
            let gwhen = if g.last_ok > 0 {
                glasslet_shell::time::datetime(g.last_ok)
            } else {
                "never".into()
            };
            plain += &format!(
                "\nGoogle Tasks mirror: {}{}",
                if g.on { "on" } else { "off" },
                if g.on {
                    format!(" · last {gwhen} · {} tasks paired", g.pairs)
                } else {
                    String::new()
                }
            );
            if let Some(o) = &g.only {
                plain += &format!(" · lists {}", o.join(", "));
            }
            if g.more {
                plain += " · more next sync";
            }
            if !g.off_note.is_empty() && !g.on {
                plain += &format!("\n  {}", g.off_note);
            } else if !g.last_error.is_empty() {
                plain += &format!("\n  last error: {}", g.last_error);
            }
            for n in &g.lists_off {
                plain += &format!("\n  {n}");
            }
            let gjs = json!({"on": g.on, "scope": g.scope, "last_ok": g.last_ok, "last_error": g.last_error, "off_note": g.off_note, "pairs": g.pairs, "lists": g.lists, "only": g.only, "lists_off": g.lists_off, "more": g.more});
            print_out(
                opts,
                &json!({"v": 1, "on": s.on, "email": s.email, "signed_in": s.signed_in, "client_file": s.has_client, "last_ok": s.last_ok, "last_error": s.last_error, "docs": s.docs, "frozen": s.frozen, "aside": s.aside, "gtasks": gjs}),
                &plain,
            );
        }
        "on" | "off" => {
            no_more(&rest)?;
            let on = sub == "on";
            service::set_on(&p, on).map_err(CliError::err)?;
            print_out(
                opts,
                &json!({"v": 1, "todo": on}),
                &format!("tasks sync {}", if on { "on" } else { "off" }),
            );
        }
        "backups" => {
            no_more(&rest)?;
            let files =
                glasslet_todo_sync::backup::list(&glasslet_todo_sync::backup::root(&p.state_root));
            let list: Vec<String> = files
                .iter()
                .map(|f| f.to_string_lossy().into_owned())
                .collect();
            print_out(
                opts,
                &json!({"v": 1, "backups": list}),
                &if list.is_empty() {
                    "no backups".to_string()
                } else {
                    list.join("\n")
                },
            );
        }
        "tasks" if rest.first().map(String::as_str) == Some("import") => {
            rest.remove(0);
            no_more(&rest)?;
            if !gtasks::status(&p).on {
                return Err(CliError::err(
                    "the Google Tasks mirror is off: glasslet-cli todo sync tasks on",
                ));
            }
            let (r, m) = service::sync_all(&p, false, false).map_err(CliError::err)?;
            let Some(m) = m else {
                return Err(CliError::err(format!(
                    "the sync stopped before Google Tasks: {}",
                    service::line(&r)
                )));
            };
            let mut plain = String::new();
            for (title, joined) in &m.lists_taken {
                plain += &format!(
                    "{title}: {}\n",
                    if *joined {
                        "joined with the Glasslet list of that name"
                    } else {
                        "new Glasslet list"
                    }
                );
            }
            for (from, to) in &m.lists_joined {
                plain += &format!("{from}: joined into the list {to} (one Google Tasks list)\n");
            }
            plain += &format!(
                "{} tasks from Google Tasks · {}",
                m.created_here,
                gtasks::line(&m)
            );
            print_out(
                opts,
                &json!({"v": 1, "todo": service::json(&r), "gtasks": gtasks::json(&m)}),
                &plain,
            );
            if !m.ok() {
                return Err(CliError::err(
                    "the Google Tasks mirror did not finish (see above)",
                ));
            }
        }
        "tasks" => {
            let mut only = Vec::new();
            while let Some(l) = take_opt(&mut rest, "--list")? {
                only.push(l);
            }
            let on = match rest.first().map(String::as_str) {
                Some("on") => true,
                Some("off") => false,
                _ => {
                    return Err(CliError::usage(
                        "glasslet-cli todo sync tasks on [--list ID]... | off | import",
                    ));
                }
            };
            rest.remove(0);
            while let Some(l) = take_opt(&mut rest, "--list")? {
                only.push(l);
            }
            no_more(&rest)?;
            if !on && !only.is_empty() {
                return Err(CliError::usage("--list goes with `on`"));
            }
            if on && !glasslet_drive::Config::load(&p).google {
                return Err(CliError::err(
                    "Google sync is off on this PC; sign in first: glasslet-cli sync google",
                ));
            }
            if on && !gtasks::has_scope(&p) {
                let open = |url: &str| {
                    eprintln!(
                        "Opening Google sign-in in your browser to add Google Tasks access…\n(if it does not open: {url})"
                    );
                    glasslet_shell::open_url(url);
                };
                gtasks::sign_in(&p, &open).map_err(CliError::err)?;
                if !gtasks::has_scope(&p) {
                    return Err(CliError::err(
                        "Google did not grant Tasks access; the mirror stays off",
                    ));
                }
            }
            gtasks::set_on(&p, on, &only).map_err(CliError::err)?;
            let plain = if on {
                "Google Tasks mirror on. Titles and notes will show in Google Tasks, Calendar and Gmail; tags, stars, repeat rules, reminders and due times stay here. Sync now: glasslet-cli todo sync".to_string()
            } else {
                "Google Tasks mirror off (Google Tasks keeps what it has)".to_string()
            };
            print_out(opts, &json!({"v": 1, "gtasks": on, "lists": only}), &plain);
        }
        _ => return Err(CliError::usage("unknown sync command")),
    }
    Ok(())
}
