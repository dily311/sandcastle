-- 폰 스케줄·호감도·선톡 (5-A-2, ADR-036)
-- 스케줄은 캐릭터마다 하나 (그 캐릭터의 하루 일과). 칸 JSON: [{days:[0..6], start:"HH:MM", end:"HH:MM", activity, busy:0~100, sleep}]
CREATE TABLE IF NOT EXISTS phone_schedules (
  character_id TEXT PRIMARY KEY REFERENCES characters(id) ON DELETE CASCADE,
  slots_json   TEXT NOT NULL DEFAULT '[]',
  updated_at   INTEGER NOT NULL DEFAULT 0
);

-- 호감도·선톡은 연락처(폰 주인 × 연락처)마다
ALTER TABLE phone_links ADD COLUMN affection INTEGER NOT NULL DEFAULT 50;
-- 이 연락처가 먼저 말을 걸 수 있는가 (기본 꺼짐, ADR-036 ①)
ALTER TABLE phone_links ADD COLUMN proactive INTEGER NOT NULL DEFAULT 0;
ALTER TABLE phone_links ADD COLUMN last_proactive_at INTEGER;
