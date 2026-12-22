//! `glasslet-cli memo new|ls|show|edit|…`: memos themselves (MEMO-DESIGN
//! §8). Everything goes through `glasslet-memo-core`'s `Store`, as the app
//! does: the same names, cards, trash and write lock. A running Memo sees
//! the change on its next scan.

use glasslet_num::to_int;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use glasslet_memo_core::store::{self, Store};
use glasslet_memo_core::{Card, search, share};
use serde_json::{Value, json};

use crate::cli::{CliError, CliResult, GlobalOpts, is_flag, print_out, read_stdin_all};
use crate::day::{no_more, take_flag, take_opt};

/// `memo lock --titles hide|show`: locked memos without (or with) their
/// `# title` line. Every locked memo is written again now, so the password
/// is needed when there is one.
fn lock_titles(ctx: &mut Ctx, t: &str, pw: &Pw) -> CliResult<()> {
    let hide = match t {
        "hide" | "hidden" => true,
        "show" | "shown" => false,
        _ => {
            return Err(CliError::usage(format!(
                "memo lock --titles: hide or show, not {t}"
            )));
        }
    };
    let locked: Vec<String> = ctx
        .store
        .memos
        .iter()
        .filter(|m| m.locked)
        .map(|m| m.path.clone())
        .collect();
    // Trashed locked memos keep their title line too.
    let trashed: Vec<String> = ctx
        .store
        .trash_list()
        .into_iter()
        .filter(|t| glasslet_memo_core::lock::is_locked(&t.text))
        .map(|t| t.text)
        .collect();
    if !locked.is_empty() || !trashed.is_empty() {
        if pw.is_none() {
            return Err(locked_err(
                "memo lock --titles: locked memos are written again; give the passwords with --password-stdin or --password-file",
            ));
        }
        // Each memo by its own key.
        for p in &locked {
            open_lock(&mut ctx.store, p, pw)?;
        }
        // The trash's where a password fits (the rest stay as they are).
        for t in &trashed {
            let _ = open_text(&mut ctx.store, t, "trash", pw);
        }
    }
    // The memos first, then the setting: a running Memo that takes the
    // setting in finds them written already (two writers would collide).
    ctx.store.vault.hide_titles = hide;
    let (n, failed) = if locked.is_empty() && trashed.is_empty() {
        (0, 0)
    } else {
        ctx.store.reseal_all()
    };
    crate::memo::set_hide_titles(ctx.opts, hide)?;
    let word = if hide { "hidden" } else { "shown" };
    let mut out = json!({"v": 1, "titles": word, "rewritten": n, "failed": failed});
    if !hide {
        warn(&mut out, plain_titles(&ctx.store, &locked));
    }
    print_out(
        ctx.opts,
        &out,
        &format!("locked memo titles {word}: {n} written again, {failed} failed"),
    );
    if failed > 0 {
        return Err(CliError::err(format!(
            "{failed} locked memos could not be written again; run it again"
        )));
    }
    Ok(())
}

pub const HELP: &str = "\
glasslet-cli memo — Glasslet Memo (sticky notes) from the command line

Usage:
  memo new TEXT|- [--title T] [--board B] [--tint T] [--created WHEN] [--open]
                                     a new memo (\"-\" reads standard input)
  memo import FILE... [--board B] [--tint T] [--created WHEN|file|now]
                                     one memo per .md, .markdown or .txt file (dated as
                                     the file, unless --created says otherwise)
  memo import --jsonl [--board B] [--tint T] [--created WHEN]
                                     one memo per line of standard input:
                                     {\"text\",\"title\",\"board\",\"tint\",\"created\"};
                                     a bad line makes nothing (exit 2, the lines named)
  memo ls [--board B] [--search Q] [--limit N] [--conflicts]
                                     newest first; --search ranks as the app does (초성 too)
  memo search Q [--board B] [--limit N]
  memo show ID [--raw]               the text (--raw: only the text, nothing added)
  memo edit ID [TEXT|-] [--append]   replace (or add to) the text; with neither, $EDITOR
  memo lock ID... [--new-key [--name N]|--key PREFIX]
                                     lock (encrypt) memos: with a new key (its own
                                     password), a key from `memo key ls`, or the key
                                     the password opens
  memo unlock ID...                  unlock for good (the plain text written back)
  memo lock --board B [--new-key [--name N]|--key PREFIX] | unlock --board B
                                     a locked board: its memos and new ones are locked;
                                     with a key, a password board (its own password)
  memo lock --change-password        a new password for every key the current one opens
                                     (stdin: the current, then the new)
  memo key ls                        the keys here: prefix, name, memos, boards (no secret)
  memo key split ID... [--name N]    those memos to a new key (stdin: current, then new)
  memo key merge PREFIX... --into PREFIX
                                     memos of keys moved to one key (--password-file)
  memo key passwd PREFIX             a new password for a key (stdin: current, then new)
  memo key rename PREFIX NAME        a key's name (shown on its password prompt)
  memo lock --titles hide|show       locked memos without (with) their `# title` line;
                                     every locked memo is written again
  memo hide                          a running Memo hides every locked memo now
  memo mv ID... BOARD                to another board (\"\" or / = the desktop)
  memo tint ID... T                  autumn, forest, azalea, amethyst, ocean, grey
  memo open [ID]                     show it in Glasslet Memo (no ID: the list)
  memo rm ID... [--purge]            to the trash (--purge deletes for good)
  memo restore ID...                 from the trash (ID as `memo trash ls` shows it)
  memo trash ls | trash empty [--yes]
  memo board list | board new NAME [--in B] | board rename B NAME | board delete B [--yes]
  memo sync [now|status|google|off|folder]   with Google Drive (memo sync --help)

ID: a memo's id (its file name without .md), the start of it, its path (업무/20261213-0130.md),
  or its title. Several matches: exit 2 and the candidates.
B: a board's path (업무/회의) or as the app shows it (업무 › 회의).
Locked memos: show, edit, lock and unlock read the password from the first
  line of standard input with --password-stdin (never from an argument). The
  rest of standard input is the text for `edit ID -` or a new password.
  --password-file F: several keys' passwords, one a line, `PREFIX<TAB>password`
  or the password alone (tried on each key, 32 tries at most). Each key has its
  own password (--new-key: the first line of --password-stdin, never a file
  line); one recovery key opens them all, printed once when it is made
  (--new-recovery makes another). new, import and mv into a locked board need a
  password too (import: one for every file or line); mv of a locked memo into a
  password board needs --reseal.
  A locked memo's first line (`# title`) stays plain text, on disk and on
  Google Drive, unless `memo lock --titles hide`: never put a secret in it.
  Writes that leave a title plain warn on stderr and in JSON \"warnings\".
  Board names and memo ids (dates) are never sealed.
WHEN (--created): 2018-03-01, \"2018-03-01 09:30\", 2018-03-01T09:30:00+09:00, or
  Unix milliseconds; local time without an offset. The id and file time say it.
Options: --json, --config-dir DIR, --data-dir DIR (or GLASSLET_MEMO_DIR).
Exit codes: 0 ok, 1 error, 2 usage, 3 stopped by a safety check, 4 locked
  (no or wrong password).";

/// The exit code of a locked memo without its password.
const EXIT_LOCKED: i32 = 4;

fn locked_err(msg: impl Into<String>) -> CliError {
    CliError {
        code: EXIT_LOCKED,
        message: msg.into(),
    }
}

/// Passwords given to a command: the first line of standard input
/// (`--password-stdin`) and the lines of `--password-file FILE`
/// (`PREFIX<TAB>password` or the password alone). Never from argv.
#[derive(Default)]
struct Pw {
    items: Vec<(Option<String>, glasslet_memo_core::lock::Zeroizing<String>)>,
    /// Argon2 runs so far (each costs 64 MiB and a moment).
    tries: std::cell::Cell<usize>,
    /// The first item is `--password-stdin`'s line.
    stdin: bool,
}

/// Unprefixed passwords are tried on each key id that must open, up to
/// this many runs in all; past it the command asks for key prefixes.
const MAX_TRIES: usize = 32;

impl Pw {
    fn is_some(&self) -> bool {
        !self.items.is_empty()
    }
    fn is_none(&self) -> bool {
        self.items.is_empty()
    }
    /// The first password (a new key's, `--set`'s).
    /// A new key's password: `--password-stdin`'s line only, never a
    /// line of `--password-file` (those are other keys' passwords).
    fn new_password(&self) -> CliResult<String> {
        match self.items.first() {
            Some((_, p)) if self.stdin => Ok(p.to_string()),
            _ => Err(CliError::usage(
                "--new-key: the new password is the first line of --password-stdin; --password-file holds other keys' passwords",
            )),
        }
    }
    /// The passwords to try on key `id`: those with its prefix, else the
    /// ones with none.
    fn for_key(&self, id: &[u8; 16]) -> Vec<&str> {
        let hex = glasslet_memo_core::lock::id_hex(id);
        let named: Vec<&str> = self
            .items
            .iter()
            .filter(|(p, _)| {
                p.as_ref()
                    .is_some_and(|p| hex.starts_with(&p.to_lowercase()))
            })
            .map(|(_, pw)| pw.as_str())
            .collect();
        if !named.is_empty() {
            return named;
        }
        self.items
            .iter()
            .filter(|(p, _)| p.is_none())
            .map(|(_, pw)| pw.as_str())
            .collect()
    }
}

/// `--password-stdin` and `--password-file FILE`. What follows the stdin
/// line stays for `edit ID -` and a new password's line.
fn read_passwords(a: &mut Vec<String>) -> CliResult<Pw> {
    let mut pw = Pw::default();
    if take_flag(a, "--password-stdin") {
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .map_err(|e| CliError::err(format!("Failed to read stdin: {e}")))?;
        let p = line.trim_end_matches(['\n', '\r']).to_string();
        if p.is_empty() {
            return Err(CliError::usage("--password-stdin: the first line is empty"));
        }
        pw.items
            .push((None, glasslet_memo_core::lock::Zeroizing::new(p)));
        pw.stdin = true;
    }
    if let Some(f) = take_opt(a, "--password-file")? {
        let text = glasslet_memo_core::lock::Zeroizing::new(
            std::fs::read_to_string(&f).map_err(|e| CliError::err(format!("{f}: {e}")))?,
        );
        warn_readable(&f);
        for l in text.lines() {
            let l = l.trim_end_matches('\r');
            if l.is_empty() {
                continue;
            }
            let item = match l.split_once('\t') {
                Some((p, w)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_hexdigit()) => {
                    (Some(p.to_string()), w.to_string())
                }
                _ => (None, l.to_string()),
            };
            if !item.1.is_empty() {
                pw.items
                    .push((item.0, glasslet_memo_core::lock::Zeroizing::new(item.1)));
            }
        }
        if pw.items.is_empty() {
            return Err(CliError::usage(format!(
                "--password-file {f}: no password in it"
            )));
        }
    }
    Ok(pw)
}

/// A password file others may read: said on stderr.
fn warn_readable(f: &str) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(m) = std::fs::metadata(f)
            && m.is_file()
            && m.permissions().mode() & 0o077 != 0
        {
            eprintln!("warning: {f} can be read by other users (chmod 600 it)");
        }
    }
    #[cfg(not(unix))]
    let _ = f;
}

/// Open the key of a locked text (a memo's, a board's check) with the
/// passwords given. Nothing to do when it is open already.
fn open_text(store: &mut Store, text: &str, what: &str, pw: &Pw) -> CliResult<()> {
    use glasslet_memo_core::lock::{self, LockError};
    let Some(info) = lock::key_info(text) else {
        return Err(CliError::err(format!("{what}: the locked memo is damaged")));
    };
    if store.vault.is_key_open(&info.id) || store.vault.decrypt(text).is_ok() {
        return Ok(());
    }
    if pw.is_none() {
        return Err(locked_err(format!(
            "{what} is locked; give its password with --password-stdin or --password-file"
        )));
    }
    let cands = pw.for_key(&info.id);
    for p in &cands {
        if pw.tries.get() >= MAX_TRIES {
            return Err(locked_err(format!(
                "{what}: too many tries; name the key of each password in --password-file (PREFIX<TAB>password, prefixes from `memo key ls`)"
            )));
        }
        pw.tries.set(pw.tries.get() + 1);
        match store.vault.open_with_password(p, text) {
            Ok(_) => return Ok(()),
            Err(LockError::Wrong) => {}
            Err(e) => return Err(CliError::err(format!("{what}: {e}"))),
        }
    }
    Err(locked_err(format!(
        "{what}: wrong password (key {})",
        &lock::id_hex(&info.id)[..8]
    )))
}

/// Open the lock with the password, when the memo needs it.
fn open_lock(store: &mut Store, path: &str, pw: &Pw) -> CliResult<()> {
    let locked = store.get(path).is_some_and(|m| m.locked);
    if !locked {
        return Ok(());
    }
    let text = store.get(path).map(|m| m.text.clone()).unwrap_or_default();
    open_text(store, &text, id_of(path), pw)
}

/// Open what new memos in a locked board need: a password board's key,
/// else a key the password opens (an older locked board takes it).
fn open_board(store: &mut Store, folder: &str, pw: &Pw) -> CliResult<()> {
    match store.board_check(folder) {
        Some(t) => {
            open_text(store, &t, &format!("board {}", board_label(folder)), pw)?;
            if let Some(k) = store.board_key(folder) {
                store.vault.set_current(&k);
            }
            Ok(())
        }
        None => open_any(store, pw),
    }
}

fn board_label(folder: &str) -> &str {
    if folder.is_empty() { "/" } else { folder }
}

/// Open a key that the password opens among the locked memos here (one
/// try per key id); new locks take it.
fn open_any(store: &mut Store, pw: &Pw) -> CliResult<()> {
    let mut seen: Vec<[u8; 16]> = Vec::new();
    let texts: Vec<String> = store
        .memos
        .iter()
        .filter(|m| m.locked)
        .map(|m| m.text.clone())
        .collect();
    if texts.is_empty() {
        return Err(CliError::usage(
            "no memo is locked yet; make the first key with memo lock ID --new-key",
        ));
    }
    let mut last = None;
    for t in texts {
        let Some(id) = glasslet_memo_core::lock::key_id(&t) else {
            continue;
        };
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        match open_text(store, &t, "key", pw) {
            Ok(()) => {
                store.vault.set_current(&id);
                return Ok(());
            }
            Err(e) if e.code == EXIT_LOCKED && pw.tries.get() < MAX_TRIES => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| locked_err("wrong password")))
}

/// The next line of standard input (after `--password-stdin`'s): a new
/// password.
fn next_password_line(what: &str) -> CliResult<glasslet_memo_core::lock::Zeroizing<String>> {
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| CliError::err(format!("Failed to read stdin: {e}")))?;
    let pw = line.trim_end_matches(['\n', '\r']).to_string();
    if pw.is_empty() {
        return Err(CliError::usage(format!(
            "{what}: the new password's line on standard input is empty"
        )));
    }
    Ok(glasslet_memo_core::lock::Zeroizing::new(pw))
}

/// A store error that means "the lock is shut" as exit code 4.
fn lock_io_err(what: &str, e: &std::io::Error) -> CliError {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        locked_err(format!(
            "{what}: locked; give the password with --password-stdin"
        ))
    } else {
        io_err(what, e)
    }
}

/// Width and height of a card on a board (the app's own new memo).
const BOARD_CARD: f64 = 260.0;

pub struct Ctx<'a> {
    pub opts: &'a GlobalOpts,
    pub store: Store,
}

impl<'a> Ctx<'a> {
    pub fn open(opts: &'a GlobalOpts, root: &Path) -> CliResult<Ctx<'a>> {
        let mut store =
            Store::open(root).map_err(|e| CliError::err(format!("{}: {e}", root.display())))?;
        store.vault.hide_titles = crate::memo::prefs(opts).hide_locked_titles;
        store.pin_recovery(&crate::memo::paths(opts)?.state);
        Ok(Ctx { opts, store })
    }
}

fn io_err(what: &str, e: &std::io::Error) -> CliError {
    CliError::err(format!("{what}: {e}"))
}

/// A memo's id: its file name without `.md`.
pub fn id_of(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md")
        .or_else(|| name.strip_suffix(".markdown"))
        .unwrap_or(name)
}

/// "업무 › 회의", "업무/회의/", "/" → the folder path ("" = the desktop).
pub fn board_arg(s: &str) -> String {
    s.split(['›', '/'])
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

fn board_known(store: &Store, b: &str) -> CliResult<String> {
    let folder = board_arg(b);
    if folder.is_empty() || store.boards.contains(&folder) {
        Ok(folder)
    } else {
        Err(CliError::err(format!(
            "no board '{b}' (memo board list; memo board new makes one)"
        )))
    }
}

fn tint_arg(t: &str) -> CliResult<&'static str> {
    glasslet_shell::tint::canonical(t).ok_or_else(|| {
        CliError::usage(format!(
            "unknown tint '{t}' ({})",
            glasslet_shell::tint::TINTS.join(", ")
        ))
    })
}

/// One way an ID can name a memo: (its path, its title) → a match.
type Test<'q> = dyn Fn(&str, &str) -> bool + 'q;

/// Paths that match `q`, best kind of match first: a path, an id, the
/// start of an id, a title (case ignored), the start of a title.
fn matches<'a>(paths: &(impl Iterator<Item = (&'a str, String)> + Clone), q: &str) -> Vec<String> {
    let q = q.trim();
    let qp = q.trim_start_matches('/');
    let ql = q.to_lowercase();
    let tests: [&Test<'_>; 5] = [
        &|p, _| p == qp || p.strip_suffix(".md") == Some(qp),
        &|p, _| id_of(p) == q,
        &|p, _| id_of(p).starts_with(q),
        &|_, t| t.to_lowercase() == ql,
        &|_, t| t.to_lowercase().starts_with(&ql),
    ];
    for test in tests {
        let hit: Vec<String> = paths
            .clone()
            .filter(|(p, t)| test(p, t))
            .map(|(p, _)| p.to_string())
            .collect();
        if !hit.is_empty() {
            return hit;
        }
    }
    Vec::new()
}

fn one(hit: Vec<String>, q: &str, what: &str) -> CliResult<String> {
    match hit.len() {
        0 => Err(CliError::err(format!("no {what} \"{q}\""))),
        1 => Ok(hit.into_iter().next().unwrap_or_default()),
        n => Err(CliError::usage(format!(
            "\"{q}\" matches {n} {what}s:\n  {}",
            hit.iter()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n  ")
        ))),
    }
}

/// The memo `q` names (its path).
pub fn resolve(store: &Store, q: &str) -> CliResult<String> {
    if q.trim().is_empty() {
        return Err(CliError::usage("an empty ID"));
    }
    let it = store.memos.iter().map(|m| (m.path.as_str(), m.title()));
    one(matches(&it, q), q, "memo")
}

fn ids(args: &[String], usage: &str) -> CliResult<Vec<String>> {
    if args.is_empty() {
        return Err(CliError::usage(usage.to_string()));
    }
    if let Some(f) = args.iter().find(|a| is_flag(a)) {
        return Err(CliError::usage(format!("unexpected '{f}'")));
    }
    Ok(args.to_vec())
}

pub fn memo_json(store: &mut Store, path: &str, with_text: bool) -> Value {
    let card = store.card(path);
    let Some(m) = store.get(path) else {
        return Value::Null;
    };
    let mut v = json!({
        "id": id_of(&m.path),
        "path": m.path,
        "board": m.board(),
        "title": m.title(),
        "tint": card.map_or_else(|| glasslet_memo_core::DEFAULT_TINT.into(), |c| c.tint),
        "modified": glasslet_shell::time::datetime(to_int::<i64>(m.modified)),
        "modified_ms": m.modified,
        "bytes": m.len,
        "conflict": m.conflict,
        "locked": m.locked,
    });
    if with_text {
        // A locked memo's text only with its lock open.
        let path = m.path.clone();
        if let Ok(t) = store.plain(&path) {
            v["text"] = Value::String(t);
        }
    }
    v
}

fn line(store: &Store, path: &str) -> String {
    let Some(m) = store.get(path) else {
        return path.to_string();
    };
    let t = glasslet_shell::time::datetime(to_int::<i64>(m.modified));
    let when = t.get(..16).unwrap_or(&t);
    let board = if m.board().is_empty() {
        String::new()
    } else {
        format!("  [{}]", m.board().replace('/', " › "))
    };
    let title = m.title();
    let title = match (title.is_empty(), m.locked) {
        (false, _) => title.as_str(),
        (true, true) => "(locked)",
        (true, false) => "(empty)",
    };
    format!("{}  {when}  {title}{board}", id_of(&m.path))
}

/// A new memo in `folder`, as the app's own: a free place on the board,
/// on top, `tint`.
fn create(
    store: &mut Store,
    folder: &str,
    text: &str,
    tint: &str,
    at_ms: Option<i64>,
) -> CliResult<String> {
    let b = store.board_mut(folder);
    let (x, y) = b.free_spot(4);
    let mut card = Card::new(x, y, tint);
    card.z = b.top_z() + 1;
    if !folder.is_empty() {
        card.w = BOARD_CARD;
        card.h = BOARD_CARD;
    }
    store
        .create_at(folder, text, Some(card), at_ms)
        .map_err(|e| lock_io_err("could not make a memo", &e))
}

/// `--created WHEN`: 2018-03-01, 2018-03-01 09:30, 2018-03-01T09:30:00,
/// an RFC 3339 time (with Z or an offset), or Unix milliseconds. Local time
/// when no offset is given.
fn created_arg(s: &str) -> CliResult<i64> {
    let s = s.trim();
    let bad = || {
        CliError::usage(format!(
            "--created: not a date ({s}); use 2018-03-01, \"2018-03-01 09:30\" or 2018-03-01T09:30:00+09:00"
        ))
    };
    // 1970 to 9999: the id is a four-digit year.
    let fits = |ms: i64| -> CliResult<i64> {
        if (0..253_402_300_800_000).contains(&ms) {
            Ok(ms)
        } else {
            Err(CliError::usage(format!(
                "--created: {s} is not between 1970 and 9999"
            )))
        }
    };
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        // Milliseconds only: ten digits would be seconds, read wrong.
        if s.len() < 12 {
            return Err(CliError::usage(format!(
                "--created: {s} looks like seconds; give Unix milliseconds or a date"
            )));
        }
        return fits(s.parse::<i64>().map_err(|_| bad())?);
    }
    if s.contains('[') {
        return Err(CliError::usage(format!(
            "--created: {s}: give an offset (+09:00), not a zone name"
        )));
    }
    if let Ok(t) = s.parse::<jiff::Timestamp>() {
        return fits(t.as_millisecond());
    }
    let tz = jiff::tz::TimeZone::system();
    let civil = s
        .parse::<jiff::civil::DateTime>()
        .or_else(|_| {
            s.parse::<jiff::civil::Date>()
                .map(|d| d.to_datetime(jiff::civil::Time::midnight()))
        })
        .map_err(|_| bad())?;
    civil
        .to_zoned_datetime(tz)
        .map_err(|_| bad())
        .and_then(|z| fits(z.timestamp().as_millisecond()))
}

/// Locked memos among `paths` whose `# title` line is plain text.
fn plain_titles(store: &Store, paths: &[String]) -> Option<String> {
    let n = paths
        .iter()
        .filter_map(|p| store.get(p))
        .filter(|m| m.locked && !glasslet_memo_core::lock::title(&m.text).is_empty())
        .count();
    (n > 0).then(|| {
        format!(
            "{n} locked memo(s) keep their first line (# title) as plain text, on disk and on \
             Google Drive; `glasslet-cli memo lock --titles hide --password-stdin` seals titles too"
        )
    })
}

/// The warning to standard error and to the JSON (`warnings`).
fn warn(v: &mut Value, w: Option<String>) {
    if let Some(w) = w {
        eprintln!("warning: {w}");
        v["warnings"] = json!([w]);
    }
}

fn new(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let title = take_opt(&mut a, "--title")?;
    let board = take_opt(&mut a, "--board")?;
    let tint = take_opt(&mut a, "--tint")?
        .map(|t| tint_arg(&t))
        .transpose()?
        .unwrap_or(glasslet_memo_core::DEFAULT_TINT);
    let open = take_flag(&mut a, "--open");
    let at = take_opt(&mut a, "--created")?
        .map(|c| created_arg(&c))
        .transpose()?;
    let pw = read_passwords(&mut a)?;
    let body = match a.first().map(String::as_str) {
        Some("-") => {
            let b = read_stdin_all()?;
            a.remove(0);
            b
        }
        Some(s) if !is_flag(s) => a.remove(0),
        _ if title.is_some() => String::new(),
        _ => {
            return Err(CliError::usage(
                "memo new TEXT|- [--title T] [--board B] [--tint T]",
            ));
        }
    };
    no_more(&a)?;
    let folder = match &board {
        Some(b) => board_known(&ctx.store, b)?,
        None => String::new(),
    };
    if ctx.store.board_locked(&folder) && pw.is_some() {
        open_board(&mut ctx.store, &folder, &pw)?;
    } else if pw.is_some() {
        return Err(CliError::usage(
            "memo new: --password-stdin, but the board is not locked; the memo would be plain text",
        ));
    }
    let text = share::memo_text(title.as_deref(), &body)
        .map_err(|r| CliError::err(r.message().to_string()))?;
    let path = create(&mut ctx.store, &folder, &text, tint, at)?;
    if open {
        open_in_app(&path)?;
    }
    let v = memo_json(&mut ctx.store, &path, false);
    let mut out = json!({"v": 1, "memo": v, "opened": open});
    warn(
        &mut out,
        plain_titles(&ctx.store, std::slice::from_ref(&path)),
    );
    print_out(
        ctx.opts,
        &out,
        &format!("added {}", line(&ctx.store, &path)),
    );
    Ok(())
}

/// One memo `import` makes.
struct Planned {
    source: String,
    folder: String,
    text: String,
    tint: &'static str,
    at: Option<i64>,
}

/// `--created` of `import`: a date, `file` (the file's own time) or `now`.
enum Created {
    File,
    Now,
    At(i64),
}

fn import(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    const USAGE: &str = "memo import FILE...|--jsonl [--board B] [--tint T] [--created WHEN|file|now] [--password-stdin]";
    let mut a = args.to_vec();
    let board = take_opt(&mut a, "--board")?;
    let tint = take_opt(&mut a, "--tint")?
        .map(|t| tint_arg(&t))
        .transpose()?
        .unwrap_or(glasslet_memo_core::DEFAULT_TINT);
    let jsonl = take_flag(&mut a, "--jsonl");
    let created = match take_opt(&mut a, "--created")?.as_deref() {
        Some("file") if jsonl => {
            return Err(CliError::usage(
                "memo import --jsonl: --created file needs files",
            ));
        }
        None if jsonl => Created::Now,
        None | Some("file") => Created::File,
        Some("now") => Created::Now,
        Some(w) => Created::At(created_arg(w)?),
    };
    let pw = read_passwords(&mut a)?;
    let folder = match &board {
        Some(b) => board_known(&ctx.store, b)?,
        None => String::new(),
    };
    let (plan, refused) = if jsonl {
        if a.first().is_some_and(|x| x == "-") {
            a.remove(0);
        }
        no_more(&a)?;
        (plan_lines(ctx, &folder, tint, &created)?, Vec::new())
    } else {
        plan_files(&ids(&a, USAGE)?, &folder, tint, &created)
    };
    // A locked board: its lock opened once for every memo.
    let mut boards: Vec<String> = plan.iter().map(|p| p.folder.clone()).collect();
    boards.dedup();
    let locked = boards.iter().any(|b| ctx.store.board_locked(b));
    if !locked && pw.is_some() && !plan.is_empty() {
        return Err(CliError::usage(
            "memo import: --password-stdin, but no board here is locked; the memos would be plain text (name a locked board)",
        ));
    }
    if locked {
        if pw.is_none() {
            return Err(locked_err(
                "memo import: a board is locked; give the password with --password-stdin",
            ));
        }
        for b in boards
            .iter()
            .filter(|b| ctx.store.board_locked(b))
            .cloned()
            .collect::<Vec<_>>()
        {
            open_board(&mut ctx.store, &b, &pw)?;
        }
    }
    let mut made = Vec::new();
    let mut failed = None;
    for p in &plan {
        match create(&mut ctx.store, &p.folder, &p.text, p.tint, p.at) {
            Ok(path) => made.push(path),
            Err(e) => {
                failed = Some(CliError {
                    code: e.code,
                    message: format!("{}: {}", p.source, e.message),
                });
                break;
            }
        }
    }
    let mut lines: Vec<String> = made
        .iter()
        .map(|p| format!("added {}", line(&ctx.store, p)))
        .collect();
    for (f, why) in &refused {
        lines.push(format!("not taken: {f}: {why}"));
    }
    let memos: Vec<Value> = made
        .iter()
        .map(|p| memo_json(&mut ctx.store, p, false))
        .collect();
    let refused_json: Vec<Value> = refused
        .iter()
        .map(|(f, why)| json!({"file": f, "reason": why}))
        .collect();
    let mut out = json!({"v": 1, "memos": memos, "refused": refused_json});
    warn(&mut out, plain_titles(&ctx.store, &made));
    print_out(ctx.opts, &out, &lines.join("\n"));
    if let Some(e) = failed {
        return Err(e);
    }
    if made.is_empty() {
        return Err(CliError::err("no memo made"));
    }
    Ok(())
}

/// The memos of `import --jsonl`, from standard input. Every line is checked
/// before any memo is made: a bad line makes nothing (exit 2 and the lines).
fn plan_lines(
    ctx: &Ctx,
    folder: &str,
    tint: &'static str,
    created: &Created,
) -> CliResult<Vec<Planned>> {
    let mut plan = Vec::new();
    let input = read_stdin_all()?;
    let mut bad = Vec::new();
    for (i, l) in input.lines().enumerate() {
        if l.trim().is_empty() {
            continue;
        }
        match planned_line(ctx, l, folder, tint, created) {
            Ok(p) => plan.push(Planned {
                source: format!("line {}", i + 1),
                ..p
            }),
            Err(e) => bad.push(format!("line {}: {e}", i + 1)),
        }
    }
    if !bad.is_empty() {
        return Err(CliError::usage(format!(
            "memo import --jsonl: nothing made\n{}",
            bad.join("\n")
        )));
    }
    Ok(plan)
}

/// The memos of `import FILE...`, and the files not taken with the reason.
fn plan_files(
    files: &[String],
    folder: &str,
    tint: &'static str,
    created: &Created,
) -> (Vec<Planned>, Vec<(String, String)>) {
    let mut plan = Vec::new();
    let mut refused = Vec::new();
    for f in files {
        match share::file_text(Path::new(f)) {
            Ok(text) => {
                let at = match created {
                    Created::File => std::fs::metadata(f)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| to_int::<i64>(d.as_millis())),
                    Created::Now => None,
                    Created::At(ms) => Some(*ms),
                };
                plan.push(Planned {
                    source: f.clone(),
                    folder: folder.to_string(),
                    text,
                    tint,
                    at,
                });
            }
            Err(r) => refused.push((f.clone(), r.message().to_string())),
        }
    }
    (plan, refused)
}

/// One line of `memo import --jsonl`: {"text", "title", "board", "tint",
/// "created"}; text or title is needed.
fn planned_line(
    ctx: &Ctx,
    l: &str,
    folder: &str,
    tint: &'static str,
    created: &Created,
) -> Result<Planned, String> {
    let v: Value = serde_json::from_str(l).map_err(|e| format!("not JSON: {e}"))?;
    let Some(o) = v.as_object() else {
        return Err("not a JSON object".into());
    };
    if let Some(k) = o
        .keys()
        .find(|k| !matches!(k.as_str(), "text" | "title" | "board" | "tint" | "created"))
    {
        return Err(format!(
            "unknown key \"{k}\" (text, title, board, tint, created)"
        ));
    }
    let field = |k: &str| -> Result<Option<&str>, String> {
        match o.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.as_str())),
            Some(_) => Err(format!("\"{k}\" is not a string")),
        }
    };
    // "created" may be a number (Unix ms, as `modified_ms` prints it).
    let created_ms = match o.get("created") {
        Some(Value::Number(n)) => Some(
            created_arg(&n.as_i64().ok_or("\"created\" is not whole ms")?.to_string())
                .map_err(|e| e.message)?,
        ),
        _ => None,
    };
    let title = field("title")?;
    let body = field("text")?.unwrap_or_default();
    if title.is_none() && body.is_empty() {
        return Err("no text and no title".into());
    }
    let text = share::memo_text(title, body).map_err(|r| r.message().to_string())?;
    let folder = match field("board")? {
        Some(b) => board_known(&ctx.store, b).map_err(|e| e.message)?,
        None => folder.to_string(),
    };
    let tint = match field("tint")? {
        Some(t) => tint_arg(t).map_err(|e| e.message)?,
        None => tint,
    };
    let created_text = if created_ms.is_some() {
        None
    } else {
        field("created")?
    };
    let at = match (created_text, created) {
        _ if created_ms.is_some() => created_ms,
        (Some(c), _) => Some(created_arg(c).map_err(|e| e.message)?),
        (None, Created::At(ms)) => Some(*ms),
        (None, _) => None,
    };
    Ok(Planned {
        source: String::new(),
        folder,
        text,
        tint,
        at,
    })
}

fn ls(ctx: &mut Ctx, args: &[String], query: Option<String>) -> CliResult<()> {
    let mut a = args.to_vec();
    let board = take_opt(&mut a, "--board")?;
    let q = match query {
        Some(q) => Some(q),
        None => take_opt(&mut a, "--search")?,
    };
    let limit = take_opt(&mut a, "--limit")?
        .map(|n| {
            n.parse::<usize>()
                .map_err(|_| CliError::usage(format!("--limit needs a number, not '{n}'")))
        })
        .transpose()?;
    let conflicts = take_flag(&mut a, "--conflicts");
    no_more(&a)?;
    let folder = board.map(|b| board_known(&ctx.store, &b)).transpose()?;
    let shown: Vec<&glasslet_memo_core::Memo> = ctx
        .store
        .memos
        .iter()
        .filter(|m| folder.as_deref().is_none_or(|f| m.board() == f))
        .filter(|m| !conflicts || m.conflict)
        .collect();
    let mut paths: Vec<String> = match q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        Some(q) => {
            let prepared: Vec<search::Prepared> = shown
                .iter()
                .map(|m| search::Prepared::new(&if m.locked { m.title() } else { m.text.clone() }))
                .collect();
            search::rank(prepared.iter(), q)
                .into_iter()
                .map(|(i, _)| shown[i].path.clone())
                .collect()
        }
        None => shown.iter().map(|m| m.path.clone()).collect(),
    };
    if let Some(n) = limit {
        paths.truncate(n);
    }
    let plain = paths
        .iter()
        .map(|p| line(&ctx.store, p))
        .collect::<Vec<_>>()
        .join("\n");
    let items: Vec<Value> = paths
        .iter()
        .map(|p| memo_json(&mut ctx.store, p, false))
        .collect();
    print_out(
        ctx.opts,
        &json!({"v": 1, "root": ctx.store.root, "items": items}),
        &plain,
    );
    Ok(())
}

fn show(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let raw = take_flag(&mut a, "--raw");
    let pw = read_passwords(&mut a)?;
    let q = a
        .first()
        .cloned()
        .ok_or_else(|| CliError::usage("memo show ID [--raw] [--password-stdin]"))?;
    no_more(&a[1..])?;
    let path = resolve(&ctx.store, &q)?;
    open_lock(&mut ctx.store, &path, &pw)?;
    if let Err(e) = ctx.store.plain(&path) {
        return Err(CliError::err(format!("{}: {e}", id_of(&path))));
    }
    let v = memo_json(&mut ctx.store, &path, true);
    let text = v["text"].as_str().unwrap_or_default();
    if raw && !ctx.opts.json {
        print!("{text}");
        return Ok(());
    }
    let plain = format!(
        "{}\nid: {}  board: {}  tint: {}  changed: {}\n\n{}",
        v["title"].as_str().unwrap_or_default(),
        v["id"].as_str().unwrap_or_default(),
        if v["board"] == "" {
            "(desktop)"
        } else {
            v["board"].as_str().unwrap_or_default()
        },
        v["tint"].as_str().unwrap_or_default(),
        v["modified"].as_str().unwrap_or_default(),
        text.trim_end()
    );
    print_out(ctx.opts, &json!({"v": 1, "memo": v}), &plain);
    Ok(())
}

/// The text after `$EDITOR` (`$VISUAL` first) changed a copy of it.
/// Edit a copy of the memo in $VISUAL or $EDITOR. The copy stays until the
/// memo is written (`done_editing`), so an edit is never lost.
fn in_editor(path: &str, text: &str) -> CliResult<(String, PathBuf)> {
    let set = |k: &str| std::env::var(k).ok().filter(|e| !e.trim().is_empty());
    let editor = set("VISUAL").or_else(|| set("EDITOR")).ok_or_else(|| {
        CliError::usage("memo edit ID TEXT|- (or set EDITOR to edit in an editor)")
    })?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let tmp: PathBuf = std::env::temp_dir().join(format!(
        "glasslet-memo-{}-{}-{nanos:08x}.md",
        std::process::id(),
        id_of(path)
    ));
    // A new file only this user reads: never one someone else left there.
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(&tmp)
        .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
        .map_err(|e| io_err(&tmp.display().to_string(), &e))?;
    // The editor may carry arguments ("code -w").
    let mut parts = editor.split_whitespace();
    let prog = parts.next().unwrap_or_default();
    let status = std::process::Command::new(prog)
        .args(parts)
        .arg(&tmp)
        .status();
    let back = std::fs::read_to_string(&tmp);
    match status {
        Ok(s) if s.success() => match back {
            Ok(b) => Ok((b, tmp)),
            Err(e) => Err(io_err(&tmp.display().to_string(), &e)),
        },
        Ok(s) => {
            let _ = std::fs::remove_file(&tmp);
            Err(CliError::err(format!(
                "{prog} ended with {s}; nothing saved"
            )))
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(io_err(prog, &e))
        }
    }
}

fn edit(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let append = take_flag(&mut a, "--append");
    let pw = read_passwords(&mut a)?;
    let q = if a.is_empty() || is_flag(&a[0]) {
        return Err(CliError::usage(
            "memo edit ID [TEXT|-] [--append] [--password-stdin]",
        ));
    } else {
        a.remove(0)
    };
    let path = resolve(&ctx.store, &q)?;
    open_lock(&mut ctx.store, &path, &pw)?;
    // A locked memo is edited as its plain text and locked again on write.
    let old = match ctx.store.plain(&path) {
        Ok(t) => (t, ctx.store.get(&path).is_some_and(|m| m.lossy)),
        Err(e) => return Err(CliError::err(format!("{}: {e}", id_of(&path)))),
    };
    if old.1 {
        return Err(CliError::err(format!(
            "{path} is not UTF-8 text; Memo never writes it"
        )));
    }
    let given = match a.first().map(String::as_str) {
        Some("-") => {
            a.remove(0);
            Some(read_stdin_all()?)
        }
        Some(s) if !is_flag(s) => Some(a.remove(0)),
        _ => None,
    };
    no_more(&a)?;
    // An editor works on a plain copy in a file: never for a locked memo.
    if given.is_none() && ctx.store.get(&path).is_some_and(|m| m.locked) {
        return Err(CliError::usage(
            "a locked memo is not edited in $EDITOR (its text would sit in a file); give TEXT or -",
        ));
    }
    let mut edited: Option<PathBuf> = None;
    let new = match given {
        Some(t) if append => {
            let mut s = old.0.clone();
            if !s.is_empty() && !s.ends_with('\n') {
                s.push('\n');
            }
            s.push_str(&t);
            if !s.ends_with('\n') {
                s.push('\n');
            }
            s
        }
        Some(t) => t,
        None if append => return Err(CliError::usage("memo edit ID TEXT|- --append")),
        None => {
            let (t, copy) = in_editor(&path, &old.0)?;
            edited = Some(copy);
            t
        }
    };
    // The editor's copy goes once the memo has the text; else it stays.
    let done = |copy: &Option<PathBuf>| {
        if let Some(c) = copy {
            let _ = std::fs::remove_file(c);
        }
    };
    if new == old.0 {
        done(&edited);
        print_out(
            ctx.opts,
            &json!({"v": 1, "memo": memo_json(&mut ctx.store, &path, false), "changed": false}),
            "unchanged",
        );
        return Ok(());
    }
    let kept = |copy: &Option<PathBuf>| {
        copy.as_ref()
            .map(|c| format!("; the edit is kept in {}", c.display()))
            .unwrap_or_default()
    };
    let written = ctx
        .store
        .write_checked(&path, &new)
        .map_err(|e| CliError::err(format!("{path}: {e}{}", kept(&edited))))?;
    if !written {
        return Err(CliError::err(format!(
            "{path} changed on disk meanwhile; nothing written (try again){}",
            kept(&edited)
        )));
    }
    done(&edited);
    let mut out = json!({"v": 1, "memo": memo_json(&mut ctx.store, &path, false), "changed": true});
    warn(
        &mut out,
        plain_titles(&ctx.store, std::slice::from_ref(&path)),
    );
    print_out(
        ctx.opts,
        &out,
        &format!("saved {}", line(&ctx.store, &path)),
    );
    Ok(())
}

fn mv(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let usage = "memo mv ID... BOARD [--password-stdin|--password-file F] [--reseal]";
    let mut a = args.to_vec();
    let reseal = take_flag(&mut a, "--reseal");
    let pw = read_passwords(&mut a)?;
    let mut a = ids(&a, usage)?;
    if a.len() < 2 {
        return Err(CliError::usage(usage));
    }
    let to = board_known(&ctx.store, &a.pop().unwrap_or_default())?;
    let paths = a
        .iter()
        .map(|q| resolve(&ctx.store, q))
        .collect::<CliResult<Vec<_>>>()?;
    if ctx.store.board_locked(&to) && pw.is_some() {
        open_board(&mut ctx.store, &to, &pw)?;
        // Into a password board, a locked memo is sealed again: its own
        // key must open too.
        if ctx.store.board_key(&to).is_some() {
            for p in &paths {
                open_lock(&mut ctx.store, p, &pw)?;
            }
        }
    }
    let mut moved = Vec::new();
    for p in paths {
        if store::parent_of(&p) == to {
            moved.push(p);
            continue;
        }
        let np = ctx
            .store
            .move_to_as(&p, &to, reseal)
            .map_err(|e| {
                if e.to_string() == glasslet_memo_core::lock::LockError::NoKey.to_string() {
                    CliError::err(format!(
                        "{}: locked with another key than the board's; --reseal seals it with the board's key",
                        id_of(&p)
                    ))
                } else {
                    lock_io_err(id_of(&p), &e)
                }
            })?;
        moved.push(np);
    }
    let plain = moved
        .iter()
        .map(|p| format!("moved {}", line(&ctx.store, p)))
        .collect::<Vec<_>>()
        .join("\n");
    let items: Vec<Value> = moved
        .iter()
        .map(|p| memo_json(&mut ctx.store, p, false))
        .collect();
    let mut out = json!({"v": 1, "items": items});
    warn(&mut out, plain_titles(&ctx.store, &moved));
    print_out(ctx.opts, &out, &plain);
    Ok(())
}

fn tint(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let usage = "memo tint ID... T";
    let mut a = ids(args, usage)?;
    if a.len() < 2 {
        return Err(CliError::usage(usage));
    }
    let t = tint_arg(&a.pop().unwrap_or_default())?;
    let paths = a
        .iter()
        .map(|q| resolve(&ctx.store, q))
        .collect::<CliResult<Vec<_>>>()?;
    for p in &paths {
        ctx.store
            .update_card(p, |c| c.tint = t.to_string())
            .map_err(|e| io_err(p, &e))?;
    }
    let items: Vec<Value> = paths
        .iter()
        .map(|p| memo_json(&mut ctx.store, p, false))
        .collect();
    print_out(
        ctx.opts,
        &json!({"v": 1, "items": items}),
        &format!(
            "{t}: {}",
            paths
                .iter()
                .map(|p| id_of(p))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    );
    Ok(())
}

fn open_in_app(path: &str) -> CliResult<()> {
    let o = glasslet_shell::reminders::Open {
        app: "memo".into(),
        id: path.to_string(),
    };
    if glasslet_shell::reminders::open(&o) {
        Ok(())
    } else {
        Err(CliError::err("could not start glasslet-memo"))
    }
}

fn open(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let path = match args.first() {
        Some(q) => {
            no_more(&args[1..])?;
            resolve(&ctx.store, q)?
        }
        None => String::new(),
    };
    open_in_app(&path)?;
    print_out(ctx.opts, &json!({"v": 1, "opened": path}), "");
    Ok(())
}

fn rm(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let purge = take_flag(&mut a, "--purge");
    let a = ids(&a, "memo rm ID... [--purge]")?;
    let paths = a
        .iter()
        .map(|q| resolve(&ctx.store, q))
        .collect::<CliResult<Vec<_>>>()?;
    let mut out = Vec::new();
    for p in &paths {
        let title = ctx
            .store
            .get(p)
            .map(glasslet_memo_core::Memo::title)
            .unwrap_or_default();
        let t = ctx.store.trash(p).map_err(|e| io_err(p, &e))?;
        if purge {
            ctx.store
                .purge(&t.trash_path)
                .map_err(|e| io_err(&t.trash_path, &e))?;
        }
        out.push((p.clone(), t.trash_path, title));
    }
    let verb = if purge { "deleted" } else { "to the trash" };
    let plain = out
        .iter()
        .map(|(p, _, t)| format!("{verb}: {}  {t}", id_of(p)))
        .collect::<Vec<_>>()
        .join("\n");
    let items: Vec<Value> = out
        .iter()
        .map(|(p, tp, t)| json!({"id": id_of(p), "path": p, "trash_path": if purge { Value::Null } else { json!(tp) }, "title": t}))
        .collect();
    print_out(
        ctx.opts,
        &json!({"v": 1, "purged": purge, "items": items}),
        &plain,
    );
    Ok(())
}

fn trash_hits(store: &Store, q: &str) -> CliResult<String> {
    let items = store.trash_list();
    let it = items.iter().map(|t| {
        (
            t.path.as_str(),
            glasslet_memo_core::names::title_of(&t.text),
        )
    });
    // The iterator borrows `items`; collect before it goes.
    let hit = matches(&it, q);
    one(hit, q, "memo in the trash")
}

fn restore(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let a = ids(args, "memo restore ID...")?;
    let paths = a
        .iter()
        .map(|q| trash_hits(&ctx.store, q))
        .collect::<CliResult<Vec<_>>>()?;
    let mut back = Vec::new();
    for tp in &paths {
        back.push(ctx.store.restore(tp).map_err(|e| io_err(tp, &e))?);
    }
    let plain = back
        .iter()
        .map(|p| format!("restored {}", line(&ctx.store, p)))
        .collect::<Vec<_>>()
        .join("\n");
    let items: Vec<Value> = back
        .iter()
        .map(|p| memo_json(&mut ctx.store, p, false))
        .collect();
    print_out(ctx.opts, &json!({"v": 1, "items": items}), &plain);
    Ok(())
}

fn trash(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let sub = if a.is_empty() {
        "ls".to_string()
    } else {
        a.remove(0)
    };
    match sub.as_str() {
        "ls" | "list" => {
            no_more(&a)?;
            let items = ctx.store.trash_list();
            let plain = items
                .iter()
                .map(|t| {
                    let w = glasslet_shell::time::datetime(to_int::<i64>(t.modified));
                    format!(
                        "{}  {}  {}",
                        id_of(&t.path),
                        w.get(..16).unwrap_or(&w),
                        glasslet_memo_core::names::title_of(&t.text)
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let list: Vec<Value> = items
                .iter()
                .map(|t| {
                    json!({
                        "id": id_of(&t.path),
                        "path": t.path,
                        "board": store::parent_of(&t.path),
                        "title": glasslet_memo_core::names::title_of(&t.text),
                        "modified_ms": t.modified,
                    })
                })
                .collect();
            print_out(ctx.opts, &json!({"v": 1, "items": list}), &plain);
            Ok(())
        }
        "empty" => {
            let yes = take_flag(&mut a, "--yes");
            no_more(&a)?;
            let items = ctx.store.trash_list();
            if !items.is_empty() && !yes {
                return Err(CliError {
                    code: 3,
                    message: format!(
                        "the trash holds {} memos; run again with --yes to delete them for good",
                        items.len()
                    ),
                });
            }
            for t in &items {
                ctx.store.purge(&t.path).map_err(|e| io_err(&t.path, &e))?;
            }
            print_out(
                ctx.opts,
                &json!({"v": 1, "deleted": items.len()}),
                &format!("deleted {} memos for good", items.len()),
            );
            Ok(())
        }
        other => Err(CliError::usage(format!(
            "unknown 'memo trash {other}' (ls, empty)"
        ))),
    }
}

/// `memo board new NAME [--in B]`, `memo board rename B NAME`.
pub fn board_new(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let mut a = args.to_vec();
    let parent = take_opt(&mut a, "--in")?;
    let name = match a.first() {
        Some(n) if !is_flag(n) => a.remove(0),
        _ => return Err(CliError::usage("memo board new NAME [--in B]")),
    };
    no_more(&a)?;
    let parent = match parent {
        Some(p) => board_known(&ctx.store, &p)?,
        None => String::new(),
    };
    let folder = ctx
        .store
        .new_board(&parent, &name, "Board")
        .map_err(|e| io_err(&name, &e))?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "board": folder}),
        &format!("made board '{folder}'"),
    );
    Ok(())
}

pub fn board_rename(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    let usage = "memo board rename B NAME";
    if args.len() != 2 || args.iter().any(|a| is_flag(a)) {
        return Err(CliError::usage(usage));
    }
    let from = board_known(&ctx.store, &args[0])?;
    if from.is_empty() {
        return Err(CliError::usage("the desktop has no name to change"));
    }
    let to = ctx
        .store
        .rename_board(&from, &args[1])
        .map_err(|e| io_err(&from, &e))?;
    print_out(
        ctx.opts,
        &json!({"v": 1, "from": from, "board": to}),
        &format!("board '{from}' is now '{to}'"),
    );
    Ok(())
}

/// A key prefix (`memo key ls`) to the one key here it names.
fn key_by_prefix(store: &mut Store, prefix: &str) -> CliResult<glasslet_memo_core::lock::KeyInfo> {
    let p = prefix.to_lowercase();
    let hits: Vec<_> = store
        .key_uses()
        .into_iter()
        .filter(|u| glasslet_memo_core::lock::id_hex(&u.info.id).starts_with(&p))
        .collect();
    match hits.len() {
        1 => Ok(hits[0].info.clone()),
        0 => Err(CliError::usage(format!(
            "no key {prefix} here (memo key ls)"
        ))),
        _ => Err(CliError::usage(format!(
            "{prefix}: several keys; give more of it"
        ))),
    }
}

/// A text of key `id` to open it against (a memo's, a board's check, the
/// trash's).
fn text_of_key(store: &mut Store, id: &[u8; 16]) -> Option<String> {
    let has = |t: &str| glasslet_memo_core::lock::key_id(t) == Some(*id);
    if let Some(m) = store.memos.iter().find(|m| m.locked && has(&m.text)) {
        return Some(m.text.clone());
    }
    let boards = store.boards.clone();
    for b in boards {
        if let Some(t) = store.board_check(&b).filter(|t| has(t)) {
            return Some(t);
        }
    }
    store
        .trash_list()
        .into_iter()
        .map(|t| t.text)
        .find(|t| has(t))
}

/// Open the key named by `prefix` with the passwords given.
fn open_key(store: &mut Store, prefix: &str, pw: &Pw) -> CliResult<[u8; 16]> {
    let info = key_by_prefix(store, prefix)?;
    let t = text_of_key(store, &info.id)
        .ok_or_else(|| CliError::err(format!("key {prefix}: nothing of it is here")))?;
    open_text(store, &t, &format!("key {prefix}"), pw)?;
    Ok(info.id)
}

/// A new key for `password`: sealed to the recovery key known here, or
/// with a new recovery key when the folder has no v2 key yet (or
/// `--new-recovery`). The recovery key to print once.
fn new_key(
    store: &mut Store,
    password: &str,
    name: &str,
    new_recovery: bool,
) -> CliResult<([u8; 16], Option<String>)> {
    // A v2 key opened here gives the recovery key's public half.
    let v2_here = store.key_uses().iter().any(|u| u.info.v2);
    // --new-recovery: another recovery key, even with one kept here.
    if new_recovery {
        store.vault.drop_recovery();
    }
    let k = store
        .vault
        .new_key(password, name, new_recovery || !v2_here)
        .map_err(|e| match e {
            glasslet_memo_core::lock::LockError::NoRecovery => locked_err(
                "a new key is sealed to the recovery key, and no key here is open: give a password of an existing key too (--password-file), or --new-recovery to make another recovery key",
            ),
            e => CliError::err(e.to_string()),
        })?;
    Ok((k.id, k.recovery))
}

/// Where `memo lock` takes its key from.
enum KeyFrom {
    /// The password's key.
    Open,
    /// `--key PREFIX`.
    Named(String),
    /// `--new-key` (`--set`: only when nothing here is locked yet).
    New {
        set: bool,
        name: Option<String>,
        new_recovery: bool,
    },
}

/// The key that `--key` or `--new-key` asks for, and a new recovery key to
/// print once. None for [`KeyFrom::Open`].
fn chosen_key(
    store: &mut Store,
    from: &KeyFrom,
    pw: &Pw,
    default_name: &str,
) -> CliResult<(Option<[u8; 16]>, Option<String>)> {
    match from {
        KeyFrom::Open => Ok((None, None)),
        KeyFrom::Named(prefix) => Ok((Some(open_key(store, prefix, pw)?), None)),
        KeyFrom::New {
            name, new_recovery, ..
        } => {
            let first = glasslet_memo_core::lock::Zeroizing::new(pw.new_password()?);
            // Other keys' passwords (file lines) first: the recovery key.
            let _ = open_any(store, pw);
            let name = name.as_deref().unwrap_or(default_name);
            let (id, recovery) = new_key(store, &first, name, *new_recovery)?;
            Ok((Some(id), recovery))
        }
    }
}

/// Printed once, when a key was made.
fn add_recovery(plain: &mut String, recovery: Option<&str>) {
    if let Some(r) = recovery {
        let _ = write!(plain, "\nrecovery key (shown once; keep it safe): {r}");
    }
}

/// `memo lock ID...` and `memo unlock ID...`, boards, a password change,
/// the title setting.
fn lock(ctx: &mut Ctx, args: &[String], on: bool) -> CliResult<()> {
    let mut a = args.to_vec();
    let set = on && take_flag(&mut a, "--set");
    let new_key_flag = on && (take_flag(&mut a, "--new-key") || set);
    let new_recovery = on && take_flag(&mut a, "--new-recovery");
    let key_opt = if on { take_opt(&mut a, "--key")? } else { None };
    let name = if on {
        take_opt(&mut a, "--name")?
    } else {
        None
    };
    let change = on && take_flag(&mut a, "--change-password");
    let board = take_opt(&mut a, "--board")?;
    let titles = if on {
        take_opt(&mut a, "--titles")?
    } else {
        None
    };
    let pw = read_passwords(&mut a)?;
    if let Some(t) = titles {
        if !a.is_empty() || board.is_some() || set || change || new_key_flag || key_opt.is_some() {
            return Err(CliError::usage(
                "memo lock --titles hide|show [--password-stdin|--password-file F]",
            ));
        }
        return lock_titles(ctx, &t, &pw);
    }
    let usage = if on {
        "memo lock ID...|--board B [--new-key [--name N]|--key PREFIX] --password-stdin, memo lock --change-password --password-stdin"
    } else {
        "memo unlock ID...|--board B --password-stdin"
    };
    if new_key_flag && key_opt.is_some() {
        return Err(CliError::usage("memo lock: --new-key or --key, not both"));
    }
    if change {
        if pw.is_none() || !a.is_empty() || board.is_some() || new_key_flag || key_opt.is_some() {
            return Err(CliError::usage(usage));
        }
        return change_password(ctx, &pw, new_recovery);
    }
    let from = if new_key_flag {
        KeyFrom::New {
            set,
            name,
            new_recovery,
        }
    } else {
        key_opt.map_or(KeyFrom::Open, KeyFrom::Named)
    };
    if let Some(b) = board {
        if pw.is_none() {
            return Err(CliError::usage(usage));
        }
        no_more(&a)?;
        return lock_board(ctx, &b, on, &from, &pw);
    }
    let qs = ids(&a, usage)?;
    let paths = qs
        .iter()
        .map(|q| resolve(&ctx.store, q))
        .collect::<CliResult<Vec<_>>>()?;
    if pw.is_none() {
        return Err(CliError::usage(usage));
    }
    if on {
        lock_memos(ctx, &paths, &from, &pw)
    } else {
        // Each memo by its own key.
        for p in &paths {
            open_lock(&mut ctx.store, p, &pw)?;
        }
        set_locks(ctx, &paths, None, None, false)
    }
}

/// `memo lock --change-password`: every key the current password opens.
fn change_password(ctx: &mut Ctx, pw: &Pw, new_recovery: bool) -> CliResult<()> {
    let new_pw = next_password_line("memo lock --change-password")?;
    let ids: Vec<[u8; 16]> = ctx.store.key_uses().iter().map(|u| u.info.id).collect();
    let mut opened = Vec::new();
    for id in ids {
        if let Some(t) = text_of_key(&mut ctx.store, &id)
            && open_text(&mut ctx.store, &t, "key", pw).is_ok()
        {
            opened.push(id);
        }
    }
    if opened.is_empty() {
        return Err(locked_err("wrong password"));
    }
    let (mut n, mut failed, mut recovery) = (0, 0, None);
    for id in opened {
        let (k, d, f) = ctx
            .store
            .change_password(&id, &new_pw, new_recovery)
            .map_err(|e| CliError::err(e.to_string()))?;
        n += d;
        failed += f;
        recovery = recovery.or(k.recovery);
    }
    let mut plain = format!("password changed: {n} locked memos written again, {failed} failed");
    add_recovery(&mut plain, recovery.as_deref());
    print_out(
        ctx.opts,
        &json!({"v": 1, "rewritten": n, "failed": failed, "recovery": recovery}),
        &plain,
    );
    if failed == 0 {
        Ok(())
    } else {
        Err(CliError::err(format!(
            "{failed} memos still open with the old password; run it again"
        )))
    }
}

/// `memo lock --board` and `memo unlock --board`.
fn lock_board(ctx: &mut Ctx, b: &str, on: bool, from: &KeyFrom, pw: &Pw) -> CliResult<()> {
    let folder = board_known(&ctx.store, b)?;
    let (key, recovery) = chosen_key(&mut ctx.store, from, pw, b)?;
    let n = if let Some(key) = key {
        seal_board(&mut ctx.store, b, &folder, key, pw)?
    } else {
        if on {
            open_board(&mut ctx.store, &folder, pw)?;
        } else {
            if ctx.store.board_check(&folder).is_some() {
                open_board(&mut ctx.store, &folder, pw)?;
            }
            let key = ctx.store.board_key(&folder);
            let locked: Vec<String> = ctx
                .store
                .memos
                .iter()
                .filter(|m| m.board() == folder && m.locked)
                .filter(|m| key.is_none() || glasslet_memo_core::lock::key_id(&m.text) == key)
                .map(|m| m.path.clone())
                .collect();
            for p in &locked {
                open_lock(&mut ctx.store, p, pw)?;
            }
        }
        ctx.store
            .lock_board(&folder, on)
            .map_err(|e| lock_io_err(b, &e))?
    };
    let word = if on { "locked" } else { "unlocked" };
    let key = ctx
        .store
        .board_key(&folder)
        .map(|k| glasslet_memo_core::lock::id_hex(&k)[..8].to_string());
    let mut plain = format!("board {word}: {b} ({n} memos)");
    add_recovery(&mut plain, recovery.as_deref());
    let mut out =
        json!({"v": 1, "board": folder, word: true, "memos": n, "key": key, "recovery": recovery});
    if on {
        let inside: Vec<String> = ctx
            .store
            .memos
            .iter()
            .filter(|m| m.board() == folder)
            .map(|m| m.path.clone())
            .collect();
        warn(&mut out, plain_titles(&ctx.store, &inside));
    }
    print_out(ctx.opts, &out, &plain);
    Ok(())
}

/// A password board: its own key (MEMO-LOCK-KEYS §3). How many memos were
/// sealed with it.
fn seal_board(
    store: &mut Store,
    b: &str,
    folder: &str,
    key: [u8; 16],
    pw: &Pw,
) -> CliResult<usize> {
    // Its memos of other keys must open to be sealed again.
    let locked: Vec<String> = store
        .memos
        .iter()
        .filter(|m| m.board() == folder && m.locked)
        .map(|m| m.path.clone())
        .collect();
    for p in &locked {
        open_lock(store, p, pw)?;
    }
    let (done, left) = store
        .lock_board_with(folder, key)
        .map_err(|e| lock_io_err(b, &e))?;
    if left > 0 {
        eprintln!("warning: {left} memos of the board could not be sealed with its key");
    }
    Ok(done)
}

/// `memo lock ID...`: picks the key, then locks.
fn lock_memos(ctx: &mut Ctx, paths: &[String], from: &KeyFrom, pw: &Pw) -> CliResult<()> {
    let any_locked = !ctx.store.key_uses().is_empty();
    if any_locked && matches!(from, KeyFrom::New { set: true, .. }) {
        return Err(CliError::usage(
            "memo lock --set: a memo here is locked already; use --new-key for another password, or its password",
        ));
    }
    let (mut key, recovery) = chosen_key(&mut ctx.store, from, pw, "")?;
    if key.is_none() {
        if !any_locked {
            return Err(CliError::usage(
                "memo lock: no memo is locked yet; make the first key with --new-key",
            ));
        }
        // A key the password opens (the new locks take it).
        open_any(&mut ctx.store, pw)?;
        key = ctx.store.vault.current();
    }
    set_locks(ctx, paths, key, recovery, true)
}

/// Locks (with `key`) or unlocks the memos, up to the first that fails.
fn set_locks(
    ctx: &mut Ctx,
    paths: &[String],
    key: Option<[u8; 16]>,
    recovery: Option<String>,
    on: bool,
) -> CliResult<()> {
    let mut done = Vec::new();
    let mut failed = None;
    for p in paths {
        let r = if on {
            // A memo in a password board keeps the board's key.
            let k = if ctx.store.board_key(store::parent_of(p)).is_some() {
                None
            } else {
                key
            };
            ctx.store.lock_with(p, k)
        } else {
            ctx.store.unlock(p)
        };
        match r {
            Ok(()) => done.push(id_of(p).to_string()),
            Err(e) => {
                failed = Some(lock_io_err(id_of(p), &e));
                break;
            }
        }
    }
    let word = if on { "locked" } else { "unlocked" };
    let mut plain = format!("{word}: {}", done.join(" "));
    // The recovery key is printed even when a later memo failed: the ones
    // locked already need it.
    let recovery = recovery.filter(|_| !done.is_empty());
    add_recovery(&mut plain, recovery.as_deref());
    let key_hex = key.map(|k| glasslet_memo_core::lock::id_hex(&k)[..8].to_string());
    let mut out = json!({"v": 1, word: done, "recovery": recovery, "key": key_hex.filter(|_| on)});
    if on {
        warn(&mut out, plain_titles(&ctx.store, paths));
    }
    print_out(ctx.opts, &out, &plain);
    failed.map_or(Ok(()), Err)
}

/// `memo key ls|split|merge|passwd|rename` (MEMO-LOCK-KEYS §8).
fn key_cmd(ctx: &mut Ctx, args: &[String]) -> CliResult<()> {
    use glasslet_memo_core::lock;
    let usage = "memo key ls | key split ID... [--name N] | key merge PREFIX... --into PREFIX | key passwd PREFIX | key rename PREFIX NAME";
    let mut a = args.to_vec();
    if a.is_empty() {
        return Err(CliError::usage(usage));
    }
    let sub = a.remove(0);
    let new_recovery = take_flag(&mut a, "--new-recovery");
    let name = take_opt(&mut a, "--name")?;
    let into = take_opt(&mut a, "--into")?;
    let pw = read_passwords(&mut a)?;
    match sub.as_str() {
        "ls" | "list" => {
            no_more(&a)?;
            key_ls(ctx);
            Ok(())
        }
        "split" => {
            let paths = ids(&a, usage)?
                .iter()
                .map(|q| resolve(&ctx.store, q))
                .collect::<CliResult<Vec<_>>>()?;
            for p in &paths {
                if !ctx.store.get(p).is_some_and(|m| m.locked) {
                    return Err(CliError::usage(format!("{} is not locked", id_of(p))));
                }
                open_lock(&mut ctx.store, p, &pw)?;
            }
            let new_pw = next_password_line("memo key split")?;
            let (id, recovery) = new_key(
                &mut ctx.store,
                &new_pw,
                name.as_deref().unwrap_or_default(),
                new_recovery,
            )?;
            let (done, failed) = ctx.store.reseal_to(&paths, id);
            key_report(ctx, "split", &id, done, failed, recovery.as_deref())
        }
        "merge" => {
            let Some(into) = into else {
                return Err(CliError::usage(usage));
            };
            if a.is_empty() {
                return Err(CliError::usage(usage));
            }
            let to = open_key(&mut ctx.store, &into, &pw)?;
            let mut paths = Vec::new();
            for p in &a {
                let from = open_key(&mut ctx.store, p, &pw)?;
                paths.extend(
                    ctx.store
                        .memos
                        .iter()
                        .filter(|m| m.locked && lock::key_id(&m.text) == Some(from))
                        .map(|m| m.path.clone()),
                );
            }
            let (done, failed) = ctx.store.reseal_to(&paths, to);
            key_report(ctx, "merged", &to, done, failed, None)
        }
        "passwd" => {
            if a.len() != 1 {
                return Err(CliError::usage(usage));
            }
            let id = open_key(&mut ctx.store, &a[0], &pw)?;
            let new_pw = next_password_line("memo key passwd")?;
            let (k, done, failed) = ctx
                .store
                .change_password(&id, &new_pw, new_recovery)
                .map_err(|e| CliError::err(e.to_string()))?;
            key_report(
                ctx,
                "password changed",
                &k.id,
                done,
                failed,
                k.recovery.as_deref(),
            )
        }
        "rename" => {
            if a.len() != 2 {
                return Err(CliError::usage(usage));
            }
            let id = open_key(&mut ctx.store, &a[0], &pw)?;
            ctx.store.vault.rename_key(&id, &a[1]).map_err(|_| {
                CliError::usage("a v1 key has no name; give it a new password (key passwd) first")
            })?;
            let (done, failed) = ctx.store.reseal_all();
            key_report(ctx, "renamed", &id, done, failed, None)
        }
        _ => Err(CliError::usage(usage)),
    }
}

/// `memo key ls`.
fn key_ls(ctx: &mut Ctx) {
    use glasslet_memo_core::lock;
    let uses = ctx.store.key_uses();
    let items: Vec<Value> = uses
        .iter()
        .map(|u| {
            json!({
                "key": &lock::id_hex(&u.info.id)[..8],
                "id": lock::id_hex(&u.info.id),
                "name": u.info.name,
                "format": if u.info.v2 { "v2" } else { "v1" },
                "memos": u.memos,
                "boards": u.boards,
                "open": ctx.store.vault.is_key_open(&u.info.id),
            })
        })
        .collect();
    let plain = if uses.is_empty() {
        "no locked memo here".to_string()
    } else {
        uses.iter()
            .map(|u| {
                let mut l = format!(
                    "{}  {}  {} memos",
                    &lock::id_hex(&u.info.id)[..8],
                    if u.info.v2 { "v2" } else { "v1" },
                    u.memos
                );
                if !u.info.name.is_empty() {
                    let _ = write!(l, "  \"{}\"", u.info.name);
                }
                if !u.boards.is_empty() {
                    let _ = write!(l, "  board {}", u.boards.join(", "));
                }
                l
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    print_out(ctx.opts, &json!({"v": 1, "items": items}), &plain);
}

fn key_report(
    ctx: &mut Ctx,
    word: &str,
    id: &[u8; 16],
    done: usize,
    failed: usize,
    recovery: Option<&str>,
) -> CliResult<()> {
    let k = &glasslet_memo_core::lock::id_hex(id)[..8];
    let mut plain = format!("{word}: key {k}, {done} written, {failed} failed");
    add_recovery(&mut plain, recovery);
    print_out(
        ctx.opts,
        &json!({"v": 1, "key": k, "written": done, "failed": failed, "recovery": recovery}),
        &plain,
    );
    if failed > 0 {
        return Err(CliError::err(format!(
            "{failed} memos were not written; their old key still opens them"
        )));
    }
    Ok(())
}

/// The note commands; `None` when `cmd` is not one of them.
pub fn run(cmd: &str, args: &[String], opts: &GlobalOpts, root: &Path) -> Option<CliResult<()>> {
    let f: fn(&mut Ctx, &[String]) -> CliResult<()> = match cmd {
        "new" | "add" => new,
        "import" => import,
        "ls" | "list" => |c, a| ls(c, a, None),
        "search" => |c, a| {
            let Some(q) = a.first().filter(|q| !is_flag(q)) else {
                return Err(CliError::usage("memo search Q [--board B] [--limit N]"));
            };
            ls(c, &a[1..], Some(q.clone()))
        },
        "show" | "cat" => show,
        "edit" => edit,
        "mv" | "move" => mv,
        "tint" => tint,
        "open" => open,
        "rm" | "remove" | "delete" => rm,
        "restore" => restore,
        "trash" => trash,
        "lock" => |c, a| lock(c, a, true),
        "unlock" => |c, a| lock(c, a, false),
        "key" | "keys" => key_cmd,
        _ => return None,
    };
    Some(Ctx::open(opts, root).and_then(|mut c| {
        let r = f(&mut c, args);
        if c.store.vault.take_recovery_mismatch() {
            eprintln!(
                "warning: a locked memo names another recovery key than this device keeps (if no second recovery key was made, someone who knows its password changed it); new keys still use the kept one"
            );
        }
        r
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boards_read_as_the_app_writes_them() {
        assert_eq!(board_arg("업무 › 회의"), "업무/회의");
        assert_eq!(board_arg("/업무/회의/"), "업무/회의");
        assert_eq!(board_arg("/"), "");
        assert_eq!(board_arg(""), "");
    }

    #[test]
    fn ids_match_path_then_id_then_title() {
        let memos = [
            ("20261213-013000-ab3k.md", "회의 안건".to_string()),
            ("업무/20261213-013100-cd4m.md", "회의록".to_string()),
            ("장보기.md", "장보기".to_string()),
        ];
        let it = memos.iter().map(|(p, t)| (*p, t.clone()));
        assert_eq!(
            matches(&it, "업무/20261213-013100-cd4m"),
            ["업무/20261213-013100-cd4m.md"]
        );
        assert_eq!(matches(&it, "20261213-0130"), ["20261213-013000-ab3k.md"]);
        assert_eq!(matches(&it, "20261213").len(), 2);
        assert_eq!(matches(&it, "회의록"), ["업무/20261213-013100-cd4m.md"]);
        assert_eq!(matches(&it, "회의").len(), 2);
        assert_eq!(matches(&it, "장보기"), ["장보기.md"]);
        assert_eq!(matches(&it, "없음"), [] as [std::string::String; 0]);
    }
}
