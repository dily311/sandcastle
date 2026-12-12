-- 폰 연락처를 넓힘: 폰 주인과 연락처가 각각 페르소나 또는 캐릭터일 수 있음
-- (캐릭터의 폰: 주인 = 캐릭터, 연락처 = 다른 캐릭터나 내 페르소나)
-- 종류가 둘이라 외래 키 대신 트리거로 지워진 쪽을 정리한다
CREATE TABLE IF NOT EXISTS phone_links (
  owner_kind   TEXT NOT NULL CHECK (owner_kind IN ('persona', 'character')),
  owner_id     TEXT NOT NULL,
  contact_kind TEXT NOT NULL CHECK (contact_kind IN ('persona', 'character')),
  contact_id   TEXT NOT NULL,
  status       TEXT NOT NULL DEFAULT '',
  sort_order   INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL,
  updated_at INTEGER NOT NULL DEFAULT 0,
  proactive INTEGER NOT NULL DEFAULT 0,
  last_proactive_at INTEGER,
  PRIMARY KEY (owner_kind, owner_id, contact_kind, contact_id)
);


CREATE TRIGGER IF NOT EXISTS phone_links_character_deleted AFTER DELETE ON characters
BEGIN
  DELETE FROM phone_links
   WHERE (owner_kind = 'character' AND owner_id = OLD.id) OR (contact_kind = 'character' AND contact_id = OLD.id);
END;

CREATE TRIGGER IF NOT EXISTS phone_links_persona_deleted AFTER DELETE ON personas
BEGIN
  DELETE FROM phone_links
   WHERE (owner_kind = 'persona' AND owner_id = OLD.id) OR (contact_kind = 'persona' AND contact_id = OLD.id);
END;

-- 대화방 폰에 더한 다른 캐릭터. 호스트 대화방의 캐릭터는 늘 들어 있으므로 따로 적지 않는다.
-- 대화방 출연진은 cast_members에 있다. 트리거 대신 FK CASCADE로 지워져야 휴지통이 되살릴 수 있다.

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

-- 폰 스케줄·호감도·선톡 (5-A-2, ADR-036)
-- 스케줄은 캐릭터마다 하나 (그 캐릭터의 하루 일과). 칸 JSON: [{days:[0..6], start:"HH:MM", end:"HH:MM", activity, busy:0~100, sleep}]
CREATE TABLE IF NOT EXISTS phone_schedules (
  -- 캐릭터 id 또는 'cast:<출연진 id>' (그래서 FK 대신 아래 지우기 트리거)
  character_id TEXT PRIMARY KEY,
  slots_json   TEXT NOT NULL DEFAULT '[]',
  updated_at   INTEGER NOT NULL DEFAULT 0,
  override_json TEXT,
  prev_slots_json TEXT
);

-- 약속 (5-O-6-2, ADR-041 ⑥): 캐릭터 × 페르소나. 사용자가 적거나(source 'user') AI가 대화 중 태그로 적음('ai', 5-O-6-3).
-- 다가오는 약속은 스케줄 기능이 켜졌을 때 대화 프롬프트에 들어간다
CREATE TABLE IF NOT EXISTS appointments (
  id              TEXT PRIMARY KEY,
  -- 캐릭터 id 또는 'cast:<출연진 id>'
  character_id    TEXT NOT NULL,
  persona_id      TEXT NOT NULL DEFAULT '',
  -- 약속 시각 (ms)
  at              INTEGER NOT NULL,
  title           TEXT NOT NULL,
  -- planned / done / cancelled
  status          TEXT NOT NULL DEFAULT 'planned',
  source          TEXT NOT NULL DEFAULT 'user',
  -- 약속을 정한 대화 (있으면)
  conversation_id TEXT,
  created_at      INTEGER NOT NULL,
  updated_at      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_appointments_pair ON appointments (character_id, persona_id, at);

-- 캐릭터·출연진을 지우면 스케줄·약속도 지운다
CREATE TRIGGER characters_cleanup_schedules AFTER DELETE ON characters FOR EACH ROW BEGIN
  DELETE FROM phone_schedules WHERE character_id = OLD.id;
  DELETE FROM appointments WHERE character_id = OLD.id;
END;

CREATE TRIGGER cast_members_cleanup_schedules AFTER DELETE ON cast_members FOR EACH ROW BEGIN
  DELETE FROM phone_schedules WHERE character_id = 'cast:' || OLD.id;
  DELETE FROM appointments WHERE character_id = 'cast:' || OLD.id;
END;
