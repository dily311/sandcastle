# Sandcastle v3 — Phase 5 Canonical Multi-Surface Channels, Era Skins, ReadView & Proactive Schedule Contract (Agent-to-Agent Spec — Rev 5)

> **Baseline**: Phase 4 PASS (`b41f1f90`, Rust 127/127, fault-inject 130/130, clippy 0 warnings, Vitest 52/52, Windows release smoke 4/4, Android arm64 APK PASS, live `gemini-3-flash-preview` extraction/compression/0-call reuse PASS).
> **Rule**: All Phase 0 (10), Phase 1 (22), Phase 2 (5), Phase 3 (10), and Phase 4 (8) = 55 IPC commands, `story.db` migrations `1..=6`, `tasks.db` schema, and all Phase 0–4 stability/security/privacy/budget/cache/memory invariants MUST remain 100% backward-compatible with zero regression (with migration assertions updated to v7 alongside retained standalone v3→v4 / v4→v5 / v5→v6 tests).

---

## 1. Workspace Crate DAG (Strictly Acyclic!)

```
Cargo.toml workspace members (no new crates required):
  - crates/task-core       (UNTOUCHED in Phase 5)
  - crates/tavern          (add pure-Rust bounded `StreamingSurfaceFilter` + `<sms to="...">` / `<letter to="...">` extractor suppressing tag bodies before progress emission; ZERO workspace crate deps!)
  - crates/story-core      (add SURFACES_MIGRATION 0007_surfaces_schedule_v1.sql [id=7] rebuilding event/threads/held_drafts with expanded channel CHECK under guarded FK-rebuild migration mode, story_cast, canonical participant-scoped threads & viewer-scoped thread_read_states, read_annotations/progress with winner & rev validation, character_routines with immutable precedence_key, proactive_policies, scheduled_events with unique active wake index, proactive_job_receipts, pure schedule evaluator, v7-guarded CoW/fork/purge/held_draft_dispatches integration; ZERO dep on memory/provider/task/tavern)
  - crates/memory-core     (UNTOUCHED DAG; respects new surface channels transparently)
  - crates/provider-core   (UNTOUCHED DAG; uses existing `"proactive_contact"` call_kind in budget_ledger)
  - src-tauri              (Composition root: registers migrations 1..=7, expands channel validation in generation.rs & memory_jobs.rs, chains StreamingSurfaceFilter before report_progress, wires S3 authorized `<sms>`/`<letter>` atomic cross-channel commit + held_draft_dispatches, wires S2 destination-audience-validated dynamic Zone 2 handoff context, registers ProactiveDeliverExecutor with claim-first admission, AttemptFinalizeCoordinator serialization, GenerationSnapshot conflict check, startup reconciliation & zero auto-retries, wires 12 new Phase 5 IPC v1 commands)
```

- Every non-test crate root retains `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`.

---

## 2. Schema Migration `0007_surfaces_schedule_v1.sql` (`story.db`, schema v6 → v7)

Registered as `story_core::SURFACES_MIGRATION` (`id: 7, name: "0007_surfaces_schedule_v1"`, `needs_fk_rebuild: true`) and included in `StoryStore::open_file` (`[1, 2, 3, 4, 5, 6, 7]`).

### 2.1 Guarded Table Rebuild for Expanded Channel Predicate (`event`, `threads`, `held_drafts`)
- **Expanded channel predicate** (enforced identically in SQLite `CHECK`, `story_core::validate_channel`, `generation.rs:131`, and `memory_jobs.rs:87`):
  ```sql
  channel IN ('scene', 'feed')
  OR channel GLOB 'dm:?*'
  OR channel GLOB 'group:?*'
  OR channel GLOB 'call:?*'
  OR channel GLOB 'board:?*'
  OR channel GLOB 'letter:?*'
  OR channel GLOB 'notice:?*'
  ```
- **Safe FK-guarded table rebuild in `crates/story-core/src/actor.rs`**:
  - For migrations marked `needs_fk_rebuild: true` (migration 7 ONLY; migrations 1..=6 remain unchanged):
    1. Outside the transaction, execute `PRAGMA foreign_keys = OFF; PRAGMA legacy_alter_table = ON;` (wrapped in a drop guard that UNCONDITIONALLY restores `PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;` on BOTH success and error!).
    2. Open `BEGIN IMMEDIATE` tx; rebuild `event`, `threads`, and `held_drafts` via `CREATE TABLE *_v7 ...; INSERT INTO *_v7 SELECT ... FROM *; DROP TABLE *; ALTER TABLE *_v7 RENAME TO *;` preserving ALL rows, columns, defaults, and foreign-key definitions!
    3. Recreate ALL dropped indexes (`idx_event_actor`, `idx_held_drafts_story`) and ALL 3 FTS5 triggers (`event_fts_insert`, `event_fts_update`, `event_fts_delete`) verbatim!
    4. Run `PRAGMA foreign_key_check` BEFORE `tx.commit()` (aborting on any violation!) and commit; then drop guard immediately restores `PRAGMA foreign_keys = ON; PRAGMA legacy_alter_table = OFF;`.

### 2.2 New Phase 5 Tables in `0007_surfaces_schedule_v1.sql`
```sql
-- Authoritative per-story authorized cast (prevents cross-story/cross-persona recipient spoofing!).
CREATE TABLE story_cast (
    story_id TEXT NOT NULL REFERENCES story(id),
    person_id TEXT NOT NULL REFERENCES person(id),
    added_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, person_id)
) WITHOUT ROWID;
CREATE INDEX idx_story_cast_person ON story_cast(person_id);

-- Backfill existing story participants into story_cast.
INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at)
SELECT id, persona_id, created_at FROM story WHERE persona_id IS NOT NULL;
INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at)
SELECT story_id, actor_id, real_at_ms FROM event WHERE actor_id IS NOT NULL;
INSERT OR IGNORE INTO story_cast(story_id, person_id, added_at)
SELECT story_id, person_id, 0 FROM event_audience;

CREATE TABLE story_era_settings (
    story_id TEXT PRIMARY KEY NOT NULL REFERENCES story(id),
    era_skin TEXT NOT NULL DEFAULT 'modern' CHECK (era_skin IN ('modern', 'historical_letter', 'fantasy_scroll', 'scifi_comm')),
    custom_labels_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(custom_labels_json)),
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE story_threads (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (
        channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
        OR channel GLOB 'board:?*' OR channel GLOB 'letter:?*' OR channel GLOB 'notice:?*'
    ),
    surface_kind TEXT NOT NULL CHECK (surface_kind IN ('dm', 'group', 'call', 'board', 'letter', 'notice')),
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    participant_ids_json TEXT NOT NULL CHECK (json_valid(participant_ids_json) AND json_type(participant_ids_json) = 'array'),
    muted INTEGER NOT NULL DEFAULT 0 CHECK (muted IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    UNIQUE (story_id, channel)
);
CREATE INDEX idx_story_threads_story ON story_threads(story_id, deleted_at, updated_at DESC);

-- Viewer-scoped read state per thread (NEVER shared unread_count across different viewers!).
CREATE TABLE thread_read_states (
    story_id TEXT NOT NULL REFERENCES story(id),
    thread_id TEXT NOT NULL REFERENCES story_threads(id) ON DELETE CASCADE,
    viewer_id TEXT NOT NULL REFERENCES person(id),
    last_read_seq INTEGER NOT NULL DEFAULT 0 CHECK (last_read_seq >= 0),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, thread_id, viewer_id)
) WITHOUT ROWID;

CREATE TABLE held_draft_dispatches (
    draft_id TEXT NOT NULL REFERENCES held_drafts(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK (position >= 0),
    surface_kind TEXT NOT NULL CHECK (surface_kind IN ('sms', 'letter')),
    target_channel TEXT NOT NULL CHECK (target_channel GLOB 'dm:?*' OR target_channel GLOB 'letter:?*'),
    sender_id TEXT NOT NULL REFERENCES person(id),
    recipient_id TEXT NOT NULL REFERENCES person(id),
    body TEXT NOT NULL,
    PRIMARY KEY (draft_id, position)
) WITHOUT ROWID;

CREATE TABLE read_annotations (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    viewer_id TEXT NOT NULL REFERENCES person(id),
    event_seq INTEGER NOT NULL CHECK (event_seq > 0),
    event_rev INTEGER NOT NULL CHECK (event_rev >= 1),
    kind TEXT NOT NULL CHECK (kind IN ('highlight', 'bookmark', 'note')),
    start_offset INTEGER CHECK (start_offset IS NULL OR start_offset >= 0),
    end_offset INTEGER CHECK (end_offset IS NULL OR (start_offset IS NOT NULL AND end_offset > start_offset)),
    color TEXT NOT NULL DEFAULT 'amber',
    note TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER
);
CREATE INDEX idx_read_annotations_story_viewer ON read_annotations(story_id, viewer_id, event_seq);

CREATE TABLE read_progress (
    story_id TEXT NOT NULL REFERENCES story(id),
    viewer_id TEXT NOT NULL REFERENCES person(id),
    last_read_seq INTEGER NOT NULL DEFAULT 0 CHECK (last_read_seq >= 0),
    chapter_index INTEGER NOT NULL DEFAULT 0 CHECK (chapter_index >= 0),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (story_id, viewer_id)
) WITHOUT ROWID;

CREATE TABLE character_routines (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    precedence_key TEXT NOT NULL CHECK (length(trim(precedence_key)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    person_id TEXT NOT NULL REFERENCES person(id),
    channel_scope TEXT NOT NULL DEFAULT '*' CHECK (length(trim(channel_scope)) > 0),
    weekday_mask INTEGER NOT NULL DEFAULT 127 CHECK (weekday_mask BETWEEN 1 AND 127),
    start_minute INTEGER NOT NULL CHECK (start_minute BETWEEN 0 AND 1439),
    end_minute INTEGER NOT NULL CHECK (end_minute BETWEEN 1 AND 1440 AND end_minute > start_minute),
    status TEXT NOT NULL CHECK (status IN ('free', 'busy', 'sleep')),
    place TEXT NOT NULL DEFAULT '',
    label TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);
CREATE INDEX idx_character_routines_lookup ON character_routines(story_id, person_id, channel_scope);

CREATE TABLE proactive_policies (
    story_id TEXT PRIMARY KEY NOT NULL REFERENCES story(id),
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1)),
    quiet_start_minute INTEGER NOT NULL DEFAULT 1380 CHECK (quiet_start_minute BETWEEN 0 AND 1439),
    quiet_end_minute INTEGER NOT NULL DEFAULT 420 CHECK (quiet_end_minute BETWEEN 0 AND 1439),
    min_cooldown_ms INTEGER NOT NULL DEFAULT 1800000 CHECK (min_cooldown_ms >= 0),
    busy_debounce_ms INTEGER NOT NULL DEFAULT 300000 CHECK (busy_debounce_ms >= 0),
    max_daily_proactive INTEGER NOT NULL DEFAULT 5 CHECK (max_daily_proactive >= 0),
    chattiness_milli INTEGER NOT NULL DEFAULT 500 CHECK (chattiness_milli BETWEEN 0 AND 1000),
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE scheduled_events (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    request_id TEXT UNIQUE,
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (
        channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
        OR channel GLOB 'board:?*' OR channel GLOB 'letter:?*' OR channel GLOB 'notice:?*'
    ),
    kind TEXT NOT NULL CHECK (kind IN ('proactive_dm', 'incoming_call', 'delayed_reply', 'letter_delivery')),
    actor_id TEXT NOT NULL REFERENCES person(id),
    audience_ids_json TEXT NOT NULL CHECK (json_valid(audience_ids_json) AND json_type(audience_ids_json) = 'array'),
    profile_id TEXT NOT NULL REFERENCES provider_profiles(id),
    model_override TEXT,
    due_at_ms INTEGER NOT NULL,
    real_due_at_ms INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'dispatched', 'delivered', 'cancelled', 'failed', 'skipped')),
    trigger_reason TEXT NOT NULL DEFAULT '',
    task_id TEXT,
    delivered_event_seq INTEGER,
    claimed_at_ms INTEGER,
    dispatched_at_ms INTEGER,
    delivered_at_ms INTEGER,
    quota_day_utc INTEGER,
    last_wake_at_ms INTEGER,
    nudge_count INTEGER NOT NULL DEFAULT 0 CHECK (nudge_count >= 0),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX idx_scheduled_events_due ON scheduled_events(story_id, status, real_due_at_ms);
-- Enforces at most ONE active busy-wake delayed_reply per (story, channel, actor)!
CREATE UNIQUE INDEX idx_scheduled_active_wake
    ON scheduled_events(story_id, channel, actor_id)
    WHERE kind = 'delayed_reply' AND status IN ('pending', 'dispatched');

CREATE TABLE proactive_job_receipts (
    task_id TEXT PRIMARY KEY NOT NULL,
    request_id TEXT NOT NULL UNIQUE,
    attempt_id TEXT NOT NULL UNIQUE,
    scheduled_event_id TEXT NOT NULL UNIQUE REFERENCES scheduled_events(id),
    story_id TEXT NOT NULL REFERENCES story(id),
    result_json TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at INTEGER NOT NULL
);
```

### CoW, Held-Draft, Fork & Migration Invariants
1. **v7 Table Guard (`surfaces_installed(tx)`)**:
   - Every v7 hook inside `story-core` (`story_create`, `story_append_event`, `story_fork`, `mutate_event(Purge)`, `resolve_held_draft`) MUST check `surfaces_installed(tx)` (via `sqlite_master` check for `story_threads`), preserving 100% compatibility with standalone v1–v6 unit tests!
2. **Automatic `story_cast` Maintenance**:
   - When v7 installed: `story_create` / `story_create_with_greeting` inserts `persona_id`, `character_id`, and `audience_ids` into `story_cast`; `append_event` inserts `actor_id` and `audience_ids` into `story_cast`; `surface_upsert_thread_v1` requires non-deleted persons and inserts `participant_ids` into `story_cast`; `story_fork` copies `story_cast` verbatim!
3. **Fork Isolation (`story_fork_v1`, inside the SAME `BEGIN IMMEDIATE` tx when v7 installed)**:
   - Copy `story_cast`, `story_era_settings`, `proactive_policies`, non-deleted `story_threads` (fresh UUIDs, remapping `thread_read_states` with `last_read_seq = min(last_read_seq, fork_seq)`), `character_routines` (fresh UUIDs while **preserving verbatim immutable `precedence_key`**!), non-deleted `read_annotations` where `event_seq <= fork_seq` (fresh UUIDs, preserving `event_rev`), and `read_progress` clamped to `min(last_read_seq, fork_seq)`.
   - **NEVER copy `scheduled_events`** to forked children!
4. **Purge Hygiene (`mutate_event(..., EventMutation::Purge)`)**:
   - When v7 installed: `DELETE FROM read_annotations WHERE story_id = ? AND event_seq = ?` on the purged branch ONLY!
5. **Held-Draft Dispatch Transfer (`resolve_held_draft`)**:
   - On `CommitAnyway`: inside the SAME `BEGIN IMMEDIATE` tx, commits the clean scene event, transfers `held_draft_memory_usages`, AND re-validates every row in `held_draft_dispatches` against current `story_cast` & non-deleted persons before appending each linked `dm:`/`letter:` event (strictly `audience = sorted_unique([sender_id, recipient_id])` on canonical pair channel!) and auto-ensuring the canonical `story_threads` row; then deletes `held_draft_dispatches`.
   - On `Discard`: deletes `held_draft_dispatches` (and `held_draft_memory_usages`), writing 0 linked events!
6. **Migration Regression Suite**:
   - `StoryStore::open_file` runs `[1, 2, 3, 4, 5, 6, 7]` (`schema_version == 7`).
   - Retain standalone `v3->v4`, `v4->v5`, `v5->v6` backup tests, AND add `v6->v7` (`story-pre-v7-*`) and direct `v3->v7` (`story-pre-v7-*`) backup + `PRAGMA foreign_key_check` + live inserts of `board:*`/`letter:*`/`notice:*` into `event`, `threads`, and `held_drafts` + FTS5 trigger verification!

---

## 3. S3 — Streaming Surface Filter, Recipient Authorization & Canonical Participant-Scoped Threads

### 3.1 `StreamingSurfaceFilter` (Zero Streaming Leak!) (`crates/tavern/src/surface_tags.rs`)
- Chained immediately after `StreamingThinkFilter` inside `GenerateTaskExecutor` whenever `spec.channel == "scene"` — runs BEFORE every `ctx.report_progress(...)` call (including final progress publication!) AND before DB commit:
  - Incrementally detects case-insensitive `<sms ...>...</sms>` and `<letter ...>...</letter>` tags across arbitrary SSE chunk boundaries (buffering partial tag prefixes like `<s`, `<sm`, `<sms`, `<l`, ... `<letter` and suppressing ALL tag bytes from visible scene output!).
  - Hard bounds: `MAX_EMBEDDED_DISPATCHES = 8`, `MAX_DISPATCH_BODY_BYTES = 8 * 1024`, `MAX_TAG_ATTR_BYTES = 256`.
  - Malformed, unclosed, oversized (`> 8 KiB`), excess (`> 8`), or unauthorized-recipient dispatch bodies are **SUPPRESSED from visible scene output** (NEVER leaked back into scene text or progress IPC!).
  - On `finish()`, returns `(clean_scene_text, candidate_dispatches)`. If `clean_scene_text` is empty after stripping valid dispatches, substitutes `"[Sent a message]"` / `"[Sent a letter]"`.
  - Non-scene channels (`dm:*`, `group:*`, etc.) NEVER extract embedded dispatches.

### 3.2 Canonical Participant-Scoped Thread Identity & Strict Authorization
- **Canonical 2-party DM / Letter channel ID**:
  - `canonical_pair_channel(prefix, p1, p2)` where `prefix ∈ {"dm", "letter"}` and `pair = sorted([p1, p2])`:
    `format!("{prefix}:p_{}", &sha256_hex(serde_json::to_vec(&pair))[..24])`
  - Guarantees `Yuna <-> Me` and `Minji <-> Me` ALWAYS map to **two completely separate channels & threads** (zero `dm:me` collision, unambiguous even with special chars/NULs!).
- **Strict Recipient & Canonical Channel Authorization (Enforced Across ALL Entry Points & History!)**:
  - Define a shared validator `validate_canonical_channel_audience(tx, story_id, channel, actor_ids, audience_ids)` invoked BEFORE prompt loading (`prompt.rs` / `generate_start_v1` / `generate_preview_prompt_v1` / `ProactiveDeliverExecutor`), BEFORE event insertion (`story_append_event_v1` / `ensure_user_event`), BEFORE `surface_upsert_thread_v1`, AND BEFORE expanding `story_cast`:
    - If a non-deleted `story_threads` row exists for `(story_id, channel)`: verify EVERY actor in `actor_ids` (including `speaker_ids` AND `user_actor_id`!) and EVERY member of `audience_ids` belongs to `thread.participant_ids`, AND for `Dm`/`Letter` threads verify `sorted_unique(audience_ids) == thread.participant_ids` and `channel == canonical_pair_channel(prefix, p0, p1)`!
    - If `channel` starts with `"dm:p_"` or `"letter:p_"` (even when NO `story_threads` row exists yet!): verify `sorted_unique(audience_ids)` has exact length 2 (`pair = [p0, p1]`), `channel == canonical_pair_channel(prefix, p0, p1)`, **AND EVERY actor in `actor_ids` (including `speaker_ids` AND `user_actor_id`) belongs to `pair`**!
    - When loading historical events for prompt inclusion on any canonical pair channel (`dm:p_*`/`letter:p_*`) or registered thread channel: also filter/validate each historical event's `event_audience` against the authorized channel participants before including it in history!
    - Any mismatch rejects with `VALIDATION_ERROR` BEFORE reading history, inserting events, or adding to `story_cast`!
  - For embedded `<sms>` / `<letter>` dispatches:
    - `sender_id` (`speaker_ids[0]`) and `recipient_id` MUST BOTH exist, be non-deleted (`person.deleted_at IS NULL`), satisfy `recipient_id != sender_id`, AND **BOTH belong to `story_cast(story_id)`**! Any dispatch targeting a person outside `story_cast(story_id)` is **rejected/dropped** (body suppressed from scene output, 0 linked events written!).
    - Target channel is ALWAYS `canonical_pair_channel("dm" | "letter", sender_id, recipient_id)`!
    - Event `audience_ids` is ALWAYS strictly `sorted_unique([sender_id, recipient_id])` — NEVER includes third-party scene bystanders!
    - Auto-ensures canonical `story_threads` row exists with `participant_ids_json = json!(sorted_unique([sender_id, recipient_id]))`.
  - For `surface_upsert_thread_v1`:
    - Validates `participant_ids` non-empty, distinct, non-deleted persons; validates `surface_kind` matches `channel` prefix (`dm:*` ↔ `Dm`, `letter:*` ↔ `Letter`, `group:*` ↔ `Group`, `call:*` ↔ `Call`, `board:*` ↔ `Board`, `notice:*` ↔ `Notice`).
    - For `Dm` and `Letter`: REQUIRES `participant_ids.len() == 2` and canonicalizes `channel` to `canonical_pair_channel(prefix, p0, p1)` (or rejects mismatched `channel` if non-canonical!).
    - Inserts all `participant_ids` into `story_cast(story_id)`.
  - For `surface_list_threads_v1(story_id, viewer_id)`:
    - Validates `viewer_id` is non-empty, non-deleted, and in `story_cast(story_id)`.
    - Returns ONLY non-deleted `story_threads` where **`viewer_id ∈ participant_ids`**!
    - Computes `last_read_seq` from `thread_read_states(story_id, thread_id, viewer_id)` (default `0`) and computes `unread_count` dynamically as the count of **viewer-visible non-deleted, non-purged winning events** (`LINE + WINS`, `viewer_id ∈ event_audience`, `seq > last_read_seq`) on `(story_id, thread.channel)`!

---

## 4. S2 — Destination-Audience-Authorized & Purge-Safe Phone-to-Scene Handoff (`surface_handoff_to_scene_v1`)

- **Full Destination Audience Authorization (INCLUDING Authenticated Persona!)**:
  - Compute `full_destination_audience` = sorted deduplicated union of `input.audience_ids`, `input.speaker_ids`, AND `story.persona_id` (if present — NEVER excluding `story.persona_id`!).
  - Validate every member of `full_destination_audience` is non-deleted and in `story_cast(story_id)` (`speaker_ids ⊆ audience_ids`).
  - Filter source events on `(story_id, from_channel)` strictly by requiring **`full_destination_audience ⊆ event_audience`** on EVERY bridged source event (so a `Yuna–Minji` DM excluding `Me` can **NEVER** enter a `Yuna–Me` transition!).
- **Zero Static Recap Copy — Purge-Safe Dynamic Rendering**:
  - **`confirm == false`**: returns `SceneHandoffResultV1 { confirmed: false, preview_events, handoff_summary, bridge_event: None }` with **0 DB writes and 0 LLM calls**!
  - **`confirm == true`**: inside ONE `BEGIN IMMEDIATE` tx, appends a `kind = "transition"` event on `channel = "scene"` with:
    - `actor_id = story.persona_id`,
    - `audience_ids = full_destination_audience`,
    - `place = input.target_place`,
    - `body = input.summary_note` (if explicitly supplied by user) else neutral `"Transitioned from {from_channel}"` — **NEVER copying private source event bodies into the transition event's `body`!**
    - `meta_json = {"handoffFromChannel": from_channel, "handoffUpToSeq": max_bridge_seq, "handoffSourceSeqs": [seq1, ...]}`
    - **0 LLM calls, 0 budget reserved!**
  - **Dynamic Zone 2 Injection & Destination-Audience Memory Recall Authorization (`prompt.rs`)**:
    - When assembling a `scene` prompt (for BOTH `generate_preview_prompt_v1` and `GenerateTaskExecutor`), inspect the latest visible `transition` event carrying `handoffFromChannel` & `handoffUpToSeq` & `handoffSourceSeqs`.
    - Dynamically load ONLY the **currently surviving, non-deleted, non-purged winning events** on `(story_id, handoffFromChannel)` with `seq ∈ handoffSourceSeqs AND seq <= handoffUpToSeq` AND **`full_generation_audience ⊆ event_audience`** (revalidating BOTH `effective_viewers` AND `story.persona_id`!)!
    - **Unconditional destination-audience memory recall authorization across `scene`, canonical `dm:p_*`, and canonical `letter:p_*` (including pinned & compressed memories!)**:
      - On `channel == "scene"`: derive `full_destination_audience = sorted_unique(spec.speaker_ids ∪ spec.audience_ids ∪ story.persona_id)` unconditionally from authoritative story state (never relying on caller supplying `persona_id` in `audience_ids`).
      - On canonical `dm:p_*` / `letter:p_*` (and registered `Dm`/`Letter` threads): derive `full_destination_audience = sorted_unique(canonical_pair)` (the exact 2 authorized pair participants, including `story.persona_id` whenever the persona is in the pair!).
      - Enforce `full_destination_audience` on ALL witness-backed memory recall (`short_term_notes`, `world_facts`, `episodes`, `arc_blocks` — including pinned and Tier 2/3 compressed items!) AND exclude any `character_memory`/`character_belief` whose `memory_sources` include a cross-channel `dm:*`/`letter:*` event that excluded ANY member of `full_destination_audience`!
      - Result: `Yuna–Minji` private DM memories (pinned, compressed, or raw) can NEVER leak into EITHER a `Yuna–Me` `scene` OR a `Yuna–Me` canonical `dm:p_*`/`letter:p_*` prompt! Explicitly update `src-tauri/src/generation_phase4_tests.rs:433–441` accordingly.
    - Inject that live recap **EXCLUSIVELY into Zone 2 `dynamic_context`** (NEVER touching Zone 1 `prefix_hash`!) — so editing, soft-deleting, or purging a source DM immediately updates/removes it from both ReadView and future prompts!

---

## 5. S9 — Unified Chronological ReadView, Validated Annotations & Self-Healing Progress (`read_view_get_v1`)

- **Strict Viewer Isolation**:
  - `ReadViewQueryV1` REQUIRES valid non-empty non-deleted `viewer_id` (`VALIDATION_ERROR` otherwise).
  - Loads ALL non-deleted, non-purged winning events across ALL channels on `story_id` (`LINE + WINS`) filtered strictly by **`viewer_id ∈ event_audience`**, ordered by `(at_ms ASC, seq ASC)`.
  - Splits into deterministic chapters on UTC date change, `>= 4h` gap (`14_400_000 ms`), or `kind == "transition"`; assigns era-aware `render_style`.
- **Annotation Ownership, Winner Validation & Stale Highlight Invalidation**:
  - **`read_annotation_upsert_v1`**:
    - Resolves winning event `e` of `(story_id, event_seq)` via `LINE + WINS`; REJECTS if missing, deleted, purged, OR `viewer_id ∉ e.audience_ids` (`EVENT_NOT_FOUND` / `VALIDATION_ERROR`)!
    - If `input.id` is `Some(id)` and row exists: REQUIRES existing row has identical `(story_id, viewer_id)` (`VALIDATION_ERROR` on cross-viewer/cross-story hijack!).
    - For `Highlight`: validates `start_offset < end_offset <= e.body.chars().count()`, stores `event_rev = e.rev`!
  - **`read_view_get_v1`**:
    - Re-validates EVERY non-deleted annotation against current visible winning event `e` (`viewer_id ∈ e.audience_ids && !e.deleted && !e.purged`), AND excludes `Highlight` annotations whose `annotation.event_rev != e.rev` (automatically invalidating stale highlight offsets after event edit or swipe switch!).
- **Validated & Self-Healing `read_progress`**:
  - `read_progress_set_v1`: requires `last_read_seq == 0` OR `(story_id, viewer_id, last_read_seq)` is a currently visible non-deleted, non-purged winning event for `viewer_id`.
  - `read_view_get_v1`: if stored `progress.last_read_seq > 0` no longer exists (e.g., after delete/purge/fork), clamps returned `progress.last_read_seq` to the highest surviving visible event `seq <= stored.last_read_seq` and recomputes exact `progress.chapter_index` from the current chapter list!

---

## 6. S4 & S12 — Conservative Routines, Claim-First Crash-Safe Proactive Scheduler & Zero-Retry Delivery

### 6.1 Pure Deterministic Routines & Eligibility (`crates/story-core/src/schedule.rs`)
- **`evaluate_routine_at(routines, story_clock_at_ms, channel) -> RoutineState`**:
  - Matches UTC weekday bit (`1 << weekday_0_mon_to_6_sun`) and minute-of-day (`0..=1439`).
  - Deterministic conservative precedence (**severity FIRST** so wildcard `Sleep` ALWAYS overrides channel-specific `Free`!): `(status_severity DESC [Sleep=2 > Busy=1 > Free=0], channel_specificity DESC [exact channel > "*"], precedence_key ASC, id ASC)`!
  - Because `precedence_key` is immutable and copied verbatim on `story_fork_v1`, overlapping routines NEVER flip precedence on forked children!
  - Defaults to `Free` when no slot matches.
- **`in_quiet_hours(WallClock { now, utc_offset_ms }, quiet_start_minute, quiet_end_minute)`**: compares against the **device's local** minute of day; handles overnight wrap (`start > end`), same-day (`start < end`), and disabled (`start == end`).
- **Production IPC Override Guard**:
  - In production IPC (`#[cfg(not(test))]`), `schedule_evaluate_and_enqueue_v1` **REJECTS** `now_real_ms.is_some()` or `deterministic_roll_milli.is_some()` with `VALIDATION_ERROR`, ALWAYS using authoritative `Utc::now().timestamp_millis()` and `sha256(story_id || actor_id || channel || hour_bucket)`! (Explicit overrides are ONLY accepted in `#[cfg(test)]` Rust unit/integration tests!)

### 6.2 S12 — Atomic Transactional Busy-Wake Coalescing & In-Flight Accounting
- Inside ONE `BEGIN IMMEDIATE` transaction for `mode = BusyWake`:
  - Validates `actor_id` and `audience_ids` against `story_cast(story_id)` and channel identity (`actor_id ∈ audience_ids`, `channel` canonical for `dm`/`letter`).
  - Inspects `scheduled_events` for `(story_id, channel, actor_id)` with `kind = 'delayed_reply' AND status IN ('pending', 'dispatched')` (enforced unique by `idx_scheduled_active_wake`!):
    - If `'dispatched'` exists → return `decision = "cooldown_active"` (0 duplicate rows!).
    - If `'pending'` exists → atomically `UPDATE` (`nudge_count = nudge_count + 1`, `real_due_at_ms = now + policy.busy_debounce_ms`, `last_wake_at_ms = now`, `updated_at = now`), returning `decision = "coalesced"`!
    - If none exists → check rolling cooldown against `MAX(CASE WHEN status = 'delivered' THEN delivered_at_ms ELSE COALESCE(dispatched_at_ms, claimed_at_ms) END)` across BOTH `'delivered'` AND `'dispatched'` rows for `(story_id, channel, actor_id)`: if within `policy.min_cooldown_ms`, return `decision = "cooldown_active"` (0 rows, 0 calls!). Otherwise insert ONE `'pending'` `delayed_reply` row due at `now + policy.busy_debounce_ms`!
- **Rolling Cooldown & Midnight-Safe Dispatch-Day Daily-Cap Accounting (Race-Free Across Concurrent Workers & Delayed Queues!)**:
  - **Rolling cooldown (actual dispatch/delivery timestamps!)**: evaluate `min_cooldown_ms` strictly over a rolling interval (`now_real_ms - last_activity_ms < policy.min_cooldown_ms`) independent of UTC day boundaries, where `last_activity_ms` uses **`delivered_at_ms`** for `status = 'delivered'` and **`COALESCE(dispatched_at_ms, claimed_at_ms)`** for `status = 'dispatched'` (excluding only the current `scheduled_event.id` inside the executor — NEVER preferring stale `claimed_at_ms` on delivered rows!).
  - **Midnight-safe dispatch-day daily cap**: count `active_today = COUNT(*) FROM scheduled_events WHERE story_id = ? AND id != ? AND status IN ('delivered', 'dispatched') AND coalesce(dispatched_at_ms, now_real_ms) >= local_day_start` (the device's local midnight)! Inside the live-gate reservation tx BEFORE `authorize_dispatch()`, atomically verify `active_today < policy.max_daily_proactive` and stamp BOTH `dispatched_at_ms = now_real_ms` AND `quota_day_utc = now_real_ms / 86_400_000` on the dispatched row!

### 6.3 Claim-First Crash-Safe Admission, Unified Coordinator Serialization, Guarded Rollover & Snapshot Conflict Protection (`ProactiveDeliverExecutor`)
1. **Atomic Claim-First Admission + Immediate Failed-Submit Reconciliation (`mode = PollDue` or due `EvaluateProactive`)**:
   - Inside ONE `BEGIN IMMEDIATE` tx on `story.db` **BEFORE** calling `TaskManager::submit_custom`:
     - Select due `pending` `scheduled_events` (`real_due_at_ms <= now_real_ms`).
     - Atomically claim each row via `UPDATE scheduled_events SET status = 'dispatched', request_id = ?1, claimed_at_ms = ?2, updated_at = ?2 WHERE id = ?3 AND status = 'pending'` (deterministic `request_id = format!("proactive:{}", event.id)`).
     - ONLY rows where `changes() == 1` are submitted to `TaskManager::submit_custom(request_id, PROACTIVE_DELIVER, scope_key, 1, spec_json)`!
   - **Immediate runtime reconciliation on failed `submit_custom`** (e.g., `QueueFull`, `IdempotencyConflict`, `Degraded`):
     - Immediately acquire `let _guard = store.coordinator.lock(&request_id).await;` and conditionally terminalize the unbound claim:
       `UPDATE scheduled_events SET status = 'failed', trigger_reason = 'admission_failed', updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ? AND task_id IS NULL`
       (never replaying automatically and never leaving stranded claims blocking wakes or consuming daily capacity until restart!).
   - **Startup Reconciliation (`generation::initialize`)**:
     1. Promote all `proactive_job_receipts` to `Completed` in `tasks.db`.
     2. Reconcile all `scheduled_events WHERE status = 'dispatched'`: look up task by `request_id` in `tasks.db` AND verify authoritative **`task.task_type == "proactive_deliver_v1"` AND `spec.scheduled_event_id == event.id`**:
        - Missing task OR mismatched `task_type`/`scheduled_event_id` (e.g., an unrelated non-proactive task spoofing `request_id = "proactive:{id}"`!) → **NEVER modify the unrelated task**; mark `UPDATE scheduled_events SET status = 'failed', trigger_reason = 'admission_interrupted', updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?` (ZERO automatic provider replay!).
        - Matching `proactive_deliver_v1` task that is terminal without receipt (`Cancelled`/`Failed`/`Interrupted`) → reconcile `scheduled_events.status` to `'cancelled'` / `'failed'` cleanly!
2. **Authoritative `task_type`-Selected Coordinator Key & Complete Reconciliation Across ALL Generic Task & Proactive Transitions (`ipc/mod.rs`, `generation.rs`, `schedule_cancel_event_v1`)**:
   - Unified coordinator lock key for every proactive event/task: **`let coord_key = format!("proactive:{}", scheduled_event_id);`**.
   - **Authoritative `task_type` selection in `guard_transition(store, mgr, task_id)`** (invoked by `task_cancel_v1`, `task_resume_v1`, `task_dismiss_v1` in `ipc/mod.rs:222-269`):
     - Look up authoritative `(task_type, request_id)` from `tasks.db`!
     - Acquire `store.coordinator.lock(&request_id).await` **ONLY when `task_type == "proactive_deliver_v1"`** (validating `request_id` matches `scheduled_events.request_id`!) — for `generate_v1`, `memory_extract_v1`, and `memory_compress_v1`, ALWAYS lock on `task_id` regardless of caller-supplied `request_id` prefix (zero `request_id` spoofing!).
     - Check & promote `proactive_job_receipts` (alongside `generation_receipts` and `memory_job_receipts`) BEFORE permitting `cancel`/`resume`/`dismiss`.
     - **Post-cancel / post-dismiss reconciliation for generic `task_cancel_v1` & `task_dismiss_v1`**: whenever `task_cancel_v1` or `task_dismiss_v1` succeeds on a `proactive_deliver_v1` task (including cancelling a `Pending` queued task whose executor never runs!), while STILL holding `_guard`, conditionally terminalize `UPDATE scheduled_events SET status = 'cancelled', updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?`!
     - Also in `BudgetReconciliationObserver::on_attempt_terminated`: if a `proactive_deliver_v1` task terminates (`Cancelled`/`Failed`/`Interrupted`) without a receipt, conditionally reconcile `scheduled_events` (`status = 'cancelled'` or `'failed' WHERE id = ? AND status = 'dispatched' AND request_id = ?`) so NO dispatched claim can EVER stay stranded!
   - **`schedule_cancel_event_v1(event_id)`**:
     - Acquires `_guard = store.coordinator.lock(&format!("proactive:{event_id}")).await`.
     - Checks & promotes existing `proactive_job_receipts` first (returning terminal event if already committed!).
     - If `status == 'pending'`: `UPDATE scheduled_events SET status = 'cancelled', updated_at = ? WHERE id = ? AND status = 'pending'`.
     - If `status == 'dispatched'`: looks up task by `request_id` AND verifies authoritative **`task.task_type == "proactive_deliver_v1"` AND `spec.scheduled_event_id == event_id`**:
       - If matching `proactive_deliver_v1` task exists: calls `TaskManager::cancel` retrying cleanly on `VersionConflict` (re-reading task version/status under the lock!), reconciles unbilled reservation, and updates `scheduled_events SET status = 'cancelled', updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?`!
       - If NO matching task exists OR the found task has a DIFFERENT `task_type`/`scheduled_event_id` (request-ID collision with an unrelated task!): **NEVER cancel or modify the unrelated task** — simply terminalize the unbound claim (`UPDATE scheduled_events SET status = 'cancelled', trigger_reason = 'admission_conflict', updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?`)!
   - EVERY terminal update to `scheduled_events` (`skip`, `fail`, `cancel`, `deliver`) MUST include `WHERE id = ? AND status = 'dispatched' AND request_id = ?`!
3. **`ProactiveDeliverExecutor::run` (Exact Sequence — Zero Auto-Retries, Preparation Failure Reconciliation, Guarded Rollover & Full `GenerationSnapshot` Conflict Protection!)**:
   - Check `proactive_job_receipts` first (`execute_control_read`); if found, return `ExecutorOutcome::Completed`.
   - Deserialize & revalidate spec; verify `scheduled_events.status == 'dispatched' AND request_id == task.request_id` (and bind `task_id = task.id` idempotently).
   - Prepare outside `StoryDbActor`: load story, validate canonical channel/audience & `story_cast`, assemble full `GenerationSnapshot` (`prompt.rs` with `effective_viewers`, unconditional `full_destination_audience` memory check, `library_fingerprint`, `memory_fingerprint`, `clock`, `latest_channel_seq`, `speaker_latest_seqs`, and prospective `rollover`), verify `profile.secret_bound_target`, resolve `Pricing`, compute worst-case `estimate`.
   - **Preparation/validation error reconciliation**: if ANY preparation or validation step fails BEFORE reservation/dispatch, acquire `_guard = store.coordinator.lock(&coord_key).await` and execute `UPDATE scheduled_events SET status = 'failed', trigger_reason = ?, updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?` BEFORE returning `Err(...)` (so preparation errors NEVER strand a dispatched claim!).
   - **Atomic Live-Gate + Dispatch-Day Quota + `dispatched_at_ms` + Guarded Rollover + Authoritative Reservation (`call_kind = "proactive_contact"`)**:
     - Inside ONE `execute_control_write` transaction checking `scheduled_events.status == 'dispatched' AND request_id == task.request_id`:
       - Re-evaluate `proactive_policies`, `character_routines`, `in_quiet_hours`, rolling `min_cooldown_ms`, and midnight-safe dispatch-day `max_daily_proactive` (`active_today`).
       - Stamp BOTH `dispatched_at_ms = now_real_ms` AND `quota_day_utc = today_utc` on `scheduled_events` (`WHERE id = ? AND status = 'dispatched' AND request_id = ?`).
       - If `prepared.rollover` is `Some((new_epoch, new_cutoff))`, apply the EXACT SAME guarded rollover (`story.cache_epoch = new_epoch`, `story_library_links.zone1_cutoff_seq = new_cutoff` conditioned on `cache_epoch == old_epoch`, matching `generation.rs:421-436`!) so `GenerationSnapshot::conflict()` never false-conflicts after billing!
       - Execute `BudgetLedger::reserve(tx, &profile_id, &format!("attempt:{}", ctx.attempt_id), "proactive_contact", estimate, Utc::now())`!
     - If ANY gate fails OR `BudgetLedger::reserve` returns `BudgetExceeded` / `PaidCallDisabled`:
       - Acquire `_guard = store.coordinator.lock(&coord_key).await` (rechecking `ctx.is_cancelled()`!), commit `UPDATE scheduled_events SET status = 'skipped', trigger_reason = ?, updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?` + `proactive_job_receipts` (0 `BudgetLedger` rows, **0 LLM calls!**), and call `ctx.finalize_completed_now(result_json).await` while holding `_guard`!
   - Call `ctx.authorize_dispatch().await`; on error acquire `_guard`, reconcile reservation (`NotDispatched` → `released`), and update `scheduled_events SET status = 'cancelled'/'failed' WHERE id = ? AND status = 'dispatched' AND request_id = ?`.
   - Execute ONE `adapter.stream_generate(...)` call (`StreamingThinkFilter` + `lint_assistant_response`; ZERO auto-retries!):
     - On adapter error/timeout/429: acquire `_guard`, settle `released` ONLY if `DefinitivelyUnbilled` else `unresolved`, update `scheduled_events SET status = 'failed', updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?`, return `Err(...)`!
   - `ctx.hit_failpoint("before_proactive_finalize");`
   - **Acquire `let _guard = store.coordinator.lock(&coord_key).await;` and HOLD until after `finalize_completed_now`**:
     - Recheck `ctx.is_cancelled()` under `_guard`: if cancelled, commit `BudgetLedger::finish_with_usage` (`settled` if usage valid else `unresolved`) + `UPDATE scheduled_events SET status = 'cancelled', updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?`, return `Ok(ExecutorOutcome::Cancelled)`!
     - Inside ONE `execute_control_write` `BEGIN IMMEDIATE` tx:
       - Re-verify `scheduled_events.status == 'dispatched' AND request_id == task.request_id`, current `story_cast`/canonical channel/audience, AND **`GenerationSnapshot::conflict(tx)`**!
       - **On conflict**: settle `BudgetLedger` (`settled`), mark `UPDATE scheduled_events SET status = 'skipped', trigger_reason = ?, updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?`, insert `proactive_job_receipts` — **append ZERO stale events, ZERO automatic retries!**
       - **On clean snapshot**: append delivered event on `(story_id, channel)` with exact `actor_id` & `audience_ids` + `memory_generation_usages`, ensure canonical `story_threads` row exists, update `UPDATE scheduled_events SET status = 'delivered', delivered_event_seq = ?, delivered_at_ms = ?, updated_at = ? WHERE id = ? AND status = 'dispatched' AND request_id = ?`, settle `BudgetLedger`, insert `proactive_job_receipts`!
     - `ctx.hit_failpoint("after_proactive_receipt");`
     - Call `ctx.finalize_completed_now(result_json).await` while STILL holding `_guard`!

---

## 7. Frozen Phase 5 IPC v1 Wire Contract (`src-tauri/src/ipc/phase5_contract.rs`)

All 55 Phase 0–4 IPC commands remain **100% UNCHANGED**. Register `.typ::<ProactiveDeliverOutcomePayloadV1>()` in `specta_builder()`. All 64-bit ints cross IPC as decimal strings; all structs `#[serde(rename_all = "camelCase")]`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EraSkinV1 {
    Modern,
    HistoricalLetter,
    FantasyScroll,
    ScifiComm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SurfaceKindV1 {
    Dm,
    Group,
    Call,
    Board,
    Letter,
    Notice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetStoryEraInputV1 {
    pub story_id: String,
    pub era_skin: EraSkinV1,
    pub custom_labels_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryEraSettingsV1 {
    pub story_id: String,
    pub era_skin: EraSkinV1,
    pub custom_labels_json: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertThreadInputV1 {
    pub id: Option<String>,
    pub story_id: String,
    pub channel: String,
    pub surface_kind: SurfaceKindV1,
    pub title: String,
    pub participant_ids: Vec<String>,
    pub muted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryThreadV1 {
    pub id: String,
    pub story_id: String,
    pub channel: String,
    pub surface_kind: SurfaceKindV1,
    pub title: String,
    pub participant_ids: Vec<String>,
    pub muted: bool,
    /// Computed strictly for the requesting viewer from surviving viewer-visible winning events.
    pub unread_count: u32,
    pub last_read_seq: String,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SceneHandoffInputV1 {
    pub story_id: String,
    pub from_channel: String,
    pub speaker_ids: Vec<String>,
    pub audience_ids: Vec<String>,
    pub target_place: Option<String>,
    pub summary_note: Option<String>,
    pub max_bridge_events: Option<u32>,
    /// `false` = 0-write, 0-call preview; `true` = writes neutral bridge transition event (still 0 LLM calls!).
    pub confirm: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SceneHandoffResultV1 {
    pub confirmed: bool,
    pub from_channel: String,
    pub preview_events: Vec<EventRecordV1>,
    pub handoff_summary: String,
    pub bridge_event: Option<EventRecordV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadViewQueryV1 {
    pub story_id: String,
    pub viewer_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadViewItemV1 {
    pub event: EventRecordV1,
    pub render_style: String,
    pub chapter_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadViewChapterV1 {
    pub chapter_index: u32,
    pub title: String,
    pub story_date: String,
    pub start_seq: String,
    pub end_seq: String,
    pub items: Vec<ReadViewItemV1>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ReadAnnotationKindV1 {
    Highlight,
    Bookmark,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertReadAnnotationInputV1 {
    pub id: Option<String>,
    pub story_id: String,
    pub viewer_id: String,
    pub event_seq: String,
    pub kind: ReadAnnotationKindV1,
    pub start_offset: Option<u32>,
    pub end_offset: Option<u32>,
    pub color: Option<String>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadAnnotationV1 {
    pub id: String,
    pub story_id: String,
    pub viewer_id: String,
    pub event_seq: String,
    pub kind: ReadAnnotationKindV1,
    pub start_offset: Option<u32>,
    pub end_offset: Option<u32>,
    pub color: String,
    pub note: String,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetReadProgressInputV1 {
    pub story_id: String,
    pub viewer_id: String,
    pub last_read_seq: String,
    pub chapter_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadProgressV1 {
    pub story_id: String,
    pub viewer_id: String,
    pub last_read_seq: String,
    pub chapter_index: u32,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReadViewSnapshotV1 {
    pub story_id: String,
    pub viewer_id: String,
    pub era_skin: EraSkinV1,
    pub chapters: Vec<ReadViewChapterV1>,
    pub annotations: Vec<ReadAnnotationV1>,
    pub progress: Option<ReadProgressV1>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RoutineStatusV1 {
    Free,
    Busy,
    Sleep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertRoutineInputV1 {
    pub id: Option<String>,
    pub story_id: String,
    pub person_id: String,
    pub channel_scope: Option<String>,
    pub weekday_mask: u32,
    pub start_minute: u32,
    pub end_minute: u32,
    pub status: RoutineStatusV1,
    pub place: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CharacterRoutineV1 {
    pub id: String,
    pub story_id: String,
    pub person_id: String,
    pub channel_scope: String,
    pub weekday_mask: u32,
    pub start_minute: u32,
    pub end_minute: u32,
    pub status: RoutineStatusV1,
    pub place: String,
    pub label: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SetProactivePolicyInputV1 {
    pub story_id: String,
    pub enabled: bool,
    pub quiet_start_minute: u32,
    pub quiet_end_minute: u32,
    pub min_cooldown_ms: String,
    pub busy_debounce_ms: String,
    pub max_daily_proactive: u32,
    pub chattiness_milli: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProactivePolicyV1 {
    pub story_id: String,
    pub enabled: bool,
    pub quiet_start_minute: u32,
    pub quiet_end_minute: u32,
    pub min_cooldown_ms: String,
    pub busy_debounce_ms: String,
    pub max_daily_proactive: u32,
    pub chattiness_milli: u32,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledEventKindV1 {
    ProactiveDm,
    IncomingCall,
    DelayedReply,
    LetterDelivery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledEventStatusV1 {
    Pending,
    Dispatched,
    Delivered,
    Cancelled,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledEventV1 {
    pub id: String,
    pub story_id: String,
    pub channel: String,
    pub kind: ScheduledEventKindV1,
    pub actor_id: String,
    pub audience_ids: Vec<String>,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub due_at_ms: String,
    pub real_due_at_ms: String,
    pub status: ScheduledEventStatusV1,
    pub trigger_reason: String,
    pub task_id: Option<String>,
    pub delivered_event_seq: Option<String>,
    pub nudge_count: u32,
    pub created_at_ms: String,
    pub updated_at_ms: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProactiveEvalModeV1 {
    EvaluateProactive,
    BusyWake,
    PollDue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateProactiveInputV1 {
    pub story_id: String,
    pub mode: ProactiveEvalModeV1,
    pub channel: Option<String>,
    pub actor_id: Option<String>,
    pub audience_ids: Vec<String>,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    pub kind: Option<ScheduledEventKindV1>,
    /// Rejected in production IPC (`VALIDATION_ERROR`); accepted ONLY in `#[cfg(test)]` tests.
    pub now_real_ms: Option<String>,
    /// Rejected in production IPC (`VALIDATION_ERROR`); accepted ONLY in `#[cfg(test)]` tests.
    pub deterministic_roll_milli: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveEvalResultV1 {
    pub decision: String,
    pub routine_status: RoutineStatusV1,
    pub scheduled_event: Option<ScheduledEventV1>,
    pub submitted_tasks: Vec<TaskSubmitResultV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProactiveDeliverOutcomePayloadV1 {
    pub scheduled_event_id: String,
    pub story_id: String,
    pub channel: String,
    pub status: ScheduledEventStatusV1,
    pub delivered_event_seq: Option<String>,
    pub skip_reason: Option<String>,
    pub settled_microusd: String,
}
```

### Commands (12 new `*_v1` commands)
1. `surface_set_era_v1(input: SetStoryEraInputV1) -> Result<StoryEraSettingsV1, IpcErrorV1>`
2. `surface_upsert_thread_v1(input: UpsertThreadInputV1) -> Result<StoryThreadV1, IpcErrorV1>`
3. `surface_list_threads_v1(story_id: String, viewer_id: String) -> Result<Vec<StoryThreadV1>, IpcErrorV1>`
4. `surface_handoff_to_scene_v1(input: SceneHandoffInputV1) -> Result<SceneHandoffResultV1, IpcErrorV1>`
5. `read_view_get_v1(input: ReadViewQueryV1) -> Result<ReadViewSnapshotV1, IpcErrorV1>`
6. `read_annotation_upsert_v1(input: UpsertReadAnnotationInputV1) -> Result<ReadAnnotationV1, IpcErrorV1>`
7. `read_progress_set_v1(input: SetReadProgressInputV1) -> Result<ReadProgressV1, IpcErrorV1>`
8. `schedule_upsert_routine_v1(input: UpsertRoutineInputV1) -> Result<CharacterRoutineV1, IpcErrorV1>`
9. `schedule_set_proactive_policy_v1(input: SetProactivePolicyInputV1) -> Result<ProactivePolicyV1, IpcErrorV1>`
10. `schedule_evaluate_and_enqueue_v1(input: EvaluateProactiveInputV1) -> Result<ProactiveEvalResultV1, IpcErrorV1>`
11. `schedule_list_events_v1(story_id: String, include_terminal: bool) -> Result<Vec<ScheduledEventV1>, IpcErrorV1>`
12. `schedule_cancel_event_v1(event_id: String) -> Result<ScheduledEventV1, IpcErrorV1>`

### New Error Codes (`IpcErrorV1.code`)
- `THREAD_NOT_FOUND` (`retryable: false`)
- `SCHEDULED_EVENT_NOT_FOUND` (`retryable: false`)

---

## 8. Mandatory Phase 5 Verification Tests (P0 Gate)

Backend (`cargo test --workspace` + `--features phase0-fault-inject` + `clippy -D warnings`):
1. **Migration v6→v7 & Direct v3→v7 Channel Rebuild**:
   - Standalone `v3->v4`, `v4->v5`, `v5->v6`, `v6->v7` (`story-pre-v7-*`), and direct `v3->v7` (`story-pre-v7-*`) all create `VACUUM INTO` backups, pass `PRAGMA foreign_key_check`, preserve FTS5 triggers, AND verify actual inserts of `board:town`, `letter:p_...`, `notice:guild` into `event`, `threads`, and `held_drafts`!
2. **S3 Streaming Suppression, Story-Cast Authorization & Canonical Pair Threads**:
   - `StreamingSurfaceFilter` strips `<sms>`/`<letter>` split across arbitrary chunks BEFORE every `report_progress` publication (0 private text in progress events!), suppressing malformed/oversized/excess/unauthorized-recipient bodies cleanly.
   - `Yuna <-> Me` and `Minji <-> Me` create distinct canonical pair channels (`dm:p_...`) with isolated viewer-scoped `thread_read_states` and dynamically computed `unread_count` (`surface_list_threads_v1` returns ONLY threads where `viewer_id ∈ participants`); attempting to append or generate with a mismatched audience OR a third-party `user_actor_id` on a canonical DM channel (even when no thread row exists yet!) is rejected with `VALIDATION_ERROR` BEFORE loading history or expanding `story_cast`, and historical events are audience-validated before prompt inclusion!
   - Dispatch targeting an outsider not in `story_cast(story_id)` is rejected (0 linked events, body suppressed); held-draft `<sms>` persists `held_draft_dispatches`, revalidates on `CommitAnyway`, and drops on `Discard`!
3. **S2 Destination-Audience Handoff, Unconditional Cross-Channel Memory Isolation & Purge-Safe Dynamic Recap**:
   - `Yuna–Minji` DM excluding `Me` CANNOT enter a `Yuna–Me` transition (`full_destination_audience` derived unconditionally from authoritative `story.persona_id`!), AND notes/episodes/arc_blocks/memories derived from `Yuna–Minji` DM (including pinned & compressed) NEVER leak into EITHER a `Yuna–Me` `scene` (even if caller omits `persona_id` from `audience_ids`, updating `generation_phase4_tests.rs:433–441`) OR a `Yuna–Me` canonical `dm:p_*` / `letter:p_*` prompt (explicit cross-pair regression test)!
   - `confirm = false` writes 0 DB rows & 0 LLM calls; `confirm = true` writes neutral transition event (0 copied source text!), and `prompt.rs` dynamically renders surviving authorized source winners strictly in **Zone 2** (keeping Zone 1 `prefix_hash` byte-identical!); purging a bridged source DM immediately removes it from FTS, ReadView, and future prompts!
4. **S9 Chronological ReadView, Validated Annotations & Self-Healing Progress**:
   - Combines all channels chronologically with chapter splits & era-aware `render_style`, enforcing strict `viewer_id ∈ event_audience`.
   - Rejects annotations on invisible events & cross-viewer `id` updates; invalidates stale highlight offsets after event `EditBody` or `SelectSwipe`; repairs `read_progress` & `chapter_index` after delete/purge/fork!
5. **S4 & S12 Conservative Routines, Claim-First Proactive Delivery, `task_type`-Selected Cancel, Delayed-Queue Midnight Cooldown/Cap, Rollover & Snapshot Conflict**:
   - Wildcard `Sleep` overrides channel-specific `Free` (`severity DESC > specificity DESC`); overlapping routines preserve immutable `precedence_key` across forks.
   - `"proactive_contact"` authoritative reservation inside live-gate tx converts budget/paid-disabled rejection into a receipted `skipped` outcome with 0 LLM calls & 0 ledger rows!
   - Runtime `submit_custom` failure (`QueueFull`/`IdempotencyConflict`), `ProactiveDeliverExecutor` preparation errors, AND generic `task_cancel_v1` of a queued `Pending` proactive task ALL immediately terminalize the claim (`admission_failed`/`failed`/`cancelled`, 0 stranded rows!); crash between claim and `submit_custom` reconciles cleanly at startup (`admission_interrupted`, 0 replays); crash after receipt promotes cleanly!
   - `guard_transition`, startup reconciliation, AND `schedule_cancel_event_v1` ALL verify authoritative `task_type == "proactive_deliver_v1"` + matching `spec.scheduled_event_id` (explicit collision regressions proving a non-proactive task with `request_id = "proactive:{event_id}"` is NEVER cancelled or modified during `schedule_cancel_event_v1` or startup reconciliation, and `guard_transition` locks non-proactive tasks on `task.id`!); concurrent `BusyWake` nudges coalesce into 1 row (`idx_scheduled_active_wake`); **delayed-queue midnight regression**: event claimed before UTC midnight, queued longer than cooldown, dispatched & delivered after UTC midnight stamps `dispatched_at_ms`/`delivered_at_ms`/`quota_day_utc`, blocking immediate follow-up via rolling `delivered_at_ms` cooldown and charging the post-midnight day's quota; production IPC rejects `now_real_ms`/`deterministic_roll_milli` overrides!
   - **Proactive 21-event rollover**: proactive delivery succeeds cleanly on a rollover-eligible 21-event timeline (persisting guarded rollover inside live-gate tx with 0 false `cache_epoch_changed` conflicts after billing!); mid-flight timeline/edit/purge conflict during `ProactiveDeliverExecutor` settles usage without appending stale content or auto-retrying!
   - Forking never copies pending `scheduled_events` to children.
6. All Phase 0–4 tests + `committed_bindings_match_exported_contract` (0-diff) + `phase5-v1.fixtures.json` strict deserialization test PASS!

Lightweight Test Frontend (`src/**` — Gemini Helium):
- Add `Surfaces & Schedule` tab (Era skin switcher, viewer-scoped Phone/Letter threads, S2 Handoff preview/confirm, S9 ReadView chapters + annotations + viewer switcher, S4/S12 Routine/Policy/Proactive/Busy-Wake controls) backed by frozen `bindings.ts`, `phase5Mock.ts`, `phase5Store.svelte.ts`, and Vitest tests (`pnpm check`, `pnpm test:run`, `pnpm build`, `bindings.ts` 0-diff).
