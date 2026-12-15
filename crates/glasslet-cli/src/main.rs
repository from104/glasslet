//! Glasslet Suite command-line tool (`glasslet-cli`).
//!
//! One UI-free binary with a subcommand per Suite app (`calc` first; `memo`,
//! `todo`, `day`, `clock` follow with their respective apps).

mod calc;
mod cli;
mod clock;
mod day;
mod help;
mod memo;
mod memo_notes;
mod sync;
mod todo;
mod todo_source;
mod todo_sync;

use cli::{CliError, EXIT_OK, extract_global_opts, init_console, is_help, print_err};

const VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) const TOP_HELP: &str = "\
Glasslet Suite CLI — automation and scripting interface (no UI)

Usage:
  glasslet-cli [GLOBAL OPTIONS] <APP> [ARGS...]

Apps:
  calc                     64-digit calculator, units, currency, radix, history, memory
  clock                    alarms, timers, stopwatches, lunar dates, holidays
  day                      calendar: events, repeats, quick add, .ics import
  todo                     tasks: lists, dues, reminders, repeats, quick add
  agenda                   events and Todo due dates in one list

  memo                     memos: new, list, search, edit, trash, boards, Google Drive sync
  sync                     Google Drive: sign in, sync every app's part
  google                   Google accounts: list, add, sign in again, remove, Drive

Global options:
      --json               Machine-readable JSON output (a list: {\"v\": 1, \"items\": [...]})
      --config-dir <DIR>   Override Glasslet Suite config root
  -h, --help               Show this help
  -V, --version            Show version

Exit codes:
  0  Success
  1  Runtime, calculation, or I/O error
  2  Invalid command-line usage
  3  Stopped: the app must be running (clock timer, stopwatch), or a safety
     check held it (sync deletes, a board with memos without --yes)
  4  Locked: no or wrong password (memo)

Help:
  glasslet-cli <APP> --help, glasslet-cli <APP> <COMMAND> --help
  -h or --help anywhere shows help and runs nothing. A text that is
  \"-h\" or \"--help\" goes in by standard input (\"-\").

Bulk work:
  glasslet-cli sync pause [--for 1h]   automatic sync waits (every app, this PC)
  glasslet-cli memo import --jsonl     many memos from JSON lines, one password

Examples:
  glasslet-cli calc \"2^64+1\"
  glasslet-cli calc unit 10 km mi
  glasslet-cli calc cur 100 USD KRW
  glasslet-cli calc radix ff --to 2
  echo \"sin(30) + cos(60)\" | glasslet-cli calc --json";

fn main() {
    // Errors and panics to the log file (glasslet_shell::logfile).
    glasslet_shell::logfile::init("cli");
    init_console();
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let (opts, args) = match extract_global_opts(&raw_args) {
        Ok(v) => v,
        Err(e) => {
            print_err(&cli::GlobalOpts::default(), &e);
            std::process::exit(e.code);
        }
    };

    // `--config-dir` is a test folder: its secrets stay in it, never in the
    // OS keychain (GCAL-PARITY §F; the env-var runs do the same).
    if let Some(d) = &opts.config_dir
        && std::env::var_os("GLASSLET_SECRETS_DIR").is_none()
    {
        // SAFETY: at the start of main, before any other thread exists.
        unsafe { std::env::set_var("GLASSLET_SECRETS_DIR", d.join("secrets")) };
    }

    if args.is_empty() || is_help(&args[0]) {
        println!("{TOP_HELP}");
        std::process::exit(EXIT_OK);
    }
    if args[0] == "-V" || args[0] == "--version" {
        if opts.json {
            println!("{{\"name\":\"glasslet-cli\",\"version\":\"{VERSION}\"}}");
        } else {
            println!("glasslet-cli {VERSION}");
        }
        std::process::exit(EXIT_OK);
    }

    // Help runs nothing, wherever the flag stands (`day quick --help` must
    // not add an event named "--help").
    let calc_help;
    let calc_args = if help::wanted(&args) {
        match help::for_args(&args) {
            Some(h) => {
                println!("{h}");
                std::process::exit(EXIT_OK);
            }
            None => {
                calc_help = help::calc_args(&args[1..]);
                &calc_help[..]
            }
        }
    } else {
        &args[1..]
    };

    let res = match args[0].as_str() {
        "calc" => calc::run(calc_args, &opts),
        "clock" => clock::run(&args[1..], &opts),
        "day" => day::run(&args[1..], &opts),
        "agenda" => day::agenda(&args[1..], &opts),
        "todo" => todo::run(&args[1..], &opts),
        "memo" => memo::run(&args[1..], &opts),
        "sync" => sync::run(&args[1..], &opts),
        "google" => sync::google(&args[1..], &opts),
        other => Err(CliError::usage(format!(
            "Unknown command '{other}' (try `glasslet-cli --help`)"
        ))),
    };

    if let Err(e) = res {
        print_err(&opts, &e);
        std::process::exit(e.code);
    }
}
