//! `glasslet-cli sync …`: the Suite's one Google Drive sign-in and every
//! part that syncs through it (SUITE-SYNC-DESIGN §7): memos, settings and
//! histories; Todo joins as its part lands.

use glasslet_drive::account;
use glasslet_drive::{Config, Part, Paths};
use serde_json::{Value, json};

use crate::cli::{CliError, CliResult, GlobalOpts, print_out};
use crate::day::{no_more, take_flag, take_opt};

const HELP: &str = "glasslet-cli sync [now] [--allow-deletes]   every part that is on, now
glasslet-cli sync status                    sign-in, parts, last syncs
glasslet-cli sync google [--client FILE]    sign in in the browser (client file once)
glasslet-cli sync off                       sign out on this PC (nothing deleted anywhere)
glasslet-cli sync memos|settings|todo on|off

Exit codes: 0 done, 1 error, 2 usage, 3 stopped by a safety check (--allow-deletes)";

fn paths(opts: &GlobalOpts) -> CliResult<Paths> {
    match &opts.config_dir {
        Some(c) => Ok(Paths::under(c.clone())),
        None => Paths::default_places().ok_or_else(|| CliError::err("no home folder")),
    }
}

/// Every part the Suite has (Todo adds its own here).
fn parts() -> Vec<Box<dyn Part>> {
    vec![Box::new(glasslet_memo_sync::service::MemoPart), Box::new(glasslet_settings_sync::SettingsPart), Box::new(glasslet_todo_sync::service::TodoPart)]
}

pub fn run(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let p = paths(opts)?;
    let mut rest = args.to_vec();
    let sub = match rest.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => {
            println!("{HELP}");
            return Ok(());
        }
        Some("status" | "google" | "off" | "now" | "memos" | "settings" | "todo") => rest.remove(0),
        _ => "now".to_string(),
    };
    match sub.as_str() {
        "now" => {
            let allow = take_flag(&mut rest, "--allow-deletes");
            no_more(&rest)?;
            let c = Config::load(&p);
            if !c.google {
                return Err(CliError::err("Google sync is off (glasslet-cli sync google)"));
            }
            let mut js = serde_json::Map::new();
            let mut plain = Vec::new();
            let (mut failed, mut blocked, mut auth) = (false, false, false);
            for part in parts().iter().filter(|x| x.on(&c)) {
                let r = part.run(&p, allow);
                plain.push(format!("{}: {}", part.name(), r.line));
                js.insert(part.name().into(), r.json.clone());
                failed |= !r.ok;
                blocked |= r.blocked;
                auth |= r.auth;
                if r.auth {
                    break; // the same sign-in: the other parts would fail too
                }
            }
            print_out(opts, &json!({"v": 1, "parts": Value::Object(js)}), &plain.join("\n"));
            if blocked {
                return Err(CliError { code: 3, message: "stopped by a safety check (run again with --allow-deletes to go on)".into() });
            }
            if auth {
                return Err(CliError::err("Google sign-in no longer works; run `glasslet-cli sync google` again"));
            }
            if failed {
                return Err(CliError::err("some parts did not sync (see above)"));
            }
        }
        "status" => {
            no_more(&rest)?;
            let s = account::status(&p);
            let c = &s.config;
            let plain = format!(
                "Google: {}{}\nsigned in here: {}\nparts: memos {}, settings {}, todo {}{}",
                if c.google { "on" } else { "off" },
                if c.email.is_empty() { String::new() } else { format!(" ({})", c.email) },
                if s.signed_in { "yes" } else { "no" },
                onoff(c.memos),
                onoff(c.settings),
                onoff(c.todo),
                if c.gtasks { " (Google Tasks)" } else { "" }
            );
            let mut plain = plain;
            let mut parts_js = serde_json::Map::new();
            for part in parts() {
                let st = part.status(&p);
                if let Some(o) = st.as_object() {
                    let when = o.get("last_ok").and_then(Value::as_i64).filter(|t| *t > 0).map(glasslet_shell::time::datetime).unwrap_or_else(|| "never".into());
                    let err = o.get("last_error").and_then(Value::as_str).filter(|e| !e.is_empty()).map(|e| format!(" · last error: {e}")).unwrap_or_default();
                    plain.push_str(&format!("\n{}: last sync {when}{err}", part.name()));
                }
                parts_js.insert(part.name().into(), st);
            }
            print_out(opts, &json!({"v": 1, "google": c.google, "email": c.email, "signed_in": s.signed_in, "client_file": s.has_client, "memos": c.memos, "settings": c.settings, "todo": c.todo, "gtasks": c.gtasks, "scopes": c.scopes, "parts": Value::Object(parts_js)}), &plain);
        }
        "google" => {
            let client = take_opt(&mut rest, "--client")?;
            no_more(&rest)?;
            let text = client.map(|f| std::fs::read_to_string(&f).map_err(|e| CliError::err(format!("{f}: {e}")))).transpose()?;
            let open = |url: &str| {
                eprintln!("Opening Google sign-in in your browser…\n(if it does not open: {url})");
                glasslet_shell::open_url(url);
            };
            let email = account::sign_in(&p, text.as_deref(), &[], &open).map_err(CliError::err)?;
            print_out(opts, &json!({"v": 1, "google": true, "email": email}), &format!("Google sync is on ({email}). Sync now: glasslet-cli sync"));
        }
        "off" => {
            no_more(&rest)?;
            account::sign_out(&p).map_err(CliError::err)?;
            // The next sign-in starts each part over (a first sync, nothing lost).
            for part in parts() {
                part.clear(&p);
            }
            print_out(opts, &json!({"v": 1, "google": false}), "Google sync is off on this PC (nothing deleted anywhere)");
        }
        part => {
            let v = rest.first().cloned().ok_or_else(|| CliError::usage(format!("sync {part} on|off")))?;
            no_more(&rest[1..])?;
            let on = match v.as_str() {
                "on" => true,
                "off" => false,
                _ => return Err(CliError::usage(format!("sync {part} on|off"))),
            };
            let mut c = Config::load(&p);
            match part {
                "memos" => c.memos = on,
                "settings" => c.settings = on,
                _ => c.todo = on,
            }
            c.save(&p).map_err(CliError::err)?;
            print_out(opts, &json!({"v": 1, part: on}), &format!("{part} sync {}", onoff(on)));
        }
    }
    Ok(())
}

fn onoff(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}
