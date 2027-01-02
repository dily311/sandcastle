<script lang="ts">
	import { icons, type IconName } from "./icons";

	let { name, small = false }: { name: IconName; small?: boolean } = $props();
</script>

<span class="icon" class:small style:--shape="var(--icon-{icons[name]})" aria-hidden="true"></span>

<style>
	.icon {
		--box: var(--size-icon);
		--glyph: var(--size-icon-glyph);
		position: relative;
		display: block;
		flex: none;
		width: var(--box);
		height: var(--box);
	}
	.small {
		--box: var(--size-icon-panel);
		--glyph: var(--size-icon-glyph-panel);
	}
	.icon::before {
		position: absolute;
		inset: calc((var(--box) - var(--glyph)) / 2);
		background-color: currentColor;
		mask: var(--shape) center / 100% 100% no-repeat;
		content: "";
	}
</style>
