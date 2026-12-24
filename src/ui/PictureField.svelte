<script lang="ts">
	import type { Snippet } from "svelte";
	import Icon from "./Icon.svelte";

	/** A picture that is changed by pressing it. */
	let { label, onclick, children }: { label: string; onclick: () => void; children: Snippet } = $props();
</script>

<button type="button" aria-label={label} title={label} {onclick}>{@render children()}<span><Icon name="image" /></span></button>

<style>
	button {
		position: relative;
		display: block;
		width: 100%;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-lg);
		background: var(--bg-sunken);
		aspect-ratio: 0.75;
	}
	span {
		position: absolute;
		right: var(--space-2);
		bottom: var(--space-2);
		display: flex;
		align-items: center;
		justify-content: center;
		width: 2.125rem;
		height: 2.125rem;
		border-radius: var(--radius-sm);
		background: var(--on-photo-panel);
		color: var(--on-photo-ink);
		transition: background var(--motion-fast);
	}
	button:hover span {
		background: var(--on-photo-panel-hover);
	}
	@media (max-width: 900px) {
		button {
			width: 8.25rem;
			margin: 0 auto var(--space-2);
		}
	}
</style>
