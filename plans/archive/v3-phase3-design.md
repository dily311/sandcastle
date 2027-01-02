# Sandcastle v3 — Phase 3 상세 설계서 (서재 · SillyTavern `crates/tavern` · 정규식/린트 · 다중 공급자 · 2-Zone 캐시 고도화)

> **기준선**: Phase 2 완료 커밋 `ab4ef653` (`v3` 브랜치, Rust 78/78 · fault-inject 81/81 · clippy 0경고 · Vitest 36/36 · Windows & Android arm64 릴리스 빌드 통과 · 실제 Vertex AI `gemini-3.8-flash` 종단 실호출 PASS)  
> **영문 정본 계약서**: `plans/archive/v3-phase3-contract.md` (Rev 4)  
> **상태**: 확정 (PASS / APPROVED — GPT 아스트라 6.3 4라운드 P0 검토 완료, P0 0건)

---

## 1. Phase 3 목표 및 범위

Phase 0~2의 안정적 Task·Story/CoW·Memory MVCC·Vertex 세로 조각 위에 **SillyTavern 호환 서재(카드·프리셋·로어북·정규식·퀵리플라이), ReDoS 안전 정규식/응답 린트, 다중 공급자(OpenAI/OpenRouter/NVIDIA/Claude/AI Studio Gemini), 그리팅 스와이프, 2-Zone 프롬프트 캐시 고도화**를 얹는다.

- **포함 범위**:
  1. **`crates/tavern` (신규 순수 Rust 크레이트)**:
     - SillyTavern V2/V3 캐릭터 카드(PNG `tEXt`/`iTXt` `chara`/`ccv3` + JSON), 프리셋(`prompts`·`prompt_order`·`in_chat` 깊이·`temp_openai`·`openai_max_tokens`), 로어북/WorldInfo(상시 `constant` vs 키워드 발동·보조키·결정론적 정렬), 정규식 스크립트(`RegexPlacement`/`RegexTarget`/`MacroMode`), 퀵리플라이 파서.
     - 16 MiB 업로드 상한 및 PNG 청크 크기 제한(OOM DoS 방지).
     - ReDoS 안전 `RegexProcessor`(`fancy_regex` `backtrack_limit = 10_000`, `{{char}}`/`{{user}}` 매크로, `Prompt`/`Stored`/`Display` 대상 분리) + 결정론적 응답 린터(`lint_assistant_response`: `<think>` 잔여 제거·공백/개행 정규화·`Stored` 정규식 적용).
  2. **`crates/story-core` 마이그레이션 `0005_library_v1.sql` (`story.db` v4 → v5)**:
     - `library_items`(프리셋·로어북·정규식·퀵리플라이, 30일 소프트 삭제 `deleted_at`), `story_library_links`(이야기별 바인딩 프리셋), `story_lorebooks`(이야기별 정렬 로어북), `event_swipes`(대체 그리팅 및 스와이프 후보 + 부분 유니크 인덱스 `one_active`).
     - 분기(`story_fork_v1`) 시 `story_library_links`·`story_lorebooks` 자동 복사(S10-A 분기 격리).
     - 스와이프 전환(`story_select_swipe_v1`)은 CoW `mutate_event` + `EventMutationHook` + `cache_epoch += 1`을 단일 트랜잭션에서 수행해 조상 분기를 오염시키지 않음.
     - 삭제/깨진 프리셋 링크 시 내장 기본 프리셋으로 자동 폴백(`fallback_preset_used = true`, 크래시 0건).
  3. **`crates/provider-core` 다중 공급자 어댑터 & 캐시/단가 고도화**:
     - **`OpenAiCompatAdapter`** (`openai` — OpenAI, OpenRouter `:free`, NVIDIA NIM, 로컬 Ollama/LMStudio): HTTPS 호스트 검증(IP 리터럴·SSRF 차단, 로컬 루프백 예외) + 리다이렉트 차단(`Policy::none()`), `max_completion_tokens` 자동 분기(`gpt-5*`/`o1*`/`o3*`/`o4*`), `reasoning_content`와 `content` 분리 파싱(NVIDIA NIM/OpenRouter 추론 모델 실전 대응), `prompt_tokens_details.cached_tokens` 집계.
     - **`GeminiAiStudioAdapter`** (`gemini` — `GEMINI_API_KEY`): 하드코딩 신뢰 호스트 `https://generativelanguage.googleapis.com`, 공유 바이트 안전 SSE 파서(`thought` 분리·`cachedContentTokenCount`).
     - **`ClaudeAdapter`** (`claude` — Anthropic Messages API): 하드코딩 신뢰 호스트 `https://api.anthropic.com`, `system` + Zone 1 경계 `cache_control: { "type": "ephemeral" }` 2-Zone 프롬프트 캐시, `input_excludes_cache = true` 정확한 캐시 읽기(10%)/쓰기(125%) 정수 micro-USD 과금.
     - 미등록 유료 실모델 `MODEL_UNPRICED` 사전 차단 유지 (OpenRouter `:free`, NVIDIA NIM 지정 개발자 모델, 로컬 루프백은 명시적 `$0` 허용).
  4. **2-Zone 프롬프트 조립 고도화 & 동일 조립 미리보기 (`S7-C`, `S11`, `S11-A`, `S11-B`)**:
     - **Zone 1(불변 캐시 프리픽스)**: 프리셋 정적 블록(`prompt_order` 보존) → 캐릭터 카드 → 상시 로어(`constant=true`, 결정론적 정렬) → 이전 확정 대화 기록(고정 절대 날짜 `[YYYY-MM-DD]`, `RegexTarget::Prompt` 적용).
     - **Zone 2(동적 서픽스)**: 현재 `StoryClock`·상대 시각 → 3분할 기억 → 키워드 발동 로어(`constant=false`, 절대 Zone 1 침범 금지!) → 프리셋 `in_chat` 깊이 블록 → 최근 K 턴 + 현재 입력.
     - 로어·정규식 확장 **이후** `plan_four_buckets` 최종 한도 재검사(S7-C: 초과 시 호출 0회).
     - `generate_preview_prompt_v1`가 실제 전송과 **완전히 동일한 조립 함수**를 0쓰기·0호출로 반환.
  5. **Phase 3 IPC v1 10개 커맨드 동결 + 테스트용 경량 서재/가져오기/미리보기 탭(Gemini 헬륨)** + `GEMINI_API_KEY` / `OPENROUTER_API_KEY` (`:free`) / `NVIDIA_API_KEY` opt-in 실호출 검증!

---

## 2. Stage A → B → C 병렬 실행 계획

1. **검토 게이트**: GPT 아스트라 6.3에게 `plans/archive/v3-phase3-contract.md` P0 검토 요청 (P0 0건 시 즉시 통과).
2. **Stage A (지휘자 Antigravity, `v3`)**: Phase 3 DTO·스텁 10개·골든 픽스처(`plans/contracts/phase3-v1.fixtures.json`)·`src/lib/bindings.ts` 동결.
3. **Stage B (병렬 워크트리)**:
   - **백엔드 (`v3-be/phase3-library-providers`, GPT 아스트라 6.3)**: `crates/tavern` + `0005_library_v1.sql` + `provider-core`(OpenAI/Gemini/Claude 어댑터 + 정확한 캐시 과금) + 2-Zone 프리셋/로어/정규식 조립기 + 실IPC 10개 + 전체 P0/S11/S7-C 테스트.
   - **테스트용 프론트 (`v3-fe/phase3-harness`, Gemini 헬륨)**: `Library & Import` 탭(카드/프리셋/로어북/정규식 JSON/PNG 가져오기, 바인딩, 정규식 미리보기, 그리팅 스와이프, 프롬프트 미리보기) + Phase 3 Mock + Vitest 스위트.
4. **Stage C (지휘자 Antigravity, `v3`)**: `v3` 수직 통합 → `bindings.ts` 0-diff → Rust/Clippy/TS/Vitest 전체 통과 → Windows & Android arm64 릴리스 빌드 & Phase 0 스모크 회귀 → opt-in 실공급자 테스트(`GEMINI_API_KEY` 무료 + `OPENROUTER_API_KEY` `:free` + `NVIDIA_API_KEY` + `Vertex gemini-3.8-flash`) 검증!
