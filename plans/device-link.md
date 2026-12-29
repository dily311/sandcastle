# 기기 연결(Device Link) 구현 기획안 — 데이터 이전 & 무이전 원격 대화

- **작성일**: 2026-12-28 (최종 교차검증 반영: 2026-12-29)
- **대상**: Sandcastle v3 (Windows 데스크톱 · Android 앱 · 모바일/PC 브라우저)
- **관련 문서**: [백엔드 명세](v3-backend-spec.md), [출시 계획](v3-release.md), [사용자 스크립트](user-scripts.md)
- **상태**: Claude Code CLI + 아스트라(Codex) 이중 교차검증 P0/P1 전수 반영 완료 — 구현 진행 중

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
- **Phase 1~3 호스트/클라이언트 역할 고정**: Android 백그라운드 제약(Android 14+ Foreground Service 필수)으로 인해 **Phase 1~3에서는 PC(데스크톱)가 항상 HTTPS 호스트, Android는 항상 HTTP 클라이언트**로 동작한다. "폰 → PC 이전"은 폰이 암호화 아카이브를 호스트의 `PUT /link/v1/transfer/archive`로 업로드(오프셋 이어올리기)해 `AwaitingHostApproval` 상태로 마감한 뒤, **PC 로컬 IPC 승인**을 거쳐 복원한다.
- **Tauri CSP 무완화**: Android/PC Tauri 앱의 `tauri.conf.json` CSP(`connect-src 'self' ipc: http://ipc.localhost ...`)를 `*`로 열지 않는다. 앱-투-앱 연결은 클라이언트 내부 Rust 프록시(TLS 1.3 전용 + SPKI 핀닝 + 핸드셰이크 서명 검증)를 거치며, `htmlViewV1`은 앱 클라이언트 로컬에서 직접 처리한다.
- **호스트 보안 경계 유지 (Deny-by-Default + 전수 테스트)**: 단일 Rust 선언 매크로가 `collect_commands!`, 타입 지정 RPC 디스패처, `policy.rs` 전수 분류 목록을 함께 생성하며 미분류 커맨드가 1건이라도 있으면 테스트가 실패한다.
- **자동 RPC 재시도 금지**: 유료 LLM 중복 호출을 막기 위해 `reqwest::retry::never()`를 강제하고, 전송 후 실패한 RPC는 `LINK_AMBIGUOUS`로 보고한 뒤 `task_snapshot_v1`으로 상태를 재확인한다.
- **기존 엔진 100% 재사용**: 모드 A는 기존 `phase6_commands::export` / `restore`와 maintenance gate를, 모드 B는 `TaskTransport`와 `app.state::<AppState>()` 기반 기존 커맨드를 그대로 재사용한다.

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
│   │   ├─ /                            (브라우저 SPA, asset_resolver) │
│   │   ├─ /link/v1/pair                (앱 QR SPKI 페어링)            │
│   │   ├─ /link/v1/pair/{start,finish} (수동 2-라운드 SPAKE2 페어링)  │
│   │   ├─ /link/v1/browser/{pair,csrf} (브라우저 부트스트랩/CSRF 재발급)│
│   │   ├─ /link/v1/bootstrap           (인증 세션 초기 메타: storyDbId)│
│   │   ├─ /link/v1/transfer/session    (모드 A: SCBK v2 스냅샷 세션)  │
│   │   ├─ /link/v1/transfer/archive    (모드 A: GET/PUT .part Range)  │
│   │   ├─ /link/v1/transfer/secrets/*  (모드 A: 양방향 60초 키 그랜트)│
│   │   ├─ /link/v1/sync/*              (Phase 4: FolderTarget 프록시) │
│   │   ├─ /link/v1/rpc/{cmd}           (모드 B: 전수 Allowlist RPC)   │
│   │   └─ /link/v1/events              (모드 B: Task+Story SSE 푸시)  │
│   └─ 격리 리스너 (https://<선택IP>:<viewPort>, 동일 TLS 키)          │
│       └─ /{id}                        (브라우저 전용 htmlViewV1 오리진)│
└────────────────────────────────▲─────────────────────────────────────┘
                                 │  LAN Wi-Fi / Tailscale (TLS 1.3 전용)
          ┌──────────────────────┴──────────────────────┐
          │                                             │
┌─────────▼───────────────────────┐   ┌─────────────────▼────────────────┐
│ 클라이언트 1: Sandcastle 앱      │   │ 클라이언트 2: 모바일/PC 브라우저   │
│ (Android 17 권한 + 보조 PC)      │   │ (앱 미설치 — 모드 B `chat` 전용) │
│ - Rust LinkProxy (TLS1.3+SPKI)   │   │ - __Host- 쿠키 + CSRF + fetch SSE│
│ - Tauri CSP 변경 0건             │   │ - <meta name="sandcastle-link">  │
│ - htmlViewV1 클라이언트 로컬 실행 │   │ - htmlViewV1 :viewPort 분리 레지 │
│ - 모드 A(송/수신) & 모드 B(대화)  │   │ - 호스트 승인 모달(UA+IP) 필수    │
└─────────────────────────────────┘   └──────────────────────────────────┘
```

---

## 3. 공통 연결·페어링·보안 계층

### 3.1 호스트 서버 생명주기, 네트워크 바인딩 및 Android 17 권한
- **기본 상태: OFF**. 사용자가 `설정 → 기기 연결`에서 스위치를 켤 때만 리스너를 시작한다.
- **선택적 인터페이스 바인딩**: `0.0.0.0` 와일드카드 대신 사용자가 선택한 **특정 사설 IPv4/IPv6 또는 Tailscale IP(`100.x.y.z`)**에만 바인딩한다.
- **Windows 공용 네트워크 차단**: Windows 활성 네트워크 프로필이 `Public(공용)`이면 서버 시작을 거부하고 개인 네트워크 또는 Tailscale 전환을 안내한다.
- **고정 포트 영속화**: 브라우저 클라이언트의 `localStorage` 오리진이 재시작마다 바뀌지 않도록 호스트 주 포트(`:port`)와 격리 뷰 포트(`:viewPort`)를 설정에 영속 저장한다(충돌 시에만 재할당 안내).
- **Windows 방화벽 안내**: 최초 리슨 시 Defender 방화벽 팝업이 거부되면 수신이 무응답 실패한다. 서버 시작 후 30초간 수신 연결이 0건이면 방화벽 허용 확인 안내를 표시한다(`netsh` 관리자 명령 미실행).
- **Android 17 (`compileSdk = 37`, `targetSdk = 37`) 로컬 네트워크 권한 (P0-1)**:
  - `src-tauri/gen/android/app/src/main/AndroidManifest.xml`에 `android.permission.ACCESS_LOCAL_NETWORK`를 추가한다.
  - API 37 이상에서 최초 LAN 연결 전에 런타임 권한을 요청하고, 거부·철회 시 설정 안내 및 재요청 UI를 제공한다.
  - QR 스캐너(`tauri-plugin-barcode-scanner`)는 `[target.'cfg(target_os = "android")'.dependencies]` 전용 의존성 + `#[cfg(target_os = "android")]` 플러그인 등록 + Android 전용 capability 파일로 분리한다.

### 3.2 전송 암호화·키 보관(`SecretStore` UUID 규약)·TLS 1.3 SPKI 핀닝
- **단일 신원키**: `ed25519-dalek`를 쓰지 않고 **TLS 키쌍 자체를 호스트 신원키**로 사용한다.
- **비밀 저장소 규약 (`SecretStore` UUID 키 제약 준수, P0-2)**:
  - 기존 `provider_core::SecretStore`는 **UUID 문자열 키만 허용**하므로 고정 문자열(`device_link_tls`)을 쓰지 않는다.
  - 호스트 TLS 개인키(PKCS#8 DER Base64)와 클라이언트별 `link_token`(32바이트 Base64)에 각각 **무작위 UUID reference**를 발급해 `SecretStore`에 저장한다.
  - `link-core`는 추상 `LinkSecretStore` 트레이트만 정의하고 플랫폼 구현은 호스트 계층(`src-tauri`)에서 주입한다.
  - Android에서 기존 `cfg(unix)` 평문 `secrets/<uuid>`에 TLS 키·토큰이 평문 노출되지 않도록 **Android Keystore(비추출 AES-GCM 키 래핑)** 기반 보안 저장소 구현을 추가한다.
  - `app_data_dir/device_link_state.json`(호스트 설정·TLS 키 UUID ref·피어 목록 메타데이터)과 `device_link_clients.json`(클라이언트 저장 호스트·토큰 UUID ref·SPKI)에는 **비밀 원문을 절대 저장하지 않는다**. 두 파일과 모든 UUID secret ref는 `src-tauri/src/data_reset.rs`의 초기화 수집 대상에 등록하며, 피어 폐기 시 해당 secret 슬롯도 즉시 삭제한다.
  - 호스트 측 피어 레코드는 `SHA-256(link_token)` 해시(상수 시간 비교), 기기명, 역할, 마지막 접속 시각(최소 1분 간격 갱신)만 저장한다.
- **TLS 1.3 전용 + SPKI SHA-256 핀닝 + 핸드셰이크 서명 검증 (P1-1)**:
  - 인증서 전체 해시가 아니라 **SPKI SHA-256**(전체 32바이트)을 핀닝한다. 인증서는 장기 유효기간(예: 5년)으로 발급하며 LAN IP 변경으로 SAN을 갱신해 재발급할 때도 동일 TLS 키쌍을 재사용한다.
  - 양측(서버 `tokio-rustls` 및 클라이언트 `reqwest 0.12`) 모두 명시적 **`rustls::crypto::ring::default_provider()`**와 **`with_protocol_versions(&[&rustls::version::TLS13])`**를 강제해 TLS 1.3 전용을 보장한다.
  - 커스텀 `ServerCertVerifier`는 SPKI 해시 비교 후 반드시 `rustls::crypto::verify_tls13_signature(..., &provider.signature_verification_algorithms)`로 핸드셰이크 서명을 검증한다(SAN/호스트명 검증 생략).
  - 클라이언트 `reqwest::ClientBuilder`는 **소유된 `rustls::ClientConfig`**(`Arc` 금지 — downcast 실패 방지)로 다음 옵션을 필수 적용한다:
    ```rust
    reqwest::Client::builder()
        .use_preconfigured_tls(client_config)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_proxy()
    ```

### 3.3 페어링 프로토콜 — 용도 분리 & 2-라운드 SPAKE2 (P0-3)
> **보안 원칙**: 6자리 인증서 지문 대조(~20비트)는 삭제한다. QR 앱, 수동 SPAKE2, 브라우저 부트스트랩 자격증명은 **서버에서 용도를 엄격히 분리**해 브라우저용 코드를 앱 Bearer 발급에 쓸 수 없게 차단한다.

- **세션 제약**: 동시 활성 페어링 세션 최대 1개(미활성 시 `404`), 유효 시간 3분, 등록 피어 최대 8대.
- **시도 예산(원자적 예약)**: 세션당 **총 5회 시도 예산**을 시작 시점에 원자적으로 차감(미완료 시도 포함)하며 소진 시 세션 즉시 폐기. (각 MITM 시도는 해당 세션 예산 내에서 온라인 추측 1회씩만 소비되며 릴레이 불가).
- **경로 1 — 앱 QR 스캔 (`POST /link/v1/pair`)**:
  - QR 페이로드(`sandcastle-link://v1?...`): `{ hostName, addresses, port, spkiSha256 (32B), pairingId, appQrCode, defaultRole }`.
  - 클라이언트가 `spkiSha256` 핀닝 TLS 연결로 `POST /link/v1/pair` 호출 → 호스트가 `appQrCode` 검증 및 세션 소비 후 32B `link_token` 발급.
- **경로 2 — 수동 `IP:포트` + 6자리 코드 입력 (2-라운드 SPAKE2, P0-3)**:
  - **임시 TLS 클라이언트 풀과 인증 완료 후 SPKI 핀닝 클라이언트 풀을 완전히 분리**한다.

| 순서 | 요청 및 처리 |
|---|---|
| 1 | 클라이언트가 임시 TLS 연결에서 관측한 실제 서버 SPKI(`observed_spki`)를 기록하고 `spake2::start_a()` 실행 |
| 2 | `POST /link/v1/pair/start`에 `{ pairingId, clientName, clientSpakeMsg }` 전송 (호스트는 시도 예산 1 원자적 차감) |
| 3 | 호스트가 `start_b()` + `finish()` 실행 후 `{ attemptId, serverSpakeMsg, hostMac }` 반환 (`hostMac`은 프로토콜 버전·역할·`pairingId`·`attemptId`·양측 SPAKE2 메시지·호스트 SPKI를 결합한 HMAC) |
| 4 | 클라이언트가 `finish()` 실행 후 `hostMac`과 자신이 관측한 `observed_spki` 일치 여부 검증 |
| 5 | 클라이언트가 검증된 `observed_spki`를 **핀닝 강제한 새 TLS 클라이언트 풀**로 `POST /link/v1/pair/finish`에 `{ pairingId, attemptId, clientMac }` 전송 |
| 6 | 호스트가 `clientMac` 검증과 세션 소비를 원자적으로 수행한 **이후에만** 32B `link_token` 발급 |

- **경로 3 — 일반 모바일/PC 브라우저 접속 (`POST /link/v1/browser/pair`)**:
  - **모바일 브라우저(카메라 있음)**: QR URL **`https://<IP>:<port>/#p=<pairingId>.<browserBootstrapCode>`** 형식(`#fragment`는 서버·로그·`Referer`에 전송되지 않으며, JS가 읽은 즉시 `history.replaceState`로 제거).
  - **PC 브라우저(카메라 없음)**: 사용자가 짧은 주소(`https://<IP>:<port>/`)만 열고 호스트 `PairDialog`에 표시되는 **브라우저 전용 6자리 숫자 코드(`browserCode`)**만 입력해 페어링 요청 가능(호스트당 동시 활성 세션이 최대 1개이므로 `pairingId` 생략 허용, 세션당 5회 원자적 시도 예산 공유).
  - `browserBootstrapCode` 및 `browserCode`는 브라우저 전용 자격증명으로 서버에서 용도를 엄격히 분리해 앱 Bearer 엔드포인트(`/link/v1/pair`, `/link/v1/pair/start`)에서는 거부된다.
  - **TOFU 한계 명시 & 호스트 승인 모달**: 자체 서명 인증서 브라우저의 최초 방문은 능동 LAN MITM을 브라우저 내에서 탐지할 수 없으므로, 페어링 완료 전 **호스트 화면에 승인 모달(User-Agent + IP 표시)**을 띄워 명시 승인하도록 하고 **Tailscale HTTPS(`tailscale cert`)**를 권장한다.

### 3.4 브라우저 인증·CSRF·`fetch()` SSE·Origin/Host 방어 (P1-2)
- **미들웨어 완전 분리**: **브라우저 쿠키 인증 미들웨어**와 **앱 Bearer 인증 미들웨어**를 라우터 수준에서 분리한다(앱 Rust 클라이언트는 `Origin` 헤더를 보내지 않고 `Authorization: Bearer`만 사용).
- **브라우저 세션 & CSRF 수명주기**:
  - 브라우저 페어링 승인 시 호스트는 `__Host-sc_link` 쿠키(`Secure; HttpOnly; SameSite=Strict; Path=/`)와 1회성 CSRF 토큰을 발급한다(JS 메모리/`sessionStorage` 보관).
  - **새로고침·새 탭 대응**: 쿠키가 유효한 동일 오리진 탭은 `GET /link/v1/browser/csrf` (`Host` 검증 + `Sec-Fetch-Site: same-origin` 필수, `Cache-Control: no-store`)로 현재 세션의 CSRF 토큰을 안전하게 재취득한다.
  - 최초 브라우저 페어링(`POST /link/v1/browser/pair`)은 아직 CSRF 토큰이 없으므로 **일회용 `browserBootstrapCode` + 엄격한 `Origin == https://<Host>` + `Sec-Fetch-Site: same-origin`**으로 방어한다.
  - **브라우저 SSE는 `EventSource`를 쓰지 않고 `fetch()` 스트리밍**으로 구현한다(`POST` 또는 `GET` + `X-Sandcastle-Link: <csrf>` 헤더 전달 가능, `Origin`/`Sec-Fetch-Site` 검증 일관 적용).
- **모든 브라우저 요청 서버 방어 검사**:
  1. `Host` 헤더가 바인딩 허용 주소 목록에 포함(DNS 리바인딩 차단).
  2. `POST` 및 `fetch()` SSE 요청: `Origin == https://<Host>` 필수 + `X-Sandcastle-Link: <csrf>` 필수 + `Sec-Fetch-Site: cross-site` 거부.
  3. 동일 오리진 `GET` (`/`·정적 자산·`/browser/csrf`): `Origin` 부재를 허용하되 `Host` 허용목록 + `Sec-Fetch-Site: cross-site` 거부(`navigation` 제외 API GET은 `same-origin` 강제).
  4. CORS 헤더 일절 미발행, `POST /link/v1/rpc/*`는 `Content-Type: application/json` 필수.
- **엔드포인트별 인증 매트릭스**:

| 엔드포인트 | 인증 방식 | 최대 역할 | 비고 |
|---|---|---|---|
| `/link/v1/bootstrap`, `/link/v1/rpc/*`, `/link/v1/events` | 앱 Bearer 미들웨어 **또는** 브라우저 쿠키+CSRF 미들웨어 | 앱: `chat`/`manage` · **브라우저: `chat` 고정** | 미들웨어 분리 |
| `/link/v1/transfer/*`, `/link/v1/transfer/secrets/*`, `/link/v1/sync/*` | **앱 Bearer + SPKI 핀닝 전용** | `transfer_only` / `manage` | 쿠키 인증 절대 불가 |
| `https://<Host>:<viewPort>/{id}` | 피어별 단기 capability URL (쿠키 미사용·즉시 폐기) | `chat`+ | 별도 오리진 + 별도 레지스트리 |

- **즉시 폐기(Revoke)**: 피어 폐기 시 토큰 해시·비밀 슬롯 삭제와 함께 열린 SSE 스트림, 진행 중 전송, 미청구 비밀 그랜트, 해당 피어의 htmlview 페이지를 즉시 종료·무효화한다.

---

## 4. 모드 A — 데이터 옮기기 (Direct Transfer & LAN Sync)

### 4.1 1회성 직접 이전 (기존 `phase6_commands::export/restore` 재사용 + confined `.part` Range)
기존 실제 진입점을 그대로 사용한다:
- `phase6_commands::export(&StoryStore, BackupExportInputV1) -> s::Result<BackupExportResultV1>` (`async fn`)
- `phase6_commands::restore(&StoryStore, &TaskManager, BackupRestoreInputV1) -> s::Result<BackupRestoreResultV1>` (`async fn`)

#### 핵심 안전 규약 (P0-4, P1-3, P1-4)
- **전용 confined `.part` 이어받기/이어올리기 API**: 기존 `fs_confined::write_external_stream`은 호출마다 새 임시 파일을 만들어 교체하므로 청크 이어받기에 쓰지 않는다. `app_cache_dir/device_link/{inbox,outbox}`를 사전 생성하고 실제 `store.data_dir` 외부임을 검증한 뒤, 세션별 **단일 writer**가 `.part` 파일에 서버 기준 committed offset으로 기록하고 완료 시 `fsync` + `archive_sha256` 검증 + 원자적 publish를 수행한다.
- **SCBK v2 암호화 강제**: 전송 전용 검증에서 `format == SCBK v2` 및 `encrypted == true`를 강제한다(기존 `backup::read`의 v1/비암호화 폴백 차단).
- **상태 머신**: `Receiving → Verified → AwaitingHostApproval(업로드 시) → Approved → Restoring → Committed` (또는 `Failed`/`Cancelled`).
  - HTTP 연결 수명과 복원 작업 수명을 분리하고 세션별 복원 중복 실행을 방지한다.
  - DB 커밋 단계 진입 이후에는 HTTP 취소가 DB 쓰기를 중단시키지 못하므로, 취소 대신 상태 조회로 최종 결과를 보고한다.
  - 참고: 기존 `merge`는 공유 operation guard, `replace`만 독점 maintenance gate + 활성 작업 검사 + `restore_generation` 증가를 수행한다. 실패 시 라이브 DB 트랜잭션 롤백과 별도로 스테이징·`.part`·`.tmp`·완성 아카이브 파일 정리를 수행한다.

#### PC → Android 전송 흐름 (다운로드)
1. `POST /link/v1/transfer/session` (Bearer + SPKI 핀닝 전용): 호스트가 `phase6_commands::export`로 `app_cache_dir/device_link/outbox/<sessionId>.scbk`에 1회성 랜덤 32B(base64) 암호화 아카이브를 생성(불변 스냅샷). 스풀 중 UI에 `"스냅샷 준비 중…"` 표시. manifest 요약, `byte_len`, `archive_sha256`, `passphrase` 반환.
2. 수신 기기 여유 공간 검증: 최소 **`2 × byte_len + 현재 DB 크기`** 확인 후 `병합(merge)` / `교체(replace, 2차 확인)` 선택.
3. `GET /link/v1/transfer/archive` + `Range: bytes=<offset>-` + `If-Range: "<archive_sha256>"`: 수신 기기가 `.part`에 이어받기(`If-Range` 불일치로 `200` 수신 시 기존 `.part` 초기화 후 재시작). 완료 후 SHA-256 검증 + publish.
4. 수신 기기가 로컬에서 `phase6_commands::restore()` 실행(스크립트 미승인, `device_id` 보존, `replace` 시 `vacuum_into` 사전 백업 + maintenance gate).

#### Android → PC 전송 흐름 (업로드 + PC 로컬 승인 필수, P0-4)
1. Android 앱이 로컬 `outbox/<sessionId>.scbk`에 암호화 SCBK v2 생성 후 PC 호스트에 업로드 세션 생성(`POST /link/v1/transfer/upload-session`, 전체 길이·`archive_sha256`·일회성 `passphrase` 등록).
2. Android가 `PUT /link/v1/transfer/archive` (`Content-Range: bytes <start>-<end>/<total>`)로 오프셋 이어올리기(서버가 시작 오프셋·총 길이 검증, `HEAD`/`GET`으로 서버 기준 committed offset 조회 가능).
3. 해시 검증 완료 시 세션 상태는 **`AwaitingHostApproval`로 종료**되며 **절대 자동 복원하지 않는다**.
4. **PC 로컬 UI/IPC에서만** 사용자가 복원 모드(`merge` / `replace`)와 교체 승인을 결정하며, 승인은 **`peerId + sessionId + archive_sha256 + mode`**에 고정(네트워크 DTO는 `confirmReplace`, `sourcePath`, `destPath`를 받지 않음). 승인 후 재검증 및 단일 실행으로 `phase6_commands::restore()` 호출.
5. 완료·취소·폐기·재시작·24시간 TTL 시 outbox/inbox의 `.part`/`.tmp`/완성 아카이브 전부 정리.

### 4.2 양방향 API 키 이관 (기본 OFF + 60초 1회용 그랜트, P1-5) & 비민감 설정
- **`provider-core` 공개 바인딩 API 추가**: `provider-core`에 검증된 전체 바인딩 문자열(Vertex의 credential location 포함)을 반환하는 공개 API(`verified_bound_target`)를 추가하고, 발급 시 `profile_metadata()` + `ProviderProfile::credential()`을 사용한다.
- **PC → Android (다운로드 방향, `restore()` 완료 후 실행)**:
  1. `POST /link/v1/transfer/secrets/request { sessionId, profileIds }` → 호스트 모달에 기기명·프로필명·전체 바인딩 대상 표시 후 1회 승인.
  2. 그랜트 `{ grantId, peerId, sessionId, profileId → (bound_target, secret_ref) 스냅샷, exp = 60s, used = false }` 생성(`secret_ref`까지 결합해 승인 이후 키 교체 감지).
  3. `POST /link/v1/transfer/secrets/claim { grantId }`: 동일 피어 토큰·SPKI 핀닝 TLS에서 `used` 원자적 CAS + `bound_target` 및 `secret_ref` 재검증 후 비밀 반환.
  4. 수신 기기는 단일 DB 쓰기 안에서 동일 프로필 ID·바인딩 일치 검증 후 `provider_core::set_secret()` 호출 및 기존 auth cache 제거(프로필 신규 생성 금지).
- **Android → PC (업로드 방향)**:
  - 반대로 Android에서 키 반출 시 **Android 로컬 승인 모달**을 거쳐 `POST /link/v1/transfer/secrets/upload`로 업로드하고, **PC 로컬 승인 모달**(기기명·프로필명·바인딩 대조) 확정 후에만 동일 검증 경로로 PC `SecretStore`에 반영한다.
- **공급자 활성화·예산 정책**: `replace` 복원 시 아카이브의 `enabled` 및 예산 정책 처리 방식을 이전 요약 화면에 명확히 표시하고, 키 미이관 프로필은 비활성 유지 여부를 사용자가 확인한다.
- **비민감 앱 설정(`AppSettingsV1`)**:
  - 선택 이관(opt-in): `utility_prompts`, `memory_*`, `chapter_recent`, `media`, `story_cards`, `external_media`, `delete_permanently`, 복원 후 프로필 존재 시 `default_profile_id`/`default_model`.
  - 절대 이관 금지: `window_frame`, `notify_settings.json`. `proactive_poll_interval_secs`는 기본 OFF.

### 4.3 LAN 직접 증분 동기화 (Phase 4 확장, P1-13, P1-14)
- **스키마 및 Sync 엔진 확장 (P1-13)**:
  - 신규 SQLite 마이그레이션(기존 최신 번호 다음 번호 + 이전 두 버전 업그레이드 테스트 포함)으로 `sync_device_config`의 `target_kind` CHECK 제약에 `'lan_peer'`와 피어 식별자 컬럼을 추가한다.
  - `sync-core/src/config.rs`, `phase6_contract.rs`, `target_key()`(IP 변동과 무관한 호스트 SPKI 신원·메일박스 ID 기반 안정 키)를 확장하고, `sync_jobs.rs`에서 `lan_peer`일 때 `engine::prepare_with_target()`을 호출한다.
  - Drive ↔ LAN 전환 시 기존 Drive 설정·자격증명 보존 정책을 명시한다(동시 이중 타깃은 제외).
- **원자적 메일박스 프록시 (P1-14)**:
  - 호스트는 LAN 메일박스 디렉터리에 대해 **기존 `FolderTarget` 메서드(`list`, `get_bytes`, `put_bytes`, `put_bytes_if_absent`, `delete`)를 blocking worker에서 그대로 위임 호출**한다(단순 `create_new(true)` 대신 기존 `FolderTarget::put_bytes_if_absent`의 임시 파일 작성·동기화·교체 금지 publish를 100% 유지하고 `Some(version)` / `None`을 구분 반환).
  - 기존 이름 검증, 객체별 크기 상한, `version_tag` 계약을 LAN API에서 그대로 유지한다.

---

## 5. 모드 B — 데이터를 옮기지 않고 바로 대화하기 (Remote Companion)

### 5.1 동작 모델, `main.ts` 원격 감지, 앱 재생성 및 `storyDatabaseId` 네임스페이싱 (P1-9)
- 클라이언트는 로컬 SQLite DB나 이미지 블롭을 **전혀 복사하지 않는다**.
- **명시적 원격 감지 (`main.ts`)**: 호스트가 `/`의 `index.html`에 `<meta name="sandcastle-link" content="v1">`을 주입하고, `main.ts`가 `!isTauri()` Mock 폴백보다 먼저 이를 감지해 `createRemoteHttpTransport()`를 장착한다.
- **인증 부트스트랩 (`GET /link/v1/bootstrap`)**:
  - 주의: `task_snapshot_v1.databaseId`는 `tasks.db`의 ID이며 이야기 DB ID와 별개다.
  - 따라서 원격 세션 진입 시 `GET /link/v1/bootstrap`이 **`storyDatabaseId`, `hostDeviceId`, `hostName`, `role`, `restoreGeneration`, `visibilityEpoch`, `viewPort`**를 먼저 반환한다.
- **앱 완전 재생성 (`unmount` → `mount`) 및 저장소 네임스페이싱**:
  - `createApp()`은 최초 `commands`와 내부 서비스·타이머를 캡처하므로 `transport` prop만 교체해서는 안 된다.
  - 먼저 `remote:<storyDatabaseId>:` 네임스페이스를 확정하고 기존 Svelte 앱 인스턴스를 **완전 파괴(`unmount`)**한 뒤 새 `transport` + `storageNamespace`로 새 인스턴스를 **`mount`**한다.
  - 네임스페이스 적용 대상: `unsent.svelte.ts`(원격 초기화 시 `unsent.prune()`이 로컬 초안을 지우지 않도록 보호), `LAST_STORY`, `places.ts`(읽기 위치), `appearance.svelte.ts`(로컬 테마/글꼴), `slash/commands.ts`(slash globals).
- **SPA 서빙 및 호스트 전용 CSP**:
  - Vite 절대 경로(`/assets/...`)와 해시 라우터 호환을 위해 SPA는 **`/`**에서 서빙한다(프로덕션 `app.asset_resolver()`, 개발 빌드 `cfg(dev)` 폴백 `../dist` 또는 `localhost:1420`).
  - SPA CSP: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data: blob:; connect-src 'self'; frame-src https://<Host>:<viewPort>; frame-ancestors 'none'; object-src 'none'; base-uri 'self'; form-action 'none'`.
  - 공통 헤더: `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, API 응답에 `Cache-Control: no-store`.

### 5.2 단일 매크로 바인딩·디스패처, Task+Story 실시간 SSE, 파일 ID 스테이징, `htmlViewV1` 격리
- **단일 선언 매크로 & 드리프트 테스트 (P1-6)**:
  - 단일 Rust 선언 매크로가 (1) `specta_builder()`의 `collect_commands!`, (2) `app.state::<AppState>()`를 직접 호출하는 타입 지정 RPC `match` 디스패처(`rpc.rs`), (3) `policy.rs` 전수 정책 검증 목록을 한 번에 생성한다.
  - `ipc::export_bindings()`는 `tauri-specta 2.0.0-rc.29`의 `LanguageExt` / `BuilderConfiguration.commands`를 사용해 camelCase wire 인자명(`InvokeOptions` 제외)을 담은 TS 커맨드 메타데이터 테이블을 함께 출력하며, 기존 `committed_bindings_match_exported_contract` 드리프트 테스트가 **바인딩 + 커맨드 테이블을 모두 검증**한다.
  - RPC 한도: 요청 바디 상한 2 MiB, 피어당 동시 처리 8건, HTTP 타임아웃 120초.
- **Task + Story 통합 SSE 팬아웃 (P1-7)**:
  - `away::Sink::emit`(`from_event_seen` 직후)은 Task 이벤트만 다루므로, Story DB 쓰기 커밋 이후 발행하는 **`storyChanged`, `visibilityChanged`, `restoreChanged`** 경량 브로드캐스트 이벤트를 추가해 로컬 창과 원격 SSE 양쪽에 전달한다.
  - 원격 가시성 관련 쓰기 커맨드에는 `expected_visibility_epoch`와 `expected_restore_generation`을 **필수 강제**한다(`VisibilityFence` 생략 우회 차단).
  - `?sinceRevision`은 두지 않는다. `broadcast::RecvError::Lagged` 시 서버가 스트림을 닫고, 클라이언트는 재연결 직후 `task_snapshot_v1` + 활성 Story 타임라인·목록을 함께 재조회한다.
  - `ArchiveProgressV1`은 `away::Sink` 외부에서 emit되므로 별도의 **피어별 progress 채널**을 두고 작업을 시작한 피어에게만 전달한다(호스트 절대 경로 제거). `notify:open`은 전달하지 않는다.
- **피어별 불투명 파일 ID 스테이징 (P1-11)**:
  - 기존 `staged()`는 `path.is_file()`을 요구해 `file_out_v1`(아직 없는 출력 경로)과 호환되지 않으며, Android `saveFrom()`은 로컬 파일 경로를 기대한다.
  - 원격 RPC의 `file_stage_v1`, `file_out_v1`, `file_read_v1` 및 `manage` 아카이브 입출력은 호스트 절대 경로를 노출하지 않고 **서버가 피어별 불투명 파일 ID(opaque token)**를 발급해 내부 `staging/<peerId>/` 아래에서만 해석한다(기존 파일 읽기/append 검증과 신규 출력 경로 예약 검증 분리).
  - Android 원격 내보내기는 `saveFrom()`을 우회하고 `file_read_v1` 청크 수신으로 로컬 저장한다.
- **이미지·오디오(블롭)**: `pictures.ts`/`speech.svelte.ts`가 이미 `blob_get_v1`/`speech_v1`로 동작하므로 Phase 3는 RPC 경유를 유지한다. (`authorize_blob_read`는 스토리 지식 필터일 뿐 보안 경계가 아님을 명시.)
- **`htmlViewV1` 격리 및 `:viewPort` 쿠키 무력화 (P1-12)**:
  1. `html_view::answer` 응답 CSP에 `sandbox allow-scripts`와 실제 포트 포함 `frame-ancestors`(로컬 Tauri는 앱 오리진, 브라우저 원격은 `https://<Host>:<port>`)를 추가하고 기존 nonce 기반 `script-src`를 유지한다.
  2. **앱 클라이언트**: `html_view_v1`은 `LocalOnClient`로 로컬 레지스트리에서 직접 실행(WebView CSP 변경 0건).
  3. **브라우저 클라이언트**: 로컬 전역 `PAGES`와 완전히 분리된 **브라우저 전용 피어별 레지스트리**(peer ID, 단기 TTL, 피어 폐기 연동, 페이지 수·바이트 쿼터)를 `:viewPort` 리스너에서 서빙한다. RFC 6265 §8.5상 쿠키는 포트 간 공유되므로 `:viewPort` 리스너는 요청의 `Cookie` 헤더를 **인증에 절대 사용하지 않고 즉시 제거하며 로그에도 남기지 않는다**(완전한 쿠키 미전송이 필요한 환경은 별도 hostname 옵션 지원).

### 5.3 원격 권한 모델 — 전수 분류 + 영구 삭제 우회 차단 (P1-10)
| 등급 | 커맨드 및 강제 규칙 | 근거 |
|---|---|---|
| **HostOnly (원격 영구 차단)** | `provider_set_secret_v1`, `provider_upsert_profile_v1`, `provider_delete_profile_v1`, `provider_set_budget_policy_v1`, `provider_set_model_price_v1`, `sync_configure_v1`, `sync_start_v1`, `sync_oauth_start_v1`, `sync_oauth_complete_v1`, `backup_export_v1`, `backup_inspect_v1`, `backup_restore_v1`, `data_reset_all_v1`, `user_script_set_approval_v1`, `user_script_upsert_v1`, `user_script_delete_v1`, `user_script_test_run_v1`, `user_script_run_manual_v1`, `notify_set_settings_v1`, `notify_request_permission_v1`, `notify_send_test_v1`, `task_submit_v1`, `diag_tail_v1`, `generate_list_cache_diagnostics_v1`, `device_link_*` | 키·예산·호스트 수명주기·스크립트·OS 권한·호스트 로그 보호 |
| **Manage 전용 (+ 피어 파일 ID 강제)** | `tavern_import_archive_v1`, `tavern_export_archive_v1`, `assets_import_zip_v1`, `font_import_v1`, `sticker_pack_import_v1`, `tavern_import_v1`, `tavern_import_chat_jsonl_v1`, 라이브러리·프리셋·로어북·정규식·상태창 편집/삭제, `sync_resolve_conflict_v1`, `trash_purge_v1`, `schedule_set_proactive_policy_v1` | 파일 입출력은 피어 불투명 파일 ID 검증 강제. 브라우저는 부여 불가(`chat` 상한) |
| **Chat + 명시적 설정 허용목록 & 삭제 방어 (P1-10)** | `app_settings_set_v1`: 블랙리스트가 아니라 **명시적 허용 필드 목록**만 통과(`deletePermanently`, `externalMedia`, `windowFrame`, `theme`/`colorMode`/`textLook`/폰트, 기본 공급자·자동 기억 추출 설정은 원격 `chat`에서 거부, UI 필드는 클라이언트 로컬 저장). `story_soft_delete_v1`: 원격 `chat`에서는 호스트의 `deletePermanently` 설정이 켜져 있더라도 **내부 `purge_trash()` 실행을 강제 억제**하고 휴지통 이동만 허용. `notify_set_focus_v1`: 원격 no-op | `chat` 권한으로 호스트 설정 변조 및 영구 삭제 우회 원천 차단 |
| **Chat + 피어 파일 ID 스테이징** | `file_stage_v1`, `file_out_v1`, `file_read_v1` | `staging/<peerId>/` 격리 + 불투명 파일 ID 강제 |
| **Chat (기본 허용)** | 이야기·폰·생성·스트리밍·스와이프·편집·분기·검색·기억·상태창·변수·히스토리·TTS·번역·이미지 생성, `slash_execute_v1`, `thread_export_v1`, `tavern_export_chat_jsonl_v1`, `blob_get_v1`, 예약 메시지 수동 발송 전용 IPC | 가시성 관련 쓰기에 `epoch`/`generation` 필수 |
| **LocalOnClient (호스트 미전송)** | `html_view_v1`(앱 클라이언트), `diag_heartbeat_v1`, `diag_report_frontend_error_v1`(브라우저는 레이트 리밋/드롭), `prompt_formats_v1` | 순수 로컬 처리 |

### 5.4 동시 접속·예약 메시지 중복 방지(P1-8)·오프라인 복구
1. **동일 세션 공유 모델**: PC와 폰은 호스트의 동일 세션을 두 화면에서 본다. Story DB 커밋 이벤트(`storyChanged`/`visibilityChanged`/`restoreChanged`)와 Task SSE가 양쪽 화면을 실시간 동기화한다.
2. **예약 메시지(`later`) 중복 발송 방지 (P1-8)**:
   - 자동 발송 타이머(`later.svelte.ts`의 `setInterval(look)`)는 **호스트(로컬 세션) 한 곳에서만** 실행하고, 원격 클라이언트에서는 자동 타이머를 비활성화한다.
   - 원격 화면에서 사용자가 예약 메시지를 수동 즉시 발송할 때는 예약 ID를 전달하는 전용 IPC를 호출하며, **호스트 서버가 예약 소유권 확인과 발송 권리 선점(1회 소비)을 원자적 트랜잭션으로 처리**해 중복 발송을 원천 차단한다.
3. **자동 RPC 재시도 금지 & SSE 재연결**:
   - 지수 백오프(1s → 2s → 5s → 10s) 자동 재연결은 SSE 스트림에만 적용한다.
   - 전송 후 실패한 RPC는 `LINK_AMBIGUOUS`로 보고하고 절대 자동 재전송하지 않으며, 재연결 직후 `task_snapshot_v1` + Story 상태 재조회로 복구한다.
4. **로컬 알림 출처 구분**: 앱 클라이언트가 원격 연결 중일 때 로컬 엔진 알림과 원격 출처를 구분해 표시한다.

---

## 6. UI / UX 설계

설정 화면(`설정 → 기기 연결`)에 호스트/클라이언트 제어와 상태 배너를 통합한다.
- **호스트 화면 (PC)**: 연결 허용 스위치(기본 OFF), 인터페이스/IP 선택(공용망 차단), 허용 범위(`대화 전용`/`편집 포함(앱)`/`데이터 이전 전용`), 기기 추가(앱 QR + 브라우저 `#p=` QR/URL + 수동 SPAKE2 6자리 코드), 브라우저 승인 모달(UA+IP), Android→PC 업로드 복원 승인 모달, API 키 이관 승인 모달(60초), 연결된 기기 목록 + 즉시 폐기, 30초 무응답 방화벽 안내 + Tailscale HTTPS 권장 안내.
- **클라이언트 화면 (Android / 보조 PC)**:
  - **데이터 없이 바로 대화하기(모드 B)**: QR 스캔(Android) / 수동 SPAKE2 입력 → 저장된 호스트 1탭 재연결 → 상단 배너 `"OO PC에 연결됨 · 데이터 저장 안 함 · [로컬로 돌아가기]"`.
  - **저장된 호스트 IP 주소 등록/편집 (`device_link_update_host_addresses_v1`)**: PC의 DHCP LAN IP가 바뀌거나 Tailscale IP로 전환될 때, 기존 SPKI 핀과 토큰을 유지한 채 재페어링 없이 저장된 호스트 카드에서 IP 주소 목록과 포트를 직접 추가·수정·정렬할 수 있다(mDNS로 동일 SPKI 호스트가 발견되면 1클릭 IP 적용 지원).
  - **데이터 옮기기 / 받기(모드 A)**: 방향(`이 기기로 받기` / `PC로 보내기`) → 스냅샷 준비 표시 → 여유 공간(`2× + DB`) 검사 → `병합`/`교체` 선택(+ API 키 이관 토글 **기본 OFF** + 비민감 설정 선택) → `Range` 바이트 진행률 및 이어받기/이어올리기.

---

## 7. 크레이트·파일 배치 및 의존성 계획

```text
crates/
└── link-core/                    # 신규 순수 Rust 크레이트 (루트 Cargo.toml workspace 추가)
    ├── src/lib.rs
    ├── src/identity.rs           # TLS 1.3 ring 키쌍(UUID SecretStore 트레이트), X.509, SPKI 핀닝+서명 검증
    ├── src/pairing.rs            # 1개 세션/3분/원자적 5회 예산, 용도 분리, 2-라운드 SPAKE2 채널 바인딩
    ├── src/policy.rs             # 전수 RPC 정책(HostOnly/Manage/Chat/LocalOnClient) + 완전성 검증
    └── src/protocol.rs           # Pairing/Bootstrap/RPC/SSE/Transfer/SecretsGrant/Sync DTO

src-tauri/src/
└── device_link/                  # 호스트 서버 + 클라이언트 Rust 프록시
    ├── mod.rs                    # 서버 생명주기, Windows 프로필/인터페이스, UUID SecretStore & Android Keystore
    ├── server.rs                 # axum 0.8 + tokio-rustls 0.26 주 리스너 + :viewPort 격리 리스너, SPA/CSP, SSE
    ├── rpc.rs                    # 단일 매크로 생성 디스패처, 피어 불투명 파일 ID 스테이징, 설정 허용목록
    ├── transfer.rs               # confined .part Range GET/PUT, AwaitingHostApproval, 양방향 60초 비밀 그랜트
    ├── client.rs                 # reqwest 0.12(TLS1.3+SPKI+retry::never) 프록시, 임시/핀닝 풀 분리, SSE 브리지
    └── lan_target.rs             # Phase 4: FolderTarget 위임 기반 LanPeerTarget

src-tauri/src/ipc/
├── link_contract.rs              # device_link_* IPC 계약 (specta)
└── link_commands.rs              # 호스트 제어, 페어링/승인 모달, 클라이언트 프록시, 예약 수동 발송

src/
├── lib/ipc/remoteTransport.ts    # 생성형 커맨드 테이블 Proxy, fetch() SSE, no-retry(LINK_AMBIGUOUS), LocalOnClient
├── app/link.svelte.ts            # 원격 연결 상태, 앱 unmount/mount 전환, storyDatabaseId 네임스페이스
└── pages/settings/
    ├── DeviceLinkSection.svelte  # 호스트/클라이언트 설정 화면
    ├── PairDialog.svelte         # QR(앱/브라우저)·수동 SPAKE2 페어링 다이얼로그
    └── TransferDialog.svelte     # 모드 A 송수신·Range 이어받기·호스트 승인·비밀 이관 다이얼로그
```

### 의존성 및 플랫폼 제약 (Android arm64 + API 37 호환)
- 루트 `Cargo.toml` workspace members에 `crates/link-core` 추가.
- `axum = "0.8"`, `rustls = { version = "0.23", default-features = false, features = ["ring", "std"] }`, `tokio-rustls = { version = "0.26", default-features = false, features = ["ring"] }`, `rcgen = { version = "0.13", default-features = false, features = ["ring", "pem"] }`, `spake2 = "0.4"`, `reqwest = { version = "0.12", default-features = false, features = ["rustls-tls-webpki-roots", "json", "stream"] }`, `src-tauri`의 `tokio`에 `net` 피처 추가. (`ed25519-dalek` 미사용).
- **`aws-lc-rs` 전면 금지**: `cargo tree -i aws-lc-rs` 빈 결과를 필수 검증 불변량으로 유지.
- Android 전용: `[target.'cfg(target_os = "android")'.dependencies]`에 `tauri-plugin-barcode-scanner` 추가, `AndroidManifest.xml`에 `ACCESS_LOCAL_NETWORK` 추가, Android 전용 capability 분리.

---

## 8. 단계별 구현 로드맵

| 단계 | 범위 | 완료 기준 (DoD) |
|---|---|---|
| **Phase 1: 페어링·TLS 1.3·호스트 토대** | `crates/link-core`, `device_link/{mod,server,client}.rs`, UUID `SecretStore` + `data_reset` 연동 + Android Keystore, SPKI 핀닝+서명 검증, 2-라운드 SPAKE2, Android 17 `ACCESS_LOCAL_NETWORK`, 페어링 IPC·UI | QR(SPKI) & 수동 2-라운드 SPAKE2 페어링, 용도 분리(브라우저 코드→앱 Bearer 거부), 세션당 5회 원자적 예산, 서명 불일치 거부, 연결 기기 목록·즉시 폐기, `aws-lc-rs` 0건 |
| **Phase 2: 모드 A — 직접 데이터 이전 (1순위)** | `transfer.rs`(confined `.part` Range GET/PUT, SCBK v2 encrypted 강제, `AwaitingHostApproval`), `provider-core` 공개 `verified_bound_target`, 양방향 60초 1회용 API 키 그랜트(기본 OFF), 비민감 설정 선택 이관, `TransferDialog.svelte` | PC ↔ Android 양방향 500MB+ 이전, 중단 후 오프셋 이어받기/이어올리기, Android→PC 자동 복원 금지(로컬 승인 고정), 실패 시 라이브 DB 무변경, 비밀 그랜트 중복/타깃·`secret_ref` 변경 거부 |
| **Phase 3: 모드 B — 무이전 원격 대화 (앱 + 모바일 브라우저)** | 단일 선언 매크로(`collect_commands!`/디스패처/`policy.rs`), `export-bindings` TS 테이블+드리프트 테스트, Task+Story SSE, 피어 불투명 파일 ID 스테이징, 설정 허용목록+영구삭제 억제, `:viewPort` 분리 레지스트리+쿠키 제거+`sandbox allow-scripts` CSP, `/` SPA 서빙+`main.ts` 감지, `unmount`/`mount` + `storyDatabaseId` 네임스페이스, `fetch()` SSE+CSRF 재발급, `later` 호스트 전용 자동발송 | Android 앱 + 모바일 브라우저 0바이트 복사 실시간 대화, PC+폰 일반 대화·페르소나·스트리밍 양방향 동기화, 미분류 커맨드 0건, 영구 삭제 우회·교차 사이트·오리진 탈출·재전송 0건 |
| **Phase 4: LAN 직접 증분 동기화 & 탐색 편의** | 신규 DB 마이그레이션(`lan_peer`), `sync-core` 설정/타깃 키 확장, `FolderTarget` 위임 기반 호스트 API + `LanPeerTarget`, 선택적 mDNS | 클라우드 없는 LAN 양방향 증분 동기화·충돌 분기·원자적 초기화·블롭 중복 제거, 마이그레이션 업그레이드 테스트 통과 |

---

## 9. 필수 검증 및 회귀 테스트 매트릭스

| 영역 | 검증 항목 | 기대 결과 |
|---|---|---|
| **TLS 1.3·페어링** | 동일 공개 인증서·다른 개인키 핸드셰이크, TLS 1.2 다운그레이드 시도, 2-라운드 SPAKE2 MITM 릴레이, 브라우저 부트스트랩 코드로 앱 Bearer 요청, 5회 예산 소진(미완료 포함), 폐기된 토큰 재요청 | 100% 거부, 열린 SSE·진행 전송·htmlview 즉시 종료 |
| **브라우저 방어** | 쿠키로 `Sec-Fetch-Site: cross-site` 또는 CSRF 누락 `POST`, `Host: evil.test`, 새로고침 후 `/browser/csrf` 재취득, `fetch()` SSE | 교차 사이트/리바인딩 `403`, CORS 0건, 정상 새로고침·SSE 동작 |
| **`htmlViewV1` 격리** | `:viewPort/{id}` top-level 열기, `:viewPort` 요청에 쿠키 첨부 시 무시·미로깅, 피어별 쿼터 초과 등록 및 피어 폐기 후 접근 | opaque origin 유지, 쿠키 무력화, 쿼터 초과 및 폐기 후 `404` |
| **권한·설정·파일 격리** | 단일 매크로 정책 완전성 테스트, `bindings.ts`+커맨드 테이블 드리프트 테스트, `chat`에서 `deletePermanently` 활성화 및 `story_soft_delete_v1` 영구 삭제 시도, 피어 A 파일 ID를 피어 B가 읽기, `tavern_export_archive_v1` 임의 경로 | 미분류 0건, 우회·비인가 100% 차단 |
| **재시도 금지·동시성** | `generate_start_v1` 전송 중 강제 끊김, PC+폰 일반 메시지·페르소나 전환, `later` 예약 메시지 PC+폰 동시 오픈, `broadcast::Lagged` | 재전송 0회(`LINK_AMBIGUOUS`), 일반 대화/페르소나 양쪽 실시간 반영, 예약 메시지 정확히 1회만 발송 |
| **모드 A 정합성·비밀** | 절단된 `.part` Range GET/PUT 이어받기, `If-Range` 불일치 초기화, 비암호화/v1 아카이브 거부, Android→PC 업로드 후 PC 미승인 상태 복원 시도, 비밀 그랜트 중복 청구·만료·`secret_ref`/바인딩 변경 | 오프셋 복구 성공, 미승인/변조/위반 100% 거부, 라이브 DB 무변경 |
| **Phase 4 & 빌드 불변량** | `lan_peer` 이전 2개 버전 업그레이드 테스트, `FolderTarget::put_bytes_if_absent` 초기화 경합, `cargo fmt/clippy(양쪽 피처)/test`, `cargo tree -i aws-lc-rs` 0건, `pnpm check`, `pnpm test:run`, `pnpm check:layout`, Windows ↔ Android arm64(API 37) 실기기 검증 | 경고 0건, `aws-lc-rs` 0건, CSP 위반 0건, 크래시 0건 |

---

## 10. 확정된 사용자 결정 사항

1. **구현 우선순위**: **Phase 1(공통 토대) → Phase 2(모드 A: 직접 데이터 이전) → Phase 3(모드 B: 앱-투-앱 + 모바일 브라우저 무이전 원격 대화) → Phase 4(LAN 직접 증분 동기화 & mDNS)**.
2. **모바일 브라우저 접속**: Phase 3 정식 포함(`/` SPA 서빙, `:viewPort` 분리 `htmlViewV1`, `fetch()` SSE + `__Host-` 쿠키 + CSRF, `chat` 상한, 호스트 승인 모달 + Tailscale HTTPS 권장).
3. **API 키 이전 정책**: **기본 OFF**. 양방향 모두 복원 이후 명시적 옵트인 + 송신/수신 측 승인 모달 + 60초 1회용 그랜트(`bound_target` + `secret_ref` 재검증)로만 이관.
