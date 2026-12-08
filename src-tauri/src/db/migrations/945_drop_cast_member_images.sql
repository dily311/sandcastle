-- M47-4: 출연진 그림을 캐릭터 에셋(character_images)으로 합친다.
-- 출연진의 그림은 그 대화방 캐릭터의 에셋 중 키가 `이름_감정`·`이름-감정`·`이름`인 것 (service/chat/cast.rs `split_asset_key`).
-- 이미 넣은 출연진 그림은 옮기지 않고 버린다 (앱 배포 전, 2026-12-08 사용자 결정). 남은 파일은 고아 파일 정리가 찾는다.
DROP TABLE IF EXISTS cast_member_images;
DELETE FROM sync_tombstones WHERE tbl = 'cast_member_images';
