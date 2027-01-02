# 남은 버그·미검증 항목 (2027-01-02 정리)

> 기준: `v3` 코드 커밋 `47b00144` 검토 후, 구현 및 테스트가 완료된 12/31 항목을 제거하고 미검증·부분 잔여 항목만 남김. 전체 진행 우선순위는 [neon-handoff-2027-01-02.md](neon-handoff-2027-01-02.md) 참고.

## 시메지 (데스크톱 위젯)

- **실기 수동 검증 남음 (코드 구현·단위 테스트 완료)**:
  - 정지 버그 4건(OS `prefers-reduced-motion` 강제 정지, 드래그 IPC 경합/해제 누수, `ImageDecoder` 실패 시 투명화·예산 누수·재시도 잠금, `SetWindowRgn` 일시 실패 시 영구 숨김) 및 중력·열린 창 상단·바탕화면 폴더/바로가기 아이콘 착지(`physics.rs`, `occlusion.rs`, `surfaces.rs`, `ShimejiWidget.svelte`, `playback.ts`, `ShimejiGroup.svelte`) 구현과 단위 테스트(Rust 33건, 프론트엔드 41건) 완료.
  - 실제 Windows 데스크톱 실환경 확인 항목: Windows 애니메이션 효과 OFF 상태에서 이동, 100%/150% 혼합 DPI 다중 모니터 드래그, 열린 앱 창 이동·최소화·닫기·부분 가림, 바탕화면 폴더/바로가기 아이콘 위 착지 및 Explorer 재시작 복구.

## 남은 기능·선택 확인 (P1)

- **설정 > 그림체 (NAI Vibe 생성 연동)**: PNG/WebP EXIF 메타데이터 표시 및 별도 Vibe 참조 이미지 로컬 등록 UI는 완료(`849f014b`, `23e06a95`, `고급 설정 · NovelAI`로 접힘 정리). 실제 Vibe 생성 API 연동은 요청 형식·시험 조건 확인 후 진행 (`neon-handoff-2027-01-02.md` P1).
- **메모리 — 챕터별 원문 메시지 수 조절**: 챕터 요약 on/off 및 챕터별 원문 수 설정은 반영되었으나(`60102939`, `ChapterSummaries.svelte`), 현재 `5~10` 선택 드롭다운(`Select`) 방식임. 자유 숫자 `input`이 필요한지 선택 확인.
- **낙관적 UI 확대 검토**: 캐릭터/페르소나 목록 소프트 삭제(`PeoplePage.svelte`, `0bc2fbf5`)에는 반영됨. 이야기 목록(`StoriesPage.svelte`) 등 다른 소프트 삭제 경로에도 동일 패턴을 확대할지 선택 항목으로 검토.
