<script lang="ts">
	import { assetsOf } from "$/app/people";
	import Picture from "./Picture.svelte";
	import { hueOf } from "./seed";

	/** The picture of a story, or the first letter of its name on a color of its own. */
	let { story }: { story: { id: string; title: string; metaJson: string } } = $props();
	const own = $derived(assetsOf(story).background);
</script>

<div class="cover" style:--tone="var(--color-{hueOf(story.id)}-soft)" style:--ink="var(--color-{hueOf(story.id)}-text)" aria-hidden="true">
	{#if own}<Picture sha256={own} />{:else}<span>{[...story.title.trim()][0] ?? ""}</span>{/if}
</div>

<style>
	div {
		display: grid;
		place-items: center;
		width: 100%;
		aspect-ratio: var(--ratio-photo);
		overflow: hidden;
		border-radius: var(--radius-card);
		background-color: color-mix(in srgb, var(--tone) var(--mix-tile), var(--color-background));
		color: color-mix(in srgb, var(--ink) var(--mix-tile), var(--color-text));
		font: var(--text-page);
	}
	div > :global(img) {
		width: 100%;
		height: 100%;
		filter: var(--art-image-filter);
		object-fit: cover;
	}
</style>
