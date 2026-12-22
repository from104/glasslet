//! `glasslet-cli sync …`: the Suite's one Google Drive sign-in and every
//! part that syncs through it (SUITE-SYNC-DESIGN §7): memos, settings and
//! histories; Todo joins as its part lands.

use glasslet_drive::account;
use glasslet_drive::{Config, Part, Paths};
use glasslet_shell::sync_pause;
use serde_json::{Value, json};

use crate::cli::{CliError, CliResult, GlobalOpts, print_out};
use crate::day::{no_more, take_flag, take_opt};

pub(crate) const HELP: &str =
    "glasslet-cli sync [now] [--allow-deletes]   every part that is on, now
glasslet-cli sync status                    sign-in, parts, last syncs
glasslet-cli sync google [--client FILE]    sign in in the browser (client file once)
glasslet-cli sync off                       sign out on this PC (nothing deleted anywhere)
glasslet-cli sync memos|settings|todo on|off
glasslet-cli sync pause [--for 1h]          every app's automatic sync on this PC waits
                                            (1m to 24h; it ends by itself; sync now still runs)
glasslet-cli sync resume                    the pause ends now

Exit codes: 0 done, 1 error, 2 usage, 3 stopped by a safety check (--allow-deletes)";

/// `sync pause [--for 1h]`: every app's automatic sync on this PC waits
/// (at most a day); a sync asked for by hand still runs.
pub fn pause(p: &Paths, args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut rest = args.to_vec();
    let len = take_opt(&mut rest, "--for")?.unwrap_or_else(|| "1h".into());
    no_more(&rest)?;
    let ms = glasslet_clock_core::parse::duration(&len)
        .filter(|ms| *ms > 0 && *ms <= sync_pause::MAX_MS)
        .ok_or_else(|| CliError::usage(format!("sync pause --for: 1m to 24h, not {len}")))?;
    let end = glasslet_shell::time::now_ms() + ms;
    sync_pause::set(&p.state_root, end)
        .map_err(|e| CliError::err(format!("{}: {e}", p.state_root.display())))?;
    print_out(
        opts,
        &json!({"v": 1, "paused_until_ms": end, "paused_until": glasslet_shell::time::datetime(end)}),
        &format!(
            "automatic sync paused until {} (glasslet-cli sync resume ends it)",
            glasslet_shell::time::datetime(end)
        ),
    );
    Ok(())
}

/// `sync resume`: the pause ends now.
pub fn resume(p: &Paths, args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    no_more(args)?;
    let was = sync_pause::clear(&p.state_root)
        .map_err(|e| CliError::err(format!("{}: {e}", p.state_root.display())))?;
    print_out(
        opts,
        &json!({"v": 1, "was_paused": was}),
        if was {
            "automatic sync on again"
        } else {
            "automatic sync was not paused"
        },
    );
    Ok(())
}

fn paths(opts: &GlobalOpts) -> CliResult<Paths> {
    match &opts.config_dir {
        Some(c) => Ok(Paths::under(c.clone())),
        None => Paths::default_places().ok_or_else(|| CliError::err("no home folder")),
    }
}

/// Every part the Suite has (Todo adds its own here).
fn parts() -> Vec<Box<dyn Part>> {
    vec![
        Box::new(glasslet_memo_sync::service::MemoPart),
        Box::new(glasslet_settings_sync::SettingsPart),
        Box::new(glasslet_todo_sync::service::TodoPart),
    ]
}

pub fn run(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let p = paths(opts)?;
    let mut rest = args.to_vec();
    let sub = match rest.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => {
            println!("{HELP}");
            return Ok(());
        }
        Some(
            "status" | "google" | "off" | "now" | "memos" | "settings" | "todo" | "pause"
            | "resume",
        ) => rest.remove(0),
        _ => "now".to_string(),
    };
    match sub.as_str() {
        "pause" => pause(&p, &rest, opts)?,
        "resume" => resume(&p, &rest, opts)?,
        "now" => {
            let allow = take_flag(&mut rest, "--allow-deletes");
            no_more(&rest)?;
            let c = Config::load(&p);
            if !c.google {
                return Err(CliError::err(
                    "Google sync is off (glasslet-cli sync google)",
                ));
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
            print_out(
                opts,
                &json!({"v": 1, "parts": Value::Object(js)}),
                &plain.join("\n"),
            );
            if blocked {
                return Err(CliError {
                    code: 3,
                    message: "stopped by a safety check (run again with --allow-deletes to go on)"
                        .into(),
                });
            }
            if auth {
                return Err(CliError::err(
                    "Google sign-in no longer works; run `glasslet-cli sync google` again",
                ));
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
                if c.email.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", c.email)
                },
                if s.signed_in { "yes" } else { "no" },
                onoff(c.memos),
                onoff(c.settings),
                onoff(c.todo_sync.todo),
                if c.todo_sync.gtasks {
                    " (Google Tasks)"
                } else {
                    ""
                }
            );
            let mut plain = plain;
            let paused = sync_pause::until(&p.state_root, glasslet_shell::time::now_ms());
            if let Some(end) = paused {
                plain.push_str(&format!(
                    "\nautomatic sync paused until {}",
                    glasslet_shell::time::datetime(end)
                ));
            }
            let mut parts_js = serde_json::Map::new();
            for part in parts() {
                let st = part.status(&p);
                if let Some(o) = st.as_object() {
                    let when = o
                        .get("last_ok")
                        .and_then(Value::as_i64)
                        .filter(|t| *t > 0)
                        .map_or_else(|| "never".into(), glasslet_shell::time::datetime);
                    let err = o
                        .get("last_error")
                        .and_then(Value::as_str)
                        .filter(|e| !e.is_empty())
                        .map(|e| format!(" · last error: {e}"))
                        .unwrap_or_default();
                    plain.push_str(&format!("\n{}: last sync {when}{err}", part.name()));
                }
                parts_js.insert(part.name().into(), st);
            }
            print_out(
                opts,
                &json!({"v": 1, "google": c.google, "email": c.email, "signed_in": s.signed_in, "client_file": s.has_client, "memos": c.memos, "settings": c.settings, "todo": c.todo_sync.todo, "gtasks": c.todo_sync.gtasks, "scopes": c.scopes, "paused_until_ms": paused, "parts": Value::Object(parts_js)}),
                &plain,
            );
        }
        "google" => {
            let client = take_opt(&mut rest, "--client")?;
            no_more(&rest)?;
            let text = client
                .map(|f| {
                    std::fs::read_to_string(&f).map_err(|e| CliError::err(format!("{f}: {e}")))
                })
                .transpose()?;
            let open = |url: &str| {
                eprintln!("Opening Google sign-in in your browser…\n(if it does not open: {url})");
                glasslet_shell::open_url(url);
            };
            let email = account::sign_in(&p, text.as_deref(), &[], &open).map_err(CliError::err)?;
            print_out(
                opts,
                &json!({"v": 1, "google": true, "email": email}),
                &format!("Google sync is on ({email}). Sync now: glasslet-cli sync"),
            );
        }
        "off" => {
            no_more(&rest)?;
            // The next sign-in starts each part over (a first sync, nothing
            // lost); cleared inside the sync lock.
            account::sign_out(&p, &|p| {
                for part in parts() {
                    part.clear(p);
                }
            })
            .map_err(CliError::err)?;
            print_out(
                opts,
                &json!({"v": 1, "google": false}),
                "Google sync is off on this PC (nothing deleted anywhere)",
            );
        }
        part => {
            let v = rest
                .first()
                .cloned()
                .ok_or_else(|| CliError::usage(format!("sync {part} on|off")))?;
            no_more(&rest[1..])?;
            let on = match v.as_str() {
                "on" => true,
                "off" => false,
                _ => return Err(CliError::usage(format!("sync {part} on|off"))),
            };
            Config::update(&p, |c| match part {
                "memos" => c.memos = on,
                "settings" => c.settings = on,
                _ => c.todo_sync.todo = on,
            })
            .map_err(CliError::err)?;
            print_out(
                opts,
                &json!({"v": 1, part: on}),
                &format!("{part} sync {}", onoff(on)),
            );
        }
    }
    Ok(())
}

pub(crate) const GOOGLE_HELP: &str = "glasslet-cli google [accounts]           the Google accounts on this PC and what each is used for
glasslet-cli google add [--client FILE]    add an account (the browser asks which)
glasslet-cli google again EMAIL            sign that account in again
glasslet-cli google drive EMAIL            sync Google Drive with that account
glasslet-cli google remove EMAIL           remove it from this PC (nothing deleted at Google)

EMAIL may also be the account's id (`glasslet-cli google`).";

/// What an account is used for, in words.
fn uses(c: &Config, a: &account::Account) -> Vec<&'static str> {
    let mut u = Vec::new();
    if c.drive == a.id {
        u.push("Drive");
    }
    if a.scopes()
        .iter()
        .any(|s| s.starts_with(account::SCOPE_CALENDAR))
    {
        u.push("Calendar");
    }
    if (c.drive == a.id && c.todo_sync.gtasks)
        || (c.drive != a.id && a.tasks && a.has(account::SCOPE_TASKS))
    {
        u.push("Google Tasks");
    }
    u
}

/// `glasslet-cli google …`: the Suite's Google accounts
/// (docs/GOOGLE-ACCOUNTS-DESIGN.md §8).
pub fn google(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let p = paths(opts)?;
    let mut rest = args.to_vec();
    let sub = if rest.is_empty() {
        "accounts".to_string()
    } else {
        rest.remove(0)
    };
    let open = |url: &str| {
        eprintln!("Opening Google sign-in in your browser…\n(if it does not open: {url})");
        glasslet_shell::open_url(url);
    };
    let who = |rest: &mut Vec<String>| -> CliResult<account::Account> {
        let w = rest
            .first()
            .cloned()
            .ok_or_else(|| CliError::usage(format!("google {sub} EMAIL")))?;
        no_more(&rest[1..])?;
        Config::load(&p).find(&w).cloned().ok_or_else(|| {
            CliError::err(format!(
                "no Google account {w} on this PC (glasslet-cli google)"
            ))
        })
    };
    let never = std::sync::atomic::AtomicBool::new(false);
    match sub.as_str() {
        "-h" | "--help" | "help" => println!("{GOOGLE_HELP}"),
        "accounts" | "list" => {
            no_more(&rest)?;
            let c = Config::load(&p);
            let mut js = Vec::new();
            let mut plain = Vec::new();
            for a in &c.accounts {
                let u = uses(&c, a);
                plain.push(format!(
                    "{}  {}  {}",
                    a.email,
                    if u.is_empty() {
                        "-".to_string()
                    } else {
                        u.join(", ")
                    },
                    a.id
                ));
                js.push(json!({"id": a.id, "email": a.email, "drive": c.drive == a.id, "uses": u, "scopes": a.scopes()}));
            }
            if plain.is_empty() {
                plain.push("No Google account on this PC (glasslet-cli google add)".into());
            }
            print_out(
                opts,
                &json!({"v": 1, "drive": c.drive, "items": js}),
                &plain.join("\n"),
            );
        }
        "add" => {
            let client = take_opt(&mut rest, "--client")?;
            no_more(&rest)?;
            let text = client
                .map(|f| {
                    std::fs::read_to_string(&f).map_err(|e| CliError::err(format!("{f}: {e}")))
                })
                .transpose()?;
            let s =
                account::sign_in_for(&p, text.as_deref(), &account::For::New, &[], &open, &never)
                    .map_err(CliError::err)?;
            let what = if s.added {
                "added"
            } else {
                "already here; signed in again"
            };
            print_out(
                opts,
                &json!({"v": 1, "id": s.id, "email": s.email, "added": s.added, "drive": s.drive}),
                &format!("{} {what}", s.email),
            );
        }
        "again" => {
            let a = who(&mut rest)?;
            let s = account::sign_in_for(
                &p,
                None,
                &account::For::Account(a.id.clone()),
                &[],
                &open,
                &never,
            )
            .map_err(CliError::err)?;
            if s.other {
                return Err(CliError::err(format!(
                    "{} signed in, not {}; it was added as its own account",
                    s.email, a.email
                )));
            }
            print_out(
                opts,
                &json!({"v": 1, "id": s.id, "email": s.email}),
                &format!("{} signed in again", s.email),
            );
        }
        "drive" => {
            let a = who(&mut rest)?;
            if !a.has(account::SCOPE_APPDATA) {
                let s = account::sign_in_for(
                    &p,
                    None,
                    &account::For::Account(a.id.clone()),
                    &[account::SCOPE_APPDATA],
                    &open,
                    &never,
                )
                .map_err(CliError::err)?;
                if s.other {
                    return Err(CliError::err(format!(
                        "{} signed in, not {}",
                        s.email, a.email
                    )));
                }
            }
            // Each part starts over as a first sync with that Drive (inside the lock).
            account::set_drive(&p, &a.id, &|p, _, _| {
                for part in parts() {
                    part.clear(p);
                }
            })
            .map_err(CliError::err)?;
            print_out(
                opts,
                &json!({"v": 1, "drive": a.id, "email": a.email}),
                &format!(
                    "Google Drive sync now uses {} (sync now: glasslet-cli sync)",
                    a.email
                ),
            );
        }
        "remove" | "rm" | "delete" => {
            let a = who(&mut rest)?;
            let r = account::remove(&p, &a.id, &|p| {
                for part in parts() {
                    part.clear(p);
                }
            })
            .map_err(CliError::err)?;
            let note = if r.was_drive {
                " (it was the Drive account: Drive sync is off until another is chosen)"
            } else {
                ""
            };
            let kept = if r.kept.is_empty() {
                String::new()
            } else {
                format!("; the keychain kept its sign-in: {}", r.kept.join("; "))
            };
            print_out(
                opts,
                &json!({"v": 1, "removed": a.id, "email": r.email, "was_drive": r.was_drive, "keychain_kept": r.kept}),
                &format!("{} removed from this PC{note}{kept}", r.email),
            );
        }
        other => {
            return Err(CliError::usage(format!(
                "google {other}? (glasslet-cli google --help)"
            )));
        }
    }
    Ok(())
}

fn onoff(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}
