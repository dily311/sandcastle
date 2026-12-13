CREATE TABLE task (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    kind TEXT NOT NULL,
    story TEXT NOT NULL REFERENCES story(id),
    state TEXT NOT NULL CHECK (state IN ('running', 'completed', 'failed', 'cancelled', 'denied', 'unknown')),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    error TEXT,
    draft TEXT NOT NULL DEFAULT ''
);

CREATE INDEX task_running ON task(state) WHERE state = 'running';
