-- M46 다인봇 출연진 개편: 로어북 '캐릭터' 분류로 정하던 등장인물을 따로 둔다 (로어북은 순수 설정집으로).
--
-- - cast_members: 캐릭터(character_id) 또는 대화방(conversation_id) 하나가 갖는 출연진.
--   대화방의 출연진 = 그 대화방 캐릭터의 출연진(대화방에서 끈 것 빼고) + 대화방 출연진, 보낼 때마다 다시 모은다.
--   설명은 always_active면 늘, 아니면 keys(JSON 배열)가 최근 기록에 나올 때 월드인포처럼 들어간다.
-- - cast_member_images: 출연진의 감정 이름별 그림 (빈 감정 = 기본 그림).
--   파일은 characters/<캐릭터 id>/cast/<출연진 id>/ 또는 characters/cast/<대화방 id>/<출연진 id>/.
-- - conversation_cast_off: 대화방에서 끈 캐릭터 출연진.
-- - characters.multi_char_enabled: 다인봇 지시를 보낼지 (기본 꺼짐).
--   conversations.multi_char_enabled: NULL이면 캐릭터 값을 따르고, 0·1이면 그 대화방만 덮어쓴다.
-- 아직 배포 전이라 예전 로어북 등장인물·그림은 옮기지 않고 지운다 (2026-12-08 사용자 결정).

DROP TABLE IF EXISTS worldinfo_entry_images;
DELETE FROM sync_tombstones WHERE tbl = 'worldinfo_entry_images';
ALTER TABLE worldinfo_entries DROP COLUMN cast_name;

ALTER TABLE characters ADD COLUMN multi_char_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN multi_char_enabled INTEGER;

-- c.* 를 새 열까지 다시 펼치도록 뷰를 다시 만든다
DROP VIEW IF EXISTS v_conversations_with_count;
CREATE VIEW v_conversations_with_count AS
SELECT c.*, COUNT(m.id) AS message_count, MAX(m.created_at) AS last_message_at
FROM conversations c
LEFT JOIN messages m ON c.id = m.conversation_id
GROUP BY c.id;

CREATE TABLE IF NOT EXISTS cast_members (
  id              TEXT PRIMARY KEY,
  character_id    TEXT REFERENCES characters(id) ON DELETE CASCADE,
  conversation_id TEXT REFERENCES conversations(id) ON DELETE CASCADE,
  name            TEXT NOT NULL,
  description     TEXT NOT NULL DEFAULT '',
  avatar          TEXT,
  avatar_fit      TEXT,
  color           TEXT,
  status          TEXT NOT NULL DEFAULT '',
  always_active   INTEGER NOT NULL DEFAULT 0,
  keys            TEXT NOT NULL DEFAULT '[]',
  enabled         INTEGER NOT NULL DEFAULT 1,
  sort_order      INTEGER NOT NULL DEFAULT 0,
  created_at      INTEGER NOT NULL,
  updated_at      INTEGER NOT NULL DEFAULT 0,
  CHECK ((character_id IS NULL) <> (conversation_id IS NULL))
);
CREATE INDEX IF NOT EXISTS idx_cast_members_character ON cast_members(character_id);
CREATE INDEX IF NOT EXISTS idx_cast_members_conversation ON cast_members(conversation_id);

CREATE TABLE IF NOT EXISTS cast_member_images (
  id             TEXT PRIMARY KEY,
  cast_member_id TEXT NOT NULL REFERENCES cast_members(id) ON DELETE CASCADE,
  emotion        TEXT NOT NULL DEFAULT '',
  file_path      TEXT NOT NULL,
  thumb_path     TEXT,
  sort_order     INTEGER NOT NULL DEFAULT 0,
  created_at     INTEGER NOT NULL DEFAULT 0,
  updated_at     INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_cast_member_images_emotion ON cast_member_images(cast_member_id, emotion COLLATE NOCASE);

CREATE TABLE IF NOT EXISTS conversation_cast_off (
  conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  cast_member_id  TEXT NOT NULL REFERENCES cast_members(id) ON DELETE CASCADE,
  created_at      INTEGER NOT NULL DEFAULT 0,
  updated_at      INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (conversation_id, cast_member_id)
);
CREATE INDEX IF NOT EXISTS idx_conversation_cast_off_member ON conversation_cast_off(cast_member_id);

-- 변경 추적 (920 규칙)
CREATE TRIGGER cast_members_touch_insert AFTER INSERT ON cast_members FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE cast_members SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER cast_members_touch_update AFTER UPDATE ON cast_members FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE cast_members SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER cast_member_images_touch_insert AFTER INSERT ON cast_member_images FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE cast_member_images SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER cast_member_images_touch_update AFTER UPDATE ON cast_member_images FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE cast_member_images SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER conversation_cast_off_touch_insert AFTER INSERT ON conversation_cast_off FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE conversation_cast_off SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER conversation_cast_off_touch_update AFTER UPDATE ON conversation_cast_off FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE conversation_cast_off SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- 지운 기록 (921 규칙)
CREATE TRIGGER cast_members_tombstone AFTER DELETE ON cast_members FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('cast_members', json_array(OLD.id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER cast_members_untombstone AFTER INSERT ON cast_members FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'cast_members' AND key = json_array(NEW.id); END;
CREATE TRIGGER cast_member_images_tombstone AFTER DELETE ON cast_member_images FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('cast_member_images', json_array(OLD.id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER cast_member_images_untombstone AFTER INSERT ON cast_member_images FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'cast_member_images' AND key = json_array(NEW.id); END;
CREATE TRIGGER conversation_cast_off_tombstone AFTER DELETE ON conversation_cast_off FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('conversation_cast_off', json_array(OLD.conversation_id, OLD.cast_member_id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER conversation_cast_off_untombstone AFTER INSERT ON conversation_cast_off FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'conversation_cast_off' AND key = json_array(NEW.conversation_id, NEW.cast_member_id); END;
