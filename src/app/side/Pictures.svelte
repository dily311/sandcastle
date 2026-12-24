<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { attachmentsOf } from "$/pages/story/timeline.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { moment as when } from "$/ui/time";
	import { viewer, type Shown } from "$/ui/viewing.svelte";
	import { assetsOf, chapterNotesOf, ILLUSTRATION, parse } from "../people";
	import { useApp } from "../state.svelte";
	import { createChronicle } from "./chronicle.svelte";
	import FilterChips from "$/ui/FilterChips.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const chronicle = createChronicle(app, () => story);
	let filter = $state<"all" | "story" | "people">("all");

	interface Shot {
		key: string;
		sha256: string;
		label: string;
		/** The entry it was shown in. Pictures of people have none. */
		seq: string | null;
	}
	const picturesOf = (e: (typeof chronicle.events)[number]) => {
		const drawn = e.kind === ILLUSTRATION ? parse(e.metaJson).blobSha256 : null;
		return typeof drawn === "string" ? [drawn] : attachmentsOf(e);
	};
	const inStory = $derived(chronicle.events.flatMap(e => picturesOf(e).map((sha256, i): Shot => ({ key: `${e.seq}:${i}`, sha256, label: when(Number(e.atMs), language()), seq: e.seq }))).toReversed());
	const ofPeople = $derived(
		[story.personaId, ...app.castOf(story.id)]
			.flatMap(id => app.person(id) ?? [])
			.flatMap(person => {
				const { avatar, background, expressions } = assetsOf(person);
				const own = [avatar && { sha256: avatar, label: person.name }, background && { sha256: background, label: t("pictures.background", { name: person.name }) }, ...expressions.map(e => ({ sha256: e.blobSha256, label: `${person.name} · ${e.label}` }))].filter(x => !!x);
				return own.map((x, i): Shot => ({ key: `${person.id}:${i}`, seq: null, ...x }));
			}),
	);
	const shots = $derived([...(filter === "people" ? [] : inStory), ...(filter === "story" ? [] : ofPeople)]);
	const notes = $derived(chapterNotesOf(story));
	const chapterOf = (seq: string) => chronicle.sections.findLast(s => s.entries.length && BigInt(s.entries[0].seq) <= BigInt(seq));
	const shown = $derived(
		shots.map(({ sha256, label, seq }): Shown => {
			const chapter = seq ? chapterOf(seq)?.seq : undefined;
			return {
				sha256,
				name: label,
				actions: [
					...(seq ? [{ label: t("moment.open"), icon: "stories" as const, run: () => (viewer.close(), app.show(story.id, seq)) }] : []),
					...(chapter ? [{ label: t("pictures.banner"), icon: "list" as const, disabled: notes.banners[chapter] === sha256, run: () => (viewer.close(), void app.patchStoryMeta(story.id, { chapters: { ...notes, banners: { ...notes.banners, [chapter]: sha256 } } })) }] : []),
					{ label: t("pictures.cover"), icon: "book", run: () => (viewer.close(), void app.setCover(story.id, sha256)) },
				],
			};
		}),
	);
</script>

<Panel>
	<FilterChips label={t("pictures.show")} value={filter} options={[{ value: "all", label: t("times.all") }, { value: "story", label: t("pictures.story") }, { value: "people", label: t("pictures.people") }]} onchange={value => (filter = value)} />
	{#if shots.length}
		<ul>
			{#each shots as shot, i (shot.key)}
				<li><button type="button" class="wide" aria-label={t("pictures.open", { name: shot.label })} onclick={() => viewer.show(shown, i)}><Picture sha256={shot.sha256} small /></button><span>{shot.label}</span></li>
			{/each}
		</ul>
	{:else if chronicle.loaded}
		<EmptyState title={t("pictures.none")} body={t("pictures.noneHelp")} />
	{/if}
</Panel>

<style>
	ul {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(7.5rem, 1fr));
		gap: var(--space-3);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-direction: column;
		gap: 0.25rem;
		min-width: 0;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	li > span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	li button {
		width: 100%;
		padding: 0;
		overflow: hidden;
		border: 0;
		border-radius: var(--radius-sm);
		background: var(--bg-active);
		aspect-ratio: 4 / 3;
	}
	li button :global(img) {
		width: 100%;
		height: 100%;
		object-fit: cover;
	}
</style>
