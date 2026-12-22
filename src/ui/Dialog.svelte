<script lang="ts">
	import type { Snippet } from "svelte";
	import { opened } from "./overlays";

	let { title, onclose, children }: { title: string; onclose: () => void; children: Snippet } = $props();
	const id = $props.id();

	function open(element: HTMLDialogElement) {
		element.showModal();
		return opened(() => element.close());
	}
</script>

<dialog {@attach open} aria-labelledby="{id}-title" {onclose} onclick={e => e.target === e.currentTarget && e.currentTarget.close()}>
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
	dialog::backdrop {
		background: var(--overlay);
	}
	.body {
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
