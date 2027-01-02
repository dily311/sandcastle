# 상태창 표현력 강화·히스토리 연결·정규식 상태창 브리지 설계 (최종 확정안)

- **작성일**: 2026-12-28 (아스트라 1차 감사 P0 5건·P1 15건·P2 10건 + 2차 감사 P0 2건·P1 6건 전량 반영)
- **대상**: Sandcastle v3 (`crates/tavern`, `crates/story-core`, `crates/memory-core`, `src-tauri`, `src/{app,pages,ui,lib,i18n}`)
- **상태**: 확정 (아스트라 2차 승인 조건 8건 전량 반영)

## 1. 목적과 범위

Sandcastle v3의 `status_panel` 변수 엔진과 UI를 세 가지 축으로 고도화한다.

1. **선언형 상태창 템플릿 (`render_panel()`)**: JavaScript 실행 없이 `{{#if}}` / `{{#elif}}` / `{{#else}}` / `{{/if}}`, `{{#unless}}` / `{{/unless}}`, `{{percent::...}}`, `{{gauge::...}}`를 안전하게 렌더링하고, 편집기 미리보기를 Rust 단일 진실 소스(진단 포함)로 통합한다.
2. **변수 변경 히스토리 UI 연결 (`storyVariableHistoryV1`)**: 턴(`seq`)별 그룹화, 변경 순서(`ordinal`), 출처(`message` / `manual` / `script` / `regex_bridge`), 발화자, 숨김 구문이 완전히 제거된 평문 문맥 발췌(`excerpt`)를 사이드바·팝오버·인라인 상태창에 연결한다.
3. **정규식 상태창 → 변수 브리지 & 가져오기 보조**: 커뮤니티(SillyTavern / RisuAI) 정규식 상태창을 **`StatusPanel` 내장 구조화 변수 입력 어댑터(`RegexBridgeRule`) + 예약 이벤트 메타데이터(`bridgeEffects`)**로 승격해 안전하게 변환·연동하고, 단일 파일(`.png`/`.json`)과 아카이브(`.charx`/`.zip`) 가져오기 직후 자동 감지·변환 마법사를 제공한다.

### 비목표 (Non-Goals)
- 상태창 HTML 내부 JavaScript 실행 허용 (Tauri CSP와 `<Frame>` 정책 완화 금지).
- DB 스키마 마이그레이션 추가 (기존 `library_items` 및 `event.meta_json` 예약 키 구조 유지).
- 유료 LLM 호출을 사용하는 자동 변환 (분석·변환은 100% 결정론적 Rust 로직, 비용 0건).
- 과거 채팅 로그 전체에 대한 자동 소급 브리지 변환 (별도 후속 기능).

---

## 2. 보안 및 재생 불변량 (Slice A — 최우선 선행 계약)

### 2.1 상태창 네트워크 완전 격리 (`Frame.svelte`, P0-01)
`in_address()` 문자열 검사만으로는 조건부 이미지·CSS 선택자·`<style>` 분기를 통한 URL 오라클 정보 유출을 차단할 수 없다. 따라서 상태창은 네트워크 자체를 구조적으로 차단한다.

- `src/ui/Frame.svelte`에 `mode?: "content" | "status-panel"` 속성을 추가한다(기본 `"content"`).
- `mode === "status-panel"` 불변량:
  1. 전역 `app.settings?.externalMedia` 설정과 일회성 허용(`once`)을 **무시**한다.
  2. `htmlViewV1`을 절대 호출하지 않는다.
  3. 외부 미디어 허용 버튼(`data-external`)을 생성하지 않고, `external.ts`에서 외부 URL(`src`, `srcset`, `poster`, `href`, CSS `url(...)`)을 조용히 제거한다(`data:`/`blob:`/`#`만 허용).
  4. 항상 `sandbox="allow-same-origin"` + `srcdoc` + CSP `default-src 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:`로 렌더링한다.
  5. `Status.svelte`, `PanelEditor.svelte`, `RegexBridgeDialog.svelte` 등 모든 상태창 렌더링 지점에 `mode="status-panel"`을 강제한다.
- **합격 기준**: 전역 외부 미디어 허용 상태에서도 상태창의 어떤 조건 분기·변수 조합에 대해서도 외부 네트워크 요청 0건.

### 2.2 숨김 구문 제거 및 AI 읽기 권한 통일 (P0-04)
- `crates/story-core/src/events.rs`의 `strip_hidden_tags()`가 `<updateVar>`, `<recall>`, `<note>`뿐 아니라 setter 매크로(`{{setvar::...}}`, `{{addvar::...}}`, `{{incvar::...}}`, `{{decvar::...}}`)도 제거하도록 `tavern::strip_variables`와 계약을 통일한다.
- 이로써 과거 원문 기억 검색(`scan_events_for_recall()`), 전역 검색, 프롬프트 `told()`, 일반 표시(`Look::draw()`) 모두 숨김 setter가 검색어 매칭·점수·발췌문에 노출되지 않는다.
- `crates/tavern/src/variables.rs`에 `VariableState::expand_for_prompt(&mut self, template: &str)`를 추가하고 `src-tauri/src/prompt.rs`가 이를 호출하도록 전환한다:
  - 정의된 변수(`self.defs.get(key)`)가 `ai_read == false && ai_write == false`이면 `{{getvar::key}}`는 빈 문자열을 반환한다(비공개 변수의 프리셋·로어북 유출 차단).
  - 미정의 매크로 변수는 기존 SillyTavern 카드 호환을 위해 읽기 허용.

### 2.3 가시성 및 `notice:variables` 메타 검증 (P0-05)
- `story_variable_history_v1`은 기존 `readers()` → `scope_of()` → `replay_for_viewers()` 경로만 사용하며, 발췌문 생성을 위해 별도 SQL로 원본 사건을 재수집하지 않는다.
- `"scene"` 조회는 기존 Sandcastle의 `SceneAll` 장면 독자 정책을 따르며, DM·편지·그룹 등 비공개 채널은 `ChannelViewers` + `active_persona`로 엄격 격리한다.
- `notice:variables` 이벤트 메타데이터에서 `varScope == "audience"`인데 유효한 비공개 `varChannel`이 누락·모순된 경우는 `validate_reserved_event_meta` 및 재생 시 명시적으로 거부한다(`"scene"` 폴백 금지).

### 2.4 변수 쓰기 방식(`VariableUpdateMode`), 예약 메타 `bridgeEffects`, 응답당 `maxStep`, 재생성 `upto` (P0-1, P0-2, P1-01, P1-02, P1-07)
`crates/tavern/src/variables.rs`의 `VariableDef`에 기본값이 `Native`인 선택적 필드를 추가한다(구버전 JSON과 100% 하위 호환).

```rust
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableUpdateMode {
    #[default]
    Native,
    RegexBridge,
}
```

- `VariableDef` 추가 필드: `#[serde(default)] pub update_mode: VariableUpdateMode`.
- **브리지 출처 위조 원천 차단 (예약 메타데이터 `bridgeEffects`)**:
  - 브리지 업데이트는 **절대 `event.body`에 텍스트·태그로 직렬화하지 않는다**(모델의 `<updateVar>{"bridge":...}</updateVar>` 위조 및 `<note .../>`·중괄호 깨짐 문제를 구조적으로 원천 차단).
  - 브리지 결과는 구조화된 `Vec<BridgeEffect>` (`{ "key": String, "value": Value }`)로 예약 이벤트 메타데이터 **`bridgeEffects`** (비활성 스와이프는 **`otherBridgeEffects`**, 이어쓰기는 `continuationJournal[i].bridgeEffects`)에만 기록한다.
  - 등록 위치 (기존 `scriptEffects` / `otherScriptEffects`와 완전히 동일한 5곳):
    1. `crates/story-core/src/scripts.rs`: `RESERVED_EVENT_META_KEYS`에 `"bridgeEffects"`, `"otherBridgeEffects"` 추가 및 `validate_reserved_event_meta()`에서 스키마·크기 검증(일반/외부 이벤트 쓰기에서 설정 불가).
    2. `crates/story-core/src/visibility.rs`: `INTERNAL_EVENT_META_KEYS`에 `"bridgeEffects"`, `"otherBridgeEffects"` 추가.
    3. `crates/story-core/src/events.rs`: `events_mentioning()` 후보 조회에 `OR json_extract(e.meta_json,'$.bridgeEffects') IS NOT NULL` 추가, 스와이프 교체(`("bridgeEffects", "otherBridgeEffects")`), `AppendContinuation` 저널 세그먼트 보존.
    4. `src-tauri/src/script_runtime/reply.rs`: 스와이프 교체 목록에 `("bridgeEffects", "otherBridgeEffects")` 추가.
    5. `src-tauri/src/variables.rs`: `replay_for_viewers`가 세그먼트별 `bridgeEffects`를 **`trusted = false`**(비신뢰 AI 데이터, `tainted = true`, `source = VariableStepSourceV1::RegexBridge`)로 재생.
- **권한 규칙 (`apply_checked`)**:
  - `trusted == true` (사용자 수동 편집 및 승인된 스크립트): `Native`와 `RegexBridge` 모두 허용, `max_step` 면제.
  - `trusted == false` (AI 응답 본문 또는 `bridgeEffects`):
    - `event.body`의 `<updateVar>` / setter 매크로: `update_mode == Native && ai_write`인 변수(또는 미정의 매크로)만 허용. `RegexBridge` 변수에 대한 본문 setter는 거부.
    - 예약 메타 `bridgeEffects`: **최종 병합된 유효 정의**가 `update_mode == RegexBridge && ai_write`인 변수만 허용. `Native` 변수·`ai_write == false` 변수·미정의 키는 거부.
- **프롬프트 출력 분리 (`prompt.rs` + `VariableState::prompt_sections()`)**:
  - `Native` 변수 중 읽기/쓰기 허용 항목이 있으면 기존 `prompts.variables` 템플릿(`<updateVar>` 지시 포함)을 사용한다. 단, `Native` writable 변수가 0개이고 읽기 전용/브리지 변수만 있으면 `<updateVar>` 출력 지시를 생략하고 현재 상태 요약 블록만 제공한다.
  - `RegexBridge` 변수 중 `ai_read || ai_write` 항목은 현재값 요약 블록에 포함하되 `<updateVar>` 작성 대상에서 제외한다.
  - 사용자 지정 `utilityPrompts.variables` 커스텀 오버라이드가 설정된 경우 기존 동작을 존중하며 임의로 덮어쓰지 않는다.
- **응답당 `maxStep` 누적 기준 & 재생성 `upto` (P1-02, P1-07)**:
  - `VariableState`에 이벤트(응답) 단위 시작 수치(`event_baselines: BTreeMap<String, f64>`) 컨텍스트를 도입한다(`begin_event()` / `end_event()`).
  - 한 응답(continuation 포함 전체 결합 이벤트 1건 단위) 안에서 신뢰되지 않은(`trusted == false`) 변경이 여러 번 들어와도 이벤트 시작 시점의 `baseline` 기준 `[baseline - max_step, baseline + max_step]` 범위로 클램프한다(최초 미설정 변수의 첫 설정은 `min..max`만 적용).
  - **`prompt.rs` 재생성 시 변수 재생 기준 수정 (P1-07)**: `without` (`exclude_seq`)이 지정된 재생성 요청에서는 `variables::replay_for_viewers(..., Some(without - 1))`로 재생해 폐기될 이전 응답의 변수값이 새 프롬프트에 남지 않도록 한다.

---

## 3. 설계 ① — 선언형 상태창 템플릿 (Slice B)

### 3.1 자원 상한 및 증분 HTML 문맥 추적 (P1-15)
| 항목 | 상한 |
|---|---:|
| 템플릿 입력 (`MAX_TEMPLATE_BYTES`) | 100 KiB (기존) |
| 블록 중첩 깊이 (`MAX_TEMPLATE_DEPTH`) | 16 |
| 표현식 중첩 깊이 (`MAX_EXPR_DEPTH`, 괄호 + 단항 `not`/`!`) | 32 |
| 표현식당 토큰 수 (`MAX_EXPR_TOKENS`) | 256 |
| 전체 템플릿 토큰 수 (`MAX_TEMPLATE_TOKENS`) | 8,192 |
| 렌더링 출력 바이트 (`MAX_RENDERED_PANEL_BYTES`) | 256 KiB |

- 기존 `in_address(&out)`의 매 호출 전체 재스캔(`O(N^2)`)을 폐기하고, 단일 패스 증분 상태 머신 `HtmlContext` (`Text` | `Tag` | `Attr` | `Address` | `Style`)로 교체해 전체 렌더링을 엄격한 선형 시간 `O(N)`으로 보장한다.
- 심층 방어: `HtmlContext::Address` 내부에서는 `{{getvar::...}}`, `{{percent::...}}`, `{{gauge::...}}`, `{{char}}`, `{{user}}`, 그리고 `{{#if}}`/`{{#unless}}` 블록을 출력하지 않고 진단을 남긴다.
- 출력 상한(`MAX_RENDERED_PANEL_BYTES`) 초과 시 반쪽 열린 HTML 태그를 반환하지 않고, **안전한 대체 출력**(빈 출력 또는 닫힌 고정 마크업)과 함께 `truncated = true` 및 진단 코드를 반환한다.
- 렌더링된 출력 문자열은 절대 재파싱하지 않는다.

### 3.2 템플릿 문법 및 평가 규칙 (P2-01 ~ P2-06)

#### 지원 태그
- 기존 호환: `{{getvar::key}}`, `{{char}}`, `{{user}}` (모두 HTML 이스케이프).
- 조건 분기:
  - `{{#if expr}} ... {{#elif expr}} ... {{#else}} ... {{/if}}` (`{{else if expr}}`, `{{else}}` 별칭 허용).
  - `{{#unless expr}} ... {{#else}} ... {{/unless}}` (`{{else}}` 허용, `elif` 불가).
  - **오류 시 부정 반전 금지**: `{{#unless bad_expr}}`에서 표현식 파싱 오류가 나면 `EvalError`로 처리해 블록을 건너뛰고 진단을 남긴다(절대 `!false == true`로 평가하지 않음).
- 백분율: `{{percent::key}}`, `{{percent::key::max}}`, `{{percent::key::min::max}}`
  - 생략된 `min`/`max`는 `VariableDef.min.unwrap_or(0.0)` / `VariableDef.max.unwrap_or(100.0)` 사용.
  - `max <= min`이거나 값이 유한 숫자가 아니면 `"0"`(잘못된 인자에는 진단 경고).
  - 출력은 순수 ASCII 정수 `"0"`~`"100"`만 생성(`((v - min) / (max - min) * 100.0).clamp(0.0, 100.0).round() as i64`).
- 게이지: `{{gauge::key}}`, `{{gauge::key::tone}}`, `{{gauge::key::max}}`, `{{gauge::key::max::tone}}`, `{{gauge::key::min::max}}`, `{{gauge::key::min::max::tone}}`
  - **문맥 제한 (P2-06)**: `HtmlContext::Text`에서만 HTML 요소를 출력한다. 속성·태그·`<style>`·주소 내부의 `{{gauge::...}}`는 거부(출력 안 함 + 진단 경고).
  - 인자 판정: 마지막 인자가 고정 enum `GaugeTone` (`accent | red | orange | yellow | green | teal | blue | purple | pink`, 대소문자 무시)과 일치하고 숫자가 아니면 `tone`으로 해석. `tone`은 항상 정적 `&'static str`로만 출력한다.
  - 출력 HTML:
    ```html
    <span class="sc-gauge" data-tone="pink" role="meter" aria-label="호감도" aria-valuenow="65" aria-valuemin="0" aria-valuemax="100"><span class="sc-gauge-track"><span class="sc-gauge-fill" style="width:65%"></span></span></span>
    ```
  - `Frame.svelte` 기본 `<style>`에 테마 토큰(`--color-line`, `--color-accent`, `--color-red`..`--color-pink`, `--radius-round`, `--space-6`)으로 `.sc-gauge*` 스타일을 주입한다(작성자 `<style>`의 테마 덮어쓰기는 표현 호환을 위해 허용).

#### 표현식 문법과 평가 표
- 우선순위: `or` / `||` < `and` / `&&` (단락 평가) < `not` / `!` < 비교(`==`, `!=`, `>=`, `<=`, `>`, `<`, `contains`, 연쇄 비교 `a < b < c`는 문법 오류) < `( expr )` | 리터럴 | 변수 참조.
- `and`, `or`, `not`, `contains`는 독립 단어 경계에서만 키워드로 인식한다.
- **피연산자 규칙 (P2-01, P2-02)**:
  - 따옴표 없는 식별자는 좌변·우변 **모두 변수 참조**로 통일한다(`{{#if hp >= maxHp}}`). 문자열은 반드시 따옴표(`"마법사"`, `'좋음'`)를 사용한다.
  - 공백·괄호·키워드가 포함된 키는 인용 문법 `getvar::"현재 체력"`을 우선 지원한다(단순 공백 키 `getvar::현재 체력`도 다음 연산자/구분자까지 호환 지원, 편집기 삽입 도우미는 공백·특수문자 포함 시 인용 문법 생성).
- **고정 평가 표 (P2-04)**:
  - `missing` (truthy) → `false`
  - `missing == missing2` → `false`, `missing == ""` → `false`
  - `50 == "50"` → `true`, `true == "TRUE"` → `true`
  - `"0"`, `"false"`, `"   "` (truthy) → `false`
  - `text contains ""` → `false`
  - 비숫자 순서 비교(`>`, `>=`, `<`, `<=`) → `false`

#### 오류 복구 정책 (P2-05)
| 상황 | 동작 |
|---|---|
| 알 수 없는 일반 `{{foo}}` | 원문 리터럴 유지 |
| 닫히지 않은 `{{#if}}` / `{{#unless}}` | 블록 전체 원문 리터럴 유지(**내부 지시문 평가 금지**) + 진단 |
| 고아 `{{else}}` / `{{#elif}}` / `{{/if}}` / `{{/unless}}` | 원문 리터럴 유지 + 진단 |
| 중복 `{{else}}` 또는 `{{else}}` 뒤 `{{#elif}}` | 해당 블록 평가 중단(빈 출력) + 진단 |
| 조건식 문법 오류 / 깊이 초과 | 해당 블록 평가 중단(빈 출력) + 진단 |
| 출력 상한 초과 | 안전한 대체 출력 + `truncated = true` + 진단 |

### 3.3 진단 포함 미리보기 IPC (`status_panel_preview_v1`, P2-07)
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PanelDiagnosticSeverityV1 {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PanelDiagnosticV1 {
    pub code: String,
    pub severity: PanelDiagnosticSeverityV1,
    pub start_byte: u32,
    pub end_byte: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StatusPanelPreviewV1 {
    pub html: String,
    pub diagnostics: Vec<PanelDiagnosticV1>,
    pub truncated: bool,
}
```
- `status_panel_preview_v1(data_json, character_name, user_name) -> Result<StatusPanelPreviewV1, IpcErrorV1>`
- `PanelEditor.svelte` 개선:
  - 디바운스 + 요청 세대 번호로 stale 응답 폐기.
  - `<Frame html={preview.html} mode="status-panel" ... />`로 실제 렌더러와 100% 일치하는 미리보기 및 진단 경고 표시.
  - Boolean 초깃값 입력을 자유 텍스트 대신 `<Select>`(`미설정` / `예(true)` / `아니요(false)`)로 개선.
  - 저장 시 기존 `updateMode`, `bridges`, `conversionId` 필드를 손실 없이 보존.
  - `example()` 개선(숫자 변수에 `{{gauge::key}}` + `{{percent::key}}%` 생성) 및 문법 삽입 버튼(`조건문`, `게이지`, `백분율`) 제공.

---

## 4. 설계 ② — 변수 변경 히스토리 UI 연결 (Slice C)

### 4.1 백엔드 DTO·출처·순서·성능 (P1-11, P1-12, P1-13)
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VariableStepSourceV1 {
    Message,
    Manual,
    Script,
    RegexBridge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VariableStepV1 {
    pub seq: String,
    pub ordinal: u32,
    pub at_ms: String,
    pub key: String,
    pub from_json: Option<String>,
    pub to_json: String,
    pub source: VariableStepSourceV1,
    pub actor_name: Option<String>,
    pub excerpt: Option<String>,
}
```
- **출처 우선순위**: `script == true` → `Script` > `bridgeEffects` → `RegexBridge` > `e.kind == KIND` (`"variables"`) → `Manual` > 그 외 → `Message`.
- **`ordinal`**: 같은 `seq` 안에서 적용된 0-기반 순서. 동일 `seq`에 `Message`·`RegexBridge`·`Script`가 섞여도 정확한 적용 순서를 보존한다.
- **전용 평문 발췌문 (`tavern::history_excerpt`, P1-11)**:
  - `Manual` 및 독립 bookkeeping 사건은 항상 `None`.
  - `Message` / 메시지에 귀속된 `Script` / `RegexBridge`:
    1. `<think>`, `<thinking>`, `<reasoning>`, `<thought>`, `<style>`, `<script>`, `<status>`, `<updateVar>`, `<recall>`, `<note>`, `<sms>`, `<letter>` 블록 제거(닫히지 않은 민감 블록은 끝까지 버림).
    2. setter 매크로(`{{setvar::...}}` 등) 및 불완전 setter 제거.
    3. 카드/HTML 태그 제거(내부 표시 텍스트는 유지), Markdown 이미지/링크 주소 제거(`![alt](url)` → `alt`, `[text](url)` → `text`).
    4. 연속 공백을 한 칸으로 정규화.
    5. 말줄임 `…` 포함 최대 100자로 절단(비어 있으면 `None`).
- **성능 격리 (P1-13)**:
  - `replay_for_viewers_with_options(..., include_excerpts: bool)`로 분리해 `story_variables_v1`, 프롬프트 생성, 스크립트 실행은 `include_excerpts = false`로 발췌문 생성 비용 0을 유지한다.
  - `story_variable_history_v1`만 `include_excerpts = true`로 호출하며, 같은 `seq`의 발췌문은 이벤트당 1회만 계산한다.

### 4.2 프런트엔드 히스토리 UI (P1-12, P1-13, P2-08)
- **비동기 경쟁 방지**: `VariableSteps.svelte` / `Status.svelte`에서 `story.id`·`personaEpoch` 변경 시 이전 이력을 즉시 비우고, 단조 증가 `reqId`로 지연된 이전 IPC 응답을 폐기한다.
- **그룹화·정렬·키**:
  - `seq` 단위(`BigInt(seq)` 내림차순 = 최신 턴 우선)로 묶고, 그룹 내부는 `ordinal` 오름차순 유지.
  - Svelte `#each` 키는 반드시 `` `${step.seq}:${step.ordinal}` `` 사용.
  - 숫자 증감(`+10`, `-5`)은 `JSON.parse` 결과가 실제 `typeof value === "number"`일 때만 계산.
  - 시각은 이야기 시간(`atMs`) 기준으로 표시.
  - 사건 이동: `Message` / 메시지 귀속 `RegexBridge` / 발췌문이 있는 `Script` 행은 클릭 시 `app.show(story.id, seq)`로 해당 메시지로 이동. `Manual` 및 원문 없는 독립 `Script`는 이동 버튼을 비활성화(또는 이동 없는 배지로 표시)해 엉뚱한 다음 메시지로 튀는 문제(P2-08)를 방지한다.
- **사이드바 / 팝오버 (`Status.svelte`, `inline = false`)**:
  - 상단 보기 전환(`Filters.svelte`): **현재 상태** / **변화 기록**.
  - **변화 기록** 보기: 키 필터 칩(`전체` + 변화가 있었던 키) + 턴별 카드(발화자·출처 배지·이야기 시각·문맥 발췌·변경 목록).
  - **현재 상태** 보기의 개별 변수 시계 아이콘도 보강된 `VariableSteps`(출처·발췌 포함)를 표시한다.
- **인라인 상태창 (`Status.svelte`, `inline = true`)**:
  - 하단에 컴팩트한 **변화 기록** 토글 버튼 배치(기본 접힘, 열 때만 `storyVariableHistoryV1` 로드, 최근 15개 턴 표시 + "더 보기").

---

## 5. 설계 ③ — 구조화 정규식 상태창 브리지 & 가져오기 보조 (Slice D)

### 5.1 데이터 모델 (`StatusPanel` 내장 브리지)
```rust
pub const MAX_BRIDGES_PER_PANEL: usize = 16;
pub const MAX_TOTAL_ACTIVE_BRIDGES: usize = 32;
pub const MAX_TRIM_STRINGS: usize = 16;
pub const MAX_TRIM_STRING_BYTES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegexBridgeCapture {
    pub group_index: u32,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RegexBridgeRule {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_item_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_hash: Option<String>,
    pub find_regex: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trim_strings: Vec<String>,
    #[serde(default)]
    pub substitute_regex: MacroMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_depth: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_depth: Option<u32>,
    pub captures: Vec<RegexBridgeCapture>,
    #[serde(default = "default_true")]
    pub strip_match: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BridgeEffect {
    pub key: String,
    pub value: serde_json::Value,
}
```
`StatusPanel` 추가 선택 필드:
- `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub bridges: Vec<RegexBridgeRule>`
- `#[serde(default, skip_serializing_if = "Option::is_none")] pub conversion_id: Option<String>`

`parse_status_panel()` 검증 추가:
- `bridges.len() <= MAX_BRIDGES_PER_PANEL`.
- 각 `RegexBridgeRule`:
  - `find_regex`가 `compile_for_analysis()` 통과, `substitute_regex != MacroMode::Raw`.
  - `trim_strings.len() <= MAX_TRIM_STRINGS`, 각 항목 `len() <= MAX_TRIM_STRING_BYTES`.
  - 모든 `capture.group_index`가 `1..captures_len` 범위 안이고, `capture.key`가 유효 키이며 해당 패널의 `variables`에 `update_mode == RegexBridge && ai_write`로 정의되어 있어야 함.

### 5.2 안전한 실행 파이프라인 및 경로별 정책 (P0-1, P0-2, P1-3 ~ P1-8)
- **실행 범위 고정 (`Prepared`, P1-8)**:
  - `prompt.rs`에서 현재 생성 요청의 **채널·화자·host·cast 범위**(`prompt::Library::load()`와 동일한 기준)에 해당하는 활성 `StatusPanel`들의 브리지 목록(최대 `MAX_TOTAL_ACTIVE_BRIDGES = 32`)과 최종 병합된 `VariableState.defs`를 `Prepared` 구조체에 고정한다. 비공개 DM 채널에서 무관한 캐릭터의 브리지가 실행되는 일을 차단한다.
- **실행 순서 (`src-tauri/src/generation.rs`)**:
  ```text
  AI 응답 스트림 (reply / regenerate / continue 전용; Ghostwrite·UtilityGen 제외)
   → SceneStreamFilter::finish() (<sms>/<letter>/reasoning 분리)
   → 기존 Stored 정규식 (lint_reply_preserving_open_boundary / lint_continuation_segment)
   → 전용 RegexBridge 적용 (tavern::apply_regex_bridges)
       ├─ 기존 숨김 블록(<updateVar>/<recall>/<note>/<think>/<thought>/{{setvar::...}}) 스팬은 매칭 제외
       ├─ 남은 예산 계산: budget = MAX_CHANGES.saturating_sub(native_body_changes)
       ├─ 각 규칙 순차 적용 (패널 우선순위 순, 비겹침 좌→우 매칭)
       ├─ 선택적 미참여 그룹(None)은 건너뛰어 기존값 보존
       ├─ 각 캡처 키의 최종 유효 정의가 `RegexBridge && ai_write`이고 타입 변환 성공할 때만 수용
       ├─ 예산 초과·매칭 오류·유효 업데이트 0건이면 해당 매칭의 원문 보존(부분 손실 금지)
       ├─ strip_match 적용 시 가시 본문이 비어 버리면(상태창만 있는 응답) 원문 가시 텍스트 보존 + bridgeEffects만 기록
       └─ 출력: (clean_body, Vec<BridgeEffect>) (키별 최종 유효값 1건씩)
   → 이벤트 저장 (event.body = clean_body, meta_json.bridgeEffects = effects)
      (Held draft 생성 시 draft 메타에 함께 저장하고, 채택 시 재적용 금지)
   → 기존 가시성 기반 변수 재생 (replay_for_viewers, trusted = false)
  ```
- **경로별 명시적 계약 (P1-5)**:
  - `reply` / `regenerate` / `continue`: 완료 시 1회 적용 (`continue`는 단일 segment 내 완성 블록만 처리, 경계 분할 블록은 원문 보존).
  - `Ghostwrite` / `UtilityGen`: **명시적 제외** (미실행).
  - `Held draft`: 초안 생성 시 1회 적용해 보관하고, 채택(commit) 시 재적용 금지.
  - `Keep` (중단 부분 응답 보관, `generation_keep.rs`): v1 미적용(미완성 블록 보존).
  - `EditBody`: v1 미재실행(기존 `bridgeEffects` 유지, 필요 시 수동 편집으로 변수 조정).
  - `Prompt` / `Display` / `WorldInfo` / `UserInput`: **절대 미실행**.
  - 스트리밍 중에는 원본 상태창 텍스트가 임시 표시되다가 확정 시 정리됨(민감 정보 은닉 기능 아님).
  - 카드/아카이브 내보내기(`tavern_io.rs`): 내장 브리지는 `status_panel` 항목 안에 유지되며 캐릭터 카드의 기존 `regex_scripts`를 덮어쓰지 않음(P2-10).

### 5.3 컴파일러 기반 분석기 & 치환 토큰 파서 (`crates/tavern/src/regex_bridge.rs`, P1-06, P1-07, P2-09)
- `regex_engine.rs`의 컴파일 함수와 치환 토큰 파서(`$1`, `$10`, `$01`, `$0`, `$$`)를 `pub(crate)`로 공유해 실행기와 분석기가 100% 동일한 그룹 인덱스·플래그·치환 의미를 사용한다.
- `re.captures_len()`과 `re.capture_names()`를 단일 진실 소스로 캡처 목록을 만들고, 원본 패턴 텍스트 스캔은 라벨·타입(`Number`/`Boolean`/`Text`)·범위(`min`/`max`) 힌트 추론에만 사용한다.
- **적합도 등급 (`RegexBridgeEligibilityV1`, P2-09)**:
  - `Automatic`, `ReviewRequired`, `TemplateOnly`, `Unsupported`.
- 구조화 경고 코드(`RegexBridgeWarningV1`): `stripped_script`, `inline_event_handler`, `unsupported_cbs`, `macro_mode_raw`, `whole_match_ref`, `out_of_range_capture`, `no_captures_found`, `prompt_overlap_hint`, `existing_key_collision`.
- **샘플 시험 실행**: 분석 IPC에서 `sample_text`가 주어지면 실제 컴파일된 규칙으로 캡처 결과(`key -> value`)와 제거될 본문 구간을 미리 반환한다.

### 5.4 아카이브 감지 확장 & 원자적·멱등 변환 IPC (P1-3, P1-4, P1-9, P1-14)
1. **`TavernArchiveImportResultV1` 확장**:
   - `pub created_regex_item_ids: Vec<String>` 추가.
   - `tavern_io.rs`의 모든 아카이브 가져오기 경로(`.charx`, ZIP 캐릭터, ZIP 독립 정규식, ZIP 프리셋 정규식, `settings.json` 정규식)에서 `kind == "regex"` 생성 ID를 수집한다.
2. **신규 IPC 계약**:
   - `regex_detect_status_panels_v1(item_ids: Vec<String>) -> Result<Vec<DetectedRegexStatusPanelV1>, IpcErrorV1>`
   - `regex_analyze_status_panel_v1(item_id: String, script_index: u32, sample_text: Option<String>) -> Result<RegexBridgePlanV1, IpcErrorV1>`
   - `regex_convert_to_status_panel_v1(input: RegexConvertInputV1) -> Result<RegexConvertResultV1, IpcErrorV1>`
     - 단일 `execute_write()` 트랜잭션 순서 (**멱등성 검사를 해시 검사보다 먼저 수행**, P1-3):
       1. 원본 `regex` 항목 조회(미삭제·종류 검증, `scope`/`scope_id` 확보).
       2. **멱등성 검사 우선**: 동일 `(scope, scope_id)`에 같은 `conversion_id`를 가진 `status_panel`이 이미 있으면:
          - 요청 핵심 내용(`source_item_id`, `script_index`, `mode`, 정규화된 `panel_json`)이 같으면 기존 결과를 그대로 반환(원본이 이미 비활성화되어 해시가 바뀌었더라도 성공!).
          - 다른 내용이면 `CONFLICT` 오류 반환.
       3. **동시성 해시 검사**: 현재 원본 스크립트의 `source_hash == expected_source_hash` 확인(불일치 시 stale 오류).
       4. **서버 정규화 및 검증 (P1-4)**:
          - `mode == Pure`: 서버에서 `panel.bridges.clear()` + 모든 변수 `update_mode = Native`로 강제 정규화.
          - `mode == Bridge`: 브리지 규칙의 `find_regex`·`trim_strings`·`substitute_regex`·`min_depth`·`max_depth`는 원본 스크립트에서 서버가 직접 채우고(`MacroMode::Raw` 거부), 매핑된 모든 변수가 `update_mode == RegexBridge && ai_write`임을 검증한 뒤 `parse_status_panel` 통과 확인.
       5. 원본과 같은 `scope`/`scope_id`에 `status_panel` 업서트.
       6. `disable_original == true`일 때만 원본 `regex` 배열의 해당 스크립트만 `disabled = true`로 수정(나머지 스크립트와 `raw_json` 보존).
     - 다른 `conversion_id`로 동일 원본을 다시 변환하는 것은 명시적 새 패널 생성으로 허용하되, 감지 결과에 `already_converted: bool` 힌트를 함께 내려 UI에서 안내한다.

### 5.5 프런트엔드 진입점 & UX (P1-14, P2-10)
1. **`imports.svelte.ts` + `ImportDialog.svelte`**:
   - 단일 파일(`tavernImportV1`)의 `createdItems` 및 아카이브(`tavernImportArchiveV1`)의 `createdRegexItemIds`를 모아 `regexDetectStatusPanelsV1` 일괄 호출(감지 실패는 가져오기 실패로 처리하지 않음).
   - 후보가 1개 이상이면 `quiet = true`여도 `ImportDialog`를 표시하고, 감지 배너 + **"변수 상태창으로 바꾸기"** 버튼으로 `RegexBridgeDialog`를 연다.
2. **`RegexGroup.svelte` & `RegexDialog.svelte`**:
   - 각 정규식 행/편집 대화상자에서 언제든 **"변수 상태창으로 바꾸기…"**로 `RegexBridgeDialog` 실행 가능.
   - `RegexDialog.svelte`의 낡은 문구 `regex.displayLater`를 실제 동작에 맞게 갱신한다.
3. **`RegexBridgeDialog.svelte`**:
   - 추출된 변수 편집(이름·종류·초깃값·최소/최대·AI 읽기/쓰기) + 변환 모드(`자동 연동 브리지` / `순수 상태창 전환`).
   - **원본 비활성화 기본값 (P2-10)**: 순수 화면용(`markdownOnly && !promptOnly`) 정규식의 브리지 모드에서는 과거 메시지 호환을 위해 기본값 `false`(유지) + 안내 문구; 순수 상태창 모드에서는 기본값 `true`.
   - 샘플 응답 캡처 시험 + `statusPanelPreviewV1` 기반 `<Frame mode="status-panel">` 실시간 미리보기 + 경고/가이드 표시.

---

## 6. 구현 순서 및 회귀 테스트 기준

| 순서 | 슬라이스 | 핵심 범위 | 필수 검증 |
|---|---|---|---|
| 1 | **Slice A** — 보안·재생 계약 | `Frame.svelte` `status-panel` 격리, `strip_hidden_tags` setter 제거 통일, `expand_for_prompt` `ai_read` 차단, `notice:variables` 메타 검증, 예약 메타 `bridgeEffects`/`otherBridgeEffects` 5개소 배선, `VariableUpdateMode` + 응답당 `maxStep` + 재생성 `upto = seq - 1` | S01, B03, B04, B07, H01 |
| 2 | **Slice B** — 선언형 템플릿 | `render_panel_with_diagnostics()`(`#if`/`#elif`/`#else`/`#unless`/`percent`/`gauge`/증분 `HtmlContext`/자원 상한), `status_panel_preview_v1`, `PanelEditor.svelte` | S02~S04, T01~T03 |
| 3 | **Slice C** — 히스토리 | `history_excerpt()`, `VariableStepV1` (`ordinal`, `source`, `actor_name`, `excerpt`), `include_excerpts` 분리, `Status.svelte` + `VariableSteps.svelte` (사이드바 + 인라인) | H01~H05 |
| 4 | **Slice D** — 정규식 브리지 | `regex_bridge.rs` (컴파일러 기반 분석기 + `apply_regex_bridges`), `Prepared` 범위 고정 + `generation.rs` 통합, `TavernArchiveImportResultV1` 확장, 원자적·멱등 IPC 3종, `RegexBridgeDialog.svelte` + `ImportDialog` + `RegexGroup`/`RegexDialog` | B01~B06, I01~I04 |

모든 슬라이스 완료 후 호스트에서 `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace --all-targets --features phase0-fault-inject -- -D warnings`, `cargo test --workspace`, `export-bindings` 0-diff, `pnpm check`, `pnpm test:run`(디자인 토큰 검사 + 대비 검사 포함)을 100% 통과시킨 뒤 이번 작업분만 로컬 Git 커밋한다.
