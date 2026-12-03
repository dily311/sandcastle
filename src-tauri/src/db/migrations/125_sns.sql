-- 폰 SNS 앱 (5-M-2-1, ADR-040): 게시물·댓글. 앱(app)·폰 주인(owner)별.
-- 올린 사람: 캐릭터·페르소나(author_id) 또는 AI가 만든 곁다리 계정(author_kind = 'extra', author_id 없음 — 이름·핸들만)
CREATE TABLE IF NOT EXISTS sns_posts (
  id           TEXT PRIMARY KEY,
  app          TEXT NOT NULL,
  owner_kind   TEXT NOT NULL,
  owner_id     TEXT NOT NULL,
  author_kind  TEXT NOT NULL,
  author_id    TEXT,
  author_name  TEXT NOT NULL,
  handle       TEXT NOT NULL DEFAULT '',
  caption      TEXT NOT NULL DEFAULT '',
  -- 그림 설명 (AI가 쓴 영어 프롬프트). 그림이 없으면 글 카드로 보임
  image_prompt TEXT NOT NULL DEFAULT '',
  image_path   TEXT,
  location     TEXT NOT NULL DEFAULT '',
  likes        INTEGER NOT NULL DEFAULT 0,
  liked        INTEGER NOT NULL DEFAULT 0,
  meta         TEXT,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_sns_posts_owner ON sns_posts (app, owner_kind, owner_id, created_at DESC);

CREATE TABLE IF NOT EXISTS sns_comments (
  id          TEXT PRIMARY KEY,
  post_id     TEXT NOT NULL REFERENCES sns_posts(id) ON DELETE CASCADE,
  author_kind TEXT NOT NULL,
  author_id   TEXT,
  author_name TEXT NOT NULL,
  text        TEXT NOT NULL,
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_sns_comments_post ON sns_comments (post_id, created_at);
