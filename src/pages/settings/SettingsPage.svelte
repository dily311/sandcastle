<script lang="ts">
	import type { Component } from "svelte";
	import { href, insideOf, type SettingsTab } from "$/app/router.svelte";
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
	import MemorySection from "./MemorySection.svelte";
	import PhoneSection from "./PhoneSection.svelte";
	import FilesSection from "./FilesSection.svelte";
	import ProvidersSection from "./ProvidersSection.svelte";
	import SyncSection from "./SyncSection.svelte";
	import ThemeSection from "./ThemeSection.svelte";

	let { tab, item }: { tab: SettingsTab | undefined; item: string | undefined } = $props();
	const { router, layout } = useApp();
	/** A phone shows the list or one section. Where there is room they stand beside each other. */
	const both = $derived(!layout.narrow);
	const current = $derived(tab ?? (both ? "general" : undefined));

	const groups: { title: TextKey; tabs: SettingsTab[] }[] = [
		{ title: "settings.group.app", tabs: ["general", "theme"] },
		{ title: "settings.group.ai", tabs: ["providers", "presets", "regex", "budget"] },
		{ title: "settings.group.features", tabs: ["chat", "status", "quick", "memory", "phone"] },
		{ title: "settings.group.manage", tabs: ["sync", "data"] },
	];
	/** Sections that are lists of files. */
	const files: Partial<Record<SettingsTab, Kind>> = { presets: "preset", regex: "regex", status: "status_panel", quick: "quick_reply", cards: "story_card", stickers: "sticker_pack" };
	const views: Partial<Record<SettingsTab, Component<any>>> = { general: GeneralSection, theme: ThemeSection, providers: ProvidersSection, chat: ChatSection, memory: MemorySection, phone: PhoneSection, budget: BudgetSection, sync: SyncSection, data: DataSection };
	const View = $derived(current && views[current]);
	const kind = $derived(current && files[current]);
	const icons: Record<SettingsTab, IconName> = { general: "settings", theme: "theme", providers: "cloud", presets: "manage", regex: "regex", budget: "budget", chat: "stories", cards: "card", status: "status", quick: "bolt", memory: "memory", phone: "phone", stickers: "smile", sync: "refresh", data: "folder" };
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

{#snippet list()}
	<div class="list">
		<div class="search"><SearchField label={t("settings.search")} bind:value={query} /></div>
		<nav aria-label={t("settings.list")}>
			{#each shown as group (group.title)}
				<section aria-label={t(group.title)}>
					<h2>{t(group.title)}</h2>
					<div class:sc-rows={!both}>
						{#each group.tabs as id (id)}
							<a
								class="sc-press sc-press-inset"
								href={href({ page: "settings", tab: id })}
								aria-current={both && current && id === (insideOf[current] ?? current) ? "page" : undefined}
								onclick={e => {
									e.preventDefault();
									router.go({ page: "settings", tab: id });
								}}><Icon name={icons[id]} /><span>{t(`settings.${id}`)}</span>{#if !both}<Icon name="forward" small />{/if}</a
							>
						{/each}
					</div>
				</section>
			{:else}
				<p>{t("settings.noMatch")}</p>
			{/each}
		</nav>
	</div>
{/snippet}

<Page>
	<div class="settings" class:both bind:this={root}>
		{#if both || !current}{@render list()}{/if}
		{#if current}
			<div class="section">
				{#if kind}{#key current}<FilesSection tab={current} {kind} {item} />{/key}
				{:else if View}{#key current}<View {item} />{/key}{/if}
			</div>
		{/if}
	</div>
</Page>

<style>
	.both {
		display: grid;
		grid-template-columns: var(--width-side) minmax(0, 1fr);
		align-items: start;
		gap: var(--space-32);
	}
	/* The list stays in sight while a long section scrolls. */
	.both > .list {
		position: sticky;
		top: 0;
		max-height: calc(100dvh - var(--height-strip) - var(--space-12));
		overflow-y: auto;
		scrollbar-width: none;
	}
	.section {
		min-width: 0;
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
	.both nav {
		gap: var(--space-20);
	}
	.both h2 {
		margin-bottom: var(--space-4);
		padding: 0 var(--space-10);
	}
	.both a {
		min-height: var(--height-row);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
	}
	a[aria-current] {
		font: var(--text-body-medium);
	}
	a > span {
		flex: 1;
	}
	a > :global(span + .icon) {
		color: var(--color-text-faint);
	}
	p {
		color: var(--color-text-soft);
	}
</style>
