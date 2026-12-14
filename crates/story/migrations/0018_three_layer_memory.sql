-- Phase 2-A: 3분할 기억 체계 (단기기억 + 월드 트래커 + 캐릭터 메모리 트래커)

-- 1. 단기기억 (Working Memory): 의도·목표·규칙·전환점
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
    origin_seq INTEGER,
    scope_chapter_seq INTEGER,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (story_id, kind, note_key)
);
CREATE INDEX short_term_notes_story ON short_term_notes(story_id, status, kind);

-- 2A. 월드 트래커 — 공유 에피소드 (Tier 1)
CREATE TABLE episodes (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    start_seq INTEGER NOT NULL CHECK (start_seq > 0),
    end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq),
    story_date TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    quotes_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(quotes_json)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    source_hash TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX episodes_story ON episodes(story_id, end_seq);

CREATE TABLE episode_witnesses (
    episode_id TEXT NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (episode_id, person_id)
) WITHOUT ROWID;
CREATE INDEX episode_witnesses_person ON episode_witnesses(person_id, episode_id);

-- 2B. 월드 트래커 — 객관적 세계 사실 (진행 사건·장소·아이템·약속)
CREATE TABLE world_facts (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    kind TEXT NOT NULL CHECK (kind IN ('event', 'place', 'item', 'promise')),
    fact_key TEXT NOT NULL CHECK (length(trim(fact_key)) > 0),
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'ongoing' CHECK (status IN ('ongoing', 'done', 'cancelled', 'stale')),
    detail TEXT NOT NULL DEFAULT '',
    origin_seq INTEGER,
    story_date TEXT NOT NULL DEFAULT '',
    volatile INTEGER NOT NULL DEFAULT 0 CHECK (volatile IN (0, 1)),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (story_id, kind, fact_key)
);
CREATE INDEX world_facts_story ON world_facts(story_id, status, kind);

CREATE TABLE world_fact_witnesses (
    fact_id TEXT NOT NULL REFERENCES world_facts(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (fact_id, person_id)
) WITHOUT ROWID;
CREATE INDEX world_fact_witnesses_person ON world_fact_witnesses(person_id, fact_id);

-- 3A. 캐릭터 트래커 — 인물별 신념·오해·전해 들음·비밀 사유
CREATE TABLE character_beliefs (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    owner_id TEXT NOT NULL REFERENCES person(id),
    topic_key TEXT NOT NULL CHECK (length(trim(topic_key)) > 0),
    value TEXT NOT NULL,
    detail TEXT NOT NULL DEFAULT '',
    source_kind TEXT NOT NULL DEFAULT 'witnessed' CHECK (source_kind IN ('witnessed', 'heard', 'inferred', 'user')),
    origin_fact_id TEXT REFERENCES world_facts(id) ON DELETE SET NULL,
    origin_seq INTEGER,
    is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (story_id, owner_id, topic_key)
);
CREATE INDEX character_beliefs_owner ON character_beliefs(story_id, owner_id);

-- 3B. 캐릭터 트래커 — 인물별 주관적 기억·감정·긴장(일기/인상)
CREATE TABLE character_memories (
    id TEXT PRIMARY KEY NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    owner_id TEXT NOT NULL REFERENCES person(id),
    topic_key TEXT NOT NULL CHECK (length(trim(topic_key)) > 0),
    summary TEXT NOT NULL,
    emotion TEXT NOT NULL DEFAULT '',
    tension TEXT NOT NULL DEFAULT '',
    origin_seq INTEGER,
    story_date TEXT NOT NULL DEFAULT '',
    is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)),
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'resolved', 'stale')),
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)),
    suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)),
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (story_id, owner_id, topic_key)
);
CREATE INDEX character_memories_owner ON character_memories(story_id, owner_id, status);

-- 연쇄 무효화 의존성 추적 (Phase 2-A & 2-B 공통)
CREATE TABLE memory_sources (
    memory_kind TEXT NOT NULL CHECK (memory_kind IN ('episode', 'world_fact', 'character_belief', 'character_memory', 'arc_block')),
    memory_id TEXT NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    event_seq INTEGER NOT NULL,
    PRIMARY KEY (memory_kind, memory_id, story_id, event_seq)
) WITHOUT ROWID;
CREATE INDEX memory_sources_event ON memory_sources(story_id, event_seq);
