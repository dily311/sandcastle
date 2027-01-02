CREATE TABLE memory_provenance_seal (
    memory_kind           TEXT NOT NULL,
    memory_id             TEXT NOT NULL,
    owner_story_id        TEXT NOT NULL,
    channel               TEXT NOT NULL,
    max_source_seq        INTEGER NOT NULL,
    expected_source_count INTEGER NOT NULL,
    expected_dep_count    INTEGER NOT NULL,
    deps_digest           TEXT NOT NULL,
    reasoning_digest      TEXT NOT NULL,
    cards_policy_digest   TEXT NOT NULL,
    system_prompt_clean   INTEGER NOT NULL CHECK(system_prompt_clean IN (0, 1)),
    sanitized_input_clean INTEGER NOT NULL CHECK(sanitized_input_clean IN (0, 1)),
    source_scope_clean    INTEGER NOT NULL CHECK(source_scope_clean IN (0, 1)),
    PRIMARY KEY (memory_kind, memory_id)
);
CREATE INDEX idx_memory_provenance_seal_story ON memory_provenance_seal(owner_story_id);

CREATE TABLE memory_provenance_deps (
    child_kind            TEXT NOT NULL,
    child_id              TEXT NOT NULL,
    parent_kind           TEXT NOT NULL,
    parent_id             TEXT NOT NULL,
    owner_story_id        TEXT NOT NULL,
    PRIMARY KEY (child_kind, child_id, parent_kind, parent_id)
);
CREATE INDEX idx_memory_provenance_deps_story ON memory_provenance_deps(owner_story_id);
