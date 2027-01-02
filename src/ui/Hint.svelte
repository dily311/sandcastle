<script lang="ts">
	import Icon from "./Icon.svelte";
	import Tooltip from "./Tooltip.svelte";

	/** A quiet question mark that explains on hover, without button chrome. */
	let { label, text }: { label: string; text: string } = $props();
</script>

<span class="hint">
	<Tooltip plain {label}>
		{#snippet trigger()}<Icon name="help" small />{/snippet}
		{text}
	</Tooltip>
</span>

<style>
	.hint {
		display: inline-flex;
		align-items: center;
		color: var(--color-text-faint);
	}
	.hint:hover,
	.hint:focus-within {
		color: var(--color-text-soft);
	}
</style>
