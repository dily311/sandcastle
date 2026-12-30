<script lang="ts">
	import Picture from "./Picture.svelte";

	/** A folder with the first of its pictures looking out. */
	let { pictures }: { pictures: string[] } = $props();
</script>

<span class="folder" aria-hidden="true">
	<span class="back"></span>
	<span class="photos">{#each pictures.slice(0, 3) as sha (sha)}<Picture sha256={sha} thumbnail lazy />{/each}</span>
	<span class="front"></span>
</span>

<style>
	.folder {
		position: relative;
		display: block;
		width: 100%;
		aspect-ratio: var(--ratio-photo);
	}
	.folder > span {
		position: absolute;
		right: 0;
		bottom: 0;
		left: 0;
	}
	/* The tab lies over the body, so the color must not be see-through. */
	.back,
	.back::before {
		border-radius: var(--radius-control);
		background-color: color-mix(in srgb, var(--color-background), var(--color-text) var(--mix-press));
	}
	.back {
		top: var(--space-10);
	}
	.back::before {
		position: absolute;
		top: calc(-1 * var(--space-10));
		left: 0;
		width: 42%;
		height: var(--space-24);
		content: "";
	}
	.folder > .photos {
		top: var(--space-20);
		bottom: 24%;
		display: grid;
		grid-auto-rows: 100%;
		grid-template-columns: repeat(3, minmax(0, 1fr));
		gap: var(--space-6);
		padding: 0 var(--space-10);
	}
	.photos > :global(img) {
		width: 100%;
		height: 100%;
		border-radius: var(--radius-small);
		filter: var(--art-image-filter);
		object-fit: cover;
	}
	.front {
		top: 56%;
		border-radius: var(--radius-control);
		background-color: var(--color-tile, var(--color-sunken));
	}
</style>
