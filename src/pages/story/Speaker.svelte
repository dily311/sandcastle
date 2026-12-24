<script lang="ts">
	import type { Snippet } from "svelte";
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Face from "$/ui/Face.svelte";

	/** Who speaks, on a line of its own, and under it what they say. */
	let { person, name = person?.name, number = null, tools, children }: { person: Person | undefined; name?: string | null; /** Counted over the whole story. */ number?: number | null; tools?: Snippet; children: Snippet } = $props();
</script>

{#if name || number !== null || tools}
	<div class="head">
		{#if person}<Face {person} size="2rem" />{/if}
		{#if name}<b>{name}</b>{/if}
		{#if number !== null}<small>#{number}</small>{/if}
		{#if tools}<span class="tools">{@render tools()}</span>{/if}
	</div>
{/if}
{@render children()}

<style>
	.head {
		display: flex;
		align-items: center;
		gap: 0.5625rem;
		min-height: 2rem;
		margin-bottom: var(--space-25);
	}
	b {
		overflow: hidden;
		font-size: var(--fs-body);
		font-weight: var(--fw-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	small {
		color: var(--text-tertiary);
		font-size: var(--fs-caption);
	}
	.tools {
		display: inline-flex;
		align-items: center;
		min-width: 0;
		margin-left: auto;
	}
</style>
