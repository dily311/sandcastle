# Sandcastle v3 라이브 스테이지(Live2D · GIF) 게임 모드 설계안

- **작성일**: 2026-12-29 (아스트라 1·2차 통합 감사 전수 반영)
- **대상**: Sandcastle v3 (Windows 데스크톱 · Android 앱 · Device Link 원격 모드)
- **관련 문서**: [게임 모드 설계](game-mode.md), [음악 플레이어 & 스토리 BGM](music-bgm.md), [사용자 스크립트](user-scripts.md), [상태창 표현력·브리지](status-panel-bridge.md), [기기 연결](device-link.md)
- **상태**: 3차 아스트라 최종 검증 대기 (1·2차 지적 전량 반영)

---

## 1. 목적과 사용자 시나리오

기존 [게임 모드 설계](game-mode.md)의 **VN(비주얼 노벨)** · **RPG(스타듀밸리식 장소/탐험)** 템플릿에 더해, 화면 가득 살아 움직이는 캐릭터(애니메이션 GIF/WebP/APNG 또는 로컬 Live2D 모델)를 마주 보고 직접 터치·교감·대화하는 **3번째 공식 게임 템플릿 `live`(라이브 스테이지)**를 추가한다.

이 모드는 별도의 독립 앱이나 분리된 저장소가 아니라 **기존 Sandcastle 이야기(사건 로그), 기억 엔진(`memory-core`), 변수/상태창, 사용자 스크립트(`script-core`), 그리고 이미 구현·검증된 음악 플레이어·스토리 BGM(`app.music` / `story_active_bgm_v1`)**과 하나의 파이프라인으로 유기적으로 동작한다.

### 핵심 설계 불변량 (보안 · 라이선스 · 비용 · 무마이그레이션)
- **단일 이야기 파일 & 0-호출 전환**: `story ↔ game(vn | live | rpg)` 전환, 터치 무료 반응, 표정/모션 미리보기, 촬영 모드, BGM/장소 메뉴 열기는 **LLM 호출 0건**을 보장한다.
- **SQLite 스키마 무변경 (Zero Migration)**: 기기 의존적 OS 경로는 `story.db`나 `meta_json`에 절대 기록하지 않는다. 동기화 가능한 메타데이터는 기존 `Story.meta_json.game`·`Person.meta_json.gameStage`·`Event.meta_json.stage`/`otherStages` 및 기존 `blob_visibility` 4종 범위(`global`, `story_public`, `audience`, `legacy_restricted`) 위에서 엄격한 검증 후 저장하며, 대용량 로컬 Live2D 팩/런타임은 기기 로컬 `<app_data_dir>/stage_library.json`에 분리 저장한다.
- **AGPL-3.0 라이선스 청정성 및 Live2D 출시 게이트 (B-12)**:
  - 본 저장소는 `AGPL-3.0`이므로 독점 라이선스인 `live2dcubismcore.min.js` 바이너리를 저장소에 절대 커밋/번들하지 않는다. 기본 내장 렌더러는 100% 자체 오픈소스 `AnimatedMediaStage`(GIF/WebP/APNG/PNG)이다.
  - 사용자 모델을 자유롭게 불러오는 기능은 Live2D 공식 약관의 **Expandable Application** 조항과 관련될 수 있으므로, BYO 구조만으로 적법성을 단정하지 않는다. **Slice G4 공개 활성화 전 필수 출시 조건**으로 런타임·어댑터·사용자 모델 배포에 대한 공식 라이선스 법률 검토 완료를 명시한다.
- **메인 WebView CSP 무완화 & 네이티브 IPC 격리 (B-01)**:
  - `src-tauri/tauri.conf.json`의 `script-src 'self'`는 한 글자도 완화하지 않는다.
  - **보안 경계(5.2절) 전 항목과 테스트(Windows 및 Android 오프라인 격리 포함)가 통과하기 전에는 Tier 2 Live2D 런타임을 절대 활성화하지 않는다.**
- **YouTube 임베드 정책 준수**: 촬영 모드 등에서 유튜브 BGM이 재생 중일 때 `.screen`을 `200×200px` 미만으로 축소하거나 50% 이하로 가리거나 숨긴 채 재생하지 않는다.
- **프론트엔드 디자인 토큰 불변량**: `src/{app,pages,ui,pages/game}/**/*.svelte`에서 원시 색상·크기·`font-weight` 숫자·`opacity`·`z-index`·`ms` 직접 작성 금지(`tokens.test.ts` 4.5:1 대비 통과 필수).

---

## 2. 기존 게임 모드(`plans/game-mode.md`)와의 통합 구조

두 설계서(`game-mode.md`, `game-mode-live-stage.md`)의 템플릿 수, 출시 범위, 슬라이스 순서를 단일 기준으로 통합한다(B-14 해결).

```text
이야기 파일 (story-core: 사건, 시계, 일과, 변수, meta.bgm, meta.game)
├── StoryPage (공통 이야기 셸 — BGM 동기화 · 초안 · 뷰/템플릿 전환 소유)
│   ├── StoryView (view === "story")            기존 글 중심 화면
│   └── GameView  (view === "game", 지연 로딩)
│       ├── vn    비주얼 노벨                    다인 스탠딩, 배경, CG, 백로그, 선택지
│       ├── live  라이브 스테이지                풀스크린 GIF/WebP/Live2D 교감, 히트존, 5버튼 도크, 촬영 모드
│       └── rpg   스타듀밸리식 RPG               정적 장소 지도 → 2D 탐험 (NPC 대화 시 vn 또는 live 오버레이)
└── 폰 (PhonePage)                              기존 일상/스토리 폰 (1:1 DM, 통화, SNS)
```

- **공통 이야기 셸 소유권 이전 (B-05)**: `StoryView.svelte`가 unmount 시 무조건 `music.leaveStory()`를 호출하는 구조를 변경해, **BGM 동기화·수동 오버라이드 유지·초안(`unsent`) 소유권을 상위 `StoryPage.svelte`로 올린다.**
  - `story ↔ game(vn | live | rpg)` 전환은 `StoryPage` 내부 뷰/템플릿 교체이므로 `leaveStory()`를 절대 호출하지 않는다.
  - 실제 이야기 페이지 이탈(다른 이야기 또는 비스토리 라우트 이동) 시에만 `leaveStory()`를 호출한다.
- **일코 모드(`disguiseMode`) 절대 우선**: 일코 모드가 켜지면 게임 뷰(`vn`/`live`/`rpg`), 파티클, YouTube 도크, 음악 바, 로컬/YouTube 수동 재생 진입점을 모두 즉시 차단하고 위장 스토리 화면으로 폴백한다.

---

## 3. UI 레이아웃 · 인터랙션 · 자원 제한

### 3.1 레이어 스택 및 참조 시안 구성
1. **L0 — 배경(Backdrop)**: `StoryGameMeta.backgrounds[canonicalPlace]` → 챕터 배너 → 시간대(`effectiveClockAtMs`) 토큰 그라데이션.
2. **L1 — 캐릭터 스테이지(`LiveStageViewport`)**:
   - **Tier 1 (`AnimatedMediaStage`, 기본 내장)**: GIF/WebP/APNG/PNG 크로스페이드, 미세 호흡(`prefers-reduced-motion` 시 정지), TTS `speech.audible` 기반 발화 펄스, 정규화 `[0..1]` 터치 히트존(머리 쓰다듬기 등) + 원형 터치 리플.
   - **Tier 2 (`Live2DStageFrame`, 조건부 격리)**: 검증된 BYO Cubism Core + 로컬 모델 팩을 전용 루프백 프레임(Windows) 또는 비특권 전용 WebView(Android)에서 WebGL2 렌더링(시선 추적·물리·히트 영역·표정·모션·립싱크).
3. **L2 — 환경 파티클 레이어(선택, 기본 OFF)**: 눈·비·벚꽃·반딧불·보케 Canvas2D(Android 파티클 수 상한 축소, 백그라운드 탭·`prefers-reduced-motion` 자동 정지, 0 LLM 호출).
4. **L3 — 플로팅 HUD & 대사창**:
   - **좌상단 필**: 이야기 시계(`HH:MM`, `effectiveClockAtMs`) + 현재 장소/날씨 변수(`visibility` 통과 값만).
   - **우상단 클러스터**: 핵심 관계/상태 필(`♡ 호감도 1`, `visibility` 통과 값만) + 설정/뷰 전환 버튼 + 보조 줄 **촬영 모드** 토글 및 **미니 BGM 필**.
   - **하단 플로팅 대사창**: 화자 배지(`● 캐릭터명` + TTS 표시 점) + 고대비(≥ 4.5:1) 반투명 카드(`beats.ts`의 `ReadingPosition`).
   - **하단 5개 원형 액션 도크** (터치 영역 ≥ 44px): `대화` · `표정` · `행동` · `선물` · `이동`.
     - `대화` 시 Android `visualViewport` 키보드 높이(`--keyboard`)와 대사창·도크가 겹치지 않도록 자동 조정한다.

### 3.2 Tier 1 애니메이션 자원 제한 (B-13)
압축 파일 크기(기존 블롭 상한 `16 MiB`)만으로는 디코딩 메모리 폭증을 막을 수 없으므로 등록·렌더링 시 아래 상한을 강제한다.
- 단일 이미지/애니메이션 최대 해상도: `2048 × 2048 px` (`4,194,304 px`)
- 애니메이션(GIF/WebP/APNG) 최대 프레임 수: `120` 프레임
- 단일 클립 예상 RGBA 디코딩 상한: `64 MiB` (`width × height × 4 × frames`), 초과 시 등록 거부
- 동시 스테이지 활성 클립 수: 크로스페이드 중 최대 `2`개(현재 + 전환 대상), 비활성 클립은 즉시 `<img>`/object URL 해제
- Android 저사양/메모리 압박 시 정적 첫 프레임 폴백 옵션 제공

### 3.3 터치 상호작용 비용 원칙
- **무료 반응 모드 (기본값, LLM 호출 0건)**: 히트존 터치 시 바인딩된 모션/표정/클립과 로컬 반응 대사(`localLines`)만 표시. DB 사건 기록 0건.
- **대화 연계 모드 (명시적 버튼)**: 사용자가 행동 시트에서 명시적으로 보낼 때만 `timeline.send`로 일반 사건 1건 전송.

---

## 4. 음악 플레이어 & 스토리 BGM 유기적 연동 계약 (B-04, B-05, B-13)

[음악 플레이어 & 스토리 BGM](music-bgm.md)의 `MusicService`·`StoryBgmDirector`·`story_active_bgm_v1`을 게임 모드 전체의 단일 오디오 백본으로 연결한다.

### 4.1 결정론적 활성 장면 판정 및 BGM 우선순위 표 (`story_active_bgm_v1`, G0 포함)

기존 **게임 OFF 경로**의 동작을 100% 보존하고, **게임 ON 경로**의 모든 모호성과 G0→G5 역방향 의존을 제거하기 위해 **결정론적 활성 `GameScene` 판정과 장면/장소 경계 계산을 Slice G0에 포함**한다.

#### 활성 `GameScene` 결정론적 판정 규칙 (G0, LLM 호출 0건)
- 각 가시 `scene` 사건(및 `preview_place`) 시점에서 `Story.meta_json.game.scenes`가 비어 있으면 활성 장면은 `None`.
- 직전 활성 장면 `prev_scene`의 `next[]` 중 `when` 조건(내부 `compute_state` 기준)이 모두 참인 전이가 있으면 **`next[]` 배열 순서상 첫 번째 항목**을 선택한다.
- 위 전이가 없으면 직전 활성 장면에 머문다. 단, 그 장면의 `place`가 현재 장소와 다르면 나온다(머물지 않으면 갈 길이 없는 장면에서 사건마다 첫 장면으로 되돌아간다).
- 최초 평가이거나 머물 장면이 없으면, `scenes[]` 중 `when` 조건이 모두 참이고 (`scene.place`가 지정돼 있으면 현재 `canonical_place`와 일치하는) **`scenes[]` 배열 순서상 첫 번째 장면**을 선택한다.
- `active_scene_id` 또는 `canonical_place`가 직전 사건과 달라지면 해당 사건을 **새 장소/장면 경계**로 기록한다.

#### 읽기 위치 앵커 통합 입력 계약 (`StoryBgmAnchorV1`, B-05)
```rust
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryBgmAnchorV1 {
    pub event_uid: String,
    pub seq: String,
    pub active_swipe: u32,
    pub text_hash: String,
    pub text_offset: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StoryActiveBgmInputV1 {
    pub story_id: String,
    pub persona_id: Option<String>,
    /// 게임 모드 시점 추적용 전체 앵커 (생략 시 최신 팁 기준)
    pub anchor: Option<StoryBgmAnchorV1>,
    /// 게임 플러그인 활성 여부 (false일 때만 기존 5단계 해석기 그대로 실행)
    pub game_enabled: bool,
    /// 사건 생성 전 정적 지도/스테이지에서 이동한 임시 미리보기 장소 (선택)
    pub preview_place: Option<String>,
    /// 기존 visibility / restore fence
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}
```
- **Rust 앵커 검증 및 복구 규칙**:
  1. `anchor`가 주어지면 현재 분기 가시 `scene` 계보에서 `event_uid`를 찾고 `seq`, `active_swipe`, `text_hash`(활성 스와이프 본문의 SHA-256) 일치 여부를 검증한다. 모든 항목이 일치하면 `anchorMatched = true`로 `anchor.text_offset`(본문 길이로 클램프)을 사용한다.
  2. `event_uid`, `active_swipe`, `text_hash`는 모두 일치하지만 `anchor.seq`만 현재 사건의 실제 `seq`와 다른 경우(동기화 재배치 등): 사건의 실제 `seq`를 기준 `anchor_seq`로 삼고 `anchor.text_offset`(클램프 적용)을 유지하되, 응답에 **`anchorMatched = false`**를 반환해 클라이언트가 저장된 `ReadingPosition.seq`를 최신 `seq`로 갱신하도록 유도한다.
  3. `event_uid`는 존재하나 `active_swipe` 또는 `text_hash`가 달라진 경우: 해당 사건의 실제 `seq`와 `text_offset = 0`으로 안전 복구하고 응답에 `anchorMatched = false`를 반환한다.
  4. `event_uid`가 삭제되었거나 가시 계보 밖인 경우: `anchor.seq` 이하에서 가장 가까운 이전 가시 `scene` 사건(없으면 최신 팁)의 `text_offset = 0`으로 복구하고 `anchorMatched = false`를 반환한다.
  5. `ReadingPosition`(game-mode.md §4.3)의 필드명을 `{ eventUid, seq, activeSwipe, textHash, textOffset }`로 통일해 `StoryBgmAnchorV1` 직렬화 계약과 이름 변환 없이 1:1 일치시킨다.

#### 9단계 BGM 결정표
| 단계 | 조건 | 결과 / 다음 단계 |
|---:|---|---|
| 1 | `meta.bgm.enabled == false` 또는 스키마 무효 | `Disabled` 반환 |
| 2 | **`game_enabled == false`** (오직 게임 OFF일 때만) | **기존 5단계 해석기 그대로 호출** (바이트 단위 하위 호환 보장) |
| 3 | `game_enabled == true` — visibility/restore fence 및 `anchor` 검증, 기준 사건(`anchor_event`)까지의 가시 `scene` 계보에서 `canonical_place = alias(preview_place ?? anchor_event.place)` 및 `active_scene` 확정 | 기준 경계(`boundary_seq`: 현재 `canonical_place`와 `active_scene`가 마지막으로 바뀐 사건 번호; `preview_place`가 `anchor_event.place`와 다르면 `boundary_seq = MAX`로 취급해 이전 장소의 AI 지시를 즉시 종료) 확정 |
| 4 | 프론트 `StoryBgmDirector`의 수동 오버라이드 일치 | 수동 곡 유지 (4.2 `bgmContextFingerprint` 기준) |
| 5 | **현재 경계(`seq >= boundary_seq`) 내 AI `<bgm>` 지시** (`meta.bgm.auto_switch == true`일 때만): `boundary_seq ..= anchor_seq` 구간에서 역순으로 가장 최근의 유효한 `<bgm>off</bgm>` 또는 `<bgm>라벨</bgm>` | 있으면 `Stop` 또는 `Cue(label)` 반환. **장소(`place`/`preview_place`) 이동 또는 `GameScene` 전이로 경계가 넘어가면 게임 매핑 유무와 무관하게 이전 장소/장면의 AI `<bgm>`/`off`는 종료**되고 6~9단계(매핑 없으면 9단계 스토리 기본곡)로 자연 복귀한다. |
| 6 | **현재 비트의 잠긴 `StageCue.bgmCue`**: `anchor_event.meta_json.stage`의 `cues` 중 검증된 `text_offset` 이하인 가장 마지막 큐에 유효한 `bgmCue` 라벨 존재 | `Cue(label)` 반환 (`auto_switch` 여부와 무관) |
| 7 | **활성 `GameScene.bgmCue`**: 결정론적으로 판정된 `active_scene`에 유효한 `bgmCue` 라벨 존재 (`GameScene` > `placeBgmCues`) | `Cue(label)` 반환 (`auto_switch == false`여도 적용) |
| 8 | **대표 장소 매핑 `placeBgmCues[canonical_place]`**: `canonical_place`에 매핑 존재 | `Cue(label)` 반환 (`auto_switch == false`여도 장소 이동 즉시 BGM 전환, 0 LLM 호출) |
| 9 | **스토리 기본 BGM** (`meta.bgm.default*`) | 기존 `Default` 또는 `None` 반환 |

- **라벨 전용 검증 불변량**: `placeBgmCues`, `GameScene.bgmCue`, `StageCue.bgmCue`는 오직 `StoryBgmConfig.cues[].label` 문자열만 허용하며 `story_bgm::names_a_path` 및 `tavern::normalize_bgm_label` 검증을 통과해야 한다.
- **계약 동시 갱신 대상**: `src-tauri/src/ipc/music_contract.rs`, `music_commands.rs`, `crates/link-core/src/registry.rs:196`, `export-bindings` → `src/lib/bindings.ts`, `src/lib/ipc/musicMock.ts`, `src/lib/ipc/remoteTransport.ts`.

### 4.2 시점 추적 및 수동 오버라이드 무효화 분리 (B-05)
- `story_active_bgm_v1` 응답에 **`bgmContextFingerprint: string`**(지금 곡을 정한 본문 `<bgm>` 지시와 그 지시가 든 사건 UID. 읽는 자리의 사건 UID는 넣지 않는다. 넣으면 대사를 넘길 때마다 고른 곡이 풀린다 + `canonical_place` + `active_scene_id` + 현재 비트의 `StageCue.bgmCue` 해시로 구성, **표정·배경 전용 `stage` 편집은 제외**)과 **`anchorMatched: bool`**을 포함한다.
- 수동 오버라이드 키는 `(storyId, bgmContextFingerprint)`로 고정한다. 표정만 편집하거나 `story ↔ vn ↔ live ↔ rpg`를 전환할 때는 수동 곡이 유지되고, 실제 서사 `<bgm>`·장소·장면·`StageCue.bgmCue`가 바뀔 때만 오버라이드가 자연스럽게 해제된다.

### 4.3 TTS 립싱크 · 안전한 오디오 분석 · YouTube×촬영 모드 정책 (B-13)
- **TTS 립싱크 (1차 기본)**: `speech.svelte.ts`의 `speech.audible` 신호로 `app.music` 자동 덕킹과 캐릭터 발화 립싱크를 동시 구동한다.
- **선택적 로컬 오디오 분석(`AnalyserNode`)**: `LocalAudioEngine` 내부에서 단일 분석 노드만 지연 생성·해제하며, CORS/연결 실패 시 즉시 분석만 끄고 원본 `<audio>` 직접 출력을 유지한다(YouTube 영구 제외).
- **촬영 모드 × YouTube 정책**: YouTube 재생 중 촬영 모드를 켜면 ① `200×200` `.screen` 도크를 가리지 않고 모서리에 유지하거나 ② 사용자 확인으로 YouTube를 일시정지한 뒤 전체 UI를 숨긴다.

---

## 5. 에셋 · 보안 격리 · 블롭 · 가시성 · 실리태번 계약

### 5.1 블롭 등록 · 기존 DB 4종 권한 범위 매핑 · 참조 열거기 (B-08)

기존 `blob_visibility` 테이블(`crates/story-core/0019_user_scripts_v1.sql:105-114`)은 정확히 4종 범위(`global`, `story_public`, `audience`, `legacy_restricted`)만 허용하며 `story_id IS NULL` 제약을 갖는다. **SQLite 마이그레이션 없이 그리고 공개 범위를 넓히지 않고** 모든 게임/스테이지 블롭을 아래처럼 정확히 매핑한다.

| 에셋 출처 | `blob_visibility.visibility_scope` | `story_id` / `channel` / `audience_ids_json` | 근거 |
|---|---|---|---|
| `Person.meta_json.gameStage.mediaClips[].blobSha256` | `global` | `NULL` / `NULL` / `[]` | `Person` 자체가 워크스페이스 전역 개체이며 기존 `Person.assets.{avatar,expressions,background}`와 동일한 공개 범위 |
| `Story.meta_json.game.backgrounds[*].blobSha256` | `story_public` | `Some(story_id)` / `NULL` / `[]` | 이야기 전체 배경(장면 공개 범위) |
| 공개 채널(`scene`)의 `Event.meta_json.stage` · `otherStages` `background`/`cg` | `story_public` | `Some(story_id)` / `NULL` / `[]` | 해당 이야기의 공개 장면 사건 범위 |
| 비공개 채널(`dm:*`, `group:*`, `letter:*`, `call:*`)의 `Event.meta_json.stage` · `otherStages` `background`/`cg` | `audience` | `Some(story_id)` / `Some(channel)` / 사건의 인가된 `audience` | `record_blob_scope()`가 `is_private_channel(channel)` 및 `authorize_write_audience()`로 엄격 검증 |

- **등록·권한 원자성**: 모든 새 게임/스테이지 블롭 저장 IPC는 `sync_blobs` 등록과 `record_blob_scope()` 호출을 **단일 DB 트랜잭션**으로 실행해 실패 시 grant 없는 레거시 폴백 상태(`visibility.rs:637-639`)가 절대 남지 않도록 강제한다.
- **공통 참조 열거기 (`enumerate_game_blob_refs`)**: `Person.meta_json.gameStage.mediaClips`, `Story.meta_json.game.backgrounds`, `Event.meta_json.stage`/`otherStages`(비활성 스와이프·분기 보존 연출·복구 가능한 soft-delete 사건 포함)의 모든 `blobSha256`을 열거해 백업(`.scbackup`)·E2EE 동기화(`push`/`pull`/`merge/scripts.rs`)·향후 GC에서 일관되게 보존한다.
- **제외 대상**: Tier 2 로컬 Live2D 모델 폴더 및 BYO Cubism Core 런타임 파일은 `sync_blobs`, `blob_visibility`, `.scbackup`, E2EE 동기화에서 완전 제외한다.

### 5.2 Tier 2 BYO Live2D 신뢰 검증 · 양방향 오프라인 격리 · 공통 SAF · Device Link (B-01, B-02, B-03)

**이 절의 모든 계약과 Windows + Android 테스트가 충족되기 전까지 Tier 2 Live2D 런타임은 비활성(feature-gated / blocked) 상태로 유지한다.**

#### A. BYO Cubism Core 신뢰 검증 (B-01)
1. **신뢰 해시 화이트리스트**: 지원하는 공식 `live2dcubismcore.min.js` 버전별 `(version, exact_sha256, max_bytes)` 테이블을 Rust에 내장한다. 미등록·임의 JS 파일은 등록 자체를 거부한다.
2. **등록·실행 시점 동일 바이트 재검증**: 등록 파일은 `<app_data_dir>/runtimes/live2d/<sha256>.js`로 복사·읽기전용 보관하며, 서빙(Windows 루프백 및 Android `WebViewAssetLoader`/인터셉터 모두) 직전 **메모리로 읽은 동일 바이트의 SHA-256을 다시 계산해 화이트리스트 및 동의 해시와 대조**한다(디스크 TOCTOU 차단).
3. **해시 결합 동의 & 자동 철회**: 기기 로컬 동의 `game.live2dRuntimeConsent: Option<{ version: string, runtimeSha256: string, grantedAtMs: i64 }>`는 `runtimeSha256 + version`에 결합되며, 파일 교체·삭제·동의 철회 시 즉시 무효화된다.

#### B. Windows 오프라인 루프백 격리 브리지 (`stage_bridge.rs`, B-01)
1. **지연 기동 & Draining 종료**: 유효한 동의 + Live2D 활성 시에만 `127.0.0.1:0` 루프백 HTTP 서버를 기동한다(`is_local_url() == false` → Tauri IPC 100% 차단). 동의 철회·일코 모드·앱 종료 시 즉시 `Draining` 전환 + 신규 요청 거부 + 부모가 iframe `src = "about:blank"` 전환 및 언마운트로 실행 중인 JS/WASM 즉시 종료.
2. **예측 불가능한 세션 URL & 불투명 파일 ID**: `/s/{256bit_session_token}/host`, `/s/{token}/core`, `/s/{token}/f/{opaque_file_id}` 경로만 허용(경로 문자열 라우팅 금지; `model3.json` 검증 시 파일당 `f0..fN` ID 부여, 최대 `256`개, 단일 `32 MiB`, 합계 `128 MiB`, `fs_confined::ExternalDir` 핸들 읽기). `Host == 127.0.0.1:<port>`, `GET` 전용, 엄격한 MIME, `X-Content-Type-Options: nosniff`, `Cache-Control: no-store` 강제.
3. **최소 권한 오프라인 CSP & iframe sandbox**:
   - `Content-Security-Policy: default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' blob: data:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-src 'none'; worker-src 'none'; object-src 'none'; frame-ancestors tauri://localhost http://tauri.localhost https://tauri.localhost` (개발 빌드만 `http://localhost:1420` 추가)
   - `sandbox="allow-scripts allow-same-origin"` (부모 `tauri.localhost`와 크로스오리진인 `127.0.0.1:<port>` 격리 + `default-src 'none'` + `connect-src 'self'` + `session_token`으로 부모 DOM/스토리지·외부 네트워크·Tauri IPC 전부 차단 및 자동화 테스트 검증).
4. **방향별 양방향 `postMessage` 검증 (B-01 수정)**:
   - **부모 → 프레임 수신 시 (프레임 내부 검증)**: `event.origin === expectedParentOrigin && event.source === window.parent && msg.token === channelToken && msg.gen === sessionGen && validParentCommandSchema(msg)`
   - **프레임 → 부모 수신 시 (부모 내부 검증)**: `event.origin === expectedStageOrigin && event.source === iframe.contentWindow && msg.token === channelToken && msg.gen === sessionGen && validStageEventSchema(msg)`

#### C. Android 오프라인 격리(`AndroidStageHost.kt`) 및 프로세스 공통 SAF(`SafUriCoordinator`, B-01, B-02)
- **Android 오프라인 격리 계약 (G4 Android 활성화 필수 조건)**:
  - 메인 Tauri WebView가 아닌 별도 비특권 네이티브 WebView(`AndroidStageHost.kt`)에서만 실행한다(`addJavascriptInterface` 0건, `allowFileAccess = false`, `allowContentAccess = false`, `allowFileAccessFromFileURLs = false`, `allowUniversalAccessFromFileURLs = false`).
  - `WebViewClient.shouldInterceptRequest`는 세션별 루프백 오리진(`http://127.0.0.1:<port>/s/<token>/*`) 외의 **모든 외부·로컬 URL 요청을 403 빈 응답으로 차단**하고, `shouldOverrideUrlLoading`은 모든 네비게이션을 거부한다(`isMainFrame` 검증 포함).
  - 서빙 직전 `live2dcubismcore.min.js` 동일 바이트 SHA-256 재검증을 Windows와 동일하게 적용하며, 동의 철회·일코 모드·Draining 시 즉시 `loadUrl("about:blank")` + `removeAllViews()` + `destroy()`로 WebView 프로세스/JS를 폐기한다.
- **프로세스 공통 SAF 권한 관리자 (`SafUriCoordinator`, B-02)**:
  - `MusicService`와 `StagePackService`가 각자 영구 URI 집합을 등록하며, **전체 라이브러리 초기 로드·복구 완료 이후에만** 합집합 기준으로 잔여 SAF 권한을 정리한다.
  - **진행 중(In-Flight) URI 보호**: 새 SAF 권한 취득 직후 스캔·메타 검증·원자적 JSON 저장이 끝나기 전까지 `pin_pending(uri)`로 임시 참조를 등록(RAII 가드)해 병렬 `reconcile()`이 진행 중인 URI를 조기 해제하지 못하게 막는다. 저장 성공 시 영구 소유 집합으로 승격 후 `unpin_pending`, 저장 실패 시 다른 소유자 참조 수가 0인 경우에만 권한을 회수한다.
  - `src-tauri/src/data_reset.rs`에 `stage_library.json`, `.tmp`, `.corrupt`, `runtimes/`를 등록하고(사용자 원본 모델 폴더 제외), 초기화 시 `SafUriCoordinator.release_all()`을 호출한다.

#### D. Device Link & Browser Mode B 0-RPC 계약 (B-03)
- 모든 `stage_pack_*`, `stage_runtime_*`, `stage_bridge_*` 커맨드를 `crates/link-core/src/registry.rs`에 `LocalOnClient blocked(...)`로 등록하고, `src/lib/ipc/remoteTransport.ts`의 `ensureCsrf()` 이전 분기에서 Browser Mode B 호출 시 **HTTP RPC 0건**으로 로컬 거부 후 Tier 1(`AnimatedMediaStage`)으로 자동 폴백한다.
- `device_link/rpc.rs`와 `device_link/transfer/http.rs`에서 `game.live2dRuntimeConsent` / `allowLocalLive2dRuntime`을 직렬화·전송·가져오기에서 완전 제외/마스킹하며, 동의 변경은 기기 로컬 전용 IPC로만 허용한다.

### 5.3 `<stage>` 숨김 태그 · 프롬프트 지문 영속화 · 생성/스크립트 의미 비교 통일 (B-06, B-10)
- **공통 숨김 태그 처리기 (B-06)**: `crates/tavern`의 단일 숨김 태그 제거 함수(256 UTF-8 바이트 상한 + 미완성 태그 이후 본문 보존 규칙 포함)를 `crates/story-core/src/events.rs`(`strip_hidden_tags`, 검색, 원문 회상), `crates/tavern/src/variables.rs`, `excerpt.rs`, `lint.rs`, `crates/memory-core/src/extract.rs`, `lib.rs`, `recall.rs`, `src-tauri/src/notify.rs`, `previews.rs`, `src/app/side/moments.ts`, 전 5개 생성 확정 경로가 공유한다(동일 본문 중복 제거 금지).
- **`stage_prompt_fingerprint` 영속화 및 기본값 (B-06)**:
  - `aiStageCues == false`이면 `None`(프롬프트 변경 0바이트); `true`이면 허용 표정·모션·날씨 지시문 지문을 계산한다.
  - 보류 초안(`HeldDraft`)은 기존 `meta_json` 예약 키 `heldContext.stagePromptFingerprint: Option<String>`(구버전 초안 복원 시 기본값 `None`)에, 중단 부분 채택(`KeptSnapshot`, `generation_keep.rs`)은 `#[serde(default)] pub stage_prompt_fingerprint: Option<String>`(기본값 `None`)에 저장·복원한다.
- **물리 `rev`와 생성/스크립트 의미 비교 완전 분리 (B-10)**:
  - 동기화·E2EE용 물리 `rev` 및 전체 `version_hash`는 그대로 유지하되, 생성 대상 검증과 스크립트 실행 지문은 **전용 의미 비교 함수 `matches_semantically()`**를 사용한다.
  - `matches_semantically()`는 물리 `rev`를 비교에서 제외하고 `(event_uid, seq, channel, kind, speaker_id, audience_ids, active_swipe, body, semantic_meta_hash)`를 비교한다. 여기서 `semantic_meta_hash`는 `meta_json`에서 연출 전용 키 **`"stage"`와 `"otherStages"`만 제외**한 정규화 해시다.
  - 이 동일한 의미 비교 규칙을 아래 6곳에 일관 적용한다:
    1. 예약(`generation_actions.rs:342`)
    2. 확정(`generation_actions.rs:538`)
    3. 부분 채택(`generation_keep.rs:312`)
    4. 보류 채택(`generation_held.rs`)
    5. 스크립트 실행 지문(`script_runtime.rs:175, 244-285` 및 `script_runtime/reply.rs:28-56, 290-320` — 연출 편집만으로 `after_reply` 효과가 `Stale` 폐기되지 않도록 보장)
    6. 프롬프트 캐시 무효화(`events.rs:355-377` `prompt_meta_changed()` 제외 목록에 `"stage"`와 함께 `"otherStages"` 추가)
  - 동시에 `("stage", "otherStages")`를 `events.rs:550-557` 스와이프 교환 목록과 `script_runtime/reply.rs:87-109` 투영 목록에 등록해 스와이프별 잠금 연출을 보존한다.

### 5.4 게임 변수 공개 범위 · OFF 세그먼트별 보존 · `place`/선물 정확히 1회 · SillyTavern 스와이프별 보존 (B-07, B-09, B-11)

#### A. 변수 공개 범위(`GameVariable.visibility`) · 소유자 고정 · OFF 세그먼트별 기록 — G0 선행 구현 (B-07)
- **소유자 확정 시점 고정**: `visibility == "private"` 변수는 재생 시마다 현재 페르소나로 재해석하지 않는다. 변수가 정의되거나 최초 값이 기록되는 **생성·확정 시점의 활성 페르소나 ID를 구체적인 `ownerPersonId`로 영속 고정**(정의에 명시되어 있으면 그 값, 생략 시 최초 확정 시점의 `active_persona_id`를 `meta_json.gameVarOwners[key]` 또는 정의에 확정 기록)해, 나중에 페르소나를 전환해도 과거 비공개 변수의 소유자가 바뀌지 않게 보장한다.
- **누적 목격자 & 상태 분리**: `Origin`이 기여 사건 전체의 목격자 교집합(`witness_intersection`)과 확정 `owner`를 추적하며, 내부 계산용 `compute_state`와 노출용 `visible_state_for(viewer_context)`를 완전 분리한다(`SceneAll`은 현재 장면의 명시적 참여자 집합 `scene_participants`로 교집합 검증; `expand_for_prompt()`는 `Story.meta_json.game.variables`를 병합 정의에 포함해 `is_none_or` 우회 차단).
- **플러그인 OFF 기간의 스와이프·이어쓰기 세그먼트별 보존**:
  - 단일 사건 플래그만 쓰지 않고 **스와이프별**(`meta_json.gameVarSkipped: bool`, 비활성 스와이프는 `otherGameVarSkipped` — `events.rs` 스와이프 교환 및 `reply.rs` 투영 등록) 및 **이어쓰기 세그먼트별**(`continuationJournal[i].gameVarSkipped: bool`)로 기록한다.
  - 따라서 ON 상태에서 생성한 본문에 OFF 상태에서 이어쓰거나 재생성한 경우에도 ON 세그먼트의 변수 효과는 유지되고 OFF 세그먼트의 게임 변수 변경만 정확히 건너뛰며, 재활성화 시 소급 적용하지 않는다.

#### B. `place` 전 경로 보존 및 선물 `logicalActionId` 영속 정확히-1회 계약 (B-09)
- **Zero-Migration `place` 보존**: `StartGenerateInputV1`·`GenerateActionInputV1`에 `place: Option<String>` 추가, `HeldDraft`는 `meta_json.heldContext: { place, participants, witnesses, logicalActionId, stagePromptFingerprint }` 예약 스냅샷에 저장·복원, 사용자 사건 재사용(`events.rs:1593-1614`) 시 `place` 일치 검증 강제.
- **선물 정확히-1회 영속 판정 (`logicalActionId`)**:
  - `generationGroup`은 새 요청마다 새로 발급될 수 있으므로 그룹 ID 유일성에 의존하지 않는다.
  - 선물 행동 시작 시 불변 UUID `logicalActionId`를 발급해 요청·보류 스냅샷(`heldContext`)에 고정한다.
  - **확정 트랜잭션 내 영속 판정**: 커밋 트랜잭션 안에서 현재 분기 계보(`LINE` CTE 기준 활성 사건들의 `json_extract(meta_json, '$.gameAction.logicalActionId')`)에 동일 `logicalActionId`가 이미 확정돼 있는지 검사한다. 이미 존재하면 중복 차감·서술을 거부(no-op)한다.
  - 존재하지 않으면 **단일 원자 트랜잭션** 안에서 ① 변수 차감, ② 확정 사건/서술 본문, ③ 확정 목격자 집합, ④ 예약 메타 `meta_json.gameAction = { logicalActionId, kind: "gift", itemKey, qty, recipientId }`를 함께 커밋한다.
  - **분기·스와이프·재시도 관계**:
    - 다른 `generationGroup`으로 재시도해도 같은 `logicalActionId`가 계보에 기록되므로 정확히 1회만 차감된다.
    - 같은 사건의 재생성·스와이프는 사건 최상위 `meta_json.gameAction`을 유지하므로 다시 차감하지 않는다.
    - 선물 사건 **이전**에서 갈라진 분기는 계보에 해당 `logicalActionId`가 없으므로 독립적으로 선물할 수 있고, 선물 사건 **이후**에서 갈라진 분기는 조상 계보를 상속하므로 중복 차감이 차단된다.

#### C. SillyTavern JSONL 스와이프별 passthrough 신뢰 경계 (B-11)
- 이야기 헤더의 미지 `chat_metadata` 필드는 `Story.meta_json.tavernRaw`(상한 `64 KiB`)에 보존한다.
- 메시지 `extra`의 미지 필드는 **스와이프별**로 보존한다: 활성 스와이프는 `Event.meta_json.tavernExtraRaw`(상한 `32 KiB`), 비활성 스와이프는 `Event.meta_json.otherTavernExtraRaw`(전체 상한 `128 KiB`, `events.rs` 스와이프 교환 및 `reply.rs` 투영 목록 등록).
- 내보내기 시 활성 스와이프가 바뀌었더라도 **현재 활성 스와이프의 `tavernExtraRaw`**를 베이스로 깔고 그 위에 최신 `reasoning`과 `sandcastle`(활성 스와이프의 `stage`)을 결정론적 순서로 병합한다. `mes`와 활성 `swipes[swipe_id]`가 다르면 활성 스와이프 본문을 우선하며, 스와이프별 `stage`는 각 스와이프 본문 해시와 대조해 불일치 시 무시한다.
- **외부 JSONL 신뢰 제한**: 외부 파일의 변수·설정은 목격 근거를 날조하지 않으며, 앱의 사용자 스크립트 승인·권한·`live2dRuntimeConsent`·보안 설정을 절대 변경/활성화할 수 없다.

---

## 6. 통합 구현 슬라이스 (G0~G5 — 순방향 의존성 확정)

**진행 (2026-12-30, `feat/game-mode`)**: G0~G3과 G5 구현. G4는 라이선스 검토 전이라 시작하지 않았다.

**써 보고 바꾼 것 (3.1보다 우선한다)**: 정적 장소 지도는 뺐다. `rpg`는 걷기를 만들 때 다시 더한다. 좌상단·우상단 필과 하단 5버튼 도크는 두지 않는다. 무대에는 대화 창만 있다. 상태는 대화 모드의 상태창을 쓴다. 선물과 이동은 입력칸의 + 메뉴에, 촬영 모드·무대 그림·무대에 설 인물·대사 연출은 대화 창의 더 보기 메뉴에 있다. 행동은 입력칸에 직접 쓴다.

남은 것은 아래와 같다.
- G0: `<stage>` 숨김 태그와 `aiStageCues`(AI가 표정·모션을 지시하는 선택 기능), `stage_prompt_fingerprint`.
- G1: 대사창 모양(`dialogStyle`)과 화면 비율 설정.
- G2: 환경 파티클, Android 실기기 확인(`visualViewport`, 뒤로 가기, 메모리).
- G3: 실제 실리태번에서 연 왕복 확인(형식 시험은 통과).
- G5: 예상 비용 표시, 견본 이야기, 긴 이야기와 실제 모델로 변환 확인.
- 장소명으로 옛 대화를 찾는 회상(game-mode.md 5.4의 P2)은 아직이다.
- 선물은 답변 생성과 묶지 않고 건네는 순간 사건 한 건으로 확정한다. 이어지는 답이 실패해도 건넨 사실은 남고, 같은 `logicalActionId`로는 다시 빠지지 않는다.

| 슬라이스 | 핵심 범위 | 선행 의존 | 완료·검증 기준 |
|---|---|---|---|
| **Slice G0** | **공통 백엔드 코어 계약 (전 템플릿 공통 토대)**: ① `StoryGameMeta` v1 / `PersonGameStageMeta` v1 / `StageDirection` v1 스키마·검증 + **결정론적 활성 `GameScene` 판정 & 경계 계산**(B-04/B-14), ② `GameVariable.visibility` + 확정 시점 `ownerPersonId` 고정 + 누적 목격자 + `compute_state`/`visible_state_for` 분리 + 스와이프/세그먼트별 `gameVarSkipped`(B-07), ③ `crates/tavern` 공통 `<bgm>`/`<stage>` 숨김 처리기(중복 제거 금지) + `stage_prompt_fingerprint`(`heldContext`/`KeptSnapshot`) + `matches_semantically()`(물리 `rev` 분리·6개 경로 통일) + `("stage","otherStages")` 스와이프 보존(B-06, B-10), ④ `place` 전 경로 보존 + `HeldDraft` 예약 스냅샷 + `story_routines_at_v1` 읽기 IPC + `logicalActionId` 계보 기반 정확히-1회 선물 커밋 규약(B-09), ⑤ `story_active_bgm_v1` 9단계 결정표 + `StoryBgmAnchorV1` 검증/복구 + `bgmContextFingerprint` + `preview_place`(B-04, B-05), ⑥ `blob_visibility` 4종 범위 매핑 원자 등록/grant + `enumerate_game_blob_refs`(B-08), ⑦ `tavern_io` `tavernRaw`/`tavernExtraRaw`/`otherTavernExtraRaw` 스와이프별 passthrough & 신뢰 경계(B-11) | Part A 완료 | `cargo fmt`, `cargo clippy` (`default` + `phase0-fault-inject`), `cargo test --workspace`, `export-bindings` 0-diff, `link-core` 정책 테스트, `pnpm check`, `pnpm test:run` |
| **Slice G1** | **공통 이야기 셸 · 3템플릿 전환 · VN 1차**: 기본 OFF 게임 플러그인 스위치, 지연 로딩 `src/pages/game/`, **`StoryPage.svelte`로 BGM·초안 소유권 이전**(전환 시 `leaveStory()` 미호출, B-05), 3템플릿(`vn \| live \| rpg`) 선택, `ReadingPosition`(with `seq`), `vnParser`·`beats`·`VnStage`·`VnDialogueBox`·`VnBacklog`·`VnComposer`·`GenerationState` | G0 | `story ↔ vn ↔ live ↔ rpg` 전환 시 LLM 0건 · 초안/위치/BGM 무중단 유지 테스트, `tokens.test.ts` |
| **Slice G2** | **라이브 스테이지 Tier 1 (GIF · WebP · APNG 교감 모드)**: 참조 시안 UI(상단 시계/날씨·호감도·촬영 모드·BGM 필, 하단 플로팅 대사창, 5버튼 도크), `AnimatedMediaStage`(자원 상한 `2048px`/`120f`/`64MiB`/동시 2클립, 호흡·TTS `speech.audible` 립싱크·히트존 무료 반응 0호출·선택 파티클), 캐릭터 스테이지 편집기, 일코 모드 완전 차단, YouTube `.screen` 가시성 × 촬영 모드 조화 | G0, G1 | HUD `visibility` 비노출, 애니메이션 상한 거부, 일코 차단, YouTube×촬영 모드 테스트, `pnpm check:layout`, Android `visualViewport`·뒤로가기 |
| **Slice G3** | **소지품 · 선물 UI · RPG 정적 장소 지도**: `logicalActionId` 기반 선물 UI & 1회 차감/기억 기록 검증, `StaticMapView`(일과 `story_routines_at_v1` 기반 NPC 배치, 장소 이동 시 `preview_place` → `placeBgmCues` 즉시 BGM 전환, NPC 대화 VN/Live 진입), SillyTavern JSONL 왕복 검증 | G0, G1, G2 | 민지 DM 비밀 비노출, 선물 다른 그룹 재시도/스와이프/분기 1회 차감, OFF 세그먼트 미소급, SillyTavern 왕복 테스트 |
| **Slice G4** | **라이브 스테이지 Tier 2 (로컬 Live2D 팩 & 오프라인 격리 브리지) — 보안·라이선스 게이트**: `SafUriCoordinator`(합집합 정리 + in-flight `pin_pending`, B-02), `StagePackService`(`stage_library.json`, `fs_confined::ExternalDir`, `model3.json` 불투명 파일 ID 화이트리스트), BYO Cubism Core 신뢰 해시·서빙 직전 재검증·해시 결합 동의(B-01), Windows 루프백 오프라인 격리 브리지 + 방향별 양방향 `postMessage` 검증, Android `AndroidStageHost.kt` 오프라인 차단·재검증·즉시 폐기, Device Link `LocalOnClient` + Browser Mode B 0-RPC(B-03). **※ 공개 활성화 전 Live2D Expandable Application 법률/라이선스 검토 완료 필수(B-12)** | G0, G2 | Windows/Android 오프라인 격리·IPC 0건·외부 fetch 0건·해시 변조 거부·동의 철회 즉시 폐기·공통 SAF(in-flight 포함)·Browser Mode B 0-RPC 테스트 |
| **Slice G5** | **장면·엔딩 편집기 · 진단 & VN/라이브 연출 변환**: 장면·엔딩 설정 UI, 엔딩 달성 기록·진단 도구, 챕터 단위 `StageDirection` 변환·중단·재개·비용 표시·잠금(`matches_semantically()`·`otherStages`·`memory-core` 비무효화 유지) | G0, G1, G3 | 연출 편집 중 재생성·스크립트·추출 정상 완료, 스와이프별 잠금 연출 보존, 0호출 재열람 테스트 |
