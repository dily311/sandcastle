-- 대화방 폰 SNS (폰 개편 후속, 2026-12-08 결정): 대화방마다 따로 피드.
-- host_conversation_id가 있으면 그 대화방 폰의 게시물(주인은 그 대화방의 페르소나), NULL이면 전역 폰 게시물.
-- 대화방을 지우면 그 피드도 같이 지워진다 (FK CASCADE → 휴지통 스냅샷·동기화가 그대로 따라간다)
ALTER TABLE sns_posts ADD COLUMN host_conversation_id TEXT REFERENCES conversations(id) ON DELETE CASCADE;
CREATE INDEX IF NOT EXISTS idx_sns_posts_host ON sns_posts (host_conversation_id, app, created_at DESC);
