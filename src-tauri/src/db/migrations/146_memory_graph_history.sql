-- 구조화 기억 그래프 Step 4 (5-P-4, ADR-042):
-- 변경 이력(4컬럼 시간축 + timeline_epoch + rolled_back + baseline_backfill),
-- 다중 출처 Tombstone, 크로스-DB Outbox 테이블 추가.
-- 145_memory_graph.sql(이미 커밋됨)은 수정하지 않고 신규 마이그레이션으로 확장한다.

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

-- Step 1~3에서 이미 생성된 기존 memory_nodes를 현재 rev 기준 스냅샷 1건으로 자동 백필
-- (과거 rev 0..N-1 개별 이력을 소급 복원하는 것이 아니라, Step 4 시작 시점의 기준 스냅샷을 확보해
--  memory_nodes.rev == MAX(memory_node_revisions.rev) 불변식을 유지한다)
INSERT OR IGNORE INTO memory_node_revisions (
  id, node_id, rev, event_kind, actor,
  source_scope, source_container_id, timeline_epoch, rolled_back, source_seq,
  before_json, after_json, reason, created_at, updated_at
)
SELECT
  'backfill-' || n.id || '-' || n.rev,
  n.id,
  n.rev,
  'baseline_backfill',
  'system',
  n.origin_scope,
  CASE n.origin_scope
    WHEN 'game' THEN COALESCE(n.game_session_id, '')
    WHEN 'phone.sns' THEN ''
    ELSE COALESCE(n.conversation_id, '')
  END,
  COALESCE(
    (SELECT c.timeline_epoch FROM memory_extract_cursors c
     WHERE c.scope = n.origin_scope
       AND c.owner_key = CASE n.origin_scope
         WHEN 'game' THEN COALESCE(n.game_session_id, '')
         ELSE COALESCE(n.conversation_id, '')
       END
     LIMIT 1),
    0
  ),
  0,
  CASE
    WHEN n.origin_scope = 'phone.sns' THEN NULL
    ELSE COALESCE(n.created_source_seq, 0)
  END,
  NULL,
  json_object(
    'id', n.id,
    'characterId', n.character_id,
    'personaId', n.persona_id,
    'conversationId', n.conversation_id,
    'gameSessionId', n.game_session_id,
    'originScope', n.origin_scope,
    'frame', n.frame,
    'dedupeKey', n.dedupe_key,
    'lifecycle', n.lifecycle,
    'supersededBy', n.superseded_by,
    'promotion', n.promotion,
    'nodeType', n.node_type,
    'content', n.content,
    'keywordsJson', n.keywords_json,
    'createdSourceSeq', n.created_source_seq,
    'importance', n.importance,
    'confidenceLevel', n.confidence_level,
    'confidence', n.confidence,
    'validFromReal', n.valid_from_real,
    'validUntilReal', n.valid_until_real,
    'validFromStory', n.valid_from_story,
    'validUntilStory', n.valid_until_story,
    'expiresAtReal', n.expires_at_real,
    'decay', n.decay,
    'pinned', n.pinned,
    'locked', n.locked,
    'origin', n.origin,
    'rev', n.rev,
    'prevContent', n.prev_content
  ),
  'step4_baseline_backfill',
  n.updated_at,
  n.updated_at
FROM memory_nodes n;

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

-- 기존 활성 tombstone에 연결된 출처도 백필
INSERT OR IGNORE INTO memory_tombstone_sources (
  id, tombstone_id, source_kind, container_id, source_id, source_seq, content_hash, created_at, updated_at
)
SELECT
  'backfill-ts-' || t.id || '-' || s.id,
  t.id,
  s.source_kind,
  s.container_id,
  s.source_id,
  s.source_seq,
  s.content_hash,
  t.created_at,
  t.updated_at
FROM memory_tombstones t
JOIN memory_node_sources s ON s.node_id = t.node_id;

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
