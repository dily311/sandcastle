-- 0021: Phase 3.5 — 3-Layer Memory Branch CoW Isolation & Short-Term Note Witness Isolation
-- Pure ADD COLUMN + new auxiliary table (never rebuilds existing tables under PRAGMA foreign_keys = ON).

-- 1. character_beliefs status column (active | stale)
ALTER TABLE character_beliefs
    ADD COLUMN status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale'));

-- 2. Lineage identifiers for episodes, arcs, and arc_blocks (enables CoW shadowing by logical lineage)
ALTER TABLE episodes ADD COLUMN lineage_id TEXT;
UPDATE episodes SET lineage_id = id WHERE lineage_id IS NULL;
CREATE UNIQUE INDEX episodes_story_lineage ON episodes(story_id, lineage_id);
CREATE TRIGGER episodes_lineage_id_required BEFORE INSERT ON episodes WHEN new.lineage_id IS NULL
BEGIN SELECT RAISE(ABORT, 'lineage_id required'); END;

ALTER TABLE arcs ADD COLUMN lineage_id TEXT;
UPDATE arcs SET lineage_id = id WHERE lineage_id IS NULL;
CREATE UNIQUE INDEX arcs_story_lineage ON arcs(story_id, lineage_id);
CREATE TRIGGER arcs_lineage_id_required BEFORE INSERT ON arcs WHEN new.lineage_id IS NULL
BEGIN SELECT RAISE(ABORT, 'lineage_id required'); END;

ALTER TABLE arc_blocks ADD COLUMN lineage_id TEXT;
UPDATE arc_blocks SET lineage_id = id WHERE lineage_id IS NULL;
CREATE UNIQUE INDEX arc_blocks_story_lineage ON arc_blocks(story_id, lineage_id);
CREATE TRIGGER arc_blocks_lineage_id_required BEFORE INSERT ON arc_blocks WHEN new.lineage_id IS NULL
BEGIN SELECT RAISE(ABORT, 'lineage_id required'); END;

-- 3. Short-term note witness isolation table + backfill from originating event audience
CREATE TABLE short_term_note_witnesses (
    note_id TEXT NOT NULL REFERENCES short_term_notes(id) ON DELETE CASCADE,
    person_id TEXT NOT NULL REFERENCES person(id),
    PRIMARY KEY (note_id, person_id)
) WITHOUT ROWID;
CREATE INDEX short_term_note_witnesses_person ON short_term_note_witnesses(person_id, note_id);

INSERT OR IGNORE INTO short_term_note_witnesses(note_id, person_id)
SELECT n.id, ea.person
FROM short_term_notes n
JOIN event_audience ea ON ea.story = n.story_id AND ea.seq = n.origin_seq
WHERE n.origin_seq IS NOT NULL;
