<script lang="ts">
	import { SvelteSet } from "svelte/reactivity";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { language, t } from "$/i18n/index.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import Menu from "$/ui/Menu.svelte";
	import { useApp } from "./state.svelte";
	import { createStoryView, sorted, sorts } from "./listing.svelte";
	import StoryListItem from "./StoryListItem.svelte";

	let { onopen, onrename, ondelete }: { onopen: (e: MouseEvent, story: Story) => void; onrename: (story: Story) => void; ondelete: (story: Story) => void } = $props();
	const app = useApp();
	const view = createStoryView();
	const id = $props.id();
	let query = $state("");
	const folded = new SvelteSet<string>();

	const characters = $derived(app.people.filter(p => p.kind === "character").toSorted((a, b) => a.name.localeCompare(b.name, language())));
	/** Nobody, when the remembered character was deleted. */
	const character = $derived(characters.find(c => c.id === view.character));
	const found = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		const matching = app.stories.filter(s => s.title.toLocaleLowerCase().includes(words) && (!character || app.castOf(s.id).includes(character.id)));
		return sorted(matching, view.sort);
	});
	/** A story is in the group of everyone who appears in it. */
	const groups = $derived.by(() => {
		if (!view.grouped) return [];
		const named = (character ? [character] : characters).map(c => ({ id: c.id, name: c.name, stories: found.filter(s => app.castOf(s.id).includes(c.id)) }));
		const alone = { id: "", name: t("stories.noCast"), stories: found.filter(s => !app.castOf(s.id).length) };
		return [...named, alone].filter(g => g.stories.length);
	});
	const options = $derived([
		{ section: t("stories.group"), label: t("stories.group.none"), checked: !view.grouped, run: () => view.set({ grouped: false }) },
		{ section: t("stories.group"), label: t("stories.group.character"), checked: view.grouped, run: () => view.set({ grouped: true }) },
		{ section: t("nav.characters"), label: t("stories.filter.all"), checked: !character, run: () => view.set({ character: null }) },
		...characters.map(c => ({ section: t("nav.characters"), label: c.name, checked: c === character, run: () => view.set({ character: c.id }) })),
		...sorts.map(sort => ({ section: t("stories.sort"), label: t(`stories.sort.${sort}`), checked: sort === view.sort, run: () => view.set({ sort }) })),
		...(view.changed ? [{ section: "", label: t("stories.reset"), run: () => view.reset() }] : []),
	]);
</script>

{#snippet row(story: Story)}
	<StoryListItem {story} onopen={e => onopen(e, story)} onrename={() => onrename(story)} ondelete={() => ondelete(story)} />
{/snippet}

<section aria-label={t("stories.recent")}>
	<div class="head">
		<h2>{character?.name ?? t("stories.recent")}</h2>
		<div class="view" class:on={view.changed}><Menu icon="filter" label={t("stories.view")} items={options} /></div>
		<IconButton icon="plus" label={t("stories.new")} onclick={app.newStory} />
	</div>
	<label class="search">
		<Icon name="search" /><span class="sr-only">{t("stories.search")}</span>
		<input type="search" placeholder={t("stories.search")} bind:value={query} />
	</label>
	<div class="scroll">
		{#each groups as group (group.id)}
			<div role="group" aria-labelledby="{id}-{group.id}">
				<button
					class="fold"
					type="button"
					id="{id}-{group.id}"
					aria-expanded={!folded.has(group.id)}
					onclick={() => (folded.has(group.id) ? folded.delete(group.id) : folded.add(group.id))}
				>
					<span>{group.name}</span><Icon name="down" small />
				</button>
				{#if !folded.has(group.id)}<ul>{#each group.stories as story (story.id)}{@render row(story)}{/each}</ul>{/if}
			</div>
		{:else}
			<ul>
				{#each found as story (story.id)}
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
		padding: var(--space-2) var(--side-gap) 0;
	}
	.head {
		display: flex;
		align-items: center;
	}
	.head :global(button[aria-label]) {
		width: var(--row-height);
		height: var(--row-height);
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
		font-size: var(--side-font);
		font-weight: var(--fw-heavy);
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.search {
		display: flex;
		flex-shrink: 0;
		align-items: center;
		gap: var(--space-2);
		height: var(--row-height);
		padding: 0 var(--side-pad);
		border-radius: var(--radius-sm);
		background: var(--bg-sunken);
		color: var(--text-secondary);
		font-size: var(--side-font);
	}
	.search > :global(svg) {
		width: 1rem;
		height: 1rem;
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
	.scroll {
		flex: 1;
		padding-bottom: var(--space-2);
		overflow-y: auto;
	}
	ul {
		margin: 0;
		padding: 0;
		list-style: none;
	}
	.fold {
		position: sticky;
		z-index: 1;
		top: 0;
		display: flex;
		align-items: center;
		gap: var(--space-1);
		width: 100%;
		min-height: var(--row-height);
		padding: 0 var(--side-pad);
		border: 0;
		background: var(--bg-sidebar);
		color: var(--text-secondary);
		font-size: var(--fs-caption);
		font-weight: var(--fw-bold);
		text-align: left;
	}
	.fold span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.fold[aria-expanded="false"] > :global(svg) {
		transform: rotate(-90deg);
	}
	.none {
		padding: var(--space-2) var(--side-pad);
		color: var(--text-secondary);
		font-size: var(--side-font);
	}
</style>
