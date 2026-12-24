<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import type { QuickButton } from "./commands";

	/** Buttons over the input. Many of them scroll sideways and can be searched. */
	let { buttons, disabled, onpress }: { buttons: QuickButton[]; disabled: boolean; onpress: (button: QuickButton) => void } = $props();
	const MANY = 7;
	let searching = $state(false);
	let query = $state("");
	const words = $derived(searching ? query.trim().toLocaleLowerCase() : "");
	const shown = $derived(buttons.filter(b => `${b.label} ${b.message}`.toLocaleLowerCase().includes(words)));
</script>

<div class="bar" role="toolbar" aria-label={t("quick.bar")}>
	{#if buttons.length > MANY}
		{#if searching}
			<!-- svelte-ignore a11y_autofocus -->
			<span class="search"><SearchField autofocus label={t("quick.search")} bind:value={query} onkeydown={e => e.key === "Escape" && (e.stopPropagation(), (searching = false))} /></span>
		{:else}<button type="button" class="find" aria-label={t("quick.search")} title={t("quick.search")} onclick={() => (searching = true)}><Icon name="search" small /></button>{/if}
	{/if}
	{#each shown as button, i (i)}<button type="button" {disabled} title={button.message} onclick={() => onpress(button)}>{button.label}</button>{/each}
</div>

<style>
	.bar {
		display: flex;
		align-items: center;
		gap: var(--space-15);
		padding-bottom: var(--space-2);
		overflow-x: auto;
		scrollbar-width: none;
		touch-action: pan-x;
	}
	button {
		flex-shrink: 0;
		max-width: 14rem;
		height: var(--control-height-sm);
		padding: 0 0.6875rem;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-pill);
		background: var(--bg-sunken);
		font-size: var(--fs-caption);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	button:hover:enabled {
		background: var(--bg-hover);
	}
	.find {
		display: grid;
		place-items: center;
		width: var(--control-height-sm);
		padding: 0;
	}
	.search {
		display: flex;
		flex: 0 0 12rem;
		--field: var(--bg-hover);
		--control-height: var(--control-height-sm);
		--radius-sm: var(--radius-pill);
	}
</style>
