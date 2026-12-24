<script lang="ts">
	import type { Snippet } from "svelte";

	/** One large thing with the news beside it, and what follows under both. */
	let { hero, news, children }: { hero: Snippet; news?: Snippet; children?: Snippet } = $props();
</script>

<div class="top"><div class="hero">{@render hero()}</div>{#if news}<div class="news">{@render news()}</div>{/if}</div>
{@render children?.()}
<div class="gap"></div>

<style>
	.top {
		display: flex;
		gap: var(--space-4);
	}
	.hero {
		flex: 1;
		min-width: 0;
	}
	.news {
		display: flex;
		flex-direction: column;
		flex-shrink: 0;
		gap: var(--space-4);
		width: var(--home-side-width);
	}
	.news:not(:has(*)) {
		display: none;
	}
	.gap {
		height: var(--section-gap);
	}
	@media (max-width: 900px) {
		.top {
			flex-direction: column;
			gap: var(--space-3);
		}
		.news {
			gap: var(--space-3);
			width: 100%;
		}
	}
</style>
