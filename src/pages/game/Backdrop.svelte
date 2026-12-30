<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import Picture from "$/ui/Picture.svelte";

	/** Behind everything: the picture of the place, or a plain ground that follows the hour of the story. */
	let { story, sha256 }: { story: Story; sha256: string | null } = $props();
	const hour = $derived(new Date(Number(story.clock.effectiveClockAtMs)).getHours());
	const time = $derived(hour < 6 || hour >= 20 ? "night" : hour < 9 ? "morning" : hour < 17 ? "day" : "evening");
</script>

<div class={time} aria-hidden="true">{#if sha256}{#key sha256}<Picture {sha256} storyId={story.id} channel="scene" />{/key}{/if}</div>

<style>
	div {
		position: absolute;
		inset: 0;
		background: linear-gradient(var(--above), var(--below));
	}
	.night {
		--above: var(--color-purple-soft);
		--below: var(--color-blue-soft);
	}
	.morning {
		--above: var(--color-sky-soft);
		--below: var(--color-yellow-soft);
	}
	.day {
		--above: var(--color-sky-soft);
		--below: var(--color-green-soft);
	}
	.evening {
		--above: var(--color-pink-soft);
		--below: var(--color-orange-soft);
	}
	div :global(img) {
		width: 100%;
		height: 100%;
		filter: var(--art-image-filter);
		object-fit: cover;
	}
</style>
