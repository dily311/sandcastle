<script lang="ts">
	import { icons, type IconName } from "./icons";

	let { name, small = false, full = false }: { name: IconName; small?: boolean; full?: boolean } = $props();
	/** Drawn as a whole shape, not as lines. */
	const filled = new Set<IconName>(["sendFull", "stop"]);
</script>

<svg viewBox="0 0 24 24" aria-hidden="true" class:small class:full={full || filled.has(name)}><path d={icons[name]} /></svg>

<style>
	svg {
		width: var(--icon-size);
		height: var(--icon-size);
		flex-shrink: 0;
		fill: none;
		stroke: currentColor;
		stroke-width: var(--icon-stroke);
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.full {
		fill: currentColor;
	}
	.small {
		width: var(--icon-size-sm);
		height: var(--icon-size-sm);
	}
</style>
