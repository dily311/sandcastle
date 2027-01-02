# 음악 플레이어 & 스토리 BGM 자동재생 구현 기획안

- **작성일**: 2026-12-29 (아스트라 1·2·3차 교차검증 전수 반영)
- **대상**: Sandcastle v3 (Windows 데스크톱 · Android 앱 · Device Link 원격 모드 대응)
- **관련 문서**: [백엔드 명세](v3-backend-spec.md), [기기 연결](device-link.md), [사용자 스크립트](user-scripts.md)
- **상태**: Slice 0~3 구현, 호스트 자동 검증, Windows WebView2 및 Android arm64(Galaxy A34 SM-A346N) 실기기 검증 완료 (Android OS 대화상자 기반 SAF 파일 선택은 수동 터치 항목)

---

## 2027-01-01 변경: 이야기 BGM과 개인 음악 분리

- 개인 음악은 기존 외부 파일·폴더 참조를 유지하고, 스토리 BGM 보관함에서 선택한 오디오는 앱의 기기 로컬 `bgm_audio` 디렉터리에 콘텐츠 해시 이름으로 복사한다. 원본 파일은 수정하지 않는다. 복사본 및 로컬 카탈로그는 앱의 동기화·백업 범위에 추가하지 않는다.
- 카탈로그 목적은 `music`, `bgm`, `both`이다. 예전 항목은 `music`으로 읽고 이야기에서 명시적으로 참조하는 항목을 BGM에도 사용하도록 표시한다. 기존 ID·플레이리스트·연결 정보는 유지한다. 새 복사본은 다른 기기에서 자동으로 개인 파일 이름에 연결하지 않고 명시적인 다시 연결이 필요하다.
- 개인 큐와 BGM 의도는 분리하되 물리 재생 엔진은 하나로 유지한다. 개인 음악이 재생 중 또는 일시정지 상태이면 장면이 바뀌어도 우선하며, 개인 목록이 끝나거나 정지하면 현재 이야기 BGM을 다시 해석해 시작한다. 끝난 개인 목록은 그대로 남긴다. BGM 미리듣기는 개인 최근 재생에 포함하지 않는다.
- Windows의 기존 파일 피커와 Android의 크기가 알려진 SAF 파일 선택을 이용한다. 한 파일은 최대 32 MiB, 한 번에 최대 8개·64 MiB이다. 멀티미디어 형식은 기존 지원 확장자와 헤더를 검사하며 실제 재생 가능 여부는 기기 코덱에 따른다. Android에서 크기를 알 수 없는 공급자 문서는 안전하게 거절한다.
- 이하 2026-12-29의 원안은 개인 음악의 외부 참조 및 기존 BGM 계약 설명으로 보존한다. 새 BGM 복사본에 대해 무복사 원칙은 적용되지 않는다.

---

## 1. 목적과 사용자 시나리오

Sandcastle v3에 **전역 음악 플레이어**와 **스토리 BGM 자동재생·장면 전환** 기능을 추가한다.

1. **로컬 폴더/파일 직접 참조(무업로드) 재생**: 사용자가 기기의 음악 폴더나 개별 오디오 파일을 등록하면, 앱 데이터 디렉터리로 파일을 복사·업로드하지 않고 원본 위치에서 직접 HTTP Range 스트리밍·탐색한다.
2. **유튜브 링크 재생**: 사용자가 이 기기에서 명시적으로 `music.allow_youtube_embed`에 동의한 경우 유튜브 영상 링크(`https://www.youtube.com/watch?v=...`, `https://youtu.be/...`, `https://www.youtube.com/shorts/...`, `https://music.youtube.com/watch?v=...`) 및 시작 시각을 등록·재생한다.
3. **스토리 기본 BGM + AI 장면별 자동 전환**:
   - 이야기마다 **기본 BGM(단일 트랙 또는 재생목록)**, **AI 자동 전환 켜기/끄기**, **장면별 BGM 큐 목록**(라벨 + 분위기 설명 + 트랙 연결)을 설정한다.
   - 이야기에 진입하면 백엔드(`story_active_bgm_v1`)가 현재 분기의 가시성 검증된 `scene` 전체에서 활성 규칙에 따라 결정론적으로 BGM을 해석한다.
   - 대화가 진행되며 분위기가 바뀔 때 AI가 별도의 BGM 전용 모델 호출 없이 응답의 숨은 태그(`<bgm>라벨</bgm>`, `<bgm>off</bgm>`)로 곡을 전환한다. 스와이프·재생성·편집·삭제·분기·페르소나 전환 시에도 페이지네이션과 무관하게 정확한 곡으로 동기화된다.

### 핵심 설계 원칙 (Non-Goals & 불변량)

- **로컬 오디오 무업로드 원칙**: 로컬 음악 파일은 `sync_blobs`나 `<app_data_dir>`로 복사·업로드하지 않는다. 기기 로컬의 `<app_data_dir>/music_library.json`에만 등록 폴더/파일 메타데이터, 재생목록, 유튜브 링크, 기기별 재연결 매핑을 직렬화·원자적으로 저장한다.
- **SQLite 스키마 무변경 (Zero Migration)**: 기기 의존적인 OS 경로를 동기화 DB(`story.db`)에 넣지 않는다. 스토리별 BGM 설정은 기존 동기화·백업·분기에 포함되는 `story.meta_json.bgm`에 엄격한 스키마 검증을 거쳐 저장하며, 로컬 OS 절대 경로 문자열은 `story.meta_json`에 절대 기록하지 않는다.
- **YouTube 네이티브 권한 격리**:
  - Tauri 2.13.1은 등록된 커스텀 프로토콜(`*.localhost`)을 `is_local_url() == true`로 분류하므로 **YouTube 브리지에 Tauri 커스텀 프로토콜을 절대 사용하지 않는다.**
  - **Windows 데스크톱**: 기기 로컬 동의(`music.allow_youtube_embed == true`) 시에만 지연 기동되는 전용 루프백 HTTP 서버(`http://127.0.0.1:<ephemeral_port>`)에서 브리지를 서빙한다. `127.0.0.1:<ephemeral>`은 Tauri 커스텀 프로토콜·`devUrl`·`capabilities/default.json` `remote.urls` 어디에도 해당하지 않아 `is_local_url() == false`로 모든 IPC가 거부된다.
  - **Android**:
    1. 기존 `MainActivity.kt`의 앱 자체 `addJavascriptInterface` 3종(`SandcastleNotify`, `SandcastleBars`, `SandcastleFiles`)을 `WebViewCompat.addWebMessageListener`(`allowedOriginRules` = 메인 앱 오리진만, 개발 오리진은 `BuildConfig.DEBUG` 한정 + `isMainFrame == true` 강제 + `WebViewFeature.WEB_MESSAGE_LISTENER` 지원 검사)로 이전해 앱 자체 네이티브 브리지의 iframe 노출을 제거한다. (참고: Wry 자체 `Ipc.kt`의 `addJavascriptInterface` 폴백이 남아 있으므로, 메인 WebView 자체에는 외부 YouTube 스크립트를 절대 로드하지 않는다.)
    2. Android YouTube 재생은 메인 Tauri WebView 바깥의 **별도 비특권 네이티브 Android `WebView`(`AndroidYoutubeHost.kt`)**에서만 실행한다(Tauri IPC 0건, `addJavascriptInterface` 0건, `allowFileAccess = false`, `allowContentAccess = false`).
- **기기별 명시적 YouTube 동의 게이트 (원격/전송 분리)**:
  - YouTube 임베드·루프백 서버 기동·iframe/네이티브 WebView 생성·IFrame API/썸네일 로드는 오직 **전송·동기화·Mode B 호스트 상속 대상이 아닌 기기 로컬 `music.allow_youtube_embed`(기본 `false`)**만으로 승인한다(`external_media`와 분리).
  - **호스트 원격 직렬화 전 제거 (P0-R2-02)**: `src-tauri/src/device_link/rpc.rs::execute`에서 `app_settings_get_v1` 및 `app_settings_set_v1` 응답을 원격 피어에게 직렬화하기 **전에** 호스트의 `music.allow_youtube_embed`를 `false`로 마스킹(제거)해 동의 상태가 와이어 상으로도 절대 전송되지 않게 한다.
  - 프론트엔드뿐 아니라 Rust 브리지/제어 커맨드(`music_yt_bridge_url_v1`, `music_yt_open_v1`, `music_yt_control_v1`)에서도 매 호출 시 `allow_youtube_embed == true`를 강제 재검증하며, 동의 철회 즉시 Windows 루프백 서버·iframe·Android 네이티브 WebView를 종료한다.
- **핸들 기반 파일시스템 격리 (TOCTOU 차단)**: `crates/sync-core/src/fs_confined`에 공개 읽기 전용 헬퍼(`ExternalDir::open_existing_dir`, `child_existing`, `open_file_read`, `list_entries`)를 추가해 디렉터리 생성 없이(`create = false`) 구성요소별 검증(reparse point·junction·symlink·ADS·상위 경로·`app_data_dir` 보호) 후 **검증한 동일 `File` 핸들**에서 Range 바이트를 읽는다.
- **Device Link 원격 경계 유지**: 모든 로컬 음악 보관함·피커·스트림 토큰·YouTube 브리지/제어·외부 열기 커맨드는 `crates/link-core/src/registry.rs`에 `LocalOnClient blocked(...)`로 등록해 호스트 원격 실행을 영구 차단한다. App Mode B에서는 클라이언트 기기 로컬 실행, Browser Mode B에서는 `remoteTransport.ts`에서 `ensureCsrf()` 이전 분기로 **HTTP RPC 0건** 처리하고 검증된 YouTube 외부 링크만 제공한다.
- **BGM 전용 추가 LLM 호출 0건**: AI 장면 전환은 기존 `UtilityPromptsV1` 패턴을 재사용한다. (단, 자동 전환이 켜지고 큐가 등록된 이야기에 한해 큐 목록만큼 시스템 입력 토큰이 소폭 추가되며, 꺼져 있거나 큐가 비어 있으면 프롬프트 바이트 변화는 0이다.)
- **프론트엔드 품질 불변량**: `src/{app,pages,ui}/**/*.svelte` 전체에서 원시 색상·크기·`font-weight` 숫자·`opacity`·`z-index`·`ms` 사용 금지(디자인 토큰만 사용), `pnpm check`, `pnpm test:run`, `src/styles/tokens.test.ts`, `pnpm check:layout` 통과를 유지한다.

### Non-Goals (이번 범위 제외)
- `yt-dlp` 등 비공식 유튜브 오디오 추출·다운로드 도구 내장
- 로컬 오디오 파일을 `sync_blobs`나 `.scbackup`에 복사·동기화하기
- 원격 브라우저(Mode B Browser)에서 호스트 PC 로컬 파일 스트리밍 또는 브라우저 내 YouTube 임베드 브리지(`src-tauri/src/device_link/web.rs` 무수정)
- Android 백그라운드 Foreground Service 미디어 세션/잠금화면 제어
- 백그라운드 자동 유튜브 oEmbed 크롤링

---

## 2. 전체 아키텍처

```text
┌─────────────────────────────────────────────────────────────────────────────┐
│ Frontend (Svelte 5 — AppShell 최상위 상주, 페이지 이동 시 로컬 재생 유지)     │
│                                                                             │
│  [MusicPlayerController (app.music)]                                        │
│   ├─ Engine A: LocalAudioEngine (<audio crossOrigin="anonymous"> + rAF 페이드)│
│   │     └─ src = http://music.localhost/t/{ephemeralToken} (RFC9110 206)    │
│   ├─ Engine B: YouTubePlayerEngine (기기 로컬 allow_youtube_embed 필수)      │
│   │     ├─ Windows: <iframe> → http://127.0.0.1:<port>/p/{sessionTok}#...   │
│   │     ├─ Android: IPC `music_yt_{open,control,close}_v1` + `music://yt-state`│
│   │     └─ Browser Mode B: 임베드 비활성, 검증된 외부 YouTube 링크만 표시     │
│   ├─ StoryBgmDirector                                                       │
│   │     ├─ Rust `story_active_bgm_v1` 기반 결정론적 해석 (페이지네이션 독립)  │
│   │     ├─ `(storyId, visibilityEpoch, restoreGeneration, personaEpoch)` 검증│
│   │     ├─ 수동 오버라이드 키: `(storyId, lastSceneUid, lastSceneRev)`       │
│   │     ├─ 전환 요청당 1회 ++switchGen + 소유 오디오만 정리 + TTS audible 덕킹│
│   └─ UI                                                                     │
│         ├─ TopBar/AppShell 음악 버튼 (`[data-music-control]` pointer 예외)   │
│         ├─ AppShell 고정 YouTube 도크 (>= 200x200px, 가시성 보장)            │
│         ├─ LibraryPage > 음악 전용 분기 (`icons.music`, ItemList와 분리)     │
│         ├─ RightSidebar > 음악(BGM) 탭 (11탭 모바일 폭 대응, 기기별 재연결)  │
│         └─ 설정 > 일반/대화 섹션 (전역 설정 + UtilityPromptsV1.bgm)          │
└──────────────────────────────────▲──────────────────────────────────────────┘
                                   │ Tauri IPC (registry.rs + export-bindings)
┌──────────────────────────────────▼──────────────────────────────────────────┐
│ Backend (Rust — src-tauri + crates/tavern + crates/link-core + sync-core)   │
│                                                                             │
│  [MusicService (AppState.music — InstanceLock 획득 후 지연 로드/복구)]       │
│   ├─ 직렬화 원자적 저장: <app_data_dir>/music_library.json (sync_all+rename) │
│   ├─ data_reset.rs 등록 + SAF 영구 권한 참조카운트 회수 (원본 파일 무삭제)   │
│   ├─ Folder Scanner (depth<=4, dirs<=500, files<=2000, symlink skip, 취소)  │
│   ├─ Platform Picker                                                        │
│   │     ├─ Windows: 전용 STA std::thread + Win32 IFileOpenDialog            │
│   │     ├─ Android: SAF ACTION_OPEN_DOCUMENT[_TREE] + DocumentsContract JNI │
│   │     └─ Desktop 직접 경로 입력 (Android UI에서는 비활성)                  │
│   ├─ Async URI Scheme `music:` (세마포어<=4, I/O 10s 타임아웃, fs_confined) │
│   │     └─ 슬라이딩 TTL Capability Token + 플랫폼별 오리진 검증 + RFC9110   │
│   └─ Lazy Loopback HTTP Server (Windows 전용, Draining 차단 + 제한시간 종료) │
│                                                                             │
│  [Story BGM & Prompt Pipeline]                                              │
│   ├─ crates/tavern: HIDDEN_TAGS에 "bgm", excerpt.rs 전용 완료 태그 분기     │
│   ├─ story_active_bgm_v1 (Chat, Root fence): 5단계 엄격 우선순위 역순 스캔   │
│   ├─ prompt.rs / generation.rs / generation_keep.rs: Option<String> 지문     │
│   └─ app_settings.rs: MusicSettingsV1 (open/update 클램핑) + SWITCHED(18)    │
└─────────────────────────────────────────────────────────────────────────────┘
```

---

## 3. 데이터 모델 & 영속성

### 3.1 기기 로컬 음악 보관함 (`<app_data_dir>/music_library.json`)
- **인스턴스 잠금 순서 및 손상 복구 (P1-R2-10)**:
  - `MusicService`는 생성 직후(`AppState` 초기화 시점) 디스크에 쓰기 작업을 수행하지 않는다. `InstanceLock::acquire`가 성공해 이 프로세스가 데이터 디렉터리의 단독 소유권을 확보한 뒤(`open_headless` 및 GUI `setup` 비동기 초기화 완료 시점, 테스트 헬퍼 포함)에만 `music_library.json`을 로드·검증하고, JSON이 손상된 경우에만 `music_library.json.corrupt`로 백업 후 빈 보관함으로 복구한다.
  - 쓰기는 내부 `Mutex`로 직렬화하며 `music_library.json.tmp` 작성 → `file.sync_all()` → 원자적 `rename`으로 교체한다(전체 JSON 상한 10 MiB).
- **초기화 및 Android SAF 권한 회수 (`src-tauri/src/data_reset.rs`, P1-R2-10)**:
  - `data_reset.rs` 기본 삭제 대상에 `"music_library.json"` 등록(`.tmp` 자동 포함, `.corrupt`도 정리 목록 추가). 사용자의 원본 음악 파일은 절대 삭제하지 않는다.
  - Android에서 초기화가 요청되거나(`data_reset::request`) 손상된 `music_library.json`이 빈 목록으로 복구될 때, 파일 내용에만 의존하지 않고 Android OS의 권위 목록인 `contentResolver.persistedUriPermissions`를 직접 조회(`MusicBridge.reconcilePersistedSafUris(keepUris)` / 초기화 시 `releaseAllPersistedSafUris()`)해 현재 보관함에 없는 모든 잔여 SAF 영구 권한을 확실히 회수한다.
  - 폴더/트랙 삭제 및 등록 실패 시에도 참조 카운트(다른 트랙/폴더의 동일 URI 참조 여부) 확인 후 마지막 참조가 제거될 때 `releasePersistableUriPermission`을 호출한다.

```rust
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicLibraryV1 {
    pub version: u32, // 1
    pub folders: Vec<MusicFolderV1>,
    pub tracks: Vec<MusicTrackV1>,
    pub playlists: Vec<MusicPlaylistV1>,
    /// 기기별 스토리 기본곡 재연결 매핑 (storyDatabaseId 스코프 포함, P1-R3-02):
    /// Key: "{story_database_id}\u{001f}{story_id}" -> track_id
    #[serde(default)]
    pub local_default_overrides: BTreeMap<String, String>,
    /// 기기별 스토리 큐 재연결 매핑 (storyDatabaseId 스코프 포함, P1-R3-02):
    /// Key: "{story_database_id}\u{001f}{story_id}\u{001f}{normalized_cue_label}" -> track_id
    #[serde(default)]
    pub local_cue_overrides: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicFolderV1 {
    pub id: String,              // UUIDv4
    pub name: String,
    pub kind: MusicFolderKindV1, // DesktopPath | AndroidSafTree
    pub path_or_uri: String,     // 데스크톱 canonical 경로 또는 Android SAF tree URI
    pub recursive: bool,
    pub added_at_ms: String,
    pub last_scanned_at_ms: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicFolderKindV1 {
    DesktopPath,
    AndroidSafTree,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum MusicSourceV1 {
    LocalFile {
        parent_dir: String,
        file_name: String,
    },
    LocalFolderFile {
        folder_id: String,
        rel_segments: Vec<String>, // 폴더 루트로부터 파일 부모까지의 디렉터리 세그먼트
        file_name: String,         // leaf 파일명 (고유 키 = (folder_id, rel_segments, file_name))
    },
    AndroidSafFile {
        document_uri: String,
        file_name: String,
    },
    AndroidSafFolderFile {
        folder_id: String,
        tree_uri: String,
        document_id: String,       // 고유 키 = (folder_id, document_id)
        document_uri: String,
        file_name: String,
    },
    Youtube {
        video_id: String,          // ^[A-Za-z0-9_-]{11}$
        start_seconds: Option<u32>,
        original_url: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicTrackV1 {
    pub id: String,              // UUIDv4
    pub title: String,           // 1..=120자
    pub artist: String,          // 0..=120자
    pub tags: Vec<String>,       // 최대 16개, 각 1..=32자
    pub source: MusicSourceV1,
    pub available: bool,
    pub added_at_ms: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MusicPlaylistV1 {
    pub id: String,              // UUIDv4
    pub name: String,            // 1..=120자
    pub track_ids: Vec<String>,  // 최대 500개
    pub created_at_ms: String,
    pub updated_at_ms: String,
}
```

#### 폴더 스캔 상한 및 `track.id` 안정성 (P1-R2-09)
- **상한**: 최대 깊이 4, 방문 디렉터리 최대 500개, 폴더당 파일 최대 2,000개, 전체 트랙 최대 10,000개, 직렬화 스캔 락 + `AtomicBool` 취소 지원.
- **고유 매칭 키**:
  - 데스크톱: **`(folder_id, rel_segments, file_name)`** (Windows는 대소문자 비구분 정규화 키로 중복 비교).
  - Android SAF: **`(folder_id, document_id)`**.
  - 기존 트랙과 키가 일치하면 `track.id`, `title`, `artist`, `tags`를 보존한다. 일시 누락 파일은 `available = false`로 표시하며 명시 삭제/정리 시에만 제거한다.

### 3.2 스토리 BGM 설정 (`story.meta_json.bgm`) — 병합 검증 & 레거시 보호 (P1-R2-06)
- `story_create_v1`에서 `meta_json`에 `bgm`이 포함되거나, `story_update_v1`의 입력(전체 `meta_json` 또는 `meta_patch`)이 **`bgm` 키를 실제로 변경·추가하는 경우에만** 병합 결과의 `bgm` 객체를 `validate_story_bgm()`으로 엄격 검증하고 실패 시 `VALIDATION_ERROR`를 반환한다.
- 기존 이야기에 동기화·레거시로 비정상 `bgm`이 들어 있더라도, `bgm`을 건드리지 않는 무관한 메타데이터 수정(`title`, `memo`, `look`, `chapters` 등)은 절대 차단하지 않는다.
- 읽기 경로(`story_active_bgm_v1`, `prompt.rs`)에서 비정상 `bgm`이 발견되면 크래시 대신 `Disabled`로 안전 폴백하고 진단 로그를 남긴다.
- **검증 규칙 (`deny_unknown_fields`)**:
  - `bgm` 직렬화 바이트 상한: **16 KiB**.
  - `defaultTrackId`, `defaultPlaylistId`: 각각 `None` 또는 유효한 UUIDv4. 둘 다 `Some`이면 거부(상호 배타적).
  - `cues.len() <= 32`.
  - `cue.label`: `normalize_bgm_label()` 통과, 1..=48자(Unicode scalar), `<` `>` `/` `\` `:` 제어문자·개행 금지, `.`/`..` 금지, 예약어(`off`, `none`, `stop`) 금지, 스토리 내 정규화 중복 금지.
  - `cue.mood`: 0..=160자, 제어문자·개행 금지, OS 절대 경로/드라이브 경로 패턴(`C:\`, `\\server\`, `file://`, `content://`) 금지.
  - `cue.trackId`: `None` 또는 유효한 UUIDv4.
  - `fallback` (`defaultFallback` 및 `cue.fallback`):
    - `{ kind: "youtube", videoId, startSeconds?, title }`: `videoId` 11자 엄격 정규식, `startSeconds <= 86400`, `title` 1..=120자(제어문자 및 OS 경로 패턴 `C:\`, `\\server\`, `/Users/`, `/home/`, `/storage/`, `file://`, `content://` 금지).
    - `{ kind: "local", fileName, title }`: `fileName` leaf 단일 파일명 1..=160자(`/`, `\`, `:`, `\0` 금지, `.`/`..` 금지, 끝 공백/마침표 금지), `title` 1..=120자(YouTube와 동일한 제어문자 및 OS 경로 패턴 금지, P1-R2-06).

### 3.3 전역 음악 설정 (`app_settings.json`) & 원격 영속성 (P0-R2-02, P1-R2-07)

```rust
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MusicLeaveStoryV1 {
    #[default]
    Pause,
    Keep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct MusicSettingsV1 {
    pub autoplay_in_story: bool,       // 기본: true (로컬 BGM 자동재생)
    pub allow_youtube_embed: bool,     // 기본: false (기기 로컬 전용 동의 — 전송/동기화 제외)
    pub volume: u8,                    // 0..=100, 기본: 60
    pub muted: bool,                   // 기본: false
    pub fade_ms: u16,                  // 0..=3000, 기본: 800
    pub duck_percent: u8,              // 0..=100, 기본: 20
    pub on_leave_story: MusicLeaveStoryV1, // 기본: Pause
}
```

- `MusicSettingsV1::normalize()` (`volume.min(100)`, `fade_ms.min(3000)`, `duck_percent.min(100)`)를 `AppSettingsService::open()`과 `update()` **양쪽 모두**에서 적용한다(P2-2).
- **Device Link Mode A 전송 및 Mode B 응답 차단 (P0-R2-02)**:
  - `device_link/transfer/`가 설정을 복사할 때 `music.allow_youtube_embed`는 수신 측에서 무조건 `false`로 리셋(또는 수신 측 기존 값 유지)한다.
  - `src-tauri/src/device_link/rpc.rs::execute`에서 `app_settings_get_v1` 및 `app_settings_set_v1` 응답 직렬화 전에 호스트의 `music.allow_youtube_embed`를 `false`로 마스킹해 원격 피어에게 호스트 동의 상태가 전송되지 않게 한다.
- **원격 Mode B 설정 저장 및 재연결 복원 (P1-R2-07)**:
  - `src/app/state.svelte.ts`:
    1. `REMOTE_LOCAL_UI_KEYS`와 `change()` 파라미터 타입에 `"music"`을 추가한다.
    2. 원격 모드(`transport.remote`)에서 `change({ music })`가 호출되면 메모리만 바꾸고 조기 반환하지 않고, **반환 전에 `await commands.musicSettingsSetV1(nextMusic)`를 실행**한다(App Mode B → 클라이언트 기기 `app_settings.json` 저장, Browser Mode B → `localStorage[namespacedKey("sandcastle.musicSettings")]` 저장). 저장 실패 시 `settings.music`을 이전 값으로 **롤백**하고 오류를 표시한다.
    3. 최초 `load()` 및 재연결 콜백(`state.svelte.ts:208-213`) 모두에서 `commands.musicSettingsGetV1()`를 호출해 클라이언트 로컬 `music` 설정(특히 `allowYoutubeEmbed`, `volume`, `muted`)을 호스트 설정 위에 덮어씌워 복원한다.
  - **원격 프롬프트 편집 UI 차단**: `src/pages/settings/ChatSection.svelte` / `PromptField.svelte`에서 `Boolean(app.transport.remote)` (`state.svelte.ts:361-366`)일 때 `utilityPrompts` 입력·초기화 컨트롤을 `disabled` 처리해 호스트 `app_settings_set_v1` 거부와 UI 상태를 일치시킨다.

---

## 4. 보안·프로토콜·플랫폼 상세 설계

### 4.1 CSP 변경 (`src-tauri/tauri.conf.json`)
`script-src 'self'`, `connect-src`, `default-src`는 변경하지 않는다.
- `media-src`: `'self' data: blob: music: http://music.localhost`
- `frame-src`: `'self' htmlview: http://htmlview.localhost http://127.0.0.1:*`

### 4.2 핸들 기반 파일 접근 (`crates/sync-core/src/fs_confined.rs`, P1-R2-01)
기존 내부 `Dir` (`windows.rs` / `unix.rs`)의 비추적 구현(`child(name, false)`, `file(name)`, `list(max)`)을 감싸는 `Directory` 메서드와 공개 읽기 전용 `ExternalDir` 래퍼를 `crates/sync-core/src/fs_confined.rs` 내부에 추가한다.

- 내부 `Directory` 추가 메서드 (`fs_confined.rs` 내부에서 `self.0` = `Dir` 직접 호출):
  - `child_existing(&self, name: &str) -> Result<Self>`: `leaf(name)?` 검증 후 **`self.0.child(name, false)`** 호출(누락 디렉터리 생성 금지).
  - `open_file_read(&self, name: &str) -> Result<File>`: `leaf(name)?` 검증 후 `self.0.file(name)`(Windows reparse point 차단 / Unix `O_NOFOLLOW`) 호출 + 열린 `File` 핸들의 `metadata().is_file()` 검증.
  - `list_entries(&self, max: usize) -> Result<Vec<ConfinedEntry>>`: `self.0.list(max)` 결과를 각 항목마다 비추적 확인해 `{ name, is_dir }`로 분류(심볼릭 링크·reparse point·junction은 스캔 단계에서도 즉시 제외).
- 공개 래퍼 `pub struct ExternalDir(Directory);`:
  - `pub fn open_existing_dir(data_dir: &Path, path: &Path, reject_data_dir_ancestor: bool) -> Result<(ExternalDir, PathBuf)>`: 기존 디렉터리 핸들만 오픈, `canonical` 경로가 `app_data_dir` 내부이면 `SYNC_UNSAFE_PATH` 거부, `reject_data_dir_ancestor == true`이면 `app_data_dir`의 상위 디렉터리도 거부.
  - `pub fn child_existing(&self, name: &str) -> Result<ExternalDir>` → `self.0.child_existing(name).map(Self)`
  - `pub fn open_file_read(&self, name: &str) -> Result<File>` → `self.0.open_file_read(name)`
  - `pub fn list_entries(&self, max: usize) -> Result<Vec<ConfinedEntry>>` → `self.0.list_entries(max)`
- `LocalFile` 개별 파일 등록 시 `parent_dir`에 대해 `open_existing_dir(data_dir, parent, false)`를 통과시키고, 최종 파일 경로(`canonical_parent.join(file_name)`)가 `app_data_dir` 내부에 있지 않음을 추가 검증한다.
- **폴더 스캔(`list_entries`)과 `music:` 프로토콜 서빙(`open_file_read`) 모두 이 동일한 핸들 기반 `ExternalDir` API만 사용하며, `music:` 서빙은 열린 동일 `File` 핸들에서 `Seek` + `Read`를 수행한다.**

### 4.3 로컬 오디오 스트리밍 프로토콜 (`music:` / `http://music.localhost`, P1-R2-02, P1-R2-03)
`src-tauri/src/music_protocol.rs`에 구현하고 `register_asynchronous_uri_scheme_protocol("music", ...)`로 등록한다.
- **동시성·타임아웃**: 동시 파일/SAF 읽기 세마포어 최대 4개, 개별 읽기 작업 **10초 타임아웃**(`tokio::time::timeout`, Wry Android 30초 제한보다 충분히 짧게 설정; 초과 시 `504 Gateway Timeout`).
- **슬라이딩 TTL Capability Token**:
  - `music_stream_token_v1(track_id)`가 32바이트 무작위 hex 토큰을 메모리 테이블(최대 256슬롯 LRU, 디스크/동기화 저장 금지)에 발급.
  - 기본 유휴 TTL **30분**, 유효한 Range 요청이 올 때마다 만료 시각을 **슬라이딩 갱신**해 장시간 곡(1시간+ OST 모음 등)의 후속 seek가 만료로 끊기지 않는다.
  - 트랙/폴더 삭제, `data_reset`, `music_stream_token_revoke_v1` 호출 시 즉시 폐기.
  - **토큰 만료·오류 판별 및 1회 복구 (P1-R2-02)**: `<audio>`의 `MediaError`는 HTTP 상태 코드를 직접 노출하지 않으므로, `music:` 프로토콜 핸들러가 요청 처리 중 실패(`404` 파일 없음, `504` 10s I/O 타임아웃/읽기 오류, `403` 안전 경로 거부, `416`/`502` 비탐색 SAF 오류)를 만나면 해당 토큰 엔트리의 `last_failure: Option<MusicStreamFailureV1>` 필드에 최근 실패 원인을 기록한다. `<audio>`에서 `MEDIA_ERR_SRC_NOT_SUPPORTED` 또는 `MEDIA_ERR_NETWORK` 발생 시 전용 경량 상태 조회 커맨드 `music_stream_token_check_v1(token)` (`LocalOnClient blocked`, 메모리 테이블만 검사)을 호출한다:
    - `Expired` → `music_stream_token_v1(trackId)`로 1회 새 토큰 발급 후 마지막 `currentTime`으로 복구 재생.
    - `MissingFile` → `file_missing` 상태로 표시.
    - `IoError` (`504` 등 일시적 디스크/SAF I/O 실패) → 일시 오류 안내 및 재시도 버튼 표시(코덱 오류와 분리).
    - `Valid` (프로토콜 오류 없음) → `canPlayType` 결과와 함께 `unsupported_codec` 상태로 분류.
- **플랫폼별 Origin / Referer 검증 (P1-R2-03)**:
  - `url::Url::origin()`은 `tauri://localhost`를 opaque `"null"`로 다루므로 사용하지 않고, 파싱된 `(scheme, host_str, port)` 튜플을 플랫폼 허용 목록과 정확히 비교한다:
    - 배포 빌드: `("tauri", Some("localhost"), None)`, `("http", Some("tauri.localhost"), None)`, `("https", Some("tauri.localhost"), None)`.
    - 개발 빌드(`cfg!(dev)` 한정): `("http", Some("localhost"), Some(1420))`, `("http", Some("127.0.0.1"), Some(1420))` 추가.
  - `Origin` 또는 `Referer`가 존재하는데 허용 튜플과 불일치하면 `403`. 검증된 `Origin`이 있을 때만 정확한 값을 `Access-Control-Allow-Origin`에 반사 + `Vary: Origin`. 프론트엔드는 `audio.crossOrigin = "anonymous"`를 `src`보다 먼저 설정한다.
- **RFC 9110 Range 응답 규격 확정표 (P1-R2-02)**:

  | 메서드 및 요청 조건 | 상태 코드 | 필수 헤더 & 바디 규칙 |
  |---|---|---|
  | `HEAD` (Range 헤더 유무 무관 — RFC 9110 §14.2) | `200 OK` | `Content-Type`, `Content-Length: {total}`(SAF 미상 시 생략), `Accept-Ranges: bytes`(비탐색 SAF는 `none`), **빈 바디** |
  | `GET` 정상 단일 Range (`bytes=S-E` / `bytes=S-`, `S < total`) | `206 Partial Content` | `actual_end = min(E_or_eof, S + 2MiB - 1, total - 1)`, `Content-Range: bytes S-{actual_end}/{total}`, `Content-Length`, `Accept-Ranges: bytes` |
  | `GET` 종료값이 EOF 이상 (`E >= total`, `S < total`) | `206 Partial Content` | `actual_end = min(S + 2MiB - 1, total - 1)`로 축소 |
  | `GET` Suffix Range (`bytes=-N`, `N > 0`, `total > 0`) | `206 Partial Content` | `S = total.saturating_sub(N)`, `actual_end = min(S + 2MiB - 1, total - 1)` |
  | `GET` `S >= total`, `bytes=-0`, `S > E`, 다중 Range, 빈 파일 Range | `416 Range Not Satisfiable` | `Content-Range: bytes */{total}`, 빈 바디 |
  | `GET` Range 구문 오류 / 정수 오버플로 | `400 Bad Request` | 빈 바디 |
  | `GET` `Range` 없음 (`total <= 32 MiB`) | `200 OK` | 전체 바디, `Content-Length: {total}`, `Accept-Ranges: bytes` |
  | `GET` `Range` 없음 (`total > 32 MiB`) | `400 Bad Request` | `Accept-Ranges: bytes`, `"Range header required for files over 32 MiB"` (표준 `<audio>`는 `Range: bytes=0-` 전송) |
  | Android SAF `UNKNOWN_LENGTH` 또는 비탐색 fd | Range 시 `416` (`Accept-Ranges: none`), 무-Range 시 `<= 16 MiB` 제한 스트림 읽기(`200`) / 초과 시 `502` | `MusicBridge`가 `statSize`/`Os.lseek` 탐색 가능 여부를 먼저 판별 |

### 4.4 YouTube 격리 아키텍처 (Windows & Android, P0-R2-01, P0-R2-02, P0-R2-03, P1-R2-11)

1. **Windows 데스크톱 루프백 HTTP 브리지 (`src-tauri/src/yt_bridge.rs`)**:
   - **기동·종료 직렬화 (P1-R2-11)**: `YtBridgeServer` 내부 `tokio::sync::Mutex`로 기동과 종료를 직렬화한다. 기동 시 `settings.music.allow_youtube_embed == true`이고 **`!lifecycle.is_draining_or_authorized()`** (`lifecycle.rs:105-111`, `Draining` 및 `ExitAuthorized` 모두 차단)일 때만 `127.0.0.1:0`에 바인딩한다.
   - **종료·동의 철회 정리**: `tokio::sync::watch` 취소 채널을 보유하며, `trigger_nonblocking_shutdown`(`lib.rs:127-150`) 진입 시 및 `allow_youtube_embed`가 `false`로 변경될 때 동일 뮤텍스 하에서 신규 기동을 차단하고 `session_path_token`을 폐기하며 최대 `500ms` 제한 시간 내 서버를 종료한다.
   - **CSP & 헤더**: `/p/{session_path_token}`만 `200 OK`, per-response nonce CSP(`script-src 'nonce-...' https://www.youtube.com https://s.ytimg.com`, `frame-src https://www.youtube-nocookie.com https://www.youtube.com`, `frame-ancestors <정확한 앱 오리진>`), `Referrer-Policy: strict-origin-when-cross-origin`, `X-Content-Type-Options: nosniff`, `Cache-Control: no-store`.
   - **양방향 `postMessage` 검증 (P1-R2-11)**:
     - 부모 → 브리지: `targetOrigin`에 정확한 `expectedBridgeOrigin`만 사용(`"*"` 금지). 브리지는 `event.origin === expectedParentOrigin`, `event.source === window.parent`, `event.data.token === channelToken`, 엄격한 명령 스키마(`cmd`, `videoId` 11자 정규식, `startSeconds`/`volume` 숫자 범위, 단조 증가 `playGen` 정수)를 모두 검증한다.
     - 브리지 → 부모: 부모는 `event.origin === expectedBridgeOrigin`, `event.source === iframe.contentWindow`, `event.data.token === channelToken`, 스키마, `event.data.playGen === activePlayGen`을 모두 검증한다.
   - **최소 크기·가시성**: `AppShell.svelte` 최상위 독립 도크 컨테이너에 **최소 `200px × 200px`**(기본 `256px × 200px`)로 마운트하며 오버레이로 가리지 않는다. `IntersectionObserver` 가시 비율 `<= 50%`이거나 도크 닫힘/`document.visibilityState !== "visible"`이면 즉시 일시정지한다.

2. **Android 메인 WebView 브리지 보안 강화 (`MainActivity.kt` + `src/app/androidBridge.ts`, P0-R2-01)**:
   - `MainActivity.kt`에서 `addJavascriptInterface` 3종(`SandcastleNotify`, `SandcastleBars`, `SandcastleFiles`)을 제거하고, `WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)` 확인 후 `WebViewCompat.addWebMessageListener(webView, "SandcastleMainBridge", allowedOrigins, listener)`로 통합한다.
   - `allowedOrigins`: release에서는 `setOf("http://tauri.localhost", "https://tauri.localhost")`만 허용하고, `BuildConfig.DEBUG`일 때만 `http://localhost:1420`, `http://127.0.0.1:1420`을 추가한다. 리스너 첫 줄에서 `if (!isMainFrame) return`을 강제한다.
   - **비동기 알림 소비 계약**: `SandcastleNotify.take(): Promise<string | null>`으로 비동기화하고 요청 ID 기반 1회성 응답(`{ id, kind: "notify.take" }` → `{ id, payload }`)으로 전달한다. `src/app/App.svelte`의 `pressed()`를 `async`로 바꾸고 `taking` 직렬화 가드로 최초 마운트와 `sc-notify-open`의 중복 소비를 방지한다. 미지원 구형 WebView에서는 예외 없이 안전 비활성화한다.

3. **Android 별도 비특권 네이티브 `WebView` YouTube 호스트 (`AndroidYoutubeHost.kt`, P0-R2-03, P2-3)**:
   - **완전 분리 컨테이너**: Wry가 `setContentView`를 마친 뒤(`MainActivity.onWebViewCreate` 이후 UI 스레드에서) `android.R.id.content` 루트 `FrameLayout` 위에 도크 컨테이너(`>= 200dp × 200dp`, 미재생 시 제거/해제)를 추가한다.
   - **제로 특권 설정**: `addJavascriptInterface` 0건, Tauri IPC 미연결, `allowFileAccess = false`, `allowContentAccess = false`, `mediaPlaybackRequiresUserGesture = false`(사용자 명시적 재생 트리거 후 동작).
   - **앱 식별자 Base URL**: 고정 문자열 대신 **`"https://${BuildConfig.APPLICATION_ID}/"`**(release: `com.dilly311.sandcastle.v3`, debug: `com.dilly311.sandcastle.v3.dev`)를 `loadDataWithBaseURL`의 `baseUrl`로 사용한다. (Error 153 통과 여부는 정적 감사가 아닌 실기기 검증에서 확인한다.)
   - **Rust ↔ Kotlin ↔ Frontend 제어 계약**:
     - 명령(전부 `LocalOnClient blocked`, Rust에서 `allow_youtube_embed == true` 및 입력 스키마 재검증):
       - `music_yt_open_v1(input: MusicYtOpenInputV1)` (`videoId`, `startSeconds`, `autoplay`, `volume`, `muted`, `loopTrack`, `playGen`, `bounds`: `{ x, y, width, height }` 최소 200×200 강제)
       - `music_yt_control_v1(input: MusicYtControlInputV1)` (`action`: `Play | Pause | Stop | Seek(f64) | Volume(u8) | Mute(bool) | Bounds(...)`, `playGen`)
       - `music_yt_close_v1(play_gen: Option<u32>)` (`Some(gen)`이면 현재 활성 `active_play_gen == gen`일 때만 닫아 취소된 이전 전환의 지연 종료가 새 플레이어를 닫지 못하게 보호, `None`이면 사용자 닫기/동의 철회/위장 모드/`destroy()` 시 무조건 종료, P1-R2-08)
     - 역방향 상태 채널: 보조 WebView 내부에는 오직 `WebViewCompat.addWebMessageListener`(허용 오리진 = `setOf("https://${BuildConfig.APPLICATION_ID}")`, `isMainFrame == true`, 세션 토큰 + `playGen` 검증)만 연결해 상태 JSON(`ready`, `state`, `currentTime`, `duration`, `errorCode`, `autoplayBlocked`)을 Kotlin → JNI → Rust `app_handle.emit("music://yt-state", MusicYtStateEventV1)`으로 전달한다.
     - 생명주기: `MainActivity.onPause()`에서 일시정지 + 상태 emit, `onDestroy()`에서 보조 WebView `destroy()` 및 `WeakReference` 해제, Activity 재생성 시 닫힘 상태 초기화.

4. **YouTube URL 검증 & 외부 열기 & Browser Mode B**:
   - 엄격 검증: `https:` 스킴만 허용, userinfo·비표준 포트 금지, 허용 호스트(`youtube.com`, `www.youtube.com`, `m.youtube.com`, `music.youtube.com`, `youtu.be`, `www.youtube-nocookie.com`) 정확 일치, 상충하는 중복 `v` 파라미터 거부, `videoId` 11자 정규식, `startSeconds <= 86400`. `modestbranding` 폐기 파라미터 제거, `https://www.youtube-nocookie.com` 사용.
   - `music_open_youtube_external_v1(video_id, start_seconds)` (`LocalOnClient blocked`): Rust에서 `video_id` 재검증 후 오직 `https://www.youtube.com/watch?v={id}[&t={s}s]`만 OS 기본 브라우저로 열기.
   - Browser Mode B (`transport.remoteInfo?.mode === "browser"`): 임베드 미사용, 검증된 외부 링크만 표시.

### 4.5 네이티브 피커 & IPC 레지스트리 (`crates/link-core/src/registry.rs`)
- **Windows 피커 (`music_picker_win.rs`)**: `src-tauri/Cargo.toml` `windows = "0.62"`에 `Win32_UI_Shell`, `Win32_UI_Shell_Common`, `Win32_System_Com` 직접 선언. Tokio `spawn_blocking` 풀 대신 **전용 STA `std::thread::spawn`**에서 `CoInitializeEx(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)` + `IFileOpenDialog` 실행, `RPC_E_CHANGED_MODE`·`ERROR_CANCELLED`·`CoUninitGuard`·`CoTaskMemFree` 처리.
- **Android 피커 (`MusicBridge.kt`)**: `MainActivity` 사전 등록 `ActivityResultLauncher` 2종(`OpenDocumentTree`, `OpenMultipleDocuments`), `takePersistableUriPermission`, `DocumentsContract` 스캔, `proguard-rules.pro`에 `MusicBridge` & `AndroidYoutubeHost` `-keep` 등록. Android UI에서는 OS 직접 경로 입력 폼 비활성.
- **IPC 커맨드 표 (`crates/link-core/src/registry.rs` + `src-tauri/src/ipc/mod.rs` + `remoteTransport.ts`, P1-R3-01)**:
  - `story_active_bgm_v1`: `Chat call(state, storyId, expectedVisibilityEpoch, expectedRestoreGeneration) Root` (1개)
  - 아래 **26개** 로컬 커맨드 전부 **`LocalOnClient blocked(...) None`** (App Mode B → 클라이언트 로컬 실행, Browser Mode B → `remoteTransport.ts`에서 `ensureCsrf()` 이전 분기로 **HTTP RPC 0건** 처리):
    1. 보관함·설정(3): `music_library_get_v1`, `music_settings_get_v1`, `music_settings_set_v1`
    2. 피커·폴더·스캔(6): `music_pick_folder_v1`, `music_pick_files_v1`, `music_folder_add_v1`, `music_folder_remove_v1`, `music_folder_rescan_v1`, `music_folder_scan_cancel_v1`
    3. 트랙·재생목록·오버라이드(9): `music_track_add_local_v1`, `music_track_add_youtube_v1`, `music_track_update_v1`, `music_track_remove_v1`, `music_playlist_upsert_v1`, `music_playlist_remove_v1`, `music_cue_override_set_v1`, `music_default_override_set_v1`, `music_prune_missing_v1`
    4. 스트림 토큰(3): `music_stream_token_v1`, `music_stream_token_check_v1`, `music_stream_token_revoke_v1`
    5. YouTube 브리지·제어·외부 열기(5): `music_yt_bridge_url_v1`, `music_yt_open_v1`, `music_yt_control_v1`, `music_yt_close_v1`, `music_open_youtube_external_v1`

---

## 5. 스토리 BGM 자동재생 & AI 장면 전환 파이프라인

### 5.1 `<bgm>` 태그 스트리밍/확정 분리 스트립 & 파서 계약 (P0-R2-04, P1-R2-04)
1. **스트리밍 vs 확정 모드 분리**:
   - `crates/tavern/src/variables.rs`: `HIDDEN_TAGS`에 `"bgm"` 추가하고 `strip_variables_with(body: &str, streaming: bool) -> String` 도입(기존 `strip_variables(body)`는 `streaming = false` 확정 기본값, 스트리밍 렌더링/미리보기 경로는 `streaming = true` 명시 호출).
   - **유효 길이**: 한글 48자(UTF-8 144바이트) + 공백·태그 여유를 수용하도록 완료된 `<bgm>...</bgm>`의 내부 최대 스팬을 **256바이트**로 설정한다(파서 단계에서 정규화 후 48 Unicode scalar chars 이하 재검증).
   - **확정 모드(`streaming = false`) 미완성 태그 보호**: `<bgm>` 뒤에 `</bgm>`이 256바이트 이내에 닫히지 않았고 self-closing(`<bgm .../>`)도 아니면 뒤쪽 본문을 삼키지 않고 그대로 보존한다.
   - **스트리밍 모드(`streaming = true`)**: 문서 말미의 미완성 `<bgm...` 꼬리만 임시 숨긴다.
   - **전 출력 경로 통일 (P1-R2-04)**:
     - `crates/tavern/src/variables/excerpt.rs`: 기존 `PRIVATE` 배열(`excerpt.rs:221-226`은 모든 `PRIVATE`의 미완성 태그를 EOF까지 제거)에는 `"bgm"`을 넣지 않고, `hidden_spans()`에 `"bgm"` 전용 완료 태그 분기(내부 `<= 256` UTF-8 바이트 `</bgm>` 또는 `<bgm .../>`만 숨김)를 별도 추가해 기존 `PRIVATE` 테스트와 확정 본문 보존 규칙 양쪽을 동시에 만족시킨다.
     - `crates/tavern/src/lint.rs:185-216`: 이어쓰기 경계 탐지에 `<bgm>` 직접 인식 및 테스트 추가.
     - `src/app/side/moments.ts`: `stripTags(text, streaming = false)`에 `bgm` 추가(확정 시 **`TextEncoder` 기준 UTF-8 256바이트 이하** 완료 태그만 제거, 스트리밍 시 말미 미완성 꼬리 포함).
     - `StoryView.svelte:299-303`: 중단/부분 응답(`stopped.text`) 표시에도 `stripTags(stopped.text, true)` 적용(DB 원문 보존).
   - **전 확정 경로 가시 본문 검증 (P0-R2-04)**:
     - 일반 생성(`generation.rs:1113`, 이어쓰기·dispatch 포함 모든 커밋 분기), 보류 초안 확정(`generation_held.rs:142-183`의 신규 응답·스와이프·이어쓰기 확정 경로), 중단 부분 응답 채택(`frontier.rs:204-215`, `generation_keep.rs:249-280`) **모두**에서 `strip_variables(body).trim().is_empty()`인 태그 전용 응답(`<bgm>off</bgm>` 단독 등; 이어쓰기 시에는 추가된 세그먼트가 가시 텍스트를 전혀 늘리지 않고 유효한 비-BGM dispatch도 없는 경우)의 커밋을 거부한다. 따라서 태그 전용 응답은 절대 확정되거나 BGM을 변경하지 않는다.
2. **통일된 파서 (`crates/tavern` & `src/app/music.ts` 공통 테스트 벡터)**:
   - `pub enum BgmDirective { Stop, Play(String) }`
   - `pub fn normalize_bgm_label(raw: &str) -> Option<String>`: trim + 연속 공백 단일화 + 제어문자/`<`/`>`/`/`/`\`/`:`/`.`/`..` 거부 + 1..=48 Unicode scalar chars + `.to_lowercase()`.
   - `pub fn bgm_directives(body: &str) -> Vec<BgmDirective>`: 완료된 `<bgm>...</bgm>`(내부 `<= 256`바이트)를 순서대로 추출, 정규화 결과가 `"off" | "none" | "stop"`이면 `Stop`, 유효 라벨이면 `Play(trimmed)`.

### 5.2 유틸리티 프롬프트 주입 & 하위 호환 지문 (P1-R2-05)
- `app_settings.rs`: `UtilityPromptsV1.bgm`, `UtilityPromptsPatchV1.bgm`, `SWITCHED`(길이 18), `Default` 추가.
- 프론트엔드 동기화: `src/app/side/presets.ts` (`INTO_REPLY`), `src/pages/settings/ChatSection.svelte`, `src/lib/ipc/stage12Mock.ts`, `src/i18n/ko.ts`, `src/i18n/en.ts`.
- **하위 호환 `bgm_prompt_fingerprint` (P1-R2-05)**:
  - `generation.rs:374`의 내부 메모리 구조체 `GenerationSnapshot`(Serde 미파생)에는 일반 필드 `bgm_prompt_fingerprint: Option<[u8; 32]>`(또는 `Option<String>`)만 추가한다(`#[serde(default)]` 미부착).
  - JSON으로 영속화되는 `generation_keep.rs`의 `KeptSnapshot`에만 `#[serde(default)] pub bgm_prompt_fingerprint: Option<String>`을 추가해 기존 저장 스냅샷 역직렬화 시 `None`(= 비활성 지문)과 100% 호환한다.
  - 주입 조건(`channel == "scene"` && `!direction.out_of_story` && `bgm.enabled && bgm.auto_switch` && `!bgm.cues.is_empty()` && 프리셋 `bgm` 지시문 비어있지 않음)을 모두 통과해 **실제로 프롬프트에 주입된 정규화 `(label, mood)` 목록**을 그대로 SHA-256 해싱해 `Some(hex)`를 생성하고, 미주입 시 `None`으로 둔다.
  - `prompt.rs`, `generation.rs::conflict(tx, &settings)`(커밋 시 `store.settings.get().utility_prompts`에서 얻은 전역 설정과 `tx`의 스토리 메타·프리셋을 함께 전달해 현재 유효 BGM 지문을 재계산하고 `snapshot.bgm_prompt_fingerprint`와 대조!), `generation_actions.rs:532`(재생성/이어쓰기), `generation_keep.rs`, `generate_preview_prompt_v1` 전 경로에서 동일 지문을 사용하고 충돌 단위 테스트를 포함한다.

### 5.3 결정론적 해석 (`story_active_bgm_v1`) & 플레이어 상태 머신 (P0-R2-05, P1-R2-08)
1. **백엔드 `story_active_bgm_v1` 5단계 엄격 우선순위**:
   1. `story.meta_json.bgm` 미존재·파싱 실패·`enabled == false` → `ResolvedBgm::Disabled`.
   2. `bgm.auto_switch == false` → `<bgm>` 스캔 생략, 기본곡(`defaultTrackId` / `defaultPlaylistId` / `defaultFallback`) 또는 `ResolvedBgm::None` 반환.
   3. `bgm.enabled == true && bgm.auto_switch == true` → 실제 시그니처 `story_core::walk(tx, story_id, Some("scene"), &viewers, (1, i64::MAX), true, |e| { ... })` (`events.rs:868-875`, 기존 `phone.rs:89`와 동일하게 `(1, i64::MAX)` 사용; `viewers`는 `authorize_visibility_scope`가 확정한 현재 페르소나 열람자 집합)로 현재 분기의 가시성 검증된 `scene` 이벤트를 역순 탐색(`kind == "assistant"`, `!literal_draft`). 각 이벤트의 활성 본문에서 `bgm_directives(body)`를 역순 검사:
      - `Stop` → `ResolvedBgm::Stop` 즉시 반환(기본곡으로 복귀하지 않음!).
      - `Play(label)`가 `bgm.cues`와 정규화 일치 → `ResolvedBgm::Cue { ... }` 즉시 반환.
      - 환각/미일치 라벨 → 무시하고 계속 탐색.
   4. 분기 끝까지 유효 지시가 없으면 → 기본곡(`defaultTrackId` / `defaultPlaylistId` / `defaultFallback`) 또는 `ResolvedBgm::None` 반환.
   5. 응답에 항상 `(last_scene_uid, last_scene_rev, visibility_epoch, restore_generation)`을 함께 반환한다.
2. **프론트엔드 `StoryBgmDirector` (단일 세대 증가 & 소유권 정리, P1-R2-08)**:
   - **단일 `switchGen`**: 전환 요청 진입점(`transitionTo`)에서 **단 1회** `const gen = ++switchGen`을 발급해 하위 비동기 단계(조회 → 토큰 발급 → 페이드 → `play()`) 전체에 전달한다. 하위 단계에서 `switchGen`을 다시 증가시키지 않는다.
   - **소유 오디오 정리**: 각 로컬 재생 시도는 자신이 생성한 `const ownAudio = new Audio()` 참조를 보유하며, `gen !== switchGen`이 되어 취소되면 **자신이 소유한 `ownAudio`만 정지·해제**하고 새 전환이 소유한 오디오는 건드리지 않는다(`speech.svelte.ts` 소유권 패턴 준수). Android YouTube 종료도 `music_yt_close_v1(Some(gen))`으로 자기 세대만 닫는다.
   - **수동 오버라이드**: `{ storyId, lastSceneUid, lastSceneRev }` 키로 유지. 새 응답·스와이프(`rev` 변경)·삭제·편집으로 `(uid, rev)`가 바뀌면 해제한다.
   - **단일 음량 합성 & TTS `audible` 덕킹**: `speech.svelte.ts`에 실제 `audio.play()` 시작~종료 동안만 `true`인 `audible` 상태 추가. `effectiveVolume = (muted || disguised) ? 0 : (baseVolume / 100) * fadeFactor * (speech.audible ? duckPercent / 100 : 1)`.
   - **로컬 재연결 및 기본 재생목록 해석 (`storyDatabaseId` 스코프 포함, P0-R2-05, P1-R3-02)**:
     - 기본 BGM: `local_default_overrides["{dbId}\u{001f}{storyId}"]` → `defaultTrackId` → `defaultPlaylistId`(보관함에서 해당 재생목록의 가용 트랙 큐를 로드해 첫 곡/셔플 규칙대로 재생) → `defaultFallback` 순으로 해석한다.
     - 장면 큐: `local_cue_overrides["{dbId}\u{001f}{storyId}\u{001f}{normalizedLabel}"]` → `cue.trackId` → `cue.fallback` 순으로 해석한다.
   - **코덱/유실 구분 & 생명주기**: `canPlayType` + `music_stream_token_check_v1` + `MediaError`로 `expired` / `unsupported_codec` / `file_missing` 분리. `turnOver()`, `destroy()`, `disguiseMode`, Android `onPause`, YouTube `visibilitychange(hidden)`에서 즉시 취소·정지.

---

## 6. UI/UX 통합 계약 (P1-R2-12)

- **아이콘**: `src/lib/design/tokens/icons.css` & `src/ui/icons.ts`에 `music`, `play`, `pause`, `prevTrack`, `nextTrack`, `repeat`, `repeatOne`, `shuffle`, `youtube` 추가.
- **TopBar & AppShell 포인터 예외 & 읽기 모드 규약**: `src/app/TopBar.svelte:57-77`뿐 아니라 **`src/app/AppShell.svelte:181-187`**의 헤더 포인터 규칙 양쪽에 `[data-music-control]` 예외를 추가해 헤더 표시 상태에서 클릭과 드래그 영역을 모두 보장한다. 모바일 읽기 모드(`:root[data-quiet]`, `TopBar.svelte:67-70`)에서는 기존 `StatusButton`/사이드바 버튼과 동일하게 헤더가 화면 위로 자동 숨김되고 위로 스크롤·탭·문서 끝 도달 시 복귀하는 기존 UX를 그대로 따른다(별도 플로팅 버튼을 겹치지 않음).
- **AppShell 고정 YouTube 도크**: `Popover.svelte` 외부의 `AppShell.svelte` 최상위에 마운트해 팝오버 닫힘과 무관하게 최소 `200px × 200px` 가시성 보장(닫기 버튼 시 즉시 일시정지).
- **보관함 음악 탭**: `LibraryPage.svelte`의 `kinds`에 `"music"` 추가, `icons` 맵에 `music: "music"` 추가, **`kind === "music"`은 `ItemList`로 넘기지 않고 전용 `<MusicLibrary />` 분기로 렌더링**.
- **우측 패널 음악(BGM) 탭**: `RightSidebar.svelte` 탭 목록 끝에 `{ id: "bgm", icon: "music", view: Bgm }` 추가(기존 첫 4개 탭 정렬 테스트 보존) 및 11개 탭 모바일(`500×900`) 폭 레이아웃 검증 포함.

---

## 7. 구현 슬라이스 & 검증 게이트 (P2-4)

### Slice 0 — 백엔드 핵심 파일시스템·프로토콜·격리 (Rust + Android Native)
- `crates/sync-core/src/fs_confined.rs` 공개 읽기 전용 API(`ExternalDir::open_existing_dir`, `child_existing`, `open_file_read`, `list_entries`).
- `src-tauri`: `music.rs`, `music_protocol.rs`, `yt_bridge.rs`, `music_picker_win.rs` (`Cargo.toml` `windows 0.62` 피처 선언), `data_reset.rs`, `AppState` 전 경로 + `InstanceLock` 이후 지연 로드, `tauri.conf.json` 최소 CSP.
- Android: `MainActivity.kt` (`addJavascriptInterface` 3종 → `WebViewCompat.addWebMessageListener`), `MusicBridge.kt`, `AndroidYoutubeHost.kt`, `android_bridge.rs`, `proguard-rules.pro`.

### Slice 1 — `<bgm>` 태그·프롬프트 지문·`story_active_bgm_v1`·IPC 바인딩 (Rust)
- `crates/tavern`: `HIDDEN_TAGS`에 `"bgm"`, `excerpt.rs` `hidden_spans()` 전용 완료 태그 분기(기존 `PRIVATE` 유지), 스트리밍/확정 분리 스트립(256바이트 완료 태그), `bgm_directives`, `lint.rs` 이어쓰기 경계.
- `src-tauri`: `app_settings.rs` (`MusicSettingsV1`, `UtilityPromptsV1.bgm`, `SWITCHED` 18), `story_bgm.rs` (`validate_story_bgm`, `bgm_prompt_fingerprint`, `story_active_bgm_v1` 5단계 우선순위), `prompt.rs` / `generation.rs` / `generation_actions.rs` / `generation_held.rs` / `generation_keep.rs` / `frontier.rs`(전 확정 경로 가시 본문 검증 포함), `ipc/music_{contract,commands}.rs`, `ipc/mod.rs`, `crates/link-core/src/registry.rs`, `device_link/rpc.rs`(호스트 `allow_youtube_embed` 응답 마스킹) 및 `device_link/transfer/`(전송 제외).

### Slice 2 — 프론트엔드 엔진·원격 전송·스토리 BGM 디렉터 (TypeScript)
- `src/app/androidBridge.ts`, `src/app/App.svelte` (`pressed()` 비동기 전환), `src/lib/ipc/musicMock.ts`, `stage12Mock.ts`, `transport.ts`, `remoteTransport.ts`(Browser Mode B `ensureCsrf()` 이전 0-RPC 처리 + `localStorage` 설정), `moments.ts`, `presets.ts`, `speech.svelte.ts` (`audible`), `music.ts`, `music.svelte.ts`, `state.svelte.ts`, `music.test.ts`, `remoteTransport.test.ts`.

### Slice 3 — UI 컴포넌트·아이콘·다국어·레이아웃 검증 (Svelte)
- `icons.css`, `icons.ts`, `ko.ts`, `en.ts`, `MusicMiniPlayer.svelte`, `MusicPlayerPopover.svelte`, `YouTubeDock.svelte`, `TopBar.svelte`, `AppShell.svelte`, `MusicLibrary.svelte`, `LibraryPage.svelte`, `Bgm.svelte`, `RightSidebar.svelte`, `StoryView.svelte`, `GeneralSection.svelte`, `ChatSection.svelte`, `PromptField.svelte`.

### 검증 게이트 구분 (필수 자동 검증 vs 실기기 자격 검증)
1. **커밋 전 필수 호스트 자동 검증 게이트 (100% 통과 필수)**:
   - `cargo check --offline --locked` (Windows 피처 반영 확인)
   - `cargo run --manifest-path src-tauri/Cargo.toml --bin export-bindings` 후 `git diff --exit-code src/lib/bindings.ts src/lib/linkCommandTable.ts` 0-diff
   - `cargo fmt --all --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo clippy --workspace --all-targets --features phase0-fault-inject -- -D warnings`
   - `cargo test --workspace`
   - `pnpm check` (0 오류 · 0 경고)
   - `pnpm test:run` (전수 통과 + `src/styles/tokens.test.ts` 통과)
   - `pnpm check:layout` (1280×900 & 500×900 + 음악 도크/팝오버/보관함 음악 탭/우측 11탭 시나리오)
2. **실기기 자격 검증 게이트 (플랫폼별 실측 — 미실행 플랫폼은 명시적 "검증 보류" 표기, 추측 통과 금지)**:
   - **Windows WebView2**: >2 MiB 로컬 오디오 연속 재생·랜덤 seek·`Origin`/`Range` 헤더 확인, 루프백 YouTube iframe Error 153 및 서브프레임 Tauri IPC 차단 실측.
   - **Android arm64 실기기**: release APK 빌드(ProGuard 포함), SAF 폴더/파일 재생·랜덤 seek·권한 회수, `WebMessageListener` 알림·파일 저장·시스템 바 동작, `AndroidYoutubeHost` Error 153·`onPause` 정지 실측.
