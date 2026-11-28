-- 5-F-2-2 (ADR-023 추가): 다인봇 등장인물 그림. 로어북 '캐릭터' 항목마다 감정 이름별 그림 (빈 감정 = 기본 그림).
-- 파일은 characters/cast/<책 id>/<항목 id>/ (동기화·백업이 이미 도는 폴더). 항목을 지우면 같이 지워진다
CREATE TABLE IF NOT EXISTS worldinfo_entry_images (
  id          TEXT PRIMARY KEY,
  entry_id    TEXT NOT NULL REFERENCES worldinfo_entries(id) ON DELETE CASCADE,
  emotion     TEXT NOT NULL DEFAULT '',
  file_path   TEXT NOT NULL,
  thumb_path  TEXT,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  INTEGER NOT NULL DEFAULT 0,
  updated_at  INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_worldinfo_entry_images_emotion ON worldinfo_entry_images(entry_id, emotion COLLATE NOCASE);
