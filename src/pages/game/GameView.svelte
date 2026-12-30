<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import type { MusicPlace } from "$/app/music.svelte";
	import { useApp } from "$/app/state.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import { untrack } from "svelte";
	import StatusSticker from "$/app/StatusSticker.svelte";
	import LiveStage from "./live/LiveStage.svelte";
	import PlaceMap from "./map/PlaceMap.svelte";
	import { createPlayer } from "./player.svelte";
	import VnStage from "./vn/VnStage.svelte";

	/** A story played as a game. All templates read and write the same story, and share the place in it. */
	let { story, timeline, onmove }: { story: Story; timeline: Timeline; onmove: (at: MusicPlace) => void } = $props();
	const app = useApp();
	const player = createPlayer(app, () => story, untrack(() => timeline), untrack(() => onmove));
	const template = $derived(app.game.templateOf(story.id));
	/** On the map, the talk opens over it and leads back to it. */
	let talking = $state(false);
</script>

<div class="game">
{#if template === "live"}
	<LiveStage {story} {timeline} {player} />
{:else if template === "rpg" && !talking}
	<PlaceMap {story} {timeline} {player} onmeet={() => (talking = true)} />
{:else}
	<VnStage {story} {timeline} {player} onleave={template === "rpg" ? () => (talking = false) : null} />
{/if}
{#if app.settings?.statusPlace === "sticker"}<StatusSticker {story} />{/if}
</div>

<style>
	.game {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
	}
</style>
