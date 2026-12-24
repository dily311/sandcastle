<script lang="ts">
	import { SvelteSet } from "svelte/reactivity";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { t } from "$/i18n/index.svelte";
	import Fold from "$/ui/Fold.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import OptionsPanel, { type Setting } from "$/ui/OptionsPanel.svelte";
	import { byName, createStoryView, groupings, groupSorts, sorted, sortedGroups, sorts, startsDescending } from "./listing.svelte";
	import { folderOf } from "./people";
	import { useApp } from "./state.svelte";
	import SearchField from "$/ui/SearchField.svelte";
	import StoryListItem from "./StoryListItem.svelte";

	let { onopen, onrename, ondelete }: { onopen: (e: MouseEvent, story: Story) => void; onrename: (story: Story) => void; ondelete: (story: Story) => void } = $props();
	const app = useApp();
	const view = createStoryView();
	/** Hundreds of stories come in as they are scrolled to. */
	const PAGE = 60;
	let most = $state(PAGE);
	let searching = $state(false);
	let query = $state("");
	const words = $derived(searching ? query.trim().toLocaleLowerCase() : "");
	const folded = new SvelteSet<string>();

	const now = $derived(view.now);
	const characters = $derived(app.people.filter(p => p.kind === "character").toSorted((a, b) => byName(a.name, b.name)));
	/** Nobody, when the remembered character was deleted. */
	const character = $derived(characters.find(c => c.id === now.character));
	const found = $derived.by(() => {
		const matching = app.stories.filter(s => (!character || app.castOf(s.id).includes(character.id)) && s.title.toLocaleLowerCase().includes(words));
		return sorted(matching, now.sort, now.descending);
	});
	/** Whom a story is filed under: everyone who appears in it, or its persona. */
	const owners = (story: Story) => (now.group === "folder" ? [folderOf(story)] : now.group === "persona" ? [story.personaId ?? ""] : app.castOf(story.id));
	const groups = $derived.by(() => {
		if (now.group === "none") return [];
		const filed = new Map<string, Story[]>();
		for (const story of found) {
			const ids = owners(story).filter(id => (now.group === "folder" ? id : app.person(id)) && (now.group !== "character" || !character || id === character.id));
			for (const id of ids.length ? ids : [""]) filed.set(id, [...(filed.get(id) ?? []), story]);
		}
		const named = [...filed].filter(([id]) => id).map(([id, stories]) => ({ id, name: app.person(id)?.name ?? id, stories }));
		const rest = filed.get("");
		const nobody = t(now.group === "folder" ? "stories.noFolder" : now.group === "persona" ? "stories.noPersona" : "stories.noCast");
		return [...sortedGroups(named, now.groupSort, now.groupDescending), ...(rest ? [{ id: "", name: nobody, stories: rest }] : [])];
	});
	const directions = (descending: boolean, set: (descending: boolean) => void) => [
		{ label: t("sort.descending"), checked: descending, pick: () => set(true) },
		{ label: t("sort.ascending"), checked: !descending, pick: () => set(false) },
	];
	const settings = $derived<Setting[]>([
		{
			id: "filter",
			label: t("stories.filter.character"),
			choices: [
				{ label: t("stories.filter.all"), checked: !character, pick: () => view.set({ character: null }) },
				...characters.map(c => ({ label: c.name, checked: c === character, pick: () => view.set({ character: c.id }) })),
			],
		},
		{
			id: "group",
			label: t("stories.group"),
			choices: groupings.map(group => ({ label: t(`stories.group.${group}`), checked: group === now.group, pick: () => view.set({ group }) })),
		},
		...(now.group === "none"
			? []
			: [
					{
						id: "groupSort",
						label: t("stories.groupSort"),
						choices: groupSorts.map(groupSort => ({
							label: t(`stories.groupSort.${groupSort}`),
							checked: groupSort === now.groupSort,
							pick: () => view.set({ groupSort, groupDescending: startsDescending(groupSort) }),
						})),
						extra: directions(now.groupDescending, groupDescending => view.set({ groupDescending })),
					},
				]),
		{
			id: "sort",
			label: t("stories.sort"),
			choices: sorts.map(sort => ({ label: t(`stories.sort.${sort}`), checked: sort === now.sort, pick: () => view.set({ sort, descending: startsDescending(sort) }) })),
			extra: directions(now.descending, descending => view.set({ descending })),
		},
	]);
</script>

{#snippet row(story: Story)}
	<StoryListItem {story} onopen={e => onopen(e, story)} onrename={() => onrename(story)} ondelete={() => ondelete(story)} />
{/snippet}

<section aria-label={t("stories.recent")}>
	<div class="head">
		<h2>{character?.name ?? t("stories.recent")}</h2>
		<IconButton icon="search" label={t("stories.search")} aria-pressed={searching} onclick={() => (searching = !searching)} />
		<div class="view" class:on={view.changed}><OptionsPanel icon="filter" label={t("stories.filter")} {settings} onreset={view.changed ? () => view.reset() : undefined} /></div>
		<IconButton icon="plus" label={t("stories.new")} onclick={() => app.newStory()} />
	</div>
	<!-- svelte-ignore a11y_autofocus -->
	{#if searching}<div class="search"><SearchField autofocus label={t("stories.search")} bind:value={query} /></div>{/if}
	<div
		class="scroll"
		onscroll={e => {
			const { scrollHeight, scrollTop, clientHeight } = e.currentTarget;
			if (most < found.length && scrollHeight - scrollTop - clientHeight < clientHeight) most += PAGE;
		}}
	>
		{#each groups as group (group.id)}
			<Fold title={group.name} count={group.stories.length} open={!folded.has(group.id)} sticky onturn={() => (folded.has(group.id) ? folded.delete(group.id) : folded.add(group.id))}><ul>{#each group.stories.slice(0, most) as story (story.id)}{@render row(story)}{/each}</ul></Fold>
		{:else}
			<ul>
				{#each found.slice(0, most) as story (story.id)}
					{@render row(story)}
				{:else}
					{#if app.loaded}<li class="none">{t(app.stories.length ? "stories.noMatch" : "stories.none")}</li>{/if}
				{/each}
			</ul>
		{/each}
	</div>
</section>

<style>
	section {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-1);
		min-height: 0;
		padding: var(--space-4) var(--side-gap) 0;
	}
	.head {
		display: flex;
		align-items: center;
	}
	.head {
		--control-height: var(--control-height-sm);
		--icon-size: var(--icon-size-sm);
	}
	.search {
		display: flex;
		padding: var(--space-1) 0;
	}
	.view.on > :global(button) {
		background: var(--bg-active);
		color: var(--text-primary);
	}
	h2 {
		flex: 1;
		min-width: 0;
		padding: 0 var(--side-pad);
		overflow: hidden;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-medium);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.scroll {
		flex: 1;
		padding-bottom: calc(var(--space-2) + var(--safe-bottom));
		overflow-y: auto;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.none {
		padding: var(--space-2) var(--side-pad);
		color: var(--text-secondary);
		font-size: var(--fs-secondary);
	}
</style>
