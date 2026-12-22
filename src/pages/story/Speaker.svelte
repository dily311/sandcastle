<script lang="ts">
	import type { Snippet } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Face from "$/ui/Face.svelte";

	/** A face in its own column, and beside it the name with what they say. */
	let { person, name = person?.name, children }: { person: Person | undefined; name?: string | null; children: Snippet } = $props();
</script>

<div class="line">
	{#if person}<Face {person} size="1.625rem" />{/if}
	<div class="words">
		{#if name}<b>{name}</b>{/if}
		{@render children()}
	</div>
</div>

<style>
	.line {
		display: flex;
		gap: var(--space-2);
	}
	.words {
		flex: 1;
		min-width: 0;
	}
	b {
		display: flex;
		align-items: center;
		min-height: 1.625rem;
		margin-bottom: var(--space-1);
		font-size: var(--fs-secondary);
	}
</style>
