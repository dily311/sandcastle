<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import Lazy from "$/app/LazyPart.svelte";
	import { lazy } from "$/app/lazyLoad.svelte";
	import type { MusicPlace } from "$/app/music.svelte";
	import { useApp } from "$/app/state.svelte";
	import StoryView from "./StoryView.svelte";
	import { createTimeline } from "./timeline.svelte";

	/** One story on screen, however it is shown. What was read, typed, and played stays when only the view changes. */
	let { story }: { story: Story } = $props();
	const app = useApp();
	const timeline = createTimeline(app, untrack(() => story.id));
	const game = lazy(() => import("$/pages/game/GameView.svelte"));
	const playing = $derived(app.plays(story.id));
	/** Where the game is, for the music. */
	let at = $state.raw<MusicPlace>({ anchor: null, previewPlace: null });
	const where = $derived<MusicPlace | null>(app.playable ? (playing ? at : { anchor: null, previewPlace: timeline.place }) : null);
	/** Earlier replies may supply the active cue even when the newest reply stays unchanged. */
	const sceneVersion = $derived(timeline.events.map(e => `${e.uid}:${e.rev}`).join("|"));
	$effect(() => {
		const id = story.id;
		void [app.personaEpoch, app.restoreGeneration, app.visibilityEpoch];
		untrack(() => app.music.enterStory(id));
	});
	$effect(() => {
		if (!timeline.loaded) return;
		const now = where;
		void [timeline.revision, sceneVersion, story.id, story.metaJson, app.personaEpoch, app.restoreGeneration, app.visibilityEpoch];
		untrack(() => void app.music.syncStory(story.id, now));
	});
	$effect(() => () => app.music.leaveStory());
</script>

{#if playing}<Lazy of={game} props={{ story, timeline, onmove: (next: MusicPlace) => (at = next) }} />{:else}<StoryView {story} {timeline} />{/if}
