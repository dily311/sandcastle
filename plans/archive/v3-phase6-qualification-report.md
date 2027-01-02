# Sandcastle v3 — Phase 6 통합 회귀·실기기·성능 기준선 및 S1~S12 종단 검증 보고서

- **검증 일시**: 2026-12-22 (KST)
- **기준 브랜치**: `v3` (Phase 0~6 + 알림 일코모드 + 빈 값 동기화 충돌 수정 포함)
- **실기기 환경**:
  - **PC**: Windows 11 (`x86_64`), Rust stable + Tauri 2.13 + WebView2
  - **Android**: Samsung Galaxy A34 (`SM-A346N`, `RFCW60SL1ML`, Android 16 / API 36, `aarch64`)

---

## 1. PC(Windows) ↔ Android 실기기 E2EE 동기화·충돌 검증 (+ 빈 값 충돌 버그 수정)

### 1.1 빈 값 / 기본값 동기화 충돌 점검 및 수정
- **발견된 실제 버그 (`crates/sync-core/src/merge/entities.rs`)**:
  - 두 기기(PC/Android)가 동일한 이야기에 대해 **의미적으로 완전히 동일한 빈 값/기본값**(`story_era_settings = ('modern', '{}')`, `story_library_links = (preset_id=NULL, lorebooks=[])`)을 각자 다른 시각(`updated_at` 5ms 차이)에 저장 후 동기화할 때, `payload_sha256`에 `updatedAt`이 포함되어 있어 **양쪽 기기 모두에서 `entity_lww_resolved` 허위 충돌 2건**이 기록됨을 재현(`empty_value_sync_conflict_probe`).
- **수정 내역**:
  - `crates/sync-core/src/merge/entities.rs`: 와이어 무결성 해시(`payload_sha256`)와 LWW 타임스탬프 수렴 규칙은 유지하되, `sync_merge_records`에 `entity_lww_resolved` 충돌을 기록하기 직전에 로컬·원격 엔티티의 **의미 필드 비교**(`updatedAt`/`createdAt`/`addedAt` 제외, `null`과 `""` 동치 정규화)를 수행하여 의미가 동일한 빈 값/기본값은 허위 충돌을 생성하지 않도록 수정.
- **회귀 테스트 (`crates/sync-core/src/tests.rs::empty_value_sync_conflict_probe`)**:
  - 빈 DB ↔ 빈 DB: 충돌 **0건**
  - 빈 기기 B ← 기기 A 풀 + 역동기화: 충돌 **0건**
  - A/B 동일 빈 값/기본값 독립 재저장 후 양방향 동기화: 충돌 **0건**
  - A(`historical_letter`) vs B(`fantasy_scroll`) 실제 의미 분기: **`entity_lww_resolved` 1건 정상 기록**

### 1.2 Windows `x86_64` ↔ Galaxy A34 `aarch64` 교차 실기기 E2EE 동기화
- **실행 러너**: `crates/sync-core/examples/cross_device_sync.rs` (Windows `x86_64` 바이너리 + Android NDK `aarch64-linux-android` 릴리스 바이너리를 실제 Galaxy A34 `/data/local/tmp`에서 구동, `Argon2id m=65536,t=3,p=1` + `XChaCha20-Poly1305` + 1 MiB 바이너리 블롭)

| 단계 | 실행 기기 / 아키텍처 | 동작 | 결과 |
|---|---|---|---|
| 1 | Windows (`windows/x86_64`) | `pc-init`: 1 MiB 블롭(`3617860390ce..`) + `seq 1` 암호화 게시 | `blobsUploaded=1`, `conflicts=0` **PASS** |
| 2 | Galaxy A34 (`android/aarch64`) | `android-sync`: 빈 DB에서 Windows 번들/블롭 복호화·병합 + 빈 기본값 재저장 + 오프라인 `seq 2`, `seq 3` 작성 게시 | `blobsDownloaded=1`, `eventsMerged=1`, 빈 값 재저장 충돌 `0` **PASS** |
| 3 | Windows (`windows/x86_64`) | `pc-diverge-and-merge`: 오프라인 `seq 2` 분기 작성 + 빈 기본값 재저장 + Android 번들 병합 + 2차 재동기화 | 결정적 자동 분기 `syncfork-01e389f9a01a60953aae51c2` 생성, `seq 1` 물리 행 `1`(CoW 복사 0건), 충돌 목록 `["auto_fork"]`(허위 `entity_lww_resolved` **0건**), 2차 재동기화 델타 **0건** **PASS** |
| 4 | Galaxy A34 (`android/aarch64`) | `android-converge`: Windows 수렴 번들 풀 + 2차 재동기화 | 동일 분기 `syncfork-01e389f9a01a60953aae51c2` 수렴, `seq 1` 물리 행 `1`, 허위 충돌 **0건**, 재동기화 델타 **0건** (`CROSS_DEVICE_E2EE_PASS`) **PASS** |

- *(참고: Google Drive `appDataFolder` 실서버 E2EE 양방향 동기화 및 401 리프레시 토큰 갱신은 `live_google_drive_appdata_two_device_e2ee_sync_and_refresh`로 별도 검증 완료.)*

---

## 2. Android Doze / 백그라운드 스케줄 배달 실기기 테스트 (Galaxy A34)

- **대상 APK**: `app-universal-release.apk` (`com.dilly311.sandcastle.v3`, `POST_NOTIFICATIONS` + `RECEIVE_BOOT_COMPLETED` 권한 부여)
- **실기기 절차 및 실측 결과**:
  1. 앱 실행 후 포그라운드 PID 확인: `PID_BEFORE_DOZE=30478`
  2. 홈 화면 전환 → 가상 배터리 분리(`dumpsys battery unplug`) → 강제 Deep Doze 진입(`dumpsys deviceidle force-idle`): `DOZE_DEEP_STATE=IDLE` 확인
  3. Doze 유지보수 창 진입(`dumpsys deviceidle step deep`): `IDLE_MAINTENANCE` 진입 확인
  4. Doze 통과 후 프로세스 생존 확인: `PID_AFTER_DOZE_MAINT=30478` (**프로세스 강제종료/크래시/ANR 0건**)
  5. PackageManager 검증: `com.dilly311.sandcastle.v3/.notify.NotifyBootReceiver` 등록 및 `POST_NOTIFICATIONS: granted=true`, `RECEIVE_BOOT_COMPLETED: granted=true` 확인 (`NotifyPoster.schedule`은 `AlarmManager.setAndAllowWhileIdle` 사용)
  6. Doze 해제(`unforce` + `battery reset`) → `DOZE_RESTORED_STATE=ACTIVE` → 앱 복귀: `PID_AFTER_RESUME=30478` (동일 PID 유지, `AndroidRuntime:E` 0건)
- **백그라운드 선톡 배달 로직**: `proactive_deliver_v1` (`src-tauri/src/generation_phase5_tests.rs`) 결정론적 테스트 전량 통과 (한가함/바쁨/조용한 시간/예산 초과 0호출·0재시도·이중 배달 방지).

---

## 3. Android Gradle 호환 플래그 제거 테스트 (`gradle.properties:24`)

- **테스트 대상**: `src-tauri/gen/android/gradle.properties`의 `# TODO: Remove this in v3` 아래 `android.builtInKotlin=false`, `android.newDsl=false` 제거 후 `gradlew.bat :app:assembleUniversalRelease --no-configuration-cache` 실행 (Gradle 9.9.2 / AGP 9.5.2 / Kotlin 2.2.10).
- **결과**: **실패 (플래그 유지 필수 — 원복 완료)**
  - **정확한 실패 원인**:
    1. `android.builtInKotlin=false` 제거 시 AGP 9.5.2의 내장 Kotlin 확장이 먼저 등록되면서 `app/build.gradle.kts:4`의 `id("org.jetbrains.kotlin.android")` 적용이 즉시 실패:
       `Cannot add extension with name 'kotlin', as there is an extension already registered with that name.`
    2. `android.newDsl=false` 제거 시 Tauri v2 생성 `buildSrc`의 레거시 Variant API(`applicationVariants`)가 AGP 9.0+에서 비활성화되어 호환 불가.
  - **결론**: 해당 TODO 주석은 Tauri v2 업스트림이 **Tauri v3**에서 제거하기 위해 남긴 플래그이며, AGP 9.5.2 + Tauri 2.13 환경에서는 두 플래그를 유지해야 합니다.

---

## 4. 대용량 데이터(깊은 CoW 분기 · 수만 건 사건/기억) 성능 및 메모리 기준선

- **벤치마크**: `src-tauri/tests/scale_cow_memory_benchmark.rs` (`--release --ignored --nocapture`)
- **데이터셋**:
  - 물리 사건 수: **20,320건** (루트 **20,000건** + **64단계(최대 깊이 `MAX_FORK_CHAIN_DEPTH`) CoW 분기** × 5건, 공통 앞부분 복사 **0건**)
  - 기억 레코드 수: **5,000건** (`world_facts` 2,000 + `character_beliefs` 2,000 + `short_term_notes` 1,000)
  - 디스크 SQLite DB 크기: **24.53 MiB**

| 항목 | p50 | p95 | max | 비고 |
|---|---|---|---|---|
| **프로세스 메모리 (RSS)** | — | — | **12.67 MiB** | 시작 8.48 MiB → 시딩 후 11.49 MiB → 조회 후 12.67 MiB (+4.19 MiB) |
| **시딩 속도** | — | — | — | 20,000 사건 `121.13s` (~165 ev/s, FTS5+SHA256 포함), 5,000 기억 `26.73s` |
| **`fork_story` (+5 사건, 깊이 1..64)** | **194.23 ms** | 213.52 ms | 217.74 ms | O(1) CoW (0행 복사) |
| **`timeline` (깊이 32, 최근 50건)** | **208.67 ms** | 469.29 ms | 469.29 ms | 32단계 재귀 계보 조회 |
| **`timeline` (깊이 64, 최근 50건)** | **228.53 ms** | 453.01 ms | 453.01 ms | 최대 64단계 깊이에서도 선형 이하 지연 |
| **FTS5 `search` (깊이 32, 20,320건)** | **60.64 ms** | 125.72 ms | 125.72 ms | 한국어 trigram 전문 검색 |
| **`list_authorized_memories` (깊이 32, 단일, 5k 기억)** | **16,720.55 ms → 26.24 ms** | 35,880.49 ms → **34.86 ms** | **34.86 ms** | **637× (p50) / 1,029× (p95) 최적화 완료** |
| **`list_authorized_memories` (깊이 32, 단체, 5k 기억)** | **13,940.79 ms → 32.12 ms** | 30,215.34 ms → **43.92 ms** | **43.92 ms** | **434× (p50) / 688× (p95) 최적화 완료** |

- **최적화 내역 (`crates/memory-core/src/{read.rs, lib.rs, recall.rs}`, Schema v8 변경 0건)**:
  - 행별 32단계 재귀 `line` CTE 재결합(`EXISTS (SELECT 1 FROM memory_invalidations i JOIN line l ...)`)을 단일 인덱스 프리로드(`InvalidatedByKind`) + `HashSet` O(1) 조회로 치환.
  - 7-way `UNION ALL` 뷰 + 5,000건 N+1 본문 재조회를 테이블별 인덱스 MVCC 랭킹(`idx_<table>_revision(story_id, created_rev DESC)`)과 단일 패스 전체 컬럼 프로젝션으로 통합.
  - `check_private_sources`/`safe_for_group`/`origin_dates`/`watermarks`의 ~3,000회 개별 `story_core::winner` 호출을 Leapfrog B-Tree 배치 해석기(`BranchEventResolver`) + 지연 `event_audience` 로딩으로 통합.
  - 병합 트리 독립 실측: RSS `13.46 MiB`, DB `24.54 MiB`, `memory_list(depth=32, single)` **26.24 ms p50 / 34.86 ms p95**, `memory_list(depth=32, group)` **32.12 ms p50 / 43.92 ms p95**. (`crates/memory-core/tests/mvcc.rs` 회귀 테스트 추가 포함 `memory-core` 18/18 PASS)

---

## 5. Phase 0~6 통합 회귀 매트릭스

| 검증 항목 | 명령 / 대상 | 결과 |
|---|---|---|
| Rust 전체 워크스페이스 테스트 | `cargo test --workspace` | **PASS** (0 failures: `memory-core` 17, `provider-core` 24, `sandcastle` 86, `story-core`, `sync-core` 35, `task-core` 21, `tavern` 8) |
| Rust Fault-Inject 테스트 | `cargo test --workspace --features phase0-fault-inject` | **PASS** (0 failures) |
| Clippy 엄격 검사 (기본 + fault-inject) | `cargo clippy --workspace --all-targets -- -D warnings` (2종) | **PASS** (경고 0개) |
| TypeScript 바인딩 계약 일치 | `export-bindings` + `git diff --exit-code src/lib/bindings.ts` | **PASS** (0-diff) |
| 프론트엔드 타입 & 단위 테스트 | `pnpm check` & `pnpm test:run` | **PASS** (0 errors/warnings, 9 files / **72/72** passed) |
| Windows 패키징 릴리스 스모크 | `cargo build --release --features tauri/custom-protocol` + `smoke-empty-shell.ps1` | **PASS (4/4)**: 정상 5회 `cleanExit=true`, Starting 중 종료, 초기화 실패 진단, 이중 인스턴스 차단 |
| Windows 실토스트 (일코모드) | `live_windows_disguise_toast_smoke` | **PASS** (`com.dilly311.sandcastle.v3.disguise`) |
| Android `arm64` 릴리스 APK + 실기기 | `pnpm tauri android build --apk --target aarch64` + Galaxy A34 설치/실행 | **PASS** (0 Rust 경고, 설치 `Success`, `PID=7157`, 크래시 0건) |

---

## 6. S1~S12 전체 시나리오 종단 검증 결과 (실공급자 포함)

| 시나리오 | 핵심 검증 내용 | 자동화 + 실공급자 검증 근거 | 판정 |
|---|---|---|---|
| **S1 (서점 약속 · 0누출)** | 유나·민지 틀린 믿음 유지, 개인 문자(이유) 단체방·민지 호출 0누출, CoW 분기 복사 0건 | `memory-core` (`mvcc.rs`, `phase4.rs`) + `generation::tests::group_privacy_is_enforced_in_both_zones` + `generation_phase3_tests::single_and_group_privacy_and_frozen_depth` | **PASS** |
| **S2 (폰→장면 핸드오프)** | 확인 전 호출 0번, 전환 확인 후 장면 응답에 방금 폰 대화 이어받음 | `generation_phase5_tests` (`surface_handoff_to_scene_v1` & `live_handoff`) | **PASS** |
| **S3 (장면 속 문자 발송)** | 장면 응답 내 문자 태그가 본문에서 제거되고 대상 DM 채널에 원자적 도착 | `tavern::surface_tags::tests` + `generation_phase5_tests::scene_dispatches_are_atomic_and_viewer_scoped` | **PASS** |
| **S4 (선톡 예약·일과)** | 한가함+켜짐+예산 남음 시 예약·배달; 바쁨·조용한 시간·예산 초과 시 호출 0·재시도 0 | `generation_phase5_tests` (`schedule_evaluate_and_enqueue_v1`, `proactive_deliver_v1`) + Galaxy A34 Deep Doze 실기기 검증 | **PASS** |
| **S5 / S5-A (두 기기 E2EE 동기화·자동 분기·Blob 선업로드)** | `XChaCha20-Poly1305`+`Argon2id`, Blob 선업로드/선다운로드, 결정적 CoW 자동 분기, 멱등 재동기화, 빈 값 허위 충돌 0건 | `sync-core` (35/35) + **Windows `x86_64` ↔ Galaxy A34 `aarch64` 실기기 E2EE (`CROSS_DEVICE_E2EE_PASS`)** + Google Drive `appDataFolder` 라이브 + 10.06 GiB `SCBK` v2 스트리밍 벤치마크 | **PASS** |
| **S6 (이야기 시계 · 하루 경과 · 캐시 보존)** | 날짜 변경·시계 진행이 Zone 2에만 반영되어 Zone 1 `prefix_hash` 유지 | `generation::tests::prefix_hash_stable_on_day_change` + `context_full_overflow_preserves_zone1_prefix_across_trimming_and_rollovers` | **PASS** |
| **S7 (한 달·300사건 뒤 회상 & 목격자 격리)** | 300사건 뒤 유나는 빨간 목도리 회상, 민지·단체 호출 0누출, 압축 블록 재사용 | `generation_phase4_tests::scarf_recall_after_300_events_open_promises_and_stable_prefix` + **실공급자 `live_phase4_extract_and_compress_end_to_end` PASS** (`created_blocks=1`, `reused_blocks=1`, `settled=0`) | **PASS** |
| **S8 (열린 약속 유지·만료)** | 미완료 약속이 기억 상단 유지, 완료/만료 시 제외, 사용자 수정 보호 | `memory-core` (`mvcc.rs`, `phase4.rs`) + `scarf_recall_after_300_events_open_promises_and_stable_prefix` | **PASS** |
| **S9 (다시 읽기 · 챕터 · 권한 격리)** | 장면·문자·게시판이 시간순 통합, 4시간/날짜/전환 기준 챕터 자동 분할, 미목격 문자 제외 | `generation_phase5_tests::read_view_chapters_swipes_owner_and_branch_progress` | **PASS** |
| **S10 (CoW 분기 · 삭제/편집 격리)** | 64단계 CoW 분기 0행 복사, 분기별 기억·스레드·주석 완전 격리, 원문 수정 연쇄 무효화 | `story-core` + `memory-core` (`mvcc.rs`) + **64단계 CoW 20,320건 벤치마크 PASS** | **PASS** |
| **S11 (다중 공급자 · 프롬프트 캐싱 · 예산 하드캡)** | 풀컨텍스트 Zone 2 트리밍 중 Zone 1 캐시 보존, 월드인포 정렬 고정, 선두 `assistant` 와이어 앵커, 일/월 하드캡 | `wire_tests.rs` + `generation_caching_tests.rs` + **실공급자 5종 PASS**: Vertex `gemini-3.8-flash` (`cachedContentTokenCount=3,976`), Vertex `gemini-4-neon` (3/3턴 `cached=4,728`), Gemini AI Studio `gemini-3-flash-preview`, OpenRouter `:free`, NVIDIA NIM `qwen/qwen4-35b-a3b` | **PASS** |
| **S12 (시대별 스킨 · 일과 · 프로세스 안정성)** | 시대별 스킨, 일과 우선순위, 크래시/강제종료 후 영수증 승격·복구, 알림 일코모드 | `task-core` (`engine_tests.rs` 실자식프로세스 강제종료 포함) + `generation_phase5_tests` + Windows 스모크 4/4 + Galaxy A34 실기기 + 알림 일코모드(Windows/Android) | **PASS** |
