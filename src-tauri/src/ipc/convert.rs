//! Zero-unwrap conversions between pure-Rust `task_core` domain models and frozen `v1` IPC DTOs.

use task_core::{
    AttemptRecord, AttemptStatus, CancelOutcome, DispatchState, FakeBehavior, FakeTaskSpec,
    ProgressSnapshot, RevisionSnapshot, TaskCoreError, TaskErrorInfo, TaskEvent, TaskRecord,
    TaskSnapshot, TaskStatus,
};

use super::contract::*;

pub fn parse_u64_decimal(label: &str, raw: &str) -> Result<u64, IpcErrorV1> {
    raw.trim().parse::<u64>().map_err(|_| IpcErrorV1 {
        code: "TASK_INVALID_INPUT".to_owned(),
        message: format!("invalid decimal u64 for {label}: '{raw}'"),
        retryable: false,
    })
}

pub fn map_error(err: TaskCoreError) -> IpcErrorV1 {
    IpcErrorV1 {
        code: err.code().to_owned(),
        message: err.to_string(),
        retryable: err.retryable(),
    }
}

pub fn to_core_spec(spec: FakeTaskSpecV1) -> FakeTaskSpec {
    let behavior = match spec.behavior {
        FakeBehaviorV1::Succeed {
            delay_ms,
            result_text,
            dispatch_first,
        } => FakeBehavior::Succeed {
            delay_ms,
            result_text,
            dispatch_first,
        },
        FakeBehaviorV1::Stream {
            chunks,
            chunk_delay_ms,
            dispatch_before_chunk,
        } => FakeBehavior::Stream {
            chunks,
            chunk_delay_ms,
            dispatch_before_chunk,
        },
        FakeBehaviorV1::Fail {
            delay_ms,
            code,
            message,
            retryable,
            dispatch_first,
        } => FakeBehavior::Fail {
            delay_ms,
            code,
            message,
            retryable,
            dispatch_first,
        },
        FakeBehaviorV1::HangUntilCancel {
            dispatch_first,
            cooperative,
        } => FakeBehavior::HangUntilCancel {
            dispatch_first,
            cooperative,
        },
        FakeBehaviorV1::Panic {
            delay_ms,
            message,
            dispatch_first,
        } => FakeBehavior::Panic {
            delay_ms,
            message,
            dispatch_first,
        },
    };
    FakeTaskSpec {
        spec_version: spec.spec_version,
        scope_key: spec.scope_key,
        behavior,
    }
}

pub fn from_status(s: TaskStatus) -> TaskStatusV1 {
    match s {
        TaskStatus::Pending => TaskStatusV1::Pending,
        TaskStatus::Running => TaskStatusV1::Running,
        TaskStatus::Completed => TaskStatusV1::Completed,
        TaskStatus::Failed => TaskStatusV1::Failed,
        TaskStatus::Cancelled => TaskStatusV1::Cancelled,
        TaskStatus::Interrupted => TaskStatusV1::Interrupted,
    }
}

pub fn from_attempt_status(s: AttemptStatus) -> AttemptStatusV1 {
    match s {
        AttemptStatus::Running => AttemptStatusV1::Running,
        AttemptStatus::Completed => AttemptStatusV1::Completed,
        AttemptStatus::Failed => AttemptStatusV1::Failed,
        AttemptStatus::Cancelled => AttemptStatusV1::Cancelled,
        AttemptStatus::Interrupted => AttemptStatusV1::Interrupted,
    }
}

pub fn from_dispatch_state(d: DispatchState) -> DispatchStateV1 {
    match d {
        DispatchState::NotDispatched => DispatchStateV1::NotDispatched,
        DispatchState::MayHaveDispatched => DispatchStateV1::MayHaveDispatched,
        DispatchState::Confirmed => DispatchStateV1::Confirmed,
    }
}

pub fn from_task_error(e: TaskErrorInfo) -> TaskErrorV1 {
    TaskErrorV1 {
        code: e.code,
        message: e.message,
        retryable: e.retryable,
    }
}

pub fn from_attempt(a: AttemptRecord) -> AttemptRecordV1 {
    AttemptRecordV1 {
        id: a.id,
        task_id: a.task_id,
        attempt_no: a.attempt_no,
        status: from_attempt_status(a.status),
        dispatch_state: from_dispatch_state(a.dispatch_state),
        checkpoint_seq: a.checkpoint_seq.to_string(),
        checkpoint_text: a.checkpoint_text,
        started_at_ms: a.started_at_ms.to_string(),
        finished_at_ms: a.finished_at_ms.map(|v| v.to_string()),
        error: a.error.map(from_task_error),
    }
}

pub fn from_task(t: TaskRecord) -> TaskRecordV1 {
    TaskRecordV1 {
        id: t.id,
        request_id: t.request_id,
        task_type: t.task_type,
        scope_key: t.scope_key,
        spec_version: t.spec_version,
        status: from_status(t.status),
        version: t.version.to_string(),
        active_attempt_id: t.active_attempt_id,
        has_unresolved_effect: t.has_unresolved_effect,
        result_text: t.result_text,
        error: t.error.map(from_task_error),
        attempts: t.attempts.into_iter().map(from_attempt).collect(),
        created_at_ms: t.created_at_ms.to_string(),
        updated_at_ms: t.updated_at_ms.to_string(),
    }
}

pub fn from_cancel_outcome(outcome: CancelOutcome) -> CancelOutcomeV1 {
    match outcome {
        CancelOutcome::Cancelled { task, .. } => CancelOutcomeV1::Cancelled {
            task: from_task(task),
        },
        CancelOutcome::AlreadyTerminal { status, task } => CancelOutcomeV1::AlreadyTerminal {
            status: from_status(status),
            task: from_task(task),
        },
        CancelOutcome::AlreadyInterrupted { task } => CancelOutcomeV1::AlreadyInterrupted {
            task: from_task(task),
        },
        CancelOutcome::VersionConflict {
            current_version,
            current_status,
        } => CancelOutcomeV1::VersionConflict {
            current_version: current_version.to_string(),
            current_status: from_status(current_status),
        },
        CancelOutcome::NotFound => CancelOutcomeV1::NotFound,
    }
}

pub fn from_progress(p: ProgressSnapshot) -> ProgressSnapshotV1 {
    ProgressSnapshotV1 {
        task_id: p.task_id,
        attempt_id: p.attempt_id,
        progress_seq: p.progress_seq.to_string(),
        current: p.current,
        total: p.total,
        cumulative_text: p.cumulative_text,
    }
}

pub fn from_snapshot(snap: TaskSnapshot, session_id: String) -> TaskSnapshotV1 {
    TaskSnapshotV1 {
        schema_version: snap.schema_version,
        database_id: snap.database_id,
        session_id,
        revision: snap.revision.to_string(),
        tasks: snap.tasks.into_iter().map(from_task).collect(),
        active_progress: snap.active_progress.into_iter().map(from_progress).collect(),
    }
}

pub fn from_revision(rev: RevisionSnapshot) -> RevisionSnapshotV1 {
    RevisionSnapshotV1 {
        database_id: rev.database_id,
        revision: rev.revision.to_string(),
    }
}

pub fn from_event(ev: TaskEvent) -> TaskEventV1 {
    match ev {
        TaskEvent::LifecycleChanged {
            database_id,
            revision,
            task_id,
            attempt_id,
            status,
            version,
        } => TaskEventV1::LifecycleChanged {
            database_id,
            revision: revision.to_string(),
            task_id,
            attempt_id,
            status: from_status(status),
            version: version.to_string(),
        },
        TaskEvent::ProgressUpdated {
            database_id,
            progress,
        } => TaskEventV1::ProgressUpdated {
            database_id,
            progress: from_progress(progress),
        },
    }
}
