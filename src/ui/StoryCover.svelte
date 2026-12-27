<script lang="ts" module>
	/** Line drawings on a 160 by 100 field. */
	const drawings = [
		// lighthouse
		"M74 84l4-46h8l4 46zM76 38v-9h12v9zM72 29l10-9 10 9M82 20v-6M28 88c12-6 20 4 32 0s20-4 32 0 20 4 32 0",
		// folded map
		"M44 30l22-8 24 8 24-8v52l-24 8-24-8-22 8zM66 22v52M90 30v52M98 46l3-3M105 39l3-2M78 56h.1",
		// waves and moon
		"M36 48c10-8 18-8 28 0s18 8 28 0 18-8 28 0M36 64c10-8 18-8 28 0s18 8 28 0 18-8 28 0M36 80c10-8 18-8 28 0s18 8 28 0 18-8 28 0M112 26a7 7 0 1 0 14 0a7 7 0 1 0-14 0",
		// stars
		"M50 38l3 8 8 3-8 3-3 8-3-8-8-3 8-3zM96 24l2.500 6 6 2.500-6 2.500-2.500 6-2.500-6-6-2.500 6-2.500zM118 56l2.500 6 6 2.500-6 2.500-2.500 6-2.500-6-6-2.500 6-2.500zM78 66l2 5 5 2-5 2-2 5-2-5-5-2 5-2z",
		// letter
		"M50 32h60a3 3 0 0 1 3 3v38a3 3 0 0 1-3 3H50a3 3 0 0 1-3-3V35a3 3 0 0 1 3-3zM48 34l32 24 32-24",
		// mountains and sun
		"M30 80l30-40 20 26 14-16 36 30zM52 50l8 6 8-5M104 30a8 8 0 1 0 16 0a8 8 0 1 0-16 0",
		// tea cup
		"M54 46h44v16a14 14 0 0 1-14 14H68a14 14 0 0 1-14-14zM98 50h6a7 7 0 0 1 0 14h-6M46 84h60M66 36c-4-5 4-7 0-12M78 36c-4-5 4-7 0-12M90 36c-4-5 4-7 0-12",
		// house at night
		"M52 80V48l28-22 28 22v32zM72 80V62h16v18M62 54h8v8h-8zM92 54h6M120 20a9 9 0 1 0 8 13a8 8 0 0 1-8-13z",
	];
</script>

<script lang="ts">
	import { assetsOf } from "$/app/people";
	import Picture from "./Picture.svelte";
	import { hueOf, seed } from "./seed";

	let { story }: { story: { id: string; metaJson: string } } = $props();
	const number = $derived(seed(story.id));
	const own = $derived(assetsOf(story).background);
</script>

<div class="cover" style:--tone="var(--color-{hueOf(story.id)}-soft)" style:--ink="var(--color-{hueOf(story.id)}-text)" aria-hidden="true">
	{#if own}<Picture sha256={own} />{:else}<svg viewBox="0 0 160 100"><path d={drawings[(number >>> 5) % drawings.length]} /></svg>{/if}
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
	}
	div > :global(img) {
		width: 100%;
		height: 100%;
		filter: var(--art-image-filter);
		object-fit: cover;
	}
	svg {
		width: 100%;
		height: 100%;
		fill: none;
		stroke: color-mix(in srgb, var(--ink) var(--mix-tile), var(--color-text));
		stroke-width: 2;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
