-- 5-A-2: 폰 스케줄의 변경 추적(920과 같은 규칙)과 지운 기록(921과 같은 규칙)
CREATE TRIGGER IF NOT EXISTS phone_schedules_touch_insert AFTER INSERT ON phone_schedules FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE phone_schedules SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER IF NOT EXISTS phone_schedules_touch_update AFTER UPDATE ON phone_schedules FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE phone_schedules SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER IF NOT EXISTS phone_schedules_tombstone AFTER DELETE ON phone_schedules FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('phone_schedules', json_array(OLD.character_id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER IF NOT EXISTS phone_schedules_untombstone AFTER INSERT ON phone_schedules FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'phone_schedules' AND key = json_array(NEW.character_id); END;

-- 쓰이지 않던 선톡 설정 표 (ADR-036 ⑪): 선톡은 phone_links.proactive로. 920·921의 트리거가 이 표를 가리켜 그 뒤에서 지운다
DROP TABLE IF EXISTS proactive_settings;
DELETE FROM sync_tombstones WHERE tbl = 'proactive_settings';
