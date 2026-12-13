<script lang="ts">
	import "$/lib/utils/i18n";
	import { onMount, type Component } from "svelte";
	import { _ } from "svelte-i18n";
	import { Activity, Blocks, BookOpen, ChevronLeft, KeyRound, SlidersHorizontal, ListChecks, Menu, MessagesSquare, Palette, ScrollText, Search, Settings2, Wallet } from "@lucide/svelte";
	import { layout } from "$/app/layout.svelte";
	import { nav, type SettingsTab } from "$/app/nav.svelte";
	import { ConfirmHost, IconButton, Input, Toasts } from "$shared/ui";
	import ActivitySection from "./ActivitySection.svelte";
	import ApiEditor from "./ApiEditor.svelte";
	import ApiSection from "./ApiSection.svelte";
	import BudgetSection from "./BudgetSection.svelte";
	import ChatSection from "./ChatSection.svelte";
	import GeneralSection from "./GeneralSection.svelte";
	import LibrarySection from "./LibrarySection.svelte";
	import LintSection from "./LintSection.svelte";
	import LogSection from "./LogSection.svelte";
	import MemorySection from "./MemorySection.svelte";
	import PluginsSection from "./PluginsSection.svelte";
	import PresetSection from "./PresetSection.svelte";
	import PromptsSection from "./PromptsSection.svelte";
	import ThemeEditor from "./ThemeEditor.svelte";
	import ThemeSection from "./ThemeSection.svelte";
	import { settingsStore, type CorePluginId, type SettingsRepository } from "./settingsStore";

	interface Props {
		store?: SettingsRepository;
		tab?: SettingsTab;
		edit?: string;
		managedNav?: boolean;
	}

	let { store = settingsStore, tab: routeTab, edit: routeEdit, managedNav = false }: Props = $props();

	let localTab = $state<SettingsTab | undefined>(undefined);
	let localEdit = $state<string | undefined>(undefined);

	type SectionId = SettingsTab | "prompts";

	const effectiveRouteTab = $derived(managedNav ? routeTab : (localTab ?? routeTab));
	const effectiveEdit = $derived(managedNav ? routeEdit : localEdit);
	const tab = $derived<SectionId>(
		effectiveRouteTab === "plugins" && effectiveEdit === "prompts" ? "prompts" : (effectiveRouteTab ?? "api"),
	);
	const mobileList = $derived(layout.narrow && !effectiveRouteTab);

	onMount(() => {
		void store.load().catch(() => {});
	});

	interface Item {
		id: SectionId;
		label: string;
		icon: typeof KeyRound;
		keywords: string;
		view: Component<any>;
	}

	const groups = $derived<{ id: string; title: string; items: Item[] }[]>([
		{
			id: "app",
			title: $_("settings.groups.app"),
			items: [
				{
					id: "general",
					label: $_("settings.tabs.general"),
					icon: Settings2,
					keywords: $_("settings.tabKeywords.general"),
					view: GeneralSection,
				},
				{
					id: "theme",
					label: $_("settings.tabs.theme"),
					icon: Palette,
					keywords: $_("settings.tabKeywords.theme"),
					view: ThemeSection,
				},
				{
					id: "plugins",
					label: $_("settings.tabs.plugins"),
					icon: Blocks,
					keywords: $_("settings.tabKeywords.plugins"),
					view: PluginsSection,
				},
			],
		},
		{
			id: "connect",
			title: $_("settings.groups.connect"),
			items: [
				{
					id: "api",
					label: $_("settings.tabs.api"),
					icon: KeyRound,
					keywords: $_("settings.tabKeywords.api"),
					view: ApiSection,
				},
				{
					id: "preset",
					label: $_("settings.tabs.preset"),
					icon: SlidersHorizontal,
					keywords: $_("settings.tabKeywords.preset"),
					view: PresetSection,
				},
				{
					id: "budget",
					label: $_("settings.tabs.budget"),
					icon: Wallet,
					keywords: $_("settings.tabKeywords.budget"),
					view: BudgetSection,
				},
				{
					id: "activity",
					label: $_("settings.tabs.activity"),
					icon: Activity,
					keywords: $_("settings.tabKeywords.activity"),
					view: ActivitySection,
				},
				{
					id: "prompts",
					label: $_("settings.tabs.prompts"),
					icon: ScrollText,
					keywords: $_("settings.tabKeywords.prompts"),
					view: PromptsSection,
				},
			],
		},
		{
			id: "chat",
			title: $_("settings.groups.chat"),
			items: [
				{
					id: "chat",
					label: $_("settings.tabs.chat"),
					icon: MessagesSquare,
					keywords: $_("settings.tabKeywords.chat"),
					view: ChatSection,
				},
				{
					id: "lint",
					label: $_("settings.tabs.lint"),
					icon: ListChecks,
					keywords: $_("settings.tabKeywords.lint"),
					view: LintSection,
				},
			],
		},
		{
			id: "data",
			title: $_("settings.groups.data"),
			items: [
				{
					id: "library",
					label: $_("settings.tabs.library"),
					icon: BookOpen,
					keywords: $_("settings.tabKeywords.library"),
					view: LibrarySection,
				},
				{
					id: "log",
					label: $_("settings.tabs.log"),
					icon: ScrollText,
					keywords: $_("settings.tabKeywords.log"),
					view: LogSection,
				},
			],
		},
	]);

	const all = $derived(groups.flatMap((g) => g.items));

	let query = $state("");
	const q = $derived(query.trim().toLowerCase().split(/\s+/).filter(Boolean));
	const shown = $derived(
		q.length
			? groups
					.map((g) => ({
						...g,
						items: g.items.filter((i) => q.every((word) => `${i.label} ${i.keywords}`.toLowerCase().includes(word))),
					}))
					.filter((g) => g.items.length)
			: groups,
	);

	const current = $derived(all.find((i) => i.id === tab) ?? all[0]);
	const currentId = $derived(current.id);
	const CurrentView = $derived(current.view);

	function select(id: SectionId) {
		if (id === "prompts") {
			openPrompts();
			return;
		}
		if (managedNav) {
			void nav.go({ page: "settings", tab: id });
		} else {
			localTab = id;
			localEdit = undefined;
		}
	}

	function openPrompts() {
		if (managedNav) {
			void nav.go({ page: "settings", tab: "plugins", edit: "prompts" });
		} else {
			localTab = "plugins";
			localEdit = "prompts";
		}
	}

	function openPluginDetail(id: CorePluginId) {
		if (managedNav) {
			void nav.go({ page: "settings", tab: "plugins", edit: id });
		} else {
			localTab = "plugins";
			localEdit = id;
		}
	}

	function backToPluginsList() {
		if (managedNav) {
			void nav.replace({ page: "settings", tab: "plugins" });
		} else {
			localTab = "plugins";
			localEdit = undefined;
		}
	}

	function openApiEdit(id: string) {
		if (managedNav) {
			void nav.go({ page: "settings", tab: "api", edit: id });
		} else {
			localTab = "api";
			localEdit = id;
		}
	}

	function replaceApiEdit(id: string) {
		if (managedNav) {
			void nav.replace({ page: "settings", tab: "api", edit: id });
		} else {
			localTab = "api";
			localEdit = id;
		}
	}

	function backToApiList() {
		if (managedNav) {
			void nav.replace({ page: "settings", tab: "api" });
		} else {
			localTab = "api";
			localEdit = undefined;
		}
	}

	function openThemeEdit(key: string) {
		if (managedNav) {
			void nav.go({ page: "settings", tab: "theme", edit: key });
		} else {
			localTab = "theme";
			localEdit = key;
		}
	}

	function backToThemeList() {
		if (managedNav) {
			void nav.replace({ page: "settings", tab: "theme" });
		} else {
			localTab = "theme";
			localEdit = undefined;
		}
	}

	function backToSettingsList() {
		if (managedNav) {
			void nav.go({ page: "settings" });
		} else {
			localTab = undefined;
			localEdit = undefined;
		}
	}

	let body: HTMLDivElement | undefined = $state();
	let lastNavKey = "";
	$effect(() => {
		const navKey = `${currentId}:${effectiveEdit ?? ""}`;
		if (navKey !== lastNavKey) {
			lastNavKey = navKey;
			if (body && typeof body.scrollTo === "function") {
				body.scrollTo({ top: 0 });
			} else if (body) {
				body.scrollTop = 0;
			}
		}
	});
</script>

<div
	class="settings"
	class:desktop={!layout.mobile}
	class:mobile={layout.mobile}
	class:narrow={layout.narrow}
	class:listing={mobileList}
>
	<nav class="side" aria-label={$_("uiPolish.settingsNavAria")}>
		{#if layout.narrow}
			<div class="narrow-bar">
				<IconButton label={$_("settings.chrome.menuTitle")} size="sm" onclick={() => layout.toggleSidebar()}>
					<Menu />
				</IconButton>
				<span>{$_("nav.settings")}</span>
			</div>
		{/if}
		<div class="search">
			<Input
				bind:value={query}
				placeholder={$_("settings.searchPlaceholder")}
				aria-label={$_("settings.searchPlaceholder")}
				type="search"
			>
				{#snippet leading()}<Search />{/snippet}
			</Input>
		</div>
		{#each shown as g (g.id)}
			<p class="group">{g.title}</p>
			<ul>
				{#each g.items as it (it.id)}
					<li>
						<button
							type="button"
							class:on={current.id === it.id}
							aria-current={current.id === it.id ? "page" : undefined}
							onclick={() => select(it.id)}
						>
							<it.icon />{it.label}
						</button>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="none">{$_("settings.noMatch")}</p>
		{/each}
	</nav>

	<div class="body" bind:this={body}>
		<div class="inner">
			{#if layout.narrow && !mobileList && !(currentId === "api" && effectiveEdit) && !(currentId === "theme" && effectiveEdit) && !(currentId === "plugins" && effectiveEdit === "memory")}
				<div class="narrow-bar">
					<IconButton label={$_("settings.chrome.backAria")} size="sm" onclick={backToSettingsList}>
						<ChevronLeft />
					</IconButton>
					<span>{$_("nav.settings")}</span>
				</div>
			{/if}
			{#if currentId === "theme" && effectiveEdit}
				{#key effectiveEdit}
					<ThemeEditor editKey={effectiveEdit} onback={backToThemeList} />
				{/key}
			{:else if currentId === "theme"}
				<ThemeSection onedit={openThemeEdit} />
			{:else if currentId === "api" && effectiveEdit}
				{#key effectiveEdit}
					<ApiEditor
						{store}
						editId={effectiveEdit}
						{managedNav}
						onback={backToApiList}
						onsaved={replaceApiEdit}
					/>
				{/key}
			{:else if currentId === "api"}
				<ApiSection {store} onedit={openApiEdit} />
			{:else if currentId === "plugins" && effectiveEdit === "memory"}
				<MemorySection {store} onback={backToPluginsList} onopenprompts={openPrompts} />
			{:else if currentId === "plugins"}
				<PluginsSection {store} onopen={openPluginDetail} />
			{:else}
				{#key currentId}
					<CurrentView {store} />
				{/key}
			{/if}
		</div>
	</div>
</div>

{#if !managedNav}
	<Toasts />
	<ConfirmHost />
{/if}

<style>
	.settings {
		display: grid;
		grid-template-columns: 260px minmax(0, 1fr);
		grid-template-rows: minmax(0, 1fr);
		height: 100%;
	}
	.side {
		padding: var(--space-3);
		border-right: 1px solid var(--border);
		background: var(--bg);
		overflow: auto;
	}
	.narrow-bar {
		display: flex;
		align-items: center;
		gap: var(--space-1);
		margin-bottom: var(--space-3);
		font-size: var(--text-sm);
		color: var(--text-muted);
	}
	.search {
		margin-bottom: var(--space-3);
	}
	.group {
		margin: var(--space-4) var(--space-2) var(--space-1);
		font-size: var(--text-xs);
		font-weight: 600;
		color: var(--text-faint);
	}
	.none {
		padding: var(--space-4) var(--space-2);
		font-size: var(--text-sm);
		color: var(--text-faint);
	}
	.side ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	.side button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		width: 100%;
		height: 30px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-xs);
		background: transparent;
		color: var(--text-muted);
		font: inherit;
		cursor: pointer;
	}
	.side button > :global(svg) {
		width: 16px;
		height: 16px;
	}
	.side button:hover {
		background: var(--surface-hover);
		color: var(--text);
	}
	.side button.on {
		background: var(--accent-soft);
		color: var(--text);
		font-weight: 600;
	}
	.side button.on > :global(svg) {
		color: var(--accent);
	}
	.body {
		overflow: auto;
		background: var(--surface-2);
	}
	.inner {
		max-width: var(--page-narrow);
		margin: 0 auto;
		padding: var(--space-8) var(--space-6);
	}
	.settings.narrow {
		grid-template-columns: minmax(0, 1fr);
	}
	.settings.narrow:not(.listing) .side,
	.settings.listing .body {
		display: none;
	}
	.settings.listing .side {
		border-right: none;
	}
	.settings.listing .side button {
		height: var(--touch-target);
	}
</style>
