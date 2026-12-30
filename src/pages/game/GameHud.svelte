<script lang="ts">
	import type { Snippet } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { Player } from "./player.svelte";
	import { createValues } from "./values.svelte";

	/** The hour and the place, and what the person played knows about how things stand. */
	let { story, player, children }: { story: Story; player: Player; children?: Snippet } = $props();
	const app = useApp();
	const values = createValues(app, () => story, () => [story.updatedAtMs, app.changes]);
	const time = $derived(new Date(player.atMs).toLocaleTimeString(language(), { hour: "2-digit", minute: "2-digit" }));
</script>

<div class="hud">
	<p class="pill" aria-label={t("game.now")}><Icon name="clock" small />{time}{#if player.place}<span>{player.place}</span>{/if}{#each values.status as one (one.key)}<span title={one.key}>{one.text}</span>{/each}</p>
	<span class="space"></span>
	{#each values.relations as one (one.key)}<p class="pill"><Icon name="heart" small />{one.key} {one.text}</p>{/each}
	{@render children?.()}
</div>

<style>
	.hud {
		position: absolute;
		z-index: var(--layer-content);
		inset: calc(var(--height-bar) + var(--safe-top) + var(--space-4)) var(--space-page) auto;
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	.pill {
		display: inline-flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-pill);
		margin: 0;
		padding: 0 var(--space-12);
		border-radius: var(--radius-round);
		background-color: var(--color-popover);
		color: var(--color-text);
		font: var(--text-caption-medium);
		font-variant-numeric: tabular-nums;
	}
	.space {
		flex: 1;
	}
</style>
