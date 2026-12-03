-- 약속 (5-O-6-2, ADR-041 ⑥): 캐릭터 × 페르소나. 사용자가 적거나(source 'user') AI가 대화 중 태그로 적음('ai', 5-O-6-3).
-- 다가오는 약속은 스케줄 기능이 켜졌을 때 대화 프롬프트에 들어간다
CREATE TABLE IF NOT EXISTS appointments (
  id              TEXT PRIMARY KEY,
  character_id    TEXT NOT NULL REFERENCES characters(id) ON DELETE CASCADE,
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
