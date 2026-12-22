//! Hand order as fractional keys (TODO-DESIGN §6): strings of `a`–`z` that
//! sort as they read. Moving a task changes only its key; a key longer
//! than [`MAX_LEN`] makes the next write number the whole list again.
//!
//! A valid key is non-empty, all `a`–`z`, and never ends in `a`, so there
//! is always room before it.

use glasslet_num::to_int;
/// Longer keys make the list be numbered again.
pub const MAX_LEN: usize = 12;

const BASE: u8 = 26;

fn digit(c: u8) -> u8 {
    c - b'a'
}

fn ch(d: u8) -> char {
    char::from(b'a' + d)
}

#[must_use]
pub fn valid(k: &str) -> bool {
    !k.is_empty() && k.bytes().all(|c| c.is_ascii_lowercase()) && !k.ends_with('a')
}

/// A key strictly between `lo` and `hi` (`None` = the ends). Both must be
/// valid (or empty for `lo`) and `lo < hi`.
pub fn between(lo: Option<&str>, hi: Option<&str>) -> String {
    mid(lo.unwrap_or("").as_bytes(), hi.map(str::as_bytes))
}

fn mid(a: &[u8], b: Option<&[u8]>) -> String {
    if let Some(b) = b {
        // The common prefix (a missing digit of `a` is 0).
        let mut n = 0;
        while n < b.len() && a.get(n).copied().unwrap_or(b'a') == b[n] {
            n += 1;
        }
        if n > 0 {
            let head: String = b[..n].iter().map(|&c| char::from(c)).collect();
            return head + &mid(a.get(n..).unwrap_or(&[]), Some(&b[n..]));
        }
    }
    let da = a.first().map_or(0, |&c| digit(c));
    let db = b.map_or(BASE, |b| b.first().map_or(BASE, |&c| digit(c)));
    if db - da > 1 {
        return ch((da + db).div_ceil(2)).to_string();
    }
    match b {
        Some(b) if b.len() > 1 => char::from(b[0]).to_string(),
        _ => format!("{}{}", ch(da), mid(a.get(1..).unwrap_or(&[]), None)),
    }
}

/// `n` keys spread evenly, as short as they can be.
#[must_use]
pub fn spread(n: usize) -> Vec<String> {
    let mut w = 1u32;
    while u128::from(BASE).pow(w) <= (n as u128 + 1) * 2 {
        w += 1;
    }
    let span = u128::from(BASE).pow(w);
    (0..n)
        .map(|i| {
            let mut v = span * (i as u128 + 1) / (n as u128 + 1);
            let mut digits = vec![0u8; w as usize];
            for d in digits.iter_mut().rev() {
                *d = to_int::<u8>(v % u128::from(BASE));
                v /= u128::from(BASE);
            }
            while digits.last() == Some(&0) {
                digits.pop();
            }
            digits.into_iter().map(ch).collect()
        })
        .collect()
}

/// Keys that need numbering again: invalid, too long, or the same twice.
pub fn needs_renumber<'a>(keys: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::HashSet::new();
    for k in keys {
        if !valid(k) || k.len() > MAX_LEN || !seen.insert(k) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_between() {
        let mut keys = vec![between(None, None)];
        // Always at the top, in the middle, and at the bottom.
        for i in 0..200 {
            let p = [0, keys.len() / 2, keys.len()][i % 3];
            let before = p.checked_sub(1).map(|p| keys[p].as_str());
            let k = between(before, keys.get(p).map(String::as_str));
            assert!(valid(&k), "{k}");
            keys.insert(p, k);
            assert!(keys.is_sorted_by(|a, b| a < b), "{keys:?}");
        }
    }

    #[test]
    fn spread_and_renumber() {
        for n in [0, 1, 25, 26, 5000] {
            let k = spread(n);
            assert_eq!(k.len(), n);
            assert!(k.iter().all(|x| valid(x) && x.len() <= 4));
            assert!(k.is_sorted_by(|a, b| a < b));
        }
        // Doubled, not valid, too long.
        for bad in [&["h", "h"][..], &["ha"], &["abcdefghijklmn"]] {
            assert!(needs_renumber(bad.iter().copied()), "{bad:?}");
        }
        assert!(!needs_renumber(["b", "h", "hn"].into_iter()));
    }
}
