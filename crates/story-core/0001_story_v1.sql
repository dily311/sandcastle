CREATE TABLE story_meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    database_id TEXT NOT NULL,
    schema_version INTEGER NOT NULL,
    revision INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE person (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    kind TEXT NOT NULL CHECK (kind IN ('character', 'cast', 'persona')),
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    card_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(card_json)),
    meta_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta_json)),
    deleted_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE story (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    parent_id TEXT REFERENCES story(id),
    fork_seq INTEGER CHECK (fork_seq > 0),
    fork_revision INTEGER CHECK (fork_revision >= 0),
    persona_id TEXT REFERENCES person(id),
    clock_driver TEXT NOT NULL DEFAULT 'manual' CHECK (clock_driver IN ('realtime', 'narrative', 'manual')),
    clock_at INTEGER NOT NULL,
    clock_anchor_real_at INTEGER,
    clock_paused INTEGER NOT NULL DEFAULT 0 CHECK (clock_paused IN (0, 1)),
    clock_cap_hours INTEGER CHECK (clock_cap_hours IS NULL OR clock_cap_hours >= 0),
    cache_epoch INTEGER NOT NULL DEFAULT 1 CHECK (cache_epoch >= 1),
    meta_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta_json)),
    deleted_at INTEGER,
    purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK ((parent_id IS NULL) = (fork_seq IS NULL) AND (parent_id IS NULL) = (fork_revision IS NULL))
);

CREATE TABLE event (
    story_id TEXT NOT NULL REFERENCES story(id),
    seq INTEGER NOT NULL CHECK (seq > 0),
    uid TEXT NOT NULL UNIQUE CHECK (length(trim(uid)) > 0),
    origin_uid TEXT,
    at_ms INTEGER NOT NULL,
    real_at_ms INTEGER NOT NULL,
    channel TEXT NOT NULL CHECK (channel IN ('scene', 'feed') OR channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'),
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

CREATE TABLE event_audience (
    story_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (story_id, seq, person_id),
    FOREIGN KEY (story_id, seq) REFERENCES event(story_id, seq)
) WITHOUT ROWID;

CREATE TABLE event_fts_map (
    id INTEGER PRIMARY KEY,
    story_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    UNIQUE (story_id, seq)
);

CREATE TABLE threads (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (channel IN ('scene', 'feed') OR channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'),
    skin TEXT NOT NULL DEFAULT 'chat' CHECK (skin IN ('chat', 'phone', 'letter', 'notice')),
    created_at INTEGER NOT NULL,
    UNIQUE (story_id, channel)
);

CREATE TABLE thread_events (
    story_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    thread_id TEXT NOT NULL REFERENCES threads(id),
    op TEXT NOT NULL CHECK (op IN ('create', 'invite', 'leave', 'rename', 'delete')),
    payload_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(payload_json) AND json_type(payload_json) = 'object'),
    PRIMARY KEY (story_id, seq),
    FOREIGN KEY (story_id, seq) REFERENCES event(story_id, seq)
) WITHOUT ROWID;

CREATE TABLE thread_prefs (
    story_id TEXT NOT NULL REFERENCES story(id),
    thread_id TEXT NOT NULL REFERENCES threads(id),
    prefs_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(prefs_json) AND json_type(prefs_json) = 'object'),
    PRIMARY KEY (story_id, thread_id)
) WITHOUT ROWID;

CREATE INDEX idx_story_children ON story(parent_id, fork_seq) WHERE parent_id IS NOT NULL AND purged = 0;
CREATE INDEX idx_event_actor ON event(actor_id, story_id, seq) WHERE actor_id IS NOT NULL;
CREATE INDEX idx_event_audience_person ON event_audience(person_id, story_id, seq);
CREATE VIRTUAL TABLE event_body_fts USING fts5(body, tokenize = 'trigram');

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
