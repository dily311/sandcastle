ALTER TABLE arc_blocks ADD COLUMN title TEXT NOT NULL DEFAULT '';

-- Immutable block membership per physical arc version (covers BOTH newly created and reused blocks!).
CREATE TABLE arc_block_memberships (
    arc_id TEXT NOT NULL REFERENCES arcs(id) ON DELETE CASCADE,
    block_id TEXT NOT NULL REFERENCES arc_blocks(id) ON DELETE CASCADE,
    PRIMARY KEY (arc_id, block_id)
) WITHOUT ROWID;
CREATE INDEX idx_arc_block_memberships_block ON arc_block_memberships(block_id);

-- Backfill any pre-v6 arc_blocks into arc_block_memberships.
INSERT OR IGNORE INTO arc_block_memberships(arc_id, block_id)
SELECT arc_id, id FROM arc_blocks;

-- Version-specific branch/revision-scoped dependency edges (prevents post-fork cross-branch invalidation!).
CREATE TABLE memory_version_edges (
    parent_kind TEXT NOT NULL CHECK (parent_kind IN ('episode', 'arc_block')),
    parent_id TEXT NOT NULL,
    child_kind TEXT NOT NULL CHECK (child_kind IN ('arc_block')),
    child_id TEXT NOT NULL,
    story_id TEXT NOT NULL REFERENCES story(id),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    PRIMARY KEY (parent_kind, parent_id, child_kind, child_id, story_id)
) WITHOUT ROWID;
CREATE INDEX idx_memory_version_edges_parent ON memory_version_edges(parent_kind, parent_id);
CREATE INDEX idx_memory_version_edges_child ON memory_version_edges(child_kind, child_id);

-- Marks rows produced by automated extraction/compression.
-- Any row NOT present here (including ALL pre-v6 legacy rows & all manual IPC upserts) is manual-owned
-- and MUST NEVER be overwritten by automatic extraction or compression!
CREATE TABLE memory_auto_origins (
    memory_kind TEXT NOT NULL CHECK (memory_kind IN (
        'short_term_note', 'episode', 'world_fact', 'character_belief',
        'character_memory', 'arc', 'arc_block'
    )),
    memory_id TEXT NOT NULL CHECK (length(trim(memory_id)) > 0),
    PRIMARY KEY (memory_kind, memory_id)
) WITHOUT ROWID;

-- Complete source event dependencies for extracted short_term_notes (since 0002_memory_v1.sql's memory_sources excludes short_term_note).
CREATE TABLE short_term_note_sources (
    note_id TEXT NOT NULL REFERENCES short_term_notes(id) ON DELETE CASCADE,
    story_id TEXT NOT NULL REFERENCES story(id),
    event_seq INTEGER NOT NULL CHECK (event_seq > 0),
    PRIMARY KEY (note_id, story_id, event_seq)
) WITHOUT ROWID;
CREATE INDEX idx_short_term_note_sources_seq ON short_term_note_sources(story_id, event_seq);

-- Span-level extraction coverage + branch-local invalidation records.
-- Editing/deleting/purging ANY event in an extracted span invalidates the ENTIRE span branch-locally,
-- while preserving independently valid overlapping spans and exact fork boundaries!
CREATE TABLE memory_extraction_spans (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (length(trim(channel)) > 0),
    start_seq INTEGER NOT NULL CHECK (start_seq > 0),
    end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    created_at INTEGER NOT NULL
);
CREATE INDEX idx_memory_extraction_spans_story ON memory_extraction_spans(story_id, channel, end_seq);

CREATE TABLE memory_extraction_span_events (
    span_id TEXT NOT NULL REFERENCES memory_extraction_spans(id) ON DELETE CASCADE,
    event_seq INTEGER NOT NULL CHECK (event_seq > 0),
    PRIMARY KEY (span_id, event_seq)
) WITHOUT ROWID;
CREATE INDEX idx_memory_extraction_span_events_seq ON memory_extraction_span_events(event_seq);

CREATE TABLE memory_extraction_span_invalidations (
    span_id TEXT NOT NULL REFERENCES memory_extraction_spans(id) ON DELETE CASCADE,
    story_id TEXT NOT NULL REFERENCES story(id),
    created_rev INTEGER NOT NULL CHECK (created_rev >= 0),
    source_event_seq INTEGER NOT NULL CHECK (source_event_seq > 0),
    PRIMARY KEY (span_id, story_id, created_rev)
) WITHOUT ROWID;
CREATE INDEX idx_memory_extraction_span_inv_rev ON memory_extraction_span_invalidations(story_id, created_rev DESC);

CREATE TABLE memory_generation_usages (
    story_id TEXT NOT NULL,
    event_seq INTEGER NOT NULL CHECK (event_seq > 0),
    position INTEGER NOT NULL CHECK (position >= 0),
    memory_kind TEXT NOT NULL CHECK (memory_kind IN (
        'short_term_note', 'world_fact', 'character_belief', 'shared_belief',
        'character_memory', 'episode', 'arc_block'
    )),
    memory_id TEXT NOT NULL CHECK (length(trim(memory_id)) > 0),
    label TEXT NOT NULL,
    story_date TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (story_id, event_seq, position),
    FOREIGN KEY (story_id, event_seq) REFERENCES event(story_id, seq)
) WITHOUT ROWID;
CREATE INDEX idx_memory_gen_usages_story_seq ON memory_generation_usages(story_id, event_seq);

CREATE TABLE held_draft_memory_usages (
    draft_id TEXT NOT NULL REFERENCES held_drafts(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    memory_kind TEXT NOT NULL CHECK (memory_kind IN (
        'short_term_note', 'world_fact', 'character_belief', 'shared_belief',
        'character_memory', 'episode', 'arc_block'
    )),
    memory_id TEXT NOT NULL CHECK (length(trim(memory_id)) > 0),
    label TEXT NOT NULL,
    story_date TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (draft_id, position)
) WITHOUT ROWID;

CREATE TABLE memory_extraction_watermarks (
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (length(trim(channel)) > 0),
    last_extracted_seq INTEGER NOT NULL DEFAULT 0 CHECK (last_extracted_seq >= 0),
    last_compressed_seq INTEGER NOT NULL DEFAULT 0 CHECK (last_compressed_seq >= 0),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, channel)
) WITHOUT ROWID;

CREATE TABLE memory_job_receipts (
    task_id TEXT PRIMARY KEY NOT NULL,
    request_id TEXT NOT NULL UNIQUE,
    attempt_id TEXT NOT NULL UNIQUE,
    job_kind TEXT NOT NULL CHECK (job_kind IN ('memory_extract', 'memory_compress')),
    story_id TEXT NOT NULL REFERENCES story(id),
    result_json TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at INTEGER NOT NULL
);
