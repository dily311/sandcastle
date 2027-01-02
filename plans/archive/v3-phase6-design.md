# Sandcastle v3 — 6단계 상세 설계: E2EE 두 기기 동기화·통합 백업/복원·최종 릴리스 검증

> **상태**: 확정 (GPT 아스트라 6.3 최종 P0 검토 통과 — Rev 16, P0 0건)  
> **기준 커밋**: `7e06d77c` (`v3` 브랜치, 0~5단계 100% 통과)  
> **영문 정본 계약서**: `plans/archive/v3-phase6-contract.md`

---

## 1. 목표 및 범위 (S5, S5-A, 통합 백업/복원, S1~S12 최종 검증)

6단계는 v3의 마지막 코어 단계로, PC와 Android 두 기기 간 **종단간 암호화(E2EE) 동기화**와 **통합 백업/복원**, 그리고 **전체 시나리오(S1~S12) 최종 검증**을 완성한다.

1. **신규 순수 Rust 크레이트 `crates/sync-core`** (Tauri 비의존, Windows/Android 공용):
   - **E2EE 암호화 (`XChaCha20-Poly1305` + `Argon2id`)**:
     - 사용자 동기화 비밀번호 + 16바이트 랜덤 솔트 → `Argon2id`(`m=65536 KiB`, `t=3`, `p=1`) 32바이트 마스터 키 유도.
     - 용도별 도메인 분리 서브키(`k_bundle`, `k_blob`, `k_backup`, `k_check`) 및 `Zeroizing` 메모리 소거.
     - 모든 암호화 객체에 24바이트 CSPRNG 논스와 정규 경로 기반 AAD(`sandcastle-e2ee-v1:<kind>:<canonical_name>`)를 바인딩하여 객체 치환·재전송 공격을 차단.
     - `meta/sync_meta.json`의 KDF 파라미터 하한 검증(다운그레이드 차단) 및 AEAD 키 검증 센티넬(`SYNC_PASSPHRASE_MISMATCH` 조기 탐지).
   - **저장소 어댑터 (`SyncTarget`)**:
     - `FolderTarget`: 사용자 지정 폴더 하위 `sandcastle-sync/` (`meta/`, `devices/`, `blobs/`)에 임시파일+`sync_all`+원자적 rename으로 저장.
     - `GoogleDriveTarget`: Google Drive v3 `appDataFolder` 전용(고정 HTTPS 호스트 allowlist, OAuth2 refresh token은 OS `SecretStore`에만 저장, 401 자동 갱신 1회, 8 MiB resumable chunked upload, 테스트용 엔드포인트 주입은 `#[cfg(test)]` 전용).
   - **Blob 선업로드 / 선다운로드 보장 (`S5-A`)**:
     - 푸시 순서: 모든 `required_blobs`를 `blobs/<sha256>`로 암호화 선업로드·검증 완료 후에만 `devices/<device_id>.scsync` 게시(중단·실패 시 불완전 참조 게시 0건).
     - 풀 순서: 원격 번들 복호화 후 모든 `required_blobs`를 선다운로드·복호화·`SHA-256` 검증하여 `<data_dir>/blobs/<sha256[0..2]>/<sha256>`에 스테이징 완료 후에만 단일 트랜잭션 병합.
   - **`uid` / `rev` / `base_rev` 멱등 병합 및 결정적 자동 분기 (`S5`, `S5-A`)**:
     - 동일 `(story_id, seq)`에 서로 다른 `uid`가 충돌하면 결정적 분기 ID(`syncfork-<24hex>`)로 **공통 앞부분(`1..=k-1`)을 복사하지 않는 CoW 자식 분기** 생성(`k == 1`인 경우 결정적 형제 루트 생성).
     - 원래 이야기는 로컬 기록 그대로 유지, 분기 이야기는 `공통 앞부분(CoW 상속) + 원격 나머지 사건`으로 구성.
     - 동일 번들을 몇 번 다시 받아도 변화 0건(완전 멱등), 그리고 분기 이후 원격 기기가 같은 이야기에 후속 사건(`k+1`, …)을 이어 써서 다시 동기화하면 기존 자동 분기 `F`로 자연스럽게 이어 붙임.
     - 동일 `uid`의 정상 후속 수정(`R.rev > L.rev && R.base_rev == Some(L.rev)`)은 `EventMutationHook`을 호출하며 제자리 fast-forward 적용(Phase 4 기억 무효화 정합성 유지).
     - 동일 `uid`의 동시 상충 수정(`R.base_rev != Some(L.rev)`)은 어느 쪽도 유실하지 않고 결정적 충돌 분기 및 `sync_merge_records` 기록 생성.
2. **스키마 마이그레이션 `0008_sync_backup_v1.sql` (`crates/story-core`)**:
   - `sync_device_config` (싱글톤 기기 ID, 타깃 설정, **비밀값은 `secret_ref`만 저장**), `sync_blobs`, `sync_remote_blobs`, `sync_applied_bundles`, `sync_merge_records`, `sync_job_receipts`.
   - `v1..v7 → v8` 업그레이드 시 자동 사전 `VACUUM INTO` 백업 및 무결성 검증.
3. **통합 백업 / 검사 / 복원 (`SCBK` v1 포맷)**:
   - 단일 일관성 읽기 트랜잭션 스냅샷 + 로컬 블롭을 정규 JSONL 스트림 + SHA-256 매니페스트 단일 파일(`.scbackup`, 선택적 `XChaCha20-Poly1305` 암호화)로 원자 내보내기.
   - API 키·OAuth 토큰·동기화 비밀번호 등 모든 OS 키링 비밀은 백업에서 원천 배제(`secret_ref = null`).
   - 복원 전 전체 SHA-256 무결성 검증 + 자동 사전 안전 백업(`story-pre-restore-<epoch>.db`) 생성 + `'merge'`(비파괴 멱등 병합) 및 `'replace'`(활성 Task 차단 + FK 안전 초기화 + `PRAGMA foreign_key_check`) 지원.
4. **동결 IPC v1 (10개 커맨드) + `sync_run_v1` TaskExecutor**:
   - `sync_get_status_v1`, `sync_configure_v1`, `sync_start_v1`, `sync_list_conflicts_v1`, `sync_resolve_conflict_v1`, `blob_put_v1`, `blob_get_v1`, `backup_export_v1`, `backup_inspect_v1`, `backup_restore_v1`.
   - `SyncRunExecutor` (`task_type = "sync_run_v1"`, `scope_key = "sync:global"`)를 Phase 0 `TaskManager` + `AttemptFinalizeCoordinator` + `sync_job_receipts`에 통합.

---

## 2. 병렬 작업 분담 (Stage A → Stage B → Stage C)

| 트랙 | 담당 | 소유 범위 | 검증 기준 |
|---|---|---|---|
| **Stage A (계약 동결)** | 지휘자 (Antigravity) | `plans/archive/v3-phase6-contract.md`, `plans/contracts/phase6-v1.fixtures.json`, `src-tauri/src/ipc/phase6_contract.rs`, `phase6_commands.rs`, `src/lib/bindings.ts` | GPT 아스트라 6.3 P0 0건 승인 + `export-bindings` 0-diff + 골든 픽스처 통과 |
| **Stage B 백엔드** | GPT 아스트라 6.3 | `Cargo.toml`, `crates/sync-core/**`, `crates/story-core/**`, `src-tauri/**` | `cargo test --workspace`, `--features phase0-fault-inject`, `clippy -D warnings` 0경고, `bindings.ts` 0-diff |
| **Stage B 테스트 프론트** | Gemini Helium | `src/lib/ipc/phase6Mock.ts`, `src/lib/phase6Store.svelte.ts`, `src/lib/components/SyncBackupTab.svelte`, `src/lib/phase6Store.test.ts`, `src/App.svelte`, `src/App.test.ts` | `pnpm check` 0오류, `pnpm build`, Vitest 전량 통과 |
| **Stage C 수직 통합 & 최종 릴리스 검증** | 지휘자 (Antigravity) | `v3` 병합, 전체 Rust/Vitest/Clippy, Windows 릴리스+스모크(4/4), Android arm64 APK, 실공급자 포함 S1~S12 최종 검증 | 전 플랫폼 통과 + Phase 0 안정성 회귀 0건 |
