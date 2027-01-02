# Sandcastle v3 — Phase 2 Canonical Vertical Slice & Vertex AI Contract (Agent-to-Agent Spec)

> **Baseline**: Phase 1 PASS (`034f384a`, Rust 54/54, fault-inject 57/57, clippy 0 warnings, Vitest 29/29, Windows dual-DB packaged smoke 4/4).
> **Real Provider Target**: Google Vertex AI Gemini (`provider_kind = "vertex"`), target model `gemini-3.8-flash` (plus deterministic `fake` provider for offline CI).
> **Rule**: All Phase 0 (10) & Phase 1 (22) IPC commands, `story.db` migrations `1..=3`, `tasks.db` schema, and Phase 0 stability guarantees MUST remain 100% backward-compatible with zero regression.

---

## 1. Crate Extensions & Acyclic DAG (Unchanged DAG!)

```
crates/task-core       : Add domain-agnostic:
                           - `TaskManager::submit_custom(request_id, task_type, scope_key, spec_version, spec_json)`
                           - `TaskContext::finalize_completed_now(result_text)` + `ExecutorOutcome::AlreadyFinalized`
                           - `TaskManager::reconcile_receipt_to_completed(task_id, winning_attempt_id, result_text)` (atomically promotes any non-terminal `Running | Failed | Interrupted` task that has a durable `generation_receipts` row to `Completed` — used both at startup before IPC opens AND at runtime before cancel/dismiss/resume or after supervisor failure!)
                           - `TaskCompletionObserver` trait (`on_attempt_terminated(task_id, attempt_id, final_status, dispatch_state)`) invoked by TaskManager's supervisor on EVERY exit path (Completed, Failed, Cancelled, Interrupted, panic, and 250ms forced abort!)
                           - `TaskManager::lookup_attempt_dispatch_state(attempt_id)` read helper for startup crash budget reconciliation
                         ZERO domain crate deps!
crates/story-core      : Add `0004_generation_v1.sql` (`held_drafts` + `generation_receipts`), dedicated FIFO prioritized control channel `StoryDbActor::execute_control_write(...)` & `execute_control_read(...)` (routing ALL `budget_ledger` reserves/settlements/reconciliations and receipt checks through the SAME FIFO control channel so per-attempt ordering is strictly preserved and never rejected by normal `QueueFull`), plus helpers for idempotent user-event ensure (`uid = "user:{request_id}"`), tombstone-aware story metadata lookup, held drafts, generation receipts, and snapshot conflict checks. ZERO dep on memory/provider/task.
crates/memory-core     : Unchanged DAG (depends ONLY on `story-core`).
crates/provider-core   : Add generational Windows chunked `PlatformSecretStore` (>2,560-byte Vertex SA JSON), strict `VertexGeminiAdapter` (`gcp_auth` + `reqwest` rustls SSE, no redirects, `token_uri` allowlist, region-slug-only `base_url`), `FakeProviderAdapter` streaming, `ProviderAdapter` trait, `PromptZones` 2-Zone assembly + SHA-256 `prefix_hash`, effective-date & region-aware integer micro-USD pricing for `gemini-3.8-flash`, `BudgetLedger::finish` (`released` accepts `None | Some(0)`), `BudgetLedger::finish_with_usage`, `BudgetLedger::reconcile_if_reserved`, and `cache_diagnostics` persistence. ZERO workspace crate deps.
src-tauri              : Composition root wiring `AttemptFinalizeCoordinator` (shared between `task_cancel_v1` and `GenerateTaskExecutor`), `BudgetReconciliationObserver` on `TaskManager`, `GenerateTaskExecutor` (`task_type = "generate_v1"`), startup crash reconciliation of `budget_ledger('reserved')`, and 5 new Phase 2 IPC commands (`*_v1`).
```

- All non-test crate roots retain `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`.
- `gcp_auth = { version = "0.12", features = ["webpki-roots"] }` and `reqwest = { version = "0.12", default-features = false, features = ["json", "stream", "rustls-tls"] }` (pure Rust TLS; compiles on BOTH Windows and Android `aarch64-linux-android` with zero OpenSSL).

---

## 2. Schema Migration `0004_generation_v1.sql` (`story.db`, schema v3 → v4)

Exercises Phase 1's automatic `VACUUM INTO` pre-migration backup (`story-pre-v4-*.db`) + atomic tx + `PRAGMA foreign_key_check`:
```sql
CREATE TABLE held_drafts (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    attempt_id TEXT NOT NULL UNIQUE CHECK (length(trim(attempt_id)) > 0),
    story_id TEXT NOT NULL REFERENCES story(id),
    channel TEXT NOT NULL CHECK (
        channel IN ('scene', 'feed') OR channel GLOB 'dm:?*'
        OR channel GLOB 'group:?*' OR channel GLOB 'call:?*'
    ),
    actor_id TEXT REFERENCES person(id),
    audience_ids_json TEXT NOT NULL CHECK (json_valid(audience_ids_json) AND json_type(audience_ids_json) = 'array'),
    content TEXT NOT NULL,
    conflict_reason TEXT NOT NULL CHECK (length(trim(conflict_reason)) > 0),
    snapshot_seq INTEGER NOT NULL CHECK (snapshot_seq >= 0),
    current_seq INTEGER NOT NULL CHECK (current_seq >= 0),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'committed', 'discarded')),
    created_at INTEGER NOT NULL,
    resolved_at INTEGER
);
CREATE INDEX idx_held_drafts_story ON held_drafts(story_id, status, created_at DESC);

-- Task/request-level completion receipt persisted atomically with the committed assistant
-- event or held_draft. Prevents double-billing and duplicate commits if the process crashes
-- after story.db commits but before tasks.db marks the attempt Completed.
CREATE TABLE generation_receipts (
    task_id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(task_id)) > 0),
    request_id TEXT NOT NULL UNIQUE CHECK (length(trim(request_id)) > 0),
    winning_attempt_id TEXT NOT NULL UNIQUE CHECK (length(trim(winning_attempt_id)) > 0),
    outcome_kind TEXT NOT NULL CHECK (outcome_kind IN ('committed', 'held_draft')),
    event_uid TEXT,
    event_seq INTEGER,
    held_draft_id TEXT REFERENCES held_drafts(id),
    result_json TEXT NOT NULL CHECK (json_valid(result_json)),
    created_at INTEGER NOT NULL
);
```

---

## 3. Generational Windows Chunked `PlatformSecretStore` (> 2,560-byte Vertex SA JSON)

Windows Credential Manager enforces `CRED_MAX_CREDENTIAL_BLOB_SIZE = 2560` bytes, while Google Vertex AI Service Account JSON files are typically 2,300–4,096 bytes.
- In `crates/provider-core/src/secrets.rs` (Windows module):
  - Define `CHUNK_BYTES = 1000` and manifest format `"\u{1}sandcastle-v3-chunks:{gen}:{N}"` (where `{gen}` is a fresh random 16-hex generation ID from UUIDv4, e.g. `a1b2c3d4e5f60708`).
  - **Atomic Generational Write (`set(key, Some(v))`)**:
    1. Validate `key` UUID token. Read existing manifest at `Sandcastle.v3/{uuid}` (if any) to record `old_gen: Option<(String, usize)>`.
    2. If `v.len() <= 2000`: write single credential directly at `Sandcastle.v3/{uuid}`. ONLY AFTER success, delete any old generation chunks `Sandcastle.v3/{uuid}#{old_gen}#{0..old_N}` (ignoring `ERROR_NOT_FOUND`).
    3. If `v.len() > 2000`:
       - Allocate fresh generation ID `new_gen`.
       - Split `v.as_bytes()` into `chunks` of `<= CHUNK_BYTES` bytes (`N = chunks.len()`).
       - Write ALL new chunks `Sandcastle.v3/{uuid}#{new_gen}#{i}` (`0..N`) FIRST — NEVER touching `old_gen` chunks! On any write error, roll back by deleting ONLY `Sandcastle.v3/{uuid}#{new_gen}#{0..written}` and return `Err(SecretStoreError)` (leaving the previous secret 100% intact!).
       - Atomically publish manifest `"\u{1}sandcastle-v3-chunks:{new_gen}:{N}"` at `Sandcastle.v3/{uuid}`. If manifest write fails, delete `new_gen` chunks and return `Err(SecretStoreError)` (leaving old manifest + old chunks 100% intact!).
       - ONLY AFTER manifest publish succeeds, garbage-collect `old_gen` chunks `Sandcastle.v3/{uuid}#{old_gen}#{0..old_N}` (best-effort; ignoring `ERROR_NOT_FOUND`).
  - **Read (`get(key)`)**:
    - Read `Sandcastle.v3/{uuid}`. If absent (`ERROR_NOT_FOUND`) → `Ok(None)`.
    - If value starts with `"\u{1}sandcastle-v3-chunks:"`: parse `{gen}` and `{N}` (`N > 0`), read `Sandcastle.v3/{uuid}#{gen}#{0..N}` in order (any missing chunk → `Err(SecretStoreError)`), concatenate bytes, decode UTF-8 into `Secret`.
    - Otherwise return single credential directly.
  - **Delete (`set(key, None)`)**:
    - Inspect manifest at `Sandcastle.v3/{uuid}` first to capture `old_gen`, delete `Sandcastle.v3/{uuid}`, then delete `old_gen` chunks `0..old_N` (ignoring `ERROR_NOT_FOUND`).
- **Zero leakage**: `Secret` remains non-`Debug`, non-`Serialize`, and error messages NEVER contain credential bytes, tokens, or private keys.

---

## 4. `VertexGeminiAdapter` (`provider_kind = "vertex"`, target `gemini-3.8-flash`)

### 4.1 Strict Credential Validation, Endpoint Allowlist & Zero-Redirect Transport
`VertexCredential::parse(raw_secret, base_url)`:
- **Strict `base_url` validation (SSRF / Bearer Exfiltration Guard)**:
  - For `provider_kind == "vertex"`, `profile.base_url` MUST be either:
    - empty `""` → defaults to `location = "global"`
    - OR a valid GCP location slug matching `^[a-z][a-z0-9-]{1,31}$` (e.g. `global`, `us-central1`, `asia-northeast3`).
  - **REJECT ANY URL (`http://`, `https://`, slashes, ports, or arbitrary hostnames) in `profile.base_url` with `VALIDATION_ERROR`!** OAuth bearer tokens are ONLY ever sent to the hardcoded trusted Vertex host:
    - `global` → `https://aiplatform.googleapis.com`
    - regional `<loc>` → `https://<loc>-aiplatform.googleapis.com`
  - Local mock HTTP servers are ONLY injectable in tests via `#[cfg(test)] VertexGeminiAdapter::new_with_test_endpoint(base_url, static_bearer_token)` — NEVER reachable from production IPC/profiles!
- **Credential JSON Formats (BOTH strictly validated!)**:
  - **Format A (raw GCP Service Account JSON)**:
    `{ "type": "service_account", "project_id": "...", "private_key": "...", "client_email": "...", "token_uri": "..." }`
    - `location` taken from validated `profile.base_url` (or `"global"`).
  - **Format B (v2-core compatible wrapped JSON)**:
    `{ "project_id" | "projectId": "...", "location": "...", "service_account" | "serviceAccount": <raw JSON string or object> }`
    - `location` from wrapper (if non-empty, validated against `^[a-z][a-z0-9-]{1,31}$`, else falls back to `profile.base_url` / `"global"`).
    - `project_id` validated against `^[a-z][a-z0-9-]{4,29}$`.
  - **Strict `token_uri` allowlist BEFORE `gcp_auth`**:
    - Parse the Service Account JSON object first; inspect `token_uri` (if omitted, default `"https://oauth2.googleapis.com/token"`).
    - MUST strictly equal `"https://oauth2.googleapis.com/token"` OR `"https://accounts.google.com/o/oauth2/token"`. Any other `token_uri` (including `http://` or third-party HTTPS) is **REJECTED with `PROVIDER_AUTH_FAILED`** BEFORE passing to `gcp_auth::CustomServiceAccount::from_json(...)`!
- **HTTP Client Security**:
  - `reqwest::Client::builder().redirect(reqwest::redirect::Policy::none())` — **redirects strictly disabled** so OAuth bearer tokens can NEVER be forwarded to another host!
- **Endpoint URLs**:
  - Streaming generate: `{host}/v1/projects/{project_id}/locations/{location}/publishers/google/models/{model_id}:streamGenerateContent?alt=sse`
  - Model listing (`provider_list_models_v1`): `{host}/v1beta1/publishers/google/models` with header `x-goog-user-project: {project_id}`.
- **OAuth2 Token Acquisition**:
  - Uses `gcp_auth::CustomServiceAccount::from_json(...)` with scope `["https://www.googleapis.com/auth/cloud-platform"]`.
  - Caches `Arc<CustomServiceAccount>` per `profile_id` inside `VertexAuthCache` (cleared whenever `provider_set_secret_v1` updates/clears `profile_id`!).
  - Cancellable via `tokio::select! { biased; _ = cancel.cancelled() => ..., res = account.token(...) => ... }`.

### 4.2 Request Body, Byte-Safe SSE Streaming & Error Classification
- **Request Body**:
  - `systemInstruction`: `{ "parts": [{ "text": zones.zone1_system }] }` (omitted if empty).
  - `contents`: merges consecutive same-role (`user`/`model`) messages with `\n\n` so Vertex AI never rejects consecutive same-role turns; ensures non-empty `parts`.
  - `generationConfig`: `maxOutputTokens`, optional `temperature`, `topP`, `topK`, optional `thinkingConfig: { "thinkingLevel": level }`.
- **Byte-Safe SSE Parser**:
  - Accumulates raw `Vec<u8>` across `reqwest` byte chunks, framing strictly on `\n\n` or `\r\n\r\n` boundaries and decoding each complete `data:` payload as UTF-8 — NEVER splits multibyte Korean UTF-8 sequences!
  - Filters out thought parts (`part["thought"] == true`) from visible assistant text while summing `candidatesTokenCount + thoughtsTokenCount` for billed output tokens.
  - Captures `usageMetadata.promptTokenCount`, `candidatesTokenCount`, `thoughtsTokenCount`, and `cachedContentTokenCount` (`actual_cached_tokens` for `CacheDiagnostics`).
  - Checks `cancel_token` on every stream chunk (`tokio::select!`) so cancellation immediately drops the HTTP response body.
- **Zero Automatic Retries & Billing Certainty Classification**:
  - **NEVER retry** any HTTP or transport error automatically!
  - Every `ProviderCallError` carries `billing_certainty: BillingCertainty`:
    - `DefinitivelyUnbilled`: local credential/validation error, OAuth2 auth failure before request send, HTTP `400`, `401`, `403`, `404`, `429`.
    - `Uncertain`: mid-flight network error after request send started, HTTP `5xx`, SSE stream truncated/corrupted mid-stream, or `CancellationToken` fired after HTTP send started.

### 4.3 Effective-Date & Region-Aware Pricing Table (Integer Micro-USD, 1 USD = 1,000,000 microusd)
Pure deterministic integer ceiling math (`(tokens * rate_per_million_microusd + 999_999) / 1_000_000`, `u64` saturating arithmetic — ZERO floats!), matching Google Cloud Model Garden official pricing:
- **`gemini-3.8-flash` (Global base rates — flat across all context lengths, NO >200K multiplier)**:
  - Effective before `2027-01-01T00:00:00Z` (introductory):
    - input: `750_000` microusd / 1M tokens (\$0.75/1M)
    - cached input: `75_000` microusd / 1M tokens (\$0.075/1M, 10%)
    - output (including thoughts): `3_750_000` microusd / 1M tokens (\$3.75/1M)
  - Effective on/after `2027-01-01T00:00:00Z` (standard):
    - input: `1_500_000` microusd / 1M tokens (\$1.50/1M)
    - cached input: `150_000` microusd / 1M tokens (\$0.15/1M, 10%)
    - output (including thoughts): `7_500_000` microusd / 1M tokens (\$7.50/1M)
- **Regional surcharge (`location != "global"`)**: multiply base rates by `110 / 100` (integer ceiling, +10% regional Vertex premium).
- **`fake` provider**: `0` microusd by default (with configurable synthetic test rate for budget cap unit tests).
- **Strict Unpriced-Model Rejection (Zero Unsafe Fallback!)**: For ANY real provider (`provider_kind != "fake"`), if the resolved `model_id` (including `model_override`) is NOT present in the explicit pricing table, **REJECT pre-flight with `MODEL_UNPRICED` (`retryable: false`, 0 budget reserved, 0 API calls!)** so an unpriced flagship model can NEVER bypass the user's budget cap!
- **Conservative Pre-Flight Reservation**: Always reserves assuming `0` cached tokens + full `max_output_tokens` at the effective-date + region rate so pre-flight reservations NEVER underestimate actual spend.

### 4.4 `BudgetLedger` Settlement & Reconciliation Compatibility
- Update `BudgetLedger::finish(tx, request, status, settled, now)` in `crates/provider-core/src/budget.rs`:
  - `status == "settled"`: requires `settled.is_some()` (`>= 0`).
  - `status == "released"`: accepts BOTH `None` AND `Some(0)` (storing `settled_microusd = None` so existing Phase 1 `released / None` callers stay 100% compatible; rejects `Some(n)` where `n != 0` with `ProviderError::Validation`).
  - `status == "unresolved"`: requires `settled.is_none()`.
- Add `BudgetLedger::finish_with_usage(tx, request, status, settled, usage, now)` storing `(input_tokens, output_tokens, cached_tokens, cache_write_tokens)`.
- Add `BudgetLedger::reconcile_if_reserved(tx, request, dispatch_state_is_not_dispatched, now) -> Result<bool>`:
  - Runs idempotent `UPDATE budget_ledger SET status = CASE WHEN ?1 THEN 'released' ELSE 'unresolved' END, settled_microusd = NULL, settled_at = ?2 WHERE request_id = ?3 AND status = 'reserved'`. Returns `Ok(changed > 0)` (NEVER errors when already settled!).

---

## 5. End-to-End Vertical Generation Pipeline (`GenerateTaskExecutor`)

### 5.1 Atomic Admission (`generate_start_v1`) — Zero Orphan User Events!
1. Validate inputs (`normalize_optional_id`, non-empty `request_id`, `story_id`, `channel`, `profile_id`, non-empty `speaker_ids`).
2. Read-only check in `story.db`: verify `story_id` exists (not deleted/purged) and `profile_id` exists (`STORY_NOT_FOUND` / `PROVIDER_PROFILE_NOT_FOUND`). Do NOT write to `story.db` yet!
3. Build canonical `GenerateTaskSpecV1` (including optional `user_message_body` and `user_actor_id`) and submit FIRST to `TaskManager::submit_custom(request_id, "generate_v1", scope_key = format!("story:{story_id}:{channel}"), 1, spec_json)`.
   - If `request_id` already exists with different spec → `TASK_IDEMPOTENCY_CONFLICT` (**0 orphan user events written to `story.db`!**).
   - If queue full → `TASK_QUEUE_FULL` (**0 orphan user events written to `story.db`!**).
   - If `request_id` already exists with identical spec → returns `deduplicated = true` with existing task.
4. ONLY AFTER `submit_custom` succeeds: if `user_message_body` is `Some(...)`, idempotently ensure the user event exists in `story.db` with `uid = format!("user:{request_id}")` (`INSERT ...` only if `uid` not already present — matching `(story_id, channel, actor_id, body)`).
   - And inside `GenerateTaskExecutor::execute` Step 0 (BEFORE prompt build), idempotently ensure the exact same `uid = format!("user:{request_id}")` event exists in case the process crashed between step 3 and step 4!
   - Result: **ZERO orphan user events on rejection, ZERO duplicate user events on retry/crash!**

### 5.2 Execution Lifecycle inside `GenerateTaskExecutor::execute(task, ctx)`
**Step 0 — Receipt Short-Circuit & User Event Ensure (0 billing!)**:
- Check `story.db` for an existing `generation_receipts` row matching `task.id` (or `task.request_id`).
  - **If found**: immediately return `ExecutorOutcome::Completed { result_text: receipt.result_json }` — **0 budget reserved, 0 API calls, 0 duplicate assistant events on crash-resume!**
- If `spec.user_message_body` is `Some(...)`: idempotently ensure `uid = format!("user:{}", task.request_id)` exists in `story.db`.

**Step 1 — Pre-Flight Context Assembly, Server-Side Group Privacy & Budget Reservation**:
- Compute server-side privacy mode:
  - `let is_multi_speaker = spec.speaker_ids.len() >= 2;`
  - `let effective_group_secret_filter = spec.group_secret_filter || is_multi_speaker;`
  - **Server-side enforcement (P0-9)**: When `is_multi_speaker == true`, timeline history MUST filter `viewer_ids = Some(spec.speaker_ids)` (every speaker MUST be in `event_audience`!), AND `list_memories` MUST run with `viewer_ids = Some(spec.speaker_ids)` and `group_secret_filter = true` (`beliefs = []`, `shared_beliefs` only, `character_memories` restricted to non-private events witnessed by ALL speakers!).
- In ONE read transaction on `story.db`, read:
  - `Story` (including full clock config: `clock_driver`, `clock_at`, `clock_anchor_real_at`, `clock_paused`, `clock_cap_hours`, `cache_epoch`), lineage timeline (`LINE + WINS` filtered by `viewer_ids` + `channel`), `StoryClock` (`effective_clock`), filtered 3-layer `MemorySnapshot`, `ProviderProfile`, `latest_channel_seq`, and `speaker_latest_seqs` (latest non-deleted event involving each speaker across ANY channel).
  - Compute `memory_fingerprint = sha256(canonical_json(&memory_snapshot))`.
- Build `PromptZones`:
  - **Zone 1 (Immutable Cache Prefix)**: static system instruction + speaker persona/character info + earlier confirmed timeline history (`seq < recent_k_start_seq`, formatted strictly with fixed absolute UTC dates `[YYYY-MM-DD]`, NEVER relative deltas!). Compute `prefix_hash = sha256(zone1_bytes)`.
  - **Zone 2 (Dynamic Suffix)**: current `StoryClock` date/time + filtered 3-layer memory + recent K turns (max 10, excluding current user input) + current user input.
- Run `plan_four_buckets(...)`:
  - If `ContextLimitExceeded` → return `ExecutorOutcome::Failed("CONTEXT_LIMIT_EXCEEDED", retryable: false)` (**0 budget reserved, 0 API calls — S7-C!**).
- Capture full **`GenerationSnapshot`**:
  - `{ story_id, channel, cache_epoch, clock_driver, clock_at_ms, clock_anchor_real_at_ms, clock_paused, clock_cap_hours, latest_channel_seq, speaker_latest_seqs, memory_fingerprint }`.
- Resolve credential from `SecretStore` (for non-`fake` profiles; if missing → `ExecutorOutcome::Failed("SECRET_MISSING", retryable: false)`, 0 budget reserved!).
- Reserve conservative `estimated_microusd` in `story.db` `budget_ledger` with `request_id = format!("attempt:{}", ctx.attempt_id)` (`call_kind = "main_generate"`, `status = "reserved"`) **via `StoryDbActor::execute_control_write`** (the EXACT SAME FIFO control channel used by settlement and supervisor reconciliation, checking `!ctx.is_cancelled()` at the start of the closure before inserting — mathematically guaranteeing that `reconcile_if_reserved` enqueued after attempt termination ALWAYS runs strictly AFTER any `reserve` enqueued by that attempt!).
  - If `BudgetExceeded` / `PaidCallDisabled` → return `ExecutorOutcome::Failed(..., retryable: false)` (**0 API calls!**).

**Step 2 — Write-Ahead Dispatch Authorization (Phase 0 P0.2)**:
- Call `ctx.authorize_dispatch().await`.
- On ANY error (`StaleAttemptWrite` OR DB error): call `BudgetLedger::reconcile_if_reserved(attempt_id, /*not_dispatched=*/true)` and return `ExecutorOutcome::Cancelled` (if stale/cancelled) or `ExecutorOutcome::Failed(...)`!

**Step 3 — Lock-Free Streaming Provider Call**:
- Call `adapter.stream_generate(request, ctx.cancel_token(), &mut on_delta).await` with ZERO DB locks held.
- Inside `on_delta`: append chunk to `cumulative`, emit throttled `ctx.report_progress(...)`.

**Step 4 — Serialized Cancellation-vs-Commit Finalization (`AttemptFinalizeCoordinator`) & Authoritative Receipts**:
- `src-tauri` holds `AttemptFinalizeCoordinator` (a per-`task_id` `Arc<tokio::sync::Mutex<()>>` map, never held across HTTP/network I/O — held ONLY during `task_cancel_v1` / `task_dismiss_v1` / `task_resume_v1` receipt guard OR Step 4 DB commit!).
- **Authoritative Runtime Receipt Guard on `task_cancel_v1`, `task_dismiss_v1`, `task_resume_v1` (P0-2)**:
  - Each of `task_cancel_v1`, `task_dismiss_v1`, and `task_resume_v1` acquires `coordinator.lock(task_id).await` FIRST.
  - Before invoking `task_manager.cancel(...)` / `dismiss(...)` / `resume(...)`, if `StoryStore` is open, check `story.db` via `execute_control_read` for a durable `generation_receipts` row matching `task_id`:
    - If a receipt EXISTS: immediately call `task_manager.reconcile_receipt_to_completed(task_id, winning_attempt_id, result_json).await`.
      - On success: `task_cancel_v1` returns `CancelOutcomeV1::AlreadyTerminal { status: Completed, task }`; `task_dismiss_v1` / `task_resume_v1` return the standard non-recoverable error (already `Completed`).
      - If reconciliation itself fails (e.g. `tasks.db` error): **BLOCK the conflicting transition** and return the error — NEVER transition a receipted task to `Cancelled` or re-dispatch it!
    - If no receipt exists: proceed with `task_manager.cancel(...)` / `dismiss(...)` / `resume(...)` while holding the coordinator lock, then release immediately.
- **Worker Step 4 (On Provider Error or Cancellation)**:
  - Settle `budget_ledger("attempt:{attempt_id}")`:
    - `DefinitivelyUnbilled` → `status = 'released'`, `settled = None`.
    - `Uncertain` (including mid-stream cancel!) → `status = 'unresolved'`, `settled = None`.
  - Return `ExecutorOutcome::Cancelled` or `ExecutorOutcome::Failed(..., retryable: false)`. NEVER commit partial text!
- **Worker Step 4 (On Provider Success)**:
  1. Acquire `let _guard = coordinator.lock(&task.id).await;`.
  2. Re-check `if ctx.is_cancelled()` (if Cancel won the lock first!):
     - Settle `budget_ledger("attempt:{attempt_id}")` with actual usage (`status = 'settled'` if usage returned, else `'unresolved'`), release `_guard`, and return `ExecutorOutcome::Cancelled` (**0 assistant events written, 0 receipts written!**).
  3. Compute actual integer `settled_microusd` from `usage` (fallback to `estimated_microusd`).
  4. In ONE `BEGIN IMMEDIATE` tx on `story.db` (dispatched via `execute_control_write` so queue saturation cannot drop settlement!):
     - Settle `budget_ledger("attempt:{attempt_id}")` → `status = 'settled'`, `settled_microusd`, token counts.
     - Insert `cache_diagnostics` row (`story_id`, `epoch = snapshot.cache_epoch`, `prefix_hash`, `prefix_tokens`, `dynamic_tokens`, `actual_cached_tokens`, `cache_write_tokens`, `break_reason`).
     - **Tombstone-aware check FIRST (P0-3 — MUST run before any active-story query!)**:
       - Query raw `story` row directly (`SELECT deleted_at, purged, cache_epoch, clock_driver, clock_at, clock_anchor_real_at, clock_paused, clock_cap_hours FROM story WHERE id = ?1`) — NOT `tip_seq` or `list_memories`!
       - If row is missing OR `deleted_at.is_some() || purged != 0`: **SKIP `list_memories`, `latest_channel_seq`, and `speaker_latest_seqs` completely!** Record conflict `conflict_reason = "story_deleted"` (`current_seq = snapshot.latest_channel_seq`), insert `held_drafts` + `generation_receipts(outcome_kind = 'held_draft')`, and commit!
     - **ONLY if story is NOT deleted/purged**:
       - Check `cache_epoch != snapshot.cache_epoch` (`cache_epoch_changed`)
       - Check `(clock_driver, clock_at, clock_anchor_real_at, clock_paused, clock_cap_hours) != snapshot_clock` (`clock_changed`)
       - Check `latest_channel_seq != snapshot.latest_channel_seq` (`channel_advanced`)
       - Check `speaker_latest_seqs != snapshot.speaker_latest_seqs` (`speaker_other_channel_advanced`)
       - Recompute `current_memory_fingerprint` via exact same `list_memories` query and check `!= snapshot.memory_fingerprint` (`memory_changed`)
       - **If NO conflict**: append assistant `Event` with deterministic `uid = format!("gen:{}", ctx.attempt_id)` + insert `generation_receipts(outcome_kind = 'committed', event_uid, event_seq, result_json)`.
       - **If CONFLICT**: insert `held_drafts(attempt_id = ctx.attempt_id, status = 'pending', conflict_reason, ...)` + insert `generation_receipts(outcome_kind = 'held_draft', held_draft_id, result_json)`.
  5. While STILL holding `_guard`, call `ctx.finalize_completed_now(result_json).await` (commits `Running → Completed` in `tasks.db`!).
  6. Release `_guard` and return `ExecutorOutcome::AlreadyFinalized`!
  - **Result**: Cancel and Commit have a strict total order — either Cancel wins (0 assistant event committed) OR Commit wins (`task_cancel_v1` sees `AlreadyTerminal { status: Completed }`, matching the committed event 100%)!

### 5.3 Guaranteed Supervisor & Startup Reconciliation (Receipts + `budget_ledger`)
1. **Startup Receipt Reconciliation BEFORE Opening IPC (`setup()`, P0-2)**:
   - Right after opening BOTH `TaskManager` (`tasks.db`) and `StoryStore` (`story.db`), and **STRICTLY BEFORE `LifecycleController::complete_startup_ready(...)`** (so NO `task_dismiss_v1`, `task_cancel_v1`, `task_resume_v1`, or worker can observe the un-reconciled state!):
     - Query all `generation_receipts` in `story.db`.
     - For each receipt whose `task_id` is currently non-terminal (`Running | Failed | Interrupted`) in `tasks.db`, call `task_manager.reconcile_receipt_to_completed(task_id, winning_attempt_id, result_json)` (transitions atomically to `Completed` in `tasks.db`).
     - Result: If the process crashed after `story.db` committed an assistant event + receipt and before `tasks.db` marked `Completed`, startup promotes the task straight to `Completed` before any user or IPC command can dismiss/cancel/re-run it!
2. **Startup Budget Crash Reconciliation (`setup()`, runs right after Receipt Reconciliation)**:
   - Query all `budget_ledger` rows with `status = 'reserved'` and `request_id LIKE 'attempt:%'`, look up `task_manager.lookup_attempt_dispatch_state(attempt_id)`, and call `reconcile_if_reserved` via `execute_control_write` (`Some(NotDispatched)` → `released`; `MayHaveDispatched | Confirmed | None` → `unresolved`).
3. **Runtime Guaranteed Supervisor Reconciliation (`BudgetReconciliationObserver`, P0-1 & P0-4)**:
   - Registered on `TaskManager`; invoked by `TaskManager`'s supervisor whenever ANY attempt finishes (normal return, panic unwind, AND 250ms forced `abort()` on cancel!).
   - Dispatches TWO idempotent control-channel checks:
     1. `BudgetLedger::reconcile_if_reserved(tx, "attempt:{attempt_id}", dispatch_state == DispatchState::NotDispatched, now)` over **`StoryDbActor::execute_control_write`** (the EXACT SAME FIFO control channel used by `reserve` — so even if a worker was aborted while its `reserve` was still queued, FIFO ordering guarantees `reconcile_if_reserved` executes strictly AFTER `reserve`, and NEVER hits `QueueFull`!).
     2. If the attempt terminated via `Failed`/`Interrupted`/panic (not `Completed`), check `generation_receipts` for `task_id` via `execute_control_read` and immediately promote `tasks.db` via `reconcile_receipt_to_completed` if a durable receipt exists!
   - During shutdown, `TaskManager` drains all workers and awaits pending supervisor observer dispatches BEFORE `StoryDbActor::shutdown()` runs, and `StoryDbActor` drains all queued control messages BEFORE closing SQLite.

---

## 6. Frozen Phase 2 IPC v1 Wire Contract (`src-tauri/src/ipc/phase2_contract.rs`)

All 10 Phase 0 + 22 Phase 1 commands remain **100% UNCHANGED**. All 64-bit ints cross IPC as decimal strings (`String`); all structs use `#[serde(rename_all = "camelCase")]`; all enums use explicit serde tags/casing:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StartGenerateInputV1 {
    pub request_id: String,
    pub story_id: String,
    pub channel: String,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub speaker_ids: Vec<String>,
    pub audience_ids: Vec<String>,
    pub user_message_body: Option<String>,
    pub user_actor_id: Option<String>,
    pub group_secret_filter: bool,
    /// Optional fixed-point temperature scaled by 1000 (e.g., 700 = 0.700; 0..=2000). Avoids float drift.
    pub temperature_milli: Option<u32>,
    pub thinking_level: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HeldDraftStatusV1 {
    Pending,
    Committed,
    Discarded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HeldDraftV1 {
    pub id: String,
    pub attempt_id: String,
    pub story_id: String,
    pub channel: String,
    pub actor_id: Option<String>,
    pub audience_ids: Vec<String>,
    pub content: String,
    pub conflict_reason: String,
    pub snapshot_seq: String,
    pub current_seq: String,
    pub status: HeldDraftStatusV1,
    pub created_at_ms: String,
    pub resolved_at_ms: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum HeldDraftActionV1 {
    CommitAnyway,
    Discard,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ResolveHeldDraftResultV1 {
    pub draft: HeldDraftV1,
    pub committed_event: Option<EventRecordV1>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CacheDiagnosticV1 {
    pub id: String,
    pub story_id: String,
    pub epoch: String,
    pub prefix_hash: String,
    pub prefix_tokens: u32,
    pub dynamic_tokens: u32,
    pub actual_cached_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
    pub break_reason: Option<String>,
    pub created_at_ms: String,
}

/// JSON payload serialized into `TaskRecordV1.resultText` upon `generate_v1` completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum GenerateOutcomePayloadV1 {
    #[serde(rename_all = "camelCase")]
    Committed {
        event_uid: String,
        event_seq: String,
        settled_microusd: String,
        prefix_hash: String,
    },
    #[serde(rename_all = "camelCase")]
    HeldDraft {
        draft_id: String,
        conflict_reason: String,
        settled_microusd: String,
        prefix_hash: String,
    },
}
```

### Commands (5 new `*_v1` commands)
1. `generate_start_v1(input: StartGenerateInputV1) -> Result<TaskSubmitResultV1, IpcErrorV1>`
2. `generate_list_held_drafts_v1(story_id: String, include_resolved: bool) -> Result<Vec<HeldDraftV1>, IpcErrorV1>`
3. `generate_resolve_held_draft_v1(draft_id: String, action: HeldDraftActionV1) -> Result<ResolveHeldDraftResultV1, IpcErrorV1>`
4. `generate_list_cache_diagnostics_v1(story_id: String, limit: u32) -> Result<Vec<CacheDiagnosticV1>, IpcErrorV1>`
5. `provider_list_models_v1(profile_id: String) -> Result<Vec<String>, IpcErrorV1>`

### Deterministic Error Code Mapping (Matches Phase 0 & Phase 1!)
- Idempotency conflict: ALWAYS **`TASK_IDEMPOTENCY_CONFLICT`** (`retryable: false`, exact Phase 0 code!)
- Queue full: **`TASK_QUEUE_FULL`** (`retryable: true`)
- Missing credential: **`SECRET_MISSING`** (`retryable: false`)
- Unpriced real model (e.g. unknown `model_override`): **`MODEL_UNPRICED`** (`retryable: false`)
- Auth / `token_uri` / SA JSON error: **`PROVIDER_AUTH_FAILED`** (`retryable: false`)
- Non-2xx HTTP error: **`PROVIDER_HTTP_ERROR`** (`retryable: false`)
- Malformed/truncated SSE stream: **`PROVIDER_STREAM_ERROR`** (`retryable: false`)
- Held draft errors: **`HELD_DRAFT_NOT_FOUND`**, **`HELD_DRAFT_ALREADY_RESOLVED`** (`retryable: false`)

---

## 7. Mandatory Phase 2 Verification Tests (P0 Gate)

Backend (`cargo test --workspace` + `--features phase0-fault-inject` + `clippy -D warnings`):
1. **Generational Windows/Cross-Platform Large Secret Chunking**: Round-trip, overwrite-shrink, simulated mid-overwrite failure preserving previous generation intact, and clean deletion of 4,096-byte Vertex SA JSON!
2. **`VertexGeminiAdapter` Security & Local Mock HTTP Tests**:
   - Rejects arbitrary `https://evil.example` and `http://` in `profile.base_url`; rejects untrusted `token_uri` in SA JSON BEFORE calling `gcp_auth`; disables redirects (`Policy::none()`); parses both raw SA JSON and wrapped JSON; never leaks key/token in error messages.
   - Streams `alt=sse` across split multibyte Korean UTF-8 boundaries, strips `thought: true` parts, aggregates `promptTokenCount`/`candidatesTokenCount + thoughtsTokenCount`/`cachedContentTokenCount`, cancels mid-stream (`Uncertain`), classifies 400/401/403/404/429 as `DefinitivelyUnbilled` (0 retries) and 500/mid-stream drop as `Uncertain` (0 retries).
   - Verifies exact `gemini-3.8-flash` pricing (`< 2027-01-01` \$0.75 / \$0.075 cached / \$3.75 vs `>= 2027-01-01` \$1.50 / \$0.15 cached / \$7.50, flat across >200K context, +10% regional) AND rejects unpriced real models pre-flight with `MODEL_UNPRICED` (0 budget reserved, 0 API calls).
3. **End-to-End Vertical Slice (`FakeProviderAdapter` + `TaskManager` + `StoryStore`)**:
   - **Atomic submission**: rejected `submit_custom` (`TASK_IDEMPOTENCY_CONFLICT` or `TASK_QUEUE_FULL`) leaves **0 orphan user events** in `story.db`!
   - **Crash-recovery & runtime finalization-failure receipt reconciliation (P0-2)**:
     - Startup crash: crashing after `story.db` commits (`generation_receipts` written) before `tasks.db` completes → startup reconciles the `Interrupted` task straight into `Completed` BEFORE IPC opens, so `task_dismiss_v1` / `task_cancel_v1` returns `AlreadyTerminal(Completed)` and double-billing is impossible.
     - **Runtime finalization failure fault-injection**: inject a failure/panic right after `story.db` commits `generation_receipts` and before `finalize_completed_now()` completes → calling `task_cancel_v1`, `task_dismiss_v1`, or `task_resume_v1` reconciles via the durable receipt to `Completed` (returning `AlreadyTerminal(Completed)` / non-recoverable error) and NEVER produces `Cancelled` alongside a committed assistant event!
   - **Cancellation vs commit serialization**: racing `task_cancel_v1` with Step 4 commit ALWAYS produces either `(Cancelled + 0 assistant event)` OR `(AlreadyTerminal(Completed) + 1 assistant event)` — NEVER `(Cancelled + committed event)`!
   - **FIFO reservation-vs-reconciliation & queue-saturation regression (P0-1 & P0-4)**:
     - Force-abort a worker while its `budget_ledger` reservation is queued but uncommitted on `StoryDbActor`'s FIFO control channel → assert `reconcile_if_reserved` runs strictly AFTER the queued reservation (and/or reservation observes cancellation) leaving **0 orphaned `'reserved'` rows**!
     - Saturate `StoryDbActor`'s bounded normal queue (`STORY_DB_QUEUE_FULL`), trigger forced 250ms abort or worker panic, and assert `BudgetReconciliationObserver` reconciles `budget_ledger('reserved')` → `released` (`NotDispatched`) or `unresolved` (`MayHaveDispatched`) immediately via `execute_control_write`! Startup crash reconciliation also verified.
   - **Server-side group privacy (P0-9)**: multi-speaker generation with `groupSecretFilter: false` STILL enforces group-safe timeline audience intersection AND `shared_beliefs`-only projection with 0 leakage of Yuna-only DM beliefs/memories!
   - **Full `GenerationSnapshot` conflict & deleted-story settlement safety (S10-B + P0-3 + P0-10)**: deleting the story mid-flight does NOT roll back settlement (`budget_ledger='settled'`, `cache_diagnostics`, `held_drafts('story_deleted')`, and `generation_receipts` all commit cleanly without calling `list_memories` on the deleted story!); changing `clock_paused`/`clock_anchor_real_at` OR editing/suppressing a memory OR advancing channel/speaker while in flight stores a `held_draft` with exact `conflict_reason`; `generate_resolve_held_draft_v1(CommitAnyway | Discard)` works cleanly.
   - **S7-C & S11/S11-A**: `ContextLimitExceeded` fails with 0 budget reserved / 0 calls; `StoryClock` advancing across day boundary preserves identical Zone 1 `cache_diagnostics.prefix_hash`!
   - **Migration v3 → v4**: opening an existing v3 `story.db` creates `backups/story-pre-v4-*.db` via `VACUUM INTO` and applies `0004_generation_v1.sql` passing `PRAGMA foreign_key_check`.
   - All Phase 0+1 tests + `committed_bindings_match_exported_contract` (0-diff) + `phase2-v1.fixtures.json` strict deserialization test PASS!

Lightweight Test Frontend (`src/**` — Gemini Helium):
- Add `Chat (Generate)` tab exercising all 5 Phase 2 commands (`generate_start_v1`, streaming progress via `task://event`, `held_drafts` resolve, `cache_diagnostics`, `provider_list_models_v1`, plus `gemini-3.8-flash` Vertex preset form) via frozen `bindings.ts` + Phase 2 fixture mock + Vitest tests (`pnpm check`, `pnpm test:run`, `pnpm build`, `bindings.ts` 0-diff).
