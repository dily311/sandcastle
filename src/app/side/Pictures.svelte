<script lang="ts">
	import { untrack } from "svelte";
	import type { StoryPictureV1 as StoryPicture, StoryRecordV1_Serialize as Story } from "$/lib/bindings";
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
	import { assetsOf, chapterNotesOf } from "../people";
	import { useApp } from "../state.svelte";
	import Filters from "./Filters.svelte";
	import Panel from "./Panel.svelte";

	let { story }: { story: Story } = $props();
	const app = useApp();
	const PAGE = 100;
	let filter = $state<"all" | "story" | "people">("all");
	let at = $state<number | null>(null);

	interface Shot {
		key: string;
		sha256: string;
		label: string;
		/** The entry it was shown in, and the room. Pictures of people have none. */
		seq: string | null;
		channel: string | null;
		chapter: string | null;
	}
	let told = $state.raw<StoryPicture[]>([]);
	let next = $state<string | null>(null);
	let total = $state(0);
	let loaded = $state(false);
	let asked = 0;
	const stamp = $derived(`${app.changes}:${story.id}:${story.updatedAtMs}`);
	$effect(() => {
		void stamp;
		untrack(() => void load());
	});
	/** From the newest one, or on from the last one that is here. */
	async function load(onward = false) {
		const mine = ++asked;
		try {
			const page = await app.commands.storyPicturesV1(story.id, onward ? next : null, onward ? PAGE : Math.max(PAGE, Math.min(told.length, 500)));
			if (mine !== asked) return;
			told = onward ? [...told, ...page.items] : page.items;
			({ next, total } = page);
			loaded = true;
		} catch (error) {
			if (mine === asked) showError(t("error.load"), error);
		}
	}
	const inStory = $derived(told.map((p, i): Shot => ({ key: `${p.seq}:${p.sha256}:${i}`, sha256: p.sha256, label: when(Number(p.atMs), language()), seq: p.seq, channel: p.channel, chapter: p.chapterSeq })));
	const ofPeople = $derived(
		[story.personaId, ...app.castOf(story.id)]
			.flatMap(id => app.person(id) ?? [])
			.flatMap(person => {
				const { avatar, background, expressions } = assetsOf(person);
				const own = [avatar && { sha256: avatar, label: person.name }, background && { sha256: background, label: t("pictures.background", { name: person.name }) }, ...expressions.map(e => ({ sha256: e.blobSha256, label: `${person.name} · ${e.label}` }))].filter(x => !!x);
				return own.map((x, i): Shot => ({ key: `${person.id}:${i}`, seq: null, channel: null, chapter: null, ...x }));
			}),
	);
	const shots = $derived([...(filter === "people" ? [] : inStory), ...(filter === "story" ? [] : ofPeople)]);
	const current = $derived(at === null ? undefined : shots[at]);
	async function step(by: number) {
		// Pictures of people stand after those of the story that are not here yet.
		if (by > 0 && next && filter !== "people" && at === told.length - 1) await load(true);
		if (at !== null) at = (at + by + shots.length) % shots.length;
	}
	const notes = $derived(chapterNotesOf(story));
	const scopeOf = (shot: Shot) => (shot.channel ? { storyId: story.id, channel: shot.channel } : {});

	async function save(shot: Shot) {
		try {
			const { mimeType, dataB64 } = await app.commands.blobGetV1({ sha256: shot.sha256, ...scopeOf(shot) });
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
				<li><button type="button" class="wide" aria-label={t("pictures.open", { name: shot.label })} onclick={() => (at = i)}><Picture sha256={shot.sha256} {...scopeOf(shot)} thumbnail lazy /></button><span>{shot.label}</span></li>
			{/each}
		</ul>
		{#if next && filter !== "people"}<Button onclick={() => load(true)}>{t("library.moreImages")}</Button>{/if}
	{:else if loaded}
		<EmptyState icon="image" title={t("pictures.none")} body={t("pictures.noneHelp")} />
	{/if}
</Panel>

{#if current}
	{@const shot = current}
	<Dialog title={shot.label} onclose={() => (at = null)}>
		<div class="big">{#key shot.key}<Picture sha256={shot.sha256} {...scopeOf(shot)} />{/key}</div>
		{#if shots.length > 1}
			<div class="steps"><IconButton icon="back" label={t("pictures.previous")} onclick={() => step(-1)} /><span>{(at ?? 0) + 1} / {shots.length + (filter === "people" ? 0 : total - told.length)}</span><IconButton icon="forward" label={t("pictures.next")} onclick={() => step(1)} /></div>
		{/if}
		<div class="actions">
			{#if shot.seq}
				{@const seq = shot.seq}
				<Button onclick={() => (app.show(story.id, seq), (at = null))}><Icon name="stories" small />{t("moment.open")}</Button>
			{/if}
			{#if shot.chapter}
				{@const key = shot.chapter}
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
		gap: var(--space-12);
		margin: 0;
		padding: 0;
		list-style: none;
	}
	li {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		min-width: 0;
		color: var(--color-text-soft);
		font: var(--text-caption);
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
		border-radius: var(--radius-control);
		background: var(--color-selected);
		color: var(--color-on-selected);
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
		border-radius: var(--radius-control);
	}
	.steps {
		display: flex;
		align-items: center;
		justify-content: space-between;
		color: var(--color-text-soft);
		font: var(--text-caption);
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-8);
	}
</style>
