CREATE TABLE diary_user_state (
    story TEXT NOT NULL REFERENCES story(id),
    person TEXT NOT NULL REFERENCES person(id),
    story_day TEXT NOT NULL,
    override_text TEXT,
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0,1)),
    PRIMARY KEY(story, person, story_day)
) WITHOUT ROWID;

CREATE TABLE diary_bundle_cache (
    story TEXT NOT NULL REFERENCES story(id),
    person TEXT NOT NULL REFERENCES person(id),
    level TEXT NOT NULL CHECK (level IN ('week','month')),
    period TEXT NOT NULL,
    source_key TEXT NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY(story, person, level, period)
) WITHOUT ROWID;

CREATE TABLE diary_pin (
    story TEXT NOT NULL,
    person TEXT NOT NULL REFERENCES person(id),
    entry_kind TEXT NOT NULL,
    entry_id TEXT NOT NULL,
    label TEXT NOT NULL,
    PRIMARY KEY(story, person, entry_kind, entry_id)
) WITHOUT ROWID;
