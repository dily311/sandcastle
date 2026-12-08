<script lang="ts">
	// 설정 카드 안에서 자주 안 바꾸는 항목을 접어 두는 칸 (기본 닫힘)
	import type { Snippet } from "svelte";

	interface Props {
		summary: string;
		children: Snippet;
	}
	let { summary, children }: Props = $props();
</script>

<details class="fold">
	<summary>{summary}</summary>
	<div class="fold-body">{@render children()}</div>
</details>

<style>
	.fold {
		border-top: 1px solid var(--border);
		padding: var(--space-2) 0;
	}
	.fold summary {
		cursor: pointer;
		font-size: var(--text-sm);
		color: var(--text-muted);
		user-select: none;
		padding: var(--space-1) 0;
	}
	.fold-body {
		padding-top: var(--space-2);
	}
</style>
