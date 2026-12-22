# Sandcastle v3 — Phase 4 상세 설계서 (3분할 기억 추출 · Tier 2/3 목격자 격리 압축 · 회상/순위 · 사용 기억 출처)

> **기준선**: Phase 3 완료 커밋 `81f28b2d` (`v3` 브랜치, Rust 104/104 · fault-inject 107/107 · clippy 0경고 · Vitest 44/44 · Windows 릴리스 스모크 4/4 · Android arm64 APK 통과 · 4개 실 API 종단 통과)  
> **영문 정본 계약서**: `plans/archive/v3-phase4-contract.md` (Rev 5)  
> **상태**: 확정 (PASS / APPROVED — GPT 아스트라 6.3 5라운드 P0 검토 완료, P0 0건)

---

## 1. Phase 4 목표 및 범위

Phase 1에서 구축한 불변 Append-Only MVCC 기억 저장소(`crates/memory-core`)와 Phase 2·3의 다중 공급자·예산·Task 엔진 위에 **실제 자동 3분할 기억 추출, 목격자 격리 Tier 2/3 압축, S7/S8 회상·순위 주입, 사용 기억 감사(`UsedMemoryDialog`)**를 완성한다.

- **포함 범위**:
  1. **스키마 마이그레이션 `0006_memory_ops_v1.sql` (`story.db` v5 → v6)**:
     - `memory_generation_usages`: 특정 어시스턴트 사건 생성에 실제로 주입된 기억 ID 목록(CoW `snapshot`/`Purge` 격리 → `UsedMemoryDialog` 및 S1 0누출 증명).
     - `memory_extraction_watermarks`: 분기·채널별 추출/압축 커서(`story_fork_v1` 시 `min(watermark, fork_seq)`로 복사).
     - `memory_job_receipts`: `memory_extract_v1`·`memory_compress_v1` 크래시 안전 멱등 영수증(시작 시 승격 + `guard_transition` 보호).
  2. **단일 통합 3분할 기억 추출기 (`memory_extract_v1`, 자동 재시도 0회)**:
     - 1회 LLM 호출로 단기기억(`short_term_notes`), 월드 팩트(`world_facts`), 캐릭터 믿음(`character_beliefs`), 캐릭터 기억(`character_memories`), Tier 1 에피소드(`episodes`)를 동시 추출.
     - 서버 측 강제 검증: `origin_seq` 구간 검증, `witness_ids ∩ event_audience` 강제 교집합, `owner_id ∈ event_audience` 강제 검증, `user_override = 1` 항목 자동 덮어쓰기 차단.
  3. **목격자 격리 Tier 2/3 압축기 (`memory_compress_v1`)**:
     - Tier 1 `episodes` → Tier 2 `arcs`+`arc_blocks`, Tier 2 `arc_blocks` → Tier 3 `arcs`+`arc_blocks`.
     - **정확한 정규 목격자 집합(`witness_key`)별 엄격 파티셔닝**: 서로 다른 목격자 집합을 절대 같은 압축 프롬프트/블록에 섞지 않음(S7-A/S7-B).
     - **`source_hash` 기반 0-호출 재사용**: 분기·재실행 시 동일 `(arc_lineage_id, witness_key, source_hash)` 활성 블록이 이미 존재하면 LLM 호출 0회·비용 0으로 재사용(S7/S10-A).
  4. **S7/S8 회상·순위 & 상대 시각 주입 (`prompt.rs` + `memory_recall_preview_v1`)**:
     - 고정(`pinned`) → 열린 약속/진행 중 월드 팩트(`S8`, 완료/취소 시 즉시 제외) → 질문 키워드/관련성 부스트 + `StoryClock` 기준 상대 시각(`"30 days ago"` 등, Zone 2 전용으로 S11-A `prefix_hash` 100% 보존) → 예산 내 절단.
     - 생성 커밋 시 실제 주입된 기억 목록을 `memory_generation_usages`에 원자 기록.
  5. **Phase 4 IPC v1 8개 커맨드 동결 + 테스트용 경량 Memory/Diary/UsedMemory 패널(Gemini 헬륨)** + 무료 실 API 추출/압축 opt-in 검증.

---

## 2. 수용 게이트
- **S1(서점 0누출)**: 추출·압축·회상·`UsedMemory` 전부에서 유나 개인 사유가 민지/단체 호출에 0회 노출, 공통 믿음만 값으로 투영.
- **S7 / S7-A / S7-B**: 30일·300사건 이후에도 유나는 상대 시각과 함께 회상, 민지·단체는 0회상; Tier 2/3 압축이 목격자 집합별로 완전 격리; 동일 `source_hash` 재실행/분기 시 LLM 호출 0회 재사용.
- **S8 / S8-A**: 열린 약속(`ongoing`)이 30일 뒤에도 기억 최상단 유지, 완료(`done`) 시 즉시 제외; 원문 수정 시 연쇄 `stale` 전파 및 `user_override = 1` 보호.
- **S10-A(기억/커서/사용출처 분기 격리)** + Phase 0~3 무회귀(Windows 스모크 + Android arm64 APK).
