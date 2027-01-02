//! Versioned authenticated envelopes shared by backups and sync.
use crate::Result;
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD, Engine};
use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305, XNonce,
};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use story_core::StoryCoreError::{self, Domain};
use zeroize::Zeroizing;

pub const OVERHEAD: usize = 47;
pub const MEMORY: u32 = 65536;
pub const ITERATIONS: u32 = 3;
pub const PARALLELISM: u32 = 1;
const POLICY: StoryCoreError = Domain("SYNC_CRYPTO_POLICY_VIOLATION");
const DECRYPT: StoryCoreError = Domain("SYNC_DECRYPT_FAILED");

#[derive(Clone, Copy)]
#[repr(u8)]
pub enum Kind {
    Bundle = 1,
    Blob = 2,
    Backup = 3,
    KeyCheck = 4,
}

pub fn salt_b64() -> String {
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    STANDARD.encode(salt)
}

pub fn validate_kdf(salt_b64: &str, m: u32, t: u32, p: u32) -> Result<[u8; 16]> {
    if !(MEMORY..=262144).contains(&m)
        || !(ITERATIONS..=10).contains(&t)
        || !(1..=4).contains(&p)
        || salt_b64.len() != 24
    {
        return Err(POLICY);
    }
    STANDARD
        .decode(salt_b64)
        .map_err(|_| POLICY)?
        .try_into()
        .map_err(|_| POLICY)
}

pub struct Keys {
    subkeys: [Zeroizing<[u8; 32]>; 4],
    pub fingerprint: String,
}

impl Keys {
    pub fn derive(pass: &str, salt_b64: &str, m: u32, t: u32, p: u32) -> Result<Self> {
        let salt = validate_kdf(salt_b64, m, t, p)?;
        let params = Params::new(m, t, p, Some(32)).map_err(|_| POLICY)?;
        let mut master = Zeroizing::new([0; 32]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(pass.as_bytes(), &salt, master.as_mut())
            .map_err(|_| POLICY)?;
        Ok(Self::from_master(&master))
    }

    fn from_master(master: &[u8; 32]) -> Self {
        let digest = |label: &str| {
            Sha256::new()
                .chain_update(b"sandcastle-v3-e2ee-")
                .chain_update(label)
                .chain_update([0])
                .chain_update(master)
                .finalize()
        };
        Self {
            fingerprint: format!("{:x}", digest("key-fp"))[..16].to_string(),
            subkeys: ["bundle", "blob", "backup", "keycheck"]
                .map(|label| Zeroizing::new(digest(label).into())),
        }
    }

    fn cipher(&self, kind: Kind) -> XChaCha20Poly1305 {
        XChaCha20Poly1305::new((&*self.subkeys[kind as usize - 1]).into())
    }
    pub fn seal(&self, kind: Kind, aad: &[u8], plain: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0u8; 24];
        OsRng.fill_bytes(&mut nonce);
        let mut bytes = Vec::with_capacity(plain.len().checked_add(OVERHEAD).ok_or(POLICY)?);
        bytes.extend_from_slice(b"SCE2\x01\x00");
        bytes.push(kind as u8);
        bytes.extend_from_slice(&nonce);
        bytes.extend_from_slice(
            &self
                .cipher(kind)
                .encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad })
                .map_err(|_| POLICY)?,
        );
        Ok(bytes)
    }
    pub fn open(&self, kind: Kind, aad: &[u8], bytes: &[u8]) -> Result<Vec<u8>> {
        if bytes.len() < OVERHEAD || &bytes[..6] != b"SCE2\x01\x00" || bytes[6] != kind as u8 {
            return Err(DECRYPT);
        }
        self.cipher(kind)
            .decrypt(
                XNonce::from_slice(&bytes[7..31]),
                Payload {
                    msg: &bytes[31..],
                    aad,
                },
            )
            .map_err(|_| DECRYPT)
    }
}

pub(crate) async fn sync_keys(
    pass: Zeroizing<String>,
    salt: String,
    m: u32,
    t: u32,
    p: u32,
) -> Result<Keys> {
    validate_kdf(&salt, m, t, p)?;
    tokio::task::spawn_blocking(move || Keys::derive(&pass, &salt, m, t, p))
        .await
        .map_err(|_| POLICY)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn production_kdf_and_authenticated_envelope() {
        let salt = salt_b64();
        for (m, t, p) in [
            (65535, 3, 1),
            (65536, 2, 1),
            (65536, 3, 0),
            (262145, 3, 1),
            (65536, 11, 1),
            (65536, 3, 5),
        ] {
            assert!(Keys::derive("pw", &salt, m, t, p).is_err());
        }
        assert!(Keys::derive("pw", "", 65536, 3, 1).is_err());
        let keys = Keys::derive("pw", &salt, 65536, 3, 1).unwrap();
        let mut bytes = keys.seal(Kind::Blob, b"path", b"content").unwrap();
        assert_eq!(&bytes[..7], b"SCE2\x01\x00\x02");
        assert_eq!(keys.open(Kind::Blob, b"path", &bytes).unwrap(), b"content");
        assert!(keys.open(Kind::Blob, b"other", &bytes).is_err());
        bytes[6] = 1;
        assert!(keys.open(Kind::Bundle, b"path", &bytes).is_err());
        bytes[6] = 2;
        bytes[10] ^= 1;
        assert!(keys.open(Kind::Blob, b"path", &bytes).is_err());
    }
}
