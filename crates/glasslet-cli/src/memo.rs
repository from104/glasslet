//! `glasslet-cli memo …`: Memo's sync (MEMO-SYNC-DESIGN §9), boards, and
//! the memos themselves (`memo_notes`).

use std::path::PathBuf;
use std::time::Duration;

use glasslet_memo_sync::service::{self, Paths};
use serde_json::{Value, json};

use crate::cli::{CliError, CliResult, GlobalOpts, print_out};
use crate::day::{no_more, take_flag, take_opt};

pub(crate) const HELP: &str = "glasslet-cli memo sync [now] [--allow-deletes]   sync with Google Drive now
glasslet-cli memo sync status                      mode, account, last sync, errors
glasslet-cli memo sync google [--client FILE]      sign in in the browser (client file once)
glasslet-cli memo sync off                         stop Drive sync, forget the sign-in here
glasslet-cli memo sync pause [--for 1h] | resume   = glasslet-cli sync pause | resume (every app)
glasslet-cli memo sync folder PATH|default         move the data folder (copy, check, switch;
                                                   default: back to the usual one, old leftovers aside)
glasslet-cli memo board list                       every board, with how many memos it holds
glasslet-cli memo board new NAME [--in BOARD]      make a board (a folder)
glasslet-cli memo board rename BOARD NAME          rename a board, keeping its memos
glasslet-cli memo board delete BOARD [--yes]       move a board and its memos to the trash
                                                   (BOARD as listed; one with memos needs --yes)

Exit codes: 0 done, 1 error, 2 usage, 3 stopped by a safety check (--allow-deletes)";

pub(crate) fn paths(opts: &GlobalOpts) -> CliResult<Paths> {
    let config_root = glasslet_shell::paths::config_root_or(opts.config_dir.as_deref())
        .ok_or_else(|| CliError::err("no home folder"))?;
    let state = match &opts.config_dir {
        Some(c) => c.join("state").join("memo"),
        None => glasslet_shell::paths::state_root()
            .ok_or_else(|| CliError::err("no home folder"))?
            .join("memo"),
    };
    Ok(Paths {
        config: config_root.join("memo"),
        config_root,
        state,
    })
}

/// Memo's settings (defaults when there are none).
pub fn prefs(opts: &GlobalOpts) -> glasslet_memo_core::Prefs {
    paths(opts)
        .ok()
        .and_then(|p| std::fs::read_to_string(p.config.join("settings.json")).ok())
        .map(|t| glasslet_memo_core::Prefs::parse(&t))
        .unwrap_or_default()
}

/// Memo's `hideLockedTitles` set in its settings.json (a running Memo
/// takes it in). The other settings are kept as they are.
pub fn set_hide_titles(opts: &GlobalOpts, hide: bool) -> CliResult<()> {
    let dir = paths(opts)?.config;
    std::fs::create_dir_all(&dir).map_err(|e| CliError::err(format!("{}: {e}", dir.display())))?;
    // The app and the settings sync write it under this lock too.
    let _lock = glasslet_shell::paths::DirLock::try_acquire_for(&dir, Duration::from_secs(5))
        .ok()
        .flatten()
        .ok_or_else(|| CliError::err(format!("{}: busy; try again", dir.display())))?;
    let f = dir.join("settings.json");
    // A file that cannot be read is not replaced by the defaults.
    let mut p = match std::fs::read_to_string(&f) {
        Ok(t) => glasslet_memo_core::Prefs::parse(&t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
        Err(e) => return Err(CliError::err(format!("{}: {e}", f.display()))),
    };
    p.hide_locked_titles = hide;
    glasslet_memo_core::write_atomic(&f, &p.to_json())
        .map_err(|e| CliError::err(format!("{}: {e}", f.display())))
}

fn data_root(p: &Paths) -> PathBuf {
    let prefs = std::fs::read_to_string(p.config.join("settings.json"))
        .map(|t| glasslet_memo_core::Prefs::parse(&t))
        .unwrap_or_default();
    glasslet_memo_core::data_root(&prefs)
}

pub fn run(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let mut args = args.to_vec();
    // `--data-dir DIR` stands for GLASSLET_MEMO_DIR (as todo's does).
    let data_dir = take_opt(&mut args, "--data-dir")?.map(PathBuf::from);
    let root = || -> CliResult<PathBuf> {
        match &data_dir {
            Some(d) => Ok(d.clone()),
            None => Ok(data_root(&paths(opts)?)),
        }
    };
    let args = &args[..];
    // The setting is Memo's own (its settings.json), not the other folder's.
    if data_dir.is_some()
        && args.first().is_some_and(|c| c == "lock")
        && args.iter().any(|a| a == "--titles")
    {
        return Err(CliError::usage(
            "--data-dir does not apply to memo lock --titles (it is Memo's own setting)",
        ));
    }
    if let Some(cmd) = args.first()
        && !matches!(cmd.as_str(), "sync" | "board" | "hide")
        && let Some(r) = crate::memo_notes::run(cmd, &args[1..], opts, &root()?)
    {
        return r;
    }
    match args.first().map(String::as_str) {
        Some("sync")
            if args
                .get(1)
                .is_some_and(|a| matches!(a.as_str(), "-h" | "--help" | "help")) =>
        {
            println!("{HELP}");
            Ok(())
        }
        Some("sync") if data_dir.is_some() => Err(CliError::usage(
            "--data-dir does not apply to memo sync (it syncs Memo's own folder)",
        )),
        Some("sync") => sync(&args[1..], opts),
        Some("board") => board(&args[1..], opts, root()?),
        Some("hide") => hide(&args[1..], opts),
        None | Some("-h") | Some("--help") | Some("help") => {
            println!("{}", crate::memo_notes::HELP);
            Ok(())
        }
        Some(other) => Err(CliError::usage(format!(
            "unknown 'memo {other}' (glasslet-cli memo --help)"
        ))),
    }
}

/// `memo hide`: a running Memo hides every locked memo now (its lock
/// shuts, as its "Hide locked memos" does). No Memo running: nothing shows.
fn hide(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    no_more(args)?;
    let dir = paths(opts)?.config;
    let running = glasslet_shell::instance::running(&dir);
    if running {
        glasslet_shell::instance::send(&dir, r#"{"cmd":"hide-locked"}"#)
            .map_err(|e| CliError::err(format!("could not reach glasslet-memo: {e}")))?;
    }
    print_out(
        opts,
        &json!({"v": 1, "running": running}),
        if running {
            "locked memos hidden"
        } else {
            "Glasslet Memo is not running: no memo is shown"
        },
    );
    Ok(())
}

/// `memo board …`: list boards, delete one (to the trash, as the app does:
/// the app takes the change in, and the next Drive sync deletes it on
/// other PCs). A board with memos asks for `--yes` (exit 3 without it).
fn board(args: &[String], opts: &GlobalOpts, root: PathBuf) -> CliResult<()> {
    let mut rest = args.to_vec();
    let sub = if rest.is_empty() {
        "list".to_string()
    } else {
        rest.remove(0)
    };
    match sub.as_str() {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            Ok(())
        }
        "list" | "ls" => {
            no_more(&rest)?;
            let store = glasslet_memo_core::Store::open(&root)
                .map_err(|e| CliError::err(format!("{}: {e}", root.display())))?;
            let rows: Vec<(String, usize, usize)> = store
                .boards
                .iter()
                .filter(|b| !b.is_empty())
                .map(|b| {
                    let (m, s) = store.board_size(b);
                    (b.clone(), m, s)
                })
                .collect();
            let plain = rows
                .iter()
                .map(|(b, m, _)| format!("{b}\t{m}"))
                .collect::<Vec<_>>()
                .join("\n");
            let list: Vec<Value> = rows
                .iter()
                .map(|(b, m, s)| json!({"board": b, "memos": m, "boards": s}))
                .collect();
            print_out(
                opts,
                &json!({"v": 1, "root": root, "boards": list, "items": list}),
                &plain,
            );
            Ok(())
        }
        "new" | "add" => {
            let mut c = crate::memo_notes::Ctx::open(opts, &root)?;
            crate::memo_notes::board_new(&mut c, &rest)
        }
        "rename" => {
            let mut c = crate::memo_notes::Ctx::open(opts, &root)?;
            crate::memo_notes::board_rename(&mut c, &rest)
        }
        "delete" | "rm" | "remove" => {
            let yes = take_flag(&mut rest, "--yes");
            let Some(name) = (!rest.is_empty()).then(|| rest.remove(0)) else {
                return Err(CliError::usage("memo board delete BOARD [--yes]"));
            };
            no_more(&rest)?;
            // "업무 › 회의" as the app shows it, or the folder path.
            let folder = name
                .split('›')
                .map(str::trim)
                .collect::<Vec<_>>()
                .join("/")
                .trim_matches('/')
                .to_string();
            let mut store = glasslet_memo_core::Store::open(&root)
                .map_err(|e| CliError::err(format!("{}: {e}", root.display())))?;
            if folder.is_empty() || !store.boards.contains(&folder) {
                return Err(CliError::err(format!(
                    "no board '{name}' (see `glasslet-cli memo board list`)"
                )));
            }
            let (memos, subs) = store.board_size(&folder);
            if memos > 0 && !yes {
                return Err(CliError {
                    code: 3,
                    message: format!(
                        "board '{folder}' holds {memos} memos and {subs} boards; run again with --yes to move them to the trash"
                    ),
                });
            }
            let t = store
                .trash_board(&folder)
                .map_err(|e| CliError::err(format!("{folder}: {e}")))?;
            let mut plain = format!(
                "deleted board '{folder}': {} memos to the trash",
                t.memos.len()
            );
            if t.kept {
                plain.push_str("\nfiles that are not memos stayed in its folder");
            }
            print_out(
                opts,
                &json!({"v": 1, "board": folder, "trashed": t.memos.len(), "boards": t.boards.len(), "kept": t.kept}),
                &plain,
            );
            Ok(())
        }
        other => Err(CliError::usage(format!(
            "unknown 'memo board {other}' (list, new, rename, delete)"
        ))),
    }
}

fn report_json(r: &glasslet_memo_sync::Report) -> Value {
    json!({"up": r.up, "down": r.down, "moved": r.moved, "conflicts": r.conflicts, "trashed": r.trashed, "deleted_on_drive": r.tombstoned, "frozen": r.frozen, "blocked": r.blocked, "signed_out": r.auth, "errors": r.errors})
}

fn sync(args: &[String], opts: &GlobalOpts) -> CliResult<()> {
    let p = paths(opts)?;
    let mut rest = args.to_vec();
    let sub = match rest.first().map(String::as_str) {
        Some("status" | "google" | "off" | "folder" | "now" | "pause" | "resume") => rest.remove(0),
        _ => "now".to_string(),
    };
    match sub.as_str() {
        // The Suite's pause: every app's automatic sync (`sync pause`).
        "pause" => crate::sync::pause(&p.suite(), &rest, opts)?,
        "resume" => crate::sync::resume(&p.suite(), &rest, opts)?,
        "now" => {
            let allow = take_flag(&mut rest, "--allow-deletes");
            no_more(&rest)?;
            let root = data_root(&p);
            let r = service::sync_now(&p, &root, allow).map_err(CliError::err)?;
            let mut plain = format!(
                "↑{} ↓{} moved {} · to trash {} · deleted on Drive {}",
                r.up, r.down, r.moved, r.trashed, r.tombstoned
            );
            for c in &r.conflicts {
                plain.push_str(&format!("\nconflict copy: {c}"));
            }
            for f in &r.frozen {
                plain.push_str(&format!("\nleft alone: {f}"));
            }
            print_out(
                opts,
                &json!({"v": 1, "root": root, "report": report_json(&r)}),
                &plain,
            );
            if let Some(b) = &r.blocked {
                let hint = if r.can_allow {
                    " (run again with --allow-deletes to go on)"
                } else {
                    ""
                };
                return Err(CliError {
                    code: 3,
                    message: format!("stopped: {b}{hint}"),
                });
            }
            if r.auth {
                return Err(CliError::err(
                    "Google sign-in no longer works; run `glasslet-cli memo sync google` again",
                ));
            }
            if !r.errors.is_empty() {
                return Err(CliError::err(r.errors.join("; ")));
            }
        }
        "status" => {
            no_more(&rest)?;
            let s = service::status(&p);
            let root = data_root(&p);
            let when = if s.last_ok > 0 {
                glasslet_shell::time::datetime(s.last_ok)
            } else {
                "never".into()
            };
            let plain = format!(
                "data folder: {}\nGoogle Drive: {}{}\nlast sync: {when}\nmemos tracked: {}{}",
                root.display(),
                if s.google { "on" } else { "off" },
                if s.email.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", s.email)
                },
                s.tracked,
                if s.last_error.is_empty() {
                    String::new()
                } else {
                    format!("\nlast error: {}", s.last_error)
                }
            );
            let paused = glasslet_shell::sync_pause::until(
                &p.suite().state_root,
                glasslet_shell::time::now_ms(),
            );
            let mut plain = plain;
            if let Some(end) = paused {
                plain.push_str(&format!(
                    "\nautomatic sync paused until {}",
                    glasslet_shell::time::datetime(end)
                ));
            }
            print_out(
                opts,
                &json!({"v": 1, "root": root, "google": s.google, "email": s.email, "signed_in": s.signed_in, "client_file": s.has_client, "last_ok": s.last_ok, "last_error": s.last_error, "tracked": s.tracked, "paused_until_ms": paused}),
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
            let email = service::sign_in(&p, text.as_deref(), &open).map_err(CliError::err)?;
            print_out(
                opts,
                &json!({"v": 1, "google": true, "email": email}),
                &format!("Google Drive sync is on ({email}). First sync: glasslet-cli memo sync"),
            );
        }
        "off" => {
            no_more(&rest)?;
            service::sign_out(&p).map_err(CliError::err)?;
            print_out(
                opts,
                &json!({"v": 1, "google": false}),
                "Google Drive sync is off on this PC (nothing deleted anywhere)",
            );
        }
        "folder" => {
            let to = rest
                .first()
                .cloned()
                .ok_or_else(|| CliError::usage("memo sync folder PATH"))?;
            no_more(&rest[1..])?;
            if std::env::var_os("GLASSLET_MEMO_DIR").is_some() {
                return Err(CliError::err(
                    "GLASSLET_MEMO_DIR is set; it decides the data folder",
                ));
            }
            let from = data_root(&p);
            // "default": back to the usual folder; what is left there from
            // before goes aside first (as the app's "Back to the default folder…").
            let back = to == "default";
            let to = if back {
                glasslet_memo_core::default_root()
            } else {
                std::path::absolute(PathBuf::from(&to)).map_err(|e| CliError::err(e.to_string()))?
            };
            let aside = if back && to != from {
                service::set_aside(&to, &from).map_err(CliError::err)?
            } else {
                None
            };
            if let Some(a) = &aside {
                eprintln!("what was left in {} is now {}", to.display(), a.display());
            }
            let m = service::move_folder(&p, &from, &to).map_err(CliError::err)?;
            let mut plain = format!(
                "data folder is now {} ({} copied, {} already there). The old folder {} is unchanged; restart Memo.",
                to.display(),
                m.copied,
                m.same,
                from.display()
            );
            for r in &m.renamed {
                plain.push_str(&format!("\nname taken there, copied as: {r}"));
            }
            print_out(
                opts,
                &json!({"v": 1, "from": from, "to": to, "copied": m.copied, "same": m.same, "renamed": m.renamed, "skipped": m.skipped}),
                &plain,
            );
        }
        _ => unreachable!(),
    }
    Ok(())
}
