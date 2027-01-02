<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { pick } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Select from "$/ui/Select.svelte";
	import TextField from "$/ui/TextField.svelte";
	import type { GameMeta } from "../meta/gameMeta";

	/** Where the story happens, and what is seen and heard there. */
	let { story, game, places, music: cues, save }: { story: Story; game: GameMeta; places: string[]; music: string[]; save: (change: Partial<GameMeta>) => Promise<void> } = $props();
	const app = useApp();
	let place = $state("");

	async function background(name: string) {
		const [file] = await pick("image/*", false);
		const sha = file && (await app.savePicture(file, { storyId: story.id, channel: "scene" }));
		if (sha) await save({ backgrounds: { ...game.backgrounds, [name]: { blobSha256: sha, label: name } } });
	}
	function music(name: string, label: string) {
		const { [name]: _, ...rest } = game.placeBgmCues;
		void save({ placeBgmCues: label ? { ...rest, [name]: label } : rest });
	}
	async function addPlace() {
		const name = place.trim();
		if (!name) return;
		place = "";
		await background(name);
	}
	/** Another name for a place, so that what was said under both is one place. */
	const aliasesOf = (name: string) => Object.entries(game.placeAliases).flatMap(([other, to]) => (to === name ? [other] : [])).join(", ");
	function rename(name: string, text: string) {
		const others = Object.fromEntries(Object.entries(game.placeAliases).filter(([, to]) => to !== name));
		void save({ placeAliases: { ...others, ...Object.fromEntries(text.split(",").map(x => x.trim()).filter(x => x && x !== name).map(x => [x, name])) } });
	}
	function removePlace(name: string) {
		const without = <T,>(all: Record<string, T>) => Object.fromEntries(Object.entries(all).filter(([k]) => k !== name));
		void save({ backgrounds: without(game.backgrounds), placeBgmCues: without(game.placeBgmCues), placeAliases: Object.fromEntries(Object.entries(game.placeAliases).filter(([, to]) => to !== name)) });
	}
</script>

<p>{t("game.placesHelp")}</p>
{#each places as name (name)}
	<fieldset>
		<legend>{name}</legend>
		<button type="button" class="picture sc-press" aria-label={t("game.background", { name })} onclick={() => background(name)}>{#if game.backgrounds[name]}<Picture sha256={game.backgrounds[name].blobSha256} storyId={story.id} channel="scene" thumbnail />{:else}{t("game.noBackground")}{/if}</button>
		{#if cues.length}<Select label={t("game.placeMusic")} value={game.placeBgmCues[name] ?? ""} options={[{ value: "", label: t("game.placeNoMusic") }, ...cues.map(c => ({ value: c, label: c }))]} onchange={label => music(name, label)} />{/if}
		<IconButton icon="trash" label={t("game.placeRemove", { name })} onclick={() => removePlace(name)} />
		<TextField label={t("game.aliases")} value={aliasesOf(name)} onchange={e => rename(name, e.currentTarget.value)} />
	</fieldset>
{/each}
<form onsubmit={e => (e.preventDefault(), void addPlace())}><TextField label={t("game.placeName")} bind:value={place} maxlength={120} /><Button type="submit" disabled={!place.trim()}>{t("game.placeAdd")}</Button></form>

<style>
	p {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	fieldset {
		display: flex;
		flex-wrap: wrap;
		align-items: end;
		gap: var(--space-8);
		min-width: 0;
		margin: 0;
		padding: var(--space-12);
		border: 0;
		border-radius: var(--radius-card);
		background-color: var(--color-sunken);
		--color-input: var(--color-popover);
	}
	fieldset :global(select) {
		background-color: var(--color-input);
	}
	legend {
		float: left;
		width: 100%;
		padding: 0;
		font: var(--text-body-strong);
	}
	form {
		display: grid;
		grid-template-columns: 1fr auto;
		align-items: end;
		gap: var(--space-8);
	}
	.picture {
		width: var(--width-tile-small);
		height: var(--size-app);
		overflow: hidden;
		border-radius: var(--radius-control);
		font: var(--text-caption);
	}
	.picture :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
</style>
