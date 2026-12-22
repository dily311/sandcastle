<script lang="ts">
	import { seed } from "./seed";

	let { id }: { id: string } = $props();
	const tones = ["--mood-calm", "--mood-happy", "--mood-tense", "--accent-soft"];
	const mouths = ["M8 14.5q3 2 6 0", "M8 14h6", "M8 15q3-2 6 0", "M8 14q3 3 6 0"];
	// The same story always keeps the same face.
	const number = $derived(seed(id));
</script>

<svg viewBox="0 0 22 22" aria-hidden="true" style:color={tones[number % 4] === "--accent-soft" ? "var(--text-primary)" : "var(--mood-ink)"}>
	<rect width="22" height="22" rx="6" style:fill="var({tones[number % 4]})" />
	<circle cx="8" cy="10" r="1.5" /><circle cx="14" cy="10" r="1.5" />
	<path d={mouths[(number >>> 4) % 4]} />
</svg>

<style>
	svg {
		width: 1.375rem;
		height: 1.375rem;
		flex-shrink: 0;
	}
	circle {
		fill: currentColor;
	}
	path {
		fill: none;
		stroke: currentColor;
		stroke-width: 1.4;
		stroke-linecap: round;
	}
</style>
