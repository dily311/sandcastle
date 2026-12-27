<script lang="ts">
	import type { Component } from "svelte";
	import { href, type SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import type { IconName } from "$/ui/icons";
	import BudgetSection from "./BudgetSection.svelte";
	import ChatSection from "./ChatSection.svelte";
	import DataSection from "./DataSection.svelte";
	import GeneralSection from "./GeneralSection.svelte";
	import ImageSection from "./ImageSection.svelte";
	import NotificationsSection from "./NotificationsSection.svelte";
	import MemorySection from "./MemorySection.svelte";
	import PhoneSection from "./PhoneSection.svelte";
	import PresetsSection from "./PresetsSection.svelte";
	import ProvidersSection from "./ProvidersSection.svelte";
	import SpeechSection from "./SpeechSection.svelte";
	import SyncSection from "./SyncSection.svelte";
	import ThemeSection from "./ThemeSection.svelte";
	import VariablesSection from "./VariablesSection.svelte";

	let { tab, item }: { tab: SettingsTab | undefined; item: string | undefined } = $props();
	const { router, layout } = useApp();

	const groups: { title: TextKey; tabs: SettingsTab[] }[] = [
		{ title: "settings.group.app", tabs: ["general", "theme", "notifications"] },
		{ title: "settings.group.story", tabs: ["chat", "memory", "phone", "variables", "speech", "image"] },
		{ title: "settings.group.ai", tabs: ["providers", "presets", "budget"] },
		{ title: "settings.group.manage", tabs: ["sync", "data"] },
	];
	const views: Record<SettingsTab, Component<any>> = { general: GeneralSection, theme: ThemeSection, notifications: NotificationsSection, providers: ProvidersSection, presets: PresetsSection, chat: ChatSection, memory: MemorySection, phone: PhoneSection, variables: VariablesSection, speech: SpeechSection, image: ImageSection, budget: BudgetSection, sync: SyncSection, data: DataSection };
	const current = $derived(tab ?? "general");
	const View = $derived(views[current]);
	// A phone shows the list or one section, never both.
	const list = $derived(!layout.narrow || !tab);
	const body = $derived(!layout.narrow || tab);

	const icons: Partial<Record<SettingsTab, IconName>> = { presets: "list", variables: "status", speech: "speaker", sync: "refresh", data: "library", notifications: "bell" };
	let scroller = $state<HTMLElement>();
	// A page inside a section starts at its top.
	$effect(() => {
		void [current, item];
		if (scroller) scroller.scrollTop = 0;
	});
	let query = $state("");
	const words = $derived(query.trim().toLocaleLowerCase());
	const matches = (id: SettingsTab) => `${t(`settings.${id}`)} ${t(`settings.${id}.words`)}`.toLocaleLowerCase().includes(words);
	const shown = $derived(groups.map(g => ({ ...g, tabs: g.tabs.filter(matches) })).filter(g => g.tabs.length));
</script>

<div class="settings">
	{#if list}
		<nav aria-label={t("settings.list")} class:alone={layout.narrow}>
			<label class="search sc-field">
				<Icon name="search" /><span class="sr-only">{t("settings.search")}</span>
				<input type="search" placeholder={t("settings.search")} bind:value={query} />
			</label>
			{#each shown as group (group.title)}
				<p>{t(group.title)}</p>
				{#each group.tabs as id (id)}
					<a
						class="sc-press sc-press-inset"
						href={href({ page: "settings", tab: id })}
						aria-current={!layout.narrow && id === current ? "page" : undefined}
						onclick={e => {
							e.preventDefault();
							router.go({ page: "settings", tab: id });
						}}><Icon name={icons[id] ?? (id as IconName)} />{t(`settings.${id}`)}</a
					>
				{/each}
			{:else}
				<p>{t("settings.noMatch")}</p>
			{/each}
		</nav>
	{/if}
	{#if body}
		<div class="body" bind:this={scroller}>
			{#key current}<div class="inner"><View {item} /></div>{/key}
		</div>
	{/if}
</div>

<style>
	.settings {
		display: flex;
		flex: 1;
		min-height: 0;
	}
	nav {
		display: flex;
		flex-direction: column;
		flex-shrink: 0;
		gap: var(--stroke-thin);
		width: calc(var(--width-side) + var(--space-page));
		padding: var(--space-12) var(--space-12) var(--space-16) var(--space-page);
		overflow-y: auto;
	}
	nav.alone {
		width: 100%;
	}
	.search {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-8);
		height: var(--height-row);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		background: var(--color-input);
		color: var(--color-text-soft);
		font: var(--text-body);
	}
	input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--color-text);
	}
	p {
		margin: var(--space-16) var(--space-10) var(--space-4);
		color: var(--color-text-soft);
		font: var(--text-caption-strong);
	}
	a {
		display: flex;
		align-items: center;
		gap: var(--space-10);
		min-height: var(--height-row);
		padding: 0 var(--space-10);
		border-radius: var(--radius-control);
		
	}
	a[aria-current] {
		font: var(--text-body-medium);
	}
	.body {
		flex: 1;
		min-width: 0;
		overflow-y: auto;
	}
	.inner {
		max-width: calc(var(--width-form) + var(--space-page) * 2);
		margin: 0 auto;
		padding: var(--space-24) var(--space-24) var(--space-32);
	}
	@media (max-width: 900px) {
		.inner {
			padding: var(--space-12) var(--space-16) var(--space-24);
		}
	}
</style>
