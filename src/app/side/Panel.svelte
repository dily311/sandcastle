<script lang="ts">
	import type { Snippet } from "svelte";

	/** Shared look of the inspector: small headings, label and control side by side. */
	let { children }: { children: Snippet } = $props();
</script>

<div class="panel">{@render children()}</div>

<style>
	.panel {
		display: flex;
		flex-direction: column;
		gap: var(--space-16);
		padding: var(--space-8) var(--panel-end, var(--space-12)) var(--space-20) var(--space-12);
	}
	/* Dialogs and popovers opened from here keep their own look. */
	.panel :global {
		section:where(:not(dialog *, [popover] *)) {
			display: flex;
			flex-direction: column;
			gap: var(--space-8);
			min-width: 0;
		}
		h2:where(:not(dialog *, [popover] *)) {
			display: flex;
			align-items: center;
			justify-content: space-between;
			gap: var(--space-8);
			color: var(--color-group, var(--color-text-soft));
			font: var(--text-group, var(--text-caption-medium));
		}
		h2 small,
		.note {
			color: var(--color-text-soft);
			font: var(--text-caption);
		}
		hr {
			width: 100%;
			height: 1px;
			margin: 0;
			border: 0;
			background: var(--color-line);
		}
		.row {
			display: grid;
			grid-template-columns: var(--width-label) minmax(0, 1fr);
			align-items: center;
			gap: var(--space-8);
			font: var(--text-body);
		}
		.control {
			display: flex;
			align-items: center;
			gap: var(--space-2);
			min-width: 0;
		}
		.control > :first-child {
			flex: 1;
			min-width: 0;
		}
		select {
			width: 100%;
			min-width: 0;
		}
		textarea:where(:not(dialog *, [popover] *)),
		input:not([type="range"], [type="checkbox"], [type="radio"]):where(:not(dialog *, [popover] *)) {
			width: 100%;
			min-height: var(--height-property);
			padding: var(--space-6) var(--space-12);
			border: 0;
			border-radius: var(--radius-control);
			background: var(--color-input);
			color: var(--color-text);
			font: var(--text-body);
		}
		textarea:where(:not(dialog *, [popover] *)) {
			min-height: 6.5rem;
			max-height: 22rem;
			resize: vertical;
			field-sizing: content;
		}
		button[aria-label]:where(:not(.wide, dialog *, [popover] *)) {
			width: 2rem;
			height: var(--height-control);
		}
		/* An icon at the end of a line ends where the fields end. */
		:is(.control, .line, .top, h2, form) > button[aria-label]:last-child:where(:not(.wide, .tool, [role], dialog *, [popover] *)) {
			justify-self: end;
			margin-right: calc(-1 * var(--bleed-icon));
		}
		.slider > button[aria-label] {
			margin-right: calc(-1 * var(--bleed-icon));
		}
		/* The button is taller than the words beside it, and does not push them down. */
		h2 > button[aria-label]:where(:not(dialog *, [popover] *)) {
			margin-block: calc(-1 * var(--space-8));
		}
		button.plain:where(:not(dialog *, [popover] *)),
		button.danger:where(:not(dialog *, [popover] *)) {
			min-height: var(--height-property);
		}
		button.danger:where(:not(dialog *, [popover] *)) {
			background-color: var(--color-danger-soft);
		}
	}
</style>
