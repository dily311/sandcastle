# 중장기 계획 (로드맵) — 할 일만

> 작업 규칙은 `.claude/CLAUDE.md`, 지금 하는 일·확인 남은 것은 `plans/current-milestone.md`, 결정의 근거는 ADR(`docs/아키텍처 결정 기록 (ADR) — 프로젝트 전반.md`)에 있다.
> **끝난 항목은 여기 두지 않는다.** 2026-11-30까지 끝난 항목(구현 위치·완료 기준·확인 기록)은 `docs/로드맵 완료 항목.md`, 그 뒤 끝난 것은 `docs/마일스톤 기록.md`에 적고 여기서 지운다.
> 각 항목은 `번호 이름 — 무엇을. 어디: 파일. 완료: 기준` 순서로 적는다. 번호 하나 = 커밋 하나. **결정 필요**는 합의 전 구현하지 않는다.
> 코드 주석의 "CLAUDE.md 3-B" 같은 표기는 예전에 계획이 CLAUDE.md에 있을 때의 것이다 — 번호는 이 파일·완료 항목 문서의 번호와 같다.

## 단계 한눈에 (2026-11-30)

| 단계                 | 상태                           | 남은 것                                           |
| -------------------- | ------------------------------ | ------------------------------------------------- |
| 1 기본 완성도·안정성 | 거의 끝 (M1~M11, M23~M27, 1-K) | 1-E-3 서명 결정, 1-F 일부, 1-G-4 실계정 확인      |
| 2 데이터 관리·동기화 | 끝 (M12~M15)                   | 1-F-3-4 시험                                      |
| 3 AI 기능 확장       | 끝 (M17~M21)                   | —                                                 |
| 4 게임 엔진 확장     | 끝 (M29)                       | R2 사용자 확인, 5-E-13 남은 확인                  |
| 5 사용자 경험·자동화 | 진행 중 (5-A·5-C·5-H~5-L 끝)   | **5-P 기억 그래프(지금)**, 5-N 컨텍스트 패널, 5-B 에이전트, 5-C 나머지 |
| 6 생태계·확장성      | 6-D만 끝                       | 6-A·6-B·6-C·6-E·6-F                               |

## 정식 릴리스(1.0) 기준 (2026-11-27 합의) — 상태

> 정식 릴리스 뒤에는 마이그레이션 합치기 예외를 더 쓰지 않는다(`.claude/CLAUDE.md` DB 규칙). 그래서 아래 기준이 "그 뒤로는 데이터 형식을 옛 버전과 맞춰 가야 하는 시점"이기도 하다.

| 기준 | 내용 | 상태 |
| --- | --- | --- |
| R1 폰 ↔ 대화 연동 | 이은 일반 대화와 폰 대화가 서로의 내용·요약·같은 시각을 앎 (ADR-034) | 구현·실제 공급자 확인 끝 (M28) |
| R2 게임 템플릿 전환 | 대화 템플릿, 같은 세션을 비주얼노벨·대화 화면으로 번갈아 열어도 진행이 같음 | 구현 끝 (M29), **사용자 확인 남음** |
| Q1 다국어 | 하드코딩 0, ko·en 키 같음, 영어로 모든 화면 한 번 | 코드·CI 끝, **영어 검수·안쪽 화면 순회 남음** (5-C-2-10) |
| Q2 실환경 확인 | 공급자 4종 채팅·스트리밍·그림, Android 실기기 점검표, 드라이브 두 기기, 백업 → 새 설치 복원 (결과 표) | **남음** |
| Q3 품질 | clippy 180 이하, 흔들리는 시험 0, CI(E2E 포함) 통과 | clippy 45·CI 통과, **흔들리는 시험 2개 원인 확인 남음** (current-milestone) |
| Q4 배포 | 서명 키 결정, 태그로 Windows 설치 파일·Android apk | **1-E-3 결정 남음** |
| Q5 형식 동결 | 릴리스 직전 마이그레이션 정리 여부, `.scbackup`·`.scpack`의 `format_version` 호환 규칙(6-A 최소판) | **남음** |
| Q6 접근성 최소선 | 키보드만으로 주요 흐름, 포커스, 아이콘 버튼 이름, 움직임 줄이기, 응답 끝 알림 | 끝 (M30) |
| Q7 UI 반응 시간 | 단순 이동·UI 반응 100ms 이내, 1000개 이상 데이터에서도 | 1-K-3에서 측정·개선(홈 → 대화 열기 약 73ms), **다른 화면 측정 남음** |

**1.0 밖 (그 뒤)**: 5-B 에이전트, 6-B·6-C·6-E·6-F, 5-C-2를 뺀 5-C.

## 할 일

### 5-P 구조화 기억 그래프 (`memory_graph`, ADR-042, 2026-12-01 합의)

> 별도 코어 플러그인 `memory_graph`(기본 꺼짐, `memory`·`summary`와 무종속). 상세 기획: `plans/채팅 장기 기억시스템 재설계 기획.md`. 1차는 백업 포함·동기화 제외(`UNSYNCED_TABLES`, PC↔모바일 수동 큐레이션 미동기화 한계 명시), 임베딩은 Ollama/LM Studio + 외부 API로 먼저 닫는다. 추출·회상 품질을 먼저 검증하기 위해 코어 기반(`5-P-1`~`3`) 뒤 이력·분기·크로스-DB outbox·휴지통 고도화(`5-P-4`) 순서로 진행한다.

- 5-P-1 슬림 코어 저장소·상태 머신 — 코어 플러그인 `memory_graph` 등록, `app.db` 마이그레이션 `145_memory_graph.sql`(코어 6개 테이블: `memory_nodes`, `memory_edges`, `memory_node_sources`, `memory_proposals`, `memory_tombstones`, `memory_extract_cursors` — `conversation_id`/`game_session_id` FK 분리, SQL `CHECK`/`UNIQUE`, `UNSYNCED_TABLES`), `memory.db` v2(`pragma_table_info` 무손실 이관·`vectors.role`·`node_vectors`), `NodeLifecycle`(직전 상태 복원 + `dedupeKey` 복원 충돌)·`PromotionState`·`ProposalStatus`(`target_rev` CAS, `reinforce`는 `rev` 제외) 전이 함수, 기본 CRUD, Read-Side `app.db` `lifecycle` 검증. 어디: `src-tauri/src/sys/plugins.rs`, `src/shared/stores/plugins.svelte.ts`, `db/migrations/103_memory_graph.sql`, `db/change_tracking.rs`, `service/memory/store.rs`, `service/memory_graph/`, `service/data/tests.rs`. 완료: SQL 제약·상태 전이·`superseded` 복원·`dedupeKey` 복원 충돌·`reinforce` 시 `rev` 불변 & `target_rev` CAS 유지·`user_version=0` 기존 `vectors` 이관·실제 `.scbackup` 백업/복원 라운드트립·동기화 번들 제외·기존 `memory` 회귀 테스트 통과.
- 5-P-2 추출 파이프라인(`chat`·`phone.msg`)·최소 목록 뷰·한국어 품질 골든셋 — 확정 버퍼 커서, `service/ai/structured.rs` 기반 4액션(`create|update|reinforce|skip`) 추출기 + `targetId` 화이트리스트 + `confidenceLevel` enum + 모델별 임계값 프로필(`EmbeddingThresholds`) 기반 로컬 단순 추출·보수적 `reinforce` + 보수적 tombstone 차단(상태전환 예외) + 원본 편집/삭제(`sourceStale`, 옵션형 자동 삭제) + 최소 기억 목록 UI(필터·인라인 편집·제안 수락/거절·원본 점프) + 한국어 대화 100턴+ 골든셋 평가. 어디: `service/memory_graph/extract.rs`, `commands/memory_graph.rs`, `src/features/memory/MemoryGraphList.svelte`, `src/locales/{ko,en}/`. 완료: 가짜 공급자 검증 + 골든셋 환각 `targetId` DB 유입 0%, 중복 생성률 `< 10%`, 잡담 오탐률 `< 15%`, 100턴당 토큰·비용 표 기록.
- 5-P-3 회상·정적 캐시 스냅샷·`ContextCacheDiag` 통합 — 이벤트 기반 정적 기억 스냅샷(`(tier, created_at, id)` 정렬 + 블록 해시·변경 사유 → `ContextCacheDiag`·`ContextMeter` 표시), 동적 회상(관련성 절대 하한 게이트 + `N < 20` 소표본 안정화 + 1-hop 확장 + MMR + 토큰 예산), `meta.info.memoryRecall` 관측성, 기존 `memory` 동시 활성화 시 폴백/예산 캡. 어디: `service/memory_graph/recall.rs`, `static_block.rs`, `service/chat/chat_manager.rs`, `service/prompt/prompt_manager.rs`, `commands/chat.rs`, `src/features/character/contextCache.ts`, `ContextMeter.svelte`. 완료: `recallCount`/`reinforceCount` 증가 시 정적 해시 불변, 캐시 사유 UI 표시, 관련성 하한·소표본 테스트 통과 + 골든셋 회상 적중률 `Recall@K >= 80%`.
- 5-P-4 변경 이력·자립 분기 복제·다중 출처 Tombstone·크로스-DB Outbox·휴지통 연동 — `146_memory_graph_history.sql`(`memory_node_revisions` 4컬럼 명시 시간축 + `timeline_epoch`, `memory_tombstone_sources`, `memory_vector_outbox`, 모두 `UNSYNCED_TABLES`), `memory_nodes.rev == MAX(revision.rev)` 강제(`reinforce` 제외), `branch_conversation` 자립 분기 복제(`shared` 포함 `local` 강등 복제 + 외부 `shared` 스냅샷 복제 + `sources` 필터·분기 메시지 ID 재매핑 + `after_json` 새 ID 치환 + 커서 `last_extracted_id = NULL`), `trash.rs` 커서 정리·벡터 outbox 연동, 인덱스 전체 재구축. 어디: `db/migrations/104_memory_graph_history.sql`, `service/memory_graph/{branch.rs,sync_index.rs,repo.rs}`, `commands/chat.rs`, `service/data/trash.rs`, `service/data/tests.rs`. 완료: 이력 기반 분기 복제(`timeline_epoch` `seq` 재사용 방어·`shared` 강등)·다중 출처 tombstone·outbox 실패 재시도/전체 재구축·캐릭터/대화/페르소나 휴지통 이동·복원 테스트 통과.
- 5-P-5 메모리 캔버스 UI (SVG 엣지 + HTML 카드) — 월드 좌표 pan/zoom 캔버스, 줌아웃 LOD(점 전환) + 뷰포트 컬링, 드래그 연결(`user_linked`), `Local/Candidate/Shared` 영역 드래그 승격·강등, 잠긴 노드 `memory_proposals` 고스트 노드 UI, 원본 점프. 어디: `src/features/memory/MemoryCanvas.svelte`, `MemoryNodeCard.svelte`, `memoryGraph.svelte.ts`, `src/locales/{ko,en}/`. 완료: `npm run check`·`i18n:check`·`a11y:check`·`vitest` 통과, 대량 노드 LOD/컬링 및 키보드 접근성 확인.
- 5-P-6 모드 확장(`phone.sns`·`game`) 및 2차 온디바이스 로컬 임베딩 — `phone.sns` 사용자 개입 필터·배치 요약 추출, `game` `dedupeKey` 멱등 규칙 추출(`user_delete` tombstone 존중)·세이브 롤백 `timeline_epoch`/`stale` 처리, `EmbeddingBackend` 온디바이스 런타임(옵트인 다운로드·텍스트 전용·`float16` 금지 + sanity check·쿼리/문서 접두사 분리·Android RAM 가드). 어디: `service/memory_graph/extract_sns.rs`, `extract_game.rs`, `adapter/local_embed.rs`. 완료: SNS 자기강화 차단·게임 `user_delete` 차단/되감기 멱등·온디바이스 검증 테스트 통과.

### 5-N AI 호출 컨텍스트를 오른쪽 패널에서 (2026-11-30 사용자 요청)

> SNS(5-M-11·12)에서 만든 모양 — 그 기능을 쓰는 화면의 오른쪽 패널 "컨텍스트·프리셋" 탭에 보낼 내용(실제 조립 결과, AI 호출 없음)과 (붙일 경우) 그 기능의 프리셋 — 을 다른 AI 호출에도 붙인다. ADR-040 추가 5-M-11·12.

- 5-N-0 범위 — **결정 필요**: 곳마다 ① 보낼 내용 보기만 ② 기본 프리셋까지(응답 몫·온도·월드인포를 프리셋에서) 중 무엇을 붙일지, 그 기능의 화면이 없는 호출(자동 요약·선톡 등)은 어디서 보일지.
- 5-N-1 폰 프로필 꾸미기 (`phone_generate_profile`)
- 5-N-2 일과 만들기 (`generate_phone_schedule`)
- 5-N-3 넘어가기 요약 (`phone_switch_summary`)
- 5-N-4 대화 요약 (요약 플러그인, 자동·지금 요약)
- 5-N-5 대필 (ghostwrite)
- 5-N-6 번역·그림 프롬프트 쓰기
- 5-N-7 엿보기·선톡 (대화 조립 경로 — 보낸 프롬프트는 이미 있음, 패널로 모으기)
- 5-N-8 게임 (AI 진행·씬 규칙)

### 남은 작업 (1.0 전)

- 1-E-3 서명 — **결정 필요**: Windows 코드 서명 인증서(비용), Android 서명 키 보관 방법. (Q4)
- 1-F-1-1 SDK 기능 목록 노출 — 커뮤니티 플러그인 SDK 객체에 `apiVersion`·기능 목록을 노출(플러그인이 기능 감지), `docs/플러그인 만들기.md`에 SDK 범위 정책 절. 어디: `service/community/runtime.rs`, `manifest.rs`.
- 1-F-2 결정 — **결정 필요**: 감사표(`docs/ADR 미결 정리.md`)의 폐기할 항목.
- 1-F-3-4 동기화 남은 시험 — 앱 업데이트로 스키마 판이 다른 기기와의 실제 병합(양방향), 드라이브 이어 올리기 시험.
- 1-G-4 구독형 잔여 실계정 확인 — NovelAI·ElevenLabs 실계정 응답을 보고 "기타"로 모은 값을 정리.
- 5-C-2-10 영어 마무리 — 사용자 영어 검수(어색한 표현) 반영, 게임 편집기·이미지·로어북 편집 등 안쪽 화면의 영어 순회. (Q1)
- 5-E-13 게임 캐릭터 모션 이어 하기 — 남은 내용 확인 필요(5-E-22·23과의 관계).
- Q2·Q5·Q7 — 위 표의 남은 것. 시작할 때 번호를 나눈다.

### 1.0 뒤

**5-B AI 에이전트** (플러그인 `agent`, 기본 off, 새 ADR 필요)

- 5-B-1 ADR — 할 수 있는 일(도구 목록), 승인 방식, 실행당 최대 단계·토큰.
- 5-B-2 도구 등록소 — 읽기 도구(캐릭터·로어북·대화 찾기)와 쓰기 도구(로어북 항목, 프로필 수정, 게임 씬 초안). 도구마다 필요한 권한을 선언(Least Privilege).
- 5-B-3 제안 → 승인 — 쓰기 도구는 원본을 바로 바꾸지 않고 "제안"을 만들고, 사용자가 바뀌는 부분을 보고 승인하면 적용.
- 5-B-4 실행 루프 — 에이전트 실행 하나 = 작업 하나. 단계마다 시도·도구 호출을 기록(`agent_*` 테이블), 언제든 멈춤.
- 5-B-5 첫 사용처 — ① 로어북 정리 도우미 ② 대화 → 캐릭터·사용자 프로필 갱신 제안 ③ 게임 씬 초안.
- 5-B-6 화면 — 진행 중 단계, 도구 호출 내역, 승인 대기 목록.

**5-C 접근성 나머지** — 글자 크기·줄 간격 설정, 테마 편집기의 대비 경고, 화면 낭독 전체 지원. 시작할 때 번호를 나눈다.

**6단계 — 생태계 및 확장성**

- 6-A 형식 명세 — `.scpack`·`.tgame`·`.scbackup`·테마 JSON을 문서로 적고 `format_version` 호환 규칙(최소판은 Q5). 다른 앱 카드 가져오기 범위를 넓히고 내보내기도.
- 6-B 선언형 확장 묶음 — 코드가 없는 것(프롬프트·정규식 묶음·linter 규칙·테마·HTML 상태창)을 파일 하나로 주고받기. 가져올 때 내용을 미리 보여주고 HTML/JS가 있으면 표시.
- 6-C 게임 iframe SDK 재개 (ADR-003 보류, 게임 ADR-002) — 외부 HTML/JS 게임과 사용자 템플릿. 호스트 전용 커맨드와 게임이 부를 수 있는 커맨드를 나눈다.
- 6-E 문서와 예제 — 사용 설명서, 예제 캐릭터·게임, 제작 안내.
- 6-F 공유 방법 — **결정 필요**: 온라인 저장소는 운영 비용과 책임이 따르므로 파일·링크 가져오기부터. AGPL-3.0이 확장 배포에 주는 조건도 정리.

### 아이디어 (번호 전)

`plans/idea.md` — 일반 대화에서 일과 쓰기(약속 기록·지난날 한 줄 요약), 변수 트리거 프롬프트 주입, 챕터 자동 나누기 등. 하려면 여기에 번호를 받는다.
