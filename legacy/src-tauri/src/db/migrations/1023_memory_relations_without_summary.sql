-- 요약이 없는 대화에서 직접 만든 관계도 스냅샷을 요약 조각과 분리해 보관한다.
CREATE TABLE IF NOT EXISTS memory_relations_without_summary (
  conversation_id TEXT PRIMARY KEY NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  from_seq INTEGER NOT NULL CHECK (from_seq >= 0),
  to_seq INTEGER NOT NULL CHECK (to_seq >= from_seq),
  relations TEXT NOT NULL,
  created_at INTEGER NOT NULL
);
