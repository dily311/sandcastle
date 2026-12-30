<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import TextField from "$/ui/TextField.svelte";
	import type { Player } from "../player.svelte";
	import { createPlaces } from "./places.svelte";

	/** Takes everyone who is here somewhere else. */
	let { story, timeline, player, onclose }: { story: Story; timeline: Timeline; player: Player; onclose: () => void } = $props();
	const places = createPlaces(useApp(), () => story, untrack(() => timeline), untrack(() => player));
	let other = $state("");
	const go = (name: string) => (places.go(name), onclose());
</script>

<Dialog title={t("game.move")} {onclose}>
	<div class="list">{#each places.spots as spot (spot.name)}<Button aria-current={spot.name === player.place ? "location" : undefined} onclick={() => go(spot.name)}>{spot.name}</Button>{/each}</div>
	<form onsubmit={e => (e.preventDefault(), other.trim() && go(other.trim()))}><TextField label={t("game.otherPlace")} bind:value={other} maxlength={120} /><Button type="submit" disabled={!other.trim()}>{t("game.go")}</Button></form>
</Dialog>

<style>
	.list {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	form {
		display: grid;
		grid-template-columns: 1fr auto;
		align-items: end;
		gap: var(--space-8);
	}
</style>
