//! The md a memo shows when rendered, line by line (MEMO-DESIGN §6).
//!
//! A memo is a sticky note: each line of source is one line on screen, as
//! typed. Block marks (heading, list, checkbox, quote, rule, code fence)
//! are read here; what is left of the line is inline md (bold, italic,
//! strikethrough, code, links) for Slint's `StyledText`. Tables and HTML are
//! shown as written.

use glasslet_num::{to_index, to_int};
use std::fmt::Write as _;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Blank,
    /// 1–6.
    Heading(u8),
    Bullet,
    /// "1." or "1)" as written.
    Number(String),
    Task(bool),
    Quote,
    /// A line inside a fenced code block (the fence lines themselves are Fence).
    Code,
    Fence,
    Rule,
    /// A row of a GFM table: its cells (inline md), whether it is the
    /// header, and each column's alignment.
    TableRow {
        cells: Vec<String>,
        header: bool,
        align: Vec<Align>,
    },
    /// The `|---|:--:|` line under a table's header.
    TableSep,
}

/// A table column's alignment, from its separator (`:--`, `:-:`, `--:`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// The cells of a table line: split on `|` that are not escaped (`\|`)
/// or in a code span; the outer pipes are optional.
#[must_use]
pub fn table_cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = if t.ends_with('|') && !t.ends_with("\\|") {
        &t[..t.len() - 1]
    } else {
        t
    };
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut code = false;
    let mut prev = ' ';
    for c in t.chars() {
        if c == '`' {
            code = !code;
        }
        if c == '|' && !code && prev != '\\' {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
        prev = c;
    }
    cells.push(cur.trim().to_string());
    cells
}

/// A separator line: every cell is dashes with optional colons; Some with
/// the alignments.
fn table_sep(line: &str) -> Option<Vec<Align>> {
    if !line.contains('-')
        || !line.contains('|') && line.trim().chars().filter(|c| *c == '-').count() < 3
    {
        return None;
    }
    let cells = table_cells(line);
    cells
        .iter()
        .map(|c| {
            let c = c.trim();
            let inner = c.trim_start_matches(':').trim_end_matches(':');
            if inner.is_empty() || !inner.chars().all(|ch| ch == '-') {
                return None;
            }
            Some(match (c.starts_with(':'), c.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    /// List nesting, from leading spaces (two per level, a tab is one).
    pub indent: u8,
    /// Source line number (0-based).
    pub line: usize,
    /// The rest of the line: inline md (or plain text for Code).
    pub text: String,
}

fn indent_of(line: &str) -> (u8, &str) {
    let mut cols = 0usize;
    for (i, c) in line.char_indices() {
        match c {
            ' ' => cols += 1,
            '\t' => cols += 2,
            _ => return (to_int::<u8>((cols / 2).min(8)), &line[i..]),
        }
    }
    (0, "")
}

fn is_rule(s: &str) -> bool {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    t.len() >= 3
        && (t.chars().all(|c| c == '-')
            || t.chars().all(|c| c == '*')
            || t.chars().all(|c| c == '_'))
}

/// `- `, `* `, `+ ` and the rest after it.
fn bullet(s: &str) -> Option<&str> {
    for m in ["- ", "* ", "+ "] {
        if let Some(r) = s.strip_prefix(m) {
            return Some(r);
        }
    }
    if matches!(s, "-" | "*" | "+") {
        Some("")
    } else {
        None
    }
}

/// `1. ` / `1) ` → ("1.", rest).
fn number(s: &str) -> Option<(&str, &str)> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let after = &s[digits..];
    let mark = after.chars().next()?;
    if mark != '.' && mark != ')' {
        return None;
    }
    let rest = &after[1..];
    if rest.is_empty() || rest.starts_with(' ') {
        Some((&s[..=digits], rest.strip_prefix(' ').unwrap_or(rest)))
    } else {
        None
    }
}

/// `[ ] ` / `[x] ` after a list mark → (checked, rest).
fn task(s: &str) -> Option<(bool, &str)> {
    let checked = match s.get(..3)? {
        "[ ]" => false,
        "[x]" | "[X]" => true,
        _ => return None,
    };
    let rest = &s[3..];
    (rest.is_empty() || rest.starts_with(' '))
        .then(|| (checked, rest.strip_prefix(' ').unwrap_or(rest)))
}

/// The kind of a line outside fences and tables, and its text.
fn line_kind(s: &str) -> (Kind, &str) {
    if s.is_empty() {
        return (Kind::Blank, "");
    }
    if let Some(level) =
        Some(s.bytes().take_while(|&c| c == b'#').count()).filter(|l| (1..=6).contains(l))
        && (s.len() == level || s[level..].starts_with(' '))
    {
        return (Kind::Heading(to_int::<u8>(level)), s[level..].trim());
    }
    if is_rule(s) {
        return (Kind::Rule, "");
    }
    if let Some(rest) = s.strip_prefix('>') {
        return (Kind::Quote, rest.trim_start());
    }
    if let Some(rest) = bullet(s) {
        return match task(rest) {
            Some((c, r)) => (Kind::Task(c), r),
            None => (Kind::Bullet, rest),
        };
    }
    if let Some((mark, rest)) = number(s) {
        return match task(rest) {
            Some((c, r)) => (Kind::Task(c), r),
            None => (Kind::Number(mark.into()), rest),
        };
    }
    (Kind::Text, s)
}

/// The blocks of a memo, one per source line.
#[must_use]
pub fn blocks(src: &str) -> Vec<Block> {
    let mut out = Vec::new();
    // The open fence: its letter and length (CommonMark: closed only by the
    // same letter, at least as many).
    let mut fence: Option<(char, usize)> = None;
    let lines: Vec<&str> = src.lines().collect();
    // The table in progress: its alignments (None: not in a table).
    let mut table: Option<Vec<Align>> = None;
    for (n, raw) in src.lines().enumerate() {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let (indent, s) = indent_of(raw);
        let b = |kind, text: &str| Block {
            kind,
            indent,
            line: n,
            text: text.to_string(),
        };
        let mark = s.chars().next().filter(|c| *c == '`' || *c == '~');
        let run = mark.map_or(0, |m| s.chars().take_while(|c| *c == m).count());
        match (fence, mark) {
            (None, Some(m)) if run >= 3 => {
                fence = Some((m, run));
                out.push(b(Kind::Fence, s[run..].trim()));
                continue;
            }
            (Some((f, len)), Some(m)) if m == f && run >= len && s[run..].trim().is_empty() => {
                fence = None;
                out.push(b(Kind::Fence, ""));
                continue;
            }
            _ => {}
        }
        if fence.is_some() {
            out.push(Block {
                kind: Kind::Code,
                indent: 0,
                line: n,
                text: raw.to_string(),
            });
            continue;
        }
        // GFM tables: a header line with pipes, then a separator, then
        // rows with pipes.
        if let Some(align) = &table {
            if matches!(
                out.last(),
                Some(Block {
                    kind: Kind::TableRow { header: true, .. },
                    ..
                })
            ) && table_sep(s).is_some()
            {
                out.push(b(Kind::TableSep, s));
                continue;
            }
            if s.contains('|') {
                let align = align.clone();
                out.push(b(
                    Kind::TableRow {
                        cells: table_cells(s),
                        header: false,
                        align,
                    },
                    s,
                ));
                continue;
            }
            table = None;
        } else if s.contains('|')
            && let Some(align) = lines
                .get(n + 1)
                .and_then(|next| table_sep(next.strip_suffix('\r').unwrap_or(next)))
            && align.len() == table_cells(s).len()
        {
            out.push(b(
                Kind::TableRow {
                    cells: table_cells(s),
                    header: true,
                    align: align.clone(),
                },
                s,
            ));
            table = Some(align);
            continue;
        }
        if table.is_some() {
            table = None;
        }
        let (kind, text) = line_kind(s);
        out.push(b(kind, text));
    }
    out
}

/// Tick or untick the checkbox on `line`: only its one letter changes,
/// every other byte stays (line endings included). None if no checkbox.
pub fn toggle_task(src: &str, line: usize) -> Option<String> {
    let start: usize = src.split_inclusive('\n').take(line).map(str::len).sum();
    let this = src[start..].split('\n').next()?;
    let (_, s) = indent_of(this);
    let lead = this.len() - s.len();
    let after_mark = bullet(s)
        .map(|r| s.len() - r.len())
        .or_else(|| number(s).map(|(_, r)| s.len() - r.len()))?;
    let rest = &s[after_mark..];
    let (checked, _) = task(rest)?;
    let at = start + lead + after_mark + 1;
    let mut out = String::with_capacity(src.len());
    out.push_str(&src[..at]);
    out.push(if checked { ' ' } else { 'x' });
    out.push_str(&src[at + 1..]);
    Some(out)
}

/// Enter at the end of a list line: what the next line starts with
/// (`- `, `- [ ] `, `2. ` and the indent), or Some("") when the item is
/// empty and its mark should go. None: not a list line.
#[must_use]
pub fn continue_list(line: &str) -> Option<String> {
    let (_, s) = indent_of(line);
    let lead = &line[..line.len() - s.len()];
    if let Some(rest) = bullet(s) {
        let mark = &s[..1];
        return Some(match task(rest) {
            Some((_, r)) if r.trim().is_empty() => String::new(),
            Some(_) => format!("{lead}{mark} [ ] "),
            None if rest.trim().is_empty() => String::new(),
            None => format!("{lead}{mark} "),
        });
    }
    let (mark, rest) = number(s)?;
    if rest.trim().is_empty() || task(rest).is_some_and(|(_, r)| r.trim().is_empty()) {
        return Some(String::new());
    }
    let n: u64 = mark[..mark.len() - 1].parse().ok()?;
    let sep = &mark[mark.len() - 1..];
    let check = if task(rest).is_some() { "[ ] " } else { "" };
    Some(format!("{lead}{}{sep} {check}", n + 1))
}

/// A tag starts at `#` after a space (or the line's start), runs over
/// letters, digits, `_ - /`, and has a letter in it (`#2026` is not one).
fn tag_at(text: &str, i: usize, prev: char) -> Option<usize> {
    if !(prev.is_whitespace() || prev == '\0') {
        return None;
    }
    let rest = &text[i + 1..];
    let len = rest
        .find(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '/'))
        .unwrap_or(rest.len());
    let tag = &rest[..len];
    (len > 0
        && tag.chars().next().is_some_and(char::is_alphanumeric)
        && tag
            .chars()
            .any(|c| !c.is_ascii_digit() && c.is_alphanumeric()))
    .then_some(i + 1 + len)
}

/// Inline md a `StyledText` can take: HTML signs shown as written (MEMO-DESIGN
/// §6), and `#tags` in a colour, outside code spans and links. (The caller
/// falls back to plain text if `StyledText` still refuses the line.)
#[must_use]
pub fn inline_with_tags(text: &str, color: &str) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut code = false;
    // Inside a link's (destination): no tags there.
    let mut dest = 0usize;
    let mut chars = text.char_indices().peekable();
    let mut prev = '\0';
    while let Some((i, c)) = chars.next() {
        if c == '`' && dest == 0 {
            code = !code;
        }
        if !code {
            if c == '(' && prev == ']' {
                dest = 1;
            } else if dest > 0 && c == '(' {
                dest += 1;
            } else if dest > 0 && c == ')' {
                dest -= 1;
            }
        }
        if !code
            && dest == 0
            && c == '#'
            && let Some(end) = tag_at(text, i, prev)
        {
            let _ = write!(out, "<font color=\"{color}\">{}</font>", &text[i..end]);
            while chars.peek().is_some_and(|(j, _)| *j < end) {
                chars.next();
            }
            prev = 'a';
            continue;
        }
        match c {
            '<' if !code => out.push_str("&lt;"),
            '>' if !code => out.push_str("&gt;"),
            c => out.push(c),
        }
        prev = c;
    }
    out
}

/// A line's first link: an md link's destination, else a bare http(s) or
/// mailto address. Empty when there is none.
#[must_use]
pub fn first_link(text: &str) -> String {
    if let Some(at) = text.find("](") {
        let rest = &text[at + 2..];
        if let Some(end) = rest.find(')') {
            return rest[..end].trim().to_string();
        }
    }
    for scheme in ["https://", "http://", "mailto:"] {
        if let Some(at) = text.find(scheme) {
            let rest = &text[at..];
            let end = rest
                .find(|c: char| c.is_whitespace() || c == '>' || c == ')')
                .unwrap_or(rest.len());
            return rest[..end].to_string();
        }
    }
    String::new()
}

/// The `#tags` in a text (without '#'), for search; the same rule as the
/// colour (see `tag_at`).
#[must_use]
pub fn tags(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut prev = '\0';
    for (i, c) in text.char_indices() {
        if c == '#'
            && let Some(end) = tag_at(text, i, prev)
        {
            out.push(text[i + 1..end].to_string());
        }
        prev = c;
    }
    out
}

/// The memo's lines for line editing (the live view): split on `\n`, a
/// `\r` before it dropped. A text ending in a newline has an empty last
/// line, so there is always a line to type a new one into.
#[must_use]
pub fn source_lines(src: &str) -> Vec<&str> {
    src.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

/// Where an offset in a rendered line's words (its text without md signs,
/// as Slint's `StyledText` shows it: `raw`) is in its source line `src`.
/// `words` is the block's text, the end of `src` after its list or heading
/// mark. A negative offset is the line's start (mark included); one at or
/// past the words' end is the line's end. The letters of `raw` are found in
/// order in `words`, so md signs before a letter stay before the offset.
#[must_use]
pub fn source_offset_of(src: &str, words: &str, raw: &str, off: i64) -> usize {
    if off < 0 {
        return 0;
    }
    let off = to_index(off);
    if off >= raw.len() {
        return src.len();
    }
    let base = if src.ends_with(words) {
        src.len() - words.len()
    } else {
        0
    };
    let words = &src[base..];
    let mut j = 0;
    let mut off = off;
    while !raw.is_char_boundary(off) {
        off -= 1;
    }
    for c in raw[..off].chars() {
        match words[j..].find(c) {
            Some(k) => j += k + c.len_utf8(),
            None => break,
        }
    }
    base + j
}

/// The byte offset in `src` where source line `line` starts, and where it
/// ends (before its `\r\n` or `\n`). Past the last line: the text's end.
#[must_use]
pub fn source_line_span(src: &str, line: usize) -> (usize, usize) {
    let mut start = 0;
    for (i, l) in src.split('\n').enumerate() {
        if i == line {
            return (start, start + l.strip_suffix('\r').unwrap_or(l).len());
        }
        start += l.len() + 1;
    }
    (src.len(), src.len())
}

/// Put `new` in place of lines `at..at + count` (at may be the line after
/// the last one), keeping the text's own line ending (`\r\n` or `\n`).
#[must_use]
pub fn replace_lines(src: &str, at: usize, count: usize, new: &[&str]) -> String {
    let nl = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines = source_lines(src);
    let at = at.min(lines.len());
    let end = (at + count).min(lines.len());
    lines.splice(at..end, new.iter().copied());
    lines.join(nl)
}

/// An edit: the new text and the selection after it (byte offsets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub text: String,
    pub anchor: usize,
    pub cursor: usize,
}

fn clamp_char(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Put `mark` on both sides of the selection (`**` bold, `*` italic, `` ` ``
/// code, `~~` strike), or take it away when it is already there.
#[must_use]
pub fn wrap(src: &str, anchor: usize, cursor: usize, mark: &str) -> Edit {
    let (a, b) = (
        clamp_char(src, anchor.min(cursor)),
        clamp_char(src, anchor.max(cursor)),
    );
    let m = mark.len();
    if a >= m && src[..a].ends_with(mark) && src[b..].starts_with(mark) {
        let text = format!("{}{}{}", &src[..a - m], &src[a..b], &src[b + m..]);
        return Edit {
            text,
            anchor: a - m,
            cursor: b - m,
        };
    }
    let text = format!("{}{mark}{}{mark}{}", &src[..a], &src[a..b], &src[b..]);
    Edit {
        text,
        anchor: a + m,
        cursor: b + m,
    }
}

/// `[selection](url)`, with the url part selected for typing.
#[must_use]
pub fn link(src: &str, anchor: usize, cursor: usize) -> Edit {
    let (a, b) = (
        clamp_char(src, anchor.min(cursor)),
        clamp_char(src, anchor.max(cursor)),
    );
    let text = format!("{}[{}](https://){}", &src[..a], &src[a..b], &src[b..]);
    let start = b + 3;
    Edit {
        text,
        anchor: start,
        cursor: start + "https://".len(),
    }
}

/// Enter at the end of a table line (`| a | b |`): the next row, empty,
/// with as many cells, and where its first cell's text goes. An empty
/// last row ends the table: "" (it becomes an empty line).
fn table_next_row(line: &str, last_row: bool) -> Option<(String, usize)> {
    let t = line.trim();
    if t.len() < 2 || !t.starts_with('|') || !t.ends_with('|') {
        return None;
    }
    let cells = table_cells(line);
    if last_row && table_sep(t).is_none() && cells.iter().all(std::string::String::is_empty) {
        return Some((String::new(), 0));
    }
    let lead = &line[..line.len() - line.trim_start().len()];
    Some((
        format!("{lead}|{}", "  |".repeat(cells.len().max(1))),
        lead.len() + 2,
    ))
}

/// An empty table of three columns (a header, its line, two rows) after
/// the line the cursor is on; the cursor goes in the header's first cell.
/// A blank line keeps it apart from words above.
#[must_use]
pub fn insert_table(src: &str, cursor: usize) -> Edit {
    let c = clamp_char(src, cursor);
    let (start, end) = line_span(src, c, c);
    let nl = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let table = ["|  |  |  |", "|---|---|---|", "|  |  |  |", "|  |  |  |"].join(nl);
    let blank_above = start == 0
        || src[..start - 1]
            .trim_end_matches('\r')
            .rsplit('\n')
            .next()
            .is_none_or(|l| l.trim().is_empty());
    // An empty line: the table takes it. Else it goes after the line.
    let (from, to, before) = if src[start..end].trim().is_empty() {
        (
            start,
            end,
            if blank_above {
                String::new()
            } else {
                nl.to_string()
            },
        )
    } else {
        (end, end, format!("{nl}{nl}"))
    };
    let text = format!("{}{before}{table}{}", &src[..from], &src[to..]);
    let at = from + before.len() + 2;
    Edit {
        text,
        anchor: at,
        cursor: at,
    }
}

/// The byte range of the whole lines the selection touches.
fn line_span(src: &str, a: usize, b: usize) -> (usize, usize) {
    let start = src[..a].rfind('\n').map_or(0, |i| i + 1);
    let end = src[b..].find('\n').map_or(src.len(), |i| b + i);
    (start, end)
}

/// Make the selected lines checkbox items, or plain again when they all
/// are already.
#[must_use]
pub fn toggle_checkbox(src: &str, anchor: usize, cursor: usize) -> Edit {
    let (a, b) = (
        clamp_char(src, anchor.min(cursor)),
        clamp_char(src, anchor.max(cursor)),
    );
    let (start, end) = line_span(src, a, b);
    let lines: Vec<&str> = src[start..end].split('\n').collect();
    let all = lines.iter().all(|l| {
        let (_, s) = indent_of(l);
        bullet(s).and_then(task).is_some()
    });
    let changed: Vec<String> = lines
        .iter()
        .map(|l| {
            let (_, s) = indent_of(l);
            let lead = &l[..l.len() - s.len()];
            if all {
                let rest = bullet(s).and_then(task).map_or(s, |(_, r)| r);
                format!("{lead}{rest}")
            } else if let Some(rest) = bullet(s) {
                if task(rest).is_some() {
                    l.to_string()
                } else {
                    format!("{lead}- [ ] {rest}")
                }
            } else if let Some((_, rest)) = number(s) {
                format!("{lead}- [ ] {rest}")
            } else {
                format!("{lead}- [ ] {s}")
            }
        })
        .collect();
    let body = changed.join("\n");
    let text = format!("{}{}{}", &src[..start], body, &src[end..]);
    let cur = start + body.len();
    Edit {
        text,
        anchor: if a == b { cur } else { start },
        cursor: cur,
    }
}

/// Make the cursor's line a heading of `level` (1–3), or plain text when
/// it already is one of that level.
#[must_use]
pub fn heading(src: &str, cursor: usize, level: u8) -> Edit {
    let c = clamp_char(src, cursor);
    let (start, end) = line_span(src, c, c);
    let line = &src[start..end];
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    let rest = if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
        &line[hashes + 1..]
    } else {
        line
    };
    let new = if hashes == level as usize {
        rest.to_string()
    } else {
        format!("{} {rest}", "#".repeat(level as usize))
    };
    let text = format!("{}{}{}", &src[..start], new, &src[end..]);
    let cur = start + new.len();
    Edit {
        text,
        anchor: cur,
        cursor: cur,
    }
}

/// Enter pressed with the cursor at `cursor` and no selection: continue a
/// list (or end it on an empty item). None: an ordinary new line.
#[must_use]
pub fn enter(src: &str, cursor: usize) -> Option<Edit> {
    let c = clamp_char(src, cursor);
    let (start, end) = line_span(src, c, c);
    if c != end {
        return None;
    }
    let last_row = !src[end..].trim_start_matches(['\r', '\n']).starts_with('|')
        || !src[end..].starts_with(['\r', '\n']);
    if let Some((next, at)) = table_next_row(&src[start..end], last_row) {
        if next.is_empty() {
            let text = format!("{}{}", &src[..start], &src[end..]);
            return Some(Edit {
                text,
                anchor: start,
                cursor: start,
            });
        }
        let text = format!("{}\n{next}{}", &src[..c], &src[c..]);
        let cur = c + 1 + at;
        return Some(Edit {
            text,
            anchor: cur,
            cursor: cur,
        });
    }
    let next = continue_list(&src[start..end])?;
    if next.is_empty() {
        let text = format!("{}{}", &src[..start], &src[end..]);
        return Some(Edit {
            text,
            anchor: start,
            cursor: start,
        });
    }
    let text = format!("{}\n{next}{}", &src[..c], &src[c..]);
    let cur = c + 1 + next.len();
    Some(Edit {
        text,
        anchor: cur,
        cursor: cur,
    })
}

/// A memo's text as one line of plain words, for the list's previews:
/// no md signs, a box for a task, a dot for a bullet.
#[must_use]
pub fn plain(src: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for b in blocks(src) {
        let lead = match &b.kind {
            Kind::Blank | Kind::Rule | Kind::Fence | Kind::TableSep => continue,
            Kind::Task(c) => if *c { "☑ " } else { "☐ " }.to_string(),
            Kind::Bullet => "• ".to_string(),
            Kind::Number(m) => format!("{m} "),
            _ => String::new(),
        };
        let text = if let Kind::TableRow { cells, .. } = &b.kind {
            cells
                .iter()
                .map(|c| plain_inline(c))
                .collect::<Vec<_>>()
                .join(" · ")
        } else if matches!(b.kind, Kind::Code) {
            b.text.clone()
        } else {
            plain_inline(&b.text)
        };
        if !text.trim().is_empty() {
            out.push(lead + text.trim());
        }
    }
    out.join("  ")
}

/// Inline md without its signs: `**`, `~~`, `` ` ``, paired `*`/`_`, and
/// `[words](url)` → words.
fn plain_inline(s: &str) -> String {
    let mut t = s
        .replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "");
    if t.matches('*').count().is_multiple_of(2) {
        t = t.replace('*', "");
    }
    let mut out = String::with_capacity(t.len());
    let mut rest = t.as_str();
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        if let Some(close) = after.find("](")
            && let Some(end) = after[close + 2..].find(')')
        {
            out.push_str(&rest[..open]);
            out.push_str(&after[..close]);
            rest = &after[close + 2 + end + 1..];
        } else {
            out.push_str(&rest[..=open]);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn tables_go_on() {
        let e = enter("| a | b |\n|---|---|\n| 1 | 2 |", 29).unwrap();
        assert_eq!(e.text, "| a | b |\n|---|---|\n| 1 | 2 |\n|  |  |");
        assert_eq!(e.cursor, 32);
        // After the separator too, and an empty row ends the table.
        assert_eq!(
            enter("| a |\n|---|", 11).unwrap().text,
            "| a |\n|---|\n|  |"
        );
        assert_eq!(
            enter("| a |\n|---|\n|  |", 16).unwrap().text,
            "| a |\n|---|\n"
        );
        // An empty row with rows below: one more row.
        assert_eq!(
            enter("| a |\n|---|\n|  |\n|  |", 16).unwrap().text,
            "| a |\n|---|\n|  |\n|  |\n|  |"
        );
        let e = insert_table("words", 2);
        assert_eq!(
            e.text,
            "words\n\n|  |  |  |\n|---|---|---|\n|  |  |  |\n|  |  |  |"
        );
        assert_eq!(&e.text[(e.cursor - 2)..=e.cursor], "|  ");
        let e = insert_table("a\n\nb", 2);
        assert_eq!(
            e.text,
            "a\n\n|  |  |  |\n|---|---|---|\n|  |  |  |\n|  |  |  |\nb"
        );
        assert_eq!(e.cursor, 5);
        let e = insert_table("\n\nb", 1);
        assert_eq!(
            e.text,
            "\n|  |  |  |\n|---|---|---|\n|  |  |  |\n|  |  |  |\nb"
        );
        assert_eq!(e.cursor, 3);
        // An empty last line right under words: a blank line first.
        let e = insert_table("a\n", 2);
        assert_eq!(
            e.text,
            "a\n\n|  |  |  |\n|---|---|---|\n|  |  |  |\n|  |  |  |"
        );
        assert_eq!(e.cursor, 5);
        assert_eq!(insert_table("", 0).cursor, 2);
    }

    #[test]
    fn source_offsets() {
        // "- a **bold** x" renders as "a bold x".
        let src = "- a **bold** x";
        let words = "a **bold** x";
        let raw = "a bold x";
        assert_eq!(source_offset_of(src, words, raw, -1), 0);
        assert_eq!(source_offset_of(src, words, raw, 0), 2);
        assert_eq!(source_offset_of(src, words, raw, 2), 4); // before "**bold"
        assert_eq!(source_offset_of(src, words, raw, 3), 7); // after "b"
        assert_eq!(source_offset_of(src, words, raw, 8), src.len());
        // Escapes and Korean.
        assert_eq!(
            source_offset_of("가 \\*나", "가 \\*나", "가 *나", 5),
            "가 \\*".len()
        );
        // Words that are not the line's end: offsets from its start.
        assert_eq!(source_offset_of("abc", "zz", "abc", 1), 1);
        // A selection inside a letter's bytes rounds down.
        assert_eq!(source_offset_of("가나", "가나", "가나", 4), 3);
    }

    #[test]
    fn line_spans() {
        let src = "ab\r\ncd\n\nef";
        assert_eq!(source_line_span(src, 0), (0, 2));
        assert_eq!(source_line_span(src, 1), (4, 6));
        assert_eq!(source_line_span(src, 2), (7, 7));
        assert_eq!(source_line_span(src, 3), (8, 10));
        assert_eq!(source_line_span(src, 9), (10, 10));
    }

    use super::*;

    #[test]
    fn plain_previews() {
        assert_eq!(
            plain("- [ ] 우유\n- [x] 빵\n\n**plan** and [docs](http://x)"),
            "☐ 우유  ☑ 빵  plan and docs"
        );
        assert_eq!(plain("1. a*b\n> *q*"), "1. a*b  q");
        assert_eq!(plain("| a | b |\n|---|---|"), "a · b");
    }

    #[test]
    fn kinds() {
        let b = blocks(
            "# 제목\n- 사과\n  - [x] 배\n1. 하나\n> 인용\n---\n```\n# 코드\n```\n\n#태그 글",
        );
        let k: Vec<_> = b
            .iter()
            .map(|b| (b.kind.clone(), b.indent, b.text.as_str()))
            .collect();
        assert_eq!(
            k,
            vec![
                (Kind::Heading(1), 0, "제목"),
                (Kind::Bullet, 0, "사과"),
                (Kind::Task(true), 1, "배"),
                (Kind::Number("1.".into()), 0, "하나"),
                (Kind::Quote, 0, "인용"),
                (Kind::Rule, 0, ""),
                (Kind::Fence, 0, ""),
                (Kind::Code, 0, "# 코드"),
                (Kind::Fence, 0, ""),
                (Kind::Blank, 0, ""),
                (Kind::Text, 0, "#태그 글"),
            ]
        );
    }

    #[test]
    fn links() {
        assert_eq!(
            first_link("see [doc](https://a.b/#c) and x"),
            "https://a.b/#c"
        );
        assert_eq!(
            first_link("go https://x.kr/a?b=1 now"),
            "https://x.kr/a?b=1"
        );
        assert_eq!(first_link("plain"), "");
    }

    #[test]
    fn line_editing() {
        assert_eq!(source_lines("a\r\nb\n"), vec!["a", "b", ""]);
        assert_eq!(replace_lines("a\nb\nc", 1, 1, &["B"]), "a\nB\nc");
        assert_eq!(
            replace_lines("a\r\nb", 1, 1, &["b1", "b2"]),
            "a\r\nb1\r\nb2"
        );
        assert_eq!(replace_lines("a\nb", 0, 2, &["ab"]), "ab");
        assert_eq!(replace_lines("a", 1, 0, &["new"]), "a\nnew");
        // Every byte not on the line stays.
        let src = "# t\n- [ ] x  \n\n끝";
        assert_eq!(replace_lines(src, 1, 1, &[source_lines(src)[1]]), src);
    }

    #[test]
    fn tables() {
        let src = "앞\n| 이름 | 값 |\n|:--|--:|\n| a | **1** |\n| `x|y` | 2 \\| 3 |\n뒤";
        let b = blocks(src);
        assert_eq!(b[0].kind, Kind::Text);
        match &b[1].kind {
            Kind::TableRow {
                cells,
                header,
                align,
            } => {
                assert_eq!(cells, &vec!["이름".to_string(), "값".to_string()]);
                assert!(*header);
                assert_eq!(align, &vec![Align::Left, Align::Right]);
            }
            k => panic!("{k:?}"),
        }
        assert_eq!(b[2].kind, Kind::TableSep);
        assert!(
            matches!(&b[3].kind, Kind::TableRow { header: false, cells, .. } if cells[1] == "**1**")
        );
        assert!(
            matches!(&b[4].kind, Kind::TableRow { cells, .. } if cells == &vec!["`x|y`".to_string(), "2 \\| 3".to_string()])
        );
        assert_eq!(b[5].kind, Kind::Text);
        // A lone line with a pipe is not a table.
        assert_eq!(blocks("a | b\nc")[0].kind, Kind::Text);
        assert_eq!(
            b.iter().map(|x| x.line).collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn fences_close_only_on_their_own_kind() {
        let k: Vec<Kind> = blocks("```\n~~~\nx\n````\n```\ny")
            .into_iter()
            .map(|b| b.kind)
            .collect();
        assert_eq!(
            k,
            vec![
                Kind::Fence,
                Kind::Code,
                Kind::Code,
                Kind::Fence,
                Kind::Fence,
                Kind::Code
            ]
        );
    }

    #[test]
    fn toggle_changes_one_letter() {
        let src = "할 일\r\n- [ ] 우유\r\n  - [x] 빵\r\n";
        let a = toggle_task(src, 1).unwrap();
        assert_eq!(a, "할 일\r\n- [x] 우유\r\n  - [x] 빵\r\n");
        let b = toggle_task(&a, 2).unwrap();
        assert_eq!(b, "할 일\r\n- [x] 우유\r\n  - [ ] 빵\r\n");
        assert_eq!(toggle_task(src, 0), None);
        assert_eq!(toggle_task("1. [ ] a", 0).unwrap(), "1. [x] a");
    }

    #[test]
    fn lists_continue() {
        assert_eq!(continue_list("- 사과").as_deref(), Some("- "));
        assert_eq!(continue_list("  * [x] 배").as_deref(), Some("  * [ ] "));
        assert_eq!(continue_list("9) 아홉").as_deref(), Some("10) "));
        assert_eq!(continue_list("- ").as_deref(), Some(""));
        assert_eq!(continue_list("- [ ] ").as_deref(), Some(""));
        assert_eq!(continue_list("그냥 글"), None);
        assert_eq!(continue_list("-5도"), None);
    }

    #[test]
    fn editing() {
        let e = wrap("ab cd", 3, 5, "**");
        assert_eq!((e.text.as_str(), e.anchor, e.cursor), ("ab **cd**", 5, 7));
        let back = wrap(&e.text, e.anchor, e.cursor, "**");
        assert_eq!(back.text, "ab cd");
        let l = link("go here", 3, 7);
        assert_eq!(&l.text, "go [here](https://)");
        assert_eq!(&l.text[l.anchor..l.cursor], "https://");
        let c = toggle_checkbox("a\nb\nc", 0, 3);
        assert_eq!(c.text, "- [ ] a\n- [ ] b\nc");
        assert_eq!(toggle_checkbox(&c.text, 0, 9).text, "a\nb\nc");
        assert_eq!(heading("x\ntitle", 3, 2).text, "x\n## title");
        assert_eq!(heading("## title", 0, 2).text, "title");
        assert_eq!(heading("# title", 0, 3).text, "### title");
        let e = enter("- a", 3).unwrap();
        assert_eq!((e.text.as_str(), e.cursor), ("- a\n- ", 6));
        assert_eq!(enter("- a\n- ", 6).unwrap().text, "- a\n");
        assert_eq!(enter("plain", 5), None);
        assert_eq!(enter("- a", 1), None);
    }

    #[test]
    fn tags_found_and_coloured() {
        assert_eq!(
            tags("회의 #업무 와 #to-do, 이슈#1 #2026"),
            vec!["업무", "to-do"]
        );
        assert_eq!(
            inline_with_tags("a #b `#c`", "#fff"),
            "a <font color=\"#fff\">#b</font> `#c`"
        );
        // Links keep their anchors; numbers and mid-word # are not tags.
        assert_eq!(
            inline_with_tags("[문서](https://x.com/#sec) #2026 a#b", "#fff"),
            "[문서](https://x.com/#sec) #2026 a#b"
        );
        assert_eq!(
            inline_with_tags("<b>x</b> `<i>`", "#fff"),
            "&lt;b&gt;x&lt;/b&gt; `<i>`"
        );
        assert_eq!(tags("#a/b c#d #3"), vec!["a/b"]);
    }
}
