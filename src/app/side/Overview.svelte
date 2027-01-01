<script lang="ts">
	import { displayDate } from "$/ui/time";
	import { drop } from "$/app/drop";
	import type { ProactivePolicyV1 as Policy, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import ThemeSwatch from "$/ui/ThemeSwatch.svelte";
	import { dressed, shownMode, themes, wornId } from "../appearance.svelte";
	import AddModel from "$/pages/settings/AddModel.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Hint from "$/ui/Hint.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Switch from "$/ui/Switch.svelte";
	import Picker from "$/ui/Picker.svelte";
	import AddCast from "../AddCast.svelte";
	import DeleteStoryDialog from "../DeleteStoryDialog.svelte";
	import { byName } from "../listing.svelte";
	import { templates } from "../game.svelte";
	import LazyPart from "../LazyPart.svelte";
	import { lazy } from "../lazyLoad.svelte";
	import { isDaily, themeIdOf, views } from "../people";
	import { useApp } from "../state.svelte";
	import ClockDialog from "./ClockDialog.svelte";
	import Bgm from "./Bgm.svelte";
	import Appearance from "./Appearance.svelte";
	import Chips from "./Chips.svelte";
	import ExportStory from "./ExportStory.svelte";
	import ModelSelect from "./ModelSelect.svelte";
	import Notes from "./Notes.svelte";
	import Panel from "./Panel.svelte";
	import PresetSelect from "./PresetSelect.svelte";
	import RegexDialog from "./RegexDialog.svelte";
	import RegexGroup from "./RegexGroup.svelte";
	import StatusSettings from "./StatusSettings.svelte";
	import { blank, presetRegex, scriptsOf } from "./regexes";

	let { story, onpreset, onscripts = () => {} }: { story: Story; onpreset: () => void; onscripts?: () => void } = $props();
	const app = useApp();
	const { library, providers } = app;
	const choice = $derived(app.generation(story.id));
	const persona = $derived(app.person(story.personaId));
	const personas = $derived(app.people.filter(p => p.kind === "persona").toSorted((a, b) => byName(a.name, b.name)));
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	const time = $derived(displayDate(Number(story.clock.effectiveClockAtMs), language(), { dateStyle: "long", timeStyle: "short" }));
	const telling = $derived(app.telling(story.id));
	const tell = (change: { view?: string; focusId?: string }) => app.patchStoryMeta(story.id, { narrator: { view: telling.view, focusId: telling.focus?.id ?? null, ...change } });
	let deleting = $state(false);
	let naming = $state(false);
	let setting = $state(false);
	let arranging = $state(false);
	let reading = $state(false);
	const ownTheme = $derived(themes().find(x => x.id === themeIdOf(story))?.id ?? "");
	let gaming = $state(false);
	const gameSettings = lazy(() => import("$/pages/game/GameSettings.svelte"));
	/** The same story, as text or as one of the games. */
	function show(name: string) {
		const template = templates.find(x => x === name);
		if (template) app.game.pick(story.id, template);
		app.game.show(story.id, template ? "game" : "story");
		app.agents.delete(story.id);
		app.router.closeDrawer();
	}
	/** The character a new regex is for. */
	let adding = $state<string | null>(null);

	const books = $derived([...library.of("lorebook", "global"), ...library.of("lorebook", "story", story.id)]);
	const bound = $derived(library.binding(story.id)?.lorebookIds ?? []);
	const chip = (item: { id: string; name: string }) => ({ id: item.id, label: item.name });
	const bind = (lorebookIds: string[]) => library.bind(story.id, { lorebookIds });
	const openBook = (id: string) => app.router.go({ page: "world", id });
	async function newBook() {
		const made = await library.add("lorebook", t("lore.bookOf", { title: story.title }), { entries: [] });
		if (!made) return;
		await bind([...bound, made.id]);
		openBook(made.id);
	}

	async function bringBook(given?: File[]) {
		const added = await library.importFile("lorebook", "global", null, given);
		if (added.length) await bind([...bound, ...added.map(b => b.id)]);
	}

	/** Whether the characters may write first. The rest of it is set on the phone, under routines. */
	let policy = $state.raw<Policy | null>(null);
	$effect(() => {
		app.commands.scheduleGetProactivePolicyV1(story.id).then(
			found => (policy = found),
			error => showError(t("error.load"), error),
		);
	});
	async function letWrite(enabled: boolean) {
		if (!policy) return;
		const { updatedAtMs: _, failing: __, ...input } = policy;
		try {
			policy = await app.commands.scheduleSetProactivePolicyV1({ ...input, enabled });
			if (enabled) void app.outreach.look(story.id);
		} catch (error) {
			showError(t("error.save"), error);
		}
	}

	const preset = $derived(library.get(library.binding(story.id)?.presetId));
	const embedded = $derived(preset?.enabled ? presetRegex(preset) : null);
	const regexes = $derived(
		[
			{ id: "global", name: t("side.global"), items: library.of("regex", "global") },
			...(preset && embedded?.regexEnabled && embedded.regexScripts.length ? [{ id: `preset-${preset.id}`, name: `${t("side.preset")} · ${preset.name}`, items: [preset] }] : []),
			...cast.map(p => ({ id: p.id, name: p.name, items: library.of("regex", "character", p.id) })),
			{ id: "story", name: t("side.thisStory"), items: library.of("regex", "story", story.id) },
		].filter(group => group.items.length),
	);
	const active = $derived(regexes.flatMap(g => g.items).reduce((n, item) => n + (item.enabled ? scriptsOf(item).filter(s => !s.disabled).length : 0), 0));

	function useProfile(id: string) {
		const profile = providers.get(id);
		if (profile) void app.setGeneration(story.id, profile.id, profile.defaultModel);
	}
</script>

{#snippet swatch(id: string)}<ThemeSwatch theme={dressed(id || wornId(app.settings?.theme ?? ""), shownMode())} />{/snippet}

<Panel>
	<section>
		<h2>{t("side.thisStory")}</h2>
		<div class="row">
			<span aria-hidden="true">API</span>
			<div class="control">
				{#if choice}
					<Picker label={t("settings.providers")} value={choice.profile.id} options={providers.list.map(p => ({ value: p.id, label: p.name, detail: p.defaultModel }))} onchange={useProfile} />
				{:else}
					<span class="note">{t("story.nobody")}</span>
				{/if}
				<IconButton icon="plus" label={t("providers.add")} onclick={() => app.router.go({ page: "settings", tab: "providers", item: "new" })} />
			</div>
		</div>
		{#if choice}
			<div class="row">
				<span aria-hidden="true">{t("providers.model")}</span>
				<div class="control">
					<ModelSelect {story} {choice} />
					<IconButton icon="plus" label={t("providers.addModel")} onclick={() => (naming = true)} />
				</div>
			</div>
		{/if}
		<div class="row">
			<span aria-hidden="true">{t("side.preset")}</span>
			<div class="control">
				<PresetSelect {story} />
				<IconButton icon="edit" label={t("side.editPreset")} onclick={onpreset} />
			</div>
		</div>
		<div class="row">
			<span aria-hidden="true">{t("story.persona")}</span>
			<div class="control">
				<Picker label={t("story.persona")} value={persona?.id ?? ""} options={[...personas.map(p => ({ value: p.id, label: p.name, person: p })), { value: "", label: t("story.nobody") }]} onchange={id => app.setPersona(story.id, id || null)} />
				<IconButton icon="plus" label={t("side.managePersonas")} onclick={() => app.router.go({ page: "personas" })} />
			</div>
		</div>
		<div class="row">
			<span aria-hidden="true">{t("side.storySettings")}</span>
			<div class="control"><button type="button" class="wide sc-pick" aria-label={t("side.storySettings")} onclick={() => (arranging = true)}><span>{t("side.manage")}</span><Icon name="forward" small /></button></div>
		</div>
		<div class="row">
			<span aria-hidden="true">{t("look.text")}</span>
			<div class="control"><button type="button" class="wide sc-pick" aria-label={t("look.text")} onclick={() => (reading = true)}><span>{t("side.manage")}</span><Icon name="forward" small /></button></div>
		</div>
		{#if app.playable && !isDaily(story)}
			<div class="row">
				<span aria-hidden="true">{t("game.view")}</span>
				<div class="control">
					<Picker label={t("game.view")} value={app.plays(story.id) ? app.game.templateOf(story.id) : "story"} options={(["story", ...templates] as const).map(name => ({ value: name, label: t(`game.${name}`) }))} onchange={show} />
					<IconButton icon="settings" label={t("game.settings")} onclick={() => (gaming = true)} />
				</div>
			</div>
		{/if}
		{#if policy?.enabled && policy.failing}<p class="note" role="alert">{t("life.failing")}</p><Button onclick={() => letWrite(true)}>{t("life.retry")}</Button>{/if}
	</section>
	<hr />
	<Notes {story} />
	<hr />
	<section>
		<h2>{t("side.lore")}</h2>
		{#each cast as person (person.id)}
			{@const own = library.of("lorebook", "character", person.id)}
			<div class="books" {@attach drop(".json", files => library.importFile("lorebook", "character", person.id, files), { one: true })}>
				<span>{person.name} <small class="note">{t("side.loreCharacter")}</small></span>
				<Chips
					label={t("side.loreOf", { name: person.name })}
					picked={own.filter(b => b.enabled).map(chip)}
					more={[...own.filter(b => !b.enabled).map(b => ({ label: b.name, run: () => void library.save(b, { enabled: true }) })), { label: t("side.fromFile"), run: () => void library.importFile("lorebook", "character", person.id) }]}
					onremove={id => library.save(library.get(id)!, { enabled: false })}
					onopen={openBook}
				/>
			</div>
		{/each}
		<div class="books" {@attach drop(".json", bringBook, { one: true })}>
			<span>{t("side.loreStory")}</span>
			<Chips
				label={t("side.loreStory")}
				picked={bound.flatMap(id => library.get(id) ?? []).map(chip)}
				onremove={id => bind(bound.filter(b => b !== id))}
				onopen={openBook}
				more={[...books.filter(b => !bound.includes(b.id)).map(b => ({ label: b.name, run: () => void bind([...bound, b.id]) })), { label: t("library.new.lorebook"), run: () => void newBook() }, { label: t("side.fromFile"), run: () => void bringBook() }]}
			/>
		</div>
	</section>
	<hr />
	<section>
		<h2>{t("side.regex")} <small>{t("side.regexActive", { count: String(active) })}</small></h2>
		{#each regexes as group (group.id)}
			<RegexGroup name={group.name} items={group.items} />
		{:else}
			<p class="note">{t("side.noRegex")}</p>
		{/each}
		{#each cast as person (person.id)}
			<Button onclick={() => (adding = person.id)}><Icon name="plus" small />{t("side.addRegex", { name: person.name })}</Button>
		{/each}
	</section>
	<hr />
	<section>
		<h2>{t("storyScripts.title")}</h2>
		<p class="note">{t("storyScripts.help")}</p>
		<Button onclick={onscripts}><Icon name="bolt" small />{t("storyScripts.manage")}</Button>
	</section>
	<hr />
	<section>
		<h2>{t("export.title")}</h2>
		<ExportStory {story} />
	</section>
	<hr />
	<Button look="danger" onclick={() => (deleting = true)}><Icon name="trash" small />{t("side.deleteStory")}</Button>
</Panel>

{#if arranging}
	<Dialog title={t("side.storySettings")} onclose={() => (arranging = false)}>
		<div class="rows">
			{#if app.settings}
				<div class="row"><span aria-hidden="true">{t("settings.theme")}</span><div class="control"><Picker label={t("settings.theme")} value={ownTheme} lead={swatch} options={[{ value: "", label: t("look.appTheme") }, ...themes().map(x => ({ value: x.id, label: x.name }))]} onchange={id => app.patchStoryMeta(story.id, { theme: id || undefined })} /></div></div>
				{#if app.notify?.disguiseMode}<p class="note">{t("theme.disguised")}</p>{/if}
			{/if}
			<div class="cast">
				<span aria-hidden="true">{t("story.cast")}</span>
				<Chips label={t("story.cast")} picked={cast.map(person => ({ id: person.id, label: person.name, person }))} onopen={id => app.router.go({ page: "characters", id })} onremove={id => app.removeCast(story.id, id)}>
					{#snippet add()}<AddCast {story} />{/snippet}
				</Chips>
			</div>
			<div class="row">
				<span aria-hidden="true">{t("view.title")}</span>
				<div class="control">
					<Picker label={t("view.title")} value={telling.view} options={views.filter(v => v !== "characters" || cast.length).map(v => ({ value: v, label: t(`view.${v}`), detail: t(`view.${v}Help`) }))} onchange={view => tell({ view })} />
				</div>
			</div>
			{#if telling.view !== "characters" && telling.view !== "omniscient"}
				<div class="row">
					<span aria-hidden="true">{t("view.focus")}</span>
					<div class="control">
						<Picker label={t("view.focus")} value={telling.focus?.id ?? ""} options={[persona, ...cast].filter(p => p !== undefined).map(p => ({ value: p.id, label: p.name, person: p }))} onchange={focusId => tell({ focusId })} />
					</div>
				</div>
			{/if}
			<div class="row">
				<span>{t("side.time")}</span>
				<div class="control"><span>{time}</span><IconButton icon="clock" label={t("clock.title")} onclick={() => (setting = true)} /></div>
			</div>
			{#if policy && persona && cast.length}
				<div class="row">
					<span aria-hidden="true">{t("life.first")}</span>
					<div class="control"><Switch label={t("life.first")} checked={policy.enabled} onchange={letWrite} /><Hint label={t("life.aboutFirst")} text={t("life.firstHelp")} /></div>
				</div>
			{/if}
		</div>
		<StatusSettings {story} />
		<Bgm {story} />
	</Dialog>
{/if}
{#if reading}<Appearance {story} onclose={() => (reading = false)} />{/if}
{#if gaming}<LazyPart of={gameSettings} props={{ story, onclose: () => void (gaming = false) }} dialog />{/if}
{#if setting}<ClockDialog {story} onclose={() => (setting = false)} />{/if}
{#if naming && choice}
	<Dialog title={t("providers.addModel")} onclose={() => (naming = false)}>
		<AddModel profile={choice.profile} name="" onadd={model => app.setGeneration(story.id, choice.profile.id, model.id, model)} oncancel={() => (naming = false)} />
	</Dialog>
{/if}
{#if deleting}<DeleteStoryDialog {story} onclose={() => (deleting = false)} />{/if}
{#if adding}
	{@const owner = adding}
	<RegexDialog script={blank()} onsave={script => library.add("regex", script.scriptName, [script], "character", owner)} onclose={() => (adding = null)} />
{/if}

<style>
	.wide {
		display: flex;
		align-items: center;
		min-height: var(--height-property);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
	}
	.wide > span {
		flex: 1;
		text-align: left;
	}
	.rows {
		display: flex;
		flex-direction: column;
		gap: var(--space-8);
	}
	.cast {
		display: grid;
		gap: var(--space-4);
		--color-card: var(--color-input);
	}
	.rows .row {
		display: grid;
		grid-template-columns: var(--width-label) minmax(0, 1fr);
		align-items: center;
		gap: var(--space-8);
		min-height: var(--height-property);
	}
	.rows .control {
		display: flex;
		align-items: center;
		gap: var(--space-4);
	}
	.rows .control > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
	.rows .control > :global([role="switch"]) {
		flex: none;
	}
	.books {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		font: var(--text-body);
	}
</style>
