<script lang="ts">
	import type { Snippet } from "svelte";

	/** A small word beside a name. The tone says how much it matters, not what it is. */
	let { tone = "neutral", children }: { tone?: "neutral" | "accent" | "ok" | "warn" | "danger"; children: Snippet } = $props();
</script>

<span class="badge" data-tone={tone}>{@render children()}</span>

<style>
	.badge {
		display: inline-flex;
		flex: none;
		align-items: center;
		min-height: var(--height-badge);
		padding: 0 var(--space-6);
		border-radius: var(--radius-badge);
		background-color: var(--color-sunken);
		color: var(--color-text-soft);
		font: var(--text-badge);
		white-space: nowrap;
	}
	[data-tone="accent"],
	[data-tone="ok"] {
		background-color: var(--color-accent-soft);
		color: var(--color-accent-text);
	}
	[data-tone="warn"] {
		background-color: var(--color-yellow-soft);
		color: var(--color-yellow-text);
	}
	[data-tone="danger"] {
		background-color: var(--color-danger-soft);
		color: var(--color-danger-text);
	}
</style>