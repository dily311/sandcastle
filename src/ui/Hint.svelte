<script lang="ts">
	import Popover from "./Popover.svelte";

	/** A question mark that explains, for what does not need to be on screen all the time. */
	let { label, text }: { label: string; text: string } = $props();
</script>

<Popover {label} icon="help" role="dialog" above>
	{#snippet children()}<p>{text}</p>{/snippet}
</Popover>

<style>
	p {
		max-width: 16rem;
		padding: var(--space-2);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-regular);
	}
</style>
