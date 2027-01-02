-- Rebuild with foreign_keys disabled by the actor. Only the list of kinds grows.
CREATE TABLE library_items_v18 (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    kind TEXT NOT NULL CHECK (kind IN (
        'preset', 'lorebook', 'regex', 'quick_reply', 'sticker_pack', 'font', 'status_panel', 'story_card', 'theme',
        'document', 'user_script', 'agent_chat'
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
    CHECK (
        (scope = 'global' AND scope_id IS NULL)
        OR (scope IN ('character', 'story') AND scope_id IS NOT NULL AND length(trim(scope_id)) > 0)
    )
);
INSERT INTO library_items_v18 SELECT * FROM library_items;
DROP TABLE library_items;
ALTER TABLE library_items_v18 RENAME TO library_items;
CREATE INDEX idx_library_items_kind_scope ON library_items(kind, scope, scope_id, sort_order, order_key, id);
