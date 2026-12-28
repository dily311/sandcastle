# 디자인

샌드캐슬 디자인 시스템(`desgin/sandcastle-design-system.zip`)에서 앱에 옮긴 것이에요.

| 곳 | 들어 있는 것 |
|---|---|
| `tokens/` | `global.css`는 재료, `fixed.css`는 테마가 바꾸지 않는 값, `theme.css`는 테마가 바꾸는 값, `icons.css`는 아이콘, `base.css`는 누름·초점 같은 공통 모양 |
| `themes/` | 고르는 테마. 기본은 `index.ts`의 `DEFAULT_THEME`(버터). `kakao`는 일코 모드의 테마 |
| `check/` | 검사 두 개. `pnpm test:run`에서도 돌아요 |

부품은 `src/ui`, 화면 틀은 `src/app`, 화면은 `src/pages`에 있어요. 앱의 글자(ko, en)와 동작을 그대로 쓰려고 부품은 폴더째 넣지 않고 구조와 스타일을 옮겼어요.

## 규칙

- 부품에 색, 시간, 굵기, 레이어를 직접 적지 않아요. `src/ui`에는 크기도 적지 않아요.
- 화면의 구역은 `data-region`(`nav`, `main`, `panel`, `popover`, `composer`)으로 자기 바탕과 입력칸의 색을 받아요. 카드 안에는 `--color-input: var(--color-input-card)`를 같이 줘요.
- 누를 수 있는 것은 `sc-press`를 붙이고 `--press-*`만 바꿔요. 올림 색은 반투명이라 바탕색 대신 그 위에 덮어요.
- 강조색은 주요 버튼, 막대, 읽지 않은 수에만 써요. 고른 카드의 테두리는 글자색이에요.
- 메시지와 장 머리의 `data-part`는 테마가 자리를 다시 놓을 때 잡는 이름이에요. 지우거나 바꾸면 인쇄물 테마가 깨져요.

## 검사

- `node src/lib/design/check/check-tokens.mjs`: 직접 적은 값, 없는 토큰, 안 쓰는 토큰
- `node src/lib/design/check/check-contrast.mjs`: 테마마다 글자와 바탕의 대비 4.5:1

## 앱에서 다르게 만든 것

- 기억 지도(`MemorySpace`): 앱에는 임베딩이 없어서, 기억에 같이 나오는 낱말로 자리를 계산해요(`src/app/side/space.ts`). 뜻이 아니라 낱말이 비슷한 것끼리 모여요.
- 유저 스크립트: STscript를 저장해 두고 + 메뉴에서 직접 실행해요. 자동 실행과 JavaScript는 `plans/user-scripts.md`의 계획대로 나중이에요.
- 에이전트: `asideGenerateV1`로 물어요. 대화는 라이브러리 항목(`agent_chat`)으로 이야기마다 저장되고, 이야기의 사건이 아니에요. 그림은 붙일 수 없어요.

- 메시지 아래 줄: 모델과 걸린 시간은 답변마다 `metaJson.written`에 남아요. 이 기록이 생기기 전의 답변에는 없고, 일코 모드에서는 보이지 않아요.
- 옆 패널의 탭: 분기, 폰, 자동 스크립트 탭이 더 있어요. 시안에는 목차에 분기가 같이 있어요.
- 맨 윗줄과 설정, 라이브러리, 월드인포의 바탕은 모든 테마에서 본문과 같은 색이고, 카드가 옅은 면이에요.
- 터미널: 원본 zip의 가브리엘이에요. 앱의 부품에 맞춰 선택자를 다시 썼어요.
  - `message-log`(정보 한 줄), `message-face`의 `data-label`, `face`, `thoughts`, `writing`, `chapter-picture`, `inverse`는 이 테마가 잡는 이름이에요. 다른 테마에서는 모습이 바뀌지 않아요.
  - 정보 한 줄은 말풍선, 카드, 대본 모양에서는 나오지 않아요. 이야기 글의 크기는 줄이지 않고 설정을 따라요.
  - 표지의 지지직거림은 `themes/terminal/burst.ts`가 때를 정해요.
- 버터: 본문의 둥근 모서리가 없어요. 사이드바 윗줄은 검색칸 대신 여닫기, 통합검색, 이전 화면, 다음 화면 버튼이에요.
- 폰 홈: 전화 앱은 없어요. 전화는 대화방에서 걸어요.
- 설정: 단축키와 코어 플러그인 화면은 앱에 그 기능의 설정이 없어서 없어요.

## 아직 옮기지 않은 것

게임 모드(`game/`, VN 테마). 필요한 토큰은 원본 zip에서 다시 가져와요.
