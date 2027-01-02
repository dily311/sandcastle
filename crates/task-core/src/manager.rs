//! Sole state-mutating TaskManager with bounded concurrency, dual-level panic supervision,
//! commit-first cancellation, permit safety, and bounded resource-driven shutdown.

use std::{
    collections::{HashMap, VecDeque},
    panic::AssertUnwindSafe,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use futures::FutureExt;
use tokio::sync::{watch, OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::{
    db::DbActorHandle,
    executor::{
        ExecutorOutcome, FailpointHook, FakeTaskExecutor, NoopEventSink, TaskContext,
        TaskEventSink, TaskExecutor,
    },
    model::{
        CancelOutcome, EngineHealthStats, FakeTaskSpec, ProgressSnapshot, RevisionSnapshot,
        ShutdownDrainOutcome, SubmitResult, TaskCoreError, TaskErrorInfo, TaskEvent, TaskRecord,
        TaskSnapshot, TaskStatus, FAKE_TASK_TYPE, MAX_PENDING_TASKS,
    },
};

pub const DEFAULT_CONCURRENCY: usize = 4;
pub const CANCEL_GRACE: Duration = Duration::from_millis(250);
pub const ABORT_JOIN_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct TaskManagerConfig {
    pub max_concurrency: usize,
    pub max_pending: usize,
    pub cancel_grace: Duration,
    pub failpoint: Option<FailpointHook>,
}

impl Default for TaskManagerConfig {
    fn default() -> Self {
        Self {
            max_concurrency: DEFAULT_CONCURRENCY,
            max_pending: MAX_PENDING_TASKS,
            cancel_grace: CANCEL_GRACE,
            failpoint: None,
        }
    }
}

struct ActiveWorkerEntry {
    cancel: CancellationToken,
    done_rx: watch::Receiver<bool>,
}

struct PendingEntry {
    task_id: String,
    expected_version: u64,
}

#[async_trait::async_trait]
pub trait TaskCompletionObserver: Send + Sync {
    async fn on_attempt_terminated(
        &self,
        task_id: &str,
        attempt_id: &str,
        final_status: TaskStatus,
        dispatch_state: crate::DispatchState,
    );
}

pub struct TaskManager {
    observer: Mutex<Option<Arc<dyn TaskCompletionObserver>>>,
    db: DbActorHandle,
    executors: Mutex<HashMap<&'static str, Arc<dyn TaskExecutor>>>,
    events: Arc<dyn TaskEventSink>,
    semaphore: Arc<Semaphore>,
    max_concurrency: usize,
    max_pending: usize,
    cancel_grace: Duration,
    failpoint: Option<FailpointHook>,

    // Runtime tracking
    pending_queue: Mutex<VecDeque<PendingEntry>>,
    // (task ID, Running version) identifies one attempt even before SQLite returns
    // its attempt ID. A resumed attempt can never replace a draining supervisor.
    active_workers: Mutex<HashMap<(String, u64), ActiveWorkerEntry>>,
    active_progress: Mutex<HashMap<String, ProgressSnapshot>>,
    leaked_workers: AtomicU32,
    degraded_reason: Mutex<Option<String>>,
    shutting_down: AtomicBool,
}

impl TaskManager {
    pub fn open_file(
        db_path: PathBuf,
        events: Arc<dyn TaskEventSink>,
        config: TaskManagerConfig,
    ) -> Result<Arc<Self>, TaskCoreError> {
        let db = DbActorHandle::spawn_file(db_path)?;
        Ok(Self::from_actor(db, events, config))
    }

    #[cfg(test)]
    pub fn open_in_memory(
        events: Arc<dyn TaskEventSink>,
        config: TaskManagerConfig,
    ) -> Result<Arc<Self>, TaskCoreError> {
        let db = DbActorHandle::spawn_in_memory()?;
        Ok(Self::from_actor(db, events, config))
    }

    pub fn open_file_default(db_path: PathBuf) -> Result<Arc<Self>, TaskCoreError> {
        Self::open_file(
            db_path,
            Arc::new(NoopEventSink),
            TaskManagerConfig::default(),
        )
    }

    fn from_actor(
        db: DbActorHandle,
        events: Arc<dyn TaskEventSink>,
        config: TaskManagerConfig,
    ) -> Arc<Self> {
        let concurrency = config.max_concurrency.max(1);
        let mut executors: HashMap<&'static str, Arc<dyn TaskExecutor>> = HashMap::new();
        executors.insert(FAKE_TASK_TYPE, Arc::new(FakeTaskExecutor::new()));

        Arc::new(Self {
            db,
            observer: Mutex::new(None),
            executors: Mutex::new(executors),
            events,
            semaphore: Arc::new(Semaphore::new(concurrency)),
            max_concurrency: concurrency,
            max_pending: config.max_pending.max(1),
            cancel_grace: config.cancel_grace,
            failpoint: config.failpoint,
            pending_queue: Mutex::new(VecDeque::new()),
            active_workers: Mutex::new(HashMap::new()),
            active_progress: Mutex::new(HashMap::new()),
            leaked_workers: AtomicU32::new(0),
            degraded_reason: Mutex::new(None),
            shutting_down: AtomicBool::new(false),
        })
    }

    pub fn register_completion_observer(&self, observer: Arc<dyn TaskCompletionObserver>) {
        *self.observer.lock().unwrap_or_else(|e| e.into_inner()) = Some(observer);
    }
    pub async fn lookup_attempt_dispatch_state(
        &self,
        id: &str,
    ) -> Result<Option<crate::DispatchState>, TaskCoreError> {
        Ok(self.db.attempt_state(id).await?.map(|(_, d)| d))
    }
    /// Whole tasks with their full attempt history, outside the snapshot window too.
    pub async fn query(&self, query: crate::TaskQuery) -> Result<Vec<TaskRecord>, TaskCoreError> {
        self.db.query(query).await
    }
    pub async fn get_task(&self, id: &str) -> Result<Option<TaskRecord>, TaskCoreError> {
        Ok(self
            .db
            .query(crate::TaskQuery::Ids(vec![id.to_owned()]))
            .await?
            .pop())
    }
    /// The task a resume operation moved, once it is on disk.
    pub async fn resume_op_task(&self, op: &str) -> Result<Option<String>, TaskCoreError> {
        self.db.resume_op(op).await
    }
    pub async fn reconcile_receipt_to_completed(
        &self,
        id: &str,
        winner: &str,
        text: String,
    ) -> Result<(), TaskCoreError> {
        if let Some((task, rev)) = self.db.reconcile(id, winner, text).await? {
            self.emit_lifecycle(
                rev,
                task.id,
                Some(winner.into()),
                TaskStatus::Completed,
                task.version,
            );
        }
        Ok(())
    }
    pub fn register_executor(&self, executor: Arc<dyn TaskExecutor>) {
        let mut map = self.executors.lock().unwrap_or_else(|e| e.into_inner());
        map.insert(executor.task_type(), executor);
    }

    pub fn meta(&self) -> &crate::model::DbMetaInfo {
        self.db.meta()
    }

    fn ensure_healthy_and_open(&self) -> Result<(), TaskCoreError> {
        if self.shutting_down.load(Ordering::SeqCst) {
            return Err(TaskCoreError::ShuttingDown);
        }
        if !self.db.is_alive() {
            self.mark_degraded("DB_ACTOR_LOST");
        }
        if let Some(reason) = self
            .degraded_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(TaskCoreError::Degraded(reason));
        }
        Ok(())
    }

    pub fn report_observer_failure(&self) {
        self.mark_degraded("COMPLETION_OBSERVER_FAILED");
    }

    fn mark_degraded(&self, reason: &str) {
        let mut guard = self
            .degraded_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(reason.to_owned());
        }
    }

    fn emit_lifecycle(
        &self,
        revision: u64,
        task_id: String,
        attempt_id: Option<String>,
        status: TaskStatus,
        version: u64,
    ) {
        self.events.emit(TaskEvent::LifecycleChanged {
            database_id: self.db.meta().database_id.clone(),
            revision,
            task_id,
            attempt_id,
            status,
            version,
        });
    }

    pub async fn submit_fake(
        self: &Arc<Self>,
        request_id: String,
        spec: FakeTaskSpec,
    ) -> Result<SubmitResult, TaskCoreError> {
        self.ensure_healthy_and_open()?;
        spec.validate()?;
        let spec_json =
            serde_json::to_string(&spec).map_err(|e| TaskCoreError::InvalidInput(e.to_string()))?;
        self.submit_custom(
            request_id,
            FAKE_TASK_TYPE.into(),
            spec.scope_key,
            spec.spec_version,
            spec_json,
        )
        .await
    }

    pub async fn submit_custom(
        self: &Arc<Self>,
        request_id: String,
        task_type: String,
        scope_key: String,
        spec_version: u32,
        spec_json: String,
    ) -> Result<SubmitResult, TaskCoreError> {
        self.ensure_healthy_and_open()?;
        if task_type.trim().is_empty()
            || serde_json::from_str::<serde_json::Value>(&spec_json).is_err()
        {
            return Err(TaskCoreError::InvalidInput("invalid task spec".into()));
        }
        let (spec_json, fingerprint) =
            crate::model::fingerprint(&task_type, spec_version, &scope_key, spec_json)?;

        let result = self
            .db
            .submit_task(
                request_id,
                task_type,
                scope_key,
                spec_version,
                spec_json,
                fingerprint,
                self.max_pending,
            )
            .await
            .inspect_err(|err| {
                if matches!(err, TaskCoreError::Degraded(_)) {
                    self.mark_degraded("DB_ACTOR_LOST");
                }
            })?;

        if let Some(ref hook) = self.failpoint {
            hook("after_commit_before_reply");
        }

        if !result.deduplicated {
            self.emit_lifecycle(
                result.revision,
                result.task.id.clone(),
                None,
                result.task.status,
                result.task.version,
            );
            self.enqueue_pending(result.task.id.clone(), result.task.version);
            self.pump_queue();
        }

        Ok(result)
    }

    /// Commit-first serialized cancellation (R2 P0.1).
    /// Commits `Pending|Running -> Cancelled` in DB BEFORE signalling the worker.
    pub async fn cancel(
        self: &Arc<Self>,
        task_id: &str,
        expected_version: u64,
    ) -> Result<CancelOutcome, TaskCoreError> {
        if !self.db.is_alive() {
            self.mark_degraded("DB_ACTOR_LOST");
            return Err(TaskCoreError::Degraded("DB_ACTOR_LOST".into()));
        }

        let outcome = self
            .db
            .cancel_task(task_id.to_owned(), expected_version)
            .await
            .inspect_err(|err| {
                if matches!(err, TaskCoreError::Degraded(_)) {
                    self.mark_degraded("DB_ACTOR_LOST");
                }
            })?;

        if let CancelOutcome::Cancelled {
            ref task,
            ref cancelled_attempt_id,
            revision,
        } = outcome
        {
            // Remove from pending queue if still queued.
            {
                let mut q = self.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
                q.retain(|entry| entry.task_id != task.id);
            }
            // Clear active progress for cancelled task.
            {
                let mut prog = self
                    .active_progress
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                prog.remove(&task.id);
            }
            // Signal matching active worker (if running). Permit remains held by supervisor
            // until the worker JoinHandle terminates!
            if cancelled_attempt_id.is_some() {
                let active = self
                    .active_workers
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                // The successful cancel transaction matched this exact Running version.
                if let Some(entry) = active.get(&(task.id.clone(), expected_version)) {
                    entry.cancel.cancel();
                }
            }
            self.emit_lifecycle(
                revision,
                task.id.clone(),
                cancelled_attempt_id.clone(),
                TaskStatus::Cancelled,
                task.version,
            );
        }

        Ok(outcome)
    }

    pub async fn resume(
        self: &Arc<Self>,
        task_id: &str,
        expected_version: u64,
        acknowledge_risk: bool,
    ) -> Result<TaskRecord, TaskCoreError> {
        self.resume_once(task_id, expected_version, acknowledge_risk, None)
            .await
    }

    /// Resumes at most once per `resume_op_id`, even across a crash right before or after the commit.
    pub async fn resume_once(
        self: &Arc<Self>,
        task_id: &str,
        expected_version: u64,
        acknowledge_risk: bool,
        resume_op_id: Option<&str>,
    ) -> Result<TaskRecord, TaskCoreError> {
        self.ensure_healthy_and_open()?;
        let (task, rev) = self
            .db
            .resume_task_once(
                task_id.to_owned(),
                expected_version,
                acknowledge_risk,
                self.max_pending,
                resume_op_id.map(str::to_owned),
            )
            .await
            .inspect_err(|err| {
                if matches!(err, TaskCoreError::Degraded(_)) {
                    self.mark_degraded("DB_ACTOR_LOST");
                }
            })?;
        if task.status != TaskStatus::Pending {
            return Ok(task);
        }

        self.emit_lifecycle(
            rev,
            task.id.clone(),
            None,
            TaskStatus::Pending,
            task.version,
        );
        self.enqueue_pending(task.id.clone(), task.version);
        self.pump_queue();
        Ok(task)
    }

    pub async fn dismiss(
        self: &Arc<Self>,
        task_id: &str,
        expected_version: u64,
    ) -> Result<TaskRecord, TaskCoreError> {
        self.ensure_healthy_and_open()?;
        let (task, rev) = self
            .db
            .dismiss_task(task_id.to_owned(), expected_version)
            .await
            .inspect_err(|err| {
                if matches!(err, TaskCoreError::Degraded(_)) {
                    self.mark_degraded("DB_ACTOR_LOST");
                }
            })?;

        self.emit_lifecycle(
            rev,
            task.id.clone(),
            None,
            TaskStatus::Cancelled,
            task.version,
        );
        Ok(task)
    }

    pub async fn snapshot(&self) -> Result<TaskSnapshot, TaskCoreError> {
        let mut snap = self.db.snapshot().await.inspect_err(|err| {
            if matches!(err, TaskCoreError::Degraded(_)) {
                self.mark_degraded("DB_ACTOR_LOST");
            }
        })?;
        // Attach only ephemeral progress whose task is currently running and attempt matches.
        let prog_map = self
            .active_progress
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut active_progress = Vec::new();
        for task in &snap.tasks {
            if task.status == TaskStatus::Running {
                if let Some(ref active_att) = task.active_attempt_id {
                    if let Some(p) = prog_map.get(&task.id) {
                        if p.attempt_id == *active_att {
                            active_progress.push(p.clone());
                        }
                    }
                }
            }
        }
        snap.active_progress = active_progress;
        Ok(snap)
    }

    pub async fn revision(&self) -> Result<RevisionSnapshot, TaskCoreError> {
        self.db.revision().await.inspect_err(|err| {
            if matches!(err, TaskCoreError::Degraded(_)) {
                self.mark_degraded("DB_ACTOR_LOST");
            }
        })
    }

    pub async fn verify_invariants(&self) -> Result<(), TaskCoreError> {
        self.db.verify_invariants().await
    }

    pub fn health_stats_sync(&self) -> EngineHealthStats {
        let pending_count = self
            .pending_queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len() as u32;
        let active_workers = self
            .active_workers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len() as u32;
        let degraded = self
            .degraded_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        EngineHealthStats {
            database_id: self.db.meta().database_id.clone(),
            sqlite_version: self.db.meta().sqlite_version.clone(),
            pragmas_verified: self.db.meta().pragmas_verified,
            active_workers,
            pending_count,
            available_permits: self.semaphore.available_permits() as u32,
            leaked_workers: self.leaked_workers.load(Ordering::SeqCst),
            degraded_reason: degraded,
        }
    }

    pub async fn health_stats(&self) -> EngineHealthStats {
        let pending_count = self.db.pending_count().await.unwrap_or_else(|_| {
            self.pending_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .len() as u32
        });
        let active_workers = self
            .active_workers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len() as u32;
        let degraded = self
            .degraded_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        EngineHealthStats {
            database_id: self.db.meta().database_id.clone(),
            sqlite_version: self.db.meta().sqlite_version.clone(),
            pragmas_verified: self.db.meta().pragmas_verified,
            active_workers,
            pending_count,
            available_permits: self.semaphore.available_permits() as u32,
            leaked_workers: self.leaked_workers.load(Ordering::SeqCst),
            degraded_reason: degraded,
        }
    }

    /// Bounded resource-driven shutdown drain (P0.3, R3 P0.2).
    pub async fn shutdown(&self, deadline: Duration) -> ShutdownDrainOutcome {
        let started = Instant::now();
        self.shutting_down.store(true, Ordering::SeqCst);
        self.db.mark_draining();

        // 1. Clear pending queue so no queued task starts after Draining.
        {
            let mut q = self.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
            q.clear();
        }

        // 2 & 3. Drain active workers + persist Interrupted in a bounded convergence loop
        //    so any worker whose `start_attempt` raced right before `shutting_down` is also cancelled.
        let mut all_workers_exited = true;
        loop {
            let waiters: Vec<watch::Receiver<bool>> = {
                let active = self
                    .active_workers
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                active
                    .values()
                    .map(|entry| {
                        entry.cancel.cancel();
                        entry.done_rx.clone()
                    })
                    .collect()
            };

            match self.db.interrupt_all_nonterminal().await {
                Ok((changed, rev)) => {
                    for (task_id, att_id, ver) in changed {
                        self.emit_lifecycle(rev, task_id, att_id, TaskStatus::Interrupted, ver);
                    }
                }
                // Still join the workers and close SQLite. A later successful retry
                // must not erase evidence of a failed interruption transaction.
                Err(err) => self.mark_degraded(&format!("DB_INTERRUPT_FAILED: {err}")),
            }

            if waiters.is_empty() {
                break;
            }

            for mut done_rx in waiters {
                if *done_rx.borrow() {
                    continue;
                }
                let remaining = deadline.saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    all_workers_exited = false;
                    break;
                }
                if tokio::time::timeout(remaining, done_rx.wait_for(|&done| done))
                    .await
                    .is_err()
                {
                    all_workers_exited = false;
                }
            }
            if !all_workers_exited {
                break;
            }
        }
        // Final check that no active worker remains.
        if !self
            .active_workers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            all_workers_exited = false;
        }

        // 5. Send explicit `DrainAndClose` barrier to DbActor and confirm SQLite closure.
        let remaining = deadline.saturating_sub(started.elapsed());
        let db_closed = if remaining.is_zero() {
            false
        } else {
            self.db.drain_and_close(remaining).await.is_ok()
        };

        let leaked = self.leaked_workers.load(Ordering::SeqCst);
        let degraded = self
            .degraded_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some();

        if all_workers_exited && db_closed && leaked == 0 && !degraded {
            ShutdownDrainOutcome::ClosedCleanly
        } else {
            ShutdownDrainOutcome::TimedOutOrDegraded
        }
    }

    fn enqueue_pending(&self, task_id: String, expected_version: u64) {
        let mut q = self.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
        if self.shutting_down.load(Ordering::SeqCst) {
            return;
        }
        q.push_back(PendingEntry {
            task_id,
            expected_version,
        });
    }

    fn pump_queue(self: &Arc<Self>) {
        while !self.shutting_down.load(Ordering::SeqCst) {
            let Ok(permit) = self.semaphore.clone().try_acquire_owned() else {
                break;
            };
            let next = {
                let mut q = self.pending_queue.lock().unwrap_or_else(|e| e.into_inner());
                q.pop_front()
            };
            let Some(entry) = next else {
                #[cfg(test)]
                if let Some(hook) = &self.failpoint {
                    hook("empty_queue_before_release");
                }
                drop(permit);
                // A producer may have queued work and failed to acquire this
                // last permit between pop_front and drop.
                if !self
                    .pending_queue
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_empty()
                {
                    continue;
                }
                break;
            };
            let this = Arc::clone(self);
            tokio::spawn(async move {
                this.run_scheduled(entry, permit).await;
            });
        }
    }

    async fn run_scheduled(self: Arc<Self>, entry: PendingEntry, permit: OwnedSemaphorePermit) {
        // Pending -> Running increments version exactly once. Register before
        // issuing the DB command so even a cancel racing its reply has a token.
        let key = (entry.task_id.clone(), entry.expected_version + 1);
        let cancel = CancellationToken::new();
        let (done_tx, done_rx) = watch::channel(false);
        {
            let mut active = self
                .active_workers
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if self.shutting_down.load(Ordering::SeqCst) {
                return;
            }
            active.insert(
                key.clone(),
                ActiveWorkerEntry {
                    cancel: cancel.clone(),
                    done_rx,
                },
            );
        }

        let permit_safe_to_release = self.run_attempt(entry, cancel).await;
        {
            let mut active = self
                .active_workers
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if permit_safe_to_release {
                drop(permit);
            } else {
                // Permanently quarantine capacity after an unconfirmed abort.
                permit.forget();
            }
            active.remove(&key);
            let _ = done_tx.send(true);
        }
        if permit_safe_to_release {
            self.pump_queue();
        }
    }

    /// Return whether the supervisor can safely release its permit.
    async fn run_attempt(self: &Arc<Self>, entry: PendingEntry, cancel: CancellationToken) -> bool {
        let started = match self
            .db
            .start_attempt(entry.task_id, entry.expected_version)
            .await
        {
            Ok(v) => v,
            Err(_) => return true,
        };

        let (task, attempt, _) = &started;
        let task_id = task.id.clone();
        let attempt_id = attempt.id.clone();
        let safe = self.supervise(started, cancel).await;
        // Keep the worker registered until the observer has drained, including forced aborts.
        let observer = self
            .observer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(observer) = observer {
            let (status, dispatch) = self
                .db
                .attempt_state(&attempt_id)
                .await
                .ok()
                .flatten()
                .unwrap_or((
                    TaskStatus::Interrupted,
                    crate::DispatchState::MayHaveDispatched,
                ));
            if AssertUnwindSafe(observer.on_attempt_terminated(
                &task_id,
                &attempt_id,
                status,
                dispatch,
            ))
            .catch_unwind()
            .await
            .is_err()
            {
                self.mark_degraded("COMPLETION_OBSERVER_PANIC");
            }
        }
        safe
    }

    async fn supervise(
        self: &Arc<Self>,
        (task, attempt, rev): (TaskRecord, crate::AttemptRecord, u64),
        cancel: CancellationToken,
    ) -> bool {
        #[cfg(test)]
        if let Some(hook) = &self.failpoint {
            hook("after_start_attempt");
        }
        if cancel.is_cancelled() || self.shutting_down.load(Ordering::SeqCst) {
            return true;
        }
        self.emit_lifecycle(
            rev,
            task.id.clone(),
            Some(attempt.id.clone()),
            TaskStatus::Running,
            task.version,
        );

        let executor = {
            let map = self.executors.lock().unwrap_or_else(|e| e.into_inner());
            map.get(task.task_type.as_str()).cloned()
        };
        let Some(executor) = executor else {
            let err = TaskErrorInfo::new(
                "TASK_EXECUTOR_MISSING",
                format!("no executor registered for task_type={}", task.task_type),
                false,
            );
            if let Ok((failed_task, f_rev)) = self
                .db
                .fail_attempt(task.id.clone(), attempt.id.clone(), task.version, err)
                .await
            {
                self.emit_lifecycle(
                    f_rev,
                    failed_task.id,
                    Some(attempt.id),
                    TaskStatus::Failed,
                    failed_task.version,
                );
            }
            return true;
        };

        let manager_for_prog = Arc::clone(self);
        let db_id_for_prog = self.db.meta().database_id.clone();
        let progress_pub = Arc::new(move |snap: ProgressSnapshot| {
            {
                let mut map = manager_for_prog
                    .active_progress
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                map.insert(snap.task_id.clone(), snap.clone());
            }
            manager_for_prog.events.emit(TaskEvent::ProgressUpdated {
                database_id: db_id_for_prog.clone(),
                progress: snap,
            });
        });

        let ctx = TaskContext::new(
            task.id.clone(),
            attempt.id.clone(),
            attempt.attempt_no,
            task.version,
            cancel.child_token(),
            self.db.clone(),
            progress_pub,
            self.failpoint.clone(),
        );

        let completion = ctx.completion.clone();
        let task_for_worker = task.clone();
        if cancel.is_cancelled() || self.shutting_down.load(Ordering::SeqCst) {
            return true;
        }
        // Level-1 panic isolation inside worker task + Level-2 supervision on JoinHandle.
        let mut worker_handle = tokio::spawn(async move {
            if ctx.is_cancelled() {
                return ExecutorOutcome::Cancelled;
            }
            match AssertUnwindSafe(executor.execute(&task_for_worker, &ctx))
                .catch_unwind()
                .await
            {
                Ok(outcome) => outcome,
                Err(payload) => {
                    let msg = payload
                        .downcast_ref::<&str>()
                        .map(|s| (*s).to_owned())
                        .or_else(|| payload.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "worker panicked".to_owned());
                    ExecutorOutcome::Failed(TaskErrorInfo::new("TASK_WORKER_PANIC", msg, false))
                }
            }
        });

        // Await worker completion OR cancellation signal (with bounded grace + abort).
        let mut permit_safe_to_release = true;
        let outcome = tokio::select! {
            biased;
            res = &mut worker_handle => Some(res),
            _ = cancel.cancelled() => {
                // Cooperative grace window.
                match tokio::time::timeout(self.cancel_grace, &mut worker_handle).await {
                    Ok(res) => Some(res),
                    Err(_) => {
                        // Abort non-cooperative yielding worker and wait for actual termination!
                        worker_handle.abort();
                        match tokio::time::timeout(ABORT_JOIN_TIMEOUT, &mut worker_handle).await {
                            Ok(res) => Some(res),
                            Err(_) => {
                                // Worker failed to terminate after abort (leaked):
                                // DO NOT release the semaphore permit!
                                permit_safe_to_release = false;
                                self.leaked_workers.fetch_add(1, Ordering::SeqCst);
                                self.mark_degraded("LEAKED_WORKER");
                                None
                            }
                        }
                    }
                }
            }
        };

        if let Some(&(rev, version)) = completion.get() {
            self.emit_lifecycle(
                rev,
                task.id.clone(),
                Some(attempt.id.clone()),
                TaskStatus::Completed,
                version,
            );
        }
        // Finalize DB outcome ONLY if not already cancelled/interrupted (fenced in DbActor).
        if !cancel.is_cancelled() && !self.shutting_down.load(Ordering::SeqCst) {
            match outcome {
                Some(Ok(ExecutorOutcome::AlreadyFinalized)) if completion.get().is_some() => {}
                Some(Ok(ExecutorOutcome::Completed { result_text })) => {
                    if let Ok((done_task, done_rev)) = self
                        .db
                        .complete_attempt(
                            task.id.clone(),
                            attempt.id.clone(),
                            task.version,
                            result_text,
                        )
                        .await
                    {
                        self.emit_lifecycle(
                            done_rev,
                            done_task.id,
                            Some(attempt.id.clone()),
                            TaskStatus::Completed,
                            done_task.version,
                        );
                    }
                }
                Some(Ok(ExecutorOutcome::Failed(err_info))) => {
                    if let Ok((failed_task, fail_rev)) = self
                        .db
                        .fail_attempt(task.id.clone(), attempt.id.clone(), task.version, err_info)
                        .await
                    {
                        self.emit_lifecycle(
                            fail_rev,
                            failed_task.id,
                            Some(attempt.id.clone()),
                            TaskStatus::Failed,
                            failed_task.version,
                        );
                    }
                }
                Some(Ok(ExecutorOutcome::Cancelled | ExecutorOutcome::AlreadyFinalized)) => {
                    // If executor returned Cancelled without an external cancel commit, fail safely.
                    let err_info = TaskErrorInfo::new("TASK_CANCELLED", "worker stopped", false);
                    if let Ok((failed_task, fail_rev)) = self
                        .db
                        .fail_attempt(task.id.clone(), attempt.id.clone(), task.version, err_info)
                        .await
                    {
                        self.emit_lifecycle(
                            fail_rev,
                            failed_task.id,
                            Some(attempt.id.clone()),
                            TaskStatus::Failed,
                            failed_task.version,
                        );
                    }
                }
                // Level-2 supervision: catches outer task panics or unexpected aborts.
                Some(Err(join_err)) if !join_err.is_cancelled() => {
                    let err_info = TaskErrorInfo::new(
                        "TASK_WORKER_PANIC",
                        format!("supervised worker failed: {join_err}"),
                        false,
                    );
                    if let Ok((failed_task, fail_rev)) = self
                        .db
                        .fail_attempt(task.id.clone(), attempt.id.clone(), task.version, err_info)
                        .await
                    {
                        self.emit_lifecycle(
                            fail_rev,
                            failed_task.id,
                            Some(attempt.id.clone()),
                            TaskStatus::Failed,
                            failed_task.version,
                        );
                    }
                }
                Some(Err(_)) | None => {}
            }
        }

        // A resume may already be publishing progress for a new attempt.
        {
            let mut prog = self
                .active_progress
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if prog
                .get(&task.id)
                .is_some_and(|p| p.attempt_id == attempt.id)
            {
                prog.remove(&task.id);
            }
        }
        permit_safe_to_release
    }

    pub fn max_concurrency(&self) -> usize {
        self.max_concurrency
    }

    #[cfg(test)]
    pub(crate) async fn simulate_db_actor_death_for_test(&self) {
        self.db.simulate_crash_for_test().await;
    }

    #[cfg(test)]
    pub(crate) fn db_handle_for_test(&self) -> DbActorHandle {
        self.db.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DispatchState, FakeBehavior};

    // Pause only the first visit. The test thread can commit a competing operation
    // while the scheduler thread still holds its permit.
    fn paused_manager(
        point: &'static str,
    ) -> (
        Arc<TaskManager>,
        Arc<tokio::sync::Notify>,
        std::sync::mpsc::Sender<()>,
    ) {
        let reached = Arc::new(tokio::sync::Notify::new());
        let signal = reached.clone();
        let (release, wait) = std::sync::mpsc::channel();
        let wait = Mutex::new(Some(wait));
        let config = TaskManagerConfig {
            max_concurrency: 1,
            failpoint: Some(Arc::new(move |name| {
                if name == point {
                    let receiver = wait.lock().unwrap().take();
                    if let Some(rx) = receiver {
                        signal.notify_one();
                        rx.recv_timeout(Duration::from_secs(5)).unwrap();
                    }
                }
            })),
            ..Default::default()
        };
        let mgr = TaskManager::open_in_memory(Arc::new(NoopEventSink), config).unwrap();
        (mgr, reached, release)
    }

    fn hanging_spec() -> FakeTaskSpec {
        FakeTaskSpec {
            spec_version: 1,
            scope_key: "registration".into(),
            behavior: FakeBehavior::HangUntilCancel {
                dispatch_first: false,
                cooperative: true,
            },
        }
    }

    async fn wait_for_idle(mgr: &TaskManager) {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let stats = mgr.health_stats_sync();
                if stats.pending_count == 0
                    && stats.active_workers == 0
                    && stats.available_permits == 1
                {
                    assert_eq!(stats.leaked_workers, 0);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_between_start_commit_and_worker_spawn_releases_permit() {
        let (mgr, reached, release) = paused_manager("after_start_attempt");
        mgr.submit_fake("cancel-start".into(), hanging_spec())
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), reached.notified())
            .await
            .unwrap();
        let running = &mgr.snapshot().await.unwrap().tasks[0];
        assert_eq!(running.status, TaskStatus::Running);
        assert!(matches!(
            mgr.cancel(&running.id, running.version).await.unwrap(),
            CancelOutcome::Cancelled {
                cancelled_attempt_id: Some(_),
                ..
            }
        ));
        release.send(()).unwrap();
        wait_for_idle(&mgr).await;
        assert_eq!(
            mgr.snapshot().await.unwrap().tasks[0].status,
            TaskStatus::Cancelled
        );
        mgr.verify_invariants().await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_waits_for_starting_supervisor() {
        let (mgr, reached, release) = paused_manager("after_start_attempt");
        mgr.submit_fake("shutdown-start".into(), hanging_spec())
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), reached.notified())
            .await
            .unwrap();
        assert_eq!(mgr.health_stats_sync().active_workers, 1);
        let shutdown = mgr.shutdown(Duration::from_secs(2));
        tokio::pin!(shutdown);
        tokio::select! {
            biased;
            result = &mut shutdown => panic!("shutdown missed starting supervisor: {result:?}"),
            _ = async {
                while mgr.snapshot().await.unwrap().tasks[0].status != TaskStatus::Interrupted {
                    tokio::task::yield_now().await;
                }
            } => {}
        }
        release.send(()).unwrap();
        assert_eq!(shutdown.await, ShutdownDrainOutcome::ClosedCleanly);
        assert_eq!(mgr.health_stats_sync().available_permits, 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn submit_while_empty_pump_holds_last_permit_is_not_stranded() {
        let (mgr, reached, release) = paused_manager("empty_queue_before_release");
        let pump = mgr.clone();
        let pumping = tokio::spawn(async move { pump.pump_queue() });
        tokio::time::timeout(Duration::from_secs(2), reached.notified())
            .await
            .unwrap();
        let spec = FakeTaskSpec {
            behavior: FakeBehavior::Succeed {
                delay_ms: 1,
                result_text: "done".into(),
                dispatch_first: false,
            },
            ..hanging_spec()
        };
        mgr.submit_fake("contended".into(), spec).await.unwrap();
        assert_eq!(mgr.health_stats_sync().pending_count, 1);
        release.send(()).unwrap();
        pumping.await.unwrap();
        wait_for_idle(&mgr).await;
        assert_eq!(
            mgr.snapshot().await.unwrap().tasks[0].status,
            TaskStatus::Completed
        );
    }

    #[tokio::test]
    async fn interrupt_failure_prevents_clean_shutdown_even_if_actor_closes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("interrupt.db");
        let mgr = TaskManager::open_file_default(path.clone()).unwrap();
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch(
            "CREATE TRIGGER reject_interrupt BEFORE UPDATE OF status ON tasks
             WHEN NEW.status = 'interrupted'
             BEGIN SELECT RAISE(ABORT, 'forced interrupt failure'); END;",
        )
        .unwrap();
        mgr.submit_fake("interrupt".into(), hanging_spec())
            .await
            .unwrap();
        assert_eq!(
            mgr.shutdown(Duration::from_secs(2)).await,
            ShutdownDrainOutcome::TimedOutOrDegraded
        );
        let status: String = db
            .query_row("SELECT status FROM tasks", [], |r| r.get(0))
            .unwrap();
        assert!(matches!(status.as_str(), "pending" | "running"));
    }

    #[tokio::test]
    async fn db_actor_death_enters_degraded_without_hanging_callers() {
        let mgr =
            TaskManager::open_in_memory(Arc::new(NoopEventSink), TaskManagerConfig::default())
                .unwrap();
        mgr.simulate_db_actor_death_for_test().await;

        let spec = FakeTaskSpec {
            spec_version: 1,
            scope_key: "degraded".into(),
            behavior: FakeBehavior::Succeed {
                delay_ms: 1,
                result_text: "x".into(),
                dispatch_first: false,
            },
        };
        let err = mgr
            .submit_fake("after-death".into(), spec)
            .await
            .unwrap_err();
        assert!(matches!(err, TaskCoreError::Degraded(_)));
        let stats = mgr.health_stats().await;
        assert_eq!(stats.degraded_reason.as_deref(), Some("DB_ACTOR_LOST"));
        let outcome = mgr.shutdown(Duration::from_secs(1)).await;
        assert_eq!(outcome, ShutdownDrainOutcome::TimedOutOrDegraded);
    }

    #[tokio::test]
    async fn resume_op_is_recorded_with_the_resume_and_answers_a_repeat() {
        let mgr =
            TaskManager::open_in_memory(Arc::new(NoopEventSink), TaskManagerConfig::default())
                .unwrap();
        let db = mgr.db_handle_for_test();
        let spec = FakeTaskSpec {
            spec_version: 1,
            scope_key: "resume-op".into(),
            behavior: FakeBehavior::Succeed {
                delay_ms: 10,
                result_text: "done".into(),
                dispatch_first: false,
            },
        };
        let (spec_json, fp) = spec.canonical_json_and_fingerprint(FAKE_TASK_TYPE).unwrap();
        let sub = db
            .submit_task(
                "req-resume-op".into(),
                FAKE_TASK_TYPE.into(),
                "resume-op".into(),
                1,
                spec_json,
                fp,
                64,
            )
            .await
            .unwrap();
        db.start_attempt(sub.task.id.clone(), sub.task.version)
            .await
            .unwrap();
        db.interrupt_all_nonterminal().await.unwrap();
        let interrupted = db.snapshot().await.unwrap().tasks.remove(0);
        let id = interrupted.id.clone();
        let (first, _) = db
            .resume_task_once(
                id.clone(),
                interrupted.version,
                false,
                64,
                Some("op-1".into()),
            )
            .await
            .unwrap();
        assert_eq!(first.status, TaskStatus::Pending);
        // The answer was lost: the same op with the old version neither fails nor resumes twice.
        let (again, _) = db
            .resume_task_once(
                id.clone(),
                interrupted.version,
                false,
                64,
                Some("op-1".into()),
            )
            .await
            .unwrap();
        assert_eq!(again.version, first.version);
        assert!(matches!(
            db.resume_task_once("other".into(), 1, false, 64, Some("op-1".into()))
                .await,
            Err(TaskCoreError::IdempotencyConflict)
        ));
        assert!(matches!(
            db.resume_task_once(id, interrupted.version, false, 64, Some("op-2".into()))
                .await,
            Err(TaskCoreError::VersionConflict { .. })
        ));
    }

    #[tokio::test]
    async fn stale_attempt_cannot_corrupt_newer_resumed_attempt() {
        let mgr =
            TaskManager::open_in_memory(Arc::new(NoopEventSink), TaskManagerConfig::default())
                .unwrap();
        let db = mgr.db_handle_for_test();

        // Manually drive Attempt 1 via db handle, interrupt, resume as Attempt 2, then try stale Attempt 1 writes.
        let spec = FakeTaskSpec {
            spec_version: 1,
            scope_key: "fence".into(),
            behavior: FakeBehavior::Succeed {
                delay_ms: 10,
                result_text: "attempt2".into(),
                dispatch_first: false,
            },
        };
        let (spec_json, fp) = spec.canonical_json_and_fingerprint(FAKE_TASK_TYPE).unwrap();
        let sub = db
            .submit_task(
                "req-fence".into(),
                FAKE_TASK_TYPE.into(),
                "fence".into(),
                1,
                spec_json,
                fp,
                64,
            )
            .await
            .unwrap();
        let (t1, att1, _) = db
            .start_attempt(sub.task.id.clone(), sub.task.version)
            .await
            .unwrap();
        let v1_running = t1.version;

        // Interrupt all -> Attempt 1 interrupted.
        let _ = db.interrupt_all_nonterminal().await.unwrap();
        let snap = db.snapshot().await.unwrap();
        let interrupted_ver = snap.tasks[0].version;

        // User resumes -> Attempt 2 starts.
        let (resumed, _) = db
            .resume_task(sub.task.id.clone(), interrupted_ver, false, 64)
            .await
            .unwrap();
        let (t2, att2, _) = db
            .start_attempt(resumed.id.clone(), resumed.version)
            .await
            .unwrap();
        assert_ne!(att1.id, att2.id);

        // Stale Attempt 1 tries checkpoint, dispatch auth, and completion using either old OR current version!
        assert!(matches!(
            db.save_checkpoint(t1.id.clone(), att1.id.clone(), v1_running, "stale".into())
                .await,
            Err(TaskCoreError::StaleAttemptWrite { .. })
        ));
        assert!(matches!(
            db.save_checkpoint(t1.id.clone(), att1.id.clone(), t2.version, "stale".into())
                .await,
            Err(TaskCoreError::StaleAttemptWrite { .. })
        ));
        assert!(matches!(
            db.authorize_dispatch(t1.id.clone(), att1.id.clone(), t2.version)
                .await,
            Err(TaskCoreError::StaleAttemptWrite { .. })
        ));
        assert!(matches!(
            db.complete_attempt(
                t1.id.clone(),
                att1.id.clone(),
                t2.version,
                "stale-result".into()
            )
            .await,
            Err(TaskCoreError::StaleAttemptWrite { .. })
        ));

        // Attempt 2 completes cleanly and invariants hold.
        let (done, _) = db
            .complete_attempt(
                t2.id.clone(),
                att2.id.clone(),
                t2.version,
                "attempt2-ok".into(),
            )
            .await
            .unwrap();
        assert_eq!(done.status, TaskStatus::Completed);
        assert_eq!(done.result_text.as_deref(), Some("attempt2-ok"));
        assert_eq!(done.attempts.len(), 2);
        assert_eq!(
            done.attempts[0].dispatch_state,
            DispatchState::NotDispatched
        );
        db.verify_invariants().await.unwrap();
    }
}
