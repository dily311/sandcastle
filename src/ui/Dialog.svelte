<script lang="ts">
	import type { Snippet } from "svelte";
	import { opened } from "./overlays";

	let { title, wide = false, onclose, children }: { title: string; wide?: boolean; onclose: () => void; children: Snippet } = $props();
	const id = $props.id();

	function open(element: HTMLDialogElement) {
		element.showModal();
		return opened(() => element.close());
	}
</script>

<dialog class:wide {@attach open} aria-labelledby="{id}-title" {onclose} onclick={e => e.target === e.currentTarget && e.currentTarget.close()}>
	<div class="body">
		<h2 id="{id}-title">{title}</h2>
		{@render children()}
	</div>
</dialog>

<style>
	dialog {
		width: min(26.25rem, calc(100vw - 2 * var(--space-4)));
		max-height: calc(100dvh - var(--safe-top) - var(--safe-bottom) - 2 * var(--space-4));
		padding: 0;
		overflow-y: auto;
		border: 0;
		border-radius: var(--radius-md);
		background: var(--bg-main);
		color: var(--text-primary);
	}
	dialog.wide {
		width: min(60rem, calc(100vw - 2 * var(--space-4)));
	}
	dialog::backdrop {
		background: var(--overlay);
	}
	.body {
		/* What people fill in stands out from the page. */
		--field: var(--bg-sunken);
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		padding: var(--space-5);
	}
	h2 {
		font-size: var(--fs-subsection-heading);
		font-weight: var(--fw-heavy);
	}
</style>
