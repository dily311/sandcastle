# 기기 연결(Device Link) 구현 기획안 — 데이터 이전 & 무이전 원격 대화

- **작성일**: 2026-12-28
- **대상**: Sandcastle v3 (Windows 데스크톱 · Android 앱 · 모바일/PC 브라우저)
- **관련 문서**: [백엔드 명세](v3-backend-spec.md), [출시 계획](v3-release.md), [사용자 스크립트](user-scripts.md)
- **상태**: 구현 기획안 (초안)

---

## 1. 목적과 사용자 시나리오

현재 Sandcastle v3는 **폴더/Google Drive 기반 E2EE 동기화(`crates/sync-core`)**와 **`.scbackup` 파일 백업/복원(`backup.rs`)**을 제공한다. 그러나 두 가지 일상 시나리오에서 번거로움이 남는다.

1. **클라우드나 파일 복사 없이 기기 간 직접 데이터 이전**: 새 폰이나 보조 PC에 수 GB의 이야기·캐릭터·이미지를 옮기려고 구글 드라이브 OAuth를 설정하거나 `.scbackup` 파일을 USB/메신저로 옮기는 과정이 무겁다.
2. **데이터를 옮기지 않고 바로 이어서 대화(무이전 원격 대화)**: 집 PC에 모든 이야기·고해상도 이미지·API 키가 이미 들어 있을 때, 폰 저장 공간을 차지하거나 데이터를 복사·동기화하지 않고도 같은 Wi-Fi(또는 Tailscale 같은 개인 VPN)에서 PC를 호스트 삼아 바로 대화를 이어 가고 싶다.

이 기획안은 **하나의 안전한 기기 페어링·연결 계층** 위에서 두 모드를 함께 제공한다.

| 모드 | 핵심 동작 | 대상 기기 저장량 | 대표 상황 |
|---|---|---|---|
| **모드 A: 데이터 옮기기** | 호스트 ↔ 클라이언트 간 직접 암호화 스트림으로 SCBK v2 전체 이전(교체/병합) 또는 LAN 증분 동기화 | 전체 데이터 저장 (오프라인 독립 사용) | 새 폰으로 이사, PC ↔ 폰 오프라인 병합 |
| **모드 B: 옮기지 않고 바로 대화** | 호스트(PC)의 엔진·DB·API 키를 그대로 두고, 폰(Sandcastle 앱 또는 브라우저)이 원격 UI로 붙어 실시간 대화 | **0에 가까움** (연결 정보·초안만 임시 보관) | 집에서 침대에 누워 폰으로 PC 이야기 이어 쓰기, 용량 적은 태블릿/임시 기기 |

### 핵심 설계 원칙 (Non-Goals & 불변량)
- **로컬-퍼스트 유지**: 별도 중앙 중계 서버를 운영하지 않는다. 같은 LAN(Wi-Fi) 직접 연결을 기본으로 하며, 집 밖 접속은 사용자의 개인 VPN(Tailscale/WireGuard 등) 호스트 주소를 그대로 지원한다.
- **Tauri CSP 무완화**: Android/PC Tauri 앱의 `tauri.conf.json` CSP(`connect-src 'self' ipc: http://ipc.localhost ...`)를 `*`로 열지 않는다. 앱-투-앱 연결은 클라이언트 내부 Rust 프록시를 거쳐 TLS 인증서 핀닝을 강제한다.
- **호스트 보안 경계 유지**: 원격 대화 클라이언트에는 API 키 원문, 전체 초기화, 백업 덮어쓰기, 호스트 파일 경로 접근, 자동 스크립트 승인 권한을 절대 내주지 않는다.
- **기존 엔진 100% 재사용**: 모드 A는 기존 `sync-core`의 SCBK v2 스트리밍 및 `SyncTarget` 계약을, 모드 B는 기존 프런트엔드의 `TaskTransport` 추상화(`src/lib/ipc/transport.ts`)와 `StoryDbActor`·`TaskManager`·`visibilityEpoch` 펜싱을 그대로 재사용한다.

---

## 2. 전체 아키텍처

```text
┌────────────────────────────────────────────────────────────────────┐
│ 호스트 기기 (예: Windows PC — Sandcastle 앱, 데이터·API 키 보유)     │
│                                                                    │
│  [Svelte UI] ──(로컬 Tauri IPC)──▶ [AppState / StoryStore / TaskMgr]│
│                                            ▲                       │
│  [DeviceLinkServer (기본 OFF, TLS)] ───────┘                       │
│    ├─ /link/v1/pair          (QR·6자리 코드 SPAKE2/X25519 페어링)  │
│    ├─ /link/v1/transfer/*    (모드 A: SCBK v2 스트림 + 블롭 이어받기)│
│    ├─ /link/v1/sync/*        (모드 A 확장: SyncTarget LAN 직접 동기화)│
│    ├─ /link/v1/rpc/{cmd}     (모드 B: Allowlist 검사 후 IPC 디스패치)│
│    ├─ /link/v1/events        (모드 B: SSE 실시간 TaskEvent/상태 푸시) │
│    ├─ /link/v1/blobs/{sha}   (모드 B: 가시성 인가 후 바이너리 스트림) │
│    └─ /app/*                 (모드 B 브라우저용: 내장 dist/ 서빙)   │
└───────────────────────────────▲────────────────────────────────────┘
                                │  LAN Wi-Fi / Tailscale (TLS 1.3)
          ┌─────────────────────┴─────────────────────┐
          │                                           │
┌─────────▼──────────────────────┐   ┌────────────────▼─────────────────┐
│ 클라이언트 1: Sandcastle 앱     │   │ 클라이언트 2: 모바일/PC 브라우저  │
│ (Android / 보조 PC)             │   │ (앱 미설치 — 모드 B 전용)        │
│ - Rust LinkProxy (TLS 지문 핀닝)│   │ - 호스트 HTTPS 접속 (최초 1회 신뢰)│
│ - Tauri CSP 변경 0              │   │ - createRemoteTransport() 자동장착│
│ - 모드 A(이전) & 모드 B(대화)   │   │ - 모드 B(대화) 즉시 사용          │
└────────────────────────────────┘   └──────────────────────────────────┘
```

### 왜 `TaskTransport` 덕분에 모드 B가 깔끔한가
현재 [main.ts](file:///c:/Users/dilly311/Documents/Github/sandcastle/src/main.ts)와 [state.svelte.ts](file:///c:/Users/dilly311/Documents/Github/sandcastle/src/app/state.svelte.ts)를 보면, Sandcastle의 전체 Svelte 앱(`createApp(transport)`)은 오직 [transport.ts](file:///c:/Users/dilly311/Documents/Github/sandcastle/src/lib/ipc/transport.ts)의 `TaskTransport` 인터페이스(`commands`, `events.taskEvent`, `events.archiveProgressV1`, 선택적 `window`/`onOpen`)를 통해서만 백엔드와 통신한다.

따라서 프런트엔드 화면 코드(이야기, 폰, 상태창, 기억, 설정 등)를 거의 수정하지 않고도 **`Transport` 구현체만 `createLocalTauriTransport()` ↔ `createRemoteTransport()`로 교체**하면 동일한 UI 전체가 원격 호스트의 데이터 위에서 동작한다.

---

## 3. 공통 연결·페어링·보안 계층

### 3.1 호스트 서버 생명주기
- **기본 상태: OFF**. 사용자가 `설정 → 기기 연결`에서 스위치를 켤 때만 리스너를 시작한다.
- **바인딩 옵션**:
  - `현재 LAN` (`0.0.0.0:<랜덤 또는 고정 포트>`, 로컬 사설 IPv4/IPv6 및 Tailscale `100.x.y.z` 주소 목록을 감지해 UI에 표시).
  - 앱 종료 시 자동 중지(기본 ON), Windows 방화벽 허용 안내 제공.
  - 모바일 기기(Android)도 호스트가 될 수 있으나(폰 → PC 데이터 이전 시 필요), 배터리/백그라운드 제약을 고려해 "이전 중에만 켜기" 안내와 화면 꺼짐 방지(WakeLock)를 둔다.

### 3.2 전송 암호화 및 인증서 전략
- 호스트 최초 활성화 시 `app_data_dir/device_link/`에 다음을 생성·보관한다(동기화·백업 제외, 기기 전용):
  - **호스트 신원키(Ed25519)** + **자체 서명 X.509 TLS 인증서**(SAN에 감지된 LAN IP·호스트명 포함, 변경 시 재발급).
  - **인증서 지문**: `cert_sha256` (32바이트, QR 코드와 페어링 정보에 포함).
- **왜 HTTP + 앱 계층 E2EE 대신 HTTPS(TLS 1.3)를 쓰는가**:
  - 브라우저에서 `http://192.168.x.x`로 접속하면 `Secure Context`가 아니어서 WebCrypto(`crypto.subtle`), 클립보드 API, 오디오/미디어 기능 상당수가 차단된다.
  - 따라서 **TLS 1.3(HTTPS)을 단일 전송 계층으로 고정**한다.
    - **Sandcastle 앱 ↔ 앱(Android ↔ PC)**: 클라이언트 Rust(`reqwest`/`tokio-rustls`)가 QR의 `cert_sha256`을 **직접 핀닝 검증**한다. 브라우저 경고 화면 0회, Android Cleartext 차단 무관, MITM 원천 차단.
    - **브라우저 접속(앱 미설치)**: 최초 1회 자체 서명 인증서 예외 허용 안내(또는 Tailscale HTTPS / 사용자 인증서 선택 시 경고 없음).

### 3.3 페어링 프로토콜 (QR 코드 + 6자리 코드)
1. 호스트가 `기기 추가`를 누르면 3분 유효한 1회용 페어링 세션을 생성한다.
   - QR 페이로드(JSON / `sandcastle-link://v1?...`): `{ hostName, addresses: [...], port, certSha256, pairingId, oneTimeCode, defaultRole }`
   - 카메라가 없거나 수동 입력 시 `주소:포트` + `6자리 숫자 코드` + 화면 지문 대조(4단어/6자리 확인 코드) 지원.
2. 클라이언트가 `POST /link/v1/pair`로 `pairingId`, `oneTimeCode`, `clientDeviceId`, `clientName`, `requestedMode`를 전송한다.
   - **무차별 대입 방어**: 6자리 코드 5회 오입력 시 페어링 세션 즉시 폐기 + IP당 레이트 리밋.
   - 성공 시 호스트는 **32바이트 랜덤 기기 토큰(`link_token`)**을 발급해 클라이언트에 반환하고, 호스트에는 **`SHA-256(link_token)` 해시·기기명·역할(`chat` | `manage` | `transfer_only`)·마지막 접속 시각**만 로컬 DB(`device_link_peers.json` 또는 로컬 전용 테이블)에 저장한다.
3. 호스트 UI의 **연결된 기기 목록**에서 언제든 특정 기기의 토큰을 즉시 폐기(Revoke)할 수 있으며, 폐기 즉시 열려 있는 SSE 스트림과 진행 중인 전송을 강제 종료한다.

### 3.4 네트워크 탐색 (편의 기능)
- **필수 경로**: QR 코드 스캔 + 수동 `IP:포트` 입력 (모든 공유기·핫스팟·Tailscale 환경에서 100% 동작).
- **선택 편의(Phase 4)**: mDNS(`_sandcastle._tcp.local`)로 같은 Wi-Fi의 활성 호스트를 목록에 자동 표시(공유기 AP 격리 환경에서는 자동 폴백).

---

## 4. 모드 A — 데이터 옮기기 (Direct Transfer & LAN Sync)

### 4.1 1회성 직접 이전 (SCBK v2 스트리밍)
기존 `crates/sync-core/src/backup.rs`의 SCBK v2 스트리밍 포맷(`Manifest` → `V2_REC_JSONL` 4MiB 청크 → `V2_REC_BLOB` → `V2_REC_EOF`)을 그대로 활용해 메모리 사용량을 일정하게 유지한다.

#### 전송 흐름
1. **사전 조회 (`GET /link/v1/transfer/manifest`)**:
   - 호스트가 이야기 수·인물 수·사건 수·라이브러리 수·총 블롭 개수/예상 용량·`schema_version`·`database_id`를 반환한다.
   - 수신 기기는 남은 저장 공간 확인 후 **가져오기 방식**을 선택한다:
     - **병합 (`merge`)**: 수신 기기의 기존 데이터를 유지하고 호스트 데이터를 합친다(기존 `backup::merge` 계약).
     - **교체 (`replace`)**: 수신 기기 데이터를 호스트 데이터로 교체한다(명시적 2차 확인, 기존 `backup::replace` 계약).
2. **DB 스냅샷 스트림 (`GET /link/v1/transfer/db`)**:
   - 호스트가 일관된 읽기 트랜잭션(WAL 스냅샷)에서 JSONL 청크를 스트리밍 전송한다.
   - 전송 중에는 `payload_sha256` 해시를 검증하며 수신 기기의 임시 스테이징 디렉터리에 저장한다.
3. **블롭 차분·이어받기 (`POST /link/v1/transfer/blobs/diff` → `GET /link/v1/transfer/blobs/{sha256}`)**:
   - 수신 기기가 로컬 `blobs/`에 이미 보유한 `sha256` 목록을 제외하고 **없는 블롭만** 요청한다.
   - 병렬 4스트림으로 다운로드하며, 각 파일은 `sha256` 검증 후 임시 스테이징 → 원자적 등록.
   - Wi-Fi가 중간에 끊겨도 이미 받아 둔 블롭은 그대로 유지되므로 재연결 시 **남은 블롭부터 이어받기**가 자동으로 동작한다.
4. **원자적 반영**:
   - 모든 검증이 끝난 뒤에만 수신 기기가 기존 `maintenance gate`를 획득해 `backup::merge` 또는 `backup::replace`를 실행하고 `restore_generation`을 갱신한다.
   - 실패·취소 시 수신 기기의 라이브 DB는 단 1바이트도 변경되지 않는다.

#### 기기 전용 민감 데이터 처리 정책
- **API 키 / OAuth 토큰**: 기본값은 **이전하지 않음(OFF)**. 사용자가 이전 화면에서 "공급자 API 키도 함께 옮기기"를 명시적으로 켜고 호스트 화면에서 1회 확인 버튼을 눌렀을 때만, 현재 TLS + 일회성 세션 키로 암호화된 별도 엔드포인트(`/link/v1/transfer/secrets`)로 이관해 수신 기기의 OS 키체인에 저장한다.
- **스토리 자동 스크립트 승인**: 기존 보안 불변량(`plans/user-scripts.md`)을 그대로 유지해 이전된 기기에서는 **미승인(비활성)** 상태로 연다.
- **기기 설정(`localStorage` / `app_settings`)**: 테마·글꼴·글자 크기·상태창 표시 위치 등 비민감 UI 설정은 선택적으로 함께 이관하고, 로컬 동기화 폴더 경로나 알림 기기 ID는 제외한다.

### 4.2 LAN 직접 증분 동기화 (Phase 4 확장)
- 기존 `crates/sync-core/src/target.rs`의 `SyncTarget` 트레이트(`list`, `get_bytes`, `put_bytes`, `put_bytes_if_absent`, `delete`)를 호스트의 `/link/v1/sync/*` 엔드포인트에 연결하는 **`LanPeerTarget`**을 구현한다.
- 이 방식은 기존 `sync-core`의 E2EE 암호화(`SCE2`), 충돌 자동 분기(`auto_fork`), 블롭 복구, `sync_merge_records`를 그대로 재사용하므로 클라우드 없이도 PC ↔ 폰 양방향 증분 동기화가 가능하다.

---

## 5. 모드 B — 데이터를 옮기지 않고 바로 대화하기 (Remote Companion)

### 5.1 동작 모델: 원격 호스트 연결 (Zero-Copy)
- 클라이언트는 로컬 SQLite DB나 이미지 블롭을 **전혀 복사하지 않는다**.
- 클라이언트가 원격 호스트에 연결되면:
  - **Sandcastle 앱 클라이언트 (Android / 보조 PC)**:
    - 기존 로컬 `AppState`는 그대로 보존(일시 대기)하되, 프런트엔드 루트(`App.svelte` / `main.ts`)가 `transport`를 `createRemoteProxyTransport(peerId)`로 교체해 재마운트한다.
    - 모든 원격 호출은 클라이언트 Rust의 `link_rpc_call_v1(peerId, command, argsJson)`를 통해 호스트 HTTPS 서버로 전달된다 → **WebView CSP 수정 0건 + 인증서 지문 핀닝 100% 적용**.
  - **웹 브라우저 클라이언트 (앱 미설치)**:
    - 호스트의 `https://<호스트IP>:<포트>/`에 접속해 페어링 코드(또는 저장된 HttpOnly 세션 쿠키)로 인증하면, 호스트가 내장 `dist/`를 서빙하고 `main.ts`가 `createRemoteHttpTransport()`를 자동 장착한다.
- 원격 모드 중에는 화면 상단(또는 사이드바)에 **"OO PC에 연결됨 · 데이터 저장 안 함 · [연결 끊기]"** 상태 띠를 항상 표시해 사용자가 지금 로컬 데이터인지 원격 호스트인지 혼동하지 않게 한다.

### 5.2 원격 프로토콜 명세

| 채널 | 엔드포인트 | 역할 |
|---|---|---|
| RPC 명령 | `POST /link/v1/rpc/{command}` | JSON 인자 → 기존 Tauri 커맨드 핸들러와 동일한 서비스 레이어 호출 → JSON 결과 또는 `IpcErrorV1` 반환 |
| 실시간 이벤트 | `GET /link/v1/events?sinceRevision={rev}` (SSE) | `task://event` (생성 스트리밍 청크·상태 변화·`visibilityEpoch` 변경), `archive-progress-v1`, `notify:open`, `host:heartbeat` 푸시 |
| 블롭 미디어 | `GET /link/v1/blobs/{sha256}?storyId=...&channel=...` | 이미지/오디오/폰트 바이너리 직접 스트리밍 (`blob_read_v1` Base64 오버헤드 제거, 기존 `blob_visibility` 인가 검증 동일 적용) |
| 격리 HTML | `GET /link/v1/htmlview/{id}` | 외부 미디어 허용 시 `htmlViewV1`이 발급한 격리 프레임 페이지를 호스트가 동일 엄격 CSP(`nonce`, `default-src 'none'`)로 서빙 |
| 파일 업로드 | `POST /link/v1/stage` (multipart/스트림) | 원격 기기에서 사진 첨부·캐릭터 카드 가져오기 시 호스트 스테이징으로 직접 업로드 |

#### 백엔드 디스패치 리팩터링 포인트
현재 `src-tauri/src/ipc/*_commands.rs`의 핸들러는 `State<'_, AppState>`를 직접 받는다.
- 원격 RPC에서 Tauri `WebviewWindow` 없이도 동일 로직을 호출할 수 있도록, `AppState`를 공유 참조(`Arc<AppState>`)로 감싸고 원격 RPC 라우터(`src-tauri/src/device_link/rpc.rs`)가 **허용 목록(Allowlist) 검사 → 인자 역직렬화 → 기존 내부 서비스 함수 호출** 경로를 타게 구성한다.
- 호스트에서 `TaskManager`가 발행하는 `TaskEvent` 브로드캐스트 채널(`tokio::sync::broadcast`)을 `AppState`에 하나 두면, 로컬 Tauri 창과 연결된 모든 원격 SSE 클라이언트가 **동일한 스트리밍 청크와 태스크 상태 변화를 지연 없이 동시에 수신**한다.

### 5.3 원격 권한 모델 (호스트 보안 게이트 — Deny-by-Default)
원격 클라이언트에는 명시적 **Allowlist**만 개방하며, 기본 역할은 **`chat` (대화 전용)**이다.

| 분류 | `chat` (기본, 대화 전용) | `manage` (호스트 명시 허용) | 호스트 로컬 전용 (원격 영구 차단) |
|---|---|---|---|
| 이야기·폰·생성·스트리밍·스와이프·편집·분기 | ✅ 허용 | ✅ 허용 | — |
| 기억·상태창·변수·히스토리 조회/편집 | ✅ 허용 | ✅ 허용 | — |
| TTS·번역·이미지 생성 (호스트 예산 한도 내) | ✅ 허용 | ✅ 허용 | — |
| 캐릭터·프리셋·로어북·정규식·상태창 템플릿 편집/가져오기 | ❌ 읽기만 | ✅ 허용 | — |
| API 키 조회/수정 (`provider_set_secret_v1` 등) | ❌ 차단 | ❌ 차단 | 🔒 호스트 전용 |
| 전체 초기화 (`data_reset_all_v1`), 백업 복원 (`backup_restore_v1`) | ❌ 차단 | ❌ 차단 | 🔒 호스트 전용 |
| 동기화 설정/OAuth (`sync_configure_v1`, `sync_oauth_*`) | ❌ 차단 | ❌ 차단 | 🔒 호스트 전용 |
| 자동 스크립트 승인 (`user_script_set_approval_v1`) | ❌ 차단 | ❌ 차단 | 🔒 호스트 전용 |
| 임의 로컬 파일 경로 지정 (`folderPath`, `file_out_v1` 임의 경로) | ❌ 차단 | ❌ 차단 | 🔒 호스트 전용 |
| 기기 연결 서버 제어·타 기기 페어링 관리 (`device_link_*`) | ❌ 차단 | ❌ 차단 | 🔒 호스트 전용 |

### 5.4 동시 접속·정합성·오프라인 복구
1. **PC와 폰 동시 열람/대화**:
   - 호스트의 단일 `StoryDbActor`와 `TaskManager`가 모든 쓰기를 직렬화한다.
   - 폰에서 메시지를 보내면 호스트의 `TaskEvent`가 PC 화면과 폰 화면 양쪽으로 동시에 브로드캐스트되어 두 기기가 실시간으로 같은 스트리밍을 본다.
   - 한쪽에서 페르소나를 바꾸거나 이야기를 삭제하면 `visibilityEpoch`가 올라가며, 다른 쪽이 구버전 상태로 쓰기를 시도하면 기존 `STALE_VISIBILITY_EPOCH` 펜싱이 차단하고 즉시 최신 스냅샷을 재동기화한다.
2. **기기별 로컬 상태 분리**:
   - 작성 중 초안(`unsent`), 화면 레이아웃/글자 크기 오버라이드, 읽던 위치(`places.ts`), 자동 음성 동의는 클라이언트 기기 자체의 `localStorage`에 `remote:<hostDeviceId>:` 네임스페이스로 분리 저장해 로컬 데이터와 절대 섞이지 않는다.
   - 호스트가 보낸 `deviceId` 대신 원격 세션별 `clientDeviceId`를 `createApp`에 전달해 `pending` 초안 소유권이 호스트와 충돌하지 않게 한다.
3. **Wi-Fi 끊김 / 호스트 절전 복구**:
   - SSE heartbeat(15초)가 끊어지면 클라이언트는 지수 백오프(1s → 2s → 5s → 10s)로 자동 재연결을 시도하고 상단 배너를 `재연결 중…`으로 바꾼다.
   - 입력 중이던 초안은 유실되지 않으며, 재연결 직후 `task_snapshot_v1` + `story_timeline_v1`을 재동기화해 끊긴 사이 호스트에서 완료된 AI 응답을 그대로 이어 표시한다.
   - `window.sandcastleBack`(Android 뒤로가기) 및 창 프레임(`transport.window = undefined`)은 원격 모드에서도 기존 모바일 UX 그대로 동작한다.

---

## 6. UI / UX 설계

설정 화면(`설정 → 동기화` 옆 또는 하위 섹션 **`기기 연결`**)에 통합한다.

### 6.1 호스트 화면 ("이 기기 연결 허용")
- **연결 허용 스위치** (기본 OFF) + 상태 표시(`대기 중 · 192.168.0.12:48210` / `연결됨 1대`).
- **허용 범위 선택**: `대화 전용(추천)` / `편집 포함(전체 관리)` / `데이터 보내기 전용`.
- **기기 추가 버튼** → 다이얼로그에 **QR 코드** + **주소·6자리 코드(3분 카운트다운)** + **인증서 지문 6자리** 표시.
- **연결된 기기 목록**: 기기 이름, 모드 배지, 마지막 접속 시각, `[연결 끊기]` 버튼.

### 6.2 클라이언트 화면 ("다른 기기에 연결")
진입 시 목적을 두 개의 명확한 카드로 고른다:
1. **데이터 없이 바로 대화하기** (모드 B)
   - QR 스캔(Android 카메라 / 파일) 또는 주소+6자리 코드 입력 → 연결 성공 시 즉시 호스트의 이야기 목록으로 전환.
   - 이전에 페어링한 호스트 목록이 저장되어 있어 다음에는 탭 한 번으로 재연결.
   - 상단 배너에서 언제든 `[로컬로 돌아가기]` 1클릭 복귀.
2. **데이터 옮기기 / 받기** (모드 A)
   - 보내기 기기에서 QR 표시 → 받는 기기에서 스캔 → 호스트 요약(이야기 N개·인물 N명·이미지 용량) 확인 → `병합` / `교체` 선택(+ 선택적 API 키 이관 토글, 기본 OFF) → 실시간 진행률(DB / 이미지 M/N장) 및 끊김 시 이어받기.

---

## 7. 크레이트·파일 배치 계획

```text
crates/
└── link-core/                    # 신규 순수 Rust 크레이트 (네트워크·보안·프로토콜)
    ├── src/lib.rs
    ├── src/identity.rs           # Ed25519 신원키, 자체 서명 TLS 인증서, 지문 핀닝
    ├── src/pairing.rs            # 1회용 페어링 세션, 6자리 코드, 레이트 리밋, 토큰 해시
    ├── src/policy.rs             # 원격 RPC Allowlist & 역할별 권한 검사(chat/manage/transfer)
    └── src/protocol.rs           # RPC/SSE/Transfer/Sync DTO

src-tauri/src/
└── device_link/                  # 호스트 서버 + 클라이언트 Rust 프록시
    ├── mod.rs                    # 서버 생명주기, AppState 연동
    ├── server.rs                 # axum + rustls TLS 서버, SSE 브로드캐스트, dist/ 서빙
    ├── rpc.rs                    # Allowlist 통과 커맨드 디스패치
    ├── transfer.rs               # SCBK v2 스트리밍 송수신 + 블롭 차분/이어받기
    ├── client.rs                 # 앱-투-앱 Rust TLS 핀닝 프록시 (Android/PC 클라이언트)
    └── lan_target.rs             # Phase 4: SyncTarget 구현체 (LanPeerTarget)

src-tauri/src/ipc/
├── link_contract.rs              # device_link_* IPC 계약 (specta)
└── link_commands.rs              # 호스트 시작/중지, 페어링 생성/취소, 클라이언트 프록시

src/
├── lib/ipc/remoteTransport.ts    # createRemoteHttpTransport & createRemoteProxyTransport
├── app/link.svelte.ts            # 원격 연결 상태, 재연결, 로컬↔원격 전환 제어
└── pages/settings/
    ├── DeviceLinkSection.svelte  # 호스트/클라이언트 설정 화면
    ├── PairDialog.svelte         # QR·6자리 코드 페어링 다이얼로그
    └── TransferDialog.svelte     # 모드 A 이전 진행률·이어받기 다이얼로그
```

### 신규 의존성 검토 (Android arm64 호환 포함)
- `axum` (0.7/0.8) + `tokio-rustls` + `rcgen` (자체 서명 TLS 인증서 생성) + `ed25519-dalek` (또는 기존 `rand`/`sha2`/`chacha20poly1305` 조합): 모두 순수 Rust(`rustls-tls`, OpenSSL NDK 의존 없음)로 Windows 및 Android arm64 크로스 컴파일에 안전하다.
- QR 생성(프런트 SVG 렌더링): 경량 순수 TS QR 생성기 또는 SVG 매트릭스 생성으로 외부 네트워크 의존 0.

---

## 8. 단계별 구현 로드맵 및 공수 추정

| 단계 | 범위 | 완료 기준 (DoD) | 추정 |
|---|---|---|---|
| **Phase 1: 페어링·TLS·호스트 서버 토대** | `crates/link-core`, `device_link/{mod,server,client}.rs`, 페어링 IPC·UI | QR/6자리 코드 페어링, 5회 실패 잠금, TLS 지문 핀닝, 연결 기기 목록·즉시 폐기 동작 | 4~6일 |
| **Phase 2: 모드 A — 직접 데이터 이전** | `transfer.rs`, SCBK v2 스트리밍 송수신, 블롭 차분/이어받기, `TransferDialog.svelte` | PC ↔ Android 간 500MB+ 데이터 이전(병합/교체), 중간 끊김 후 이어받기, 실패 시 라이브 DB 무변경, 스크립트 미승인 유지 | 5~7일 |
| **Phase 3: 모드 B — 앱-투-앱 무이전 원격 대화** | `rpc.rs`, SSE 브로드캐스트, 블롭 바이너리 스트림, `remoteTransport.ts`, Allowlist 게이트, 상단 연결 배너 | Android 앱이 데이터 복사 0바이트로 PC 이야기 열람·스트리밍 대화·상태창·기억·폰 사용, PC+폰 동시 실시간 갱신, 위험 커맨드 6종 차단 | 7~10일 |
| **Phase 4: 브라우저 접속 & LAN 직접 동기화** | 호스트 정적 `dist/` 서빙 + 브라우저 로그인, `htmlViewV1` 원격 프록시, `LanPeerTarget`, 선택적 mDNS | 앱 미설치 스마트폰 브라우저에서 바로 대화, 클라우드 없는 LAN 증분 동기화 및 충돌 분기 검증 | 5~8일 |

---

## 9. 필수 검증 및 회귀 테스트 매트릭스

| 영역 | 검증 항목 | 기대 결과 |
|---|---|---|
| **보안·인증** | 잘못된 TLS 지문(MITM 시뮬레이션), 만료된 페어링 코드, 5회 오입력, 폐기된 토큰 재요청 | 연결/요청 100% 거부, 열린 SSE 즉시 종료 |
| **권한 격리** | `chat` 역할 원격 클라이언트가 `data_reset_all_v1`, `backup_restore_v1`, `provider_set_secret_v1`, `user_script_set_approval_v1`, `sync_configure_v1` 호출 | 모두 `403 / FORBIDDEN` 거부, 호스트 상태 0 변경 |
| **가시성·프라이버시** | 원격 `/link/v1/blobs/{sha}`로 비공개 DM·다른 페르소나 블롭 직접 요청 | `blob_visibility` 검증으로 차단 |
| **모드 A 정합성** | 500MB+ 이전 중 네트워크 차단 후 재시도, 손상된 블롭 해시 변조 | 이미 받은 블롭 건너뛰고 이어받기 성공, 변조 시 롤백 및 라이브 DB 무변경 |
| **모드 B 동시성** | PC와 폰 동시 접속 중 한쪽에서 생성 스트리밍, 다른 쪽에서 페르소나 변경 | 스트리밍 양쪽 실시간 표시, 페르소나 변경 시 `STALE_VISIBILITY_EPOCH` 펜싱 + 자동 재동기화 |
| **실기기 검증** | Windows PC 호스트 ↔ Android arm64 실기기 (Wi-Fi + Tailscale + 화면 잠금/복귀) | Tauri CSP 위반 0건, 크래시 0건, 재연결 후 초안 보존 및 응답 이어 보기 성공 |

---

## 10. 착수 전 확인 사항

1. **1차 우선순위**: 모드 A(데이터 이전)와 모드 B(무이전 원격 대화) 중 어느 쪽을 먼저 체감하고 싶은지에 따라 Phase 2와 Phase 3의 순서를 맞바꿀 수 있다(Phase 1 토대는 공통).
2. **브라우저 접속(앱 미설치) 필요 여부**: Android 앱-투-앱만으로 충분하면 Phase 4의 브라우저 정적 서빙과 자체 서명 HTTPS 경고 안내 UX를 뒤로 미루고 앱-투-앱 핀닝 UX에 집중할 수 있다.
3. **API 키 이전 기본값**: 보안상 기본 OFF(호스트에서 명시적 허용 시에만 일회성 E2EE 이관)를 권장한다.
