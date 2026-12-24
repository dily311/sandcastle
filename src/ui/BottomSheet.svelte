<script lang="ts">
	import type { Snippet } from "svelte";
	import { t } from "$/i18n/index.svelte";
	import { opened } from "./overlays";
	import { pull } from "./pull";

	/** Comes up from the bottom of a narrow screen. Closed by its backdrop, by pulling it down, by Escape and by going back. */
	let { label, role, onclose, onkeydown, children }: { label: string; role: "menu" | "dialog" | "listbox"; onclose: () => void; onkeydown?: (e: KeyboardEvent, panel: HTMLElement) => void; children: Snippet } = $props();
	let sheet = $state<HTMLDialogElement>();
	function open(element: HTMLDialogElement) {
		element.showModal();
		return opened(() => element.close());
	}
	const handle = pull(() => sheet, () => sheet?.close());
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<dialog bind:this={sheet} {@attach open} aria-label={label} {onclose} onclick={e => e.target === e.currentTarget && e.currentTarget.close()}>
	<!-- svelte-ignore a11y_no_static_element_interactions -->
	<div class="handle" title={t("common.close")} {...handle}></div>
	<!-- svelte-ignore a11y_interactive_supports_focus -->
	<div class="inside" {role} aria-label={label} onkeydown={e => onkeydown?.(e, e.currentTarget)}>{@render children()}</div>
</dialog>

<style>
	dialog {
		inset: auto 0 0;
		width: 100%;
		max-width: none;
		max-height: 92dvh;
		margin: 0;
		padding: 0 0 var(--safe-bottom);
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-sheet) var(--radius-sheet) 0 0;
		background: var(--bg-raised);
		color: var(--text-primary);
		--field: var(--bg-field);
		--row: var(--sheet-row-height);
		--row-font: var(--fs-row);
	}
	dialog[open] {
		display: flex;
		flex-direction: column;
		animation: rise var(--motion-sheet);
	}
	@keyframes rise {
		from {
			transform: translateY(100%);
		}
	}
	dialog::backdrop {
		background: var(--overlay);
	}
	.handle {
		display: flex;
		flex-shrink: 0;
		justify-content: center;
		padding: var(--space-25) 0;
		touch-action: none;
	}
	.handle::before {
		width: 2.25rem;
		height: 0.25rem;
		border-radius: var(--radius-pill);
		background: var(--bg-active);
		content: "";
	}
	.inside {
		min-height: 0;
		padding: 0 var(--space-3) var(--space-3);
		overflow-y: auto;
		overscroll-behavior: contain;
	}
</style>
