-- Device-local app settings (theme, chat display). Not story events.
CREATE TABLE app_setting (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    data TEXT NOT NULL CHECK (json_valid(data) AND json_type(data) = 'object')
);

INSERT INTO app_setting(id, data) VALUES (1, '{}');

-- Image names/tags are mutable UI metadata.  The bytes remain ordinary files
-- under app-data/images (story illustrations) or app-data/people (person media).
CREATE TABLE image_asset (
    path TEXT PRIMARY KEY NOT NULL,
    name TEXT,
    tags TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(tags) AND json_type(tags) = 'array'),
    source TEXT NOT NULL DEFAULT 'upload',
    created_at INTEGER NOT NULL DEFAULT (unixepoch())
);
