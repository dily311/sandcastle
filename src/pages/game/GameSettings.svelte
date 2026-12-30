<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { bgmConfigOf } from "$/app/music";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import RadioGroup from "$/ui/RadioGroup.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Convert from "./convert/Convert.svelte";
	import { gameOf, withGame, type GameMeta } from "./meta/gameMeta";
	import { createProgress } from "./progress.svelte";
	import { romance } from "./rules/templates";
	import Diagnosis from "./settings/Diagnosis.svelte";
	import Endings from "./settings/Endings.svelte";
	import Places from "./settings/Places.svelte";
	import Scenes from "./settings/Scenes.svelte";
	import Variables from "./settings/Variables.svelte";

	/** What makes this story a game. */
	let { story, onclose }: { story: Story; onclose: () => void } = $props();
	const app = useApp();
	const tabs = ["variables", "places", "scenes", "endings", "check", "convert"] as const;
	let tab = $state<(typeof tabs)[number]>("variables");
	const game = $derived(gameOf(story));
	const music = $derived(bgmConfigOf(story).cues.map(c => c.label));
	const places = $derived([...new Set([...Object.keys(game.backgrounds), ...Object.keys(game.placeBgmCues), ...Object.values(game.placeAliases)])]);
	const progress = createProgress(app, () => story);
	const save = (change: Partial<GameMeta>) => app.patchStoryMeta(story.id, withGame(story, change));
	const empty = $derived(!game.variables.length && !game.scenes.length && !game.endings.length);
</script>

<Dialog title={t("game.settings")} wide {onclose}>
	<RadioGroup label={t("game.settings")} value={tab} options={tabs.map(name => ({ value: name, label: t(`game.tab.${name}`) }))} onchange={next => (tab = next)} />
	{#if empty && tab !== "places" && tab !== "convert"}<div class="start"><span>{t("game.romance.help")}</span><Button onclick={() => { const { variables, scenes, endings } = romance(); void save({ variables, scenes, endings }); }}>{t("game.romance.use")}</Button></div>{/if}
	{#if tab === "variables"}<Variables {game} {save} />
	{:else if tab === "places"}<Places {story} {game} {places} {music} {save} />
	{:else if tab === "scenes"}<Scenes {game} {places} {music} now={progress.now.sceneId ?? null} {save} />
	{:else if tab === "endings"}<Endings {game} seen={progress.now.endings.map(e => e.id)} {save} />
	{:else if tab === "check"}<Diagnosis {game} {music} />
	{:else}
		<Convert {story} />
		{#if app.settings?.media.speech.enabled}
			<label><span>{t("game.autoVoice")}<small>{t("game.autoVoiceHelp")}</small></span><Switch label={t("game.autoVoice")} checked={app.game.autoVoice} onchange={on => (app.game.autoVoice = on)} /></label>
		{/if}
	{/if}
</Dialog>

<style>
	.start,
	label {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-12);
	}
	.start span,
	small {
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	small {
		display: block;
	}
</style>
