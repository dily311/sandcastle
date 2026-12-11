-- 줄거리(롤업)를 언제 썼는지 (M90): 롤업에 이미 접힌 조각을 나중에 고치거나 다시 정리하면
-- 마지막 롤업에 예전 글이 남는다 — 이 시각보다 늦게 바뀐 접힌 조각이 있으면 메모리 탭에서 '줄거리만 다시 쓰기'를 권한다
ALTER TABLE memory_summaries ADD COLUMN rollup_at INTEGER NOT NULL DEFAULT 0;
UPDATE memory_summaries SET rollup_at = updated_at;
