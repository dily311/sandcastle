-- 대화 요약 (CLAUDE.md 3-D, ADR-016). 메모리 확장(코어 플러그인 summary)이 만드는 "지난 줄거리"로, 사용자의 메모와는 따로다.
-- 사용자가 고친 글이 들어 있으므로 백업에는 들어가지만, 자동 요약이 쓰는 행이 동기화 충돌을 만들지 않게 동기화하지 않는다(change_tracking::UNSYNCED_TABLES) — 기기마다 따로 요약한다.
-- 대화를 지우면 같이 지워지고 휴지통 스냅샷(자식 행)에 들어가 되살릴 때 돌아온다.
CREATE TABLE IF NOT EXISTS conversation_summaries (
  conversation_id TEXT PRIMARY KEY NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
  text TEXT NOT NULL DEFAULT '',
  -- 요약에 반영된 마지막 보이는 메시지 id와 개수 (id 위치로 다시 계산해 지움·분기에도 스스로 맞춘다)
  covered_until_id TEXT,
  covered_count INTEGER NOT NULL DEFAULT 0,
  -- 쓸 때마다 올라가는 판. 자동 요약은 시작할 때의 판을 기억했다가 같을 때만 저장한다 (그사이 사용자가 고쳤으면 버림)
  rev INTEGER NOT NULL DEFAULT 0,
  edited_by_user INTEGER NOT NULL DEFAULT 0,
  -- 한 단계 전 글 ("되돌리기")
  prev_text TEXT,
  tokens INTEGER NOT NULL DEFAULT 0,
  -- {at, reason, visibleCount}: 자동 요약이 실패했으면 메시지가 더 쌓이기 전에는 다시 시도하지 않는다
  failure_json TEXT,
  updated_at INTEGER NOT NULL DEFAULT 0
);

-- 구조화 기억 그래프 코어 저장소 (5-P-1, ADR-042).
-- 110_game_init.sql(game_player_sessions) 뒤에 실행되도록 145번(코어 플러그인 1xx 대역)으로 배치한다.
-- 1차는 백업(.scbackup)에 포함하되 동기화 제외(change_tracking::UNSYNCED_TABLES).
-- 모든 테이블에 updated_at을 포함해 2차 동기화 승격 시 스키마 변경 없이 트리거만 추가할 수 있게 한다.
-- SQLite CHECK는 NULL(UNKNOWN)을 통과시키므로 CHECK 대상 필수 컬럼은 모두 NOT NULL로 강제한다.

CREATE TABLE IF NOT EXISTS memory_nodes (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),

  -- 소유권 축 & 삭제 정책 FK 분리
  character_id TEXT NOT NULL REFERENCES characters(id) ON DELETE CASCADE CHECK (length(trim(character_id)) > 0),
  -- FK 없음: 페르소나 휴지통 이동/삭제 시 기억 보존 + persona_id 불일치로 자동 격리, 복원 시 자동 복귀
  persona_id TEXT NOT NULL DEFAULT '',
  -- chat/phone.msg 전용 (대화 휴지통 스냅샷·복원·영구 삭제 자동 연동)
  conversation_id TEXT REFERENCES conversations(id) ON DELETE CASCADE,
  -- game 전용 (게임 세션 휴지통 스냅샷·복원·영구 삭제 자동 연동)
  game_session_id TEXT REFERENCES game_player_sessions(id) ON DELETE CASCADE,

  origin_scope TEXT NOT NULL CHECK (origin_scope IN ('chat', 'phone.msg', 'phone.sns', 'game')),
  frame TEXT NOT NULL DEFAULT 'story' CHECK (frame IN ('story', 'real')),
  -- 스코프 내 멱등 upsert 키 (예: "quest:{id}", "rel:{npcId}", "flag:{name}")
  dedupe_key TEXT CHECK (dedupe_key IS NULL OR length(trim(dedupe_key)) > 0),

  -- 상태 머신 (NodeLifecycle / PromotionState)
  lifecycle TEXT NOT NULL DEFAULT 'active' CHECK (lifecycle IN ('active', 'superseded', 'tombstoned')),
  -- 존재하지 않는 노드 참조는 커밋 시 차단하되, 대화/캐릭터 일괄 CASCADE 삭제와 휴지통 복원 트랜잭션은 안전하게 통과
  superseded_by TEXT REFERENCES memory_nodes(id) ON DELETE NO ACTION DEFERRABLE INITIALLY DEFERRED,
  promotion TEXT NOT NULL DEFAULT 'local' CHECK (promotion IN ('local', 'candidate', 'shared', 'demoted')),
  source_stale INTEGER NOT NULL DEFAULT 0 CHECK (source_stale IN (0, 1)),

  -- 내용 & 근거
  node_type TEXT NOT NULL CHECK (node_type IN ('fact', 'event', 'relationship', 'preference', 'promise', 'summary')),
  content TEXT NOT NULL CHECK (length(trim(content)) > 0),
  keywords_json TEXT NOT NULL DEFAULT '[]',
  created_source_seq INTEGER CHECK (created_source_seq IS NULL OR created_source_seq >= 0),

  -- 중요도 & 보정된 신뢰도
  importance REAL NOT NULL DEFAULT 0.5 CHECK (importance >= 0.0 AND importance <= 1.0),
  confidence_level TEXT NOT NULL DEFAULT 'explicit' CHECK (confidence_level IN ('user', 'explicit', 'implied', 'inferred')),
  confidence REAL NOT NULL DEFAULT 0.85 CHECK (confidence >= 0.0 AND confidence <= 1.0),
  reinforce_count INTEGER NOT NULL DEFAULT 0 CHECK (reinforce_count >= 0),

  -- 시계 분리(실제 vs 이야기) & 회상 감쇠/만료
  valid_from_real INTEGER,
  valid_until_real INTEGER,
  valid_from_story TEXT,
  valid_until_story TEXT,
  expires_at_real INTEGER,
  decay REAL NOT NULL DEFAULT 0.0 CHECK (decay >= 0.0),

  -- 사용자 통제 & 의미적 버전(CAS, reinforce·통계·좌표는 rev를 올리지 않음)
  pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
  locked INTEGER NOT NULL DEFAULT 0 CHECK (locked IN (0, 1)),
  origin TEXT NOT NULL DEFAULT 'auto' CHECK (origin IN ('auto', 'user')),
  rev INTEGER NOT NULL DEFAULT 0 CHECK (rev >= 0),
  prev_content TEXT,

  -- 회상 통계, 캔버스 월드 좌표, 분기 원본 추적
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL DEFAULT 0,
  last_recalled_at INTEGER,
  recall_count INTEGER NOT NULL DEFAULT 0 CHECK (recall_count >= 0),
  canvas_x REAL,
  canvas_y REAL,
  origin_node_id TEXT,
  subject_type TEXT NOT NULL DEFAULT 'unknown'
    CHECK (subject_type IN ('person', 'event', 'item', 'place', 'group', 'concept', 'unknown')),

  -- 컨테이너 FK 일치성 (교차 오염 방지)
  CHECK (
    (origin_scope IN ('chat', 'phone.msg') AND conversation_id IS NOT NULL AND length(trim(conversation_id)) > 0 AND game_session_id IS NULL) OR
    (origin_scope = 'game'                 AND game_session_id IS NOT NULL AND length(trim(game_session_id)) > 0 AND conversation_id IS NULL) OR
    (origin_scope = 'phone.sns'            AND conversation_id IS NULL AND game_session_id IS NULL)
  ),
  -- 자기 대체 금지 & lifecycle ↔ superseded_by 일관성 (NULL 3-valued logic 명시 분기)
  CHECK (superseded_by IS NULL OR superseded_by != id),
  CHECK (
    (lifecycle = 'superseded' AND superseded_by IS NOT NULL) OR
    (lifecycle = 'active'     AND superseded_by IS NULL) OR
    (lifecycle = 'tombstoned')
  )
);

CREATE INDEX IF NOT EXISTS idx_memory_nodes_owner
  ON memory_nodes (character_id, persona_id, lifecycle, promotion);
CREATE INDEX IF NOT EXISTS idx_memory_nodes_conv
  ON memory_nodes (conversation_id, lifecycle)
  WHERE conversation_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_memory_nodes_game
  ON memory_nodes (game_session_id, lifecycle)
  WHERE game_session_id IS NOT NULL;
-- 스코프 포함 dedupe_key 활성 유일성 (character_id·persona_id는 NOT NULL이므로 NULL 우회 불가)
CREATE UNIQUE INDEX IF NOT EXISTS idx_memory_nodes_dedupe_active
  ON memory_nodes (
    character_id,
    persona_id,
    origin_scope,
    COALESCE(conversation_id, ''),
    COALESCE(game_session_id, ''),
    dedupe_key
  )
  WHERE dedupe_key IS NOT NULL AND lifecycle = 'active';

CREATE TABLE IF NOT EXISTS memory_edges (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
  from_id TEXT NOT NULL REFERENCES memory_nodes(id) ON DELETE CASCADE,
  to_id TEXT NOT NULL REFERENCES memory_nodes(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('related', 'cause', 'contradicts', 'updates', 'user_linked')),
  weight REAL NOT NULL DEFAULT 0.5 CHECK (weight >= 0.0 AND weight <= 1.0),
  origin TEXT NOT NULL DEFAULT 'auto' CHECK (origin IN ('auto', 'user')),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL DEFAULT 0,
  CHECK (from_id != to_id),
  UNIQUE (from_id, to_id, kind)
);

CREATE INDEX IF NOT EXISTS idx_memory_edges_from ON memory_edges (from_id);
CREATE INDEX IF NOT EXISTS idx_memory_edges_to ON memory_edges (to_id);

-- 다형 원본 참조 (게임모드 session_id + seq 포함, 종류별 미사용 컬럼 고정 + 자연 키 부분 UNIQUE)
CREATE TABLE IF NOT EXISTS memory_node_sources (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
  node_id TEXT NOT NULL REFERENCES memory_nodes(id) ON DELETE CASCADE,
  source_kind TEXT NOT NULL CHECK (source_kind IN ('message', 'sns_post', 'sns_comment', 'game_journal')),
  container_id TEXT NOT NULL DEFAULT '',
  source_id TEXT NOT NULL DEFAULT '',
  source_seq INTEGER,
  content_hash TEXT NOT NULL CHECK (length(trim(content_hash)) > 0),
  meta_json TEXT NOT NULL DEFAULT '{}',
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL DEFAULT 0,
  CHECK (
    (source_kind = 'message'      AND length(container_id) > 0 AND length(source_id) > 0 AND source_seq IS NOT NULL AND source_seq >= 0) OR
    (source_kind = 'sns_post'     AND container_id = ''        AND length(source_id) > 0 AND source_seq IS NULL) OR
    (source_kind = 'sns_comment'  AND length(container_id) > 0 AND length(source_id) > 0 AND source_seq IS NULL) OR
    (source_kind = 'game_journal' AND length(container_id) > 0 AND source_id = ''        AND source_seq IS NOT NULL AND source_seq >= 0)
  )
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_mns_uniq_message
  ON memory_node_sources (node_id, container_id, source_id)
  WHERE source_kind = 'message';
CREATE UNIQUE INDEX IF NOT EXISTS idx_mns_uniq_sns_post
  ON memory_node_sources (node_id, source_id)
  WHERE source_kind = 'sns_post';
CREATE UNIQUE INDEX IF NOT EXISTS idx_mns_uniq_sns_comment
  ON memory_node_sources (node_id, container_id, source_id)
  WHERE source_kind = 'sns_comment';
CREATE UNIQUE INDEX IF NOT EXISTS idx_mns_uniq_game_journal
  ON memory_node_sources (node_id, container_id, source_seq)
  WHERE source_kind = 'game_journal';

CREATE INDEX IF NOT EXISTS idx_mns_lookup
  ON memory_node_sources (source_kind, container_id, source_id);
CREATE INDEX IF NOT EXISTS idx_mns_seq
  ON memory_node_sources (source_kind, container_id, source_seq)
  WHERE source_seq IS NOT NULL;

-- 잠긴 노드 변경 제안 (target_rev CAS 검증)
CREATE TABLE IF NOT EXISTS memory_proposals (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
  target_node_id TEXT NOT NULL REFERENCES memory_nodes(id) ON DELETE CASCADE,
  target_rev INTEGER NOT NULL CHECK (target_rev >= 0),
  kind TEXT NOT NULL CHECK (kind IN ('updates', 'contradicts')),
  proposed_content TEXT NOT NULL CHECK (length(trim(proposed_content)) > 0),
  proposed_keywords_json TEXT NOT NULL DEFAULT '[]',
  confidence_level TEXT NOT NULL CHECK (confidence_level IN ('explicit', 'implied', 'inferred')),
  source_refs_json TEXT NOT NULL DEFAULT '[]',
  status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'rejected', 'stale')),
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL DEFAULT 0,
  proposed_subject_type TEXT
    CHECK (
        proposed_subject_type IS NULL
        OR proposed_subject_type IN ('person', 'event', 'item', 'place', 'group', 'concept', 'unknown')
    )
);

CREATE INDEX IF NOT EXISTS idx_memory_proposals_target
  ON memory_proposals (target_node_id, status);

-- 삭제 스냅샷(직전 상태 보존 복원) + 재추출 차단
-- tombstoned 노드는 자동 GC하지 않고 영구 보존한다(캐릭터·대화·게임 세션 영구 삭제 시에만 ON DELETE CASCADE).
CREATE TABLE IF NOT EXISTS memory_tombstones (
  id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
  node_id TEXT NOT NULL REFERENCES memory_nodes(id) ON DELETE CASCADE,
  character_id TEXT NOT NULL CHECK (length(trim(character_id)) > 0),
  persona_id TEXT NOT NULL DEFAULT '',
  dedupe_key TEXT CHECK (dedupe_key IS NULL OR length(trim(dedupe_key)) > 0),
  prev_lifecycle TEXT NOT NULL CHECK (prev_lifecycle IN ('active', 'superseded')),
  prev_superseded_by TEXT,
  prev_valid_until_real INTEGER,
  prev_valid_until_story TEXT,
  prev_rev INTEGER NOT NULL CHECK (prev_rev >= 0),
  content_hash TEXT NOT NULL CHECK (length(trim(content_hash)) > 0),
  content_preview TEXT NOT NULL,
  reason TEXT NOT NULL CHECK (reason IN ('user_delete', 'source_deleted_auto', 'game_rollback')),
  active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1)),
  restored_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL DEFAULT 0,
  CHECK (
    (prev_lifecycle = 'superseded' AND prev_superseded_by IS NOT NULL) OR
    (prev_lifecycle = 'active'     AND prev_superseded_by IS NULL)
  ),
  CHECK (
    (active = 1 AND restored_at IS NULL) OR
    (active = 0 AND restored_at IS NOT NULL)
  )
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_memory_tombstones_active_node
  ON memory_tombstones (node_id)
  WHERE active = 1;
CREATE INDEX IF NOT EXISTS idx_memory_tombstones_dedupe
  ON memory_tombstones (character_id, persona_id, dedupe_key, reason)
  WHERE active = 1 AND dedupe_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_memory_tombstones_hash
  ON memory_tombstones (character_id, persona_id, content_hash)
  WHERE active = 1;

-- 추출 커서 (timeline_epoch는 Step 1~3에서 0 고정 예약, Step 4에서 꼬리 삭제·세이브 롤백 세대 추적에 사용)
CREATE TABLE IF NOT EXISTS memory_extract_cursors (
  scope TEXT NOT NULL CHECK (scope IN ('chat', 'phone.msg', 'phone.sns', 'game')),
  owner_key TEXT NOT NULL CHECK (length(trim(owner_key)) > 0),
  timeline_epoch INTEGER NOT NULL DEFAULT 0 CHECK (timeline_epoch >= 0),
  last_extracted_seq INTEGER NOT NULL DEFAULT 0 CHECK (last_extracted_seq >= 0),
  last_extracted_id TEXT,
  last_extracted_at INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (scope, owner_key)
);

CREATE INDEX IF NOT EXISTS idx_memory_nodes_subject_type
    ON memory_nodes (character_id, subject_type, lifecycle);

-- 구조화 기억 그래프 Step 4 (5-P-4, ADR-042):
-- 변경 이력(4컬럼 시간축 + timeline_epoch + rolled_back + baseline_backfill),
-- 다중 출처 Tombstone, 크로스-DB Outbox 테이블 추가.

-- 1) 기억 노드 변경 이력 (memory_nodes.rev == MAX(memory_node_revisions.rev) 불변식 유지)
CREATE TABLE IF NOT EXISTS memory_node_revisions (
  id                  TEXT PRIMARY KEY,
  node_id             TEXT NOT NULL REFERENCES memory_nodes(id) ON DELETE CASCADE,
  rev                 INTEGER NOT NULL CHECK(rev >= 0),
  event_kind          TEXT NOT NULL CHECK(event_kind IN (
                        'created','edited','superseded','tombstoned','restored',
                        'promoted','demoted','reverted','cloned_for_branch','baseline_backfill'
                      )),
  actor               TEXT NOT NULL CHECK(actor IN ('user','auto','system')),
  source_scope        TEXT NOT NULL CHECK(source_scope IN ('chat','phone.msg','phone.sns','game')),
  source_container_id TEXT NOT NULL,
  timeline_epoch      INTEGER NOT NULL DEFAULT 0 CHECK(timeline_epoch >= 0),
  rolled_back         INTEGER NOT NULL DEFAULT 0 CHECK(rolled_back IN (0,1)),
  source_seq          INTEGER CHECK(source_seq IS NULL OR source_seq >= 0),
  before_json         TEXT,
  after_json          TEXT NOT NULL,
  reason              TEXT,
  created_at          INTEGER NOT NULL,
  updated_at          INTEGER NOT NULL,
  CHECK (
    (source_scope IN ('chat','phone.msg','game') AND length(source_container_id) > 0 AND source_seq IS NOT NULL)
    OR (source_scope = 'phone.sns' AND source_seq IS NULL)
  ),
  UNIQUE (node_id, rev)
);

CREATE INDEX IF NOT EXISTS idx_memory_rev_node
  ON memory_node_revisions (node_id, rev);

CREATE INDEX IF NOT EXISTS idx_memory_rev_branch
  ON memory_node_revisions (source_scope, source_container_id, rolled_back, timeline_epoch, source_seq, rev);


-- 2) 다중 출처 Tombstone (삭제 시 해당 노드의 모든 memory_node_sources를 복사 보존 — memory_node_sources와 동일한 제약)
CREATE TABLE IF NOT EXISTS memory_tombstone_sources (
  id            TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
  tombstone_id  TEXT NOT NULL REFERENCES memory_tombstones(id) ON DELETE CASCADE,
  source_kind   TEXT NOT NULL CHECK (source_kind IN ('message', 'sns_post', 'sns_comment', 'game_journal')),
  container_id  TEXT NOT NULL DEFAULT '',
  source_id     TEXT NOT NULL DEFAULT '',
  source_seq    INTEGER,
  content_hash  TEXT NOT NULL CHECK (length(trim(content_hash)) > 0),
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL DEFAULT 0,
  CHECK (
    (source_kind = 'message'      AND length(container_id) > 0 AND length(source_id) > 0 AND source_seq IS NOT NULL AND source_seq >= 0) OR
    (source_kind = 'sns_post'     AND container_id = ''        AND length(source_id) > 0 AND source_seq IS NULL) OR
    (source_kind = 'sns_comment'  AND length(container_id) > 0 AND length(source_id) > 0 AND source_seq IS NULL) OR
    (source_kind = 'game_journal' AND length(container_id) > 0 AND source_id = ''        AND source_seq IS NOT NULL AND source_seq >= 0)
  )
);

CREATE INDEX IF NOT EXISTS idx_memory_tomb_src_tomb
  ON memory_tombstone_sources (tombstone_id);

CREATE INDEX IF NOT EXISTS idx_memory_tomb_src_lookup
  ON memory_tombstone_sources (source_kind, container_id, source_id);


-- 3) 크로스-DB(app.db -> memory.db) 비동기 동기화 Outbox
CREATE TABLE IF NOT EXISTS memory_vector_outbox (
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  node_id      TEXT NOT NULL,
  op           TEXT NOT NULL CHECK(op IN ('upsert','mark_tombstone','mark_node','delete')),
  content_hash TEXT,
  status       TEXT NOT NULL DEFAULT 'pending' CHECK(status IN ('pending','failed')),
  attempts     INTEGER NOT NULL DEFAULT 0 CHECK(attempts >= 0),
  last_error   TEXT,
  created_at   INTEGER NOT NULL,
  updated_at   INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_memory_outbox_status
  ON memory_vector_outbox (status, id);

CREATE INDEX IF NOT EXISTS idx_memory_outbox_node
  ON memory_vector_outbox (node_id);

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
