use super::*;
use crate::{config::Input, tests::init};
use std::{path::Path, sync::Arc};
use tempfile::{tempdir, TempDir};

mod drive;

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

// Start near the real cumulative limit to exercise continuation without
// committing thousands of tiny files on every test run.
async fn run<'a>(ctx: &'a Context, target: &'a dyn SyncTarget, spent: usize) -> Run<'a> {
    let cfg = ctx.current().await.unwrap();
    let pin = handshake::open(ctx, &cfg, target, true, &mut Some(async { Ok(()) }))
        .await
        .unwrap();
    Run {
        ctx,
        target,
        pin,
        prepared: Prepared {
            cfg,
            mode: "full".into(),
            pushed: None,
            uploaded: 0,
            downloaded: 0,
            staged: vec![],
        },
        usage: Usage {
            blob_count: spent,
            ..Default::default()
        },
    }
}
#[tokio::test]
async fn authenticated_ancestry_resumes_and_repairs_without_partial_domain_writes() {
    let (_da, a) = device();
    let (_db, b) = device();
    let path = tempdir().unwrap();
    let t = FolderTarget::new(&a.data_dir, path.path()).unwrap();
    for ctx in [&a, &b] {
        ctx.configure(folder(path.path(), "pass")).await.unwrap();
    }
    init(&a.db).await;
    sync(&a, &t, "push_only", true).await.unwrap();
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
    a.blob_put("text/plain".into(), STANDARD.encode("fixture"))
        .await
        .unwrap();
    assert_eq!(a.blob_images().await.unwrap(), serde_json::json!([]));
    let mut first = run(&a, &t, 999).await;
    assert_eq!(
        first
            .push(&mut Some(async { Ok(()) }))
            .await
            .unwrap_err()
            .code(),
        "SYNC_QUOTA_CONTINUE"
    );
    assert_eq!(count(&a, "SELECT count(*) FROM sync_blobs").await, 2);
    assert_eq!(count(&a, "SELECT count(*) FROM sync_remote_blobs").await, 1);
    assert_eq!(
        t.get_bytes(&name, MAX_BUNDLE_JSON_BYTES).await.unwrap(),
        gen2
    );
    assert_eq!(
        sync(&a, &t, "push_only", false).await.unwrap()["blobsUploaded"],
        1
    );
    let gen3 = t.get_bytes(&name, MAX_BUNDLE_JSON_BYTES).await.unwrap();
    let mut pull = run(&b, &t, 999).await;
    assert_eq!(pull.pull().await.unwrap_err().code(), "SYNC_QUOTA_CONTINUE");
    let watermark = "SELECT highest_seen_generation FROM sync_peer_watermarks";
    let rev = "SELECT rev FROM event WHERE story_id='s' AND seq=1";
    assert_eq!(count(&b, watermark).await, 3);
    assert_eq!(count(&b, rev).await, 1);
    t.put_bytes(&name, &gen2).await.unwrap();
    assert_eq!(
        sync(&b, &t, "pull_only", false).await.unwrap_err().code(),
        "SYNC_ROLLBACK_DETECTED"
    );
    t.put_bytes(&name, &gen3).await.unwrap();
    assert_eq!(
        sync(&b, &t, "pull_only", false).await.unwrap()["blobsDownloaded"],
        1
    );
    assert_eq!(count(&b, rev).await, 261);
    assert_eq!(
        count(&b, "SELECT count(*) FROM event_version_ancestry").await,
        261
    );
    // A fresh peer accepts the same digest at generation 3 and fences generation 2.
    let (_dc, c) = device();
    c.configure(folder(path.path(), "pass")).await.unwrap();
    t.put_bytes(&name, &gen1).await.unwrap();
    sync(&c, &t, "pull_only", false).await.unwrap();
    let mut bundle: SyncBundleV1 = serde_json::from_slice(
        &pull
            .pin
            .keys
            .open(Kind::Bundle, pull.aad("bundle", &name).as_bytes(), &gen1)
            .unwrap(),
    )
    .unwrap();
    for generation in [3, 2] {
        bundle.device_generation = generation;
        let data = pull
            .pin
            .keys
            .seal(
                Kind::Bundle,
                pull.aad("bundle", &name).as_bytes(),
                &serde_json::to_vec(&bundle).unwrap(),
            )
            .unwrap();
        t.put_bytes(&name, &data).await.unwrap();
        let result = sync(&c, &t, "pull_only", false).await;
        if generation == 3 {
            assert_eq!(result.unwrap()["idempotentSkips"], 1)
        } else {
            assert_eq!(result.unwrap_err().code(), "SYNC_ROLLBACK_DETECTED")
        }
        assert_eq!(count(&c, watermark).await, 3);
        assert_eq!(
            count(&c, "SELECT applied_generation FROM sync_applied_bundles").await,
            3
        );
    }
    // Same generation, different digest must be rejected before downloading blobs.
    t.put_bytes(&name, &gen3).await.unwrap();
    assert_eq!(
        sync(&c, &t, "pull_only", false).await.unwrap_err().code(),
        "SYNC_GENERATION_CONFLICT"
    );
    let blob = format!("blobs/{}", sha(b"fixture"));
    // Roll back the published bundle as well as removing the required blob.
    t.put_bytes(&name, &gen1).await.unwrap();
    t.delete(&blob).await.unwrap();
    assert!(sync(&a, &t, "push_only", false).await.unwrap()["pushedBundleSha256"].is_string());
    t.delete(&blob).await.unwrap();
    assert_eq!(
        sync(&c, &t, "pull_only", false).await.unwrap_err().code(),
        "SYNC_MISSING_BLOB"
    );
    assert_eq!(count(&c, watermark).await, 4);
    t.put_bytes(&name, &gen1).await.unwrap();
    sync(&a, &t, "push_only", false).await.unwrap();
    t.put_bytes(&blob, &[0; OVERHEAD + 7]).await.unwrap();
    assert_eq!(
        sync(&c, &t, "pull_only", false).await.unwrap_err().code(),
        "SYNC_BLOB_INTEGRITY_FAILED"
    );
    assert_eq!(count(&c, watermark).await, 5);
    assert_eq!(count(&c, rev).await, 1);
    assert_eq!(count(&c, "SELECT count(*) FROM sync_blobs").await, 0);
    let repaired = sync(&a, &t, "push_only", false).await.unwrap();
    assert_eq!(repaired["blobsUploaded"], 1);
    assert!(repaired["pushedBundleSha256"].is_null());
    let mut malformed: SyncBundleV1 = serde_json::from_slice(
        &pull
            .pin
            .keys
            .open(Kind::Bundle, pull.aad("bundle", &name).as_bytes(), &gen3)
            .unwrap(),
    )
    .unwrap();
    malformed.required_blobs[0].byte_len += 1;
    malformed.logical_digest = malformed.digest().unwrap();
    malformed.device_generation = 6;
    let data = pull
        .pin
        .keys
        .seal(
            Kind::Bundle,
            pull.aad("bundle", &name).as_bytes(),
            &serde_json::to_vec(&malformed).unwrap(),
        )
        .unwrap();
    t.put_bytes(&name, &data).await.unwrap();
    assert_eq!(
        sync(&c, &t, "pull_only", false).await.unwrap_err().code(),
        "SYNC_BLOB_INTEGRITY_FAILED"
    );
    for _ in 0..2 {
        t.put_bytes(&name, &gen1).await.unwrap();
        sync(&a, &t, "push_only", false).await.unwrap();
    }
    sync(&c, &t, "pull_only", false).await.unwrap();
    assert_eq!(count(&c, rev).await, 261);
}

#[tokio::test]
async fn same_length_corrupted_local_blob_fails_push_closed_and_repairs_on_pull() {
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
    // Even though matching remote evidence exists (and even with or without new events),
    // push MUST fail closed with BLOB_CORRUPTED!
    let local_a_blob = a.data_dir.join("blobs").join(&hash);
    std::fs::write(&local_a_blob, corrupt_same_len).unwrap();
    assert_eq!(
        sync(&a, &target_a, "push_only", false)
            .await
            .unwrap_err()
            .code(),
        "BLOB_CORRUPTED"
    );
    a.db.execute_write(|tx| crate::tests::append(tx, "s", "after-corrupt"))
        .await
        .unwrap();
    assert_eq!(
        sync(&a, &target_a, "push_only", false)
            .await
            .unwrap_err()
            .code(),
        "BLOB_CORRUPTED"
    );

    // Restore A's valid local blob so A can publish generation 2 cleanly.
    std::fs::write(&local_a_blob, valid_bytes).unwrap();
    assert!(
        sync(&a, &target_a, "push_only", false).await.unwrap()["pushedBundleSha256"].is_string()
    );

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
