-- 다인봇 출연진 스케줄·약속 지원: phone_schedules·appointments의 character_id가
-- 일반 캐릭터 id 또는 'cast:<cast_member_id>' 를 담을 수 있게 FK 제약을 푼다.
-- 기존 ON DELETE CASCADE 동작은 characters·cast_members 삭제 트리거로 유지한다.

-- 1. phone_schedules 재구성
CREATE TABLE phone_schedules_new (
  character_id    TEXT PRIMARY KEY,
  slots_json      TEXT NOT NULL DEFAULT '[]',
  updated_at      INTEGER NOT NULL DEFAULT 0,
  override_json   TEXT,
  prev_slots_json TEXT
);

INSERT INTO phone_schedules_new (character_id, slots_json, updated_at, override_json, prev_slots_json)
SELECT character_id, slots_json, updated_at, override_json, prev_slots_json FROM phone_schedules;

DROP TABLE phone_schedules;
ALTER TABLE phone_schedules_new RENAME TO phone_schedules;

-- 변경 추적 (920 규칙)
CREATE TRIGGER phone_schedules_touch_insert AFTER INSERT ON phone_schedules FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE phone_schedules SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER phone_schedules_touch_update AFTER UPDATE ON phone_schedules FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE phone_schedules SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
-- 지운 기록 (921 규칙)
CREATE TRIGGER phone_schedules_tombstone AFTER DELETE ON phone_schedules FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('phone_schedules', json_array(OLD.character_id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER phone_schedules_untombstone AFTER INSERT ON phone_schedules FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'phone_schedules' AND key = json_array(NEW.character_id); END;

-- 2. appointments 재구성
CREATE TABLE appointments_new (
  id              TEXT PRIMARY KEY,
  character_id    TEXT NOT NULL,
  persona_id      TEXT NOT NULL DEFAULT '',
  at              INTEGER NOT NULL,
  title           TEXT NOT NULL,
  status          TEXT NOT NULL DEFAULT 'planned',
  source          TEXT NOT NULL DEFAULT 'user',
  conversation_id TEXT,
  created_at      INTEGER NOT NULL,
  updated_at      INTEGER NOT NULL DEFAULT 0
);

INSERT INTO appointments_new (id, character_id, persona_id, at, title, status, source, conversation_id, created_at, updated_at)
SELECT id, character_id, persona_id, at, title, status, source, conversation_id, created_at, updated_at FROM appointments;

DROP TABLE appointments;
ALTER TABLE appointments_new RENAME TO appointments;

CREATE INDEX IF NOT EXISTS idx_appointments_pair ON appointments (character_id, persona_id, at);

-- 변경 추적 (920 규칙)
CREATE TRIGGER appointments_touch_insert AFTER INSERT ON appointments FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE appointments SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER appointments_touch_update AFTER UPDATE ON appointments FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE appointments SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
-- 지운 기록 (921 규칙)
CREATE TRIGGER appointments_tombstone AFTER DELETE ON appointments FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('appointments', json_array(OLD.id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER appointments_untombstone AFTER INSERT ON appointments FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'appointments' AND key = json_array(NEW.id); END;

-- 3. 캐릭터·출연진 삭제 시 스케줄·약속 연쇄 정리
CREATE TRIGGER characters_cleanup_schedules AFTER DELETE ON characters FOR EACH ROW BEGIN
  DELETE FROM phone_schedules WHERE character_id = OLD.id;
  DELETE FROM appointments WHERE character_id = OLD.id;
END;

CREATE TRIGGER cast_members_cleanup_schedules AFTER DELETE ON cast_members FOR EACH ROW BEGIN
  DELETE FROM phone_schedules WHERE character_id = 'cast:' || OLD.id;
  DELETE FROM appointments WHERE character_id = 'cast:' || OLD.id;
END;
