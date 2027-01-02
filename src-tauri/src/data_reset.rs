//! Factory reset. The running app only records the request, because its own databases and logs
//! are open. The next start erases everything before any of those files is opened again.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use provider_core::SecretStore;
use serde::{Deserialize, Serialize};
use story_core::rusqlite::{Connection, OpenFlags};

use crate::{
    app_settings,
    device_link::{CLIENTS_FILE, STATE_FILE},
    diag::instance_lock::InstanceLock,
    notify,
};

const ATTEMPTS: u32 = if cfg!(test) { 3 } else { 25 };
const RETRY_DELAY: Duration = Duration::from_millis(200);

#[derive(Serialize, Deserialize)]
struct Request {
    /// Keyring references only, never the secrets. `None` when the database was unreadable.
    secret_refs: Option<Vec<String>>,
    #[serde(default)]
    link_refs: Vec<String>,
    #[serde(default)]
    link_refs_incomplete: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    NotRequested,
    Erased { all_secrets_erased: bool },
}

/// Keyring slots a restore unlinked from their profiles. Kept until erased, so a reset still finds them.
pub(crate) const ORPHANED_FILE: &str = "orphaned_secret_refs.json";

/// None noted is an empty list. One that cannot be read is an error, so its slots are never written over.
fn noted_orphans(dir: &Path) -> io::Result<Vec<String>> {
    match fs::read(dir.join(ORPHANED_FILE)) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(io::Error::from),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

fn write_orphans(dir: &Path, refs: &[String]) -> io::Result<()> {
    let path = dir.join(ORPHANED_FILE);
    if refs.is_empty() {
        return remove(&path);
    }
    let tmp = dir.join(format!("{ORPHANED_FILE}.tmp"));
    let file = fs::File::create(&tmp)?;
    serde_json::to_writer(&file, refs)?;
    file.sync_all()?;
    fs::rename(tmp, path)
}

/// Before a restore: every slot it might unlink.
pub(crate) fn note_orphans(dir: &Path, refs: impl IntoIterator<Item = String>) -> io::Result<()> {
    let mut all = noted_orphans(dir)?;
    all.extend(refs.into_iter().filter(|r| uuid::Uuid::parse_str(r).is_ok()));
    all.sort();
    all.dedup();
    write_orphans(dir, &all)
}

/// After it: erases the noted slots no profile uses any more. The ones that fail stay noted.
pub(crate) fn erase_orphans(dir: &Path, secrets: &dyn SecretStore, in_use: &std::collections::HashSet<String>) -> io::Result<Vec<String>> {
    let (mut erased, mut left) = (Vec::new(), Vec::new());
    for key in noted_orphans(dir)? {
        if in_use.contains(&key) {
            continue;
        }
        if secrets.set(&key, None).is_ok() {
            erased.push(key);
        } else {
            left.push(key);
        }
    }
    write_orphans(dir, &left)?;
    Ok(erased)
}

pub(crate) fn pending(dir: &Path) -> io::Result<bool> {
    marker(dir).try_exists()
}

fn marker(dir: &Path) -> PathBuf {
    dir.join("state").join("reset-requested.json")
}

fn secret_refs(dir: &Path) -> story_core::rusqlite::Result<Vec<String>> {
    let db = Connection::open_with_flags(dir.join("story.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let has_pool = db
        .prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='provider_api_keys'")?
        .exists([])?;
    let sql = if has_pool {
        "SELECT secret_ref FROM provider_profiles WHERE secret_ref IS NOT NULL
         UNION SELECT secret_ref FROM provider_api_keys WHERE secret_ref IS NOT NULL
         UNION SELECT passphrase_secret_ref FROM sync_device_config WHERE passphrase_secret_ref IS NOT NULL
         UNION SELECT drive_token_secret_ref FROM sync_device_config WHERE drive_token_secret_ref IS NOT NULL"
    } else {
        "SELECT secret_ref FROM provider_profiles WHERE secret_ref IS NOT NULL
         UNION SELECT passphrase_secret_ref FROM sync_device_config WHERE passphrase_secret_ref IS NOT NULL
         UNION SELECT drive_token_secret_ref FROM sync_device_config WHERE drive_token_secret_ref IS NOT NULL"
    };
    let mut stmt = db.prepare(sql)?;
    let refs = stmt.query_map([], |r| r.get(0))?.collect();
    refs
}

// Read only the reference fields so older state files remain erasable after schema changes.
fn link_refs(dir: &Path) -> (Vec<String>, bool) {
    let mut refs = Vec::new();
    let mut incomplete = false;
    for name in [STATE_FILE, CLIENTS_FILE] {
        for path in [dir.join(name), dir.join(format!("{name}.tmp"))] {
            let bytes = match fs::read(path) {
                Ok(bytes) => bytes,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => {
                    incomplete = true;
                    continue;
                }
            };
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
                incomplete = true;
                continue;
            };
            let mut collect = |key: &serde_json::Value| {
                if let Some(id) = key.as_str().and_then(|s| uuid::Uuid::parse_str(s).ok()) {
                    refs.push(id.to_string());
                } else {
                    incomplete = true;
                }
            };
            if name == STATE_FILE {
                collect(&value["tls_key_secret_ref"]);
            } else if let Some(hosts) = value["hosts"].as_array() {
                for host in hosts {
                    collect(&host["token_secret_ref"]);
                }
            } else {
                incomplete = true;
            }
        }
    }
    refs.sort();
    refs.dedup();
    (refs, incomplete)
}

pub fn request(dir: &Path) -> io::Result<()> {
    let path = marker(dir);
    let tmp = path.with_extension("tmp");
    fs::create_dir_all(dir.join("state"))?;
    let file = fs::File::create(&tmp)?;
    let (link_refs, link_refs_incomplete) = link_refs(dir);
    serde_json::to_writer(
        &file,
        &Request {
            secret_refs: secret_refs(dir).ok(),
            link_refs,
            link_refs_incomplete,
        },
    )?;
    file.sync_all()?;
    fs::rename(tmp, path)?;
    #[cfg(target_os = "android")]
    {
        // The marker is already committed. Retry any unfinished cleanup at startup.
        let _ = crate::android_bridge::epub_reset();
        crate::android_bridge::release_all();
    }
    Ok(())
}

#[cfg_attr(not(any(test, target_os = "android")), allow(dead_code))]
pub fn is_requested(dir: &Path) -> bool {
    marker(dir).exists()
}

/// Must run before anything in `dir` is opened. An error leaves the request in place, and the
/// app must not start on the half-erased data.
pub fn run_pending(dir: &Path, secrets: &dyn SecretStore) -> io::Result<Outcome> {
    let path = marker(dir);
    if !path.try_exists()? {
        return Ok(Outcome::NotRequested);
    }
    // The process that asked for the reset may still be exiting.
    let _lock = retry(|| InstanceLock::acquire(dir).map_err(io::Error::other))?;
    #[cfg(target_os = "android")]
    {
        crate::android_bridge::epub_reset().map_err(io::Error::other)?;
        crate::android_bridge::release_all();
    }
    let request = fs::read(&path).ok().and_then(|raw| serde_json::from_slice::<Request>(&raw).ok());
    let (mut refs, incomplete) = link_refs(dir);
    let mut all_secrets_erased = !incomplete && request.as_ref().is_some_and(|r| r.secret_refs.is_some() && !r.link_refs_incomplete);
    if let Some(request) = request {
        refs.extend(request.secret_refs.unwrap_or_default());
        refs.extend(request.link_refs);
    }
    let noted = noted_orphans(dir);
    let unread_orphans = noted.is_err();
    all_secrets_erased &= !unread_orphans;
    refs.extend(noted.unwrap_or_default());
    // Keys saved after the request was made are erased too.
    match secret_refs(dir) {
        Ok(live) => refs.extend(live),
        Err(_) => all_secrets_erased &= !dir.join("story.db").exists(),
    }
    refs.sort();
    refs.dedup();
    let left: Vec<String> = refs.into_iter().filter(|key| secrets.set(key, None).is_err()).collect();
    all_secrets_erased &= left.is_empty();
    let orphans = dir.join(ORPHANED_FILE);
    for target in owned_files(dir)? {
        if !(unread_orphans && target == orphans) {
            retry(|| remove(&target))?;
        }
    }
    // Slots that could not be erased stay noted, so the next restore or reset tries them again.
    // A note that could not be read is kept as it is rather than written over.
    if !unread_orphans {
        write_orphans(dir, &left)?;
    }
    retry(|| fs::remove_file(&path))?;
    Ok(Outcome::Erased { all_secrets_erased })
}

/// Names what the app writes instead of clearing the folder, which can be a custom location.
fn owned_files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = vec![dir.join("state").join("session.json")];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let owned = entry.file_name().to_str().is_some_and(|name| {
            matches!(name, "blobs" | "backups" | "logs" | "secrets" | "speech" | "sync-pieces" | "shimeji_assets")
                || name == crate::music::BGM_DIRECTORY
                || sync_core::backup::is_spool(name)
                || ["story.db", "tasks.db"]
                    .iter()
                    .any(|db| name == *db || name.strip_prefix(db).is_some_and(|rest| rest.starts_with('-')))
                || [
                    app_settings::FILE_NAME,
                    notify::SETTINGS_FILE_NAME,
                    "shimeji_settings.json",
                    STATE_FILE,
                    CLIENTS_FILE,
                    ORPHANED_FILE,
                    crate::music::FILE_NAME,
                    "music_library.json.corrupt",
                ]
                .iter()
                .any(|file| name == *file || name.strip_suffix(".tmp") == Some(file))
        });
        if owned {
            found.push(entry.path());
        }
    }
    Ok(found)
}

fn remove(path: &Path) -> io::Result<()> {
    let result = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(err) => Err(err),
    };
    match result {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

fn retry<T>(mut run: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 1..ATTEMPTS {
        if let Ok(value) = run() {
            return Ok(value);
        }
        std::thread::sleep(RETRY_DELAY);
    }
    run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::story_store::StoryStore;
    use provider_core::InMemorySecretStore;

    async fn used_folder(dir: &Path) {
        let mut store = StoryStore::open_file(dir).unwrap();
        store.secrets = std::sync::Arc::new(InMemorySecretStore::default());
        let fill = |sql: &'static str| store.db.execute_write(move |tx| Ok(tx.execute_batch(sql)?));
        fill("INSERT INTO person(id,kind,name,created_at,updated_at) VALUES('p','persona','Me',1,1)")
            .await
            .unwrap();
        sync_once(&store).await;
        fill(
            "INSERT INTO provider_profiles VALUES('a','A','fake','','m','key-a',10,2,1,1,1,NULL);
             INSERT INTO provider_api_keys VALUES('ka1','a','Main','key-a','fake:',1,0,1,1),('ka2','a','Backup','key-a-backup','fake:',0,1,1,1);
             UPDATE sync_device_config SET passphrase_secret_ref='key-pass',drive_token_secret_ref='key-drive'",
        )
        .await
        .unwrap();
        store.sync_context().blob_put("image/png".into(), "aGk=".into()).await.unwrap();
        store.settings.update(Default::default()).unwrap();
        for name in ["logs", "backups", "speech", crate::music::BGM_DIRECTORY] {
            fs::create_dir_all(dir.join(name)).unwrap();
            fs::write(dir.join(name).join("old"), "x").unwrap();
        }
        for name in [
            "tasks.db",
            "tasks.db-wal",
            notify::SETTINGS_FILE_NAME,
            "shimeji_settings.json",
            "music_library.json",
            "music_library.json.tmp",
            "music_library.json.corrupt",
            "bgm_audio-not-owned.txt",
            ".backup-old.tmp",
            "my-notes.txt",
            "story.db.txt",
        ] {
            fs::write(dir.join(name), "x").unwrap();
        }
        request(dir).unwrap();
        assert!(dir.join("story.db").exists(), "nothing is erased while the app is running");
        assert!(store.db.drain_and_close(Duration::from_secs(5)).await);
    }
    /// Leaves the readable pieces of the stories that a sync keeps.
    async fn sync_once(store: &StoryStore) {
        let remote = tempfile::tempdir().unwrap();
        let ctx = store.sync_context();
        let config = sync_core::config::Input {
            target_kind: "folder".into(),
            folder_path: Some(remote.path().to_str().unwrap().into()),
            passphrase: Some("fixture".into()),
            ..Default::default()
        };
        ctx.configure(config).await.unwrap();
        let config = ctx.current().await.unwrap();
        let sync = sync_core::engine::prepare(&ctx, &config, "full", true, async { Ok(()) }).await.unwrap();
        ctx.db.execute_control_write(move |tx| sync.apply(tx, "run")).await.unwrap();
    }
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn next_start_erases_app_data_and_secrets_but_not_foreign_files() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = InMemorySecretStore::default();
        assert_eq!(run_pending(dir.path(), &secrets).unwrap(), Outcome::NotRequested);
        for key in ["key-a", "key-a-backup", "key-pass", "key-drive", "someone-else"] {
            secrets.set(key, Some("value")).unwrap();
        }
        used_folder(dir.path()).await;
        let done = run_pending(dir.path(), &secrets).unwrap();
        assert_eq!(done, Outcome::Erased { all_secrets_erased: true });
        assert_eq!(names(dir.path()), ["bgm_audio-not-owned.txt", "my-notes.txt", "state", "story.db.txt"]);
        assert_eq!(names(&dir.path().join("state")), ["instance.lock"]);
        for key in ["key-a", "key-a-backup", "key-pass", "key-drive"] {
            assert!(!secrets.has(key).unwrap());
        }
        assert!(secrets.has("someone-else").unwrap());

        // A second start keeps what was made after the reset.
        let store = StoryStore::open_file(dir.path()).unwrap();
        assert_eq!(run_pending(dir.path(), &secrets).unwrap(), Outcome::NotRequested);
        let people: i64 = store
            .db
            .execute_read(|tx| Ok(tx.query_row("SELECT count(*) FROM person", [], |r| r.get(0))?))
            .await
            .unwrap();
        assert_eq!(people, 0);
    }

    #[tokio::test]
    async fn a_folder_in_use_is_left_alone_and_the_request_survives() {
        let dir = tempfile::tempdir().unwrap();
        used_folder(dir.path()).await;
        let lock = InstanceLock::acquire(dir.path()).unwrap();
        let path = dir.path().to_owned();
        let blocked = tokio::task::spawn_blocking(move || run_pending(&path, &InMemorySecretStore::default()));
        assert!(blocked.await.unwrap().is_err());
        assert!(dir.path().join("story.db").exists());
        drop(lock);
        let done = run_pending(dir.path(), &InMemorySecretStore::default()).unwrap();
        assert_eq!(done, Outcome::Erased { all_secrets_erased: true });
    }

    #[test]
    fn device_link_erases_all_slots_even_when_story_db_is_broken() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = InMemorySecretStore::default();
        let ids = [(); 4].map(|_| uuid::Uuid::new_v4().to_string());
        for id in &ids {
            secrets.set(id, Some("private")).unwrap();
        }
        let state = serde_json::json!({"tls_key_secret_ref": ids[0]});
        let clients = serde_json::json!({"hosts": [{"token_secret_ref":ids[1]}, {"token_secret_ref":ids[2]}]});
        fs::write(dir.path().join(STATE_FILE), state.to_string()).unwrap();
        fs::write(dir.path().join(CLIENTS_FILE), clients.to_string()).unwrap();
        fs::write(dir.path().join("story.db"), "broken").unwrap();
        request(dir.path()).unwrap();
        assert!(!fs::read_to_string(marker(dir.path())).unwrap().contains("private"));
        assert_eq!(run_pending(dir.path(), &secrets).unwrap(), Outcome::Erased { all_secrets_erased: false });
        assert_eq!(names(dir.path()), ["state"]);
        for id in &ids[..3] {
            assert!(!secrets.has(id).unwrap());
        }
        assert!(secrets.has(&ids[3]).unwrap());
    }

    #[test]
    fn slots_a_restore_unlinked_are_erased_now_or_by_the_next_reset() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = InMemorySecretStore::default();
        let ids = [(); 3].map(|_| uuid::Uuid::new_v4().to_string());
        for id in &ids {
            secrets.set(id, Some("private")).unwrap();
        }
        note_orphans(dir.path(), ids.iter().cloned().chain(["not-a-slot".into()])).unwrap();
        assert!(!fs::read_to_string(dir.path().join(ORPHANED_FILE)).unwrap().contains("not-a-slot"));
        let in_use = std::collections::HashSet::from([ids[0].clone()]);
        assert_eq!(erase_orphans(dir.path(), &secrets, &in_use).unwrap().len(), 2);
        assert!(secrets.has(&ids[0]).unwrap() && !secrets.has(&ids[1]).unwrap() && !secrets.has(&ids[2]).unwrap());
        assert!(!dir.path().join(ORPHANED_FILE).exists());

        // A crash after the restore leaves the note for the reset.
        let late = uuid::Uuid::new_v4().to_string();
        secrets.set(&late, Some("private")).unwrap();
        note_orphans(dir.path(), [late.clone()]).unwrap();
        request(dir.path()).unwrap();
        run_pending(dir.path(), &secrets).unwrap();
        assert!(!secrets.has(&late).unwrap());
        assert!(!dir.path().join(ORPHANED_FILE).exists());
    }

    struct Stuck(InMemorySecretStore, &'static str);
    impl SecretStore for Stuck {
        fn get(&self, key: &str) -> provider_core::Result<Option<provider_core::Secret>> {
            self.0.get(key)
        }
        fn set(&self, key: &str, value: Option<&str>) -> provider_core::Result<()> {
            if key == self.1 && value.is_none() {
                return Err(provider_core::ProviderError::SecretStoreError);
            }
            self.0.set(key, value)
        }
    }

    #[tokio::test]
    async fn keys_saved_after_the_request_are_erased_and_failed_ones_stay_noted() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = Stuck(InMemorySecretStore::default(), "key-stuck");
        for key in ["key-a", "key-late", "key-stuck"] {
            secrets.set(key, Some("value")).unwrap();
        }
        used_folder(dir.path()).await;
        let db = Connection::open(dir.path().join("story.db")).unwrap();
        db.execute_batch(
            "UPDATE provider_profiles SET secret_ref='key-late' WHERE id='a';
             UPDATE sync_device_config SET passphrase_secret_ref='key-stuck';",
        )
        .unwrap();
        drop(db);
        let done = run_pending(dir.path(), &secrets).unwrap();
        assert_eq!(done, Outcome::Erased { all_secrets_erased: false });
        assert!(!secrets.has("key-a").unwrap() && !secrets.has("key-late").unwrap());
        assert!(secrets.has("key-stuck").unwrap());
        assert_eq!(noted_orphans(dir.path()).unwrap(), ["key-stuck"]);
        assert!(!dir.path().join("story.db").exists());
    }

    #[test]
    fn an_unreadable_orphan_note_is_kept_not_written_over_or_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = InMemorySecretStore::default();
        let note = dir.path().join(ORPHANED_FILE);
        fs::write(&note, "{not json").unwrap();
        assert!(note_orphans(dir.path(), [uuid::Uuid::new_v4().to_string()]).is_err());
        assert!(erase_orphans(dir.path(), &secrets, &Default::default()).is_err());
        request(dir.path()).unwrap();
        assert_eq!(run_pending(dir.path(), &secrets).unwrap(), Outcome::Erased { all_secrets_erased: false });
        assert_eq!(fs::read_to_string(&note).unwrap(), "{not json");
        assert!(!marker(dir.path()).exists());
    }

    #[test]
    fn an_unreadable_database_can_still_be_reset() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("story.db"), "broken").unwrap();
        request(dir.path()).unwrap();
        let done = run_pending(dir.path(), &InMemorySecretStore::default()).unwrap();
        assert_eq!(done, Outcome::Erased { all_secrets_erased: false });
        assert!(!dir.path().join("story.db").exists());
    }
}
