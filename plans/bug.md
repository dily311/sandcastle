# 남은 버그·미검증 항목 (2027-01-02 정리)

> 기준: `v3` 코드 커밋 `47b00144` 검토 후, 구현 및 테스트가 완료된 12/31 항목을 제거하고 미검증·부분 잔여 항목만 남김. 전체 진행 우선순위는 [neon-handoff-2027-01-02.md](neon-handoff-2027-01-02.md) 참고.

## 시메지 (데스크톱 위젯)

- **다른 이미지를 넣어도 움직이지 않는 버그 (코드 점검 확인)**:
  - `src/widget/shimeji/ShimejiWidget.svelte:25,74`: `const freeze = view.reducedMotion || motion.matches` — Windows 시스템 설정의 "애니메이션 효과"가 꺼져 있으면(`prefers-reduced-motion: reduce`), 앱 내 `reducedMotion`이 OFF여도 강제로 `sit` 고정되고 `tick()`이 즉시 종료되어 전혀 이동하지 않음.
  - `src/widget/shimeji/shimejiMachine.ts:21-34` 및 `src/pages/settings/ShimejiGroup.svelte:154-179`: 이미지를 `still`(기본 이미지)이나 단일 정지 이미지로만 넣으면 `walk` 슬롯이 비어 `frozen: true` 정지 프레임으로만 떨어지며, 슬롯 편집 후 하단 `저장`/`시작` 버튼을 누르기 전에는 위젯에 반영되지 않음.
  - `src/widget/shimeji/playback.ts:38-52`: 디코딩 메모리 총량(32MB) 초과 또는 `ImageDecoder` 실패 시 오류를 삼키고 빈 프레임 `[]`을 반환해 화면/모션이 멈출 수 있음.
  - `src-tauri/src/shimeji.rs:463-474`: 42ms 걷기 틱마다 `SetWindowRgn`을 재적용하며 실패 시 `rt.hidden = true`로 조용히 정지/숨김 처리됨.
- **중력 및 폴더/창 위 행동 미구현**:
  - `src-tauri/src/shimeji/placement.rs`·`shimejiMachine.ts`: 현재 `walk`/`sit`/`sleep` 3상태의 1차원 수평 이동(`rel_x`)만 존재. 드래그 후 놓았을 때(`Action::Drop`) 중력 낙하가 없어 공중에 그대로 머물며, 바탕화면 폴더 아이콘이나 열린 창 상단 테두리에 올라앉기/매달리기 행동이 미구현 상태.

## 남은 기능·선택 확인 (P1)

- **설정 > 그림체 (NAI Vibe 생성 연동)**: PNG/WebP EXIF 메타데이터 표시 및 별도 Vibe 참조 이미지 로컬 등록 UI는 완료(`849f014b`, `23e06a95`, `고급 설정 · NovelAI`로 접힘 정리). 실제 Vibe 생성 API 연동은 요청 형식·시험 조건 확인 후 진행 (`neon-handoff-2027-01-02.md` P1).
- **메모리 — 챕터별 원문 메시지 수 조절**: 챕터 요약 on/off 및 챕터별 원문 수 설정은 반영되었으나(`60102939`, `ChapterSummaries.svelte`), 현재 `5~10` 선택 드롭다운(`Select`) 방식임. 자유 숫자 `input`이 필요한지 선택 확인.
- **낙관적 UI 확대 검토**: 캐릭터/페르소나 목록 소프트 삭제(`PeoplePage.svelte`, `0bc2fbf5`)에는 반영됨. 이야기 목록(`StoriesPage.svelte`) 등 다른 소프트 삭제 경로에도 동일 패턴을 확대할지 선택 항목으로 검토.
