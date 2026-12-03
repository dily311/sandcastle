-- 캐릭터 페이지 다중 프로필 이미지 목록 (5-Q-2): JSON 문자열 배열
ALTER TABLE characters ADD COLUMN profile_images TEXT NOT NULL DEFAULT '[]';
