CREATE TABLE person (
    id TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('character', 'cast', 'persona')),
    name TEXT NOT NULL,
    card TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(card)),
    meta TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta))
);

CREATE TABLE story (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    parent TEXT REFERENCES story(id),
    fork_seq INTEGER CHECK (fork_seq > 0),
    clock_mode TEXT NOT NULL CHECK (clock_mode IN ('real', 'manual')),
    clock_at TEXT NOT NULL,
    meta TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta)),
    CHECK ((parent IS NULL) = (fork_seq IS NULL))
);

CREATE TABLE event (
    story TEXT NOT NULL REFERENCES story(id),
    seq INTEGER NOT NULL CHECK (seq > 0),
    at TEXT NOT NULL,
    real_at TEXT NOT NULL,
    channel TEXT NOT NULL CHECK (
        channel IN ('scene', 'feed') OR channel GLOB 'dm:?*'
        OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
    ),
    kind TEXT NOT NULL,
    actor TEXT REFERENCES person(id),
    place TEXT,
    body TEXT NOT NULL,
    meta TEXT NOT NULL DEFAULT '{}' CHECK (
        json_valid(meta) AND json_type(meta) = 'object'
        AND (json_type(meta, '$.edits') IS NULL OR json_type(meta, '$.edits') = 'array')
    ),
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1)),
    PRIMARY KEY (story, seq)
) WITHOUT ROWID;

CREATE TABLE event_audience (
    story TEXT NOT NULL,
    seq INTEGER NOT NULL,
    person TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (story, seq, person),
    FOREIGN KEY (story, seq) REFERENCES event(story, seq)
) WITHOUT ROWID;

CREATE INDEX audience_by_person ON event_audience(person, story, seq);
