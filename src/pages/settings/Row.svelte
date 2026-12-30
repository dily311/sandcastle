<script lang="ts">
	import type { Snippet } from "svelte";

	let { label, help, badge, field = false, children }: { label: string; help?: string; /** A word that stands beside the name. */ badge?: string; /** Something to write or choose in. They are all as wide as each other. */ field?: boolean; children: Snippet } = $props();
</script>

<div class="row">
	<div class="text"><b>{label}{#if badge}<i>{badge}</i>{/if}</b>{#if help}<span>{help}</span>{/if}</div>
	<div class="control" class:field>{@render children()}</div>
</div>

<style>
	/* Lines part the settings of one card. */
	.row + :global(.row) {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	.row {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-8) var(--space-24);
		min-height: var(--height-setting);
		padding: var(--space-6) 0;
	}
	.text {
		display: flex;
		flex: 1 1 12.5rem;
		flex-direction: column;
	}
	b {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-6);
		font: var(--text-body);
	}
	i {
		padding: var(--space-2) var(--space-6);
		border-radius: var(--radius-small);
		background: var(--color-accent-soft);
		font: var(--text-caption-medium);
	}
	span {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.control {
		font: var(--text-body);
	}
	.field {
		--height-pick: var(--height-button);
		width: var(--width-options);
		max-width: 100%;
	}
	/* On a phone it stands below its name, and takes the whole line. */
	:global(:root[data-size="small"]) .field {
		width: 100%;
	}
	.field > :global(*) {
		width: 100%;
	}
</style>
