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
        let first = between(None, None);
        assert!(valid(&first));
        let mut keys = vec![first];
        // Always at the top, the bottom, and in the middle.
        for i in 0..200 {
            let k = match i % 3 {
                0 => between(None, Some(&keys[0])),
                1 => between(Some(keys.last().unwrap()), None),
                _ => {
                    let m = keys.len() / 2;
                    between(Some(&keys[m - 1]), Some(&keys[m]))
                }
            };
            assert!(valid(&k), "{k}");
            match i % 3 {
                0 => keys.insert(0, k),
                1 => keys.push(k),
                _ => keys.insert(keys.len() / 2, k),
            }
            let mut sorted = keys.clone();
            sorted.sort();
            assert_eq!(sorted, keys);
        }
        assert_eq!(between(Some("h"), Some("i")), "hn");
        assert_eq!(between(None, Some("b")), "an");
        assert_eq!(between(Some("z"), None), "zn");
    }

    #[test]
    fn spread_and_renumber() {
        for n in [0, 1, 2, 25, 26, 100, 5000] {
            let k = spread(n);
            assert_eq!(k.len(), n);
            assert!(k.iter().all(|x| valid(x) && x.len() <= 4));
            assert!(k.windows(2).all(|w| w[0] < w[1]));
        }
        assert!(needs_renumber(["h", "h"].into_iter()));
        assert!(needs_renumber(["ha"].into_iter()));
        assert!(needs_renumber(["abcdefghijklmn"].into_iter()));
        assert!(!needs_renumber(["b", "h", "hn"].into_iter()));
        // Many moves into the same gap grow a key past the limit.
        let (mut lo, hi) = ("h".to_string(), "i".to_string());
        let mut n = 0;
        while lo.len() <= MAX_LEN {
            lo = between(Some(&lo), Some(&hi));
            n += 1;
        }
        assert!(n > 12);
    }
}
