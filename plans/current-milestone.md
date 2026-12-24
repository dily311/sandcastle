# 현재 마일스톤: v3 새 화면

> 지금 하고 있거나 곧 할 일만 둔다. 끝나면 여기서 지우고, 계획 문서는 `plans/archive/`로 옮긴다.
> 작업 규칙은 [CLAUDE.md](../.claude/CLAUDE.md), 지켜야 할 설계와 시나리오 S1~S9는 [v2-design.md](v2-design.md).

**기준일** 2026-12-22 · **버전** `3.0.0-alpha.1` · **브랜치** `v3`

백엔드는 마감했다. 이제 시험용 화면(`src/`)을 실제 앱으로 바꾼다. 새 화면이 붙으면 `3.0.0`을 단다.

## 딛고 서는 것

- **계약**: [v3-release.md](v3-release.md)와 `src/lib/bindings.ts`. 명령과 형식은 더하기만 한다.
- **화면 명세**: [Sandcastle Frontend Design Prompt](<design/Sandcastle Frontend Design Prompt.md>). 무엇을 어디에 두는지는 이 문서를 따른다.
- **디자인**: [design/HANDOFF.md](design/HANDOFF.md)와 토큰 [design/tokens.txt](design/tokens.txt). 시안 [design/sketchbook.txt](design/sketchbook.txt)은 확장자를 `.html`로 바꾸면 브라우저에서 열린다. 시안의 HTML과 스크립트는 옮기지 않고 Svelte 부품으로 다시 만든다.
- **목**: `src/lib/ipc/*Mock.ts`. 브라우저만으로 화면을 만들고 시험한다.

## 순서

단계마다 시나리오를 시험으로 먼저 적는다. 시나리오가 PC와 폰에서 되면 끝난 것이다.

| 단계 | 상태 | 남은 것 |
|---|---|---|
| **F0 뼈대**, **F1 첫 대화** | 끝 | |
| **F2 이야기 다루기** | 화면 있음 | 기분 스티커 |
| **F3 기억** | 화면 있음 | 기억 자동 정리, 도우미 탭 |
| **F4 폰과 생활** | 화면 있음 | 시대 스킨, 걸려 오는 전화, 피드에 인물이 스스로 쓰기 |
| **F5 서재와 읽기** | 화면 있음 | 테마의 배경 그림과 CSS 조각 |
| **F6 지키기** | 화면 있음 | 두 기기와 실제 Google Drive로 확인 |
| **F7 내보내기** | 안 함 | 접근성·다국어 점검, 디버그 심볼 분리, 푸시해서 CI와 릴리스 확인, `3.0.0` |

"화면 있음"은 시험과 브라우저에서 되는 것이다. 폰에서 확인한 것과 아닌 것은 아래 "확인 남은 것"에 있다.

## 백엔드에 더할 것

- **기분 스티커**(F2): 대사마다 붙는 기분 값이 없다. 변수로 표현할 수 있는지 먼저 본다.
- **기억 자동 정리**(F3): 정리는 누를 때만 한다. 스스로 하려면 유료 플러그인으로 만들어야 한다.
- **도우미 탭**(F3): 이야기 밖에서 줄거리를 묻는 대화. 작업 종류와 프롬프트가 없다.
- **피드에 스스로 쓰기**(F4): `feed`에서 답을 받으면 게시물이 아니라 말이 된다.

## 화면에서 지킬 것

- 본문과 카드의 글은 모델이 쓴 것이다. HTML은 격리된 프레임에서만 그리고, 카드 속성은 아는 값만 스타일로 바꾼다.
- `variables` 사건은 이야기 글이 아니므로 목록에서 뺀다.
- 64비트 수(`seq`, 시각, 금액)는 문자열로 온다. `Number`로 바꾸기 전에 범위를 본다.
- 돈이 드는 버튼은 누를 때만 호출한다. 자동 재시도는 없다.
- 모양과 수치의 원본은 [화면 규격](https://claude.ai/artifact/YN3Ms9xDuPTKPKUBDM4ZRX)이다. `plans/design/HANDOFF.md`와 다르면 규격이 이긴다.
- 글꼴은 화면이 IBM Plex Sans KR, 본문이 고운바탕이다(둘 다 OFL, 앱에 들어 있음). 색·간격은 `src/styles/tokens.css`만 쓴다. 테마가 정하지 않은 색은 그 파일 맨 아래에서 있는 색으로 만든다.
- 좁은 화면의 기준은 900px 하나다(`src/ui/screen.ts`의 `NARROW`). 메뉴와 창은 좁은 화면에서 아래에서 올라온다. `Menu`, `Select`, `Dialog`가 스스로 한다.
- 이미지를 고르는 곳은 모두 `choosePictures`(`src/app/choosing.svelte.ts`)를 부른다. 늘 저장된 이미지부터 보인다. 크게 보기는 `viewer.show`(`src/ui/viewing.svelte.ts`)다.
- 이야기마다의 대화 모양은 `metaJson.look`이다: 메시지(`style`: 소설, 말풍선, 메신저), 스킨(`skin`), 대사 옆 얼굴, 꽃잎, 북마크 색, 이미지. 스킨은 `main`에만 붙고 옆 칸에는 붙지 않는다. 앱 전체의 기본값은 아직 없다(Rust의 `TextLook`에 칸이 필요하다).
- 장면 사이의 문자와 통화는 본문에서 한 줄로 접힌다. 이야기의 맨 끝에 있는 것만 펼쳐져 있다.
- `src/ui`는 대화 페이지를 모른다(시험이 막는다).
- 화면의 글은 `src/i18n`의 ko와 en에 함께 넣는다. 한쪽이 빠지면 `pnpm check`가 실패한다.
- 서랍과 화면 이동은 브라우저 기록을 함께 쓴다(`src/app/router.svelte.ts`). 새로 여는 겹침 화면도 뒤로 가기로 닫혀야 한다. Android의 뒤로 가기는 `window.sandcastleBack`이 정한다. 떠 있는 창은 `src/ui/overlays.ts`에 등록하면 뒤로 가기가 가장 나중에 연 것부터 닫는다(`Dialog`와 `Popover`는 이미 한다).
- 옆으로 밀기는 서랍의 것이다. 옆으로 스크롤하는 부품은 `touch-action: pan-x pan-y`를 스스로 정한다.
- 떠 있는 메뉴와 대화 상자는 최상위 층(`popover`, `<dialog>`)에 연다. 움직이는 서랍 안에서는 `position: fixed`의 기준이 서랍이 된다.
- 크기는 rem으로 적는다(16px = 1rem). px는 2px 이하의 선, 그림자, 화면 폭 기준에만 쓴다. 코드로 너비를 계산할 때는 `textScale()`을 곱한다. Android의 글자 크기 설정은 글자만 바꾸고 rem 길이는 바꾸지 않는다.
- 목록 줄은 `ListRow`와 `--row-height`를 쓴다.
- 파일 이름이 대소문자만 다르면 Windows에서 겹친다(`App.svelte`와 `app.svelte.ts`).
- 오른쪽 칸은 `src/app/side`다. 개요와 컨텍스트의 배치는 1.0을 따른다. 나머지 탭의 배치는 `참고용/sandcastle-v2`(git 제외, 이 컴퓨터에만 있다)를 따랐다. 탭 순서는 이 창의 것이라 `layout.tabs`에 둔다. 900px 이하에서는 화면 전체를 차지한다. 새 탭은 `RightSidebar.svelte`의 `all`에 더한다. 1.0의 자물쇠는 두지 않는다: 이야기의 값은 언제나 그 이야기의 것이다.
- 메모와 작가 노트는 이야기 `metaJson`의 `memo`와 `authorNote: { text, depth }`다. 작가 노트만 프롬프트에 들어간다.
- 서술 방식은 이야기 `metaJson`의 `narrator: { view, focusId }`다(`app.telling(id)`). `characters`가 아니면 답에 인물이 붙지 않는다. 아는 범위는 백엔드가 정한다: `omniscient`는 모든 채널과 기억, `limited`·`observer`·`first_person`은 시점 인물이 겪은 것만. 전지적 서술자는 "겪은 것 밖을 보지 않는다"의 단 하나뿐인 예외이고, 사용자가 고른 것이다. 등장인물이 없으면 기본이 전지적이다. 지시문은 앱 설정의 `narrator*`.
- 챕터 요약은 기억 탭의 "요약"에서만 쓰고 끈다(`ChapterSummaries`). 목차 탭은 메시지마다 이야기 전체의 번호를 붙이고, 북마크를 그 메시지 아래에 둔다. 시간은 보이지 않는다.
- 이야기의 테마는 `metaJson`의 `theme`이고, 이야기를 연 동안만 앱 전체가 입는다. 일코 모드가 이긴다.
- 월드인포는 라이브러리의 한 종류다. 개요에서 이야기에 넣고, 로어북 이름을 누르면 라이브러리에서 고친다.
- 앱이 알아서 하는 유료 호출을 한꺼번에 막는 스위치는 없다. 기억은 `memorySummaries`가, 선톡은 이야기마다의 정책(`enabled`, 처음은 끔)이 켜고 끈다. 예산 한도는 둘 다 지킨다. 표의 `auto_paid_enabled` 열은 쓰지 않는다.
- 메모리 요약은 앱 설정의 `memorySummaries` 하나로 켜고 끈다(처음은 켬). 끄면 기억을 모으지 않고, 기억과 챕터 요약을 프롬프트에 넣지 않는다. 모은 것은 지우지 않는다.
- 보내지 않은 글과 붙인 그림은 `unsent.svelte.ts`가 이야기와 문자방마다 `localStorage`에 둔다. 입력칸은 자기 상태를 따로 갖지 않는다.
- 기억 탭은 정리 버튼, 챕터 요약, 요약, 기억의 네 덩이다. 카드는 두 줄만 보이고, 누르면 펼쳐진다. 거르기는 보기 설정에 있다.
- 챕터는 메시지 메뉴에서만 만든다. 본문에는 `ChapterHead`가 번호, 제목, 배너를 보인다.
- 메시지의 도구는 이름 줄 오른쪽에 있다. 복사, 편집, 번역은 늘 보이고 나머지는 …에서 펼친다. 오른쪽 클릭으로도 연다(`Menu`의 `onContext`). 손가락으로 길게 누르는 것은 글 고르기라서 뺀다.
- 분기 탭은 1.0의 그래프다. 줄 번호는 `storyLengthsV1`이 센다.
- 왼쪽 메뉴의 폰은 이야기 밖의 **일상 폰**이다. 페르소나마다 숨은 이야기 `daily-<페르소나 id>`(`metaJson.daily`, 실제 시각을 따르는 시계)가 하나 있고, 처음 열 때 만든다. 이야기 목록에는 나오지 않는다. 모든 캐릭터에게 문자할 수 있고, 말을 걸면 등장인물이 된다.
- 일상 폰에서 "만나서 이야기 시작"은 분기다. 새 이야기(`metaJson.fromDaily`)는 문자와 기억을 물려받고, 그 사람들과 나눈 것만 보인다(`app.sees`). 이야기 → 일상은 저절로 넘어가지 않고, 이야기 메뉴의 "일상에 알려 주기"가 요약을 고정된 기억(`factKey` = `story:<id>`)으로 넣는다. 다시 알려 주면 바뀐다.
- 폰은 홈에서 시작하고 독은 없다(`Phone.svelte`). 좁은 화면에서는 테두리 없이 꽉 찬다. 문자에서 쓰는 그림은 "이모티콘"이라고 부른다. "스티커"는 기분 스티커의 이름이다. 코드의 `sticker_pack`은 이모티콘이다.
- 문자의 +는 입력칸 아래 서랍이다(`PhoneTray`). 몰래 보내기와 사칭은 끌 때까지 이어진다. 송금은 글 속의 `<transfer amount status>`, 통화 기록은 `<call>3:12</call>`이고 `rendered.ts`의 `partsOf`가 카드로 나눈다. 받거나 돌려준 것은 같은 금액의 나중 메시지로 안다.
- 예약한 메시지는 아직 일어나지 않았으므로 사건이 아니라 이야기 `metaJson`의 `later`에 있다(`later.svelte.ts`). 실제 시각을 따르고, 앱이 꺼져 있었으면 다음에 켤 때 나간다. 예약의 id가 요청 id라서 두 번 나가지 않는다. 분기가 베껴 간 것은 보내지 않는다. 실패하면 스스로 다시 하지 않는다.
- 대화방의 배경, 고정, 내보낸 사람은 이야기 `metaJson`의 `rooms[채널]`이다. 내보낸 사람은 `participantIds`에 남긴다. 빼면 그 사람이 들은 지난 문자가 프롬프트에서 사라진다. 지금 있는 사람은 `othersIn()`이 정한다.
- 저장은 `createWrites()`로 대상마다 한 줄로 세운다. 바꾼 값을 먼저 화면에 두고, 뒤에 더 새 저장이 있으면 돌아온 값을 보이지 않는다. 그렇지 않으면 저장이 오가는 동안 친 글이 옛 글로 덮인다. 입력칸은 자기 글을 따로 갖고, 바깥 값은 그 사이 친 것이 없을 때만 받는다(`GrowingText`).
- 전화는 문자방과 짝인 채널 `call:p_…`이다(`PhoneCall.svelte`). 서로의 최근 말을 `prompt.rs`의 `other_room`이 알려 준다. 끊으면 문자방에 통화한 시간이 남는다.
- 선톡을 켜면 스케줄이 없는 등장인물마다 `routineGenerateV1`을 한 번 부른다. 해 본 사람은 이야기 `metaJson`의 `routinesAsked`에 남아 실패해도 다시 부르지 않는다. 다시 하려면 스케줄 화면의 버튼을 누른다.
- `/`로 시작하는 글은 명령어다. `src/app/slash/script.ts`가 SillyTavern의 STscript를 읽고, `commands.ts`가 앱에 잇는다. 한 번에 AI는 다섯 번까지. 묻는 창은 `ask()`(`src/ui/asking.svelte.ts`)로 연다.
- 빠른 답장은 라이브러리의 `quick_reply`다. 이야기에서는 입력칸 위 버튼, 폰에서는 + 서랍에 나온다.
- 캐릭터는 보는 화면(`#/characters/<id>`, `CharacterPage`)과 편집 화면(`…/edit`, `PersonPage`)이 따로다. 페르소나는 편집 화면뿐이다.
- 한국어 글의 `을(를)`, `이(가)`, `은(는)`, `와(과)`, `(으)로`는 `t()`가 앞말에 맞춰 하나로 고른다. 화면 말은 답 대신 "응답", 지우기 대신 "삭제", 고치기 대신 "편집", 되살리기 대신 "복원", 칸 대신 "사이드바"다.
- 챕터의 요약과 배너는 이야기 `metaJson`의 `chapters: { summaries, banners }`다. 그대로 보낼 메시지 수는 앱 설정의 `chapterRecent`다(설정 > 유틸 프롬프트). 열쇠는 챕터 사건의 `seq`이고, 첫 챕터 앞은 `"0"`이다. 요약은 다음 챕터가 시작된 뒤부터 쓰이고, 그 챕터를 모두 겪지 않은 사람에게는 쓰지 않는다(`prompt.rs`의 `Chapters`).
- 고정과 폴더는 이야기 `metaJson`의 `pinned`와 `folder`(이름)다. 폴더는 든 이야기가 없으면 사라진다.
- 이야기마다 다른 모양은 `metaJson`의 `look`, 등장인물 순서는 `castOrder`다.
- 다른 칸에서 본문의 한 자리로 갈 때는 `app.show(이야기, seq)`를 쓴다. 본문 밖에서 사건을 썼으면 `app.touch()`로 알린다.
- 기억 정리도 답 쓰기와 같은 `scopeKey`를 쓴다. 답을 찾을 때는 `memory_`로 시작하는 작업을 뺀다.
- 나중에 더한 등장인물은 그 전 일을 모른다. "지금까지의 이야기를 알고 있음"을 고르면 `caught_up` 사건이 남고, `metaJson.from`이 들은 장면을 함께 아는 것으로 친다. 지난 사건의 청중은 바꾸지 않는다.
- 고르는 목록이 길어질 수 있으면 `Select` 대신 검색되는 `Picker`를 쓴다.
- 라이브러리 항목은 소속을 바꿀 수 없다. 캐릭터의 로어북을 빼면 지우지 않고 끈다.
- 파일 저장은 `saveFile()`을 쓴다. Android WebView는 내려받기를 못 해서 `window.SandcastleFiles`가 저장할 곳을 묻는다.
- 색은 `src/styles/tokens.css`의 여덟 색(`--red`, `--pink`, `--orange`, `--yellow`, `--green`, `--sky`, `--blue`, `--purple`)과 그 연한 색(`-soft`)에서 나온다. 테마는 이 색과 바탕·글자색만 정하고, `--danger`·`--good`·`--mood-*`는 거기서 가져온다. 부품에 색을 직접 적으면 `tokens.test.ts`가 실패한다.
- 재생성, 이어 받기, 대필은 요청 id가 `regenerate:<seq>:`, `continue:<seq>:`, `ghostwrite::`로 시작한다. 앱을 껐다 켜도 무엇을 하던 중인지 여기서 안다(`timeline.svelte.ts`).
- 이야기 복제는 마지막 사건에서 갈라진 분기에 `metaJson.copy`를 단 것이다. 목록에서 원래 이야기 안이 아니라 옆에 선다.
- 메시지에 붙인 그림은 사건 `metaJson.attachments`(blob 해시)다. 모델에는 최근 네 장만 보내고, 그 전 것은 있었다고만 알린다. NovelAI에는 글만 보낸다.
- 메시지의 모습은 `storyRenderEntriesV1`이 정한다(표시용 정규식 → 변수 블록 빼기 → 이야기 카드). 보여 주기 전에 받아서 나중에 모양이 바뀌지 않게 한다. HTML이면 `Frame.svelte`가 스크립트 없는 격리 프레임에 그린다.
- 선택지는 이야기의 마지막 메시지일 때만 고를 수 있다. 무엇을 골랐는지는 다음에 한 말과 같은지로 안다.
- 북마크는 읽기 표시(`readAnnotation…`, `bookmark`)이고 고른 글은 `note`에 있다. 읽는 이는 `app.readerOf(이야기)`.
- 이야기에서 일어난 일이 아닌 사건은 `people.ts`의 `isNote`와 `prompt.rs`의 `is_note`에 함께 적는다. 그린 그림(`illustration`)도 여기에 든다.
- 입력칸의 바탕은 `var(--field)`다. 흰 바탕에 놓이는 곳(대화 상자, 서재)은 `--bg-sunken`으로 바꾼다.
- 창을 닫으며 그 창의 값을 쓸 때는 값을 먼저 쓰고 닫는다. 닫은 뒤에는 `{@const}`가 비어 있다.
- 번역·음성·그림과 "선톡"은 켜는 것이 동의다. 앞의 셋은 켠 뒤에도 누를 때만 부른다. 챕터 요약 쓰기는 누르는 것이 동의다.
- 큰 파일은 `fileOutV1` 자리에 백엔드가 쓰고 `saveWritten()`이 건넨다. Android는 화면을 거치지 않고 바로 옮긴다.
- 일코 모드는 알림 설정의 `disguiseMode` 하나다. 켜지면 `theme` 대신 `disguiseTheme`(처음은 `kakao`)를 입는다. 말풍선은 테마의 `bubbles`이고 `<html data-bubbles>`로 나간다. 이야기 바탕은 `--bg-chat`이다.
- 본문 모양의 기본값은 앱 설정의 `textLook`이고, 이야기의 `look`이 덮는다.
- 화면 말: 찾기 대신 "검색", 먼저 연락 대신 "선톡", 앱의 지시문은 "유틸 프롬프트", 이야기 프리셋은 설정에서 "프롬프트"다. 대화 검색(Ctrl+K)이 이야기 제목도 찾으므로 왼쪽 목록에는 검색칸을 두지 않는다.
- 내 테마는 라이브러리의 `theme`이고 `#rrggbb`만 담는다. 다음 시작 때 바로 입도록 `localStorage`에도 둔다.
- `tauri.conf.json`의 `dangerousDisableAssetCspModification`은 `style-src`에만 둔다. 없으면 Tauri의 nonce가 `unsafe-inline`을 무효로 만들어, 내 테마와 격리 프레임의 스타일이 실제 앱에서만 사라진다. 브라우저 시험으로는 보이지 않는다.
- 새 설정은 `src/pages/settings`에 화면을 더하고 `settingsTabs`에 올린다.
- Android에서 키보드가 올라와도 `innerHeight`는 줄지 않는다. `layout.svelte.ts`가 `visualViewport`로 가려진 만큼을 재서 `--keyboard`에 두고, 앱 뼈대가 그만큼 짧아진다.
- 이야기가 쓰는 공급자와 모델은 이야기 `metaJson`의 `generation: { profileId, model }`이다. 만들 때 기본값을 복사하고, 그 공급자가 없어지면 앱 기본값을 쓴다(`app.generation(id)`).
- 쓰는 중인 답과 멈춘 답은 따로 저장하지 않고 작업 스냅숏(`scopeKey`가 `story:<id>:scene`)에서 이끌어 낸다. 그래서 앱을 껐다 켜도 맞다.
- 글은 `src/ui/Markdown.svelte`로 그린다. 표준과 다르게 읽는 것은 `markdown.test.ts`에 있다(`**"말"**하고`, `안녕~`, 문단 밑의 `---`).
- 장면이 아닌 채널의 사건은 페르소나가 들은 것만 본문에 보인다.

## 확인 남은 것

- NovelAI 글 생성(무료 등급 키는 캡차)과 그림(Anlas 없음)
- 릴리스 워크플로가 GitHub에서 도는지
- 이야기 카드와 표시용 정규식의 실기기 동작
- 동기화: 두 기기, 폴더와 Google Drive
- Windows 앱에서 파일 저장, 알림을 눌러 그 폰 대화로 가기
- 실제 모델로 챕터 요약, 번역, 음성, 장면 그리기, 선톡과 스케줄, 통화, 송금

## 이번에 하지 않는 것

- 디자인의 게임 보기와 게임·커뮤니티 플러그인 훅: 화면이 끝난 뒤 따로 설계한다.
- 동기화 증분화, 기억 동기화, 두 기기의 선톡 중복 방지, 안 쓰는 blob 정리
- 그 밖의 생각은 [idea.md](idea.md)
