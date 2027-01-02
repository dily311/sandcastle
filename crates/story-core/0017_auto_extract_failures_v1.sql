-- Local scheduling state. A failed paid call must not be retried on every app restart.
CREATE TABLE auto_extract_failures (
    story_id TEXT NOT NULL REFERENCES story(id) ON DELETE CASCADE,
    channel TEXT NOT NULL,
    tip_seq INTEGER NOT NULL CHECK (tip_seq > 0),
    PRIMARY KEY (story_id, channel)
) WITHOUT ROWID;
