-- 폰 개편 1단계: 대화방 소속 폰 (host_conversation_id) · 대화방 폰 연락처 · 커스텀 연락처
--
-- - conversations.host_conversation_id: 일반 대화방에 딸린 폰 대화면 그 대화방 id, 전역 폰 대화면 NULL.
--   호스트를 지우면 소속 폰 대화도 같이 지워진다 (FK CASCADE → 휴지통 스냅샷·동기화가 그대로 따라간다).
-- - phone_custom_contacts: 캐릭터 카드가 아닌 연락처 (이름·설명·프사). host_conversation_id가 있으면 그 대화방 소속,
--   NULL이면 전역 폰 주인(owner_kind, owner_id) 소속.
-- - chat_phone_contacts: 대화방 폰에 더한 다른 캐릭터. 호스트 대화방의 캐릭터는 늘 들어 있으므로 따로 적지 않는다.
--   커스텀 연락처는 자기 표에 host_conversation_id가 있으므로 여기 적지 않는다.
--   트리거 대신 FK CASCADE로 지워져야 휴지통이 되살릴 수 있다.

ALTER TABLE conversations ADD COLUMN host_conversation_id TEXT REFERENCES conversations(id) ON DELETE CASCADE;
CREATE INDEX IF NOT EXISTS idx_conversations_host ON conversations(host_conversation_id);

-- c.* 를 새 열까지 다시 펼치도록 뷰를 다시 만든다
DROP VIEW IF EXISTS v_conversations_with_count;
CREATE VIEW v_conversations_with_count AS
SELECT c.*, COUNT(m.id) AS message_count, MAX(m.created_at) AS last_message_at
FROM conversations c
LEFT JOIN messages m ON c.id = m.conversation_id
GROUP BY c.id;

CREATE TABLE IF NOT EXISTS phone_custom_contacts (
  id                   TEXT PRIMARY KEY,
  host_conversation_id TEXT REFERENCES conversations(id) ON DELETE CASCADE,
  owner_kind           TEXT NOT NULL DEFAULT 'persona' CHECK (owner_kind IN ('persona', 'character')),
  owner_id             TEXT NOT NULL DEFAULT '',
  name                 TEXT NOT NULL,
  description          TEXT NOT NULL DEFAULT '',
  avatar               TEXT,
  avatar_fit           TEXT,
  color                TEXT,
  status               TEXT NOT NULL DEFAULT '',
  sort_order           INTEGER NOT NULL DEFAULT 0,
  created_at           INTEGER NOT NULL,
  updated_at           INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_phone_custom_contacts_host ON phone_custom_contacts(host_conversation_id);
CREATE INDEX IF NOT EXISTS idx_phone_custom_contacts_owner ON phone_custom_contacts(owner_kind, owner_id);

CREATE TABLE IF NOT EXISTS chat_phone_contacts (
  host_conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  character_id         TEXT NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
  status               TEXT NOT NULL DEFAULT '',
  sort_order           INTEGER NOT NULL DEFAULT 0,
  created_at           INTEGER NOT NULL,
  updated_at           INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (host_conversation_id, character_id)
);
CREATE INDEX IF NOT EXISTS idx_chat_phone_contacts_character ON chat_phone_contacts(character_id);

-- 변경 추적 (920 규칙)
CREATE TRIGGER phone_custom_contacts_touch_insert AFTER INSERT ON phone_custom_contacts FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE phone_custom_contacts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER phone_custom_contacts_touch_update AFTER UPDATE ON phone_custom_contacts FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE phone_custom_contacts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER chat_phone_contacts_touch_insert AFTER INSERT ON chat_phone_contacts FOR EACH ROW WHEN NEW.updated_at IS NULL OR NEW.updated_at = 0 BEGIN UPDATE chat_phone_contacts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;
CREATE TRIGGER chat_phone_contacts_touch_update AFTER UPDATE ON chat_phone_contacts FOR EACH ROW WHEN NEW.updated_at IS OLD.updated_at BEGIN UPDATE chat_phone_contacts SET updated_at = CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER) WHERE rowid = NEW.rowid; END;

-- 지운 기록 (921 규칙)
CREATE TRIGGER phone_custom_contacts_tombstone AFTER DELETE ON phone_custom_contacts FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('phone_custom_contacts', json_array(OLD.id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER phone_custom_contacts_untombstone AFTER INSERT ON phone_custom_contacts FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'phone_custom_contacts' AND key = json_array(NEW.id); END;
CREATE TRIGGER chat_phone_contacts_tombstone AFTER DELETE ON chat_phone_contacts FOR EACH ROW BEGIN INSERT OR REPLACE INTO sync_tombstones (tbl, key, deleted_at) VALUES ('chat_phone_contacts', json_array(OLD.host_conversation_id, OLD.character_id), CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)); END;
CREATE TRIGGER chat_phone_contacts_untombstone AFTER INSERT ON chat_phone_contacts FOR EACH ROW BEGIN DELETE FROM sync_tombstones WHERE tbl = 'chat_phone_contacts' AND key = json_array(NEW.host_conversation_id, NEW.character_id); END;
