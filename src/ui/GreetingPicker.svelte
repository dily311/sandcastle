<script lang="ts">
	import { t } from "$/i18n/index.svelte";
	import IconButton from "./IconButton.svelte";

	/** Goes through a few texts, one at a time. */
	let { at, count, onstep }: { at: number; count: number; onstep: (at: number) => void } = $props();
</script>

<div>
	<IconButton icon="back" label={t("people.previousGreeting")} disabled={at === 0} onclick={() => onstep(at - 1)} />
	<span aria-live="polite">{at + 1} / {count}</span>
	<IconButton icon="forward" label={t("people.nextGreeting")} disabled={at === count - 1} onclick={() => onstep(at + 1)} />
</div>

<style>
	div {
		display: flex;
		align-items: center;
		gap: var(--space-3);
	}
	div > :global(button:enabled) {
		background: var(--bg-sunken);
	}
	span {
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		font-variant-numeric: tabular-nums;
	}
</style>
