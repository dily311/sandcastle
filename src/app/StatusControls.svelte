<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import { useApp } from "./state.svelte";
	import { statusForPlace, type StatusPlace } from "./statusDisplays";
	import StatusButton from "./StatusButton.svelte";
	import StatusSticker from "./StatusSticker.svelte";
	let { story, place }: { story: Story; place: Exclude<StatusPlace, "inline"> } = $props();
	const app = useApp();
	const layout = $derived(statusForPlace(app, story, place));
</script>
{#if place === "sticker"}
	{#if layout.legacy}<StatusSticker {story} />{/if}
	{#each layout.entries as display, i (`${story.id}:${display.panelId}`)}<StatusSticker {story} {display} index={i} />{/each}
{:else if layout.legacy && place === "top"}
	<StatusButton {story} />
{:else if layout.entries.length}
	<div class="controls" class:top={place === "top"} class:frame={place === "frame"} role="group" aria-label={t(place === "frame" ? "statusConfig.frame" : "statusConfig.top")} data-status-frame={place === "frame" ? "" : undefined}>
		{#each layout.entries as display (`${story.id}:${display.panelId}`)}<StatusButton {story} {display} />{/each}
	</div>
{/if}
<style>
	.controls { display: flex; flex-shrink: 0; align-items: center; gap: var(--space-4); overflow-x: auto; pointer-events: auto; }
	.top { max-width: min(50%, var(--width-options)); scrollbar-width: none; }
	.frame { justify-content: center; padding: var(--space-4); background-color: var(--color-card); border-top: var(--stroke-thin) solid var(--color-line-strong); }
</style>
