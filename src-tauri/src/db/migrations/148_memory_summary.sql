-- 고급 기억 방식의 조각 요약 (plans/memory-merge-plan.md P2, ADR-042 확장)
--
-- - 조각 하나 = 행 하나. `msg_ids`(JSON 배열)는 이 조각이 덮은 메시지 id이며, 프롬프트에서 원문을 뺄 때 이 집합만 쓴다
--   (seq 범위로 빼지 않는다: 동기화로 끼어든 메시지·숨김을 푼 메시지는 덮이지 않았으므로 원문으로 남는다).
-- - `rollup`: 이 조각을 처리한 시점의 "최근 조각 몇 개를 뺀 앞쪽 줄거리". 조각마다 두므로 뒤쪽이 무효가 돼도 앞 조각의 롤업은 맞다.
-- - `stale = 1`: 덮은 메시지가 편집·삭제·숨김됨. 이 조각부터 뒤는 원문 제외에 쓰지 않는다.
-- - 기억 그래프 테이블과 같이 백업에는 들어가고 동기화는 하지 않는다 (change_tracking::UNSYNCED_TABLES).
CREATE TABLE IF NOT EXISTS memory_summaries (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
  conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  from_seq INTEGER NOT NULL CHECK (from_seq >= 0),
  to_seq INTEGER NOT NULL CHECK (to_seq >= from_seq),
  msg_ids TEXT NOT NULL DEFAULT '[]',
  text TEXT NOT NULL,
  rollup TEXT NOT NULL DEFAULT '',
  tokens INTEGER NOT NULL DEFAULT 0,
  edited_by_user INTEGER NOT NULL DEFAULT 0 CHECK (edited_by_user IN (0, 1)),
  prev_rollup TEXT,
  stale INTEGER NOT NULL DEFAULT 0 CHECK (stale IN (0, 1)),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_memory_summaries_conv
  ON memory_summaries (conversation_id, from_seq);
