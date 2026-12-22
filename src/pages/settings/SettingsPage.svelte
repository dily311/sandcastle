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
			<label class="search">
				<Icon name="search" /><span class="sr-only">{t("settings.search")}</span>
				<input type="search" placeholder={t("settings.search")} bind:value={query} />
			</label>
			{#each shown as group (group.title)}
				<p>{t(group.title)}</p>
				{#each group.tabs as id (id)}
					<a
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
		gap: 1px;
		width: 15rem;
		padding: var(--space-1) var(--space-3) var(--space-4);
		overflow-y: auto;
	}
	nav.alone {
		width: 100%;
	}
	.search {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-2);
		height: var(--row-height);
		padding: 0 0.625rem;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	.search:focus-within {
		outline: 2px solid var(--focus-ring);
	}
	input {
		flex: 1;
		min-width: 0;
		border: 0;
		outline: 0;
		background: transparent;
		color: var(--text-primary);
	}
	p {
		margin: var(--space-4) 0.625rem var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
	}
	a {
		display: flex;
		align-items: center;
		gap: 0.625rem;
		min-height: var(--row-height);
		padding: 0 0.625rem;
		border-radius: var(--radius-sm);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
	}
	a > :global(svg) {
		width: 1rem;
		height: 1rem;
	}
	a:hover {
		background: var(--bg-hover);
		color: var(--text-primary);
	}
	a[aria-current] {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	.body {
		flex: 1;
		min-width: 0;
		overflow-y: auto;
	}
	.inner {
		max-width: 45rem;
		margin: 0 auto;
		padding: var(--space-6) var(--space-6) var(--space-8);
	}
	@media (max-width: 900px) {
		.inner {
			padding: var(--space-3) var(--space-4) var(--space-6);
		}
	}
</style>
