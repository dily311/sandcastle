//! Supervised single-writer SQLite OS-thread actor (`DbActor`).
//!
//! Guarantees:
//! - Tokio async worker threads NEVER block on SQLite disk I/O or mutex locks.
//! - Zero `std::sync::Mutex<Connection>` lock-poisoning cascades.
//! - Dedicated high-priority control/shutdown lane so terminal transitions and
//!   shutdown drain cannot be starved by a saturated normal submission/checkpoint mailbox.
//! - Latest-wins checkpoint coalescing per `attempt_id` returning authoritative `WriteAck`.
//! - Explicit `DrainAndClose` barrier confirms SQLite connection closure before returning.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use tokio::sync::{mpsc, oneshot};

use crate::{
    model::{
        AttemptRecord, CancelOutcome, DbMetaInfo, RevisionSnapshot, TaskCoreError, TaskErrorInfo,
        TaskQuery, TaskRecord, TaskSnapshot, WriteAck,
    },
    repo::{InterruptedBatch, TaskRepo},
};

type AttemptState = Option<(crate::TaskStatus, crate::DispatchState)>;
type Reconciled = Option<(TaskRecord, u64)>;
const NORMAL_MAILBOX_CAP: usize = 128;
const CONTROL_MAILBOX_CAP: usize = 256;

#[derive(Debug)]
pub(crate) enum NormalCmd {
    Submit {
        request_id: String,
        task_type: String,
        scope_key: String,
        spec_version: u32,
        spec_json: String,
        input_fingerprint: String,
        max_pending: usize,
        reply: oneshot::Sender<Result<crate::model::SubmitResult, TaskCoreError>>,
    },
    StartAttempt {
        task_id: String,
        expected_version: u64,
        reply: oneshot::Sender<Result<(TaskRecord, AttemptRecord, u64), TaskCoreError>>,
    },
    AuthorizeDispatch {
        task_id: String,
        attempt_id: String,
        expected_task_version: u64,
        reply: oneshot::Sender<Result<WriteAck, TaskCoreError>>,
    },
    SaveCheckpoint {
        task_id: String,
        attempt_id: String,
        expected_task_version: u64,
        checkpoint_text: String,
        reply: oneshot::Sender<Result<WriteAck, TaskCoreError>>,
    },
    Resume {
        task_id: String,
        expected_version: u64,
        acknowledge_risk: bool,
        max_pending: usize,
        resume_op_id: Option<String>,
        reply: oneshot::Sender<Result<(TaskRecord, u64), TaskCoreError>>,
    },
    Dismiss {
        task_id: String,
        expected_version: u64,
        reply: oneshot::Sender<Result<(TaskRecord, u64), TaskCoreError>>,
    },
    Snapshot {
        reply: oneshot::Sender<Result<TaskSnapshot, TaskCoreError>>,
    },
    Revision {
        reply: oneshot::Sender<Result<RevisionSnapshot, TaskCoreError>>,
    },
    PendingCount {
        reply: oneshot::Sender<Result<u32, TaskCoreError>>,
    },
    VerifyInvariants {
        reply: oneshot::Sender<Result<(), TaskCoreError>>,
    },
}

/// Reserved control & terminal lane: never starved by normal traffic.
#[derive(Debug)]
pub(crate) enum ControlCmd {
    AttemptState {
        id: String,
        reply: oneshot::Sender<Result<AttemptState, TaskCoreError>>,
    },
    Query {
        query: TaskQuery,
        reply: oneshot::Sender<Result<Vec<TaskRecord>, TaskCoreError>>,
    },
    ResumeOp {
        op: String,
        reply: oneshot::Sender<Result<Option<String>, TaskCoreError>>,
    },
    Reconcile {
        id: String,
        winner: String,
        text: String,
        reply: oneshot::Sender<Result<Reconciled, TaskCoreError>>,
    },
    CompleteAttempt {
        task_id: String,
        attempt_id: String,
        expected_task_version: u64,
        result_text: String,
        reply: oneshot::Sender<Result<(TaskRecord, u64), TaskCoreError>>,
    },
    FailAttempt {
        task_id: String,
        attempt_id: String,
        expected_task_version: u64,
        error: TaskErrorInfo,
        reply: oneshot::Sender<Result<(TaskRecord, u64), TaskCoreError>>,
    },
    CancelTask {
        task_id: String,
        expected_version: u64,
        reply: oneshot::Sender<Result<CancelOutcome, TaskCoreError>>,
    },
    InterruptAllNonterminal {
        reply: oneshot::Sender<Result<InterruptedBatch, TaskCoreError>>,
    },
    DrainAndClose {
        reply: oneshot::Sender<Result<(), TaskCoreError>>,
    },
    #[cfg(test)]
    SimulateActorCrash,
}

#[derive(Clone)]
pub(crate) struct DbActorHandle {
    normal_tx: mpsc::Sender<NormalCmd>,
    control_tx: mpsc::Sender<ControlCmd>,
    actor_thread: thread::Thread,
    alive: Arc<AtomicBool>,
    draining: Arc<AtomicBool>,
    meta: DbMetaInfo,
}

impl DbActorHandle {
    pub(crate) fn spawn_file(path: PathBuf) -> Result<Self, TaskCoreError> {
        let (init_tx, init_rx) = std::sync::mpsc::channel();
        let (normal_tx, normal_rx) = mpsc::channel(NORMAL_MAILBOX_CAP);
        let (control_tx, control_rx) = mpsc::channel(CONTROL_MAILBOX_CAP);
        let alive = Arc::new(AtomicBool::new(true));
        let draining = Arc::new(AtomicBool::new(false));
        let alive_thread = alive.clone();

        let draining_thread = draining.clone();
        let join = thread::Builder::new()
            .name("sandcastle-db-actor".to_owned())
            .spawn(move || {
                let open_res = TaskRepo::open_file(&path);
                match open_res {
                    Ok((repo, meta)) => {
                        let _ = init_tx.send(Ok(meta));
                        actor_loop(repo, normal_rx, control_rx, draining_thread);
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                    }
                }
                alive_thread.store(false, Ordering::SeqCst);
            })
            .map_err(|e| TaskCoreError::Database(format!("spawn db actor thread: {e}")))?;
        let actor_thread = join.thread().clone();

        let meta = init_rx
            .recv()
            .map_err(|_| TaskCoreError::Database("db actor exited during init".into()))??;

        Ok(Self {
            normal_tx,
            control_tx,
            actor_thread,
            alive,
            draining,
            meta,
        })
    }

    #[cfg(test)]
    pub(crate) fn spawn_in_memory() -> Result<Self, TaskCoreError> {
        let (init_tx, init_rx) = std::sync::mpsc::channel();
        let (normal_tx, normal_rx) = mpsc::channel(NORMAL_MAILBOX_CAP);
        let (control_tx, control_rx) = mpsc::channel(CONTROL_MAILBOX_CAP);
        let alive = Arc::new(AtomicBool::new(true));
        let draining = Arc::new(AtomicBool::new(false));
        let alive_thread = alive.clone();

        let draining_thread = draining.clone();
        let join = thread::Builder::new()
            .name("sandcastle-db-actor-mem".to_owned())
            .spawn(move || {
                let open_res = TaskRepo::open_in_memory();
                match open_res {
                    Ok((repo, meta)) => {
                        let _ = init_tx.send(Ok(meta));
                        actor_loop(repo, normal_rx, control_rx, draining_thread);
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                    }
                }
                alive_thread.store(false, Ordering::SeqCst);
            })
            .map_err(|e| TaskCoreError::Database(format!("spawn db actor thread: {e}")))?;
        let actor_thread = join.thread().clone();

        let meta = init_rx
            .recv()
            .map_err(|_| TaskCoreError::Database("db actor exited during init".into()))??;

        Ok(Self {
            normal_tx,
            control_tx,
            actor_thread,
            alive,
            draining,
            meta,
        })
    }

    pub(crate) fn meta(&self) -> &DbMetaInfo {
        &self.meta
    }

    pub(crate) fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub(crate) fn mark_draining(&self) {
        self.draining.store(true, Ordering::SeqCst);
    }

    pub(crate) fn is_draining(&self) -> bool {
        self.draining.load(Ordering::SeqCst)
    }

    async fn send_normal<T>(
        &self,
        cmd: NormalCmd,
        rx: oneshot::Receiver<Result<T, TaskCoreError>>,
    ) -> Result<T, TaskCoreError> {
        if !self.is_alive() {
            return Err(TaskCoreError::Degraded("DB_ACTOR_LOST".into()));
        }
        self.normal_tx
            .send(cmd)
            .await
            .map_err(|_| TaskCoreError::Degraded("DB_ACTOR_LOST".into()))?;
        self.actor_thread.unpark();
        rx.await
            .map_err(|_| TaskCoreError::Degraded("DB_ACTOR_LOST".into()))?
    }

    async fn send_control<T>(
        &self,
        cmd: ControlCmd,
        rx: oneshot::Receiver<Result<T, TaskCoreError>>,
    ) -> Result<T, TaskCoreError> {
        if !self.is_alive() {
            return Err(TaskCoreError::Degraded("DB_ACTOR_LOST".into()));
        }
        self.control_tx
            .send(cmd)
            .await
            .map_err(|_| TaskCoreError::Degraded("DB_ACTOR_LOST".into()))?;
        self.actor_thread.unpark();
        rx.await
            .map_err(|_| TaskCoreError::Degraded("DB_ACTOR_LOST".into()))?
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn submit_task(
        &self,
        request_id: String,
        task_type: String,
        scope_key: String,
        spec_version: u32,
        spec_json: String,
        input_fingerprint: String,
        max_pending: usize,
    ) -> Result<crate::model::SubmitResult, TaskCoreError> {
        if self.is_draining() {
            return Err(TaskCoreError::ShuttingDown);
        }
        let (reply, rx) = oneshot::channel();
        self.send_normal(
            NormalCmd::Submit {
                request_id,
                task_type,
                scope_key,
                spec_version,
                spec_json,
                input_fingerprint,
                max_pending,
                reply,
            },
            rx,
        )
        .await
    }

    pub(crate) async fn start_attempt(
        &self,
        task_id: String,
        expected_version: u64,
    ) -> Result<(TaskRecord, AttemptRecord, u64), TaskCoreError> {
        if self.is_draining() {
            return Err(TaskCoreError::ShuttingDown);
        }
        let (reply, rx) = oneshot::channel();
        self.send_normal(
            NormalCmd::StartAttempt {
                task_id,
                expected_version,
                reply,
            },
            rx,
        )
        .await
    }

    pub(crate) async fn authorize_dispatch(
        &self,
        task_id: String,
        attempt_id: String,
        expected_task_version: u64,
    ) -> Result<WriteAck, TaskCoreError> {
        if self.is_draining() {
            return Err(TaskCoreError::ShuttingDown);
        }
        let (reply, rx) = oneshot::channel();
        self.send_normal(
            NormalCmd::AuthorizeDispatch {
                task_id,
                attempt_id,
                expected_task_version,
                reply,
            },
            rx,
        )
        .await
    }

    pub(crate) async fn save_checkpoint(
        &self,
        task_id: String,
        attempt_id: String,
        expected_task_version: u64,
        checkpoint_text: String,
    ) -> Result<WriteAck, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_normal(
            NormalCmd::SaveCheckpoint {
                task_id,
                attempt_id,
                expected_task_version,
                checkpoint_text,
                reply,
            },
            rx,
        )
        .await
    }

    pub(crate) async fn attempt_state(&self, id: &str) -> Result<AttemptState, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_control(
            ControlCmd::AttemptState {
                id: id.into(),
                reply,
            },
            rx,
        )
        .await
    }
    pub(crate) async fn query(&self, query: TaskQuery) -> Result<Vec<TaskRecord>, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_control(ControlCmd::Query { query, reply }, rx)
            .await
    }
    pub(crate) async fn resume_op(&self, op: &str) -> Result<Option<String>, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_control(
            ControlCmd::ResumeOp {
                op: op.into(),
                reply,
            },
            rx,
        )
        .await
    }
    pub(crate) async fn reconcile(
        &self,
        id: &str,
        winner: &str,
        text: String,
    ) -> Result<Reconciled, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_control(
            ControlCmd::Reconcile {
                id: id.into(),
                winner: winner.into(),
                text,
                reply,
            },
            rx,
        )
        .await
    }
    pub(crate) async fn complete_attempt(
        &self,
        task_id: String,
        attempt_id: String,
        expected_task_version: u64,
        result_text: String,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_control(
            ControlCmd::CompleteAttempt {
                task_id,
                attempt_id,
                expected_task_version,
                result_text,
                reply,
            },
            rx,
        )
        .await
    }

    pub(crate) async fn fail_attempt(
        &self,
        task_id: String,
        attempt_id: String,
        expected_task_version: u64,
        error: TaskErrorInfo,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_control(
            ControlCmd::FailAttempt {
                task_id,
                attempt_id,
                expected_task_version,
                error,
                reply,
            },
            rx,
        )
        .await
    }

    pub(crate) async fn cancel_task(
        &self,
        task_id: String,
        expected_version: u64,
    ) -> Result<CancelOutcome, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_control(
            ControlCmd::CancelTask {
                task_id,
                expected_version,
                reply,
            },
            rx,
        )
        .await
    }

    #[cfg(test)]
    pub(crate) async fn resume_task(
        &self,
        task_id: String,
        expected_version: u64,
        acknowledge_risk: bool,
        max_pending: usize,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        self.resume_task_once(
            task_id,
            expected_version,
            acknowledge_risk,
            max_pending,
            None,
        )
        .await
    }

    pub(crate) async fn resume_task_once(
        &self,
        task_id: String,
        expected_version: u64,
        acknowledge_risk: bool,
        max_pending: usize,
        resume_op_id: Option<String>,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        if self.is_draining() {
            return Err(TaskCoreError::ShuttingDown);
        }
        let (reply, rx) = oneshot::channel();
        self.send_normal(
            NormalCmd::Resume {
                task_id,
                expected_version,
                acknowledge_risk,
                max_pending,
                resume_op_id,
                reply,
            },
            rx,
        )
        .await
    }

    pub(crate) async fn dismiss_task(
        &self,
        task_id: String,
        expected_version: u64,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        if self.is_draining() {
            return Err(TaskCoreError::ShuttingDown);
        }
        let (reply, rx) = oneshot::channel();
        self.send_normal(
            NormalCmd::Dismiss {
                task_id,
                expected_version,
                reply,
            },
            rx,
        )
        .await
    }

    pub(crate) async fn interrupt_all_nonterminal(
        &self,
    ) -> Result<InterruptedBatch, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_control(ControlCmd::InterruptAllNonterminal { reply }, rx)
            .await
    }

    pub(crate) async fn snapshot(&self) -> Result<TaskSnapshot, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_normal(NormalCmd::Snapshot { reply }, rx).await
    }

    pub(crate) async fn revision(&self) -> Result<RevisionSnapshot, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_normal(NormalCmd::Revision { reply }, rx).await
    }

    pub(crate) async fn pending_count(&self) -> Result<u32, TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_normal(NormalCmd::PendingCount { reply }, rx)
            .await
    }

    pub(crate) async fn verify_invariants(&self) -> Result<(), TaskCoreError> {
        let (reply, rx) = oneshot::channel();
        self.send_normal(NormalCmd::VerifyInvariants { reply }, rx)
            .await
    }

    /// Sends explicit `DrainAndClose` barrier through the dedicated control lane
    /// and awaits SQLite connection closure within `budget`.
    pub(crate) async fn drain_and_close(&self, budget: Duration) -> Result<(), TaskCoreError> {
        self.mark_draining();
        if !self.is_alive() {
            return Err(TaskCoreError::Degraded("DB_ACTOR_LOST".into()));
        }
        let (reply, rx) = oneshot::channel();
        let started = Instant::now();
        tokio::time::timeout(
            budget,
            self.control_tx.send(ControlCmd::DrainAndClose { reply }),
        )
        .await
        .map_err(|_| TaskCoreError::Database("shutdown control send timed out".into()))?
        .map_err(|_| TaskCoreError::Degraded("DB_ACTOR_LOST".into()))?;
        self.actor_thread.unpark();

        let remaining = budget.saturating_sub(started.elapsed());
        tokio::time::timeout(remaining, rx)
            .await
            .map_err(|_| TaskCoreError::Database("db actor close timed out".into()))?
            .map_err(|_| TaskCoreError::Degraded("DB_ACTOR_LOST".into()))?
    }

    #[cfg(test)]
    pub(crate) async fn simulate_crash_for_test(&self) {
        let _ = self.control_tx.send(ControlCmd::SimulateActorCrash).await;
        self.actor_thread.unpark();
        // Wait briefly for thread exit to update `alive`.
        for _ in 0..50 {
            if !self.is_alive() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

struct PendingCheckpoint {
    task_id: String,
    expected_task_version: u64,
    checkpoint_text: String,
    waiters: Vec<oneshot::Sender<Result<WriteAck, TaskCoreError>>>,
}

fn actor_loop(
    mut repo: TaskRepo,
    mut normal_rx: mpsc::Receiver<NormalCmd>,
    mut control_rx: mpsc::Receiver<ControlCmd>,
    draining: Arc<AtomicBool>,
) {
    let mut normal_closed = false;
    let mut control_closed = false;

    loop {
        // Priority 1: Always drain ready control commands first.
        while let Ok(ctrl) = control_rx.try_recv() {
            match handle_control(&mut repo, ctrl) {
                ControlFlow::Continue => {}
                ControlFlow::Close(reply) => {
                    let res = repo.close();
                    let _ = reply.send(res);
                    return;
                }
                ControlFlow::AbortForTest => return,
            }
        }

        // Priority 2: Process one ready normal command, coalescing back-to-back checkpoints.
        match normal_rx.try_recv() {
            Ok(cmd) => {
                if let NormalCmd::SaveCheckpoint {
                    task_id,
                    attempt_id,
                    expected_task_version,
                    checkpoint_text,
                    reply,
                } = cmd
                {
                    let mut batch: HashMap<String, PendingCheckpoint> = HashMap::new();
                    batch.insert(
                        attempt_id,
                        PendingCheckpoint {
                            task_id,
                            expected_task_version,
                            checkpoint_text,
                            waiters: vec![reply],
                        },
                    );
                    let mut deferred_non_cp: Vec<NormalCmd> = Vec::new();
                    while let Ok(next) = normal_rx.try_recv() {
                        match next {
                            NormalCmd::SaveCheckpoint {
                                task_id: t,
                                attempt_id: a,
                                expected_task_version: v,
                                checkpoint_text: txt,
                                reply: r,
                            } => {
                                if let Some(entry) = batch.get_mut(&a) {
                                    entry.checkpoint_text = txt;
                                    entry.expected_task_version = v;
                                    entry.waiters.push(r);
                                } else {
                                    batch.insert(
                                        a,
                                        PendingCheckpoint {
                                            task_id: t,
                                            expected_task_version: v,
                                            checkpoint_text: txt,
                                            waiters: vec![r],
                                        },
                                    );
                                }
                            }
                            other => {
                                deferred_non_cp.push(other);
                                break;
                            }
                        }
                    }

                    // Flush latest-wins coalesced checkpoints and propagate authoritative WriteAck to all waiters.
                    for (att_id, cp) in batch {
                        let res = repo.save_checkpoint(
                            &cp.task_id,
                            &att_id,
                            cp.expected_task_version,
                            &cp.checkpoint_text,
                        );
                        match res {
                            Ok(ack) => {
                                for w in cp.waiters {
                                    let _ = w.send(Ok(ack.clone()));
                                }
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                let mut iter = cp.waiters.into_iter();
                                if let Some(first) = iter.next() {
                                    let _ = first.send(Err(err));
                                }
                                for w in iter {
                                    let _ = w.send(Err(TaskCoreError::Database(msg.clone())));
                                }
                            }
                        }
                    }
                    for other in deferred_non_cp {
                        handle_normal(&mut repo, other, draining.load(Ordering::SeqCst));
                    }
                } else {
                    handle_normal(&mut repo, cmd, draining.load(Ordering::SeqCst));
                }
                continue;
            }
            Err(mpsc::error::TryRecvError::Disconnected) => normal_closed = true,
            Err(mpsc::error::TryRecvError::Empty) => {}
        }

        if normal_closed && control_closed {
            let _ = repo.close();
            return;
        }

        // Idle wait without busy spinning: poll control & normal cleanly using short sleep/block.
        // We use `blocking_recv` only when normal is already closed; otherwise brief park/yield.
        if normal_closed {
            match control_rx.blocking_recv() {
                Some(ctrl) => match handle_control(&mut repo, ctrl) {
                    ControlFlow::Continue => {}
                    ControlFlow::Close(reply) => {
                        let res = repo.close();
                        let _ = reply.send(res);
                        return;
                    }
                    ControlFlow::AbortForTest => return,
                },
                None => {
                    let _ = repo.close();
                    return;
                }
            }
        } else {
            // Check control channel non-blockingly then wait briefly to avoid burning CPU.
            match control_rx.try_recv() {
                Ok(ctrl) => match handle_control(&mut repo, ctrl) {
                    ControlFlow::Continue => continue,
                    ControlFlow::Close(reply) => {
                        let res = repo.close();
                        let _ = reply.send(res);
                        return;
                    }
                    ControlFlow::AbortForTest => return,
                },
                Err(mpsc::error::TryRecvError::Disconnected) => control_closed = true,
                Err(mpsc::error::TryRecvError::Empty) => {}
            }
            thread::park_timeout(Duration::from_millis(25));
        }
    }
}

enum ControlFlow {
    Continue,
    Close(oneshot::Sender<Result<(), TaskCoreError>>),
    #[allow(dead_code)]
    AbortForTest,
}

fn handle_control(repo: &mut TaskRepo, cmd: ControlCmd) -> ControlFlow {
    match cmd {
        ControlCmd::AttemptState { id, reply } => {
            let _ = reply.send(repo.attempt_state(&id));
            ControlFlow::Continue
        }
        ControlCmd::Query { query, reply } => {
            let _ = reply.send(repo.query(&query));
            ControlFlow::Continue
        }
        ControlCmd::ResumeOp { op, reply } => {
            let _ = reply.send(repo.resume_op(&op));
            ControlFlow::Continue
        }
        ControlCmd::Reconcile {
            id,
            winner,
            text,
            reply,
        } => {
            let _ = reply.send(repo.reconcile(&id, &winner, &text));
            ControlFlow::Continue
        }
        ControlCmd::CompleteAttempt {
            task_id,
            attempt_id,
            expected_task_version,
            result_text,
            reply,
        } => {
            let _ = reply.send(repo.complete_attempt(
                &task_id,
                &attempt_id,
                expected_task_version,
                &result_text,
            ));
            ControlFlow::Continue
        }
        ControlCmd::FailAttempt {
            task_id,
            attempt_id,
            expected_task_version,
            error,
            reply,
        } => {
            let _ =
                reply.send(repo.fail_attempt(&task_id, &attempt_id, expected_task_version, &error));
            ControlFlow::Continue
        }
        ControlCmd::CancelTask {
            task_id,
            expected_version,
            reply,
        } => {
            let _ = reply.send(repo.cancel_task(&task_id, expected_version));
            ControlFlow::Continue
        }
        ControlCmd::InterruptAllNonterminal { reply } => {
            let _ = reply.send(repo.interrupt_all_nonterminal());
            ControlFlow::Continue
        }
        ControlCmd::DrainAndClose { reply } => ControlFlow::Close(reply),
        #[cfg(test)]
        ControlCmd::SimulateActorCrash => ControlFlow::AbortForTest,
    }
}

fn handle_normal(repo: &mut TaskRepo, cmd: NormalCmd, is_draining: bool) {
    match cmd {
        NormalCmd::Submit {
            request_id,
            task_type,
            scope_key,
            spec_version,
            spec_json,
            input_fingerprint,
            max_pending,
            reply,
        } => {
            if is_draining {
                let _ = reply.send(Err(TaskCoreError::ShuttingDown));
                return;
            }
            let _ = reply.send(repo.submit_task(
                &request_id,
                &task_type,
                &scope_key,
                spec_version,
                &spec_json,
                &input_fingerprint,
                max_pending,
            ));
        }
        NormalCmd::StartAttempt {
            task_id,
            expected_version,
            reply,
        } => {
            if is_draining {
                let _ = reply.send(Err(TaskCoreError::ShuttingDown));
                return;
            }
            let _ = reply.send(repo.start_attempt(&task_id, expected_version));
        }
        NormalCmd::AuthorizeDispatch {
            task_id,
            attempt_id,
            expected_task_version,
            reply,
        } => {
            if is_draining {
                let _ = reply.send(Err(TaskCoreError::ShuttingDown));
                return;
            }
            let _ =
                reply.send(repo.authorize_dispatch(&task_id, &attempt_id, expected_task_version));
        }
        NormalCmd::SaveCheckpoint {
            task_id,
            attempt_id,
            expected_task_version,
            checkpoint_text,
            reply,
        } => {
            let _ = reply.send(repo.save_checkpoint(
                &task_id,
                &attempt_id,
                expected_task_version,
                &checkpoint_text,
            ));
        }
        NormalCmd::Resume {
            task_id,
            expected_version,
            acknowledge_risk,
            max_pending,
            resume_op_id,
            reply,
        } => {
            if is_draining {
                let _ = reply.send(Err(TaskCoreError::ShuttingDown));
                return;
            }
            let _ = reply.send(repo.resume_task(
                &task_id,
                expected_version,
                acknowledge_risk,
                max_pending,
                resume_op_id.as_deref(),
            ));
        }
        NormalCmd::Dismiss {
            task_id,
            expected_version,
            reply,
        } => {
            if is_draining {
                let _ = reply.send(Err(TaskCoreError::ShuttingDown));
                return;
            }
            let _ = reply.send(repo.dismiss_task(&task_id, expected_version));
        }
        NormalCmd::Snapshot { reply } => {
            let _ = reply.send(repo.snapshot());
        }
        NormalCmd::Revision { reply } => {
            let _ = reply.send(repo.revision());
        }
        NormalCmd::PendingCount { reply } => {
            let _ = reply.send(repo.pending_count());
        }
        NormalCmd::VerifyInvariants { reply } => {
            let _ = reply.send(repo.verify_invariants());
        }
    }
}
