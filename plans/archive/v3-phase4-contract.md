# Sandcastle v3 — Phase 4 Canonical 3-Layer Memory Extraction, Witness-Isolated Compression & Recall Contract (Agent-to-Agent Spec — Rev 5)

> **Baseline**: Phase 3 PASS (`81f28b2d`, Rust 104/104, fault-inject 107/107, clippy 0 warnings, Vitest 44/44, Windows release smoke 4/4, Android arm64 APK PASS, 4 live providers PASS).
> **Rule**: All Phase 0 (10), Phase 1 (22), Phase 2 (5), and Phase 3 (10) = 47 IPC commands, `story.db` migrations `1..=5`, `tasks.db` schema, and all Phase 0–3 stability/security/budget/cache invariants MUST remain 100% backward-compatible with zero regression (with migration assertions updated to v6 alongside retained standalone v3→v4 / v4→v5 tests).

---

## 1. Workspace Crate DAG (Strictly Acyclic!)

```
Cargo.toml workspace members (no new crates required):
  - crates/task-core       (UNTOUCHED in Phase 4)
  - crates/tavern          (UNTOUCHED in Phase 4)
  - crates/story-core      (add MEMORY_OPS_MIGRATION 0006_memory_ops_v1.sql [id=6], v6-guarded CoW snapshot/purge for memory_generation_usages, v6-guarded held_draft_memory_usages transfer/discard in resolve_held_draft, v6-guarded exact fork watermark recomputation; ZERO dep on memory/provider/task/tavern)
  - crates/memory-core     (depends ONLY on story-core — add extract.rs [bounded single-call 3-layer parser + homogeneous-audience/owner/override/staleness validator], compress.rs [canonical witness-partitioned Tier 2/3 planner + exact source_hash reuse + arc_block_memberships + version-specific memory_version_edges + downstream cascade invalidation], recall.rs [S7/S8 deterministic ranking, relative story-time formatting, keyword recall, UsedMemoryRef], memory_ops DB helpers)
  - crates/provider-core   (extend planner.rs with whole-record memory selector using Bucket 2 & returning exact accepted memory indices while preserving static 3/5 Zone 1 cap unchanged)
  - src-tauri              (Composition root: registers migrations 1..=6, registers MemoryExtractExecutor + MemoryCompressExecutor on TaskManager with AttemptFinalizeCoordinator & receipt promotion/guard, upgrades prompt.rs to S7/S8 recall + exact accepted provenance + single-speaker group:* privacy enforcement, persists memory_generation_usages / held_draft_memory_usages atomically, wires 8 new Phase 4 IPC v1 commands)
```

- Every non-test crate root retains `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`.

---

## 2. Schema Migration `0006_memory_ops_v1.sql` (`story.db`, schema v5 → v6)

Registered as `story_core::MEMORY_OPS_MIGRATION` (`id: 6, name: "0006_memory_ops_v1"`) and included in `StoryStore::open_file` (`[1, 2, 3, 4, 5, 6]`). Exercises `VACUUM INTO` backup (`story-pre-v6-*.db`) + atomic tx + `PRAGMA foreign_key_check`:

```sql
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
```

### CoW, Held-Draft, Fork & Migration Invariants
1. **v6 Table Guard (`memory_ops_installed(tx)`)**:
   - Every v6 operation inside `story-core` (`snapshot`, `mutate_event(Purge)`, `resolve_held_draft`, `story_fork`) MUST check `memory_ops_installed(tx)` (via `sqlite_master` check for `memory_generation_usages`, matching `library::installed(tx)`) so standalone v1–v5 unit tests remain 100% unaffected!
2. **CoW for `memory_generation_usages` (`crates/story-core/src/events.rs`)**:
   - Inside `snapshot(tx, target, e)` (when v6 installed): copy all rows from `memory_generation_usages WHERE story_id = ? AND event_seq = ?` into `(target, e.seq)`.
   - Inside `mutate_event(..., EventMutation::Purge)` (when v6 installed): execute **`DELETE FROM memory_generation_usages WHERE story_id = ? AND event_seq = ?`** (exact column name `event_seq`!), erasing purged provenance on the purged branch while preserving snapshotted children!
   - `memory_get_used_for_event_v1(story_id, event_seq)` resolves winning `owner_story_id` of `(story_id, event_seq)` via `LINE + WINS` (returning `EVENT_NOT_FOUND` if missing/deleted/purged) and reads `memory_generation_usages WHERE story_id = ? AND event_seq = ? ORDER BY position ASC`.
3. **Held-Draft Provenance Preservation (`crates/story-core/src/generation.rs`)**:
   - When `GenerateTaskExecutor::commit` creates a `held_draft`, it atomically inserts the exact accepted `used_memories` into `held_draft_memory_usages(draft_id, position, ...)` in the SAME `BEGIN IMMEDIATE` tx!
   - When `resolve_held_draft(tx, draft_id, commit_anyway)` runs (when v6 installed):
     - `commit_anyway == true`: atomically copy `held_draft_memory_usages WHERE draft_id = ?` into `memory_generation_usages(story_id, committed_event.seq, ...)` AND delete from `held_draft_memory_usages`.
     - `commit_anyway == false`: delete from `held_draft_memory_usages WHERE draft_id = ?`.
   - Provenance is NEVER reconstructed from current memory!
4. **Exact Contiguous Watermark Recomputation (Whole-Span Invalidation, Post-Update Hook & Fork)**:
   - Extend `EventMutationHook` with a default-no-op `after_event_mutated(&self, _tx: &Transaction<'_>, _ctx: &MutationContext<'_>) -> Result<()> { Ok(()) }` invoked in `crates/story-core/src/events.rs` **AFTER** the `UPDATE event SET body=?, deleted=?, purged=?, rev=rev+1` executes inside the SAME `BEGIN IMMEDIATE` transaction!
   - Define a single deterministic `recompute_channel_watermarks(tx, story_id, channel)` function (invoked on extraction commit, compression commit, `MemoryMutationHook::after_event_mutated`, `mutate_item` / `append_summary`, AND `story_fork_v1` — guarded by `memory_ops_installed(tx)`!):
     - Load all visible non-deleted, non-purged events `[e_1, e_2, ..., e_n]` on `(story_id, channel)` ordered by `seq ASC` (via `LINE + WINS`).
     - Event `e_i` is **extracted** iff there exists a span `s` in `memory_extraction_spans` on `LINE` (`s.channel = channel AND s.end_seq <= l.upto_seq AND s.created_rev <= l.upto_rev`) containing `(s.id, e_i.seq)` in `memory_extraction_span_events` AND **NOT EXISTS** a branch-visible invalidation in `memory_extraction_span_invalidations` (`i.span_id = s.id AND i.story_id = l2.story_id AND i.created_rev <= l2.upto_rev AND i.source_event_seq <= l2.upto_seq`)!
     - Event `e_i` is **compressed** iff there exists an active, non-stale winning `arc_block` on `story_id` whose `memory_sources` includes `e_i.seq`!
     - `last_extracted_seq` = highest `e_k.seq` such that EVERY `e_1..=e_k` is extracted (`0` if `e_1` is not extracted).
     - `last_compressed_seq` = highest `e_k.seq` such that EVERY `e_1..=e_k` is compressed (`0` if `e_1` is not compressed).
   - **Guarantees**:
     - Extracting `[51..100]` before `[1..50]` keeps `last_extracted_seq == 0`; extracting `[1..50]` afterward advances monotonically to `100` (older reruns NEVER regress valid contiguous coverage!).
     - Editing, soft-deleting, OR purging event `5` from an extracted `[1..15]` span invalidates the **ENTIRE `[1..15]` span** branch-locally inside `before_event_mutated`, while preserving any independently valid overlapping span (e.g., `[1..4]`), and `after_event_mutated` recomputes the watermark AFTER `UPDATE event` inside the same tx (dropping `last_extracted_seq` to `0` or `4`, NEVER leaving it at `15`!).
     - On `story_fork_v1` (inside the SAME `BEGIN IMMEDIATE` tx): recompute `memory_extraction_watermarks` for every channel on the child branch using `recompute_channel_watermarks(tx, child_id, ch)` — so a parent span `[1..15]` (`end_seq = 15 > fork_seq = 10`) is NEVER counted as covering `[1..10]` on the child!
5. **Migration Regression Suite**:
   - `StoryStore::open_file` runs `[1, 2, 3, 4, 5, 6]` (`schema_version == 6`).
   - Retain standalone `v3->v4` (`story-pre-v4-*`) and `v4->v5` (`story-pre-v5-*`) backup tests, AND add `v5->v6` (`story-pre-v6-*`) and direct `v3->v6` (`story-pre-v6-*`) backup + `PRAGMA foreign_key_check` tests!

---

## 3. Single-Call 3-Layer Extraction (`crates/memory-core/src/extract.rs` + `MemoryExtractExecutor`)

### 3.1 Audience-Homogeneous Span & Anti-Laundering Rule (S1 / S7 Zero-Leak)
- **Strict Audience Homogeneity**:
  - Given `(story_id, channel, start_seq, end_seq)`:
    - If `start_seq` is `None`: start at `watermark.last_extracted_seq + 1`.
    - Collect non-deleted, non-purged visible events on `(story_id, channel)` starting at `start_seq`.
    - Every event MUST have a non-empty `event_audience`.
    - **If `end_seq` is `None`**: automatically select the **longest contiguous prefix** (capped at `MAX_EXTRACT_EVENTS = 50`) whose events all share the **EXACT SAME canonical sorted `audience_ids` set (`span_audience`)**!
    - **If `end_seq` is `Some(e)`**: verify the count of visible events in `[start_seq, e]` is `1..=50` AND that **ALL events in `[start_seq, e]` share the EXACT SAME canonical sorted `audience_ids` set (`span_audience`)** — if mixed audiences exist in an explicit range, REJECT pre-flight with `VALIDATION_ERROR`!
  - **Why**: Because every single event sent to the LLM in one extraction prompt has the EXACT SAME `span_audience`, it is mathematically impossible for the LLM to launder private event text onto a public `origin_seq`!
- **Server-Side Episode Derivation**:
  - When `include_episode == true` and the model outputs an episode `{ title, summary, quotes? }`, **IGNORE** any LLM-supplied `start_seq`, `end_seq`, `source_seqs`, or `witness_ids` — derive ALL FOUR strictly server-side from the exact homogeneous extracted event span (`span_start_seq`, `span_end_seq`, `span_event_seqs`, `span_audience`)!

### 3.2 Full Billing, Write-Ahead Dispatch, Cancellation Lock & Committed Settlement-Only Failure
- **Zero Auto-Retry**: At most ONE LLM call per task attempt; 0 automatic retries.
- **Exact Execution Sequence (`MemoryExtractExecutor::run`)**:
  1. Check `memory_job_receipts` first (`execute_control_read`); if found, return `ExecutorOutcome::Completed { result_text }`.
  2. Deserialize `task.spec_json` and call `validate(spec)` IMMEDIATELY (revalidating resumed/legacy tasks!).
  3. Prepare outside `StoryDbActor`: load story, homogeneous span events + canonical span fingerprint (`sha256` of `(seq, uid, rev, body, deleted, purged, audience_ids)` for every event in `[start_seq, end_seq]`), verify `profile.secret_bound_target`, resolve `Pricing`, build bounded extraction prompt, compute `estimate = pricing.estimate_reservation(...)`.
  4. **Mandatory reservation**: `execute_control_write` rechecking `cancel_token` → `BudgetLedger::reserve(tx, &profile_id, &format!("attempt:{}", ctx.attempt_id), "memory_extract", estimate, Utc::now())`.
  5. **Mandatory write-ahead dispatch authorization**: `ctx.authorize_dispatch().await`; on error, reconcile `attempt:{attempt_id}` (`NotDispatched` → `released`) and return `Cancelled`/error!
  6. Execute single `adapter.stream_generate(...)` call (piped through `StreamingThinkFilter`, capped at `MAX_EXTRACT_RESPONSE_BYTES = 256 KiB`, checking `cancel_token` on every chunk):
     - On adapter error: finish `attempt:{attempt_id}` (`released` ONLY if `BillingCertainty::DefinitivelyUnbilled`, else `unresolved` — including HTTP 429!), return error (0 auto-retries, 0 memory writes!).
  7. Compute `settled = usage.and_then(|u| pricing.settle(&u).ok()).unwrap_or(estimate)` (fail-closed!).
  8. Parse & validate bounded JSON (`parse_extraction_json`: `MAX_EXTRACTED_ITEMS_PER_LAYER = 32`, `MAX_MEMORY_TEXT_BYTES = 4_096`, strict enums, non-empty keys):
     - On parse error: acquire `_guard = store.coordinator.lock(&task.id).await`; commit settlement-only in `execute_control_write` returning `Ok(())` (`BudgetLedger::finish_with_usage(..., "settled", Some(settled), ...)`), THEN return `Err(Domain("MEMORY_EXTRACT_PARSE_ERROR"))` (0 memory writes, 0 auto-retries!).
  9. `ctx.hit_failpoint("before_memory_job_finalize");`
  10. **Acquire `let _guard = store.coordinator.lock(&task.id).await;` and HOLD until after `finalize_completed_now`**:
      - Recheck `ctx.is_cancelled()` under `_guard`: if cancelled, commit `BudgetLedger::finish_with_usage` (`settled` if usage valid else `unresolved`) via `execute_control_write` returning `Ok(())`, return `Ok(ExecutorOutcome::Cancelled)`!
      - Run `execute_control_write` returning `Ok(CommitOutcome::Committed(result_json))` OR `Ok(CommitOutcome::SourceChanged)` (so SQLite **NEVER rolls back settlement** on conflict!):
        - Inside tx: re-verify story not deleted/purged AND current span fingerprint matches prepared span fingerprint!
          - If mismatch: execute ONLY `BudgetLedger::finish_with_usage(..., "settled", Some(settled), ...)`, write ZERO memory rows & ZERO receipt, return `Ok(CommitOutcome::SourceChanged)`! (Outer code returns `Err(Domain("MEMORY_SOURCE_CHANGED"))`!)
        - Otherwise apply validated 3-layer writes atomically:
          - **Server-side visibility anchor & complete source dependencies (ZERO cross-fork future leakage!)**:
            - For **EVERY** extracted layer (`short_term_notes`, `world_facts`, `character_beliefs`, `character_memories`, AND `episode`), set its MVCC visibility anchor (`origin_seq` / `end_seq`) strictly **SERVER-SIDE to `span_end_seq`** (NEVER trusting a smaller LLM-provided `origin_seq` for anchoring, so a fact learned at seq 15 can NEVER leak into a fork at seq 10!).
            - Record **ALL `seq ∈ span_event_seqs`** as source dependencies: in `memory_sources` for `world_facts`, `character_beliefs`, `character_memories`, and `episodes`, AND in `short_term_note_sources` for `short_term_notes` (and extend `MemoryMutationHook` when v6 installed to expire `short_term_notes` matching `short_term_note_sources.event_seq = ctx.seq`!).
          - Every `character_belief`/`character_memory` `owner_id` MUST be in `span_audience` (else dropped, `dropped_invalid_owner += 1`).
          - Every `witness_ids` intersected with `span_audience`.
          - **Manual-ownership, `user_override`, flag preservation & stale-key ordering guard**:
            - For each logical key `(kind, key1, key2)`: look up current winning version `w` on `story_id`:
              1. If `w` has `user_override == true` OR is manual-owned (not in `memory_auto_origins`): **SKIP** (`skipped_user_overrides += 1`)!
              2. If `w` is active (not `stale`/`expired`) AND `w.anchor > span_end_seq`: **SKIP** (`skipped_older_writes += 1`) — prevents out-of-order older jobs clobbering newer winning memories!
              3. Otherwise insert new MVCC version, **carrying forward `w.pinned` and `w.suppressed`** if `w` existed, and record `(kind, new_id)` in `memory_auto_origins`!
            - If writing a new `episode` shadows a prior active `episode` of the same `lineage_id`, cascade downstream invalidation via `invalidate_downstream_from_versions(...)`!
          - **Exact span-level extraction coverage & watermark update**:
            - Insert one row `(span_id, story_id, channel, span_start_seq, span_end_seq, new_rev, now)` into `memory_extraction_spans` + all `seq ∈ span_event_seqs` into `memory_extraction_span_events`, then call `recompute_channel_watermarks(tx, story_id, channel)`!
          - Settle `BudgetLedger`, insert `memory_job_receipts`, return `Ok(CommitOutcome::Committed(result_json))`.
      - `ctx.hit_failpoint("after_memory_job_receipt");`
      - Call `ctx.finalize_completed_now(result_json).await` while STILL holding `_guard`!

---

## 4. Witness-Isolated Tier 2 / Tier 3 Compression & Cascade Invalidation (`crates/memory-core/src/compress.rs` + `MemoryCompressExecutor`)

### 4.1 Canonical Witness Partitioning, Strict Tier Filtering, Complete Coverage & Neutral Shared Arc Metadata
- **Source Collection (Strict Tier Isolation — ZERO Tier 3 Recursion!)**:
  - `channel`: optional filter (`Some(ch)` restricts sources to items whose constituent `memory_sources` belong to `channel`; `None` compresses across all channels on `story_id`).
  - For **`tier == 2`**: load winning active, non-stale, non-suppressed Tier 1 **`episodes`** on `story_id` (via MVCC `LINE + WINS`) whose `[item.start_seq, item.end_seq]` falls within `[start_seq, end_seq]`.
  - For **`tier == 3`**: load winning active, non-stale, non-suppressed **`arc_blocks`** joined with `arcs a ON a.id = b.arc_id` filtered **STRICTLY `WHERE a.tier = 2`** (NEVER consuming Tier 3 `arc_blocks`!) whose `[item.start_seq, item.end_seq]` falls within `[start_seq, end_seq]`.
  - Reject if empty (`MEMORY_NOTHING_TO_COMPRESS`).
  - Fetch sorted, deduplicated `witness_ids: Vec<String>` for each source item; **REJECT** any source item with empty `witness_ids` (`VALIDATION_ERROR`)!
- **Unambiguous Canonical Witness Key**:
  - `witness_key = sha256_hex(serde_json::to_vec(&sorted_witness_ids)?)` (always 64 hex chars; JSON array serialization unambiguously separates NULs/delimiters!).
  - Partition strictly by exact `sorted_witness_ids` equality (`witness_key` + exact `Vec<String>` equality). **Never mix distinct witness sets in one prompt or `arc_block`!**
  - **Complete partition set enforcement**: If the number of **uncached** partitions exceeds `MAX_PARTITIONS_PER_TASK = 8`, **REJECT** pre-flight with `VALIDATION_ERROR` (never silently compress 8 of 9 partitions!).
- **Ownership-First Protection & Exact Reuse (`S7`, `S10-A`)**:
  - `arc_lineage_id = format!("arc:t{}:{}:{}-{}", tier, channel_scope, start_seq, end_seq)`
  - `block_lineage_id = format!("blk:t{}:{}:{}-{}:{}", tier, channel_scope, start_seq, end_seq, &witness_key[..16])`
  - `source_hash = sha256_hex(canonical_json(tier, sorted_witness_ids, [(src.id, src.lineage_id, src.start_seq, src.end_seq, src.summary)]))`
  - For each partition, inspect the current winning version `w` of `block_lineage_id` on `story_id` (including `stale` and `suppressed` winners!):
    1. **Protected ownership check FIRST (unconditional — BEFORE checking active/stale/suppressed!)**:
       - If `w.user_override == true` OR `w` is manual-owned (NOT in `memory_auto_origins`): automatic compression MUST **NEVER** replace `w`!
       - Verify exact `witness_ids` equality (`w.witness_key == witness_key && exact_witnesses_match`; if witness mismatch, REJECT with `VALIDATION_ERROR`); otherwise keep `w.id` unconditionally (`reused_blocks += 1`, **0 LLM calls, 0 budget!** — even if `w` is suppressed or stale!).
    2. **Auto-owned exact reuse check**:
       - If `w` is auto-owned (`in memory_auto_origins`), `w.user_override == false`, `w` is active (non-stale, non-suppressed), AND `w.witness_key == witness_key && exact_witnesses_match && w.source_hash == source_hash`: reuse `w.id` (`reused_blocks += 1`, **0 LLM calls, 0 budget!**).
    3. **Otherwise**: schedule partition for compression (carrying forward `w.pinned` and `w.suppressed` if an auto-owned prior version existed!).
  - **Protected-arc behavior when `K >= 1` new blocks are created**:
    - Inspect winning version `w_arc` of `arc_lineage_id`:
    - If `w_arc` is protected (`w_arc.user_override == true` OR manual-owned): create the new physical `arcs` version preserving `w_arc.title`, `w_arc.pinned`, `w_arc.suppressed`, `w_arc.user_override`, AND keep it manual-owned (do NOT add to `memory_auto_origins`!) while populating `arc_block_memberships` for ALL reused + newly created blocks!
    - If `w_arc` is auto-owned or absent: write neutral `arcs.title = format!("Arc T{} #{}-{}", tier, start_seq, end_seq)` (carrying forward `w_arc.pinned`/`w_arc.suppressed` if present) and mark in `memory_auto_origins`.
- **Neutral Shared Arc Metadata & Witness-Scoped Block Titles**:
  - Auto-created `arcs.title` is ALWAYS strictly neutral: `format!("Arc T{} #{}-{}", tier, start_seq, end_seq)` (NEVER stores LLM-generated text or caller `title_hint`!).
  - Each `arc_block.title` stores THAT partition's witness-isolated title (using LLM title or bounded fallback).
- **Version-Specific Dependency Edges, Metadata Propagation & Immutable Arc Membership**:
  - When committing a new `arcs` version `new_arc_id` for `arc_lineage_id`:
    - Insert `(new_arc_id, block_id)` into `arc_block_memberships` for **EVERY** constituent block:
      1. All newly created blocks in this compression job,
      2. All reused blocks from active partitions in this compression job, AND
      3. All **existing protected winning `arc_blocks`** (`arc_lineage_id == current arc_lineage_id` AND (`user_override == true` OR manual-owned)) carried forward from the prior winning arc version even when their source partitions are temporarily suppressed/excluded! (So unsuppressing their source later still satisfies membership and achieves 0-call reuse without false `MEMORY_SOURCE_CHANGED`!)
    - For each newly created `arc_block` (`child_id`): insert `(parent_kind, parent_version_id, 'arc_block', child_id, story_id, new_rev)` into `memory_version_edges`, insert `memory_auto_origins`, `arc_block_witnesses`, and `memory_sources` (union of constituent `event_seq`s)!
    - If a newly created `arc_block` shadows a prior active `arc_block` of the same `lineage_id`, cascade invalidation downstream via `invalidate_downstream_from_versions(...)`!
- **Downstream Cascade Invalidation & Complete Metadata Propagation**:
  - **`MemoryMutationHook::before_event_mutated` & `after_event_mutated`** (when v6 tables installed):
    - In `before_event_mutated`:
      - Expire `short_term_notes` linked via `short_term_note_sources.event_seq = ctx.seq` (in addition to `anchor = ctx.seq`).
      - Invalidate every branch-visible `memory_extraction_spans` row containing `event_seq = ctx.seq` in `memory_extraction_span_events` by inserting `(span_id, ctx.branch_id, ctx.new_rev, ctx.seq)` into `memory_extraction_span_invalidations`!
      - Traverse `memory_version_edges` filtered strictly by branch `LINE` (`e.created_rev <= l.upto_rev`) from affected physical `(memory_kind, memory_id)` versions (falling back to legacy `memory_edges` ONLY when v6 tables absent or for legacy rows without `memory_version_edges`), AND mark affected `arcs` via `arc_block_memberships` (including via `arc_version_sources`!) — guaranteeing reused-block invalidation AND post-fork edge isolation!
    - In `after_event_mutated` (runs AFTER `UPDATE event` inside the SAME `BEGIN IMMEDIATE` tx!):
      - Recompute affected channel watermark via `recompute_channel_watermarks(tx, ctx.branch_id, event_channel)`!
  - **`mutate_item()` & `append_summary()`** (when v6 tables installed):
    - Include `title` in `arc_block`'s preserved columns in `mutate_item()` so `Pin`/`Unpin`/`Suppress`/`Unsuppress`/`Edit` NEVER wipes `arc_blocks.title`!
    - **Propagate `short_term_note_sources`**: whenever `kind == "short_term_note"`, copy ALL `(item_id, story_id, event_seq)` rows in `short_term_note_sources` to `(new_id, story, event_seq)` across ALL `mutate_item` actions (`Pin`/`Unpin`/`Suppress`/`Unsuppress`/`Edit`) so pinning an extracted note never loses non-anchor source dependencies!
    - **Propagate `memory_auto_origins`**: on metadata-only `mutate_item` (`Pin`/`Unpin`/`Suppress`/`Unsuppress`), if `(kind, item_id)` was in `memory_auto_origins`, insert `(kind, new_id)` into `memory_auto_origins`! On `Edit`, do NOT insert (becomes manual-owned + `user_override = 1`).
    - **Propagate `arc_block_memberships` & `memory_version_edges` across ALL mutations (including `Edit`!)**:
      - On `arc` (`Pin`/`Unpin`/`Suppress`/`Unsuppress`/`Edit`): copy `(item_id, block_id)` rows in `arc_block_memberships` to `(new_arc_id, block_id)`.
      - On `arc_block` (`Pin`/`Unpin`/`Suppress`/`Unsuppress`/`Edit`): copy ALL `(arc_id, item_id)` rows in `arc_block_memberships` to `(arc_id, new_block_id)` AND copy `memory_version_edges` (both incoming and outgoing) to `new_block_id` (`story_id = story`, `created_rev = new_rev`) so BOTH subsequent all-reused compression membership checks AND future invalidation reach every applicable arc!
      - On `episode` (`Pin`/`Unpin`/`Suppress`/`Unsuppress`/`Edit`): copy outgoing `memory_version_edges` to `new_episode_id` (`story_id = story`, `created_rev = new_rev`).
    - When `mutate_item` performs `Edit`, `Suppress`, or `Unsuppress` on an `episode` or `arc_block` (OR when `append_summary` replaces an existing active `episode` or `arc_block` of the same `lineage_id`), atomically run `invalidate_downstream_from_versions(tx, story_id, &[old_id], new_rev, anchor_seq)` AND `recompute_channel_watermarks` inside the SAME `BEGIN IMMEDIATE` tx!
- **All-Reused & Paid Compression Finalization Under `AttemptFinalizeCoordinator` (With Transactional Revalidation!)**:
  - **All-reused (`K == 0`)**: acquire `let _guard = store.coordinator.lock(&task.id).await;` → recheck `ctx.is_cancelled()` (if cancelled, return `Cancelled` with 0 DB writes!) → `execute_control_write` returning `Ok(CommitOutcome::Committed(result_json))` or `Ok(CommitOutcome::SourceChanged)`:
    - **Inside tx**: re-collect active winning source items in `[start_seq, end_seq]`, re-verify exact `(sorted_witness_ids, witness_key, source_hash)` for every partition, verify every reused `block_id` is STILL the winning version of its `block_lineage_id`, AND verify the winning `arc` membership covers every reused `block_id`! If ANY check fails, return `Ok(CommitOutcome::SourceChanged)` (writing **0** receipts and advancing **0** watermarks; outer code returns `Err(Domain("MEMORY_SOURCE_CHANGED"))`)!
    - Otherwise insert `memory_job_receipts`, call `recompute_channel_watermarks` for affected channel(s) (0 `BudgetLedger` rows!), and call `ctx.finalize_completed_now(result_json).await` while holding `_guard`!
  - **Paid (`K >= 1`)**: reserve sum of worst-case partition estimates (`checked_add`) under `attempt:{attempt_id}` → `ctx.authorize_dispatch().await` → execute `0..K` sequentially (checking `cancel_token`, `StreamingThinkFilter`, `MAX_COMPRESS_RESPONSE_BYTES = 64 KiB`, partition `0` `DefinitivelyUnbilled` → `released`, any later/uncertain/parse error → `unresolved`, per-partition `pricing.settle(&usage_i)` summed into `total_settled`) → `ctx.hit_failpoint("before_memory_job_finalize")` → acquire `let _guard = store.coordinator.lock(&task.id).await;` → **recheck `ctx.is_cancelled()` under `_guard`** (if cancelled, settle `total_settled` if all usages validated else `unresolved`, return `Cancelled`!) → `execute_control_write` returning `Ok(CommitOutcome::Committed(result_json))` or `Ok(CommitOutcome::SourceChanged)` (revalidating ALL source items, hashes, reused blocks & arc state inside tx; committing settlement-only on conflict with 0 blocks written & 0 watermark advance!) → on success recompute `memory_extraction_watermarks` for affected channel(s), settle `BudgetLedger`, insert `memory_job_receipts` → `ctx.hit_failpoint("after_memory_job_receipt")` → `ctx.finalize_completed_now(result_json).await` while holding `_guard`!

---

## 5. S7/S8 Deterministic Recall, Whole-Record Provenance & Privacy (`recall.rs` + `planner.rs` + `prompt.rs`)

1. **Authenticated Effective-Viewer Privacy, Singleton-Group Projection & Single-Speaker `group:*` Hardening**:
   - In **`prompt.rs`** (`generate_preview_prompt_v1` and `GenerateTaskExecutor`) AND **`generation.rs` (`GenerationSnapshot::conflict`)**:
     - Derive `non_persona_audience` strictly from the story's authenticated `story.persona_id` ONLY: all IDs in `spec.audience_ids` where `Some(id.as_str()) != story.persona_id.as_deref()` (NEVER allowing an arbitrary caller-supplied `spec.user_actor_id` to exclude a listener!).
     - Compute `effective_viewers` = sorted deduplicated union of `spec.speaker_ids` and `non_persona_audience`!
     - Use `effective_viewers` **CONSISTENTLY** across:
       1. History loading (`s::timeline(tx, id, Some(&spec.channel), &effective_viewers, u32::MAX)`),
       2. Memory loading (`memory_core::list_memories(tx, id, &effective_viewers, effective_group_secret_filter, false)`), AND
       3. Conflict detection (`s::speaker_latest_seqs(tx, id, &effective_viewers)` in BOTH `prepare()` AND `GenerationSnapshot::conflict(tx)`)!
     - Force `effective_group_secret_filter = spec.group_secret_filter || spec.channel.starts_with("group:") || effective_viewers.len() >= 2`!
     - Explicitly update Phase 2's `src-tauri/src/generation_tests.rs:354-355` so single-speaker private recall removes `"m"` from BOTH `speaker_ids` AND `audience_ids` (and add an explicit assertion that `speaker_ids = ["y"], audience_ids = ["m", "y"]` does NOT expose `"HIDDEN"`!).
   - **Safe Singleton-Group Projection (`crates/memory-core/src/read.rs`)**:
     - When `group == true` and `unique_viewers.is_empty()`: REJECT with `INVALID`.
     - When `group == true` and `unique_viewers.len() == 1` (e.g., single speaker in `group:*` or singleton group-filtered recall):
       - Return `beliefs = []` (no raw beliefs), `shared_beliefs = []` (NEVER project a single owner's belief as multi-speaker consensus — require `unique_viewers.len() >= 2` for `shared_beliefs`!), and filter `character_memories` strictly by `!is_private && safe_for_group`!
   - In **`memory_recall_preview_v1`**, **`memory_list_character_memories_v1`**, and **`memory_list_summaries_v1`**:
     - Reject empty `speaker_ids` / `viewer_ids`, blank IDs, duplicate IDs, or non-existent/deleted person IDs (`VALIDATION_ERROR` — NEVER pass `&[]` to `list_memories`!).
     - Force `effective_group = group_secret_filter || channel.starts_with("group:") || effective_viewers.len() >= 2` in `memory_recall_preview_v1` and `effective_group = group_secret_filter || viewer_ids.len() >= 2` in `memory_list_character_memories_v1`!
     - In `memory_list_summaries_v1`: return ONLY `episodes` and `arc_blocks` witnessed by ALL `viewer_ids`, and ONLY `arcs` having at least one viewer-visible `arc_block` (with neutral `arcs.title` ONLY!).
2. **Deterministic Priority Tiers & Relative Story-Time Labeling (Strictly Zone 2 — S7, S8, S11-A)**:
   - Exclude `stale`, `expired`, `suppressed` items; exclude `world_facts` with `status IN ('done', 'cancelled', 'stale')` (**S8**!).
   - Priority order:
     - **P0 — Pinned** (`pinned == true`, mandatory Bucket 1).
     - **P1 — Open Promises (`S8`)**: `world_facts` with `kind == 'promise' && status == 'ongoing'`, sorted `(origin_seq ASC, id)` — ALWAYS at top of optional memory regardless of age!
     - **P2 — Active Short-Term Notes & Ongoing World Facts**: sorted `(relevance DESC, origin_seq DESC, id)`.
     - **P3 — Query-Relevant Recalled Memories (`S7`)**: `character_beliefs` (single-speaker) or `shared_beliefs` (group mode ONLY — zero `detail`!), `character_memories`, `episodes`, `arc_blocks` matched against normalized Unicode tokens extracted from the **IDENTICAL generation ranking corpus** `(audience-filtered recent turns after excluding current request_id + virtual user_message_body)` across BOTH `memory_recall_preview_v1` AND `generate_preview_prompt_v1` / `GenerateTaskExecutor`, boosted when `relevance_score > 0`.
     - **P4 — Recency Fallback**: remaining active memories ordered `(recency DESC, id)`.
   - Format relative story-time delta (`"today"`, `"1 day ago"`, `"{N} days ago"`) against `StoryClock.effective_clock_at_ms` strictly in **Zone 2** (keeping Zone 1 `prefix_hash` 100% byte-identical across day boundaries — **S11-A**!).
3. **Shared Whole-Record Selector & Guaranteed Exact Provenance (`planner.rs` + `prompt.rs`)**:
   - Extend `crates/provider-core/src/planner.rs`:
     - Preserve the static `3/5` Zone 1 history cap UNCHANGED!
     - Separate `PromptInput.pinned` (mandatory Bucket 1), `PromptInput.short_term` (Bucket 1 remaining budget), and `PromptInput.recalled_memory` (charged cleanly to **Bucket 2 `plan.bucket2_dynamic_budget`**!).
     - Use a shared deterministic whole-record selector `select_fitting_records(items: &[String], budget: u32) -> (Vec<usize>, u32)` that returns the **EXACT accepted indices** in deterministic priority order!
     - `PromptZones::assemble` returns `SelectedMemoryIndices { pinned_indices, short_term_indices, recalled_indices }` alongside `(GenerateRequest, CacheDiagnostics, ContextPlanResult)`.
     - `prompt.rs` constructs `used_memories: Vec<UsedMemoryRef>` STRICTLY from those exact accepted indices — 100% exact provenance (NEVER recording clipped/dropped items)!
   - **`memory_recall_preview_v1` exact snapshot & budget parity**:
     - Calls the **EXACT SAME** snapshot loader (`effective_viewers`, excluding persisted `uid == format!("user:{}", request_id)` when `request_id` is `Some(...)`, building the identical audience-filtered recent-turn corpus + virtual `user_message_body`!) and `rank_and_format_memories` + `select_memory_for_buckets` pipeline as `generate_preview_prompt_v1` / `GenerateTaskExecutor`.
     - Applies EITHER exact `profile_id`-derived `plan_four_buckets` budgets OR explicit `(short_term_budget_tokens, recalled_budget_tokens)` **AFTER** constructing that identical snapshot and ranked list — guaranteeing **100% identical accepted indices, formatted block, and `used_memories` provenance**!

---

## 6. Startup Receipt Promotion, Transition Guard & Resumed Task Revalidation

1. **Startup (`generation::initialize`)**: Promote ALL receipts from BOTH `generation_receipts` AND `memory_job_receipts` via `mgr.reconcile_receipt_to_completed(...)`, and register `MemoryExtractExecutor` + `MemoryCompressExecutor` alongside `GenerateTaskExecutor`.
2. **Transition Guard (`guard_transition`)**: Check BOTH `generation_receipts` AND `memory_job_receipts` under `store.coordinator.lock(task_id)` before allowing `task_cancel_v1` / `task_resume_v1` / `task_dismiss_v1`.
3. **Resumed Task Revalidation**: Both `MemoryExtractExecutor::run` and `MemoryCompressExecutor::run` call `validate(spec)` immediately after deserializing `task.spec_json`.

---

## 7. Frozen Phase 4 IPC v1 Wire Contract (`src-tauri/src/ipc/phase4_contract.rs`)

All 47 Phase 0–3 IPC commands remain **100% UNCHANGED**.
**Reuse existing `crate::ipc::phase1_contract::CharacterMemoryV1` (with `CharacterMemoryStatusV1`) UNCHANGED — do NOT redefine it!**
Register BOTH `.typ::<MemoryExtractOutcomePayloadV1>()` AND `.typ::<MemoryCompressOutcomePayloadV1>()` in `specta_builder()` (`src-tauri/src/ipc/mod.rs`)!

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StartMemoryExtractInputV1 {
    pub request_id: String,
    pub story_id: String,
    pub channel: String,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub start_seq: Option<String>,
    pub end_seq: Option<String>,
    pub include_episode: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StartMemoryCompressInputV1 {
    pub request_id: String,
    pub story_id: String,
    /// Optional channel scope (None = all channels on the story).
    pub channel: Option<String>,
    pub tier: u8,
    pub start_seq: String,
    pub end_seq: String,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub title_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertCharacterMemoryInputV1 {
    pub story_id: String,
    pub owner_id: String,
    pub topic_key: String,
    pub summary: String,
    pub emotion: String,
    pub tension: String,
    pub story_date: String,
    pub origin_seq: Option<String>,
    pub is_private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySummaryItemV1 {
    pub id: String,
    pub kind: String, // "episode" | "arc_block"
    pub lineage_id: String,
    pub start_seq: String,
    pub end_seq: String,
    pub title: String,
    pub summary: String,
    pub story_date: String,
    pub witness_ids: Vec<String>,
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryArcItemV1 {
    pub id: String,
    pub lineage_id: String,
    pub tier: u8,
    pub start_seq: String,
    pub end_seq: String,
    pub start_date: String,
    pub end_date: String,
    pub title: String, // Strictly neutral "Arc T{tier} #{start}-{end}"
    pub status: String,
    pub pinned: bool,
    pub user_override: bool,
    pub suppressed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemorySummariesV1 {
    pub story_id: String,
    pub episodes: Vec<MemorySummaryItemV1>,
    pub arcs: Vec<MemoryArcItemV1>,
    pub arc_blocks: Vec<MemorySummaryItemV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UsedMemoryRefV1 {
    pub position: u32,
    pub memory_kind: String,
    pub memory_id: String,
    pub label: String,
    pub story_date: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryWatermarkV1 {
    pub story_id: String,
    pub channel: String,
    pub last_extracted_seq: String,
    pub last_compressed_seq: String,
    pub stale_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecallPreviewInputV1 {
    pub story_id: String,
    pub channel: String,
    pub speaker_ids: Vec<String>,
    pub audience_ids: Vec<String>,
    pub group_secret_filter: bool,
    /// Optional request_id matching `StartGenerateInputV1.request_id` to exclude a persisted `user:{request_id}` event identically to `prompt.rs`.
    pub request_id: Option<String>,
    /// Virtual current user input appended to the identical audience-filtered recent-turn ranking corpus.
    pub user_message_body: Option<String>,
    /// Optional explicit Bucket 1 remaining budget (short-term notes).
    pub short_term_budget_tokens: Option<u32>,
    /// Optional explicit Bucket 2 dynamic memory budget (world/beliefs/memories/episodes/arcs).
    pub recalled_budget_tokens: Option<u32>,
    /// Optional profile_id used to derive exact `plan_four_buckets` budgets when explicit budgets are omitted.
    pub profile_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecallPreviewV1 {
    pub story_id: String,
    pub effective_clock_at_ms: String,
    pub short_term_budget_tokens: u32,
    pub recalled_budget_tokens: u32,
    pub formatted_block: String,
    pub estimated_tokens: u32,
    pub used_memories: Vec<UsedMemoryRefV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryExtractOutcomePayloadV1 {
    pub story_id: String,
    pub channel: String,
    pub start_seq: String,
    pub end_seq: String,
    pub written_short_term: u32,
    pub written_world_facts: u32,
    pub written_beliefs: u32,
    pub written_character_memories: u32,
    pub written_episode: bool,
    pub skipped_user_overrides: u32,
    pub skipped_older_writes: u32,
    pub dropped_invalid_owner: u32,
    pub settled_microusd: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoryCompressOutcomePayloadV1 {
    pub story_id: String,
    pub tier: u8,
    pub start_seq: String,
    pub end_seq: String,
    pub created_blocks: u32,
    pub reused_blocks: u32,
    pub settled_microusd: String,
}
```

### Commands (8 new `*_v1` commands)
1. `memory_extract_start_v1(input: StartMemoryExtractInputV1) -> Result<TaskSubmitResultV1, IpcErrorV1>`
2. `memory_compress_start_v1(input: StartMemoryCompressInputV1) -> Result<TaskSubmitResultV1, IpcErrorV1>`
3. `memory_upsert_character_memory_v1(input: UpsertCharacterMemoryInputV1) -> Result<CharacterMemoryV1, IpcErrorV1>` *(reuses `phase1_contract::CharacterMemoryV1`!)*
4. `memory_list_character_memories_v1(story_id: String, viewer_ids: Vec<String>, group_secret_filter: bool, include_suppressed: bool) -> Result<Vec<CharacterMemoryV1>, IpcErrorV1>`
5. `memory_list_summaries_v1(story_id: String, viewer_ids: Vec<String>, include_suppressed: bool) -> Result<MemorySummariesV1, IpcErrorV1>`
6. `memory_get_used_for_event_v1(story_id: String, event_seq: String) -> Result<Vec<UsedMemoryRefV1>, IpcErrorV1>`
7. `memory_get_watermark_v1(story_id: String, channel: String) -> Result<MemoryWatermarkV1, IpcErrorV1>`
8. `memory_recall_preview_v1(input: MemoryRecallPreviewInputV1) -> Result<MemoryRecallPreviewV1, IpcErrorV1>`

### New Error Codes (`IpcErrorV1.code`)
- `MEMORY_EXTRACT_PARSE_ERROR` (`retryable: false`)
- `MEMORY_SOURCE_CHANGED` (`retryable: false`)
- `MEMORY_NOTHING_TO_COMPRESS` (`retryable: false`)

---

## 8. Mandatory Phase 4 Verification Tests (P0 Gate)

Backend (`cargo test --workspace` + `--features phase0-fault-inject` + `clippy -D warnings`):
1. **Single-Call Homogeneous Extraction, Billing, Zero Auto-Retry & Override Safety (`S1`, `S8-A`)**:
   - Single call extracts all 3 layers + server-derived episode in 1 HTTP call (assert mock hit == 1); mixed-audience explicit range rejected pre-flight (`VALIDATION_ERROR`); default range selects longest homogeneous prefix.
   - Hallucinated `owner_id` dropped; manual-owned (including pre-v6 legacy migrated rows!) and `user_override == 1` items NEVER overwritten; `pinned`/`suppressed` carried forward on auto-owned updates; out-of-order older extraction skipped against newer winning versions (`skipped_older_writes > 0`).
   - **Cross-fork future leakage, note dependency propagation & whole-span watermark invalidation**: Extracted items from `[1..15]` are server-anchored at `span_end_seq = 15` (NEVER visible on a fork at `seq = 10`!), pinning an extracted `short_term_note` preserves `short_term_note_sources` so editing a non-anchor event `3` still expires it, and deleting/editing event `5` invalidates the ENTIRE `[1..15]` span branch-locally (dropping `last_extracted_seq` after `UPDATE event` inside the same tx to `0` or to an independently valid `[1..4]` span, NEVER leaving it at `15`!).
   - Out-of-order `[51..100]` extraction keeps `last_extracted_seq == 0`; extracting `[1..50]` advances monotonically to `100`; re-extracting `[1..50]` NEVER regresses `last_extracted_seq`.
   - Malformed JSON (`MEMORY_EXTRACT_PARSE_ERROR`) and mid-flight source edit (`MEMORY_SOURCE_CHANGED`) **commit** `budget_ledger` settlement (`settled`, NEVER rolled back!), write 0 memory rows, and perform 0 auto-retries!
2. **Witness-Isolated Tier 2/3 Compression, Ownership-First Protection, Metadata & Edit Propagation & Cascade Invalidation (`S7-A`, `S7-B`, `S10-A`)**:
   - Distinct witness sets (including NUL-containing person IDs `["a","b"]` vs `["a\0b"]`) produce distinct canonical `witness_key`s; empty-witness sources rejected cleanly; >8 uncached partitions rejected pre-flight; **Tier 3 strictly consumes ONLY Tier 2 `arc_blocks`** (re-running Tier 3 achieves 0-call reuse and never recursively consumes Tier 3!).
   - Protected (`user_override == 1` or manual-owned) blocks are NEVER overwritten even when `suppressed` or `stale`; protected arcs preserve metadata when new blocks are added; replacement arcs carry forward existing protected winning `arc_blocks` in `arc_block_memberships` even when their source partition was temporarily suppressed (explicit regression test: edit B1 → suppress B1's source → recompress changed B2 into A2 → unsuppress B1's source → verify 0-call all-reused compression succeeds!); `mutate_item` (`Pin`/`Suppress`/`Edit`) preserves `arc_blocks.title`, `memory_auto_origins` (metadata-only), `memory_version_edges`, and `arc_block_memberships`!
   - Shared `arcs.title` stays strictly neutral; private `arc_block.title` is visible ONLY to authorized witnesses (`memory_list_summaries_v1` enforces non-empty `viewer_ids` and excludes arcs with no visible blocks).
   - **Partial reuse invalidation**: Reusing block B1 + creating new block B2 into replacement arc A2 inserts BOTH `(A2, B1)` and `(A2, B2)` into `arc_block_memberships`; editing a source event of reused B1 invalidates BOTH B1 AND A2!
   - **Version-specific edge fork isolation**: Adding a dependency on parent AFTER a fork NEVER invalidates an unrelated inherited block on the child; editing/suppressing an episode or Tier 2 block atomically invalidates derived downstream Tier 2/3 summaries on THAT branch ONLY!
   - **All-reused transactional revalidation & Cancel-vs-Commit Race**: Re-running or forking before divergence returns `reused_blocks > 0, created_blocks == 0, settled_microusd == "0"` with 0 HTTP calls; concurrent source mutation during all-reused compression rejects with `MEMORY_SOURCE_CHANGED` (0 receipts, 0 watermark advance); failpoints verify cancel-vs-commit total ordering under `AttemptFinalizeCoordinator` on extract, paid compress, AND all-reused compress, plus startup & `guard_transition` receipt promotion!
3. **S1 Bookstore 0-Leak, Authenticated Effective Viewers, Singleton-Group Projection, S7/S8 Recall & Exact Provenance Parity**:
   - **S1, Authenticated Effective Viewers & Singleton-Group**: Arbitrary `user_actor_id` cannot exclude a non-persona listener; private Yuna DM never leaks in history, recall, or conflict checks when Minji is in `audience_ids` (even single-speaker `scene` or `group:*`, updating `generation_tests.rs:354-355`!); singleton `group=true` with 1 viewer excludes private memories and emits `shared_beliefs = []` (never masquerading as consensus); `memory_recall_preview_v1` and `memory_list_character_memories_v1` reject empty viewers!
   - **S7 & S11-A**: 300 events / 30 days → Yuna recalls day-1 red scarf with `"30 days ago"` in Zone 2 while Zone 1 `prefix_hash` stays byte-identical; Minji & Group get 0 secret hits!
   - **S8**: Open promise stays at top after 30 days; once `done`, immediately drops out!
   - **Exact Provenance, Recall-Preview Parity, Held-Draft Transfer & Purge CoW**: `memory_recall_preview_v1` and `generate_preview_prompt_v1` / `GenerateTaskExecutor` produce identical accepted indices & `used_memories` on equivalent bucket budgets; clipped memories NEVER appear in `memory_generation_usages`; held-draft usages persist in `held_draft_memory_usages` and transfer atomically on `CommitAnyway` (deleted on `Discard`); nested fork snapshot preserves child usages while `Purge` (`WHERE story_id=? AND event_seq=?`) erases purged branch usages only!
   - **Fork Watermark Recomputation**: Forking at `seq=10` inside a parent `[1..15]` episode does NOT falsely claim `last_extracted_seq=10` on the child!
4. **Migrations**: Standalone `v3->v4`, `v4->v5`, `v5->v6` (`story-pre-v6-*`), and direct `v3->v6` (`story-pre-v6-*`) all create `VACUUM INTO` backups and pass `PRAGMA foreign_key_check`; existing v1–v5 unit tests pass unchanged!
5. All Phase 0–3 tests + `committed_bindings_match_exported_contract` (0-diff) + `phase4-v1.fixtures.json` strict deserialization test PASS!

Lightweight Test Frontend (`src/**` — Gemini Helium):
- Extend `MemoryTab.svelte` & `GenerateTab.svelte` (UsedMemory dialog/panel, Extract/Compress triggers, Watermark/Stale indicator, Recall preview, Character Memories & Summaries views) backed by frozen `bindings.ts`, `phase4Mock.ts`, `phase4Store.svelte.ts`, and Vitest tests (`pnpm check`, `pnpm test:run`, `pnpm build`, `bindings.ts` 0-diff).
