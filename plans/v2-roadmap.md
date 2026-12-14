# 샌드캐슬 2.0 아키텍처 및 실행 계획 (단일 정본 · 2026-12-14 설계 동결)

> 기준 브랜치: `v2-core` (마이그레이션 `0021`까지 적용 완료 · Phase 0~3.5 완료) · 작업 규칙: `.claude/CLAUDE.md` · 시행착오 기록: `plans/lessons.md`
>
> 이 문서가 샌드캐슬 2.0의 **유일한 정본(Single Source of Truth)**이다. `plans/v2-design.md`는 2026-12-13 초기 재설계 기록으로만 남기며, 두 문서가 다르면 항상 이 문서를 따른다.

---

## 0. 상위 6대 아키텍처 원칙 (설계 동결)

앞으로 모든 기능과 수정은 아래 6가지 원칙을 깨지 않는 선에서만 추가한다.

1. **하나의 이야기**: 모든 대화·문자·편지·통화·게시문은 하나의 `Story`와 통합 타임라인에 속한다.
2. **하나의 시간**: 모든 채널·일과·예약 연락은 오직 하나의 `Story Clock`을 따른다.
3. **다양한 표현**: 일반 대화, 폰, 편지, 게시문은 같은 이야기의 서로 다른 표면(`threads.skin`)이다.
4. **살아 있는 기억**: 단기 의도(단기기억), 세계의 객관적 변화(월드 트래커), 인물의 주관적 경험(캐릭터 트래커)을 구분한다.
5. **효율적인 AI 실행**: 2-Zone 프롬프트 캐시 우선, 예산·호출 횟수 통제, 자동 유료 재시도 금지.
6. **사용자의 소유권**: 편집, 삭제, 분기, 기억 수정·고정·복원은 사용자의 자유다.

---

## 1. 확정된 핵심 내부 규칙

### 1.1 단일 `Story Clock` + 다중 드라이버 + 복귀 상한

- **기준 시간 (분기별 독립)**: `clock_at`, `clock_anchor_real_at`, `clock_driver`, `clock_paused`, `clock_cap_hours`는 `story` 행에 저장되어 분기마다 자동으로 독립된 `Story Clock`을 가진다. `real_at`은 OS 알림 스케줄·전역 목록 정렬·로그용으로만 쓴다.
- **드라이버 3종**: `realtime`(현실 경과 + 장면 일시정지 토글 + 복귀 상한) / `narrative`(턴 미세 증분 + AI `<time>` 점프 + 수동 점프) / `manual`(수동 이동만).
- **단일 시계 계산 함수**: `write.rs`·`memory.rs`·`scene.rs`가 저장된 `clock_at`을 각자 읽지 않고 단일 함수 `Store::effective_clock(story, now_real)`를 경유한다. `fork.rs`와 `create_scene_story`는 새 시계 컬럼을 함께 복사한다.
- **장기 미접속 복귀 상한 (2단 우선순위)**:
  - 앱 전역 기본값(`설정 > 시간·생활감`): 기본 **24시간** (끄기 / 6h / 24h / 72h).
  - 이야기별 덮어쓰기(`이 이야기 > 시계`): 기본은 `전역 따름`, 이야기별 개별 변경 가능.
  - UX: 앱 시작 시 팝업 금지. 상한을 넘긴 **해당 이야기를 열 때만** 상단 배너 1회(*"그대로 진행 / 직전 시각에서 이어가기"*).
- **예약 사건의 `seq` 분리**: 미도착 예약 연락·선톡·편지는 `event`에 미리 넣지 않고 별도 대기 큐(`scheduled_events`)에 보관한 뒤, **도착 시점(`deliver_story_at <= story_clock`)에 새 `seq`로 `event`에 append**한다.
- **드라이버 전환·대규모 점프**: 드라이버 변경·일시정지 시 기존 OS 알림을 즉시 취소하고 `realtime && !clock_paused`일 때만 재등록한다. 한 번에 3일 점프해도 기예약분만 도착 처리하고 미실행 선톡 AI 생성을 소급 실행하지 않는다.

### 1.2 3분할 기억 체계 (단기기억 + 월드 트래커 + 캐릭터 트래커)

1. **단기기억 (`short_term_notes`)**:
   - 메인 응답 끝 경량 `<note kind="intent|goal|rule|turn" key="...">` 태그(추가 호출 0회) + 사용자 직접 추가·고정·완료.
   - 종류별 생명주기: `intent`(현재 장면/챕터 닫힐 때까지), `goal`(달성·취소까지), `rule`(최대 2~3개 상한, 적용 범위 종료까지, **시스템 프롬프트·앱 설정 변경 권한 금지**), `turn`(닫힌 에피소드에 통합될 때까지), 사용자 고정(직접 해제할 때까지).
2. **장기기억 A: 월드 트래커 (`episodes` + `world_facts`)**:
   - **공유 에피소드(`episodes` + `episode_witnesses`)**: 목격자 집합이 같은 연속 턴/장면을 요약(원문 대사 `#seq` 인용 포함).
   - **객관 월드 사실(`world_facts`)**: 진행 사건(`event`)·장소(`place`)·아이템(`item`)·공개 약속(`promise`)을 제자리 갱신.
   - **전해 들음 분리**: 유나에게 들은 사실(`seq=1`, 목격 `[나, 유나]`)을 민지에게 전해 줬다면(`seq=2`), 원본 `seq=1` 목격자는 불변으로 두고 민지의 `character_beliefs`에 `source_kind = 'heard'`, `origin_fact_id`, `seq = 2`로 기록한다.
3. **장기기억 B: 캐릭터 메모리 트래커 (`character_beliefs` + `character_memories`)**:
   - 인물별 `(topic_key)` 현재 신념(`value`)·주관 사유(`detail`)·감정·인상·`tension/hesitation/unspoken` 보존.
   - 에피소드 마감 시 기존 관련 기억 5~10개를 함께 보여주고 `create / update / resolve / noop` 중 하나를 반환해 유사 인상 난립을 방지한다.
   - **참여자별 주입 규칙**:
     - **불참 캐릭터**: SQL 100% 차단.
     - **1:1 대화**: 해당 캐릭터의 주관 기억·신념·사유 전부 주입.
     - **단톡/다인봇(1회 호출)**: 참여 화자 전원의 일반 주관 기억·감정·신념을 `<character_memory owner="...">`로 분리 주입해 캐릭터 개성과 오해의 재미를 살린다.
     - **단톡 비밀(`is_private`) 2단 모드**: 기본은 `<private owner="...">` 분리 표기(연출 우선), 저렴한 모델이 비밀을 흘릴 때 켜는 선택 스위치 **`group_secret_filter`**는 `is_private = 1` 항목과 충돌 신념 값만 SQL 조립에서 제외한다(전원 합의된 `value`만 공유).
4. **1회 통합 추출 · 부분 실패 복원 · 사용자 우선권**:
   - 에피소드 마감 시 싼 모델 1회 호출로 입력 원문 중복 전송을 없앤다(출력 상한 설정 가능, 자동 재시도 0회).
   - `world_episode`, `world_facts`, `character_beliefs`, `character_memories`를 섹션별 독립 검증해 정상 항목만 저장하고 실패 섹션만 미처리로 남긴다. 저장 직전 `(branch_id, source_hash, source_revision)` 스테일 가드를 확인한다.
   - 우선순위: ① 사용자 수정·고정(`user_override`/`pinned` = 원본 사용자 데이터, AI 덮어쓰기 금지) > ② 최신 유효 원본 근거 > ③ AI 추출. 삭제된 기억(`suppressed = 1`)은 명시적 재추출 전까지 복구 금지.
5. **3단계 계층 압축(Tier 1 → 2 → 3) & 컨텍스트 예산 4칸 버킷**:
   - Tier 2 아크·Tier 3 연대기 압축 시 서로 다른 목격자 집합을 섞지 않고 공개 범위별 블록(`arc_blocks`+`arc_block_witnesses`)으로 분리한다. `memory_sources` 의존성으로 원문 수정 시 Tier 1→2→3 연쇄 `stale` 무효화(자동 유료 재호출 0회, 유효 하위 기억 폴백).
   - **저장 보존 vs 주입 예산 분리 (비겹침 4칸 공식)**: 고정 기억은 저장소에서 자동 삭제하지 않되 주입은 모델 한도 안에서만 수행. `available = 모델 한도 - 출력 max_tokens`, `mandatory = 고정 시스템 + 현재 사용자 입력`만으로 `available`을 넘으면 API 호출을 중단하고 사용자에게 안내한다(S7-C, 호출 0회).
   - **비겹침 4칸 배분** (`remaining = available - mandatory`, **Bucket 1 ∩ Bucket 4 = ∅**, `mandatory + B1 + B2 + B3 + B4 <= available` 보장):
     - ① Bucket 1 (최우선 주입): 고정 기억 → 활성 단기기억 → **최근 원문 K(최대 10개, `mandatory`의 현재 사용자 입력 제외)**
     - `after_b1 = remaining - B1`
     - ② Bucket 2 (Zone 2 동적 기억): `min(2,500, floor(after_b1 × 20%))`
     - ③ Bucket 3 (Zone 1 장기 줄거리): `min(4,000, floor(after_b1 × 25%))` (**Cache Epoch 동안 고정**)
     - ④ Bucket 4 (Zone 1 이전 확정 대화 기록): `after_b1 - B2 - B3` (최소 55%+, **Bucket 1의 최근 K보다 이전 메시지만 차감해 중복 계산 0건**)

### 1.3 2-Zone 프롬프트 캐시 & Cache Epoch 분리

- **Zone 1(불변 캐시 프리픽스)**: 정적 프리셋 → 카드 → 상시 로어(결정론적 정렬) → 닫힌 월드 에피소드/아크(**고정 절대 날짜 `[2026-12-01]`만 사용, 상대 시각 금지**) → 확정 대화 기록. **Epoch 동안 재정렬·부분 제거 금지**(단, 편집·삭제·목격자 변경 시 즉시 무효화).
- **Zone 2(동적 서픽스, depth 0~1)**: `Story Clock` 현재 시각 + 상대 시각(`[14 days ago]`) → 단기기억 → 월드/캐릭터 트래커 → 하이브리드 회상 → 새로 발동한 키워드 로어 → 채널/스킨 문체 → 작가 노트 → 사용자 입력.
- **기억 추출 ≠ Zone 1 압축**: 스레드 전환 시 Zone 1을 재구축하지 않는다. Zone 1 압축(`cache_epoch += 1`)은 기본 **미압축 원문 25~40턴(또는 8~12k토큰) / 컨텍스트 65~70% 도달 시** 수행(공급자별 조정 가능).
- **`CacheDiagnostics`**: `epoch`, `prefix_hash`, `prefix_tokens`, `dynamic_tokens`, `actual_cached_tokens`, `cache_write_tokens`, `break_reason`을 호출 로그와 컨텍스트 미터에 기록한다.

### 1.4 중첩 CoW 분기 격리 · 스레드 분기 · 안전 삭제 · FTS5 · 동기화 버전

- **공통 읽기 승자 규칙**: `events()`·`recall()`·`fork()`·`open_items()` 등 **모든 읽기 경로**가 동일한 *"최소 `depth` 소유자 행이 이긴다"* 승자 판정 함수를 거친다.
- **다음 `seq` 식 보정**: `1 + max(coalesce(max(own_seq), 0), coalesce(fork_seq, 0))` (CoW 섀도우가 상속 `seq`와 충돌하는 버그 차단).
- **통합 변이 `mutate_entry(branch_id, seq, mutation)`**: 수정·삭제 직전 같은 트랜잭션에서 `parent_id = branch_id AND fork_seq >= seq`이고 아직 자체 섀도우가 없는 모든 직계 자식 분기에 수정 전 유효 행·목격자·연결 기억을 1줄 스냅샷 복사한 뒤 현재 분기에 섀도우를 기록한다(`A → B → C` 전 방향 100% 격리).
- **스레드 분기 격리**: 생성·초대·나가기·이름 변경·삭제는 `thread_events(story_id, seq, thread_id, op, payload)`로, UI 취향(배경·스킨·글꼴)은 `thread_prefs(story_id, thread_id)` 조상 폴백으로 분기 격리한다.
- **SQLite `WITHOUT ROWID`/FK & 영구 삭제(GC)**:
  - `db.rs`가 `PRAGMA foreign_keys = ON` 트랜잭션으로 마이그레이션을 돌리므로 `story`·`event`는 table rebuild 대신 `ADD COLUMN`만 사용한다(`clock_driver`, `event.uid`+`UNIQUE INDEX`, `rev`, `base_rev`, `origin_device_id`, `actor_name`, `purged`).
  - `event` 영구 삭제(GC)는 `DELETE FROM event` 대신 **본문 비우기(`body=''`) + `deleted=1` + `purged=1` + `event_audience`·FTS5 행 삭제**로 FK 충돌과 고아 FTS를 원천 차단한다.
  - FTS5는 정수 `rowid` 매핑(`event_fts_map`) + `AFTER DELETE` 트리거를 두어 전체 스캔을 없애고, `recall` 결과를 공통 CoW 승자 판정으로 필터링한다.
  - **챕터는 기존 `kind='chapter'` 이벤트 유지**(중복 `chapters` 표 생성 안 함).
  - 캐릭터·이야기 삭제는 FK 에러 없이 30일 휴지통(`deleted_at`) + 스냅샷 보존 + Tombstone-Ancestor GC(부모 영구 삭제 시 미공유 꼬리만 즉시 비우고 마지막 자식 제거 시 정리)로 처리한다.

### 1.5 동시 실행 작업 (`TaskManager`) & 정합성 & 생활감

- SQLite WAL 모드 + 파일 I/O(ZIP)·HTTP 스트리밍 중 DB 잠금 미점유.
- 서로 다른 이야기·스레드 생성, ZIP 청크 업로드, 기억 추출, 동기화 병렬 실행. 같은 스레드 연타는 앱 내부 `request_id` 재연결(네트워크 단절 직전 과금 불명확 시 `'결과 확인 안 됨'`, 재전송 금지).
- **`GenerationSnapshot`**: 완료 시 같은 스레드 변경·같은 활성 화자의 타 스레드 사건·`Story Clock` 점프·앞 메시지 편집/분기가 감지되면 덮어쓰지 않고 **"이전 맥락 초안"**으로 보류.
- **바쁨 중 연속 메시지 깨우기(`Busy Burst Interrupt`)**: `바쁨` 중 10분 내 연속 N통(기본 3~4통) 입력 시 디바운스(3~5초 묶음) 후 짧은 답장 1회 + 바쁨 블록당 쿨다운(기본 30분~1시간 / 최대 1회). `수면` 깨우기는 별도 기본 OFF.

### 1.6 AI 메모리 품질 가드레일 8원칙

1. **규칙 집착 방지**: 단기기억 `rule` 2~3개 상한·장면 만료·서술형 기록(시스템 지시 변경 금지).
2. **요약을 할 일로 착각 방지**: `<story_memory type="reference_only">` + `<past_events status="already_happened">` / `<ongoing_background status="do_not_rush">`.
3. **안전한 선택지 반복 방지**: 갈등·미해결·어색함 표백 금지 + 캐릭터 `tension/hesitation/unspoken` 보존 + 원문 대사 인용(`#seq`) + 최근 원문 목표 10개 유지.
4. **기억 중복 방지**: Zone 2에서만 중복 제거(Zone 1 재정렬 금지). Zone 1 원문 창(`seq >= window_start`)은 요약·회상·`turn`에서 배제. `(kind, owner, topic_key)` 단위로 중복 제거(같은 `origin_seq`라도 객관 사실과 주관 감정은 둘 다 보존).
5. **캐릭터 혼동 방지**: 기억 내 대명사 금지(고유명사 강제) + 불참 캐릭터 SQL 100% 차단 + 단톡 참여자 `<character_memory owner="...">` 분리 주입.
6. **정보 노후화 방지**: 휘발성/지속성 상태 분리 + Zone 1 절대 날짜 / Zone 2 현재·상대 시각 + 추출 시 기존 `ongoing` 목록 제공.
7. **중요 정보 손실 방지**: 원본 무손실 회상 + 핵심 대사·암호 원문 인용 + 1클릭 `Pin`.
8. **컨텍스트 오염 방지**: 추출·FTS 색인 전 `RegexPlacement::Prompt` 정화 + HTML 상태창·`<think>` 제거 + *"이번에 쓴 기억"* 즉시 수정/`suppressed`.

---

## 2. 단계별 실행 계획 (Phase 0 ~ Phase 6)

| Phase | 목표 | 핵심 작업 | 통과 기준 |
| --- | --- | --- | --- |
| **Phase 0**<br>기준선 & 즉시 지혈 | 마이그레이션 안전망 + 캐시 누수 즉시 차단 | ✅ **완료 (2026-12-14)**: ① `db.rs` WAL·마이그레이션 전 `VACUUM INTO` 자동 DB 백업 및 테스트 ② 10만 건 기준선 실측(`view` 36.68ms, `memory_block` **148.28ms**) ③ `generate.rs` 2-Zone(상시/키워드 로어 분리, 동적 기억 후방 배치, Claude/Gemini/OpenAI 프리픽스 고정 시험, 1:1 화자 일기 복구, `Recent:` 중복 제거) | 기존 테스트 전체 통과, 연속 턴 프리픽스 안정화 시험 통과, 백업·복원 시험 통과 |
| **Phase 1**<br>스토리 코어 안정화 (`0016`~`0017`) | CoW 중첩 분기, 스레드, 단일 시계, 안전 삭제, 동시 실행, ZIP 청크 | ✅ **완료 (2026-12-14, 커밋 6개)**: ① `0016` 스키마(`event.uid`/`actor_name`/`rev`/`base_rev`/`purged`, `story.clock_driver`/`clock_anchor_real_at`/`clock_paused`/`clock_cap_hours`/`deleted_at`/`purged`, `threads`·`thread_events`·`thread_prefs`·`event_fts_map` + DELETE 트리거)<br>② 공통 CoW `WINS` 승자 읽기 + `mutate_entry` 중첩 분기 격리 + 조상 역순 페이징(`load_story_page`, 10만 건+깊이3+섀도우100 **3.08ms**) + 스레드 분기 격리<br>③ 단일 `Store::effective_clock()` + `ClockDriver`(`realtime`/`narrative`/`manual`) + 일시정지 + 2단 복귀 상한 + 배너 UI<br>④ `0017` 휴지통(`trash.rs`) + Tombstone-Ancestor GC + `people_for_story` + 깨진 프리셋/프로필 폴백·배너 + 설정 휴지통 UI<br>⑤ `Store::open_secondary` 작업 DB 분리 + `GenerationSnapshot` 보류 초안 + 비동기 청크 ZIP(`start_asset_zip`/`cancel_asset_zip`) | **S6, S10, S10-A, S10-B** 자동 시험 통과 (Rust 228/228, Vitest 160/160, clippy/svelte-check 0오류). *실앱(`pnpm tauri dev`) 수동 확인 남음* |
| **Phase 2-A**<br>3분할 기억 1차 (`0018`) | 단기기억 + 월드 트래커 + 캐릭터 트래커 (Tier 1) | ✅ **완료 (2026-12-14, 커밋 3개)**: ① `0018_three_layer_memory.sql` + `memory_v2.rs`(`short_term_notes`·`episodes`+`episode_witnesses`·`world_facts`+`world_fact_witnesses`·`character_beliefs`·`character_memories`·`memory_sources`, 사용자 수정/고정/숨김 우선권, 원문 수정 시 `stale` 자동 무효화)<br>② `<note kind="intent\|goal\|rule\|turn">` 0호출 추출 + `memory.episode_extract` 영어 프롬프트 + `memory_extract.rs` 1회 통합 추출기(섹션별 독립 검증·부분 저장·`<think>`/HTML 정화·스테일 가드·재시도 0회) + `scene_memory_block` Zone 2 3분할 통합(`group_secret_filter` 2단 모드)<br>③ 메모리 IPC 8개 + `ThreeLayerTab.svelte`(단기기억·월드·캐릭터 트래커 탭) | **S1(1,296이력 0누출), S7, S8, S8-A** 자동 시험 통과, 5명 통합 추출 정확히 1회, 부분 실패 복원·스테일 가드 통과 (Rust 234/234, Vitest 160/160). *실앱(`pnpm tauri dev`)·실제 공급자 확인 남음* |
| **Phase 2-B**<br>장기기억 계층 압축 (`0019`) | Tier 2 아크 · Tier 3 연대기 + `memory_edges`/`memory_sources` | ✅ **완료 (2026-12-14, 커밋 3개)**: ① `0019_memory_hierarchy.sql` + `memory_hierarchy.rs`(`arcs`·`arc_blocks`+`arc_block_witnesses`·`memory_edges`, 원문 편집 시 Tier 1→2→3 연쇄 `stale` 무효화, `user_override` 보호, `effective_story_history` 자동 하위 티어 폴백 및 Zone 1 절대 날짜 유지, `purge_story_gc` FK 무결성)<br>② `memory_compress.rs` 공개 범위별 물리 분리 압축기(`compress_episodes_to_arc`·`compress_arcs_to_chronicle`, 부분 실패 저장·재시도 0회·비동기 스테일 가드) + `memory.arc_compress`/`memory.chronicle_compress` 영어 프롬프트<br>③ `list_memory_arcs`/`edit_arc_block` IPC + `ThreeLayerTab.svelte` 아크·연대기 UI | **S7-A, S7-B** 자동 시험 통과 (Tier 2/3 프롬프트 물리 격리, 연쇄 `stale` + 0호출 폴백, mid-flight 스테일 가드 검증). *실앱(`pnpm tauri dev`)·실제 공급자 확인 남음* |
| **Phase 3**<br>프롬프트 엔진 & Cache Epoch (`0020`) | 2-Zone 캐시 + Cache Epoch 분리 + 공급자별 진단 + 4칸 비겹침 예산 | ✅ **완료 (2026-12-14, 커밋 3개)**: ① `0020_cache_epoch_and_diagnostics.sql` + `cache_epoch.rs`(편집·삭제·숨김·스와이프·출석 변경·압축 롤에서만 `cache_epoch` 증가, `cache_diagnostics` 영구 저장, `should_roll_zone1_compression` 30턴/10k토큰/65% 정책) + `TaskManager` `TurnCallGuard`(턴당 메인 1·추출 1 상한 가드 E4)<br>② `plan_four_buckets`(비겹침 4칸 예산 + S7-C 한도 초과 0호출 차단) + `build_zone1_history`(Epoch 고정 절대 날짜 `[YYYY-MM-DD]` Zone 1 장기 줄거리) + `provider_min_cache_tokens`(Claude/Gemini/Vertex/OpenAI 최소 캐시 토큰)<br>③ `ContextMeter.svelte` 캐시 Epoch·Zone 1/2 토큰·직전 적중·깨짐 원인 UI 복원 | **S7-C, S11, S11-A, S11-B, D3~D5, E4** 자동 시험 통과. *실제 공급자 `actual_cached_tokens > 0` 실측 및 실앱 확인 남음* |
| **Phase 3.5**<br>기억 분기 CoW 격리 & 단기기억 목격자 격리 (`0021`) | 3분할·3계층 기억 분기 격리 + 단기기억 목격자 | ✅ **완료 (2026-12-15, 커밋 3개)**: ① `0021_memory_branch_isolation.sql`(`character_beliefs.status`, `episodes`/`arcs`/`arc_blocks.lineage_id`+고유 인덱스·필수 트리거, `short_term_note_witnesses` + 백필)<br>② `memory_v2.rs`/`memory_hierarchy.rs` 귀납적 CoW 변이 헬퍼(`cow_prepare_local`/`resolve_winner_by_id`), 최소 `depth` 승자 통일 읽기, `lineage_id` 기준 `effective_story_history` 커버리지, 사건 편집·삭제 시 `lineage_ids` 전체 기억(신념·단기노트 포함) 분기 한정 `stale`/`expired`, `origin_seq=None` → `tip_seq` 고정, `list_short_term_notes_for` 목격자 필터 + `<short_term_notes status="background_context_never_speak_for_persona">`<br>③ `suppress/pin/edit_memory_item`·`edit_arc_block` IPC에 분기 `story` 인자 추가 + 프론트 3곳 연결 | **S10-A1~A7** 자동 시험 통과 (`crates/story/tests/memory_isolation.rs`) |
| **Phase 4**<br>연락 채널 & 시대 스킨 (`0022`) | 폰(`phone`) + 시대 스킨(`letter`/`notice`) + 다시 읽기 | ① `dm`/`group`/`call`/`board` + `skin` 백엔드 및 예약 대기 큐(`scheduled_events`, 도착 시 `seq` append)<br>② 장면 속 문자/편지 단일 사건 추출 + 단일 대화 전환 버튼<br>③ v1 폰 UI(채팅·통화·스티커·캡처·꾸미기) + `feat/era-skin`(편지·사진 동봉·게시문) 마운트<br>④ `ReadView` + 형광펜·북마크·읽던 자리 + 연락/서신 캡슐 | **S2, S3, S9, S12** 통과, 열기/펼치기/취소 호출 0회 |
| **Phase 5**<br>살아 있는 세계 (`0023`) | 일과 · 선톡 · 수신 전화 · 바쁨 중 연속 메시지 답장 | ① `schedules`(공통 + 이야기별) + AI 단체 일과 생성<br>② 선톡·수신 전화·편지 배달 엔진(`scheduled_events` → 도착 시 append; `realtime` OS 알림 / `narrative` 시계 진행 도착, 점프 시 소급 생성 금지)<br>③ `Busy Burst Interrupt` (디바운스 3~5초 + 쿨다운 1회 제한 + 수면 별도 옵션) | **S4** 통과, 바쁨 연속 4통 디바운스 후 답장 정확히 1회, Android 실기기 Doze 알림 + 사전 생성 분리 검증 |
| **Phase 6**<br>동기화 · 백업 · 2.0 검증 | 두 기기 동기화 + 통합 백업 + 2.0 실사용 검증 | ① 구글 드라이브 암호화 동기화(`XChaCha20-Poly1305`, Blob 선업로드, `uid`/`rev`/`base_rev` CoW 섀도우·스레드·휴지통 합치기, 중단 재개 멱등성)<br>② 통합 백업/복원 + 감성 부가 기능(상태창 스티커·카드 프레임·파티클·모래성·업적) 선택 이식<br>③ **S1~S12** 실제 공급자 풀 검증 + Windows/Android 2주 실사용 | **S5, S5-A** 및 **S1~S12** 전체 통과 |

---

## 3. 시나리오 통과 기준 정본 (S1 ~ S12 + 하위 테스트)

| 번호 | 시나리오 | 핵심 통과 조건 | Phase |
| --- | --- | --- | --- |
| **S1** | 서점 약속 (유나·민지) | 틀린 믿음 보존(② 뒤 민지 3시), 단톡 화자별 블록/`group_secret_filter` 합의 값만 공유, 1,296이력 0누출 | Phase 2-A |
| **S2** | 폰에서 만나서 이어가기 | 전환 확인 전 호출 0회, 확정 후 폰 최근 맥락 포함 장면 첫 응답 1회 | Phase 4 |
| **S3** | 장면 속 문자·편지 | `<sms>`/`<letter>` 단일 사건 ID 공유, 중복 저장 0건 | Phase 4 |
| **S4** | 먼저 연락·수신 전화·바쁨 깨우기 | 예산·일과·조용한 시간 준수, 재시도 0회, 바쁨 연속 4통 디바운스 후 1회 답장 | Phase 5 |
| **S5** | 두 기기 동기화 갈라짐 | `uid`/`rev`/`base_rev` 자동 분기, Blob 선업로드, 재수신 멱등성 | Phase 6 |
| **S5-A** | 오프라인 삭제 전파 | 오프라인 기기가 `deleted`/`purged`/`suppressed` 항목을 되살리지 않음 | Phase 6 |
| **S6** | 단일 `Story Clock` 날짜·드라이버 | 날짜 바뀜 계산, `realtime`↔`narrative` 전환, 일시정지·2단 복귀 상한 | Phase 1 · 5 |
| **S7** | 30일·300턴 한국어 회상 | 사용자 수동 정리 없이 한국어 trigram/2글자 회상, 목격자 격리 | Phase 2-A |
| **S7-A** | Tier 2/3 압축 비밀 격리 | 서로 다른 목격자 집합 에피소드가 아크/연대기로 압축돼도 비밀 누출 0건 | Phase 2-B |
| **S7-B** | 상위 기억 연쇄 무효화 | 원문 `#seq` 편집 시 `memory_sources` 따라 Tier 1→2→3 연쇄 `stale` | Phase 2-B |
| **S7-C** | 컨텍스트 한도 초과 차단 | 고정 기억·시스템·입력이 한도 초과 시 API 호출 0회 + 사용자 안내 | Phase 3 |
| **S8** | 열린 약속·진행 사건·단기기억 | 진행 사건 1장 제자리 갱신, 단기기억 의도/목표 유지 및 종류별 만료 | Phase 2-A |
| **S8-A** | 객관/주관 중복 오삭제 방지 | 같은 `origin_seq`의 객관 월드 사실과 주관 캐릭터 감정이 둘 다 유지됨 | Phase 2-A |
| **S9** | 다시 읽기 (`ReadView`) | 장면·문자·편지·스티커·통화 시간순 한 흐름 + 연락/서신 캡슐 + 읽던 자리 복귀 | Phase 4 |
| **S10** | 중첩 CoW 분기 격리 & 안전 삭제 | `A→B→C` 양방향 편집·삭제 0% 간섭, FTS 삭제 부활 0건, 캐릭터/부모 삭제 무손상 | Phase 1 |
| **S10-A** | 분기별 파생 상태 격리 | 분기 후 시계·예약 연락·일과·기억 수정이 타 분기에 영향 0건 | Phase 1 · 3.5 · 5 |
| **S10-B** | 동일 Story 병렬 정합성 | 같은 Story 타 스레드 병렬 생성 시 관련 화자/시계 충돌 감지해 초안 보류 | Phase 1 · 4 |
| **S11** | 2-Zone 프롬프트 캐시 | 연속 턴 Zone 1 프리픽스 불변 + 실제 공급자 `actual_cached_tokens > 0` | Phase 3 |
| **S11-A** | 날짜 변경 시 Zone 1 불변 | `Story Clock` 날짜가 바뀌어도 Zone 1 절대 날짜 유지로 캐시 안 깨짐 | Phase 3 |
| **S11-B** | Zone 2 선별과 Zone 1 독립성 | Zone 2 선별 결과가 매 턴 바뀌어도 Zone 1 블록 재정렬 0회 | Phase 3 |
| **S12** | 시대 스킨 (`letter`/`notice`) | 편지 배달 지연 + 게시문 + 기억·다시 읽기 동일 엔진 연동 | Phase 4 · 5 |

---

## 4. 디자인은 v1 그대로 (1.0 화면 가져오기 목록)

새 화면을 그리지 않는다. 화면은 1.0(`legacy/`)에서 원본 마크업·클래스·CSS를 옮기고 데이터 연결만 바꾼다.

- 색·간격·글꼴은 `src/shared/ui/tokens.css`, `base.css`, `src/styles/font.css` 토큰만 사용한다.
- 본문은 `ChatView`·`ReadView`·`MessageItem`, 폰은 `phoneUi.css`·`PhoneRoom`·`ChatPhoneView` 모습을 유지한다.

| 새로 필요한 것 | 1.0에서 쓸 부품 |
| --- | --- |
| 본문 사이 **연락/서신 N건** 캡슐(읽기 모드) | `Badge` + 작은 `Button` |
| 펼친 연락 묶음 | `PhoneRoom` / 편지 카드 렌더링을 본문 폭 안에 |
| 전환 확인(생성 1회 + 선택 입력) | `Dialog` + `Field` |
| 장면에 있는 사람(출석) | `ChipPicker` 칩 |
| 형광펜의 '기억하게(Pin)' | `SelectionMenu`/`ContextMenu` 항목 하나, `highlight.ts` |
| 이번에 쓴 기억 | `SentPromptDialog` 확장 |
| 분기 목록 | `BranchTree` |
| 진행·취소·실패 | `TypingIndicator`, 기존 오류 표시 |
| 읽던 자리 | `readPos.ts`, `bookmarks.ts` |

| 구분 | 1.0 화면 | 2.0에서 | 상태 |
| --- | --- | --- | --- |
| 그대로 | 앱 틀·사이드바·제목 표시줄(`AppShell`·`Sidebar`·`SidePanel`·`Titlebar`), 설정 틀 | 옮김 | 완료 |
| 그대로 | API 키·예산·코어 플러그인·서재 가져오기·린트·활동·로그 | 옮김 | 완료 |
| 그대로 | 페르소나, 캐릭터, 이미지(고르기 창 포함), 로어북, 테마, 프리셋 편집, 정규식 | 옮김 | 완료 |
| 그대로 | 처음 실행 안내(`Onboarding`), 글꼴 관리, 휴지통 UI | 옮김 | Phase 1 |
| 고쳐서 | 메모리 화면(`features/memory`) | 단기기억·월드 트래커·캐릭터 기억 3탭 패널 + 일기 뷰 | Phase 2-A |
| 그대로 | 폰 화면 전부(`features/phone`), 이모티콘·스티커, 캡처, 알림 + `feat/era-skin`(편지·게시문) | `threads` + `skin`으로 연결 | Phase 4 |
| 그대로 | 다시 읽기(`ReadView`), 형광펜·북마크·읽던 자리 | 사건 로그 순서 + 연락 캡슐 | Phase 4 |
| 고쳐서 | 스케줄 설정 | `schedules` + 바쁨 깨우기 | Phase 5 |
| 고쳐서 | 데이터(백업·동기화) | Phase 0 자동 DB 백업 → Phase 6 암호화 동기화 | Phase 0 · 6 |
| 미룸 | 상태창 스티커, 카드 프레임, 파티클, 모래성, 업적, 번역, TTS, 게임 플러그인(VN·2D 지도) | 2.0 직후~순차 이식 | Phase 6 / 2.0 뒤 |
