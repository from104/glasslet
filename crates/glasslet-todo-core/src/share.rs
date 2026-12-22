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

    #[test]
    fn a_share_becomes_a_title_and_a_note() {
        let link = "https://example.com/a";
        for (subject, text, title, note) in [
            (None, "우유\r\n- 저지방\n- 2통\n", "우유", "- 저지방\n- 2통"),
            (None, "\u{feff}\n\n# 회의 준비\n", "회의 준비", ""),
            (None, "---\nbuy milk\n", "---", "buy milk"),
            (Some("기사 제목\n둘째 줄"), link, "기사 제목", link),
            (Some("같은 글"), "같은 글", "같은 글", ""),
        ] {
            let want = Ok((title.to_string(), note.to_string()));
            assert_eq!(task_of(subject, text), want);
        }
        // A title cut short is kept whole in the note.
        let long = "word ".repeat(40);
        let (title, note) = task_of(Some(&long), link).unwrap();
        assert!(title.ends_with('…') && title.chars().count() <= MAX_TITLE);
        assert_eq!(note, format!("{}\n{link}", long.trim()));
        let big = "a".repeat(MAX_BYTES + 1);
        assert_eq!(task_of(None, &big), Err(Refused::TooBig));
        assert_eq!(task_of(None, "a\0b"), Err(Refused::NotText));
        assert_eq!(task_of(Some(" "), " \n"), Err(Refused::Empty));
    }
}
