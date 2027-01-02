<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { pick } from "$/app/files";
	import { bgmConfigOf } from "$/app/music";
	import { assetsOf } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import type { Timeline } from "$/pages/story/timeline.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Select from "$/ui/Select.svelte";
	import { stageSetOf } from "../live/clip";
	import type { ImageRef } from "../meta/gameMeta";
	import type { Player } from "../player.svelte";
	import { cueAt, type StageCharacter, type StageCue } from "../vn/direction";
	import { withCue } from "./staging";

	/** Stages the words on screen by hand, from there on. */
	let { story, timeline, player, onclose }: { story: Story; timeline: Timeline; player: Player; onclose: () => void } = $props();
	const app = useApp();
	const { event, mark, stage, at } = untrack(() => ({ event: player.event, mark: player.mark, stage: player.stage, at: player.beat?.at ?? 0 }));
	const own = stage?.cues.find(c => c.textOffset === at);
	const shown = cueAt(stage, at);
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	const looksOf = (person: (typeof cast)[number]) => [...new Set([...assetsOf(person).expressions.map(e => e.label), ...stageSetOf(person).clips.map(c => c.label)])];
	const cues = $derived(bgmConfigOf(story).cues);
	let background = $state.raw<ImageRef | undefined>(own?.background);
	let people = $state.raw<StageCharacter[] | undefined>(shown.characters);
	let cg = $state.raw<ImageRef | undefined>(own?.cg);
	let transition = $state<"cut" | "fade">(own?.transition ?? "fade");
	let bgmCue = $state(own?.bgmCue ?? "");
	const positions = ["left", "center", "right"] as const;

	const on = (id: string) => people?.find(p => p.personId === id);
	function put(id: string, name: string, next: Partial<StageCharacter> | null) {
		const rest = (people ?? []).filter(p => p.personId !== id);
		people = next ? [...rest, { personId: id, name, expression: "", position: "center" as const, ...on(id), ...next }] : rest;
	}
	async function choose() {
		const [file] = await pick("image/*", false);
		const sha = file && (await app.savePicture(file, { storyId: story.id, channel: event?.channel ?? "scene" }));
		if (sha) cg = { blobSha256: sha, label: file.name.slice(0, 120) };
	}
	async function save(cue: Omit<StageCue, "textOffset" | "locked"> | null) {
		if (!event || !mark) return;
		const next = withCue(stage, mark, at, cue);
		try {
			await app.commands.storyStageSetV1({ storyId: story.id, seq: event.seq, swipe: mark.activeSwipe, textHash: mark.textHash, stageJson: next && JSON.stringify(next), ...app.fence() });
			await timeline.refresh();
			onclose();
		} catch (error) {
			showError(t("error.save"), error);
		}
	}
</script>

<Dialog title={t("game.direct")} {onclose}>
	<p>{t("game.directHelp")}</p>
	<div class="row"><span>{t("game.directBackground")}</span><Select label={t("game.directBackground")} value={background?.blobSha256 ?? ""} options={[{ value: "", label: t("game.directSame") }, ...Object.entries(player.game.backgrounds).map(([name, image]) => ({ value: image.blobSha256, label: name }))]} onchange={sha => (background = Object.values(player.game.backgrounds).find(b => b.blobSha256 === sha))} /></div>
	{#each cast as person (person.id)}
		{@const here = on(person.id)}
		<div class="person">
			<label><input type="checkbox" checked={!!here} onchange={e => put(person.id, person.name, e.currentTarget.checked ? {} : null)} />{person.name}</label>
			{#if here}
				<Select label={t("game.directLook", { name: person.name })} value={here.expression} options={[{ value: "", label: t("game.directUsual") }, ...looksOf(person).map(l => ({ value: l, label: l }))]} onchange={expression => put(person.id, person.name, { expression })} />
				<Select label={t("game.directWhere", { name: person.name })} value={here.position} options={positions.map(p => ({ value: p, label: t(`game.position.${p}`) }))} onchange={position => put(person.id, person.name, { position })} />
			{/if}
		</div>
	{/each}
	<div class="row"><span>{t("game.directPicture")}</span><span class="cg">{#if cg}<span class="thumb"><Picture sha256={cg.blobSha256} storyId={story.id} channel="scene" thumbnail /></span><Button onclick={() => (cg = undefined)}>{t("game.directNoPicture")}</Button>{:else}<Button onclick={choose}>{t("game.directPick")}</Button>{/if}</span></div>
	{#if cues.length}<div class="row"><span>{t("game.sceneMusic")}</span><Select label={t("game.sceneMusic")} value={bgmCue} options={[{ value: "", label: t("game.directSame") }, ...cues.map(c => ({ value: c.label, label: c.label }))]} onchange={next => (bgmCue = next)} /></div>{/if}
	<div class="row"><span>{t("game.directChange")}</span><Select label={t("game.directChange")} value={transition} options={[{ value: "fade", label: t("game.transition.fade") }, { value: "cut", label: t("game.transition.cut") }]} onchange={next => (transition = next)} /></div>
	<div class="end">
		{#if own}<Button onclick={() => save(null)}>{t("game.directRemove")}</Button>{/if}
		<Button look="primary" disabled={!mark} onclick={() => save({ transition, ...(background && { background }), ...(people && { characters: people }), ...(cg && { cg }), ...(bgmCue && { bgmCue }) })}>{t("common.save")}</Button>
	</div>
</Dialog>

<style>
	p {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
	}
	.person {
		display: grid;
		grid-template-columns: minmax(0, 1fr) repeat(2, minmax(0, 1fr));
		align-items: center;
		gap: var(--space-8);
	}
	.person :global(select) {
		min-width: 0;
		width: 100%;
	}
	label {
		display: inline-flex;
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-property);
	}
	input {
		accent-color: var(--color-check, var(--color-accent));
	}
	.cg,
	.end {
		display: flex;
		align-items: center;
		justify-content: flex-end;
		gap: var(--space-8);
	}
	.thumb {
		width: var(--size-app);
		height: var(--size-app);
		overflow: hidden;
		border-radius: var(--radius-control);
	}
	.thumb :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
</style>
