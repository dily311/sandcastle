<script lang="ts">
	/** The grounds and the accent of a theme, in its own colors. `theme` is what the page would wear. */
	import { ensureThemeLoaded } from "$/lib/design/themes/load";

	let { theme }: { theme: string } = $props();
	$effect(() => void ensureThemeLoaded(theme).catch(() => {}));
</script>

<span class="sc-thumb" data-theme={theme}><span data-region="nav"></span><span class="main" data-region="main"><i></i></span></span>

<style>
	span > span {
		flex: 1;
		background-image: none;
	}
	.main {
		display: grid;
		flex: 2;
		place-items: center;
	}
	i {
		width: var(--space-8);
		height: var(--space-8);
		border-radius: var(--radius-round);
		background-color: var(--color-accent);
	}
</style>
