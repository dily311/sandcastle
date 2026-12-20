-- Rebuild with foreign_keys disabled by the actor. Keep the existing external FTS index.
CREATE TABLE event_v7 (
    story_id TEXT NOT NULL REFERENCES story(id),
    seq INTEGER NOT NULL CHECK (seq > 0),
    uid TEXT NOT NULL UNIQUE CHECK (length(trim(uid)) > 0),
    origin_uid TEXT,
    at_ms INTEGER NOT NULL,
    real_at_ms INTEGER NOT NULL,
    channel TEXT NOT NULL CHECK (channel IN ('scene', 'feed') OR channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
        OR channel GLOB 'board:?*' OR channel GLOB 'letter:?*' OR channel GLOB 'notice:?*'),
    kind TEXT NOT NULL CHECK (length(trim(kind)) > 0),
    actor_id TEXT REFERENCES person(id),
    actor_name TEXT,
    place TEXT,
    body TEXT NOT NULL,
    meta_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta_json) AND json_type(meta_json) = 'object'),
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1)),
    purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1)),
    rev INTEGER NOT NULL DEFAULT 1 CHECK (rev >= 1),
    base_rev INTEGER,
    origin_device_id TEXT,
    PRIMARY KEY (story_id, seq)
) WITHOUT ROWID;
INSERT INTO event_v7 SELECT * FROM event;
DROP TABLE event;
ALTER TABLE event_v7 RENAME TO event;

CREATE TABLE threads_v7 (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (channel IN ('scene', 'feed') OR channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
        OR channel GLOB 'board:?*' OR channel GLOB 'letter:?*' OR channel GLOB 'notice:?*'),
    skin TEXT NOT NULL DEFAULT 'chat' CHECK (skin IN ('chat', 'phone', 'letter', 'notice')),
    created_at INTEGER NOT NULL,
    UNIQUE (story_id, channel)
);
INSERT INTO threads_v7 SELECT * FROM threads;
DROP TABLE threads;
ALTER TABLE threads_v7 RENAME TO threads;

CREATE TABLE held_drafts_v7 (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    attempt_id TEXT NOT NULL UNIQUE CHECK (length(trim(attempt_id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (
        channel IN ('scene', 'feed') OR channel GLOB 'dm:?*'
        OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
        OR channel GLOB 'board:?*' OR channel GLOB 'letter:?*' OR channel GLOB 'notice:?*'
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
INSERT INTO held_drafts_v7 SELECT * FROM held_drafts;
DROP TABLE held_drafts;
ALTER TABLE held_drafts_v7 RENAME TO held_drafts;

CREATE INDEX idx_event_actor ON event(actor_id, story_id, seq) WHERE actor_id IS NOT NULL;
CREATE INDEX idx_held_drafts_story ON held_drafts(story_id, status, created_at DESC);
CREATE TRIGGER event_fts_insert AFTER INSERT ON event
WHEN new.deleted = 0 AND new.purged = 0 BEGIN
    INSERT INTO event_fts_map(story_id, seq) VALUES(new.story_id, new.seq);
    INSERT INTO event_body_fts(rowid, body) VALUES(last_insert_rowid(), new.body);
END;

CREATE TRIGGER event_fts_update AFTER UPDATE OF body, deleted, purged ON event BEGIN
    DELETE FROM event_body_fts WHERE rowid = (SELECT id FROM event_fts_map WHERE story_id = old.story_id AND seq = old.seq);
    DELETE FROM event_fts_map WHERE story_id = old.story_id AND seq = old.seq;
    INSERT INTO event_fts_map(story_id, seq) SELECT new.story_id, new.seq WHERE new.deleted = 0 AND new.purged = 0;
    INSERT INTO event_body_fts(rowid, body) SELECT id, new.body FROM event_fts_map WHERE story_id = new.story_id AND seq = new.seq;
END;

CREATE TRIGGER event_fts_delete AFTER DELETE ON event BEGIN
    DELETE FROM event_body_fts WHERE rowid = (SELECT id FROM event_fts_map WHERE story_id = old.story_id AND seq = old.seq);
    DELETE FROM event_fts_map WHERE story_id = old.story_id AND seq = old.seq;
END;

-- Authoritative per-story authorized cast (prevents cross-story/cross-persona recipient spoofing!).
CREATE TABLE story_cast (
    story_id TEXT NOT NULL REFERENCES story(id),
    person_id TEXT NOT NULL REFERENCES person(id),
    added_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, person_id)
) WITHOUT ROWID;
CREATE INDEX idx_story_cast_person ON story_cast(person_id);

-- Backfill existing story participants into story_cast.
INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at)
SELECT id, persona_id, created_at FROM story WHERE persona_id IS NOT NULL;
INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at)
SELECT story_id, actor_id, real_at_ms FROM event WHERE actor_id IS NOT NULL;
INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at)
SELECT story_id, person_id, 0 FROM event_audience;

CREATE TABLE story_era_settings (
    story_id TEXT PRIMARY KEY NOT NULL REFERENCES story(id),
    era_skin TEXT NOT NULL DEFAULT 'modern' CHECK (era_skin IN ('modern', 'historical_letter', 'fantasy_scroll', 'scifi_comm')),
    custom_labels_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(custom_labels_json)),
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE story_threads (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (
        channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
        OR channel GLOB 'board:?*' OR channel GLOB 'letter:?*' OR channel GLOB 'notice:?*'
    ),
    surface_kind TEXT NOT NULL CHECK (surface_kind IN ('dm', 'group', 'call', 'board', 'letter', 'notice')),
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    participant_ids_json TEXT NOT NULL CHECK (json_valid(participant_ids_json) AND json_type(participant_ids_json) = 'array'),
    muted INTEGER NOT NULL DEFAULT 0 CHECK (muted IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    UNIQUE (story_id, channel)
);
CREATE INDEX idx_story_threads_story ON story_threads(story_id, deleted_at, updated_at DESC);

-- Viewer-scoped read state per thread (NEVER shared unread_count across different viewers!).
CREATE TABLE thread_read_states (
    story_id TEXT NOT NULL REFERENCES story(id),
    thread_id TEXT NOT NULL REFERENCES story_threads(id) ON DELETE CASCADE,
    viewer_id TEXT NOT NULL REFERENCES person(id),
    last_read_seq INTEGER NOT NULL DEFAULT 0 CHECK (last_read_seq >= 0),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, thread_id, viewer_id)
) WITHOUT ROWID;

CREATE TABLE held_draft_dispatches (
    draft_id TEXT NOT NULL REFERENCES held_drafts(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    surface_kind TEXT NOT NULL CHECK (surface_kind IN ('sms', 'letter')),
    target_channel TEXT NOT NULL CHECK (target_channel GLOB 'dm:?*' OR target_channel GLOB 'letter:?*'),
    sender_id TEXT NOT NULL REFERENCES person(id),
    recipient_id TEXT NOT NULL REFERENCES person(id),
    body TEXT NOT NULL,
    PRIMARY KEY (draft_id, position)
) WITHOUT ROWID;

CREATE TABLE read_annotations (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    viewer_id TEXT NOT NULL REFERENCES person(id),
    event_seq INTEGER NOT NULL CHECK (event_seq > 0),
    event_rev INTEGER NOT NULL CHECK (event_rev >= 1),
    kind TEXT NOT NULL CHECK (kind IN ('highlight', 'bookmark', 'note')),
    start_offset INTEGER CHECK (start_offset IS NULL OR start_offset >= 0),
    end_offset INTEGER CHECK (end_offset IS NULL OR (start_offset IS NOT NULL AND end_offset > start_offset)),
    color TEXT NOT NULL DEFAULT 'amber',
    note TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);
CREATE INDEX idx_read_annotations_story_viewer ON read_annotations(story_id, viewer_id, event_seq);

CREATE TABLE read_progress (
    story_id TEXT NOT NULL REFERENCES story(id),
    viewer_id TEXT NOT NULL REFERENCES person(id),
    last_read_seq INTEGER NOT NULL DEFAULT 0 CHECK (last_read_seq >= 0),
    chapter_index INTEGER NOT NULL DEFAULT 0 CHECK (chapter_index >= 0),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, viewer_id)
) WITHOUT ROWID;

CREATE TABLE character_routines (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    precedence_key TEXT NOT NULL CHECK (length(trim(precedence_key)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    person_id TEXT NOT NULL REFERENCES person(id),
    channel_scope TEXT NOT NULL DEFAULT '*' CHECK (length(trim(channel_scope)) > 0),
    weekday_mask INTEGER NOT NULL DEFAULT 127 CHECK (weekday_mask BETWEEN 1 AND 127),
    start_minute INTEGER NOT NULL CHECK (start_minute BETWEEN 0 AND 1439),
    end_minute INTEGER NOT NULL CHECK (end_minute BETWEEN 1 AND 1440 AND end_minute > start_minute),
    status TEXT NOT NULL CHECK (status IN ('free', 'busy', 'sleep')),
    place TEXT NOT NULL DEFAULT '',
    label TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);
CREATE INDEX idx_character_routines_lookup ON character_routines(story_id, person_id, channel_scope);

CREATE TABLE proactive_policies (
    story_id TEXT PRIMARY KEY NOT NULL REFERENCES story(id),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    quiet_start_minute INTEGER NOT NULL DEFAULT 1380 CHECK (quiet_start_minute BETWEEN 0 AND 1439),
    quiet_end_minute INTEGER NOT NULL DEFAULT 420 CHECK (quiet_end_minute BETWEEN 0 AND 1439),
    min_cooldown_ms INTEGER NOT NULL DEFAULT 1800000 CHECK (min_cooldown_ms >= 0),
    busy_debounce_ms INTEGER NOT NULL DEFAULT 300000 CHECK (busy_debounce_ms >= 0),
    max_daily_proactive INTEGER NOT NULL DEFAULT 5 CHECK (max_daily_proactive >= 0),
    chattiness_milli INTEGER NOT NULL DEFAULT 500 CHECK (chattiness_milli BETWEEN 0 AND 1000),
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE scheduled_events (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    request_id TEXT UNIQUE,
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (
        channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
        OR channel GLOB 'board:?*' OR channel GLOB 'letter:?*' OR channel GLOB 'notice:?*'
    ),
    kind TEXT NOT NULL CHECK (kind IN ('proactive_dm', 'incoming_call', 'delayed_reply', 'letter_delivery')),
    actor_id TEXT NOT NULL REFERENCES person(id),
    audience_ids_json TEXT NOT NULL CHECK (json_valid(audience_ids_json) AND json_type(audience_ids_json) = 'array'),
    profile_id TEXT NOT NULL REFERENCES provider_profiles(id),
    model_override TEXT,
    due_at_ms INTEGER NOT NULL,
    real_due_at_ms INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'dispatched', 'delivered', 'cancelled', 'failed', 'skipped')),
    trigger_reason TEXT NOT NULL DEFAULT '',
    task_id TEXT,
    delivered_event_seq INTEGER,
    claimed_at_ms INTEGER,
    dispatched_at_ms INTEGER,
    delivered_at_ms INTEGER,
    quota_day_utc INTEGER,
    last_wake_at_ms INTEGER,
    nudge_count INTEGER NOT NULL DEFAULT 0 CHECK (nudge_count >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX idx_scheduled_events_due ON scheduled_events(story_id, status, real_due_at_ms);
-- Enforces at most ONE active busy-wake delayed_reply per (story, channel, actor)!
CREATE UNIQUE INDEX idx_scheduled_active_wake
    ON scheduled_events(story_id, channel, actor_id)
    WHERE kind = 'delayed_reply' AND status IN ('pending', 'dispatched');

CREATE TABLE proactive_job_receipts (
    task_id TEXT PRIMARY KEY NOT NULL,
    request_id TEXT NOT NULL UNIQUE,
    attempt_id TEXT NOT NULL UNIQUE,
    scheduled_event_id TEXT NOT NULL UNIQUE REFERENCES scheduled_events(id),
    story_id TEXT NOT NULL REFERENCES story(id),
    result_json TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at INTEGER NOT NULL
);
