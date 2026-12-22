//! Quick add: one line → a task (TODO-DESIGN §5, CONTRACT §6).
//!
//! "보고서 내일 3시 @업무 #보고 !" → "보고서", due tomorrow 15:00, list 업무,
//! tag 보고, star. Marks outside quotes:
//! - `@name`: a list by exact name, then the start of a name, then 초성
//!   (`@ㅇㅁ`); no match is a new list.
//! - `#word`: a tag (several).
//! - `!`: a star, only as a word of its own ("끝!" stays in the title).
//! - The date and time: cal-core's `parse_when` (1–6 o'clock alone is PM).
//!
//! Every part read is a chip with its byte ranges, so the app can show it
//! and give it back to the title (pass its ranges in `keep`).

use std::ops::Range;

use glasslet_cal_core::Date;
use glasslet_cal_core::when::{Civil, cut, parse_when};

use crate::time::Due;

/// The list an `@name` picks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListPick {
    Existing(String),
    /// No list has this name: made when the task is added.
    New(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChipKind {
    Due,
    /// The view's default due (no ranges).
    DefaultDue,
    List(ListPick),
    Tag(String),
    Star,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub kind: ChipKind,
    pub ranges: Vec<Range<usize>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quick {
    pub title: String,
    pub due: Option<Due>,
    pub list: Option<ListPick>,
    pub tags: Vec<String>,
    pub star: bool,
    pub chips: Vec<Chip>,
    /// Another reading of the time was possible.
    pub ambiguous: bool,
    /// The other readings, best first.
    pub alts: Vec<Due>,
}

/// A list id for `q` among `(id, name)`: exact (id or name), then the start
/// of a name, then 초성. No typo-tolerant match (a new name must stay new).
#[must_use]
pub fn match_list(q: &str, lists: &[(String, String)]) -> Option<String> {
    let ql = q.to_lowercase();
    if ql.is_empty() {
        return None;
    }
    lists
        .iter()
        .find(|(id, n)| id == q || n.to_lowercase() == ql)
        .or_else(|| {
            lists.iter().find(|(id, n)| {
                n.to_lowercase().starts_with(&ql) || (q.len() >= 4 && id.starts_with(q))
            })
        })
        .or_else(|| {
            lists
                .iter()
                .find(|(_, n)| initials(n).starts_with(&ql) && ql.chars().all(is_cho))
        })
        .map(|(id, _)| id.clone())
}

fn is_cho(c: char) -> bool {
    ('ㄱ'..='ㅎ').contains(&c)
}

/// "업무" → "ㅇㅁ" (other letters as they are, lowercased).
fn initials(s: &str) -> String {
    s.chars()
        .map(|c| glasslet_memo_core::search::initial(c).unwrap_or(c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Ranges inside quotes (with the quotes), and `keep`.
fn protected(text: &str, keep: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = keep.to_vec();
    let mut open: Option<usize> = None;
    for (i, c) in text.char_indices() {
        if matches!(c, '"' | '“' | '”') {
            match open.take() {
                Some(s) => out.push(s..i + c.len_utf8()),
                None => open = Some(i),
            }
        }
    }
    if let Some(s) = open {
        out.push(s..text.len());
    }
    out
}

fn inside(r: &Range<usize>, ps: &[Range<usize>]) -> bool {
    ps.iter().any(|p| r.start < p.end && p.start < r.end)
}

/// Blank out byte ranges with spaces (offsets stay the same).
fn blank(text: &str, ranges: &[Range<usize>]) -> String {
    let mut s = text.as_bytes().to_vec();
    for r in ranges {
        for b in &mut s[r.start.min(text.len())..r.end.min(text.len())] {
            *b = b' ';
        }
    }
    // Blanking whole characters keeps UTF-8 valid; a cut inside one would not.
    String::from_utf8(s).unwrap_or_else(|_| text.to_string())
}

/// Words with their ranges (split on whitespace).
fn words(text: &str) -> Vec<(&str, Range<usize>)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((&text[s..i], s..i));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        out.push((&text[s..], s..text.len()));
    }
    out
}

/// Reads a quick-add line. `lists` = `(id, name)`; `default_due` = the
/// view's (today in "오늘"); `keep` = ranges given back to the title.
#[must_use]
pub fn parse(
    text: &str,
    now: Civil,
    lists: &[(String, String)],
    default_due: Option<Date>,
    keep: &[Range<usize>],
) -> Quick {
    let prot = protected(text, keep);
    let mut used: Vec<Range<usize>> = Vec::new();
    let mut chips = Vec::new();
    let (mut list, mut tags, mut star) = (None, Vec::new(), false);
    for (w, r) in words(text) {
        if inside(&r, &prot) {
            continue;
        }
        if let Some(name) = w.strip_prefix('@').filter(|n| !n.is_empty()) {
            if list.is_none() {
                let pick = match match_list(name, lists) {
                    Some(id) => ListPick::Existing(id),
                    None => ListPick::New(name.to_string()),
                };
                list = Some(pick.clone());
                chips.push(Chip {
                    kind: ChipKind::List(pick),
                    ranges: vec![r.clone()],
                });
                used.push(r);
            }
        } else if let Some(tag) = w.strip_prefix('#').filter(|n| !n.is_empty()) {
            // The same tag or `!` twice: one chip with both ranges, so its
            // × gives both back.
            let kind = ChipKind::Tag(tag.to_string());
            if let Some(c) = chips.iter_mut().find(|c| c.kind == kind) {
                c.ranges.push(r.clone());
            } else {
                tags.push(tag.to_string());
                chips.push(Chip {
                    kind,
                    ranges: vec![r.clone()],
                });
            }
            used.push(r);
        } else if w == "!" {
            match chips.iter_mut().find(|c| c.kind == ChipKind::Star) {
                Some(c) => c.ranges.push(r.clone()),
                None => chips.push(Chip {
                    kind: ChipKind::Star,
                    ranges: vec![r.clone()],
                }),
            }
            star = true;
            used.push(r);
        }
    }
    let mut hide = prot.clone();
    hide.extend(used.iter().cloned());
    let when = parse_when(&blank(text, &hide), now);
    let mut due = None;
    let (mut ambiguous, mut alts) = (false, Vec::new());
    if let Some(w) = &when {
        used.extend(w.spans.iter().cloned());
        chips.push(Chip {
            kind: ChipKind::Due,
            ranges: w.spans.clone(),
        });
        due = Some(Due {
            date: w.date,
            time: w.time,
        });
        ambiguous = w.ambiguous;
        alts = w
            .alts
            .iter()
            .map(|(d, t)| Due { date: *d, time: *t })
            .collect();
    } else if let Some(d) = default_due {
        due = Some(Due::day(d));
        chips.push(Chip {
            kind: ChipKind::DefaultDue,
            ranges: Vec::new(),
        });
    }
    let title = cut(text, &used)
        .replace(['"', '“', '”'], "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Quick {
        title,
        due,
        list,
        tags,
        star,
        chips,
        ambiguous,
        alts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(s: &str, default: Option<&str>, given_back: &[Range<usize>]) -> Quick {
        let now = Civil {
            date: Date::parse("2026-12-03").unwrap(),
            h: 10,
            m: 0,
        };
        let lists = [("tasks", "할일"), ("L1", "업무"), ("L2", "장보기")];
        let lists = lists.map(|(id, name)| (id.to_string(), name.to_string()));
        let default = default.map(|d| Date::parse(d).unwrap());
        parse(s, now, &lists, default, given_back)
    }
    fn q(s: &str) -> Quick {
        read(s, None, &[])
    }
    /// The line again after the × of its only chip.
    fn without_chip(s: &str) -> Quick {
        let x = q(s);
        assert_eq!(x.chips.len(), 1);
        read(s, None, &x.chips[0].ranges)
    }

    #[test]
    fn full_line() {
        let x = q("보고서 내일 3시 @업무 #보고 #주간 !");
        assert_eq!(x.title, "보고서");
        assert_eq!(x.due, Due::parse("2026-12-04T15:00"));
        assert_eq!(x.list, Some(ListPick::Existing("L1".into())));
        assert_eq!(x.tags, ["보고", "주간"]);
        assert!(x.star);
        // Its start is enough; a near miss is a new list, not a typo.
        assert_eq!(q("우유 @장").list, Some(ListPick::Existing("L2".into())));
        assert_eq!(q("우유 @업부").list, Some(ListPick::New("업부".into())));
        // 3시 alone: PM, and the other reading is offered.
        assert!(x.ambiguous);
        assert_eq!(x.alts.first().copied(), Due::parse("2026-12-04T03:00"));
    }

    #[test]
    fn stars_quotes_and_hours() {
        for (line, title, star) in [
            ("드디어 끝! 정리", "드디어 끝! 정리", false),
            ("! 급한 일", "급한 일", true),
            ("\"3월 보고서 #초안\" 쓰기", "3월 보고서 #초안 쓰기", false),
        ] {
            let x = q(line);
            assert_eq!((x.title.as_str(), x.star), (title, star));
            assert!(x.due.is_none() && x.tags.is_empty());
        }
        // 1–6 o'clock alone is the afternoon; 9 o'clock the nearest ahead.
        for (line, want) in [
            ("전화 5시", "2026-12-03T17:00"),
            ("전화 9시", "2026-12-03T21:00"),
            ("전화 오전 9시", "2026-12-04T09:00"),
        ] {
            assert_eq!(q(line).due, Due::parse(want), "{line}");
        }
    }

    #[test]
    fn default_due_and_giving_back() {
        let x = read("우유", Some("2026-12-03"), &[]);
        assert_eq!(x.due, Due::parse("2026-12-03"));
        assert_eq!(x.chips[0].kind, ChipKind::DefaultDue);
        // The × of the date chip: the words go back to the title.
        let line = "금요일 회의록 정리";
        assert_eq!(q(line).title, "회의록 정리");
        let y = without_chip(line);
        assert_eq!((y.title.as_str(), y.due), (line, None));
        // A doubled star is one chip given back whole.
        assert!(!without_chip("보고서 ! !").star);
    }
}
