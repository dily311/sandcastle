# v3 백엔드 마감과 릴리스 절차

기준일 2026-12-22. 화면(`src/`)은 아직 시험용이고, 이 문서의 계약 위에서 새로 만든다.

## 계약 동결

- 화면이 쓰는 계약은 `src/lib/bindings.ts` 하나다. Rust에서 `cargo run --bin export-bindings`로 만들고, 저장된 파일과 다르면 `committed_bindings_match_exported_contract` 테스트가 실패한다.
- 지금부터 명령과 형식은 **더하기만** 한다. 이름을 바꾸거나 칸을 빼야 하면 이 문서에 이유를 적고 화면과 함께 고친다.
- 새 명령을 더하면 `src/lib/ipc/*Mock.ts`에도 같은 모양을 넣는다(`pnpm check`가 빠진 것을 잡는다).

## 이번에 더한 것

| 영역 | 명령 | 알아 둘 것 |
|---|---|---|
| NovelAI | 공급자 종류 `novelai` | 약관이 사람이 시작한 생성만 허용한다. 선톡, 선톡이 부르는 스케줄, 기억 작업은 `PROVIDER_MANUAL_ONLY`로 거절된다 |
| 파일 | `file_stage_v1`, `tavern_import_archive_v1`, `tavern_export_archive_v1`, `assets_import_zip_v1` | 큰 파일은 경로로 주고받는다. 경로가 없는 곳(Android 고르기 창, 끌어다 놓기)은 `file_stage_v1`로 1MB씩 올린다. 진행률은 `ArchiveProgressV1` 이벤트 |
| 꾸미기 | `sticker_pack_import_v1`, `font_import_v1` | 라이브러리 항목이라 삭제·복원·동기화가 같다. 스티커 글은 `<sticker>팩/이름</sticker>` |
| 변수 | `story_variables_v1`, `story_variable_history_v1`, `story_variables_set_v1` | 본문의 `<updateVar>…</updateVar>`는 화면에서 감춘다. 상태창 HTML은 격리된 프레임에서 그린다 |
| 이야기 미리보기 | `story_previews_v1`, `story_casts_v1` | 이야기 카드에 쓸 마지막 장면 글(페르소나가 본 것만)과, 모든 이야기의 등장인물 |
| 이야기 카드 | `story_cards_render_v1`, `story_cards_list_v1`, `story_card_preview_v1` | 본문의 `<Item …>` 같은 태그를 그릴 부품 나무로 바꾼다. 화면은 부품 9종만 그리면 된다. 설정 `storyCards`(기본 꺼짐)는 AI가 새로 쓰는 것만 막고, 이미 있는 카드는 늘 그린다. 틀은 라이브러리 `story_card` |
| 번역·음성·그림 | `translate_v1`, `speech_v1`, `image_generate_v1`, `image_prompt_v1` | 기본 꺼짐. 설정 `media`에서 켠다. 그림은 `notice:illustrations` 채널의 `illustration` 사건으로 남는다 |
| 삭제 | `trash_purge_v1`, `data_reset_all_v1`, 설정 `deletePermanently` | 전체 초기화는 앱을 다시 켠다. Android는 닫히기만 한다 |

`kind`가 `variables`인 사건은 이야기 글이 아니다. 채널을 정하지 않고 목록을 읽을 때 화면에서 뺀다.

## 토큰 계산

`provider-core/src/tokens.rs`가 Gemma 4 어휘(Apache-2.0)로 센다. Gemini의 `countTokens`와 값이 같고, 다른 모델은 한글 등 비ASCII 조각에 2026년 12월 실측 비율을 곱한다. 어휘 파일은 `scripts/build-gemma-pieces.py`로 다시 만든다.

## 릴리스 순서

1. `node scripts/version.mjs <버전>`으로 `package.json`과 `Cargo.toml`을 함께 바꾸고 `CHANGELOG.md`를 적는다.
2. `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm check`, `pnpm test:run`. CI(`.github/workflows/ci.yml`)가 같은 것을 돌린다.
3. 태그 `v<버전>`을 올리면 `release.yml`이 Windows 설치 파일과 서명한 APK를 릴리스 **초안**에 올린다. `-alpha` 같은 꼬리가 있으면 시험판이다.
4. 초안을 확인하고 사람이 공개한다.

정식 번호 `3.0.0`은 새 화면이 붙은 뒤에 단다. 그 전까지는 `3.0.0-alpha.N`이다.

## 다음 마일스톤으로 미룬 것

- 게임·커뮤니티 플러그인 훅: 권한 격리, 샌드박스, 버전 폴더 설계가 먼저다.
- 아래는 [v3-backend-spec.md](v3-backend-spec.md)의 B3에서 이어진다.
- 동기화 증분화와 규모 한도, 기억 동기화, 두 기기의 선톡 중복 방지, 안 쓰는 blob 정리.
