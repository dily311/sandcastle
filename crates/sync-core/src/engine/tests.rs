use super::*;
use crate::{config::Input, tests::init};
use std::{path::Path, sync::Arc};
use tempfile::{tempdir, TempDir};

mod drive;
mod memories;
mod people;
mod scale;

#[tokio::test]
async fn full_folder_rounds_converge_and_stop_publishing_after_conflict() {
    let (_da, a) = device();
    let (_db, b) = device();
    let remote = tempdir().unwrap();
    let target = FolderTarget::new(&a.data_dir, remote.path()).unwrap();
    for ctx in [&a, &b] {
        ctx.configure(folder(remote.path(), "shared"))
            .await
            .unwrap();
    }
    init(&a.db).await;
    sync(&a, &target, "full", true).await.unwrap();
    sync(&b, &target, "pull_only", false).await.unwrap();
    for (ctx, uid) in [(&a, "alpha"), (&b, "beta")] {
        ctx.db
            .execute_write(move |tx| crate::tests::append(tx, "s", uid))
            .await
            .unwrap();
        sync(ctx, &target, "push_only", false).await.unwrap();
    }
    for ctx in [&a, &b] {
        let result = sync(ctx, &target, "pull_only", false).await.unwrap();
        assert_eq!(result["autoForksCreated"], 1);
    }
    let branch = |tx: &Transaction| -> Result<(String, String, String)> {
        let f: String = tx.query_row(
            "SELECT id FROM story WHERE parent_id='s' AND fork_seq=1",
            [],
            |r| r.get(0),
        )?;
        Ok((
            story_core::winner(tx, "s", 2)?.uid,
            story_core::winner(tx, &f, 2)?.uid,
            f,
        ))
    };
    let snapshot = a.db.execute_read(branch).await.unwrap();
    assert_eq!(snapshot, b.db.execute_read(branch).await.unwrap());
    let f = snapshot.2;
    b.db.execute_write(move |tx| {
        crate::tests::append(tx, &f, "third")?;
        crate::tests::append(tx, &f, "fourth")?;
        Ok(())
    })
    .await
    .unwrap();
    for round in 0..5 {
        for ctx in [&b, &a] {
            let result = sync(ctx, &target, "full", false).await.unwrap();
            assert_eq!(result["autoForksCreated"], 0);
            // A full run publishes before pulling. The third exchange sees
            // the consolidated bundle and the next two are pure skips.
            if round >= 2 {
                assert_eq!(result["eventsMerged"], 0);
                assert!(result["pushedBundleSha256"].is_null());
            }
            if round >= 3 {
                assert_eq!(result["idempotentSkips"], 1);
            }
            assert_eq!(
                count(ctx, "SELECT count(*) FROM event WHERE seq=1").await,
                1
            );
            assert_eq!(
                count(
                    ctx,
                    "SELECT count(*) FROM event WHERE seq IN (3,4) AND story_id<>'s'"
                )
                .await,
                2
            );
            assert_eq!(count(ctx, "SELECT count(*) FROM event_body_fts").await, 5);
        }
    }
}

fn device() -> (TempDir, Context) {
    let home = tempdir().unwrap();
    let ctx = Context {
        db: crate::test_db(home.path()),
        data_dir: home.path().into(),
        secrets: Arc::new(provider_core::InMemorySecretStore::default()),
    };
    (home, ctx)
}
fn folder(path: &Path, pass: &str) -> Input {
    Input {
        target_kind: "folder".into(),
        folder_path: Some(path.to_str().unwrap().into()),
        passphrase: Some(pass.into()),
        ..Default::default()
    }
}
async fn count(ctx: &Context, sql: &'static str) -> i64 {
    ctx.db
        .execute_read(move |tx| Ok(tx.query_row(sql, [], |r| r.get(0))?))
        .await
        .unwrap()
}
async fn sync(
    ctx: &Context,
    target: &dyn SyncTarget,
    mode: &str,
    initialize: bool,
) -> Result<Value> {
    let prepared = prepare_with_target(
        ctx,
        &ctx.current().await?,
        target,
        mode,
        initialize,
        async { Ok(()) },
    )
    .await?;
    ctx.db
        .execute_control_write(move |tx| prepared.apply(tx, &new_id()))
        .await
}
#[tokio::test]
async fn pinned_targets_are_independent_and_cannot_be_rekeyed() {
    let (_home, ctx) = device();
    let (a, b) = (tempdir().unwrap(), tempdir().unwrap());
    let ta = FolderTarget::new(&ctx.data_dir, a.path()).unwrap();
    ctx.configure(folder(a.path(), "first")).await.unwrap();
    let old = ctx.current().await.unwrap();
    let slot: String = ctx
        .db
        .execute_read(|tx| {
            Ok(tx.query_row(
                "SELECT passphrase_secret_ref FROM sync_device_config",
                [],
                |r| r.get(0),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(uuid::Uuid::parse_str(&slot).unwrap().get_version_num(), 4);
    // Exercise the platform's actual UUID parser with a fresh, unused slot.
    use provider_core::SecretStore;
    let platform = provider_core::PlatformSecretStore::new(&ctx.data_dir);
    assert!(platform.get(&slot).unwrap().is_none());
    assert!(platform.get(&format!("passphrase:{slot}")).is_err());
    assert_eq!(
        sync(&ctx, &ta, "full", false).await.unwrap_err().code(),
        "SYNC_REMOTE_NOT_INITIALIZED"
    );
    sync(&ctx, &ta, "full", true).await.unwrap();
    let (_other, joiner) = device();
    joiner
        .configure(folder(a.path(), "incorrect"))
        .await
        .unwrap();
    assert_eq!(
        sync(&joiner, &ta, "pull_only", false)
            .await
            .unwrap_err()
            .code(),
        "SYNC_PASSPHRASE_MISMATCH"
    );
    assert_eq!(
        count(&joiner, "SELECT count(*) FROM sync_target_state").await,
        0
    );
    let fp = ctx.status().await.unwrap()["keyFingerprint"].clone();
    for input in [
        folder(a.path(), "wrong"),
        Input {
            passphrase: None,
            clear_passphrase: Some(true),
            ..folder(a.path(), "")
        },
    ] {
        assert_eq!(
            ctx.configure(input).await.unwrap_err().code(),
            "SYNC_REKEY_NOT_SUPPORTED"
        );
    }
    ctx.configure(folder(b.path(), "second")).await.unwrap();
    assert!(ctx.secrets.get(&slot).unwrap().is_none());
    let tb = FolderTarget::new(&ctx.data_dir, b.path()).unwrap();
    sync(&ctx, &tb, "full", true).await.unwrap();
    assert_ne!(ctx.status().await.unwrap()["keyFingerprint"], fp);
    ctx.configure(folder(a.path(), "first")).await.unwrap();
    assert_eq!(ctx.status().await.unwrap()["keyFingerprint"], fp);
    assert_eq!(
        count(&ctx, "SELECT count(*) FROM sync_target_state").await,
        2
    );
    assert_eq!(
        prepare(&ctx, &old, "full", true, async { Ok(()) })
            .await
            .err()
            .unwrap()
            .code(),
        "SYNC_CONFIG_CHANGED"
    );
    assert!(sync(&ctx, &ta, "full", false).await.unwrap()["pushedBundleSha256"].is_null());
    ta.delete(META).await.unwrap();
    assert_eq!(
        sync(&ctx, &ta, "full", true).await.unwrap_err().code(),
        "SYNC_META_MISSING"
    );
}

async fn pin(ctx: &Context, target: &dyn SyncTarget) -> Pin {
    let cfg = ctx.current().await.unwrap();
    handshake::open(ctx, &cfg, target, true, &mut Some(async { Ok(()) }))
        .await
        .unwrap()
}
/// A folder that stops working after some reads and writes of pieces.
struct Flaky<'a> {
    inner: &'a FolderTarget,
    left: std::sync::atomic::AtomicI32,
}
impl<'a> Flaky<'a> {
    fn new(inner: &'a FolderTarget, left: i32) -> Self {
        Self {
            inner,
            left: left.into(),
        }
    }
    fn spend(&self, name: &str) -> Result<()> {
        use std::sync::atomic::Ordering::SeqCst;
        if name.starts_with("pieces/") && self.left.fetch_sub(1, SeqCst) <= 0 {
            return Err(REMOTE);
        }
        Ok(())
    }
}
#[async_trait::async_trait]
impl SyncTarget for Flaky<'_> {
    fn kind(&self) -> &'static str {
        self.inner.kind()
    }
    fn target_key(&self) -> String {
        self.inner.target_key()
    }
    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>> {
        self.inner.list(prefix).await
    }
    async fn get_bytes(&self, name: &str, max: usize) -> Result<Vec<u8>> {
        self.spend(name)?;
        self.inner.get_bytes(name, max).await
    }
    async fn put_bytes(&self, name: &str, data: &[u8]) -> Result<String> {
        self.spend(name)?;
        self.inner.put_bytes(name, data).await
    }
    async fn put_bytes_if_absent(&self, name: &str, data: &[u8]) -> Result<Option<String>> {
        self.inner.put_bytes_if_absent(name, data).await
    }
    async fn delete(&self, name: &str) -> Result<()> {
        self.inner.delete(name).await
    }
}
/// Two devices that share a folder. The first has one story and has published it.
async fn pair() -> ([(TempDir, Context); 2], TempDir, FolderTarget) {
    let devices = [device(), device()];
    let remote = tempdir().unwrap();
    let target = FolderTarget::new(&devices[0].1.data_dir, remote.path()).unwrap();
    for (_, ctx) in &devices {
        ctx.configure(folder(remote.path(), "pass")).await.unwrap();
    }
    init(&devices[0].1.db).await;
    sync(&devices[0].1, &target, "push_only", true)
        .await
        .unwrap();
    (devices, remote, target)
}
async fn say(ctx: &Context, from: i64, to: i64) {
    ctx.db
        .execute_write(move |tx| {
            for n in from..=to {
                crate::tests::append(tx, "s", &format!("line-{n:05}"))?;
            }
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn one_more_line_sends_only_what_it_touched() {
    let ([(_h1, a), (_h2, b)], _remote, target) = pair().await;
    say(&a, 1, 2500).await;
    let first = sync(&a, &target, "full", false).await.unwrap();
    let all = first["piecesSent"].as_u64().unwrap();
    assert!(all >= 5, "{first}");
    let got = sync(&b, &target, "full", false).await.unwrap();
    assert_eq!(got["eventsMerged"], 2501);
    for n in 0..3 {
        say(&a, 3000 + n, 3000 + n).await;
        let sent = sync(&a, &target, "full", false).await.unwrap();
        assert!(sent["piecesSent"].as_u64().unwrap() <= 2, "{sent}");
        let got = sync(&b, &target, "full", false).await.unwrap();
        assert_eq!(got["eventsMerged"], 1);
        assert!(got["piecesReceived"].as_u64().unwrap() <= 2, "{got}");
    }
    // What nobody lists any more is gone after a while.
    let listed = target.list("pieces/").await.unwrap().len() as u64;
    assert!(listed <= 2 * all + 8, "{listed} for {all}");
}

#[tokio::test]
async fn an_interrupted_exchange_goes_on_where_it_stopped() {
    let ([(_h1, a), (_h2, b)], _remote, target) = pair().await;
    say(&a, 1, 2500).await;
    let mut tries = 0;
    let sent = loop {
        match sync(&a, &Flaky::new(&target, 3), "push_only", false).await {
            Ok(done) => break done,
            Err(e) => assert_eq!(e.code(), "SYNC_REMOTE_ERROR"),
        }
        tries += 1;
    };
    assert!(tries > 0 && sent["piecesSent"].as_u64().unwrap() <= 3);
    let mut tries = 0;
    loop {
        match sync(&b, &Flaky::new(&target, 3), "pull_only", false).await {
            Ok(_) => break,
            Err(e) => assert_eq!(e.code(), "SYNC_REMOTE_ERROR"),
        }
        // Nothing half-told is ever shown.
        assert_eq!(count(&b, "SELECT count(*) FROM event").await, 0);
        tries += 1;
    }
    assert!(tries > 0);
    assert_eq!(count(&b, "SELECT count(*) FROM event").await, 2501);
}

#[tokio::test]
async fn a_long_history_and_rollbacks_are_told_apart() {
    let ([(_da, a), (_db, b)], path, t) = pair().await;
    sync(&b, &t, "pull_only", false).await.unwrap();
    let name = t.list("devices/").await.unwrap().remove(0).name;
    let gen1 = t.get_bytes(&name, MAX_BUNDLE_JSON_BYTES).await.unwrap();
    t.put_bytes(&name, b"corrupt").await.unwrap();
    sync(&a, &t, "push_only", false).await.unwrap();
    let gen2 = t.get_bytes(&name, MAX_BUNDLE_JSON_BYTES).await.unwrap();
    assert_ne!(gen1, gen2);
    a.db.execute_write(|tx| {
        for n in 0..260 {
            story_core::mutate_event(
                tx,
                &memory_core::MemoryMutationHook,
                "s",
                1,
                story_core::EventMutation::EditBody(format!("edit{n}")),
            )?;
        }
        Ok(())
    })
    .await
    .unwrap();
    sync(&a, &t, "push_only", false).await.unwrap();
    let gen3 = t.get_bytes(&name, MAX_BUNDLE_JSON_BYTES).await.unwrap();
    let watermark = "SELECT highest_seen_generation FROM sync_peer_watermarks";
    let rev = "SELECT rev FROM event WHERE story_id='s' AND seq=1";
    sync(&b, &t, "pull_only", false).await.unwrap();
    assert_eq!(count(&b, watermark).await, 3);
    assert_eq!(count(&b, rev).await, 261);
    assert_eq!(
        count(&b, "SELECT count(*) FROM event_version_ancestry").await,
        261
    );
    t.put_bytes(&name, &gen2).await.unwrap();
    assert_eq!(
        sync(&b, &t, "pull_only", false).await.unwrap_err().code(),
        "SYNC_ROLLBACK_DETECTED"
    );
    // Another content under a number that was seen before.
    let pin = pin(&a, &t).await;
    let aad = format!("sandcastle-e2ee-v1:1:bundle:{name}:{}", pin.generation);
    let open = |data: &[u8]| -> SyncBundleV2 {
        let plain = pin.keys.open(Kind::Bundle, aad.as_bytes(), data).unwrap();
        serde_json::from_slice(&plain).unwrap()
    };
    let seal = |value: Value| {
        let plain = serde_json::to_vec(&value).unwrap();
        pin.keys.seal(Kind::Bundle, aad.as_bytes(), &plain).unwrap()
    };
    let mut forged = open(&gen2);
    forged.device_generation = 3;
    t.put_bytes(&name, &seal(json!(forged))).await.unwrap();
    assert_eq!(
        sync(&b, &t, "pull_only", false).await.unwrap_err().code(),
        "SYNC_GENERATION_CONFLICT"
    );
    // Someone who made up a digest, and programs of another age.
    let (_dc, c) = device();
    c.configure(folder(path.path(), "pass")).await.unwrap();
    let mut wrong = open(&gen3);
    wrong.pieces.pop();
    for (value, code) in [
        (json!(wrong), "SYNC_BUNDLE_INVALID"),
        (json!({"formatVersion": 2}), "SYNC_OTHER_DEVICE_OUTDATED"),
        (json!({"formatVersion": 4}), "SYNC_THIS_DEVICE_OUTDATED"),
    ] {
        t.put_bytes(&name, &seal(value)).await.unwrap();
        assert_eq!(
            sync(&c, &t, "pull_only", false).await.unwrap_err().code(),
            code
        );
    }
    // A piece that is broken or gone is put back by the one who has it.
    t.put_bytes(&name, &gen3).await.unwrap();
    let piece = t.list("pieces/").await.unwrap();
    let used = open(&gen3).pieces[0].sha256.clone();
    let piece = piece.iter().find(|e| e.name.ends_with(&used)).unwrap();
    for (bytes, code) in [
        (
            Some(vec![0; piece.size as usize]),
            "SYNC_BLOB_INTEGRITY_FAILED",
        ),
        (None, "SYNC_MISSING_BLOB"),
    ] {
        match bytes {
            Some(bytes) => drop(t.put_bytes(&piece.name, &bytes).await.unwrap()),
            None => t.delete(&piece.name).await.unwrap(),
        }
        std::fs::remove_dir_all(c.data_dir.join("sync-pieces")).ok();
        assert_eq!(
            sync(&c, &t, "pull_only", false).await.unwrap_err().code(),
            code
        );
        assert_eq!(count(&c, "SELECT count(*) FROM event").await, 0);
        let repaired = sync(&a, &t, "push_only", false).await.unwrap();
        assert_eq!(repaired["piecesSent"], 1);
    }
    sync(&c, &t, "pull_only", false).await.unwrap();
    assert_eq!(count(&c, rev).await, 261);
}

#[tokio::test]
async fn same_length_corrupted_local_blob_is_never_pushed_and_is_repaired() {
    let (_da, a) = device();
    let (_db, b) = device();
    let remote = tempdir().unwrap();
    let target_a = FolderTarget::new(&a.data_dir, remote.path()).unwrap();
    let target_b = FolderTarget::new(&b.data_dir, remote.path()).unwrap();
    for ctx in [&a, &b] {
        ctx.configure(folder(remote.path(), "blob-verify-pass"))
            .await
            .unwrap();
    }
    init(&a.db).await;

    let valid_bytes = b"authentic-17-byte";
    let corrupt_same_len = b"corrupted-17-byte";
    assert_eq!(valid_bytes.len(), corrupt_same_len.len());
    let hash = a
        .blob_put(
            "application/octet-stream".into(),
            STANDARD.encode(valid_bytes),
        )
        .await
        .unwrap()["sha256"]
        .as_str()
        .unwrap()
        .to_owned();

    // Publish valid blob + bundle from A so matching remote evidence exists in sync_remote_blobs.
    let first_push = sync(&a, &target_a, "push_only", true).await.unwrap();
    assert_eq!(first_push["blobsUploaded"], 1);
    assert_eq!(count(&a, "SELECT count(*) FROM sync_remote_blobs").await, 1);

    // 1) Corrupt A's local blob in place with exact same byte length.
    // The broken bytes must not reach the remote. The good copy there replaces them.
    let local_a_blob = a.data_dir.join("blobs").join(&hash);
    std::fs::write(&local_a_blob, corrupt_same_len).unwrap();
    a.db.execute_write(|tx| crate::tests::append(tx, "s", "after-corrupt"))
        .await
        .unwrap();
    let repaired = sync(&a, &target_a, "push_only", false).await.unwrap();
    assert_eq!(repaired["blobsRestored"], 1);
    assert_eq!(repaired["blobsUploaded"], 0);
    assert!(repaired["pushedBundleSha256"].is_string());
    assert_eq!(std::fs::read(&local_a_blob).unwrap(), valid_bytes);

    // 2) Pre-seed B's local blob directory with a same-length corrupted file for `hash`.
    // Pull MUST detect the SHA-256 mismatch, re-download from remote, and repair local bytes!
    let local_b_blobs_dir = b.data_dir.join("blobs");
    std::fs::create_dir_all(&local_b_blobs_dir).unwrap();
    let local_b_blob = local_b_blobs_dir.join(&hash);
    std::fs::write(&local_b_blob, corrupt_same_len).unwrap();

    let pulled = sync(&b, &target_b, "pull_only", false).await.unwrap();
    assert_eq!(pulled["blobsDownloaded"], 1);
    assert_eq!(std::fs::read(&local_b_blob).unwrap(), valid_bytes);
    assert_eq!(
        b.blob_get(hash).await.unwrap()["dataB64"],
        STANDARD.encode(valid_bytes)
    );
}

/// A device that has published one picture, and where the picture lies.
async fn with_picture() -> (TempDir, Context, TempDir, FolderTarget, std::path::PathBuf) {
    let (home, ctx) = device();
    let remote = tempdir().unwrap();
    let target = FolderTarget::new(&ctx.data_dir, remote.path()).unwrap();
    ctx.configure(folder(remote.path(), "pass")).await.unwrap();
    init(&ctx.db).await;
    let put = ctx.blob_put("image/png".into(), STANDARD.encode(PICTURE));
    let hash = put.await.unwrap()["sha256"].as_str().unwrap().to_owned();
    let uploaded = sync(&ctx, &target, "full", true).await.unwrap();
    assert_eq!(uploaded["blobsUploaded"], 1);
    let file = ctx.data_dir.join("blobs").join(hash);
    (home, ctx, remote, target, file)
}
const PICTURE: &[u8] = b"a picture";

#[tokio::test]
async fn a_picture_missing_or_broken_here_comes_back_from_the_remote() {
    let (_home, ctx, _remote, target, file) = with_picture().await;
    for mode in ["full", "push_only", "pull_only"] {
        for broken in [None, Some(b"b picture".as_slice()), Some(b"short")] {
            match broken {
                None => std::fs::remove_file(&file).unwrap(),
                Some(bytes) => std::fs::write(&file, bytes).unwrap(),
            }
            let result = sync(&ctx, &target, mode, false).await.unwrap();
            assert_eq!(
                (&result["blobsRestored"], &result["blobsLost"]),
                (&json!(1), &json!(0)),
                "{mode}"
            );
            assert_eq!(std::fs::read(&file).unwrap(), PICTURE);
        }
    }
    let quiet = sync(&ctx, &target, "full", false).await.unwrap();
    assert_eq!(
        (&quiet["blobsRestored"], &quiet["blobsLost"]),
        (&json!(0), &json!(0))
    );
}

#[tokio::test]
async fn a_picture_deleted_here_comes_back_only_when_it_is_used_again() {
    let (_home, a, remote, target, _) = with_picture().await;
    let (_other, b) = device();
    b.configure(folder(remote.path(), "pass")).await.unwrap();
    let hash = sha(PICTURE);
    let has = |ctx: &Context| {
        let (db, hash) = (ctx.db.clone(), hash.clone());
        async move {
            db.execute_read(move |tx| {
                Ok(tx
                    .prepare("SELECT 1 FROM sync_blobs WHERE sha256=?")?
                    .exists([hash])?)
            })
            .await
            .unwrap()
        }
    };
    sync(&b, &target, "full", false).await.unwrap();
    assert!(has(&b).await);

    let gone = hash.clone();
    b.db.execute_write(move |tx| story_core::delete_blob(tx, &gone))
        .await
        .unwrap();
    blobs::discard(&b.data_dir, &hash).unwrap();
    a.db.execute_write(|tx| crate::tests::append(tx, "s", &new_id()))
        .await
        .unwrap();
    sync(&a, &target, "full", false).await.unwrap();
    let quiet = sync(&b, &target, "full", false).await.unwrap();
    assert_eq!(quiet["blobsDownloaded"], 0);
    assert!(!has(&b).await && !b.data_dir.join("blobs").join(&hash).exists());

    let used = hash.clone();
    a.db.execute_write(move |tx| {
        tx.execute(
            "INSERT INTO person(id,name,kind,meta_json,created_at,updated_at) VALUES('face','Face','character',?,1,1)",
            [json!({ "avatarBlobSha256": used }).to_string()],
        )?;
        assert_eq!(
            story_core::delete_blob(tx, &used).unwrap_err().code(),
            "BLOB_IN_USE"
        );
        Ok(())
    })
    .await
    .unwrap();
    sync(&a, &target, "full", false).await.unwrap();
    sync(&b, &target, "full", false).await.unwrap();
    assert!(has(&b).await);
    sync(&b, &target, "full", false).await.unwrap();
    assert!(b.data_dir.join("blobs").join(&hash).exists());
}

#[tokio::test]
async fn a_picture_that_is_gone_everywhere_does_not_stop_the_rest() {
    let (_home, a, remote, target, file) = with_picture().await;
    let (_other, b) = device();
    b.configure(folder(remote.path(), "pass")).await.unwrap();
    let name = format!("blobs/{}", sha(PICTURE));
    let copy = target.get_bytes(&name, 1024).await.unwrap();

    // What was changed on the remote is not used either.
    for forged in [None, Some(vec![0; copy.len()])] {
        std::fs::remove_file(&file).ok();
        match forged {
            None => target.delete(&name).await.unwrap(),
            Some(bytes) => drop(target.put_bytes(&name, &bytes).await.unwrap()),
        }
        a.db.execute_write(|tx| crate::tests::append(tx, "s", &new_id()))
            .await
            .unwrap();
        let result = sync(&a, &target, "full", false).await.unwrap();
        assert_eq!(
            (&result["blobsRestored"], &result["blobsLost"]),
            (&json!(0), &json!(1))
        );
        assert!(result["pushedBundleSha256"].is_string());
        assert!(!file.exists());
        assert!(
            sync(&b, &target, "pull_only", false).await.unwrap()["eventsMerged"]
                .as_u64()
                .unwrap()
                > 0
        );
    }

    // Another device still had it.
    b.blob_put("image/png".into(), STANDARD.encode(PICTURE))
        .await
        .unwrap();
    sync(&b, &target, "push_only", false).await.unwrap();
    let result = sync(&a, &target, "full", false).await.unwrap();
    assert_eq!(
        (&result["blobsRestored"], &result["blobsLost"]),
        (&json!(1), &json!(0))
    );
    assert_eq!(std::fs::read(&file).unwrap(), PICTURE);
}

#[test]
fn a_bundle_says_which_format_it_is() {
    let mut bundle = SyncBundleV2 {
        format_version: FORMAT,
        device_id: "d".into(),
        device_generation: 1,
        database_id: "db".into(),
        restore_generation: 1,
        key_generation_id: "k".into(),
        key_fingerprint: "f".into(),
        exported_at_ms: 0,
        logical_digest: String::new(),
        required_blobs: vec![],
        pieces: vec![],
        retired: vec![],
    };
    let current = bundle.digest().unwrap();
    bundle.format_version = 2;
    assert_ne!(bundle.digest().unwrap(), current);
}
