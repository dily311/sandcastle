<script lang="ts">
	import { SvelteSet } from "svelte/reactivity";
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { byName, createStoryView, groupings, groupSorts, sorted, sortedGroups, sorts, startsDescending } from "$/app/listing.svelte";
	import { createShape } from "$/app/shape.svelte";
	import { folderOf, isPinned } from "$/app/people";
	import { useApp } from "$/app/state.svelte";
	import { t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import ListTools from "$/ui/ListTools.svelte";
	import Page from "$/ui/Page.svelte";
	import PickBar from "$/ui/PickBar.svelte";
	import type { Setting } from "$/ui/OptionsPanel.svelte";
	import StoryGrid from "$/ui/StoryGrid.svelte";

	const app = useApp();
	const view = createStoryView();
	let query = $state("");
	const id = $props.id();
	const folded = new SvelteSet<string>();
	const shape = createShape("stories", "cards");
	/** Stories marked to be deleted together, while they are being picked. */
	let picked = $state.raw<SvelteSet<string> | null>(null);
	async function removePicked() {
		const gone = [...(picked ?? [])];
		picked = null;
		for (const story of gone) if (!(await app.remove(story))) break;
	}

	const now = $derived(view.now);
	const characters = $derived(app.people.filter(p => p.kind === "character").toSorted((a, b) => byName(a.name, b.name)));
	/** Nobody, when the remembered character was deleted. */
	const character = $derived(characters.find(c => c.id === now.character));
	const personas = $derived(app.people.filter(p => app.stories.some(s => s.personaId === p.id)));
	const onlys = $derived([
		{ id: "all", label: t("stories.filter.all") },
		{ id: "branched", label: t("stories.filter.branched") },
		...personas.map(p => ({ id: p.id, label: t("stories.filter.persona", { name: p.name }) })),
	]);
	const only = $derived(onlys.find(x => x.id === now.only) ?? onlys[0]);
	const found = $derived.by(() => {
		const words = query.trim().toLocaleLowerCase();
		const matching = app.stories.filter(
			s =>
				`${s.title} ${app.preview(s.id)}`.toLocaleLowerCase().includes(words) &&
				(!character || app.castOf(s.id).includes(character.id)) &&
				(only.id === "all" || (only.id === "branched" ? app.hasBranches(s.id) : s.personaId === only.id)),
		);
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
	/** Pinned ones stand apart while nothing else parts the list. */
	const pinned = $derived(now.group === "none" ? found.filter(isPinned) : []);
	const parts = $derived(
		pinned.length
			? [
					{ id: "pinned", name: t("stories.pinned"), stories: pinned },
					{ id: "rest", name: t("stories.others"), stories: found.filter(s => !isPinned(s)) },
				].filter(part => part.stories.length)
			: [],
	);
	const directions = (descending: boolean, set: (descending: boolean) => void) => [
		{ label: t("sort.descending"), checked: descending, pick: () => set(true) },
		{ label: t("sort.ascending"), checked: !descending, pick: () => set(false) },
	];
	const settings = $derived<Setting[]>([
		{
			id: "filter",
			icon: "filter",
			label: t("stories.filter.character"),
			choices: [
				{ label: t("stories.filter.all"), checked: !character, pick: () => view.set({ character: null }) },
				...characters.map(c => ({ label: c.name, checked: c === character, pick: () => view.set({ character: c.id }) })),
			],
		},
		{
			id: "only",
			icon: "branch",
			label: t("stories.filter.only"),
			choices: onlys.map(x => ({ label: x.label, checked: x === only, pick: () => view.set({ only: x.id }) })),
		},
		{
			id: "group",
			icon: "tree",
			label: t("stories.group"),
			choices: groupings.map(group => ({ label: t(`stories.group.${group}`), checked: group === now.group, pick: () => view.set({ group }) })),
		},
		...(now.group === "none"
			? []
			: [
					{
						id: "groupSort",
						icon: "sort" as const,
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
			icon: "sort",
			label: t("stories.sort"),
			choices: sorts.map(sort => ({ label: t(`stories.sort.${sort}`), checked: sort === now.sort, pick: () => view.set({ sort, descending: startsDescending(sort) }) })),
			extra: directions(now.descending, descending => view.set({ descending })),
		},
	]);
</script>

<Page>
	<ListTools search={t("stories.search")} bind:query {shape} {settings} changed={view.changed} onreset={view.changed ? () => view.reset() : undefined} onpick={found.length ? () => (picked = new SvelteSet()) : undefined} picking={picked ? picking : undefined}>
		{#snippet end()}<IconButton icon="plus" label={t("stories.new")} onclick={() => app.newStory()} />{/snippet}
	</ListTools>
	<section aria-label={t("nav.stories")}>
		{#if character}<h2>{character.name}</h2>{/if}
		{#each groups as group (group.id)}
			<div class="group" role="group" aria-labelledby="{id}-{group.id}">
				<button class="fold sc-press" type="button" id="{id}-{group.id}" aria-expanded={!folded.has(group.id)} onclick={() => (folded.has(group.id) ? folded.delete(group.id) : folded.add(group.id))}>
					<Icon name="forward" small /><span>{group.name}</span>{" "}<small>{group.stories.length}</small>
				</button>
				{#if !folded.has(group.id)}<StoryGrid stories={group.stories} menus shape={shape.now} tile={shape.tile} {picked} />{/if}
			</div>
		{:else}
			{#if parts.length}
				{#each parts as part (part.id)}
					<div class="group"><h2>{part.name} <small>{part.stories.length}</small></h2><StoryGrid stories={part.stories} menus shape={shape.now} tile={shape.tile} {picked} /></div>
				{/each}
			{:else if found.length}<StoryGrid stories={found} menus shape={shape.now} tile={shape.tile} {picked} />
			{:else if app.loaded}<EmptyState icon={app.stories.length ? "search" : "stories"} title={t(app.stories.length ? "stories.noMatch" : "stories.none")} />{/if}
		{/each}
	</section>
</Page>
{#snippet picking()}
	{@const marks = picked!}
	<PickBar count={marks.size} all={marks.size === found.length} body={t(app.settings?.deletePermanently ? "shape.storiesPermanentBody" : "shape.storiesBody")} onall={() => (marks.size === found.length ? marks.clear() : found.forEach(s => marks.add(s.id)))} ondelete={removePicked} onclose={() => (picked = null)} />
{/snippet}

<style>
	section {
		display: flex;
		flex: 1;
		flex-direction: column;
		gap: var(--space-section);
	}
	h2 {
		font: var(--text-section);
	}
	.group {
		display: flex;
		flex-direction: column;
		gap: var(--space-heading);
	}
	.fold {
		--press-selected: transparent;
		--press-selected-ink: var(--color-label);
		display: flex;
		align-items: center;
		align-self: flex-start;
		gap: var(--space-6);
		min-height: var(--height-control);
		margin-left: calc(-1 * var(--space-8));
		padding: 0 var(--space-8);
		border-radius: var(--radius-control);
		color: var(--color-label);
		font: var(--text-section);
	}
	small {
		color: var(--color-text-faint);
		font: var(--text-caption);
	}
	.fold > :global(.icon) {
		transition: rotate var(--motion-hover) var(--ease-in-out);
	}
	.fold[aria-expanded="true"] > :global(.icon) {
		rotate: 90deg;
	}
</style>
