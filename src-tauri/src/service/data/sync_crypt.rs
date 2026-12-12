//! 동기화 암호화 (ADR-011 ⑤ "암호화는 선택·기본 꺼짐", 2026-12-10).
//!
//! 사용자가 정한 동기화 비밀번호가 있으면 저장소(구글 드라이브·폴더)에 올리는 파일을 모두 암호화한다 —
//! 기기 묶음(`devices/…`)과 파일 내용(`blobs/…`) 둘 다. 비밀번호가 없으면 지금처럼 그대로 올린다.
//!
//! - **비밀번호**는 OS 키 저장소에만 둔다(`sync:passphrase`, 기기마다 따로 넣는다). 잃으면 암호화된 파일은 못 연다.
//! - **키**: Argon2id(비밀번호, 소금 16바이트) → 32바이트. 소금은 기기마다 한 번 만들어 비밀번호와 같이 저장한다 —
//!   파일마다 키를 새로 만들면 파일 수천 개에 Argon2를 수천 번 돌게 되므로. 다른 기기의 파일은 그 기기의 소금으로 한 번
//!   키를 만들어 기억해 둔다(기기 수만큼).
//! - **파일 모양**: `MAGIC(8) | 소금(16) | nonce 앞부분(19) | 조각…`. 조각은 평문 64KiB마다 XChaCha20-Poly1305로 따로 봉하고
//!   nonce는 `앞부분 | 조각 번호(u32 BE) | 마지막이면 1`(STREAM 방식). 머리(앞의 43바이트)를 조각마다 AAD로 넣어
//!   머리를 바꾸거나, 조각 순서를 바꾸거나, 끝을 잘라 내면 열 때 실패한다.
//! - 받는 쪽은 앞 8바이트로 암호화 여부를 안다. 암호화되지 않은 파일은 비밀번호가 있어도 그대로 받는다
//!   (켜기 전에 올라간 파일·아직 비밀번호를 넣지 않은 기기의 묶음). 암호화된 파일을 비밀번호 없이 받으면 멈추고 알린다.
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::Path,
    sync::{Arc, Mutex},
};

use base64::Engine;
use chacha20poly1305::{
    aead::{Aead, Generate, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use serde::{Deserialize, Serialize};

use super::{
    archive,
    sync_target::{RemoteEntry, SyncTarget},
};
use crate::error::{AppError, ErrorCode, Result};

const MAGIC: &[u8; 8] = b"SCSYNCE1";
const SALT_LEN: usize = 16;
const PREFIX_LEN: usize = 19;
const HEADER_LEN: usize = MAGIC.len() + SALT_LEN + PREFIX_LEN;
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
pub const MIN_PASSPHRASE_CHARS: usize = 8;

const SECRET_KEY: &str = "sync:passphrase";

pub const ERR_NEEDS_PASSPHRASE: &str = "동기화 파일이 암호화되어 있습니다. 설정 > 동기화에서 동기화 비밀번호를 넣어 주세요";
pub const ERR_WRONG_PASSPHRASE: &str = "동기화 비밀번호가 맞지 않거나 파일이 손상되었습니다";
pub const ERR_TOO_SHORT: &str = "동기화 비밀번호는 8자 이상이어야 합니다";

type Key = [u8; 32];

fn wrong() -> AppError {
    AppError::archive(ErrorCode::ArchiveInvalid, ERR_WRONG_PASSPHRASE)
}

fn derive(passphrase: &str, salt: &[u8; SALT_LEN]) -> Result<Key> {
    // 64MiB·3회: PC 약 0.1초, 폰 약 0.5초. 기기마다 한 번씩만 돈다
    #[cfg(not(test))]
    let (m_cost, t_cost) = (64 * 1024, 3);
    #[cfg(test)] // 시험(디버그 빌드)에서는 가볍게
    let (m_cost, t_cost) = (1024, 1);
    let params = argon2::Params::new(m_cost, t_cost, 1, Some(32)).map_err(|e| AppError::internal(format!("Argon2 설정: {e}")))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = [0u8; 32];
    argon
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::internal(format!("동기화 키를 만들지 못함: {e}")))?;
    Ok(key)
}

fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    let mut filled = 0;
    while filled < N {
        let n: [u8; 24] = XNonce::generate().into();
        let take = (N - filled).min(n.len());
        out[filled..filled + take].copy_from_slice(&n[..take]);
        filled += take;
    }
    out
}

/// 키 저장소에 두는 모양
#[derive(Serialize, Deserialize)]
struct Saved {
    passphrase: String,
    salt: String,
}

/// 동기화 비밀번호로 만든 키들
pub struct SyncCrypt {
    passphrase: String,
    salt: [u8; SALT_LEN],
    key: Key,
    /// 다른 기기 소금 → 키
    others: Mutex<HashMap<[u8; SALT_LEN], Key>>,
}

impl SyncCrypt {
    /// 비밀번호와 이 기기의 소금으로 (Argon2를 한 번 돈다 — blocking 스레드에서)
    pub fn new(passphrase: &str, salt: [u8; SALT_LEN]) -> Result<Self> {
        Ok(Self {
            passphrase: passphrase.to_string(),
            salt,
            key: derive(passphrase, &salt)?,
            others: Mutex::new(HashMap::new()),
        })
    }

    fn key_for(&self, salt: &[u8; SALT_LEN]) -> Result<Key> {
        if *salt == self.salt {
            return Ok(self.key);
        }
        if let Some(k) = self.others.lock().ok().and_then(|m| m.get(salt).copied()) {
            return Ok(k);
        }
        let k = derive(&self.passphrase, salt)?;
        if let Ok(mut m) = self.others.lock() {
            m.insert(*salt, k);
        }
        Ok(k)
    }

    /// `src`를 암호화해 `dst`에 쓴다
    pub fn encrypt_file(&self, src: &Path, dst: &Path) -> Result<()> {
        let mut input = std::io::BufReader::new(std::fs::File::open(src)?);
        let mut out = std::io::BufWriter::new(std::fs::File::create(dst)?);
        self.encrypt_stream(&mut input, std::fs::metadata(src)?.len(), &mut out)?;
        out.flush()?;
        Ok(())
    }

    fn encrypt_stream(&self, input: &mut impl Read, len: u64, out: &mut impl Write) -> Result<()> {
        let prefix: [u8; PREFIX_LEN] = random();
        let mut header = Vec::with_capacity(HEADER_LEN);
        header.extend_from_slice(MAGIC);
        header.extend_from_slice(&self.salt);
        header.extend_from_slice(&prefix);
        out.write_all(&header)?;
        let cipher = XChaCha20Poly1305::new(&self.key.into());
        let chunks = len.div_ceil(CHUNK as u64).max(1);
        let mut buf = vec![0u8; CHUNK];
        for i in 0..chunks {
            let last = i + 1 == chunks;
            let want = if last { (len - i * CHUNK as u64) as usize } else { CHUNK };
            input.read_exact(&mut buf[..want])?;
            let nonce = nonce(&prefix, i, last)?;
            let sealed = cipher
                .encrypt(
                    &nonce,
                    Payload {
                        msg: &buf[..want],
                        aad: &header,
                    },
                )
                .map_err(|_| AppError::internal("동기화 파일을 암호화하지 못함"))?;
            out.write_all(&sealed)?;
        }
        Ok(())
    }

    /// 암호화된 `src`를 풀어 `dst`에 쓴다 (비밀번호가 틀렸거나 파일이 바뀌었으면 오류, `dst`는 지운다)
    pub fn decrypt_file(&self, src: &Path, dst: &Path) -> Result<()> {
        let len = std::fs::metadata(src)?.len();
        let mut input = std::io::BufReader::new(std::fs::File::open(src)?);
        let r = (|| {
            let mut out = std::io::BufWriter::new(std::fs::File::create(dst)?);
            self.decrypt_stream(&mut input, len, &mut out)?;
            out.flush()?;
            Ok(())
        })();
        if r.is_err() {
            let _ = std::fs::remove_file(dst);
        }
        r
    }

    fn decrypt_stream(&self, input: &mut impl Read, len: u64, out: &mut impl Write) -> Result<()> {
        if len < (HEADER_LEN + TAG) as u64 {
            return Err(wrong());
        }
        let mut header = [0u8; HEADER_LEN];
        input.read_exact(&mut header)?;
        if &header[..MAGIC.len()] != MAGIC {
            return Err(wrong());
        }
        let salt: [u8; SALT_LEN] = header[MAGIC.len()..MAGIC.len() + SALT_LEN].try_into().expect("길이 고정");
        let prefix: [u8; PREFIX_LEN] = header[MAGIC.len() + SALT_LEN..].try_into().expect("길이 고정");
        let cipher = XChaCha20Poly1305::new(&self.key_for(&salt)?.into());
        let body = len - HEADER_LEN as u64;
        let sealed_chunk = (CHUNK + TAG) as u64;
        let chunks = body.div_ceil(sealed_chunk);
        let mut buf = vec![0u8; CHUNK + TAG];
        for i in 0..chunks {
            let last = i + 1 == chunks;
            let want = if last { (body - i * sealed_chunk) as usize } else { CHUNK + TAG };
            if want < TAG {
                return Err(wrong());
            }
            input.read_exact(&mut buf[..want])?;
            let plain = cipher
                .decrypt(
                    &nonce(&prefix, i, last)?,
                    Payload {
                        msg: &buf[..want],
                        aad: &header,
                    },
                )
                .map_err(|_| wrong())?;
            out.write_all(&plain)?;
        }
        Ok(())
    }
}

fn nonce(prefix: &[u8; PREFIX_LEN], i: u64, last: bool) -> Result<XNonce> {
    let n = u32::try_from(i).map_err(|_| AppError::validation("동기화 파일이 너무 큼", None))?;
    let mut out = [0u8; 24];
    out[..PREFIX_LEN].copy_from_slice(prefix);
    out[PREFIX_LEN..PREFIX_LEN + 4].copy_from_slice(&n.to_be_bytes());
    out[23] = u8::from(last);
    Ok(out.into())
}

/// 파일이 동기화 암호화 모양인가 (앞 8바이트)
pub fn is_encrypted(path: &Path) -> Result<bool> {
    let mut head = [0u8; 8];
    let mut f = std::fs::File::open(path)?;
    let mut read = 0;
    while read < head.len() {
        match f.read(&mut head[read..])? {
            0 => return Ok(false),
            n => read += n,
        }
    }
    Ok(&head == MAGIC)
}

// ---- 키 저장소 ----

/// 저장된 동기화 비밀번호가 있는가 (화면 표시용 — 비밀번호 자체는 화면으로 보내지 않는다)
pub fn is_set() -> bool {
    crate::service::secret_store::SecretStore::exists(SECRET_KEY)
}

/// 동기화 비밀번호를 저장한다 (이 기기의 소금도 새로). 8자 미만이면 거부
pub fn save(passphrase: &str) -> Result<()> {
    if passphrase.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err(AppError::validation(ERR_TOO_SHORT, None));
    }
    let saved = Saved {
        passphrase: passphrase.to_string(),
        salt: base64::engine::general_purpose::STANDARD.encode(random::<SALT_LEN>()),
    };
    let json = serde_json::to_string(&saved).map_err(|e| AppError::internal(e.to_string()))?;
    crate::service::secret_store::SecretStore::set(SECRET_KEY, &json).map_err(|e| AppError::internal(format!("동기화 비밀번호를 저장하지 못함: {e}")))
}

/// 동기화 비밀번호를 지운다 (다음 동기화부터 암호화하지 않는다)
pub fn forget() -> Result<()> {
    if !is_set() {
        return Ok(());
    }
    crate::service::secret_store::SecretStore::delete(SECRET_KEY).map_err(|e| AppError::internal(format!("동기화 비밀번호를 지우지 못함: {e}")))
}

/// 저장된 비밀번호로 키를 만든다 (없으면 None — 암호화하지 않음)
pub async fn load() -> Result<Option<Arc<SyncCrypt>>> {
    let Ok(json) = crate::service::secret_store::SecretStore::get(SECRET_KEY) else {
        return Ok(None);
    };
    let saved: Saved = serde_json::from_str(&json).map_err(|e| AppError::internal(format!("저장된 동기화 비밀번호 모양이 이상함: {e}")))?;
    let salt: [u8; SALT_LEN] = base64::engine::general_purpose::STANDARD
        .decode(&saved.salt)
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| AppError::internal("저장된 동기화 소금 모양이 이상함"))?;
    let crypt = tokio::task::spawn_blocking(move || SyncCrypt::new(&saved.passphrase, salt))
        .await
        .map_err(|e| AppError::internal(e.to_string()))??;
    Ok(Some(Arc::new(crypt)))
}

// ---- 저장소 감싸기 ----

/// 올릴 때 암호화하고 받을 때 푸는 저장소 (비밀번호가 없으면 그대로 넘기되, 암호화된 파일을 받으면 멈춘다)
pub struct CryptTarget<T> {
    inner: T,
    crypt: Option<Arc<SyncCrypt>>,
}

impl<T> CryptTarget<T> {
    pub fn new(inner: T, crypt: Option<Arc<SyncCrypt>>) -> Self {
        Self { inner, crypt }
    }
}

async fn blocking<R: Send + 'static>(f: impl FnOnce() -> Result<R> + Send + 'static) -> Result<R> {
    tokio::task::spawn_blocking(f).await.map_err(|e| AppError::internal(e.to_string()))?
}

impl<T: SyncTarget> SyncTarget for CryptTarget<T> {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }

    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>> {
        self.inner.list(prefix).await
    }

    async fn get(&self, name: &str, dest: &Path) -> Result<()> {
        self.inner.get(name, dest).await?;
        let dest_buf = dest.to_path_buf();
        if !blocking(move || is_encrypted(&dest_buf)).await? {
            return Ok(());
        }
        let Some(crypt) = self.crypt.clone() else {
            let _ = std::fs::remove_file(dest);
            return Err(AppError::archive(ErrorCode::ArchiveInvalid, ERR_NEEDS_PASSPHRASE));
        };
        let sealed = dest.with_extension("sync-sealed");
        std::fs::rename(dest, &sealed)?;
        let (s, d) = (sealed.clone(), dest.to_path_buf());
        let r = blocking(move || crypt.decrypt_file(&s, &d)).await;
        let _ = std::fs::remove_file(&sealed);
        r
    }

    async fn put(&self, name: &str, src: &Path) -> Result<()> {
        let Some(crypt) = self.crypt.clone() else {
            return self.inner.put(name, src).await;
        };
        let tmp = archive::temp_file()?;
        let (s, d) = (src.to_path_buf(), tmp.path().to_path_buf());
        blocking(move || crypt.encrypt_file(&s, &d)).await?;
        self.inner.put(name, tmp.path()).await
    }

    async fn delete(&self, name: &str) -> Result<()> {
        self.inner.delete(name).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crypt(pass: &str, salt: u8) -> SyncCrypt {
        SyncCrypt::new(pass, [salt; SALT_LEN]).unwrap()
    }

    fn seal(c: &SyncCrypt, plain: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        c.encrypt_stream(&mut &plain[..], plain.len() as u64, &mut out).unwrap();
        out
    }

    fn open(c: &SyncCrypt, sealed: &[u8]) -> Result<Vec<u8>> {
        let mut out = vec![];
        c.decrypt_stream(&mut &sealed[..], sealed.len() as u64, &mut out)?;
        Ok(out)
    }

    #[test]
    fn round_trips_any_size_and_other_devices_with_the_same_passphrase_can_open() {
        let a = crypt("모래성 비밀번호", 1);
        let b = crypt("모래성 비밀번호", 2);
        for len in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK + 17] {
            let plain: Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
            let sealed = seal(&a, &plain);
            assert_eq!(&sealed[..8], MAGIC);
            if plain.len() >= 32 {
                assert!(!sealed.windows(32).any(|w| w == &plain[..32]), "평문이 그대로 보이면 안 됨");
            }
            assert_eq!(open(&a, &sealed).unwrap(), plain, "len {len}");
            assert_eq!(open(&b, &sealed).unwrap(), plain, "다른 기기(다른 소금)도 같은 비밀번호면 열림");
        }
        // 같은 내용도 매번 다르게 봉한다 (nonce 앞부분이 무작위)
        assert_ne!(seal(&a, b"same"), seal(&a, b"same"));
    }

    #[test]
    fn wrong_passphrase_tampering_truncation_and_reordering_are_refused() {
        let a = crypt("correct horse", 1);
        let plain: Vec<u8> = (0..(2 * CHUNK + 100)).map(|i| i as u8).collect();
        let sealed = seal(&a, &plain);

        let e = open(&crypt("wrong horse!", 1), &sealed).unwrap_err();
        assert!(e.to_string().contains(ERR_WRONG_PASSPHRASE), "{e}");

        let mut flipped = sealed.clone();
        flipped[HEADER_LEN + 5] ^= 1;
        assert!(open(&a, &flipped).is_err(), "본문 한 비트");
        let mut head = sealed.clone();
        head[MAGIC.len() + SALT_LEN] ^= 1;
        assert!(open(&a, &head).is_err(), "머리(nonce 앞부분)");

        // 조각 경계에서 끝을 잘라 내면 마지막 표시가 맞지 않아 실패
        let cut = &sealed[..HEADER_LEN + 2 * (CHUNK + TAG)];
        assert!(open(&a, cut).is_err(), "끝 잘라 내기");
        assert!(open(&a, &sealed[..sealed.len() - 1]).is_err(), "한 바이트 모자람");

        // 조각 순서 바꾸기
        let mut swapped = sealed[..HEADER_LEN].to_vec();
        swapped.extend_from_slice(&sealed[HEADER_LEN + CHUNK + TAG..HEADER_LEN + 2 * (CHUNK + TAG)]);
        swapped.extend_from_slice(&sealed[HEADER_LEN..HEADER_LEN + CHUNK + TAG]);
        swapped.extend_from_slice(&sealed[HEADER_LEN + 2 * (CHUNK + TAG)..]);
        assert!(open(&a, &swapped).is_err(), "조각 순서");
    }

    #[test]
    fn short_passphrases_are_refused() {
        assert!(save("1234567").unwrap_err().to_string().contains(ERR_TOO_SHORT));
    }

    /// 폴더 저장소로 두 기기: 올린 파일은 암호화돼 있고, 받는 쪽은 비밀번호가 있어야 연다.
    /// 켜기 전에 올라간 평문 파일은 그대로 받는다
    #[tokio::test]
    async fn crypt_target_seals_uploads_and_needs_the_passphrase_to_download() {
        let dir = tempfile::tempdir().unwrap();
        let folder = super::super::sync_target::FolderTarget::new(dir.path()).unwrap();
        let root = folder.root().to_path_buf();
        let a = CryptTarget::new(folder, Some(Arc::new(crypt("모래성 비밀번호", 1))));
        let src = dir.path().join("plain.txt");
        std::fs::write(&src, "바닷가 모래성 이야기").unwrap();
        a.put("blobs/x", &src).await.unwrap();
        let stored = std::fs::read(root.join("blobs/x")).unwrap();
        assert_eq!(&stored[..8], MAGIC);
        assert!(!String::from_utf8_lossy(&stored).contains("모래성"));

        let got = dir.path().join("got.txt");
        a.get("blobs/x", &got).await.unwrap();
        assert_eq!(std::fs::read_to_string(&got).unwrap(), "바닷가 모래성 이야기");

        // 다른 기기, 같은 비밀번호(다른 소금)
        let b = CryptTarget::new(
            super::super::sync_target::FolderTarget::new(dir.path()).unwrap(),
            Some(Arc::new(crypt("모래성 비밀번호", 9))),
        );
        let got_b = dir.path().join("got-b.txt");
        b.get("blobs/x", &got_b).await.unwrap();
        assert_eq!(std::fs::read_to_string(&got_b).unwrap(), "바닷가 모래성 이야기");

        // 비밀번호 없는 기기: 멈추고 알림, 받다 만 파일은 남기지 않음
        let none = CryptTarget::new(super::super::sync_target::FolderTarget::new(dir.path()).unwrap(), None);
        let got_n = dir.path().join("got-n.txt");
        let e = none.get("blobs/x", &got_n).await.unwrap_err();
        assert!(e.to_string().contains(ERR_NEEDS_PASSPHRASE), "{e}");
        assert!(!got_n.exists());

        // 틀린 비밀번호
        let bad = CryptTarget::new(
            super::super::sync_target::FolderTarget::new(dir.path()).unwrap(),
            Some(Arc::new(crypt("다른 비밀번호다", 1))),
        );
        let got_bad = dir.path().join("got-bad.txt");
        let e = bad.get("blobs/x", &got_bad).await.unwrap_err();
        assert!(e.to_string().contains(ERR_WRONG_PASSPHRASE), "{e}");
        assert!(!got_bad.exists());

        // 평문으로 올라간 파일은 비밀번호가 있어도 그대로
        none.put("blobs/plain", &src).await.unwrap();
        let got_p = dir.path().join("got-p.txt");
        a.get("blobs/plain", &got_p).await.unwrap();
        assert_eq!(std::fs::read_to_string(&got_p).unwrap(), "바닷가 모래성 이야기");
    }
}
