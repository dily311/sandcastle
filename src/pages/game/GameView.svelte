<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import type { MusicPlace } from "$/app/music.svelte";
	import { useApp } from "$/app/state.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import { untrack } from "svelte";
	import StatusControls from "$/app/StatusControls.svelte";
	import StatusInline from "$/app/StatusInline.svelte";
	import LiveStage from "./live/LiveStage.svelte";
	import { createPlayer } from "./player.svelte";
	import VnStage from "./vn/VnStage.svelte";

	/** A story played as a game. All templates read and write the same story, and share the place in it. */
	let { story, timeline, onmove }: { story: Story; timeline: Timeline; onmove: (at: MusicPlace) => void } = $props();
	const app = useApp();
	const player = createPlayer(app, () => story, untrack(() => timeline), untrack(() => onmove));
	const template = $derived(app.game.templateOf(story.id));
</script>

<div class="game">
{#if template === "live"}
	<LiveStage {story} {timeline} {player} />
	<StatusInline {story} legacyAllowed={false} />
{:else}
	<VnStage {story} {timeline} {player} />
{/if}
<StatusControls {story} place="sticker" />
<StatusControls {story} place="frame" />
</div>

<style>
	.game:has(> :global([data-status-frame]))::after {
		content: "";
		position: absolute;
		inset: 0;
		pointer-events: none;
		z-index: var(--layer-content);
		border: var(--stroke-thin) solid var(--color-line-strong);
	}
	.game {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
	}
</style>
