# Sandcastle v3 마스터 재구축 계획 (GPT 아스트라 6.3 검토 통과 · 확정본)

> **상태**: 확정 (`PASS / APPROVED` · 2026-12-20, GPT 아스트라 6.3 4회 검토 / 잔여 P0 차단 결함 0건)  
> **기준선(읽기 전용 참조)**:
> - v1 `main`: `33e16141` · 현재 `v3` 브랜치 분기점(v1 기반): `c8fd1dd8` (정리 전 `v1-main`, `v1-v3-branchpoint` 태그 부여)
> - `v2-core` 워크트리: `bb21669b` (추적 마이그레이션 21개 + 미커밋 작업트리 `0022`~`0023` 포함)
> - 에이전트 간 영문 정본 계약서: `plans/archive/v3-task-contract.md`
> - **주의**: 이 문서는 앞으로 검증할 계획이다. v2 강제 종료의 근본 원인은 여전히 **미확인**이며, 0단계 통과 전에는 어떤 제품 기능도 `v3`에 넣지 않는다.

---

## 1. `v2-core` 및 `v1` 감사 결과 요약 (사실 확인 기준)

1. **지속적 충돌·생명주기 관측성 부재 (`v2-core`)**:
   - `v2-core/src-tauri/src/lib.rs`에 패닉 훅, 정상 종료 센티넬(`session.json`), `RunEvent` 종료/모바일 생명주기 핸들러가 없다.
   - `v2-core`의 프론트 오류 수집(`captureGlobalErrors`)과 앱 로그(`task/log.rs`)는 메모리 전용이어서 강제 종료 시 소실된다.
   - `v2-core`와 `v1` 모두 릴리스 프로필에 `panic = "abort"`가 설정되어 있어, 패키징 빌드에서는 `catch_unwind` 기반 워커 격리가 작동하지 않는다.
2. **Task 계층의 도메인 강결합 및 동시성 결함 (`v2-core`)**:
   - `v2-core/src-tauri/src/task/mod.rs`가 `AiProvider`, 예산, 가격, 캐시 진단, `story` 외래키에 강결합되어 독립 검증이 불가능하다.
   - `std::sync::Mutex<Store>`를 Tokio 비동기 워커 안에서 직접 잠그고 `.lock().unwrap()`을 반복 호출해 뮤텍스 오염 시 연쇄 패닉 위험이 있다.
   - `finish_task()` 성공 전에 `active` 맵에서 항목을 제거해 DB 오류 시 실행 중 상태가 고아로 남는 정합성 공백이 있다.
   - `Pending` 큐·동시성 제한(`Semaphore`), `task_attempts` 이력, 스냅샷-리비전 기반 재연결 동기화가 없다.
3. **v1에서 취할 자산과 개선할 점**:
   - 취할 점: `task` 모듈 내부로 은닉된 전이 규칙(`task_state.rs`), `TaskManager` 단일 상태 변경자, `TaskExecutor` 추상화, `CancellationToken`, `task_attempts`, 초기 패닉 로그.
   - 개선할 점: v1은 상태 전이·시도 열기/닫기가 별도 트랜잭션이었고 재시도 대기 중에도 세마포어 퍼밋을 점유했다. v3는 모든 상태 변경을 **단일 `BEGIN IMMEDIATE` 트랜잭션 + 시도 펜싱(attempt fencing)**으로 통합한다.

---

## 2. 핵심 원칙 및 에이전트 협업 규칙

1. **0단계 우선 차단 원칙**: Windows·Android 패키지 빌드에서 앱·Task 생명주기 안정성이 실측으로 증명되기 전까지 제품 기능 코드를 넣지 않는다.
2. **목표 보존 · 내부 재설계**: v2의 사용자 목표와 수용 시나리오(**S1~S12**)는 유지하되, 기존 테이블·서비스·IPC 구조는 정답으로 동결하지 않는다.
3. **계약 우선 프론트/백엔드 병렬화**: 버전이 붙은 `tauri-specta` IPC 계약(`*_v1`)과 생성된 `src/lib/bindings.ts` 및 골든 픽스처를 먼저 동결한 뒤 프론트와 백엔드를 독립 브랜치에서 병렬 개발한다.
4. **에이전트 지휘 및 협업 체계 (역할 분담 확정)**:
   - **지휘 / 통합 책임 (Antigravity)**: 아키텍처·계약 동결, `bindings.ts` 생성, 브랜치/워크트리 분리·통합, 검증 실행, 사용자와의 한국어 소통.
   - **백엔드 구현·검토 (`crates/**`, `src-tauri/**`) — GPT 아스트라 6.3**: 에이전트 간 **영어 소통**(토큰 절감), 백엔드 코어·IPC·동시성 구현 및 P0 차단성 버그 검토(**P0 0건 시 즉시 통과**).
   - **테스트용 프론트엔드 (`src/**`) — Antigravity 또는 Gemini Helium**: 실제품 프론트는 외부에서 별도 제작하므로, 이 저장소의 프론트엔드는 계약·동작 검증용 경량 테스트 하네스로만 유지.

---

## 3. 전체 v3 단계별 로드맵 (0단계 → 6단계)

| 단계 | 목표 | 백엔드 트랙 (`crates/**`, `src-tauri/**`) | 프론트엔드 트랙 (`src/**`) | 통과 기준 (Exit Gate) |
|---|---|---|---|---|
| **0단계**<br>셸 + Task 안정화 | Windows·Android 앱·Task 생명주기, 충돌 관측성, 복구, 동시성 실측 검증 | `0A~0C`: 최소 관측 셸 + WebView2/Android 텔레메트리<br>`0D`: `*_v1` DTO·스텁·`export-bindings`·`bindings.ts`·골든 픽스처<br>`1·2`: 순수 Rust `crates/task-core` + 단일 쓰기 DB 액터 + 실구현 교체·강등 시작 | `0C`: 최소 부팅·하트비트 프로브<br>`3`(`0D` 이후 병렬): 진단용 Task 하네스 UI + 스냅샷/리비전 동기화 스토어 (제품 UI 아님) | Rust/Vitest/IPC 전체 통과 + `bindings.ts` 0-diff + Windows/Android 패키지 소크(시작/종료 100회, 강제종료 복구 20회, 30분 연속, 렌더러 종료·릴리스 워커 패닉 격리) + `plans/archive/v3-phase0-report.md` |
| **1단계**<br>도메인·IPC 경계 확정 | 0단계 통과 후 제품 도메인 경계·불변식·계약 확정 | `story-core`, `provider-core`, `memory-core` 경계, 스키마 v1, 마이그레이션/롤백 전략, v1/v2 함정 ADR 기록 | v1 화면 목록 및 Kimi 디자인 초안 검토, 토큰·레이아웃·계약 Mock 하네스 설계(도메인/IPC 암묵 결정 금지) | 용어집, 불변식, ADR, 버전 IPC 계약서 + 생성된 `bindings.ts` + 골든 픽스처 합의 |
| **2단계**<br>첫 세로 조각 & 공급자 기반 | 저장 → Task → 가짜/실공급자 → 화면 최소 종단 연결 | `crates/story-core`(최소 이야기·사건 로그·CoW 기초·단일 시계), `crates/provider-core`(어댑터 트레이트 + 1개 실공급자·스트리밍 + OS 키링 `secret_store` + 예산 가드) | `AppShell`, `Sidebar`, `Titlebar`, 설정(API 키·프로필·예산), 최소 `ChatView` (`bindings.ts`+Mock → 실IPC 전환) | 가짜·실공급자 1종 세로 시나리오 통과(Windows/Android) + 0단계 안정성 회귀 통과 |
| **3단계**<br>핵심 이야기·서재·다중 공급자 | 완전한 대화, 중첩 CoW 분기, 서재, 프리셋, SillyTavern 가져오기, 전 공급자 | 중첩 CoW 분기/안전 삭제/휴지통/FTS5, `crates/tavern`, 나머지 공급자(OpenAI/Claude/Gemini/Vertex/NAI), 정규식/린트, 2-Zone 프롬프트·Cache Epoch 진단 | 캐릭터·페르소나·로어북·프리셋·이미지·정규식 화면, `BranchTree`, `ContextMeter`, 온보딩, i18n/a11y 검사 | **S6, S7-C, S10, S10-A(핵심), S10-B, S11/A/B** + 실공급자 캐시 실측 + 0단계 회귀 |
| **4단계**<br>3분할 기억 & 목격자 격리 | 단기기억·월드 트래커·캐릭터 트래커 및 계층 압축 | `crates/memory-core`: 3분할 기억 테이블, 1회 통합 추출기(자동 재시도 0회), Tier 2/3 목격자 분리 압축, 분기별 CoW 기억 격리, 원문 수정 연쇄 `stale` | `MemoryPanel`(단기기억·월드·캐릭터·아크·일기), `UsedMemoryDialog`, 고정/숨김/수정 UI(분기 ID 명시) | **S1(서점 0누출), S7, S7-A, S7-B, S8, S8-A, S10-A(기억)** + 0단계 회귀 |
| **5단계**<br>다중 표면 채널·시대 스킨·생활감 | 폰(`dm`/`group`/`call`/`board`), 시대 스킨(`letter`/`notice`), 다시 읽기, 일과·선톡 | `threads`·`thread_events`·`scheduled_events` 큐, `<sms>`/`<letter>` 단일 사건 연결, 일과·선톡 배달, 바쁨 연속 깨우기(디바운스+쿨다운) | `PhoneRoom`/`ChatPhoneView`, 시대 스킨(편지·게시문), `ReadView`(형광펜·북마크·읽던 자리·연락 캡슐), 스케줄 설정 | **S2, S3, S4, S9, S12** + Android Doze/백그라운드 배달 실기기 검증 + 0단계 회귀 |
| **6단계**<br>암호화 동기화·백업·릴리스 검증 | 두 기기 E2EE 동기화, 통합 백업/복원, 선택 감성 기능, 최종 실사용 검증 | Google Drive E2EE 동기화(`XChaCha20-Poly1305`, Blob 선업로드, `uid`/`rev`/`base_rev` 멱등 병합), 백업/복원 및 구DB 업그레이드 시험 | 동기화/백업 UI, 충돌/되돌리기 UX, 선택 기능(스티커·프레임·파티클·번역/TTS·게임 플러그인 훅) | **S5, S5-A**, 전체 **S1~S12** 실공급자·두 기기 검증(Windows/Android) |

---

## 4. 프론트엔드 / 백엔드 병렬 작업 구조

### 4.1 파일 및 계약 소유권 (충돌 원천 차단)
- **공유 계약 (`plans/contracts/**`, `src/lib/bindings.ts`) — 지휘자(Antigravity) 단독 소유**
  - `src/lib/bindings.ts`는 오직 `cargo run --bin export-bindings`로만 생성하며 수동 편집을 금지한다. CI/검증에서 0-diff를 강제한다.
- **백엔드 트랙 (`crates/**`, `src-tauri/**`) — 백엔드 담당**
  - 순수 Rust 코어 크레이트, SQLite 마이그레이션, Tauri 커맨드 구현, Rust 단위/통합/계약 테스트 및 `clippy`를 책임진다.
- **프론트엔드 트랙 (`src/**` 단 `bindings.ts` 제외, `e2e/**`) — 프론트엔드 담당**
  - 동결된 `bindings.ts`와 골든 픽스처 기반 계약 Mock(`src/lib/ipc/mock.ts`, 빈 문자열 `""`·null·오류·강등 상태 포함)으로 독립 개발하며 `pnpm check`, `pnpm test:run`, `i18n:check`, `a11y:check`를 책임진다.
- **소크·인프라 (`scripts/soak/**`, `.github/**`) — 지휘자(Antigravity) 소유**

### 4.2 브랜치 규칙 및 슬라이스 병렬 파이프라인
> Git `files` 레프 백엔드에서 `refs/heads/v3`와 이름 충돌을 피하기 위해 통합 브랜치는 `v3`, 병렬 작업 브랜치는 **`v3-be/<slice>`** 및 **`v3-fe/<slice>`** 접두사를 사용한다.

1. **Stage A (직렬 계약·바인딩 체크포인트)**: 지휘자가 `*_v1` DTO·스텁 커맨드·오류 코드·골든 픽스처를 정의하고 `export-bindings`를 실행해 `src/lib/bindings.ts`를 `v3`에 커밋 → 아스트라 6.3 P0 검토 통과.
2. **Stage B (병렬 구현)**: `v3-be/<slice>`와 `v3-fe/<slice>`를 별도 워크트리에서 동시 진행. 어느 쪽도 동결된 IPC 시그니처를 임의 변경할 수 없다(변경 필요 시 지휘자가 `v3`에서 계약 갱신·바인딩 재생성 후 양쪽 리베이스).
3. **Stage C (수직 통합 & 회귀)**: 양 브랜치를 `v3`에 병합 → `export-bindings` 0-diff 확인 → Mock 해제 후 실IPC 통합 시험 + `pnpm tauri dev` 확인 + 0단계 안정성 회귀 실행.

---

## 5. 0단계 확정 아키텍처 및 Task 계약 (아스트라 검토 반영)

### 5.1 워크스페이스 및 빌드 설정
- `v3` 정리 전 v1 기준선 태그(`v1-main` @ `33e16141`, `v1-v3-branchpoint` @ `c8fd1dd8`) 생성, `v2-core` 워크트리 읽기 전용 유지.
- 최소 워크스페이스: `Cargo.toml` 멤버 `["crates/task-core", "src-tauri"]`, 앱 식별자 `com.dilly311.sandcastle.v3` (v1/v2 데이터·APK와 완전 격리).
- 릴리스 프로필: `panic = "unwind"`, `debug = 1`, `strip = false` (워커 패닉 격리 보장 + Windows PDB / Android 네이티브 심볼 보존).
- 비테스트 Rust 코드에 `#![deny(clippy::unwrap_used, clippy::expect_used)]` 적용.
- 창은 `visible: true`, `transparent: false` 고정. Vite `server.watch.ignored`에 `**/target/**`, `**/crates/**`, `**/src-tauri/**` 포함.

### 5.2 프로세스 단독 소유권, 비패닉 시작 및 강등 모드
1. **최우선 패닉 훅**: `tauri::Builder::default()` 이전 진입점에서 설치. 훅 내부에서는 앱 뮤텍스·Tauri 이벤트·비동기 대기·DB·로그 회전을 금지하고 `<app_data>/logs/panic.jsonl`에 최소 원자 기록만 수행(회전은 시작 시 처리).
2. **프로세스 단독 DB 잠금**: `session.json` 접근 및 복구 전에 OS 수준 배타 잠금(Windows Named Mutex 등) 획득. 이미 실행 중이면 `INSTANCE_ALREADY_RUNNING`으로 복구·센티넬 변경 없이 안전 종료. Android는 프로세스 수명(`OnceLock`) 기준으로 `TaskManager`를 1회 초기화해 Activity 재생성과 프로세스 사망을 구분.
3. **Tauri `setup()` 패닉 방지**: Tauri `2.13.1`은 `setup()`이 `Err`를 반환하면 즉시 패닉하므로, `AppLifecycleState`(`Starting | Ready | InitializationFailed | Degraded | Draining | ExitAuthorized`)를 등록하고 비동기 초기화를 이벤트 루프 밖에서 수행하며 복구 가능한 초기화 실패 시 `Ok(())` 반환. `Builder::build()` 오류는 `logs/startup_error.log`에 기록.
   - 초기화 완료 직전 `Draining`/`ExitAuthorized` 진입 여부를 원자적으로 검사해 늦은 초기화가 `Ready`로 진입하거나 DB를 누수하지 않도록 펜스.
   - `InitializationFailed`/`Degraded` 상태에서도 `health_v1`, `diag_tail_v1`는 동작하고 Task 커맨드는 `TASK_ENGINE_UNAVAILABLE` 반환.

### 5.3 Task 상태 머신, 시도 펜싱 및 선기록 외부 실행 보장
- **6개 생명주기 상태 (`crates/task-core/src/state.rs`, 모듈 비공개)**: `Pending`, `Running`, `Completed`, `Failed`, `Cancelled`, `Interrupted`.
  - 허용 전이: `Pending → Running|Cancelled|Interrupted`, `Running → Completed|Failed|Cancelled|Interrupted`, `Failed|Interrupted → Pending|Cancelled`, 종단 상태(`Completed`, `Cancelled`) 전이 불가.
  - 0단계에서는 일반 자동 재시도·일시정지(`Paused`)를 제외하고, 명시적 사용자 재개(`resume`)만 새 시도로 실행(시작 시 자동 재실행 절대 금지).
- **선기록 외부 실행 확실성 (`DispatchState`)**: `NotDispatched` → `MayHaveDispatched` → `Confirmed`.
  - 외부 부수효과(가짜 외부 호출 포함) 실행 전 반드시 `ctx.authorize_dispatch().await?`로 `MayHaveDispatched` 커밋 확인 후 실행.
  - 작업의 모든 시도에 대해 `has_unresolved_effect`를 파생 판정하며, 취소·실패·패닉·포기(`dismiss`)가 이전 시도의 불확실성 이력을 지우지 못한다. `has_unresolved_effect == true`인 작업은 `acknowledgeRisk == true` 없이 재개 불가.
- **영속 스키마 (`0001_tasks.sql`) 및 SQLite PRAGMA**:
  - `WAL`, `synchronous = FULL`, `foreign_keys = ON`, `busy_timeout = 500` (시작 시 실효값 검증·로그 기록).
  - `meta(id, database_id, revision, schema_version)`
  - `tasks(id, request_id UNIQUE, task_type, scope_key, spec_version, spec_json, input_fingerprint, status, version, active_attempt_id, result_json, error_json, created_at, updated_at)` — `spec_version`/`spec_json`을 제출과 원자 저장해 프로세스 사망 후 `Pending`/`Running` 작업 재개 시 동일 입력을 정확히 복원.
  - `task_attempts(id, task_id, attempt_no, status, dispatch_state, checkpoint_seq, checkpoint_json, started_at, finished_at, error_json)` + `CREATE UNIQUE INDEX one_running_attempt ON task_attempts(task_id) WHERE status = 'running';`
  - `task_diag_events`: 진단용 제한 링 테이블(재생용 이벤트 스토어 아님).
- **버전 분리 및 시도 펜싱(Attempt Fencing)**:
  - `tasks.version`은 **생명주기 전이 시에만** 증가.
  - 시도 단위 쓰기(`authorize_dispatch`, `checkpoint`)는 `(task_id, status='running', active_attempt_id, tasks.version)`과 `task_attempts.status='running'`으로 펜스하고 `meta.revision`과 `checkpoint_seq`만 증가(`tasks.version` 불변) → 체크포인트가 워커 자체 버전이나 사용자 취소를 오충돌시키지 않음.
  - 생명주기 전이는 `tasks.version`과 `meta.revision`을 단일 `BEGIN IMMEDIATE` 트랜잭션에서 동시 증가. 실패(0행 갱신) 시 `StaleAttemptWrite` 반환 및 이벤트 미발행.

### 5.4 단일 쓰기 DB 액터, 선커밋 취소, 자원 기반 범용 종료
- **단일 쓰기 `DbActor`**: 전용 OS 스레드가 유일한 `rusqlite::Connection` 소유(Tokio 스레드 차단·뮤텍스 오염 원천 제거). 대기열 상한(`TASK_QUEUE_FULL`), 진행률 메모리 병합, 체크포인트 최신값 병합, 종료/종단 전이 전용 제어 경로 제공. 액터 비정상 종료 시 `Degraded("DB_ACTOR_LOST")` 전환.
- **이중 워커 패닉 감시 & 퍼밋 안전성**: Executor 내부 `catch_unwind` + 외부 `JoinHandle` 감시. Executor 내 분리 백그라운드 스폰·비양보 블로킹 금지. 동시성 세마포어 퍼밋은 `JoinHandle`이 실제로 종료될 때까지 절대 반환하지 않으며, 중단 불가 누수 워커 발생 시 퍼밋 미반환 + `leaked_workers` 증가 + `Degraded` 전환.
- **선커밋 직렬 취소 (`task_cancel_v1`)**: 워커에 신호를 보내기 **전에** `DbActor`에서 `Pending|Running → Cancelled`를 먼저 원자 커밋(`expectedVersion` 검사, `dispatch_state` 보존) → 이후 해당 시도 `CancellationToken` 신호 및 250ms 유예 후 `abort()`. 선커밋 덕분에 진행 중이던 체크포인트나 완료 쓰기가 `Cancelled`를 덮어쓰거나 `Running` 고아를 만드는 경합이 원천 차단된다.
- **자원 기반 비차단 데스크톱 종료 가드**: `CloseRequested`/`ExitRequested` 콜백에서 `block_on()`을 절대 쓰지 않고 동기적으로 `prevent_close()`/`prevent_exit()` 호출 → `Starting`, `Ready`, `InitializationFailed`, `Degraded` **모든 비종료 상태**에서 단일 `Draining` 비동기 종료 작업(절대 마감 4,000ms)으로 진입:
  1. 진행 중인 초기화 펜스·중단.
  2. 살아 있는 `TaskManager`/워커 전부 중단 및 잔여 비종단 작업 `Interrupted` 기록.
  3. `Degraded` 포함 어떤 상태에서든 살아 있는 `DbActor`가 있으면 `DrainAndClose` 배리어로 연결 종료 완료 대기.
  4. 마감 내 완전 드레인·DB 종료 성공 시에만 `session.json`에 `clean_exit: true` 기록(초과/누수 시 `clean_exit: false` + `ShutdownTimedOut`/`DegradedExit`). OS 단독 잠금은 DB 종료 확인 후에만 해제(시간 초과 시 프로세스 종료까지 유지).
  5. `ExitAuthorized` 전환 후 `app.exit(0)`.

### 5.5 버전 IPC (`v1`), 스냅샷 재동기화 및 플랫폼 충돌 관측성
- **IPC 커맨드** (64비트 ID·리비전은 JS 정밀도 보호를 위해 10진 문자열): `health_v1`, `task_submit_v1`, `task_cancel_v1`, `task_resume_v1`, `task_dismiss_v1`, `task_snapshot_v1`, `task_revision_v1`, `diag_tail_v1`, `diag_report_frontend_error_v1`, `diag_heartbeat_v1`.
- **프론트 재동기화**: `task://event`는 빠른 수렴용 힌트이며 `task_snapshot_v1()`(단일 읽기 트랜잭션)이 권위 원본. 시작·리로드·포그라운드 복귀·`databaseId` 변경·리비전 갭·버퍼 초과 및 **활성 작업 중 2초 주기 `task_revision_v1()` 폴링**으로 최종 이벤트 유실까지 복구.
- **플랫폼 관측성**:
  - **Windows**: 실제 앱 PID·종료코드·`panic.jsonl`·WER `LocalDumps` 안내 + `with_webview` 기반 WebView2 `ProcessFailed`/`BrowserProcessExited` 어댑터 + JS 하트비트/마운트 완료 마커.
  - **Android**: Activity 생명주기 브레드크럼(`onCreate`~`onDestroy`), `processId` vs `activityInstanceId`, System WebView 버전, API 30+ `ApplicationExitInfo`, Step `0B`에서 WRY `WebViewClient`를 통째로 교체하지 않는 안전한 `onRenderProcessGone` 관측 스파이크, 외부 `adb logcat` 수집.

---

## 6. 0단계 세부 실행 순서 및 통과 기준

| 단계 | 트랙 | 브랜치 | 산출물 | 게이트 |
|---|---|---|---|---|
| **0A** | 지휘자 + 아스트라 | `v3` | `plans/archive/v3-plan.md`, `plans/archive/v3-task-contract.md` 동결, v1 기준선 태그, 소크 수치 임계치·외부 오라클 명세 | 아스트라 **PASS** (완료) |
| **0B** | 직렬 셸 | `v3` | `v3` 최소 워크스페이스 정리(`com.dilly311.sandcastle.v3`), 최우선 패닉 훅, OS 단독 잠금, `session.json`, WebView2/Android 텔레메트리, 비패닉 `setup()`, 범용 종료 가드 | Windows/Android 개발·패키지 빌드 성공 |
| **0C** | 직렬 셸 검증 | `v3` | 빈 셸 패키지 스모크(시작/종료, `Starting` 중 닫기, 렌더러 종료 관측, JS 하트비트·마운트). 빈 셸 장애 시 엔진 통합 차단 | 빈 셸 예기치 않은 종료 0건 |
| **0D** | 직렬 계약·바인딩 | `v3` | `*_v1` DTO·스텁 커맨드·`export-bindings` 구현, `src/lib/bindings.ts` 및 `plans/contracts/phase0-v1.fixtures.json` 커밋 | `export-bindings` 0-diff, `cargo check`, `pnpm check` 통과 |
| **1** | 백엔드 (3과 병렬) | `v3-be/task-core` | 순수 Rust `crates/task-core`, 불변식 검사기, 결정적 가짜 워커, 자식 프로세스 강제 종료 테스트 하네스 | `cargo test -p task-core` (P0 11건 + P1 10건) + `clippy` 0경고 |
| **3** | 프론트 (1과 병렬) | `v3-fe/task-harness` | 진단용 Task 하네스 UI, `taskStore.svelte.ts`(스냅샷+주기적 `task_revision_v1` 동기화), JS 오류/하트비트 브리지(골든 Mock 연결) | `pnpm check`, `pnpm test:run` 통과 |
| **2** | 수직 통합 | `v3` | `v3-be/task-core` + `v3-fe/task-harness` 병합, 스텁→실구현 교체, Mock 해제, 강등 시작·범용 종료·Android 프로세스 스코프 연결 | `export-bindings` 0-diff, Rust IPC 통합 시험, `pnpm tauri dev` 실동작 확인 |
| **4** | 패키지 소크·판정 | `v3` | `scripts/soak/` 외부 오라클 작성 및 Windows·Android 패키지 소크 실행(결함 주입은 전용 테스트 빌드 피처로 격리), `plans/archive/v3-phase0-report.md` 기록 | **Windows**: 시작/종료 100회, 작업 중 강제종료 복구 20회, 30분 연속, 렌더러 종료, 릴리스 워커 패닉 격리<br>**Android**: 동일 횟수/시간 + 백그라운드/복귀·Activity 재생성·프로세스 사망 구분 검증<br>예상 외 종료·불변식 위반·자동 재실행 0건 (미실행 플랫폼은 `UNVERIFIED`로 통과 불가) |

### 필수 자동/패키지 테스트 체크리스트 (P0 11건 + P1 10건)
- **P0**: ① 재개 후 구 시도 지연 완료 펜스 ② 체크포인트-취소 경합 고아 0건 ③ 동일 DB 이중 실행 차단 ④ 선기록(`MayHaveDispatched`) 후 전송 전 강제종료 ⑤ 외부 실행 후 커밋 전 강제종료 시 자동 재실행 0건 ⑥ 커밋 후 IPC 응답 유실 시 동일 `request_id` 멱등 복구 ⑦ 종료 중 DB 메일박스 포화 시 마감 내 종료·정직한 센티넬 ⑧ 패키지 앱 DB 초기화 실패 시 진단 셸 유지·정상 종료 ⑨ `Starting`/`InitializationFailed`/`Degraded`(DB 액터 손실 및 누수 워커+생존 액터 포함) 상태 창 닫기 ⑩ `Pending`/`Running` 강제종료→재시작→명시적 재개 시 동일 `spec_version`/`spec_json` 복원 ⑪ 릴리스 빌드 워커 패닉 생존 및 후속 작업 성공.
- **P1**: 최종 이벤트 유실 시 `task_revision_v1` 복구, `DbActor` 사망 시 `Degraded` 무교착, 최종화 중 디스크 풀/쓰기 실패 시 거짓 완료 금지, 복구 트랜잭션 중 강제종료 후 재복구 멱등성, Android Activity 재생성 시 중복 매니저/복구 없음, 렌더러 사망 분류, 드레인 중 중복 닫기 요청 단일 종료, 손상/누락 센티넬 안전 복구, 동일 `request_id`·상이 입력 충돌 거부, 종단 이후 지연 진행률 무시.
- **충돌·경합 시험 방식**: Rust 구조체 `drop()`이 아닌 실제 **자식 프로세스 + 결정적 페일포인트 + 외부 OS 강제 종료**로 크래시 재현. 완료 우선/취소 우선 스케줄을 각각 고정 검증하고 무작위 경합 시험을 병행한다.

---

## 7. GPT 아스트라 6.3 검토 및 통과 이력

- **1차 검토 (`HOLD`, 7/10)**: 0단계 P0 6건(시도 펜싱, 선기록 외부 실행, 종료 교착, Tauri `setup()` 패닉, 다중 인스턴스 DB 오염, 취소 불가 워커·퍼밋 누수) 및 v1/v2 감사 정밀 보정 도출.
- **2차 검토 (`HOLD`, 4 P0 / 1 P1)**: 전체 로드맵 + FE/BE 병렬화 확장안에서 체크포인트-취소 경합 고아, 비-`Ready` 상태 창 닫힘 차단, `refs/heads/v3` 브랜치 경로 충돌, `bindings.ts` 생성 순서 역전 지적.
- **3차 검토 (`HOLD`, 2 P0)**: 재개용 `spec_version`/`spec_json` 영속화 누락 및 `Degraded`(생존 액터) 상태 종료 시 자원 기반 드레인·OS 잠금 유지 조건 지적.
- **4차 최종 검증 (`PASS / APPROVED`, 0 P0)**: 모든 P0 결함 해소 및 필수 테스트 #9/#10 반영 확인 후 최종 승인 완료.
