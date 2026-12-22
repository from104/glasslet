//! Hashes the Google APIs speak: Drive reports each file's MD5
//! (`md5Checksum`), so a sync compares contents by it (RFC 1321).

use glasslet_num::{to_f64, to_int};
use std::fmt::Write as _;
const S: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

/// MD5 of `data` (identity only: never for security).
#[must_use]
pub fn md5(data: &[u8]) -> [u8; 16] {
    let table: [u32; 64] =
        std::array::from_fn(|i| to_int::<u32>((to_f64(i) + 1.0).sin().abs() * 4_294_967_296.0));
    let mut state = [0x6745_2301_u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_le_bytes());
    for chunk in msg.chunks(64) {
        state = md5_chunk(state, chunk, &table);
    }
    let mut out = [0u8; 16];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

/// The 64 steps over one 64-byte chunk.
fn md5_chunk(state: [u32; 4], chunk: &[u8], table: &[u32; 64]) -> [u32; 4] {
    let words: [u32; 16] = std::array::from_fn(|i| {
        u32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().expect("4 bytes"))
    });
    let [a0, b0, c0, d0] = state;
    let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
    for step in 0..64 {
        let (mix, word) = match step / 16 {
            0 => ((b & c) | (!b & d), step),
            1 => ((d & b) | (!d & c), (5 * step + 1) % 16),
            2 => (b ^ c ^ d, (3 * step + 5) % 16),
            _ => (c ^ (b | !d), (7 * step) % 16),
        };
        let mix = mix
            .wrapping_add(a)
            .wrapping_add(table[step])
            .wrapping_add(words[word]);
        a = d;
        d = c;
        c = b;
        b = b.wrapping_add(mix.rotate_left(S[step]));
    }
    [
        a0.wrapping_add(a),
        b0.wrapping_add(b),
        c0.wrapping_add(c),
        d0.wrapping_add(d),
    ]
}

/// Lower-case hex, as Drive writes `md5Checksum`.
#[must_use]
pub fn hex(data: &[u8]) -> String {
    data.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// `md5Checksum`-style hex MD5 of `data`.
#[must_use]
pub fn md5_hex(data: &[u8]) -> String {
    hex(&md5(data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_known_values() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(b"The quick brown fox jumps over the lazy dog"),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
        assert_eq!(md5_hex(&[b'a'; 1000]), "cabe45dcc9ae5b66ba86600cca6b8ba8");
        assert_eq!(md5_hex("한글 메모".as_bytes()).len(), 32);
    }
}
