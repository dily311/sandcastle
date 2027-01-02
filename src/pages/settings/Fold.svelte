<script lang="ts">
	import type { Snippet } from "svelte";
	import Icon from "$/ui/Icon.svelte";

	/** Settings few people need, out of the way until they are asked for. */
	let { title, open = $bindable(false), children }: { title: string; open?: boolean; children: Snippet } = $props();
</script>

<details bind:open>
	<summary><span>{title}</span><Icon name="forward" small /></summary>
	{@render children()}
</details>

<style>
	details:not(:first-child) {
		border-top: var(--stroke-thin) solid var(--color-line);
	}
	summary {
		display: flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-setting);
		font: var(--text-body);
		cursor: pointer;
		list-style: none;
	}
	summary::-webkit-details-marker {
		display: none;
	}
	span {
		flex: 1;
	}
	summary > :global(.icon) {
		color: var(--color-text-faint);
		transition: rotate var(--motion-hover) var(--ease-in-out);
	}
	details[open] > summary > :global(.icon) {
		rotate: 90deg;
	}
</style>
