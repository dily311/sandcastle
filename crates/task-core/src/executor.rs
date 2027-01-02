//! Generic `TaskExecutor` contract & deterministic Phase 0 `FakeTaskExecutor`.
//!
//! Phase 0 executor rules:
//! - Executors MUST NOT spawn detached background tasks or run uninterruptible blocking loops.
//! - External side effects MUST call `ctx.authorize_dispatch().await?` BEFORE executing.
//! - Status transitions are owned exclusively by `TaskManager`.

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use crate::{
    db::DbActorHandle,
    model::{
        FakeBehavior, FakeTaskSpec, ProgressSnapshot, TaskCoreError, TaskErrorInfo, TaskEvent,
        TaskRecord, WriteAck,
    },
};

pub type ProgressPublisher = Arc<dyn Fn(ProgressSnapshot) + Send + Sync>;

#[derive(Debug, Clone)]
pub enum ExecutorOutcome {
    Completed { result_text: String },
    Failed(TaskErrorInfo),
    Cancelled,
    AlreadyFinalized,
}

/// Optional deterministic hook for child-process crash/failpoint tests.
pub type FailpointHook = Arc<dyn Fn(&str) + Send + Sync>;

/// Execution context for a single attempt.
pub struct TaskContext {
    pub task_id: String,
    pub attempt_id: String,
    pub attempt_no: u32,
    pub task_version: u64,
    cancel: CancellationToken,
    db: DbActorHandle,
    progress_seq: AtomicU64,
    pub(crate) completion: Arc<std::sync::OnceLock<(u64, u64)>>,
    publish_progress: ProgressPublisher,
    failpoint: Option<FailpointHook>,
}

impl TaskContext {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        task_id: String,
        attempt_id: String,
        attempt_no: u32,
        task_version: u64,
        cancel: CancellationToken,
        db: DbActorHandle,
        publish_progress: ProgressPublisher,
        failpoint: Option<FailpointHook>,
    ) -> Self {
        Self {
            task_id,
            attempt_id,
            attempt_no,
            task_version,
            cancel,
            db,
            progress_seq: AtomicU64::new(0),
            completion: Arc::default(),
            publish_progress,
            failpoint,
        }
    }

    /// Commit while the caller still holds its external finalization lock.
    pub async fn finalize_completed_now(&self, result_text: String) -> Result<(), TaskCoreError> {
        let (task, revision) = self
            .db
            .complete_attempt(
                self.task_id.clone(),
                self.attempt_id.clone(),
                self.task_version,
                result_text,
            )
            .await?;
        let _ = self.completion.set((revision, task.version));
        Ok(())
    }

    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Write-ahead dispatch authorization (P0.2).
    /// Must succeed and commit `MayHaveDispatched` BEFORE any external side effect occurs.
    pub async fn authorize_dispatch(&self) -> Result<WriteAck, TaskCoreError> {
        if self.cancel.is_cancelled() {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: self.task_id.clone(),
                attempt_id: self.attempt_id.clone(),
            });
        }
        let ack = self
            .db
            .authorize_dispatch(
                self.task_id.clone(),
                self.attempt_id.clone(),
                self.task_version,
            )
            .await?;
        self.hit_failpoint("after_dispatch_auth_before_send");
        Ok(ack)
    }

    /// Persists an attempt-scoped checkpoint (does not mutate `tasks.version`).
    pub async fn save_checkpoint(
        &self,
        text: impl Into<String>,
    ) -> Result<WriteAck, TaskCoreError> {
        if self.cancel.is_cancelled() {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: self.task_id.clone(),
                attempt_id: self.attempt_id.clone(),
            });
        }
        self.db
            .save_checkpoint(
                self.task_id.clone(),
                self.attempt_id.clone(),
                self.task_version,
                text.into(),
            )
            .await
    }

    /// Publishes an ephemeral cumulative progress snapshot (attempt-fenced on consumers).
    pub fn report_progress(&self, current: u32, total: Option<u32>, cumulative_text: String) {
        self.report_reply(current, total, cumulative_text, String::new());
    }

    pub fn report_reply(
        &self,
        current: u32,
        total: Option<u32>,
        cumulative_text: String,
        reasoning: String,
    ) {
        if self.cancel.is_cancelled() {
            return;
        }
        let seq = self.progress_seq.fetch_add(1, Ordering::SeqCst) + 1;
        (self.publish_progress)(ProgressSnapshot {
            task_id: self.task_id.clone(),
            attempt_id: self.attempt_id.clone(),
            progress_seq: seq,
            current,
            total,
            cumulative_text,
            reasoning,
        });
    }

    pub fn hit_failpoint(&self, name: &str) {
        if let Some(ref hook) = self.failpoint {
            hook(name);
        }
    }
}

#[async_trait]
pub trait TaskExecutor: Send + Sync + 'static {
    fn task_type(&self) -> &'static str;
    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome;
}

/// Deterministic scripted executor for Phase 0 testing and soak qualification.
#[derive(Default)]
pub struct FakeTaskExecutor {
    external_effect_counter: Arc<AtomicU64>,
}

impl FakeTaskExecutor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn external_effect_count(&self) -> u64 {
        self.external_effect_counter.load(Ordering::SeqCst)
    }
}

async fn sleep_cancellable(ms: u32, cancel: &CancellationToken) -> bool {
    if ms == 0 {
        return !cancel.is_cancelled();
    }
    tokio::select! {
        biased;
        _ = cancel.cancelled() => false,
        _ = tokio::time::sleep(Duration::from_millis(u64::from(ms))) => true,
    }
}

#[async_trait]
impl TaskExecutor for FakeTaskExecutor {
    fn task_type(&self) -> &'static str {
        crate::model::FAKE_TASK_TYPE
    }

    async fn execute(&self, task: &TaskRecord, ctx: &TaskContext) -> ExecutorOutcome {
        let spec: FakeTaskSpec = match serde_json::from_str(&task.spec_json) {
            Ok(s) => s,
            Err(err) => {
                return ExecutorOutcome::Failed(TaskErrorInfo::new(
                    "TASK_INVALID_SPEC",
                    format!("failed to parse persisted spec_json: {err}"),
                    false,
                ));
            }
        };

        match spec.behavior {
            FakeBehavior::Succeed {
                delay_ms,
                result_text,
                dispatch_first,
            } => {
                if dispatch_first {
                    if ctx.authorize_dispatch().await.is_err() {
                        return ExecutorOutcome::Cancelled;
                    }
                    self.external_effect_counter.fetch_add(1, Ordering::SeqCst);
                    ctx.hit_failpoint("after_external_effect_before_commit");
                }
                if !sleep_cancellable(delay_ms, ctx.cancel_token()).await {
                    return ExecutorOutcome::Cancelled;
                }
                ExecutorOutcome::Completed { result_text }
            }

            FakeBehavior::Stream {
                chunks,
                chunk_delay_ms,
                dispatch_before_chunk,
            } => {
                let total = chunks.len() as u32;
                let mut accumulated = String::new();
                for (idx, chunk) in chunks.into_iter().enumerate() {
                    if ctx.is_cancelled() {
                        return ExecutorOutcome::Cancelled;
                    }
                    if dispatch_before_chunk == Some(idx as u32) {
                        if ctx.authorize_dispatch().await.is_err() {
                            return ExecutorOutcome::Cancelled;
                        }
                        self.external_effect_counter.fetch_add(1, Ordering::SeqCst);
                        ctx.hit_failpoint("after_external_effect_before_commit");
                    }
                    if !sleep_cancellable(chunk_delay_ms, ctx.cancel_token()).await {
                        return ExecutorOutcome::Cancelled;
                    }
                    accumulated.push_str(&chunk);
                    if ctx.save_checkpoint(accumulated.clone()).await.is_err() {
                        return ExecutorOutcome::Cancelled;
                    }
                    ctx.report_progress((idx + 1) as u32, Some(total), accumulated.clone());
                    ctx.hit_failpoint("after_stream_chunk");
                }
                ExecutorOutcome::Completed {
                    result_text: accumulated,
                }
            }

            FakeBehavior::Fail {
                delay_ms,
                code,
                message,
                retryable,
                dispatch_first,
            } => {
                if dispatch_first {
                    if ctx.authorize_dispatch().await.is_err() {
                        return ExecutorOutcome::Cancelled;
                    }
                    self.external_effect_counter.fetch_add(1, Ordering::SeqCst);
                    ctx.hit_failpoint("after_external_effect_before_commit");
                }
                if !sleep_cancellable(delay_ms, ctx.cancel_token()).await {
                    return ExecutorOutcome::Cancelled;
                }
                ExecutorOutcome::Failed(TaskErrorInfo::new(code, message, retryable))
            }

            FakeBehavior::HangUntilCancel {
                dispatch_first,
                cooperative,
            } => {
                if dispatch_first {
                    if ctx.authorize_dispatch().await.is_err() {
                        return ExecutorOutcome::Cancelled;
                    }
                    self.external_effect_counter.fetch_add(1, Ordering::SeqCst);
                    ctx.hit_failpoint("after_external_effect_before_commit");
                }
                ctx.hit_failpoint("hanging_running");
                if cooperative {
                    ctx.cancel_token().cancelled().await;
                    ExecutorOutcome::Cancelled
                } else {
                    // Non-cooperative but yielding async worker: ignores CancellationToken
                    // so TaskManager must terminate it via JoinHandle::abort().
                    loop {
                        tokio::time::sleep(Duration::from_secs(60)).await;
                    }
                }
            }

            FakeBehavior::Panic {
                delay_ms,
                message,
                dispatch_first,
            } => {
                if dispatch_first {
                    if ctx.authorize_dispatch().await.is_err() {
                        return ExecutorOutcome::Cancelled;
                    }
                    self.external_effect_counter.fetch_add(1, Ordering::SeqCst);
                    ctx.hit_failpoint("after_external_effect_before_commit");
                }
                if !sleep_cancellable(delay_ms, ctx.cancel_token()).await {
                    return ExecutorOutcome::Cancelled;
                }
                panic!("{message}");
            }
        }
    }
}

/// Sink for advisory live task events (`task://event` in Tauri shell).
pub trait TaskEventSink: Send + Sync + 'static {
    fn emit(&self, event: TaskEvent);
}

pub struct NoopEventSink;

impl TaskEventSink for NoopEventSink {
    fn emit(&self, _event: TaskEvent) {}
}
