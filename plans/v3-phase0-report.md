# Sandcastle v3 — Phase 0 검증 보고서 (진행 기록 · 2026-12-20)

> **기준 커밋**: `9297010bc9f0728dc999e0a39cb29cfd57721b9e` (`v3` 브랜치; `scripts/soak/run-phase0-soak.ps1`의 PowerShell null 처리 1줄 수정 후 실행)  
> **플랫폼 환경**: Microsoft Windows NT 10.0.26200.0 · Rust `1.99.1` · Node `v24.22.1` · pnpm `12.15.0` · Tauri `2.13.1`  
> **판정 상태**: **Windows 핵심 자동·패키지 시험 통과 (부분 완료)** — Windows 30분(1,800초) 장기 소크·렌더러 강제종료 시험 및 **Android 실기기 APK 전체 시험은 미실행(`UNVERIFIED`)**으로, Phase 0 최종 통과 처리하지 않음.

---

## 1. 자동화 테스트 및 정적 검증 결과

| 검증 항목 | 결과 | 비고 |
|---|---|---|
| `cargo test --workspace` (기본) | **PASS (27/27)** | `sandcastle_lib` 9 + `task-core` 단위 8 + `engine_tests` 10 (실제 OS 자식 프로세스 크래시 4건 포함) |
| `cargo test --workspace --features phase0-fault-inject` | **PASS (30/30)** | 소크 드라이버 단위·자식 프로세스 시험 3건 추가 통과 |
| `cargo test --release --manifest-path src-tauri/Cargo.toml --features phase0-fault-inject soak_driver::tests` | **PASS (3/3)** | 릴리스 프로필 워커 패닉·혼합 부하·강제종료 복구 |
| `cargo clippy --workspace --all-targets -- -D warnings` (기본 & 피처) | **PASS (0 경고)** | 비테스트 코드 `clippy::unwrap_used`, `clippy::expect_used` deny 적용 |
| `committed_bindings_match_exported_contract` | **PASS (0 diff)** | `src/lib/bindings.ts` 자동 생성 일치 확인 |
| `pnpm check` (`svelte-check` + `tsc`) | **PASS (0 오류, 0 경고)** | |
| `pnpm test:run` (Vitest) | **PASS (23/23)** | `src/lib/taskStore.test.ts` 18 + `src/App.test.ts` 5 |
| `pnpm build` (Vite) | **PASS (258ms)** | `dist/` 번들 생성 |
| `scripts/soak/smoke-empty-shell.ps1` (Step 0C) | **PASS (4/4)** | 정상 5회, `Starting` 중 닫기, 초기화 실패 강등 셸, 이중 인스턴스 잠금 차단 |

---

## 2. Windows 패키지 빌드 외부 오라클 시험 결과

- **일반 배포용 릴리스 바이너리**: `target\phase0-release\sandcastle.exe` (매칭 `.pdb` 확인, `phase0-fault-inject` 미포함)
- **결함 주입 테스트용 릴리스 바이너리**: `target\phase0-soak\sandcastle.exe` (매칭 `.pdb` 확인, `--features phase0-fault-inject`)
- **원본 JSON 리포트**: `target\phase0-windows-soak-report.json`

| 시험 항목 | 목표 | 실측 결과 | 상태 |
|---|---:|---|---|
| 패키지 시작 → `Ready` → 프론트 마운트 → DB PRAGMA 검증 → 정상 종료 | 100회 | **100 / 100 PASS** (`exit=0`, `cleanExit=true`, `panic.jsonl` 0건) | **PASS** |
| 릴리스 빌드 워커 패닉 격리 (`panic="unwind"`) | 1회 | **PASS** (`TASK_WORKER_PANIC`, `hasUnresolvedEffect=true`, 후속 작업 완료, 불변식 통과, `exit=0`) | **PASS** |
| 작업 중 OS 강제 종료(`Stop-Process -Force`) → 재시작 → 복구·위험동의 검증·명시적 재개 | 20회 | **20 / 20 PASS** (강제종료 직후 `cleanExit=false` 확인, 자동 재실행 0건, 위험 미동의 거부, 명시적 재개 완료 및 불변식 통과) | **PASS** |
| 연속 혼합 부하 소크 (60초 예비 검증) | 60초 | **PASS** (총 **2,130건** 처리: 완료 710 · 실패/패닉 710 · 취소/중단 710, WebView2 `ProcessFailed` 0건, 핸들 `345 → 343` 누수 0, RSS `32.59 → 39.68 MiB`, `exit=0`) | **PASS (예비)** |
| 연속 혼합 부하 소크 (정식 30분 / 1,800초) | 1,800초 | 미실행 | **PENDING** |
| Windows WebView2 렌더러 강제 종료(`ProcessFailed` 발동) 실측 | 1회 | 어댑터 부착 확인됨, 렌더러 강제 종료 주입 미실행 | **PENDING** |

---

## 3. Android 실기기 검증 상태

- 연결된 기기 확인 (`adb devices`): 연결된 기기 없음 (`0 devices`).
- `src-tauri/gen/android` 재초기화 (`com.dilly311.sandcastle.v3`), debug/release APK 빌드, 시작/종료 100회, 강제 종료 복구 20회, 30분 연속 소크, 백그라운드(`Suspended`)/복귀(`Resumed`), Activity 재생성 vs 프로세스 사망 구분 및 `ApplicationExitInfo` / `onRenderProcessGone` 실측: **미검증 (`UNVERIFIED`)**.

---

## 4. 미해결 항목 및 정식 게이트 완료 명령

1. **Windows 30분 정식 소크 실행 명령**:
   ```powershell
   powershell -ExecutionPolicy Bypass -File "scripts\soak\run-phase0-soak.ps1" -ReleaseExe "target\phase0-release\sandcastle.exe" -SoakExe "target\phase0-soak\sandcastle.exe" -RestartCycles 100 -HardKillCycles 20 -MixedSoakSeconds 1800
   ```
2. **Android 실기기 연결 후**: `pnpm tauri android init` → `com.dilly311.sandcastle.v3` APK 빌드 및 실기기 소크 수행 후 이 보고서를 갱신한다.
3. **v2 강제 종료 원인 주의**: 본 Phase 0 결과는 v3 최소 셸과 Task 엔진의 안정성을 증명하며, 과거 v2-core 강제 종료의 근본 원인을 단정하지 않는다.
