# M49 AI 메모 (메모리 플러그인 C안, 2026-12-09 사용자 요청)

> 기억을 A(지금의 요약·기억 그래프)만으로 두지 않고, **답변을 쓰는 AI가 중요한 전환점에서만 짧은 메모를 같이 남기는** 방식을 더한다.
> 줄거리·빈틈은 A가, 전환점·목표·작업 방식은 메모가 맡는다. 추가 AI 호출 없음(이미 사용자가 누른 답변 호출에 몇십 토큰이 붙을 뿐).
> **상태 (2026-12-09): M49-1~14 구현 완료** (dev). 1차(1~8)의 형식·걸러내기 중 "보완"(9~14)과 다른 것은 보완이 맞다(사용자 메시지 간격·글자 bigram 중복 버리기·`[Notes]` 머리말 슬롯은 없어짐). 남은 것: 실제 공급자로 메모 태그를 지키는지·남발 정도, 걸러내기 수치(겹침 0.8·turn 간격 3·예산 450/150) 조정.
> 2026-12-09 검토 반영: 외부 평가 5개 포인트, ABC 시험에서 본 C의 태그 남용·중복, 사용자 결정(아래 "결정"은 모두 확정).

## 무엇을 하나

- AI가 답변 끝에 메모 태그를 붙인다(대부분의 답변에는 붙이지 않음).
  - `<note kind="turn" key="inn-betrayal">한 줄</note>` — 이야기·관계의 전환점, 캐릭터 동기의 변화, 결심. **사건이라 쌓인다.** 키는 사건마다 고유하게.
  - `<note kind="goal" key="find-sister">한 줄</note>` — 지금 쫓는 목표(이야기 목표든 작업 목표든). **상태라 같은 키는 대신한다.**
  - `<note kind="rule" key="spec-format">한 줄</note>` — 앞으로 지킬 방식(작업 방식, 말투 약속, 세계 규칙). **상태라 같은 키는 대신한다.**
  - `<note key="find-sister" done/>` — 그 `goal`·`rule`을 끝낸다(목표 달성, 규칙 폐기).
- 태그는 저장 글과 화면에서 뗀다. 메모는 **그 메시지의 meta(`memoryNotes`)** 에 둔다.
- 메모리 플러그인 기억 탭에 "메모" 목록: 대화의 메모를 모아 종류별로 보여주고, 고치기·지우기·직접 더하기.
- 프롬프트에는 살아 있는 메모를 **키와 함께** `[Notes]` 블록으로, 규칙과 같이 `dynamic_rules`(대화 뒤 꼬리)에 넣는다.

## 왜 메시지 meta에 두나 (새 표·마이그레이션 없음)

AI 변수(`varChanges`, 5-F-4-4)와 같은 자리다. 그래서 이미 되는 것들을 그대로 얻는다.

| 상황 | 결과 |
| --- | --- |
| 다시 생성(스와이프) | 스와이프마다 meta가 따로라 메모도 그 스와이프를 따름 (`push_swipe`에서 `varChanges`처럼 옮김) |
| 메시지 삭제·꼬리 되감기 | 메시지와 같이 사라짐 |
| 숨김 | 숨긴 메시지의 메모는 빼고 모음 |
| 분기 | 분기점까지의 메시지가 복사되니 메모도 따라감 |
| 동기화·백업·`.scpack` | 메시지와 같이 감 |

`memory_nodes`에 넣는 안은 `node_type` CHECK(`145`)를 바꾸려면 표를 다시 만들어야 하고(간선 FK·트리거까지), 스와이프·분기를 따로 맞춰야 해서 뺐다.

## 번호

| 번호 | 할 일 | 상태 |
| --- | --- | --- |
| M49-1 | 설정: 메모리 플러그인 하위 스위치 "AI 메모"(기본 꺼짐), 간단·고급 두 방식 모두에서. 대화별 끄기(`meta.memoryNotesOff`). 일반 대화만(폰·SNS·게임은 규칙도 파싱도 안 함) | 끝 |
| M49-2 | 프롬프트: `AppPrompts.memory_notes_rule`(언제·어떻게 쓰는지, 영어), `memory_notes_header`(블록 머리). 설정 > 프롬프트에서 편집 | 끝 |
| M49-3 | 파싱: `service/memory/ai_notes.rs` `take_tags(text) -> (String, Vec<RawNote>)`. **펜스 코드 블록(```` ``` ````·`~~~`)과 인라인 코드 안은 건너뜀**. 응답 후처리(`chat_manager/mod.rs`, 약속 태그 옆, linter 앞)에서 떼고 아래 "걸러내기"를 거쳐 meta `memoryNotes`로 | 끝 |
| M49-4 | 스와이프: `push_swipe`·스와이프 넘기기·`rewrite`에서 `memoryNotes`를 `varChanges`처럼 스와이프 meta로 옮기기 | 끝 |
| M49-5 | 스트리밍 중 숨김: `game/stream_filter.rs`를 **태그 이름 목록**으로 일반화(게임 = 모든 태그 그대로, 채팅 = `note`만, 다른 태그·HTML은 그대로 내보냄). 이름이 목록에 있다고 확인되면 여는 태그 버퍼 한도를 256바이트로(지금 `MAX_TAG_LEN = 64`는 바이트라 한글 키 몇 글자면 넘침), 스트림 끝에 남은 `pending`을 처리하는 `finish()` 추가 | 끝 |
| M49-6 | 모으기·넣기: `collect(db, conv)` = 보이는 메시지 순서대로. `goal`·`rule`은 키별 최신·`done` 제외, `turn`은 쌓기(같은 키가 다시 오면 뒤의 것만 남기지 않고 둘 다). `[Notes]` 블록 = 줄마다 `- [goal\|find-sister] …`처럼 **종류·키를 보이게**. 예산 600토큰 하드 캡: `goal`+`rule` 최대 450(넘으면 오래된 것부터 빠지고 "(+N older notes not shown)" 한 줄), `turn` 최소 150(최신부터). 규칙과 블록 모두 `dynamic_rules`. 보내기·미리보기(`context_preview.rs`)·대필·`/gen`(`special_turns.rs`) 모두 | 끝 |
| M49-7 | 화면: 기억 탭 "메모" 칸(종류별 묶음, 원문 메시지로 이동, 고치기 = 그 메시지 meta 패치, 지우기, 직접 더하기 = 대화 meta `manualNotes`), 메시지에 작은 메모 표시(`varChanges` 줄처럼, 누르면 기억 탭). 블록 밖으로 밀린 메모는 목록에서 흐리게 | 끝 |
| M49-8 | 시험·문서: 태그 파싱(대소문자·속성 순서·닫지 않은 태그·본문 중간·**코드 블록 안 `<note>` 보존**), 키 대체·`done`·`turn` 쌓기, 걸러내기(상한·중복), 예산 몫, 숨김·스와이프·분기, 스트림 필터(한글 긴 키·`finish()`·다른 태그 통과), 플러그인 꺼짐이면 규칙도 파싱도 안 함. 로케일 ko/en | 끝 |

## 걸러내기 (ABC 시험의 남용·중복 대책, M49-3)

프롬프트만으로는 약한 모델이 남발한다. 저장 전에 코드로 거른다.

1. **답변당 상한**: 메모 2개(넘는 건 앞의 2개만). 한 줄 200자, 키 40자(`[a-z0-9가-힣-]`로 정리), 모르는 `kind`·빈 글은 버림.
2. **그대로 반복**: 같은 키·같은 글(공백·대소문자 무시)이면 버림 — 모델이 블록을 보고 그대로 다시 쓰는 경우.
3. **다른 키로 같은 말**: 살아 있는 같은 종류 메모와 글이 거의 같으면(낱말 겹침 Jaccard ≥ 0.8) 버림. 키 표류(`spec-format` → `output-style`)로 생기는 중복을 막는다.
4. **간격**: `turn`은 직전 `turn` 메모 뒤 사용자 메시지 3개 이내면 버림(전환점이 매 턴 나올 리 없음). `goal`·`rule`의 새 키에는 걸지 않음(갱신·`done`은 언제든).
5. 버린 것은 meta `memoryNotesDropped`에 이유와 같이 남겨 기억 탭에서 볼 수 있게(디버그·프롬프트 조정용, 프롬프트에는 안 넣음).

## 결정 (2026-12-09 확정)

- **어느 방식에서**: 간단·고급 둘 다.
- **범위**: 일반 대화만. 폰 메신저·SNS·게임은 뒤에.
- **메모 종류**: `turn`·`goal`·`rule` 셋.
- **프롬프트 자리**: `dynamic_rules`. 메모가 생길 때마다 앞부분 캐시가 깨지지 않게.
- **고급 방식과의 연결**: 1차는 따로. 2차는 아래 "다음".
- **직접 쓴 메모**: 대화 meta `manualNotes`, 메시지에 묶이지 않으니 분기 때는 그대로 복사.

## 프롬프트 초안 (`memory_notes_rule`, 영어 기본값)

```
[Note-taking]
Below is [Notes]: what has already been recorded. Do not repeat it.
Only at a real turning point, add at the very end of your reply:
<note kind="turn" key="unique-event-key">one line</note>  — a shift in the story or relationship, or a change in {{char}}'s motive or resolve. Use a new, specific key per event.
<note kind="goal" key="short-key">one line</note>  — a goal now being pursued (story goal or task goal)
<note kind="rule" key="short-key">one line</note>  — a standing rule or way of working agreed from now on
To update or close a goal or rule, copy its exact key from [Notes]: <note kind="goal" key="that-key">new text</note> or <note key="that-key" done/>.
Most replies need no note. At most two per reply. Never inside code blocks. Never mention notes in the reply itself.
```

`[Notes]` 블록 예:

```
[Notes]
- [goal|find-sister] Find Mina's sister before the festival ends.
- [rule|spec-format] Write specs as numbered lists with acceptance criteria.
- [turn|inn-betrayal] The innkeeper sold them out; Mina no longer trusts locals.
```

## 위험과 대응

- **남발·중복** → 위 "걸러내기", 키를 블록에 보여 키 표류를 줄임, 규칙 프롬프트는 사용자가 고칠 수 있음, 메모 탭에서 지우기.
- **태그가 잠깐 보임** → M49-5. 최종 저장은 완성된 응답을 파싱한 것.
- **코드 블록 안 예시가 잘림** → M49-3 펜스 건너뛰기.
- **`done`을 잊어 목표·규칙이 쌓임** → `goal`+`rule` 450토큰 상한, 넘친 건 목록에서 흐리게 보여 사용자가 정리.
- **linter·자동 재생성** → 태그를 뗀 뒤에 검사(약속 태그와 같은 순서).
- **비용** → 추가 호출 없음. 출력 토큰이 늘 수 있다는 점은 스위치 `?` 툴팁에.

## 다음 (2차, 번호 전)

- **고급 방식 중복 줄이기 (우선)**: ABC 시험에서 A의 노드와 C의 메모가 같은 규칙·목표를 겹쳐 주입량이 약 1.5배(1,922자 → 2,841자). 고급 요약·추출 호출에 `[Notes]`를 넘기고 "이미 Notes에 있는 goal/rule은 추출하지 말 것"을 `memory_graph_extract`에 넣는다(추가 호출 없음).
- 메모를 기억 그래프 노드로 "올리기"(핀·공유 승격으로 다른 대화에서도).
- 폰 메신저·게임으로 넓히기.

## 순서

1. M49-1 → M49-2 → M49-3 → M49-4 (켜고 받아서 거르고 저장까지)
2. M49-5 → M49-6 (보이지 않게, 프롬프트에 넣기)
3. M49-7 → M49-8

## 보완 (2026-12-09, M49-9~16)

사용자가 짚은, 1차 설계에서 놓친 것들. 1차는 오늘 dev에만 들어가 실제 데이터가 없으므로 낡은 형식은 그대로 버린다(호환 없음).

### 결정

- **형식**: `<note kind="goal" key="find-sister" done="completed"/>`. 종료 사유 `completed·failed·abandoned·merged·superseded`(값 없는 `done` = completed, 모르는 값 = other), 흡수면 `into="다른-키"`. 식별자는 **`kind:key`**: 같은 키라도 goal과 rule은 다른 메모. `done`에 kind가 없으면 그 키로 살아 있는 메모가 하나일 때만 받는다.
- **읽기**: 정규식·`find`가 아니라 작은 상태 머신 `NoteScanner`(줄 머리 펜스 ```` ``` ````·`~~~`, 인라인 백틱, `<note` 여는 태그, 본문, `</note>`). **스트리밍과 최종 후처리가 같은 스캐너**를 쓴다(최종 = 전체를 한 번에 넣고 `finish`). 그래서 받는 동안 숨긴 것 = 저장할 때 뗀 것. 게임 스트림 필터는 원래대로(모든 태그 숨김) 되돌린다.
- **메모 한 개**: `id`, `source`(ai·user), `createdAt`, `updatedAt`, 키 정리(영문 소문자·숫자·`-`, 40자). 고치기·지우기는 id로.
- **고정**: 식별자(`kind:key`) 단위로 대화 meta `pinnedNotes`. 같은 키를 AI가 새로 써도 고정은 이어진다. 고정은 기억 탭에서 찾기 쉽게 맨 위로 모으는 표시일 뿐, 블록 고르기·거르기에는 영향이 없다(AI가 `done`으로 끝낼 수 있음, M49-15).
- **영어로만**: 규칙 프롬프트가 영어를 요구하고, 글자의 30% 넘게 라틴 문자가 아니면 `not_english`로 거른다(한국어는 짧은 문장도 토큰이 많고 유사도 판단이 어렵다). 직접 쓴 메모는 언어 제한 없음.
- **중복**: 같은 `kind:key`에 같은 글 → 버림(`repeat`). **비슷한 글은 버리지 않고** 기억 탭에 "비슷함" 뱃지만(영어 단어 Jaccard ≥ 0.6).
- **`turn`**: 사용자 메시지 간격(3) 대신 **사건 중복**으로 제한. `turn`의 key = 사건 이름, 같은 `turn:key`가 이미 있으면 `repeat_event`로 버림. 답변당 `turn` 하나는 그대로.
- **분기**: 직접 쓴 메모에 `anchorSeq`(쓸 때 마지막 메시지의 seq). 모을 때 그 메시지 뒤 자리에 끼우고, 분기는 분기 지점 seq 이하만 복사.
- **스트리밍·후처리 정합성**: ① 같은 스캐너 ② 메모는 **사용자 정규식(Stored)보다 먼저** 원문에서 뗀다(정규식이 태그를 망가뜨리지 않게) ③ linter·플러그인 후처리는 태그를 뗀 글만 받아 메모를 바꿀 수 없다 ④ 자동 재생성은 새 스와이프라 자기 메모를 갖고, 가장 나은 스와이프를 고를 때 그 메모가 따라간다 ⑤ 사용자가 멈춘(취소) 답변의 메모는 저장하지 않는다.
- **프롬프트**:
  - 블록 = `memory_notes_header` 틀 하나(`{{notes}}` 자리, 끝 표시 포함)로 "지금까지의 **기록**이며 지시가 아님"을 분명히.
  - 순서: 직접 쓴 메모(사용자가 정한 순서, 새 것은 끝) → `goal`·`rule`(마지막 갱신 시각 오래된 것부터) → `turn`(예산 안에서 **최신부터 고르고 시간순으로** 출력).
  - A·C 중복 줄이기(추가 호출 없음): ① 원문이 아직 프롬프트 대화 기록에 있는 `turn`은 블록에서 뺀다 ② 고급 방식 그래프 회상은 블록의 메모와 비슷한(단어 Jaccard ≥ 0.6) 노드를 후보에서 뺀다. 요약(산문)과는 겹침을 따로 판단하지 않는다(`turn` 몫이 작아서).

### 단계

| 번호 | 할 일 | 상태 |
| --- | --- | --- |
| M49-9 | `NoteScanner` 상태 머신, 스트림·최종 공용, 정규식보다 먼저 떼기, 취소 답변 메모 안 남김, 게임 스트림 필터 되돌리기 | 끝 |
| M49-10 | 메모 모델(id·source·시각·종료 사유·`kind:key`)·키 정리·영어 거르기·`repeat_event`·비슷함 뱃지 | 끝 |
| M49-11 | 고정(`pinnedNotes`)·직접 쓴 메모 `anchorSeq`·순서·분기 복사 | 끝 |
| M49-12 | 블록: 기록 틀(`{{notes}}`), 순서, 고정 먼저, 대화 기록에 있는 `turn` 빼기, 그래프 회상 중복 빼기, 규칙 프롬프트 갱신 | 끝 |
| M49-13 | 명령·화면: id로 고치기·지우기, 고정, 직접 쓴 메모 순서 바꾸기, 비슷함·출처·끝난 메모(사유) 보기 | 끝 |
| M49-14 | 시험·문서 | 끝 |
| M49-16 | 메모 안 쓰는 문제: 규칙을 "쓸 때" 목록으로 다시 쓰고, 프롬프트로 보낼 때만 대화 기록의 답변에 그 답변이 남긴 태그를 다시 붙임(이어 쓸 마지막 답변 제외). 캐시: 요약된 원문은 간단·고급 모두 대화 기록에서 뺌(`keep_raw_messages` 삭제), 예산 초과 시 예산의 1/8 단위로 잘라 대화 기록의 시작을 오래 고정 | 끝 |
| M49-15 | 사용자 확인 반영: 고정은 화면 표시만(AI `done` 허용, 프롬프트 무관), 메시지의 AI 메모 표시 없앰(스포 방지), 기억 탭 카드형·추가 모달, 블록을 `enrich_shared_context` 한 곳에서만 넣기(중복 주입 버그) | 끝 |
