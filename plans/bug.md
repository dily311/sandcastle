- 여러줄 북마크시 채팅 버블에서 북마크 표시되지 않는 버그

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