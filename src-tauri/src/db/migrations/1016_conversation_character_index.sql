-- Q7 UI 반응 시간: 캐릭터 목록이 캐릭터마다 대화 수를 세고(get_all_characters), 대화 목록 검색이 캐릭터로 거른다.
-- 이 색인이 없으면 캐릭터 1000·대화 2000에서 캐릭터 목록이 약 200ms 걸렸다.
CREATE INDEX IF NOT EXISTS idx_conversations_character ON conversations(character_id);
