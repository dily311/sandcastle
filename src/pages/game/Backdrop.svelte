<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import Picture from "$/ui/Picture.svelte";

	/** Behind everything: the picture of the place, or a plain ground in the color of the theme. */
	let { story, sha256 }: { story: Story; sha256: string | null } = $props();
</script>

<div aria-hidden="true">{#if sha256}{#key sha256}<Picture {sha256} storyId={story.id} channel="scene" />{/key}{/if}</div>

<style>
	div {
		position: absolute;
		inset: 0;
		background-color: var(--color-wall);
	}
	div :global(img) {
		width: 100%;
		height: 100%;
		filter: var(--art-image-filter);
		object-fit: cover;
	}
</style>
