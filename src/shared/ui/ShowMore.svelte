<script lang="ts">
	import { _ } from "svelte-i18n";
	import type { Pager } from "./pager.svelte";

	let { pager, total }: { pager: Pager; total: number } = $props();
	const remaining = $derived(Math.max(0, total - pager.limit));

	function reveal(node: HTMLElement) {
		if (typeof IntersectionObserver === "undefined") return;
		const io = new IntersectionObserver(
			(es) => {
				if (es.some((e) => e.isIntersecting)) pager.more();
			},
			{ rootMargin: "600px" },
		);
		io.observe(node);
		return { destroy: () => io.disconnect() };
	}
</script>

{#if remaining > 0}
	<button type="button" class="more sc-show-more" use:reveal onclick={() => pager.more()}>
		{$_("common.showMore")} <small>{$_("common.remainingCount", { values: { count: remaining } })}</small>
	</button>
{/if}

<style>
	.more {
		display: block;
		grid-column: 1 / -1;
		margin: var(--space-4) auto;
		padding: var(--space-2) var(--space-5);
		border: 1px solid var(--border);
		border-radius: var(--radius-full, 999px);
		background: var(--surface);
		color: var(--text-muted);
		font: inherit;
		font-size: var(--text-sm);
		cursor: pointer;
	}
	.more small {
		color: var(--text-faint);
	}
</style>
