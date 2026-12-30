use super::*;
use ipc::{
    phase6_commands::{configure, conflicts, export, resolve, restore},
    BackupExportInputV1, BackupRestoreInputV1, BackupRestoreModeV1 as Mode, SyncConfigureInputV1, SyncConflictActionV1 as Keep, SyncRunModeV1,
    SyncRunOutcomePayloadV1, SyncStartInputV1, SyncTargetKindV1,
};

#[tokio::test]
async fn queued_jobs_stay_fenced_when_the_caller_is_dropped() {
    let env = Env::new(None).await;
    let (release, wait) = std::sync::mpsc::channel();
    let (entered, start) = tokio::sync::oneshot::channel();
    let store = env.store.clone();
    let caller = tokio::spawn(async move {
        let op = store.operation().await;
        op.db
            .execute_control_write(move |tx| {
                tx.execute("UPDATE story SET title='pending'", [])?;
                entered.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(())
            })
            .await
    });
    start.await.unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    assert!(env.store.gate.lock.try_write().is_err());
    release.send(()).unwrap();
    assert_eq!(env.count("SELECT count(*) FROM story WHERE title='pending'").await, 1);
    assert!(env.store.gate.lock.try_write().is_ok());
    env.close().await;
}

#[tokio::test]
async fn merge_and_generation_hold_the_gate_between_actor_jobs() {
    let mut env = Env::new(None).await;
    let files = tempfile::tempdir().unwrap();
    let path = files.path().join("book.scbackup").to_str().unwrap().to_owned();
    export(
        &env.store,
        BackupExportInputV1 {
            dest_path: path.clone(),
            passphrase: None,
        },
    )
    .await
    .unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    let lock = env.store.gate.lock.clone();
    env.store.gate.checkpoint = Some(Arc::new(move |point| {
        assert!(lock.try_write().is_err(), "replace interleaved at {point}");
        log.lock().unwrap().push(point.to_string());
    }));
    restore(
        &env.store,
        &env.mgr,
        BackupRestoreInputV1 {
            source_path: path,
            mode: Mode::Merge,
            passphrase: None,
            confirm_replace: None,
        },
    )
    .await
    .unwrap();
    assert!(env.store.gate.lock.try_write().is_ok());
    let task = env.start("fenced").await;
    let mut kept: serde_json::Value = serde_json::from_str(&task.spec_json).unwrap();
    let pinned = kept.as_object_mut().unwrap();
    // Admission pins who could see what then, which the merge raised.
    let epoch = env.store.refresh_visibility_epoch().await;
    assert!(epoch > 1);
    assert_eq!(pinned.remove("expectedVisibilityEpoch"), Some(serde_json::json!(epoch.to_string())));
    assert_eq!(pinned.remove("expectedRestoreGeneration"), Some(serde_json::json!("1")));
    assert_eq!(kept, serde_json::to_value(validate(input("fenced")).unwrap()).unwrap());
    assert_eq!(env.wait("fenced").await.status, TaskStatus::Completed);
    assert_eq!(*seen.lock().unwrap(), ["before_vacuum", "after_staging", "before_generation_submit"]);
    env.close().await;
}

#[tokio::test]
async fn replacement_fences_old_resumes_and_rehydrates_generation_after_restart() {
    let env = Env::new(None).await;
    let fake = task_core::FakeTaskSpec {
        spec_version: 1,
        scope_key: "phase6".into(),
        behavior: task_core::FakeBehavior::Fail {
            delay_ms: 0,
            code: "FAIL".into(),
            message: "test".into(),
            retryable: true,
            dispatch_first: false,
        },
    };
    let (json, fingerprint) = fake.canonical_json_and_fingerprint(task_core::FAKE_TASK_TYPE).unwrap();
    let old = task_envelope::submit_fake(&env.store, &env.mgr, "old".into(), fake).await.unwrap().task;
    assert_eq!(old.spec_json, json);
    assert_eq!(old.input_fingerprint, fingerprint);
    assert_eq!(old.spec_version, 1);
    assert_eq!(env.wait("old").await.status, TaskStatus::Failed);
    let external = tempfile::tempdir().unwrap();
    let path = external.path().join("test.scbackup").to_str().unwrap().to_owned();
    let output = export(
        &env.store,
        BackupExportInputV1 {
            dest_path: path.clone(),
            passphrase: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(output.schema_version, 21);
    let mut input = BackupRestoreInputV1 {
        source_path: path,
        passphrase: None,
        mode: Mode::Replace,
        confirm_replace: None,
    };
    assert_eq!(restore(&env.store, &env.mgr, input.clone()).await.unwrap_err().code(), "VALIDATION_ERROR");
    input.confirm_replace = Some(true);
    let op = env.store.operation().await;
    assert_eq!(
        restore(&env.store, &env.mgr, input.clone()).await.unwrap_err().code(),
        "RESTORE_BLOCKED_ACTIVE_TASKS"
    );
    drop(op);
    let merged = restore(
        &env.store,
        &env.mgr,
        BackupRestoreInputV1 {
            mode: Mode::Merge,
            ..input.clone()
        },
    )
    .await
    .unwrap();
    assert!(std::path::Path::new(&merged.pre_restore_backup_path).is_file());
    assert_eq!(env.store.gate.current(), 1);
    let result = restore(&env.store, &env.mgr, input).await.unwrap();
    assert!(std::path::Path::new(&result.pre_restore_backup_path).is_file());
    assert_eq!(env.store.gate.current(), 2);
    assert_eq!(
        task_envelope::verify_resume(&env.store, &env.mgr, &old.id).await.unwrap_err().code,
        "RESTORE_GENERATION_MISMATCH"
    );
    let fresh = env.start("new").await;
    assert_eq!(fresh.spec_version, 2);
    assert_eq!(env.wait("new").await.status, TaskStatus::Completed);
    env.close().await;
    let store = StoryStore::open_file(env.dir.path()).unwrap();
    let mgr = TaskManager::open_file_default(store.task_path.clone()).unwrap();
    initialize(&mgr, &store).await.unwrap();
    assert_eq!(store.gate.current(), 2);
    task_envelope::verify_resume(&store, &mgr, &fresh.id).await.unwrap();
    assert_eq!(
        task_envelope::verify_resume(&store, &mgr, &old.id).await.unwrap_err().code,
        "RESTORE_GENERATION_MISMATCH"
    );
    mgr.shutdown(Duration::from_secs(4)).await;
    assert!(store.db.drain_and_close(Duration::from_secs(4)).await);
}

#[tokio::test]
async fn relocated_request_uses_effective_story_for_generation_and_receipt() {
    let env = Env::new(None).await;
    env.store
        .db
        .execute_write(|tx| {
            tx.execute_batch(
                "INSERT INTO story(id,title,clock_at,created_at,updated_at,conflict_source_story_id)
            VALUES('syncfork-test','Relocated',0,0,0,'s');",
            )?;
            let mut spec = input("relocated");
            spec.story_id = "syncfork-test".into();
            ensure(tx, &spec, true)?;
            tx.execute_batch(
                "UPDATE event SET uid='syncevt-test',origin_uid='user:relocated' WHERE uid='user:relocated';
            INSERT INTO sync_request_routes VALUES('s','user:relocated','syncfork-test',1,0);",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    env.start("relocated").await;
    let done = env.wait("relocated").await;
    assert_eq!(done.status, TaskStatus::Completed, "{:?}", done.error);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE story_id='s'").await, 0);
    assert_eq!(env.count("SELECT count(*) FROM event WHERE story_id='syncfork-test'").await, 2);
    assert_eq!(env.count("SELECT count(*) FROM generation_receipts").await, 1);
    assert!(admit(&env.store, &env.mgr, input("relocated")).await.unwrap().deduplicated);
    env.close().await;
}

/// A sync left two of the same phone. Whichever is kept has to open when the phone is opened.
#[tokio::test]
async fn the_phone_that_is_kept_is_the_phone() {
    for (keep, stays) in [
        (Keep::KeepOriginalSoftDeleteFork, "daily-m"),
        (Keep::KeepForkSoftDeleteOriginal, "syncfork-x"),
        (Keep::MarkResolved, "daily-m"),
    ] {
        let env = super::phone::daily().await;
        env.sql(
            "INSERT INTO proactive_policies VALUES('daily-m',1,0,0,60000,100,5,1000,0);
             INSERT INTO story(id,title,persona_id,parent_id,fork_seq,fork_revision,meta_json,clock_at,created_at,updated_at)
             SELECT 'syncfork-x',title,persona_id,id,2,99,meta_json,0,0,0 FROM story WHERE id='daily-m';
             INSERT INTO proactive_policies SELECT 'syncfork-x',1,0,0,60000,100,5,1000,0;
             INSERT INTO sync_merge_records(id,sync_run_id,kind,story_id,fork_story_id,fork_seq,remote_device_id,event_uid,created_at)
             VALUES('c','run','auto_fork','daily-m','syncfork-x',3,'pc','e',0);",
        )
        .await;
        let phones = env.store.db.execute_write(move |tx| {
            s::settle_phones(tx)?;
            assert!(resolve(tx, "c".into(), keep)?.resolved);
            let mut stmt = tx.prepare(
                "SELECT s.id,p.enabled FROM story s JOIN proactive_policies p ON p.story_id=s.id
                 WHERE deleted_at IS NULL AND json_extract(meta_json,'$.daily')=1",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?;
            Ok(rows.collect::<s::rusqlite::Result<Vec<_>>>()?)
        });
        assert_eq!(phones.await.unwrap(), [(stays.to_owned(), true)]);
        env.close().await;
    }
}

/// Whoever wrote first keeps the place, on both devices. So on one of them the story holds what the other wrote.
#[tokio::test]
async fn each_device_knows_which_words_are_its_own() {
    let (first, remote) = sync_env(Arc::new(|_| {})).await;
    let (second, _own) = sync_env(Arc::new(|_| {})).await;
    configure(&second.store, folder(remote.path())).await.unwrap();
    let devices = [(&first, "먼저 쓴 말"), (&second, "나중에 쓴 말")];
    for (env, words) in devices {
        let said = event(&input("said"), words.into(), None);
        env.store.db.execute_write(|tx| s::append_event(tx, said).map(drop)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for round in 0..2 {
        for (env, _) in devices {
            start_sync(env, &format!("round-{round}")).await;
            let done = wait_sync(env, &format!("round-{round}")).await;
            assert_eq!(done.status, TaskStatus::Completed, "{:?}", done.error);
        }
    }
    let mut sides = vec![];
    for (env, words) in devices {
        let (theirs, original, branch) = env
            .store
            .db
            .execute_read(|tx| {
                let conflict = conflicts(tx, None, true, None)?.pop().unwrap();
                let said = |id: &str| s::winner(tx, id, conflict.fork_seq.as_ref().unwrap().parse().unwrap()).map(|e| e.body);
                Ok((
                    conflict.original_is_theirs,
                    said(&conflict.story_id)?,
                    said(conflict.fork_story_id.as_ref().unwrap())?,
                ))
            })
            .await
            .unwrap();
        assert_eq!(if theirs { branch } else { original }, words);
        sides.push(theirs);
    }
    assert_eq!(sides, [false, true]);

    // The second device keeps its own words. The first has nothing left to choose, even on a screen from before.
    let settle = |env: &Env, keep| {
        let db = env.store.db.clone();
        async move {
            db.execute_write(move |tx| {
                let id = tx.query_row("SELECT id FROM sync_merge_records", [], |r| r.get(0))?;
                resolve(tx, id, keep).map(drop)
            })
            .await
            .unwrap()
        }
    };
    settle(&second, Keep::KeepForkSoftDeleteOriginal).await;
    for (env, _) in [devices[1], devices[0]] {
        start_sync(env, "settled").await;
        assert_eq!(wait_sync(env, "settled").await.status, TaskStatus::Completed);
    }
    assert_eq!(first.count("SELECT count(*) FROM sync_merge_records WHERE resolved=0").await, 0);
    settle(&first, Keep::KeepOriginalSoftDeleteFork).await;
    for (env, _) in devices {
        let left = "SELECT count(*) FROM story WHERE deleted_at IS NULL AND id GLOB 'syncfork-*'";
        assert_eq!(env.count(left).await, 1);
        env.close().await;
    }
}

fn folder(path: &std::path::Path) -> SyncConfigureInputV1 {
    SyncConfigureInputV1 {
        target_kind: SyncTargetKindV1::Folder,
        folder_path: Some(path.to_str().unwrap().to_owned()),
        passphrase: Some("sync-fixture-only".into()),
        drive_client_id: None,
        drive_account_hint: None,
        lan_peer_id: None,
        lan_target_key: None,
        drive_token_json: None,
        clear_passphrase: None,
        clear_drive_token: None,
    }
}
async fn sync_env(hook: FailpointHook) -> (Env, tempfile::TempDir) {
    let mut env = Env::new(Some(hook)).await;
    env.store.secrets = Arc::new(provider_core::InMemorySecretStore::default());
    sync_jobs::register(&env.mgr, &env.store);
    let remote = tempfile::tempdir().unwrap();
    let status = configure(&env.store, folder(remote.path())).await.unwrap();
    assert!(status.has_passphrase);
    (env, remote)
}
async fn start_sync(env: &Env, id: &str) -> TaskRecord {
    let task = sync_jobs::admit(
        &env.store,
        &env.mgr,
        SyncStartInputV1 {
            request_id: id.into(),
            mode: SyncRunModeV1::Full,
            allow_initialize_remote: Some(true),
        },
    )
    .await
    .unwrap();
    assert!(!task.spec_json.contains("sync-fixture-only"));
    task
}
async fn wait_sync(env: &Env, id: &str) -> TaskRecord {
    tokio::time::timeout(Duration::from_secs(90), async {
        loop {
            if env.mgr.health_stats_sync().active_workers == 0 {
                if let Some(task) = env
                    .mgr
                    .snapshot()
                    .await
                    .unwrap()
                    .tasks
                    .into_iter()
                    .find(|t| t.request_id == id && !matches!(t.status, TaskStatus::Pending | TaskStatus::Running))
                {
                    return task;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn sync_crash_after_receipt_promotes_completed_exactly_once() {
    let (env, _remote) = sync_env(Arc::new(|point| {
        if point == "after_sync_receipt" {
            panic!("simulated finalizer crash")
        }
    }))
    .await;
    let task = start_sync(&env, "crash").await;
    let done = wait_sync(&env, "crash").await;
    assert_eq!(done.status, TaskStatus::Completed, "{:?}", done.error);
    let outcome: SyncRunOutcomePayloadV1 = serde_json::from_str(&done.result_text.unwrap()).unwrap();
    assert_eq!(outcome.sync_run_id, task.id);
    assert_eq!(outcome.visibility_epoch, Some(env.store.refresh_visibility_epoch().await.to_string()));
    assert!(outcome.pushed_bundle_sha256.is_some());
    assert_eq!(start_sync(&env, "crash").await.id, task.id);
    assert_eq!(env.count("SELECT count(*) FROM sync_job_receipts").await, 1);
    env.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn sync_cancellation_and_completion_have_a_total_order() {
    for commit in [false, true] {
        let (hook, signal, release) = pause(if commit { "after_sync_receipt" } else { "before_sync_finalize" });
        let (env, remote) = sync_env(hook).await;
        let task = start_sync(&env, "race").await;
        tokio::time::timeout(Duration::from_secs(90), signal.notified()).await.unwrap();
        assert_eq!(configure(&env.store, folder(remote.path())).await.unwrap_err().code, "SYNC_IN_PROGRESS");
        let cancel = async {
            let _guard = guard_transition(&env.store, &env.mgr, &task.id).await.unwrap();
            env.mgr.cancel(&task.id, task.version + 1).await.unwrap()
        };
        tokio::pin!(cancel);
        if commit {
            assert!(tokio::time::timeout(Duration::from_millis(30), &mut cancel).await.is_err());
            release.send(()).unwrap();
            assert!(matches!(
                cancel.await,
                task_core::CancelOutcome::AlreadyTerminal {
                    status: TaskStatus::Completed,
                    ..
                }
            ));
        } else {
            assert!(matches!(cancel.await, task_core::CancelOutcome::Cancelled { .. }));
            release.send(()).unwrap();
        }
        assert_eq!(
            wait_sync(&env, "race").await.status,
            if commit { TaskStatus::Completed } else { TaskStatus::Cancelled }
        );
        assert_eq!(env.count("SELECT count(*) FROM sync_job_receipts").await, i64::from(commit));
        env.close().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn queued_sync_rejects_a_changed_config_before_touching_remote() {
    let (hook, signal, release) = pause("before_generation_finalize");
    let (env, remote) = sync_env(hook).await;
    env.start("block").await;
    entered(&signal).await;
    start_sync(&env, "queued").await;
    configure(&env.store, folder(remote.path())).await.unwrap();
    release.send(()).unwrap();
    let done = wait_sync(&env, "queued").await;
    assert_eq!(done.error.unwrap().code, "SYNC_CONFIG_CHANGED");
    assert!(!remote.path().join("sandcastle-sync/meta/sync_meta.json").exists());
    env.close().await;
}

#[tokio::test]
async fn a_saved_folder_can_be_saved_again_as_it_was_told() {
    let mut env = Env::new(None).await;
    env.store.secrets = Arc::new(provider_core::InMemorySecretStore::default());
    let remote = tempfile::tempdir().unwrap();
    let nothing = SyncConfigureInputV1 {
        folder_path: None,
        ..folder(remote.path())
    };
    assert_eq!(configure(&env.store, nothing).await.unwrap_err().code, "VALIDATION_ERROR");
    let told = configure(&env.store, folder(remote.path())).await.unwrap().folder_path.unwrap();
    let again = SyncConfigureInputV1 {
        folder_path: Some(told.clone()),
        passphrase: Some("another".into()),
        ..folder(remote.path())
    };
    let status = configure(&env.store, again).await.unwrap();
    assert!(status.has_passphrase);
    assert_eq!(status.folder_path, Some(told));
    env.close().await;
}
