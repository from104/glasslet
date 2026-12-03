//! `glasslet-cli todo sync …` (TODO-SYNC-DESIGN §14): Todo's part of the
//! Suite's Google Drive sync, alone. Signing in is `glasslet-cli sync google`.

use glasslet_drive::Paths;
use glasslet_todo_sync::service;
use serde_json::json;

use crate::cli::{CliError, CliResult, GlobalOpts, print_out};
use crate::day::{no_more, take_flag};

pub const HELP: &str = "\
glasslet-cli todo sync [now] [--allow-deletes] [--join-account]   sync tasks with Google Drive now
glasslet-cli todo sync status      on/off, account, last sync, documents, frozen, kept aside
glasslet-cli todo sync on|off      tasks in the Suite's Drive sync (sign in: glasslet-cli sync google)
glasslet-cli todo sync backups     copies kept before a sync changed a file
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
            let r = service::sync_now(&p, allow, join).map_err(CliError::err)?;
            print_out(opts, &json!({"v": 1, "todo": service::json(&r)}), &service::line(&r));
            if let Some(c) = &r.clock {
                return Err(CliError::err(c.clone()));
            }
            if r.join {
                return Err(CliError::err("another Google account: run again with --join-account to join this PC's tasks with it"));
            }
            if r.blocked.is_some() {
                return Err(CliError::err("stopped by a safety check (run again with --allow-deletes to go on)"));
            }
            if r.auth {
                return Err(CliError::err("Google sign-in no longer works; run `glasslet-cli sync google` again"));
            }
            if !r.ok() {
                return Err(CliError::err("the sync did not finish (see above)"));
            }
        }
        "status" => {
            no_more(&rest)?;
            let s = service::status(&p);
            let when = if s.last_ok > 0 { glasslet_shell::time::datetime(s.last_ok) } else { "never".into() };
            let mut plain = format!("tasks sync: {}{}\nsigned in here: {}\nlast sync: {when}\ndocuments on Drive: {}", if s.on { "on" } else { "off" }, if s.email.is_empty() { String::new() } else { format!(" ({})", s.email) }, if s.signed_in { "yes" } else { "no" }, s.docs);
            if !s.frozen.is_empty() {
                plain += &format!("\nfrozen: {}", s.frozen.join("; "));
            }
            if s.aside > 0 {
                plain += &format!("\nkept aside (trash/conflicts): {}", s.aside);
            }
            if !s.last_error.is_empty() {
                plain += &format!("\nlast error: {}", s.last_error);
            }
            print_out(opts, &json!({"v": 1, "on": s.on, "email": s.email, "signed_in": s.signed_in, "client_file": s.has_client, "last_ok": s.last_ok, "last_error": s.last_error, "docs": s.docs, "frozen": s.frozen, "aside": s.aside}), &plain);
        }
        "on" | "off" => {
            no_more(&rest)?;
            let on = sub == "on";
            service::set_on(&p, on).map_err(CliError::err)?;
            print_out(opts, &json!({"v": 1, "todo": on}), &format!("tasks sync {}", if on { "on" } else { "off" }));
        }
        "backups" => {
            no_more(&rest)?;
            let files = glasslet_todo_sync::backup::list(&glasslet_todo_sync::backup::root(&p.state_root));
            let list: Vec<String> = files.iter().map(|f| f.to_string_lossy().into_owned()).collect();
            print_out(opts, &json!({"v": 1, "backups": list}), &if list.is_empty() { "no backups".to_string() } else { list.join("\n") });
        }
        _ => return Err(CliError::usage("Google Tasks mirroring is not there yet (TODO-SYNC-DESIGN §12, phase 3)")),
    }
    Ok(())
}
