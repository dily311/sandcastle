<script lang="ts">
	import type { Snippet } from "svelte";

	/** Each child is a list item. How many stand in a row comes from the least width of `of`. */
	let { label, of, narrow = 2, children }: { label?: string; of: "story" | "person" | "game" | "face" | "sticker" | "theme" | "cover"; /** Beside each other on a narrow screen. */ narrow?: 2 | 3; children: Snippet } = $props();
</script>

<ul aria-label={label} style:--least="var(--{of}-card-min)" style:--narrow={narrow}>{@render children()}</ul>

<style>
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--least)), 1fr));
		gap: var(--card-row-gap) var(--card-gap);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	@media (max-width: 900px) {
		ul {
			grid-template-columns: repeat(var(--narrow), minmax(0, 1fr));
		}
	}
</style>
