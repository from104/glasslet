//! Locked memos (docs/MEMO-LOCK-DESIGN.md): a locked memo is still a `.md`
//! file, a comment line and the base64 of a header and the encrypted body.
//! The header carries the memo key wrapped by the password and by the
//! recovery key, so every file opens on its own.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use chacha20poly1305::XChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use zeroize::Zeroize;

/// The first line of a locked memo.
pub use zeroize::Zeroizing;

pub const MARK: &str = "<!-- glasslet-lock v1: 잠긴 메모입니다. Glasslet Memo에서 여십시오. A locked memo: open it in Glasslet Memo. -->";
const MARK_START: &str = "<!-- glasslet-lock v";
const MAGIC: &[u8; 4] = b"GLK1";

const ID: usize = 16;
const SALT: usize = 16;
const NONCE: usize = 24;
const WRAPPED: usize = 32 + 16;
const KDF: usize = 12;
/// magic, key id, then for the password and for the recovery key: the
/// Argon2id costs, a salt, a nonce and the wrapped key.
const WRAPS: usize = 4 + ID + 2 * (KDF + SALT + NONCE + WRAPPED);
const HEAD: usize = WRAPS + NONCE;

/// Argon2id for the password (64 MiB, 3 passes) and for the random
/// recovery key, which needs little.
pub const PASSWORD_COST: (u32, u32, u32) = (65536, 3, 1);
pub const RECOVERY_COST: (u32, u32, u32) = (8192, 1, 1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockError {
    /// The password or recovery key does not open it.
    Wrong,
    /// Not a locked memo this version can read, or changed outside.
    Damaged,
    /// Locked with a key not open here (no password to try it with).
    NoKey,
    /// Nothing is open: ask for the password first.
    Closed,
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            LockError::Wrong => "the password does not open it",
            LockError::Damaged => "the locked memo is damaged",
            LockError::NoKey => "locked with another key",
            LockError::Closed => "the memo is locked",
        })
    }
}

impl std::error::Error for LockError {}

/// A locked memo's text: its first line is the lock mark.
pub fn is_locked(text: &str) -> bool {
    text.trim_start_matches('\u{feff}').starts_with(MARK_START)
}

fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("the system's random source");
    b
}

fn kdf(
    secret: &[u8],
    salt: &[u8],
    cost: (u32, u32, u32),
) -> Result<Zeroizing<[u8; 32]>, LockError> {
    let params = Params::new(cost.0, cost.1, cost.2, Some(32)).map_err(|_| LockError::Damaged)?;
    let mut out = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(secret, salt, out.as_mut())
        .map_err(|_| LockError::Damaged)?;
    Ok(out)
}

fn cipher(key: &[u8; 32]) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(&(*key).into())
}

fn seal(key: &[u8; 32], nonce: &[u8; NONCE], msg: &[u8], aad: &[u8]) -> Vec<u8> {
    cipher(key)
        .encrypt(&(*nonce).into(), Payload { msg, aad })
        .expect("XChaCha20-Poly1305 seals any length")
}

fn open(key: &[u8; 32], nonce: &[u8], msg: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    let nonce: [u8; NONCE] = nonce.try_into().ok()?;
    cipher(key)
        .decrypt(&nonce.into(), Payload { msg, aad })
        .ok()
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// One wrap of the memo key in a header.
struct Wrap<'a> {
    cost: (u32, u32, u32),
    salt: &'a [u8],
    nonce: &'a [u8],
    wrapped: &'a [u8],
}

/// The parts of a header: offsets into its bytes.
struct Head<'a> {
    bytes: &'a [u8],
}

impl<'a> Head<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, LockError> {
        if bytes.len() < HEAD + 16 || &bytes[..4] != MAGIC {
            return Err(LockError::Damaged);
        }
        Ok(Head { bytes })
    }
    fn id(&self) -> [u8; ID] {
        self.bytes[4..4 + ID].try_into().unwrap_or([0; ID])
    }
    /// 0 = the password's wrap, 1 = the recovery key's.
    fn wrap(&self, which: usize) -> Wrap<'a> {
        let at = 4 + ID + which * (KDF + SALT + NONCE + WRAPPED);
        let b = self.bytes;
        let cost = (u32_at(b, at), u32_at(b, at + 4), u32_at(b, at + 8));
        let s = at + KDF;
        let n = s + SALT;
        let w = n + NONCE;
        Wrap {
            cost,
            salt: &b[s..n],
            nonce: &b[n..w],
            wrapped: &b[w..w + WRAPPED],
        }
    }
    fn unwrap_with(&self, which: usize, secret: &[u8]) -> Result<Zeroizing<[u8; 32]>, LockError> {
        let Wrap {
            cost,
            salt,
            nonce,
            wrapped,
        } = self.wrap(which);
        // Costs far above what this app writes are a damaged (or hostile)
        // header, not a reason to take a gigabyte.
        if cost.0 > 1 << 20 || cost.1 > 16 || cost.2 > 8 {
            return Err(LockError::Damaged);
        }
        let kek = kdf(secret, salt, cost)?;
        let key = open(&kek, nonce, wrapped, &self.bytes[..4 + ID]).ok_or(LockError::Wrong)?;
        let mut k = Zeroizing::new([0u8; 32]);
        if key.len() != 32 {
            return Err(LockError::Damaged);
        }
        k.copy_from_slice(&key);
        let mut key = key;
        key.zeroize();
        Ok(k)
    }
}

/// The text of `bytes` opens with `key` (its tag, over the whole header).
fn body_opens(key: &[u8; 32], bytes: &[u8]) -> Result<(), LockError> {
    if bytes.len() < HEAD {
        return Err(LockError::Damaged);
    }
    let mut plain =
        open(key, &bytes[WRAPS..HEAD], &bytes[HEAD..], &bytes[..HEAD]).ok_or(LockError::Damaged)?;
    plain.zeroize();
    Ok(())
}

fn decode(text: &str) -> Result<Vec<u8>, LockError> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    if !first.starts_with(MARK_START) {
        return Err(LockError::Damaged);
    }
    // The title line (`# …`) is shown, not sealed.
    let body: String = lines
        .filter(|l| !l.trim_start().starts_with('#'))
        .flat_map(|l| l.trim().chars())
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|_| LockError::Damaged)
}

/// A locked memo's shown title: the `# …` line under the mark (memo files
/// are named by ids, so the title cannot come from the name).
pub fn title(text: &str) -> String {
    text.lines()
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .find_map(|l| l.trim_start().strip_prefix('#'))
        .map(|t| t.trim().to_string())
        .unwrap_or_default()
}

fn encode(bytes: &[u8], title: &str) -> String {
    let b = base64::engine::general_purpose::STANDARD.encode(bytes);
    let mut out = String::with_capacity(MARK.len() + title.len() + b.len() + b.len() / 76 + 6);
    out.push_str(MARK);
    out.push('\n');
    if !title.is_empty() {
        out.push_str("# ");
        out.push_str(title);
        out.push('\n');
    }
    for chunk in b.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
        out.push('\n');
    }
    out
}

/// A memo key that is open: the key and the header part that wraps it.
struct OpenKey {
    id: [u8; ID],
    key: Zeroizing<[u8; 32]>,
    wraps: Vec<u8>,
}

/// The keys open in this app (memory only). Opened by the password, which
/// it keeps to open memos locked with another key id (a second device's
/// first lock), or by the recovery key, which opens one key.
#[derive(Default)]
pub struct Vault {
    password: Option<Zeroizing<String>>,
    keys: Vec<OpenKey>,
    /// Opened by the recovery key (the forgotten password): a password
    /// change then needs no current one. Not the phone's own lock.
    by_recovery: bool,
    /// Write no `# title` line (setting `hideLockedTitles`).
    pub hide_titles: bool,
}

/// A first lock: the vault and the recovery key to show once.
pub struct NewLock {
    pub vault: Vault,
    pub recovery: String,
}

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// 20 random bytes as 32 Crockford base32 letters in groups of four.
fn recovery_text(b: &[u8; 20]) -> String {
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = String::new();
    for &byte in b {
        bits = (bits << 8) | u32::from(byte);
        n += 8;
        while n >= 5 {
            n -= 5;
            out.push(CROCKFORD[((bits >> n) & 31) as usize] as char);
        }
    }
    out.as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("-")
}

/// A typed recovery key back to its 20 bytes: case, "-" and spaces do not
/// count; O is 0 and I, L are 1 (Crockford).
fn recovery_bytes(s: &str) -> Option<Zeroizing<[u8; 20]>> {
    let mut bits = 0u32;
    let mut n = 0;
    let mut out = Zeroizing::new([0u8; 20]);
    let mut i = 0;
    for c in s.chars().filter(|c| !matches!(c, '-' | ' ')) {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let v = CROCKFORD.iter().position(|&x| x as char == c)? as u32;
        bits = (bits << 5) | v;
        n += 5;
        if n >= 8 {
            n -= 8;
            if i >= 20 {
                return None;
            }
            out[i] = (bits >> n) as u8;
            i += 1;
        }
    }
    (i == 20).then_some(out)
}

impl Vault {
    /// The first lock in a folder: a new memo key wrapped by `password` and
    /// by a new recovery key.
    pub fn create(password: &str) -> Result<NewLock, LockError> {
        Self::create_with(password, PASSWORD_COST)
    }

    pub(crate) fn create_with(password: &str, cost: (u32, u32, u32)) -> Result<NewLock, LockError> {
        let id: [u8; ID] = random();
        let key = Zeroizing::new(random::<32>());
        let rec = Zeroizing::new(random::<20>());
        let mut wraps = Vec::with_capacity(WRAPS);
        wraps.extend_from_slice(MAGIC);
        wraps.extend_from_slice(&id);
        let aad = wraps.clone();
        for (secret, cost) in [(password.as_bytes(), cost), (&rec[..], RECOVERY_COST)] {
            let salt: [u8; SALT] = random();
            let nonce: [u8; NONCE] = random();
            let kek = kdf(secret, &salt, cost)?;
            for v in [cost.0, cost.1, cost.2] {
                wraps.extend_from_slice(&v.to_le_bytes());
            }
            wraps.extend_from_slice(&salt);
            wraps.extend_from_slice(&nonce);
            wraps.extend_from_slice(&seal(&kek, &nonce, key.as_ref(), &aad));
        }
        let recovery = recovery_text(&rec);
        Ok(NewLock {
            vault: Vault {
                password: Some(Zeroizing::new(password.to_string())),
                keys: vec![OpenKey { id, key, wraps }],
                ..Vault::default()
            },
            recovery,
        })
    }

    /// Open with the password, checked against a locked memo's text.
    pub fn with_password(password: &str, locked: &str) -> Result<Vault, LockError> {
        let mut v = Vault {
            password: Some(Zeroizing::new(password.to_string())),
            ..Vault::default()
        };
        v.key_for(&decode(locked)?)?;
        Ok(v)
    }

    /// Open with the recovery key: the key of that memo only.
    pub fn with_recovery(recovery: &str, locked: &str) -> Result<Vault, LockError> {
        let rec = recovery_bytes(recovery).ok_or(LockError::Wrong)?;
        let bytes = decode(locked)?;
        let head = Head::parse(&bytes)?;
        let key = head.unwrap_with(1, rec.as_ref())?;
        body_opens(&key, &bytes)?;
        Ok(Vault {
            keys: vec![OpenKey {
                id: head.id(),
                key,
                wraps: bytes[..WRAPS].to_vec(),
            }],
            by_recovery: true,
            ..Vault::default()
        })
    }

    /// Opened with the password (not only by the recovery key or the
    /// phone's own lock).
    pub fn has_password(&self) -> bool {
        self.password.is_some()
    }

    /// Opened by the recovery key and not by the password since: a
    /// password change asks for no current one.
    pub fn by_recovery(&self) -> bool {
        self.by_recovery && self.password.is_none()
    }

    /// `password` unwraps an open key: the check before a password change.
    pub fn password_opens(&self, password: &str) -> bool {
        self.keys.iter().any(|k| {
            let mut b = k.wraps.clone();
            b.resize(HEAD + 16, 0);
            Head::parse(&b).is_ok_and(|h| {
                h.unwrap_with(0, password.as_bytes())
                    .is_ok_and(|x| x.as_ref() == k.key.as_ref())
            })
        })
    }

    /// A new password for every open key (its password wrap made again;
    /// the key and the recovery wrap stay). Memos take it when written
    /// again ([`crate::Store::reseal_all`]).
    pub fn change_password(&mut self, password: &str) -> Result<(), LockError> {
        self.change_password_with(password, PASSWORD_COST)
    }

    pub(crate) fn change_password_with(
        &mut self,
        password: &str,
        cost: (u32, u32, u32),
    ) -> Result<(), LockError> {
        if self.keys.is_empty() {
            return Err(LockError::Closed);
        }
        for k in &mut self.keys {
            let aad = k.wraps[..4 + ID].to_vec();
            let salt: [u8; SALT] = random();
            let nonce: [u8; NONCE] = random();
            let kek = kdf(password.as_bytes(), &salt, cost)?;
            let mut slot = Vec::with_capacity(KDF + SALT + NONCE + WRAPPED);
            for v in [cost.0, cost.1, cost.2] {
                slot.extend_from_slice(&v.to_le_bytes());
            }
            slot.extend_from_slice(&salt);
            slot.extend_from_slice(&nonce);
            slot.extend_from_slice(&seal(&kek, &nonce, k.key.as_ref(), &aad));
            k.wraps.splice(4 + ID..4 + ID + slot.len(), slot);
        }
        self.password = Some(Zeroizing::new(password.to_string()));
        Ok(())
    }

    /// This locked text is as a write now would make it: its key's wraps
    /// and the title line as set. False when its key is not open.
    pub fn is_current(&self, locked: &str) -> bool {
        let Ok(bytes) = decode(locked) else {
            return false;
        };
        let Ok(head) = Head::parse(&bytes) else {
            return false;
        };
        let id = head.id();
        let wraps_ok = self
            .keys
            .iter()
            .find(|k| k.id == id)
            .is_some_and(|k| k.wraps == bytes[..WRAPS]);
        // Hidden titles: no title line. Shown: one (a memo with no title
        // of its own is written again too; harmless).
        wraps_ok && (title(locked).is_empty() == self.hide_titles)
    }

    /// Whether this locked text's key is open here.
    pub fn opens(&self, locked: &str) -> bool {
        decode(locked)
            .ok()
            .and_then(|b| Head::parse(&b).ok().map(|h| h.id()))
            .is_some_and(|id| self.keys.iter().any(|k| k.id == id))
    }

    /// The open keys (id and key, no password) for the phone's own lock
    /// to keep (MEMO-LOCK-DESIGN §9.5).
    pub fn export_keys(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(self.keys.len() * (ID + 32)));
        for k in &self.keys {
            out.extend_from_slice(&k.id);
            out.extend_from_slice(k.key.as_ref());
        }
        out
    }

    /// Keys from [`Vault::export_keys`], each checked on a locked text with
    /// its id (which also gives its wraps). Keys with no such text are
    /// left out; none at all is `Wrong`.
    pub fn import_keys<'t>(
        bytes: &[u8],
        locked: impl IntoIterator<Item = &'t str>,
    ) -> Result<Vault, LockError> {
        let texts: Vec<Vec<u8>> = locked.into_iter().filter_map(|t| decode(t).ok()).collect();
        let mut v = Vault::default();
        let (pairs, _) = bytes.as_chunks::<{ ID + 32 }>();
        for c in pairs {
            let id: [u8; ID] = c[..ID].try_into().unwrap_or([0; ID]);
            let key = Zeroizing::new(<[u8; 32]>::try_from(&c[ID..]).unwrap_or([0; 32]));
            let Some(t) = texts.iter().find(|t| {
                Head::parse(t).is_ok_and(|h| h.id() == id) && body_opens(&key, t).is_ok()
            }) else {
                continue;
            };
            v.keys.push(OpenKey {
                id,
                key,
                wraps: t[..WRAPS].to_vec(),
            });
        }
        if v.keys.is_empty() {
            return Err(LockError::Wrong);
        }
        Ok(v)
    }

    /// Take `other`'s keys (and its password, the one typed last) beside
    /// the keys open already.
    pub fn absorb(&mut self, other: Vault) {
        for k in other.keys {
            if !self.keys.iter().any(|o| o.id == k.id) {
                self.keys.push(k);
            }
        }
        if other.password.is_some() {
            self.password = other.password;
        }
        self.by_recovery |= other.by_recovery;
    }

    pub fn is_open(&self) -> bool {
        !self.keys.is_empty()
    }

    /// The open key for these file bytes, opening it by the password when
    /// it is another key id.
    fn key_for(&mut self, bytes: &[u8]) -> Result<usize, LockError> {
        let head = Head::parse(bytes)?;
        let id = head.id();
        if let Some(i) = self.keys.iter().position(|k| k.id == id) {
            return Ok(i);
        }
        let Some(pw) = self.password.as_ref() else {
            return Err(LockError::NoKey);
        };
        let key = head.unwrap_with(0, pw.as_bytes())?;
        // The text opens too: that also checks the whole header (its AAD),
        // so a changed wrap is never kept and copied into new locks.
        body_opens(&key, bytes)?;
        self.keys.push(OpenKey {
            id,
            key,
            wraps: bytes[..WRAPS].to_vec(),
        });
        Ok(self.keys.len() - 1)
    }

    /// A locked memo's text.
    pub fn decrypt(&mut self, locked: &str) -> Result<String, LockError> {
        let bytes = decode(locked)?;
        let i = self.key_for(&bytes)?;
        let plain = open(
            &self.keys[i].key,
            &bytes[WRAPS..HEAD],
            &bytes[HEAD..],
            &bytes[..HEAD],
        )
        .ok_or(LockError::Damaged)?;
        String::from_utf8(plain).map_err(|e| {
            let mut b = e.into_bytes();
            b.zeroize();
            LockError::Damaged
        })
    }

    /// `plain` locked: with the key of `like` (the memo's text before, when
    /// it was locked), else with the first key open here.
    /// A `like` that does not open is an error: its key is never swapped
    /// for another one.
    pub fn encrypt(&mut self, plain: &str, like: Option<&str>) -> Result<String, LockError> {
        let i = match like.filter(|t| is_locked(t)) {
            Some(t) => self.key_for(&decode(t)?)?,
            None => 0,
        };
        let k = self.keys.get(i).ok_or(LockError::Closed)?;
        let nonce: [u8; NONCE] = random();
        let mut head = k.wraps.clone();
        head.extend_from_slice(&nonce);
        let sealed = seal(&k.key, &nonce, plain.as_bytes(), &head);
        head.extend_from_slice(&sealed);
        let title = if self.hide_titles {
            String::new()
        } else {
            crate::names::title_of(plain)
        };
        Ok(encode(&head, &title))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Cheap costs: the format is the same, the tests stay fast.
    const FAST: (u32, u32, u32) = (64, 1, 1);

    #[test]
    fn round_trip_and_wrong_password() {
        let NewLock {
            mut vault,
            recovery,
        } = Vault::create_with("비밀 1234", FAST).unwrap();
        let text = "# 통장\n\n- 번호 123\n";
        let locked = vault.encrypt(text, None).unwrap();
        assert!(is_locked(&locked));
        // The title shows; the body does not.
        assert_eq!(title(&locked), "통장");
        assert!(!locked.contains("번호"));
        assert!(locked.lines().skip(2).all(|l| l.len() <= 76));
        assert_eq!(vault.decrypt(&locked).unwrap(), text);
        // Each write has its own nonce.
        assert_ne!(vault.encrypt(text, Some(&locked)).unwrap(), locked);

        let mut again = Vault::with_password("비밀 1234", &locked).unwrap();
        assert_eq!(again.decrypt(&locked).unwrap(), text);
        assert_eq!(
            Vault::with_password("비밀 1235", &locked).err(),
            Some(LockError::Wrong)
        );

        let typed = recovery.to_lowercase().replace('-', " ");
        let mut rec = Vault::with_recovery(&typed, &locked).unwrap();
        assert_eq!(rec.decrypt(&locked).unwrap(), text);
        let next = rec.encrypt("새 글", None).unwrap();
        assert_eq!(again.decrypt(&next).unwrap(), "새 글");
        assert!(Vault::with_recovery("AAAA-BBBB", &locked).is_err());
    }

    #[test]
    fn a_changed_header_or_body_does_not_open() {
        let NewLock { mut vault, .. } = Vault::create_with("pw", FAST).unwrap();
        let locked = vault.encrypt("secret", None).unwrap();
        let mut bytes = decode(&locked).unwrap();
        for at in [5, HEAD - 3, bytes.len() - 1] {
            bytes[at] ^= 1;
            assert!(vault.decrypt(&encode(&bytes, "")).is_err(), "byte {at}");
            bytes[at] ^= 1;
        }
        assert_eq!(vault.decrypt(&encode(&bytes, "")).unwrap(), "secret");
        assert_eq!(
            vault.decrypt(&format!("{MARK}\n!!!\n")).err(),
            Some(LockError::Damaged)
        );
        assert!(!is_locked("# glasslet-lock\n"));
        // A changed recovery wrap: the password still unwraps the key, but
        // the text's tag fails, so the key is not taken (nor its wraps).
        let at = WRAPS - 3;
        bytes[at] ^= 1;
        let bad = encode(&bytes, "");
        assert_eq!(
            Vault::with_password("pw", &bad).err(),
            Some(LockError::Damaged)
        );
        // Saving over a text that does not open is refused, not re-keyed.
        let NewLock {
            vault: mut other, ..
        } = Vault::create_with("pw", FAST).unwrap();
        assert_eq!(
            other.encrypt("new", Some(&bad)).err(),
            Some(LockError::Damaged)
        );
    }

    #[test]
    fn a_second_devices_key_opens_by_the_same_password() {
        let NewLock { vault: mut a, .. } = Vault::create_with("pw", FAST).unwrap();
        let NewLock { vault: mut b, .. } = Vault::create_with("pw", FAST).unwrap();
        let from_b = b.encrypt("from b", None).unwrap();
        assert_eq!(a.decrypt(&from_b).unwrap(), "from b");
        // A memo first locked on b stays with b's key when a saves it.
        let saved = a.encrypt("edited on a", Some(&from_b)).unwrap();
        assert_eq!(b.decrypt(&saved).unwrap(), "edited on a");
        let NewLock { vault: mut c, .. } = Vault::create_with("other", FAST).unwrap();
        assert_eq!(c.decrypt(&from_b).err(), Some(LockError::Wrong));
    }

    #[test]
    fn exported_keys_open_again() {
        let NewLock { mut vault, .. } = Vault::create_with("pw", FAST).unwrap();
        let locked = vault.encrypt("secret", None).unwrap();
        let keys = vault.export_keys();
        let mut back = Vault::import_keys(&keys, [locked.as_str()]).unwrap();
        assert!(!back.has_password());
        assert_eq!(back.decrypt(&locked).unwrap(), "secret");
        // Its new locks carry the same wraps (the password still opens them).
        let again = back.encrypt("more", None).unwrap();
        assert!(Vault::with_password("pw", &again).is_ok());
        assert_eq!(Vault::import_keys(&keys, []).err(), Some(LockError::Wrong));
        assert_eq!(
            Vault::import_keys(&[7; 48], [locked.as_str()]).err(),
            Some(LockError::Wrong)
        );
    }

    #[test]
    fn recovery_keys_read_back() {
        let b: [u8; 20] = random();
        let t = recovery_text(&b);
        assert_eq!(t.len(), 32 + 7);
        assert_eq!(*recovery_bytes(&t).unwrap(), b);
        assert_eq!(
            *recovery_bytes(&t.to_lowercase().replace('0', "o")).unwrap(),
            b
        );
        assert!(recovery_bytes(&t[..t.len() - 1]).is_none());
    }
}
