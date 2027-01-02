# Sandcastle v3 작업 규칙

## Git 및 커밋
- 이 저장소에서 요청받은 변경을 마치면 관련 검증을 거쳐 이번 작업분만 바로 로컬 Git 커밋한다. 사용자가 별도로 요청하지 않은 기존 변경(예: 작업 전부터 dirty 상태인 `plans/*`, `desgin/` 등)은 절대 스테이징하거나 포함하지 않는다.
- 변경이 없는 검토에는 빈 커밋을 만들지 않는다. 원격 푸시는 요청받았을 때만 한다.

## 소통 및 진행 방식
- 사용자에게는 항상 **한국어**로 응답하고, 서브에이전트 및 외부 CLI 에이전트(`codex`, `claude`)와의 대화·프롬프트는 토큰 절약을 위해 **영어**를 사용한다.
- 계획 승인 후에는 사용자 검토가 꼭 필요하거나 할당량이 소진된 경우에만 멈추고, 그 외에는 자율적으로 끝까지 진행한다.

## Sandcastle v3 품질 불변량
- **Rust**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace --all-targets --features phase0-fault-inject -- -D warnings`에서 경고 0건을 유지한다(`#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]`).
- **IPC 바인딩**: Tauri 커맨드·타입을 수정하면 `cargo run --manifest-path src-tauri/Cargo.toml --bin export-bindings`를 실행하고 `git diff --exit-code src/lib/bindings.ts` 0-diff를 확인한다.
- **프론트엔드 디자인 토큰**: `src/{app,pages,ui}/**/*.svelte`에서는 원시 색상(hex/rgb/oklch)·원시 크기·`font-weight` 숫자·`opacity`·`z-index`·`ms`를 직접 쓰지 않고 디자인 토큰만 사용하며, `pnpm check`(0 오류·0 경고)와 `src/styles/tokens.test.ts`(토큰 검사 + 4.5:1 대비)를 반드시 통과시킨다.
- **UI 간결성·중복 표시 금지**: 읽는 것도 사용자 비용이다. 같은 제목·상태·배지·라벨을 한 화면이나 한 행에 두 번 중복 표시하지 않는다(예: 상단 헤더와 하위 섹션에 같은 제목 반복 금지, 행 부제와 우측 배지에 `항상 전송` 같은 상태 문구 중복 금지, 그룹 제목과 첫 행 라벨 중복 금지). 불필요한 구분선·중복 버튼·과도한 버튼 크롬도 두지 않는다.
- **불필요한 마스터 토글 금지 및 아이콘 버튼 강약 조절**: 사용자가 직접 추가하는 규칙·스니펫·항목(예: 프리셋 정규식)은 추가 즉시 활성화하며 별도의 ‘전체 사용’ 마스터 토글을 두지 않는다. 추가(`+`), 내려받기(`download`) 같은 보조 액션은 일반 `<Button>` 대신 `<IconButton>`을 사용해 화면의 시각적 강약을 조절한다.
- **라이브러리·마이그레이션 분리**: 전역 수동 스크립트(`kind = 'user_script'`, `scope = 'global'`)와 스토리 자동 스크립트(`kind = 'story_script'`, `scope = 'story'`)를 혼용하지 않는다. 브랜치 통합 시 마이그레이션 번호가 충돌하면 신규 마이그레이션을 다음 번호로 재번호화하고 이전 두 버전에서의 업그레이드 테스트를 함께 둔다.
- **Android arm64 태그 포인터(TBI/MTE) 호환**: Android arm64 실기기는 상위 바이트 태그 포인터(`0xb4...`)를 사용하므로 크로스 컴파일 통과만으로 안전하다고 가정하지 않는다. `boa_engine`처럼 NaN-boxing을 기본 사용하는 크레이트는 `jsvalue-enum` 등 포인터 태그에 안전한 피처를 유지한다.

## Windows 셸·빌드 주의사항
- Windows PowerShell 5.1에서는 `&&` / `||` 대신 `;`와 `if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }`를 사용한다.
- `cargo`가 IDE `rust-analyzer` 등과 충돌해 `target/debug/incremental`에서 `os error 3`가 나면 `$env:CARGO_INCREMENTAL="0"`으로 재실행한다.
