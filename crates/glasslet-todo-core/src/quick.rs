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
            match chips.iter_mut().find(|c| c.kind == kind) {
                Some(c) => c.ranges.push(r.clone()),
                None => {
                    tags.push(tag.to_string());
                    chips.push(Chip {
                        kind,
                        ranges: vec![r.clone()],
                    });
                }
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

    fn d(s: &str) -> Date {
        Date::parse(s).unwrap()
    }
    fn now() -> Civil {
        Civil {
            date: d("2026-12-03"),
            h: 10,
            m: 0,
        }
    }
    fn lists() -> Vec<(String, String)> {
        vec![
            ("tasks".into(), "할일".into()),
            ("L1".into(), "업무".into()),
            ("L2".into(), "장보기".into()),
        ]
    }
    fn q(s: &str) -> Quick {
        parse(s, now(), &lists(), None, &[])
    }

    #[test]
    fn a_doubled_star_or_tag_is_one_chip_given_back_whole() {
        let x = q("보고서 ! ! #업무 #업무");
        assert_eq!(
            x.chips.iter().filter(|c| c.kind == ChipKind::Star).count(),
            1
        );
        assert_eq!(
            x.chips
                .iter()
                .filter(|c| matches!(c.kind, ChipKind::Tag(_)))
                .count(),
            1
        );
        assert_eq!(x.tags, vec!["업무"]);
        let star = x
            .chips
            .iter()
            .find(|c| c.kind == ChipKind::Star)
            .unwrap()
            .ranges
            .clone();
        let y = parse("보고서 ! ! #업무 #업무", now(), &lists(), None, &star);
        assert!(!y.star);
    }

    #[test]
    fn full_line() {
        let x = q("보고서 내일 3시 @업무 #보고 #주간 !");
        assert_eq!(x.title, "보고서");
        assert_eq!(x.due, Some(Due::at(d("2026-12-04"), 15, 0)));
        assert_eq!(x.list, Some(ListPick::Existing("L1".into())));
        assert_eq!(x.tags, vec!["보고", "주간"]);
        assert!(x.star);
        // 3시 alone: PM, and the other reading is offered.
        assert!(x.ambiguous);
        assert_eq!(x.alts.first(), Some(&Due::at(d("2026-12-04"), 3, 0)));
        // Chips point at their words.
        let line = "보고서 내일 3시 @업무 #보고 #주간 !";
        for c in &x.chips {
            for r in &c.ranges {
                assert!(!line[r.clone()].trim().is_empty());
            }
        }
        let list_chip = x
            .chips
            .iter()
            .find(|c| matches!(c.kind, ChipKind::List(_)))
            .unwrap();
        assert_eq!(&line[list_chip.ranges[0].clone()], "@업무");
    }

    #[test]
    fn lists_by_start_and_initials() {
        assert_eq!(q("우유 @ㅈㅂ").list, Some(ListPick::Existing("L2".into())));
        assert_eq!(q("우유 @ㅇㅁ").list, Some(ListPick::Existing("L1".into())));
        assert_eq!(q("우유 @장").list, Some(ListPick::Existing("L2".into())));
        assert_eq!(q("우유 @집안일").list, Some(ListPick::New("집안일".into())));
        // A near miss is still a new list, not a typo of 업무.
        assert_eq!(q("x @업부").list, Some(ListPick::New("업부".into())));
    }

    #[test]
    fn stars_quotes_and_hours() {
        let x = q("끝!");
        assert_eq!(x.title, "끝!");
        assert!(!x.star);
        let x = q("드디어 끝! 정리");
        assert_eq!(x.title, "드디어 끝! 정리");
        assert!(!x.star);
        let x = q("! 급한 일");
        assert!(x.star);
        assert_eq!(x.title, "급한 일");
        let x = q("\"3월 보고서 #초안\" 쓰기");
        assert_eq!(x.title, "3월 보고서 #초안 쓰기");
        assert_eq!(x.due, None);
        assert!(x.tags.is_empty());
        // 1–6 o'clock alone is the afternoon; 9 o'clock the nearest ahead.
        assert_eq!(q("전화 5시").due, Some(Due::at(d("2026-12-03"), 17, 0)));
        assert_eq!(q("전화 9시").due, Some(Due::at(d("2026-12-03"), 21, 0)));
        assert_eq!(q("전화 오전 9시").due, Some(Due::at(d("2026-12-04"), 9, 0)));
    }

    #[test]
    fn default_due_and_giving_back() {
        let x = parse("우유", now(), &lists(), Some(d("2026-12-03")), &[]);
        assert_eq!(x.due, Some(Due::day(d("2026-12-03"))));
        assert_eq!(x.chips[0].kind, ChipKind::DefaultDue);
        // The × of the date chip: the words go back to the title.
        let line = "금요일 회의록 정리";
        let x = q(line);
        let r = x
            .chips
            .iter()
            .find(|c| c.kind == ChipKind::Due)
            .unwrap()
            .ranges
            .clone();
        assert_eq!(x.title, "회의록 정리");
        let y = parse(line, now(), &lists(), None, &r);
        assert_eq!(y.title, line);
        assert_eq!(y.due, None);
    }
}
