# 기기 연결(Device Link) 구현 기획안 — 데이터 이전 & 무이전 원격 대화

- **작성일**: 2026-12-28
- **대상**: Sandcastle v3 (Windows 데스크톱 · Android 앱 · 모바일/PC 브라우저)
- **관련 문서**: [백엔드 명세](v3-backend-spec.md), [출시 계획](v3-release.md), [사용자 스크립트](user-scripts.md)
- **상태**: 아키텍처·보안 감사 반영 완료 — 구현 승인 대기

---

## 1. 목적과 사용자 시나리오

현재 Sandcastle v3는 **폴더/Google Drive 기반 E2EE 동기화(`crates/sync-core`)**와 **`.scbackup` 파일 백업/복원(`backup.rs`)**을 제공한다. 그러나 두 가지 일상 시나리오에서 번거로움이 남는다.

1. **클라우드나 파일 복사 없이 기기 간 직접 데이터 이전**: 새 폰이나 보조 PC에 수 GB의 이야기·캐릭터·이미지를 옮기려고 구글 드라이브 OAuth를 설정하거나 `.scbackup` 파일을 USB/메신저로 옮기는 과정이 무겁다.
2. **데이터를 옮기지 않고 바로 이어서 대화(무이전 원격 대화)**: 집 PC에 모든 이야기·고해상도 이미지·API 키가 이미 들어 있을 때, 폰 저장 공간을 차지하거나 데이터를 복사·동기화하지 않고도 같은 Wi-Fi(또는 Tailscale 같은 개인 VPN)에서 PC를 호스트 삼아 바로 대화를 이어 가고 싶다.

이 기획안은 **하나의 안전한 기기 페어링·연결 계층** 위에서 두 모드를 함께 제공한다.

| 모드 | 핵심 동작 | 대상 기기 저장량 | 대표 상황 |
|---|---|---|---|
| **모드 A: 데이터 옮기기** | 호스트 ↔ 클라이언트 간 암호화 SCBK v2 스냅샷 단일 아카이브를 HTTP `Range` 이어받기/이어올리기로 직접 이전(병합/교체) + Phase 4 LAN 증분 동기화 | 전체 데이터 저장 (오프라인 독립 사용) | 새 폰으로 이사, PC ↔ 폰 오프라인 병합 |
| **모드 B: 옮기지 않고 바로 대화** | 호스트(PC)의 엔진·DB·API 키를 그대로 두고, 폰(Sandcastle 앱 또는 일반 모바일 브라우저)이 원격 UI로 붙어 실시간 대화 | **0에 가까움** (연결 정보·초안·UI 오버라이드만 임시 보관) | 집에서 침대에 누워 폰으로 PC 이야기 이어 쓰기, 용량 적은 태블릿/임시 기기 |

### 핵심 설계 원칙 (Non-Goals & 불변량)
- **로컬-퍼스트 유지**: 중앙 중계 서버를 운영하지 않는다. 같은 LAN(Wi-Fi) 직접 연결을 기본으로 하며, 집 밖 접속은 사용자의 개인 VPN(Tailscale/WireGuard 등) 호스트 주소를 그대로 지원한다.
- **Phase 1~3 호스트/클라이언트 역할 고정**: Android 백그라운드 제약(Android 14+ Foreground Service 필수)으로 인해 **Phase 1~3에서는 PC(데스크톱)가 항상 HTTPS 호스트, Android는 항상 HTTP 클라이언트**로 동작한다. "폰 → PC 이전"은 폰이 암호화 아카이브를 호스트의 `PUT /link/v1/transfer/archive`로 업로드(오프셋 이어올리기)하는 방식으로 양방향 이전을 모두 지원한다.
- **Tauri CSP 무완화**: Android/PC Tauri 앱의 `tauri.conf.json` CSP(`connect-src 'self' ipc: http://ipc.localhost ...`)를 `*`로 열지 않는다. 앱-투-앱 연결은 클라이언트 내부 Rust 프록시(SPKI 핀닝 + 핸드셰이크 서명 검증)를 거치며, `htmlViewV1`은 앱 클라이언트 로컬에서 직접 처리한다.
- **호스트 보안 경계 유지 (Deny-by-Default + 전수 테스트)**: `specta_builder()`의 약 200개 전체 커맨드를 명시적 정책 테이블로 분류하며, 미분류 커맨드가 1건이라도 있으면 테스트가 실패한다.
- **자동 RPC 재시도 금지**: 유료 LLM 중복 호출을 막기 위해 전송 후 실패한 RPC는 절대 자동 재전송하지 않고 `LINK_AMBIGUOUS`로 보고한 뒤 `task_snapshot_v1`으로 상태를 재확인한다.
- **기존 엔진 100% 재사용**: 모드 A는 기존 `backup::export` / `backup::restore`와 maintenance gate를 그대로 재사용하고, 모드 B는 기존 `TaskTransport`(`src/lib/ipc/transport.ts`)와 `app.state::<AppState>()` 기반 기존 IPC 핸들러를 그대로 재사용한다.

---

## 2. 전체 아키텍처

```text
┌──────────────────────────────────────────────────────────────────────┐
│ 호스트 기기 (Windows PC — Sandcastle 앱, 데이터·API 키 보유)          │
│                                                                      │
│  [Svelte UI] ──(로컬 Tauri IPC)──▶ [AppState / StoryStore / TaskMgr] │
│                                            ▲                         │
│  [DeviceLinkServer (기본 OFF, TLS 1.3)] ───┘                         │
│   ├─ 주 리스너 (https://<선택IP>:<고정포트>)                         │
│   │   ├─ /                           (브라우저용 SPA, asset_resolver)│
│   │   ├─ /link/v1/pair               (QR SPKI / 수동 SPAKE2 페어링)  │
│   │   ├─ /link/v1/transfer/session   (모드 A: SCBK v2 스냅샷 생성)   │
│   │   ├─ /link/v1/transfer/archive   (모드 A: GET/PUT HTTP Range)    │
│   │   ├─ /link/v1/transfer/secrets/* (모드 A: 1회용 60초 키 그랜트)  │
│   │   ├─ /link/v1/sync/*             (Phase 4: LAN 메일박스 동기화)  │
│   │   ├─ /link/v1/rpc/{cmd}          (모드 B: 전수 Allowlist RPC)    │
│   │   └─ /link/v1/events             (모드 B: away::Sink SSE 푸시)   │
│   └─ 격리 리스너 (https://<선택IP>:<viewPort>, 동일 TLS 키)          │
│       └─ /{id}                       (브라우저 전용 htmlViewV1 오리진)│
└────────────────────────────────▲─────────────────────────────────────┘
                                 │  LAN Wi-Fi / Tailscale (TLS 1.3)
          ┌──────────────────────┴──────────────────────┐
          │                                             │
┌─────────▼───────────────────────┐   ┌─────────────────▼────────────────┐
│ 클라이언트 1: Sandcastle 앱      │   │ 클라이언트 2: 모바일/PC 브라우저   │
│ (Android / 보조 PC)              │   │ (앱 미설치 — 모드 B `chat` 전용) │
│ - Rust LinkProxy (SPKI 핀닝)     │   │ - __Host- 쿠키 + CSRF 헤더 인증   │
│ - Tauri CSP 변경 0건             │   │ - <meta name="sandcastle-link">  │
│ - htmlViewV1 클라이언트 로컬 실행 │   │ - htmlViewV1 :viewPort 별도 오리진│
│ - 모드 A(송/수신) & 모드 B(대화)  │   │ - 호스트 승인 모달(UA+IP) 필수    │
└─────────────────────────────────┘   └──────────────────────────────────┘
```

### 왜 `TaskTransport` 덕분에 모드 B가 깔끔한가
현재 [main.ts](file:///c:/Users/dilly311/Documents/Github/sandcastle/src/main.ts)와 [state.svelte.ts](file:///c:/Users/dilly311/Documents/Github/sandcastle/src/app/state.svelte.ts)를 보면, Sandcastle의 전체 Svelte 앱(`createApp(transport)`)은 오직 [transport.ts](file:///c:/Users/dilly311/Documents/Github/sandcastle/src/lib/ipc/transport.ts)의 `TaskTransport` 인터페이스를 통해서만 백엔드와 통신한다.
`export-bindings`가 커맨드 메타데이터 테이블(`camelName → [snake_cmd, argNames[]]`)을 함께 생성하면, `remoteTransport.ts`의 `Proxy`가 약 200개 전체 커맨드를 일괄 위임하므로 화면 코드를 거의 건드리지 않고도 로컬 ↔ 원격 전환이 가능하다.

---

## 3. 공통 연결·페어링·보안 계층

### 3.1 호스트 서버 생명주기 및 네트워크 바인딩
- **기본 상태: OFF**. 사용자가 `설정 → 기기 연결`에서 스위치를 켤 때만 리스너를 시작한다.
- **선택적 인터페이스 바인딩**: `0.0.0.0` 와일드카드 대신 사용자가 선택한 **특정 사설 IPv4/IPv6 또는 Tailscale IP(`100.x.y.z`)**에만 바인딩한다.
- **Windows 공용 네트워크 차단**: Windows 활성 네트워크 프로필이 `Public(공용)`이면 서버 시작을 거부하고 개인 네트워크 또는 Tailscale 전환을 안내한다.
- **고정 포트 영속화**: 브라우저 클라이언트의 `localStorage` 오리진이 재시작마다 바뀌지 않도록 호스트 주 포트(`:port`)와 격리 뷰 포트(`:viewPort`)를 설정에 영속 저장한다(충돌 시에만 재할당 안내).
- **Windows 방화벽 안내**: 최초 리슨 시 Defender 방화벽 팝업이 거부되면 수신이 무응답 실패한다. 서버 시작 후 30초간 수신 연결이 0건이면 "연결이 안 되나요? Windows 방화벽에서 Sandcastle 허용을 확인하세요" 안내를 표시한다(`netsh` 등 관리자 권한 명령은 실행하지 않는다).
- 앱 종료 시 자동 중지(기본 ON).

### 3.2 전송 암호화·키 보관·SPKI 핀닝
- **단일 신원키**: 별도 Ed25519 키(`ed25519-dalek`)를 두지 않고 **TLS 키쌍 자체를 호스트 신원키**로 사용한다.
- **비밀 저장소 분리 (평문 파일 금지)**:
  - 호스트 TLS 개인키와 클라이언트 측 `link_token`은 기존 `provider_core::PlatformSecretStore`(OS 키체인)에 저장한다.
  - 페어링된 피어 목록(`SHA-256(link_token)` 해시, 기기명, 역할, 마지막 접속 시각 — 최소 1분 간격 갱신)만 `app_data_dir/device_link_peers.json`에 저장한다. `story.db` 외부이므로 백업·동기화에서 자동 제외되며 `data_reset` 시 삭제된다. 토큰 해시는 상수 시간(constant-time) 비교한다.
- **SPKI SHA-256 핀닝 & 인증서 재발급**:
  - 인증서 전체 해시가 아니라 **SPKI(SubjectPublicKeyInfo) SHA-256**(32바이트 전체)을 핀닝한다.
  - 인증서는 장기 유효기간(예: 5년)으로 발급하며 LAN IP 변경 등으로 SAN을 갱신해 재발급할 때도 **동일 TLS 키쌍을 재사용**한다. 따라서 앱 클라이언트의 SPKI 핀은 깨지지 않는다(브라우저 인증서 예외는 인증서 단위이므로 재발급 시 브라우저만 재허용 필요함을 UI에 명시).
- **TLS 핸드셰이크 서명 검증 필수**:
  - 커스텀 rustls `ServerCertVerifier`는 서버 인증서의 SPKI SHA-256 일치 여부만 확인하고 끝내서는 안 된다(공개 인증서 재전송 공격 방지).
  - 반드시 `verify_tls12_signature` / `verify_tls13_signature`를 `rustls::crypto::verify_tls1{2,3}_signature(..., &provider.signature_verification_algorithms)`로 위임 호출해 서버가 실제 개인키를 보유함을 검증한다(SAN/호스트명 검증은 생략).
  - 클라이언트 `reqwest::ClientBuilder::use_preconfigured_tls`에 주입한다.

### 3.3 페어링 프로토콜 (QR SPKI / 수동 SPAKE2 / 브라우저 `#fragment`)
> **보안 원칙**: 6자리 인증서 지문 대조(~20비트 엔트로피, 수 초 내 충돌 생성 가능)는 보안 통제가 아니므로 사용하지 않는다.

- **세션 제약**: 호스트당 동시 활성 페어링 세션은 **최대 1개**(세션이 열려 있지 않을 때 `POST /link/v1/pair`는 `404`). 유효 시간 3분, 1회 성공 또는 **세션당 5회 오입력** 시 즉시 폐기. 등록 가능 피어는 최대 8대. 발급되는 `link_token`은 32바이트 CSPRNG 난수.
- **경로 1 — 앱 QR 스캔 (Android ↔ PC)**:
  - QR 페이로드(`sandcastle-link://v1?...`): `{ hostName, addresses, port, spkiSha256 (전체 32B), pairingId, oneTimeCode, defaultRole }`.
  - 클라이언트가 `spkiSha256`으로 SPKI 핀닝 TLS 연결을 맺은 뒤 `POST /link/v1/pair`를 호출한다. (Android 앱은 `tauri-plugin-barcode-scanner` + 카메라 권한 사용).
- **경로 2 — 수동 `IP:포트` + 6자리 코드 입력 (PC 클라이언트 등)**:
  - 사전 핀닝된 SPKI가 없으므로 LAN MITM 릴레이를 차단하기 위해 **`spake2`(RustCrypto 순수 Rust)** PAKE를 필수 수행한다.
  - 양측은 6자리 코드를 비밀번호로 공유키 `K`를 도출한 뒤 `HMAC(K, "client"|"host" || observed_spki_sha256)` 채널 바인딩으로 자신이 본 TLS SPKI 해시를 상호 검증한다. MITM 공격자는 세션당 단 1회 온라인 추측 기회만 가지며 릴레이가 원천 차단된다.
- **경로 3 — 일반 모바일/PC 브라우저 접속**:
  - 브라우저용 QR URL은 **`https://<IP>:<port>/#p=<pairingId>.<oneTimeCode>`** 형식을 사용한다. URL `#fragment`는 서버 요청·접속 로그·`Referer`에 전송되지 않으며, 프런트 JS가 읽은 직후 `history.replaceState`로 주소창에서 제거한다. 토큰·코드는 절대 URL 쿼리 스트링에 넣지 않는다.
  - **TOFU 한계 명시 및 호스트 승인 모달**: 자체 서명 인증서를 쓰는 일반 브라우저는 최초 1회 접속 시 능동 LAN MITM을 브라우저 내부에서 탐지할 수 없다(TOFU). 이를 보완하기 위해 브라우저 페어링 완료 전 **호스트 화면에 승인 모달(요청 브라우저의 User-Agent + IP 표시)**을 띄워 사용자가 명시 확인하도록 하며, 공용망·원격지에서의 실질적 보호를 위해 **Tailscale HTTPS(`tailscale cert`)** 사용을 문서와 UI에서 권장한다.

### 3.4 브라우저 인증·CSRF·Origin·Host 방어 규약
- **브라우저 세션 인증**:
  - 페어링 승인 시 호스트는 `__Host-sc_link` 쿠키(`Secure; HttpOnly; SameSite=Strict; Path=/`)를 발급하고, 응답 바디로 1회성 CSRF 토큰을 반환한다(JS 메모리/`sessionStorage`에만 보관, 쿠키 값과 분리).
  - 모든 브라우저 `POST` 요청은 **`X-Sandcastle-Link: <csrf>`** 헤더가 필수다.
- **모든 요청에 적용되는 서버 방어 검사**:
  1. `Host` 헤더가 호스트의 바인딩 허용 주소 목록에 포함되는지 검증(DNS 리바인딩 차단).
  2. 모든 `POST` 및 SSE(`/link/v1/events`) 요청에서 `Origin` 헤더가 `https://<Host>`와 정확히 일치하는지 검증.
  3. `Sec-Fetch-Site: cross-site` 요청 즉시 거부.
  4. CORS 응답 헤더(`Access-Control-Allow-*`)를 일절 발행하지 않는다.
  5. `POST /link/v1/rpc/*`는 `Content-Type: application/json` 필수.
- **엔드포인트별 인증 매트릭스**:

| 엔드포인트 | 허용 인증 방식 | 최대 역할 | 비고 |
|---|---|---|---|
| `/link/v1/rpc/*`, `/link/v1/events` | Bearer (앱) 또는 `__Host-sc_link` 쿠키 + CSRF (브라우저) | 앱: `chat`/`manage` · **브라우저: `chat` 상한 고정** | 브라우저 `Origin`/`Host`/`Sec-Fetch-Site` 검증 |
| `/link/v1/transfer/*`, `/link/v1/transfer/secrets/*`, `/link/v1/sync/*` | **Bearer + SPKI 핀닝 앱 클라이언트 전용** | `transfer_only` / `manage` | 쿠키 인증 절대 불가 |
| `https://<Host>:<viewPort>/{id}` | 피어별 단기 capability URL (쿠키 미사용) | `chat`+ | 별도 오리진 + `sandbox allow-scripts` CSP |

- **즉시 폐기(Revoke)**: 호스트 UI에서 특정 기기를 폐기하면 해당 피어의 토큰 해시 삭제와 동시에 열려 있는 SSE 스트림, 진행 중인 아카이브 전송, 미청구 비밀 그랜트를 즉시 종료·무효화한다.

---

## 4. 모드 A — 데이터 옮기기 (Direct Transfer & LAN Sync)

### 4.1 1회성 직접 이전 (기존 `backup.rs` 100% 재사용 + HTTP `Range` 이어받기)
기존 `crates/sync-core/src/backup.rs`의 실제 제약에 맞춰 포맷 변형 없이 100% 재사용한다:
- `backup::snapshot`은 `execute_control_write`(쓰기 액터)에서 JSONL을 `data_dir/.backup-*.tmp`에 스풀하고, `backup::export`는 이후 블롭을 읽어 `data_dir` 외부의 seekable 파일(`fs_confined::write_external_stream`)로 기록한다.
- `backup::read`/`decode_v2`는 전체 블롭이 포함된 seekable `File`과 `v2_payload_digest`를 요구한다.

따라서 Phase 2에서는 별도 DB/블롭 분할 엔드포인트 대신 **호스트가 암호화 SCBK v2 단일 아카이브를 생성해 불변 스냅샷으로 고정하고, HTTP `Range` 바이트 오프셋으로 이어받기/이어올리기**하는 단순하고 무결한 구조를 채택한다.

#### PC → Android 전송 흐름 (다운로드)
1. **스냅샷 세션 생성 (`POST /link/v1/transfer/session`)**:
   - 호스트가 기존 `phase6_commands::export`를 호출해 `app_cache_dir/device_link/outbox/<sessionId>.scbk`에 일회성 랜덤 32바이트(base64) 암호문으로 암호화된 SCBK v2 아카이브를 생성한다.
   - **이 단일 파일 자체가 핀닝된 불변 스냅샷**이므로, 전송 도중 호스트 DB가 변경되거나 블롭이 삭제되어도 manifest-블롭 불일치(TOCTOU)가 원천적으로 발생하지 않는다.
   - 스냅샷 JSONL 스풀 동안 호스트 쓰기가 잠시 대기하므로(기존 백업과 동일), UI에 `"전송 스냅샷 준비 중…"` 단계를 표시한다.
   - 호스트는 manifest 요약(이야기·인물·사건·블롭 수), `byte_len`, `archive_sha256`, 일회성 `passphrase`를 인증된 핀닝 TLS 채널로 반환한다(양쪽 디스크 모두 암호화 상태 유지).
2. **수신 기기 여유 공간 검증 및 방식 선택**:
   - 아카이브 파일 + 스테이징 블롭 + 복원 전 DB 사본(`vacuum_into`)을 고려해 최소 **`2 × byte_len + 현재 DB 크기`** 이상의 여유 공간을 사전 확인한다.
   - 사용자가 **병합(`merge`)** 또는 **교체(`replace`, 2차 확인)**를 선택한다.
3. **바이트 이어받기 (`GET /link/v1/transfer/archive`)**:
   - 클라이언트가 `app_cache_dir/device_link/inbox/<sessionId>.scbk`에 저장하며, Wi-Fi가 끊겨도 현재 파일 크기를 기준으로 **`Range: bytes=<offset>-`** + **`If-Range: "<archive_sha256>"`** 헤더를 보내 중단 지점부터 즉시 이어받는다.
   - 수신 완료 후 `archive_sha256` 전체 해시를 검증한다.
4. **원자적 복원**:
   - 수신 기기가 기존 `phase6_commands::restore()`를 inbox 파일 경로로 호출한다.
   - 기존 안전장치가 100% 그대로 동작한다: **maintenance gate, `RESTORE_BLOCKED_ACTIVE_TASKS` 검사, 복원 전 `vacuum_into` 백업, `bump_visibility_epoch`, `restore_generation` 갱신, 수신 기기 `device_id` 보존, 스토리 자동 스크립트 미승인(비활성) 상태 유지**. 실패·취소 시 라이브 DB는 단 1바이트도 변경되지 않는다.
5. **임시 파일 정리**:
   - 전송 완료, 피어 폐기, 앱 재시작 시(및 최대 24시간 TTL 만료 시) outbox/inbox 임시 `.scbk` 파일을 즉시 삭제한다.

#### Android → PC 전송 흐름 (업로드, Phase 1~3 Android 클라이언트 원칙)
- Android가 백그라운드 HTTP 서버를 열지 않고도 폰 → PC 이전이 가능하도록, Android 앱이 로컬 `app_cache_dir/device_link/outbox/<sessionId>.scbk`에 암호화 SCBK v2를 생성한 뒤 PC 호스트의 **`PUT /link/v1/transfer/archive`**(`Content-Range` / 오프셋 이어올리기)로 업로드한다. 업로드 및 `archive_sha256` 검증 완료 후 PC 호스트가 `phase6_commands::restore()`를 실행한다.

### 4.2 민감 데이터(API 키) 및 비민감 앱 설정 이관 정책
- **API 키 / 공급자 비밀 — 기본 OFF + 1회용 60초 그랜트**:
  - `replace` 복원은 보안상 모든 공급자 프로필의 `secret_ref = NULL, enabled = 0`으로 초기화하므로(`restore.rs`), 키 이관은 반드시 **`restore()` 완료 이후**에 별도 단계로 실행한다.
  - 흐름:
    1. 사용자가 이전 화면에서 "공급자 API 키도 함께 옮기기"(기본 OFF)를 켠 경우, 복원 완료 후 클라이언트가 `POST /link/v1/transfer/secrets/request { sessionId, profileIds }`를 보낸다.
    2. **호스트 승인 모달**에 요청 기기명, 대상 프로필 이름, 각 프로필의 바인딩된 엔드포인트(`secret_bound_target`)를 명시하고 사용자의 1회 승인을 받는다.
    3. 승인 시 호스트는 단기 그랜트 `{ grantId, peerId, sessionId, profileId → secret_bound_target 스냅샷, exp = 60s, used = false }`를 메모리에 생성한다.
    4. 클라이언트가 동일 피어 토큰·SPKI 핀닝 TLS로 `POST /link/v1/transfer/secrets/claim { grantId }`를 호출하면, 호스트는 `used`를 **원자적 CAS(compare-and-swap)**로 소비하고 각 프로필의 현재 `secret_bound_target`이 승인 시점 스냅샷과 일치하는지 재검증한 뒤 비밀을 반환한다(중복 청구·만료·타깃 변경·피어 폐기 시 즉시 거부; 브라우저 절대 불가).
    5. 수신 기기는 로컬 DB에 동일 ID와 동일 정규화 `provider_kind:base`를 가진 프로필이 존재할 때만 로컬 `SecretStore`에 기록한다(비밀 페이로드로 프로필을 신규 생성하지 않는다).
- **비민감 앱 설정(`AppSettingsV1`, SCBK 외부 파일 서비스)**:
  - 선택 이관(opt-in): `utility_prompts`, `memory_*`, `chapter_recent`, `media`, `story_cards`, `external_media`, `delete_permanently`, 그리고 복원 후 해당 프로필이 존재하는 경우에 한해 `default_profile_id`/`default_model`.
  - 절대 이관 금지: `window_frame`, `notify_settings.json`. `proactive_poll_interval_secs`는 사용자 선택(기본 OFF).

### 4.3 LAN 직접 증분 동기화 (Phase 4 확장)
- 기존 `sync_device_config`는 단일 `target_kind`만 보관하므로, 호스트가 이미 Google Drive와 동기화 중인 상태와 충돌하지 않도록 **호스트가 LAN 메일박스 디렉터리를 제공하고 호스트 자신도 해당 디렉터리의 `FolderTarget`으로 동기화하며, 클라이언트의 `LanPeerTarget`이 `/link/v1/sync/*`를 통해 `FolderTarget`을 원격 프록시**하는 구조로 설계한다.
- `put_bytes_if_absent`는 서버 측에서 `OpenOptions::create_new(true)`로 원자적 생성을 보장한다.
- 기존 `sync-core`의 E2EE(`SCE2`), 충돌 자동 분기(`auto_fork`), 블롭 복구(중복 전송 제거)를 그대로 재사용한다. (Google Drive + LAN 동시 이중 타깃은 Phase 4 범위에서 명시적으로 제외한다.)

---

## 5. 모드 B — 데이터를 옮기지 않고 바로 대화하기 (Remote Companion)

### 5.1 동작 모델, `main.ts` 원격 감지 및 SPA 서빙
- 클라이언트는 로컬 SQLite DB나 이미지 블롭을 **전혀 복사하지 않는다**.
- **명시적 원격 감지 (`main.ts` 수정 필수)**:
  - 현재 `main.ts`는 `!isTauri()`일 때 `createMockTransport()`를 부팅하므로, 그대로 두면 호스트가 서빙한 브라우저가 가짜 데이터(Mock)로 부팅된다.
  - 호스트가 서빙하는 `index.html`에 `<meta name="sandcastle-link" content="v1">`을 주입하고, `main.ts`가 이를 최우선으로 감지해 `createRemoteHttpTransport()`를 장착한다(`!isTauri()` Mock 폴백보다 앞선다).
- **생성형 커맨드 테이블 기반 `remoteTransport.ts`**:
  - `export-bindings`가 TypeScript 바인딩과 함께 커맨드 메타데이터 테이블(`camelName → [snake_cmd, argNames[]]`)을 생성한다(기존 `committed_bindings_match_exported_contract` 드리프트 테스트로 보호).
  - `remoteTransport.ts`는 이 테이블을 감싸는 `Proxy`로 약 200개 전체 커맨드를 `{ argName: value }` JSON 바디의 `POST /link/v1/rpc/{snake_cmd}`로 일괄 매핑한다.
- **앱 클라이언트 vs 브라우저 클라이언트**:
  - **Sandcastle 앱 클라이언트(Android / 보조 PC)**: 원격 연결 시 로컬 `AppState`는 보존한 채 `transport`를 `createRemoteProxyTransport(peerId)`로 교체한다. `transport.window`는 로컬 구현을 유지하며 `LocalOnClient` 커맨드는 로컬로 라우팅한다. SSE는 클라이언트 Rust가 수신해 로컬 Tauri 이벤트 `link://task-event`로 재발행한다.
  - **웹 브라우저 클라이언트(앱 미설치)**: 호스트가 **`/`**(Vite 절대 경로 `/assets/...` 및 해시 라우터 호환, `/app/*` 아님)에서 내장 SPA를 서빙한다. 프로덕션 빌드는 `app.asset_resolver()`, `tauri dev`에서는 `cfg(dev)` 폴백(`../dist` 또는 `localhost:1420` 프록시)을 사용한다.
- **호스트 자체 보안 응답 헤더 (SPA & API)**:
  - SPA용 `Content-Security-Policy` (Tauri의 `ipc:`/`ws://localhost:1420`을 그대로 쓰지 않고 호스트 전용 정책 적용):
    ```text
    default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline';
    img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data: blob:;
    connect-src 'self'; frame-src https://<Host>:<viewPort>;
    frame-ancestors 'none'; object-src 'none'; base-uri 'self'; form-action 'none'
    ```
  - 공통 헤더: `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, 모든 API 응답에 `Cache-Control: no-store`.
- 원격 모드 중에는 화면 상단에 **"OO PC에 연결됨 · 데이터 저장 안 함 · [연결 끊기]"** 배너를 항상 표시한다.

### 5.2 원격 프로토콜, 백엔드 디스패치 및 `htmlViewV1` 격리
- **백엔드 RPC 디스패치 (`Arc<AppState>` 리팩터링 불필요)**:
  - `tauri::Manager::state::<AppState>()`가 실제 `State<'_, AppState>`를 반환하고 `AppHandle`은 `Clone`이므로, 생성형 `match` 라우터(`src-tauri/src/device_link/rpc.rs`)가 **역할·정책 검사 → 명명 인자 역직렬화 → 기존 `#[tauri::command]` 함수 직접 호출** 구조로 동작한다.
  - RPC 안전 한도: 요청 바디 상한 **2 MiB**(`file_stage` 768 KiB 청크 수용), 피어당 동시 처리 상한 **8건**, HTTP 타임아웃 **120초**(장기 작업은 비동기 Task).
- **SSE 이벤트 팬아웃 (`away::Sink` 내부 브로드캐스트)**:
  - `away::Sink::emit` (`away.rs`, `from_event_seen` 직후) 내부에 바운드 `tokio::sync::broadcast::Sender<TaskEventV1>`를 추가해 로컬 창·백그라운드 엔진·모든 원격 SSE 클라이언트에 동일 이벤트를 팬아웃한다.
  - `?sinceRevision` 파라미터는 두지 않는다(TaskManager는 리플레이를 지원하지 않으며, 기존 `taskStore.svelte.ts`가 선구독 후 `resync()`를 수행한다). `broadcast::RecvError::Lagged` 시 서버가 스트림을 닫아 클라이언트가 재연결 후 `tasks.resync()` + 타임라인 재조회를 수행한다.
  - `notify:open`은 원격에 전달하지 않는다. `ArchiveProgressV1`은 해당 작업을 시작한 피어에게만 전달하며 비-`manage` 피어에는 호스트 절대 경로(`path`)를 제거한다.
- **이미지·오디오(블롭) 전송**:
  - 기존 `src/app/pictures.ts`와 `src/app/speech.svelte.ts`는 `blob_get_v1` / `speech_v1`의 base64 결과를 `blob:` URL로 변환해 사용하므로 **Phase 3에서는 기존 RPC 경유를 그대로 유지**한다(앱 WebView CSP `img-src 'self' data: blob:` 변경 0건).
  - 참고: 기존 `authorize_blob_read`는 스토리 지식/페르소나 가시성 필터이며(스크립트 미설치·그랜트 부재 시 통과) 보안 경계가 아니다. 실제 접근 제어 경계는 **피어 인증 + 역할 정책**이다. (향후 별도 바이너리 `/blobs/{sha}` 최적화 도입 시에도 쿠키 필수 + `Cross-Origin-Resource-Policy: same-origin`을 강제한다.)
- **`htmlViewV1` 교차 오리진 격리 (P0 보안 규약)**:
  1. `html_view::answer` 응답 CSP에 **`sandbox allow-scripts`**와 `frame-ancestors`(로컬 Tauri는 앱 오리진, 브라우저 원격은 `https://<Host>`)를 추가한다. 이로써 `/htmlview/{id}` URL이 새 탭(top-level)으로 직접 열리더라도 무조건 opaque origin으로 격리되어 앱 오리진 HTML 인젝션이 원천 차단된다.
  2. **앱 클라이언트**: `html_view_v1`은 `LocalOnClient`로 분류해 호스트에 보내지 않고 클라이언트 자체 `html_view` 레지스트리에 직접 등록한다(순수 함수, WebView CSP 변경 0건).
  3. **브라우저 클라이언트**: 호스트가 **두 번째 리스너 포트(`https://<Host>:<viewPort>/{id}`, 동일 TLS 키)**에서 `htmlview`를 서빙해 SPA와 **완전히 분리된 오리진**을 보장한다(Tauri의 `htmlview.localhost`와 동등). 쿠키를 요구하지 않는 피어별 단기 capability URL과 **피어별 페이지/용량 쿼터**를 적용해 원격 피어가 호스트의 전역 64×2MiB 링을 고갈시키지 못하게 한다.

### 5.3 원격 권한 모델 — 전수 분류 + Exhaustiveness 테스트 (Deny-by-Default)
`crates/link-core/src/policy.rs`는 `specta_builder()`에 등록된 **모든 커맨드(약 200개)**를 명시적 `match`로 분류하며, 기본값은 **거부(`HostOnly`)**다. **단위 테스트가 `specta_builder()` 전체 커맨드 목록과 `policy.rs`를 대조해 미분류 커맨드가 1건이라도 있으면 빌드를 실패시킨다.**

| 등급 | 대표 커맨드 및 적용 규칙 | 근거 |
|---|---|---|
| **HostOnly (원격 영구 차단)** | `provider_set_secret_v1`, `provider_upsert_profile_v1`, `provider_delete_profile_v1`, `provider_set_budget_policy_v1`, `provider_set_model_price_v1`, `sync_configure_v1`, `sync_start_v1`, `sync_oauth_start_v1`, `sync_oauth_complete_v1`, `backup_export_v1`, `backup_inspect_v1`, `backup_restore_v1`, `data_reset_all_v1`(호스트 프로세스 종료 호출), `user_script_set_approval_v1`, `user_script_upsert_v1`, `user_script_delete_v1`, `user_script_test_run_v1`, `user_script_run_manual_v1`, `notify_set_settings_v1`, `notify_request_permission_v1`, `notify_send_test_v1`, `task_submit_v1`, `diag_tail_v1`, `generate_list_cache_diagnostics_v1`, `device_link_*` | API 키·예산, 호스트 수명주기, 스크립트 코드/승인, OS 권한, 호스트 로그 보호. (`provider_core::upsert_profile`의 `secret_bound_target` 보호가 있으나 이중 방어로 영구 차단 유지) |
| **Manage 전용 (+ 스테이징 경로 강제)** | `tavern_import_archive_v1`, `tavern_export_archive_v1`(임의 `dest_path` 쓰기 차단), `assets_import_zip_v1`, `font_import_v1`, `sticker_pack_import_v1`, `tavern_import_v1`, `tavern_import_chat_jsonl_v1`, 라이브러리·프리셋·로어북·정규식·상태창 템플릿 편집/삭제, `sync_resolve_conflict_v1`, `trash_purge_v1`, `schedule_set_proactive_policy_v1` | 파일 경로를 받는 커맨드는 RPC 레이어에서 반드시 `staged(staging/<peerId>/, path)` 검증 강제. 브라우저는 이 등급 부여 불가(`chat` 상한) |
| **Chat + 피어 격리 스테이징** | `file_stage_v1`, `file_out_v1`, `file_read_v1` | 사진 첨부·대화 내보내기 지원. 기존 전역 `staging/` 대신 **피어별 격리 디렉터리(`staging/<peerId>/`)** 강제(호스트 `DataSection` 백업 등 타 파일 읽기 원천 차단) |
| **Chat + 필드 필터링 / No-Op** | `app_settings_set_v1` (UI 전용 필드 `theme`/`colorMode`/`textLook`/폰트/`windowFrame` 제거, `frame_window` 미호출), `notify_set_focus_v1` (원격에서는 no-op) | 폰의 테마 변경이나 포커스 상태가 PC 창 프레임·테마·알림을 건드리지 않도록 차단 |
| **Chat (기본 허용)** | 이야기·폰·생성·스트리밍·스와이프·편집·분기·검색·기억·상태창·변수·히스토리·TTS·번역·이미지 생성(호스트 예산 한도 내), `slash_execute_v1`, `thread_export_v1`, `tavern_export_chat_jsonl_v1`, `blob_get_v1` | 인메모리 처리·호스트 임의 파일 경로 미접근 확인 완료 |
| **LocalOnClient (호스트 미전송)** | `html_view_v1`(앱 클라이언트), `diag_heartbeat_v1`, `diag_report_frontend_error_v1`(브라우저는 레이트 리밋/크기 제한 또는 드롭), `prompt_formats_v1` | 순수 로컬 처리 또는 호스트 부하/경로 노출 방지 |

### 5.4 동시 접속·정합성·오프라인 복구 및 자동 재시도 금지
1. **동일 세션 공유 모델**:
   - PC와 폰은 별개 다중 사용자가 아니라 **호스트의 동일 세션을 두 화면에서 함께 보는 모델**이다. 호스트의 단일 `StoryDbActor`와 `TaskManager`가 모든 쓰기를 직렬화하며, 한쪽에서 페르소나를 전환하면 `visibilityEpoch`가 증가하고 다른 쪽의 구버전 쓰기는 `STALE_VISIBILITY_EPOCH` 펜싱으로 차단된 뒤 최신 스냅샷을 재동기화한다.
2. **`deviceId` 유지 및 `databaseId` 네임스페이싱**:
   - `later.svelte.ts`의 `ownedHere`가 호스트의 `sync_device_config.device_id`와 비교하므로, 원격 클라이언트에서도 **`clientDeviceId`를 주입하지 않고 호스트의 `deviceId`를 그대로 사용**한다(그래야 폰에서 예약 메시지를 보낼 수 있다).
   - 대신 작성 중 초안(`unsent`), `LAST_STORY`, 읽던 위치(`places.ts`), 클라이언트 로컬 테마/글자 크기 오버라이드는 origin이 아닌 **호스트 `databaseId`** 기반 네임스페이스(`remote:<databaseId>:`)로 `localStorage`에 분리 저장한다.
3. **자동 RPC 재시도 금지 & SSE 재연결**:
   - 지수 백오프(1s → 2s → 5s → 10s) 자동 재연결은 **SSE 스트림(`/link/v1/events`)에만** 적용한다.
   - 전송 후 타임아웃이나 연결 끊김이 발생한 `POST /link/v1/rpc/*` 요청은 `IpcErrorV1` 형태(`code: "LINK_AMBIGUOUS"`, "전송되었을 수 있음")로 반환하고 **절대 자동 재전송하지 않는다**(유료 LLM 중복 호출 방지). UI는 재연결 직후 `task_snapshot_v1` + 타임라인 재조회로 실제 실행 여부를 확인하고 끊긴 사이 호스트에서 완료된 응답을 이어 표시한다.
4. **원격 연결 중 로컬 알림 출처 구분**:
   - 앱 클라이언트가 원격 호스트를 보는 동안에도 클라이언트 로컬 엔진의 예약/백그라운드 알림이 울릴 수 있으므로, 알림에 출처(로컬 기기 / 원격 호스트명)를 구분해 표시한다.

---

## 6. UI / UX 설계

설정 화면(`설정 → 동기화` 옆 또는 하위 섹션 **`기기 연결`**)에 통합한다.

### 6.1 호스트 화면 ("이 기기 연결 허용" — PC)
- **연결 허용 스위치** (기본 OFF) + 바인딩 인터페이스/IP 선택(사설 LAN / Tailscale, 공용 네트워크 시 경고·차단) + 상태 표시(`대기 중 · 192.168.0.12:48210` / `연결됨 1대`).
- **허용 범위 선택**: `대화 전용(추천)` / `편집 포함(앱 전용)` / `데이터 이전 전용`.
- **기기 추가 버튼** → 다이얼로그에 **앱용 QR 코드(SPKI 포함)** + **브라우저용 QR/주소(`#p=...`)** + **수동 입력용 주소·6자리 코드(3분 카운트다운, SPAKE2)** 표시. (6자리 지문 대조 UI 없음)
- **브라우저 신규 접속 승인 모달**: User-Agent와 IP를 표시하고 1회 승인.
- **API 키 이관 승인 모달(모드 A 선택 시)**: 요청 기기명과 프로필명·바인딩 엔드포인트 표시 후 1회 승인(60초 유효).
- **연결된 기기 목록**: 기기 이름, 연결 유형(앱/브라우저), 역할 배지, 마지막 접속 시각, `[연결 끊기]` 버튼.
- **방화벽/인증서 안내**: 시작 후 30초 무응답 시 Windows 방화벽 허용 안내, 인증서 재발급 시 브라우저만 재허용 필요 안내, Tailscale HTTPS 권장 안내.

### 6.2 클라이언트 화면 ("다른 기기에 연결" — Android / 보조 PC)
진입 시 목적을 두 개의 명확한 카드로 고른다:
1. **데이터 없이 바로 대화하기** (모드 B)
   - QR 스캔(Android `tauri-plugin-barcode-scanner`) 또는 수동 `주소:포트` + 6자리 코드(SPAKE2) 입력 → 연결 성공 시 즉시 호스트의 이야기 목록으로 전환.
   - 이전에 페어링한 호스트 목록이 저장되어 있어 다음에는 탭 한 번으로 재연결.
   - 상단 배너에서 언제든 `[로컬로 돌아가기]` 1클릭 복귀.
2. **데이터 옮기기 / 받기** (모드 A)
   - 방향 선택(`이 기기로 받기` / `PC로 보내기`) → 호스트 스냅샷 준비 표시 → 요약(이야기 N개·인물 N명·아카이브 크기·필요 여유 공간 `2× + DB`) 확인 → `병합` / `교체` 선택(+ 선택적 API 키 이관 토글, **기본 OFF** + 선택적 비민감 설정 이관 토글) → 바이트 진행률 및 끊김 시 HTTP `Range` 이어받기/이어올리기.

---

## 7. 크레이트·파일 배치 및 의존성 계획

```text
crates/
└── link-core/                    # 신규 순수 Rust 크레이트 (네트워크·보안·프로토콜)
    ├── src/lib.rs
    ├── src/identity.rs           # TLS 키쌍(키체인), 자체 서명 X.509, SPKI SHA-256 핀닝 + 서명 검증
    ├── src/pairing.rs            # 1회용 페어링 세션(최대 1개/3분/5회), SPAKE2 채널 바인딩, 토큰 해시
    ├── src/policy.rs             # 약 200개 전수 RPC 정책(HostOnly/Manage/Chat/LocalOnClient) + 완전성 테스트
    └── src/protocol.rs           # RPC/SSE/Transfer/SecretsGrant/Sync DTO

src-tauri/src/
└── device_link/                  # 호스트 서버 + 클라이언트 Rust 프록시
    ├── mod.rs                    # 서버 생명주기, Windows 프로필/인터페이스 선택, 피어 저장소
    ├── server.rs                 # axum + tokio-rustls 주 리스너 + :viewPort htmlview 리스너, SPA/CSP, SSE
    ├── rpc.rs                    # 생성형 match 디스패처(app.state 직접 호출), 피어별 staging 격리, 필드 필터
    ├── transfer.rs               # outbox/inbox SCBK v2 + HTTP Range GET/PUT + 60s 1회용 비밀 그랜트
    ├── client.rs                 # 앱-투-앱 Rust SPKI 핀닝 프록시 + SSE→Tauri 이벤트 브리지
    └── lan_target.rs             # Phase 4: FolderTarget 프록시 기반 LanPeerTarget

src-tauri/src/ipc/
├── link_contract.rs              # device_link_* IPC 계약 (specta)
└── link_commands.rs              # 호스트 시작/중지, 페어링·승인 모달, 클라이언트 프록시

src/
├── lib/ipc/remoteTransport.ts    # 생성형 커맨드 테이블 기반 Proxy, no-retry(LINK_AMBIGUOUS), LocalOnClient
├── app/link.svelte.ts            # 원격 연결 상태, SSE 재연결→resync, 로컬↔원격 전환 제어
└── pages/settings/
    ├── DeviceLinkSection.svelte  # 호스트/클라이언트 설정 화면
    ├── PairDialog.svelte         # QR(앱/브라우저)·수동 SPAKE2 페어링 다이얼로그
    └── TransferDialog.svelte     # 모드 A 스냅샷 준비·Range 진행률·이어받기·비밀 이관 다이얼로그
```

### 의존성 및 플랫폼 제약 (Android arm64 NDK 호환)
- **TLS/HTTP/PAKE (순수 Rust + `ring` 고정)**:
  - `axum = "0.8"`
  - `rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12"] }`
  - `tokio-rustls = { version = "0.26", default-features = false, features = ["ring", "tls12"] }`
  - `rcgen = { version = "0.13", default-features = false, features = ["ring", "pem"] }`
  - `spake2` (RustCrypto 순수 Rust PAKE)
  - `src-tauri`의 `tokio`에 `net` 피처 추가 (`reqwest 0.12`는 기존 `rustls-tls` 재사용).
  - **`ed25519-dalek` 미사용** (TLS 키쌍이 신원키).
- **`aws-lc-rs` 전면 금지**: `rustls`/`tokio-rustls`/`rcgen` 기본 피처인 `aws-lc-rs`는 Android NDK 빌드 시 cmake + NASM을 요구하므로 `default-features = false` + `ring`으로 고정하고, **`cargo tree -i aws-lc-rs`가 빈 결과임**을 검증 불변량으로 강제한다.
- **QR 스캔/생성**: 생성은 외부 네트워크 의존 없는 경량 SVG 매트릭스 생성기, Android 스캔은 `tauri-plugin-barcode-scanner`(모바일 전용) + 카메라 권한.

---

## 8. 단계별 구현 로드맵 및 공수 추정

| 단계 | 범위 | 완료 기준 (DoD) | 추정 |
|---|---|---|---|
| **Phase 1: 페어링·TLS·호스트 서버 토대** | `crates/link-core`, `device_link/{mod,server,client}.rs`, OS 키체인 키 저장, SPKI 핀닝+서명 검증, SPAKE2 채널 바인딩, 페어링 IPC·UI | QR(SPKI) & 수동(SPAKE2) 페어링, 세션당 5회 실패 잠금, 서명 불일치 거부, 연결 기기 목록·즉시 폐기, `aws-lc-rs` 0건 | 4~6일 |
| **Phase 2: 모드 A — 직접 데이터 이전 (1순위)** | `transfer.rs`(outbox/inbox SCBK v2 + HTTP `Range` GET/PUT), 여유 공간 `2× + DB` 검사, 60초 1회용 API 키 그랜트(기본 OFF + 호스트 승인 모달), 비민감 설정 선택 이관, `TransferDialog.svelte` | PC ↔ Android 양방향 500MB+ 이전(병합/교체), 중간 끊김 후 `Range` 이어받기/이어올리기, 실패 시 라이브 DB 0바이트 변경, 스크립트 미승인 유지, 비밀 그랜트 재청구/타깃 변조 거부 | 3~4일 |
| **Phase 3: 모드 B — 무이전 원격 대화 (앱-투-앱 + 모바일 브라우저)** | `export-bindings` 커맨드 테이블, `policy.rs` 전수 분류+완전성 테스트, `rpc.rs`(피어별 staging 격리·필드 필터), `away::Sink` SSE 브로드캐스트, `:viewPort` 격리 `htmlViewV1` + `sandbox allow-scripts` CSP, `/` SPA 서빙(`asset_resolver` + `cfg(dev)` 폴백), 브라우저 `__Host-` 쿠키/CSRF/Origin/Host 방어, `remoteTransport.ts`(no-retry), `link.svelte.ts`, 상단 배너 | Android 앱(SPKI 핀닝)과 일반 모바일 브라우저 모두 데이터 복사 0바이트로 PC 이야기·스트리밍·상태창·기억·폰 사용, PC+폰 동시 실시간 갱신, 미분류 커맨드 0건, 위험 커맨드·교차 사이트·오리진 탈출 전수 차단 | 9~13일 |
| **Phase 4: LAN 직접 증분 동기화 & 탐색 편의** | `LanPeerTarget`(`FolderTarget` 원격 프록시, `create_new` 원자성), 선택적 mDNS(`_sandcastle._tcp.local`) | 클라우드 없는 LAN 양방향 증분 동기화·충돌 분기·블롭 중복 제거 검증, 같은 Wi-Fi 호스트 자동 목록 표시 | 4~6일 |

---

## 9. 필수 검증 및 회귀 테스트 매트릭스

| 영역 | 검증 항목 | 기대 결과 |
|---|---|---|
| **TLS·페어링 보안** | 동일 공개 인증서·다른 개인키 서버 핸드셰이크, 수동 SPAKE2 MITM 릴레이, 만료/5회 오입력 페어링, 폐기된 토큰 재요청 | 핸드셰이크·릴레이·요청 100% 거부, 열린 SSE 및 진행 전송 즉시 종료 |
| **브라우저 방어** | `__Host-sc_link` 쿠키로 `Sec-Fetch-Site: cross-site` 또는 CSRF 헤더 누락 `POST`, `Host: evil.test` DNS 리바인딩 | 모두 `403` 거부, CORS 헤더 0건 |
| **`htmlViewV1` 격리** | 브라우저에서 `https://<Host>:<viewPort>/{id}`를 새 탭(top-level)으로 직접 열기, 원격 피어의 64개 초과 페이지 등록 시도 | CSP `sandbox allow-scripts`로 opaque origin 유지(앱 쿠키/스토리지 접근 불가), 피어별 쿼터로 호스트 페이지 축출 차단 |
| **전수 권한·경로 격리** | `specta_builder()` 전체 커맨드 대 `policy.rs` 완전성 테스트, `tavern_export_archive_v1` 비-스테이징 `dest_path`, `file_read_v1`로 타 피어/호스트 스테이징 파일 읽기, `chat` 피어의 `HostOnly`/`Manage` 호출 | 미분류 커맨드 0건, 비인가 경로·커맨드 100% `403`, `app_settings_set_v1` UI 필드 제거 및 `notify_set_focus_v1` no-op 확인 |
| **자동 재시도 금지** | `generate_start_v1` 전송 후 강제 연결 끊김 | 재전송 0회, `LINK_AMBIGUOUS` 보고 후 `task_snapshot_v1`으로 상태 복구 |
| **모드 A 정합성·비밀** | 500MB+ 전송 중 네트워크 차단 후 절단된 inbox에서 `Range` 이어받기, 변조된 아카이브 해시, 비밀 그랜트 중복 청구·60초 만료·`secret_bound_target` 변경 후 청구 | 오프셋 이어받기 성공, 해시 불일치 시 라이브 DB 0바이트 변경, 비밀 그랜트 위반 100% 거부 |
| **모드 B 동시성** | PC와 폰 동시 접속 중 생성 스트리밍, 한쪽 페르소나 변경, `broadcast::Lagged` 시뮬레이션 | 스트리밍 양쪽 실시간 표시, `STALE_VISIBILITY_EPOCH` 펜싱 + 자동 재동기화, Lagged 후 재연결 `resync` |
| **빌드·실기기 불변량** | `cargo fmt/clippy/test`, `cargo tree -i aws-lc-rs` 빈 결과, `pnpm check`, `pnpm test:run`, `pnpm check:layout`, Windows 호스트 ↔ Android arm64 실기기(앱 + Android Chrome LAN/Tailscale, 화면 잠금/복귀, 방화벽 거부, 500MB+ 중단 복구) | Tauri CSP 위반 0건, 크래시 0건, 초안 보존 및 응답 이어 보기 성공 |

---

## 10. 확정된 사용자 결정 사항

1. **구현 우선순위**: **Phase 1(공통 토대) → Phase 2(모드 A: 직접 데이터 이전) → Phase 3(모드 B: 앱-투-앱 + 모바일 브라우저 무이전 원격 대화) → Phase 4(LAN 직접 증분 동기화 & mDNS)**.
2. **모바일 브라우저 접속**: Phase 3에 정식 포함. 호스트는 `/`에서 `app.asset_resolver()`(개발 시 `cfg(dev)` 폴백)로 SPA를 서빙하고 `:viewPort`에서 `htmlViewV1`을 별도 오리진으로 격리하며, 브라우저 역할은 `chat`으로 제한하고 호스트 승인 모달 + Tailscale HTTPS 권장을 함께 제공한다.
3. **API 키 이전 정책**: **기본 OFF**. 모드 A에서 사용자가 명시적으로 켜고 복원 완료 후 호스트 승인 모달에서 1회 확인한 경우에만 60초 단기 1회용 그랜트(`/link/v1/transfer/secrets/{request,claim}`)로 이관한다.
