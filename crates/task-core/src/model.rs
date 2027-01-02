//! Public domain types for Sandcastle v3 pure-Rust Task engine.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SCHEMA_VERSION: u32 = 2;
pub const FAKE_TASK_TYPE: &str = "fake";
pub const MAX_PENDING_TASKS: usize = 64;
/// Snapshot target size. Pending, running and interrupted tasks are always included.
pub const MAX_SNAPSHOT_TASKS: usize = 200;
pub const MAX_SPEC_JSON_BYTES: usize = 64 * 1024;
pub const MAX_DIAG_EVENTS: i64 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(Self::Pending),
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttemptStatus {
    Running,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
}

impl AttemptStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "running" => Some(Self::Running),
            "completed" => Some(Self::Completed),
            "failed" => Some(Self::Failed),
            "cancelled" => Some(Self::Cancelled),
            "interrupted" => Some(Self::Interrupted),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispatchState {
    NotDispatched,
    MayHaveDispatched,
    Confirmed,
}

impl DispatchState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotDispatched => "not_dispatched",
            Self::MayHaveDispatched => "may_have_dispatched",
            Self::Confirmed => "confirmed",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "not_dispatched" => Some(Self::NotDispatched),
            "may_have_dispatched" => Some(Self::MayHaveDispatched),
            "confirmed" => Some(Self::Confirmed),
            _ => None,
        }
    }
}

/// Tasks to read whole, however old. The snapshot keeps only the latest few.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskQuery {
    Ids(Vec<String>),
    Requests(Vec<String>),
    Types(Vec<String>),
    /// The tasks these attempts belong to.
    Attempts(Vec<String>),
}

/// Derived safety predicate across full attempt history.
/// Never erased by cancellation, failure, dismiss, or subsequent attempts.
pub fn has_unresolved_effect(attempts: &[AttemptRecord]) -> bool {
    attempts
        .iter()
        .any(|a| a.dispatch_state == DispatchState::MayHaveDispatched)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FakeBehavior {
    #[serde(rename_all = "camelCase")]
    Succeed {
        delay_ms: u32,
        result_text: String,
        dispatch_first: bool,
    },
    #[serde(rename_all = "camelCase")]
    Stream {
        chunks: Vec<String>,
        chunk_delay_ms: u32,
        dispatch_before_chunk: Option<u32>,
    },
    #[serde(rename_all = "camelCase")]
    Fail {
        delay_ms: u32,
        code: String,
        message: String,
        retryable: bool,
        dispatch_first: bool,
    },
    #[serde(rename_all = "camelCase")]
    HangUntilCancel {
        dispatch_first: bool,
        cooperative: bool,
    },
    #[serde(rename_all = "camelCase")]
    Panic {
        delay_ms: u32,
        message: String,
        dispatch_first: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FakeTaskSpec {
    pub spec_version: u32,
    pub scope_key: String,
    pub behavior: FakeBehavior,
}

impl FakeTaskSpec {
    pub fn validate(&self) -> Result<(), TaskCoreError> {
        if self.spec_version != 1 {
            return Err(TaskCoreError::InvalidInput(format!(
                "unsupported spec_version: {}",
                self.spec_version
            )));
        }
        Ok(())
    }

    /// Canonical SHA-256 fingerprint of `(task_type, spec_version, scope_key, canonical_spec_json)`.
    pub fn canonical_json_and_fingerprint(
        &self,
        task_type: &str,
    ) -> Result<(String, String), TaskCoreError> {
        let json = serde_json::to_string(self)
            .map_err(|e| TaskCoreError::InvalidInput(format!("spec serialization failed: {e}")))?;
        fingerprint(task_type, self.spec_version, &self.scope_key, json)
    }
}
pub(crate) fn fingerprint(
    task_type: &str,
    spec_version: u32,
    scope_key: &str,
    json: String,
) -> Result<(String, String), TaskCoreError> {
    if json.len() > MAX_SPEC_JSON_BYTES {
        return Err(TaskCoreError::InvalidInput(format!(
            "spec payload exceeds limit ({} > {MAX_SPEC_JSON_BYTES} bytes)",
            json.len()
        )));
    }
    let mut hasher = Sha256::new();
    hasher.update(task_type.as_bytes());
    hasher.update(b"\0");
    hasher.update(spec_version.to_le_bytes());
    hasher.update(b"\0");
    hasher.update(scope_key.as_bytes());
    hasher.update(b"\0");
    hasher.update(json.as_bytes());
    let digest = hasher.finalize();
    let hex = digest.iter().fold(String::with_capacity(64), |mut acc, b| {
        use std::fmt::Write;
        let _ = write!(&mut acc, "{b:02x}");
        acc
    });
    Ok((json, hex))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskErrorInfo {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl TaskErrorInfo {
    pub fn new(code: impl Into<String>, message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttemptRecord {
    pub id: String,
    pub task_id: String,
    pub attempt_no: u32,
    pub status: AttemptStatus,
    pub dispatch_state: DispatchState,
    pub checkpoint_seq: u64,
    pub checkpoint_text: Option<String>,
    pub started_at_ms: i64,
    pub finished_at_ms: Option<i64>,
    pub error: Option<TaskErrorInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    pub id: String,
    pub request_id: String,
    pub task_type: String,
    pub scope_key: String,
    pub spec_version: u32,
    pub spec_json: String,
    pub input_fingerprint: String,
    pub status: TaskStatus,
    pub version: u64,
    pub active_attempt_id: Option<String>,
    pub has_unresolved_effect: bool,
    pub result_text: Option<String>,
    pub error: Option<TaskErrorInfo>,
    pub attempts: Vec<AttemptRecord>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubmitResult {
    pub task: TaskRecord,
    pub deduplicated: bool,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CancelOutcome {
    Cancelled {
        task: TaskRecord,
        cancelled_attempt_id: Option<String>,
        revision: u64,
    },
    AlreadyTerminal {
        status: TaskStatus,
        task: TaskRecord,
    },
    AlreadyInterrupted {
        task: TaskRecord,
    },
    VersionConflict {
        current_version: u64,
        current_status: TaskStatus,
    },
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressSnapshot {
    pub task_id: String,
    pub attempt_id: String,
    pub progress_seq: u64,
    pub current: u32,
    pub total: Option<u32>,
    pub cumulative_text: String,
    /// What was thought before the text. Empty when there is nothing to show.
    pub reasoning: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskSnapshot {
    pub schema_version: u32,
    pub database_id: String,
    pub revision: u64,
    pub tasks: Vec<TaskRecord>,
    pub active_progress: Vec<ProgressSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionSnapshot {
    pub database_id: String,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskEvent {
    LifecycleChanged {
        database_id: String,
        revision: u64,
        task_id: String,
        attempt_id: Option<String>,
        status: TaskStatus,
        version: u64,
    },
    ProgressUpdated {
        database_id: String,
        progress: ProgressSnapshot,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteAck {
    pub task_version: u64,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbMetaInfo {
    pub database_id: String,
    pub sqlite_version: String,
    pub pragmas_verified: bool,
    pub recovered_count: u64,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineHealthStats {
    pub database_id: String,
    pub sqlite_version: String,
    pub pragmas_verified: bool,
    pub active_workers: u32,
    pub pending_count: u32,
    pub available_permits: u32,
    pub leaked_workers: u32,
    pub degraded_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutdownDrainOutcome {
    ClosedCleanly,
    TimedOutOrDegraded,
}

#[derive(Debug, thiserror::Error)]
pub enum TaskCoreError {
    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("task not found: {0}")]
    NotFound(String),

    #[error("invalid transition from {from:?} to {to:?}")]
    InvalidTransition { from: TaskStatus, to: TaskStatus },

    #[error("version conflict (expected {expected}, current {current}, status {status:?})")]
    VersionConflict {
        expected: u64,
        current: u64,
        status: TaskStatus,
    },

    #[error("idempotency conflict: requestId already exists with different input")]
    IdempotencyConflict,

    #[error("task has an unresolved external dispatch; explicit risk acknowledgment is required")]
    RiskAcknowledgmentRequired,

    #[error("pending task queue is full (limit={limit})")]
    QueueFull { limit: usize },

    #[error("stale attempt write rejected for task={task_id} attempt={attempt_id}")]
    StaleAttemptWrite { task_id: String, attempt_id: String },

    #[error("task engine is shutting down or closed")]
    ShuttingDown,

    #[error("task engine degraded: {0}")]
    Degraded(String),

    #[error("database error: {0}")]
    Database(String),

    #[error("schema version {0} is newer than supported version {SCHEMA_VERSION}")]
    UnsupportedSchemaVersion(u32),

    #[error("invariant violation: {0}")]
    InvariantViolation(String),
}

impl TaskCoreError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidInput(_) => "TASK_INVALID_INPUT",
            Self::NotFound(_) => "TASK_NOT_FOUND",
            Self::InvalidTransition { .. } => "TASK_INVALID_TRANSITION",
            Self::VersionConflict { .. } => "TASK_VERSION_CONFLICT",
            Self::IdempotencyConflict => "TASK_IDEMPOTENCY_CONFLICT",
            Self::RiskAcknowledgmentRequired => "TASK_RISK_ACKNOWLEDGMENT_REQUIRED",
            Self::QueueFull { .. } => "TASK_QUEUE_FULL",
            Self::StaleAttemptWrite { .. } => "TASK_STALE_ATTEMPT_WRITE",
            Self::ShuttingDown => "TASK_ENGINE_SHUTTING_DOWN",
            Self::Degraded(_) => "TASK_ENGINE_UNAVAILABLE",
            Self::Database(_) => "TASK_DATABASE_ERROR",
            Self::UnsupportedSchemaVersion(_) => "TASK_UNSUPPORTED_SCHEMA",
            Self::InvariantViolation(_) => "TASK_INVARIANT_VIOLATION",
        }
    }

    pub fn retryable(&self) -> bool {
        matches!(
            self,
            Self::QueueFull { .. } | Self::Database(_) | Self::Degraded(_)
        )
    }
}
