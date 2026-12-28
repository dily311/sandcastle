//! Zero-unwrap conversions between pure-Rust `task_core` domain models and frozen `v1` IPC DTOs.

use task_core::{
    AttemptRecord, AttemptStatus, CancelOutcome, DispatchState, FakeBehavior, FakeTaskSpec, ProgressSnapshot, RevisionSnapshot, TaskCoreError, TaskErrorInfo,
    TaskEvent, TaskRecord, TaskSnapshot, TaskStatus,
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
        FakeBehaviorV1::HangUntilCancel { dispatch_first, cooperative } => FakeBehavior::HangUntilCancel { dispatch_first, cooperative },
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
        visibility_epoch: None,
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
        effective_story_id: None,
        keep_eligibility: None,
    }
}

/// What a task may show of itself to the person as played now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskAccess {
    pub effective_story_id: Option<String>,
    pub open: bool,
    pub keep: Option<KeepEligibilityV1>,
}

/// A task as the person as played now may see it. A task they may not see keeps its state and loses its words.
pub fn from_task_seen(t: TaskRecord, access: &TaskAccess) -> TaskRecordV1 {
    let mut v = from_task(t);
    v.effective_story_id = access.effective_story_id.clone();
    v.keep_eligibility = access.keep.clone().filter(|_| access.open);
    if !access.open {
        v.result_text = None;
        for a in &mut v.attempts {
            a.checkpoint_text = None;
        }
    }
    v
}

fn scope_of(scope_key: &str) -> Option<(&str, &str)> {
    let rest = scope_key.strip_prefix("story:")?;
    let (story, channel) = rest.split_once(':')?;
    Some((story, channel))
}

fn restore_generation_of(t: &TaskRecord) -> Option<i64> {
    match t.spec_version {
        1 => Some(1),
        2 => serde_json::from_str::<serde_json::Value>(&t.spec_json).ok()?["restore_generation"].as_i64(),
        _ => None,
    }
}

fn audience_of(t: &TaskRecord) -> Option<Vec<String>> {
    let v: serde_json::Value = serde_json::from_str(&t.spec_json).ok()?;
    let spec = if t.spec_version == 2 { &v["spec"] } else { &v };
    serde_json::from_value(spec.get("audienceIds")?.clone()).ok()
}

/// The story a task's request lives in now. A sync that split the story moves it along.
pub fn resolve_effective_story_id(tx: &story_core::StoryTransaction<'_>, spec_story_id: &str, request_id: &str) -> story_core::Result<Option<String>> {
    let mut id = spec_story_id.to_owned();
    if story_core::sync_v8_installed(tx)? {
        let uid = format!("user:{request_id}");
        let mut route = tx.prepare_cached("SELECT current_story_id FROM sync_request_routes WHERE original_story_id=? AND request_uid=?")?;
        for _ in 0..=story_core::MAX_FORK_CHAIN_DEPTH {
            let next: Option<String> = route.query_row((&id, &uid), |r| r.get(0)).ok();
            match next {
                Some(next) if next != id => id = next,
                _ => break,
            }
        }
    }
    Ok(story_core::story(tx, &id).ok().map(|_| id))
}

/// Whether a task's words may be shown now: made before no restore since, of a story that is
/// still there, and for a room the person as played now is in.
pub fn task_access(tx: &story_core::StoryTransaction<'_>, t: &TaskRecord) -> story_core::Result<TaskAccess> {
    let Some((story, channel)) = scope_of(&t.scope_key) else {
        return Ok(TaskAccess {
            effective_story_id: None,
            open: true,
            keep: None,
        });
    };
    let current = story_core::current_restore_generation(tx)?;
    let Some(effective) = resolve_effective_story_id(tx, story, &t.request_id)? else {
        return Ok(TaskAccess::default());
    };
    let mut open = restore_generation_of(t) == Some(current);
    if open && story_core::is_private_channel(channel) {
        let persona = story_core::active_persona(tx, &effective)?;
        open = match audience_of(t) {
            Some(audience) => story_core::persona_may_see(persona.as_deref(), channel, &audience),
            None => story_core::authorize_visibility_scope(tx, &effective, Some(channel), None).is_ok(),
        };
    }
    let keep = match open {
        true => crate::generation::keep::eligibility(tx, t, &effective)?.map(|p| KeepEligibilityV1 {
            can_keep: true,
            attempt_id: p.attempt_id,
            mode: p.mode,
        }),
        false => None,
    };
    Ok(TaskAccess {
        effective_story_id: Some(effective),
        open,
        keep,
    })
}

pub fn from_cancel_outcome(outcome: CancelOutcome) -> CancelOutcomeV1 {
    match outcome {
        CancelOutcome::Cancelled { task, .. } => CancelOutcomeV1::Cancelled { task: from_task(task) },
        CancelOutcome::AlreadyTerminal { status, task } => CancelOutcomeV1::AlreadyTerminal {
            status: from_status(status),
            task: from_task(task),
        },
        CancelOutcome::AlreadyInterrupted { task } => CancelOutcomeV1::AlreadyInterrupted { task: from_task(task) },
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
        reasoning: p.reasoning,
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
        visibility_epoch: None,
    }
}

/// A snapshot as the person as played now may see it. A story task whose access is unknown shows nothing.
pub fn from_snapshot_seen(snap: TaskSnapshot, session_id: String, access: &std::collections::HashMap<String, TaskAccess>, epoch: i64) -> TaskSnapshotV1 {
    let seen = |t: &TaskRecord| {
        access.get(&t.id).cloned().unwrap_or(TaskAccess {
            effective_story_id: None,
            open: !t.scope_key.starts_with("story:"),
            keep: None,
        })
    };
    let closed: std::collections::HashSet<String> = snap.tasks.iter().filter(|t| !seen(t).open).map(|t| t.id.clone()).collect();
    let active_progress = snap
        .active_progress
        .into_iter()
        .map(|p| {
            let hidden = closed.contains(&p.task_id);
            let mut p = from_progress(p);
            if hidden {
                p.cumulative_text.clear();
                p.reasoning.clear();
            }
            p
        })
        .collect();
    TaskSnapshotV1 {
        schema_version: snap.schema_version,
        database_id: snap.database_id,
        session_id,
        revision: snap.revision.to_string(),
        tasks: snap
            .tasks
            .into_iter()
            .map(|t| {
                let access = seen(&t);
                from_task_seen(t, &access)
            })
            .collect(),
        active_progress,
        visibility_epoch: Some(epoch.to_string()),
    }
}

pub fn from_revision(rev: RevisionSnapshot) -> RevisionSnapshotV1 {
    RevisionSnapshotV1 {
        database_id: rev.database_id,
        revision: rev.revision.to_string(),
    }
}

pub fn from_event(ev: TaskEvent) -> TaskEventV1 {
    from_event_seen(ev, None, |_| false)
}

/// An event as it may be pushed now. Words of a task made under another epoch are left out.
pub fn from_event_seen(ev: TaskEvent, epoch: Option<i64>, stale: impl Fn(&str) -> bool) -> TaskEventV1 {
    let visibility_epoch = epoch.map(|n| n.to_string());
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
            visibility_epoch,
        },
        TaskEvent::ProgressUpdated { database_id, progress } => {
            let hidden = stale(&progress.task_id);
            let mut progress = from_progress(progress);
            if hidden {
                progress.cumulative_text.clear();
                progress.reasoning.clear();
            }
            TaskEventV1::ProgressUpdated {
                database_id,
                progress,
                visibility_epoch,
            }
        }
    }
}
