# Sandcastle v3 — Phase 6 Authoritative Contract (E2EE Two-Device Sync, Unified Backup/Restore & Release Verification)

> **Status**: Rev 16 — APPROVED by GPT Astra 6.3 (`VERDICT: PASS`, `P0 Count: 0`, Stage A frozen)  
> **Baseline**: Branch `v3` @ `7e06d77c` (Phases 0–5 verified PASS on Windows & Android arm64)  
> **Scope**: `crates/sync-core` (new workspace crate), `crates/story-core` (`0008_sync_backup_v1.sql`, `StoryDbActor::vacuum_into` & `execute_control_write_with_post_commit`, v8-guarded content-addressed causal ancestry, deterministic shadow/fork helpers, tombstone-aware tip lookup), `crates/memory-core` (additive `pub fn winners_including_deleted` read helper only), `src-tauri` (10 frozen Phase 6 IPC v1 commands, `MaintenanceGate`, `SyncRunExecutor`, receipt promotion & `guard_transition`), and lightweight test frontend harness (`src/**`).  
> **Non-Regression Boundary**: ZERO modifications to `crates/task-core/**`, ZERO changes to frozen Phase 0–5 public IPC DTOs or `spec_version = 1` generation-1 fingerprints, and ZERO regressions to Phase 0–5 invariants (`bindings.ts` 0-diff, `PRAGMA` enforcement, single-writer `StoryDbActor`, `SecretStore` isolation, Phase 4 memory invalidation hooks, Phase 5 surfaces/scheduler).

---

## 1. Crate, Database & Concurrency Boundaries

1. **New pure-Rust workspace crate: `crates/sync-core`**:
   - Added to root `Cargo.toml` workspace members (`["crates/tavern", "crates/task-core", "crates/story-core", "crates/memory-core", "crates/provider-core", "crates/sync-core", "src-tauri"]`).
   - `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`.
   - Zero Tauri dependencies. Cross-compiles cleanly on `x86_64-pc-windows-msvc` and `aarch64-linux-android` (pure-Rust crypto & `rustls-tls` + `webpki-roots` only — zero OpenSSL or C crypto libraries).
   - Dependencies: `chacha20poly1305`, `argon2`, `rand` (`OsRng`), `zeroize`, `sha2`, `base64`, `serde`, `serde_json`, `reqwest` (`default-features = false, features = ["json", "rustls-tls"]`), `thiserror`, `async-trait`, `tokio`, `tokio-util`, `story-core`, `provider-core`, `memory-core` (plus `windows-sys` on `#[cfg(windows)]` for handle-relative `SetFileInformationByHandle(FileRenameInfo)` & `libc` on `#[cfg(unix)]` for `openat`/`linkat`/`renameat`).
2. **Database Ownership & Concurrency Rules**:
   - `crates/sync-core` NEVER opens a separate `rusqlite::Connection` to live `story.db`.
   - Normal DB reads/writes run synchronously inside `StoryDbActor` closures (ZERO `.await` inside any closure).
   - Autocommit maintenance (`VACUUM INTO`) runs exclusively through `StoryDbActor::vacuum_into(&self, dest: PathBuf) -> Result<()>` (outside any SQLite transaction while honoring admission serialization, WAL pragmas, and `DrainAndClose` shutdown barriers).
   - Cancellation-safe post-commit side effects run through `StoryDbActor::execute_control_write_with_post_commit(tx_fn, post_commit_fn)` where `post_commit_fn` runs on the `story-db` thread immediately after `tx.commit()` succeeds and BEFORE any subsequent queued job starts, even if the awaiting Tokio future was dropped.
   - `AttemptFinalizeCoordinator` is NEVER held across remote HTTP/disk/KDF I/O, and IS held across the atomic DB receipt commit + `ctx.finalize_completed_now(result).await` + `Ok(ExecutorOutcome::AlreadyFinalized)` critical section (`src-tauri/src/generation.rs:511–514`, `memory_jobs.rs:483–485`).

---

## 2. Schema Migration `0008_sync_backup_v1.sql` (`crates/story-core`)

`SYNC_BACKUP_MIGRATION` (`id = 8`, `name = "0008_sync_backup_v1"`, `needs_fk_rebuild = false`), appended after `SURFACES_MIGRATION` (`id = 7`) in `src-tauri/src/story_store.rs`. Existing DBs (`schema_version` 1..7) automatically receive a pre-migration `VACUUM INTO backups/story-pre-v8-<epoch>.db` snapshot via `StoryDbActor`.

```sql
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
```

### 2.1 Mandatory Device Initialization, Pre-v8 Guards, Causality & Logical Sync Identity (`crates/story-core`)
1. **Mandatory Device Singleton Seeding & Legacy Shadow Normalization (`actor.rs::migrate()` when `migration.id == 8`, solves P0 #5)**:
   - Inside `crates/story-core/src/actor.rs::migrate()` when `migration.id == 8` (identical to `migration.id == 1` seeding `story_meta`), atomically execute:
     1. `INSERT OR IGNORE INTO sync_device_config(id, device_id, config_generation, target_kind, last_sync_status, updated_at) VALUES(1, ?1, 1, 'none', 'idle', ?2)` with fresh UUIDv4 `new_id()` and `now_ms()`.
     2. Normalize any pre-v8 CoW snapshot rows (`event` rows on a child story `s` with `s.parent_id IS NOT NULL AND event.seq <= s.fork_seq AND event.origin_uid IS NOT NULL AND event.uid NOT LIKE 'shadow-%' AND event.uid NOT LIKE 'syncevt-%' AND event.uid NOT LIKE 'synccont-%'`) in place to deterministic `shadow-<32hex>` (`UPDATE event SET uid = det_shadow_uid(story_id, seq, origin_uid)`) so legacy snapshots share the exact same canonical shadow identity as new snapshots!
   - Because migration 8 commits before `StoryDbActor` admits any read or write, `sync_device_config` row `id = 1` with a stable immutable `device_id` ALWAYS exists for all offline domain writes.
2. **Mandatory v8 Installation Guard**: Every v8 hook in `crates/story-core` (`event_version_ancestry`, `sync_entity_provenance`, `sync_device_config`) MUST check `sync_v8_installed(tx)?` (`SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='sync_device_config')`) so standalone v1–v7 DBs and tests never fail.
3. **Immutable Content-Addressed Event Version Hash** (decoupled from physical `event.uid` and physical `event_swipes.id`):
   - `logical_fields = { channel, kind, at_ms, real_at_ms, body, meta_json, place, actor_id, actor_name, deleted, purged, sorted_audience_ids, sorted_swipes: [(swipe_index, body, is_active)] }`.
   - For any `purged == 1` event, normalize `logical_fields` to canonical scrubbed form (`body=""`, `meta_json="{}"`, `actor_name=None`, `place=None`, `deleted=1`, `purged=1`, `sorted_audience_ids=[]`, `sorted_swipes=[]`) BEFORE hashing or exporting.
   - `version_hash = hex(SHA-256("sandcastle-ev-v2\0" || parent_hash.unwrap_or("") || "\0" || canonical_json(logical_fields)))`.
4. **Post-Dependent-Write Hash Finalization, Request Lookup & Purge Parity**:
   - `append_event`: sets `rev = 1`, `base_rev = NULL`, `origin_device_id = local_device_id` (when `sync_v8_installed`), inserts `(story_id, seq, version_hash, None, 1, local_device_id, now)` into `event_version_ancestry`.
   - `story_create_with_greeting` (`crates/story-core/src/library.rs:217–245`): AFTER inserting all greeting `event_swipes`, calls `finalize_initial_event_hash(tx, story_id, seq)` (guarded by `sync_v8_installed`) replacing the `rev = 1` ancestry entry in the same tx.
   - `mutate_event`: when `sync_v8_installed`, loads latest `(rev, current_hash)`, sets `base_rev = rev`, `rev = rev + 1`, `origin_device_id = local_device_id`. On `EventMutation::Purge`, scrubs `body=""`, `meta_json="{}"`, `actor_name=NULL`, `place=NULL`, `deleted=1`, `purged=1` AND deletes `read_annotations`, `memory_generation_usages`, `event_swipes`, `event_audience` BEFORE computing and inserting `(story_id, seq, new_hash, Some(current_hash), rev + 1, local_device_id, now)` — AND when `sync_v8_installed(tx)?`, computes `target_logical_id = sync_logical_identity(&e.uid, e.origin_uid.as_deref())` and atomically scrubs **EVERY physical member** in `conflict_family_stories(tx, id)` matching `sync_logical_identity == target_logical_id` (covering BOTH canonical non-prefixed rows on `S`, `syncevt-*`/`synccont-*` aliases on `F`, AND conflict aliases derived from a purged `shadow-*`, while NEVER touching independently identified CoW ancestor events! [solves P0 #4]).
   - `events.rs::ensure_user_event` (`crates/story-core/src/events.rs:357–393`) & `src-tauri/src/generation.rs:443–468` (solves P0 #2): when `sync_v8_installed(tx)?`, resolves persisted `sync_request_routes` (`original_story_id = ?1, request_uid = ?2`, following transitive hops up to `MAX_FORK_CHAIN_DEPTH`) **FIRST** BEFORE falling back to direct `WHERE story_id = ?1 AND (uid = ?2 OR origin_uid = ?2)` lookup, validates the original request identity on `(current_story_id, current_seq)`, and returns `(resolved_story_id, EventRecord)`! `src-tauri/src/generation.rs` propagates `resolved_story_id` (and `seq`) into `effective_spec.story_id` across authorization, `prepare(store, &effective_spec)`, budget reservation/settlement, and commit, revalidating before dispatch.
   - Lazy backfill: any pre-v8 `event` lacking an `event_version_ancestry` row is normalized (if `purged == 1`) and lazily seeded with `(story_id, seq, compute_hash(parent=None), None, rev, origin_device_id, real_at_ms)` before mutation or export.
5. **Deterministic CoW Shadow Identity, Cast Preservation & Symmetric `sync_logical_identity`**:
   - `snapshot(tx, target, e)` derives deterministic `shadow_uid = format!("shadow-{}", hex(SHA-256(format!("sandcastle-shadow-v1\0{target}\0{}\0{}", e.seq, e.origin_uid.as_deref().unwrap_or(&e.uid))))[0..32])`, sets `origin_uid = coalesce(e.origin_uid, e.uid)`, remaps swipe IDs deterministically (`det_swipe_id(target, e.seq, swipe_index)`), maintains `story_cast` membership on `target` (`INSERT OR IGNORE INTO story_cast` for `e.actor_id` and `e.audience_ids` when `surfaces_installed(tx)?`), and (when `sync_v8_installed`) copies `e`'s `event_version_ancestry` rows onto `(target, e.seq)`.
   - **Complete-Channel Union in `memory_ops.rs::recompute_all_watermarks`**: compute the union of `(existing channels in memory_extraction_watermarks for story_id) ∪ (current channels in story_id's effective timeline)` and reset any channel with zero remaining events to `last_extracted_seq = 0, last_compressed_seq = 0`.
   - **Canonical `sync_logical_identity(uid, origin_uid) -> &str`** (applied symmetrically to BOTH incoming and local records):
     - If `uid.starts_with("shadow-")` → returns `uid` (independent CoW shadow; NEVER cross-purged with its ancestor per `story.rs:106–123`).
     - Else if `(uid.starts_with("syncevt-") || uid.starts_with("synccont-"))` AND `origin_uid.is_some()` → returns `origin_uid.unwrap()`.
     - Else → returns `uid`.
6. **Entity Provenance, Legacy Backfill & Tombstone-Aware Tip Helper (solves P0 #2)**:
   - When `sync_v8_installed`, every local mutation to `person`, `library_items`, `story`, `story_cast`, `story_era_settings`, `proactive_policies`, `story_library_links`, `story_lorebooks` (bind AND unbind), `story_threads` (`entity_kind = 'story_thread'`), legacy `threads` (`entity_kind = 'legacy_thread'`, `entity_id = story_id || '\0' || channel`), `character_routines`, and `read_annotations` upserts `sync_entity_provenance(entity_kind, entity_id, local_device_id, now, canonical_payload_sha256, deleted_at)`.
   - **Legacy Backfill (solves P0 #1)**: Any pre-v8 entity row lacking a `sync_entity_provenance` row is lazily backfilled before export or write. For `story_lorebooks` (which has no timestamp columns in `0005_library_v1.sql:31–36`), backfill `updated_at = COALESCE((SELECT updated_at FROM story_library_links WHERE story_id = b.story_id), (SELECT updated_at FROM story WHERE id = b.story_id), 0)` with canonical active-binding payload `{"storyId": s, "lorebookId": l, "sortOrder": o, "active": true}` (`deleted_at = NULL`); unbinding writes canonical tombstone payload `{"storyId": s, "lorebookId": l, "active": false}` (`deleted_at = now`). For legacy `threads` (`entity_kind = 'legacy_thread'`, `entity_id = story_id || '\0' || channel`), backfill `updated_at = threads.created_at` with canonical payload `{"id": id, "storyId": story_id, "channel": channel, "skin": skin, "createdAt": created_at}` (`deleted_at = NULL`), strictly independent of `story_threads` (`entity_kind = 'story_thread'`).
   - **Historical Import Validators (solves P0 #2)**: Add `surfaces::validate_historical_thread_import` & `surfaces::validate_historical_event_import` in `crates/story-core/src/surfaces.rs` verifying `person` existence (allowing `person.deleted_at IS NOT NULL`), story existence (`purged == 0`, allowing `story.deleted_at IS NOT NULL`), `story_cast` membership, and canonical `dm:p_*` / `letter:p_*` pair channel integrity independently of live-write `deleted_at IS NULL` eligibility!
   - `tip_seq_including_deleted(tx, story_id)` computes the tip sequence even when `story.deleted_at IS NOT NULL` (rejecting only missing or `purged = 1` stories).

---

## 3. E2EE Cryptography, Key Pinning & Secret Hygiene (`crates/sync-core/src/crypto.rs`)

### 3.1 KDF & Domain-Separated Subkeys
- **KDF**: `Argon2id` (`Version::V0x13`), production default & floor: `m_cost = 65536` KiB, `t_cost = 3`, `p_cost = 1`, 32-byte key, 16-byte `OsRng` salt. Reject any KDF outside `m_cost ∈ [65536, 262144]`, `t_cost ∈ [3, 10]`, `p_cost ∈ [1, 4]`, `salt.len() == 16` → `SYNC_CRYPTO_POLICY_VIOLATION`.
- Subkeys (`Zeroizing<[u8; 32]>`): `k_bundle`, `k_blob`, `k_backup`, `k_check` via SHA-256 domain separation; non-secret 16-hex `key_fingerprint = hex(SHA-256("sandcastle-v3-e2ee-key-fp\0" || master_key))[0..16]`.

### 3.2 `SCE2` Envelope & Mandatory AAD Authentication
- Wire layout: `[magic: b"SCE2" (4B)] [version: u16 LE = 1 (2B)] [kind: u8 (1B)] [nonce: 24B OsRng] [ciphertext || 16B Poly1305 tag]`.
- Cipher: `XChaCha20Poly1305` with subkey for `kind` (`1=Bundle, 2=Blob, 3=Backup, 4=KeyCheck`).
- **AAD**:
  - KeyCheck: `"sandcastle-e2ee-v1:1:keycheck:meta/sync_meta.json:" || key_generation_id`
  - Bundle: `"sandcastle-e2ee-v1:1:bundle:devices/<device_id>.scsync:" || key_generation_id`
  - Blob: `"sandcastle-e2ee-v1:1:blob:blobs/<sha256>:" || key_generation_id`
  - Backup: **ENTIRE canonical header + manifest byte slice** (`b"SCBK" || version_le || flags_le || manifest_len_le || manifest_json_bytes`).
- Blob post-decrypt verification: `decoded.len() == expected_byte_len` AND `hex(SHA-256(decoded)) == expected_sha256` (`SYNC_BLOB_INTEGRITY_FAILED`).

### 3.3 Bare-UUID Generational Secret Slots & Configuration Serialization
1. **Bare UUIDv4 Secret Keys**: `passphrase_secret_ref` and `drive_token_secret_ref` MUST be bare UUIDv4 strings (`story_core::new_id()`), passing `PlatformSecretStore::token`'s `Uuid::parse_str` on Windows & Android.
2. **Rollback-Safe Slot Rotation**: Write new bare-UUID slot → commit DB update (CAS on prior ref for Drive refresh) → delete old slot only post-commit; on DB failure, delete new slot.
3. **Config Serialization & Generation Stamping**: `sync_configure_v1` acquires `MaintenanceGate` shared read guard + `store.sync_run_lock.try_lock()` (`SYNC_IN_PROGRESS` if active sync), and atomically increments `sync_device_config.config_generation += 1`. Queued/resumed `sync_run_v1` tasks check `spec.config_generation == current.config_generation && spec.target_key == current.target_key` before any transfer (`SYNC_CONFIG_CHANGED`).
4. **Live Target Passphrase Replacement Guard**: If `sync_target_state` ALREADY pins `key_generation_id` for the active target AND `sync_configure_v1` tries to change/clear passphrase on that same target without deriving the exact same `key_fingerprint` → reject with `SYNC_REKEY_NOT_SUPPORTED`. Switching targets `A → B → A` preserves each target's independent `sync_target_state` row.

---

## 4. Handle-Relative Confined Filesystem, Quotas & Sync Targets

### 4.1 Race-Safe Handle-Relative Confinement (Windows & Unix)
1. **Protected `<data_dir>` Exclusion**: Canonicalize `<data_dir>`. Reject (`SYNC_UNSAFE_PATH`) if `FolderTarget` root equals, lies inside, or contains `<data_dir>` (`story.db*`, `tasks.db*`, `state/`, `secrets/`, `blobs/`, `logs/`, `backups/`). Reject `backup_export_v1` destination inside `<data_dir>` and `backup_inspect_v1`/`backup_restore_v1` reading protected `<data_dir>` subtrees.
2. **Confined Directory I/O & Crash-Durable Publication**:
   - **Unix (`#[cfg(unix)]`)**: traverse confined directories step-by-step via `openat` (`O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC`), open files with `O_NOFOLLOW | O_CLOEXEC` and regular-file `fstat` verification, write sibling temp file + `temp_file.sync_all()`, publish atomically via `linkat` (`put_bytes_if_absent`, unlinking temp after) or `renameat` (`put_bytes`), and call `fsync(parent_dir_fd)` BEFORE acknowledging publication (`Ok(version_tag)`) or committing `sync_target_state` / `sync_remote_blobs` to `story.db`.
   - **Windows (`#[cfg(windows)]`)**: open and retain parent directory handles (`windows-sys` `FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT`, omitting `FILE_SHARE_DELETE`) verifying each component is a real non-reparse directory under the canonical root, write sibling temp file + `temp_file.sync_all()`, publish atomically via `SetFileInformationByHandle(FileRenameInfo)` (`ReplaceIfExists = FALSE` for `put_bytes_if_absent`, `ReplaceIfExists = TRUE` for `put_bytes`), and flush metadata (`FlushFileBuffers` where permitted) BEFORE acknowledging publication or committing DB pins. Read files with bounded `Read::take(max_bytes + 1)` on verified regular-file handles.
3. **Cumulative Per-Run, Materialization & Per-Archive Hard Quotas (all via `checked_add`)**:
   - `MAX_BLOB_BYTES = 16 MiB`, `MAX_ANCESTRY_CHUNK_BYTES = 1 MiB` (`<= 4_096` entries per chunk), `MAX_REMOTE_DEVICES_PER_RUN = 64`, `MAX_REMOTE_LIST_ENTRIES = 5_000`, `MAX_BUNDLE_JSON_BYTES = 32 MiB`, `MAX_RUN_BUNDLE_BYTES = 64 MiB`, `MAX_RUN_BLOB_COUNT = 1_000`, `MAX_RUN_BLOB_BYTES = 128 MiB`, `MAX_BACKUP_FILE_BYTES = 128 MiB`.
   - **CoW Expansion / Amplification DoS Caps (solves P0 #7)**: `MAX_FORK_CHAIN_DEPTH = 64`, `MAX_MATERIALIZED_EVENTS_PER_RUN = 50_000`, `MAX_MATERIALIZED_BYTES_PER_RUN = 64 MiB` (cumulative `body + meta_json + swipes` bytes across all inserts, historical shadow materializations, and suffix relocations in one sync run; checked via `checked_add`, aborting tx with `SYNC_BUNDLE_INVALID` if exceeded). Every manifest `byteLen` MUST equal actual decoded length before staging.

### 4.2 `SyncTarget`, `FolderTarget` & `GoogleDriveTarget`
```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEntry {
    pub name: String,
    pub size: u64,
    pub version_tag: String,
    pub created_time: Option<String>,
    pub remote_id: Option<String>,
}

#[async_trait::async_trait]
pub trait SyncTarget: Send + Sync {
    fn kind(&self) -> &'static str;
    fn target_key(&self) -> String;
    async fn list(&self, prefix: &str) -> Result<Vec<RemoteEntry>>;
    async fn get_bytes(&self, name: &str, max_bytes: usize) -> Result<Vec<u8>>;
    async fn get_bytes_by_id(&self, name: &str, remote_id: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let _ = remote_id;
        self.get_bytes(name, max_bytes).await
    }
    async fn put_bytes(&self, name: &str, data: &[u8]) -> Result<String>;
    async fn put_bytes_if_absent(&self, name: &str, data: &[u8]) -> Result<Option<String>>;
    async fn delete(&self, name: &str) -> Result<()>;
    async fn delete_by_id(&self, _name: &str, _remote_id: &str) -> Result<()> { Ok(()) }
}
```
- **Canonical Remote Names**: ONLY `meta/sync_meta.json` (cap 64 KiB), `devices/<device_id>.scsync` (`^[A-Za-z0-9_-]{1,64}$`), `blobs/<64-hex>`.
- **`FolderTarget`**: Parent must exist as real non-reparse dir (`SYNC_TARGET_NOT_FOUND`), confined to `<chosen>/sandcastle-sync/`. `version_tag` = live ciphertext `SHA-256`.
- **`GoogleDriveTarget`**:
  - `reqwest::Client` MUST configure **`.redirect(reqwest::redirect::Policy::none())`**.
  - Production fixed endpoints ONLY (`https://www.googleapis.com/drive/v3`, `https://www.googleapis.com/upload/drive/v3`, `https://oauth2.googleapis.com/token`); test override `#[cfg(test)]`-only.
  - **Resumable Session `Location` URL Validation**: scheme `https` (`http` on loopback ONLY under `#[cfg(test)]`), host `www.googleapis.com` (or exact test host), empty userinfo, path starting with `/upload/drive/v3/files`; else `SYNC_REMOTE_ERROR`.
  - **Serialized RFC 6749 §6 Token Refresh**: per-target `tokio::sync::Mutex<()>`, preserves omitted `refresh_token`, rotates via fresh bare-UUID `SecretStore` slot + CAS update, deletes old slot only post-commit.
  - **Immutable Remote Version Tag**: `id:headRevisionId:sha256Checksum_or_md5Checksum`.
  - **Strict Fail-Closed Single-Initializer Protocol on Drive (solves P0 #8)**:
    - Because Google Drive `appDataFolder` permits duplicate filenames and provides no server-side atomic create-if-absent or fencing tokens, Drive initialization uses a strict single-initializer workflow (`allow_initialize_remote: Some(true)` on ONE primary device first; all other devices join with `allow_initialize_remote: false`, which NEVER creates `meta/sync_meta.json`).
    - **Zero Unsafe Auto-Deletion**: If `GoogleDriveTarget` EVER observes `entries.len() > 1` for `meta/sync_meta.json` — at handshake, at immediate post-create re-list, OR at the pre-publish meta barrier before uploading `devices/<id>.scsync` — **ALL clients IMMEDIATELY FAIL CLOSED with `SYNC_INIT_CONFLICT`** without deleting ANY ambiguous metadata and without publishing ANY blob or bundle! (Zero risk of deleting an in-flight publisher's governing key metadata; user resolves duplicate initialization cleanly before retrying. On `FolderTarget`, OS-enforced atomic `linkat`/`FileRenameInfo(ReplaceIfExists=FALSE)` guarantees at most one `meta/sync_meta.json` can ever exist.)

---

## 5. E2EE Sync Protocol & Convergent `S5` / `S5-A` Merge Algorithm

### 5.1 Fail-Closed Remote Key Handshake (`meta/sync_meta.json`)
1. List `meta/sync_meta.json` entries on remote:
   - `entries.len() > 1`: **FAIL CLOSED immediately with `SYNC_INIT_CONFLICT`** (zero deletions, zero transfers!).
   - `entries.is_empty()`: if `sync_target_state` ALREADY pins `key_generation_id` → `SYNC_META_MISSING`; if `allow_initialize_remote != Some(true)` → `SYNC_REMOTE_NOT_INITIALIZED`; else `authorize_dispatch()` + call `target.put_bytes_if_absent("meta/sync_meta.json", &bytes)` (after durable temp-file + parent-dir sync):
     - If `Ok(Some(version_tag))`: (+ post-create re-list on Drive requiring `entries.len() == 1`, else `SYNC_INIT_CONFLICT`) atomically persist OUR new pin `(key_generation_id, active_meta_version_tag = version_tag, salt, key_fingerprint)` in `sync_target_state`.
     - If `Ok(None)` (another concurrent folder initializer won): **DO NOT persist our discarded key pin!** Immediately re-list & fall through to the `entries.len() == 1` path to download, validate KDF bounds, authenticate our passphrase against the winning metadata's `k_check` AEAD (`SYNC_PASSPHRASE_MISMATCH` on failure), and atomically persist ONLY the **verified winning** `(key_generation_id, active_meta_version_tag, salt, key_fingerprint)` in `sync_target_state`!
   - `entries.len() == 1`: validate KDF bounds, check local pin compatibility, verify `k_check` AEAD (`SYNC_PASSPHRASE_MISMATCH`), atomically persist `(key_generation_id, active_meta_version_tag = entries[0].version_tag, salt, key_fingerprint)` in `sync_target_state` (solves P0 #9).

### 5.2 Sync Bundle (`SyncBundleV1`), Explicit Entity Provenance & Chunked Resumable Ancestry (solves P0 #2)
- `formatVersion: 1`, `deviceId`, `deviceGeneration: u64 (>= 1)`, `keyGenerationId`, `keyFingerprint`, `exportedAtMs: i64`, `logicalDigest: 64-hex`.
- **Frozen Entity Provenance Wire Envelope**:
  `SyncEntityProvenanceWire { provenanceDeviceId: String, updatedAt: i64, payloadSha256: String, deletedAt: Option<i64> }` carried on EVERY replicated entity (`people`, `libraryItems`, `stories`, `eraSettings`, `proactivePolicy`, `libraryBinding`, `castMembers`, `lorebookBindings`, `threads`, `legacyThreads`, `routines`, `readAnnotations`).
  - **Total-Order Entity Comparator**: `(updated_at DESC, provenance_device_id ASC, payload_sha256 ASC)`; monotonic tombstone rule: if winner has `deleted_at.is_some()`, apply deletion/unbinding (never resurrecting an unbound lorebook or deleted entity with an older edit!).
- `requiredBlobs`, `people`, `libraryItems`:
  - `stories`: **topologically sorted with BOTH `parent_id` AND `conflict_source_story_id` as strict parent dependencies** (rejecting fork depth `> MAX_FORK_CHAIN_DEPTH = 64`); every child story with `parent_id = Some(_)` MUST carry non-null `forkEventUid` storing canonical **`sync_logical_identity(effective_parent_event.uid, effective_parent_event.origin_uid)`**, and every `seq=1` sibling conflict root MUST carry `conflictSourceStoryId`.
    - Each `SyncStoryRecord` explicitly carries:
      - `castMembers: Vec<{ personId, addedAt, provenance: SyncEntityProvenanceWire }>` (composite key `story_id\0person_id`, merged **BEFORE** `story_threads` and `events` so `surfaces.rs::require_cast()` always succeeds!)
      - `lorebookBindings: Vec<{ lorebookId, sortOrder, provenance: SyncEntityProvenanceWire }>` (composite key `story_id\0lorebook_id`, carrying BOTH active bindings AND `deletedAt = Some(ts)` unbinding tombstones!)
      - `eraSettings`, `proactivePolicy`, `libraryBinding`, `threads` (`story_threads`, `entity_kind = 'story_thread'`, composite key `story_id\0channel`), `legacyThreads` (`threads`, `entity_kind = 'legacy_thread'`, composite key `story_id\0channel`), `routines` (each with `SyncEntityProvenanceWire`).
  - `events`: ordered by story topological order, then ascending `seq`.
    - **Chunked Authenticated Ancestry Chain (solves P0 #2 — respects all hard quotas!)**:
      - If an event has `<= 256` ancestry entries: transmit all entries inline in `versionHistory` (`ancestryHeadChunkSha256 = None`).
      - If an event has `> 256` ancestry entries: transmit the newest 256 inline in `versionHistory` **AND** link older entries as an authenticated singly-linked chain of content-addressed chunks (`AncestryChunkV1 { entries: Vec<EventVersionAncestryEntry> [<= 4_096 entries, <= 1 MiB], prevChunkSha256: Option<String> }`, `mime_type = "application/x-sandcastle-ancestry-chunk+json"`), referenced by `ancestryHeadChunkSha256: Some(head_sha256)` with every chunk listed in `requiredBlobs` (or walked via `prevChunkSha256`)!
      - **Quota-Bounded Resumable Transfer Across Runs**:
        - Every individual chunk is strictly `<= 1 MiB` (never hits `MAX_BLOB_BYTES = 16 MiB`).
        - If total un-uploaded blobs/chunks during push exceed the per-run quota (`MAX_RUN_BLOB_COUNT = 1_000` or `MAX_RUN_BLOB_BYTES = 128 MiB`): push uploads up to the per-run quota (recording each uploaded chunk in `sync_remote_blobs` as durable resumable progress!), does **NOT** publish `devices/<id>.scsync` yet, and returns `SYNC_QUOTA_CONTINUE` so the next sync run resumes seamlessly until 100% of blobs/chunks are uploaded and then publishes the bundle!
        - Similarly on pull, if missing blobs/chunks exceed the per-run quota: download & verify up to the per-run quota into `<data_dir>/blobs/` (content-addressed, durable!) and return `SYNC_QUOTA_CONTINUE` without mutating `story.db` until 100% of required blobs/chunks are staged locally across runs!
  - `readAnnotations`.

### 5.3 Push Order — Chunk Registration, Version-Bound Blob Repair & Bundle Evidence Check (`S5-A`)
1. Snapshot `SyncBundleV1` in ONE `execute_read`, splitting any `> 256`-version ancestry into `<= 1 MiB` `AncestryChunkV1` files written atomically to `<data_dir>/blobs/`. **Explicitly register EVERY generated chunk in `sync_blobs` via `StoryDbActor::execute_write` BEFORE uploading or inserting into `sync_remote_blobs` (solves P0 #2 — satisfies `sync_remote_blobs.sha256 REFERENCES sync_blobs(sha256)`!)**. Verify all local blobs & compute `logicalDigest`.
2. ALWAYS verify/repair all `requiredBlobs` against live `RemoteEntry.version_tag` vs `sync_remote_blobs.remote_version_tag` (honoring per-run cumulative quota; returning `SYNC_QUOTA_CONTINUE` before bundle publish if remaining blobs exceed one run's quota!).
3. **Confirmed-Generation & Version-Bound Bundle Skip Check (solves P0 #11)**:
   Skip republishing own bundle **ONLY when ALL FOUR hold**:
   - `target_state.confirmed_published_generation == target_state.local_bundle_generation` (proving no crash occurred between reserving a generation and confirming upload!)
   - `logicalDigest == target_state.last_pushed_logical_digest`
   - Own remote `devices/<id>.scsync` exists
   - `target_state.last_pushed_bundle_version_tag.as_deref() == Some(own_entry.version_tag.as_str())`.
4. Re-list `meta/sync_meta.json` pre-publish barrier (`entries.len() == 1 && version_tag == active_meta_version_tag`, else abort with `SYNC_INIT_CONFLICT`), durably reserve `next_gen = local_bundle_generation + 1` in `sync_target_state` (`SET local_bundle_generation = next_gen`, leaving `confirmed_published_generation` untouched!) via `execute_control_write` BEFORE `put_bytes`, upload bundle receiving `new_bundle_version_tag`, and AFTER upload succeeds confirm `UPDATE sync_target_state SET confirmed_published_generation = next_gen, last_pushed_logical_digest = logicalDigest, last_pushed_bundle_version_tag = new_bundle_version_tag`!

### 5.4 Pull Order — Watermarks, Quotas, Blob Pre-Download & Convergent `S5`/`S5-A` Merge
1. List remote `devices/` (`<= 5_000`, `<= 64` remote devices), sort lexicographically. Enforce cumulative `run_bundle_bytes <= 64 MiB`, `run_blob_count <= 1_000`, `run_blob_bytes <= 128 MiB` (`checked_add`).
2. Decrypt, validate `deviceId`, `keyGenerationId`, `keyFingerprint`, `deviceGeneration >= 1`, `logicalDigest`, check **permanent `sync_peer_watermarks`** (`SYNC_ROLLBACK_DETECTED` / `SYNC_GENERATION_CONFLICT`) FIRST:
   - **Immediate Cancellation-Safe Monotonic Watermark Persistence (solves P0 #10)**: IMMEDIATELY after each individual remote bundle passes AEAD decryption & integrity validation (BEFORE blob downloads, BEFORE the next bundle, and BEFORE any cancellation return or worker abort can drop staged state!), execute a cancellation-safe `StoryDbActor::execute_control_write` advancing `sync_peer_watermarks` monotonically (`ON CONFLICT DO UPDATE ... WHERE excluded.highest_seen_generation > sync_peer_watermarks.highest_seen_generation`) — strictly independent of `sync_applied_bundles` and domain tables! Thus even forced worker cancellation, `SYNC_QUOTA_CONTINUE`, `SYNC_MISSING_BLOB`, or `SYNC_BLOB_INTEGRITY_FAILED` NEVER loses an authenticated peer watermark advance, while domain tables remain 100% untouched on error/quota exit!
   - Then check **resettable `sync_applied_bundles`**:
     - If `applied` already exists with `applied_logical_digest == logicalDigest`: mark as `idempotent_skip` (`applied_generation` advances in finalization tx with zero domain writes).
     - Otherwise pre-download & verify ALL missing `requiredBlobs` + ancestry chunk chains (returning `SYNC_QUOTA_CONTINUE` / `SYNC_MISSING_BLOB` / `SYNC_BLOB_INTEGRITY_FAILED` without touching domain tables!), then validate complete event ancestry chains & terminal hashes BEFORE mutating any domain table in `story.db`.
3. **Atomic Single-Transaction Merge (inside §7.4 Finalization Critical Section)**:
   - First apply any staged watermark/applied-generation advances for authenticated `idempotent_skip` bundles (solves P0 #3).
   - Then for each non-skipped staged bundle in sorted `remote_device_id` order:
   - **Step 1**: Upsert `sync_blobs`.
   - **Step 2**: Total-order convergent merge of `people` & `library_items` via `sync_entity_provenance`.
   - **Step 3 — Interleaved Topological Story + Event Merge (respecting BOTH `parent_id` and `conflict_source_story_id`!)**:
     Maintain `event_route_map: HashMap<(String, i64), (String, i64)>`, a **sparse shared-reference index** `bundle_physical_events: HashMap<(String, i64), Arc<SyncEventRecord>>` + `bundle_story_parents: HashMap<String, (Option<String>, Option<i64>)>` (resolving inherited bundle positions lazily up to `MAX_FORK_CHAIN_DEPTH = 64` with ZERO O(N²) full-timeline expansion! [solves P0 #7]), and checked cumulative counters `materialized_events <= MAX_MATERIALIZED_EVENTS_PER_RUN (50_000)` & `materialized_bytes <= MAX_MATERIALIZED_BYTES_PER_RUN (64 MiB)`!
     For each story `S_src` in topological order (original roots BEFORE `seq=1` sibling conflict roots, parents BEFORE children):
     1. **Unambiguous Branch-Verified Nested Fork Parent Resolution & Existing-Child Reconciliation (solves P0 #3)**:
        - If `S_src.parent_id = Some(P_src)` and `S_src.fork_seq = Some(f)`:
          - Require `fork_logical_id = S_src.fork_event_uid` (canonical `sync_logical_identity`); obtain incoming bundle's sparse-resolved effective event `remote_anchor = resolve_sparse(P_src, f)`.
          - Resolve `P_mapped` in strict priority order:
            1. Check `event_route_map.get(&(P_src, f))` **FIRST** (walking `P_src`'s mapped ancestor chain in `event_route_map` if `P_src` inherited `f`).
            2. Verify candidate `P_mapped`'s effective event `ev` at `f` satisfies `(sync_logical_identity(&ev.uid, ev.origin_uid.as_deref()) == fork_logical_id OR (ev.uid.starts_with("shadow-") AND ev.origin_uid.as_deref() == Some(fork_logical_id)))` **AND** branch-specific version-ancestry check: require `P_mapped`'s effective ancestry at `f` to be causally ordered with `remote_anchor` (`remote_anchor.versionHash ∈ P_mapped_ancestry` OR `P_mapped_head ∈ remote_anchor.versionHistory`) — NOT merely sharing an older diverged common ancestor!
            3. If step 1 missed or was concurrent (e.g., an edit conflict created both `S` and `F` matching `fork_logical_id`), search `conflict_family_stories(tx, P_src)` for the **UNIQUE** branch satisfying BOTH logical-identity match AND causal ancestry ordering with `remote_anchor` at `f` (falling back to unique `tip_seq >= f` + `fork_logical_id` match only when `S_src` carries its own physical shadow at `f`; aborting with `SYNC_BUNDLE_INVALID` if ambiguous!). Validate `f <= tip_seq_including_deleted(tx, P_mapped)`.
          - **Existing Child Parent Reconciliation (solves P0 #3)**: if `S_src` ALREADY exists locally with `local_parent != P_mapped` (both in `conflict_family_stories`), deterministically reconcile `S_src.parent_id`:
            - If ONLY ONE of `{local_parent, P_mapped}` satisfies `tip_seq >= f` and matches `S_src`'s effective inherited history at `f`, reparent `S_src` to that unique valid parent (materializing any differing inherited prefix shadows `1..=f` onto `S_src` first to preserve exact history & MVCC cutoffs!).
            - If BOTH `{local_parent, P_mapped}` satisfy `tip_seq >= f` (because `S_src` already owns physical shadows at divergent positions `1..=f`), deterministically attach `S_src` to the **canonical non-syncfork source root** (or lexicographically smallest `parent_id` if both are `syncfork-*`) on BOTH devices (materializing any differing unshadowed prefix position `1..=f` onto `S_src` first)!
          - When creating a NEW child story `S_src` locally (`parent_id = P_mapped, fork_seq = f, fork_revision = bump_revision(tx)`):
            - Compare **ONLY inherited prefix positions `s ∈ [1..=f]` where the incoming bundle has NO explicit physical event row for `S_src` (`!bundle_physical_events.contains_key(&(S_src, s))`)**, and where local `(P_mapped, s)` differs in `version_hash` from sparse-resolved remote `(P_src, s)` (checked against `MAX_MATERIALIZED_EVENTS_PER_RUN` / `MAX_MATERIALIZED_BYTES_PER_RUN`), materializing physical historical CoW shadows on `(S_src, s)` wherever local `P_mapped` has advanced or independently shadowed `s`!
        - If `S_src.conflict_source_story_id = Some(orig)`: verify `orig` exists (merged earlier in topological order).
     2. **Story Metadata, `story_cast`, Deletion & Tombstone Lorebooks Merge (solves P0 #2 & #3)**:
        - Merge `story_cast` (`castMembers` with `sync_entity_provenance('story_cast', ...)`) **FIRST** before `story_threads` and `events` so `surfaces::validate_historical_*` passes for all authorized participants (even if subsequently soft-deleted!).
        - Merge `title`, `deleted_at`, `clock_*`, `meta_json`, `story_era_settings`, `proactive_policies`, `story_lorebooks` (via `lorebookBindings` + `sync_entity_provenance('story_lorebook', ...)` tombstones), legacy `threads` (via `sync_entity_provenance('legacy_thread', story_id || '\0' || channel)`), `story_threads` (via `sync_entity_provenance('story_thread', story_id || '\0' || channel)`, validated via `surfaces::validate_historical_thread_import`), `character_routines` (`precedence_key` preserved) via `sync_entity_provenance`.
        - **Defer `story_library_links.zone1_cutoff_seq` Clamping (solves P0 #3)**: merge `story_library_links` (`preset_id`, raw `zone1_cutoff_seq`) WITHOUT clamping to 0 before events exist; AFTER Step 3.3 finishes routing/inserting all events of `S_src`, clamp `zone1_cutoff_seq = min(zone1_cutoff_seq, tip_seq_including_deleted(tx, S_src))` and finalize `sync_entity_provenance('story_library_links', S_src)` against the persisted post-clamp payload!
     3. **Events of `S_src` in strictly ascending `seq` order**:
        Initialize `active_target = S_src`, `diverged_this_pass = false`, `won_on_current_branch = false`.
        Precompute `incoming_suffix_uids(seq_after)` from `S_src`'s incoming events (`seq > k`) for winning-suffix UID reservation!
        For each remote event `R` at `(S_src, k = R.seq)`:
        - **Step 0 — Historical Validation, Inherited-Shadow Pre-Check & Route-Preserving Scoped Purge Supremacy**:
          - If `R.purged == 1`: validate scrubbed tombstone path (no 2-audience requirement on purged canonical DM/letter). Else validate via **`surfaces::validate_historical_event_import`** (verifying `actor_id` ∈ `person`, `audience_ids` ∈ `person`, `story_cast` membership, canonical `dm:p_*`/`letter:p_*` integrity regardless of later `deleted_at`, and mapped legacy `thread_event`).
          - **Inherited-Shadow Case 0 Pre-Check (BEFORE different-identity divergence — covers BOTH live AND purged `shadow-*`!)**:
            If `active_target` is a child story (`parent_id IS NOT NULL`, `k <= active_target.fork_seq`), has NO physical row at `(active_target, k)`, inherits ancestor row `E` (`E.owner_story_id != active_target`), AND `R.origin_uid.is_some()` AND `R.origin_uid.as_deref() == Some(E.origin_uid.as_deref().unwrap_or(&E.uid))`:
            - Execute **Case 0** directly: snapshot inheriting non-purged grandchildren of `active_target` at `seq = k`, allocate fresh DB-wide `bump_revision(tx)`, invoke `hook.before_event_mutated`, insert `R` directly at `(active_target, k)` (preserving historical content OR scrubbed tombstone if `R.purged == 1`), invoke `hook.after_event_mutated`, bump `active_target.cache_epoch += 1`! Record `event_route_map[(S_src, k)] = (active_target, k)` and continue!
          - Compute **`r_logical_id = sync_logical_identity(&R.uid, R.origin_uid.as_deref())`**.
          - **Symmetric Conflict-Family Purge Propagation Separate from Route Selection (solves P0 #9)**:
            Resolve the **complete conflict identity family** `family = conflict_family_stories(tx, S_src)` by walking upward from `S_src` along `syncfork-*` `parent_id` / `conflict_source_story_id` links to the canonical non-syncfork source root `family_root`, then collecting `family_root` PLUS ALL its recursive `syncfork-*` descendants (STRICTLY excluding independent non-syncfork CoW branches & `shadow-*` rows!).
            Check if ANY local row across the ENTIRE `family` whose `sync_logical_identity(local.uid, local.origin_uid) == r_logical_id` ALREADY has `purged = 1` (`sync_identity_purged`):
            - Helper `select_route_for_purged_identity(tx, active_target, S_src, k, r_logical_id)`: if `(active_target, k)` ALREADY holds a row with `sync_logical_identity == r_logical_id` → **KEEP `active_target` UNCHANGED**; ONLY when `(active_target, k)` does NOT match `r_logical_id`, consult `sync_branch_routes` / the unique matching `syncfork-*` branch `F` and switch `active_target = F`, `diverged_this_pass = true`!
            - Whenever **`R.purged == 1` OR `sync_identity_purged`** (solves P0 #4):
              1. **Atomically scrub EVERY physical member of the selected logical identity family**: scrub EVERY non-purged row across the ENTIRE `family` matching `sync_logical_identity(row.uid, row.origin_uid) == r_logical_id` via `apply_synced_event_mutation(Purge)` (which automatically matches BOTH canonical non-prefixed rows on `S`, `syncevt-*`/`synccont-*` aliases on `F`, AND a physical `shadow-*` + its `syncevt-*` conflict aliases while NEVER matching independently identified CoW ancestor events!).
              2. Run `select_route_for_purged_identity`.
              3. If `(active_target, k)` is empty: insert scrubbed tombstone directly. If `(active_target, k)` is occupied by ANY event `E` (whether **live OR purged**) whose `sync_logical_identity(E) != r_logical_id`: fall through to Case 2 creating a deterministic scrubbed divergence fork and routing continuation cleanly! Otherwise record `event_route_map[(S_src, k)] = (active_target, k)` and continue!
        - **Step 1 — Recursive Route-Scoped Slot Resolution (`resolve_event_on_branch(tx, target, S_src, k, R)`) & Complete Memory-Preserving Suffix Relocation**:
          - **In-Place Global Winning-UID Evacuation (`evacuate_reserved_uids(tx, S_src, target, reserved_uids)`) (solves P0 #1 & #2)**:
            Before inserting winning `R` or running `relocate_suffix`, scan ALL existing `syncfork-*` stories in `conflict_family_stories(tx, S_src)` (`F_other != target`) for any physical event whose `uid ∈ reserved_uids` (including `R.uid` and `incoming_suffix_uids(k)`). Because all SQLite foreign keys reference `event(story_id, seq)` (NEVER `event.uid`), evacuate each displaced occupant **IN PLACE** preserving its pre-relocation canonical identity `canonical_origin = sync_logical_identity(&row.uid, row.origin_uid.as_deref())`:
            `UPDATE event SET uid = ?new_alias, origin_uid = ?canonical_origin WHERE story_id = ?F_other AND seq = ?j` (zero FK violations, never loses canonical original identity across nested aliases! [solves P0 #2]), and if `canonical_origin.starts_with("user:")` update ONLY existing routes pointing to `(F_other, j)` + `INSERT OR IGNORE` missing original route (never clobbering existing ownership! [solves P0 #1]).
          - **Complete Suffix Relocation Protocol (`relocate_suffix(tx, target, F, k, case1_edit_mode, reserved_winning_uids, expected_target_tip_after_win)`)**:
            Helper `differing_inherited_suffix_positions(tx, S_src, target, k)`: when `target.parent_id.is_some()` and `target.fork_seq > k`, inspect every `j ∈ [k+1..=target.fork_seq]` where `!bundle_physical_events.contains_key(&(S_src, j))` and sparse-resolved `remote_eff = resolve_sparse(S_src, j)` differs in `(version_hash, purged)` from `winner(tx, target.parent_id, j)` (bounded by `MAX_MATERIALIZED_EVENTS_PER_RUN` / `MAX_MATERIALIZED_BYTES_PER_RUN`), deriving the EXACT §2.1 canonical shadow identity `canonical_origin = remote_eff.origin_uid.as_deref().unwrap_or(&remote_eff.uid)` and `det_shadow_uid(target, j, canonical_origin) = format!("shadow-{}", hex(SHA-256(format!("sandcastle-shadow-v1\0{target}\0{j}\0{canonical_origin}")))[0..32])` (`origin_uid = Some(canonical_origin)`), matching `snapshot()` byte-for-byte! Compute `expected_target_tip_after_win = max(max_incoming_seq(S_src), target.fork_seq.unwrap_or(0))`.
            Whenever `target`'s losing suffix `seq >= k` moves onto `F` (`parent_id = target, fork_seq = k - 1`):
            1. **Winner-Preserving Effective MVCC Suffix Memory Cloning, Losing-Winner Snapshot & Complete Child Reparenting**:
               - Identify `reparent_children` = EVERY existing child `C` (`C.parent_id = target AND C.fork_seq >= k AND C.id != F`) where **`C.fork_seq > expected_target_tip_after_win` OR `C` lacks a physical event row at ANY position `j ∈ [k..=C.fork_seq]`** (so a child owning a shadow at `k` while inheriting `k + 1` from `target` is ALSO reparented onto `F` instead of silently inheriting a replacement event at `k + 1`!). Collect **`affected_subtree = reparent_children ∪ all transitive descendants of reparent_children`** (explicitly including every direct reparented child `C` itself!).
               - Before mutating events, capture `losing_suffix_winners`: EVERY effective winner `M` on `target` via additive `memory_core::winners_including_deleted(tx, target, None)` (which uses `story_core::tip_seq_including_deleted` and the existing MVCC ranking query, supporting soft-deleted stories too, and covering **BOTH `user_override = 1` AND `user_override = 0`**!) whose `M.anchor >= k` OR that has any source in `memory_sources` / `short_term_note_sources` with `event_seq >= k`.
               - Clone ALL **effective MVCC-visible memory rows anchored at `seq >= k` along `target`'s ancestor `LINE` CTE** PLUS **every competing effective MVCC-visible version (at ANY `anchor < k`) sharing the same `(memory_kind, key1, key2)` logical key as any cloned suffix memory**, plus their witnesses, `memory_sources`, `short_term_note_sources`, `memory_edges`, `memory_version_edges`, `arc_block_memberships`, `arc_version_sources`, `memory_auto_origins`, `memory_invalidations`, and `memory_extraction_spans`/`_events`/`_invalidations` overlapping `seq >= k` onto `F` with deterministic remapped physical IDs (`mem_clone_map`, `span_clone_map`), preserving exact original `created_rev`.
               - **Remap ALL Subtree-Owned Invalidations & Physical Dependency FKs Through `mem_clone_map` & `span_clone_map`**: for **EVERY story in `affected_subtree` (including direct reparented children `C` AND all deeper descendants!)**, remap `arc_blocks.arc_id` (`0002_memory_v1.sql:155`), `memory_invalidations.memory_id`, `memory_extraction_span_invalidations.span_id`, `memory_version_edges.(parent_id, child_id)`, `arc_block_memberships.(arc_id, block_id)`, `arc_version_sources.(arc_id, source_arc_id)`, `character_beliefs.origin_fact_id`, and `memory_generation_usages.memory_id` from `old_id -> new_id`.
               - Transactionally reparent every `C ∈ reparent_children` onto `F`: `UPDATE story SET parent_id = F WHERE id = C.id`.
            2. Stage `target`'s full effective suffix `seq >= k` (inherited positions `j ∈ [k..=target.fork_seq]` materialized with `synccont-<32hex>` + physical rows `seq >= k` WITH ALL dependents: `event_audience`, `event_swipes`, `event_version_ancestry`, `thread_events`, `memory_generation_usages`, AND `read_annotations` where `story_id = target AND event_seq >= k`).
            3. Delete ALL staged physical dependents (including `read_annotations` on `target` for `seq >= k`) AND `DELETE FROM event WHERE story_id = target AND seq >= k` (fires `event_fts_delete` & frees global `event.uid`).
            4. Clamp `read_progress.last_read_seq = min(last_read_seq, k - 1)` and `thread_read_states.last_read_seq = min(last_read_seq, k - 1)` on `target`.
            5. **Winning-UID Reservation, Canonical Alias Preservation & Non-Clobbering Request Routes (solves P0 #1 & #2)**:
               Insert staged suffix rows + ALL dependents (including `read_annotations` with deterministic remapped IDs) onto `F` (fires `event_fts_insert`):
               - Always compute `canonical_origin = sync_logical_identity(&row.uid, row.origin_uid.as_deref())` BEFORE re-aliasing so nested alias relocation NEVER loses original logical identity (solves P0 #2)!
               - In Case 1 edit mode at `seq == k`: use deterministic `det_conflict_uid(F, k, loser_first_div)` with `origin_uid = Some(canonical_origin)`.
               - For any relocated suffix row `j > k` (or Case 2 at `k`): if `row.uid ∈ reserved_winning_uids` OR already occupied elsewhere, assign deterministic `synccont-<32hex>` (`origin_uid = Some(canonical_origin)`); otherwise preserve `row.uid` and `row.origin_uid` directly!
               - For EVERY relocated row where `canonical_origin.starts_with("user:")` (solves P0 #1): first `UPDATE sync_request_routes SET current_story_id = ?F, current_seq = ?seq, updated_at = ?now WHERE current_story_id = ?target AND current_seq = ?seq AND request_uid = ?canonical_origin`, then `INSERT OR IGNORE INTO sync_request_routes(original_story_id, request_uid, current_story_id, current_seq, updated_at) VALUES(?target, ?canonical_origin, ?F, ?seq, ?now)` (NEVER replacing existing ownership!).
            6. **Immutable MVCC Retirement of Losing-Suffix Memories on `target` (including `user_override = 1`), Hook Invalidation & Watermarks**:
               - For EVERY `M ∈ losing_suffix_winners` captured in Step 1 (covering **BOTH `user_override = 1` AND `user_override = 0`**!), append an **immutable MVCC retirement version** on `target` anchored at divergence sequence `k` (`origin_seq = k` for `short_term_note`/`world_fact`/`character_belief`/`character_memory`, or `start_seq = k, end_seq = k` for `episode`/`arc`/`arc_block`, preserving `M.arc_id`, `M.arc_lineage_id`, `M.witness_key`, `M.lineage_id`, `M.tier`), with a fresh monotonic `retire_rev = bump_revision(tx)` (strictly greater than `F.fork_revision` and every pre-existing non-reparented child's `fork_revision`, so `F`'s clones AND historical fork visibility remain 100% intact, while future prefix forks with `fork_seq < k` exclude the `anchor = k` retirement row and preserve pre-divergence memories!), deterministic ID `syncretire-<24hex>`, `suppressed = 1`, `pinned = 0`, `user_override = 0`, `status = 'expired'` (`short_term_note`) or `'stale'` (all other kinds), and **ZERO** `memory_sources` / `short_term_note_sources`! Because winning `R` occupies `(target, k)` immediately after `relocate_suffix`, `target_tip >= k` always holds and `memory_core::list_authorized_memories` NEVER hits `EVENT_NOT_FOUND` even for `user_override = 1` rows!
               - Bump `target.cache_epoch += 1`, invoke `EventMutationHook` with fresh `bump_revision(tx)` for relocated seqs on `target`, and call complete-channel-union `recompute_all_watermarks` for `target` and `F` (resetting any channel removed by relocation to `0`).
          - **Case 1 — Same Logical Event Identity at `(target, k)` (solves P0 #5)**:
            Matches strictly when `L_phys` exists AND **`sync_logical_identity(&L_phys.uid, L_phys.origin_uid.as_deref()) == r_logical_id`** (NO loose `origin_uid`-only bypass — unequal physical shadow identities route cleanly through Case 2!), OR (`L_phys.is_none()` AND `E` exists with `E.uid == R.uid` and identical `version_hash`):
            - If `L_phys.is_none()` or `L_phys.purged == 1`: **No-op**.
            - Compare `L_phys` ancestry (`L_hist`, `L_hash`) vs `R` full ancestry (`R_hist`, `R.versionHash`):
              - `R.versionHash == L_hash` or `R.versionHash ∈ L_hist` → **No-op**.
              - `L_hash ∈ R_hist` → **Causal Fast-Forward** via `apply_synced_event_mutation` (keeps `L_phys.uid`, snapshots inheriting children, allocates fresh DB-wide `bump_revision(tx)`, invokes hooks before/after, merges full ancestry, updates swipes/audience, bumps `cache_epoch`).
              - Concurrent edit conflict (`S5-A`):
                - Compute `first_div_L = oldest hash in L_hist not in R_hist`, `first_div_R = oldest hash in R_hist not in L_hist`.
                - Smaller `first_div` wins `(target, k)`; larger is `loser_first_div`.
                - Deterministic conflict fork ID: `F = format!("syncfork-{}", hex(SHA-256(format!("edit\0{target}\0{k}\0{r_logical_id}\0{loser_first_div}")))[0..24])`.
                - **If `L` wins (`first_div_L < first_div_R`)**:
                  - If `F` ALREADY exists and holds a physical row at `(F, k)`: **set `active_target = F`, `diverged_this_pass = true`, and RECURSIVELY call `resolve_event_on_branch(tx, F, S_src, k, R)`**!
                  - Else:
                    1. Create `F` via `fork_story_with_deterministic_ids(tx, target, F, k - 1)` (`conflict_source_story_id = Some(target)` when `k == 1`).
                    2. Insert `R` at `(F, k)` with `uid = det_conflict_uid(F, k, loser_first_div)`, `origin_uid = Some(r_logical_id)`, full `R_hist`.
                    3. **Symmetric Inherited-Suffix Materialization (bounded by `MAX_MATERIALIZED_*`)**: if `S_src` is a child story with `S_src.fork_seq > k`, sparsely resolve and materialize any inherited position `j ∈ [k+1..=S_src.fork_seq]` where the incoming bundle has no physical event for `S_src` onto `(F, j)` (`synccont-<32hex>`, `origin_uid`, audience, deterministic swipes, usages, ancestry).
                    4. Record `sync_branch_routes`, set `active_target = F`, `diverged_this_pass = true`, record `sync_merge_records(kind='event_edit_conflict')`.
                - **If `R` wins (`first_div_R < first_div_L`)**:
                  - **Capture `let preserved_dest_uid = L_phys.uid.clone();` and `let preserved_dest_origin = L_phys.origin_uid.clone();` BEFORE relocation!**
                  - Compute `inherited_suffix = differing_inherited_suffix_positions(tx, S_src, target, k)` and `reserved = incoming_suffix_uids(k) ∪ inherited_suffix.uids()`!
                  - Run `evacuate_reserved_uids(tx, S_src, target, reserved)` across existing `syncfork-*` descendants FIRST!
                  - Ensure `F` exists via `fork_story_with_deterministic_ids(tx, target, F, k - 1)`.
                  - Run `relocate_suffix(tx, target, F, k, case1_edit_mode = true, reserved, expected_target_tip_after_win)` (allocating fresh deterministic `det_conflict_uid(F, k, first_div_L)` ONLY for the newly created losing branch `F`, and aliasing any suffix UID reserved by `reserved` on `F`!).
                  - Install winning `R` at `(target, k)` reusing **`preserved_dest_uid`** directly (with `origin_uid = preserved_dest_origin`), immediately materialize every differing inherited position `(j, remote_eff, det_uid) ∈ inherited_suffix` onto `(target, j)` (bounded by `MAX_MATERIALIZED_*`) and record `event_route_map[(S_src, j)] = (target, j)`, keep `active_target = target`, set **`won_on_current_branch = true`**, and record `sync_merge_records(kind='event_edit_conflict')`.
          - **Case 2 — Occupied by a DIFFERENT Logical Event `E` → Symmetric `S5` Auto-Fork (live OR purged `R`)**:
            - `event_rank(X) = (X.real_at_ms, X.origin_device_id.as_deref().unwrap_or(""), X.uid.as_str())`; smaller wins `(target, k)`.
            - Shared fork ID: `F = format!("syncfork-{}", hex(SHA-256(format!("diverge\0{target}\0{k}\0{}", Loser.uid)))[0..24])`.
            - Ensure `F` exists via `fork_story_with_deterministic_ids(tx, target, F, k - 1)` (ZERO copies of `1..=k-1` when `k > 1`; sibling root with `conflict_source_story_id = Some(target)` when `k == 1`).
            - If `E` wins: if `(F, k)` already holds an event, set `active_target = F`, `diverged_this_pass = true`, and recursively call `resolve_event_on_branch(tx, F, S_src, k, R)`; else insert `R` into `(F, k)` preserving **`R.uid` directly** (falling back to `det_cont_uid` ONLY if `R.uid` is physically occupied on another story, scrubbed if `R.purged == 1`), sparsely materialize any inherited positions `j ∈ [k+1..=S_src.fork_seq]` of `S_src` onto `F`, record `sync_branch_routes`, set `active_target = F`, `diverged_this_pass = true`.
            - If `R` wins: compute `inherited_suffix = differing_inherited_suffix_positions(tx, S_src, target, k)` and `reserved = {R.uid} ∪ incoming_suffix_uids(k) ∪ inherited_suffix.uids()`, run `evacuate_reserved_uids(tx, S_src, target, reserved)` FIRST, then run `relocate_suffix(tx, target, F, k, case1_edit_mode = false, reserved, expected_target_tip_after_win)`; install winning `R` at `(target, k)` preserving `R.uid` (falling back to deterministic alias only if `R.uid` is occupied elsewhere), immediately materialize every differing inherited position `(j, remote_eff, det_uid) ∈ inherited_suffix` onto `(target, j)` (bounded by `MAX_MATERIALIZED_*`) and record `event_route_map[(S_src, j)] = (target, j)`, keeping `active_target = target` and setting **`won_on_current_branch = true`**.
            - Insert deterministic `sync_merge_records(kind='auto_fork')`.
          - **Case 3 — Slot `(target, k)` is empty**:
            - Verify contiguity (`k == 1` OR effective event exists at `(target, k - 1)`). If gap → `SYNC_BUNDLE_INVALID`.
            - If `active_target != S_src` (routed continuation): materialize on `(target, k)` with `uid = if uid_unused(tx, &R.uid) { R.uid } else { det_cont_uid(target, k, r_logical_id) }`, `origin_uid = Some(r_logical_id)`, full `R_hist` (scrubbed if `R.purged == 1`).
            - Else if **`!won_on_current_branch`** AND `R.uid` exists on a known synced fork `F` of `S_src` at `seq == k` (NEVER overrides an established winning route! [solves P0 #5]): set `active_target = F`, `diverged_this_pass = true`, and recursively call `resolve_event_on_branch(tx, F, S_src, k, R)`.
            - Else if `R.uid` exists on an unrelated story or wrong `seq` → `SYNC_BUNDLE_INVALID`.
            - Else insert `R` into `(target, k)` preserving `R.uid` and full `R_hist` (scrubbed if `R.purged == 1`).
        - Record `event_route_map[(S_src, k)] = (mapped_story, k)`.
        - After finishing all events of `S_src`: clamp `story_library_links.zone1_cutoff_seq` against `tip_seq_including_deleted(tx, S_src)` & finalize its provenance (solves P0 #3), and if `!diverged_this_pass`, retire obsolete `sync_branch_routes` for `(remote_device_id, S_src)`.
   - **Step 4 — Shared Effective-Timeline Resolver & Authorization-Checked `read_annotations` (solves P0 #8)**:
     Define shared `resolve_effective_event_route(tx, event_route_map, story_id, seq)`: checks `event_route_map.get(&(story_id, seq))` first, falling back to `story_id`'s effective timeline (`winner(tx, story_id, seq)`) for fork-owned rows referencing inherited events (`seq <= child.fork_seq`, e.g., annotations copied by `surfaces.rs:403–421`, fork-owned memories, and extraction spans!). For each remote `read_annotation`, resolve `(mapped_story, event_seq)` via `resolve_effective_event_route`, verify an effective non-purged event exists AND `A.viewer_id` passes `read_view.rs:40–67` visibility rules on `mapped_story`, then merge via `sync_entity_provenance`.
   - **Step 5 — Commit Watermarks, Progress & Integrity**: upsert BOTH `sync_peer_watermarks` AND `sync_applied_bundles`, recompute `memory_extraction_watermarks` for touched stories, bump `story_meta.revision`, verify `PRAGMA foreign_key_check` is empty!

---

## 6. Unified Backup / Inspect / Restore (`crates/sync-core/src/backup.rs`)

### 6.1 Archive Formats (`SCBK` v1 & Streaming `SCBK` v2) & Authenticated KDF Manifest
- **`SCBK` v1 Binary Framing (`version = 1`, in-memory archives `<= 128 MiB`)**: `[magic: b"SCBK" (4B)] [version: u16 LE = 1 (2B)] [flags: u16 LE (bit0 = encrypted; bits 1..15 MUST be 0)] [manifest_len: u32 LE] [manifest_json: UTF-8] [payload_len: u64 LE] [payload_bytes]`.
- Exact length = `20 + manifest_len + payload_len` (0 trailing bytes!), `manifest.encrypted == ((flags & 1) != 0)`, `schemaVersion ∈ [1, 8]`.
- **Frozen Internal Archive Manifest (`BackupArchiveManifestV1`, JSON inside header, authenticated as AEAD AAD when encrypted)**:
  - `format_version: 1 | 2`, `schema_version: 8`, `database_id`, `source_restore_generation: u64` (`story_meta.restore_generation` at export — solves P0 #10!), `device_id`, `source_revision: i64`, `encrypted: bool`
  - Iff `encrypted == true`: `kdf: Some("argon2id")`, `kdf_memory_kib: Some(u32)` (`[65536, 262144]`), `kdf_iterations: Some(u32)` (`[3, 10]`), `kdf_parallelism: Some(u32)` (`[1, 4]`), `kdf_salt_b64: Some(String)` (decoded len `== 16`), `key_fingerprint: Some(String)` (16 lowercase hex). Iff `encrypted == false`, all 6 MUST be `None`.
  - `payload_sha256`, `people_count`, `stories_count`, `events_count`, `library_items_count`, `memory_items_count`, `blobs_count`, `exported_at_ms`.
- Decryption works on a fresh install with an **empty `SecretStore`** using `(user_passphrase, manifest.kdf_*)` + AAD = exact header + manifest bytes (v1) or header-hash-bound per-chunk AAD (v2).
- **Exact `SCBK` v1 → v2 Automatic Threshold**:
  - `export` computes the exact serialized `SCBK` v1 wire length before writing: for each `(sha256, size)` in `blobs`, `["blob",["<64hex>","<b64>"]]\n` is `81 + size.div_ceil(3) * 4` bytes; `v1_jsonl_len = jsonl.len() + sum_blob_lines`; `v1_manifest_len` is serialized from an exact prototype `BackupArchiveManifestV1` (`format_version = 1`, 64-hex `payload_sha256`, and exact Argon2id KDF fields when `encrypted`); `exact_v1_len = 12 + v1_manifest_len + 8 + v1_jsonl_len + (if encrypted { 47 } else { 0 })`.
  - `SCBK` v1 is retained whenever `exact_v1_len <= MAX_BACKUP_FILE_BYTES` (`128 MiB`), and streaming `SCBK` v2 (`version = 2`) is selected automatically ONLY when `exact_v1_len > 128 MiB`.
- **`SCBK` v2 Streaming Archive Extension (`version = 2`, archives up to `MAX_STREAMING_BACKUP_FILE_BYTES = 64 GiB`)**:
  - Header framing: `[magic: b"SCBK" (4B)] [version: u16 LE = 2 (2B)] [flags: u16 LE (0 or 1)] [manifest_len: u32 LE (<= V2_MAX_MANIFEST_BYTES = 64 KiB)] [manifest_json: UTF-8 (format_version = 2)] [payload_len: u64 LE] [record_stream]`, with exact file length `20 + manifest_len + payload_len <= 64 GiB` (0 trailing bytes).
  - Record stream inside `payload_len`: contiguous sequence of `[record_kind: u8] [chunk_len: u32 LE] [chunk_wire_bytes]`:
    - `1` (`V2_REC_JSONL`): non-empty UTF-8 DB JSONL slice (`4 MiB` export chunks), strictly preceding any `V2_REC_BLOB` record.
    - `2` (`V2_REC_BLOB`): raw binary blob record with plaintext `[64-byte lowercase ASCII hex sha256 || raw_blob_bytes]` (`raw_blob_bytes.len() <= MAX_BLOB_BYTES = 16 MiB`, zero Base64 expansion).
    - `3` (`V2_REC_EOF`): mandatory authenticated terminal `EOF` sentinel with empty plaintext at `consumed == payload_len` (defeating truncation and trailing-record splice attacks).
  - Per-chunk `XChaCha20-Poly1305` (`SCE2` `Kind::Backup`) AAD when `encrypted == true`: 41-byte `SHA-256(header || manifest) || record_index_u64_le || record_kind_u8` where `header || manifest = b"SCBK\x02\x00" || flags_le || manifest_len_le || manifest_json` and `record_index` increments monotonically (`0, 1, 2, ...`) across every record including `EOF`.
  - `manifest.payload_sha256` (v2): `hex(SHA-256("scbk-v2-payload\0" || jsonl_sha256_hex || "\n" || sorted_blobs("<sha256>:<byte_len_u64_le>\n")))`.
  - Symmetric JSONL & Incremental Caps:
    - `MAX_STREAMING_BACKUP_FILE_BYTES = 64 GiB`, `MAX_DB_JSONL_BYTES = 512 MiB`, `V2_MAX_LINE_BYTES = 36 MiB` (supporting valid `library_items` with up to `16 MiB` `data_json` + `16 MiB` `raw_json`, enforced identically on serialized rows in `append_line` during snapshot/export and on `pending_line` in `decode_v2`).
    - Before KDF or reading any payload record, `decode_v2` verifies all 6 manifest count fields (`people_count`, `stories_count`, `events_count`, `library_items_count`, `memory_items_count`, `blobs_count`) are `<= 100_000`.
    - On every `V2_REC_JSONL` record, `decode_v2` rejects empty chunks (`plain.is_empty()`) and enforces cumulative `decoded_jsonl_bytes <= MAX_DB_JSONL_BYTES` (`512 MiB`) via `checked_add` BEFORE scanning or inserting rows.
    - On every `V2_REC_BLOB` record, `decode_v2` verifies `seen_blobs.len() < manifest.blobs_count as usize` BEFORE inserting into `seen_blobs` or `blob_records`, preventing unbounded memory growth.
  - Open-Handle `BlobSource::StreamingV2` Staging: `decode_v2` verifies every blob's SHA-256 and byte length in a single streaming pass while indexing `(record_index, data_offset, chunk_len, hash, byte_len)` and retaining a cloned confined `File` handle, so `Archive::stage` seeks, re-authenticates (when encrypted), and stages blobs directly from the retained open handle without holding multi-gigabyte blob payloads in RAM or re-opening paths.
- Complete v1–v8 domain table coverage (ZERO secrets; `provider_profiles` scrubbed to `secret_ref=NULL, secret_bound_target=NULL`; includes `story.conflict_source_story_id` and `sync_request_routes`; excludes `budget_ledger`, `cache_diagnostics`, `held_drafts`/`_dispatches`/`_memory_usages`, task receipts, `scheduled_events`, `sync_device_config`, `sync_target_state`, `sync_peer_watermarks`, `sync_applied_bundles`, `sync_remote_blobs`, `backup_restore_rev_maps`, and FTS5 tables).

### 6.2 `StoryDbActor::vacuum_into`, Cancellation-Safe `MaintenanceGate` & Restore Protocol
1. **`StoryDbActor::vacuum_into(&self, dest: PathBuf)`**: Autocommit `VACUUM INTO ?1` outside any tx, pruning `<data_dir>/backups/story-pre-restore-*.db` to keep 5 newest.
2. **Operation-Wide & Cancellation-Safe `MaintenanceGate` (`src-tauri/src/story_store.rs`, solves P0 #11)**:
   - Wraps `Arc<tokio::sync::RwLock<()>>` + `Arc<AtomicU64>` mirror of `story_meta.restore_generation`.
   - **Dual-Guard Pattern for Multi-Stage Operations**: Every domain write IPC (Phases 1–6), multi-stage task admission (`generate_start_v1`, `memory_extract_start_v1`, `memory_compress_start_v1`, `schedule_evaluate_and_enqueue_v1`, `sync_start_v1`, `task_submit_v1`, `task_resume_v1`), scheduler claim, `backup_restore_v1(mode = Merge)`, and active executor acquires an **operation-wide shared read guard `_op_guard = gate.read_owned().await`** held from start through final commit/admission (including across `vacuum_into` + blob staging + DB commit in `mode = Merge`!), AND acquires an **additional shared read guard (`_job_guard = gate.read_owned().await`) moved INTO each `StoryDbActor` job closure** so even if the caller future is dropped mid-flight, the actor job stays fenced until completion while `_op_guard` prevents `'replace'` from interleaving between multi-stage steps!
   - Backward-compatible private task envelopes: `spec_version = 1` unchanged for `restore_generation == 1`; private `PersistedTaskEnvelopeV2` (`spec_version = 2`) for `restore_generation > 1`; private `SyncRunTaskSpecV1` for `sync_run_v1`. Both `task_resume_v1` and all domain executors verify `captured_gen == current_restore_generation` (`RESTORE_GENERATION_MISMATCH`).
3. **`backup_restore_v1(mode = Replace)`**:
   1. Validate confinement, `confirmReplace == true`, decrypt/authenticate header+manifest AAD, verify KDF bounds, hashes, counts, and JSONL before locking.
   2. Acquire exclusive `MaintenanceGate::try_write()` (`RESTORE_BLOCKED_ACTIVE_TASKS`), confirm `active_workers == 0 && pending_count == 0` and snapshot has 0 `Pending`/`Running` tasks.
   3. Run `store.db.vacuum_into(pre_restore_path).await?` (autocommit!) and stage verified backup blobs into `<data_dir>/blobs/`.
   4. Run `store.db.execute_control_write_with_post_commit(tx_fn, post_commit_fn)` moving the exclusive write guard + `Arc<AtomicU64>` mirror into the actor job:
      - Preserve `budget_ledger`, ledger-referenced `provider_profiles`, `story_meta` row `id=1`, `sync_device_config.device_id`, `sync_target_state` key pins, and **permanent `sync_peer_watermarks`**.
      - Clear `sync_applied_bundles`, `sync_remote_blobs`, `sync_request_routes`, `backup_restore_rev_maps`, reset `sync_target_state.last_pushed_logical_digest = NULL, last_pushed_bundle_version_tag = NULL` & `sync_device_config.last_sync_*`, delete transient receipts/drafts/schedules/diagnostics + domain tables in FK-safe reverse order (assert `event_body_fts` & `event_fts_map` empty!).
      - Upsert scrubbed `provider_profiles` (`INSERT ... ON CONFLICT(id) DO UPDATE ... secret_ref=NULL, secret_bound_target=NULL`; ledger-referenced profiles absent from backup scrubbed to `enabled=0`) and `UPDATE budget_policy ... WHERE id=1`.
      - Insert all remaining restored tables in FK-safe topological order (preserving original `created_rev` & `story.fork_revision`; triggers rebuild FTS5!).
      - Set `story_meta.revision = max(old_revision + 1, restored_max_rev + 1)`, `story_meta.restore_generation = old_gen + 1`, verify `PRAGMA foreign_key_check` is empty!
      - In `post_commit_fn` (actor thread, post-commit, immune to cancellation): `restore_gen_mirror.store(new_gen, Ordering::SeqCst)`.
4. **`backup_restore_v1(mode = Merge)` (Compatibility-Gated, Local-Winner-Preserving & Idempotent MVCC Merge — solves P0 #9 & #10)**:
   1. Validate archive completely BEFORE locking.
   2. Acquire **operation-wide `MaintenanceGate` shared read guard `_op_guard`** FIRST (prevents `'replace'` from intervening between `vacuum_into` and commit), then run `store.db.vacuum_into(pre_restore_path).await?`, stage blobs, and execute `StoryDbActor::execute_write` (moving an additional cloned `_job_guard` into the actor closure) merging `people`, `library_items`, `stories`, `events`, `surfaces`, `read_annotations` via §5.4 + inserting missing scrubbed `provider_profiles`.
   3. **Compatibility-Gated, Effective-Validity-Checked & Local-Winner-Preserving Memory Merge (solves P0 #7 & #8)**:
      - Translate distinct `source_rev` values in ascending order via `backup_restore_rev_maps(manifest.databaseId, manifest.sourceRestoreGeneration, source_rev -> local_rev)`.
      - Maintain `accepted_ids: HashMap<(MemoryKind, backup_id), local_id>`.
      - Use shared **`resolve_effective_event_route(tx, event_route_map, backup_story_id, seq)`** across ALL memory tables and extraction spans — including explicit `memory_sources`/`short_term_note_sources`, inherited events on forks, AND implicit `origin_seq` anchors for source-free manual `short_term_notes` (`crates/memory-core/src/write.rs:64–89`), `world_facts`, `character_beliefs`, and `character_memories` (`origin_seq == 0` manual rows map directly to `target_story`!) (solves P0 #8).
      - Insert backup memory rows in strict FK dependency order (`short_term_notes`, `episodes`, `world_facts` strictly BEFORE `character_beliefs`, `character_memories`, `arcs` strictly BEFORE `arc_blocks`) **ONLY WHEN ALL FOUR hold**:
        1. ALL resolved source/anchor seqs of the row map consistently to `target_story`'s effective timeline (no cross-divergence split) AND EVERY source/anchor seq (`> 0`) satisfies `event_version_compatible(tx, target_story, seq, backup_event_hash)` (local effective event exists, `purged == 0`, matching `version_hash`).
        2. Every required parent (`arc_blocks.arc_id`, `arc_version_sources.source_arc_id`) was accepted (for `character_beliefs.origin_fact_id`, remap through `accepted_ids` or set `NULL` if referenced `world_fact` was skipped).
        3. **Per-Key Backup Effective Winner Gate**: evaluate backup validity **PER LOGICAL KEY `(target_story, memory_kind, key1, key2)`** BEFORE admitting ANY version of that key! Determine the backup's highest-`created_rev` effective winner `W_backup` for `(target_story, memory_kind, key1, key2)` (checking `W_backup.status`, `W_backup.suppressed`, backup `memory_invalidations` at `created_rev >= W_backup.created_rev`, **AND whether `W_backup` itself passes Conditions 1 & 2 — full source/anchor consistent routing, `event_version_compatible`, and required parent acceptance!**). If **`W_backup` fails Condition 1 or Condition 2**, OR (when a valid active local winner ALREADY exists for `(target_story, memory_kind, key1, key2)`) `W_backup` is invalidated, stale, expired, or suppressed → **SKIP THE ENTIRE backup version history for that logical key** (never admitting an older precursor version whose superseding `W_backup` was suppressed or incompatible, and never letting a precursor displace a valid local winner!).
        4. **Per-Key Local-Winner Precedence Guard**: if a valid active local winner ALREADY exists for `(target_story, memory_kind, key1, key2)` with `local_winner.updated_at >= W_backup.updated_at` (or exact `mapped_id` already exists), skip inserting the superseded/duplicate backup key history (recording `mapped_id -> existing_local_id` for any already-present `mapped_id`). Otherwise admit the key's compatible backup versions in ascending `created_rev` order (guaranteed to terminate at `W_backup`)!
      - Insert ALL dependent rows (`*_witnesses`, `*_sources`, `arc_version_sources`, `arc_block_memberships`, `memory_sources`, `memory_edges`, `memory_version_edges`, `memory_auto_origins`, backup `memory_invalidations`) via `INSERT OR IGNORE` (using persisted `local_rev`) **filtered strictly against `accepted_ids` and existing local `person_id`/`story_id`**!
      - Insert `memory_extraction_spans` (plus `_events` & `_invalidations`) ONLY for spans whose events resolve consistently via `resolve_effective_event_route` AND satisfy `event_version_compatible`; suppress incompatible spans and suppress `memory_generation_usages` for any purged or locally edited event!
   4. **Watermarks & Integrity**:
      - Preserve existing local `story.fork_revision`; newly imported forks get translated `local_rev`. Recompute `memory_extraction_watermarks` via complete-channel-union `recompute_all_watermarks` for touched stories, verify `PRAGMA foreign_key_check` is empty!

---

## 7. Frozen Phase 6 IPC v1 Contract (Authoritative Rust DTOs & 10 Commands)

All 10 commands are registered in `src-tauri/src/ipc/mod.rs` + `.typ::<SyncRunOutcomePayloadV1>()` and exported via `cargo run --bin export-bindings` to `src/lib/bindings.ts` (0-diff enforced). All 64-bit timestamps, sequence numbers, and file byte lengths crossing JS use decimal `String` encoding matching Phases 0–5; bounded counts (`<= 100_000`) and single-blob byte lengths (`<= 16 MiB`) use `u32`.

### 7.1 Frozen Rust DTOs (`src-tauri/src/ipc/phase6_contract.rs`)

```rust
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncTargetKindV1 {
    None,
    Folder,
    GoogleDrive,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncRunModeV1 {
    Full,
    PushOnly,
    PullOnly,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncMergeKindV1 {
    AutoFork,
    EventEditConflict,
    EntityLwwResolved,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SyncConflictActionV1 {
    MarkResolved,
    KeepOriginalSoftDeleteFork,
    KeepForkSoftDeleteOriginal,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackupRestoreModeV1 {
    Merge,
    Replace,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatusV1 {
    pub device_id: String,
    pub target_kind: SyncTargetKindV1,
    pub folder_path: Option<String>,
    pub drive_client_id: Option<String>,
    pub drive_account_hint: Option<String>,
    pub has_passphrase: bool,
    pub has_drive_token: bool,
    pub key_fingerprint: Option<String>,
    /// Decimal i64 Unix epoch milliseconds.
    pub last_sync_at_ms: Option<String>,
    pub last_sync_status: String,
    pub last_sync_error: Option<String>,
    pub local_blob_count: u32,
    pub unresolved_conflict_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncConfigureInputV1 {
    pub target_kind: SyncTargetKindV1,
    pub folder_path: Option<String>,
    pub drive_client_id: Option<String>,
    pub drive_account_hint: Option<String>,
    /// Optional E2EE passphrase (stored ONLY in OS SecretStore; omitted = keep existing).
    pub passphrase: Option<String>,
    /// Optional Google Drive OAuth token JSON (stored ONLY in OS SecretStore; omitted = keep existing).
    pub drive_token_json: Option<String>,
    pub clear_passphrase: Option<bool>,
    pub clear_drive_token: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncStartInputV1 {
    pub request_id: String,
    pub mode: SyncRunModeV1,
    /// Must be explicitly `Some(true)` to initialize an empty remote target's `meta/sync_meta.json`.
    pub allow_initialize_remote: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncRunOutcomePayloadV1 {
    pub sync_run_id: String,
    pub target_kind: SyncTargetKindV1,
    pub mode: SyncRunModeV1,
    pub pushed_bundle_sha256: Option<String>,
    pub blobs_uploaded: u32,
    pub blobs_downloaded: u32,
    pub bundles_applied: u32,
    pub idempotent_skips: u32,
    pub events_merged: u32,
    pub auto_forks_created: u32,
    pub edit_conflicts_recorded: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub completed_at_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncListConflictsInputV1 {
    pub story_id: Option<String>,
    pub unresolved_only: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncMergeRecordV1 {
    pub id: String,
    pub sync_run_id: String,
    pub kind: SyncMergeKindV1,
    pub story_id: String,
    pub fork_story_id: Option<String>,
    /// Decimal i64 sequence number when applicable.
    pub fork_seq: Option<String>,
    pub remote_device_id: String,
    pub event_uid: Option<String>,
    pub details_json: String,
    pub resolved: bool,
    /// Decimal i64 Unix epoch milliseconds.
    pub resolved_at: Option<String>,
    /// Decimal i64 Unix epoch milliseconds.
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SyncResolveConflictInputV1 {
    pub conflict_id: String,
    pub action: SyncConflictActionV1,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobPutInputV1 {
    pub mime_type: String,
    pub data_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobRecordV1 {
    pub sha256: String,
    pub mime_type: String,
    pub byte_len: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobGetInputV1 {
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobDataV1 {
    pub sha256: String,
    pub mime_type: String,
    pub byte_len: u32,
    pub data_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupExportInputV1 {
    pub dest_path: String,
    /// Optional passphrase for E2EE XChaCha20-Poly1305 encryption of the backup file.
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupExportResultV1 {
    pub path: String,
    pub archive_sha256: String,
    /// Decimal u64 archive byte length.
    pub byte_len: String,
    pub encrypted: bool,
    pub schema_version: u32,
    pub people_count: u32,
    pub stories_count: u32,
    pub events_count: u32,
    pub library_items_count: u32,
    pub memory_items_count: u32,
    pub blobs_count: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub exported_at_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupInspectInputV1 {
    pub source_path: String,
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifestV1 {
    pub format_version: u32,
    pub schema_version: u32,
    pub database_id: String,
    pub device_id: String,
    pub encrypted: bool,
    pub key_fingerprint: Option<String>,
    pub payload_sha256: String,
    pub people_count: u32,
    pub stories_count: u32,
    pub events_count: u32,
    pub library_items_count: u32,
    pub memory_items_count: u32,
    pub blobs_count: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub exported_at_ms: String,
    pub valid: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreInputV1 {
    pub source_path: String,
    pub passphrase: Option<String>,
    pub mode: BackupRestoreModeV1,
    pub confirm_replace: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreResultV1 {
    pub mode: BackupRestoreModeV1,
    pub pre_restore_backup_path: String,
    pub people_restored: u32,
    pub stories_restored: u32,
    pub events_restored: u32,
    pub library_items_restored: u32,
    pub memory_items_restored: u32,
    pub blobs_restored: u32,
    pub auto_forks_created: u32,
    /// Decimal i64 Unix epoch milliseconds.
    pub restored_at_ms: String,
}
```

### 7.2 Frozen 10 IPC v1 Command Signatures (`src-tauri/src/ipc/phase6_commands.rs`)
1. `pub async fn sync_get_status_v1(state: State<'_, AppState>) -> Result<SyncStatusV1, IpcErrorV1>`
2. `pub async fn sync_configure_v1(state: State<'_, AppState>, input: SyncConfigureInputV1) -> Result<SyncStatusV1, IpcErrorV1>`
3. `pub async fn sync_start_v1(state: State<'_, AppState>, input: SyncStartInputV1) -> Result<TaskRecordV1, IpcErrorV1>`
4. `pub async fn sync_list_conflicts_v1(state: State<'_, AppState>, input: SyncListConflictsInputV1) -> Result<Vec<SyncMergeRecordV1>, IpcErrorV1>`
5. `pub async fn sync_resolve_conflict_v1(state: State<'_, AppState>, input: SyncResolveConflictInputV1) -> Result<SyncMergeRecordV1, IpcErrorV1>`
6. `pub async fn blob_put_v1(state: State<'_, AppState>, input: BlobPutInputV1) -> Result<BlobRecordV1, IpcErrorV1>`
7. `pub async fn blob_get_v1(state: State<'_, AppState>, input: BlobGetInputV1) -> Result<BlobDataV1, IpcErrorV1>`
8. `pub async fn backup_export_v1(state: State<'_, AppState>, input: BackupExportInputV1) -> Result<BackupExportResultV1, IpcErrorV1>`
9. `pub async fn backup_inspect_v1(state: State<'_, AppState>, input: BackupInspectInputV1) -> Result<BackupManifestV1, IpcErrorV1>`
10. `pub async fn backup_restore_v1(state: State<'_, AppState>, input: BackupRestoreInputV1) -> Result<BackupRestoreResultV1, IpcErrorV1>`

### 7.3 Error Codes
`SYNC_NOT_CONFIGURED`, `SYNC_IN_PROGRESS`, `SYNC_CONFIG_CHANGED`, `SYNC_REMOTE_NOT_INITIALIZED`, `SYNC_INIT_CONFLICT`, `SYNC_META_MISSING`, `SYNC_QUOTA_CONTINUE`, `SYNC_PASSPHRASE_REQUIRED`, `SYNC_PASSPHRASE_MISMATCH`, `SYNC_REKEY_NOT_SUPPORTED`, `SYNC_DECRYPT_FAILED`, `SYNC_CRYPTO_POLICY_VIOLATION`, `SYNC_ROLLBACK_DETECTED`, `SYNC_GENERATION_CONFLICT`, `SYNC_UNSAFE_PATH`, `SYNC_TARGET_NOT_FOUND`, `SYNC_MISSING_BLOB`, `SYNC_BLOB_INTEGRITY_FAILED`, `SYNC_BUNDLE_INVALID`, `SYNC_REMOTE_ERROR`, `SYNC_CONFLICT_NOT_FOUND`, `BLOB_TOO_LARGE`, `BLOB_INVALID_HASH`, `BLOB_NOT_FOUND`, `BLOB_CORRUPTED`, `BACKUP_INVALID`, `BACKUP_PASSPHRASE_REQUIRED`, `RESTORE_BLOCKED_ACTIVE_TASKS`, `RESTORE_GENERATION_MISMATCH`, `VALIDATION_ERROR`, `STORY_STORE_UNAVAILABLE`, `TASK_ENGINE_UNAVAILABLE`.

### 7.4 `SyncRunExecutor`, Serialization & Atomic Finalization
1. Registered in `src-tauri/src/generation.rs::initialize` with `task_type = "sync_run_v1"`.
2. Acquires `MaintenanceGate` shared read guard + `store.sync_run_lock` (selecting with `ctx.cancel_token().cancelled()`). Verifies `spec.config_generation == current.config_generation`, `spec.target_key == current.target_key`, and `spec.restore_generation == current_restore_generation`.
3. Runs handshake, blob pre-upload/repair (`ctx.authorize_dispatch().await?` before first write), pre-publish meta barrier, bundle push, pull & blob pre-download OUTSIDE `AttemptFinalizeCoordinator`.
4. **Atomic Finalization Critical Section**:
   ```rust
   let _guard = store.coordinator.lock(&task.id).await;
   if ctx.is_cancelled() {
       return Ok(ExecutorOutcome::Cancelled);
   }
   // Verify live Running attempt ownership, config_generation, and restore_generation!
   let result_json = db.execute_control_write(move |tx| commit_sync_merges_and_receipt(tx, ...)).await?;
   ctx.hit_failpoint("after_sync_receipt");
   ctx.finalize_completed_now(result_json).await.map_err(|e| Domain(e.code()))?;
   Ok(ExecutorOutcome::AlreadyFinalized)
   ```
5. `guard_transition` (`task_cancel_v1`/`task_resume_v1`) locks `store.coordinator.lock(task_id)`, checks `sync_job_receipts` verified against authoritative `task_type == "sync_run_v1"`, and promotes via `mgr.reconcile_receipt_to_completed`; startup `initialize()` promotes all durable `sync_job_receipts`.

---

## 8. Mandatory Automated Test Suite (Phase 6 Exit Gate)

1. **Crypto, Bare-UUID Secrets, Authenticated Backup KDF & Fail-Closed Drive Init**:
   - `XChaCha20-Poly1305` + `Argon2id` round-trip, KDF downgrade rejection, AAD swap rejection, encrypted backup manifest KDF/salt validation & restore on a fresh install with an **empty `SecretStore`**, manifest tamper & trailing-byte rejection, bare-UUID `PlatformSecretStore` compatibility, `SYNC_REMOTE_NOT_INITIALIZED`, `SYNC_META_MISSING`, `SYNC_REKEY_NOT_SUPPORTED`, target switch `A → B → A`, `SYNC_IN_PROGRESS`, `SYNC_CONFIG_CHANGED`, and Drive fail-closed `SYNC_INIT_CONFLICT` whenever duplicate `meta/sync_meta.json` entries exist (0 deletions, 0 publications).
2. **Handle-Relative Confinement, Quotas, Chunked Ancestry & Version-Bound Blob/Bundle Repair (`S5-A`)**:
   - Protected `<data_dir>` overlap rejection, symlink/Windows-reparse rejection, Windows `FileRenameInfo` (`ReplaceIfExists=FALSE/TRUE`) handle-relative publication, cumulative quotas (`64` devices, `64 MiB` bundles, `1_000` blobs, `128 MiB` blobs, `MAX_FORK_CHAIN_DEPTH=64`, `50_000` materialized events / `64 MiB` materialized bytes), chunked resumable ancestry (`> 256` edits, `sync_blobs` pre-registration before `sync_remote_blobs`, monotonic `sync_peer_watermarks` persisted before returning on `SYNC_QUOTA_CONTINUE`, `SYNC_MISSING_BLOB`, `SYNC_BLOB_INTEGRITY_FAILED`, or idempotent skip while keeping domain tables untouched!), decoded length mismatch rejection, fault-injected blob upload abort before bundle publish, corrupted remote blob & corrupted/rolled-back remote device bundle repaired via `version_tag` mismatch even on unchanged `logicalDigest`, missing/corrupt pull rollback (0 domain DB writes).
3. **Bidirectional `S5`/`S5-A` Convergence, Reparenting, Shadows, Route-Preserving Purge & Request Idempotency**:
   - Full bidirectional 2-device `S5` convergence across 2+ rounds (`S` winner + `F` loser, symmetric physical UIDs in both directions, ZERO copies of `seq=1`, 0-change re-syncs, continuation `seq=3, 4` on `F` without global UID collision or stale FTS5).
   - **Suffix relocation child reparenting & dependency hygiene**: existing child fork at `fork_seq >= k` is atomically reparented onto `F` so `forkEventUid` remains exportable; `user:{request_id}` generation deduplication (`find_user_event_for_request`) survives relocation; old `read_annotations` at `seq >= k` move to `F` (never attaching to replacement events on `target`).
   - **Idempotent-skip & quota-continue watermark advance**: unchanged-digest gen 3 AND quota-continued gen 3 advance `sync_peer_watermarks` from 1 → 3 so replaying gen 2 fails with `SYNC_ROLLBACK_DETECTED`.
   - **Symmetric inherited-suffix materialization**: BOTH remote-winner AND local-winner paths materialize inherited positions `k+1..=fork_seq` onto conflict fork `F` so appended `seq > fork_seq` stays contiguous with 0 gaps.
   - **Newly imported child historical prefix & shadowed local parent**: importing child `C` (referencing inherited `u`) onto a local parent that materialized `shadow-*` at `fork_seq` resolves cleanly and materializes `C`'s historical rev-1 shadow without conflating independent shadows.
   - **Purged child `shadow-*` Case 0 pre-check & route-preserving purge**: incoming purged `shadow-*` installs scrubbed tombstone on child via Case 0 (with grandchild snapshot & hooks) without erasing ancestor (`story.rs:106–123`); purging an identity present on both `S` and `F` keeps `active_target` on `S` while discarding live events matching a purged losing `F` switches `active_target` to `F`.
   - **Recursive remote-winner inside existing conflict fork**: preserves destination branch's deterministic alias (0 `UNIQUE(event.uid)` collision).
   - `seq=1` sibling conflict root (`conflict_source_story_id`) topological ordering; explicit `SyncEntityProvenanceWire`, `castMembers` merged before `story_threads`/`events` (`require_cast()` passes), lorebook unbinding tombstones, `story.deleted_at`, `tip_seq_including_deleted`, and migration-seeded `sync_device_config` singleton.
4. **Google Drive `appDataFolder` Mock**:
   - Loopback mock verifying `Policy::none()`, resumable `Location` URL validation, serialized RFC 6749 §6 401 refresh preserving omitted `refresh_token` + CAS bare-UUID rotation, `version_tag` blob & bundle repair, fail-closed `SYNC_INIT_CONFLICT` on duplicate `meta/sync_meta.json`, and 2-device E2EE sync.
5. **Backup, Autocommit `VACUUM INTO`, Restore, `MaintenanceGate` & Sync Durability**:
   - Plaintext & encrypted `.scbackup` (`merge` + `replace`) covering ALL v1–v8 tables: repeated `merge` uses `(source_database_id, source_restore_generation, source_rev)` in `backup_restore_rev_maps` (no aliasing across replaced histories, 0 duplicate rows on replay!), skips incompatible backup memories/spans/usages cleanly without hiding valid local winners or requiring synthetic invalidations, remaps `character_beliefs.origin_fact_id` through `accepted_ids` (nulling skipped facts!), and never advances watermarks over locally edited/purged events!
   - `replace` upserts ledger-referenced `provider_profiles` & singleton `budget_policy` while preserving `budget_ledger` AND permanent `sync_peer_watermarks`, creates autocommit `story-pre-restore-*.db`, rebuilds FTS5, passes `PRAGMA foreign_key_check`.
   - Operation-wide & cancellation-safe `MaintenanceGate` (merge restore holds shared guard from before `vacuum_into` through commit; multi-stage admission holds op-wide guard + actor job guard); generation-1 pre-v8 task fingerprint unchanged; post-restore stale resume rejected with `RESTORE_GENERATION_MISMATCH`.
   - Sync durability races: crash at `after_sync_receipt` promotes to `Completed`; cancellation vs `finalize_completed_now` never leaves a receipt on a `Cancelled` task.
   - Secret scrubbing proof + Legacy DB upgrade matrix (`v1/v3/v4/v5/v6/v7 → v8`).
6. **Contract & Cross-Platform Gates**:
   - `phase6_golden_contract_fixtures_deserialize_strictly` + `committed_bindings_match_exported_contract` (0-diff).
   - `cargo test --workspace`, `--features phase0-fault-inject`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings).
   - `pnpm check`, `pnpm test:run`, Windows release + `smoke-empty-shell.ps1` (4/4), Android `aarch64` release APK.
