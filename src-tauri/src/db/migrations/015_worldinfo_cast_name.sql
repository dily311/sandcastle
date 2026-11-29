-- 5-F-2-6 (ADR-023 추가): 다인봇 등장인물의 대사 이름. AI에게 알리고 말머리(`이름|감정:`)에 쓰는 이름.
-- 비우면 제목 → 첫 키워드 (전과 같음)
ALTER TABLE worldinfo_entries ADD COLUMN cast_name TEXT NOT NULL DEFAULT '';
