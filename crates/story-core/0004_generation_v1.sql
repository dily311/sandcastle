CREATE TABLE held_drafts (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    attempt_id TEXT NOT NULL UNIQUE CHECK (length(trim(attempt_id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (
        channel IN ('scene', 'feed') OR channel GLOB 'dm:?*'
        OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
    ),
    actor_id TEXT REFERENCES person(id),
    audience_ids_json TEXT NOT NULL CHECK (json_valid(audience_ids_json) AND json_type(audience_ids_json) = 'array'),
    content TEXT NOT NULL,
    conflict_reason TEXT NOT NULL CHECK (length(trim(conflict_reason)) > 0),
    snapshot_seq INTEGER NOT NULL CHECK (snapshot_seq >= 0),
    current_seq INTEGER NOT NULL CHECK (current_seq >= 0),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'committed', 'discarded')),
    created_at INTEGER NOT NULL,
    resolved_at INTEGER
);
CREATE INDEX idx_held_drafts_story ON held_drafts(story_id, status, created_at DESC);

-- Task/request-level completion receipt persisted atomically with the committed assistant
-- event or held_draft. Prevents double-billing and duplicate commits if the process crashes
-- after story.db commits but before tasks.db marks the attempt Completed.
CREATE TABLE generation_receipts (
    task_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(task_id)) > 0),
    request_id TEXT NOT NULL UNIQUE CHECK (length(trim(request_id)) > 0),
    winning_attempt_id TEXT NOT NULL UNIQUE CHECK (length(trim(winning_attempt_id)) > 0),
    outcome_kind TEXT NOT NULL CHECK (outcome_kind IN ('committed', 'held_draft')),
    event_uid TEXT,
    event_seq INTEGER,
    held_draft_id TEXT REFERENCES held_drafts(id),
    result_json TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at INTEGER NOT NULL
);
