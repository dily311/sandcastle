<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { bgmConfigOf } from "$/app/music";
	import { pick } from "$/app/files";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Picture from "$/ui/Picture.svelte";
	import Select from "$/ui/Select.svelte";
	import Switch from "$/ui/Switch.svelte";
	import TextField from "$/ui/TextField.svelte";
	import { gameOf, shownAs, visibilities, withGame, type GameMeta, type GameVariable, type VariableType } from "./meta/gameMeta";

	/** What makes this story a game: the values that change, and the places it happens in. */
	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const game = $derived(gameOf(story));
	const cues = $derived(bgmConfigOf(story).cues);
	const places = $derived([...new Set([...Object.keys(game.backgrounds), ...Object.keys(game.placeBgmCues), ...Object.values(game.placeAliases)])]);
	const types: VariableType[] = ["number", "text", "list"];
	let key = $state("");
	let place = $state("");
	const save = (change: Partial<GameMeta>) => app.patchStoryMeta(story.id, withGame(story, change));
	const taken = $derived(game.variables.some(v => v.key === key.trim()));

	function add() {
		const name = key.trim();
		if (!name || taken) return;
		key = "";
		void save({ variables: [...game.variables, { key: name, type: "number", initial: "0", show: "status", visibility: "system" }] });
	}
	const change = (at: number, next: Partial<GameVariable>) => save({ variables: game.variables.map((v, i) => (i === at ? { ...v, ...next } : v)) });
	const bound = (text: string) => (text.trim() && Number.isFinite(Number(text)) ? Number(text) : undefined);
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

<Dialog title={t("game.settings")} wide {onclose}>
	<section aria-labelledby="game-variables">
		<h3 id="game-variables">{t("game.variables")}</h3>
		<p>{t("game.variablesHelp")}</p>
		{#each game.variables as one, i (one.key)}
			<fieldset>
				<legend>{one.key}</legend>
				<Select label={t("game.type")} value={one.type} options={types.map(x => ({ value: x, label: t(`game.type.${x}`) }))} onchange={type => change(i, { type, initial: type === "list" ? "[]" : type === "number" ? "0" : "", min: undefined, max: undefined })} />
				<Select label={t("game.shown")} value={one.show} options={shownAs.map(x => ({ value: x, label: t(`game.shown.${x}`) }))} onchange={show => change(i, { show })} />
				<Select label={t("game.visibility")} value={one.visibility ?? "system"} options={visibilities.map(x => ({ value: x, label: t(`game.visibility.${x}`) }))} onchange={visibility => change(i, { visibility })} />
				<IconButton icon="trash" label={t("game.variableRemove", { name: one.key })} onclick={() => save({ variables: game.variables.filter((_, at) => at !== i) })} />
				<TextField label={t(one.type === "list" ? "game.initialList" : "game.initial")} value={one.type === "list" ? (JSON.parse(one.initial || "[]") as string[]).join(", ") : one.initial} onchange={e => change(i, { initial: one.type === "list" ? JSON.stringify(e.currentTarget.value.split(",").map(x => x.trim()).filter(Boolean)) : e.currentTarget.value })} />
				{#if one.type === "number"}
					<TextField label={t("game.min")} inputmode="numeric" value={String(one.min ?? "")} onchange={e => change(i, { min: bound(e.currentTarget.value) })} />
					<TextField label={t("game.max")} inputmode="numeric" value={String(one.max ?? "")} onchange={e => change(i, { max: bound(e.currentTarget.value) })} />
				{/if}
			</fieldset>
		{/each}
		<form onsubmit={e => (e.preventDefault(), add())}><TextField label={t("game.variableName")} bind:value={key} maxlength={128} /><Button type="submit" disabled={!key.trim() || taken}>{t("story.add")}</Button></form>
	</section>
	<section aria-labelledby="game-places">
		<h3 id="game-places">{t("game.places")}</h3>
		<p>{t("game.placesHelp")}</p>
		{#each places as name (name)}
			<fieldset>
				<legend>{name}</legend>
				<button type="button" class="picture sc-press" aria-label={t("game.background", { name })} onclick={() => background(name)}>{#if game.backgrounds[name]}<Picture sha256={game.backgrounds[name].blobSha256} storyId={story.id} channel="scene" thumbnail />{:else}{t("game.noBackground")}{/if}</button>
				{#if cues.length}<Select label={t("game.placeMusic")} value={game.placeBgmCues[name] ?? ""} options={[{ value: "", label: t("game.placeNoMusic") }, ...cues.map(c => ({ value: c.label, label: c.label }))]} onchange={label => music(name, label)} />{/if}
				<IconButton icon="trash" label={t("game.placeRemove", { name })} onclick={() => removePlace(name)} />
				<TextField label={t("game.aliases")} value={aliasesOf(name)} onchange={e => rename(name, e.currentTarget.value)} />
			</fieldset>
		{/each}
		<form onsubmit={e => (e.preventDefault(), void addPlace())}><TextField label={t("game.placeName")} bind:value={place} maxlength={120} /><Button type="submit" disabled={!place.trim()}>{t("game.placeAdd")}</Button></form>
	</section>
	{#if app.settings?.media.speech.enabled}
		<label class="voice"><span>{t("game.autoVoice")}<small>{t("game.autoVoiceHelp")}</small></span><Switch label={t("game.autoVoice")} checked={app.game.autoVoice} onchange={on => (app.game.autoVoice = on)} /></label>
	{/if}
</Dialog>

<style>
	section {
		display: grid;
		gap: var(--space-12);
	}
	h3 {
		margin: 0;
		font: var(--text-section);
	}
	p,
	small {
		margin: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	small {
		display: block;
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
	legend {
		float: left;
		width: 100%;
		padding: 0;
		font: var(--text-body-strong);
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
	form {
		display: grid;
		grid-template-columns: 1fr auto;
		align-items: end;
		gap: var(--space-8);
	}
	.voice {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
	}
</style>
