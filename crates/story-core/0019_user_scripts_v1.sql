-- Rebuild with foreign_keys disabled by the actor. A purged item stays as a tombstone that sync can carry.
CREATE TABLE library_items_v19 (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    kind TEXT NOT NULL CHECK (kind IN (
        'preset', 'lorebook', 'regex', 'quick_reply', 'sticker_pack', 'font', 'status_panel', 'story_card', 'theme',
        'document', 'user_script', 'agent_chat', 'story_script'
    )),
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    scope TEXT NOT NULL DEFAULT 'global' CHECK (scope IN ('global', 'character', 'story')),
    scope_id TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    order_key TEXT NOT NULL CHECK (length(trim(order_key)) > 0),
    data_json TEXT NOT NULL CHECK (json_valid(data_json)),
    raw_json TEXT NOT NULL CHECK (json_valid(raw_json)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1)),
    CHECK (
        (scope = 'global' AND scope_id IS NULL)
        OR (scope IN ('character', 'story') AND scope_id IS NOT NULL AND length(trim(scope_id)) > 0)
    ),
    CHECK (kind <> 'story_script' OR (scope = 'story' AND scope_id IS NOT NULL))
);
INSERT INTO library_items_v19 SELECT *, 0 FROM library_items;
DROP TABLE library_items;
ALTER TABLE library_items_v19 RENAME TO library_items;
CREATE INDEX idx_library_items_kind_scope ON library_items(kind, scope, scope_id, sort_order, order_key, id);

-- A paid draft is kept until the composer that asked for it has it.
CREATE TABLE generation_receipts_v18 (
    task_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(task_id)) > 0),
    request_id TEXT NOT NULL UNIQUE CHECK (length(trim(request_id)) > 0),
    winning_attempt_id TEXT NOT NULL UNIQUE CHECK (length(trim(winning_attempt_id)) > 0),
    outcome_kind TEXT NOT NULL CHECK (outcome_kind IN ('committed', 'held_draft', 'draft')),
    event_uid TEXT,
    event_seq INTEGER,
    held_draft_id TEXT REFERENCES held_drafts(id),
    result_json TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at INTEGER NOT NULL,
    channel TEXT,
    persona_id TEXT,
    audience_ids_json TEXT,
    restore_generation INTEGER,
    delivered_at INTEGER
);
INSERT INTO generation_receipts_v18(task_id, request_id, winning_attempt_id, outcome_kind, event_uid,
    event_seq, held_draft_id, result_json, created_at)
SELECT task_id, request_id, winning_attempt_id, outcome_kind, event_uid, event_seq, held_draft_id,
    result_json, created_at FROM generation_receipts;
DROP TABLE generation_receipts;
ALTER TABLE generation_receipts_v18 RENAME TO generation_receipts;

-- A note belongs to the room it was written in and to the people who were there.
ALTER TABLE short_term_notes ADD COLUMN channel TEXT NOT NULL DEFAULT 'scene';
ALTER TABLE short_term_notes ADD COLUMN audience_key TEXT NOT NULL DEFAULT '';
CREATE INDEX idx_short_term_notes_scope ON short_term_notes(story_id, kind, note_key, channel, audience_key);
DROP VIEW memory_versions;
CREATE VIEW memory_versions(memory_kind,id,story_id,anchor,created_rev,key1,key2,status,pinned,suppressed,user_override,lineage_id,arc_id) AS
SELECT 'short_term_note',id,story_id,origin_seq,created_rev,kind,
       CASE WHEN channel = 'scene' AND audience_key = '' THEN note_key
            ELSE note_key || char(31) || channel || char(31) || audience_key END,
       status,pinned,suppressed,user_override,NULL,NULL FROM short_term_notes
UNION ALL
SELECT 'world_fact',id,story_id,origin_seq,created_rev,kind,fact_key,
       status,pinned,suppressed,user_override,NULL,NULL FROM world_facts
UNION ALL
SELECT 'character_belief',id,story_id,origin_seq,created_rev,owner_id,topic_key,
       status,pinned,suppressed,user_override,NULL,NULL FROM character_beliefs
UNION ALL
SELECT 'character_memory',id,story_id,origin_seq,created_rev,owner_id,topic_key,
       status,pinned,suppressed,user_override,NULL,NULL FROM character_memories
UNION ALL
SELECT 'episode',id,story_id,end_seq,created_rev,lineage_id,NULL,
       status,pinned,suppressed,user_override,lineage_id,NULL FROM episodes
UNION ALL
SELECT 'arc_block',id,story_id,end_seq,created_rev,lineage_id,NULL,
       status,pinned,suppressed,user_override,lineage_id,arc_id FROM arc_blocks
UNION ALL
SELECT 'arc',id,story_id,end_seq,created_rev,lineage_id,NULL,
       status,pinned,suppressed,user_override,lineage_id,NULL FROM arcs;

-- A held regeneration or continuation knows what it was made for after a restart.
ALTER TABLE held_drafts ADD COLUMN action_mode TEXT NOT NULL DEFAULT 'reply'
    CHECK (action_mode IN ('reply', 'regenerate', 'continue'));
ALTER TABLE held_drafts ADD COLUMN target_binding_json TEXT
    CHECK (target_binding_json IS NULL OR json_valid(target_binding_json));
ALTER TABLE held_drafts ADD COLUMN consumed_prev_prefix_bytes INTEGER NOT NULL DEFAULT 0
    CHECK (consumed_prev_prefix_bytes >= 0);

CREATE INDEX idx_event_script_effects ON event(story_id, seq)
WHERE kind = 'variables'
   OR json_extract(meta_json, '$.scriptEffects') IS NOT NULL
   OR json_extract(meta_json, '$.continuationJournal') IS NOT NULL;

-- Local only. Raised by every change of who may see what, never reset.
CREATE TABLE local_visibility_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    visibility_epoch INTEGER NOT NULL DEFAULT 1 CHECK (visibility_epoch >= 1)
);
INSERT INTO local_visibility_state(id, visibility_epoch) VALUES(1, 1);

-- Replicated. Who may see a picture, one row per place it is used.
CREATE TABLE blob_visibility (
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    scope_key TEXT NOT NULL CHECK (length(trim(scope_key)) > 0),
    visibility_scope TEXT NOT NULL CHECK (visibility_scope IN ('global', 'story_public', 'audience', 'legacy_restricted')),
    story_id TEXT,
    channel TEXT,
    audience_ids_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(audience_ids_json) AND json_type(audience_ids_json) = 'array'),
    PRIMARY KEY (sha256, scope_key),
    CHECK ((visibility_scope IN ('global', 'legacy_restricted')) = (story_id IS NULL))
) WITHOUT ROWID;
CREATE INDEX idx_blob_visibility_story ON blob_visibility(story_id);

-- Replicated. The clock a branch started from, when its story predates clock checkpoints.
CREATE TABLE branch_clock_baselines (
    story_id TEXT PRIMARY KEY NOT NULL REFERENCES story(id),
    baseline_clock_json TEXT NOT NULL CHECK (json_valid(baseline_clock_json)),
    source_event_uid TEXT NOT NULL CHECK (length(trim(source_event_uid)) > 0),
    created_at INTEGER NOT NULL
) WITHOUT ROWID;

-- Local only. What this device approved to run, by the hash of the approved script.
CREATE TABLE user_script_approvals (
    story_id TEXT NOT NULL CHECK (length(trim(story_id)) > 0),
    script_id TEXT NOT NULL CHECK (length(trim(script_id)) > 0),
    approved_sha256 TEXT NOT NULL CHECK (length(approved_sha256) = 64 AND approved_sha256 NOT GLOB '*[^0-9a-f]*'),
    approved_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, script_id)
) WITHOUT ROWID;

CREATE TABLE user_script_runs (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL,
    script_id TEXT NOT NULL,
    logical_script_id TEXT NOT NULL,
    script_version INTEGER NOT NULL,
    hook TEXT NOT NULL,
    channel TEXT NOT NULL,
    visibility_scope TEXT NOT NULL CHECK (visibility_scope IN ('story_public', 'audience')),
    audience_ids_json TEXT NOT NULL CHECK (json_valid(audience_ids_json) AND json_type(audience_ids_json) = 'array'),
    trigger_key TEXT,
    cause_seq INTEGER,
    status TEXT NOT NULL,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    summary_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(summary_json)),
    created_at INTEGER NOT NULL
);
CREATE INDEX idx_user_script_runs_story ON user_script_runs(story_id, created_at DESC);

CREATE TABLE clock_op_receipts (
    clock_op_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(clock_op_id)) > 0),
    story_id TEXT NOT NULL,
    request_fingerprint TEXT NOT NULL,
    result_snapshot_json TEXT NOT NULL CHECK (json_valid(result_snapshot_json)),
    created_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE utility_op_receipts (
    request_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(request_id)) > 0),
    op_kind TEXT NOT NULL,
    story_id TEXT NOT NULL,
    request_fingerprint TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('in_flight', 'completed')),
    result_json TEXT CHECK (result_json IS NULL OR json_valid(result_json)),
    created_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE partial_reply_acceptances (
    attempt_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(attempt_id)) > 0),
    generation_group_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    story_id TEXT NOT NULL,
    channel TEXT NOT NULL,
    mode TEXT NOT NULL CHECK (mode IN ('reply', 'regenerate', 'continue')),
    generation_snapshot_json TEXT NOT NULL CHECK (json_valid(generation_snapshot_json)),
    target_binding_json TEXT CHECK (target_binding_json IS NULL OR json_valid(target_binding_json)),
    reply_classification TEXT NOT NULL CHECK (reply_classification IN ('reply_text', 'reasoning_only', 'empty')),
    reply_text TEXT NOT NULL DEFAULT '',
    consumed_prev_prefix_bytes INTEGER NOT NULL DEFAULT 0 CHECK (consumed_prev_prefix_bytes >= 0),
    dispatches_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(dispatches_json)),
    reasoning_text TEXT,
    superseded_by_task_id TEXT,
    retired_at INTEGER,
    retired_reason TEXT CHECK (retired_reason IS NULL OR retired_reason IN ('superseded', 'resumed', 'sync_conflict_relocated')),
    consumed_at INTEGER,
    created_at INTEGER NOT NULL,
    CHECK (mode = 'reply' OR target_binding_json IS NOT NULL)
);
CREATE INDEX idx_partial_reply_acceptances_story ON partial_reply_acceptances(story_id, created_at DESC);

CREATE TABLE generation_group_frontiers (
    generation_group_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(generation_group_id)) > 0),
    story_id TEXT NOT NULL,
    current_task_id TEXT NOT NULL,
    current_attempt_id TEXT NOT NULL,
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE generation_group_claims (
    generation_group_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(generation_group_id)) > 0),
    story_id TEXT NOT NULL,
    winner_task_id TEXT NOT NULL,
    winner_attempt_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('accepted', 'committed', 'held')),
    created_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE generation_group_reservations (
    op_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(op_id)) > 0),
    op_kind TEXT NOT NULL CHECK (op_kind IN ('initial', 'retry', 'resume')),
    generation_group_id TEXT NOT NULL,
    story_id TEXT NOT NULL,
    predecessor_attempt_id TEXT,
    expected_task_fingerprint TEXT,
    task_id TEXT,
    status TEXT NOT NULL CHECK (status IN ('reserved', 'registered', 'released')),
    created_at INTEGER NOT NULL,
    CHECK (op_kind = 'initial' OR predecessor_attempt_id IS NOT NULL),
    CHECK (op_kind = 'resume' OR expected_task_fingerprint IS NOT NULL)
) WITHOUT ROWID;
CREATE INDEX idx_generation_group_reservations_group ON generation_group_reservations(generation_group_id);

-- Every device publishes again in the new format, even with nothing changed.
UPDATE sync_target_state SET last_pushed_logical_digest = NULL, last_pushed_bundle_version_tag = NULL;
