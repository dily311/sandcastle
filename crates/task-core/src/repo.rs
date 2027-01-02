//! Atomic SQLite repository (pub(crate) only — never exposed outside `task-core`).
//!
//! All mutations execute inside `BEGIN IMMEDIATE` transactions with attempt fencing,
//! monotonic `meta.revision` bumps, and automated invariant checks.

use std::{collections::HashMap, path::Path};

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::{
    model::{
        has_unresolved_effect, AttemptRecord, AttemptStatus, CancelOutcome, DbMetaInfo,
        DispatchState, RevisionSnapshot, SubmitResult, TaskCoreError, TaskErrorInfo, TaskQuery,
        TaskRecord, TaskSnapshot, TaskStatus, WriteAck, MAX_DIAG_EVENTS, MAX_SNAPSHOT_TASKS,
        SCHEMA_VERSION,
    },
    state::validate_transition,
};

pub(crate) type InterruptedItem = (String, Option<String>, u64);
pub(crate) type InterruptedBatch = (Vec<InterruptedItem>, u64);

const MIGRATION_0001: &str = include_str!("../migrations/0001_tasks.sql");
const MIGRATION_0002: &str = include_str!("../migrations/0002_task_resume_ops.sql");

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn db_err(e: rusqlite::Error) -> TaskCoreError {
    TaskCoreError::Database(e.to_string())
}

pub(crate) struct TaskRepo {
    conn: Connection,
    database_id: String,
}

impl TaskRepo {
    pub(crate) fn open_file(path: &Path) -> Result<(Self, DbMetaInfo), TaskCoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| TaskCoreError::Database(format!("create parent dir: {e}")))?;
        }
        let conn = Connection::open(path).map_err(db_err)?;
        Self::init_conn(conn, false)
    }

    #[cfg(test)]
    pub(crate) fn open_in_memory() -> Result<(Self, DbMetaInfo), TaskCoreError> {
        let conn = Connection::open_in_memory().map_err(db_err)?;
        Self::init_conn(conn, true)
    }

    fn init_conn(
        mut conn: Connection,
        in_memory: bool,
    ) -> Result<(Self, DbMetaInfo), TaskCoreError> {
        // Apply Phase 0 required PRAGMAs.
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(db_err)?;
        conn.pragma_update(None, "synchronous", "FULL")
            .map_err(db_err)?;
        conn.pragma_update(None, "foreign_keys", "ON")
            .map_err(db_err)?;
        conn.pragma_update(None, "busy_timeout", 500_i64)
            .map_err(db_err)?;

        // Verify effective PRAGMAs & record SQLite version.
        let sqlite_version: String = conn
            .query_row("SELECT sqlite_version()", [], |r| r.get(0))
            .map_err(db_err)?;
        let journal_mode: String = conn
            .pragma_query_value(None, "journal_mode", |r| r.get(0))
            .map_err(db_err)?;
        let synchronous: i64 = conn
            .pragma_query_value(None, "synchronous", |r| r.get(0))
            .map_err(db_err)?;
        let foreign_keys: i64 = conn
            .pragma_query_value(None, "foreign_keys", |r| r.get(0))
            .map_err(db_err)?;
        let busy_timeout: i64 = conn
            .pragma_query_value(None, "busy_timeout", |r| r.get(0))
            .map_err(db_err)?;

        let expected_journal = if in_memory { "memory" } else { "wal" };
        let pragmas_verified = journal_mode.eq_ignore_ascii_case(expected_journal)
            && synchronous == 2
            && foreign_keys == 1
            && busy_timeout == 500;

        let (database_id, revision, recovered_count) = {
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_err)?;

            tx.execute_batch(MIGRATION_0001).map_err(db_err)?;
            tx.execute_batch(MIGRATION_0002).map_err(db_err)?;

            let existing_meta: Option<(String, i64, i64)> = tx
                .query_row(
                    "SELECT database_id, revision, schema_version FROM meta WHERE id = 1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(db_err)?;

            let (database_id, mut revision) = match existing_meta {
                Some((db_id, rev, ver)) => {
                    let ver_u32 = u32::try_from(ver).unwrap_or(u32::MAX);
                    if ver_u32 > SCHEMA_VERSION {
                        return Err(TaskCoreError::UnsupportedSchemaVersion(ver_u32));
                    }
                    tx.execute(
                        "UPDATE meta SET schema_version = ?1 WHERE id = 1 AND schema_version < ?1",
                        params![i64::from(SCHEMA_VERSION)],
                    )
                    .map_err(db_err)?;
                    (db_id, u64::try_from(rev).unwrap_or(0))
                }
                None => {
                    let db_id = uuid::Uuid::new_v4().to_string();
                    tx.execute(
                        "INSERT INTO meta (id, database_id, revision, schema_version) VALUES (1, ?, 0, ?)",
                        params![db_id, i64::from(SCHEMA_VERSION)],
                    )
                    .map_err(db_err)?;
                    (db_id, 0_u64)
                }
            };

            // Recovery ALWAYS examines persisted state regardless of session sentinel.
            let ts = now_ms();
            let closed_attempts = tx
                .execute(
                    "UPDATE task_attempts SET status = 'interrupted', finished_at = ?1 WHERE status = 'running'",
                    params![ts],
                )
                .map_err(db_err)?;

            let interrupted_tasks = tx
                .execute(
                    "UPDATE tasks
                     SET status = 'interrupted',
                         active_attempt_id = NULL,
                         version = version + 1,
                         updated_at = ?1
                     WHERE status IN ('pending', 'running')",
                    params![ts],
                )
                .map_err(db_err)?;

            let recovered_count = interrupted_tasks as u64;
            if closed_attempts > 0 || interrupted_tasks > 0 {
                revision = bump_revision(&tx)?;
                record_diag_event(
                    &tx,
                    revision,
                    "__system__",
                    None,
                    "startup_recovery",
                    Some(&format!(
                        "interrupted_tasks={interrupted_tasks},closed_attempts={closed_attempts}"
                    )),
                    ts,
                )?;
            }

            verify_invariants_in_tx(&tx)?;
            tx.commit().map_err(db_err)?;
            (database_id, revision, recovered_count)
        };

        let meta = DbMetaInfo {
            database_id: database_id.clone(),
            sqlite_version,
            pragmas_verified,
            recovered_count,
            revision,
        };

        Ok((Self { conn, database_id }, meta))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn submit_task(
        &mut self,
        request_id: &str,
        task_type: &str,
        scope_key: &str,
        spec_version: u32,
        spec_json: &str,
        input_fingerprint: &str,
        max_pending: usize,
    ) -> Result<SubmitResult, TaskCoreError> {
        let req_id = request_id.trim();
        if req_id.is_empty() {
            return Err(TaskCoreError::InvalidInput(
                "request_id cannot be empty".into(),
            ));
        }

        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;

        // Idempotency check first.
        let existing_id: Option<(String, String)> = tx
            .query_row(
                "SELECT id, input_fingerprint FROM tasks WHERE request_id = ?1",
                params![req_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?;

        if let Some((task_id, existing_fp)) = existing_id {
            if existing_fp != input_fingerprint {
                return Err(TaskCoreError::IdempotencyConflict);
            }
            let task = read_task_with_attempts(&tx, &task_id)?;
            let rev = read_revision(&tx)?;
            tx.commit().map_err(db_err)?;
            return Ok(SubmitResult {
                task,
                deduplicated: true,
                revision: rev,
            });
        }

        let pending_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE status = 'pending'",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if pending_count as usize >= max_pending {
            return Err(TaskCoreError::QueueFull { limit: max_pending });
        }

        let task_id = uuid::Uuid::new_v4().to_string();
        let ts = now_ms();
        tx.execute(
            "INSERT INTO tasks
                (id, request_id, task_type, scope_key, spec_version, spec_json, input_fingerprint,
                 status, version, active_attempt_id, result_json, error_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', 1, NULL, NULL, NULL, ?8, ?8)",
            params![
                task_id,
                req_id,
                task_type,
                scope_key,
                i64::from(spec_version),
                spec_json,
                input_fingerprint,
                ts
            ],
        )
        .map_err(db_err)?;

        let rev = bump_revision(&tx)?;
        record_diag_event(&tx, rev, &task_id, None, "submitted", None, ts)?;
        let task = read_task_with_attempts(&tx, &task_id)?;
        tx.commit().map_err(db_err)?;

        Ok(SubmitResult {
            task,
            deduplicated: false,
            revision: rev,
        })
    }

    pub(crate) fn start_attempt(
        &mut self,
        task_id: &str,
        expected_version: u64,
    ) -> Result<(TaskRecord, AttemptRecord, u64), TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;

        let Some((status_str, current_ver)) = tx
            .query_row(
                "SELECT status, version FROM tasks WHERE id = ?1",
                params![task_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .optional()
            .map_err(db_err)?
        else {
            return Err(TaskCoreError::NotFound(task_id.to_owned()));
        };

        let current_status = parse_task_status(&status_str)?;
        let current_ver_u64 = u64::try_from(current_ver).unwrap_or(0);
        if current_ver_u64 != expected_version {
            return Err(TaskCoreError::VersionConflict {
                expected: expected_version,
                current: current_ver_u64,
                status: current_status,
            });
        }
        validate_transition(current_status, TaskStatus::Running)?;

        let attempt_id = uuid::Uuid::new_v4().to_string();
        let next_no: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(attempt_no), 0) + 1 FROM task_attempts WHERE task_id = ?1",
                params![task_id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let ts = now_ms();

        tx.execute(
            "INSERT INTO task_attempts
                (id, task_id, attempt_no, status, dispatch_state, checkpoint_seq, checkpoint_json, started_at, finished_at, error_json)
             VALUES (?1, ?2, ?3, 'running', 'not_dispatched', 0, NULL, ?4, NULL, NULL)",
            params![attempt_id, task_id, next_no, ts],
        )
        .map_err(db_err)?;

        let changed = tx
            .execute(
                "UPDATE tasks
                 SET status = 'running',
                     active_attempt_id = ?1,
                     version = version + 1,
                     updated_at = ?2
                 WHERE id = ?3 AND status = 'pending' AND version = ?4",
                params![attempt_id, ts, task_id, expected_version as i64],
            )
            .map_err(db_err)?;

        if changed != 1 {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id,
            });
        }

        let rev = bump_revision(&tx)?;
        record_diag_event(
            &tx,
            rev,
            task_id,
            Some(&attempt_id),
            "started",
            Some(&format!("attempt_no={next_no}")),
            ts,
        )?;
        let task = read_task_with_attempts(&tx, task_id)?;
        let attempt = task
            .attempts
            .iter()
            .find(|a| a.id == attempt_id)
            .cloned()
            .ok_or_else(|| TaskCoreError::Database("inserted attempt missing".into()))?;
        tx.commit().map_err(db_err)?;
        Ok((task, attempt, rev))
    }

    /// Write-ahead external dispatch authorization (P0.2).
    /// Attempt-scoped write: does NOT mutate `tasks.version`.
    pub(crate) fn authorize_dispatch(
        &mut self,
        task_id: &str,
        attempt_id: &str,
        expected_task_version: u64,
    ) -> Result<WriteAck, TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;

        let fenced: bool = tx
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM tasks
                    WHERE id = ?1 AND status = 'running' AND active_attempt_id = ?2 AND version = ?3
                )",
                params![task_id, attempt_id, expected_task_version as i64],
                |r| r.get(0),
            )
            .map_err(db_err)?;

        if !fenced {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        }

        let attempt_state: Option<(String, String)> = tx
            .query_row(
                "SELECT status, dispatch_state FROM task_attempts WHERE id = ?1 AND task_id = ?2",
                params![attempt_id, task_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(db_err)?;

        let Some((att_status, disp_str)) = attempt_state else {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        };
        if att_status != "running" {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        }

        let rev = if disp_str == DispatchState::NotDispatched.as_str() {
            let changed = tx
                .execute(
                    "UPDATE task_attempts
                     SET dispatch_state = 'may_have_dispatched'
                     WHERE id = ?1 AND task_id = ?2 AND status = 'running' AND dispatch_state = 'not_dispatched'",
                    params![attempt_id, task_id],
                )
                .map_err(db_err)?;
            if changed != 1 {
                return Err(TaskCoreError::StaleAttemptWrite {
                    task_id: task_id.to_owned(),
                    attempt_id: attempt_id.to_owned(),
                });
            }
            let r = bump_revision(&tx)?;
            record_diag_event(
                &tx,
                r,
                task_id,
                Some(attempt_id),
                "dispatch_authorized",
                None,
                now_ms(),
            )?;
            r
        } else {
            read_revision(&tx)?
        };

        tx.commit().map_err(db_err)?;
        Ok(WriteAck {
            task_version: expected_task_version,
            revision: rev,
        })
    }

    /// Attempt-scoped checkpoint write: increments `checkpoint_seq` and `meta.revision`
    /// WITHOUT mutating `tasks.version` (prevents spurious cancel VersionConflict and
    /// worker self-invalidation).
    pub(crate) fn save_checkpoint(
        &mut self,
        task_id: &str,
        attempt_id: &str,
        expected_task_version: u64,
        checkpoint_text: &str,
    ) -> Result<WriteAck, TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;

        let fenced: bool = tx
            .query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM tasks
                    WHERE id = ?1 AND status = 'running' AND active_attempt_id = ?2 AND version = ?3
                )",
                params![task_id, attempt_id, expected_task_version as i64],
                |r| r.get(0),
            )
            .map_err(db_err)?;

        if !fenced {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        }

        let payload = serde_json::to_string(&serde_json::json!({ "text": checkpoint_text }))
            .map_err(|e| TaskCoreError::Database(e.to_string()))?;

        let changed = tx
            .execute(
                "UPDATE task_attempts
                 SET checkpoint_json = ?1,
                     checkpoint_seq = checkpoint_seq + 1
                 WHERE id = ?2 AND task_id = ?3 AND status = 'running'",
                params![payload, attempt_id, task_id],
            )
            .map_err(db_err)?;

        if changed != 1 {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        }

        let rev = bump_revision(&tx)?;
        tx.commit().map_err(db_err)?;
        Ok(WriteAck {
            task_version: expected_task_version,
            revision: rev,
        })
    }

    pub(crate) fn query(&mut self, query: &TaskQuery) -> Result<Vec<TaskRecord>, TaskCoreError> {
        let (sql, keys) = match query {
            TaskQuery::Ids(keys) => ("SELECT id FROM tasks WHERE id = ?1", keys),
            TaskQuery::Requests(keys) => (
                "SELECT id FROM tasks WHERE request_id = ?1 ORDER BY created_at, id",
                keys,
            ),
            TaskQuery::Types(keys) => (
                "SELECT id FROM tasks WHERE task_type = ?1 ORDER BY created_at, id",
                keys,
            ),
            TaskQuery::Attempts(keys) => ("SELECT task_id FROM task_attempts WHERE id = ?1", keys),
        };
        let tx = self.conn.transaction().map_err(db_err)?;
        let mut ids = Vec::new();
        {
            let mut stmt = tx.prepare(sql).map_err(db_err)?;
            for key in keys {
                let rows = stmt
                    .query_map([key], |r| r.get::<_, String>(0))
                    .map_err(db_err)?;
                for id in rows {
                    ids.push(id.map_err(db_err)?);
                }
            }
        }
        let tasks = ids
            .iter()
            .map(|id| read_task_with_attempts(&tx, id))
            .collect::<Result<Vec<_>, _>>()?;
        tx.commit().map_err(db_err)?;
        Ok(tasks)
    }

    pub(crate) fn resume_op(&self, op: &str) -> Result<Option<String>, TaskCoreError> {
        self.conn
            .query_row(
                "SELECT task_id FROM task_resume_ops WHERE resume_op_id = ?1",
                [op],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)
    }

    pub(crate) fn attempt_state(
        &self,
        id: &str,
    ) -> Result<Option<(TaskStatus, DispatchState)>, TaskCoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT status,dispatch_state FROM task_attempts WHERE id=?",
                [id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(db_err)?;
        row.map(|(s, d)| Ok((parse_task_status(&s)?, parse_dispatch_state(&d)?)))
            .transpose()
    }

    pub(crate) fn reconcile(
        &mut self,
        id: &str,
        winner: &str,
        text: &str,
    ) -> Result<Option<(TaskRecord, u64)>, TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let Some(task) = read_task_with_attempts_opt(&tx, id)? else {
            return Ok(None);
        };
        if task.status.is_terminal() {
            return Ok(None);
        }
        if !matches!(
            task.status,
            TaskStatus::Running | TaskStatus::Failed | TaskStatus::Interrupted
        ) || task
            .active_attempt_id
            .as_deref()
            .is_some_and(|active| active != winner)
        {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: id.into(),
                attempt_id: winner.into(),
            });
        }
        Self::finish_completion(tx, id, winner, task.version, text, true).map(Some)
    }

    pub(crate) fn complete_attempt(
        &mut self,
        task_id: &str,
        attempt_id: &str,
        expected_task_version: u64,
        result_text: &str,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        Self::finish_completion(
            tx,
            task_id,
            attempt_id,
            expected_task_version,
            result_text,
            false,
        )
    }
    fn finish_completion(
        tx: Transaction<'_>,
        task_id: &str,
        attempt_id: &str,
        expected_task_version: u64,
        result_text: &str,
        receipt: bool,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        let ts = now_ms();
        let result_json = serde_json::to_string(&serde_json::json!({ "text": result_text }))
            .map_err(|e| TaskCoreError::Database(e.to_string()))?;

        let task_changed = tx
            .execute(
                "UPDATE tasks
                 SET status = 'completed',
                     active_attempt_id = NULL,
                     result_json = ?1,
                     error_json = NULL,
                     version = version + 1,
                     updated_at = ?2
                 WHERE id = ?3
                   AND ((status = 'running' AND active_attempt_id = ?4)
                        OR (?6 AND status IN ('failed','interrupted')) )
                   AND version = ?5",
                params![
                    result_json,
                    ts,
                    task_id,
                    attempt_id,
                    expected_task_version as i64,
                    receipt
                ],
            )
            .map_err(db_err)?;

        if task_changed != 1 {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        }

        let att_changed = tx
            .execute(
                "UPDATE task_attempts
                 SET status = 'completed',
                     dispatch_state = CASE
                         WHEN dispatch_state = 'may_have_dispatched' THEN 'confirmed'
                         ELSE dispatch_state
                     END,
                     finished_at = ?1,
                     error_json = NULL
                 WHERE id = ?2 AND task_id = ?3 AND (status = 'running' OR (?4 AND status IN ('failed','interrupted')))",
                params![ts, attempt_id, task_id, receipt],
            )
            .map_err(db_err)?;

        if att_changed != 1 {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        }

        let rev = bump_revision(&tx)?;
        record_diag_event(&tx, rev, task_id, Some(attempt_id), "completed", None, ts)?;
        let task = read_task_with_attempts(&tx, task_id)?;
        tx.commit().map_err(db_err)?;
        Ok((task, rev))
    }

    pub(crate) fn fail_attempt(
        &mut self,
        task_id: &str,
        attempt_id: &str,
        expected_task_version: u64,
        error: &TaskErrorInfo,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;

        let ts = now_ms();
        let error_json =
            serde_json::to_string(error).map_err(|e| TaskCoreError::Database(e.to_string()))?;

        let task_changed = tx
            .execute(
                "UPDATE tasks
                 SET status = 'failed',
                     active_attempt_id = NULL,
                     error_json = ?1,
                     version = version + 1,
                     updated_at = ?2
                 WHERE id = ?3
                   AND status = 'running'
                   AND active_attempt_id = ?4
                   AND version = ?5",
                params![
                    error_json,
                    ts,
                    task_id,
                    attempt_id,
                    expected_task_version as i64
                ],
            )
            .map_err(db_err)?;

        if task_changed != 1 {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        }

        // Preserve dispatch_state (`may_have_dispatched` stays `may_have_dispatched`).
        let att_changed = tx
            .execute(
                "UPDATE task_attempts
                 SET status = 'failed',
                     finished_at = ?1,
                     error_json = ?2
                 WHERE id = ?3 AND task_id = ?4 AND status = 'running'",
                params![ts, error_json, attempt_id, task_id],
            )
            .map_err(db_err)?;

        if att_changed != 1 {
            return Err(TaskCoreError::StaleAttemptWrite {
                task_id: task_id.to_owned(),
                attempt_id: attempt_id.to_owned(),
            });
        }

        let rev = bump_revision(&tx)?;
        record_diag_event(
            &tx,
            rev,
            task_id,
            Some(attempt_id),
            "failed",
            Some(&error.code),
            ts,
        )?;
        let task = read_task_with_attempts(&tx, task_id)?;
        tx.commit().map_err(db_err)?;
        Ok((task, rev))
    }

    /// Commit-first serialized cancellation (R2 P0.1).
    /// Commits `Pending|Running -> Cancelled` BEFORE signalling the worker, preserving `dispatch_state`.
    pub(crate) fn cancel_task(
        &mut self,
        task_id: &str,
        expected_version: u64,
    ) -> Result<CancelOutcome, TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;

        let Some(existing) = read_task_with_attempts_opt(&tx, task_id)? else {
            return Ok(CancelOutcome::NotFound);
        };

        if existing.status.is_terminal() {
            return Ok(CancelOutcome::AlreadyTerminal {
                status: existing.status,
                task: existing,
            });
        }
        if existing.status == TaskStatus::Interrupted {
            return Ok(CancelOutcome::AlreadyInterrupted { task: existing });
        }
        if existing.version != expected_version {
            return Ok(CancelOutcome::VersionConflict {
                current_version: existing.version,
                current_status: existing.status,
            });
        }
        if existing.status == TaskStatus::Failed {
            return Err(TaskCoreError::InvalidTransition {
                from: TaskStatus::Failed,
                to: TaskStatus::Cancelled,
            });
        }

        let ts = now_ms();
        let cancelled_attempt_id = existing.active_attempt_id.clone();

        let task_changed = tx
            .execute(
                "UPDATE tasks
                 SET status = 'cancelled',
                     active_attempt_id = NULL,
                     version = version + 1,
                     updated_at = ?1
                 WHERE id = ?2 AND status IN ('pending', 'running') AND version = ?3",
                params![ts, task_id, expected_version as i64],
            )
            .map_err(db_err)?;

        if task_changed != 1 {
            return Ok(CancelOutcome::VersionConflict {
                current_version: existing.version,
                current_status: existing.status,
            });
        }

        if let Some(ref att_id) = cancelled_attempt_id {
            // Preserve dispatch_state!
            tx.execute(
                "UPDATE task_attempts
                 SET status = 'cancelled',
                     finished_at = ?1
                 WHERE id = ?2 AND task_id = ?3 AND status = 'running'",
                params![ts, att_id, task_id],
            )
            .map_err(db_err)?;
        }

        let rev = bump_revision(&tx)?;
        record_diag_event(
            &tx,
            rev,
            task_id,
            cancelled_attempt_id.as_deref(),
            "cancelled",
            None,
            ts,
        )?;
        let task = read_task_with_attempts(&tx, task_id)?;
        tx.commit().map_err(db_err)?;

        Ok(CancelOutcome::Cancelled {
            task,
            cancelled_attempt_id,
            revision: rev,
        })
    }

    /// With `resume_op_id`, asking again with the same id answers with the task as it is now.
    pub(crate) fn resume_task(
        &mut self,
        task_id: &str,
        expected_version: u64,
        acknowledge_risk: bool,
        max_pending: usize,
        resume_op_id: Option<&str>,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        if let Some(op) = resume_op_id {
            if op.trim().is_empty() {
                return Err(TaskCoreError::InvalidInput("resume_op_id".into()));
            }
            let done: Option<String> = tx
                .query_row(
                    "SELECT task_id FROM task_resume_ops WHERE resume_op_id = ?1",
                    [op],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_err)?;
            if let Some(done) = done {
                if done != task_id {
                    return Err(TaskCoreError::IdempotencyConflict);
                }
                let task = read_task_with_attempts(&tx, task_id)?;
                let rev = read_revision(&tx)?;
                return Ok((task, rev));
            }
        }

        let Some(existing) = read_task_with_attempts_opt(&tx, task_id)? else {
            return Err(TaskCoreError::NotFound(task_id.to_owned()));
        };

        if existing.version != expected_version {
            return Err(TaskCoreError::VersionConflict {
                expected: expected_version,
                current: existing.version,
                status: existing.status,
            });
        }
        validate_transition(existing.status, TaskStatus::Pending)?;

        if existing.has_unresolved_effect && !acknowledge_risk {
            return Err(TaskCoreError::RiskAcknowledgmentRequired);
        }

        let pending_count: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE status = 'pending'",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if pending_count as usize >= max_pending {
            return Err(TaskCoreError::QueueFull { limit: max_pending });
        }

        let ts = now_ms();
        let changed = tx
            .execute(
                "UPDATE tasks
                 SET status = 'pending',
                     active_attempt_id = NULL,
                     error_json = NULL,
                     version = version + 1,
                     updated_at = ?1
                 WHERE id = ?2 AND status IN ('interrupted', 'failed') AND version = ?3",
                params![ts, task_id, expected_version as i64],
            )
            .map_err(db_err)?;

        if changed != 1 {
            return Err(TaskCoreError::VersionConflict {
                expected: expected_version,
                current: existing.version,
                status: existing.status,
            });
        }

        if let Some(op) = resume_op_id {
            tx.execute(
                "INSERT INTO task_resume_ops(resume_op_id, task_id, created_at) VALUES(?1, ?2, ?3)",
                params![op, task_id, ts],
            )
            .map_err(db_err)?;
        }
        let rev = bump_revision(&tx)?;
        record_diag_event(
            &tx,
            rev,
            task_id,
            None,
            "resumed",
            Some(&format!("ack_risk={acknowledge_risk}")),
            ts,
        )?;
        let task = read_task_with_attempts(&tx, task_id)?;
        tx.commit().map_err(db_err)?;
        Ok((task, rev))
    }

    pub(crate) fn dismiss_task(
        &mut self,
        task_id: &str,
        expected_version: u64,
    ) -> Result<(TaskRecord, u64), TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;

        let Some(existing) = read_task_with_attempts_opt(&tx, task_id)? else {
            return Err(TaskCoreError::NotFound(task_id.to_owned()));
        };

        if existing.version != expected_version {
            return Err(TaskCoreError::VersionConflict {
                expected: expected_version,
                current: existing.version,
                status: existing.status,
            });
        }
        validate_transition(existing.status, TaskStatus::Cancelled)?;
        if !matches!(
            existing.status,
            TaskStatus::Interrupted | TaskStatus::Failed
        ) {
            return Err(TaskCoreError::InvalidTransition {
                from: existing.status,
                to: TaskStatus::Cancelled,
            });
        }

        let ts = now_ms();
        // Never modifies task_attempts dispatch history!
        let changed = tx
            .execute(
                "UPDATE tasks
                 SET status = 'cancelled',
                     active_attempt_id = NULL,
                     version = version + 1,
                     updated_at = ?1
                 WHERE id = ?2 AND status IN ('interrupted', 'failed') AND version = ?3",
                params![ts, task_id, expected_version as i64],
            )
            .map_err(db_err)?;

        if changed != 1 {
            return Err(TaskCoreError::VersionConflict {
                expected: expected_version,
                current: existing.version,
                status: existing.status,
            });
        }

        let rev = bump_revision(&tx)?;
        record_diag_event(&tx, rev, task_id, None, "dismissed", None, ts)?;
        let task = read_task_with_attempts(&tx, task_id)?;
        tx.commit().map_err(db_err)?;
        Ok((task, rev))
    }

    /// Marks all remaining `pending`/`running` tasks and running attempts `interrupted`
    /// atomically during bounded shutdown.
    pub(crate) fn interrupt_all_nonterminal(&mut self) -> Result<InterruptedBatch, TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;

        let mut stmt = tx
            .prepare("SELECT id, active_attempt_id, version FROM tasks WHERE status IN ('pending', 'running')")
            .map_err(db_err)?;
        let targets: Vec<(String, Option<String>, i64)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(db_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_err)?;
        drop(stmt);

        if targets.is_empty() {
            let rev = read_revision(&tx)?;
            tx.commit().map_err(db_err)?;
            return Ok((Vec::new(), rev));
        }

        let ts = now_ms();
        tx.execute(
            "UPDATE task_attempts SET status = 'interrupted', finished_at = ?1 WHERE status = 'running'",
            params![ts],
        )
        .map_err(db_err)?;

        tx.execute(
            "UPDATE tasks
             SET status = 'interrupted',
                 active_attempt_id = NULL,
                 version = version + 1,
                 updated_at = ?1
             WHERE status IN ('pending', 'running')",
            params![ts],
        )
        .map_err(db_err)?;

        let rev = bump_revision(&tx)?;
        record_diag_event(
            &tx,
            rev,
            "__system__",
            None,
            "shutdown_interrupt",
            Some(&format!("count={}", targets.len())),
            ts,
        )?;
        tx.commit().map_err(db_err)?;

        let changed = targets
            .into_iter()
            .map(|(id, att, ver)| (id, att, u64::try_from(ver).unwrap_or(0) + 1))
            .collect();
        Ok((changed, rev))
    }

    pub(crate) fn snapshot(&mut self) -> Result<TaskSnapshot, TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(db_err)?;
        let rev = read_revision(&tx)?;

        // Limit the history scan before merging the two disjoint sets. A negative
        // SQLite LIMIT means unlimited, so clamp the remaining capacity at zero.
        let mut tasks = {
            let mut stmt = tx
                .prepare(
                    "WITH active AS MATERIALIZED (
                         SELECT * FROM tasks INDEXED BY idx_tasks_status
                         WHERE status IN ('pending', 'running', 'interrupted')
                     ), recent AS (
                         SELECT * FROM tasks INDEXED BY idx_tasks_created_id
                         WHERE status IN ('completed', 'failed', 'cancelled')
                         ORDER BY created_at DESC, id ASC
                         LIMIT MAX(0, ?1 - (SELECT COUNT(*) FROM active))
                     )
                     SELECT * FROM active
                     UNION ALL SELECT * FROM recent
                     ORDER BY created_at DESC, id ASC",
                )
                .map_err(db_err)?;
            let mut rows = stmt.query([MAX_SNAPSHOT_TASKS as i64]).map_err(db_err)?;
            let mut tasks = Vec::new();
            while let Some(row) = rows.next().map_err(db_err)? {
                tasks.push(read_task_row(row)?);
            }
            tasks
        };
        load_snapshot_attempts(&tx, &mut tasks)?;
        tx.commit().map_err(db_err)?;

        Ok(TaskSnapshot {
            schema_version: SCHEMA_VERSION,
            database_id: self.database_id.clone(),
            revision: rev,
            tasks,
            active_progress: Vec::new(),
        })
    }

    pub(crate) fn revision(&mut self) -> Result<RevisionSnapshot, TaskCoreError> {
        let rev: i64 = self
            .conn
            .query_row("SELECT revision FROM meta WHERE id = 1", [], |r| r.get(0))
            .map_err(db_err)?;
        Ok(RevisionSnapshot {
            database_id: self.database_id.clone(),
            revision: u64::try_from(rev).unwrap_or(0),
        })
    }

    pub(crate) fn verify_invariants(&mut self) -> Result<(), TaskCoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(db_err)?;
        verify_invariants_in_tx(&tx)?;
        tx.commit().map_err(db_err)?;
        Ok(())
    }

    pub(crate) fn pending_count(&self) -> Result<u32, TaskCoreError> {
        let count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM tasks WHERE status = 'pending'",
                [],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        Ok(u32::try_from(count).unwrap_or(u32::MAX))
    }

    pub(crate) fn close(self) -> Result<(), TaskCoreError> {
        self.conn
            .close()
            .map_err(|(_conn, err)| TaskCoreError::Database(format!("close sqlite: {err}")))
    }
}

fn read_revision(tx: &Transaction<'_>) -> Result<u64, TaskCoreError> {
    let rev: i64 = tx
        .query_row("SELECT revision FROM meta WHERE id = 1", [], |r| r.get(0))
        .map_err(db_err)?;
    Ok(u64::try_from(rev).unwrap_or(0))
}

fn bump_revision(tx: &Transaction<'_>) -> Result<u64, TaskCoreError> {
    tx.execute("UPDATE meta SET revision = revision + 1 WHERE id = 1", [])
        .map_err(db_err)?;
    read_revision(tx)
}

fn record_diag_event(
    tx: &Transaction<'_>,
    revision: u64,
    task_id: &str,
    attempt_id: Option<&str>,
    kind: &str,
    detail: Option<&str>,
    ts: i64,
) -> Result<(), TaskCoreError> {
    tx.execute(
        "INSERT INTO task_diag_events (revision, task_id, attempt_id, kind, detail, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![revision as i64, task_id, attempt_id, kind, detail, ts],
    )
    .map_err(db_err)?;
    tx.execute(
        "DELETE FROM task_diag_events
         WHERE seq <= (SELECT COALESCE(MAX(seq), 0) - ?1 FROM task_diag_events)",
        params![MAX_DIAG_EVENTS],
    )
    .map_err(db_err)?;
    Ok(())
}

fn parse_task_status(s: &str) -> Result<TaskStatus, TaskCoreError> {
    TaskStatus::parse(s).ok_or_else(|| TaskCoreError::Database(format!("invalid task status: {s}")))
}

fn parse_attempt_status(s: &str) -> Result<AttemptStatus, TaskCoreError> {
    AttemptStatus::parse(s)
        .ok_or_else(|| TaskCoreError::Database(format!("invalid attempt status: {s}")))
}

fn parse_dispatch_state(s: &str) -> Result<DispatchState, TaskCoreError> {
    DispatchState::parse(s)
        .ok_or_else(|| TaskCoreError::Database(format!("invalid dispatch_state: {s}")))
}

fn extract_text_field(json_opt: Option<String>) -> Option<String> {
    let raw = json_opt?;
    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
        if let Some(s) = val.get("text").and_then(|v| v.as_str()) {
            return Some(s.to_owned());
        }
    }
    Some(raw)
}

fn read_task_with_attempts(
    tx: &Transaction<'_>,
    task_id: &str,
) -> Result<TaskRecord, TaskCoreError> {
    read_task_with_attempts_opt(tx, task_id)?
        .ok_or_else(|| TaskCoreError::NotFound(task_id.to_owned()))
}

fn read_task_with_attempts_opt(
    tx: &Transaction<'_>,
    task_id: &str,
) -> Result<Option<TaskRecord>, TaskCoreError> {
    let mut stmt = tx
        .prepare("SELECT * FROM tasks WHERE id = ?1")
        .map_err(db_err)?;
    let mut rows = stmt.query([task_id]).map_err(db_err)?;
    let Some(row) = rows.next().map_err(db_err)? else {
        return Ok(None);
    };
    let mut task = read_task_row(row)?;
    let mut stmt = tx
        .prepare("SELECT * FROM task_attempts WHERE task_id = ?1 ORDER BY attempt_no ASC")
        .map_err(db_err)?;
    let mut rows = stmt.query([task_id]).map_err(db_err)?;
    while let Some(row) = rows.next().map_err(db_err)? {
        task.attempts.push(read_attempt_row(row)?);
    }
    task.has_unresolved_effect = has_unresolved_effect(&task.attempts);
    Ok(Some(task))
}

fn load_snapshot_attempts(
    tx: &Transaction<'_>,
    tasks: &mut [TaskRecord],
) -> Result<(), TaskCoreError> {
    // One query for a normal snapshot. Large recovery sets can exceed SQLite's
    // bind parameter limit, so batch those without splitting a task's history.
    for chunk in tasks.chunks_mut(500) {
        let placeholders = vec!["?"; chunk.len()].join(",");
        let mut stmt = tx
            .prepare(&format!(
                "SELECT * FROM task_attempts WHERE task_id IN ({placeholders})
                 ORDER BY task_id, attempt_no ASC"
            ))
            .map_err(db_err)?;
        let ids = chunk.iter().map(|task| &task.id);
        let mut rows = stmt
            .query(rusqlite::params_from_iter(ids))
            .map_err(db_err)?;
        let mut by_task: HashMap<String, Vec<AttemptRecord>> = HashMap::new();
        while let Some(row) = rows.next().map_err(db_err)? {
            let attempt = read_attempt_row(row)?;
            by_task
                .entry(attempt.task_id.clone())
                .or_default()
                .push(attempt);
        }
        for task in chunk {
            task.attempts = by_task.remove(&task.id).unwrap_or_default();
            task.has_unresolved_effect = has_unresolved_effect(&task.attempts);
        }
    }
    Ok(())
}

fn read_task_row(row: &rusqlite::Row<'_>) -> Result<TaskRecord, TaskCoreError> {
    let spec_version: i64 = row.get("spec_version").map_err(db_err)?;
    let version: i64 = row.get("version").map_err(db_err)?;
    let status: String = row.get("status").map_err(db_err)?;
    let error_json: Option<String> = row.get("error_json").map_err(db_err)?;
    Ok(TaskRecord {
        id: row.get("id").map_err(db_err)?,
        request_id: row.get("request_id").map_err(db_err)?,
        task_type: row.get("task_type").map_err(db_err)?,
        scope_key: row.get("scope_key").map_err(db_err)?,
        spec_version: u32::try_from(spec_version).unwrap_or(1),
        spec_json: row.get("spec_json").map_err(db_err)?,
        input_fingerprint: row.get("input_fingerprint").map_err(db_err)?,
        status: parse_task_status(&status)?,
        version: u64::try_from(version).unwrap_or(1),
        active_attempt_id: row.get("active_attempt_id").map_err(db_err)?,
        has_unresolved_effect: false,
        result_text: extract_text_field(row.get("result_json").map_err(db_err)?),
        error: error_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<TaskErrorInfo>(s).ok()),
        attempts: Vec::new(),
        created_at_ms: row.get("created_at").map_err(db_err)?,
        updated_at_ms: row.get("updated_at").map_err(db_err)?,
    })
}

fn read_attempt_row(row: &rusqlite::Row<'_>) -> Result<AttemptRecord, TaskCoreError> {
    let attempt_no: i64 = row.get("attempt_no").map_err(db_err)?;
    let status: String = row.get("status").map_err(db_err)?;
    let dispatch_state: String = row.get("dispatch_state").map_err(db_err)?;
    let checkpoint_seq: i64 = row.get("checkpoint_seq").map_err(db_err)?;
    let error_json: Option<String> = row.get("error_json").map_err(db_err)?;
    Ok(AttemptRecord {
        id: row.get("id").map_err(db_err)?,
        task_id: row.get("task_id").map_err(db_err)?,
        attempt_no: u32::try_from(attempt_no).unwrap_or(0),
        status: parse_attempt_status(&status)?,
        dispatch_state: parse_dispatch_state(&dispatch_state)?,
        checkpoint_seq: u64::try_from(checkpoint_seq).unwrap_or(0),
        checkpoint_text: extract_text_field(row.get("checkpoint_json").map_err(db_err)?),
        started_at_ms: row.get("started_at").map_err(db_err)?,
        finished_at_ms: row.get("finished_at").map_err(db_err)?,
        error: error_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<TaskErrorInfo>(s).ok()),
    })
}

/// Checks all Phase 0 persistence invariants inside a transaction.
fn verify_invariants_in_tx(tx: &Transaction<'_>) -> Result<(), TaskCoreError> {
    // 1. Non-running tasks must have active_attempt_id IS NULL and 0 running attempts.
    let bad_non_running: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM tasks INDEXED BY idx_tasks_nonrunning_active_attempt
             WHERE status != 'running' AND active_attempt_id IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    if bad_non_running > 0 {
        return Err(TaskCoreError::InvariantViolation(format!(
            "{bad_non_running} non-running tasks have active_attempt_id set"
        )));
    }

    // 2. Running tasks must point to an existing running attempt for the same task.
    let bad_running: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM tasks t INDEXED BY idx_tasks_running
             WHERE t.status = 'running'
               AND (t.active_attempt_id IS NULL OR NOT EXISTS (
                   SELECT 1 FROM task_attempts a
                   WHERE a.id = t.active_attempt_id AND a.task_id = t.id AND a.status = 'running'
               ))",
            [],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    if bad_running > 0 {
        return Err(TaskCoreError::InvariantViolation(format!(
            "{bad_running} running tasks lack a matching running attempt"
        )));
    }

    // 3. No orphaned running attempts whose parent task is not running with that active_attempt_id.
    let orphan_attempts: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM task_attempts a INDEXED BY one_running_attempt
             WHERE a.status = 'running'
               AND NOT EXISTS (
                   SELECT 1 FROM tasks t
                   WHERE t.id = a.task_id AND t.status = 'running' AND t.active_attempt_id = a.id
               )",
            [],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    if orphan_attempts > 0 {
        return Err(TaskCoreError::InvariantViolation(format!(
            "{orphan_attempts} orphaned running attempts found"
        )));
    }

    // 4. Completed tasks must have result_json NOT NULL.
    let bad_completed: i64 = tx
        .query_row(
            "SELECT COUNT(*) FROM tasks INDEXED BY idx_tasks_completed_null_result
             WHERE status = 'completed' AND result_json IS NULL",
            [],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    if bad_completed > 0 {
        return Err(TaskCoreError::InvariantViolation(format!(
            "{bad_completed} completed tasks missing result_json"
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn snapshot_and_invariants_with_large_history() {
        let (mut repo, _) = TaskRepo::open_in_memory().unwrap();
        repo.conn
            .execute_batch(
                "WITH RECURSIVE history(n) AS (
                     VALUES(1) UNION ALL SELECT n + 1 FROM history WHERE n < 10000
                 )
                 INSERT INTO tasks (id, request_id, task_type, scope_key, spec_version, spec_json,
                                    input_fingerprint, status, version, result_json, created_at, updated_at)
                 SELECT n, n, 'fake', '', 1, '{}', 'fp', 'completed', 3, '{}', n, n FROM history;
                 INSERT INTO task_attempts (id, task_id, attempt_no, status, dispatch_state, started_at, finished_at)
                 SELECT id, id, 1, 'completed', 'confirmed', created_at, updated_at FROM tasks;

                 INSERT INTO tasks (id, request_id, task_type, scope_key, spec_version, spec_json,
                                    input_fingerprint, status, version, active_attempt_id, created_at, updated_at)
                 VALUES ('p', 'p', 'fake', '', 1, '{}', 'fp', 'pending', 1, NULL, 0, 0),
                        ('r', 'r', 'fake', '', 1, '{}', 'fp', 'running', 2, 'run', 0, 0),
                        ('i', 'i', 'fake', '', 1, '{}', 'fp', 'interrupted', 5, NULL, 0, 0);
                 INSERT INTO task_attempts (id, task_id, attempt_no, status, dispatch_state, started_at)
                 VALUES ('run', 'r', 1, 'running', 'not_dispatched', 0),
                        ('second', 'i', 2, 'interrupted', 'not_dispatched', 0),
                        ('first', 'i', 1, 'interrupted', 'may_have_dispatched', 0);",
            )
            .unwrap();

        let start = Instant::now();
        let tasks = repo.snapshot().unwrap().tasks;
        let snapshot_time = start.elapsed();
        let start = Instant::now();
        repo.verify_invariants().unwrap();
        let verify_time = start.elapsed();
        eprintln!("snapshot {snapshot_time:?}, verify_invariants {verify_time:?}");

        assert_eq!(tasks.len(), MAX_SNAPSHOT_TASKS);
        let (recent, active) = tasks.split_at(tasks.len() - 3);
        for (index, task) in recent.iter().enumerate() {
            assert_eq!(task.id, (10_000 - index).to_string());
            assert_eq!(task.attempts.len(), 1);
            assert_eq!(task.attempts[0].task_id, task.id);
        }
        assert_eq!(active[0].id, "i");
        assert!(active[0].has_unresolved_effect);
        assert_eq!(active[0].attempts[0].id, "first");
        assert_eq!(active[0].attempts[1].id, "second");
        assert_eq!(active[1].id, "p");
        assert!(active[1].attempts.is_empty());
        assert_eq!(active[2].id, "r");
        assert_eq!(active[2].attempts[0].id, "run");
        assert!(
            snapshot_time < Duration::from_millis(500),
            "{snapshot_time:?}"
        );
        assert!(verify_time < Duration::from_millis(500), "{verify_time:?}");
    }

    #[test]
    fn snapshot_keeps_all_active_tasks_above_limit() {
        let (mut repo, _) = TaskRepo::open_in_memory().unwrap();
        repo.conn
            .execute_batch(
                "WITH RECURSIVE rows(n) AS (
                     VALUES(1) UNION ALL SELECT n + 1 FROM rows WHERE n < 1002
                 )
                 INSERT INTO tasks (id, request_id, task_type, scope_key, spec_version, spec_json,
                                    input_fingerprint, status, version, created_at, updated_at)
                 SELECT n, n, 'fake', '', 1, '{}', 'fp',
                        CASE WHEN n = 1002 THEN 'failed' ELSE 'interrupted' END, 1, n, n FROM rows;
                 INSERT INTO task_attempts (id, task_id, attempt_no, status, dispatch_state, started_at)
                 SELECT id, id, 1, status, 'not_dispatched', created_at FROM tasks;",
            )
            .unwrap();
        let tasks = repo.snapshot().unwrap().tasks;
        assert_eq!(tasks.len(), 1001);
        for (index, task) in tasks.iter().enumerate() {
            assert_eq!(task.id, (1001 - index).to_string());
            assert_eq!(task.attempts[0].task_id, task.id);
        }
    }
}
