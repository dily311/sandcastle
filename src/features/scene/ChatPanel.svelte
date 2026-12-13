<script lang="ts">
	import { onMount } from "svelte";
	import { _ } from "svelte-i18n";
	import { ChevronRight, FileSearch, GripVertical, Pencil, Plus, Trash2, UserCog } from "@lucide/svelte";
	import { drops, extOf, storeFile } from "$/app/drop.svelte";
	import { nav } from "$/app/nav.svelte";
	import { panel } from "$/app/panel.svelte";
	import { call, commands } from "$shared/ipc/client";
	import ChatCastTab from "$/features/cast/ChatCastTab.svelte";
	import { library } from "$/features/character/library.svelte";
	import BookPicker from "$/features/lorebook/BookPicker.svelte";
	import MemoryPanel from "$/features/memory/MemoryPanel.svelte";
	import type { MemoryStore } from "$/features/memory/memoryStore.svelte";
	import type { MemoryTabId } from "$/features/memory/types";
	import ModelPicker from "$/features/settings/ModelPicker.svelte";
	import { formatTypeOf, isChatProfile } from "$/features/settings/providers";
	import { moveItem, Sortable } from "$shared/dnd/sortable.svelte";
	import { estimateTokens } from "$shared/token";
	import { appSetting } from "$shared/stores/appSetting.svelte";
	import { confirmAction } from "$shared/stores/confirm.svelte";
	import { toasts } from "$shared/stores/toast.svelte";
	import {
		Button,
		ChipPicker,
		IconButton,
		ProfilePicker,
		SearchSelect,
		Switch,
		type ProfileOption,
	} from "$shared/ui";
	import BookmarkList from "./BookmarkList.svelte";
	import BranchTree from "./BranchTree.svelte";
	import ChatAssetsTab from "./ChatAssetsTab.svelte";
	import ChatTocTab from "./ChatTocTab.svelte";
	import ContextMeter from "./ContextMeter.svelte";
	import NotesPanel from "./NotesPanel.svelte";
	import OptionLock from "./OptionLock.svelte";
	import RegexEditDialog from "./RegexEditDialog.svelte";
	import {
		deleteRegexScript,
		getContextUsage,
		getStorySettings,
		listRegexScripts,
		updateStorySettings,
		upsertRegexScript,
		type ContextUsageData,
		type RegexScriptData,
		type StorySettingsData,
		type StorySettingsPatch,
	} from "./storyPanelApi";
	import type { SceneStore } from "./sceneStore.svelte";
	import type { ActorRef, StorySummary } from "./types";

	interface Props {
		story: StorySummary;
		store: SceneStore;
		memory: MemoryStore;
		memoryEnabled: boolean;
		memoryPeople: ActorRef[];
		memoryToday: string;
		memoryTab?: MemoryTabId;
		presenceOptions: { id: string; label: string }[];
		readingSeq?: number | null;
		draftText?: string;
		onopenstory: (id: string) => void;
		onjump: (seq: number) => void;
		oneditbookmark: (seq: number, note: string | null) => Promise<void> | void;
		onremovebookmark: (seq: number) => Promise<void> | void;
		onsetpresence: (ids: string[]) => Promise<void> | void;
		oncastchange?: () => void;
		onpreviewprompt: () => Promise<void> | void;
		ondeletestory?: () => Promise<void> | void;
	}

	let {
		story,
		store,
		memory,
		memoryEnabled,
		memoryPeople,
		memoryToday,
		memoryTab = $bindable<MemoryTabId>("diary"),
		presenceOptions,
		readingSeq = null,
		draftText = "",
		onopenstory,
		onjump,
		oneditbookmark,
		onremovebookmark,
		onsetpresence,
		oncastchange,
		onpreviewprompt,
		ondeletestory,
	}: Props = $props();

	let showBookmarks = $state(false);
	let settings = $state<StorySettingsData | null>(null);
	let usage = $state<ContextUsageData | null>(null);
	let usageLoading = $state(false);
	let scripts = $state<RegexScriptData[]>([]);
	let regexVersion = $state(0);

	const mainCharId = $derived(story.people[0] ?? null);
	const character = $derived(library.character(mainCharId));

	$effect(() => {
		if (!library.loaded) void library.load().catch(() => {});
		if (!appSetting.value) void appSetting.load().catch(() => {});
	});

	let settingsError = $state(false);
	onMount(() => {
		void getStorySettings(story.id)
			.then((result) => {
				if (result?.locks) settings = result;
				else settingsError = true;
			})
			.catch(() => (settingsError = true));
	});

	let usageLoadSeq = 0;
	async function loadUsage() {
		const id = story.id;
		const seq = ++usageLoadSeq;
		usageLoading = true;
		try {
			const res = await getContextUsage(id);
			if (seq === usageLoadSeq) usage = res;
		} catch {
			if (seq === usageLoadSeq) usage = null;
		} finally {
			if (seq === usageLoadSeq) usageLoading = false;
		}
	}

	$effect(() => {
		void story.id;
		void store.events.length;
		void effectiveApiId;
		void shownModel;
		void shownPreset;
		void effectivePersonaId;
		void regexVersion;
		if (panel.tab === "context" && settings && !store.streaming) {
			void loadUsage();
		}
	});

	$effect(() => {
		void story.id;
		void regexVersion;
		if (panel.tab !== "settings") return;
		let stale = false;
		void listRegexScripts()
			.then((r) => { if (!stale) scripts = r; })
			.catch(() => { if (!stale) scripts = []; });
		return () => { stale = true; };
	});

	// ---- Story Settings: API, Model, Preset, Persona with locks ----
	const DEFAULT = "";
	const chatApis = $derived(
		library.apis.filter((a) => isChatProfile({ formatType: formatTypeOf(a.provider) })),
	);
	const apiOptions = $derived([
		{ value: DEFAULT, label: $_("chatPanel.appDefault") },
		...chatApis.map((a) => ({
			value: a.id,
			label: a.model ? `${a.name} · ${a.model}` : `${a.name} (${a.provider})`,
		})),
	]);
	const presetOptions = $derived([
		{ value: DEFAULT, label: $_("chatPanel.appDefault") },
		...library.presets.map((p) => ({ value: p.id, label: p.name })),
	]);

	const lockedApi = $derived(settings ? settings.locks.profile : !!story.profile);
	const lockedModel = $derived(settings ? settings.locks.model : false);
	const lockedPreset = $derived(settings ? settings.locks.preset : !!story.preset);
	const lockedPersona = $derived(settings ? settings.locks.persona : false);

	const effectiveApiId = $derived(
		(lockedApi ? (settings?.profile ?? story.profile) : null) ||
			appSetting.value?.selectedApiProfile ||
			chatApis.find((a) => a.isDefault)?.id ||
			chatApis[0]?.id ||
			"",
	);
	const effectiveApi = $derived(chatApis.find((a) => a.id === effectiveApiId));
	const shownModel = $derived(
		(lockedModel ? settings?.model : null) ||
			appSetting.value?.selectedModel ||
			effectiveApi?.model ||
			null,
	);
	const effort = $derived(appSetting.value?.reasoningEffort ?? "auto");

	const charPreset = $derived(character?.defaultPromptPresetId || null);
	const shownPreset = $derived(
		(lockedPreset ? (settings?.preset ?? story.preset) : null) ||
			charPreset ||
			appSetting.value?.selectedPreset ||
			null,
	);
	const presetFrom = $derived(charPreset ? $_("chatPanel.fromCharDefault") : $_("chatPanel.fromGlobal"));
	const personaFrom = $derived($_("chatPanel.fromGlobal"));

	const effectivePersonaId = $derived(
		(lockedPersona ? (settings?.persona ?? story.persona) : null) ||
			library.defaultPersonaId ||
			story.persona ||
			library.personas[0]?.id ||
			"",
	);
	const persona = $derived(library.persona(effectivePersonaId) ?? library.personas[0]);
	const personaOptions = $derived<ProfileOption[]>(
		library.personas.map((p) => ({
			id: p.id,
			name: p.name,
			display: p.alias,
			avatar: p.avatar,
			avatarFit: p.avatarFit,
			color: p.color,
			description: p.description,
		})),
	);

	async function patchStory(patch: StorySettingsPatch) {
		const id = story.id;
		try {
			const saved = await updateStorySettings(id, patch);
			settings = saved;
			const current = store.stories.find((s) => s.id === id);
			if (current) {
				current.profile = saved.profile;
				current.preset = saved.preset;
				current.persona = saved.persona;
				const person = library.persona(saved.persona);
				if (person) current.personaActor = { id: person.id, name: person.name };
			}
		} catch {
			// The IPC client reports failed saves. Keep the note drafts editable.
		}
	}

	function toggleApi() {
		void patchStory({ profile: lockedApi ? null : effectiveApiId, locks: { profile: !lockedApi } });
	}

	function toggleModel() {
		void patchStory({ model: lockedModel ? null : shownModel, locks: { model: !lockedModel } });
	}

	function togglePreset() {
		void patchStory({ preset: lockedPreset ? null : shownPreset, locks: { preset: !lockedPreset } });
	}

	function togglePersona() {
		void patchStory({ persona: lockedPersona ? null : effectivePersonaId, locks: { persona: !lockedPersona } });
	}

	function pickApi(id: string) {
		if (!lockedApi) {
			void appSetting.update({ selectedApiProfile: id || null });
			return;
		}
		void patchStory({ profile: id || null });
	}

	function pickModel(model: string | null) {
		if (!lockedModel) {
			void appSetting.update({ selectedModel: model });
			return;
		}
		void patchStory({ model });
	}

	function pickEffort(v: string) {
		void appSetting.update({ reasoningEffort: v === "auto" ? null : v });
	}

	async function pickPreset(id: string) {
		if (lockedPreset) {
			await patchStory({ preset: id || null });
			return;
		}
		await appSetting.update({ selectedPreset: id });
		if (charPreset && charPreset !== id) {
			const name = library.presets.find((p) => p.id === charPreset)?.name ?? "?";
			toasts.info($_("chatPanel.charStillWins", { values: { kind: $_("chatPanel.kindPreset"), name } }));
		}
	}

	async function pickPersona(id: string) {
		if (lockedPersona) {
			await patchStory({ persona: id });
			return;
		}
		await library.setDefaultPersona(id);
	}

	const panelZone = () => document.querySelector(".side-panel, .sheet");
	$effect(() => {
		if (panel.tab !== "context") return;
		return drops.register({
			priority: 2,
			zone: panelZone,
			label: $_("chatPanel.dropPresetLabel"),
			hint: $_("chatPanel.dropPresetHint"),
			accept: (f) => extOf(f) === "json",
			ondrop: async (files) => {
				let lastPresetId: string | null = null;
				for (const f of files) {
					const path = await storeFile(f);
					const imported = await call(commands.importFilePath(path), { source: "preset" }).catch(() => null);
					if (imported?.kind === "preset") lastPresetId = imported.id;
				}
				await library.load().catch(() => {});
				if (lastPresetId) {
					await pickPreset(lastPresetId);
					toasts.info($_("chatPanel.presetAppliedToast"));
				}
			},
		});
	});

	const storyLorebooks = $derived(settings?.lorebooks ?? []);

	const draftTokens = $derived(estimateTokens(draftText));

	// ---- Regex scripts (global + character + story) ----
	const applied = $derived(
		scripts.filter(
			(s) =>
				s.scope === "global" ||
				(s.scope === "character" && !!mainCharId && s.scopeId === mainCharId) ||
				(s.scope === "story" && s.scopeId === story.id),
		),
	);
	const scopeName = $derived({
		global: $_("chatPanel.scopeGlobal"),
		character: $_("chatPanel.scopeChar"),
		story: $_("chatPanel.thisConvHeading"),
	} as const);
	const SCOPES = ["global", "character", "story"] as const;
	const groups = $derived(
		SCOPES.map((scope) => ({
			scope,
			list: applied.filter((s) => s.scope === scope).sort((a, b) => a.sortOrder - b.sortOrder),
		})).filter((g) => g.list.length),
	);

	async function reorder(scope: string, from: number, to: number) {
		const list = moveItem(groups.find((g) => g.scope === scope)?.list ?? [], from, to);
		for (const [i, s] of list.entries()) {
			if (s.sortOrder === i * 10) continue;
			const saved = await upsertRegexScript({ ...s, sortOrder: i * 10 });
			scripts = scripts.map((x) => (x.id === s.id ? saved : x));
		}
		regexVersion += 1;
	}
	const sorters = Object.fromEntries(
		SCOPES.map((scope) => [scope, new Sortable((from, to) => void reorder(scope, from, to))]),
	) as Record<(typeof SCOPES)[number], Sortable>;

	let regexEditor: RegexEditDialog | undefined = $state();
	function onRegexSaved(saved: RegexScriptData) {
		scripts = scripts.some((x) => x.id === saved.id)
			? scripts.map((x) => (x.id === saved.id ? saved : x))
			: [...scripts, saved];
		regexVersion += 1;
	}

	async function toggleScript(s: RegexScriptData, enabled: boolean) {
		const saved = await upsertRegexScript({ ...s, enabled });
		scripts = scripts.map((x) => (x.id === s.id ? saved : x));
		regexVersion += 1;
	}

	async function removeScript(s: RegexScriptData) {
		if (
			!(await confirmAction({
				title: $_("chatPanel.deleteRegexTitle"),
				message: $_("chatPanel.deleteRegexMsg", { values: { name: s.name } }),
				confirmLabel: $_("common.delete"),
				danger: true,
			}))
		) {
			return;
		}
		await deleteRegexScript(s.id);
		scripts = scripts.filter((x) => x.id !== s.id);
		regexVersion += 1;
	}

	async function handleDeleteStory() {
		if (!ondeletestory) return;
		const ok = await confirmAction({
			title: $_("convCard.deleteTitle"),
			message: $_("convCard.deleteMsg", { values: { title: story.title || $_("convCard.untitled") } }),
			confirmLabel: $_("common.delete"),
			danger: true,
		});
		if (ok) await ondeletestory();
	}
</script>

{#if panel.tab === "cast"}
	<div class="panel-body">
		{#if presenceOptions.length > 0}
			<section>
				<h4>{$_("scene.presence.label")}</h4>
				<ChipPicker
					options={presenceOptions}
					value={store.presence}
					label={$_("scene.presence.label")}
					empty={$_("scene.presence.empty")}
					onchange={(ids) => void onsetpresence(ids)}
				/>
			</section>
			<hr />
		{/if}
		<ChatCastTab conversationId={story.id} onchange={oncastchange} />
	</div>
{:else if panel.tab === "assets"}
	<ChatAssetsTab characterId={mainCharId} storyId={story.id} />
{:else if panel.tab === "branches"}
	<BranchTree
		tree={store.branchTree}
		loading={store.branchesLoading}
		activeStoryId={story.id}
		activeLastSeq={store.events.at(-1)?.seq ?? 0}
		stories={store.stories}
		onopen={onopenstory}
	/>
{:else if panel.tab === "toc"}
	<div class="toc-wrap">
		<ChatTocTab
			events={store.events}
			chapters={memory.chapters}
			bookmarks={store.bookmarks}
			{readingSeq}
			{onjump}
			bind:showBookmarks
		>
			{#snippet bookmarksView()}
				<BookmarkList
					bookmarks={store.bookmarks}
					events={store.events}
					loading={store.bookmarksLoading}
					{onjump}
					oneditnote={oneditbookmark}
					onremove={onremovebookmark}
				/>
			{/snippet}
		</ChatTocTab>
	</div>
{:else if panel.tab === "memory"}
	{#if memoryEnabled}
		<MemoryPanel
			embedded
			storyId={story.id}
			personaId={effectivePersonaId || null}
			people={memoryPeople}
			today={memoryToday}
			store={memory}
			bind:tab={memoryTab}
			{onjump}
		/>
	{:else}
		<div class="panel-body">
			<p class="faint">{$_("chatPanel.memoryDisabledHint")}</p>
		</div>
	{/if}
{:else if !settings}
	<div class="panel-body">
		<p class="faint">{settingsError ? $_("chatPanel.settingsError") : $_("contextMeter.loading")}</p>
	</div>
{:else if panel.tab === "context"}
	<div class="panel-body preset-edit">
		<section>
			<h4 class="h-row">
				<span>{$_("chatPanel.contextHeading")}</span>
				<IconButton size="sm" label={$_("scene.previewPrompt.aria")} onclick={() => void onpreviewprompt()}>
					<FileSearch />
				</IconButton>
			</h4>
			<ContextMeter {usage} loading={usageLoading} {draftTokens} />
		</section>
		<section>
			<h4>
				{$_("chatPanel.presetHeading")}
				<span class="faint">
					{lockedPreset ? $_("chatPanel.presetConvPicked") : $_("chatPanel.presetDefaultPicked")}
				</span>
			</h4>
			<SearchSelect
				value={shownPreset ?? DEFAULT}
				options={presetOptions}
				label={$_("chatPanel.presetConvAria")}
				onchange={(v) => void pickPreset(v)}
			/>
		</section>
	</div>
{:else}
	<div class="panel-body">
		<section>
			<h4>{$_("chatPanel.thisConvHeading")}</h4>
			<div class="row">
				<span>API</span>
				<div class="with-btn">
					<SearchSelect
						value={effectiveApi?.id ?? DEFAULT}
						options={effectiveApi ? apiOptions.slice(1) : apiOptions}
						label={$_("chatPanel.apiConvAria")}
						onchange={(v) => pickApi(v)}
					/>
					<IconButton
						label={$_("chatPanel.openApiSettingsAria")}
						size="sm"
						onclick={() => void nav.go({ page: "settings", tab: "api" })}
					>
						<Plus />
					</IconButton>
					<OptionLock
						locked={lockedApi}
						from={$_("chatPanel.fromGlobal")}
						disabled={!lockedApi && !effectiveApi}
						onclick={toggleApi}
					/>
				</div>
			</div>
			<div class="row">
				<span>{$_("chatPanel.modelLabel")}</span>
				<div class="with-btn">
					<ModelPicker
						profile={effectiveApi}
						value={shownModel}
						onchange={pickModel}
						{effort}
						oneffort={lockedModel ? undefined : pickEffort}
						label={$_("chatPanel.modelConvAria")}
					/>
					<OptionLock
						locked={lockedModel}
						from={$_("chatPanel.fromGlobal")}
						disabled={!lockedModel && !shownModel}
						onclick={toggleModel}
					/>
				</div>
			</div>
			<div class="row">
				<span>{$_("chatPanel.presetHeading")}</span>
				<div class="with-btn">
					<SearchSelect
						value={shownPreset ?? DEFAULT}
						options={shownPreset ? presetOptions.slice(1) : presetOptions}
						label={$_("chatPanel.presetHeading")}
						onchange={(v) => void pickPreset(v)}
					/>
					<IconButton
						label={`${$_("chatPanel.quickEditPresetAria")}${usage?.presetName ? ` (${usage.presetName})` : ""}`}
						size="sm"
						onclick={() => (panel.tab = "context")}
					>
						<Pencil />
					</IconButton>
					<OptionLock
						locked={lockedPreset}
						from={presetFrom}
						disabled={!lockedPreset && !shownPreset}
						onclick={togglePreset}
					/>
				</div>
			</div>
			<div class="row">
				<span>{$_("chatPanel.personaLabel")}</span>
				<div class="with-btn">
					<ProfilePicker
						label={$_("chatPanel.changePersonaAria")}
						options={personaOptions}
						value={persona?.id}
						onchange={(id) => void pickPersona(id)}
						onmanage={() => void nav.go({ page: "persona" })}
						manageLabel={$_("chatPanel.managePersonaLabel")}
					/>
					<IconButton
						label={$_("chatPanel.managePersonaLabel")}
						size="sm"
						onclick={() => void nav.go({ page: "persona" })}
					>
						<UserCog />
					</IconButton>
					<OptionLock locked={lockedPersona} from={personaFrom} onclick={togglePersona} />
				</div>
			</div>
		</section>
		<hr />
		<section>
			<h4>{$_("chatPanel.wiHeading")}</h4>
			<div class="wi">
				<span>
					{character?.name ?? $_("chatPanel.charFallback")}
					<small>{$_("chatPanel.wiCharHint")}</small>
				</span>
				<BookPicker
					label={$_("chatPanel.wiCharAria")}
					value={character?.worldInfoIds ?? []}
					onchange={(ids) => {
						if (mainCharId) void library.setCharacterWorldInfo(mainCharId, ids);
					}}
				/>
			</div>
			<div class="wi">
				<span>
					{$_("chatPanel.wiConvLabel")}
					<small>{$_("chatPanel.wiConvHint")}</small>
				</span>
				<BookPicker
					label={$_("chatPanel.wiConvAria")}
					value={storyLorebooks}
					onchange={(ids) => void patchStory({ lorebooks: ids })}
				/>
			</div>
		</section>
		<hr />
		<NotesPanel
			bare
			memo={settings?.memo ?? ""}
			authorNote={settings?.authorNote ?? ""}
			authorNoteDepth={settings?.authorNoteDepth ?? 4}
			onsaveMemo={(memo) => void patchStory({ memo })}
			onsaveAuthorNote={(authorNote, authorNoteDepth) => void patchStory({ authorNote, authorNoteDepth })}
		/>
		<hr />
		<section>
			<h4>
				{$_("chatPanel.regexHeading")}
				<span class="faint">
					{$_("chatPanel.regexAppliedCount", { values: { count: applied.filter((s) => s.enabled).length } })}
				</span>
			</h4>
			{#each groups as g (g.scope)}
				<details class="rx-group" open>
					<summary class="rx-scope">
						<ChevronRight class="caret" />
						<b>{scopeName[g.scope]}</b>
						<small>{g.list.filter((s) => s.enabled).length}/{g.list.length}</small>
					</summary>
					<ul class="rx">
						{#each g.list as s, i (s.id)}
							{@const sort = sorters[g.scope]}
							<li
								{...sort.item(i)}
								class:dragging={sort.from === i}
								class:over={sort.over === i && sort.from !== i}
							>
								<span class="grip" aria-hidden="true" {...sort.handle(i)}><GripVertical /></span>
								<Switch checked={s.enabled} label={s.name} onchange={(v) => void toggleScript(s, v)} />
								<div class="rx-acts">
									<IconButton
										label={$_("chatPanel.editItemAria", { values: { name: s.name } })}
										size="sm"
										onclick={() => regexEditor?.startEdit(s)}
									>
										<Pencil />
									</IconButton>
									<IconButton
										label={$_("chatPanel.deleteItemAria", { values: { name: s.name } })}
										size="sm"
										variant="danger"
										onclick={() => void removeScript(s)}
									>
										<Trash2 />
									</IconButton>
								</div>
							</li>
						{/each}
					</ul>
				</details>
			{:else}
				<p class="none small">{$_("chatPanel.noRegexHint")}</p>
			{/each}
			<Button
				size="sm"
				variant="ghost"
				onclick={() =>
					regexEditor?.startNew(
						mainCharId ? { scope: "character", scopeId: mainCharId } : { scope: "global", scopeId: null },
					)}
			>
				{#snippet icon()}<Plus />{/snippet}
				{$_("chatPanel.addCharRegexBtn")}
			</Button>
			<RegexEditDialog
				bind:this={regexEditor}
				storyId={story.id}
				storyTitle={story.title}
				sortOrder={applied.length * 10}
				onsaved={onRegexSaved}
			/>
		</section>
		{#if ondeletestory}
			<hr />
			<section>
				<Button block variant="danger" onclick={() => void handleDeleteStory()}>
					{#snippet icon()}<Trash2 />{/snippet}
					{$_("chatPanel.deleteConvBtn")}
				</Button>
			</section>
		{/if}
	</div>
{/if}

<style>
	.wi {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: var(--text-sm);
	}
	.wi small {
		margin-left: 4px;
		font-size: var(--text-xs);
		color: var(--text-faint);
	}
	.with-btn {
		display: flex;
		align-items: center;
		gap: 2px;
		min-width: 0;
		overflow: clip;
		overflow-clip-margin: 6px;
	}
	.with-btn > :global(:first-child) {
		flex: 1;
		min-width: 0;
	}
	hr {
		width: 100%;
		margin: 0;
		border: none;
		border-top: 1px solid var(--border);
	}
	.panel-body {
		display: flex;
		flex-direction: column;
		gap: var(--space-5);
		padding: var(--space-3) var(--space-4) var(--space-4);
		overflow: auto;
	}
	section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	h4 {
		margin: 0;
		font-size: var(--text-xs);
		color: var(--text-muted);
		letter-spacing: 0.04em;
		display: flex;
		justify-content: space-between;
	}
	.row {
		display: grid;
		grid-template-columns: 64px minmax(0, 1fr);
		align-items: center;
		gap: var(--space-2);
		font-size: var(--text-sm);
	}
	.rx-group {
		border: 1px solid var(--border);
		border-radius: var(--radius-md);
		background: var(--surface);
		overflow: hidden;
	}
	.rx-scope {
		display: flex;
		align-items: center;
		gap: 6px;
		padding: 6px 8px;
		font-size: var(--text-xs);
		color: var(--text);
		background: var(--surface-2);
		cursor: pointer;
		list-style: none;
		user-select: none;
	}
	.rx-scope:focus-visible {
		outline-offset: -2px;
	}
	.rx-scope::-webkit-details-marker {
		display: none;
	}
	.rx-scope:hover {
		background: var(--surface-hover);
	}
	.rx-scope :global(.caret) {
		flex: none;
		width: 14px;
		height: 14px;
		color: var(--text-muted);
		transition: transform var(--duration-fast) var(--ease);
	}
	.rx-group[open] > .rx-scope :global(.caret) {
		transform: rotate(90deg);
	}
	.rx-scope b {
		flex: 1;
		font-size: var(--text-xs);
	}
	.rx-scope small {
		color: var(--text-faint);
		font-size: var(--text-xs);
		font-variant-numeric: tabular-nums;
	}
	.rx {
		list-style: none;
		margin: 0;
		padding: 4px;
		border-top: 1px solid var(--border);
	}
	.rx li {
		display: flex;
		align-items: center;
		gap: 4px;
		padding: 2px 4px 2px 2px;
		border-radius: var(--radius-sm);
		cursor: grab;
	}
	.rx li:hover {
		background: var(--surface-hover);
	}
	.rx li :global(.switch-row),
	.rx li > :global(.switch) {
		flex: 1;
		min-width: 0;
	}
	.rx-acts {
		flex: none;
		display: inline-flex;
		align-items: center;
		gap: 1px;
	}
	.rx-acts :global(.icon-btn) {
		width: 24px;
		height: 24px;
	}
	.rx-acts :global(.icon-btn svg) {
		width: 13px;
		height: 13px;
	}
	.rx li.dragging {
		opacity: 0.4;
	}
	.rx li.over {
		box-shadow: inset 0 2px 0 var(--accent);
	}
	.rx .grip {
		display: grid;
		color: var(--text-faint);
	}
	.rx .grip :global(svg) {
		width: 14px;
		height: 14px;
	}
	.none {
		padding: var(--space-4);
		text-align: center;
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
	.none.small {
		padding: 0;
		text-align: left;
	}
	.h-row {
		display: flex;
		align-items: center;
		justify-content: space-between;
	}
	.toc-wrap {
		display: flex;
		flex-direction: column;
		min-height: 0;
		height: 100%;
	}
	.faint {
		color: var(--text-faint);
		font-size: var(--text-xs);
	}
</style>
