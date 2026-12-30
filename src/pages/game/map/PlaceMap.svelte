<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Face from "$/ui/Face.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Backdrop from "../Backdrop.svelte";
	import type { Player } from "../player.svelte";
	import { createPlaces, type Spot } from "./places.svelte";

	/** The places of the story and who is likely to be there at this hour. */
	let { story, timeline, player, onmeet }: { story: Story; timeline: Timeline; player: Player; onmeet: () => void } = $props();
	const app = useApp();
	const places = createPlaces(app, () => story, untrack(() => timeline), untrack(() => player));
	let at = $state<string | null>(null);
	let who = $state.raw<string[]>([]);
	const spot = $derived(places.spots.find(s => s.name === at));
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	function look(next: Spot) {
		at = next.name;
		player.preview = next.name;
		who = next.people.length ? next.people.map(p => p.person.id) : app.hereOf(story.id);
	}
	$effect(() => () => void (player.preview = null));
	async function meet() {
		if (!spot || !who.length || timeline.writing) return;
		if (await places.meet(spot.name, who)) {
			app.game.tally("met");
			onmeet();
		}
	}
</script>

<div class="map" data-staged data-part="game">
	<Backdrop {story} sha256={player.backdrop} />
	<div class="places">
		<div class="end"><Button onclick={onmeet}>{t("game.toTalk")}</Button></div>
		{#if places.spots.length}
			<ul aria-label={t("game.places")}>
				{#each places.spots as one (one.name)}
					<li>
						<button type="button" class="place sc-press sc-edge" aria-pressed={at === one.name} onclick={() => look(one)}>
							<span class="picture">{#if one.picture}<Picture sha256={one.picture} storyId={story.id} channel="scene" thumbnail />{/if}</span>
							<b>{one.name}</b>
							<span class="faces">{#each one.people as { person, doing } (person.id)}<span title={doing ? `${person.name} · ${doing}` : person.name}><Face {person} shape="circle" size="1.5rem" /></span>{/each}</span>
						</button>
					</li>
				{/each}
			</ul>
		{:else}
			<EmptyState title={t("game.noPlaces")} body={t("game.noPlacesBody")} />
		{/if}
		{#if spot}
			<section aria-label={spot.name} data-region="popover">
				<h2>{spot.name}</h2>
				<div class="people" role="group" aria-label={t("game.meetWho")}>
					{#each cast as person (person.id)}
						<label><input type="checkbox" checked={who.includes(person.id)} onchange={e => (who = e.currentTarget.checked ? [...who, person.id] : who.filter(id => id !== person.id))} />{person.name}</label>
					{/each}
				</div>
				<Button look="primary" disabled={!who.length || timeline.writing} onclick={meet}>{t("game.meet")}</Button>
			</section>
		{/if}
	</div>
</div>

<style>
	.map {
		position: relative;
		display: flex;
		flex: 1;
		flex-direction: column;
		min-height: 0;
		overflow: hidden;
	}
	.places {
		position: relative;
		z-index: var(--layer-content);
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-16);
		width: min(100%, var(--width-page));
		min-height: 0;
		margin: 0 auto;
		padding: calc(var(--height-bar) + var(--safe-top) + var(--space-8)) var(--space-page) calc(var(--space-16) + var(--safe-bottom));
		overflow-y: auto;
	}
	.end {
		display: flex;
		justify-content: flex-end;
	}
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(var(--width-tile), 1fr));
		gap: var(--space-12);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.place {
		--press-rest: var(--color-popover);
		display: grid;
		gap: var(--space-8);
		width: 100%;
		padding: var(--space-8);
		border-radius: var(--radius-card);
		text-align: left;
	}
	.place[aria-pressed="true"] {
		--edge: var(--color-text);
	}
	.picture {
		aspect-ratio: var(--ratio-photo);
		overflow: hidden;
		border-radius: var(--radius-control);
		background-color: var(--color-sunken);
	}
	.picture :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
	b {
		font: var(--text-body-strong);
	}
	.faces {
		display: flex;
		gap: var(--space-4);
		min-height: var(--size-avatar-medium);
	}
	section {
		display: grid;
		gap: var(--space-12);
		padding: var(--space-16);
		border-radius: var(--radius-card);
		box-shadow: var(--shadow-popover);
	}
	h2 {
		margin: 0;
		font: var(--text-section);
	}
	.people {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8) var(--space-16);
	}
	label {
		display: inline-flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-control);
	}
	input {
		accent-color: var(--color-check, var(--color-accent));
	}
</style>
