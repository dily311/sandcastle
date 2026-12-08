-- 폰 개편 2단계: 수동 폰 ↔ 대화 연결과 넘어가기를 없앤다 (대화방 폰과 호스트 대화방의 자동 연결로 바뀜).
-- 옛 대화 meta의 phoneLink(수동 연결)·phoneHandoff(넘어가기 요약)·phoneSwitchedAt(떠난 시각)을 지운다.
-- 연결돼 있던 폰 대화는 전역 폰 대화로 남는다.
UPDATE conversations
SET meta = json_remove(meta, '$.phoneLink', '$.phoneHandoff', '$.phoneSwitchedAt')
WHERE meta IS NOT NULL AND json_valid(meta)
  AND (json_type(meta, '$.phoneLink') IS NOT NULL
    OR json_type(meta, '$.phoneHandoff') IS NOT NULL
    OR json_type(meta, '$.phoneSwitchedAt') IS NOT NULL);
