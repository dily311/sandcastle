- 여러줄 북마크시 채팅 버블에서 북마크 표시되지 않는 버그
- 예상 비용(1회) 옆 캐싱 중인지 표시되는 원이 항상 초록색인 버그. 캐싱 시작전이면 회색, 캐싱 중이면 초록색, 캐싱 중이다가 중단된 경우(캐싱 시간이 지난 경우, 컨텍스트 변경 등) 빨간색의 알림이 떠야 함. 명시적 캐싱인지 암시적 캐싱인지 표시하면 좋을 텐데 디자인 아이디어가 없네.

[2026-11-28T18:06:39.479Z] ERROR app: Uncaught Svelte error: state_unsafe_mutation
Updating state inside `$derived(...)`, `$inspect(...)` or a template expression is forbidden. If the value should not be reactive, declare it without `$state`
https://svelte.dev/e/state_unsafe_mutation

	in <unknown>
	in QuickReplyList.svelte
	in ChatPanel.svelte
	in SidePanel.svelte
	in ChatView.svelte
	in CharacterPage.svelte
	in AppShell.svelte
	in undefined

{
  "file": "http://localhost:1420/node_modules/.vite/deps/runtime-Dc-ukLSx.js?v=8d3b8ef2",
  "line": 662
}
