# 샌드캐슬 (Sandcastle)

캐릭터가 하나로 이어진 시간 속에 살아 있는 개인용 AI 채팅 앱입니다. Windows와 Android에서 돌고, 앱 서버는 없습니다.

v3는 백엔드가 마감된 상태이고 화면은 새로 만드는 중입니다. 지금 `src/`에 있는 화면은 기능을 확인하는 시험용입니다.

## 구조

- **사건 로그**: 채팅, 문자, 통화, SNS, 선톡이 모두 같은 이야기의 사건입니다. 분기는 바뀐 사건만 따로 가집니다.
- **기억**: 그 사람이 겪은 사건에서만 뽑고 떠올립니다. 요약은 언제든 다시 만들 수 있습니다.
- **기기 간 동기화**: 폴더나 Google Drive에 암호화해서 올립니다.

| 위치 | 하는 일 |
|---|---|
| `crates/story-core` | 사건, 분기, 휴지통, 선톡 일정, 마이그레이션 |
| `crates/memory-core` | 기억 추출, 압축, 회상 |
| `crates/provider-core` | OpenAI 호환, Claude, Gemini, Vertex AI, NovelAI, 예산, 토큰 계산 |
| `crates/sync-core` | 암호화 동기화, 백업, blob |
| `crates/task-core` | 중단과 재시작을 견디는 작업 실행 |
| `crates/tavern` | SillyTavern 형식, ZIP, 변수 |
| `src-tauri` | Tauri 명령, 알림, Android 연결 |
| `src` | 화면 (Svelte 5) |

API 키는 Windows에서는 자격 증명 관리자에, Android에서는 앱 전용 저장소에 둡니다.

## 실행

```bash
pnpm install
pnpm tauri dev
pnpm tauri android dev
```

Android 디버그 빌드는 앱 ID에 `.dev`가 붙어 정식 앱과 나란히 설치됩니다.

## 검사

```bash
pnpm check
pnpm test:run
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`src/lib/bindings.ts`는 Rust 명령에서 만듭니다. 명령을 바꾸면 `cargo run --bin export-bindings`를 다시 실행합니다. 계약 동결과 릴리스 절차는 [plans/v3-release.md](plans/v3-release.md)에 있습니다.

## License
This project is licensed under the **GNU Affero General Public License v3.0 (AGPL-3.0)** - see the [LICENSE](LICENSE) file for details.

요약: 개조 재배포 다 가능. 출처와 소스코드 공개 필수
다만 개조 재배포 시 문제 책임 소재는 해당 프로젝트에 없음
개조버전 오류에 대한 문의의 경우 이곳에 남기지 말것

## Third-party data
`crates/provider-core/assets/gemma4-pieces.bin` is derived from the tokenizer of [Gemma 4](https://huggingface.co/google/gemma-4-E4B-it) by Google, licensed under Apache-2.0.

The icons of the music player are from [Lucide](https://lucide.dev), licensed under the ISC License (Copyright (c) Lucide Contributors).

`src/styles`의 글꼴 Plus Jakarta Sans와 Pretendard는 SIL Open Font License 1.1입니다.
