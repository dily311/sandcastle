<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import AddModel from "$/pages/settings/AddModel.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import Face from "$/ui/Face.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Picker from "$/ui/Picker.svelte";
	import AddCast from "../AddCast.svelte";
	import DeleteStoryDialog from "../DeleteStoryDialog.svelte";
	import { byName } from "../listing.svelte";
	import { views } from "../people";
	import { href } from "../router.svelte";
	import { useApp } from "../state.svelte";
	import ClockDialog from "./ClockDialog.svelte";
	import Chips from "./Chips.svelte";
	import ExportStory from "./ExportStory.svelte";
	import ModelSelect from "./ModelSelect.svelte";
	import Notes from "./Notes.svelte";
	import Panel from "./Panel.svelte";
	import PresetSelect from "./PresetSelect.svelte";
	import RegexDialog from "./RegexDialog.svelte";
	import RegexGroup from "./RegexGroup.svelte";
	import { blank, scriptsOf } from "./regexes";

	let { story, onpreset }: { story: Story; onpreset: () => void } = $props();
	const app = useApp();
	const { library, providers } = app;
	const choice = $derived(app.generation(story.id));
	const persona = $derived(app.person(story.personaId));
	const personas = $derived(app.people.filter(p => p.kind === "persona").toSorted((a, b) => byName(a.name, b.name)));
	const cast = $derived(app.castOf(story.id).flatMap(id => app.person(id) ?? []));
	const time = $derived(new Date(Number(story.clock.effectiveClockAtMs)).toLocaleString(language(), { dateStyle: "long", timeStyle: "short" }));
	const telling = $derived(app.telling(story.id));
	const tell = (change: { view?: string; focusId?: string }) => app.patchStoryMeta(story.id, { narrator: { view: telling.view, focusId: telling.focus?.id ?? null, ...change } });
	let deleting = $state(false);
	let naming = $state(false);
	let setting = $state(false);
	/** The character a new regex is for. */
	let adding = $state<string | null>(null);

	const books = $derived([...library.of("lorebook", "global"), ...library.of("lorebook", "story", story.id)]);
	const bound = $derived(library.binding(story.id)?.lorebookIds ?? []);
	const chip = (item: { id: string; name: string }) => ({ id: item.id, label: item.name });
	const bind = (lorebookIds: string[]) => library.bind(story.id, { lorebookIds });
	const openBook = (id: string) => app.router.go({ page: "library", id });
	async function newBook() {
		const made = await library.add("lorebook", t("lore.bookOf", { title: story.title }), { entries: [] });
		if (!made) return;
		await bind([...bound, made.id]);
		openBook(made.id);
	}

	const regexes = $derived(
		[
			{ id: "global", name: t("side.global"), items: library.of("regex", "global") },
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
				<IconButton icon="characters" label={t("side.managePersonas")} onclick={() => app.router.go({ page: "personas" })} />
			</div>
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
			<span>{t("story.cast")}</span>
			<div class="control">
				<div class="cast">
					{#each cast as person (person.id)}
						<a href={href({ page: "characters", id: person.id })}><Face {person} size="1.5rem" />{person.name}</a>
					{:else}
						<span class="note">{t("story.nobody")}</span>
					{/each}
				</div>
				<AddCast {story} />
			</div>
		</div>
		<div class="row">
			<span>{t("side.time")}</span>
			<div class="control"><span>{time}</span><IconButton icon="clock" label={t("clock.title")} onclick={() => (setting = true)} /></div>
		</div>
	</section>
	<hr />
	<section>
		<h2>{t("side.lore")}</h2>
		{#each cast as person (person.id)}
			{@const own = library.of("lorebook", "character", person.id)}
			<div class="books">
				<span>{person.name} <small class="note">{t("side.loreCharacter")}</small></span>
				<Chips
					label={t("side.loreOf", { name: person.name })}
					picked={own.filter(b => b.enabled).map(chip)}
					others={own.filter(b => !b.enabled).map(chip)}
					onadd={id => library.save(library.get(id)!, { enabled: true })}
					onremove={id => library.save(library.get(id)!, { enabled: false })}
					onimport={() => library.importFile("lorebook", "character", person.id)}
					onopen={openBook}
				/>
			</div>
		{/each}
		<div class="books">
			<span>{t("side.loreStory")} <small class="note">{t("side.loreStoryHelp")}</small></span>
			<Chips
				label={t("side.loreStory")}
				picked={bound.flatMap(id => library.get(id) ?? []).map(chip)}
				others={books.filter(b => !bound.includes(b.id)).map(chip)}
				onadd={id => bind([...bound, id])}
				onremove={id => bind(bound.filter(b => b !== id))}
				onopen={openBook}
				onnew={newBook}
				onimport={async () => {
					const added = await library.importFile("lorebook");
					if (added.length) await bind([...bound, ...added.map(b => b.id)]);
				}}
			/>
		</div>
	</section>
	<hr />
	<Notes {story} />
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
		<h2>{t("export.title")}</h2>
		<ExportStory {story} />
	</section>
	<hr />
	<Button look="danger" onclick={() => (deleting = true)}><Icon name="trash" small />{t("side.deleteStory")}</Button>
</Panel>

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
	.cast {
		display: flex;
		flex-direction: column;
	}
	a {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-height: 2rem;
	}
	a:hover {
		text-decoration: underline;
	}
	.books {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		font-size: var(--fs-secondary);
	}
</style>
