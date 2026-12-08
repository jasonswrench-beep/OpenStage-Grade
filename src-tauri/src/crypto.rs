// SPDX-License-Identifier: Apache-2.0
//! Encryption at rest. A course can be locked with a passphrase. Each piece of student data in the project file (names, IDs, emails,
//! file names, comments written for a student) and each student file in the originals folder is sealed on its own with AES-256-GCM.
//!
//! Keys: a random 256-bit course key seals the data. The passphrase never seals data directly: Argon2id stretches it into a key that
//! seals the course key, and only that sealed course key is stored (with the Argon2id settings and salt). Changing the passphrase reseals
//! the course key and leaves the data as it is. Nothing can open the course without the passphrase; there is no recovery.
//!
//! Each sealed value is a fresh 96-bit random nonce followed by the ciphertext and tag. The name of the field (such as "students.email")
//! is bound in as associated data, so a value moved to another field fails to open.

use crate::project::Result;
use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

/// Marks a sealed text value in the project file.
pub const TEXT_PREFIX: &str = "osg1:";
/// Marks a sealed student file on disk.
pub const FILE_MAGIC: &[u8] = b"OSGENC1\n";
/// The error text the window watches for to ask for the passphrase.
pub const NEEDS_PASSPHRASE: &str = "This course is locked. Enter its passphrase to open it.";
pub const WRONG_PASSPHRASE: &str = "That passphrase does not open this course. Check it and try again.";
/// The shortest passphrase accepted for a new lock.
pub const MIN_PASSPHRASE: usize = 10;

/// Argon2id settings stored with the course. Memory is in KiB.
#[cfg(not(test))]
const KDF: (u32, u32, u32) = (64 * 1024, 3, 1);
#[cfg(test)]
const KDF: (u32, u32, u32) = (1024, 1, 1);

/// What is stored in the project file's meta table: how to rebuild the passphrase key, and the sealed course key.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyBox {
    pub version: u32,
    pub kdf: String,
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    pub salt: String,
    /// The course key sealed with the passphrase key, base64.
    pub sealed_key: String,
}

pub struct Cipher {
    aead: Aes256Gcm,
}

impl std::fmt::Debug for Cipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cipher")
    }
}

pub(crate) fn random<const N: usize>() -> [u8; N] {
    use aes_gcm::aead::rand_core::RngCore;
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

fn passphrase_key(pass: &str, salt: &[u8], m: u32, t: u32, p: u32) -> Result<Zeroizing<[u8; 32]>> {
    let params = argon2::Params::new(m, t, p, Some(32)).map_err(|e| format!("The lock settings are not valid: {e}"))?;
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    a.hash_password_into(pass.as_bytes(), salt, out.as_mut()).map_err(|e| format!("The passphrase could not be processed: {e}"))?;
    Ok(out)
}

impl Cipher {
    fn from_key(key: &[u8; 32]) -> Cipher {
        Cipher { aead: Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key)) }
    }

    /// A new course key, and the key box that stores it under `pass`.
    pub fn create(pass: &str) -> Result<(Cipher, KeyBox)> {
        if pass.chars().count() < MIN_PASSPHRASE {
            return Err(format!("Use a passphrase of at least {MIN_PASSPHRASE} characters. A short sentence works well."));
        }
        let course_key = Zeroizing::new(random::<32>());
        let kb = Self::seal_key(&course_key, pass)?;
        Ok((Cipher::from_key(&course_key), kb))
    }

    fn seal_key(course_key: &[u8; 32], pass: &str) -> Result<KeyBox> {
        let salt = random::<16>();
        let (m, t, p) = KDF;
        let pk = passphrase_key(pass, &salt, m, t, p)?;
        let sealed = Cipher::from_key(&pk).seal(b"course-key", course_key)?;
        Ok(KeyBox { version: 1, kdf: "argon2id".into(), memory_kib: m, iterations: t, parallelism: p, salt: B64.encode(salt), sealed_key: B64.encode(sealed) })
    }

    /// Opens the course key in `kb` with `pass`.
    pub fn unlock(kb: &KeyBox, pass: &str) -> Result<(Cipher, Zeroizing<[u8; 32]>)> {
        if kb.version != 1 || kb.kdf != "argon2id" {
            return Err("This course was locked by a newer OpenStage Grade. Update the app to open it.".into());
        }
        let salt = B64.decode(&kb.salt).map_err(|_| "The course's lock record is damaged.")?;
        let sealed = B64.decode(&kb.sealed_key).map_err(|_| "The course's lock record is damaged.")?;
        let pk = passphrase_key(pass, &salt, kb.memory_kib, kb.iterations, kb.parallelism)?;
        let key = Cipher::from_key(&pk).open(b"course-key", &sealed).map_err(|_| WRONG_PASSPHRASE.to_string())?;
        let key: Zeroizing<[u8; 32]> = Zeroizing::new(key.as_slice().try_into().map_err(|_| "The course's lock record is damaged.")?);
        Ok((Cipher::from_key(&key), key))
    }

    /// A new key box for the same course key under a new passphrase.
    pub fn rekey(kb: &KeyBox, old: &str, new: &str) -> Result<KeyBox> {
        if new.chars().count() < MIN_PASSPHRASE {
            return Err(format!("Use a passphrase of at least {MIN_PASSPHRASE} characters. A short sentence works well."));
        }
        let (_, key) = Cipher::unlock(kb, old)?;
        Self::seal_key(&key, new)
    }

    pub fn seal(&self, aad: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let ct = self.aead.encrypt(&nonce, Payload { msg: plain, aad }).map_err(|_| "Encryption failed.".to_string())?;
        let mut out = nonce.to_vec();
        out.extend_from_slice(&ct);
        Ok(out)
    }

    pub fn open(&self, aad: &[u8], data: &[u8]) -> Result<Vec<u8>> {
        if data.len() < 12 + 16 {
            return Err("A locked value is damaged.".into());
        }
        let (n, ct) = data.split_at(12);
        self.aead.decrypt(Nonce::from_slice(n), Payload { msg: ct, aad }).map_err(|_| "A locked value could not be opened; the course file may be damaged.".to_string())
    }

    /// A text value sealed for storage in the field named `field`.
    pub fn seal_text(&self, field: &str, s: &str) -> Result<String> {
        Ok(format!("{TEXT_PREFIX}{}", B64.encode(self.seal(field.as_bytes(), s.as_bytes())?)))
    }

    /// The text of a value sealed by `seal_text`. A value without the marker is returned as it is.
    pub fn open_text(&self, field: &str, s: &str) -> Result<String> {
        match s.strip_prefix(TEXT_PREFIX) {
            Some(b) => {
                let raw = B64.decode(b).map_err(|_| "A locked value is damaged.".to_string())?;
                String::from_utf8(self.open(field.as_bytes(), &raw)?).map_err(|_| "A locked value is damaged.".to_string())
            }
            None => Ok(s.to_string()),
        }
    }

    /// The bytes of a student file sealed for the disk.
    pub fn seal_file(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        let mut out = FILE_MAGIC.to_vec();
        out.extend(self.seal(b"work-file", bytes)?);
        Ok(out)
    }

    pub fn open_file(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        match bytes.strip_prefix(FILE_MAGIC) {
            Some(rest) => self.open(b"work-file", rest),
            None => Ok(bytes.to_vec()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_and_passphrase_change() {
        let (c, kb) = Cipher::create("correct horse battery").unwrap();
        let sealed = c.seal_text("students.name", "Ada Quill").unwrap();
        assert!(sealed.starts_with(TEXT_PREFIX) && !sealed.contains("Ada"));
        // Same text twice seals differently (fresh nonce).
        assert_ne!(sealed, c.seal_text("students.name", "Ada Quill").unwrap());
        assert_eq!(c.open_text("students.name", &sealed).unwrap(), "Ada Quill");
        // Moved to another field, it does not open.
        assert!(c.open_text("students.email", &sealed).is_err());
        assert_eq!(Cipher::unlock(&kb, "wrong passphrase!").unwrap_err(), WRONG_PASSPHRASE);
        let kb2 = Cipher::rekey(&kb, "correct horse battery", "a new longer passphrase").unwrap();
        assert!(Cipher::unlock(&kb2, "correct horse battery").is_err());
        let (c2, _) = Cipher::unlock(&kb2, "a new longer passphrase").unwrap();
        assert_eq!(c2.open_text("students.name", &sealed).unwrap(), "Ada Quill");
        let f = c2.seal_file(b"%PDF-1.7 hello").unwrap();
        assert_eq!(c.open_file(&f).unwrap(), b"%PDF-1.7 hello");
        assert!(Cipher::create("short").is_err());
    }
}
