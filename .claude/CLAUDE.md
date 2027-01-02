# 샌드캐슬

ai 채팅앱 (svelte + tauri + pure css + pixi.js, Windows·Android). 나를 위한 앱.

- 북극성: 캐릭터가 하나로 이어진 시간 속에 살아 있다. 가장 중요한 축은 기억의 유지와 회상이다. 이 느낌을 강하게 하지 않는 기능은 핵심이 아니다. 설계: `plans/v2-design.md`, 지금 할 일: `plans/current-milestone.md`(설계 원본 [Claude 문서](https://claude.ai/artifact/MCoeTfCmVzhcf2BUtHTRbL)). 디자인: `src/lib/design/README.md`(색·간격·글꼴은 `src/lib/design/tokens`의 토큰만 쓴다)
- 기능을 만들기 전에 시나리오(누가, 무엇을 누르고, 무엇을 보나)를 먼저 적고 시험으로 만든다.
- 새 표·새 meta 키를 만들기 전에 이야기의 사건(channel·kind·audience)으로 표현할 수 없는지 먼저 확인한다.
- 기억: 사건은 지우지 않는다. 일기·요약은 다시 만들 수 있는 캐시다. 이야기의 장면은 AI가 작가다: 그 이야기의 모든 것을 읽고, 누가 무엇을 아는지 살려 쓰는 것은 작가의 몫이다. 폰(문자·단체방·통화·피드)에서는 그 사람이 겪은 것 밖을 보지 않는다.
- 기본은 대화 기능뿐. 폰·메모리·스케줄·게임 같은 기능은 코어 플러그인(`src-tauri/src/sys/plugins.rs`). 유료 호출이 있는 플러그인은 기본 off이고, 켜는 것이 그 안의 자동 호출까지 동의한 것이다(동의만을 위한 off 스위치를 플러그인 안에 또 두지 않는다. "먼저 연락" 같은 기능 설정은 별개). 자동 재시도 없음, 예산 한도가 있으면 넘지 않는다.
- AI 프롬프트는 영어, 하드코딩 금지(`AppPrompts`에 등록해 사용자 편집 가능하게).
- 비밀(키·토큰)은 OS keyring(`service/secret_store.rs`)에만. 이미 있는 마이그레이션 파일은 수정 금지 — 새 것은 `crates/story-core/`에 다음 번호로 더하고 `sync_core::migrations()`에 올린다.
- 하위 호환 레이어 없이 낡은 것은 바로 삭제. `main` 직접 커밋·force push 금지, 커밋·push·PR은 요청 시에만(커밋 메시지 한국어).
- 주석 최소화. 코드가 주석이 되게 할 것.
- 검증: `pnpm check`, `pnpm test:run`, `pnpm check:layout`(화면을 고쳤을 때), `cargo fmt --all --check`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`.