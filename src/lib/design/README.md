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

### 답장 속 부품

AI가 답장 안에 놓는 부품은 `src/pages/story/Rendered.svelte`가 그려요. 테마는 `data-part`를 잡아 색뿐 아니라 모양도 바꿔요. 예: 게이지는 픽셀 테마에서 칸, 티켓에서 도장, 꽃 테마에서 고리예요.

| 이름 | 부품 |
|---|---|
| `card`, `card-title` | 카드(`Box`)와 제목. 제목은 표(`Table`)와 펼치기(`Fold`)에도 있어요 |
| `card-stack`, `card-row`, `card-grid` | 쌓기, 한 줄, 격자(`data-columns`) |
| `card-text`, `card-image`, `card-caption`, `card-badge`, `card-divider` | 글, 이미지와 설명, 배지, 구분선 |
| `card-bar`, `card-bar-label`, `card-bar-value`, `card-progress` | 게이지. 얼마나 찼는지는 `--share`(0–1) |
| `card-stat`, `card-stat-label`, `card-stat-value`, `card-stat-note` | 이름 붙은 값 하나 |
| `card-table`, `card-fold` | 표, 펼치기 |
| `card-button`, `card-choice` | 버튼, 선택지 |

색은 `data-tone`(`gray`, `green`, `blue`, `purple`, `yellow`, `red`, `paper`)으로 와요. 테마의 색상 토큰이 그대로 들어와서, 채움은 `--tone`(`--color-red-fill`), 글자와 바탕은 `--tone-ink`와 `--tone-ground`(`--color-red-text`, `--color-red-soft`)예요. 직접 섞지 않아요. 카드의 면과 버튼에는 색을 쓰지 않아요. 버튼은 글자색 바탕에 `--color-main` 글자예요. `white`, `butter`, `kakao`는 기본 모양을 그대로 써요.

## 검사

- `node src/lib/design/check/check-tokens.mjs`: 직접 적은 값, 없는 토큰, 안 쓰는 토큰
- `node src/lib/design/check/check-contrast.mjs`: 테마마다 글자와 바탕의 대비 4.5:1
- `pnpm check:layout`: 줄 맞춤. 견본을 채운 앱의 모든 화면과 옆 패널을 Edge나 Chrome에서 넓은 창과 좁은 창으로 열어, 끝선에서 조금 벗어난 것을 px로 알려요. 30초쯤 걸리고, 화면을 고쳤으면 돌려요. 새 화면은 `src/dev/layout.ts`의 목록에 더해요

### 줄 맞춤 규칙

- 끝선은 버튼 상자가 아니라 **보이는 그림**으로 맞춰요. 줄 끝의 아이콘 버튼은 `--bleed-icon`(32px 버튼)이나 `--bleed-icon-small`(24px 버튼)만큼 밖으로 내밀어요
- 옆 패널은 `Panel.svelte`가 줄 끝 버튼을 알아서 맞춰요. 패널마다 따로 여백을 주지 않아요
- 제목은 화면마다 같은 높이에서 시작해요. 제목 옆에 버튼이 있든 없든 같아요
- 일부러 줄 밖에 두는 것에는 `data-free`를 붙여요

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
- 버터: 본문의 둥근 모서리가 없어요. 사이드바 윗줄은 검색칸 대신 여닫기, 설정, 통합검색, 이전 화면, 다음 화면 버튼이에요.
- 폰 홈: 전화 앱은 없어요. 전화는 대화방에서 걸어요.
- 설정: 보던 화면 위에 뜨는 창이에요(`pages/settings/SettingsDialog`). 폰에서는 아래에서 올라오는 시트예요. 주소는 `#/settings/…` 그대로이고, 뒤의 화면은 `router.page`예요. 창 안에서 `Dialog`를 쓰면 새 창이 아니라 다음 화면이 돼요(`ui/stage.svelte.ts`). 사이드바에는 메뉴 대신 통합검색 왼쪽의 톱니가 있어요.
- 설정: 단축키와 코어 플러그인 화면은 앱에 그 기능의 설정이 없어서 없어요.

## 아직 옮기지 않은 것

게임 모드(`game/`, VN 테마). 필요한 토큰은 원본 zip에서 다시 가져와요.
