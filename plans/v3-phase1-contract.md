# Sandcastle v3 — Phase 1 Canonical Domain & IPC Contract (Agent-to-Agent Spec)

> **Baseline**: Phase 0 PASS (`cfa2f856`, verified Windows + Android 16 binaries at `1aa59bfd`).
> **Language**: English (agent-to-agent canonical contract for Antigravity, GPT Astra 6.3, and Gemini Helium).
> **Rule**: Phase 0 shell, `crates/task-core`, and Phase 0 IPC commands (`*_v1`) MUST remain 100% backward-compatible with zero regression to shutdown, OS locking, degraded startup, panic unwinding, or `bindings.ts` 0-diff guarantees.

---

## 1. Workspace Crate DAG & Ownership Boundaries

```
Cargo.toml workspace members:
  - crates/task-core       (Phase 0 — untouched domain-agnostic task engine, owns tasks.db)
  - crates/story-core      (Phase 1 — Story/Person/Event/CoW/Clock/Threads/Trash/FTS5, owns story.db & StoryDbActor)
  - crates/memory-core     (Phase 1 — 3-Layer + 3-Tier Memory, witness isolation, inductive CoW; depends ONLY on story-core)
  - crates/provider-core   (Phase 1 — Catalog, SecretStore trait, BudgetPolicy/Ledger, 2-Zone/4-Bucket planner, FakeAdapter; ZERO dep on story/memory/task)
  - src-tauri              (Composition root: AppState, LifecycleController, OS keyring boundary, IPC v1, export-bindings)
```

- **Strict acyclic dependency rule**:
  - `task-core` depends on NO product domain crate.
  - `provider-core` depends on NO other workspace crate (`story-core`, `memory-core`, `task-core`).
  - `story-core` depends on NO other workspace crate.
  - `memory-core` depends ONLY on `story-core`.
  - `src-tauri` depends on all four crates and wires them together.
- **Code hygiene (inherited from Phase 0)**:
  - Every non-test crate root MUST carry `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`.
  - Release profile remains `panic = "unwind"`, `debug = 1`, `strip = false`.

---

## 2. Two-DB Single-Writer Actor Architecture & Unified Bounded Shutdown

### 2.1 Why Two SQLite Databases
1. **`tasks.db`** (`TaskDbActor`, owned by `crates/task-core`): High-frequency task lifecycle transitions, attempts, dispatch certainty, recovery. Completely isolated from domain schemas.
2. **`story.db`** (`StoryDbActor`, owned by `crates/story-core`): Single SQLite file holding `story-core` (`0001_story_v1.sql`), `memory-core` (`0002_memory_v1.sql`), and `provider-core` metadata/budget (`0003_provider_meta_v1.sql`).
   - Dedicated OS thread owns the sole `rusqlite::Connection` — NEVER `std::sync::Mutex<Connection>` inside Tokio async workers.
   - Because `story`, `memory`, and `budget_ledger`/`cache_diagnostics` share `story.db` on one `StoryDbActor`, event edits + CoW child snapshots + memory cascade invalidation execute in **one atomic `BEGIN IMMEDIATE` transaction**.

### 2.2 Inversion-of-Control Hook (`EventMutationHook`)
To avoid circular dependencies while preserving single-transaction ACID guarantees:
- `crates/story-core` defines:
  ```rust
  pub struct MutationContext<'a> {
      pub branch_id: &'a str,
      pub seq: i64,
      pub new_rev: i64,
      pub is_delete: bool,
  }

  pub trait EventMutationHook: Send + Sync {
      fn before_event_mutated(
          &self,
          tx: &rusqlite::Transaction<'_>,
          ctx: &MutationContext<'_>,
      ) -> Result<(), StoryCoreError>;
  }
  ```
  *(Note: `story-core` bumps `story_meta.revision` once to `new_rev` inside the `BEGIN IMMEDIATE` tx and exports a read helper `lineage_of(tx, branch_id)` returning `(story_id, depth, upto_seq, upto_rev)` so `memory-core` uses the exact same `LINE` CTE inside the transaction.)*
- `crates/story-core` also accepts an ordered list of extra migration modules `Vec<SchemaMigration>` (`id: u32`, `name: &'static str`, `sql: &'static str`) when opening `StoryDbActor`, so `src-tauri` registers:
  - `(1, "0001_story_v1", story_core::SCHEMA_V1_SQL)`
  - `(2, "0002_memory_v1", memory_core::SCHEMA_V1_SQL)`
  - `(3, "0003_provider_meta_v1", provider_core::SCHEMA_V1_SQL)`
- `crates/memory-core` implements `MemoryMutationHook: EventMutationHook`.
- `StoryDbActor` exposes `execute_read<R>` and `execute_write<R>` transaction closures (typed internal commands or bounded `SyncSender` closures `Box<dyn FnOnce(&mut rusqlite::Connection) + Send>`) so `memory-core` and `provider-core` DB operations run exclusively on the single-writer OS thread with bounded queue capacity (`STORY_DB_QUEUE_FULL`) and a dedicated `DrainAndClose` control channel (mirroring Phase 0 `TaskDbActor`!).

### 2.3 Startup, Failure Cleanup & Unified Bounded Shutdown (`4,000ms` total budget)
1. **Startup sequence (inside `setup()` async task, non-panicking)**:
   - Acquire `InstanceLock` → inspect/write `SessionSentinel` → open `TaskManager` (`tasks.db`) → open `StoryStore` (`story.db`, passing `MemoryMutationHook` + migrations `1..=3`) → initialize `SecretStore`.
   - **No-leak failure rule**: If `StoryStore::open_file` fails AFTER `TaskManager::open_file` already succeeded, `setup()` MUST explicitly call `let outcome = mgr.shutdown(SHUTDOWN_DEADLINE).await;` to drain and close `TaskDbActor` BEFORE calling `lifecycle.complete_startup_failed(...)`.
   - **Startup cleanup drain failure propagation (P0 guard)**: If `mgr.shutdown(SHUTDOWN_DEADLINE).await` returns `ShutdownDrainOutcome::TimedOutOrDegraded`, `setup()` MUST pass `unclean_exit_forced = true` to `LifecycleController` (persisted via an `AtomicBool` on `LifecycleController`, e.g. `lifecycle.force_unclean_exit("STARTUP_CLEANUP_DEGRADED")` before `complete_startup_failed(...)`). Whenever `unclean_exit_forced == true`, `LifecycleController::run_bounded_shutdown()` MUST treat the overall drain outcome as `false` (`clean_exit: false`, `DegradedExit`) and MUST NOT release `InstanceLock` prior to OS process exit.
   - In `InitializationFailed` / `Degraded`: `health_v1` and `diag_tail_v1` remain operational; `story_*_v1`, `memory_*_v1`, and `provider_*_v1` return `IpcErrorV1 { code: "STORY_STORE_UNAVAILABLE", retryable: true, .. }`.
   - If `StoryDbActor` thread panics/exits unexpectedly at runtime, any caller encountering channel disconnect transitions `LifecycleController` to `Degraded("STORY_DB_ACTOR_LOST")`.
2. **Unified Bounded Shutdown Drain (`SHUTDOWN_DEADLINE = 4,000ms`)**:
   - `AppState` registers ONE composite `ResourceDrainFn` on `LifecycleController` that executes with the shared deadline:
     1. Drain `TaskManager` FIRST (cancels/aborts workers that could write to `story.db`, marks non-terminal tasks `Interrupted`, drains & closes `TaskDbActor`).
     2. ONLY if `TaskManager` workers settled (0 leaked workers), drain & close `StoryDbActor` using the remaining deadline budget. (If workers leaked, still signal `StoryDbActor` to stop accepting normal writes, attempt bounded close with remaining budget, and return `ResourceDrainOutcome::TimedOutOrDegraded`.)
     3. Return `ResourceDrainOutcome::ClosedCleanly` ONLY IF BOTH `TaskManager`/`TaskDbActor` AND `StoryDbActor` closed cleanly within the 4,000ms deadline with 0 leaked workers.
   - `SessionSentinel` writes `clean_exit: true` and `InstanceLock` releases ONLY on `ClosedCleanly`; otherwise `clean_exit: false` and `InstanceLock` stays held until OS process exit.

---

## 3. `story.db` Unified Schema v1 & Migration / Backup / Rollback Strategy

### 3.1 PRAGMAs & Schema Version Guard
On every `story.db` open:
- Apply & verify effective values:
  - `PRAGMA journal_mode = WAL;`
  - `PRAGMA synchronous = FULL;`
  - `PRAGMA foreign_keys = ON;`
  - `PRAGMA busy_timeout = 500;`
- Track schema version in `story_meta(id INTEGER PRIMARY KEY CHECK (id = 1), database_id TEXT NOT NULL, schema_version INTEGER NOT NULL, revision INTEGER NOT NULL DEFAULT 0)`.
- **Future-version guard**: If `story_meta.schema_version > max_registered_migration_id`, abort open with `StoryCoreError::SchemaTooNew { found, supported }` (maps to `STORY_DB_SCHEMA_TOO_NEW`). NEVER downgrade or auto-reset!
- **Pre-migration automatic backup**: If `story_meta` exists with `0 < current_version < target_version`:
  - Ensure `<data_dir>/backups/` exists.
  - Execute `VACUUM INTO ?1` writing `<data_dir>/backups/story-pre-v<target>-<epoch_ms>.db` (canonicalized, bound as SQLite parameter — NO string interpolation!).
  - Prune old `story-pre-v*.db` backups keeping the 5 newest.
  - If backup fails, abort migration immediately before mutating `story.db`.
- **Atomic per-migration transaction + FK audit**:
  - Execute each pending migration inside `BEGIN IMMEDIATE ... COMMIT`.
  - Immediately before `COMMIT`, run `PRAGMA foreign_key_check;` — if ANY row is returned, `ROLLBACK` and return `StoryCoreError::MigrationIntegrityFailed`.

### 3.2 `0001_story_v1.sql` (`crates/story-core`)
Core tables:
- `story_meta(id INTEGER PRIMARY KEY CHECK (id = 1), database_id TEXT NOT NULL, schema_version INTEGER NOT NULL, revision INTEGER NOT NULL DEFAULT 0)`
- `person(id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0), kind TEXT NOT NULL CHECK (kind IN ('character', 'cast', 'persona')), name TEXT NOT NULL CHECK (length(trim(name)) > 0), card_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(card_json)), meta_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta_json)), deleted_at INTEGER, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)`
- `story(id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0), title TEXT NOT NULL CHECK (length(trim(title)) > 0), parent_id TEXT REFERENCES story(id), fork_seq INTEGER CHECK (fork_seq > 0), fork_revision INTEGER CHECK (fork_revision >= 0), persona_id TEXT REFERENCES person(id), clock_driver TEXT NOT NULL DEFAULT 'manual' CHECK (clock_driver IN ('realtime', 'narrative', 'manual')), clock_at INTEGER NOT NULL, clock_anchor_real_at INTEGER, clock_paused INTEGER NOT NULL DEFAULT 0 CHECK (clock_paused IN (0, 1)), clock_cap_hours INTEGER CHECK (clock_cap_hours IS NULL OR clock_cap_hours >= 0), cache_epoch INTEGER NOT NULL DEFAULT 1 CHECK (cache_epoch >= 1), meta_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta_json)), deleted_at INTEGER, purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1)), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, CHECK ((parent_id IS NULL) = (fork_seq IS NULL) AND (parent_id IS NULL) = (fork_revision IS NULL)))`
  - Note: `clock_at` and `clock_anchor_real_at` are Unix epoch milliseconds (`INTEGER`, i64) for deterministic arithmetic and timezone-free Story Clock math (converted to `YYYY-MM-DD` UTC/story-tz dates when formatting Zone 1 fixed absolute dates). `fork_revision` snapshots `story_meta.revision` at the exact moment `story_fork_v1` commits, preventing same-`seq` post-fork parent memory insertions from leaking into pre-existing child forks!
  - Index: `CREATE INDEX idx_story_children ON story(parent_id, fork_seq) WHERE parent_id IS NOT NULL AND purged = 0;`
- `event(story_id TEXT NOT NULL REFERENCES story(id), seq INTEGER NOT NULL CHECK (seq > 0), uid TEXT NOT NULL UNIQUE CHECK (length(trim(uid)) > 0), origin_uid TEXT, at_ms INTEGER NOT NULL, real_at_ms INTEGER NOT NULL, channel TEXT NOT NULL CHECK (channel IN ('scene', 'feed') OR channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'), kind TEXT NOT NULL CHECK (length(trim(kind)) > 0), actor_id TEXT REFERENCES person(id), actor_name TEXT, place TEXT, body TEXT NOT NULL, meta_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(meta_json) AND json_type(meta_json) = 'object'), deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1)), purged INTEGER NOT NULL DEFAULT 0 CHECK (purged IN (0, 1)), rev INTEGER NOT NULL DEFAULT 1 CHECK (rev >= 1), base_rev INTEGER, origin_device_id TEXT, PRIMARY KEY (story_id, seq)) WITHOUT ROWID`
  - Index: `CREATE INDEX idx_event_actor ON event(actor_id, story_id, seq) WHERE actor_id IS NOT NULL;`
- `event_audience(story_id TEXT NOT NULL, seq INTEGER NOT NULL, person_id TEXT NOT NULL REFERENCES person(id), PRIMARY KEY (story_id, seq, person_id), FOREIGN KEY (story_id, seq) REFERENCES event(story_id, seq)) WITHOUT ROWID`
  - Index: `CREATE INDEX idx_event_audience_person ON event_audience(person_id, story_id, seq);`
- `event_fts_map(id INTEGER PRIMARY KEY, story_id TEXT NOT NULL, seq INTEGER NOT NULL, UNIQUE (story_id, seq))`
- `CREATE VIRTUAL TABLE event_body_fts USING fts5(body, tokenize = 'trigram');`
  - Triggers: `event_fts_insert` (`WHEN new.deleted = 0 AND new.purged = 0`), `event_fts_update` (`AFTER UPDATE OF body, deleted, purged`), `event_fts_delete` (`AFTER DELETE`).
- `threads(id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0), story_id TEXT NOT NULL REFERENCES story(id), channel TEXT NOT NULL CHECK (channel IN ('scene', 'feed') OR channel GLOB 'dm:?*' OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'), skin TEXT NOT NULL DEFAULT 'chat' CHECK (skin IN ('chat', 'phone', 'letter', 'notice')), created_at INTEGER NOT NULL, UNIQUE (story_id, channel))`
- `thread_events(story_id TEXT NOT NULL, seq INTEGER NOT NULL, thread_id TEXT NOT NULL REFERENCES threads(id), op TEXT NOT NULL CHECK (op IN ('create', 'invite', 'leave', 'rename', 'delete')), payload_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(payload_json) AND json_type(payload_json) = 'object'), PRIMARY KEY (story_id, seq), FOREIGN KEY (story_id, seq) REFERENCES event(story_id, seq)) WITHOUT ROWID`
- `thread_prefs(story_id TEXT NOT NULL REFERENCES story(id), thread_id TEXT NOT NULL REFERENCES threads(id), prefs_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(prefs_json) AND json_type(prefs_json) = 'object'), PRIMARY KEY (story_id, thread_id)) WITHOUT ROWID`

### 3.3 `0002_memory_v1.sql` (`crates/memory-core` — Append-Only MVCC)
Clean v1 schema baking in ALL Phase 2-A, 2-B, and 3.5 (`0021`) CoW & witness invariants via **Immutable Append-Only MVCC**:
- **Zero in-place `UPDATE` on memory rows** and **zero downward child-snapshot pushing for memories**! Every memory insert, edit, pin, suppress, upsert, or `stale`/`expired` invalidation appends a new immutable version row stamped with `(story_id, origin_seq, created_rev = bumped story_meta.revision)` and a fresh UUID `id`.
- Because every historical version remains intact with its original `(origin_seq, created_rev)`, **both existing and future nested forks** at any `(fork_seq, fork_revision)` resolve the exact historical state via `LINE(story_id, depth, upto_seq, upto_rev)` with `ORDER BY depth ASC, created_rev DESC LIMIT 1` per logical key!
- Tables:
  - `short_term_notes(id TEXT PRIMARY KEY NOT NULL, story_id TEXT NOT NULL REFERENCES story(id), kind TEXT NOT NULL CHECK (kind IN ('intent', 'goal', 'rule', 'turn')), note_key TEXT NOT NULL CHECK (length(trim(note_key)) > 0), body TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'done', 'expired')), pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)), user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)), suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)), origin_seq INTEGER NOT NULL CHECK (origin_seq >= 0), created_rev INTEGER NOT NULL CHECK (created_rev >= 0), scope_chapter_seq INTEGER, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, UNIQUE (story_id, kind, note_key, created_rev))`
    - Note: `origin_seq` is `NOT NULL` (defaults at Rust write layer to branch `tip_seq`, or `0` if empty story, on new inserts; preserved from the target version on in-place edit/pin/suppress/expire).
  - `short_term_note_witnesses(note_id TEXT NOT NULL REFERENCES short_term_notes(id) ON DELETE CASCADE, person_id TEXT NOT NULL REFERENCES person(id), PRIMARY KEY (note_id, person_id)) WITHOUT ROWID`
  - `episodes(id TEXT PRIMARY KEY NOT NULL, lineage_id TEXT NOT NULL CHECK (length(trim(lineage_id)) > 0), story_id TEXT NOT NULL REFERENCES story(id), start_seq INTEGER NOT NULL CHECK (start_seq > 0), end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq), created_rev INTEGER NOT NULL CHECK (created_rev >= 0), story_date TEXT NOT NULL, title TEXT NOT NULL, summary TEXT NOT NULL, quotes_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(quotes_json)), status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')), pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)), user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)), suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)), source_hash TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, UNIQUE (story_id, lineage_id, created_rev))`
  - `episode_witnesses(episode_id TEXT NOT NULL REFERENCES episodes(id) ON DELETE CASCADE, person_id TEXT NOT NULL REFERENCES person(id), PRIMARY KEY (episode_id, person_id)) WITHOUT ROWID`
  - `world_facts(id TEXT PRIMARY KEY NOT NULL, story_id TEXT NOT NULL REFERENCES story(id), kind TEXT NOT NULL CHECK (kind IN ('event', 'place', 'item', 'promise')), fact_key TEXT NOT NULL CHECK (length(trim(fact_key)) > 0), title TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'ongoing' CHECK (status IN ('ongoing', 'done', 'cancelled', 'stale')), detail TEXT NOT NULL DEFAULT '', origin_seq INTEGER NOT NULL CHECK (origin_seq >= 0), created_rev INTEGER NOT NULL CHECK (created_rev >= 0), story_date TEXT NOT NULL DEFAULT '', volatile INTEGER NOT NULL DEFAULT 0 CHECK (volatile IN (0, 1)), pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)), user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)), suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, UNIQUE (story_id, kind, fact_key, created_rev))`
  - `world_fact_witnesses(fact_id TEXT NOT NULL REFERENCES world_facts(id) ON DELETE CASCADE, person_id TEXT NOT NULL REFERENCES person(id), PRIMARY KEY (fact_id, person_id)) WITHOUT ROWID`
  - `character_beliefs(id TEXT PRIMARY KEY NOT NULL, story_id TEXT NOT NULL REFERENCES story(id), owner_id TEXT NOT NULL REFERENCES person(id), topic_key TEXT NOT NULL CHECK (length(trim(topic_key)) > 0), value TEXT NOT NULL, detail TEXT NOT NULL DEFAULT '', source_kind TEXT NOT NULL DEFAULT 'witnessed' CHECK (source_kind IN ('witnessed', 'heard', 'inferred', 'user')), origin_fact_id TEXT REFERENCES world_facts(id) ON DELETE SET NULL, origin_seq INTEGER NOT NULL CHECK (origin_seq >= 0), created_rev INTEGER NOT NULL CHECK (created_rev >= 0), is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)), status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')), pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)), user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)), suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)), updated_at INTEGER NOT NULL, UNIQUE (story_id, owner_id, topic_key, created_rev))`
  - `character_memories(id TEXT PRIMARY KEY NOT NULL, story_id TEXT NOT NULL REFERENCES story(id), owner_id TEXT NOT NULL REFERENCES person(id), topic_key TEXT NOT NULL CHECK (length(trim(topic_key)) > 0), summary TEXT NOT NULL, emotion TEXT NOT NULL DEFAULT '', tension TEXT NOT NULL DEFAULT '', origin_seq INTEGER NOT NULL CHECK (origin_seq >= 0), created_rev INTEGER NOT NULL CHECK (created_rev >= 0), story_date TEXT NOT NULL DEFAULT '', is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0, 1)), status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'resolved', 'stale')), pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)), user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)), suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, UNIQUE (story_id, owner_id, topic_key, created_rev))`
  - `arcs(id TEXT PRIMARY KEY NOT NULL, lineage_id TEXT NOT NULL CHECK (length(trim(lineage_id)) > 0), story_id TEXT NOT NULL REFERENCES story(id), tier INTEGER NOT NULL CHECK (tier IN (2, 3)), start_seq INTEGER NOT NULL CHECK (start_seq > 0), end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq), created_rev INTEGER NOT NULL CHECK (created_rev >= 0), start_date TEXT NOT NULL, end_date TEXT NOT NULL, title TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')), pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)), user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)), suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, UNIQUE (story_id, lineage_id, created_rev))`
  - `arc_blocks(id TEXT PRIMARY KEY NOT NULL, lineage_id TEXT NOT NULL CHECK (length(trim(lineage_id)) > 0), arc_id TEXT NOT NULL REFERENCES arcs(id) ON DELETE CASCADE, arc_lineage_id TEXT NOT NULL CHECK (length(trim(arc_lineage_id)) > 0), story_id TEXT NOT NULL REFERENCES story(id), start_seq INTEGER NOT NULL CHECK (start_seq > 0), end_seq INTEGER NOT NULL CHECK (end_seq >= start_seq), witness_key TEXT NOT NULL CHECK (length(trim(witness_key)) > 0), created_rev INTEGER NOT NULL CHECK (created_rev >= 0), summary TEXT NOT NULL, quotes_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(quotes_json)), status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'stale')), pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)), user_override INTEGER NOT NULL DEFAULT 0 CHECK (user_override IN (0, 1)), suppressed INTEGER NOT NULL DEFAULT 0 CHECK (suppressed IN (0, 1)), source_hash TEXT NOT NULL DEFAULT '', created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL, UNIQUE (story_id, arc_lineage_id, witness_key, created_rev), UNIQUE (story_id, lineage_id, created_rev))`
  - `arc_block_witnesses(block_id TEXT NOT NULL REFERENCES arc_blocks(id) ON DELETE CASCADE, person_id TEXT NOT NULL REFERENCES person(id), PRIMARY KEY (block_id, person_id)) WITHOUT ROWID`
  - `memory_sources(memory_kind TEXT NOT NULL CHECK (memory_kind IN ('episode', 'world_fact', 'character_belief', 'character_memory', 'arc_block')), memory_id TEXT NOT NULL, story_id TEXT NOT NULL REFERENCES story(id), event_seq INTEGER NOT NULL, PRIMARY KEY (memory_kind, memory_id, story_id, event_seq)) WITHOUT ROWID`
  - `memory_edges(parent_kind TEXT NOT NULL CHECK (parent_kind IN ('episode', 'arc_block')), parent_lineage_id TEXT NOT NULL, child_kind TEXT NOT NULL CHECK (child_kind IN ('arc_block')), child_lineage_id TEXT NOT NULL, story_id TEXT NOT NULL REFERENCES story(id), PRIMARY KEY (parent_kind, parent_lineage_id, child_kind, child_lineage_id, story_id)) WITHOUT ROWID`
  - `memory_invalidations(memory_kind TEXT NOT NULL CHECK (memory_kind IN ('short_term_note', 'episode', 'world_fact', 'character_belief', 'character_memory', 'arc', 'arc_block')), memory_id TEXT NOT NULL, story_id TEXT NOT NULL REFERENCES story(id), created_rev INTEGER NOT NULL CHECK (created_rev >= 0), source_event_seq INTEGER NOT NULL CHECK (source_event_seq > 0), PRIMARY KEY (memory_kind, memory_id, story_id, created_rev)) WITHOUT ROWID`
  - Indexes on `(story_id, created_rev DESC)`, `memory_sources(story_id, event_seq)`, and `memory_invalidations(memory_kind, memory_id, story_id, created_rev)` for fast winner resolution and event invalidation lookup.

### 3.4 `0003_provider_meta_v1.sql` (`crates/provider-core`)
- `provider_profiles(id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0), name TEXT NOT NULL CHECK (length(trim(name)) > 0), provider_kind TEXT NOT NULL CHECK (provider_kind IN ('openai', 'claude', 'gemini', 'vertex', 'novelai', 'fake')), base_url TEXT NOT NULL DEFAULT '', default_model TEXT NOT NULL CHECK (length(trim(default_model)) > 0), secret_ref TEXT, max_context_tokens INTEGER NOT NULL CHECK (max_context_tokens > 0), max_output_tokens INTEGER NOT NULL CHECK (max_output_tokens > 0 AND max_output_tokens < max_context_tokens), enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)`
- `budget_policy(id INTEGER PRIMARY KEY CHECK (id = 1), auto_paid_enabled INTEGER NOT NULL DEFAULT 0 CHECK (auto_paid_enabled IN (0, 1)), daily_limit_microusd INTEGER CHECK (daily_limit_microusd IS NULL OR daily_limit_microusd >= 0), monthly_limit_microusd INTEGER CHECK (monthly_limit_microusd IS NULL OR monthly_limit_microusd >= 0), updated_at INTEGER NOT NULL)`
- `budget_ledger(id TEXT PRIMARY KEY NOT NULL, request_id TEXT NOT NULL UNIQUE, profile_id TEXT NOT NULL REFERENCES provider_profiles(id), call_kind TEXT NOT NULL CHECK (call_kind IN ('main_generate', 'memory_extract', 'memory_compress', 'proactive_contact', 'utility')), status TEXT NOT NULL CHECK (status IN ('reserved', 'settled', 'released', 'unresolved')), estimated_microusd INTEGER NOT NULL CHECK (estimated_microusd >= 0), settled_microusd INTEGER CHECK (settled_microusd IS NULL OR settled_microusd >= 0), input_tokens INTEGER, output_tokens INTEGER, cached_tokens INTEGER, cache_write_tokens INTEGER, created_at INTEGER NOT NULL, settled_at INTEGER)`
- `cache_diagnostics(id TEXT PRIMARY KEY NOT NULL, story_id TEXT NOT NULL REFERENCES story(id), epoch INTEGER NOT NULL CHECK (epoch >= 1), prefix_hash TEXT NOT NULL, prefix_tokens INTEGER NOT NULL, dynamic_tokens INTEGER NOT NULL, actual_cached_tokens INTEGER, cache_write_tokens INTEGER, break_reason TEXT, created_at INTEGER NOT NULL)`

---

## 4. Non-Negotiable Domain Invariants (Must Be Tested!)

1. **CoW Min-Depth + Latest-Rev Winner (`WINS`) & Fork-Revision Cutoff**: Every read path (`timeline`, `search`, `fork`, `memory_list`) resolves ancestors via `LINE(story_id, depth, upto_seq, upto_rev)` where root of query has `(depth = 0, upto_seq = i64::MAX, upto_rev = i64::MAX)` and each parent step has `(depth + 1, min(upto_seq, child.fork_seq), min(upto_rev, child.fork_revision))`.
   - For events: row matches `e.seq <= l.upto_seq`; winner per `seq` is minimum `depth` BEFORE filtering `deleted`/`purged`.
   - For memory rows (append-only MVCC): row matches BOTH sequence cutoff (`origin_seq <= l.upto_seq`, or `end_seq <= l.upto_seq` for `episodes`/`arcs`/`arc_blocks`) AND revision cutoff (`created_rev <= l.upto_rev`); winner `W` per logical key is **`ORDER BY l.depth ASC, row.created_rev DESC LIMIT 1`** BEFORE filtering `suppressed`/`status`.
   - **Revision-aware version invalidation check**: After selecting winner `W`, if `W.user_override == 0` AND `memory_invalidations` contains ANY row `(W.kind, W.id, l.story_id, inv.created_rev, inv.source_event_seq)` along `LINE` with `inv.created_rev <= l.upto_rev` AND `inv.source_event_seq <= l.upto_seq`, then `W`'s effective status is `'expired'` (for `short_term_notes`) or `'stale'` (for all other memory kinds).
2. **Next-Seq Collision Guard**: `next_seq(story_id) = 1 + max(coalesce(max(own_event_seq), 0), coalesce(fork_seq, 0))` — never collides with inherited or shadow `seq`.
3. **Inductive Nested CoW Event Mutation (`A → B → C`) + Revision-Aware Version-Specific Memory Invalidation**:
   - Before mutating event `(branch_id, seq)`, in ONE `BEGIN IMMEDIATE` tx (which bumps `story_meta.revision` once to `new_rev`):
     - **Events** (keyed by exact `seq` — so a shadow at `seq` on a child `c` always shields `c`'s entire subtree): copy pre-mutation effective event + `event_audience` (fresh physical `uid`, preserved `origin_uid`) into every direct non-purged child `c` where `c.parent_id = branch_id AND c.fork_seq >= seq` lacking an own row at `(c.id, seq)`.
     - **Memories via `EventMutationHook::before_event_mutated(tx, &MutationContext { branch_id, seq, new_rev, is_delete })`**:
       - Because memory tables are **append-only MVCC**, prior rows on `branch_id` and ancestors are **NEVER modified in place** — so all existing AND future descendants automatically retain pre-mutation history via `LINE.upto_rev` with ZERO downward snapshot copying!
       - The hook queries **ALL reachable non-overridden (`user_override = 0`) memory versions across `LINE(branch_id)`** — including BOTH currently winning versions AND earlier versions shadowed by later `origin_seq` writes! — that depend on `seq` (via `memory_sources.event_seq = seq`, or `short_term_notes.origin_seq = seq`) with eligible status (`short_term_notes`: `active|done`; `world_facts`: `ongoing|done|cancelled`; `episodes`/`character_beliefs`/`arcs`/`arc_blocks`: `active`; `character_memories`: `active|resolved`), PLUS transitively dependent Tier 2/3 `arc_blocks` and `arcs` via `memory_edges(parent_lineage_id -> child_lineage_id)`.
       - For EVERY such dependent `(memory_kind, memory_id)`, insert a version-specific record into `memory_invalidations(memory_kind, memory_id, story_id = branch_id, created_rev = new_rev, source_event_seq = seq)`.
       - Result: Even if `B` shadowed `K1` (`seq=1`) with `K2` (`seq=2`) before deleting `seq=1`, `K1` STILL receives an invalidation record on `B` at `new_rev`, so any future fork `C` of `B` at `seq=1` (bypassing `K2`) sees `K1` as `stale` instead of resurrecting it — while `A` and pre-mutation siblings remain untouched and `user_override = 1` rows stay protected!
     - Write `branch_id`'s shadow event row, increment `rev`, and bump `story.cache_epoch += 1`.
4. **Unified `StoryClock`**: `effective_clock(story, now_real_ms, global_cap_hours)` is the sole clock calculation function:
   - `manual` or `narrative` or `clock_paused == true`: returns `clock_at` unchanged (`cap_exceeded = false`).
   - `realtime && !clock_paused`: computes `delta = max(0, now_real_ms - clock_anchor_real_at)`. Effective cap = `story.clock_cap_hours.unwrap_or(global_cap_hours)` (`0` = disabled). If `cap > 0` and `delta > cap * 3_600_000`, returns `cap_exceeded = true` and `clamped_clock_at = clock_at + cap_ms` (without auto-mutating DB on read!).
5. **Memory Branch Isolation (Append-Only MVCC), Witness Recomputation & Zero-Leak Group Projection (`S1`, `S10-A1..A7`)**:
   - All memory writes require explicit `story_id`, bump `story_meta.revision` to `new_rev`, and **APPEND a new immutable row** in `story_id` with `created_rev = new_rev` (never mutating any existing row in place!).
   - **Strict distinction between metadata mutations vs content-bearing upserts**:
     - **Metadata mutations** (`memory_mutate_item_v1` with `Pin`, `Unpin`, `Suppress`, `Unsuppress`): resolve the prior winner's **effective status** (including any active `memory_invalidations` along `LINE(story_id)`) BEFORE appending, and store that exact **effective status** (`stale`/`expired` if invalidated!) on the new version row while copying `witnesses` and `memory_sources`. Pinning or toggling flags on an effectively invalidated memory MUST NEVER resurrect it as `active`/`ongoing`!
     - **User explicit `Edit { text }`** (`memory_mutate_item_v1` with `Edit`): sets `user_override = 1`, copies `witnesses` and `memory_sources` from the prior winning version, and explicitly restores active status (`ongoing` for `world_facts`, `active` for all other kinds) because the user is authoring authoritative override content.
     - **Content-bearing upserts** (`memory_upsert_short_term_v1`, `memory_upsert_world_fact_v1`, `memory_upsert_belief_v1`, character memory upserts, and multi-event episode/arc-block writes): **NEVER copy prior witnesses or prior `memory_sources` from an older version!**
       - **Single-event memories** (`short_term_notes`, `world_facts`, `character_beliefs`, `character_memories`):
         - When `origin_seq > 0`, resolve the effective non-deleted event at `(story_id, origin_seq)` via `LINE + WINS` (returning `EVENT_NOT_FOUND` if missing/deleted) and obtain its effective `event_audience` `E`.
         - For witness-table kinds (`short_term_notes`, `world_facts`): stored witnesses MUST be `provided_witnesses ∩ E` (or `E` if omitted) — never widening beyond `E`.
         - For owner-scoped kinds (`character_beliefs`, `character_memories`): whenever `origin_seq > 0`, **REJECT with `VALIDATION_ERROR` unless `owner_id ∈ E`!**
         - For `memory_sources`-tracked single-event kinds (`world_fact`, `character_belief`, `character_memory`): record fresh `memory_sources` pointing ONLY to `origin_seq` (when `origin_seq > 0`). **`short_term_notes` is explicitly exempt from `memory_sources` writes** because its event dependency is tracked directly via `short_term_notes.origin_seq` (consistent with §3.3 `CHECK` and §4.3).
       - **Multi-event summaries** (`episodes`, `arc_blocks`, spanning `start_seq..=end_seq`):
         - Accept a non-empty list of contributing `source_seqs` (every `s` satisfying `start_seq <= s <= end_seq`), resolve every contributing non-deleted event via `LINE + WINS` (returning `EVENT_NOT_FOUND` if any is missing/deleted), and compute the intersection of their effective audiences `E_all = ⋂_{s ∈ source_seqs} audience(s)`.
         - Stored witnesses (`episode_witnesses` / `arc_block_witnesses`) MUST be `provided_witnesses ∩ E_all` (or `E_all` if omitted — preventing any private contributing event from leaking to absent viewers!).
         - Record EVERY contributing `s ∈ source_seqs` freshly in `memory_sources` (so editing any contributing event triggers §4.3 invalidation!).
   - Because `new_rev` is strictly greater than every pre-existing child's `fork_revision`, AND all older rows remain immutable in place:
     - Editing/pinning/suppressing/upserting in child `B` NEVER affects parent `A` or sibling `B2`.
     - Editing/inserting in parent `A` (even at the SAME `seq` without appending a new event!) NEVER leaks into pre-existing fork `B` (`created_rev > B.fork_revision`).
     - Even if `B` shadows key `K` at `origin_seq = 2`, `A` edits `K` at `rev = 10`, and a **FUTURE** fork `C` later forks `B` at `fork_seq = 1` (bypassing `B`'s shadow), `C`'s `LINE` for `A` has `upto_rev = min(C.fork_revision, B.fork_revision) < 10` and therefore STILL resolves `A`'s original pre-edit version of `K`!
   - `short_term_notes`, `episodes`, `world_facts`, `arc_blocks` filter strictly by `viewers`: every viewer in `viewers` MUST be in the row's witness set (0 leakage to absent characters).
   - `character_beliefs` / `character_memories` belong to `owner_id`: absent characters 100% excluded.
   - **Zero-leak S1 group-secret belief projection**:
     - When `group_secret_filter == false` (single-speaker or unrestricted diagnostic read): `MemorySnapshotV1.beliefs` returns owner-filtered `Vec<CharacterBeliefV1>` and `shared_beliefs` is empty.
     - When `group_secret_filter == true` (multi-speaker group prompt/query with `viewer_ids` containing `>= 2` speakers):
       - `MemorySnapshotV1.beliefs` MUST be **empty** (`[]`).
       - `MemorySnapshotV1.character_memories` MUST exclude ALL `is_private = 1` rows AND MUST exclude any row whose `origin_seq == 0` (unverified scope) OR whose originating event (`origin_seq > 0`, and any `memory_sources` event) does NOT include **every** speaker in `viewer_ids` inside its effective `event_audience`! (Thus a Yuna-only DM `character_memory` with `is_private = 0` NEVER leaks into a `[Yuna, Minji]` group query!)
       - `MemorySnapshotV1.shared_beliefs` returns `Vec<SharedBeliefProjectionV1>` where each entry has ONLY `{ topic_key: String, value: String, speaker_ids: Vec<String> }` — **physically excluding `detail`, `source_kind`, `origin_fact_id`, `origin_seq`, and any owner-specific provenance**!
       - A `topic_key` is included in `shared_beliefs` ONLY IF every speaker in `viewer_ids` has an active, non-suppressed, `is_private = 0` winning belief for `topic_key` AND all speakers' `value.trim().to_lowercase()` values are identical. (Thus if Yuna knows `value="5pm", detail="secret gift"` and Minji knows `value="5pm", detail=""`, the group projection emits ONLY `{ topic_key, value: "5pm", speaker_ids: [yuna, minji] }` with ZERO leakage of Yuna's `detail`!)
6. **Zero Secrets in SQLite / Logs / IPC**: `ProviderProfile` stores only `secret_ref`. `provider_set_secret_v1` writes only to `SecretStore` and returns `{ hasSecret: true }`. Secrets never appear in logs, errors, or snapshots.
7. **Zero Auto-Retry & Hard Pre-Flight Budget Guard**: `BudgetLedger::reserve` uses integer `microusd` inside a transaction (`daily` and `monthly` window sums of `reserved + settled + unresolved`). If `auto_paid_enabled == false` for background `call_kind` (`memory_extract`, `memory_compress`, `proactive_contact`) → `PAID_CALL_DISABLED` (`retryable: false`). If limit exceeded → `BUDGET_EXCEEDED` (`retryable: false`).
8. **Non-Overlapping 4-Bucket Context Planner (`plan_four_buckets`, S7-C)**:
   - `available = max_context_tokens.saturating_sub(max_output_tokens)`
   - `mandatory = static_system_tokens + current_user_input_tokens`
   - If `mandatory > available` OR `mandatory + pinned_memory_tokens > available`: return `Err(ContextLimitExceeded { mandatory, pinned, available })` → **0 API calls**.
   - `remaining = available - mandatory`
   - `b1 = min(remaining, pinned_memory_tokens + active_short_term_tokens + recent_k_tokens)` (recent_k strictly excludes `current_user_input`, filled in priority order: pinned → active_short_term → recent_k).
   - `after_b1 = remaining - b1`
   - `b2_budget = min(2_500, after_b1 * 20 / 100)` (Zone 2 dynamic memory)
   - `b3_budget = min(4_000, after_b1 * 25 / 100)` (Zone 1 long-term history, fixed per `cache_epoch`)
   - `b4_budget = after_b1 - b2_budget - b3_budget` (Zone 1 earlier confirmed history strictly prior to `recent_k`, guaranteeing `B1 ∩ B4 = ∅`)
   - Assert mathematically: `mandatory + b1 + b2_budget + b3_budget + b4_budget <= available`.
9. **Empty-String & 64-bit IPC Discipline**:
   - Every optional ID string (`""` or whitespace-only) normalizes to `None` at the IPC boundary; every required ID/name/key rejects empty/whitespace-only strings with `VALIDATION_ERROR`.
   - Every `i64`/`u64` (`seq`, `atMs`, `realAtMs`, `clockAtMs`, `forkSeq`, `cacheEpoch`, `rev`, `microusd`, `deletedAtMs`) crosses IPC as a decimal string.
10. **Safe Delete & FTS5 Hygiene**:
    - `event` purge clears `body=''`, sets `deleted=1, purged=1`, deletes `event_audience`, and removes FTS5 rows via trigger — zero FK violations, zero ghost FTS hits.
    - `story` / `person` soft-delete sets `deleted_at`; `event.actor_name` snapshot preserves historical display even after person deletion.

---

## 5. Frozen Phase 1 IPC v1 Contract (`src-tauri/src/ipc/contract.rs`)

All Phase 0 commands remain UNCHANGED. New commands added to `specta_builder()`:

### 5.1 Story Commands
- `story_create_person_v1(input: CreatePersonInputV1) -> Result<PersonRecordV1, IpcErrorV1>`
- `story_list_people_v1(include_deleted: bool) -> Result<Vec<PersonRecordV1>, IpcErrorV1>`
- `story_create_v1(input: CreateStoryInputV1) -> Result<StoryRecordV1, IpcErrorV1>`
- `story_list_v1(include_deleted: bool) -> Result<Vec<StoryRecordV1>, IpcErrorV1>`
- `story_append_event_v1(input: AppendEventInputV1) -> Result<EventRecordV1, IpcErrorV1>`
- `story_mutate_event_v1(input: MutateEventInputV1) -> Result<EventRecordV1, IpcErrorV1>` (edit body/delete/purge through `mutate_entry` + `EventMutationHook`!)
- `story_fork_v1(input: ForkStoryInputV1) -> Result<StoryRecordV1, IpcErrorV1>`
- `story_timeline_v1(story_id: String, channel: Option<String>, viewer_ids: Option<Vec<String>>, limit: u32) -> Result<StoryTimelineV1, IpcErrorV1>`
- `story_search_v1(story_id: String, query: String, viewer_ids: Option<Vec<String>>, limit: u32) -> Result<Vec<EventRecordV1>, IpcErrorV1>`
- `story_set_clock_v1(input: SetClockInputV1) -> Result<StoryClockSnapshotV1, IpcErrorV1>`
- `story_soft_delete_v1(target_kind: DeleteTargetKindV1, target_ids: Vec<String>) -> Result<SoftDeleteResultV1, IpcErrorV1>` (all targets or none)

### 5.2 Memory Commands (Branch-Explicit CoW!)
- `memory_upsert_short_term_v1(input: UpsertShortTermNoteInputV1) -> Result<ShortTermNoteV1, IpcErrorV1>`
- `memory_upsert_world_fact_v1(input: UpsertWorldFactInputV1) -> Result<WorldFactV1, IpcErrorV1>`
- `memory_upsert_belief_v1(input: UpsertBeliefInputV1) -> Result<CharacterBeliefV1, IpcErrorV1>`
- `memory_list_v1(query: MemoryQueryV1) -> Result<MemorySnapshotV1, IpcErrorV1>` (`storyId`, optional `viewerIds`, `groupSecretFilter`, `includeInactive`)
- `memory_mutate_item_v1(input: MutateMemoryItemInputV1) -> Result<MemoryMutationResultV1, IpcErrorV1>` (`storyId`, `kind`, `itemId`, `action: Pin | Unpin | Suppress | Unsuppress | Edit { text }`)

### 5.3 Provider, Secret & Budget Commands
- `provider_upsert_profile_v1(input: UpsertProviderProfileInputV1) -> Result<ProviderProfileV1, IpcErrorV1>`
- `provider_list_profiles_v1() -> Result<Vec<ProviderProfileV1>, IpcErrorV1>` (includes `hasSecret: bool`, NEVER raw secret!)
- `provider_set_secret_v1(profile_id: String, secret: Option<String>) -> Result<SecretStatusV1, IpcErrorV1>` (`None` or empty clears secret; never echoes value!)
- `provider_get_budget_v1() -> Result<BudgetSnapshotV1, IpcErrorV1>`
- `provider_set_budget_policy_v1(input: SetBudgetPolicyInputV1) -> Result<BudgetPolicyV1, IpcErrorV1>`
- `provider_plan_context_v1(input: ContextPlanInputV1) -> Result<ContextPlanResultV1, IpcErrorV1>` (exposes `plan_four_buckets` + S7-C hard-stop check over IPC!)

### 5.4 New Error Codes (`IpcErrorV1.code`)
- `STORY_STORE_UNAVAILABLE` (`retryable: true`)
- `STORY_DB_QUEUE_FULL` (`retryable: true`)
- `STORY_DB_SCHEMA_TOO_NEW` (`retryable: false`)
- `STORY_NOT_FOUND` / `PERSON_NOT_FOUND` / `EVENT_NOT_FOUND` / `MEMORY_ITEM_NOT_FOUND` / `PROVIDER_PROFILE_NOT_FOUND` (`retryable: false`)
- `VALIDATION_ERROR` (`retryable: false`)
- `FORK_SEQ_OUT_OF_RANGE` (`retryable: false`)
- `SECRET_STORE_ERROR` (`retryable: false`)
- `PAID_CALL_DISABLED` (`retryable: false`)
- `BUDGET_EXCEEDED` (`retryable: false`)
- `CONTEXT_LIMIT_EXCEEDED` (`retryable: false`)

---

## 6. Mandatory Phase 1 Verification Tests (P0 Gate)

Backend (`cargo test --workspace` & `clippy -D warnings`):
1. **Nested CoW `A → B → C` bidirectional isolation (`S10`)**: editing/deleting inherited events in `B` leaves `A` and `C` untouched; `next_seq` never collides with shadows; fresh physical `uid` per CoW shadow; FTS5 deleted/purged events never return ghost hits.
2. **Unified `StoryClock` (`S6`)**: `realtime`, `narrative`, `manual`, pause, 2-tier catch-up cap (story override vs global default vs `0` disabled), per-branch independence (`S10-A`).
3. **3-Layer Memory CoW & Witness Isolation (`S1`, `S7-B`, `S10-A1..A7`)**:
   - Child branch pin/suppress/edit does NOT pollute parent or sibling.
   - Parent branch edit/upsert/expiry after fork — **including inserting a brand-new memory into parent `A` at the SAME `seq` without appending a new event** — does NOT leak into existing fork `B` (`created_rev > B.fork_revision`).
   - Mid-branch `B` editing inherited event `seq` atomically records `memory_invalidations` on `B` for `B`'s dependent `ongoing`/`done`/`cancelled` `world_facts` + `active`/`done` `short_term_notes` + `active`/`resolved` `character_memories` + `active` `episodes`/`character_beliefs`/`arcs`/`arc_blocks` via `EventMutationHook` while `A` and `C` remain untouched via immutable MVCC, and `user_override=1` stays protected!
   - **Bypassed intermediate shadow regression (existing AND future nested forks)**:
     - Existing `C`: `A` owns belief `K=orig` (`origin_seq=1`); `B` forks `A` at `seq=1`, appends `seq=2`, upserts `K=B_val` (`origin_seq=2`); `C` forks `B` at `seq=1`; `A` edits `K=A_edit` → `C` retains `orig`, `B` retains `B_val`, `A` sees `A_edit`.
     - **Future `C` created AFTER ancestor mutation**: `A` owns `K=orig` (`origin_seq=1`); `B` forks `A` at `seq=1`, appends `seq=2`, upserts `K=B_val` (`origin_seq=2`); `A` edits `K=A_edit` (no child of `B` exists yet!); THEN `C` forks `B` at `seq=1` (bypassing `B`'s shadow) → `C` MUST still inherit `K=orig` via immutable MVCC (`created_rev <= min(C.fork_revision, B.fork_revision)`)!
     - **Future `C` does NOT resurrect invalidated shadowed memory**: `A` owns active belief `K1` derived from `seq=1`; `B` forks `A` at `seq=1`, appends `seq=2`, upserts `K2` at `seq=2` (shadowing `K1`); `B` deletes inherited event `seq=1`; THEN future `C` forks `B` at `seq=1` (bypassing `K2`) → `C` sees `K1` as `stale` via `memory_invalidations` (0 resurrection), while `A` still sees `K1` as `active`!
     - **Delete → Pin → Read does NOT resurrect invalidated memory**: deleting event `seq=1` marks dependent memory `K` effectively `stale` (via `memory_invalidations`); subsequently calling `Pin` on `K` appends a pinned version whose stored status remains `stale` (0 resurrection as `active`), while explicit `Edit` sets `user_override = 1`.
     - **Future fork with successive `arc_blocks` `end_seq` boundaries**: `A` creates `arc_block` `L` v1 (`start_seq=1, end_seq=2`) and later appends `L` v2 (`start_seq=1, end_seq=5`); a future fork `C` created at `fork_seq=2` MUST resolve `L` v1 (`end_seq=2 <= 2`) and NEVER leak v2 (`end_seq=5 > 2`).
   - **Same-key private-update & absent-owner DM regressions (zero witness/owner widening)**:
     - `world_fact` `K` initially witnessed by `[me, Yuna, Minji]` at `seq=1` receives a same-key content-bearing upsert from a Yuna-only DM (`seq=2`, audience `[me, Yuna]`) → the new version's witnesses MUST be recomputed via `provided ∩ audience` (`[me, Yuna]`), NEVER copied from `[me, Yuna, Minji]`, so Minji sees 0 confidential content!
     - Attempting `memory_upsert_belief_v1` (or `character_memory` upsert) with `owner_id = Minji` referencing a Yuna-only DM (`seq=2`, audience `[me, Yuna]`) MUST be rejected with `VALIDATION_ERROR`!
     - A Yuna-only DM (`seq=2`, audience `[me, Yuna]`) producing a `character_memory` owned by Yuna with `is_private = 0` MUST NOT be returned when querying `memory_list_v1` with `viewer_ids = [Yuna, Minji]` and `group_secret_filter = true` (0 confidential leakage)!
   - Secret DM `short_term_note` & `character_belief` (`is_private=1`) have 0 leakage to absent viewers; in `group_secret_filter = true` mode with unanimous `value="5pm"` where Yuna holds confidential `detail` and Minji does not, `beliefs` is empty and `shared_beliefs` projects ONLY `{ topic_key, value: "5pm", speaker_ids }` with ZERO `detail`/provenance leakage.
4. **Pre-Migration Backup & Future-Schema Guard**:
   - Upgrading an existing `story.db` creates `backups/story-pre-v*.db` via `VACUUM INTO`; simulated failing migration rolls back cleanly leaving backup intact; `schema_version > supported` returns `SchemaTooNew`.
5. **Provider Secret, Budget & 4-Bucket Planner (`S7-C`)**:
   - Zero raw secrets in SQLite/logs/DTOs; `BudgetLedger` enforces daily/monthly integer micro-USD hard caps and `auto_paid_enabled=false` rejection with 0 retries; `plan_four_buckets` guarantees `B1 ∩ B4 = ∅`, `mandatory + B1 + B2 + B3 + B4 <= available`, and returns `ContextLimitExceeded` (0 calls) when mandatory or pinned exceeds `available`.
6. **Unified Startup/Shutdown & Phase 0 Regression**:
   - If `story.db` open fails after `tasks.db` opened, `TaskDbActor` is drained cleanly (no leaked handles) and shell enters `InitializationFailed`; if that cleanup drain returns `TimedOutOrDegraded`, `unclean_exit_forced` is propagated so `run_bounded_shutdown` writes `clean_exit: false` and retains `InstanceLock` until process exit!
   - Composite shutdown drains `TaskManager` before closing `StoryDbActor` within 4,000ms.
   - All existing Phase 0 tests (`32` default + `35` fault-inject) + `committed_bindings_match_exported_contract` (0-diff) + `phase1-v1.fixtures.json` strict deserialization test PASS.

Lightweight Test Frontend (`src/**` — Gemini Helium):
- Tabbed Phase 1 test harness (`Tasks` | `Story & CoW` | `Provider & Budget` | `Memory`) wired strictly through `src/lib/bindings.ts` with fixture-backed mock (`""` empty string defaults, `null`, `CONTEXT_LIMIT_EXCEEDED`, `STORY_STORE_UNAVAILABLE`).
- `pnpm check` (0 errors) + `pnpm test:run` (all Phase 0 + Phase 1 Vitest tests pass) + `pnpm build`.
