-- M48-3: 다인봇 켜기 스위치를 없앤다. 켜진 출연진이 있으면 다인봇 (2026-12-09 사용자 결정: 출연진을 더한 것이 켜기에 동의한 것).
-- 대화방에서 끄려면 출연진을 하나씩 끈다 (`conversation_cast_off`).
ALTER TABLE characters DROP COLUMN multi_char_enabled;
ALTER TABLE conversations DROP COLUMN multi_char_enabled;
-- M48-4: 출연진 별칭 (JSON 배열). 에셋 키가 다른 말(영어 이름 등)로 적혀 있어도 그 사람의 그림으로 잡는다
ALTER TABLE cast_members ADD COLUMN aliases TEXT NOT NULL DEFAULT '[]';
