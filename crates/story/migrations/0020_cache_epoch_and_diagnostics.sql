-- 0020: Phase 3 — Cache Epoch separation & CacheDiagnostics persistence
-- Pure ADD COLUMN on `story` (never rebuilds `story`/`event` under PRAGMA foreign_keys = ON).

ALTER TABLE story ADD COLUMN cache_epoch INTEGER NOT NULL DEFAULT 1;
ALTER TABLE story ADD COLUMN cache_compressed_through_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE story ADD COLUMN cache_break_reason TEXT;

CREATE TABLE cache_diagnostics (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    story_id TEXT NOT NULL REFERENCES story(id),
    task_id TEXT,
    epoch INTEGER NOT NULL,
    prefix_hash TEXT NOT NULL,
    prefix_tokens INTEGER NOT NULL,
    dynamic_tokens INTEGER NOT NULL,
    actual_cached_tokens INTEGER,
    cache_write_tokens INTEGER,
    break_reason TEXT,
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE INDEX cache_diagnostics_story_idx ON cache_diagnostics(story_id, id DESC);
