<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import Face from "$/ui/Face.svelte";

	let { person, name = person?.name }: { person: Person | undefined; name?: string | null } = $props();
</script>

{#if name}<header>{#if person}<Face {person} size="1.625rem" />{/if}<b>{name}</b></header>{/if}

<style>
	header {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin-bottom: var(--space-1);
		font-size: var(--fs-secondary);
	}
</style>
