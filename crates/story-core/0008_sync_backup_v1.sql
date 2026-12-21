-- Monotonic generation counter incremented atomically on every 'replace' restore.
ALTER TABLE story_meta ADD COLUMN restore_generation INTEGER NOT NULL DEFAULT 1 CHECK (restore_generation >= 1);

-- Persisted conflict-source dependency for seq=1 sibling conflict roots so topological sort
-- ALWAYS orders original root stories strictly before sibling conflict roots.
ALTER TABLE story ADD COLUMN conflict_source_story_id TEXT REFERENCES story(id);

-- Durable request-id relocation ledger so ensure_user_event deduplication survives suffix relocation.
CREATE TABLE sync_request_routes (
    original_story_id TEXT NOT NULL REFERENCES story(id),
    request_uid TEXT NOT NULL CHECK (length(trim(request_uid)) > 0),
    current_story_id TEXT NOT NULL REFERENCES story(id),
    current_seq INTEGER NOT NULL CHECK (current_seq > 0),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (original_story_id, request_uid)
) WITHOUT ROWID;

-- Normalize any pre-v8 legacy purged events so all purged tombstones satisfy canonical scrubbed form.
UPDATE event
SET body = '', meta_json = '{}', actor_name = NULL, place = NULL, deleted = 1
WHERE purged = 1;

-- Backfill BOTH physical AND historically inherited participants into story_cast on EVERY story (solves P0 #1).
INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at)
SELECT id, persona_id, created_at FROM story WHERE persona_id IS NOT NULL
UNION
SELECT story_id, actor_id, real_at_ms FROM event WHERE actor_id IS NOT NULL
UNION
SELECT story_id, person_id, 0 FROM event_audience;

WITH RECURSIVE anc(child_id, anc_id, upto_seq) AS (
    SELECT id, parent_id, fork_seq FROM story WHERE parent_id IS NOT NULL AND purged = 0
    UNION ALL
    SELECT a.child_id, s.parent_id, min(a.upto_seq, s.fork_seq)
    FROM anc a JOIN story s ON s.id = a.anc_id WHERE s.parent_id IS NOT NULL
)
INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at)
SELECT a.child_id, s.persona_id, s.created_at
FROM anc a JOIN story s ON s.id = a.anc_id WHERE s.persona_id IS NOT NULL
UNION
SELECT a.child_id, e.actor_id, e.real_at_ms
FROM anc a JOIN event e ON e.story_id = a.anc_id AND e.seq <= a.upto_seq WHERE e.actor_id IS NOT NULL
UNION
SELECT a.child_id, ea.person_id, 0
FROM anc a JOIN event_audience ea ON ea.story_id = a.anc_id AND ea.seq <= a.upto_seq;

CREATE TABLE sync_device_config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    device_id TEXT NOT NULL CHECK (length(trim(device_id)) > 0),
    config_generation INTEGER NOT NULL DEFAULT 1 CHECK (config_generation >= 1),
    target_kind TEXT NOT NULL DEFAULT 'none' CHECK (target_kind IN ('none', 'folder', 'google_drive')),
    folder_path TEXT,
    drive_client_id TEXT,
    drive_account_hint TEXT,
    -- Bare UUIDv4 references ONLY (required by PlatformSecretStore::token Uuid::parse_str).
    passphrase_secret_ref TEXT,
    drive_token_secret_ref TEXT,
    last_sync_at_ms INTEGER,
    last_sync_status TEXT NOT NULL DEFAULT 'idle' CHECK (last_sync_status IN ('idle', 'ok', 'conflict_forked', 'failed')),
    last_sync_error TEXT,
    updated_at INTEGER NOT NULL,
    CHECK (target_kind != 'folder' OR (folder_path IS NOT NULL AND length(trim(folder_path)) > 0))
);

-- Per-target pinned key generation, active metadata version tag, reserved & confirmed publisher counters, and bundle version evidence (solves P0 #9).
CREATE TABLE sync_target_state (
    target_key TEXT PRIMARY KEY NOT NULL CHECK (length(trim(target_key)) > 0),
    key_generation_id TEXT NOT NULL CHECK (length(trim(key_generation_id)) > 0),
    active_meta_version_tag TEXT NOT NULL CHECK (length(trim(active_meta_version_tag)) > 0),
    kdf_salt_b64 TEXT NOT NULL CHECK (length(trim(kdf_salt_b64)) > 0),
    key_fingerprint TEXT NOT NULL CHECK (length(key_fingerprint) = 16 AND key_fingerprint NOT GLOB '*[^0-9a-f]*'),
    local_bundle_generation INTEGER NOT NULL DEFAULT 0 CHECK (local_bundle_generation >= 0),
    confirmed_published_generation INTEGER NOT NULL DEFAULT 0 CHECK (confirmed_published_generation >= 0 AND confirmed_published_generation <= local_bundle_generation),
    last_pushed_logical_digest TEXT CHECK (last_pushed_logical_digest IS NULL OR (length(last_pushed_logical_digest) = 64 AND last_pushed_logical_digest NOT GLOB '*[^0-9a-f]*')),
    last_pushed_bundle_version_tag TEXT,
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

-- Branch-specific content-addressed causal ancestry for every physical event version (unbounded locally).
CREATE TABLE event_version_ancestry (
    story_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    version_hash TEXT NOT NULL CHECK (length(version_hash) = 64 AND version_hash NOT GLOB '*[^0-9a-f]*'),
    parent_hash TEXT CHECK (parent_hash IS NULL OR (length(parent_hash) = 64 AND parent_hash NOT GLOB '*[^0-9a-f]*')),
    rev INTEGER NOT NULL CHECK (rev >= 1),
    device_id TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, seq, version_hash),
    FOREIGN KEY (story_id, seq) REFERENCES event(story_id, seq) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE INDEX idx_event_version_ancestry_rev ON event_version_ancestry(story_id, seq, rev DESC);

-- Persisted entity provenance & relationship tombstones for total-order convergent entity merge.
-- Composite entity_id keys:
--   person/library_item/story/story_era_settings/proactive_policy/story_library_links/character_routine/read_annotation -> primary id
--   story_cast     -> story_id || char(0) || person_id
--   story_lorebook -> story_id || char(0) || lorebook_id
--   story_thread   -> story_id || char(0) || channel
--   legacy_thread  -> story_id || char(0) || channel
CREATE TABLE sync_entity_provenance (
    entity_kind TEXT NOT NULL CHECK (entity_kind IN (
        'person', 'library_item', 'story', 'story_cast', 'story_era_settings', 'proactive_policy',
        'story_library_links', 'story_lorebook', 'story_thread', 'legacy_thread', 'character_routine', 'read_annotation'
    )),
    entity_id TEXT NOT NULL CHECK (length(trim(entity_id)) > 0),
    provenance_device_id TEXT NOT NULL CHECK (length(trim(provenance_device_id)) > 0),
    updated_at INTEGER NOT NULL,
    payload_sha256 TEXT NOT NULL CHECK (length(payload_sha256) = 64 AND payload_sha256 NOT GLOB '*[^0-9a-f]*'),
    deleted_at INTEGER,
    PRIMARY KEY (entity_kind, entity_id)
) WITHOUT ROWID;

-- Active branch routing ledger for multi-round continuation (retired when remote converges).
CREATE TABLE sync_branch_routes (
    remote_device_id TEXT NOT NULL CHECK (length(trim(remote_device_id)) > 0),
    source_story_id TEXT NOT NULL CHECK (length(trim(source_story_id)) > 0),
    divergence_seq INTEGER NOT NULL CHECK (divergence_seq > 0),
    divergence_uid TEXT NOT NULL CHECK (length(trim(divergence_uid)) > 0),
    local_story_id TEXT NOT NULL REFERENCES story(id),
    created_at INTEGER NOT NULL,
    PRIMARY KEY (remote_device_id, source_story_id, divergence_seq, divergence_uid)
) WITHOUT ROWID;
CREATE INDEX idx_sync_branch_routes_lookup ON sync_branch_routes(remote_device_id, source_story_id, divergence_seq);

CREATE TABLE sync_blobs (
    sha256 TEXT PRIMARY KEY NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    mime_type TEXT NOT NULL CHECK (length(trim(mime_type)) > 0),
    byte_len INTEGER NOT NULL CHECK (byte_len >= 0 AND byte_len <= 16777216),
    created_at INTEGER NOT NULL
) WITHOUT ROWID;

-- Authenticated per-(target, key_generation) remote blob evidence bound to live remote ciphertext digest/version.
CREATE TABLE sync_remote_blobs (
    target_key TEXT NOT NULL CHECK (length(trim(target_key)) > 0),
    key_generation_id TEXT NOT NULL CHECK (length(trim(key_generation_id)) > 0),
    sha256 TEXT NOT NULL REFERENCES sync_blobs(sha256) ON DELETE CASCADE,
    remote_version_tag TEXT NOT NULL CHECK (length(trim(remote_version_tag)) > 0),
    uploaded_at INTEGER NOT NULL,
    PRIMARY KEY (target_key, key_generation_id, sha256)
) WITHOUT ROWID;

-- PERMANENT anti-rollback high-water mark per peer & key generation (NEVER cleared on 'replace' restore!).
CREATE TABLE sync_peer_watermarks (
    target_key TEXT NOT NULL CHECK (length(trim(target_key)) > 0),
    key_generation_id TEXT NOT NULL CHECK (length(trim(key_generation_id)) > 0),
    remote_device_id TEXT NOT NULL CHECK (length(trim(remote_device_id)) > 0),
    highest_seen_generation INTEGER NOT NULL CHECK (highest_seen_generation >= 1),
    highest_seen_logical_digest TEXT NOT NULL CHECK (length(highest_seen_logical_digest) = 64 AND highest_seen_logical_digest NOT GLOB '*[^0-9a-f]*'),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (target_key, key_generation_id, remote_device_id)
) WITHOUT ROWID;

-- Resettable local DB application marker (cleared on 'replace' restore so current authenticated snapshot reapplies cleanly).
CREATE TABLE sync_applied_bundles (
    target_key TEXT NOT NULL CHECK (length(trim(target_key)) > 0),
    key_generation_id TEXT NOT NULL CHECK (length(trim(key_generation_id)) > 0),
    remote_device_id TEXT NOT NULL CHECK (length(trim(remote_device_id)) > 0),
    applied_generation INTEGER NOT NULL CHECK (applied_generation >= 1),
    applied_logical_digest TEXT NOT NULL CHECK (length(applied_logical_digest) = 64 AND applied_logical_digest NOT GLOB '*[^0-9a-f]*'),
    applied_bundle_sha256 TEXT NOT NULL CHECK (length(applied_bundle_sha256) = 64 AND applied_bundle_sha256 NOT GLOB '*[^0-9a-f]*'),
    remote_exported_at_ms INTEGER NOT NULL,
    events_merged INTEGER NOT NULL DEFAULT 0 CHECK (events_merged >= 0),
    forks_created INTEGER NOT NULL DEFAULT 0 CHECK (forks_created >= 0),
    conflicts_recorded INTEGER NOT NULL DEFAULT 0 CHECK (conflicts_recorded >= 0),
    applied_at INTEGER NOT NULL,
    PRIMARY KEY (target_key, key_generation_id, remote_device_id)
) WITHOUT ROWID;

-- Stable source-to-local revision mapping keyed by (source_database_id, source_restore_generation, source_rev)
-- so distinct restored histories sharing database_id never alias revisions.
CREATE TABLE backup_restore_rev_maps (
    source_database_id TEXT NOT NULL CHECK (length(trim(source_database_id)) > 0),
    source_restore_generation INTEGER NOT NULL CHECK (source_restore_generation >= 1),
    source_rev INTEGER NOT NULL CHECK (source_rev >= 0),
    local_rev INTEGER NOT NULL CHECK (local_rev >= 0),
    PRIMARY KEY (source_database_id, source_restore_generation, source_rev)
) WITHOUT ROWID;

CREATE TABLE sync_merge_records (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    sync_run_id TEXT NOT NULL CHECK (length(trim(sync_run_id)) > 0),
    kind TEXT NOT NULL CHECK (kind IN ('auto_fork', 'event_edit_conflict', 'entity_lww_resolved')),
    story_id TEXT NOT NULL REFERENCES story(id),
    fork_story_id TEXT REFERENCES story(id),
    fork_seq INTEGER CHECK (fork_seq IS NULL OR fork_seq > 0),
    remote_device_id TEXT NOT NULL CHECK (length(trim(remote_device_id)) > 0),
    event_uid TEXT,
    details_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(details_json) AND json_type(details_json) = 'object'),
    resolved INTEGER NOT NULL DEFAULT 0 CHECK (resolved IN (0, 1)),
    resolved_at INTEGER,
    created_at INTEGER NOT NULL
);
CREATE INDEX idx_sync_merge_records_story ON sync_merge_records(story_id, resolved, created_at DESC);

CREATE TABLE sync_job_receipts (
    task_id TEXT PRIMARY KEY NOT NULL,
    request_id TEXT NOT NULL UNIQUE,
    attempt_id TEXT NOT NULL UNIQUE,
    result_json TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at INTEGER NOT NULL
);
