# 기억 시스템 개편 계획 (v3: 코드 검토 반영)

> v2(사용자 초안)를 실제 코드와 맞춰 고친 판. 바뀐 핵심은 **원문 제외 기준을 추출 커서가 아니라 "요약 조각이 덮은 메시지 id"로 잡는 것**이다.

## 확정된 결정

| # | 결정 |
|---|---|
| 1 | **기억 방식은 하나만**: `간단 = summary`(지금 그대로) / `고급 = memory_graph`(`memory` 검색·색인을 흡수). 동시에 켤 수 없다. |
| 2 | 요약 주기 **N(기본 10, 4..=50)** 과 **원문 유지 K(기본 20)** 를 따로 둔다. |
| 3 | 요약과 추출은 **한 번에 호출**이 기본, **로컬 모드(`local_simple_mode`)에서만 나눠서** 호출한다. |
| 4 | N은 **메시지 수**로 센다. user→assistant 사이에서 끊지 않도록 경계만 맞춘다. |
| 5 | 기존 테스트 데이터는 옮기지 않는다. 간단 방식의 `conversation_summaries`는 그대로 쓴다. |
| 6 (v3) | **원문 제외 = 유효한 요약 조각이 덮은 메시지 id 집합**. 추출 커서(`memory_extract_cursors`)는 추출 전용으로 그대로 둔다. |
| 7 (v3) | 짧은 대화도 N·K 규칙대로 제외한다 (프롬프트 앞부분이 N개마다만 바뀌어 캐시가 오래 맞는다). "창이 넘칠 때만 제외"는 후속 옵션. |

---

## 0. 현재 구조와 개편 뒤

| 플러그인 id | 지금 | 개편 뒤 |
|---|---|---|
| `summary` | 프롬프트 창 밖으로 밀린 메시지만 롤링 요약 (600토큰, `conversation_summaries`) | **간단 방식**: 그대로 |
| `memory` | 청크 임베딩 색인 + 뜻 검색 + 원문 청크 자동 회상 | 카탈로그에서 제거. 기능은 고급 방식 안으로 (`MemorySetting`은 그대로 유지) |
| `memory_graph` | 커서 뒤 메시지 30개씩 구조화 추출 + 노드 회상 | **고급 방식**: 조각 요약·추출 → 요약된 원문은 프롬프트에서 제외 → 회상 시 근거 원문 인용 |

---

## 1. 목표 동작 (고급 방식)

```mermaid
flowchart TD
    A["기억 탭: '기억 만들기'"] --> B["미리보기: 메시지 수 · 조각 수 · 예상 토큰"]
    B -->|확인| C["초기 처리 (TaskManager, run_by=user)"]
    C --> D{"로컬 모드?"}
    D -->|아니오| E["1회 호출: summary + rollup + actions(+quote)"]
    D -->|예| F["요약 호출(summary+rollup) → 기존 단순 추출"]
    E --> G["조각 저장(덮은 id 포함) · 노드 반영 · 추출 커서"]
    F --> G
    G -->|다음 조각| D
    G --> H["auto_extract = on"]
    H --> I["응답 저장 후: 확정됐고 요약 안 된 메시지 ≥ N?"]
    I -->|예| D
```

프롬프트 배치:
1. 시스템·캐릭터·정적 기억(핀/공유) — 캐시 앞부분 고정
2. `[Story so far]` 롤업 + 최근 조각 요약(최대 3개) — `system_rules` 끝(정적 블록 뒤). N개마다 바뀜
3. 원문 history: 유효 조각이 덮은 메시지는 빼되 **마지막 K개 원문은 항상 유지**
4. 동적 회상: 노드 + 근거 원문 인용(P7) → 예산이 남으면 원문 청크
5. 사용자 입력

원칙:
- **제외는 저장된 조각이 덮은 id만**. 요약이 없거나 실패하면 원문이 그대로 남는다 (구조로 보장되는 fail-safe).
- 유효 조각 = `from_seq` 순으로 처음부터 이어지고 `stale = 0`인 조각들. 중간에 stale이 있으면 그 뒤 조각은 제외에 쓰지 않는다.
- 동기화로 들어온 메시지, 숨김을 푼 메시지처럼 조각에 id가 없는 메시지는 seq가 범위 안이어도 원문으로 남는다.
- 마지막 `confirm_tail`개는 미확정으로 보고 요약하지 않는다.
- 조각 크기: `clamp(프리셋 컨텍스트 한도 × 0.25, 2k, 12k)` 토큰, 최대 40개 메시지.

---

## 2. 단계별 작업

진행 순서: **P1 → P2 → P3 → P5(최소 무효화) → P4 → P7 → P6 → P8**

**상태 (2026-12-06): P1~P8 구현 완료** (dev). 남은 것: 실제 모델로 요약·추출 품질 확인, 대화 데이터가 큰 경우 첫 "기억 만들기" 비용 체감 확인.
(P5를 P4 앞에: 제외가 켜지기 전에 편집·삭제 반영이 있어야 한다.)

### P1. 기억 방식 택1 + `memory` 흡수
- `sys/plugins.rs`
  - `CATALOG`에서 `memory` 제거, `id::MEMORY` 상수 제거.
  - `pub const EXCLUSIVE: &[(&str, &str)] = &[(SUMMARY, MEMORY_GRAPH)]`, `exclusive_with(id)`.
  - `enabled_in`: 둘 다 true면 `memory_graph`만 켠 것으로 본다 (동기화·옛 설정 방어).
  - `CorePlugin.exclusive_with: Option<&'static str>` 노출.
- `commands/settings.rs::update_feature_setting(id, true)`가 짝을 끄고 둘 다 이벤트로 알린다.
- 시작 시 정리(`plugins::normalize`): `feature["memory"]` 키 삭제, 둘 다 켜져 있으면 `summary` 끔. 데이터는 옮기지 않는다(결정 5).
- 호출부 교체: `commands/memory.rs`(3곳), `memory/maintain.rs`, `context_preview.rs`(2곳)의 `MEMORY` → `MEMORY_GRAPH`.
  청크 색인·회상은 `MemorySetting.auto_recall` 스위치가 계속 별도로 막는다 (유료 임베딩은 별도 off 스위치 규칙).
- 프론트: `MemorySection` 맨 위에 **기억 방식: 끔 / 간단 / 고급** 선택. `ChatPanel` 기억 탭은 방식에 따라 하나만. 로케일 `corePlugins.items.memory` 삭제.
- 테스트: 배타 전환, 둘 다 true 해석, 정리 함수.

### P2. 저장소·설정
- 마이그레이션 `148_memory_summary.sql`:
  `memory_summaries(id, conversation_id, from_seq, to_seq, msg_ids /*JSON 배열*/, text, rollup, tokens, edited_by_user, prev_rollup, stale, created_at, updated_at)`
  - 조각 하나가 행 하나. `rollup`은 "이 조각 직전까지(최근 3개 조각 제외)의 줄거리". 롤업을 조각마다 두면 뒤쪽이 무효가 돼도 앞 조각의 롤업이 그대로 맞다.
  - `UNSYNCED_TABLES`에 추가 (기억 그래프 테이블과 같은 정책).
  - 대화 휴지통 스냅샷: FK `ON DELETE CASCADE`로 같이 지운다 (기억 그래프 테이블처럼 백업 포함·동기화 제외).
- `MemoryGraphSetting`: `summary_every`(10), `recall_quotes`(`important`). (`keep_raw_messages`는 M49-16에서 삭제: 요약된 원문은 모두 대화 기록에서 뺀다)
- 프롬프트: `AppPrompts`에 `memory_graph_summarize`(로컬 모드 요약 전용), 추출 프롬프트에 요약·롤업·인용 지시 추가.

### P3. 요약 엔진 (`memory_graph/summarize.rs`)
- 순수 함수
  - `confirmed(msgs, confirm_tail)`: 추출과 같은 확정 규칙.
  - `plan_chunk(msgs, covered, cap_tokens, cap_msgs, min_msgs)`: 확정됐고 덮이지 않은 메시지에서 다음 조각. user로 끝나면 그 user를 뒤로 미룬다.
  - `valid_prefix(rows)`: 이어지는 non-stale 조각.
- 한 조각 처리 `run_chunk`
  - 추출 커서가 조각 끝 이상이면 **요약만** (수동 추출로 커서가 앞선 경우). 조각 중간이면 조각을 커서에서 자른다.
  - 기본: 1회 구조화 호출(`actions` + `summary` + `rollup`), `max_tokens` 3000. 로컬: 요약 호출(1200) → 기존 `run_extract`.
  - `summary`가 비거나 없으면 조각을 저장하지 않는다 (원문 유지). 추출 결과는 그대로 반영.
  - 롤업: 조각이 4번째 이상이면 "직전 롤업 + 밀려나는 조각 요약"을 접어 새 롤업(최대 ~400단어). 아니면 직전 롤업을 그대로.
- `run_bootstrap`: 조각을 순서대로, 조각마다 저장. 취소 가능, 진행률 이벤트.
- 훅(`hooks.rs`): `AUTO_EXTRACT_MIN_MESSAGES` 대신 `summary_every`. 실패하면 그 대화는 N개가 더 쌓일 때까지 다시 시도하지 않는다(메모리 가드).
- 명령: `memory_summary_status`, `memory_summary_preview`, `run_memory_summary(mode: bootstrap|now)`, `reset_memory_summary(from_id?)`, `save_memory_rollup`, `undo_memory_rollup`.

### P5. 무효화·분기 (최소)
- `update_message`: 내용이 바뀌거나 `hidden`이 바뀌었고 그 id를 덮은 조각이 있으면 → 그 조각 `stale = 1`.
- `delete_message`: 덮은 조각 → stale. 꼬리 삭제(`on_tail_rollback`)면 `to_seq > new_max` 조각 삭제.
- stale 뒤 조각은 제외에 쓰이지 않으므로 원문이 자동으로 돌아온다. 재요약은 버튼으로만 (stale 조각부터 끝까지 지우고 다시 처리).
- 분기: `branch_conversation`에서 `to_seq ≤ 분기 seq` 조각만 복제, `msg_ids`는 seq로 새 id에 다시 매핑.

### P4. 요약된 원문 빼기
- `HistoryItem.message_id: Option<String>` 추가(직렬화 안 함). `ContextManager`가 채운다.
- `memory_window::window_ids`를 위치 매칭이 아니라 history의 `message_id`로 계산 (기존 버그: hidden 말고도 pending·seenOnly를 빼서 위치가 어긋남).
- `summarize::apply_to_context(db, conv, keep_k, &mut context) -> Option<Applied>`: 제외 + 블록 반환. `recall_setup` **전**에 부르고, 블록은 `enrich_context` 뒤 `system_rules` 끝에 넣는다.
- 적용 경로: 보내기(`mod.rs`), 미리보기(`context_preview.rs`), 대필·`/gen`(`special_turns.rs` — 요약 블록과 제외를 함께).
- 응답 meta `memorySummary { excluded, chunks, tokens }` → ContextMeter에 표시.

### P7. 회상 근거 원문 인용
- 추출 스키마의 각 항목에 `quote`(원문 그대로, 최대 150자)·`quoteMsgId`. 저장 전 정규화 부분 문자열 검사, 없으면 버림. `memory_node_sources.meta_json = {"quote": ...}` (마이그레이션 불필요).
- 회상: 상위 노드에 대해 근거 메시지를 **지금 글**로 다시 읽음. 해시가 다르면 휴리스틱(노드 키워드와 가장 많이 겹치는 문장), 숨김·삭제면 뺌, 근거가 history 창 안이면 붙이지 않음(window를 회상 함수에 넘김).
- 예산: 인용 하나 ≤ 100토큰, 합계 ≤ 회상 예산 40%. 인용을 붙인 노드의 근거는 청크 폴백에서 뺀다(지금처럼).
- 설정 `recall_quotes`: `off` / `important`(기본: 약속·관계·선호 또는 핀·잠금) / `all`.
- `GraphRecallHit.quote`, `quote_message_id`는 `#[serde(default)]` (옛 meta의 재생성 재사용이 조용히 깨지지 않게).

### P6. UI
- 기억 탭 상태 카드: `요약됨 312/340 · 다음 요약까지 6개 · 원문 유지 20개` + **[기억 만들기] / [지금 요약] / [다시 만들기]**.
- 롤업 편집·되돌리기, 조각 목록(범위 이동, stale 표시, 여기부터 재요약).

### P8. 테스트·문서
- 순수 함수: `plan_chunk`, `valid_prefix`, `exclude_summarized`, 인용 검증, 휴리스틱 문장 선택, 인용 예산.
- 통합: 요약 실패 시 원문 유지, 덮지 않은 id(동기화·숨김 해제)는 유지, 편집 → stale → 원문 복귀, 꼬리 삭제, 분기 복제, 배타 전환.

---

## 3. 뒤쪽 "장기 기억 설계·캔버스 검증안"에 대해
대부분 이미 구현돼 있다: MMR(λ 0.75), `user_linked` 우선 1-hop, recency decay, 승격 게이트(importance ≥ 0.7), tombstone, 실제 주입된 노드만 `recall_count` 갱신, 목록 뷰(`MemoryGraphList`). 칸반 대신 목록 뷰에 승격 상태 필터를 붙이는 쪽이 싸다. 이번 개편 범위 밖.
