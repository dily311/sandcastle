# Sandcastle v3 — Canonical Phase 0 Contract & Parallel Execution Spec (Approved)

> **Approval**: `PASS / APPROVED` by GPT Astra 6.3 (`gpt-6.3-astra`, 0 P0 blockers remaining, 2026-12-20).
> **Language**: English canonical reference for agent-to-agent execution (Antigravity Lead + GPT Astra 6.3 Partner). Korean master plan: `plans/archive/v3-plan.md`.
> **Baselines**: v1 `main` = `33e16141` (`v1-main`), current `v3` = `c8fd1dd8` (`v1-v3-branchpoint`), `v2-core` = `bb21669b` (+ uncommitted working tree). v2 force-close root cause remains **unconfirmed**.

---

## 1. Branching, Ownership & Parallel Workflow

- **Integration branch**: `v3` (`refs/heads/v3`).
- **Parallel branches**: `v3-be/<slice>` (Backend) and `v3-fe/<slice>` (Frontend). Never `v3/...` (ref namespace collision on Git `files` backend).
- **Ownership**:
  - `plans/contracts/**`, `src/lib/bindings.ts`, `scripts/soak/**`: **Orchestrator (Antigravity)** only. `bindings.ts` generated strictly via `cargo run --bin export-bindings` (0-diff enforced).
  - `crates/**`, `src-tauri/**`: **Backend Track — GPT Astra 6.3** (primary Rust backend implementer & P0 reviewer).
  - `src/**` (except `src/lib/bindings.ts`), `e2e/**`: **Lightweight Test Frontend Track — Antigravity / Gemini Helium** (kept minimal for contract/behavior verification only; production UI will be built externally).
- **Collaboration Rule**: Antigravity leads/orchestrates & integrates; GPT Astra 6.3 implements backend slices and performs P0 reviews (**PASS if 0 P0s**) strictly in English.

---

## 2. Phase 0 Execution Order

| Step | Mode | Branch | Deliverable | Gate |
|---|---|---|---|---|
| **0A** | Serial | `v3` | Freeze contract (`plans/archive/v3-plan.md`, `plans/archive/v3-task-contract.md`), tag v1 baselines, define numeric soak thresholds & external oracle spec. | Astra PASS (Done) |
| **0B** | Serial | `v3` | Clean `v3` to `["crates/task-core", "src-tauri"]` (`com.dilly311.sandcastle.v3`), release `panic = "unwind"`, `debug = 1`, `strip = false`, `#![deny(clippy::unwrap_used, clippy::expect_used)]`, earliest panic hook, OS exclusive DB lock, `session.json`, WebView2 `ProcessFailed`/`BrowserProcessExited` adapter, Android lifecycle + `ApplicationExitInfo` + `onRenderProcessGone` spike, non-panicking `setup()`, universal resource-driven shutdown guard. | Win + Android dev & packaged builds succeed |
| **0C** | Serial | `v3` | Empty-shell packaged smoke tests (startup/close, close during `Starting`, renderer-kill telemetry, JS heartbeat/mount). Empty-shell failure blocks engine work. | 0 unexplained exits |
| **0D** | Serial | `v3` | Implement `*_v1` DTOs, stub Tauri commands, `export-bindings`; commit `src/lib/bindings.ts` + `plans/contracts/phase0-v1.fixtures.json`. | `export-bindings` 0-diff, `cargo check`, `pnpm check` |
| **1** | Parallel (with 3) | `v3-be/task-core` | Pure-Rust `crates/task-core`: private `state.rs`, `0001_tasks.sql`, supervised `DbActor`, fenced CAS `repo`, `TaskManager`, commit-first cancel, dual-level panic supervision, fake scripted executors, invariant checker, child-process crash fixture. | `cargo test -p task-core` (11 P0 + 10 P1) + `clippy` 0 warnings |
| **3** | Parallel (with 1) | `v3-fe/task-harness` | Minimal Svelte 5 Diagnostic Harness UI + `taskStore.svelte.ts` (snapshot + 2s `task_revision_v1` reconciliation + attempt-matched progress) + JS error/heartbeat bridge against committed `bindings.ts` + golden mock. | `pnpm check`, `pnpm test:run` |
| **2** | Serial Integration | `v3` | Merge `v3-be/task-core` & `v3-fe/task-harness`, replace command stubs with real engine, disable mocks, wire degraded startup + universal shutdown + Android process-scoped manager. | `export-bindings` 0-diff, Rust IPC integration tests, `pnpm tauri dev` smoke |
| **4** | Qualification | `v3` | External oracle soak (`scripts/soak/`), packaged Windows & Android runs (fault injection feature-gated to test build only), evidence report `plans/archive/v3-phase0-report.md`. | Win: 100x restart, 20x hard-kill, 30m soak, renderer kill, release panic containment; Android: same + bg/fg, Activity recreation vs process death. 0 unexpected exits, 0 invariant violations, 0 auto-resends. Unrun platform = `UNVERIFIED`. |

---

## 3. Core Invariants & Schema (`crates/task-core`)

- **PRAGMAs (verified & logged at startup)**: `journal_mode = WAL`, `synchronous = FULL`, `foreign_keys = ON`, `busy_timeout = 500`.
- **Lifecycle states (6, module-private)**: `Pending`, `Running`, `Completed`, `Failed`, `Cancelled`, `Interrupted`.
  - Allowed: `Pending -> Running|Cancelled|Interrupted`, `Running -> Completed|Failed|Cancelled|Interrupted`, `Failed|Interrupted -> Pending|Cancelled`. Terminal: `Completed`, `Cancelled`. No `Paused`, no auto-retry, no startup auto-resume.
- **Dispatch certainty (`DispatchState`)**: `NotDispatched -> MayHaveDispatched -> Confirmed`.
  - Write-ahead rule: `ctx.authorize_dispatch().await?` MUST commit `MayHaveDispatched` before any external side effect.
  - Derived predicate `has_unresolved_effect(attempts)`: true if ANY attempt has `MayHaveDispatched`; never erased by cancel/fail/dismiss/subsequent attempts. `task_resume_v1` requires `acknowledgeRisk == true` when true.
- **Tables (`0001_tasks.sql`)**:
  - `meta(id INTEGER PRIMARY KEY CHECK (id = 1), database_id TEXT NOT NULL, revision INTEGER NOT NULL, schema_version INTEGER NOT NULL)`
  - `tasks(id TEXT PRIMARY KEY, request_id TEXT UNIQUE NOT NULL, task_type TEXT NOT NULL, scope_key TEXT NOT NULL, spec_version INTEGER NOT NULL, spec_json TEXT NOT NULL, input_fingerprint TEXT NOT NULL, status TEXT NOT NULL, version INTEGER NOT NULL, active_attempt_id TEXT, result_json TEXT, error_json TEXT, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL)`
  - `task_attempts(id TEXT PRIMARY KEY, task_id TEXT NOT NULL REFERENCES tasks(id), attempt_no INTEGER NOT NULL, status TEXT NOT NULL, dispatch_state TEXT NOT NULL, checkpoint_seq INTEGER NOT NULL DEFAULT 0, checkpoint_json TEXT, started_at INTEGER NOT NULL, finished_at INTEGER, error_json TEXT, UNIQUE(task_id, attempt_no))`
  - `CREATE UNIQUE INDEX one_running_attempt ON task_attempts(task_id) WHERE status = 'running';`
  - `task_diag_events`: bounded diagnostic table (not replay-authoritative).
- **Versioning & Attempt Fencing**:
  - `tasks.version` increments ONLY on lifecycle transitions.
  - Attempt-scoped writes (`authorize_dispatch`, `checkpoint`) fence on `(tasks.id, status='running', active_attempt_id, tasks.version)` + `task_attempts.status='running'`, incrementing `meta.revision` (+ `checkpoint_seq`) without changing `tasks.version`.
  - Lifecycle transitions increment BOTH `tasks.version` and `meta.revision` in one `BEGIN IMMEDIATE` tx. Zero rows affected → `StaleAttemptWrite`, no notification emitted.
- **Commit-First Cancellation**: `DbActor::cancel(task_id, expected_version)` commits `Pending|Running -> Cancelled` (preserving `dispatch_state`) BEFORE signalling worker `CancellationToken` (250ms grace → `JoinHandle::abort()`). Concurrency permit stays held until `JoinHandle` terminates (leaked worker → permit not returned, `leaked_workers++`, `Degraded`).
- **Universal Resource-Driven Shutdown**: Synchronous `prevent_close()`/`prevent_exit()` → `Draining` from ANY non-closed state (`Starting | Ready | InitializationFailed | Degraded`) under single absolute deadline (`4000ms`): fence late init → drain live workers/tasks → drain & close any live `DbActor` → write `clean_exit: true` ONLY on full drain + DB closure → release OS instance lock ONLY after confirmed DB closure (retain until process exit on timeout) → `ExitAuthorized` → `app.exit(0)`.

---

## 4. Phase 0 Typed IPC Surface (`v1`, 64-bit ints as decimal strings)

- `health_v1() -> HealthSnapshotV1`
- `task_submit_v1(requestId, spec) -> TaskSubmitResultV1` (`task`, `deduplicated`)
- `task_cancel_v1(taskId, expectedVersion) -> CancelOutcomeV1` (`Cancelled | AlreadyTerminal | AlreadyInterrupted | VersionConflict | NotFound`)
- `task_resume_v1(taskId, expectedVersion, acknowledgeRisk) -> TaskRecordV1`
- `task_dismiss_v1(taskId, expectedVersion) -> TaskRecordV1`
- `task_snapshot_v1() -> TaskSnapshotV1` (`schemaVersion: 1`, `databaseId`, `sessionId`, `revision`, `tasks`, `activeProgress`)
- `task_revision_v1() -> RevisionSnapshotV1` (`databaseId`, `revision`)
- `diag_tail_v1(limit) -> DiagTailV1`
- `diag_report_frontend_error_v1(entry) -> void`
- `diag_heartbeat_v1() -> void`

---

## 5. Mandatory Phase 0 Tests (11 P0 + 10 P1)

- **P0**: (1) Stale attempt completes after resume fenced out; (2) Checkpoint-vs-cancel race yields single winner, 0 orphaned `Running`; (3) Second process against same DB blocked before recovery/sentinel; (4) Kill after dispatch auth before send preserves `MayHaveDispatched`; (5) Kill after external effect before commit never auto-replays; (6) Kill after commit before IPC response returns committed task on `request_id` replay; (7) Saturated DB mailbox during shutdown exits within deadline with truthful sentinel; (8) DB init failure keeps diagnostic shell usable & closable; (9) Desktop close during `Starting`, `InitializationFailed`, `Degraded` (dead actor), and leaked-worker→`Degraded` (live actor) drains live actor before lock release (or retains lock on timeout) and fences late init; (10) Hard-kill (`Pending` and `Running`) → restart → explicit resume reconstructs identical `spec_version`/`spec_json`; (11) Packaged release worker panic contained & subsequent task succeeds.
- **P1**: Lost final event repaired via periodic `task_revision_v1`; `DbActor` death → `Degraded` without hang; disk full/write failure during finalization → no false completion; crash during recovery tx → idempotent next recovery; Android Activity recreation → no duplicate manager/recovery; renderer death while host survives classified; repeated close requests during drain → single shutdown; corrupt/missing/truncated sentinel → safe DB recovery; same `request_id` with different input → `TASK_IDEMPOTENCY_CONFLICT`; late progress after terminal commit ignored.

---

## 6. Pre-Run Numeric Soak Thresholds (Initial Defaults — Lock Before Step 4)

- Startup readiness timeout (backend `Ready` + frontend mount): `<= 10,000 ms` (Windows), `<= 15,000 ms` (Android).
- Graceful shutdown absolute deadline: `4,000 ms` (DB `busy_timeout = 500 ms`).
- Frontend heartbeat interval / stall threshold: `2,000 ms` / `10,000 ms`.
- Lost-event reconciliation latency ceiling: `<= 5,000 ms` (with 2s active revision poll).
- Post-warmup (after 5 min) 25-min soak drift ceiling: RSS growth `<= 25%` (or `<= 50 MiB`), Windows handle growth `<= 10%`, active workers / permits / subscriptions return to exact baseline at drain.
