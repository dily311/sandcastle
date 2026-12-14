ALTER TABLE person ADD COLUMN deleted_at INTEGER;
ALTER TABLE person ADD COLUMN purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1));
UPDATE person SET deleted_at = unixepoch(), meta = json_remove(meta, '$.deleted')
    WHERE json_extract(meta, '$.deleted') = 1;

CREATE TABLE trash (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('story', 'character', 'persona', 'cast', 'preset', 'lorebook', 'regex', 'profile')),
    item_id TEXT NOT NULL,
    label TEXT NOT NULL,
    snapshot TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(snapshot)),
    cascade_of TEXT REFERENCES trash(id),
    deleted_at INTEGER NOT NULL DEFAULT (unixepoch()),
    purge_after INTEGER NOT NULL,
    UNIQUE (kind, item_id)
);
CREATE INDEX trash_due ON trash(purge_after);
INSERT INTO trash(id, kind, item_id, label, deleted_at, purge_after)
    SELECT lower(hex(randomblob(16))), 'story', id, title,
           coalesce(deleted_at, unixepoch()), coalesce(deleted_at, unixepoch()) + 30 * 86400
    FROM story WHERE deleted = 1 AND purged = 0;
INSERT INTO trash(id, kind, item_id, label, deleted_at, purge_after)
    SELECT lower(hex(randomblob(16))), kind, id, name,
           deleted_at, deleted_at + 30 * 86400
    FROM person WHERE deleted_at IS NOT NULL AND purged = 0;

-- GenerationSnapshot 보류
ALTER TABLE task ADD COLUMN held_reason TEXT;
ALTER TABLE task ADD COLUMN snapshot TEXT CHECK (snapshot IS NULL OR json_valid(snapshot));
