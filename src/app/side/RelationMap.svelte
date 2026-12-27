<script lang="ts">
	import type { PersonRecordV1_Serialize as Person } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Face from "$/ui/Face.svelte";
	import type { Relation } from "./relations";

	/** Everyone on a ring, and lines between those who keep each other in mind. A press on a name leaves only the lines of that person. */
	let { people, relations }: { people: Person[]; relations: Relation[] } = $props();
	let chosen = $state<string | null>(null);
	const spots = $derived(
		new Map(
			people.map((person, i) => {
				const angle = (i / people.length) * Math.PI * 2 - Math.PI / 2;
				return [person.id, { x: 50 + Math.cos(angle) * 36, y: 50 + Math.sin(angle) * 36 }];
			}),
		),
	);
	const faint = (r: Relation) => chosen !== null && !r.between.includes(chosen);
	const nameOf = (id: string) => people.find(p => p.id === id)?.name ?? "";
	const shown = $derived(relations.filter(r => !faint(r)));
	const between = (r: Relation) => r.between.map(nameOf).join(" · ");
</script>

<div class="map">
	<svg viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
		{#each relations as r (r.between.join())}
			{@const [a, b] = r.between.map(id => spots.get(id)!)}
			<line class:faint={faint(r)} x1={a.x} y1={a.y} x2={b.x} y2={b.y} />
		{/each}
	</svg>
	{#each relations as r (r.between.join())}
		{@const [a, b] = r.between.map(id => spots.get(id)!)}
		<span class="tie" class:faint={faint(r)} style:left="{a.x * 0.56 + b.x * 0.44}%" style:top="{a.y * 0.56 + b.y * 0.44}%">{r.label || r.memories.length}</span>
	{/each}
	{#each people as person (person.id)}
		{@const spot = spots.get(person.id)!}
		<button type="button" class="person" aria-pressed={chosen === person.id} style:left="{spot.x}%" style:top="{spot.y}%" onclick={() => (chosen = chosen === person.id ? null : person.id)}><Face {person} size="var(--size-avatar-header)" shape="circle" /><b>{person.name}</b></button>
	{/each}
</div>
{#if shown.length}
	<ul aria-label={t("relations.title")}>
		{#each shown as r (r.between.join())}
			<li><b>{between(r)}</b>{#each r.memories.slice(0, 3) as memory (memory.id)}<p><small>{nameOf(memory.who[0])}</small> {memory.text}</p>{/each}</li>
		{/each}
	</ul>
{:else}
	<p class="none">{t("relations.none")}</p>
{/if}

<style>
	.map {
		position: relative;
		height: var(--height-space);
		overflow: hidden;
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
	}
	svg {
		position: absolute;
		inset: 0;
		width: 100%;
		height: 100%;
	}
	line {
		stroke: var(--color-line-strong);
		stroke-width: var(--stroke-thin);
		vector-effect: non-scaling-stroke;
	}
	.person,
	.tie {
		position: absolute;
		translate: -50% -50%;
	}
	.person {
		display: grid;
		justify-items: center;
		gap: var(--space-4);
		padding: var(--space-4);
		border-radius: var(--radius-control);
		cursor: pointer;
	}
	.person b {
		font: var(--text-caption-strong);
	}
	.person[aria-pressed="true"] {
		background-color: var(--color-selected);
		color: var(--color-on-selected);
	}
	.tie {
		padding: 0 var(--space-6);
		background-color: var(--color-sunken);
		color: var(--color-text-soft);
		font: var(--text-caption);
		white-space: nowrap;
	}
	.faint {
		opacity: var(--opacity-away);
	}
	ul {
		display: flex;
		flex-direction: column;
		gap: var(--space-12);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li b {
		font: var(--text-body-medium);
	}
	li p,
	.none {
		color: var(--color-text-soft);
	}
	small {
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
</style>
