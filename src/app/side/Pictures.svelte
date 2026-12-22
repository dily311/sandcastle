<script lang="ts">
	import type { StoryRecordV1_Serialize as Story } from "$/lib/bindings";
	import { attachmentsOf } from "$/pages/story/timeline.svelte";
	import { language, t } from "$/i18n/index.svelte";
	import Button from "$/ui/Button.svelte";
	import Dialog from "$/ui/Dialog.svelte";
	import EmptyState from "$/ui/EmptyState.svelte";
	import Icon from "$/ui/Icon.svelte";
	import IconButton from "$/ui/IconButton.svelte";
	import { showError } from "$/ui/notices.svelte";
	import Picture from "$/ui/Picture.svelte";
	import { moment as when } from "$/ui/time";
	import { saveFile } from "../files";
	import { assetsOf, chapterNotesOf, ILLUSTRATION, parse } from "../people";
	import { useApp } from "../state.svelte";
	import { createChronicle } from "./chronicle.svelte";
	import Filters from "./Filters.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const chronicle = createChronicle(app, () => story);
	let filter = $state<"all" | "story" | "people">("all");
	let at = $state<number | null>(null);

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
	const current = $derived(at === null ? undefined : shots[at]);
	const step = (by: number) => (at = ((at ?? 0) + by + shots.length) % shots.length);
	const chapter = $derived(current?.seq ? chronicle.sections.findLast(s => s.entries.length && BigInt(s.entries[0].seq) <= BigInt(current.seq!)) : undefined);
	const notes = $derived(chapterNotesOf(story));

	async function save(shot: Shot) {
		try {
			const { mimeType, dataB64 } = await app.commands.blobGetV1({ sha256: shot.sha256 });
			const bytes = Uint8Array.from(atob(dataB64), c => c.charCodeAt(0));
			await saveFile(`${shot.sha256.slice(0, 12)}.${mimeType.split("/")[1]?.split("+")[0] ?? "img"}`, new Blob([bytes], { type: mimeType }));
		} catch (error) {
			showError(t("error.export"), error);
		}
	}
</script>

<svelte:window
	onkeydown={e => {
		if (!current) return;
		if (e.key === "ArrowLeft") step(-1);
		if (e.key === "ArrowRight") step(1);
	}}
/>

<Panel>
	<Filters label={t("pictures.show")} value={filter} options={[{ value: "all", label: t("times.all") }, { value: "story", label: t("pictures.story") }, { value: "people", label: t("pictures.people") }]} onchange={value => ((filter = value), (at = null))} />
	{#if shots.length}
		<ul>
			{#each shots as shot, i (shot.key)}
				<li><button type="button" class="wide" aria-label={t("pictures.open", { name: shot.label })} onclick={() => (at = i)}><Picture sha256={shot.sha256} /></button><span>{shot.label}</span></li>
			{/each}
		</ul>
	{:else if chronicle.loaded}
		<EmptyState title={t("pictures.none")} body={t("pictures.noneHelp")} />
	{/if}
</Panel>

{#if current}
	{@const shot = current}
	<Dialog title={shot.label} onclose={() => (at = null)}>
		<div class="big">{#key shot.key}<Picture sha256={shot.sha256} />{/key}</div>
		{#if shots.length > 1}
			<div class="steps"><IconButton icon="back" label={t("pictures.previous")} onclick={() => step(-1)} /><span>{(at ?? 0) + 1} / {shots.length}</span><IconButton icon="forward" label={t("pictures.next")} onclick={() => step(1)} /></div>
		{/if}
		<div class="actions">
			{#if shot.seq}
				{@const seq = shot.seq}
				<Button onclick={() => (app.show(story.id, seq), (at = null))}><Icon name="stories" small />{t("moment.open")}</Button>
			{/if}
			{#if chapter}
				{@const key = chapter.seq}
				<Button disabled={notes.banners[key] === shot.sha256} onclick={() => app.patchStoryMeta(story.id, { chapters: { ...notes, banners: { ...notes.banners, [key]: shot.sha256 } } })}><Icon name="list" small />{t("pictures.banner")}</Button>
			{/if}
			<Button onclick={() => app.setCover(story.id, shot.sha256)}><Icon name="book" small />{t("pictures.cover")}</Button>
			<Button onclick={() => save(shot)}><Icon name="download" small />{t("common.save")}</Button>
		</div>
	</Dialog>
{/if}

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
	.big {
		display: flex;
		justify-content: center;
	}
	.big :global(img) {
		max-width: 100%;
		max-height: 55vh;
		border-radius: var(--radius-sm);
	}
	.steps {
		display: flex;
		align-items: center;
		justify-content: space-between;
		color: var(--text-secondary);
		font-size: var(--fs-caption);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
	}
</style>
