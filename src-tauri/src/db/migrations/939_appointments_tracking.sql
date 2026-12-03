-- 약속(127)의 변경 추적·지운 기록 트리거 (920·921과 같은 모양)
CREATE TRIGGER appointments_touch_insert AFTER INSERT ON appointments FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE appointments SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER appointments_touch_update AFTER UPDATE ON appointments FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE appointments SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER appointments_tombstone AFTER DELETE ON appointments FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('appointments', json_array(OLD.id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER appointments_untombstone AFTER INSERT ON appointments FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'appointments' AND key = json_array(NEW.id); END;
