# Sandcastle v3 라이브 스테이지(Live2D · GIF) 게임 모드 설계안

- **작성일**: 2026-12-29 (아스트라 1차 통합 감사 P0 1건 · P1 9건 · P2 3건 전량 반영)
- **대상**: Sandcastle v3 (Windows 데스크톱 · Android 앱 · Device Link 원격 모드)
- **관련 문서**: [게임 모드 설계](game-mode.md), [음악 플레이어 & 스토리 BGM](music-bgm.md), [사용자 스크립트](user-scripts.md), [상태창 표현력·브리지](status-panel-bridge.md), [기기 연결](device-link.md)
- **상태**: 2차 아스트라 교차검증 대기 (`B-01~B-14` 전량 반영)

---

## 1. 목적과 사용자 시나리오

기존 [게임 모드 설계](game-mode.md)의 **VN(비주얼 노벨)** · **RPG(스타듀밸리식 장소/탐험)** 템플릿에 더해, 화면 가득 살아 움직이는 캐릭터(애니메이션 GIF/WebP/APNG 또는 로컬 Live2D 모델)를 마주 보고 직접 터치·교감·대화하는 **3번째 공식 게임 템플릿 `live`(라이브 스테이지)**를 추가한다.

이 모드는 별도의 독립 앱이나 분리된 저장소가 아니라 **기존 Sandcastle 이야기(사건 로그), 기억 엔진(`memory-core`), 변수/상태창, 사용자 스크립트(`script-core`), 그리고 이미 구현·검증된 음악 플레이어·스토리 BGM(`app.music` / `story_active_bgm_v1`)**과 하나의 파이프라인으로 유기적으로 동작한다.

### 핵심 설계 불변량 (보안 · 라이선스 · 비용 · 무마이그레이션)
- **단일 이야기 파일 & 0-호출 전환**: `story ↔ game(vn | live | rpg)` 전환, 터치 무료 반응, 표정/모션 미리보기, 촬영 모드, BGM/장소 메뉴 열기는 **LLM 호출 0건**을 보장한다.
- **SQLite 스키마 무변경 (Zero Migration)**: 기기 의존적 OS 경로는 `story.db`나 `meta_json`에 절대 기록하지 않는다. 동기화 가능한 메타데이터는 기존 `Story.meta_json.game`·`Person.meta_json.gameStage`·`Event.meta_json.stage`/`otherStages`에 엄격한 검증 후 저장하고, 대용량 로컬 Live2D 팩/런타임은 기기 로컬 `<app_data_dir>/stage_library.json`에 분리 저장한다.
- **AGPL-3.0 라이선스 청정성 및 Live2D 출시 게이트 (B-12)**:
  - 본 저장소는 `AGPL-3.0`이므로 독점 라이선스인 `live2dcubismcore.min.js` 바이너리를 저장소에 절대 커밋/번들하지 않는다. 기본 내장 렌더러는 100% 자체 오픈소스 `AnimatedMediaStage`(GIF/WebP/APNG/PNG)이다.
  - 사용자 모델을 자유롭게 불러오는 기능은 Live2D 공식 약관의 **Expandable Application** 조항과 관련될 수 있으므로, BYO 구조만으로 적법성을 단정하지 않는다. **Slice G4 공개 활성화 전 필수 출시 조건**으로 런타임·어댑터·사용자 모델 배포에 대한 공식 라이선스 법률 검토 완료를 명시한다.
- **메인 WebView CSP 무완화 & 네이티브 IPC 격리 (B-01)**:
  - `src-tauri/tauri.conf.json`의 `script-src 'self'`는 한 글자도 완화하지 않는다.
  - **보안 경계(5.2절) 전 항목과 테스트가 통과하기 전에는 Tier 2 Live2D 런타임을 절대 활성화하지 않는다.**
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

- **공통 이야기 셸 소유권 이전 (B-05)**: 현재 `StoryView.svelte`가 unmount 시 무조건 `music.leaveStory()`를 호출하는 구조를 변경해, **BGM 동기화·수동 오버라이드 유지·초안(`unsent`) 소유권을 상위 `StoryPage.svelte`로 올린다.**
  - `story ↔ game(vn | live | rpg)` 전환은 `StoryPage` 내부 뷰/템플릿 교체이므로 `leaveStory()`를 절대 호출하지 않는다.
  - 실제 이야기 페이지 이탈(다른 이야기 또는 비스토리 라우트 이동) 시에만 `leaveStory()`를 호출한다.
- **일코 모드(`disguiseMode`) 절대 우선**: 일코 모드가 켜지면 게임 뷰(`vn`/`live`/`rpg`), 파티클, YouTube 도크, 음악 바, 로컬/YouTube 수동 재생 진입점을 모두 즉시 차단하고 위장 스토리 화면으로 폴백한다.

---

## 3. UI 레이아웃 · 인터랙션 · 자원 제한

### 3.1 레이어 스택 및 참조 시안 구성
1. **L0 — 배경(Backdrop)**: `StoryGameMeta.backgrounds[canonicalPlace]` → 챕터 배너 → 시간대(`effectiveClockAtMs`) 토큰 그라데이션.
2. **L1 — 캐릭터 스테이지(`LiveStageViewport`)**:
   - **Tier 1 (`AnimatedMediaStage`, 기본 내장)**: GIF/WebP/APNG/PNG 크로스페이드, 미세 호흡(`prefers-reduced-motion` 시 정지), TTS `speech.audible` 기반 발화 펄스, 정규화 `[0..1]` 터치 히트존(머리 쓰다듬기 등) + 원형 터치 리플.
   - **Tier 2 (`Live2DStageFrame`, 조건부 격리)**: 검증된 BYO Cubism Core + 로컬 모델 팩을 전용 루프백 프레임에서 WebGL2 렌더링(시선 추적·물리·히트 영역·표정·모션·립싱크).
3. **L2 — 환경 파티클 레이어(선택, 기본 OFF)**: 눈·비·벚꽃·반딧불·보케 Canvas2D(Android 파티클 수 상한 축소, 백그라운드 탭·`prefers-reduced-motion` 자동 정지, 0 LLM 호출).
4. **L3 — 플로팅 HUD & 대사창**:
   - **좌상단 필**: 이야기 시계(`HH:MM`, `effectiveClockAtMs`) + 현재 장소/날씨 변수(`visibility` 통과 값만).
   - **우상단 클러스터**: 핵심 관계/상태 필(`♡ 호감도 1`, `visibility` 통과 값만) + 설정/뷰 전환 버튼 + 보조 줄 **촬영 모드** 토글 및 **미니 BGM 필**.
   - **하단 플로팅 대사창**: 화자 배지(`● 캐릭터명` + TTS 표시 점) + 고대비(≥ 4.5:1) 반투명 카드(`beats.ts`의 `textOffset` + `textHash`).
   - **하단 5개 원형 액션 도크** (터치 영역 ≥ 44px): `대화` · `표정` · `행동` · `선물` · `이동`.
     - `대화` 시 Android `visualViewport` 키보드 높이(`--keyboard`)와 대사창·도크가 겹치지 않도록 자동 조정한다.

### 3.2 Tier 1 애니메이션 자원 제한 (B-13)
압축 파일 크기(기존 블롭 상한 `16 MiB`)만으로는 디코딩 메모리 폭증을 막을 수 없으므로 등록·렌더링 시 아래 상한을 강제한다.
- 단일 이미지/애니메이션 최대 해상도: `2048 × 2048 px` (`4,194,304 px`)
- 애니메이션(GIF/WebP/APNG) 최대 프레임 수: `120` 프레임
- 단일 클립 예상 RGBA 디코딩 상한: `64 MiB` (`width × height × 4 × frames`), 초과 시 등록 거부(명확한 진단 메시지 표시)
- 동시 스테이지 활성 클립 수: 크로스페이드 중 최대 `2`개(현재 + 전환 대상), 비활성 클립은 즉시 `<img>`/object URL 해제
- Android 저사양/메모리 압박 시 정적 첫 프레임 폴백 옵션 제공

### 3.3 터치 상호작용 비용 원칙
- **무료 반응 모드 (기본값, LLM 호출 0건)**: 히트존 터치 시 바인딩된 모션/표정/클립과 로컬 반응 대사(`localLines`)만 표시. DB 사건 기록 0건.
- **대화 연계 모드 (명시적 버튼)**: 사용자가 행동 시트에서 명시적으로 보낼 때만 `timeline.send`로 일반 사건 1건 전송.

---

## 4. 음악 플레이어 & 스토리 BGM 유기적 연동 계약 (B-04, B-05, B-13)

[음악 플레이어 & 스토리 BGM](music-bgm.md)의 `MusicService`·`StoryBgmDirector`·`story_active_bgm_v1`을 게임 모드 전체의 단일 오디오 백본으로 연결한다.

### 4.1 결정론적 BGM 우선순위 표 (`story_active_bgm_v1`)

기존 플러그인 OFF 경로의 동작을 100% 보존하고, 게임 플러그인 ON 경로의 모든 모호성을 아래 9단계 결정표로 고정한다.

```rust
pub struct StoryActiveBgmInputV1 {
    pub story_id: String,
    pub persona_id: Option<String>,
    /// 게임 모드 시점 추적용 (생략 시 기존처럼 최신 팁까지)
    pub upto_seq: Option<String>,
    /// 현재 읽고 있는 비트의 글자 위치 (같은 사건 내 복수 StageCue 중 해당 비트 선택)
    pub beat_text_offset: Option<u32>,
    /// 게임 플러그인 활성 여부 (false면 기존 5단계 해석기 그대로 실행)
    pub game_enabled: bool,
    /// 사건 생성 전 정적 지도/스테이지에서 이동한 임시 미리보기 장소 (선택)
    pub preview_place: Option<String>,
    /// 기존 visibility / restore fence
    pub expected_visibility_epoch: Option<String>,
    pub expected_restore_generation: Option<String>,
}
```

| 단계 | 조건 | 결과 / 다음 단계 |
|---:|---|---|
| 1 | `meta.bgm.enabled == false` 또는 스키마 무효 | `Disabled` 반환 |
| 2 | `game_enabled == false` 또는 유효한 게임 BGM 매핑(`placeBgmCues`/`scenes[].bgmCue`/`StageCue.bgmCue`) 없음 | **기존 5단계 해석기 그대로 호출** (바이트 단위 하위 호환 보장) |
| 3 | `game_enabled == true` — 가시 `scene` 사건을 `upto_seq`(없으면 팁)까지 스캔, fence 검증 | 유효한 기준 사건(`anchor_event`)과 현재 대표 장소(`canonical_place = alias(preview_place ?? last_event_place)`), 활성 장면(`active_scene`) 확정 |
| 4 | 프론트 `StoryBgmDirector`의 수동 오버라이드 일치 | 수동 곡 유지 (아래 4.2 무효화 정책 적용) |
| 5 | **유효 범위 내 AI `<bgm>` 지시** (`meta.bgm.auto_switch == true`일 때만): `anchor_event`와 **같은 대표 장소·같은 활성 장면 경계 안에서** 가장 최근의 유효한 `<bgm>off</bgm>` 또는 `<bgm>라벨</bgm>` | 있으면 `Stop` 또는 `Cue(label)` 반환. **단, 이후 새로운 대표 장소(`place`) 이동이나 `GameScene` 전이가 일어나면 이전 장소/장면의 AI `<bgm>`/`off` 효력은 종료**되고 6~9단계로 내려간다! |
| 6 | **현재 비트의 잠긴 `StageCue.bgmCue`**: `anchor_event.meta_json.stage`의 `cues` 중 `textOffset <= beat_text_offset`인 가장 마지막 큐에 유효한 `bgmCue` 라벨 존재 | `Cue(label)` 반환 (`auto_switch` 여부와 무관하게 연출로 지정한 곡 적용) |
| 7 | **활성 `GameScene.bgmCue`**: 현재 조건이 참인 활성 장면에 유효한 `bgmCue` 라벨 존재 (`GameScene` > `placeBgmCues` 우선) | `Cue(label)` 반환 (`auto_switch == false`여도 게임 장면 매핑은 적용) |
| 8 | **대표 장소 매핑 `placeBgmCues[canonical_place]`**: `preview_place`(사건 미생성 이동 포함) 또는 최신 확정 사건의 `place`가 `placeAliases`로 정규화되어 매핑 존재 | `Cue(label)` 반환 (`auto_switch == false`여도 장소 이동 즉시 BGM 전환, LLM 호출 0건) |
| 9 | **스토리 기본 BGM** (`meta.bgm.default*`) | 기존 `Default` 또는 `None` 반환 |

- **라벨 전용 검증 불변량**: `placeBgmCues`, `GameScene.bgmCue`, `StageCue.bgmCue`는 오직 `StoryBgmConfig.cues[].label` 문자열만 허용하며, `story_bgm::names_a_path` 및 `tavern::normalize_bgm_label` 검증을 통과해야 한다(OS 경로·트랙 UUID 저장 금지).
- **계약 동시 갱신 대상**: `src-tauri/src/ipc/music_contract.rs`, `music_commands.rs`, `crates/link-core/src/registry.rs:196`, `export-bindings` → `src/lib/bindings.ts`, `src/lib/ipc/musicMock.ts`, `src/lib/ipc/remoteTransport.ts`.

### 4.2 시점 추적 및 수동 오버라이드 무효화 분리 (B-05)
- **연출 전용 편집과 BGM 지시 변경 분리**:
  - 기존 `(storyId, lastSceneUid, lastSceneRev)` 키는 `Event.meta_json.stage` 표정 편집만으로 `rev`가 올라 수동 BGM 오버라이드를 의도치 않게 해제하는 문제가 있었다.
  - 이를 해결하기 위해 `story_active_bgm_v1` 응답에 **`bgmContextFingerprint: string`**(최신 가시 `scene` 사건 UID + 본문 `<bgm>` 지시 해시 + 현재 `canonicalPlace` + 활성 `GameScene.id` + 현재 비트의 `StageCue.bgmCue` 해시로 구성, **표정/배경 전용 `stage` 편집은 제외**)을 포함한다.
  - 수동 오버라이드 키는 `(storyId, bgmContextFingerprint)`로 고정한다. 따라서 표정만 고치거나 `story ↔ vn ↔ live ↔ rpg`를 오갈 때는 수동 곡이 유지되고, 실제 서사 `<bgm>`·장소·장면·`StageCue.bgmCue`가 바뀔 때만 오버라이드가 자연스럽게 해제된다.
- **시점 BGM 따라가기 (선택, 기본 OFF)**:
  - 활성화 시 `StoryPage`가 현재 `ReadingPosition` (`eventUid`, `seq`, `activeSwipe`, `textHash`, `textOffset`) + visibility/restore fence를 `story_active_bgm_v1`에 전달해 해당 비트의 BGM을 0 LLM 호출로 동기화한다.

### 4.3 TTS 립싱크 · 안전한 오디오 분석 · YouTube×촬영 모드 정책 (B-13)
- **TTS 립싱크 (1차 기본)**: `speech.svelte.ts`의 기존 `speech.audible` 신호로 `app.music` 자동 덕킹과 캐릭터 발화 립싱크 애니메이션을 동시 구동한다.
- **선택적 로컬 오디오 분석(`AnalyserNode`)**:
  - 로컬 `<audio>` 소유권(`LocalAudioEngine`) 내부에서 단일 `AudioContext`/`AnalyserNode`만 지연 생성·해제한다.
  - CORS/노드 연결이 실패하면 즉시 분석을 비활성화하고 원본 `<audio>` 직접 출력을 유지해 **분석 실패로 일반 음악이 무음화·중단되는 일을 원천 차단**한다.
  - YouTube는 크로스오리진 격리 유지(오디오 분석 영구 제외).
- **촬영 모드 × YouTube 정책**: YouTube 재생 중 촬영 모드를 켜면 ① `200×200` `.screen` 도크를 가리지 않고 모서리에 유지하거나 ② 사용자 확인으로 YouTube를 일시정지한 뒤 전체 UI를 숨긴다.

---

## 5. 에셋 · 보안 격리 · 블롭 · 가시성 · 실리태번 계약 (B-01, B-02, B-03, B-06~B-11)

### 5.1 동기화 메타데이터 및 공통 참조 열거기 (B-08)

#### A. 실제 코드베이스 기준 블롭 등록·권한·동기화 계약
현재 저장소는 미참조 블롭 자동 삭제 GC가 없고 등록된 `sync_blobs` 전체를 백업(`.scbackup`, `crates/sync-core/src/backup.rs`)·E2EE 업로드/다운로드(`engine/push.rs`, `engine/pull.rs`, `engine.rs`, `merge/scripts.rs`)한다. 특히 `crates/story-core/src/visibility.rs:637-639`는 grant가 없는 블롭을 레거시 호환용으로 읽기 허용하므로, **새 Stage 블롭은 등록과 가시성 grant 부여를 단일 트랜잭션으로 원자 처리**해 grant 없는 상태로 남기지 않는다.

- **공통 참조 열거기 (`enumerate_game_blob_refs`)**를 `crates/story-core`에 두고, 향후 블롭 정리(GC)·백업 검증·가시성 범위 동기화(`visibility.rs:614-698`, `merge/scripts.rs`)가 동일한 목록을 참조한다:
  1. `Person.meta_json.gameStage.mediaClips[].blobSha256` (Person 범위 grant)
  2. `Story.meta_json.game.backgrounds[*].blobSha256` (Story 범위 grant)
  3. `Event.meta_json.stage.cues[*].background.blobSha256` 및 `cg.blobSha256` (Event/Story 범위 grant)
  4. `Event.meta_json.otherStages` 내 비활성 스와이프·분기 보존 연출·복구 가능한 soft-delete 사건의 모든 `blobSha256`
- **제외 대상**: Tier 2 로컬 Live2D 모델 폴더 및 BYO Cubism Core 런타임 파일은 `sync_blobs`, `.scbackup`, E2EE 동기화에 절대 등록하지 않는다.

#### B. 스키마 요약 (G0에서 공통 타입 확정)
- `Person.meta_json.gameStage` (`PersonGameStageMeta` v1): `preferredMode: "auto" | "media" | "live2d"`, `mediaClips: StageMediaClip[]`, `live2dRef?: { packName, manifestSha256, expressionMap, motionMap }`, `hitZones: StageHitZone[]` (OS 경로 절대 금지, `names_a_path` 검사).
- `Story.meta_json.game` (`StoryGameMeta` v1): `variables: GameVariable[]`, `scenes: GameScene[]`, `endings: GameEnding[]`, `backgrounds: Record<string, ImageRef>`, `placeAliases: Record<string, string>`, `defaultTemplate?: "vn" | "live" | "rpg"`, `rpgDialogueTemplate?: "vn" | "live"`, `placeBgmCues?: Record<string, string>`, `liveStage?: { pinnedVarKey?, weatherVarKey?, defaultParticles?, aiStageCues? }`.
- `Event.meta_json.stage` / `Event.meta_json.otherStages` (`StageDirection` v1): 스와이프별 잠금 연출 보존을 위해 `events.rs:550-557` 스와이프 교환 목록과 `script_runtime/reply.rs:87-109` 투영 목록에 `("stage", "otherStages")`를 등록한다(B-10).

### 5.2 Tier 2 BYO Live2D 신뢰 검증 · 오프라인 격리 · 공통 Android SAF · Device Link (B-01, B-02, B-03)

**이 절의 모든 계약과 테스트가 충족되기 전까지 Tier 2 Live2D 런타임은 비활성(feature-gated / blocked) 상태로 유지한다.**

#### A. BYO Cubism Core 신뢰 검증 (B-01)
1. **신뢰 해시 화이트리스트**: 지원하는 공식 `live2dcubismcore.min.js` 버전별 `(version, exact_sha256, max_bytes)` 테이블을 Rust에 내장한다. 미등록·임의 JS 파일은 등록 자체를 거부한다.
2. **등록·실행 시점 동일 바이트 재검증**: 사용자가 등록한 파일은 `<app_data_dir>/runtimes/live2d/<sha256>.js`로 복사·읽기전용 보관하며, 루프백 서버가 서빙하기 직전 **메모리로 읽은 동일 바이트의 SHA-256을 다시 계산해 화이트리스트 및 동의 해시와 대조**한다(디스크 TOCTOU 차단).
3. **해시 결합 동의 & 자동 철회**: 기기 로컬 동의 `game.live2dRuntimeConsent: Option<{ version: string, runtimeSha256: string, grantedAtMs: i64 }>`는 `runtimeSha256 + version`에 결합된다. 파일이 교체·삭제되거나 동의가 철회되면 즉시 무효화된다.

#### B. 오프라인 루프백 격리 브리지 (`stage_bridge.rs`, Windows 데스크톱, B-01)
1. **지연 기동 & Draining 종료**: 유효한 동의 + Live2D 활성 시에만 `127.0.0.1:0` 무작위 포트 루프백 HTTP 서버를 기동한다(`is_local_url() == false` → Tauri IPC 100% 차단). 동의 철회·일코 모드·앱 종료 시 즉시 `Draining` 상태로 전환해 신규 요청 거부 + 기존 iframe `src = "about:blank"` 제거 및 언마운트로 실행 중인 JS/WASM 즉시 종료.
2. **예측 불가능한 세션 URL & 불투명 파일 ID**:
   - 모든 요청 경로는 `/s/{256bit_session_token}/host`, `/s/{token}/core`, `/s/{token}/f/{opaque_file_id}` 형식만 허용한다(경로 문자열 라우팅 금지; `model3.json` 검증 시 허용된 파일마다 `f0..fN` 불투명 ID 부여, 최대 `256`개 파일, 단일 `32 MiB`, 합계 `128 MiB`, `fs_confined::ExternalDir`로 매 요청 핸들 기반 읽기).
   - 서버는 `Host` 헤더가 정확히 `127.0.0.1:<port>`인지, HTTP 메서드가 `GET`인지 검증하고, 모든 응답에 엄격한 `Content-Type` + `X-Content-Type-Options: nosniff` + `Cache-Control: no-store`를 강제한다.
3. **최소 권한 오프라인 CSP & iframe sandbox**:
   - `stage_host.html` 응답 헤더:
     `Content-Security-Policy: default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' blob: data:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-src 'none'; worker-src 'none'; object-src 'none'; frame-ancestors tauri://localhost http://tauri.localhost https://tauri.localhost` (개발 빌드만 `http://localhost:1420` 추가)
   - 부모 iframe 속성: `sandbox="allow-scripts"` (최소 권한; `allow-same-origin` 제외 또는 세션 오리진 격리 필요 시 `allow-scripts allow-same-origin`이되 `127.0.0.1:<port>`가 부모 `tauri.localhost`와 크로스오리진임이 보장되므로 부모 DOM/스토리지 접근 불가; WebGL/fetch가 `'self'` 오리진을 필요로 하므로 `sandbox="allow-scripts allow-same-origin"` + 엄격한 `default-src 'none'` + `connect-src 'self'` + `frame-ancestors` + `session_token` 인증 조합을 명시하고 테스트로 부모 접근 불가·외부 fetch 불가·Tauri IPC 불가를 모두 검증한다).
4. **양방향 `postMessage` 검증**: 부모↔프레임 모든 메시지는 `event.origin === expectedOrigin`, `event.source === iframe.contentWindow`, `msg.token === channelToken`, `msg.gen === sessionGen`, 엄격한 타입/범위 스키마 검증을 통과해야 한다.

#### C. 프로세스 공통 Android SAF 권한 관리자 (`SafUriCoordinator`, B-02)
- 기존 `MusicService`가 단독으로 `MusicBridge.reconcilePersistedSafUris`를 호출하면 Stage 전용 SAF URI를 해제해 버리는 충돌을 막기 위해, 프로세스 공통 `SafUriCoordinator`를 도입한다.
- 모든 로컬 라이브러리(`MusicService`, `StagePackService`)는 각자의 URI 집합을 `SafUriCoordinator`에 등록하며, **전체 라이브러리의 초기 로드·복구가 완료된 이후에만** 합집합 기준으로 잔여 SAF 권한을 정리한다.
- `src-tauri/src/data_reset.rs`에 `stage_library.json`, `.tmp`, `.corrupt`, `runtimes/`(앱 소유 사본)를 등록하고(사용자 원본 모델 폴더는 절대 삭제 금지), 초기화 시 `SafUriCoordinator.release_all()`을 호출한다.
- Android Live2D 실행은 메인 WebView가 아닌 `AndroidStageHost.kt`(별도 비특권 네이티브 WebView, `addJavascriptInterface` 0건, `allowFileAccess = false`, `allowContentAccess = false`, `isMainFrame` 검증)에서만 허용한다.

#### D. Device Link & Browser Mode B 0-RPC 계약 (B-03)
- 모든 `stage_pack_*`, `stage_runtime_*`, `stage_bridge_*` 커맨드를 `crates/link-core/src/registry.rs`에 `LocalOnClient blocked(...)`로 등록한다.
- **`src/lib/ipc/remoteTransport.ts`**: `ensureCsrf()` 이전 분기에 `stage` 로컬 명령 전용 핸들러(또는 `linkCommandTable` 기반 미지원 `LocalOnClient` 명령의 즉각 로컬 거부)를 추가해 Browser Mode B에서 **HTTP RPC 0건**을 구조적으로 보장하고 Tier 1(`AnimatedMediaStage`)으로 자동 폴백한다.
- `device_link/rpc.rs`와 `device_link/transfer/http.rs`에서 `game.live2dRuntimeConsent` / `allowLocalLive2dRuntime`을 직렬화·전송·가져오기에서 완전 제외/마스킹하고, 동의 변경은 기기 로컬 전용 IPC로만 허용한다.

### 5.3 `<stage>` 숨김 태그 · 프롬프트 지문 · 연출×생성 비충돌 (B-06, B-10)
- **공통 숨김 태그 처리기 (B-06)**: `crates/tavern`의 단일 숨김 태그 제거 함수(256 UTF-8 바이트 상한 + 미완성 태그 이후 본문 보존 규칙 포함)를 `crates/story-core/src/events.rs`(`strip_hidden_tags`, 검색 `:1343`, 원문 회상 `:1431`), `crates/tavern/src/variables.rs`, `excerpt.rs`, `lint.rs`, `crates/memory-core/src/extract.rs`, `lib.rs`, `recall.rs`, `src-tauri/src/notify.rs`, `previews.rs`, `src/app/side/moments.ts`, 그리고 전 5개 생성 확정 경로(A-01)가 공유하도록 통일해 `<bgm>`과 `<stage>`를 일관되게 숨긴다.
- **프롬프트 지문 (`stage_prompt_fingerprint`)**: `aiStageCues == false`이면 프롬프트 변경 0바이트; `true`이면 실제 주입한 허용 표정/모션/날씨 라벨과 지시문을 `story_bgm.rs:183-200` 패턴으로 지문화해 보류·재시도·부분 채택(`generation_keep.rs`)에서 일관 검증한다.
- **연출 전용 편집 × 진행 중 생성 비충돌 (B-10)**:
  - 동기화용 전체 `version_hash`와 생성 대상의 의미적 동일성 해시(`semantic_version_hash`, `meta_json`에서 `"stage"`와 `"otherStages"`만 제외하고 본문·청중·채널·첨부·활성 스와이프는 모두 포함)를 분리한다.
  - 재생성·이어쓰기·부분 채택의 `TargetEventBinding`은 `semantic_version_hash`로 대상 변조를 검사하므로, 생성 진행 중 표정·배경만 고쳐도 `target_changed` 보류/거절이 발생하지 않는다.
  - 동시에 `("stage", "otherStages")`를 `events.rs:550-557` 스와이프 교환 목록과 `script_runtime/reply.rs:87-109` 투영 목록에 추가해 스와이프 전환 시 각 답변의 잠금 연출을 보존한다.

### 5.4 게임 변수 공개 범위 · 플러그인 OFF 규칙 · `place`/선물 원자성 · SillyTavern 경계 (B-07, B-09, B-11)

#### A. 변수 공개 범위(`GameVariable.visibility`) — G0 선행 구현 (B-07)
G2 라이브 스테이지 HUD가 변수를 읽기 전에 **G0에서 Rust 단일 권한 판정 엔진을 선행 구축**한다.
- `GameVariable`에 `ownerPersonId?: string`(생략 시 현재 페르소나)과 `visibility: "public" | "witnesses" | "private" | "system"`(미지정 시 `"system"`)을 정의한다.
- `src-tauri/src/variables.rs`의 `Origin`을 확장해 각 변수값의 `contributors`(누적 변경에 기여한 모든 사건의 목격자 집합 교집합)와 `owner`를 추적한다.
- **계산용 상태(내부 `compute_state`)와 노출용 상태(`visible_state_for(viewer_context)`)를 완전 분리**한다:
  - `SceneAll`은 빈 `viewers`로 무제한 허용하지 않고, 현재 장면의 명시적 참여자 집합(`scene_participants`)에 대해 `witnesses` 교집합을 검사한다.
  - `expand_for_prompt()`는 `Story.meta_json.game.variables`를 병합된 정의 집합에 포함시켜 `visibility == "system"` 또는 비인가 변수가 `is_none_or` 폴백으로 매크로 유출되는 경로를 차단한다.
  - 프롬프트 상태표, 매크로 확장, 장면 설명, 스크립트 `ctx.vars`, DM, 그리고 라이브 스테이지 HUD 필이 모두 동일한 `visible_state_for()` 결과를 사용한다.
- **플러그인 OFF 규칙**: 게임 플러그인이 꺼진 기간에 확정된 사건은 `meta_json.gameVarSkipped = true`로 표시(또는 게임 변수 제안 미적용)하며, 나중에 플러그인을 다시 켜도 OFF 기간의 대화를 게임 변수에 소급 재생하지 않는다.

#### B. `place` 전 경로 보존 및 선물 논리 행동 ID 원자성 (B-09)
- **Zero-Migration `place` 보존**: `StartGenerateInputV1`과 `GenerateActionInputV1`에 선택 필드 `place: Option<String>`을 추가하고, 사용자·답변 사건 생성 시 저장한다. `HeldDraft`는 스키마 변경 없이 기존 `meta_json` 예약 키(`heldContext: { place, participants, witnesses, logicalActionId }`)로 요청 시점의 장소·참여자·목격자·논리 행동 ID를 보존하고 채택 시 복원한다.
- `crates/story-core/src/events.rs:1593-1614`의 사용자 사건 재사용 검사에 `place` 일치 검증을 추가한다.
- **선물 원자성**: 선물 차감과 관계 서술 기록은 재시도마다 바뀌는 `requestId`가 아니라 행동 시작 시 발급한 불변 `logicalActionId` + `generationGroup`에 결합해, 재시도·재생성·스와이프·보류 채택·분기 어디에서도 정확히 1회만 차감·기록되도록 보장한다.

#### C. SillyTavern JSONL passthrough 신뢰 경계 (B-11)
- **원본 보존 영역 vs 실행 가능 메타 분리**:
  - 가져온 JSONL의 미지 `chat_metadata` 필드는 `Story.meta_json.tavernRaw`(상한 `64 KiB`), 메시지 미지 `extra` 필드는 `Event.meta_json.tavernExtraRaw`(사건당 상한 `32 KiB`)에 원본 보존한다. 내보내기 시 `tavernRaw`/`tavernExtraRaw`를 베이스로 깔고 그 위에 최신 `variables`·`sandcastle`·`reasoning`을 결정론적 순서로 병합한다.
  - `mes`와 활성 `swipes[swipe_id]`가 다를 때는 활성 스와이프 본문을 우선 기준으로 삼고, 스와이프별 `extra.sandcastle.stage`는 각 스와이프 본문 해시와 대조해 불일치 시 무시한다.
  - **외부 JSONL 신뢰 제한**: 외부 파일에서 가져온 변수·설정은 목격 근거를 날조하지 않으며(목격자 불명 값은 `witnesses`로 NPC에 노출 불가), 기존 앱의 사용자 스크립트 승인 상태·권한·`allowLocalLive2dRuntime` 동의·보안 설정을 절대 변경/활성화할 수 없다.

---

## 6. 의존성 재정렬된 통합 구현 슬라이스 (G0~G5)

아스트라 1차 감사의 의존성 지적을 반영해 **모든 공통 타입·정책·가시성·BGM·블롭·장소 계약을 G0에 집중 배치**하고, 후속 슬라이스(G1~G5)가 순방향 의존성만으로 깔끔하게 구현되도록 재정렬한다.

| 슬라이스 | 핵심 범위 | 선행 의존 | 완료·검증 기준 |
|---|---|---|---|
| **Slice G0** | **공통 백엔드 코어 계약 (전 템플릿 공통 토대)**: ① `StoryGameMeta` v1 / `PersonGameStageMeta` v1 / `StageDirection` v1 스키마 & 검증 + 게임 플러그인 ON/OFF 비소급 계약, ② `GameVariable.visibility` + 누적 목격자 + `compute_state`/`visible_state_for` 분리(B-07), ③ `crates/tavern` 공통 `<bgm>`/`<stage>` 숨김 처리기 + `stage_prompt_fingerprint` + `semantic_version_hash` & `("stage","otherStages")` 스와이프 보존(B-06, B-10), ④ `place` 전 경로 보존 + `HeldDraft` 예약 스냅샷 + `story_routines_at_v1` 읽기 IPC(B-09), ⑤ `story_active_bgm_v1` 9단계 결정표 + `upto_seq`/`beat_text_offset`/`preview_place`/`bgmContextFingerprint`(B-04, B-05), ⑥ `enumerate_game_blob_refs` + 블롭 등록/가시성 grant 원자화(B-08), ⑦ `tavern_io` `tavernRaw`/`tavernExtraRaw` passthrough & 신뢰 경계(B-11) | Part A(A-01~A-10) 완료 | `cargo fmt`, `cargo clippy` (`default` + `phase0-fault-inject`), `cargo test --workspace`, `export-bindings` 0-diff, `link-core` 정책 테스트, `pnpm check`, `pnpm test:run` |
| **Slice G1** | **공통 이야기 셸 · 3템플릿 전환 · VN 1차**: 기본 OFF 게임 플러그인 스위치, 지연 로딩 `src/pages/game/`, **`StoryPage.svelte`로 BGM·초안 소유권 이전**(전환 시 `leaveStory()` 미호출, B-05), 3템플릿(`vn \| live \| rpg`) 선택, `vnParser`·`beats`(`textOffset`+`textHash`)·`VnStage`·`VnDialogueBox`·`VnBacklog`·`VnComposer`·`GenerationState` | G0 | `story ↔ vn ↔ live ↔ rpg` 전환 시 LLM 0건 · 초안/위치/BGM 무중단 유지 테스트, `tokens.test.ts` |
| **Slice G2** | **라이브 스테이지 Tier 1 (GIF · WebP · APNG 교감 모드)**: 참조 시안 UI(상단 시계/날씨·호감도·촬영 모드·BGM 필, 하단 플로팅 대사창, 5버튼 도크), `AnimatedMediaStage`(자원 상한 `2048px`/`120f`/`64MiB`/동시 2클립, 호흡·TTS `speech.audible` 립싱크·히트존 무료 반응 0호출·선택 파티클), 캐릭터 스테이지 편집기, 일코 모드 완전 차단, YouTube `.screen` 가시성 × 촬영 모드 조화 | G0, G1 | HUD `visibility` 비노출 테스트, 애니메이션 상한 거부 테스트, 일코 차단, YouTube×촬영 모드 테스트, `pnpm check:layout`, Android `visualViewport`·뒤로가기 |
| **Slice G3** | **소지품 · 선물 원자성 · RPG 정적 장소 지도**: `logicalActionId` + `generationGroup` 기반 1회 선물 차감/기억 기록, `StaticMapView`(일과 `story_routines_at_v1` 기반 NPC 배치, 장소 이동 시 `preview_place` → `placeBgmCues` 즉시 BGM 전환, NPC 대화 VN/Live 진입), SillyTavern JSONL 왕복 검증 | G0, G1, G2 | 민지 DM 비밀 비노출, 선물 재시도/스와이프/보류 1회 차감, OFF 기간 미소급, SillyTavern 왕복 테스트 |
| **Slice G4** | **라이브 스테이지 Tier 2 (로컬 Live2D 팩 & 오프라인 격리 브리지) — 보안·라이선스 게이트**: `SafUriCoordinator` 프로세스 공통 SAF 관리(B-02), `StagePackService`(`stage_library.json`, `fs_confined::ExternalDir`, `model3.json` 불투명 파일 ID 화이트리스트), BYO Cubism Core 신뢰 해시·재검증·해시 결합 동의(B-01), Windows 루프백 오프라인 격리 브리지(`default-src 'none'`, `nosniff`, `channelToken`+`gen`, Draining 종료), Device Link `LocalOnClient` + Browser Mode B 0-RPC(B-03), 후속 Android `AndroidStageHost.kt`. **※ 공개 활성화 전 Live2D Expandable Application 법률/라이선스 검토 완료 필수(B-12)** | G0, G2 | 루프백 OOPIF IPC 0건 · 외부 fetch 0건 · 해시 변조 거부 · 동의 철회 즉시 종료 · 공통 SAF 충돌 없음 · Browser Mode B 0-RPC 테스트 |
| **Slice G5** | **장면 · 엔딩 · 진단 & VN/라이브 연출 변환**: 활성 `GameScene`(`bgmCue` 포함), `GameEnding` 결정론적 판정, 진단 도구, 챕터 단위 `StageDirection` 변환·중단·재개·비용 표시·잠금(`semantic_version_hash`·`otherStages`·`memory-core` 비무효화 유지) | G0, G1, G3 | 연출 편집 중 재생성/추출 정상 완료, 스와이프별 잠금 연출 보존, 0호출 재열람 테스트 |
