<script lang="ts">
	import { icons, type IconName } from "./icons";

	let { name, small = false }: { name: IconName; small?: boolean } = $props();
</script>

<svg viewBox="0 0 24 24" aria-hidden="true" class:small><path d={icons[name]} /></svg>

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
	.small {
		width: var(--icon-size-sm);
		height: var(--icon-size-sm);
	}
</style>
