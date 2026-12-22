//! Shared in: text another app hands to Todo becomes one task ("할 일로",
//! docs/MEMO-SHARE-PLAN.md). The ways in and their checks are Memo's
//! (`glasslet_memo_core::share`: Android's share and text-selection menus,
//! `--add -`); this is only how text turns into a task.

use glasslet_memo_core::share::{MAX_BYTES, Refused};

/// The longest title a share makes; the whole text then goes to the note.
pub const MAX_TITLE: usize = 120;

/// A task's (title, note) from a share: `title` (a share's subject,
/// `--title`) over `text`. Without one, the first line is the title and
/// the rest the note. A first line too long to be a title is cut at a word
/// and the note keeps the whole text.
///
/// # Errors
///
/// `Refused::TooBig` over the size limit, `NotText` when the bytes are not text, `Empty` when nothing is left.
pub fn task_of(title: Option<&str>, text: &str) -> Result<(String, String), Refused> {
    if text.len() > MAX_BYTES {
        return Err(Refused::TooBig);
    }
    if text.contains('\0') || title.is_some_and(|t| t.contains('\0')) {
        return Err(Refused::NotText);
    }
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let body = text.trim_matches('\n').trim_end();
    let hint = title.and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty()));
    if let Some(whole) = hint {
        // A link shared under its page's title: title, then the link. A
        // title cut short keeps its whole self at the top of the note.
        let (t, cut_short) = cut(whole);
        let body = if body.trim() == whole { "" } else { body };
        let note = match (cut_short, body.is_empty()) {
            (false, _) => body.to_string(),
            (true, true) => whole.to_string(),
            (true, false) => format!("{whole}\n{body}"),
        };
        return Ok((t, note));
    }
    let mut lines = body.lines();
    let Some(first) = lines.by_ref().map(str::trim).find(|l| !l.is_empty()) else {
        return Err(Refused::Empty);
    };
    // A line that is only marks ("---", "# ") stays as it is.
    let named = glasslet_memo_core::names::title_of(first);
    let first = if named.is_empty() {
        first.to_string()
    } else {
        named
    };
    let (t, cut_short) = cut(&first);
    let note = if cut_short {
        body.trim().to_string()
    } else {
        lines
            .collect::<Vec<_>>()
            .join("\n")
            .trim_matches('\n')
            .to_string()
    };
    Ok((t, note))
}

/// `s` as a title: at most [`MAX_TITLE`] characters, cut after a word when
/// it can be, with "…"; true when cut.
fn cut(s: &str) -> (String, bool) {
    if s.chars().count() <= MAX_TITLE {
        return (s.to_string(), false);
    }
    let head: String = s.chars().take(MAX_TITLE).collect();
    let at = head
        .rfind(char::is_whitespace)
        .filter(|&i| i > head.len() / 2)
        .unwrap_or(head.len());
    (format!("{}…", head[..at].trim_end()), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(title: Option<&str>, text: &str) -> (String, String) {
        task_of(title, text).unwrap()
    }

    #[test]
    fn first_line_is_the_title() {
        assert_eq!(
            ok(None, "우유 사기\r\n- 저지방\n- 2통\n"),
            ("우유 사기".into(), "- 저지방\n- 2통".into())
        );
        assert_eq!(
            ok(None, "\n\n# 회의 준비\n"),
            ("회의 준비".into(), String::new())
        );
        assert_eq!(ok(None, "\u{feff}한 줄"), ("한 줄".into(), String::new()));
    }

    #[test]
    fn a_subject_is_the_title_and_a_link_the_note() {
        assert_eq!(
            ok(Some("기사 제목\n둘째 줄"), "https://example.com/a"),
            ("기사 제목".into(), "https://example.com/a".into())
        );
        assert_eq!(
            ok(Some("같은 글"), "같은 글"),
            ("같은 글".into(), String::new())
        );
        assert_eq!(ok(Some("제목"), ""), ("제목".into(), String::new()));
    }

    #[test]
    fn a_long_line_is_cut_and_kept_whole_in_the_note() {
        let long = "가나다 ".repeat(40);
        let (t, n) = ok(None, &long);
        assert!(
            t.ends_with('…') && t.chars().count() <= MAX_TITLE + 1,
            "{t}"
        );
        assert_eq!(n, long.trim());
    }

    #[test]
    fn nothing_or_not_text_is_refused() {
        assert_eq!(task_of(None, " \n\n"), Err(Refused::Empty));
        assert_eq!(task_of(Some(" "), ""), Err(Refused::Empty));
        assert_eq!(task_of(None, "a\0b"), Err(Refused::NotText));
        let big = "a".repeat(MAX_BYTES + 1);
        assert_eq!(task_of(None, &big), Err(Refused::TooBig));
    }

    #[test]
    fn marks_only_line_and_long_subject() {
        let (t, n) = task_of(None, "---\nbuy milk\n").unwrap();
        assert_eq!((t.as_str(), n.as_str()), ("---", "buy milk"));
        let long = "word ".repeat(40);
        let (t, n) = task_of(Some(&long), "https://x.example").unwrap();
        assert!(t.ends_with('…') && t.chars().count() <= MAX_TITLE);
        assert_eq!(n, format!("{}\nhttps://x.example", long.trim()));
    }
}
