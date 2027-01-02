use crate::{ProviderError::SecretStoreError, Result};
use std::{collections::HashMap, path::Path, sync::Mutex};

/// Intentionally neither Debug nor serializable. Only adapters need the value.
pub struct Secret(String);
impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<Secret>>;
    fn set(&self, key: &str, value: Option<&str>) -> Result<()>;
    fn has(&self, key: &str) -> Result<bool> {
        Ok(self.get(key)?.is_some())
    }
}

#[derive(Default)]
pub struct InMemorySecretStore(Mutex<HashMap<String, String>>);
impl SecretStore for InMemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<Secret>> {
        Ok(self
            .0
            .lock()
            .map_err(|_| SecretStoreError)?
            .get(key)
            .cloned()
            .map(Secret))
    }
    fn set(&self, key: &str, value: Option<&str>) -> Result<()> {
        let mut store = self.0.lock().map_err(|_| SecretStoreError)?;
        if let Some(v) = value {
            store.insert(key.to_owned(), v.to_owned());
        } else {
            store.remove(key);
        }
        Ok(())
    }
}

pub struct PlatformSecretStore {
    #[cfg(unix)]
    dir: std::path::PathBuf,
}

impl PlatformSecretStore {
    pub fn new(_data_dir: &Path) -> Self {
        let store = Self {
            #[cfg(unix)]
            dir: _data_dir.join("secrets"),
        };
        #[cfg(target_os = "android")]
        let _ = store.slots().migrate_legacy_slots();
        store
    }
    fn token(key: &str) -> Result<String> {
        uuid::Uuid::parse_str(key)
            .map(|u| u.to_string())
            .map_err(|_| SecretStoreError)
    }
}

#[cfg(any(windows, test))]
mod chunks {
    use super::*;
    const CHUNK_BYTES: usize = 1000;
    const PREFIX: &str = "\u{1}sandcastle-v3-chunks:";
    pub(super) trait Blobs {
        fn read(&self, name: &str) -> Result<Option<Vec<u8>>>;
        fn write(&mut self, name: &str, value: Option<&[u8]>) -> Result<()>;
    }
    fn manifest(raw: &str) -> Result<Option<(&str, usize)>> {
        let Some(data) = raw.strip_prefix(PREFIX) else {
            return Ok(None);
        };
        let (generation, count) = data.split_once(':').ok_or(SecretStoreError)?;
        if generation.len() != 16 || !generation.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SecretStoreError);
        }
        let count = count
            .parse::<usize>()
            .ok()
            .filter(|&n| n > 0)
            .ok_or(SecretStoreError)?;
        Ok(Some((generation, count)))
    }
    fn name(key: &str) -> Result<String> {
        Ok(format!(
            "Sandcastle.v3/{}",
            PlatformSecretStore::token(key)?
        ))
    }
    fn root(db: &impl Blobs, name: &str) -> Result<Option<String>> {
        db.read(name)?
            .map(|b| String::from_utf8(b).map_err(|_| SecretStoreError))
            .transpose()
    }
    pub(super) fn get(db: &impl Blobs, key: &str) -> Result<Option<Secret>> {
        let name = name(key)?;
        let Some(value) = root(db, &name)? else {
            return Ok(None);
        };
        let Some((generation, n)) = manifest(&value)? else {
            return Ok(Some(Secret(value)));
        };
        let mut data = Vec::new();
        for i in 0..n {
            data.extend(
                db.read(&format!("{name}#{generation}#{i}"))?
                    .ok_or(SecretStoreError)?,
            );
        }
        Ok(Some(Secret(
            String::from_utf8(data).map_err(|_| SecretStoreError)?,
        )))
    }
    fn cleanup(db: &mut impl Blobs, name: &str, generation: &str, n: usize) {
        for i in 0..n {
            let _ = db.write(&format!("{name}#{generation}#{i}"), None);
        }
    }
    pub(super) fn set(db: &mut impl Blobs, key: &str, value: Option<&str>) -> Result<()> {
        let name = name(key)?;
        let previous = root(db, &name)?.unwrap_or_default();
        let old = manifest(&previous)?;
        if let Some(v) = value.filter(|v| v.len() > 2000) {
            let generation = loop {
                let id = format!("{:016x}", uuid::Uuid::new_v4().as_u128() as u64);
                if old.is_none_or(|(g, _)| g != id) {
                    break id;
                }
            };
            let chunks = v.as_bytes().chunks(CHUNK_BYTES);
            let count = chunks.len();
            for (i, chunk) in chunks.enumerate() {
                if let Err(err) = db.write(&format!("{name}#{generation}#{i}"), Some(chunk)) {
                    cleanup(db, &name, &generation, i);
                    return Err(err);
                }
            }
            if let Err(err) = db.write(
                &name,
                Some(format!("{PREFIX}{generation}:{count}").as_bytes()),
            ) {
                cleanup(db, &name, &generation, count);
                return Err(err);
            }
        } else {
            if value.is_some_and(|v| v.starts_with(PREFIX)) {
                return Err(SecretStoreError);
            }
            db.write(&name, value.map(str::as_bytes))?;
        }
        if let Some((generation, count)) = old {
            cleanup(db, &name, generation, count)
        }
        Ok(())
    }
}
#[cfg(windows)]
mod windows {
    use super::*;
    use windows_sys::Win32::Security::Credentials::*;
    fn target(key: &str) -> Vec<u16> {
        key.encode_utf16().chain([0]).collect()
    }
    fn missing() -> bool {
        std::io::Error::last_os_error().raw_os_error() == Some(1168)
    }
    struct Credentials;
    static LOCK: Mutex<Credentials> = Mutex::new(Credentials);
    impl SecretStore for PlatformSecretStore {
        fn get(&self, key: &str) -> Result<Option<Secret>> {
            chunks::get(&*LOCK.lock().map_err(|_| SecretStoreError)?, key)
        }
        fn set(&self, key: &str, value: Option<&str>) -> Result<()> {
            chunks::set(&mut *LOCK.lock().map_err(|_| SecretStoreError)?, key, value)
        }
    }
    impl chunks::Blobs for Credentials {
        fn read(&self, key: &str) -> Result<Option<Vec<u8>>> {
            let name = target(key);
            let mut ptr = std::ptr::null_mut();
            // SAFETY: NUL-terminated name and writable out pointer. Copy the OS-owned
            // blob before releasing its single allocation with CredFree.
            unsafe {
                if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                    return if missing() {
                        Ok(None)
                    } else {
                        Err(SecretStoreError)
                    };
                }
                let entry = ptr.as_ref().ok_or(SecretStoreError)?;
                let data = if entry.CredentialBlob.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(
                        entry.CredentialBlob,
                        entry.CredentialBlobSize as usize,
                    )
                    .to_vec()
                };
                CredFree(ptr.cast());
                Ok(Some(data))
            }
        }
        fn write(&mut self, key: &str, value: Option<&[u8]>) -> Result<()> {
            let mut name = target(key);
            // SAFETY: all pointers refer to live buffers through the synchronous API call.
            let success = unsafe {
                if let Some(v) = value {
                    let mut bytes = v.to_vec();
                    let entry = CREDENTIALW {
                        Type: CRED_TYPE_GENERIC,
                        TargetName: name.as_mut_ptr(),
                        CredentialBlobSize: bytes.len().try_into().map_err(|_| SecretStoreError)?,
                        CredentialBlob: bytes.as_mut_ptr(),
                        Persist: CRED_PERSIST_LOCAL_MACHINE,
                        ..Default::default()
                    };
                    CredWriteW(&entry, 0) != 0
                } else {
                    CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 || missing()
                }
            };
            if success {
                Ok(())
            } else {
                Err(SecretStoreError)
            }
        }
    }
}

#[cfg(all(unix, not(target_os = "android")))]
mod unix {
    use super::*;
    use std::{
        fs,
        io::{ErrorKind, Write},
        os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    };
    impl PlatformSecretStore {
        fn path(&self, key: &str) -> Result<std::path::PathBuf> {
            let token = Self::token(key)?;
            if let Err(e) = fs::DirBuilder::new().mode(0o700).create(&self.dir) {
                if e.kind() != ErrorKind::AlreadyExists {
                    return Err(SecretStoreError);
                }
            }
            let info = self.dir.symlink_metadata().map_err(|_| SecretStoreError)?;
            if !info.is_dir() || info.permissions().mode() & 0o077 != 0 {
                return Err(SecretStoreError);
            }
            Ok(self.dir.join(token))
        }
    }
    impl SecretStore for PlatformSecretStore {
        fn get(&self, key: &str) -> Result<Option<Secret>> {
            let path = self.path(key)?;
            match path.symlink_metadata() {
                Ok(m) if m.is_file() && m.permissions().mode() & 0o077 == 0 => {
                    fs::read_to_string(path)
                        .map(|v| Some(Secret(v)))
                        .map_err(|_| SecretStoreError)
                }
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
                _ => Err(SecretStoreError),
            }
        }
        fn set(&self, key: &str, value: Option<&str>) -> Result<()> {
            let path = self.path(key)?;
            if let Some(v) = value {
                let tmp = self.dir.join(uuid::Uuid::new_v4().to_string());
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&tmp)
                    .map_err(|_| SecretStoreError)?;
                if file
                    .write_all(v.as_bytes())
                    .and_then(|_| file.sync_all())
                    .and_then(|_| fs::rename(&tmp, path))
                    .is_err()
                {
                    let _ = fs::remove_file(tmp);
                    return Err(SecretStoreError);
                }
            } else if let Err(e) = fs::remove_file(path) {
                if e.kind() != ErrorKind::NotFound {
                    return Err(SecretStoreError);
                }
            }
            Ok(())
        }
    }
}

/// Seals a slot with a key the platform keeps. The key itself never reaches the app.
#[cfg(any(target_os = "android", test))]
pub trait SlotCipher: Send + Sync {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>>;
    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>>;
}

/// `secrets/<uuid>.enc` holds `SCS1 | iv(12) | ciphertext | tag(16)`. Plaintext slots left by
/// an older build are sealed and removed at startup, or the first time they are read. Without
/// the cipher nothing is read or written in the clear. Slot access is serialized process-wide.
#[cfg(any(target_os = "android", test))]
mod sealed {
    use super::*;
    use std::{fs, io::ErrorKind, io::Write, path::PathBuf};
    const MAGIC: &[u8; 4] = b"SCS1";
    const MIN_PAYLOAD: usize = 12 + 16;

    pub(super) struct Slots<'a> {
        pub dir: &'a Path,
        pub cipher: Option<&'a dyn SlotCipher>,
    }
    impl Slots<'_> {
        fn cipher(&self) -> Result<&dyn SlotCipher> {
            self.cipher.ok_or(SecretStoreError)
        }
        fn paths(&self, key: &str) -> Result<(PathBuf, PathBuf)> {
            let token = PlatformSecretStore::token(key)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
                if let Err(e) = fs::DirBuilder::new().mode(0o700).create(self.dir) {
                    if e.kind() != ErrorKind::AlreadyExists {
                        return Err(SecretStoreError);
                    }
                }
                let info = self.dir.symlink_metadata().map_err(|_| SecretStoreError)?;
                if !info.is_dir() || info.permissions().mode() & 0o077 != 0 {
                    return Err(SecretStoreError);
                }
            }
            #[cfg(not(unix))]
            fs::create_dir_all(self.dir).map_err(|_| SecretStoreError)?;
            Ok((self.dir.join(format!("{token}.enc")), self.dir.join(token)))
        }
        fn read(path: &Path) -> Result<Option<Vec<u8>>> {
            match path.symlink_metadata() {
                Ok(m) if m.is_file() => fs::read(path).map(Some).map_err(|_| SecretStoreError),
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
                _ => Err(SecretStoreError),
            }
        }
        fn remove(path: &Path) -> Result<()> {
            match fs::remove_file(path) {
                Err(e) if e.kind() != ErrorKind::NotFound => Err(SecretStoreError),
                _ => Ok(()),
            }
        }
        fn write(&self, path: &Path, data: &[u8]) -> Result<()> {
            let tmp = self.dir.join(format!("{}.tmp", uuid::Uuid::new_v4()));
            let mut open = fs::OpenOptions::new();
            open.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
            let mut file = open.open(&tmp).map_err(|_| SecretStoreError)?;
            if file
                .write_all(data)
                .and_then(|_| file.sync_all())
                .and_then(|_| fs::rename(&tmp, path))
                .is_err()
            {
                let _ = fs::remove_file(&tmp);
                return Err(SecretStoreError);
            }
            #[cfg(unix)]
            fs::File::open(self.dir)
                .and_then(|d| d.sync_all())
                .map_err(|_| SecretStoreError)?;
            Ok(())
        }
        pub(super) fn seal(cipher: &dyn SlotCipher, plain: &[u8]) -> Result<Vec<u8>> {
            let payload = cipher.seal(plain)?;
            if payload.len() < MIN_PAYLOAD + plain.len() {
                return Err(SecretStoreError);
            }
            Ok([MAGIC.as_slice(), &payload].concat())
        }
        pub(super) fn open(cipher: &dyn SlotCipher, data: &[u8]) -> Result<String> {
            let payload = data
                .strip_prefix(MAGIC.as_slice())
                .filter(|p| p.len() >= MIN_PAYLOAD)
                .ok_or(SecretStoreError)?;
            String::from_utf8(cipher.open(payload)?).map_err(|_| SecretStoreError)
        }
        fn guard() -> Result<std::sync::MutexGuard<'static, ()>> {
            static SLOT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
            SLOT_LOCK.lock().map_err(|_| SecretStoreError)
        }
        pub(super) fn get(&self, key: &str) -> Result<Option<Secret>> {
            let _slot = Self::guard()?;
            self.get_unlocked(key)
        }
        /// Seals every plaintext slot an older build left behind, including ones a crash left
        /// next to their sealed copy. Returns how many slots could not be migrated.
        pub(super) fn migrate_legacy_slots(&self) -> Result<usize> {
            let _slot = Self::guard()?;
            let entries = match fs::read_dir(self.dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
                Err(_) => return Err(SecretStoreError),
            };
            let legacy: Vec<String> = entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|name| PlatformSecretStore::token(name).is_ok_and(|t| &t == name))
                .collect();
            Ok(legacy
                .iter()
                .filter(|name| self.get_unlocked(name).is_err())
                .count())
        }
        fn get_unlocked(&self, key: &str) -> Result<Option<Secret>> {
            let (sealed, legacy) = self.paths(key)?;
            if let Some(data) = Self::read(&sealed)? {
                let value = Self::open(self.cipher()?, &data)?;
                Self::remove(&legacy)?;
                return Ok(Some(Secret(value)));
            }
            let Some(plain) = Self::read(&legacy)? else {
                return Ok(None);
            };
            let cipher = self.cipher()?;
            let value = String::from_utf8(plain).map_err(|_| SecretStoreError)?;
            self.write(&sealed, &Self::seal(cipher, value.as_bytes())?)?;
            Self::remove(&legacy)?;
            Ok(Some(Secret(value)))
        }
        pub(super) fn set(&self, key: &str, value: Option<&str>) -> Result<()> {
            let _slot = Self::guard()?;
            let (sealed, legacy) = self.paths(key)?;
            match value {
                Some(v) => self.write(&sealed, &Self::seal(self.cipher()?, v.as_bytes())?)?,
                None => Self::remove(&sealed)?,
            }
            Self::remove(&legacy)
        }
    }
}

#[cfg(target_os = "android")]
static CIPHER: std::sync::OnceLock<Box<dyn SlotCipher>> = std::sync::OnceLock::new();

/// Called once by the app when Android hands over its keystore. Until then every slot read or write fails.
#[cfg(target_os = "android")]
pub fn install_slot_cipher(cipher: Box<dyn SlotCipher>) -> bool {
    CIPHER.set(cipher).is_ok()
}

#[cfg(target_os = "android")]
impl SecretStore for PlatformSecretStore {
    fn get(&self, key: &str) -> Result<Option<Secret>> {
        self.slots().get(key)
    }
    fn set(&self, key: &str, value: Option<&str>) -> Result<()> {
        self.slots().set(key, value)
    }
}
#[cfg(target_os = "android")]
impl PlatformSecretStore {
    fn slots(&self) -> sealed::Slots<'_> {
        sealed::Slots {
            dir: &self.dir,
            cipher: CIPHER.get().map(|c| c.as_ref()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{chunks::*, *};
    #[derive(Default)]
    struct Mock {
        data: HashMap<String, Vec<u8>>,
        fail: Option<usize>,
    }
    impl Blobs for Mock {
        fn read(&self, k: &str) -> Result<Option<Vec<u8>>> {
            Ok(self.data.get(k).cloned())
        }
        fn write(&mut self, k: &str, v: Option<&[u8]>) -> Result<()> {
            if let Some(v) = v {
                if let Some(i) = &mut self.fail {
                    if *i == 0 {
                        return Err(SecretStoreError);
                    }
                    *i -= 1;
                }
                self.data.insert(k.into(), v.into());
            } else {
                self.data.remove(k);
            }
            Ok(())
        }
    }
    #[test]
    fn generational_secrets_rollback_and_gc() {
        let mut db = Mock::default();
        let key = &uuid::Uuid::new_v4().to_string();
        let mut sa = serde_json::json!({"type":"service_account","private_key":"한".repeat(1350)})
            .to_string();
        sa.push_str(&" ".repeat(4096 - sa.len()));
        set(&mut db, key, Some(&sa)).unwrap();
        assert_eq!(get(&db, key).unwrap().unwrap().expose(), sa);
        assert_eq!(db.data.len(), 6);
        let old = db.data.clone();
        for n in [2, 5] {
            db.fail = Some(n);
            assert!(set(&mut db, key, Some(&"x".repeat(4096))).is_err());
            assert_eq!(db.data, old);
            assert_eq!(get(&db, key).unwrap().unwrap().expose(), sa);
        }
        db.fail = None;
        set(&mut db, key, Some("small")).unwrap();
        assert_eq!(db.data.len(), 1);
        assert_eq!(get(&db, key).unwrap().unwrap().expose(), "small");
        set(&mut db, key, Some(&sa)).unwrap();
        set(&mut db, key, None).unwrap();
        assert!(db.data.is_empty());
        assert!(get(&db, key).unwrap().is_none());
    }

    struct Xor(bool);
    impl SlotCipher for Xor {
        fn seal(&self, plain: &[u8]) -> Result<Vec<u8>> {
            if !self.0 {
                return Err(SecretStoreError);
            }
            let mut out = vec![7u8; 12];
            out.extend(plain.iter().map(|b| b ^ 0x5a));
            out.extend([9u8; 16]);
            Ok(out)
        }
        fn open(&self, sealed: &[u8]) -> Result<Vec<u8>> {
            if !self.0 || sealed[sealed.len() - 16..] != [9u8; 16] {
                return Err(SecretStoreError);
            }
            Ok(sealed[12..sealed.len() - 16]
                .iter()
                .map(|b| b ^ 0x5a)
                .collect())
        }
    }

    #[test]
    fn sealed_slots_never_touch_plaintext_and_migrate_old_ones() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("secrets");
        let key = uuid::Uuid::new_v4().to_string();
        let good = Xor(true);
        let broken = Xor(false);
        let slots = |cipher: Option<&'static dyn SlotCipher>| sealed::Slots { dir: &root, cipher };
        let good: &'static dyn SlotCipher = Box::leak(Box::new(good));
        let broken: &'static dyn SlotCipher = Box::leak(Box::new(broken));

        slots(Some(good)).set(&key, Some("sk-live")).unwrap();
        let raw = std::fs::read(root.join(format!("{key}.enc"))).unwrap();
        assert!(raw.starts_with(b"SCS1") && !raw.windows(7).any(|w| w == b"sk-live"));
        assert!(!root.join(&key).exists());
        assert_eq!(
            slots(Some(good)).get(&key).unwrap().unwrap().expose(),
            "sk-live"
        );
        assert!(slots(Some(broken)).get(&key).is_err());
        assert!(slots(None).get(&key).is_err());
        assert!(slots(Some(broken)).set(&key, Some("other")).is_err());
        assert!(slots(None).set(&key, Some("other")).is_err());
        assert_eq!(
            slots(Some(good)).get(&key).unwrap().unwrap().expose(),
            "sk-live"
        );

        let mut tampered = raw.clone();
        let end = tampered.len() - 1;
        tampered[end] ^= 1;
        std::fs::write(root.join(format!("{key}.enc")), &tampered).unwrap();
        assert!(slots(Some(good)).get(&key).is_err());
        std::fs::write(root.join(format!("{key}.enc")), b"SCS1short").unwrap();
        assert!(slots(Some(good)).get(&key).is_err());

        let old = uuid::Uuid::new_v4().to_string();
        std::fs::write(root.join(&old), "legacy-token").unwrap();
        assert!(slots(Some(broken)).get(&old).is_err());
        assert!(slots(None).get(&old).is_err());
        assert!(root.join(&old).exists() && !root.join(format!("{old}.enc")).exists());
        assert_eq!(
            slots(Some(good)).get(&old).unwrap().unwrap().expose(),
            "legacy-token"
        );
        assert!(!root.join(&old).exists());
        let sealed = std::fs::read(root.join(format!("{old}.enc"))).unwrap();
        assert!(!sealed.windows(12).any(|w| w == b"legacy-token"));
        assert_eq!(
            slots(Some(good)).get(&old).unwrap().unwrap().expose(),
            "legacy-token"
        );

        slots(None).set(&old, None).unwrap();
        slots(None).set(&key, None).unwrap();
        assert!(slots(Some(good)).get(&old).unwrap().is_none());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        assert!(slots(Some(good)).get("not-a-uuid").is_err());
    }

    #[test]
    fn startup_sweep_seals_untouched_slots_and_clears_crash_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("secrets");
        let good: &'static dyn SlotCipher = Box::leak(Box::new(Xor(true)));
        let slots = sealed::Slots {
            dir: &root,
            cipher: Some(good),
        };
        let crashed = uuid::Uuid::new_v4().to_string();
        let untouched = uuid::Uuid::new_v4().to_string();
        slots.set(&crashed, Some("sealed-new")).unwrap();
        std::fs::write(root.join(&crashed), "stale-plain").unwrap();
        std::fs::write(root.join(&untouched), "legacy-plain").unwrap();
        std::fs::write(root.join("notes.txt"), "ignored").unwrap();

        let none = sealed::Slots {
            dir: &root,
            cipher: None,
        };
        assert_eq!(none.migrate_legacy_slots().unwrap(), 2);
        assert!(root.join(&untouched).exists());

        assert_eq!(slots.migrate_legacy_slots().unwrap(), 0);
        assert!(!root.join(&crashed).exists() && !root.join(&untouched).exists());
        assert!(root.join("notes.txt").exists());
        let raw = std::fs::read(root.join(format!("{untouched}.enc"))).unwrap();
        assert!(!raw.windows(12).any(|w| w == b"legacy-plain"));
        assert_eq!(slots.get(&crashed).unwrap().unwrap().expose(), "sealed-new");
        assert_eq!(
            slots.get(&untouched).unwrap().unwrap().expose(),
            "legacy-plain"
        );

        std::fs::write(root.join(&crashed), "stale-plain").unwrap();
        assert_eq!(slots.get(&crashed).unwrap().unwrap().expose(), "sealed-new");
        assert!(!root.join(&crashed).exists());
        assert_eq!(
            sealed::Slots {
                dir: &dir.path().join("missing"),
                cipher: Some(good)
            }
            .migrate_legacy_slots()
            .unwrap(),
            0
        );
    }

    #[test]
    fn concurrent_slot_writes_never_tear() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("secrets");
        let good: &'static dyn SlotCipher = Box::leak(Box::new(Xor(true)));
        let key = uuid::Uuid::new_v4().to_string();
        std::thread::scope(|scope| {
            for n in 0..8 {
                let (root, key) = (&root, &key);
                scope.spawn(move || {
                    let slots = sealed::Slots {
                        dir: root,
                        cipher: Some(good),
                    };
                    for _ in 0..20 {
                        slots.set(key, Some(&format!("value-{n}"))).unwrap();
                        assert!(slots
                            .get(key)
                            .unwrap()
                            .unwrap()
                            .expose()
                            .starts_with("value-"));
                    }
                });
            }
        });
        let left: Vec<_> = std::fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from(format!("{key}.enc"))]);
    }
}
