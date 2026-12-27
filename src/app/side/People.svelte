<script lang="ts">
	import Face from "$/ui/Face.svelte";
	import { useApp } from "../state.svelte";

	/** Small overlapping faces. */
	let { ids }: { ids: string[] } = $props();
	const app = useApp();
	const people = $derived(ids.flatMap(id => app.person(id) ?? []));
</script>

{#if people.length}
	<span>{#each people.slice(0, 5) as person (person.id)}<Face {person} size="1.25rem" />{/each}<i>{people.map(p => p.name).join(", ")}</i></span>
{/if}

<style>
	span {
		display: inline-flex;
		align-items: center;
		min-width: 0;
	}
	span > :global(span) {
		margin-right: -0.25rem;
	}
	i {
		margin-left: var(--space-10);
		overflow: hidden;
		font-style: normal;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
</style>
