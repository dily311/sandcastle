-- story: 분기별 시계 + 휴지통/영구삭제 표시
ALTER TABLE story ADD COLUMN clock_driver TEXT NOT NULL DEFAULT 'manual'
    CHECK (clock_driver IN ('realtime', 'narrative', 'manual'));
UPDATE story SET clock_driver = 'realtime' WHERE clock_mode = 'real';
ALTER TABLE story ADD COLUMN clock_anchor_real_at TEXT;
UPDATE story SET clock_anchor_real_at = clock_at WHERE clock_driver = 'realtime';
ALTER TABLE story ADD COLUMN clock_paused INTEGER NOT NULL DEFAULT 0 CHECK (clock_paused IN (0, 1));
-- NULL = 전역 따름, 0 = 끔
ALTER TABLE story ADD COLUMN clock_cap_hours INTEGER CHECK (clock_cap_hours IS NULL OR clock_cap_hours >= 0);
ALTER TABLE story ADD COLUMN deleted_at INTEGER;
UPDATE story SET deleted_at = unixepoch() WHERE deleted = 1;
ALTER TABLE story ADD COLUMN purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1));
CREATE INDEX story_children ON story(parent, fork_seq) WHERE parent IS NOT NULL;

-- event: 동기화 식별자·개정·발신자 스냅샷·영구삭제
ALTER TABLE event ADD COLUMN uid TEXT;
UPDATE event SET uid = lower(hex(randomblob(16)));
CREATE UNIQUE INDEX event_uid ON event(uid);
CREATE TRIGGER event_uid_required BEFORE INSERT ON event WHEN new.uid IS NULL
BEGIN SELECT RAISE(ABORT, 'event.uid required'); END;
ALTER TABLE event ADD COLUMN actor_name TEXT;
UPDATE event SET actor_name = (SELECT name FROM person WHERE id = event.actor) WHERE actor IS NOT NULL;
ALTER TABLE event ADD COLUMN rev INTEGER NOT NULL DEFAULT 1 CHECK (rev >= 1);
ALTER TABLE event ADD COLUMN base_rev INTEGER;
ALTER TABLE event ADD COLUMN origin_device_id TEXT;
ALTER TABLE event ADD COLUMN purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1));
CREATE INDEX event_by_actor ON event(actor, story, seq) WHERE actor IS NOT NULL;

-- FTS5: 정수 rowid 매핑으로 삭제·갱신 때 전체 스캔 제거
DROP TRIGGER event_fts_insert;
DROP TRIGGER event_fts_update;
DROP TABLE event_body_fts;
CREATE TABLE event_fts_map (
    id INTEGER PRIMARY KEY,
    story TEXT NOT NULL,
    seq INTEGER NOT NULL,
    UNIQUE (story, seq)
);
CREATE VIRTUAL TABLE event_body_fts USING fts5(body, tokenize = 'trigram');
INSERT INTO event_fts_map(story, seq) SELECT story, seq FROM event WHERE deleted = 0 ORDER BY story, seq;
INSERT INTO event_body_fts(rowid, body)
    SELECT m.id, e.body FROM event_fts_map m JOIN event e ON e.story = m.story AND e.seq = m.seq;

CREATE TRIGGER event_fts_insert AFTER INSERT ON event WHEN new.deleted = 0 AND new.purged = 0 BEGIN
    INSERT INTO event_fts_map(story, seq) VALUES (new.story, new.seq);
    INSERT INTO event_body_fts(rowid, body)
        SELECT id, new.body FROM event_fts_map WHERE story = new.story AND seq = new.seq;
END;
CREATE TRIGGER event_fts_update AFTER UPDATE OF body, deleted, purged ON event BEGIN
    DELETE FROM event_body_fts WHERE rowid = (SELECT id FROM event_fts_map WHERE story = old.story AND seq = old.seq);
    DELETE FROM event_fts_map WHERE story = old.story AND seq = old.seq;
    INSERT INTO event_fts_map(story, seq) SELECT new.story, new.seq WHERE new.deleted = 0 AND new.purged = 0;
    INSERT INTO event_body_fts(rowid, body)
        SELECT id, new.body FROM event_fts_map WHERE story = new.story AND seq = new.seq;
END;
CREATE TRIGGER event_fts_delete AFTER DELETE ON event BEGIN
    DELETE FROM event_body_fts WHERE rowid = (SELECT id FROM event_fts_map WHERE story = old.story AND seq = old.seq);
    DELETE FROM event_fts_map WHERE story = old.story AND seq = old.seq;
END;

-- 스레드: 정체(threads) + 분기 격리 조작(thread_events, 사건 seq 공간 공유) + 조상 폴백 취향
CREATE TABLE threads (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (
        channel IN ('scene', 'feed') OR channel GLOB 'dm:?*'
        OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'),
    skin TEXT NOT NULL DEFAULT 'chat' CHECK (skin IN ('chat', 'phone', 'letter', 'notice')),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (story_id, channel)
);
CREATE TABLE thread_events (
    story_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    thread_id TEXT NOT NULL REFERENCES threads(id),
    op TEXT NOT NULL CHECK (op IN ('create', 'invite', 'leave', 'rename', 'delete')),
    payload TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(payload) AND json_type(payload) = 'object'),
    PRIMARY KEY (story_id, seq),
    FOREIGN KEY (story_id, seq) REFERENCES event(story, seq)
) WITHOUT ROWID;
CREATE INDEX thread_events_by_thread ON thread_events(thread_id, story_id, seq);
CREATE TABLE thread_prefs (
    story_id TEXT NOT NULL REFERENCES story(id),
    thread_id TEXT NOT NULL REFERENCES threads(id),
    prefs TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(prefs) AND json_type(prefs) = 'object'),
    PRIMARY KEY (story_id, thread_id)
) WITHOUT ROWID;
