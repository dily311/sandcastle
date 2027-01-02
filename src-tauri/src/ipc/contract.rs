//! Frozen Phase 0 v1 IPC wire contract (single source of truth for `export-bindings`).
//!
//! All 64-bit SQLite identifiers, versions, revisions, and timestamps cross IPC as
//! decimal strings to preserve exact precision in JavaScript.

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

use crate::{diag::logger::DiagLogEntry, lifecycle::AppLifecycleState};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IpcErrorV1 {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl IpcErrorV1 {
    pub fn engine_unavailable(detail: impl Into<String>) -> Self {
        Self {
            code: "TASK_ENGINE_UNAVAILABLE".to_owned(),
            message: detail.into(),
            retryable: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatusV1 {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AttemptStatusV1 {
    Running,
    Completed,
    Failed,
    Cancelled,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DispatchStateV1 {
    NotDispatched,
    MayHaveDispatched,
    Confirmed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FakeBehaviorV1 {
    #[serde(rename_all = "camelCase")]
    Succeed { delay_ms: u32, result_text: String, dispatch_first: bool },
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
    HangUntilCancel { dispatch_first: bool, cooperative: bool },
    #[serde(rename_all = "camelCase")]
    Panic { delay_ms: u32, message: String, dispatch_first: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FakeTaskSpecV1 {
    pub spec_version: u32,
    pub scope_key: String,
    pub behavior: FakeBehaviorV1,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskErrorV1 {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AttemptRecordV1 {
    pub id: String,
    pub task_id: String,
    pub attempt_no: u32,
    pub status: AttemptStatusV1,
    pub dispatch_state: DispatchStateV1,
    pub checkpoint_seq: String,
    pub checkpoint_text: Option<String>,
    pub started_at_ms: String,
    pub finished_at_ms: Option<String>,
    pub error: Option<TaskErrorV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecordV1 {
    /// Current visibility when acknowledging sync start, before the eventual merge outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility_epoch: Option<String>,
    pub id: String,
    pub request_id: String,
    pub task_type: String,
    pub scope_key: String,
    pub spec_version: u32,
    pub status: TaskStatusV1,
    pub version: String,
    pub active_attempt_id: Option<String>,
    pub has_unresolved_effect: bool,
    pub result_text: Option<String>,
    pub error: Option<TaskErrorV1>,
    pub attempts: Vec<AttemptRecordV1>,
    pub created_at_ms: String,
    pub updated_at_ms: String,
    /// The story the task belongs to now, after a sync moved it. Absent for tasks of no story.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_story_id: Option<String>,
    /// Whether the stopped reply of this task may be kept now, and which try that is.
    #[serde(default)]
    pub keep_eligibility: Option<KeepEligibilityV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct KeepEligibilityV1 {
    pub can_keep: bool,
    pub attempt_id: String,
    /// `reply`, `regenerate` or `continue`.
    pub mode: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskSubmitResultV1 {
    pub task: TaskRecordV1,
    pub deduplicated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum CancelOutcomeV1 {
    Cancelled {
        task: TaskRecordV1,
    },
    AlreadyTerminal {
        status: TaskStatusV1,
        task: TaskRecordV1,
    },
    AlreadyInterrupted {
        task: TaskRecordV1,
    },
    #[serde(rename_all = "camelCase")]
    VersionConflict {
        current_version: String,
        current_status: TaskStatusV1,
    },
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProgressSnapshotV1 {
    pub task_id: String,
    pub attempt_id: String,
    pub progress_seq: String,
    pub current: u32,
    pub total: Option<u32>,
    pub cumulative_text: String,
    #[serde(default)]
    pub reasoning: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TaskSnapshotV1 {
    pub schema_version: u32,
    pub database_id: String,
    pub session_id: String,
    pub revision: String,
    pub tasks: Vec<TaskRecordV1>,
    pub active_progress: Vec<ProgressSnapshotV1>,
    /// Who may see what on this device when the snapshot was taken.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility_epoch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RevisionSnapshotV1 {
    pub database_id: String,
    pub revision: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HealthSnapshotV1 {
    pub lifecycle_state: AppLifecycleState,
    pub pid: u32,
    pub app_version: String,
    pub build_profile: String,
    pub database_id: Option<String>,
    pub session_id: Option<String>,
    pub previous_session_unclean: bool,
    pub sqlite_version: Option<String>,
    pub pragmas_verified: bool,
    pub webview_version: Option<String>,
    pub webview_process_failures: u32,
    pub active_workers: u32,
    pub pending_count: u32,
    pub available_permits: u32,
    pub leaked_workers: u32,
    pub frontend_mount_count: u32,
    pub last_heartbeat_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagTailV1 {
    pub entries: Vec<DiagLogEntry>,
    pub log_path: Option<String>,
    pub panic_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FrontendErrorV1 {
    pub kind: String,
    pub message: String,
    pub stack: Option<String>,
}

/// Advisory real-time event pushed on `task://event`.
/// Authoritative state always lives in `task_snapshot_v1()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "task://event")]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TaskEventV1 {
    #[serde(rename_all = "camelCase")]
    LifecycleChanged {
        database_id: String,
        revision: String,
        task_id: String,
        attempt_id: Option<String>,
        status: TaskStatusV1,
        version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visibility_epoch: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ProgressUpdated {
        database_id: String,
        progress: ProgressSnapshotV1,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visibility_epoch: Option<String>,
    },
}
