-- 2-B-2 동기화 병합 (CLAUDE.md, ADR-011)

-- 합친 적 있는 다른 기기. 시각은 늘 같은 시계끼리만 비교한다:
--   last_bundle_created_at = 마지막으로 합친 그 기기 묶음의 created_at (그 기기 시계) — 그보다 오래된 행·지운 기록은 이미 본 것
--   last_merge_at          = 그때 이 기기의 시각 (이 기기 시계) — 그 뒤에 이 기기에서 고친 행은 "이쪽도 바뀜"
CREATE TABLE IF NOT EXISTS sync_peers (
  device_id TEXT PRIMARY KEY,
  last_bundle_created_at INTEGER NOT NULL,
  last_merge_at INTEGER NOT NULL,
  merges INTEGER NOT NULL DEFAULT 0,
  -- 그 기기가 이 기기의 묶음을 어디까지 합쳤나 (그 기기 묶음의 acks[이 기기], 이 기기 시계).
  -- 모든 기기가 본 지운 기록은 정리할 수 있다
  their_ack INTEGER,
  -- 2-C/2-D 기기가 셋 이상일 때: 그 기기 묶음의 acks(그 기기가 합친 다른 기기 묶음의 시각)를 기억한다.
  -- 받은 행이 이 기기 행의 출처 기기가 이미 본 옛 판이면 충돌이 아니라 건너뛴다 (sync_merge)
  acks TEXT,
  -- 1-F-3-3: 오래 못 본 기기를 사용자가 "제외"하면 지운 기록 정리가 그 기기를 기다리지 않는다. 기기마다 (sync_peers와 같이 동기화 안 함).
  excluded INTEGER NOT NULL DEFAULT 0,
  name TEXT
);

-- 합칠 때 둘 다 남긴 것 (2-E 화면에서 고른다)
--   edit   같은 행을 양쪽에서 고침: 이 기기 것을 두고 받은 행을 remote_row에
--   unique 다른 UNIQUE 규칙에 걸려 넣지 못한 받은 행
--   orphan 이 기기에 없는 항목을 가리켜 넣지 못한 받은 행
--   branch 같은 대화에 양쪽이 이어 씀: 받은 메시지를 분기 대화로 (remote_row = {branchId, fromSeq})
CREATE TABLE IF NOT EXISTS sync_conflicts (
  id TEXT PRIMARY KEY,
  kind TEXT NOT NULL,
  tbl TEXT NOT NULL,
  key TEXT NOT NULL,
  local_row TEXT,
  remote_row TEXT,
  device_id TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  resolved_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_sync_conflicts_open ON sync_conflicts(resolved_at, created_at);

-- 2-C 폴더 동기화 (CLAUDE.md, ADR-011)

-- 동기화 실행 기록 (설정 > 동기화의 기록). 작업·시도 기록(generation_tasks)과 따로, 숫자 요약을 남긴다
CREATE TABLE IF NOT EXISTS sync_runs (
  id TEXT PRIMARY KEY,
  target TEXT NOT NULL,            -- 'folder' (나중에 'drive')
  run_by TEXT NOT NULL,            -- user / auto
  started_at INTEGER NOT NULL,
  finished_at INTEGER,
  ok INTEGER NOT NULL DEFAULT 0,
  error TEXT,
  summary TEXT                     -- SyncRunReport JSON
);
CREATE INDEX IF NOT EXISTS idx_sync_runs_started ON sync_runs(started_at);

-- 받은 행이 어느 기기의 어느 판이었나 (기기가 셋 이상일 때). 이 기기가 그 뒤로 안 고쳤고(updated_at = merged_at),
-- 다른 기기의 묶음이 그 판을 봤다고 하면(acks) 그 기기의 고침을 충돌이 아니라 새 판으로 받는다
CREATE TABLE IF NOT EXISTS sync_row_origin (
  tbl TEXT NOT NULL,
  key TEXT NOT NULL,
  device_id TEXT NOT NULL,
  remote_at INTEGER NOT NULL,      -- 그 기기 시계의 updated_at
  merged_at INTEGER NOT NULL,      -- 이 기기가 받아 쓴 시각 (= 이 기기 행의 updated_at)
  PRIMARY KEY (tbl, key)
) WITHOUT ROWID;

-- 2-D 점검에서 찾음: 받은 메시지를 분기 대화로 옮길 때 새 id를 준 것을 기억한다 (받은 id → 이 기기 id).
-- 같은 메시지가 다른 기기를 거쳐 다시 와도 분기를 또 만들지 않고, 그 메시지를 가리키는 책갈피 등도 같은 새 id로 (sync_merge)
CREATE TABLE IF NOT EXISTS sync_id_map (
  tbl TEXT NOT NULL,
  remote_id TEXT NOT NULL,
  local_id TEXT NOT NULL,
  PRIMARY KEY (tbl, remote_id)
) WITHOUT ROWID;
