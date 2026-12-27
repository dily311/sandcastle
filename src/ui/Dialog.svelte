<script lang="ts">
	import type { Snippet } from "svelte";
	import { opened } from "./overlays";

	let { title, wide = false, full = false, onclose, children }: { title: string; wide?: boolean; full?: boolean; onclose: () => void; children: Snippet } = $props();
	const id = $props.id();

	function open(element: HTMLDialogElement) {
		element.showModal();
		return opened(() => element.close());
	}
</script>

<dialog class="sc-over" class:wide class:full data-region="popover" {@attach open} aria-labelledby="{id}-title" {onclose} onclick={e => e.target === e.currentTarget && e.currentTarget.close()}>
	<div class="body">
		<h2 id="{id}-title">{title}</h2>
		{@render children()}
	</div>
</dialog>

<style>
	dialog {
		width: min(var(--width-dialog), calc(100vw - var(--space-32)));
		max-height: calc(100dvh - var(--safe-top) - var(--safe-bottom) - var(--space-32));
		margin: auto;
		padding: 0;
		border: 0;
		border-radius: var(--radius-dialog);
		box-shadow: var(--shadow-popover);
		animation: sc-pop var(--motion-enter) var(--ease-out);
	}
	.wide {
		width: min(var(--width-form), calc(100vw - var(--space-32)));
	}
	.full {
		width: min(var(--width-wide), calc(100vw - var(--space-32)));
	}
	/* A small phone gets a sheet from below. */
	:global(:root[data-size="small"]) dialog {
		width: 100%;
		max-width: none;
		max-height: calc(100% - var(--keyboard) - var(--space-24));
		margin: auto 0 var(--keyboard);
		padding-bottom: var(--safe-bottom);
		border-radius: var(--radius-dialog) var(--radius-dialog) 0 0;
		animation-name: sc-sheet;
	}
	.body {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		padding: var(--space-20);
	}
	h2 {
		font: var(--text-section);
	}
</style>
