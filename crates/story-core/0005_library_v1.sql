ALTER TABLE provider_profiles ADD COLUMN secret_bound_target TEXT;

CREATE TABLE library_items (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    kind TEXT NOT NULL CHECK (kind IN ('preset', 'lorebook', 'regex', 'quick_reply')),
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
    CHECK (
        (scope = 'global' AND scope_id IS NULL)
        OR (scope IN ('character', 'story') AND scope_id IS NOT NULL AND length(trim(scope_id)) > 0)
    )
);
CREATE INDEX idx_library_items_kind_scope ON library_items(kind, scope, scope_id, sort_order, order_key, id);

CREATE TABLE story_library_links (
    story_id TEXT PRIMARY KEY NOT NULL REFERENCES story(id),
    preset_id TEXT REFERENCES library_items(id),
    zone1_cutoff_seq INTEGER NOT NULL DEFAULT 0 CHECK (zone1_cutoff_seq >= 0),
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE story_lorebooks (
    story_id TEXT NOT NULL REFERENCES story(id),
    lorebook_id TEXT NOT NULL REFERENCES library_items(id),
    sort_order INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (story_id, lorebook_id)
) WITHOUT ROWID;
CREATE INDEX idx_story_lorebooks_order ON story_lorebooks(story_id, sort_order, lorebook_id);

CREATE TABLE event_swipes (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    swipe_index INTEGER NOT NULL CHECK (swipe_index >= 0),
    body TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
    created_at INTEGER NOT NULL,
    FOREIGN KEY (story_id, seq) REFERENCES event(story_id, seq),
    UNIQUE (story_id, seq, swipe_index)
);
CREATE UNIQUE INDEX idx_event_swipes_one_active ON event_swipes(story_id, seq) WHERE is_active = 1;
