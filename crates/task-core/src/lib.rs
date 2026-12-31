#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

//! Sandcastle v3 pure-Rust Task engine (zero Tauri/WebView dependencies).

// Let event consumers adapt the bounded receiver without a second forwarding queue.
pub use futures::stream::unfold;
pub use tokio_util::sync::CancellationToken;

pub mod db;
pub mod executor;
pub mod manager;
pub mod model;
pub(crate) mod repo;
pub(crate) mod state;

pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use executor::{
    ExecutorOutcome, FailpointHook, FakeTaskExecutor, NoopEventSink, TaskContext, TaskEventSink,
    TaskExecutor,
};
pub use manager::{
    TaskCompletionObserver, TaskManager, TaskManagerConfig, ABORT_JOIN_TIMEOUT, CANCEL_GRACE,
    DEFAULT_CONCURRENCY,
};
pub use model::{
    has_unresolved_effect, AttemptRecord, AttemptStatus, CancelOutcome, DbMetaInfo, DispatchState,
    EngineHealthStats, FakeBehavior, FakeTaskSpec, ProgressSnapshot, RevisionSnapshot,
    ShutdownDrainOutcome, SubmitResult, TaskCoreError, TaskErrorInfo, TaskEvent, TaskQuery,
    TaskRecord, TaskSnapshot, TaskStatus, WriteAck, FAKE_TASK_TYPE, MAX_PENDING_TASKS,
    SCHEMA_VERSION,
};
