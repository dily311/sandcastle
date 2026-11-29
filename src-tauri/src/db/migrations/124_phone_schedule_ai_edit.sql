-- AI 일과 고치기 (ADR-038 ⑤, roadmap 5-J-5)
-- override_json: 오늘 잠깐 바꾸기 {activity, busy, sleep, from, until(폰 시계 주 안의 분), setAt(ms)} — 하루가 지나면 쓰지 않음
-- prev_slots_json: AI가 주간 일과를 고치기 전 일과 (되돌리기용, 한 단계)
ALTER TABLE phone_schedules ADD COLUMN override_json TEXT;
ALTER TABLE phone_schedules ADD COLUMN prev_slots_json TEXT;
