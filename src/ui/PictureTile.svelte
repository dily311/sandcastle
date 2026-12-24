<script lang="ts">
	import type { Snippet } from "svelte";
	import IconButton from "./IconButton.svelte";
	import Picture from "./Picture.svelte";
	import type { Shown } from "./viewing.svelte";

	/** A square picture that opens large, over its name or a field for it. */
	let { sha256, among, name, onremove, removeLabel = "", children }: { sha256: string; among: Shown[]; name?: string; onremove?: () => void; removeLabel?: string; children?: Snippet } = $props();
</script>

<li>
	<Picture {sha256} small {among} />
	{#if children}{@render children()}{:else if name}<span>{name}</span>{/if}
	{#if onremove}<div><IconButton look="photo" icon="close" label={removeLabel} onclick={onremove} /></div>{/if}
</li>

<style>
	li {
		position: relative;
		display: flex;
		flex-direction: column;
		gap: var(--space-15);
		min-width: 0;
		content-visibility: auto;
		contain-intrinsic-size: auto 11rem;
	}
	div {
		position: absolute;
		top: var(--space-1);
		right: var(--space-1);
		opacity: 0;
		transition: opacity var(--motion-fast);
	}
	li:hover div,
	div:focus-within {
		opacity: 1;
	}
	@media (hover: none) {
		div {
			opacity: 1;
		}
	}
	li > :global(button:first-child) {
		width: 100%;
		overflow: hidden;
		border-radius: var(--radius-md);
		background: var(--bg-sunken);
		aspect-ratio: 1;
	}
	li > :global(button:first-child img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
		object-position: 50% 25%;
	}
	span {
		overflow: hidden;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		text-align: center;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
