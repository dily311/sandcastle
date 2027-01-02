use std::sync::Arc;
use task_core::*;
struct Finalizer;
#[async_trait::async_trait]
impl TaskExecutor for Finalizer {
    fn task_type(&self) -> &'static str {
        "custom"
    }
    async fn execute(&self, _: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        ctx.authorize_dispatch().await.unwrap();
        ctx.finalize_completed_now("hello".into()).await.unwrap();
        ExecutorOutcome::AlreadyFinalized
    }
}
#[tokio::test]
async fn custom_completion_is_fenced_and_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let mgr = TaskManager::open_file_default(dir.path().join("db")).unwrap();
    mgr.register_executor(Arc::new(Finalizer));
    let submit = || {
        mgr.submit_custom(
            "req".into(),
            "custom".into(),
            "scope".into(),
            1,
            "{}".into(),
        )
    };
    let id = submit().await.unwrap().task.id;
    let done = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let t = mgr.snapshot().await.unwrap().tasks.remove(0);
            if t.status == TaskStatus::Completed {
                break t;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(submit().await.unwrap().deduplicated);
    assert_eq!(done.result_text.as_deref(), Some("hello"));
    let rev = mgr.revision().await.unwrap().revision;
    mgr.reconcile_receipt_to_completed(&id, &done.attempts[0].id, "hello".into())
        .await
        .unwrap();
    assert_eq!(mgr.revision().await.unwrap().revision, rev);
    assert_eq!(
        mgr.lookup_attempt_dispatch_state(&done.attempts[0].id)
            .await
            .unwrap(),
        Some(DispatchState::Confirmed)
    );
    mgr.verify_invariants().await.unwrap();
}
