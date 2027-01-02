<script lang="ts">
	import type { RoutineAtV1 as Routine, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { canonical } from "./meta/gameMeta";
	import type { Player } from "./player.svelte";

	/** Takes everyone who is here somewhere else. */
	let { story, timeline, player, onclose }: { story: Story; timeline: Timeline; player: Player; onclose: () => void } = $props();
	const app = useApp();
	let routines = $state.raw<Routine[]>([]);
	$effect(() => {
		app.commands.storyRoutinesAtV1(story.id, null).then(
			found => (routines = found),
			() => {}, // The other places are still there.
		);
	});
	/** Every place the game, the days of its people, and the story itself name. */
	const places = $derived.by(() => {
		const { game } = player;
		const told = timeline.events.flatMap(e => (e.channel === "scene" ? (e.place ?? []) : []));
		return [...new Set([...Object.keys(game.backgrounds), ...Object.keys(game.placeBgmCues), ...game.scenes.flatMap(s => s.place ?? []), ...routines.map(r => r.place), timeline.place ?? "", ...told].map(name => canonical(game, name)).filter(Boolean))];
	});
	let other = $state("");
	/** What is said next happens there. */
	function go(place: string) {
		timeline.place = place;
		player.toEnd();
		onclose();
	}
</script>

<Dialog title={t("game.move")} {onclose}>
	<div class="list">{#each places as name (name)}<Button aria-current={name === player.place ? "location" : undefined} onclick={() => go(name)}>{name}</Button>{/each}</div>
	<form onsubmit={e => (e.preventDefault(), other.trim() && go(other.trim()))}><TextField label={t("game.otherPlace")} bind:value={other} maxlength={120} /><Button type="submit" disabled={!other.trim()}>{t("game.go")}</Button></form>
</Dialog>

<style>
	.list {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
	form {
		display: grid;
		grid-template-columns: 1fr auto;
		align-items: end;
		gap: var(--space-8);
	}
</style>
