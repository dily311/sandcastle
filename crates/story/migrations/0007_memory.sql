CREATE VIRTUAL TABLE event_body_fts USING fts5(story UNINDEXED, seq UNINDEXED, body);

INSERT INTO event_body_fts(story, seq, body)
SELECT story, seq, body FROM event WHERE deleted = 0;

CREATE TRIGGER event_fts_insert AFTER INSERT ON event WHEN new.deleted = 0 BEGIN
    INSERT INTO event_body_fts(story, seq, body) VALUES (new.story, new.seq, new.body);
END;

CREATE TRIGGER event_fts_update AFTER UPDATE OF body, deleted ON event BEGIN
    DELETE FROM event_body_fts WHERE story = old.story AND seq = old.seq;
    INSERT INTO event_body_fts(story, seq, body) SELECT new.story, new.seq, new.body WHERE new.deleted = 0;
END;

CREATE TABLE diary_cache (
    story TEXT NOT NULL,
    person TEXT NOT NULL REFERENCES person(id),
    story_day TEXT NOT NULL,
    source_key TEXT NOT NULL,
    text TEXT NOT NULL,
    PRIMARY KEY (story, person, story_day)
) WITHOUT ROWID;

CREATE INDEX diary_cache_source ON diary_cache(person, story_day, source_key);

CREATE TABLE plugin_setting (
    plugin TEXT NOT NULL REFERENCES plugin(id),
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY(plugin, key)
) WITHOUT ROWID;
