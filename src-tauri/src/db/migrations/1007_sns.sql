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
  updated_at   INTEGER NOT NULL DEFAULT 0,
  -- 대화방 폰 피드: 있으면 그 대화방 폰의 게시물(주인은 그 대화방의 페르소나), NULL이면 전역 폰 게시물
  host_conversation_id TEXT REFERENCES conversations(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_sns_posts_owner ON sns_posts (app, owner_kind, owner_id, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_sns_posts_host ON sns_posts (host_conversation_id, app, created_at DESC);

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

-- 폰 SNS 기본 프리셋 (5-M-11, ADR-040 추가): 새로고침·답글·반응이 이 프리셋으로 조립된다 (설정 sns.presetId로 바꿀 수 있음).
-- 지시는 {{sns_rules}}(앱 프롬프트 슬롯), 계정은 {{sns_accounts}}, 최근 일·글타래는 사용자 메시지(대화 기록 자리) — 월드인포 키워드도 거기서 찾는다.
-- 응답 몫이 크다: 게시물 여러 개의 JSON, 추론 모델은 생각에 쓴 토큰도 응답 몫에서 빠짐.
INSERT OR IGNORE INTO prompt_presets (id, name, description, preset_type, source_format, config_json, settings_json, created_at, updated_at) VALUES
('sns', 'SNS', 'Phone SNS feed, replies and reactions. Edit freely or duplicate it.', 'chat_completion', 'native', '{}',
 '{"temperature":1,"max_tokens":16000,"context_size":32768,"top_p":0.95,"stream":false}',
 strftime('%s','now') * 1000, strftime('%s','now') * 1000);

INSERT OR IGNORE INTO prompt_blocks (id, preset_id, identifier, block_type, name, role, content, enabled, position, depth, sort_order, triggers_json, created_at, updated_at) VALUES
('sns-main', 'sns', 'main', 'text', 'SNS Rules', 'system', '{{sns_rules}}', 1, 'relative', NULL, 0, '[]', strftime('%s','now') * 1000, strftime('%s','now') * 1000),
('sns-wi', 'sns', 'worldInfoBefore', 'text', 'World Info', 'system', '', 1, 'relative', NULL, 1, '[]', strftime('%s','now') * 1000, strftime('%s','now') * 1000),
('sns-accounts', 'sns', 'sns_accounts', 'text', 'Accounts', 'system', '[Accounts]
{{sns_accounts}}', 1, 'relative', NULL, 2, '[]', strftime('%s','now') * 1000, strftime('%s','now') * 1000),
('sns-history', 'sns', 'chatHistory', 'text', 'Recent Events', 'system', '', 1, 'relative', NULL, 3, '[]', strftime('%s','now') * 1000, strftime('%s','now') * 1000);
