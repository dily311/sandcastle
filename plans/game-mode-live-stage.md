# Sandcastle v3 라이브 스테이지(Live2D · GIF) 게임 모드 설계안

- **작성일**: 2026-12-29
- **대상**: Sandcastle v3 (Windows 데스크톱 · Android 앱 · Device Link 원격 모드)
- **관련 문서**: [게임 모드 설계](game-mode.md), [음악 플레이어 & 스토리 BGM](music-bgm.md), [사용자 스크립트](user-scripts.md), [상태창 표현력·브리지](status-panel-bridge.md), [기기 연결](device-link.md)
- **상태**: 초안 작성 완료 (01:00 이후 아스트라 교차검증 대기)

---

## 1. 목적과 사용자 시나리오

기존 [게임 모드 설계](game-mode.md)의 **VN(비주얼 노벨)** · **RPG(스타듀밸리식 장소/탐험)** 템플릿에 더해, 화면 가득 살아 움직이는 캐릭터(Live2D 모델 또는 애니메이션 GIF/WebP/APNG)를 마주 보고 직접 터치·교감·대화하는 **3번째 공식 게임 템플릿 `live`(라이브 스테이지)**를 추가한다.

이 모드는 별도의 독립 앱이나 분리된 저장소가 아니라 **기존 Sandcastle 이야기(사건 로그), 기억 엔진(`memory-core`), 변수/상태창, 사용자 스크립트(`script-core`), 그리고 이미 구현·검증된 음악 플레이어·스토리 BGM(`app.music` / `story_active_bgm_v1`)**과 하나의 파이프라인으로 유기적으로 동작한다.

### 핵심 사용자 시나리오
1. **몰입형 풀스크린 교감 화면**: 캐릭터가 세로(모바일) 또는 적응형(데스크톱) 풀스크린 무대 중앙에 숨 쉬며 서 있고, 상단에는 이야기 시각·날씨/장소·호감도(핵심 변수) 필과 촬영 모드·BGM 미니 컨트롤이, 하단에는 반투명 대사창과 5개 원형 액션 버튼(`대화`, `표정`, `행동`, `선물`, `이동`)이 떠 있다.
2. **즉시 사용 가능한 GIF/WebP/APNG 스테이지 (Tier 1)**: 별도 SDK 설치 없이 캐릭터에 등록된 표정 이미지나 움직이는 GIF/WebP/APNG 클립만으로 숨쉬기·부드러운 전환·터치 반응(머리 쓰다듬기 등)·음성 립싱크 펄스·계절/날씨 파티클을 즉시 즐길 수 있다.
3. **로컬 폴더 참조형 Live2D 모델 팩 (Tier 2)**: 로컬 음악 파일과 동일한 무업로드 원칙으로 기기의 Live2D 모델 폴더(`*.model3.json`, `*.moc3`, 텍스처, 표정/모션)를 복사 없이 안전하게 스트리밍하고, 시선 추적·물리·히트 영역 터치·표정/모션·실시간 립싱크를 지원한다.
4. **음악 플레이어·스토리 BGM 유기적 연동**: 스토리 ↔ VN ↔ 라이브 스테이지 ↔ RPG 사이를 오가도 음악이 끊기지 않으며, 장소 이동·장면 전환·AI `<bgm>` 태그·TTS 음성 덕킹·촬영 모드가 하나의 `StoryBgmDirector` 위에서 자연스럽게 맞물린다.

### 핵심 설계 불변량 (Non-Goals & 보안/라이선스 경계)
- **단일 이야기 파일 & 0-호출 전환**: `story ↔ game(vn | live | rpg)` 전환, 터치 반응(무료 모드), 표정/모션 미리보기, 촬영 모드, BGM/장소 메뉴 열기는 **LLM 호출 0건**을 보장한다.
- **SQLite 스키마 무변경 (Zero Migration)**: 기기 의존적 OS 경로는 `story.db`나 `meta_json`에 절대 기록하지 않는다. 동기화 가능한 메타데이터는 기존 `Story.meta_json.game`·`Person.meta_json.gameStage`·`Event.meta_json.stage`에 엄격한 검증 후 저장하고, 대용량 로컬 Live2D 팩/런타임은 기기 로컬 `<app_data_dir>/stage_library.json`에 분리 저장한다.
- **AGPL-3.0 라이선스 청정성**: 본 저장소는 `AGPL-3.0`이므로 독점 라이선스인 `live2dcubismcore.min.js` 바이너리를 저장소에 절대 커밋/번들하지 않는다. 기본 내장 렌더러는 100% 자체 오픈소스 `AnimatedMediaStage`(GIF/WebP/APNG/PNG)이며, Live2D는 사용자가 합법적으로 보유한 Cubism Core 런타임을 로컬 등록(BYO)하는 플러그형 어댑터로 분리한다.
- **메인 WebView CSP 무완화 & 네이티브 IPC 격리**: `src-tauri/tauri.conf.json`의 `script-src 'self'`는 한 글자도 완화하지 않는다(`'unsafe-eval'` / `'wasm-unsafe-eval'` 메인 창 추가 금지). BYO Live2D 런타임과 모델은 `yt_bridge.rs`와 동일한 격리 원칙의 **전용 로컬 루프백 HTTP 서버(`http://127.0.0.1:<ephemeral>`, `is_local_url() == false`)** 위 격리 프레임(Windows) 또는 비특권 별도 네이티브 WebView(Android, `addJavascriptInterface` 0건)에서만 실행하며, 자체 오프라인 CSP(`default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'`)로 외부 네트워크 유출과 Tauri IPC 접근을 이중 차단한다.
- **YouTube 임베드 정책 준수**: 촬영 모드 등에서 유튜브 BGM이 재생 중일 때 `200×200px` 이하로 숨기거나 가리지 않는다(정책 준수를 위해 도크 유지 또는 일시정지 안내).
- **프론트엔드 디자인 토큰 불변량**: `src/{app,pages,ui,pages/game}/**/*.svelte`에서 원시 색상·크기·`font-weight` 숫자·`opacity`·`z-index`·`ms` 직접 작성 금지(`tokens.test.ts` 4.5:1 대비 통과 필수).

---

## 2. 기존 게임 모드(`plans/game-mode.md`)와의 통합 구조

기존 `game-mode.md`의 2개 템플릿(`vn`, `rpg`)을 **3개 통합 템플릿(`vn` | `live` | `rpg`)**으로 확장하되, 하부 엔진(사건 로그, 읽던 위치 `ReadingPosition`, 초안 `unsent`, 변수 가시성, 기억 엔진, 사용자 스크립트, BGM 디렉터)은 100% 공유한다.

```text
이야기 파일 (story-core: 사건, 시계, 일과, 변수, meta.bgm, meta.game)
├── 스토리 화면 (StoryView)      기존 글 중심 화면
├── 게임 화면 (GameView, view === "game", 지연 로딩)
│   ├── vn    비주얼 노벨        다인 스탠딩, 배경, CG, 백로그, 선택지
│   ├── live  라이브 스테이지    풀스크린 Live2D/GIF 교감, 터치 히트존, 5버튼 도크, 촬영 모드
│   └── rpg   스타듀밸리식 RPG   정적 장소 지도 → 2D 탐험 (NPC 대화 시 vn 또는 live 오버레이)
└── 폰 (PhonePage)               기존 일상/스토리 폰 (1:1 DM, 통화, SNS)
```

- `LocalGameState.template` 타입을 `Record<string, "vn" | "live" | "rpg">`로 확장한다(미지정 시 기본 `"vn"`, 캐릭터에 Live2D/GIF 스테이지 에셋이 설정되어 있으면 스토리 게임 설정의 `defaultTemplate: "live"`를 우선 권장).
- RPG 지도에서 NPC를 선택해 대화를 열 때 `rpgDialogueTemplate?: "vn" | "live"` 설정으로 기존 VN 대사창 또는 라이브 스테이지 교감 화면 중 원하는 방식으로 진입할 수 있다.
- **일코 모드(`disguiseMode`) 우선**: 일코 모드가 켜지면 라이브 스테이지·파티클·YouTube 도크·음악 바를 즉시 중단/숨김 처리하고 위장 스토리 화면으로 안전하게 폴백한다.

---

## 3. UI 레이아웃 및 인터랙션 명세 (참조 시안 반영)

모바일 세로 풀스크린(`100dvh`)을 기준으로 하되, 데스크톱 넓은 창에서는 중앙 포트레이트 스테이지(또는 전체 배경 + 중앙 캐릭터)와 우측 사이드바(메모리·상태창·BGM·개요)가 조화롭게 배치되도록 설계한다.

### 3.1 레이어 스택 (디자인 토큰 z-index 계층)
1. **L0 — 배경(Backdrop)**: 현재 `event.place`에 매핑된 `StoryGameMeta.backgrounds[canonicalPlace]` → 없으면 챕터 배너 → 없으면 시간대(`effectiveClockAtMs`) 기반 토큰 그라데이션.
2. **L1 — 캐릭터 스테이지(`LiveStageViewport`)**:
   - Tier 1(`AnimatedMediaStage`): GIF/WebP/APNG/PNG 크로스페이드 전환, 미세 호흡 애니메이션(CSS transform, `prefers-reduced-motion` 시 정지), TTS 발화 중 입/윤곽 미세 펄스, 정규화 좌표 `[0..1]` 기반 터치 히트존(머리 쓰다듬기 등) + 터치 시 원형 리플 표시기.
   - Tier 2(`Live2DStageFrame`): 격리된 WebGL2 프레임이 `stage` 루프백 서버에서 모델을 로드해 시선 추적·물리·히트 영역·표정/모션·립싱크 수행.
3. **L2 — 환경 파티클 레이어(선택, 기본 OFF)**: 눈·비·벚꽃·반딧불·보케를 경량 Canvas2D로 렌더링(Android 최대 파티클 수 상한 축소, 백그라운드 탭·`prefers-reduced-motion` 자동 정지, 0 LLM 호출).
4. **L3 — 플로팅 HUD & 대사창**:
   - **좌상단 필**: 이야기 시계(`HH:MM`, `effectiveClockAtMs`) + 현재 장소/날씨 변수 요약(예: `14:06 · 눈 -2℃`). 탭하면 시계·장소·일과 요약 시트 열기.
   - **우상단 클러스터**:
     - 핵심 관계/상태 필(예: `♡ 호감도 1` — `StoryGameMeta.liveStage.pinnedVarKey` 또는 첫 `show === "relation"` 변수, `visibility` 인가 필수).
     - 설정/메뉴 원형 버튼(스토리/VN/Live/RPG 전환, 백로그, 메모리, 게임 설정).
     - 보조 줄 필: **촬영 모드** 토글(모든 HUD·대사창·하단 도크 숨김, 화면 탭 또는 Android `window.sandcastleBack`으로 복귀) + **미니 BGM 상태 필**(현재 곡/큐 표시·재생/일시정지·`MusicPlayerPopover` 열기).
   - **하단 플로팅 대사창**:
     - 대사창 좌상단 모서리에 겹쳐 뜨는 화자 배지(`● 캐릭터명` + TTS 발화 표시 점).
     - 반투명 고대비 카드(최소 `4.5:1` 명도 대비 보장)에 `beats.ts`의 현재 문장(`textOffset` + `textHash`) 표시. 탭하면 다음 칸, 스와이프/재생성/음성 읽기 지원.
   - **하단 5개 원형 액션 도크** (터치 영역 ≥ 44px):
     1. **`대화`**: 하단 입력창(`Composer` + `QuickReplyBar` + 선택지) 슬라이드 업. Android 키보드 높이(`--keyboard`, `visualViewport`)와 충돌하지 않도록 대사창/도크 자동 조정.
     2. **`표정`**: Live2D `.exp3.json` 또는 GIF/PNG 표정 목록 시트. 선택 시 즉시 반영(**0 LLM 호출**).
     3. **`행동`**: Live2D `.motion3.json` 또는 GIF 제스처 클립·터치 액션 목록. 무료 미리보기(**0 LLM 호출**)와 선택적 행동 문장 보내기 분리.
     4. **`선물`**: `game-mode.md` 5.3·5.6과 연결된 소지품/선물 시트. 확정 사건 + 요청 ID 결합으로 중복 차감 방지.
     5. **`이동`**: 정적 장소 지도(RPG 연계), 화면 전환(스토리/VN/RPG), BGM 빠른 전환 시트.

### 3.2 터치 상호작용 비용 원칙 (사용자 통제)
- **무료 반응 모드 (기본값, LLM 호출 0건)**: 머리/얼굴/몸 히트 영역을 터치하면 바인딩된 모션·표정(또는 GIF 클립)과 캐릭터 설정에 등록된 짧은 로컬 반응 대사(예: `"……따뜻한 손."`)를 즉시 재생한다. 사건 DB에 불필요한 노이즈를 쌓지 않는다.
- **대화 연계 모드 (명시적 버튼/옵트인)**: 사용자가 행동 시트에서 "쓰다듬고 말 걸기" 등을 명시적으로 누를 때만 입력창에 초안을 채우거나 일반 `timeline.send`로 1회 전송한다(일반 기억·변수·스크립트 파이프라인 그대로 적용).

---

## 4. 음악 플레이어 & 스토리 BGM 유기적 연동 설계

[음악 플레이어 & 스토리 BGM](music-bgm.md)에서 구축한 `MusicService`·`StoryBgmDirector`·`story_active_bgm_v1`을 게임 모드 전체(`vn`, `live`, `rpg`)의 단일 오디오 백본으로 연결한다. (이에 따라 `plans/game-mode.md` 2.3의 "범위에서 뺀 것"에서 BGM을 제외한다.)

### 4.1 화면·템플릿 전환 간 무중단 재생
- `app.music`은 최상위 `AppShell`에 상주하므로 `story ↔ vn ↔ live ↔ rpg` 전환 시 `<audio>` 핸들이나 YouTube 세션을 파괴하지 않는다.
- 수동 오버라이드 키 `(storyId, lastSceneUid, lastSceneRev)`가 화면 종류와 무관하게 유지되어, 사용자가 직접 고른 곡이 게임 모드 진입만으로 덮어쓰이지 않는다.

### 4.2 결정론적 BGM 우선순위 확장 (`story_active_bgm_v1`)
기존 `story_active_bgm_v1`의 5단계 규칙을 하위 호환성을 100% 유지하면서 게임 메타데이터(`meta.game`)와 자연스럽게 결합한다. 게임 플러그인이 꺼져 있거나 `meta.game`에 BGM 매핑이 없으면 기존 동작과 바이트 단위로 동일하다.

| 우선순위 | 출처 | 조건 및 동작 |
|---:|---|---|
| 1 | 수동 사용자 오버라이드 | 프론트 `StoryBgmDirector`의 `(storyId, lastSceneUid, lastSceneRev)` 일치 시 유지 |
| 2 | 최신 가시 `scene` 사건의 AI `<bgm>` 태그 | `<bgm>off</bgm>` 또는 유효한 `<bgm>라벨</bgm>`이 가장 높은 서사 우선권 |
| 3 | VN/라이브 연출 큐 (`Event.meta_json.stage.cues[].bgmCue`) | 게임 플러그인 ON + 현재 보고 있는 사건/비트에 잠긴 `bgmCue` 라벨이 있을 때 |
| 4 | 활성 게임 장면(`GameScene.bgmCue`) 또는 현재 장소(`placeBgmCues[canonicalPlace]`) | 게임 플러그인 ON + `place` 이동/장면 진입 시 라벨 매칭 (장소 이동만으로 즉시 BGM 전환, 0 LLM 호출) |
| 5 | 스토리 기본 BGM (`meta.bgm.default*`) | 위 항목이 모두 없을 때 기존 기본 트랙/재생목록/폴백 사용 |

- **불변량**: `placeBgmCues`, `GameScene.bgmCue`, `StageCue.bgmCue`에는 오직 `StoryBgmConfig.cues[].label` 문자열만 저장한다. OS 절대 경로·트랙 UUID 직접 참조는 `story_bgm::names_a_path` 및 라벨 정규화 검증으로 차단해 기기 간 동기화·재연결(`localCueOverrides`) 호환성을 100% 유지한다.
- **시점 BGM 따라가기 (선택, 기본 OFF)**: `story_active_bgm_v1`에 선택 매개변수 `upto_seq: Option<i64>`를 추가해, VN/라이브 스테이지에서 과거 대사를 되돌아볼 때 그 시점의 `<bgm>`/장소 BGM을 추가 LLM 호출 0건으로 재현할 수 있다.

### 4.3 TTS 음성 립싱크 · 자동 덕킹 · 오디오 반응 · YouTube 정책 조화
- **TTS 덕킹 + 립싱크**: `createSpeech`가 대사를 읽는 동안 기존 `deps.audible()` 연결로 BGM 볼륨이 자동 덕킹되며, 동시에 음성 출력 진폭(또는 발화 상태 신호)을 `LiveStageViewport`로 전달해 Live2D `ParamMouthOpenY` 또는 GIF/PNG 발화 펄스를 구동한다.
- **로컬 음악 미세 리듬 연동 (선택, 기본 OFF)**: 로컬 오디오(`http://music.localhost`, `crossOrigin="anonymous"`)에 한해 읽기 전용 `AnalyserNode` 저역 에너지를 파티클/미세 흔들림에 선택 반영한다(`prefers-reduced-motion` 시 비활성, YouTube는 크로스오리진 격리 유지).
- **촬영 모드와 YouTube 도크**: YouTube 공식 정책(*Required Minimum Functionality*, 최소 `200×200px` 가시 영역)을 위반하지 않도록, **YouTube BGM 재생 중 촬영 모드에 진입하면** ① `200×200` YouTube 도크를 화면 모서리에 유지하거나 ② 사용자 선택으로 YouTube를 일시정지한 뒤 전체 HUD를 숨긴다(숨긴 채 백그라운드 재생 금지). 로컬 음악 재생 중에는 모든 UI를 100% 숨긴 상태에서도 끊김 없이 재생된다.

---

## 5. 에셋·데이터 모델 및 보안 격리 아키텍처

### 5.1 동기화 메타데이터 (DB 마이그레이션 0건)

#### A. 캐릭터 스테이지 메타 (`Person.meta_json.gameStage`)
`domain.rs`의 `assets`(`avatar`, `background`, `expressions`) 갱신과 충돌하지 않도록 전용 키 `gameStage`에 저장한다.

```ts
export interface PersonGameStageMeta {
  version: 1;
  /** 기본 렌더러 우선순위: local_live2d 팩이 이 기기에 없으면 media -> expressions 순으로 폴백 */
  preferredMode: "auto" | "media" | "live2d";
  /** Tier 1: 동기화 가능한 GIF/WebP/APNG/PNG 클립 (blobs 해시 참조) */
  mediaClips: StageMediaClip[];
  /** Tier 2: 로컬 Live2D 팩의 기기 독립적 식별 지문 (OS 경로 절대 금지) */
  live2dRef?: {
    packName: string;
    manifestSha256: string;
    /** 공통 기분 라벨("happy", "shy" 등) -> Live2D exp3 이름 */
    expressionMap: Record<string, string>;
    /** 행동 라벨("headpat", "wave" 등) -> Live2D motion3 그룹/인덱스 */
    motionMap: Record<string, { group: string; index: number }>;
  };
  /** 터치 히트 영역 및 무료 반응 (0 LLM 호출) */
  hitZones: StageHitZone[];
}

export interface StageMediaClip {
  id: string;
  /** "idle" | "happy" | "shy" | "headpat" 등 라벨 */
  label: string;
  kind: "expression" | "gesture" | "idle";
  blobSha256: string;
  mime: "image/gif" | "image/webp" | "image/png";
  loop: boolean;
}

export interface StageHitZone {
  id: string;
  part: "head" | "face" | "body" | "hand";
  /** 정규화 좌표 [0..1] */
  rect: { x: number; y: number; w: number; h: number };
  reactionExpression?: string;
  reactionMotion?: string;
  /** 무료 반응 시 대사창에 잠깐 띄울 로컬 문구 목록 (선택, 0 LLM 호출) */
  localLines?: string[];
}
```

- **블롭 참조 카운팅 (`game-mode.md` 7.1 & 10 #1 동시 해결)**: `mediaClips[].blobSha256` 및 `Story.meta_json.game.backgrounds`·`Event.meta_json.stage`의 모든 `blobSha256`을 블롭 정리(GC)·`.scbackup` 백업·E2EE 동기화 참조 수집기에 등록해 에셋 유실을 원천 방지한다.

#### B. 스토리 게임 메타 확장 (`Story.meta_json.game`)
기존 `StoryGameMeta`에 하위 호환 선택 필드를 추가한다.
```ts
export interface StoryGameMetaExtension {
  /** 이야기 진입 시 권장 게임 템플릿 */
  defaultTemplate?: "vn" | "live" | "rpg";
  /** RPG 지도에서 NPC와 대화할 때 열 오버레이 템플릿 */
  rpgDialogueTemplate?: "vn" | "live";
  /** 대표 장소명 -> StoryBgmConfig.cues[].label (OS 경로 금지) */
  placeBgmCues?: Record<string, string>;
  /** 라이브 스테이지 HUD/연출 설정 */
  liveStage?: {
    pinnedVarKey?: string;        // 우상단 호감도/상태 필에 표시할 변수 키
    weatherVarKey?: string;       // 좌상단 날씨/온도 표시에 연결할 변수 키
    defaultParticles?: "none" | "snow" | "rain" | "petals" | "fireflies" | "bokeh";
    aiStageCues?: boolean;        // 기본 false: 응답 내 <stage .../> 태그 허용 여부
  };
}
```
- `GameScene`에도 선택 필드 `bgmCue?: string`을, `StageCue`에도 `bgmCue?: string` 및 `motion?: string`을 추가한다.

### 5.2 기기 로컬 Live2D 팩 및 BYO 런타임 (`<app_data_dir>/stage_library.json`)
`MusicService`와 동일한 패턴으로 구현한다.
- **인스턴스 잠금 및 초기화**: `InstanceLock::acquire` 성공 후에만 로드/복구(`stage_library.json.corrupt` 백업). `src-tauri/src/data_reset.rs`에 `stage_library.json`과 `runtimes/` 등록(사용자의 원본 모델 폴더는 절대 삭제하지 않음). Android는 SAF 영구 URI 권한을 `MusicBridge`와 동일한 참조 카운트/정리 방식으로 회수한다.
- **핸들 기반 파일시스템 격리 (`sync_core::fs_confined::ExternalDir`)**:
  - Live2D 모델 폴더 등록 시 Rust가 `*.model3.json`을 파싱·검증해 실제 참조하는 상대 경로 목록(`.moc3`, `Textures/*.png`, `*.physics3.json`, `*.exp3.json`, `*.motion3.json`, `*.pose3.json`, `*.cdi3.json`)만 **정적 화이트리스트**로 고정한다(최대 파일 수 `256`, 단일 파일 `32 MiB`, 팩 합계 `128 MiB`, `..`·절대경로·symlink·reparse·ADS·`app_data_dir` 내부 차단).
- **BYO Live2D 런타임 보안 및 격리 브리지 (`stage_bridge.rs`)**:
  - 사용자가 설정에서 직접 등록한 `live2dcubismcore.min.js`는 `<app_data_dir>/runtimes/live2d/`에 복사해 SHA-256 해시·버전 헤더를 검증하고, 명시적 라이선스/로컬 실행 동의를 기기 로컬 설정(`game.allowLocalLive2dRuntime`, 기본 `false`, 원격 Device Link 직렬화 시 마스킹)에 저장한다.
  - **Windows 데스크톱**: 동의 + Live2D 모델 활성 시에만 지연 기동되는 전용 루프백 HTTP 서버(`http://127.0.0.1:<ephemeral_port>`)에서 자체 `stage_host.html` + BYO `live2dcubismcore.min.js` + 화이트리스트 모델 파일만 서빙한다.
    - 응답 헤더: `Content-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' blob: data:; connect-src 'self'; object-src 'none'; frame-ancestors tauri://localhost http://tauri.localhost https://tauri.localhost http://localhost:1420` (개발 모드만 `1420`).
    - `127.0.0.1:<ephemeral>`은 Tauri `is_local_url() == false`이므로 모든 Tauri IPC가 원천 차단된다.
    - 메인 창 ↔ 스테이지 프레임 통신은 세션별 256-bit `channelToken` + 엄격한 `event.origin === expectedStageOrigin` 검증을 거친 `postMessage` 명령(`loadPack`, `setExpression`, `playMotion`, `setLipSync`, `setGaze`, `resize`) 및 이벤트(`ready`, `hitArea`, `error`)만 허용한다.
  - **Android**: 메인 WebView에 외부/BYO JS를 로드하지 않는다. Slice G2에서 Tier 1(`AnimatedMediaStage`: GIF/WebP/APNG + 호흡/터치/파티클)이 Android에서 100% 네이티브하게 동작하며, Tier 2 Live2D의 Android 지원은 Slice G4 후속으로 `AndroidYoutubeHost.kt`와 동일한 **별도 비특권 네이티브 WebView(`AndroidStageHost.kt`, `addJavascriptInterface` 0건, `allowFileAccess = false`)** 위에서만 활성화한다.
- **Device Link 원격 경계**: 모든 `stage_pack_*` / `stage_runtime_*` / `stage_bridge_*` 커맨드는 `crates/link-core/src/registry.rs`에 `LocalOnClient blocked(...)`로 등록한다. Browser Mode B에서는 HTTP RPC 0건으로 Tier 1(`AnimatedMediaStage`, 동기화된 GIF/WebP/PNG 표정)으로 자동 폴백한다.

---

## 6. AI 연출 태그(`<stage>`) 및 기억/가시성 경계

- **기본 OFF, 추가 LLM 호출 0건**:
  - `meta.game.liveStage.aiStageCues == false`(기본값)일 때는 프롬프트 바이트 변화가 0이며, 기존 `speech` 화자·기분 값만으로도 GIF/Live2D 표정이 자동 전환된다.
  - `aiStageCues == true`일 때만 해당 캐릭터의 허용 표정·모션 라벨 목록과 날씨 열거형을 프롬프트 동적 영역(Zone 2)에 추가하고, AI가 일반 응답 안에서 `<stage expr="shy" motion="blush" weather="snow" />`를 출력할 수 있게 한다.
- **숨김 태그 파이프라인 통일 (`crates/tavern` & 전 확정 경로)**:
  - `crates/tavern`의 `HIDDEN_TAGS`와 `strip_hidden_tags()`에 `"stage"`를 등록해 본문 표시·알림·검색·`memory-core` 추출·원문 회상에서 `<stage .../>`가 완전히 제거되도록 보장한다.
  - `<bgm>`과 동일하게 `generation.rs`·`generation_held.rs`·`generation_keep.rs`·`frontier.rs` 전 확정 경로에서 `<stage>`/`<bgm>`만 있고 가시 본문이 비어 있는 응답은 거부한다.
- **기억 엔진 비무효화 및 변수 비밀 보호**:
  - 표정·모션·배경·파티클·`StageCue` 편집은 `memory-core`를 절대 무효화하지 않는다(`game-mode.md` 6.1).
  - 좌상단 날씨 필·우상단 호감도 필은 `variables::replay_for_viewers`와 `GameVariable.visibility`(`public | witnesses | private | system`)를 통과한 값만 표시한다.

---

## 7. 기존 게임 모드와 함께 진행하는 통합 구현 슬라이스

`crates/script-core`(사용자 스크립트 코어)와 `music-bgm`(음악/BGM)이 이미 구현·검증 완료되었으므로, 아래 6개 수직 슬라이스로 **기존 게임 모드(VN · RPG) + 라이브 스테이지(GIF · Live2D) + 음악 연동**을 한 흐름으로 구축한다.

| 슬라이스 | 핵심 범위 | 선행 의존 | 핵심 검증 |
|---|---|---|---|
| **Slice G0** | **공통 백엔드 계약 & BGM/에셋 토대**: `place` 전 경로 보존, `story_routines_at_v1` 읽기 IPC, `story_active_bgm_v1` `upto_seq` + `placeBgmCues`/`GameScene.bgmCue` 확장, `tavern` `<stage>` 숨김 태그·전 확정 경로 가시 본문 가드, `gameStage`/`backgrounds`/`stage` 블롭 참조 카운팅, `tavern_io` `chat_metadata`/`extra` passthrough | 없음 | `cargo test --workspace`, `clippy`, `export-bindings` 0-diff, `link-core` 원격 정책 테스트 |
| **Slice G1** | **게임 셸 · 3템플릿 전환 · VN 1차**: 기본 OFF 게임 플러그인 스위치, 지연 로딩 `src/pages/game/`, Story TopBar 전환(`view: "story" \| "game"`), `LocalGameState` (`vn \| live \| rpg`), `vnParser`·`beats`(`textOffset`+`textHash`)·`VnStage`·`VnDialogueBox`·`VnBacklog`·`VnComposer`, `app.music` 무중단 연동 | G0 | 화면/템플릿 전환 시 0 LLM 호출·초안/읽던 위치/BGM 유지, `pnpm check`, `tokens.test.ts` |
| **Slice G2** | **라이브 스테이지 Tier 1 (GIF · WebP · APNG 교감 모드)**: 참조 시안 UI(상단 시계/날씨·호감도·촬영 모드·BGM 필, 하단 플로팅 대사창, 5개 원형 액션 도크), `AnimatedMediaStage`(GIF/WebP/APNG/PNG 크로스페이드·호흡·TTS 립싱크·히트존 무료 터치 반응·파티클), 캐릭터 스테이지 편집기, YouTube 도크×촬영 모드 정책 조화 | G1 | `musicUi`/라이브 스테이지 UI 테스트, `tokens.test.ts` 4.5:1 대비, `pnpm check:layout`, Android `visualViewport`·뒤로가기 |
| **Slice G3** | **변수 공개 범위(P1) · 선물 · RPG 정적 지도**: `StoryGameMeta` v1, 변수 `visibility` 강제(비밀 비노출), 소지품·중복 차감 방지 선물, `StaticMapView`(일과 기반 NPC 배치, 장소 이동 시 `placeBgmCues` 자동 전환, NPC 대화 VN/Live 진입), SillyTavern JSONL 왕복 | G1, G2 | 민지 DM 비밀 비노출 시나리오, 선물 재시도/스와이프 비중복, SillyTavern 왕복 테스트 |
| **Slice G4** | **라이브 스테이지 Tier 2 (로컬 Live2D 팩 & 격리 브리지)**: `StagePackService`(`stage_library.json`, `fs_confined::ExternalDir`, `model3.json` 화이트리스트), BYO Cubism Core 등록·동의, Windows 루프백 격리 프레임(`is_local_url() == false`, 오프라인 CSP, `channelToken`), 시선·히트존·표정·모션·립싱크 (후속 Android `AndroidStageHost.kt`) | G2 | 루프백 OOPIF IPC 차단 테스트, 경로 탈출/심링크 차단 테스트, 동의 철회 즉시 종료, AGPL-3.0 저장소 무번들 검증 |
| **Slice G5** | **장면·엔딩·진단 & VN/라이브 연출 변환**: `GameScene`(`bgmCue` 포함), `GameEnding` 결정론적 판정, 진단 도구, `StageDirection` 변환·잠금(`memory-core` 비무효화 유지) | G3 | 챕터 변환 후 기억 ID/추출 위치 불변, 호출 0건 재열람, 엔딩 조건 단위 테스트 |

---

## 8. 아스트라 교차검증 핵심 확인 항목 (01:00 이후 감사 대상)

1. **보안·격리 경계**: `stage_bridge.rs` 루프백 서버의 CSP·`channelToken`·`is_local_url() == false` 격리, `model3.json` 화이트리스트 검증, `fs_confined::ExternalDir` TOCTOU 차단, Device Link `LocalOnClient` 차단 및 `allowLocalLive2dRuntime` 원격 마스킹.
2. **음악/BGM 연동 일관성**: `story_active_bgm_v1`의 5단계 우선순위 확장과 `upto_seq` 추가 시 기존 페이징·스와이프·재생성·페르소나 가시성 불변량(`visibilityEpoch`, `restoreGeneration`) 훼손 여부.
3. **기억·변수 가시성 경계**: `<stage>` 숨김 태그의 전 확정 경로 및 `memory-core` 추출 정제 통일, `GameVariable.visibility`가 라이브 스테이지 HUD/프롬프트/DM 어디에서도 누출되지 않는지 검증.
4. **블롭 GC·동기화·백업 참조 카운팅**: `Person.meta_json.gameStage`, `Story.meta_json.game.backgrounds`, `Event.meta_json.stage`의 모든 `blobSha256`이 정리·백업·동기화에서 누락 없이 집계되는지 확인.
5. **현재 음악 플레이어 구현(Slice 0~3 + UI 개편 `c78d65a4`) 동시 감사**: 새로 개편된 입력창 상단 `MusicMiniPlayer`·`Popover`·`YouTubeDock`(`200×200`)·`StoryView`/`AppShell` 배치 및 기존 Slice 1~3 구현에 잠재 P0/P1 회귀가 없는지 교차점검.
