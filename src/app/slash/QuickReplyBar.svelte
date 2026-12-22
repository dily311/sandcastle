<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import type { QuickButton } from "./commands";

	/** Buttons over the input. Many of them scroll sideways, and unfold when asked. */
	let { buttons, disabled, onpress }: { buttons: QuickButton[]; disabled: boolean; onpress: (button: QuickButton) => void } = $props();
	const MANY = 6;
	let all = $state(false);
</script>

<div class:all role="toolbar" aria-label={t("quick.bar")}>
	{#each buttons as button, i (i)}<button type="button" {disabled} title={button.message} onclick={() => onpress(button)}>{button.label}</button>{/each}
	{#if buttons.length > MANY}<button type="button" class="more" aria-expanded={all} onclick={() => (all = !all)}>{t(all ? "chapters.fewer" : "quick.all")}</button>{/if}
</div>

<style>
	div {
		display: flex;
		gap: 0.375rem;
		padding-bottom: var(--space-2);
		overflow-x: auto;
		scrollbar-width: none;
	}
	.all {
		flex-wrap: wrap;
	}
	button {
		flex-shrink: 0;
		max-width: 14rem;
		padding: 0.25rem var(--space-3);
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		font-size: var(--fs-secondary);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button:hover:enabled {
		background: var(--bg-hover);
	}
	button:disabled {
		opacity: var(--disabled-opacity);
	}
	.more {
		color: var(--text-secondary);
	}
</style>
