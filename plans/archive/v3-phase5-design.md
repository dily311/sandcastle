# Sandcastle v3 — Phase 5 상세 설계서 (다중 표면 채널 · 시대 스킨 · 다시 읽기 · 일과/선톡)

> **기준선**: Phase 4 완료 커밋 `b41f1f90` (`v3` 브랜치, Rust 127/127 · fault-inject 130/130 · clippy 0경고 · Vitest 52/52 · Windows 릴리스 스모크 4/4 · Android arm64 APK 통과 · 실제 `gemini-3-flash-preview` 3분할 추출·Tier 2 압축·0-호출 재사용 실측 통과)  
> **영문 정본 계약서**: `plans/archive/v3-phase5-contract.md` (Rev 5)  
> **상태**: 확정 (PASS / APPROVED — GPT 아스트라 6.3 5라운드 P0 검토 완료, P0 0건)

---

## 1. Phase 5 목표 및 범위

Phase 0~4의 단일 타임라인·CoW·3분할 기억 엔진 위에 **다중 표면 채널(`dm`/`group`/`call`/`board`/`letter`/`notice`), 시대 스킨, `<sms>`/`<letter>` 장면 내 교차 채널 연결(S3), 폰→장면 전환 확인(S2), 통합 시간순 다시 읽기(S9), 일과·선톡·바쁨 디바운스/쿨다운(S4/S12)**을 얹는다.

- **포함 범위**:
  1. **스키마 마이그레이션 `0007_surfaces_schedule_v1.sql` (`story.db` v6 → v7)**:
     - `story_era_settings`(시대 스킨 `modern | historical_letter | fantasy_scroll | scifi_comm`), `story_threads`(표면 채널·참여자·안읽음·마지막 읽은 seq), `read_annotations`(형광펜/북마크/메모, 뷰어 격리), `read_progress`(읽던 자리), `character_routines`(요일/분 단위 `free | busy | sleep` + 장소), `proactive_policies`(선톡 켜짐·조용한 시간·쿨다운·바쁨 디바운스·일일 상한·수다스러움), `scheduled_events`(선톡·전화·지연 답장·편지 배달 큐), `held_draft_dispatches`(보류 드래프트 내장 `<sms>`/`<letter>` 보존), `proactive_job_receipts`(크래시 안전 멱등 영수증).
  2. **S3 장면 내 `<sms>`/`<letter>` 파싱 & 단일 트랜잭션 교차 채널 기록**:
     - 장면 응답에서 `<sms to="id">...</sms>` / `<letter to="id">...</letter>`를 안전 파싱해 장면 본문에서 제거하고, 동일 `BEGIN IMMEDIATE` 트랜잭션에서 수신자 전용 채널(`dm:{id}` / `letter:{id}`)에 `audience = [speaker, recipient]`로 연결 사건을 원자 기록.
  3. **S2 폰 → 장면 전환 확인 (`surface_handoff_to_scene_v1`)**:
     - `confirm = false`는 0-쓰기·0-호출 미리보기, `confirm = true`는 0-호출 브리지 사건 기록 후 다음 장면 생성이 직전 폰 대화를 자연스럽게 이어받음(strict `effective_viewers` 필터 유지).
  4. **S9 통합 시간순 다시 읽기 (`read_view_get_v1`)**:
     - 모든 채널의 사건을 `(at_ms ASC, seq ASC)`로 통합하고 날짜/시간 공백 기준으로 챕터 자동 분할. 필수 `viewer_id` 기준으로 본인이 겪은 사건만 포함(남의 DM·다른 페르소나 대화 0건 노출). 형광펜/북마크/읽던 자리 저장.
  5. **S4 · S12 순수 일과 판정 · 선톡/전화 예약 배달 · 바쁨 디바운스/쿨다운**:
     - `proactive_deliver_v1` Executor: 재실행 전 정책·일과·조용한 시간·쿨다운·일일 상한·예산 재검사(차단 시 0호출·0예약), 실패 시 **자동 재시도 0회**, 바쁨 연속 깨우기 디바운스 병합(S12).
  6. **Phase 5 IPC v1 12개 커맨드 동결 + 테스트용 경량 Phone/ReadView/Schedule 탭(Gemini 헬륨)** + Windows/Android 회귀 검증.
