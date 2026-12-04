//! Encryption of saved clips: one random clip key, kept on disk only in a locked form.
//!
//! The clip key seals each clip's words, pictures and program name with XChaCha20-Poly1305.
//! It is locked either with the Windows account (DPAPI, so no password is asked) or with a
//! password stretched by Argon2id. While PasteHistory is locked the clip key isn't in memory.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::Aead;
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use zeroize::{Zeroize, Zeroizing};

/// Starts every sealed value, so it can never be mistaken for a plain picture or text.
const MAGIC: &[u8; 4] = b"PHX1";
const NONCE: usize = 24;
pub const KEY_LEN: usize = 32;
const SALT_LEN: usize = 16;
/// Argon2id cost: 64 MiB and three passes, about half a second on a recent PC.
pub const DEFAULT_COST: Cost = Cost {
    mem_kib: 64 * 1024,
    passes: 3,
};

/// How the clip key is locked on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Off,
    Windows,
    Password,
}

impl Method {
    pub fn num(self) -> i64 {
        match self {
            Method::Off => 0,
            Method::Windows => 1,
            Method::Password => 2,
        }
    }
    pub fn from_num(n: i64) -> Method {
        match n {
            1 => Method::Windows,
            2 => Method::Password,
            _ => Method::Off,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cost {
    pub mem_kib: u32,
    pub passes: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum VaultError {
    /// The password, or the Windows account, doesn't open this history.
    WrongKey,
    /// Windows or the random-number source failed.
    System(String),
}

impl std::fmt::Display for VaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VaultError::WrongKey => f.write_str("That password doesn't open this history"),
            VaultError::System(e) => f.write_str(e),
        }
    }
}

/// The clip key. Wiped from memory when dropped.
pub struct ClipKey {
    key: Zeroizing<[u8; KEY_LEN]>,
    cipher: XChaCha20Poly1305,
}

impl ClipKey {
    pub fn new() -> Result<ClipKey, VaultError> {
        let mut k = Zeroizing::new([0u8; KEY_LEN]);
        random(&mut *k)?;
        Ok(ClipKey::from_bytes(k))
    }

    fn from_bytes(key: Zeroizing<[u8; KEY_LEN]>) -> ClipKey {
        let cipher = XChaCha20Poly1305::new(&(*key).into());
        ClipKey { key, cipher }
    }

    fn from_slice(b: &[u8]) -> Result<ClipKey, VaultError> {
        let mut k = Zeroizing::new([0u8; KEY_LEN]);
        if b.len() != KEY_LEN {
            return Err(VaultError::WrongKey);
        }
        k.copy_from_slice(b);
        Ok(ClipKey::from_bytes(k))
    }

    /// `MAGIC`, a fresh nonce, then the sealed bytes.
    pub fn seal(&self, plain: &[u8]) -> Vec<u8> {
        seal_with(&self.cipher, plain)
    }

    /// `None` when the bytes weren't sealed with this key or were changed.
    pub fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        open_with(&self.cipher, sealed)
    }

    /// A key for telling clips apart without showing what they hold.
    pub fn hash_salt(&self) -> &[u8] {
        &self.key[..]
    }
}

pub fn is_sealed(b: &[u8]) -> bool {
    b.len() > MAGIC.len() + NONCE && b.starts_with(MAGIC)
}

fn seal_with(c: &XChaCha20Poly1305, plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; NONCE];
    // Without fresh randomness nothing may be sealed; this only fails if Windows can't give it.
    if random(&mut nonce).is_err() {
        // A fixed nonce would be unsafe, so the time and a counter stand in, never repeating.
        fallback_nonce(&mut nonce);
    }
    let nonce = XNonce::from(nonce);
    let body = c.encrypt(&nonce, plain).unwrap_or_default();
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE + body.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    out
}

fn open_with(c: &XChaCha20Poly1305, sealed: &[u8]) -> Option<Vec<u8>> {
    if !is_sealed(sealed) {
        return None;
    }
    let (nonce, body) = sealed[MAGIC.len()..].split_at(NONCE);
    let nonce = XNonce::try_from(nonce).ok()?;
    c.decrypt(&nonce, body).ok()
}

fn fallback_nonce(n: &mut [u8; NONCE]) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    n[..16].copy_from_slice(&t.to_le_bytes());
    n[16..].copy_from_slice(&COUNT.fetch_add(1, Ordering::Relaxed).to_le_bytes());
}

fn random(b: &mut [u8]) -> Result<(), VaultError> {
    getrandom::fill(b).map_err(|e| VaultError::System(format!("No random numbers: {e}")))
}

/// The clip key locked with a password: what is saved, never the password itself.
pub struct PasswordLock {
    pub salt: Vec<u8>,
    pub cost: Cost,
    pub sealed: Vec<u8>,
}

fn stretch(password: &str, salt: &[u8], cost: Cost) -> Result<XChaCha20Poly1305, VaultError> {
    let params = Params::new(cost.mem_kib, cost.passes, 1, Some(KEY_LEN))
        .map_err(|e| VaultError::System(e.to_string()))?;
    let mut k = Zeroizing::new([0u8; KEY_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut *k)
        .map_err(|e| VaultError::System(e.to_string()))?;
    Ok(XChaCha20Poly1305::new(&(*k).into()))
}

pub fn lock_with_password(
    key: &ClipKey,
    password: &str,
    cost: Cost,
) -> Result<PasswordLock, VaultError> {
    let mut salt = vec![0u8; SALT_LEN];
    random(&mut salt)?;
    let c = stretch(password, &salt, cost)?;
    Ok(PasswordLock {
        sealed: seal_with(&c, &key.key[..]),
        salt,
        cost,
    })
}

pub fn open_with_password(lock: &PasswordLock, password: &str) -> Result<ClipKey, VaultError> {
    let c = stretch(password, &lock.salt, lock.cost)?;
    let mut raw = Zeroizing::new(open_with(&c, &lock.sealed).ok_or(VaultError::WrongKey)?);
    let key = ClipKey::from_slice(&raw);
    raw.zeroize();
    key
}

/// The clip key locked with the Windows account (DPAPI): only this user on this PC opens it.
pub fn lock_with_windows(key: &ClipKey) -> Result<Vec<u8>, VaultError> {
    dpapi::protect(&key.key[..])
}

pub fn open_with_windows(sealed: &[u8]) -> Result<ClipKey, VaultError> {
    let raw = Zeroizing::new(dpapi::unprotect(sealed)?);
    ClipKey::from_slice(&raw)
}

mod dpapi {
    use super::VaultError;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: b.len() as u32,
            pbData: b.as_ptr() as *mut u8,
        }
    }

    /// Copies what Windows handed back, wipes it and frees it.
    ///
    /// SAFETY: `out` must be a blob Windows allocated with LocalAlloc, or empty.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        if out.pbData.is_null() {
            return vec![];
        }
        // SAFETY: Windows wrote `cbData` bytes at `pbData`, and only this function frees them.
        unsafe {
            let s = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
            let v = s.to_vec();
            s.fill(0);
            LocalFree(out.pbData.cast());
            v
        }
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, VaultError> {
        let input = blob(plain);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: `input` points into `plain`, which outlives the call; Windows only reads it.
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        // SAFETY: on success Windows allocated `out`; on failure it is still empty.
        let v = unsafe { take(out) };
        if ok == 0 {
            return Err(VaultError::System(
                "Windows couldn't protect the key".into(),
            ));
        }
        Ok(v)
    }

    pub fn unprotect(sealed: &[u8]) -> Result<Vec<u8>, VaultError> {
        let input = blob(sealed);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: as in `protect`.
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        // SAFETY: as in `protect`.
        let v = unsafe { take(out) };
        if ok == 0 {
            return Err(VaultError::WrongKey);
        }
        Ok(v)
    }
}

/// Cheap enough for tests; real locks use DEFAULT_COST.
#[cfg(test)]
pub const TEST_COST: Cost = Cost {
    mem_kib: 64,
    passes: 1,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_bytes_open_again_and_only_with_their_key() {
        let k = ClipKey::new().expect("key");
        let s = k.seal(b"my bank PIN is 1234");
        assert!(is_sealed(&s));
        assert!(!s.windows(4).any(|w| w == b"1234"));
        assert_eq!(k.open(&s).as_deref(), Some(&b"my bank PIN is 1234"[..]));
        let other = ClipKey::new().expect("key");
        assert_eq!(other.open(&s), None);
    }

    #[test]
    fn the_same_text_seals_differently_each_time() {
        let k = ClipKey::new().expect("key");
        assert_ne!(k.seal(b"same"), k.seal(b"same"));
    }

    #[test]
    fn a_changed_byte_is_refused() {
        let k = ClipKey::new().expect("key");
        let mut s = k.seal(b"hello");
        let last = s.len() - 1;
        s[last] ^= 1;
        assert_eq!(k.open(&s), None);
    }

    #[test]
    fn plain_pictures_and_text_are_never_taken_for_sealed() {
        assert!(!is_sealed(b"\x89PNG\r\n\x1a\n...."));
        assert!(!is_sealed(b"PHX1"));
        assert!(!is_sealed(b"{\\rtf1"));
    }

    #[test]
    fn the_right_password_opens_the_key_and_a_wrong_one_doesnt() {
        let k = ClipKey::new().expect("key");
        let lock = lock_with_password(&k, "correct horse", TEST_COST).expect("lock");
        let back = open_with_password(&lock, "correct horse").expect("open");
        assert_eq!(back.open(&k.seal(b"x")).as_deref(), Some(&b"x"[..]));
        assert!(matches!(
            open_with_password(&lock, "wrong horse"),
            Err(VaultError::WrongKey)
        ));
    }

    #[test]
    fn the_windows_account_opens_its_own_lock() {
        let k = ClipKey::new().expect("key");
        let sealed = lock_with_windows(&k).expect("DPAPI");
        let back = open_with_windows(&sealed).expect("DPAPI");
        assert_eq!(back.open(&k.seal(b"y")).as_deref(), Some(&b"y"[..]));
        assert!(open_with_windows(b"not a DPAPI blob").is_err());
    }
}
