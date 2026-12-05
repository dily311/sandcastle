# 샌드캐슬

ai 채팅앱. svelte + tauri + pure css + pixi.js, Windows·Android. 계획은 `plans/roadmap.md`(번호 = 커밋 단위), 결정 근거는 `docs/`의 ADR.

## 원칙 (자동 검사로 못 잡는 판단)

- 새 기능은 기본 off인 코어 플러그인(`src-tauri/src/sys/plugins.rs`). 꺼진 기능은 리소스를 쓰지 않는다.
- 유료 호출은 사용자가 실행했거나 별도 스위치(기본 off)가 켜졌을 때만. 실패해도 자동 재시도 없음.
- 프롬프트는 영어, 하드코딩 금지(사용자가 수정·확인 가능해야 함).
- 비밀(키·토큰)은 OS keyring(`service/secret_store.rs`)에만.
- 지우기·덮어쓰기는 확인을 받고 가능하면 원본을 남긴다.
- 플러그인 간 종속 금지. 같은 기능의 플러그인이 있으면 새로 만들지 말고 확장·통합한다.
- 하위 호환 레이어·마이그레이션 스크립트 없이 낡은 것은 바로 지운다. 가장 단순한 구현, 성숙한 라이브러리 우선.
- 화면은 보조 설명 글 대신 배치·위계·기본값으로 설명한다. 설명 줄은 요금·되돌릴 수 없음·실패 이유에만.
- "결정 필요"로 적힌 roadmap 항목은 합의 전 구현 금지. 합의는 ADR에 기록.
- 이미 있는 마이그레이션 파일은 한 글자도 고치지 않는다(백업 체크섬).

## 브랜치·커밋

- `dev`에서만 작업, `main` 직접 커밋·push 금지. force push·`--no-verify` 금지.
- 커밋·push·PR은 요청이 있을 때만. 커밋 메시지는 한국어.
- 보고는 정직하게: 실패·건너뜀·확인 못 한 것을 숨기지 않는다.

## 검증

`pnpm check`, `pnpm test:run`, `cd src-tauri && cargo fmt --check && cargo test && cargo clippy --all-targets`. IPC 변경 시 `cargo run --bin export-bindings`(CI가 검사).
