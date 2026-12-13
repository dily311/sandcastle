CREATE TABLE library (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('preset', 'lorebook', 'regex', 'quick_reply')),
    name TEXT NOT NULL,
    data TEXT NOT NULL CHECK (json_valid(data)),
    raw TEXT NOT NULL CHECK (json_valid(raw)),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX library_by_kind_name ON library(kind, name);
