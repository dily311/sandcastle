# v3 백엔드 마감과 릴리스 절차

기준일 2026-12-26. 화면(`src/`)은 이 문서와 `src/lib/bindings.ts`의 계약 위에서 만든다.

## 계약 동결

- 화면이 쓰는 계약은 `src/lib/bindings.ts` 하나다. Rust에서 `cargo run --bin export-bindings`로 만들고, 저장된 파일과 다르면 `committed_bindings_match_exported_contract` 테스트가 실패한다.
- 지금부터 명령과 형식은 **더하기만** 한다. 이름을 바꾸거나 칸을 빼야 하면 이 문서에 이유를 적고 화면과 함께 고친다.
- 새 명령을 더하면 `src/lib/ipc/*Mock.ts`에도 같은 모양을 넣는다(`pnpm check`가 빠진 것을 잡는다).

## 이번에 더한 것

| 영역 | 명령 | 알아 둘 것 |
|---|---|---|
| NovelAI | 공급자 종류 `novelai` | 약관이 사람이 시작한 생성만 허용한다. 선톡, 선톡이 부르는 스케줄, 기억 작업은 `PROVIDER_MANUAL_ONLY`로 거절된다 |
| 파일 | `file_stage_v1`, `file_out_v1`, `file_read_v1`, `tavern_import_archive_v1`, `tavern_export_archive_v1`, `assets_import_zip_v1` | 큰 파일은 경로로 주고받는다. 경로가 없는 곳(Android 고르기 창, 끌어다 놓기)은 `file_stage_v1`로 1MB씩 올리고, 내보낸 큰 파일은 `file_out_v1`·`file_read_v1`로 읽는다. 진행률은 `ArchiveProgressV1` 이벤트 |
| 꾸미기 | `sticker_pack_import_v1`, `font_import_v1` | 라이브러리 항목이라 삭제·복원·동기화가 같다. 스티커 글은 `<sticker>팩/이름</sticker>` |
| 변수 | `story_variables_v1`, `story_variable_history_v1`, `story_variables_set_v1` | 본문의 `<updateVar>…</updateVar>`는 화면에서 감춘다. 상태창 HTML은 격리된 프레임에서 그린다 |
| 이야기 미리보기·길이 | `story_previews_v1`, `story_lengths_v1`, `story_casts_v1` | 이야기 카드에 쓸 마지막 장면 글(페르소나가 본 것만), 분기 그래프용 줄 번호, 모든 이야기의 등장인물 |
| 이야기 카드·렌더링 | `story_cards_render_v1`, `story_cards_list_v1`, `story_card_preview_v1`, `story_render_entries_v1`, `html_view_v1`, `tokens_count_v1` | 본문의 `<Item …>` 같은 태그를 그릴 부품 나무로 바꾼다. 화면은 부품 9종만 그리면 된다. 설정 `storyCards`(기본 꺼짐)는 AI가 새로 쓰는 것만 막고, 이미 있는 카드는 늘 그린다. 틀은 라이브러리 `story_card` |
| 진행자 카드·장면 | `host_get_v1`, `host_cast_upsert_v1`, `host_cast_reorder_v1`, `host_cast_remove_v1`, `host_cast_copy_v1`, `host_cast_from_lorebook_v1`, `story_start_v1`, `scene_absent_get_v1`, `scene_absent_set_v1` | 여러 인물이 사는 진행자(다인봇) 카드의 출연진 관리, 이야기 한 번에 시작, 장면에 없는 인물 지정 |
| 페이지네이션·목록 | `people_page_v1`, `library_page_v1`, `story_page_v1`, `story_outline_v1`, `story_position_v1`, `story_pictures_v1`, `story_delete_events_v1`, `blob_list_images_v1` | 긴 이야기와 많은 목록을 필요한 만큼만 나눠 읽고, 여러 메시지를 한 번에 삭제 |
| 일상 폰·선톡 | `phone_owners_v1`, `phone_profile_generate_v1`, `thread_clear_v1`, `thread_export_v1`, `outreach_look_v1`, `schedule_get_proactive_policy_v1`, `routine_generate_v1` | 연락처·프로필, 대화방 비우기·내보내기, 선톡 정책 조회·엔진 평가, 주간 일과 생성 |
| 모델·단가·형식 | `provider_model_catalog_v1`, `provider_model_price_v1`, `provider_set_model_price_v1`, `prompt_formats_v1` | 가격표에 없는 모델의 사용자 단가 저장과 내장 유틸 프롬프트 출력 형식 조회 |
| 번역·음성·그림·보조 생성 | `translate_v1`, `speech_v1`, `image_generate_v1`, `image_prompt_v1`, `chapter_summarize_v1`, `aside_generate_v1` | 번역·음성·그림은 기본 꺼짐(설정 `media`에서 켠다). 그림은 `notice:illustrations` 채널의 `illustration` 사건으로 남는다. `chapter_summarize_v1`은 챕터 요약, `aside_generate_v1`은 `/gen` 보조 호출 |
| 삭제 | `trash_purge_v1`, `data_reset_all_v1`, 설정 `deletePermanently` | 전체 초기화는 앱을 다시 켠다. Android는 닫히기만 한다 |

`kind`가 `variables`인 사건은 이야기 글이 아니다. 채널을 정하지 않고 목록을 읽을 때 화면에서 뺀다.

## 계약 변경(삭제·이름 변경) 기록

계약 동결 이후 화면과 함께 고친 파괴적 변경과 이유다.

| 변경 항목 | 내용 | 이유 |
|---|---|---|
| `library_soft_delete_v1` → `library_delete_v1` | 명령 이름 변경, `item_ids: Vec<String>` 다건 입력, `LibraryDeleteResultV1` 삭제 후 `bool` 반환 | 여러 라이브러리 항목을 한 번에 삭제하고 영구 삭제 여부만 돌려주도록 단순화 |
| `story_soft_delete_v1` / `SoftDeleteResultV1` | `target_id: String` → `target_ids: Vec<String>`, `permanent: bool` 추가 | 여러 이야기 일괄 삭제와 바로 영구 삭제 옵션(`deletePermanently`) 지원 |
| `BudgetPolicyV1` / `SetBudgetPolicyInputV1` | `auto_paid_enabled: bool` 삭제, 에러 코드 `PAID_CALL_DISABLED` 삭제 | 전역 자동 호출 스위치를 없애고 기능별 옵션(`memorySummaries`, 이야기의 선톡 설정)으로 제어. NovelAI 제한은 `PROVIDER_MANUAL_ONLY`로 분리 |
| `NotifySettingsV1` | `kinds: NotifyKindsV1` 필드 및 `NotifyKindsV1` 타입 삭제 | 알림 종류별 개별 토글을 없애고 일코 모드·방해 금지·소리 설정으로 단순화 |
| `surface_delete_thread_v1` / `DeleteThreadInputV1` | 명령 및 입력 타입 삭제 | 대화방 삭제 대신 내용 비우기(`thread_clear_v1`)와 연락처 관리(`phone_owners_v1`)로 대체 |
| `app_settings_reset_prompts_v1` | 명령 삭제 | 유틸 프롬프트 칸을 비우면 기본값으로 복원되도록 `app_settings_set_v1`에 통합 |

## 기존 DTO·설정 확장

기존 Phase 0~6 계약과 앱 설정에 더해진 주요 칸이다.

- **Phase 0~6 DTO**: `ProgressSnapshotV1.reasoning`, `StartGenerateInputV1.narrator`·`attachments`, `CacheDiagnosticV1.input_tokens`, `LibraryKindV1`(`sticker_pack`·`font`·`status_panel`·`story_card`·`theme`), `PromptPreviewV1`(`input_tokens`·`history_tokens`·`history_messages`·`max_output_tokens`·`max_context_tokens`), `MemoryExtractOutcomePayloadV1.dropped_items`, `StoryThreadV1.last_message`, `ProactivePolicyV1.failing`, `SyncRunOutcomePayloadV1`(`pieces_sent`·`pieces_received`·`blobs_restored`·`blobs_lost`), `SyncMergeRecordV1.original_is_theirs`, `BackupExportResultV1`(`blobs_lost`·`used_percent`).
- **확장 계약 DTO·에러 코드**: `UpdateStoryInputV1.meta_patch_json`, `GenerateActionInputV1.narrator`, `TavernExportChatJsonlInputV1.include_reasoning`, `TranslateInputV1.story_id`, `AsideInputV1`, `FilePieceV1`, 에러 코드 `PROVIDER_UNREACHABLE`·`MEMORY_OFF`.
- **앱 설정 (`AppSettingsV1`, `UtilityPromptsV1`)**: 테마·표시(`theme`, `disguiseTheme`, `colorMode`, `textLook`, `messageLook`, `reasoning`, `windowFrame`), 기본 페르소나(`defaultPersonaId`), 본문·미디어(`storyCards`, `externalMedia`, `media.inputLanguage`), 기억(`memorySummaries`, `memoryAutoExtract`, `memoryExtractEvery`, `memoryModel`, `chapterRecent`), 유틸 프롬프트 16종(`memoryQuery`, `recall`, `notes`, `cards`, `author`, `speakers`, `narrator*` 4종, `chapterSummary`, `aside`, `routine`, `phoneProfile`, `call`, `transfer`).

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
- 아래는 [archive/v3-backend-spec.md](archive/v3-backend-spec.md)의 B3에서 이어진다.
- 두 기기의 선톡 중복 방지, 안 쓰는 blob 정리. (동기화 증분화·형식 2, 줄 수 한도 없는 백업, 기억 동기화는 반영 완료.)
