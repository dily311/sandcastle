<script lang="ts">
	import { useApp } from "$/app/state.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import Menu from "$/ui/Menu.svelte";
	import StoryGrid from "$/ui/StoryGrid.svelte";

	const app = useApp();
	const sorts = ["recent", "title", "created"] as const;
	let query = $state("");
	let sort = $state<(typeof sorts)[number]>("recent");
	/** "all", "branched", or a persona's id. */
	let filter = $state("all");

	const personas = $derived(app.people.filter(p => app.stories.some(s => s.personaId === p.id)));
	const filters = $derived([
		{ id: "all", label: t("stories.filter.all") },
		{ id: "branched", label: t("stories.filter.branched") },
		...personas.map(p => ({ id: p.id, label: t("stories.filter.persona", { name: p.name }) })),
	]);
	const shown = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		const found = app.stories.filter(
			s =>
				`${s.title} ${app.preview(s.id)}`.toLocaleLowerCase().includes(words) &&
				(filter === "all" || (filter === "branched" ? app.hasBranches(s.id) : s.personaId === filter)),
		);
		if (sort === "title") found.sort((a, b) => a.title.localeCompare(b.title, language()));
		if (sort === "created") found.sort((a, b) => Number(b.createdAtMs) - Number(a.createdAtMs));
		return found;
	});
</script>

<div class="page">
	<div class="tools">
		<label>
			<Icon name="search" /><span class="sr-only">{t("stories.search")}</span>
			<input type="search" placeholder={t("stories.search")} bind:value={query} />
		</label>
		<div class="menu" class:on={filter !== "all"}>
			<Menu icon="filter" label={t("stories.filter")} items={filters.map(f => ({ label: f.label, checked: f.id === filter, run: () => (filter = f.id) }))} />
		</div>
		<div class="menu">
			<Menu icon="sort" label={t("stories.sort")} items={sorts.map(s => ({ label: t(`stories.sort.${s}`), checked: s === sort, run: () => (sort = s) }))} />
		</div>
		<Button look="primary" onclick={app.newStory}>{t("stories.new")}</Button>
	</div>
	{#if shown.length}
		<StoryGrid stories={shown} />
	{:else if app.loaded}
		<EmptyState title={t(app.stories.length ? "stories.noMatch" : "stories.none")} />
	{/if}
</div>

<style>
	.page {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-6);
		padding: var(--space-1) var(--space-5) var(--space-6);
	}
	.tools {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		--tool-height: 2.25rem;
	}
	label {
		display: flex;
		flex: 1;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		height: var(--tool-height);
		padding: 0 var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
	label:focus-within {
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
	.menu > :global(button) {
		width: var(--tool-height);
		height: var(--tool-height);
		background: var(--bg-sunken);
	}
	.menu.on > :global(button) {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	.tools > :global(button) {
		min-height: var(--tool-height);
		white-space: nowrap;
	}
	@media (max-width: 900px) {
		.page {
			gap: var(--space-4);
			padding: var(--space-1) var(--space-4) var(--space-4);
		}
	}
</style>
