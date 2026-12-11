# 샌드캐슬

ai 채팅앱 (svelte + tauri + pure css + pixi.js, Windows·Android).

- 새 기능은 기본 off 코어 플러그인(`src-tauri/src/sys/plugins.rs`). 유료 호출은 사용자 실행 또는 별도 off 스위치 켜짐 시에만(자동 재시도 없음).
- AI 프롬프트는 영어, 하드코딩 금지(`AppPrompts`에 등록해 사용자 편집 가능하게).
- 비밀(키·토큰)은 OS keyring(`service/secret_store.rs`)에만. 이미 있는 마이그레이션 파일은 수정 금지 — 1.0 기준판은 1000~1015(맥락별), 새 것은 1016부터 차례로.
- 하위 호환 레이어 없이 낡은 것은 바로 삭제. `main` 직접 커밋·force push 금지, 커밋·push·PR은 요청 시에만(커밋 메시지 한국어).
- 사용자가 쓴 HTML·CSS(카드 프레임 등)는 앱 DOM에 넣지 않는다: 허용 목록으로 거른 뒤(`shared/html/sanitize.ts`) SVG 그림으로만 그린다.
- 검증: `pnpm check`, `pnpm test:run`, `cd src-tauri && cargo fmt --check && cargo test && cargo clippy --all-targets`.
