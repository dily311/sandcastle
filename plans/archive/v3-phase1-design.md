# Sandcastle v3 — Phase 1 상세 설계서 (도메인·IPC 경계 확정 및 기반 구현)

> **기준선**: Phase 0 완료 커밋 `cfa2f856` (검증 바이너리 `1aa59bfd`, Windows + Android 16 실기기 자격 게이트 100% 통과)  
> **영문 정본 계약서 (에이전트 간 협업용)**: `plans/archive/v3-phase1-contract.md`  
> **상태**: 확정 (`PASS / APPROVED` · 2026-12-20, GPT 아스트라 6.3 8차 검토 / 잔여 P0 차단 결함 0건)

---

## 1. Phase 1 목표 및 범위

Phase 0에서 검증된 최소 셸과 `crates/task-core` 안정성 기반을 **단 한 줄도 회귀시키지 않고**, 제품 도메인 핵심 3개 크레이트의 **경계·불변식·스키마 v1·마이그레이션 안전망·버전 IPC v1 계약**을 확정하고 실제 동작하는 1단계 기반 코드까지 구현한다.

- **포함 범위**:
  1. **용어집(Glossary) 및 비순환 크레이트 DAG 확정**: `task-core`, `story-core`, `memory-core`, `provider-core`, `src-tauri` 책임 분리.
  2. **2-DB 단일 쓰기 액터 아키텍처**: `tasks.db`(`TaskDbActor`)와 `story.db`(`StoryDbActor`) 분리 + 단일 4,000ms 마감 통합 종료 드레인.
  3. **`story.db` 통합 스키마 v1 및 마이그레이션·백업·롤백 전략**: `VACUUM INTO` 자동 사전 백업, `PRAGMA foreign_keys = ON` + `foreign_key_check`, 구버전 바이너리의 신버전 DB 오픈 차단.
  4. **핵심 도메인 엔진 기반 구현**:
     - `crates/story-core`: `Person`, `Story`, 중첩 CoW 분기(`LINE`+`WINS`+`mutate_entry`), 단일 `StoryClock`, `Thread`/`ThreadEvent`/`ThreadPref`, 안전 삭제/휴지통/GC, FTS5(`event_fts_map`), `EventMutationHook`.
     - `crates/memory-core`: 3분할·3계층 스키마(`short_term_notes`+목격자, `episodes`/`world_facts`+목격자, `character_beliefs`/`character_memories`, `arcs`/`arc_blocks`+목격자, `memory_sources`/`memory_edges`), `lineage_id` 기반 CoW 격리, `EventMutationHook` 구현을 통한 단일 트랜잭션 연쇄 `stale` 무효화.
     - `crates/provider-core`: 공급자 카탈로그/프로필, OS 키링 경계(`SecretStore` 트레이트, SQLite/로그/IPC에 원문 비밀키 0저장), 정수 micro-USD `BudgetPolicy`/`BudgetLedger`(자동 유료 재시도 0회), 2-Zone `PromptZones`·`CacheDiagnostics`·비겹침 4칸 예산 계산기(`plan_four_buckets`, S7-C 한도 초과 0호출 차단), `ProviderAdapter` 트레이트 + 결정론적 `FakeProviderAdapter`.
  5. **v1/v2 함정 회피 ADR 8건** 기록.
  6. **동결된 Phase 1 IPC v1 계약(`story_*_v1`, `provider_*_v1`, `memory_*_v1`) + `src/lib/bindings.ts` 0-diff + 골든 픽스처 + 테스트용 경량 프론트 하네스(Gemini Helium)**.
- **제외 범위 (후속 단계)**:
  - 실제 HTTP 공급자 어댑터(OpenAI/Claude/Gemini/Vertex) 스트리밍 호출 → **Phase 2/3**
  - SillyTavern 카드/프리셋/로어북/정규식 파서(`crates/tavern`) → **Phase 3**
  - AI 기반 1회 통합 기억 추출기·Tier 2/3 압축기 → **Phase 4**
  - 예약 연락 배달(`scheduled_events`)·일과·선톡·바쁨 깨우기 → **Phase 5**
  - Google Drive E2EE 동기화 → **Phase 6**
  - 실제품 UI (외부 제작 예정; 이 저장소는 계약 검증용 경량 테스트 하네스만 유지)

---

## 2. 용어집 (Glossary)

| 용어 | 정식 의미 |
|---|---|
| **Story (이야기 / 분기)** | 통합 사건 로그의 계보 노드. 루트 이야기(`parent_id = NULL`) 또는 부모의 특정 `fork_seq`에서 갈라진 CoW 분기(`parent_id != NULL`). |
| **Event (사건)** | 이야기 내 불변 순번 `seq`를 갖는 원자 기록. `channel`(`scene`, `dm:<id>`, `group:<id>`, `call:<id>`, `feed`)과 목격자(`event_audience`)를 가진다. |
| **Lineage (`LINE` / `WINS`)** | 특정 분기에서 조상까지 거슬러 올라가는 계보(`depth = 0, 1, ...`)와 `min(upto_seq, fork_seq)` 경계. 논리 키별 최소 `depth` 소유 행이 최종 승자(`WINS`). |
| **Shadow Row (섀도우 행)** | 분기에서 상속 행을 수정·삭제·무효화할 때 조상 행을 건드리지 않고 현재 분기에 기록하는 덮어쓰기 행. 변이 직전 직계 자식 분기에는 수정 전 스냅샷을 선기록한다. |
| **Story Clock** | 분기마다 독립된 이야기 내부 시계(`clock_at`, `clock_driver: realtime|narrative|manual`, `clock_paused`, `clock_cap_hours`). 단일 함수 `effective_clock()`으로만 계산. |
| **Person (사람)** | `character`, `cast`, `persona`를 하나의 테이블로 통합한 정체성 객체. 화면 역할만 구분한다. |
| **Thread (스레드)** | 이야기 안의 채널 표면(`skin: chat|phone|letter|notice`). 생성/초대/나가기/이름변경/삭제는 `thread_events`로 분기 격리한다. |
| **3-Layer Memory** | ① 단기기억(`short_term_notes`+목격자) ② 월드 트래커(`episodes`, `world_facts`+목격자) ③ 캐릭터 트래커(`character_beliefs`, `character_memories`) + 상위 계층(`arcs`, `arc_blocks`). |
| **Cache Epoch & 2-Zone** | Zone 1(불변 캐시 프리픽스, 고정 절대 날짜)과 Zone 2(동적 서픽스, 상대 시각). `cache_epoch`는 편집·삭제·목격자 변경·압축 롤 시에만 증가한다. |
| **SecretRef** | OS 키링(또는 보안 저장소)에 저장된 비밀키를 가리키는 불투명 참조 문자열(`provider:<profile_id>`). 원문 키는 DB·로그·IPC 응답에 절대 나타나지 않는다. |
| **Micro-USD (`microusd`)** | 금액 정밀도 손실을 막기 위한 정수 단위(`1 USD = 1,000,000 microusd`). IPC에서는 10진 문자열로 전달. |

---

## 3. 크레이트 경계 및 비순환 의존성 DAG

```mermaid
flowchart TD
    Tauri["src-tauri (Composition Root, IPC v1, Lifecycle, OS Keyring)"]
    Task["crates/task-core (tasks.db, TaskDbActor, Workers)"]
    Story["crates/story-core (story.db, StoryDbActor, CoW, Clock, FTS5, EventMutationHook)"]
    Mem["crates/memory-core (3-Layer Memory, Witness/CoW, MemoryMutationHook)"]
    Prov["crates/provider-core (Catalog, SecretStore trait, BudgetLedger, 2-Zone, 4-Bucket, FakeAdapter)"]

    Tauri --> Task
    Tauri --> Story
    Tauri --> Mem
    Tauri --> Prov
    Mem --> Story
```

- **순환 의존성 0건**:
  - `task-core`: 다른 도메인 크레이트에 **의존하지 않음** (`tasks.db` 단독 소유 → Phase 0 안정성 100% 보존).
  - `provider-core`: `story-core`/`memory-core`에 **의존하지 않음** (순수 Rust 도메인 규칙 + SQLite 보조 테이블 마이그레이션 SQL 제공).
  - `story-core`: `story.db`의 유일한 OS 스레드 쓰기 액터(`StoryDbActor`)를 소유하고, `EventMutationHook` 트레이트를 제공해 역전 제어(IoC)로 `memory-core`를 호출한다.
  - `memory-core`: `story-core`에만 의존하며 `EventMutationHook`을 구현해, 사건 편집/삭제와 기억 CoW 스냅샷·연쇄 `stale` 무효화를 **단일 `BEGIN IMMEDIATE` 트랜잭션** 안에서 원자 실행한다.
  - `src-tauri`: 모든 크레이트를 조립하고, `LifecycleController`의 단일 4,000ms 종료 드레인에서 **`TaskManager` 워커 종료 → `TaskDbActor` 닫기 → `StoryDbActor` 닫기 → `session.json` 정상 마킹 → `InstanceLock` 해제** 순서를 보장한다.

---

## 4. 스키마 v1 및 마이그레이션/롤백 전략 (`story.db`)

v2-core의 23개 패치 마이그레이션을 답습하지 않고, Phase 0~3.6에서 검증된 모든 컬럼·인덱스·트리거를 처음부터 반영한 **깔끔한 통합 v1 스키마** 3모듈을 `story.db`에 순차 적용한다.

1. **`0001_story_v1.sql`** (`story-core`):
   - `story_meta(id, database_id, schema_version, revision)`
   - `person(id, kind, name, card_json, meta_json, deleted_at, created_at, updated_at)`
   - `story(id, title, parent_id, fork_seq, fork_revision, persona_id, clock_driver, clock_at, clock_anchor_real_at, clock_paused, clock_cap_hours, cache_epoch, meta_json, deleted_at, purged, created_at, updated_at)`
   - `event(story_id, seq, uid UNIQUE, origin_uid, at, real_at, channel, kind, actor_id, actor_name, place, body, meta_json, deleted, purged, rev, base_rev, origin_device_id)` (`WITHOUT ROWID`, `PRIMARY KEY (story_id, seq)`)
   - `event_audience(story_id, seq, person_id)` (`WITHOUT ROWID`)
   - `event_fts_map(id INTEGER PRIMARY KEY, story_id, seq)` + `event_body_fts` (trigram FTS5) + insert/update/delete 트리거
   - `threads`, `thread_events`, `thread_prefs`
2. **`0002_memory_v1.sql`** (`memory-core`, 전 기억 테이블에 `created_rev` 포함해 분기 후 동일 `seq` 부모 신규 삽입 역류 원천 차단):
   - `short_term_notes` + `short_term_note_witnesses`
   - `episodes` (`lineage_id NOT NULL`, `UNIQUE(story_id, lineage_id)`) + `episode_witnesses`
   - `world_facts` + `world_fact_witnesses`
   - `character_beliefs` (`status IN ('active', 'stale')` 처음부터 포함; 단톡 `group_secret_filter=true` 시 `beliefs=[]` + `shared_beliefs`에 `{topicKey, value, speakerIds}`만 투영해 `detail`/출처 누출 물리 차단)
   - `character_memories`
   - `arcs` (`lineage_id NOT NULL`) + `arc_blocks` (`lineage_id NOT NULL`) + `arc_block_witnesses`
   - `memory_sources`, `memory_edges`
3. **`0003_provider_meta_v1.sql`** (`provider-core` 메타/예산):
   - `provider_profiles(id, name, provider_kind, base_url, default_model, secret_ref, max_context_tokens, max_output_tokens, enabled, created_at, updated_at)` — 원문 비밀키 컬럼 없음!
   - `budget_policy(id=1, auto_paid_enabled, daily_limit_microusd, monthly_limit_microusd, updated_at)`
   - `budget_ledger(id, request_id UNIQUE, profile_id, call_kind, status, estimated_microusd, settled_microusd, input_tokens, output_tokens, cached_tokens, cache_write_tokens, created_at, settled_at)`
   - `cache_diagnostics(id, story_id, epoch, prefix_hash, prefix_tokens, dynamic_tokens, actual_cached_tokens, cache_write_tokens, break_reason, created_at)`

### 마이그레이션·백업·롤백 안전 규칙
- **PRAGMA 강제 검증**: `journal_mode=WAL`, `synchronous=FULL`, `foreign_keys=ON`, `busy_timeout=500`을 오픈 직후 실효값까지 검증.
- **버전 역전 차단**: `db_schema_version > SUPPORTED_SCHEMA_VERSION`이면 즉시 `STORY_DB_SCHEMA_TOO_NEW`로 열기 거부(구 바이너리의 신DB 손상 방지).
- **자동 사전 백업**: 기존 DB(`db_schema_version > 0 && db_schema_version < TARGET`) 업그레이드 직전 `<app_data>/backups/story-pre-v<target>-<ms>.db`로 `VACUUM INTO` 백업 생성(최근 5개 보관). 백업 실패 시 마이그레이션 즉시 중단.
- **원자 롤백**: 각 마이그레이션을 단일 `BEGIN IMMEDIATE` 트랜잭션에서 실행하고 직후 `PRAGMA foreign_key_check`가 0행인지 검증. 실패 시 자동 롤백 후 `InitializationFailed` 강등 셸로 전환(**데이터 자동 삭제/초기화 절대 금지**).

---

## 5. v1/v2 함정 회피 ADR 8건

| ADR | 과거 함정 (v1/v2) | v3 확정 결정 |
|---|---|---|
| **ADR-001** | `v2-core` `task` 모듈이 `story` FK·`Mutex<Store>`에 강결합 | `tasks.db`(`task-core`)와 `story.db`(`story-core`)를 독립 단일-라이터 OS 스레드 액터로 분리. 교차 DB 멱등성은 `event.uid` + `task.request_id` + `DispatchState`로 보장. |
| **ADR-002** | `story-core` ↔ `memory-core` 순환 의존 또는 별도 트랜잭션 정합성 깨짐 | `story-core`가 `EventMutationHook` 트레이트를 노출하고 `memory-core`가 구현해 단일 `BEGIN IMMEDIATE` 트랜잭션 내 CoW 스냅샷 + 연쇄 `stale` 무효화 수행. |
| **ADR-003** | CoW 자식 섀도우 복사 시 `event.uid UNIQUE` 충돌 가능성 & `next_seq` 충돌 | 물리 행마다 고유 `uid`를 부여하고 `origin_uid`로 논리 계보 추적. `next_seq = 1 + max(coalesce(max(own_seq), 0), coalesce(fork_seq, 0))` 강제. |
| **ADR-004** | 기억 분기 격리 구멍 V1~V5(조상 제자리 편집, 동일 `seq` 부모 신규 삽입 역류, 중첩 분기 우회 섀도우 및 미래 분기 역사 유실, `world_facts.ongoing` 누락, 단톡 신념 `detail` 누출) | 기억 테이블 전체를 **불변 Append-Only MVCC**(`UNIQUE(story_id, <key>, created_rev)` + `ORDER BY depth ASC, created_rev DESC LIMIT 1`)로 설계해 제자리 `UPDATE`·하향 스냅샷 복사 없이 과거·현재·미래 모든 중첩 분기를 수학적으로 격리하고, `story.fork_revision` 컷오프 및 단톡 `SharedBeliefProjectionV1` 투영을 내장한다. |
| **ADR-005** | 비밀키 노출, 부동소수점 예산 오차, 자동 유료 재시도, 한도 초과 호출 | 비밀키는 OS 키링(`SecretStore`)에만 저장하고 DB/IPC엔 `secret_ref`/`hasSecret`만 노출. 금액은 정수 `microusd`, 자동 재시도 0회, `plan_four_buckets` 한도 초과 시 호출 0회(S7-C). |
| **ADR-006** | 빈 문자열 `""` ID 전달로 `Unknown preset` 오류(`lessons.md`) | IPC 경계에서 모든 선택 ID는 `trim()` 후 빈 문자열을 `None`으로 정규화, 필수 ID/키는 공백 거부(`VALIDATION_ERROR`). |
| **ADR-007** | JS `Number` 53비트 정밀도 손실 및 수동 `bindings.ts` 드리프트 | 64비트 정수(`seq`, `version`, `revision`, `microusd`, `timestamp`)는 모두 10진 문자열 IPC 전달. `src/lib/bindings.ts`는 `export-bindings` 단독 생성 + 테스트 0-diff 강제. |
| **ADR-008** | `DELETE FROM event` 시 FK 충돌 및 FTS5 고아 행 | `event` 영구 삭제는 `body=''`, `deleted=1`, `purged=1` + `event_audience` 제거 + FTS5 트리거 삭제로 처리. `person`/`story` 삭제는 30일 휴지통 + `actor_name` 스냅샷 보존. |

---

## 6. 동결 Phase 1 IPC v1 계약 요약

Phase 0 커맨드 10개는 **무변경 100% 보존**하고, 아래 도메인 경계 커맨드(모두 `*_v1`, `Result<T, IpcErrorV1>`)를 추가한다:
- **Story (`story_*_v1`)**: `story_create_person_v1`, `story_list_people_v1`, `story_create_v1`, `story_list_v1`, `story_append_event_v1`, `story_mutate_event_v1`, `story_fork_v1`, `story_timeline_v1`, `story_search_v1`, `story_set_clock_v1`, `story_soft_delete_v1`
- **Memory (`memory_*_v1`)**: `memory_upsert_short_term_v1`, `memory_upsert_world_fact_v1`, `memory_upsert_belief_v1`, `memory_list_v1`, `memory_mutate_item_v1` (항상 `storyId` 분기 명시!)
- **Provider & Budget (`provider_*_v1`)**: `provider_upsert_profile_v1`, `provider_list_profiles_v1`, `provider_set_secret_v1`, `provider_get_budget_v1`, `provider_set_budget_policy_v1`, `provider_plan_context_v1` (비겹침 4칸 + S7-C 미리보기 검증)

---

## 7. Stage A → B → C 병렬 실행 계획

1. **검토 게이트**: GPT 아스트라 6.3에게 `plans/archive/v3-phase1-contract.md` P0 검토 요청 (P0 0건 시 즉시 통과).
2. **Stage A (지휘자 Antigravity, `v3`)**: Phase 1 DTO·스텁 커맨드·골든 픽스처(`plans/contracts/phase1-v1.fixtures.json`)·`src/lib/bindings.ts` 생성 및 0-diff 커밋.
3. **Stage B (병렬 워크트리)**:
   - **백엔드 (`v3-be/phase1-domain`, GPT 아스트라 6.3)**: `crates/story-core`, `crates/memory-core`, `crates/provider-core` 구현 + `src-tauri` 통합(이중 DB 액터·통합 종료 드레인·실구현 교체) + S6/S7-B/S7-C/S10/S10-A1..A7 단위/통합 테스트 + `clippy -D warnings`.
   - **테스트용 프론트엔드 (`v3-fe/phase1-harness`, Gemini Helium)**: 동결된 `src/lib/bindings.ts` + 골든 픽스처 Mock 기반으로 탭형 계약 검증 하네스(`Tasks` | `Story & CoW` | `Provider & Budget` | `Memory`) 및 Vitest 테스트 추가.
4. **Stage C (지휘자 Antigravity, `v3`)**: 양 브랜치 병합 → `export-bindings` 0-diff 확인 → 실IPC 연결 확인 → `cargo test --workspace`, `clippy`, `pnpm check`, `pnpm test:run`, `pnpm build` + Phase 0 안정성 회귀 검증.
