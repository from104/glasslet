//! Instant search (MEMO-DESIGN §5): part of the text, then Hangul initial
//! consonants (ㄱㅎ → 기현), then a small typo allowance. Everything is in
//! memory: each memo is prepared once when its text changes ([`Prepared`]),
//! so a query over a thousand memos stays within a frame.

use glasslet_num::to_int;
use std::collections::HashSet;
use std::ops::Range;

/// The initial consonants of Hangul syllables, in Unicode order.
const CHO: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

/// A syllable's initial consonant (가 → ㄱ), else None.
#[must_use]
pub fn initial(c: char) -> Option<char> {
    let n = c as u32;
    (0xAC00..=0xD7A3)
        .contains(&n)
        .then(|| CHO[((n - 0xAC00) / 588) as usize])
}

/// Hangul syllables as their letters (기 → ㄱ ㅣ, 현 → ㅎ ㅕ ㄴ), the rest
/// as they are: typos are counted in letters, so two-syllable Korean words
/// get the same allowance as English ones of their length.
fn jamo(word: &str) -> Vec<char> {
    const JUNG: [char; 21] = [
        'ㅏ', 'ㅐ', 'ㅑ', 'ㅒ', 'ㅓ', 'ㅔ', 'ㅕ', 'ㅖ', 'ㅗ', 'ㅘ', 'ㅙ', 'ㅚ', 'ㅛ', 'ㅜ', 'ㅝ',
        'ㅞ', 'ㅟ', 'ㅠ', 'ㅡ', 'ㅢ', 'ㅣ',
    ];
    const JONG: [char; 28] = [
        '\0', 'ㄱ', 'ㄲ', 'ㄳ', 'ㄴ', 'ㄵ', 'ㄶ', 'ㄷ', 'ㄹ', 'ㄺ', 'ㄻ', 'ㄼ', 'ㄽ', 'ㄾ', 'ㄿ',
        'ㅀ', 'ㅁ', 'ㅂ', 'ㅄ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    let mut out = Vec::with_capacity(word.len());
    for c in word.chars() {
        let n = c as u32;
        if (0xAC00..=0xD7A3).contains(&n) {
            let k = n - 0xAC00;
            out.push(CHO[(k / 588) as usize]);
            out.push(JUNG[((k % 588) / 28) as usize]);
            if !k.is_multiple_of(28) {
                out.push(JONG[(k % 28) as usize]);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn is_cho(c: char) -> bool {
    CHO.contains(&c)
}

fn lower(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

/// How a memo matched: the score and the byte ranges in the text to light up.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub score: i32,
    pub ranges: Vec<Range<usize>>,
}

/// A memo's text made ready for searching: lowercased, and with every
/// syllable as its initial consonant. Both keep the byte offsets of the
/// text when no letter changes length when lowercased (nearly always; a
/// text where one does is searched as a copy, its marks then dropped).
pub struct Prepared {
    lower: String,
    cho: String,
    /// Offsets match the original text.
    aligned: bool,
    /// Each different word once (lowercase, Hangul as letters), with where
    /// it first is.
    words: Vec<(Range<usize>, Vec<char>)>,
}

impl Prepared {
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut lower_s = String::with_capacity(text.len());
        let mut cho = String::with_capacity(text.len());
        let mut aligned = true;
        for c in text.chars() {
            let l = lower(c);
            aligned &= l.len_utf8() == c.len_utf8();
            lower_s.push(l);
            // Syllables and jamo are both three bytes in UTF-8.
            cho.push(initial(l).unwrap_or(l));
        }
        let mut words = Vec::new();
        let mut seen = HashSet::new();
        let mut start = None;
        for (i, c) in lower_s
            .char_indices()
            .chain(std::iter::once((lower_s.len(), ' ')))
        {
            if c.is_alphanumeric() {
                start.get_or_insert(i);
            } else if let Some(s) = start.take()
                && seen.insert(&lower_s[s..i])
            {
                words.push((s..i, jamo(&lower_s[s..i])));
            }
        }
        Prepared {
            aligned,
            lower: lower_s,
            cho,
            words,
        }
    }
}

/// Edit distance, giving up (None) above `max`. `row` is scratch space.
fn distance(a: &[char], b: &[char], max: usize, row: &mut Vec<usize>) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    row.clear();
    row.extend(0..=b.len());
    for (i, &ca) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        let mut best = row[0];
        for (j, &cb) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (diag + usize::from(ca != cb)).min(up + 1).min(row[j] + 1);
            diag = up;
            best = best.min(row[j + 1]);
        }
        if best > max {
            return None;
        }
    }
    (row[b.len()] <= max).then_some(row[b.len()])
}

/// How many typos a query word of `n` characters may have: none up to
/// three (short words would match everything), one up to six, then two.
fn typos_allowed(n: usize) -> usize {
    match n {
        0..=3 => 0,
        4..=6 => 1,
        _ => 2,
    }
}

/// Where the (lowercase) query word occurs: plain letters must be equal,
/// a bare consonant matches any syllable starting with it.
fn occurrences(p: &Prepared, q: &str) -> Vec<Range<usize>> {
    if !q.chars().any(is_cho) {
        return p
            .lower
            .match_indices(q)
            .map(|(i, m)| i..i + m.len())
            .collect();
    }
    let q_cho: String = q.chars().map(|c| initial(c).unwrap_or(c)).collect();
    p.cho
        .match_indices(&q_cho)
        .map(|(i, m)| i..i + m.len())
        .filter(|r| {
            q.chars()
                .zip(p.lower[r.clone()].chars())
                .all(|(qc, tc)| qc == tc || (is_cho(qc) && initial(tc) == Some(qc)))
        })
        .collect()
}

/// Match `query` against a prepared memo. Empty query: None (show every
/// memo unmarked). Several words must all match, anywhere.
pub fn find_prepared(p: &Prepared, query: &str) -> Option<Found> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|w| w.chars().map(lower).collect())
        .collect();
    if words.is_empty() {
        return None;
    }
    let mut score = 0;
    let mut ranges = Vec::new();
    let mut row = Vec::new();
    for q in &words {
        let exact = occurrences(p, q);
        if !exact.is_empty() {
            // Plain letters beat consonant shortcuts.
            score +=
                if q.chars().any(is_cho) { 60 } else { 100 } + to_int::<i32>(exact.len().min(10));
            ranges.extend(exact);
            continue;
        }
        let qc: Vec<char> = jamo(q);
        let max = typos_allowed(qc.len());
        if max == 0 {
            return None;
        }
        // Each word of the text.
        let mut best: Option<(usize, Range<usize>)> = None;
        for (r, w) in &p.words {
            if w.len() + max < qc.len() {
                continue;
            }
            let whole = distance(&qc, w, max, &mut row);
            // Or a part of it as long as the query (a word half typed, a
            // name inside a longer word: 기헌 in 서기현).
            let start = if w.len() > qc.len() {
                (0..=w.len() - qc.len())
                    .filter_map(|k| distance(&qc, &w[k..k + qc.len()], max, &mut row))
                    .min()
            } else {
                None
            };
            if let Some(d) = whole.into_iter().chain(start).min()
                && best.as_ref().is_none_or(|b| d < b.0)
            {
                best = Some((d, r.clone()));
                if d == 1 {
                    break;
                }
            }
        }
        let (d, r) = best?;
        score += 30 - 10 * to_int::<i32>(d);
        ranges.push(r);
    }
    if !p.aligned {
        ranges.clear();
    }
    ranges.sort_by_key(|r| r.start);
    Some(Found { score, ranges })
}

/// [`find_prepared`] for a text not prepared yet.
#[must_use]
pub fn find(text: &str, query: &str) -> Option<Found> {
    find_prepared(&Prepared::new(text), query)
}

/// The memos that match, best first, then as they were (newest first).
pub fn rank<'a>(memos: impl Iterator<Item = &'a Prepared>, query: &str) -> Vec<(usize, Found)> {
    let mut hits: Vec<(usize, Found)> = memos
        .enumerate()
        .filter_map(|(i, p)| find_prepared(p, query).map(|f| (i, f)))
        .collect();
    hits.sort_by(|a, b| b.1.score.cmp(&a.1.score).then(a.0.cmp(&b.0)));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks<'a>(text: &'a str, q: &str) -> Vec<&'a str> {
        find(text, q)
            .map(|f| f.ranges.into_iter().map(|r| &text[r]).collect())
            .unwrap_or_default()
    }

    #[test]
    fn plain_and_case() {
        assert_eq!(
            marks("Meeting at Noon, meeting", "MEET"),
            vec!["Meet", "meet"]
        );
        assert_eq!(find("abc", ""), None);
        assert_eq!(find("abc", "xy"), None);
    }

    #[test]
    fn initial_consonants() {
        assert_eq!(initial('기'), Some('ㄱ'));
        assert_eq!(initial('a'), None);
        assert_eq!(marks("서기현 소장", "ㄱㅎ"), vec!["기현"]);
        assert_eq!(marks("서기현", "기ㅎ"), vec!["기현"]);
        assert!(find("서기현", "ㅎㄱ").is_none());
        assert!(find("서고현", "기ㅎ").is_none());
    }

    #[test]
    fn typos() {
        assert_eq!(marks("the meeting notes", "meetng"), vec!["meeting"]);
        assert_eq!(marks("the meeting notes", "metting"), vec!["meeting"]);
        // Partly typed, with a slip: the word's start.
        assert_eq!(marks("calendar sync", "calwn"), vec!["calendar"]);
        // Korean, counted in letters: 보거서 → 보고서, 기헌 → 기현.
        assert_eq!(marks("주간 보고서 초안", "보거서"), vec!["보고서"]);
        assert_eq!(marks("서기현 소장", "기헌"), vec!["서기현"]);
        assert!(find("장보기", "사과나무").is_none());
        // Short words get no allowance.
        assert!(find("cat", "cot").is_none());
    }

    #[test]
    fn all_words_must_match() {
        assert_eq!(marks("우유 사기, 빵 사기", "우유 빵"), vec!["우유", "빵"]);
        assert!(find("우유 사기", "우유 치즈").is_none());
    }

    #[test]
    fn ranking() {
        let texts: Vec<Prepared> = ["meetng typo", "meeting exact", "nothing"]
            .iter()
            .map(|t| Prepared::new(t))
            .collect();
        let r = rank(texts.iter(), "meeting");
        assert_eq!(r.iter().map(|h| h.0).collect::<Vec<_>>(), vec![1, 0]);
    }

    #[test]
    fn letters_that_grow_when_lowercased() {
        // 'İ' (2 bytes) lowercases to 'i' + a combining dot; still found.
        assert!(find("İstanbul", "stan").is_some());
    }

    #[test]
    fn thousand_memos_are_instant() {
        let body = "회의 메모 오늘 할 일 정리하고 내일 보고서를 쓴다. Lorem ipsum dolor sit amet. "
            .repeat(40);
        let texts: Vec<Prepared> = (0..1000)
            .map(|i| Prepared::new(&format!("메모 {i}\n{body}")))
            .collect();
        for q in ["보고서", "ㅂㄱㅅ", "qwertz", "zz"] {
            let t = std::time::Instant::now();
            let _ = rank(texts.iter(), q);
            let ms = t.elapsed().as_millis();
            // Debug builds are some ten times slower than release.
            let limit = if cfg!(debug_assertions) { 400 } else { 16 };
            assert!(ms < limit, "{q}: {ms} ms");
        }
    }
}
