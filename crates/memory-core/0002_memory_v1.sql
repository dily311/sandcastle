CREATE TABLE short_term_notes (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    kind TEXT NOT NULL CHECK (kind IN ('intent', 'goal', 'rule', 'turn')),
    note_key TEXT NOT NULL CHECK (length(trim(note_key)) > 0),
    body TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'done', 'expired')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    origin_seq INTEGER NOT NULL CHECK (origin_seq >= 0),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    scope_chapter_seq INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (story_id, kind, note_key, created_rev)
);
CREATE INDEX idx_short_term_notes_revision ON short_term_notes(story_id, created_rev DESC);

CREATE TABLE short_term_note_witnesses (
    note_id TEXT NOT NULL REFERENCES short_term_notes(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (note_id, person_id)
) WITHOUT ROWID;

CREATE TABLE episodes (
    id TEXT PRIMARY KEY NOT NULL,
    lineage_id TEXT NOT NULL CHECK (length(trim(lineage_id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    start_seq INTEGER NOT NULL CHECK (start_seq > 0),
    end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    story_date TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    quotes_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(quotes_json)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    source_hash TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (story_id, lineage_id, created_rev)
);
CREATE INDEX idx_episodes_revision ON episodes(story_id, created_rev DESC);

CREATE TABLE episode_witnesses (
    episode_id TEXT NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (episode_id, person_id)
) WITHOUT ROWID;

CREATE TABLE world_facts (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    kind TEXT NOT NULL CHECK (kind IN ('event', 'place', 'item', 'promise')),
    fact_key TEXT NOT NULL CHECK (length(trim(fact_key)) > 0),
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ongoing' CHECK (status IN ('ongoing', 'done', 'cancelled', 'stale')),
    detail TEXT NOT NULL DEFAULT '',
    origin_seq INTEGER NOT NULL CHECK (origin_seq >= 0),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    story_date TEXT NOT NULL DEFAULT '',
    volatile INTEGER NOT NULL DEFAULT 0 CHECK (volatile IN (0, 1)),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (story_id, kind, fact_key, created_rev)
);
CREATE INDEX idx_world_facts_revision ON world_facts(story_id, created_rev DESC);

CREATE TABLE world_fact_witnesses (
    fact_id TEXT NOT NULL REFERENCES world_facts(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (fact_id, person_id)
) WITHOUT ROWID;

CREATE TABLE character_beliefs (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    owner_id TEXT NOT NULL REFERENCES person(id),
    topic_key TEXT NOT NULL CHECK (length(trim(topic_key)) > 0),
    value TEXT NOT NULL,
    detail TEXT NOT NULL DEFAULT '',
    source_kind TEXT NOT NULL DEFAULT 'witnessed' CHECK (source_kind IN ('witnessed', 'heard', 'inferred', 'user')),
    origin_fact_id TEXT REFERENCES world_facts(id) ON DELETE SET NULL,
    origin_seq INTEGER NOT NULL CHECK (origin_seq >= 0),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    updated_at INTEGER NOT NULL,
    UNIQUE (story_id, owner_id, topic_key, created_rev)
);
CREATE INDEX idx_character_beliefs_revision ON character_beliefs(story_id, created_rev DESC);

CREATE TABLE character_memories (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    owner_id TEXT NOT NULL REFERENCES person(id),
    topic_key TEXT NOT NULL CHECK (length(trim(topic_key)) > 0),
    summary TEXT NOT NULL,
    emotion TEXT NOT NULL DEFAULT '',
    tension TEXT NOT NULL DEFAULT '',
    origin_seq INTEGER NOT NULL CHECK (origin_seq >= 0),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    story_date TEXT NOT NULL DEFAULT '',
    is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'resolved', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (story_id, owner_id, topic_key, created_rev)
);
CREATE INDEX idx_character_memories_revision ON character_memories(story_id, created_rev DESC);

CREATE TABLE arcs (
    id TEXT PRIMARY KEY NOT NULL,
    lineage_id TEXT NOT NULL CHECK (length(trim(lineage_id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    tier INTEGER NOT NULL CHECK (tier IN (2, 3)),
    start_seq INTEGER NOT NULL CHECK (start_seq > 0),
    end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    start_date TEXT NOT NULL,
    end_date TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (story_id, lineage_id, created_rev)
);
CREATE INDEX idx_arcs_revision ON arcs(story_id, created_rev DESC);

-- A metadata-only version shares the original arc's block dependencies.
-- memory_sources tracks event-backed kinds only, so retain this physical link separately.
CREATE TABLE arc_version_sources (
    arc_id TEXT PRIMARY KEY NOT NULL REFERENCES arcs(id),
    source_arc_id TEXT NOT NULL REFERENCES arcs(id)
) WITHOUT ROWID;

CREATE TABLE arc_blocks (
    id TEXT PRIMARY KEY NOT NULL,
    lineage_id TEXT NOT NULL CHECK (length(trim(lineage_id)) > 0),
    arc_id TEXT NOT NULL REFERENCES arcs(id) ON DELETE CASCADE,
    arc_lineage_id TEXT NOT NULL CHECK (length(trim(arc_lineage_id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    start_seq INTEGER NOT NULL CHECK (start_seq > 0),
    end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq),
    witness_key TEXT NOT NULL CHECK (length(trim(witness_key)) > 0),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    summary TEXT NOT NULL,
    quotes_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(quotes_json)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    source_hash TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (story_id, arc_lineage_id, witness_key, created_rev),
    UNIQUE (story_id, lineage_id, created_rev)
);
CREATE INDEX idx_arc_blocks_revision ON arc_blocks(story_id, created_rev DESC);

CREATE TABLE arc_block_witnesses (
    block_id TEXT NOT NULL REFERENCES arc_blocks(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (block_id, person_id)
) WITHOUT ROWID;

CREATE TABLE memory_sources (
    memory_kind TEXT NOT NULL CHECK (memory_kind IN ('episode', 'world_fact', 'character_belief', 'character_memory', 'arc_block')),
    memory_id TEXT NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    event_seq INTEGER NOT NULL,
    PRIMARY KEY (memory_kind, memory_id, story_id, event_seq)
) WITHOUT ROWID;

CREATE TABLE memory_edges (
    parent_kind TEXT NOT NULL CHECK (parent_kind IN ('episode', 'arc_block')),
    parent_lineage_id TEXT NOT NULL,
    child_kind TEXT NOT NULL CHECK (child_kind IN ('arc_block')),
    child_lineage_id TEXT NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    PRIMARY KEY (parent_kind, parent_lineage_id, child_kind, child_lineage_id, story_id)
) WITHOUT ROWID;

CREATE TABLE memory_invalidations (
    memory_kind TEXT NOT NULL CHECK (memory_kind IN ('short_term_note', 'episode', 'world_fact', 'character_belief', 'character_memory', 'arc', 'arc_block')),
    memory_id TEXT NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    source_event_seq INTEGER NOT NULL CHECK (source_event_seq > 0),
    PRIMARY KEY (memory_kind, memory_id, story_id, created_rev)
) WITHOUT ROWID;
CREATE INDEX idx_memory_invalidations_revision ON memory_invalidations(story_id, created_rev DESC);

CREATE INDEX idx_sources_seq ON memory_sources(story_id, event_seq);

-- Keep physical version identity separate from the logical key used for ranking.
CREATE VIEW memory_versions(memory_kind,id,story_id,anchor,created_rev,key1,key2,status,pinned,suppressed,user_override,lineage_id,arc_id) AS
SELECT 'short_term_note',id,story_id,origin_seq,created_rev,kind,note_key,
       status,pinned,suppressed,user_override,NULL,NULL FROM short_term_notes
UNION ALL
SELECT 'world_fact',id,story_id,origin_seq,created_rev,kind,fact_key,
       status,pinned,suppressed,user_override,NULL,NULL FROM world_facts
UNION ALL
SELECT 'character_belief',id,story_id,origin_seq,created_rev,owner_id,topic_key,
       status,pinned,suppressed,user_override,NULL,NULL FROM character_beliefs
UNION ALL
SELECT 'character_memory',id,story_id,origin_seq,created_rev,owner_id,topic_key,
       status,pinned,suppressed,user_override,NULL,NULL FROM character_memories
UNION ALL
SELECT 'episode',id,story_id,end_seq,created_rev,lineage_id,NULL,
       status,pinned,suppressed,user_override,lineage_id,NULL FROM episodes
UNION ALL
SELECT 'arc_block',id,story_id,end_seq,created_rev,lineage_id,NULL,
       status,pinned,suppressed,user_override,lineage_id,arc_id FROM arc_blocks
UNION ALL
SELECT 'arc',id,story_id,end_seq,created_rev,lineage_id,NULL,
       status,pinned,suppressed,user_override,lineage_id,NULL FROM arcs;
