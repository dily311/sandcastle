-- M46 4단계: 대화방 폰의 커스텀 연락처를 출연진으로 합친다.
-- 대화방 폰 연락처 = 호스트 캐릭터 + 더한 캐릭터(chat_phone_contacts) + 대화방 출연진(캐릭터 출연진 중 여기서 끈 것 빼고 + 대화방 출연진).
-- 전역 폰 커스텀 연락처(host_conversation_id IS NULL)는 화면에서 쓰지 않았으므로 버린다 (앱 배포 전).

-- 대화방 소속 커스텀 연락처 → 대화방 출연진 (id 그대로: 폰 대화 meta·SNS 글쓴이가 계속 가리키게)
INSERT OR IGNORE INTO cast_members (id, conversation_id, name, description, avatar, avatar_fit, color, status, sort_order, created_at)
SELECT id, host_conversation_id, name, description, avatar, avatar_fit, color, status,
       sort_order + COALESCE((SELECT MAX(m.sort_order) + 1 FROM cast_members m WHERE m.conversation_id = p.host_conversation_id), 0),
       created_at
FROM phone_custom_contacts p
WHERE host_conversation_id IS NOT NULL;

-- 폰 대화의 상대 종류와 SNS 글쓴이 종류 이름을 바꾼다
UPDATE conversations SET meta = json_set(meta, '$.phone.contact.kind', 'cast')
WHERE json_valid(meta) AND json_extract(meta, '$.phone.contact.kind') = 'custom';
UPDATE sns_posts SET author_kind = 'cast' WHERE author_kind = 'custom';
UPDATE sns_comments SET author_kind = 'cast' WHERE author_kind = 'custom';

DROP TABLE IF EXISTS phone_custom_contacts;
DELETE FROM sync_tombstones WHERE tbl = 'phone_custom_contacts';
