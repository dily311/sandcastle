-- One row per resume a caller asked for. Telling a repeat from a new request survives a crash.
CREATE TABLE IF NOT EXISTS task_resume_ops (
    resume_op_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(resume_op_id)) > 0),
    task_id TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL
) WITHOUT ROWID;
