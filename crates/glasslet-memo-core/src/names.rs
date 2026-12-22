//! File names from memo titles (MEMO-DESIGN §4).

use glasslet_num::to_int;
/// The title of a memo: its first line with text, without md heading marks,
/// list marks or a checkbox.
pub fn title_of(text: &str) -> String {
    // A locked memo: the title line it shows.
    if crate::lock::is_locked(text) {
        return crate::lock::title(text);
    }
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let line = line.trim_start_matches('#').trim_start();
    let line = strip_list_mark(line);
    // Emphasis around the whole title (**bold**, `code`) is not part of it.
    line.trim()
        .trim_matches(['*', '_', '`', '~'])
        .trim()
        .to_string()
}

fn strip_list_mark(line: &str) -> &str {
    let rest = line
        .strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| line.strip_prefix("+ "))
        .or_else(|| line.strip_prefix("> "))
        .unwrap_or(line);
    rest.strip_prefix("[ ] ")
        .or_else(|| rest.strip_prefix("[x] "))
        .or_else(|| rest.strip_prefix("[X] "))
        .unwrap_or(rest)
}

/// A new memo's file stem: an id, not its title (기현님 2026-11-29: memos
/// have no names; "Save as" makes a named copy). Local time to the second,
/// then four letters so two memos made in one second differ:
/// `20261129-203614-k3x9`. Sorts by when it was made.
pub fn new_id(now_ms: i64, salt: u64) -> String {
    let t = glasslet_shell::time::datetime(now_ms);
    // "YYYY-MM-DD HH:MM:SS.mmm" → "YYYYMMDD-HHMMSS"
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    let stamp = format!("{}-{}", &digits[..8], &digits[8..14]);
    let mut x = salt
        ^ to_int::<u64>(now_ms).rotate_left(17)
        ^ u64::from(std::process::id()).rotate_left(41);
    let mut tail = String::new();
    for _ in 0..4 {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        tail.push(b"0123456789abcdefghjkmnpqrstvwxyz"[(x >> 59) as usize] as char);
    }
    format!("{stamp}-{tail}")
}

/// Longest file stem, in characters (paths stay well under Windows' 260).
pub const MAX_STEM: usize = 60;

/// A file stem from a title: characters Windows forbids (`\/:*?"<>|` and
/// control characters) become spaces, runs of spaces become one, and the
/// stem never ends in a dot or a space (Windows drops those) nor starts
/// with a dot (a hidden file). An empty result is `fallback`.
#[must_use]
pub fn stem_from_title(title: &str, fallback: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        let c = if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            || c.is_control()
        {
            ' '
        } else {
            c
        };
        if c == ' ' && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        out.push(c);
    }
    let mut stem: String = out.chars().take(MAX_STEM).collect();
    while stem.ends_with([' ', '.']) {
        stem.pop();
    }
    let stem = stem.trim_start_matches('.').trim_start().to_string();
    // Names Windows keeps for devices.
    // Windows refuses a device name before the first dot too (CON.txt).
    let upper = stem
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_uppercase();
    let reserved = matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper.chars().count() == 4
        && upper
            .chars()
            .nth(3)
            .is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c)));
    if stem.is_empty() {
        fallback.to_string()
    } else if reserved {
        // After the device name itself: "CON.txt" → "CON_.txt".
        let cut = stem.find('.').unwrap_or(stem.len());
        format!("{}_{}", &stem[..cut], &stem[cut..])
    } else {
        stem
    }
}

/// `stem.md`, or `stem (2).md`, `stem (3).md`, … : the first that `taken`
/// does not hold. Names compare without case (Windows, macOS).
pub fn unique_name(stem: &str, ext: &str, taken: impl Fn(&str) -> bool) -> String {
    let first = format!("{stem}{ext}");
    if !taken(&first) {
        return first;
    }
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|n| !taken(n))
        .unwrap_or(first)
}

/// The stem without a ` (n)` that [`unique_name`] added.
#[must_use]
pub fn base_stem(stem: &str) -> &str {
    if let Some(open) = stem.rfind(" (")
        && stem.ends_with(')')
        && stem[open + 2..stem.len() - 1]
            .chars()
            .all(|c| c.is_ascii_digit())
        && stem.len() > open + 3
    {
        return &stem[..open];
    }
    stem
}

/// A sync client's conflict copy: Syncthing `x.sync-conflict-….md`,
/// Dropbox `x (… conflicted copy …).md`, `OneDrive` `x-PCNAME.md` cannot be
/// told apart from a name, so only the first two and a plain `(conflict)`.
#[must_use]
pub fn is_conflict_copy(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains(".sync-conflict-") || n.contains("conflicted copy") || n.contains("(conflict")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(title_of("\n\n# 회의 메모\n본문"), "회의 메모");
        assert_eq!(title_of("- [ ] 장보기\n"), "장보기");
        assert_eq!(title_of(""), "");
        assert_eq!(title_of("**굵은 제목** \n"), "굵은 제목");
        assert_eq!(title_of("a*b*c"), "a*b*c");
    }

    #[test]
    fn stems() {
        assert_eq!(stem_from_title("a/b:c*d?", "x"), "a b c d");
        assert_eq!(stem_from_title("  ...hidden. ", "x"), "hidden");
        assert_eq!(stem_from_title("???", "Untitled"), "Untitled");
        assert_eq!(stem_from_title("con", "x"), "con_");
        assert_eq!(stem_from_title("CON.txt", "x"), "CON_.txt");
        assert_eq!(stem_from_title("com1.backup", "x"), "com1_.backup");
        assert_eq!(stem_from_title("console", "x"), "console");
        assert_eq!(
            stem_from_title(&"가".repeat(100), "x").chars().count(),
            MAX_STEM
        );
    }

    #[test]
    fn ids() {
        let a = new_id(1_795_000_000_000, 1);
        assert_eq!(a.len(), "20261129-203614-k3x9".len());
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        assert_ne!(a, new_id(1_795_000_000_000, 2));
    }

    #[test]
    fn unique() {
        let taken = ["a.md", "a (2).md"];
        assert_eq!(unique_name("a", ".md", |n| taken.contains(&n)), "a (3).md");
        assert_eq!(unique_name("b", ".md", |n| taken.contains(&n)), "b.md");
        assert_eq!(base_stem("a (12)"), "a");
        assert_eq!(base_stem("a (x)"), "a (x)");
        assert_eq!(base_stem("(2)"), "(2)");
    }

    #[test]
    fn conflicts() {
        assert!(is_conflict_copy("a.sync-conflict-20261129-101010-ABC.md"));
        assert!(is_conflict_copy("a (Kim's conflicted copy 2026-11-29).md"));
        assert!(!is_conflict_copy("a.md"));
    }
}
