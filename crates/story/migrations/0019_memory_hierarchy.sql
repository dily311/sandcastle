-- Phase 2-B: 장기기억 계층 압축 (Tier 2 아크 · Tier 3 연대기) 및 연쇄 무효화 의존성

CREATE TABLE arcs (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    tier INTEGER NOT NULL CHECK (tier IN (2, 3)),
    start_seq INTEGER NOT NULL CHECK (start_seq > 0),
    end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq),
    start_date TEXT NOT NULL,
    end_date TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX arcs_story_tier ON arcs(story_id, tier, end_seq);

-- 하나의 아크/연대기 안에서 공개 범위(목격자 집합)가 다른 요약 블록을 물리적으로 분리
CREATE TABLE arc_blocks (
    id TEXT PRIMARY KEY NOT NULL,
    arc_id TEXT NOT NULL REFERENCES arcs(id) ON DELETE CASCADE,
    story_id TEXT NOT NULL REFERENCES story(id),
    witness_key TEXT NOT NULL CHECK (length(trim(witness_key)) > 0),
    summary TEXT NOT NULL,
    quotes_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(quotes_json)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    source_hash TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (arc_id, witness_key)
);
CREATE INDEX arc_blocks_story ON arc_blocks(story_id, status);

CREATE TABLE arc_block_witnesses (
    block_id TEXT NOT NULL REFERENCES arc_blocks(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (block_id, person_id)
) WITHOUT ROWID;
CREATE INDEX arc_block_witnesses_person ON arc_block_witnesses(person_id, block_id);

-- 계층 요약 간 의존성 그래프: Tier 1(episode) -> Tier 2(arc_block) -> Tier 3(arc_block)
CREATE TABLE memory_edges (
    parent_kind TEXT NOT NULL CHECK (parent_kind IN ('episode', 'arc_block')),
    parent_id TEXT NOT NULL,
    child_kind TEXT NOT NULL CHECK (child_kind IN ('arc_block')),
    child_id TEXT NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    PRIMARY KEY (parent_kind, parent_id, child_kind, child_id)
) WITHOUT ROWID;
CREATE INDEX memory_edges_parent ON memory_edges(parent_kind, parent_id);
CREATE INDEX memory_edges_child ON memory_edges(child_kind, child_id);
