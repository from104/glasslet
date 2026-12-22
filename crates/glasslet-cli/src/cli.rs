//! Shared CLI plumbing: global options, exit codes, stdin, JSON output, and
//! Windows UTF-8 console setup.

use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;

use serde_json::{Value, json};

/// Exit codes mandated by the Glasslet Suite CLI spec:
/// 0 = success, 1 = runtime/data/calculation error, 2 = invalid usage.
pub const EXIT_OK: i32 = 0;
pub const EXIT_ERR: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

#[derive(Clone, Debug, Default)]
pub struct GlobalOpts {
    pub json: bool,
    pub config_dir: Option<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct CliError {
    pub code: i32,
    pub message: String,
}

impl CliError {
    pub fn err(msg: impl Into<String>) -> Self {
        Self {
            code: EXIT_ERR,
            message: msg.into(),
        }
    }

    pub fn usage(msg: impl Into<String>) -> Self {
        Self {
            code: EXIT_USAGE,
            message: msg.into(),
        }
    }
}

pub type CliResult<T> = Result<T, CliError>;

/// Extract global flags (`--json`, `--config-dir <PATH>`) that may appear
/// anywhere before `--`, leaving subcommand arguments intact.
pub fn extract_global_opts(args: &[String]) -> CliResult<(GlobalOpts, Vec<String>)> {
    let mut opts = GlobalOpts::default();
    let mut rest = Vec::with_capacity(args.len());
    let mut i = 0;
    let mut passthrough = false;
    while i < args.len() {
        let a = &args[i];
        if passthrough {
            rest.push(a.clone());
            i += 1;
            continue;
        }
        if a == "--" {
            passthrough = true;
            rest.push(a.clone());
            i += 1;
            continue;
        }
        if a == "--json" {
            opts.json = true;
            i += 1;
        } else if a == "--config-dir" {
            let val = args
                .get(i + 1)
                .filter(|v| !v.starts_with('-'))
                .ok_or_else(|| CliError::usage("--config-dir requires a path"))?;
            opts.config_dir = Some(PathBuf::from(val));
            i += 2;
        } else if let Some(val) = a.strip_prefix("--config-dir=") {
            if val.is_empty() {
                return Err(CliError::usage("--config-dir requires a path"));
            }
            opts.config_dir = Some(PathBuf::from(val));
            i += 1;
        } else {
            rest.push(a.clone());
            i += 1;
        }
    }
    Ok((opts, rest))
}

/// True when `arg` looks like a CLI flag (e.g. `-h`, `--to`), false for
/// negative numbers (`-40`, `-.5`), `-` (stdin), or expressions (`-(1+2)`).
pub fn is_flag(arg: &str) -> bool {
    if arg.starts_with("--") {
        return true;
    }
    let bytes = arg.as_bytes();
    bytes.len() >= 2 && bytes[0] == b'-' && bytes[1].is_ascii_alphabetic()
}

pub fn is_help(arg: &str) -> bool {
    arg == "-h" || arg == "--help"
}

/// The value after the option at `i`; `missing` is the error without one.
pub fn value_after<'a>(args: &'a [String], i: usize, missing: &str) -> CliResult<&'a String> {
    args.get(i + 1).ok_or_else(|| CliError::usage(missing))
}

/// Read all text from standard input.
pub fn read_stdin_all() -> CliResult<String> {
    let mut buf = String::new();
    io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| CliError::err(format!("Failed to read stdin: {e}")))?;
    Ok(buf)
}

/// Read stdin when it is piped (not an interactive terminal).
pub fn read_stdin_if_piped() -> CliResult<Option<String>> {
    if io::stdin().is_terminal() {
        return Ok(None);
    }
    Ok(Some(read_stdin_all()?))
}

/// Print structured JSON or plain text to stdout.
pub fn print_out(opts: &GlobalOpts, json_val: &Value, plain: &str) {
    if opts.json {
        println!("{}", serde_json::to_string(json_val).unwrap_or_default());
    } else if !plain.is_empty() {
        println!("{plain}");
    }
}

/// Print an error to stderr (as JSON when `--json` is active).
pub fn print_err(opts: &GlobalOpts, err: &CliError) {
    if opts.json {
        let obj = json!({
            "error": err.message,
            "exitCode": err.code,
        });
        eprintln!("{}", serde_json::to_string(&obj).unwrap_or_default());
    } else {
        eprintln!("error: {}", err.message);
    }
}

/// Ensure UTF-8 console output on Windows (PowerShell / cmd with Korean text).
#[cfg(windows)]
pub fn init_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleOutputCP(code_page_id: u32) -> i32;
        fn SetConsoleCP(code_page_id: u32) -> i32;
    }
    const CP_UTF8: u32 = 65001;
    // SAFETY: standard Win32 console code-page configuration.
    unsafe {
        let _ = SetConsoleOutputCP(CP_UTF8);
        let _ = SetConsoleCP(CP_UTF8);
    }
}

#[cfg(not(windows))]
pub fn init_console() {}
