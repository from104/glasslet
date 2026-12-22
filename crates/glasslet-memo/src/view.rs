//! From memo-core's data to what the Slint windows show.

use crate::{MdLine, Tint};
use glasslet_memo_core::md::{self, Kind};
use glasslet_num::{to_index, to_int};
use slint::{ModelRc, SharedString, StyledText, VecModel};
use std::fmt::Write as _;
use std::ops::Range;

/// Lines of a rendered memo. `max` caps how many (cards show the start).
pub fn md_lines(text: &str, accent: slint::Color, max: usize) -> ModelRc<MdLine> {
    md_lines_with(text, accent, max, None)
}

/// [`md_lines`] for live editing: a row for source line `edit` is there
/// even when it is an empty last line (the place to type the next one).
pub fn md_lines_with(
    text: &str,
    accent: slint::Color,
    max: usize,
    edit: Option<usize>,
) -> ModelRc<MdLine> {
    let tag = format!(
        "#{:02x}{:02x}{:02x}",
        accent.red(),
        accent.green(),
        accent.blue()
    );
    let lines: Vec<MdLine> = md::blocks(text)
        .into_iter()
        .take(max)
        .map(|b| {
            let (kind, level, checked, mark) = match &b.kind {
                Kind::Text => (0, 0, false, String::new()),
                Kind::Blank => (1, 0, false, String::new()),
                Kind::Heading(l) => (2, i32::from(*l), false, String::new()),
                Kind::Bullet => (3, 0, false, String::new()),
                Kind::Number(m) => (4, 0, false, m.clone()),
                Kind::Task(c) => (5, 0, *c, String::new()),
                Kind::Quote => (6, 0, false, String::new()),
                Kind::Code => (7, 0, false, String::new()),
                Kind::Fence => (8, 0, false, String::new()),
                Kind::Rule => (9, 0, false, String::new()),
                // level 1 = the header row.
                Kind::TableRow { header, .. } => (10, i32::from(*header), false, String::new()),
                Kind::TableSep => (11, 0, false, String::new()),
            };
            // A cell is inline only: a leading "-", "1." or "#" is a letter,
            // not a list or heading.
            let inline_styled = |text: &str| {
                let mark = ["-", "*", "+", "#", ">"]
                    .iter()
                    .any(|m| text == *m || text.starts_with(&format!("{m} ")));
                let number = text
                    .split_once(". ")
                    .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
                let lead = mark || number;
                let md_text = if lead {
                    format!("\\{text}")
                } else {
                    text.to_string()
                };
                StyledText::from_markdown(&md::inline_with_tags(&md_text, &tag))
                    .unwrap_or_else(|_| StyledText::from_plain_text(text))
            };
            let (cells, aligns): (Vec<StyledText>, Vec<i32>) = match &b.kind {
                Kind::TableRow { cells, align, .. } => (
                    cells.iter().map(|c| inline_styled(c)).collect(),
                    (0..cells.len())
                        .map(|k| match align.get(k) {
                            Some(md::Align::Center) => 1,
                            Some(md::Align::Right) => 2,
                            _ => 0,
                        })
                        .collect(),
                ),
                _ => (Vec::new(), Vec::new()),
            };
            let styled = if matches!(b.kind, Kind::Code) {
                StyledText::from_plain_text(&b.text)
            } else if matches!(
                b.kind,
                Kind::Fence | Kind::Blank | Kind::Rule | Kind::TableRow { .. } | Kind::TableSep
            ) {
                StyledText::default()
            } else {
                let mut inline = md::inline_with_tags(&b.text, &tag);
                // Checked items are struck through, as on paper.
                if checked && !inline.is_empty() && !inline.contains("~~") {
                    inline = format!("~~{inline}~~");
                }
                StyledText::from_markdown(&inline)
                    .unwrap_or_else(|_| StyledText::from_plain_text(&b.text))
            };
            MdLine {
                kind,
                level,
                indent: i32::from(b.indent),
                checked,
                mark: mark.into(),
                line: to_int::<i32>(b.line),
                text: styled,
                link: if matches!(b.kind, Kind::Code | Kind::Fence) {
                    SharedString::default()
                } else {
                    md::first_link(&b.text).into()
                },
                plain: b.text.into(),
                cells: ModelRc::new(VecModel::from(cells)),
                aligns: ModelRc::new(VecModel::from(aligns)),
            }
        })
        .collect::<Vec<MdLine>>();
    let mut lines = lines;
    if let Some(l) = edit
        && !lines.iter().any(|m| to_index(m.line) == l)
    {
        lines.push(MdLine {
            kind: 1,
            line: to_int::<i32>(l),
            ..Default::default()
        });
    }
    ModelRc::new(VecModel::from(lines))
}

/// md for `StyledText`: the text as plain letters (md signs escaped), with
/// `ranges` (byte ranges into `text`) bold in the highlight colour.
pub fn marked_md(text: &str, ranges: &[Range<usize>]) -> String {
    fn esc(out: &mut String, s: &str) {
        for c in s.chars() {
            match c {
                '\n' | '\r' => out.push(' '),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '&' => out.push_str("&amp;"),
                c if c.is_ascii_punctuation() => {
                    out.push('\\');
                    out.push(c);
                }
                c => out.push(c),
            }
        }
    }
    let mut out = String::with_capacity(text.len() + 32);
    let mut at = 0;
    for r in ranges {
        let (s, e) = (r.start.clamp(at, text.len()), r.end.min(text.len()));
        if s >= e || !text.is_char_boundary(s) || !text.is_char_boundary(e) {
            continue;
        }
        esc(&mut out, &text[at..s]);
        let _ = write!(out, "<font color=\"{}\">**", crate::platform::look::mark());
        esc(&mut out, &text[s..e]);
        out.push_str("**</font>");
        at = e;
    }
    esc(&mut out, &text[at..]);
    out
}

pub fn marked(text: &str, ranges: &[Range<usize>]) -> StyledText {
    StyledText::from_markdown(&marked_md(text, ranges))
        .unwrap_or_else(|_| StyledText::from_plain_text(text))
}

/// A memo's title and a snippet for the list, as (start, end) byte spans
/// of the text: the title's line, then what follows (or, if a match lies
/// further on, the part around it).
pub fn excerpt(text: &str, ranges: &[Range<usize>]) -> (Range<usize>, Range<usize>) {
    let title = glasslet_memo_core::names::title_of(text);
    // The title is the end of the first line with text, after its marks
    // ("- [x] x": the last x, not the one in the box).
    let first = text
        .lines()
        .map(|l| l.as_ptr() as usize - text.as_ptr() as usize)
        .zip(text.lines())
        .find(|(_, l)| !l.trim().is_empty());
    let tstart = match first {
        Some((at, line)) if !title.is_empty() => line.rfind(title.as_str()).map_or(at, |k| at + k),
        _ => 0,
    };
    let tend = tstart + title.len();
    let line_end = text[tend..].find('\n').map_or(text.len(), |i| tend + i);
    let mut s = line_end;
    while s < text.len() && text[s..].starts_with(['\n', '\r', ' ']) {
        s += 1;
    }
    if let Some(r) = ranges.iter().find(|r| r.start >= s) {
        // Some 30 characters before the match.
        let mut back = r.start;
        for _ in 0..30 {
            if back <= s {
                break;
            }
            back -= 1;
            while !text.is_char_boundary(back) {
                back -= 1;
            }
        }
        s = back.max(s);
    }
    let mut e = s;
    for (n, (i, _)) in text[s..].char_indices().enumerate() {
        if n >= 160 {
            break;
        }
        e = s + i;
    }
    if let Some(c) = text[e..].chars().next() {
        e += c.len_utf8();
    }
    (tstart..tend, s..e.min(text.len()))
}

/// The ranges that fall in `span`, moved to start at it.
pub fn ranges_in(ranges: &[Range<usize>], span: &Range<usize>) -> Vec<Range<usize>> {
    ranges
        .iter()
        .filter(|r| r.end > span.start && r.start < span.end)
        .map(|r| r.start.max(span.start) - span.start..r.end.min(span.end) - span.start)
        .collect()
}

/// "14:05" today; "11월 28일" / "Nov 28" this year; "2025. 11. 28." /
/// "Nov 28, 2025" before.
pub fn when(ms: u64) -> String {
    let now = glasslet_shell::time::datetime(glasslet_shell::time::now_ms());
    let then = glasslet_shell::time::datetime(to_int::<i64>(ms));
    when_in(&now, &then, glasslet_memo_core::i18n::lang())
}

fn when_in(now: &str, then: &str, lang: &str) -> String {
    if now[..10] == then[..10] {
        return then[11..16].to_string();
    }
    let (y, m, d) = (
        &then[..4],
        then[5..7].parse::<usize>().unwrap_or(1),
        then[8..10].parse::<u32>().unwrap_or(1),
    );
    let same_year = now[..4] == then[..4];
    if lang == "ko" {
        if same_year {
            format!("{m}월 {d}일")
        } else {
            format!("{y}. {m}. {d}.")
        }
    } else {
        const MON: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let mon = MON[m.clamp(1, 12) - 1];
        if same_year {
            format!("{mon} {d}")
        } else {
            format!("{mon} {d}, {y}")
        }
    }
}

pub fn strings(items: &[&str]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items
            .iter()
            .map(|s| SharedString::from(*s))
            .collect::<Vec<_>>(),
    ))
}

pub fn tint_named(all: &[Tint], name: &str) -> Tint {
    let name = glasslet_shell::tint::canonical(name).unwrap_or(name);
    all.iter()
        .find(|t| t.name == name)
        .or_else(|| all.first())
        .cloned()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list of one range.
    fn one(range: Range<usize>) -> Vec<Range<usize>> {
        std::iter::once(range).collect()
    }

    #[test]
    fn marks_escape_md() {
        assert_eq!(
            marked_md("a*b <c>", &one(2..3)),
            "a\\*<font color=\"#ffd54f\">**b**</font> &lt;c&gt;"
        );
        assert!(
            StyledText::from_markdown(&marked_md("# 1. *x* [y](z) `q`\n- r", &one(0..3))).is_ok()
        );
    }

    #[test]
    fn excerpts() {
        let t = "# 장보기\n\n우유와 빵, 그리고 아주 긴 줄";
        let (a, b) = excerpt(t, &[]);
        assert_eq!(&t[a], "장보기");
        assert!(t[b].starts_with("우유"));
        let t = "- [x] x\nbody";
        let (a, _) = excerpt(t, &[]);
        assert_eq!(a, 6..7);
        assert_eq!(ranges_in(&[2..6, 20..22], &(4..10)), one(0..2));
    }

    #[test]
    fn dates() {
        let now = "2026-11-30 10:00:00";
        assert_eq!(when_in(now, "2026-11-30 09:05:00", "ko"), "09:05");
        assert_eq!(when_in(now, "2026-11-08 09:05:00", "ko"), "11월 8일");
        assert_eq!(when_in(now, "2026-11-08 09:05:00", "en"), "Nov 8");
        assert_eq!(when_in(now, "2025-01-02 09:05:00", "ko"), "2025. 1. 2.");
        assert_eq!(when_in(now, "2025-01-02 09:05:00", "en"), "Jan 2, 2025");
    }

    #[test]
    fn lines_never_fail() {
        use slint::Model;
        let m = md_lines(
            "# 제목\n- [x] *끝*\n```\n<b>\n```\n| a | b |\n> 인용\n1) 하나\n***",
            slint::Color::from_rgb_u8(1, 2, 3),
            100,
        );
        assert_eq!(m.row_count(), 9);
        let t = md_lines(
            "| a | **b** |\n|---|:-:|\n| 1 | 2 |",
            slint::Color::from_rgb_u8(1, 2, 3),
            100,
        );
        let rows: Vec<MdLine> = (0..t.row_count()).filter_map(|i| t.row_data(i)).collect();
        assert_eq!(
            rows.iter().map(|r| r.kind).collect::<Vec<_>>(),
            vec![10, 11, 10]
        );
        assert_eq!(rows[0].level, 1);
        assert_eq!(rows[2].cells.row_count(), 2);
        assert_eq!(rows[0].aligns.row_data(1), Some(1));
    }
}
