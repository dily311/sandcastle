<script lang="ts">
	import type { Component } from "svelte";
	import { href, type SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { IconName } from "$/ui/icons";
	import type { LibraryKindV1 as Kind } from "$/lib/bindings";
	import Page from "$/ui/Page.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import BudgetSection from "./BudgetSection.svelte";
	import ChatSection from "./ChatSection.svelte";
	import DataSection from "./DataSection.svelte";
	import GeneralSection from "./GeneralSection.svelte";
	import ImageSection from "./ImageSection.svelte";
	import NotificationsSection from "./NotificationsSection.svelte";
	import MemorySection from "./MemorySection.svelte";
	import PhoneSection from "./PhoneSection.svelte";
	import FilesSection from "./FilesSection.svelte";
	import TranslationSection from "./TranslationSection.svelte";
	import ProvidersSection from "./ProvidersSection.svelte";
	import SpeechSection from "./SpeechSection.svelte";
	import SyncSection from "./SyncSection.svelte";
	import ThemeSection from "./ThemeSection.svelte";

	let { tab, item }: { tab: SettingsTab | undefined; item: string | undefined } = $props();
	const { router } = useApp();

	const groups: { title: TextKey; tabs: SettingsTab[] }[] = [
		{ title: "settings.group.app", tabs: ["general", "theme", "notifications"] },
		{ title: "settings.group.ai", tabs: ["providers", "presets", "regex", "budget"] },
		{ title: "settings.group.features", tabs: ["chat", "status", "quick", "memory", "phone", "translation", "speech", "image"] },
		{ title: "settings.group.manage", tabs: ["sync", "data"] },
	];
	/** Sections that are lists of files. */
	const files: Partial<Record<SettingsTab, Kind>> = { presets: "preset", regex: "regex", status: "status_panel", quick: "quick_reply", cards: "story_card", stickers: "sticker_pack" };
	const views: Partial<Record<SettingsTab, Component<any>>> = { general: GeneralSection, theme: ThemeSection, notifications: NotificationsSection, providers: ProvidersSection, chat: ChatSection, memory: MemorySection, phone: PhoneSection, translation: TranslationSection, speech: SpeechSection, image: ImageSection, budget: BudgetSection, sync: SyncSection, data: DataSection };
	const View = $derived(tab && views[tab]);
	const kind = $derived(tab && files[tab]);
	const icons: Record<SettingsTab, IconName> = { general: "settings", theme: "theme", notifications: "bell", providers: "cloud", presets: "manage", regex: "regex", budget: "budget", chat: "overview", cards: "card", status: "status", quick: "bolt", memory: "memory", phone: "phone", stickers: "smile", translation: "translate", speech: "speaker", image: "asset", sync: "refresh", data: "folder" };
	let root = $state<HTMLElement>();
	// A page inside a section starts at its top.
	$effect(() => {
		void [tab, item];
		const scroller = root?.closest("[data-scroll]");
		if (scroller) scroller.scrollTop = 0;
	});
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	const matches = (id: SettingsTab) => `${t(`settings.${id}`)} ${t(`settings.${id}.words`)}`.toLocaleLowerCase().includes(words);
	const shown = $derived(groups.map(g => ({ ...g, tabs: g.tabs.filter(matches) })).filter(g => g.tabs.length));
</script>

<Page>
	<div class="settings" class:wide={kind || (tab === "theme" && item)} bind:this={root}>
		{#if tab && kind}{#key tab}<FilesSection {tab} {kind} {item} />{/key}
		{:else if View}{#key tab}<View {item} />{/key}
		{:else}
			<div class="search"><SearchField label={t("settings.search")} bind:value={query} /></div>
			<nav aria-label={t("settings.list")}>
				{#each shown as group (group.title)}
					<section aria-label={t(group.title)}>
						<h2>{t(group.title)}</h2>
						<div class="sc-rows">
							{#each group.tabs as id (id)}
								<a
									class="sc-press sc-press-inset"
									href={href({ page: "settings", tab: id })}
									onclick={e => {
										e.preventDefault();
										router.go({ page: "settings", tab: id });
									}}><Icon name={icons[id]} /><span>{t(`settings.${id}`)}</span><Icon name="forward" small /></a
								>
							{/each}
						</div>
					</section>
				{:else}
					<p>{t("settings.noMatch")}</p>
				{/each}
			</nav>
		{/if}
	</div>
</Page>

<style>
	.settings {
		display: flex;
		flex-direction: column;
		width: 100%;
		max-width: var(--width-form);
	}
	.wide {
		max-width: none;
	}
	.search {
		position: sticky;
		z-index: var(--layer-bar);
		top: 0;
		display: flex;
		padding: var(--space-4) 0 var(--space-8);
		background-color: var(--color-background);
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: var(--space-section);
		padding-top: var(--space-8);
		/* Lines between the rows begin where the names do. */
		--rule: calc(var(--inset-card) + var(--size-icon) + var(--space-10));
	}
	h2 {
		margin-bottom: var(--space-heading);
		color: var(--color-group, var(--color-label));
		font: var(--text-group, var(--text-section));
	}
	a {
		display: flex;
		align-items: center;
		gap: var(--space-10);
	}
	a > span {
		flex: 1;
	}
	a > :global(.icon:last-child) {
		color: var(--color-text-faint);
	}
	p {
		color: var(--color-text-soft);
	}
</style>
