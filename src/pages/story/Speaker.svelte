<script lang="ts">
	import type { Snippet } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Face from "$/ui/Face.svelte";

	/** A face in its own column, and beside it the name with what they say. */
	let { person, name = person?.name, tools, children }: { person: Person | undefined; name?: string | null; tools?: Snippet; children: Snippet } = $props();
</script>

<div class="line">
	{#if person}<Face {person} size="1.625rem" />{/if}
	<div class="words">
		{#if name || tools}<div class="head">{#if name}<b>{name}</b>{/if}{@render tools?.()}</div>{/if}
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
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		min-height: 1.625rem;
		margin-bottom: var(--space-1);
	}
	b {
		font-size: var(--fs-secondary);
	}
</style>
