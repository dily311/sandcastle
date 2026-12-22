<script lang="ts">
	import type { Component } from "svelte";
	import { href, type SettingsTab } from "$/app/router.svelte";
	import { useApp } from "$/app/state.svelte";
	import { t, type TextKey } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import AboutSection from "./AboutSection.svelte";
	import GeneralSection from "./GeneralSection.svelte";
	import ThemeSection from "./ThemeSection.svelte";

	let { tab }: { tab: SettingsTab | undefined } = $props();
	const { router, layout } = useApp();

	const groups: { title: TextKey; tabs: SettingsTab[] }[] = [
		{ title: "settings.group.app", tabs: ["general", "theme"] },
		{ title: "settings.group.manage", tabs: ["about"] },
	];
	const views: Record<SettingsTab, Component> = { general: GeneralSection, theme: ThemeSection, about: AboutSection };
	const current = $derived(tab ?? "general");
	const View = $derived(views[current]);
	// A phone shows the list or one section, never both.
	const list = $derived(!layout.narrow || !tab);
	const body = $derived(!layout.narrow || tab);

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
						}}><Icon name={id} />{t(`settings.${id}`)}</a
					>
				{/each}
			{:else}
				<p>{t("settings.noMatch")}</p>
			{/each}
		</nav>
	{/if}
	{#if body}
		<div class="body">
			{#key current}<div class="inner"><View /></div>{/key}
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
		width: 240px;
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
		height: 34px;
		padding: 0 10px;
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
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
		margin: var(--space-4) 10px var(--space-1);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
	}
	a {
		display: flex;
		align-items: center;
		gap: 10px;
		min-height: 30px;
		padding: 0 10px;
		border-radius: var(--radius-sm);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
		font-weight: var(--fw-medium);
	}
	a > :global(svg) {
		width: 16px;
		height: 16px;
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
		max-width: 720px;
		margin: 0 auto;
		padding: var(--space-6) var(--space-6) var(--space-8);
	}
	@media (max-width: 900px) {
		.inner {
			padding: var(--space-3) var(--space-4) var(--space-6);
		}
	}
	@media (pointer: coarse) {
		a,
		.search {
			min-height: var(--touch-target);
		}
	}
</style>
