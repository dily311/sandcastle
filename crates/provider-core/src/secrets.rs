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
        Self {
            #[cfg(unix)]
            dir: _data_dir.join("secrets"),
        }
    }
    fn token(key: &str) -> Result<String> {
        uuid::Uuid::parse_str(key)
            .map(|u| u.to_string())
            .map_err(|_| SecretStoreError)
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use windows_sys::Win32::Security::Credentials::*;
    fn target(key: &str) -> Result<Vec<u16>> {
        Ok(
            format!("Sandcastle.v3/{}", PlatformSecretStore::token(key)?)
                .encode_utf16()
                .chain([0])
                .collect(),
        )
    }
    fn missing() -> bool {
        std::io::Error::last_os_error().raw_os_error() == Some(1168)
    }
    impl SecretStore for PlatformSecretStore {
        fn get(&self, key: &str) -> Result<Option<Secret>> {
            let name = target(key)?;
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
                String::from_utf8(data)
                    .map(|s| Some(Secret(s)))
                    .map_err(|_| SecretStoreError)
            }
        }
        fn set(&self, key: &str, value: Option<&str>) -> Result<()> {
            let mut name = target(key)?;
            // SAFETY: all pointers refer to live buffers through the synchronous API call.
            let success = unsafe {
                if let Some(v) = value {
                    let mut bytes = v.as_bytes().to_vec();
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

#[cfg(unix)]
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
