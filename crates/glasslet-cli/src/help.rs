//! `--help` anywhere before `--`: the help of that command, and nothing run.
//!
//! Checked once in `main` before any app runs, so no subcommand can take
//! `--help` as a title, a file or an account (`day quick --help` once added
//! an event named "--help"). A subcommand's help is the lines of its app's
//! help that name it, with the app help's notes under them.

/// Other spellings of a subcommand, tried when the word itself names no line.
const ALIASES: &[(&str, &[&str])] = &[
    ("list", &["ls"]),
    ("ls", &["list"]),
    ("remove", &["rm", "delete"]),
    ("delete", &["rm", "remove"]),
    ("rm", &["delete", "remove"]),
    ("move", &["mv"]),
    ("cat", &["show"]),
    ("add", &["new"]),
    ("new", &["add"]),
    ("lists", &["list"]),
    ("alarms", &["alarm"]),
    ("timers", &["timer"]),
    ("sw", &["stopwatch"]),
    ("cals", &["cal"]),
    ("accounts", &["account"]),
];

/// True when `args` (an app's arguments) ask for help before `--`.
pub fn wanted(args: &[String]) -> bool {
    args.iter()
        .take_while(|a| a.as_str() != "--")
        .any(|a| crate::cli::is_help(a))
}

/// Calc's subcommands: each prints its own help.
const CALC_SUBS: &[&str] = &[
    "eval",
    "unit",
    "units",
    "cur",
    "currency",
    "radix",
    "base",
    "history",
    "hist",
    "memory",
    "mem",
    "functions",
    "fn",
];

/// What calc runs instead of `calc ARGS… --help`: only its subcommand's
/// help (`calc memory clear --help` once cleared the memory).
pub fn calc_args(args: &[String]) -> Vec<String> {
    let mut v: Vec<String> = args
        .first()
        .filter(|a| CALC_SUBS.contains(&a.as_str()))
        .cloned()
        .into_iter()
        .collect();
    v.push("--help".into());
    v
}

/// The help text for `glasslet-cli APP ARGS… --help`. None: calc, which
/// prints its own (see [`calc_args`]).
pub fn for_args(args: &[String]) -> Option<String> {
    let app = args.first()?.as_str();
    let words: Vec<&str> = args[1..]
        .iter()
        .take_while(|a| a.as_str() != "--")
        .map(String::as_str)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let first = words.first().copied();
    let (text, path): (&str, Vec<&str>) = match (app, first) {
        ("calc", _) => return None,
        ("memo", Some("sync")) => (
            crate::memo::HELP,
            words_after(&["memo", "sync"], &words[1..]),
        ),
        ("memo", _) => (crate::memo_notes::HELP, words_after(&["memo"], &words)),
        ("todo", Some("sync")) => (
            crate::todo_sync::HELP,
            words_after(&["todo", "sync"], &words[1..]),
        ),
        ("todo", _) => (crate::todo::HELP, words_after(&["todo"], &words)),
        ("day", _) => (crate::day::HELP, words_after(&["day"], &words)),
        ("agenda", _) => (crate::day::HELP, vec!["agenda"]),
        ("clock", _) => (crate::clock::HELP, words_after(&["clock"], &words)),
        ("sync", _) => (crate::sync::HELP, words_after(&["sync"], &words)),
        ("google", _) => (crate::sync::GOOGLE_HELP, words_after(&["google"], &words)),
        _ => return Some(crate::TOP_HELP.to_string()),
    };
    if path.len() < 2 && app != "agenda" {
        return Some(text.to_string());
    }
    Some(narrow(text, &path).unwrap_or_else(|| text.to_string()))
}

/// `head` and then at most one more word (the subcommand).
fn words_after<'a>(head: &[&'a str], rest: &[&'a str]) -> Vec<&'a str> {
    let mut v = head.to_vec();
    v.extend(rest.first());
    v
}

/// The usage lines of `help` whose command words start with `path`, each
/// with the lines that continue it, and then the notes under the usage
/// block. None: no line fits (show all of it).
pub fn narrow(help: &str, path: &[&str]) -> Option<String> {
    let last = *path.last()?;
    let mut tries = vec![path.to_vec()];
    if let Some((_, alts)) = ALIASES.iter().find(|(w, _)| *w == last) {
        for a in *alts {
            let mut p = path.to_vec();
            *p.last_mut()? = a;
            tries.push(p);
        }
    }
    let lines: Vec<&str> = help.lines().collect();
    // The usage block: under "Usage:" to the first note (a line at column
    // 0), blank lines inside it skipped; with no "Usage:", from the top to
    // the first blank line.
    let (start, end) = match lines.iter().position(|l| l.trim() == "Usage:") {
        Some(u) => {
            let end = lines[u + 1..]
                .iter()
                .position(|l| !l.trim().is_empty() && !l.starts_with(' '))
                .map_or(lines.len(), |i| u + 1 + i);
            (u + 1, end)
        }
        None => {
            let end = lines
                .iter()
                .position(|l| l.trim().is_empty())
                .unwrap_or(lines.len());
            (0, end)
        }
    };
    for p in tries {
        let mut out: Vec<&str> = Vec::new();
        let mut keep = false;
        for l in &lines[start..end] {
            if l.trim().is_empty() {
                keep = false;
            } else if entry(l) {
                keep = names(l, &p);
            }
            if keep {
                out.push(l);
            }
        }
        if out.is_empty() {
            continue;
        }
        let mut s = String::new();
        // The notes, without the blank lines that close the usage block.
        let notes = lines[end..].iter().skip_while(|l| l.trim().is_empty());
        for l in lines[..start].iter().chain(&out) {
            s.push_str(l);
            s.push('\n');
        }
        s.push('\n');
        for l in notes {
            s.push_str(l);
            s.push('\n');
        }
        return Some(s.trim_end().to_string());
    }
    None
}

/// A usage line (not one that continues the line above it).
fn entry(line: &str) -> bool {
    !line.trim().is_empty() && line.len() - line.trim_start().len() <= 2
}

/// The usage line's command words begin with `path` (`done|undone`,
/// `[now]` and `a | b` forms read as either word).
fn names(line: &str, path: &[&str]) -> bool {
    let t = line.trim_start();
    let t = t.strip_prefix("glasslet-cli ").unwrap_or(t);
    let words: Vec<&str> = t.split_whitespace().collect();
    let fits = |w: &str, want: &str| {
        w.trim_matches(|c| c == '[' || c == ']')
            .split('|')
            .any(|x| x == want)
    };
    let head = words.len() >= path.len() && path.iter().zip(&words).all(|(p, w)| fits(w, p));
    // `memo lock --board B | unlock --board B`: the word after a lone `|`.
    let after_bar = path.len() == 2
        && words.first().is_some_and(|w| fits(w, path[0]))
        && words
            .windows(2)
            .any(|p2| p2[0] == "|" && fits(p2[1], path[1]));
    head || after_bar
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn help_anywhere_before_the_separator() {
        assert!(wanted(&s(&["day", "quick", "--help"])));
        assert!(wanted(&s(&["memo", "-h", "lock"])));
        assert!(!wanted(&s(&["memo", "new", "--", "--help"])));
    }

    #[test]
    fn a_subcommand_gets_its_own_lines() {
        let h = for_args(&s(&["memo", "lock", "--help"])).unwrap();
        assert!(h.contains("memo lock ID"));
        assert!(h.contains("--change-password"));
        assert!(!h.contains("memo new"));
        assert!(h.contains("Exit codes"));
        let h = for_args(&s(&["memo", "unlock", "--help"])).unwrap();
        assert!(h.contains("memo unlock ID"));
        let h = for_args(&s(&["memo", "board", "ls", "--help"])).unwrap();
        assert!(h.contains("memo board list"));
        let h = for_args(&s(&["todo", "done", "--help"])).unwrap();
        assert!(h.contains("todo done|undone"));
        assert!(!h.contains("todo add"));
        let h = for_args(&s(&["sync", "now", "--help"])).unwrap();
        assert!(h.contains("glasslet-cli sync [now]"));
        assert!(!h.contains("sync status"));
        let h = for_args(&s(&["agenda", "--help"])).unwrap();
        assert!(h.contains("agenda ["));
        assert!(!h.contains("day add"));
    }

    #[test]
    fn an_unknown_word_gets_the_whole_help() {
        let h = for_args(&s(&["memo", "frob", "--help"])).unwrap();
        assert_eq!(h, crate::memo_notes::HELP);
        let h = for_args(&s(&["memo", "--help"])).unwrap();
        assert_eq!(h, crate::memo_notes::HELP);
        assert!(for_args(&s(&["calc", "unit", "--help"])).is_none());
    }
}
