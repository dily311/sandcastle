<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import type { QuickButton } from "./commands";

	/** Buttons over the input. Many of them scroll sideways, and unfold when asked. */
	let { buttons, disabled, onpress }: { buttons: QuickButton[]; disabled: boolean; onpress: (button: QuickButton) => void } = $props();
	const MANY = 6;
	let all = $state(false);
</script>

<div class:all role="toolbar" aria-label={t("quick.bar")}>
	{#each buttons as button, i (i)}<button type="button" class="sc-press" {disabled} title={button.message} onclick={() => onpress(button)}>{button.label}</button>{/each}
	{#if buttons.length > MANY}<button type="button" class="more sc-press" aria-expanded={all} onclick={() => (all = !all)}>{t(all ? "chapters.fewer" : "quick.all")}</button>{/if}
</div>

<style>
	div {
		display: flex;
		gap: var(--space-6);
		padding-bottom: var(--space-8);
		overflow-x: auto;
		scrollbar-width: none;
	}
	.all {
		flex-wrap: wrap;
	}
	button {
		--press-rest: var(--color-scope-global);
		--press-ink: var(--color-on-scope-global);
		flex-shrink: 0;
		max-width: 14rem;
		height: var(--height-pill);
		padding: 0 var(--space-8);
		overflow: hidden;
		border-radius: var(--radius-small);
		font: var(--text-caption-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.more {
		--press-rest: transparent;
		--press-ink: var(--color-text-soft);
	}
</style>
