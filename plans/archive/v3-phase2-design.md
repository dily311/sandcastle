# Sandcastle v3 — Phase 2 상세 설계서 (첫 세로 조각 & Vertex AI `gemini-3.8-flash` 공급자 기반)

> **기준선**: Phase 1 완료 커밋 `034f384a` (`v3` 브랜치, Rust 54/54 · fault-inject 57/57 · clippy 0경고 · Vitest 29/29 · Windows 이중 DB 패키지 스모크 4/4 통과)  
> **영문 정본 계약서**: `plans/archive/v3-phase2-contract.md`  
> **실공급자 1종 확정**: **Google Vertex AI Gemini (`vertex`)**, 기본 검증 모델 **`gemini-3.8-flash`**  
> **상태**: 확정 (`PASS / APPROVED` · 2026-12-20, GPT 아스트라 6.3 4차 검토 / 잔여 P0 차단 결함 0건)

---

## 1. Phase 2 목표 및 범위

Phase 0의 `TaskManager` 안정성과 Phase 1의 `story-core`/`memory-core`/`provider-core` 도메인 엔진을 **최초의 종단 세로 조각(저장 → Task → 가짜/실 Vertex AI 스트리밍 → 사건 커밋/보류 초안 → 테스트 UI)**으로 연결한다.

- **포함 범위**:
  1. **`crates/task-core` 최소 범용 제출 확장**: 도메인 비의존성을 100% 유지하면서 `TaskManager::submit_custom(request_id, task_type, scope_key, spec_version, spec_json)` 추가 (`FakeTaskExecutor` 및 Phase 0 테스트 무변경).
  2. **`crates/provider-core` 실공급자 1종 (`VertexGeminiAdapter`) + 대용량 비밀키 저장 보강**:
     - Windows 자격 증명 관리자 `2,560`바이트 한도 대응 **청킹 저장**(Google Vertex AI Service Account JSON 2.5~4KB 안전 저장·삭제).
     - `VertexGeminiAdapter`: `gcp_auth` (`webpki-roots`, 순수 Rust/rustls — Windows·Android 공용, OpenSSL 불필요) OAuth2 토큰 교환 + `global`/리전 엔드포인트 지원 + `streamGenerateContent?alt=sse` 바이트 경계 안전 SSE 스트리밍(`thought` 파트 분리·`thoughtsTokenCount`·`cachedContentTokenCount` 집계) + `CancellationToken` 즉시 중단 + **자동 재시도 0회**.
     - `gemini-3.8-flash` 모델 카탈로그 및 정수 `microusd` 비용 산정 테이블.
     - 결정론적 `FakeProviderAdapter` 스트리밍 구현 및 `PromptZones` 2-Zone 조립기(`prefix_hash`, 고정 절대 날짜 `[YYYY-MM-DD]`, `plan_four_buckets` S7-C 차단).
  3. **종단 생성 실행기 (`GenerateTaskExecutor` · `src-tauri`) & `GenerationSnapshot` 보류 초안 (`0004_generation_v1.sql`)**:
     - `requestId` 기반 멱등 사용자 메시지 선저장(`uid = "user:{requestId}"`) + `TaskManager` 제출.
     - 시도별(`attempt:{attemptId}`) `budget_ledger` 예약 → `ctx.authorize_dispatch()` 선기록(`MayHaveDispatched`) → DB 잠금 없이 HTTP 스트리밍(`ctx.report_progress` 실시간 전송) → 단일 `BEGIN IMMEDIATE` 트랜잭션으로 `budget_ledger` 정산 + `cache_diagnostics` 기록 + **`GenerationSnapshot` 충돌 검사**(동일 스레드 변경·타 스레드 동일 화자 개입·시계 점프·`cache_epoch` 변경 감지 시 덮어쓰지 않고 `held_drafts`에 보류).
     - 크래시 복구 시 미정산 `budget_ledger(status='reserved')`를 `tasks.db`의 `DispatchState`와 대조해 `NotDispatched`면 `released`, `MayHaveDispatched`/`Confirmed`면 `unresolved`로 자동 조정.
  4. **Phase 2 IPC v1 5개 커맨드 동결 + 테스트용 경량 채팅/Vertex 검증 탭(Gemini 헬륨)**:
     - Phase 0(10개)·Phase 1(22개) 커맨드 무변경 보존 + `generate_start_v1`, `generate_list_held_drafts_v1`, `generate_resolve_held_draft_v1`, `generate_list_cache_diagnostics_v1`, `provider_list_models_v1`.
     - 테스트용 프론트엔드에 `Chat (Generate)` 탭 추가: Fake 및 Vertex AI(`gemini-3.8-flash`) 프로필·서비스 계정 JSON 등록 → 스트리밍 생성 → 취소/재개 → 보류 초안 확인/커밋/폐기 → `CacheDiagnostics` 조회 검증.

- **제외 범위 (후속 단계)**:
  - OpenAI / Claude / AI Studio Gemini / NovelAI 어댑터 및 SillyTavern 파서 → **Phase 3**
  - AI 자동 기억 추출기·Tier 2/3 압축기 → **Phase 4**
  - 폰/편지/게시문 예약 배달 및 일과 → **Phase 5**

---

## 2. 핵심 안전 불변식 (Phase 0·1 계승 + Phase 2 추가)

1. **선기록 과금 보호 (`MayHaveDispatched` + `budget_ledger`)**: 네트워크 요청 전에 반드시 `budget_ledger('reserved')`와 `ctx.authorize_dispatch()`를 순차 커밋한다. 자동 재시도 0회, 크래시 복구 시 자동 재실행 0회.
2. **DB 잠금 무점유 스트리밍**: HTTP/SSE 수신과 OAuth2 토큰 교환 중 `tasks.db`·`story.db` 어떤 잠금도 점유하지 않는다.
3. **`GenerationSnapshot` 무덮어쓰기 (S10-B)**: 생성 완료 시점에 스레드/화자/시계/`cache_epoch`가 변했으면 타임라인을 오염시키지 않고 `held_drafts`에 저장한다.
4. **비밀키 0-노출 + 대용량 SA JSON 지원**: Vertex 서비스 계정 JSON(원문 JSON 또는 `{projectId, location, serviceAccount}` 래퍼 모두 지원)은 Windows 청킹 CredMan / Android `0o600` 내부 저장소에만 저장하며 로그·오류·DB·IPC 응답에 단 1바이트도 노출하지 않는다.
5. **한도 초과 호출 0회 (S7-C)**: `plan_four_buckets`가 `ContextLimitExceeded`를 반환하면 예산 예약 전·네트워크 전에 즉시 실패 처리한다.

---

## 3. Stage A → B → C 병렬 실행 계획

1. **검토 게이트**: GPT 아스트라 6.3에게 `plans/archive/v3-phase2-contract.md` P0 검토 요청 (P0 0건 시 즉시 통과).
2. **Stage A (지휘자 Antigravity, `v3`)**: Phase 2 DTO·스텁 5개·골든 픽스처(`plans/contracts/phase2-v1.fixtures.json`)·`src/lib/bindings.ts` 동결.
3. **Stage B (병렬 워크트리)**:
   - **백엔드 (`v3-be/phase2-vertical`, GPT 아스트라 6.3)**: `task-core::submit_custom`, `provider-core`(Windows 청킹 `PlatformSecretStore` + `VertexGeminiAdapter` + SSE + `FakeProviderAdapter` + 2-Zone 조립기), `0004_generation_v1.sql` (`held_drafts`), `src-tauri` `GenerateTaskExecutor` + 크래시 예산 정산 + 5개 실IPC + 전체 통합/로컬 HTTP 모의 Vertex 테스트.
   - **테스트용 프론트 (`v3-fe/phase2-harness`, Gemini 헬륨)**: 동결된 `bindings.ts` 기반 `Chat (Generate)` 테스트 탭 + Phase 2 Mock + Vitest 스위트.
4. **Stage C (지휘자 Antigravity, `v3`)**: `v3` 수직 통합 → `bindings.ts` 0-diff → Rust/Clippy/TS/Vitest 전체 통과 → Windows 패키지 릴리스 빌드 & Phase 0 회귀 스모크 확인 → (선택) 사용자 Vertex 서비스 계정으로 `gemini-3.8-flash` 실호출 검증 안내.
