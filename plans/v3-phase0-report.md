# Sandcastle v3 — Phase 0 검증 보고서 (최종 · 2026-12-20)

> **검증 대상 바이너리 기준 커밋**: `1aa59bfdbf81c0bde0499fb01ab65020f1c739f8` (`v3` 브랜치)  
> **호스트 환경**: Microsoft Windows NT 10.0.26200.0 · Rust `1.99.1` · Node `v24.22.1` · pnpm `12.15.0` · Tauri `2.13.1` · WRY `0.58.2`  
> **Android 실기기**: Samsung Galaxy A34 (`SM-A346N`, Android 16 / API 36, `arm64-v8a`, WebView `com.google.android.webview` `159.0.8154.107`)  
> **최종 판정**: **PASS (Windows + Android 실기기 Phase 0 자격 게이트 전 항목 통과)** — Phase 1(도메인·IPC 경계 설계) 진입 준비 완료. (단, Android `onRenderProcessGone` 후킹은 WRY `0.58.2` 구조 제약으로 의도적 보류·문서화됨 — 5절 참고)

---

## 1. 최종 검증 바이너리 식별자 (Commit `1aa59bfd`)

모든 Windows·Android 자격 시험은 동일한 커밋(`1aa59bfd`)에서 빌드된 아래 릴리스 아티팩트(`panic = "unwind"`, `debug = 1`, `strip = false`)로 수행되었다.

| 아티팩트 | 용도 | `phase0-fault-inject` | SHA-256 |
|---|---|---|---|
| `target/phase0-release/sandcastle.exe` | Windows 일반 릴리스 | 미포함 (`false`) | `4E2F367440C1B9F9679EE5C58A0E47B41EFD19A45680B20B483E1A12018F2CFC` |
| `target/phase0-release/sandcastle.pdb` | Windows 일반 릴리스 심볼 | — | `CCA4AC79409F41759CFEC0143E3BA6E4B3859B0C997195D40D46112A5C3DDF20` |
| `target/phase0-soak/sandcastle.exe` | Windows 결함주입 소크 릴리스 | 포함 (`true`) | `9AA598FE69886DF35B5256690CC54CBCCF89C221A5B9D3D87149BA6C92D7C840` |
| `target/phase0-soak/sandcastle.pdb` | Windows 결함주입 소크 심볼 | — | `A2B3C1FD5007E6A14ECB6533636DA2FD8B182AEC47ADE91515FB5B90C1290F4B` |
| `target/phase0-android-release/app-arm64-release.apk` | Android arm64 일반 릴리스 | 미포함 (`libsandcastle_lib.so` `has_soak_driver=False`, 111.4 MB unstripped) | `EFEDF7A1B192120718B082E79039E4FA40FDA42F383604FD9FD555BA9E4E4E4E` |
| `target/phase0-android-soak/app-arm64-release.apk` | Android arm64 결함주입 소크 릴리스 | 포함 (`libsandcastle_lib.so` `has_soak_driver=True`, 112.5 MB unstripped) | `CB09A39E89CA5CD1DFE3B0974FBEE4DA5E9F4CB42DEBA65ED3544318B16348AA` |

---

## 2. 자동화 테스트 및 정적 검증 결과

| 검증 항목 | 결과 | 비고 |
|---|---|---|
| `cargo test --workspace` (기본) | **PASS (32/32)** | `sandcastle_lib` + `task-core` 단위(10,000건 대용량 `snapshot()` 3.75ms / `verify_invariants()` 0.10ms 회귀 포함) + `engine_tests` (실제 OS 자식 프로세스 크래시 포함) |
| `cargo test --workspace --features phase0-fault-inject` | **PASS (35/35)** | 소크 드라이버 단위·자식 프로세스 시험 3건 추가 통과 |
| `cargo test --release --manifest-path src-tauri/Cargo.toml --features phase0-fault-inject soak_driver::tests` | **PASS (3/3)** | 릴리스 프로필 워커 패닉·혼합 부하·강제종료 복구 |
| `cargo clippy --workspace --all-targets -- -D warnings` | **PASS (0 경고)** | 비테스트 코드 `clippy::unwrap_used`, `clippy::expect_used` deny 유지 |
| `committed_bindings_match_exported_contract` | **PASS (0 diff)** | `src/lib/bindings.ts` 자동 생성 완전 일치 (`SHA256: 6EE030A5...`) |
| `pnpm check` (`svelte-check` + `tsc`) | **PASS (0 오류, 0 경고)** | |
| `pnpm test:run` (Vitest) | **PASS (23/23)** | `src/lib/taskStore.test.ts` 18 + `src/App.test.ts` 5 |
| `scripts/soak/smoke-empty-shell.ps1` (Step 0C) | **PASS (4/4)** | 정상 5회, `Starting` 중 닫기, 초기화 실패 강등 셸, 이중 인스턴스 잠금 차단 |

---

## 3. Windows 패키지 빌드 외부 오라클 시험 결과 (`1aa59bfd`)

- **원본 JSON 리포트**: `target/phase0-windows-full-report.json`, `target/phase0-windows-renderer-report.json`

| 시험 항목 | 목표 | 실측 결과 | 상태 |
|---|---:|---|---|
| 패키지 시작 → `Ready` → 프론트 마운트 → DB PRAGMA 검증 → 정상 종료 | 100회 | **100 / 100 PASS** (`exit=0`, `cleanExit=true`, `panic.jsonl` 0건) | **PASS** |
| 릴리스 빌드 워커 패닉 격리 (`panic="unwind"`) | 1회 | **PASS** (`pid=5948`, `TASK_WORKER_PANIC`, `hasUnresolvedEffect=true`, 후속 태스크 완료, 불변식 통과, `exit=0`) | **PASS** |
| 작업 중 OS 강제 종료(`Stop-Process -Force`) → 재시작 → 복구·위험동의 거부·명시적 재개 | 20회 | **20 / 20 PASS** (`cleanExit=false` 보존, 자동 재실행 0건, 위험 미동의 거부, 명시적 재개 완료 및 불변식 통과) | **PASS** |
| 연속 혼합 부하 소크 (정식 30분 / 1,800초) | 1,800초 | **PASS** (`pid=13116`, `exit=0`, 총 **74,568건**: 완료 `24,856` · 워커 패닉 격리 실패 `24,856` · 취소 `24,856`, WebView2 `ProcessFailed` 0건) | **PASS** |
| 30분 소크 리소스 안정성 (워밍업 60s 이후 ~ 1,800s, 360샘플) | 누수 없음 | **핸들 `341 → 339` (변화 `-2`, 범위 `337~343`)**, **RSS `36.57 → 44.30 MiB` (변화 `+7.73 MiB`, 최고 `45.22 MiB`)** | **PASS** |
| Windows WebView2 렌더러 강제 종료(`ProcessFailed` 발동) 실측 | 1회 | **PASS** (호스트 `pid=7608`, 렌더러 `pid=3492` 강제 종료 후 호스트 생존, `logs/webview.jsonl`에 `kind=1, reason=3, exitCode=-1` 1건 기록, 정상 종료 `exit=0`, `cleanExit=true`) | **PASS** |

---

## 4. Android 실기기(`SM-A346N`, Android 16 / API 36) 패키지 시험 결과 (`1aa59bfd`)

- **원본 JSON 리포트**: `target/phase0-android-full-report.json`
- **실행 스크립트**: `scripts/soak/run-android-soak.ps1` (검증 완료 후 `stay_on_while_plugged_in=0` 원복 및 일반 릴리스 APK 재설치 확인)

| 시험 항목 | 목표 | 실측 결과 | 상태 |
|---|---:|---|---|
| 패키지 콜드 스타트 → `Ready` → 프론트 마운트 → DB PRAGMA 검증 → `am force-stop` | 100회 | **100 / 100 PASS** | **PASS** |
| 백그라운드(Home) → 포그라운드 전환 (프로세스 생존 & 중복 초기화 방지) | 1회 | **PASS** (`same pid=32157`, `readyCount=1`) | **PASS** |
| 실제 설정 변경(`font_scale`)에 의한 Activity 재생성 (프로세스 사망 없이 재부착) | 1회 | **PASS** (`same pid=32157`, `distinctActivityIds=2`, `onDestroy(isChangingConfigurations=true)` 확인, `readyCount=1`, WebView 프론트 재마운트 `2회`, `ApplicationExitInfo` 15건 수집) | **PASS** |
| 릴리스 빌드 워커 패닉 격리 (`panic="unwind"`) | 1회 | **PASS** (`TASK_WORKER_PANIC`, `hasUnresolvedEffect=true`, 후속 태스크 완료, 불변식 통과) | **PASS** |
| 작업 중 확인된 프로세스 사망(`am force-stop`) → 재시작 → 복구·위험동의 거부·명시적 재개 | 20회 | **20 / 20 PASS** (`cleanExit=false` 확인, 복구·위험 미동의 거부·명시적 재개 완료) | **PASS** |
| 연속 혼합 부하 소크 (정식 30분 / 1,800초) | 1,800초 | **PASS** (단일 `pid=11764` 30분 무중단 생존, 총 **83,094건**: 완료 `27,698` · 워커 패닉 격리 실패 `27,698` · 취소 `27,698`) | **PASS** |
| 30분 소크 메모리 안정성 (`dumpsys meminfo`, 워밍업 60s 이후 ~ 1,798s, 114샘플) | 안정 유지 | **TOTAL PSS `192.47 → 207.35 MiB` (변화 `+14.88 MiB`, 범위 `191.02~215.76 MiB`, 크래시/ANR 0건)** | **PASS** |

---

## 5. Phase 0 수행 중 실제 발견·수정된 결함 및 의도적 제약 문서화

1. **동시성·수명주기 P0 결함 4건 발견 및 수정 (`9297010b`, GPT Astra 6.3 검토·수정)**:
   - 취소/종료 시 워커 핸들 등록 레이스 창, `pump_queue` wake-up 누락, `interrupt_all_nonterminal()` 에러 무시, 타임아웃 후 지연 초기화 시 `InstanceLock` 조기 해제 문제를 회귀 테스트 5건과 함께 해결.
2. **Windows 첫 30분 소크 중 실측된 O(N²) 스케일링 결함 발견 및 수정 (`1aa59bfd`, GPT Astra 6.3 수정)**:
   - 약 40,000건 누적 시점(`t = 1,201s`)에 `TaskRepo::snapshot()`의 전체 행 N+1 조회와 `verify_invariants_in_tx()` 풀스캔이 단일-라이터 `DbActor`를 10초 이상 블로킹하는 병목을 포착.
   - `MAX_SNAPSHOT_TASKS = 200`(모든 non-terminal 태스크 + 최신 완료 태스크) 2-쿼리 벌크 조회 + 4종 partial/covering 인덱스로 교체하여 디버그 10,000건 기준 `snapshot()` **493.14ms → 3.75ms**, `verify_invariants()` **2.76ms → 0.10ms** 달성. 이후 Windows(74,568건)와 Android(83,094건) 30분 소크 모두 무지연 통과.
3. **Android `WebViewClient.onRenderProcessGone` 스파이크 결과 (의도적 보류)**:
   - WRY `0.58.2`가 `onWebViewCreate` 이후에 최종 `RustWebViewClient`를 설치하고 IPC 브릿지가 해당 구체 클라이언트를 직접 참조하므로, 임의 래핑 시 Tauri IPC 파손 위험이 있음. `WebViewClient`는 건드리지 않기로 확정하고, Android 프로세스 종료 사유는 API 30+ `ApplicationExitInfo` (`logs/android_exit_info.jsonl`)와 Activity 브레드크럼(`logs/android_lifecycle.jsonl`)으로 관측한다.
4. **v2-core 과거 강제 종료 원인에 대한 정직한 고지**:
   - 본 Phase 0 보고서는 **v3 최소 셸과 `task-core` 엔진이 Windows 및 Android 16 실기기에서 강제 종료·메모리/핸들 누수 없이 안정 동작함**을 직접 실증하며, 과거 `v2-core`에서 발생했던 강제 종료의 근본 원인을 추측·단정하지 않는다.
