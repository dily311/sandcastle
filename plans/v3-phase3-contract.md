# Sandcastle v3 — Phase 3 Canonical Library, Tavern, Regex/Lint & Multi-Provider Contract (Agent-to-Agent Spec — Rev 4)

> **Baseline**: Phase 2 PASS (`ab4ef653`, Rust 78/78, fault-inject 81/81, clippy 0 warnings, Vitest 36/36, Windows + Android arm64 release builds PASS, live Vertex AI `gemini-3.8-flash` end-to-end PASS).
> **Rule**: All Phase 0 (10), Phase 1 (22), and Phase 2 (5) IPC commands, `story.db` migrations `1..=4`, `tasks.db` schema, and all Phase 0–2 stability/security/budget invariants MUST remain 100% backward-compatible with zero regression (except the explicit conservative HTTP 429 billing upgrade in §4.4 and schema v5 migration assertions in §3/§7).

---

## 1. Workspace Crate DAG (Strictly Acyclic!)

```
Cargo.toml workspace members:
  - crates/task-core       (Phase 0/2 — zero domain deps; untouched in Phase 3)
  - crates/tavern          (NEW Phase 3 — pure Rust SillyTavern V2/V3 parser, ReDoS-safe RegexProcessor, StreamingThinkFilter & Response Linter; ZERO workspace crate deps!)
  - crates/story-core      (Phase 1/2/3 — add LIBRARY_MIGRATION 0005_library_v1.sql, library CRUD with scope enforcement, story library bindings + zone1_cutoff_seq, event_swipes full CoW across snapshot/mutate_event/select_swipe, fork story-scoped cloning & remapping; ZERO dep on memory/provider/task/tavern)
  - crates/memory-core     (Phase 1 — depends ONLY on story-core; untouched DAG)
  - crates/provider-core   (Phase 1/2/3 — add OpenAiCompatAdapter [DNS-pinned SSRF guard], GeminiAiStudioAdapter, ClaudeAdapter, shared gemini_wire, normalized Usage & tier-aware Pricing in budget.rs, structured 2-Zone PromptZones in planner.rs, credential-exfil-safe upsert_profile; ZERO workspace crate deps!)
  - src-tauri              (Composition root: wires tavern + story-core + memory-core + provider-core into unified 2-Zone PromptAssembler, GenerateTaskExecutor with StreamingThinkFilter & frozen Stored Regex, migration v1..=5 registration, and 10 new Phase 3 IPC v1 commands)
```

- Every non-test crate root MUST carry `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`.
- `crates/tavern` uses ONLY pure-Rust crates (`serde`, `serde_json`, `base64`, `crc32fast`, `thiserror`, `regex`, `fancy-regex`) — builds cleanly on Windows and Android `aarch64-linux-android` with zero C/zlib dependencies!

---

## 2. `crates/tavern` — Bounded SillyTavern Parser, ReDoS-Safe RegexProcessor & Streaming Linter

### 2.1 Bounded SillyTavern V2/V3 Parser (Zero Decompression-Bomb Surface)
- **Hard size & structural guards enforced BEFORE allocation and cumulatively**:
  - `MAX_IMPORT_BASE64_BYTES = 22 * 1024 * 1024` (checked on raw `payload_base64.len()` BEFORE Base64 decode!).
  - `MAX_IMPORT_BYTES = 16 * 1024 * 1024` (16 MiB max decoded file bytes).
  - `MAX_CARD_JSON_BYTES = 4 * 1024 * 1024` (4 MiB max per candidate card JSON payload AND cumulative across all candidate chunks in a single PNG!).
  - `MAX_PNG_CHUNKS = 4_096`.
- **Strict PNG chunk & CRC validation**:
  - Verify 8-byte PNG signature (`\x89PNG\r\n\x1a\n`), require leading `IHDR` and terminating `IEND`, reject trailing garbage beyond `IEND` or truncated chunks.
  - Strictly use checked arithmetic (`checked_add`, `chunk_len <= 0x7fff_ffff`) on all offsets/lengths.
  - Compute and verify IEEE **CRC-32** (`crc32fast`) over `(chunk_type || chunk_data)` on EVERY parsed chunk; any CRC mismatch returns `TavernError::InvalidChunk` (`TAVERN_PARSE_ERROR`).
  - **Compressed chunks explicitly REJECTED**: `zTXt` chunks and `iTXt` chunks with `compression_flag != 0` MUST be rejected with `TavernError::UnsupportedCompressedChunk` (`TAVERN_PARSE_ERROR`) — zero zlib/decompression-bomb surface! Only uncompressed `tEXt` and uncompressed `iTXt` (`compression_flag == 0`) are accepted.
  - Before Base64-decoding any `ccv3`/`chara` chunk payload, check `encoded.len() <= (MAX_CARD_JSON_BYTES / 3 + 2) * 4` and track cumulative decoded bytes `<= MAX_CARD_JSON_BYTES` across candidate chunks.
- **Auto-detection & parsers (`detect`, `parse_card`, `parse_preset`, `parse_lorebook`, `parse_regex_scripts`, `parse_quick_replies`)**:
  - **Character Card V2/V3** (PNG `ccv3` preferred over `chara`, or raw JSON): extracts allowlisted prompt fields (`name`, `description`, `personality`, `scenario`, `first_mes`, `alternate_greetings`, `mes_example`, `system_prompt`, `post_history_instructions`), metadata (`creator_notes`, `tags`), optional embedded `character_book` (`Lorebook`), and optional embedded `extensions.regex_scripts` (`Vec<RegexScript>`).
  - **Preset**: extracts `prompts` (`PromptBlock { identifier, name, role, content, enabled, injection_position, injection_depth, marker }`), `prompt_order` (preserving exact user slot ordering), generation params (`temperature` / `temp_openai`, `max_tokens` / `openai_max_tokens`, `top_p`, `top_k`), and optional embedded `regex_scripts`.
  - **WorldInfo / Lorebook**: extracts `LoreEntry { uid, keys, secondary_keys, content, comment, constant, selective, selective_logic, enabled, order, position, depth }` (supports both object-map `{ "0": ... }` and array formats).
  - **Regex Scripts**: extracts `RegexScript { id, script_name, find_regex, replace_string, trim_strings, placement: Vec<RegexPlacement>, disabled, markdown_only, prompt_only, run_on_edit, substitute_regex: MacroMode, min_depth, max_depth }`.
  - **Quick Replies**: extracts `QuickReplySet { name, entries: Vec<QuickReply> }`.
- **Actor isolation**: `tavern_import_v1` runs Base64 decoding, PNG/JSON parsing, and regex validation completely **OUTSIDE** `StoryDbActor`, opening only a short `BEGIN IMMEDIATE` transaction to persist already-validated rows.

### 2.2 ReDoS-Safe & Amplification-Bounded `RegexProcessor`
- **Hard bounds (`crates/tavern/src/regex_engine.rs`)**:
  - `MAX_RULES = 128`
  - `MAX_PATTERN_BYTES = 2_048` — enforced on raw `find_regex` at save/import time AND **incrementally during macro substitution** (`{{char}}`/`{{user}}`) BEFORE allocating an expanded string!
  - `MAX_REPLACEMENT_BYTES = 4_096` — enforced on raw `replace_string` AND **incrementally during macro substitution** BEFORE allocating an expanded string!
  - **Bounded streaming macro expander (`expand_macros_bounded`)**: scans the template chunk-by-chunk, checking `out.len().checked_add(piece.len()) <= Some(limit)` BEFORE pushing every literal segment or macro replacement value (so even multi-megabyte character/user names can NEVER cause large intermediate allocations before validation!). On overflow at runtime, abort & skip that rule (`skipped_rules += 1`).
  - `MAX_COMPILED_REGEX_BYTES = 2 * 1024 * 1024` — enforced via `fancy_regex::RegexBuilder::new(&source).delegate_size_limit(MAX_COMPILED_REGEX_BYTES).delegate_dfa_size_limit(MAX_COMPILED_REGEX_BYTES).backtrack_limit(10_000)`.
  - `MAX_INPUT_BYTES = 256 * 1024` — reject oversized preview input with `VALIDATION_ERROR`; skip rule safely if runtime input exceeds cap.
  - `MAX_OUTPUT_BYTES = 256 * 1024` — enforced incrementally during replacement; if applying a rule would exceed `MAX_OUTPUT_BYTES`, abort that rule, keep prior text unchanged, and increment `skipped_rules`!
  - `MAX_MATCHES_PER_RULE = 1_024` AND `MAX_TOTAL_MATCHES = 8_192` across all rules in one pass.
- **Bounded iterative replacement loop (NO unbounded `replace_all`!)**:
  - For global (`/g`) rules, iterate with `regex.find_from_pos(&current, pos)` tracking match count and output byte count.
  - On a zero-length match (`m.start() == m.end()`), advance `pos` by one UTF-8 scalar boundary (`char::len_utf8()`) so zero-width patterns (`^`, `(?=a)`, `.*`) can never infinite-loop.
  - If a rule hits `BacktrackLimitExceeded`, `MAX_MATCHES_PER_RULE`, `MAX_TOTAL_MATCHES`, `MAX_OUTPUT_BYTES`, or post-macro pattern/compiled-size overflow: discard partial output of THAT rule, preserve text before that rule, and increment `skipped_rules` (never panics, never hangs!).
- **Actor isolation**: `RegexProcessor` MUST ALWAYS execute **OUTSIDE** `StoryDbActor` (both in `library_preview_regex_v1` and in `build_generation_prompt` / `GenerateTaskExecutor`).
- `validate_regex_script(script)` validates raw pattern syntax, flags (`/pattern/flags` with `g,i,m,s`), lengths (`MAX_PATTERN_BYTES`, `MAX_REPLACEMENT_BYTES`), and `RegexBuilder` compile limits at save/import time (`VALIDATION_ERROR`).

### 2.3 Cross-Chunk `StreamingThinkFilter` & Deterministic `lint_assistant_response`
- **`StreamingThinkFilter`** (state machine in `crates/tavern/src/lint.rs`):
  - Runs incrementally inside `GenerateTaskExecutor` on EVERY raw text delta BEFORE appending to visible text or calling `ctx.report_progress(...)`!
  - Strips `<think>...</think>` (case-insensitive `<think>` / `</think>`) cleanly even when tags are split across arbitrary SSE chunk boundaries (e.g., `"<th"` + `"ink>secret</thi"` + `"nk>Hello"`).
  - Buffers ambiguous trailing prefixes matching a prefix of `<think>` (outside think) or `</think>` (inside think) until disambiguated.
  - On `finish()`, flushes non-tag tail outside think and discards any unclosed trailing `<think>...` block so leaked reasoning NEVER appears in progress IPC events or committed events!
- **`lint_assistant_response(text, frozen_stored_rules, ctx, is_edit)`**:
  - Runs `StreamingThinkFilter` (idempotent safety pass), normalizes `\r\n` → `\n`, collapses `>= 3` consecutive newlines to `\n\n`, trims leading/trailing whitespace.
  - Applies the **preparation-frozen** `RegexTarget::Stored` (`RegexPlacement::AiOutput`) rules BEFORE emitting the final progress update and BEFORE committing to `story.db` (or `held_drafts`).

---

## 3. Schema Migration `0005_library_v1.sql` (`story.db`, schema v4 → v5)

Registered as `story_core::LIBRARY_MIGRATION` (`id: 5, name: "0005_library_v1"`) and included in `StoryStore::open_file` (`[1, 2, 3, 4, 5]`). Exercises Phase 1's automatic `VACUUM INTO` pre-migration backup (`story-pre-v5-*.db`) + atomic tx + `PRAGMA foreign_key_check`:

```sql
ALTER TABLE provider_profiles ADD COLUMN secret_bound_target TEXT;

CREATE TABLE library_items (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    kind TEXT NOT NULL CHECK (kind IN ('preset', 'lorebook', 'regex', 'quick_reply')),
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    scope TEXT NOT NULL DEFAULT 'global' CHECK (scope IN ('global', 'character', 'story')),
    scope_id TEXT,
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
    sort_order INTEGER NOT NULL DEFAULT 0,
    order_key TEXT NOT NULL CHECK (length(trim(order_key)) > 0),
    data_json TEXT NOT NULL CHECK (json_valid(data_json)),
    raw_json TEXT NOT NULL CHECK (json_valid(raw_json)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    deleted_at INTEGER,
    CHECK (
        (scope = 'global' AND scope_id IS NULL)
        OR (scope IN ('character', 'story') AND scope_id IS NOT NULL AND length(trim(scope_id)) > 0)
    )
);
CREATE INDEX idx_library_items_kind_scope ON library_items(kind, scope, scope_id, sort_order, order_key, id);

CREATE TABLE story_library_links (
    story_id TEXT PRIMARY KEY NOT NULL REFERENCES story(id),
    preset_id TEXT REFERENCES library_items(id),
    zone1_cutoff_seq INTEGER NOT NULL DEFAULT 0 CHECK (zone1_cutoff_seq >= 0),
    updated_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE story_lorebooks (
    story_id TEXT NOT NULL REFERENCES story(id),
    lorebook_id TEXT NOT NULL REFERENCES library_items(id),
    sort_order INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (story_id, lorebook_id)
) WITHOUT ROWID;
CREATE INDEX idx_story_lorebooks_order ON story_lorebooks(story_id, sort_order, lorebook_id);

CREATE TABLE event_swipes (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(trim(id)) > 0),
    story_id TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq > 0),
    swipe_index INTEGER NOT NULL CHECK (swipe_index >= 0),
    body TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 0 CHECK (is_active IN (0, 1)),
    created_at INTEGER NOT NULL,
    FOREIGN KEY (story_id, seq) REFERENCES event(story_id, seq),
    UNIQUE (story_id, seq, swipe_index)
);
CREATE UNIQUE INDEX idx_event_swipes_one_active ON event_swipes(story_id, seq) WHERE is_active = 1;
```

### Strict CoW, Scope Isolation & Migration Invariants
1. **Unified Swipe CoW across ALL event mutations (`crates/story-core/src/events.rs`)**:
   - Extend `snapshot(tx, target, e)` (when schema v5 `event_swipes` table is present, preserving standalone v1–v4 `story-core`/`memory-core` unit test compatibility!) to copy ALL `event_swipes` rows from `(e.owner_story_id, e.seq)` into `(target, e.seq)` with **fresh UUID `id`s**, preserving `(swipe_index, body, is_active, created_at)`.
   - Extend `EventMutation` with `SelectSwipe(u32)` alongside `EditBody(String)`, `SoftDelete`, and `Purge` so EVERY mutation shares the exact same atomic `BEGIN IMMEDIATE` CoW path (`mutate_event`):
     - Resolve `e = winner(tx, id, seq)` inside the transaction; for `SelectSwipe(idx)`, verify swipe `(e.owner_story_id, seq, idx)` exists (`SWIPE_NOT_FOUND`) BEFORE any mutation!
     - Snapshot `(e.owner_story_id, seq)` (event + `event_audience` + `event_swipes` with fresh IDs!) into every unprotected direct child `c` (`parent_id = id AND fork_seq >= seq AND purged = 0 AND NOT EXISTS (event for c, seq)`).
     - Invoke `hook.before_event_mutated(tx, &MutationContext { ... })` (invalidating dependent memories in `id` ONLY!).
     - If `e.owner_story_id != id`, `snapshot(tx, id, &e)` (copies event + `event_audience` + `event_swipes` with fresh IDs into `id`).
     - Apply branch-local mutation on `(id, seq)`:
       - `EditBody(b)`: update `event.body = b` AND update active swipe (`UPDATE event_swipes SET body = ? WHERE story_id = ? AND seq = ? AND is_active = 1`) so active swipe body never drifts from `event.body`!
       - `SelectSwipe(idx)`: set `event.body = target_swipe.body`, clear previous active (`is_active = 0`), set `swipe_index = idx` to `is_active = 1` — preserving the previously active swipe's original body intact for future switch-back!
       - `SoftDelete`: set `event.deleted = 1` (branch-local swipes isolated from parent/children).
       - `Purge`: set `event.body = ''`, `deleted = 1`, `purged = 1`, `DELETE FROM event_audience WHERE story_id = ? AND seq = ?`, AND `DELETE FROM event_swipes WHERE story_id = ? AND seq = ?` so purged text is completely erased from `id` while surviving intact on snapshotted children!
     - Bump `story.updated_at` and `story.cache_epoch += 1` on `id` ONLY.
   - `story_select_swipe_v1(story_id, seq, swipe_index)` simply executes `mutate_event(tx, hook, story_id, seq, EventMutation::SelectSwipe(swipe_index))` in ONE `BEGIN IMMEDIATE` transaction!
2. **Strict Scope Ownership & Story-Scoped Fork Cloning (`S10-A`)**:
   - **`library_upsert_v1`**:
     - Enforces `Global => scope_id.is_none()`, `Character => non-deleted person(id)`, `Story => non-deleted, non-purged story(id)`.
     - On update of an existing `id`, REJECTS any attempt to mutate `(kind, scope, scope_id)` (`VALIDATION_ERROR`).
     - Inside the SAME `BEGIN IMMEDIATE` transaction, invalidates affected `story.cache_epoch += 1`:
       - `scope == 'story'`: bump `story.cache_epoch += 1` for `id = scope_id`.
       - `scope == 'global'`: for `preset`, bump stories bound to `id`; for `lorebook`, bump stories in `story_lorebooks` referencing `id`; for `regex`, bump all non-deleted, non-purged stories.
       - `scope == 'character'`: bump all non-deleted, non-purged stories (safe upper bound since character speaker binding is per-generate).
     - `library_soft_delete_v1` performs the exact same transactional `cache_epoch` invalidation on affected stories!
   - **`story_bind_library_v1`**:
     - Rejects non-existent or soft-deleted `preset_id`/`lorebook_ids`, mismatched `kind`, OR any `scope == 'story'` item whose `scope_id != story_id` (cross-story binding forbidden with `VALIDATION_ERROR`!).
     - Updates `story_library_links` (preserving `zone1_cutoff_seq`) and `story_lorebooks` and bumps `story.cache_epoch += 1` atomically.
   - **`story_fork_v1`** (inside the SAME `BEGIN IMMEDIATE` fork transaction):
     - Clones ALL non-deleted `library_items` where `scope = 'story' AND scope_id = parent_story_id` (all kinds: `preset`, `lorebook`, `regex`, `quick_reply`) into fresh rows with new UUID `id`s, `scope_id = child_story_id`, and **verbatim copied immutable `order_key`** (initialized to the original row's `id` on initial creation and preserved unchanged across forks so tied `(scope_rank, sort_order)` rules ALWAYS execute in the exact same order on forked children!), building `remap: HashMap<old_id, new_id>`.
     - Copies `story_library_links` (`preset_id` remapped through `remap` if story-scoped; `zone1_cutoff_seq = min(parent.zone1_cutoff_seq, fork_seq)`!) into `child_story_id`.
     - Copies `story_lorebooks` (`lorebook_id` remapped through `remap` if story-scoped, preserving `sort_order`) into `child_story_id`.
     - Result: Parent edits/deletions of story-scoped presets, lorebooks, regex scripts, or quick replies NEVER leak into forked children, and vice versa!
3. **Broken/deleted preset fallback**: If `story_library_links.preset_id` points to a soft-deleted item (or `None`), prompt assembly falls back cleanly to the built-in default preset (`fallback_preset_used: true`) with zero errors. Soft-deleted lorebooks/regex scripts and any cross-story `scope='story'` items are strictly ignored at assembly time.
4. **Standalone v1–v4 & v5 Migration Compatibility**:
   - `StoryStore::open_file` runs migrations `[1, 2, 3, 4, 5]` (`schema_version = 5`).
   - Existing `story-core` / `memory-core` unit tests opening v1/v2 DBs continue to pass untouched; `src-tauri/src/story_store.rs` updates latest-schema assertions to `5` AND verifies ALL THREE upgrade paths separately: standalone `v3 -> v4` (`story-pre-v4-*`), `v4 -> v5` (`story-pre-v5-*`), and direct `v3 -> v5` (`story-pre-v5-*`) with `PRAGMA foreign_key_check`!

---

## 4. Multi-Provider Adapters, Security & Unified Pricing (`crates/provider-core`)

### 4.1 Credential-Exfiltration Guard on `upsert_profile` & `set_secret` (`crates/provider-core/src/lib.rs`)
- Validate `(provider_kind, base_url)` on EVERY `upsert_profile` AND at runtime before EVERY secret read or HTTP call (covering both new and legacy saved profiles!):
  - `fake`: `base_url` empty/ignored.
  - `vertex`: `validate_location(&base_url)` (Phase 2 rule).
  - `gemini`: `base_url` MUST be empty `""` (`VALIDATION_ERROR` otherwise).
  - `claude`: `base_url` MUST be empty `""` (`VALIDATION_ERROR` otherwise).
  - `openai`: `validate_openai_base_url(&base_url)` (normalized canonical URL).
- **Credential-to-Endpoint Binding & Legacy Exfiltration Defense**:
  - `provider_profiles.secret_bound_target` (added in `0005_library_v1.sql`, `NULL` for pre-v5 legacy rows) stores the canonical target binding:
    - For `gemini`, `claude`, remote `openai`: `format!("{provider_kind}:{canonical_base_url}")`.
    - For `vertex`: `provider_set_secret_v1(id, Some(secret))` validates `cred = VertexCredential::parse(secret, &profile.base_url)?` at save time and records `format!("vertex:{}:{}", canonical_base_url, cred.location())`, binding BOTH `profile.base_url` AND the wrapper-resolved effective location!
  - `provider_set_secret_v1(id, Some(secret))` atomically writes the secret to `SecretStore` and stores `secret_bound_target` on `provider_profiles`; `provider_set_secret_v1(id, None)` clears the secret from `SecretStore`, rotates `secret_ref` to a fresh UUID, and sets `secret_bound_target = NULL`.
  - **Metadata-only presence checks (ZERO unverified `SecretStore::get()` reads!)**:
    - `list_profiles` / `profile` compute `has_secret` strictly from SQLite metadata (`secret_bound_target` present and matching the profile's `(provider_kind, canonical_base_url)`) — NEVER calling `SecretStore::has()` / `SecretStore::get()`!
    - On `upsert_profile` when updating an existing `id` and EITHER `provider_kind` OR normalized `base_url` changed:
      - If `old.secret_bound_target.is_some()`: **REJECT** with `ProviderError::Validation` (`VALIDATION_ERROR` — caller must explicitly clear the secret via `provider_set_secret_v1(id, None)` first!).
      - If `old.secret_bound_target.is_none()` (including any pre-v5 legacy row): **rotate `secret_ref` to a fresh UUID** without reading `SecretStore`, and keep `secret_bound_target = NULL` (permanently isolating any orphaned legacy credential!).
  - **Runtime verification BEFORE reading/sending ANY credential (`list_models` and `stream_generate`)**:
    - For any credential-bearing profile (`vertex`, `gemini`, `claude`, remote `openai`), verify `secret_bound_target` matches `(provider_kind, canonical_base_url)` BEFORE calling `SecretStore::get(&secret_ref)`!
    - Any legacy pre-v5 profile with `secret_bound_target IS NULL` or mismatched binding MUST be **REJECTED** with `ProviderError::SecretMissing` (`SECRET_MISSING` — requiring explicit reauthorization via `provider_set_secret_v1`).
    - For `vertex`: BOTH `generate_preview_prompt_v1` (using SQLite metadata only — 0 `SecretStore` reads!) AND `GenerateTaskExecutor` derive the effective Vertex location from `secret_bound_target` (falling back to `validate_location(&profile.base_url)` ONLY on preview when `secret_bound_target IS NULL`), and `adapter()` verifies `cred.location() == bound_effective_location` before use so preview and send pricing/endpoint ALWAYS match!
- **Loopback NEVER holds or transmits credentials**:
  - For `openai` loopback profiles (`http://127.0.0.1`, `http://[::1]`, `http://localhost`), `provider_set_secret_v1(id, Some(_))` MUST REJECT with `ProviderError::Validation`, AND `OpenAiCompatAdapter` MUST NEVER read `SecretStore` or attach `Authorization` on loopback requests (even if a legacy DB row had a secret!).

### 4.2 `OpenAiCompatAdapter` (`provider_kind = "openai"`) — DNS-Pinned SSRF Defense
- **Strict URL validation & canonicalization (`validate_openai_base_url`)**:
  - Empty `base_url` → `"https://api.openai.com/v1"`.
  - Parse via `url::Url`; reject userinfo (`!username().is_empty() || password().is_some()`), query string, or fragment; strip trailing `/` on path.
  - **Explicit loopback HTTP exception**: `scheme == "http"` ONLY when `host` is literally `"127.0.0.1"`, `"[::1]"`, or `"localhost"`.
  - **Remote HTTPS**: `scheme == "https"`, `host` MUST be a multi-label DNS domain name (reject IPv4/IPv6 literals, `localhost`, `.local`, `.internal`, `.home.arpa`, single-label hosts).
- **DNS Resolution & IP Pinning BEFORE every connection (`list_models` AND `stream_generate`)**:
  - Resolve `(host, port)` with `tokio::net::lookup_host`. Reject empty resolution.
  - For loopback HTTP: verify **ALL** resolved `IpAddr`s satisfy `is_loopback()`.
  - For remote HTTPS: verify **ALL** resolved `IpAddr`s (including IPv4-mapped IPv6 `::ffff:a.b.c.d` unmapped to IPv4!) are strictly public/global — REJECT loopback, RFC1918 private (`10/8`, `172.16/12`, `192.168/16`), link-local (`169.254/16`, `fe80::/10`), CGNAT (`100.64/10`), unspecified (`0.0.0.0`, `::`), broadcast, multicast, documentation (`192.0.2/24`, `198.51.100/24`, `203.0.113/24`, `2001:db8::/32`), benchmark (`198.18/15`), IETF protocol (`192.0.0/24`), reserved (`240/4`), unique-local IPv6 (`fc00::/7`), discard (`100::/64`).
  - Build `reqwest::Client` pinned with `.resolve_to_addrs(host, &validated_addrs)` (prevents DNS rebinding while preserving original hostname for TLS SNI & certificate verification!), `.no_proxy()`, `.redirect(reqwest::redirect::Policy::none())`, and `.retry(reqwest::retry::never())`!
- **Request Body**:
  - `model`, `messages` (`system` / `user` / `assistant`), `stream: true`.
  - `stream_options: { "include_usage": true }` on hosts supporting it (`api.openai.com`, `openrouter.ai`, `integrate.api.nvidia.com`, `api.deepseek.com`).
  - Token cap key: `max_completion_tokens` for `gpt-5*` / `o1*` / `o3*` / `o4*` (after stripping any `vendor/` prefix), `max_tokens` otherwise.
  - Optional `temperature` (from `temperature_milli`), `top_p`, `reasoning_effort` (from `thinking_level`).
- **Byte-Safe SSE Parser & Reasoning Separation**:
  - Reads ONLY `delta.content` for visible text deltas; ignores `delta.reasoning_content` / `delta.reasoning` from visible text while counting `usage.completion_tokens`.
  - Extracts `usage.prompt_tokens`, `usage.completion_tokens`, and `cached_tokens` from `usage.prompt_tokens_details.cached_tokens` / `usage.prompt_cache_hit_tokens` / `usage.cached_tokens` (`input_excludes_cache = false`).
- **Model Listing (`list_models`)**: `GET {base_url}/models` via the same DNS-pinned client (no Bearer header on loopback), bounded body cap, returning sorted `data[].id`.

### 4.3 `GeminiAiStudioAdapter` (`provider_kind = "gemini"`) & `ClaudeAdapter` (`provider_kind = "claude"`)
- **`GeminiAiStudioAdapter`**:
  - Hardcoded trusted host `https://generativelanguage.googleapis.com`; production `base_url` MUST be empty `""` (`#[cfg(test)] new_with_test_endpoint` for mock tests only).
  - Shares `mod gemini_wire` with `VertexGeminiAdapter` (`systemInstruction` = Zone 1 `fixed_system`, `contents` = `zone1_history` followed by Zone 2 without cross-zone role merging; byte-safe `alt=sse` parser with `thought` stripping + `thoughtsTokenCount` + `cachedContentTokenCount`, `input_excludes_cache = false`).
  - Header `x-goog-api-key: <secret>` (NEVER put API key in URL query string, logs, or error strings!).
  - Stream: `POST /v1beta/models/{model_id}:streamGenerateContent?alt=sse`; List: `GET /v1beta/models?pageSize=1000` filtering `supportedGenerationMethods` containing `"generateContent"`.
- **`ClaudeAdapter`**:
  - Hardcoded trusted host `https://api.anthropic.com`; production `base_url` MUST be empty `""` (`#[cfg(test)] new_with_test_endpoint` for mock tests only).
  - Headers: `x-api-key: <secret>`, `anthropic-version: 2023-06-01`.
  - **2-Zone Prompt Caching (NO cross-zone role merging!)**:
    - `system`: `[{ "type": "text", "text": zone1_system, "cache_control": { "type": "ephemeral" } }]` (when non-empty).
    - `messages`: emits structured `zone1_history` first (guaranteed to end on `assistant` whenever non-empty — see §5!), attaching `"cache_control": { "type": "ephemeral" }` ONLY to the last Zone 1 history message; then emits Zone 2 (`dynamic_context` + `zone2_messages`, starting with `user`, merging consecutive same-role messages strictly *within* Zone 1 or *within* Zone 2 — NEVER across the Zone 1/Zone 2 boundary!).
  - **Byte-Safe Anthropic SSE Parser**: parses `message_start` (`input_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`), `content_block_delta` (`text_delta` emitted; `thinking_delta` skipped), `message_delta` (`output_tokens`, `stop_reason`), `message_stop`, and `error`; marks `input_excludes_cache = true`.
  - List models: `GET /v1/models` returning sorted `data[].id`.

### 4.4 End-to-End Streaming & HTTP Safety Guarantees (ALL Adapters)
Mandatory on `VertexGeminiAdapter`, `GeminiAiStudioAdapter`, `OpenAiCompatAdapter`, and `ClaudeAdapter`:
- `.no_proxy()`, `.redirect(reqwest::redirect::Policy::none())`, `.retry(reqwest::retry::never())`.
- Explicit timeouts: `connect_timeout = 15s`, per-chunk idle read timeout = `60s`, `list_models` total timeout = `30s`, stream total deadline = `600s`.
- Hard byte caps:
  - `MAX_SSE_FRAME_BYTES = 512 * 1024` (512 KiB per SSE event/frame).
  - `MAX_STREAM_TOTAL_BYTES = 8 * 1024 * 1024` (8 MiB raw wire bytes per stream).
  - `MAX_ASSISTANT_TEXT_BYTES = 1 * 1024 * 1024` (1 MiB accumulated visible text in `GenerateTaskExecutor`).
  - `MAX_MODELS_BODY_BYTES = 4 * 1024 * 1024` (4 MiB cap enforced via chunked streaming read on `list_models` — NO unbounded `.bytes()`/`.text()`!).
- Cancellation & Billing Certainty:
  - Check `cancel_token` on every chunk; clean EOF without terminal completion event (`[DONE]` / `message_stop` / `finishReason`) OR byte-cap/timeout/mid-stream-error returns `ProviderCallError` with `BillingCertainty::Uncertain` (so reservation becomes `unresolved`, NEVER `released`!).
  - `BillingCertainty::DefinitivelyUnbilled` is permitted ONLY for pre-dispatch errors or deterministic non-executing 4xx HTTP rejections (**400, 401, 403, 404 ONLY**) before any generation stream starts.
  - **Conservative HTTP 429 policy (ALL adapters including `VertexGeminiAdapter`)**: HTTP `429` MUST return `BillingCertainty::Uncertain` (`unresolved`, ZERO retries!) across ALL adapters (`VertexGeminiAdapter`, `GeminiAiStudioAdapter`, `OpenAiCompatAdapter`, `ClaudeAdapter`). Explicitly update Phase 2's `crates/provider-core/src/vertex.rs:214` and `vertex_tests.rs:138-155` so 429 asserts `BillingCertainty::Uncertain` / `unresolved` with zero retries!
- Progress publication in `GenerateTaskExecutor`: pipe every raw delta through `StreamingThinkFilter` BEFORE accumulating visible text or calling `ctx.report_progress(...)`, enforcing `MAX_ASSISTANT_TEXT_BYTES`, and apply `lint_assistant_response` with preparation-frozen `Stored` regex rules before final progress report and DB commit!

### 4.5 Unified Normalized `Usage` & Tier-Aware `Pricing` (`crates/provider-core/src/budget.rs`)
Single source of truth in `crates/provider-core/src/budget.rs` (replacing the 3-arg `Pricing::cost`), used identically by `generate_preview_prompt_v1`, `GenerateTaskExecutor` reservation, settlement, and post-dispatch cancellation:

```rust
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub cached_tokens: Option<u32>,
    pub cache_write_tokens: Option<u32>,
    pub input_excludes_cache: bool, // true ONLY for Claude raw wire counts
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NormalizedUsage {
    pub total_input_tokens: u32,
    pub uncached_input_tokens: u32,
    pub cache_read_tokens: u32,
    pub cache_write_tokens: u32,
    pub output_tokens: u32,
}
```
- **`Usage::validate_and_normalize(&self) -> Result<NormalizedUsage>` (strict checked arithmetic throughout!)**:
  - If `input_excludes_cache == false`:
    - `let cache_total = cache_read.checked_add(cache_write).ok_or(ProviderError::InvalidUsage)?;`
    - `let uncached = input_tokens.checked_sub(cache_total).ok_or(ProviderError::InvalidUsage)?;`
    - `total_input = input_tokens`.
  - If `input_excludes_cache == true` (Claude):
    - `let cache_total = cache_read.checked_add(cache_write).ok_or(ProviderError::InvalidUsage)?;`
    - `let total_input = input_tokens.checked_add(cache_total).ok_or(ProviderError::InvalidUsage)?;`
    - `uncached = input_tokens`.
  - **Fail-closed settlement on missing or inconsistent usage**:
    - On completed stream: if `usage` is `None` OR `validate_and_normalize()` fails → settle conservatively at `estimate` (with `usage = None`, NEVER fail open or release!).
    - On post-dispatch cancellation: if `usage` validates → settle at `pricing.settle(&usage)`; otherwise mark `unresolved` (NEVER `released`!).

```rust
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PricingRates {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Pricing {
    pub base: PricingRates,
    pub long_context_threshold: Option<u32>,
    pub long_context: Option<PricingRates>,
    pub max_supported_context_tokens: Option<u32>,
}
```
- **`Pricing::resolve(kind: &str, model: &str, endpoint_or_location: &str, now_ms: i64) -> Result<Self>`**:
  - **`fake`**: `0 / 0 / 0 / 0`.
  - **`vertex`** (`endpoint_or_location` = validated Vertex location; regional != `"global"` applies `ceil(rate * 110 / 100)`):
    - `gemini-3.8-flash`:
      - `< 2027-01-01T00:00:00Z` (`1_798_761_600_000`): `750_000 / 75_000 / 0 / 3_750_000` (flat >200K)
      - `>= 2027-01-01T00:00:00Z`: `1_500_000 / 150_000 / 0 / 7_500_000` (flat >200K)
    - `gemini-2.5-flash`: `300_000 / 30_000 / 0 / 2_500_000` (flat >200K)
    - `gemini-2.5-pro`:
      - `<= 200_000`: `1_250_000 / 125_000 / 0 / 10_000_000`
      - `> 200_000` (`long_context_threshold = Some(200_000)`): **`2_500_000 / 250_000 / 0 / 15_000_000`**
  - **`gemini`** (`https://generativelanguage.googleapis.com` ONLY; conservative paid-tier upper bounds; reject floating `*-latest` aliases with `MODEL_UNPRICED`!):
    - `gemini-3-flash-preview`: `500_000 / 50_000 / 0 / 3_000_000`
    - `gemini-3.1-flash-lite-preview`: `250_000 / 25_000 / 0 / 1_500_000`
    - `gemini-2.5-flash`: `300_000 / 30_000 / 0 / 2_500_000`
    - `gemini-2.5-pro`: `<= 200_000`: `1_250_000 / 125_000 / 0 / 10_000_000`; `> 200_000`: **`2_500_000 / 250_000 / 0 / 15_000_000`**
  - **`openai`** (strictly endpoint-bound — unofficial third-party endpoints NEVER inherit OpenAI pricing!):
    - Verified loopback HTTP (`http://127.0.0.1` / `http://[::1]` / `http://localhost`): `0 / 0 / 0 / 0`.
    - `https://openrouter.ai/api/v1` (host `openrouter.ai`): ONLY models with an **exact single `":free"` variant** (`let Some((base, variant)) = model.split_once(':')` where `!base.is_empty() && variant == "free" && !base.contains(':') && !model.chars().any(char::is_whitespace)`) → `0 / 0 / 0 / 0`; ALL other OpenRouter models (including combined modifiers like `:online:free`, `:free:online`, `:nitro:free`!) → `MODEL_UNPRICED`!
    - `https://integrate.api.nvidia.com/v1` (host `integrate.api.nvidia.com`): ONLY explicit allowlisted developer-tier models (`qwen/qwen4-35b-a3b`, `z-ai/glm-5.3-flash`, `nvidia/nemotron-3.5-bolt-e4b`, `nvidia/nemotron-3.5-lightning-30b-a3b`, `nvidia/nemotron-3.5-super-vl-120b-a12b`, `moonshotai/kimi-k3.1-pro`) → `0 / 0 / 0 / 0`; all others → `MODEL_UNPRICED`.
    - Official `https://api.openai.com/v1` (host `api.openai.com`) ONLY:
      - `gpt-4o-mini`: `150_000 / 75_000 / 0 / 600_000`
      - `gpt-4o`: `2_500_000 / 1_250_000 / 0 / 10_000_000`
      - `gpt-4.1-mini`: `400_000 / 100_000 / 0 / 1_600_000`
      - `gpt-4.1`: `2_000_000 / 500_000 / 0 / 8_000_000`
      - `gpt-5-mini`: `250_000 / 25_000 / 0 / 2_000_000`
      - `gpt-5`: `1_250_000 / 125_000 / 0 / 10_000_000`
  - **`claude`** (`https://api.anthropic.com` ONLY; 5-min ephemeral cache write = 1.25x, cache read = 0.1x; `max_supported_context_tokens = Some(200_000)` — requests exceeding 200K input reject pre-flight with `CONTEXT_LIMIT_EXCEEDED` since we never enable long-context beta headers!):
    - `claude-opus-4-5-20251101` / `claude-opus-4-5`: **`5_000_000 / 500_000 / 6_250_000 / 25_000_000`**
    - `claude-opus-4-20250514`: `15_000_000 / 1_500_000 / 18_750_000 / 75_000_000`
    - `claude-sonnet-4-5-20250929` / `claude-sonnet-4-5` / `claude-sonnet-4-20250514`: `3_000_000 / 300_000 / 3_750_000 / 15_000_000`
    - `claude-haiku-4-5-20251001` / `claude-haiku-4-5`: `1_000_000 / 100_000 / 1_250_000 / 5_000_000`
  - Every other model, unresolved alias (`*-latest`, unpinned snapshots), or unofficial endpoint MUST reject pre-flight with `ProviderError::ModelUnpriced` (`MODEL_UNPRICED`)!
- **`Pricing::estimate_reservation(&self, zone1_tokens: u32, zone2_tokens: u32, max_output_tokens: u32) -> Result<i64>`**:
  - `total_input = zone1_tokens.saturating_add(zone2_tokens)` (includes message framing overhead from `CacheDiagnostics`!).
  - Rejects with `ContextLimitExceeded` if `max_supported_context_tokens.is_some_and(|lim| total_input > lim)`.
  - Selects worst-case tier: if `long_context_threshold.is_some_and(|t| total_input > t)` uses `long_context`, else `base`.
  - Prices `zone1_tokens` at `max(rates.input, rates.cache_write)` (so Claude 1.25x cache write is ALWAYS covered!), `zone2_tokens` at `rates.input` (0 cached assumption = worst-case!), and `max_output_tokens` at `rates.output`.
- **`Pricing::settle(&self, usage: &Usage) -> Result<i64>`**:
  - Validates via `usage.validate_and_normalize()?`, selects tier by `normalized.total_input`, computes `ceil_micro(uncached, r.input) + ceil_micro(cache_read, r.cache_read) + ceil_micro(cache_write, r.cache_write) + ceil_micro(output, r.output)`.
- **`provider_min_cache_tokens(provider_kind, model) -> u32`**: `claude` haiku → `2048`, `claude` sonnet/opus → `1024`, `vertex`/`gemini`/`openai` → `1024`, `fake` → `0`.

---

## 5. Structured 2-Zone Prompt Assembly, Cache Stability & Identical Preview (`S7-C`, `S11`, `S11-A`, `S11-B`)

Single shared pure assembly pipeline `assemble_generation(...)` executed **OUTSIDE** `StoryDbActor` by BOTH `generate_preview_prompt_v1` (read-only, 0 DB writes, 0 API calls) AND `GenerateTaskExecutor` Step 1:

1. **Unconditional Audience-First Filtering & Revalidated Virtual Current Input (including Resumed Tasks!)**:
   - Call `validate(spec)` on **ALL THREE** entry points: `admit()`, `generate_preview_prompt_v1()`, AND `GenerateTaskExecutor::run()` IMMEDIATELY after deserializing `task.spec_json` (BEFORE `ensure()` and BEFORE `prepare()`, preventing legacy/interrupted resumed tasks from bypassing audience checks!).
   - Whenever `spec.user_message_body.is_some()`, `validate(spec)` MUST REQUIRE `spec.speaker_ids.iter().all(|s| spec.audience_ids.contains(s))` (reject with `VALIDATION_ERROR` otherwise), guaranteeing the virtual current user input is audience-eligible for every speaker!
   - Load visible timeline via `LINE + WINS` with `viewers = spec.speaker_ids.as_slice()` **ALWAYS** (for BOTH single-speaker AND multi-speaker — NEVER pass `viewers = &[]`!).
   - Exclude `uid == format!("user:{}", spec.request_id)` if already persisted in `timeline.events` (live execution), and attach `spec.user_message_body` identically as the virtual current user input for BOTH preview and live send!
   - ALL downstream steps (keyword lorebook matching, depth calculation, Zone 1 / Zone 2 splitting, `RegexProcessor::apply_prompt`) operate **EXCLUSIVELY** on audience-filtered visible events — private events excluding a speaker (even in single-speaker chat!) can NEVER trigger keyword lorebooks or leak into prompts!
2. **Strict Character Card Allowlist (ZERO raw `card_json` dump!)**:
   - Format speaker & persona cards using an explicit allowlist extractor (`description`, `personality`, `scenario`, `mes_example`, `system_prompt`, `post_history_instructions` — fallback safe keys `summary`/`bio` for legacy minimal JSON).
   - Explicitly **EXCLUDE** `extensions`, `regex_scripts`, `character_book` (inactive lore!), `alternate_greetings`, `creator_notes`, `tags`, and unknown metadata!
3. **Effective Library Resolution & Complete Content Fingerprinting**:
   - **Preset**: bound `story_library_links.preset_id` (only if `deleted_at IS NULL && kind == 'preset'` AND valid scope for `story_id`), else built-in default preset (`fallback_preset_used = true`). Preserve exact user `prompt_order`.
   - **Lorebooks**: bound `story_lorebooks` (`deleted_at IS NULL && enabled = 1`, ordered by `sort_order, lorebook_id`, rejecting cross-story items) + auto-loaded character-scoped lorebooks (`kind = 'lorebook' AND scope = 'character' AND scope_id IN speaker_ids AND deleted_at IS NULL AND enabled = 1`, sorted deterministically by `(sort_order, order_key, id)`).
   - **Regex scripts**: active `kind = 'regex' AND enabled = 1 AND deleted_at IS NULL` across scopes (`global`, `character` with `scope_id IN speaker_ids`, `story` with `scope_id == story_id`), sorted deterministically by `(scope_rank, sort_order, order_key, id)`. Freeze `Stored`/`AiOutput` rules inside `Prepared` for Step 3 linting!
   - **Canonical `library_fingerprint`**: `sha256` over canonical JSON of the **complete effective content** `(effective_preset, effective_lorebooks [both bound + character-scoped], effective_regex_scripts)` — NEVER relying on millisecond `updated_at`!
   - **Complete branch-local `memory_fingerprint`**: `sha256` over canonical JSON of **EVERY visible prompt-bearing memory layer** in `MemorySnapshot` (`short_term_notes`, `world_facts`, `beliefs`, `shared_beliefs`, `character_memories`, `episodes`, `arc_blocks`, `arcs`), explicitly **EXCLUDING ONLY** the global `MemorySnapshot.revision` metadata — catching mutations to every single layer including `character_memories` and `episodes` while remaining immune to unrelated writes in other stories!
4. **Epoch-Frozen Structured Zone 1, Identical Prospective Rollover & Cutoff-Anchored Depth (ZERO Zone 2 coupling!)**:
   - `PromptZones` keeps structured fields: `fixed_system: String`, `zone1_history: Vec<Message>`, `dynamic_context: String`, `zone2_messages: Vec<Message>`.
   - **Shared prospective rollover helper (`compute_effective_epoch_and_cutoff`) with deterministic no-candidate fallback**:
     - Let `after_cutoff` = `visible_events` with `seq > current_cutoff_seq` (ordered ascending by `seq`).
     - If `after_cutoff.len() <= 20`: return `(current_epoch, current_cutoff_seq, false)`.
     - If `after_cutoff.len() > 20`: inspect `candidates = &after_cutoff[..after_cutoff.len() - 10]` (leaving at least 10 recent turns in Zone 2) and pick the **latest `assistant` event** (`candidates.iter().rev().find(|e| e.kind == "assistant")`):
       - If found (`Some(e)`): return `(current_epoch + 1, e.seq, true)`.
       - **No-candidate fallback**: if `candidates` contains NO `assistant` event (e.g., assistant-free or heavily uneven history), preserve `(current_epoch, current_cutoff_seq, false)` (no rollover, no epoch bump)!
     - BOTH `generate_preview_prompt_v1` (in-memory only, 0 DB writes!) AND `GenerateTaskExecutor` (persists `(effective_epoch, effective_cutoff_seq)` atomically when `rolled_over == true`!) call this **EXACT SAME helper** — guaranteeing Preview == Send across normal, uneven, and assistant-free 21+ turn timelines!
   - **Incremental bounded macro expansion for ALL prompt-bearing templates**:
     - Expand `{{char}}` / `{{user}}` on EVERY prompt-bearing template (preset static blocks, preset `in_chat` / `post_history_instructions`, allowlisted character card fields, and lorebook entries) strictly using `expand_macros_bounded` with `MAX_TEMPLATE_BLOCK_BYTES = 256 * 1024` per block AND `MAX_TOTAL_EXPANDED_TEMPLATE_BYTES = 2 * 1024 * 1024` cumulative across all blocks BEFORE allocation! Any overflow aborts immediately with `CONTEXT_LIMIT_EXCEEDED` (**0 budget reserved, 0 API calls**)!
   - **Zone 1 Part A (`fixed_system`)**: preset static system blocks (before chat-history marker, bounded macros expanded) + allowlisted speaker/persona cards (bounded macros expanded) + **constant** lorebook entries (`constant == true && enabled == true`, bounded macros expanded & sanitized via `RegexProcessor::apply_world_info`, deterministic order).
   - **Zone 1 Part B (`zone1_history`)**:
     - Select confirmed visible turns with `seq <= effective_cutoff_seq` up to the last `assistant` turn `<= effective_cutoff_seq` (guaranteeing `zone1_history` is either empty OR ends on `assistant` so Zone 2 `user` NEVER merges across the Zone 1/Zone 2 cache boundary!).
     - Size `zone1_history` strictly against a **static Zone 1 cap** derived ONLY from `(max_context_tokens, max_output_tokens, tokens(fixed_system))` (e.g., `60%` of `available - fixed_system`) — **100% independent of Zone 2 keyword lorebooks, memory, clock, or recent turns!**
     - **Cutoff-anchored depth for Zone 1 regex**: evaluate `min_depth`/`max_depth` on `RegexTarget::Prompt` rules for Zone 1 turns strictly relative to the **frozen Zone 1 tail at `effective_cutoff_seq`** (`zone1_depth = (zone1_len - 1) - i`), NEVER relative to the growing Zone 2 tip! Thus adding new Zone 2 turns within the same epoch NEVER alters depth-sensitive regex output in Zone 1!
     - Format each Zone 1 turn with fixed absolute UTC date `[YYYY-MM-DD]` ONLY (NEVER relative deltas!).
   - **Canonical provider-visible `prefix_hash`**: `sha256` over canonical `(provider_kind, fixed_system, zone1_history)` matching the exact Zone 1 bytes sent on the wire!
5. **Zone 2 (Dynamic Suffix — strictly after Zone 1 breakpoint)**:
   - Current `StoryClock` date/time & relative delta.
   - Filtered 3-layer memory (server-side `group_secret_filter`).
   - Triggered **keyword** lorebook entries (`constant == false && enabled == true`, matched case-insensitively ONLY against audience-filtered recent turns + virtual current user input, respecting `selective`/`secondary_keys`, sanitized via `RegexProcessor::apply_world_info`).
   - Preset `in_chat` depth blocks and `post_history_instructions`.
   - Recent turns (`seq > zone1_history_end_seq`, sanitized via `RegexTarget::Prompt`) + virtual current user input (sanitized via `RegexTarget::Prompt`).
6. **Expanded Mandatory Budget Check (`S7-C`)**:
   - Count tokens AFTER all macro, preset, constant-lore, keyword-lore, and regex expansions!
   - Mandatory floor = `fixed_system + zone1_history + dynamic_header + pinned_memory + triggered_keyword_lore + preset_mandatory_blocks + current_user_input + framing`.
   - Run `plan_four_buckets(...)` with these exact post-expansion counts; if mandatory content exceeds `available` (or `pricing.max_supported_context_tokens`), reject immediately with `CONTEXT_LIMIT_EXCEEDED` (**0 budget reserved, 0 API calls**)!
7. **Conflict Precedence in `GenerationSnapshot::conflict(tx)`**:
   - Evaluate strictly in order:
     1. `"story_deleted"`
     2. `"library_changed"` (`current_library_fingerprint != self.library_fingerprint` — checked BEFORE generic `"cache_epoch_changed"`!)
     3. `"cache_epoch_changed"`
     4. `"clock_changed"`
     5. `"channel_advanced"`
     6. `"speaker_other_channel_advanced"`
     7. `"memory_changed"` (branch-local `memory_fingerprint`, excluding global `revision`!)

---

## 6. Frozen Phase 3 IPC v1 Wire Contract (`src-tauri/src/ipc/phase3_contract.rs`)

All 10 Phase 0 + 22 Phase 1 + 5 Phase 2 commands remain **100% UNCHANGED**. All 64-bit ints cross IPC as decimal strings; all structs `#[serde(rename_all = "camelCase")]`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LibraryKindV1 {
    Preset,
    Lorebook,
    Regex,
    QuickReply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LibraryScopeV1 {
    Global,
    Character,
    Story,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItemV1 {
    pub id: String,
    pub kind: LibraryKindV1,
    pub name: String,
    pub scope: LibraryScopeV1,
    pub scope_id: Option<String>,
    pub enabled: bool,
    pub sort_order: i32,
    pub data_json: String,
    pub raw_json: String,
    pub created_at_ms: String,
    pub updated_at_ms: String,
    pub deleted_at_ms: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpsertLibraryItemInputV1 {
    pub id: Option<String>,
    pub kind: LibraryKindV1,
    pub name: String,
    pub scope: LibraryScopeV1,
    pub scope_id: Option<String>,
    pub enabled: bool,
    pub sort_order: i32,
    pub data_json: String,
    pub raw_json: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDeleteResultV1 {
    pub id: String,
    pub deleted_at_ms: String,
    pub permanent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernImportInputV1 {
    pub file_name: String,
    /// Base64-encoded PNG or JSON bytes (max 22 MiB Base64 / 16 MiB decoded).
    pub payload_base64: String,
    pub scope: Option<LibraryScopeV1>,
    pub scope_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TavernDetectedKindV1 {
    Character,
    Preset,
    Lorebook,
    Regex,
    QuickReply,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TavernImportResultV1 {
    pub detected_kind: TavernDetectedKindV1,
    pub created_person: Option<PersonRecordV1>,
    pub created_items: Vec<LibraryItemV1>,
    pub alternate_greeting_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BindStoryLibraryInputV1 {
    pub story_id: String,
    pub preset_id: Option<String>,
    pub lorebook_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryLibraryBindingV1 {
    pub story_id: String,
    pub preset_id: Option<String>,
    pub lorebook_ids: Vec<String>,
    pub fallback_preset_used: bool,
    pub cache_epoch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateStoryWithGreetingInputV1 {
    pub story: CreateStoryInputV1,
    pub character_id: String,
    pub audience_ids: Vec<String>,
    pub greeting_body: String,
    pub alternate_greetings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexPreviewInputV1 {
    pub story_id: Option<String>,
    pub character_name: String,
    pub user_name: String,
    pub placement: String, // "user_input" | "ai_output" | "world_info" | "prompt"
    pub target: String,    // "prompt" | "stored"
    pub sample_text: String,
    pub apply_response_lint: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RegexPreviewResultV1 {
    pub output_text: String,
    pub applied_rule_count: u32,
    pub skipped_rule_count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptPreviewV1 {
    pub story_id: String,
    pub provider_kind: ProviderKindV1,
    pub resolved_model: String,
    pub cache_epoch: String,
    pub prefix_hash: String,
    pub zone1_system: String,
    pub zone1_history_count: u32,
    pub zone2_dynamic_summary: String,
    pub triggered_constant_lore_count: u32,
    pub triggered_keyword_lore_count: u32,
    pub fallback_preset_used: bool,
    pub min_cache_tokens: u32,
    pub plan: ContextPlanResultV1,
    pub estimated_microusd: String,
}
```

### Commands (10 new `*_v1` commands)
1. `tavern_import_v1(input: TavernImportInputV1) -> Result<TavernImportResultV1, IpcErrorV1>`
2. `library_list_v1(kind: Option<LibraryKindV1>, include_deleted: bool) -> Result<Vec<LibraryItemV1>, IpcErrorV1>`
3. `library_upsert_v1(input: UpsertLibraryItemInputV1) -> Result<LibraryItemV1, IpcErrorV1>`
4. `library_soft_delete_v1(id: String) -> Result<LibraryDeleteResultV1, IpcErrorV1>`
5. `story_bind_library_v1(input: BindStoryLibraryInputV1) -> Result<StoryLibraryBindingV1, IpcErrorV1>`
6. `story_get_library_binding_v1(story_id: String) -> Result<StoryLibraryBindingV1, IpcErrorV1>`
7. `story_create_with_greeting_v1(input: CreateStoryWithGreetingInputV1) -> Result<StoryTimelineV1, IpcErrorV1>`
8. `story_select_swipe_v1(story_id: String, seq: String, swipe_index: u32) -> Result<EventRecordV1, IpcErrorV1>`
9. `library_preview_regex_v1(input: RegexPreviewInputV1) -> Result<RegexPreviewResultV1, IpcErrorV1>`
10. `generate_preview_prompt_v1(input: StartGenerateInputV1) -> Result<PromptPreviewV1, IpcErrorV1>`

### New Error Codes (`IpcErrorV1.code`)
- `TAVERN_PARSE_ERROR` (`retryable: false`)
- `LIBRARY_ITEM_NOT_FOUND` (`retryable: false`)
- `SWIPE_NOT_FOUND` (`retryable: false`)

---

## 7. Mandatory Phase 3 Verification Tests (P0 Gate)

Backend (`cargo test --workspace` + `--features phase0-fault-inject` + `clippy -D warnings`):
1. **`crates/tavern` Parser, PNG Security, ReDoS & Streaming Lint Tests**:
   - Parses V2/V3 uncompressed PNG (`chara`/`ccv3`) & JSON cards (embedded lorebook + regex + alternate greetings), presets (`prompt_order`, `temp_openai`, `openai_max_tokens`, `in_chat`), lorebooks (object & array), regex scripts, quick replies.
   - Rejects >22 MiB Base64 BEFORE decoding, >16 MiB decoded payload, >4 MiB cumulative card JSON, bad PNG CRC-32, truncated chunks, `zTXt`, and compressed `iTXt` (`compression_flag == 1`) with 0 panics.
   - **Regex DoS bounds**: genuine backtracking pattern `^(a+)+\1$` on `"a".repeat(26) + "b"` hits `backtrack_limit` cleanly (`skipped_rule_count == 1`); replacement amplification cap (`MAX_OUTPUT_BYTES`), `MAX_MATCHES_PER_RULE`, incremental macro expansion overflow with huge character/user names (rejecting before large allocation!), and zero-length match (`^`) termination all verified!
   - **`StreamingThinkFilter` & `lint_assistant_response`**: strips `<think>...</think>` split across arbitrary chunks (`"<th"` + `"ink>secret</thi"` + `"nk>Hello"`) and unclosed trailing `<think>...` BEFORE progress emission; normalizes newlines and applies frozen `RegexTarget::Stored` without touching `RegexTarget::Prompt`.
2. **Multi-Provider Adapters, Credential Guard & Unified Pricing Tests (`crates/provider-core`)**:
   - **Credential exfil guard**: `list_profiles` / `upsert_profile` use metadata-only `secret_bound_target` checks (ZERO unverified `SecretStore::get()` reads!); `upsert_profile` rejects changing `provider_kind` or `base_url` while `secret_bound_target.is_some()`, rotates `secret_ref` when `secret_bound_target.is_none()`; rejects setting secrets on loopback profiles; never sends `Authorization` to loopback; rejects legacy profiles with `secret_bound_target IS NULL` or mismatched target until explicitly reauthorized via `provider_set_secret_v1`; binds Vertex wrapper-resolved `effective_location` into `secret_bound_target` so Preview and Send price & target the exact same Vertex location!
   - **`OpenAiCompatAdapter`**: validates URLs + DNS-resolved IPv4/IPv6/IPv4-mapped private/loopback/link-local/CGNAT/metadata blocking + `.no_proxy()` + no-redirect + `.retry(never())`; verifies `max_completion_tokens` for `gpt-5*`/`o3*`, `reasoning_content` stripping, bounded `list_models`/SSE frame/total byte caps, `0` microusd ONLY for verified loopback / OpenRouter exact single `:free` (rejecting `:online:free` and `:free:online` with `MODEL_UNPRICED`!) / allowlisted NVIDIA NIM, official `api.openai.com` rates ONLY on `api.openai.com`, and `MODEL_UNPRICED` on unofficial endpoints & unknown models!
   - **`GeminiAiStudioAdapter`, `ClaudeAdapter` & `VertexGeminiAdapter`**: reject non-empty production `base_url`, never leak keys in URLs/logs, stream UTF-8 Korean SSE, verify HTTP `429` produces `BillingCertainty::Uncertain` / `unresolved` with ZERO retries across ALL adapters (updating Phase 2 `vertex_tests.rs:138-155`), verify Claude `system` + Zone 1 history `cache_control` breakpoint with ZERO cross-zone role merging, verify exact tier pricing (`gemini-2.5-pro >200K` = `$2.50/$0.25/$15`, `claude-opus-4-5` = `$5/$0.50/$6.25/$25`), `input_excludes_cache = true`, Claude `1.25x` Zone 1 reservation, `InvalidUsage` checked-arithmetic overflow (`u32::MAX`) fail-closed (never releases potentially billed reservation!).
3. **CoW Swipes, Story-Scoped Fork Isolation, 2-Zone Stability, Privacy & Migrations**:
   - **Swipe CoW on nested forks (`A -> B -> C`)**: `story_select_swipe_v1` (including switch & switch-back preserving original swipe body), ordinary `EditBody` synchronizing active swipe, `SoftDelete`, `Purge` erasing branch-local swipes while preserving snapshotted children's swipes, and rollback integrity!
   - **Story-scoped library fork isolation & ordering (`S10-A`)**: `story_fork_v1` clones & remaps story-scoped presets, lorebooks, regex scripts, and quick replies while preserving immutable `order_key` (verifying tied `sort_order` order-dependent regex scripts execute in identical order on child!); editing/deleting parent's story-scoped items never affects child; cross-story binding rejected with `VALIDATION_ERROR`.
   - **Canonical mutation detection**: mid-flight library mutation (including auto-loaded character lorebook or same-millisecond edit) triggers `"library_changed"` (NOT generic `"cache_epoch_changed"`); mid-flight mutation to `character_memories` or `episodes` triggers `"memory_changed"`; unrelated writes on another story do NOT falsely trigger `"memory_changed"`!
   - **S11-A, S11-B & Depth-Sensitive Regex Stability**: Advancing `StoryClock` across day boundary, triggering large vs empty Zone 2 keyword lorebooks, AND consecutive sends with depth-sensitive (`min_depth`/`max_depth`) `Prompt` regex rules ALL keep Zone 1 `prefix_hash` & structured `zone1_history` **byte-identical** within the same epoch!
   - **S7-C post-expansion & bounded preset macros**: Mandatory expanded preset/constant-lore/keyword-lore/regex exceeding `available` (or Claude 200K cap), OR repeated preset macros with huge character/user names exceeding incremental `MAX_TEMPLATE_BLOCK_BYTES` / `MAX_TOTAL_EXPANDED_TEMPLATE_BYTES`, fail pre-flight with `CONTEXT_LIMIT_EXCEEDED` (**0 budget reserved, 0 API calls**, zero unbounded allocation)!
   - **Preview == Send (including 21-turn normal, uneven & assistant-free rollover), Resumed Task Revalidation & Single-/Multi-Speaker Privacy**: `generate_preview_prompt_v1` produces identical `prefix_hash`, `cache_epoch`, `plan`, and `estimated_microusd` to `GenerateTaskExecutor` on the same snapshot (0 DB writes) across normal, uneven, and assistant-free 21+ turn timelines; persisted resumed tasks in `tasks.db` with invalid/non-audience `spec_json` are rejected on resume BEFORE `ensure()` or prompt assembly; allowlisted character card excludes `extensions`/`regex_scripts`/`character_book`; a keyword present ONLY in a private event excluding a speaker NEVER triggers a keyword lorebook entry (tested for BOTH single-speaker and multi-speaker!), and virtual input excluding a speaker is rejected with `VALIDATION_ERROR`!
   - **Migrations**: Standalone `v3 -> v4` (`story-pre-v4-*`), `v4 -> v5` (`story-pre-v5-*`), and direct `v3 -> v5` (`story-pre-v5-*`) ALL create `VACUUM INTO` backups and pass `PRAGMA foreign_key_check`; existing standalone `story-core`/`memory-core` v1–v2 tests pass unchanged!
   - All Phase 0+1+2 tests + `committed_bindings_match_exported_contract` (0-diff) + `phase3-v1.fixtures.json` strict deserialization test PASS!

Lightweight Test Frontend (`src/**` — Gemini Helium):
- Add `Library & Import` tab + prompt preview & greeting swipe controls in `GenerateTab` backed by frozen `bindings.ts` + Phase 3 fixture mock + Vitest tests (`pnpm check`, `pnpm test:run`, `pnpm build`, `bindings.ts` 0-diff).
