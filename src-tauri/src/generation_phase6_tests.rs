use super::*;
use ipc::{
    phase6_commands::{configure, export, restore},
    BackupExportInputV1, BackupRestoreInputV1, BackupRestoreModeV1 as Mode, SyncConfigureInputV1, SyncRunModeV1, SyncRunOutcomePayloadV1, SyncStartInputV1,
    SyncTargetKindV1,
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
    assert_eq!(task.spec_json, serde_json::to_string(&validate(input("fenced")).unwrap()).unwrap());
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
    assert_eq!(output.schema_version, 10);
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
            ensure(tx, &spec)?;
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

fn folder(path: &std::path::Path) -> SyncConfigureInputV1 {
    SyncConfigureInputV1 {
        target_kind: SyncTargetKindV1::Folder,
        folder_path: Some(path.to_str().unwrap().to_owned()),
        passphrase: Some("sync-fixture-only".into()),
        drive_client_id: None,
        drive_account_hint: None,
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
