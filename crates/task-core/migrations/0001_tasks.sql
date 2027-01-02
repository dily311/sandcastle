-- Sandcastle v3 Phase 0 — Task Engine Schema v1 (0001_tasks.sql)

CREATE TABLE IF NOT EXISTS meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    database_id TEXT NOT NULL CHECK (length(trim(database_id)) > 0),
    revision INTEGER NOT NULL CHECK (revision >= 0),
    schema_version INTEGER NOT NULL CHECK (schema_version >= 1)
);

CREATE TABLE IF NOT EXISTS tasks (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    request_id TEXT NOT NULL UNIQUE CHECK (length(trim(request_id)) > 0),
    task_type TEXT NOT NULL CHECK (length(trim(task_type)) > 0),
    scope_key TEXT NOT NULL,
    spec_version INTEGER NOT NULL CHECK (spec_version >= 1),
    spec_json TEXT NOT NULL CHECK (length(spec_json) > 0),
    input_fingerprint TEXT NOT NULL CHECK (length(trim(input_fingerprint)) > 0),
    status TEXT NOT NULL CHECK (status IN ('pending', 'running', 'completed', 'failed', 'cancelled', 'interrupted')),
    version INTEGER NOT NULL CHECK (version >= 1),
    active_attempt_id TEXT,
    result_json TEXT,
    error_json TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status);
CREATE INDEX IF NOT EXISTS idx_tasks_created_at ON tasks(created_at DESC);
CREATE INDEX IF NOT EXISTS idx_tasks_created_id ON tasks(created_at DESC, id ASC);

-- Keep invariant checks proportional to running tasks and violations.
CREATE INDEX IF NOT EXISTS idx_tasks_nonrunning_active_attempt ON tasks(id)
WHERE status != 'running' AND active_attempt_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_tasks_running ON tasks(id) WHERE status = 'running';
CREATE INDEX IF NOT EXISTS idx_tasks_completed_null_result ON tasks(id)
WHERE status = 'completed' AND result_json IS NULL;

CREATE TABLE IF NOT EXISTS task_attempts (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    attempt_no INTEGER NOT NULL CHECK (attempt_no >= 1),
    status TEXT NOT NULL CHECK (status IN ('running', 'completed', 'failed', 'cancelled', 'interrupted')),
    dispatch_state TEXT NOT NULL CHECK (dispatch_state IN ('not_dispatched', 'may_have_dispatched', 'confirmed')),
    checkpoint_seq INTEGER NOT NULL DEFAULT 0 CHECK (checkpoint_seq >= 0),
    checkpoint_json TEXT,
    started_at INTEGER NOT NULL,
    finished_at INTEGER,
    error_json TEXT,
    UNIQUE(task_id, attempt_no)
);

CREATE INDEX IF NOT EXISTS idx_task_attempts_task_id ON task_attempts(task_id, attempt_no ASC);

-- Invariant: at most one running attempt per task at any time.
CREATE UNIQUE INDEX IF NOT EXISTS one_running_attempt
ON task_attempts(task_id)
WHERE status = 'running';

-- Bounded diagnostic ring table (not a replay-authoritative event log).
CREATE TABLE IF NOT EXISTS task_diag_events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    revision INTEGER NOT NULL,
    task_id TEXT NOT NULL,
    attempt_id TEXT,
    kind TEXT NOT NULL,
    detail TEXT,
    created_at INTEGER NOT NULL
);
