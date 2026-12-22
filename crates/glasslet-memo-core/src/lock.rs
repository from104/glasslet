//! Locked memos (docs/MEMO-LOCK-DESIGN.md, docs/MEMO-LOCK-KEYS.md): a
//! locked memo is still a `.md` file, a comment line and the base64 of a
//! header and the encrypted body. The header carries the memo's key
//! wrapped by its password and by the recovery key, so every file opens on
//! its own.
//!
//! Two formats. v1 (`GLK1`): one password for the app, a recovery key per
//! key (symmetric). v2 (`GLK2`): a key per password, with a name, and one
//! recovery key for every key: each key is sealed to the recovery key's
//! X25519 public key, so a new key needs no recovery key at hand.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use blake2::{Blake2b256, Digest};
use chacha20poly1305::XChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use glasslet_num::to_int;
use std::fmt::Write as _;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

pub use zeroize::Zeroizing;

/// The first line of a v1 locked memo.
pub const MARK: &str = "<!-- glasslet-lock v1: 잠긴 메모입니다. Glasslet Memo에서 여십시오. A locked memo: open it in Glasslet Memo. -->";
/// The first line of a v2 locked memo (apps before 0.4.2 read it as damaged
/// and never write it).
pub const MARK2: &str = "<!-- glasslet-lock v2: 잠긴 메모입니다. Glasslet Memo 0.4.2 이상에서 여십시오. A locked memo: open it in Glasslet Memo 0.4.2 or later. -->";
const MARK_START: &str = "<!-- glasslet-lock v";
const MAGIC: &[u8; 4] = b"GLK1";
const MAGIC2: &[u8; 4] = b"GLK2";

const ID: usize = 16;
const SALT: usize = 16;
const NONCE: usize = 24;
const WRAPPED: usize = 32 + 16;
const KDF: usize = 12;
/// One wrap of a key: the Argon2id costs, a salt, a nonce, the wrapped key.
const SLOT: usize = KDF + SALT + NONCE + WRAPPED;
/// v1: magic, key id, the password's slot and the recovery key's.
const WRAPS: usize = 4 + ID + 2 * SLOT;
const HEAD: usize = WRAPS + NONCE;
/// v2's recovery wrap: the recovery public key, an ephemeral public key, a
/// nonce and the wrapped key.
const REC2: usize = 32 + 32 + NONCE + WRAPPED;
/// The longest key name, in bytes.
pub const NAME_MAX: usize = 120;

/// Argon2id for the password (64 MiB, 3 passes) and for the random v1
/// recovery key, which needs little.
pub const PASSWORD_COST: (u32, u32, u32) = (65536, 3, 1);
pub const RECOVERY_COST: (u32, u32, u32) = (8192, 1, 1);

/// Argon2id costs a header may ask for: twice what this app writes, at
/// most. A synced or planted header asking for more (the old limit let it
/// ask for 1 GiB, 16 passes) is damaged: a phone must not run out of memory
/// on each password try.
/// A pin file's key: exactly 64 hex digits, a usable X25519 key.
fn read_pin(file: &std::path::Path) -> Option<[u8; 32]> {
    let t = std::fs::read_to_string(file).ok()?;
    let t = t.trim();
    if t.len() != 64 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut b = [0u8; 32];
    for (i, x) in b.iter_mut().enumerate() {
        *x = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).ok()?;
    }
    usable_pub(&b).then_some(b)
}

/// Not of small order: a key sealed to it is not open to everyone.
fn usable_pub(p: &[u8; 32]) -> bool {
    StaticSecret::from(random::<32>())
        .diffie_hellman(&PublicKey::from(*p))
        .was_contributory()
}

fn cost_ok(cost: (u32, u32, u32)) -> bool {
    cost.0 <= 2 * PASSWORD_COST.0 && cost.1 <= 2 * PASSWORD_COST.1 && cost.2 <= 4
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockError {
    /// The password or recovery key does not open it.
    Wrong,
    /// Not a locked memo this version can read, or changed outside.
    Damaged,
    /// Locked with a key not open here.
    NoKey,
    /// Nothing is open: ask for the password first.
    Closed,
    /// A new key needs the recovery key's public half, which no key open
    /// here carries: make a recovery key first.
    NoRecovery,
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            LockError::Wrong => "the password does not open it",
            LockError::Damaged => "the locked memo is damaged",
            LockError::NoKey => "locked with another key",
            LockError::Closed => "the memo is locked",
            LockError::NoRecovery => "no recovery key is set up here",
        })
    }
}

impl std::error::Error for LockError {}

/// A locked memo's text: its first line is the lock mark.
#[must_use]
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

fn blake(parts: &[&[u8]]) -> Zeroizing<[u8; 32]> {
    let mut h = Blake2b256::new();
    for p in parts {
        h.update(p);
    }
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&h.finalize());
    out
}

/// The X25519 secret of a recovery key (20 random bytes).
fn recovery_secret(rec: &[u8; 20]) -> StaticSecret {
    StaticSecret::from(*blake(&[b"glasslet-lock recovery x25519", rec]))
}

/// The key that wraps a v2 key for the recovery key.
fn recovery_kek(shared: &[u8; 32], eph: &[u8], rec_pub: &[u8], id: &[u8]) -> Zeroizing<[u8; 32]> {
    blake(&[b"GLK2-rec", shared, eph, rec_pub, id])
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

fn key_of(bytes: &[u8]) -> Result<Zeroizing<[u8; 32]>, LockError> {
    let mut k = Zeroizing::new([0u8; 32]);
    if bytes.len() != 32 {
        return Err(LockError::Damaged);
    }
    k.copy_from_slice(bytes);
    Ok(k)
}

/// A password slot: costs, salt, nonce and `key` sealed (AAD = magic + id).
fn password_slot(
    password: &str,
    key: &[u8; 32],
    aad: &[u8],
    cost: (u32, u32, u32),
) -> Result<Vec<u8>, LockError> {
    let salt: [u8; SALT] = random();
    let nonce: [u8; NONCE] = random();
    let kek = kdf(password.as_bytes(), &salt, cost)?;
    let mut slot = Vec::with_capacity(SLOT);
    for v in [cost.0, cost.1, cost.2] {
        slot.extend_from_slice(&v.to_le_bytes());
    }
    slot.extend_from_slice(&salt);
    slot.extend_from_slice(&nonce);
    slot.extend_from_slice(&seal(&kek, &nonce, key, aad));
    Ok(slot)
}

/// The parts of a header: offsets into its bytes.
struct Head<'a> {
    bytes: &'a [u8],
    v2: bool,
    /// End of the key's part (the same in every file of the key).
    wraps: usize,
    /// End of the whole header (the body nonce included).
    end: usize,
}

impl<'a> Head<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, LockError> {
        if bytes.len() < 4 {
            return Err(LockError::Damaged);
        }
        let (v2, wraps, head) = if &bytes[..4] == MAGIC {
            (false, WRAPS, HEAD)
        } else if &bytes[..4] == MAGIC2 {
            if bytes.len() < 4 + ID + 2 {
                return Err(LockError::Damaged);
            }
            let n = usize::from(u16::from_le_bytes([bytes[4 + ID], bytes[4 + ID + 1]]));
            if n > NAME_MAX {
                return Err(LockError::Damaged);
            }
            let wraps = 4 + ID + 2 + n + SLOT + REC2;
            // A flag byte, then the body nonce.
            (true, wraps, wraps + 1 + NONCE)
        } else {
            return Err(LockError::Damaged);
        };
        if bytes.len() < head + 16 {
            return Err(LockError::Damaged);
        }
        let h = Head {
            bytes,
            v2,
            wraps,
            end: head,
        };
        if v2 && std::str::from_utf8(h.name_bytes()).is_err() {
            return Err(LockError::Damaged);
        }
        Ok(h)
    }
    fn id(&self) -> [u8; ID] {
        self.bytes[4..4 + ID].try_into().unwrap_or([0; ID])
    }
    fn name_bytes(&self) -> &'a [u8] {
        if !self.v2 {
            return &[];
        }
        let n = usize::from(u16::from_le_bytes([
            self.bytes[4 + ID],
            self.bytes[4 + ID + 1],
        ]));
        &self.bytes[4 + ID + 2..4 + ID + 2 + n]
    }
    fn name(&self) -> String {
        String::from_utf8_lossy(self.name_bytes()).into_owned()
    }
    /// Where the password slot starts.
    fn slot_at(&self) -> usize {
        4 + ID
            + if self.v2 {
                2 + self.name_bytes().len()
            } else {
                0
            }
    }
    /// The title line takes part in the body's tag (v2, flag bit 0).
    fn sealed_title(&self) -> bool {
        self.v2 && self.bytes[self.wraps] & 1 == 1
    }
    /// The recovery public key (v2).
    fn rec_pub(&self) -> Option<[u8; 32]> {
        let at = self.slot_at() + SLOT;
        self.v2
            .then(|| self.bytes[at..at + 32].try_into().ok())
            .flatten()
    }
    fn unwrap_password(&self, secret: &[u8]) -> Result<Zeroizing<[u8; 32]>, LockError> {
        self.unwrap_slot(self.slot_at(), secret)
    }
    fn unwrap_slot(&self, at: usize, secret: &[u8]) -> Result<Zeroizing<[u8; 32]>, LockError> {
        let bytes = self.bytes;
        let cost = (
            u32_at(bytes, at),
            u32_at(bytes, at + 4),
            u32_at(bytes, at + 8),
        );
        if !cost_ok(cost) {
            return Err(LockError::Damaged);
        }
        let salt = at + KDF;
        let nonce = salt + SALT;
        let wrapped = nonce + NONCE;
        let kek = kdf(secret, &bytes[salt..nonce], cost)?;
        let mut key = open(
            &kek,
            &bytes[nonce..wrapped],
            &bytes[wrapped..wrapped + WRAPPED],
            &bytes[..4 + ID],
        )
        .ok_or(LockError::Wrong)?;
        let secret_key = key_of(&key);
        key.zeroize();
        secret_key
    }
    fn unwrap_recovery(&self, rec: &[u8; 20]) -> Result<Zeroizing<[u8; 32]>, LockError> {
        if !self.v2 {
            return self.unwrap_slot(4 + ID + SLOT, rec);
        }
        let bytes = self.bytes;
        let at = self.slot_at() + SLOT;
        let secret = recovery_secret(rec);
        if PublicKey::from(&secret).as_bytes()[..] != bytes[at..at + 32] {
            return Err(LockError::Wrong);
        }
        let eph = &bytes[at + 32..at + 64];
        let eph_pub = PublicKey::from(<[u8; 32]>::try_from(eph).map_err(|_| LockError::Damaged)?);
        let shared = secret.diffie_hellman(&eph_pub);
        // A small-order ephemeral key gives a shared secret of zeros, which
        // anyone can compute: such a wrap is not the recovery key's.
        if !shared.was_contributory() {
            return Err(LockError::Damaged);
        }
        let kek = recovery_kek(
            shared.as_bytes(),
            eph,
            &bytes[at..at + 32],
            &bytes[4..4 + ID],
        );
        let nonce = at + 64;
        let wrapped = nonce + NONCE;
        let mut key = open(
            &kek,
            &bytes[nonce..wrapped],
            &bytes[wrapped..wrapped + WRAPPED],
            &bytes[..4 + ID],
        )
        .ok_or(LockError::Wrong)?;
        let secret_key = key_of(&key);
        key.zeroize();
        secret_key
    }
    /// The body's AAD: the header, and a sealed title line's text.
    fn aad(&self, title: &str) -> Vec<u8> {
        let mut a = self.bytes[..self.end].to_vec();
        if self.sealed_title() {
            a.extend_from_slice(title.as_bytes());
        }
        a
    }
}

/// A locked text: its bytes and the title line shown above them.
struct Parts {
    bytes: Vec<u8>,
    title: String,
}

fn decode(text: &str) -> Result<Parts, LockError> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    if !first.starts_with(MARK_START) {
        return Err(LockError::Damaged);
    }
    // The title line (`# …`) is shown; v2 seals it into the body's tag.
    let body: String = lines
        .filter(|l| !l.trim_start().starts_with('#'))
        .flat_map(|l| l.trim().chars())
        .collect();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|_| LockError::Damaged)?;
    Ok(Parts {
        bytes,
        title: title(text),
    })
}

/// The text of `p` opens with `key` (its tag, over the whole header).
fn body_opens(key: &[u8; 32], p: &Parts) -> Result<(), LockError> {
    let h = Head::parse(&p.bytes)?;
    let mut plain = open(
        key,
        &p.bytes[h.end - NONCE..h.end],
        &p.bytes[h.end..],
        &h.aad(&p.title),
    )
    .ok_or(LockError::Damaged)?;
    plain.zeroize();
    Ok(())
}

/// A locked memo's shown title: the `# …` line under the mark (memo files
/// are named by ids, so the title cannot come from the name).
#[must_use]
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
    let mark = if bytes.starts_with(MAGIC2) {
        MARK2
    } else {
        MARK
    };
    let mut out = String::with_capacity(mark.len() + title.len() + b.len() + b.len() / 76 + 6);
    out.push_str(mark);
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

/// A key id as text: 32 hex digits.
#[must_use]
pub fn id_hex(id: &[u8; ID]) -> String {
    hex(id)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// The key id of a locked text (`None` when it is not one).
#[must_use]
pub fn key_id(locked: &str) -> Option<[u8; ID]> {
    decode(locked)
        .ok()
        .and_then(|p| Head::parse(&p.bytes).ok().map(|h| h.id()))
}

/// What a locked text says of its key before it opens: id, name, format.
#[must_use]
pub fn key_info(locked: &str) -> Option<KeyInfo> {
    let p = decode(locked).ok()?;
    let h = Head::parse(&p.bytes).ok()?;
    Some(KeyInfo {
        id: h.id(),
        name: h.name(),
        v2: h.v2,
    })
}

/// A key, as lists and prompts show it. No secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyInfo {
    pub id: [u8; ID],
    /// v2 only; empty when none was given.
    pub name: String,
    pub v2: bool,
}

impl KeyInfo {
    /// The first 8 hex digits, which the CLI takes as a prefix.
    #[must_use]
    pub fn short(&self) -> String {
        id_hex(&self.id)[..8].to_string()
    }
}

/// A memo key that is open: the key and the header part that wraps it.
struct OpenKey {
    id: [u8; ID],
    key: Zeroizing<[u8; 32]>,
    wraps: Vec<u8>,
    v2: bool,
    /// Opened by the recovery key, not its password: a password change
    /// asks for no current one.
    by_recovery: bool,
}

impl OpenKey {
    fn info(&self) -> KeyInfo {
        let name = if self.v2 {
            let mut b = self.wraps.clone();
            b.resize(self.wraps.len() + 1 + NONCE + 16, 0);
            Head::parse(&b).map(|h| h.name()).unwrap_or_default()
        } else {
            String::new()
        };
        KeyInfo {
            id: self.id,
            name,
            v2: self.v2,
        }
    }
}

/// The keys open in this app (memory only). Each opens on its own: by its
/// password or by the recovery key. The one exception are v1 keys (one
/// password for the app): the password typed for one opens the other v1
/// keys too, so it is kept for those only.
#[derive(Default)]
pub struct Vault {
    v1_password: Option<Zeroizing<String>>,
    keys: Vec<OpenKey>,
    /// The recovery key's public half: new keys are sealed to it. Taken
    /// from the pin, else from the first v2 header that opened here. A
    /// header's tag does not bind it against someone who holds that key's
    /// password: they could reseal the body over their own recovery wrap, so
    /// a later header never replaces it ([`Vault::recovery_mismatch`]).
    rec_pub: Option<[u8; 32]>,
    /// The recovery public key kept on this device (not synced), and where.
    pin: Option<[u8; 32]>,
    pin_file: Option<std::path::PathBuf>,
    /// A header opened here named another recovery key than the one kept.
    mismatch: bool,
    /// New locks with no key chosen go to this key.
    current: Option<[u8; ID]>,
    /// Write no `# title` line (setting `hideLockedTitles`).
    pub hide_titles: bool,
}

/// A first lock: the vault and the recovery key to show once.
pub struct NewLock {
    pub vault: Vault,
    pub recovery: String,
}

/// A key made by [`Vault::new_key`]: its id, and a recovery key to show
/// once when one had to be made for it.
pub struct NewKey {
    pub id: [u8; ID],
    pub recovery: Option<String>,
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
fn recovery_bytes(typed: &str) -> Option<Zeroizing<[u8; 20]>> {
    let mut bits = 0u32;
    let mut filled = 0;
    let mut out = Zeroizing::new([0u8; 20]);
    let mut written = 0;
    for c in typed.chars().filter(|c| !matches!(c, '-' | ' ')) {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let value = to_int::<u32>(CROCKFORD.iter().position(|&letter| letter as char == c)?);
        bits = (bits << 5) | value;
        filled += 5;
        if filled >= 8 {
            filled -= 8;
            if written >= 20 {
                return None;
            }
            out[written] = to_int::<u8>((bits >> filled) & 0xff);
            written += 1;
        }
    }
    (written == 20).then_some(out)
}

/// A key name as it goes into a header: trimmed, one line, at most
/// [`NAME_MAX`] bytes (cut at a character).
#[must_use]
pub fn clean_name(name: &str) -> String {
    let one: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut end = one.len().min(NAME_MAX);
    while !one.is_char_boundary(end) {
        end -= 1;
    }
    one[..end].to_string()
}

impl Vault {
    /// A first lock in a folder: a new key for `password` and a new
    /// recovery key.
    ///
    /// # Errors
    ///
    /// `LockError::Damaged` when the key cannot be derived.
    pub fn create(password: &str) -> Result<NewLock, LockError> {
        Self::create_with(password, PASSWORD_COST)
    }

    pub(crate) fn create_with(password: &str, cost: (u32, u32, u32)) -> Result<NewLock, LockError> {
        let mut vault = Vault::default();
        let k = vault.new_key_with(password, "", true, cost)?;
        Ok(NewLock {
            vault,
            recovery: k.recovery.unwrap_or_default(),
        })
    }

    /// A new v2 key for `password`, open and chosen for new locks. It is
    /// sealed to the recovery key known here; with none known and
    /// `new_recovery`, a new recovery key is made (returned to show once),
    /// else [`LockError::NoRecovery`].
    ///
    /// # Errors
    ///
    /// `LockError::NoRecovery` when no recovery key can be made here, or `Damaged` when a key cannot be derived.
    pub fn new_key(
        &mut self,
        password: &str,
        name: &str,
        new_recovery: bool,
    ) -> Result<NewKey, LockError> {
        self.new_key_with(password, name, new_recovery, PASSWORD_COST)
    }

    pub(crate) fn new_key_with(
        &mut self,
        password: &str,
        name: &str,
        new_recovery: bool,
        cost: (u32, u32, u32),
    ) -> Result<NewKey, LockError> {
        let mut recovery = None;
        let mut made = None;
        self.reload_pin();
        if self.rec_pub.is_none() {
            if !new_recovery {
                return Err(LockError::NoRecovery);
            }
            let rec = Zeroizing::new(random::<20>());
            made = Some(PublicKey::from(&recovery_secret(&rec)).to_bytes());
            recovery = Some(recovery_text(&rec));
        }
        let Some(rec_pub) = made.or(self.rec_pub) else {
            return Err(LockError::NoRecovery);
        };
        let id: [u8; ID] = random();
        let key = Zeroizing::new(random::<32>());
        let name = clean_name(name);
        let wraps = Self::wraps2(&id, &key, &name, password, &rec_pub, cost)?;
        if let Some(m) = made {
            self.rec_pub = Some(m);
            self.repin(m);
            self.align_recovery(false);
        }
        self.keys.push(OpenKey {
            id,
            key,
            wraps,
            v2: true,
            by_recovery: false,
        });
        self.current = Some(id);
        Ok(NewKey { id, recovery })
    }

    fn wraps2(
        id: &[u8; ID],
        key: &[u8; 32],
        name: &str,
        password: &str,
        rec_pub: &[u8; 32],
        cost: (u32, u32, u32),
    ) -> Result<Vec<u8>, LockError> {
        let mut w = Vec::with_capacity(4 + ID + 2 + name.len() + SLOT + REC2);
        w.extend_from_slice(MAGIC2);
        w.extend_from_slice(id);
        let aad = w.clone();
        w.extend_from_slice(&to_int::<u16>(name.len()).to_le_bytes());
        w.extend_from_slice(name.as_bytes());
        w.extend_from_slice(&password_slot(password, key, &aad, cost)?);
        w.extend_from_slice(&Self::recovery_wrap(id, key, rec_pub)?);
        Ok(w)
    }

    fn recovery_wrap(
        id: &[u8; ID],
        key: &[u8; 32],
        rec_pub: &[u8; 32],
    ) -> Result<Vec<u8>, LockError> {
        let eph = StaticSecret::from(random::<32>());
        let eph_pub = PublicKey::from(&eph).to_bytes();
        let shared = eph.diffie_hellman(&PublicKey::from(*rec_pub));
        // A small-order recovery key (from a changed header) would seal the
        // new key with a secret anyone can compute.
        if !shared.was_contributory() {
            return Err(LockError::Damaged);
        }
        let kek = recovery_kek(shared.as_bytes(), &eph_pub, rec_pub, id);
        let nonce: [u8; NONCE] = random();
        let mut aad = MAGIC2.to_vec();
        aad.extend_from_slice(id);
        let mut out = Vec::with_capacity(REC2);
        out.extend_from_slice(rec_pub);
        out.extend_from_slice(&eph_pub);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&seal(&kek, &nonce, key, &aad));
        Ok(out)
    }

    /// Open the key of a locked text with its password. A v1 key keeps the
    /// password for the other v1 keys.
    ///
    /// # Errors
    ///
    /// `LockError::Wrong` when the password does not open the key, `Damaged` when the text is not a locked memo.
    pub fn with_password(password: &str, locked: &str) -> Result<Vault, LockError> {
        let mut v = Vault::default();
        v.open_with_password(password, locked)?;
        Ok(v)
    }

    /// Open (beside the keys open already) the key of `locked` with its
    /// password. Only that key is tried: one Argon2 run.
    ///
    /// # Errors
    ///
    /// `LockError::Wrong` when the password does not open the key, `Damaged` when the text is not a locked memo.
    pub fn open_with_password(
        &mut self,
        password: &str,
        locked: &str,
    ) -> Result<KeyInfo, LockError> {
        let p = decode(locked)?;
        let h = Head::parse(&p.bytes)?;
        if let Some(k) = self.keys.iter().find(|k| k.id == h.id()) {
            return Ok(k.info());
        }
        let key = h.unwrap_password(password.as_bytes())?;
        // The text opens too: that also checks the whole header (its AAD),
        // so a changed wrap is never kept and copied into new locks.
        body_opens(&key, &p)?;
        if h.v2 {
            self.adopt(h.rec_pub());
        } else {
            self.v1_password = Some(Zeroizing::new(password.to_string()));
        }
        self.keys.push(OpenKey {
            id: h.id(),
            key,
            wraps: p.bytes[..h.wraps].to_vec(),
            v2: h.v2,
            by_recovery: false,
        });
        self.align_recovery(true);
        let info = self.keys[self.keys.len() - 1].info();
        self.current.get_or_insert(info.id);
        Ok(info)
    }

    /// Open with the recovery key: the key of that memo.
    ///
    /// # Errors
    ///
    /// `LockError::Wrong` when the recovery key does not open the key, `NoRecovery` or `Damaged` when the text has no usable wrap.
    pub fn with_recovery(recovery: &str, locked: &str) -> Result<Vault, LockError> {
        let mut v = Vault::default();
        v.open_with_recovery(recovery, locked)?;
        Ok(v)
    }

    /// Open the key of `locked` with the recovery key, beside the keys
    /// open already.
    ///
    /// # Errors
    ///
    /// `LockError::Wrong` when the recovery key does not open the key, `NoRecovery` or `Damaged` when the text has no usable wrap.
    pub fn open_with_recovery(
        &mut self,
        recovery: &str,
        locked: &str,
    ) -> Result<KeyInfo, LockError> {
        let rec = recovery_bytes(recovery).ok_or(LockError::Wrong)?;
        let p = decode(locked)?;
        let h = Head::parse(&p.bytes)?;
        let key = h.unwrap_recovery(&rec)?;
        body_opens(&key, &p)?;
        // The recovery key itself opened it: its public half is proven.
        if let Some(r) = h.rec_pub() {
            self.rec_pub = Some(r);
            self.repin(r);
        }
        self.keys.retain(|k| k.id != h.id());
        self.keys.push(OpenKey {
            id: h.id(),
            key,
            wraps: p.bytes[..h.wraps].to_vec(),
            v2: h.v2,
            by_recovery: true,
        });
        self.align_recovery(false);
        let info = self.keys[self.keys.len() - 1].info();
        self.current.get_or_insert(info.id);
        Ok(info)
    }

    /// Whether `locked` is a v1 text that the v1 password typed here opens
    /// (tried once; the key stays open).
    fn try_v1(&mut self, locked: &str) -> bool {
        let Some(pw) = self.v1_password.clone() else {
            return false;
        };
        decode(locked)
            .ok()
            .and_then(|p| Head::parse(&p.bytes).ok().map(|h| h.v2))
            == Some(false)
            && self.open_with_password(&pw, locked).is_ok()
    }

    /// A v1 password is held (for v1 keys of a second device).
    #[must_use]
    pub fn has_password(&self) -> bool {
        self.v1_password.is_some()
    }

    /// The key `id` was opened by the recovery key: a password change
    /// asks for no current password.
    #[must_use]
    pub fn by_recovery(&self, id: &[u8; ID]) -> bool {
        self.keys.iter().any(|k| &k.id == id && k.by_recovery)
    }

    /// `password` is the password of the open key `id`.
    #[must_use]
    pub fn password_opens(&self, id: &[u8; ID], password: &str) -> bool {
        self.keys.iter().filter(|k| &k.id == id).any(|k| {
            let mut b = k.wraps.clone();
            b.resize(k.wraps.len() + 1 + NONCE + 16, 0);
            Head::parse(&b).is_ok_and(|h| {
                h.unwrap_password(password.as_bytes())
                    .is_ok_and(|x| x.as_ref() == k.key.as_ref())
            })
        })
    }

    /// The recovery key's public half is known here: new keys need no
    /// recovery key of their own.
    #[must_use]
    pub fn has_recovery(&self) -> bool {
        self.rec_pub.is_some()
    }

    /// A new password for the open key `id`: a new key (new id, new key,
    /// the same name) sealed to the recovery key, chosen for new locks.
    /// The memos of the old key move to it when written again
    /// ([`crate::Store::change_password`]). A key with one id never has two
    /// passwords (some files synced, some not).
    ///
    /// # Errors
    ///
    /// `LockError::Closed` when the key `id` is not open, or `Damaged` when a key cannot be derived.
    pub fn change_password(
        &mut self,
        id: &[u8; ID],
        password: &str,
        new_recovery: bool,
    ) -> Result<NewKey, LockError> {
        self.change_password_with(id, password, new_recovery, PASSWORD_COST)
    }

    pub(crate) fn change_password_with(
        &mut self,
        id: &[u8; ID],
        password: &str,
        new_recovery: bool,
        cost: (u32, u32, u32),
    ) -> Result<NewKey, LockError> {
        let old = self
            .keys
            .iter()
            .find(|k| &k.id == id)
            .ok_or(LockError::Closed)?;
        let name = old.info().name;
        self.new_key_with(password, &name, new_recovery, cost)
    }

    /// Rename an open v2 key: its header made again (the password and
    /// recovery wraps kept). Its memos take it when written again.
    ///
    /// # Errors
    ///
    /// `LockError::Closed` when the key `id` is not open.
    pub fn rename_key(&mut self, id: &[u8; ID], name: &str) -> Result<(), LockError> {
        let k = self
            .keys
            .iter_mut()
            .find(|k| &k.id == id)
            .ok_or(LockError::Closed)?;
        if !k.v2 {
            return Err(LockError::Damaged);
        }
        let name = clean_name(name);
        let old_n = usize::from(u16::from_le_bytes([k.wraps[4 + ID], k.wraps[4 + ID + 1]]));
        let mut w = k.wraps[..4 + ID].to_vec();
        w.extend_from_slice(&to_int::<u16>(name.len()).to_le_bytes());
        w.extend_from_slice(name.as_bytes());
        w.extend_from_slice(&k.wraps[4 + ID + 2 + old_n..]);
        k.wraps = w;
        Ok(())
    }

    /// This locked text is as a write now would make it: its key's wraps
    /// and the title line as set. False when its key is not open.
    #[must_use]
    pub fn is_current(&self, locked: &str) -> bool {
        self.is_current_as(locked, !self.hide_titles)
    }

    /// [`Vault::is_current`] with the title line shown or not.
    #[must_use]
    pub fn is_current_as(&self, locked: &str, show_title: bool) -> bool {
        let Ok(p) = decode(locked) else {
            return false;
        };
        let Ok(h) = Head::parse(&p.bytes) else {
            return false;
        };
        let wraps_ok = self
            .keys
            .iter()
            .find(|k| k.id == h.id())
            .is_some_and(|k| k.wraps == p.bytes[..h.wraps]);
        // Hidden titles: no title line. Shown: one (a memo with no title
        // of its own is written again too; harmless). A v2 shown title is
        // sealed.
        wraps_ok && p.title.is_empty() != show_title && (!h.v2 || h.sealed_title() == show_title)
    }

    /// Whether this locked text's key is open here.
    #[must_use]
    pub fn opens(&self, locked: &str) -> bool {
        key_id(locked).is_some_and(|id| self.keys.iter().any(|k| k.id == id))
    }

    /// The open key `id`.
    #[must_use]
    pub fn is_key_open(&self, id: &[u8; ID]) -> bool {
        self.keys.iter().any(|k| &k.id == id)
    }

    /// The open keys, in the order they opened.
    pub fn keys(&self) -> Vec<KeyInfo> {
        self.keys.iter().map(OpenKey::info).collect()
    }

    /// The key new locks go to when none is chosen.
    #[must_use]
    pub fn current(&self) -> Option<[u8; ID]> {
        self.current
            .filter(|c| self.is_key_open(c))
            .or_else(|| self.keys.first().map(|k| k.id))
    }

    pub fn set_current(&mut self, id: &[u8; ID]) {
        if self.is_key_open(id) {
            self.current = Some(*id);
        }
    }

    /// Close one key ("hide this key only"). A v1 key closes every v1 key
    /// (one password opens them all). The ids closed.
    pub fn forget(&mut self, id: &[u8; ID]) -> Vec<[u8; ID]> {
        let v1 = self.keys.iter().any(|k| &k.id == id && !k.v2);
        let gone: Vec<[u8; ID]> = self
            .keys
            .iter()
            .filter(|k| &k.id == id || (v1 && !k.v2))
            .map(|k| k.id)
            .collect();
        self.keys.retain(|k| !gone.contains(&k.id));
        if v1 {
            self.v1_password = None;
        }
        gone
    }

    /// The open keys (id and key, no password) for the phone's own lock
    /// to keep (MEMO-LOCK-DESIGN §9.5): all, or the ids given.
    #[must_use]
    pub fn export_keys(&self) -> Zeroizing<Vec<u8>> {
        self.export_keys_of(None)
    }

    #[must_use]
    pub fn export_keys_of(&self, ids: Option<&[[u8; ID]]>) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(self.keys.len() * (ID + 32)));
        for k in &self.keys {
            if ids.is_some_and(|ids| !ids.contains(&k.id)) {
                continue;
            }
            out.extend_from_slice(&k.id);
            out.extend_from_slice(k.key.as_ref());
        }
        out
    }

    /// Keys from [`Vault::export_keys`], each checked on a locked text with
    /// its id (which also gives its wraps). Keys with no such text are
    /// left out; none at all is `Wrong`.
    ///
    /// # Errors
    ///
    /// `LockError::Wrong` when no key is imported, `Damaged` when the bytes are not an export.
    pub fn import_keys<'t>(
        bytes: &[u8],
        locked: impl IntoIterator<Item = &'t str>,
    ) -> Result<Vault, LockError> {
        let texts: Vec<Parts> = locked.into_iter().filter_map(|t| decode(t).ok()).collect();
        let mut v = Vault::default();
        let (pairs, _) = bytes.as_chunks::<{ ID + 32 }>();
        for c in pairs {
            let id: [u8; ID] = c[..ID].try_into().unwrap_or([0; ID]);
            let key = Zeroizing::new(<[u8; 32]>::try_from(&c[ID..]).unwrap_or([0; 32]));
            let Some((p, h)) = texts.iter().find_map(|p| {
                let h = Head::parse(&p.bytes).ok()?;
                (h.id() == id && body_opens(&key, p).is_ok()).then_some((p, h))
            }) else {
                continue;
            };
            if h.v2 {
                v.adopt(h.rec_pub());
            }
            v.keys.push(OpenKey {
                id,
                key,
                wraps: p.bytes[..h.wraps].to_vec(),
                v2: h.v2,
                by_recovery: false,
            });
        }
        if v.keys.is_empty() {
            return Err(LockError::Wrong);
        }
        Ok(v)
    }

    /// Take `other`'s keys (and a v1 password, the one typed last) beside
    /// the keys open already.
    pub fn absorb(&mut self, other: Vault) {
        for k in other.keys {
            if let Some(o) = self.keys.iter_mut().find(|o| o.id == k.id) {
                o.by_recovery &= k.by_recovery;
            } else {
                self.keys.push(k);
            }
        }
        if other.v1_password.is_some() {
            self.v1_password = other.v1_password;
        }
        self.adopt(other.rec_pub);
        self.mismatch |= other.mismatch;
        self.align_recovery(true);
        if self.current.is_none() {
            self.current = other.current;
        }
    }

    /// Keep the recovery public key in `file` (device-local, never synced):
    /// read now, written when a new recovery key is made or one is typed.
    pub fn pin_to(&mut self, file: std::path::PathBuf) {
        let read = read_pin(&file);
        self.pin_file = Some(file);
        if let Some(p) = read {
            self.pin = Some(p);
            if self.rec_pub.is_some_and(|r| r != p) {
                self.mismatch = true;
            }
            self.rec_pub = Some(p);
            self.align_recovery(false);
        } else if let Some(r) = self.rec_pub {
            // First run with a pin: the key known now is kept.
            self.pin = None;
            self.repin(r);
        }
    }

    /// A pin written meanwhile by another process (the CLI while the app
    /// runs) is taken before a header's key could be.
    fn reload_pin(&mut self) {
        if self.pin.is_some() {
            return;
        }
        if let Some(p) = self.pin_file.as_deref().and_then(read_pin) {
            if self.rec_pub.is_some_and(|r| r != p) {
                self.mismatch = true;
            }
            self.pin = Some(p);
            self.rec_pub = Some(p);
            self.align_recovery(false);
        }
    }

    /// The next new key makes a new recovery key (`--new-recovery`): the
    /// kept one is no longer used for new keys.
    pub fn drop_recovery(&mut self) {
        self.reload_pin();
        self.rec_pub = None;
    }

    /// Every open v2 key's header seals it to the recovery key kept here:
    /// a header opened with another one (changed by someone who knows the
    /// key's password) is written again with this one, never copied.
    /// `report`: a different one is said ([`Vault::recovery_mismatch`]).
    fn align_recovery(&mut self, report: bool) {
        let Some(r) = self.rec_pub else { return };
        let mut changed = false;
        for k in self.keys.iter_mut().filter(|k| k.v2) {
            let n = usize::from(u16::from_le_bytes([k.wraps[4 + ID], k.wraps[4 + ID + 1]]));
            let at = 4 + ID + 2 + n + SLOT;
            if k.wraps.len() < at + REC2 || k.wraps[at..at + 32] == r {
                continue;
            }
            if let Ok(w) = Self::recovery_wrap(&k.id, &k.key, &r) {
                k.wraps.truncate(at);
                k.wraps.extend_from_slice(&w);
                changed = true;
            }
        }
        if report && changed {
            self.mismatch = true;
        }
    }

    /// The keys close; the pin, its file and the title setting stay.
    pub fn shut(&mut self) {
        let pin = self.pin;
        *self = Vault {
            rec_pub: pin,
            pin,
            pin_file: self.pin_file.take(),
            hide_titles: self.hide_titles,
            ..Vault::default()
        };
    }

    /// A header that opened here named another recovery key than the one
    /// this device keeps: it was changed by someone holding its key's
    /// password. New keys still go to the kept recovery key.
    #[must_use]
    pub fn recovery_mismatch(&self) -> bool {
        self.mismatch
    }

    /// [`Vault::recovery_mismatch`], once: it is cleared to be said once.
    pub fn take_recovery_mismatch(&mut self) -> bool {
        std::mem::take(&mut self.mismatch)
    }

    /// A header's recovery key, not proven: taken only when none is known.
    fn adopt(&mut self, r: Option<[u8; 32]>) {
        self.reload_pin();
        let Some(r) = r.filter(usable_pub) else {
            return;
        };
        match self.rec_pub {
            None => {
                self.rec_pub = Some(r);
                if self.pin.is_none() {
                    self.repin(r);
                }
            }
            Some(known) if known != r => self.mismatch = true,
            Some(_) => {}
        }
    }

    fn repin(&mut self, r: [u8; 32]) {
        if self.pin == Some(r) {
            return;
        }
        self.pin = Some(r);
        if let Some(f) = &self.pin_file {
            let _ = glasslet_shell::paths::write_atomic(f, &(hex(&r) + "\n"));
        }
    }

    #[must_use]
    pub fn is_open(&self) -> bool {
        !self.keys.is_empty()
    }

    /// The open key for this text (a v1 key opened by the v1 password).
    fn key_for(&mut self, locked: &str, id: [u8; ID]) -> Result<usize, LockError> {
        if let Some(i) = self.keys.iter().position(|k| k.id == id) {
            return Ok(i);
        }
        if self.try_v1(locked)
            && let Some(i) = self.keys.iter().position(|k| k.id == id)
        {
            return Ok(i);
        }
        Err(if self.keys.is_empty() {
            LockError::Closed
        } else {
            LockError::NoKey
        })
    }

    /// A locked memo's text.
    ///
    /// # Errors
    ///
    /// `LockError::Damaged` when the text is not a locked memo or fails to authenticate, `Closed` or `NoKey` when its key is not open.
    pub fn decrypt(&mut self, locked: &str) -> Result<String, LockError> {
        let p = decode(locked)?;
        let h = Head::parse(&p.bytes)?;
        let i = self.key_for(locked, h.id())?;
        let plain = open(
            &self.keys[i].key,
            &p.bytes[h.end - NONCE..h.end],
            &p.bytes[h.end..],
            &h.aad(&p.title),
        )
        .ok_or(LockError::Damaged)?;
        String::from_utf8(plain).map_err(|e| {
            let mut b = e.into_bytes();
            b.zeroize();
            LockError::Damaged
        })
    }

    /// `plain` locked: with the key of `like` (the memo's text before, when
    /// it was locked), else with the current key.
    /// A `like` that does not open is an error: its key is never swapped
    /// for another one.
    ///
    /// # Errors
    ///
    /// `LockError::Closed` when no key is open, `NoKey` or `Wrong` when the `like` memo does not open.
    pub fn encrypt(&mut self, plain: &str, like: Option<&str>) -> Result<String, LockError> {
        self.encrypt_as(plain, like, None, !self.hide_titles)
    }

    /// [`Vault::encrypt`] with a chosen key (`key`, which wins over
    /// `like`) and the title line shown or not.
    ///
    /// # Errors
    ///
    /// `LockError::Closed` when no key is open or the chosen key is not, `NoKey` or `Wrong` when the `like` memo does not open.
    pub fn encrypt_as(
        &mut self,
        plain: &str,
        like: Option<&str>,
        key: Option<&[u8; ID]>,
        show_title: bool,
    ) -> Result<String, LockError> {
        let i = match (key, like.filter(|t| is_locked(t))) {
            (Some(id), _) => self
                .keys
                .iter()
                .position(|k| &k.id == id)
                .ok_or(LockError::NoKey)?,
            (None, Some(t)) => {
                let id = key_id(t).ok_or(LockError::Damaged)?;
                let i = self.key_for(t, id)?;
                // Its text must open too: a changed header is not copied.
                body_opens(&self.keys[i].key, &decode(t)?)?;
                i
            }
            (None, None) => {
                let c = self.current().ok_or(LockError::Closed)?;
                self.keys
                    .iter()
                    .position(|k| k.id == c)
                    .ok_or(LockError::Closed)?
            }
        };
        let k = &self.keys[i];
        let title = if show_title {
            crate::names::title_of(plain)
        } else {
            String::new()
        };
        let nonce: [u8; NONCE] = random();
        let mut head = k.wraps.clone();
        if k.v2 {
            head.push(u8::from(!title.is_empty()));
        }
        head.extend_from_slice(&nonce);
        let mut aad = head.clone();
        if k.v2 && !title.is_empty() {
            aad.extend_from_slice(title.as_bytes());
        }
        let sealed = seal(&k.key, &nonce, plain.as_bytes(), &aad);
        head.extend_from_slice(&sealed);
        Ok(encode(&head, &title))
    }

    /// A key's own check text (an empty memo sealed with it, no title): a
    /// password board keeps it in `board.json` so the board's password
    /// opens even with no memo in it.
    ///
    /// # Errors
    ///
    /// `LockError::Closed` when the key `id` is not open.
    pub fn key_check(&mut self, id: &[u8; ID]) -> Result<String, LockError> {
        self.encrypt_as("", None, Some(id), false)
    }
}

/// The base64 part of a locked text (what `board.json` keeps), and back.
#[must_use]
pub fn check_to_b64(locked: &str) -> Option<String> {
    decode(locked)
        .ok()
        .map(|p| base64::engine::general_purpose::STANDARD.encode(p.bytes))
}

#[must_use]
pub fn check_from_b64(b64: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .ok()?;
    Head::parse(&bytes).ok()?;
    Some(encode(&bytes, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Cheap costs: the format is the same, the tests stay fast.
    const FAST: (u32, u32, u32) = (64, 1, 1);

    /// `locked` with its header bytes changed by `f`.
    fn tampered(locked: &str, f: impl FnOnce(&mut Vec<u8>, &Head)) -> String {
        let p = decode(locked).unwrap();
        let mut b = p.bytes.clone();
        let h = Head::parse(&p.bytes).unwrap();
        f(&mut b, &h);
        encode(&b, &p.title)
    }

    #[test]
    fn costs_above_the_ceiling_are_damaged() {
        assert!(cost_ok(PASSWORD_COST) && cost_ok(RECOVERY_COST) && cost_ok(FAST));
        assert!(!cost_ok((1 << 20, 3, 1)) && !cost_ok((65536, 16, 1)) && !cost_ok((65536, 3, 8)));
        let NewLock { mut vault, .. } = Vault::create_with("pw", FAST).unwrap();
        let locked = vault.encrypt("# t\n\nbody\n", None).unwrap();
        // The memory cost asked for: 1 GiB. Refused before any Argon2 run.
        let big = tampered(&locked, |b, h| {
            let at = h.slot_at();
            b[at..at + 4].copy_from_slice(&(1u32 << 20).to_le_bytes());
        });
        let t = std::time::Instant::now();
        assert_eq!(
            Vault::with_password("pw", &big).err(),
            Some(LockError::Damaged)
        );
        assert!(t.elapsed() < std::time::Duration::from_secs(1));
    }

    #[test]
    fn a_swapped_recovery_wrap_does_not_take_new_keys() {
        let dir = std::env::temp_dir().join(format!("glk-pin-{}", std::process::id()));
        let pin = dir.join("pin");
        let _ = std::fs::remove_dir_all(&dir);
        // The owner: a key, a memo, the recovery key kept on this device.
        let NewLock {
            vault: mut owner,
            recovery,
        } = Vault::create_with("pw", FAST).unwrap();
        owner.pin_to(pin.clone());
        let memo = owner.encrypt("body\n", None).unwrap();
        // Someone who knows "pw" and can write the synced folder: the same
        // password slot, their own recovery wrap, the body sealed again.
        let theirs = Zeroizing::new(random::<20>());
        let their_pub = PublicKey::from(&recovery_secret(&theirs)).to_bytes();
        let mut att = Vault::with_password("pw", &memo).unwrap();
        let k = &mut att.keys[0];
        let at =
            4 + ID + 2 + usize::from(u16::from_le_bytes([k.wraps[4 + ID], k.wraps[5 + ID]])) + SLOT;
        let rec = Vault::recovery_wrap(&k.id, &k.key, &their_pub).unwrap();
        k.wraps.truncate(at);
        k.wraps.extend_from_slice(&rec);
        let swapped = att.encrypt("body\n", None).unwrap();
        // This device, later: the lock shut, the swapped memo opened.
        let mut v = Vault::default();
        v.pin_to(pin.clone());
        v.open_with_password("pw", &swapped).unwrap();
        assert!(v.recovery_mismatch());
        let new = v.new_key_with("new", "", false, FAST).unwrap();
        assert!(new.recovery.is_none());
        let sealed = v.encrypt_as("next\n", None, Some(&new.id), true).unwrap();
        assert!(Vault::with_recovery(&recovery, &sealed).is_ok());
        assert_eq!(
            Vault::with_recovery(&recovery_text(&theirs), &sealed).err(),
            Some(LockError::Wrong)
        );
        // The swapped key itself is sealed again to the kept recovery key.
        let again = v.encrypt("body 2\n", Some(&swapped)).unwrap();
        assert!(Vault::with_recovery(&recovery, &again).is_ok());
        assert!(Vault::with_recovery(&recovery_text(&theirs), &again).is_err());
        // A pin that is not a usable key is not read.
        let bad = dir.join("bad");
        std::fs::write(&bad, "00".repeat(32)).unwrap();
        assert!(read_pin(&bad).is_none());
        std::fs::write(&bad, format!("zz{}", "11".repeat(31))).unwrap();
        assert!(read_pin(&bad).is_none());
        // --new-recovery: the next key makes another recovery key, kept.
        let mut w = Vault::default();
        w.pin_to(pin.clone());
        w.drop_recovery();
        let made = w.new_key_with("x", "", true, FAST).unwrap();
        let other = made.recovery.unwrap();
        let t = w.encrypt_as("x\n", None, Some(&made.id), true).unwrap();
        assert!(Vault::with_recovery(&other, &t).is_ok());
        assert_ne!(read_pin(&pin), v.rec_pub);
        // Shut keeps the pin.
        v.shut();
        assert!(v.has_recovery() && !v.is_open());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn small_order_ephemeral_key_is_damaged() {
        let NewLock {
            mut vault,
            recovery,
        } = Vault::create_with("pw", FAST).unwrap();
        let locked = vault.encrypt("body\n", None).unwrap();
        // u = 0 is of small order: the shared secret would be all zeros.
        let zero = tampered(&locked, |b, h| {
            let at = h.slot_at() + SLOT + 32;
            b[at..at + 32].fill(0);
        });
        assert_eq!(
            Vault::with_recovery(&recovery, &zero).err(),
            Some(LockError::Damaged)
        );
        assert!(Vault::with_recovery(&recovery, &locked).is_ok());
    }

    #[test]
    fn round_trip_and_wrong_password() {
        let NewLock {
            mut vault,
            recovery,
        } = Vault::create_with("비밀 1234", FAST).unwrap();
        let text = "# 통장\n\n- 번호 123\n";
        let locked = vault.encrypt(text, None).unwrap();
        assert!(is_locked(&locked));
        assert!(locked.starts_with(MARK2));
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
    fn a_changed_header_title_or_body_does_not_open() {
        let NewLock { mut vault, .. } = Vault::create_with("pw", FAST).unwrap();
        let locked = vault.encrypt("# 제목\nsecret", None).unwrap();
        let p = decode(&locked).unwrap();
        let mut bytes = p.bytes.clone();
        let h = Head::parse(&p.bytes).unwrap().end;
        for at in [5, h - 3, bytes.len() - 1] {
            bytes[at] ^= 1;
            assert!(vault.decrypt(&encode(&bytes, "제목")).is_err(), "byte {at}");
            bytes[at] ^= 1;
        }
        assert_eq!(
            vault.decrypt(&encode(&bytes, "제목")).unwrap(),
            "# 제목\nsecret"
        );
        // v2 seals the title line: another title does not open.
        assert_eq!(
            vault.decrypt(&encode(&bytes, "다른 제목")).err(),
            Some(LockError::Damaged)
        );
        assert_eq!(
            vault.decrypt(&format!("{MARK}\n!!!\n")).err(),
            Some(LockError::Damaged)
        );
        assert!(!is_locked("# glasslet-lock\n"));
        // A changed recovery wrap: the password still unwraps the key, but
        // the text's tag fails, so the key is not taken (nor its wraps).
        let at = Head::parse(&p.bytes).unwrap().wraps - 3;
        bytes[at] ^= 1;
        let bad = encode(&bytes, "제목");
        assert_eq!(
            Vault::with_password("pw", &bad).err(),
            Some(LockError::Damaged)
        );
        // Saving over a text that does not open is refused, not re-keyed.
        let NewLock {
            vault: mut other, ..
        } = Vault::create_with("pw", FAST).unwrap();
        assert!(other.encrypt("new", Some(&bad)).is_err());
    }

    /// A v1 text as 0.4 wrote it.
    fn v1_text(password: &str, rec: &[u8; 20], plain: &str, title: &str) -> String {
        let id: [u8; ID] = random();
        let key = Zeroizing::new(random::<32>());
        let mut w = MAGIC.to_vec();
        w.extend_from_slice(&id);
        let aad = w.clone();
        w.extend_from_slice(&password_slot(password, &key, &aad, FAST).unwrap());
        let salt: [u8; SALT] = random();
        let nonce: [u8; NONCE] = random();
        let kek = kdf(rec, &salt, FAST).unwrap();
        for v in [FAST.0, FAST.1, FAST.2] {
            w.extend_from_slice(&v.to_le_bytes());
        }
        w.extend_from_slice(&salt);
        w.extend_from_slice(&nonce);
        w.extend_from_slice(&seal(&kek, &nonce, key.as_ref(), &aad));
        let bn: [u8; NONCE] = random();
        w.extend_from_slice(&bn);
        let sealed = seal(&key, &bn, plain.as_bytes(), &w.clone());
        w.extend_from_slice(&sealed);
        encode(&w, title)
    }

    #[test]
    fn v1_texts_open_stay_v1_and_share_the_password() {
        let rec: [u8; 20] = random();
        let a = v1_text("pw", &rec, "from a", "가");
        let b = v1_text("pw", &rec, "from b", "");
        assert!(a.starts_with(MARK));
        let mut v = Vault::with_password("pw", &a).unwrap();
        // A second v1 key opens by the same password (two devices).
        assert_eq!(v.decrypt(&b).unwrap(), "from b");
        assert_eq!(v.keys().len(), 2);
        // Saved again it stays v1 with its key; the title line is not sealed.
        let saved = v.encrypt("edited", Some(&a)).unwrap();
        assert!(saved.starts_with(MARK));
        assert_eq!(key_id(&saved), key_id(&a));
        // The v1 recovery key opens it.
        let mut r = Vault::with_recovery(&recovery_text(&rec), &a).unwrap();
        assert_eq!(r.decrypt(&a).unwrap(), "from a");
        // Hiding a v1 key hides every v1 key and the password.
        let id = key_id(&a).unwrap();
        assert_eq!(v.forget(&id).len(), 2);
        assert_eq!(v.decrypt(&b).err(), Some(LockError::Closed));
    }

    #[test]
    fn keys_are_apart() {
        let NewLock {
            mut vault,
            recovery,
        } = Vault::create_with("one", FAST).unwrap();
        let a = vault.encrypt("A", None).unwrap();
        // A second key: no second recovery key (one for all).
        let k2 = vault.new_key_with("two", "은행", false, FAST).unwrap();
        assert!(k2.recovery.is_none());
        let b = vault.encrypt_as("B", None, Some(&k2.id), true).unwrap();
        assert_eq!(key_info(&b).unwrap().name, "은행");
        // Each password opens its own key only.
        let mut only_a = Vault::with_password("one", &a).unwrap();
        assert_eq!(only_a.decrypt(&b).err(), Some(LockError::NoKey));
        assert_eq!(
            Vault::with_password("one", &b).err(),
            Some(LockError::Wrong)
        );
        // The one recovery key opens both.
        assert!(Vault::with_recovery(&recovery, &a).is_ok());
        assert_eq!(
            Vault::with_recovery(&recovery, &b)
                .unwrap()
                .decrypt(&b)
                .unwrap(),
            "B"
        );
        // Hiding one key leaves the other open.
        vault.forget(&k2.id);
        assert_eq!(vault.decrypt(&a).unwrap(), "A");
        assert!(vault.decrypt(&b).is_err());
    }

    #[test]
    fn new_keys_need_a_known_recovery_key() {
        let NewLock { mut vault, .. } = Vault::create_with("one", FAST).unwrap();
        let a = vault.encrypt("A", None).unwrap();
        // Opened on another device by password: its recovery key is known.
        let mut other = Vault::with_password("one", &a).unwrap();
        assert!(other.has_recovery());
        assert!(
            other
                .new_key_with("x", "", false, FAST)
                .unwrap()
                .recovery
                .is_none()
        );
        // Nothing open: a new key asks for a new recovery key.
        let mut empty = Vault::default();
        assert_eq!(
            empty.new_key_with("x", "", false, FAST).err(),
            Some(LockError::NoRecovery)
        );
    }

    #[test]
    fn a_password_change_is_a_new_key() {
        let NewLock {
            mut vault,
            recovery,
        } = Vault::create_with("old", FAST).unwrap();
        let id = vault.current().unwrap();
        vault.rename_key(&id, "가족").unwrap();
        let a = vault.encrypt("A", None).unwrap();
        assert_eq!(key_info(&a).unwrap().name, "가족");
        assert!(vault.password_opens(&id, "old"));
        let n = vault.change_password_with(&id, "new", false, FAST).unwrap();
        assert_ne!(n.id, id);
        let moved = vault.encrypt_as("A", None, Some(&n.id), true).unwrap();
        assert_eq!(key_info(&moved).unwrap().name, "가족");
        assert!(Vault::with_password("new", &moved).is_ok());
        assert!(Vault::with_password("old", &moved).is_err());
        assert!(Vault::with_recovery(&recovery, &moved).is_ok());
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
        // Only the ids asked for.
        let k2 = vault.new_key_with("x", "", false, FAST).unwrap();
        assert_eq!(vault.export_keys_of(Some(&[k2.id])).len(), ID + 32);
    }

    #[test]
    fn a_key_check_opens_by_its_password() {
        let NewLock { mut vault, .. } = Vault::create_with("board", FAST).unwrap();
        let id = vault.current().unwrap();
        let check = vault.key_check(&id).unwrap();
        let b64 = check_to_b64(&check).unwrap();
        let back = check_from_b64(&b64).unwrap();
        let mut v = Vault::with_password("board", &back).unwrap();
        assert!(v.is_key_open(&id));
        assert_eq!(v.decrypt(&back).unwrap(), "");
        assert!(check_from_b64("QUJD").is_none());
    }

    #[test]
    fn names_are_one_short_line() {
        assert_eq!(clean_name("  은행\n 카드  "), "은행 카드");
        assert!(clean_name(&"가".repeat(100)).len() <= NAME_MAX);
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
