<script lang="ts">
	import { t } from "$/i18n/index.svelte";

	/** Brings in the next of a long list. */
	let { left, onclick }: { left: number; onclick: () => void } = $props();
</script>

{#if left > 0}<button type="button" {onclick}>{t("common.more", { count: left.toLocaleString() })}</button>{/if}

<style>
	button {
		width: 100%;
		height: 2.25rem;
		margin-top: var(--space-2);
		border: 0;
		border-radius: var(--radius-sm);
		background: transparent;
		color: var(--text-secondary);
		font-size: var(--fs-control);
		transition: background var(--motion-fast);
	}
	button:hover {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
</style>
