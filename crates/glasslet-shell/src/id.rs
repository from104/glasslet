//! Ids shared by the Suite's apps (DAY-TODO-CONTRACT §2).
//!
//! - [`new`]: a ULID-like id, 26 Crockford base32 characters: 48 bits of
//!   milliseconds then 80 bits of noise, so ids sort by creation time.
//! - [`split`]: `<id>@<occurrence>` → the id and the occurrence (the last `@`,
//!   and only when its right side reads as a date or a date-time; imported
//!   UIDs such as `x@google.com` stay whole).
//! - [`split_ack_key`]: an ack key `source:<id>@<occ>#-10m@<at>` → its parts.

use glasslet_num::to_int;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

static SEQ: AtomicU64 = AtomicU64::new(0);

/// 64 bits of noise: the std hasher's per-process random keys over the time
/// and a counter (not for secrets; ids only need to differ).
fn noise() -> u64 {
    let mut h = RandomState::new().build_hasher();
    h.write_u64(SEQ.fetch_add(1, Ordering::Relaxed));
    h.write_i64(crate::time::now_ms());
    h.write_u32(std::process::id());
    if let Ok(d) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        h.write_u32(d.subsec_nanos());
    }
    h.finish()
}

/// A new id for `ms` (milliseconds since 1970).
#[must_use]
pub fn new_at(ms: i64) -> String {
    let t = to_int::<u128>(ms.max(0)) & ((1u128 << 48) - 1);
    let r = (u128::from(noise()) << 16) | u128::from(to_int::<u16>(noise() & 0xffff));
    let v = (t << 80) | (r & ((1u128 << 80) - 1));
    let mut out = [0u8; 26];
    for (i, c) in out.iter_mut().enumerate() {
        let shift = 125 - 5 * to_int::<u32>(i);
        *c = CROCKFORD[((v >> shift) & 31) as usize];
    }
    String::from_utf8(out.to_vec()).unwrap_or_default()
}

/// A new id for now.
#[must_use]
pub fn new() -> String {
    new_at(crate::time::now_ms())
}

/// True when `s` reads as an occurrence: `YYYY-MM-DD` or
/// `YYYY-MM-DDTHH:MM[:SS]`.
pub fn is_occurrence(s: &str) -> bool {
    let b = s.as_bytes();
    let date = |b: &[u8]| {
        b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    };
    let n = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<u32>().ok()).unwrap_or(99);
    let ranges_ok = || {
        (1..=12).contains(&n(5..7))
            && (1..=31).contains(&n(8..10))
            && (b.len() == 10
                || (n(11..13) <= 23 && n(14..16) <= 59 && (b.len() == 16 || n(17..19) <= 60)))
    };
    if !ranges_ok() {
        return false;
    }
    match b.len() {
        10 => date(b),
        16 | 19 => {
            date(&b[..10])
                && b[10] == b'T'
                && b[13] == b':'
                && b[11..13].iter().chain(&b[14..16]).all(u8::is_ascii_digit)
                && (b.len() == 16 || (b[16] == b':' && b[17..19].iter().all(u8::is_ascii_digit)))
        }
        _ => false,
    }
}

/// `<id>@<occurrence>` → (id, occurrence). Without an occurrence the whole
/// text is the id.
#[must_use]
pub fn split(s: &str) -> (&str, Option<&str>) {
    match s.rsplit_once('@') {
        Some((id, occ)) if !id.is_empty() && is_occurrence(occ) => (id, Some(occ)),
        _ => (s, None),
    }
}

/// An ack key `source:<item id>@<at>` where the item id is
/// `<id>@<occ>#<offset>` → (source, id, occurrence, offset). The trailing
/// `@<at>` goes first, then `#…`, then [`split`] (CONTRACT §10.3).
#[must_use]
pub fn split_ack_key(key: &str) -> Option<(&str, &str, Option<&str>, Option<&str>)> {
    let (source, rest) = key.split_once(':')?;
    let (item, _at) = rest.rsplit_once('@')?;
    let (base, offset) = match item.rsplit_once('#') {
        Some((b, o)) => (b, Some(o)),
        None => (item, None),
    };
    let (id, occ) = split(base);
    Some((source, id, occ, offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_26_and_sort_by_time() {
        let a = new_at(1_000);
        let b = new_at(2_000);
        assert_eq!(a.len(), 26);
        assert!(a < b);
        assert_ne!(new_at(5), new_at(5));
        assert!(a.bytes().all(|c| CROCKFORD.contains(&c)));
    }

    #[test]
    fn split_rules() {
        assert_eq!(
            split("abc@2026-12-24T14:00"),
            ("abc", Some("2026-12-24T14:00"))
        );
        assert_eq!(split("abc@2026-12-24"), ("abc", Some("2026-12-24")));
        assert_eq!(split("x@google.com"), ("x@google.com", None));
        assert_eq!(
            split("x@google.com@2026-12-24"),
            ("x@google.com", Some("2026-12-24"))
        );
        assert_eq!(split("plain"), ("plain", None));
        assert_eq!(split("@2026-12-24"), ("@2026-12-24", None));
        assert_eq!(split("x@9999-99-99T99:99"), ("x@9999-99-99T99:99", None));
    }

    #[test]
    fn ack_keys() {
        let k = "day:abc@2026-12-24T14:00#-10m@2026-12-24T13:50:00+09:00";
        assert_eq!(
            split_ack_key(k),
            Some(("day", "abc", Some("2026-12-24T14:00"), Some("-10m")))
        );
        let k = "todo:01JX@2026-12-24T09:00:00+09:00";
        assert_eq!(split_ack_key(k), Some(("todo", "01JX", None, None)));
    }
}
